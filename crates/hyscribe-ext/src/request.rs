// SPDX-License-Identifier: AGPL-3.0-or-later

//! One request's view of the active extensions: a fresh instance per
//! extension, made the first time a hook reaches it and dropped with the
//! request; each call bounded by its deadline and the extension's budget.
//! A theme has a second instance that renders its templates (ADR 0023),
//! as a component cannot be entered twice and a template's host calls fire
//! hooks the theme's callbacks answer; both share its budget.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use hyscribe_model::block_templates::{RegisteredPart, RegisteredTemplate};
use hyscribe_model::hooks::{
    BlockAssets, BlockPiece, ExtBlock, ExtWidget, RegisteredTaxonomy, Unrun,
};
use hyscribe_model::image_sizes::AddedSize;
use hyscribe_phpser::{Key, Value, rawurlencode};
use hyscribe_sqlcheck::clauses::CommentLimits;
use wasmtime::Store;
use wasmtime::component::{ComponentExportIndex, ComponentNamedList, Func, Lift, Lower};

use crate::calls::{self, CurrentScreen, registered_default};
use crate::clock::{Spent, Times};
use crate::depth;
use crate::extension::{Answered, Args, Done, Previous, Rendered};
use crate::extension::{BoxEvent, MAX_META_BOXES};
use crate::faults::{Counted, Kind};
use crate::host::{Lifecycle, Phase, State, begin, classify};
use crate::images::Used;
use crate::limits::{BACKGROUND, BACKGROUND_WALL, bounded};
use crate::long_calls::{Call, Pool, Post};
use crate::main_query::{
    Changed, MainQuery, POSTS_CLAUSES, POSTS_JOIN, POSTS_ORDERBY, POSTS_WHERE, PRE_GET_POSTS,
};
use crate::resolved::{self, Filtered, Resolved};
use crate::told::{answered, hears_update, told, updated_option, writes_update};
use crate::value::{
    Crossing, Lowered, TOO_LARGE, Uncrossed, lift, lower_all, restored, stored_all,
};
use crate::{
    AdminPage, BarNode, DashboardWidget, Extension, Extensions, Fault, Grants, HelpTab, Hook, Host,
    MetaBox, Route, Setting, Site, Taxonomy, TemplateFile,
};

/// A fault in a request, for the log and the Plugins screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The extension's slug.
    pub extension: String,
    /// The hook, shortcode, route or lifecycle call it happened on.
    pub hook: String,
    /// The callback, when one ran.
    pub callback: Option<u32>,
    /// What went wrong.
    pub fault: Fault,
}

/// What an extension answered a front end request with (`rewrite`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// `respond`: the status, the headers and the body.
    Sent(u16, Vec<(String, String)>, Vec<u8>),
    /// `redirect`: the location as given, the status, `X-Redirect-By` and
    /// whether the location is `https://` and a host of `[http]
    /// redirect_hosts` the site approved, which `wp_safe_redirect()`'s
    /// check of the site's host does not apply to.
    Redirect(String, u16, String, bool),
    /// `set-not-found`: the request carries on to the 404 page.
    NotFound,
    /// `wp-die` (SDK 0.8): the message markup, the title and the status.
    Died(String, String, u16),
    /// `files.serve` (SDK 0.9): the file's path within the uploads folder,
    /// the name it is saved under, its type, whether it is shown inline and
    /// the open file the host checked before answering success.
    File(String, String, Option<String>, bool, crate::Opened),
}

impl Answer {
    /// Whether it ends the request, as PHP's `exit` does.
    fn ends(&self) -> bool {
        !matches!(self, Answer::NotFound)
    }
}

/// A cookie an extension sets (`headers.set-cookie`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    /// Its name, one the manifest grants.
    pub name: String,
    /// Its value before it is encoded; an empty one clears the cookie.
    pub value: Vec<u8>,
    /// When it expires, 0 for the end of the browser's session.
    pub expires: i64,
    /// Whether a page's scripts may read it, as the manifest says.
    pub scripts: bool,
}

/// A header an extension sends with the request's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Header {
    /// `header( "$name: $value" )`.
    Named(String, String),
    /// `nocache_headers()`.
    Nocache,
}

/// What the extensions send with the request's answer, whatever it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sending {
    /// The cookies set, an extension's name once, the last it set.
    pub cookies: Vec<Cookie>,
    /// The headers, in the order sent.
    pub headers: Vec<Header>,
    /// Whether an extension read a cookie, a request header or the client's
    /// address, or set a cookie: no shared cache may keep the answer.
    pub personal: bool,
}

/// An entry of an array a filter answered ([`Request::credited`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Credited {
    /// Its key, none for a number, as a list's.
    pub name: Option<Vec<u8>>,
    /// Its value as text.
    pub value: Vec<u8>,
    /// The extension whose callback set it last, none for core's.
    pub by: Option<usize>,
}

/// The entries of `value` that hold text or a number.
fn entries(value: &Value) -> impl Iterator<Item = (Option<Vec<u8>>, Vec<u8>)> {
    let entries = value.as_array().unwrap_or_default().iter();
    entries.filter_map(|(key, value)| {
        let name = match key {
            Key::String(name) => Some(name.clone()),
            Key::Int(_) => None,
        };
        let text = matches!(value, Value::String(_) | Value::Int(_));
        text.then(|| (name, value.to_php_string()))
    })
}

/// The referrer policies an extension sends: none tells another site more
/// than the host's own, `strict-origin-when-cross-origin`.
const REFERRER: [&str; 4] = [
    "no-referrer",
    "same-origin",
    "strict-origin",
    "strict-origin-when-cross-origin",
];

/// Whether `policy` is a referrer policy an extension may send.
pub fn strict_referrer(policy: &str) -> bool {
    REFERRER
        .iter()
        .any(|known| known.eq_ignore_ascii_case(policy))
}

/// What one extension may send with an answer: cookies, bytes of one as
/// sent, bytes of them all, and headers.
const MAX_COOKIES: usize = 16;
const MAX_COOKIE: usize = 4096;
const MAX_COOKIE_BYTES: usize = 8192;
const MAX_SENT: usize = 32;
const MAX_HEADER: usize = 1024;

/// The bytes of cookies and headers all the extensions send with an answer:
/// with core's own, within the 16 KiB a server in front often takes.
const MAX_ANSWER: usize = 12_288;
/// What a cookie's line adds to its name and value, or the bytes of
/// `nocache_headers()`.
const LINE: usize = 128;
const FULL: &str = "the extensions send at most 12288 bytes of cookies and headers";

/// The bytes of `cookie`'s name and value as sent.
fn size(cookie: &Cookie) -> usize {
    cookie.name.len() + 1 + rawurlencode(&cookie.value).len()
}

/// Whether an answer with `cookies` and `headers` is within [`MAX_ANSWER`].
fn fits<'a>(
    cookies: impl Iterator<Item = &'a Cookie>,
    headers: impl Iterator<Item = &'a Header>,
) -> bool {
    let cookies = cookies.map(|cookie| size(cookie) + LINE);
    let headers = headers.map(|header| match header {
        Header::Named(name, value) => name.len() + value.len() + ": \r\n".len(),
        Header::Nocache => LINE,
    });
    cookies.chain(headers).sum::<usize>() <= MAX_ANSWER
}

/// An instance made in the request, and the export it calls.
type Instance = Option<(Store<State>, Func)>;

/// What an extension spent of its budget in the request, and whether a
/// fault stopped it, across its instances.
#[derive(Clone, Default)]
struct Ledger {
    spent: Spent,
    stopped: bool,
}

/// A call's answer, or what stopped it, with its kind when it counts.
type Outcome<R> = Result<R, (Option<Kind>, Fault)>;

/// What a callback was registered as, to honour its removal.
#[derive(Clone, Copy)]
pub(crate) enum Registered<'a> {
    Hook(&'a Hook),
    Action(&'a Hook),
    Endpoint(bool),
    Shortcode(&'a str),
    Other,
}

/// What a block's render callback asked to have rendered.
#[derive(Default)]
pub(crate) struct Composed {
    /// The extension's place.
    pub(crate) ext: usize,
    pub(crate) pieces: Vec<BlockPiece>,
    /// The bytes the pieces crossed with.
    pub(crate) weight: usize,
}

/// How a callback's call ended.
pub(crate) enum Called {
    Answered(Value),
    /// It was not due (removed, its extension disabled or running already) or
    /// ended with an error of its own.
    Nothing,
    /// It was due and did not run to its end: its extension was stopped in
    /// the request, or a trap, a limit or a value that does not cross.
    Unrun,
}

impl Called {
    pub(crate) fn answer(self) -> Option<Value> {
        match self {
            Called::Answered(answer) => Some(answer),
            Called::Nothing | Called::Unrun => None,
        }
    }
}

/// The filters of a query of comments on which `comments.add-where` answers.
pub(crate) const COMMENT_CLAUSES: [&str; 2] = ["comments_clauses", "comment_feed_where"];

fn rest_query(hook: &str) -> bool {
    hook.starts_with("rest_") && hook.ends_with("_query")
}

/// How a chain's answers carry: `apply_filters()` takes each callback's
/// answer, `do_action()` none, and an action that prints prints the
/// strings answered. A step of a chain an extension fired takes the
/// answers of callbacks added as filters, as the host cannot tell which of
/// the two the extension runs, or prints what those added as actions answer.
#[derive(Clone, Copy)]
pub(crate) enum Fired {
    Filter,
    Action,
    Print,
    Step,
    PrintStep,
}

/// Option actions count only for readers, even on a hook shared by all options.
#[derive(Default)]
struct ActionCount {
    shared: u32,
    readers: BTreeMap<usize, u32>,
}

/// The request's state, which the stores reach through a weak reference.
pub(crate) struct Shared {
    engine: wasmtime::Engine,
    long_calls: Pool,
    post: OnceLock<Post>,
    pub(crate) extensions: Arc<Extensions>,
    site: Arc<dyn Site>,
    me: Weak<Shared>,
    /// Each extension's instance for its callbacks.
    slots: Vec<Mutex<Instance>>,
    /// A theme's instance for `render`.
    renders: Vec<Mutex<Instance>>,
    /// Each extension's instance for its `update_count_callback`, which
    /// runs while the extension's own is in the host call that counts.
    counters: Vec<Mutex<Instance>>,
    /// Each extension's further instances for a shortcode that
    /// `do_shortcode()` runs while its own is in the host call that expands:
    /// one for each level of nesting past the first.
    nested: Vec<Vec<Mutex<Instance>>>,
    /// The count callback running: its extension, taxonomy and the term
    /// taxonomy IDs it was handed, which are all it may count.
    counting: Mutex<Option<Counting>>,
    ledgers: Vec<Mutex<Ledger>>,
    /// What each extension's image edits used, by its place, across its
    /// instances.
    edits: Mutex<BTreeMap<usize, Used>>,
    /// The hooks running, outermost first, and whether the host fired each
    /// rather than an extension.
    current: Mutex<Vec<(String, bool)>>,
    did: Mutex<BTreeMap<String, ActionCount>>,
    reports: Mutex<Vec<Report>>,
    /// `wp_unique_id()`'s count.
    unique: Mutex<u64>,
    /// What each block type enqueues, registered when first asked.
    block_assets: Mutex<BTreeMap<String, BlockAssets>>,
    /// The extensions whose blocks' render callbacks are running, the
    /// innermost last, with what each asked to have rendered.
    pub(crate) composing: Mutex<Vec<Composed>>,
    /// What the last render callback that ended asked for.
    pieces: Mutex<Vec<BlockPiece>>,
    /// The query vars `get_query_var()` answers.
    vars: Mutex<BTreeMap<String, String>>,
    /// What an extension answered the request with.
    answer: Mutex<Option<Answer>>,
    /// The cookies and headers to send with the answer, each with its
    /// extension's place, and [`Sending::personal`].
    cookies: Mutex<Vec<(usize, Cookie)>>,
    headers: Mutex<Vec<(usize, Header)>>,
    personal: AtomicBool,
    /// Core's callbacks (hook, function, priority) an extension took off.
    core_removed: Mutex<BTreeSet<(String, String, i32)>>,
    /// Whether a `post-content` call is rendering a post.
    rendering: AtomicBool,
    /// `$wp_settings_errors`: each extension's own entries, by its place.
    settings_errors: Mutex<Vec<(usize, SettingsError)>>,
    returned: Mutex<ReturnedErrors>,
    /// What the extensions' `add_meta_boxes` callbacks added and removed.
    box_events: Mutex<Vec<(usize, BoxEvent)>>,
    /// The privacy policy texts the extensions suggest (SDK 0.10).
    policies: Mutex<Vec<(String, String)>>,
    /// The Help panel of the extension page being loaded (SDK 0.10).
    help: Mutex<Help>,
    /// `$current_screen`, once `admin.php` has set it (SDK 0.10).
    screen: Mutex<Option<CurrentScreen>>,
    /// The meta boxes the editor of the request prints, as resolved.
    boxes_resolved: Mutex<Vec<(usize, MetaBox)>>,
    /// The post type whose editor's meta box fields the request saves, which
    /// only an extension with boxes there reads.
    boxes_saving: Mutex<Option<String>>,
    /// The main query while its hooks run (ADR 0033).
    pub(crate) main_query: Mutex<Option<MainQuery>>,
    /// What the filter of a query of comments leaves out while it runs.
    pub(crate) comment_limits: Mutex<CommentLimits>,
    /// The conditions the main queries of the request took so far.
    main_conditions: Arc<AtomicUsize>,
    /// The place of each extension `current_user_can()` answered yes.
    allowed: Mutex<BTreeSet<usize>>,
    /// The place of each extension that checked a nonce the request sent,
    /// with the user whose it was.
    vouched: Mutex<BTreeSet<(usize, u64)>>,
    /// The place of each extension that already had a longer call admitted in
    /// this request.
    lengthened: Mutex<BTreeSet<usize>>,
    /// The place of the extension that answers an `admin_action_` now, whose
    /// checks alone let it write.
    acting: Mutex<Option<usize>>,
    /// The bytes the extensions wrote to their kept files in this request.
    written: Mutex<u64>,
    /// The bytes read of files being uploaded.
    handled: Mutex<u64>,
    /// The account the request created and the place of the extension that
    /// did, which alone may start its session.
    account: Mutex<Option<(usize, u64)>>,
    /// The accounts the request tried to create.
    tries: AtomicU32,
    /// Whether the request is a cron event, which an extension granted
    /// `[hooks] background` runs in the background envelope.
    background: AtomicBool,
    /// Whether a call refused by [`depth::enter`] was reported already.
    too_deep: AtomicBool,
    /// The callbacks due on each hook that did not run to their end.
    unrun: Mutex<BTreeMap<String, u64>>,
    /// The registrations' arguments past their filters, once asked.
    filtered: OnceLock<Filtered>,
    /// [`Shared::resolved`] over the extensions at these places.
    resolved: Mutex<Option<(Vec<usize>, Arc<Resolved>)>>,
}

/// The Help panel of the extension page being loaded: whose it is, its tabs
/// as `add_help_tab()` set them, and the sidebar.
#[derive(Default)]
struct Help {
    page: Option<usize>,
    tabs: Vec<HelpTab>,
    sidebar: Option<String>,
}

/// An `add_settings_error()` entry: the setting, the code, the message and
/// the type.
pub(crate) type SettingsError = (String, String, String, String);

/// Notices from `options.php` are separate from the quota for errors
/// the extension itself adds on this request.
#[derive(Default)]
struct ReturnedErrors {
    owner: Option<usize>,
    errors: Vec<SettingsError>,
    read: bool,
}

/// The most bytes one request may write to the files its extensions keep.
const MAX_WRITTEN: u64 = 16 << 20;

/// The most bytes the extensions of one request may read of the files being
/// uploaded.
pub(crate) const MAX_HANDLED: u64 = 64 << 20;

/// The most entries of `$wp_settings_errors` one extension adds in a
/// request, and the bytes of a message.
const MAX_SETTINGS_ERRORS: usize = 32;
const MAX_SETTINGS_MESSAGE: usize = 4096;

/// The most tabs of a Help panel an extension sets.
const MAX_HELP_TABS: usize = 16;

/// The most privacy policy texts a request takes.
const MAX_POLICIES: usize = 64;

/// The most bytes a dashboard widget, or a section or field of a core
/// Settings screen, prints.
const MAX_OUTPUT: usize = 256 << 10;

/// The most errors of extensions' own a request keeps, and the bytes of each.
const MAX_ERRORS: usize = 256;
const MAX_ERROR: usize = 4096;

/// The accounts a request may try to create: a name taken is tried again
/// with another, as WooCommerce tries one it makes.
const MAX_TRIES: u32 = 10;

/// The filter core fires with the capabilities a check asks for.
const MAP_META_CAP: &str = "map_meta_cap";

/// The filter core fires with what a user is allowed at every check.
pub(crate) const USER_HAS_CAP: &str = "user_has_cap";

/// The filters of where an upload goes and what it is named (SDK 0.8's
/// `[uploads] folders`), whose answers each extension's folders bound.
const UPLOAD_DIR: &str = "upload_dir";
const UNIQUE_FILENAME: &str = "wp_unique_filename";
/// The filters of a query's arguments, whose answers keep to what the
/// extension may read.
const QUERY_ARGS: [&str; 2] = ["query_loop_block_query_vars", "wp_link_query_args"];

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A `post-content` call rendering, until it is dropped.
pub(crate) struct Rendering<'a>(&'a AtomicBool);

impl Drop for Rendering<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// What a request is for, as an extension's page template is taken: the
/// post type and the taxonomy the template loader's request is of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Queried {
    /// The post type of a singular request or of a post type's archive.
    pub post_type: Option<String>,
    /// The taxonomy of a term's archive.
    pub taxonomy: Option<String>,
    /// The ID of the published page a singular request is of.
    pub page: Option<u64>,
    /// The raw value of each option [`Request::page_options`] named, as
    /// the request read it; an option that is not set is left out.
    pub options: BTreeMap<String, Vec<u8>>,
}

/// An extension's page template that `template_include` named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Included {
    /// The extension's place.
    pub ext: usize,
    /// The callback that prints the template.
    pub callback: u32,
    /// The template's file in the package.
    pub file: String,
}

/// An `update_count_callback` running: the extension, the taxonomy and the
/// term taxonomy IDs it was handed.
pub(crate) type Counting = (usize, String, Vec<u64>);

/// How many instances of an extension run its shortcodes inside one another,
/// past the first: the levels of `do_shortcode()` in a shortcode's callback.
const NESTED_SHORTCODES: usize = 3;

/// The active extensions in one request.
pub struct Request(pub(crate) Arc<Shared>);

impl Request {
    /// A request on `site`; no instance is made until a hook reaches one.
    pub fn new(host: &Host, extensions: &Arc<Extensions>, site: Arc<dyn Site>) -> Request {
        let each = || extensions.list.iter().map(|_| Mutex::default()).collect();
        let request = Request(Arc::new_cyclic(|me| Shared {
            engine: host.engine.clone(),
            long_calls: host.long_calls.clone(),
            post: OnceLock::new(),
            extensions: extensions.clone(),
            site,
            me: me.clone(),
            slots: each(),
            renders: each(),
            counters: each(),
            nested: (0..NESTED_SHORTCODES).map(|_| each()).collect(),
            counting: Mutex::default(),
            ledgers: extensions.list.iter().map(|_| Mutex::default()).collect(),
            edits: Mutex::default(),
            current: Mutex::default(),
            did: Mutex::default(),
            reports: Mutex::default(),
            unique: Mutex::default(),
            block_assets: Mutex::default(),
            composing: Mutex::default(),
            pieces: Mutex::default(),
            vars: Mutex::default(),
            answer: Mutex::default(),
            cookies: Mutex::default(),
            headers: Mutex::default(),
            personal: AtomicBool::new(false),
            core_removed: Mutex::default(),
            rendering: AtomicBool::new(false),
            settings_errors: Mutex::default(),
            returned: Mutex::default(),
            box_events: Mutex::default(),
            policies: Mutex::default(),
            help: Mutex::default(),
            screen: Mutex::default(),
            boxes_saving: Mutex::default(),
            boxes_resolved: Mutex::default(),
            main_query: Mutex::default(),
            comment_limits: Mutex::default(),
            main_conditions: Arc::default(),
            allowed: Mutex::default(),
            vouched: Mutex::default(),
            lengthened: Mutex::default(),
            acting: Mutex::default(),
            written: Mutex::default(),
            handled: Mutex::default(),
            account: Mutex::default(),
            tries: AtomicU32::new(0),
            background: AtomicBool::new(false),
            too_deep: AtomicBool::new(false),
            unrun: Mutex::default(),
            filtered: OnceLock::new(),
            resolved: Mutex::default(),
        }));
        request.0.filter_registrations();
        request
    }

    /// The front controller accepted a form POST to the site.
    pub fn front_post(&self) {
        self.0.post.get_or_init(|| Post::Form);
    }

    /// The Ajax dispatcher selected this plugin action.
    pub fn ajax_action(&self, hook: &str) {
        self.0.post.get_or_init(|| Post::Ajax(hook.to_owned()));
    }

    /// Makes this request a cron event's: an extension granted `[limits]
    /// background` runs in [`crate::limits::BACKGROUND`] instead of its
    /// page limits (ADR 0022). Only the cron runner calls it, so a request
    /// that answers a visitor never has the envelope.
    pub fn in_background(self) -> Request {
        self.0.background.store(true, Ordering::Relaxed);
        self
    }

    /// The place of the extension `slug` in the request's set.
    pub fn index(&self, slug: &str) -> Option<usize> {
        let list = self.0.extensions.list.iter();
        list.into_iter()
            .position(|extension| *extension.slug == *slug)
    }

    /// Whether the extension `slug` is in the request and its manifest names
    /// the option `name` among its own.
    pub fn owns_option(&self, slug: &str, name: &str) -> bool {
        let grants = self.index(slug).and_then(|ext| self.grants(ext));
        grants.is_some_and(|grants| grants.owns_option(name))
    }

    /// The callback `callback` of the extension `slug`, which it handed the
    /// host by number (a Customizer setting's `sanitize_callback`, ADR 0037),
    /// run with `args` as a call of `hook`: its answer, None when the
    /// extension is not in the request, was not called or did not answer.
    pub fn callback(&self, slug: &str, callback: u32, hook: &str, args: &[Value]) -> Option<Value> {
        let ext = self.index(slug)?;
        self.0.call(ext, callback, hook, args, Registered::Other)
    }

    /// [`Request::callback`] in a further instance while the extension's own
    /// is running, as markup a callback asked the host for is processed.
    pub fn callback_nested(
        &self,
        slug: &str,
        callback: u32,
        hook: &str,
        args: &[Value],
    ) -> Option<Value> {
        let ext = self.index(slug)?;
        let called = self
            .0
            .call_nested((ext, callback), hook, args, Registered::Other);
        called.answer()
    }

    /// Whether any extension has a callback on `hook`, or one whose `init`
    /// failed remembers `hook`: the host's own lookup, no crossing.
    pub fn attached(&self, hook: &str) -> bool {
        hook == MAP_META_CAP && self.0.maps_caps()
            || self.0.extensions.chains.contains_key(hook)
            || self.0.extensions.failed_has(hook)
    }

    /// How many callbacks on `hook` were due so far and did not run to their
    /// end.
    pub fn unrun(&self, hook: &str) -> u64 {
        lock(&self.0.unrun).get(hook).copied().unwrap_or_default()
    }

    /// `apply_filters( $hook, $value, ...$args )` over the extensions'
    /// callbacks. A callback that faults leaves the value as it was.
    pub fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let value = match hook {
            MAP_META_CAP => self.0.meta_caps(value),
            _ => value,
        };
        let mut all = vec![value];
        all.extend_from_slice(args);
        self.0
            .fire(hook, self.0.chain(hook), &mut all, Fired::Filter);
        self.0.count_failed(hook, args.first());
        all.swap_remove(0)
    }

    /// What `run` answers, and the code and message of each settings error of
    /// type `error` added while it ran, which the request does not keep.
    pub fn keeping_settings_errors<R>(
        &self,
        run: impl FnOnce() -> R,
    ) -> (R, Vec<(String, String)>) {
        let kept = lock(&self.0.settings_errors).len();
        let answer = run();
        let added = lock(&self.0.settings_errors).split_off(kept);
        let errors = added.into_iter().filter(|(_, error)| error.3 == "error");
        let errors = errors.map(|(_, (_, code, message, _))| (code, message));
        (answer, errors.collect())
    }

    /// [`Request::filter`] of a filter core has callbacks on: before the
    /// callbacks of each priority, `core( Some( $priority ), $value )` runs
    /// core's up to it, then `core( None, $value )` the rest; when core's
    /// callbacks `halt()`, no callback after them runs.
    pub fn filtering(
        &self,
        hook: &str,
        mut value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let at = |entry: &(usize, usize)| self.0.extensions.hook(*entry).map(|h| h.priority);
        for entries in self.0.chain(hook).chunk_by(|a, b| at(a) == at(b)) {
            let priority = entries.first().and_then(at).unwrap_or_default();
            value = core(Some(priority), value);
            if hyscribe_model::hooks::halted() {
                break;
            }
            let mut all = vec![value];
            all.extend_from_slice(args);
            self.0.fire(hook, entries, &mut all, Fired::Filter);
            value = all.swap_remove(0);
        }
        self.0.count_failed(hook, args.first());
        core(None, value)
    }

    /// `do_action( $hook, ...$args )` over the extensions' callbacks.
    pub fn action(&self, hook: &str, args: &[Value]) {
        self.0.count_action(hook, args);
        self.0
            .fire(hook, self.0.chain(hook), &mut args.to_vec(), Fired::Action);
        self.0.count_failed(hook, None);
    }

    /// [`Request::action`] of an action core has callbacks on: before the
    /// callbacks of each priority, `core( Some( $priority ) )` runs core's
    /// up to it, then `core( None )` the rest.
    pub fn acting(&self, hook: &str, args: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        self.0.count_action(hook, args);
        let at = |entry: &(usize, usize)| self.0.extensions.hook(*entry).map(|h| h.priority);
        for entries in self.0.chain(hook).chunk_by(|a, b| at(a) == at(b)) {
            let priority = entries.first().and_then(at).unwrap_or_default();
            core(Some(priority));
            let mut given = args.to_vec();
            self.0.fire(hook, entries, &mut given, Fired::Action);
        }
        self.0.count_failed(hook, None);
        core(None);
    }

    /// [`Request::action`] of an action that prints: before the callbacks
    /// of each priority, `core( Some( $priority ) )` prints core's up to
    /// it, then `core( None )` the rest; a callback prints the string it
    /// answers. What all print, in order.
    pub fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        self.0.count_action(hook, args);
        let at = |entry: &(usize, usize)| self.0.extensions.hook(*entry).map(|h| h.priority);
        let mut printed = Vec::new();
        for entries in self.0.chain(hook).chunk_by(|a, b| at(a) == at(b)) {
            let priority = entries.first().and_then(at);
            printed.extend(
                priority
                    .map(|priority| core(Some(priority)))
                    .unwrap_or_default(),
            );
            let mut given = args.to_vec();
            printed.extend(self.0.fire(hook, entries, &mut given, Fired::Print));
        }
        self.0.count_failed(hook, None);
        printed.extend(core(None));
        printed
    }

    /// `do_shortcode_tag()` for a tag an extension added, the last to add
    /// it answering: `( $atts, $content, $tag )`.
    pub fn shortcode(&self, tag: &str, atts: Value, content: Value) -> Option<Value> {
        let list = self.0.extensions.list.iter().enumerate().rev();
        let (ext, callback) = list.into_iter().find_map(|(ext, extension)| {
            let added = extension.registered.shortcodes.iter().rev();
            added
                .into_iter()
                .find(|(added, _)| added == tag)
                .map(|&(_, callback)| (ext, callback))
        })?;
        let args = [atts, content, Value::String(tag.into())];
        let target = Registered::Shortcode(tag);
        self.0
            .call_nested((ext, callback), tag, &args, target)
            .answer()
    }

    /// The shortcode tags of the extensions that are not disabled, in load
    /// order then as added, each once, but those an extension removed for
    /// the request.
    pub fn shortcode_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = Vec::new();
        let list = self.0.extensions.list.iter().enumerate();
        for (ext, extension) in list.filter(|(_, extension)| !extension.disabled()) {
            let removed = self.0.removed_shortcodes(ext);
            for (tag, _) in extension.shortcodes() {
                if !removed.contains(tag) && !tags.contains(tag) {
                    tags.push(tag.clone());
                }
            }
        }
        tags
    }

    /// A block's `render_callback`: `( $attributes, $content, $block )`.
    pub fn block(&self, ext: usize, block: usize, args: [Value; 3]) -> Option<Value> {
        let extension = self.0.extensions.list.get(ext)?;
        let registered = extension.registered.blocks.get(block)?;
        let render = registered.render?;
        lock(&self.0.composing).push(Composed {
            ext,
            ..Composed::default()
        });
        let answer = self
            .0
            .call_nested((ext, render), &registered.path, &args, Registered::Other)
            .answer();
        let composed = lock(&self.0.composing).pop();
        // A callback that failed prints nothing.
        let composed = composed.filter(|_| answer.is_some());
        *lock(&self.0.pieces) = composed.map(|c| c.pieces).unwrap_or_default();
        answer
    }

    /// The REST routes of the request's extensions, but a disabled one's:
    /// each with its extension's place and its own, in load order, then
    /// in the order registered.
    pub fn routes(&self) -> Vec<((usize, usize), Route)> {
        let list = self.0.extensions.list.iter().enumerate();
        let running = list.filter(|(_, extension)| !extension.disabled());
        let routes = running.flat_map(|(ext, extension)| {
            let each = extension.routes().iter().enumerate();
            each.map(move |(n, route)| ((ext, n), route.clone()))
        });
        routes.collect()
    }

    /// The rules, post types and taxonomies of the request's extensions,
    /// but a disabled one's, in load order, then in the order registered, a
    /// name of a type or taxonomy once.
    pub fn rewritten(&self) -> Vec<crate::Rewritten> {
        self.0.resolved().list.clone()
    }

    /// Core's taxonomies and the registered types linked to them, in the
    /// order linked, which a type registered again leaves its place for.
    pub fn core_links(&self) -> Vec<(String, String)> {
        self.0.resolved().core_links.clone()
    }

    /// The post types the request's extensions registered, with their
    /// arguments, but a disabled one's.
    pub fn post_types(&self) -> Vec<(String, Value)> {
        let resolved = self.0.resolved();
        let types = resolved.post_types();
        types
            .map(|(name, args)| (name.clone(), args.clone()))
            .collect()
    }

    /// The post types the request's extensions registered, each with the
    /// taxonomies registered for it and the post statuses any registered,
    /// as their posts' writes read them; a disabled extension's left out.
    pub fn own_types(&self) -> Vec<crate::OwnType> {
        let resolved = self.0.resolved();
        let statuses = self.0.statuses();
        let types = resolved.post_types();
        types
            .filter_map(|(name, _)| resolved.own_type(name, statuses.clone()))
            .collect()
    }

    /// Whether a running extension registered the post status `name`.
    pub fn post_status_registered(&self, name: &str) -> bool {
        self.0.statuses().iter().any(|status| status.name == name)
    }

    /// The taxonomies the request's extensions registered, but a disabled
    /// one's.
    pub fn taxonomies(&self) -> Vec<Taxonomy> {
        self.0.resolved().taxonomies().cloned().collect()
    }

    /// The post meta keys the request's extensions registered, but a
    /// disabled one's, in load order.
    pub fn post_meta_keys(&self) -> Vec<crate::MetaKey> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        running
            .flat_map(|e| e.meta().iter().cloned())
            .filter(|key| key.kind == crate::ObjectKind::Post)
            .collect()
    }

    /// The user meta keys the request's extensions registered, but a
    /// disabled one's, in load order. A key the extension holds no
    /// `[users] meta` grant for, which includes every key core keeps secret,
    /// is left out.
    pub fn user_meta_keys(&self) -> Vec<crate::MetaKey> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        running
            .flat_map(|e| {
                let users = e
                    .meta()
                    .iter()
                    .filter(|key| key.kind == crate::ObjectKind::User);
                let granted = users.filter(|key| e.grants.user_meta(&key.key).is_ok());
                granted.cloned().collect::<Vec<_>>()
            })
            .collect()
    }

    /// The image sizes the request's extensions added, but a disabled
    /// one's, in load order.
    pub fn image_sizes(&self) -> Vec<AddedSize> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        running
            .flat_map(|e| e.image_sizes().iter().cloned())
            .collect()
    }

    /// The block templates the request's extensions registered, but a
    /// disabled one's, in load order: a name registered again is left out,
    /// as PHP's registry refuses it.
    pub fn block_templates(&self) -> Vec<RegisteredTemplate> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        let mut all: Vec<RegisteredTemplate> = Vec::new();
        for template in running.flat_map(|e| e.block_templates()) {
            if !all.iter().any(|known| known.name() == template.name()) {
                all.push(template.clone());
            }
        }
        all
    }

    /// The block template parts the request's extensions registered, but a
    /// disabled one's, in load order: one of a name registered again is
    /// left out.
    pub fn block_template_parts(&self) -> Vec<RegisteredPart> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        let mut all: Vec<RegisteredPart> = Vec::new();
        for part in running.flat_map(|e| e.block_template_parts()) {
            if !all.iter().any(|known| known.name() == part.name()) {
                all.push(part.clone());
            }
        }
        all
    }

    /// Whether a running extension registered a template part of `theme`,
    /// without copying the parts.
    pub fn registers_parts_of(&self, theme: &[u8]) -> bool {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        let mut parts = running.flat_map(|e| e.block_template_parts());
        parts.any(|part| part.theme().as_bytes() == theme)
    }

    /// The query vars the request's extensions added, but a disabled one's.
    pub fn query_vars(&self) -> Vec<String> {
        let running = self.0.extensions.list.iter().filter(|e| !e.disabled());
        running
            .flat_map(|e| e.query_vars().iter().cloned())
            .collect()
    }

    /// The request's query vars, which `get_query_var()` answers.
    pub fn set_query_vars(&self, vars: BTreeMap<String, String>) {
        *lock(&self.0.vars) = vars;
    }

    /// [`Request::action`] of the callbacks whose priority is from `from`
    /// to `to`, for an action core's own callbacks run amid; the part
    /// from `i32::MIN` counts it as done.
    pub fn action_between(&self, hook: &str, args: &[Value], (from, to): (i32, i32)) {
        if from == i32::MIN {
            self.0.count_action(hook, args);
            self.0.count_failed(hook, None);
        }
        let entries = self.between(hook, (from, to));
        self.0
            .fire(hook, &entries, &mut args.to_vec(), Fired::Action);
    }

    fn between(&self, hook: &str, (from, to): (i32, i32)) -> Vec<(usize, usize)> {
        let within = |entry: &&(usize, usize)| {
            let priority = self.0.extensions.hook(**entry).map(|h| h.priority);
            priority.is_some_and(|p| (from..=to).contains(&p))
        };
        self.0.chain(hook).iter().filter(within).copied().collect()
    }

    /// Whether to prepare query vars and clauses for the main query.
    pub fn has_main_query_hooks(&self) -> bool {
        let hooks = [
            PRE_GET_POSTS,
            POSTS_WHERE,
            POSTS_JOIN,
            POSTS_ORDERBY,
            POSTS_CLAUSES,
        ];
        hooks.iter().any(|hook| self.attached(hook))
    }

    /// The main query of a front end request, its `vars` as
    /// `WP_Query::parse_query()` leaves them and the conditional tags in
    /// `flags` true, through `pre_get_posts` and the clause filters (ADR
    /// 0033): what they changed. Nothing fires when no extension has a
    /// callback on one.
    pub fn main_query(&self, vars: BTreeMap<String, Value>, flags: BTreeSet<String>) -> Changed {
        if !self.has_main_query_hooks() {
            return Changed::default();
        }
        *lock(&self.0.main_query) =
            Some(MainQuery::new(vars, flags, self.0.main_conditions.clone()));
        let argument = || {
            let main = lock(&self.0.main_query);
            main.as_ref().map_or(Value::Null, MainQuery::argument)
        };
        self.action(PRE_GET_POSTS, &[argument()]);
        for hook in [POSTS_WHERE, POSTS_JOIN, POSTS_ORDERBY] {
            self.filter(hook, Value::String(Vec::new()), &[argument()]);
        }
        self.filter(POSTS_CLAUSES, MainQuery::clause_texts(), &[argument()]);
        let main = lock(&self.0.main_query).take().unwrap_or_default();
        let (changed, refused) = main.changed();
        if let Some((ext, why)) = refused {
            let slug = self.0.extensions.list.get(ext).map(|e| e.slug.to_string());
            lock(&self.0.reports).push(Report {
                extension: slug.unwrap_or_default(),
                hook: POSTS_CLAUSES.into(),
                callback: None,
                fault: Fault::Guest(format!("its clauses: {why}")),
            });
        }
        changed
    }

    /// What `hook`, a filter of [`COMMENT_CLAUSES`], leaves out of the query
    /// of comments of `args`: everything where a callback did not run to its
    /// end, as it may be the one that keeps a comment from the visitor.
    pub fn comment_limits(&self, hook: &str, args: &Value) -> CommentLimits {
        let before = self.unrun(hook);
        // An action's filter within another's keeps its own.
        let held = std::mem::take(&mut *lock(&self.0.comment_limits));
        let value = match hook {
            "comments_clauses" => {
                let keys = ["fields", "join", "where", "orderby", "limits", "groupby"];
                let clause = |key: &str| (Key::String(key.into()), Value::String(Vec::new()));
                Value::Array(keys.map(clause).to_vec())
            }
            _ => Value::String(Vec::new()),
        };
        self.filter(hook, value, std::slice::from_ref(args));
        let limits = std::mem::replace(&mut *lock(&self.0.comment_limits), held);
        match self.unrun(hook) == before {
            true => limits,
            false => CommentLimits::nothing(),
        }
    }

    /// What an extension answered the request with so far, taken.
    pub fn answer(&self) -> Option<Answer> {
        lock(&self.0.answer).take()
    }

    /// What the extensions send with the request's answer.
    pub fn sending(&self) -> Sending {
        let cookies = lock(&self.0.cookies);
        let headers = lock(&self.0.headers);
        Sending {
            cookies: cookies.iter().map(|(_, cookie)| cookie.clone()).collect(),
            headers: headers.iter().map(|(_, header)| header.clone()).collect(),
            personal: self.0.personal.load(Ordering::Relaxed),
        }
    }

    /// Sends the header the extension at `ext` gave a filter, when its own
    /// grants let it.
    pub fn send_filtered(&self, ext: usize, name: &str, value: &str) {
        if self.grants(ext).is_some_and(|grants| grants.sends(name)) {
            // One past the limits is dropped, as one not granted is.
            let _ = self.0.send(ext, name, value);
        }
    }

    /// `apply_filters( $hook, $value )` of an array of headers or names,
    /// each entry answered with the extension that set it: a callback is
    /// credited with those not there before it, as they are.
    pub fn credited(&self, hook: &str, mut value: Value) -> Vec<Credited> {
        let mut all: Vec<Credited> = entries(&value)
            .map(|(name, value)| Credited {
                name,
                value,
                by: None,
            })
            .collect();
        for &entry in self.0.chain(hook) {
            let mut given = [value];
            self.0.fire(hook, &[entry], &mut given, Fired::Filter);
            let [answer] = given;
            value = answer;
            let mut before: BTreeMap<_, VecDeque<Option<usize>>> = BTreeMap::new();
            for old in all {
                let same = before.entry((old.name, old.value)).or_default();
                same.push_back(old.by);
            }
            let after = entries(&value).map(|entry_of| {
                let was = before.get_mut(&entry_of).and_then(VecDeque::pop_front);
                let (name, value) = entry_of;
                let by = was.unwrap_or(Some(entry.0));
                Credited { name, value, by }
            });
            all = after.collect();
        }
        all
    }

    /// Whether the host checks WooCommerce's REST API keys: an extension
    /// that is not disabled is granted them (`[rest] api_keys`).
    pub fn api_keys(&self) -> bool {
        let list = self.0.extensions.list.iter();
        list.filter(|extension| !extension.disabled())
            .any(|extension| extension.grants.checks_api_keys())
    }

    /// The grants of the extension at `ext`.
    pub fn grants(&self, ext: usize) -> Option<&Grants> {
        let extension = self.0.extensions.list.get(ext);
        extension.map(|extension| &*extension.grants)
    }

    /// The callback `callback` of the REST route `route` of extension
    /// `ext` over `args`, if the route has it: its permission callback,
    /// its callback or an argument's. None when it did not answer.
    ///
    /// # Errors
    ///
    /// The callback was due and did not run to its end.
    pub fn route(
        &self,
        (ext, route): (usize, usize),
        callback: u32,
        args: &[Value],
    ) -> Result<Option<Value>, Unrun> {
        self.route_call((ext, route), callback, args, None)
    }

    /// As [`Self::route`], with the REST nonce result only for the main
    /// callback after the permission callback admitted it.
    pub fn route_call(
        &self,
        (ext, route): (usize, usize),
        callback: u32,
        args: &[Value],
        endpoint_nonce: Option<bool>,
    ) -> Result<Option<Value>, Unrun> {
        let extension = self.0.extensions.list.get(ext);
        let route = extension.and_then(|extension| extension.routes().get(route));
        let Some(route) = route.filter(|route| route.owns(callback)) else {
            return Ok(None);
        };
        let (slots, name) = ([&self.0.slots[..]], route.full());
        let call = (ext, callback);
        let target = endpoint_nonce
            .filter(|_| callback == route.callback)
            .map_or(Registered::Other, Registered::Endpoint);
        match self.0.call_in(&slots, call, &name, args, target) {
            Called::Unrun => Err(Unrun),
            called => Ok(called.answer()),
        }
    }

    /// The active theme's template files, when a theme component is active.
    pub fn templates(&self) -> Option<&[TemplateFile]> {
        let theme = self.0.theme().map(|(_, extension, _)| extension);
        theme.map(Extension::templates)
    }

    /// The options of the active extensions' `[templates] pages` that hold
    /// a page the administrator approved: what [`Queried::options`] is to
    /// hold for a request of a page.
    pub fn page_options(&self) -> BTreeSet<String> {
        let list = self.0.extensions.list.iter();
        let options = list
            .filter(|extension| !extension.disabled())
            .flat_map(|extension| extension.grants.page_options());
        options.cloned().collect()
    }

    /// `apply_filters( 'template_include', $template )` for the template
    /// file `picked`, which the template loader chose for a request of the
    /// post type or taxonomy `queried`: the page template of an extension
    /// that a callback answered by name, none when no callback changed the
    /// pick. A name is taken only of a template its extension added in
    /// `init`, and only for a request of a post type or taxonomy that same
    /// extension registered, so no extension takes a page of another's or
    /// of core's.
    pub fn template_include(&self, picked: &str, queried: &Queried) -> Option<Included> {
        let first = Value::String(picked.into());
        let mut value = first.clone();
        let mut answered = None;
        for &entry in self.0.chain("template_include") {
            let before = value.clone();
            let mut given = [value];
            self.0
                .fire("template_include", &[entry], &mut given, Fired::Filter);
            [value] = given;
            if value != before {
                answered = Some(entry.0);
            }
        }
        let ext = answered.filter(|_| value != first)?;
        let name = String::from_utf8_lossy(&value.to_php_string()).into_owned();
        let extension = (self.0.extensions.list.get(ext))
            .filter(|extension| !extension.disabled() && extension.owns(queried))?;
        let template = extension.page_templates().iter().find(|t| t.file == name)?;
        Some(Included {
            ext,
            callback: template.render,
            file: name,
        })
    }

    /// The page template `included` prints, in the extension's instance for
    /// rendering. A fault stops the extension for the rest of the request.
    pub fn render_template(&self, included: &Included) -> Result<Vec<u8>, Fault> {
        self.0.render_template(included)
    }

    /// Runs `then` with the instance for rendering of extension `ext` held,
    /// as a template in the middle of printing holds it.
    #[cfg(test)]
    pub(crate) fn while_rendering<R>(&self, ext: usize, then: impl FnOnce() -> R) -> R {
        let held = self
            .0
            .renders
            .get(ext)
            .and_then(|slot| slot.try_lock().ok());
        let answered = then();
        drop(held);
        answered
    }

    /// The active theme's `render` of one of its template files, in its
    /// instance for rendering (ADR 0023). A fault stops the theme for the
    /// rest of the request, as in a callback.
    pub fn render(&self, file: &str) -> Result<Vec<u8>, Fault> {
        self.0.render(file)
    }

    /// The extension's `activate` export, in an instance of its own.
    pub fn activate(&self, ext: usize) -> Result<(), Fault> {
        self.0.lifecycle(ext, Lifecycle::Activate, "")
    }

    /// The extension's `deactivate` export, in an instance of its own.
    pub fn deactivate(&self, ext: usize) -> Result<(), Fault> {
        self.0.lifecycle(ext, Lifecycle::Deactivate, "")
    }

    /// The extension's `upgrade` export (SDK 0.7) with the version it last
    /// ran, in an instance of its own; nothing for an earlier SDK's.
    pub fn upgrade(&self, ext: usize, previous: &str) -> Result<(), Fault> {
        self.0.lifecycle(ext, Lifecycle::Upgrade, previous)
    }

    /// The extension's `uninstall` export (SDK 0.7), in an instance of its
    /// own; nothing for an earlier SDK's.
    pub fn uninstall(&self, ext: usize) -> Result<(), Fault> {
        self.0.lifecycle(ext, Lifecycle::Uninstall, "")
    }

    /// The active extensions' admin pages (SDK 0.4): each with its
    /// extension's place. Submenus of another plugin follow the plugins'
    /// own pages, in load order and then in the order added.
    pub fn pages(&self) -> Vec<(usize, AdminPage)> {
        let pages = self.0.extensions.pages.iter();
        let shown = pages.map(|(ext, page)| {
            let page = AdminPage {
                page_title: self.0.admin_text(*ext, page.page_title.clone()),
                menu_title: self.0.admin_text(*ext, page.menu_title.clone()),
                ..page.clone()
            };
            (*ext, page)
        });
        shown.collect()
    }

    /// `remove_submenu_page()` of the extensions: each menu and entry, but
    /// an entry another extension added.
    pub fn hidden_items(&self) -> Vec<(String, String)> {
        let pages = self.pages();
        let list = self.0.extensions.list.iter().enumerate();
        let hidden = list.flat_map(|(ext, extension)| {
            let items = extension.hidden_items().iter();
            items.map(move |item| (ext, item.clone()))
        });
        without_others(hidden, &pages)
    }

    /// The active page and its owner after resolving parents and duplicate slugs.
    pub fn registered_page(&self, slug: &str) -> Option<(usize, &AdminPage)> {
        let mut pages = self.0.extensions.pages.iter();
        let (owner, page) = pages.find(|(_, page)| page.slug == slug)?;
        Some((*owner, page))
    }

    /// What the admin page `slug` of extension `ext` prints where PHP runs
    /// `do_action( $page_hook )`: its callback's answer, as an action that
    /// prints prints it; none on a fault, after which PHP prints no more of
    /// the page.
    pub fn page(&self, ext: usize, slug: &str) -> Option<Vec<u8>> {
        let found = self
            .registered_page(slug)
            .filter(|(owner, _)| *owner == ext);
        if found.is_none() {
            return Some(Vec::new());
        }
        // A menu and its own first entry (`add_submenu_page()` of the menu's
        // slug) hang their callbacks on the one page hook: each runs, in the
        // order added, and a callback added twice runs once.
        let mut callbacks: Vec<u32> = Vec::new();
        let named = self.0.extensions.pages.iter();
        for (_, page) in named.filter(|(owner, page)| *owner == ext && page.slug == slug) {
            if !callbacks.contains(&page.callback) {
                callbacks.push(page.callback);
            }
        }
        let args = [Value::String(Vec::new())];
        let mut out = Vec::new();
        for callback in callbacks {
            let answer = self.0.call(ext, callback, slug, &args, Registered::Other)?;
            if let Value::String(printed) = answer {
                out.extend(self.0.admin_shown(ext, printed));
            }
        }
        Some(out)
    }

    /// The active extensions' dashboard widgets (SDK 0.9): each with its
    /// extension's place, in load order, then in the order added. A widget
    /// whose id an extension before it took is left out.
    pub fn dashboard_widgets(&self) -> Vec<(usize, DashboardWidget)> {
        let list = self.0.extensions.list.iter().enumerate();
        let widgets = list.flat_map(|(ext, extension)| {
            let widgets = extension.dashboard_widgets().iter();
            widgets.map(move |widget| (ext, widget.clone()))
        });
        let mut seen = BTreeSet::new();
        let widgets = widgets.filter(|(_, widget)| seen.insert(widget.id.clone()));
        let shown = widgets.map(|(ext, widget)| {
            let title = self.0.admin_text(ext, widget.title.clone());
            (ext, DashboardWidget { title, ..widget })
        });
        shown.collect()
    }

    /// What the dashboard widget `id` of extension `ext` prints: its
    /// callback's answer, nothing on a fault or past [`MAX_OUTPUT`] bytes.
    pub fn widget(&self, ext: usize, id: &str) -> Vec<u8> {
        let extension = self.0.extensions.list.get(ext);
        let widget = extension
            .and_then(|extension| extension.dashboard_widgets().iter().find(|w| w.id == id));
        let Some(widget) = widget else {
            return Vec::new();
        };
        let args = [
            Value::String(Vec::new()),
            Value::String(id.as_bytes().to_vec()),
        ];
        match self
            .0
            .call(ext, widget.callback, id, &args, Registered::Other)
        {
            Some(Value::String(printed)) if printed.len() <= MAX_OUTPUT => {
                self.0.admin_shown(ext, printed)
            }
            _ => Vec::new(),
        }
    }

    /// The meta boxes of the editor of a post of `post_type` (SDK 0.10), as
    /// `register_and_do_post_meta_boxes()` leaves them for the extensions:
    /// what the callbacks of `dbx_post_advanced` add, those added in `init`,
    /// then what the callbacks of `add_meta_boxes`,
    /// `add_meta_boxes_{$post_type}` and `do_meta_boxes`, run over `post` (the
    /// post object), add and remove, `add_meta_box()`'s moves of a box by its
    /// ID applied.
    pub fn meta_boxes(&self, post_type: &str, post: &Value) -> Vec<MetaBox> {
        lock(&self.0.box_events).clear();
        let list = self.0.extensions.list.iter().enumerate();
        let added = list.flat_map(|(ext, extension)| {
            let held = extension.meta_box_events().iter();
            held.map(move |event| (ext, event.clone()))
        });
        self.action("dbx_post_advanced", std::slice::from_ref(post));
        let mut events: Vec<(usize, BoxEvent)> = std::mem::take(&mut *lock(&self.0.box_events));
        events.extend(added);
        let type_name = Value::String(post_type.as_bytes().to_vec());
        self.action("add_meta_boxes", &[type_name.clone(), post.clone()]);
        self.action(
            &format!("add_meta_boxes_{post_type}"),
            std::slice::from_ref(post),
        );
        for context in ["normal", "advanced", "side"] {
            let context = Value::String(context.into());
            self.action("do_meta_boxes", &[type_name.clone(), context, post.clone()]);
        }
        events.append(&mut lock(&self.0.box_events));
        let resolved = crate::boxes::resolve(events, post_type);
        let boxes = resolved.iter().map(|(ext, found)| MetaBox {
            title: self.0.admin_text(*ext, found.title.clone()),
            ..found.clone()
        });
        let boxes = boxes.collect();
        *lock(&self.0.boxes_resolved) = resolved;
        boxes
    }

    /// What the meta box `id` of extension `ext` prints for post `post`: its
    /// callback's answer; none on a fault or past [`MAX_OUTPUT`] bytes, which
    /// leaves the box out.
    pub fn meta_box(&self, id: &str, post: u64) -> Option<Vec<u8>> {
        let (ext, callback) = {
            let held = lock(&self.0.boxes_resolved);
            let (ext, found) = held.iter().find(|(_, found)| found.id == id)?;
            (*ext, found.callback)
        };
        let args = [
            Value::Int(i64::try_from(post).unwrap_or_default()),
            Value::String(id.as_bytes().to_vec()),
        ];
        match self.0.call(ext, callback, id, &args, Registered::Other) {
            Some(Value::String(printed)) if printed.len() <= MAX_OUTPUT => {
                Some(self.0.admin_shown(ext, printed))
            }
            _ => None,
        }
    }

    /// Notes that the request saves the meta box fields of the editor of
    /// `post_type`, so only an extension with boxes there reads its
    /// superglobals (SDK 0.10).
    pub fn saving_meta_boxes(&self, post_type: &str) {
        *lock(&self.0.boxes_saving) = Some(post_type.to_string());
    }

    /// Notes that the Help panel being set is the page of extension `ext`'s.
    pub fn loading_page(&self, ext: usize) {
        let mut help = lock(&self.0.help);
        *help = Help {
            page: Some(ext),
            ..Help::default()
        };
    }

    /// The admin screen being loaded is `screen`, which
    /// `get_current_screen()` answers from here on.
    pub fn set_screen(&self, screen: CurrentScreen) {
        *lock(&self.0.screen) = Some(screen);
    }

    /// The Help panel the page's `load-{$page_hook}` callbacks set: the tabs
    /// as `WP_Screen::get_help_tabs()` orders them, by priority and then as
    /// added, and the sidebar.
    pub fn help(&self) -> (Vec<HelpTab>, String) {
        let help = lock(&self.0.help);
        let mut tabs = help.tabs.clone();
        tabs.sort_by_key(|tab| tab.priority);
        (tabs, help.sidebar.clone().unwrap_or_default())
    }

    /// The active extensions' admin bar items (SDK 0.9): each with its
    /// extension's place, in load order, then in the order added. An item
    /// whose id an extension before it took is left out.
    pub fn bar_nodes(&self) -> Vec<(usize, BarNode)> {
        let list = self.0.extensions.list.iter().enumerate();
        let nodes = list.flat_map(|(ext, extension)| {
            let nodes = extension.bar_nodes().iter();
            nodes.map(move |node| (ext, node.clone()))
        });
        let mut seen = BTreeSet::new();
        let nodes = nodes.filter(|(_, node)| seen.insert(node.id.clone()));
        let shown = nodes.map(|(ext, node)| {
            let title = self.0.admin_text(ext, node.title.clone());
            (ext, BarNode { title, ..node })
        });
        shown.collect()
    }

    /// `do_settings_sections( $page )` of a core Settings screen over the
    /// sections the extensions added to it (SDK 0.9), their callbacks run
    /// where PHP calls them.
    pub fn settings_sections(&self, page: &str) -> Vec<u8> {
        let mut printed = Vec::new();
        for (ext, extension) in self.0.extensions.list.iter().enumerate() {
            let pieces = calls::section_pieces(&self.0, &extension.registered, page);
            printed.extend(self.pieces(ext, page, pieces));
        }
        printed
    }

    /// `do_settings_fields( $page, $section )` of a core Settings screen
    /// over the fields the extensions added (SDK 0.9).
    pub fn settings_fields(&self, page: &str, section: &str) -> Vec<u8> {
        let mut printed = Vec::new();
        for (ext, extension) in self.0.extensions.list.iter().enumerate() {
            let pieces = calls::field_rows(&extension.registered, page, section);
            printed.extend(self.pieces(ext, page, pieces));
        }
        printed
    }

    /// What `pieces` print for extension `ext`: the markup, and what each
    /// callback answers within [`MAX_OUTPUT`] bytes.
    pub(crate) fn pieces(&self, ext: usize, page: &str, pieces: Vec<calls::Piece>) -> Vec<u8> {
        let mut printed = Vec::new();
        for piece in pieces {
            match piece {
                calls::Piece::Markup(markup) => printed.extend(self.0.admin_shown(ext, markup)),
                calls::Piece::Call((callback, arg)) => {
                    let arg = hyscribe_phpser::json_decode(arg.as_bytes()).unwrap_or_default();
                    let answer = self.0.call(ext, callback, page, &[arg], Registered::Other);
                    if let Some(Value::String(text)) = answer
                        && text.len() <= MAX_OUTPUT
                    {
                        printed.extend(self.0.admin_shown(ext, text));
                    }
                }
            }
        }
        printed
    }

    /// The plugins that registered a setting in `group`. Their places in
    /// the active list may change between a save and the return to a page.
    pub fn group_owners(&self, group: &[u8]) -> Vec<String> {
        self.0
            .extensions
            .list
            .iter()
            .filter(|ext| ext.settings().iter().any(|s| s.group.as_bytes() == group))
            .map(|ext| ext.slug().to_string())
            .collect()
    }

    /// The saved group's notices for the page of its owner `ext`.
    pub fn returned_errors(&self, ext: usize, errors: &[Value]) {
        let entries = errors.iter().map(|error| {
            let field = |name| {
                let value = error.get_str(name).map(Value::to_php_string);
                String::from_utf8_lossy(&value.unwrap_or_default()).into_owned()
            };
            (
                field("setting"),
                field("code"),
                field("message"),
                field("type"),
            )
        });
        *lock(&self.0.returned) = ReturnedErrors {
            owner: Some(ext),
            errors: entries.collect(),
            read: false,
        };
    }

    /// PHP deletes the transient on the first call to `get_settings_errors()`.
    pub fn read_returned_errors(&self) -> bool {
        lock(&self.0.returned).read
    }

    /// The active extensions' settings (`register_setting()`), in load
    /// order, then in the order registered.
    pub fn settings(&self) -> Vec<Setting> {
        let list = self.0.extensions.list.iter();
        let settings = list.flat_map(|extension| extension.settings().iter());
        settings.cloned().collect()
    }

    /// The faults of the request so far.
    pub fn reports(&self) -> Vec<Report> {
        lock(&self.0.reports).clone()
    }
}

/// The subsystems' hook points reach the extensions through the request,
/// within `hyscribe_model::hooks::scoped`.
impl hyscribe_model::hooks::Dispatch for Request {
    fn attached(&self, hook: &str) -> bool {
        Request::attached(self, hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        Request::filter(self, hook, value, args)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        Request::action(self, hook, args);
    }

    fn unrun(&self, hook: &str) -> u64 {
        Request::unrun(self, hook)
    }

    fn decides_caps(&self, caps: &[String]) -> bool {
        self.0.decides_caps(caps)
    }

    fn uncrossed(&self, hook: &str, decides: bool) {
        self.0.uncrossed(hook, decides);
    }

    fn post_types(&self) -> Vec<(String, Value)> {
        Request::post_types(self)
    }

    fn taxonomies(&self) -> Vec<RegisteredTaxonomy> {
        let own = Request::taxonomies(self).into_iter();
        let own = own.map(|own| RegisteredTaxonomy {
            name: own.name,
            object_types: own.object_types,
            args: own.args,
        });
        own.collect()
    }

    fn rewritten(&self) -> Vec<hyscribe_model::hooks::RewriteItem> {
        use hyscribe_model::hooks::RewriteItem;
        let items = Request::rewritten(self).into_iter();
        let items = items.map(|item| match item {
            crate::Rewritten::Rule(rule) => RewriteItem::Rule(rule.regex, rule.query, rule.top),
            crate::Rewritten::PostType(name, args) => RewriteItem::PostType(name, args),
            crate::Rewritten::Taxonomy(own) => RewriteItem::Taxonomy(RegisteredTaxonomy {
                name: own.name,
                object_types: own.object_types,
                args: own.args,
            }),
            crate::Rewritten::Endpoint(own) => {
                RewriteItem::Endpoint(own.name, own.places, own.query_var)
            }
            crate::Rewritten::Tag(own) => RewriteItem::Tag(own.tag, own.regex, own.query),
        });
        items.collect()
    }

    fn settings(&self) -> Vec<(String, Value)> {
        let mut last: Vec<(String, Value)> = Vec::new();
        for setting in Request::settings(self) {
            match last
                .iter_mut()
                .find(|(option, _)| *option == setting.option)
            {
                Some((_, args)) => *args = setting.args,
                None => last.push((setting.option, setting.args)),
            }
        }
        last
    }

    fn theme_supports(&self, feature: &str) -> bool {
        let feature = vec![Value::String(feature.into())];
        let call = crate::ContextCall::Conditional("current_theme_supports".into(), feature);
        self.0.site.context(&call, &|_| false) == Ok(Value::Bool(true))
    }

    fn counted(&self, hook: &str, args: &[Value]) {
        self.0.count_action(hook, args);
    }

    fn filter_between(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        priorities: (i32, i32),
    ) -> Value {
        let entries = self.between(hook, priorities);
        let mut all = vec![value];
        all.extend_from_slice(args);
        self.0.fire(hook, &entries, &mut all, Fired::Filter);
        if priorities.0 == i32::MIN {
            self.0.count_failed(hook, args.first());
        }
        all.swap_remove(0)
    }

    fn action_between(&self, hook: &str, args: &[Value], priorities: (i32, i32)) {
        Request::action_between(self, hook, args, priorities);
    }

    fn acting(&self, hook: &str, args: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        Request::acting(self, hook, args, core);
    }

    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        Request::filtering(self, hook, value, args, core)
    }

    fn term_count(&self, taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
        self.0.count_terms(taxonomy, callback, tt_ids)
    }

    fn personal_data(&self, list: &str, callback: &str, args: [Value; 2]) -> Option<Value> {
        self.0.personal_data(list, callback, &args)
    }

    fn policy_content(&self) -> Vec<(String, String)> {
        lock(&self.0.policies).clone()
    }

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        lock(&self.0.core_removed).contains(&(hook.to_string(), function.to_string(), priority))
    }

    fn shortcode_tags(&self) -> Vec<String> {
        Request::shortcode_tags(self)
    }

    fn shortcode(&self, tag: &str, attr: Value, content: Value) -> Option<Value> {
        Request::shortcode(self, tag, attr, content)
    }

    fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        Request::printing(self, hook, args, core)
    }

    fn block_type(&self, name: &str) -> Option<ExtBlock> {
        let found = self.0.extensions.block(name);
        let found = found.filter(|(_, extension, ..)| !extension.disabled());
        found.map(|(_, _, block, registered)| ExtBlock {
            name: block.name.clone(),
            metadata: block.metadata.clone(),
            dynamic: registered.render.is_some(),
            skips_inner: registered.skips_inner,
        })
    }

    fn block_names(&self) -> Vec<String> {
        let names = &self.0.extensions.block_names;
        let mut names: Vec<_> = names.iter().map(|(name, at)| (*at, name.clone())).collect();
        names.sort();
        names.into_iter().map(|(_, name)| name).collect()
    }

    fn block_assets(&self, name: &str) -> Option<BlockAssets> {
        if let Some(known) = lock(&self.0.block_assets).get(name) {
            return Some(known.clone());
        }
        let found = self.0.extensions.block(name);
        let (ext, extension, block, registered) =
            found.filter(|(_, extension, ..)| !extension.disabled())?;
        // Its scripts and modules need `[admin] scripts` in the editor.
        let held = self.0.admin_held(ext);
        let public = extension.folder().join("public");
        let folder = extension.folder();
        let block = (&block.metadata, registered.path.as_str());
        let plan = crate::block_assets::plan(name, block, (folder, &public));
        let site = &self.0.site;
        let slug = extension.slug();
        // A refusal leaves the handle unregistered, which prints nothing.
        for (asset, data) in &plan.assets {
            // A handle an `.asset.php` names may be another script's, which
            // keeps its own data.
            let status = "registered".to_string();
            let known = crate::site::AssetCall::Is(asset.kind, asset.handle.clone(), status);
            let script = asset.kind == crate::AssetKind::Script;
            if (held && script) || matches!(site.asset_call(&known), Ok(Value::Bool(true))) {
                continue;
            }
            drop(site.register_asset(slug, asset));
            if let Some((key, value)) = data {
                drop(site.add_asset_data(asset.kind, &asset.handle, (key, value)));
            }
        }
        let modules = plan.modules.iter().filter(|_| !held);
        for module in modules {
            drop(site.script_module(slug, module));
        }
        lock(&self.0.block_assets).insert(name.to_string(), plan.enqueue.clone());
        Some(plan.enqueue)
    }

    fn died(&self) -> Option<(String, String, u16)> {
        let mut slot = lock(&self.0.answer);
        match slot.take() {
            Some(Answer::Died(message, title, status)) => Some((message, title, status)),
            other => {
                *slot = other;
                None
            }
        }
    }

    fn widget_type(&self, id_base: &str) -> Option<ExtWidget> {
        let (_, widget) = self.0.own_widget(id_base)?;
        Some(ExtWidget {
            id_base: widget.id_base.clone(),
            name: widget.name.clone(),
            class_name: widget.class_name.clone(),
            description: widget.description.clone(),
        })
    }

    fn widget_forms(&self) -> Vec<ExtWidget> {
        let names = &self.0.extensions.widget_names;
        let mut names: Vec<_> = names.iter().map(|(name, at)| (*at, name)).collect();
        names.sort();
        let has_form = |name: &str| self.0.own_widget(name)?.1.form;
        let forms = names.iter().filter(|(_, name)| has_form(name).is_some());
        forms
            .filter_map(|(_, name)| self.widget_type(name))
            .collect()
    }

    fn widget_form(&self, id_base: &str, number: &str, instance: &Value) -> Option<Vec<u8>> {
        let (ext, widget) = self.0.own_widget(id_base)?;
        let args = [Value::String(number.into()), instance.clone()];
        let (form, _) = widget.form?;
        let printed = self.0.call(ext, form, id_base, &args, Registered::Other)?;
        // Only the admin shows a form: the Widgets screen, the Customizer,
        // their Ajax, and the block widgets editor, which asks the REST API.
        let form = printed.as_bytes().map(<[u8]>::to_vec)?;
        let held = !self.0.scripts_granted(ext);
        Some(self.0.held_markup(held, form))
    }

    fn update_widget(&self, id_base: &str, instances: [Value; 2]) -> Option<Value> {
        let (ext, widget) = self.0.own_widget(id_base)?;
        let (_, update) = widget.form?;
        self.0
            .call(ext, update, id_base, &instances, Registered::Other)
    }

    fn theme_callback(&self, number: u32, hook: &str, args: &[Value]) -> Option<Value> {
        let (ext, ..) = self.0.theme()?;
        self.0.call(ext, number, hook, args, Registered::Other)
    }

    fn render_widget(&self, id_base: &str, args: [Value; 2]) -> Option<Vec<u8>> {
        let widget = self.0.extensions.widget(id_base);
        let printed = widget.and_then(|(ext, _, widget)| {
            self.0
                .call(ext, widget.render, id_base, &args, Registered::Other)
        })?;
        printed.as_bytes().map(<[u8]>::to_vec)
    }

    fn block_hooks(&self) -> Vec<(String, String, String)> {
        let hooks = &self.0.extensions.block_hooks;
        let shown = |hooked: &str| self.block_type(hooked).is_some();
        hooks
            .iter()
            .filter(|(_, _, hooked)| shown(hooked))
            .cloned()
            .collect()
    }

    fn render_block(&self, name: &str, args: [Value; 3]) -> Option<Value> {
        let (ext, _, block, _) = self.0.extensions.block(name)?;
        Request::block(self, ext, block.index, args)
    }

    fn block_pieces(&self) -> Vec<BlockPiece> {
        std::mem::take(&mut lock(&self.0.pieces))
    }
}

impl Shared {
    /// The post types and taxonomies registered, a disabled extension's left
    /// out, without the filters' answers while they are asked for.
    pub(crate) fn resolved(&self) -> Arc<Resolved> {
        let running: Vec<_> = self.running().collect();
        let places: Vec<usize> = running.iter().map(|(ext, _)| *ext).collect();
        let mut kept = lock(&self.resolved);
        if let Some((held, resolved)) = kept.as_ref()
            && *held == places
        {
            return resolved.clone();
        }
        let none = Filtered::new();
        let filtered = self.filtered.get().unwrap_or(&none);
        let resolved = Arc::new(Resolved::over(&running, filtered));
        *kept = Some((places, resolved.clone()));
        resolved
    }

    /// The extensions not disabled, each with its place.
    fn running(&self) -> impl Iterator<Item = (usize, Arc<Extension>)> {
        let list = self.extensions.list.iter().enumerate();
        list.filter(|(_, extension)| !extension.disabled())
            .map(|(ext, extension)| (ext, extension.clone()))
    }

    /// Asks the filters of the registrations' arguments, once a request and
    /// before anything reads a post type or taxonomy.
    fn filter_registrations(&self) {
        if !self.extensions.filters_types {
            return;
        }
        let running: Vec<_> = self.running().collect();
        let filtered = resolved::filter_all(&running, &|hook, value, more| {
            let mut all = vec![value];
            all.extend_from_slice(more);
            self.fire(hook, self.chain(hook), &mut all, Fired::Filter);
            all.swap_remove(0)
        });
        let _ = self.filtered.set(filtered);
        *lock(&self.resolved) = None;
    }

    /// The post statuses the running extensions registered.
    pub(crate) fn statuses(&self) -> Vec<crate::OwnStatus> {
        let running = self.extensions.list.iter().filter(|e| !e.disabled());
        let statuses = running.flat_map(|e| e.post_statuses());
        statuses.map(crate::OwnStatus::registered).collect()
    }

    /// Whether extension `ext` may not run its own scripts here: an hs-admin
    /// screen, without `[admin] scripts`.
    pub(crate) fn admin_held(&self, ext: usize) -> bool {
        !self.scripts_granted(ext) && self.site.admin_screen()
    }

    fn scripts_granted(&self, ext: usize) -> bool {
        let list = &self.extensions.list;
        list.get(ext).is_some_and(|e| e.grants.admin_scripts)
    }

    /// Whether what extension `ext` prints or answers for `hook` is held
    /// to the admin's rules: on an hs-admin screen, and in `admin-ajax.php`,
    /// whose answers hs-admin's scripts put into the open screen, but on a
    /// `wp_ajax_*` action, whose answer is the extension's own.
    pub(crate) fn markup_held(&self, ext: usize, hook: &str) -> bool {
        let ajax = self.site.admin_ajax() && !hook.starts_with(crate::calls::AJAX);
        !self.scripts_granted(ext) && (self.site.admin_screen() || ajax)
    }

    /// `markup` through the admin's kses list where `held`.
    fn held_markup(&self, held: bool, markup: Vec<u8>) -> Vec<u8> {
        match held {
            true => self.site.admin_markup(&markup),
            false => markup,
        }
    }

    /// Markup extension `ext` prints, as this request shows it: unchanged,
    /// or through the admin's kses list where [`Shared::markup_held`].
    pub(crate) fn admin_shown(&self, ext: usize, markup: Vec<u8>) -> Vec<u8> {
        self.held_markup(self.markup_held(ext, ""), markup)
    }

    /// [`Shared::admin_shown`] of a title or other text.
    pub(crate) fn admin_text(&self, ext: usize, text: String) -> String {
        match self.markup_held(ext, "") {
            true => String::from_utf8_lossy(&self.site.admin_markup(text.as_bytes())).into_owned(),
            false => text,
        }
    }

    /// `value` with each string in it that holds a tag through the admin's
    /// kses list.
    fn admin_value(&self, value: Value) -> Value {
        match value {
            Value::String(text) if text.contains(&b'<') => {
                Value::String(self.site.admin_markup(&text))
            }
            Value::Array(entries) => Value::Array(
                entries
                    .into_iter()
                    .map(|(key, value)| (key, self.admin_value(value)))
                    .collect(),
            ),
            other => other,
        }
    }

    /// Whether extension `ext`'s answer to the filter `hook` is held to the
    /// admin's rules ([`admin_answer`]) where [`Shared::markup_held`].
    fn admin_filter_held(&self, ext: usize, hook: &str) -> bool {
        let named = admin_markup_filter(hook)
            || ADMIN_SCRIPT_FILTERS.contains(&hook)
            || kept_setting(hook).is_some();
        named && self.markup_held(ext, hook)
    }

    /// `hook`'s callbacks across the extensions, in the order they run.
    pub(crate) fn chain(&self, hook: &str) -> &[(usize, usize)] {
        self.extensions.chains.get(hook).map_or(&[], Vec::as_slice)
    }

    /// Runs `entries` of `hook`'s chain over `args`; a callback's answer
    /// becomes the first argument of the next as `fired` says. What the
    /// callbacks of an action that prints print.
    pub(crate) fn fire(
        &self,
        hook: &str,
        entries: &[(usize, usize)],
        args: &mut [Value],
        fired: Fired,
    ) -> Vec<u8> {
        let mut printed = Vec::new();
        let by_host = !matches!(fired, Fired::Step | Fired::PrintStep);
        let acts = by_host && hook.starts_with(crate::calls::ADMIN_ACTION);
        self.entered(hook, by_host);
        let found = entries.iter().filter_map(|&entry| {
            let registered = self.extensions.hook(entry);
            registered.map(|registered| (entry.0, registered))
        });
        for (ext, registered) in found {
            // An answer ends the request, as PHP's `exit` does.
            if lock(&self.answer).as_ref().is_some_and(Answer::ends) {
                break;
            }
            // A `map_meta_cap` callback runs for its own capabilities only.
            if hook == MAP_META_CAP && !self.owns_cap(ext, args.get(1)) {
                continue;
            }
            // A `user_has_cap` callback too: no check of core's asks it.
            if hook == USER_HAS_CAP && !self.owns_any(ext, args.get(1)) {
                continue;
            }
            let grants = self.extensions.list.get(ext).map(|e| &e.grants);
            let told = grants.and_then(|grants| Some((grants, told(grants, hook, args)?)));
            let Some((grants, told)) = told else {
                continue;
            };
            let accepted = told.len().min(registered.accepted_args as usize);
            let given = told.get(..accepted).unwrap_or_default();
            // A byte that is not UTF-8 is no way around a check.
            let sensitive = grants.is_sensitive(hook);
            let clean = sensitive.then(|| stored_all(given)).flatten();
            let before = given.first();
            let given = clean.as_deref().unwrap_or(given);
            let call = (ext, registered.callback);
            let target = match fired {
                Fired::Action | Fired::Print if registered.action => Registered::Action(registered),
                _ => Registered::Hook(registered),
            };
            if acts {
                *lock(&self.acting) = Some(ext);
                let checked = self.checked(ext, self.site.current_user());
                self.site.hold_writes(!checked);
            }
            let nested = hook == USER_HAS_CAP
                || COMMENT_CLAUSES.contains(&hook)
                || author_field_filter(hook);
            let called = if nested {
                self.call_nested(call, hook, given, target)
            } else {
                self.call_in(&[&self.slots], call, hook, given, target)
            };
            if matches!(called, Called::Unrun) {
                self.count_unrun(hook);
            }
            let answer = called.answer();
            let answer = match (answer, before, clean.as_deref()) {
                (Some(answer), Some(before), Some([handed, ..])) => {
                    Some(restored(before, handed, answer))
                }
                (answer, ..) => answer,
            };
            // A step of a chain also carries a filter's answer, as when an
            // extension asks for the filter with core's own callbacks.
            let taken = matches!(fired, Fired::Filter | Fired::Step);
            let answer = match answer {
                Some(answer) if taken && self.admin_filter_held(ext, hook) => {
                    admin_answer(hook, args.first(), answer, |held| self.admin_value(held))
                }
                answer => answer,
            };
            let replaces = match fired {
                Fired::Filter if hook == MAP_META_CAP => core_caps(answer.as_ref()),
                Fired::Filter if hook == UPLOAD_DIR || hook == UNIQUE_FILENAME => {
                    self.keeps_to_folders(ext, hook, args, answer.as_ref())
                }
                Fired::Filter if QUERY_ARGS.contains(&hook) => {
                    let callback = (hook, registered.callback);
                    self.may_query(ext, callback, args.first(), answer.as_ref())
                }
                Fired::Filter if rest_query(hook) => {
                    self.may_collect(ext, hook, args, answer.as_ref())
                }
                Fired::Filter => match updated_option(hook, args.get(1..).unwrap_or_default()) {
                    Some(option) => writes_update(grants, option),
                    None => true,
                },
                Fired::Action => false,
                Fired::PrintStep if !registered.action => false,
                Fired::Print | Fired::PrintStep => {
                    if let Some(Value::String(text)) = answer.clone() {
                        printed.extend(self.held_markup(self.markup_held(ext, hook), text));
                    }
                    false
                }
                Fired::Step => !registered.action,
            };
            if let (Some(answer), true, Some(first)) = (answer, replaces, args.first_mut()) {
                *first = answered(grants, hook, first, answer);
            }
        }
        if acts {
            *lock(&self.acting) = None;
            self.site.hold_writes(false);
        }
        lock(&self.current).pop();
        printed
    }

    /// The default an extension registered the option `name` with, of the
    /// last that registered it.
    pub(crate) fn option_default(&self, name: &str) -> Option<Value> {
        let list = self.extensions.list.iter();
        registered_default(list.flat_map(|extension| extension.settings()), name)
    }

    fn count_unrun(&self, hook: &str) {
        *lock(&self.unrun).entry(hook.to_string()).or_default() += 1;
    }

    /// Counts each extension whose `init` failed that remembers `hook`; for
    /// `user_has_cap`, only one whose manifest owns a capability in `caps`,
    /// and for a filter before an option's update, where `caps` is what it
    /// is handed after the value, only one that would hear it.
    fn count_failed(&self, hook: &str, caps: Option<&Value>) {
        let rest = caps.map(std::slice::from_ref).unwrap_or_default();
        let option = updated_option(hook, rest);
        for failed in &self.extensions.failed {
            let applies = failed.hooks.contains(hook)
                && (hook != USER_HAS_CAP || owns_any_grant(&failed.grants, caps))
                && option
                    .is_none_or(|option| option.is_none() || hears_update(&failed.grants, option));
            if applies {
                self.count_unrun(hook);
            }
        }
    }

    /// Counts the callbacks on `hook` that a value which does not cross keeps
    /// from running, and reports those of a hook that decides.
    fn uncrossed(&self, hook: &str, decides: bool) {
        self.count_failed(hook, None);
        for &entry in self.chain(hook) {
            let due = self.extensions.list.get(entry.0).filter(|e| !e.disabled());
            let (Some(extension), Some(registered)) = (due, self.extensions.hook(entry)) else {
                continue;
            };
            let slot = self
                .slots
                .get(entry.0)
                .and_then(|slot| slot.try_lock().ok());
            // The extension running is not entered twice.
            if slot.is_none_or(|slot| removed(&slot, Registered::Hook(registered))) {
                continue;
            }
            self.count_unrun(hook);
            let decides = decides || extension.grants.is_sensitive(hook);
            if decides && self.tells(extension) {
                let fault = Fault::Value("what it is fired with does not cross".into());
                self.report(extension, hook, Some(registered.callback), fault);
            }
        }
    }

    /// Whether the log is told of a fault that does not count: of a visitor's
    /// request once a minute.
    fn tells(&self, extension: &Extension) -> bool {
        self.manages() || extension.tell_visitor(self.site.now())
    }

    /// Check each answer before a later callback can replace it. Both a
    /// `WP_Error` and the SDK's `rest::error` cross as arrays.
    fn may_collect(&self, ext: usize, hook: &str, args: &[Value], answer: Option<&Value>) -> bool {
        let extension = self.extensions.list.get(ext);
        let (Some(extension), Some(given), Some(answer)) = (extension, args.first(), answer) else {
            return false;
        };
        let has = |name: &str| answer.get_str(name).is_some();
        let error = has("errors") && has("error_data") || has("code") && has("message");
        let asked = if error || !matches!(answer, Value::Array(_)) {
            Err(calls::SdkError::Invalid("expected query arguments".into()))
        } else {
            calls::conditions(&extension.grants, given, answer)
        };
        if let Err(why) = &asked {
            self.count_unrun(hook);
            if self.tells(extension) {
                self.report(extension, hook, None, Fault::Value(format!("{why:?}")));
            }
        }
        asked.is_ok()
    }

    /// Whether an answer of extension `ext` to `upload_dir` or
    /// `wp_unique_filename` is one its manifest's folders let it give.
    fn keeps_to_folders(
        &self,
        ext: usize,
        hook: &str,
        args: &[Value],
        answer: Option<&Value>,
    ) -> bool {
        let extension = self.extensions.list.get(ext);
        let grants = extension.map(|extension| &extension.grants);
        match (grants, answer, hook, args) {
            (Some(grants), Some(answer), UPLOAD_DIR, [given, ..]) => {
                grants.upload_dir(given, answer)
            }
            (Some(grants), Some(answer), _, [_, ext, dir, ..]) => {
                grants.unique_filename(ext, dir, answer)
            }
            _ => false,
        }
    }

    /// Whether an answer of extension `ext` to a filter of a query's
    /// arguments names only what the extension may read; one that does not
    /// is reported.
    fn may_query(
        &self,
        ext: usize,
        (hook, callback): (&str, u32),
        given: Option<&Value>,
        answer: Option<&Value>,
    ) -> bool {
        let extension = self.extensions.list.get(ext);
        let (Some(extension), Some(given), Some(answer)) = (extension, given, answer) else {
            return false;
        };
        let Err(why) = crate::calls::loop_vars(&extension.grants, given, answer) else {
            return true;
        };
        if self.tells(extension) {
            let fault = Fault::Value(format!("{why:?}"));
            self.report(extension, hook, Some(callback), fault);
        }
        false
    }

    /// Whether `cap` is a capability of extension `ext`'s own.
    fn owns_cap(&self, ext: usize, cap: Option<&Value>) -> bool {
        self.extensions
            .list
            .get(ext)
            .is_some_and(|extension| owns_cap_grant(&extension.grants, cap))
    }

    /// Whether one of the list `caps` is a capability of extension `ext`'s own.
    fn owns_any(&self, ext: usize, caps: Option<&Value>) -> bool {
        self.extensions
            .list
            .get(ext)
            .is_some_and(|extension| owns_any_grant(&extension.grants, caps))
    }

    /// Whether a running extension's `user_has_cap` callback, or a failed
    /// start's remembered one, has a say in a check that asks for `caps`.
    pub(crate) fn decides_caps(&self, caps: &[String]) -> bool {
        let live = self.chain(USER_HAS_CAP).iter().any(|&(ext, _)| {
            let extension = self.extensions.list.get(ext).filter(|e| !e.disabled());
            extension.is_some_and(|e| caps.iter().any(|cap| e.grants.own_capability(cap)))
        });
        live || self.extensions.failed.iter().any(|failed| {
            failed.hooks.contains(USER_HAS_CAP)
                && caps.iter().any(|cap| failed.grants.own_capability(cap))
        })
    }

    /// Whether a running extension maps capabilities of its own.
    fn maps_caps(&self) -> bool {
        let running = self.extensions.list.iter().filter(|e| !e.disabled());
        running
            .into_iter()
            .any(|e| !e.registered.meta_caps.is_empty())
    }

    /// `caps` with each capability a running extension maps replaced by
    /// what it maps to (SDK 0.8), the first to load mapping it answering.
    fn meta_caps(&self, caps: Value) -> Value {
        let Value::Array(items) = caps else {
            return caps;
        };
        let running: Vec<_> = self
            .extensions
            .list
            .iter()
            .filter(|e| !e.disabled())
            .collect();
        let mapped = |cap: &[u8]| {
            running.iter().find_map(|extension| {
                let maps = extension.registered.meta_caps.iter();
                maps.into_iter().find(|(own, _)| own.as_bytes() == cap)
            })
        };
        let mut asked = Vec::new();
        for (_, item) in items {
            match &item {
                Value::String(cap) => match mapped(cap) {
                    Some((_, to)) => {
                        asked.extend(to.iter().map(|to| Value::String(to.as_bytes().to_vec())))
                    }
                    None => asked.push(item),
                },
                _ => asked.push(item),
            }
        }
        Value::Array(
            asked
                .into_iter()
                .zip(0..)
                .map(|(cap, n)| (Key::Int(n), cap))
                .collect(),
        )
    }

    /// The shortcodes extension `ext` removed in the request; none while it
    /// runs, as its instance is held.
    fn removed_shortcodes(&self, ext: usize) -> BTreeSet<String> {
        let slot = self.slots.get(ext).and_then(|slot| slot.try_lock().ok());
        let state = slot.as_deref().and_then(|slot| slot.as_ref());
        state
            .map(|(store, _)| store.data().removed_shortcodes.clone())
            .unwrap_or_default()
    }

    /// `get_query_var( $name )`.
    pub(crate) fn query_var(&self, name: &str) -> Option<String> {
        lock(&self.vars).get(name).cloned()
    }

    /// Takes `answer` as the request's, unless one already ends it.
    pub(crate) fn answer_with(&self, answer: Answer) -> bool {
        let mut slot = lock(&self.answer);
        if slot.as_ref().is_some_and(Answer::ends) {
            return false;
        }
        *slot = Some(answer);
        true
    }

    /// `add_settings_error()` for the extension at `me`: refused past the
    /// bounds of one request.
    pub(crate) fn add_settings_error(&self, me: usize, error: SettingsError) -> Result<(), String> {
        let mut errors = lock(&self.settings_errors);
        let own = errors.iter().filter(|(at, _)| *at == me).count();
        if own >= MAX_SETTINGS_ERRORS || error.2.len() > MAX_SETTINGS_MESSAGE {
            return Err(format!(
                "at most {MAX_SETTINGS_ERRORS} settings errors a request, of {MAX_SETTINGS_MESSAGE} bytes of message"
            ));
        }
        errors.push((me, error));
        Ok(())
    }

    /// `get_settings_errors( $setting )` of the extension at `me`, in the
    /// order added: every one for an empty `setting`.
    pub(crate) fn settings_errors(&self, me: usize, setting: &str) -> Vec<SettingsError> {
        let errors = lock(&self.settings_errors);
        let own = errors.iter().filter(|(at, _)| *at == me);
        let mut returned = lock(&self.returned);
        let saved = if returned.owner == Some(me) {
            returned.read = true;
            returned.errors.as_slice()
        } else {
            &[]
        };
        let all = own.map(|(_, error)| error).chain(saved);
        let named = all.filter(|error| setting.is_empty() || error.0 == setting);
        named.cloned().collect()
    }

    /// The events the callbacks of the request added so far to the meta
    /// boxes, an extension's own count of boxes included: refused past
    /// [`MAX_META_BOXES`] distinct IDs.
    pub(crate) fn add_box_events(&self, me: usize, events: Vec<BoxEvent>) -> Result<(), String> {
        let mut held = lock(&self.box_events);
        let init = self
            .extensions
            .list
            .get(me)
            .map_or(&[][..], |ext| ext.meta_box_events());
        let init = init.iter();
        let live = held
            .iter()
            .filter(|(at, _)| *at == me)
            .map(|(_, event)| event);
        let mut ids: BTreeSet<&str> = init
            .chain(live)
            .filter_map(|event| match event {
                BoxEvent::Add(added) => Some(added.id.as_str()),
                BoxEvent::Remove { .. } => None,
            })
            .collect();
        for event in &events {
            if let BoxEvent::Add(added) = event {
                ids.insert(&added.id);
            }
        }
        if ids.len() > MAX_META_BOXES {
            return Err(format!(
                "an extension adds at most {MAX_META_BOXES} meta boxes"
            ));
        }
        held.extend(events.into_iter().map(|event| (me, event)));
        Ok(())
    }

    /// `get_current_screen()`.
    pub(crate) fn screen(&self) -> Option<CurrentScreen> {
        lock(&self.screen).clone()
    }

    /// The tab or sidebar of the Help panel the extension at `me` sets in
    /// the `load-{$page_hook}` of its own page; refused for another page.
    pub(crate) fn set_help(
        &self,
        me: usize,
        tab: Option<HelpTab>,
        sidebar: Option<String>,
    ) -> Result<(), String> {
        let mut help = lock(&self.help);
        if help.page != Some(me) {
            return Err("a Help panel is set for the extension's own page".into());
        }
        let shown = |text| self.admin_text(me, text);
        let tab = tab.map(|tab| HelpTab {
            content: shown(tab.content),
            ..tab
        });
        let sidebar = sidebar.map(shown);
        if let Some(tab) = tab {
            if let Some(held) = help.tabs.iter_mut().find(|held| held.id == tab.id) {
                *held = tab;
            } else if help.tabs.len() >= MAX_HELP_TABS {
                return Err(format!("a page has at most {MAX_HELP_TABS} help tabs"));
            } else {
                help.tabs.push(tab);
            }
        }
        if sidebar.is_some() {
            help.sidebar = sidebar;
        }
        Ok(())
    }

    /// The post type whose meta box fields the request saves.
    pub(crate) fn saving_boxes(&self) -> Option<String> {
        lock(&self.boxes_saving).clone()
    }

    /// Marks the answer as one visitor's ([`Sending::personal`]).
    pub(crate) fn personal(&self) {
        self.personal.store(true, Ordering::Relaxed);
    }

    /// Sets `cookie` for extension `ext`, over its own of the name.
    pub(crate) fn set_cookie(&self, ext: usize, cookie: Cookie) -> Result<(), String> {
        if size(&cookie) > MAX_COOKIE {
            return Err("a cookie is at most 4096 bytes as sent".into());
        }
        let mut cookies = lock(&self.cookies);
        let others = |(by, set): &&(usize, Cookie)| *by == ext && set.name != cookie.name;
        let count = cookies.iter().filter(others).count();
        let bytes: usize = cookies
            .iter()
            .filter(others)
            .map(|(_, set)| size(set))
            .sum();
        if count >= MAX_COOKIES || bytes + size(&cookie) > MAX_COOKIE_BYTES {
            return Err("an extension sets at most 16 cookies of 8192 bytes".into());
        }
        // Its own cookie of the name is replaced; another extension's stays,
        // as PHP sends each `setcookie()` line.
        let replaced = |(by, set): &(usize, Cookie)| *by == ext && set.name == cookie.name;
        let rest = cookies.iter().filter(|entry| !replaced(entry));
        let rest = rest.map(|(_, set)| set);
        let headers = lock(&self.headers);
        if !fits(rest.chain([&cookie]), headers.iter().map(|(_, h)| h)) {
            return Err(FULL.into());
        }
        drop(headers);
        cookies.retain(|entry| !replaced(entry));
        cookies.push((ext, cookie));
        drop(cookies);
        self.personal();
        Ok(())
    }

    /// Sends the header `name` for extension `ext`.
    pub(crate) fn send(&self, ext: usize, name: &str, value: &str) -> Result<(), String> {
        // No control byte: a line break would start another header.
        let printable = value.bytes().all(|b| (b' '..=b'~').contains(&b));
        if !printable || name.len() + value.len() > MAX_HEADER {
            return Err("a header is printable ASCII of at most 1024 bytes".into());
        }
        if name.eq_ignore_ascii_case("referrer-policy") && !strict_referrer(value) {
            return Err(format!("Referrer-Policy is one of {}", REFERRER.join(", ")));
        }
        self.sent(ext, Header::Named(name.into(), value.into()))
    }

    /// `nocache_headers()` for extension `ext`.
    pub(crate) fn nocache(&self, ext: usize) -> Result<(), String> {
        self.sent(ext, Header::Nocache)
    }

    fn sent(&self, ext: usize, header: Header) -> Result<(), String> {
        let cookies = lock(&self.cookies);
        let mut headers = lock(&self.headers);
        if headers.iter().filter(|(by, _)| *by == ext).count() >= MAX_SENT {
            return Err("an extension sends at most 32 headers".into());
        }
        let all = headers.iter().map(|(_, h)| h).chain([&header]);
        if !fits(cookies.iter().map(|(_, set)| set), all) {
            return Err(FULL.into());
        }
        headers.push((ext, header));
        Ok(())
    }

    /// Takes core's callback off or puts it back; whether that changed it.
    pub(crate) fn set_core_removed(&self, callback: (String, String, i32), removed: bool) -> bool {
        let mut all = lock(&self.core_removed);
        if removed {
            all.insert(callback)
        } else {
            all.remove(&callback)
        }
    }

    /// Counts one more try to create an account: refused once the request
    /// created one, and past [`MAX_TRIES`].
    pub(crate) fn try_account(&self) -> Result<(), String> {
        let tried = self.tries.fetch_add(1, Ordering::Relaxed);
        if lock(&self.account).is_some() || tried >= MAX_TRIES {
            return Err("a request creates one account, in at most 10 tries".into());
        }
        Ok(())
    }

    /// Keeps that extension `ext` created the account `id`.
    pub(crate) fn created(&self, ext: usize, id: u64) {
        *lock(&self.account) = Some((ext, id));
    }

    /// Whether extension `ext` created the account `id` in this request.
    pub(crate) fn created_by(&self, ext: usize, id: u64) -> bool {
        *lock(&self.account) == Some((ext, id))
    }

    /// Marks a `post-content` call rendering for the request: none while
    /// one is, so a callback it runs cannot render again.
    pub(crate) fn rendering(&self) -> Option<Rendering<'_>> {
        // A guard made while one runs would clear the mark as it drops.
        match self.rendering.swap(true, Ordering::Relaxed) {
            true => None,
            false => Some(Rendering(&self.rendering)),
        }
    }

    /// The hook the request is running, innermost first.
    pub(crate) fn current(&self) -> Option<String> {
        let current = lock(&self.current);
        current.last().map(|(hook, _)| hook.clone())
    }

    /// `hook` runs from here on, fired `by_host` or by an extension.
    pub(crate) fn entered(&self, hook: &str, by_host: bool) {
        lock(&self.current).push((hook.to_string(), by_host));
    }

    /// Whether the host fired a hook that runs and is `named`: one an
    /// extension fires under a name of core's is no part of the request.
    pub(crate) fn fired_by_host(&self, named: impl Fn(&str) -> bool) -> bool {
        let current = lock(&self.current);
        current
            .iter()
            .any(|(hook, by_host)| *by_host && named(hook))
    }

    /// Notes that `current_user_can()` answered extension `ext` yes.
    pub(crate) fn allow(&self, ext: usize) {
        lock(&self.allowed).insert(ext);
    }

    /// Whether extension `ext` checked a nonce of `user`'s that the request
    /// sent, and a capability they have.
    pub(crate) fn checked(&self, ext: usize, user: u64) -> bool {
        self.vouched(ext, user) && self.allowed(ext)
    }

    /// Whether `current_user_can()` answered extension `ext` yes.
    pub(crate) fn allowed(&self, ext: usize) -> bool {
        lock(&self.allowed).contains(&ext)
    }

    /// Whether extension `ext` answers an `admin_action_` now.
    pub(crate) fn acts(&self, ext: usize) -> bool {
        *lock(&self.acting) == Some(ext)
    }

    /// Notes that extension `ext` checked a nonce of `user`'s that the
    /// request sent.
    pub(crate) fn vouch(&self, ext: usize, user: u64) {
        lock(&self.vouched).insert((ext, user));
    }

    /// Whether extension `ext` checked a nonce of `user`'s that the request
    /// sent.
    pub(crate) fn vouched(&self, ext: usize, user: u64) -> bool {
        lock(&self.vouched).contains(&(ext, user))
    }

    /// Notes that extension `ext` was admitted for its longer call in this
    /// request.
    pub(crate) fn admit_long_call(&self, ext: usize) {
        lock(&self.lengthened).insert(ext);
    }

    /// Whether extension `ext` already had a longer call admitted in this
    /// request.
    pub(crate) fn long_called(&self, ext: usize) -> bool {
        lock(&self.lengthened).contains(&ext)
    }

    /// Counts `bytes` against the most the request may write to kept files:
    /// false, and nothing counted, past it.
    pub(crate) fn charge(&self, bytes: u64) -> bool {
        counted(&self.written, bytes, MAX_WRITTEN)
    }

    /// [`Shared::charge`] of bytes read of files being uploaded.
    pub(crate) fn charge_handled(&self, bytes: u64) -> bool {
        counted(&self.handled, bytes, MAX_HANDLED)
    }

    /// `wp_unique_id( $prefix )`: the prefix and the request's next number.
    pub(crate) fn unique_id(&self, prefix: &str) -> String {
        let mut count = lock(&self.unique);
        *count += 1;
        format!("{prefix}{count}")
    }

    /// `did_action( $hook )`.
    pub(crate) fn did_action(&self, ext: usize, hook: &str) -> u32 {
        let did = lock(&self.did);
        let Some(count) = did.get(hook) else {
            return 0;
        };
        count.readers.get(&ext).copied().unwrap_or(count.shared)
    }

    fn count_action(&self, hook: &str, args: &[Value]) {
        let mut did = lock(&self.did);
        let count = did.entry(hook.to_string()).or_default();
        if hyscribe_model::hooks::saved_option(hook, args).is_none() {
            count.shared += 1;
            return;
        }
        for (ext, extension) in self.extensions.list.iter().enumerate() {
            if told(&extension.grants, hook, args).is_some() {
                *count.readers.entry(ext).or_default() += 1;
            }
        }
    }

    /// `with` over what the extension's image edits used in the request.
    pub(crate) fn edits<T>(&self, ext: usize, with: impl FnOnce(&mut Used) -> T) -> T {
        with(lock(&self.edits).entry(ext).or_default())
    }

    /// The extension's ledger, as it stands.
    fn ledger(&self, ext: usize) -> Ledger {
        self.ledgers
            .get(ext)
            .map(|ledger| lock(ledger).clone())
            .unwrap_or_default()
    }

    /// What all calls of `extension` in the request may use, and one call.
    fn limits(&self, extension: &Extension) -> (Times, Times) {
        if self.background.load(Ordering::Relaxed) && extension.grants.background {
            let whole = Times {
                ran: BACKGROUND,
                wall: BACKGROUND_WALL,
            };
            return (whole, whole);
        }
        let limits = &extension.limits;
        (bounded(limits.request()), bounded(limits.call()))
    }

    /// What is left for a call of `extension`, as its ledger stands.
    fn budget(&self, extension: &Extension, ledger: &Ledger) -> Times {
        let (whole, call) = self.limits(extension);
        whole.less(ledger.spent.so_far()).min(call)
    }

    /// What every extension's calls used so far.
    pub(crate) fn spent(&self) -> Times {
        let mut all = Times::default();
        for ledger in &self.ledgers {
            all += lock(ledger).spent.so_far();
        }
        all
    }

    /// The widget registered last as `id_base` and its extension, one still
    /// running.
    fn own_widget(&self, id_base: &str) -> Option<(usize, &crate::extension::Widget)> {
        let found = self.extensions.widget(id_base);
        let found = found.filter(|(_, extension, _)| !extension.disabled());
        found.map(|(ext, _, widget)| (ext, widget))
    }

    /// Calls one callback of an extension. None when it was not called (it
    /// is running, stopped, disabled, removed it, or an argument cannot
    /// cross) or did not answer (a fault, its own error).
    pub(crate) fn call(
        &self,
        ext: usize,
        callback: u32,
        hook: &str,
        args: &[Value],
        registered: Registered<'_>,
    ) -> Option<Value> {
        self.call_in(&[&self.slots], (ext, callback), hook, args, registered)
            .answer()
    }

    /// The further instances made so far.
    #[cfg(test)]
    pub(crate) fn nested_made(&self) -> usize {
        let made = self.nested.iter().flatten();
        made.filter(|slot| lock(slot).is_some()).count()
    }

    /// [`Shared::call`] in a further instance of the extension when its own
    /// is running, up to [`NESTED_SHORTCODES`] levels: for `do_shortcode()`,
    /// `do_blocks()`, `user_has_cap` where a callback asks for a capability of
    /// its own, the filters of a query of comments a callback renders, and the author field filters (`get_the_author_{$field}`,
    /// `the_author_{$field}`) that `get_the_author_meta()` and
    /// `the_author_meta()` fire while a callback is running.
    fn call_nested(
        &self,
        (ext, callback): (usize, u32),
        hook: &str,
        args: &[Value],
        registered: Registered<'_>,
    ) -> Called {
        let nested = self.nested.iter().map(Vec::as_slice);
        let pools: Vec<&[Mutex<Instance>]> =
            std::iter::once(&self.slots[..]).chain(nested).collect();
        self.call_in(&pools, (ext, callback), hook, args, registered)
    }

    fn longer(
        &self,
        ext: usize,
        grants: &Grants,
        hook: &str,
        registered: Registered<'_>,
    ) -> Option<(Call, bool)> {
        if grants.long_calls.is_empty() || self.long_called(ext) {
            return None;
        }
        let (sent, checked) = match registered {
            Registered::Endpoint(nonce) if grants.long_calls.contains(hook) => {
                (self.site.superglobals(), nonce)
            }
            Registered::Action(_) => {
                let post = self.post.get()?;
                let sent = self.site.superglobals();
                if !post.matches(grants, hook, &sent) {
                    return None;
                }
                (sent, false)
            }
            _ => return None,
        };
        Some((Call::new(&self.long_calls, &sent)?, checked))
    }

    /// [`Shared::call`] in the instance `slots` keeps for the extension.
    fn call_in(
        &self,
        pools: &[&[Mutex<Instance>]],
        (ext, callback): (usize, u32),
        hook: &str,
        args: &[Value],
        registered: Registered<'_>,
    ) -> Called {
        // A slot held is the extension running: it is never entered twice.
        let slot = pools
            .iter()
            .filter_map(|slots| slots.get(ext))
            .find_map(|slot| slot.try_lock().ok());
        let (Some(extension), Some(mut slot)) = (self.extensions.list.get(ext), slot) else {
            // A check that asks itself past the instances is not answered, nor
            // what keeps a comment from a list.
            return if hook == USER_HAS_CAP || COMMENT_CLAUSES.contains(&hook) {
                Called::Unrun
            } else {
                Called::Nothing
            };
        };
        let ledger = self.ledger(ext);
        if removed(&slot, registered) {
            return Called::Nothing;
        }
        // Stopped first: the fault that stopped it here may have disabled it.
        if ledger.stopped {
            return Called::Unrun;
        }
        if extension.disabled() {
            return Called::Nothing;
        }
        let _entered = match depth::enter() {
            Ok(entered) => entered,
            Err(fault) => {
                if !self.too_deep.swap(true, Ordering::Relaxed) && self.tells(extension) {
                    self.report(extension, hook, Some(callback), fault);
                }
                return Called::Unrun;
            }
        };
        let crossing = match lower_all(args, extension.limits.room()) {
            Ok(crossing) => crossing,
            Err(why) => {
                let why = match why {
                    Uncrossed::Unencodable => "an argument does not cross".into(),
                    Uncrossed::TooLarge => format!("its arguments are {TOO_LARGE}"),
                };
                if self.tells(extension) {
                    self.report(extension, hook, Some(callback), Fault::Value(why));
                }
                return Called::Unrun;
            }
        };
        let lowered: Vec<Lowered<'_>> = crossing.iter().map(Crossing::lowered).collect();
        let budget = self.budget(extension, &ledger);
        let export = extension.invoke();
        let ran = self.run::<Args<'_>, Answered>(
            (extension, ext),
            &mut slot,
            (budget, export),
            self.longer(ext, &extension.grants, hook, registered),
            (callback, &lowered),
        );
        let answer = self.settle((extension, ext), hook, Some(callback), ran.map(|(a,)| a));
        match answer.map(lift) {
            Ok(Some(value)) => return Called::Answered(value),
            Ok(None) => {}
            // A collection may be public only after the callback narrows it.
            Err(Fault::Guest(_)) if !rest_query(hook) => return Called::Nothing,
            Err(_) => return Called::Unrun,
        }
        if self.tells(extension) {
            let fault = Fault::Value("its answer does not decode".into());
            self.report(extension, hook, Some(callback), fault);
        }
        Called::Unrun
    }

    /// `call_user_func( $taxonomy->update_count_callback, $terms, $taxonomy )`:
    /// the first callback on `callback` of the running extension that
    /// registered `taxonomy` last, as PHP keeps the latest registration, in
    /// an instance of its own, so it runs also while the extension is in the
    /// call that counts, and only the one the taxonomy names as its
    /// `update_count_callback`. Whether it ran.
    pub(crate) fn count_terms(&self, taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
        let resolved = self.resolved();
        let owner = resolved.owned_taxonomy(taxonomy);
        let extension = owner.and_then(|(ext, _)| self.extensions.list.get(ext));
        let hook = owner.zip(extension);
        let hook = hook.and_then(|((ext, registered), extension)| {
            let named = registered.args.as_array().unwrap_or_default().iter();
            let counter = named
                .into_iter()
                .find(|(key, _)| *key == Key::String("update_count_callback".into()));
            if counter.is_none_or(|(_, name)| name.to_php_string() != callback.as_bytes()) {
                return None;
            }
            let hooks = extension.registered.hooks.iter();
            let hook = hooks.filter(|hook| hook.action && hook.hook == callback);
            hook.min_by_key(|hook| hook.priority)
                .map(|hook| (ext, hook, registered))
        });
        let Some((ext, hook, registered)) = hook else {
            return false;
        };
        let ids = tt_ids.iter().zip(0..);
        let ids = ids.map(|(id, n)| (Key::Int(n), Value::Int(id.cast_signed())));
        let taxonomy_object = wp_taxonomy(registered);
        let args = [Value::Array(ids.collect()), taxonomy_object];
        let outer = lock(&self.counting).replace((ext, taxonomy.to_string(), tt_ids.to_vec()));
        let answer = self.call_in(
            &[&self.counters],
            (ext, hook.callback),
            callback,
            &args,
            Registered::Other,
        );
        *lock(&self.counting) = outer;
        matches!(answer, Called::Answered(_))
    }

    /// `call_user_func( $exporter['callback'], $email_address, $page )` of an
    /// entry of the filter `list`: the first callback on the filter
    /// `callback` of an extension with one on `list` too, so a person's
    /// address goes only where the owner let personal data go.
    fn personal_data(&self, list: &str, callback: &str, args: &[Value]) -> Option<Value> {
        let extensions = self.extensions.list.iter().enumerate();
        let mut found = Vec::new();
        for (ext, extension) in extensions.filter(|(_, extension)| !extension.disabled()) {
            let hooks = || {
                extension
                    .registered
                    .hooks
                    .iter()
                    .filter(|hook| !hook.action)
            };
            if hooks().any(|hook| hook.hook == list) {
                let named = hooks().filter(|hook| hook.hook == callback);
                found.extend(named.map(|hook| (hook.priority, ext, hook.callback)));
            }
        }
        let &(_, ext, number) = found.iter().min_by_key(|(priority, ..)| *priority)?;
        let answer = self.call(ext, number, callback, args, Registered::Other);
        Some(answer.unwrap_or_default())
    }

    /// `wp_add_privacy_policy_content( $name, $text )`, once for the same two.
    pub(crate) fn add_policy_content(&self, name: String, text: String) -> Result<(), String> {
        let mut policies = lock(&self.policies);
        let added = (name, text);
        if added.0.is_empty() || added.1.is_empty() || policies.contains(&added) {
            return Ok(());
        }
        if policies.len() >= MAX_POLICIES {
            return Err(format!(
                "a request takes at most {MAX_POLICIES} policy texts"
            ));
        }
        policies.push(added);
        Ok(())
    }

    /// The `update_count_callback` running, if any.
    pub(crate) fn counting(&self) -> Option<Counting> {
        lock(&self.counting).clone()
    }

    /// The active theme: its place, itself and its `render`.
    fn theme(&self) -> Option<(usize, &Extension, &ComponentExportIndex)> {
        let list = self.extensions.list.iter().enumerate();
        list.into_iter().find_map(|(ext, extension)| {
            extension.render().map(|render| (ext, &**extension, render))
        })
    }

    /// An extension's page template, printed by its callback in the
    /// extension's instance for rendering, as the theme's `render` is.
    fn render_template(&self, included: &Included) -> Result<Vec<u8>, Fault> {
        let Included {
            ext,
            callback,
            file,
        } = included;
        let extension = self.extensions.list.get(*ext);
        let extension = extension.ok_or(Fault::Refused("no extension".into()))?;
        let slot = self.renders.get(*ext).and_then(|slot| slot.try_lock().ok());
        let mut slot = slot.ok_or(Fault::Refused("the extension is rendering".into()))?;
        let ledger = self.ledger(*ext);
        if extension.disabled() {
            return Err(Fault::Disabled);
        }
        if ledger.stopped {
            return Err(Fault::Refused("stopped in this request".into()));
        }
        let _entered = depth::enter()?;
        let args = [Value::String(file.clone().into_bytes())];
        // A file's name always crosses.
        let crossing = lower_all(&args, extension.limits.room()).unwrap_or_default();
        let lowered: Vec<Lowered<'_>> = crossing.iter().map(Crossing::lowered).collect();
        let budget = self.budget(extension, &ledger);
        let export = extension.invoke();
        let ran = self.run::<Args<'_>, Answered>(
            (extension, *ext),
            &mut slot,
            (budget, export),
            None,
            (*callback, &lowered),
        );
        let answer = self.settle((extension, *ext), file, Some(*callback), ran.map(|(a,)| a))?;
        let printed = lift(answer);
        let printed = printed
            .as_ref()
            .and_then(Value::as_bytes)
            .map(<[u8]>::to_vec);
        printed.ok_or(Fault::Value("its template did not print text".into()))
    }

    pub(crate) fn render(&self, file: &str) -> Result<Vec<u8>, Fault> {
        let (ext, extension, export) = self.theme().ok_or(Fault::Refused("no theme".into()))?;
        let slot = self.renders.get(ext).and_then(|slot| slot.try_lock().ok());
        let mut slot = slot.ok_or(Fault::Refused("the theme is rendering".into()))?;
        let ledger = self.ledger(ext);
        if extension.disabled() {
            return Err(Fault::Disabled);
        }
        if ledger.stopped {
            return Err(Fault::Refused("stopped in this request".into()));
        }
        let _entered = depth::enter()?;
        let budget = self.budget(extension, &ledger);
        let ran = self.run::<(&str,), Rendered>(
            (extension, ext),
            &mut slot,
            (budget, export),
            None,
            (file,),
        );
        self.settle((extension, ext), file, None, ran.map(|(a,)| a))
    }

    /// The call itself, in `slot`'s instance, made first if need be, what
    /// it uses outside host calls added to the extension's ledger as it runs.
    fn run<P, R>(
        &self,
        (extension, ext): (&Extension, usize),
        slot: &mut Instance,
        (budget, export): (Times, &ComponentExportIndex),
        longer: Option<(Call, bool)>,
        args: P,
    ) -> Outcome<R>
    where
        P: ComponentNamedList + Lower,
        R: ComponentNamedList + Lift,
    {
        let (mut store, func) = match slot.take() {
            Some((mut store, func)) => {
                begin(&mut store, budget);
                (store, Ok(func))
            }
            None => {
                let spent = self.ledger(ext).spent;
                let (mut store, instance) =
                    extension.instantiate(&self.engine, self.live(ext), (budget, spent));
                let func = instance.and_then(|instance| {
                    let typed = instance.get_typed_func::<P, R>(&mut store, export);
                    typed.map(|typed| *typed.func())
                });
                (store, func)
            }
        };
        store.data_mut().whole = self.limits(extension).0;
        let answer = func.and_then(|func| {
            let ready = longer.map_or(Ok(()), |(call, nonce)| {
                store.data_mut().long_call = Some(call);
                let ticks = store.data_mut().handler_deadline(nonce);
                ticks.map(|ticks| store.set_epoch_deadline(ticks))
            });
            let typed = ready.and_then(|()| func.typed::<P, R>(&store));
            let answer = typed.and_then(|typed| typed.call(&mut store, args));
            answer.map(|answer| (func, answer))
        });
        store.data_mut().chains.clear();
        store.data_mut().transaction = None;
        store.data_mut().meter.finish();
        store.data_mut().long_call = None;
        match answer {
            Ok((func, answer)) => {
                *slot = Some((store, func));
                Ok(answer)
            }
            Err(e) => Err(classify(&e, store.data())),
        }
    }

    /// A call's outcome: a trap, timeout or memory fault stops the
    /// extension for the request and counts, toward disabling it unless the
    /// request is of someone who may not manage plugins, a stall stops it and counts
    /// nothing; its own error is reported.
    fn settle<R>(
        &self,
        (extension, ext): (&Extension, usize),
        hook: &str,
        callback: Option<u32>,
        answer: Outcome<Result<R, String>>,
    ) -> Result<R, Fault> {
        let fault = match answer {
            Ok(Ok(answer)) => return Ok(answer),
            Ok(Err(why)) => Fault::Guest(why),
            Err((kind, fault)) => {
                let ledger = self.ledgers.get(ext);
                let stopped =
                    ledger.is_some_and(|ledger| std::mem::replace(&mut lock(ledger).stopped, true));
                // The time a call inside this one ran out of, told already.
                if stopped && fault == Fault::Timeout {
                    return Err(fault);
                }
                let counted = kind.map(|kind| Counted {
                    at: self.site.now(),
                    kind,
                    hook: hook.to_string(),
                });
                let (told, unrecorded) = match counted {
                    None => (self.tells(extension), None),
                    Some(counted) if self.manages() => (true, extension.count(counted)),
                    Some(counted) => extension.count_visitor(counted),
                };
                if let Some(unrecorded) = unrecorded {
                    self.report(extension, hook, callback, unrecorded);
                }
                if !told {
                    return Err(fault);
                }
                fault
            }
        };
        self.report(extension, hook, callback, fault.clone());
        Err(fault)
    }

    /// Whether the request is the cron's, or of someone who may manage
    /// plugins: a visitor's never decides whether an extension runs.
    fn manages(&self) -> bool {
        self.background.load(Ordering::Relaxed) || self.site.user_can("activate_plugins", &[])
    }

    /// The phase of a store running for extension `ext` in this request.
    fn live(&self, ext: usize) -> Phase {
        Phase::Live {
            site: self.site.clone(),
            shared: self.me.clone(),
            me: ext,
        }
    }

    fn lifecycle(&self, ext: usize, which: Lifecycle, previous: &str) -> Result<(), Fault> {
        let extension = self
            .extensions
            .list
            .get(ext)
            .ok_or(Fault::Refused("no such extension".into()))?;
        if extension.disabled() {
            return Err(Fault::Disabled);
        }
        let Some(export) = extension.lifecycle(which) else {
            return Ok(());
        };
        let _entered = depth::enter()?;
        let budget = bounded(extension.limits.call());
        let (mut store, instance) =
            extension.instantiate(&self.engine, self.live(ext), (budget, Spent::default()));
        store.data_mut().lifecycle = Some(which);
        let answer = instance.and_then(|instance| match which {
            Lifecycle::Upgrade => instance
                .get_typed_func::<Previous<'_>, Done>(&mut store, export)
                .and_then(|upgrade| upgrade.call(&mut store, (previous,))),
            _ => instance
                .get_typed_func::<(), Done>(&mut store, export)
                .and_then(|lifecycle| lifecycle.call(&mut store, ())),
        });
        let name = which.name();
        let fault = match answer {
            Ok((Ok(()),)) => return Ok(()),
            Ok((Err(why),)) => Fault::Guest(why),
            Err(e) => {
                let (kind, fault) = classify(&e, store.data());
                let counted = kind.map(|kind| Counted {
                    at: self.site.now(),
                    kind,
                    hook: name.into(),
                });
                if let Some(unrecorded) = counted.and_then(|counted| extension.count(counted)) {
                    self.report(extension, name, None, unrecorded);
                }
                fault
            }
        };
        self.report(extension, name, None, fault.clone());
        Err(fault)
    }

    /// Keeps a fault; an extension's own errors, which do not stop it, are cut
    /// at [`MAX_ERROR`] and kept [`MAX_ERRORS`] times a request.
    fn report(&self, extension: &Extension, hook: &str, callback: Option<u32>, fault: Fault) {
        let mut reports = lock(&self.reports);
        let fault = match fault {
            Fault::Guest(_) | Fault::Value(_) if reports.len() >= MAX_ERRORS => return,
            Fault::Guest(why) => Fault::Guest(cut(why)),
            fault => fault,
        };
        reports.push(Report {
            extension: extension.slug.to_string(),
            hook: hook.to_string(),
            callback,
            fault,
        });
    }
}

/// `why` within [`MAX_ERROR`] bytes, whole characters kept.
pub(crate) fn cut(mut why: String) -> String {
    why.truncate(why.floor_char_boundary(MAX_ERROR));
    why
}

/// Whether `cap` is a capability of `grants`'s own.
fn owns_cap_grant(grants: &Grants, cap: Option<&Value>) -> bool {
    cap.and_then(|cap| cap.as_bytes())
        .map(String::from_utf8_lossy)
        .is_some_and(|cap| grants.own_capability(&cap))
}

/// Whether one of the list `caps` is a capability of `grants`'s own.
fn owns_any_grant(grants: &Grants, caps: Option<&Value>) -> bool {
    let caps = caps.and_then(Value::as_array).unwrap_or_default();
    caps.iter()
        .any(|(_, cap)| owns_cap_grant(grants, Some(cap)))
}

/// Whether a `map_meta_cap` callback's answer is a list of WordPress's own
/// capabilities: it maps its own capability to core's, never to another.
fn core_caps(answer: Option<&Value>) -> bool {
    let core = |cap: &Value| {
        let cap = cap.as_bytes().map(String::from_utf8_lossy);
        cap.is_some_and(|cap| crate::grants::core_capability(&cap))
    };
    let items = answer.and_then(Value::as_array);
    items.is_some_and(|items| items.iter().all(|(_, cap)| core(cap)))
}

/// The menu entries of `hidden` but those whose page an extension other than
/// the one that hides it added.
fn without_others(
    hidden: impl Iterator<Item = (usize, (String, String))>,
    pages: &[(usize, AdminPage)],
) -> Vec<(String, String)> {
    let others = |ext: usize, slug: &str| {
        let mut pages = pages.iter();
        pages.any(|(of, page)| *of != ext && page.slug == slug)
    };
    hidden
        .filter(|(ext, (_, slug))| !others(*ext, slug))
        .map(|(_, item)| item)
        .collect()
}

/// The admin's filters whose answer it prints as markup, unescaped: footer
/// texts, row actions, plugin links, list columns and views, post states,
/// bulk actions, media fields, the editor's notices and its markup, the
/// default avatars, avatars, the title's placeholder, the editor's own
/// styles (`editor_css`), the media library's data, which its templates
/// print, the privacy tools' pages and names, whose messages their script
/// inserts, and the texts of posts, comments and terms a screen shows.
const ADMIN_MARKUP_FILTERS: [&str; 37] = [
    "admin_footer_text",
    "update_footer",
    "plugin_row_meta",
    "display_post_states",
    "display_media_states",
    "attachment_fields_to_edit",
    "media_meta",
    "post_updated_messages",
    "bulk_post_updated_messages",
    "term_updated_messages",
    "admin_post_thumbnail_html",
    "the_editor",
    "dashboard_glance_items",
    "screen_settings",
    "default_avatar_select",
    "avatar_defaults",
    "get_avatar",
    "pre_get_avatar",
    "enter_title_here",
    "wp_editor_settings",
    "wp_prepare_attachment_for_js",
    "wp_privacy_personal_data_exporters",
    "wp_privacy_personal_data_erasers",
    "wp_privacy_personal_data_export_page",
    "wp_privacy_personal_data_erasure_page",
    "the_title",
    "the_content",
    "the_excerpt",
    "get_the_excerpt",
    "comment_text",
    "comment_excerpt",
    "comment_author",
    "get_comment_author",
    "get_comment_author_link",
    "term_name",
    "term_description",
    "widget_title",
];

/// The admin's filters whose answer is a script or names one: kses cannot
/// make such an answer safe, so a held one is not taken.
const ADMIN_SCRIPT_FILTERS: [&str; 3] = [
    "script_loader_tag",
    "mce_external_plugins",
    "wp_inline_script_attributes",
];

/// The filters whose answer keeps the setting given back from the value it
/// was handed where held: the editor's canvas runs the script tags of
/// `__unstableResolvedAssets`, and an avatar prints `extra_attr` as it is.
/// Kses would damage the other settings, patterns and styles among them.
const ADMIN_KEPT: [(&str, &str); 3] = [
    ("block_editor_settings_all", "__unstableResolvedAssets"),
    ("pre_get_avatar_data", "extra_attr"),
    ("get_avatar_data", "extra_attr"),
];

/// The setting [`ADMIN_KEPT`] keeps of `hook`'s answers.
fn kept_setting(hook: &str) -> Option<&'static str> {
    let kept = ADMIN_KEPT.iter().find(|(named, _)| *named == hook);
    kept.map(|(_, setting)| *setting)
}

/// What is taken of a held `answer` to `hook`, which was handed `given`:
/// nothing of a script's filter, so the value stays as it was; for one of
/// [`ADMIN_KEPT`] the answer with the setting of `given`; else what `markup`
/// makes of it.
fn admin_answer(
    hook: &str,
    given: Option<&Value>,
    answer: Value,
    markup: impl FnOnce(Value) -> Value,
) -> Option<Value> {
    if ADMIN_SCRIPT_FILTERS.contains(&hook) {
        return None;
    }
    Some(match kept_setting(hook) {
        Some(setting) => setting_kept(setting, given, answer),
        None => markup(answer),
    })
}

/// `answer` with the entry `setting` of `given` in place of its own, and
/// without one where `given` has none.
fn setting_kept(setting: &str, given: Option<&Value>, answer: Value) -> Value {
    let Value::Array(entries) = answer else {
        return answer;
    };
    let key = Key::String(setting.as_bytes().to_vec());
    let mut kept = given.and_then(|given| given.get_str(setting)).cloned();
    let mut entries: Vec<(Key, Value)> = entries
        .into_iter()
        .filter_map(|(at, value)| match at == key {
            true => kept.take().map(|kept| (at, kept)),
            false => Some((at, value)),
        })
        .collect();
    if let Some(kept) = kept {
        entries.push((key, kept));
    }
    Value::Array(entries)
}

/// Whether the admin prints `hook`'s answer as markup: one of
/// [`ADMIN_MARKUP_FILTERS`], `*_row_actions`, `plugin_action_links*`,
/// `manage_*_columns`, `manage_*_custom_column`, `views_*` or
/// `bulk_actions-*`.
fn admin_markup_filter(hook: &str) -> bool {
    let manage = hook.strip_prefix("manage_");
    ADMIN_MARKUP_FILTERS.contains(&hook)
        || hook.ends_with("_row_actions")
        || hook.starts_with("plugin_action_links")
        || hook.starts_with("views_")
        || hook.starts_with("bulk_actions-")
        || manage.is_some_and(|rest| rest.ends_with("_columns") || rest.ends_with("_custom_column"))
}

/// Whether `hook` is a `get_the_author_{$field}` or `the_author_{$field}`
/// filter, which `get_the_author_meta()` and `the_author_meta()` fire while
/// an extension's callback is running.
fn author_field_filter(hook: &str) -> bool {
    hook.starts_with("get_the_author_") || hook.starts_with("the_author_")
}

/// Whether the extension removed this callback in the request.
fn removed(slot: &Instance, registered: Registered<'_>) -> bool {
    let Some((store, _)) = slot else {
        return false;
    };
    let state = store.data();
    match registered {
        Registered::Hook(hook) | Registered::Action(hook) => {
            let key = (hook.hook.clone(), hook.callback, hook.priority);
            state.removed.contains(&key)
        }
        Registered::Shortcode(tag) => state.removed_shortcodes.contains(tag),
        Registered::Other | Registered::Endpoint(_) => false,
    }
}

/// Adds `bytes` to `count` unless that passes `most`: whether it did.
fn counted(count: &Mutex<u64>, bytes: u64, most: u64) -> bool {
    let mut count = lock(count);
    let total = count.saturating_add(bytes);
    let within = total <= most;
    if within {
        *count = total;
    }
    within
}

#[cfg(test)]
mod tests;

/// The `WP_Taxonomy` a count callback is handed: the arguments the taxonomy
/// was registered with, and its `name`, `object_type` and `hierarchical`.
fn wp_taxonomy(registered: &Taxonomy) -> Value {
    let given = registered.args.as_array().unwrap_or_default();
    let named = |key: &Key| matches!(key, Key::String(key) if [&b"name"[..], b"object_type", b"hierarchical"].contains(&key.as_slice()));
    let mut properties: Vec<(Key, Value)> = given
        .iter()
        .filter(|(key, _)| !named(key))
        .cloned()
        .collect();
    let hierarchical = given.iter().any(|(key, value)| {
        matches!(key, Key::String(key) if key == b"hierarchical") && !value.is_empty()
    });
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let types = registered.object_types.iter().zip(0..);
    let types = types.map(|(name, n)| (Key::Int(n), text(name)));
    properties.extend([
        (Key::String("name".into()), text(&registered.name)),
        (
            Key::String("object_type".into()),
            Value::Array(types.collect()),
        ),
        (
            Key::String("hierarchical".into()),
            Value::Bool(hierarchical),
        ),
    ]);
    Value::Object {
        class: b"WP_Taxonomy".to_vec(),
        properties,
    }
}
