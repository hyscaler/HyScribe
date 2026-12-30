// SPDX-License-Identifier: AGPL-3.0-or-later

//! `edit-tags.php`: the categories and tags lists, `WP_Terms_List_Table`.

use std::collections::{HashMap, HashSet};

use hyscribe_kses::{esc_attr, esc_html, esc_textarea, esc_url};
use hyscribe_model::{Term, TermOrder, TermQuery};
use hyscribe_phpser::{
    Key, Maybe, Value, add_query_arg, is_empty_string, maybe_unserialize, php_trim,
    remove_query_arg, urldecode, urlencode,
};
use hyscribe_render::autop::wpautop;
use hyscribe_render::formatting::{convert_chars, wptexturize};
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::number_format;
use hyscribe_render::term_template::parse_orderby;

use crate::actions::{ajax_response, wp_ajax};
use crate::admin_bar::BarSite;
use crate::list_table::{
    Column, Order, Paging, Sort, bulk_actions, column_headers, fill, ordered_search_box,
    row_actions, screen_options, search_subtitle, table_description, wp_nonce_field,
};
use crate::menu::{Screen, esc_link, link};
use crate::own_taxonomies::{TaxLabels, TaxonomyScreen};
use crate::page::{HelpTab, Page, Request, admin_page, table_view, wp_admin_notice};
use crate::posts::{Answer, PostsSite, hidden_columns, per_page, term_name, term_options};

/// What the terms lists ask of the site beyond the posts list's.
pub trait TermsSite: PostsSite {
    /// `get_term_link( $term, $taxonomy )`.
    fn term_link(&self, term: &Term, taxonomy: &str) -> String;
    /// The terms `query` selects, in its order.
    fn list_terms(&self, query: &TermQuery) -> Vec<Term>;
    /// `wp_count_terms()` of `taxonomy`, those `search` finds when given.
    fn count_terms(&self, taxonomy: &str, search: Option<&str>) -> u64;
}

/// A taxonomy the lists show, as `register_taxonomy()` made it, on the
/// screen of a post type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taxonomy {
    /// Its name.
    name: String,
    /// Its labels.
    labels: TaxLabels,
    /// Its query var, which the count links filter the posts list by.
    query_var: Option<String>,
    /// `hierarchical`.
    hierarchical: bool,
    /// `cap->manage_terms`, `cap->edit_terms` and `cap->delete_terms`.
    manage_cap: String,
    edit_cap: String,
    delete_cap: String,
    /// `publicly_queryable`: its terms have archives.
    viewable: bool,
    /// `show_ui`: whether the taxonomy has a term management screen.
    show_ui: bool,
    /// The post type of the screen, `$post_type`: posts unless another of
    /// the taxonomy's was asked for.
    post_type: String,
    /// `$typenow`: the post type asked for, else posts when the taxonomy is
    /// registered for them, else none.
    typenow: String,
    /// `$object_type`: the post types it is registered for.
    object_types: Vec<String>,
    /// Registered by an extension, not core.
    own: bool,
}

impl Taxonomy {
    /// Categories, which nest.
    pub(crate) fn category() -> Taxonomy {
        Taxonomy {
            name: "category".into(),
            labels: TaxLabels::registered(true, &[]),
            query_var: Some("category_name".into()),
            hierarchical: true,
            manage_cap: "manage_categories".into(),
            edit_cap: "manage_categories".into(),
            delete_cap: "manage_categories".into(),
            viewable: true,
            show_ui: true,
            post_type: "post".into(),
            typenow: "post".into(),
            object_types: vec!["post".into()],
            own: false,
        }
    }

    /// Tags.
    pub(crate) fn post_tag() -> Taxonomy {
        Taxonomy {
            name: "post_tag".into(),
            labels: TaxLabels::registered(false, &[]),
            query_var: Some("tag".into()),
            hierarchical: false,
            manage_cap: "manage_post_tags".into(),
            edit_cap: "manage_post_tags".into(),
            delete_cap: "manage_post_tags".into(),
            viewable: true,
            show_ui: true,
            post_type: "post".into(),
            typenow: "post".into(),
            object_types: vec!["post".into()],
            own: false,
        }
    }

    /// A taxonomy an extension registered, on the screen of `post_type`
    /// when it is one the taxonomy is registered for.
    pub fn registered(screen: &TaxonomyScreen, post_type: Option<&str>) -> Taxonomy {
        let asked = post_type
            .filter(|&asked| asked == "post" || screen.object_types.iter().any(|t| t == asked));
        let typenow = match asked {
            Some(asked) => asked,
            None if screen.object_types.iter().any(|t| t == "post") => "post",
            None => "",
        };
        Taxonomy {
            name: screen.name.clone(),
            labels: screen.labels.clone(),
            query_var: screen.query_var.clone(),
            hierarchical: screen.hierarchical,
            manage_cap: screen.manage_terms.clone(),
            edit_cap: screen.edit_terms.clone(),
            delete_cap: screen.delete_terms.clone(),
            viewable: screen.viewable,
            show_ui: screen.show_ui,
            post_type: asked.unwrap_or("post").into(),
            typenow: typenow.into(),
            object_types: screen.object_types.clone(),
            own: true,
        }
    }

    /// The core taxonomy the lists show by `name`, if any.
    pub fn named(name: &[u8]) -> Option<Self> {
        match name {
            b"category" => Some(Self::category()),
            b"post_tag" => Some(Self::post_tag()),
            _ => None,
        }
    }

    /// The taxonomy `name`, a core one or one of `own` with a screen, on
    /// the screen of `post_type`; `None` for none.
    pub fn find(name: &[u8], own: &[TaxonomyScreen], post_type: Option<&str>) -> Option<Self> {
        if let Some(core) = Taxonomy::named(name) {
            // The screens of core's taxonomies on another post type's menu
            // are not ported.
            return post_type
                .is_none_or(|post_type| post_type == "post")
                .then_some(core);
        }
        let screen = own
            .iter()
            .find(|screen| screen.show_ui && screen.name.as_bytes() == name)?;
        Some(Taxonomy::registered(screen, post_type))
    }

    /// `WP_Screen::get()` defaults a term screen to posts when no
    /// `post_type` was sent, including the screen of an Ajax row.
    pub fn for_screen(
        name: &[u8],
        own: &[TaxonomyScreen],
        post_type: Option<&str>,
    ) -> Option<Self> {
        Self::find(name, own, post_type.or(Some("post")))
    }

    /// `term.php`'s lookup: like [`Taxonomy::for_screen`], but keeps an
    /// extension taxonomy without `show_ui` so `term_edit` can run PHP's
    /// empty `tag_ID` redirect, missing term error and 403 refusal in order.
    pub(crate) fn for_edit(
        name: &[u8],
        own: &[TaxonomyScreen],
        post_type: Option<&str>,
    ) -> Option<Self> {
        let post_type = post_type.unwrap_or("post");
        if let Some(core) = Taxonomy::named(name) {
            return (post_type == "post").then_some(core);
        }
        let screen = own.iter().find(|screen| screen.name.as_bytes() == name)?;
        Some(Taxonomy::registered(screen, Some(post_type)))
    }

    /// Whether it is `category`, whose screens and notes differ from the others'.
    fn is_category(&self) -> bool {
        self.name == "category"
    }

    /// The nouns of `edit-tag-messages.php`'s messages: a core taxonomy's
    /// own, else `Item` and `Items`.
    fn message_nouns(&self) -> (&str, &str) {
        if self.own {
            ("Item", "Items")
        } else {
            (&self.labels.singular_name, &self.labels.name)
        }
    }

    /// Whether it is `post_tag`.
    fn is_post_tag(&self) -> bool {
        self.name == "post_tag"
    }

    fn hierarchical(&self) -> bool {
        self.hierarchical
    }

    /// Its `manage_terms` capability.
    fn manage_cap(&self) -> &str {
        &self.manage_cap
    }

    /// The post type its links carry, `get_edit_term_link()`'s: the screen's,
    /// else the first it is registered for.
    fn link_post_type(&self) -> &str {
        match self.typenow.as_str() {
            "" => self.object_types.first().map_or("", String::as_str),
            typenow => typenow,
        }
    }

    /// The menu file and the item a screen of `post_type` is under, as
    /// `edit-tags.php` and `term.php` set `$parent_file` and `$submenu_file`.
    fn files(&self, post_type: &str) -> (String, String) {
        if post_type == "post" {
            (
                "edit.php".into(),
                format!("edit-tags.php?taxonomy={}", self.name),
            )
        } else {
            let parent = if post_type == "attachment" {
                "upload.php".to_string()
            } else {
                format!("edit.php?post_type={post_type}")
            };
            (
                parent,
                format!(
                    "edit-tags.php?taxonomy={}&amp;post_type={post_type}",
                    self.name
                ),
            )
        }
    }
}

/// The page template with the regions `{{edit}}` (only for a user who may
/// edit terms: the add form and Quick Edit) and `{{noedit}}` (for one who
/// may not) kept as `edit` says and the others dropped.
fn regions(template: &str, edit: bool) -> String {
    let mut page = template.to_string();
    for (name, kept) in [("edit", edit), ("noedit", !edit)] {
        let (open, close) = (format!("{{{{{name}}}}}"), format!("{{{{/{name}}}}}"));
        let mut rest = page.as_str();
        let mut out = String::new();
        while let Some((before, body)) = rest.split_once(&open) {
            out.push_str(before);
            let (inner, after) = body.split_once(&close).unwrap_or((body, ""));
            if kept {
                out.push_str(inner);
            }
            rest = after;
        }
        out.push_str(rest);
        page = out;
    }
    page
}

/// The terms list's query arguments this port reads.
pub struct TermArgs {
    /// `$_REQUEST['taxonomy']`.
    pub taxonomy: Taxonomy,
    /// `$_REQUEST['paged']`, if given.
    pub paged: Option<String>,
    /// `$_REQUEST['s']`, unslashed, if given.
    pub search: Option<String>,
    /// `$_REQUEST['orderby']`, unslashed, if given.
    pub orderby: Option<String>,
    /// `$_REQUEST['order']`, unslashed, if given.
    pub order: Option<String>,
    /// `$_REQUEST['message']`, the notice of an action, if given.
    pub message: Option<String>,
    /// `$_REQUEST['error']` is set: the action failed.
    pub error: bool,
}

/// `edit-tag-messages.php`'s `$message` for `$_REQUEST['message']`, if one.
fn term_message(taxonomy: &Taxonomy, message: Option<&str>) -> Option<String> {
    let (singular, plural) = taxonomy.message_nouns();
    let message = match Value::String(message?.into()).to_int() {
        1 => format!("{singular} added."),
        2 => format!("{singular} deleted."),
        3 => format!("{singular} updated."),
        4 => format!("{singular} not added."),
        5 => format!("{singular} not updated."),
        6 => format!("{plural} deleted."),
        _ => return None,
    };
    Some(message)
}

/// `edit-tag-messages.php`'s notice of `args`, if one: the message of an
/// action on the taxonomy's terms.
fn term_notice(args: &TermArgs) -> Option<String> {
    let message = term_message(&args.taxonomy, args.message.as_deref())?;
    let class = if args.error { "error" } else { "updated" };
    let classes = format!("is-dismissible {class}");
    Some(wp_admin_notice(&message, "message", &classes, true, ""))
}

/// `get_ancestors( $term_id, $taxonomy, 'taxonomy' )` over the terms by
/// ID: its parent's ID, then theirs, until one is missing or repeats.
fn ancestors(by_id: &HashMap<u64, &Term>, term: &Term) -> Vec<u64> {
    let mut ids = Vec::new();
    let mut seen = HashSet::new();
    let mut parent = term.parent;
    while parent != 0 && seen.insert(parent) {
        ids.push(parent);
        match by_id.get(&parent) {
            Some(above) => parent = above.parent,
            None => break,
        }
    }
    ids
}

/// A description through `term_description`'s display filters, the admin's
/// `wp_kses_data()` first.
pub fn shown_description(text: &[u8]) -> Vec<u8> {
    wpautop(&convert_chars(&wptexturize(&wp_kses_data(text), &[])), true)
}

/// `column_description()`: the description through `term_description`'s
/// filters, the admin's `wp_kses_data()` first; shortcodes are not ported.
fn column_description(text: &[u8]) -> String {
    let text = shown_description(text);
    if is_empty_string(&text) {
        return "<span aria-hidden=\"true\">&#8212;</span><span class=\"screen-reader-text\">No description</span>".into();
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// The list being printed: its taxonomy, every term and the request.
struct Listing<'a> {
    site: &'a dyn TermsSite,
    taxonomy: &'a Taxonomy,
    /// The terms listed, and the taxonomy's by ID where their parents count.
    terms: &'a [Term],
    by_id: HashMap<u64, &'a Term>,
    /// The parents `{$taxonomy}_children` caches, which alone are opened.
    cached: Option<HashSet<u64>>,
    columns: &'a [Column],
    hidden: &'a [&'a str],
    /// The request's path and query, which edit links come back to.
    request_uri: &'a str,
}

impl Listing<'_> {
    /// `single_row( $tag, $level )`.
    fn row(&self, term: &Term, level: usize) -> String {
        let name = term_name(&term.name);
        let mut out = format!(
            "<tr id=\"tag-{}\" class=\"level-{}\">",
            term.id,
            ancestors(&self.by_id, term).len()
        );
        for column in self.columns {
            let key = column.key.as_str();
            if key == "cb" {
                out.push_str(&format!(
                    "<td class=\"check-column\">{}</td>",
                    self.column_cb(term, &name)
                ));
                continue;
            }
            let mut classes = format!("{key} column-{key}");
            let primary = key == "name";
            if primary {
                classes.push_str(" has-row-actions column-primary");
            }
            if self.hidden.contains(&key) {
                classes.push_str(" hidden");
            }
            let label = hyscribe_kses::wp_strip_all_tags(column.label.as_bytes(), false);
            let attributes = format!("class='{classes}' data-colname=\"{}\"", esc_attr(&label));
            if primary {
                let label = if name.is_empty() {
                    String::new()
                } else {
                    format!(" aria-label=\"{}\"", esc_attr(name.as_bytes()))
                };
                out.push_str(&format!(
                    "<th {attributes} scope=\"row\"{label}>{}{}</th>",
                    self.column_name(term, level),
                    self.actions(term, &name)
                ));
                continue;
            }
            let cell = match key {
                "description" => column_description(&term.description),
                "slug" => editable_slug(&term.slug),
                _ => self.column_posts(term),
            };
            out.push_str(&format!("<td {attributes}>{cell}</td>"));
        }
        out.push_str("</tr>");
        out
    }

    /// `column_cb()`: a box for a term the user may delete.
    fn column_cb(&self, term: &Term, name: &str) -> String {
        if !self.site.can_for("delete_term", term.id) {
            return "&nbsp;".into();
        }
        let id = term.id;
        format!(
            "<input type=\"checkbox\" name=\"delete_tags[]\" value=\"{id}\" id=\"cb-select-{id}\" /><label for=\"cb-select-{id}\"><span class=\"screen-reader-text\">Select {name}</span></label>"
        )
    }

    /// `get_edit_term_link()` with the request to come back to, for a term
    /// the user may edit.
    fn edit_link(&self, term: &Term) -> Option<String> {
        if !self.site.can_for("edit_term", term.id) {
            return None;
        }
        let id = term.id.to_string();
        let link = add_query_arg(
            &[
                (b"taxonomy", Some(self.taxonomy.name.as_bytes())),
                (b"tag_ID", Some(id.as_bytes())),
                (
                    b"post_type",
                    Some(self.taxonomy.link_post_type().as_bytes()),
                ),
            ],
            BarSite::admin_url(self.site, "term.php").as_bytes(),
        );
        let referer = urlencode(self.request_uri.as_bytes());
        let link = add_query_arg(&[(b"wp_http_referer", Some(&referer))], &link);
        Some(String::from_utf8_lossy(&esc_url(&link)).into_owned())
    }

    /// `column_name()`: the name, padded to `level`, and the Quick Edit data.
    fn column_name(&self, term: &Term, level: usize) -> String {
        let pad = "&#8212; ".repeat(level);
        let mut name = term_name(format!("{pad} {}", term_name(&term.name)).as_bytes());
        if let Some(link) = self.edit_link(term) {
            name = format!("<a class=\"row-title\" href=\"{link}\">{name}</a>");
        }
        format!(
            "<strong>{name}</strong><br /><div class=\"hidden\" id=\"inline_{}\"><div class=\"name\">{}</div><div class=\"slug\">{}</div><div class=\"parent\">{}</div></div>",
            term.id,
            esc_attr(&term.name),
            editable_slug(esc_attr(&term.slug).as_bytes()),
            term.parent
        )
    }

    /// `handle_row_actions()` for the name column.
    fn actions(&self, term: &Term, name: &str) -> String {
        let mut actions: Vec<(&str, String)> = Vec::new();
        let quoted = |text: &str| esc_attr(format!("{text} &#8220;{name}&#8221;").as_bytes());
        if let Some(edit) = self.edit_link(term) {
            actions.push((
                "edit",
                format!(
                    "<a href=\"{}\" aria-label=\"{}\">Edit</a>",
                    edit,
                    quoted("Edit")
                ),
            ));
            actions.push((
                "inline hide-if-no-js",
                format!(
                    "<button type=\"button\" class=\"button-link editinline\" aria-label=\"{}\" aria-expanded=\"false\">Quick&nbsp;Edit</button>",
                    esc_attr(format!("Quick edit &#8220;{name}&#8221; inline").as_bytes())
                ),
            ));
        }
        if self.site.can_for("delete_term", term.id) {
            let nonce = self.site.nonce(&format!("delete-tag_{}", term.id));
            actions.push((
                "delete",
                format!(
                    "<a href=\"{}\" class=\"delete-tag aria-button-if-js\" aria-label=\"{}\">Delete</a>",
                    // `wp_nonce_url()` escapes for HTML only.
                    link(&format!(
                        "edit-tags.php?action=delete&amp;taxonomy={}&amp;tag_ID={}&amp;_wpnonce={nonce}",
                        crate::text(&urlencode(self.taxonomy.name.as_bytes())), term.id
                    )),
                    quoted("Delete")
                ),
            ));
        }
        // `is_term_publicly_viewable()`.
        if self.taxonomy.viewable {
            actions.push((
                "view",
                format!(
                    "<a href=\"{}\" aria-label=\"{}\">View</a>",
                    attribute_safe(&self.site.term_link(term, &self.taxonomy.name)),
                    esc_attr(format!("View &#8220;{name}&#8221; archive").as_bytes())
                ),
            ));
        }
        row_actions(&actions, false)
    }

    /// `column_posts()`: the count, linked to the posts list of the term.
    fn column_posts(&self, term: &Term) -> String {
        // The screen of no post type has no post type object to link to.
        if self.taxonomy.typenow.is_empty() {
            return number_format(term.count);
        }
        let name = self.taxonomy.name.as_bytes();
        let slug = Some(&term.slug[..]);
        let mut args: Vec<(&[u8], Option<&[u8]>)> = match &self.taxonomy.query_var {
            Some(var) => vec![(var.as_bytes(), slug)],
            None => vec![(&b"taxonomy"[..], Some(name)), (&b"term"[..], slug)],
        };
        if self.taxonomy.post_type != "post" {
            args.push((b"post_type", Some(self.taxonomy.post_type.as_bytes())));
        }
        let file = if self.taxonomy.post_type == "attachment" {
            &b"upload.php"[..]
        } else {
            b"edit.php"
        };
        let link = add_query_arg(&args, file);
        format!(
            "<a href='{}'>{}</a>",
            esc_link(&String::from_utf8_lossy(&link)),
            number_format(term.count)
        )
    }
    /// `_rows()` from `start` to `end`: a tree by name, a subtree after its
    /// parents and terms under unlisted parents left out; flat for a search.
    fn tree(&self, start: u64, end: u64, searching: bool) -> String {
        if searching {
            // A search lists what it finds flat.
            let skip = usize::try_from(start).unwrap_or(usize::MAX);
            let take = usize::try_from(end - start).unwrap_or(usize::MAX);
            let rows = self.terms.iter().skip(skip).take(take);
            return rows
                .map(|term| format!("\t{}", self.row(term, 0)))
                .collect();
        }
        let mut children: HashMap<u64, Vec<&Term>> = HashMap::new();
        for term in self.terms {
            children.entry(term.parent).or_default().push(term);
        }
        let mut below = |parent: u64| children.remove(&parent).unwrap_or_default().into_iter();
        let mut out = String::new();
        let mut count = 0;
        let mut stack = vec![(below(0), 0usize)];
        while let Some((siblings, level)) = stack.last_mut() {
            let level = *level;
            let Some(term) = siblings.next().filter(|_| count < end) else {
                stack.pop();
                continue;
            };
            if count == start {
                let above = ancestors(&self.by_id, term);
                // A term reached from the top has every ancestor listed.
                let parents = above.iter().rev().filter_map(|id| self.by_id.get(id));
                for (i, parent) in parents.enumerate() {
                    out.push('\t');
                    out.push_str(&self.row(parent, (level + i).saturating_sub(above.len())));
                }
            }
            if count >= start {
                out.push('\t');
                out.push_str(&self.row(term, level));
            }
            count += 1;
            // PHP opens only the parents its cached hierarchy knows.
            if self
                .cached
                .as_ref()
                .is_none_or(|parents| parents.contains(&term.id))
            {
                stack.push((below(term.id), level + 1));
            }
        }
        out
    }
}

/// A term `wp_insert_term()` added, as `get_term()` reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    /// The `wp_terms` and `wp_term_taxonomy` fields of the new term.
    pub term: Term,
    /// `term_group`.
    pub term_group: i64,
    /// `term_taxonomy_id`.
    pub term_taxonomy_id: u64,
}

/// `single_row( $tag, $level )` in an Ajax answer, for the list of the
/// screen `edit-{$taxonomy}`; edit links come back to `referer`.
fn ajax_row(
    site: &dyn TermsSite,
    taxonomy: &Taxonomy,
    term: &Term,
    level: Option<usize>,
    referer: &str,
) -> String {
    let terms = site.terms(&taxonomy.name);
    let hidden = hidden_columns(site, &format!("edit-{}", taxonomy.name));
    let hidden: Vec<&str> = hidden.iter().map(String::as_str).collect();
    let columns = columns(false);
    let listing = Listing {
        site,
        taxonomy,
        terms: &[],
        by_id: terms.iter().map(|term| (term.id, term)).collect(),
        cached: None,
        columns: &columns,
        hidden: &hidden,
        request_uri: referer,
    };
    let level = level.unwrap_or_else(|| ancestors(&listing.by_id, term).len());
    listing.row(term, level)
}

/// A link as the terms list prints `get_term_link()`: unescaped, its
/// ampersands as they are, with the characters that would end the
/// attribute or open a tag percent-encoded.
fn attribute_safe(link: &str) -> String {
    link.replace('"', "%22")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('\'', "%27")
}

/// `wp_ajax_inline_save_tax()`'s answer: the row of the term saved, at
/// the depth of its parents.
pub fn saved_row(site: &dyn TermsSite, taxonomy: &Taxonomy, term: &Term, referer: &str) -> String {
    ajax_row(site, taxonomy, term, None, referer)
}

/// `wp_ajax_add_tag()`'s answer for a term not added: the error's code
/// and message.
pub fn add_failed(code: &str, message: &str) -> String {
    let error = format!("<wp_error code='{code}'><![CDATA[{message}]]></wp_error>");
    wp_ajax(&[ajax_response("add-tag", ("taxonomy", 0, "1"), &error, &[])])
}

/// `wp_ajax_add_tag()`'s answer for the term added: its rows and notice,
/// and the term.
pub fn term_added(
    site: &dyn TermsSite,
    taxonomy: &Taxonomy,
    added: &Added,
    referer: &str,
) -> String {
    let term = &added.term;
    let level = if taxonomy.hierarchical() {
        let terms = site.terms(&taxonomy.name);
        let by_id = terms.iter().map(|term| (term.id, term)).collect();
        ancestors(&by_id, term).len()
    } else {
        0
    };
    let no_parents = if taxonomy.hierarchical() {
        ajax_row(site, taxonomy, term, Some(level), referer)
    } else {
        String::new()
    };
    let parents = ajax_row(site, taxonomy, term, Some(0), referer);
    let notice = format!("{} added.", taxonomy.message_nouns().0);
    let data = format!("<response_data><![CDATA[{notice}]]></response_data>");
    let rows = [
        ("parents", parents.as_bytes()),
        ("noparents", no_parents.as_bytes()),
        ("notice", notice.as_bytes()),
    ];
    let numbers = [
        term.id.to_string(),
        added.term_group.to_string(),
        added.term_taxonomy_id.to_string(),
        term.parent.to_string(),
        term.count.to_string(),
    ];
    // The term as `single_row()` left it, sanitized for display.
    let (name, description) = (term_name(&term.name), shown_description(&term.description));
    let fields: [(&str, &[u8]); 10] = [
        ("term_id", numbers[0].as_bytes()),
        ("name", name.as_bytes()),
        ("slug", &term.slug),
        ("term_group", numbers[1].as_bytes()),
        ("term_taxonomy_id", numbers[2].as_bytes()),
        ("taxonomy", taxonomy.name.as_bytes()),
        ("description", &description),
        ("parent", numbers[3].as_bytes()),
        ("count", numbers[4].as_bytes()),
        ("filter", b"raw"),
    ];
    wp_ajax(&[
        ajax_response("add-tag", ("taxonomy", 0, "1"), &data, &rows),
        ajax_response(
            "add-tag",
            ("term", 0, &level.to_string()),
            "<response_data><![CDATA[]]></response_data>",
            &fields,
        ),
    ])
}

/// `editable_slug`'s filters: the slug decoded, for a textarea.
fn editable_slug(slug: &[u8]) -> String {
    String::from_utf8_lossy(&esc_textarea(&urldecode(slug))).into_owned()
}

/// The list's columns, sorted as `get_sortable_columns()` sorts them; the
/// name's caption says whether a tree is listed.
fn columns(tree: bool) -> Vec<Column> {
    let sort = |orderby: &'static str, abbr: &'static str, caption: &'static str, initial| {
        Some(Sort {
            orderby: orderby.into(),
            desc_first: false,
            abbr: abbr.into(),
            caption: caption.into(),
            initial,
        })
    };
    let column = |key: &'static str, label: &str, sort| Column {
        key: key.into(),
        label: label.into(),
        sort,
        primary: key == "name",
    };
    let caption = if tree {
        "Table ordered hierarchically."
    } else {
        "Table ordered by Name."
    };
    vec![
        column("cb", "<input type=\"checkbox\" />", None),
        column("name", "Name", sort("name", "Name", caption, Some("asc"))),
        column(
            "description",
            "Description",
            sort(
                "description",
                "Description",
                "Table ordered by Description.",
                None,
            ),
        ),
        column(
            "slug",
            "Slug",
            sort("slug", "Slug", "Table ordered by Slug.", None),
        ),
        column(
            "posts",
            "Count",
            sort("count", "Count", "Table ordered by Posts Count.", None),
        ),
    ]
}

/// The parents a stored `{$taxonomy}_children` caches, as
/// `_get_term_hierarchy()` reads it; none when it is not an array.
fn cached_parents(stored: &[u8]) -> Option<HashSet<u64>> {
    match maybe_unserialize(stored) {
        Maybe::Value(Value::Array(parents)) => Some(
            parents
                .iter()
                .filter_map(|(key, _)| match key {
                    Key::Int(id) => u64::try_from(*id).ok(),
                    Key::String(_) => None,
                })
                .collect(),
        ),
        _ => None,
    }
}

const PAGE: &str = include_str!("terms/page.html");

const HELP_CATEGORIES: &str = "<p>You can use categories to define sections of your site and group related posts. The default category is &#8220;Uncategorized&#8221; until you change it in your <a href=\"options-writing\">writing settings</a>.</p>";

const HELP_TAGS: &str = "<p>You can assign keywords to your posts using <strong>tags</strong>. Unlike categories, tags have no hierarchy, meaning there is no relationship from one tag to another.</p>";

const HELP_DIFFERENCE: &str = "<p>What&#8217;s the difference between categories and tags? Normally, tags are ad-hoc keywords that identify important information in your post (names, subjects, etc) that may or may not recur in other posts, while categories are pre-determined sections. If you think of your site like a book, the categories are like the Table of Contents and the tags are like the terms in the index.</p>";

const HELP_FIELDS: &str = "<li><strong>Name</strong> &mdash; The name is how it appears on your site.</li><li><strong>Slug</strong> &mdash; The &#8220;slug&#8221; is the URL-friendly version of the name. It is usually all lowercase and contains only letters, numbers, and hyphens.</li>";

const HELP_PARENT: &str = "<li><strong>Parent</strong> &mdash; Categories, unlike tags, can have a hierarchy. You might have a Jazz category, and under that have child categories for Bebop and Big Band. Totally optional. To create a subcategory, just choose another category from the Parent dropdown.</li>";

const HELP_DESCRIPTION: &str = "<li><strong>Description</strong> &mdash; The description is not prominent by default; however, some themes may display it.</li></ul><p>You can change the display of this screen using the Screen Options tab to set how many items are displayed per screen and to display/hide columns in the table.</p>";

/// `edit-tags.php`'s help tabs for `taxonomy` and its sidebar.
fn help(taxonomy: &Taxonomy) -> ([String; 2], String) {
    let categories = taxonomy.is_category();
    let (overview, lower, parent, article) = if categories {
        (
            HELP_CATEGORIES,
            "category",
            HELP_PARENT,
            "posts-categories-screen/\">Documentation on Categories",
        )
    } else {
        (
            HELP_TAGS,
            "tag",
            "",
            "posts-tags-screen/\">Documentation on Tags",
        )
    };
    (
        [
            format!("{overview}{HELP_DIFFERENCE}"),
            format!(
                "<p>When adding a new {lower} on this screen, you&#8217;ll fill in the following fields:</p><ul>{HELP_FIELDS}{parent}{HELP_DESCRIPTION}"
            ),
        ],
        format!(
            "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/{article}</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>"
        ),
    )
}

/// The notes under the list: the default category's, and the converter
/// for those who may import.
fn notes(site: &dyn TermsSite, taxonomy: &Taxonomy, terms: &[Term]) -> String {
    let import = site.can("import");
    let converter = BarSite::admin_url(site, "import.php");
    if !taxonomy.is_category() {
        if !taxonomy.is_post_tag() || !import {
            return String::new();
        }
        return format!(
            "<div class=\"form-wrap edit-term-notes\">\n<p>\n\tTags can be selectively converted to categories using the <a href=\"{converter}\">tag to category converter</a>.\t</p>\n</div>\n\t"
        );
    }
    let default = Value::String(site.option("default_category").unwrap_or_default()).to_int();
    let name = terms
        .iter()
        .find(|term| term.id as i64 == default)
        .map(|term| String::from_utf8_lossy(&term.name).into_owned())
        .unwrap_or_default();
    let mut out = format!(
        "<div class=\"form-wrap edit-term-notes\">\n<p>\n\tDeleting a category does not delete the posts in that category. Instead, posts that were only assigned to the deleted category are set to the default category <strong>{name}</strong>. The default category cannot be deleted.</p>\n"
    );
    if import {
        out.push_str(&format!(
            "\t\t<p>\n\t\tCategories can be selectively converted to tags using the <a href=\"{converter}\">category to tag converter</a>.\t</p>\n"
        ));
    }
    out.push_str("\t</div>\n");
    out
}

/// A request argument trimmed, `None` when it is missing or empty.
fn given(value: Option<&str>) -> Option<String> {
    value
        .filter(|value| !is_empty_string(value.as_bytes()))
        .map(|value| String::from_utf8_lossy(php_trim(value.as_bytes())).into_owned())
}

/// `parse_order()`: what reads ASC ascends, anything else descends.
fn descending(args: &TermArgs) -> bool {
    given(args.order.as_deref()).is_some_and(|order| !order.eq_ignore_ascii_case("asc"))
}

/// `prepare_items()`: the terms of the page starting at `start`, a whole
/// `tree` for a hierarchical taxonomy in no other order.
fn page_terms(
    site: &dyn TermsSite,
    args: &TermArgs,
    search: Option<String>,
    tree: bool,
    start: u64,
    per_page: u64,
) -> Vec<Term> {
    let taxonomy = &args.taxonomy;
    let descending = descending(args);
    let base = TermQuery {
        taxonomy: taxonomy.name.clone(),
        search,
        ..TermQuery::default()
    };
    // A hierarchical taxonomy is sorted whole and sliced, as PHP does.
    let page_of = |terms: Vec<Term>| {
        let skip = usize::try_from(start).unwrap_or(usize::MAX);
        let take = usize::try_from(per_page).unwrap_or(usize::MAX);
        terms.into_iter().skip(skip).take(take).collect()
    };
    if tree {
        return site.list_terms(&TermQuery {
            order: Some((TermOrder::Name, descending)),
            ..base
        });
    }
    let orderby = given(args.orderby.as_deref());
    match parse_orderby(orderby.as_deref().unwrap_or("name").as_bytes(), false) {
        Some(order) if taxonomy.hierarchical() => page_of(site.list_terms(&TermQuery {
            order: order.map(|order| (order, descending)),
            ..base
        })),
        Some(order) => site.list_terms(&TermQuery {
            order: order.map(|order| (order, descending)),
            limit: Some(per_page),
            offset: start,
            ..base
        }),
        // The query fails, as PHP's does.
        None => Vec::new(),
    }
}

/// `WP_Terms_List_Table::display()` of `rows`: the nonce, the navigation
/// and the table.
fn list_table(
    listing: &Listing<'_>,
    args: &TermArgs,
    request: &Request<'_>,
    rows: &str,
    empty: bool,
    paging: Paging,
) -> String {
    let (site, taxonomy, columns) = (listing.site, listing.taxonomy, listing.columns);
    let order = Order {
        orderby: args.orderby.as_deref(),
        desc: args.order.as_deref() == Some("desc"),
    };
    let actions: &[(&str, &str)] = if site.can(&taxonomy.delete_cap) {
        &[("delete", "Delete")]
    } else {
        &[]
    };
    let heading = esc_html(taxonomy.labels.items_list_navigation.as_bytes());
    let tablenav = |which| {
        format!(
            "\t<div class=\"tablenav {which}\">\n\n\t\t\t\t<div class=\"alignleft actions bulkactions{}\">\n\t\t\t{}\t\t</div>\n\t\t{}\n\t\t<br class=\"clear\" />\n\t</div>\n\t\t",
            if empty { " hidden" } else { "" },
            bulk_actions(which, actions),
            paging.nav(which, &heading, request.canonical)
        )
    };
    let unpaged = crate::list_table::columns_url(request.origin, listing.request_uri);
    let mut list = format!(
        "{}{}<h2 class='screen-reader-text'>{}</h2><table class=\"wp-list-table widefat fixed striped {} tags\">\n\t\t{}\t<thead>\n\t<tr>\n\t\t{}\t</tr>\n\t</thead>\n\n\t<tbody id=\"the-list\"\n\t\t data-wp-lists='list:tag'\t\t>\n\t\t{rows}\t</tbody>\n\n\t<tfoot>\n\t<tr>\n\t\t{}\t</tr>\n\t</tfoot>\n\n</table>\n\t\t",
        wp_nonce_field(site, "bulk-tags", "_wpnonce", listing.request_uri),
        tablenav("top"),
        esc_html(taxonomy.labels.items_list.as_bytes()),
        table_view(site),
        table_description(columns, &order),
        column_headers(columns, listing.hidden, &order, &unpaged, 1, true),
        column_headers(columns, listing.hidden, &order, &unpaged, 2, false)
    );
    if !empty {
        list.push_str(&tablenav("bottom"));
    }
    list
}

/// The add form's parent field of a hierarchical taxonomy, over `terms`.
fn parent_field(taxonomy: &Taxonomy, terms: &[Term]) -> String {
    if !taxonomy.hierarchical() {
        return String::new();
    }
    let description = if taxonomy.is_category() {
        "Categories, unlike tags, can have a hierarchy. You might have a Jazz category, and under that have children categories for Bebop and Big Band. Totally optional."
    } else {
        &taxonomy.labels.parent_field_description
    };
    let description = esc_html(description.as_bytes());
    format!(
        "\t<div class=\"form-field term-parent-wrap\">\n\t<label for=\"parent\">{}</label>\n\t\t<select  name='parent' id='parent' class='postform' aria-describedby=\"parent-description\">\n\t<option value='-1'>None</option>\n{}</select>\n\t\t\t\t<p id=\"parent-description\">{description}</p>\n\t</div>\n",
        esc_html(taxonomy.labels.parent_item.as_bytes()),
        term_options(terms, "")
    )
}

/// `edit-tags.php` for `args`: the terms of a taxonomy and the form to add
/// one, refused to a user who may not manage them.
pub fn edit_tags(site: &dyn TermsSite, args: &TermArgs, request: &Request) -> Answer {
    let taxonomy = &args.taxonomy;
    if !site.can(taxonomy.manage_cap()) {
        return Answer::Denied(
            "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to manage terms in this taxonomy.</p>",
        );
    }
    let option = format!("edit_{}_per_page", taxonomy.name);
    let per_page = per_page(site, &option, 20);
    let hierarchical = taxonomy.hierarchical();
    let searching = given(args.search.as_deref());
    // `WP_Term_Query` searches only for what is left once trimmed.
    let search = searching.clone().filter(|s| !is_empty_string(s.as_bytes()));
    // `prepare_items()` lists a whole tree unless another order is asked.
    let tree = hierarchical && given(args.orderby.as_deref()).is_none();
    let columns = columns(hierarchical && args.orderby.is_none());
    let screen_id = format!("edit-{}", taxonomy.name);
    let hidden = hidden_columns(site, &screen_id);
    let hidden_keys: Vec<&str> = hidden.iter().map(String::as_str).collect();
    // `get_column_count()`: the columns not hidden.
    let visible = columns
        .iter()
        .filter(|column| !hidden_keys.contains(&column.key.as_str()))
        .count();
    let total = site.count_terms(&taxonomy.name, search.as_deref());
    let pages = total.div_ceil(per_page);
    // `get_pagenum()`, and the last page for one past it.
    let page = crate::list_table::pagenum(args.paged.as_deref());
    if pages > 0 && page > pages {
        let last = pages.to_string();
        let to = add_query_arg(&[(b"paged", Some(last.as_bytes()))], request.uri.as_bytes());
        return Answer::Redirect(String::from_utf8_lossy(&to).into_owned());
    }
    // The request without the notice's arguments once it is shown.
    let notice = term_notice(args);
    let request_uri = match notice {
        Some(_) => String::from_utf8_lossy(&remove_query_arg(
            &[b"message", b"error"],
            request.uri.as_bytes(),
        ))
        .into_owned(),
        None => request.uri.to_string(),
    };
    let request_uri = request_uri.as_str();
    let start = (page - 1).saturating_mul(per_page);
    let items = page_terms(site, args, search, tree, start, per_page);
    // Every term by name, for ancestors and the add form, as a whole tree
    // lists them; tags are read only when one listed has a parent.
    let terms = if tree && searching.is_none() && !descending(args) {
        items.clone()
    } else if hierarchical || items.iter().any(|term| term.parent > 0) {
        site.terms(&taxonomy.name)
    } else {
        Vec::new()
    };
    let listing = Listing {
        site,
        taxonomy,
        terms: &items,
        by_id: terms.iter().map(|term| (term.id, term)).collect(),
        cached: if tree {
            site.option(&format!("{}_children", taxonomy.name))
                .and_then(|stored| cached_parents(&stored))
        } else {
            None
        },
        columns: &columns,
        hidden: &hidden_keys,
        request_uri,
    };
    let empty = items.is_empty();
    let rows = if empty {
        format!(
            "<tr class=\"no-items\"><td class=\"colspanchange\" colspan=\"{visible}\">{}</td></tr>",
            esc_html(taxonomy.labels.not_found.as_bytes())
        )
    } else if tree {
        listing.tree(start, start.saturating_add(per_page), searching.is_some())
    } else {
        items.iter().map(|term| listing.row(term, 0)).collect()
    };
    let paging = Paging { total, pages, page };
    let list = list_table(&listing, args, request, &rows, empty, paging);
    let requested = args.search.as_deref().unwrap_or_default();
    let can_edit = site.can(&taxonomy.edit_cap);
    let content = fill(
        &regions(PAGE, can_edit),
        &[
            ("title", esc_html(taxonomy.labels.name.as_bytes())),
            ("post_type", esc_attr(taxonomy.post_type.as_bytes())),
            (
                "name_description",
                esc_html(taxonomy.labels.name_field_description.as_bytes()),
            ),
            (
                "slug_description",
                esc_html(taxonomy.labels.slug_field_description.as_bytes()),
            ),
            (
                "description_description",
                esc_html(taxonomy.labels.desc_field_description.as_bytes()),
            ),
            ("subtitle", search_subtitle(requested)),
            ("notice", notice.unwrap_or_default()),
            ("taxonomy", esc_attr(taxonomy.name.as_bytes())),
            ("screen", esc_attr(screen_id.as_bytes())),
            (
                "search",
                ordered_search_box(
                    (&esc_html(taxonomy.labels.search_items.as_bytes()), "tag"),
                    requested,
                    (args.orderby.as_deref(), args.order.as_deref()),
                    empty,
                ),
            ),
            ("add", esc_html(taxonomy.labels.add_new_item.as_bytes())),
            (
                "add_attr",
                esc_attr(taxonomy.labels.add_new_item.as_bytes()),
            ),
            (
                "nonce_field",
                wp_nonce_field(site, "add-tag", "_wpnonce_add-tag", request_uri),
            ),
            ("parent", parent_field(taxonomy, &terms)),
            ("list", list),
            ("notes", notes(site, taxonomy, &terms)),
            (
                "focus",
                if request.browser.is_mobile() {
                    String::new()
                } else {
                    "<script>\ntry{document.forms.addtag['tag-name'].focus();}catch(e){}\n</script>\n\t".into()
                },
            ),
            ("columns", visible.to_string()),
            ("update", esc_html(taxonomy.labels.update_item.as_bytes())),
            ("nonce:taxinlineeditnonce", site.nonce("taxinlineeditnonce")),
        ],
    );
    let screen_options = screen_options(
        &columns,
        &hidden,
        &option,
        per_page,
        "",
        site.nonce("screen-options-nonce"),
    );
    // The menu lets in whoever may manage terms.
    Answer::from_page(tags_page(
        site,
        taxonomy,
        request,
        &screen_id,
        &content,
        (&screen_options, can_edit),
    ))
}

/// The admin page of the terms list around `content`.
fn tags_page(
    site: &dyn TermsSite,
    taxonomy: &Taxonomy,
    request: &Request<'_>,
    screen_id: &str,
    content: &str,
    (screen_options, can_edit): (&str, bool),
) -> Option<String> {
    // Only the screens of categories and tags have help.
    let ([overview, adding], sidebar) = if taxonomy.own {
        Default::default()
    } else {
        help(taxonomy)
    };
    let adding_title = format!("Adding {}", taxonomy.labels.name);
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: &overview,
        },
        HelpTab {
            id: "adding-terms",
            title: &adding_title,
            content: &adding,
        },
    ];
    let help: &[HelpTab] = if taxonomy.own { &[] } else { &help };
    let (parent, submenu) = taxonomy.files(&taxonomy.post_type);
    let page = Page {
        screen: Screen {
            pagenow: "edit-tags.php",
            typenow: &taxonomy.typenow,
            taxonomy: &taxonomy.name,
            parent_file: Some(&parent),
            submenu_file: Some(&submenu),
            plugin_page: None,
        },
        id: screen_id,
        title: &taxonomy.labels.name,
        help,
        sidebar: &sidebar,
        screen_options,
        styles: &[],
        scripts: if can_edit {
            &["admin-tags", "inline-edit-tax"]
        } else {
            &["admin-tags"]
        },
        late_scripts: &[],
        script_data: &[],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    admin_page(site, &page, request.browser)
}

mod edit;

pub use edit::{TermEditArgs, TermEditSite, term_edit};

#[cfg(test)]
pub(crate) mod content;
#[cfg(test)]
mod tests;
