// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The SDK's interfaces built natively: the same functions and types the
//! bindings give a component, answered by the test host's state on this
//! thread (`crate::test`). Registrations are taken while it registers, as
//! in `init`, and refused otherwise; every other call but `options::get`
//! is refused while it registers, as the host refuses them in `init`.

use alloc::format;
use alloc::vec::Vec;

use crate::Value;
use crate::test::{State, with};
use types::{SdkError, Value as Wire};

/// Writes a wire type's `Debug` as the bindings write it: `Name::Case`.
macro_rules! wire_debug {
    ($name:ident { $($case:ident),* $(,)? }) => {
        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.write_str(match self {
                    $($name::$case => concat!(stringify!($name), "::", stringify!($case)),)*
                })
            }
        }
    };
}

pub mod types {
    //! `types`.

    use alloc::string::String;

    /// `value-kind`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ValueKind {
        /// `null`.
        Null,
        /// `boolean`.
        Boolean,
        /// `int`.
        Int,
        /// `float`.
        Float,
        /// `text`.
        Text,
        /// `json`.
        Json,
    }

    /// `value`.
    pub type Value = (ValueKind, i64, f64, String);

    /// `sdk-error`.
    #[derive(Clone, PartialEq, Eq)]
    pub enum SdkError {
        /// The manifest does not grant this.
        Denied(String),
        /// An argument the host does not accept.
        Invalid(String),
        /// The host could not do it.
        Failed(String),
    }

    impl core::fmt::Debug for SdkError {
        fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
            let (case, why) = match self {
                SdkError::Denied(why) => ("SdkError::Denied", why),
                SdkError::Invalid(why) => ("SdkError::Invalid", why),
                SdkError::Failed(why) => ("SdkError::Failed", why),
            };
            f.debug_tuple(case).field(why).finish()
        }
    }

    /// `object-kind`.
    #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub enum ObjectKind {
        /// `wp_postmeta`.
        Post,
        /// `wp_usermeta`.
        User,
        /// `wp_termmeta`.
        Term,
        /// `wp_commentmeta`.
        Comment,
    }

    wire_debug!(ObjectKind {
        Post,
        User,
        Term,
        Comment
    });
}

fn values(wire: &[Wire]) -> Vec<Value> {
    wire.iter().cloned().map(Value::__from_wit).collect()
}

fn value(wire: &Wire) -> Value {
    Value::__from_wit(wire.clone())
}

/// What the test host answers a call it was told to fail, and a call the
/// running host does not serve, as that host answers it.
fn failing(state: &State, call: &str) -> Result<(), SdkError> {
    if state.unserved.contains(call) {
        Err(SdkError::Failed(crate::test::NOT_SERVED.into()))
    } else if state.fails.contains(call) {
        Err(SdkError::Failed(format!("{call} failed in the test host")))
    } else {
        Ok(())
    }
}

/// A call made in a request: refused while registering, as in `init`.
fn live<T>(call: &str, run: impl FnOnce(&mut State) -> T) -> Result<T, SdkError> {
    with(|state| {
        if state.registering {
            return Err(SdkError::Failed("runs in a request, not in init".into()));
        }
        failing(state, call).map(|()| run(state))
    })
}

/// A registration: taken while registering only.
fn registering(call: &str, run: impl FnOnce(&mut State)) -> Result<(), SdkError> {
    with(|state| {
        if !state.registering {
            return Err(SdkError::Denied("registered in init only".into()));
        }
        failing(state, call).map(|()| run(state))
    })
}

pub mod hooks {
    //! `hooks`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::{SdkError, Value as Wire};
    use super::{live, registering, values};
    use crate::test::{Added, with};

    /// `hook-kind`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum HookKind {
        /// `add_action()`.
        Action,
        /// `add_filter()`.
        Filter,
    }

    wire_debug!(HookKind { Action, Filter });

    /// `link`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Link {
        /// The plugin's own callback.
        Mine(u32),
        /// Another callback, a step the host runs.
        Others(u32),
    }

    pub fn add(
        hook: &str,
        kind: HookKind,
        callback: u32,
        priority: i32,
        accepted_args: u32,
    ) -> Result<(), SdkError> {
        registering("hooks.add", |state| {
            state.add(
                hook,
                priority,
                Added::Mine {
                    action: kind == HookKind::Action,
                    callback,
                    accepted_args,
                },
            );
        })
    }

    pub fn remove(hook: &str, callback: u32, priority: i32) -> bool {
        with(|state| state.remove(hook, callback, priority))
    }

    pub fn chain(hook: &str) -> Result<(u64, Vec<Link>), SdkError> {
        live("hooks.chain", |state| state.chain(hook))
    }

    pub fn run_step(token: u64, step: u32, args: &[Wire]) -> Result<Wire, SdkError> {
        let found = live("hooks.run-step", |state| state.step(token, step))?;
        let (hook, callback) = found.ok_or(SdkError::Invalid("no such step".into()))?;
        let answer = crate::test::fired(&hook, || callback(values(args)));
        Ok(answer.__to_wit())
    }

    pub fn print_step(token: u64, step: u32, args: &[Wire]) -> Result<Wire, SdkError> {
        run_step(token, step, args)
    }

    pub fn current() -> Option<String> {
        with(|state| state.current.last().cloned())
    }

    pub fn did_action(hook: &str) -> u32 {
        with(|state| state.did.get(hook).copied().unwrap_or_default())
    }

    pub fn remove_core(hook: &str, function: &str, priority: i32) -> Result<bool, SdkError> {
        live("hooks.remove-core", |state| {
            state
                .core_removed
                .insert((hook.into(), function.into(), priority))
        })
    }

    pub fn restore_core(hook: &str, function: &str, priority: i32) -> Result<bool, SdkError> {
        live("hooks.restore-core", |state| {
            state
                .core_removed
                .remove(&(hook.into(), function.into(), priority))
        })
    }
}

pub mod options {
    //! `options`.

    use super::types::{SdkError, Value as Wire};
    use super::{failing, live, value, with};

    /// Also in `init`, as the host answers it there.
    pub fn get(name: &str) -> Result<Option<Wire>, SdkError> {
        with(|state| {
            failing(state, "options.get")?;
            Ok(state.options.get(name).map(crate::Value::__to_wit))
        })
    }

    pub fn update(name: &str, value: &Wire, _: Option<bool>) -> Result<bool, SdkError> {
        live("options.update", |state| {
            let value = super::value(value);
            state.options.insert(name.into(), value.clone()) != Some(value)
        })
    }

    pub fn add(name: &str, given: &Wire, _: Option<bool>) -> Result<bool, SdkError> {
        live("options.add", |state| {
            let added = !state.options.contains_key(name);
            if added {
                state.options.insert(name.into(), value(given));
            }
            added
        })
    }

    pub fn delete(name: &str) -> Result<bool, SdkError> {
        live("options.delete", |state| {
            state.options.remove(name).is_some()
        })
    }
}

pub mod meta {
    //! `meta`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::{ObjectKind, SdkError, Value as Wire};
    use super::{live, registering, value};

    pub fn get(kind: ObjectKind, id: u64, key: &str) -> Result<Vec<Wire>, SdkError> {
        live("meta.get", |state| {
            let held = state.meta.get(&(kind, id, key.into()));
            held.into_iter()
                .flatten()
                .map(crate::Value::__to_wit)
                .collect()
        })
    }

    pub fn add(
        kind: ObjectKind,
        id: u64,
        key: &str,
        given: &Wire,
        unique: bool,
    ) -> Result<Option<u64>, SdkError> {
        live("meta.add", |state| {
            let held = state.meta.entry((kind, id, key.into())).or_default();
            if unique && !held.is_empty() {
                return None;
            }
            held.push(value(given));
            state.meta_id += 1;
            Some(state.meta_id)
        })
    }

    pub fn update(
        kind: ObjectKind,
        id: u64,
        key: &str,
        given: &Wire,
        previous: Option<&Wire>,
    ) -> Result<bool, SdkError> {
        live("meta.update", |state| {
            let (given, previous) = (value(given), previous.map(value));
            let held = state.meta.entry((kind, id, key.into())).or_default();
            if held.is_empty() {
                held.push(given);
                return true;
            }
            let mut changed = false;
            for each in held.iter_mut() {
                if previous.as_ref().is_none_or(|previous| previous == each) && *each != given {
                    *each = given.clone();
                    changed = true;
                }
            }
            changed
        })
    }

    pub fn delete(
        kind: ObjectKind,
        id: u64,
        key: &str,
        given: Option<&Wire>,
    ) -> Result<bool, SdkError> {
        live("meta.delete", |state| {
            let given = given.map(value);
            let held = state.meta.entry((kind, id, key.into())).or_default();
            let before = held.len();
            held.retain(|each| given.as_ref().is_some_and(|given| given != each));
            held.len() != before
        })
    }

    pub fn register(
        kind: ObjectKind,
        subtype: &str,
        key: &str,
        args: &str,
    ) -> Result<(), SdkError> {
        registering("meta.register", |state| {
            let names = [subtype, key, args].map(String::from);
            state.meta_keys.push((kind, names));
        })
    }
}

pub mod content {
    //! `content`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::registering;
    use super::types::SdkError;

    pub fn register_post_type(name: &str, args: &str) -> Result<(), SdkError> {
        registering("content.register-post-type", |state| {
            state.post_types.push((name.into(), args.into()));
        })
    }

    pub fn register_taxonomy(
        name: &str,
        object_types: &[String],
        args: &str,
    ) -> Result<(), SdkError> {
        registering("content.register-taxonomy", |state| {
            let object_types: Vec<String> = object_types.to_vec();
            state
                .taxonomies
                .push((name.into(), object_types, args.into()));
        })
    }

    pub fn register_post_status(name: &str, args: &str) -> Result<(), SdkError> {
        registering("content.register-post-status", |state| {
            state.post_statuses.push((name.into(), args.into()));
        })
    }

    pub fn add_post_type_support(post_type: &str, feature: &str) -> Result<(), SdkError> {
        registering("content.add-post-type-support", |state| {
            state
                .type_supports
                .push((post_type.into(), feature.into(), true));
        })
    }

    pub fn remove_post_type_support(post_type: &str, feature: &str) -> Result<(), SdkError> {
        registering("content.remove-post-type-support", |state| {
            state
                .type_supports
                .push((post_type.into(), feature.into(), false));
        })
    }
}

pub mod query {
    //! `query`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    /// `post`.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Post {
        pub id: u64,
        pub post_type: String,
        pub status: String,
        pub author: u64,
        pub parent: u64,
        pub menu_order: i32,
        pub name: String,
        pub title: String,
        pub content: String,
        pub excerpt: String,
        pub date_gmt: String,
        pub modified_gmt: String,
    }

    /// `found`.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Found {
        pub posts: Vec<Post>,
        pub total: u64,
        pub max_pages: u32,
    }

    pub fn posts(args: &str) -> Result<Found, SdkError> {
        live("query.posts", |state| {
            state.queries.push(args.into());
            state.found.clone()
        })
    }

    pub fn get_post(id: u64) -> Result<Option<Post>, SdkError> {
        live("query.get-post", |state| {
            state.posts.iter().find(|post| post.id == id).cloned()
        })
    }
}

pub mod rest {
    //! `rest`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::registering;
    use super::types::SdkError;

    /// `route`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Route {
        pub namespace: String,
        pub path: String,
        pub methods: Vec<String>,
        pub callback: u32,
        pub permission: u32,
        pub args: String,
        pub allow_batch: bool,
    }

    pub fn register(route: &Route) -> Result<(), SdkError> {
        registering("rest.register", |state| state.routes.push(route.clone()))
    }
}

pub mod rest_routes {
    //! `rest-routes`.

    use super::registering;
    use super::rest::Route;
    use super::types::SdkError;

    pub fn register(route: &Route, schema: &str, override_: bool) -> Result<(), SdkError> {
        registering("rest-routes.register", |state| {
            state.routes.push(route.clone());
            state.route_options.push((schema.into(), override_));
        })
    }
}

pub mod shortcodes {
    //! `shortcodes`.

    use super::registering;
    use super::types::SdkError;
    use crate::test::with;

    pub fn add(tag: &str, callback: u32) -> Result<(), SdkError> {
        registering("shortcodes.add", |state| {
            state.shortcodes.push((tag.into(), callback));
        })
    }

    pub fn remove(tag: &str) -> bool {
        with(|state| {
            let before = state.shortcodes.len();
            state.shortcodes.retain(|(added, _)| added != tag);
            state.shortcodes.len() != before
        })
    }
}

pub mod blocks {
    //! `blocks`.

    use alloc::string::String;

    use super::types::{SdkError, Value as Wire};
    use super::{live, registering, value};
    use crate::blocks::Piece;

    pub fn register(path: &str, render: Option<u32>) -> Result<(), SdkError> {
        registering("blocks.register", |state| {
            state.blocks.push((path.into(), render));
        })
    }

    pub fn register_skipping_inner(path: &str, render: u32) -> Result<(), SdkError> {
        registering("blocks.register-skipping-inner", |state| {
            state.blocks.push((path.into(), Some(render)));
        })
    }

    pub fn compose_html(html: &[u8]) -> Result<(), SdkError> {
        composed(Piece::Html(html.into()))
    }

    pub fn compose_inner(context: &[(String, Wire)]) -> Result<(), SdkError> {
        let entry = |(name, given): &(String, Wire)| (name.clone(), value(given));
        composed(Piece::Inner(context.iter().map(entry).collect()))
    }

    pub fn compose_blocks(text: &str) -> Result<(), SdkError> {
        composed(Piece::Blocks(text.into()))
    }

    pub fn do_blocks(text: &[u8]) -> Result<Vec<u8>, SdkError> {
        let text = String::from_utf8_lossy(text).into_owned();
        live("blocks.do-blocks", |state| {
            state.done_blocks.get(&text).cloned().unwrap_or_default()
        })
    }

    fn composed(piece: Piece) -> Result<(), SdkError> {
        live("blocks.compose", |state| state.composed.push(piece))
    }
}

pub mod assets {
    //! `assets`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;
    use crate::test::RegisteredModule;

    /// `asset-kind`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum AssetKind {
        /// A script.
        Script,
        /// A style.
        Style,
    }

    wire_debug!(AssetKind { Script, Style });

    /// `asset`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Asset {
        pub kind: AssetKind,
        pub handle: String,
        pub src: String,
        pub deps: Vec<String>,
        pub version: Option<String>,
        pub placement: String,
    }

    pub fn register(asset: &Asset) -> Result<(), SdkError> {
        live("assets.register", |state| state.assets.push(asset.clone()))
    }

    pub fn enqueue(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        live("assets.enqueue", |state| {
            state.enqueued.push((kind, handle.into()));
        })
    }

    pub fn add_inline(
        kind: AssetKind,
        handle: &str,
        data: &str,
        before: bool,
    ) -> Result<(), SdkError> {
        live("assets.add-inline", |state| {
            state
                .inline
                .push((kind, handle.into(), data.into(), before));
        })
    }

    pub fn add_data(
        kind: AssetKind,
        handle: &str,
        key: &str,
        value: &str,
    ) -> Result<bool, SdkError> {
        live("assets.add-data", |state| {
            state
                .data
                .push((kind, handle.into(), key.into(), value.into()));
            true
        })
    }

    pub fn set_script_translations(
        handle: &str,
        domain: &str,
        path: Option<&str>,
    ) -> Result<bool, SdkError> {
        live("assets.set-script-translations", |state| {
            let path = path.map(Into::into);
            state
                .translations
                .push((handle.into(), domain.into(), path));
            true
        })
    }

    /// Keeps the call in `localized`: true for a handle registered.
    pub fn localize(handle: &str, name: &str, l10n: &str) -> Result<bool, SdkError> {
        live("assets.localize", |state| {
            state
                .localized
                .push((handle.into(), name.into(), l10n.into()));
            state.assets.iter().any(|asset| asset.handle == handle)
        })
    }

    pub fn dequeue(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        live("assets.dequeue", |state| {
            state
                .enqueued
                .retain(|queued| *queued != (kind, handle.into()));
        })
    }

    pub fn deregister(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        live("assets.deregister", |state| {
            state
                .assets
                .retain(|asset| (asset.kind, asset.handle.as_str()) != (kind, handle));
        })
    }

    pub fn register_module(
        id: &str,
        src: &str,
        deps: &[(String, bool)],
        version: Option<&str>,
        in_footer: bool,
        fetchpriority: &str,
    ) -> Result<(), SdkError> {
        live("assets.register-module", |state| {
            state.modules.push(RegisteredModule {
                id: id.into(),
                src: src.into(),
                deps: deps.to_vec(),
                version: version.map(Into::into),
                in_footer,
                fetchpriority: fetchpriority.into(),
            });
        })
    }

    pub fn enqueue_module(id: &str) -> Result<(), SdkError> {
        live("assets.enqueue-module", |state| {
            state.module_queue.push(id.into());
        })
    }

    /// `registered` and `enqueued` from what the plugin registered and
    /// enqueued; any other status is not.
    pub fn is(kind: AssetKind, handle: &str, status: &str) -> Result<bool, SdkError> {
        live("assets.is", |state| match status {
            "registered" => state
                .assets
                .iter()
                .any(|a| (a.kind, a.handle.as_str()) == (kind, handle)),
            "enqueued" => state.enqueued.contains(&(kind, handle.into())),
            _ => false,
        })
    }
}

pub mod cron {
    //! `cron`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::{SdkError, Value as Wire};
    use super::{live, values};
    use crate::test::Event;

    pub fn schedule(
        timestamp: i64,
        recurrence: Option<&str>,
        hook: &str,
        args: &[Wire],
    ) -> Result<(), SdkError> {
        live("cron.schedule", |state| {
            state.events.push(Event {
                timestamp,
                recurrence: recurrence.map(Into::into),
                hook: hook.into(),
                args: values(args),
            });
        })
    }

    pub fn unschedule(hook: &str, args: &[Wire]) -> Result<u32, SdkError> {
        live("cron.unschedule", |state| {
            let args = values(args);
            let before = state.events.len();
            state
                .events
                .retain(|event| event.hook != hook || event.args != args);
            u32::try_from(before - state.events.len()).unwrap_or(u32::MAX)
        })
    }

    pub fn schedules() -> Vec<(String, u32)> {
        let core = [
            ("hourly", 3_600),
            ("twicedaily", 43_200),
            ("daily", 86_400),
            ("weekly", 604_800),
        ];
        let mut all: Vec<(String, u32)> = core.iter().map(|(n, s)| ((*n).into(), *s)).collect();
        let own = live("cron.schedules", |state| state.schedules.clone());
        all.extend(own.unwrap_or_default());
        all
    }

    pub fn next(hook: &str, args: &[Wire]) -> Option<i64> {
        let args = values(args);
        let found = live("cron.next", |state| {
            let matching = state.events.iter();
            let matching = matching.filter(|event| event.hook == hook && event.args == args);
            matching.map(|event| event.timestamp).min()
        });
        found.ok().flatten()
    }
}

pub mod mail {
    //! `mail`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    /// `message`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Message {
        pub to: Vec<String>,
        pub subject: String,
        pub body: String,
        pub headers: Vec<String>,
        pub attachments: Vec<String>,
    }

    pub fn send(message: &Message) -> Result<bool, SdkError> {
        live("mail.send", |state| {
            state.mails.push(message.clone());
            true
        })
    }
}

pub mod auth {
    //! `auth`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::Value as Wire;

    pub fn current_user() -> u64 {
        live("auth.current-user", |state| state.user).unwrap_or_default()
    }

    pub fn user_can(capability: &str, _: &[Wire]) -> bool {
        live("auth.user-can", |state| {
            let asked = state.meta_caps.get(capability).cloned();
            let asked = asked.unwrap_or_else(|| alloc::vec![capability.into()]);
            asked.iter().all(|cap| state.caps.contains(cap))
        })
        .unwrap_or_default()
    }

    pub fn map_meta_cap(capability: &str, caps: &[String]) -> Result<(), super::types::SdkError> {
        super::registering("auth.map-meta-cap", |state| {
            state.meta_caps.insert(capability.into(), caps.to_vec());
        })
    }

    pub fn set_guest_nonce_subject(subject: &str) -> Result<(), super::types::SdkError> {
        live("auth.set-guest-nonce-subject", |state| {
            state.guest = Some(subject.into());
        })
    }

    pub fn create_nonce(action: &str) -> String {
        live("auth.create-nonce", |_| format!("nonce-{action}")).unwrap_or_default()
    }

    pub fn verify_nonce(nonce: &str, action: &str) -> u8 {
        let made = create_nonce(action);
        u8::from(!made.is_empty() && made == nonce)
    }
}

pub mod i18n {
    //! `i18n`: the text as given, as with no translation loaded.

    use alloc::string::String;

    pub fn translate(text: &str, _: Option<&str>) -> String {
        text.into()
    }

    pub fn translate_plural(single: &str, plural: &str, number: u64, _: Option<&str>) -> String {
        if number == 1 { single } else { plural }.into()
    }
}

pub mod transients {
    //! `transients`.

    use super::types::{SdkError, Value as Wire};
    use super::{live, value};

    pub fn get(name: &str, site: bool) -> Result<Option<Wire>, SdkError> {
        live("transients.get", |state| {
            let held = state.transients.get(&(site, name.into()));
            held.map(|(value, _)| value.__to_wit())
        })
    }

    pub fn set(name: &str, given: &Wire, expiration: i64, site: bool) -> Result<bool, SdkError> {
        live("transients.set", |state| {
            let held = (value(given), expiration);
            state.transients.insert((site, name.into()), held);
            true
        })
    }

    pub fn delete(name: &str, site: bool) -> Result<bool, SdkError> {
        live("transients.delete", |state| {
            state.transients.remove(&(site, name.into())).is_some()
        })
    }
}

pub mod roles {
    //! `roles`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    pub fn get(role: &str) -> Result<Option<Vec<(String, bool)>>, SdkError> {
        live("roles.get", |state| {
            state.roles.get(role).map(|(_, caps)| caps.clone())
        })
    }

    pub fn add(role: &str, display_name: &str, caps: &[(String, bool)]) -> Result<bool, SdkError> {
        live("roles.add", |state| {
            let added = !state.roles.contains_key(role);
            if added {
                state
                    .roles
                    .insert(role.into(), (display_name.into(), caps.to_vec()));
                state.role_order.push(role.into());
            }
            added
        })
    }

    pub fn remove(role: &str) -> Result<bool, SdkError> {
        live("roles.remove", |state| {
            state.role_order.retain(|held| held != role);
            state.roles.remove(role).is_some()
        })
    }

    pub fn add_from(role: &str, display_name: &str, from: &str) -> Result<bool, SdkError> {
        live("roles.add-from", |state| {
            let copied = state.roles.get(from).map(|(_, caps)| caps.clone());
            let added = !state.roles.contains_key(role) && copied.is_some();
            if let (true, Some(caps)) = (added, copied) {
                state.roles.insert(role.into(), (display_name.into(), caps));
                state.role_order.push(role.into());
            }
            added
        })
    }

    pub fn sync(role: &str, from: &str) -> Result<bool, SdkError> {
        live("roles.sync", |state| {
            let source = state.roles.get(from).map(|(_, caps)| caps.clone());
            let (Some(source), Some((_, caps))) = (source, state.roles.get_mut(role)) else {
                return false;
            };
            for (cap, grant) in caps.iter_mut() {
                if let Some((_, value)) = source.iter().find(|(held, _)| held == cap) {
                    *grant = *value;
                }
            }
            true
        })
    }

    /// `before_last_bar( $text )`, as `translate_user_role()` strips old
    /// `'Role name|User role'` entries.
    fn before_last_bar(text: &str) -> &str {
        text.rsplit_once('|').map_or(text, |(before, _)| before)
    }

    /// `get_editable_roles()` (SDK 0.9): each role's slug and translated
    /// display name in `role_order`, followed by any placed in `roles`
    /// directly; denied to a visitor or a user without `edit_users`,
    /// `promote_users` or `manage_options`.
    pub fn editable() -> Result<Vec<(String, String)>, SdkError> {
        live("roles.editable", |state| {
            let caps = ["edit_users", "promote_users", "manage_options"];
            let can = |cap: &&str| state.caps.contains(*cap);
            if state.user == 0 || !caps.iter().any(can) {
                return Err(SdkError::Denied(
                    "editable roles need edit_users, promote_users or manage_options".into(),
                ));
            }
            let mut out = Vec::new();
            for slug in &state.role_order {
                if let Some((name, _)) = state.roles.get(slug) {
                    out.push((slug.clone(), before_last_bar(name).into()));
                }
            }
            for (slug, (name, _)) in &state.roles {
                if !state.role_order.contains(slug) {
                    out.push((slug.clone(), before_last_bar(name).into()));
                }
            }
            Ok(out)
        })
        .and_then(|listed| listed)
    }

    /// A role's capability given, denied, or taken away without a grant.
    fn cap(role: &str, cap: &str, grant: Option<bool>) -> Result<bool, SdkError> {
        live("roles.cap", |state| {
            let Some((_, caps)) = state.roles.get_mut(role) else {
                return false;
            };
            caps.retain(|(held, _)| held != cap);
            caps.extend(grant.map(|grant| (String::from(cap), grant)));
            true
        })
    }

    pub fn add_cap(role: &str, name: &str, grant: bool) -> Result<bool, SdkError> {
        cap(role, name, Some(grant))
    }

    pub fn remove_cap(role: &str, name: &str) -> Result<bool, SdkError> {
        cap(role, name, None)
    }
}

pub mod http {
    //! `http`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::SdkError;
    use crate::test::{Response, Sent};

    pub fn send(
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
        timeout: u32,
    ) -> Result<Response, SdkError> {
        let answer = live("http.send", |state| {
            state.sent.push(Sent {
                method: method.into(),
                url: url.into(),
                headers: headers.to_vec(),
                body: body.to_vec(),
                timeout,
            });
            state.responses.get(url).cloned()
        })?;
        answer.ok_or(SdkError::Failed(format!("no answer for {url}")))
    }

    /// The host of `url`, in lower case, when it is an HTTP or HTTPS URL.
    fn host_of(url: &str) -> Option<String> {
        let rest = url
            .strip_prefix("http://")
            .or_else(|| url.strip_prefix("https://"))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = authority.rsplit('@').next().unwrap_or_default();
        let host = host.split(':').next().unwrap_or_default();
        (!host.is_empty()).then(|| host.to_ascii_lowercase())
    }

    pub fn host_approved(url: &str) -> bool {
        let host = host_of(url);
        let approved = live("http.host-approved", |state| {
            host.is_some_and(|host| state.hosts.contains(&host))
        });
        approved.unwrap_or(false)
    }

    pub fn host_pending(url: &str) -> Option<String> {
        let host = host_of(url)?;
        let waiting = live("http.host-pending", |state| {
            state.dynamic_hosts && !state.hosts.contains(&host)
        });
        waiting.unwrap_or(false).then_some(host)
    }
}

pub mod template {
    //! `template`.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    /// `part-kind`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum PartKind {
        /// `get_header()`.
        Header,
        /// `get_footer()`.
        Footer,
        /// `get_sidebar()`.
        Sidebar,
        /// `get_template_part()`.
        TemplatePart,
    }

    wire_debug!(PartKind {
        Header,
        Footer,
        Sidebar,
        TemplatePart
    });

    pub fn have_posts() -> bool {
        live("template.have-posts", |state| {
            let more = state.looped < state.posts.len();
            if !more {
                state.in_loop = false;
            }
            more
        })
        .unwrap_or_default()
    }

    pub fn the_post() {
        let _ = live("template.the-post", |state| {
            state.in_loop = true;
            state.looped += 1;
        });
    }

    pub fn rewind_posts() {
        let _ = live("template.rewind-posts", |state| state.looped = 0);
    }

    pub fn reset_postdata() {
        let _ = live("template.reset-postdata", |state| state.resets += 1);
    }

    pub fn in_the_loop() -> bool {
        live("template.in-the-loop", |state| state.in_loop).unwrap_or_default()
    }

    pub fn conditional(name: &str, args: &[Wire]) -> Result<bool, SdkError> {
        held_conditional("template.conditional", name, args)
    }

    /// Whether the conditional tag `name` with `args` is held true, by its
    /// name and arguments as [`held`] keys them or by its name, for `call`.
    pub(super) fn held_conditional(
        call: &str,
        name: &str,
        args: &[Wire],
    ) -> Result<bool, SdkError> {
        let given = format!("{name}{:?}", super::values(args));
        let held = live(call, |state| {
            let served = !state.refused.contains(name);
            served.then(|| state.conditionals.contains(&given) || state.conditionals.contains(name))
        })?;
        held.ok_or_else(|| unserved(name))
    }

    /// A tag the test did not give an answer for.
    fn unserved(name: &str) -> SdkError {
        SdkError::Invalid(format!("{name} is not served by the test host"))
    }

    /// The answer held for the tag `name` with `args`, as `name(args)`
    /// with the arguments' debug form, or else for `name`.
    fn held<T: Clone>(
        answers: &alloc::collections::BTreeMap<String, T>,
        name: &str,
        args: &[Wire],
    ) -> Option<T> {
        let given = format!("{name}{:?}", super::values(args));
        answers.get(&given).or_else(|| answers.get(name)).cloned()
    }

    pub fn print(name: &str, args: &[Wire]) -> Result<Vec<u8>, SdkError> {
        let printed = live("template.print", |state| held(&state.printed, name, args))?;
        printed.ok_or_else(|| unserved(name))
    }

    pub fn get(name: &str, args: &[Wire]) -> Result<Wire, SdkError> {
        held_value("template.get", name, args)
    }

    /// The value held for `name` with `args`, for the call `call`.
    pub(super) fn held_value(call: &str, name: &str, args: &[Wire]) -> Result<Wire, SdkError> {
        let value = live(call, |state| held(&state.values, name, args))?;
        value
            .map(|value| value.__to_wit())
            .ok_or_else(|| unserved(name))
    }

    /// `locate_template()` over the theme's files: `{slug}-{name}.php`,
    /// then `{slug}.php`.
    pub fn part(_: PartKind, slug: &str, name: Option<&str>, _: &[Wire]) -> Option<String> {
        let named = name.map(|name| format!("{slug}-{name}.php"));
        let candidates = named.into_iter().chain([format!("{slug}.php")]);
        let found = live("template.part", |state| {
            let listed = |file: &String| state.templates.iter().any(|t| t.file == *file);
            candidates.into_iter().find(listed)
        });
        found.ok().flatten()
    }
}

pub mod context {
    //! `context` (SDK 0.6): answered from the answers held for `template`'s
    //! tags, the host's escaping and text functions among them.

    use super::template::{held_conditional, held_value};
    use super::types::{SdkError, Value as Wire};

    pub fn conditional(name: &str, args: &[Wire]) -> Result<bool, SdkError> {
        held_conditional("context.conditional", name, args)
    }

    pub fn get(name: &str, args: &[Wire]) -> Result<Wire, SdkError> {
        held_value("context.get", name, args)
    }
}

pub mod theme_setup {
    //! `theme-setup`.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::{SdkError, Value as Wire};
    use super::{live, registering, value, values};

    /// `template-file`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct TemplateFile {
        pub file: String,
        pub name: Option<String>,
        pub post_types: Vec<String>,
    }

    pub fn templates(files: &[TemplateFile]) -> Result<(), SdkError> {
        registering("theme-setup.templates", |state| {
            state.templates.extend_from_slice(files);
        })
    }

    pub fn add_support(feature: &str, args: &[Wire]) -> Result<(), SdkError> {
        live("theme-setup.add-support", |state| {
            state.supports.push((feature.into(), values(args)));
        })
    }

    pub fn remove_support(feature: &str) -> bool {
        live("theme-setup.remove-support", |state| {
            let before = state.supports.len();
            state.supports.retain(|(held, _)| held != feature);
            state.supports.len() != before
        })
        .unwrap_or_default()
    }

    pub fn register_nav_menus(locations: &[(String, String)]) -> Result<(), SdkError> {
        live("theme-setup.register-nav-menus", |state| {
            state.nav_menus.extend_from_slice(locations);
        })
    }

    /// `register_sidebar()`: `sidebar-N` as PHP numbers a sidebar given no
    /// id; the test host does not read the arguments.
    pub fn register_sidebar(args: &str) -> Result<String, SdkError> {
        live("theme-setup.register-sidebar", |state| {
            state.sidebars.push(args.into());
            format!("sidebar-{}", state.sidebars.len())
        })
    }

    pub fn add_image_size(
        name: &str,
        width: u32,
        height: u32,
        crop: &Wire,
    ) -> Result<(), SdkError> {
        live("theme-setup.add-image-size", |state| {
            state
                .image_sizes
                .push((name.into(), width, height, value(crop)));
        })
    }

    pub fn set_post_thumbnail_size(width: u32, height: u32, crop: &Wire) -> Result<(), SdkError> {
        live("theme-setup.set-post-thumbnail-size", |state| {
            state.thumbnail = Some((width, height, value(crop)));
        })
    }

    pub fn add_editor_style(files: &[String]) -> Result<(), SdkError> {
        live("theme-setup.add-editor-style", |state| {
            state.editor_styles.extend_from_slice(files);
        })
    }

    pub fn set_content_width(width: u32) -> Result<(), SdkError> {
        live("theme-setup.set-content-width", |state| {
            state.content_width = Some(width);
        })
    }

    pub fn register_block_style(block: &str, args: &str) -> Result<(), SdkError> {
        live("theme-setup.register-block-style", |state| {
            state.block_styles.push((block.into(), args.into()));
        })
    }

    pub fn register_block_pattern(name: &str, args: &str) -> Result<(), SdkError> {
        live("theme-setup.register-block-pattern", |state| {
            state.block_patterns.push((name.into(), args.into()));
        })
    }

    pub fn register_block_pattern_category(name: &str, args: &str) -> Result<(), SdkError> {
        live("theme-setup.register-block-pattern-category", |state| {
            state.pattern_categories.push((name.into(), args.into()));
        })
    }

    pub fn get_mod(name: &str, default: Option<&Wire>) -> Result<Option<Wire>, SdkError> {
        live("theme-setup.get-mod", |state| {
            let held = state.mods.get(name).map(crate::Value::__to_wit);
            held.or_else(|| default.cloned())
        })
    }

    pub fn set_mod(name: &str, given: &Wire) -> Result<bool, SdkError> {
        live("theme-setup.set-mod", |state| {
            state.mods.insert(name.into(), value(given));
            true
        })
    }

    pub fn remove_mod(name: &str) -> Result<bool, SdkError> {
        live("theme-setup.remove-mod", |state| {
            state.mods.remove(name).is_some()
        })
    }
}

pub mod customize {
    //! `customize`.

    use alloc::string::String;

    use super::live;
    use super::types::SdkError;
    use crate::test::Customized;

    /// `customize-kind`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum CustomizeKind {
        /// `add_panel()`.
        Panel,
        /// `add_section()`.
        Section,
        /// `add_setting()`.
        Setting,
        /// `add_control()`.
        Control,
        /// `add_partial()`.
        Partial,
    }

    wire_debug!(CustomizeKind {
        Panel,
        Section,
        Setting,
        Control,
        Partial
    });

    pub fn add(
        kind: CustomizeKind,
        id: &str,
        args: &str,
        callbacks: &[(String, u32)],
    ) -> Result<(), SdkError> {
        live("customize.add", |state| {
            state.customized.push(Customized {
                kind,
                id: id.into(),
                args: args.into(),
                callbacks: callbacks.to_vec(),
            });
        })
    }

    pub fn remove(kind: CustomizeKind, id: &str) -> bool {
        live("customize.remove", |state| {
            let before = state.customized.len();
            let same = |each: &Customized| each.kind == kind && each.id == id;
            state.customized.retain(|each| !same(each));
            state.customized.len() != before
        })
        .unwrap_or_default()
    }

    pub fn register_type(
        kind: CustomizeKind,
        name: &str,
        templates: &[String],
    ) -> Result<(), SdkError> {
        live("customize.register-type", |state| {
            let own = (kind, name.into(), templates.to_vec());
            state.customize_types.push(own);
        })
    }

    pub fn register_type_like(kind: CustomizeKind, name: &str, core: &str) -> Result<(), SdkError> {
        live("customize.register-type-like", |state| {
            let like = (kind, name.into(), alloc::vec![core.into()]);
            state.customize_types.push(like);
        })
    }

    pub fn change(kind: CustomizeKind, id: &str, args: &str) -> Result<(), SdkError> {
        live("customize.change", |state| {
            state.presented.push((kind, id.into(), args.into()));
        })
    }
}

pub mod admin {
    //! `admin`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::SdkError;
    use super::{failing, live, registering};
    use crate::test::{BarNode, Field, HelpTab, MetaBox, Section, Setting, Widget, with};

    /// `page`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct Page {
        pub parent: Option<String>,
        pub page_title: String,
        pub menu_title: String,
        pub capability: String,
        pub slug: String,
        pub callback: u32,
        pub icon: String,
        pub position: Option<i32>,
    }

    /// `piece`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Piece {
        /// `markup`.
        Markup(Vec<u8>),
        /// `call`.
        Call((u32, String)),
    }

    pub fn add_page(page: &Page) -> Result<(), SdkError> {
        registering("admin.add-page", |state| state.pages.push(page.clone()))
    }

    pub fn add_page_at(page: &Page, position: f64) -> Result<(), SdkError> {
        registering("admin.add-page-at", |state| {
            state.pages_at.push((page.clone(), position));
        })
    }

    pub fn remove_submenu_page(menu: &str, item: &str) -> Result<(), SdkError> {
        registering("admin.remove-submenu-page", |state| {
            state.hidden_items.push((menu.into(), item.into()));
        })
    }

    pub fn register_setting(
        group: &str,
        option: &str,
        args: &str,
        sanitize: Option<u32>,
    ) -> Result<(), SdkError> {
        registering("admin.register-setting", |state| {
            state.settings.push(Setting {
                group: group.into(),
                option: option.into(),
                args: args.into(),
                sanitize,
            });
        })
    }

    pub fn add_section(
        id: &str,
        title: &str,
        callback: Option<u32>,
        page: &str,
    ) -> Result<(), SdkError> {
        registering("admin.add-section", |state| {
            state.sections.push(Section {
                id: id.into(),
                title: title.into(),
                callback,
                page: page.into(),
            });
        })
    }

    pub fn add_field(
        id: &str,
        title: &str,
        callback: u32,
        page: &str,
        section: &str,
        args: &str,
    ) -> Result<(), SdkError> {
        registering("admin.add-field", |state| {
            state.fields.push(Field {
                id: id.into(),
                title: title.into(),
                callback,
                page: page.into(),
                section: section.into(),
                args: args.into(),
            });
        })
    }

    pub fn add_dashboard_widget(
        id: &str,
        name: &str,
        callback: u32,
        capability: &str,
        context: &str,
        priority: &str,
    ) -> Result<(), SdkError> {
        registering("admin.add-dashboard-widget", |state| {
            state.dashboard_widgets.push(Widget {
                id: id.into(),
                name: name.into(),
                callback,
                capability: capability.into(),
                context: context.into(),
                priority: priority.into(),
            });
        })
    }

    pub fn add_meta_box(
        id: &str,
        title: &str,
        callback: u32,
        screens: &[String],
        context: &str,
        priority: &str,
    ) -> Result<(), SdkError> {
        with(|state| {
            failing(state, "admin.add-meta-box").map(|()| {
                state.meta_boxes.push(MetaBox {
                    id: id.into(),
                    title: title.into(),
                    callback,
                    screens: screens.to_vec(),
                    context: context.into(),
                    priority: priority.into(),
                });
            })
        })
    }

    pub fn remove_meta_box(id: &str, screens: &[String], context: &str) -> Result<(), SdkError> {
        with(|state| {
            failing(state, "admin.remove-meta-box").map(|()| {
                let removed = (id.into(), screens.to_vec(), context.into());
                state.removed_meta_boxes.push(removed);
            })
        })
    }

    pub fn add_help_tab(
        id: &str,
        title: &str,
        content: &str,
        priority: i32,
    ) -> Result<(), SdkError> {
        live("admin.add-help-tab", |state| {
            state.help_tabs.push(HelpTab {
                id: id.into(),
                title: title.into(),
                content: content.into(),
                priority,
            });
        })
    }

    pub fn set_help_sidebar(content: &str) -> Result<(), SdkError> {
        live("admin.set-help-sidebar", |state| {
            state.help_sidebar = Some(content.into());
        })
    }

    pub fn add_bar_node(
        id: &str,
        parent: &str,
        title: &str,
        href: &str,
        capability: &str,
        screens: &str,
        priority: i32,
    ) -> Result<(), SdkError> {
        registering("admin.add-bar-node", |state| {
            state.bar_nodes.push(BarNode {
                id: id.into(),
                parent: parent.into(),
                title: title.into(),
                href: href.into(),
                capability: capability.into(),
                screens: screens.into(),
                priority,
                class: String::new(),
            });
        })
    }

    pub fn set_bar_node_class(id: &str, class: &str) -> Result<(), SdkError> {
        registering("admin.set-bar-node-class", |state| {
            for node in state.bar_nodes.iter_mut().filter(|node| node.id == id) {
                node.class = class.into();
            }
        })
    }

    pub fn sections(page: &str) -> Vec<Piece> {
        with(|state| state.pieces.get(page).cloned().unwrap_or_default())
    }

    pub fn settings_fields(group: &str) -> Result<Vec<u8>, SdkError> {
        live("admin.settings-fields", |state| {
            let named = alloc::format!("settings_fields[{group}]");
            state.printed.get(&named).cloned().unwrap_or_default()
        })
    }

    pub fn wp_die(message: &str, title: &str, status: u16) -> Result<(), SdkError> {
        live("admin.wp-die", |state| {
            let died = crate::test::Answer::Died(message.into(), title.into(), status);
            state.answer = Some(died);
        })
    }

    pub fn add_settings_error(
        setting: &str,
        code: &str,
        message: &str,
        kind: &str,
    ) -> Result<(), SdkError> {
        live("admin.add-settings-error", |state| {
            let error = (setting.into(), code.into(), message.into(), kind.into());
            state.settings_errors.push(error);
        })
    }

    pub fn get_settings_errors(setting: &str) -> Vec<(String, String, String, String)> {
        with(|state| {
            let errors = state.settings_errors.iter();
            let named = errors.filter(|error| setting.is_empty() || error.0 == setting);
            named.cloned().collect()
        })
    }

    pub fn settings_errors(setting: &str) -> Vec<u8> {
        with(|state| {
            let any = state
                .settings_errors
                .iter()
                .any(|error| setting.is_empty() || error.0 == setting);
            match any {
                true => state.settings_notice.clone().into_bytes(),
                false => Vec::new(),
            }
        })
    }

    pub fn enqueue_media(post: Option<u64>) -> Result<(), SdkError> {
        with(|state| {
            if state.registering {
                return Err(SdkError::Failed("runs in a request, not in init".into()));
            }
            failing(state, "admin.enqueue-media")?;
            state.media.get_or_insert(post);
            Ok(())
        })
    }
}

pub mod block_patterns {
    //! `block-patterns`: `block_patterns` and `pattern_categories` hold what
    //! is registered.

    use super::live;
    use crate::SdkError;

    fn put(list: &mut Vec<(String, String)>, name: &str, args: &str) {
        list.retain(|(held, _)| held != name);
        list.push((name.into(), args.into()));
    }

    fn take(list: &mut Vec<(String, String)>, name: &str) -> bool {
        let before = list.len();
        list.retain(|(held, _)| held != name);
        list.len() < before
    }

    pub fn register(name: &str, args: &str) -> Result<(), SdkError> {
        live("block-patterns.register", |state| {
            put(&mut state.block_patterns, name, args)
        })
    }

    pub fn unregister(name: &str) -> Result<bool, SdkError> {
        live("block-patterns.unregister", |state| {
            take(&mut state.block_patterns, name)
        })
    }

    pub fn register_category(name: &str, args: &str) -> Result<(), SdkError> {
        live("block-patterns.register-category", |state| {
            put(&mut state.pattern_categories, name, args)
        })
    }

    pub fn unregister_category(name: &str) -> Result<bool, SdkError> {
        live("block-patterns.unregister-category", |state| {
            take(&mut state.pattern_categories, name)
        })
    }
}

pub mod interactivity {
    //! `interactivity`.

    use alloc::string::String;

    use super::live;
    use super::types::SdkError;

    /// What the test host answers: the data given, `[]` for a read.
    fn kept(kind: &str, namespace: &str, data: Option<&str>) -> Result<String, SdkError> {
        let call = alloc::format!("interactivity.{kind}");
        live(&call, |state| {
            state
                .interactivity
                .push((kind.into(), namespace.into(), data.map(Into::into)));
            data.unwrap_or("[]").into()
        })
    }

    pub fn state(namespace: &str, data: Option<&str>) -> Result<String, SdkError> {
        kept("state", namespace, data)
    }

    pub fn config(namespace: &str, data: Option<&str>) -> Result<String, SdkError> {
        kept("config", namespace, data)
    }

    pub fn derive(namespace: &str, path: &str, callback: u32) -> Result<(), SdkError> {
        live("interactivity.derive", |state| {
            state
                .derived
                .push((namespace.into(), path.into(), callback));
        })
    }
}

pub mod image_sizes {
    //! `image-sizes`.

    use super::types::{SdkError, Value as Wire};
    use super::{registering, value};

    pub fn add(name: &str, width: u32, height: u32, crop: &Wire) -> Result<(), SdkError> {
        registering("image-sizes.add", |state| {
            state
                .image_sizes
                .push((name.into(), width, height, value(crop)));
        })
    }
}

pub mod block_templates {
    //! `block-templates`.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::registering;
    use super::types::SdkError;

    /// `template-args`.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct TemplateArgs {
        pub title: Option<String>,
        pub description: Option<String>,
        pub content: Vec<u8>,
        pub post_types: Vec<String>,
    }

    pub fn register(name: &str, args: &TemplateArgs) -> Result<(), SdkError> {
        registering("block-templates.register", |state| {
            state.block_templates.push((name.into(), args.clone()));
        })
    }

    pub fn unregister(name: &str) -> Result<(), SdkError> {
        registering("block-templates.unregister", |state| {
            state.block_templates.retain(|(known, _)| known != name);
        })
    }

    /// `part-args`.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    #[allow(missing_docs)]
    pub struct PartArgs {
        pub title: Option<String>,
        pub description: Option<String>,
        pub area: Option<String>,
        pub content: Vec<u8>,
    }

    pub fn register_part(name: &str, args: &PartArgs) -> Result<(), SdkError> {
        registering("block-templates.register-part", |state| {
            state.block_template_parts.push((name.into(), args.clone()));
        })
    }
}

pub mod rewrite {
    //! `rewrite`.

    use alloc::string::String;

    use super::types::SdkError;
    use super::{live, registering};
    use crate::test::{Answer, with};

    pub fn add_rule(regex: &str, query: &str, top: bool) -> Result<(), SdkError> {
        registering("rewrite.add-rule", |state| {
            state.rules.push((regex.into(), query.into(), top));
        })
    }

    pub fn add_query_var(name: &str) -> Result<(), SdkError> {
        registering("rewrite.add-query-var", |state| {
            state.query_vars.push(name.into());
        })
    }

    pub fn add_endpoint(name: &str, places: u32, query_var: Option<&str>) -> Result<(), SdkError> {
        registering("rewrite.add-endpoint", |state| {
            state
                .endpoints
                .push((name.into(), places, query_var.map(String::from)));
        })
    }

    pub fn add_tag(tag: &str, regex: &str, query: &str) -> Result<(), SdkError> {
        registering("rewrite.add-tag", |state| {
            state.tags.push((tag.into(), regex.into(), query.into()));
        })
    }

    pub fn query_var(name: &str) -> Option<String> {
        with(|state| state.vars.get(name).cloned())
    }

    pub fn respond(status: u16, headers: &[(String, String)], body: &[u8]) -> Result<(), SdkError> {
        live("rewrite.respond", |state| {
            state.answer = Some(Answer::Sent(status, headers.to_vec(), body.to_vec()));
        })
    }

    pub fn redirect(location: &str, status: u16, by: &str) -> Result<(), SdkError> {
        live("rewrite.redirect", |state| {
            state.answer = Some(Answer::Redirect(location.into(), status, by.into()));
        })
    }

    pub fn redirect_approved(url: &str) -> bool {
        let rest = url.strip_prefix("https://").unwrap_or_default();
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let host = host.to_ascii_lowercase();
        let approved = live("rewrite.redirect-approved", |state| {
            state.redirect_hosts.contains(&host)
        });
        approved.unwrap_or(false)
    }

    pub fn set_not_found() -> Result<(), SdkError> {
        live("rewrite.set-not-found", |state| {
            state.answer = Some(Answer::NotFound)
        })
    }
}

pub mod files {
    //! `files`.

    use alloc::format;
    use alloc::string::{String, ToString as _};
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;
    use crate::test::Answer;

    pub fn serve(
        path: &str,
        filename: &str,
        content_type: Option<&str>,
        inline: bool,
    ) -> Result<(), SdkError> {
        live("files.serve", |state| {
            let kind = content_type.map(String::from);
            state.answer = Some(Answer::File(path.into(), filename.into(), kind, inline));
        })
    }

    pub fn list(folder: &str) -> Result<Vec<(String, u64, u64)>, SdkError> {
        live("files.list", |state| {
            let prefix = format!("{folder}/");
            let modified = state.now.unsigned_abs();
            let kept = state.kept.iter();
            let named = kept.filter_map(|(path, bytes)| {
                let name = path
                    .strip_prefix(&prefix)
                    .filter(|name| !name.contains('/'))?;
                Some((name.to_string(), bytes.len() as u64, modified))
            });
            named.collect()
        })
    }

    pub fn read(path: &str, offset: u64, limit: u32) -> Result<Vec<u8>, SdkError> {
        let read = live("files.read", |state| {
            let bytes = state.kept.get(path)?;
            let from = usize::try_from(offset)
                .unwrap_or(usize::MAX)
                .min(bytes.len());
            let to = from.saturating_add(limit as usize).min(bytes.len());
            bytes.get(from..to).map(<[u8]>::to_vec)
        });
        read.and_then(|read| read.ok_or_else(|| SdkError::Failed(format!("{path} is not kept"))))
    }

    pub fn append(path: &str, bytes: &[u8], restart: bool) -> Result<u64, SdkError> {
        live("files.append", |state| {
            let file = state.kept.entry(path.into()).or_default();
            if restart {
                file.clear();
            }
            file.extend_from_slice(bytes);
            file.len() as u64
        })
    }

    pub fn keep_upload(tmp_name: &str, path: &str) -> Result<u64, SdkError> {
        let kept = live("files.keep-upload", |state| {
            let bytes = state.uploads.get(tmp_name).cloned()?;
            if state.kept.contains_key(path) {
                return None;
            }
            let size = bytes.len() as u64;
            state.kept.insert(path.into(), bytes);
            state.uploads.remove(tmp_name);
            Some(size)
        });
        let why = || SdkError::Failed(format!("{tmp_name} did not arrive or {path} is kept"));
        kept.and_then(|kept| kept.ok_or_else(why))
    }

    pub fn remove(path: &str) -> Result<bool, SdkError> {
        live("files.remove", |state| state.kept.remove(path).is_some())
    }
}

pub mod posts {
    //! `posts`.

    use super::live;
    use super::types::SdkError;

    /// Keeps `$postarr` in `inserted`: the post's ID is its place there.
    pub fn insert(postarr: &str) -> Result<u64, SdkError> {
        live("posts.insert", |state| {
            state.inserted.push(postarr.into());
            state.inserted.len() as u64
        })
    }
}

pub mod post_writes {
    //! `post-writes`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::SdkError;

    /// Keeps the call in `post_writes`: its place there, from 1.
    fn kept(call: &str, done: String) -> Result<u64, SdkError> {
        live(call, |state| {
            state.post_writes.push(done);
            state.post_writes.len() as u64
        })
    }

    /// Answers its place in `post_writes` as the post's ID.
    pub fn update(postarr: &str) -> Result<u64, SdkError> {
        kept("post-writes.update", format!("update {postarr}"))
    }

    pub fn trash(id: u64) -> Result<bool, SdkError> {
        kept("post-writes.trash", format!("trash {id}")).map(|_| true)
    }

    pub fn untrash(id: u64) -> Result<bool, SdkError> {
        kept("post-writes.untrash", format!("untrash {id}")).map(|_| true)
    }

    pub fn delete(id: u64, force: bool) -> Result<bool, SdkError> {
        kept("post-writes.delete", format!("delete {id} {force}")).map(|_| true)
    }
}

pub mod user_options {
    //! `user-options`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    /// Its meta key: the name under the `wp_` prefix unless global.
    fn key(name: &str, global: bool) -> String {
        format!("{}{name}", if global { "" } else { "wp_" })
    }

    /// From `user_options`, the site's own key first.
    pub fn get(name: &str) -> Result<Option<Wire>, SdkError> {
        live("user-options.get", |state| {
            let own = state.user_options.get(&key(name, false));
            own.or_else(|| state.user_options.get(name))
                .map(crate::Value::__to_wit)
        })
    }

    pub fn update(name: &str, value: &Wire, global: bool) -> Result<bool, SdkError> {
        live("user-options.update", |state| {
            let value = super::value(value);
            state.user_options.insert(key(name, global), value.clone()) != Some(value)
        })
    }
}

pub mod dates {
    //! `dates`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::{SdkError, Value as Wire, ValueKind};

    /// What `dates` holds for the call written as `call`, refused when none.
    fn dated(call: String) -> Result<String, SdkError> {
        let found = live("dates", |state| state.dates.get(&call).cloned());
        found?.ok_or(SdkError::Invalid(format!("the test host has no {call}")))
    }

    fn wire(text: String) -> Wire {
        (ValueKind::Text, 0, 0.0, text)
    }

    pub fn wp_date(format: &str, timestamp: Option<i64>) -> Result<String, SdkError> {
        dated(format!("wp_date({format:?}, {timestamp:?})"))
    }

    pub fn date_i18n(format: &str, timestamp: Option<i64>, gmt: bool) -> Result<Wire, SdkError> {
        dated(format!("date_i18n({format:?}, {timestamp:?}, {gmt})")).map(wire)
    }

    pub fn date_from_gmt(date: &str, format: &str) -> Result<String, SdkError> {
        dated(format!("get_date_from_gmt({date:?}, {format:?})"))
    }

    pub fn gmt_from_date(date: &str, format: &str) -> Result<String, SdkError> {
        dated(format!("get_gmt_from_date({date:?}, {format:?})"))
    }

    /// None where `dates` holds none.
    pub fn mysql2date(format: &str, date: &str, translate: bool) -> Result<Option<Wire>, SdkError> {
        let call = format!("mysql2date({format:?}, {date:?}, {translate})");
        live("dates", |state| state.dates.get(&call).cloned().map(wire))
    }
}

pub mod clock {
    //! `clock`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::{SdkError, Value as Wire, ValueKind};

    pub fn time() -> Result<i64, SdkError> {
        live("clock.time", |state| state.now)
    }

    /// `timestamp` and `U` from `now`, at `gmt_offset` unless `gmt`; a
    /// format from `times`, refused when it has none.
    pub fn current_time(kind: &str, gmt: bool) -> Result<Wire, SdkError> {
        let answer = live("clock.current-time", |state| match kind {
            "timestamp" | "U" => {
                let at = if gmt {
                    state.now
                } else {
                    state.now + state.gmt_offset
                };
                Ok((ValueKind::Int, at, 0.0, String::new()))
            }
            _ => match state.times.get(&(kind.into(), gmt)) {
                Some(time) => Ok((ValueKind::Text, 0, 0.0, time.clone())),
                None => Err(SdkError::Invalid(format!(
                    "the test host has no {kind} time"
                ))),
            },
        });
        answer.and_then(|answer| answer)
    }
}

pub mod superglobals {
    //! `superglobals`.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    pub fn server(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        live("superglobals.server", |state| {
            state.server.get(name).cloned()
        })?
        .ok_or(SdkError::Invalid(format!(
            "$_SERVER['{name}'] is not served"
        )))
    }

    pub fn post() -> Result<String, SdkError> {
        live("superglobals.post", |state| state.post.clone())
    }

    pub fn files() -> Result<String, SdkError> {
        live("superglobals.files", |state| state.files.clone())
    }

    pub fn get() -> Result<String, SdkError> {
        live("superglobals.get", |state| state.get.clone())
    }

    pub fn request() -> Result<String, SdkError> {
        live("superglobals.request", |state| state.request.clone())
    }

    pub fn cookie(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        live("superglobals.cookie", |state| {
            state.cookies.get(name).cloned()
        })
    }

    pub fn uploaded(tmp_name: &str) -> Option<Vec<u8>> {
        live("superglobals.uploaded", |state| {
            state.uploads.get(tmp_name).cloned()
        })
        .ok()
        .flatten()
    }
}

pub mod db {
    //! `db`.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    pub fn prefix() -> Result<String, SdkError> {
        live("db.prefix", |state| state.prefix.clone())
    }

    pub fn charset_collate() -> Result<String, SdkError> {
        live("db.charset-collate", |state| state.charset_collate.clone())
    }

    /// Keeps `queries` in `deltas` and answers `delta_answer`.
    pub fn delta(queries: &str) -> Result<Vec<String>, SdkError> {
        live("db.delta", |state| {
            state.deltas.push(queries.into());
            state.delta_answer.clone()
        })
    }

    pub fn drop_table(name: &str) -> Result<(), SdkError> {
        live("db.drop-table", |state| state.dropped.push(name.into()))
    }

    pub fn truncate_table(name: &str) -> Result<(), SdkError> {
        live("db.truncate-table", |state| {
            state.truncated.push(name.into())
        })
    }

    /// `piece`.
    pub type Piece = (String, Option<Vec<Wire>>);

    /// `answer`.
    pub type Answer = (
        String,
        Vec<String>,
        Vec<Vec<Option<Vec<u8>>>>,
        u64,
        u64,
        Option<String>,
    );

    /// A column: name, type, collation.
    pub type Column = (String, String, Option<String>);

    /// The columns of `table` in `columns`; a table not there fails.
    pub fn columns(table: &str) -> Result<Vec<Column>, SdkError> {
        live("db.columns", |state| state.columns.get(table).cloned())
            .and_then(|found| found.ok_or(SdkError::Failed(format!("no table {table}"))))
    }

    /// An index: name, columns and whether unique.
    pub type Index = (String, Vec<String>, bool);

    /// Whether `columns` has `table`.
    pub fn table_exists(table: &str) -> Result<bool, SdkError> {
        live("db.table-exists", |state| state.columns.contains_key(table))
    }

    /// Whether `table` of `columns` has `column`, as the server matches names.
    pub fn column_exists(table: &str, column: &str) -> Result<bool, SdkError> {
        live("db.column-exists", |state| {
            let columns = state.columns.get(table);
            columns.is_some_and(|all| all.iter().any(|c| c.0.eq_ignore_ascii_case(column)))
        })
    }

    /// The indexes `table_indexes` holds for `table`; a table without any
    /// fails.
    pub fn indexes(table: &str) -> Result<Vec<Index>, SdkError> {
        live("db.indexes", |state| {
            state.table_indexes.get(table).cloned()
        })
        .and_then(|found| found.ok_or(SdkError::Failed(format!("no table {table}"))))
    }

    /// Keeps the statement in `statements` and answers the next of
    /// `answers`, or no rows.
    pub fn query(statement: &[Piece]) -> Result<Answer, SdkError> {
        live("db.query", |state| {
            state.statements.push(statement.to_vec());
            state.answers.pop_front().unwrap_or(Ok(Answer::default()))
        })
        .and_then(|answer| answer)
    }
}

pub mod post_content {
    //! `post-content`.

    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    /// The content `contents` holds for post `id`.
    pub fn the_content(id: u64) -> Result<Option<Vec<u8>>, SdkError> {
        live("post-content.the-content", |state| {
            state.contents.get(&id).cloned()
        })
    }
}

pub mod urls {
    //! `urls`.

    use super::live;
    use super::types::SdkError;

    /// The post `urls` holds for `url`, 0 for none.
    pub fn url_to_postid(url: &str) -> Result<u64, SdkError> {
        live("urls.url-to-postid", |state| {
            state.urls.get(url).copied().unwrap_or_default()
        })
    }
}

pub mod attachments {
    //! `attachments`, from the test host's attachments by ID.

    use alloc::string::String;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    /// `image-source`.
    pub type ImageSrc = (String, u32, u32, bool);

    pub fn url_to_postid(url: &str) -> Result<u64, SdkError> {
        live("attachments.url-to-postid", |state| {
            let mut all = state.attachments.iter();
            all.find(|(_, found)| found.url == url)
                .map_or(0, |(id, _)| *id)
        })
    }

    pub fn url(id: u64) -> Result<Option<String>, SdkError> {
        live("attachments.url", |state| {
            state.attachments.get(&id).map(|found| found.url.clone())
        })
    }

    /// The size given by its name or its sides as JSON.
    pub fn image_src(id: u64, size: &Wire) -> Result<Option<ImageSrc>, SdkError> {
        live("attachments.image-src", |state| {
            let found = state.attachments.get(&id);
            found.and_then(|found| found.sizes.get(&size.3).cloned())
        })
    }

    pub fn metadata(id: u64) -> Result<Option<String>, SdkError> {
        live("attachments.metadata", |state| {
            state
                .attachments
                .get(&id)
                .map(|found| found.metadata.clone())
        })
    }

    pub fn thumbnail_id(post: u64) -> Result<u64, SdkError> {
        live("attachments.thumbnail-id", |state| {
            state.thumbnails.get(&post).copied().unwrap_or_default()
        })
    }

    pub fn image(id: u64, _: &Wire, _: &str) -> Result<String, SdkError> {
        live("attachments.image", |state| {
            let found = state.attachments.get(&id);
            found.map(|found| found.image.clone()).unwrap_or_default()
        })
    }
}

pub mod widgets {
    //! `widgets`: what `printed` holds for `dynamic_sidebar`.

    use alloc::format;
    use alloc::vec::Vec;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    /// `printed`'s `wp_registered_sidebars`, `[]` for none.
    pub fn registered_sidebars() -> Result<alloc::string::String, SdkError> {
        live("widgets.registered-sidebars", |state| {
            let held = state.printed.get("wp_registered_sidebars");
            held.map_or("[]".into(), |json| {
                alloc::string::String::from_utf8_lossy(json).into_owned()
            })
        })
    }

    /// `register_widget()`.
    pub fn register(
        id_base: &str,
        name: &str,
        class_name: &str,
        description: &str,
        render: u32,
    ) -> Result<(), SdkError> {
        super::registering("widgets.register", |state| {
            let text = |text: &str| alloc::string::String::from(text);
            state.widgets.push((
                text(id_base),
                text(name),
                text(class_name),
                text(description),
                render,
            ));
        })
    }

    /// A widget's `form()` and `update()`.
    pub fn register_form(id_base: &str, form: u32, update: u32) -> Result<(), SdkError> {
        super::registering("widgets.register-form", |state| {
            state.widget_forms.push((id_base.into(), form, update));
        })
    }

    /// `printed`'s `dynamic_sidebar[<index>]`, empty for none.
    pub fn dynamic_sidebar(index: &Wire) -> Result<Vec<u8>, SdkError> {
        let key = format!("dynamic_sidebar[{}]", index.3);
        live("widgets.dynamic-sidebar", |state| {
            state.printed.get(&key).cloned().unwrap_or_default()
        })
    }
}

pub mod plugin_templates {
    //! `plugin-templates`: a template is added while registering, the
    //! theme's parts are `printed`'s `theme-part[header]` and
    //! `theme-part[footer]`, each with its name's `-{name}` after the kind
    //! when one is given.

    use alloc::format;
    use alloc::vec::Vec;

    use super::types::SdkError;
    use super::{live, registering};

    /// `theme-part-kind`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum ThemePartKind {
        /// `get_header()`.
        Header,
        /// `get_footer()`.
        Footer,
    }

    wire_debug!(ThemePartKind { Header, Footer });

    pub fn add(file: &str, render: u32) -> Result<(), SdkError> {
        registering("plugin-templates.add", |state| {
            state.page_templates.push((file.into(), render));
        })
    }

    pub fn theme_part(kind: ThemePartKind, name: Option<&str>) -> Result<Vec<u8>, SdkError> {
        let kind = match kind {
            ThemePartKind::Header => "header",
            ThemePartKind::Footer => "footer",
        };
        part("plugin-templates.theme-part", kind, name)
    }

    pub fn get_sidebar(name: Option<&str>) -> Result<Vec<u8>, SdkError> {
        part("plugin-templates.get-sidebar", "sidebar", name)
    }

    fn part(call: &'static str, kind: &str, name: Option<&str>) -> Result<Vec<u8>, SdkError> {
        let key = match name {
            Some(name) => format!("theme-part[{kind}-{name}]"),
            None => format!("theme-part[{kind}]"),
        };
        live(call, |state| {
            state.printed.get(&key).cloned().unwrap_or_default()
        })
    }
}

pub mod main_query {
    //! `main-query`: `main_query` holds the query and what was added.

    use alloc::string::String;

    use super::types::{SdkError, Value as Wire};
    use super::{live, value};
    use crate::Value;

    pub fn get(name: &str) -> Result<Wire, SdkError> {
        live("main-query.get", |state| {
            let value = state.main_query.vars.get(name);
            value
                .cloned()
                .unwrap_or(Value::Text(String::new()))
                .__to_wit()
        })
    }

    pub fn set(name: &str, wire: &Wire) -> Result<(), SdkError> {
        live("main-query.set", |state| {
            state.main_query.vars.insert(name.into(), value(wire));
        })
    }

    pub fn is(name: &str) -> Result<bool, SdkError> {
        live("main-query.is", |state| {
            state.main_query.flags.contains(name)
        })
    }

    pub fn add_join(
        table: &str,
        alias: &str,
        on: &str,
        columns: &[String],
        left: bool,
    ) -> Result<(), SdkError> {
        live("main-query.add-join", |state| {
            let join = (
                table.into(),
                alias.into(),
                on.into(),
                columns.to_vec(),
                left,
            );
            state.main_query.joins.push(join);
        })
    }

    pub fn add_where(column: &str, compare: &str, wire: &Wire) -> Result<(), SdkError> {
        live("main-query.add-where", |state| {
            let condition = (column.into(), compare.into(), value(wire));
            state.main_query.wheres.push(condition);
        })
    }

    pub fn set_orderby(columns: &[(String, bool)]) -> Result<(), SdkError> {
        live("main-query.set-orderby", |state| {
            state.main_query.orderby = Some(columns.to_vec());
        })
    }

    pub fn add_where_children(
        table: &str,
        on: &str,
        conditions: &[(String, String, Wire)],
        child: &str,
    ) -> Result<(), SdkError> {
        live("main-query.add-where-children", |state| {
            let conditions = conditions
                .iter()
                .map(|(column, compare, wire)| (column.clone(), compare.clone(), value(wire)));
            let condition = (table.into(), on.into(), conditions.collect(), child.into());
            state.main_query.children.push(condition);
        })
    }
}

pub mod random {
    //! `random`: served while registering too. Bytes count up from
    //! `State::drawn`, a draw is its lower bound, a password `x`s.

    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::SdkError;
    use super::{failing, with};

    fn served<T>(
        call: &str,
        run: impl FnOnce(&mut crate::test::State) -> T,
    ) -> Result<T, SdkError> {
        with(|state| failing(state, call).map(|()| run(state)))
    }

    fn bounded(length: u32) -> Result<usize, SdkError> {
        match length <= 65_536 {
            true => Ok(length as usize),
            false => Err(SdkError::Invalid("at most 65536 at once".into())),
        }
    }

    pub fn random_bytes(length: u32) -> Result<Vec<u8>, SdkError> {
        let length = bounded(length)?;
        served("random.random-bytes", |state| {
            let bytes = (0..length).map(|at| state.drawn.wrapping_add(at as u8));
            let bytes: Vec<u8> = bytes.collect();
            state.drawn = state.drawn.wrapping_add(length as u8);
            bytes
        })
    }

    pub fn wp_rand(min: i64, max: i64) -> Result<i64, SdkError> {
        served("random.wp-rand", |_| min.min(max).saturating_abs())
    }

    pub fn wp_generate_password(length: u32, _: bool, _: bool) -> Result<String, SdkError> {
        let length = bounded(length)?;
        served("random.wp-generate-password", |_| "x".repeat(length))
    }

    pub fn wp_generate_uuid4() -> Result<String, SdkError> {
        served("random.wp-generate-uuid4", |_| {
            "00000000-0000-4000-8000-000000000000".into()
        })
    }

    pub fn microtime() -> (i64, u32) {
        with(|state| (state.now, 0))
    }

    pub fn hrtime() -> u64 {
        with(|state| u64::try_from(state.now).unwrap_or_default() * 1_000_000_000)
    }
}

pub mod constants {
    //! `constants`: from `State::values`' `constant[<name>]`, served while
    //! registering too.

    use alloc::format;

    use super::types::{SdkError, Value as Wire};
    use super::{failing, with};

    pub fn get(name: &str) -> Result<Option<Wire>, SdkError> {
        let key = format!("constant[{name}]");
        with(|state| {
            failing(state, "constants.get")?;
            Ok(state.values.get(&key).map(crate::Value::__to_wit))
        })
    }
}

pub mod uploads {
    //! `uploads`: each call kept in `State::placed`.

    use alloc::format;
    use alloc::string::String;

    use super::live;
    use super::types::{SdkError, Value as Wire};

    pub fn copy_file(source: &str, target: &str) -> Result<bool, SdkError> {
        let call = format!("copy {source} {target}");
        live("uploads.copy-file", |state| state.placed.push(call)).map(|()| true)
    }

    /// The attachment's ID is its call's place in `State::placed`.
    pub fn insert_attachment(attachment: &str, file: &str) -> Result<u64, SdkError> {
        let call = format!("insert {file} {attachment}");
        live("uploads.insert-attachment", |state| {
            state.placed.push(call);
            state.placed.len() as u64
        })
    }

    pub fn generate_attachment_metadata(id: u64, file: &str) -> Result<Wire, SdkError> {
        let call = format!("generate {id} {file}");
        live("uploads.generate-attachment-metadata", |state| {
            state.placed.push(call);
            crate::Value::Int(id as i64).__to_wit()
        })
    }

    pub fn protect_folder(folder: &str, htaccess: &str) -> Result<(), SdkError> {
        let call = format!("protect {folder} {htaccess}");
        live("uploads.protect-folder", |state| state.placed.push(call))
    }

    /// PHP's answer for a name no file of the request has.
    const NOT_UPLOADED: &str = "Specified file failed upload test.";

    /// The file `tmp_name` kept at `folder`, named as it arrived, and moved:
    /// a second call finds none.
    pub fn handle_upload(tmp_name: &str, folder: &str) -> Result<Result<String, String>, SdkError> {
        let call = format!("handle {tmp_name} {folder}");
        live("uploads.handle-upload", |state| {
            state.placed.push(call);
            match state.uploads.remove(tmp_name).is_some() {
                true => Ok(format!(
                    "{{\"file\":\"{folder}/{tmp_name}\",\"url\":\"/{folder}/{tmp_name}\",\"type\":\"text\\/plain\"}}"
                )),
                false => Err(NOT_UPLOADED.into()),
            }
        })
    }

    /// The bytes kept at `folder` as the name gives, as the host keeps them.
    pub fn sideload(
        folder: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<Result<String, String>, SdkError> {
        let call = format!("sideload {folder} {name} {}", bytes.len());
        live("uploads.sideload", |state| {
            state.placed.push(call);
            Ok(format!(
                "{{\"file\":\"{folder}/{name}\",\"url\":\"/{folder}/{name}\",\"type\":\"text\\/plain\"}}"
            ))
        })
    }

    pub fn put_file(path: &str, bytes: &[u8]) -> Result<bool, SdkError> {
        let call = format!("put {path} {}", bytes.len());
        live("uploads.put-file", |state| {
            state.placed.push(call);
            true
        })
    }

    pub fn read_handled(offset: u64, limit: u32) -> Result<Vec<u8>, SdkError> {
        live("uploads.read-handled", |state| {
            let rest = state.handled.iter().skip(offset as usize);
            rest.take(limit as usize).copied().collect()
        })
    }

    pub fn delete_file(path: &str) -> Result<bool, SdkError> {
        let call = format!("delete {path}");
        live("uploads.delete-file", |state| {
            state.placed.push(call);
            true
        })
    }

    /// The attachment's ID is its call's place in `State::placed`.
    pub fn media_handle_upload(
        tmp_name: &str,
        post_id: u64,
    ) -> Result<Result<u64, String>, SdkError> {
        let call = format!("media {tmp_name} {post_id}");
        live("uploads.media-handle-upload", |state| {
            state.placed.push(call);
            match state.uploads.remove(tmp_name).is_some() {
                true => Ok(state.placed.len() as u64),
                false => Err(NOT_UPLOADED.into()),
            }
        })
    }
}

pub mod images {
    //! `images`: each call kept in `State::edited`, answered with the
    //! code `State::edit_error` holds, if any.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::types::{SdkError, Value as Wire};
    use super::{live, value, values};

    /// `image-call`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum ImageCall {
        /// `resize()`.
        Resize,
        /// `crop()`.
        Crop,
        /// `rotate()`.
        Rotate,
        /// `flip()`.
        Flip,
        /// `set_quality()`.
        SetQuality,
        /// `maybe_exif_rotate()`.
        MaybeExifRotate,
    }

    wire_debug!(ImageCall {
        Resize,
        Crop,
        Rotate,
        Flip,
        SetQuality,
        MaybeExifRotate
    });

    /// `image-step`.
    pub type ImageStep = (ImageCall, Vec<Wire>);

    /// What a call keeps: the picture and each step with its arguments.
    fn asked(source: &Wire, steps: &[ImageStep]) -> String {
        let steps = steps.iter().map(|(call, args)| (call, values(args)));
        format!("{:?} {:?}", value(source), steps.collect::<Vec<_>>())
    }

    /// The array names the file and nothing else.
    pub fn save(
        source: &Wire,
        steps: &[ImageStep],
        file: &str,
    ) -> Result<Result<String, String>, SdkError> {
        let call = format!("save {} {file}", asked(source, steps));
        live("images.save", |state| {
            state.edited.push(call);
            match &state.edit_error {
                Some(code) => Err(code.clone()),
                None => Ok(crate::json::object(&[("file", &crate::json::string(file))])),
            }
        })
    }

    /// The attachment's ID is its call's place in `State::edited`.
    pub fn save_attachment(
        source: &Wire,
        steps: &[ImageStep],
        attachment: &str,
        name: Option<&str>,
    ) -> Result<Result<u64, String>, SdkError> {
        let call = format!("attach {} {attachment} {name:?}", asked(source, steps));
        live("images.save-attachment", |state| {
            state.edited.push(call);
            match &state.edit_error {
                Some(code) => Err(code.clone()),
                None => Ok(state.edited.len() as u64),
            }
        })
    }
}

pub mod headers {
    //! `headers`: what is sent is kept in `set_cookies` and `sent_headers`.

    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    pub fn set_cookie(name: &str, value: &[u8], expires: i64) -> Result<(), SdkError> {
        live("headers.set-cookie", |state| {
            let cookie = (name.into(), value.to_vec(), expires);
            state.set_cookies.push(cookie);
        })
    }

    /// The header `request_headers` holds, its case ignored.
    pub fn request(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        live("headers.request", |state| {
            let mut sent = state.request_headers.iter();
            let sent = sent.find(|(key, _)| key.eq_ignore_ascii_case(name));
            sent.map(|(_, value)| value.clone())
        })
    }

    pub fn send(name: &str, value: &str) -> Result<(), SdkError> {
        live("headers.send", |state| {
            state.sent_headers.push((name.into(), value.into()));
        })
    }

    pub fn nocache() -> Result<(), SdkError> {
        live("headers.nocache", |state| state.nocache = true)
    }
}

pub mod comments {
    //! `comments`: each call kept in `comments`, answering its place there.

    use alloc::format;
    use alloc::string::String;

    use super::types::{SdkError, Value as Wire};
    use super::{live, value};

    pub fn add_where(column: &str, compare: &str, wire: &Wire) -> Result<(), SdkError> {
        live("comments.add-where", |state| {
            let condition = (column.into(), compare.into(), value(wire));
            state.comment_wheres.push(condition);
        })
    }

    fn kept(done: String) -> Result<u64, SdkError> {
        live("comments", |state| {
            state.comments.push(done);
            state.comments.len() as u64
        })
    }

    pub fn insert(commentdata: &str) -> Result<u64, SdkError> {
        kept(format!("insert {commentdata}"))
    }

    pub fn new(commentdata: &str) -> Result<Result<u64, String>, SdkError> {
        kept(format!("new {commentdata}")).map(Ok)
    }

    pub fn set_status(id: u64, status: &str) -> Result<bool, SdkError> {
        kept(format!("status {id} {status}")).map(|_| true)
    }

    pub fn delete(id: u64, force: bool) -> Result<bool, SdkError> {
        kept(format!("delete {id} {force}")).map(|_| true)
    }

    pub fn spam(id: u64) -> Result<bool, SdkError> {
        kept(format!("spam {id}")).map(|_| true)
    }

    pub fn unspam(id: u64) -> Result<bool, SdkError> {
        kept(format!("unspam {id}")).map(|_| true)
    }

    pub fn trash(id: u64) -> Result<bool, SdkError> {
        kept(format!("trash {id}")).map(|_| true)
    }

    pub fn untrash(id: u64) -> Result<bool, SdkError> {
        kept(format!("untrash {id}")).map(|_| true)
    }
}

pub mod users {
    //! `users`: each write kept in `user_writes`, answering the user's ID
    //! or the code of `user_refused`; a new account and the current user
    //! are user 1.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    fn kept(call: &str, id: u64, done: String) -> Result<Result<u64, String>, SdkError> {
        live(call, |state| {
            state.user_writes.push(done);
            state.user_refused.clone().map_or(Ok(id), Err)
        })
    }

    pub fn update_user(
        id: u64,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, SdkError> {
        kept("users.update-user", id, format!("update {id} {fields:?}"))
    }

    pub fn update_login(id: u64, login: &str) -> Result<Result<u64, String>, SdkError> {
        kept("users.update-login", id, format!("login {id} {login}"))
    }

    pub fn insert_user(
        role: &str,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, SdkError> {
        kept("users.insert-user", 1, format!("insert {role} {fields:?}"))
    }

    pub fn update_own(
        fields: &[(String, String)],
        password: Option<&str>,
    ) -> Result<Result<u64, String>, SdkError> {
        let done = format!("own {fields:?} {password:?}");
        kept("users.update-own", 1, done)
    }

    pub fn update_customer(
        id: u64,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, SdkError> {
        kept(
            "users.update-customer",
            id,
            format!("customer {id} {fields:?}"),
        )
    }

    pub fn delete_customer(id: u64, reassign: Option<u64>) -> Result<bool, SdkError> {
        let done = format!("delete customer {id} {reassign:?}");
        kept("users.delete-customer", id, done).map(|done| done.is_ok())
    }

    pub fn sign_on(
        login: &str,
        password: &str,
        remember: bool,
    ) -> Result<Result<u64, Vec<(String, String)>>, SdkError> {
        let done = format!("sign on {login} {password} {remember}");
        let answer = kept("users.sign-on", 1, done)?;
        Ok(answer.map_err(|code| vec![(code, String::new())]))
    }

    pub fn start_session(id: u64, remember: bool) -> Result<(), SdkError> {
        kept(
            "users.start-session",
            id,
            format!("session {id} {remember}"),
        )
        .map(drop)
    }

    pub fn log_out() -> Result<bool, SdkError> {
        kept("users.log-out", 0, "log out".into()).map(|_| true)
    }
}

pub mod terms {
    //! `terms`: each call kept in `terms`, answering its place there.

    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::live;
    use super::types::SdkError;

    /// A term's IDs, or PHP's `WP_Error`.
    type Written = Result<(u64, u64), (String, u64)>;

    fn kept(done: String) -> Result<u64, SdkError> {
        live("terms", |state| {
            state.terms.push(done);
            state.terms.len() as u64
        })
    }

    pub fn insert(taxonomy: &str, term: &str, args: &str) -> Result<Written, SdkError> {
        kept(format!("insert {taxonomy} {term} {args}")).map(|id| Ok((id, id)))
    }

    pub fn update(taxonomy: &str, id: u64, args: &str) -> Result<Written, SdkError> {
        kept(format!("update {taxonomy} {id} {args}")).map(|_| Ok((id, id)))
    }

    pub fn delete(taxonomy: &str, id: u64) -> Result<bool, SdkError> {
        kept(format!("delete {taxonomy} {id}")).map(|_| true)
    }

    pub fn set_object_terms(
        object: u64,
        terms: &str,
        taxonomy: &str,
        append: bool,
    ) -> Result<Result<Vec<u64>, (String, u64)>, SdkError> {
        let done = format!("set {object} {terms} {taxonomy} {append}");
        kept(done).map(|place| Ok(alloc::vec![place]))
    }

    pub fn count_posts(taxonomy: &str, tt_ids: &[u64]) -> Result<(), SdkError> {
        kept(format!("count {taxonomy} {tt_ids:?}")).map(drop)
    }

    pub fn set_count(taxonomy: &str, tt_id: u64, count: u64) -> Result<(), SdkError> {
        kept(format!("set-count {taxonomy} {tt_id} {count}")).map(drop)
    }
}

pub mod transactions {
    //! `transactions`: what each call did is kept in `transactions`.

    use super::live;
    use super::types::SdkError;

    /// `begun`.
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Begun {
        /// A transaction of its own.
        Transaction,
        /// A savepoint in one open already.
        Savepoint,
    }

    wire_debug!(Begun {
        Transaction,
        Savepoint
    });

    /// A savepoint where `nested` says one is open, refused while the
    /// plugin's own is.
    pub fn begin() -> Result<Begun, SdkError> {
        live("transactions.begin", |state| {
            if state.transactions.last() == Some(&"begin") {
                return Err(SdkError::Invalid("a transaction is open".into()));
            }
            state.transactions.push("begin");
            Ok(match state.nested {
                true => Begun::Savepoint,
                false => Begun::Transaction,
            })
        })
        .and_then(|begun| begun)
    }

    pub fn commit() -> Result<(), SdkError> {
        live("transactions.commit", |state| {
            state.transactions.push("commit")
        })
    }

    pub fn rollback() -> Result<(), SdkError> {
        live("transactions.rollback", |state| {
            state.transactions.push("rollback")
        })
    }
}

pub mod core_indexes {
    //! `core-indexes`, kept in `indexes`.

    use super::live;
    use super::types::SdkError;

    pub fn add(index: &str) -> Result<bool, SdkError> {
        live("core-indexes.add", |state| {
            state.indexes.insert(index.into())
        })
    }

    pub fn drop(index: &str) -> Result<bool, SdkError> {
        live("core-indexes.drop", |state| state.indexes.remove(index))
    }
}

pub mod own_tables {
    //! `own-tables`, kept in `altered`.

    use super::live;
    use super::types::SdkError;

    pub fn alter(sql: &str) -> Result<(), SdkError> {
        live("own-tables.alter", |state| state.altered.push(sql.into()))
    }
}

pub mod current_screen {
    //! `current-screen`, answered from `screen`.

    use alloc::string::String;

    use super::with;

    /// The WIT record.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Screen {
        /// `edit-post`, `dashboard`.
        pub id: String,
        /// `edit`, `dashboard`.
        pub base: String,
        /// `add` on a screen that adds, else empty.
        pub action: String,
        /// Empty for none.
        pub post_type: String,
        /// Empty for none.
        pub taxonomy: String,
        /// `is_block_editor()`.
        pub is_block_editor: bool,
    }

    pub fn get() -> Option<Screen> {
        with(|state| state.screen.clone())
    }
}

pub mod privacy {
    //! `privacy`, kept in `policies`.

    use super::live;
    use super::types::SdkError;

    pub fn add_policy_content(plugin_name: &str, policy_text: &str) -> Result<(), SdkError> {
        live("privacy.add-policy-content", |state| {
            state
                .policies
                .push((plugin_name.into(), policy_text.into()))
        })
    }
}
