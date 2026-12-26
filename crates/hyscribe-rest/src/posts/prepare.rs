// SPDX-License-Identifier: AGPL-3.0-or-later

//! `prepare_item_for_response()`, `prepare_links()` and
//! `get_available_actions()` of the posts controller.

use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value, add_query_arg, hash_equals, php_trim};
use hyscribe_render::date::{format_unix, site_zone, stored_unix};
use hyscribe_render::link::{item_route, items_route};
use hyscribe_render::permalinks::permalink;
use hyscribe_render::post::{admin_title, post_class};
use hyscribe_render::rest::{Passwords, Rendering};
use hyscribe_render::site::Request;

use super::{Kind, is_sticky, meta, revisions};
use crate::Context;
use crate::fields::{
    Properties, fields_for_response, filter_by_context, is_field_included, links_wanted,
};
use crate::request::Params;
use crate::response::{Response, RestError, list, object, text};
use crate::taxonomies::field;

const POST: &Properties = &[
    ("date", &["view", "edit", "embed"]),
    ("date_gmt", &["view", "edit"]),
    ("guid", &["view", "edit"]),
    ("id", &["view", "edit", "embed"]),
    ("link", &["view", "edit", "embed"]),
    ("modified", &["view", "edit"]),
    ("modified_gmt", &["view", "edit"]),
    ("slug", &["view", "edit", "embed"]),
    ("status", &["view", "edit"]),
    ("type", &["view", "edit", "embed"]),
    ("password", &["edit"]),
    ("permalink_template", &["edit"]),
    ("generated_slug", &["edit"]),
    ("class_list", &["view", "edit"]),
    ("title", &["view", "edit", "embed"]),
    ("content", &["view", "edit"]),
    ("author", &["view", "edit", "embed"]),
    ("excerpt", &["view", "edit", "embed"]),
    ("featured_media", &["view", "edit", "embed"]),
    ("comment_status", &["view", "edit"]),
    ("ping_status", &["view", "edit"]),
    ("format", &["view", "edit"]),
    ("meta", &["view", "edit"]),
    ("sticky", &["view", "edit"]),
    ("template", &["view", "edit"]),
    ("categories", &["view", "edit"]),
    ("tags", &["view", "edit"]),
];

const PAGE: &Properties = &[
    ("date", &["view", "edit", "embed"]),
    ("date_gmt", &["view", "edit"]),
    ("guid", &["view", "edit"]),
    ("id", &["view", "edit", "embed"]),
    ("link", &["view", "edit", "embed"]),
    ("modified", &["view", "edit"]),
    ("modified_gmt", &["view", "edit"]),
    ("slug", &["view", "edit", "embed"]),
    ("status", &["view", "edit"]),
    ("type", &["view", "edit", "embed"]),
    ("password", &["edit"]),
    ("permalink_template", &["edit"]),
    ("generated_slug", &["edit"]),
    ("class_list", &["view", "edit"]),
    ("parent", &["view", "edit"]),
    ("title", &["view", "edit", "embed"]),
    ("content", &["view", "edit"]),
    ("author", &["view", "edit", "embed"]),
    ("excerpt", &["view", "edit", "embed"]),
    ("featured_media", &["view", "edit", "embed"]),
    ("comment_status", &["view", "edit"]),
    ("ping_status", &["view", "edit"]),
    ("menu_order", &["view", "edit"]),
    ("meta", &["view", "edit"]),
    ("template", &["view", "edit"]),
];

/// `WP_REST_Blocks_Controller`'s: a pattern has no rendered title or
/// content, and `wp_pattern_sync_status` is added after.
const BLOCK: &Properties = &[
    ("date", &["view", "edit", "embed"]),
    ("date_gmt", &["view", "edit"]),
    ("guid", &["view", "edit"]),
    ("id", &["view", "edit", "embed"]),
    ("link", &["view", "edit", "embed"]),
    ("modified", &["view", "edit"]),
    ("modified_gmt", &["view", "edit"]),
    ("slug", &["view", "edit", "embed"]),
    ("status", &["view", "edit"]),
    ("type", &["view", "edit", "embed"]),
    ("password", &["edit"]),
    ("title", &["view", "edit", "embed"]),
    ("content", &["view", "edit"]),
    ("excerpt", &["view", "edit", "embed"]),
    ("author", &["view", "edit", "embed"]),
    ("meta", &["view", "edit"]),
    ("template", &["view", "edit"]),
    ("wp_pattern_category", &["view", "edit"]),
];

/// With `WP_Navigation_Fallback::update_wp_navigation_post_schema()`:
/// the status and content embedded too.
const NAVIGATION: &Properties = &[
    ("date", &["view", "edit", "embed"]),
    ("date_gmt", &["view", "edit"]),
    ("guid", &["view", "edit"]),
    ("id", &["view", "edit", "embed"]),
    ("link", &["view", "edit", "embed"]),
    ("modified", &["view", "edit"]),
    ("modified_gmt", &["view", "edit"]),
    ("slug", &["view", "edit", "embed"]),
    ("status", &["view", "edit", "embed"]),
    ("type", &["view", "edit", "embed"]),
    ("password", &["edit"]),
    ("title", &["view", "edit", "embed"]),
    ("content", &["view", "edit", "embed"]),
    ("template", &["view", "edit"]),
];

const ATTACHMENT: &Properties = &[
    ("date", &["view", "edit", "embed"]),
    ("date_gmt", &["view", "edit"]),
    ("guid", &["view", "edit"]),
    ("id", &["view", "edit", "embed"]),
    ("link", &["view", "edit", "embed"]),
    ("modified", &["view", "edit"]),
    ("modified_gmt", &["view", "edit"]),
    ("slug", &["view", "edit", "embed"]),
    ("status", &["view", "edit"]),
    ("type", &["view", "edit", "embed"]),
    ("permalink_template", &["edit"]),
    ("generated_slug", &["edit"]),
    ("class_list", &["view", "edit"]),
    ("title", &["view", "edit", "embed"]),
    ("author", &["view", "edit", "embed"]),
    ("featured_media", &["view", "edit", "embed"]),
    ("comment_status", &["view", "edit"]),
    ("ping_status", &["view", "edit"]),
    ("meta", &["view", "edit"]),
    ("template", &["view", "edit"]),
    ("alt_text", &["view", "edit", "embed"]),
    ("caption", &["view", "edit", "embed"]),
    ("description", &["view", "edit"]),
    ("media_type", &["view", "edit", "embed"]),
    ("mime_type", &["view", "edit", "embed"]),
    ("media_details", &["view", "edit", "embed"]),
    ("post", &["view", "edit"]),
    ("edit_root", &["edit"]),
    ("source_url", &["view", "edit", "embed"]),
    ("missing_image_sizes", &["edit"]),
    ("filename", &["view", "edit"]),
    ("filesize", &["view", "edit"]),
    ("exif_orientation", &["edit"]),
    ("image_quality", &["edit"]),
    ("image_output_format", &["edit"]),
    ("image_save_progressive", &["edit"]),
];

/// The contexts of the parts of `title`, `content`, `excerpt` and `guid`.
pub(crate) const PARTS: &Properties = &[
    ("raw", &["edit"]),
    ("rendered", &["view", "edit", "embed"]),
    ("protected", &["view", "edit", "embed"]),
    ("block_version", &["edit"]),
];

/// A pattern's title and content: raw in view too, never rendered.
const BLOCK_PARTS: &Properties = &[
    ("raw", &["view", "edit"]),
    ("rendered", &[]),
    ("protected", &["view", "edit", "embed"]),
    ("block_version", &["edit"]),
];

/// A navigation menu's title and content, embedded whole.
const NAVIGATION_PARTS: &Properties = &[
    ("raw", &["edit", "embed"]),
    ("rendered", &["view", "edit", "embed"]),
    ("protected", &["view", "edit", "embed"]),
    ("block_version", &["edit", "embed"]),
];

/// The properties of the type's schema.
pub(crate) fn properties(kind: Kind) -> &'static Properties {
    match kind {
        Kind::Post => POST,
        Kind::Page => PAGE,
        Kind::Block => BLOCK,
        Kind::Navigation => NAVIGATION,
        Kind::MenuItem => super::menu_items::PROPERTIES,
        Kind::Attachment => ATTACHMENT,
        Kind::Own(own) => own.properties,
    }
}

/// The contexts of the parts of the property `name`.
pub(crate) fn parts(kind: Kind, name: &[u8]) -> &'static Properties {
    match (kind, name) {
        (Kind::Block, b"title" | b"content") => BLOCK_PARTS,
        (Kind::Navigation, b"title" | b"content") => NAVIGATION_PARTS,
        _ => PARTS,
    }
}

/// `mysql_to_rfc3339()` of a stored date, as PHP's date handling
/// normalizes it: the zero date reads `-0001-11-30T00:00:00`.
pub(crate) fn rfc3339(date: &str) -> Value {
    text(crate::users::rfc3339(date))
}

pub(crate) const UNSET: &str = "0000-00-00 00:00:00";

/// A draft's unset GMT date: `get_gmt_from_date( $post_date )` for the
/// date, `$post_modified` less `gmt_offset` for the modified date.
fn gmt_of(context: &Context, local: &str, modified: bool) -> Value {
    let utc = site_zone(b"", b"0");
    let unix = if modified {
        let offset = context.gmt_offset().to_float();
        stored_unix(local, utc) - (offset * 3600.0) as i64
    } else {
        stored_unix(local, context.zone())
    };
    text(format_unix("Y-m-d\\TH:i:s", unix, utc))
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn int(n: u64) -> Value {
    Value::Int(n.cast_signed())
}

/// `get_sample_permalink( $post->ID, $post->post_title, '' )`: the link
/// with the slug left as a token, and the slug made from the title.
pub(crate) fn sample_permalink(context: &Context, post: &Post) -> (Vec<u8>, Vec<u8>) {
    let kind = Kind::of_name(context, &post.post_type);
    let own = matches!(kind, Some(Kind::Own(_)));
    // The structure of an extension's type ends in `%pagename%` there.
    let token: &[u8] = if post.post_type == "page" || own {
        b"%pagename%"
    } else {
        b"%postname%"
    };
    // Drafts are faked as published and private posts are read in the edit
    // context; a trashed post's link stays plain.
    let status = match post.status.as_str() {
        "trash" => "trash",
        _ => "publish",
    };
    let sample = Post {
        status: status.into(),
        name: token.to_vec(),
        ..post.clone()
    };
    let plain = context
        .site
        .option("permalink_structure")
        .is_none_or(|structure| structure.is_empty());
    let link = match post.post_type.as_str() {
        "attachment" => crate::media::attachment_link(context, post, true),
        // An extension's type on plain permalinks links as it is: its query
        // var with the slug once published, else its ID.
        _ if plain && own => {
            let readable = post.status == "private";
            let shown = Post {
                status: if readable {
                    "publish".into()
                } else {
                    post.status.clone()
                },
                ..post.clone()
            };
            permalink(context.site.reads(), &shown)
        }
        // Only a hierarchical type has ancestors in its path; for the rest
        // the link holds no such path and stays as it is.
        _ => hyscribe_render::permalinks::sample_page_link(
            context.site.reads(),
            &sample,
            permalink(context.site.reads(), &sample),
        ),
    };
    let slug = hyscribe_render::formatting::sanitize_title(&post.title);
    let mut slug = if slug.is_empty() {
        post.id.to_string().into_bytes()
    } else {
        slug
    };
    // `wp_unique_post_slug()` gives up a number that the structure would
    // read as a year, month or day, unless the post already answers to it.
    if post.post_type == "post"
        && hyscribe_render::permalinks::conflicts_with_date_archive(
            &slug,
            &post.name,
            &context
                .site
                .option("permalink_structure")
                .unwrap_or_default(),
        )
    {
        slug.extend_from_slice(b"-2");
    }
    // A number is a page of the parent in a hierarchy, with or without the
    // pagination base.
    let number = slug.strip_prefix(b"page").unwrap_or(&slug);
    let number = !number.is_empty() && number.iter().all(u8::is_ascii_digit);
    if number && (post.post_type == "page" || kind.is_some_and(Kind::hierarchical)) {
        slug.extend_from_slice(b"-2");
    }
    // The `editable_slug` filter's `urldecode()`.
    (link, hyscribe_phpser::urldecode(&slug))
}

/// `prepare_item_for_response()`, through `rest_prepare_{$post_type}`.
pub(super) fn post(
    context: &Context,
    params: &Params,
    kind: Kind,
    post: &Post,
    rendering: &mut Rendering,
) -> Result<Response, RestError> {
    let response = prepared(context, params, kind, post, rendering)?;
    let hook = format!("rest_prepare_{}", kind.name());
    Ok(crate::hooks::apply_filters(
        &hook,
        response,
        &[post, params],
    ))
}

/// [`post`] before its filter.
fn prepared(
    context: &Context,
    params: &Params,
    kind: Kind,
    post: &Post,
    rendering: &mut Rendering,
) -> Result<Response, RestError> {
    if context.head {
        return Ok(Response::new(Value::Array(Vec::new()), 200));
    }
    if kind == Kind::MenuItem {
        return super::menu_items::prepare(context, params, post);
    }
    let properties = properties(kind);
    let fields = fields_for_response(params, properties);
    let has = |field: &str| is_field_included(field, &fields);
    let reads = context.site.reads();
    let edit = params.context() == b"edit";
    let mut data: Vec<(Key, Value)> = Vec::new();
    let mut put = |name: &str, value: Value| data.push((key(name), value));
    let part = |parts: Vec<(&str, Value)>, prefix: &str| {
        let kept = parts
            .into_iter()
            .filter(|(name, _)| has(&format!("{prefix}.{name}")))
            .map(|(name, value)| (key(name), value))
            .collect();
        Value::Array(kept)
    };
    // `id` is in every context and kept with any `_fields`.
    put("id", int(post.id));
    if has("date") {
        put("date", rfc3339(&post.date));
    }
    if has("date_gmt") {
        let date = if post.date_gmt == UNSET {
            gmt_of(context, &post.date, false)
        } else {
            rfc3339(&post.date_gmt)
        };
        put("date_gmt", date);
    }
    if has("guid") {
        let guid = vec![
            ("rendered", text(post.guid.clone())),
            ("raw", text(post.guid.clone())),
        ];
        put(
            "guid",
            Value::Array(guid.into_iter().map(|(n, v)| (key(n), v)).collect()),
        );
    }
    if has("modified") {
        put("modified", rfc3339(&post.modified));
    }
    if has("modified_gmt") {
        let date = if post.modified_gmt == UNSET {
            gmt_of(context, &post.modified, true)
        } else {
            rfc3339(&post.modified_gmt)
        };
        put("modified_gmt", date);
    }
    if has("password") {
        put("password", text(post.password.clone()));
    }
    if has("slug") {
        put("slug", text(post.name.clone()));
    }
    if has("status") {
        put("status", text(post.status.clone()));
    }
    if has("type") {
        put("type", text(post.post_type.clone()));
    }
    if has("link") {
        put("link", text(super::link(context, post)));
    }
    if has("title") {
        put(
            "title",
            part(
                vec![
                    ("raw", text(post.title.clone())),
                    ("rendered", text(admin_title(post))),
                ],
                "title",
            ),
        );
    }
    // `post_password_required()`: with the `edit` context's filter, or the
    // password given, the content shows.
    let given = params.get("password").map(Value::to_php_string);
    let checked = given.is_some_and(|given| hash_equals(&post.password, &given));
    let lifted = !post.password.is_empty() && (edit || checked);
    if lifted {
        rendering.ask(Passwords::Given(post.id));
    }
    let by_cookie = !context.post_password_required(&post.password);
    let unlocked = by_cookie || lifted;
    let open = Post {
        password: Vec::new(),
        ..post.clone()
    };
    let protected = Value::Bool(!post.password.is_empty());
    let from_content = php_trim(&post.excerpt).is_empty();
    let renders = has("content.rendered") || has("excerpt") && from_content;
    if unlocked && renders && embeds_own(context, post.id, &post.content) {
        return Err(RestError::not_ported());
    }
    // `the_content` renders the content, then the excerpt's filters; in
    // the edit context `insert_hooked_blocks_into_rest_response()`
    // renders the content again.
    let rendered = (unlocked && has("content.rendered")).then(|| rendering.the_content(&open));
    let length = params.get("excerpt_length").map(Value::to_int);
    let excerpt = (unlocked && has("excerpt")).then(|| rendering.the_excerpt(&open, length));
    if lifted {
        // The filter is taken off, also where the `edit` context had added it
        // for every post.
        rendering.ask(Passwords::Asked);
    }
    let hooked = edit && has("content.raw") && !text(post.content.clone()).is_empty();
    let blocks = post.content.windows(8).any(|w| w == b"<!-- wp:");
    let theme = context.site.theme().slug().as_bytes();
    // `insert_hooked_blocks_into_rest_response()`: the raw content goes
    // through the block hooks algorithm, which serializes its blocks again
    // (each template part named after the theme) whether a block is hooked
    // or not, and the wrapper's `ignoredHookedBlocks` go in the response's
    // meta, as JSON.
    let mut root_ignored: Option<Vec<u8>> = None;
    let raw = if hooked {
        let kept = context.site.post_meta(post.id, "_wp_ignored_hooked_blocks");
        let from = hyscribe_render::block_hooks::from_post_object_always(
            &post.content,
            (post.post_type.as_str(), kept.as_deref()),
            &hyscribe_render::post::wp_post(post),
            hyscribe_render::block_hooks::Callback::InsertAndSet,
            theme,
        );
        root_ignored = from
            .root_ignored
            .as_ref()
            .map(hyscribe_render::block_hooks::encode_ignored);
        from.content
    } else {
        post.content.clone()
    };
    let rendered = match rendered {
        // The hooks' raw content renders as the content it was serialized from.
        Some(first) if hooked && !text(first.clone()).is_empty() => {
            Some(rendering.the_content(&open))
        }
        rendered => rendered,
    };
    if has("content") {
        let version = i64::from(blocks);
        put(
            "content",
            part(
                vec![
                    ("raw", text(raw)),
                    ("rendered", text(rendered.unwrap_or_default())),
                    ("protected", protected.clone()),
                    ("block_version", Value::Int(version)),
                ],
                "content",
            ),
        );
    }
    if has("excerpt") {
        let excerpt = vec![
            ("raw", text(post.excerpt.clone())),
            ("rendered", text(excerpt.unwrap_or_default())),
            ("protected", protected),
        ];
        put(
            "excerpt",
            Value::Array(excerpt.into_iter().map(|(n, v)| (key(n), v)).collect()),
        );
    }
    let thumbnail = meta(context, post.id, "_thumbnail_id").map_or(0, |id| id.to_int().max(0));
    if has("author") {
        put("author", int(post.author));
    }
    if has("featured_media") {
        put("featured_media", Value::Int(thumbnail));
    }
    if has("parent") {
        put("parent", int(post.parent));
    }
    if has("menu_order") {
        put("menu_order", Value::Int(post.menu_order));
    }
    if has("comment_status") {
        put("comment_status", text(post.comment_status.clone()));
    }
    if has("ping_status") {
        put("ping_status", text(post.ping_status.clone()));
    }
    if has("sticky") {
        put("sticky", Value::Bool(is_sticky(context, post.id)));
    }
    if has("template") {
        let template = meta(context, post.id, "_wp_page_template")
            .map(|template| template.to_php_string())
            .filter(|template| template != b"default");
        put("template", text(template.unwrap_or_default()));
    }
    if has("format") {
        let format = context
            .site
            .post_terms(post.id, "post_format")
            .first()
            .map(|term| {
                let slug = term
                    .slug
                    .strip_prefix(b"post-format-")
                    .unwrap_or(&term.slug);
                slug.to_vec()
            })
            .filter(|format| !format.is_empty());
        put(
            "format",
            text(format.unwrap_or_else(|| b"standard".to_vec())),
        );
    }
    let registered = registered_meta(context, kind.name(), post.id);
    let bare = registered.is_empty()
        && (kind == Kind::Attachment || matches!(kind, Kind::Own(_)) && !footnotes(kind));
    if has("meta") && bare {
        put("meta", Value::Array(Vec::new()));
    } else if has("meta") {
        // The `footnotes` meta is a string, as registered.
        let footnote = text(
            context
                .site
                .post_meta(post.id, "footnotes")
                .unwrap_or_default(),
        );
        let mut meta = registered;
        if kind != Kind::Attachment && (!matches!(kind, Kind::Own(_)) || footnotes(kind)) {
            meta.push(("footnotes".into(), footnote));
        }
        if let Some(ignored) = root_ignored {
            meta.push(("_wp_ignored_hooked_blocks".into(), text(ignored)));
        }
        put(
            "meta",
            Value::Array(
                meta.into_iter()
                    .map(|(key, value)| (Key::String(key.into_bytes()), value))
                    .collect(),
            ),
        );
    }
    for (taxonomy, base) in kind.taxonomies() {
        if has(base) {
            let terms = context.site.post_terms(post.id, taxonomy);
            put(base, list(terms.iter().map(|term| int(term.id)).collect()));
        }
    }
    if has("permalink_template") || has("generated_slug") {
        let (link, slug) = sample_permalink(context, post);
        for (name, value) in [("permalink_template", link), ("generated_slug", slug)] {
            if has(name) {
                put(name, text(value));
            }
        }
    }
    if has("class_list") {
        // The password filter is off again by now, so the class follows the
        // cookie alone, even in the edit context.
        let request = Request {
            postpass: context.postpass.map(<[u8]>::to_vec),
            ..Request::default()
        };
        let classes = post_class(reads, Some(&request), "", post);
        let classes = classes
            .split(|&b| b == b' ')
            .map(|class| text(class.to_vec()));
        put("class_list", list(classes.collect()));
    }
    if kind == Kind::Attachment {
        data.extend(crate::media::fields(context, &fields, post, rendering)?);
    }
    let shown = params.context();
    let mut data: Vec<(Key, Value)> = filter_by_context(data, properties, &shown)
        .into_iter()
        .map(|(name, value)| {
            let property = name.to_php_string();
            match (property.as_slice(), value) {
                (
                    b"title" | b"content" | b"excerpt" | b"guid" | b"caption" | b"description",
                    Value::Array(found),
                ) => {
                    let kept = filter_by_context(found, parts(kind, &property), &shown);
                    (name, Value::Array(kept))
                }
                (_, value) => (name, value),
            }
        })
        .collect();
    if kind == Kind::Block {
        // The meta's `wp_pattern_sync_status`, moved up: a value its enum
        // does not take is null.
        let status = data
            .iter()
            .any(|(name, _)| name.to_php_string() == b"meta")
            .then(|| sync_status(context, post.id))
            .flatten();
        data.push((
            key("wp_pattern_sync_status"),
            text(status.unwrap_or_default()),
        ));
    }
    let mut response = Response::new(Value::Array(data), 200);
    if links_wanted(&fields) {
        links(context, kind, post, &mut response);
        actions(context, params, kind, post, &mut response);
        if kind == Kind::Attachment && params.context() == b"edit" {
            crate::media::edit_root_link(context, post, &mut response);
        }
    }
    Ok(response)
}

/// Whether `footnotes` is registered as meta of the type: it supports the
/// editor, custom fields and revisions.
pub(crate) fn footnotes(kind: Kind) -> bool {
    ["editor", "custom-fields", "revisions"]
        .iter()
        .all(|feature| kind.supports(feature))
}

/// The meta extensions registered for `post_type` with `show_in_rest`, as
/// `get_registered_fields()` gives them: those of every type, then the type's
/// own, a key registered again in its first place. Those of another type than
/// string, integer and boolean are left out.
pub(super) fn shown_meta<'a>(
    context: &'a Context,
    post_type: &str,
) -> Vec<(&'a crate::RegisteredMeta, MetaType)> {
    let mut registered: Vec<&crate::RegisteredMeta> = Vec::new();
    for subtype in ["", post_type] {
        for meta in &context.catalog().metas {
            if meta.subtype != subtype {
                continue;
            }
            match registered.iter_mut().find(|known| known.key == meta.key) {
                Some(known) => *known = meta,
                None => registered.push(meta),
            }
        }
    }
    let shown = registered.into_iter().filter_map(|meta| {
        match meta.args.get_str("show_in_rest")? {
            Value::Bool(true) | Value::Array(_) => {}
            _ => return None,
        }
        let kind = match meta.args.get_str("type")?.as_bytes()? {
            b"integer" => MetaType::Integer,
            b"boolean" => MetaType::Boolean,
            b"string" => MetaType::String,
            _ => return None,
        };
        Some((meta, kind))
    });
    shown.collect()
}

/// The type of a registered meta's value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MetaType {
    Integer,
    Boolean,
    String,
}

impl MetaType {
    fn name(self) -> &'static str {
        match self {
            MetaType::Integer => "integer",
            MetaType::Boolean => "boolean",
            MetaType::String => "string",
        }
    }

    /// `get_empty_value_for_type()`.
    fn empty(self) -> Value {
        match self {
            MetaType::Integer => Value::Int(0),
            MetaType::Boolean => Value::Bool(false),
            MetaType::String => text(""),
        }
    }

    /// `prepare_value()` of a stored value or a default, by the `schema` of
    /// one value: null where it is not of the type.
    fn shown(self, value: &Value, schema: &Value) -> Value {
        if *value == text("") {
            return self.empty();
        }
        crate::schema::prepare_value(value, schema, "")
    }
}

/// Whether the meta is one value, not a list.
pub(super) fn single(meta: &crate::RegisteredMeta) -> bool {
    meta.args.get_str("single") == Some(&Value::Bool(true))
}

/// The registered meta of the post `id` as `WP_REST_Post_Meta_Fields` shows
/// it: a single value cast to its type (the `default` where the key is not
/// set, else the type's empty value) or a list of them.
fn registered_meta(context: &Context, post_type: &str, id: u64) -> Vec<(String, Value)> {
    let shown = shown_meta(context, post_type).into_iter();
    shown
        .map(|(meta, kind)| {
            let schema = meta_schema(meta, kind);
            let rows = context.site.post_meta_all(id, &meta.key);
            let rows = rows.into_iter().map(text);
            // `get_metadata()` gives a key with no row its default.
            let mut values: Vec<Value> = rows.collect();
            if values.is_empty() {
                values.extend(meta.args.get_str("default").cloned());
            }
            let shown = |value: &Value| kind.shown(value, &schema);
            let value = match single(meta) {
                true => values.first().map_or_else(|| kind.empty(), shown),
                false => list(values.iter().map(shown).collect()),
            };
            (meta.key.clone(), value)
        })
        .collect()
}

/// The schema of one value of the meta, with what `show_in_rest` adds.
pub(super) fn meta_schema(meta: &crate::RegisteredMeta, kind: MetaType) -> Value {
    let said = |name| meta.args.get_str(name).filter(|value| !value.is_empty());
    let label = |name| said(name).cloned().unwrap_or_else(|| text(""));
    let mut schema = vec![
        (key("type"), text(kind.name())),
        (key("title"), label("label")),
        (key("description"), label("description")),
    ];
    let default = said("default").cloned().unwrap_or_else(|| kind.empty());
    schema.push((key("default"), default));
    let given = meta.args.get_path(&["show_in_rest", "schema"]);
    let given = given.and_then(Value::as_array).unwrap_or_default();
    Value::Array(hyscribe_phpser::array_merge(schema, given.to_vec()))
}

/// The `properties` of `kind`'s `meta` in its schema.
pub(crate) fn meta_schemas(context: &Context, kind: Kind) -> Value {
    let shown = shown_meta(context, kind.name()).into_iter();
    let mut schemas: Vec<(Key, Value)> = shown
        .map(|(meta, of)| {
            let mut schema = meta_schema(meta, of);
            if !single(meta) {
                schema = object([("type", text("array")), ("items", schema)]);
            }
            (key(&meta.key), schema)
        })
        .collect();
    if footnotes(kind) {
        let schema = ["type", "title", "description", "default"];
        let schema = schema.map(|name| (name, text(if name == "type" { "string" } else { "" })));
        schemas.push((key("footnotes"), object(schema)));
    }
    Value::Array(schemas)
}

/// A pattern's `wp_pattern_sync_status`, if its enum takes it.
pub(crate) fn sync_status(context: &Context, id: u64) -> Option<Vec<u8>> {
    let status = context.site.post_meta(id, "wp_pattern_sync_status");
    status.filter(|status| matches!(status.as_slice(), b"partial" | b"unsynced"))
}

/// Whether the rendered `content` of the post `id` would show a page of
/// this site embedded, which is not ported.
pub(crate) fn embeds_own(context: &Context, id: u64, content: &[u8]) -> bool {
    hyscribe_render::embeds_own_site(context.site.reads(), id, content)
}

/// `prepare_links()`.
pub(super) fn links(context: &Context, kind: Kind, post: &Post, response: &mut Response) {
    let rest = |path: &str| context.rest_url(path);
    let with_arg = |path: &str, name: &[u8], id: u64| {
        let id = id.to_string();
        let link = add_query_arg(&[(name, Some(id.as_bytes()))], rest(path).as_bytes());
        String::from_utf8_lossy(&link).into_owned()
    };
    let embeddable = || vec![("embeddable", Value::Bool(true))];
    let base = format!("/wp/v2/{}", kind.base());
    let own = format!("{base}/{}", post.id);
    let items = kind.items_route();
    crate::self_link(context, response, &item_route(&items, post.id));
    response.add_link("collection", rest(&items));
    response.add_link("about", rest(&format!("/wp/v2/types/{}", kind.name())));
    if kind.supports("author") && post.author != 0 {
        let author = rest(&format!("/wp/v2/users/{}", post.author));
        response.add_link_with("author", author, embeddable());
    }
    if kind.supports("comments") {
        response.add_link_with(
            "replies",
            with_arg("/wp/v2/comments", b"post", post.id),
            embeddable(),
        );
    }
    if kind.supports("revisions") {
        let (count, latest) = revisions(context, post);
        let history = vec![("count", int(count))];
        response.add_link_with(
            "version-history",
            rest(&format!("{own}/revisions")),
            history,
        );
        if let Some(latest) = latest {
            let id = vec![("id", int(latest))];
            response.add_link_with(
                "predecessor-version",
                rest(&format!("{own}/revisions/{latest}")),
                id,
            );
        }
    }
    if kind.hierarchical() && post.parent != 0 {
        response.add_link_with("up", rest(&item_route(&items, post.parent)), embeddable());
    }
    let featured =
        meta(context, post.id, "_thumbnail_id").map_or(0, |id| id.to_int().max(0).unsigned_abs());
    let media = (featured != 0)
        .then(|| context.site.post(featured))
        .flatten();
    let shown = |media: &Post| {
        crate::media::post_status(context, media) == "publish"
            || context.can_for("read_post", media.id)
    };
    if let Some(media) = media.filter(shown) {
        let link = rest(&item_route(&Kind::Attachment.items_route(), media.id));
        response.add_link_with("https://api.w.org/featuredmedia", link, embeddable());
    }
    match kind {
        Kind::MenuItem => {}
        Kind::Attachment => crate::media::attached_to(context, post, response),
        _ => response.add_link(
            "https://api.w.org/attachment",
            with_arg(&Kind::Attachment.items_route(), b"parent", post.id),
        ),
    }
    for (taxonomy, base) in kind.taxonomies() {
        let route = items_route(true, taxonomy, format!("/wp/v2/{base}"));
        if route.is_empty() {
            continue;
        }
        let mut attributes = vec![("taxonomy", text(*taxonomy))];
        attributes.extend(embeddable());
        let link = with_arg(&route, b"post", post.id);
        response.add_link_with("https://api.w.org/term", link, attributes);
    }
}

/// The actions `get_available_actions()` allows, linked to the post.
pub(super) fn actions(
    context: &Context,
    params: &Params,
    kind: Kind,
    post: &Post,
    response: &mut Response,
) {
    if params.context() != b"edit" {
        return;
    }
    let self_link = context.rest_url(&item_route(&kind.items_route(), post.id));
    let mut action = |rel: &str| {
        response.add_link(
            &format!("https://api.w.org/action-{rel}"),
            self_link.clone(),
        )
    };
    if kind != Kind::Attachment && context.can(&kind.cap("publish_posts")) {
        action("publish");
    }
    if context.can("unfiltered_html") {
        action("unfiltered-html");
    }
    let others = context.can(&kind.cap("edit_others_posts"));
    if kind == Kind::Post && others && context.can(&kind.cap("publish_posts")) {
        action("sticky");
    }
    if kind.supports("author") && others {
        action("assign-author");
    }
    // WordPress 7.2: the trash and the front page actions.
    if kind != Kind::MenuItem && post.status != "trash" && context.can_for("delete_post", post.id) {
        let trashes = if kind == Kind::Attachment {
            context.site.uses_media_trash()
        } else {
            context.site.uses_trash()
        };
        if trashes {
            action("trash");
        }
    }
    if kind == Kind::Page && post.status == "publish" && context.can("manage_options") {
        let is_set = |option: &str| {
            context.site.option(option).is_some_and(|stored| {
                i64::try_from(post.id) == Ok(crate::unserialized(&stored).to_int())
            })
        };
        if !is_set("page_on_front") && !is_set("page_for_posts") {
            action("set-homepage");
            action("set-posts-page");
        }
    }
    for (taxonomy, base) in kind.taxonomies() {
        let catalog = context.catalog();
        let own = catalog
            .taxonomies
            .iter()
            .find(|(key, _)| key.to_php_string() == taxonomy.as_bytes());
        let fields = crate::taxonomies::shown(taxonomy)
            .or(own.map(|(_, fields)| fields))
            .unwrap_or(&Value::Null);
        let hierarchical = fields.get_str("hierarchical") == Some(&Value::Bool(true));
        let create = if hierarchical {
            "edit_terms"
        } else {
            "assign_terms"
        };
        if context.can(&field(fields, &["capabilities", create])) {
            action(&format!("create-{base}"));
        }
        if context.can(&field(fields, &["capabilities", "assign_terms"])) {
            action(&format!("assign-{base}"));
        }
    }
}
