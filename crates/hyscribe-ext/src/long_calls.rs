// SPDX-License-Identifier: AGPL-3.0-or-later

//! Longer calls for checked requests (ADR 0022). Only the dispatcher names
//! a handler. A hook fired by a guest cannot turn into a form or Ajax post.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::manifest::{Kind, SDK_10, since, slug};
use crate::request::lock;
use crate::{Grants, Manifest, Superglobals};

pub(crate) const HEADING: &str = "Longer calls after a nonce check";
pub(crate) const LIMIT: Duration = Duration::from_secs(2);
pub(crate) const POST_COMMIT: Duration = Duration::from_millis(100);
const SLOTS: usize = 4;

pub(crate) fn words(name: &str) -> String {
    let handler = match form(name) {
        Some((hook, key, value)) => format!("the form with {key}={value} on {hook}"),
        None if name.starts_with('/') => format!("REST route {name}"),
        None => format!("Ajax action {name}"),
    };
    format!(
        "Allow {handler} up to 2 seconds after a nonce check. Other visitors may have to wait longer."
    )
}

/// An exact action and form field, Ajax hook or literal registered route.
fn valid(grants: &Grants, name: &str) -> bool {
    if let Some(path) = name.strip_prefix('/') {
        return path.split('/').all(slug)
            && grants.rest.iter().any(|ns| {
                path.strip_prefix(ns)
                    .is_some_and(|tail| tail.starts_with('/'))
            });
    }
    if let Some(action) = name.strip_prefix("wp_ajax_") {
        return slug(action) && grants.actions.contains(name);
    }
    form(name).is_some_and(|(hook, key, value)| {
        matches!(
            hook,
            "wp_loaded" | "parse_request" | "wp" | "template_redirect"
        ) && grants.actions.contains(hook)
            && slug(key)
            && slug(value)
    })
}

fn form(name: &str) -> Option<(&str, &str, &str)> {
    let (hook, field) = name.split_once(':')?;
    let (key, value) = field.split_once('=')?;
    Some((hook, key, value))
}

pub(crate) fn check(manifest: &Manifest) -> Result<(), String> {
    let names = &manifest.grants.long_calls;
    if names.is_empty() {
        return Ok(());
    }
    if manifest.kind != Kind::Plugin || !since(&manifest.sdk, SDK_10) {
        return Err("[hooks] long_calls needs a plugin of SDK 0.10 or later".into());
    }
    for name in names {
        if !valid(&manifest.grants, name) {
            return Err(format!("[hooks] long_calls has no such handler {name}"));
        }
        if manifest
            .requires
            .contains(&format!("hooks.long_calls:{name}"))
        {
            return Err(format!("a longer call for {name} must be optional"));
        }
    }
    Ok(())
}

/// Set by the HTTP dispatcher for a front end form or the plugin's Ajax action.
pub(crate) enum Post {
    Form,
    Ajax(String),
}

impl Post {
    pub(crate) fn matches(&self, grants: &Grants, hook: &str, sent: &Superglobals) -> bool {
        match self {
            Self::Ajax(asked) => hook == asked && grants.long_calls.contains(hook),
            Self::Form => grants.long_calls.iter().any(|name| {
                let Some((action, key, value)) = form(name) else {
                    return false;
                };
                action == hook
                    && sent
                        .post
                        .get_str(key)
                        .and_then(hyscribe_phpser::Value::as_bytes)
                        == Some(value.as_bytes())
            }),
        }
    }
}

thread_local! {
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// The earliest named handler deadline on this thread. A host
/// waiting for the database or an HTTP answer uses it too.
pub fn call_deadline() -> Option<Instant> {
    UNTIL.get()
}

/// Runs `run` with `until` as the earliest handler deadline on this thread.
pub fn within_deadline<R>(until: Instant, run: impl FnOnce() -> R) -> R {
    let _wait = Wait::enter(until);
    run()
}

pub(crate) struct Wait(Option<Instant>);

impl Wait {
    pub(crate) fn enter(until: Instant) -> Self {
        let outer = call_deadline();
        UNTIL.set(Some(outer.map_or(until, |at| at.min(until))));
        Self(outer)
    }
}

impl Drop for Wait {
    fn drop(&mut self) {
        UNTIL.set(self.0);
    }
}

/// Shared by all plugins and requests on the site's host, across reloads.
pub(crate) type Pool = Arc<Mutex<BTreeSet<IpAddr>>>;

/// Lives only for the callback, even when the store is reused.
pub(crate) struct Call {
    pool: Pool,
    client: IpAddr,
    admitted: bool,
    /// Elapsed wall deadline granted once after a commit finished past the
    /// call's limit, during which no write or HTTP request may start.
    committed_grace: Option<Duration>,
}

impl Call {
    pub(crate) fn new(pool: &Pool, sent: &Superglobals) -> Option<Self> {
        let (_, address) = sent.server.iter().find(|(key, _)| key == "REMOTE_ADDR")?;
        let client = std::str::from_utf8(address).ok()?.parse::<IpAddr>().ok()?;
        Some(Self {
            pool: pool.clone(),
            client: client.to_canonical(),
            admitted: false,
            committed_grace: None,
        })
    }

    pub(crate) fn pending(&self) -> bool {
        !self.admitted && self.committed_grace.is_none()
    }

    pub(crate) fn admit(&mut self) -> bool {
        if !self.admitted {
            let mut running = lock(&self.pool);
            self.admitted = running.len() < SLOTS && running.insert(self.client);
        }
        self.admitted
    }

    pub(crate) fn grant_grace(&mut self, elapsed: Duration) -> bool {
        if self.committed_grace.is_some() {
            return false;
        }
        self.committed_grace = Some(elapsed.saturating_add(POST_COMMIT));
        true
    }

    pub(crate) fn in_grace(&self) -> bool {
        self.committed_grace.is_some()
    }

    pub(crate) fn limit(&self) -> Duration {
        if let Some(until) = self.committed_grace {
            return until;
        }
        if self.admitted {
            LIMIT
        } else {
            crate::limits::CEILING.call()
        }
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        if self.admitted {
            lock(&self.pool).remove(&self.client);
        }
    }
}

#[cfg(test)]
mod tests;
