// SPDX-License-Identifier: AGPL-3.0-or-later

//! The SDK's host functions (`hyscribe:sdk@0.10.0`, ADR 0022, 0023 and 0025). Each checks
//! its grant in the store's state before it touches anything, and answers
//! `sdk-error.denied` otherwise; registrations are taken in `init` only,
//! and everything else in a request only.

use std::collections::BTreeSet;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use hyscribe_kses::{
    esc_attr, esc_url, esc_url_protocols, esc_url_raw, esc_url_raw_protocols, wp_strip_all_tags,
};
use hyscribe_model::block_templates::{self, RegisteredPart, RegisteredTemplate};
use hyscribe_model::hooks::BlockPiece;
use hyscribe_model::image_sizes::{self, AddedSize};
use hyscribe_phpser::{
    Key, Value, add_query_arg, json_decode, json_decode_objects, json_encode, lookup, php_trim,
    remove_query_arg,
};
use hyscribe_sqlcheck::{
    Bounds, CheckedStatement, Kind, Policy, Prepared, Refused, Shown, Unanswered, check, prepare,
};
use wasmtime::component::types::ComponentFunc;
use wasmtime::component::{ComponentType, Lift, Linker, Lower, Val};
use wasmtime::{AsContextMut, StoreContextMut, Trap};

use crate::clock::Times;
use crate::extension::{
    BarNode, Block, BoxEvent, DashboardWidget, Endpoint, Field, HelpTab, Hook, MAX_META_BOXES,
    MAX_PAGE_TEMPLATES, MAX_WIDGETS, MetaBox, MetaKey, PageTemplate, Registered, Registrations,
    Route, Rule, Section, Tag, Taxonomy, TemplateFile, Widget,
};
use crate::grants::{
    CORE_SETTINGS_SCREENS, MAX_POST_STATUSES, plain_name, relative, secret_user_meta,
};
use crate::host::{Chain, InitRead, Lifecycle, Phase, State, Transaction};
use crate::images;
use crate::lists::{self, Unlisted, UserList};
use crate::long_calls::Wait;
use crate::manifest::replaced_folder;
use crate::random;
use crate::request::{Answer as Reply, COMMENT_CLAUSES, Cookie, Fired, Shared, lock};
use crate::supports::{self, Change};
use crate::value::{Lifted, TEXT, TOO_LARGE, Uncrossed, lift, lift_all, lower, lower_within};
use crate::{
    AdminPage, Asset, AssetCall, AssetKind, AttachmentCall, Begun, Caps, Column, ContextCall,
    CustomizeKind, DateCall, Found, Grants, Incoming, Index, Kept, KeptCall, MAX_EXPANDED, Mark,
    Message, NewPost, NotDone, ObjectKind, Outgoing, OwnStatus, OwnTaxonomy, OwnType, Part, Post,
    Removal, SavedPost, ScriptModule, Setting, SignedOn, Site, Store, Stored, TermCall, Termed,
    ThemeCall, TypeTemplates, Unkept, Unmade, Unread, UploadAsk,
};

/// Why the host refused or failed a call (`types.sdk-error`).
#[derive(ComponentType, Lower, Clone, Debug, PartialEq, Eq)]
#[component(variant)]
pub(crate) enum SdkError {
    #[component(name = "denied")]
    Denied(String),
    #[component(name = "invalid")]
    Invalid(String),
    #[component(name = "failed")]
    Failed(String),
}

/// `hooks.hook-kind`.
#[derive(ComponentType, Lift, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
enum HookKind {
    #[component(name = "action")]
    Action,
    #[component(name = "filter")]
    #[allow(dead_code, reason = "lifted from the guest, never built by the host")]
    Filter,
}

/// `hooks.link`: the caller's own callback, or a run of others' as a step.
#[derive(ComponentType, Lower, Debug, PartialEq, Eq)]
#[component(variant)]
enum Link {
    #[component(name = "mine")]
    Mine(u32),
    #[component(name = "others")]
    Others(u32),
}

/// `current-screen.screen`: `get_current_screen()` (SDK 0.10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentScreen {
    /// `id`.
    pub id: String,
    /// `base`.
    pub base: String,
    /// `action`, `add` or empty.
    pub action: String,
    /// `post_type`, empty for none.
    pub post_type: String,
    /// `taxonomy`, empty for none.
    pub taxonomy: String,
    /// `is_block_editor`.
    pub is_block_editor: bool,
}

/// `admin.piece`: the host's markup, or a callback of the extension's own
/// with its argument as JSON.
#[derive(ComponentType, Lower, Debug, PartialEq, Eq)]
#[component(variant)]
pub(crate) enum Piece {
    #[component(name = "markup")]
    Markup(Vec<u8>),
    #[component(name = "call")]
    Call((u32, String)),
}

/// `rest.route`, and SDK 0.9's `schema` and `override` beside it (empty
/// and false through `rest.register`).
struct RouteIn {
    namespace: String,
    path: String,
    methods: Vec<String>,
    callback: u32,
    permission: u32,
    args: String,
    allow_batch: bool,
    schema: String,
    replace: bool,
}

// The records cross as `Val`s, whose shape the linker has checked: field
// by field, in the WIT's order.

/// A record's fields, by position.
fn fields(value: Option<&Val>) -> &[(String, Val)] {
    match value {
        Some(Val::Record(fields)) => fields,
        _ => &[],
    }
}

fn field(fields: &[(String, Val)], n: usize) -> Option<&Val> {
    fields.get(n).map(|(_, value)| value)
}

fn text(value: Option<&Val>) -> String {
    match value {
        Some(Val::String(text)) => text.clone(),
        _ => String::new(),
    }
}

/// A list's items.
fn items(value: Option<&Val>) -> &[Val] {
    match value {
        Some(Val::List(items)) => items,
        _ => &[],
    }
}

fn texts(value: Option<&Val>) -> Vec<String> {
    items(value).iter().map(|item| text(Some(item))).collect()
}

fn id(value: Option<&Val>) -> u64 {
    match value {
        Some(Val::U64(id)) => *id,
        _ => 0,
    }
}

fn number(value: Option<&Val>) -> u32 {
    match value {
        Some(Val::U32(n)) => *n,
        _ => 0,
    }
}

fn route_in(params: &[Val]) -> RouteIn {
    let fields = fields(params.first());
    RouteIn {
        namespace: text(field(fields, 0)),
        path: text(field(fields, 1)),
        methods: texts(field(fields, 2)),
        callback: number(field(fields, 3)),
        permission: number(field(fields, 4)),
        args: text(field(fields, 5)),
        allow_batch: matches!(field(fields, 6), Some(Val::Bool(true))),
        schema: String::new(),
        replace: false,
    }
}

/// `rest-routes.register`'s route, schema and `override`.
fn route_options_in(params: &[Val]) -> RouteIn {
    let replace = matches!(params.get(2), Some(Val::Bool(true)));
    RouteIn {
        schema: text(params.get(1)),
        replace,
        ..route_in(params)
    }
}

fn message(params: &[Val]) -> Message {
    let fields = fields(params.first());
    Message {
        to: texts(field(fields, 0)),
        subject: text(field(fields, 1)),
        body: text(field(fields, 2)),
        headers: texts(field(fields, 3)),
        attachments: texts(field(fields, 4)),
    }
}

fn asset(params: &[Val]) -> Asset {
    let fields = fields(params.first());
    let kind = match field(fields, 0) {
        Some(Val::Enum(kind)) if kind == "style" => AssetKind::Style,
        _ => AssetKind::Script,
    };
    let version = match field(fields, 4) {
        Some(Val::Option(Some(version))) => Some(text(Some(version))),
        _ => None,
    };
    Asset {
        kind,
        handle: text(field(fields, 1)),
        src: text(field(fields, 2)),
        deps: texts(field(fields, 3)),
        version,
        placement: text(field(fields, 5)),
    }
}

/// `theme-setup.templates`' list of `template-file` records.
fn template_files(params: &[Val]) -> Vec<TemplateFile> {
    let file = |item: &Val| {
        let fields = fields(Some(item));
        let name = match field(fields, 1) {
            Some(Val::Option(Some(name))) => Some(text(Some(name))),
            _ => None,
        };
        TemplateFile {
            file: text(field(fields, 0)),
            name,
            post_types: texts(field(fields, 2)),
        }
    };
    items(params.first()).iter().map(file).collect()
}

fn post_val(post: Post) -> Val {
    let text = |name: &str, text: String| (name.to_string(), Val::String(text));
    Val::Record(vec![
        ("id".into(), Val::U64(post.id)),
        text("post-type", post.post_type),
        text("status", post.status),
        ("author".into(), Val::U64(post.author)),
        ("parent".into(), Val::U64(post.parent)),
        ("menu-order".into(), Val::S32(post.menu_order)),
        text("name", post.name),
        text("title", post.title),
        text("content", post.content),
        text("excerpt", post.excerpt),
        text("date-gmt", post.date_gmt),
        text("modified-gmt", post.modified_gmt),
    ])
}

fn screen_val(screen: CurrentScreen) -> Val {
    let text = |name: &str, text: String| (name.to_string(), Val::String(text));
    Val::Record(vec![
        text("id", screen.id),
        text("base", screen.base),
        text("action", screen.action),
        text("post-type", screen.post_type),
        text("taxonomy", screen.taxonomy),
        ("is-block-editor".into(), Val::Bool(screen.is_block_editor)),
    ])
}

fn found_val(found: Found) -> Val {
    Val::Record(vec![
        (
            "posts".into(),
            Val::List(found.posts.into_iter().map(post_val).collect()),
        ),
        ("total".into(), Val::U64(found.total)),
        ("max-pages".into(), Val::U32(found.max_pages)),
    ])
}

/// `result<T, sdk-error>` as a `Val`, none for `result<_, sdk-error>`.
fn result_val(result: Result<Option<Val>, SdkError>) -> Val {
    let error = |e| {
        let (case, why) = match e {
            SdkError::Denied(why) => ("denied", why),
            SdkError::Invalid(why) => ("invalid", why),
            SdkError::Failed(why) => ("failed", why),
        };
        Some(Box::new(Val::Variant(
            case.into(),
            Some(Box::new(Val::String(why))),
        )))
    };
    Val::Result(result.map(|value| value.map(Box::new)).map_err(error))
}

/// Begins a host call: its time counts as the host's and what it waits for
/// ends with a longer call's own time.
fn enter(state: &mut State) -> wasmtime::Result<Option<Wait>> {
    state.within_page()?;
    state.meter.host_entered();
    state.within_call().map(|()| state.wait())
}

/// A host function of `Val`s: its one result from the store and its
/// params, its time counted as the host's. Every host function is made by
/// this or [`timed`], so none runs past the page ([`State::within_page`]).
fn dynamic(
    answer: impl Fn(&mut State, &[Val]) -> Val + Send + Sync + 'static,
) -> impl Fn(Cx<'_>, ComponentFunc, &[Val], &mut [Val]) -> wasmtime::Result<()> + Send + Sync + 'static
{
    move |mut cx, _, params, results| {
        let _wait = enter(cx.data_mut())?;
        let value = answer(cx.data_mut(), params);
        let slots = results.iter_mut().zip([value]);
        slots.for_each(|(result, value)| *result = value);
        resume(&mut cx)
    }
}

/// A typed host function whose time counts as the host's, not the call's.
fn timed<P, R>(
    call: impl Fn(Cx<'_>, P) -> wasmtime::Result<R> + Send + Sync + 'static,
) -> impl Fn(Cx<'_>, P) -> wasmtime::Result<R> + Send + Sync + 'static {
    move |mut cx, params| {
        let _wait = enter(cx.data_mut())?;
        let answer = call(cx.as_context_mut(), params);
        resume(&mut cx)?;
        answer
    }
}

fn may_write(state: &State) -> Result<(), SdkError> {
    if state.in_post_commit() {
        return Err(failed(
            "no further write or HTTP request may start after the call's time ended".into(),
        ));
    }
    Ok(())
}

/// Whether a write call's `Ok` answer represents a completed write rather
/// than a `WP_Error` refusal.
trait Committed {
    fn committed(&self) -> bool {
        true
    }
}

impl Committed for () {}
impl Committed for bool {}
impl Committed for u32 {}
impl Committed for u64 {}
impl Committed for Option<u64> {}
impl Committed for Lifted {}
impl<T, E> Committed for Result<T, E> {
    fn committed(&self) -> bool {
        self.is_ok()
    }
}

/// A host function that writes without a database commit, begins a
/// transaction, or sends an HTTP request: refused during post-commit grace.
fn guarded<P, T>(
    call: impl Fn(Cx<'_>, P) -> Answer<T> + Send + Sync + 'static,
) -> impl Fn(Cx<'_>, P) -> Answer<T> + Send + Sync + 'static {
    timed(move |cx: Cx<'_>, params: P| {
        if let Err(err) = may_write(cx.data()) {
            return answer(Err(err));
        }
        call(cx, params)
    })
}

/// A host function that writes to the database and commits by itself when no
/// transaction is open.
fn committing<P, T: Committed>(
    call: impl Fn(Cx<'_>, P) -> Answer<T> + Send + Sync + 'static,
) -> impl Fn(Cx<'_>, P) -> Answer<T> + Send + Sync + 'static {
    timed(move |mut cx: Cx<'_>, params: P| {
        if let Err(err) = may_write(cx.data()) {
            return answer(Err(err));
        }
        let autocommit = cx.data().transaction.is_none();
        let ran = call(cx.as_context_mut(), params);
        if autocommit && matches!(&ran, Ok((Ok(value),)) if value.committed()) {
            cx.data_mut().after_commit();
        }
        ran
    })
}

fn resume(cx: &mut Cx<'_>) -> wasmtime::Result<()> {
    if cx.data().long_call.is_some() {
        let ticks = cx.data_mut().deadline(false)?;
        cx.set_epoch_deadline(ticks);
    }
    cx.data_mut().meter.host_left();
    Ok(())
}

type Cx<'a> = StoreContextMut<'a, State>;
type Answer<T> = wasmtime::Result<(Result<T, SdkError>,)>;

fn answer<T>(result: Result<T, SdkError>) -> Answer<T> {
    Ok((result,))
}

pub(crate) fn denied(why: String) -> SdkError {
    SdkError::Denied(why)
}

pub(crate) fn failed(why: String) -> SdkError {
    SdkError::Failed(why)
}

/// A store's request: its site, its shared state, the extension's place.
pub(crate) type Live<'a> = (&'a Arc<dyn Site>, Arc<Shared>, usize);

const IN_INIT: &str = "registered in init only";
const IN_REQUEST: &str = "runs in a request, not in init";
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];

/// The headers the client sets itself, which an extension's request does not.
const OWN_HEADERS: [&str; 11] = [
    "accept-encoding",
    "connection",
    "content-length",
    "expect",
    "host",
    "keep-alive",
    "proxy-authorization",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
];

impl State {
    /// The request this store runs in: its site, its shared state and the
    /// extension's place in it.
    pub(crate) fn live(&self) -> Result<Live<'_>, SdkError> {
        match &self.phase {
            Phase::Live { site, shared, me } => shared
                .upgrade()
                .map(|shared| (site, shared, *me))
                .ok_or(SdkError::Failed("the request ended".into())),
            Phase::Init => Err(SdkError::Failed(IN_REQUEST.into())),
        }
    }

    fn site(&self) -> Result<&Arc<dyn Site>, SdkError> {
        self.live().map(|(site, _, _)| site)
    }

    /// The site a read of the extension's own data runs on: the request's,
    /// or in `init`, with `[init] reads` approved, the site it loads on.
    /// Where `init` has no such grant the call answers as every call that
    /// runs in a request does.
    fn reading_site(&self) -> Result<&Arc<dyn Site>, SdkError> {
        match &self.phase {
            Phase::Live { site, .. } => Ok(site),
            Phase::Init => {
                self.grants
                    .init_read()
                    .map_err(|_| SdkError::Failed(IN_REQUEST.into()))?;
                self.init_site
                    .as_ref()
                    .ok_or(SdkError::Failed("init loads on no site".into()))
            }
        }
    }

    fn registering(&mut self) -> Result<&mut Registrations, SdkError> {
        match self.phase {
            Phase::Init => Ok(&mut self.registered),
            Phase::Live { .. } => Err(SdkError::Denied(IN_INIT.into())),
        }
    }

    /// Whether a registration `check` lets through goes ahead: `false` when
    /// only the manifest declares it, its item withheld by the site, so it
    /// is dropped and `init` goes on (ADR 0032); denied when the manifest
    /// does not declare it at all.
    fn admit(&self, check: impl Fn(&Grants) -> Result<(), String>) -> Result<bool, SdkError> {
        match check(&self.grants) {
            Ok(()) => Ok(true),
            Err(why) => check(&self.declared)
                .map(|()| false)
                .map_err(|_| denied(why)),
        }
    }

    /// A registration [`State::admit`] dropped: answered as made, in `init` only.
    fn dropped(&mut self) -> Result<(), SdkError> {
        self.registering().map(drop)
    }

    /// Whether the extension has a post type to read: granted, or public.
    fn readable(&self, site: &Arc<dyn Site>, post_type: &str) -> Result<(), SdkError> {
        if site.public_post_type(post_type) {
            Ok(())
        } else {
            self.grants.post_type(post_type).map_err(denied)
        }
    }
}

fn json(text: &str) -> Result<Value, SdkError> {
    json_decode(text.as_bytes()).ok_or(SdkError::Invalid("not JSON".into()))
}

/// Whether `values` are small enough to decode: at most [`MAX_ARGS`] bytes in
/// all, and in their JSON at most [`MAX_LIST`] separators outside strings, so
/// no list or object grows past [`MAX_LIST`] entries before it is walked.
fn crossed_within(values: &[&Lifted], what: &str) -> Result<(), SdkError> {
    if values.iter().map(|value| value.3.len()).sum::<usize>() > MAX_ARGS {
        return Err(SdkError::Invalid(format!(
            "{what} is at most {MAX_ARGS} bytes"
        )));
    }
    let mut separators = 0usize;
    for value in values
        .iter()
        .filter(|value| value.0 == crate::value::Kind::Json)
    {
        let (mut quoted, mut escaped) = (false, false);
        for byte in value.3.bytes() {
            match (quoted, escaped, byte) {
                (true, true, _) => escaped = false,
                (true, false, b'\\') => escaped = true,
                (true, false, b'"') => quoted = false,
                (false, _, b'"') => quoted = true,
                (false, _, b',') => separators += 1,
                _ => {}
            }
        }
    }
    listed(separators.saturating_add(1), what)
}

pub(crate) fn lifted(value: Lifted) -> Result<Value, SdkError> {
    lift(value).ok_or(SdkError::Invalid("a value that does not decode".into()))
}

pub(crate) fn lifted_all(values: Vec<Lifted>) -> Result<Vec<Value>, SdkError> {
    lift_all(values).ok_or(SdkError::Invalid("a value that does not decode".into()))
}

fn crossed(value: &Value) -> Result<Lifted, SdkError> {
    let crossing = lower(value).ok_or(SdkError::Failed("a value that does not cross".into()))?;
    let (kind, int, float, text) = crossing.lowered();
    Ok((kind, int, float, text.to_owned()))
}

fn add(
    state: &mut State,
    (hook, kind, callback, priority, accepted_args): (String, HookKind, u32, i32, u32),
) -> Result<(), SdkError> {
    let action = kind == HookKind::Action;
    within(MAX_NAME, "a hook name", &[&hook])?;
    if !state.admit(|grants| grants.hook(&hook, action))? {
        return state.dropped();
    }
    room(state, &always, |r| r.hooks.len(), MAX_HOOKS, "hooks")?
        .hooks
        .push(Hook {
            hook,
            action,
            callback,
            priority,
            accepted_args,
        });
    Ok(())
}

fn remove(state: &mut State, (hook, callback, priority): (String, u32, i32)) -> bool {
    let matches = |added: &Hook| {
        added.hook == hook && added.callback == callback && added.priority == priority
    };
    if let Ok(registered) = state.registering() {
        let before = registered.hooks.len();
        registered.hooks.retain(|added| !matches(added));
        return registered.hooks.len() != before;
    }
    let own = state.live().is_ok_and(|(_, shared, me)| {
        let extension = shared.extensions.list.get(me);
        extension.is_some_and(|extension| extension.registered.hooks.iter().any(matches))
    });
    own && state.removed.insert((hook, callback, priority))
}

/// Core's `the_content`, `wp_head`, publish and image block callbacks an
/// extension may take off and put back, at PHP's priorities: none of them a
/// check.
const CORE_FILTERS: [(&str, &str, i32); 18] = [
    ("set_comment_cookies", "wp_set_comment_cookies", 10),
    ("wp_head", "_wp_render_title_tag", 1),
    ("wp_head", "_block_template_render_title_tag", 1),
    ("wp_head", "feed_links_extra", 3),
    ("wp_head", "rel_canonical", 10),
    ("wp_head", "wp_site_icon", 99),
    ("the_content", "do_blocks", 9),
    ("the_content", "wptexturize", 10),
    ("the_content", "wpautop", 10),
    ("the_content", "shortcode_unautop", 10),
    ("the_content", "wp_replace_insecure_home_url", 10),
    ("the_content", "do_shortcode", 11),
    ("the_content", "capital_p_dangit", 11),
    ("the_content", "wp_filter_content_tags", 12),
    ("the_content", "convert_smilies", 20),
    ("publish_post", "_delete_option_fresh_site", 0),
    ("publish_page", "_delete_option_fresh_site", 0),
    (
        "render_block_core/image",
        "block_core_image_render_lightbox",
        15,
    ),
];

/// The hooks of [`CORE_FILTERS`] that are actions, granted as such.
const CORE_ACTIONS: [&str; 4] = [
    "wp_head",
    "publish_post",
    "publish_page",
    "set_comment_cookies",
];

/// Core's callbacks (hook, function) WordPress no longer adds, which
/// plugins still take off: `remove_filter()` answers false, and adding one
/// back is not ported.
const DETACHED: [(&str, &str); 1] = [("wp_head", "adjacent_posts_rel_link_wp_head")];

/// `remove_filter()` and `add_filter()` of core's own callback, answered as
/// PHP answers: whether it changed.
fn core_filter(
    state: &State,
    (hook, function, priority): (String, String, i32),
    remove: bool,
) -> Result<bool, SdkError> {
    state
        .grants
        .hook(&hook, CORE_ACTIONS.contains(&hook.as_str()))
        .map_err(denied)?;
    if remove && DETACHED.contains(&(hook.as_str(), function.as_str())) {
        return Ok(false);
    }
    if !CORE_FILTERS.contains(&(hook.as_str(), function.as_str(), priority)) {
        return Err(SdkError::Invalid(format!(
            "{function} at {priority} is not a callback of core's on {hook} that an extension may change"
        )));
    }
    state
        .live()
        .map(|(_, shared, _)| shared.set_core_removed((hook, function, priority), remove))
}

fn chain(state: &mut State, hook: String) -> Result<(u64, Vec<Link>), SdkError> {
    within(MAX_NAME, "a hook name", &[&hook])?;
    if state.grants.is_sensitive(&hook) {
        state.grants.hook(&hook, true).map_err(denied)?;
    }
    let (_, shared, me) = state.live()?;
    let (mut links, mut steps) = (Vec::new(), Vec::<Vec<(usize, usize)>>::new());
    let entries = shared.chain(&hook).iter();
    let found =
        entries.filter_map(|&entry| shared.extensions.hook(entry).map(|hook| (entry, hook)));
    for (entry, registered) in found {
        if entry.0 == me {
            let key = (hook.clone(), registered.callback, registered.priority);
            if !state.removed.contains(&key) {
                links.push(Link::Mine(registered.callback));
            }
            continue;
        }
        match (links.last(), steps.last_mut()) {
            (Some(Link::Others(_)), Some(step)) => step.push(entry),
            _ => {
                links.push(Link::Others(u32::try_from(steps.len()).unwrap_or(u32::MAX)));
                steps.push(vec![entry]);
            }
        }
    }
    // Kept once a call however often it is asked for, and only with steps to run.
    let known = |chain: &&Chain| chain.hook == hook && chain.steps == steps;
    if let Some(chain) = state.chains.iter().find(known) {
        return Ok((chain.token, links));
    }
    state.next_token += 1;
    let token = state.next_token;
    if !steps.is_empty() {
        state.chains.push(Chain { token, hook, steps });
    }
    Ok((token, links))
}

/// Runs a step of a chain, answering its first argument as filters leave it,
/// or what its actions print.
fn run_step(
    state: &State,
    (token, step, args): (u64, u32, Vec<Lifted>),
    fired: Fired,
) -> Result<Lifted, SdkError> {
    let (_, shared, _) = state.live()?;
    let chain = state.chains.iter().find(|chain| chain.token == token);
    let chain = chain.ok_or(SdkError::Invalid("no such chain in this call".into()))?;
    let entries = chain.steps.get(step as usize);
    let entries = entries.ok_or(SdkError::Invalid("no such step".into()))?;
    let mut args = lifted_all(args)?;
    let printed = shared.fire(&chain.hook, entries, &mut args, fired);
    crossed(&match fired {
        Fired::PrintStep => Value::String(printed),
        _ => args.into_iter().next().unwrap_or_default(),
    })
}

/// The options and transients `init` reads, each kept once with its value for
/// as long as the extension is loaded.
const MAX_INIT_READS: usize = 1024;

fn keep_read(state: &mut State, name: &str, read: InitRead) -> Result<(), SdkError> {
    within(MAX_NAME, "the name of what init reads", &[name])?;
    if state.init_reads.contains(&read) {
        return Ok(());
    }
    if state.init_reads.len() >= MAX_INIT_READS {
        return Err(SdkError::Invalid(format!(
            "init reads at most {MAX_INIT_READS} options and transients"
        )));
    }
    state.init_reads.push(read);
    Ok(())
}

/// `get_option( $name )`; in `init`, from the site the extension loads
/// on, the read kept so a change to the option loads it again, or none
/// where it loads on no site. A missing option has the default it was
/// registered with, in `init` by the extension itself.
fn get_option(state: &mut State, name: &str) -> Result<Option<Lifted>, SdkError> {
    state.grants.option_read(name).map_err(denied)?;
    let value = match &state.phase {
        Phase::Live { .. } => state.site()?.get_option(name).map_err(failed)?,
        Phase::Init => {
            let site = state.init_site.as_ref();
            let value = site.map(|site| site.get_option(name)).transpose();
            let value = value.map_err(failed)?.flatten();
            keep_read(
                state,
                name,
                InitRead::Option(name.to_string(), value.clone()),
            )?;
            value
        }
    };
    let value = value.or_else(|| match &state.phase {
        Phase::Live { shared, .. } => shared
            .upgrade()
            .and_then(|shared| shared.option_default(name)),
        Phase::Init => registered_default(state.registered.settings.iter(), name),
    });
    value.as_ref().map(crossed).transpose()
}

/// The default of the last of `settings` for the option `name`.
pub(crate) fn registered_default<'a>(
    mut settings: impl DoubleEndedIterator<Item = &'a Setting>,
    name: &str,
) -> Option<Value> {
    let last = settings.rfind(|setting| setting.option == name)?;
    last.args.get_str("default").cloned()
}

fn set_option(
    state: &State,
    (name, value, autoload): (String, Lifted, Option<bool>),
    add: bool,
) -> Result<bool, SdkError> {
    state.grants.option(&name).map_err(denied)?;
    let site = state.site()?;
    let value = lifted(value)?;
    if add {
        site.add_option(&name, value, autoload).map_err(failed)
    } else {
        site.update_option(&name, value, autoload).map_err(failed)
    }
}

fn delete_option(state: &State, name: &str) -> Result<bool, SdkError> {
    state.grants.option(name).map_err(denied)?;
    state.site()?.delete_option(name).map_err(failed)
}

/// A date function's answer: no grant, as every page shows dates.
fn date(state: &State, call: DateCall) -> Result<Value, SdkError> {
    state.site()?.date(&call).map_err(failed)
}

/// A date function's answer as text.
fn date_text(state: &State, call: DateCall) -> Result<String, SdkError> {
    date(state, call).map(|date| String::from_utf8_lossy(&date.to_php_string()).into_owned())
}

/// `mysql2date()`'s answer: none for `false`.
fn mysql2date(state: &State, call: DateCall) -> Result<Option<Lifted>, SdkError> {
    let date = date(state, call)?;
    let found = (date != Value::Bool(false)).then_some(date);
    found.as_ref().map(crossed).transpose()
}

/// The users table's columns and `WP_User`'s other names for its fields,
/// which `get_user_option()` answers from the user's row.
const USER_FIELDS: [&str; 14] = [
    "ID",
    "id",
    "user_login",
    "user_pass",
    "user_nicename",
    "user_email",
    "user_url",
    "user_registered",
    "user_activation_key",
    "user_status",
    "display_name",
    "user_firstname",
    "user_lastname",
    "user_description",
];

/// The user option `name`, granted as an option: never a field of the
/// user's row, WordPress's own user meta or meta no extension reads.
fn user_option_grant(state: &State, name: &str) -> Result<(), SdkError> {
    let mut own = USER_FIELDS.iter().chain(&CORE_USER_META);
    let core = own.any(|held| held.eq_ignore_ascii_case(name));
    if core || secret_user_meta(name) || !plain_name(name) {
        return Err(denied(format!("{name} is not a user option")));
    }
    state.grants.option(name).map_err(denied)
}

fn get_user_option(state: &State, name: &str) -> Result<Option<Lifted>, SdkError> {
    user_option_grant(state, name)?;
    let value = state.site()?.user_option(name).map_err(failed)?;
    value.as_ref().map(crossed).transpose()
}

fn update_user_option(
    state: &State,
    (name, value, global): (String, Lifted, bool),
) -> Result<bool, SdkError> {
    user_option_grant(state, &name)?;
    let site = state.site()?;
    let value = lifted(value)?;
    wrote(state);
    site.update_user_option(&name, value, global)
        .map_err(failed)
}

/// The transient's grant, and a name whose timeout option fits the 191
/// characters of `option_name` after `_transient_timeout_` or its site form.
fn transient(state: &State, name: &str, site: bool) -> Result<(), SdkError> {
    state.grants.transient(name, site).map_err(denied)?;
    let most = if site { 167 } else { 172 };
    if name.chars().count() > most {
        return Err(SdkError::Invalid(format!(
            "a transient name is at most {most} characters"
        )));
    }
    Ok(())
}

/// `get_transient( $name )`; in `init`, with `[init] reads`, the read kept so
/// a change to the transient loads the extension again.
fn get_transient(
    state: &mut State,
    (name, site): (String, bool),
) -> Result<Option<Lifted>, SdkError> {
    transient(state, &name, site)?;
    let value = state
        .reading_site()?
        .get_transient(&name, site)
        .map_err(failed)?;
    if matches!(state.phase, Phase::Init) {
        let read = InitRead::Transient(name.clone(), site, value.clone());
        keep_read(state, &name, read)?;
    }
    value.as_ref().map(crossed).transpose()
}

fn set_transient(
    state: &State,
    (name, value, expiration, site): (String, Lifted, i64, bool),
) -> Result<bool, SdkError> {
    transient(state, &name, site)?;
    let host = state.site()?;
    host.set_transient(&name, lifted(value)?, expiration, site)
        .map_err(failed)
}

fn delete_transient(state: &State, (name, site): (String, bool)) -> Result<bool, SdkError> {
    transient(state, &name, site)?;
    state.site()?.delete_transient(&name, site).map_err(failed)
}

fn get_role(state: &State, role: &str) -> Result<Option<Caps>, SdkError> {
    state.site()?.role(role).map_err(failed)
}

/// A role call of a role whose item is withheld answers `false` and does
/// nothing, as `add_role()` answers null for a role it does not add; one
/// the manifest does not declare is denied.
fn add_role(
    state: &State,
    (role, display_name, caps): (String, String, Caps),
) -> Result<bool, SdkError> {
    if !state.admit(|grants| grants.role(&role))? {
        return Ok(false);
    }
    // A capability withheld is left out of the role, as no role holds it.
    let mut kept = Caps::new();
    for (cap, grant) in caps {
        if state.admit(|grants| grants.role_capability(&role, &cap))? {
            kept.push((cap, grant));
        }
    }
    let site = state.site()?;
    site.add_role(&role, &display_name, &kept).map_err(failed)
}

/// How a role of its own, `role`, may take the capabilities of `from`: not
/// at all while `role`'s item or a declared source's is withheld (the call
/// answers false); outright from a source declared under `[roles]
/// copy_from` and approved, the copy the owner consented to; and from any
/// other source only when each capability it would copy or change is one
/// `roles.add` may give `role`. A role the manifest does not declare is
/// denied.
enum Source {
    Withheld,
    Consented,
    Checked,
}

fn copies(state: &State, role: &str, from: &str) -> Result<Source, SdkError> {
    if !state.admit(|grants| grants.role(role))? {
        return Ok(Source::Withheld);
    }
    Ok(if state.grants.copy_from(from).is_ok() {
        Source::Consented
    } else if state.declared.copy_from(from).is_ok() {
        Source::Withheld
    } else {
        Source::Checked
    })
}

/// The capabilities `caps`, each one `roles.add` may give `role`: none
/// while one of them is withheld, denied when one is not declared. The
/// site copies only these, so a capability the source gains meanwhile
/// stops the copy instead of riding along.
fn checked(
    state: &State,
    role: &str,
    caps: impl Iterator<Item = String>,
) -> Result<Option<Vec<String>>, SdkError> {
    let mut names = Vec::new();
    for cap in caps {
        if !state.admit(|grants| grants.role_capability(role, &cap))? {
            return Ok(None);
        }
        names.push(cap);
    }
    Ok(Some(names))
}

/// `add_role( $role, $display_name, get_role( $from )->capabilities )` of a
/// role it adds (SDK 0.8): the capabilities copied as stored from a role
/// `[roles] copy_from` names and the owner approved (SDK 0.9, ADR 0032),
/// else each of them one `roles.add` may give it.
fn add_role_from(
    state: &State,
    (role, display_name, from): (String, String, String),
) -> Result<bool, SdkError> {
    let only = match copies(state, &role, &from)? {
        Source::Withheld => return Ok(false),
        Source::Consented => None,
        Source::Checked => {
            let caps = state.site()?.role(&from).map_err(failed)?;
            let caps = caps.unwrap_or_default().into_iter().map(|(cap, _)| cap);
            match checked(state, &role, caps)? {
                None => return Ok(false),
                only => only,
            }
        }
    };
    let site = state.site()?;
    site.add_role_from(&role, &display_name, &from, only.as_deref())
        .map_err(failed)
}

/// A role it adds brought in line with `from` (SDK 0.8): each capability
/// they share takes `from`'s value, from a role `[roles] copy_from` names
/// and the owner approved (SDK 0.9), else each one that would change is
/// one `roles.add` may give it.
fn sync_role(state: &State, (role, from): (String, String)) -> Result<bool, SdkError> {
    let only = match copies(state, &role, &from)? {
        Source::Withheld => return Ok(false),
        Source::Consented => None,
        Source::Checked => {
            let site = state.site()?;
            let held = site.role(&role).map_err(failed)?.unwrap_or_default();
            let source = site.role(&from).map_err(failed)?.unwrap_or_default();
            let changes = held.into_iter().filter(|(cap, grant)| {
                let value = source.iter().find(|(name, _)| name == cap);
                value.is_some_and(|(_, value)| value != grant)
            });
            match checked(state, &role, changes.map(|(cap, _)| cap))? {
                None => return Ok(false),
                only => only,
            }
        }
    };
    state
        .site()?
        .sync_role(&role, &from, only.as_deref())
        .map_err(failed)
}

/// `remove_role()`: in `uninstall`, of any role the manifest declares,
/// whatever was approved (ADR 0032), so the plugin's roles go with it.
fn remove_role(state: &State, role: &str) -> Result<bool, SdkError> {
    let cleanup = state.lifecycle == Some(Lifecycle::Uninstall);
    if !(cleanup && state.declared.role(role).is_ok()) && !state.admit(|g| g.role(role))? {
        return Ok(false);
    }
    state.site()?.remove_role(role).map_err(failed)
}

/// A role's capability given, denied, or taken away without a grant; one
/// whose item is withheld changes nothing.
fn role_cap(state: &State, role: &str, cap: &str, grant: Option<bool>) -> Result<bool, SdkError> {
    if !state.admit(|grants| grants.role_capability(role, cap))? {
        return Ok(false);
    }
    state.site()?.role_cap(role, cap, grant).map_err(failed)
}

/// `before_last_bar( $text )`: everything before the last `|`, or the whole
/// text when it has none, as `translate_user_role()` strips old
/// `'Role name|User role'` entries.
fn before_last_bar(text: &str) -> &str {
    text.rsplit_once('|').map_or(text, |(before, _)| before)
}

/// Capabilities that let the acting user read the site's editable roles.
const EDITABLE_ROLES_CAPS: [&str; 3] = ["edit_users", "promote_users", "manage_options"];

/// `get_editable_roles()` (SDK 0.9): each role's slug and display name,
/// translated as `translate_user_role()` does, in the site's order, without
/// capabilities. Needs `[roles] editable` and a current user who may
/// `edit_users`, `promote_users` or `manage_options`.
fn editable_roles(state: &State) -> Result<Vec<(String, String)>, SdkError> {
    state.grants.editable_roles().map_err(denied)?;
    let site = state.site()?;
    let can = |cap: &&str| site.user_can(cap, &[]);
    if site.current_user() == 0 || !EDITABLE_ROLES_CAPS.iter().any(can) {
        return Err(denied(
            "editable roles need edit_users, promote_users or manage_options".into(),
        ));
    }
    let roles = site.editable_roles().map_err(failed)?;
    let translated = roles
        .into_iter()
        .map(|(slug, name)| {
            let name = site.translate("default", before_last_bar(&name), Some("User role"));
            (slug, name)
        })
        .collect();
    Ok(translated)
}

/// The host of an HTTP or HTTPS URL.
fn url_host(url: &str) -> Option<String> {
    let parts = hyscribe_kses::parse_url(url.as_bytes())?;
    let scheme = parts.scheme?;
    let web = scheme.eq_ignore_ascii_case(b"http") || scheme.eq_ignore_ascii_case(b"https");
    let host = parts.host.filter(|host| web && !host.is_empty())?;
    String::from_utf8(host).ok()
}

/// The host of `url` where the owner may still approve it for a request:
/// the manifest asks for hosts the site names and the host is not one it
/// allows yet. Whether the flag itself is approved does not matter, as the
/// owner approves it beside the host.
fn host_pending(state: &State, url: &str) -> Option<String> {
    let host = url_host(url)?.to_ascii_lowercase();
    let asked = state.declared.dynamic_hosts;
    (asked && !state.grants.host(&host) && crate::grants::host_name(&host)).then_some(host)
}

/// A header an extension may send: a token for a name, not one of the
/// client's own, and a value without line breaks or NUL.
fn header((name, value): &(String, String)) -> bool {
    let token = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    !name.is_empty()
        && name.bytes().all(token)
        && !OWN_HEADERS.contains(&name.to_ascii_lowercase().as_str())
        && !value.contains(['\r', '\n', '\0'])
}

fn request(
    state: &State,
    (method, url, headers, body, timeout): (String, String, Vec<(String, String)>, Vec<u8>, u32),
) -> Result<Incoming, SdkError> {
    let host = url_host(&url).ok_or(SdkError::Invalid(format!("{url} is not an HTTP URL")))?;
    if !state.grants.host(&host) {
        return Err(denied(format!("host {host} is not in the manifest")));
    }
    if !["HEAD", "OPTIONS"]
        .iter()
        .chain(&METHODS)
        .any(|known| *known == method)
    {
        return Err(SdkError::Invalid(format!("{method} is not a method")));
    }
    if let Some((name, _)) = headers.iter().find(|given| !header(given)) {
        return Err(SdkError::Invalid(format!(
            "{name} is not a header it sends"
        )));
    }
    let request = Outgoing {
        method,
        url,
        headers,
        body,
        timeout,
    };
    let grants = state.grants.clone();
    let allowed = move |host: &str| grants.host(host);
    state.site()?.fetch(&request, &allowed).map_err(failed)
}

/// The meta key `key` of `kind`, to read or to write: never a user's
/// sessions, application passwords or roles, whatever the manifest names.
/// The user meta WordPress keeps of its own, which no extension writes.
const CORE_USER_META: [&str; 15] = [
    "nickname",
    "first_name",
    "last_name",
    "description",
    "rich_editing",
    "syntax_highlighting",
    "comment_shortcuts",
    "admin_color",
    "use_ssl",
    "show_admin_bar_front",
    "locale",
    "dismissed_wp_pointers",
    "show_welcome_panel",
    "default_password_nag",
    "community-events-location",
];

fn meta_grant(state: &State, kind: ObjectKind, key: &str, write: bool) -> Result<(), SdkError> {
    if kind == ObjectKind::User && secret_user_meta(key) {
        return Err(denied(format!("{key} is user meta no extension reads")));
    }
    // WordPress's own user meta, and what it keeps under the table prefix.
    if kind == ObjectKind::User && write {
        let (prefix, _) = database(state)?;
        let start = key.get(..prefix.len()).unwrap_or_default();
        let prefixed = !prefix.is_empty() && start.eq_ignore_ascii_case(&prefix);
        let own = |held: &&str| held.eq_ignore_ascii_case(key);
        if prefixed || CORE_USER_META.iter().any(own) {
            return Err(denied(format!("{key} is WordPress's own user meta")));
        }
    }
    // A user's meta reads and writes under `[users] meta`, as `get_user_meta()`
    // reads; `[meta] keys` is for the other kinds.
    match write {
        true if kind == ObjectKind::User => state.grants.user_meta(key),
        true => state.grants.meta(key),
        false if kind == ObjectKind::User && state.grants.user_meta(key).is_ok() => Ok(()),
        false => state.grants.meta_read(key),
    }
    .map_err(denied)
}

fn get_meta(
    state: &State,
    (kind, id, key): (ObjectKind, u64, String),
) -> Result<Vec<Lifted>, SdkError> {
    // A custom field of a post the person acting may edit, which their
    // own screen shows, needs no key in the manifest.
    if let Err(refused) = meta_grant(state, kind, &key, false)
        && !others::screen_meta(state, kind, id, &key)
    {
        return Err(refused);
    }
    let site = state.site()?;
    if kind == ObjectKind::User && !site.shows_user_meta(id, &state.grants).map_err(failed)? {
        return Ok(Vec::new());
    }
    let values = site.get_meta(kind, id, &key).map_err(failed)?;
    values.iter().map(crossed).collect()
}

fn add_meta(
    state: &State,
    (kind, id, key, value, unique): (ObjectKind, u64, String, Lifted, bool),
) -> Result<Option<u64>, SdkError> {
    meta_grant(state, kind, &key, true)?;
    let site = state.site()?;
    site.add_meta(kind, id, &key, lifted(value)?, unique)
        .map_err(failed)
}

fn update_meta(
    state: &State,
    (kind, id, key, value, previous): (ObjectKind, u64, String, Lifted, Option<Lifted>),
) -> Result<bool, SdkError> {
    meta_grant(state, kind, &key, true)?;
    let site = state.site()?;
    let previous = previous.map(lifted).transpose()?;
    site.update_meta(kind, id, &key, lifted(value)?, previous)
        .map_err(failed)
}

fn delete_meta(
    state: &State,
    (kind, id, key, value): (ObjectKind, u64, String, Option<Lifted>),
) -> Result<bool, SdkError> {
    meta_grant(state, kind, &key, true)?;
    let site = state.site()?;
    let value = value.map(lifted).transpose()?;
    site.delete_meta(kind, id, &key, value).map_err(failed)
}

fn register_meta(
    state: &mut State,
    (kind, subtype, key, args): (ObjectKind, String, String, String),
) -> Result<(), SdkError> {
    within(MAX_NAME, "a meta key and its subtype", &[&key, &subtype])?;
    within(MAX_ARGS, "a meta key's arguments", &[&args])?;
    if !state.admit(|grants| grants.meta(&key))? {
        return state.dropped();
    }
    meta_grant(state, kind, &key, true)?;
    let args = json(&args)?;
    room(state, &always, |r| r.meta.len(), MAX_META, "meta keys")?
        .meta
        .push(MetaKey {
            kind,
            subtype,
            key,
            args,
        });
    Ok(())
}

/// A name `register_post_type()` or `register_taxonomy()` accepts: 1 to
/// `most` characters.
fn named(name: &str, what: &str, most: usize) -> Result<(), SdkError> {
    if (1..=most).contains(&name.chars().count()) {
        Ok(())
    } else {
        Err(SdkError::Invalid(format!(
            "{what} names must be between 1 and {most} characters in length."
        )))
    }
}

/// The post types WordPress core registers, which an extension cannot take.
const CORE_POST_TYPES: [&str; 16] = [
    "post",
    "page",
    "attachment",
    "revision",
    "nav_menu_item",
    "custom_css",
    "customize_changeset",
    "oembed_cache",
    "user_request",
    "wp_block",
    "wp_template",
    "wp_template_part",
    "wp_global_styles",
    "wp_navigation",
    "wp_font_family",
    "wp_font_face",
];

/// The taxonomies WordPress core registers.
pub(crate) const CORE_TAXONOMIES: [&str; 8] = [
    "category",
    "post_tag",
    "nav_menu",
    "link_category",
    "post_format",
    "wp_theme",
    "wp_template_part_area",
    "wp_pattern_category",
];

/// A name as `sanitize_key()` leaves it, that no core name matches in any
/// case: rows of a core type would meet an extension's under a database
/// collation that ignores case.
fn own_name(name: &str, what: &str, core: &[&str]) -> Result<(), SdkError> {
    let canonical = hyscribe_kses::sanitize_key(name.as_bytes()) == name;
    if !canonical || core.iter().any(|core| core.eq_ignore_ascii_case(name)) {
        return Err(SdkError::Invalid(format!(
            "{what} names are lower case letters, digits, _ and -, and none is a core name."
        )));
    }
    Ok(())
}

/// The most post types, and the most taxonomies, an extension registers.
const MAX_TYPES: usize = 64;

/// A shop may register a taxonomy, a rule and a query var per attribute.
/// Each list has its own allowance.
const MAX_ATTRIBUTES: usize = 1024;

/// The most registrations of a type or taxonomy again and changes of a
/// type's features, together, as each is kept with its arguments.
const MAX_AGAIN: usize = 256;

/// The longest rewrite slug or archive slug of a post type or taxonomy.
const MAX_SLUG: usize = 128;

/// A slug as plugins write them: letters of any script, digits, `_`, `-`
/// and `/` between names, and `%tag%` rewrite tags, so it holds no regex
/// syntax that would widen the rules made of it.
fn slug_ok(slug: &str) -> bool {
    let tag_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-';
    let mut chars = slug.chars();
    let mut after_slash = true;
    while let Some(c) = chars.next() {
        match c {
            '%' => {
                let mut named = false;
                loop {
                    match chars.next() {
                        Some('%') => break,
                        Some(t) if tag_char(t) => named = true,
                        _ => return false,
                    }
                }
                if !named {
                    return false;
                }
                after_slash = false;
            }
            '/' => {
                if after_slash {
                    return false;
                }
                after_slash = true;
            }
            c if c.is_alphanumeric() || c == '_' || c == '-' => after_slash = false,
            _ => return false,
        }
    }
    !after_slash
}

/// The slugs a post type's or taxonomy's arguments give: the rewrite's
/// `slug`, and a string `has_archive`.
pub(crate) fn slugs_checked(args: &Value) -> Result<(), SdkError> {
    let entries = args.as_array().unwrap_or_default();
    let rewrite = lookup(entries, "rewrite").and_then(Value::as_array);
    let given = [
        rewrite.and_then(|rewrite| lookup(rewrite, "slug")),
        lookup(entries, "has_archive"),
    ];
    for slug in given.into_iter().flatten() {
        if matches!(slug, Value::Bool(_) | Value::Null) {
            continue;
        }
        let slug = String::from_utf8_lossy(&slug.to_php_string()).into_owned();
        if !slug.is_empty() && (slug.len() > MAX_SLUG || !slug_ok(&slug)) {
            return Err(SdkError::Invalid(
                "a slug is at most 128 letters, digits, _, - and /, with %tags%".into(),
            ));
        }
    }
    Ok(())
}

/// The longest arguments of a post type or taxonomy, as JSON text.
const MAX_TYPE_ARGS: usize = 32 << 10;

/// The deepest nesting, and the most entries in one array, of the
/// arguments of a post type or taxonomy.
const MAX_ARGS_DEPTH: usize = 16;
const MAX_ARGS_ENTRIES: usize = 256;

fn within_bounds(value: &Value, depth: usize) -> bool {
    let entries = match value {
        Value::Array(entries) => entries,
        _ => return true,
    };
    depth < MAX_ARGS_DEPTH
        && entries.len() <= MAX_ARGS_ENTRIES
        && entries
            .iter()
            .all(|(_, value)| within_bounds(value, depth + 1))
}

/// The arguments of a post type or taxonomy, decoded: REST and the admin
/// serve them back to anyone, so their size, nesting and entry counts are
/// bounded where they are registered.
pub(crate) fn registration_args(text: &str, what: &str) -> Result<Value, SdkError> {
    within(MAX_TYPE_ARGS, what, &[text])?;
    let args = json(text)?;
    if !within_bounds(&args, 0) {
        return Err(SdkError::Invalid(
            "the arguments of a post type or taxonomy nest at most 16 levels and hold at most 256 entries in a list"
                .into(),
        ));
    }
    slugs_checked(&args)?;
    Ok(args)
}

/// A name registered again takes the first one's place, as a PHP array's
/// key does, with the later arguments and the earlier one's features. The name is `sanitize_key()`'d as
/// PHP does, and the grant is for that name.
fn register_post_type(state: &mut State, (name, args): (String, String)) -> Result<(), SdkError> {
    let name = hyscribe_kses::sanitize_key(name.as_bytes());
    if !state.admit(|grants| grants.post_type(&name))? {
        return state.dropped();
    }
    named(&name, "Post type", 20)?;
    own_name(&name, "Post type", &CORE_POST_TYPES)?;
    let args = registration_args(&args, "a post type's arguments")?;
    let registered = state.registering()?;
    if let Some(kept) = registered
        .post_types
        .iter_mut()
        .find(|(kept, _)| *kept == name)
    {
        let kept = &mut kept.1;
        again(&mut registered.again)?;
        *kept = supports::united(kept, &args);
        registered.order.push(Registered::PostType(name, args));
        return Ok(());
    }
    if registered.post_types.len() >= MAX_TYPES {
        return Err(SdkError::Invalid(
            "an extension registers at most 64 post types".into(),
        ));
    }
    registered.post_types.push((name.clone(), args.clone()));
    registered.order.push(Registered::PostType(name, args));
    Ok(())
}

/// Counts a registration of a name again or a change of a type's features,
/// refused past [`MAX_AGAIN`].
fn again(count: &mut usize) -> Result<(), SdkError> {
    if *count >= MAX_AGAIN {
        return Err(SdkError::Invalid(format!(
            "an extension registers types and taxonomies again, and changes features, at most {MAX_AGAIN} times"
        )));
    }
    *count += 1;
    Ok(())
}

/// `add_post_type_support( $post_type, $feature )` and
/// `remove_post_type_support()` (SDK 0.10) of a type this extension
/// registered before in `init`, a type of its own and none of core's.
fn post_type_support(
    state: &mut State,
    (name, feature): (String, String),
    change: Change,
) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.post_type(&name))? {
        return state.dropped();
    }
    named(&feature, "Feature", supports::MOST)?;
    let registered = state.registering()?;
    let Some((_, args)) = registered
        .post_types
        .iter_mut()
        .find(|(kept, _)| *kept == name)
    else {
        return Err(SdkError::Invalid(format!(
            "post type {name} is not one this extension registered"
        )));
    };
    again(&mut registered.again)?;
    *args = supports::changed(args, &feature, change)?;
    let order = &mut registered.order;
    order.push(Registered::Support(name, feature, change));
    Ok(())
}

/// The longest label of a post status, in bytes.
const MAX_LABEL: usize = 200;

/// `register_post_status( $name, $args )` of a status the manifest names
/// under `[post_statuses] registers`, in `init`: `label` and the plural
/// forms of `label_count` texts, the other arguments booleans. A name
/// registered again takes the first one's place. The statuses stay
/// non-public whatever `public` says: no page, feed, search or REST answer
/// shows a post by its status.
fn register_post_status(state: &mut State, (name, args): (String, String)) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.post_status(&name))? {
        return state.dropped();
    }
    let args = json(&args)?;
    let Value::Array(entries) = &args else {
        return Err(SdkError::Invalid("the arguments are an object".into()));
    };
    let short = |text: &Value| matches!(text, Value::String(text) if text.len() <= MAX_LABEL);
    for (key, value) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let fits = match key.as_str() {
            "label" => short(value),
            "label_count" => {
                matches!(value, Value::Array(forms) if forms.len() == 2 && forms.iter().all(|(_, form)| short(form)))
            }
            "public"
            | "exclude_from_search"
            | "show_in_admin_all_list"
            | "show_in_admin_status_list" => matches!(value, Value::Bool(_)),
            _ => return Err(SdkError::Invalid(format!("{key} is not served"))),
        };
        if !fits {
            return Err(SdkError::Invalid(format!("{key} is of another type")));
        }
    }
    let registered = state.registering()?;
    if let Some(kept) = registered
        .post_statuses
        .iter_mut()
        .find(|(kept, _)| *kept == name)
    {
        kept.1 = args;
        return Ok(());
    }
    if registered.post_statuses.len() >= MAX_POST_STATUSES {
        return Err(SdkError::Invalid(format!(
            "an extension registers at most {MAX_POST_STATUSES} post statuses"
        )));
    }
    registered.post_statuses.push((name, args));
    Ok(())
}

fn register_taxonomy(
    state: &mut State,
    (name, mut object_types, args): (String, Vec<String>, String),
) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.taxonomy(&name))? {
        return state.dropped();
    }
    listed(object_types.len(), "a taxonomy's post types")?;
    // A post type withheld is dropped, so the taxonomy is not for it.
    let mut kept = Vec::new();
    for object_type in object_types {
        if state.admit(|grants| grants.post_type(&object_type))? {
            kept.push(object_type);
        }
    }
    object_types = kept;
    named(&name, "Taxonomy", 32)?;
    own_name(&name, "Taxonomy", &CORE_TAXONOMIES)?;
    let args = registration_args(&args, "a taxonomy's arguments")?;
    let registered = state.registering()?;
    let taxonomy = Taxonomy {
        name,
        object_types,
        args,
    };
    if let Some(kept) = registered
        .taxonomy_positions
        .get(&taxonomy.name)
        .and_then(|&at| registered.taxonomies.get_mut(at))
    {
        again(&mut registered.again)?;
        *kept = taxonomy.clone();
        registered.order.push(Registered::Taxonomy(taxonomy));
        return Ok(());
    }
    if registered.taxonomies.len() >= MAX_ATTRIBUTES {
        return Err(SdkError::Invalid(format!(
            "an extension registers at most {MAX_ATTRIBUTES} taxonomies"
        )));
    }
    registered
        .taxonomy_positions
        .insert(taxonomy.name.clone(), registered.taxonomies.len());
    registered.taxonomies.push(taxonomy.clone());
    registered.order.push(Registered::Taxonomy(taxonomy));
    Ok(())
}

/// The post types a query reads: `post` unless it names others; `any`
/// is refused, as the extension names what it reads.
fn post_types(args: &Value) -> Result<Vec<String>, SdkError> {
    let entries = args
        .as_array()
        .ok_or(SdkError::Invalid("query variables are an object".into()))?;
    let named = match lookup(entries, "post_type") {
        None => vec![Value::String(b"post".to_vec())],
        Some(Value::String(name)) => vec![Value::String(name.clone())],
        Some(Value::Array(names)) => names.iter().map(|(_, name)| name.clone()).collect(),
        Some(_) => vec![Value::Null],
    };
    named
        .into_iter()
        .map(|name| match name {
            Value::String(name) if name != b"any" => {
                Ok(String::from_utf8_lossy(&name).into_owned())
            }
            _ => Err(SdkError::Invalid(
                "post_type names the post types read".into(),
            )),
        })
        .collect()
}

/// The meta keys a query names, `meta_key` and each `key` at any depth of
/// `meta_query`, granted: a meta query reads values as `get_metadata()` does.
fn meta_keys(grants: &Grants, args: &[(Key, Value)]) -> Result<(), SdkError> {
    // An empty one names no key.
    if let Some(key) = lookup(args, "meta_key").filter(|key| !key.is_empty()) {
        meta_key(grants, key)?;
    }
    lookup(args, "meta_query").map_or(Ok(()), |clauses| meta_clauses(grants, clauses))
}

fn meta_clauses(grants: &Grants, clauses: &Value) -> Result<(), SdkError> {
    for (name, entry) in clauses.as_array().unwrap_or_default() {
        if *name == Key::String(b"key".to_vec()) {
            meta_key(grants, entry)?;
        } else {
            meta_clauses(grants, entry)?;
        }
    }
    Ok(())
}

/// A clause's `key`: a name, read as the query trims it, or a list of them.
fn meta_key(grants: &Grants, key: &Value) -> Result<(), SdkError> {
    let keys = match key {
        Value::Array(keys) => keys.iter().map(|(_, key)| key).collect(),
        key => vec![key],
    };
    for key in keys {
        let Value::String(key) = key else {
            return Err(SdkError::Invalid("a meta key is a string".into()));
        };
        grants
            .meta_read(&String::from_utf8_lossy(php_trim(key)))
            .map_err(denied)?;
    }
    Ok(())
}

fn query(state: &State, args: &str) -> Result<Found, SdkError> {
    let (site, shared, _) = state.live()?;
    let mut args = json(args)?;
    if let Value::Array(entries) = &mut args {
        name_searched(state, site, entries)?;
    }
    for post_type in post_types(&args)? {
        state.readable(site, &post_type)?;
    }
    meta_keys(&state.grants, args.as_array().unwrap_or_default())?;
    let entries = args.as_array().unwrap_or_default();
    query_lists(entries)?;
    let read = |taxonomy: &str| state.grants.read_taxonomy(taxonomy).map_err(denied);
    query_taxonomies(entries, &read)?;
    let (least, most) = STATEMENT_TIME;
    let time = state.time_left().clamp(least, most);
    let found = site.query(&args, &shared.statuses(), time);
    let mut found = found.map_err(failed)?;
    found
        .posts
        .retain(|post| state.readable(site, &post.post_type).is_ok());
    Ok(found)
}

/// Names the post types of a search that names none, `any` in PHP: those not
/// left out of searches, of them the ones the extension may read, as
/// `get_post_types()` lists them to it.
fn name_searched(
    state: &State,
    site: &Arc<dyn Site>,
    entries: &mut Vec<(Key, Value)>,
) -> Result<(), SdkError> {
    let given = |name| lookup(entries, name).is_some_and(|value| *value != Value::Null);
    if !given("s") || given("post_type") {
        return Ok(());
    }
    let searched = Key::String(b"exclude_from_search".to_vec());
    let filter = Value::Array(vec![(searched, Value::Bool(false))]);
    let call = ContextCall::Get("get_post_types".into(), vec![filter]);
    let readable = |post_type: &str| state.readable(site, post_type).is_ok();
    let types = site.context(&call, &readable).map_err(failed)?;
    let kind = Key::String(b"post_type".to_vec());
    entries.retain(|(key, _)| *key != kind);
    entries.push((kind, types));
    Ok(())
}

/// The query variables that take a list of IDs, slugs or terms.
const QUERY_LISTS: [&str; 16] = [
    "post__in",
    "post__not_in",
    "post_parent__in",
    "post_parent__not_in",
    "author__in",
    "author__not_in",
    "post_name__in",
    "category__in",
    "category__not_in",
    "tag__in",
    "tag__not_in",
    "tag_slug__in",
    "tag_slug__and",
    "category__and",
    "tag__and",
    "cat",
];

/// A list of a query variable is at most [`crate::MAX_QUERY_LIST`] entries,
/// as is a `tax_query` of clauses and the terms of each: the host binds each
/// entry as a value of the query, so they are bounded.
fn query_lists(args: &[(Key, Value)]) -> Result<(), SdkError> {
    let long = |name: &str, value: &Value| match value {
        Value::Array(list) if list.len() > crate::MAX_QUERY_LIST => Err(SdkError::Invalid(
            format!("{name} is at most {} entries", crate::MAX_QUERY_LIST),
        )),
        _ => Ok(()),
    };
    for name in QUERY_LISTS {
        lookup(args, name).map_or(Ok(()), |list| long(name, list))?;
    }
    lookup(args, "tax_query").map_or(Ok(()), |clauses| {
        each_clause(clauses, &mut |clause| {
            long("tax_query", &Value::Array(clause.to_vec()))?;
            let terms = lookup(clause, "terms");
            terms.map_or(Ok(()), |terms| {
                long("the terms of a tax_query clause", terms)
            })
        })
    })
}

/// A check of the entries of one list of `tax_query` clauses.
type ClauseCheck<'a> = &'a mut dyn FnMut(&[(Key, Value)]) -> Result<(), SdkError>;

/// `check` of `clauses` and of each query and clause nested in it.
fn each_clause(clauses: &Value, check: ClauseCheck<'_>) -> Result<(), SdkError> {
    let Value::Array(entries) = clauses else {
        return Ok(());
    };
    check(entries)?;
    for (_, entry) in entries {
        each_clause(entry, check)?;
    }
    Ok(())
}

/// The taxonomies a `tax_query` names at any depth, which the manifest lets
/// the extension read; a clause of terms names its own.
fn query_taxonomies(
    args: &[(Key, Value)],
    read: &dyn Fn(&str) -> Result<(), SdkError>,
) -> Result<(), SdkError> {
    let Some(clauses) = lookup(args, "tax_query") else {
        return Ok(());
    };
    each_clause(clauses, &mut |clause| match lookup(clause, "taxonomy") {
        Some(Value::String(taxonomy)) => read(&String::from_utf8_lossy(taxonomy)),
        None if lookup(clause, "terms").is_none() => Ok(()),
        _ => Err(SdkError::Invalid(
            "a tax_query clause names its taxonomy".into(),
        )),
    })
}

/// The arguments of a query that read meta or sort by it.
const META_VARS: [&str; 9] = [
    "meta_query",
    "meta_key",
    "meta_value",
    "meta_compare",
    "meta_type",
    "meta_compare_key",
    "meta_type_key",
    "orderby",
    "order",
];

/// Whether an extension may answer the filter of a query's arguments,
/// handed `given`, with `answer`: its conditions as [`conditions`] says, its
/// lists bounded as those of `query` are.
pub(crate) fn loop_vars(grants: &Grants, given: &Value, answer: &Value) -> Result<(), SdkError> {
    let Some(args) = answer.as_array() else {
        return Ok(());
    };
    conditions(grants, given, answer)?;
    query_lists(args)
}

/// Whether an extension may make the query vars `answer` of `given`. The
/// conditions of the block or of another extension are left as they were, or
/// name only what this one may read: what a changed one finds, or an order
/// by its values, tells what they hold.
pub(crate) fn conditions(grants: &Grants, given: &Value, answer: &Value) -> Result<(), SdkError> {
    let args = answer.as_array().unwrap_or_default();
    let kept = |name: &str| given.get_str(name) == answer.get_str(name);
    if !META_VARS.iter().all(|name| kept(name)) {
        meta_keys(grants, args)?;
    }
    if kept("tax_query") {
        return Ok(());
    }
    query_taxonomies(args, &|taxonomy| {
        grants.read_taxonomy(taxonomy).map_err(denied)
    })
}

fn get_post(state: &State, id: u64) -> Result<Option<Post>, SdkError> {
    let site = state.site()?;
    let post = site.post(id).map_err(failed)?;
    if let Some(post) = &post {
        state.readable(site, &post.post_type)?;
    }
    Ok(post)
}

/// The most bytes `post-content.the-content` answers.
const MAX_CONTENT: usize = 8 << 20;

/// `post-content.the-content`: a post of a type the extension may read,
/// one call at a time in a request.
fn the_content(state: &State, id: u64) -> Result<Option<Vec<u8>>, SdkError> {
    let (site, shared, _) = state.live()?;
    let Some(post) = site.post(id).map_err(failed)? else {
        return Ok(None);
    };
    state.readable(site, &post.post_type)?;
    let _rendering = shared.rendering().ok_or(SdkError::Invalid(
        "the_content is rendering a post already".into(),
    ))?;
    match site.the_content(id).map_err(unread)? {
        Some(content) if content.len() > MAX_CONTENT => {
            Err(SdkError::Failed("the content is over 8 MiB".into()))
        }
        content => Ok(content),
    }
}

/// The longest URL `urls.url-to-postid` reads.
const MAX_URL: usize = 8 << 10;

fn bounded(url: &str) -> Result<(), SdkError> {
    match url.len() > MAX_URL {
        true => Err(SdkError::Invalid("a URL is at most 8 KiB".into())),
        false => Ok(()),
    }
}

/// The address `add_query_arg()` or `remove_query_arg()` changes by `keys`
/// keys: each key walks the whole address, so both are bounded.
fn query_address(keys: usize, uri: Vec<u8>) -> Result<Vec<u8>, SdkError> {
    listed(keys, "the keys of a query")?;
    match uri.len() > MAX_URL {
        true => Err(SdkError::Invalid("a URL is at most 8 KiB".into())),
        false => Ok(uri),
    }
}

fn url_to_postid(state: &State, url: &str) -> Result<u64, SdkError> {
    bounded(url)?;
    state.site()?.url_to_postid(url).map_err(failed)
}

/// The attributes of `wp_get_attachment_image()` an extension may give:
/// those it sizes and decodes by itself are not ported.
const UNPORTED_ATTRIBUTES: [&str; 3] = ["width", "height", "decoding"];

/// A size of `attachments`: a registered size's name, or a width and a height.
fn image_size(size: Lifted) -> Result<Value, SdkError> {
    match lifted(size)? {
        size @ Value::String(_) => Ok(size),
        Value::Array(sides) if sides.len() == 2 => Ok(Value::Array(sides)),
        _ => Err(SdkError::Invalid(
            "a size is a name, or a width and a height".into(),
        )),
    }
}

/// `$attr` as a JSON object of strings, empty for none.
fn image_attributes(attr: &str) -> Result<Vec<(String, Vec<u8>)>, SdkError> {
    let attr = match attr {
        "" => Value::Array(Vec::new()),
        attr => json(attr)?,
    };
    let Value::Array(entries) = attr else {
        return Err(SdkError::Invalid("the attributes are an object".into()));
    };
    let attribute = |(name, value): (Key, Value)| {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        if UNPORTED_ATTRIBUTES.contains(&name.as_str()) {
            return Err(SdkError::Invalid(format!(
                "the attribute {name} is not ported"
            )));
        }
        match value {
            Value::Array(_) | Value::Object { .. } => Err(SdkError::Invalid(format!(
                "the attribute {name} is not text"
            ))),
            value => Ok((name, value.to_php_string())),
        }
    };
    entries.into_iter().map(attribute).collect()
}

fn attachment(state: &State, call: &AttachmentCall) -> Result<Value, SdkError> {
    state.site()?.attachment(call).map_err(unread)
}

/// An ID PHP answers, 0 for none.
fn id_of(value: &Value) -> u64 {
    u64::try_from(value.to_int()).unwrap_or_default()
}

/// A string PHP answers, none for `false`.
fn text_of(value: Value) -> Option<String> {
    value
        .as_bytes()
        .map(|text| String::from_utf8_lossy(text).into_owned())
}

/// `wp_get_attachment_image_src()`'s list, none for `false`.
fn image_src(state: &State, id: u64, size: Lifted) -> Result<Option<ImageSrc>, SdkError> {
    let answer = attachment(state, &AttachmentCall::ImageSrc(id, image_size(size)?))?;
    let at = |n| answer.get(&Key::Int(n));
    let side = |n| u32::try_from(at(n).map_or(0, Value::to_int)).unwrap_or_default();
    Ok(at(0).map(|url| {
        let url = String::from_utf8_lossy(&url.to_php_string()).into_owned();
        let intermediate = at(3).is_some_and(|is| !is.is_empty());
        (url, side(1), side(2), intermediate)
    }))
}

/// `wp_get_attachment_metadata()` as JSON, none for `false`.
fn attachment_metadata(state: &State, id: u64) -> Result<Option<String>, SdkError> {
    match attachment(state, &AttachmentCall::Metadata(id))? {
        Value::Bool(false) => Ok(None),
        metadata => json_encode(&metadata)
            .map(|json| Some(String::from_utf8_lossy(&json).into_owned()))
            .ok_or(SdkError::Failed("not UTF-8, which cannot cross".into())),
    }
}

/// `get_post_thumbnail_id()` of a post of a type the extension may read.
fn thumbnail_id(state: &State, post: u64) -> Result<u64, SdkError> {
    let site = state.site()?;
    if let Some(found) = site.post(post).map_err(failed)? {
        state.readable(site, &found.post_type)?;
    }
    attachment(state, &AttachmentCall::ThumbnailId(post)).map(|id| id_of(&id))
}

fn attachment_image(state: &State, id: u64, size: Lifted, attr: &str) -> Result<String, SdkError> {
    let call = AttachmentCall::Image(id, image_size(size)?, image_attributes(attr)?);
    attachment(state, &call).map(|image| text_of(image).unwrap_or_default())
}

fn attachment_url_to_postid(state: &State, url: String) -> Result<u64, SdkError> {
    bounded(&url)?;
    attachment(state, &AttachmentCall::UrlToPostid(url)).map(|id| id_of(&id))
}

/// `widgets.dynamic-sidebar`: the theme's tag, as its templates print it.
fn dynamic_sidebar(state: &State, index: Lifted) -> Result<Vec<u8>, SdkError> {
    let index = match lifted(index)? {
        index @ (Value::String(_) | Value::Int(_)) => index,
        _ => {
            return Err(SdkError::Invalid("a sidebar is a name or a number".into()));
        }
    };
    let call = ThemeCall::Print("dynamic_sidebar".into(), vec![index]);
    let printed = theme_call(state, call)?.to_php_string();
    match printed.len() > MAX_CONTENT {
        true => Err(SdkError::Failed("the widget area is over 8 MiB".into())),
        false => Ok(printed),
    }
}

/// The longest name of a theme's part (`header-{name}.php`).
const MAX_PART_NAME: usize = 255;

/// The longest name, class name and description of a widget.
const MAX_WIDGET_TEXT: usize = 1_000;

/// `widgets.register`: a widget of a base the manifest names, at most
/// [`MAX_WIDGETS`] to an extension, each base once.
fn register_widget(
    state: &mut State,
    (id_base, name, class_name, description, render): (String, String, String, String, u32),
) -> Result<(), SdkError> {
    if !crate::grants::widget_base(&id_base) {
        return Err(SdkError::Invalid(format!(
            "{id_base} is not an id_base: at most 64 of a-z, 0-9, _ and -"
        )));
    }
    if [&name, &class_name, &description]
        .iter()
        .any(|text| text.len() > MAX_WIDGET_TEXT)
    {
        return Err(SdkError::Invalid(
            "a widget's texts are at most 1000 bytes".into(),
        ));
    }
    if !state.admit(|grants| grants.widget(&id_base))? {
        return state.dropped();
    }
    let registered = state.registering()?;
    if registered.widgets.iter().any(|w| w.id_base == id_base) {
        return Err(SdkError::Invalid(format!(
            "{id_base} is registered already"
        )));
    }
    if registered.widgets.len() >= MAX_WIDGETS {
        return Err(SdkError::Invalid(format!(
            "at most {MAX_WIDGETS} widgets an extension"
        )));
    }
    registered.widgets.push(Widget {
        id_base,
        name,
        class_name,
        description,
        render,
        form: None,
    });
    Ok(())
}

/// `widgets.register-form`: the form of a widget the extension registered.
fn register_widget_form(
    state: &mut State,
    (id_base, form, update): (String, u32, u32),
) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.widget(&id_base))? {
        return state.dropped();
    }
    let widgets = &mut state.registering()?.widgets;
    let widget = widgets.iter_mut().find(|w| w.id_base == id_base);
    let widget = widget.filter(|widget| widget.form.is_none());
    let widget = widget
        .ok_or_else(|| SdkError::Invalid(format!("{id_base} is no widget still without a form")))?;
    widget.form = Some((form, update));
    Ok(())
}

/// `plugin-templates.add`: a template file of the manifest's `[templates]
/// own`, at most [`MAX_PAGE_TEMPLATES`], each once.
fn add_page_template(state: &mut State, (file, render): (String, u32)) -> Result<(), SdkError> {
    if !crate::grants::template_file(&file) {
        return Err(SdkError::Invalid(format!(
            "{file} is not a PHP file inside the package"
        )));
    }
    if !state.admit(|grants| grants.template(&file))? {
        return state.dropped();
    }
    let registered = state.registering()?;
    if registered.page_templates.iter().any(|t| t.file == file) {
        return Err(SdkError::Invalid(format!("{file} is added already")));
    }
    if registered.page_templates.len() >= MAX_PAGE_TEMPLATES {
        return Err(SdkError::Invalid(format!(
            "at most {MAX_PAGE_TEMPLATES} page templates an extension"
        )));
    }
    registered
        .page_templates
        .push(PageTemplate { file, render });
    Ok(())
}

/// `plugin-templates.theme-part-kind`.
#[derive(ComponentType, Lift, Clone, Copy)]
#[component(enum)]
#[repr(u8)]
#[allow(dead_code, reason = "the guest constructs them; the host lifts them")]
enum ThemePart {
    #[component(name = "header")]
    Header,
    #[component(name = "footer")]
    Footer,
}

/// `plugin-templates.theme-part`: `get_header( $name )` or `get_footer(
/// $name )` as the active theme prints it, from a plugin's template.
fn theme_part(
    state: &State,
    (kind, name): (ThemePart, Option<String>),
) -> Result<Vec<u8>, SdkError> {
    let part = match kind {
        ThemePart::Header => (Part::Header, "header"),
        ThemePart::Footer => (Part::Footer, "footer"),
    };
    printed_part(state, part, name)
}

/// A part of the active theme as its instance prints it.
fn printed_part(
    state: &State,
    (kind, slug): (Part, &str),
    name: Option<String>,
) -> Result<Vec<u8>, SdkError> {
    let (_, shared, _) = state.live()?;
    state.grants.theme_part().map_err(denied)?;
    if name.as_ref().is_some_and(|name| name.len() > MAX_PART_NAME) {
        return Err(SdkError::Invalid(format!(
            "a part's name is at most {MAX_PART_NAME} bytes"
        )));
    }
    let call = ThemeCall::Part(kind, slug.into(), name, Vec::new());
    let file = match theme_call(state, call)? {
        Value::String(file) => String::from_utf8(file).map_err(|_| failed("a file name".into()))?,
        _ => return Ok(Vec::new()),
    };
    // The theme's instance bounds what it prints, as in a page.
    shared
        .render(&file)
        .map_err(|fault| failed(format!("{fault:?}")))
}

/// `plugin-templates.get-sidebar`: `get_sidebar( $name )` as the active
/// theme prints it.
fn get_sidebar(state: &State, (name,): (Option<String>,)) -> Result<Vec<u8>, SdkError> {
    printed_part(state, (Part::Sidebar, "sidebar"), name)
}

/// `widgets.registered-sidebars`, as JSON.
fn registered_sidebars(state: &State) -> Result<String, SdkError> {
    let call = ThemeCall::Get("wp_registered_sidebars".into(), Vec::new());
    let sidebars = theme_call(state, call)?;
    json_encode(&sidebars)
        .map(|json| String::from_utf8_lossy(&json).into_owned())
        .ok_or(SdkError::Failed("not UTF-8, which cannot cross".into()))
}

/// `attachments.image-source`.
type ImageSrc = (String, u32, u32, bool);

fn unread(unread: Unread) -> SdkError {
    match unread {
        Unread::Hidden(why) => SdkError::Denied(why),
        Unread::Failed(why) => SdkError::Failed(why),
    }
}

/// The keys of `$postarr` a new post is written from, its meta among them.
const POSTARR: [&str; 16] = [
    "post_type",
    "post_title",
    "post_content",
    "post_content_filtered",
    "post_excerpt",
    "post_status",
    "post_name",
    "post_parent",
    "menu_order",
    "comment_status",
    "ping_status",
    "post_password",
    "to_ping",
    "post_date",
    "post_date_gmt",
    "meta_input",
];

/// `$postarr` checked: each of its keys one served or one of `more`, and
/// each value but its meta and terms a string or a number.
fn postarr(postarr: Value, more: &[&str]) -> Result<Value, SdkError> {
    let invalid = |why: String| Err(SdkError::Invalid(why));
    let Value::Array(entries) = &postarr else {
        return invalid("$postarr is an object".into());
    };
    for (key, value) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        if !(POSTARR.contains(&key.as_str()) || more.contains(&key.as_str())) {
            return invalid(format!("{key} is not served"));
        }
        if !["meta_input", "tax_input"].contains(&key.as_str()) && matches!(value, Value::Array(_))
        {
            return invalid(format!("{key} is a string or a number"));
        }
    }
    Ok(postarr)
}

/// `$postarr`'s `meta_input`, each key granted.
fn meta_input(state: &State, entries: &[(Key, Value)]) -> Result<(), SdkError> {
    let meta = match lookup(entries, "meta_input") {
        None => &[][..],
        Some(Value::Array(meta)) => meta,
        Some(_) => return Err(SdkError::Invalid("meta_input is an object".into())),
    };
    for (key, _) in meta {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        state.grants.meta(&key).map_err(denied)?;
    }
    Ok(())
}

/// What the extension registered in its `init`.
fn registered(shared: &Shared, me: usize) -> Option<&Registrations> {
    shared
        .extensions
        .list
        .get(me)
        .map(|extension| &extension.registered)
}

/// The post type `name`, which the manifest grants and the extension
/// registered, with the taxonomies it registered for it.
fn own_type(
    state: &State,
    (shared, me): (&Shared, usize),
    name: &str,
) -> Result<OwnType, SdkError> {
    state.grants.post_type(name).map_err(denied)?;
    let registered = registered(shared, me);
    let own = registered.filter(|own| own.post_types.iter().any(|(own, _)| own == name));
    let statuses = own.map_or(&[][..], |own| &own.post_statuses);
    let statuses = statuses.iter().map(OwnStatus::registered).collect();
    let resolved = own.and_then(|_| shared.resolved().own_type(name, statuses));
    resolved.ok_or(SdkError::Invalid(
        "a post type the extension registered".into(),
    ))
}

/// Core's post types whose terms of an extension's taxonomy are written; the
/// registration dropped one the manifest does not name.
const CORE_LINKED: [&str; 2] = ["post", "page"];

/// The taxonomy `name`, which the manifest grants and the extension
/// registered, with the capability that assigns its terms.
fn own_taxonomy(
    state: &State,
    (shared, me): (&Shared, usize),
    name: &str,
) -> Result<(OwnTaxonomy, String), SdkError> {
    state.grants.taxonomy(name).map_err(denied)?;
    let registered = registered(shared, me);
    let own = registered.filter(|own| own.taxonomy_positions.contains_key(name));
    let resolved = shared.resolved();
    let taxonomy = own.and_then(|_| resolved.owned_taxonomy(name));
    let (_, taxonomy) = taxonomy.ok_or(SdkError::Invalid(
        "a taxonomy the extension registered".into(),
    ))?;
    // Another extension's type is among them only where it links itself.
    let types: Vec<&str> = resolved
        .post_types()
        .map(|(name, _)| name.as_str())
        .collect();
    let hooks = registered.map_or(&[][..], |registered| &registered.hooks);
    ported(taxonomy, (&types, hooks))
}

/// A registered taxonomy as the term writes take it, and the capability
/// that assigns its terms: one over post types extensions registered
/// (`types`), posts or pages, and its terms counted as core counts them or by
/// a callback the extension added as an action (`hooks`), as only those are
/// ported.
fn ported(
    taxonomy: &Taxonomy,
    (types, hooks): (&[&str], &[Hook]),
) -> Result<(OwnTaxonomy, String), SdkError> {
    let args = taxonomy.args.as_array().unwrap_or_default();
    let unported = |what: &str| Err(SdkError::Failed(format!("{what} is not ported")));
    let own = own_taxonomy_of(taxonomy);
    let counter = own.counter.clone();
    // The callable's name is the action its callback is added on.
    let added = |name: &str| hooks.iter().any(|hook| hook.action && hook.hook == name);
    if counter.as_deref().is_some_and(|name| !added(name)) {
        return unported("a count callback the extension did not add as an action");
    }
    let written = |name: &str| types.contains(&name) || CORE_LINKED.contains(&name);
    if !taxonomy.object_types.iter().all(|name| written(name)) {
        return unported("a taxonomy of post types that are not posts, pages or an extension's");
    }
    let caps = lookup(args, "capabilities").and_then(Value::as_array);
    let assign = caps.and_then(|caps| lookup(caps, "assign_terms"));
    let assign = assign.map_or(b"edit_posts".to_vec(), Value::to_php_string);
    Ok((own, String::from_utf8_lossy(&assign).into_owned()))
}

/// A taxonomy the extension registered as its term writes read it, its
/// `update_count_callback` where it is not core's own.
pub(crate) fn own_taxonomy_of(taxonomy: &Taxonomy) -> OwnTaxonomy {
    let args = taxonomy.args.as_array().unwrap_or_default();
    let counter = lookup(args, "update_count_callback").filter(|counter| !counter.is_empty());
    let counter = counter.map(|counter| counter.to_php_string());
    let counter = counter.filter(|counter| counter != b"_update_post_term_count");
    OwnTaxonomy {
        name: taxonomy.name.clone(),
        hierarchical: lookup(args, "hierarchical").is_some_and(|value| !value.is_empty()),
        object_types: taxonomy.object_types.clone(),
        counter: counter.map(|name| String::from_utf8_lossy(&name).into_owned()),
        default_term: lookup(args, "default_term").is_some_and(|term| !term.is_empty()),
    }
}

/// A taxonomy of `tax_input` that is left out, as PHP leaves out one it does
/// not know, when the extension may not write it or did not register it; one
/// whose term writes are not ported stays a failure.
fn left_out(
    found: Result<(OwnTaxonomy, String), SdkError>,
) -> Result<Option<(OwnTaxonomy, String)>, SdkError> {
    match found {
        Ok(taxonomy) => Ok(Some(taxonomy)),
        Err(SdkError::Failed(why)) => Err(SdkError::Failed(why)),
        Err(_) => Ok(None),
    }
}

/// A term `wp_set_object_terms()` takes: a text, or an ID; a negative ID
/// names no term, as PHP finds none.
fn term_given(term: &Value) -> Result<Option<Value>, SdkError> {
    match term {
        Value::Int(id) if *id < 0 => Ok(None),
        Value::Int(_) | Value::String(_) => Ok(Some(term.clone())),
        _ => Err(SdkError::Invalid("a term is an ID or a text".into())),
    }
}

/// The terms `tax_input` gives a taxonomy, a text, an ID or a list of them,
/// `array_filter()`ed when a list.
fn terms_given(terms: &Value) -> Result<Value, SdkError> {
    let Value::Array(list) = terms else {
        return term_given(terms)?.ok_or(SdkError::Invalid(
            "a term of tax_input is an ID or a text".into(),
        ));
    };
    let mut filtered = Vec::new();
    for (key, term) in list {
        let term = term_given(term)?.filter(|term| !term.is_empty());
        filtered.extend(term.map(|term| (key.clone(), term)));
    }
    Ok(Value::Array(filtered))
}

/// `$postarr`'s `tax_input`: each taxonomy the extension's, its terms a
/// text, an ID or a list of them, kept where the user may assign them as
/// PHP keeps them, `array_filter()`ed when a list.
fn tax_input(
    state: &State,
    (site, shared, me): (&dyn Site, &Shared, usize),
    entries: &[(Key, Value)],
) -> Result<Vec<(OwnTaxonomy, Value)>, SdkError> {
    let given = match lookup(entries, "tax_input") {
        None => &[][..],
        Some(Value::Array(given)) => given,
        Some(_) => return Err(SdkError::Invalid("tax_input is an object".into())),
    };
    let mut kept = Vec::new();
    for (name, terms) in given {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        // PHP leaves out a taxonomy it does not know and saves the post; so
        // does an entry the extension may not write or did not register.
        let found = left_out(own_taxonomy(state, (shared, me), &name))?;
        let Some((own, assign)) = found else { continue };
        let terms = terms_given(terms)?;
        if site.user_can(&assign, &[]) {
            kept.push((own, terms));
        }
    }
    Ok(kept)
}

/// The statuses an extension's page is inserted with.
const PAGE_STATUSES: [&[u8]; 2] = [b"draft", b"publish"];

/// `wp_insert_post( $postarr )` of a new post of a type the extension
/// registered and its manifest grants, each meta key and taxonomy granted
/// too; or of a page, under `[capabilities] core_posts`, in `activate` and
/// `upgrade` only, a draft or published, with its `post_author`, as a
/// plugin creates its own pages.
/// Notes that the extension is about to write to WordPress's tables.
pub(crate) fn wrote(state: &State) {
    state.wrote.store(true, Ordering::Relaxed);
}

/// Whether the post write is served in the request `site` answers: an
/// action is the Plugins screen's or the cron's and takes no grant, any
/// other request the kind `[capabilities] post_writes` names.
fn served(state: &State, site: &dyn Site) -> Result<(), SdkError> {
    site.serving()
        .map_or(Ok(()), |kind| state.grants.post_write(kind).map_err(denied))
}

fn insert_post(state: &State, postarr: &str) -> Result<u64, SdkError> {
    let postarr = json(postarr)?;
    let post_type = match lookup(postarr.as_array().unwrap_or_default(), "post_type") {
        None => "post".into(),
        Some(Value::String(name)) => String::from_utf8_lossy(name).into_owned(),
        Some(_) => return Err(SdkError::Invalid("post_type is a string".into())),
    };
    let in_a_request = state.site().is_ok_and(|site| site.serving().is_some());
    if in_a_request && state.grants.other_post(&post_type).is_ok() {
        return others::insert(state, postarr, &post_type);
    }
    if post_type != "page" {
        let (site, shared, me) = state.live()?;
        let postarr = self::postarr(postarr, &["tax_input"])?;
        let entries = postarr.as_array().unwrap_or_default();
        let own = own_type(state, (&shared, me), &post_type)?;
        served(state, site.as_ref())?;
        meta_input(state, entries)?;
        let terms = tax_input(state, (site.as_ref(), &shared, me), entries)?;
        let new = NewPost::Own(own, terms);
        wrote(state);
        return site.insert_post(&postarr, &new).map_err(failed);
    }
    state.grants.core_post(&post_type).map_err(denied)?;
    creating(state, "inserted")?;
    let postarr = self::postarr(postarr, &["post_author"])?;
    let entries = postarr.as_array().unwrap_or_default();
    let status = lookup(entries, "post_status").map(Value::to_php_string);
    if status.is_some_and(|status| !PAGE_STATUSES.contains(&status.as_slice())) {
        return Err(SdkError::Invalid("a page is a draft or published".into()));
    }
    if lookup(entries, "post_author").is_some_and(|author| !matches!(author, Value::Int(0..))) {
        return Err(SdkError::Invalid("post_author is a user's ID".into()));
    }
    meta_input(state, entries)?;
    let site = state.site()?;
    wrote(state);
    site.insert_post(&postarr, &NewPost::Page).map_err(failed)
}

/// The texts of `$commentdata` and the most bytes each takes, as the
/// `wp_comments` columns hold them.
const COMMENT_TEXTS: [(&str, usize); 8] = [
    ("comment_author", 245),
    ("comment_author_email", 100),
    ("comment_author_url", 200),
    ("comment_author_IP", 100),
    ("comment_agent", 254),
    ("comment_content", 65_525),
    ("comment_date", 19),
    ("comment_date_gmt", 19),
];

/// The whole numbers of `$commentdata`.
const COMMENT_NUMBERS: [&str; 4] = [
    "comment_post_ID",
    "comment_parent",
    "user_id",
    "comment_karma",
];

/// Whether `text` is a `Y-m-d H:i:s` date as the database stores them.
fn stored_date(text: &[u8]) -> bool {
    let shape = b"dddd-dd-dd dd:dd:dd";
    text.len() == shape.len()
        && text.iter().zip(shape).all(|(b, s)| match s {
            b'd' => b.is_ascii_digit(),
            _ => b == s,
        })
}

/// `$commentdata` of `wp_insert_comment()` or `wp_new_comment()`, JSON and
/// slashed as PHP takes it: the keys served, each of its type, the comment
/// of a type the manifest names on a post that is there.
fn comment_data<'a>(
    state: &'a State,
    data: &str,
    new: bool,
) -> Result<(&'a Arc<dyn Site>, Value), SdkError> {
    let (site, _, _) = state.live()?;
    let data = json(data)?;
    let Value::Array(entries) = &data else {
        return Err(SdkError::Invalid("the comment data is an object".into()));
    };
    for (key, value) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let text = COMMENT_TEXTS.iter().find(|(name, _)| *name == key);
        let typed = match (key.as_str(), value) {
            ("comment_type", Value::String(_)) => true,
            ("comment_approved", Value::Int(0 | 1)) => !new,
            ("comment_approved", Value::String(status)) => {
                !new && [&b"0"[..], b"1", b"spam", b"trash"].contains(&&status[..])
            }
            (_, Value::String(text_value)) if text.is_some() => {
                let dated = key.starts_with("comment_date");
                let long = text_value.len() > text.map_or(0, |(_, most)| *most);
                !long && (!dated || stored_date(text_value))
            }
            (_, Value::Int(number)) if COMMENT_NUMBERS.contains(&key.as_str()) => {
                *number >= 0 || key == "comment_karma"
            }
            _ => false,
        };
        // `wp_new_comment()` decides the status itself.
        let decided = new && key == "comment_approved";
        let served = !decided
            && (text.is_some()
                || COMMENT_NUMBERS.contains(&key.as_str())
                || ["comment_type", "comment_approved"].contains(&key.as_str()));
        if !served {
            return Err(SdkError::Invalid(format!("{key} is not served")));
        }
        if !typed {
            return Err(SdkError::Invalid(format!("{key} is of another type")));
        }
    }
    let kind = lookup(entries, "comment_type").map(Value::to_php_string);
    let kind = String::from_utf8_lossy(&kind.unwrap_or_default()).into_owned();
    state.grants.comment_type(&kind).map_err(denied)?;
    let post = lookup(entries, "comment_post_ID").map_or(0, Value::to_int);
    let post = site.post(post.cast_unsigned()).map_err(failed)?;
    if post.is_none() {
        return Err(SdkError::Invalid("a post that is there".into()));
    }
    Ok((site, data))
}

/// `wp_insert_comment( $commentdata )`: the comment's ID.
fn insert_comment(state: &State, data: &str) -> Result<u64, SdkError> {
    let (site, data) = comment_data(state, data, false)?;
    wrote(state);
    let inserted = site.insert_comment(&data, false).map_err(failed)?;
    inserted.map_err(failed)
}

/// `wp_new_comment( $commentdata, true )`: the comment's ID, or the code of
/// PHP's `WP_Error` (`comment_duplicate`, `comment_flood`), or
/// `comment_save_error` for its false.
fn new_comment(state: &State, data: &str) -> Result<Result<u64, String>, SdkError> {
    let (site, data) = comment_data(state, data, true)?;
    wrote(state);
    site.insert_comment(&data, true).map_err(failed)
}

/// `wp_set_comment_status( $id, $status )` of a comment the signed in user
/// may moderate: whether the status changed. `hold`, `approve`, `spam` or
/// `trash`; served where `posts.insert` is, never as a visitor.
fn set_comment_status(state: &State, (id, status): (u64, String)) -> Result<bool, SdkError> {
    state.grants.comment_status().map_err(denied)?;
    if !["hold", "approve", "spam", "trash"].contains(&status.as_str()) {
        let why = "the status is hold, approve, spam or trash";
        return Err(SdkError::Invalid(why.into()));
    }
    let (site, _, _) = state.live()?;
    wrote(state);
    site.set_comment_status(id, &status).map_err(unkept)
}

/// `wp_delete_comment( $id, $force )` of a comment of a type the manifest
/// names, for a signed in user who may edit it.
fn delete_comment(state: &State, (id, force): (u64, bool)) -> Result<bool, SdkError> {
    let kinds = state.grants.comment_deletes().map_err(denied)?;
    let (site, _, _) = state.live()?;
    served(state, site.as_ref())?;
    wrote(state);
    site.delete_comment(id, force, &kinds).map_err(unkept)
}

/// `wp_spam_comment( $id )` and the three beside it, of a comment of a type
/// the manifest names, for a signed in user who may edit it.
fn mark_comment(state: &State, id: u64, mark: Mark) -> Result<bool, SdkError> {
    let kinds = state.grants.comment_marks().map_err(denied)?;
    let deletes = state.grants.comment_deletes().unwrap_or_default();
    let (site, _, _) = state.live()?;
    served(state, site.as_ref())?;
    wrote(state);
    site.mark_comment(id, mark, (kinds, &deletes))
        .map_err(unkept)
}

/// A JSON object of the term arguments `keys` names: texts, and `parent`
/// an ID.
fn term_args(args: &str, keys: &[&str]) -> Result<Value, SdkError> {
    let args = json(args)?;
    let Value::Array(entries) = &args else {
        return Err(SdkError::Invalid("the arguments are an object".into()));
    };
    for (key, value) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let typed = match key.as_str() {
            "parent" => matches!(value, Value::Int(_)),
            _ => matches!(value, Value::String(_)),
        };
        if !keys.contains(&key.as_str()) {
            return Err(SdkError::Invalid(format!("{key} is not served")));
        }
        if !typed {
            return Err(SdkError::Invalid(format!("{key} is of another type")));
        }
    }
    Ok(args)
}

/// What a term write answers the guest: its IDs, deletion or list, or PHP's
/// `WP_Error`.
type TermAnswer<T> = Result<T, (String, u64)>;

/// A term write of the taxonomy `taxonomy`, which the extension registered
/// and its manifest grants, made by `call`.
fn write_terms(
    state: &State,
    taxonomy: &str,
    call: Box<dyn FnOnce(OwnTaxonomy) -> TermCall + '_>,
) -> Result<Termed, SdkError> {
    let (site, shared, me) = state.live()?;
    let (own, _) = own_taxonomy(state, (&shared, me), taxonomy)?;
    served(state, site.as_ref())?;
    wrote(state);
    site.write_terms(&call(own)).map_err(failed)
}

/// A term write's answer as the guest takes it.
fn termed<T>(
    termed: Termed,
    answer: impl FnOnce(Termed) -> Option<T>,
) -> Result<TermAnswer<T>, SdkError> {
    match termed {
        Termed::Error(code, term) => Ok(Err((code, term))),
        termed => answer(termed.clone())
            .map(Ok)
            .ok_or(SdkError::Failed(format!(
                "{termed:?} does not answer the call"
            ))),
    }
}

fn ids(termed: Termed) -> Option<(u64, u64)> {
    match termed {
        Termed::Ids(term_id, tt_id) => Some((term_id, tt_id)),
        _ => None,
    }
}

fn deleted(termed: Termed) -> Option<bool> {
    match termed {
        Termed::Deleted(deleted) => Some(deleted),
        _ => None,
    }
}

fn set(termed: Termed) -> Option<Vec<u64>> {
    match termed {
        Termed::Set(tt_ids) => Some(tt_ids),
        _ => None,
    }
}

/// `wp_insert_term( $term, $taxonomy, $args )`.
fn insert_term(
    state: &State,
    (taxonomy, term, args): (String, String, String),
) -> Result<TermAnswer<(u64, u64)>, SdkError> {
    let args = term_args(&args, &["slug", "description", "parent"])?;
    let call = Box::new(|own| TermCall::Insert(own, term.into_bytes(), args));
    termed(write_terms(state, &taxonomy, call)?, ids)
}

/// `wp_update_term( $term_id, $taxonomy, $args )`.
fn update_term(
    state: &State,
    (taxonomy, id, args): (String, u64, String),
) -> Result<TermAnswer<(u64, u64)>, SdkError> {
    let args = term_args(&args, &["name", "slug", "description", "parent"])?;
    termed(
        write_terms(
            state,
            &taxonomy,
            Box::new(|own| TermCall::Update(own, id, args)),
        )?,
        ids,
    )
}

/// `wp_delete_term( $term_id, $taxonomy )`.
fn delete_term(state: &State, (taxonomy, id): (String, u64)) -> Result<bool, SdkError> {
    let deleted = write_terms(state, &taxonomy, Box::new(|own| TermCall::Delete(own, id)))?;
    termed(deleted, self::deleted)?.map_err(|(code, _)| SdkError::Failed(code))
}

/// `wp_set_object_terms( $object_id, $terms, $taxonomy, $append )` of a
/// post of a type the extension registered.
fn set_object_terms(
    state: &State,
    (object, terms, taxonomy, append): (u64, String, String, bool),
) -> Result<TermAnswer<Vec<u64>>, SdkError> {
    let (site, shared, me) = state.live()?;
    own_taxonomy(state, (&shared, me), &taxonomy)?;
    let terms = match json(&terms)? {
        Value::Array(list) => list.into_iter().map(|(_, term)| term).collect(),
        term => vec![term],
    };
    let mut given = Vec::new();
    for term in &terms {
        given.extend(term_given(term)?);
    }
    let post = site.post(object).map_err(failed)?;
    let post = post.ok_or(SdkError::Invalid(
        "a post of a type the extension registered".into(),
    ))?;
    own_type(state, (&shared, me), &post.post_type)?;
    let call = Box::new(move |own| TermCall::SetObject(own, object, given, append));
    termed(write_terms(state, &taxonomy, call)?, set)
}

/// The term taxonomy IDs `update_count_callback` of `taxonomy` was handed,
/// while it runs: the only terms its counts may be of.
fn counting(
    state: &State,
    taxonomy: &str,
    tt_ids: &[u64],
) -> Result<(OwnTaxonomy, Arc<dyn Site>), SdkError> {
    let (site, shared, me) = state.live()?;
    let (own, _) = own_taxonomy(state, (&shared, me), taxonomy)?;
    let running = shared.counting();
    let handed = running.is_some_and(|(owner, name, handed)| {
        owner == me && name == taxonomy && tt_ids.iter().all(|id| handed.contains(id))
    });
    match handed {
        true => Ok((own, site.clone())),
        false => Err(SdkError::Denied(
            "counts are written by the taxonomy's own update_count_callback, of the terms it was given"
                .into(),
        )),
    }
}

/// A count write of the taxonomy `taxonomy`, run by `call`.
fn write_counts(
    state: &State,
    (taxonomy, tt_ids): (&str, &[u64]),
    call: impl FnOnce(OwnTaxonomy) -> TermCall,
) -> Result<(), SdkError> {
    let (own, site) = counting(state, taxonomy, tt_ids)?;
    counted(state, site.as_ref(), &call(own))
}

/// A count write `call` of the site, as the guest takes its answer.
fn counted(state: &State, site: &dyn Site, call: &TermCall) -> Result<(), SdkError> {
    wrote(state);
    let counted = site.write_terms(call).map_err(failed)?;
    termed(counted, |counted| {
        matches!(counted, Termed::Counted).then_some(())
    })?
    .map_err(|(code, _)| SdkError::Failed(code))
}

/// `_update_post_term_count( $terms, $taxonomy )`, which a count callback
/// of the extension's own may run for the terms it was given.
fn count_posts(state: &State, (taxonomy, tt_ids): (String, Vec<u64>)) -> Result<(), SdkError> {
    // A term counted twice is counted once: the list is at most as long as
    // the one the callback was handed.
    let mut seen = BTreeSet::new();
    let tt_ids: Vec<u64> = tt_ids.into_iter().filter(|id| seen.insert(*id)).collect();
    let counts = |own| TermCall::Count(own, tt_ids.clone());
    write_counts(state, (&taxonomy, &tt_ids), counts)
}

/// The `count` of the term taxonomy `tt_id`, set by a count callback.
fn set_count(state: &State, (taxonomy, tt_id, count): (String, u64, u64)) -> Result<(), SdkError> {
    let set = |_| TermCall::SetCount(tt_id, count);
    write_counts(state, (&taxonomy, &[tt_id]), set)
}

/// Refuses a `post_type` in `postarr` that differs from `post_type`.
fn same_type(postarr: &Value, post_type: &str) -> Result<(), SdkError> {
    let entries = postarr.as_array().unwrap_or_default();
    let given = lookup(entries, "post_type").map(Value::to_php_string);
    if given.is_some_and(|given| given != post_type.as_bytes()) {
        return Err(SdkError::Invalid("post_type is the post's own".into()));
    }
    Ok(())
}

/// `wp_update_post( $postarr )` of a post of a type the extension registered
/// and its manifest grants, or of one it changes for the person acting: 0
/// for no such post.
fn update_post(state: &State, postarr: &str) -> Result<u64, SdkError> {
    let postarr = self::postarr(json(postarr)?, &["ID", "post_author", "tax_input"])?;
    let (site, shared, me) = state.live()?;
    let entries = postarr.as_array().unwrap_or_default();
    let id = match lookup(entries, "ID") {
        Some(&Value::Int(id)) if id > 0 => id.cast_unsigned(),
        _ => return Err(SdkError::Invalid("ID is a post's ID".into())),
    };
    let Some(post) = site.post(id).map_err(failed)? else {
        return Ok(0);
    };
    if others::changes(state, site.as_ref(), &post) {
        return others::update(state, postarr, &post);
    }
    let own = own_type(state, (&shared, me), &post.post_type)?;
    same_type(&postarr, &post.post_type)?;
    let postarr = self::postarr(postarr, &["ID"])?;
    served(state, site.as_ref())?;
    meta_input(state, postarr.as_array().unwrap_or_default())?;
    wrote(state);
    let changed = SavedPost {
        post_type: post.post_type,
        registered: Some(own),
        publish: false,
        category: None,
        tags: None,
        terms: Vec::new(),
    };
    site.update_post(&postarr, &changed).map_err(failed)
}

/// `wp_trash_post()`, `wp_untrash_post()` or `wp_delete_post()` of a post of
/// a type the extension registered, or of one it changes for the person
/// acting: false for no such post.
fn remove_post(state: &State, id: u64, removal: Removal) -> Result<bool, SdkError> {
    let (site, shared, me) = state.live()?;
    let Some(post) = site.post(id).map_err(failed)? else {
        return Ok(false);
    };
    if others::changes(state, site.as_ref(), &post) {
        return others::remove(state, &post, removal);
    }
    if post.post_type == "page" && removal == Removal::Untrash {
        return untrash_page(state, site.as_ref(), id);
    }
    let own = own_type(state, (&shared, me), &post.post_type)?;
    served(state, site.as_ref())?;
    wrote(state);
    site.remove_post(id, (&own.name, Some(&own)), removal)
        .map_err(failed)
}

/// `wp_untrash_post()` of a page, which an activation or an upgrade of an
/// extension whose `[capabilities] core_posts` names `page` may do, as it
/// may insert one: a trashed page of its own is found and reused.
fn untrash_page(state: &State, site: &dyn Site, id: u64) -> Result<bool, SdkError> {
    state.grants.core_post("page").map_err(denied)?;
    creating(state, "untrashed")?;
    served(state, site)?;
    wrote(state);
    site.untrash_page(id).map_err(failed)
}

/// Refuses the calls that only an activation or an upgrade makes, where
/// an extension creates the pages it needs.
fn creating(state: &State, done: &str) -> Result<(), SdkError> {
    let creating = [Lifecycle::Activate, Lifecycle::Upgrade];
    match state.lifecycle {
        Some(which) if creating.contains(&which) => Ok(()),
        _ => Err(SdkError::Failed(format!(
            "a page is {done} in activate and upgrade only"
        ))),
    }
}

/// What a user write answers the guest: the user's ID, or PHP's `WP_Error`
/// code.
type UserAnswer = Result<u64, String>;

/// Refuses a write of the user `id` to a person who may not edit them, in
/// the same words whether or not the user exists; where nobody acts,
/// `alone` says whether the grant is enough.
fn may_edit_user(site: &dyn Site, id: u64, alone: bool) -> Result<(), SdkError> {
    match site.edits_user(id).unwrap_or(alone) {
        true => Ok(()),
        false => Err(denied("the person acting may not edit this user".into())),
    }
}

/// `wp_update_user()` of the user `id` (SDK 0.9), each field one `[users]
/// write` grants, for a person who may edit the user, or where nobody acts.
fn update_user(
    state: &State,
    (id, fields): (u64, Vec<(String, String)>),
) -> Result<UserAnswer, SdkError> {
    for (field, _) in &fields {
        state.grants.user_write(field).map_err(denied)?;
    }
    let site = state.site()?;
    may_edit_user(site.as_ref(), id, true)?;
    wrote(state);
    site.update_user(id, &fields).map_err(failed)
}

/// The user `id`'s sign in name changed to `login`, under `[users]
/// login_write` (SDK 0.9), for a person who may edit the user, and never
/// where nobody acts.
fn update_login(state: &State, (id, login): (u64, String)) -> Result<UserAnswer, SdkError> {
    let site = state.site()?;
    state.grants.login_write().map_err(denied)?;
    may_edit_user(site.as_ref(), id, false)?;
    wrote(state);
    site.update_login(id, &login).map_err(not_done)
}

/// The fields a new account is given beside its role.
const NEW_USER: [&str; 6] = [
    "user_login",
    "user_pass",
    "user_email",
    "first_name",
    "last_name",
    "display_name",
];

fn not_done(why: NotDone) -> SdkError {
    match why {
        NotDone::Denied(why) => SdkError::Denied(why),
        NotDone::Failed(why) => SdkError::Failed(why),
    }
}

/// The request an account call runs in, one still to be answered, whose
/// answer is its visitor's alone from here on.
fn accounts(state: &State) -> Result<Live<'_>, SdkError> {
    sending(state)?;
    state.live().inspect(|(_, shared, _)| shared.personal())
}

/// `wp_insert_user()` of a new account with `role` (SDK 0.9), a role
/// `[users] create` names.
fn insert_user(
    state: &State,
    (role, fields): (String, Vec<(String, String)>),
) -> Result<UserAnswer, SdkError> {
    let (site, shared, me) = accounts(state)?;
    state.grants.creates(&role).map_err(denied)?;
    if let Some((field, _)) = fields.iter().find(|(f, _)| !NEW_USER.contains(&f.as_str())) {
        let why = format!("{field} is not a field of a new account");
        return Err(SdkError::Invalid(why));
    }
    shared.try_account().map_err(denied)?;
    wrote(state);
    let created = site.insert_user(&role, &fields, &state.grants);
    let created = created.map_err(not_done)?;
    if let Ok(id) = created {
        shared.created(me, id);
    }
    Ok(created)
}

/// `wp_update_user()` of the current user's own account (SDK 0.9), each
/// field one `[users] own` grants.
fn update_own(
    state: &State,
    (fields, password): (Vec<(String, String)>, Option<String>),
) -> Result<UserAnswer, SdkError> {
    let (site, ..) = accounts(state)?;
    for (field, _) in &fields {
        state.grants.own_write(field).map_err(denied)?;
    }
    wrote(state);
    site.update_own(&fields, password.as_deref(), &state.grants)
        .map_err(not_done)
}

/// The fields of another person's account a customer's change takes.
const CUSTOMER: [&str; 2] = ["user_email", "user_pass"];

/// The request a change of another person's account is made in, which the
/// person acting sent themselves: a nonce of theirs came in it and the
/// extension checked it, or the REST API let them in. Never an action's or
/// the cron's.
fn attended(state: &State) -> Result<Live<'_>, SdkError> {
    let live = accounts(state)?;
    let (site, shared, me) = &live;
    let user = site.current_user();
    let sent = match site.serving() {
        Some("rest") => site.vouched(),
        Some(_) => shared.vouched(*me, user),
        None => false,
    };
    if user == 0 || !sent {
        return Err(denied(
            "another person's account changes for a signed in person, after their nonce passed"
                .into(),
        ));
    }
    Ok(live)
}

/// `wp_update_user()` of a customer's address and password (SDK 0.10),
/// under `[users] customers`.
fn update_customer(
    state: &State,
    (id, fields): (u64, Vec<(String, String)>),
) -> Result<UserAnswer, SdkError> {
    let roles = state.grants.customers().map_err(denied)?;
    if let Some((field, _)) = fields.iter().find(|(f, _)| !CUSTOMER.contains(&f.as_str())) {
        return Err(SdkError::Invalid(format!(
            "{field} is not a field of a customer it changes"
        )));
    }
    let (site, ..) = attended(state)?;
    wrote(state);
    site.update_customer(id, &fields, roles).map_err(not_done)
}

/// `wp_delete_user()` of a customer (SDK 0.10), under `[users]
/// delete_customers`.
fn delete_customer(state: &State, (id, reassign): (u64, Option<u64>)) -> Result<bool, SdkError> {
    let roles = state.grants.deleted_customers().map_err(denied)?;
    let (site, ..) = attended(state)?;
    wrote(state);
    site.delete_customer(id, reassign, roles).map_err(not_done)
}

/// `wp_signon()` (SDK 0.9), under `[users] sign_in`.
fn sign_on(
    state: &State,
    (login, password, remember): (String, String, bool),
) -> Result<SignedOn, SdkError> {
    let (site, ..) = accounts(state)?;
    let granted = state.grants.users_flag(state.grants.sign_in, "sign_in");
    granted.map_err(denied)?;
    site.sign_on(&login, &password, remember).map_err(not_done)
}

/// `wp_set_current_user()` and `wp_set_auth_cookie()` (SDK 0.9), under
/// `[users] sessions`: of the account the extension created in this request
/// or of the current user, never of another it names.
fn start_session(state: &State, (id, remember): (u64, bool)) -> Result<(), SdkError> {
    let (site, shared, me) = accounts(state)?;
    let granted = state.grants.users_flag(state.grants.sessions, "sessions");
    granted.map_err(denied)?;
    if !shared.created_by(me, id) && (id == 0 || site.current_user() != id) {
        return Err(denied(
            "a session starts for an account it created in this request, or for the current user"
                .into(),
        ));
    }
    site.start_session(id, remember).map_err(not_done)
}

/// `wp_logout()` (SDK 0.9), under `[users] log_out`.
fn log_out(state: &State) -> Result<bool, SdkError> {
    let (site, ..) = accounts(state)?;
    let granted = state.grants.users_flag(state.grants.log_out, "log_out");
    granted.map_err(denied)?;
    site.log_out().map_err(not_done)
}

fn current_time(state: &State, (kind, gmt): (String, bool)) -> Result<Lifted, SdkError> {
    let value = state.site()?.current_time(&kind, gmt).map_err(failed)?;
    crossed(&value)
}

/// The most a file copied from the package into the uploads folder holds.
const MAX_COPY: u64 = 16 << 20;

/// The fields an extension's attachment takes, as WooCommerce gives its
/// placeholder image's.
const ATTACHMENT: [&str; 6] = [
    "guid",
    "post_mime_type",
    "post_title",
    "post_content",
    "post_excerpt",
    "post_status",
];

/// `copy()` of the package's `public/<source>` to `target` within the
/// uploads folder, where no file is there yet: whether it was written.
fn copy_file(state: &State, source: &str, target: &str) -> Result<bool, SdkError> {
    state.grants.upload(target).map_err(denied)?;
    let bytes = package_file(&state.folder.join("public"), source)?;
    state.site()?.place_upload(target, &bytes).map_err(failed)
}

/// The plain file `source` within the package's `public` folder, no link
/// leading out of it, of at most [`MAX_COPY`] bytes.
fn package_file(public: &std::path::Path, source: &str) -> Result<Vec<u8>, SdkError> {
    use std::io::Read as _;
    let unread = || SdkError::Invalid(format!("{source} is not a file of the package"));
    if !crate::grants::relative(source) {
        return Err(unread());
    }
    let path = public.join(source).canonicalize().map_err(|_| unread())?;
    let within = public
        .canonicalize()
        .is_ok_and(|public| path.starts_with(public));
    let file = std::fs::File::open(&path).ok().filter(|_| within);
    let file = file.filter(|file| file.metadata().is_ok_and(|meta| meta.is_file()));
    let mut bytes = Vec::new();
    let read = file.map(|file| file.take(MAX_COPY + 1).read_to_end(&mut bytes));
    read.and_then(Result::ok).ok_or_else(unread)?;
    if bytes.len() as u64 > MAX_COPY {
        return Err(SdkError::Invalid(format!("{source} is larger than 16 MiB")));
    }
    Ok(bytes)
}

/// `$attachment` as JSON, a string or a number for each of the `allowed`
/// fields and no other.
pub(crate) fn attachment_fields(attachment: &str, allowed: &[&str]) -> Result<Value, SdkError> {
    let attachment = json(attachment)?;
    let Value::Array(entries) = &attachment else {
        return Err(SdkError::Invalid("$attachment is an object".into()));
    };
    for (key, value) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        if !allowed.contains(&key.as_str()) {
            return Err(SdkError::Invalid(format!("{key} is not served")));
        }
        if matches!(value, Value::Array(_)) {
            return Err(SdkError::Invalid(format!("{key} is a string or a number")));
        }
    }
    Ok(attachment)
}

/// `wp_insert_attachment( $attachment, $file )` of a file the manifest
/// grants, `$attachment` of the fields an extension's attachment takes.
fn insert_attachment(state: &State, attachment: &str, file: &str) -> Result<u64, SdkError> {
    state.grants.upload(file).map_err(denied)?;
    let attachment = attachment_fields(attachment, &ATTACHMENT)?;
    state
        .site()?
        .insert_attachment(&attachment, file)
        .map_err(failed)
}

/// `wp_generate_attachment_metadata()` of attachment `id` of a file the
/// manifest grants, saved: the metadata.
fn generate_metadata(state: &State, id: u64, file: &str) -> Result<Lifted, SdkError> {
    state.grants.upload(file).map_err(denied)?;
    let meta = state
        .site()?
        .attachment_metadata(id, file)
        .map_err(failed)?;
    crossed(&meta)
}

/// What a call that keeps a file of the request answers: PHP's own error
/// message, or the value.
type Upload<T> = Result<T, String>;

/// `wp_handle_upload()` of the file of the request that arrived as
/// `tmp_name`, kept in `folder` of the uploads folder (the media library's
/// own when empty): `file` within the uploads folder, `url` and `type` as
/// JSON, or the `error` PHP gives.
fn handle_upload(
    state: &State,
    tmp_name: String,
    folder: &str,
) -> Result<Upload<String>, SdkError> {
    let who = state.grants.upload_handlers().map_err(denied)?;
    state.grants.upload_target(folder).map_err(denied)?;
    let ask = UploadAsk { tmp_name, who };
    let kept = state.site()?.handle_upload(&ask, folder).map_err(unkept)?;
    match kept {
        Ok(kept) => kept_json(kept).map(Ok),
        Err(error) => Ok(Err(error)),
    }
}

/// The longest name a sideloaded file is given.
const MAX_SIDELOAD_NAME: usize = 255;

/// Why a sideload is refused to who is acting.
const NO_UPLOADS: &str = "the person acting may not upload files, and the manifest's [uploads] handle does not name visitors";

/// `wp_handle_sideload()` of `bytes` as the file `name` in `folder`, one of
/// the manifest's: `file` within the uploads folder, `url` and `type` as
/// JSON, or the `error` PHP gives. Counted with the request's kept bytes. In a
/// request it takes a user who may upload files, or `[uploads] handle`'s
/// `visitors`; an action and the cron have no such user to ask.
fn sideload(
    state: &State,
    (folder, name, bytes): (String, String, Vec<u8>),
) -> Result<Upload<String>, SdkError> {
    state.grants.upload_sideload(&folder).map_err(denied)?;
    if name.is_empty() || name.len() > MAX_SIDELOAD_NAME {
        return Err(SdkError::Invalid(format!(
            "a file name is 1 to {MAX_SIDELOAD_NAME} bytes"
        )));
    }
    let (site, shared, _) = state.live()?;
    let visitors = state.grants.upload_handlers().is_ok_and(|who| who.visitors);
    if site.serving().is_some() && !visitors && !site.user_can("upload_files", &[]) {
        return Err(denied(NO_UPLOADS.into()));
    }
    if !shared.charge(bytes.len() as u64) {
        return Err(SdkError::Invalid(
            "a request writes at most 16 MiB to kept files".into(),
        ));
    }
    match site.sideload(&folder, &name, bytes).map_err(unkept)? {
        Ok(kept) => kept_json(kept).map(Ok),
        Err(error) => Ok(Err(error)),
    }
}

/// The most bytes one `uploads.read-handled` answers.
const MAX_HANDLED_READ: u32 = 1 << 20;

/// `uploads.read-handled`: at most `limit` bytes from `offset` of the file
/// `wp_handle_upload` runs over.
fn read_handled(state: &State, (offset, limit): (u64, u32)) -> Result<Vec<u8>, SdkError> {
    state.grants.upload_contents().map_err(denied)?;
    if limit > MAX_HANDLED_READ {
        return Err(SdkError::Invalid("a read is at most 1 MiB".into()));
    }
    let (site, shared, _) = state.live()?;
    let Some(bytes) = site.handled_contents(offset, limit as usize) else {
        return Err(denied(
            "a file being uploaded is read in a callback of wp_handle_upload".into(),
        ));
    };
    if !shared.charge_handled(bytes.len() as u64) {
        return Err(SdkError::Invalid(
            "a request reads at most 64 MiB of files being uploaded".into(),
        ));
    }
    Ok(bytes)
}

/// `files.put-file`: `bytes` written as `path`, a file of a type
/// `[uploads] write` names right inside one of its folders, for the web to
/// read, replacing the file there: whether it was written (a file already
/// holding the bytes is left alone). A file is at most 4 MiB, an extension
/// keeps at most 256 files and 32 MiB, and a request writes 16 MiB of them.
fn put_file(state: &State, (path, bytes): (String, Vec<u8>)) -> Result<bool, SdkError> {
    let (folder, name) = state.grants.upload_public(&path).map_err(denied)?;
    if bytes.len() > crate::MAX_PUBLIC_FILE {
        return Err(SdkError::Invalid("a file is at most 4 MiB".into()));
    }
    let (site, shared, _) = state.live()?;
    if !shared.charge(bytes.len() as u64) {
        return Err(SdkError::Invalid(
            "a request writes at most 16 MiB to kept files".into(),
        ));
    }
    let folders = state.grants.upload_folder_names();
    site.put_public((&folder, &name), &bytes, &folders)
        .map_err(unkept)
}

/// `files.delete-file`: the file `path`, of a type `[uploads] write` names,
/// deleted: whether a plain file was there.
fn delete_file(state: &State, path: &str) -> Result<bool, SdkError> {
    let (folder, name) = state.grants.upload_public(path).map_err(denied)?;
    state.site()?.delete_public(&folder, &name).map_err(unkept)
}

/// `wp_handle_upload()`'s `file`, `url` and `type` as JSON.
fn kept_json(kept: Stored) -> Result<String, SdkError> {
    let field =
        |name: &str, text: String| (Key::String(name.into()), Value::String(text.into_bytes()));
    let list = vec![
        field("file", kept.file),
        field("url", kept.url),
        field("type", kept.mime),
    ];
    let json = json_encode(&Value::Array(list));
    let json = json.map(|json| String::from_utf8_lossy(&json).into_owned());
    json.ok_or(SdkError::Failed("not UTF-8, which cannot cross".into()))
}

/// What a refused or failed keep of a file answers.
fn unkept(why: Unkept) -> SdkError {
    match why {
        Unkept::Denied(why) => denied(why),
        Unkept::Failed(why) => failed(why),
    }
}

/// `media_handle_upload()` of that file attached to post `post`, 0 for
/// none: the attachment's ID.
fn media_handle_upload(
    state: &State,
    tmp_name: String,
    post: u64,
) -> Result<Upload<u64>, SdkError> {
    let who = state.grants.upload_handlers().map_err(denied)?;
    let ask = UploadAsk { tmp_name, who };
    state
        .site()?
        .media_handle_upload(&ask, post)
        .map_err(unkept)
}

/// A folder of the extension's own made and kept from the web as
/// WooCommerce keeps its uploads and logs.
fn protect_folder(state: &State, folder: &str, htaccess: &str) -> Result<(), SdkError> {
    state.grants.upload_folder(folder).map_err(denied)?;
    if !matches!(htaccess, "deny from all" | "Options -Indexes") {
        let why = ".htaccess is deny from all or Options -Indexes";
        return Err(SdkError::Invalid(why.into()));
    }
    state
        .site()?
        .protect_folder(folder, htaccess)
        .map_err(failed)
}

/// `constant( $name )` of a constant the manifest names, as configured.
fn constant(state: &State, name: &str) -> Result<Option<Lifted>, SdkError> {
    if let Err(why) = state.grants.constant(name) {
        // A constant the manifest names but the site withheld reads as not
        // defined (ADR 0032); one it does not name is denied.
        return state
            .declared
            .constant(name)
            .map(|()| None)
            .map_err(|_| denied(why));
    }
    // A value with a login is never given, whatever its name. The loader
    // keeps such values out already; this guards a `Runtime::with_constants`
    // caller that passes a map it has not filtered.
    let text = state
        .constants
        .get(name)
        .filter(|text| !hyscribe_config::secret_value(text))
        .cloned();
    text.map(|text| crossed(&constant_value(text))).transpose()
}

/// A configured constant's text as PHP would hold it written in
/// `wp-config.php`: `true` and `false` as booleans, an integer as a number.
pub(crate) fn constant_value(text: String) -> Value {
    let number = text.parse::<i64>().ok().filter(|n| n.to_string() == text);
    match (text.to_ascii_lowercase().as_str(), number) {
        ("true", _) => Value::Bool(true),
        ("false", _) => Value::Bool(false),
        (_, Some(n)) => Value::Int(n),
        _ => Value::String(text.into_bytes()),
    }
}

/// `$wpdb->prefix` and `$wpdb->get_charset_collate()` (SDK 0.7).
fn database(state: &State) -> Result<(String, String), SdkError> {
    state
        .reading_site()
        .and_then(|site| site.database().map_err(failed))
}

/// Why a delta made nothing, as the guest is told.
fn unmade(unmade: Unmade) -> SdkError {
    match unmade {
        Unmade::Invalid(why) => SdkError::Invalid(why),
        Unmade::Failed(why) => SdkError::Failed(why),
    }
}

/// `dbDelta()` of the extension's own tables (SDK 0.7, ADR 0025), served in
/// `activate`, `upgrade` and `uninstall` only.
fn delta(state: &State, queries: &str) -> Result<Vec<String>, SdkError> {
    let schema = [
        Lifecycle::Activate,
        Lifecycle::Upgrade,
        Lifecycle::Uninstall,
    ];
    if !state.lifecycle.is_some_and(|which| schema.contains(&which)) {
        let why = "dbDelta runs in activate, upgrade and uninstall only";
        return Err(SdkError::Failed(why.into()));
    }
    if state.queried {
        let why = "dbDelta runs before the extension's first statement";
        return Err(SdkError::Invalid(why.into()));
    }
    let own = &state.grants.database.own;
    if own.is_empty() && !state.declared.database.own.is_empty() {
        return Err(failed("none of its own tables is approved".into()));
    }
    if own.is_empty() {
        return Err(denied("[database] own is not in the manifest".into()));
    }
    state
        .site()
        .and_then(|site| site.delta(queries, own).map_err(unmade))
}

/// Refused in a transaction, whose locks DDL on a connection of its own
/// would wait for.
fn no_transaction(state: &State) -> Result<(), SdkError> {
    match state.transaction {
        None => Ok(()),
        Some(_) => Err(SdkError::Invalid(
            "a table is not dropped or emptied in a transaction".into(),
        )),
    }
}

/// `ALTER TABLE` adding an index `[database] indexes` declares, in
/// `activate` and `upgrade`, or dropping it, in `uninstall`, unless another
/// active plugin declares it too (ADR 0003).
fn core_index(state: &State, name: &str, add: bool) -> Result<bool, SdkError> {
    let served = match add {
        true => [Lifecycle::Activate, Lifecycle::Upgrade].as_slice(),
        false => &[Lifecycle::Uninstall],
    };
    if !state.lifecycle.is_some_and(|which| served.contains(&which)) {
        let why = "an index is added in activate and upgrade, and dropped in uninstall, only";
        return Err(SdkError::Failed(why.into()));
    }
    if state.queried {
        let why = "an index is added or dropped before the extension's first statement";
        return Err(SdkError::Invalid(why.into()));
    }
    if state.wrote.load(Ordering::Relaxed) {
        let why =
            "an index is added or dropped before the extension's first write to WordPress's tables";
        return Err(SdkError::Invalid(why.into()));
    }
    let index = state.grants.database.index(name).map_err(denied);
    let (index, (site, shared, _)) =
        index.and_then(|index| state.live().map(|live| (index, live)))?;
    let mut others = shared.extensions.others.iter();
    if !add && others.any(|other| other.names_index(&index)) {
        return Ok(false);
    }
    site.core_index(&index, add).map_err(failed)
}

/// `START TRANSACTION` (SDK 0.9, ADR 0025): one at a time, and none without
/// a table to write.
fn begin(state: &mut State) -> Result<Begun, SdkError> {
    let tables = &state.grants.database;
    if tables.own.is_empty() && tables.write.is_empty() {
        let why = "[database] own and write are not in the manifest";
        return Err(denied(why.into()));
    }
    if state.transaction.is_some() {
        let why = "the extension's transaction is open already";
        return Err(SdkError::Invalid(why.into()));
    }
    let opened = state.site().cloned().and_then(|site| {
        let begun = site.begin(&state.slug).map_err(failed);
        begun.map(|begun| (site, begun))
    });
    let (site, begun) = opened?;
    state.queried = true;
    state.transaction = Some(Transaction::new(site, begun));
    Ok(begun)
}

/// `COMMIT` or `ROLLBACK` of the extension's transaction.
fn end(state: &mut State, commit: bool) -> Result<(), SdkError> {
    let Some(open) = state.transaction.take() else {
        return Err(SdkError::Invalid("no transaction is open".into()));
    };
    match commit {
        true => open.commit().map_err(failed),
        false => Ok(()),
    }
}

/// `work`'s answer, its time counted as the call's, which ends here when that
/// was the last of it: the epoch ticker may lag (on macOS it does).
fn charged<T>(state: &mut State, work: impl FnOnce(&mut State) -> T) -> wasmtime::Result<T> {
    charged_of(state, work, |_| None, |_| false)
}

/// [`charged`], but for an answer `own` says took less than the whole, and
/// `committed` says whether the call ended a commit successfully.
fn charged_of<T>(
    state: &mut State,
    work: impl FnOnce(&mut State) -> T,
    own: impl FnOnce(&T) -> Option<Duration>,
    committed: impl FnOnce(&T) -> bool,
) -> wasmtime::Result<T> {
    let began = state.meter.wall();
    let answer = work(state);
    let took = state.meter.wall().saturating_sub(began);
    let took = own(&answer).map_or(took, |own| own.min(took));
    state.meter.charge(Times {
        ran: took,
        wall: took,
    });
    if committed(&answer) {
        state.after_commit();
    }
    match state.time_left().is_zero() {
        true => Err(Trap::Interrupt.into()),
        false => Ok(answer),
    }
}

/// The most time an extension's own tables take to change in a request.
const MAX_ALTERING: Duration = Duration::from_secs(60);

/// Whether the extension may drop its own tables and change their keys here
/// (SDK 0.10, ADR 0025): approved, in `activate` or `upgrade`, or in a
/// request whose sender it checked, by their nonce and a capability of
/// theirs; never for a visitor, a save's hooks or the cron. Before its first
/// statement, whose locks would hold the change up.
fn alters(state: &State) -> Result<(), SdkError> {
    if !state.grants.database.alter {
        let why = "[database] alter is not in the manifest, or not approved";
        return Err(denied(why.into()));
    }
    let (site, shared, me) = state.live()?;
    let user = site.current_user();
    let may = match (state.lifecycle, site.serving()) {
        (Some(Lifecycle::Activate | Lifecycle::Upgrade), _) => true,
        (Some(_), _) | (None, None) => false,
        (None, Some("rest")) => user != 0 && site.vouched() && shared.allowed(me),
        (None, Some(_)) => user != 0 && shared.checked(me, user),
    };
    if !may {
        let why = "an own table changes in activate and upgrade, or once a nonce and a capability of a signed in person passed";
        return Err(denied(why.into()));
    }
    // The change commits at once, so a save it is part of could not undo it,
    // and it waits for the tables an open transaction holds.
    if state.lifecycle.is_none() && !site.settled() {
        let why = "an own table changes with no save and no transaction open";
        return Err(denied(why.into()));
    }
    if state.queried {
        let why = "an own table changes before the extension's first statement";
        return Err(SdkError::Invalid(why.into()));
    }
    match state.altering < MAX_ALTERING {
        true => Ok(()),
        false => Err(SdkError::Failed(
            "its own tables took too long to change in this request".into(),
        )),
    }
}

/// `work`, its time kept towards [`MAX_ALTERING`].
fn altering<T>(state: &mut State, work: impl FnOnce(&State) -> T) -> T {
    let began = state.meter.wall();
    let done = work(state);
    state.altering += state.meter.wall().saturating_sub(began);
    done
}

/// `ALTER TABLE` of an own table: its keys, and columns added.
fn alter_table(state: &mut State, sql: &str) -> Result<(), SdkError> {
    alters(state)?;
    altering(state, |state| {
        let own = &state.grants.database.own;
        let mut left = MAX_ALTERING.saturating_sub(state.altering);
        if state.long_call.is_some() {
            left = left.min(state.time_left());
        }
        let site = state.site();
        site.and_then(|site| site.alter_table(sql, own, left).map_err(unmade))
    })
}

/// `DROP TABLE` of an own table: in `uninstall` any the manifest declares
/// its own, whatever was approved (ADR 0032), and where [`alters`] says so
/// an approved one.
fn drop_table(state: &mut State, name: &str) -> Result<(), SdkError> {
    if state.lifecycle != Some(Lifecycle::Uninstall) {
        alters(state)?;
        state.grants.database.owns(name).map_err(denied)?;
        return altering(state, |state| {
            let site = state.site();
            site.and_then(|site| site.drop_table(name).map_err(failed))
        });
    }
    let owned = state.declared.database.owns(name).map_err(denied);
    let site = owned
        .and_then(|()| no_transaction(state))
        .and_then(|()| state.site());
    site.and_then(|site| site.drop_table(name).map_err(failed))
}

/// `TRUNCATE TABLE` of an own table, which PHP plugins run to empty a cache.
fn truncate_table(state: &State, name: &str) -> Result<(), SdkError> {
    let owned = state.grants.database.owns(name).map_err(denied);
    let site = owned
        .and_then(|()| no_transaction(state))
        .and_then(|()| state.site());
    site.and_then(|site| site.truncate_table(name).map_err(failed))
}

/// A piece of a statement (`db.piece`): a prepared query and its
/// arguments, or text given as it is.
type Fragment = (String, Option<Vec<Lifted>>);

/// What a statement answered (`db.answer`): the rebuilt statement, the
/// column names, the rows, the rows affected, the insert id, the server's
/// error.
type Answered = (
    String,
    Vec<String>,
    Vec<Vec<Option<Vec<u8>>>>,
    u64,
    u64,
    Option<String>,
);

/// The least and the most time a statement runs with (ADR 0025).
const STATEMENT_TIME: (Duration, Duration) = (Duration::from_millis(1), Duration::from_millis(500));

/// Why the checker refused a statement, as the guest is told.
fn refused(refused: Refused) -> SdkError {
    match refused {
        Refused::Invalid(why) => SdkError::Invalid(why),
        Refused::NotAllowed(what) => SdkError::Invalid(format!("not allowed: {what}")),
        Refused::RoundTrip => {
            SdkError::Invalid("the statement did not print as it was checked".into())
        }
        Refused::Table(table) => denied(format!("{table} is not a table [database] grants")),
        Refused::Personal(column) => denied(format!("{column} needs [database] personal")),
        Refused::Secret(column) => denied(format!("{column} of users is not served")),
    }
}

/// The statement `pieces` make, `$wpdb->prepare()` run on each prepared one.
fn statement(pieces: Vec<Fragment>) -> Result<Prepared, SdkError> {
    pieces
        .into_iter()
        .try_fold(Prepared::default(), |mut statement, (query, args)| {
            let piece = match args {
                None => Prepared::raw(&query).map_err(refused),
                Some(args) => {
                    lifted_all(args).and_then(|args| prepare(&query, &args).map_err(refused))
                }
            };
            piece.map(|piece| {
                statement.append(piece);
                statement
            })
        })
}

/// The site's table prefix, asked once a store.
fn table_prefix(state: &mut State) -> Result<String, SdkError> {
    let prefix = match state.prefix.take() {
        Some(prefix) => Ok(prefix),
        None => database(state).map(|(prefix, _)| prefix),
    };
    state.prefix = prefix.as_ref().ok().cloned();
    prefix
}

/// `SHOW FULL COLUMNS` of a table the `[database]` grant names, which the
/// helpers check their values against.
fn columns(state: &mut State, table: &str) -> Result<Vec<Column>, SdkError> {
    shaped(state, table).and_then(|site| site.columns(table).map_err(failed))
}

/// The site of a call that reads the shape of a table `[database]` grants,
/// by its name with the prefix.
fn shaped(state: &mut State, table: &str) -> Result<Arc<dyn Site>, SdkError> {
    table_prefix(state).and_then(|prefix| {
        let tables = &state.grants.database;
        let name = table.strip_prefix(prefix.as_str()).unwrap_or_default();
        let lists = [&tables.own, &tables.read, &tables.write];
        match lists.iter().any(|list| list.contains(name)) {
            true => state.site().cloned(),
            false => Err(denied(format!("{table} is not a table [database] grants"))),
        }
    })
}

/// `SHOW TABLES LIKE $table`: whether a granted table is there.
fn table_exists(state: &mut State, table: &str) -> Result<bool, SdkError> {
    shaped(state, table).and_then(|site| site.has_table(table).map_err(failed))
}

/// `SHOW COLUMNS FROM $table LIKE $column`: whether a granted table has the
/// column, as the server matches its names, false for no table.
fn column_exists(state: &mut State, table: &str, column: &str) -> Result<bool, SdkError> {
    let site = shaped(state, table)?;
    if !site.has_table(table).map_err(failed)? {
        return Ok(false);
    }
    let columns = site.columns(table).map_err(failed)?;
    Ok(columns
        .iter()
        .any(|(name, ..)| name.eq_ignore_ascii_case(column)))
}

/// `SHOW INDEX FROM $table` of a granted table.
fn table_indexes(state: &mut State, table: &str) -> Result<Vec<Index>, SdkError> {
    shaped(state, table).and_then(|site| site.indexes(table).map_err(failed))
}

/// The users who asks may see, for the row scopes of `users` and
/// `usermeta`: asked once a store, of an extension granted their rows.
fn readers(state: &mut State, site: &Arc<dyn Site>) -> Result<Shown, SdkError> {
    let tables = &state.grants.database;
    if !["users", "usermeta"]
        .iter()
        .any(|t| tables.read.contains(*t))
    {
        return Ok(Shown::Me(0));
    }
    if let Some(readers) = state.readers {
        return Ok(readers);
    }
    let readers = site.shown_users().map_err(failed)?;
    state.readers = Some(readers);
    Ok(readers)
}

/// The statement `made` makes, checked against the `[database]` grant
/// (ADR 0025), and the site to run it on.
fn granted(
    state: &mut State,
    made: impl FnOnce() -> Result<Prepared, SdkError>,
) -> Result<(CheckedStatement, Arc<dyn Site>), SdkError> {
    let site = table_prefix(state)
        .and_then(|prefix| state.reading_site().cloned().map(|site| (prefix, site)));
    let loading = matches!(state.phase, Phase::Init);
    site.and_then(|(prefix, site)| {
        // In `init` only the extension's own tables are read, no user rows.
        let readers = match loading {
            true => Shown::Me(0),
            false => readers(state, &site)?,
        };
        let scopes = state.grants.scopes(readers);
        let tables = &state.grants.database;
        let none = std::collections::BTreeSet::new();
        let policy = Policy {
            prefix: &prefix,
            own: &tables.own,
            read: if loading { &none } else { &tables.read },
            write: if loading { &none } else { &tables.write },
            personal: tables.personal,
            scopes: &scopes,
        };
        let checked = made().and_then(|statement| check(policy, &statement).map_err(refused));
        checked.map(|checked| (checked, site))
    })
}

/// `$wpdb->query()` (SDK 0.7, ADR 0025): the statement checked against the
/// `[database]` grant and run within what is left of the call's time, that
/// time counted as the call's; one cut at its limit, or one that takes the
/// call past its budget, ends the call as a timeout. The server's error is the guest's to read, as `$wpdb` keeps it.
fn query_db(
    state: &mut State,
    pieces: Vec<Fragment>,
) -> wasmtime::Result<Result<Answered, SdkError>> {
    let loading = matches!(state.phase, Phase::Init);
    let ready = granted(state, || statement(pieces)).and_then(|ready| {
        if ready.0.kind() == Kind::Truncate {
            no_transaction(state)?;
        }
        if loading && (ready.0.kind() != Kind::Select || ready.0.locking()) {
            let why = "init reads its own tables with a SELECT that locks nothing";
            return Err(SdkError::Invalid(why.into()));
        }
        Ok(ready)
    });
    let (checked, site) = match ready {
        Ok(ready) => ready,
        Err(why) => return Ok(Err(why)),
    };
    let is_write = checked.kind() != Kind::Select;
    if is_write && let Err(err) = may_write(state) {
        return Ok(Err(err));
    }
    let autocommit = is_write && state.transaction.is_none();
    let (least, most) = STATEMENT_TIME;
    let (rows, bytes) = state.answers;
    let bounds = Bounds {
        time: state.time_left().clamp(least, most),
        rows,
        bytes,
    };
    state.queried = true;
    // Kept before the statement runs, so a write after it loads `init` again.
    if loading
        && !state
            .init_reads
            .iter()
            .any(|read| matches!(read, InitRead::Writes(..)))
    {
        let writes = InitRead::Writes(state.slug.to_string(), site.writes(&state.slug));
        state.init_reads.push(writes);
    }
    // A distant or busy server's round trips are the host's, not the call's.
    let answer = charged_of(
        state,
        |state| site.statement(&state.slug, &checked, bounds),
        |answer| answer.as_ref().ok().map(|answer| answer.took),
        |answer| autocommit && answer.is_ok(),
    )?;
    let query = checked.sql().to_owned();
    let failed_with = |error: String| (query.clone(), Vec::new(), Vec::new(), 0, 0, Some(error));
    Ok(match answer {
        Ok(answer) => Ok((
            query.clone(),
            answer.columns,
            answer.rows,
            answer.rows_affected,
            answer.insert_id,
            None,
        )),
        Err(Unanswered::Server(message)) => Ok(failed_with(message)),
        Err(Unanswered::TooLarge) => Ok(failed_with(format!(
            "the result was too large: more than {rows} rows or {bytes} bytes"
        ))),
        Err(Unanswered::TimedOut) => return Err(Trap::Interrupt.into()),
        Err(Unanswered::Failed(why)) => Err(failed(why)),
    })
}

fn register_route(state: &mut State, route: RouteIn) -> Result<(), SdkError> {
    within(
        MAX_NAME,
        "a route's namespace and path",
        &[&route.namespace, &route.path],
    )?;
    within(MAX_ARGS, "a route's arguments", &[&route.args])?;
    listed(route.methods.len(), "a route's methods")?;
    if !state.admit(|grants| grants.rest(&route.namespace))? {
        return state.dropped();
    }
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let namespace = &route.namespace;
    if namespace.is_empty() || namespace.starts_with('/') || namespace.ends_with('/') {
        return invalid("a namespace neither empty nor starting or ending with /");
    }
    if CORE_NAMESPACES.contains(&namespace.as_str()) {
        return invalid("a namespace of core's");
    }
    if !route.path.starts_with('/') {
        return invalid("a route starts with /");
    }
    let known = |method: &String| METHODS.contains(&method.as_str());
    if route.methods.is_empty() || !route.methods.iter().all(known) {
        return invalid("methods are GET, POST, PUT, PATCH or DELETE");
    }
    let args = json(&route.args)?;
    route_args(&args)?;
    let schema = schema(state, &route.schema)?;
    let replace = route.replace;
    let route = Route {
        namespace: route.namespace,
        path: route.path,
        methods: route.methods,
        callback: route.callback,
        permission: route.permission,
        args,
        allow_batch: route.allow_batch,
        schema,
    };
    // Matched as `@^route$@i` against request paths, with its limits.
    if hyscribe_phpser::Pattern::caseless(&format!("^{}$", route.full())).is_none() {
        return invalid("a route is a regex of the syntax REST routes use");
    }
    let registered = state.registering()?;
    let full = route.full();
    let routes = &mut registered.routes;
    // `$override`: in the place of the endpoints it registered on it before,
    // each of which comes after the first.
    let first = routes.iter().position(|r| r.full() == full);
    if let (true, Some(at)) = (replace, first) {
        routes.retain(|r| r.full() != full);
        routes.insert(at, route);
        return Ok(());
    }
    let ours = routes.iter().filter(|r| r.namespace == route.namespace);
    if ours.count() >= MAX_NAMESPACE_ROUTES {
        return invalid("a namespace holds at most 256 routes of an extension");
    }
    if routes.len() >= MAX_ROUTES {
        return invalid("an extension registers at most 768 routes");
    }
    routes.push(route);
    Ok(())
}

/// What one extension may register in `init`, past which a call is refused
/// (and the first refusal logged): far above what the largest plugins
/// register (WooCommerce adds about 2,700 hooks), far below what would slow
/// every request that walks the lists.
pub(crate) const MAX_HOOKS: usize = 16384;
const MAX_SHORTCODES: usize = 1024;
const MAX_META: usize = 1024;
const MAX_META_CAPS: usize = 1024;
const MAX_SETTINGS: usize = 1024;
const MAX_SECTIONS: usize = 256;
const MAX_FIELDS: usize = 4096;
const MAX_PAGES: usize = 256;
const MAX_BLOCKS: usize = 512;
const MAX_TEMPLATES: usize = 1024;
/// The registrations of a theme's setup and of assets, which the site holds,
/// an extension makes in one call of its own.
const MAX_SITED: usize = 4096;

/// The longest name an extension registers: a hook, a shortcode tag, a key,
/// an option, an id, a handle, a route or a path.
const MAX_NAME: usize = 256;
/// The longest JSON arguments of one registration.
const MAX_ARGS: usize = 256 << 10;
/// The most entries of a list one registration carries.
const MAX_LIST: usize = 256;

/// Whether each of `texts` is at most `max` bytes, the refusal naming `what`.
fn within(max: usize, what: &str, texts: &[&str]) -> Result<(), SdkError> {
    if texts.iter().all(|text| text.len() <= max) {
        Ok(())
    } else {
        Err(SdkError::Invalid(format!("{what} is at most {max} bytes")))
    }
}

/// A list of one registration of at most [`MAX_LIST`] entries.
fn listed(len: usize, what: &str) -> Result<(), SdkError> {
    if len <= MAX_LIST {
        Ok(())
    } else {
        Err(SdkError::Invalid(format!(
            "{what} holds at most {MAX_LIST} entries"
        )))
    }
}

/// One more registration the site holds (an asset, a sidebar, a theme's
/// support, menus, styles, patterns or customizer entries), refused past
/// [`MAX_SITED`] and the first refusal logged, as [`room`] does.
fn sited<T>(state: &State, register: impl FnOnce() -> Result<T, SdkError>) -> Result<T, SdkError> {
    let made = state.sited.fetch_add(1, Ordering::Relaxed);
    if made < MAX_SITED {
        // Reserve before calling the site, and release a refusal's slot.
        return register().inspect_err(|_| {
            state.sited.fetch_sub(1, Ordering::Relaxed);
        });
    }
    if first_past(made, MAX_SITED) {
        eprintln!(
            "extension {}: it registers more than {MAX_SITED} assets and theme settings, and the rest are refused",
            state.slug
        );
    }
    Err(SdkError::Invalid(format!(
        "an extension makes at most {MAX_SITED} such registrations"
    )))
}

/// The most a request keeps of an extension's calls about scripts and styles
/// (inline code, localized data, handles), and the least one call counts as.
const MAX_ASSET_CODE: usize = 2 << 20;
const ASSET_CALL: usize = 1 << 10;

/// Counts `texts`, which the page or screen keeps until it is printed.
fn asset_code(state: &State, texts: &[&str]) -> Result<(), SdkError> {
    let size = texts.iter().map(|text| text.len()).sum::<usize>();
    let size = size.max(ASSET_CALL);
    let held = state.asset_code.load(Ordering::Relaxed);
    if held.saturating_add(size) > MAX_ASSET_CODE {
        return Err(SdkError::Invalid(format!(
            "a request takes at most {MAX_ASSET_CODE} bytes of script and style calls, each counted as at least {ASSET_CALL}"
        )));
    }
    state.asset_code.store(held + size, Ordering::Relaxed);
    Ok(())
}

/// The request's site, for a call about scripts and styles of `texts`.
fn asset_site<'s>(state: &'s State, texts: &[&str]) -> Result<&'s Arc<dyn Site>, SdkError> {
    let site = state.site()?;
    asset_code(state, texts).map(|()| site)
}

/// Whether the refusal of a list is the first, which the log says once.
fn first_refusal(capped: &mut bool) -> bool {
    !std::mem::replace(capped, true)
}

/// Whether the call that is `made`th is the first past `max`.
fn first_past(made: usize, max: usize) -> bool {
    made == max
}

fn always(_: &Registrations) -> bool {
    true
}

/// The extension's registrations, once a registration of a list already at
/// its cap is refused (`new` tells whether the call adds to the list rather
/// than replacing an entry), answering as the other capped calls do and
/// logging the reason once for the extension.
fn room<'a>(
    state: &'a mut State,
    new: &dyn Fn(&Registrations) -> bool,
    count: impl Fn(&Registrations) -> usize,
    max: usize,
    what: &str,
) -> Result<&'a mut Registrations, SdkError> {
    let slug = state.slug.clone();
    let registered = state.registering()?;
    if !new(registered) || count(registered) < max {
        return Ok(registered);
    }
    Err(full(&slug, &mut registered.capped, max, what))
}

/// The refusal of a registration to a full list, its reason logged at the
/// extension's first.
fn full(slug: &str, capped: &mut bool, max: usize, what: &str) -> SdkError {
    if first_refusal(capped) {
        eprintln!(
            "extension {slug}: it registers more than {max} {what}, and the rest are refused"
        );
    }
    SdkError::Invalid(format!("an extension registers at most {max} {what}"))
}

/// A route's `schema` (SDK 0.9): none when empty, else a JSON object of
/// at most [`MAX_SCHEMA`] bytes, shared with the extension's routes that
/// give the same, which count once towards [`MAX_SCHEMAS`].
fn schema(state: &mut State, given: &str) -> Result<Option<Arc<str>>, SdkError> {
    if given.is_empty() {
        return Ok(None);
    }
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if given.len() > MAX_SCHEMA {
        return invalid("a route's schema is at most 256 KiB");
    }
    json(given)?;
    if !given.trim_start().starts_with('{') {
        return invalid("a route's schema is a JSON object");
    }
    let routes = &state.registering()?.routes;
    let mut distinct: Vec<&Arc<str>> = Vec::new();
    for known in routes.iter().filter_map(|r| r.schema.as_ref()) {
        if &**known == given {
            return Ok(Some(Arc::clone(known)));
        }
        if !distinct.iter().any(|d| Arc::ptr_eq(d, known)) {
            distinct.push(known);
        }
    }
    let held: usize = distinct.iter().map(|d| d.len()).sum();
    if held + given.len() > MAX_SCHEMAS {
        return invalid("an extension's route schemas are at most 4 MiB");
    }
    Ok(Some(Arc::from(given)))
}

/// The longest route schema, and the most bytes of distinct schemas an
/// extension keeps: each is held for every request its routes serve.
const MAX_SCHEMA: usize = 256 << 10;
const MAX_SCHEMAS: usize = 4 << 20;

/// The REST routes an extension may register in one namespace, each tried
/// against a path of that namespace within the regex engine's step limit,
/// and in all.
const MAX_NAMESPACE_ROUTES: usize = 256;
const MAX_ROUTES: usize = 768;

/// The namespaces core registers, which an extension's routes never join.
const CORE_NAMESPACES: [&str; 6] = [
    "oembed/1.0",
    "wp/v2",
    "wp-site-health/v1",
    "wp-block-editor/v1",
    "wp-abilities/v1",
    "batch/v1",
];

/// A route's `args`: an object of each argument's schema, an object, by
/// its name, which is not a number; a `validate_callback` or
/// `sanitize_callback` is the extension's callback by number, or false or
/// null for none.
fn route_args(args: &Value) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let Value::Array(entries) = args else {
        return invalid("args is an object of the arguments' schemas");
    };
    for (key, schema) in entries {
        if !matches!(key, Key::String(_)) || !matches!(schema, Value::Array(_)) {
            return invalid("each argument is named, and its schema an object");
        }
        for kind in ["validate_callback", "sanitize_callback"] {
            match schema.get_str(kind) {
                None | Some(Value::Null | Value::Bool(false)) => {}
                Some(Value::Int(n)) if u32::try_from(*n).is_ok() => {}
                Some(_) => {
                    return invalid("an argument's callback is one of the extension's, by number");
                }
            }
        }
    }
    Ok(())
}

/// The endpoints an extension may add, and its rewrite tags (SDK 0.9).
const MAX_ENDPOINTS: usize = 32;

/// `EP_ALL`: the bits of every place an endpoint may follow.
const EP_ALL: u32 = 8191;

/// The longest rule, query var name or header an extension gives.
const MAX_TEXT: usize = 1024;

/// The most headers and bytes of body a front end answer carries.
const MAX_HEADERS: usize = 64;
const MAX_BODY: usize = 8 << 20;

/// The hooks a front end request is answered on.
const ANSWERED_ON: [&str; 2] = ["parse_request", "template_redirect"];

/// The hooks before and after them on which a request may only be
/// redirected, as a form handler does (`wp_loaded` and `wp`): none answers
/// with a body, and `shutdown` answers nothing, as the response is sent.
const REDIRECTED_ON: [&str; 2] = ["wp_loaded", "wp"];

/// The action every admin request fires before its screen, where a plugin
/// keeps people out of the dashboard, on the own site only, as on the
/// `load-` action of a core screen.
const ADMIN_INIT: &str = "admin_init";

/// The beginning of the hooks `admin-ajax.php` fires, whose callbacks
/// answer with `wp_send_json()` and `wp_die()` (SDK 0.8).
pub(crate) const AJAX: &str = "wp_ajax_";

/// The beginning of the action an admin page's `load-{$page_hook}` fires,
/// on which `wp_die()` and `wp_safe_redirect()` end the request (SDK 0.8).
const LOAD: &str = "load-";

/// Whether `hook` is the `load-{$pagenow}` of a core screen, a file's name:
/// an extension's page has a hook without `.php`.
fn loads_core(hook: &str) -> bool {
    hook.starts_with(LOAD) && hook.ends_with(".php")
}

/// The beginning of the action the admin fires for a request's `action`
/// (SDK 0.10): `wp_die()` ends the request there, and `wp_safe_redirect()`
/// once a nonce and a capability passed in it.
pub(crate) const ADMIN_ACTION: &str = "admin_action_";

/// The action a comment's form is checked on, where `wp_die()` refuses the
/// comment with a status of 400 or more (SDK 0.10).
pub(crate) const COMMENT_CHECK: &str = "pre_comment_on_post";

/// The action an admin screen enqueues its scripts on.
const ENQUEUE: &str = "admin_enqueue_scripts";

fn add_rule(
    state: &mut State,
    (regex, query, top): (String, String, bool),
) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let readable = regex.len() <= MAX_TEXT && hyscribe_phpser::Pattern::new(&regex).is_some();
    if !readable {
        return invalid("a rule is a regex of the syntax rewrite rules use, of at most 1024 bytes");
    }
    if query.len() > MAX_TEXT || !query.starts_with("index.php?") {
        return invalid("a rule's query is index.php? and query vars, of at most 1024 bytes");
    }
    let registered = state.registering()?;
    if registered.rules.len() >= MAX_ATTRIBUTES {
        return invalid(&format!("an extension adds at most {MAX_ATTRIBUTES} rules"));
    }
    registered.rules.push(Rule { regex, query, top });
    registered.order.push(Registered::Rule);
    Ok(())
}

fn add_query_var(state: &mut State, name: String) -> Result<(), SdkError> {
    if !(1..=64).contains(&name.len()) || !name.bytes().all(name_byte) {
        let why = "a query var is 1 to 64 letters, digits, _ and -";
        return Err(SdkError::Invalid(why.into()));
    }
    query_var_added(state.registering()?, &name)
}

/// A byte of a query var's or a rewrite tag's name.
fn name_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

/// `$wp->add_query_var( $name )`: a name once, at most 128 of them.
fn query_var_added(registered: &mut Registrations, name: &str) -> Result<(), SdkError> {
    if registered.query_var_names.contains(name) {
        return Ok(());
    }
    if registered.query_vars.len() >= MAX_ATTRIBUTES {
        return Err(SdkError::Invalid(format!(
            "an extension adds at most {MAX_ATTRIBUTES} query vars"
        )));
    }
    registered.query_var_names.insert(name.into());
    registered.query_vars.push(name.into());
    Ok(())
}

/// An endpoint's name or query var: at most 64 bytes of names of letters,
/// digits, `_` and `-` between single slashes. The rules take the name as
/// regex text, so it holds no regex syntax.
fn endpoint_name_ok(name: &str) -> bool {
    let part_ok = |part: &str| !part.is_empty() && part.bytes().all(name_byte);
    name.len() <= 64 && name.split('/').all(part_ok)
}

/// `add_rewrite_endpoint( $name, $places, $query_var )` (SDK 0.9).
fn add_endpoint(
    state: &mut State,
    (name, places, query_var): (String, u32, Option<String>),
) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if !endpoint_name_ok(&name) || !query_var.as_deref().is_none_or(endpoint_name_ok) {
        return invalid(
            "an endpoint and its query var are at most 64 bytes of letters, digits, _ and - between single slashes",
        );
    }
    if places & !EP_ALL != 0 {
        return invalid("an endpoint's places are bits of EP_ALL");
    }
    let registered = state.registering()?;
    if registered.endpoints.len() >= MAX_ENDPOINTS {
        return invalid("an extension adds at most 32 endpoints");
    }
    if let Some(var) = &query_var {
        query_var_added(registered, var)?;
    }
    registered.endpoints.push(Endpoint {
        name,
        places,
        query_var,
    });
    registered.order.push(Registered::Endpoint);
    Ok(())
}

/// `add_rewrite_tag( $tag, $regex, $query )` (SDK 0.9). A tag PHP's check
/// turns away changes nothing; an empty query, as PHP's `empty()` reads it,
/// adds the name as a query var.
fn add_tag(
    state: &mut State,
    (tag, regex, query): (String, String, String),
) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let name = tag
        .strip_prefix('%')
        .and_then(|rest| rest.strip_suffix('%'));
    let Some(name) = name.filter(|_| tag.len() >= 3) else {
        return Ok(());
    };
    if name.len() > 64 || !name.bytes().all(name_byte) {
        return invalid("a rewrite tag is 1 to 64 letters, digits, _ and - between two %");
    }
    let readable = regex.len() <= MAX_TEXT && hyscribe_phpser::Pattern::new(&regex).is_some();
    if !readable {
        return invalid("a tag's regex is of the syntax rewrite rules use, of at most 1024 bytes");
    }
    if query.len() > MAX_TEXT {
        return invalid("a tag's query is at most 1024 bytes");
    }
    let registered = state.registering()?;
    if registered.tags.len() >= MAX_ENDPOINTS {
        return invalid("an extension adds at most 32 rewrite tags");
    }
    let query = if matches!(query.as_str(), "" | "0") {
        query_var_added(registered, name)?;
        format!("{name}=")
    } else {
        query
    };
    registered.tags.push(Tag { tag, regex, query });
    registered.order.push(Registered::Tag);
    Ok(())
}

/// `add_image_size()` of a plugin: a size its manifest names and the site
/// approved (one withheld is dropped, as any registration), at most 32
/// among those the extension adds.
fn add_image_size(
    state: &mut State,
    (name, width, height, crop): (String, u32, u32, Lifted),
) -> Result<(), SdkError> {
    within(MAX_NAME, "an image size's name", &[&name])?;
    if !state.admit(|grants| grants.image_size(&name))? {
        return state.dropped();
    }
    let crop = lifted(crop)?;
    let registered = state.registering()?;
    let size = AddedSize {
        name,
        width,
        height,
        crop,
    };
    image_sizes::add(&mut registered.image_sizes, size)
        .map_err(|why| SdkError::Invalid(why.why().into()))
}

/// `block-templates.template-args`.
struct TemplateArgs {
    title: Option<String>,
    description: Option<String>,
    content: Vec<u8>,
    post_types: Vec<String>,
}

/// The text of an `option<string>` field, when it has one.
fn optional_text(value: Option<&Val>) -> Option<String> {
    match value {
        Some(Val::Option(Some(inner))) => Some(text(Some(&**inner))),
        _ => None,
    }
}

/// The bytes of a `list<u8>` field.
fn bytes(value: Option<&Val>) -> Vec<u8> {
    let byte = |item: &Val| match item {
        Val::U8(byte) => *byte,
        _ => 0,
    };
    items(value).iter().map(byte).collect()
}

/// The record's fields, each as it is when the host's call is given it.
fn template_args(value: Option<&Val>) -> TemplateArgs {
    let fields = fields(value);
    TemplateArgs {
        title: optional_text(field(fields, 0)),
        description: optional_text(field(fields, 1)),
        content: bytes(field(fields, 2)),
        post_types: texts(field(fields, 3)),
    }
}

/// The namespace and slug of `name`, as PHP's registry checks it, in a
/// namespace of the extension's own: its id, or the folder of the plugin
/// it stands in for.
fn own_template<'a>(state: &State, name: &'a str) -> Result<(&'a str, &'a str), SdkError> {
    let refused = |why: block_templates::Refused| SdkError::Invalid(why.why().into());
    let (namespace, slug) = block_templates::split(name).map_err(refused)?;
    let replaced = state
        .grants
        .plugin_file
        .as_deref()
        .and_then(replaced_folder);
    if namespace != &*state.slug && Some(namespace) != replaced {
        return Err(denied(format!(
            "{namespace} is not the extension's own namespace"
        )));
    }
    Ok((namespace, slug))
}

/// `register_block_template( $template_name, $args )` in `init`: a name of
/// its own namespace whose slug the manifest names, at most 64 of them.
fn register_block_template(
    state: &mut State,
    (name, args): (String, TemplateArgs),
) -> Result<(), SdkError> {
    let (plugin, slug) = own_template(state, &name)?;
    listed(args.post_types.len(), "a template's post types")?;
    if !state.admit(|grants| grants.block_template(slug))? {
        return state.dropped();
    }
    let template = RegisteredTemplate {
        plugin: plugin.into(),
        slug: slug.into(),
        title: args.title.unwrap_or_else(|| name.clone()).into_bytes(),
        description: args.description.unwrap_or_default().into_bytes(),
        content: args.content,
        post_types: args.post_types,
        author: Vec::new(),
    };
    let registered = state.registering()?;
    block_templates::register(&mut registered.block_templates, template)
        .map_err(|why| SdkError::Invalid(why.why().into()))
}

/// `block-templates.part-args`.
struct PartArgs {
    title: Option<String>,
    description: Option<String>,
    area: Option<String>,
    content: Vec<u8>,
}

/// The record's fields, each as it is when the host's call is given it.
fn part_args(value: Option<&Val>) -> PartArgs {
    let fields = fields(value);
    PartArgs {
        title: optional_text(field(fields, 0)),
        description: optional_text(field(fields, 1)),
        area: optional_text(field(fields, 2)),
        content: bytes(field(fields, 3)),
    }
}

/// A template part of `namespace//slug` in `init`: a name of its own
/// namespace whose slug the manifest names, at most 64 of them.
fn register_block_template_part(
    state: &mut State,
    (name, args): (String, PartArgs),
) -> Result<(), SdkError> {
    let (plugin, slug) = own_template(state, &name)?;
    if !state.admit(|grants| grants.block_template_part(slug))? {
        return state.dropped();
    }
    let part = RegisteredPart {
        plugin: plugin.into(),
        slug: slug.into(),
        title: args.title.unwrap_or_else(|| slug.into()).into_bytes(),
        description: args.description.unwrap_or_default().into_bytes(),
        area: args.area.unwrap_or_else(|| "uncategorized".into()),
        content: args.content,
        author: Vec::new(),
    };
    let registered = state.registering()?;
    block_templates::register_part(&mut registered.block_template_parts, part)
        .map_err(|why| SdkError::Invalid(why.why().into()))
}

/// `unregister_block_template( $template_name )` of one it registered.
fn unregister_block_template(state: &mut State, name: &str) -> Result<(), SdkError> {
    own_template(state, name)?;
    let registered = state.registering()?;
    block_templates::unregister(&mut registered.block_templates, name)
        .map_err(|why| SdkError::Invalid(why.why().into()))
}

/// The request an answer goes to, when one of `hooks` is running and the
/// host fired one of them.
fn answering<'a>(state: &'a State, hooks: &[&str]) -> Result<Live<'a>, SdkError> {
    let (site, shared, me) = state.live()?;
    let prefix = |hook: &&str| [AJAX, LOAD, ADMIN_ACTION].contains(hook);
    let named = |current: &str| {
        hooks
            .iter()
            .any(|hook| *hook == current || prefix(hook) && current.starts_with(hook))
    };
    if shared.current().is_some_and(|current| named(&current)) && shared.fired_by_host(named) {
        Ok((site, shared, me))
    } else {
        let named: Vec<String> = hooks
            .iter()
            .map(|hook| match prefix(hook) {
                true => format!("{hook}*"),
                false => (*hook).to_string(),
            })
            .collect();
        let why = format!("answered on {} only", named.join(" or "));
        Err(SdkError::Denied(why))
    }
}

/// A condition on the query of comments whose filter runs.
fn limit_comments(
    state: &mut State,
    (column, compare, value): (String, String, Lifted),
) -> Result<(), SdkError> {
    use hyscribe_sqlcheck::clauses::{CommentColumn, CommentLimits, Compare, Operand};
    let prefix = table_prefix(state);
    let value = lifted(value);
    let (_, shared, _) = answering(state, &COMMENT_CLAUSES)?;
    let mut limits = lock(&shared.comment_limits);
    let given = prefix.and_then(|prefix| value.map(|value| (prefix, value)));
    let added = given.and_then(|(prefix, value)| {
        let column = CommentColumn::parse(&column, &prefix).map_err(refused)?;
        let compare = Compare::parse(&compare).map_err(refused)?;
        let operand = Operand::parse(compare, &value).map_err(refused)?;
        limits.condition(column, compare, operand).map_err(refused)
    });
    // SQL that does not run finds no comment in PHP either.
    if added.is_err() {
        *limits = CommentLimits::nothing();
    }
    added
}

/// `answer` as the request's, unless one already ends it.
fn answer_request(shared: &Shared, answer: Reply) -> Result<(), SdkError> {
    if shared.answer_with(answer) {
        Ok(())
    } else {
        Err(SdkError::Invalid("the request is answered".into()))
    }
}

/// A `respond` status of no status set: the page's own (SDK 0.9), as PHP's
/// `exit` with no `status_header()` call leaves what `handle_404()` set.
const PAGE_STATUS: u16 = 0;

type Respond = (u16, Vec<(String, String)>, Vec<u8>);

fn respond(state: &State, (status, headers, body): Respond) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let own = state.page_status && status == PAGE_STATUS;
    if !own && (!(200..600).contains(&status) || (300..400).contains(&status)) {
        return invalid("a status from 200 to 599, but a redirection");
    }
    let long = |(name, value): &(String, String)| name.len() + value.len() > MAX_TEXT;
    if headers.len() > MAX_HEADERS || headers.iter().any(long) || body.len() > MAX_BODY {
        return invalid("at most 64 headers of 1024 bytes and 8 MiB of body");
    }
    let (_, shared, _) = answering(state, &[ANSWERED_ON[0], ANSWERED_ON[1], AJAX, LOAD])?;
    answer_request(&shared, Reply::Sent(status, headers, body))
}

fn nonce_request<'a>(state: &'a State, action: &str) -> Option<Live<'a>> {
    if crate::grants::switch_nonce(action) {
        return None;
    }
    state.live().ok()
}

fn created(state: &State, action: &str) -> String {
    let Some((site, _, _)) = nonce_request(state, action) else {
        return String::new();
    };
    site.create_nonce(action, guest(state, action))
}

/// `wp_verify_nonce( $nonce, $action )`: 1, 2 or 0, a pass of a nonce the
/// request sent noted for the extension, which a download from an admin
/// page follows.
fn verified(state: &State, nonce: &str, action: &str) -> u8 {
    let Some((site, shared, me)) = nonce_request(state, action) else {
        return 0;
    };
    let tick = site.verify_nonce(nonce, action, guest(state, action));
    if matches!(tick, 1 | 2) {
        let sent = site.superglobals().request.clone();
        let mut sent = sent.as_array().unwrap_or_default().iter();
        // One the extension made itself says nothing of who sent the request.
        if sent.any(|(_, value)| matches!(value, Value::String(sent) if sent == nonce.as_bytes())) {
            shared.vouch(me, site.current_user());
        }
        writes_checked(site.as_ref(), &shared, me);
    }
    tick
}

/// Lets extension `me` write in the `admin_action_` it answers, once it
/// checked a nonce the request sent and a capability.
fn writes_checked(site: &dyn Site, shared: &Shared, me: usize) {
    if shared.acts(me) && shared.checked(me, site.current_user()) {
        site.hold_writes(false);
    }
}

/// The longest name or type a served file is given.
const MAX_SERVED_NAME: usize = 255;

/// The longest path and the most steps one may hold, bounded before the host
/// walks or collects any of them.
const MAX_PATH: usize = 4096;
const MAX_PATH_STEPS: usize = 64;

/// Whether `text` is of at most [`MAX_SERVED_NAME`] bytes with no control byte.
fn plain(text: &str) -> bool {
    text.len() <= MAX_SERVED_NAME && !text.chars().any(char::is_control)
}

/// Whether `kind` is a media type, `type/subtype` of the characters a
/// header token holds.
fn media_type(kind: &str) -> bool {
    let token = |part: &str| {
        let known = |b: u8| b.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&b);
        !part.is_empty() && part.bytes().all(known)
    };
    kind.split_once('/')
        .is_some_and(|(main, sub)| token(main) && token(sub))
}

/// `files.serve` (SDK 0.9): a file of a folder `[capabilities]
/// serve_folders` names is the request's answer, the host streaming it.
fn serve(
    state: &State,
    (path, filename, kind, inline): (String, String, Option<String>, bool),
) -> Result<(), SdkError> {
    state.grants.serve(&path).map_err(denied)?;
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if path.len() > MAX_PATH || path.split('/').count() > MAX_PATH_STEPS {
        return invalid("a path of at most 4096 bytes and 64 steps");
    }
    if filename.is_empty() || !plain(&filename) {
        return invalid("a file name of 1 to 255 bytes with no control character");
    }
    if kind
        .as_deref()
        .is_some_and(|kind| !plain(kind) || !media_type(kind))
    {
        return invalid("a type of the form type/subtype of at most 255 bytes");
    }
    let (site, shared, me) = answering(state, &[ANSWERED_ON[0], ANSWERED_ON[1], LOAD])?;
    // An admin page's download is saved, never shown, and follows a nonce
    // the request sent that the extension checked for the current user (the
    // page's capability the host checked); one it made itself proves nothing.
    if shared.current().is_some_and(|hook| hook.starts_with(LOAD)) {
        if shared.fired_by_host(loads_core) {
            let why =
                "a core screen checks its capability after it loads: a download is an own page's";
            return Err(SdkError::Denied(why.into()));
        }
        if inline {
            return invalid("a download from an admin page is saved, never shown");
        }
        if !shared.vouched(me, site.current_user()) {
            let why = "a download from an admin page follows a nonce the request sent";
            return Err(SdkError::Denied(why.into()));
        }
    }
    let opened = site.open_upload(&path).ok_or_else(|| {
        SdkError::Invalid(format!("{path} is not a plain file in its granted folder"))
    })?;
    answer_request(&shared, Reply::File(path, filename, kind, inline, opened))
}

/// The most bytes one `files.read` gives and one `files.append` takes.
const MAX_PIECE: u32 = 1 << 20;
const MAX_APPEND: usize = 4 << 20;

/// A call on the files the extension keeps, run by the host.
fn keep(state: &State, call: &KeptCall) -> Result<Kept, SdkError> {
    state.site()?.keep(call).map_err(failed)
}

/// `files.list` (SDK 0.9): the files of a folder of `[uploads] folders`, or
/// of a sub folder right below it.
fn kept_list(state: &State, path: &str) -> Result<Vec<(String, u64, u64)>, SdkError> {
    let (folder, sub) = state.grants.kept_folder(path).map_err(denied)?;
    keep(state, &KeptCall::List(folder, sub)).map(|kept| kept.entries)
}

/// `files.read`: up to `limit` bytes of a kept file from `offset`.
fn kept_read(
    state: &State,
    (path, offset, limit): (String, u64, u32),
) -> Result<Vec<u8>, SdkError> {
    let (folder, name) = state.grants.kept(&path).map_err(denied)?;
    if limit > MAX_PIECE {
        return Err(SdkError::Invalid(
            "at most 1 MiB is read in one call".into(),
        ));
    }
    keep(state, &KeptCall::Read(folder, name, offset, limit)).map(|kept| kept.bytes)
}

/// `files.append`: `bytes` added to a kept file, made if missing, or the
/// file started over: its size after.
fn kept_append(
    state: &State,
    (path, bytes, restart): (String, Vec<u8>, bool),
) -> Result<u64, SdkError> {
    let (folder, name) = state.grants.kept(&path).map_err(denied)?;
    if bytes.len() > MAX_APPEND {
        return Err(SdkError::Invalid(
            "at most 4 MiB is appended in one call".into(),
        ));
    }
    let (_, shared, _) = state.live()?;
    if !shared.charge(bytes.len() as u64) {
        return Err(SdkError::Invalid(
            "a request writes at most 16 MiB to kept files".into(),
        ));
    }
    keep(state, &KeptCall::Append(folder, name, bytes, restart)).map(|kept| kept.size)
}

/// `files.keep-upload`: a file of the request's `$_FILES` that arrived,
/// kept as `path` where no file is: its size.
fn kept_take(state: &State, (tmp_name, path): (String, String)) -> Result<u64, SdkError> {
    let (folder, name) = state.grants.kept(&path).map_err(denied)?;
    keep(state, &KeptCall::Take(folder, name, tmp_name)).map(|kept| kept.size)
}

/// `files.remove`: whether a kept file was deleted.
fn kept_remove(state: &State, path: &str) -> Result<bool, SdkError> {
    let (folder, name) = state.grants.kept(path).map_err(denied)?;
    keep(state, &KeptCall::Remove(folder, name)).map(|kept| kept.removed)
}

fn redirect(state: &State, (location, status, by): (String, u16, String)) -> Result<(), SdkError> {
    if !(300..400).contains(&status) || location.len() + by.len() > MAX_TEXT {
        let why = "a redirection status, and a location and name of at most 1024 bytes";
        return Err(SdkError::Invalid(why.into()));
    }
    let hooks = [
        REDIRECTED_ON[0],
        ANSWERED_ON[0],
        REDIRECTED_ON[1],
        ANSWERED_ON[1],
        AJAX,
        LOAD,
        ADMIN_ACTION,
        ADMIN_INIT,
    ];
    let (site, shared, me) = answering(state, &hooks)?;
    let action = shared.fired_by_host(|hook| hook.starts_with(ADMIN_ACTION));
    if action && !shared.checked(me, site.current_user()) {
        let why = "an admin action redirects once a nonce and a capability passed in the request";
        return Err(SdkError::Denied(why.into()));
    }
    let own = shared.fired_by_host(|hook| hook == ADMIN_INIT || loads_core(hook));
    let approved = !own && state.grants.redirects_to(&location);
    answer_request(&shared, Reply::Redirect(location, status, by, approved))
}

/// `wp_die( $message, $title, array( 'response' => $status ) )` in an
/// admin page's `load-{$page_hook}` (SDK 0.8) or an `admin_action_{$action}`
/// (SDK 0.10): its page, the message markup; in `admin_init`; and in
/// `pre_comment_on_post` (SDK 0.10): the comment's refusal.
fn wp_die(state: &State, (message, title, status): (String, String, u16)) -> Result<(), SdkError> {
    if !(100..600).contains(&status) {
        return Err(SdkError::Invalid("a status from 100 to 599".into()));
    }
    let hooks = [LOAD, ADMIN_ACTION, COMMENT_CHECK, ADMIN_INIT];
    let (_, shared, _) = answering(state, &hooks)?;
    if status < 400 && shared.fired_by_host(|hook| hook == COMMENT_CHECK) {
        return Err(SdkError::Invalid(
            "a comment is refused with a status from 400 to 599".into(),
        ));
    }
    answer_request(&shared, Reply::Died(message, title, status))
}

/// `rewrite.set-not-found` (SDK 0.9), also linked under 0.8's and earlier
/// name, `set-404`, which current WIT tools refuse.
fn not_found(cx: Cx<'_>, (): ()) -> Answer<()> {
    answer(set_404(cx.data()))
}

/// `add_settings_error()` (SDK 0.9): a setting of its own, an option the
/// manifest grants or a settings group it registered.
fn add_settings_error(
    state: &State,
    (setting, code, message, kind): (String, String, String, String),
) -> Result<(), SdkError> {
    let (_, shared, me) = state.live()?;
    let list = &shared.extensions.list;
    let group = list
        .get(me)
        .is_some_and(|extension| extension.settings().iter().any(|s| s.group == setting));
    if !group {
        state.grants.option(&setting).map_err(denied)?;
    }
    shared
        .add_settings_error(me, (setting, code, message, kind))
        .map_err(SdkError::Invalid)
}

/// `get_settings_errors( $setting )` (SDK 0.9) of the extension's own.
fn get_settings_errors(state: &State, setting: &str) -> Vec<(String, String, String, String)> {
    let live = state.live();
    live.map_or_else(
        |_| Vec::new(),
        |(_, shared, me)| shared.settings_errors(me, setting),
    )
}

/// `settings_errors( $setting )` (SDK 0.9): the notices the host prints.
fn settings_errors(state: &State, setting: &str) -> Vec<u8> {
    let Ok((site, shared, me)) = state.live() else {
        return Vec::new();
    };
    let errors = shared.settings_errors(me, setting);
    match errors.is_empty() {
        true => Vec::new(),
        false => site.settings_notices(&errors),
    }
}

/// `wp_enqueue_media()` on an hs-admin screen (SDK 0.9), in
/// `admin_enqueue_scripts`, a page's `load-{$page_hook}` or its callback.
fn enqueue_media(state: &State, post: Option<u64>) -> Result<(), SdkError> {
    // What prints a part of the page runs on no hook.
    if state.live()?.1.current().is_some() {
        answering(state, &[ENQUEUE, LOAD])?;
    }
    let site = state.site();
    site.and_then(|site| site.enqueue_media(post).map_err(failed))
}

fn set_404(state: &State) -> Result<(), SdkError> {
    let (_, shared, _) = answering(state, &["template_redirect"])?;
    answer_request(&shared, Reply::NotFound)
}

fn add_shortcode(state: &mut State, (tag, callback): (String, u32)) -> Result<(), SdkError> {
    within(MAX_NAME, "a shortcode tag", &[&tag])?;
    if !state.admit(|grants| grants.shortcode(&tag))? {
        return state.dropped();
    }
    room(
        state,
        &always,
        |r| r.shortcodes.len(),
        MAX_SHORTCODES,
        "shortcodes",
    )?
    .shortcodes
    .push((tag, callback));
    Ok(())
}

fn remove_shortcode(state: &mut State, tag: String) -> bool {
    if let Ok(registered) = state.registering() {
        let before = registered.shortcodes.len();
        registered.shortcodes.retain(|(added, _)| *added != tag);
        return registered.shortcodes.len() != before;
    }
    let own = state.live().is_ok_and(|(_, shared, me)| {
        let extension = shared.extensions.list.get(me);
        extension.is_some_and(|extension| {
            extension
                .registered
                .shortcodes
                .iter()
                .any(|(added, _)| *added == tag)
        })
    });
    own && state.removed_shortcodes.insert(tag)
}

fn register_block(
    state: &mut State,
    (path, render): (String, Option<u32>),
    skips_inner: bool,
) -> Result<(), SdkError> {
    if !relative(&path) {
        return Err(SdkError::Invalid(format!(
            "{path} is not a folder inside the package"
        )));
    }
    within(MAX_NAME, "a block's folder", &[&path])?;
    room(state, &always, |r| r.blocks.len(), MAX_BLOCKS, "blocks")?
        .blocks
        .push(Block {
            path,
            render,
            skips_inner,
        });
    Ok(())
}

/// The most pieces one render callback asks for.
const MAX_PIECES: usize = 1024;

/// Adds `piece`, which crossed with `weight` bytes, to what the renderer
/// prints for the block whose render callback is running, once it is done.
fn compose(state: &State, piece: BlockPiece, weight: usize) -> Result<(), SdkError> {
    state.grants.render_blocks().map_err(denied)?;
    let (_, shared, me) = state.live()?;
    let mut composing = lock(&shared.composing);
    let Some(composed) = composing.last_mut().filter(|c| c.ext == me) else {
        let why = "only the render callback of a block of its own composes it";
        return Err(SdkError::Invalid(why.into()));
    };
    if composed.pieces.len() == MAX_PIECES {
        let why = format!("a block is composed of at most {MAX_PIECES} pieces");
        return Err(SdkError::Invalid(why));
    }
    let weight = composed.weight + weight;
    if weight > MAX_EXPANDED {
        let why = "the pieces of a block hold at most 8 MiB";
        return Err(SdkError::Invalid(why.into()));
    }
    composed.pieces.push(piece);
    composed.weight = weight;
    Ok(())
}

/// `blocks.compose-html`.
fn compose_html(state: &State, (html,): (Vec<u8>,)) -> Result<(), SdkError> {
    let weight = html.len();
    compose(state, BlockPiece::Html(html), weight)
}

/// `blocks.compose-inner`.
fn compose_inner(state: &State, (context,): (Vec<(String, Lifted)>,)) -> Result<(), SdkError> {
    let entries = context.iter();
    let weight = entries
        .map(|(name, value)| name.len() + value.3.len())
        .sum();
    let entry = |(name, value): (String, Lifted)| {
        Ok::<_, SdkError>((Key::String(name.into_bytes()), lifted(value)?))
    };
    let context = context.into_iter().map(entry).collect::<Result<_, _>>()?;
    compose(state, BlockPiece::Inner(context), weight)
}

/// `blocks.compose-blocks`.
fn compose_blocks(state: &State, (text,): (String,)) -> Result<(), SdkError> {
    let weight = text.len();
    compose(state, BlockPiece::Blocks(text.into_bytes()), weight)
}

/// Refuses a script of the extension's own on an hs-admin screen, where it
/// would run with the session of the person looking, without `[admin]
/// scripts` (SDK 0.10); a style, and a script anywhere else, goes on.
fn own_script(state: &State, kind: AssetKind) -> Result<(), SdkError> {
    let screen = kind == AssetKind::Script && state.site().is_ok_and(|site| site.admin_screen());
    state.grants.admin_script(screen).map_err(denied)
}

/// Refuses a script whose placement, its `in_footer`, is not one of those
/// taken, before any site hears of it, so that every site answers the same;
/// a style's placement is its medium, any text.
fn script_placement(asset: &Asset) -> Result<(), SdkError> {
    let taken = matches!(asset.placement.as_str(), "true" | "false" | "");
    if asset.kind == AssetKind::Style || taken {
        return Ok(());
    }
    Err(SdkError::Invalid(format!(
        "a script's placement {:?} is not taken: \"true\" (in the footer), \"false\" or \
         empty (in the head) are",
        asset.placement
    )))
}

fn register_asset(state: &State, asset: Asset) -> Result<(), SdkError> {
    if asset.handle.is_empty() {
        return Err(SdkError::Invalid("an asset has a handle".into()));
    }
    let given = [&asset.handle, &asset.src, &asset.placement];
    let given = given.into_iter().chain(&asset.deps).chain(&asset.version);
    within(
        MAX_NAME,
        "an asset's handle, source and dependencies",
        &given.map(String::as_str).collect::<Vec<_>>(),
    )?;
    listed(asset.deps.len(), "an asset's dependencies")?;
    script_placement(&asset)?;
    own_script(state, asset.kind)?;
    if asset.src.starts_with("https://") {
        let (front, admin) = (
            state.grants.loads_from(&asset.src, false),
            state.grants.loads_from(&asset.src, true),
        );
        if !(front || admin) {
            return Err(SdkError::Invalid(format!(
                "{} is not on a host of the manifest's [assets] remote_hosts or remote_admin_hosts",
                asset.src
            )));
        }
        return sited(state, || {
            state.site().and_then(|site| {
                site.register_remote_asset(&state.slug, &asset, front, admin)
                    .map_err(failed)
            })
        });
    }
    if !asset.src.is_empty() && !relative(&asset.src) {
        return Err(SdkError::Invalid(format!(
            "{} is not a file inside public/",
            asset.src
        )));
    }
    sited(state, || {
        state
            .site()?
            .register_asset(&state.slug, &asset)
            .map_err(failed)
    })
}

/// The most modules one script module imports.
const MODULE_DEPENDENCIES: usize = 128;

/// `register-module`'s arguments: id, source, dependencies, version,
/// `in_footer` and `fetchpriority`.
type ModuleArgs = (
    String,
    String,
    Vec<(String, bool)>,
    Option<String>,
    bool,
    String,
);

/// `wp_register_script_module()` (SDK 0.9): the id outside core's
/// `@wordpress/` names, the source a file of `public/`, the dependencies
/// named, the fetch priority one of PHP's (`auto` for any other, as PHP
/// falls back to it).
fn register_module(state: &State, args: ModuleArgs) -> Result<(), SdkError> {
    let (id, src, deps, version, in_footer, fetchpriority) = args;
    let named = deps.iter().map(|(dep, _)| dep.as_str());
    let texts: Vec<&str> = named
        .chain([id.as_str(), &src, version.as_deref().unwrap_or_default()])
        .collect();
    asset_code(state, &texts)?;
    if id.is_empty() || id.starts_with("@wordpress/") {
        return Err(SdkError::Invalid(format!(
            "{id} is not an id an extension registers a script module under"
        )));
    }
    if !src.is_empty() && !relative(&src) {
        return Err(SdkError::Invalid(format!(
            "{src} is not a file inside public/"
        )));
    }
    if deps.len() > MODULE_DEPENDENCIES || deps.iter().any(|(dep, _)| dep.is_empty()) {
        return Err(SdkError::Invalid(
            "a dependency names a script module".into(),
        ));
    }
    own_script(state, AssetKind::Script)?;
    let fetchpriority = match fetchpriority.as_str() {
        "low" | "high" => fetchpriority,
        _ => "auto".into(),
    };
    let module = ScriptModule {
        id,
        src,
        deps,
        version,
        in_footer,
        fetchpriority,
    };
    state
        .site()?
        .script_module(&state.slug, &module)
        .map_err(failed)
}

/// The most bytes of the JSON one Interactivity API call carries.
const STORE_BYTES: usize = 256 << 10;

/// How many levels of arrays and objects that JSON nests.
const STORE_DEPTH: usize = 32;

/// How many levels of arrays `value` nests.
fn nesting(value: &Value) -> usize {
    match value {
        Value::Array(entries) => 1 + entries.iter().map(|(_, v)| nesting(v)).max().unwrap_or(0),
        _ => 0,
    }
}

/// Whether `namespace` is a store of the extension: named for its id or
/// for the folder of the plugin it replaces, alone or before a `/`.
fn own_store(state: &State, namespace: &str) -> bool {
    let replaced = state
        .grants
        .plugin_file
        .as_deref()
        .and_then(crate::manifest::replaced_folder);
    [Some(&*state.slug), replaced]
        .into_iter()
        .flatten()
        .any(|name| {
            let more = namespace.strip_prefix(name);
            more.is_some_and(|more| more.is_empty() || more.len() > 1 && more.starts_with('/'))
        })
}

/// Refuses a namespace that is not one of the extension's own stores.
fn checked_store(state: &State, namespace: &str) -> Result<(), SdkError> {
    if namespace.is_empty() {
        return Err(SdkError::Invalid("a store has a namespace".into()));
    }
    if !own_store(state, namespace) {
        return Err(denied(format!(
            "{namespace} is not a store of this extension"
        )));
    }
    Ok(())
}

/// The array a store merges: objects as arrays, but an empty one, which
/// stays an object as a PHP plugin's `new stdClass` does.
fn store_data(data: Value) -> Option<Value> {
    fn kept(value: Value) -> Value {
        match value {
            Value::Object { properties, .. } if !properties.is_empty() => array(properties),
            Value::Array(entries) => {
                let entries = entries.into_iter();
                Value::Array(entries.map(|(key, value)| (key, kept(value))).collect())
            }
            other => other,
        }
    }
    fn array(properties: Vec<(Key, Value)>) -> Value {
        let properties = properties.into_iter();
        let entries =
            properties.map(|(key, value)| (Key::from_php_string(key.to_php_string()), kept(value)));
        Value::Array(entries.collect())
    }
    match data {
        Value::Object { properties, .. } => Some(array(properties)),
        Value::Array(_) => Some(kept(data)),
        _ => None,
    }
}

/// `interactivity.derive`: the path's keys nest no deeper than a store does.
fn derive(
    state: &State,
    (namespace, path, callback): (String, String, u32),
) -> Result<(), SdkError> {
    checked_store(state, &namespace)?;
    let keys: Vec<&str> = path.split('.').collect();
    if path.len() > MAX_NAME || keys.len() > STORE_DEPTH || keys.contains(&"") {
        return Err(SdkError::Invalid(format!(
            "a path is at most {STORE_DEPTH} keys joined by dots, {MAX_NAME} bytes in all"
        )));
    }
    state
        .site()?
        .derive(&state.slug, &namespace, &path, callback)
        .map_err(failed)
}

/// `wp_interactivity_state()` or `wp_interactivity_config()` (SDK 0.9): a
/// store of the extension's own, never core's, merged with data of bounded
/// size and depth, and answered as JSON.
fn interactivity(
    state: &State,
    store: Store,
    (namespace, data): (String, Option<String>),
) -> Result<String, SdkError> {
    checked_store(state, &namespace)?;
    let data = data
        .map(|json| {
            let fits = json.len() <= STORE_BYTES;
            let array = json_decode_objects(json.as_bytes()).and_then(store_data);
            match array {
                Some(array) if fits && nesting(&array) <= STORE_DEPTH => Ok(array),
                _ => Err(SdkError::Invalid(format!(
                    "data is a JSON object or list of at most {STORE_BYTES} bytes nesting at most {STORE_DEPTH} levels"
                ))),
            }
        })
        .transpose()?;
    let merged = state
        .site()?
        .interactivity(store, &namespace, data)
        .map_err(failed)?;
    json_encode(&merged)
        .map(|json| String::from_utf8_lossy(&json).into_owned())
        .ok_or(SdkError::Failed("not UTF-8, which cannot cross".into()))
}

fn schedule(
    state: &State,
    (timestamp, recurrence, hook, args): (i64, Option<String>, String, Vec<Lifted>),
) -> Result<(), SdkError> {
    state.grants.cron(&hook).map_err(denied)?;
    // A recurrence the manifest adds and the owner withheld is denied; one
    // nobody knows is the site's to refuse, as `wp_get_schedules()` has none.
    if let Some(name) = recurrence.as_deref()
        && state
            .declared
            .recurrences()
            .iter()
            .any(|(own, _)| own == name)
        && !state
            .grants
            .recurrences()
            .iter()
            .any(|(own, _)| own == name)
    {
        return Err(denied(format!("recurrence {name} is not approved")));
    }
    let site = state.site()?;
    let args = lifted_all(args)?;
    site.schedule(
        &state.grants,
        timestamp,
        recurrence.as_deref(),
        &hook,
        &args,
    )
    .map_err(failed)
}

/// `wp_get_schedules()`: WordPress's own recurrences and the extension's,
/// each with its interval in seconds.
fn schedules(state: &State) -> Vec<(String, u32)> {
    let own = state.grants.recurrences();
    let core = [
        ("hourly", 3_600),
        ("twicedaily", 43_200),
        ("daily", 86_400),
        ("weekly", 604_800),
    ];
    let core = core
        .iter()
        .map(|(name, seconds)| ((*name).to_owned(), *seconds));
    let own = own
        .into_iter()
        .map(|(name, seconds)| (name, u32::try_from(seconds).unwrap_or(u32::MAX)));
    core.chain(own).collect()
}

fn unschedule(state: &State, (hook, args): (String, Vec<Lifted>)) -> Result<u32, SdkError> {
    state.grants.cron(&hook).map_err(denied)?;
    let site = state.site()?;
    site.unschedule(&hook, &lifted_all(args)?).map_err(failed)
}

fn next_scheduled(state: &State, (hook, args): (String, Vec<Lifted>)) -> Option<i64> {
    state.grants.cron(&hook).ok()?;
    state.site().ok()?.next_scheduled(&hook, &lift_all(args)?)
}

fn send(state: &State, message: &Message) -> Result<bool, SdkError> {
    may_write(state)?;
    state.grants.mail(&message.attachments).map_err(denied)?;
    state.site()?.mail(message).map_err(failed)
}

/// The session a visitor's nonce of `action` is made for: the one the
/// extension named in this request, for an action its `[capabilities]
/// guest_nonces` begins; none for any other.
fn guest<'a>(state: &'a State, action: &str) -> Option<&'a str> {
    state
        .guest
        .as_deref()
        .filter(|_| state.grants.guest_nonce(action))
}

/// The longest session a visitor's nonces are made for.
const GUEST_SUBJECT: usize = 64;

/// `add_filter( 'nonce_user_logged_out' )` answering a session for the
/// actions of its `[capabilities] guest_nonces` (SDK 0.9), as WooCommerce
/// answers its customer's ID: in a request, letters, digits, `_` and `-`,
/// never digits alone, which a user's ID is. A logged in user's nonces stay
/// their own.
fn set_guest_nonce_subject(state: &mut State, subject: String) -> Result<(), SdkError> {
    if state.grants.guest_nonces.is_empty() {
        return Err(denied(
            "[capabilities] guest_nonces is not in the manifest".into(),
        ));
    }
    state.live()?;
    let known = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    let named = (1..=GUEST_SUBJECT).contains(&subject.len())
        && subject.bytes().all(known)
        && !subject.bytes().all(|b| b.is_ascii_digit());
    if !named {
        return Err(SdkError::Invalid(format!(
            "a visitor's nonce session is 1 to {GUEST_SUBJECT} letters, digits, _ and -, not digits alone"
        )));
    }
    state.guest = Some(subject);
    Ok(())
}

/// `map_meta_cap` for one of the extension's own capabilities (SDK 0.8):
/// wherever core checks it, the core capabilities it maps to are asked instead.
fn map_meta_cap(state: &mut State, (cap, caps): (String, Vec<String>)) -> Result<(), SdkError> {
    let own = |grants: &Grants| match grants.own_capability(&cap) {
        true => Ok(()),
        false => Err(format!(
            "{cap} is not its own capability in [roles] capabilities"
        )),
    };
    if !state.admit(own)? {
        return state.dropped();
    }
    if caps.len() > MAX_HEADERS {
        return Err(SdkError::Invalid("at most 64 capabilities".into()));
    }
    let named: Vec<&str> = caps.iter().chain([&cap]).map(String::as_str).collect();
    within(MAX_NAME, "a capability", &named)?;
    if let Some(other) = caps.iter().find(|cap| !crate::grants::core_capability(cap)) {
        return Err(denied(format!(
            "{other} is not one of WordPress's capabilities"
        )));
    }
    // A capability mapped again takes its place; only a new one counts.
    let new = |r: &Registrations| !r.meta_caps.iter().any(|(mapped, _)| *mapped == cap);
    let registered = room(
        state,
        &new,
        |r| r.meta_caps.len(),
        MAX_META_CAPS,
        "mapped capabilities",
    )?;
    registered.meta_caps.retain(|(mapped, _)| *mapped != cap);
    registered.meta_caps.push((cap, caps));
    Ok(())
}

fn user_can(state: &State, (capability, args): (String, Vec<Lifted>)) -> bool {
    let (Ok((site, shared, me)), Some(args)) = (state.live(), lift_all(args)) else {
        return false;
    };
    let can = site.user_can(&capability, &args);
    if can {
        shared.allow(me);
        writes_checked(site.as_ref(), &shared, me);
    }
    can
}

fn translate(state: &State, (text, context): (String, Option<String>)) -> String {
    match state.site() {
        Ok(site) => site.translate(&state.slug, &text, context.as_deref()),
        Err(_) => text,
    }
}

fn translate_plural(
    state: &State,
    (single, plural, number, context): (String, String, u64, Option<String>),
) -> String {
    match state.site() {
        Ok(site) => {
            site.translate_plural(&state.slug, (&single, &plural), number, context.as_deref())
        }
        Err(_) if number == 1 => single,
        Err(_) => plural,
    }
}

fn templates(state: &mut State, files: Vec<TemplateFile>) -> Result<(), SdkError> {
    let php = |file: &TemplateFile| relative(&file.file) && file.file.ends_with(".php");
    if let Some(file) = files.iter().find(|file| !php(file)) {
        return Err(SdkError::Invalid(format!(
            "{} is not a PHP file inside the theme",
            file.file
        )));
    }
    listed(files.len(), "a call's template files")?;
    for file in &files {
        listed(file.post_types.len(), "a template's post types")?;
    }
    let names = files.iter().flat_map(|file| {
        let types = file.post_types.iter();
        [&file.file]
            .into_iter()
            .chain(file.name.iter())
            .chain(types)
    });
    within(
        MAX_NAME,
        "a template's file, name and post types",
        &names.map(String::as_str).collect::<Vec<_>>(),
    )?;
    let added = files.len();
    room(
        state,
        &always,
        |r| (r.templates.len() + added).saturating_sub(1),
        MAX_TEMPLATES,
        "template files",
    )?
    .templates
    .extend(files);
    Ok(())
}

/// A theme's call, answered by the site for its stylesheet.
fn theme_call(state: &State, call: ThemeCall) -> Result<Value, SdkError> {
    state.site()?.theme(&state.slug, &call).map_err(failed)
}

/// Whether the site answered `true`; anything else, an error included, is false.
fn yes(answer: Result<Value, SdkError>) -> bool {
    matches!(answer, Ok(Value::Bool(true)))
}

/// A call whose arguments cross as PHP values.
fn with_args(
    state: &State,
    args: Vec<Lifted>,
    call: impl FnOnce(Vec<Value>) -> ThemeCall,
) -> Result<Value, SdkError> {
    call_args(args).and_then(|args| theme_call(state, call(args)))
}

/// The arguments of a theme call, bounded and as PHP values. Not generic,
/// so every call shares its checks.
fn call_args(args: Vec<Lifted>) -> Result<Vec<Value>, SdkError> {
    crossed_within(&args.iter().collect::<Vec<_>>(), "a theme call's arguments")?;
    lifted_all(args)
}

/// `get_header()` and the others: the file to render, when it is text.
fn part(
    state: &State,
    (kind, slug, name, args): (Part, String, Option<String>, Vec<Lifted>),
) -> Option<String> {
    let answer = with_args(state, args, |args| ThemeCall::Part(kind, slug, name, args));
    match answer {
        Ok(Value::String(file)) => String::from_utf8(file).ok(),
        _ => None,
    }
}

fn sited_theme(state: &State, call: ThemeCall) -> Result<Value, SdkError> {
    sited(state, || theme_call(state, call))
}

fn theme_image_size(
    state: &State,
    (name, width, height, crop): (String, u32, u32, Lifted),
) -> Result<(), SdkError> {
    within(MAX_NAME, "a name", &[&name])?;
    crossed_within(&[&crop], "an image size's crop")?;
    let call = ThemeCall::ImageSize(name, width, height, lifted(crop)?);
    sited_theme(state, call).map(drop)
}

/// A theme registration with a name and JSON arguments.
fn sited_args(
    state: &State,
    name: String,
    args: &str,
    call: fn(String, Value) -> ThemeCall,
) -> Result<(), SdkError> {
    within(MAX_ARGS, "arguments", &[args])?;
    within(MAX_NAME, "a name", &[&name])?;
    sited_theme(state, call(name, json(args)?)).map(drop)
}

/// A pattern or a category of them: on `init`, as core tells the editors
/// apart those registered elsewhere, which are not served.
fn pattern(
    state: &State,
    name: String,
    args: &str,
    call: fn(String, Value) -> ThemeCall,
) -> Result<(), SdkError> {
    on_init(state)?;
    sited_args(state, name, args, call)
}

fn on_init(state: &State) -> Result<(), SdkError> {
    let current = state
        .live()
        .ok()
        .and_then(|(_, shared, _)| shared.current());
    if current.as_deref() != Some("init") {
        let why = "block patterns and their categories are registered on init";
        return Err(SdkError::Invalid(why.into()));
    }
    Ok(())
}

/// A pattern or a category taken out: whether one was registered.
fn unregister_pattern(state: &State, name: String, category: bool) -> Result<bool, SdkError> {
    within(MAX_NAME, "a name", &[&name])?;
    on_init(state)?;
    let gone = theme_call(state, ThemeCall::UnregisterPattern(name, category))?;
    Ok(gone == Value::Bool(true))
}

fn supported(state: &State, feature: String, args: Vec<Lifted>) -> Result<(), SdkError> {
    listed(args.len(), "a theme support's arguments")?;
    within(MAX_NAME, "a name", &[&feature])?;
    crossed_within(
        &args.iter().collect::<Vec<_>>(),
        "a theme support's arguments",
    )?;
    let call = ThemeCall::AddSupport(feature, lifted_all(args)?);
    sited_theme(state, call).map(drop)
}

fn nav_menus(state: &State, locations: Vec<(String, String)>) -> Result<(), SdkError> {
    listed(locations.len(), "a call's menu locations")?;
    let texts = locations
        .iter()
        .flat_map(|(slug, name)| [slug.as_str(), name.as_str()]);
    within(
        MAX_TEXT,
        "a menu location's slug and name",
        &texts.collect::<Vec<_>>(),
    )?;
    sited_theme(state, ThemeCall::NavMenus(locations)).map(drop)
}

fn register_sidebar(state: &State, args: &str) -> Result<String, SdkError> {
    within(MAX_ARGS, "a sidebar's arguments", &[args])?;
    let id = sited_theme(state, ThemeCall::Sidebar(json(args)?))?;
    Ok(String::from_utf8_lossy(&id.to_php_string()).into_owned())
}

fn editor_style(state: &State, files: Vec<String>) -> Result<(), SdkError> {
    let named: Vec<&str> = files.iter().map(String::as_str).collect();
    within(MAX_NAME, "an editor style's file", &named)?;
    listed(files.len(), "an editor style's files")?;
    if let Some(file) = files
        .iter()
        .find(|file| !relative(file.strip_prefix("./").unwrap_or(file)))
    {
        return Err(SdkError::Invalid(format!(
            "{file} is not a file inside public/"
        )));
    }
    sited_theme(state, ThemeCall::EditorStyle(files)).map(drop)
}

fn get_mod(
    state: &State,
    (name, default): (String, Option<Lifted>),
) -> Result<Option<Lifted>, SdkError> {
    let default = default.map(lifted).transpose()?;
    let value = theme_call(state, ThemeCall::GetMod(name, default))?;
    Some(value)
        .filter(|value| *value != Value::Null)
        .as_ref()
        .map(crossed)
        .transpose()
}

fn customize(
    state: &State,
    (kind, id, args, callbacks): (CustomizeKind, String, String, Vec<(String, u32)>),
) -> Result<(), SdkError> {
    let given = callbacks
        .iter()
        .map(|(name, _)| name.as_str())
        .chain([id.as_str()]);
    within(
        MAX_NAME,
        "a customizer entry's id and callbacks",
        &given.collect::<Vec<_>>(),
    )?;
    within(MAX_ARGS, "a customizer entry's arguments", &[&args])?;
    listed(callbacks.len(), "a customizer entry's callbacks")?;
    let args = json(&args)?;
    // A setting stored as an option is the extension's own option, as its
    // manifest names it; never a core or secret one.
    if kind == CustomizeKind::Setting
        && args.get_str("type").and_then(Value::as_bytes) == Some(b"option".as_slice())
    {
        // The registry drops every `]` from the id, so the base is checked as kept.
        let flat = id.replace(']', "");
        let base = flat.split('[').next().unwrap_or_default();
        if !state.grants.owns_option(base) {
            return Err(denied(format!(
                "option {base} is not one of the extension's own options"
            )));
        }
    }
    let call = ThemeCall::Customize(kind, id, args, callbacks);
    sited_theme(state, call).map(drop)
}

/// `$wp_customize->register_*_type()`: a name that is a class and an id in
/// the page, with templates that stay inside their `<script>`.
fn customize_type(
    state: &State,
    (kind, name): (CustomizeKind, String),
    templates: TypeTemplates,
) -> Result<(), SdkError> {
    within(MAX_NAME, "a customizer type's name", &[&name])?;
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_');
    if name.is_empty() || !name.bytes().all(plain) {
        return Err(SdkError::Invalid(format!(
            "{name} is not a type of letters, digits, - and _"
        )));
    }
    let wanted = match kind {
        CustomizeKind::Panel => 2,
        CustomizeKind::Section | CustomizeKind::Control => 1,
        CustomizeKind::Setting | CustomizeKind::Partial => {
            return Err(SdkError::Invalid(
                "only panels, sections and controls have types".into(),
            ));
        }
    };
    if let TypeTemplates::Own(own) = &templates {
        if own.len() != wanted {
            return Err(SdkError::Invalid(format!(
                "{name} takes {wanted} templates"
            )));
        }
        let texts: Vec<&str> = own.iter().map(String::as_str).collect();
        within(MAX_ARGS, "a customizer type's template", &texts)?;
        // `<!--` with `<script` would hide the end of the element.
        let breaks = |text: &&str| {
            let text = text.to_ascii_lowercase();
            ["</script", "<script", "<!--"]
                .iter()
                .any(|part| text.contains(part))
        };
        if texts.iter().any(breaks) {
            return Err(SdkError::Invalid(format!(
                "a template of {name} would end its script element"
            )));
        }
        // A template's `<# #>` runs as script in the Customizer's controls.
        own_script(state, AssetKind::Script)?;
    }
    sited_theme(state, ThemeCall::CustomizeType(kind, name, templates)).map(drop)
}

/// The properties of an entry that only present it, by its kind.
fn presentation(kind: CustomizeKind) -> &'static [&'static str] {
    match kind {
        CustomizeKind::Panel => &["title", "description", "priority"],
        CustomizeKind::Section => &[
            "title",
            "description",
            "priority",
            "panel",
            "description_hidden",
        ],
        CustomizeKind::Setting => &["transport"],
        CustomizeKind::Control => &["label", "description", "priority", "section", "json"],
        CustomizeKind::Partial => &[],
    }
}

/// `$wp_customize->get_*( $id )->$property = $value`, for the properties
/// that present an entry.
fn customize_change(
    state: &State,
    (kind, id, args): (CustomizeKind, String, String),
) -> Result<(), SdkError> {
    within(MAX_NAME, "a customizer entry's id", &[&id])?;
    within(MAX_ARGS, "a customizer entry's arguments", &[&args])?;
    let args = json(&args)?;
    let Value::Array(entries) = &args else {
        return Err(SdkError::Invalid(
            "the changes are not a JSON object".into(),
        ));
    };
    for (key, _) in entries {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        if !presentation(kind).contains(&key.as_str()) {
            return Err(denied(format!("{key} of {id} is not its presentation")));
        }
    }
    sited_theme(state, ThemeCall::Present(kind, id, args)).map(drop)
}

/// `context.get`: users listed beyond those the site shows its visitors
/// under `[users] queries` (SDK 0.9), any other name as [`context_get`]
/// answers it.
fn context_value(state: &mut State, name: String, args: Vec<Lifted>) -> Answer<Lifted> {
    let args = match lifted_all(args) {
        Ok(args) => args,
        Err(why) => return answer(Err(why)),
    };
    let value = match lists::of_users(&name, &args) {
        Some(asked) => list_users(state, asked)?,
        None => match (name.as_str(), args.as_slice()) {
            ("do_shortcode", [content]) => do_shortcode(state, content)?,
            _ if ADDRESSES.contains(&name.as_str()) && matches!(state.phase, Phase::Init) => {
                init_address(state, name, args)
            }
            _ => context_get(state, name, args),
        },
    };
    answer(value.and_then(|value| crossed(&value)))
}

/// `do_shortcode( $content )` in a request: core's tags and every active
/// extension's, the caller's own in a further instance of it. The host's
/// work is the call's time, what the extensions run in it their own.
fn do_shortcode(state: &mut State, content: &Value) -> wasmtime::Result<Result<Value, SdkError>> {
    let content = match content {
        Value::Array(_) => {
            return Ok(Err(SdkError::Invalid("do_shortcode takes text".into())));
        }
        content => content.to_php_string(),
    };
    rendered(state, content, ContextCall::DoShortcode)
}

/// `do_blocks( $content )` (SDK 0.10) as a visitor's request renders it, for
/// `[capabilities] render_blocks`.
fn do_blocks(state: &mut State, content: Vec<u8>) -> wasmtime::Result<Result<Value, SdkError>> {
    if let Err(why) = state.grants.render_blocks() {
        return Ok(Err(denied(why)));
    }
    rendered(state, content, ContextCall::DoBlocks)
}

/// What the site renders of `content` as `asked`, within the call's time:
/// what other extensions take of it is not this one's.
fn rendered(
    state: &mut State,
    content: Vec<u8>,
    asked: fn(Vec<u8>, std::time::Duration) -> ContextCall,
) -> wasmtime::Result<Result<Value, SdkError>> {
    let large = |text: &[u8]| text.len() > MAX_EXPANDED;
    if large(&content) {
        let why = "at most 8 MiB of content is rendered";
        return Ok(Err(SdkError::Invalid(why.into())));
    }
    let (site, shared) = match state.live() {
        Ok((site, shared, _)) => (site.clone(), shared),
        Err(why) => return Ok(Err(why)),
    };
    let call = asked(content, state.all_left().wall);
    let (began, before) = (state.meter.now(), shared.spent());
    let expanded = site.context(&call, &no_posts).map_err(failed);
    let nested = shared.spent().less(before);
    let took = state.meter.now().less(began).less(nested);
    state.meter.charge(took);
    if state.time_left().is_zero() {
        return Err(Trap::Interrupt.into());
    }
    Ok(
        expanded.and_then(|expanded| match large(&expanded.to_php_string()) {
            true => Err(SdkError::Failed("the content made over 8 MiB".into())),
            false => Ok(expanded),
        }),
    )
}

/// What a list of users answers where no one acting may list them.
const LISTS_NO_USERS: &str = "no person who may list users is acting";

/// The users `asked` for, its time the call's: the answer it is made for is
/// that person's alone, also when they are refused.
fn list_users(
    state: &mut State,
    asked: (&[(Key, Value)], bool),
) -> wasmtime::Result<Result<Value, SdkError>> {
    let (least, most) = STATEMENT_TIME;
    let time = state.time_left().clamp(least, most);
    let ready = state.live().and_then(|(site, shared, _)| {
        let list = UserList::new(&state.grants, asked, time).map_err(|why| match why {
            Unlisted::Denied(why) => denied(why),
            Unlisted::Failed(why) => failed(why.into()),
        })?;
        shared.personal();
        Ok((Arc::clone(site), list))
    });
    let (site, list) = match ready {
        Ok(ready) => ready,
        Err(why) => return Ok(Err(why)),
    };
    let listed = charged(state, |state| site.list_users(&list, &state.grants))?.map_err(failed);
    Ok(listed.and_then(|users| users.ok_or(denied(LISTS_NO_USERS.into()))))
}

/// `context.get` (SDK 0.6): the escaping functions the host runs itself,
/// anywhere, and the rest answered by the site, a post read only when the
/// extension may read its type.
fn context_get(state: &State, name: String, args: Vec<Value>) -> Result<Value, SdkError> {
    let text = |value: &Value| match value {
        Value::Array(_) => Err(SdkError::Invalid(format!("{name} takes text"))),
        value => Ok(value.to_php_string()),
    };
    match (name.as_str(), args.as_slice()) {
        // `esc_url( $url, $protocols )` and `esc_url_raw()`, which leaves `&`
        // and `'` as they are: anything but an array is the defaults.
        ("esc_url" | "esc_url_raw", [url, rest @ ..]) if rest.len() <= 1 => {
            let protocols: Option<Vec<String>> = match rest {
                [Value::Array(protocols)] => Some(
                    protocols
                        .iter()
                        .map(|(_, p)| String::from_utf8_lossy(&p.to_php_string()).into())
                        .collect(),
                ),
                _ => None,
            };
            let protocols: Option<Vec<&str>> = protocols
                .as_ref()
                .map(|listed| listed.iter().map(String::as_str).collect());
            let raw = name == "esc_url_raw";
            Ok(Value::String(escaped_url(
                raw,
                &text(url)?,
                protocols.as_deref(),
            )))
        }
        ("wp_strip_all_tags", [value]) => {
            Ok(Value::String(wp_strip_all_tags(&text(value)?, false)))
        }
        ("wp_strip_all_tags", [value, breaks]) => {
            let stripped = wp_strip_all_tags(&text(value)?, !breaks.is_empty());
            Ok(Value::String(stripped))
        }
        ("strip_shortcodes", [content]) => {
            let (site, shared, _) = state.live()?;
            let extensions = shared.extensions.list.iter();
            let tags = extensions.flat_map(|extension| extension.shortcodes().iter());
            let tags = tags.map(|(tag, _)| tag.clone()).collect();
            let call = ContextCall::StripShortcodes(text(content)?, tags);
            site.context(&call, &no_posts).map_err(failed)
        }
        // A scheme of the plugin's own; `auth` and a scheme that is no
        // string go on to the site, which refuses all but `auth`.
        ("wp_hash", [data, Value::String(scheme)]) if scheme != b"auth" => {
            let site = state.site()?;
            let scheme = String::from_utf8_lossy(scheme).into_owned();
            state.grants.hash_scheme(&scheme).map_err(denied)?;
            let call = ContextCall::Hash(text(data)?, scheme);
            site.context(&call, &no_posts).map_err(failed)
        }
        // A token signed with the `auth` salt behind an `@` (SDK 0.9), as
        // WooCommerce signs its cart tokens; the salt never crosses.
        ("hmac_sha256_salt", [data]) => {
            if !state.grants.salt_hmac {
                return Err(denied(
                    "[capabilities] salt_hmac is not in the manifest".into(),
                ));
            }
            let data = text(data)?;
            if data.len() > SIGNED {
                return Err(SdkError::Invalid(format!(
                    "hmac_sha256_salt signs at most {SIGNED} bytes"
                )));
            }
            let call = ContextCall::Get(name, vec![Value::String(data)]);
            state.site()?.context(&call, &no_posts).map_err(failed)
        }
        // The current user's own profile with `[users] profiles`, their sign
        // in name with `logins` too, their address with `own_email`.
        ("wp_get_current_user", []) => {
            let grants = (
                state.grants.profiles,
                state.grants.profiles && state.grants.logins,
                state.grants.own_email,
            );
            let (site, shared, _) = state.live()?;
            // A visitor has none to keep from a shared cache.
            if grants.2 && site.current_user() != 0 {
                shared.personal();
            }
            let asked = [grants.0, grants.1, grants.2].map(Value::Bool);
            let call = ContextCall::Get(name, asked.to_vec());
            site.context(&call, &no_posts).map_err(failed)
        }
        // `add_query_arg( $args, $uri )`: each key's value, or none to
        // remove it, as an object or a list of pairs.
        ("add_query_arg", [Value::Array(pairs), uri]) => {
            let uri = query_address(pairs.len(), text(uri)?)?;
            let pairs: Vec<(Vec<u8>, Option<Vec<u8>>)> = pairs
                .iter()
                .map(|(key, value)| {
                    let key = match key {
                        Key::String(key) => key.clone(),
                        Key::Int(n) => n.to_string().into_bytes(),
                    };
                    let value = (*value != Value::Bool(false)).then(|| value.to_php_string());
                    (key, value)
                })
                .collect();
            let pairs: Vec<(&[u8], Option<&[u8]>)> = pairs
                .iter()
                .map(|(key, value)| (key.as_slice(), value.as_deref()))
                .collect();
            Ok(Value::String(add_query_arg(&pairs, &uri)))
        }
        ("remove_query_arg", [Value::Array(keys), uri]) => {
            let uri = query_address(keys.len(), text(uri)?)?;
            let keys: Vec<Vec<u8>> = keys.iter().map(|(_, key)| key.to_php_string()).collect();
            let keys: Vec<&[u8]> = keys.iter().map(Vec::as_slice).collect();
            Ok(Value::String(remove_query_arg(&keys, &uri)))
        }
        // `check_admin_referer()`'s nonce is its argument's alone.
        ("check_admin_referer", [action, arg]) => {
            let site = state.site()?;
            let request = site.superglobals().request.clone();
            let arg = String::from_utf8_lossy(&text(arg)?).into_owned();
            let nonce = request
                .get_str(&arg)
                .map(Value::to_php_string)
                .unwrap_or_default();
            let action = String::from_utf8_lossy(&text(action)?).into_owned();
            match verified(state, &String::from_utf8_lossy(&nonce), &action) {
                0 => Ok(Value::Bool(false)),
                tick => Ok(Value::Int(i64::from(tick))),
            }
        }
        ("check_ajax_referer", [action] | [action, _]) => {
            let site = state.site()?;
            let request = site.superglobals().request.clone();
            let asked = args
                .get(1)
                .map(Value::to_php_string)
                .filter(|arg| !arg.is_empty());
            let named = |name: &[u8]| request.get_str(&String::from_utf8_lossy(name)).cloned();
            let nonce = asked.and_then(|arg| named(&arg));
            let nonce = nonce
                .or_else(|| named(b"_ajax_nonce"))
                .or_else(|| named(b"_wpnonce"));
            let nonce = nonce.map(|nonce| nonce.to_php_string()).unwrap_or_default();
            let (nonce, action) = (String::from_utf8_lossy(&nonce), text(action)?);
            match verified(state, &nonce, &String::from_utf8_lossy(&action)) {
                0 => Ok(Value::Bool(false)),
                tick => Ok(Value::Int(i64::from(tick))),
            }
        }
        ("plugins_url" | "plugin_dir_url" | "plugin_basename" | "plugin_dir_path", _) => {
            own_package(state, &name, args)
        }
        _ => {
            let site = state.site()?;
            read_grants(state, &name, &args)?;
            let copying = matches!(name.as_str(), "get_post" | "get_post_custom_keys");
            let post = name == "get_post";
            let source = match (name.as_str(), args.first()) {
                ("get_the_terms", Some(id)) => others::source(state, site, id)?,
                _ => None,
            };
            if source == Some(false) {
                return Ok(Value::Bool(false));
            }
            let readable = |post_type: &str| match copying || source.is_some() {
                true => others::readable(state, post_type),
                false => state.readable(site, post_type).is_ok(),
            };
            let listing = matches!(name.as_str(), "get_taxonomies" | "get_object_taxonomies");
            let call = ContextCall::Get(name, args);
            let answer = site.context(&call, &readable).map_err(failed)?;
            // Refused, not left out: a copy without the password would show
            // what it protects.
            let password = answer.get_str("post_password");
            if post && !state.grants.database.personal && password.is_some_and(|p| !p.is_empty()) {
                let why = "a post with a password needs [database] personal";
                return Err(denied(why.into()));
            }
            Ok(match listing {
                true => readable_taxonomies(state, answer),
                false => answer,
            })
        }
    }
}

/// The taxonomies of a list `get_taxonomies()` answers, a name each or
/// their fields by name, that the manifest lets the extension read.
fn readable_taxonomies(state: &State, answer: Value) -> Value {
    let Value::Array(entries) = answer else {
        return answer;
    };
    let named = |(key, value): &(Key, Value)| {
        let name = match key {
            Key::String(name) => name.clone(),
            Key::Int(_) => value.to_php_string(),
        };
        let name = String::from_utf8_lossy(&name).into_owned();
        state.grants.read_taxonomy(&name).is_ok()
    };
    let kept = entries.iter().filter(|entry| named(entry)).cloned();
    // A list of names is renumbered, as `array_values()` keeps it a list.
    let mut next = 0_i64;
    let renumbered = kept.map(|(key, value)| match key {
        Key::Int(_) => {
            next += 1;
            (Key::Int(next - 1), value)
        }
        key => (key, value),
    });
    Value::Array(renumbered.collect())
}

/// `plugins_url( $path, __FILE__ )`, `plugin_dir_url( __FILE__ )`,
/// `plugin_basename( __FILE__ )` and `plugin_dir_path( __FILE__ )` of the
/// plugin's own main file: no other plugin's can be named. The path is the
/// package's folder as the site serves it, as a component reads no files.
/// The basename is the file `active_plugins` names; the URLs are of the
/// package's own folder, `<id>/`, where a renamed port's files are served
/// rather than the original plugin's folder (owner, 2026-12-06).
fn own_package(state: &State, name: &str, args: Vec<Value>) -> Result<Value, SdkError> {
    match own_call(state, name, args)? {
        ControlFlow::Break(own) => Ok(own),
        ControlFlow::Continue(call) => state.site()?.context(&call, &no_posts).map_err(failed),
    }
}

/// The call of the site [`own_package`] makes, or what it answers without.
fn own_call(
    state: &State,
    name: &str,
    args: Vec<Value>,
) -> Result<ControlFlow<Value, ContextCall>, SdkError> {
    let file = state.grants.plugin_file.clone();
    let file = file.ok_or(SdkError::Invalid(format!(
        "a theme has no plugin file for {name}"
    )))?;
    let path = match (name, args.as_slice()) {
        ("plugins_url", []) | ("plugin_dir_url", []) => Value::String(Vec::new()),
        ("plugins_url", [Value::String(path)]) => Value::String(path.clone()),
        ("plugin_basename", []) => {
            return Ok(ControlFlow::Break(Value::String(file.into_bytes())));
        }
        ("plugin_dir_path", []) => {
            let path = format!("/wp-content/plugins/{}/", state.slug);
            return Ok(ControlFlow::Break(Value::String(path.into_bytes())));
        }
        _ => return Err(SdkError::Invalid(format!("{name} takes its path only"))),
    };
    let main = file.rsplit('/').next().unwrap_or_default();
    let own = format!("{}/{main}", state.slug).into_bytes();
    let call = ContextCall::Get(name.into(), vec![path, Value::String(own)]);
    Ok(ControlFlow::Continue(call))
}

/// The addresses `init` may ask for (0.10): the site's own, which say
/// nothing of a request.
const ADDRESSES: [&str; 18] = [
    "site_url",
    "network_site_url",
    "home_url",
    "network_home_url",
    "admin_url",
    "network_admin_url",
    "self_admin_url",
    "includes_url",
    "content_url",
    "rest_url",
    "get_rest_url",
    "wp_login_url",
    "wp_registration_url",
    "wp_lostpassword_url",
    "plugins_url",
    "plugin_dir_url",
    "plugin_dir_path",
    "plugin_basename",
];

/// An address `init` asks for, answered by the site the extension loads on
/// and kept, so that a change to it loads the extension again.
fn init_address(state: &mut State, name: String, args: Vec<Value>) -> Result<Value, SdkError> {
    let call = match name.starts_with("plugin") {
        true => match own_call(state, &name, args)? {
            ControlFlow::Break(own) => return Ok(own),
            ControlFlow::Continue(call) => call,
        },
        false => ContextCall::Get(name.clone(), args),
    };
    let site = state.init_site.as_ref();
    let site = site.ok_or(SdkError::Failed("init loads on no site".into()))?;
    let value = site.context(&call, &no_posts).map_err(failed)?;
    within(
        MAX_ARGS,
        "an address",
        &[&String::from_utf8_lossy(&value.to_php_string())],
    )?;
    keep_read(state, &name, InitRead::Address(call, value.clone()))?;
    Ok(value)
}

/// What an author archive shows of a user, which `[users] profiles` grants.
const PROFILE: [&[u8]; 5] = [
    b"display_name",
    b"user_nicename",
    b"user_url",
    b"nicename",
    b"url",
];

/// The other columns of `wp_users` and their short names, which need
/// `[users] logins`; the site serves only the sign in name and the
/// registration date of them.
const COLUMNS: [&[u8]; 13] = [
    b"ID",
    b"user_login",
    b"user_pass",
    b"user_email",
    b"user_registered",
    b"user_activation_key",
    b"user_status",
    b"login",
    b"pass",
    b"email",
    b"registered",
    b"activation_key",
    b"status",
];

/// The grant a link or a read by `name` needs beside its posts' types: its
/// taxonomy's for terms, `[users]` for users (ADR 0022).
fn read_grants(state: &State, name: &str, args: &[Value]) -> Result<(), SdkError> {
    let taxonomy = |named: Option<&Value>| {
        let names = match named {
            Some(Value::Array(names)) => names.iter().map(|(_, name)| name).collect(),
            Some(name) => vec![name],
            None => Vec::new(),
        };
        if names.is_empty() {
            return Err(SdkError::Invalid(format!("{name} names its taxonomy")));
        }
        for taxonomy in names {
            let Value::String(taxonomy) = taxonomy else {
                return Err(SdkError::Invalid("a taxonomy is a string".into()));
            };
            let taxonomy = String::from_utf8_lossy(taxonomy);
            state.grants.read_taxonomy(&taxonomy).map_err(denied)?;
        }
        Ok(())
    };
    match name {
        "get_term_link" | "get_the_terms" | "get_term" => taxonomy(args.get(1)),
        "get_terms" => taxonomy(args.first().and_then(|args| args.get_str("taxonomy"))),
        "taxonomy_exists" | "get_taxonomy" | "is_taxonomy_hierarchical" => taxonomy(args.first()),
        "get_term_by" => taxonomy(args.get(2)),
        "get_term_children" => taxonomy(args.get(1)),
        // Each answer lists only the taxonomies it may read.
        "get_taxonomies" | "get_object_taxonomies" => Ok(()),
        "user_can" => state.grants.user_capabilities().map_err(denied),
        "comments_template" | "wp_list_comments" | "paginate_comments_links" | "comment_form" => {
            state.grants.comment_display().map_err(denied)
        }
        // The post types are checked where the post is read, with the
        // person's own `edit_post`.
        "get_post" | "get_post_custom_keys" => match state.grants.reads_others() {
            true => Ok(()),
            false => Err(denied(
                "[capabilities] other_posts is not in the manifest".into(),
            )),
        },
        "get_user_by" => match args.first().map(Value::to_php_string).as_deref() {
            Some(b"login") => state.grants.users(true).map_err(denied),
            Some(b"email") if !state.grants.database.personal => {
                state.grants.users(false).map_err(denied)?;
                Err(denied("user_email needs [database] personal".into()))
            }
            _ => state.grants.users(false).map_err(denied),
        },
        "get_author_posts_url" | "count_user_posts" | "get_users" => {
            state.grants.users(false).map_err(denied)
        }
        "get_the_author_meta" | "the_author_meta" => {
            let field = args.first().map(Value::to_php_string).unwrap_or_default();
            if PROFILE.contains(&field.as_slice()) {
                state.grants.users(false)
            } else if COLUMNS.contains(&field.as_slice()) {
                state.grants.users(true)
            } else {
                state.grants.user_meta(&String::from_utf8_lossy(&field))
            }
            .map_err(denied)
        }
        "get_bloginfo"
            if args
                .first()
                .is_some_and(|show| show.to_php_string() == b"admin_email") =>
        {
            state.grants.option_read("admin_email").map_err(denied)
        }
        "get_user_meta" => {
            let key = args.get(1).map(Value::to_php_string).unwrap_or_default();
            let key = String::from_utf8_lossy(&key);
            state.grants.user_meta(&key).map_err(denied)
        }
        // Beyond a user id or an email, an avatar's URL carries the hash of
        // the user's address.
        "get_avatar_url" => state.grants.users(false).map_err(denied),
        name if UNGRANTED.contains(&name) => Ok(()),
        name => Err(denied(format!(
            "{name} is not a context read an extension may make"
        ))),
    }
}

/// `esc_url()` or, `raw`, `esc_url_raw()` of `url`, over `protocols` or the
/// allowed ones.
fn escaped_url(raw: bool, url: &[u8], protocols: Option<&[&str]>) -> Vec<u8> {
    match (raw, protocols) {
        (false, None) => esc_url(url),
        (false, Some(protocols)) => esc_url_protocols(url, protocols),
        (true, None) => esc_url_raw(url),
        (true, Some(protocols)) => esc_url_raw_protocols(url, protocols),
    }
}

/// The most bytes `hmac_sha256_salt` signs: a token's header and payload
/// are a few hundred.
const SIGNED: usize = 8 << 10;

/// The context reads that need no grant of their own: the site's addresses,
/// its escaping and text helpers, the page being rendered and the posts of
/// types read by `readable`. Any other name is refused (deny by default).
const UNGRANTED: &[&str] = &[
    "have_posts",
    "the_post",
    "rewind_posts",
    "wp_reset_postdata",
    "paginate_links",
    "get_pagenum_link",
    "max_num_pages",
    "found_posts",
    "get_the_password_form",
    "wptexturize",
    "make_clickable",
    "content_width",
    "get_registered_nav_menus",
    "not_handled_page",
    "get_permalink",
    "get_post_type_archive_link",
    "get_post_types",
    "get_post_type_object",
    "the_title_attribute",
    "force_balance_tags",
    "get_post_field",
    "get_search_link",
    "get_the_excerpt",
    "wp_hash",
    "get_queried_object",
    "get_queried_object_id",
    "get_the_ID",
    "REQUEST_URI",
    "get_locale",
    "determine_locale",
    "switch_to_locale",
    "restore_previous_locale",
    "wp_rand",
    "get_bloginfo",
    "is_plugin_active",
    "is_plugin_inactive",
    "wp_get_theme",
    "wp_max_upload_size",
    "wp_get_global_settings",
    "wp_get_global_styles",
    "wp_get_global_stylesheet",
    "sanitize_text_field",
    "sanitize_email",
    "sanitize_title",
    "sanitize_user",
    "remove_accents",
    "wp_privacy_anonymize_data",
    "esc_js",
    "wp_kses_post",
    "wp_kses",
    "wp_trim_words",
    "wpautop",
    "is_email",
    "number_format_i18n",
    "wp_kses_allowed_html",
    "safecss_filter_attr",
    "wp_get_typography_font_size_value",
    "get_block_wrapper_attributes",
    "site_url",
    "network_site_url",
    "home_url",
    "network_home_url",
    "admin_url",
    "network_admin_url",
    "self_admin_url",
    "includes_url",
    "content_url",
    "rest_url",
    "get_rest_url",
    "wp_login_url",
    "wp_registration_url",
    "wp_lostpassword_url",
    "wp_upload_dir",
];

/// What a call that reads no post may read.
fn no_posts(_: &str) -> bool {
    false
}

/// `context.conditional` (SDK 0.6), answered by the site; while the main
/// query's hooks run, the tags it holds are the query's, as `$wp_query` is.
fn context_is(state: &State, name: String, args: Vec<Lifted>) -> Result<bool, SdkError> {
    if args.is_empty()
        && let Some(held) = main_query::held(state, &name)
    {
        return Ok(held);
    }
    let call = ContextCall::Conditional(name, lifted_all(args)?);
    let site = state.site()?;
    let readable = |post_type: &str| state.readable(site, post_type).is_ok();
    let answer = site.context(&call, &readable).map_err(failed)?;
    Ok(answer == Value::Bool(true))
}

/// The core menus a page may go under: `add_options_page()` and its kin.
pub(crate) const PARENTS: [&str; 11] = [
    "index.php",
    "edit.php",
    "upload.php",
    "link-manager.php",
    "edit.php?post_type=page",
    "edit-comments.php",
    "themes.php",
    "plugins.php",
    "users.php",
    "tools.php",
    "options-general.php",
];

/// The core Settings screens' groups and pages, which print and save
/// only core's settings here.
const CORE_SETTINGS: [&str; 9] = [
    "general",
    "writing",
    "reading",
    "discussion",
    "media",
    "permalink",
    "privacy",
    "misc",
    "options",
];

/// `admin.page`, field by field.
fn admin_page(params: &[Val]) -> AdminPage {
    let fields = fields(params.first());
    let optional = |n| match field(fields, n) {
        Some(Val::Option(Some(value))) => Some(value.as_ref()),
        _ => None,
    };
    let position = match optional(7) {
        Some(Val::S32(position)) => Some(f64::from(*position)),
        _ => None,
    };
    AdminPage {
        parent: optional(0).map(|parent| text(Some(parent))),
        page_title: text(field(fields, 1)),
        menu_title: text(field(fields, 2)),
        capability: text(field(fields, 3)),
        slug: text(field(fields, 4)),
        callback: number(field(fields, 5)),
        icon: text(field(fields, 6)),
        position,
    }
}

fn add_page(state: &mut State, page: AdminPage) -> Result<(), SdkError> {
    let allowed = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    let slug = |slug: &str| !slug.is_empty() && slug.bytes().all(allowed);
    // A page's slug may be a file name (`cfdb7-list.php`), as `add_menu_page()`
    // takes it; `/` and `..` stay out of it.
    let page_slug = |slug: &str| {
        let dotted = |b: u8| allowed(b) || b == b'.';
        !slug.is_empty() && slug.bytes().all(dotted) && !slug.contains("..")
    };
    if !page_slug(&page.slug) || PARENTS.contains(&page.slug.as_str()) {
        return Err(SdkError::Invalid(format!(
            "{} is not a page slug",
            page.slug
        )));
    }
    // Capabilities joined by `|` show the page to a user with any one of them.
    if page.capability.split('|').any(str::is_empty) {
        return Err(SdkError::Invalid("a page has a capability".into()));
    }
    // The menu prints the icon as a class, as `sanitize_html_class()` leaves it.
    if !(page.icon.is_empty() || page.icon.starts_with("dashicons-") && slug(&page.icon)) {
        return Err(SdkError::Invalid(
            "an icon is a dashicons class, or none".into(),
        ));
    }
    let parent = page.parent.as_deref().unwrap_or_default();
    let texts = [&page.page_title, &page.menu_title, &page.slug, &page.icon];
    let texts: Vec<&str> = texts
        .into_iter()
        .map(String::as_str)
        .chain([parent])
        .collect();
    within(MAX_TEXT, "a page's titles, slug, icon and parent", &texts)?;
    let registered = room(state, &always, |r| r.pages.len(), MAX_PAGES, "admin pages")?;
    // Other plugins may load later. Resolve their menu slugs against the
    // active set, but still check post types against this extension here.
    let menu = |parent: &str| {
        if let Some(kind) = parent.strip_prefix("edit.php?post_type=") {
            return registered.post_types.iter().any(|(name, _)| name == kind);
        }
        // The Users menu becomes profile.php for some roles. It is not
        // a fixed parent like the files in PARENTS.
        let added = registered.pages.iter().find(|added| added.slug == parent);
        match added {
            Some(added) => added.parent.is_none(),
            None => parent != "profile.php" && parent != page.slug && page_slug(parent),
        }
    };
    if let Some(parent) = page
        .parent
        .as_deref()
        .filter(|parent| !PARENTS.contains(parent) && !menu(parent))
    {
        return Err(SdkError::Invalid(format!("{parent} is not a menu")));
    }
    // A submenu page of its own menu's slug is that menu's first entry, with
    // its own titles and callback, as `add_submenu_page()` lets it be: once,
    // and only under a top level page of the extension, which the check of
    // the parent above has found.
    let own_menu = page.parent.as_deref() == Some(page.slug.as_str());
    let taken =
        |added: &AdminPage| added.slug == page.slug && !(own_menu && added.parent.is_none());
    if registered.pages.iter().any(taken) {
        return Err(SdkError::Invalid(format!("page {} is added", page.slug)));
    }
    registered.pages.push(page);
    Ok(())
}

/// `add_menu_page()` or `add_submenu_page()` at a position that may be a
/// fraction, as `58.5` between two of core's menus (SDK 0.10).
fn add_page_at(state: &mut State, params: &[Val]) -> Result<(), SdkError> {
    let position = match params.get(1) {
        Some(Val::Float64(position)) if position.is_finite() => Some(*position),
        _ => return Err(SdkError::Invalid("a position is a number".into())),
    };
    let page = admin_page(params);
    add_page(state, AdminPage { position, ..page })
}

/// `remove_submenu_page()` (SDK 0.10): of the extension's own menus freely,
/// of core's as the manifest names the entry; one its site withheld is left
/// in the menu, and `init` goes on.
fn remove_submenu_page(state: &mut State, (menu, item): (String, String)) -> Result<(), SdkError> {
    within(MAX_TEXT, "a menu and its entry", &[&menu, &item])?;
    let pages = |registered: &Registrations| {
        let mut pages = registered.pages.iter();
        // Core's entries are files, and a page may have the name of one.
        let file = item.ends_with(".php");
        pages.any(|page| page.slug == menu || page.slug == item && !file)
    };
    if !pages(state.registering()?) && !state.admit(|grants| grants.hidden_item(&menu, &item))? {
        return state.dropped();
    }
    let hidden = &mut room(
        state,
        &always,
        |r| r.hidden_items.len(),
        MAX_PAGES,
        "hidden menu entries",
    )?
    .hidden_items;
    hidden.push((menu, item));
    Ok(())
}

/// The most dashboard widgets and admin bar items an extension adds.
const MAX_DASHBOARD_WIDGETS: usize = 16;
const MAX_BAR_NODES: usize = 32;

/// The longest title, in bytes of markup, a widget or an item has, and the
/// longest link.
const MAX_TITLE: usize = 1024;
const MAX_HREF: usize = 2048;

/// An id of a widget or an admin bar item: letters, digits, `_` and `-`.
fn plain_id(id: &str) -> bool {
    let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    (1..=64).contains(&id.len()) && id.bytes().all(known)
}

/// `wp_add_dashboard_widget()` (SDK 0.9) of a widget the manifest grants; a
/// widget its site withheld is dropped, and `init` goes on.
fn add_dashboard_widget(
    state: &mut State,
    (id, title, callback, capability, context, priority): (
        String,
        String,
        u32,
        String,
        String,
        String,
    ),
) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.dashboard_widget(&id))? {
        return state.dropped();
    }
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if !plain_id(&id) || title.is_empty() || title.len() > MAX_TITLE || capability.is_empty() {
        return invalid("a widget has an id, a title of at most 1024 bytes and a capability");
    }
    // `wp_add_dashboard_widget()`: an empty context is `normal`, an empty priority `core`.
    let context = if context.is_empty() {
        "normal".into()
    } else {
        context
    };
    let priority = if priority.is_empty() {
        "core".into()
    } else {
        priority
    };
    if !["normal", "side", "column3", "column4"].contains(&context.as_str()) {
        return invalid("a widget's context is normal, side, column3 or column4");
    }
    if !["high", "core", "default", "low"].contains(&priority.as_str()) {
        return invalid("a widget's priority is high, core, default or low");
    }
    let registered = state.registering()?;
    if registered
        .dashboard_widgets
        .iter()
        .any(|added| added.id == id)
    {
        return Err(SdkError::Invalid(format!("widget {id} is added")));
    }
    if registered.dashboard_widgets.len() >= MAX_DASHBOARD_WIDGETS {
        return invalid("an extension adds at most 16 dashboard widgets");
    }
    registered.dashboard_widgets.push(DashboardWidget {
        id,
        title,
        callback,
        capability,
        context,
        priority,
    });
    Ok(())
}

/// The ids of the boxes core registers in the post editor, which no
/// extension takes; a taxonomy's box starts `tagsdiv-` or ends `div`.
const CORE_BOXES: [&str; 14] = [
    "submitdiv",
    "formatdiv",
    "pageparentdiv",
    "postimagediv",
    "postexcerpt",
    "trackbacksdiv",
    "postcustom",
    "commentstatusdiv",
    "commentsdiv",
    "slugdiv",
    "authordiv",
    "revisionsdiv",
    "categorydiv",
    "attachment-id3",
];

/// The longest content of a help tab or the help sidebar, in bytes of markup.
const MAX_HELP: usize = 64 << 10;

/// A post type's key: lower case letters, digits, `_` and `-`, 20 at most.
fn post_type_key(name: &str) -> bool {
    let known = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    (1..=20).contains(&name.len()) && name.bytes().all(known)
}

/// The action amid core's own meta boxes, before those of the comments.
const EARLY_BOXES: &str = "dbx_post_advanced";

/// The longest privacy policy text an extension suggests.
const MAX_POLICY: usize = 64 << 10;

/// `wp_add_privacy_policy_content( $plugin_name, $policy_text )` (SDK 0.10),
/// from `admin_init` on, as WordPress warns.
fn add_policy_content(state: &State, (name, policy): (String, String)) -> Result<(), SdkError> {
    if name.len() > MAX_TITLE || policy.len() > MAX_POLICY {
        let why = "a policy text has a name of at most 1024 bytes and is at most 64 KiB";
        return Err(SdkError::Invalid(why.into()));
    }
    let (_, shared, me) = state.live()?;
    let on = shared.current().as_deref() == Some("admin_init");
    if !on && shared.did_action(me, "admin_init") == 0 {
        let why = "a policy text is suggested in hs-admin, from admin_init on";
        return Err(SdkError::Denied(why.into()));
    }
    shared
        .add_policy_content(name, policy)
        .map_err(SdkError::Invalid)
}

/// Takes `events` of the meta boxes: registered in `init`, or added in a
/// callback of the actions the editor's boxes are registered on.
fn record_boxes(state: &mut State, events: Vec<BoxEvent>) -> Result<(), SdkError> {
    if events.is_empty() {
        return Ok(());
    }
    if matches!(state.phase, Phase::Init) {
        let registered = &mut state.registered;
        let held = registered.meta_box_events.iter();
        let ids: std::collections::BTreeSet<&str> = held
            .chain(&events)
            .filter_map(|event| match event {
                BoxEvent::Add(added) => Some(added.id.as_str()),
                BoxEvent::Remove { .. } => None,
            })
            .collect();
        if ids.len() > MAX_META_BOXES {
            return Err(SdkError::Invalid(format!(
                "an extension adds at most {MAX_META_BOXES} meta boxes"
            )));
        }
        registered.meta_box_events.extend(events);
        return Ok(());
    }
    let (_, shared, me) = state.live()?;
    let on = shared.current().is_some_and(|hook| {
        hook.starts_with("add_meta_boxes") || hook == "do_meta_boxes" || hook == EARLY_BOXES
    });
    if !on {
        return Err(SdkError::Denied(
            "added in init, or on add_meta_boxes, add_meta_boxes_{$post_type}, do_meta_boxes or dbx_post_advanced"
                .into(),
        ));
    }
    shared.add_box_events(me, events).map_err(SdkError::Invalid)
}

/// `add_meta_box()` (SDK 0.10) for the post types of the manifest's `[admin]
/// meta_boxes`; a post type its site withheld is left out.
fn add_meta_box(
    state: &mut State,
    (id, title, callback, screens, context, priority): (
        String,
        String,
        u32,
        Vec<String>,
        String,
        String,
    ),
) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if !plain_id(&id) || CORE_BOXES.contains(&id.as_str()) || id.starts_with("tagsdiv-") {
        return invalid("a meta box has an id of letters, digits, _ and -, and none of core's");
    }
    if title.is_empty() || title.len() > MAX_TITLE {
        return invalid("a meta box has a title of at most 1024 bytes");
    }
    // `add_meta_box()`'s defaults.
    let context = if context.is_empty() {
        "advanced".into()
    } else {
        context
    };
    let priority = if priority.is_empty() {
        "default".into()
    } else {
        priority
    };
    if !["normal", "side", "advanced"].contains(&context.as_str()) {
        return invalid("a meta box's context is normal, side or advanced");
    }
    if !["high", "core", "default", "low"].contains(&priority.as_str()) {
        return invalid("a meta box's priority is high, core, default or low");
    }
    if screens.is_empty() || screens.len() > 8 || !screens.iter().all(|kind| post_type_key(kind)) {
        return invalid("a meta box is on one to eight post types");
    }
    let live = state.live().ok();
    let early = live.is_some_and(|(_, shared, _)| shared.current().as_deref() == Some(EARLY_BOXES));
    let mut events = Vec::new();
    for screen in screens {
        let added = BoxEvent::Add(MetaBox {
            id: id.clone(),
            title: title.clone(),
            callback,
            screen: screen.clone(),
            context: context.clone(),
            priority: priority.clone(),
            early,
        });
        let seen = events.contains(&added);
        if state.admit(|grants| grants.meta_box(&screen))? && !seen {
            events.push(added);
        }
    }
    record_boxes(state, events)
}

/// `remove_meta_box()` (SDK 0.10) of a box the extension added.
fn remove_meta_box(
    state: &mut State,
    (id, screens, context): (String, Vec<String>, String),
) -> Result<(), SdkError> {
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if !plain_id(&id) || !["normal", "side", "advanced"].contains(&context.as_str()) {
        return invalid("a meta box has an id and a context of normal, side or advanced");
    }
    if screens.is_empty() || screens.len() > 8 || !screens.iter().all(|kind| post_type_key(kind)) {
        return invalid("a meta box is on one to eight post types");
    }
    let events = screens
        .into_iter()
        .map(|screen| BoxEvent::Remove {
            id: id.clone(),
            screen,
            context: context.clone(),
        })
        .collect();
    record_boxes(state, events)
}

/// `WP_Screen::add_help_tab()` or `set_help_sidebar()` (SDK 0.10) in the
/// `load-{$page_hook}` of the extension's own page.
fn set_help(state: &State, tab: Option<HelpTab>, sidebar: Option<String>) -> Result<(), SdkError> {
    let (_, shared, me) = answering(state, &[LOAD])?;
    let long = tab
        .as_ref()
        .map_or(0, |tab| tab.content.len())
        .max(sidebar.as_ref().map_or(0, String::len));
    if long > MAX_HELP {
        return Err(SdkError::Invalid("help is at most 64 KiB of markup".into()));
    }
    shared.set_help(me, tab, sidebar).map_err(SdkError::Denied)
}

/// `add_help_tab()`: its `id` as `sanitize_html_class()` leaves it, and
/// none for a tab with no id or title, which PHP drops.
fn add_help_tab(
    state: &State,
    (id, title, content, priority): (String, String, String, i32),
) -> Result<(), SdkError> {
    let id = hyscribe_kses::sanitize_html_class(id.as_bytes(), b"");
    let id = String::from_utf8_lossy(&id).into_owned();
    if title.len() > MAX_TITLE {
        return Err(SdkError::Invalid(
            "a help tab's title is at most 1024 bytes".into(),
        ));
    }
    // PHP's `! $args['id']` is also true of "0".
    if id.is_empty() || id == "0" || title.is_empty() || title == "0" {
        return answering(state, &[LOAD]).map(drop);
    }
    let tab = HelpTab {
        id,
        title,
        content,
        priority,
    };
    set_help(state, Some(tab), None)
}

/// `WP_Admin_Bar::add_node()` (SDK 0.9) of an item the manifest grants.
fn add_bar_node(
    state: &mut State,
    (id, parent, title, href, capability, screens, priority): (
        String,
        String,
        String,
        String,
        String,
        String,
        i32,
    ),
) -> Result<(), SdkError> {
    if !state.admit(|grants| grants.bar_node(&id))? {
        return state.dropped();
    }
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    if !plain_id(&id) || !(parent.is_empty() || plain_id(&parent)) {
        return invalid("an item's id and parent are letters, digits, _ and -");
    }
    if title.len() > MAX_TITLE || href.len() > MAX_HREF {
        return invalid("an item's title is at most 1024 bytes and its link 2048");
    }
    if !["front", "admin", "both"].contains(&screens.as_str()) {
        return invalid("an item shows on front, admin or both");
    }
    if !(0..=10_000).contains(&priority) {
        return invalid("an item's priority is 0 to 10000");
    }
    let registered = state.registering()?;
    if registered.bar_nodes.iter().any(|added| added.id == id) {
        return Err(SdkError::Invalid(format!("item {id} is added")));
    }
    if registered.bar_nodes.len() >= MAX_BAR_NODES {
        return invalid("an extension adds at most 32 admin bar items");
    }
    registered.bar_nodes.push(BarNode {
        id,
        parent,
        title,
        href,
        capability,
        screens,
        priority,
        class: String::new(),
    });
    Ok(())
}

/// `add_node()`'s `meta` `class` (SDK 0.10) of an item the extension added.
fn set_bar_node_class(state: &mut State, (id, class): (String, String)) -> Result<(), SdkError> {
    within(MAX_NAME, "an item's class", &[&class])?;
    if !state.admit(|grants| grants.bar_node(&id))? {
        return state.dropped();
    }
    let mut nodes = state.registering()?.bar_nodes.iter_mut();
    let Some(node) = nodes.find(|added| added.id == id) else {
        return Err(SdkError::Invalid(format!("item {id} is not added")));
    };
    node.class = class;
    Ok(())
}

/// The Settings page of the extension's own settings, or a core screen of
/// `[admin] core_settings`, where the section or field is dropped quietly
/// when the site withheld it: `true` when it is the extension's to add.
fn settings_page(state: &State, page: &str) -> Result<bool, SdkError> {
    if CORE_SETTINGS_SCREENS.contains(&page) {
        return state.admit(|grants| grants.core_setting(page));
    }
    own_settings(page, "settings page").map(|()| true)
}

/// A name of the extension's own settings: not empty, and none of core's.
fn own_settings(name: &str, what: &str) -> Result<(), SdkError> {
    if name.is_empty() || CORE_SETTINGS.contains(&name) {
        Err(SdkError::Invalid(format!(
            "{name} is not a {what} of its own"
        )))
    } else {
        Ok(())
    }
}

/// The arguments of `register_setting()` the host reads. `show_in_rest` is
/// true or false, or the name and the schema it has there.
fn setting_args(args: &Value) -> Result<(), &'static str> {
    let named = |args: &Value, names: &[&str]| {
        let known = |(key, _): &(Key, Value)| {
            let key = key.to_php_string();
            names.iter().any(|name| name.as_bytes() == key)
        };
        args.as_array().is_some_and(|args| args.iter().all(known))
    };
    let known = ["type", "label", "description", "default", "show_in_rest"];
    if !named(args, &known) {
        return Err(
            "a setting's arguments are its type, label, description, default and show_in_rest",
        );
    }
    let rest = match args.get_str("show_in_rest") {
        None | Some(Value::Bool(_)) => return Ok(()),
        Some(rest) => rest,
    };
    let name = match rest.get_str("name") {
        None => true,
        Some(Value::String(name)) => {
            let plain = |b: &u8| b.is_ascii_alphanumeric() || b"_-".contains(b);
            (1..=64).contains(&name.len()) && name.iter().all(plain)
        }
        Some(_) => false,
    };
    let schema = rest.get_str("schema");
    if named(rest, &["name", "schema"])
        && name
        && schema.is_none_or(|schema| schema.as_array().is_some())
    {
        return Ok(());
    }
    Err("a setting's show_in_rest is true, false, or a name and a schema")
}

fn register_setting(
    state: &mut State,
    (group, option, args, sanitize): (String, String, String, Option<u32>),
) -> Result<(), SdkError> {
    within(MAX_NAME, "a setting's group and option", &[&group, &option])?;
    within(MAX_ARGS, "a setting's arguments", &[&args])?;
    if !state.admit(|grants| grants.option(&option))? {
        return state.dropped();
    }
    own_settings(&group, "settings group")?;
    let args = json(&args)?;
    setting_args(&args).map_err(|why| SdkError::Invalid(why.into()))?;
    room(
        state,
        &always,
        |r| r.settings.len(),
        MAX_SETTINGS,
        "settings",
    )?;
    let hooked = |_: &Registrations| sanitize.is_some();
    let registered = room(state, &hooked, |r| r.hooks.len(), MAX_HOOKS, "hooks")?;
    let hook = format!("sanitize_option_{option}");
    registered.hooks.extend(sanitize.map(|callback| Hook {
        hook,
        action: false,
        callback,
        priority: 10,
        accepted_args: 1,
    }));
    registered.settings.push(Setting {
        group,
        option,
        args,
    });
    Ok(())
}

fn add_section(
    state: &mut State,
    (id, title, callback, page): (String, String, Option<u32>, String),
) -> Result<(), SdkError> {
    within(MAX_NAME, "a section's id and page", &[&id, &page])?;
    within(MAX_TEXT, "a section's title", &[&title])?;
    if !settings_page(state, &page)? {
        return state.dropped();
    }
    let section = Section {
        id,
        title,
        callback,
        page,
    };
    let new = |r: &Registrations| {
        !r.sections
            .iter()
            .any(|added| added.page == section.page && added.id == section.id)
    };
    let sections = &mut room(
        state,
        &new,
        |r| r.sections.len(),
        MAX_SECTIONS,
        "settings sections",
    )?
    .sections;
    // Added again, it takes its first place, as PHP's array key does.
    match sections
        .iter_mut()
        .find(|added| added.page == section.page && added.id == section.id)
    {
        Some(added) => *added = section,
        None => sections.push(section),
    }
    Ok(())
}

fn add_field(
    state: &mut State,
    (id, title, callback, page, section, args): (String, String, u32, String, String, String),
) -> Result<(), SdkError> {
    within(
        MAX_NAME,
        "a field's id, page and section",
        &[&id, &page, &section],
    )?;
    within(MAX_TEXT, "a field's title", &[&title])?;
    within(MAX_ARGS, "a field's arguments", &[&args])?;
    if !settings_page(state, &page)? {
        return state.dropped();
    }
    let decoded = json(&args)?;
    let entries = decoded.as_array().ok_or(SdkError::Invalid(
        "a field's arguments are an object".into(),
    ))?;
    // `! empty( $field['args'][ $key ] )`.
    let given = |key| {
        lookup(entries, key)
            .filter(|value| !value.is_empty())
            .map(Value::to_php_string)
    };
    let field = Field {
        label_for: given("label_for"),
        class: given("class"),
        id,
        title,
        callback,
        page,
        section,
        args,
    };
    let new = |r: &Registrations| {
        !r.fields.iter().any(|added| {
            (&added.page, &added.section, &added.id) == (&field.page, &field.section, &field.id)
        })
    };
    let fields = &mut room(
        state,
        &new,
        |r| r.fields.len(),
        MAX_FIELDS,
        "settings fields",
    )?
    .fields;
    match fields.iter_mut().find(|added| {
        (&added.page, &added.section, &added.id) == (&field.page, &field.section, &field.id)
    }) {
        Some(added) => *added = field,
        None => fields.push(field),
    }
    Ok(())
}

/// `settings_fields( $group )` of a group the extension registered: the
/// nonce of another's group is not its to print.
fn settings_fields(state: &State, group: &str) -> Result<Vec<u8>, SdkError> {
    let (site, shared, me) = state.live()?;
    let extension = shared.extensions.list.get(me);
    if !extension.is_some_and(|extension| extension.settings().iter().any(|s| s.group == group)) {
        return Err(SdkError::Invalid(format!(
            "{group} is not a settings group of its own"
        )));
    }
    site.settings_fields(group).map_err(failed)
}

/// `do_settings_sections( $page )` of the extension's own sections: the
/// markup PHP prints, and its callbacks to run where PHP calls them.
fn sections(state: &State, page: &str) -> Vec<Piece> {
    let live = state.live().ok();
    let found = live.as_ref().and_then(|(_, shared, me)| {
        let extension = shared.extensions.list.get(*me);
        extension.map(|extension| (shared, &extension.registered))
    });
    match found {
        Some((shared, registered)) => section_pieces(shared, registered, page),
        None => Vec::new(),
    }
}

/// `do_settings_sections( $page )` over what `registered` holds.
pub(crate) fn section_pieces(
    shared: &Shared,
    registered: &Registrations,
    page: &str,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for section in registered
        .sections
        .iter()
        .filter(|section| section.page == page)
    {
        // `if ( $section['title'] )`.
        if !Value::String(section.title.clone().into_bytes()).is_empty() {
            let unique = shared.unique_id(&format!("wp-settings-section-{}-", section.id));
            let markup = format!(
                "<h2 id=\"{}\">{}</h2>\n",
                esc_attr(unique.as_bytes()),
                section.title
            );
            pieces.push(Piece::Markup(markup.into_bytes()));
        }
        if let Some(callback) = section.callback {
            let entries = [("id", &section.id), ("title", &section.title)];
            let entries = entries.map(|(key, value)| {
                let key = Key::String(key.as_bytes().to_vec());
                (key, Value::String(value.as_bytes().to_vec()))
            });
            let json = json_encode(&Value::Array(entries.to_vec())).unwrap_or_default();
            pieces.push(Piece::Call((
                callback,
                String::from_utf8_lossy(&json).into_owned(),
            )));
        }
        let rows = field_rows(registered, page, &section.id);
        if rows.is_empty() {
            continue;
        }
        pieces.push(Piece::Markup(
            b"<table class=\"form-table\" role=\"presentation\">".to_vec(),
        ));
        pieces.extend(rows);
        pieces.push(Piece::Markup(b"</table>".to_vec()));
    }
    pieces
}

/// `do_settings_fields( $page, $section )` over what `registered` holds: a
/// row for each field, in the order added.
pub(crate) fn field_rows(registered: &Registrations, page: &str, section: &str) -> Vec<Piece> {
    let fields = registered.fields.iter();
    let mut pieces = Vec::new();
    for field in fields.filter(|field| field.page == page && field.section == section) {
        let class = field.class.as_deref().map_or_else(String::new, |class| {
            format!(" class=\"{}\"", esc_attr(class))
        });
        let title = match &field.label_for {
            Some(label) => {
                format!("<label for=\"{}\">{}</label>", esc_attr(label), field.title)
            }
            None => field.title.clone(),
        };
        let row = format!("<tr{class}><th scope=\"row\">{title}</th><td>");
        pieces.push(Piece::Markup(row.into_bytes()));
        pieces.push(Piece::Call((field.callback, field.args.clone())));
        pieces.push(Piece::Markup(b"</td></tr>".to_vec()));
    }
    pieces
}

/// An asset helper of SDK 0.8 on the request's site.
fn asset_call(state: &State, call: AssetCall) -> Result<Value, SdkError> {
    match &call {
        AssetCall::Localize(handle, name, l10n) => asset_code(state, &[handle, name, l10n]),
        AssetCall::Dequeue(_, handle) | AssetCall::Deregister(_, handle) => {
            asset_code(state, &[handle])
        }
        AssetCall::Is(_, handle, status) => asset_code(state, &[handle, status]),
    }?;
    state.site()?.asset_call(&call).map_err(failed)
}

/// `wp_localize_script()` of a JSON object `l10n`, an object `object_name`
/// a JavaScript name: letters, digits, `_` and `$`, not starting with a digit.
fn localize(state: &State, handle: String, name: String, l10n: &str) -> Result<Value, SdkError> {
    let starts = name.chars().next().is_some_and(|c| !c.is_ascii_digit());
    let named = name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$');
    if !(starts && named) {
        return Err(SdkError::Invalid(format!(
            "{name} is not a JavaScript name"
        )));
    }
    let Value::Array(_) = json(l10n)? else {
        return Err(SdkError::Invalid("$l10n is a JSON object or array".into()));
    };
    own_script(state, AssetKind::Script)?;
    asset_call(state, AssetCall::Localize(handle, name, l10n.to_string()))
}

/// The names of `$_SERVER` the host serves.
const SERVER: [&str; 10] = [
    "REQUEST_URI",
    "REQUEST_METHOD",
    "REMOTE_ADDR",
    "HTTP_USER_AGENT",
    "HTTP_REFERER",
    "HTTP_ACCEPT",
    "HTTP_ACCEPT_LANGUAGE",
    "SERVER_NAME",
    "HTTP_HOST",
    "HTTPS",
];

/// Those of them that are the client's, not the site's: what the answer
/// then depends on is the visitor's, so no page cache shares it.
const CLIENT: [&str; 5] = [
    "REMOTE_ADDR",
    "HTTP_USER_AGENT",
    "HTTP_REFERER",
    "HTTP_ACCEPT",
    "HTTP_ACCEPT_LANGUAGE",
];

/// `$_SERVER[ $name ]`: none when it is not set. The client's address, user
/// agent and referer are personal data: `[request] client` grants them, and
/// the site's host and `HTTPS` with them; `REQUEST_URI` (SDK 0.8) needs none.
fn server(state: &State, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
    let (site, shared, _) = state.live()?;
    if !SERVER.contains(&name) {
        return Err(SdkError::Invalid(format!(
            "$_SERVER['{name}'] is not served"
        )));
    }
    if name != "REQUEST_URI" {
        state.grants.client().map_err(denied)?;
    }
    if CLIENT.contains(&name) {
        shared.personal();
    }
    let superglobals = match name {
        "REQUEST_URI" => site.superglobals_alike(),
        _ => site.superglobals(),
    };
    let set = superglobals.server.iter().find(|(key, _)| key == name);
    Ok(set.map(|(_, value)| value.clone()))
}

/// A superglobal array the `superglobals` interface answers as JSON.
#[derive(Clone, Copy)]
enum Global {
    Get,
    Post,
    Request,
    Files,
}

/// `$_GET`, `$_POST`, `$_REQUEST` or `$_FILES` as JSON.
fn superglobal(state: &State, global: Global) -> Result<String, SdkError> {
    let (site, shared, _) = state.live()?;
    let superglobals = match global {
        Global::Post | Global::Files => site.superglobals_alike(),
        Global::Get | Global::Request => site.superglobals(),
    };
    // A save of the meta box fields reaches the extensions with boxes there.
    let saving = shared.saving_boxes();
    let reads = |kind: &String| state.grants.meta_box(kind).is_ok();
    let empty = Value::Array(Vec::new());
    let value = match global {
        Global::Get => &superglobals.get,
        Global::Post => &superglobals.post,
        Global::Request => &superglobals.request,
        Global::Files => &superglobals.files,
    };
    let withheld = saving.is_some_and(|kind| !reads(&kind));
    let value = if withheld { &empty } else { value };
    let why = |why| match why {
        Uncrossed::Unencodable => "not UTF-8, which cannot cross".into(),
        Uncrossed::TooLarge => format!("the request's data is {TOO_LARGE}"),
    };
    let crossing = lower_within(value, state.room);
    crossing
        .map(|(crossing, _)| crossing.into_json())
        .map_err(|e| SdkError::Failed(why(e)))
}

/// The bytes of the request's file `name`: none for a file it did not send,
/// or one larger than the extension has room for.
fn uploaded(state: &State, name: &str) -> Option<Vec<u8>> {
    let bytes = state.site().ok()?.uploaded(name)?;
    (bytes.len() <= state.room / TEXT).then_some(bytes)
}

/// `$_COOKIE[ $name ]` of a cookie the manifest names (SDK 0.8): none when
/// it is not set.
fn cookie(state: &State, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
    let (site, shared, _) = state.live()?;
    state.grants.cookie(name).map_err(denied)?;
    shared.personal();
    let superglobals = site.superglobals();
    let set = superglobals
        .cookies
        .iter()
        .find(|(key, _)| key == name.as_bytes());
    Ok(set.map(|(_, value)| value.clone()))
}

/// `$_SERVER`'s `HTTP_*` of the request header `name` in a REST request
/// (SDK 0.9), one the manifest names, or `Range` in any request under
/// `[headers] range` (SDK 0.10): none when it is not sent.
fn request_header(state: &State, name: &str) -> Result<Option<Vec<u8>>, SdkError> {
    let (site, shared, _) = state.live()?;
    let superglobals = site.superglobals();
    if state.grants.range && name.eq_ignore_ascii_case("range") {
        shared.personal();
        return Ok(superglobals.range.clone());
    }
    state.grants.read_header(name).map_err(denied)?;
    let why = "request headers are read in REST requests only";
    let headers = superglobals.headers.as_ref();
    let headers = headers.ok_or(SdkError::Denied(why.into()))?;
    shared.personal();
    let mut sent = headers.iter();
    let sent = sent.find(|(key, _)| key.eq_ignore_ascii_case(name));
    Ok(sent.map(|(_, value)| value.clone()))
}

/// The request whose answer the extension's cookies and headers go with.
fn sending(state: &State) -> Result<(Arc<Shared>, usize), SdkError> {
    let (site, shared, me) = state.live()?;
    if site.answers() {
        Ok((shared, me))
    } else {
        Err(SdkError::Denied("no answer is sent from here".into()))
    }
}

/// `setcookie( $name, $value, $expires )` on the site's path (SDK 0.9).
fn set_cookie(
    state: &State,
    (name, value, expires): (String, Vec<u8>, i64),
) -> Result<(), SdkError> {
    let (shared, me) = sending(state)?;
    let scripts = state.grants.set_cookie(&name).map_err(denied)?;
    // PHP's: a year of more than four digits is no cookie date.
    if !(0..253_402_300_800).contains(&expires) {
        return Err(SdkError::Invalid("a time from 0 to the year 9999".into()));
    }
    let cookie = Cookie {
        name,
        value,
        expires,
        scripts,
    };
    shared.set_cookie(me, cookie).map_err(SdkError::Invalid)
}

/// `header( "$name: $value" )` of a header the manifest names (SDK 0.9).
fn send_header(state: &State, name: &str, value: &str) -> Result<(), SdkError> {
    let (shared, me) = sending(state)?;
    if !state.grants.sends(name) {
        let why = format!("header {name:?} is not in the manifest's [headers] send");
        return Err(denied(why));
    }
    shared.send(me, name, value).map_err(SdkError::Invalid)
}

/// `nocache_headers()` (SDK 0.9), which needs no grant: it only keeps the
/// answer out of caches.
fn nocache_headers(state: &State) -> Result<(), SdkError> {
    let (shared, me) = sending(state)?;
    shared.nocache(me).map_err(SdkError::Invalid)
}

/// Defines a host function timed as the host's: `dynamic` times its own,
/// `func_guard` refuses writes and HTTP during post-commit grace, and
/// `func_commit` also grants that grace after an auto-committing write.
macro_rules! define {
    ($instance:expr, func_wrap, $func:literal, $body:expr) => {
        $instance.func_wrap($func, timed($body))
    };
    ($instance:expr, func_guard, $func:literal, $body:expr) => {
        $instance.func_wrap($func, guarded($body))
    };
    ($instance:expr, func_commit, $func:literal, $body:expr) => {
        $instance.func_wrap($func, committing($body))
    };
    ($instance:expr, func_new, $func:literal, $body:expr) => {
        $instance.func_new($func, $body)
    };
}

/// The SDK versions linked: each minor version only adds interfaces, so
/// an interface of 0.1 is linked under both names (ADR 0022).
const VERSIONS: [&str; 10] = [
    "0.1.0", "0.2.0", "0.3.0", "0.4.0", "0.5.0", "0.6.0", "0.7.0", "0.8.0", "0.9.0", "0.10.0",
];

/// Defines one interface's functions under each version from `since` on,
/// each a closure of the store and its arguments, without an error path
/// that defining them never takes.
macro_rules! interface {
    ($linker:expr, $name:literal, $since:literal, { $($method:ident $func:literal => $body:expr),* $(,)? }) => {
        VERSIONS.iter().skip($since).try_for_each(|version| {
            $linker
                .instance(&format!("hyscribe:sdk/{}@{version}", $name))
                .and_then(|mut instance| {
                    let defined = [$(define!(instance, $method, $func, $body)),*];
                    defined.into_iter().collect::<wasmtime::Result<()>>()
                })
        })
    };
}

/// Links the SDK's interfaces, and nothing else: no WASI.
pub(crate) fn link(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    let defined = [
        interface!(linker, "hooks", 0, {
            func_wrap "add" => |mut cx: Cx<'_>, args| answer(add(cx.data_mut(), args)),
            func_wrap "remove" => |mut cx: Cx<'_>, args| Ok((remove(cx.data_mut(), args),)),
            func_wrap "chain" => |mut cx: Cx<'_>, (hook,): (String,)| answer(chain(cx.data_mut(), hook)),
            func_wrap "remove-core" => |cx: Cx<'_>, args| answer(core_filter(cx.data(), args, true)),
            func_wrap "restore-core" => |cx: Cx<'_>, args| answer(core_filter(cx.data(), args, false)),
            func_wrap "run-step" => |cx: Cx<'_>, args| answer(run_step(cx.data(), args, Fired::Step)),
            func_wrap "current" => |cx: Cx<'_>, (): ()| {
                Ok((cx.data().live().ok().and_then(|(_, shared, _)| shared.current()),))
            },
            func_wrap "did-action" => |cx: Cx<'_>, (hook,): (String,)| {
                Ok((cx.data().live().map_or(0, |(_, shared, me)| shared.did_action(me, &hook)),))
            },
        }),
        interface!(linker, "hooks", 9, {
            func_wrap "print-step" => |cx: Cx<'_>, args| answer(run_step(cx.data(), args, Fired::PrintStep)),
        }),
        interface!(linker, "options", 0, {
            func_wrap "get" => |mut cx: Cx<'_>, (name,): (String,)| answer(get_option(cx.data_mut(), &name)),
            func_commit "update" => |cx: Cx<'_>, args| answer(set_option(cx.data(), args, false)),
            func_commit "add" => |cx: Cx<'_>, args| answer(set_option(cx.data(), args, true)),
            func_commit "delete" => |cx: Cx<'_>, (name,): (String,)| answer(delete_option(cx.data(), &name)),
        }),
        interface!(linker, "meta", 0, {
            func_wrap "get" => |cx: Cx<'_>, args| answer(get_meta(cx.data(), args)),
            func_commit "add" => |cx: Cx<'_>, args| answer(add_meta(cx.data(), args)),
            func_commit "update" => |cx: Cx<'_>, args| answer(update_meta(cx.data(), args)),
            func_commit "delete" => |cx: Cx<'_>, args| answer(delete_meta(cx.data(), args)),
            func_wrap "register" => |mut cx: Cx<'_>, args| answer(register_meta(cx.data_mut(), args)),
        }),
        interface!(linker, "content", 0, {
            func_wrap "register-post-type" => |mut cx: Cx<'_>, args| answer(register_post_type(cx.data_mut(), args)),
            func_wrap "register-taxonomy" => |mut cx: Cx<'_>, args| answer(register_taxonomy(cx.data_mut(), args)),
            func_wrap "register-post-status" => |mut cx: Cx<'_>, args| answer(register_post_status(cx.data_mut(), args)),
        }),
        interface!(linker, "query", 0, {
            func_new "posts" => dynamic(|state, params| {
                result_val(query(state, &text(params.first())).map(|found| Some(found_val(found))))
            }),
            func_new "get-post" => dynamic(|state, params| {
                let post = get_post(state, id(params.first()));
                result_val(post.map(|post| Some(Val::Option(post.map(|post| Box::new(post_val(post)))))))
            }),
        }),
        interface!(linker, "rest", 0, {
            func_new "register" => dynamic(|state, params| {
                result_val(register_route(state, route_in(params)).map(|()| None))
            }),
        }),
        interface!(linker, "rest-routes", 8, {
            func_new "register" => dynamic(|state, params| {
                result_val(register_route(state, route_options_in(params)).map(|()| None))
            }),
        }),
        interface!(linker, "privacy", 9, {
            func_wrap "add-policy-content" => |cx: Cx<'_>, args| answer(add_policy_content(cx.data(), args)),
        }),
        interface!(linker, "own-tables", 9, {
            func_commit "alter" => |mut cx: Cx<'_>, (sql,): (String,)| answer(alter_table(cx.data_mut(), &sql)),
        }),
        interface!(linker, "current-screen", 9, {
            func_new "get" => dynamic(|state, _| {
                let screen = state.live().ok().and_then(|(_, shared, _)| shared.screen());
                Val::Option(screen.map(|screen| Box::new(screen_val(screen))))
            }),
        }),
        interface!(linker, "shortcodes", 0, {
            func_wrap "add" => |mut cx: Cx<'_>, args| answer(add_shortcode(cx.data_mut(), args)),
            func_wrap "remove" => |mut cx: Cx<'_>, (tag,): (String,)| Ok((remove_shortcode(cx.data_mut(), tag),)),
        }),
        interface!(linker, "blocks", 0, {
            func_wrap "register" => |mut cx: Cx<'_>, args| answer(register_block(cx.data_mut(), args, false)),
        }),
        interface!(linker, "blocks", 9, {
            func_wrap "register-skipping-inner" => |mut cx: Cx<'_>, (path, render): (String, u32)| {
                answer(register_block(cx.data_mut(), (path, Some(render)), true))
            },
            func_wrap "compose-html" => |cx: Cx<'_>, args| answer(compose_html(cx.data(), args)),
            func_wrap "compose-inner" => |cx: Cx<'_>, args| answer(compose_inner(cx.data(), args)),
            func_wrap "do-blocks" => |mut cx: Cx<'_>, (text,): (Vec<u8>,)| {
                do_blocks(cx.data_mut(), text)
                    .and_then(|html| answer(html.map(|html| html.to_php_string())))
            },
            func_wrap "compose-blocks" => |cx: Cx<'_>, args| answer(compose_blocks(cx.data(), args)),
        }),
        interface!(linker, "assets", 0, {
            func_new "register" => dynamic(|state, params| {
                result_val(register_asset(state, asset(params)).map(|()| None))
            }),
            func_wrap "enqueue" => |cx: Cx<'_>, (kind, handle): (AssetKind, String)| {
                let site = asset_site(cx.data(), &[&handle]);
                answer(site.and_then(|site| site.enqueue(kind, &handle).map_err(failed)))
            },
            func_wrap "add-inline" => |cx: Cx<'_>, (kind, handle, data, before): (AssetKind, String, String, bool)| {
                let owned = own_script(cx.data(), kind);
                let site = owned.and_then(|()| asset_site(cx.data(), &[&handle, &data]));
                answer(site.and_then(|site| site.add_inline(kind, &handle, &data, before).map_err(failed)))
            },
        }),
        interface!(linker, "assets", 5, {
            func_wrap "add-data" => |cx: Cx<'_>, (kind, handle, key, value): (AssetKind, String, String, String)| {
                let site = asset_site(cx.data(), &[&handle, &key, &value]);
                answer(site.and_then(|site| site.add_asset_data(kind, &handle, (&key, &value)).map_err(failed)))
            },
            func_wrap "set-script-translations" => |cx: Cx<'_>, (handle, domain, path): (String, String, Option<String>)| {
                let owned = own_script(cx.data(), AssetKind::Script);
                let site = owned.and_then(|()| asset_site(cx.data(), &[&handle]));
                answer(site.and_then(|site| site.set_script_translations(&handle, &domain, path.as_deref()).map_err(failed)))
            },
        }),
        interface!(linker, "assets", 7, {
            func_wrap "localize" => |cx: Cx<'_>, (handle, name, l10n): (String, String, String)| {
                answer(localize(cx.data(), handle, name, &l10n).map(|done| done == Value::Bool(true)))
            },
            func_wrap "dequeue" => |cx: Cx<'_>, (kind, handle): (AssetKind, String)| {
                answer(asset_call(cx.data(), AssetCall::Dequeue(kind, handle)).map(drop))
            },
            func_wrap "deregister" => |cx: Cx<'_>, (kind, handle): (AssetKind, String)| {
                answer(asset_call(cx.data(), AssetCall::Deregister(kind, handle)).map(drop))
            },
            func_wrap "is" => |cx: Cx<'_>, (kind, handle, status): (AssetKind, String, String)| {
                answer(asset_call(cx.data(), AssetCall::Is(kind, handle, status)).map(|is| is == Value::Bool(true)))
            },
        }),
        interface!(linker, "assets", 8, {
            func_wrap "register-module" => |cx: Cx<'_>, args| answer(register_module(cx.data(), args)),
            func_wrap "enqueue-module" => |cx: Cx<'_>, (id,): (String,)| {
                let site = asset_site(cx.data(), &[&id]);
                answer(site.and_then(|site| site.enqueue_script_module(&id).map_err(failed)))
            },
        }),
        interface!(linker, "interactivity", 8, {
            func_wrap "state" => |cx: Cx<'_>, args| answer(interactivity(cx.data(), Store::State, args)),
            func_wrap "config" => |cx: Cx<'_>, args| answer(interactivity(cx.data(), Store::Config, args)),
            func_wrap "derive" => |cx: Cx<'_>, args| answer(derive(cx.data(), args)),
        }),
        interface!(linker, "block-patterns", 9, {
            func_wrap "register" => |cx: Cx<'_>, (name, args): (String, String)| {
                answer(pattern(cx.data(), name, &args, ThemeCall::BlockPattern))
            },
            func_wrap "unregister" => |cx: Cx<'_>, (name,): (String,)| {
                answer(unregister_pattern(cx.data(), name, false))
            },
            func_wrap "register-category" => |cx: Cx<'_>, (name, args): (String, String)| {
                answer(pattern(cx.data(), name, &args, ThemeCall::PatternCategory))
            },
            func_wrap "unregister-category" => |cx: Cx<'_>, (name,): (String,)| {
                answer(unregister_pattern(cx.data(), name, true))
            },
        }),
        interface!(linker, "cron", 0, {
            func_commit "schedule" => |cx: Cx<'_>, args| answer(schedule(cx.data(), args)),
            func_commit "unschedule" => |cx: Cx<'_>, args| answer(unschedule(cx.data(), args)),
            func_wrap "next" => |cx: Cx<'_>, args| Ok((next_scheduled(cx.data(), args),)),
            func_wrap "schedules" => |cx: Cx<'_>, (): ()| Ok((schedules(cx.data()),)),
        }),
        interface!(linker, "mail", 0, {
            func_new "send" => dynamic(|state, params| {
                result_val(send(state, &message(params)).map(|sent| Some(Val::Bool(sent))))
            }),
        }),
        interface!(linker, "auth", 0, {
            func_wrap "current-user" => |cx: Cx<'_>, (): ()| Ok((cx.data().site().map_or(0, |site| site.current_user()),)),
            func_wrap "user-can" => |cx: Cx<'_>, args| Ok((user_can(cx.data(), args),)),
            func_wrap "create-nonce" => |cx: Cx<'_>, (action,): (String,)| {
                Ok((created(cx.data(), &action),))
            },
            func_wrap "verify-nonce" => |cx: Cx<'_>, (nonce, action): (String, String)| {
                Ok((verified(cx.data(), &nonce, &action),))
            },
        }),
        interface!(linker, "auth", 7, {
            func_wrap "map-meta-cap" => |mut cx: Cx<'_>, args| answer(map_meta_cap(cx.data_mut(), args)),
        }),
        interface!(linker, "auth", 8, {
            func_wrap "set-guest-nonce-subject" => |mut cx: Cx<'_>, (subject,): (String,)| {
                answer(set_guest_nonce_subject(cx.data_mut(), subject))
            },
        }),
        interface!(linker, "i18n", 0, {
            func_wrap "translate" => |cx: Cx<'_>, args| Ok((translate(cx.data(), args),)),
            func_wrap "translate-plural" => |cx: Cx<'_>, args| Ok((translate_plural(cx.data(), args),)),
        }),
        interface!(linker, "transients", 1, {
            func_wrap "get" => |mut cx: Cx<'_>, args| answer(get_transient(cx.data_mut(), args)),
            func_commit "set" => |cx: Cx<'_>, args| answer(set_transient(cx.data(), args)),
            func_commit "delete" => |cx: Cx<'_>, args| answer(delete_transient(cx.data(), args)),
        }),
        interface!(linker, "http", 1, {
            func_guard "send" => |cx: Cx<'_>, args| answer(request(cx.data(), args)),
            func_wrap "host-approved" => |cx: Cx<'_>, (url,): (String,)| {
                Ok((url_host(&url).is_some_and(|host| cx.data().grants.host(&host)),))
            },
            func_wrap "host-pending" => |cx: Cx<'_>, (url,): (String,)| {
                Ok((host_pending(cx.data(), &url),))
            },
        }),
        interface!(linker, "roles", 1, {
            func_wrap "get" => |cx: Cx<'_>, (role,): (String,)| answer(get_role(cx.data(), &role)),
            func_commit "add" => |cx: Cx<'_>, args| answer(add_role(cx.data(), args)),
            func_commit "remove" => |cx: Cx<'_>, (role,): (String,)| answer(remove_role(cx.data(), &role)),
            func_commit "add-cap" => |cx: Cx<'_>, (role, cap, grant): (String, String, bool)| {
                answer(role_cap(cx.data(), &role, &cap, Some(grant)))
            },
            func_commit "remove-cap" => |cx: Cx<'_>, (role, cap): (String, String)| {
                answer(role_cap(cx.data(), &role, &cap, None))
            },
        }),
        interface!(linker, "roles", 7, {
            func_commit "add-from" => |cx: Cx<'_>, args| answer(add_role_from(cx.data(), args)),
            func_commit "sync" => |cx: Cx<'_>, args| answer(sync_role(cx.data(), args)),
        }),
        interface!(linker, "roles", 8, {
            func_wrap "editable" => |cx: Cx<'_>, (): ()| answer(editable_roles(cx.data())),
        }),
        interface!(linker, "admin", 3, {
            func_new "add-page" => dynamic(|state, params| {
                result_val(add_page(state, admin_page(params)).map(|()| None))
            }),
            func_wrap "register-setting" => |mut cx: Cx<'_>, args| answer(register_setting(cx.data_mut(), args)),
            func_wrap "add-section" => |mut cx: Cx<'_>, args| answer(add_section(cx.data_mut(), args)),
            func_wrap "add-field" => |mut cx: Cx<'_>, args| answer(add_field(cx.data_mut(), args)),
            func_wrap "sections" => |cx: Cx<'_>, (page,): (String,)| Ok((sections(cx.data(), &page),)),
            func_wrap "settings-fields" => |cx: Cx<'_>, (group,): (String,)| answer(settings_fields(cx.data(), &group)),
        }),
        interface!(linker, "admin", 8, {
            func_wrap "add-dashboard-widget" => |mut cx: Cx<'_>, args| answer(add_dashboard_widget(cx.data_mut(), args)),
            func_wrap "add-bar-node" => |mut cx: Cx<'_>, args| answer(add_bar_node(cx.data_mut(), args)),
        }),
        interface!(linker, "admin", 7, {
            func_wrap "wp-die" => |cx: Cx<'_>, args| answer(wp_die(cx.data(), args)),
        }),
        interface!(linker, "admin", 9, {
            func_new "add-page-at" => dynamic(|state, params| {
                result_val(add_page_at(state, params).map(|()| None))
            }),
            func_wrap "remove-submenu-page" => |mut cx: Cx<'_>, args| answer(remove_submenu_page(cx.data_mut(), args)),
            func_wrap "add-meta-box" => |mut cx: Cx<'_>, args| answer(add_meta_box(cx.data_mut(), args)),
            func_wrap "remove-meta-box" => |mut cx: Cx<'_>, args| answer(remove_meta_box(cx.data_mut(), args)),
            func_wrap "add-help-tab" => |cx: Cx<'_>, args| answer(add_help_tab(cx.data(), args)),
            func_wrap "set-bar-node-class" => |mut cx: Cx<'_>, args| answer(set_bar_node_class(cx.data_mut(), args)),
            func_wrap "set-help-sidebar" => |cx: Cx<'_>, (content,): (String,)| {
                answer(set_help(cx.data(), None, Some(content)))
            },
        }),
        interface!(linker, "admin", 8, {
            func_wrap "add-settings-error" => |cx: Cx<'_>, args| answer(add_settings_error(cx.data(), args)),
            func_wrap "get-settings-errors" => |cx: Cx<'_>, (setting,): (String,)| Ok((get_settings_errors(cx.data(), &setting),)),
            func_wrap "settings-errors" => |cx: Cx<'_>, (setting,): (String,)| Ok((settings_errors(cx.data(), &setting),)),
            func_wrap "enqueue-media" => |cx: Cx<'_>, (post,): (Option<u64>,)| answer(enqueue_media(cx.data(), post)),
        }),
        interface!(linker, "rewrite", 5, {
            func_wrap "add-rule" => |mut cx: Cx<'_>, args| answer(add_rule(cx.data_mut(), args)),
            func_wrap "add-query-var" => |mut cx: Cx<'_>, (name,): (String,)| answer(add_query_var(cx.data_mut(), name)),
            func_wrap "query-var" => |cx: Cx<'_>, (name,): (String,)| {
                Ok((cx.data().live().ok().and_then(|(_, shared, _)| shared.query_var(&name)),))
            },
            func_wrap "respond" => |cx: Cx<'_>, args| answer(respond(cx.data(), args)),
            func_wrap "redirect" => |cx: Cx<'_>, args| answer(redirect(cx.data(), args)),
            func_wrap "set-404" => not_found,
            func_wrap "set-not-found" => not_found,
        }),
        interface!(linker, "rewrite", 8, {
            func_wrap "add-endpoint" => |mut cx: Cx<'_>, args| answer(add_endpoint(cx.data_mut(), args)),
            func_wrap "add-tag" => |mut cx: Cx<'_>, args| answer(add_tag(cx.data_mut(), args)),
        }),
        interface!(linker, "rewrite", 9, {
            func_wrap "redirect-approved" => |cx: Cx<'_>, (url,): (String,)| {
                Ok((cx.data().grants.redirects_to(&url),))
            },
        }),
        interface!(linker, "context", 5, {
            func_wrap "conditional" => |cx: Cx<'_>, (name, args): (String, Vec<Lifted>)| answer(context_is(cx.data(), name, args)),
            func_wrap "get" => |mut cx: Cx<'_>, (name, args): (String, Vec<Lifted>)| context_value(cx.data_mut(), name, args),
        }),
        interface!(linker, "template", 2, {
            func_wrap "have-posts" => |cx: Cx<'_>, (): ()| Ok((yes(theme_call(cx.data(), ThemeCall::HavePosts)),)),
            func_wrap "the-post" => |cx: Cx<'_>, (): ()| {
                let _ = theme_call(cx.data(), ThemeCall::ThePost);
                Ok(())
            },
            func_wrap "rewind-posts" => |cx: Cx<'_>, (): ()| {
                let _ = theme_call(cx.data(), ThemeCall::RewindPosts);
                Ok(())
            },
            func_wrap "reset-postdata" => |cx: Cx<'_>, (): ()| {
                let _ = theme_call(cx.data(), ThemeCall::ResetPostdata);
                Ok(())
            },
            func_wrap "in-the-loop" => |cx: Cx<'_>, (): ()| Ok((yes(theme_call(cx.data(), ThemeCall::InTheLoop)),)),
            func_wrap "conditional" => |cx: Cx<'_>, (name, args): (String, Vec<Lifted>)| {
                answer(with_args(cx.data(), args, |args| ThemeCall::Conditional(name, args)).map(|is| is == Value::Bool(true)))
            },
            func_wrap "print" => |cx: Cx<'_>, (name, args): (String, Vec<Lifted>)| {
                answer(with_args(cx.data(), args, |args| ThemeCall::Print(name, args)).map(|printed| printed.to_php_string()))
            },
            func_wrap "get" => |cx: Cx<'_>, (name, args): (String, Vec<Lifted>)| {
                answer(with_args(cx.data(), args, |args| ThemeCall::Get(name, args)).and_then(|value| crossed(&value)))
            },
            func_wrap "part" => |cx: Cx<'_>, args| Ok((part(cx.data(), args),)),
        }),
        interface!(linker, "theme-setup", 2, {
            func_new "templates" => dynamic(|state, params| {
                result_val(templates(state, template_files(params)).map(|()| None))
            }),
            func_wrap "add-support" => |cx: Cx<'_>, (feature, args): (String, Vec<Lifted>)| {
                answer(supported(cx.data(), feature, args))
            },
            func_wrap "remove-support" => |cx: Cx<'_>, (feature,): (String,)| {
                Ok((yes(theme_call(cx.data(), ThemeCall::RemoveSupport(feature))),))
            },
            func_wrap "register-nav-menus" => |cx: Cx<'_>, (locations,): (Vec<(String, String)>,)| {
                answer(nav_menus(cx.data(), locations))
            },
            func_wrap "register-sidebar" => |cx: Cx<'_>, (args,): (String,)| answer(register_sidebar(cx.data(), &args)),
            func_wrap "add-image-size" => |cx: Cx<'_>, args| answer(theme_image_size(cx.data(), args)),
            func_wrap "set-post-thumbnail-size" => |cx: Cx<'_>, (width, height, crop): (u32, u32, Lifted)| {
                let call = lifted(crop).and_then(|crop| theme_call(cx.data(), ThemeCall::ThumbnailSize(width, height, crop)));
                answer(call.map(drop))
            },
            func_wrap "add-editor-style" => |cx: Cx<'_>, (files,): (Vec<String>,)| answer(editor_style(cx.data(), files)),
            func_wrap "set-content-width" => |cx: Cx<'_>, (width,): (u32,)| {
                answer(theme_call(cx.data(), ThemeCall::ContentWidth(width)).map(drop))
            },
            func_wrap "register-block-style" => |cx: Cx<'_>, (block, args): (String, String)| {
                answer(sited_args(cx.data(), block, &args, ThemeCall::BlockStyle))
            },
            func_wrap "register-block-pattern" => |cx: Cx<'_>, (name, args): (String, String)| {
                answer(pattern(cx.data(), name, &args, ThemeCall::BlockPattern))
            },
            func_wrap "register-block-pattern-category" => |cx: Cx<'_>, (name, args): (String, String)| {
                answer(pattern(cx.data(), name, &args, ThemeCall::PatternCategory))
            },
            func_wrap "get-mod" => |cx: Cx<'_>, args| answer(get_mod(cx.data(), args)),
            func_commit "set-mod" => |cx: Cx<'_>, (name, value): (String, Lifted)| {
                let call = lifted(value).and_then(|value| theme_call(cx.data(), ThemeCall::SetMod(name, value)));
                answer(call.map(|set| set == Value::Bool(true)))
            },
            func_commit "remove-mod" => |cx: Cx<'_>, (name,): (String,)| {
                answer(theme_call(cx.data(), ThemeCall::RemoveMod(name)).map(|removed| removed == Value::Bool(true)))
            },
        }),
        interface!(linker, "posts", 5, {
            func_commit "insert" => |cx: Cx<'_>, (postarr,): (String,)| answer(insert_post(cx.data(), &postarr)),
        }),
        interface!(linker, "dates", 7, {
            func_wrap "wp-date" => |cx: Cx<'_>, (format, at): (String, Option<i64>)| {
                answer(date_text(cx.data(), DateCall::WpDate(format, at)))
            },
            func_wrap "date-i18n" => |cx: Cx<'_>, (format, at, gmt): (String, Option<i64>, bool)| {
                answer(date(cx.data(), DateCall::DateI18n(format, at, gmt)).and_then(|date| crossed(&date)))
            },
            func_wrap "date-from-gmt" => |cx: Cx<'_>, (date, format): (String, String)| {
                answer(date_text(cx.data(), DateCall::FromGmt(date, format)))
            },
            func_wrap "gmt-from-date" => |cx: Cx<'_>, (date, format): (String, String)| {
                answer(date_text(cx.data(), DateCall::ToGmt(date, format)))
            },
            func_wrap "mysql2date" => |cx: Cx<'_>, (format, date, translate): (String, String, bool)| {
                answer(mysql2date(cx.data(), DateCall::Mysql2Date(format, date, translate)))
            },
        }),
        interface!(linker, "user-options", 7, {
            func_wrap "get" => |cx: Cx<'_>, (name,): (String,)| answer(get_user_option(cx.data(), &name)),
            func_commit "update" => |cx: Cx<'_>, args| answer(update_user_option(cx.data(), args)),
        }),
        interface!(linker, "post-writes", 7, {
            func_commit "update" => |cx: Cx<'_>, (postarr,): (String,)| answer(update_post(cx.data(), &postarr)),
            func_commit "trash" => |cx: Cx<'_>, (id,): (u64,)| answer(remove_post(cx.data(), id, Removal::Trash)),
            func_commit "untrash" => |cx: Cx<'_>, (id,): (u64,)| answer(remove_post(cx.data(), id, Removal::Untrash)),
            func_commit "delete" => |cx: Cx<'_>, (id, force): (u64, bool)| {
                answer(remove_post(cx.data(), id, Removal::Delete(force)))
            },
        }),
        interface!(linker, "clock", 5, {
            func_wrap "time" => |cx: Cx<'_>, (): ()| {
                answer(cx.data().site().map(|site| site.now().cast_signed()))
            },
            func_wrap "current-time" => |cx: Cx<'_>, args| answer(current_time(cx.data(), args)),
        }),
        interface!(linker, "customize", 2, {
            func_wrap "add" => |cx: Cx<'_>, args| answer(customize(cx.data(), args)),
            func_wrap "remove" => |cx: Cx<'_>, (kind, id): (CustomizeKind, String)| {
                Ok((yes(theme_call(cx.data(), ThemeCall::Uncustomize(kind, id))),))
            },
            func_wrap "register-type" => |cx: Cx<'_>, (kind, name, own): (CustomizeKind, String, Vec<String>)| {
                answer(customize_type(cx.data(), (kind, name), TypeTemplates::Own(own)))
            },
            func_wrap "register-type-like" => |cx: Cx<'_>, (kind, name, core): (CustomizeKind, String, String)| {
                answer(customize_type(cx.data(), (kind, name), TypeTemplates::Core(core)))
            },
            func_wrap "change" => |cx: Cx<'_>, args| answer(customize_change(cx.data(), args)),
        }),
        interface!(linker, "db", 6, {
            func_wrap "prefix" => |cx: Cx<'_>, (): ()| answer(database(cx.data()).map(|(prefix, _)| prefix)),
            func_wrap "charset-collate" => |cx: Cx<'_>, (): ()| answer(database(cx.data()).map(|(_, collate)| collate)),
            func_wrap "delta" => |cx: Cx<'_>, (queries,): (String,)| answer(delta(cx.data(), &queries)),
            func_commit "drop-table" => |mut cx: Cx<'_>, (name,): (String,)| answer(drop_table(cx.data_mut(), &name)),
            func_commit "truncate-table" => |cx: Cx<'_>, (name,): (String,)| answer(truncate_table(cx.data(), &name)),
            func_wrap "query" => |mut cx: Cx<'_>, (pieces,): (Vec<Fragment>,)| query_db(cx.data_mut(), pieces).map(|answered| (answered,)),
            func_wrap "columns" => |mut cx: Cx<'_>, (table,): (String,)| answer(columns(cx.data_mut(), &table)),
        }),
        interface!(linker, "db", 8, {
            func_wrap "table-exists" => |mut cx: Cx<'_>, (table,): (String,)| answer(table_exists(cx.data_mut(), &table)),
            func_wrap "column-exists" => |mut cx: Cx<'_>, (table, column): (String, String)| answer(column_exists(cx.data_mut(), &table, &column)),
            func_wrap "indexes" => |mut cx: Cx<'_>, (table,): (String,)| answer(table_indexes(cx.data_mut(), &table)),
        }),
        interface!(linker, "superglobals", 7, {
            func_wrap "get" => |cx: Cx<'_>, (): ()| answer(superglobal(cx.data(), Global::Get)),
            func_wrap "request" => |cx: Cx<'_>, (): ()| answer(superglobal(cx.data(), Global::Request)),
            func_wrap "cookie" => |cx: Cx<'_>, (name,): (String,)| answer(cookie(cx.data(), &name)),
        }),
        interface!(linker, "post-content", 7, {
            func_wrap "the-content" => |cx: Cx<'_>, (id,): (u64,)| answer(the_content(cx.data(), id)),
        }),
        interface!(linker, "urls", 7, {
            func_wrap "url-to-postid" => |cx: Cx<'_>, (url,): (String,)| answer(url_to_postid(cx.data(), &url)),
        }),
        interface!(linker, "attachments", 7, {
            func_wrap "url-to-postid" => |cx: Cx<'_>, (url,): (String,)| answer(attachment_url_to_postid(cx.data(), url)),
            func_wrap "url" => |cx: Cx<'_>, (id,): (u64,)| answer(attachment(cx.data(), &AttachmentCall::Url(id)).map(text_of)),
            func_wrap "image-src" => |cx: Cx<'_>, (id, size): (u64, Lifted)| answer(image_src(cx.data(), id, size)),
            func_wrap "metadata" => |cx: Cx<'_>, (id,): (u64,)| answer(attachment_metadata(cx.data(), id)),
            func_wrap "thumbnail-id" => |cx: Cx<'_>, (post,): (u64,)| answer(thumbnail_id(cx.data(), post)),
            func_wrap "image" => |cx: Cx<'_>, (id, size, attr): (u64, Lifted, String)| answer(attachment_image(cx.data(), id, size, &attr)),
        }),
        interface!(linker, "main-query", 7, {
            func_wrap "get" => |cx: Cx<'_>, (name,): (String,)| answer(main_query::get(cx.data(), &name)),
            func_wrap "set" => |cx: Cx<'_>, (name, value): (String, Lifted)| answer(main_query::set(cx.data(), &name, value)),
            func_wrap "is" => |cx: Cx<'_>, (name,): (String,)| answer(main_query::is(cx.data(), &name)),
            func_wrap "add-join" => |mut cx: Cx<'_>, (table, alias, on, columns, left): (String, String, String, Vec<String>, bool)| {
                answer(main_query::add_join(cx.data_mut(), (&table, &alias, &on), &columns, left))
            },
            func_wrap "add-where" => |mut cx: Cx<'_>, (column, compare, value): (String, String, Lifted)| {
                answer(main_query::add_where(cx.data_mut(), &column, &compare, value))
            },
            func_wrap "set-orderby" => |mut cx: Cx<'_>, (columns,): (Vec<(String, bool)>,)| {
                answer(main_query::set_orderby(cx.data_mut(), columns))
            },
            func_wrap "add-where-children" => |mut cx: Cx<'_>, (table, on, conditions, child): (String, String, Vec<(String, String, Lifted)>, String)| {
                answer(main_query::add_where_children(cx.data_mut(), (&table, &on), conditions, &child))
            },
        }),
        interface!(linker, "widgets", 7, {
            func_wrap "dynamic-sidebar" => |cx: Cx<'_>, (index,): (Lifted,)| answer(dynamic_sidebar(cx.data(), index)),
            func_wrap "registered-sidebars" => |cx: Cx<'_>, (): ()| answer(registered_sidebars(cx.data())),
        }),
        interface!(linker, "widgets", 8, {
            func_wrap "register" => |mut cx: Cx<'_>, args| answer(register_widget(cx.data_mut(), args)),
        }),
        interface!(linker, "widgets", 9, {
            func_wrap "register-form" => |mut cx: Cx<'_>, args| answer(register_widget_form(cx.data_mut(), args)),
        }),
        interface!(linker, "plugin-templates", 8, {
            func_wrap "add" => |mut cx: Cx<'_>, args| answer(add_page_template(cx.data_mut(), args)),
            func_wrap "theme-part" => |cx: Cx<'_>, args| answer(theme_part(cx.data(), args)),
            func_wrap "get-sidebar" => |cx: Cx<'_>, args| answer(get_sidebar(cx.data(), args)),
        }),
        interface!(linker, "random", 7, {
            func_wrap "random-bytes" => |_: Cx<'_>, (length,): (u32,)| answer(random::random_bytes(length)),
            func_wrap "wp-rand" => |_: Cx<'_>, (min, max): (i64, i64)| answer(random::wp_rand(min, max)),
            func_wrap "wp-generate-password" => |_: Cx<'_>, (length, special, extra): (u32, bool, bool)| {
                answer(random::wp_generate_password(length, special, extra))
            },
            func_wrap "wp-generate-uuid4" => |_: Cx<'_>, (): ()| answer(random::wp_generate_uuid4()),
            func_wrap "microtime" => |_: Cx<'_>, (): ()| Ok((random::microtime(std::time::SystemTime::now()),)),
            func_wrap "hrtime" => |cx: Cx<'_>, (): ()| Ok((random::hrtime(cx.data().meter.wall()),)),
        }),
        interface!(linker, "uploads", 7, {
            func_guard "copy-file" => |cx: Cx<'_>, (source, target): (String, String)| {
                answer(copy_file(cx.data(), &source, &target))
            },
            func_commit "insert-attachment" => |cx: Cx<'_>, (attachment, file): (String, String)| {
                answer(insert_attachment(cx.data(), &attachment, &file))
            },
            func_commit "generate-attachment-metadata" => |cx: Cx<'_>, (id, file): (u64, String)| {
                answer(generate_metadata(cx.data(), id, &file))
            },
            func_guard "protect-folder" => |cx: Cx<'_>, (folder, htaccess): (String, String)| {
                answer(protect_folder(cx.data(), &folder, &htaccess))
            },
            func_guard "handle-upload" => |cx: Cx<'_>, (tmp_name, folder): (String, String)| {
                answer(handle_upload(cx.data(), tmp_name, &folder))
            },
            func_commit "media-handle-upload" => |cx: Cx<'_>, (tmp_name, post): (String, u64)| {
                answer(media_handle_upload(cx.data(), tmp_name, post))
            },
        }),
        interface!(linker, "constants", 7, {
            func_wrap "get" => |cx: Cx<'_>, (name,): (String,)| answer(constant(cx.data(), &name)),
        }),
        interface!(linker, "files", 8, {
            func_wrap "serve" => |cx: Cx<'_>, args| answer(serve(cx.data(), args)),
            func_wrap "list" => |cx: Cx<'_>, (folder,): (String,)| answer(kept_list(cx.data(), &folder)),
            func_wrap "read" => |cx: Cx<'_>, args| answer(kept_read(cx.data(), args)),
            func_guard "append" => |cx: Cx<'_>, args| answer(kept_append(cx.data(), args)),
            func_guard "keep-upload" => |cx: Cx<'_>, args| answer(kept_take(cx.data(), args)),
            func_guard "remove" => |cx: Cx<'_>, (path,): (String,)| answer(kept_remove(cx.data(), &path)),
        }),
        interface!(linker, "headers", 7, {
            func_wrap "set-cookie" => |cx: Cx<'_>, args| answer(set_cookie(cx.data(), args)),
            func_wrap "request" => |cx: Cx<'_>, (name,): (String,)| answer(request_header(cx.data(), &name)),
            func_wrap "send" => |cx: Cx<'_>, (name, value): (String, String)| answer(send_header(cx.data(), &name, &value)),
            func_wrap "nocache" => |cx: Cx<'_>, (): ()| answer(nocache_headers(cx.data())),
        }),
        interface!(linker, "comments", 7, {
            func_commit "insert" => |cx: Cx<'_>, (data,): (String,)| answer(insert_comment(cx.data(), &data)),
            func_commit "new" => |cx: Cx<'_>, (data,): (String,)| answer(new_comment(cx.data(), &data)),
        }),
        interface!(linker, "uploads", 9, {
            func_guard "sideload" => |cx: Cx<'_>, args| answer(sideload(cx.data(), args)),
            func_guard "put-file" => |cx: Cx<'_>, args| answer(put_file(cx.data(), args)),
            func_wrap "read-handled" => |cx: Cx<'_>, args| answer(read_handled(cx.data(), args)),
            func_guard "delete-file" => |cx: Cx<'_>, (path,): (String,)| answer(delete_file(cx.data(), &path)),
        }),
        interface!(linker, "content", 9, {
            func_wrap "add-post-type-support" => |mut cx: Cx<'_>, args| answer(post_type_support(cx.data_mut(), args, Change::Add)),
            func_wrap "remove-post-type-support" => |mut cx: Cx<'_>, args| answer(post_type_support(cx.data_mut(), args, Change::Remove)),
        }),
        interface!(linker, "comments", 9, {
            func_commit "set-status" => |cx: Cx<'_>, args| answer(set_comment_status(cx.data(), args)),
            func_commit "delete" => |cx: Cx<'_>, args| answer(delete_comment(cx.data(), args)),
            func_commit "spam" => |cx: Cx<'_>, (id,): (u64,)| answer(mark_comment(cx.data(), id, Mark::Spam)),
            func_commit "unspam" => |cx: Cx<'_>, (id,): (u64,)| answer(mark_comment(cx.data(), id, Mark::Unspam)),
            func_commit "trash" => |cx: Cx<'_>, (id,): (u64,)| answer(mark_comment(cx.data(), id, Mark::Trash)),
            func_commit "untrash" => |cx: Cx<'_>, (id,): (u64,)| answer(mark_comment(cx.data(), id, Mark::Untrash)),
            func_wrap "add-where" => |mut cx: Cx<'_>, args| answer(limit_comments(cx.data_mut(), args)),
        }),
        interface!(linker, "terms", 7, {
            func_commit "insert" => |cx: Cx<'_>, args| answer(insert_term(cx.data(), args)),
            func_commit "update" => |cx: Cx<'_>, args| answer(update_term(cx.data(), args)),
            func_commit "delete" => |cx: Cx<'_>, args| answer(delete_term(cx.data(), args)),
            func_commit "set-object-terms" => |cx: Cx<'_>, args| answer(set_object_terms(cx.data(), args)),
            func_guard "count-posts" => |mut cx: Cx<'_>, args| charged(cx.data_mut(), |state| count_posts(state, args)).map(|counted| (counted,)),
            func_guard "set-count" => |mut cx: Cx<'_>, args| charged(cx.data_mut(), |state| set_count(state, args)).map(|counted| (counted,)),
        }),
        interface!(linker, "transactions", 7, {
            func_guard "begin" => |mut cx: Cx<'_>, (): ()| charged(cx.data_mut(), begin).map(|begun| (begun,)),
            func_wrap "commit" => |mut cx: Cx<'_>, (): ()| charged_of(cx.data_mut(), |state| end(state, true), |_| None, Result::is_ok).map(|ended| (ended,)),
            func_wrap "rollback" => |mut cx: Cx<'_>, (): ()| charged(cx.data_mut(), |state| end(state, false)).map(|ended| (ended,)),
        }),
        interface!(linker, "core-indexes", 7, {
            func_wrap "add" => |cx: Cx<'_>, (name,): (String,)| answer(core_index(cx.data(), &name, true)),
            func_wrap "drop" => |cx: Cx<'_>, (name,): (String,)| answer(core_index(cx.data(), &name, false)),
        }),
        interface!(linker, "block-templates", 8, {
            func_new "register" => dynamic(|state, params| {
                let name = text(params.first());
                result_val(register_block_template(state, (name, template_args(params.get(1)))).map(|()| None))
            }),
            func_wrap "unregister" => |mut cx: Cx<'_>, (name,): (String,)| answer(unregister_block_template(cx.data_mut(), &name)),
            func_new "register-part" => dynamic(|state, params| {
                let name = text(params.first());
                result_val(register_block_template_part(state, (name, part_args(params.get(1)))).map(|()| None))
            }),
        }),
        interface!(linker, "image-sizes", 7, {
            func_wrap "add" => |mut cx: Cx<'_>, args| answer(add_image_size(cx.data_mut(), args)),
        }),
        interface!(linker, "users", 8, {
            func_commit "update-user" => |cx: Cx<'_>, args| answer(update_user(cx.data(), args)),
            func_commit "update-login" => |cx: Cx<'_>, args| answer(update_login(cx.data(), args)),
            func_commit "insert-user" => |cx: Cx<'_>, args| answer(insert_user(cx.data(), args)),
            func_commit "update-own" => |cx: Cx<'_>, args| answer(update_own(cx.data(), args)),
            func_commit "update-customer" => |cx: Cx<'_>, args| answer(update_customer(cx.data(), args)),
            func_commit "delete-customer" => |cx: Cx<'_>, args| answer(delete_customer(cx.data(), args)),
            func_commit "sign-on" => |cx: Cx<'_>, args| answer(sign_on(cx.data(), args)),
            func_commit "start-session" => |cx: Cx<'_>, args| answer(start_session(cx.data(), args)),
            func_commit "log-out" => |cx: Cx<'_>, (): ()| answer(log_out(cx.data())),
        }),
        interface!(linker, "images", 8, {
            func_guard "save" => |cx: Cx<'_>, args| answer(images::save(cx.data(), args)),
            func_commit "save-attachment" => |cx: Cx<'_>, args| answer(images::save_attachment(cx.data(), args)),
        }),
        interface!(linker, "superglobals", 5, {
            func_wrap "server" => |cx: Cx<'_>, (name,): (String,)| answer(server(cx.data(), &name)),
            func_wrap "post" => |cx: Cx<'_>, (): ()| answer(superglobal(cx.data(), Global::Post)),
            func_wrap "files" => |cx: Cx<'_>, (): ()| answer(superglobal(cx.data(), Global::Files)),
            func_wrap "uploaded" => |cx: Cx<'_>, (name,): (String,)| {
                Ok((uploaded(cx.data(), &name),))
            },
        }),
    ];
    defined.into_iter().collect()
}

mod main_query;
mod others;

#[cfg(test)]
mod tests;
