// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the host calls reach once their grant is checked: the site the
//! request runs on, which the embedder provides, and the records they
//! carry, which cross as `Val`s. Nothing here checks a
//! grant; the host has, before it calls any of these.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use hyscribe_model::image_steps::Step;
use hyscribe_phpser::{Value, lookup};
use hyscribe_sqlcheck::{Answer, Bounds, CheckedStatement, CoreIndex, Shown, Unanswered};
use wasmtime::component::{ComponentType, Lift, Lower};

use crate::Grants;
use crate::lists::UserList;

/// The kinds of object WordPress keeps meta for (`types.object-kind`).
#[derive(ComponentType, Lift, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub enum ObjectKind {
    /// `wp_postmeta`.
    #[component(name = "post")]
    Post,
    /// `wp_usermeta`.
    #[component(name = "user")]
    User,
    /// `wp_termmeta`.
    #[component(name = "term")]
    Term,
    /// `wp_commentmeta`.
    #[component(name = "comment")]
    Comment,
}

/// A `dates` call: a date function in the site's time zone and locale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DateCall {
    /// `wp_date( $format, $timestamp )`, now when none.
    WpDate(String, Option<i64>),
    /// `date_i18n( $format, $timestamp_with_offset, $gmt )`.
    DateI18n(String, Option<i64>, bool),
    /// `get_date_from_gmt( $date_string, $format )`.
    FromGmt(String, String),
    /// `get_gmt_from_date( $date_string, $format )`.
    ToGmt(String, String),
    /// `mysql2date( $format, $date, $translate )`.
    Mysql2Date(String, String, bool),
}

/// A post type the calling extension registered, which its post writes reach.
#[derive(Clone, Debug, PartialEq)]
pub struct OwnType {
    /// `$post_type`.
    pub name: String,
    /// `$args`, decoded.
    pub args: Value,
    /// The taxonomies whose `$object_type` names it.
    pub taxonomies: Vec<OwnTaxonomy>,
    /// The post statuses the extension registered, which its posts may have.
    pub statuses: Vec<OwnStatus>,
}

/// A post status an extension registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnStatus {
    /// `$post_status`.
    pub name: String,
    /// Its `public` argument, which a new post's GUID follows.
    pub public: bool,
    /// Whether a query of `any` status reads it: not `exclude_from_search`.
    pub searched: bool,
}

impl OwnStatus {
    /// `register_post_status( $name, $args )`, with its defaults: a status
    /// without `public` is internal, so left out of searches.
    pub(crate) fn registered((name, args): &(String, Value)) -> OwnStatus {
        let entries = args.as_array().unwrap_or_default();
        let given = |key| lookup(entries, key).map(|value| !value.is_empty());
        let public = given("public");
        OwnStatus {
            name: name.clone(),
            public: public == Some(true),
            searched: !given("exclude_from_search").unwrap_or(public.is_none()),
        }
    }
}

/// A taxonomy the calling extension registered, as its term writes read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnTaxonomy {
    /// `$taxonomy`.
    pub name: String,
    /// Its `hierarchical` argument.
    pub hierarchical: bool,
    /// `$object_type`: post types extensions registered, or posts and pages.
    pub object_types: Vec<String>,
    /// Its `update_count_callback` where it is not
    /// `_update_post_term_count()`: the name of an action the extension
    /// added, whose callback counts.
    pub counter: Option<String>,
    /// Whether it has a `default_term`, which the site keeps.
    pub default_term: bool,
}

/// The new post a `posts.insert` writes.
#[derive(Clone, Debug, PartialEq)]
pub enum NewPost {
    /// Of a type the extension registered, with its taxonomies and post
    /// statuses, and the terms of its own taxonomies `tax_input` gives that
    /// the user may assign.
    Own(OwnType, Vec<(OwnTaxonomy, Value)>),
    /// A page, under `[capabilities] core_posts`.
    Page,
    /// A post of a type the extension did not register, under
    /// `[capabilities] other_posts`, for the person acting.
    Other(SavedPost),
}

/// A post as its save writes it: of a type the extension did not register,
/// as the person acting may write it (the host has checked what that person
/// may do, and the save sanitizes as their own would), or an update of one
/// of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedPost {
    /// `post`, `page` or the type of an extension.
    pub post_type: String,
    /// The type's shape where an extension registered it; none for
    /// `post` and `page`.
    pub registered: Option<OwnType>,
    /// Whether the person may publish posts of the type, as the save keeps
    /// the slug of a pending post only for them.
    pub publish: bool,
    /// `post_category`: the term IDs of `tax_input`'s `category`, which the
    /// person may assign; none for no list.
    pub category: Option<Vec<u64>>,
    /// The terms of `tax_input`'s `post_tag` as a comma separated text,
    /// slashed; none for no list.
    pub tags: Option<Vec<u8>>,
    /// The terms of the registering extension's taxonomies `tax_input`
    /// gives that the person may assign.
    pub terms: Vec<(OwnTaxonomy, Value)>,
}

/// A `terms` call, its taxonomy the extension's and its arguments checked:
/// texts slashed, as PHP takes them.
#[derive(Clone, Debug, PartialEq)]
pub enum TermCall {
    /// `wp_insert_term( $term, $taxonomy, $args )`, `args` of `slug`,
    /// `description` and `parent`.
    Insert(OwnTaxonomy, Vec<u8>, Value),
    /// `wp_update_term( $term_id, $taxonomy, $args )`.
    Update(OwnTaxonomy, u64, Value),
    /// `wp_delete_term( $term_id, $taxonomy )`.
    Delete(OwnTaxonomy, u64),
    /// `wp_set_object_terms( $object_id, $terms, $taxonomy, $append )`,
    /// each term an ID or a text.
    SetObject(OwnTaxonomy, u64, Vec<Value>, bool),
    /// `_update_post_term_count( $terms, $taxonomy )`, in the taxonomy's
    /// `update_count_callback`.
    Count(OwnTaxonomy, Vec<u64>),
    /// A `count` set by a taxonomy's `update_count_callback`: the term
    /// taxonomy ID and the count.
    SetCount(u64, u64),
}

/// What a term write answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Termed {
    /// A term's `term_id` and `term_taxonomy_id`.
    Ids(u64, u64),
    /// Whether a delete deleted.
    Deleted(bool),
    /// The term taxonomy IDs an object has of those given.
    Set(Vec<u64>),
    /// Counts written.
    Counted,
    /// PHP's `WP_Error`: its code, and the ID of the term it names.
    Error(String, u64),
}

/// What becomes of a post of an [`OwnType`] beside an update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// `wp_trash_post()`.
    Trash,
    /// `wp_untrash_post()`.
    Untrash,
    /// `wp_delete_post( $id, $force_delete )`.
    Delete(bool),
}

/// A post as `query.post` hands it to a component.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Post {
    /// `ID`.
    pub id: u64,
    /// `post_type`.
    pub post_type: String,
    /// `post_status`.
    pub status: String,
    /// `post_author`.
    pub author: u64,
    /// `post_parent`.
    pub parent: u64,
    /// `menu_order`.
    pub menu_order: i32,
    /// `post_name`.
    pub name: String,
    /// `post_title`.
    pub title: String,
    /// `post_content`.
    pub content: String,
    /// `post_excerpt`.
    pub excerpt: String,
    /// `post_date_gmt`.
    pub date_gmt: String,
    /// `post_modified_gmt`.
    pub modified_gmt: String,
}

/// A `WP_Query`'s posts, `found_posts` and `max_num_pages`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The posts of the page asked for.
    pub posts: Vec<Post>,
    /// `found_posts`.
    pub total: u64,
    /// `max_num_pages`.
    pub max_pages: u32,
}

/// `wp_mail()`'s arguments (`mail.message`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// `$to`.
    pub to: Vec<String>,
    /// `$subject`.
    pub subject: String,
    /// `$message`.
    pub body: String,
    /// `$headers`.
    pub headers: Vec<String>,
    /// `$attachments`: files of the extension's own upload folders, each
    /// `uploads/<folder>/...`, under a folder the manifest grants.
    pub attachments: Vec<String>,
}

/// A script or a style (`assets.asset-kind`).
#[derive(ComponentType, Lift, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub enum AssetKind {
    /// `wp_register_script()`.
    #[component(name = "script")]
    Script,
    /// `wp_register_style()`.
    #[component(name = "style")]
    Style,
}

/// `wp_register_script()` or `wp_register_style()` (`assets.asset`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    /// Script or style.
    pub kind: AssetKind,
    /// `$handle`.
    pub handle: String,
    /// A path inside the package's `public/`, empty for none.
    pub src: String,
    /// `$deps`.
    pub deps: Vec<String>,
    /// `$ver`.
    pub version: Option<String>,
    /// `in_footer` for a script, `media` for a style.
    pub placement: String,
}

/// `wp_register_script_module()` (`assets.register-module`), its arguments
/// checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptModule {
    /// `$id`.
    pub id: String,
    /// A path inside the package's `public/`, empty for none.
    pub src: String,
    /// `$deps`: each module's id and whether it is a dynamic import.
    pub deps: Vec<(String, bool)>,
    /// `$version`: none for WordPress's, empty for none.
    pub version: Option<String>,
    /// `in_footer`.
    pub in_footer: bool,
    /// `fetchpriority`: `auto`, `low` or `high`.
    pub fetchpriority: String,
}

/// Which of the Interactivity API's two stores a call reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    /// `wp_interactivity_state()`.
    State,
    /// `wp_interactivity_config()`.
    Config,
}

/// A call of SDK 0.8's asset helpers (`assets`), its arguments checked.
#[derive(Clone, Debug, PartialEq)]
pub enum AssetCall {
    /// `wp_localize_script( $handle, $object_name, $l10n )`: answers a boolean.
    Localize(String, String, String),
    /// `wp_dequeue_script()` or `wp_dequeue_style()`.
    Dequeue(AssetKind, String),
    /// `wp_deregister_script()` or `wp_deregister_style()`.
    Deregister(AssetKind, String),
    /// `wp_script_is( $handle, $status )` or the style's: answers a boolean.
    Is(AssetKind, String, String),
}

/// A role's capabilities, each granted or denied (`roles.capability`).
pub type Caps = Vec<(String, bool)>;

/// An extension's request (`http.send`), its host granted and its method
/// and headers checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// The method, upper case.
    pub method: String,
    /// The URL.
    pub url: String,
    /// The headers it adds.
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
    /// The timeout, in seconds.
    pub timeout: u32,
}

/// An answer: its status, its headers (names in lower case) and its body.
pub type Incoming = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

/// The request being served as PHP's superglobals hold it
/// (`superglobals`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Superglobals {
    /// `$_SERVER`'s `REMOTE_ADDR`, `HTTP_USER_AGENT`, `HTTP_REFERER`,
    /// `SERVER_NAME`, `HTTP_HOST` and `HTTPS`, those that are set.
    pub server: Vec<(String, Vec<u8>)>,
    /// `wp_unslash( $_GET )` (SDK 0.8).
    pub get: Value,
    /// `wp_unslash( $_POST )`.
    pub post: Value,
    /// `wp_unslash( $_REQUEST )`: `$_GET` and `$_POST` as `array_merge()`
    /// joins them (SDK 0.8).
    pub request: Value,
    /// `$_COOKIE`, each name's first value, both decoded (SDK 0.8).
    pub cookies: Vec<(Vec<u8>, Vec<u8>)>,
    /// `$_FILES`.
    pub files: Value,
    /// A REST request's headers (SDK 0.9), names in lower case; none for
    /// any other request.
    pub headers: Option<Vec<(String, Vec<u8>)>>,
    /// Any request's `Range` header (SDK 0.10).
    pub range: Option<Vec<u8>>,
}

/// The template part functions (`template.part-kind`, SDK 0.3).
#[derive(ComponentType, Lift, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub enum Part {
    /// `get_header()`.
    #[component(name = "header")]
    Header,
    /// `get_footer()`.
    #[component(name = "footer")]
    Footer,
    /// `get_sidebar()`.
    #[component(name = "sidebar")]
    Sidebar,
    /// `get_template_part()`.
    #[component(name = "template-part")]
    TemplatePart,
}

/// What an extension's transaction is (`transactions.begun`, SDK 0.9).
#[derive(ComponentType, Lower, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub enum Begun {
    /// A transaction of its own: committed, its writes are kept.
    #[component(name = "transaction")]
    Transaction,
    /// A savepoint in the action's or another extension's transaction,
    /// which may still undo what it keeps.
    #[component(name = "savepoint")]
    Savepoint,
}

/// What `$wp_customize` adds (`customize.customize-kind`, SDK 0.3).
#[derive(ComponentType, Lift, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub enum CustomizeKind {
    /// `add_panel()`.
    #[component(name = "panel")]
    Panel,
    /// `add_section()`.
    #[component(name = "section")]
    Section,
    /// `add_setting()`.
    #[component(name = "setting")]
    Setting,
    /// `add_control()`.
    #[component(name = "control")]
    Control,
    /// `selective_refresh->add_partial()`.
    #[component(name = "partial")]
    Partial,
}

/// A call of the theme world's `template`, `theme-setup` and `customize`
/// interfaces (SDK 0.3, ADR 0023), its arguments checked; a theme makes
/// them, so they reach the request's query and its theme state.
#[derive(Clone, Debug, PartialEq)]
pub enum ThemeCall {
    /// `have_posts()`: answers a boolean.
    HavePosts,
    /// `the_post()`.
    ThePost,
    /// `rewind_posts()`.
    RewindPosts,
    /// `wp_reset_postdata()`.
    ResetPostdata,
    /// `in_the_loop()`: answers a boolean.
    InTheLoop,
    /// A conditional tag by name, with its arguments: answers a boolean.
    Conditional(String, Vec<Value>),
    /// A template tag that prints: answers the bytes, as a string.
    Print(String, Vec<Value>),
    /// A template tag that answers a value.
    Get(String, Vec<Value>),
    /// `get_header()` and the others: answers the template file to
    /// render, null for none.
    Part(Part, String, Option<String>, Vec<Value>),
    /// `add_theme_support( $feature, ...$args )`.
    AddSupport(String, Vec<Value>),
    /// `remove_theme_support( $feature )`: answers a boolean.
    RemoveSupport(String),
    /// `register_nav_menus( $locations )`.
    NavMenus(Vec<(String, String)>),
    /// `register_sidebar( $args )`: answers its id.
    Sidebar(Value),
    /// `add_image_size( $name, $width, $height, $crop )`.
    ImageSize(String, u32, u32, Value),
    /// `set_post_thumbnail_size( $width, $height, $crop )`.
    ThumbnailSize(u32, u32, Value),
    /// `add_editor_style( $stylesheets )`, paths inside `public/`.
    EditorStyle(Vec<String>),
    /// `$content_width`.
    ContentWidth(u32),
    /// `register_block_style( $block_name, $style_properties )`.
    BlockStyle(String, Value),
    /// `register_block_pattern( $pattern_name, $pattern_properties )`.
    BlockPattern(String, Value),
    /// `register_block_pattern_category( $category_name, $category_properties )`.
    PatternCategory(String, Value),
    /// `unregister_block_pattern( $name )`, or a category's when true:
    /// answers a boolean.
    UnregisterPattern(String, bool),
    /// `get_theme_mod( $name, $default )`: answers the value, null for none.
    GetMod(String, Option<Value>),
    /// `set_theme_mod( $name, $value )`: answers a boolean.
    SetMod(String, Value),
    /// `remove_theme_mod( $name )`: answers a boolean.
    RemoveMod(String),
    /// `$wp_customize->add_*()`: its id, arguments and callbacks by number.
    Customize(CustomizeKind, String, Value, Vec<(String, u32)>),
    /// `$wp_customize->remove_*()`: answers a boolean.
    Uncustomize(CustomizeKind, String),
    /// `$wp_customize->register_*_type()`: its name and templates.
    CustomizeType(CustomizeKind, String, TypeTemplates),
    /// Presents an entry otherwise: its id and the properties set.
    Present(CustomizeKind, String, Value),
}

/// Where the JavaScript templates of a Customizer type come from.
#[derive(Clone, Debug, PartialEq)]
pub enum TypeTemplates {
    /// The extension's own, a panel's content before its frame.
    Own(Vec<String>),
    /// Those of core's type of this name.
    Core(String),
}

/// The most `do_shortcode()` reads, and the most its shortcodes make.
pub const MAX_EXPANDED: usize = 8 << 20;

/// A call of the `context` interface (SDK 0.6) the site answers, from the
/// page a request renders as a theme's calls are answered.
#[derive(Clone, Debug, PartialEq)]
pub enum ContextCall {
    /// A conditional tag by name, with its arguments: answers a boolean.
    Conditional(String, Vec<Value>),
    /// A value by name, with its arguments.
    Get(String, Vec<Value>),
    /// `strip_shortcodes( $content )` over core's tags and these, the
    /// active extensions' own.
    StripShortcodes(Vec<u8>, Vec<String>),
    /// `do_shortcode( $content )` over core's tags and every active
    /// extension's, as a visitor's request renders it: at most
    /// [`MAX_EXPANDED`] bytes made, in the time given.
    DoShortcode(Vec<u8>, std::time::Duration),
    /// `do_blocks( $content )` as a visitor's request renders it, within the
    /// same bounds.
    DoBlocks(Vec<u8>, std::time::Duration),
    /// `wp_hash( $data, $scheme )` with a scheme of the extension's own,
    /// which its manifest grants.
    Hash(Vec<u8>, String),
}

/// A regular file opened for an extension's download answer.
#[derive(Clone, Debug)]
pub struct Opened {
    /// The open handle, retained until the response has streamed it.
    pub file: std::sync::Arc<std::fs::File>,
    /// Its size in bytes.
    pub size: u64,
}

impl PartialEq for Opened {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && std::sync::Arc::ptr_eq(&self.file, &other.file)
    }
}

impl Eq for Opened {}

/// The most entries a list of a query variable holds (`post__in`,
/// `author__in`, the terms of a `tax_query` clause and the rest), and the
/// most clauses of a `tax_query`.
pub const MAX_QUERY_LIST: usize = 256;

/// The site a request runs on. Each call's grant is checked before it is
/// made; errors answer `sdk-error.failed`.
pub trait Site: Send + Sync {
    /// The time, in Unix seconds: the fault record's and `time()`.
    fn now(&self) -> u64;
    /// Whether the time of the page being rendered is up: each host call of
    /// an extension asks it first, and one past it stops the extension.
    fn page_over(&self) -> bool;
    /// `get_option( $name )`.
    fn get_option(&self, name: &str) -> Result<Option<Value>, String>;
    /// `update_option( $name, $value, $autoload )`.
    fn update_option(
        &self,
        name: &str,
        value: Value,
        autoload: Option<bool>,
    ) -> Result<bool, String>;
    /// `add_option( $name, $value, '', $autoload )`.
    fn add_option(&self, name: &str, value: Value, autoload: Option<bool>) -> Result<bool, String>;
    /// `delete_option( $name )`.
    fn delete_option(&self, name: &str) -> Result<bool, String>;
    /// `get_transient( $name )`, or `get_site_transient()`: none for a
    /// missing or expired one, which it deletes.
    fn get_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String>;
    /// What [`Site::get_transient`] answers, with an expired one left in
    /// place for the getter that deletes it: a read that writes nothing.
    fn peek_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String>;
    /// `set_transient( $name, $value, $expiration )`, or `set_site_transient()`.
    fn set_transient(
        &self,
        name: &str,
        value: Value,
        expiration: i64,
        site: bool,
    ) -> Result<bool, String>;
    /// `delete_transient( $name )`, or `delete_site_transient()`.
    fn delete_transient(&self, name: &str, site: bool) -> Result<bool, String>;
    /// `get_role( $role )->capabilities`: none for no such role.
    fn role(&self, role: &str) -> Result<Option<Caps>, String>;
    /// `add_role( $role, $display_name, $capabilities )`: false when it exists.
    fn add_role(
        &self,
        role: &str,
        display_name: &str,
        caps: &[(String, bool)],
    ) -> Result<bool, String>;
    /// `add_role( $role, $display_name, get_role( $from )->capabilities )`,
    /// the capabilities as stored: false when it exists, `from` does not, or
    /// `from` holds a capability not among `only` when it is given.
    fn add_role_from(
        &self,
        role: &str,
        display_name: &str,
        from: &str,
        only: Option<&[String]>,
    ) -> Result<bool, String>;
    /// Each capability `role` holds that `from` holds too given `from`'s
    /// value: false for either missing, or a capability it would change not
    /// among `only` when it is given.
    fn sync_role(&self, role: &str, from: &str, only: Option<&[String]>) -> Result<bool, String>;
    /// `remove_role( $role )`: false for no such role.
    fn remove_role(&self, role: &str) -> Result<bool, String>;
    /// `WP_Role::add_cap( $cap, $grant )`, or `remove_cap( $cap )` without a
    /// grant: false for no such role.
    fn role_cap(&self, role: &str, cap: &str, grant: Option<bool>) -> Result<bool, String>;
    /// `get_editable_roles()` without capabilities: each role's slug and
    /// display name as stored, in the site's order.
    fn editable_roles(&self) -> Result<Vec<(String, String)>, String>;
    /// `wp_safe_remote_request()` of `request`, every redirect only to a
    /// host `allowed` accepts.
    fn fetch(
        &self,
        request: &Outgoing,
        allowed: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Incoming, String>;
    /// `get_metadata( $kind, $id, $key )`, every value.
    fn get_meta(&self, kind: ObjectKind, id: u64, key: &str) -> Result<Vec<Value>, String>;
    /// `add_metadata()`: the new row's id, none when `unique` found one.
    fn add_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        unique: bool,
    ) -> Result<Option<u64>, String>;
    /// `update_metadata()`.
    fn update_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        previous: Option<Value>,
    ) -> Result<bool, String>;
    /// `delete_metadata()`.
    fn delete_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Option<Value>,
    ) -> Result<bool, String>;
    /// Whether the `meta` interface reads user `id`'s meta for who asks: a
    /// user hidden from them reads as one with no meta (ADR 0022).
    /// `grants` add the users `[users] served` shows them.
    fn shows_user_meta(&self, id: u64, grants: &Grants) -> Result<bool, String>;
    /// The users who asks may see (ADR 0022's visitor rule), which the
    /// `users` and `usermeta` tables' row scopes show (ADR 0025).
    fn shown_users(&self) -> Result<Shown, String>;
    /// Whether a post type is public, so any extension may read it.
    fn public_post_type(&self, post_type: &str) -> bool;
    /// `new WP_Query( $args )`, `statuses` those the extensions registered;
    /// its post types are checked already. Its statements run in `time`
    /// together, past which the query fails, never answers a part of the
    /// posts.
    fn query(&self, args: &Value, statuses: &[OwnStatus], time: Duration) -> Result<Found, String>;
    /// `get_post( $id )`.
    fn post(&self, id: u64) -> Result<Option<Post>, String>;
    /// `wp_schedule_event()`, or `wp_schedule_single_event()` without a
    /// recurrence, for the extension `grants` belong to: a recurrence it
    /// adds is known, and no more than [`crate::grants::MAX_PENDING_EVENTS`]
    /// events of its hooks wait in the `cron` option.
    fn schedule(
        &self,
        grants: &Grants,
        timestamp: i64,
        recurrence: Option<&str>,
        hook: &str,
        args: &[Value],
    ) -> Result<(), String>;
    /// `wp_clear_scheduled_hook( $hook, $args )`: the events removed.
    fn unschedule(&self, hook: &str, args: &[Value]) -> Result<u32, String>;
    /// `wp_next_scheduled( $hook, $args )`.
    fn next_scheduled(&self, hook: &str, args: &[Value]) -> Option<i64>;
    /// `wp_mail()`.
    fn mail(&self, message: &Message) -> Result<bool, String>;
    /// `get_current_user_id()`.
    fn current_user(&self) -> u64;
    /// Whether the user `user` holds the capability `capability`, as
    /// `user_can( $user, $capability )` answers: false for no such user.
    fn user_holds(&self, user: u64, capability: &str) -> bool;
    /// `current_user_can( $capability, ...$args )`: the user's own
    /// capabilities, never more.
    fn user_can(&self, capability: &str, args: &[Value]) -> bool;
    /// Whether the request's writes wait for the nonce and the capability
    /// the extension answering an `admin_action_{$action}` is to check.
    fn hold_writes(&self, unchecked: bool);
    /// `wp_create_nonce( $action )`, made for `guest` in place of a
    /// visitor's user 0 where the extension named one for the action, as a
    /// `nonce_user_logged_out` filter answers; a logged in user's own ID
    /// whatever it is.
    fn create_nonce(&self, action: &str, guest: Option<&str>) -> String;
    /// `wp_verify_nonce( $nonce, $action )`: 1, 2, or 0 when it fails; for
    /// `guest` as [`Site::create_nonce`].
    fn verify_nonce(&self, nonce: &str, action: &str, guest: Option<&str>) -> u8;
    /// `_x( $text, $context, $domain )` in the extension's text domain, or
    /// `__()` without a context.
    fn translate(&self, domain: &str, text: &str, context: Option<&str>) -> String;
    /// `_nx( $single, $plural, $number, $context, $domain )`, or `_n()`.
    fn translate_plural(
        &self,
        domain: &str,
        forms: (&str, &str),
        number: u64,
        context: Option<&str>,
    ) -> String;
    /// `wp_register_script()` or `wp_register_style()` for the extension
    /// `slug`, its `src` a path inside the package's `public/`.
    fn register_asset(&self, slug: &str, asset: &Asset) -> Result<(), String>;
    /// [`Site::register_asset`] of a file of another site, its `src` an
    /// `https://` URL the manifest's `[assets] remote_hosts` approved for a
    /// page of the site (`front`) or an hs-admin screen (`admin`); refused
    /// where the context asking is not approved.
    fn register_remote_asset(
        &self,
        slug: &str,
        asset: &Asset,
        front: bool,
        admin: bool,
    ) -> Result<(), String>;
    /// Whether the request is for an hs-admin screen, neither Ajax's nor
    /// `admin-post.php`'s: where an extension's script runs with the session
    /// of the person looking, which `[admin] scripts` grants (SDK 0.10).
    fn admin_screen(&self) -> bool;
    /// Whether the request is `admin-ajax.php`'s, whose answers hs-admin's
    /// scripts put into the screen that asked.
    fn admin_ajax(&self) -> bool;
    /// `markup` an extension without `[admin] scripts` prints on an hs-admin
    /// screen, through the admin's kses list: the tags `wp_kses_post()`
    /// keeps, with form fields and style sheets, and never a script.
    fn admin_markup(&self, markup: &[u8]) -> Vec<u8>;
    /// `wp_enqueue_script( $handle )` or `wp_enqueue_style( $handle )`.
    fn enqueue(&self, kind: AssetKind, handle: &str) -> Result<(), String>;
    /// `wp_add_inline_script()` or `wp_add_inline_style()`.
    fn add_inline(
        &self,
        kind: AssetKind,
        handle: &str,
        data: &str,
        before: bool,
    ) -> Result<(), String>;
    /// `wp_script_add_data()` or `wp_style_add_data()` (SDK 0.6) of a key
    /// and its value.
    fn add_asset_data(
        &self,
        kind: AssetKind,
        handle: &str,
        data: (&str, &str),
    ) -> Result<bool, String>;
    /// `wp_register_script_module()` for the extension `slug` (SDK 0.9).
    fn script_module(&self, slug: &str, module: &ScriptModule) -> Result<(), String>;
    /// `wp_enqueue_script_module( $id )` (SDK 0.9).
    fn enqueue_script_module(&self, id: &str) -> Result<(), String>;
    /// `wp_interactivity_state()` or `wp_interactivity_config()` of the
    /// store `namespace` (SDK 0.9), `data`, a PHP array, merged into it when
    /// there is any: the store as it is after.
    fn interactivity(
        &self,
        store: Store,
        namespace: &str,
        data: Option<Value>,
    ) -> Result<Value, String>;
    /// Puts the callback `callback` of the extension `slug` at `path` of the
    /// state of `namespace` (SDK 0.10), as PHP keeps a closure there.
    fn derive(&self, slug: &str, namespace: &str, path: &str, callback: u32) -> Result<(), String>;
    /// An asset helper of SDK 0.8, answered as a PHP value.
    fn asset_call(&self, call: &AssetCall) -> Result<Value, String>;
    /// `wp_enqueue_media( array( 'post' => $post ) )` on an hs-admin screen
    /// (SDK 0.9): once a request, an error elsewhere.
    fn enqueue_media(&self, post: Option<u64>) -> Result<(), String>;
    /// `wp_set_script_translations( $handle, $domain, $path )` (SDK 0.6).
    fn set_script_translations(
        &self,
        handle: &str,
        domain: &str,
        path: Option<&str>,
    ) -> Result<bool, String>;
    /// A call of the theme `stylesheet` (SDK 0.3), answered as a PHP value.
    fn theme(&self, stylesheet: &str, call: &ThemeCall) -> Result<Value, String>;
    /// A `context` call (SDK 0.6), answered as a PHP value; a post it reads
    /// must be of a type `readable` accepts.
    fn context(
        &self,
        call: &ContextCall,
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String>;
    /// The users of `list`, or none when no person is acting or theirs may
    /// not list users nor is shown any under `grants`' `[users] served`: an array of them, and with `counted` an array of
    /// those `results` and the `total_users`.
    fn list_users(&self, list: &UserList, grants: &Grants) -> Result<Option<Value>, String>;
    /// `settings_fields( $group )` on the admin page the request serves
    /// (SDK 0.4): its nonce is the current user's.
    fn settings_fields(&self, group: &str) -> Result<Vec<u8>, String>;
    /// What `settings_errors()` prints for `errors`, each its setting, code,
    /// message and type (SDK 0.9): a notice each, as core prints it.
    fn settings_notices(&self, errors: &[(String, String, String, String)]) -> Vec<u8>;
    /// `wp_insert_post( $postarr )` of `new`, its keys, values and grants
    /// checked: the post's ID.
    fn insert_post(&self, postarr: &Value, new: &NewPost) -> Result<u64, String>;
    /// `wp_update_post( $postarr )` of a post of the type `post` names, its
    /// keys, values and grants checked: the post's ID.
    fn update_post(&self, postarr: &Value, post: &SavedPost) -> Result<u64, String>;
    /// `wp_trash_post()`, `wp_untrash_post()` or `wp_delete_post()` of post
    /// `id` of the type `post_type`, `registered` where an extension
    /// registered it: false for no such post.
    fn remove_post(
        &self,
        id: u64,
        of: (&str, Option<&OwnType>),
        removal: Removal,
    ) -> Result<bool, String>;
    /// `wp_untrash_post()` of the page `id`, to a draft: false for no such
    /// page.
    fn untrash_page(&self, id: u64) -> Result<bool, String>;
    /// A date function's answer as PHP's value.
    fn date(&self, call: &DateCall) -> Result<Value, String>;
    /// `get_user_option( $option )` of the current user: none for `false`.
    fn user_option(&self, name: &str) -> Result<Option<Value>, String>;
    /// `update_user_option( get_current_user_id(), $option, $value, $global )`.
    fn update_user_option(&self, name: &str, value: Value, global: bool) -> Result<bool, String>;
    /// Whether the person acting may edit the user `id`, as
    /// `current_user_can( 'edit_user', $id )` answers: themselves, or any
    /// user with `edit_users`, a visitor none. None where nobody acts: in
    /// the cron, `upgrade` and `uninstall`.
    fn edits_user(&self, id: u64) -> Option<bool>;
    /// `wp_update_user( $userdata )` of the user `id` with `fields`, each a
    /// profile field its grant names and its value slashed (SDK 0.9): the
    /// ID, or the code of PHP's `WP_Error`.
    fn update_user(
        &self,
        id: u64,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, String>;
    /// The user `id`'s sign in name changed to `login`, and their sessions
    /// ended: the ID, or the code of the check it failed.
    fn update_login(&self, id: u64, login: &str) -> Result<Result<u64, String>, NotDone>;
    /// `wp_insert_user( $userdata )` of a new account with `role`, one
    /// `grants` creates accounts with, which must hold no more than
    /// [`Grants::modest`] lets it when the account is made; `fields` are
    /// named by the host's list, their values as typed. Counted by the
    /// registration limits. The ID, or the code of PHP's `WP_Error`.
    fn insert_user(
        &self,
        role: &str,
        fields: &[(String, String)],
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone>;
    /// `wp_update_user( $userdata )` of the current user with `fields`, each
    /// one its grant names, its value as typed; `password` is their current one, checked before
    /// a new password, and before a new address for an account that holds
    /// more than [`Grants::modest`] gives.
    fn update_own(
        &self,
        fields: &[(String, String)],
        password: Option<&str>,
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone>;
    /// Whether the current user sent the REST request being answered with
    /// its nonce or a key: false in the hooks of its start, before a route
    /// runs, and for a user the route signed in.
    fn vouched(&self) -> bool;
    /// `wp_update_user( $userdata )` of the user `id`, not the current one,
    /// with `fields`, a `user_email` and a `user_pass` as typed: `denied`
    /// unless the current user may edit users and `id` holds one of `roles`
    /// alone, a role that gives nothing but `read`. The ID, or the code of
    /// PHP's `WP_Error`.
    fn update_customer(
        &self,
        id: u64,
        fields: &[(String, String)],
        roles: &BTreeSet<String>,
    ) -> Result<Result<u64, String>, NotDone>;
    /// `wp_delete_user( $id, $reassign )`: `denied` as
    /// [`Site::update_customer`] is, for who may delete users, or where
    /// `reassign` is no other user. False for no such user.
    fn delete_customer(
        &self,
        id: u64,
        reassign: Option<u64>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, NotDone>;
    /// `wp_signon()` with a name and password as typed through the login
    /// screen's checks and limits, the
    /// cookies set on the request's answer.
    fn sign_on(&self, login: &str, password: &str, remember: bool) -> Result<SignedOn, NotDone>;
    /// `wp_set_current_user( $id )` and `wp_set_auth_cookie( $id, $remember )`;
    /// the caller checks whose session it may start.
    fn start_session(&self, id: u64, remember: bool) -> Result<(), NotDone>;
    /// `wp_logout()`: false where no one is logged in.
    fn log_out(&self) -> Result<bool, NotDone>;
    /// `current_time( $type, $gmt )`.
    fn current_time(&self, kind: &str, gmt: bool) -> Result<Value, String>;
    /// Whether a request's answer is still to be sent, so the cookies and
    /// headers set go with it: not in an action or a cron event.
    fn answers(&self) -> bool;
    /// The kind of request a post write is served in, `[capabilities]
    /// post_writes`' `rest`, `page` or `admin`; none in an action (the
    /// Plugins screen's or the cron's), which the grant does not gate.
    fn serving(&self) -> Option<&'static str>;
    /// Whether no save's hooks run and no extension's transaction is open, so
    /// what commits at once undoes with nothing else.
    fn settled(&self) -> bool;
    /// The superglobals of the request being served, for a read its answer
    /// may vary on, which keeps the page out of the page cache.
    fn superglobals(&self) -> std::sync::Arc<Superglobals>;
    /// The same for a read of what is alike in every request the page cache
    /// takes as one: `REQUEST_URI`, which its key holds, and `$_POST` and
    /// `$_FILES`, which are empty but in a `POST`.
    fn superglobals_alike(&self) -> std::sync::Arc<Superglobals>;
    /// The bytes of the request's file that arrived as `tmp_name`: no file
    /// is written.
    fn uploaded(&self, tmp_name: &str) -> Option<Vec<u8>>;
    /// The table prefix and `$wpdb->get_charset_collate()` (SDK 0.7).
    fn database(&self) -> Result<(String, String), String>;
    /// `dbDelta( $queries )` of `CREATE TABLE` statements of the tables
    /// `own` names (SDK 0.7), on a connection of its own: its answer.
    fn delta(&self, queries: &str, own: &BTreeSet<String>) -> Result<Vec<String>, Unmade>;
    /// `DROP TABLE IF EXISTS` of the own table `name`.
    fn drop_table(&self, name: &str) -> Result<(), String>;
    /// `ALTER TABLE` of a table `own` names (SDK 0.10), on a connection of
    /// its own, stopped after `time`.
    fn alter_table(&self, sql: &str, own: &BTreeSet<String>, time: Duration) -> Result<(), Unmade>;
    /// `TRUNCATE TABLE` of the own table `name`.
    fn truncate_table(&self, name: &str) -> Result<(), String>;
    /// `wp_insert_comment( $commentdata )`, or with `new` `wp_new_comment(
    /// $commentdata, true )`, of data whose keys, types and grants are
    /// checked, texts slashed as PHP takes them, in an action: the new
    /// comment's ID, or the code of PHP's `WP_Error`.
    fn insert_comment(&self, data: &Value, new: bool) -> Result<Result<u64, String>, String>;
    /// `wp_set_comment_status( $id, $status )` of a comment that is there
    /// and the signed in user may moderate (`edit_comment`), `status` one of
    /// `hold`, `approve`, `spam` and `trash`: whether the status changed.
    /// `denied` for no signed in user, a comment of a type core keeps apart
    /// and one the user may not moderate.
    fn set_comment_status(&self, id: u64, status: &str) -> Result<bool, Unkept>;
    /// `wp_spam_comment( $id )` or another [`Mark`] of a comment of a type in
    /// `types`' first list that the signed in user may edit, one of its
    /// second where the site has no trash and [`Mark::Trash`] deletes: false
    /// for no such comment.
    fn mark_comment(
        &self,
        id: u64,
        mark: Mark,
        types: (&BTreeSet<String>, &BTreeSet<String>),
    ) -> Result<bool, Unkept>;
    /// `wp_delete_comment( $id, $force )` of a comment of a type in `kinds`
    /// that the signed in user may edit: false for no such comment.
    fn delete_comment(
        &self,
        id: u64,
        force: bool,
        kinds: &BTreeSet<String>,
    ) -> Result<bool, Unkept>;
    /// A term write of the extension's own taxonomy, in an action.
    fn write_terms(&self, call: &TermCall) -> Result<Termed, String>;
    /// The extension `slug`'s statement, checked against its grants, within
    /// `bounds` (ADR 0025): in an action on the action's connection, else on
    /// the extension's own database account where it has one, or a `SELECT`
    /// on the read session and a write in a transaction of its own.
    fn statement(
        &self,
        slug: &str,
        statement: &CheckedStatement,
        bounds: Bounds,
    ) -> Result<Answer, Unanswered>;
    /// How many writes and table changes the extension `slug`'s statements
    /// and `dbDelta()`, `DROP` and `TRUNCATE` of its own tables made on this
    /// host so far, and the writes other HyScribe processes of the
    /// installation made (the object cache's stamp file): what an `init`
    /// that read its own tables is loaded again by when it changes.
    fn writes(&self, slug: &str) -> u64;
    /// Opens a transaction of the extension `slug`'s, which every database
    /// call runs in until it is committed or rolled back.
    fn begin(&self, slug: &str) -> Result<Begun, String>;
    /// `COMMIT` of what [`Site::begin`] opened.
    fn commit(&self, begun: Begun) -> Result<(), String>;
    /// `ROLLBACK` of what [`Site::begin`] opened.
    fn rollback(&self, begun: Begun);
    /// Adds the declared index to its core table, or drops it: false when
    /// it is there already, or is not there to drop (ADR 0003).
    fn core_index(&self, index: &CoreIndex, add: bool) -> Result<bool, String>;
    /// The columns of the table `table` as `SHOW FULL COLUMNS` lists
    /// them: name, type and collation; the server's error for a table that
    /// is not there.
    fn columns(&self, table: &str) -> Result<Vec<Column>, String>;
    /// Whether the table `table` is there.
    fn has_table(&self, table: &str) -> Result<bool, String>;
    /// `SHOW INDEX FROM table`, each index once: its name, its columns in
    /// order and whether it is unique; the server's error for a table that
    /// is not there.
    fn indexes(&self, table: &str) -> Result<Vec<Index>, String>;
    /// `apply_filters( 'the_content', $post->post_content )` of post `id`, the
    /// global post, as a visitor sees it (its type checked): none for no post.
    fn the_content(&self, id: u64) -> Result<Option<Vec<u8>>, Unread>;
    /// `url_to_postid( $url )` for a visitor, 0 for no post.
    fn url_to_postid(&self, url: &str) -> Result<u64, String>;
    /// A read of an attachment, or a post's thumbnail, as a visitor sees
    /// it, answered as PHP answers it.
    fn attachment(&self, call: &AttachmentCall) -> Result<Value, Unread>;
    /// Whether the main query serves `$query->set( $name, $value )` on
    /// `pre_get_posts` (ADR 0033): why not, for a var or a value it cannot
    /// run as PHP does, given the vars the query holds so far.
    fn main_query_var(
        &self,
        name: &str,
        value: &Value,
        vars: &BTreeMap<String, Value>,
    ) -> Result<(), String>;
    /// The regular file at `path` in a granted uploads folder, opened without
    /// following a link and retained for its download answer.
    fn open_upload(&self, path: &str) -> Option<Opened>;
    /// `bytes`, a file of the extension's package, written as `target`
    /// within the uploads folder where no file is there: whether it was.
    fn place_upload(&self, target: &str, bytes: &[u8]) -> Result<bool, String>;
    /// `wp_handle_upload()` of the file of the request that arrived as
    /// `tmp_name`, kept in `folder` of the uploads folder (the media
    /// library's own year and month folder when empty), once the request's
    /// bounds and the user are checked against `who`: PHP's `error` as the
    /// inner error.
    fn handle_upload(
        &self,
        ask: &UploadAsk,
        folder: &str,
    ) -> Result<Result<Stored, String>, Unkept>;
    /// `bytes` written as the file `name` of `folder`, one of `folders`
    /// (the extension's own, a type of [`crate::PUBLIC_TYPES`]), replacing
    /// the file there and leaving one with the same bytes alone: whether it
    /// was written. `denied` past the files and bytes the extension may
    /// keep in all its folders, `failed` where the site cannot.
    fn put_public(
        &self,
        at: (&str, &str),
        bytes: &[u8],
        folders: &[String],
    ) -> Result<bool, Unkept>;
    /// The file `name` of `folder` deleted if a plain file is there: whether
    /// one was.
    fn delete_public(&self, folder: &str, name: &str) -> Result<bool, Unkept>;
    /// At most `limit` bytes from `offset` of the file `wp_handle_upload`
    /// runs over: none outside that filter.
    fn handled_contents(&self, offset: u64, limit: usize) -> Option<Vec<u8>>;
    /// `wp_handle_sideload()` of `bytes` as the file `name`, kept in `folder`
    /// of the uploads folder (one the manifest grants) as an upload is: the
    /// request's own bounds checked, no user's `unfiltered_html` or
    /// `unfiltered_upload` counted, PHP's `error` as the inner error.
    fn sideload(
        &self,
        folder: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> Result<Result<Stored, String>, Unkept>;
    /// `media_handle_upload()` of that file attached to post `post`, 0 for
    /// none: the attachment's ID, or the `WP_Error`'s message.
    fn media_handle_upload(
        &self,
        ask: &UploadAsk,
        post: u64,
    ) -> Result<Result<u64, String>, Unkept>;
    /// `wp_insert_attachment( $attachment, $file )` of `file` within the
    /// uploads folder, the fields checked: the attachment's ID.
    fn insert_attachment(&self, attachment: &Value, file: &str) -> Result<u64, String>;
    /// `wp_generate_attachment_metadata()` of the attachment `id` of `file`,
    /// saved by `wp_update_attachment_metadata()`: the metadata.
    fn attachment_metadata(&self, id: u64, file: &str) -> Result<Value, String>;
    /// `wp_mkdir_p()` of `folder` within the uploads folder, then its
    /// `index.html`, empty, and its `.htaccess` of `htaccess`, each where
    /// missing.
    fn protect_folder(&self, folder: &str, htaccess: &str) -> Result<(), String>;
    /// The picture of `edit` with its steps made and saved: `save()`'s
    /// array for a file, or the new attachment's ID.
    fn edit_image(&self, edit: &ImageEdit) -> Result<Value, Unedited>;
    /// A call on the files the extension keeps in a folder of its own in
    /// the uploads folder (SDK 0.9), its folder and name checked against
    /// its grants.
    fn keep(&self, call: &KeptCall) -> Result<Kept, String>;
}

/// An edit of a picture (SDK 0.9), its grants checked.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageEdit {
    /// The picture.
    pub source: ImageSource,
    /// The editor's calls, in order.
    pub steps: Vec<Step>,
    /// Where the result goes.
    pub target: ImageTarget,
    /// The time left to it: no step begins after it.
    pub time: Duration,
}

/// The picture an edit reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageSource {
    /// An attachment's file, by the attachment's ID.
    Attachment(u64),
    /// A file within the uploads folder the manifest grants.
    File(String),
}

/// Where an edit's result goes.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageTarget {
    /// A new file within the uploads folder the manifest grants.
    File(String),
    /// A new attachment, its file in the uploads folder of the month.
    Attachment {
        /// Its `$attachment` fields, checked.
        fields: Value,
        /// The file's name, none for the picture's with its new size.
        name: Option<String>,
    },
}

/// Why an edit saved nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unedited {
    /// The `WP_Error` PHP answers: its code.
    Error(String),
    /// A picture or a call the user may not have (`sdk-error.denied`).
    Hidden(String),
    /// An argument the site does not take (`sdk-error.invalid`).
    Invalid(String),
    /// The site could not do it (`sdk-error.failed`).
    Failed(String),
}

/// A call of the `files` interface on the files an extension keeps: a
/// folder of `[uploads] folders` and where a file lies within it, its name
/// or `sub/name` one sub folder down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeptCall {
    /// The files of a folder, or of its sub folder.
    List(String, Option<String>),
    /// The folder, the name, the first byte and the most bytes to read.
    Read(String, String, u64, u32),
    /// The folder, the name, the bytes and whether to start the file over.
    Append(String, String, Vec<u8>, bool),
    /// The folder, the name and the `tmp_name` of an uploaded file of the
    /// request, kept under that name where none is kept.
    Take(String, String, String),
    /// The folder and the name of the file to delete.
    Remove(String, String),
}

/// What a [`KeptCall`] answers: the field its call fills, the others empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// A list's files: each name, size and modification time.
    pub entries: Vec<(String, u64, u64)>,
    /// A read's bytes.
    pub bytes: Vec<u8>,
    /// A write's file size after it.
    pub size: u64,
    /// Whether a removal deleted a file.
    pub removed: bool,
}

/// Whose files of a request an extension keeps (`[uploads] handle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uploaders {
    /// Those of signed in users who may upload files.
    pub users: bool,
    /// Anyone's, visitors included.
    pub visitors: bool,
}

/// A file of the request to keep, and who the extension may keep files of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadAsk {
    /// `$_FILES`' `tmp_name` of the file.
    pub tmp_name: String,
    /// Whose files the manifest lets it keep.
    pub who: Uploaders,
}

/// What `wp_handle_upload()` answers of a file it kept: where it is within
/// the uploads folder, its URL and its type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    /// `file`, relative to the uploads folder.
    pub file: String,
    /// `url`.
    pub url: String,
    /// `type`.
    pub mime: String,
}

/// A comment marked as spam or trashed, its status kept, or put back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// `wp_spam_comment()`.
    Spam,
    /// `wp_unspam_comment()`.
    Unspam,
    /// `wp_trash_comment()`.
    Trash,
    /// `wp_untrash_comment()`.
    Untrash,
}

/// Why a file of the request was not kept, whatever PHP says of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unkept {
    /// What the request or the user may not do (`sdk-error.denied`).
    Denied(String),
    /// What could not be done (`sdk-error.failed`).
    Failed(String),
}

/// A call of the `attachments` interface, its arguments checked.
#[derive(Clone, Debug, PartialEq)]
pub enum AttachmentCall {
    /// `attachment_url_to_postid( $url )`.
    UrlToPostid(String),
    /// `wp_get_attachment_url( $id )`.
    Url(u64),
    /// `wp_get_attachment_image_src( $id, $size )`: a size's name, or a
    /// list of a width and a height.
    ImageSrc(u64, Value),
    /// `wp_get_attachment_metadata( $id )`.
    Metadata(u64),
    /// `get_post_thumbnail_id( $post )`.
    ThumbnailId(u64),
    /// `wp_get_attachment_image( $id, $size, false, $attr )`, `$attr` the
    /// attributes' names and values.
    Image(u64, Value, Vec<(String, Vec<u8>)>),
}

/// What a sign in answers: the user's ID, or the code and the message, as
/// markup, of each error of PHP's `WP_Error`.
pub type SignedOn = Result<u64, Vec<(String, String)>>;

/// Why an account call did nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotDone {
    /// What the extension may not do (`sdk-error.denied`).
    Denied(String),
    /// The site could not do it (`sdk-error.failed`).
    Failed(String),
}

/// Why a read the visitor's view bounds answered nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// What a visitor does not see (`sdk-error.denied`).
    Hidden(String),
    /// The site could not read it (`sdk-error.failed`).
    Failed(String),
}

/// A table's column as `SHOW FULL COLUMNS` lists it: its name, its type and
/// its collation, none for a column without one.
pub type Column = (String, String, Option<String>);

/// A table's index as `SHOW INDEX` lists it: its name, its columns in order
/// and whether it is unique.
pub type Index = (String, Vec<String>, bool);

/// Why `dbDelta()` made nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unmade {
    /// A statement the reader refuses (`sdk-error.invalid`).
    Invalid(String),
    /// The database could not be reached (`sdk-error.failed`).
    Failed(String),
}
