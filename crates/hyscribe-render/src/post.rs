// SPDX-License-Identifier: AGPL-3.0-or-later

//! Post template tags from `wp-includes/post-template.php`: the title, and
//! the classes of a post and of the page body.

use std::borrow::Cow;

use hyscribe_auth::postpass;
use hyscribe_kses::esc_attr;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters, apply_filters_among_untyped_with, apply_filters_among_with, checked,
};
use hyscribe_model::{Post, PostQuery};
use hyscribe_phpser::{Key, Value, decode, is_empty_string, php_trim};

use crate::formatting::{CORE_SHORTCODE_TAGS, capital_p_dangit_title, convert_chars, wptexturize};
use crate::site::{Archive, Request, Site, Taxonomy};
use crate::template::replace;

/// `get_the_guid()` before a feed escapes the URL or appends a comment anchor.
pub fn get_the_guid(post: &Post) -> Cow<'_, [u8]> {
    if hyscribe_model::hooks::has_filter("get_the_guid") {
        let guid = apply_filters("get_the_guid", post.guid.clone(), &[&post.id]);
        if guid.len() <= 8192 {
            return Cow::Owned(guid);
        }
    }
    Cow::Borrowed(&post.guid)
}

/// `get_post_format_strings()`: each format's slug, which
/// `_post_format_request()` prefixes, and its name.
pub const POST_FORMATS: [(&str, &str); 10] = [
    ("standard", "Standard"),
    ("aside", "Aside"),
    ("chat", "Chat"),
    ("gallery", "Gallery"),
    ("link", "Link"),
    ("image", "Image"),
    ("quote", "Quote"),
    ("status", "Status"),
    ("video", "Video"),
    ("audio", "Audio"),
];

/// A post as a hook is handed it: `WP_Post`'s public fields in their
/// order, but `to_ping`, `pinged` and `post_content_filtered`, not read.
pub fn wp_post_fields(post: &Post) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let fields = [
        ("ID", Value::Int(post.id.cast_signed())),
        ("post_author", text(post.author.to_string().as_bytes())),
        ("post_date", text(post.date.as_bytes())),
        ("post_date_gmt", text(post.date_gmt.as_bytes())),
        ("post_content", text(&post.content)),
        ("post_title", text(&post.title)),
        ("post_excerpt", text(&post.excerpt)),
        ("post_status", text(post.status.as_bytes())),
        ("comment_status", text(post.comment_status.as_bytes())),
        ("ping_status", text(post.ping_status.as_bytes())),
        ("post_password", text(&post.password)),
        ("post_name", text(&post.name)),
        ("post_modified", text(post.modified.as_bytes())),
        ("post_modified_gmt", text(post.modified_gmt.as_bytes())),
        ("post_parent", Value::Int(post.parent.cast_signed())),
        ("guid", text(&post.guid)),
        ("menu_order", Value::Int(post.menu_order)),
        ("post_type", text(post.post_type.as_bytes())),
        ("post_mime_type", text(post.mime_type.as_bytes())),
        (
            "comment_count",
            text(post.comment_count.to_string().as_bytes()),
        ),
        ("filter", text(b"raw")),
    ];
    let fields = fields.map(|(name, value)| (Key::String(name.into()), value));
    fields.into()
}

/// `get_post( $id )` as a hook is handed it, [`wp_post_fields`].
pub fn wp_post(post: &Post) -> Value {
    Value::Object {
        class: b"WP_Post".to_vec(),
        properties: wp_post_fields(post),
    }
}

/// `get_post_format_string()` of a format term's slug without
/// `post-format-`: the name `_post_format_get_term()` gives the term,
/// `Standard` for none, empty for an unknown one.
pub fn post_format_string(slug: &[u8]) -> &'static str {
    let format = crate::template::replace(slug, b"post-format-", b"");
    if format.is_empty() {
        return "Standard";
    }
    POST_FORMATS
        .iter()
        .find(|(slug, _)| slug.as_bytes() == format)
        .map_or("", |(_, name)| name)
}

/// `get_the_title( $post )` in the admin, which prefixes no state.
pub fn admin_title(post: &Post) -> Vec<u8> {
    title_filters(&post.title, post.id.cast_signed())
}

/// `get_the_title( $post )` with the `the_title` filters.
pub fn the_title(post: &Post) -> Vec<u8> {
    let title = if !post.password.is_empty() {
        [b"Protected: ", &post.title[..]].concat()
    } else if post.status == "private" {
        [b"Private: ", &post.title[..]].concat()
    } else {
        post.title.clone()
    };
    title_filters(&title, post.id.cast_signed())
}

/// [`the_title`], or `(no title)` for one that is `empty()`, as post
/// lists show it.
pub(crate) fn listed_title(post: &Post) -> Vec<u8> {
    let title = the_title(post);
    if is_empty_string(&title) {
        return b"(no title)".to_vec();
    }
    title
}

/// `apply_filters( 'the_title', $title, $id )`: core's `wptexturize`,
/// `convert_chars` and `trim` at 10 and `capital_P_dangit` at 11, with the
/// extensions' callbacks.
pub fn title_filters(title: &[u8], id: i64) -> Vec<u8> {
    let texturized = |title: Value| {
        let title = wptexturize(&title.to_php_string(), &CORE_SHORTCODE_TAGS);
        Value::String(php_trim(&convert_chars(&title)).to_vec())
    };
    let capital = |title: Value| Value::String(capital_p_dangit_title(&title.to_php_string()));
    let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(texturized)), (11, Box::new(capital))];
    let title = Value::String(title.to_vec());
    apply_filters_among_with("the_title", title, || vec![Value::Int(id)], core).to_php_string()
}

pub use hyscribe_kses::sanitize_html_class;

/// `get_post_format()` as a class: the format's slug, or `standard`.
fn post_format(site: &dyn Site, id: u64) -> Vec<u8> {
    site.post_terms(id, "post_format")
        .first()
        .map(|term| {
            sanitize_html_class(
                term.slug
                    .strip_prefix(b"post-format-")
                    .unwrap_or(&term.slug),
                b"",
            )
        })
        .filter(|format| !format.is_empty())
        .unwrap_or_else(|| b"standard".to_vec())
}

/// Core's taxonomies of a post type `get_post_class()` reads, public ones
/// only: those of posts, and those an extension's type names.
fn taxonomies<'a>(site: &'a dyn Site, post_type: &str) -> impl Iterator<Item = &'a str> + 'a {
    let own = site.post_types().iter().rfind(|own| own.name == post_type);
    let named = move |name: &str| {
        let own = own.map_or(&[][..], |own| &own.taxonomies);
        own.iter().any(|own| own == name.as_bytes())
    };
    let core = ["category", "post_tag", "post_format"].into_iter();
    let post = post_type == "post";
    core.filter(move |name| post || named(name))
}

/// `apply_filters( 'post_password_required', $required, $post )`, where the
/// REST API's callback, at 10 after the extensions', lets a post go without
/// if `lifts` says so. A filter that did not run to its end has it ask.
pub fn password_required(post: &Post, required: bool, lifts: Option<&dyn Fn() -> bool>) -> bool {
    let lift = |lifts: &'_ dyn Fn() -> bool, asked: Value| match !asked.is_empty() && lifts() {
        true => Value::Bool(false),
        false => asked,
    };
    let core =
        lifts.map(|lifts| -> CoreFilter<'_> { (11, Box::new(move |asked| lift(lifts, asked))) });
    let hook = "post_password_required";
    let (filtered, ran) = checked(hook, || {
        apply_filters_among_untyped_with(
            hook,
            Value::Bool(required),
            || vec![wp_post(post)],
            core.into_iter().collect(),
        )
    });
    ran.is_err() || !filtered.is_empty()
}

/// [`password_required`] in the admin, which reads no `wp-postpass_` cookie.
pub fn password_required_in_admin(post: &Post) -> bool {
    password_required(post, !is_empty_string(&post.password), None)
}

/// `get_post_class( $class, $post )`, joined by spaces, for `request` or
/// the admin (`None`), where every post asks for its password.
pub fn post_class(site: &dyn Site, request: Option<&Request>, class: &str, post: &Post) -> Vec<u8> {
    let cookie = request.and_then(|request| request.postpass.as_deref());
    let required = match request {
        Some(_) => {
            let required = postpass::post_password_required(&post.password, cookie);
            password_required(post, required, None)
        }
        None => password_required_in_admin(post),
    };
    post_class_asking(site, request, class, post, required)
}

/// [`post_class`] where the post asks for its password if
/// `password_required`; only `post` has post formats among core types, an
/// extension's where it supports them.
pub(crate) fn post_class_asking(
    site: &dyn Site,
    request: Option<&Request>,
    class: &str,
    post: &Post,
    password_required: bool,
) -> Vec<u8> {
    let id = post.id;
    let mut classes: Vec<Vec<u8>> = class
        .split_whitespace()
        .map(|c| c.as_bytes().to_vec())
        .collect();
    classes.push(format!("post-{id}").into_bytes());
    if request.is_some() {
        classes.push(post.post_type.clone().into_bytes());
    }
    classes.push(format!("type-{}", post.post_type).into_bytes());
    classes.push(format!("status-{}", post.status).into_bytes());
    let own = site.post_types().iter();
    let mut formats = own.filter(|own| own.name == post.post_type);
    if post.post_type == "post" || formats.next_back().is_some_and(|own| own.formats) {
        classes.push([b"format-", &post_format(site, id)[..]].concat());
    }
    if password_required {
        classes.push(b"post-password-required".to_vec());
    } else if !is_empty_string(&post.password) {
        classes.push(b"post-password-protected".to_vec());
    }
    let thumbnail = site
        .post_meta(id, "_thumbnail_id")
        .is_some_and(|meta| Value::String(meta).to_int() != 0);
    // is_attachment( $post ): the attachment page of this post.
    let its_page = request.is_some_and(|r| r.attachment && r.queried_object_id == id);
    if thumbnail && !its_page && !password_required {
        classes.push(b"has-post-thumbnail".to_vec());
    }
    let sticky = site
        .option("sticky_posts")
        .and_then(|stored| decode(&stored).ok());
    let is_sticky = sticky
        .as_ref()
        .and_then(Value::as_array)
        .is_some_and(|ids| ids.iter().any(|(_, v)| v.to_int() == id as i64));
    match request {
        Some(request) if is_sticky && request.home && !request.is_paged() => {
            classes.push(b"sticky".to_vec());
        }
        None if is_sticky => classes.push(b"status-sticky".to_vec()),
        _ => {}
    }
    classes.push(b"hentry".to_vec());
    // The public taxonomies: core's, then the extensions' in the order registered.
    let registered = site.taxonomies().iter();
    let registered = registered.filter(|t| t.public && t.object_types.contains(&post.post_type));
    let names = taxonomies(site, &post.post_type);
    for taxonomy in names.chain(registered.map(|t| t.name.as_str())) {
        for term in site.post_terms(id, taxonomy) {
            if term.slug.is_empty() {
                continue;
            }
            let term_class = term_class(&term.slug, term.id);
            classes.push(if taxonomy == "post_tag" {
                [b"tag-", &term_class[..]].concat()
            } else {
                let fallback = format!("{taxonomy}-{}", term.id);
                sanitize_html_class(
                    &[taxonomy.as_bytes(), b"-", &term_class].concat(),
                    fallback.as_bytes(),
                )
            });
        }
    }
    let escaped: Vec<Vec<u8>> = classes
        .iter()
        .map(|class| esc_attr(class).into_bytes())
        .collect();
    let given: Vec<Vec<u8>> = class
        .split_whitespace()
        .map(|c| c.as_bytes().to_vec())
        .collect();
    let filtered = apply_filters("post_class", escaped, &[&given, &id]);
    let mut unique: Vec<Vec<u8>> = Vec::with_capacity(filtered.len());
    for class in filtered {
        if !unique.contains(&class) {
            unique.push(class);
        }
    }
    unique.join(&b' ')
}

/// The class a term gives: its sanitized slug, or its id when that is
/// numeric or only dashes.
fn term_class(slug: &[u8], id: u64) -> Vec<u8> {
    let class = sanitize_html_class(slug, id.to_string().as_bytes());
    if Value::String(class.clone()).is_numeric() || class.iter().all(|&b| b == b'-') {
        id.to_string().into_bytes()
    } else {
        class
    }
}

/// The body classes' name for an archive of `taxonomy`.
fn archive_class(taxonomy: Taxonomy) -> &'static str {
    match taxonomy {
        Taxonomy::Category => "category",
        Taxonomy::Tag => "tag",
        Taxonomy::Format => "term",
    }
}

/// `is_privacy_policy()` of the page `post` shown on its own, `option`
/// the `wp_page_for_privacy_policy` option: it names the page by ID, title
/// or name. A path naming it is not told apart.
pub fn is_privacy_policy(option: &[u8], post: &Post) -> bool {
    !is_empty_string(option)
        && post.post_type == "page"
        && (option == post.id.to_string().as_bytes() || option == post.title || option == post.name)
}

/// `get_page_template_slug( $post )`: none for `default`.
pub(crate) fn page_template_slug(site: &dyn Site, post: u64) -> Option<Vec<u8>> {
    let slug = site.post_meta(post, "_wp_page_template")?;
    (!is_empty_string(&slug) && slug != b"default").then_some(slug)
}

/// `get_body_class()` for a block theme, without the toolbar, with `template` as
/// `get_template()` and `stylesheet` as `get_stylesheet()`, which differs
/// for a child theme.
pub fn body_class(site: &dyn Site, request: &Request, theme: (&str, &str)) -> Vec<u8> {
    body_classes(site, request, theme, (true, false), &[])
}

/// `body_class()`'s classes, escaped and joined; `responsive_embeds` is
/// whether the theme supports them, as block themes do, and
/// `custom_background` whether it supports a custom background that was
/// changed from its default. `given` are the classes the theme adds, its
/// `$css_class`.
pub fn body_classes(
    site: &dyn Site,
    request: &Request,
    (template, stylesheet): (&str, &str),
    (responsive_embeds, custom_background): (bool, bool),
    given: &[Vec<u8>],
) -> Vec<u8> {
    let mut classes: Vec<Vec<u8>> = Vec::new();
    let mut push = |class: &[u8]| classes.push(class.to_vec());
    let singular = request.posts.first().filter(|_| request.singular);
    for (on, class) in [
        (request.front_page, &b"home"[..]),
        (request.home, b"blog"),
        (
            singular.is_some_and(|post| {
                is_privacy_policy(
                    &site
                        .option("wp_page_for_privacy_policy")
                        .unwrap_or_default(),
                    post,
                )
            }),
            b"privacy-policy",
        ),
        (request.archive.is_some(), b"archive"),
        (request.date, b"date"),
    ] {
        if on {
            push(class);
        }
    }
    if request.search.is_some() {
        push(b"search");
        push(if request.posts.is_empty() {
            b"search-no-results"
        } else {
            b"search-results"
        });
    }
    if request.is_paged() {
        push(b"paged");
    }
    let attachment = singular.filter(|_| request.attachment);
    if attachment.is_some() {
        push(b"attachment");
    }
    if request.not_found {
        push(b"error404");
    }
    if let Some(post) = singular {
        let kind = &post.post_type;
        push(b"wp-singular");
        match page_template_slug(site, post.id) {
            Some(slug) => {
                let class = |name: &[u8]| {
                    let name = sanitize_html_class(&replace(name, b".", b"-"), b"");
                    [format!("{kind}-template-").as_bytes(), &name].concat()
                };
                push(format!("{kind}-template").as_bytes());
                for part in slug.split(|&b| b == b'/') {
                    // basename( $part, '.php' )
                    let base = part.strip_suffix(b".php").filter(|base| !base.is_empty());
                    push(&class(base.unwrap_or(part)));
                }
                push(&class(&slug));
            }
            None => push(format!("{kind}-template-default").as_bytes()),
        }
        if kind != "page" && !request.attachment_page {
            push(b"single");
            push(
                &[
                    b"single-",
                    &sanitize_html_class(kind.as_bytes(), post.id.to_string().as_bytes())[..],
                ]
                .concat(),
            );
            push(format!("postid-{}", post.id).as_bytes());
            if kind == "post" {
                push(&[b"single-format-", &post_format(site, post.id)[..]].concat());
            }
        }
        if attachment.is_some() {
            push(format!("attachmentid-{}", post.id).as_bytes());
            push(format!("attachment-{}", mime_class(&post.mime_type)).as_bytes());
        } else if kind == "page" || request.attachment_page {
            push(b"page");
            push(format!("page-id-{}", post.id).as_bytes());
            // get_pages( array( 'parent' => $page_id, 'number' => 1 ) )
            let children = site.query(&PostQuery {
                post_types: vec!["page".into()],
                parents: vec![post.id],
                limit: 1,
                ..PostQuery::default()
            });
            if !children.is_empty() {
                push(b"page-parent");
            }
            if post.parent != 0 {
                push(b"page-child");
                push(format!("parent-pageid-{}", post.parent).as_bytes());
            }
        }
    } else if let Some(Archive::Term(taxonomy, term)) = &request.archive {
        let prefix = archive_class(*taxonomy);
        if *taxonomy != Taxonomy::Format {
            push(prefix.as_bytes());
        }
        if let Some(term) = term {
            if *taxonomy == Taxonomy::Format {
                push(b"tax-post_format");
            }
            push(
                &[
                    prefix.as_bytes(),
                    b"-",
                    &term_class(&term.slug, term.id)[..],
                ]
                .concat(),
            );
            push(format!("{prefix}-{}", term.id).as_bytes());
        }
    } else if let Some(Archive::Author(_, user)) = &request.archive {
        push(b"author");
        if let Some(user) = user {
            let id = user.id.to_string();
            push(
                &[
                    b"author-",
                    &sanitize_html_class(&user.nicename, id.as_bytes())[..],
                ]
                .concat(),
            );
            push(format!("author-{id}").as_bytes());
        }
    } else if let Some(Archive::PostType(kind, _)) = &request.archive {
        push(b"post-type-archive");
        push(
            &[
                &b"post-type-archive-"[..],
                &sanitize_html_class(kind.as_bytes(), b""),
            ]
            .concat(),
        );
    } else if let Some(Archive::Custom(taxonomy, _, Some(term))) = &request.archive {
        push(&[&b"tax-"[..], &sanitize_html_class(taxonomy.as_bytes(), b"")].concat());
        push(&[&b"term-"[..], &term_class(&term.slug, term.id)].concat());
        push(format!("term-{}", term.id).as_bytes());
    }
    let viewer = site.viewer();
    if viewer.user != 0 {
        push(b"logged-in");
    }
    if viewer.toolbar {
        push(b"admin-bar");
        push(b"no-customize-support");
    }
    if custom_background {
        push(b"custom-background");
    }
    if crate::core_blocks::logo(site, stylesheet).is_some() {
        push(b"wp-custom-logo");
    }
    if responsive_embeds {
        push(b"wp-embed-responsive");
    }
    // `page`, or `paged` when `page` is not past the first page.
    let page = if request.page > 1 {
        request.page
    } else {
        request.paged
    };
    if page > 1 && !request.not_found {
        push(format!("paged-{page}").as_bytes());
        let kind = match (singular.map(|p| p.post_type.as_str()), &request.archive) {
            (Some("page"), _) => "page",
            (Some(_), _) => "single",
            (None, Some(Archive::Term(taxonomy, _))) if *taxonomy != Taxonomy::Format => {
                archive_class(*taxonomy)
            }
            _ if request.date => "date",
            (None, Some(Archive::PostType(..))) => "post-type",
            (None, Some(Archive::Author(..))) => "author",
            _ if request.search.is_some() => "search",
            _ => "",
        };
        if !kind.is_empty() {
            push(format!("{kind}-paged-{page}").as_bytes());
        }
    }
    push(
        &[
            b"wp-theme-",
            &sanitize_html_class(template.as_bytes(), b"")[..],
        ]
        .concat(),
    );
    if template != stylesheet {
        push(
            &[
                b"wp-child-theme-",
                &sanitize_html_class(stylesheet.as_bytes(), b"")[..],
            ]
            .concat(),
        );
    }
    let all = classes.iter().chain(given);
    let escaped: Vec<_> = all.map(|class| esc_attr(class).into_bytes()).collect();
    let filtered = apply_filters("body_class", escaped, &[&given.to_vec()]);
    let mut unique: Vec<Vec<u8>> = Vec::with_capacity(filtered.len());
    for class in filtered {
        if !unique.contains(&class) {
            unique.push(class);
        }
    }
    // `body_class()` escapes them again, joined.
    esc_attr(&unique.join(&b' ')).into_bytes()
}

/// The mime type without the `application/`, `image/`, `text/`, `audio/`,
/// `video/` or `music/` prefix that `get_body_class()` takes off it.
fn mime_class(mime: &str) -> String {
    let mut class = mime.to_string();
    for prefix in [
        "application/",
        "image/",
        "text/",
        "audio/",
        "video/",
        "music/",
    ] {
        class = class.replace(prefix, "");
    }
    class
}

#[cfg(test)]
mod tests;
