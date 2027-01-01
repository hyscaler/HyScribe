// SPDX-License-Identifier: AGPL-3.0-or-later

//! `edit.php`: the posts list, `WP_Posts_List_Table`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_kses::{esc_attr, esc_html, esc_textarea, esc_url};
use hyscribe_model::hooks;
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter, Term, User};
use hyscribe_phpser::{
    Key, Maybe, Value, absint, add_query_arg, addslashes, is_empty_string, maybe_unserialize,
    remove_query_arg, urldecode,
};
use hyscribe_render::date::{self, Zone};
use hyscribe_render::formatting::{convert_chars, ent2ncr, sanitize_text_field, wptexturize};
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::post::post_format_string;
use hyscribe_render::post::{admin_title, password_required_in_admin, wp_post};
use hyscribe_render::{
    Walk, number_format, order_by, sticky_posts, user_avatar, walk, wp_trim_words,
};

use crate::admin_bar::{About, BarSite, BarView, Browser};
use crate::assets::Urls;
use crate::list_table::{
    Bulk, Column, Order, Sort, View, bulk_menu, column_headers, fill, months_dropdown,
    ordered_search_box, pagination, query_subtitle, row_actions,
    screen_options as list_screen_options, selected as selected_if, table_description, view_items,
    view_links, without_referer, wp_nonce_field,
};
use crate::login::set_url_scheme;
use crate::menu::Screen;
use crate::menu::esc_link;
use crate::own_types::{Labels, OwnTaxonomy, OwnType};
use crate::page::{Extras, HelpTab, Page, PageMenu, page_menu, page_with_menu, wp_admin_notice};
use crate::page::{PageSite, user_setting};
use crate::text;

/// A meta box an extension adds to the editor, as `add_meta_box()` takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtBox {
    /// The box's id.
    pub id: String,
    /// Its title, markup.
    pub title: String,
    /// `normal`, `side` or `advanced`.
    pub context: String,
    /// `high`, `core`, `default`, `low` or `sorted`.
    pub priority: String,
    /// Whether core registers its comments', slug and author's boxes after it.
    pub early: bool,
}

/// What the posts list asks of the site about its posts.
pub trait PostsSite: PageSite {
    /// `current_user_can( $cap, $post->ID )`.
    fn can_post(&self, cap: &str, post: &Post) -> bool;
    /// `current_user_can( $cap, $id )` of a user or a term.
    fn can_for(&self, cap: &str, id: u64) -> bool;
    /// `get_permalink( $post )`.
    fn permalink(&self, post: &Post) -> String;
    /// The site's time zone and the time now.
    fn clock(&self) -> (Zone, i64);
    /// `get_option( $name )`, as stored.
    fn option(&self, name: &str) -> Option<Vec<u8>>;
    /// `get_theme_mods()` of the active theme.
    fn theme_mods(&self) -> Value {
        hyscribe_render::theme::mods(
            &self.stylesheet(),
            |name| self.option(name),
            || self.active_theme().name(),
            |_| {},
        )
    }
    /// `wp_max_upload_size()`: `UPLOAD_MAX_SIZE`, in bytes.
    fn max_upload_size(&self) -> u64;
    /// The sizes the theme and the extensions add with `add_image_size()`.
    fn added_image_sizes(&self) -> Vec<hyscribe_model::image_sizes::AddedSize>;
    /// `get_post_class( $class, $post )` in the admin, joined by spaces.
    fn post_class(&self, class: &str, post: &Post) -> String;
    /// `get_the_terms( $post, $taxonomy )`.
    fn post_terms(&self, post: &Post, taxonomy: &str) -> Vec<Term>;
    /// `get_post_meta( $post->ID, $key, true )`, as stored.
    fn meta(&self, post: &Post, key: &str) -> Option<Vec<u8>>;
    /// `get_userdata( $id )`.
    fn userdata(&self, id: u64) -> Option<User>;
    /// `get_pending_comments_num( $post->ID )`.
    fn pending_comments(&self, post: &Post) -> u64;
    /// The meta boxes the extensions add to the editor of `post` (SDK 0.10),
    /// as `$wp_meta_boxes` holds them after `add_meta_boxes` and
    /// `add_meta_boxes_{$post_type}`: in the order added, `priority` as
    /// added.
    fn extension_boxes(&self, post: &Post) -> Vec<ExtBox>;
    /// What the callback of the extension's meta box `id` prints for `post`;
    /// none for a box whose callback failed, which is left out.
    fn extension_box(&self, post: &Post, id: &str) -> Option<String>;
    /// `get_the_excerpt( $post )`.
    fn excerpt(&self, post: &Post) -> Vec<u8>;
    /// Every term of `taxonomy`, by name.
    fn terms(&self, taxonomy: &str) -> Vec<Term>;
    /// The IDs of the ten terms of `taxonomy` with the most posts.
    fn popular_terms(&self, taxonomy: &str) -> Vec<u64>;
    /// The users who have `cap`, by display name, as `wp_dropdown_users( [ 'capability' => ... ] )` lists them.
    fn authors(&self, cap: &str) -> Vec<User>;
    /// The slugs of `get_theme_support( 'post-formats' )`, for the Format dropdown.
    fn post_formats(&self) -> &[&'static str];
    /// The posts `query` selects and how many it matches on every page.
    fn list_posts(&self, query: &PostQuery) -> (Vec<Post>, u64);
    /// [`PostsSite::list_posts`] of the list screen for `args`, its query
    /// `page` as the extensions' hooks change it.
    fn screen_posts(&self, args: &ListArgs, page: ScreenQuery) -> Screened {
        let _ = args;
        let (posts, found) = self.list_posts(&page.query);
        Screened {
            posts,
            found,
            answered: false,
        }
    }
    /// `wp_count_posts( $post_type, 'readable' )`: the posts of each status,
    /// private ones only by `private_author` when given.
    fn status_counts(&self, post_type: &str, private_author: Option<u64>) -> Vec<(String, u64)>;
    /// The user's posts of `post_type` the All list shows.
    fn own_posts(&self, post_type: &str) -> u64;
    /// The posts of `post_type` among `ids` neither trashed nor auto-drafts.
    fn sticky_count(&self, post_type: &str, ids: &[u64]) -> u64;
    /// The years and months with posts of `post_type`, newest first: of the
    /// trashed ones when `trash`, else of the others.
    fn months(&self, post_type: &str, trash: bool) -> Vec<(u32, u32)>;
    /// `get_post( $id )`, of any type and status.
    fn post(&self, id: u64) -> Option<Post>;
    /// `get_page_templates( null, $post_type )`: each template's slug and
    /// title, by title.
    fn page_templates(&self, post_type: &str) -> Vec<(String, String)>;
    /// Whether `EMPTY_TRASH_DAYS` is not 0: at 0, posts and comments are
    /// deleted without the Trash.
    fn uses_trash(&self) -> bool;
}

/// A post type the list shows: posts, pages or an extension's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostType {
    /// Its name.
    pub name: Cow<'static, str>,
    /// An extension's type as registered; none for posts and pages.
    own: Option<Arc<OwnType>>,
}

/// Posts.
pub const POST: PostType = PostType {
    name: Cow::Borrowed("post"),
    own: None,
};

/// Pages, which nest and have an order.
pub const PAGE: PostType = PostType {
    name: Cow::Borrowed("page"),
    own: None,
};

impl Default for PostType {
    fn default() -> Self {
        POST
    }
}

/// What `add_post_type_support()` gives posts and pages.
const POST_SUPPORTS: [&str; 10] = [
    "title",
    "editor",
    "author",
    "thumbnail",
    "excerpt",
    "trackbacks",
    "custom-fields",
    "comments",
    "revisions",
    "post-formats",
];
const PAGE_SUPPORTS: [&str; 8] = [
    "title",
    "editor",
    "author",
    "thumbnail",
    "page-attributes",
    "custom-fields",
    "comments",
    "revisions",
];

impl PostType {
    /// The type behind a `post_type` query value: posts, pages, or one of
    /// `own` with a screen of its own; `None` for any other.
    pub fn named(name: &[u8], own: Vec<OwnType>) -> Option<Self> {
        if let Some(core) = [POST, PAGE]
            .into_iter()
            .find(|kind| kind.name.as_bytes() == name)
        {
            return Some(core);
        }
        let own = own
            .into_iter()
            .find(|kind| kind.show_ui && kind.name.as_bytes() == name)?;
        Some(PostType {
            name: Cow::Owned(own.name.clone()),
            own: Some(Arc::new(own)),
        })
    }

    /// The type an extension registered, none for posts and pages.
    pub fn own(&self) -> Option<&OwnType> {
        self.own.as_deref()
    }

    /// `is_post_type_hierarchical()`.
    pub(crate) fn hierarchical(&self) -> bool {
        self.own
            .as_ref()
            .map_or(*self == PAGE, |own| own.hierarchical)
    }

    /// Its labels.
    pub(crate) fn labels(&self) -> Labels {
        self.own.as_ref().map_or_else(
            || Labels::defaults(self.hierarchical()),
            |own| own.labels.clone(),
        )
    }

    /// `post_type_supports()`.
    pub(crate) fn supports(&self, feature: &str) -> bool {
        match &self.own {
            Some(own) => own.supports(feature),
            None if *self == PAGE => PAGE_SUPPORTS.contains(&feature),
            None => POST_SUPPORTS.contains(&feature),
        }
    }

    /// The taxonomies of its list and Quick Edit, in the order registered:
    /// on posts and pages core's, then the extensions'.
    pub fn taxonomies(&self) -> Vec<OwnTaxonomy> {
        if let Some(own) = &self.own {
            return own.taxonomies.clone();
        }
        let core = ["category", "post_tag"].into_iter();
        let core = core.filter(|_| *self == POST).filter_map(OwnTaxonomy::core);
        let own = hyscribe_model::hooks::taxonomies();
        let own = own
            .iter()
            .filter(|own| own.object_types.iter().any(|name| *name == self.name))
            .map(|own| OwnTaxonomy::registered(&own.name, &own.args));
        core.chain(own).collect()
    }

    /// Whether the toolbar links to what its screens show.
    pub(crate) fn in_admin_bar(&self) -> bool {
        let shown = |own: &Arc<OwnType>| own.public && own.in_admin_bar;
        self.own.as_ref().is_none_or(shown)
    }

    /// `public`.
    pub(crate) fn public(&self) -> bool {
        self.own.as_ref().is_none_or(|own| own.public)
    }

    /// `is_post_type_viewable()`.
    pub(crate) fn viewable(&self) -> bool {
        self.own.as_ref().is_none_or(|own| own.viewable)
    }

    /// The registered capability, including core's defaults for posts and pages.
    pub(crate) fn cap(&self, cap: &str) -> String {
        match &self.own {
            Some(own) => own.cap(cap),
            None => hyscribe_auth::caps::post_type_cap(&self.name, cap).unwrap_or_default(),
        }
    }

    /// The screen's file: `edit.php` for posts, else with the type.
    pub(crate) fn file(&self, file: &str) -> String {
        if *self == POST {
            file.to_string()
        } else {
            format!("{file}?post_type={}", self.name)
        }
    }
}

/// `_draft_or_post_title()`: the title, escaped, or `(no title)`.
pub(crate) fn draft_or_post_title(post: &Post) -> String {
    let title = admin_title(post);
    if is_empty_string(&title) {
        "(no title)".to_string()
    } else {
        esc_html(&title)
    }
}

/// `is_sticky( $post->ID )`.
pub(crate) fn is_sticky(site: &dyn PostsSite, post: &Post) -> bool {
    sticky_posts(&site.option("sticky_posts").unwrap_or_default()).contains(&post.id)
}

/// `get_the_excerpt()` trimmed to 15 words, for a post without a title the
/// user may read, in the compact view.
fn no_title_excerpt(site: &dyn PostsSite, post: &Post, excerpt: bool) -> String {
    if excerpt
        || !admin_title(post).is_empty()
        || password_required_in_admin(post)
        || !site.can_post("read_post", post)
    {
        return String::new();
    }
    esc_html(&wp_trim_words(&site.excerpt(post), 15, b"&hellip;"))
}

/// The post's title for its labels: with part of its excerpt if it has
/// none, the excerpt wrapped as `column_title()` shows it.
fn labelled_title(site: &dyn PostsSite, post: &Post, wrap: bool, extended: bool) -> String {
    let mut title = draft_or_post_title(post);
    let excerpt = no_title_excerpt(site, post, extended);
    if !excerpt.is_empty() {
        title.push(' ');
        if wrap {
            title.push_str(&format!(
                "<span class=\"trimmed-post-excerpt\">{excerpt}</span>"
            ));
        } else {
            title.push_str(&excerpt);
        }
    }
    title
}

/// `column_cb()`.
fn column_cb(site: &dyn PostsSite, post: &Post, excerpt: bool) -> String {
    if !site.can_post("edit_post", post) {
        return String::new();
    }
    let id = post.id;
    let title = labelled_title(site, post, false, excerpt);
    format!(
        "\t\t\t<input id=\"cb-select-{id}\" type=\"checkbox\" name=\"post[]\" value=\"{id}\" />\n\t\t\t<label for=\"cb-select-{id}\">\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\tSelect {title}\t\t\t\t</span>\n\t\t\t</label>\n\t\t\t<div class=\"locked-indicator\">\n\t\t\t\t<span class=\"locked-indicator-icon\" aria-hidden=\"true\"></span>\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t&#8220;{title}&#8221; is locked\t\t\t\t</span>\n\t\t\t</div>\n\t\t\t"
    )
}

/// `get_post_states()` in the posts list filtered by `filter`, whose own
/// state goes unsaid, with the `display_post_states` filters, whose answer
/// is markup.
pub(crate) fn post_states(site: &dyn PostsSite, post: &Post, filter: &str) -> Vec<String> {
    let mut states: Vec<(&str, &str)> = Vec::new();
    if !post.password.is_empty() {
        states.push(("protected", "Password protected"));
    }
    let customized = || {
        site.meta(post, "_customize_changeset_uuid")
            .is_some_and(|v| !v.is_empty())
    };
    match post.status.as_str() {
        "private" if filter != "private" => states.push(("private", "Private")),
        // `$post_states[]`: the first integer key.
        "draft" | "trash" if customized() => states.push(("0", "Customization Draft")),
        "draft" if filter != "draft" => states.push(("draft", "Draft")),
        "pending" if filter != "pending" => states.push(("pending", "Pending")),
        _ => {}
    }
    if is_sticky(site, post) {
        states.push(("sticky", "Sticky"));
    }
    if post.status == "future" {
        states.push(("scheduled", "Scheduled"));
    }
    let is = |option: &str| {
        Value::String(site.option(option).unwrap_or_default()).to_int() == post.id as i64
    };
    if site.option("show_on_front").as_deref() == Some(b"page") {
        if is("page_on_front") {
            states.push(("page_on_front", "Front Page"));
        }
        if is("page_for_posts") {
            states.push(("page_for_posts", "Posts Page"));
        }
    }
    if is("wp_page_for_privacy_policy") {
        states.push(("page_for_privacy_policy", "Privacy Policy Page"));
    }
    let labels = || -> Vec<String> {
        let labels = states.iter().map(|(_, label)| (*label).to_owned());
        labels.collect()
    };
    let hook = "display_post_states";
    if !hooks::has_filter(hook) {
        return labels();
    }
    let pairs: Vec<(String, String)> = states
        .iter()
        .map(|(key, label)| ((*key).to_owned(), (*label).to_owned()))
        .collect();
    let args = || vec![hook_post(post)];
    let answer = hooks::apply_filters_taking_any(hook, php_array(&pairs), args);
    answered_states(&answer).unwrap_or_else(labels)
}

/// The most states, and bytes of one, an extension's `display_post_states`
/// answer may give, as `display_media_states`'s.
const MAX_STATES: usize = 64;
const MAX_STATE_LEN: usize = 1024;

/// The labels of a `display_post_states` answer: none for an empty one, as
/// PHP's `empty()` reads it, the values of an array that are not arrays
/// themselves, and `None` for any other answer or one past the bounds.
fn answered_states(answer: &Value) -> Option<Vec<String>> {
    let Some(items) = answer.as_array() else {
        return answer.is_empty().then(Vec::new);
    };
    let labels: Vec<String> = items
        .iter()
        .filter(|(_, label)| label.as_array().is_none())
        .map(|(_, label)| text(&label.to_php_string()))
        .collect();
    let fits = labels.len() <= MAX_STATES && labels.iter().all(|l| l.len() <= MAX_STATE_LEN);
    fits.then_some(labels)
}

/// `_post_states( $post )`.
pub(crate) fn post_states_html(site: &dyn PostsSite, post: &Post, filter: &str) -> String {
    let states = post_states(site, post, filter);
    if states.is_empty() {
        return String::new();
    }
    let count = states.len();
    let spans: String = states
        .iter()
        .enumerate()
        .map(|(i, state)| {
            let suffix = if i + 1 < count { ", " } else { "" };
            format!("<span class='post-state'>{state}{suffix}</span>")
        })
        .collect();
    format!(" &mdash; {spans}")
}

/// `get_edit_post_link( $post->ID )`.
pub(crate) fn edit_link(site: &dyn PostsSite, post: &Post) -> String {
    BarSite::admin_url(site, &format!("post.php?post={}&amp;action=edit", post.id))
}

/// `get_inline_data( $post )`: the Quick Edit form's values, for a post
/// of `kind` the user may edit.
fn inline_data(site: &dyn PostsSite, kind: &PostType, post: &Post) -> String {
    let id = post.id;
    let stored = |format: &str| date::format(format, &post.date, Zone::Utc);
    let template = site.meta(post, "_wp_page_template").unwrap_or_default();
    let mut out = format!(
        "\n<div class=\"hidden\" id=\"inline_{id}\">\n\t<div class=\"post_title\">{}</div>\n\t<div class=\"post_name\">{}</div>\n\t<div class=\"post_author\">{}</div>\n\t<div class=\"comment_status\">{}</div>\n\t<div class=\"ping_status\">{}</div>\n\t<div class=\"_status\">{}</div>\n\t<div class=\"jj\">{}</div>\n\t<div class=\"mm\">{}</div>\n\t<div class=\"aa\">{}</div>\n\t<div class=\"hh\">{}</div>\n\t<div class=\"mn\">{}</div>\n\t<div class=\"ss\">{}</div>\n\t<div class=\"post_password\">{}</div>",
        text(&esc_textarea(hyscribe_phpser::php_trim(&post.title))),
        text(&esc_textarea(&urldecode(&post.name))),
        post.author,
        esc_html(post.comment_status.as_bytes()),
        esc_html(post.ping_status.as_bytes()),
        esc_html(post.status.as_bytes()),
        stored("d"),
        stored("m"),
        stored("Y"),
        stored("H"),
        stored("i"),
        stored("s"),
        esc_html(&post.password),
    );
    if kind.hierarchical() {
        out.push_str(&format!("<div class=\"post_parent\">{}</div>", post.parent));
    }
    out.push_str(&format!(
        "<div class=\"page_template\">{}</div>",
        if template.is_empty() {
            "default".to_string()
        } else {
            esc_html(&template)
        }
    ));
    if kind.supports("page-attributes") {
        out.push_str(&format!(
            "<div class=\"menu_order\">{}</div>",
            post.menu_order
        ));
    }
    for taxonomy in kind.taxonomies() {
        if !taxonomy.show_in_quick_edit {
            continue;
        }
        let terms = site.post_terms(post, &taxonomy.name);
        let name = &taxonomy.name;
        if taxonomy.hierarchical {
            let ids: Vec<String> = terms.iter().map(|term| term.id.to_string()).collect();
            out.push_str(&format!(
                "<div class=\"post_category\" id=\"{name}_{id}\">{}</div>",
                ids.join(",")
            ));
        } else {
            // `get_terms_to_edit()`: the names, `esc_attr()`ed and comma separated.
            let names: Vec<&[u8]> = terms.iter().map(|term| term.name.as_slice()).collect();
            let names = esc_attr(&names.join(&b","[..]));
            out.push_str(&format!(
                "<div class=\"tags_input\" id=\"{name}_{id}\">{}</div>",
                esc_html(names.replace(',', ", ").as_bytes())
            ));
        }
    }
    if !kind.hierarchical() {
        out.push_str(&format!(
            "<div class=\"sticky\">{}</div>",
            if is_sticky(site, post) { "sticky" } else { "" }
        ));
    }
    if kind.supports("post-formats") {
        let format = post_format(site, post).unwrap_or_default();
        out.push_str(&format!(
            "<div class=\"post_format\">{}</div>",
            esc_html(format.as_bytes())
        ));
    }
    out.push_str("</div>");
    out
}

/// `get_post_format( $post )` of a post whose type has formats.
pub(crate) fn post_format(site: &dyn PostsSite, post: &Post) -> Option<String> {
    let terms = site.post_terms(post, "post_format");
    let format = text(&terms.first()?.slug).replace("post-format-", "");
    Some(format).filter(|format| !is_empty_string(format.as_bytes()))
}

/// `get_post_ancestors( $post )`: its parent's ID, then theirs, until one
/// is missing or repeats.
fn ancestors(lookup: &dyn Fn(u64) -> Option<Post>, post: &Post) -> Vec<u64> {
    if post.parent == 0 || post.parent == post.id {
        return Vec::new();
    }
    let mut ids = vec![post.parent];
    while let Some(ancestor) = ids.last().and_then(|id| lookup(*id)) {
        let up = ancestor.parent;
        if up == 0 || up == post.id || ids.contains(&up) {
            break;
        }
        ids.push(up);
    }
    ids
}

/// `wp_check_post_lock()`: the other user whose edit lock on `post` is
/// fresh.
pub fn lock_holder(site: &dyn PostsSite, post: &Post) -> Option<User> {
    let raw = site.meta(post, "_edit_lock")?;
    let lock = hyscribe_model::post_lock::PostLock::read(&raw)?;
    let holder = lock.holder.unwrap_or_else(|| {
        let last = site.meta(post, "_edit_last").unwrap_or_default();
        hyscribe_model::post_lock::user_id(&last)
    });
    let user = site.userdata(holder)?;
    let window = hooks::apply_filters("wp_check_post_lock_window", 150_i64, &[]);
    (lock.fresh(site.clock().1, window) && holder != site.user_id()).then_some(user)
}

/// `get_preview_post_link( $post, $args )` of `post`, linked at `permalink`,
/// with the `preview_post_link` filters.
pub fn preview_link(
    site: &dyn PostsSite,
    post: &Post,
    permalink: &str,
    args: &[(&[u8], Option<&[u8]>)],
) -> Vec<u8> {
    let link = Value::String(preview_address(site, permalink, args));
    let given = || vec![hook_post(post)];
    hooks::apply_filters_taking_any("preview_post_link", link, given).to_php_string()
}

/// The link [`preview_link`] filters: in the admin's scheme, which is HTTPS
/// with an HTTPS site URL.
pub fn preview_address(
    site: &dyn PostsSite,
    permalink: &str,
    args: &[(&[u8], Option<&[u8]>)],
) -> Vec<u8> {
    let ssl = Urls::site_url(site)
        .to_ascii_lowercase()
        .starts_with("https:");
    let link = set_url_scheme(permalink, if ssl { "https" } else { "http" });
    let args = [args, &[(b"preview", Some(b"true"))]].concat();
    add_query_arg(&args, link.as_bytes())
}

/// What the lists call a post the user may not read.
pub(crate) const PRIVATE_POST: &str = "(Private post)";

/// `the_title` of a listed post's `parent` with the list's `esc_html`
/// filter. PHP gives it to a user who may not read the parent too.
fn parent_title(site: &dyn PostsSite, parent: &Post) -> String {
    match site.can_post("read_post", parent) {
        true => esc_html(&admin_title(parent)),
        false => PRIVATE_POST.into(),
    }
}

/// `_column_title()` and `column_title()` with the row actions; a tree's
/// page at `level` 0 with a parent is padded to its depth and names it.
fn column_title(
    site: &dyn PostsSite,
    (kind, post): (&PostType, &Post),
    (classes, primary): (&str, bool),
    filter: &str,
    excerpt: bool,
    (level, lock): (Level, Option<&User>),
) -> String {
    let aria_label = if is_empty_string(&post.title) {
        "no title".to_string()
    } else {
        esc_attr(&post.title)
    };
    let mut out = format!(
        "<th scope=\"row\" class=\"{classes} page-title\" data-colname=\"Title\" aria-label=\"{aria_label}\">"
    );
    let (Level::Flat(mut depth) | Level::Tree(mut depth)) = level;
    let mut parent_name = None;
    if matches!(level, Level::Tree(0)) {
        // The ancestors there are, which PHP walks forever round a loop.
        let found: Vec<Post> = ancestors(&|id| site.post(id), post)
            .into_iter()
            .map_while(|id| site.post(id))
            .collect();
        depth += found.len();
        parent_name = found.first().map(|parent| parent_title(site, parent));
    }
    let editable = site.can_post("edit_post", post) && post.status != "trash";
    if editable {
        let (avatar, text) = lock.map_or_else(Default::default, |holder| {
            let avatar = user_avatar(&|name| site.option(name), holder, 18);
            let name = String::from_utf8_lossy(&holder.display_name);
            (
                avatar,
                esc_html(format!("{name} is currently editing").as_bytes()),
            )
        });
        out.push_str(&format!(
            "<div class=\"locked-info\"><span class=\"locked-avatar\">{}</span> <span class=\"locked-text\">{text}</span></div>\n",
            String::from_utf8_lossy(&avatar)
        ));
    }
    let pad = "<span aria-hidden=\"true\">&#8212;</span> ".repeat(depth);
    let (described_by, linked, unlinked) = match site.post(post.parent) {
        Some(parent) => {
            let id = format!("post-hierarchy-{}", post.id);
            let child_of = format!(
                "Child of {}",
                text(&hyscribe_kses::wp_strip_all_tags(
                    parent_title(site, &parent).as_bytes(),
                    false
                ))
            );
            let child_of = esc_html(child_of.as_bytes());
            (
                format!(" aria-describedby=\"{id}\""),
                format!("<span id=\"{id}\" class=\"hidden\">{child_of}</span>"),
                format!("<span id=\"{id}\" class=\"screen-reader-text\"> ({child_of})</span>"),
            )
        }
        None => Default::default(),
    };
    let title = labelled_title(site, post, true, excerpt);
    out.push_str("<strong>");
    if editable {
        out.push_str(&format!(
            "{pad}<a class=\"row-title\" href=\"{}\"{described_by}>{title}</a>{linked}",
            edit_link(site, post)
        ));
    } else {
        out.push_str(&format!("{pad}<span>{title}{unlinked}</span>"));
    }
    out.push_str(&post_states_html(site, post, filter));
    if let Some(name) = parent_name {
        out.push_str(&format!(" | Parent Page: {}", esc_html(name.as_bytes())));
    }
    out.push_str("</strong>\n");
    if excerpt && post.post_type != "page" && site.can_post("read_post", post) {
        let text = esc_html(&site.excerpt(post));
        if !password_required_in_admin(post) {
            out.push_str(&text);
        } else {
            out.push_str(&format!(
                "<span class=\"protected-post-excerpt\">{text}</span>"
            ));
        }
    }
    if site.can_post("edit_post", post) {
        out.push_str(&inline_data(site, kind, post));
    }
    if primary {
        out.push_str(&post_row_actions(site, kind, post, excerpt));
    }
    out.push_str("</th>");
    out
}

/// `handle_row_actions()` of the primary column, through
/// `post_row_actions`, or `page_row_actions` for a hierarchical type.
fn post_row_actions(site: &dyn PostsSite, kind: &PostType, post: &Post, excerpt: bool) -> String {
    let title = draft_or_post_title(post);
    let can_edit = site.can_post("edit_post", post);
    let mut actions: Vec<(String, String)> = Vec::new();
    let mut push = |action: &str, link: String| actions.push((action.into(), link));
    if can_edit && post.status != "trash" {
        push(
            "edit",
            format!(
                "<a href=\"{}\" aria-label=\"{}\">Edit</a>",
                edit_link(site, post),
                esc_attr(format!("Edit &#8220;{title}&#8221;").as_bytes())
            ),
        );
        push(
            "inline hide-if-no-js",
            format!(
                "<button type=\"button\" class=\"button-link editinline\" aria-label=\"{}\" aria-expanded=\"false\">Quick&nbsp;Edit</button>",
                esc_attr(format!("Quick edit &#8220;{title}&#8221; inline").as_bytes())
            ),
        );
    }
    if site.can_post("delete_post", post) {
        let id = post.id;
        let link = |action: &str| {
            let nonce = site.nonce(&format!("{action}-post_{id}"));
            let link = format!("post.php?post={id}&amp;action={action}&amp;_wpnonce={nonce}");
            BarSite::admin_url(site, &link)
        };
        let trashed = post.status == "trash";
        if trashed {
            push(
                "untrash",
                format!(
                    "<a href=\"{}\" aria-label=\"{}\">Restore</a>",
                    link("untrash"),
                    esc_attr(format!("Restore &#8220;{title}&#8221; from the Trash").as_bytes())
                ),
            );
        } else if site.uses_trash() {
            push(
                "trash",
                format!(
                    "<a href=\"{}\" class=\"submitdelete\" aria-label=\"{}\">Trash</a>",
                    link("trash"),
                    esc_attr(format!("Move &#8220;{title}&#8221; to the Trash").as_bytes())
                ),
            );
        }
        if trashed || !site.uses_trash() {
            push(
                "delete",
                format!(
                    "<a href=\"{}\" class=\"submitdelete\" aria-label=\"{}\">Delete Permanently</a>",
                    link("delete"),
                    esc_attr(format!("Delete &#8220;{title}&#8221; permanently").as_bytes())
                ),
            );
        }
    }
    let viewable = kind.viewable();
    if viewable && ["pending", "draft", "future"].contains(&post.status.as_str()) {
        if can_edit {
            let preview = preview_link(site, post, &site.permalink(post), &[]);
            push(
                "view",
                format!(
                    "<a href=\"{}\" rel=\"bookmark\" aria-label=\"{}\">Preview</a>",
                    text(&esc_url(&preview)),
                    esc_attr(format!("Preview &#8220;{title}&#8221;").as_bytes())
                ),
            );
        }
    } else if viewable && !["pending", "draft", "future", "trash"].contains(&post.status.as_str()) {
        push(
            "view",
            format!(
                "<a href=\"{}\" rel=\"bookmark\" aria-label=\"{}\">View</a>",
                site.permalink(post),
                esc_attr(format!("View &#8220;{title}&#8221;").as_bytes())
            ),
        );
    }
    let hook = if kind.hierarchical() {
        "page_row_actions"
    } else {
        "post_row_actions"
    };
    let actions = filtered_entries(hook, actions, || vec![hook_post(post)]);
    let actions: Vec<(&str, String)> = actions
        .iter()
        .map(|(action, link)| (action.as_str(), link.clone()))
        .collect();
    row_actions(&actions, excerpt)
}

/// `pairs` as a PHP array, by their keys.
fn php_array(pairs: &[(String, String)]) -> Value {
    Value::Array(
        pairs
            .iter()
            .map(|(key, value)| {
                (
                    Key::from_php_string(key.clone().into_bytes()),
                    Value::String(value.clone().into_bytes()),
                )
            })
            .collect(),
    )
}

/// Whether an extension's array key may stand in a class or an ID, several
/// classes as core's own `inline hide-if-no-js`: PHP prints it as it is, so
/// one that could leave its attribute is dropped.
fn fit_key(key: &str) -> bool {
    !key.bytes().any(|b| b"<>&\"'".contains(&b))
}

/// The entries of an array an extension answered whose keys fit and whose
/// values are not arrays; `None` for an answer that is not an array.
fn entries(answer: &Value) -> Option<Vec<(String, String)>> {
    let entries = answer.as_array()?;
    Some(
        entries
            .iter()
            .map(|(key, value)| (text(&key.to_php_string()), value))
            .filter(|(key, value)| fit_key(key) && value.as_array().is_none())
            .map(|(key, value)| (key, text(&value.to_php_string())))
            .collect(),
    )
}

/// `apply_filters( $hook, $pairs, ...$args )` of an array of markup: the
/// extensions' answer, or `pairs` for one that is not an array.
pub(crate) fn filtered_entries(
    hook: &str,
    pairs: Vec<(String, String)>,
    args: impl FnOnce() -> Vec<Value>,
) -> Vec<(String, String)> {
    if !hooks::has_filter(hook) {
        return pairs;
    }
    let answer = hooks::apply_filters_taking_any(hook, php_array(&pairs), args);
    entries(&answer).unwrap_or(pairs)
}

/// The name of the default template where `context` is, with the
/// `default_page_template_title` filters.
pub(crate) fn default_template(context: &[u8]) -> String {
    let title = hooks::apply_filters(
        "default_page_template_title",
        Value::String(b"Default template".to_vec()),
        &[&Value::String(context.to_vec())],
    );
    esc_html(&title.to_php_string())
}

/// `post` as a hook of the admin gives it to extensions, without its
/// password, a secret none is handed.
pub fn hook_post(post: &Post) -> Value {
    wp_post(&Post {
        password: Vec::new(),
        ..post.clone()
    })
}

/// What the extensions print on `do_action( $hook, ...$args )`.
pub(crate) fn printed(hook: &str, args: &[Value]) -> String {
    let args: Vec<&dyn std::any::Any> = args.iter().map(|arg| arg as &dyn std::any::Any).collect();
    text(&hooks::do_action_printing(hook, &args, Vec::new()))
}

/// `get_edit_link( $args, $text )`: a link to the list filtered by `args`.
fn list_link(args: &[(&[u8], Option<&[u8]>)], label: &str) -> String {
    let url = text(&add_query_arg(args, b"edit.php"));
    format!("<a href=\"{}\">{label}</a>", esc_link(&url))
}

/// The dash of an empty cell, with its screen reader text.
fn none(label: &str) -> String {
    format!(
        "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">{}</span>",
        esc_html(label.as_bytes())
    )
}

/// `column_author()`.
fn column_author(site: &dyn PostsSite, post: &Post) -> String {
    match site
        .userdata(post.author)
        .map(|user| user.display_name)
        .filter(|name| !name.is_empty())
    {
        Some(name) => {
            let author = post.author.to_string();
            list_link(
                &[
                    (b"post_type", Some(post.post_type.as_bytes())),
                    (b"author", Some(author.as_bytes())),
                ],
                &esc_html(&ent2ncr(&name)),
            )
        }
        None => none("(no author)"),
    }
}

/// A term's name through the admin's `term_name` display filters; their
/// `esc_html()` covers `column_default()`'s.
pub(crate) fn term_name(name: &[u8]) -> String {
    esc_html(&convert_chars(&wptexturize(
        &wp_kses_data(&sanitize_text_field(name)),
        &[],
    )))
}

/// `column_default()`: a taxonomy column's links to the list of each
/// term, or what the extensions print in another.
fn column_default(site: &dyn PostsSite, kind: &PostType, post: &Post, key: &str) -> String {
    let name = match key {
        "categories" => Some("category"),
        "tags" => Some("post_tag"),
        _ => key.strip_prefix("taxonomy-"),
    };
    let Some(name) = name else {
        let column = Value::String(key.as_bytes().to_vec());
        let id = Value::Int(post.id.cast_signed());
        let general = if kind.hierarchical() {
            "manage_pages_custom_column"
        } else {
            "manage_posts_custom_column"
        };
        let args = [column, id];
        let mut out = printed(general, &args);
        out.push_str(&printed(
            &format!("manage_{}_posts_custom_column", post.post_type),
            &args,
        ));
        return out;
    };
    let Some(taxonomy) = kind.taxonomies().into_iter().find(|t| t.name == name) else {
        return none("");
    };
    let terms = site.post_terms(post, name);
    if terms.is_empty() {
        return none(&taxonomy.no_terms);
    }
    let links: Vec<String> = terms
        .iter()
        .map(|term| {
            let mut args: Vec<(&[u8], Option<&[u8]>)> = Vec::new();
            if post.post_type != "post" {
                args.push((b"post_type", Some(post.post_type.as_bytes())));
            }
            match &taxonomy.query_var {
                Some(var) => args.push((var.as_bytes(), Some(&term.slug))),
                None => {
                    args.push((b"taxonomy", Some(name.as_bytes())));
                    args.push((b"term", Some(&term.slug)));
                }
            }
            list_link(&args, &term_name(&term.name))
        })
        .collect();
    links.join(", ")
}

/// `comments_bubble()`: the approved and `pending` comment counts.
pub(crate) fn comments_bubble(site: &dyn PostsSite, post: &Post, pending: u64) -> String {
    if !site.can_post("edit_post", post)
        && (password_required_in_admin(post) || !site.can_post("read_post", post))
    {
        return String::new();
    }
    let approved = hyscribe_render::comments_number(post).to_int();
    let approved = u64::try_from(approved).unwrap_or_default();
    let plural = |n: u64, one: &str, many: &str| {
        format!("{} {}", number_format(n), if n == 1 { one } else { many })
    };
    let approved_phrase = if pending > 0 {
        plural(approved, "approved comment", "approved comments")
    } else {
        plural(approved, "comment", "comments")
    };
    let id = post.id.to_string();
    let link = |status: &str| {
        let url = BarSite::admin_url(site, "edit-comments.php");
        let args: [(&[u8], Option<&[u8]>); 2] = [
            (b"p", Some(id.as_bytes())),
            (b"comment_status", Some(status.as_bytes())),
        ];
        text(&esc_url(&add_query_arg(&args, url.as_bytes())))
    };
    let mut out = if approved == 0 && pending == 0 {
        none("No comments")
    } else if approved > 0 {
        // A trashed post's bubble links nowhere.
        let (open, close) = if post.status == "trash" {
            ("<span".to_string(), "</span>")
        } else {
            (format!("<a href=\"{}\"", link("approved")), "</a>")
        };
        format!(
            "{open} class=\"post-com-count post-com-count-approved\"><span class=\"comment-count-approved\" aria-hidden=\"true\">{}</span><span class=\"screen-reader-text\">{approved_phrase}</span>{close}",
            number_format(approved)
        )
    } else {
        "<span class=\"post-com-count post-com-count-no-comments\"><span class=\"comment-count comment-count-no-comments\" aria-hidden=\"true\">0</span><span class=\"screen-reader-text\">No approved comments</span></span>".to_string()
    };
    if pending > 0 {
        out.push_str(&format!(
            "<a href=\"{}\" class=\"post-com-count post-com-count-pending\"><span class=\"comment-count-pending\" aria-hidden=\"true\">{}</span><span class=\"screen-reader-text\">{}</span></a>",
            link("moderated"),
            number_format(pending),
            plural(pending, "pending comment", "pending comments")
        ));
    } else {
        out.push_str(&format!(
            "<span class=\"post-com-count post-com-count-pending post-com-count-no-pending\"><span class=\"comment-count comment-count-no-pending\" aria-hidden=\"true\">0</span><span class=\"screen-reader-text\">{}</span></span>",
            if approved > 0 {
                "No pending comments"
            } else {
                "No comments"
            }
        ));
    }
    out
}

/// `column_date()`.
fn column_date(site: &dyn PostsSite, post: &Post) -> String {
    let (zone, now) = site.clock();
    let (time, missed) = if post.date == "0000-00-00 00:00:00" {
        ("Unpublished".to_string(), false)
    } else {
        (
            format!(
                "{} at {}",
                date::format("Y/m/d", &post.date, zone),
                date::format("g:i a", &post.date, zone)
            ),
            now > date::stored_unix(&post.date, zone),
        )
    };
    let status = match post.status.as_str() {
        "publish" => "Published",
        "future" if missed => "<strong class=\"error-message\">Missed schedule</strong>",
        "future" => "Scheduled",
        _ => "Last Modified",
    };
    format!("{status}<br />{time}")
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// `touch_time( 1, 1, 0, 1 )` for `post`, the global post: the fields of
/// its date, or of the time now for a draft never dated.
fn post_touch_time(post: &Post, zone: Zone, now: i64) -> String {
    let undated = ["draft", "pending"].contains(&post.status.as_str())
        && (post.date_gmt.is_empty() || post.date_gmt == "0000-00-00 00:00:00");
    touch_time((!undated).then_some(post.date.as_str()), zone, now, true)
}

/// `touch_time()`: the fields of the stored local `date`, else of the
/// time now; `multi` for the inline editors, without the IDs and the copies
/// of the date and of now the single form compares.
pub(crate) fn touch_time(date: Option<&str>, zone: Zone, now: i64, multi: bool) -> String {
    let field = |format: &str| match date {
        Some(date) => date::format(format, date, Zone::Utc),
        None => date::format_unix(format, now, zone),
    };
    let id = |name: &str| {
        if multi {
            String::new()
        } else {
            format!("id=\"{name}\" ")
        }
    };
    let mm = field("m");
    let options: String = MONTHS
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let number = format!("{:02}", i + 1);
            let selected = if number == mm {
                " selected='selected'"
            } else {
                ""
            };
            format!("\t\t\t<option value=\"{number}\" data-text=\"{text}\" {selected}>{number}-{text}</option>\n")
        })
        .collect();
    let units = [("jj", "d"), ("aa", "Y"), ("hh", "H"), ("mn", "i")];
    let format_of = |name: &str| {
        units
            .iter()
            .find(|(unit, _)| *unit == name)
            .map_or("i", |(_, f)| f)
    };
    let input = |label: &str, name: &str, size: u8| {
        format!(
            "<label><span class=\"screen-reader-text\">{label}</span><input type=\"text\" {}name=\"{name}\" value=\"{}\" size=\"{size}\" maxlength=\"{size}\" autocomplete=\"off\" class=\"form-required\" inputmode=\"numeric\" /></label>",
            id(name),
            field(format_of(name))
        )
    };
    let mut out = format!(
        "<div class=\"timestamp-wrap\"><label><span class=\"screen-reader-text\">Month</span><select class=\"form-required\" {}name=\"mm\">\n{options}</select></label> {}, {} at {}:{}</div><input type=\"hidden\" id=\"ss\" name=\"ss\" value=\"{}\" />",
        id("mm"),
        input("Day", "jj", 2),
        input("Year", "aa", 4),
        input("Hour", "hh", 2),
        input("Minute", "mn", 2),
        field("s")
    );
    if !multi {
        out.push_str("\n\n");
        for (unit, format) in [
            ("mm", "m"),
            ("jj", "d"),
            ("aa", "Y"),
            ("hh", "H"),
            ("mn", "i"),
        ] {
            out.push_str(&format!(
                "<input type=\"hidden\" id=\"hidden_{unit}\" name=\"hidden_{unit}\" value=\"{}\" />\n<input type=\"hidden\" id=\"cur_{unit}\" name=\"cur_{unit}\" value=\"{}\" />\n",
                field(format),
                date::format_unix(format, now, zone)
            ));
        }
    }
    out
}

/// `wp_dropdown_users()` of `users` in the inline editors, `selected` the
/// author query's; with the bulk editor's "no change".
fn authors_dropdown(users: &[User], bulk: bool, chosen_author: &str) -> String {
    let mut out = String::from(
        "<label class=\"inline-edit-author\"><span class=\"title\">Author</span><select name='post_author' class='authors'>\n",
    );
    if bulk {
        out.push_str(&format!(
            "\t<option value='-1'{}>&mdash; No Change &mdash;</option>\n",
            selected_if("-1" == chosen_author)
        ));
    }
    for user in users {
        let label = [&user.display_name[..], b" (", &user.login, b")"].concat();
        out.push_str(&format!(
            "\t<option value='{}'{}>{}</option>\n",
            user.id,
            selected_if(user.id.to_string() == chosen_author),
            esc_html(&label)
        ));
    }
    out.push_str("</select></label>");
    out
}

/// `wp_terms_checklist()` of `taxonomy`, the popular terms marked and those
/// of `chosen` on top, checked; the page's only checklist of it, so its IDs
/// are the first of their prefix. Without `assigns` no box can be changed.
pub(crate) fn terms_checklist(
    site: &dyn PostsSite,
    (taxonomy, name): (&str, &str),
    chosen: &[u64],
    assigns: bool,
) -> String {
    let terms = site.terms(taxonomy);
    terms_checklist_of(site, terms, (taxonomy, name), chosen, assigns)
}

/// [`terms_checklist`] of `terms` alone.
pub(crate) fn terms_checklist_of(
    site: &dyn PostsSite,
    terms: Vec<Term>,
    (taxonomy, name): (&str, &str),
    chosen: &[u64],
    assigns: bool,
) -> String {
    let popular = site.popular_terms(taxonomy);
    let (checked, others): (Vec<Term>, Vec<Term>) = terms
        .into_iter()
        .partition(|term| chosen.contains(&term.id));
    let disabled = if assigns { "" } else { " disabled='disabled'" };
    let list = |terms: &[Term], state: &str| {
        checkboxes(
            terms,
            (taxonomy, name),
            &popular,
            &format!("{state}{disabled}"),
        )
    };
    list(&checked, " checked='checked'") + &list(&others, "")
}

/// `Walker_Category_Checklist` over `terms`, each box in `state`.
fn checkboxes(
    terms: &[Term],
    (taxonomy, name): (&str, &str),
    popular: &[u64],
    state: &str,
) -> String {
    let mut out = String::new();
    walk(terms, true, &mut |event| match event {
        Walk::Start(term) => {
            let class = if popular.contains(&term.id) {
                " class=\"popular-category\""
            } else {
                ""
            };
            let id = term.id;
            out.push_str(&format!(
                "\n<li id='in-{taxonomy}-{id}-1'{class}><label class=\"selectit\"><input value=\"{id}\" type=\"checkbox\" name=\"{name}\" id=\"in-{taxonomy}-{id}-2\"{state} /> {}</label>",
                esc_html(&term.name)
            ));
        }
        Walk::Level(depth, open) => {
            let tabs = "\t".repeat(depth);
            out.push_str(&if open {
                format!("{tabs}<ul class='children'>\n")
            } else {
                format!("{tabs}</ul>\n")
            });
        }
        Walk::End => out.push_str("</li>\n"),
    });
    out
}

/// The status options of an inline editor, as its loop indents them.
fn status_options(can_publish: bool, bulk: bool) -> String {
    let mut statuses = Vec::new();
    if bulk {
        statuses.push(("-1", "&mdash; No Change &mdash;"));
    }
    if can_publish {
        statuses.push(("publish", "Published"));
        statuses.push(("future", "Scheduled"));
        if bulk {
            statuses.push(("private", "Private"));
        }
    }
    statuses.push(("pending", "Pending Review"));
    statuses.push(("draft", "Draft"));
    let tabs = "\t".repeat(9);
    statuses
        .iter()
        .map(|(value, text)| {
            format!(
                "{tabs}<option value=\"{value}\">{}</option>\n{tabs}",
                esc_attr(text.as_bytes())
            )
        })
        .collect()
}

/// The bulk editor's post format options.
fn format_options(formats: &[&str]) -> String {
    formats
        .iter()
        .map(|format| {
            format!(
                "{}<option value=\"{}\">{}</option>\n{}",
                "\t".repeat(9),
                esc_attr(format.as_bytes()),
                esc_html(post_format_string(format.as_bytes()).as_bytes()),
                "\t".repeat(8)
            )
        })
        .collect()
}

const INLINE_EDIT: &str = include_str!("posts/inline-edit.html");
const INLINE_TAXONOMY: &str = include_str!("posts/inline/taxonomy.html");
const INLINE_TAGS: &str = include_str!("posts/inline/tags.html");

/// `template` with each `{?name}` to `{/name}`, or to `{:name}` and its
/// other branch from there, kept as `on( name )` says.
pub(crate) fn shown(template: &str, on: &dyn Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("{?") {
        out.push_str(before);
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        let close = format!("{{/{name}}}");
        let (body, tail) = after.split_once(&close).unwrap_or((after, ""));
        let other = format!("{{:{name}}}");
        let (yes, no) = body.split_once(&other).unwrap_or((body, ""));
        out.push_str(&shown(if on(name) { yes } else { no }, on));
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// The dropdown walkers' attribute of the chosen option.
pub(crate) fn walker_selected(chosen: bool) -> &'static str {
    if chosen { " selected=\"selected\"" } else { "" }
}

/// The most pages a parent selector lists, and the deepest level it indents.
const MAX_PARENT_OPTIONS: u32 = 1000;
const MAX_PARENT_INDENT: usize = 20;

/// What `wp_dropdown_pages()` asks: the published posts of `kind` by order
/// and title, up to `limit`.
fn published_query(kind: &PostType, limit: u32) -> PostQuery {
    PostQuery {
        post_types: vec![kind.name.to_string()],
        statuses: vec![StatusFilter {
            status: "publish".into(),
            author: None,
            post_type: None,
        }],
        order: vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)],
        limit,
        ..PostQuery::default()
    }
}

/// The published posts of `kind` by order and title, as `wp_dropdown_pages()` asks.
pub fn published(site: &dyn PostsSite, kind: &PostType) -> Vec<Post> {
    site.list_posts(&published_query(kind, u32::MAX)).0
}

/// `wp_dropdown_pages()`'s options for `pages` as a tree, without pages
/// whose parents are not listed, the page `selected` marked.
pub fn page_options(pages: &[Post], selected: &str) -> String {
    let mut children: HashMap<u64, Vec<&Post>> = HashMap::new();
    for page in pages {
        children.entry(page.parent).or_default().push(page);
    }
    let mut below = |parent: u64, depth: usize| {
        let pages = children.remove(&parent).unwrap_or_default();
        pages.into_iter().rev().map(move |page| (page, depth))
    };
    let mut stack: Vec<(&Post, usize)> = below(0, 0).collect();
    let mut out = String::new();
    while let Some((page, depth)) = stack.pop() {
        let title = if page.title.is_empty() {
            format!("#{} (no title)", page.id)
        } else {
            text(&page.title)
        };
        out.push_str(&format!(
            "\t<option class=\"level-{depth}\" value=\"{}\"{}>{}{}</option>\n",
            page.id,
            walker_selected(page.id.to_string() == selected),
            "&nbsp;".repeat(depth.min(MAX_PARENT_INDENT) * 3),
            esc_html(title.as_bytes())
        ));
        stack.extend(below(page.id, depth + 1));
    }
    out
}

/// Whether the inline editors offer a parent: a hierarchical type that
/// supports page attributes.
fn has_parent_selector(kind: &PostType) -> bool {
    kind.hierarchical() && kind.supports("page-attributes")
}

/// The parent select of an inline editor over `options`, with the bulk
/// editor's "no change"; none without options.
fn parent_dropdown(options: &str, bulk: bool) -> String {
    if options.is_empty() {
        return String::new();
    }
    let (id, no_change) = if bulk {
        (
            "bulk_edit_post_parent",
            "\t<option value=\"-1\">&mdash; No Change &mdash;</option>\n",
        )
    } else {
        ("post_parent", "")
    };
    format!(
        "<select name='post_parent' id='{id}'>\n{no_change}\t<option value=\"0\">Main Page (no parent)</option>\n{options}</select>\n"
    )
}

/// The columns `inline_edit()` gives no custom box.
const CORE_COLUMNS: [&str; 7] = [
    "cb",
    "date",
    "title",
    "categories",
    "tags",
    "comments",
    "author",
];

/// `inline_edit()`: the Quick and Bulk Edit rows of a list of `kind` with
/// `columns`, `visible` of them, dated from `first`, the global post.
fn inline_edit(
    site: &dyn PostsSite,
    kind: &PostType,
    first: &Post,
    (columns, visible): (&[Column], usize),
    author: &str,
    excerpt: bool,
) -> String {
    let can_publish = site.can(&kind.cap("publish_posts"));
    let others = site.can(&kind.cap("edit_others_posts"));
    let (zone, now) = site.clock();
    let authors = |bulk| {
        if others && kind.supports("author") {
            authors_dropdown(&site.authors(&kind.cap("edit_posts")), bulk, author)
        } else {
            String::new()
        }
    };
    let hook = "quick_edit_show_taxonomy";
    let filtered = hooks::has_filter(hook);
    let mut taxonomies = kind.taxonomies();
    if filtered && *kind == POST {
        // Core registers formats after tags, hidden by default.
        let mut formats = OwnTaxonomy::registered("post_format", &Value::Null);
        formats.show_in_quick_edit = false;
        formats.label = "Formats".into();
        taxonomies.insert(2, formats);
    }
    let (hierarchical, flat): (Vec<OwnTaxonomy>, Vec<OwnTaxonomy>) = taxonomies
        .into_iter()
        .filter(|taxonomy| {
            let shown = taxonomy.show_in_quick_edit;
            if !filtered {
                return shown;
            }
            let args = || {
                vec![
                    Value::String(taxonomy.name.as_bytes().to_vec()),
                    Value::String(kind.name.as_bytes().to_vec()),
                ]
            };
            !hooks::apply_filters_taking_any(hook, Value::Bool(shown), args).is_empty()
        })
        .partition(|taxonomy| taxonomy.hierarchical);
    let hclass = if hierarchical.is_empty() {
        "page"
    } else {
        "post"
    };
    let checklists: String = hierarchical
        .iter()
        .map(|taxonomy| {
            let tax = esc_attr(taxonomy.name.as_bytes());
            let name = if taxonomy.name == "category" {
                "post_category[]".to_string()
            } else {
                format!("tax_input[{tax}][]")
            };
            let assigns = site.can(&taxonomy.assign_terms);
            fill(
                INLINE_TAXONOMY,
                &[
                    ("label", esc_html(taxonomy.label.as_bytes())),
                    ("input_name", name.clone()),
                    ("tax", tax),
                    (
                        "checklist",
                        terms_checklist(site, (&taxonomy.name, &name), &[], assigns),
                    ),
                ],
            )
        })
        .collect();
    let tags: String = flat
        .iter()
        .map(|taxonomy| {
            let item = shown(INLINE_TAGS, &|_| site.can(&taxonomy.assign_terms));
            fill(
                &item,
                &[
                    ("label", esc_html(taxonomy.label.as_bytes())),
                    ("tax", esc_attr(taxonomy.name.as_bytes())),
                    ("separate", esc_html(taxonomy.separate.as_bytes())),
                ],
            )
        })
        .collect();
    let options = if has_parent_selector(kind) {
        page_options(
            &site
                .list_posts(&published_query(kind, MAX_PARENT_OPTIONS))
                .0,
            "0",
        )
    } else {
        String::new()
    };
    let templates = site.page_templates(&kind.name);
    let template_options: String = templates
        .iter()
        .map(|(slug, title)| {
            format!(
                "\n\t<option value='{}' >{}</option>",
                esc_attr(slug.as_bytes()),
                esc_html(title.as_bytes())
            )
        })
        .collect();
    let default_title = match templates.is_empty() {
        true => String::new(),
        false => default_template(b"quick-edit"),
    };
    let formats = if kind.supports("post-formats") {
        site.post_formats()
    } else {
        &[]
    };
    let row = |bulk: bool| {
        let boxes: Vec<u8> = columns
            .iter()
            .filter(|column| !CORE_COLUMNS.contains(&column.key.as_str()))
            .flat_map(|column| {
                let name = Value::String(column.key.clone().into_bytes());
                let type_name = Value::String(kind.name.as_bytes().to_vec());
                if bulk {
                    hooks::do_action_printing(
                        "bulk_edit_custom_box",
                        &[&name, &type_name],
                        Vec::new(),
                    )
                } else {
                    let empty = Value::String(Vec::new());
                    hooks::do_action_printing(
                        "quick_edit_custom_box",
                        &[&name, &type_name, &empty],
                        Vec::new(),
                    )
                }
            })
            .collect();
        let (classes, mode) = if bulk {
            (
                format!(
                    "bulk-edit-row bulk-edit-row-{hclass} bulk-edit-{}",
                    kind.name
                ),
                "bulk",
            )
        } else {
            (
                format!(
                    "quick-edit-row quick-edit-row-{hclass} inline-edit-{}",
                    kind.name
                ),
                "quick",
            )
        };
        // Before any value is filled in, so none is read as a condition.
        let template = shown(INLINE_EDIT, &|name| match name {
            "title" => kind.supports("title"),
            "bulk" => bulk,
            "quick" => !bulk,
            "viewable" => kind.viewable(),
            "password" => !bulk && can_publish,
            "hier" => !bulk && !hierarchical.is_empty(),
            "attributes" => kind.supports("page-attributes"),
            "hierarchical" => kind.hierarchical(),
            "templates" => !templates.is_empty(),
            "flat" => !bulk && !flat.is_empty(),
            "discussion" => kind.supports("comments") || kind.supports("trackbacks"),
            "comments" => kind.supports("comments"),
            "trackbacks" => kind.supports("trackbacks"),
            "sticky" => *kind == POST && can_publish && others,
            "formats" => bulk && !formats.is_empty(),
            _ => !bulk && !kind.supports("author"),
        });
        fill(
            &template,
            &[
                ("row_id", if bulk { "bulk-edit" } else { "inline-edit" }.into()),
                ("classes", format!("inline-edit-row inline-edit-row-{hclass} {classes}")),
                ("columns", visible.to_string()),
                ("legend_id", mode.into()),
                ("legend", if bulk { "Bulk Edit" } else { "Quick Edit" }.into()),
                ("date", post_touch_time(first, zone, now)),
                ("authors", if bulk { String::new() } else { authors(false) }),
                ("bulk_authors", if bulk { authors(true) } else { String::new() }),
                ("hier_items", checklists.clone()),
                ("parent", parent_dropdown(&options, bulk)),
                ("menu_order", "0".into()),
                ("templates", template_options.clone()),
                ("default_template", default_title.clone()),
                ("flat_items", tags.clone()),
                ("statuses", status_options(can_publish, bulk)),
                ("format_options", format_options(formats)),
                ("custom_boxes", text(&boxes)),
                (
                    "nonce_field",
                    format!(
                        "<input type=\"hidden\" id=\"_inline_edit\" name=\"_inline_edit\" value=\"{}\" />",
                        site.nonce("inlineeditnonce")
                    ),
                ),
                (
                    "bulk_submit",
                    "<input type=\"submit\" name=\"bulk_edit\" id=\"bulk_edit\" class=\"button button-primary\" value=\"Update\"  />".into(),
                ),
                ("view", if excerpt { "excerpt" } else { "list" }.into()),
                ("screen", esc_attr(format!("edit-{}", kind.name).as_bytes())),
                (
                    "notice",
                    "<div class=\"notice notice-error notice-alt inline hidden\"><p class=\"error\"></p></div>".into(),
                ),
            ],
        )
    };
    format!(
        "\t\t<form method=\"get\">\n\t\t<table style=\"display: none\"><tbody id=\"inlineedit\">\n\t\t{}\t\t\t{}\t\t\t\t\t</tbody></table>\n\t\t</form>\n",
        row(false),
        row(true)
    )
}

/// How deep a row is: `_display_rows()`'s, at a depth (Quick Edit's answer
/// for a page under others), or a tree's, which counts no pending comments.
#[derive(Clone, Copy)]
pub enum Level {
    /// A flat list's row, padded this deep.
    Flat(usize),
    /// A tree's row at this level.
    Tree(usize),
}

/// `single_row( $post, $level )` of a post of `kind` with `columns` but
/// `hidden`, in the view of `filter` and `excerpt`.
pub fn row(
    site: &dyn PostsSite,
    (kind, post): (&PostType, &Post),
    (columns, hidden): (&[Column], &[&str]),
    filter: &str,
    excerpt: bool,
    level: Level,
) -> String {
    let author = if site.user_id() == post.author {
        "self"
    } else {
        "other"
    };
    let lock = lock_holder(site, post);
    let class = format!(
        "iedit author-{author}{} level-{}",
        if lock.is_some() { " wp-locked" } else { "" },
        ancestors(&|id| site.post(id), post).len()
    );
    // PHP prints the list as the filters left it; an extension's callback is
    // not trusted with the screen's markup.
    let class = esc_attr(site.post_class(&class, post).as_bytes());
    let mut out = format!("\t\t<tr id=\"post-{}\" class=\"{class}\">\n\t\t\t", post.id);
    for column in columns {
        let key = column.key.as_str();
        let mut classes = format!("{key} column-{key}");
        if column.primary {
            classes.push_str(" has-row-actions column-primary");
        }
        if hidden.contains(&key) {
            classes.push_str(" hidden");
        }
        let cell = match key {
            "cb" => {
                out.push_str(&format!(
                    "<td class=\"check-column\">{}</td>",
                    column_cb(site, post, excerpt)
                ));
                continue;
            }
            "title" => {
                out.push_str(&column_title(
                    site,
                    (kind, post),
                    (&classes, column.primary),
                    filter,
                    excerpt,
                    (level, lock.as_ref()),
                ));
                continue;
            }
            "author" => column_author(site, post),
            "comments" => format!(
                "\t\t<div class=\"post-com-count-wrapper\">\n\t\t{}\t\t</div>\n\t\t",
                comments_bubble(
                    site,
                    post,
                    match level {
                        Level::Flat(_) => site.pending_comments(post),
                        Level::Tree(_) => 0,
                    }
                )
            ),
            "date" => column_date(site, post),
            _ => column_default(site, kind, post, key),
        };
        let label = esc_attr(&hyscribe_kses::wp_strip_all_tags(
            column.label.as_bytes(),
            false,
        ));
        if column.primary {
            let aria = if is_empty_string(&post.title) {
                "no title".to_string()
            } else {
                esc_attr(&post.title)
            };
            out.push_str(&format!(
                "<th class='{classes}' data-colname=\"{label}\" scope=\"row\" aria-label=\"{aria}\">{cell}{}</th>",
                post_row_actions(site, kind, post, excerpt)
            ));
        } else {
            out.push_str(&format!(
                "<td class='{classes}' data-colname=\"{label}\">{cell}</td>"
            ));
        }
    }
    out.push_str("\t\t</tr>\n\t\t");
    out
}

/// `wp_ajax_inline_save()`'s answer once saved: `display_rows()` of `post`
/// on the list of `kind`, whose `post_status` is `filter`, a page as deep
/// as it has parents.
pub fn saved_row(
    site: &dyn PostsSite,
    post: &Post,
    kind: &PostType,
    filter: &str,
    excerpt: bool,
) -> String {
    let depth = if kind.hierarchical() {
        ancestors(&|id| site.post(id), post).len()
    } else {
        0
    };
    let hidden = hidden_columns(site, &format!("edit-{}", kind.name));
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    let columns = columns(kind, filter, false);
    row(
        site,
        (kind, post),
        (&columns, &hidden),
        filter,
        excerpt,
        Level::Flat(depth),
    )
}

/// An entry of `get_sortable_columns()` as `get_column_info()` reads it:
/// an `orderby` alone, or with whether it sorts descending first, its
/// `abbr`, caption and initial order.
fn sortable(data: &Value) -> Option<Sort> {
    if data.is_empty() {
        return None;
    }
    let text_of = |value: &Value| match value {
        Value::Bool(false) | Value::Null => String::new(),
        value => text(&value.to_php_string()),
    };
    let Some(data) = data.as_array() else {
        return Some(Sort {
            orderby: text_of(data).into(),
            desc_first: false,
            abbr: Cow::Borrowed(""),
            caption: Cow::Borrowed(""),
            initial: None,
        });
    };
    let at = |n: i64| {
        data.iter()
            .find(|(key, _)| *key == Key::Int(n))
            .map(|(_, value)| value)
    };
    Some(Sort {
        orderby: at(0).map(text_of).unwrap_or_default().into(),
        desc_first: at(1).is_some_and(|desc| !desc.is_empty()),
        abbr: at(2).map(text_of).unwrap_or_default().into(),
        caption: at(3).map(text_of).unwrap_or_default().into(),
        initial: match at(4).map(text_of).as_deref() {
            Some("asc") => Some("asc"),
            Some("desc") => Some("desc"),
            _ => None,
        },
    })
}

/// `get_sortable_columns()` of a list of `kind`, a page title's caption
/// saying if `ordered`.
fn sortable_columns(kind: &PostType, ordered: bool) -> Value {
    let pages = *kind == PAGE;
    let caption = if pages && !ordered {
        "Table ordered by Hierarchical Menu Order and Title."
    } else {
        "Table ordered by Title."
    };
    let list = |items: &[Value]| {
        Value::Array(
            items
                .iter()
                .enumerate()
                .map(|(i, item)| (Key::Int(i as i64), item.clone()))
                .collect(),
        )
    };
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let mut title = vec![
        string("title"),
        Value::Bool(false),
        string("Title"),
        string(caption),
    ];
    let mut date = vec![
        string("date"),
        Value::Bool(true),
        string("Date"),
        string("Table ordered by Date."),
    ];
    if pages {
        title.push(string("asc"));
    } else {
        date.push(string("desc"));
    }
    let entries = [
        ("title", list(&title)),
        ("parent", list(&[string("parent"), Value::Bool(false)])),
        (
            "comments",
            list(&[
                string("comment_count"),
                Value::Bool(false),
                string("Comments"),
                string("Table ordered by Comments."),
            ]),
        ),
        ("date", list(&date)),
    ];
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

/// The most columns, and the most sortable columns, an extension's answer
/// keeps, and the longest label of a column: one longer is dropped.
const MAX_COLUMNS: usize = 50;
const MAX_COLUMN_LABEL: usize = 1000;

/// The columns of a list of `kind` in the view of `filter`, without
/// comments before publishing, as `get_column_info()` answers them after
/// the extensions' filters; a page title's caption says if `ordered`.
pub fn columns(kind: &PostType, filter: &str, ordered: bool) -> Vec<Column> {
    let mut pairs: Vec<(String, String)> = vec![
        ("cb".into(), "<input type=\"checkbox\" />".into()),
        ("title".into(), "Title".into()),
    ];
    if kind.supports("author") {
        pairs.push(("author".into(), "Author".into()));
    }
    for taxonomy in kind.taxonomies() {
        if !taxonomy.show_admin_column {
            continue;
        }
        let key = match taxonomy.name.as_str() {
            "category" => "categories".to_string(),
            "post_tag" => "tags".to_string(),
            name => format!("taxonomy-{name}"),
        };
        pairs.push((key, esc_html(taxonomy.label.as_bytes())));
    }
    if kind.supports("comments") && !["pending", "draft", "future"].contains(&filter) {
        pairs.push((
            "comments".into(),
            "<span class=\"vers comment-grey-bubble\" title=\"Comments\" aria-hidden=\"true\"></span><span class=\"screen-reader-text\">Comments</span>".into(),
        ));
    }
    pairs.push(("date".into(), "Date".into()));
    let type_name = Value::String(kind.name.as_bytes().to_vec());
    let pairs = if *kind == PAGE {
        filtered_entries("manage_pages_columns", pairs, Vec::new)
    } else {
        filtered_entries("manage_posts_columns", pairs, || vec![type_name.clone()])
    };
    let pairs = filtered_entries(
        &format!("manage_{}_posts_columns", kind.name),
        pairs,
        Vec::new,
    );
    let screen = format!("edit-{}", kind.name);
    let mut pairs = filtered_entries(&format!("manage_{screen}_columns"), pairs, Vec::new);
    pairs.retain(|(_, label)| label.len() <= MAX_COLUMN_LABEL);
    pairs.truncate(MAX_COLUMNS);
    let has = |key: &str| pairs.iter().any(|(name, _)| name == key);
    let default = if has("title") {
        "title".to_string()
    } else {
        pairs
            .iter()
            .map(|(key, _)| key.clone())
            .find(|key| key != "cb")
            .unwrap_or_default()
    };
    let primary = if hooks::has_filter("list_table_primary_column") {
        let screen_id = Value::String(screen.as_bytes().to_vec());
        let answer = hooks::apply_filters_taking_any(
            "list_table_primary_column",
            Value::String(default.as_bytes().to_vec()),
            || vec![screen_id],
        );
        let answer = text(&answer.to_php_string());
        if is_empty_string(answer.as_bytes()) || !has(&answer) {
            default
        } else {
            answer
        }
    } else {
        default
    };
    let sortable_hook = format!("manage_{screen}_sortable_columns");
    let sortables =
        hooks::apply_filters_taking_any(&sortable_hook, sortable_columns(kind, ordered), Vec::new);
    let sortables: HashMap<Vec<u8>, &Value> = sortables
        .as_array()
        .unwrap_or_default()
        .iter()
        .take(MAX_COLUMNS)
        .map(|(key, value)| (key.to_php_string(), value))
        .collect();
    pairs
        .into_iter()
        .map(|(key, label)| Column {
            sort: sortables.get(key.as_bytes()).copied().and_then(sortable),
            primary: key == primary,
            key,
            label,
        })
        .collect()
}

/// The statuses `get_post_stati()` registers that the status links list,
/// with their labels for one and for more.
const STATUSES: [(&str, &str, &str); 6] = [
    ("publish", "Published", "Published"),
    ("future", "Scheduled", "Scheduled"),
    ("draft", "Draft", "Drafts"),
    ("pending", "Pending", "Pending"),
    ("private", "Private", "Private"),
    ("trash", "Trash", "Trash"),
];

/// The statuses left out of the All list.
const NOT_IN_ALL: [&str; 7] = [
    "trash",
    "auto-draft",
    "inherit",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
];

/// What the list shows: the counts its links and pages read.
#[derive(Default)]
struct Listing {
    kind: PostType,
    posts: Vec<Post>,
    /// The level of each post of a tree, none for a flat list.
    levels: Option<Vec<usize>>,
    total: u64,
    counts: Vec<(String, u64)>,
    own: u64,
    sticky: u64,
    /// `$_GET['author']` set to the user, who may only list their own.
    own_only: bool,
    user: u64,
    /// `$_REQUEST['post_status']`, empty for none.
    filter: String,
    /// `is_base_request()`.
    base: bool,
    /// The page shown, from 1, of how many.
    page: u64,
    pages: u64,
    /// `$_GET['orderby']` and `$_GET['order']`, if given.
    orderby: Option<String>,
    order: Option<String>,
    /// The user's own posts are listed.
    mine: bool,
    /// `$_GET['all_posts']`, `$_GET['show_sticky']` and `$_GET['author']`.
    all_posts: bool,
    show_sticky: bool,
    author: String,
    author_query: String,
    /// `$_GET['s']`, if given.
    search: Option<String>,
    /// Whether an extension answers the search in the query's place.
    answered: bool,
    /// `get_user_setting( 'posts_list_mode', 'list' )`.
    mode: String,
    /// The filters' choices: `m`, `post_format` and `cat`.
    m: String,
    post_format: String,
    cat: String,
    /// The message of `bulk_notice()`, empty for none.
    notice: String,
}

impl Listing {
    /// Whether the Trash view is the one listed, which gives rows Restore and Delete Permanently.
    fn trash(&self) -> bool {
        self.filter == "trash"
    }
}

/// `WP_Posts_List_Table::get_views()`.
fn status_views(listing: &Listing) -> Vec<View> {
    let count = |status: &str| {
        listing
            .counts
            .iter()
            .find(|(name, _)| name == status)
            .map_or(0, |(_, count)| *count)
    };
    let all_total: u64 = listing
        .counts
        .iter()
        .filter(|(status, _)| !NOT_IN_ALL.contains(&status.as_str()))
        .map(|(_, count)| count)
        .sum();
    let label =
        |text: &str, n: u64| format!("{text} <span class=\"count\">({})</span>", number_format(n));
    let mine = listing.own > 0 && listing.own != all_total;
    let kind = &listing.kind.name;
    let mut links = vec![View {
        class: "all".into(),
        url: if mine {
            format!("edit.php?post_type={kind}&all_posts=1")
        } else {
            format!("edit.php?post_type={kind}")
        },
        label: label("All", all_total),
        current: listing.base && !listing.own_only || listing.all_posts,
    }];
    if mine {
        links.push(View {
            class: "mine".into(),
            url: format!("edit.php?post_type={kind}&author={}", listing.user),
            label: label("Mine", listing.own),
            current: listing.mine,
        });
    }
    for (status, one, many) in STATUSES {
        let n = count(status);
        if n == 0 {
            continue;
        }
        links.push(View {
            class: status.into(),
            url: format!("edit.php?post_status={status}&post_type={kind}"),
            label: label(if n == 1 { one } else { many }, n),
            current: listing.filter == status,
        });
    }
    if listing.sticky > 0 {
        let after = links
            .iter()
            .position(|view| view.class == "publish")
            .unwrap_or(0);
        links.insert(
            after + 1,
            View {
                class: "sticky".into(),
                url: format!("edit.php?post_type={kind}&show_sticky=1"),
                label: label("Sticky", listing.sticky),
                current: listing.show_sticky,
            },
        );
    }
    links
}

/// The options of `wp_dropdown_categories()` for `terms` as a tree, the
/// term `selected` marked.
pub(crate) fn term_options(terms: &[Term], selected: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    walk(terms, true, &mut |event| match event {
        Walk::Start(term) => out.push_str(&format!(
            "\t<option class=\"level-{depth}\" value=\"{}\"{}>{}{}</option>\n",
            term.id,
            walker_selected(term.id.to_string() == selected),
            "&nbsp;".repeat(depth * 3),
            text(&wptexturize(&term.name, &[]))
        )),
        Walk::Level(_, open) => {
            if open {
                depth += 1;
            } else {
                depth -= 1;
            }
        }
        Walk::End => {}
    });
    out
}

/// `wp_dropdown_categories()` of the category filter, all of them by name,
/// `selected` the `cat` query var.
fn categories_dropdown(site: &dyn PostsSite, selected: &str) -> String {
    let terms = site.terms("category");
    let mut out = String::from(
        "<label class=\"screen-reader-text\" for=\"cat\">Filter by category</label><select  name='cat' id='cat' class='postform'>\n",
    );
    // The default category is always there.
    let all = selected_if(selected == "0");
    out.push_str(&format!(
        "\t<option value='0'{all}>All Categories</option>\n"
    ));
    out.push_str(&term_options(&terms, selected));
    out.push_str("</select>\n");
    out
}

/// `formats_dropdown()`: the formats some post has, standard left out,
/// `selected` the requested one.
fn formats_dropdown(site: &dyn PostsSite, chosen_format: &str) -> String {
    let used: Vec<Term> = site
        .terms("post_format")
        .into_iter()
        .filter(|term| term.count > 0)
        .collect();
    if used.is_empty() {
        return String::new();
    }
    let options: String = used
        .iter()
        .map(|term| text(&term.slug).replacen("post-format-", "", 1))
        .filter(|slug| slug != "standard")
        .map(|slug| {
            format!(
                "\t\t\t\t<option{} value=\"{}\">{}</option>\n\t\t\t\t",
                selected_if(slug == chosen_format),
                esc_attr(slug.as_bytes()),
                esc_html(post_format_string(slug.as_bytes()).as_bytes())
            )
        })
        .collect();
    format!(
        "\t\t<label for=\"filter-by-format\" class=\"screen-reader-text\">\n\t\t\tFilter by post format\t\t</label>\n\t\t<select name=\"post_format\" id=\"filter-by-format\">\n\t\t\t<option{} value=\"\">All formats</option>\n\t\t\t{options}\t\t</select>\n\t\t",
        selected_if(chosen_format.is_empty())
    )
}

/// What both tablenavs of a list print, asked of the extensions once.
struct Nav {
    /// The months of the date filter, none when it is disabled.
    months: Option<Vec<(u32, u32)>>,
    /// The bulk actions, as `bulk_actions-{$screen}` leaves them.
    bulk: Vec<Bulk>,
}

impl Nav {
    /// `disable_months_dropdown` is asked before the months are read, and
    /// `bulk_actions-edit-{$post_type}` once.
    fn new(site: &dyn PostsSite, listing: &Listing) -> Nav {
        let kind = &listing.kind;
        let type_name = Value::String(kind.name.as_bytes().to_vec());
        let disabled =
            hooks::apply_filters_taking_any("disable_months_dropdown", Value::Bool(false), || {
                vec![type_name]
            });
        let months = disabled
            .is_empty()
            .then(|| site.months(&kind.name, listing.trash()));
        let mut actions: Vec<(String, String)> = vec![if listing.trash() {
            ("untrash".into(), "Restore".into())
        } else {
            ("edit".into(), "Bulk edit".into())
        }];
        if site.can(&kind.cap("delete_posts")) {
            actions.push(if listing.trash() || !site.uses_trash() {
                ("delete".into(), "Delete permanently".into())
            } else {
                ("trash".into(), "Move to Trash".into())
            });
        }
        let hook = format!("bulk_actions-edit-{}", kind.name);
        let bulk = if hooks::has_filter(&hook) {
            let answer = hooks::apply_filters_taking_any(&hook, php_array(&actions), Vec::new);
            bulk_entries(&answer)
        } else {
            None
        };
        let bulk = bulk.unwrap_or_else(|| {
            actions
                .into_iter()
                .map(|(value, label)| Bulk::Item(value, label))
                .collect()
        });
        Nav { months, bulk }
    }
}

/// The bulk actions an extension answered: an action by its value, a group
/// of them under its label; `None` for an answer that is not an array.
fn bulk_entries(answer: &Value) -> Option<Vec<Bulk>> {
    let fits = |(key, value): (&Key, &Value)| {
        let key = text(&key.to_php_string());
        (fit_key(&key) && value.as_array().is_none()).then(|| (key, text(&value.to_php_string())))
    };
    Some(
        answer
            .as_array()?
            .iter()
            .filter_map(|(key, value)| match value.as_array() {
                Some(group) => Some(Bulk::Group(
                    text(&key.to_php_string()),
                    group.iter().map(|(k, v)| (k, v)).filter_map(fits).collect(),
                )),
                None => fits((key, value)).map(|(key, label)| Bulk::Item(key, label)),
            })
            .collect(),
    )
}

/// `display_tablenav( $which )` of `listing`, its bulk actions hidden when
/// it is empty.
fn tablenav(
    site: &dyn PostsSite,
    listing: &Listing,
    which: &str,
    nav: &Nav,
    pages: String,
) -> String {
    let kind = &listing.kind;
    let empty = listing.posts.is_empty();
    let hidden = if empty { " hidden" } else { "" };
    let type_name = Value::String(kind.name.as_bytes().to_vec());
    let which_value = Value::String(which.as_bytes().to_vec());
    let mut extra = String::new();
    if which == "top" {
        if let Some(months) = &nav.months {
            extra.push_str(&months_dropdown(
                months,
                &listing.m,
                &kind.labels().filter_by_date,
            ));
        }
        if kind.taxonomies().iter().any(|t| t.name == "category") {
            extra.push_str(&categories_dropdown(site, &listing.cat));
        }
        if *kind == POST && !listing.trash() {
            extra.push_str(&formats_dropdown(site, &listing.post_format));
        }
        extra.push_str(&printed(
            "restrict_manage_posts",
            &[type_name.clone(), which_value.clone()],
        ));
        if !extra.is_empty() {
            extra.push_str("<input type=\"submit\" name=\"filter_action\" id=\"post-query-submit\" class=\"button button-compact\" value=\"Filter\"  />");
        }
    }
    if listing.trash() && !empty && site.can(&kind.cap("edit_others_posts")) {
        extra.push_str("<input type=\"submit\" name=\"delete_all\" id=\"delete_all\" class=\"button apply\" value=\"Empty Trash\"  />");
    }
    let after = printed("manage_posts_extra_tablenav", &[which_value]);
    format!(
        "\t<div class=\"tablenav {which}\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions{hidden}\">\n\t\t\t{}\t\t</div>\n\t\t\t\t<div class=\"alignleft actions\">\n\t\t{extra}\t\t</div>\n\t\t{after}{pages}\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t",
        bulk_menu(which, &nav.bulk)
    )
}

/// The rows of `listing` with `(columns, hidden)`, a tree's indented, or the
/// placeholder of an empty list over `visible` columns.
fn post_rows(
    site: &dyn PostsSite,
    listing: &Listing,
    (columns, hidden): (&[Column], &[&str]),
    visible: usize,
) -> String {
    if listing.posts.is_empty() {
        let labels = listing.kind.labels();
        let none = if listing.trash() && !labels.not_found_in_trash.is_empty() {
            labels.not_found_in_trash
        } else {
            labels.not_found
        };
        return format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{visible}\">{}</td></tr>",
            esc_html(none.as_bytes())
        );
    }
    let extended = listing.mode == "excerpt";
    listing
        .posts
        .iter()
        .enumerate()
        .map(|(i, post)| {
            let level = listing
                .levels
                .as_ref()
                .and_then(|levels| levels.get(i).copied());
            let row = row(
                site,
                (&listing.kind, post),
                (columns, hidden),
                &listing.filter,
                extended,
                level.map_or(Level::Flat(0), Level::Tree),
            );
            match level {
                Some(_) => format!("\t{row}"),
                None => row,
            }
        })
        .collect()
}

/// The list's markup, from its heading to the inline editors.
/// `url` is the page's and `request_uri` its path and query.
fn list_content(
    site: &dyn PostsSite,
    listing: &Listing,
    (columns, hidden): (&[Column], &[&str]),
    (url, origin): (&str, &str),
    request_uri: &str,
) -> String {
    let kind = &listing.kind;
    let labels = kind.labels();
    let nav = Nav::new(site, listing);
    let extended = listing.mode == "excerpt";
    let visible = columns
        .iter()
        .filter(|column| !hidden.contains(&column.key.as_str()))
        .count();
    let links = status_views(listing);
    let order = Order {
        orderby: listing.orderby.as_deref(),
        desc: listing.order.as_deref() == Some("desc"),
    };
    // `edit.php` removes its notices' arguments from the request first.
    let request_uri = text(&remove_query_arg(&NOTICE_ARGS, request_uri.as_bytes()));
    let unpaged = crate::list_table::columns_url(origin, &request_uri);
    let add_new = if site.can(&kind.cap("create_posts")) {
        let new_post = kind.file("post-new.php");
        format!(
            " <a href=\"{}\" class=\"page-title-action\">{}</a>",
            text(&esc_url(BarSite::admin_url(site, &new_post).as_bytes())),
            esc_html(labels.add_new_item.as_bytes()),
        )
    } else {
        String::new()
    };
    let links: Vec<(String, String)> = view_links(&links);
    let links = filtered_entries(&format!("views_edit-{}", kind.name), links, Vec::new);
    let mut out = format!(
        "<div class=\"wrap\">\n<h1 class=\"wp-heading-inline\">\n{}</h1>\n\n{add_new}{}\n<hr class=\"wp-header-end\">\n\n{}\n{}\n<form id=\"posts-filter\" method=\"get\">\n\n{}\n<input type=\"hidden\" name=\"post_status\" class=\"post_status_page\" value=\"{}\" />\n<input type=\"hidden\" name=\"post_type\" class=\"post_type_page\" value=\"{}\" />\n\n{}\n{}\n",
        esc_html(labels.name.as_bytes()),
        query_subtitle(
            listing.search.as_deref().unwrap_or_default(),
            listing.answered,
        ),
        listing.notice,
        view_items(&labels.filter_items_list, &links),
        ordered_search_box(
            (&labels.search_items, "post"),
            listing.search.as_deref().unwrap_or_default(),
            (listing.orderby.as_deref(), listing.order.as_deref()),
            listing.posts.is_empty(),
        ),
        if is_empty_string(listing.filter.as_bytes()) {
            "all".to_string()
        } else {
            esc_attr(&addslashes(listing.filter.as_bytes()))
        },
        kind.name,
        if is_empty_string(listing.author.as_bytes()) {
            String::new()
        } else {
            format!(
                "<input type=\"hidden\" name=\"author\" value=\"{}\" />\n",
                esc_attr(&addslashes(listing.author.as_bytes()))
            )
        },
        if listing.show_sticky {
            "<input type=\"hidden\" name=\"show_sticky\" value=\"1\" />\n"
        } else {
            ""
        }
    );
    out.push_str(&wp_nonce_field(
        site,
        "bulk-posts",
        "_wpnonce",
        &request_uri,
    ));
    let empty = listing.posts.is_empty();
    let heading = labels.items_list_navigation.clone();
    let pages = |which| {
        pagination(
            which,
            &heading,
            listing.total,
            listing.pages,
            listing.page,
            url,
        )
    };
    out.push_str(&tablenav(site, listing, "top", &nav, pages("top")));
    let rows = post_rows(site, listing, (columns, hidden), visible);
    out.push_str(&format!(
        "<h2 class='screen-reader-text'>{}</h2><table class=\"wp-list-table widefat fixed striped {} {}\">\n\t\t{}\t<thead>\n\t<tr>\n\t\t{}\t</tr>\n\t</thead>\n\n\t<tbody id=\"the-list\"\n\t\t\t\t>\n\t\t{rows}\t</tbody>\n\n\t<tfoot>\n\t<tr>\n\t\t{}\t</tr>\n\t</tfoot>\n\n</table>\n\t\t",
        esc_html(labels.items_list.as_bytes()),
        esc_attr(format!("table-view-{}", listing.mode).as_bytes()),
        if kind.hierarchical() { "pages" } else { "posts" },
        table_description(columns, &order),
        column_headers(columns, hidden, &order, &unpaged, 1, true),
        column_headers(columns, hidden, &order, &unpaged, 2, false)
    ));
    if !empty {
        out.push_str(&tablenav(site, listing, "bottom", &nav, pages("bottom")));
    }
    out.push_str("\n</form>\n\n");
    if let Some(first) = listing.posts.first() {
        out.push_str(&format!(
            "\n{}\t\t",
            inline_edit(
                site,
                kind,
                first,
                (columns, visible),
                &listing.author_query,
                extended
            )
        ));
    }
    out.push_str("\n<div id=\"ajax-response\"></div>\n<div class=\"clear\"></div>\n</div>\n\n");
    out
}

const HELP_OVERVIEW: &str = "<p>This screen provides access to all of your posts. You can customize the display of this screen to suit your workflow.</p>";

const HELP_SCREEN_CONTENT: &str = "<p>You can customize the display of this screen&#8217;s contents in a number of ways:</p><ul><li>You can hide/display columns based on your needs and decide how many posts to list per screen using the Screen Options tab.</li><li>You can filter the list of posts by post status using the text links above the posts list to only show posts with that status. The default view is to show all posts.</li><li>You can view posts in a simple title list or with an excerpt using the Screen Options tab.</li><li>You can refine the list to show only posts in a specific category or from a specific month by using the dropdown menus above the posts list. Click the Filter button after making your selection. You also can refine the list by clicking on the post author, category or tag in the posts list.</li></ul>";

const HELP_ACTION_LINKS: &str = "<p>Hovering over a row in the posts list will display action links that allow you to manage your post. You can perform the following actions:</p><ul><li><strong>Edit</strong> takes you to the editing screen for that post. You can also reach that screen by clicking on the post title.</li><li><strong>Quick Edit</strong> provides inline access to the metadata of your post, allowing you to update post details without leaving this screen.</li><li><strong>Trash</strong> removes your post from this list and places it in the Trash, from which you can permanently delete it.</li><li><strong>Preview</strong> will show you what your draft post will look like if you publish it. View will take you to your live site to view the post. Which link is available depends on your post&#8217;s status.</li></ul>";

const HELP_BULK_ACTIONS: &str = "<p>You can also edit or move multiple posts to the Trash at once. Select the posts you want to act on using the checkboxes, then select the action you want to take from the Bulk actions menu and click Apply.</p><p>When using Bulk Edit, you can change the metadata (categories, author, etc.) for all selected posts at once. To remove a post from the grouping, just click the <span class=\"dashicons dashicons-dismiss\" aria-hidden=\"true\" style=\"font-size: 16px; width: 16px; vertical-align: middle;\"></span><span class=\"screen-reader-text\">remove</span> button next to its name in the Bulk Edit area that appears.</p>";

const HELP_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/posts-screen/\">Documentation on Managing Posts</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

const HELP_PAGES_OVERVIEW: &str = "<p>Pages are similar to posts in that they have a title, body text, and associated metadata, but they are different in that they are not part of the chronological blog stream, kind of like permanent posts. Pages are not categorized or tagged, but can have a hierarchy. You can nest pages under other pages by making one the &#8220;Parent&#8221; of the other, creating a group of pages.</p>";

const HELP_MANAGING_PAGES: &str = "<p>Managing pages is very similar to managing posts, and the screens can be customized in the same way.</p><p>You can also perform the same types of actions, including narrowing the list by using the filters, acting on a page using the action links that appear when you hover over a row, or using the Bulk actions menu to edit the metadata for multiple pages at once.</p>";

const HELP_PAGES_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/pages-screen/\">Documentation on Managing Pages</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

/// `edit.php`'s help tabs for `kind`, and its sidebar.
fn help(kind: &PostType) -> (Vec<HelpTab<'static>>, &'static str) {
    let tab = |id, title, content| HelpTab { id, title, content };
    if kind.own.is_some() {
        return (Vec::new(), "");
    }
    if *kind == PAGE {
        return (
            vec![
                tab("overview", "Overview", HELP_PAGES_OVERVIEW),
                tab("managing-pages", "Managing Pages", HELP_MANAGING_PAGES),
            ],
            HELP_PAGES_SIDEBAR,
        );
    }
    (
        vec![
            tab("overview", "Overview", HELP_OVERVIEW),
            tab("screen-content", "Screen Content", HELP_SCREEN_CONTENT),
            tab("action-links", "Available Actions", HELP_ACTION_LINKS),
            tab("bulk-actions", "Bulk actions", HELP_BULK_ACTIONS),
        ],
        HELP_SIDEBAR,
    )
}

const VIEW_MODE: &str = include_str!("posts/view-mode.html");

/// The screen options' view mode fields, `mode` checked.
pub(crate) fn view_mode_fields(mode: &str) -> String {
    let checked = |value: &str| {
        if value == mode {
            " checked='checked'"
        } else {
            ""
        }
    };
    VIEW_MODE
        .replace("%list%", checked("list"))
        .replace("%excerpt%", checked("excerpt"))
}

/// `render_screen_options()`: the columns, `hidden` ones unchecked, the
/// number of posts of `kind` per page and the view `mode`.
fn screen_options(
    site: &dyn PostsSite,
    kind: &PostType,
    columns: &[Column],
    hidden: &[String],
    per_page: u64,
    mode: &str,
) -> String {
    let view_mode = view_mode_fields(mode);
    list_screen_options(
        columns,
        hidden,
        &format!("edit_{}_per_page", kind.name),
        per_page,
        &view_mode,
        site.nonce("screen-options-nonce"),
    )
}

/// `get_hidden_columns()`: the columns of screen `screen` the user hid, or
/// the ones the `default_hidden_columns` filters hide until they choose.
pub(crate) fn hidden_columns(site: &dyn PostsSite, screen: &str) -> Vec<String> {
    let stored = site
        .user_option(&format!("manage{screen}columnshidden"))
        .unwrap_or_default();
    let on = || {
        let id = Value::String(screen.as_bytes().to_vec());
        Value::Array(vec![(Key::String(b"id".to_vec()), id)])
    };
    let (hidden, defaults) = match maybe_unserialize(&stored) {
        Maybe::Value(stored @ Value::Array(_)) => (stored, false),
        _ => {
            let none = Value::Array(Vec::new());
            let hidden =
                hooks::apply_filters_taking_any("default_hidden_columns", none, || vec![on()]);
            (hidden, true)
        }
    };
    let args = || vec![on(), Value::Bool(defaults)];
    let hidden = hooks::apply_filters_taking_any("hidden_columns", hidden, args);
    let names = hidden.as_array().unwrap_or_default().iter();
    names
        .filter_map(|(_, value)| value.as_bytes().map(text))
        .collect()
}

/// The number per page the user chose as `option`, else `default`.
pub(crate) fn per_page(site: &dyn PostsSite, option: &str, default: u64) -> u64 {
    let stored = Value::String(site.user_option(option).unwrap_or_default()).to_int();
    u64::try_from(stored)
        .ok()
        .filter(|n| *n > 0)
        .unwrap_or(default)
}

/// The only author whose private posts of `kind` the user may read, unless
/// they may read everyone's.
fn private_author(site: &dyn PostsSite, kind: &PostType) -> Option<u64> {
    (!site.can(&kind.cap("read_private_posts"))).then(|| site.user_id())
}

/// The statuses the All list shows the user: private ones only their own
/// unless they may read others'.
fn all_statuses(site: &dyn PostsSite, kind: &PostType) -> Vec<StatusFilter> {
    let private_author = private_author(site, kind);
    ["publish", "future", "draft", "pending", "private"]
        .iter()
        .map(|status| StatusFilter {
            status: (*status).into(),
            author: if *status == "private" {
                private_author
            } else {
                None
            },
            post_type: None,
        })
        .collect()
}

/// `wp_edit_posts_query()`'s statuses for the requested `filter`: one
/// registered status, readable, or the All list's.
fn filtered(site: &dyn PostsSite, kind: &PostType, filter: &str) -> Vec<StatusFilter> {
    let registered =
        STATUSES.iter().any(|(status, ..)| *status == filter) || NOT_IN_ALL.contains(&filter);
    if !registered {
        return all_statuses(site, kind);
    }
    vec![StatusFilter {
        status: filter.into(),
        author: private_author(site, kind).filter(|_| filter == "private"),
        post_type: None,
    }]
}

/// `wp_edit_posts_query()`'s `orderby`, drafts and pending by their change,
/// else a tree of all pages by order and title, which it says.
fn list_orderby(kind: &PostType, args: &ListArgs) -> (String, bool) {
    let changed = ["draft", "pending"].contains(&args.status.as_str());
    let orderby = match &args.orderby {
        Some(orderby) => orderby.as_str(),
        None if changed => "modified",
        None => "",
    };
    if kind.hierarchical() && is_empty_string(orderby.as_bytes()) {
        return ("menu_order title".into(), true);
    }
    (orderby.into(), false)
}

/// The order of `orderby` through `WP_Query`: pending posts oldest first
/// and a `tree` ascending unless asked otherwise.
fn sort(args: &ListArgs, query: &PostQuery, orderby: &str, tree: bool) -> Vec<(OrderBy, bool)> {
    let ascending = match &args.order {
        _ if tree => true,
        Some(order) => order.eq_ignore_ascii_case("asc"),
        None => args.status == "pending",
    };
    let mut order = order_by(&Value::String(orderby.into()), ascending, query);
    // A search with a term not left out is ordered by relevance first,
    // unless another order is asked.
    let titled = query.search.iter().any(|term| !term.starts_with('-'));
    if titled && !query.exact && (is_empty_string(orderby.as_bytes()) || orderby == "relevance") {
        order.insert(0, (OrderBy::Relevance, false));
    }
    order
}

/// `_display_rows_hierarchical()`: page `page` of a tree of `pages`, a
/// subtree after its parents, orphans last; flat for a search.
fn tree_rows(
    site: &dyn PostsSite,
    pages: Vec<Post>,
    page: u64,
    per_page: u64,
    search: bool,
) -> Vec<(Post, usize)> {
    let start = (page - 1).saturating_mul(per_page);
    let mut rows = Tree {
        site,
        start,
        end: start.saturating_add(per_page),
        count: 0,
        rows: Vec::new(),
        children: HashMap::new(),
    };
    if search {
        for page in pages {
            rows.add(page, 0);
        }
        return rows.rows;
    }
    let mut parents = Vec::new();
    let mut top = Vec::new();
    for page in pages.into_iter().map(repaired) {
        if page.parent > 0 {
            if !rows.children.contains_key(&page.parent) {
                parents.push(page.parent);
            }
            rows.children.entry(page.parent).or_default().push(page);
        } else {
            top.push(page);
        }
    }
    for page in top {
        let id = page.id;
        if !rows.add(page, 0) {
            break;
        }
        rows.children_of(id, 1);
    }
    for parent in parents {
        for orphan in rows.children.remove(&parent).unwrap_or_default() {
            if !rows.add(orphan, 0) {
                break;
            }
        }
    }
    rows.rows
}

/// `page` as a tree shows it: a page that is its own parent is a top one,
/// which PHP also writes.
fn repaired(mut page: Post) -> Post {
    if page.parent == page.id {
        page.parent = 0;
    }
    page
}

/// A tree of pages being paged: the rows on the page and the pages left.
struct Tree<'a> {
    site: &'a dyn PostsSite,
    start: u64,
    end: u64,
    count: u64,
    rows: Vec<(Post, usize)>,
    children: HashMap<u64, Vec<Post>>,
}

impl Tree<'_> {
    /// Counts `page` at `level`, a row if on the page; false past its end.
    fn add(&mut self, page: Post, level: usize) -> bool {
        if self.count >= self.end {
            return false;
        }
        if self.count >= self.start {
            self.rows.push((page, level));
        }
        self.count += 1;
        true
    }

    /// `_page_rows()`: the children of `parent` at `level`, and theirs,
    /// depth first without recursing.
    fn children_of(&mut self, parent: u64, level: usize) {
        let mut stack = vec![(self.take(parent), level)];
        while let Some((siblings, level)) = stack.last_mut() {
            let level = *level;
            let Some(page) = siblings.next() else {
                stack.pop();
                continue;
            };
            if self.count == self.start {
                let ancestors = ancestors(&|id| self.site.post(id), &page);
                let above = ancestors.len();
                for (i, id) in ancestors.iter().rev().enumerate() {
                    if let Some(ancestor) = self.site.post(*id).map(repaired) {
                        self.rows
                            .push((ancestor, (level + i).saturating_sub(above)));
                    }
                }
            }
            let id = page.id;
            if !self.add(page, level) {
                // Past the page's end nothing more is listed.
                break;
            }
            stack.push((self.take(id), level + 1));
        }
    }

    /// The children of `parent` not yet listed, which are then no orphans.
    fn take(&mut self, parent: u64) -> std::vec::IntoIter<Post> {
        self.children
            .remove(&parent)
            .unwrap_or_default()
            .into_iter()
    }
}

/// The posts list's query arguments this port reads.
#[derive(Default)]
pub struct ListArgs {
    /// `$_GET['post_type']`, posts for none.
    pub post_type: PostType,
    /// `$_GET['post_status']`, empty for none.
    pub status: String,
    /// `$_GET['orderby']`, if given.
    pub orderby: Option<String>,
    /// `$_GET['order']`, if given.
    pub order: Option<String>,
    /// `$_GET['paged']`, if given.
    pub paged: Option<String>,
    /// `$_GET['s']`, if given.
    pub search: Option<String>,
    /// `$_GET['mode']`, if given.
    pub mode: Option<String>,
    /// The user's `wp-settings-{ID}` cookie, if sent.
    pub settings: Option<String>,
    /// `$_GET['author']`, if given.
    pub author: Option<String>,
    /// `$_GET['all_posts']`, if given.
    pub all_posts: Option<String>,
    /// `$_GET['show_sticky']` is not empty.
    pub show_sticky: bool,
    /// `$_GET['m']`, empty for none.
    pub m: String,
    /// `$_GET['post_format']`, empty for none.
    pub post_format: String,
    /// The `cat` query var after `WP_Query` cleaned it, empty for none.
    pub cat: String,
    /// The term and date filters of `WP_Query` for the request.
    pub filters: PostQuery,
    /// `is_base_request()`: no arguments but `paged` and the post type.
    pub base: bool,
    /// The counts of a bulk action, as `BULK` names them, if given.
    pub counts: [Option<String>; 5],
    /// `$_REQUEST['ids']`, the posts acted on, if given.
    pub ids: Option<String>,
    /// The request's text arguments, for the hooks of the list's query.
    pub asked: std::collections::HashMap<String, String>,
    /// `$_GET['_wp_http_referer']` is not empty: the list's own form sent
    /// back, which `edit.php` redirects to the list without it.
    pub sent_back: bool,
}

/// The counts `edit.php` is sent back with after a bulk action, in the
/// order its notice reports them.
pub const BULK: [&str; 5] = ["updated", "locked", "deleted", "trashed", "untrashed"];

/// The arguments `edit.php` removes from the request after its notice.
const NOTICE_ARGS: [&[u8]; 6] = [
    b"locked",
    b"skipped",
    b"updated",
    b"deleted",
    b"trashed",
    b"untrashed",
];

/// `edit.php`'s bulk action notice, empty for none, `first` the global
/// post; `None` for an Edit link to a post type not ported.
fn bulk_notice(site: &dyn PostsSite, args: &ListArgs, first: Option<&Post>) -> Option<String> {
    let kind = &args.post_type;
    // Only posts, pages and patterns have messages of their own.
    let (one, many) = if *kind == PAGE {
        ("page", "pages")
    } else {
        ("post", "posts")
    };
    let mut messages = Vec::new();
    for (name, count) in BULK.into_iter().zip(&args.counts) {
        let count = count
            .as_deref()
            .map_or(0, |count| absint(&Value::String(count.into())));
        if count == 0 {
            continue;
        }
        let noun = if count == 1 { one } else { many };
        let n = number_format(count);
        messages.push(match name {
            "updated" => format!("{n} {noun} updated."),
            "locked" if count == 1 => format!("{n} {noun} not updated, somebody is editing it."),
            "locked" => format!("{n} {noun} not updated, somebody is editing them."),
            "deleted" => format!("{n} {noun} permanently deleted."),
            "trashed" => format!("{n} {noun} moved to the Trash."),
            _ => format!("{n} {noun} restored from the Trash."),
        });
        let Some(ids) = args.ids.as_deref() else {
            continue;
        };
        if name == "trashed" {
            let ids: String = ids
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == ',')
                .collect();
            let url = format!(
                "edit.php?post_type={}&doaction=undo&action=untrash&ids={ids}",
                kind.name
            );
            let url = crate::list_table::nonce_url(&url);
            messages.push(format!("<a href=\"{url}\">Undo</a>"));
        } else if name == "untrashed" && !ids.contains(',') {
            // `get_post( $ids[0] )`: the global post for an empty ID.
            let id = Value::String(ids.into());
            let post = if id.is_empty() {
                first.cloned()
            } else if id.is_numeric() {
                // No post has an ID below 1.
                u64::try_from(id.to_int()).ok().and_then(|id| site.post(id))
            } else {
                None
            };
            if let Some(post) = post.filter(|post| site.can_post("edit_post", post)) {
                let label = PostType::named(post.post_type.as_bytes(), site.own_types())?
                    .labels()
                    .edit_item;
                let link = format!("post.php?post={}&amp;action=edit", post.id);
                let link = text(&esc_url(BarSite::admin_url(site, &link).as_bytes()));
                messages.push(format!(
                    "<a href=\"{link}\">{}</a>",
                    esc_html(label.as_bytes())
                ));
            }
        }
    }
    if messages.is_empty() {
        return Some(String::new());
    }
    let message = messages.join(" ");
    let nonce = site.nonce("bulk-posts");
    Some(wp_admin_notice(
        &message,
        "message",
        "is-dismissible updated",
        true,
        &nonce,
    ))
}

/// `WP_Query`'s cleaning of `author` and `cat`: their digits, commas and
/// minus signs.
pub fn kept_ids(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_digit() || *c == ',' || *c == '-')
        .collect()
}

/// The sorted integers of a cleaned `author` or `cat`.
pub fn sorted_ids(kept: &str) -> Vec<i64> {
    let mut ids: Vec<i64> = kept
        .split(',')
        .map(|id| Value::String(id.as_bytes().to_vec()).to_int())
        .collect();
    ids.sort_unstable();
    ids
}

/// `author__in` and `author__not_in` of `ids`: any ID not above 0 leaves
/// out its posts, and then no others are listed alone.
pub(crate) fn author_lists(ids: &[i64]) -> (Vec<u64>, Vec<u64>) {
    let list = |positive: bool| -> Vec<u64> {
        ids.iter()
            .filter(|id| (**id > 0) == positive)
            .map(|id| id.unsigned_abs())
            .collect()
    };
    match list(false) {
        excluded if excluded.is_empty() => (list(true), Vec::new()),
        excluded => (Vec::new(), excluded),
    }
}

/// `WP_Query`'s `author` IDs, each once: none for an empty or zero value.
pub(crate) fn author_ids(raw: &str) -> Option<Vec<i64>> {
    let kept = kept_ids(raw);
    let value = Value::String(kept.clone().into_bytes());
    if is_empty_string(kept.as_bytes()) || value.is_numeric() && value.to_float() == 0.0 {
        return None;
    }
    let mut ids = sorted_ids(&kept);
    ids.dedup();
    Some(ids)
}

/// What a screen answers: its page, or a redirect to the URL given.
#[derive(Debug, PartialEq)]
pub enum Answer {
    /// The screen's HTML, with a 200.
    Page(String),
    /// A `302` to this URL.
    Redirect(String),
    /// `wp_die()`'s `403` with this message.
    Denied(&'static str),
    /// `wp_die()`'s `403` with a message made for the request.
    Forbidden(String),
    /// `wp_die()`'s default `500` with this message.
    Died(&'static str),
    /// `wp_die()`'s `404` with this message.
    Missing(&'static str),
    /// `wp_die()`'s `409` with this message.
    Conflict(&'static str),
    /// `wp_die()`'s default `500` with this message, made where it stops,
    /// after a redirect to this URL was sent, whose `Location` stays.
    DiedRedirecting(String, String),
    /// A user form's save refused: its screen shown again with these error
    /// messages (HTML, as `WP_Error::get_error_messages()` gives them).
    Again(Vec<String>),
    /// "Use This Page" saved: the Privacy screen shown with what it saved.
    PrivacySaved(crate::settings::PrivacySaved),
}

impl Answer {
    /// A screen's page, or `wp_die()`'s refusal from
    /// `wp-admin/includes/menu.php` when the menu turns the user away.
    pub fn from_page(page: Option<String>) -> Answer {
        page.map_or(
            Answer::Denied("Sorry, you are not allowed to access this page."),
            Answer::Page,
        )
    }
}

/// `prepare_items()`'s view mode: a non-empty request's, which PHP saves,
/// else the user's setting.
pub(crate) fn view_mode(
    site: &dyn PostsSite,
    mode: Option<&str>,
    settings: Option<&str>,
) -> String {
    match mode.filter(|mode| !is_empty_string(mode.as_bytes())) {
        Some("excerpt") => "excerpt".into(),
        Some(_) => "list".into(),
        None => user_setting(site, settings, "posts_list_mode").unwrap_or_else(|| "list".into()),
    }
}

/// Whether the list holds the user's own posts alone: a user who may not
/// edit others' posts, asking for no status, author or sticky posts.
fn own_only(site: &dyn PostsSite, args: &ListArgs) -> bool {
    !site.can(&args.post_type.cap("edit_others_posts"))
        && [
            args.status.as_str(),
            args.author.as_deref().unwrap_or_default(),
        ]
        .iter()
        .all(|arg| is_empty_string(arg.as_bytes()))
        && args
            .all_posts
            .as_deref()
            .is_none_or(|all| is_empty_string(all.as_bytes()))
        && !args.show_sticky
}

/// The query of a list screen's page, for the hooks of the main query.
pub struct ScreenQuery {
    /// The query as core makes it.
    pub query: PostQuery,
    /// The page asked for.
    pub page: u64,
    /// The rows a page shows.
    pub per_page: u64,
    /// The `orderby` and `order` query vars.
    pub order: (String, String),
}

/// The posts of a list screen as the extensions' hooks leave its query.
pub struct Screened {
    /// The page's posts.
    pub posts: Vec<Post>,
    /// How many the query matches on every page.
    pub found: u64,
    /// Whether an extension took the search out of the query.
    pub answered: bool,
}

/// The `orderby` and `order` vars `wp_edit_posts_query()` gives the query.
fn order_vars(kind: &PostType, args: &ListArgs) -> (String, String) {
    let (orderby, tree) = list_orderby(kind, args);
    let order = match &args.order {
        _ if tree => "asc",
        Some(order) => order,
        None if args.status == "pending" => "ASC",
        None => "",
    };
    (orderby, order.to_owned())
}

/// The query of the list's page `requested` and its order; a whole tree is
/// read for a hierarchical type in menu order.
fn list_query(
    site: &dyn PostsSite,
    args: &ListArgs,
    own_only: bool,
    per_page: u64,
    requested: u64,
    sticky_ids: &[u64],
) -> (PostQuery, String) {
    let kind = &args.post_type;
    let author_ids = author_ids(args.author.as_deref().unwrap_or_default());
    let (authors, excluded_authors) = if own_only {
        (vec![site.user_id()], Vec::new())
    } else {
        author_lists(&author_ids.clone().unwrap_or_default())
    };
    let (orderby, tree) = list_orderby(kind, args);
    let mut query = PostQuery {
        post_types: vec![kind.name.to_string()],
        statuses: filtered(site, kind, &args.status),
        authors,
        excluded_authors,
        limit: if tree {
            u32::MAX
        } else {
            u32::try_from(per_page).unwrap_or(u32::MAX)
        },
        ..args.filters.clone()
    };
    if args.show_sticky && !sticky_ids.is_empty() {
        query.include = Some(sticky_ids.to_vec());
    }
    query.order = sort(args, &query, &orderby, tree);
    if !tree {
        query.offset = u32::try_from((requested - 1).saturating_mul(per_page)).unwrap_or(u32::MAX);
    }
    (query, orderby)
}

/// The admin page of the posts list of `kind` around `content`.
fn edit_page(
    site: &dyn PostsSite,
    kind: &PostType,
    (screen, menu): (Screen, PageMenu),
    (canonical, origin): (&str, &str),
    browser: &Browser,
    late: &dyn Fn() -> (String, String),
) -> String {
    let (help, sidebar) = help(kind);
    let id = format!("edit-{}", kind.name);
    let labels = kind.labels();
    let title = labels.name;
    let archive = kind
        .own
        .as_ref()
        .filter(|_| kind.in_admin_bar())
        .and_then(|own| site.archive_link(&own.name));
    let view_items = esc_html(labels.view_items.as_bytes());
    let page = Page {
        screen,
        id: &id,
        title: &title,
        help: &help,
        sidebar,
        screen_options: "",
        styles: &[],
        scripts: &["inline-edit-post", "heartbeat"],
        late_scripts: &[],
        script_data: &[],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content: "",
        canonical,
        origin,
        view: archive.as_deref().map(|href| BarView {
            title: &view_items,
            href,
            about: About::Archive,
        }),
    };
    let extras = Extras {
        late: Some(late),
        ..Extras::default()
    };
    page_with_menu(site, &page, browser, &extras, menu)
}

/// `edit.php` for `args`: the list, a redirect from a page past the last or
/// a refusal; `None` for an Edit link in its notice not ported.
pub fn edit(
    site: &dyn PostsSite,
    args: &ListArgs,
    canonical: &str,
    origin: &str,
    request_uri: &str,
    browser: &Browser,
) -> Option<Answer> {
    let kind = &args.post_type;
    let file = kind.file("edit.php");
    let screen = Screen {
        pagenow: "edit.php",
        typenow: &kind.name,
        taxonomy: "",
        parent_file: Some(&file),
        submenu_file: Some(&file),
        plugin_page: None,
    };
    let Some(menu) = page_menu(site, &screen, crate::page::back(canonical, origin)) else {
        return Some(Answer::from_page(None));
    };
    if !site.can(&kind.cap("edit_posts")) {
        return Some(Answer::Denied(
            "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit posts in this post type.</p>",
        ));
    }
    if args.sent_back {
        return Some(Answer::Redirect(without_referer(request_uri)));
    }
    let own = site.own_posts(&kind.name);
    let filter = args.status.as_str();
    let author = args.author.as_deref().unwrap_or_default();
    let own_only = own > 0 && own_only(site, args);
    let per_page = per_page(site, &format!("edit_{}_per_page", kind.name), 20);
    let author_ids = author_ids(author);
    let sticky_ids = sticky_posts(&site.option("sticky_posts").unwrap_or_default());
    let requested = crate::list_table::pagenum(args.paged.as_deref());
    let (query, orderby) = list_query(site, args, own_only, per_page, requested, &sticky_ids);
    let display = kind.hierarchical() && orderby == "menu_order title";
    let page = ScreenQuery {
        query,
        page: requested,
        per_page,
        order: order_vars(kind, args),
    };
    let Screened {
        posts,
        found,
        answered,
    } = site.screen_posts(args, page);
    // A tree's pages are counted as listed.
    let total = if display { posts.len() as u64 } else { found };
    let pages = total.div_ceil(per_page);
    if pages > 0 && requested > pages {
        let page = pages.to_string();
        let to = add_query_arg(&[(b"paged", Some(page.as_bytes()))], request_uri.as_bytes());
        return Some(Answer::Redirect(text(&to)));
    }
    let notice = bulk_notice(site, args, posts.first())?;
    let (posts, levels) = if display {
        let searched = args
            .search
            .as_deref()
            .is_some_and(|s| !is_empty_string(s.as_bytes()));
        let rows = tree_rows(site, posts, requested, per_page, searched);
        let (posts, levels) = rows.into_iter().unzip();
        (posts, Some(levels))
    } else {
        (posts, None)
    };
    let listing = Listing {
        kind: kind.clone(),
        posts,
        levels,
        total,
        counts: site.status_counts(&kind.name, private_author(site, kind)),
        own,
        sticky: if sticky_ids.is_empty() || *kind != POST {
            0
        } else {
            site.sticky_count(&kind.name, &sticky_ids)
        },
        own_only,
        user: site.user_id(),
        filter: filter.into(),
        base: args.base,
        page: requested,
        pages,
        orderby: args.orderby.clone(),
        order: args.order.clone(),
        mine: own_only || Value::String(author.into()).to_int() == site.user_id() as i64,
        all_posts: args.all_posts.is_some(),
        show_sticky: args.show_sticky,
        author: author.into(),
        // `get_query_var( 'author' )` of an author query, which the authors
        // menu chooses.
        author_query: author_ids.map_or_else(String::new, |ids| {
            let ids: Vec<String> = ids.iter().map(i64::to_string).collect();
            ids.join(",")
        }),
        m: args.m.clone(),
        post_format: args.post_format.clone(),
        cat: args.cat.clone(),
        search: args.search.clone(),
        answered,
        mode: view_mode(site, args.mode.as_deref(), args.settings.as_deref()),
        notice,
    };
    // The columns, views and filters of the extensions run after the header's
    // hooks, as `edit.php` builds the list after `admin-header.php`.
    let late = || {
        let hidden = hidden_columns(site, &format!("edit-{}", kind.name));
        let hidden_keys: Vec<&str> = hidden.iter().map(String::as_str).collect();
        let columns = columns(kind, filter, args.orderby.is_some());
        let content = list_content(
            site,
            &listing,
            (&columns, &hidden_keys),
            (canonical, origin),
            request_uri,
        );
        let options = screen_options(site, kind, &columns, &hidden, per_page, &listing.mode);
        (options, content)
    };
    Some(Answer::Page(edit_page(
        site,
        kind,
        (screen, menu),
        (canonical, origin),
        browser,
        &late,
    )))
}

#[cfg(test)]
pub(crate) mod content;
#[cfg(test)]
pub(crate) mod tests;
