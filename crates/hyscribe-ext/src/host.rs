// SPDX-License-Identifier: AGPL-3.0-or-later

//! The engine, the SDK's host functions, the epoch ticker and the state
//! each store carries.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, ResourceLimiter, Store, Trap, UpdateDeadline};

use crate::clock::{self, Clock, Meter, Times};
use crate::extension::Registrations;
use crate::faults::Kind;
use crate::long_calls::{Call, LIMIT, POST_COMMIT, Pool, Wait};
use crate::request::Shared;
use crate::{Begun, DEFAULT, Fault, Grants, Site};

/// How often the epoch advances: a call is looked at again after as many
/// of these as it has milliseconds left.
pub const TICK: Duration = Duration::from_millis(1);

/// The Wasm stack of a call, wasmtime's default, set here so the limits
/// hold it in one place.
pub(crate) const STACK: usize = 512 << 10;

/// The longest a call lasts, its host calls included: a request's own
/// limit (`REQUEST_TIME_LIMIT`).
const WALL: Duration = Duration::from_secs(30);

/// No bound on a request's calls together: a call that is a request's only one.
const UNBOUNDED: Times = Times {
    ran: Duration::MAX,
    wall: Duration::MAX,
};

/// The most elements the tables of a store hold together.
const TABLE: usize = 10_000;

/// The most linear memories in a store: each reserves gigabytes of the
/// process's addresses, however little of it is used.
const MEMORIES: usize = 16;

/// The most core instances, and the most tables, in a store.
const PARTS: usize = 256;

/// The engine (Cranelift, epoch interruption, no WASI), the SDK's host
/// functions linked once, the thread that advances the epoch and the
/// clocks budgets read.
pub struct Host {
    pub(crate) engine: Engine,
    pub(crate) linker: Linker<State>,
    pub(crate) clock: Arc<dyn Clock>,
    /// The constants configured for extensions, each read where its
    /// manifest names it.
    pub(crate) constants: Arc<BTreeMap<String, String>>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) long_calls: Pool,
    /// The last component compiled for each slug, by the SHA-256 of its
    /// bytes: a load of the same bytes again (a fault record or a decision
    /// changed, not the package) compiles nothing.
    pub(crate) compiled: Mutex<BTreeMap<String, (String, Component)>>,
    /// How many components were compiled, for the tests of the cache.
    #[cfg(test)]
    pub(crate) compilations: AtomicUsize,
    ticker: Option<JoinHandle<()>>,
}

impl Host {
    /// Makes the engine and starts its ticker.
    pub fn new() -> Result<Host, Fault> {
        let mut config = Config::new();
        config.epoch_interruption(true).max_wasm_stack(STACK);
        let linked = Engine::new(&config).and_then(|engine| {
            let mut linker = Linker::new(&engine);
            crate::calls::link(&mut linker).map(|()| (engine, linker))
        });
        let host = linked.map(|(engine, linker)| {
            let stop = Arc::new(AtomicBool::new(false));
            let ticker = {
                let (engine, stop) = (engine.clone(), stop.clone());
                thread::spawn(move || {
                    let (began, mut told) = (Instant::now(), 0);
                    while !stop.load(Ordering::Relaxed) {
                        thread::sleep(TICK);
                        told = advance(&engine, told, began.elapsed());
                    }
                })
            };
            Host {
                engine,
                linker,
                clock: clock::machine(),
                constants: Arc::default(),
                stop,
                long_calls: Pool::default(),
                compiled: Mutex::default(),
                #[cfg(test)]
                compilations: AtomicUsize::new(0),
                ticker: Some(ticker),
            }
        });
        host.map_err(refused)
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.ticker.take().map(JoinHandle::join);
    }
}

/// Where a store's host calls stand: registering in `init`, or running in
/// a request (activation included) with its site.
pub(crate) enum Phase {
    Init,
    Live {
        site: Arc<dyn Site>,
        shared: Weak<Shared>,
        me: usize,
    },
}

/// The lifecycle export a store runs, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lifecycle {
    Activate,
    Deactivate,
    /// `upgrade` (SDK 0.7), with the version it last ran.
    Upgrade,
    /// `uninstall` (SDK 0.7), before `hyscribe plugin delete` removes it.
    Uninstall,
}

impl Lifecycle {
    /// Its export's name, as faults are reported under.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Lifecycle::Activate => "activate",
            Lifecycle::Deactivate => "deactivate",
            Lifecycle::Upgrade => "upgrade",
            Lifecycle::Uninstall => "uninstall",
        }
    }
}

/// A chain `hooks.chain` handed out: its token, its hook and its steps.
pub(crate) struct Chain {
    pub(crate) token: u64,
    pub(crate) hook: String,
    pub(crate) steps: Vec<Vec<(usize, usize)>>,
}

/// The transaction a call holds open, rolled back when dropped: by an error,
/// a fault, a timeout or a return without its commit.
pub(crate) struct Transaction {
    site: Arc<dyn Site>,
    begun: Option<Begun>,
}

impl Transaction {
    pub(crate) fn new(site: Arc<dyn Site>, begun: Begun) -> Transaction {
        Transaction {
            site,
            begun: Some(begun),
        }
    }

    pub(crate) fn commit(mut self) -> Result<(), String> {
        let begun = self.begun.take();
        begun.map_or(Ok(()), |begun| self.site.commit(begun))
    }
}

impl Drop for Transaction {
    fn drop(&mut self) {
        if let Some(begun) = self.begun.take() {
            self.site.rollback(begun);
        }
    }
}

/// What each store carries: the extension's grants, its phase, its memory
/// limit and what its calls left for the rest of the request.
pub(crate) struct State {
    pub(crate) grants: Arc<Grants>,
    /// What its manifest asks for, of which `grants` holds what the site
    /// approved (ADR 0032): a registration declared here but not granted
    /// is dropped, and `uninstall` drops and removes what is declared.
    pub(crate) declared: Arc<Grants>,
    pub(crate) slug: Arc<str>,
    pub(crate) phase: Phase,
    /// The lifecycle export it runs, where `db.delta` is served.
    pub(crate) lifecycle: Option<Lifecycle>,
    /// What `init` registered.
    pub(crate) registered: Registrations,
    memory: usize,
    /// The bytes of all its linear memories, and the elements of all its tables.
    held: (usize, usize),
    pub(crate) over: bool,
    /// The chains handed out in the current call, valid for it only.
    pub(crate) chains: Vec<Chain>,
    pub(crate) next_token: u64,
    /// Its own callbacks it removed for this request: hook, callback, priority.
    pub(crate) removed: BTreeSet<(String, u32, i32)>,
    /// Its own shortcodes it removed for this request.
    pub(crate) removed_shortcodes: BTreeSet<String>,
    /// The registrations the site holds (assets, a theme's setup) it made.
    pub(crate) sited: AtomicUsize,
    /// The bytes of its calls about scripts and styles, which the page keeps.
    pub(crate) asset_code: AtomicUsize,
    /// What the current call used outside its host calls, which its budget
    /// leaves out (ADR 0023): `REQUEST_TIME_LIMIT` bounds them instead.
    pub(crate) meter: Meter,
    /// What the current call may use.
    budget: Times,
    pub(crate) long_call: Option<Call>,
    /// What all of the extension's calls in the request may use together.
    pub(crate) whole: Times,
    /// The site's table prefix, once a statement asked for it.
    pub(crate) prefix: Option<String>,
    /// The users who asks may see, once a statement over their rows asked.
    pub(crate) readers: Option<hyscribe_sqlcheck::Shown>,
    /// The rows and bytes a statement may answer (`[limits]`).
    pub(crate) answers: (usize, usize),
    /// What one value of the request may take of it ([`Limits::room`]).
    pub(crate) room: usize,
    /// Whether the extension ran a statement, after which `db.delta`
    /// would wait on the locks it holds (ADR 0025).
    pub(crate) queried: bool,
    /// How long the extension's own tables took to change so far.
    pub(crate) altering: Duration,
    /// Whether the extension wrote to WordPress's tables (a post, a term, a
    /// user option) in this action, whose open transaction holds locks an
    /// index build would wait on.
    pub(crate) wrote: AtomicBool,
    /// The transaction the current call holds open.
    pub(crate) transaction: Option<Transaction>,
    /// Stopped at a wall time ceiling, or its page's end, with time of its
    /// own left.
    stalled: bool,
    /// The site `init` reads options from, if any.
    pub(crate) init_site: Option<Arc<dyn Site>>,
    /// The constants configured for extensions.
    pub(crate) constants: Arc<BTreeMap<String, String>>,
    /// The extension's installed folder, its package's files.
    pub(crate) folder: PathBuf,
    /// Whether `respond` takes status 0, the page's own (SDK 0.9).
    pub(crate) page_status: bool,
    /// The options `init` read and what each was.
    pub(crate) init_reads: Vec<InitRead>,
    /// The session a visitor's nonces of its `guest_nonces` actions are
    /// made for in this request (SDK 0.9).
    pub(crate) guest: Option<String>,
}

/// What `init` read, kept to load it again when the answer would differ.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum InitRead {
    /// An option and what it was.
    Option(String, Option<hyscribe_phpser::Value>),
    /// A transient (or a site transient) and what it was.
    Transient(String, bool, Option<hyscribe_phpser::Value>),
    /// A call for an address of the site and what it answered.
    Address(crate::ContextCall, hyscribe_phpser::Value),
    /// The extension's `slug` and the count of its writes to tables
    /// when a statement of its own tables ran.
    Writes(String, u64),
}

impl State {
    /// A store for an extension in `phase`, bounded by `memory` bytes; it
    /// runs nothing until [`begin`] gives it a budget.
    pub(crate) fn store(
        engine: &Engine,
        (grants, slug): (&Arc<Grants>, &Arc<str>),
        phase: Phase,
        memory: usize,
        clock: &Arc<dyn Clock>,
    ) -> Store<State> {
        let state = State {
            grants: grants.clone(),
            declared: grants.clone(),
            slug: slug.clone(),
            phase,
            lifecycle: None,
            registered: Registrations::default(),
            memory,
            held: (0, 0),
            over: false,
            chains: Vec::new(),
            next_token: 0,
            removed: BTreeSet::new(),
            removed_shortcodes: BTreeSet::new(),
            sited: AtomicUsize::new(0),
            asset_code: AtomicUsize::new(0),
            meter: Meter::new(clock),
            budget: Times::default(),
            long_call: None,
            whole: UNBOUNDED,
            prefix: None,
            readers: None,
            answers: (DEFAULT.db_rows(), DEFAULT.db_bytes()),
            room: DEFAULT.room(),
            queried: false,
            altering: Duration::ZERO,
            wrote: AtomicBool::new(false),
            transaction: None,
            stalled: false,
            init_site: None,
            constants: Arc::default(),
            folder: PathBuf::new(),
            page_status: false,
            init_reads: Vec::new(),
            guest: None,
        };
        let mut store = Store::new(engine, state);
        store.limiter(|state| state);
        store.epoch_deadline_callback(|mut cx| {
            Ok(match cx.data_mut().left() {
                0 => UpdateDeadline::Interrupt,
                ticks => UpdateDeadline::Continue(ticks),
            })
        });
        store
    }

    /// The ticks until the current call is looked at again: none when it
    /// ran its budget, or a wall time ceiling (its own, or `WALL`) stalls it.
    fn left(&mut self) -> u64 {
        let (used, whole) = self.meter.check();
        self.remaining(self.less(used), whole)
    }

    fn remaining(&mut self, left: Times, whole: Duration) -> u64 {
        let wall = ticks(left.wall.min(WALL.saturating_sub(whole)));
        self.stalled = wall == 0 && ticks(left.ran) > 0;
        wall.min(ticks(left.ran))
    }
}

impl State {
    /// Stops the extension, as at a wall time ceiling, once the time of the
    /// page it runs for is up: PHP's time limit ends the script there too.
    pub(crate) fn within_page(&mut self) -> wasmtime::Result<()> {
        self.stalled = matches!(&self.phase, Phase::Live { site, .. } if site.page_over());
        match self.stalled {
            true => Err(Trap::Interrupt.into()),
            false => Ok(()),
        }
    }

    /// A synchronous host import may wait on an asynchronous operation.
    /// Its deadline stays in force across any nested callback.
    pub(crate) fn wait(&self) -> Option<Wait> {
        self.long_call
            .as_ref()
            .map(|_| Wait::enter(std::time::Instant::now() + self.time_left()))
    }

    /// Check the old limit before accepting a nonce, and the new one
    /// before resuming Wasm. Neither clock starts over at the check.
    pub(crate) fn within_call(&mut self) -> wasmtime::Result<()> {
        if self.long_call.is_some() {
            self.checked_ticks()?;
        }
        Ok(())
    }

    fn checked_ticks(&mut self) -> wasmtime::Result<u64> {
        match self.remaining(self.all_left(), self.meter.elapsed()) {
            0 => Err(Trap::Interrupt.into()),
            ticks => Ok(ticks),
        }
    }

    /// Instantiation runs on the ordinary budget, even for a checked route.
    pub(crate) fn handler_deadline(&mut self, rest_nonce: bool) -> wasmtime::Result<u64> {
        self.meter.check();
        self.deadline(rest_nonce)
    }

    /// The epoch remains armed while the host checks the request. An earlier
    /// deadline can only cause another reading of the same budget.
    pub(crate) fn deadline(&mut self, rest_nonce: bool) -> wasmtime::Result<u64> {
        let pending = self.long_call.as_ref().is_some_and(Call::pending);
        let ticks = self.checked_ticks()?;
        let checked = || {
            self.live()
                .is_ok_and(|(site, shared, me)| shared.vouched(me, site.current_user()))
        };
        let eligible = pending && (rest_nonce || checked());
        if !eligible {
            return Ok(ticks);
        }
        if !self.long_call.as_mut().is_some_and(Call::admit) {
            self.long_call = None;
            return self.checked_ticks();
        }
        if let Ok((_, shared, me)) = self.live() {
            shared.admit_long_call(me);
        }
        self.budget = Times {
            ran: LIMIT,
            wall: LIMIT,
        };
        self.checked_ticks()
    }

    /// Whether a call is in its post-commit grace, when no further write or
    /// HTTP request may start.
    pub(crate) fn in_post_commit(&self) -> bool {
        self.long_call.as_ref().is_some_and(Call::in_grace)
    }

    /// After a host call that ended a commit successfully: if this is a
    /// longer call that is now out of time, give it [`POST_COMMIT`] more once
    /// so it can tell its caller what was saved.
    pub(crate) fn after_commit(&mut self) {
        if self.long_call.is_none() || self.checked_ticks().is_ok() {
            return;
        }
        let elapsed = self.meter.elapsed();
        let granted = |call: &mut Call| call.grant_grace(elapsed);
        if !self.long_call.as_mut().is_some_and(granted) {
            return;
        }
        self.budget = self.budget.allow(self.meter.used(), POST_COMMIT);
        self.whole = self.whole.allow(self.meter.spent(), POST_COMMIT);
    }

    /// What is left for work charged to this call, including a statement.
    pub(crate) fn time_left(&self) -> Duration {
        let left = self.all_left();
        if self.long_call.is_some() {
            left.ran.min(left.wall)
        } else {
            left.ran
        }
    }

    /// What is left of the current call's own time on both clocks.
    pub(crate) fn all_left(&self) -> Times {
        self.less(self.meter.used())
    }

    /// What is left of the call's budget after `used`, and of the request's
    /// after all of the extension's calls.
    fn less(&self, used: Times) -> Times {
        let whole = self.whole.less(self.meter.spent());
        let mut left = self.budget.less(used).min(whole);
        if let Some(call) = &self.long_call {
            let wall = call.limit().saturating_sub(self.meter.elapsed());
            left.wall = left.wall.min(wall);
        }
        left
    }
}

/// Starts a call of at most `budget` on `store`'s instance.
pub(crate) fn begin(store: &mut Store<State>, budget: Times) {
    let state = store.data_mut();
    state.budget = budget;
    state.meter.begin();
    store.set_epoch_deadline(ticks(budget.ran.min(budget.wall)));
}

impl ResourceLimiter for State {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = grown(self.held.0, current, desired);
        self.over = total > self.memory;
        if !self.over {
            self.held.0 = total;
        }
        Ok(!self.over)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let total = grown(self.held.1, current, desired);
        let fits = total <= TABLE;
        if fits {
            self.held.1 = total;
        }
        Ok(fits)
    }

    fn instances(&self) -> usize {
        PARTS
    }

    fn tables(&self) -> usize {
        PARTS
    }

    fn memories(&self) -> usize {
        MEMORIES
    }
}

/// What a store holds once one of its memories or tables grew.
fn grown(held: usize, current: usize, desired: usize) -> usize {
    held.saturating_sub(current).saturating_add(desired)
}

pub(crate) fn refused(e: wasmtime::Error) -> Fault {
    Fault::Refused(format!("{e:#}"))
}

/// What stopped a call, and its kind when it counts: the memory limit,
/// its budget, a trap, or a stall, which is the machine's and counts nothing.
pub(crate) fn classify(e: &wasmtime::Error, state: &State) -> (Option<Kind>, Fault) {
    if state.over {
        (Some(Kind::Memory), Fault::Memory)
    } else if e.downcast_ref::<Trap>() != Some(&Trap::Interrupt) {
        (Some(Kind::Trap), Fault::Trap(format!("{e:#}")))
    } else if state.stalled {
        (None, Fault::Stalled)
    } else {
        (Some(Kind::Timeout), Fault::Timeout)
    }
}

/// Advances the epoch from the `told` milliseconds it stands at to those that
/// `elapsed`: a sleep the machine ends late, as Windows and a busy machine do,
/// must not stretch the limits of the calls counted in ticks.
fn advance(engine: &Engine, told: u64, elapsed: Duration) -> u64 {
    let now = ticks(elapsed);
    (told..now).for_each(|_| engine.increment_epoch());
    now
}

/// A time in ticks: whole milliseconds, as the ticker counts them.
fn ticks(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests;
