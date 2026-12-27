// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic editor's meta boxes, `register_and_do_post_meta_boxes()`:
//! core's as the type supports them, then the extensions'.

use hyscribe_kses::{esc_attr, esc_html, esc_textarea};
use hyscribe_model::hooks::apply_filters_taking_any;
use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Value, is_empty_string, php_trim};
use hyscribe_render::date::{self, Zone, stored_unix};
use hyscribe_render::post::post_format_string;
use hyscribe_render::{comments_open_at, dropdown_pages, user_avatar};

use super::fields::fields_box;
use super::submit::submit_box;
use super::{Editor, revision_title};
use crate::admin_bar::BarSite;
use crate::dashboard::{listed, postbox};
use crate::editor::boxes::arrange;
use crate::list_table::fill;
use crate::media::attachment::{
    HIDDEN, author_box, comments_box, discussion_box, featured_box, oembed_cache, slug_box,
    thumbnail_id,
};
use crate::own_taxonomies::TaxLabels;
use crate::own_types::{OwnTaxonomy, TermsBox};
use crate::page::object;
use crate::posts::{
    ExtBox, default_template, post_format, printed, shown, term_options, terms_checklist,
};
use crate::text;

const CATEGORIES: &str = include_str!("categories.html");
const TAGS: &str = include_str!("tags.html");

/// What the Page Attributes box of a page ends with, whose screen has help.
const HELP_TEXT: &str = "<p class=\"post-attributes-help-text\">Need help? Use the Help tab above the screen title.</p>\n\t\t\t";

/// The order `do_meta_boxes()` and the Screen Options read priorities in.
const PRIORITIES: [&str; 4] = ["high", "core", "default", "low"];

/// The boxes of a page and how the user left them.
pub(super) struct Boxes {
    /// Every box in the order registered, of its context's priorities.
    registered: Vec<ExtBox>,
    /// The boxes in the order printed.
    arranged: Vec<ExtBox>,
    /// What core's boxes print, by id.
    core: Vec<(String, String)>,
    closed: Vec<String>,
    /// The ids of the boxes the user hides.
    pub(super) hidden: Vec<String>,
}

/// Core's boxes as `add_meta_box()` takes them, each with its markup.
#[derive(Default)]
struct Core {
    boxes: Vec<ExtBox>,
    insides: Vec<(String, String)>,
}

impl Core {
    fn add(&mut self, (id, title): (&str, &str), context: &str, inside: String) {
        let priority = if id == "postimagediv" { "low" } else { "core" };
        self.boxes.push(ExtBox {
            id: id.into(),
            title: title.into(),
            context: context.into(),
            priority: priority.into(),
            early: false,
        });
        self.insides.push((id.into(), inside));
    }
}

/// The boxes of the page.
pub(super) fn boxes(editor: &Editor, trash_notice: &str) -> Boxes {
    let (site, post) = (editor.site, editor.post);
    let name = &editor.kind.name;
    let hidden = format!("metaboxhidden_{name}");
    let hidden = match site.user_option(&hidden) {
        Some(_) => listed(site, &hidden),
        None if editor.kind.own().is_some() => vec!["slugdiv".into()],
        None => HIDDEN.map(str::to_string).into(),
    };
    let mut core = Core::default();
    side(editor, &mut core);
    normal(editor, &mut core, (&hidden, trash_notice));
    let mut registered = core.boxes;
    for own in site.extension_boxes(post) {
        let at = registered.iter().position(|b| b.id == own.id);
        match at.and_then(|at| registered.get_mut(at)) {
            // `add_meta_box()` keeps a box added again in the `core` priority.
            Some(_) if own.priority == "core" => {}
            Some(b) if (&b.context, &b.priority) == (&own.context, &own.priority) => {
                *b = own.clone();
                core.insides.retain(|(id, _)| *id != own.id);
            }
            other => {
                if other.is_some() {
                    registered.retain(|b| b.id != own.id);
                    core.insides.retain(|(id, _)| *id != own.id);
                }
                // Added before core's boxes for comments, the slug and the author.
                let late = ["commentstatusdiv", "commentsdiv", "slugdiv", "authordiv"];
                let before = registered
                    .iter()
                    .position(|b| late.contains(&b.id.as_str()))
                    .filter(|_| own.early);
                registered.insert(before.unwrap_or(registered.len()), own);
            }
        }
    }
    let mut arranged = registered.clone();
    arrange(site, name, &mut arranged);
    Boxes {
        registered,
        arranged,
        core: core.insides,
        closed: listed(site, &format!("closedpostboxes_{name}")),
        hidden,
    }
}

/// The boxes at the side: the Publish box, the terms, the attributes and
/// the featured image.
fn side(editor: &Editor, core: &mut Core) {
    let (site, post, kind) = (editor.site, editor.post, &editor.kind);
    let latest = editor.revisions.first().map(|latest| latest.id);
    let latest = latest
        .filter(|_| kind.supports("revisions") && editor.history && !editor.new)
        .filter(|_| editor.revisions.len() > 1)
        .map(|latest| (editor.revisions.len(), latest));
    if latest.is_some() {
        core.add(
            ("revisionsdiv", "Revisions"),
            "normal",
            revisions_box(editor),
        );
    }
    core.add(("submitdiv", "Publish"), "side", submit_box(editor, latest));
    let formats = site.post_formats();
    if !formats.is_empty() && kind.supports("post-formats") {
        core.add(("formatdiv", "Format"), "side", format_box(editor, formats));
    }
    for taxonomy in kind.taxonomies() {
        let id = if taxonomy.hierarchical {
            format!("{}div", taxonomy.name)
        } else {
            format!("tagsdiv-{}", taxonomy.name)
        };
        let inside = match &taxonomy.terms_box {
            Some(TermsBox::Categories) => categories_box(editor, &taxonomy),
            Some(TermsBox::Tags) => tags_box(editor, &taxonomy),
            Some(TermsBox::Own(action)) => own_terms_box(editor, &taxonomy, (&id, action)),
            None => continue,
        };
        core.add((&id, &taxonomy.label), "side", inside);
    }
    let templates = site.page_templates(&kind.name);
    if kind.supports("page-attributes") || !templates.is_empty() {
        core.add(
            ("pageparentdiv", &editor.labels.attributes),
            "side",
            attributes_box(editor, &templates),
        );
    }
    if editor.featured() && site.can("upload_files") {
        let labels = (
            editor.labels.set_featured_image.as_str(),
            editor.labels.remove_featured_image.as_str(),
        );
        core.add(
            (
                "postimagediv",
                &esc_html(editor.labels.featured_image.as_bytes()),
            ),
            "side",
            featured_box(site, post, thumbnail_id(site, post), labels),
        );
    }
}

/// `post_format_meta_box()`: the theme's `formats`, and the post's own.
fn format_box(editor: &Editor, formats: &[&str]) -> String {
    let own = post_format(editor.site, editor.post);
    let chosen = own.as_deref().unwrap_or("0");
    let radio = |(format, icon, value): (&str, &str, &str)| {
        format!(
            "<input type=\"radio\" name=\"post_format\" class=\"post-format\" id=\"post-format-{value}\" value=\"{value}\" {} /> <label for=\"post-format-{value}\" class=\"post-format-icon post-format-{icon}\">{}</label>\n",
            if chosen == format {
                " checked='checked'"
            } else {
                ""
            },
            post_format_string(icon.as_bytes())
        )
    };
    let other = own.as_deref().filter(|own| !formats.contains(own));
    let listed = formats.iter().copied().chain(other).map(|format| {
        let value = esc_attr(format.as_bytes());
        format!("\t\t\t\t\t\t<br />{}", radio((format, &value, &value)))
    });
    format!(
        "\t\t<div id=\"post-formats-select\">\n\t\t<fieldset>\n\t\t\t<legend class=\"screen-reader-text\">\n\t\t\t\tPost Formats\t\t\t</legend>\n\t\t\t{}{}\t\t\t\t\t</fieldset>\n\t</div>\n\t\t\t",
        radio(("0", "standard", "0")),
        listed.collect::<String>()
    )
}

/// The boxes under the editor.
fn normal(editor: &Editor, core: &mut Core, (hidden, trash_notice): (&[String], &str)) {
    let (site, post, kind) = (editor.site, editor.post, &editor.kind);
    let mut add = |id: &str, title: &str, inside| core.add((id, title), "normal", inside);
    if kind.supports("excerpt") {
        add("postexcerpt", "Excerpt", excerpt_box(post));
    }
    if kind.supports("trackbacks") {
        let (to_ping, pinged) = site.pings(post.id);
        add(
            "trackbacksdiv",
            "Send Trackbacks",
            trackbacks_box(&to_ping, &pinged),
        );
    }
    if kind.supports("custom-fields") {
        add("postcustom", "Custom Fields", fields_box(site, post.id));
    }
    let option = |name| site.option(name).unwrap_or_default();
    let close = (
        &*option("close_comments_for_old_posts"),
        &*option("close_comments_days_old"),
    );
    let open = |status: &str| {
        let of = (status, &*post.post_type, &*post.date_gmt);
        comments_open_at(close, of, site.clock().1)
    };
    let discussed = open(&post.comment_status) || open(&post.ping_status);
    let discussed = discussed || kind.supports("comments");
    if discussed {
        add("commentstatusdiv", "Discussion", discussion_box(post));
    }
    let published = ["publish", "private"].contains(&post.status.as_str());
    if published && (discussed || post.comment_count > 0) {
        let shown = !hidden.iter().any(|id| id == "commentsdiv");
        add(
            "commentsdiv",
            "Comments",
            comments_box(site, post, editor.request, shown, trash_notice),
        );
    }
    if editor.slug_shown() {
        add("slugdiv", "Slug", slug_box(post));
    }
    if kind.supports("author") && site.can(&kind.cap("edit_others_posts")) {
        let authors = author_box(site, post, &kind.cap("edit_posts"));
        add("authordiv", "Author", authors);
    }
}

impl Boxes {
    /// Whether the page has the box `id`.
    pub(super) fn listed(&self, id: &str) -> bool {
        self.registered.iter().any(|b| b.id == id)
    }

    /// The boxes the Screen Options list, by the context first registered
    /// and by priority.
    pub(super) fn labelled(&self) -> impl Iterator<Item = (&str, &str)> {
        let mut contexts: Vec<&str> = Vec::new();
        for b in &self.registered {
            if !contexts.contains(&b.context.as_str()) {
                contexts.push(&b.context);
            }
        }
        let places = contexts
            .into_iter()
            .flat_map(|context| PRIORITIES.map(|priority| (context, priority)));
        places
            .flat_map(|place| {
                let here = move |b: &&ExtBox| (b.context.as_str(), b.priority.as_str()) == place;
                self.registered.iter().filter(here)
            })
            .filter(|b| b.id != "submitdiv")
            .map(|b| (b.id.as_str(), b.title.as_str()))
    }

    /// `do_meta_boxes( null, $context, $post )`.
    pub(super) fn container(&self, editor: &Editor, context: &str) -> String {
        let boxes: String = self
            .arranged
            .iter()
            .filter(|b| b.context == context)
            .map(|b| {
                let inside = self.core.iter().find(|(id, _)| *id == b.id);
                let inside = match inside {
                    Some((_, inside)) => inside.clone(),
                    None => {
                        let own = editor.site.extension_box(editor.post, &b.id);
                        own.unwrap_or_default()
                    }
                };
                postbox(
                    &b.id,
                    &b.title,
                    self.closed.contains(&b.id),
                    self.hidden.contains(&b.id),
                    &inside,
                )
            })
            .collect();
        format!("<div id=\"{context}-sortables\" class=\"meta-box-sortables\">{boxes}</div>")
    }
}

/// `do_action( 'edit_form_advanced', $post )` between the normal and the
/// advanced boxes: core asks for the embeds of a saved post first.
pub(super) fn after_normal(editor: &Editor, message: u64) -> String {
    let embeds = if message != 0 {
        oembed_cache(editor.site, editor.post.id)
    } else {
        String::new()
    };
    embeds + &editor.printed("edit_form_advanced")
}

/// `wp_list_post_revisions( $post )`.
fn revisions_box(editor: &Editor) -> String {
    let (site, now) = (editor.site, editor.site.clock().1);
    let rows: String = editor
        .revisions
        .iter()
        .filter(|revision| site.can_post("read_post", revision))
        .map(|revision| {
            let author = site.userdata(revision.author).unwrap_or_default();
            let avatar = user_avatar(&|name| site.option(name), &author, 24);
            let link = BarSite::admin_url(site, &format!("revision.php?revision={}", revision.id));
            let modified = stored_unix(&revision.modified_gmt, Zone::Utc);
            let title = revision_title(revision);
            let (date, kind) = title.split_once(" [").unwrap_or((&title, ""));
            let kind = if kind.is_empty() { "" } else { " [Autosave]" };
            format!(
                "\t<li>{} {}, {} ago (<a href='{link}'>{date}</a>){kind}</li>\n",
                text(&avatar),
                text(&author.display_name),
                date::human_time_diff(modified, now)
            )
        })
        .collect();
    format!(
        "<div class='hide-if-js'><p>JavaScript must be enabled to use this feature.</p></div>\n<ul class='post-revisions hide-if-no-js'>\n{rows}</ul>"
    )
}

/// The field of a taxonomy's terms, in the form as an array.
pub(super) fn checklist_field(taxonomy: &str) -> String {
    match taxonomy {
        "category" => "post_category".into(),
        name => format!("tax_input[{}]", esc_attr(name.as_bytes())),
    }
}

/// The list of parents for a term to add to `taxonomy`.
pub(super) fn parents(taxonomy: &str, labels: &TaxLabels, terms: &[Term]) -> String {
    let tax = esc_attr(taxonomy.as_bytes());
    let chosen = if terms.is_empty() {
        " selected='selected'"
    } else {
        ""
    };
    format!(
        "<select  name='new{tax}_parent' id='new{tax}_parent' class='postform'>\n\t<option value='-1'{chosen}>&mdash; {} &mdash;</option>\n{}</select>\n",
        labels.parent_item,
        term_options(terms, "")
    )
}

/// `post_categories_meta_box()`.
fn categories_box(editor: &Editor, taxonomy: &OwnTaxonomy) -> String {
    let site = editor.site;
    let tax = esc_attr(taxonomy.name.as_bytes());
    let field = checklist_field(&taxonomy.name);
    let chosen: Vec<u64> = site
        .post_terms(editor.post, &taxonomy.name)
        .iter()
        .map(|term| term.id)
        .collect();
    let assigns = site.can(&taxonomy.assign_terms);
    let terms = site.terms(&taxonomy.name);
    let popular: String = site
        .popular_terms(&taxonomy.name)
        .iter()
        .filter_map(|id| terms.iter().find(|term| term.id == *id))
        .map(|term| {
            let id = term.id;
            let checked = if chosen.contains(&id) {
                "checked=\"checked\""
            } else {
                ""
            };
            let disabled = if assigns { "" } else { " disabled='disabled'" };
            format!(
                "\n\t\t<li id=\"popular-{tax}-{id}\" class=\"popular-category\">\n\t\t\t<label class=\"selectit\">\n\t\t\t\t<input id=\"in-popular-{tax}-{id}\" type=\"checkbox\" {checked} value=\"{id}\" {disabled} />\n\t\t\t\t{}\t\t\t</label>\n\t\t</li>\n\n\t\t",
                esc_html(&term.name)
            )
        })
        .collect();
    let labels = &taxonomy.labels;
    let checklist = terms_checklist(
        site,
        (&taxonomy.name, &format!("{field}[]")),
        &chosen,
        assigns,
    );
    fill(
        &shown(CATEGORIES, &|_| site.can(&taxonomy.edit_terms)),
        &[
            ("tax", tax.clone()),
            ("all_items", labels.all_items.clone()),
            ("most_used", esc_html(labels.most_used.as_bytes())),
            ("popular", popular),
            ("field", field),
            ("checklist", checklist),
            ("add_new_item", labels.add_new_item.clone()),
            ("new_item_name", esc_attr(labels.new_item_name.as_bytes())),
            ("parent_item_colon", labels.parent_item_colon.clone()),
            ("parents", parents(&taxonomy.name, labels, &terms)),
            ("add_new_value", esc_attr(labels.add_new_item.as_bytes())),
            ("nonce", site.nonce(&format!("add-{}", taxonomy.name))),
        ],
    )
}

/// What the callback on `action` prints in the box `id` of its `taxonomy`,
/// handed the post and the box as `do_meta_boxes()` hands them.
fn own_terms_box(editor: &Editor, taxonomy: &OwnTaxonomy, (id, action): (&str, &str)) -> String {
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let shown = object(vec![
        ("id", string(id)),
        ("title", string(&taxonomy.label)),
        ("callback", string(action)),
        ("args", object(vec![("taxonomy", string(&taxonomy.name))])),
    ]);
    printed(action, &[editor.hook_post.clone(), shown])
}

/// `post_tags_meta_box()`.
fn tags_box(editor: &Editor, taxonomy: &OwnTaxonomy) -> String {
    let site = editor.site;
    let assigns = site.can(&taxonomy.assign_terms);
    let terms = site.post_terms(editor.post, &taxonomy.name);
    // `get_terms_to_edit()`
    let names: Vec<&[u8]> = terms.iter().map(|term| term.name.as_slice()).collect();
    let names = esc_attr(&names.join(&b","[..]));
    let labels = &taxonomy.labels;
    fill(
        &shown(TAGS, &|name| match name {
            "none" => is_empty_string(names.as_bytes()),
            _ => assigns,
        }),
        &[
            ("tax", esc_attr(taxonomy.name.as_bytes())),
            ("add_or_remove", labels.add_or_remove_items.clone()),
            (
                "disabled",
                if assigns { "" } else { " disabled='disabled'" }.into(),
            ),
            ("terms", names.replace(',', ", ")),
            ("add_new_item", labels.add_new_item.clone()),
            ("separate", taxonomy.separate.clone()),
            ("no_terms", taxonomy.no_terms.clone()),
            ("choose", labels.choose_from_most_used.clone()),
        ],
    )
}

/// The select of the post's parent, as the `page_attributes_dropdown_pages_args`
/// callbacks ask for it; as core does where they ask for what is not theirs.
fn parents_dropdown(editor: &Editor) -> String {
    let (site, post, kind) = (editor.site, editor.post, &editor.kind);
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let args = [
        ("post_type", string(&kind.name)),
        ("exclude_tree", Value::Int(post.id.cast_signed())),
        ("selected", Value::Int(post.parent.cast_signed())),
        ("name", string("parent_id")),
        ("show_option_none", string("(no parent)")),
        ("sort_column", string("menu_order, post_title")),
        ("echo", Value::Int(0)),
    ];
    let args = object(args.into());
    let query = |query: &PostQuery| site.list_posts(query).0;
    let dropdown = |args: &Value| dropdown_pages(&query, &kind.name, args.as_array()?);
    let hook = "page_attributes_dropdown_pages_args";
    let asked = apply_filters_taking_any(hook, args.clone(), || vec![editor.hook_post.clone()]);
    dropdown(&asked)
        .or_else(|| dropdown(&args))
        .unwrap_or_default()
}

/// `page_attributes_meta_box()`, `templates` those of the type.
fn attributes_box(editor: &Editor, templates: &[(String, String)]) -> String {
    let (site, post, kind) = (editor.site, editor.post, &editor.kind);
    let mut out = String::new();
    if kind.hierarchical() {
        let parents = parents_dropdown(editor);
        if !parents.is_empty() {
            out.push_str(&format!(
                "<p class=\"post-attributes-label-wrapper parent-id-label-wrapper\"><label class=\"post-attributes-label\" for=\"parent_id\">Parent</label></p>\n\t\t\t{parents}\t\t\t"
            ));
        }
    }
    if !templates.is_empty() && !editor.posts_page {
        let chosen = site.meta(post, "_wp_page_template").unwrap_or_default();
        let options: String = templates
            .iter()
            .map(|(slug, title)| {
                let selected = if slug.as_bytes() == chosen {
                    " selected='selected'"
                } else {
                    ""
                };
                format!(
                    "\n\t<option value='{}' {selected}>{}</option>",
                    esc_attr(slug.as_bytes()),
                    esc_html(title.as_bytes())
                )
            })
            .collect();
        out.push_str(&format!(
            "<p class=\"post-attributes-label-wrapper page-template-label-wrapper\"><label class=\"post-attributes-label\" for=\"page_template\">Template</label>\n\t\t</p>\n<select name=\"page_template\" id=\"page_template\">\n\t\t<option value=\"default\">{}</option>\n\t\t{options}</select>\n",
            default_template(b"meta-box")
        ));
    }
    out.push('\t');
    if kind.supports("page-attributes") {
        let help = if kind.name == "page" { HELP_TEXT } else { "" };
        out.push_str(&format!(
            "<p class=\"post-attributes-label-wrapper menu-order-label-wrapper\"><label class=\"post-attributes-label\" for=\"menu_order\">Order</label></p>\n<input name=\"menu_order\" type=\"text\" size=\"4\" id=\"menu_order\" value=\"{}\" />\n\t\t{}\t\t{help}",
            post.menu_order,
            editor.printed("page_attributes_misc_attributes")
        ));
    }
    out
}

/// `post_excerpt_meta_box()`.
fn excerpt_box(post: &Post) -> String {
    format!(
        "<label class=\"screen-reader-text\" for=\"excerpt\">\n\tExcerpt</label><textarea rows=\"1\" cols=\"40\" name=\"excerpt\" id=\"excerpt\">{}</textarea>\n<p>\n\tExcerpts are optional hand-crafted summaries of your content that can be used in your theme. <a href=\"https://wordpress.org/documentation/article/what-is-an-excerpt-classic-editor/\">Learn more about manual excerpts</a>.</p>\n\t",
        text(&esc_textarea(&post.excerpt))
    )
}

/// `post_trackback_meta_box()`.
fn trackbacks_box(to_ping: &[u8], pinged: &[u8]) -> String {
    let done: String = php_trim(pinged)
        .split(|b| *b == b'\n')
        .map(|url| format!("\n\t<li>{}</li>", esc_html(url)))
        .collect();
    let done = if pinged.is_empty() {
        String::new()
    } else {
        format!("<p>Already pinged:</p><ul>{done}</ul>")
    };
    format!(
        "<p>\n\t<label for=\"trackback_url\">Send trackbacks to:</label>\n\t<input type=\"text\" name=\"trackback_url\" id=\"trackback_url\" class=\"code\" value=\"{}\" aria-describedby=\"trackback-url-desc\" /></p>\n<p id=\"trackback-url-desc\" class=\"howto\">Separate multiple URLs with spaces</p>\n<p>\n\tTrackbacks are a way to notify legacy blog systems that you&#8217;ve linked to them. If you link other HyScribe sites, they&#8217;ll be notified automatically using <a href=\"https://wordpress.org/documentation/article/introduction-to-blogging/#comments\">pingbacks</a>, no other action necessary.</p>\n\t{done}",
        esc_attr(
            &to_ping
                .iter()
                .map(|b| if *b == b'\n' { b' ' } else { *b })
                .collect::<Vec<u8>>()
        )
    )
}
