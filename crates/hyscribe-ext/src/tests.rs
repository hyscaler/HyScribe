// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use hyscribe_phpser::{Key, Value, lookup};
use hyscribe_testkit::hyx::importing;

use hyscribe_model::image_sizes::AddedSize;
use hyscribe_model::image_steps::Step;

use super::*;
use crate::clock::{Clock, Times};
use crate::faults::{Counted, Kind, Record};
use crate::host::State;

/// `register_post_status()`'s defaults: internal without `public`, and left
/// out of searches as that is, unless the arguments say.
#[test]
fn a_status_is_public_and_searched_as_php_registers_it() {
    for (args, public, searched) in [
        ("{}", false, false),
        (r#"{"public":true}"#, true, true),
        (r#"{"public":false}"#, false, true),
        (r#"{"public":true,"exclude_from_search":true}"#, true, false),
        (r#"{"exclude_from_search":false}"#, false, true),
    ] {
        let args_given = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let status = OwnStatus::registered(&("ext_hold".into(), args_given));
        let expected = OwnStatus {
            name: "ext_hold".into(),
            public,
            searched,
        };
        assert_eq!(status, expected, "{args}");
    }
}

#[path = "../tests/guest/mod.rs"]
mod guest;
use guest::callback;
pub(crate) use guest::{addon, addon_grants, component, grants, theme as theme_component};

/// What a test runs at each call of the site, by the call's name.
type OnCall = Arc<dyn Fn(&str) + Send + Sync>;

/// A site in memory, failing where a name asks it to, and logging what
/// the extension did that leaves no other trace.
#[derive(Default)]
pub(crate) struct TestSite {
    options: Mutex<BTreeMap<String, Value>>,
    meta: Mutex<BTreeMap<(u8, u64, String), Vec<Value>>>,
    pub(crate) transients: Mutex<BTreeMap<(bool, String), (Value, i64)>>,
    roles: Mutex<Vec<(String, String, Caps)>>,
    user: AtomicU64,
    caps: Mutex<Vec<String>>,
    events: Mutex<Vec<(i64, String, Vec<Value>)>>,
    pub(crate) log: Mutex<Vec<String>>,
    pub(crate) now: AtomicU64,
    /// What `writes` counts, the tests' own to move.
    pub(crate) writes: AtomicU64,
    mods: Mutex<BTreeMap<String, Value>>,
    pub(crate) superglobals: Mutex<Arc<Superglobals>>,
    pub(crate) read_superglobals: AtomicBool,
    /// An action, whose cookies and headers go nowhere.
    pub(crate) unanswered: AtomicBool,
    /// The one open handle its download answers retain.
    served: Mutex<Option<Opened>>,
    /// Its account calls fail.
    failing: AtomicBool,
    /// The request whose shortcodes `do_shortcode()` expands, one for each
    /// word of the content, and what each answered.
    nest: Mutex<Option<std::sync::Weak<crate::request::Shared>>>,
    nested: Mutex<Vec<bool>>,
    /// What its log says last before the page's time is up, `""` for a page
    /// that is over before anything runs.
    pub(crate) over_after: Mutex<Option<&'static str>>,
    /// Runs on selected site calls for tests that advance a manual clock.
    pub(crate) on_call: Mutex<Option<OnCall>>,
    /// Exact durations passed to `edit_image`.
    pub(crate) image_times: Mutex<Vec<Duration>>,
    /// The request is an hs-admin screen.
    pub(crate) screen: AtomicBool,
    /// The request is `admin-ajax.php`'s.
    pub(crate) ajax: AtomicBool,
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn post(id: u64, post_type: &str) -> Post {
    Post {
        id,
        post_type: post_type.into(),
        title: format!("Post {id}"),
        ..Post::default()
    }
}

pub(crate) const FAIL: &str = "the database went away";

/// The columns of the test extension's lookup table.
const LOOKUP_COLUMNS: [&str; 6] = [
    "product_id",
    "min_price",
    "max_price",
    "total_sales",
    "average_rating",
    "rating_count",
];

pub(crate) fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fails(name: &str) -> Result<(), String> {
    if name.ends_with("fail") {
        Err(FAIL.into())
    } else {
        Ok(())
    }
}

/// Whether each of `names` is among `only`, when given, as the site checks a
/// role copy limited to some capabilities.
fn within<'a>(mut names: impl Iterator<Item = &'a String>, only: Option<&[String]>) -> bool {
    only.is_none_or(|only| names.all(|name| only.contains(name)))
}

impl TestSite {
    /// An account call's failure, while the site fails them.
    fn failing(&self) -> Result<(), NotDone> {
        match self.failing.load(Ordering::Relaxed) {
            true => Err(NotDone::Failed(FAIL.into())),
            false => Ok(()),
        }
    }

    pub(crate) fn new() -> Arc<TestSite> {
        let site = TestSite::default();
        site.user.store(7, Ordering::Relaxed);
        held(&site.options).insert("ext_bytes".into(), Value::String(vec![0xff]));
        let administrator = (
            "administrator".into(),
            "Administrator".into(),
            vec![("manage_options".into(), true)],
        );
        held(&site.roles).push(administrator);
        // A request with no form, as a page view's.
        *held(&site.superglobals) = Arc::new(Superglobals {
            post: Value::Array(Vec::new()),
            files: Value::Array(Vec::new()),
            ..Superglobals::default()
        });
        Arc::new(site)
    }

    pub(crate) fn logged(&self) -> Vec<String> {
        held(&self.log).clone()
    }

    fn note(&self, line: String) {
        held(&self.log).push(line);
    }

    pub(crate) fn option(&self, name: &str) -> Option<Value> {
        held(&self.options).get(name).cloned()
    }

    pub(crate) fn set_option(&self, name: &str, value: &str) {
        held(&self.options).insert(name.into(), text(value));
    }

    pub(crate) fn set_user(&self, user: u64) {
        self.user.store(user, Ordering::Relaxed);
    }

    pub(crate) fn set_caps(&self, caps: &[&str]) {
        *held(&self.caps) = caps.iter().map(|cap| (*cap).to_owned()).collect();
    }

    fn trigger(&self, event: &str) {
        let hook = held(&self.on_call).clone();
        if let Some(hook) = hook {
            hook(event);
        }
    }
}

impl Site for TestSite {
    fn now(&self) -> u64 {
        self.now.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn page_over(&self) -> bool {
        held(&self.over_after).is_some_and(|last| {
            last.is_empty() || held(&self.log).iter().any(|line| line.starts_with(last))
        })
    }

    fn get_option(&self, name: &str) -> Result<Option<Value>, String> {
        fails(name)?;
        Ok(self.option(name))
    }

    fn update_option(&self, name: &str, value: Value, _: Option<bool>) -> Result<bool, String> {
        fails(name)?;
        self.trigger(&format!("option:{name}"));
        let mut options = self.options.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(options.insert(name.into(), value.clone()) != Some(value))
    }

    fn add_option(&self, name: &str, value: Value, _: Option<bool>) -> Result<bool, String> {
        fails(name)?;
        let mut options = self.options.lock().unwrap_or_else(PoisonError::into_inner);
        let added = !options.contains_key(name);
        options.entry(name.into()).or_insert(value);
        Ok(added)
    }

    fn delete_option(&self, name: &str) -> Result<bool, String> {
        fails(name)?;
        let mut options = self.options.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(options.remove(name).is_some())
    }

    fn get_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String> {
        fails(name)?;
        if name.ends_with("bytes") {
            return Ok(Some(Value::String(vec![0xff])));
        }
        let held = held(&self.transients);
        Ok(held
            .get(&(site, name.into()))
            .map(|(value, _)| value.clone()))
    }

    fn peek_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String> {
        self.note(format!("peek {name}"));
        self.get_transient(name, site)
    }

    fn set_transient(
        &self,
        name: &str,
        value: Value,
        expiration: i64,
        site: bool,
    ) -> Result<bool, String> {
        fails(name)?;
        held(&self.transients).insert((site, name.into()), (value, expiration));
        Ok(true)
    }

    fn delete_transient(&self, name: &str, site: bool) -> Result<bool, String> {
        fails(name)?;
        Ok(held(&self.transients)
            .remove(&(site, name.into()))
            .is_some())
    }

    fn fetch(
        &self,
        request: &Outgoing,
        allowed: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Incoming, String> {
        fails(&request.url)?;
        if request.url.ends_with("slow") {
            std::thread::sleep(Duration::from_millis(40));
        }
        let hops = [allowed("redirect.test"), allowed("evil.test")];
        self.note(format!("fetch {request:?} {hops:?}"));
        self.trigger("fetch");
        let headers = vec![("content-type".into(), b"text/plain".to_vec())];
        Ok((200, headers, request.body.clone()))
    }

    fn role(&self, role: &str) -> Result<Option<Caps>, String> {
        fails(role)?;
        let roles = held(&self.roles);
        Ok(roles
            .iter()
            .find(|(held, ..)| held == role)
            .map(|(_, _, caps)| caps.clone()))
    }

    fn add_role(
        &self,
        role: &str,
        display_name: &str,
        caps: &[(String, bool)],
    ) -> Result<bool, String> {
        fails(display_name)?;
        let mut roles = held(&self.roles);
        if roles.iter().any(|(held, ..)| held == role) {
            return Ok(false);
        }
        roles.push((role.into(), display_name.into(), caps.to_vec()));
        Ok(true)
    }

    fn add_role_from(
        &self,
        role: &str,
        display_name: &str,
        from: &str,
        only: Option<&[String]>,
    ) -> Result<bool, String> {
        match self.role(from)? {
            Some(caps) if within(caps.iter().map(|(cap, _)| cap), only) => {
                self.add_role(role, display_name, &caps)
            }
            _ => Ok(false),
        }
    }

    fn sync_role(&self, role: &str, from: &str, only: Option<&[String]>) -> Result<bool, String> {
        let (Some(caps), Some(source)) = (self.role(role)?, self.role(from)?) else {
            return Ok(false);
        };
        let changed = caps
            .iter()
            .filter(|(cap, grant)| source.iter().any(|held| held.0 == *cap && held.1 != *grant));
        if !within(changed.map(|(cap, _)| cap), only) {
            return Ok(false);
        }
        for (cap, _) in caps {
            if let Some((_, grant)) = source.iter().find(|(held, _)| *held == cap) {
                self.role_cap(role, &cap, Some(*grant))?;
            }
        }
        Ok(true)
    }

    fn remove_role(&self, role: &str) -> Result<bool, String> {
        fails(role)?;
        let mut roles = held(&self.roles);
        let before = roles.len();
        roles.retain(|(held, ..)| held != role);
        Ok(roles.len() != before)
    }

    fn role_cap(&self, role: &str, cap: &str, grant: Option<bool>) -> Result<bool, String> {
        fails(role)?;
        let mut roles = held(&self.roles);
        let Some((_, _, caps)) = roles.iter_mut().find(|(held, ..)| held == role) else {
            return Ok(false);
        };
        caps.retain(|(held, _)| held != cap);
        caps.extend(grant.map(|grant| (cap.to_string(), grant)));
        Ok(true)
    }

    fn editable_roles(&self) -> Result<Vec<(String, String)>, String> {
        let asked = self.option("ext_roles").map(|asked| asked.to_php_string());
        fails(if asked.as_deref() == Some(b"fail") {
            "fail"
        } else {
            ""
        })?;
        Ok(held(&self.roles)
            .iter()
            .map(|(slug, name, _)| (slug.clone(), name.clone()))
            .collect())
    }

    fn get_meta(&self, kind: ObjectKind, id: u64, key: &str) -> Result<Vec<Value>, String> {
        fails(key)?;
        if key.ends_with("bytes") {
            return Ok(vec![Value::String(vec![0xff])]);
        }
        let meta = self.meta.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(meta
            .get(&(kind as u8, id, key.into()))
            .cloned()
            .unwrap_or_default())
    }

    /// User 2 is hidden; reading user 3 fails.
    fn shows_user_meta(&self, id: u64, _: &Grants) -> Result<bool, String> {
        match id {
            3 => Err(FAIL.into()),
            id => Ok(id != 2),
        }
    }

    /// User 1 and the authors of published posts; asking fails while
    /// `ext_sql` is `users`.
    fn shown_users(&self) -> Result<sql::Shown, String> {
        let asked = self.option("ext_sql").map(|asked| asked.to_php_string());
        fails(if asked.as_deref() == Some(b"users") {
            "fail"
        } else {
            ""
        })?;
        Ok(sql::Shown::Authors(1))
    }

    fn add_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        unique: bool,
    ) -> Result<Option<u64>, String> {
        fails(key)?;
        let mut meta = self.meta.lock().unwrap_or_else(PoisonError::into_inner);
        let values = meta.entry((kind as u8, id, key.into())).or_default();
        if unique && !values.is_empty() {
            return Ok(None);
        }
        values.push(value);
        Ok(Some(values.len() as u64))
    }

    fn update_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        previous: Option<Value>,
    ) -> Result<bool, String> {
        fails(key)?;
        let mut meta = self.meta.lock().unwrap_or_else(PoisonError::into_inner);
        let values = meta.entry((kind as u8, id, key.into())).or_default();
        match previous {
            Some(previous) => {
                let found = values.iter_mut().filter(|held| **held == previous);
                Ok(found.map(|held| *held = value.clone()).count() > 0)
            }
            None => {
                *values = vec![value];
                Ok(true)
            }
        }
    }

    fn delete_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Option<Value>,
    ) -> Result<bool, String> {
        fails(key)?;
        let mut meta = self.meta.lock().unwrap_or_else(PoisonError::into_inner);
        let values = meta.entry((kind as u8, id, key.into())).or_default();
        let before = values.len();
        values.retain(|held| value.as_ref().is_some_and(|value| held != value));
        Ok(values.len() != before)
    }

    fn public_post_type(&self, post_type: &str) -> bool {
        post_type == "post"
    }

    fn query(
        &self,
        args: &Value,
        statuses: &[OwnStatus],
        time: std::time::Duration,
    ) -> Result<Found, String> {
        let failing = args.as_array().and_then(|entries| lookup(entries, "fail"));
        if failing.is_some() {
            return Err(FAIL.into());
        }
        // A query by a status of an extension's, with those the host knows.
        let status = args.as_array().and_then(|e| lookup(e, "post_status"));
        let status = format!("{status:?}");
        if statuses.iter().any(|own| {
            let name: Vec<String> = own.name.bytes().map(|b| b.to_string()).collect();
            status.contains(&name.join(", "))
        }) {
            let known = statuses.iter();
            let known = known.map(|own| format!("{} {} {}", own.name, own.public, own.searched));
            return Err(known.collect::<Vec<_>>().join(", "));
        }
        // The types a search was given, a list.
        let kinds = args
            .as_array()
            .and_then(|entries| lookup(entries, "post_type"));
        if let (Some(_), Some(Value::Array(kinds))) = (args.get_str("s"), kinds) {
            let kinds = kinds.iter().map(|(_, kind)| kind.to_php_string());
            let kinds = kinds.collect::<Vec<_>>().join(&b' ');
            return Err(format!("searched {}", String::from_utf8_lossy(&kinds)));
        }
        let timing = args.as_array().and_then(|entries| lookup(entries, "time"));
        if timing.is_some() {
            let least = std::time::Duration::from_millis(1);
            let most = std::time::Duration::from_millis(500);
            return Err((least..=most).contains(&time).to_string());
        }
        let posts = vec![post(1, "post"), post(2, "ext_item"), post(3, "secret")];
        Ok(Found {
            posts,
            total: 3,
            max_pages: 1,
        })
    }

    fn post(&self, id: u64) -> Result<Option<Post>, String> {
        match id {
            99 => Err(FAIL.into()),
            1 => Ok(Some(Post {
                status: self
                    .option("ext_status")
                    .map_or_else(String::new, |status| {
                        String::from_utf8(status.to_php_string()).unwrap()
                    }),
                ..post(1, "post")
            })),
            3 => Ok(Some(post(3, "secret"))),
            7 | 70 | 71 => Ok(Some(post(id, "ext_item"))),
            45 => Ok(Some(post(45, "page"))),
            49 => Ok(Some(post(49, "attachment"))),
            72 => Ok(Some(post(72, "ext_item_named_too_long"))),
            41..=44 => Ok(Some(post(id, "post"))),
            _ => Ok(None),
        }
    }

    fn schedule(
        &self,
        _: &Grants,
        timestamp: i64,
        recurrence: Option<&str>,
        hook: &str,
        args: &[Value],
    ) -> Result<(), String> {
        fails(recurrence.unwrap_or_default())?;
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        events.push((timestamp, hook.into(), args.to_vec()));
        Ok(())
    }

    fn unschedule(&self, hook: &str, args: &[Value]) -> Result<u32, String> {
        if args.contains(&text("fail")) {
            return Err(FAIL.into());
        }
        let mut events = self.events.lock().unwrap_or_else(PoisonError::into_inner);
        let before = events.len();
        events.retain(|(_, held, given)| held != hook || given != args);
        Ok((before - events.len()) as u32)
    }

    fn next_scheduled(&self, hook: &str, args: &[Value]) -> Option<i64> {
        let events = held(&self.events);
        let matching = events
            .iter()
            .filter(|(_, held, given)| held == hook && given == args);
        matching.map(|(at, _, _)| *at).min()
    }

    fn mail(&self, message: &Message) -> Result<bool, String> {
        fails(&message.subject)?;
        self.note(format!("mail {:?} {:?}", message.to, message.attachments));
        Ok(true)
    }

    fn current_user(&self) -> u64 {
        self.user.load(Ordering::Relaxed)
    }

    /// Another user holds what `set_caps` gave the current one, as user 3 does.
    fn user_holds(&self, user: u64, capability: &str) -> bool {
        user == 3 && self.user_can(capability, &[])
    }

    fn hold_writes(&self, unchecked: bool) {
        self.note(format!("held {unchecked}"));
    }

    /// `edit_posts` and any capabilities set by [`TestSite::set_caps`],
    /// and nothing while the option `ext_hooks` is `visitor`; who asks may
    /// manage plugins but while the option `ext_visits` is set.
    fn user_can(&self, capability: &str, _: &[Value]) -> bool {
        if capability == "activate_plugins" {
            return self.option("ext_visits").is_none();
        }
        if capability == "edit_post" {
            self.note("may edit".into());
        }
        let manages = capability == "manage_options" && self.option("ext_manage").is_some();
        let held =
            capability == "edit_posts" || held(&self.caps).iter().any(|held| held == capability);
        manages || held && self.option("ext_hooks") != Some(text("visitor"))
    }

    /// A visitor's session after the action, where one is given.
    fn create_nonce(&self, action: &str, guest: Option<&str>) -> String {
        match guest {
            Some(guest) => format!("nonce-{action}-{guest}"),
            None => format!("nonce-{action}"),
        }
    }

    fn verify_nonce(&self, nonce: &str, action: &str, guest: Option<&str>) -> u8 {
        if nonce != self.create_nonce(action, guest) {
            return 0;
        }
        match action {
            "checkout-old" => 2,
            "checkout-bad" => 0,
            _ => 1,
        }
    }

    fn translate(&self, domain: &str, text: &str, context: Option<&str>) -> String {
        self.note(format!("{domain}:{text}"));
        let context = context
            .map(|context| format!("|{context}"))
            .unwrap_or_default();
        format!("{text}{context}@{domain}")
    }

    fn translate_plural(
        &self,
        domain: &str,
        (single, plural): (&str, &str),
        number: u64,
        context: Option<&str>,
    ) -> String {
        let text = if number == 1 { single } else { plural };
        self.translate(domain, text, context)
    }

    fn register_asset(&self, slug: &str, asset: &Asset) -> Result<(), String> {
        fails(&asset.handle)?;
        self.note(format!("asset {slug} {asset:?}"));
        Ok(())
    }

    fn register_remote_asset(
        &self,
        slug: &str,
        asset: &Asset,
        front: bool,
        admin: bool,
    ) -> Result<(), String> {
        fails(&asset.handle)?;
        self.note(format!("remote {slug} {front} {admin} {}", asset.src));
        Ok(())
    }

    fn script_module(&self, slug: &str, module: &hyscribe_ext::ScriptModule) -> Result<(), String> {
        fails(&module.id)?;
        self.note(format!("module {slug} {module:?}"));
        Ok(())
    }

    fn enqueue_script_module(&self, id: &str) -> Result<(), String> {
        fails(id)?;
        self.note(format!("enqueue module {id}"));
        Ok(())
    }

    fn interactivity(
        &self,
        store: Store,
        namespace: &str,
        data: Option<Value>,
    ) -> Result<Value, String> {
        fails(namespace)?;
        self.note(format!("interactivity {store:?} {namespace}"));
        Ok(data.unwrap_or(Value::Array(Vec::new())))
    }

    fn derive(&self, slug: &str, namespace: &str, path: &str, callback: u32) -> Result<(), String> {
        fails(path)?;
        self.note(format!("derive {slug} {namespace} {path} {callback}"));
        Ok(())
    }

    fn admin_screen(&self) -> bool {
        self.screen.load(Ordering::Relaxed)
    }

    fn admin_ajax(&self) -> bool {
        self.ajax.load(Ordering::Relaxed)
    }

    fn admin_markup(&self, markup: &[u8]) -> Vec<u8> {
        format!("kses[{}]", String::from_utf8_lossy(markup)).into_bytes()
    }

    fn enqueue(&self, kind: AssetKind, handle: &str) -> Result<(), String> {
        fails(handle)?;
        self.note(format!("enqueue {kind:?} {handle}"));
        Ok(())
    }

    fn add_inline(
        &self,
        kind: AssetKind,
        handle: &str,
        data: &str,
        before: bool,
    ) -> Result<(), String> {
        fails(handle)?;
        self.note(format!("inline {kind:?} {handle} {data} {before}"));
        Ok(())
    }

    fn add_asset_data(
        &self,
        kind: AssetKind,
        handle: &str,
        (key, value): (&str, &str),
    ) -> Result<bool, String> {
        fails(handle)?;
        self.note(format!("data {kind:?} {handle} {key} {value}"));
        Ok(true)
    }

    fn set_script_translations(
        &self,
        handle: &str,
        domain: &str,
        path: Option<&str>,
    ) -> Result<bool, String> {
        fails(handle)?;
        self.note(format!("translations {handle} {domain} {path:?}"));
        Ok(true)
    }

    /// Notes the helper; `wp_script_is()` is true for `ext-a`, a handle
    /// named `fail` fails.
    fn asset_call(&self, call: &hyscribe_ext::AssetCall) -> Result<Value, String> {
        self.note(format!("asset {call:?}"));
        match call {
            hyscribe_ext::AssetCall::Localize(_, _, data) => {
                assert!(data.starts_with('{'));
                assert!(hyscribe_phpser::json_decode(data.as_bytes()).is_some());
                Ok(Value::Bool(true))
            }
            hyscribe_ext::AssetCall::Is(_, handle, _) => {
                fails(handle)?;
                Ok(Value::Bool(handle == "ext-a"))
            }
            _ => Ok(Value::Bool(true)),
        }
    }

    /// Only the first call adds the media modal.
    fn enqueue_media(&self, post: Option<u64>) -> Result<(), String> {
        if held(&self.log)
            .iter()
            .any(|line| line.starts_with("media "))
        {
            return Ok(());
        }
        self.note(format!("media {post:?}"));
        Ok(())
    }

    fn theme(&self, stylesheet: &str, call: &ThemeCall) -> Result<Value, String> {
        self.note(format!("theme {stylesheet} {call:?}"));
        let bytes = Value::String(vec![0xff]);
        Ok(match call {
            ThemeCall::HavePosts => Value::Bool(true),
            ThemeCall::RemoveSupport(feature) => {
                fails(feature)?;
                Value::Bool(true)
            }
            ThemeCall::Conditional(name, _) => {
                fails(name)?;
                Value::Bool(name == "is_home")
            }
            ThemeCall::BlockPattern(name, _) | ThemeCall::UnregisterPattern(name, _)
                if name.starts_with("twentytwentyfive/") =>
            {
                return Err("the theme's".into());
            }
            ThemeCall::BlockPattern(name, pattern) => {
                let content = pattern.get_str("content").map(Value::to_php_string);
                let content = content.unwrap_or_default();
                self.note(format!("{name}: {}", String::from_utf8_lossy(&content)));
                Value::Null
            }
            ThemeCall::UnregisterPattern(name, _) => Value::Bool(name.ends_with("gone")),
            ThemeCall::Print(name, _) | ThemeCall::Get(name, _) if name == "bytes" => bytes,
            ThemeCall::Print(name, index) if name == "dynamic_sidebar" => {
                match index.first().map(Value::to_php_string).as_deref() {
                    Some(b"huge") => Value::String(vec![b'x'; (8 << 20) + 1]),
                    Some(b"exact") => Value::String(vec![b'x'; 8 << 20]),
                    Some(b"fail") => return Err(FAIL.into()),
                    _ => text("<aside>"),
                }
            }
            ThemeCall::Print(name, _) => {
                fails(name)?;
                match name.as_str() {
                    // A core tag firing a hook, as `wp_head()` does.
                    "wp_head" => Value::String(hyscribe_model::hooks::apply_filters(
                        "ext_theme_head",
                        b"<head>".to_vec(),
                        &[],
                    )),
                    "slow" => {
                        std::thread::sleep(Duration::from_millis(40));
                        text("slow")
                    }
                    name => text(&format!("<{name}>")),
                }
            }
            ThemeCall::Get(name, _) => {
                fails(name)?;
                Value::Int(7)
            }
            ThemeCall::Part(_, slug, name, _) => match name.as_deref() {
                None => Value::Null,
                Some("bytes") => bytes,
                Some("fail") => return Err(FAIL.into()),
                Some(name) => text(&format!("{slug}-{name}.php")),
            },
            ThemeCall::Sidebar(_) => text("sidebar-1"),
            ThemeCall::GetMod(name, default) if name == "bytes" => default.clone().unwrap_or(bytes),
            ThemeCall::GetMod(name, default) => {
                let held = held(&self.mods).get(name).cloned();
                held.or_else(|| default.clone()).unwrap_or_default()
            }
            ThemeCall::SetMod(name, value) => {
                held(&self.mods).insert(name.clone(), value.clone());
                Value::Bool(true)
            }
            ThemeCall::RemoveMod(name) => Value::Bool(held(&self.mods).remove(name).is_some()),
            ThemeCall::Uncustomize(_, id) => Value::Bool(id == "x"),
            _ => Value::Null,
        })
    }

    /// A conditional tag answers whether it is `is_home`, told which post
    /// types the extension may read; a value its name
    /// and arguments, or for `get_the_excerpt` which post types it may read.
    fn context(
        &self,
        call: &ContextCall,
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        self.note(format!("context {call:?}"));
        Ok(match call {
            ContextCall::Conditional(name, args) if name == "current_theme_supports" => {
                Value::Bool(args == &[text("custom-logo")])
            }
            ContextCall::Conditional(name, _) => {
                fails(name)?;
                Value::Bool(name == "is_home" && readable("post") && !readable("secret"))
            }
            ContextCall::Get(name, _) if name == "is_plugin_inactive" => Value::String(vec![0xff]),
            ContextCall::Get(name, _) if name == "get_post" => {
                let password = self.option("ext_copied_password").unwrap_or_default();
                Value::Array(vec![(Key::String("post_password".into()), password)])
            }
            ContextCall::Get(name, _) if name == "get_the_terms" => {
                Value::Array(vec![(Key::Int(0), Value::Bool(readable("secret")))])
            }
            // A search asks for the types not left out of searches.
            ContextCall::Get(name, args)
                if name == "get_post_types"
                    && args
                        .first()
                        .and_then(|asked| asked.get_str("exclude_from_search"))
                        == Some(&Value::Bool(false)) =>
            {
                fails(if self.option("ext_types").is_some() {
                    "fail"
                } else {
                    "types"
                })?;
                let kinds = ["post", "secret"].into_iter().filter(|kind| readable(kind));
                Value::Array(kinds.map(|kind| (Key::Int(0), text(kind))).collect())
            }
            // A token's HMAC, as hex, of a call that may read no post.
            ContextCall::Get(name, _) if name == "hmac_sha256_salt" => {
                assert!(!["post", "page"].into_iter().any(readable));
                text(&"0a".repeat(32))
            }
            ContextCall::Get(name, _) if name == "get_the_excerpt" => {
                let types = ["post", "ext_item", "secret"].map(|t| format!("{t}:{}", readable(t)));
                text(&types.join(" "))
            }
            // Every taxonomy there is, by name or with its name as a field.
            ContextCall::Get(name, args)
                if matches!(name.as_str(), "get_taxonomies" | "get_object_taxonomies")
                    && args
                        .first()
                        .is_none_or(|first| first.to_php_string() != b"text") =>
            {
                let names = ["nav_menu", "category", "post_tag", "ext_kind"];
                let objects = args
                    .last()
                    .is_some_and(|out| out.to_php_string() == b"objects");
                let entries = names.iter().zip(0_i64..).map(|(name, n)| match objects {
                    true => (
                        Key::String(name.as_bytes().to_vec()),
                        Value::Array(vec![(Key::String(b"name".to_vec()), text(name))]),
                    ),
                    false => (Key::Int(n), text(name)),
                });
                Value::Array(entries.collect())
            }
            ContextCall::Get(name, _)
                if matches!(name.as_str(), "taxonomy_exists" | "user_can") =>
            {
                Value::Bool(true)
            }
            ContextCall::Get(name, args)
                if matches!(name.as_str(), "get_the_author_meta" | "the_author_meta")
                    && held(&self.nest).is_some() =>
            {
                let shared = held(&self.nest).as_ref().and_then(std::sync::Weak::upgrade);
                let request = Request(shared.unwrap());
                assert_eq!(request.filter("ext_chain", text("y"), &[]), text("y"));
                let field = args.first().map(Value::to_php_string).unwrap_or_default();
                let field = String::from_utf8_lossy(&field);
                let id = args.get(1).cloned().unwrap_or(Value::Int(0));
                let get_hook = format!("get_the_author_{field}");
                let pair = [id.clone(), id.clone()];
                let value = request.filter(&get_hook, text("bio"), &pair);
                match name.as_str() {
                    "the_author_meta" => {
                        let hook = format!("the_author_{field}");
                        request.filter(&hook, value, &[id])
                    }
                    _ => value,
                }
            }
            ContextCall::Get(name, args) => {
                fails(name)?;
                if args
                    .first()
                    .is_some_and(|arg| arg.to_php_string() == b"fail")
                {
                    return Err(FAIL.into());
                }
                let args = args
                    .iter()
                    .map(|arg| String::from_utf8_lossy(&arg.to_php_string()).into_owned());
                text(&format!("{name}({})", args.collect::<Vec<_>>().join(",")))
            }
            ContextCall::StripShortcodes(content, tags) => {
                let content = String::from_utf8_lossy(content);
                fails(&content)?;
                text(&format!("{content} {}", tags.join(",")))
            }
            ContextCall::DoShortcode(content, _) | ContextCall::DoBlocks(content, _) => {
                let content = String::from_utf8_lossy(content);
                fails(&content)?;
                if content == "busy" {
                    let began = Instant::now();
                    while began.elapsed() < Duration::from_millis(20) {}
                }
                let Some(shared) = held(&self.nest).as_ref().and_then(std::sync::Weak::upgrade)
                else {
                    return Ok(text(&format!("done {content}")));
                };
                let request = Request(shared);
                self.note(format!("spent {}", request.0.spent() > Times::default()));
                let words: Vec<&str> = content.split_whitespace().collect();
                let mut answers = Vec::new();
                for (at, word) in words.iter().enumerate() {
                    // `nest` takes the words after it as its own content.
                    let inner = match *word {
                        "nest" => text(&words.get(at + 1..).unwrap_or_default().join(" ")),
                        _ => Value::Null,
                    };
                    let asked = [(Key::String((*word).into()), text("40"))];
                    let atts = Value::Array(asked.into_iter().collect());
                    answers.push(request.shortcode("ext", atts, inner));
                    if *word == "nest" {
                        break;
                    }
                }
                held(&self.nested).extend(answers.iter().map(Option::is_some));
                text(&format!("{} done", answers.len()))
            }
            ContextCall::Hash(data, scheme) => {
                text(&format!("{} under {scheme}", String::from_utf8_lossy(data)))
            }
        })
    }

    /// What was asked, or no one acting while `ext_list` is `none`.
    fn list_users(&self, list: &lists::UserList, _: &Grants) -> Result<Option<Value>, String> {
        let asked = self.option("ext_list").map(|asked| asked.to_php_string());
        let asked = asked.unwrap_or_default();
        fails(&String::from_utf8_lossy(&asked))?;
        let query = &list.query;
        let told = (list.counted, list.login, list.email);
        let listed = format!("{:?} {:?} {told:?}", query.every_role, query.limit);
        assert!(list.time <= Duration::from_millis(500), "{:?}", list.time);
        Ok((asked != b"none").then(|| text(&listed)))
    }

    fn settings_fields(&self, group: &str) -> Result<Vec<u8>, String> {
        if self.option("ext_hooks") == Some(text("fail")) {
            return Err(FAIL.into());
        }
        Ok(format!("<fields {group}>").into_bytes())
    }

    fn settings_notices(&self, errors: &[(String, String, String, String)]) -> Vec<u8> {
        let notices: Vec<String> = errors
            .iter()
            .map(|(setting, code, message, kind)| {
                format!("<notice {setting} {code} {kind}>{message}")
            })
            .collect();
        notices.concat().into_bytes()
    }

    fn insert_post(&self, postarr: &Value, new: &NewPost) -> Result<u64, String> {
        let title = postarr.get_str("post_title").map(Value::to_php_string);
        fails(&String::from_utf8_lossy(&title.unwrap_or_default()))?;
        let json = |value| String::from_utf8(hyscribe_phpser::json_encode(value).unwrap()).unwrap();
        let postarr = json(postarr);
        match new {
            NewPost::Own(registered, terms) => {
                let terms = terms
                    .iter()
                    .map(|(own, terms)| format!("{} {}", own.name, json(terms)));
                let terms: Vec<String> = terms.collect();
                self.note(format!(
                    "insert {postarr} as {} {terms:?}",
                    json(&registered.args)
                ));
            }
            NewPost::Page => self.note(format!("insert page {postarr}")),
            NewPost::Other(other) => self.note(format!("insert {postarr} as {other:?}")),
        }
        Ok(7)
    }

    /// The call as text, `false` for an empty date, and a date `fail` fails.
    fn date(&self, call: &DateCall) -> Result<Value, String> {
        match call {
            DateCall::Mysql2Date(_, date, _) if date.is_empty() => Ok(Value::Bool(false)),
            DateCall::ToGmt(date, _) => fails(date).map(|()| text(date)),
            call => Ok(text(&format!("{call:?}"))),
        }
    }

    /// A user option is kept as the option `user:<name>`, global or not.
    fn user_option(&self, name: &str) -> Result<Option<Value>, String> {
        self.get_option(&format!("user:{name}"))
    }

    fn update_user_option(&self, name: &str, value: Value, global: bool) -> Result<bool, String> {
        self.note(format!("user option {name} global {global}"));
        self.update_option(&format!("user:{name}"), value, None)
    }

    /// Anyone, but no one while the option `ext_person` is `other`, and
    /// nobody acts while it is `nobody`.
    fn edits_user(&self, id: u64) -> Option<bool> {
        assert_eq!(id, 4);
        let person = self.option("ext_person");
        (person != Some(text("nobody"))).then(|| person != Some(text("other")))
    }

    /// A user write is noted; a login ending in `fail` fails.
    fn update_user(
        &self,
        id: u64,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, String> {
        self.note(format!("update user {id} {fields:?}"));
        Ok(Ok(id))
    }

    fn update_login(&self, id: u64, login: &str) -> Result<Result<u64, String>, NotDone> {
        fails(login).map_err(NotDone::Failed)?;
        self.note(format!("login {id} {login}"));
        Ok(Ok(id))
    }

    /// The account calls are noted: a new user is 9, one named `taken` is
    /// taken and `ext_shop` holds too much.
    fn insert_user(
        &self,
        role: &str,
        fields: &[(String, String)],
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.failing()?;
        if role == "ext_shop" {
            return Err(NotDone::Denied("too much".into()));
        }
        if fields.iter().any(|(_, value)| value == "taken") {
            return Ok(Err("existing_user_login".into()));
        }
        assert!(grants.modest("ext_cap"));
        self.note(format!("insert {role} {fields:?}"));
        Ok(Ok(9))
    }

    fn update_own(
        &self,
        fields: &[(String, String)],
        password: Option<&str>,
        _: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.failing()?;
        self.note(format!("own {fields:?} {password:?}"));
        Ok(Ok(7))
    }

    fn vouched(&self) -> bool {
        self.option("ext_vouched").is_some()
    }

    fn update_customer(
        &self,
        id: u64,
        fields: &[(String, String)],
        roles: &BTreeSet<String>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.failing()?;
        self.note(format!("customer {id} {fields:?} {roles:?}"));
        Ok(Ok(id))
    }

    fn delete_customer(
        &self,
        id: u64,
        reassign: Option<u64>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, NotDone> {
        self.failing()?;
        self.note(format!("delete {id} {reassign:?} {roles:?}"));
        Ok(id == 8)
    }

    fn sign_on(&self, login: &str, password: &str, remember: bool) -> Result<SignedOn, NotDone> {
        self.failing()?;
        self.note(format!("sign on {login} {remember}"));
        let wrong = ("incorrect_password".to_string(), "Wrong".to_string());
        Ok(match password {
            "secret" => Ok(9),
            _ => Err(vec![wrong]),
        })
    }

    fn start_session(&self, id: u64, remember: bool) -> Result<(), NotDone> {
        self.failing()?;
        self.note(format!("session {id} {remember}"));
        Ok(())
    }

    fn log_out(&self) -> Result<bool, NotDone> {
        self.failing()?;
        self.note("log out".into());
        Ok(true)
    }

    fn update_post(&self, postarr: &Value, post: &SavedPost) -> Result<u64, String> {
        let title = postarr.get_str("post_title").map(Value::to_php_string);
        fails(&String::from_utf8_lossy(&title.unwrap_or_default()))?;
        let postarr = String::from_utf8(hyscribe_phpser::json_encode(postarr).unwrap()).unwrap();
        match &post.registered {
            Some(own) => {
                let kinds: Vec<_> = own.taxonomies.iter().map(|kind| &kind.name).collect();
                self.note(format!("update {postarr} of {} {kinds:?}", own.name));
            }
            None => self.note(format!("update {postarr} as {post:?}")),
        }
        Ok(70)
    }

    fn remove_post(
        &self,
        id: u64,
        (name, _): (&str, Option<&OwnType>),
        removal: Removal,
    ) -> Result<bool, String> {
        if id == 71 {
            return Err(FAIL.into());
        }
        self.note(format!("{removal:?} {id} of {name}"));
        Ok(true)
    }

    fn untrash_page(&self, id: u64) -> Result<bool, String> {
        self.note(format!("UntrashPage {id}"));
        Ok(id != 0)
    }

    fn current_time(&self, kind: &str, gmt: bool) -> Result<Value, String> {
        fails(kind)?;
        if kind == "bytes" {
            return Ok(Value::String(vec![0xff]));
        }
        Ok(text(&format!("{kind} {gmt}")))
    }

    /// The request kind the option `ext_serving` names.
    fn settled(&self) -> bool {
        self.option("ext_unsettled").is_none()
    }

    fn serving(&self) -> Option<&'static str> {
        let kind = self.option("ext_serving").map(|kind| kind.to_php_string());
        ["rest", "page", "admin", "feed"]
            .into_iter()
            .find(|name| kind.as_deref() == Some(name.as_bytes()))
    }

    fn answers(&self) -> bool {
        !self.unanswered.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn superglobals(&self) -> Arc<Superglobals> {
        self.read_superglobals.store(true, Ordering::Relaxed);
        self.superglobals_alike()
    }

    fn superglobals_alike(&self) -> Arc<Superglobals> {
        held(&self.superglobals).clone()
    }

    fn uploaded(&self, tmp_name: &str) -> Option<Vec<u8>> {
        let sized = tmp_name.strip_prefix("sized-").and_then(|n| n.parse().ok());
        let sized = sized.map(|len| vec![b'a'; len]);
        sized.or_else(|| (tmp_name == "hyscribe-upload-1").then(|| b"hello".to_vec()))
    }

    fn database(&self) -> Result<(String, String), String> {
        let asked = self.option("ext_sql").map(|asked| asked.to_php_string());
        fails(if asked.as_deref() == Some(b"prefix") {
            "fail"
        } else {
            ""
        })?;
        Ok(("wp_".into(), "DEFAULT CHARACTER SET utf8mb4".into()))
    }

    /// Keeps the call in the log; a call without a `CREATE TABLE` is
    /// refused, and every call fails while the option `ext_fail` is set.
    fn delta(
        &self,
        queries: &str,
        own: &std::collections::BTreeSet<String>,
    ) -> Result<Vec<String>, Unmade> {
        if !queries.contains("CREATE TABLE") {
            return Err(Unmade::Invalid("no statement".into()));
        }
        if self.option("ext_fail").is_some() {
            return Err(Unmade::Failed(FAIL.into()));
        }
        self.note(format!("delta {own:?} {queries}"));
        Ok(vec!["Created table".into()])
    }

    fn drop_table(&self, name: &str) -> Result<(), String> {
        self.note(format!("drop {name}"));
        Ok(())
    }

    /// Keeps the call in the log, as [`Site::delta`] here does.
    fn alter_table(
        &self,
        sql: &str,
        own: &std::collections::BTreeSet<String>,
        time: std::time::Duration,
    ) -> Result<(), Unmade> {
        if !sql.starts_with("ALTER TABLE") {
            return Err(Unmade::Invalid("no statement".into()));
        }
        if self.option("ext_fail").is_some() {
            return Err(Unmade::Failed(FAIL.into()));
        }
        self.note(format!("alter {own:?} {sql}"));
        self.set_option("ext_alter_time", &format!("{time:?}"));
        Ok(())
    }

    fn truncate_table(&self, name: &str) -> Result<(), String> {
        self.note(format!("truncate {name}"));
        Ok(())
    }

    /// Keeps the call in the log; content `fail` fails and content `dup`
    /// answers the duplicate refusal of a new comment.
    fn insert_comment(&self, data: &Value, new: bool) -> Result<Result<u64, String>, String> {
        let json = String::from_utf8(hyscribe_phpser::json_encode(data).unwrap()).unwrap();
        self.note(format!("{} {json}", if new { "new" } else { "insert" }));
        match data.get_str("comment_content").map(Value::to_php_string) {
            Some(content) if content == b"fail" => Err(FAIL.into()),
            Some(content) if content == b"dup" => Ok(Err("comment_duplicate".into())),
            _ => Ok(Ok(9)),
        }
    }

    /// Keeps the call in the log; comment 3 changes, 4 is the user's to
    /// leave alone and 5 fails.
    fn set_comment_status(&self, id: u64, status: &str) -> Result<bool, Unkept> {
        self.note(format!("status {id} {status}"));
        match id {
            3 => Ok(true),
            4 => Err(Unkept::Denied(
                "the user may not moderate that comment".into(),
            )),
            _ => Err(Unkept::Failed(FAIL.into())),
        }
    }

    fn delete_comment(
        &self,
        id: u64,
        force: bool,
        kinds: &BTreeSet<String>,
    ) -> Result<bool, Unkept> {
        self.set_comment_status(id, &format!("delete {force} {kinds:?}"))
    }

    fn mark_comment(
        &self,
        id: u64,
        mark: Mark,
        (kinds, deletes): (&BTreeSet<String>, &BTreeSet<String>),
    ) -> Result<bool, Unkept> {
        self.set_comment_status(id, &format!("{mark:?} {kinds:?} {deletes:?}"))
    }

    /// Keeps the call in the log; a term `fail` fails, a term `taken`
    /// answers `term_exists`, appending to post 70 answers
    /// `invalid_taxonomy`, and each call answers what it would.
    fn write_terms(&self, call: &TermCall) -> Result<Termed, String> {
        self.note(format!("{call:?}"));
        match call {
            TermCall::Insert(_, term, _) if term == b"taken" => {
                Ok(Termed::Error("term_exists".into(), 5))
            }
            TermCall::Insert(_, term, _) => {
                fails(&String::from_utf8_lossy(term)).map(|()| Termed::Ids(5, 6))
            }
            TermCall::Update(_, id, _) if *id == 9 => Ok(Termed::Deleted(true)),
            TermCall::Update(_, id, _) if *id == 7 => Err(FAIL.into()),
            TermCall::Update(..) => Ok(Termed::Ids(5, 6)),
            TermCall::Delete(_, id) if *id == 9 => Ok(Termed::Set(Vec::new())),
            TermCall::Delete(_, id) if *id == 8 => Ok(Termed::Error("invalid_term".into(), 0)),
            TermCall::Delete(_, id) => Ok(Termed::Deleted(*id == 5)),
            TermCall::SetObject(_, _, terms, _)
                if terms.contains(&Value::String(b"fail".to_vec())) =>
            {
                Err(FAIL.into())
            }
            TermCall::SetObject(_, _, terms, _) if terms.is_empty() => Ok(Termed::Ids(5, 6)),
            TermCall::SetObject(_, 70, _, true) => Ok(Termed::Error("invalid_taxonomy".into(), 0)),
            TermCall::SetObject(..) => Ok(Termed::Set(vec![6])),
            TermCall::Count(_, ids) if ids.contains(&71) => Err(FAIL.into()),
            TermCall::Count(_, ids) if ids.contains(&72) => {
                Ok(Termed::Error("invalid_term".into(), 0))
            }
            TermCall::Count(_, ids) if ids.contains(&73) => Ok(Termed::Ids(5, 6)),
            TermCall::Count(..) | TermCall::SetCount(..) => Ok(Termed::Counted),
        }
    }

    fn writes(&self, _: &str) -> u64 {
        self.writes.load(Ordering::Relaxed)
    }

    /// Keeps each call in the log; `ext_sql` names what fails (`begin`,
    /// `commit`) or takes long (`slow-begin`), or a transaction open already.
    fn begin(&self, slug: &str) -> Result<Begun, String> {
        let asked = self.option("ext_sql").map(|asked| asked.to_php_string());
        self.note(format!("begin {slug}"));
        match asked.as_deref() {
            Some(b"begin") => Err(FAIL.into()),
            Some(b"savepoint") => Ok(Begun::Savepoint),
            Some(b"slow-begin") => {
                std::thread::sleep(Duration::from_millis(80));
                Ok(Begun::Transaction)
            }
            _ => Ok(Begun::Transaction),
        }
    }

    fn commit(&self, begun: Begun) -> Result<(), String> {
        self.note(format!("commit {begun:?}"));
        self.trigger("commit");
        match self.option("ext_sql") {
            Some(asked) if asked == text("commit") => Err(FAIL.into()),
            _ => Ok(()),
        }
    }

    fn rollback(&self, begun: Begun) {
        self.note(format!("rollback {begun:?}"));
    }

    /// Keeps the call in the log; fails while `ext_fail` is set.
    fn core_index(&self, index: &sql::CoreIndex, add: bool) -> Result<bool, String> {
        if self.option("ext_fail").is_some() {
            return Err(FAIL.into());
        }
        let (table, name) = (index.table(), index.name());
        self.note(format!("index {table} {name} {:?} {add}", index.columns()));
        Ok(true)
    }

    /// Keeps the statement and its bounds in the log; answers two rows, or
    /// what the option `ext_sql` names: `server`, `large`, `cut` or `fail`,
    /// or `slow`, two rows after 80 ms (`prefix` fails the prefix instead).
    fn statement(
        &self,
        _: &str,
        statement: &sql::CheckedStatement,
        bounds: sql::Bounds,
    ) -> Result<sql::Answer, sql::Unanswered> {
        let (sql, params) = (statement.sql(), statement.params());
        let time = bounds.time.as_millis();
        let (rows, bytes) = (bounds.rows, bounds.bytes);
        if call_deadline().is_some() {
            self.note("handler deadline".into());
        }
        self.note(format!("statement {sql} {params:?} {time} {rows} {bytes}"));
        self.trigger(&format!("statement:{sql}"));
        let field = |text: &str| Some(text.as_bytes().to_vec());
        let answer = sql::Answer {
            columns: vec!["ID".into(), "post_title".into()],
            rows: vec![vec![field("1"), field("Hello")], vec![field("2"), None]],
            rows_affected: 1,
            insert_id: 5,
            took: Duration::from_millis(1),
        };
        let asked = self.option("ext_sql").map(|asked| asked.to_php_string());
        match asked.as_deref() {
            Some(b"server") => Err(sql::Unanswered::Server("Duplicate entry '1'".into())),
            Some(b"large") => Err(sql::Unanswered::TooLarge),
            Some(b"cut") => Err(sql::Unanswered::TimedOut),
            Some(b"fail") => Err(sql::Unanswered::Failed(FAIL.into())),
            Some(b"slow") => {
                std::thread::sleep(Duration::from_millis(80));
                Ok(sql::Answer {
                    took: Duration::from_millis(80),
                    ..answer
                })
            }
            Some(b"far") => {
                std::thread::sleep(Duration::from_millis(80));
                Ok(answer)
            }
            _ => Ok(answer),
        }
    }

    /// The test extension's table as its `dbDelta()` makes it; no other.
    /// Post 41 is hidden, 42 renders past the limit, 43 fails.
    fn the_content(&self, id: u64) -> Result<Option<Vec<u8>>, Unread> {
        match id {
            41 => Err(Unread::Hidden("not published".into())),
            42 => Ok(Some(vec![b'x'; (8 << 20) + 1])),
            44 => Ok(Some(vec![b'x'; 8 << 20])),
            43 => Err(Unread::Failed(FAIL.into())),
            id => Ok(Some(format!("<p>{id}</p>").into_bytes())),
        }
    }

    /// Attachment 1 has a URL, a size and metadata, 41 is hidden, 43
    /// fails, 5's metadata is no UTF-8; 9 is a kept file and any post's
    /// thumbnail is the next ID.
    fn attachment(&self, call: &AttachmentCall) -> Result<Value, Unread> {
        let int = |n: usize| Value::Int(i64::try_from(n).unwrap_or_default());
        Ok(match call {
            AttachmentCall::Url(41) => return Err(Unread::Hidden("not published".into())),
            AttachmentCall::Url(43) | AttachmentCall::ImageSrc(43, _) => {
                return Err(Unread::Failed(FAIL.into()));
            }
            AttachmentCall::Url(1) => text("http://x/a.jpg"),
            AttachmentCall::Url(9) => text("http://x/kept.txt"),
            AttachmentCall::ImageSrc(1, _) => Value::Array(vec![
                (Key::Int(0), text("http://x/a-150x150.jpg")),
                (Key::Int(1), Value::Int(150)),
                (Key::Int(2), Value::Int(150)),
                (Key::Int(3), Value::Bool(true)),
            ]),
            AttachmentCall::Metadata(1) => {
                Value::Array(vec![(Key::String(b"width".to_vec()), Value::Int(150))])
            }
            AttachmentCall::Metadata(5) => Value::String(vec![0xff]),
            AttachmentCall::UrlToPostid(url) => int(url.len()),
            AttachmentCall::ThumbnailId(post) => int(*post as usize + 1),
            AttachmentCall::Image(id, size, attr) => text(&format!("{id} {size:?} {attr:?}")),
            _ => Value::Bool(false),
        })
    }

    fn open_upload(&self, path: &str) -> Option<Opened> {
        if path.ends_with("gone.pdf") {
            return None;
        }
        let mut served = held(&self.served);
        let opened = served.get_or_insert_with(|| {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
            let file = std::fs::File::open(path).unwrap();
            let size = file.metadata().unwrap().len();
            Opened {
                file: Arc::new(file),
                size,
            }
        });
        Some(opened.clone())
    }

    /// Each uploads call kept in the log.
    fn place_upload(&self, target: &str, bytes: &[u8]) -> Result<bool, String> {
        let bytes = String::from_utf8_lossy(bytes);
        held(&self.log).push(format!("place {target} {bytes}"));
        Ok(true)
    }

    fn insert_attachment(&self, attachment: &Value, file: &str) -> Result<u64, String> {
        held(&self.log).push(format!("insert {file} {attachment:?}"));
        Ok(7)
    }

    fn attachment_metadata(&self, id: u64, file: &str) -> Result<Value, String> {
        held(&self.log).push(format!("generate {id} {file}"));
        if self.option("ext_generate_fails").is_some() {
            return Err(FAIL.into());
        }
        Ok(Value::Int(1))
    }

    fn protect_folder(&self, folder: &str, htaccess: &str) -> Result<(), String> {
        held(&self.log).push(format!("protect {folder} {htaccess}"));
        Ok(())
    }

    /// Each edit kept in the log with the seconds left to it, one that
    /// sets the quality to 101 PHP's error.
    fn edit_image(&self, edit: &ImageEdit) -> Result<Value, Unedited> {
        held(&self.image_times).push(edit.time);
        let (left, source) = (edit.time.as_secs(), &edit.source);
        let line = format!("edit {left} {source:?} {:?} {:?}", edit.steps, edit.target);
        held(&self.log).push(line);
        self.trigger("edit_image");
        match edit.steps.contains(&Step::Quality(101)) {
            true => Err(Unedited::Error("invalid_image_quality".into())),
            false => Ok(Value::Int(9)),
        }
    }

    /// Each call logged (an append by its length), answered with what its
    /// call fills: a file `boom` fails.
    fn keep(&self, call: &KeptCall) -> Result<Kept, String> {
        let entry = match call {
            KeptCall::Append(folder, name, bytes, restart) => format!(
                "keep Append({folder:?}, {name:?}, {}, {restart})",
                bytes.len()
            ),
            call => format!("keep {call:?}"),
        };
        held(&self.log).push(entry);
        let mut kept = Kept::default();
        match call {
            KeptCall::Read(_, name, ..) if name == "boom" => return Err(FAIL.into()),
            KeptCall::List(..) => kept.entries = vec![("a.csv".into(), 3, 100)],
            KeptCall::Read(..) => kept.bytes = b"abc".to_vec(),
            KeptCall::Append(_, _, bytes, _) => kept.size = bytes.len() as u64,
            KeptCall::Take(..) => kept.size = 5,
            KeptCall::Remove(..) => kept.removed = true,
        }
        Ok(kept)
    }

    /// The call kept in the log; the file `denied` is refused, `failed`
    /// fails and `refused` gets PHP's error.
    fn handle_upload(
        &self,
        ask: &UploadAsk,
        folder: &str,
    ) -> Result<Result<Stored, String>, Unkept> {
        let (name, who) = (&ask.tmp_name, ask.who);
        held(&self.log).push(format!(
            "handle {name} {folder} {}{}",
            who.users, who.visitors
        ));
        match name.as_str() {
            "denied" => Err(Unkept::Denied("no".into())),
            "failed" => Err(Unkept::Failed(FAIL.into())),
            "refused" => Ok(Err(
                "Sorry, you are not allowed to upload this file type.".into()
            )),
            _ => Ok(Ok(Stored {
                file: format!("{folder}/{name}"),
                url: format!("http://x.test/{folder}/{name}"),
                mime: "text/plain".into(),
            })),
        }
    }

    /// The call kept in the log; `denied.css` is refused, `failed.css`
    /// fails, `same.css` is already as it is.
    fn handled_contents(&self, offset: u64, limit: usize) -> Option<Vec<u8>> {
        let size = self.option("ext_handled")?.to_int() as u64;
        Some(vec![b'a'; limit.min(size.saturating_sub(offset) as usize)])
    }

    fn put_public(
        &self,
        (folder, name): (&str, &str),
        bytes: &[u8],
        folders: &[String],
    ) -> Result<bool, Unkept> {
        held(&self.log).push(format!("put {folder}/{name} {} {folders:?}", bytes.len()));
        match name {
            "denied.css" => Err(Unkept::Denied("no".into())),
            "failed.css" => Err(Unkept::Failed(FAIL.into())),
            "same.css" => Ok(false),
            _ => Ok(true),
        }
    }

    fn delete_public(&self, folder: &str, name: &str) -> Result<bool, Unkept> {
        held(&self.log).push(format!("delete {folder}/{name}"));
        match name {
            "denied.css" => Err(Unkept::Denied("no".into())),
            "failed.css" => Err(Unkept::Failed(FAIL.into())),
            "gone.css" => Ok(false),
            _ => Ok(true),
        }
    }

    /// The call kept in the log; the name `denied` is refused, `failed`
    /// fails and `refused` gets PHP's error.
    fn sideload(
        &self,
        folder: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> Result<Result<Stored, String>, Unkept> {
        held(&self.log).push(format!("sideload {folder} {name} {}", bytes.len()));
        match name {
            "denied" => Err(Unkept::Denied("no".into())),
            "failed" => Err(Unkept::Failed(FAIL.into())),
            "refused" => Ok(Err("File is empty.".into())),
            _ => Ok(Ok(Stored {
                file: format!("{folder}/{name}"),
                url: format!("http://x.test/{folder}/{name}"),
                mime: "text/plain".into(),
            })),
        }
    }

    fn media_handle_upload(
        &self,
        ask: &UploadAsk,
        post: u64,
    ) -> Result<Result<u64, String>, Unkept> {
        let name = &ask.tmp_name;
        held(&self.log).push(format!("media {name} {post}"));
        match name.as_str() {
            "denied" => Err(Unkept::Denied("no".into())),
            "failed" => Err(Unkept::Failed(FAIL.into())),
            "refused" => Ok(Err("File is empty.".into())),
            _ => Ok(Ok(9)),
        }
    }

    /// The URL's length, or a failure for one ending in `fail`.
    fn url_to_postid(&self, url: &str) -> Result<u64, String> {
        fails(url)?;
        Ok(url.len() as u64)
    }

    fn columns(&self, table: &str) -> Result<Vec<Column>, String> {
        let text = |name: &str, ty: &str| {
            let collation = Some("utf8mb4_unicode_520_ci".to_string());
            (name.to_string(), ty.to_string(), collation)
        };
        match table {
            "wp_ext_log" => Ok(vec![
                ("id".into(), "bigint(20) unsigned".into(), None),
                ("created".into(), "datetime".into(), None),
                text("level", "varchar(20)"),
                text("message", "longtext"),
            ]),
            "wp_ext_lookup" => Ok(LOOKUP_COLUMNS
                .iter()
                .map(|name| ((*name).into(), "bigint(20)".into(), None))
                .collect()),
            "wp_comments" => Ok(vec![
                ("comment_post_ID".into(), "bigint(20) unsigned".into(), None),
                text("comment_author_email", "varchar(100)"),
            ]),
            _ => Err(format!("Table 'wordpress.{table}' doesn't exist")),
        }
    }

    /// `wp_posts` fails, and `wp_postmeta` is there without columns to list.
    fn has_table(&self, table: &str) -> Result<bool, String> {
        match table {
            "wp_posts" => Err("the connection dropped".into()),
            "wp_postmeta" => Ok(true),
            _ => Ok(self.columns(table).is_ok()),
        }
    }

    fn indexes(&self, table: &str) -> Result<Vec<Index>, String> {
        match table {
            "wp_ext_log" => Ok(vec![
                ("PRIMARY".into(), vec!["id".into()], true),
                (
                    "level".into(),
                    vec!["level".into(), "created".into()],
                    false,
                ),
            ]),
            _ => Err(format!("Table 'wordpress.{table}' doesn't exist")),
        }
    }

    /// Any var but `refused`, noted.
    fn main_query_var(
        &self,
        name: &str,
        value: &Value,
        _: &std::collections::BTreeMap<String, Value>,
    ) -> Result<(), String> {
        self.note(format!("main_query_var {name} {value:?}"));
        match name {
            "refused" => Err("not served".into()),
            _ => Ok(()),
        }
    }
}

pub(crate) struct Loaded {
    pub(crate) host: Host,
    pub(crate) extensions: Arc<Extensions>,
    pub(crate) folders: Vec<tempfile::TempDir>,
}

impl Loaded {
    pub(crate) fn request(&self, site: &Arc<TestSite>) -> Request {
        let site: Arc<dyn Site> = site.clone();
        Request::new(&self.host, &self.extensions, site)
    }

    pub(crate) fn record(&self, ext: usize) -> Option<Record> {
        faults::read(self.folders.get(ext)?.path())
    }
}

pub(crate) fn load(slugs: &[&str], limits: Limits) -> Result<Loaded, Fault> {
    load_on(Host::new()?, slugs, limits)
}

/// Clocks the test starts: from then each reading of wall time is a step
/// after the one before. Until then no time passes, so loading is not timed.
struct Stepping {
    step: Times,
    started: Arc<AtomicBool>,
    at: Mutex<Times>,
}

impl Clock for Stepping {
    fn wall(&self) -> Duration {
        let mut at = self.at.lock().unwrap();
        if self.started.load(Ordering::Relaxed) {
            *at += self.step;
        }
        at.wall
    }

    fn ran(&self) -> Duration {
        self.at.lock().unwrap().ran
    }
}

/// A host on [`Stepping`] clocks of `ran` and `wall` milliseconds a step.
pub(crate) fn stepping(ran: u64, wall: u64) -> Result<(Host, Arc<AtomicBool>), Fault> {
    let step = Times {
        ran: Duration::from_millis(ran),
        wall: Duration::from_millis(wall),
    };
    let started = Arc::new(AtomicBool::new(false));
    let mut host = Host::new()?;
    host.clock = Arc::new(Stepping {
        step,
        started: started.clone(),
        at: Mutex::default(),
    });
    Ok((host, started))
}

/// The test extension on [`Stepping`] clocks, started once it loaded.
pub(crate) fn load_stepping(ran: u64, wall: u64, limits: Limits) -> Result<Loaded, Fault> {
    let (host, started) = stepping(ran, wall)?;
    let loaded = load_on(host, &["ext"], limits)?;
    started.store(true, Ordering::Relaxed);
    Ok(loaded)
}

/// Clocks of a thread kept waiting while `on` holds: each reading is a
/// second later with no time run, and moves the epoch past any deadline.
pub(crate) struct Waiting {
    pub(crate) engine: wasmtime::Engine,
    pub(crate) on: Arc<AtomicBool>,
    pub(crate) at: Mutex<Duration>,
}

impl Clock for Waiting {
    fn wall(&self) -> Duration {
        let mut at = self.at.lock().unwrap();
        if self.on.load(Ordering::Relaxed) {
            (0..1_000).for_each(|_| self.engine.increment_epoch());
            *at += Duration::from_secs(1);
        }
        *at
    }

    fn ran(&self) -> Duration {
        Duration::ZERO
    }
}

pub(crate) fn load_on(host: Host, slugs: &[&str], limits: Limits) -> Result<Loaded, Fault> {
    let mut list = Vec::new();
    let mut folders = Vec::new();
    for slug in slugs {
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        list.push(Arc::new(host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug,
            wasm: guest::component(),
            // The page the administrator approved for `ext_shop_page`.
            grants: Grants {
                page_ids: [("ext_shop_page".to_string(), 7502)].into(),
                ..grants()
            },
            limits,
            folder: folder.path(),
        })?));
        folders.push(folder);
    }
    let extensions = Arc::new(Extensions::new(list));
    Ok(Loaded {
        host,
        extensions,
        folders,
    })
}

fn round(request: &Request, hook: &str) -> String {
    match request.filter(hook, Value::Null, &[]) {
        Value::String(text) => String::from_utf8_lossy(&text).into_owned(),
        other => format!("{other:?}"),
    }
}

/// What the callback `named` answers on the test extension's route `at`, a
/// method and its path in `ext/v1`.
fn route(request: &Request, at: &str, named: &str, args: &[Value]) -> Option<Value> {
    ran(request, at, named, args).unwrap()
}

/// [`route`], or that the callback did not run to its end.
fn ran(
    request: &Request,
    at: &str,
    named: &str,
    args: &[Value],
) -> Result<Option<Value>, hyscribe_model::hooks::Unrun> {
    let (method, path) = at.split_once(' ').unwrap();
    let routes = request.routes();
    let found = routes.iter().find(|(_, route)| {
        route.full() == format!("/ext/v1{path}") && route.methods.iter().any(|m| m == method)
    });
    let (at, _) = found.unwrap_or_else(|| panic!("no route {at}"));
    request.route(*at, callback(named), args)
}

/// A store is named for the extension or for the plugin it replaces; core's,
/// another's, one that is only a prefix, an empty name and data that is no
/// array, too deep or too big are refused, and a site's failure is told.
#[test]
fn interactivity_stores_are_the_extension_s_own() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let denied =
        |name: &str| format!(r#"Err(SdkError::Denied("{name} is not a store of this extension"))"#);
    let invalid = "Err(SdkError::Invalid(\"data is a JSON object or list of at most 262144 \
        bytes nesting at most 32 levels\"))";
    let wanted = [
        r#"Ok("[1,[2]]")"#.to_string(),
        r#"Ok("[]")"#.into(),
        r#"Ok("[3]")"#.into(),
        r#"Ok("[]")"#.into(),
        denied("core/router"),
        denied("extension"),
        denied("ext/"),
        r#"Err(SdkError::Invalid("a store has a namespace"))"#.into(),
        invalid.into(),
        invalid.into(),
        "true".into(),
        "true".into(),
        "true".into(),
        "true".into(),
        r#"Err(SdkError::Failed("the database went away"))"#.into(),
        r#"Ok("{\"a\":{},\"b\":[],\"7\":[{},{\"c\":{}}]}")"#.into(),
        r#"Ok("[]")"#.into(),
        "Ok(())".into(),
        denied("other/a"),
        "Err(SdkError::Invalid(\"a path is at most 32 keys joined by dots, 256 bytes in all\"))"
            .into(),
        "true".into(),
        "true".into(),
        "true".into(),
        "true".into(),
        "true".into(),
        r#"Err(SdkError::Failed("the database went away"))"#.into(),
    ];
    assert_eq!(round(&request, "ext_interactivity"), wanted.join(" "));
    let logged = site.logged();
    for line in [
        "interactivity State ext/cart",
        "interactivity Config hyscribe-test/cart",
    ] {
        assert!(logged.contains(&line.to_string()), "{logged:?}");
    }
    let derived = format!("derive ext ext/a b.c {}", callback("DerivedTag"));
    assert!(logged.contains(&derived), "{logged:?}");
    Ok(())
}

#[test]
fn filters_by_priority_in_a_fresh_instance() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert!(request.attached("the_content"));
    assert!(!request.attached("the_title"));
    assert_eq!(
        request.filter("the_content", text("<p>Hi</p>"), &[]),
        text("<p>Hi</p><!-- ext -->")
    );
    assert_eq!(request.filter("ext_order", text(""), &[]), text("ab"));
    assert_eq!(request.filter("the_title", text("Hi"), &[]), text("Hi"));
    let given = [text("a"), text("b"), text("c")];
    assert_eq!(
        request.filter("ext_count", Value::Null, &given),
        Value::Int(2)
    );
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

#[test]
fn every_kind_of_value_crosses_both_ways() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let values = [
        Value::Null,
        Value::Bool(true),
        Value::Bool(false),
        Value::Int(-3),
        Value::Float(hyscribe_phpser::Float::from_f64(1.5)),
        text("é"),
        Value::Array(vec![(Key::Int(0), Value::Int(1))]),
    ];
    for value in values {
        assert_eq!(request.filter("ext_echo", value.clone(), &[]), value);
    }
    Ok(())
}

/// An extension holding as many hooks as the cap allows still runs them:
/// its registrations filled to the cap with copies of one filter, which
/// every request then walks.
#[test]
fn an_extension_at_its_hook_cap_runs_its_hooks() -> Result<(), Fault> {
    let mut loaded = load(&["ext"], Limits::default())?;
    let mut list = Arc::try_unwrap(loaded.extensions)
        .map_err(|_| Fault::Disabled)?
        .list;
    let extension = list
        .first_mut()
        .and_then(Arc::get_mut)
        .ok_or(Fault::Disabled)?;
    let count = extension
        .registered
        .hooks
        .iter()
        .find(|hook| hook.hook == "ext_count")
        .cloned()
        .ok_or(Fault::Disabled)?;
    let hooks = &mut extension.registered.hooks;
    hooks.resize(crate::calls::MAX_HOOKS, count);
    loaded.extensions = Arc::new(Extensions::new(list));
    let request = loaded.request(&TestSite::new());
    let given = [text("a"), text("b"), text("c")];
    assert_eq!(
        request.filter("ext_count", Value::Null, &given),
        Value::Int(2)
    );
    assert_eq!(
        request.filter("the_content", text("<p>Hi</p>"), &[]),
        text("<p>Hi</p><!-- ext -->")
    );
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

#[test]
fn registers_in_init_only() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    assert_eq!(extension.slug(), "ext");
    // Every hook of the manifest but those a request's state attaches, and
    // none it does not name.
    let Grants {
        actions,
        filters,
        sensitive,
        ..
    } = grants();
    let named: BTreeSet<String> = actions
        .into_iter()
        .chain(filters)
        .chain(sensitive)
        .collect();
    let attached: BTreeSet<String> = extension.hooks().iter().map(|h| h.hook.clone()).collect();
    let left: Vec<&String> = named.symmetric_difference(&attached).collect();
    // Taken off again in `init`, or attached only in a state of the site.
    assert_eq!(
        left,
        [
            "add_meta_boxes",
            "add_meta_boxes_page",
            "admin_init",
            "ajax_term_search_results",
            "attachment_link",
            "authenticate",
            "block_editor_settings_all",
            "block_type_metadata",
            "block_type_metadata_settings",
            "clear_auth_cookie",
            "dbx_post_advanced",
            "default_page_template_title",
            "do_meta_boxes",
            "edited_term",
            "embed_defaults",
            "emoji_svg_url",
            "ext_erase_bad",
            "ext_erase_last",
            "ext_erase_orders",
            "ext_export_bad",
            "ext_export_last",
            "ext_export_orders",
            "ext_gone",
            "ext_label_box",
            "frontpage_template",
            "get_archives_link",
            "get_comment_date",
            "get_comment_time",
            "get_shortlink",
            "get_the_author_display_name",
            "get_the_author_user_description",
            "in_admin_header",
            "load-categories.php",
            "load-edit-comments.php",
            "load-edit-tags.php",
            "load-edit.php",
            "load-ext_product_page_hyscribe-test-reviews",
            "load-index.php",
            "load-media-new.php",
            "load-options-general.php",
            "load-options-permalink.php",
            "load-options.php",
            "load-page-new.php",
            "load-page.php",
            "load-plugins.php",
            "load-post-new.php",
            "load-post.php",
            "load-profile.php",
            "load-term.php",
            "load-tools.php",
            "load-toplevel_page_hyscribe-test-file",
            "load-upload.php",
            "load-user-new.php",
            "load-users.php",
            "login_enqueue_scripts",
            "login_errors",
            "login_form",
            "login_form_bottom",
            "login_form_middle",
            "login_form_top",
            "login_message",
            "lostpassword_errors",
            "lostpassword_form",
            "mce_buttons",
            "mce_buttons_2",
            "mce_buttons_3",
            "mce_buttons_4",
            "mce_css",
            "mce_external_plugins",
            "media_buttons",
            "page_attributes_dropdown_pages_args",
            "personal_options",
            "pre_comment_on_post",
            "pre_get_shortlink",
            "pre_wp_mail",
            "preview_post_link",
            "publish_page",
            "publish_post",
            "quicktags_settings",
            "redirect_post_location",
            "register_ext_closed_post_type_args",
            "register_ext_hidden_taxonomy_args",
            "register_form",
            "register_post_type_args",
            "register_taxonomy_args",
            "removable_query_args",
            "resetpass_form",
            "rest_pre_dispatch",
            "rest_pre_insert_post",
            "rest_route_for_post_type_items",
            "rest_route_for_taxonomy_items",
            "sanitize_option_ext_title",
            "save_post",
            "script_loader_tag",
            "teeny_mce_before_init",
            "teeny_mce_buttons",
            "teeny_mce_plugins",
            "term_search_min_chars",
            "the_editor",
            "the_editor_content",
            "the_title",
            "tiny_mce_before_init",
            "tiny_mce_plugins",
            "use_block_editor_for_post",
            "use_block_editor_for_post_type",
            "user_can_richedit",
            "widget_custom_html_content",
            "widget_tag_cloud_args",
            "wp_ajax_ext_locale",
            "wp_ajax_nopriv_ext_locale",
            "wp_authenticate_user",
            "wp_default_editor",
            "wp_editor_settings",
            "wp_ext_record_revisions_to_keep",
            "wp_get_attachment_metadata",
            "wp_get_custom_css",
            "wp_insert_comment",
            "wp_link_query",
            "wp_link_query_args",
            "wp_list_categories",
            "wp_login_failed",
            "wp_logout",
            "wp_mail",
            "wp_mail_charset",
            "wp_mail_content_type",
            "wp_mail_failed",
            "wp_mail_from",
            "wp_mail_from_name",
            "wp_mail_succeeded",
            "wp_meta",
            "wp_print_footer_scripts",
            "wp_privacy_personal_data_erasers",
            "wp_privacy_personal_data_exporters",
            "wp_resource_hints",
            "wp_revisions_to_keep",
            "wp_theme_json_data_theme",
            "wp_theme_json_data_user",
        ]
    );
    let seen: Vec<&Hook> = extension
        .hooks()
        .iter()
        .filter(|hook| hook.hook == "ext_action")
        .collect();
    assert_eq!(
        seen,
        [&Hook {
            hook: "ext_action".into(),
            action: true,
            callback: callback("Seen"),
            priority: 10,
            accepted_args: 2,
        }]
    );
    let public = Value::Array(vec![
        (Key::String("public".into()), Value::Bool(true)),
        (Key::String("show_in_menu".into()), Value::Bool(false)),
    ]);
    // The features are written back, `autosave` which `editor` implies too.
    let supports = ["title", "editor", "revisions", "autosave"]
        .iter()
        .enumerate()
        .map(|(i, name)| (Key::Int(i as i64), text(name)))
        .collect();
    let note = Value::Array(vec![(
        Key::String("supports".into()),
        Value::Array(supports),
    )]);
    assert_eq!(
        extension.post_types(),
        [
            ("ext_item".to_string(), public),
            ("ext_note".to_string(), note)
        ]
    );
    assert_eq!(
        extension.taxonomies(),
        [
            Taxonomy {
                name: "ext_kind".into(),
                object_types: vec!["ext_item".into()],
                args: Value::Array(Vec::new()),
            },
            Taxonomy {
                name: "ext_cat".into(),
                object_types: vec!["ext_item".into()],
                args: Value::Array(vec![(
                    Key::String("hierarchical".into()),
                    Value::Bool(true)
                )]),
            },
            Taxonomy {
                name: "ext_tally".into(),
                object_types: vec!["ext_note".into()],
                args: Value::Array(vec![(
                    Key::String("update_count_callback".into()),
                    text("ext_tally_count")
                )]),
            },
            Taxonomy {
                name: "ext_tally_set".into(),
                object_types: vec!["ext_note".into()],
                args: Value::Array(vec![(
                    Key::String("update_count_callback".into()),
                    text("ext_tally_set")
                )]),
            },
            Taxonomy {
                name: "ext_odd".into(),
                object_types: vec!["ext_item".into()],
                args: Value::Array(vec![(
                    Key::String("update_count_callback".into()),
                    text("ext_none")
                )]),
            }
        ]
    );
    let single = Value::Array(vec![(Key::String("single".into()), Value::Bool(true))]);
    assert_eq!(
        extension.meta(),
        [MetaKey {
            kind: ObjectKind::Post,
            subtype: "ext_item".into(),
            key: "_ext".into(),
            args: single,
        }]
    );
    let routes = extension.routes();
    let paths: Vec<String> = routes.iter().map(Route::full).collect();
    assert_eq!(
        paths,
        [
            "/ext/v1/items",
            "/ext/v1/items/(?P<id>\\d+)",
            "/ext/v1/items/(?P<id>\\d+)",
            "/ext/v1/need",
            "/ext/v1/closed",
            "/ext/v1/denied",
            "/ext/v1/fail",
            "/ext/v1/made",
            "/ext/v1/trap",
            "/ext/v1/query/(?P<case>[a-z-]+)",
            "/ext/v1/post/(?P<id>\\d+)",
            "/ext/v1/mail",
            "/ext/v1/form",
            "/ext/v1/context",
            "/ext/v1/basics/(?P<part>[a-z]+)",
            "/ext/v1/user-meta/(?P<id>\\d+)",
            "/ext/v1/nothing",
            "/ext/v1/gone",
            "/ext/store/whoami",
            "/ext/store/tokens",
            "/ext/store/nonce",
            "/ext-batch/v1/items",
            "/ext-batch/v1/items/(?P<id>\\d+)",
            "/ext-batch/v1/closed",
            "/ext-batch/v1/count",
            "/ext-batch/v1/plain",
        ]
    );
    assert_eq!(
        (
            routes[0].methods.clone(),
            routes[0].callback,
            routes[0].permission
        ),
        (
            vec!["GET".into(), "POST".into()],
            callback("Route"),
            callback("Permission")
        )
    );
    // Its own callbacks, and its arguments': none other.
    let need = routes
        .iter()
        .find(|route| route.full() == "/ext/v1/need")
        .ok_or(Fault::Disabled)?;
    let owned: Vec<&str> = guest::callbacks()
        .into_iter()
        .filter(|name| need.owns(callback(name)))
        .collect();
    assert_eq!(owned, ["Route", "Permission", "Upper", "Valid"]);
    assert_eq!(
        extension.shortcodes(),
        [("ext".to_string(), callback("Shortcode"))]
    );
    assert_eq!(
        extension.blocks(),
        [
            Block {
                path: "blocks/card".into(),
                render: Some(callback("Render")),
                skips_inner: false
            },
            Block {
                path: "blocks/static".into(),
                render: None,
                skips_inner: false
            },
            Block {
                path: "blocks/ctx".into(),
                render: Some(callback("CardRender")),
                skips_inner: false
            },
            Block {
                path: "blocks/hooked".into(),
                render: Some(callback("CardRender")),
                skips_inner: false
            },
            Block {
                path: "blocks/single".into(),
                render: Some(callback("CardRender")),
                skips_inner: false
            },
            Block {
                path: "blocks/each".into(),
                render: Some(callback("Each")),
                skips_inner: true
            },
            Block {
                path: "blocks/loop".into(),
                render: Some(callback("QueryLoop")),
                skips_inner: false
            },
            Block {
                path: "blocks/live".into(),
                render: Some(callback("Live")),
                skips_inner: false
            },
            Block {
                path: "blocks/assets".into(),
                render: None,
                skips_inner: false
            },
            Block {
                path: "blocks/data".into(),
                render: None,
                skips_inner: false
            },
        ]
    );
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        round(&request, "ext_late"),
        [r#"Err(SdkError::Denied("registered in init only"))"#; 17].join(" ")
    );
    Ok(())
}

#[test]
fn options_are_checked_against_their_grant() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("blogname", "Site");
    site.set_option("admin_email", "a@example.test");
    site.set_option("show_avatars", "1");
    let request = loaded.request(&site);
    let denied = r#"Err(SdkError::Denied("option siteurl is not in the manifest"))"#;
    let mail = r#"Err(SdkError::Denied("option admin_email is not in the manifest"))"#;
    let keys = r#"Err(SdkError::Denied("option disallowed_keys is not in the manifest"))"#;
    let users = r#"Err(SdkError::Denied("option users_can_register is not in the manifest"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let expected = [
        "Ok(true) Ok(false) Ok(false) Ok(true) Ok(Some(Int(2))) Ok(true) Ok(false) Ok(None)",
        mail,
        mail,
        r#"Ok("get_bloginfo(name)")"#,
        denied,
        denied,
        denied,
        failed,
        failed,
        failed,
        failed,
        r#"Err(SdkError::Invalid("a value that does not decode"))"#,
        r#"Err(SdkError::Failed("a value that does not cross"))"#,
        r#"Ok(true) Ok(Some(Json("[1,{\"a\":1.5}]")))"#,
        r#"Ok(Some(Text("Site"))) Ok(None) Ok(Some(Text("1")))"#,
        keys,
        // Read under `[options] read`, never written.
        "Ok(None)",
        users,
    ];
    assert_eq!(round(&request, "ext_options"), expected.join(" "));
    assert!(site.option("siteurl").is_none());
    Ok(())
}

/// The page context and the host's escaping (SDK 0.6): the escaping the
/// host runs itself, the rest handed to the site with the post types the
/// extension may read, and `strip_shortcodes()` with every extension's tags.
#[test]
fn the_context_reaches_the_site_and_escapes() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let expected = [
        "Ok(true) Ok(false)",
        r#"Err(SdkError::Invalid("a value that does not decode"))"#,
        r#"Ok(0) Ok(Text("get_queried_object()")) Ok(None) Ok("REQUEST_URI()")"#,
        r#"Ok("home_url(/a)") Ok("get_rest_url(,wp/v2)") Ok("get_locale()")"#,
        r#"Ok("http://a%20b") Ok("x:y") Ok(Text(""))"#,
        r#"Err(SdkError::Invalid("esc_url takes text"))"#,
        r#"Ok("a b") Ok(Text("a"))"#,
        r#"Err(SdkError::Invalid("wp_strip_all_tags takes text"))"#,
        r#"Err(SdkError::Invalid("wp_strip_all_tags takes text"))"#,
        r#"Err(SdkError::Invalid("esc_url takes text"))"#,
        r#"Err(SdkError::Invalid("esc_url takes text"))"#,
        r#"Err(SdkError::Invalid("strip_shortcodes takes text"))"#,
        r#"Err(SdkError::Invalid("a value that does not decode"))"#,
        r#"Err(SdkError::Failed("the database went away"))"#,
        r#"Err(SdkError::Failed("the database went away"))"#,
        // A read that is in no list of the host's is refused before the site.
        r#"Err(SdkError::Denied("get_fail is not a context read an extension may make"))"#,
        r#"Err(SdkError::Failed("the database went away"))"#,
        r#"Ok("[ext]a[gallery] ext") Ok("post:true ext_item:true secret:false")"#,
        r#"Ok("wp_hash(d)") Ok("get_avatar_url(1,Array)")"#,
        r#"Err(SdkError::Failed("a value that does not cross"))"#,
        // A scheme the manifest names is signed with; another, and core's
        // even when asked by name, are denied before the site is reached.
        r#"Ok("d under ext_scheme")"#,
        r#"Err(SdkError::Denied("hash scheme other is not in the manifest"))"#,
        r#"Err(SdkError::Denied("nonce is WordPress's own scheme"))"#,
        r#"Err(SdkError::Invalid("wp_hash takes text"))"#,
        // `auth` and a scheme that is no string are the site's to refuse.
        r#"Ok(Text("wp_hash(d,auth)")) Ok(Text("wp_hash(d,1)"))"#,
        r#"Ok(false) Ok(false) Ok("determine_locale()") Ok(false)"#,
        r#"Ok(Some("restore_previous_locale()"))"#,
        r#"Ok("http://a%20b&c") Err(SdkError::Denied("esc_url is not a context read an extension may make"))"#,
    ];
    assert_eq!(round(&request, "ext_context"), expected.join(" "));
    let asked = held(&site.log).clone();
    let hashed = asked.iter().filter(|note| note.contains("Hash("));
    assert_eq!(hashed.count(), 1, "{asked:?}");
    Ok(())
}

#[test]
fn core_callbacks_are_taken_off_by_the_listed_few() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let invalid = |name: &str, priority: i32, hook: &str| {
        format!(
            r#"Err(SdkError::Invalid("{name} at {priority} is not a callback of core's on {hook} that an extension may change"))"#
        )
    };
    let expected = [
        "Ok(true)".to_string(),
        "Ok(false)".to_string(),
        invalid("wpautop", 11, "the_content"),
        invalid("unknown", 10, "the_content"),
        invalid("wpautop", 10, "ext_core"),
        r#"Err(SdkError::Denied("comment_text is not in the manifest"))"#.to_string(),
        "Ok(true)".to_string(),
        "Ok(false)".to_string(),
        r#"Err(SdkError::Denied("comment_text is not in the manifest"))"#.to_string(),
        // One WordPress no longer adds: nothing to take off, nothing ported to put back.
        "Ok(false)".to_string(),
        "Ok(false)".to_string(),
        invalid("adjacent_posts_rel_link_wp_head", 10, "wp_head"),
        // The fresh site flag's callback: off both publish hooks at priority 0 only.
        "Ok(true)".to_string(),
        "Ok(false)".to_string(),
        invalid("_delete_option_fresh_site", 10, "publish_page"),
        "Ok(true)".to_string(),
        "Ok(true)".to_string(),
    ];
    assert_eq!(round(&request, "ext_core"), expected.join(" "));
    Ok(())
}

#[test]
fn meta_is_checked_against_its_grant() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let denied = r#"Err(SdkError::Denied("meta key _wp_secret is not in the manifest"))"#;
    let read_only =
        r#"Err(SdkError::Denied("meta key _thumbnail_id is read only in the manifest"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let invalid = r#"Err(SdkError::Invalid("a value that does not decode"))"#;
    let expected = [
        r#"Ok(Some(1)) Ok(None) Ok([Text("a")]) Ok(true) Ok(true) Ok([]) Ok(false) Ok(true) Ok([])"#,
        denied,
        denied,
        denied,
        denied,
        failed,
        failed,
        failed,
        failed,
        invalid,
        invalid,
        invalid,
        invalid,
        r#"Err(SdkError::Failed("a value that does not cross"))"#,
        "Ok([])",
        read_only,
        read_only,
        read_only,
        r#"Err(SdkError::Denied("_ext_capabilities is user meta no extension reads"))"#,
        r#"Err(SdkError::Denied("_ext_user_level is user meta no extension reads"))"#,
        r#"Err(SdkError::Denied("nickname is WordPress's own user meta"))"#,
        r#"Err(SdkError::Denied("wp_user_level is user meta no extension reads"))"#,
        "Ok([])",
        // A user's meta writes under `[users] meta`: `[meta]` names none of it.
        r#"Err(SdkError::Denied("user meta _ext_title is not in the manifest's [users] meta"))"#,
        "Ok([])",
        r#"Err(SdkError::Denied("user meta _ext_title is not in the manifest's [users] meta"))"#,
        "Ok([])",
        failed,
        r#"Ok(true) Ok([Text("p")])"#,
        // A user's meta reads and writes under `[users] meta` and a profile's
        // reads under `profiles`; a post's keep to `[meta]`.
        "Ok([]) Ok([])",
        r#"Err(SdkError::Denied("meta key ext_title is not in the manifest"))"#,
        "Ok(true)",
    ];
    assert_eq!(round(&request, "ext_meta"), expected.join(" "));
    Ok(())
}

#[test]
fn queries_read_public_and_granted_post_types_and_meta_keys() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let invalid = r#"Err(SdkError::Invalid("post_type names the post types read"))"#;
    let by_status = r#"Err(SdkError::Failed("ext_hold false false, ext_closed false false"))"#;
    let expected = [
        "Ok(([1, 2], 3, 1)) Ok(([1, 2], 3, 1)) Ok(([1, 2], 3, 1))",
        r#"Err(SdkError::Denied("post type secret is not in the manifest"))"#,
        invalid,
        invalid,
        invalid,
        r#"Err(SdkError::Failed("the database went away"))"#,
        r#"Err(SdkError::Invalid("query variables are an object"))"#,
        r#"Err(SdkError::Invalid("not JSON"))"#,
        "Ok(([1, 2], 3, 1))",
        r#"Err(SdkError::Denied("meta key _secret is not in the manifest"))"#,
        r#"Err(SdkError::Denied("meta key _secret is not in the manifest"))"#,
        r#"Err(SdkError::Invalid("a meta key is a string"))"#,
        "Ok(([1, 2], 3, 1))",
        "Ok(([1, 2], 3, 1))",
        by_status,
        by_status,
        by_status,
        "Ok(([1, 2], 3, 1))",
        "Ok(([1, 2], 3, 1))",
        r#"Err(SdkError::Invalid("post__in is at most 256 entries"))"#,
        r#"Err(SdkError::Invalid("the terms of a tax_query clause is at most 256 entries"))"#,
        r#"Err(SdkError::Invalid("tax_query is at most 256 entries"))"#,
        "Ok(([1, 2], 3, 1))",
        "Ok(([1, 2], 3, 1))",
        "Ok(([1, 2], 3, 1))",
        r#"Err(SdkError::Denied("taxonomy secret_tax is not in the manifest's [taxonomies] read"))"#,
        r#"Err(SdkError::Denied("taxonomy secret_tax is not in the manifest's [taxonomies] read"))"#,
        r#"Err(SdkError::Invalid("the terms of a tax_query clause is at most 256 entries"))"#,
        r#"Err(SdkError::Invalid("a tax_query clause names its taxonomy"))"#,
        r#"Err(SdkError::Invalid("a tax_query clause names its taxonomy"))"#,
        // A search of no post type names those the extension may read.
        r#"Err(SdkError::Failed("searched post"))"#,
        r#"Err(SdkError::Failed("searched post"))"#,
        "Ok(([1, 2], 3, 1))",
        "Ok(([1, 2], 3, 1))",
        r#"Err(SdkError::Failed("true"))"#,
        r#"Ok(Some((1, "post", "Post 1")))"#,
        r#"Err(SdkError::Denied("post type secret is not in the manifest"))"#,
        "Ok(None)",
        r#"Err(SdkError::Failed("the database went away"))"#,
    ];
    assert_eq!(round(&request, "ext_query"), expected.join(" "));
    Ok(())
}

#[test]
fn cron_hooks_are_checked_against_their_grant() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let denied = r#"Err(SdkError::Denied("wp_version_check is not in the manifest"))"#;
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let invalid = r#"Err(SdkError::Invalid("a value that does not decode"))"#;
    let expected = [
        "Ok(()) Ok(()) Ok(()) Some(50) Some(70) Ok(2) None Some(70)",
        denied,
        denied,
        "None",
        failed,
        failed,
        invalid,
        invalid,
        "None",
        "Ok(())",
        "Ok(())",
        r#"[("hourly", 3600), ("twicedaily", 43200), ("daily", 86400), ("weekly", 604800), ("ext_minute", 60), ("ext_week", 604800)]"#,
    ];
    assert_eq!(round(&request, "ext_cron"), expected.join(" "));
    Ok(())
}

#[test]
fn mail_assets_users_and_translations() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let mail = [
        "Ok(true)",
        r#"Err(SdkError::Denied("uploads/other/a.pdf is not in a folder the manifest grants"))"#,
        r#"Err(SdkError::Failed("the database went away"))"#,
    ];
    assert_eq!(round(&request, "ext_mail"), mail.join(" "));
    let auth = r#"7 true false false "nonce-ext" 1 0 "Hello@ext" "Post|noun@ext" "items@ext" "item|ctx@ext""#;
    assert_eq!(round(&request, "ext_auth"), auth);
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let assets = [
        "Ok(()) Ok(())",
        r#"Err(SdkError::Invalid("an asset has a handle"))"#,
        r#"Err(SdkError::Invalid("../wp-config.php is not a file inside public/"))"#,
        failed,
        "Ok(())",
        failed,
        "Ok(())",
        failed,
        "Ok(true)",
        failed,
        "Ok(true)",
        failed,
        "Ok(true)",
        r#"Err(SdkError::Invalid("1st is not a JavaScript name"))"#,
        r#"Err(SdkError::Invalid("$l10n is a JSON object or array"))"#,
        "Ok(()) Ok(()) Ok(true)",
        failed,
        "Ok(())",
        "Ok(()) Ok(()) Ok(())",
        r#"Err(SdkError::Invalid(" is not an id an extension registers a script module under"))"#,
        r#"Err(SdkError::Invalid("@wordpress/a is not an id an extension registers a script module under"))"#,
        r#"Err(SdkError::Invalid("../a.js is not a file inside public/"))"#,
        r#"Err(SdkError::Invalid("a dependency names a script module"))"#,
        r#"Err(SdkError::Invalid("a dependency names a script module"))"#,
        failed,
        "Ok(())",
        failed,
    ];
    assert_eq!(round(&request, "ext_assets"), assets.join(" "));
    let logged = site.logged();
    assert_eq!(
        logged.first().map(String::as_str),
        Some(r#"mail ["a@example.com"] ["uploads/ext_uploads/a.pdf"]"#)
    );
    let assets = [
        r#"asset ext Asset { kind: Script, handle: "ext-app", src: "js/app.js", deps: ["jquery"], version: Some("1.0"), placement: "true" }"#,
        r#"asset ext Asset { kind: Style, handle: "ext-inline", src: "", deps: ["jquery"], version: None, placement: "true" }"#,
    ];
    for asset in assets {
        assert!(logged.contains(&asset.to_string()), "{logged:?}");
    }
    let module = r#"module ext ScriptModule { id: "ext/a", src: "js/a.js", deps: [("ext/base", false)], version: Some("1.0"), in_footer: true, fetchpriority: "auto" }"#;
    assert!(logged.contains(&module.to_string()), "{logged:?}");
    assert!(logged.contains(&"enqueue module ext/a".to_string()));
    for priority in ["low", "high"] {
        let wanted = format!(r#"fetchpriority: "{priority}" }}"#);
        let id = format!("id: \"ext/{priority}\"");
        assert!(
            logged
                .iter()
                .any(|l| l.contains(&id) && l.ends_with(&wanted)),
            "{logged:?}"
        );
    }
    assert!(logged.contains(&"enqueue Script ext-app".to_string()));
    assert!(logged.contains(&"inline Script ext-app var x = 1; true".to_string()));
    assert!(logged.contains(&"data Script ext-app strategy defer".to_string()));
    let translations = r#"translations ext-app hyscribe-test Some("languages")"#;
    assert!(logged.contains(&translations.to_string()));
    Ok(())
}

/// An extension's own errors do not stop it, so a request keeps the first 256;
/// a fault that stops it is always kept.
#[test]
fn a_request_keeps_256_errors_of_extensions() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    for _ in 0..300 {
        request.filter("ext_error", Value::Null, &[]);
    }
    assert_eq!(request.reports().len(), 256);
    request.filter("ext_grow", Value::Int(32), &[]);
    let reports = request.reports();
    assert_eq!(reports.len(), 257);
    assert_eq!(reports.last().map(|r| &r.fault), Some(&Fault::Memory));
    Ok(())
}

#[test]
fn chains_interleave_extensions_by_priority() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    // Both add `ext`, which is listed once.
    assert_eq!(request.shortcode_tags(), ["ext"]);
    assert_eq!(
        request.filter("ext_chain", text("y"), &[]),
        text("y1@ext1@ext-b2@ext2@ext-b")
    );
    assert_eq!(
        request.filter("ext_action", text("v"), &[]),
        text("seen:seen:v")
    );
    request.action("ext_action", &[text("w"), Value::Int(2)]);
    request.action("ext_action", &[text("w"), Value::Int(2)]);
    assert_eq!(round(&request, "ext_current"), r#"Some("ext_current") 2"#);
    let expected = [
        r#"Text("x1@ext1@ext-b2@ext2@ext-b")"#,
        r#"Text("seen:v")"#,
        r#"Text("v")"#,
        r#"Text("m")"#,
        r#"Text("n")"#,
        r#"Text("z1@ext2@ext1@ext1@ext-b2@ext2@ext-b")"#,
        r#"Some("ext_fire")"#,
        r#"Err(SdkError::Invalid("no such chain in this call"))"#,
        r#"Ok((4, Err(SdkError::Invalid("no such step")), Err(SdkError::Invalid("a value that does not decode"))))"#,
    ];
    // Both run their round and `ext-b`'s answer comes last: its nested chain
    // skips `ext-b` itself, which is running, and runs `ext`'s callbacks.
    let fired = request.filter("ext_fire", Value::Null, &[]);
    assert_eq!(fired, text(&expected.join(" ")));
    let seen = site
        .logged()
        .into_iter()
        .filter(|line| line.ends_with(":seen"))
        .count();
    assert_eq!(seen, 14);
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

#[test]
fn a_run_of_other_extensions_is_one_step() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b", "ext-c"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        request.filter("ext_chain", text("y"), &[]),
        text("y1@ext1@ext-b1@ext-c2@ext2@ext-b2@ext-c")
    );
    // `ext-c` answers last: its view of `ext_chain`'s six callbacks is four
    // links, `ext`'s and `ext-b`'s at each priority run as one step.
    let fired = round(&request, "ext_fire");
    assert!(
        fired.starts_with(r#"Text("x1@ext1@ext-b1@ext-c2@ext2@ext-b2@ext-c")"#),
        "{fired}"
    );
    assert!(fired.ends_with(r#"Ok((4, Err(SdkError::Invalid("no such step")), Err(SdkError::Invalid("a value that does not decode"))))"#), "{fired}");
    Ok(())
}

/// The test extension as the parent plugin, and the test add-on after it if
/// `with_addon`: two components, each its own extension with its own grants.
fn load_parent(with_addon: bool) -> Result<Loaded, Fault> {
    let host = Host::new()?;
    let mut list = Vec::new();
    let mut folders = Vec::new();
    let parts = [
        ("ext", component(), grants()),
        ("addon", addon(), addon_grants()),
    ];
    for (slug, wasm, grants) in parts.into_iter().take(1 + usize::from(with_addon)) {
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        list.push(Arc::new(host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug,
            wasm,
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?));
        folders.push(folder);
    }
    let extensions = Arc::new(Extensions::new(list));
    Ok(Loaded {
        host,
        extensions,
        folders,
    })
}

/// ADR 0035: an add-on gives its parent a form tag and a widget through the
/// hooks that already cross between extensions, a filter named after the
/// component, with text and JSON as its values. The parent asks whether
/// anyone answers for a name, and each side runs under its own grants.
#[test]
fn an_add_on_extends_its_parent_through_hooks() -> Result<(), Fault> {
    let alone = load_parent(false)?;
    let request = alone.request(&TestSite::new());
    assert_eq!(
        request.filter("ext_form", text("stars"), &[]),
        text("<!-- no tag stars -->")
    );
    assert_eq!(request.filter("ext_widget", text("banner"), &[]), text(""));

    let loaded = load_parent(true)?;
    let request = loaded.request(&TestSite::new());
    let tag = concat!(
        r#"<span class="stars" data-name="stars" "#,
        r#"data-options="{&quot;value&quot;:&quot;3&quot;}">*****</span>"#
    );
    assert_eq!(
        request.filter("ext_form", text("stars other"), &[]),
        text(&format!("{tag}<!-- no tag other -->"))
    );
    // The add-on's controls are added to the parent's own list, and its
    // markup is made from the settings the parent handed over.
    let controls = concat!(
        r#"[{"name":"width","type":"number","default":100},"#,
        r#"{"name":"title","type":"text","default":"Welcome"}]"#
    );
    let banner = concat!(
        r#"<div class="banner" data-settings="{&quot;title&quot;:&quot;Hi &lt;b&gt;&quot;,"#,
        r#"&quot;width&quot;:100}"></div>"#
    );
    assert_eq!(
        request.filter("ext_widget", text("banner"), &[]),
        text(&format!("{controls} {banner}"))
    );
    assert_eq!(request.reports(), Vec::new());

    // A fault in the add-on leaves the parent's page whole: what it had
    // answered stays, it answers nothing more in this request, and the
    // report names the add-on and the hook it faulted on.
    assert_eq!(
        request.filter("ext_form", text("stars boom stars"), &[]),
        text(tag)
    );
    let reports = request.reports();
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].extension, "addon");
    assert_eq!(reports[0].hook, "ext_form_tag_render_boom");
    // The next request runs it again.
    let next = loaded.request(&TestSite::new());
    assert_eq!(next.filter("ext_form", text("stars"), &[]), text(tag));
    Ok(())
}

#[test]
fn removes_its_own_callbacks_for_the_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.shortcode_tags(), ["ext"]);
    assert_eq!(
        round(&request, "ext_remove"),
        r#"[true, false, false, true, false, false] Text("x2@ext")"#
    );
    assert_eq!(request.filter("ext_chain", text("y"), &[]), text("y2@ext"));
    assert_eq!(request.shortcode("ext", Value::Null, Value::Null), None);
    assert!(request.shortcode_tags().is_empty());
    let next = loaded.request(&TestSite::new());
    assert_eq!(next.shortcode_tags(), ["ext"]);
    assert_eq!(
        next.filter("ext_chain", text("y"), &[]),
        text("y1@ext2@ext")
    );
    Ok(())
}

/// What the site is asked on the basics route's `part` with `grants`.
fn basics_asked(grants: Grants, part: &str) -> Result<Vec<String>, Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    let site = TestSite::new();
    let request = Request::new(&host, &extensions, site.clone());
    let routes = request.routes();
    let (at, route) = routes
        .iter()
        .find(|(_, route)| route.path.contains("basics"))
        .ok_or(Fault::Disabled)?;
    let params = Value::Array(vec![(Key::String("part".into()), text(part))]);
    let asking = Value::Array(vec![(Key::String("params".into()), params)]);
    let _ = request.route(*at, route.callback, &[asking]);
    Ok(site.logged())
}

/// The basics route's current user and plugin URLs reach the site as the
/// manifest grants them: the profile and login grants with the user, the
/// plugin's main file in its own folder with each plugin path.
#[test]
fn the_basics_route_asks_the_site_with_the_grants() -> Result<(), Fault> {
    let user = |profile: bool, login: bool, email: bool| {
        let args = [profile, login, email].map(Value::Bool).to_vec();
        format!(
            "context {:?}",
            ContextCall::Get("wp_get_current_user".into(), args)
        )
    };
    let users = |grants: Grants| basics_asked(grants, "users");
    assert!(users(grants())?.contains(&user(true, true, true)));
    let profiles_only = Grants {
        logins: false,
        ..grants()
    };
    let no_address = Grants {
        own_email: false,
        ..grants()
    };
    assert!(users(no_address)?.contains(&user(true, true, false)));
    assert!(users(profiles_only)?.contains(&user(true, false, true)));
    let mut logins_only = Grants {
        profiles: false,
        own_email: false,
        ..grants()
    };
    logins_only.database.read.remove("users");
    assert!(users(logins_only)?.contains(&user(false, false, false)));
    // The package's own folder, `ext`, not the folder of its `replaces`.
    let file = Value::String(b"ext/hyscribe-test.php".to_vec());
    let plugin = |name: &str, path: &str| {
        let args = vec![Value::String(path.as_bytes().to_vec()), file.clone()];
        format!("context {:?}", ContextCall::Get(name.into(), args))
    };
    let logged = basics_asked(grants(), "urls")?;
    for expected in [
        plugin("plugins_url", "js/a.js"),
        plugin("plugins_url", ""),
        plugin("plugin_dir_url", ""),
    ] {
        assert!(logged.contains(&expected), "{expected} in {logged:?}");
    }
    Ok(())
}

#[test]
fn serves_shortcodes_blocks_and_routes() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let atts = Value::Array(vec![(Key::String("id".into()), Value::Int(5))]);
    assert_eq!(
        request.shortcode("ext", atts, text("inner")),
        Some(text(r#"<b class="ext-code">{"id":5}|"inner"|"ext"</b>"#))
    );
    assert_eq!(request.shortcode("gallery", Value::Null, Value::Null), None);
    // Its content handed to the site's `do_shortcode()`, or an error that
    // leaves the tag as written.
    let nest = Value::Array(vec![(Key::String("nest".into()), Value::Int(1))]);
    assert_eq!(
        request.shortcode("ext", nest.clone(), text("[ext]")),
        Some(text("<u>done [ext]</u>"))
    );
    assert_eq!(
        request.shortcode("ext", nest.clone(), Value::Null),
        Some(text("<u>done </u>"))
    );
    let large = Value::String(vec![b'a'; (8 << 20) + 1]);
    let other = loaded.request(&TestSite::new());
    assert_eq!(other.shortcode("ext", nest.clone(), text("fail")), None);
    assert_eq!(other.shortcode("ext", nest, large), None);
    assert!(!other.reports().is_empty());
    assert_eq!(
        request.block(0, 0, [Value::Null, text("c"), Value::Bool(false)]),
        Some(text(r#"<div>[Null, Text("c"), Bool(false)]</div>"#))
    );
    assert_eq!(
        request.block(0, 1, [Value::Null, Value::Null, Value::Null]),
        None
    );
    assert_eq!(
        request.block(0, 8, [Value::Null, Value::Null, Value::Null]),
        None
    );
    assert_eq!(
        request.block(1, 0, [Value::Null, Value::Null, Value::Null]),
        None
    );
    // Its REST routes, each callback by number within its own route.
    let routes = request.routes();
    assert_eq!(routes.len(), 26);
    assert_eq!(routes[3].0, (0, 3));
    let asking = Value::Array(vec![(Key::String("ask".into()), text("x"))]);
    let got = Value::Array(vec![(Key::String("got".into()), asking.clone())]);
    let ask = std::slice::from_ref(&asking);
    assert_eq!(route(&request, "GET /items", "Route", ask), Some(got));
    assert_eq!(
        route(&request, "GET /items", "Permission", ask),
        Some(Value::Bool(true))
    );
    assert_eq!(
        route(&request, "DELETE /items/(?P<id>\\d+)", "Editor", ask),
        Some(Value::Bool(true))
    );
    assert_eq!(
        route(&request, "GET /closed", "Closed", ask),
        Some(Value::Bool(false))
    );
    let named = [text("hi"), asking.clone(), text("title")];
    assert_eq!(
        route(&request, "POST /need", "Upper", &named),
        Some(text("HI"))
    );
    let code = |given: &str| [text(given), asking.clone(), text("code")];
    assert_eq!(
        route(&request, "POST /need", "Valid", &code("no")),
        Some(Value::Bool(false))
    );
    let error = route(&request, "POST /need", "Valid", &code("x"));
    assert_eq!(
        error.as_ref().and_then(|e| e.get_str("code")),
        Some(&text("ext_code"))
    );
    let status =
        |error: Option<Value>| error.and_then(|e| e.get_path(&["data", "status"]).cloned());
    assert_eq!(
        status(route(&request, "GET /denied", "Denied", ask)),
        Some(Value::Int(403))
    );
    assert_eq!(
        status(route(&request, "GET /fail", "Fail", ask)),
        Some(Value::Int(409))
    );
    // Another route's callback, a route or an extension it does not have.
    assert_eq!(route(&request, "GET /items", "Upper", &named), None);
    assert_eq!(
        route(&request, "GET /post/(?P<id>\\d+)", "Route", ask),
        None
    );
    let past = request.routes().len();
    assert_eq!(request.route((0, past), callback("Route"), ask), Ok(None));
    assert_eq!(request.route((1, 0), callback("Route"), ask), Ok(None));
    assert_eq!(request.reports(), []);
    // A trap stops the extension for the request.
    let unrun = Err(hyscribe_model::hooks::Unrun);
    assert_eq!(ran(&request, "GET /trap", "Trap", ask), unrun);
    assert_eq!(ran(&request, "GET /items", "Permission", ask), unrun);
    let reports = request.reports();
    assert!(
        matches!(reports.as_slice(), [Report { hook, callback: Some(trapped), fault: Fault::Trap(_), .. }] if hook == "/ext/v1/trap" && *trapped == callback("Trap")),
        "{reports:?}"
    );
    Ok(())
}

#[test]
fn an_answer_that_fails_keeps_the_value() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        request.filter("the_content", Value::Int(7), &[]),
        Value::Int(7)
    );
    assert_eq!(
        request.filter("ext_bad_json", text("kept"), &[]),
        text("kept")
    );
    assert_eq!(request.filter("ext_error", text("kept"), &[]), text("kept"));
    assert_eq!(
        request.filter("ext_echo", Value::String(vec![0xff]), &[]),
        Value::String(vec![0xff])
    );
    let report = |hook: &str, named: &str, fault| Report {
        extension: "ext".into(),
        hook: hook.into(),
        callback: Some(callback(named)),
        fault,
    };
    assert_eq!(
        request.reports(),
        [
            report(
                "the_content",
                "Content",
                Fault::Guest("no such callback, or not its argument".into())
            ),
            report(
                "ext_bad_json",
                "BadJson",
                Fault::Value("its answer does not decode".into())
            ),
            report("ext_error", "Refuse", Fault::Guest("guest says no".into())),
            report(
                "ext_echo",
                "Echo",
                Fault::Value("an argument does not cross".into())
            ),
        ]
    );
    assert_eq!(
        request.filter("the_content", text("x"), &[]),
        text("x<!-- ext -->")
    );
    assert_eq!(loaded.record(0), Some(Record::default()));
    Ok(())
}

#[test]
fn three_faults_in_ten_minutes_disable() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    for (at, hook) in [
        (1_000, "ext_trap"),
        (1_300, "ext_stack"),
        (1_600, "ext_trap"),
    ] {
        site.now.store(at, std::sync::atomic::Ordering::Relaxed);
        let request = loaded.request(&site);
        assert_eq!(request.filter(hook, text("kept"), &[]), text("kept"));
        assert_eq!(
            request.filter("the_content", text("kept"), &[]),
            text("kept")
        );
        let reports = request.reports();
        assert!(
            matches!(
                reports.as_slice(),
                [Report {
                    fault: Fault::Trap(_),
                    ..
                }]
            ),
            "{reports:?}"
        );
    }
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    assert!(extension.disabled());
    assert_eq!(extension.record().disabled(), Some(1_600));
    assert_eq!(extension.record().faults().len(), 3);
    assert_eq!(loaded.record(0), Some(extension.record()));
    let request = loaded.request(&site);
    assert_eq!(request.filter("the_content", text("x"), &[]), text("x"));
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(request.activate(0), Err(Fault::Disabled));
    assert!(request.routes().is_empty() && request.shortcode_tags().is_empty());
    assert!(request.rewritten().is_empty() && request.query_vars().is_empty());
    assert!(request.image_sizes().is_empty());
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let again = Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder,
    };
    assert_eq!(loaded.host.load(again).err(), Some(Fault::Disabled));
    faults::clear(folder).map_err(|e| Fault::Refused(e.to_string()))?;
    let cleared = Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder,
    };
    assert!(!loaded.host.load(cleared)?.disabled());
    Ok(())
}

/// An answer ends the chain and takes no other, the 404 page lets it carry
/// on, and none is taken off `parse_request` and `template_redirect`.
#[test]
fn answers_front_end_requests() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let rewritten = request.rewritten();
    // Its post types and taxonomy come first, as its `init` registers them first.
    let names: Vec<&str> = rewritten
        .iter()
        .filter_map(|each| match each {
            Rewritten::PostType(name, _) => Some(name.as_str()),
            Rewritten::Taxonomy(taxonomy) => Some(taxonomy.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        names,
        [
            "ext_item",
            "ext_note",
            "ext_kind",
            "ext_cat",
            "ext_tally",
            "ext_tally_set",
            "ext_odd"
        ]
    );
    let rules = rewritten.get(7..).unwrap_or_default();
    assert_eq!(rules.len(), 6);
    let bottom = Rule {
        regex: "([^/]+)-ext$".into(),
        query: "index.php?ext_map=$matches[1]".into(),
        top: false,
    };
    assert_eq!(rules.get(5), Some(&Rewritten::Rule(bottom)));
    let added = [
        "ext_map",
        "ext_n",
        "ext_style",
        "ext_late",
        "ext_early",
        "ext_reads",
        "ext_ctx",
        "ext_life",
        "ext_file",
    ];
    assert_eq!(extension.query_vars(), added);
    // The names that kept them apart while `init` ran are not kept.
    assert!(extension.registered.query_var_names.is_empty());
    let size = |name: &str, width, height, crop| AddedSize {
        name: name.into(),
        width,
        height,
        crop,
    };
    let list = |at: &[&str]| {
        let at = at.iter().enumerate();
        let at = at.map(|(n, to)| (Key::Int(n as i64), Value::String(to.as_bytes().to_vec())));
        Value::Array(at.collect())
    };
    let sizes = [
        size("ext_wide", 600, 0, Value::Bool(false)),
        size("ext_crop", 200, 200, Value::Bool(true)),
        size("ext_corner", 100, 100, list(&["left", "top"])),
    ];
    assert_eq!(extension.image_sizes(), sizes);
    assert_eq!(request.image_sizes(), sizes);
    assert_eq!(request.query_vars(), added);
    // The post types are the extension's, for the random content requests
    // that look at the ones registered.
    let kinds: Vec<String> = request
        .post_types()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(kinds, ["ext_item", "ext_note"]);
    // Each with the taxonomies registered for it.
    let own = request.own_types();
    assert_eq!(own.len(), 2);
    assert_eq!(own[0].name, "ext_item");
    assert_eq!(own[0].taxonomies[0].name, "ext_kind");
    assert!(own[1].taxonomies.iter().all(|t| t.name != "ext_kind"));
    assert_eq!(request.taxonomies(), extension.taxonomies());
    assert_eq!(request.taxonomies()[0].name, "ext_kind");
    let denied = |hooks: &str| format!("Err(SdkError::Denied(\"answered on {hooks} only\"))");
    let init = r#"Err(SdkError::Denied("registered in init only"))"#;
    let off = [
        init,
        init,
        init,
        &denied("parse_request or template_redirect or wp_ajax_* or load-*"),
        &denied(
            "wp_loaded or parse_request or wp or template_redirect or wp_ajax_* or load-* or admin_action_* or admin_init",
        ),
        &denied("template_redirect"),
        &denied("load-* or admin_action_* or pre_comment_on_post or admin_init"),
        r#"Err(SdkError::Invalid("a status from 100 to 599"))"#,
        &denied("admin_enqueue_scripts or load-*"),
        init,
        r#"Err(SdkError::Denied("edit_posts is not its own capability in [roles] capabilities"))"#,
        r#"Err(SdkError::Denied("ext_cap is not one of WordPress's capabilities"))"#,
        init,
        r#"Err(SdkError::Invalid("at most 64 capabilities"))"#,
        init,
        &denied("parse_request or template_redirect or load-*"),
    ];
    assert_eq!(round(&request, "ext_rewrite"), off.join(" "));
    let asked = |vars: &[(&str, &str)]| {
        let vars = vars.iter().map(|(k, v)| (k.to_string(), v.to_string()));
        request.set_query_vars(vars.collect());
    };
    let fired = |part| {
        request.action_between("template_redirect", &[], part);
        request.answer()
    };
    let (early, late, all) = ((i32::MIN, 9), (10, i32::MAX), (i32::MIN, i32::MAX));
    let headers = |pairs: &[(&str, &str)]| {
        let each = pairs.iter().map(|(n, v)| (n.to_string(), v.to_string()));
        each.collect::<Vec<_>>()
    };
    let xml = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?><list n=\"2\"/>\n".to_vec();
    let robots = ("X-Robots-Tag", "noindex, follow");
    let list = headers(&[robots, ("Content-Type", "text/xml; charset=UTF-8")]);
    let plain = headers(&[("Content-Type", "text/plain; charset=UTF-8")]);
    asked(&[("ext_map", "list"), ("ext_n", "2"), ("ext_late", "1")]);
    assert_eq!(
        fired(early),
        Some(Answer::Sent(0, list.clone(), xml.clone()))
    );
    assert_eq!(
        fired(late),
        Some(Answer::Sent(200, plain, b"late".to_vec()))
    );
    // At once, the first answer ends it; the action counts once a part.
    assert_eq!(fired(all), Some(Answer::Sent(0, list, xml)));
    let late_plain = headers(&[("Content-Type", "text/plain; charset=UTF-8")]);
    asked(&[("ext_late", "1")]);
    assert_eq!(fired((10, 19)), None);
    let at_20 = Answer::Sent(200, late_plain.clone(), b"late".to_vec());
    assert_eq!(fired((20, 20)), Some(at_20));
    asked(&[]);
    assert_eq!(fired(early), None);
    assert_eq!(fired(all), None);
    // Each part from the first priority, and only those.
    assert_eq!(request.0.did_action(0, "template_redirect"), 4);
    asked(&[("ext_map", "nope"), ("ext_late", "1")]);
    assert_eq!(fired(early), Some(Answer::NotFound));
    asked(&[("ext_map", "nope"), ("ext_late", "1")]);
    let carried = Some(Answer::Sent(200, late_plain, b"late".to_vec()));
    assert_eq!(fired(all), carried);
    asked(&[("ext_map", "list"), ("ext_n", "1")]);
    let page_one = Answer::Redirect("/ext-list.xml".into(), 301, "HyScribe Test".into(), false);
    assert_eq!(fired(early), Some(page_one));
    asked(&[("ext_map", "round")]);
    let checks = [
        "Ok(())",
        "Ok(())",
        r#"Err(SdkError::Invalid("a status from 200 to 599, but a redirection"))"#,
        r#"Err(SdkError::Invalid("at most 64 headers of 1024 bytes and 8 MiB of body"))"#,
        r#"Err(SdkError::Invalid("a redirection status, and a location and name of at most 1024 bytes"))"#,
        r#"Some("round")"#,
        "None",
    ];
    let checked = checks.join(" ").into_bytes();
    assert_eq!(fired(early), Some(Answer::Sent(200, Vec::new(), checked)));
    let again = r#"Err(SdkError::Invalid("the request is answered"))"#;
    assert_eq!(site.option("ext"), Some(text(again)));
    // A file the host sends: the call's arguments are the answer, a call it
    // refuses is printed, and a second call after the first is refused.
    let file = |path: &str, name: &str, kind: Option<&str>, inline| {
        let opened = site.open_upload(path).unwrap();
        Answer::File(
            path.into(),
            name.into(),
            kind.map(String::from),
            inline,
            opened,
        )
    };
    let pdf = |name: &str, kind, inline| file("ext_downloads/a.pdf", name, kind, inline);
    let opened = site.open_upload("ext_downloads/a.pdf").unwrap();
    assert_eq!(opened, opened.clone());
    let another = Opened {
        file: Arc::new(
            std::fs::File::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap(),
        ),
        size: opened.size,
    };
    assert_ne!(opened, another);
    let resized = Opened {
        size: opened.size + 1,
        ..opened.clone()
    };
    assert_ne!(opened, resized);
    for (which, sent) in [
        ("plain", pdf("a.pdf", None, false)),
        ("inline", pdf("a.pdf", None, true)),
        ("typed", pdf("a.pdf", Some("application/x-ext"), false)),
        ("page", pdf("a.html", Some("text/html"), true)),
        ("quote", pdf("a\"b\\c.pdf", None, false)),
        (
            "deep",
            file("ext_downloads/2026/12/deep.txt", "deep.txt", None, false),
        ),
        ("twice", pdf("a.pdf", None, false)),
    ] {
        asked(&[("ext_file", which)]);
        assert_eq!(fired(early), Some(sent), "{which}");
    }
    assert_eq!(site.option("ext_ran"), Some(text(again)));
    let refusal = |why: &str| {
        let plain = headers(&[("Content-Type", "text/plain; charset=UTF-8")]);
        Some(Answer::Sent(200, plain, why.as_bytes().to_vec()))
    };
    let outside = "other/a.pdf";
    let not_granted = |path: &str| {
        format!(
            "SdkError::Denied(\"{path} is not in a folder the manifest's serve_folders grants\")"
        )
    };
    for (which, why) in [
        ("outside", not_granted(outside)),
        ("hidden", not_granted("ext_downloads/.htaccess")),
        (
            "name",
            r#"SdkError::Invalid("a file name of 1 to 255 bytes with no control character")"#
                .into(),
        ),
        (
            "type",
            r#"SdkError::Invalid("a type of the form type/subtype of at most 255 bytes")"#.into(),
        ),
        (
            "gone",
            r#"SdkError::Invalid("ext_downloads/gone.pdf is not a plain file in its granted folder")"#
                .into(),
        ),
    ] {
        asked(&[("ext_file", which)]);
        assert_eq!(fired(early), refusal(&why), "{which}");
    }
    asked(&[("ext_file", "unlisted")]);
    assert_eq!(fired(early), None);
    asked(&[("ext_early", "round")]);
    request.action_between("parse_request", &[], all);
    let refused = denied("template_redirect").into_bytes();
    let early_plain = headers(&[("Content-Type", "text/plain; charset=UTF-8")]);
    assert_eq!(
        request.answer(),
        Some(Answer::Sent(200, early_plain, refused))
    );
    assert_eq!(request.answer(), None);
    Ok(())
}

/// `wp_loaded`, `rest_api_init`, `wp` and `shutdown` reach the extension with
/// the request's query vars: it may redirect on `wp_loaded` and `wp`, answer
/// no body on any, and answer nothing on the last.
#[test]
fn the_request_s_lifecycle_hooks_are_heard_and_redirect_before_the_page() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let asked = |mode: &str| {
        let vars = [("ext_life".to_string(), mode.to_string())];
        request.set_query_vars(vars.into_iter().collect());
        site.set_option("ext_life", "");
    };
    let all = (i32::MIN, i32::MAX);
    let away = Answer::Redirect("/ext-life-moved".into(), 302, "HyScribe Test".into(), false);
    // Not asked for: nothing is logged and nothing answered.
    request.set_query_vars(BTreeMap::new());
    for hook in ["wp_loaded", "rest_api_init", "wp", "shutdown"] {
        request.action_between(hook, &[], all);
        assert_eq!(request.answer(), None, "{hook}");
    }
    assert_eq!(site.option("ext_life"), None);
    // Logged with how many times each hook had fired, and answering on the
    // first two only where asked.
    asked("loaded");
    request.action("wp_loaded", &[]);
    assert_eq!(request.answer(), Some(away.clone()));
    asked("loaded");
    request.action("wp", &[]);
    assert_eq!(request.answer(), None);
    asked("wp");
    request.action("wp", &[]);
    assert_eq!(request.answer(), Some(away));
    asked("1");
    request.action("rest_api_init", &[]);
    assert_eq!(request.answer(), None);
    let log = site.option("ext_life");
    assert_eq!(log, Some(text("rest_api_init 0,2,2,0,0,3,0,1\n")));
    asked("1");
    request.action("shutdown", &[]);
    assert_eq!(request.answer(), None);
    let log = site.option("ext_life");
    assert_eq!(log, Some(text("shutdown 0,2,2,0,0,3,0,2\n")));
    // A body answers on neither, and a redirect on the first two only.
    let denied = |hooks: &str| format!("Err(SdkError::Denied(\"answered on {hooks} only\"))");
    let body = denied("parse_request or template_redirect or wp_ajax_* or load-*");
    let moved = denied(
        "wp_loaded or parse_request or wp or template_redirect or wp_ajax_* or load-* or admin_action_* or admin_init",
    );
    let expected = [
        ("wp_loaded", body.as_str(), "Ok(())"),
        ("wp", body.as_str(), "Ok(())"),
        ("shutdown", body.as_str(), moved.as_str()),
    ];
    for (hook, body, moved) in expected {
        asked("answers");
        request.action(hook, &[]);
        let line = format!("{hook} {body} {moved}\n");
        assert_eq!(site.option("ext_life"), Some(text(&line)), "{hook}");
        request.answer();
    }
    Ok(())
}

/// A cookie, `nocache_headers()` and a header go with the answer from
/// `wp_loaded` and `wp`, under the grants the manifest names, and with a
/// redirect made there; WordPress's own cookie names stay refused.
#[test]
fn the_answer_gains_cookies_and_headers_from_wp_loaded_and_wp() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    for (hook, name) in [("wp_loaded", "loaded"), ("wp", "wp")] {
        let request = loaded.request(&site);
        let mode = format!("send-{name}-redirect");
        request.set_query_vars([("ext_life".to_string(), mode)].into());
        request.action(hook, &[]);
        let sending = request.sending();
        let cookie = Cookie {
            name: "ext_pref".into(),
            value: name.as_bytes().to_vec(),
            expires: 0,
            scripts: false,
        };
        assert_eq!(sending.cookies, [cookie], "{hook}");
        let header = Header::Named("X-Ext-Sent".into(), name.into());
        assert_eq!(sending.headers, [Header::Nocache, header], "{hook}");
        assert!(sending.personal, "{hook}");
        let away = Answer::Redirect("/ext-life-moved".into(), 302, "HyScribe Test".into(), false);
        assert_eq!(request.answer(), Some(away), "{hook}");
        // Its own names only: WordPress's are refused.
        let request = loaded.request(&site);
        let mode = format!("send-{name}-core");
        request.set_query_vars([("ext_life".to_string(), mode)].into());
        request.action(hook, &[]);
        let kept = request.sending().cookies;
        assert_eq!(kept.len(), 1, "{hook}");
        assert!(
            kept.iter().all(|cookie| cookie.name == "ext_pref"),
            "{hook}"
        );
    }
    Ok(())
}

/// An admin page's load action (SDK 0.8) answers with `wp_die()` or
/// `wp_safe_redirect()`, or lets the page print.
#[test]
fn an_admin_page_s_load_action_dies_or_redirects() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let load = "load-toplevel_page_hyscribe-test-top";
    let died =
        |message: &str, title: &str, status| Answer::Died(message.into(), title.into(), status);
    for (hooks, answer) in [
        ("die", died("<p>Not <em>now</em>.</p>", "Stopped", 403)),
        ("die-plain", died("Plain.", "", 500)),
        (
            "away",
            Answer::Redirect("https://evil.test/x".into(), 301, "WordPress".into(), false),
        ),
    ] {
        site.set_option("ext_hooks", hooks);
        request.action(load, &[]);
        assert_eq!(request.answer(), Some(answer), "{hooks}");
    }
    site.set_option("ext_hooks", "off");
    request.action(load, &[]);
    assert_eq!(request.answer(), None);
    Ok(())
}

/// An extension's own admin action (SDK 0.10) dies whenever it likes, and
/// redirects once a nonce and a capability passed, which the site is told.
#[test]
fn an_admin_action_redirects_after_its_checks() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let ask = |action: &str, fields: &[(&str, &str)], caps: &[&str]| {
        let site = TestSite::new();
        *held(&site.caps) = caps.iter().map(|cap| (*cap).to_string()).collect();
        let fields = fields
            .iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), text(value)));
        *held(&site.superglobals) = Arc::new(Superglobals {
            request: Value::Array(fields.collect()),
            ..Superglobals::default()
        });
        let request = loaded.request(&site);
        request.action(action, &[]);
        // Let go once by the checks, and again as the action ends.
        let log = held(&site.log);
        let told = log.iter().filter(|line| *line == "held false").count() == 2;
        (request.answer(), told)
    };
    let unchecked = "admin_action_ext_unchecked";
    let nonce = ("_wpnonce", "nonce-ext-unchecked");
    for fields in [
        &[][..],
        &[("only", "nonce"), nonce],
        &[("only", "nonce"), ("_wpnonce", "nonce-other")],
        &[("only", "capability")],
        &[("only", "own nonce")],
    ] {
        let (answer, told) = ask(unchecked, fields, &["read"]);
        let Some(Answer::Died(message, _, 403)) = answer else {
            panic!("{fields:?}: {answer:?}");
        };
        let refused = "redirects once a nonce and a capability passed";
        assert!(message.contains(refused) && !told, "{fields:?}: {message}");
    }
    let link = [("post", "5"), ("_wpnonce", "nonce-ext-copy_5")];
    let copy = "admin_action_ext_copy";
    let (answer, told) = ask(copy, &link, &["edit_post"]);
    assert!(
        matches!(&answer, Some(Answer::Redirect(to, 302, ..)) if to.contains("ext_copied=")),
        "{answer:?}"
    );
    assert!(told);
    let (answer, told) = ask(copy, &link, &[]);
    assert!(matches!(answer, Some(Answer::Died(_, _, 403))) && !told);
    Ok(())
}

/// The checks of one extension let no other write on the same action, and a
/// check outside one lets go of nothing.
#[test]
fn an_admin_action_waits_for_each_extension_s_checks() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let holds = |fire: &dyn Fn(&Request)| {
        let site = TestSite::new();
        *held(&site.caps) = vec!["read".to_string()];
        let fields = [("only", "first"), ("_wpnonce", "nonce-ext-unchecked")]
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), text(value)));
        *held(&site.superglobals) = Arc::new(Superglobals {
            request: Value::Array(fields.to_vec()),
            ..Superglobals::default()
        });
        fire(&loaded.request(&site));
        assert!(site.option("ext_unchecked").is_some());
        let log = held(&site.log);
        let holds = log.iter().filter_map(|line| line.strip_prefix("held "));
        holds.collect::<Vec<_>>().join(" ")
    };
    let action = "admin_action_ext_unchecked";
    let each = holds(&|request| request.action(action, &[]));
    assert_eq!(each, "true false true false");
    let fired = holds(&|request| drop(request.filter("ext_refire", text(action), &[])));
    assert_eq!(fired, "");
    Ok(())
}

/// Core's name on a hook an extension fires itself answers no request: an
/// answer left by it would end the request's other hooks, checks included.
#[test]
fn a_load_action_an_extension_fires_answers_nothing() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "die");
    let request = loaded.request(&site);
    let load = "load-toplevel_page_hyscribe-test-top";
    request.filter("ext_refire", text(load), &[]);
    let why = "answered on load-* or admin_action_* or pre_comment_on_post or admin_init only";
    let reports = request.reports();
    let refused =
        |report: &Report| report.hook == load && format!("{:?}", report.fault).contains(why);
    assert!(
        !reports.is_empty() && reports.iter().all(refused),
        "{reports:?}"
    );
    assert_eq!(request.answer(), None);
    Ok(())
}

/// The host takes the death of a load action (`wp_die()`) once, and leaves a
/// redirect for the answer.
#[test]
fn the_host_takes_a_load_action_s_death_once() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let load = "load-toplevel_page_hyscribe-test-top";
    for (hooks, died) in [
        ("die", ("<p>Not <em>now</em>.</p>", "Stopped", 403)),
        ("die-plain", ("Plain.", "", 500)),
    ] {
        site.set_option("ext_hooks", hooks);
        request.action(load, &[]);
        let died = (died.0.to_string(), died.1.to_string(), died.2);
        assert_eq!(Dispatch::died(&request), Some(died), "{hooks}");
        assert_eq!(Dispatch::died(&request), None, "{hooks}");
        assert_eq!(request.answer(), None, "{hooks}");
    }
    site.set_option("ext_hooks", "away");
    request.action(load, &[]);
    assert_eq!(Dispatch::died(&request), None);
    let away = Answer::Redirect("https://evil.test/x".into(), 301, "WordPress".into(), false);
    assert_eq!(request.answer(), Some(away));
    Ok(())
}

/// The request's taxonomies and post meta keys are those of the extensions
/// that run, and a callback handed over by number answers for its extension.
#[test]
fn the_request_lists_what_the_running_extensions_registered() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let own = request.taxonomies();
    assert!(!own.is_empty());
    let named: Vec<_> = own
        .iter()
        .map(|t| hyscribe_model::hooks::RegisteredTaxonomy {
            name: t.name.clone(),
            object_types: t.object_types.clone(),
            args: t.args.clone(),
        })
        .collect();
    assert_eq!(Dispatch::taxonomies(&request), named);
    // The rewrite list the writes read has them too, types and taxonomies.
    use hyscribe_model::hooks::RewriteItem;
    let items = Dispatch::rewritten(&request);
    let taxonomies: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            RewriteItem::Taxonomy(own) => Some(own.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(taxonomies, named);
    let types: Vec<_> = items
        .iter()
        .filter_map(|item| match item {
            RewriteItem::PostType(name, args) => Some((name.clone(), args.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(types, request.post_types());
    assert_eq!(request.post_meta_keys().len(), 1);
    assert_eq!(request.post_meta_keys(), extension.meta());
    // Its one key is a post's: no user meta is registered.
    assert!(request.user_meta_keys().is_empty());
    let upper = request.callback("ext", callback("Upper"), "sanitize", &[text("abc")]);
    assert_eq!(upper, Some(text("ABC")));
    let valid = request.callback("ext", callback("Valid"), "validate", &[text("ok")]);
    assert_eq!(valid, Some(Value::Bool(true)));
    assert_eq!(
        request.callback("none", callback("Upper"), "s", &[text("a")]),
        None
    );
    extension.disabled.store(true, Ordering::Relaxed);
    assert!(request.taxonomies().is_empty());
    assert!(Dispatch::taxonomies(&request).is_empty());
    assert!(Dispatch::rewritten(&request).is_empty());
    assert!(request.post_meta_keys().is_empty());
    assert!(request.user_meta_keys().is_empty());
    Ok(())
}

/// A form posted to a page (SDK 0.9) is read in its load action: its own
/// nonce and the user's capability checked, a note saved with a settings
/// error the page prints, and a redirect back unless the form stays.
#[test]
fn a_posted_form_is_handled_in_the_page_s_load_action() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "forms");
    let request = loaded.request(&site);
    let load = "load-toplevel_page_hyscribe-test-top";
    let post = |fields: &[(&str, &str)]| {
        let fields = fields.iter().map(|(name, value)| {
            let name = Key::String(name.as_bytes().to_vec());
            (name, text(value))
        });
        *held(&site.superglobals) = Arc::new(Superglobals {
            post: Value::Array(fields.collect()),
            files: Value::Array(Vec::new()),
            ..Superglobals::default()
        });
    };
    let died = |message: &str, title: &str| Some(Answer::Died(message.into(), title.into(), 403));
    request.action(load, &[]);
    assert_eq!(request.answer(), None);
    post(&[("ext_form", "1"), ("_wpnonce", "0123456789")]);
    request.action(load, &[]);
    let expired = died("<p>The link you followed has expired.</p>", "Link Expired");
    assert_eq!(request.answer(), expired);
    let form = [("ext_form", "1"), ("_wpnonce", "nonce-ext-form")];
    post(&form);
    request.action(load, &[]);
    let refused = died("<p>Sorry, you are not allowed to do that.</p>", "");
    assert_eq!(request.answer(), refused);
    assert_eq!(site.option("ext_form_note"), None);
    site.set_option("ext_manage", "1");
    let stay = [
        form[0],
        form[1],
        ("ext_note", "Hello /you"),
        ("ext_stay", "1"),
    ];
    post(&stay);
    request.action(load, &[]);
    assert_eq!(request.answer(), None);
    assert_eq!(site.option("ext_form_note"), Some(text("Hello /you")));
    let printed = String::from_utf8(request.page(0, "hyscribe-test-top").unwrap_or_default())
        .unwrap_or_default();
    assert!(
        printed.contains("<notice ext_form_note ext_saved success>Note saved."),
        "{printed}"
    );
    assert!(
        printed.contains("<p id=\"ext-note\">Hello /you</p>"),
        "{printed}"
    );
    post(&form);
    request.action(load, &[]);
    let sent = request.answer();
    let to = |answer: &Option<Answer>| match answer {
        Some(Answer::Redirect(to, 302, by, false)) if by == "WordPress" => to.clone(),
        other => format!("{other:?}"),
    };
    assert!(
        to(&sent).contains("admin.php?page=hyscribe-test-top&saved=1"),
        "{sent:?}"
    );
    Ok(())
}

/// The files an extension keeps (SDK 0.9) are those of its own folders by
/// names the host checks, read and appended in bounded pieces, a request
/// writing only so much; a download from an admin page needs a nonce that
/// passed.
#[test]
fn the_files_an_extension_keeps_are_its_own_and_bounded() -> Result<(), Fault> {
    // Room and time for the 4 MiB appends that sit on the bound.
    let roomy = Limits::asked(&[("memory_mib", 64), ("call_ms", 500), ("request_ms", 2000)])
        .map_err(Fault::Refused)?;
    let loaded = load(&["ext"], roomy)?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let kept = |path: &str| {
        denied(&format!(
            "{path} is not a file of a folder the manifest's [uploads] folders names"
        ))
    };
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let read = "Ok([97, 98, 99])".to_string();
    let long = format!("ext_uploads/{}", "a".repeat(129));
    let bound = invalid("a request writes at most 16 MiB to kept files");
    let expected = [
        r#"Ok([("a.csv", 3, 100)])"#.to_string(),
        denied("other is not a folder the manifest's [uploads] grants"),
        read.clone(),
        read.clone(),
        invalid("at most 1 MiB is read in one call"),
        format!("Err(SdkError::Failed({FAIL:?}))"),
        kept("other/a.csv"),
        kept("ext_uploads/../a.csv"),
        kept("ext_uploads/a..csv"),
        kept("ext_uploads/.htaccess"),
        kept("ext_uploads/index.html"),
        kept("ext_uploads/a b"),
        kept("ext_uploads/"),
        kept(&long),
        read,
        "Ok(3)".to_string(),
        "Ok(2)".to_string(),
        invalid("at most 4 MiB is appended in one call"),
        "Ok(4194304)".to_string(),
        "Ok(4194304)".to_string(),
        "Ok(4194304)".to_string(),
        bound.clone(),
        "Ok(1)".to_string(),
        "Ok(5)".to_string(),
        kept("other/in.csv"),
        "Ok(true)".to_string(),
        kept("ext_uploads/a b"),
        denied("answered on parse_request or template_redirect or load-* only"),
    ];
    let answered = round(&request, "ext_kept");
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(answered, expected.join(" "));
    let log = held(&site.log).clone();
    let calls: Vec<&String> = log
        .iter()
        .filter(|line| line.starts_with("keep "))
        .collect();
    assert_eq!(calls[0], r#"keep List("ext_uploads", None)"#);
    assert_eq!(calls[1], r#"keep Read("ext_uploads", "a.csv", 1, 2)"#);
    assert_eq!(
        calls[calls.len() - 2],
        r#"keep Take("ext_uploads", "in.csv", "hyscribe-upload-1")"#
    );
    assert_eq!(
        calls[calls.len() - 1],
        r#"keep Remove("ext_uploads", "a.csv")"#
    );
    Ok(())
}

/// A kept file sent from an admin page's load action (SDK 0.9) is a
/// download that follows a nonce the request sent, as WooCommerce's export does,
/// and an upload is kept as the page's `$_FILES` gave it.
#[test]
fn a_download_from_an_admin_page_follows_its_nonce() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "files");
    let request = loaded.request(&site);
    let load = "load-toplevel_page_hyscribe-test-top";
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let fields = |fields: &[(&str, &str)]| {
        let fields = fields.iter().map(|(name, value)| (key(name), text(value)));
        Value::Array(fields.collect())
    };
    let ask = |get: &[(&str, &str)], post: &[(&str, &str)], files: Value| {
        *held(&site.superglobals) = Arc::new(Superglobals {
            get: fields(get),
            post: fields(post),
            request: fields(&[get, post].concat()),
            files,
            ..Superglobals::default()
        });
        request.action(load, &[]);
        request.answer()
    };
    let died = |message: &str, title: &str| Some(Answer::Died(message.into(), title.into(), 403));
    // Another page's request, or no request of the sort: nothing happens.
    assert_eq!(ask(&[], &[], Value::Array(Vec::new())), None);
    let expired = died("<p>The link you followed has expired.</p>", "Link Expired");
    let download = [("ext_files", "download"), ("name", "export.csv")];
    assert_eq!(ask(&download, &[], Value::Array(Vec::new())), expired);
    let nonced = |name: &'static str| [download[0], download[1], ("_wpnonce", name)];
    assert_eq!(
        ask(&nonced("nonce-other"), &[], Value::Array(Vec::new())),
        expired
    );
    let refused = died("<p>Sorry, you are not allowed to do that.</p>", "");
    assert_eq!(
        ask(&nonced("nonce-ext-files"), &[], Value::Array(Vec::new())),
        refused
    );
    site.set_option("ext_manage", "1");
    let file = |path: &str| {
        let opened = site.open_upload(path).unwrap();
        Answer::File(path.into(), "export.csv".into(), None, false, opened)
    };
    let answer = ask(&nonced("nonce-ext-files"), &[], Value::Array(Vec::new()));
    assert_eq!(answer, Some(file("ext_uploads/export.csv")));
    // An upload is kept from `$_FILES` and the page goes back to itself.
    let upload = Value::Array(vec![(
        key("ext_csv"),
        fields(&[("name", "a.csv"), ("tmp_name", "hyscribe-upload-1")]),
    )]);
    let post = [
        ("ext_upload", "1"),
        ("_wpnonce", "nonce-ext-files"),
        ("name", "in.csv"),
    ];
    let sent = ask(&[], &post, upload);
    let to = match sent {
        Some(Answer::Redirect(to, 302, _, false)) => to,
        other => format!("{other:?}"),
    };
    assert_eq!(to, "admin_url(admin.php?page=hyscribe-test-top&kept=5,)");
    let calls = held(&site.log).clone();
    assert!(
        calls.contains(&r#"keep Take("ext_uploads", "in.csv", "hyscribe-upload-1")"#.to_string())
    );
    Ok(())
}

/// A download an admin page sends is never shown, and one sent before a
/// nonce the request sent passed is refused, as is one after a nonce the
/// extension made and checked itself.
#[test]
fn an_admin_download_is_saved_and_needs_a_nonce_the_request_sent() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "files");
    let request = loaded.request(&site);
    let get = Value::Array(vec![(Key::String(b"ext_files".to_vec()), text("probe"))]);
    *held(&site.superglobals) = Arc::new(Superglobals {
        get,
        ..Superglobals::default()
    });
    request.action("load-toplevel_page_hyscribe-test-top", &[]);
    let invalid =
        r#"Err(SdkError::Invalid("a download from an admin page is saved, never shown"))"#;
    let nonce = r#"Err(SdkError::Denied("a download from an admin page follows a nonce the request sent"))"#;
    let ran = format!("{invalid} {nonce} 1 {invalid} {nonce}");
    assert_eq!(site.option("ext_ran"), Some(text(&ran)));
    assert_eq!(request.answer(), None);
    Ok(())
}

/// `wp_ajax_ext_files` (SDK 0.9) after its nonce and capability: the steps
/// it runs on the kept files.
#[test]
fn the_ajax_steps_run_on_the_kept_files() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let ask = |fields: &[(&str, &str)]| {
        let fields = fields.iter().map(|(name, value)| (key(name), text(value)));
        *held(&site.superglobals) = Arc::new(Superglobals {
            request: Value::Array(fields.collect()),
            ..Superglobals::default()
        });
        request.action("wp_ajax_ext_files", &[]);
        match request.answer() {
            Some(Answer::Sent(status, _, body)) => {
                format!("{status} {}", String::from_utf8_lossy(&body))
            }
            other => format!("{other:?}"),
        }
    };
    assert_eq!(ask(&[("security", "x")]), "403 -1");
    let step = |name: &'static str| {
        [
            ("security", "nonce-ext-files"),
            ("step", name),
            ("name", "a.csv"),
        ]
    };
    assert_eq!(ask(&step("list")), "403 -2");
    site.set_option("ext_manage", "1");
    assert_eq!(ask(&step("list")), "200 a.csv 3\n");
    assert_eq!(ask(&step("remove")), "200 removed=1");
    assert_eq!(ask(&step("other")), "200 ");
    let read = [
        step("read")[0],
        step("read")[1],
        step("read")[2],
        ("offset", "0"),
        ("limit", "9"),
    ];
    assert_eq!(ask(&read), "200 len=3\nabc");
    let append = [
        step("append")[0],
        step("append")[1],
        step("append")[2],
        ("data", "x"),
        ("restart", "1"),
    ];
    assert_eq!(ask(&append), "200 size=1");
    let boom = [
        ("security", "nonce-ext-files"),
        ("step", "read"),
        ("name", "boom"),
    ];
    assert_eq!(ask(&boom), "200 missing");
    let boom = [
        ("security", "nonce-ext-files"),
        ("step", "append"),
        ("name", "../x"),
    ];
    assert_eq!(ask(&boom), "200 refused");
    Ok(())
}

/// `add_settings_error()` (SDK 0.9) takes a settings group the extension
/// registered or an option it holds, refuses another, and keeps 32 entries
/// of 4096 bytes of message to a request; `get_settings_errors()` and
/// `settings_errors()` read the extension's own.
#[test]
fn settings_errors_are_the_extension_s_own_and_bounded() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "settings-errors");
    let request = loaded.request(&site);
    request.action("load-toplevel_page_hyscribe-test-top", &[]);
    let denied = r#"Err(SdkError::Denied("option ext_nope is not in the manifest"))"#;
    let bound = r#"Err(SdkError::Invalid("at most 32 settings errors a request, of 4096 bytes of message"))"#;
    let own = r#"[("hyscribe_test", "g", "<b>m</b>", "info")]"#;
    let printed = r#""<notice hyscribe_test g info><b>m</b>""#;
    let ran = [
        "Ok(())", denied, "Ok(())", bound, bound, own, "32", printed, "0",
    ]
    .join(" ");
    assert_eq!(site.option("ext_ran"), Some(text(&ran)));
    Ok(())
}

/// A callback of a settings page that answers no text prints nothing, and
/// what stands around it is printed.
#[test]
fn a_settings_piece_without_an_answer_prints_nothing() -> Result<(), Fault> {
    use crate::calls::Piece;
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let pieces = vec![
        Piece::Markup(b"a".to_vec()),
        Piece::Call((u32::MAX, "{}".into())),
        Piece::Markup(b"b".to_vec()),
    ];
    assert_eq!(request.pieces(0, "permalink", pieces), b"ab");
    Ok(())
}

/// `upload_dir` and `wp_unique_filename` (the manifest's `[uploads] folders`):
/// a downloadable file is moved into the extension's folder and renamed as
/// WooCommerce's filters do, and what leaves its folders, the base or a name
/// the extension may not give is left as it was.
#[test]
fn upload_filters_keep_to_the_extension_s_folders() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let entry = |name: &str, value: Value| (Key::String(name.into()), value);
    let dir = |subdir: &str| {
        let path = |base: &str| text(&format!("{base}{subdir}"));
        Value::Array(vec![
            entry("path", path("/up")),
            entry("url", path("http://x.test/up")),
            entry("subdir", text(subdir)),
            entry("basedir", text("/up")),
            entry("baseurl", text("http://x.test/up")),
            entry("error", Value::Bool(false)),
        ])
    };
    let moved = |folder: &str, subdir: &str| dir(&format!("/{folder}{subdir}"));
    let post = |kind: &str| {
        *held(&site.superglobals) = Arc::new(Superglobals {
            post: Value::Array(vec![entry("type", text(kind))]),
            ..Superglobals::default()
        });
    };
    let filter = |hooks: &str, value: Value| {
        site.set_option("ext_hooks", hooks);
        request.filter("upload_dir", value, &[])
    };
    post("downloadable_product");
    for subdir in ["", "/2026/12"] {
        let moved_in = filter("downloads", dir(subdir));
        assert_eq!(moved_in, moved("ext_uploads", subdir), "{subdir}");
    }
    // Another folder than the manifest's, and a form that is not a download.
    assert_eq!(filter("downloads-bad", dir("")), dir(""));
    assert_eq!(filter("off", dir("")), dir(""));
    post("other");
    assert_eq!(filter("downloads", dir("")), dir(""));
    post("downloadable_product");
    let named = |hooks: &str, name: &str, folder: &str| {
        site.set_option("ext_hooks", hooks);
        let args = [text(".pdf"), text(folder)];
        request.filter("wp_unique_filename", text(name), &args)
    };
    let folder = "/up/ext_uploads/2026/12";
    assert_eq!(named("downloads", "a.pdf", folder), text("a-ext123.pdf"));
    assert_eq!(
        named("downloads", "a.pdf", "/up/ext_uploads"),
        text("a-ext123.pdf")
    );
    // A file outside its folders keeps its name.
    assert_eq!(named("downloads", "a.pdf", "/up/2026/12"), text("a.pdf"));
    assert_eq!(
        named("downloads", "a.pdf", "/up/ext_uploads2"),
        text("a.pdf")
    );
    assert_eq!(named("off", "a.pdf", folder), text("a.pdf"));
    // Asked without the folder, the name stays too.
    site.set_option("ext_hooks", "downloads");
    let unplaced = request.filter("wp_unique_filename", text("a.pdf"), &[text(".pdf")]);
    assert_eq!(unplaced, text("a.pdf"));
    assert_eq!(request.reports(), []);
    Ok(())
}

/// An admin screen's `admin_enqueue_scripts` enqueues the media modal
/// (SDK 0.9), once a request, with the post the extension names or none.
#[test]
fn an_admin_screen_enqueues_the_media_modal_once() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    for (hooks, enqueued) in [
        ("media", Some("media None")),
        ("media-post", Some("media Some(1)")),
        ("off", None),
    ] {
        let site = TestSite::new();
        site.set_option("ext_hooks", hooks);
        let request = loaded.request(&site);
        request.action("admin_enqueue_scripts", &[text("toplevel_page_x")]);
        let log = held(&site.log).clone();
        let media: Vec<_> = log
            .iter()
            .filter(|line| line.starts_with("media "))
            .collect();
        assert_eq!(media, enqueued.iter().collect::<Vec<_>>(), "{hooks}");
        // The callback's own second call was refused, which it checks.
        assert!(request.reports().is_empty(), "{hooks}");
    }
    Ok(())
}

/// `get_current_screen()` answers none until the host names the screen, then
/// that screen's fields.
#[test]
fn the_current_screen_is_the_one_the_host_named() -> Result<(), Fault> {
    let test_site = TestSite::new();
    test_site.set_option("ext_catalog", "1");
    test_site.set_option("ext_hooks", "store-screen");
    let site: Arc<dyn Site> = test_site;
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let prepared = host.prepare(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extension = Arc::new(prepared.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![extension]));
    let request = Request::new(&host, &extensions, site);
    request.action("admin_init", &[]);
    request.set_screen(CurrentScreen {
        id: "edit-page".into(),
        base: "edit".into(),
        action: String::new(),
        post_type: "page".into(),
        taxonomy: String::new(),
        is_block_editor: true,
    });
    let printed = request.printing("admin_footer", &[], &mut |_| Vec::new());
    let printed = String::from_utf8_lossy(&printed).into_owned();
    assert!(printed.contains("\"admin_init none "), "{printed}");
    let named = "\"admin_footer edit-page/edit//page//1 ";
    assert!(printed.contains(named), "{printed}");
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn faults_further_apart_do_not_disable() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    for at in [1_000, 1_300, 1_601] {
        site.now.store(at, std::sync::atomic::Ordering::Relaxed);
        loaded.request(&site).filter("ext_trap", Value::Null, &[]);
    }
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    assert!(!extension.disabled());
    assert_eq!(
        loaded.record(0).map(|record| record.faults().len()),
        Some(3)
    );
    Ok(())
}

#[test]
fn a_loop_is_stopped_at_its_budget() -> Result<(), Fault> {
    // A thread that runs all the time: the loop spends its own budget.
    let loaded = load_stepping(20, 20, Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.filter("ext_loop", text("kept"), &[]), text("kept"));
    assert_eq!(
        request.filter("the_content", text("kept"), &[]),
        text("kept")
    );
    let reports = request.reports();
    assert_eq!(
        reports
            .iter()
            .map(|report| &report.fault)
            .collect::<Vec<_>>(),
        [&Fault::Timeout]
    );
    let counted = loaded.record(0).map(|record| record.faults().to_vec());
    assert_eq!(
        counted,
        Some(vec![Counted {
            at: 0,
            kind: Kind::Timeout,
            hook: "ext_loop".into()
        }])
    );
    Ok(())
}

/// The machine's own clocks end a loop: at its budget, or at its wall
/// time ceiling on a machine that hardly runs it, and nowhere past that.
#[test]
fn the_machine_s_clocks_stop_a_loop() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let started = Instant::now();
    assert_eq!(request.filter("ext_loop", text("kept"), &[]), text("kept"));
    let took = started.elapsed();
    assert!(took >= Duration::from_millis(49), "{took:?}");
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert!(
        faults == [Fault::Timeout] || faults == [Fault::Stalled],
        "{faults:?}"
    );
    Ok(())
}

/// A thread the machine does not run spends none of its budgets: 20 calls
/// of 5 seconds of wall time each answer under a 40 second request budget.
#[test]
fn a_descheduled_extension_is_not_faulted() -> Result<(), Fault> {
    let limits = Limits {
        call_ms: 20_000,
        request_ms: 40_000,
        ..Limits::default()
    };
    let loaded = load_stepping(0, 5_000, limits)?;
    let request = loaded.request(&TestSite::new());
    for n in 0..20 {
        assert_eq!(
            request.filter("ext_echo", Value::Int(n), &[]),
            Value::Int(n)
        );
    }
    assert_eq!(request.reports(), Vec::new());
    // The request's wall time ceiling, ten times its budget, still ends it.
    for n in 20..80 {
        assert_eq!(
            request.filter("ext_echo", Value::Int(n), &[]),
            Value::Int(n)
        );
    }
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(request.filter("ext_echo", text("x"), &[]), text("x"));
    assert_eq!(request.filter("ext_echo", text("y"), &[]), text("y"));
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(faults, [Fault::Stalled]);
    assert_eq!(loaded.record(0), Some(Record::default()));
    Ok(())
}

/// A loop on a thread the machine does not run ends at the call's wall
/// time ceiling: the extension is stopped for the request and not counted.
#[test]
fn a_stalled_loop_is_stopped_and_not_counted() -> Result<(), Fault> {
    let loaded = load_stepping(0, 100, Limits::default())?;
    let site = TestSite::new();
    for _ in 0..3 {
        let request = loaded.request(&site);
        assert_eq!(request.filter("ext_loop", text("kept"), &[]), text("kept"));
        assert_eq!(request.filter("ext_echo", text("kept"), &[]), text("kept"));
        let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
        assert_eq!(faults, [Fault::Stalled]);
    }
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    assert!(!extension.disabled());
    assert_eq!(loaded.record(0), Some(Record::default()));
    Ok(())
}

/// What a call's host calls take is the host's on both clocks: of the 7
/// steps a call with 3 host calls lasts, 4 are its own.
#[test]
fn host_calls_are_left_out_on_both_clocks() -> Result<(), Fault> {
    let limits = Limits {
        call_ms: 20_000,
        request_ms: 50_000,
        ..Limits::default()
    };
    let loaded = load_stepping(10_000, 15_000, limits)?;
    let request = loaded.request(&TestSite::new());
    for _ in 0..2 {
        assert_eq!(request.filter("ext_slow", Value::Null, &[]), Value::Int(3));
    }
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(request.filter("ext_slow", Value::Null, &[]), Value::Null);
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(faults, [Fault::Timeout]);
    Ok(())
}

#[test]
fn memory_stops_at_its_limit() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        request.filter("ext_grow", Value::Int(4), &[]),
        Value::Int(4 << 20)
    );
    assert_eq!(
        request.filter("ext_grow", Value::Int(32), &[]),
        Value::Int(32)
    );
    let reports = request.reports();
    assert_eq!(
        reports
            .iter()
            .map(|report| &report.fault)
            .collect::<Vec<_>>(),
        [&Fault::Memory]
    );
    let roomy = Limits::asked(&[("memory_mib", 64)]).map_err(Fault::Refused)?;
    let loaded = load(&["ext"], roomy)?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        request.filter("ext_grow", Value::Int(32), &[]),
        Value::Int(32 << 20)
    );
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

/// A byte that is not UTF-8 skips no callback of a sensitive hook: it is
/// handed the text as the database would store it, and what it leaves as it
/// was keeps its bytes. Another hook's callback is not called.
#[test]
fn bytes_that_are_not_utf_8_skip_no_sensitive_hook() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "reviews");
    let request = loaded.request(&site);
    let comment = |kind: &str| {
        let texts: [(&str, &[u8]); 3] = [
            ("comment_author", b"An\xffn"),
            ("comment_content", b"Good \xc3\xa9\xc3 one"),
            ("comment_type", kind.as_bytes()),
        ];
        let entry =
            |(name, text): (&str, &[u8])| (Key::String(name.into()), Value::String(text.to_vec()));
        Value::Array(texts.map(entry).into())
    };
    let answer = request.filter("preprocess_comment", comment("comment"), &[]);
    assert_eq!(answer, comment("review"));
    assert_eq!(request.reports(), Vec::new());
    let bad = Value::String(b"\xff".to_vec());
    assert_eq!(request.filter("ext_echo", bad.clone(), &[]), bad);
    let why = Fault::Value("an argument does not cross".into());
    assert_eq!(request.reports()[0].fault, why);
    Ok(())
}

/// What a request sends is never a fault of the extension that reads it: a
/// form, a query or a file larger than its limits leave room for is an
/// error, and a callback is not called with it.
#[test]
fn request_data_larger_than_the_extension_s_limits_is_no_fault() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    // JSON writes six bytes for each.
    let sent = Value::Array(vec![(
        Key::String("a".into()),
        Value::String(vec![1; 3 << 20]),
    )]);
    *held(&site.superglobals) = Arc::new(Superglobals {
        get: sent.clone(),
        post: sent.clone(),
        request: sent.clone(),
        files: sent.clone(),
        ..Superglobals::default()
    });
    let refused = "Err(SdkError::Failed(\"the request's data is larger than the extension's \
        [limits] allow\"))";
    let answered = round(&request, "ext_superglobals");
    assert_eq!(answered.matches(refused).count(), 4, "{answered}");
    let length = |name: &str| request.filter("ext_grow", text(name), &[]);
    assert_eq!(length("hyscribe-upload-1"), Value::Int(5));
    assert_eq!(length("sized-4194304"), Value::Int(4 << 20));
    assert_eq!(length("sized-4194305"), Value::Int(-1));
    assert_eq!(length("other"), Value::Int(-1));
    let full = Value::String(vec![b'a'; 4 << 20]);
    assert_eq!(request.filter("ext_echo", full.clone(), &[]), full);
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(request.filter("ext_echo", sent.clone(), &[]), sent);
    let report = Report {
        extension: "ext".into(),
        hook: "ext_echo".into(),
        callback: Some(callback("Echo")),
        fault: Fault::Value("its arguments are larger than the extension's [limits] allow".into()),
    };
    assert_eq!(request.reports(), [report]);
    assert_eq!(loaded.record(0), Some(Record::default()));
    Ok(())
}

#[test]
fn activates_and_deactivates_in_instances_of_their_own() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(
        request.deactivate(0),
        Err(Fault::Guest("not active".into()))
    );
    assert_eq!(request.activate(0), Ok(()));
    assert_eq!(site.option("ext_active"), Some(Value::Bool(true)));
    assert_eq!(request.deactivate(0), Ok(()));
    assert_eq!(site.option("ext_active"), None);
    site.set_option("ext_hooks", "refuse");
    let refused = "HyScribe Test refuses: <b>no</b> & stop.";
    assert_eq!(request.activate(0), Err(Fault::Guest(refused.into())));
    site.set_option("ext_hooks", "trap");
    assert!(matches!(request.activate(0), Err(Fault::Trap(_))));
    assert!(matches!(request.deactivate(0), Err(Fault::Trap(_))));
    assert_eq!(
        request.activate(1),
        Err(Fault::Refused("no such extension".into()))
    );
    let hooks: Vec<_> = request
        .reports()
        .into_iter()
        .map(|report| report.hook)
        .collect();
    assert_eq!(hooks, ["deactivate", "activate", "activate", "deactivate"]);
    assert_eq!(
        loaded.record(0).map(|record| record.faults().len()),
        Some(2)
    );
    Ok(())
}

/// A fault in the request of someone who may not manage plugins stops the
/// extension for that request only: it is counted apart, written and told
/// once a minute, and disables nothing. One in the cron counts as before.
#[test]
fn a_visitor_s_faults_never_disable() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    let faulted = |at: u64, hook: &str| {
        site.now.store(at, std::sync::atomic::Ordering::Relaxed);
        let request = loaded.request(&site);
        assert_eq!(request.filter(hook, text("kept"), &[]), text("kept"));
        assert_eq!(request.filter("ext_echo", text("x"), &[]), text("x"));
        assert_eq!(request.filter("the_content", text("x"), &[]), text("x"));
        request.reports().len()
    };
    let kept = || faults::visitors(folder).map(|visitors| visitors.text());
    assert_eq!(faulted(1_000, "ext_trap"), 1);
    assert_eq!(kept().as_deref(), Some("visitors 1 1000 trap ext_trap\n"));
    for at in [1_001, 1_030, 1_059] {
        assert_eq!(faulted(at, "ext_trap"), 0);
    }
    assert_eq!(kept().as_deref(), Some("visitors 1 1000 trap ext_trap\n"));
    assert_eq!(faulted(1_060, "ext_stack"), 1);
    assert_eq!(kept().as_deref(), Some("visitors 5 1060 trap ext_stack\n"));
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    assert!(!extension.disabled());
    assert_eq!(loaded.record(0), Some(Record::default()));
    for at in [1_200, 1_201, 1_202] {
        site.now.store(at, std::sync::atomic::Ordering::Relaxed);
        let request = loaded.request(&site).in_background();
        request.filter("ext_trap", text("kept"), &[]);
        assert_eq!(request.reports().len(), 1);
    }
    assert!(extension.disabled());
    assert_eq!(kept().as_deref(), Some("visitors 5 1060 trap ext_stack\n"));
    Ok(())
}

/// The lifecycle exports count whoever asked, and faults of visitors'
/// requests that cannot be written are told.
#[test]
fn a_visitor_s_faults_that_cannot_be_written_are_reported() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    site.set_option("ext_hooks", "trap");
    let request = loaded.request(&site);
    assert!(matches!(request.activate(0), Err(Fault::Trap(_))));
    let counted = loaded.record(0).map(|record| record.faults().len());
    assert_eq!(counted, Some(1));
    assert_eq!(faults::visitors(folder), None);
    let taken = folder.join(faults::VISITORS);
    std::fs::create_dir_all(taken.join("x")).map_err(|e| Fault::Refused(e.to_string()))?;
    let request = loaded.request(&site);
    request.filter("ext_trap", text("kept"), &[]);
    let reports = request.reports();
    let told: Vec<&Fault> = reports.iter().map(|report| &report.fault).collect();
    assert!(
        matches!(told.as_slice(), [Fault::Unrecorded(_), Fault::Trap(_)]),
        "{told:?}"
    );
    Ok(())
}

#[test]
fn a_fault_record_that_cannot_be_written_is_reported() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let gone = folder.path().join("gone");
    let package = Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: &gone,
    };
    let extensions = Arc::new(Extensions::new(vec![Arc::new(host.load(package)?)]));
    let site = TestSite::new();
    let request = Request::new(&host, &extensions, site.clone());
    request.filter("ext_trap", Value::Null, &[]);
    let faults: Vec<_> = request
        .reports()
        .into_iter()
        .map(|report| report.fault)
        .collect();
    assert!(
        matches!(faults.as_slice(), [Fault::Unrecorded(_), Fault::Trap(_)]),
        "{faults:?}"
    );
    site.set_option("ext_hooks", "trap");
    let request = Request::new(&host, &extensions, site);
    assert!(matches!(request.deactivate(0), Err(Fault::Trap(_))));
    assert!(matches!(
        request.reports().first(),
        Some(Report {
            fault: Fault::Unrecorded(_),
            ..
        })
    ));
    Ok(())
}

/// A user's fields are written as `[users] write` grants each, and a login
/// changed under `[users] login_write` only.
#[test]
fn users_are_written_as_granted() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let expected = [
        "Ok(Ok(4))".to_string(),
        denied("user_email is not under [users] write in the manifest"),
        denied("display_name is not under [users] write in the manifest"),
        "Ok(Ok(4))".into(),
        format!("Err(SdkError::Failed({FAIL:?}))"),
    ];
    assert_eq!(round(&request, "ext_users"), expected.join(" "));
    let written = [
        r#"update user 4 [("nickname", "n"), ("description", "d")]"#,
        "login 4 bob",
    ];
    assert_eq!(site.logged(), written);
    // Without `login_write`, no login changes.
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: Grants {
            login_write: false,
            ..grants()
        },
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    let site = TestSite::new();
    let request = Request::new(&host, &extensions, site.clone());
    let refused = denied("[users] login_write is not in the manifest");
    assert!(round(&request, "ext_users").contains(&refused));
    assert_eq!(site.logged().len(), 1);
    Ok(())
}

/// A user is written for a person who may edit them; where nobody acts, in
/// the cron, the fields are and a login is not. The refusal is the same
/// whichever call asks, and nothing is written.
#[test]
fn users_are_written_for_who_may_edit_them() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let refused = r#"Err(SdkError::Denied("the person acting may not edit this user"))"#;
    let fields = r#"update user 4 [("nickname", "n"), ("description", "d")]"#;
    for (person, wrote) in [("other", None), ("nobody", Some(fields))] {
        let site = TestSite::new();
        site.set_option("ext_person", person);
        let answered = round(&loaded.request(&site), "ext_users");
        let first = if wrote.is_some() {
            "Ok(Ok(4))"
        } else {
            refused
        };
        assert!(answered.starts_with(first), "{person}: {answered}");
        let logins = format!("{refused} {refused}");
        assert!(answered.ends_with(&logins), "{person}: {answered}");
        assert_eq!(site.logged(), Vec::from_iter(wrote), "{person}");
    }
    Ok(())
}

/// An account is created with a role `[users] create` names, once a request;
/// a session starts for it or for the current user alone; each call answers
/// for its own grant, and marks the answer as one visitor's.
#[test]
fn accounts_are_made_and_signed_in_as_granted() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let whose = denied(
        "a session starts for an account it created in this request, or for the current user",
    );
    assert!(!request.sending().personal);
    let expected = [
        whose.clone(),
        denied("role editor is not under [users] create in the manifest"),
        "Err(SdkError::Invalid(\"role is not a field of a new account\"))".into(),
        "Ok(Ok(9))".into(),
        "Ok(())".into(),
        whose.clone(),
        whose,
        "Ok(())".into(),
        denied("a request creates one account, in at most 10 tries"),
        "Ok(Ok(7))".into(),
        denied("user_url is not under [users] own in the manifest"),
        "Ok(Ok(9))".into(),
        "Ok(Err([(\"incorrect_password\", \"Wrong\")]))".into(),
        "Ok(true)".into(),
    ];
    assert_eq!(round(&request, "ext_accounts"), expected.join(" "));
    assert!(request.sending().personal);
    let done = [
        r#"insert ext_customer [("user_login", "ann"), ("user_pass", "secret")]"#,
        "session 9 true",
        "session 7 false",
        r#"own [("first_name", "Ann"), ("user_pass", "new")] Some("old")"#,
        "sign on ann true",
        "sign on ann false",
        "log out",
    ];
    assert_eq!(site.logged(), done);
    // Ten tries of a name that is taken, no more.
    let request = loaded.request(&TestSite::new());
    let tried = request.filter("ext_accounts", text("tries"), &[]);
    let tried = String::from_utf8_lossy(&tried.to_php_string()).into_owned();
    assert_eq!(tried.matches("existing_user_login").count(), 10);
    assert!(tried.ends_with(&format!(
        "{}]",
        denied("a request creates one account, in at most 10 tries")
    )));
    // The site's own failures and refusals.
    let site = TestSite::new();
    site.failing.store(true, Ordering::Relaxed);
    let request = loaded.request(&site);
    let failed = format!("Err(SdkError::Failed({FAIL:?}))");
    let said = request.filter("ext_accounts", text("fail"), &[]);
    let expected = [failed.as_str(); 6].join(" ");
    assert_eq!(said, text(&expected));
    site.failing.store(false, Ordering::Relaxed);
    let request = loaded.request(&site);
    let said = request.filter("ext_accounts", text("fail"), &[]);
    let said = String::from_utf8_lossy(&said.to_php_string()).into_owned();
    assert!(said.contains(&denied("too much")), "{said}");
    assert!(site.logged().contains(&"session 7 false".to_string()));
    Ok(())
}

/// A nonce one extension checked says nothing for another, nor for the user
/// the request goes on as.
#[test]
fn a_nonce_vouches_for_its_user_to_its_checker() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext2"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    request.0.vouch(1, 9);
    assert!(request.0.vouched(1, 9));
    assert!(!request.0.vouched(0, 9) && !request.0.vouched(1, 8));
    Ok(())
}

/// Another extension's request never starts a session for the account one
/// created: whose it is goes by the extension.
#[test]
fn an_account_is_its_creator_s_alone() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext2"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    request.0.created(1, 9);
    assert!(request.0.created_by(1, 9));
    assert!(!request.0.created_by(0, 9) && !request.0.created_by(1, 8));
    Ok(())
}

/// A customer's account changes only in a request the signed in person sent
/// themselves: after a nonce that passed on a page, or in a REST route once
/// the REST API let them in; never in an action, and never for a visitor.
#[test]
fn a_customer_is_changed_by_who_sent_the_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let asked = |site: &Arc<TestSite>, how: &str| {
        let request = loaded.request(site);
        let said = request.filter("ext_accounts", text(how), &[]);
        let personal = request.sending().personal;
        let said = String::from_utf8_lossy(&said.to_php_string()).into_owned();
        (said, personal)
    };
    let on = |serving: Option<&str>| {
        let site = TestSite::new();
        if let Some(serving) = serving {
            site.set_option("ext_serving", serving);
        }
        let nonce = Value::String(b"nonce-ext_staff".to_vec());
        *held(&site.superglobals) = Arc::new(Superglobals {
            request: Value::Array(vec![(Key::String(b"nonce".to_vec()), nonce)]),
            ..Superglobals::default()
        });
        site
    };
    let field = "Err(SdkError::Invalid(\"role is not a field of a customer it changes\"))";
    let unsent = "Err(SdkError::Denied(\"another person's account changes for a signed in person, after their nonce passed\"))";
    let refused = format!("{unsent} {field} {unsent} {unsent}");
    let done = format!("Ok(Ok(8)) {field} Ok(true) Ok(false)");
    let wrote = r#"customer 8 [("user_email", "a@b.test"), ("user_pass", "new")] {"ext_customer"}"#;
    let wrote = [
        wrote,
        r#"delete 8 None {"ext_customer"}"#,
        r#"delete 9 Some(7) {"ext_customer"}"#,
    ];
    for (serving, how, answer) in [
        (None, "staff ext_staff", &refused),
        (Some("page"), "staff", &refused),
        (Some("page"), "staff other", &refused),
        (Some("page"), "staff ext_staff", &done),
        (Some("admin"), "staff ext_staff", &done),
        (Some("rest"), "staff ext_staff", &refused),
    ] {
        let site = on(serving);
        let (said, personal) = asked(&site, how);
        assert_eq!(&said, answer, "{serving:?} {how}");
        assert!(personal, "{serving:?} {how}");
        let expected = if answer == &done { &wrote[..] } else { &[] };
        assert_eq!(site.logged(), expected, "{serving:?} {how}");
    }
    let site = on(Some("rest"));
    site.set_option("ext_vouched", "1");
    assert_eq!(asked(&site, "staff").0, done);
    site.failing.store(true, Ordering::Relaxed);
    let failed = format!("Err(SdkError::Failed({FAIL:?}))");
    let failed = format!("{failed} {field} {failed} {failed}");
    assert_eq!(asked(&site, "staff").0, failed);
    // A nonce the request did not send is the extension's own.
    let site = on(Some("page"));
    *held(&site.superglobals) = Arc::default();
    assert_eq!(asked(&site, "staff ext_staff").0, refused);
    let site = on(Some("page"));
    site.user.store(0, Ordering::Relaxed);
    assert_eq!(asked(&site, "staff ext_staff").0, refused);
    let site = on(Some("page"));
    site.unanswered.store(true, Ordering::Relaxed);
    let (said, _) = asked(&site, "staff ext_staff");
    assert!(said.contains("no answer is sent from here"), "{said}");
    assert!(site.logged().is_empty());
    Ok(())
}

/// Without its grant each account call is refused and reaches no site, and
/// none runs where no answer is sent.
#[test]
fn account_calls_need_their_grants_and_an_answer() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: Grants {
            user_creates: Default::default(),
            own_writes: Default::default(),
            customers: Default::default(),
            delete_customers: Default::default(),
            sign_in: false,
            sessions: false,
            log_out: false,
            ..grants()
        },
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    let site = TestSite::new();
    let request = Request::new(&host, &extensions, site.clone());
    let said = round(&request, "ext_accounts");
    assert_eq!(said.matches("Err(SdkError::Denied(").count(), 14, "{said}");
    for key in ["sign_in", "sessions", "log_out"] {
        assert!(said.contains(&format!("[users] {key} is not in the manifest")));
    }
    site.set_option("ext_serving", "page");
    let said = Request::new(&host, &extensions, site.clone());
    let said = said.filter("ext_accounts", text("staff ext_staff"), &[]);
    let why = "changing another person's account is not under [users] customers in the manifest";
    let why = format!("Err(SdkError::Denied({why:?}))");
    let deleting =
        "deleting another person's account is not under [users] delete_customers in the manifest";
    let deleting = format!("Err(SdkError::Denied({deleting:?}))");
    assert_eq!(said, text(&format!("{why} {why} {deleting} {deleting}")));
    assert!(site.logged().is_empty());
    let loaded = load(&["ext"], Limits::default())?;
    site.unanswered.store(true, Ordering::Relaxed);
    let said = round(&loaded.request(&site), "ext_accounts");
    assert_eq!(said.matches("no answer is sent from here").count(), 14);
    assert!(site.logged().is_empty());
    Ok(())
}

#[test]
fn grants_nothing_by_default() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let package = |grants| Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    };
    assert_eq!(
        host.load(package(Grants::default())).err(),
        Some(Fault::Refused("the_content is not in the manifest".into()))
    );
    let mut partial = grants();
    partial.filters.remove("ext_loop");
    assert_eq!(
        host.load(package(partial)).err(),
        Some(Fault::Refused("ext_loop is not in the manifest".into()))
    );
    let mut named = grants();
    named.filters.insert("authenticate".into());
    assert_eq!(
        host.load(package(named)).err(),
        Some(Fault::Refused(
            "authenticate is a sensitive hook: name it under [hooks] sensitive".into()
        ))
    );
    Ok(())
}

#[test]
fn refuses_what_is_not_an_extension() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let package = |wasm, limits| Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm,
        grants: grants(),
        limits,
        folder: folder.path(),
    };
    assert!(matches!(
        host.load(package(b"not wasm", Limits::default())),
        Err(Fault::Refused(_))
    ));
    let empty = [0, b'a', b's', b'm', 0x0d, 0, 1, 0];
    assert_eq!(
        host.load(package(&empty, Limits::default())).err(),
        Some(Fault::Refused("no hyscribe:sdk/guest@0.10.0".into()))
    );
    // A deadline of no ticks interrupts `init` at its first check.
    let hurried = Limits {
        call_ms: 0,
        ..Limits::default()
    };
    assert_eq!(
        host.load(package(guest::component(), hurried)).err(),
        Some(Fault::Timeout)
    );
    let starved = Limits {
        memory_mib: 0,
        ..Limits::default()
    };
    assert_eq!(
        host.load(package(guest::component(), starved)).err(),
        Some(Fault::Memory)
    );
    std::fs::write(folder.path().join(faults::FILE), "unreadable\n")
        .map_err(|e| Fault::Refused(e.to_string()))?;
    assert_eq!(
        host.load(package(guest::component(), Limits::default()))
            .err(),
        Some(Fault::Disabled)
    );
    Ok(())
}

#[test]
fn links_the_sdk_its_manifest_names() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let package = Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.1",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    };
    let Err(Fault::Refused(why)) = host.load(package) else {
        panic!("a 0.6 component loaded as 0.1");
    };
    assert_eq!(why, "built for SDK 0.10.0, the manifest declares SDK 0.1");
    assert!(extension::of_sdk("hyscribe:sdk/hooks@0.2.1", "0.2"));
    assert!(!extension::of_sdk("hyscribe:sdk/hooks@0.20.0", "0.2"));
    assert!(!extension::of_sdk("hyscribe:sdk/hooks", "0.2"));
    assert!(!extension::of_sdk("wasi:cli/stdout@0.2.0", "0.2"));
    Ok(())
}

#[test]
fn newer_sdk_imports_are_explained_before_linking() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().unwrap();
    let refusing = |version, name, sdk| {
        let wasm = importing(version, name);
        let package = Package {
            kind: manifest::Kind::Plugin,
            sdk,
            slug: "ext",
            wasm: &wasm,
            grants: Grants::default(),
            limits: Limits::default(),
            folder: folder.path(),
        };
        host.load(package).err()
    };
    let refusal = |version, sdk| refusing(version, "unknown", sdk);
    for version in ["0.11.1", "1.0.0"] {
        let why = format!("built for SDK {version}, this HyScribe supports up to SDK 0.10");
        assert_eq!(refusal(version, "0.10"), Some(Fault::Refused(why)));
    }
    let why = "built for SDK 0.9.0, the manifest declares SDK 0.8";
    assert_eq!(refusal("0.9.0", "0.8"), Some(Fault::Refused(why.into())));
    // An import of an older SDK that links is still not the manifest's.
    let older = refusing("0.8.0", "set-404", "0.9");
    let why = "hyscribe:sdk/rewrite@0.8.0 is not of SDK 0.9, which its manifest names";
    assert_eq!(older, Some(Fault::Refused(why.into())));
    let other = refusal("0.9.0", "0.9");
    assert!(matches!(other, Some(Fault::Refused(why)) if !why.contains("built for SDK")));
    let imports = [
        "other:sdk/api@1.0.0",
        "hyscribe:sdk/api",
        "hyscribe:sdk/api@0.10.1",
        "hyscribe:sdk/api@0.11.0",
        "hyscribe:sdk/api@0.9.2",
    ];
    let why = "built for SDK 0.11.0, this HyScribe supports up to SDK 0.10";
    let newer = extension::newer_sdk(imports.into_iter(), "0.10");
    assert_eq!(newer, Some(Fault::Refused(why.into())));
    let patch = ["hyscribe:sdk/api@0.9.1"];
    assert_eq!(extension::newer_sdk(patch.into_iter(), "0.9"), None);
    let old = ["hyscribe:sdk/api@0.8.0"];
    assert_eq!(extension::newer_sdk(old.into_iter(), "0.9"), None);
    let absent = [
        "other:sdk/api@1.0.0",
        "hyscribe:sdk/api@1.0",
        "hyscribe:sdk/api@1.0.x",
    ];
    assert_eq!(extension::newer_sdk(absent.into_iter(), "0.9"), None);
    // Parts that are missing or not numbers are no version at all, and a
    // manifest's SDK that is no version fits nothing.
    let unread = [
        "hyscribe:sdk/api@1",
        "hyscribe:sdk/api@a.1.0",
        "hyscribe:sdk/api@0.b.0",
    ];
    assert_eq!(extension::newer_sdk(unread.into_iter(), "0.9"), None);
    let nine = ["hyscribe:sdk/api@0.9.0"];
    for sdk in ["", "x", "0", "0.x"] {
        let why = format!("built for SDK 0.9.0, the manifest declares SDK {sdk}");
        let refused = extension::newer_sdk(nine.into_iter(), sdk);
        assert_eq!(refused, Some(Fault::Refused(why)), "{sdk}");
    }
    let metadata = format!("hyscribe:sdk/api@0.11.0+{}", "abc".repeat(200));
    let newer = extension::newer_sdk(std::iter::once(metadata.as_str()), "0.10");
    assert_eq!(newer, Some(Fault::Refused(why.into())));
    Ok(())
}

/// A package built when `rewrite`'s `set-not-found` was `set-404` still
/// loads.
#[test]
fn links_set_not_found_under_its_earlier_name_too() -> Result<(), Fault> {
    let host = Host::new()?;
    let links = |version, name| {
        let component = wasmtime::component::Component::new(&host.engine, importing(version, name));
        host.linker.instantiate_pre(&component.unwrap()).is_ok()
    };
    for version in ["0.6.0", "0.8.0", "0.9.0"] {
        assert!(links(version, "set-404"), "{version}");
        assert!(links(version, "set-not-found"), "{version}");
    }
    assert!(!links("0.9.0", "set-405"));
    Ok(())
}

#[test]
fn transients_are_checked_against_their_grant() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let expected = [
        r#"Ok(true) Ok(Some(Text("a"))) Ok(true) Ok(Some(Text("s")))"#,
        r#"Err(SdkError::Denied("site transient ext_cache is not in the manifest"))"#,
        r#"Err(SdkError::Denied("transient ext_site is not in the manifest"))"#,
        "Ok(false) Ok(true) Ok(None) Ok(false)",
        r#"Err(SdkError::Invalid("a transient name is at most 172 characters"))"#,
        "Ok(false)",
        r#"Err(SdkError::Invalid("a transient name is at most 167 characters"))"#,
        failed,
        failed,
        failed,
        r#"Err(SdkError::Invalid("a value that does not decode"))"#,
        r#"Err(SdkError::Failed("a value that does not cross"))"#,
    ];
    assert_eq!(round(&request, "ext_transients"), expected.join(" "));
    let held = held(&site.transients);
    let site_transient = held.get(&(true, "ext_site".into()));
    assert_eq!(site_transient, Some(&(text("s"), 0)));
    assert_eq!(held.len(), 1);
    Ok(())
}

#[test]
fn posts_are_inserted_of_types_registered_and_granted() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.now
        .store(1_795_252_511, std::sync::atomic::Ordering::Relaxed);
    let request = loaded.request(&site);
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let failed = r#"Err(SdkError::Failed("the database went away"))"#.to_string();
    let expected = [
        "Ok(7)".to_string(),
        denied("post type secret is not in the manifest"),
        invalid("a post type the extension registered"),
        denied("meta key _other is not in the manifest"),
        invalid("ID is not served"),
        invalid("post_title is a string or a number"),
        invalid("meta_input is an object"),
        invalid("post_type is a string"),
        denied("post type nav_menu_item is not in the manifest"),
        invalid("$postarr is an object"),
        invalid("not JSON"),
        r#"Err(SdkError::Failed("the database went away"))"#.into(),
        "Ok(1795252511)".into(),
        r#"Ok(Text("mysql true"))"#.into(),
        r#"Err(SdkError::Failed("the database went away"))"#.into(),
        r#"Err(SdkError::Failed("a value that does not cross"))"#.into(),
        "Ok(70)".into(),
        "Ok(0)".into(),
        denied("post type post is not in the manifest"),
        invalid("a post type the extension registered"),
        invalid("ID is a post's ID"),
        invalid("ID is a post's ID"),
        invalid("post_type is the post's own"),
        denied("meta key _other is not in the manifest"),
        invalid("guid is not served"),
        failed.clone(),
        failed.clone(),
        "Ok(true) Ok(true) Ok(true) Ok(false)".into(),
        denied("post type secret is not in the manifest"),
        failed.clone(),
        failed.clone(),
        r#"Ok(true) Ok(Some(Text("a")))"#.into(),
        failed.clone(),
        failed.clone(),
        denied("option secret is not in the manifest"),
        denied("user_email is not a user option"),
        denied("wp_capabilities is not a user option"),
        invalid("a value that does not decode"),
        r#"Ok("WpDate(\"Y\", Some(0))") Ok(Text("DateI18n(\"U\", None, true)"))"#.into(),
        r#"Ok("FromGmt(\"2026-12-04 00:00:00\", \"Y\")")"#.into(),
        failed,
        r#"Ok(None) Ok(Some(Text("Mysql2Date(\"Y\", \"2026-12-04 00:00:00\", false)")))"#.into(),
    ];
    assert_eq!(round(&request, "ext_posts"), expected.join(" "));
    let logged = site.logged();
    let inserted = r#"insert {"post_type":"ext_item","post_title":"A","meta_input":{"_ext":"v"}} as {"public":true,"show_in_menu":false} []"#;
    assert!(logged.contains(&inserted.to_string()));
    let updated = r#"update {"ID":70,"post_type":"ext_item","post_title":"B","meta_input":{"_ext":"w"}} of ext_item ["ext_kind", "ext_cat", "ext_odd"]"#;
    assert!(logged.contains(&updated.to_string()), "{logged:?}");
    assert!(logged.contains(&"user option ext global false".to_string()));
    for removed in ["Trash 70", "Untrash 70", "Delete(true) 70"] {
        assert!(
            logged.contains(&format!("{removed} of ext_item")),
            "{removed}"
        );
    }
    Ok(())
}

/// A type another extension registered is not the asking one's to write,
/// though its manifest grants the name as well.
#[test]
fn posts_of_a_type_another_extension_registered_are_refused() -> Result<(), Fault> {
    let mut loaded = load(&["ext", "second"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let second = Arc::get_mut(&mut extensions.list[1]).unwrap();
    let types = &mut second.registered.post_types;
    types.retain(|(name, _)| name != "ext_item");
    assert!(!types.is_empty());
    let chain = extensions.chains.get_mut("ext_posts").unwrap();
    chain.retain(|(ext, _)| *ext == 1);
    let site = TestSite::new();
    let answered = round(&loaded.request(&site), "ext_posts");
    let refused = r#"Err(SdkError::Invalid("a post type the extension registered"))"#;
    assert!(answered.starts_with(refused), "{answered}");
    let logged = site.logged();
    assert!(!logged.iter().any(|line| line.starts_with("insert ")));
    Ok(())
}

/// The post and term writes of a request are served where the manifest's
/// `post_writes` names the kind, as in an action, and refused where it does
/// not.
#[test]
fn posts_are_written_in_the_requests_the_grant_names() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let rounds = |kind: Option<&str>| {
        let site = TestSite::new();
        if let Some(kind) = kind {
            site.set_option("ext_serving", kind);
            // Its nonce let the person into the route.
            if kind == "rest" {
                site.set_option("ext_vouched", "1");
            }
        }
        let request = loaded.request(&site);
        let shop = request.filter("ext_db", text("shop"), &[]);
        let shop = String::from_utf8_lossy(&shop.to_php_string()).into_owned();
        (round(&request, "ext_posts"), shop)
    };
    let action = rounds(None);
    // A page insert in a request is the person's own (ADR 0036): refused for
    // what the person may not do, or before their nonce, not as an
    // activation's alone.
    let lifecycle = r#"Err(SdkError::Failed("a page is inserted in activate and upgrade only"))"#;
    let person = r#"Err(SdkError::Denied("the person acting may not create page posts"))"#;
    let unsent =
        r#"Err(SdkError::Denied("a page is made for a person after a nonce they sent passed"))"#;
    let untrashed = r#"Err(SdkError::Failed("a page is untrashed in activate and upgrade only"))"#;
    let update = r#"Ok(70) Ok(0) Err(SdkError::Denied("post type post is not in the manifest"))"#;
    for kind in ["rest", "page", "admin"] {
        let (round, shop) = rounds(Some(kind));
        let page = if kind == "rest" { person } else { unsent };
        // Neither does post 1 or page 45, which nobody signed in may edit or
        // delete, answer otherwise than a post that is not there.
        let round = round
            .replace(page, lifecycle)
            .replacen("Ok(70) Ok(0) Ok(0)", update, 1);
        assert_eq!(round, action.0, "{kind}");
        let shop = shop.replace(page, lifecycle);
        let shop = format!(
            "{}{untrashed}",
            shop.strip_suffix("Ok(false)").unwrap_or(&shop)
        );
        assert_eq!(shop, action.1, "{kind}");
    }
    let refused = rounds(Some("feed"));
    let denied =
        "posts are not written in a feed request: not in the manifest's [capabilities] post_writes";
    // Each write that reaches the grant is refused: posts, then terms.
    assert_eq!(refused.0.matches(denied).count(), 13, "{}", refused.0);
    assert!(refused.1.matches(denied).count() >= 16, "{}", refused.1);
    Ok(())
}

#[test]
fn roles_and_capabilities_are_checked_against_their_grant() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let not_own = |cap: &str, role: &str| {
        format!(
            "Err(SdkError::Denied(\"capability {cap} is not its own in [roles] capabilities, or one it may give role {role}\"))"
        )
    };
    let no_role =
        |role: &str| format!("Err(SdkError::Denied(\"role {role} is not in the manifest\"))");
    let expected = [
        r#"Ok(true) Ok(false) Ok(Some([("read", true), ("ext_cap", true)]))"#.to_string(),
        no_role("ext_other"),
        not_own("manage_options", "ext_manager"),
        r#"Ok(true) Ok(Some([("manage_options", true), ("ext_cap", false)]))"#.to_string(),
        not_own("manage_options", "administrator"),
        r#"Ok(true) Ok(Some([("manage_options", true)]))"#.to_string(),
        not_own("read", "nobody"),
        "Ok(None) Ok(true)".to_string(),
        no_role("administrator"),
        failed.to_string(),
        failed.to_string(),
        failed.to_string(),
        failed.to_string(),
        // The manifest lists the administrator under `copy_from` and it is
        // approved, so its capabilities, `manage_options` included, are
        // copied as stored, and the role synced with it takes them.
        "Ok(true)".to_string(),
        no_role("ext_other"),
        "Ok(true)".to_string(),
        not_own("read", "editor"),
        "Ok(true) Ok(Some([(\"view_site_health_checks\", true), (\"manage_options\", true)]))"
            .to_string(),
        no_role("ext_other"),
        "Ok(true)".to_string(),
    ];
    assert_eq!(round(&request, "ext_roles"), expected.join(" "));
    Ok(())
}

/// `roles::editable()` crosses from the guest only for a logged in user
/// with `edit_users`, `promote_users` or `manage_options`, preserving the
/// site's order and translating display names without capabilities.
#[test]
fn editable_roles_are_checked_ordered_and_translated() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.add_role("zeta", "Shop Manager|User role", &[("read".into(), true)])
        .unwrap();
    site.add_role("alpha", "A|B|User role", &[]).unwrap();
    let request = loaded.request(&site);
    let ask = || match request.filter("ext_roles", text("editable"), &[]) {
        Value::String(bytes) => String::from_utf8(bytes).unwrap(),
        other => format!("{other:?}"),
    };
    let denied = concat!(
        r#"Err(SdkError::Denied("#,
        r#""editable roles need edit_users, promote_users or manage_options"))"#
    );
    // The default user holds only `edit_posts`, and a visitor is denied even
    // if capabilities were granted.
    assert_eq!(ask(), denied);
    site.set_user(0);
    site.set_caps(&["manage_options"]);
    assert_eq!(ask(), denied);
    site.set_user(7);
    let expected = concat!(
        r#"Ok([("administrator", "Administrator|User role@default"), "#,
        r#"("zeta", "Shop Manager|User role@default"), ("alpha", "A|B|User role@default")])"#
    );
    for cap in ["edit_users", "promote_users", "manage_options"] {
        site.set_caps(&[cap]);
        assert_eq!(ask(), expected, "{cap}");
    }
    site.set_option("ext_roles", "fail");
    assert_eq!(ask(), r#"Err(SdkError::Failed("the database went away"))"#);
    Ok(())
}

#[test]
fn requests_go_to_granted_hosts_only() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let ok = "Ok((200, [(\"content-type\", [116, 101, 120, 116, 47, 112, 108, 97, 105, 110])], [97, 61, 98]))";
    let empty =
        "Ok((200, [(\"content-type\", [116, 101, 120, 116, 47, 112, 108, 97, 105, 110])], []))";
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let expected = [
        ok.to_string(),
        empty.into(),
        empty.into(),
        empty.into(),
        r#"Err(SdkError::Denied("host other.test is not in the manifest"))"#.into(),
        invalid("ftp://api.test/ is not an HTTP URL"),
        invalid("https:///x is not an HTTP URL"),
        invalid("//api.test/x is not an HTTP URL"),
        invalid("TRACE is not a method"),
        invalid("Host is not a header it sends"),
        invalid("X-A is not a header it sends"),
        invalid(" is not a header it sends"),
        invalid("a b is not a header it sends"),
        r#"Err(SdkError::Failed("the database went away"))"#.into(),
        "true".into(),
        "false".into(),
        "false".into(),
        "None".into(),
        r#"Some("hooks.example")"#.into(),
        "None".into(),
        "true".into(),
        "false".into(),
        "false".into(),
    ];
    assert_eq!(round(&request, "ext_http"), expected.join(" "));
    let logged = site.logged();
    let sent = r#"fetch Outgoing { method: "POST", url: "https://api.test/verify", headers: [("X-Key", "k")], body: [97, 61, 98], timeout: 5 } [true, false]"#;
    assert_eq!(logged.first().map(String::as_str), Some(sent));
    Ok(())
}

/// The request's superglobals as `parse_request`, a page's `body_class`
/// and a REST route read them.
#[test]
fn superglobals_are_the_request_s() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let file = Value::Array(vec![
        (key("name"), text("a.txt")),
        (key("tmp_name"), text("hyscribe-upload-1")),
    ]);
    *held(&site.superglobals) = Arc::new(Superglobals {
        server: vec![
            ("REMOTE_ADDR".into(), b"127.0.0.1".to_vec()),
            ("HTTP_REFERER".into(), b"http://a.test/x".to_vec()),
            ("HTTP_ACCEPT_LANGUAGE".into(), b"de-DE".to_vec()),
            ("HTTP_HOST".into(), b"a.test:8080".to_vec()),
            ("REQUEST_METHOD".into(), b"POST".to_vec()),
        ],
        get: Value::Array(vec![(key("g"), text("1"))]),
        post: Value::Array(vec![(key("a"), text("it's"))]),
        request: Value::Array(vec![
            (key("g"), text("1")),
            (key("a"), text("it's")),
            (key("n"), text("nonce-a")),
        ]),
        cookies: vec![
            (b"ext_pref".to_vec(), b"dark".to_vec()),
            (b"wp-settings-1".to_vec(), b"x".to_vec()),
            (b"wp-postpass_x".to_vec(), b"$P$BsecretHash".to_vec()),
        ],
        files: Value::Array(vec![(key("f"), file)]),
        headers: None,
        range: None,
    });
    let bytes = |text: &str| format!("Ok(Some({:?}))", text.as_bytes());
    let expected = [
        bytes("127.0.0.1"),
        "Ok(None)".into(),
        bytes("http://a.test/x"),
        bytes("de-DE"),
        r#"Err(SdkError::Invalid("$_SERVER['SERVER_PROTOCOL'] is not served"))"#.into(),
        r#"Ok("{\"a\":\"it's\"}")"#.into(),
        r#"Ok("{\"f\":{\"name\":\"a.txt\",\"tmp_name\":\"hyscribe-upload-1\"}}")"#.into(),
        format!("Some({:?})", b"hello"),
        "None".into(),
        "Ok(None)".into(),
        bytes("a.test:8080"),
        "Ok(None)".into(),
        r#"Ok("{\"g\":\"1\"}")"#.into(),
        r#"Ok("{\"g\":\"1\",\"a\":\"it's\",\"n\":\"nonce-a\"}")"#.into(),
        bytes("dark"),
        "Ok(None)".into(),
        r#"Err(SdkError::Denied("cookie wp-settings-1 is not in the manifest's [request] cookies"))"#.into(),
        r#"Err(SdkError::Denied("cookie other is not in the manifest's [request] cookies"))"#.into(),
        "Ok(Int(1)) Ok(Bool(false)) Ok(Int(1))".into(),
        r#"Err(SdkError::Invalid("check_ajax_referer takes text"))"#.into(),
        r#"Err(SdkError::Invalid("check_admin_referer takes text"))"#.into(),
        r#"Err(SdkError::Invalid("check_admin_referer takes text"))"#.into(),
        bytes("POST"),
    ];
    assert_eq!(round(&request, "ext_superglobals"), expected.join(" "));
    let form = r#"{"post":{"a":"it's"},"files":{"f":{"name":"a.txt","tmp_name":"TMP:hello"}},"server":{"REMOTE_ADDR":"127.0.0.1","HTTP_USER_AGENT":null,"HTTP_REFERER":"http:\/\/a.test\/x"}}"#;
    let asking = Value::Array(vec![(key("ask"), text("x"))]);
    let answered = route(
        &request,
        "POST /form",
        "Form",
        std::slice::from_ref(&asking),
    );
    let got = Value::Array(vec![(key("got"), asking.clone())]);
    let form_value = hyscribe_phpser::json_decode(form.as_bytes()).unwrap();
    let mut both = got.as_array().unwrap().to_vec();
    both.push((key("form"), form_value));
    assert_eq!(answered, Some(Value::Array(both)));
    // `parse_request` reads `$_POST` before `body_class` shows it.
    site.set_option("ext_hooks", "on");
    request.action("parse_request", &[]);
    let classes = request.filter("body_class", Value::Array(Vec::new()), &[]);
    let class = |n: i64, class: &str| (Key::Int(n), text(class));
    let shown = [
        class(0, "ext-body"),
        class(1, "ext-n1"),
        class(2, "ext-parsed-13"),
        class(3, &format!("ext-form-{form}")),
    ];
    assert_eq!(classes, Value::Array(shown.to_vec()));
    // `$_POST` that is not UTF-8 does not cross; no page view has a form.
    *held(&site.superglobals) = Arc::new(Superglobals {
        post: Value::Array(vec![(key("a"), Value::String(vec![0xff]))]),
        files: Value::Array(Vec::new()),
        ..Superglobals::default()
    });
    let failed = r#"Err(SdkError::Failed("not UTF-8, which cannot cross"))"#;
    let expected = format!(
        "Ok(None) Ok(None) Ok(None) Ok(None) {} {failed} Ok(\"[]\") {} None Ok(None) Ok(None) Ok(None) Ok(\"null\") Ok(\"null\") Ok(None) Ok(None) {} {} Ok(Bool(false)) Ok(Bool(false)) Ok(Bool(false)) {} {} {} Ok(None)",
        expected[4],
        expected[7],
        expected[16],
        expected[17],
        expected[19],
        expected[20],
        expected[21]
    );
    assert_eq!(round(&request, "ext_superglobals"), expected);
    *held(&site.superglobals) = Arc::new(Superglobals {
        post: Value::Array(Vec::new()),
        files: Value::Array(Vec::new()),
        ..Superglobals::default()
    });
    let classes = request.filter("body_class", Value::Array(Vec::new()), &[]);
    let shown = [
        class(0, "ext-body"),
        class(1, "ext-n2"),
        class(2, "ext-parsed-13"),
    ];
    assert_eq!(classes, Value::Array(shown.to_vec()));
    assert_eq!(request.reports(), []);
    Ok(())
}

/// `Range` is read in any request under its own grant, and marks the answer
/// as one visitor's; a referrer policy laxer than the host's is refused.
#[test]
fn a_download_reads_its_range() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let sent = |site: &Arc<TestSite>, hooks: &str| {
        site.set_option("ext_hooks", hooks);
        let request = loaded.request(site);
        request.action("send_headers", &[]);
        request.sending()
    };
    let named = |name: &str, value: &str| vec![Header::Named(name.into(), value.into())];
    let site = TestSite::new();
    let unasked = sent(&site, "range");
    assert!(unasked.headers.is_empty() && unasked.personal);
    let range = b"bytes=5-9".to_vec();
    *held(&site.superglobals) = Arc::new(Superglobals {
        range: Some(range.clone()),
        ..Superglobals::default()
    });
    assert_eq!(
        sent(&site, "range").headers,
        named("X-Ext-Range", "bytes=5-9")
    );
    let policy = named("Referrer-Policy", "no-referrer");
    assert_eq!(sent(&site, "referrer").headers, policy);
    assert_eq!(sent(&site, "lax").headers, named("X-Ext-Sent", "refused"));
    // Without its grant it is a header like another.
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: Grants {
            range: false,
            ..grants()
        },
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    site.set_option("ext_hooks", "range");
    let request = Request::new(&host, &extensions, site);
    request.action("send_headers", &[]);
    assert_eq!(request.sending(), Sending::default());
    Ok(())
}

/// No policy an extension sends tells another site more than the host's.
#[test]
fn referrer_policies_are_strict() {
    for policy in ["no-referrer", "Same-Origin", "strict-origin"] {
        assert!(strict_referrer(policy), "{policy}");
    }
    assert!(strict_referrer("strict-origin-when-cross-origin"));
    for policy in [
        "",
        "origin",
        "unsafe-url",
        "origin-when-cross-origin",
        "no-referrer-when-downgrade",
        "no-referrer, unsafe-url",
        " no-referrer",
    ] {
        assert!(!strict_referrer(policy), "{policy}");
    }
}

/// Cookies and headers go out within the manifest's names and the bounds,
/// and mark the answer as one visitor's.
#[test]
fn cookies_and_headers_are_bounded() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    assert_eq!(request.sending(), Sending::default());
    *held(&site.superglobals) = Arc::new(Superglobals {
        headers: Some(vec![
            ("nonce".into(), b"n1".to_vec()),
            ("authorization".into(), b"Basic x".to_vec()),
        ]),
        ..Superglobals::default()
    });
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let ok = || "Ok(())".to_string();
    let not_set = |name: &str| {
        denied(&format!(
            "cookie {name:?} is not in the manifest's [request] set_cookies"
        ))
    };
    let not_sent = |name: &str| {
        denied(&format!(
            "header {name:?} is not in the manifest's [headers] send"
        ))
    };
    let not_read = |name: &str| {
        denied(&format!(
            "header {name:?} is not in the manifest's [headers] read"
        ))
    };
    let time = invalid("a time from 0 to the year 9999");
    let unprintable = invalid("a header is printable ASCII of at most 1024 bytes");
    let mut steps = vec![
        ok(),
        ok(),
        ok(),
        not_set("other"),
        not_set("wordpress_x"),
        not_set("ext_c_1; path=/"),
        time.clone(),
        time,
        invalid("a cookie is at most 4096 bytes as sent"),
        ok(),
        ok(),
        invalid("an extension sets at most 16 cookies of 8192 bytes"),
        ok(),
        not_sent("Set-Cookie"),
        not_sent("X-Other"),
        unprintable.clone(),
        unprintable,
        ok(),
        ok(),
    ];
    steps.extend((0..29).map(|_| ok()));
    steps.push(invalid("an extension sends at most 32 headers"));
    let read = [
        format!("Ok(Some({:?}))", b"n1"),
        "Ok(None)".into(),
        not_read("Authorization"),
        not_read("X-Other"),
    ];
    let expected = format!("[{}] [{}]", steps.join(", "), read.join(", "));
    assert_eq!(round(&request, "ext_headers"), expected);
    let sending = request.sending();
    let cookie = |name: &str, value: &[u8], scripts| Cookie {
        name: name.into(),
        value: value.to_vec(),
        expires: 0,
        scripts,
    };
    let long = [b'x'; 4088];
    let cookies = [
        cookie("ext_pref", b"c", false),
        cookie("ext_c_9", b"", true),
        cookie("ext_c_1", &long, true),
        cookie("ext_c_2", &long[..4070], true),
    ];
    assert_eq!(sending.cookies, cookies);
    assert_eq!(sending.headers.len(), 32);
    let named = Header::Named("x-ext-sent".into(), "a".into());
    assert_eq!(sending.headers.first(), Some(&named));
    assert_eq!(sending.headers.get(2), Some(&Header::Nocache));
    assert!(sending.personal);
    // An extension's count, not its bytes, over another request.
    let request = loaded.request(&site);
    let many = request.filter("ext_headers", text("many"), &[]);
    let full = invalid("an extension sets at most 16 cookies of 8192 bytes");
    let all = [vec![ok(); 16], vec![full]].concat();
    assert_eq!(many, text(&format!("[{}]", all.join(", "))));
    // Nowhere to send them in an action, and no header read off REST.
    site.unanswered
        .store(true, std::sync::atomic::Ordering::Relaxed);
    *held(&site.superglobals) = Arc::default();
    let request = loaded.request(&site);
    let unsent = denied("no answer is sent from here");
    let off = denied("request headers are read in REST requests only");
    let read = [
        off.clone(),
        off,
        not_read("Authorization"),
        not_read("X-Other"),
    ];
    let expected = format!("[{}] [{}]", vec![unsent; 49].join(", "), read.join(", "));
    assert_eq!(round(&request, "ext_headers"), expected);
    assert_eq!(request.sending(), Sending::default());
    Ok(())
}

/// The host checks the shop's keys while an extension granted them, and
/// the keys table, is not disabled.
#[test]
fn a_granted_extension_that_runs_has_keys_checked() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    for (api_keys, wanted) in [(false, false), (true, true)] {
        let mut grants = grants();
        grants.api_keys = api_keys;
        grants.database.own.insert("woocommerce_api_keys".into());
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let request = Request::new(&host, &extensions, TestSite::new());
        assert_eq!(request.api_keys(), wanted);
        let disabled = &extensions.list().first().ok_or(Fault::Disabled)?.disabled;
        disabled.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(!request.api_keys());
    }
    Ok(())
}

/// Reading a cookie, a request header or the client marks the answer as
/// one visitor's; the site's own address and `$_GET` do not. A filter's
/// header goes out for an extension on the filter that may send it.
#[test]
fn reads_mark_the_answer_personal() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    request.filter("body_class", Value::Array(Vec::new()), &[]);
    assert!(!request.sending().personal);
    request.send_filtered(0, "x-ext-page", "list");
    request.send_filtered(0, "X-Other", "1");
    request.send_filtered(1, "X-Ext-Page", "1");
    request.send_filtered(0, "X-Ext-Page", "a\nb");
    let sent = Header::Named("x-ext-page".into(), "list".into());
    let sending = request.sending();
    assert_eq!((sending.headers, sending.personal), (vec![sent], false));
    assert!(request.grants(0).is_some_and(|grants| grants.sends("Vary")));
    assert!(request.grants(1).is_none());
    site.set_option("ext_hooks", "visit");
    request.action("send_headers", &[]);
    assert!(request.sending().personal);
    let request = loaded.request(&site);
    round(&request, "ext_superglobals");
    assert!(request.sending().personal);
    Ok(())
}

/// The client's address, user agent and referer, personal data, need the
/// manifest's `[request] client`, as the site's host and `HTTPS` do; the
/// form the request sends does not.
#[test]
fn the_client_needs_its_grant() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: Grants {
            client: false,
            cookies: std::collections::BTreeSet::new(),
            ..grants()
        },
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    let site: Arc<dyn Site> = TestSite::new();
    let request = Request::new(&host, &extensions, site);
    let denied = r#"Err(SdkError::Denied("[request] client is not in the manifest"))"#;
    let invalid = r#"Err(SdkError::Invalid("$_SERVER['SERVER_PROTOCOL'] is not served"))"#;
    let hello = format!("Some({:?})", b"hello");
    let cookie = |name: &str| {
        format!(
            "Err(SdkError::Denied(\"cookie {name} is not in the manifest's [request] cookies\"))"
        )
    };
    let expected = [
        denied,
        denied,
        denied,
        denied,
        invalid,
        r#"Ok("[]")"#,
        r#"Ok("[]")"#,
        &hello,
        "None",
        denied,
        denied,
        denied,
        r#"Ok("null")"#,
        r#"Ok("null")"#,
        &cookie("ext_pref"),
        &cookie("ext_c_9"),
        &cookie("wp-settings-1"),
        &cookie("other"),
        "Ok(Bool(false)) Ok(Bool(false)) Ok(Bool(false))",
        r#"Err(SdkError::Invalid("check_ajax_referer takes text"))"#,
        r#"Err(SdkError::Invalid("check_admin_referer takes text"))"#,
        r#"Err(SdkError::Invalid("check_admin_referer takes text"))"#,
        denied,
    ];
    assert_eq!(round(&request, "ext_superglobals"), expected.join(" "));
    Ok(())
}

/// The reads of content, URLs, attachments and widget areas within their
/// grants and bounds, a post's content one call at a time in a request.
#[test]
fn renders_a_post_s_content_within_its_grants() -> Result<(), Fault> {
    // Room and time for the 8 MiB answers that sit on the bound.
    let roomy = Limits::asked(&[("memory_mib", 64), ("call_ms", 500), ("request_ms", 2000)])
        .map_err(Fault::Refused)?;
    let loaded = load(&["ext"], roomy)?;
    let request = loaded.request(&TestSite::new());
    let failed = r#"Err(SdkError::Failed("the database went away"))"#;
    let long_url = r#"Err(SdkError::Invalid("a URL is at most 8 KiB"))"#;
    let size = r#"Err(SdkError::Invalid("a size is a name, or a width and a height"))"#;
    let secret = r#"Err(SdkError::Denied("post type secret is not in the manifest"))"#;
    let hidden = r#"Err(SdkError::Denied("not published"))"#;
    let aside = "Ok([60, 97, 115, 105, 100, 101, 62])";
    let mut expected = vec![
        "Ok(Some([60, 112, 62, 49, 60, 47, 112, 62]))",
        "Ok(None)",
        secret,
        hidden,
        r#"Err(SdkError::Failed("the content is over 8 MiB"))"#,
        "Ok(Some(8388608))",
        failed,
        failed,
        "Ok(10)",
        long_url,
        "Ok(8192)",
        failed,
        "Ok(14)",
        long_url,
        r#"Ok(Some("http://x/a.jpg"))"#,
        "Ok(None)",
        hidden,
        failed,
        r#"Ok(Some(("http://x/a-150x150.jpg", 150, 150, true)))"#,
        "Ok(None)",
        failed,
        size,
        size,
        r#"Ok(Some("{\"width\":150}"))"#,
        "Ok(None)",
        r#"Err(SdkError::Failed("not UTF-8, which cannot cross"))"#,
        "Ok(2)",
        secret,
        failed,
        "Ok(3)",
        r#"Ok("1 String([108, 97, 114, 103, 101]) [(\"class\", [120])]")"#,
        r#"Ok("1 String([116, 104, 117, 109, 98, 110, 97, 105, 108]) []")"#,
        r#"Err(SdkError::Invalid("the attribute width is not ported"))"#,
        r#"Err(SdkError::Invalid("the attribute a is not text"))"#,
        r#"Err(SdkError::Invalid("not JSON"))"#,
        r#"Err(SdkError::Invalid("the attributes are an object"))"#,
        aside,
        aside,
        r#"Err(SdkError::Invalid("a sidebar is a name or a number"))"#,
        r#"Err(SdkError::Failed("the widget area is over 8 MiB"))"#,
        "Ok(8388608)",
        failed,
        r#"Ok("7")"#,
    ];
    let answered = round(&request, "ext_lookups");
    assert_eq!(request.reports(), Vec::new());
    assert_eq!(answered, expected.join(" "));
    let rendering = request.0.rendering();
    assert!(rendering.is_some());
    assert!(request.0.rendering().is_none());
    // Only the content waits for the call rendering; post 2 is none to render.
    let running = r#"Err(SdkError::Invalid("the_content is rendering a post already"))"#;
    for at in [0, 3, 4, 5, 6] {
        expected[at] = running;
    }
    assert_eq!(round(&request, "ext_lookups"), expected.join(" "));
    drop(rendering);
    assert!(request.0.rendering().is_some());
    Ok(())
}

/// `user_can()` of another user needs `[users] capabilities`, which the
/// grants of users' profiles do not give.
#[test]
fn another_user_s_capabilities_need_their_grant() -> Result<(), Fault> {
    let without = Grants {
        capabilities_of_users: false,
        ..grants()
    };
    let found = reads_with(without)?;
    let denied = r#"Err(SdkError::Denied("[users] capabilities is not in the manifest"))"#;
    assert!(found.ends_with(denied), "{found}");
    Ok(())
}

/// What the reads round answers with `grants`.
fn reads_with(grants: Grants) -> Result<String, Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
    let site: Arc<dyn Site> = TestSite::new();
    Ok(round(&Request::new(&host, &extensions, site), "ext_reads"))
}

/// The links and reads (SDK 0.6) reach the site once their grant is
/// checked: terms of a taxonomy the manifest reads or registers, users
/// under `[users] profiles`, any column of a user beyond the profile under
/// `[users] logins` too, the extension's own user meta under `[users] meta`
/// and a session, a password or a role under none.
#[test]
fn links_and_reads_need_their_grants() -> Result<(), Fault> {
    let denied = |why: &str| format!("Err(SdkError::Denied({why:?}))");
    let invalid = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let no_taxonomy = denied("taxonomy nav_menu is not in the manifest's [taxonomies] read");
    let terms = [
        r#"Ok(Some("get_permalink(1)")) Ok("get_search_link(a)")"#.to_string(),
        r#"Ok("get_post_field(comment_status,1)")"#.into(),
        r#"Ok(Some("get_term_link(1,category)")) Ok(Text("get_term(1,ext_kind)"))"#.into(),
        no_taxonomy.clone(),
        invalid("get_term names its taxonomy"),
        invalid("a taxonomy is a string"),
        r#"Ok(Text("get_terms(Array)"))"#.into(),
        no_taxonomy,
        invalid("get_terms names its taxonomy"),
        invalid("get_terms names its taxonomy"),
    ];
    let no_nav = denied("taxonomy nav_menu is not in the manifest's [taxonomies] read");
    let names = r#"Ok(Json("[\"category\",\"post_tag\",\"ext_kind\"]"))"#;
    let taxonomies = [
        "Ok(true)".to_string(),
        no_nav.clone(),
        r#"Ok(Text("is_taxonomy_hierarchical(category)"))"#.into(),
        no_nav.clone(),
        r#"Ok(Text("get_taxonomy(ext_kind)"))"#.into(),
        no_nav.clone(),
        r#"Ok(Text("get_term_by(slug,a,category)"))"#.into(),
        no_nav,
        invalid("get_term_by names its taxonomy"),
        names.into(),
        r#"Ok(Json("{\"category\":{\"name\":\"category\"},\"post_tag\":{\"name\":\"post_tag\"},\"ext_kind\":{\"name\":\"ext_kind\"}}"))"#.into(),
        names.into(),
        r#"Ok(Text("get_object_taxonomies(text,names)"))"#.into(),
        "Ok(true)".into(),
    ];
    let not_a_count = r#"Err(SdkError::Failed("\"count_user_posts(1,Array,1)\" is not a count"))"#;
    let profile = [
        r#"Ok("get_the_author_meta(display_name,1)")"#,
        r#"Ok("get_the_author_meta(user_nicename,1)")"#,
        r#"Ok("get_the_author_meta(user_url,1)")"#,
        r#"Ok("the_author_meta(url,1)")"#,
    ];
    let lists = [
        r#"Ok("get_author_posts_url(1)")"#,
        not_a_count,
        r#"Ok(Text("get_users(Array)"))"#,
        r#"Ok(Text("[\"customer\"] Some(5) (true, false, false)"))"#,
        r#"Ok("get_avatar_url(1,Array)")"#,
    ];
    let beyond = [
        r#"Ok("get_the_author_meta(user_login,1)")"#,
        r#"Ok("get_the_author_meta(user_registered,1)")"#,
        r#"Ok("get_the_author_meta(registered,1)")"#,
        r#"Ok("get_the_author_meta(user_pass,1)")"#,
    ];
    let unlisted = |key: &str| {
        denied(&format!(
            "user meta {key} is not in the manifest's [users] meta"
        ))
    };
    let secret = |key: &str| denied(&format!("{key} is user meta no extension reads"));
    let profile_meta = [
        r#"Ok("get_the_author_meta(description,1)")"#,
        r#"Ok(Text("get_user_meta(1,twitter,1)"))"#,
    ];
    let own_meta = [
        r#"Ok("get_the_author_meta(ext_title,1)")"#.to_string(),
        r#"Ok(Text("get_user_meta(1,ext_note_a,1)"))"#.into(),
        unlisted("ext_other"),
    ];
    let never = [
        secret("session_tokens"),
        secret("wp_capabilities"),
        unlisted(""),
    ];
    let owned =
        |texts: &[&str]| -> Vec<String> { texts.iter().map(|text| (*text).to_string()).collect() };
    let joined = |users: Vec<Vec<String>>| {
        [terms.to_vec(), users.concat(), taxonomies.to_vec()]
            .concat()
            .join(" ")
    };
    let by_slug = r#"Ok(Text("get_user_by(slug,a)"))"#.to_string();
    let no_email = denied("user_email needs [database] personal");
    let all = joined(vec![
        owned(&lists),
        owned(&profile),
        owned(&beyond),
        vec![unlisted("")],
        owned(&profile_meta),
        own_meta.to_vec(),
        never.to_vec(),
        vec![
            by_slug.clone(),
            r#"Ok(Text("get_user_by(login,a)"))"#.into(),
            no_email.clone(),
        ],
    ]);
    let with_logins = |all: String| all.replace("(true, false, false)", "(true, true, false)");
    assert_eq!(reads_with(grants())?, with_logins(all));
    let no_logins = denied("[users] logins is not in the manifest");
    let profiles_only = Grants {
        logins: false,
        user_meta: Default::default(),
        ..grants()
    };
    let expected = joined(vec![
        owned(&lists),
        owned(&profile),
        vec![no_logins.clone(); 4],
        vec![unlisted("")],
        owned(&profile_meta),
        vec![
            unlisted("ext_title"),
            unlisted("ext_note_a"),
            unlisted("ext_other"),
        ],
        never.to_vec(),
        vec![by_slug, no_logins.clone(), no_email],
    ]);
    assert_eq!(reads_with(profiles_only)?, expected);
    let mut personal = grants();
    personal.database.personal = true;
    let found = reads_with(personal)?;
    assert!(
        found.contains(r#"Ok(Text("get_user_by(email,a)"))"#),
        "{found}"
    );
    assert!(found.contains("(true, true, true)"), "{found}");
    // The sign in names alone grant nothing; the extension's own meta
    // needs no profiles.
    let no_profiles = denied("[users] profiles is not in the manifest");
    let mut without_profiles = Grants {
        profiles: false,
        ..grants()
    };
    without_profiles.database.read.remove("users");
    let expected = joined(vec![
        vec![no_profiles.clone(); 13],
        vec![unlisted("")],
        vec![no_profiles.clone(); 2],
        own_meta.to_vec(),
        never.to_vec(),
        vec![no_profiles; 3],
    ]);
    assert_eq!(reads_with(without_profiles)?, expected);
    Ok(())
}

/// A list of users needs `[users] queries` and a person who may list users,
/// whatever was approved, and makes the answer that person's alone, also
/// where it is refused for want of one.
#[test]
fn users_are_listed_for_a_person_only() -> Result<(), Fault> {
    let asked = |site: &Arc<TestSite>, grants: Grants| {
        let host = Host::new()?;
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let extensions = Arc::new(Extensions::new(vec![Arc::new(extension)]));
        let site: Arc<dyn Site> = site.clone();
        let request = Request::new(&host, &extensions, site);
        let listed = round(&request, "ext_reads");
        Ok::<_, Fault>((listed, request.sending().personal))
    };
    let site = TestSite::new();
    let (listed, personal) = asked(&site, grants())?;
    assert!(listed.contains("Some(5) (true, true, false)"), "{listed}");
    assert!(personal);
    site.set_option("ext_list", "none");
    let (listed, personal) = asked(&site, grants())?;
    let denied = "Denied(\"no person who may list users is acting\")";
    assert!(listed.contains(denied) && personal, "{listed}");
    site.set_option("ext_list", "fail");
    let (listed, _) = asked(&site, grants())?;
    assert!(listed.contains(&format!("Failed({FAIL:?})")), "{listed}");
    // Without the permission the person is not even asked for.
    let without = Grants {
        user_queries: false,
        served_users: BTreeSet::new(),
        ..grants()
    };
    let (listed, personal) = asked(&site, without)?;
    let denied = "Denied(\"[users] queries is not in the manifest\")";
    assert!(listed.contains(denied) && !personal, "{listed}");
    Ok(())
}

/// Time in host calls is the host's: a call whose host calls outlast its
/// budget, and its extension's for the request, still answers.
#[test]
fn host_calls_are_left_out_of_the_budget() -> Result<(), Fault> {
    let limits = Limits {
        call_ms: 20,
        request_ms: 30,
        ..Limits::default()
    };
    let loaded = load(&["ext"], limits)?;
    let request = loaded.request(&TestSite::new());
    for _ in 0..2 {
        assert_eq!(request.filter("ext_slow", Value::Null, &[]), Value::Int(3));
    }
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

#[test]
fn bounds_tables_and_memory_at_their_limits() -> Result<(), Fault> {
    let host = Host::new()?;
    let grants = Arc::new(Grants::default());
    let slug: Arc<str> = Arc::from("ext");
    let mut state = State::store(
        &host.engine,
        (&grants, &slug),
        host::Phase::Init,
        1 << 16,
        &host.clock,
    )
    .into_data();
    use wasmtime::ResourceLimiter;
    assert_eq!(state.table_growing(0, 10_000, None).ok(), Some(true));
    assert_eq!(state.table_growing(0, 10_001, None).ok(), Some(false));
    assert_eq!(state.memory_growing(0, 1 << 16, None).ok(), Some(true));
    assert!(!state.over);
    assert_eq!(
        state.memory_growing(0, (1 << 16) + 1, None).ok(),
        Some(false)
    );
    assert!(state.over);
    Ok(())
}

#[test]
fn dropping_the_host_stops_its_ticker() -> Result<(), Fault> {
    let host = Host::new()?;
    let stop = host.stop.clone();
    drop(host);
    assert_eq!(Arc::strong_count(&stop), 1);
    assert!(stop.load(std::sync::atomic::Ordering::Relaxed));
    Ok(())
}

/// An action no extension hooks counts for `did_action()` all the same.
#[test]
fn an_action_nobody_hooks_counts_for_did_action() -> Result<(), Fault> {
    use hyscribe_model::hooks::{Dispatch, count_unattached, do_action, scoped};
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = Arc::new(loaded.request(&site));
    let dispatch: Arc<dyn Dispatch> = request.clone();
    assert_eq!(request.0.did_action(0, "ext_nobody_hooks"), 0);
    scoped(&dispatch, || {
        count_unattached("ext_nobody_hooks", Vec::new);
        do_action("ext_nobody_hooks", &[]);
    });
    assert_eq!(request.0.did_action(0, "ext_nobody_hooks"), 2);
    Ok(())
}

mod admin;
mod compiled;
mod database;
mod depth;
mod long_calls;
mod main_query;
mod pages;
mod theme;

/// The random values and the clock through the extension: the shapes PHP
/// draws, the bounds refused, and `init` drawing its own seed.
#[test]
fn random_values_cross() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let over = r#"Err(SdkError::Invalid("at most 65536 at once"))"#;
    let expected = [
        "Ok(32)",
        over,
        r#"Ok((200, ""))"#,
        "Ok((200, true))",
        "Ok((200, true))",
        over,
        "Ok((Some(0), Some(3)))",
        "Ok(4)",
        r#"Ok((36, Some("4"), true))"#,
        "(true, true)",
        "(true, 0)",
    ];
    assert_eq!(round(&request, "ext_random"), expected.join(" "));
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

/// The constants the manifest names, as configured, and one it does not.
#[test]
fn constants_cross_as_php_holds_them() -> Result<(), Fault> {
    let mut host = Host::new()?;
    let set = [
        ("WC_REMOVE_ALL_DATA", "TRUE"),
        ("EXT_LIMIT", "41"),
        ("AUTH_KEY", "secret"),
    ];
    let set = set.map(|(name, value)| (name.to_string(), value.to_string()));
    host.constants = Arc::new(set.into_iter().collect());
    let loaded = load_on(host, &["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let expected = [
        "Ok(Some(Bool(true)))",
        "Ok(Some(Int(41)))",
        "Ok(None)",
        r#"Err(SdkError::Denied("constant AUTH_KEY is not in the manifest's [constants] read"))"#,
    ];
    assert_eq!(round(&request, "ext_constants"), expected.join(" "));
    let types = request.0.extensions.list[0].post_types().iter();
    assert!(!types.clone().any(|(name, _)| name == "ext_limited"));
    Ok(())
}

/// The subsystems ask the request what its theme supports.
#[test]
fn the_dispatcher_answers_what_the_theme_supports() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load_on(Host::new()?, &["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert!(Dispatch::theme_supports(&request, "custom-logo"));
    assert!(!Dispatch::theme_supports(&request, "custom-header"));
    Ok(())
}

/// A configured value with a login in it is never given, whatever its name.
#[test]
fn a_constant_with_a_login_is_not_given() -> Result<(), Fault> {
    let mut host = Host::new()?;
    let set = [
        ("WC_REMOVE_ALL_DATA", "redis://u:p@cache/0"),
        ("EXT_LIMIT", "41"),
    ];
    let set = set.map(|(name, value)| (name.to_string(), value.to_string()));
    host.constants = Arc::new(set.into_iter().collect());
    let loaded = load_on(host, &["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert!(round(&request, "ext_constants").starts_with("Ok(None) Ok(Some(Int(41)))"));
    Ok(())
}

/// The files of a request are kept through the site as the plugin's modes
/// ask, each call logged with whom the manifest keeps files of.
#[test]
fn a_requests_files_are_kept_through_the_site() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let file = Value::Array(vec![(
        Key::String(b"tmp_name".to_vec()),
        text("hyscribe-upload-1"),
    )]);
    *held(&site.superglobals) = Arc::new(Superglobals {
        files: Value::Array(vec![(Key::String(b"f".to_vec()), file)]),
        ..Superglobals::default()
    });
    let request = loaded.request(&site);
    let kept = |mode: &str| match request.filter("ext_uploads", text(mode), &[]) {
        Value::String(text) => String::from_utf8_lossy(&text).into_owned(),
        other => format!("{other:?}"),
    };
    let json = r#"{"file":"/hyscribe-upload-1","url":"http://x.test//hyscribe-upload-1","type":"text/plain"}"#;
    assert_eq!(kept("keep"), json);
    let folder = r#"{"file":"ext_uploads/hyscribe-upload-1","url":"http://x.test/ext_uploads/hyscribe-upload-1","type":"text/plain"}"#;
    assert_eq!(kept("keep-folder"), folder);
    assert_eq!(kept("keep-media"), "media http://x/kept.txt ");
    let log = held(&site.log).clone();
    assert!(
        log.contains(&"handle hyscribe-upload-1  truetrue".to_string()),
        "{log:?}"
    );
    assert!(
        log.contains(&"handle hyscribe-upload-1 ext_uploads truetrue".to_string()),
        "{log:?}"
    );
    assert!(
        log.contains(&"media hyscribe-upload-1 0".to_string()),
        "{log:?}"
    );
    Ok(())
}

/// A constant's text as `wp-config.php` would define it.
#[test]
fn constants_take_php_types() {
    let cases = [
        ("true", Value::Bool(true)),
        ("FaLsE", Value::Bool(false)),
        ("-7", Value::Int(-7)),
        ("0", Value::Int(0)),
        ("042", text("042")),
        ("+7", text("+7")),
        ("1.5", text("1.5")),
        ("9223372036854775808", text("9223372036854775808")),
        ("yes", text("yes")),
    ];
    for (given, value) in cases {
        assert_eq!(crate::calls::constant_value(given.into()), value, "{given}");
    }
}

/// An activation whose attachment's metadata the site cannot make fails.
#[test]
fn an_activation_stops_where_the_metadata_fails() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let public = folder.join("public/assets");
    std::fs::create_dir_all(&public).map_err(|e| Fault::Refused(e.to_string()))?;
    let written = std::fs::write(public.join("placeholder.png"), b"PNG");
    written.map_err(|e| Fault::Refused(e.to_string()))?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "uploads");
    site.set_option("ext_generate_fails", "1");
    let request = loaded.request(&site);
    assert!(request.activate(0).is_err());
    let log = held(&site.log).clone();
    assert!(
        !log.iter().any(|line| line.starts_with("protect ")),
        "{log:?}"
    );
    Ok(())
}

/// An activation places its package's picture, its attachment and its
/// folders through the site, each path one its manifest grants.
#[test]
fn an_activation_places_uploads_through_the_site() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let public = folder.join("public/assets");
    std::fs::create_dir_all(&public).map_err(|e| Fault::Refused(e.to_string()))?;
    let written = std::fs::write(public.join("placeholder.png"), b"PNG");
    written.map_err(|e| Fault::Refused(e.to_string()))?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "uploads");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    let log = held(&site.log).clone();
    let calls = ["place ", "insert ", "generate ", "protect "];
    let uploads = |line: &&String| calls.iter().any(|call| line.starts_with(call));
    let placed: Vec<&String> = log.iter().filter(uploads).collect();
    assert_eq!(placed.len(), 5, "{log:?}");
    assert_eq!(placed[0], "place ext-placeholder.png PNG");
    assert!(
        placed[1].starts_with("insert ext-placeholder.png "),
        "{log:?}"
    );
    assert_eq!(placed[2], "generate 7 ext-placeholder.png");
    assert_eq!(placed[3], "protect ext_uploads deny from all");
    assert_eq!(placed[4], "protect ext-logs Options -Indexes");
    assert_eq!(
        site.option("ext_locale"),
        Some(Value::String(b"placed".to_vec()))
    );
    Ok(())
}

/// A block name is a namespace and a name, each of lowercase letters,
/// digits and dashes.
#[test]
fn block_names_are_two_lowercase_words() {
    use crate::extension::block_name;
    assert!(block_name("hyscribe-test/card") && block_name("a1/b-2"));
    for bad in [
        "hyscribe-test/",
        "/card",
        "ok/BAD",
        "BAD/ok",
        "nospace",
        "a/b/c",
        "",
    ] {
        assert!(!block_name(bad), "{bad}");
    }
}

/// The block types an extension registers come from the `block.json` in its
/// folders: a name that is not one, a file that is not JSON and one over
/// the cap leave the folder as a block with nothing to render, and the
/// hooks of `blockHooks` are those of `register_block_type_from_metadata()`.
#[test]
fn block_types_come_from_block_json() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let hooks = r#"{"core/post-title":"after","core/post-content":"lastChild","hyscribe-test/card":"before","core/x":"sideways","core/y":"firstChild","core/z":"before","core/n":5,"7":"before"}"#;
    let card = format!(
        r#"{{"name":"hyscribe-test/card","version":"2.0","style":"file:./a.css","script":"file:./known.js","viewScript":"shared-script","editorScript":"file:./edit.js","viewScriptModule":"file:./view.js","attributes":{{"label":{{"type":"string"}}}},"usesContext":["postId"],"blockHooks":{hooks}}}"#
    );
    // A deep example and a long list of choices are read as any other.
    let long = format!(
        r#"{{"name":"hyscribe-test/long","example":{}1{},"attributes":{{"country":{{"enum":[{}]}}}}}}"#,
        "[".repeat(20),
        "]".repeat(20),
        vec!["\"x\""; 300].join(",")
    );
    let files = [
        ("blocks/card", card.as_str()),
        ("blocks/static", r#"{"name":"BAD name"}"#),
        ("blocks/ctx", "not json"),
        ("blocks/hooked", r#"{"name":"hyscribe-test/card"}"#),
        ("blocks/live", long.as_str()),
    ];
    let public = folder.path().join("public/blocks/card");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("a.css"), "a{}").unwrap();
    for script in ["known.js", "edit.js", "view.js"] {
        std::fs::write(public.join(script), "").unwrap();
    }
    // A second extension holds the same files: its types are the first's.
    let second = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    for (path, json) in files {
        for root in [&folder, &second] {
            let at = root.path().join(path);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("block.json"), json).unwrap();
        }
    }
    // A script whose `.asset.php` names a handle registered already (`ext-a`)
    // is not registered again.
    std::fs::write(
        folder.path().join("blocks/card/known.asset.php"),
        "<?php return array('handle' => 'ext-a');",
    )
    .unwrap();
    // Registered after `card`, so `block_names()` keeps registration order.
    let alpha = second.path().join("blocks/single");
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::write(
        alpha.join("block.json"),
        r#"{"name":"hyscribe-test/alpha"}"#,
    )
    .unwrap();
    // A file one byte over the cap is not read as a block type.
    let padding = " ".repeat(crate::extension::MAX_BLOCK_JSON as usize);
    std::fs::write(
        second.path().join("blocks/ctx/block.json"),
        format!(r#"{{"name":"hyscribe-test/ctx"{padding}}}"#),
    )
    .unwrap();
    let host = Host::new()?;
    let load = |slug, root: &tempfile::TempDir| {
        host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug,
            wasm: guest::component(),
            grants: grants(),
            limits: Limits::default(),
            folder: root.path(),
        })
    };
    let extension = Arc::new(load("ext", &folder)?);
    let other = Arc::new(load("other", &second)?);
    let extensions = Arc::new(Extensions::new(vec![extension.clone(), other.clone()]));
    let test_site = TestSite::new();
    let site: Arc<dyn Site> = test_site.clone();
    let request = Request::new(&host, &extensions, site);
    assert_eq!(
        request.block_names(),
        [
            "hyscribe-test/card",
            "hyscribe-test/long",
            "hyscribe-test/alpha"
        ]
    );
    // What the block's `block.json` names is registered once, on the first
    // ask, and the handles it enqueues are told again from then on.
    let assets = request.block_assets("hyscribe-test/card").unwrap();
    assert_eq!(assets.styles, ["hyscribe-test-card-style"]);
    assert_eq!(assets.scripts, ["ext-a"]);
    assert_eq!(assets.view_scripts, ["shared-script"]);
    assert_eq!(assets.editor_scripts, ["hyscribe-test-card-editor-script"]);
    assert_eq!(assets.modules, ["hyscribe-test-card-view-script-module"]);
    assert_eq!(request.block_assets("hyscribe-test/card"), Some(assets));
    let logged = test_site.logged();
    assert_eq!(
        logged
            .iter()
            .filter(|line| line.starts_with("asset ext "))
            .count(),
        2
    );
    let path = "data Style hyscribe-test-card-style path blocks/card/a.css";
    assert!(logged.iter().any(|line| line == path), "{logged:?}");
    assert!(logged.iter().any(|line| line.starts_with("module ext ")));
    // On an hs-admin screen an extension without `[admin] scripts` has its
    // block's styles registered, and neither its scripts nor its modules.
    let bare = |screen: bool| -> Result<Vec<String>, Fault> {
        let held = Arc::new(host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants: Grants {
                admin_scripts: false,
                ..grants()
            },
            limits: Limits::default(),
            folder: folder.path(),
        })?);
        let held_site = TestSite::new();
        held_site.screen.store(screen, Ordering::Relaxed);
        let site: Arc<dyn Site> = held_site.clone();
        let extensions = Arc::new(Extensions::new(vec![held]));
        let request = Request::new(&host, &extensions, site);
        let assets = request.block_assets("hyscribe-test/card").unwrap();
        assert_eq!(assets.editor_scripts, ["hyscribe-test-card-editor-script"]);
        let logged = held_site.logged();
        assert!(logged.iter().any(|line| line == path), "{logged:?}");
        let kept = logged
            .into_iter()
            .filter(|line| line.starts_with("asset ext ") || line.starts_with("module ext "));
        Ok(kept.collect())
    };
    let kept = bare(true)?;
    assert!(
        matches!(kept.as_slice(), [style] if style.contains("kind: Style")),
        "{kept:?}"
    );
    assert!(bare(false)?.len() > kept.len());
    // A name no extension has and a disabled extension's have no assets.
    assert!(request.block_assets("core/paragraph").is_none());
    // A name another folder took, and one that is not a name, are no type.
    assert_eq!(extension.block_types.len(), 2);
    assert_eq!(other.block_types.len(), 3);
    let found = request.block_type("hyscribe-test/card").unwrap();
    assert!(found.dynamic);
    assert_eq!(found.name, "hyscribe-test/card");
    assert!(found.metadata.get_str("usesContext").is_some());
    for name in ["BAD name", "core/paragraph", ""] {
        assert!(request.block_type(name).is_none(), "{name}");
    }
    // The type of the first folder that names it wins; a self hook, a
    // position that does not exist and a hook onto a hidden type are left out.
    let card = "hyscribe-test/card".to_string();
    assert_eq!(
        request.block_hooks(),
        [
            ("core/post-title".into(), "after".into(), card.clone()),
            (
                "core/post-content".into(),
                "last_child".into(),
                card.clone()
            ),
            ("core/y".into(), "first_child".into(), card.clone()),
            ("core/z".into(), "before".into(), card),
        ]
    );
    let args = || [Value::Null, text("inner"), Value::Null];
    let rendered = request.render_block("hyscribe-test/card", args());
    assert!(rendered.is_some_and(|html| {
        let html = String::from_utf8_lossy(html.as_bytes().unwrap_or_default()).into_owned();
        html.starts_with("<div>") && html.contains("inner")
    }));
    assert!(request.render_block("core/paragraph", args()).is_none());
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(request.block_type("hyscribe-test/card").is_none());
    assert!(request.block_hooks().is_empty());
    let late = Request::new(&host, &extensions, TestSite::new());
    assert!(late.block_assets("hyscribe-test/card").is_none());
    Ok(())
}

/// What a render callback composes is kept for the renderer, once, within
/// its bounds; a callback that fails, a call outside one and an extension
/// without the grant compose nothing.
#[test]
fn a_render_callback_composes_its_block() -> Result<(), Fault> {
    use hyscribe_model::hooks::{BlockPiece, Dispatch};
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let each = folder.path().join("blocks/each");
    std::fs::create_dir_all(&each).unwrap();
    let named = r#"{"name":"hyscribe-test/each"}"#;
    std::fs::write(each.join("block.json"), named).unwrap();
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let host = Host::new()?;
    let prepared = |grants, folder: &std::path::Path| {
        host.prepare(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "hyscribe-test",
            wasm: guest::component(),
            grants,
            // Room for the pieces of 8 MiB.
            limits: crate::limits::CEILING,
            folder,
        })
    };
    let test_site = TestSite::new();
    test_site.set_option("ext_hooks", "compose");
    let site: Arc<dyn Site> = test_site;
    let extension = Arc::new(prepared(grants(), folder.path())?.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![extension.clone()]));
    let request = Request::new(&host, &extensions, site.clone());
    assert!(
        request
            .block_type("hyscribe-test/each")
            .unwrap()
            .skips_inner
    );
    let probe = |request: &Request, name: &str| {
        let attributes = json(&format!(r#"{{"probe":"{name}"}}"#));
        let args = [attributes, Value::Null, Value::Null];
        let Some(said) = request.render_block("hyscribe-test/each", args) else {
            return format!("{:?}", request.reports());
        };
        String::from_utf8(said.to_php_string()).unwrap()
    };
    let refused = |why: &str| format!("Err(SdkError::Invalid({why:?}))");
    let many = refused("a block is composed of at most 1024 pieces");
    let said = probe(&request, "pieces");
    // The first of two pieces past the bound is kept.
    assert_eq!(said, format!("[Ok(()), {many}, {many}]"));
    assert_eq!(request.block_pieces().len(), 1024);
    assert!(request.block_pieces().is_empty());
    let heavy = refused("the pieces of a block hold at most 8 MiB");
    let said = probe(&request, "bytes");
    assert_eq!(said, format!("[Ok(()), {heavy}, Ok(()), {heavy}, Ok(())]"));
    assert_eq!(request.block_pieces().len(), 4);
    assert_eq!(probe(&request, "json"), "[Ok(())]");
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let context = vec![(key("postId"), Value::Int(7)), (key("n"), json("[1]"))];
    assert_eq!(
        request.block_pieces(),
        [
            BlockPiece::Inner(context),
            BlockPiece::Blocks(b"t".to_vec()),
            BlockPiece::Html(b"h".to_vec()),
        ]
    );
    let said = probe(&request, "bad");
    assert!(said.starts_with("[Err("), "{said}");
    assert!(request.block_pieces().is_empty());
    // The pieces of a callback that ends in an error are dropped.
    let said = probe(&request, "fails");
    assert!(said.contains("failed after it composed"), "{said}");
    assert!(request.block_pieces().is_empty());
    let outside = json(r#"{"attrs":{"label":"outside"}}"#);
    let said = request.filter("render_block_data", outside, &[]);
    let why = refused("only the render callback of a block of its own composes it");
    assert_eq!(said, text(&why));
    // The block of the second extension composes as the first's does.
    let bare = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let first = Arc::new(prepared(grants(), bare.path())?.start(Some(&site))?);
    let both = Arc::new(Extensions::new(vec![first, extension]));
    let request = Request::new(&host, &both, site.clone());
    assert_eq!(probe(&request, "json"), "[Ok(())]");
    assert_eq!(request.block_pieces().len(), 3);
    let without = Grants {
        render_blocks: false,
        ..grants()
    };
    let extension = Arc::new(prepared(without, folder.path())?.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![extension]));
    let request = Request::new(&host, &extensions, site);
    let said = probe(&request, "json");
    assert!(said.contains("Denied"), "{said}");
    assert!(said.contains("[capabilities] render_blocks"), "{said}");
    assert!(request.block_pieces().is_empty());
    Ok(())
}

/// The test extension's block templates, registered in `init` while the
/// option it reads is set, shown by its plugin's name; the request's list
/// holds a name registered by two loaded extensions once.
#[test]
fn block_templates_are_registered_in_init() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let package = || Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    };
    let site = TestSite::new();
    let without = host
        .prepare(package())?
        .start(Some(&(site.clone() as Arc<dyn Site>)))?;
    assert!(without.block_templates().is_empty());
    site.set_option("ext_templates", "1");
    let site: Arc<dyn Site> = site;
    let mut prepared = host.prepare(package())?;
    prepared.name = "HyScribe Test".into();
    let one = Arc::new(prepared.start(Some(&site))?);
    let templates = one.block_templates();
    let slugs: Vec<&str> = templates.iter().map(|t| t.slug.as_str()).collect();
    assert_eq!(
        slugs,
        [
            "single-ext_product",
            "archive-ext_product",
            "taxonomy-ext_product_cat",
            "page-ext-cart",
            "404",
            "ext-landing"
        ]
    );
    assert!(
        templates
            .iter()
            .all(|t| t.plugin == "hyscribe-test" && t.author == b"HyScribe Test")
    );
    assert_eq!(templates[3].title, b"Page: Cart");
    assert_eq!(templates[3].post_types, ["page"]);
    let two = Arc::new(prepared.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![one.clone(), two]));
    let request = Request::new(&host, &extensions, site.clone());
    assert_eq!(request.block_templates(), templates);
    // A disabled extension's are left out.
    one.disabled.store(true, Ordering::Relaxed);
    let only = Arc::new(Extensions::new(vec![one]));
    assert!(
        Request::new(&host, &only, site)
            .block_templates()
            .is_empty()
    );
    Ok(())
}

/// The test extension's template parts, registered in `init` while the
/// option it reads is set, shown by its plugin's name; the request's list
/// holds a name registered by two loaded extensions once, and none of a
/// disabled one's.
#[test]
fn block_template_parts_are_registered_in_init() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let package = || Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    };
    let site = TestSite::new();
    let without = host
        .prepare(package())?
        .start(Some(&(site.clone() as Arc<dyn Site>)))?;
    assert!(without.block_template_parts().is_empty());
    site.set_option("ext_parts", "1");
    let site: Arc<dyn Site> = site;
    let mut prepared = host.prepare(package())?;
    prepared.name = "HyScribe Test".into();
    let one = Arc::new(prepared.start(Some(&site))?);
    let parts = one.block_template_parts();
    let slugs: Vec<&str> = parts.iter().map(|p| p.slug.as_str()).collect();
    assert_eq!(
        slugs,
        [
            "checkout-header",
            "mini-cart",
            "footer-note",
            "nested-part",
            "loop-part",
            "site-part"
        ]
    );
    assert!(
        parts
            .iter()
            .all(|p| p.plugin == "hyscribe-test" && p.author == b"HyScribe Test")
    );
    assert_eq!(parts[0].theme(), "hyscribe-test/hyscribe-test");
    assert_eq!(parts[0].area, "header");
    assert_eq!(parts[2].area, "footer");
    assert_eq!(parts[1].title, b"Mini Cart");
    let two = Arc::new(prepared.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![one.clone(), two]));
    let request = Request::new(&host, &extensions, site.clone());
    assert_eq!(request.block_template_parts(), parts);
    assert!(request.registers_parts_of(b"hyscribe-test/hyscribe-test"));
    assert!(!request.registers_parts_of(b"hyscribe-test"));
    assert!(!request.registers_parts_of(b"other/other"));
    one.disabled.store(true, Ordering::Relaxed);
    let only = Arc::new(Extensions::new(vec![one]));
    assert!(
        Request::new(&host, &only, site.clone())
            .block_template_parts()
            .is_empty()
    );
    assert!(!Request::new(&host, &only, site).registers_parts_of(b"hyscribe-test/hyscribe-test"));
    Ok(())
}

/// The boxes the callbacks of `dbx_post_advanced` add are the early ones, and
/// those of `do_meta_boxes` are not.
#[test]
fn the_classic_editor_s_actions_add_meta_boxes() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let site = TestSite::new();
    site.set_option(
        "ext_classic",
        r#"{"dbx_post_advanced":["- ext_box_dbx normal core"],"do_meta_boxes":["side ext_box_do side low"]}"#,
    );
    let site: Arc<dyn Site> = site;
    let prepared = host.prepare(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let one = Arc::new(prepared.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![one]));
    let request = Request::new(&host, &extensions, site);
    let post = Value::Object {
        class: b"WP_Post".to_vec(),
        properties: vec![(Key::String("post_type".into()), text("ext_record"))],
    };
    let boxes = request.meta_boxes("ext_record", &post);
    let boxes: Vec<(&str, bool)> = boxes.iter().map(|b| (&*b.id, b.early)).collect();
    assert_eq!(boxes, [("ext_box_dbx", true), ("ext_box_do", false)]);
    Ok(())
}

/// A meta box prints what its callback answers, and is left out when that is
/// past the most a callback may print.
#[test]
fn a_meta_box_prints_up_to_the_most() -> Result<(), Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let test_site = TestSite::new();
    test_site.set_option("ext_boxes", "on");
    let site: Arc<dyn Site> = test_site.clone();
    let prepared = host.prepare(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let one = Arc::new(prepared.start(Some(&site))?);
    let extensions = Arc::new(Extensions::new(vec![one]));
    let request = Request::new(&host, &extensions, site);
    assert_eq!(request.meta_box("ext_box_normal", 5), None);
    let post = Value::Array(Vec::new());
    let ids: Vec<String> = request
        .meta_boxes("post", &post)
        .into_iter()
        .map(|found| found.id)
        .collect();
    assert!(ids.contains(&"ext_box_normal".to_string()), "{ids:?}");
    let printed = request.meta_box("ext_box_normal", 5).expect("a box");
    let printed = String::from_utf8_lossy(&printed).into_owned();
    assert!(
        printed.starts_with("<p>Box ext_box_normal of post 5</p>"),
        "{printed}"
    );
    assert_eq!(request.meta_box("ext_box_nobody", 5), None);
    // The most a callback prints, as the host bounds it.
    const MOST: usize = 256 << 10;
    // The box's own markup is 150 bytes or so: the rest is a kept value.
    let key = (ObjectKind::Post as u8, 6, "_ext_box_normal".to_string());
    let kept = |size: usize| vec![Value::String(vec![b'a'; size])];
    let at = |request: &Request| request.meta_box("ext_box_normal", 6).map(|out| out.len());
    let mut size = MOST - printed.len() - 100;
    test_site
        .meta
        .lock()
        .unwrap()
        .insert(key.clone(), kept(size));
    let small = at(&request).expect("within the most");
    assert!(small <= MOST, "{small}");
    // Exactly the most is printed, one byte past it is left out.
    size += MOST - small;
    test_site
        .meta
        .lock()
        .unwrap()
        .insert(key.clone(), kept(size));
    assert_eq!(at(&request), Some(MOST));
    test_site.meta.lock().unwrap().insert(key, kept(size + 1));
    assert_eq!(at(&request), None);
    Ok(())
}

/// The store's routes of the test extension (SDK 0.9), over the test site,
/// which makes a nonce for any session given: its tokens route names a
/// visitor's session, which its own nonce of an action under its
/// `guest_nonces` follows and its others do not, and signs a token through
/// the host; its whoami route checks the `Nonce` header the site gives.
#[test]
fn the_store_s_routes_sign_for_a_visitor_s_session() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let routes = request.routes();
    let at = |path: &str| {
        let found = routes.iter().find(|(_, route)| route.full() == path);
        found.map(|(at, route)| (*at, route.callback)).unwrap()
    };
    let asking = |subject: &str| {
        let params = Value::Array(vec![(Key::String("subject".into()), text(subject))]);
        [Value::Array(vec![(Key::String("params".into()), params)])]
    };
    let json = |json: &str| Some(hyscribe_phpser::json_decode(json.as_bytes()).unwrap());
    let (place, callback) = at("/ext/store/tokens");
    let tokens = request.route(place, callback, &asking("t_1"));
    let fields = r#"{"user":"7","changed":"true","verified":"1","kept":"true","signed":"32"}"#;
    assert_eq!(tokens, Ok(json(fields)));
    let (place, callback) = at("/ext/store/nonce");
    let nonce = request.route(place, callback, &asking(""));
    assert_eq!(nonce, Ok(Some(text("nonce-ext_store"))));
    let refused = loaded.request(&site);
    let (place, callback) = at("/ext/store/tokens");
    assert_eq!(refused.route(place, callback, &asking("12")), Ok(None));
    *held(&site.superglobals) = Arc::new(Superglobals {
        headers: Some(vec![("nonce".into(), b"nonce-ext_store".to_vec())]),
        ..Superglobals::default()
    });
    let (place, callback) = at("/ext/store/whoami");
    let whoami = loaded.request(&site).route(place, callback, &asking(""));
    assert_eq!(whoami, Ok(json(r#"{"user":7,"nonce":1}"#)));
    *held(&site.superglobals) = Arc::new(Superglobals {
        headers: Some(Vec::new()),
        ..Superglobals::default()
    });
    let whoami = loaded.request(&site).route(place, callback, &asking(""));
    assert_eq!(whoami, Ok(json(r#"{"user":7,"nonce":false}"#)));
    Ok(())
}

/// An activation's image edits reach the site with their steps in order,
/// each by the attachment or a file its manifest grants, and a `WP_Error`'s
/// code comes back; a 17th call in the request is not made.
#[test]
fn an_activation_edits_images_through_the_site() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let folder = loaded.folders.first().ok_or(Fault::Disabled)?.path();
    let public = folder.join("public/assets");
    let made = std::fs::create_dir_all(&public)
        .and_then(|()| std::fs::write(public.join("placeholder.png"), b"PNG"))
        .and_then(|()| std::fs::write(public.join("side.jpg"), b"JPG"));
    made.map_err(|e| Fault::Refused(e.to_string()))?;
    let site = TestSite::new();
    site.set_option("ext_hooks", "images");
    let request = loaded.request(&site);
    assert_eq!(request.activate(0), Ok(()));
    let log = held(&site.log).clone();
    let edits: Vec<&String> = log.iter().filter(|l| l.starts_with("edit ")).collect();
    assert_eq!(edits.len(), 16, "{log:?}");
    let placeholder = "Attachment(7)";
    let side = r#"File("ext_uploads/side.jpg")"#;
    let positions =
        r#"Array([(Int(0), String([108, 101, 102, 116])), (Int(1), String([116, 111, 112]))])"#;
    for (at, expected) in [
        (
            0,
            format!(
                "edit 20 {placeholder} [Resize {{ width: 300, height: 200, crop: Bool(false) }}] File(\"ext_uploads/edit-0.png\")"
            ),
        ),
        (
            2,
            format!(
                "edit 20 {placeholder} [Resize {{ width: 300, height: 0, crop: {positions} }}] File(\"ext_uploads/edit-2.png\")"
            ),
        ),
        (
            5,
            format!(
                "edit 20 {placeholder} [Crop {{ from: (100, 50), size: (400, 300), to: (200, 0) }}] File(\"ext_uploads/edit-5.png\")"
            ),
        ),
        (
            13,
            format!(
                "edit 20 {side} [Crop {{ from: (0, 0), size: (100, 50), to: (0, 0) }}, Quality(0)] File(\"ext_uploads/edit-13.jpg\")"
            ),
        ),
        (
            12,
            format!(
                "edit 20 {side} [ExifRotate, Resize {{ width: 100, height: 100, crop: Bool(true) }}] File(\"ext_uploads/edit-12.jpg\")"
            ),
        ),
    ] {
        // Edits that take no time leave all of it but what the clock moved.
        let shown = edits[at].replacen("edit 19 ", "edit 20 ", 1);
        assert_eq!(shown, expected);
    }
    let turned = "[Rotate(90.0), Flip(true, false), Resize { width: 100";
    assert!(edits[8].contains(turned), "{}", edits[8]);
    assert!(edits[14].contains("name: None"), "{}", edits[14]);
    assert!(
        edits[15].contains("name: Some(\"ext side.jpg\")"),
        "{}",
        edits[15]
    );
    let kept = site.option("ext_locale").map(|kept| kept.to_php_string());
    let kept = String::from_utf8(kept.unwrap_or_default()).unwrap_or_default();
    assert!(
        kept.contains("quality 101: invalid_image_quality\n"),
        "{kept}"
    );
    assert!(kept.contains("rotate 30: 9\n"), "{kept}");
    // The calls are counted over the request, not each callback.
    let again = format!("{:?}", request.activate(0));
    assert!(
        again.contains("the request edits no more images"),
        "{again}"
    );
    Ok(())
}

/// The request's nested shortcodes: `site`'s `do_shortcode()` runs the words
/// of its content as `[ext]` tags of the request, a `nest` word taking the
/// words after it as the content it expands.
fn nesting(site: &Arc<TestSite>, request: &Request) {
    *held(&site.nest) = Some(Arc::downgrade(&request.0));
}

fn nest_atts() -> Value {
    Value::Array(vec![(Key::String("nest".into()), Value::Int(1))])
}

/// Levels of `do_shortcode()` in a callback run each in an instance of
/// their own, three past the first, and a fourth finds none.
#[test]
fn nested_shortcodes_stop_at_the_fourth_level() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    nesting(&site, &request);
    assert_eq!(request.0.nested_made(), 0);
    let answer = request.shortcode("ext", nest_atts(), text("nest nest nest plain"));
    assert_eq!(answer, Some(text("<u>1 done</u>")));
    // Innermost first: no instance is left for the fourth level's tag.
    assert_eq!(*held(&site.nested), [false, true, true, true]);
    held(&site.nested).clear();
    let answer = request.shortcode("ext", nest_atts(), text("nest nest plain"));
    assert_eq!(answer, Some(text("<u>1 done</u>")));
    assert_eq!(*held(&site.nested), [true, true, true]);
    assert_eq!(request.0.nested_made(), 3);
    // The outer call still ran when the host was asked.
    assert!(site.logged().contains(&"spent true".to_owned()));
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

/// A page whose shortcodes never nest makes no further instance.
#[test]
fn no_further_instance_is_made_without_nesting() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    for _ in 0..5 {
        assert!(request.shortcode("ext", Value::Null, text("x")).is_some());
    }
    assert_eq!(request.0.nested_made(), 0);
    Ok(())
}

/// All levels spend the one ledger: tags fanned out over three levels run
/// as many times as the same tags one after another, and the request's
/// budget ends them all, the call that expands them included.
#[test]
fn nested_shortcodes_spend_the_requests_budget_together() -> Result<(), Fault> {
    let limits = Limits {
        call_ms: 20,
        request_ms: 60,
        ..Limits::default()
    };
    let flat = load_stepping(1, 1, limits)?;
    let request = flat.request(&TestSite::new());
    let one_level = (0..200)
        .take_while(|_| request.shortcode("ext", Value::Null, text("x")).is_some())
        .count();
    assert!(one_level > 0 && one_level < 200, "{one_level}");
    let flat_faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(flat_faults, [Fault::Timeout]);
    let fanned = load_stepping(1, 1, limits)?;
    let site = TestSite::new();
    let request = fanned.request(&site);
    nesting(&site, &request);
    let level = "plain ".repeat(20) + "nest ";
    let content = format!("{level}{level}{level}{level}plain");
    let answer = request.shortcode("ext", nest_atts(), text(&content));
    assert_eq!(answer, None);
    let ran = held(&site.nested).iter().filter(|ok| **ok).count();
    // The outer call and every nested one: the same total as one level, give
    // or take the first call of each further instance.
    let calls = ran + 1;
    assert!(
        calls.abs_diff(one_level) <= 5,
        "{calls} against {one_level}"
    );
    assert!(held(&site.nested).len() > ran);
    // One timeout, counted once, for the three levels together.
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(faults, [Fault::Timeout]);
    let counted = fanned.record(0).map(|record| record.faults().len());
    assert_eq!(counted, Some(1));
    assert_eq!(request.shortcode("ext", Value::Null, text("x")), None);
    Ok(())
}

/// A further instance has the memory limit of its own: past it the call
/// faults in that instance, once, and the extension's answer stands.
#[test]
fn a_nested_fault_counts_once() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    nesting(&site, &request);
    let answer = request.shortcode("ext", nest_atts(), text("grow"));
    assert_eq!(answer, Some(text("<u>1 done</u>")));
    assert_eq!(*held(&site.nested), [false]);
    let faults: Vec<Fault> = request.reports().into_iter().map(|r| r.fault).collect();
    assert_eq!(faults, [Fault::Memory]);
    let counted = loaded.record(0).map(|record| record.faults().to_vec());
    let at = counted.as_ref().and_then(|faults| faults.first());
    assert_eq!(counted.as_ref().map(Vec::len), Some(1));
    assert_eq!(at.map(|counted| counted.kind), Some(Kind::Memory));
    Ok(())
}

/// `get_the_author_{$field}` and `the_author_{$field}` run in a further
/// instance when an extension reads an author's field inside its own
/// callback, while other filters still skip the running extension.
#[test]
fn author_field_filters_run_while_the_extension_runs() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    nesting(&site, &request);
    let mut vars = BTreeMap::new();
    vars.insert("ext_reads".into(), "authors".into());
    request.set_query_vars(vars);
    let outside = request.filter(
        "get_the_author_description",
        text("bio"),
        &[Value::Int(801), Value::Int(801)],
    );
    assert_eq!(outside, text("bio[get_the_author_description:801,801]"));
    assert_eq!(request.0.nested_made(), 0);
    request.action("template_redirect", &[]);
    assert_eq!(request.0.nested_made(), 1);
    let Some(Answer::Sent(200, _, body)) = request.answer() else {
        panic!("expected reads_front response");
    };
    let body = String::from_utf8(body).unwrap();
    assert!(
        body.contains("bio=bio[get_the_author_description:801,801][the_author_description:801]\n"),
        "{body}"
    );
    assert!(
        body.contains("got=bio[get_the_author_description:801,801]\n"),
        "{body}"
    );
    assert_eq!(request.reports(), Vec::new());
    Ok(())
}

/// The callbacks due on a hook that did not run to their end are counted: one
/// that trapped, and every one after it in the request, one its arguments do
/// not reach and one whose answer does not decode, never one that answered,
/// ended with its own error, took itself off or is of a disabled extension.
#[test]
fn a_callback_that_did_not_run_is_counted() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    let request = loaded.request(&site);
    for hook in ["ext_echo", "ext_error", "ext_none"] {
        request.filter(hook, text("x"), &[]);
        assert_eq!(request.unrun(hook), 0, "{hook}");
    }
    let large = Value::String(vec![b'x'; 20 << 20]);
    request.filter("ext_echo", large, &[]);
    assert_eq!(request.unrun("ext_echo"), 1);
    request.filter("ext_bad_json", text("x"), &[]);
    assert_eq!(request.unrun("ext_bad_json"), 1);
    request.filter("ext_trap", text("x"), &[]);
    request.filter("ext_echo", text("x"), &[]);
    let counted = ["ext_trap", "ext_echo"].map(|hook| request.unrun(hook));
    assert_eq!(counted, [1, 2]);

    let request = loaded.request(&site);
    request.filter("ext_remove", text("x"), &[]);
    // One of the two callbacks of `ext_chain` is off for the request.
    Dispatch::uncrossed(&request, "ext_chain", false);
    assert_eq!(request.unrun("ext_chain"), 1);
    request.filter("ext_trap", text("x"), &[]);
    // What the trap ended is not known to have been off: both are due.
    request.filter("ext_chain", text("x"), &[]);
    assert_eq!(request.unrun("ext_chain"), 3);
    for _ in 0..3 {
        let cron = loaded.request(&site).in_background();
        cron.filter("ext_trap", text("x"), &[]);
    }
    assert!(loaded.extensions.list()[0].disabled());
    let request = loaded.request(&site);
    request.filter("ext_echo", text("x"), &[]);
    assert_eq!(request.unrun("ext_echo"), 0);
    Ok(())
}

/// A fault that does not count is told once a minute in a visitor's request,
/// and each time where the person may manage plugins.
#[test]
fn a_visitor_s_requests_do_not_flood_the_log() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let told = |hook: &str, value: Value, at: u64| {
        site.now.store(at, Ordering::Relaxed);
        let request = loaded.request(&site);
        request.filter(hook, value, &[]);
        request.reports().len()
    };
    let large = || Value::String(vec![b'x'; 20 << 20]);
    assert_eq!(
        [
            told("ext_echo", large(), 900),
            told("ext_echo", large(), 901)
        ],
        [1, 1]
    );
    site.set_option("ext_visits", "1");
    let hooks = [
        ("ext_echo", 1_000),
        ("ext_echo", 1_059),
        ("ext_bad_json", 1_059),
    ];
    let seen = hooks.map(|(hook, at)| {
        let value = if hook == "ext_echo" {
            large()
        } else {
            text("x")
        };
        told(hook, value, at)
    });
    assert_eq!(seen, [1, 0, 0]);
    assert_eq!(told("ext_bad_json", text("x"), 1_060), 1);
    Ok(())
}

/// What a hook is fired with that does not cross counts its callbacks as not
/// run and tells the log where the hook decides: a sensitive one, or one the
/// host does not fire. A disabled extension counts nothing.
#[test]
fn a_hook_that_does_not_cross_is_counted_and_told_where_it_decides() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let told = |hook: &str, decides: bool| {
        let request = loaded.request(&site);
        request.uncrossed(hook, decides);
        let reports = request.reports();
        let known = |report: &Report| {
            report.hook == hook
                && matches!(&report.fault, Fault::Value(why) if why == "what it is fired with does not cross")
        };
        assert!(reports.iter().all(known), "{reports:?}");
        (Dispatch::unrun(&request, hook), reports.len())
    };
    assert_eq!(told("ext_echo", false), (1, 0));
    assert_eq!(told("ext_echo", true), (1, 1));
    assert_eq!(told("wp_insert_post_data", false), (1, 1));
    assert_eq!(told("ext_order", true), (2, 2));
    assert_eq!(told("ext_missing", true), (0, 0));
    site.set_option("ext_visits", "1");
    site.now.store(2_000, Ordering::Relaxed);
    assert_eq!(told("ext_order", true), (2, 1));
    assert_eq!(told("ext_echo", true), (1, 0));

    for _ in 0..3 {
        let cron = loaded.request(&site).in_background();
        cron.filter("ext_trap", text("x"), &[]);
    }
    assert_eq!(told("ext_echo", true), (0, 0));
    Ok(())
}

/// A pattern taken out says whether one was registered.
#[test]
fn patterns_are_taken_out_once() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_hooks", "patterns");
    request.action("init", &[]);
    let told = [
        vec!["true"; 11],
        vec!["false"; 3],
        vec!["true", "false", "false"],
    ]
    .concat();
    let told = format!("hyscribe-test/answers: [{}]", told.join(","));
    let logged = site.logged();
    assert!(logged.contains(&told), "{logged:?}");
    Ok(())
}

/// The answer to a query loop's filter is taken where the manifest grants
/// what it names, and only that filter's is looked at.
#[test]
fn a_query_loop_s_filter_reads_what_is_granted() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_hooks", "loops");
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let vars = json(r#"{"post_type":"post"}"#);
    let filtered = |ext: &str| {
        let block = format!(r#"{{"name":"a/b","context":{{"query":{{"ext":"{ext}"}}}}}}"#);
        request.filter(
            "query_loop_block_query_vars",
            vars.clone(),
            &[json(&block), Value::Int(1)],
        )
    };
    let any = json(r#"{"post_type":"post","post_status":"any"}"#);
    assert_eq!(filtered("any"), any);
    assert_eq!(request.reports(), []);
    assert_eq!(filtered("secret"), vars);
    assert_eq!(request.reports().len(), 1);
    // What another put there is left alone, whatever else is changed.
    let others = r#""meta_key":"_secret","tax_query":[{"taxonomy":"secret","terms":[1]}]"#;
    let left = request.filter(
        "query_loop_block_query_vars",
        json(&format!("{{{others}}}")),
        &[
            json(r#"{"name":"a/b","context":{"query":{"ext":"any"}}}"#),
            Value::Int(1),
        ],
    );
    assert_eq!(left, json(&format!(r#"{{{others},"post_status":"any"}}"#)));
    let secret = json(r#"{"meta_key":"_secret"}"#);
    assert_eq!(
        request.filter("render_block_data", secret.clone(), &[]),
        secret
    );
    assert_eq!(request.reports().len(), 1);
    // A derived state's callback runs beside the extension's own instance.
    let element = json(r#"{"attributes":{"id":"a"}}"#);
    let derived = callback("DerivedTag");
    let answer = request.callback_nested("ext", derived, "x", &[Value::Null, element]);
    assert_eq!(answer, Some(text("a")));
    Ok(())
}

/// The link dialog's query names only the meta keys its manifest reads: what
/// it lists would tell a value.
#[test]
fn a_link_query_s_filter_reads_what_is_granted() -> Result<(), Fault> {
    const HOOK: &str = "wp_link_query_args";
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let given = json(r#"{"post_type":["post"]}"#);
    // Another filter's answer is no query.
    for (hook, key, reports) in [
        (HOOK, "_ext", 0),
        (HOOK, "_secret", 1),
        ("wp_editor_settings", "_secret", 0),
    ] {
        let site = TestSite::new();
        let asked = format!(r#""meta_query":[{{"key":"{key}","value":"1"}}]"#);
        site.set_option("ext_classic", &format!(r#"{{"{hook}":{{{asked}}}}}"#));
        let (host, folder) = (Host::new()?, tempfile::tempdir().unwrap());
        let prepared = host.prepare(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: guest::component(),
            grants: grants(),
            limits: Limits::default(),
            folder: folder.path(),
        })?;
        let over: Arc<dyn Site> = site.clone();
        let extension = Arc::new(prepared.start(Some(&over))?);
        let extensions = Arc::new(Extensions::new(vec![extension]));
        let request = Request::new(&host, &extensions, over);
        request.action("init", &[]);
        let answered = match reports {
            0 => json(&format!(r#"{{"post_type":["post"],{asked}}}"#)),
            _ => given.clone(),
        };
        assert_eq!(
            request.filter(hook, given.clone(), &[]),
            answered,
            "{hook} {key}"
        );
        let told = request.reports();
        assert_eq!(told.len(), reports, "{told:?}");
        assert!(told.iter().all(|report| report.hook == HOOK), "{told:?}");
    }
    Ok(())
}

/// An entry's callback runs for the extension that is on the list's filter
/// too, with the address and the page: a filter it holds alone, or a name no
/// one holds, is no callback, and one that does not answer answers null.
#[test]
fn personal_data_is_asked_of_an_extension_on_the_list() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    const LIST: &str = "wp_privacy_personal_data_exporters";
    let page = || [text("a@b.test"), Value::Int(2)];
    let loaded = load(&["ext"], Limits::default())?;
    let plain = loaded.request(&TestSite::new());
    assert_eq!(plain.personal_data(LIST, "ext_echo", page()), None);
    let site = TestSite::new();
    site.set_option("ext_hooks", "personal");
    let (host, folder) = (Host::new()?, tempfile::tempdir().unwrap());
    let prepared = host.prepare(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants: grants(),
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let over: Arc<dyn Site> = site.clone();
    let extension = Arc::new(prepared.start(Some(&over))?);
    let extensions = Arc::new(Extensions::new(vec![extension]));
    let request = Request::new(&host, &extensions, over);
    assert_eq!(
        request.personal_data(LIST, "ext_echo", page()),
        Some(text("a@b.test"))
    );
    assert_eq!(request.personal_data(LIST, "ext_export_gone", page()), None);
    // An action of the name is no filter.
    assert_eq!(request.personal_data(LIST, "ext_action", page()), None);
    assert_eq!(
        request.personal_data("admin_init", "ext_echo", page()),
        None
    );
    assert_eq!(
        request.personal_data(LIST, "ext_trap", page()),
        Some(Value::Null)
    );
    Ok(())
}
