// SPDX-License-Identifier: AGPL-3.0-or-later

//! Login rate limits (docs/SECURITY_MODEL.md): failed logins counted per
//! client address and per account, in memory only, so that a limited guess
//! is answered as a wrong password before its hash is checked, and the
//! site wide cap on checks at once.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hyscribe_config::LoginLimits;
use hyscribe_config::proxies::counted_as;

pub(crate) mod checks;

/// The longest an address is refused, and how long its refusals are
/// remembered for the next one to double.
const MAX_LOCKOUT: i64 = 86_400;

/// How many addresses, accounts and accounts' trusted addresses each map
/// keeps.
pub(crate) const TRACKED: usize = 65_536;

/// How many addresses an account is trusted from, the latest kept.
const TRUSTED: usize = 8;

/// How long an account created by registration counts against its
/// address's cap.
const REGISTRATION_WINDOW: i64 = 3600;

/// One address's or account's failures in its window, and its refusals.
#[derive(Clone, Copy, Debug, Default)]
struct Counter {
    failures: u32,
    /// When the window began.
    since: i64,
    /// Refusals in a row, each twice as long as the one before.
    strikes: u32,
    /// Unix time until which attempts are refused.
    until: i64,
}

impl Counter {
    fn refused(&self, now: i64) -> bool {
        now < self.until
    }

    /// A failure at `now`: the `limit`th in a window refuses for the window,
    /// doubled for each refusal of the day before, up to `cap`.
    fn fail(&mut self, now: i64, (limit, window, cap): (u32, i64, i64)) {
        if self.refused(now) {
            return;
        }
        if now - self.until >= MAX_LOCKOUT {
            self.strikes = 0;
        }
        if now - self.since >= window {
            (self.failures, self.since) = (0, now);
        }
        self.failures += 1;
        if self.failures >= limit {
            self.until = now + (window << self.strikes.min(16)).min(cap);
            self.strikes += 1;
        }
    }

    /// Nothing worth keeping: the window and a day after the last refusal
    /// are over.
    fn spent(&self, now: i64, window: i64) -> bool {
        now - self.since >= window && now - self.until >= MAX_LOCKOUT
    }

    /// When it last mattered, so that a full map keeps refusals longest.
    fn age(&self) -> i64 {
        self.since.max(self.until)
    }
}

/// The addresses an account logged in from, latest last, and when it last
/// did.
#[derive(Debug, Default)]
struct Trust {
    at: i64,
    addresses: Vec<IpAddr>,
}

#[derive(Debug, Default)]
struct State {
    addresses: HashMap<IpAddr, Counter>,
    accounts: HashMap<u64, Counter>,
    trusted: HashMap<u64, Trust>,
    /// The addresses with a password check under way.
    busy: HashSet<IpAddr>,
    /// When each address's accounts were created, within the hour.
    registered: HashMap<IpAddr, Vec<i64>>,
}

/// The value of `key` in `map`; a new key in a full map first drops the
/// `spent` entries and, when it is still full, the sixteenth of the lowest
/// `age`, so that a flood pays for a sweep only once in thousands.
fn slot<K: Hash + Eq + Copy, V: Default>(
    map: &mut HashMap<K, V>,
    key: K,
    spent: impl Fn(&V) -> bool,
    age: impl Fn(&V) -> i64,
) -> &mut V {
    if map.len() >= TRACKED && !map.contains_key(&key) {
        map.retain(|_, value| !spent(value));
        if map.len() >= TRACKED {
            let mut ages: Vec<i64> = map.values().map(&age).collect();
            let cut = *ages.select_nth_unstable(TRACKED / 16).1;
            map.retain(|_, value| age(value) > cut);
        }
    }
    map.entry(key).or_default()
}

/// The address a client is counted under; those with none share one.
fn network(client: Option<IpAddr>) -> IpAddr {
    client.map_or(Ipv4Addr::UNSPECIFIED.into(), counted_as)
}

/// The site's login limits and what they have counted.
#[derive(Debug)]
pub(crate) struct Limiter {
    limits: LoginLimits,
    state: Mutex<State>,
    /// The password checks running at once, site wide.
    pub(crate) checks: checks::Checks,
}

/// Why a password is not checked.
pub(crate) enum Unchecked {
    /// Its address or account is refused.
    Limited,
    /// No check came free in time.
    Busy,
}

/// A client's one password check at a time, until dropped.
pub(crate) struct Turn {
    limiter: Arc<Limiter>,
    key: IpAddr,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.limiter.state().busy.remove(&self.key);
    }
}

impl Limiter {
    pub(crate) fn new(limits: LoginLimits) -> Limiter {
        Limiter {
            limits,
            state: Mutex::default(),
            checks: checks::Checks::per_cpu(),
        }
    }

    /// The limits as configured.
    pub(crate) fn limits(&self) -> LoginLimits {
        self.limits
    }

    /// The counts, also after a panic elsewhere left the lock poisoned.
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `client`'s turn to check passwords, none while another request of
    /// its address checks one, so that guesses sent at once count as well.
    pub(crate) fn turn(self: &Arc<Self>, client: Option<IpAddr>) -> Option<Turn> {
        let key = network(client);
        let free = self.state().busy.insert(key);
        free.then(|| Turn {
            limiter: Arc::clone(self),
            key,
        })
    }

    /// Whether `user`'s password may be checked for `client`: neither is
    /// refused, unless the account logged in from that address before.
    pub(crate) fn allows(&self, client: Option<IpAddr>, user: u64, now: i64) -> bool {
        let key = network(client);
        let state = self.state();
        let refused = |counter: Option<&Counter>| counter.is_some_and(|c| c.refused(now));
        let trusted = state.trusted.get(&user);
        !refused(state.addresses.get(&key))
            && (!refused(state.accounts.get(&user))
                || trusted.is_some_and(|trust| trust.addresses.contains(&key)))
    }

    /// A check of `user`'s password for `client`. The limits are asked again
    /// after the wait: guesses sent at once all arrive before one has failed.
    pub(crate) fn check(
        &self,
        client: Option<IpAddr>,
        user: u64,
        now: i64,
    ) -> Result<checks::Check<'_>, Unchecked> {
        if !self.allows(client, user, now) {
            return Err(Unchecked::Limited);
        }
        let check = self.checks.start().ok_or(Unchecked::Busy)?;
        if self.allows(client, user, now) {
            Ok(check)
        } else {
            Err(Unchecked::Limited)
        }
    }

    /// Whether `client` has created as many accounts in the last hour as
    /// `REGISTRATION_LIMIT_ADDRESS` allows.
    pub(crate) fn registrations_full(&self, client: Option<IpAddr>, now: i64) -> bool {
        let Some(cap) = self.limits.registrations else {
            return false;
        };
        let state = self.state();
        let recent = state.registered.get(&network(client)).map_or(0, |times| {
            times
                .iter()
                .filter(|at| now - **at < REGISTRATION_WINDOW)
                .count()
        });
        recent >= cap as usize
    }

    /// An account `client` created at `now`; only the ones the last hour
    /// holds are kept.
    pub(crate) fn registered(&self, client: Option<IpAddr>, now: i64) {
        let mut state = self.state();
        let spent = |times: &Vec<i64>| times.iter().all(|at| now - *at >= REGISTRATION_WINDOW);
        let age = |times: &Vec<i64>| times.last().copied().unwrap_or_default();
        let times = slot(&mut state.registered, network(client), spent, age);
        times.retain(|at| now - *at < REGISTRATION_WINDOW);
        times.push(now);
    }

    /// A guess from `client`, with the accounts whose password was checked
    /// and whether it matched: a match trusts the address for the account,
    /// else the address and each account checked count a failure.
    pub(crate) fn record(&self, client: Option<IpAddr>, checked: &[(u64, bool)], now: i64) {
        let key = network(client);
        let window = i64::from(self.limits.window);
        let mut state = self.state();
        let matched: Vec<u64> = checked.iter().filter(|c| c.1).map(|c| c.0).collect();
        for user in &matched {
            let trust = slot(&mut state.trusted, *user, |_| false, |trust| trust.at);
            trust.at = now;
            trust.addresses.retain(|address| *address != key);
            trust.addresses.push(key);
            if trust.addresses.len() > TRUSTED {
                trust.addresses.remove(0);
            }
        }
        if !matched.is_empty() {
            return;
        }
        let spent = |counter: &Counter| counter.spent(now, window);
        let address = (self.limits.address, window, MAX_LOCKOUT);
        slot(&mut state.addresses, key, spent, Counter::age).fail(now, address);
        for (user, _) in checked {
            let account = (self.limits.account, window, window);
            slot(&mut state.accounts, *user, spent, Counter::age).fail(now, account);
        }
    }
}

#[cfg(test)]
mod tests;
