// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The SDK's test host (ADR 0023): a port's own Rust code built natively
//! and tested against the SDK without wasm, so coverage and mutation
//! testing reach it. Built natively only.
//!
//! [`Host`] gives the thread a fresh site in memory: options, meta,
//! transients, roles, posts, theme mods and the rest are [`State`]'s fields,
//! which a test fills and reads. The SDK's calls answer from it as the host
//! does, registrations taken in [`Host::init`] only. A call named in
//! [`State::fails`] answers `SdkError::Failed`, for a port's error paths;
//! grants are not checked here but by the host, in the golden suites. The
//! calls the running host does not serve yet ([`UNSERVED`]) are refused as
//! it refuses them, so a port's tests fail where its pages would.
//!
//! ```ignore
//! let host = hyscribe_sdk::test::Host::<MyPlugin>::new();
//! host.init().unwrap();
//! host.state(|state| state.options.insert("blogname".into(), "Site".into()));
//! assert_eq!(host.filter("the_content", "<p>x</p>".into(), &[]), ...);
//! ```

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::marker::PhantomData;

use crate::admin::{Page, Piece};
use crate::assets::{Asset, AssetKind};
use crate::customize::CustomizeKind;
use crate::mail::Message;
use crate::query::{Found, Post};
use crate::sys::hooks::Link;
use crate::sys::rest::Route;
use crate::theme::TemplateFile;
use crate::{ObjectKind, Plugin, Theme, Value};

/// Another callback on a hook: core's, or another extension's.
pub type Other = Rc<dyn Fn(Vec<Value>) -> Value>;

/// A callback the plugin added with `hooks::on_filter` or `on_action`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hook {
    /// The hook's name.
    pub hook: String,
    /// Added as an action.
    pub action: bool,
    /// Its number.
    pub callback: u32,
    /// `$priority`.
    pub priority: i32,
    /// `$accepted_args`.
    pub accepted_args: u32,
}

/// What a hook's entry runs.
#[derive(Clone)]
pub(crate) enum Added {
    Mine {
        action: bool,
        callback: u32,
        accepted_args: u32,
    },
    Other(Other),
}

/// An entry of a hook, in the order added.
#[derive(Clone)]
struct Entry {
    hook: String,
    priority: i32,
    added: Added,
}

/// `wp_register_script_module()`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegisteredModule {
    /// `$id`.
    pub id: String,
    /// `$src`, a path inside `public/`.
    pub src: String,
    /// `$deps`: each module's id and whether it is a dynamic import.
    pub deps: Vec<(String, bool)>,
    /// `$version`: none for WordPress's, empty for none.
    pub version: Option<String>,
    /// `in_footer`.
    pub in_footer: bool,
    /// `fetchpriority`.
    pub fetchpriority: String,
}

/// `wp_schedule_event()`'s event.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// `$timestamp`.
    pub timestamp: i64,
    /// `$recurrence`, none for a single event.
    pub recurrence: Option<String>,
    /// `$hook`.
    pub hook: String,
    /// `$args`.
    pub args: Vec<Value>,
}

/// A request `http::send` made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The method.
    pub method: String,
    /// The URL.
    pub url: String,
    /// The headers.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// The timeout, in seconds.
    pub timeout: u32,
}

/// What `customize::add` added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Customized {
    /// A panel, section, setting, control or partial.
    pub kind: CustomizeKind,
    /// Its id.
    pub id: String,
    /// Its arguments, as JSON.
    pub args: String,
    /// Its callbacks by role.
    pub callbacks: Vec<(String, u32)>,
}

/// What the running host answers a call it does not serve yet.
pub const NOT_SERVED: &str = "not served by this host yet";

/// The calls the running host does not serve yet, by interface and function
/// as the WIT names them, which a fresh [`Host`] refuses with [`NOT_SERVED`]
/// as that host does.
pub const UNSERVED: [&str; 0] = [];

/// An HTTP answer: status, headers and body.
pub type Response = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

/// The site in memory a port's code runs on.
#[derive(Default)]
pub struct State {
    /// Registering, as in `init`: registrations are taken, other calls refused.
    pub registering: bool,
    /// Calls that answer `SdkError::Failed`, by interface and function as
    /// the WIT names them (`options.get`, `theme-setup.get-mod`).
    pub fails: BTreeSet<&'static str>,
    /// Calls refused as the running host refuses those it does not serve:
    /// [`UNSERVED`] in a fresh [`Host`].
    pub unserved: BTreeSet<&'static str>,
    entries: Vec<Entry>,
    removed: BTreeSet<(String, u32, i32)>,
    chains: Vec<(u64, String, Vec<Other>)>,
    /// The hooks running, innermost last.
    pub current: Vec<String>,
    /// `did_action()`'s counts.
    pub did: BTreeMap<String, u32>,
    /// Core's callbacks (hook, function, priority) the plugin took off.
    pub core_removed: BTreeSet<(String, String, i32)>,
    /// Options by name.
    pub options: BTreeMap<String, Value>,
    /// The current user's options, by meta key: `wp_` and the name, or the
    /// name alone for a global one.
    pub user_options: BTreeMap<String, Value>,
    /// Meta values by object kind, id and key.
    pub meta: BTreeMap<(ObjectKind, u64, String), Vec<Value>>,
    /// The last meta id handed out.
    pub meta_id: u64,
    /// `register_meta()`: kind, then subtype, key and arguments.
    pub meta_keys: Vec<(ObjectKind, [String; 3])>,
    /// `register_post_type()`: name and arguments.
    pub post_types: Vec<(String, String)>,
    /// `register_taxonomy()`: name, object types and arguments.
    pub taxonomies: Vec<(String, Vec<String>, String)>,
    /// `register_post_status()`: name and arguments.
    pub post_statuses: Vec<(String, String)>,
    /// `add_post_type_support()` (`true`) and `remove_post_type_support()`
    /// (`false`): post type, feature and which.
    pub type_supports: Vec<(String, String, bool)>,
    /// The posts `get_post()` and the loop read.
    pub posts: Vec<Post>,
    /// What every query answers.
    pub found: Found,
    /// Each query's variables, as JSON.
    pub queries: Vec<String>,
    /// `register_rest_route()`.
    pub routes: Vec<Route>,
    /// The schema and `$override` of each route registered with them, in
    /// order (SDK 0.9).
    pub route_options: Vec<(String, bool)>,
    /// `add_shortcode()`: tag and callback.
    pub shortcodes: Vec<(String, u32)>,
    /// `register_block_type()`: folder and render callback.
    pub blocks: Vec<(String, Option<u32>)>,
    /// What the block callbacks had rendered (SDK 0.10).
    pub composed: Vec<crate::blocks::Piece>,
    /// Registered scripts and styles.
    pub assets: Vec<Asset>,
    /// Enqueued handles.
    pub enqueued: Vec<(AssetKind, String)>,
    /// Registered script modules.
    pub modules: Vec<RegisteredModule>,
    /// Enqueued script modules.
    pub module_queue: Vec<String>,
    /// `admin.enqueue-media`'s post, once it was called.
    pub media: Option<Option<u64>>,
    /// `wp_interactivity_state()` and `wp_interactivity_config()` calls: the
    /// kind (`state` or `config`), the namespace and the data given.
    pub interactivity: Vec<(String, String, Option<String>)>,
    /// `interactivity::derive()`: the store, the path and the callback.
    pub derived: Vec<(String, String, u32)>,
    /// Inline scripts and styles: handle, data and whether before.
    pub inline: Vec<(AssetKind, String, String, bool)>,
    /// `wp_script_add_data()` and `wp_style_add_data()`: handle, key and value.
    pub data: Vec<(AssetKind, String, String, String)>,
    /// `wp_set_script_translations()`: handle, domain and path.
    pub translations: Vec<(String, String, Option<String>)>,
    /// `wp_localize_script()`: handle, object name and data.
    pub localized: Vec<(String, String, String)>,
    /// Scheduled events.
    pub events: Vec<Event>,
    /// Mail sent.
    pub mails: Vec<Message>,
    /// Each `wp_insert_post()`'s `$postarr`, as JSON; a post's ID is its
    /// place here, from 1.
    pub inserted: Vec<String>,
    /// Each call of the `uploads` interface, with its arguments.
    pub placed: Vec<String>,
    /// The contents of the file `wp_handle_upload` runs over, which
    /// `uploads::read_handled` reads.
    pub handled: Vec<u8>,
    /// Each save of the image editor, with its picture and steps.
    pub edited: Vec<String>,
    /// The `WP_Error` code every save of the image editor answers.
    pub edit_error: Option<String>,
    /// The files an extension keeps (`files::append`, `files::keep_upload`),
    /// by `folder/name`.
    pub kept: BTreeMap<String, Vec<u8>>,
    /// Each `wp_update_post()`, `wp_trash_post()`, `wp_untrash_post()` and
    /// `wp_delete_post()`, with its arguments.
    pub post_writes: Vec<String>,
    /// `time()`.
    pub now: i64,
    /// The byte `random::random_bytes` draws next.
    pub drawn: u8,
    /// `gmt_offset`, in seconds, which `current_time()` adds unless in GMT.
    pub gmt_offset: i64,
    /// What `current_time( $type, $gmt )` answers for a format, by format
    /// and whether in GMT.
    pub times: BTreeMap<(String, bool), String>,
    /// What each date function answers, by the call as Rust writes it:
    /// `wp_date("Y", None)`, `mysql2date("Y", "2026-12-04", true)`.
    pub dates: BTreeMap<String, String>,
    /// `get_current_user_id()`.
    pub user: u64,
    /// The current user's capabilities.
    pub caps: BTreeSet<String>,
    /// The visitor's session `auth::set_guest_nonce_subject` named.
    pub guest: Option<String>,
    /// `map_meta_cap`: each own capability and what it maps to.
    pub meta_caps: BTreeMap<String, Vec<String>>,
    /// Transients by site flag and name: value and expiration.
    pub transients: BTreeMap<(bool, String), (Value, i64)>,
    /// Roles: display name and capabilities.
    pub roles: BTreeMap<String, (String, Vec<(String, bool)>)>,
    /// The order `roles::editable()` lists `roles` in: `roles::add` and
    /// `roles::add_from` append here, `roles::remove` drops a role, and any
    /// role inserted into `roles` directly follows in map order.
    pub role_order: Vec<String>,
    /// What each URL answers; one not here fails.
    pub responses: BTreeMap<String, Response>,
    /// Requests made.
    pub sent: Vec<Sent>,
    /// The hosts a request may go to: those the manifest names and the
    /// site's owner approved.
    pub hosts: BTreeSet<String>,
    /// Whether the manifest sets `[http] dynamic`, so the owner may approve
    /// more hosts.
    pub dynamic_hosts: bool,
    /// The hosts it may send a visitor to: those the manifest names and
    /// the site's owner approved.
    pub redirect_hosts: BTreeSet<String>,
    /// The recurrences the manifest's `[hooks] schedules` adds, each with
    /// its interval in seconds.
    pub schedules: Vec<(String, u32)>,
    /// The theme's template files.
    pub templates: Vec<TemplateFile>,
    /// How many of `posts` the loop set up.
    pub looped: usize,
    /// `in_the_loop()`.
    pub in_loop: bool,
    /// How many times `wp_reset_postdata()` ran.
    pub resets: u32,
    /// The conditional tags that are true, for `template` and `context`, by
    /// name or by name and arguments, keyed as `printed`.
    pub conditionals: BTreeSet<String>,
    /// The conditional tags the host does not serve.
    pub refused: BTreeSet<String>,
    /// What each printing template tag prints, by name, or by name and
    /// the debug form of its arguments (`get_bloginfo[Text("name")]`),
    /// which is tried first; one not here is refused.
    pub printed: BTreeMap<String, Vec<u8>>,
    /// What each template tag answering a value answers, keyed as `printed`,
    /// and each `context` value and host function (`esc_url`, `wp_hash`).
    pub values: BTreeMap<String, Value>,
    /// Theme features and their arguments.
    pub supports: Vec<(String, Vec<Value>)>,
    /// Menu locations and descriptions.
    pub nav_menus: Vec<(String, String)>,
    /// Each `register_sidebar()`'s arguments.
    pub sidebars: Vec<String>,
    /// `register_widget()`s: `id_base`, name, class name, description and
    /// render callback.
    pub widgets: Vec<(String, String, String, String, u32)>,
    /// `widgets::register_form()`s: `id_base`, form and update.
    pub widget_forms: Vec<(String, u32, u32)>,
    /// Page templates a plugin added: file and render callback.
    pub page_templates: Vec<(String, u32)>,
    /// Image sizes: name, width, height and crop.
    pub image_sizes: Vec<(String, u32, u32, Value)>,
    /// Block templates registered: name and arguments.
    pub block_templates: Vec<(String, crate::block_templates::TemplateArgs)>,
    /// Block template parts registered: name and arguments.
    pub block_template_parts: Vec<(String, crate::block_templates::PartArgs)>,
    /// `set_post_thumbnail_size()`.
    pub thumbnail: Option<(u32, u32, Value)>,
    /// Editor styles.
    pub editor_styles: Vec<String>,
    /// `$content_width`.
    pub content_width: Option<u32>,
    /// Block styles: block and arguments.
    pub block_styles: Vec<(String, String)>,
    /// Block patterns: name and arguments.
    pub block_patterns: Vec<(String, String)>,
    /// Block pattern categories: name and arguments.
    pub pattern_categories: Vec<(String, String)>,
    /// Theme mods.
    pub mods: BTreeMap<String, Value>,
    /// What `$wp_customize` holds.
    pub customized: Vec<Customized>,
    /// The types `customize` registered: the kind, the name and the
    /// templates, or the name of core's type it is like.
    pub customize_types: Vec<(CustomizeKind, String, Vec<String>)>,
    /// What `customize::change` presented otherwise: the kind, the id and
    /// the properties as JSON.
    pub presented: Vec<(CustomizeKind, String, String)>,
    /// Admin pages, in the order added (SDK 0.4).
    pub pages: Vec<Page>,
    /// `add_menu_page_at()`s: the page and its position (SDK 0.10).
    pub pages_at: Vec<(Page, f64)>,
    /// `remove_submenu_page()`s: the menu and the entry (SDK 0.10).
    pub hidden_items: Vec<(String, String)>,
    /// `register_setting()`s.
    pub settings: Vec<Setting>,
    /// `add_settings_section()`s.
    pub sections: Vec<Section>,
    /// `add_settings_field()`s.
    pub fields: Vec<Field>,
    /// `wp_add_dashboard_widget()`s (SDK 0.9).
    pub dashboard_widgets: Vec<Widget>,
    /// `add_node()`s of the admin bar (SDK 0.9).
    pub bar_nodes: Vec<BarNode>,
    /// What `blocks::do_blocks` answers, by the text it is given.
    pub done_blocks: BTreeMap<String, Vec<u8>>,
    /// `add_meta_box()`s, in `init` or in a request (SDK 0.10).
    pub meta_boxes: Vec<MetaBox>,
    /// `remove_meta_box()`s: the ID, the post types and the context.
    pub removed_meta_boxes: Vec<(String, Vec<String>, String)>,
    /// `wp_add_privacy_policy_content()`s: the name and the text (SDK 0.10).
    pub policies: Vec<(String, String)>,
    /// `add_help_tab()`s of the page being loaded (SDK 0.10).
    pub help_tabs: Vec<HelpTab>,
    /// `set_help_sidebar()`'s markup, if called.
    pub help_sidebar: Option<String>,
    /// What `do_settings_sections( $page )` prints, by page, in the host's
    /// pieces; `settings_fields( $group )` answers `printed`'s
    /// `settings_fields[<group>]`.
    pub pieces: BTreeMap<String, Vec<Piece>>,
    /// `$_SERVER`'s served names, each set or not; any other is refused.
    pub server: BTreeMap<String, Option<Vec<u8>>>,
    /// `$_GET` as JSON.
    pub get: String,
    /// `$_POST` as JSON.
    pub post: String,
    /// `$_REQUEST` as JSON.
    pub request: String,
    /// `$_COOKIE`, by name.
    pub cookies: BTreeMap<String, Vec<u8>>,
    /// The cookies set: name, value and when it expires; an empty value
    /// clears one.
    pub set_cookies: Vec<(String, Vec<u8>, i64)>,
    /// A REST request's headers.
    pub request_headers: Vec<(String, Vec<u8>)>,
    /// The headers sent with the answer.
    pub sent_headers: Vec<(String, String)>,
    /// Whether `nocache_headers()` ran.
    pub nocache: bool,
    /// `$_FILES` as JSON.
    pub files: String,
    /// The bytes of each file that arrived, by its `tmp_name`.
    pub uploads: BTreeMap<String, Vec<u8>>,
    /// `add_rewrite_rule()`: regex, query and whether on top.
    pub rules: Vec<(String, String, bool)>,
    /// The query vars added.
    pub query_vars: Vec<String>,
    /// `add_rewrite_endpoint()`: name, places and query var (SDK 0.9).
    pub endpoints: Vec<(String, u32, Option<String>)>,
    /// `add_rewrite_tag()`: tag, regex and query (SDK 0.9).
    pub tags: Vec<(String, String, String)>,
    /// What `get_query_var()` answers.
    pub vars: BTreeMap<String, String>,
    /// What the plugin answered the request with, the last answer kept.
    pub answer: Option<Answer>,
    /// `add_settings_error()`: the setting, code, message and type of each.
    pub settings_errors: Vec<(String, String, String, String)>,
    /// What `settings_errors()` prints: the host's markup for each entry.
    pub settings_notice: String,
    /// `$wpdb->prefix` (SDK 0.7).
    pub prefix: String,
    /// `$wpdb->get_charset_collate()`.
    pub charset_collate: String,
    /// Each `dbDelta()`'s queries.
    pub deltas: Vec<String>,
    /// What every `dbDelta()` answers.
    pub delta_answer: Vec<String>,
    /// The own tables dropped, in order.
    pub dropped: Vec<String>,
    /// The `ALTER TABLE` statements of own tables, in order.
    pub altered: Vec<String>,
    /// What `admin::get_current_screen()` answers (SDK 0.10).
    pub screen: Option<crate::sys::current_screen::Screen>,
    /// The own tables emptied, in order.
    pub truncated: Vec<String>,
    /// Each term write, as text (SDK 0.8): an insert's IDs are its place.
    pub terms: Vec<String>,
    /// Each comment insert, as text (SDK 0.9): the comment's ID is its place.
    pub comments: Vec<String>,
    /// Each user write, as text (SDK 0.9).
    pub user_writes: Vec<String>,
    /// The `WP_Error` code the user writes answer instead of the ID.
    pub user_refused: Option<String>,
    /// Each statement `$wpdb` ran: its pieces, each a query and its
    /// `prepare()` arguments, or text given as it is.
    pub statements: Vec<Vec<crate::sys::db::Piece>>,
    /// What the next statements answer, in order; no rows once spent.
    pub answers: VecDeque<Result<crate::sys::db::Answer, crate::SdkError>>,
    /// Each `begin`, `commit` and `rollback` of `db::transaction()`.
    pub transactions: Vec<&'static str>,
    /// Whether a transaction opens as a savepoint in another.
    pub nested: bool,
    /// The declared indexes core tables have, as `table.name`.
    pub indexes: BTreeSet<String>,
    /// Each table's columns as `SHOW FULL COLUMNS` lists them: name, type
    /// and collation.
    pub columns: BTreeMap<String, Vec<crate::sys::db::Column>>,
    /// Each table's indexes as `SHOW INDEX` lists them: name, columns in
    /// order and whether unique.
    pub table_indexes: BTreeMap<String, Vec<crate::sys::db::Index>>,
    /// What `the_content` answers for each post; none for another.
    pub contents: BTreeMap<u64, Vec<u8>>,
    /// What `url_to_postid` answers for each URL; 0 for another.
    pub urls: BTreeMap<String, u64>,
    /// Attachments by ID.
    pub attachments: BTreeMap<u64, Attachment>,
    /// Each post's thumbnail.
    pub thumbnails: BTreeMap<u64, u64>,
    /// The main query `main-query` reads and changes.
    pub main_query: MainQuery,
    /// Each condition of `comments.add-where`: column, comparison and value.
    pub comment_wheres: Vec<(String, String, Value)>,
}

/// A condition on a joined column: the column, a comparison and the value.
pub type Condition = (String, String, Value);

/// The main query as the `main-query` calls leave it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MainQuery {
    /// The vars, as `set` leaves them.
    pub vars: BTreeMap<String, Value>,
    /// The conditional tags that hold.
    pub flags: BTreeSet<String>,
    /// Each join: table, alias, key column, columns and whether `LEFT`.
    pub joins: Vec<(String, String, String, Vec<String>, bool)>,
    /// Each condition: column, comparison and value.
    pub wheres: Vec<Condition>,
    /// Each condition on children: table, key column, conditions and the
    /// children's type.
    pub children: Vec<(String, String, Vec<Condition>, String)>,
    /// The order set, if any.
    pub orderby: Option<Vec<(String, bool)>>,
}

/// An attachment as the `attachments` calls read it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Attachment {
    /// `wp_get_attachment_url()`, which `attachment_url_to_postid()` reads back.
    pub url: String,
    /// `wp_get_attachment_metadata()` as JSON.
    pub metadata: String,
    /// `wp_get_attachment_image_src()` by size: a name, or the width and
    /// height as JSON (`[300,300]`).
    pub sizes: BTreeMap<String, crate::attachments::ImageSrc>,
    /// What `wp_get_attachment_image()` answers for any size.
    pub image: String,
}

/// A request's answer (`rewrite`, and an admin page's `wp_die()`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// `respond`: status, headers and body.
    Sent(u16, Vec<(String, String)>, Vec<u8>),
    /// `redirect`: location, status and `X-Redirect-By`.
    Redirect(String, u16, String),
    /// `set-not-found`.
    NotFound,
    /// `admin.wp-die`: message, title and status.
    Died(String, String, u16),
    /// `files.serve`: the file's path in the uploads folder, the name it is
    /// saved under, its type and whether it is shown inline.
    File(String, String, Option<String>, bool),
}

/// `register_setting()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    /// `$option_group`.
    pub group: String,
    /// `$option_name`.
    pub option: String,
    /// `$args` as JSON.
    pub args: String,
    /// Its `sanitize_callback`.
    pub sanitize: Option<u32>,
}

/// `add_settings_section()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// `$id`.
    pub id: String,
    /// `$title`.
    pub title: String,
    /// `$callback`.
    pub callback: Option<u32>,
    /// `$page`.
    pub page: String,
}

/// `wp_add_dashboard_widget()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    /// `$widget_id`.
    pub id: String,
    /// `$widget_name`.
    pub name: String,
    /// `$callback`.
    pub callback: u32,
    /// The capability a user needs to see it.
    pub capability: String,
    /// `$context`.
    pub context: String,
    /// `$priority`.
    pub priority: String,
}

/// `add_meta_box()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetaBox {
    /// `$id`.
    pub id: String,
    /// `$title`.
    pub title: String,
    /// `$callback`.
    pub callback: u32,
    /// The post types, `$screen`.
    pub screens: Vec<String>,
    /// `$context`.
    pub context: String,
    /// `$priority`.
    pub priority: String,
}

/// `WP_Screen::add_help_tab()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HelpTab {
    /// `id`.
    pub id: String,
    /// `title`.
    pub title: String,
    /// `content`.
    pub content: String,
    /// `priority`.
    pub priority: i32,
}

/// `WP_Admin_Bar::add_node()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarNode {
    /// `id`.
    pub id: String,
    /// `parent`.
    pub parent: String,
    /// `title`.
    pub title: String,
    /// `href`.
    pub href: String,
    /// The capability a user needs to see it.
    pub capability: String,
    /// `front`, `admin` or `both`.
    pub screens: String,
    /// The priority of the `admin_bar_menu` callback.
    pub priority: i32,
    /// `meta['class']`.
    pub class: String,
}

/// `add_settings_field()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// `$id`.
    pub id: String,
    /// `$title`.
    pub title: String,
    /// `$callback`.
    pub callback: u32,
    /// `$page`.
    pub page: String,
    /// `$section`.
    pub section: String,
    /// `$args` as JSON.
    pub args: String,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

/// Runs `run` over the thread's state; a callback it hands out runs after.
pub(crate) fn with<R>(run: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|state| run(&mut state.borrow_mut()))
}

/// Runs `run` as the hook `hook` running.
pub(crate) fn fired<R>(hook: &str, run: impl FnOnce() -> R) -> R {
    with(|state| state.current.push(hook.into()));
    let answer = run();
    with(|state| state.current.pop());
    answer
}

impl State {
    /// The plugin's own callbacks, in the order added.
    pub fn hooks(&self) -> Vec<Hook> {
        let mine = self.entries.iter().filter_map(|entry| match entry.added {
            Added::Mine {
                action,
                callback,
                accepted_args,
            } => Some(Hook {
                hook: entry.hook.clone(),
                action,
                callback,
                priority: entry.priority,
                accepted_args,
            }),
            Added::Other(_) => None,
        });
        mine.collect()
    }

    pub(crate) fn add(&mut self, hook: &str, priority: i32, added: Added) {
        self.entries.push(Entry {
            hook: hook.into(),
            priority,
            added,
        });
    }

    /// `remove_filter()` of the plugin's own callback: gone in `init`, and
    /// skipped for the rest of the test otherwise.
    pub(crate) fn remove(&mut self, hook: &str, callback: u32, priority: i32) -> bool {
        let matches = |entry: &Entry| {
            let mine = matches!(entry.added, Added::Mine { callback: c, .. } if c == callback);
            mine && entry.hook == hook && entry.priority == priority
        };
        if self.registering {
            let before = self.entries.len();
            self.entries.retain(|entry| !matches(entry));
            return self.entries.len() != before;
        }
        let own = self.entries.iter().any(matches);
        own && self.removed.insert((hook.into(), callback, priority))
    }

    /// `hook`'s entries by priority, then in the order added, without the
    /// callbacks the plugin removed.
    fn entries(&self, hook: &str) -> Vec<Entry> {
        let mut found: Vec<Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.hook == hook)
            .filter(|entry| match entry.added {
                Added::Mine { callback, .. } => {
                    let key = (entry.hook.clone(), callback, entry.priority);
                    !self.removed.contains(&key)
                }
                Added::Other(_) => true,
            })
            .cloned()
            .collect();
        found.sort_by_key(|entry| entry.priority);
        found
    }

    pub(crate) fn chain(&mut self, hook: &str) -> (u64, Vec<Link>) {
        let (mut links, mut steps) = (Vec::new(), Vec::new());
        for entry in self.entries(hook) {
            match entry.added {
                Added::Mine { callback, .. } => links.push(Link::Mine(callback)),
                Added::Other(other) => {
                    links.push(Link::Others(u32::try_from(steps.len()).unwrap_or(u32::MAX)));
                    steps.push(other);
                }
            }
        }
        let token = self.chains.len() as u64;
        self.chains.push((token, hook.into(), steps));
        (token, links)
    }

    pub(crate) fn step(&self, token: u64, step: u32) -> Option<(String, Other)> {
        let (_, hook, steps) = self.chains.iter().find(|(held, _, _)| *held == token)?;
        let other = steps.get(step as usize)?;
        Some((hook.clone(), other.clone()))
    }
}

/// A test host for the plugin or theme `P` on this thread, with a fresh
/// state that it drops again when it goes.
pub struct Host<P> {
    plugin: PhantomData<P>,
}

impl<P: Plugin> Default for Host<P> {
    fn default() -> Host<P> {
        Host::new()
    }
}

impl<P> Drop for Host<P> {
    fn drop(&mut self) {
        with(|state| *state = State::default());
    }
}

impl<P: Plugin> Host<P> {
    /// A fresh site on this thread.
    pub fn new() -> Host<P> {
        with(|state| {
            *state = State {
                unserved: UNSERVED.into(),
                ..State::default()
            }
        });
        Host {
            plugin: PhantomData,
        }
    }

    /// Runs `run` over the site, to fill it or read what the code did.
    pub fn state<R>(&self, run: impl FnOnce(&mut State) -> R) -> R {
        with(run)
    }

    /// The plugin's `init`, registering.
    pub fn init(&self) -> Result<(), String> {
        with(|state| state.registering = true);
        let done = P::init();
        with(|state| state.registering = false);
        done
    }

    /// The plugin's `activate`.
    pub fn activate(&self) -> Result<(), String> {
        P::activate()
    }

    /// The plugin's `deactivate`.
    pub fn deactivate(&self) -> Result<(), String> {
        P::deactivate()
    }

    /// The plugin's `upgrade` from the version `previous` (SDK 0.7).
    pub fn upgrade(&self, previous: &str) -> Result<(), String> {
        P::upgrade(previous)
    }

    /// The plugin's `uninstall` (SDK 0.7).
    pub fn uninstall(&self) -> Result<(), String> {
        P::uninstall()
    }

    /// Adds core's or another extension's callback to a hook.
    pub fn add(&self, hook: &str, priority: i32, other: impl Fn(Vec<Value>) -> Value + 'static) {
        with(|state| state.add(hook, priority, Added::Other(Rc::new(other))));
    }

    /// Runs `hook`'s callbacks over `args` as core fires them; a filter
    /// takes each answer as the next first argument, and an action prints
    /// the strings answered.
    fn fire(&self, hook: &str, mut args: Vec<Value>, filter: bool) -> (Vec<Value>, String) {
        let entries = with(|state| state.entries(hook));
        let mut printed = String::new();
        fired(hook, || {
            for entry in entries {
                let answer = match entry.added {
                    Added::Mine {
                        callback,
                        accepted_args,
                        ..
                    } => {
                        let given = args.iter().take(accepted_args as usize).cloned();
                        P::invoke(callback, given.collect()).ok()
                    }
                    Added::Other(other) => Some(other(args.clone())),
                };
                match (answer, filter, args.first_mut()) {
                    (Some(answer), true, Some(first)) => *first = answer,
                    (Some(Value::Text(text)), false, _) => printed.push_str(&text),
                    _ => {}
                }
            }
        });
        (args, printed)
    }

    /// `apply_filters( $hook, $value, ...$args )` as core runs it.
    pub fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(value);
        all.extend_from_slice(args);
        self.fire(hook, all, true).0.swap_remove(0)
    }

    /// `do_action( $hook, ...$args )` as core runs it, and what its
    /// callbacks print where it is an action that prints (`wp_head`,
    /// `wp_footer`, `wp_body_open`): the strings they answer.
    pub fn action(&self, hook: &str, args: &[Value]) -> String {
        with(|state| *state.did.entry(hook.into()).or_default() += 1);
        self.fire(hook, args.to_vec(), false).1
    }
}

impl<T: Theme> Host<T> {
    /// Renders one of the theme's template files, as the host calls it.
    pub fn render(&self, file: &str) -> Result<Vec<u8>, String> {
        T::render(file)
    }
}

#[cfg(test)]
mod tests;
