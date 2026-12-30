// SPDX-License-Identifier: AGPL-3.0-or-later

//! `core/content-query`, `WP_Abilities_Content::execute_content_query()`:
//! the readable posts of a post type exposed to abilities, as one page of
//! `format_post()`'s fields.

use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter, User, UserQuery};
use hyscribe_phpser::{Key, Value, is_empty_string};
use hyscribe_render::date::{Zone, format_unix, site_zone, stored_unix};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::post::admin_title;
use hyscribe_render::rest::{Passwords, Rendering};

use super::core::{entries, included, invalid_filter_of, key, member, strings};
use crate::Context;
use crate::posts::prepare::embeds_own;
use crate::posts::{link, render_request};
use crate::response::{RestError, int, list, object, text};

const MAX_PER_PAGE: i64 = 100;
const DEFAULT_PER_PAGE: i64 = 10;

const DEFAULT_FIELDS: [&str; 6] = ["id", "type", "status", "date", "slug", "title.rendered"];

/// `get_post_stati( array( 'internal' => false ) )`.
const STATUSES: [&str; 5] = ["publish", "future", "draft", "pending", "private"];

const UNSET: &str = "0000-00-00 00:00:00";

fn invalid(param: &str, message: &str) -> RestError {
    invalid_filter_of("content_invalid_filter", param, message)
}

/// `post_type_supports()` of a post type shown in REST.
fn supports(post_type: &str, feature: &str) -> bool {
    matches!(
        crate::types::supports(post_type, feature),
        Some(value) if *value != Value::Bool(false)
    )
}

/// The `capabilities` entry of a post type.
fn capability(post_type: &str, name: &str) -> String {
    crate::types::post_type(post_type)
        .and_then(|fields| fields.get_path(&["capabilities", name]))
        .and_then(Value::as_bytes)
        .map(|cap| String::from_utf8_lossy(cap).into_owned())
        .unwrap_or_default()
}

/// `can_query_status()`: a status anyone may ask for, or any with edit
/// access.
fn can_query_status(context: &Context, status: &str, post_type: &str) -> bool {
    matches!(status, "publish" | "private") || context.can(&capability(post_type, "edit_posts"))
}

/// `get_visible_author()`: the user, for themselves, one who lists or
/// edits users, or when the user has a post anyone may read.
fn visible_author(context: &Context, id: u64) -> Option<User> {
    let user = context.site.user(id)?;
    if context.user == id || context.can("list_users") || context.can_for("edit_user", id) {
        return Some(user);
    }
    // `count_user_posts()` of the types exposed to abilities and viewable.
    let statuses = ["post", "page"]
        .iter()
        .flat_map(|post_type| {
            let private = context.can(&capability(post_type, "read_private_posts"));
            let shown = ["publish"].into_iter().chain(private.then_some("private"));
            shown.map(|status| StatusFilter {
                status: status.into(),
                author: None,
                post_type: Some((*post_type).into()),
            })
        })
        .collect();
    let counted = PostQuery {
        post_types: vec!["post".into(), "page".into()],
        statuses,
        authors: vec![id],
        ..PostQuery::default()
    };
    let count = context.site.reads().count_posts(&counted);
    let (filtered, ran) =
        hyscribe_model::hooks::filter_user_num_posts(count, id, &counted.post_types, false);
    (ran.is_ok() && filtered.to_int() > 0).then_some(user)
}

/// `format_date()` of the date of `field`: its stored local and GMT times.
fn format_date(context: &Context, (local, gmt): (&str, &str), want_gmt: bool) -> Value {
    let utc = site_zone(b"", b"0");
    let from_gmt = want_gmt && !gmt.is_empty() && gmt != UNSET;
    if !from_gmt && (local.is_empty() || local == UNSET) {
        return Value::Null;
    }
    let (unix, zone) = if from_gmt {
        (stored_unix(gmt, utc), Zone::Utc)
    } else {
        let unix = stored_unix(local, context.zone());
        (unix, if want_gmt { Zone::Utc } else { context.zone() })
    };
    text(format_unix("c", unix, zone))
}

/// `execute_content_query()`.
pub(super) fn query(context: &Context, input: &Value) -> Result<Value, RestError> {
    let mut fields = strings(member(input, "fields"));
    if fields.is_empty() {
        fields = DEFAULT_FIELDS
            .iter()
            .map(|name| name.as_bytes().to_vec())
            .collect();
    }
    let empty = Value::Array(Vec::new());
    let where_ = member(input, "where").unwrap_or(&empty);
    let pagination = member(input, "pagination").unwrap_or(&empty);
    let page = member(pagination, "page")
        .map(Value::to_int)
        .filter(|page| *page >= 1)
        .unwrap_or(1);
    let post_type = String::from_utf8_lossy(
        &member(where_, "type").map_or_else(Vec::new, Value::to_php_string),
    )
    .into_owned();
    let hierarchical = crate::types::post_type(&post_type)
        .and_then(|fields| fields.get_str("hierarchical"))
        == Some(&Value::Bool(true));
    let mut query = PostQuery {
        post_types: vec![post_type.clone()],
        order: vec![(OrderBy::Date, false)],
        ..PostQuery::default()
    };
    if let Some(parent) = member(where_, "parent") {
        if !hierarchical {
            return Err(invalid(
                "where[parent]",
                "The parent filter is only supported for hierarchical post types.",
            ));
        }
        query.parents = vec![u64::try_from(parent.to_int()).unwrap_or(0)];
    }
    if let Some(author) = member(where_, "author") {
        let mut wanted = member(author, "id").map(|id| id.to_int().unsigned_abs());
        if let Some(slug) = member(author, "slug") {
            let named = UserQuery {
                nicenames: vec![slug.to_php_string()],
                limit: Some(1),
                ..UserQuery::default()
            };
            let user = context
                .site
                .users(&named)
                .into_iter()
                .next()
                .and_then(|user| visible_author(context, user.id));
            match user {
                Some(user) if wanted.is_none_or(|id| id == user.id) => wanted = Some(user.id),
                _ => return Ok(output(Vec::new(), 0, 0)),
            }
        }
        query.authors = wanted.into_iter().collect();
    }
    let mut listed = false;
    if let Some(ids) = member(where_, "ids") {
        let ids = entries(ids)
            .iter()
            .map(|(_, id)| id.to_int().unsigned_abs());
        query.include = Some(ids.collect());
        listed = true;
    }
    if let Some(slugs) = member(where_, "slugs") {
        let mut names: Vec<String> = Vec::new();
        for slug in strings(Some(slugs)) {
            let slug = String::from_utf8_lossy(&sanitize_title(&slug)).into_owned();
            if !slug.is_empty() && !names.contains(&slug) {
                names.push(slug);
            }
        }
        if names.is_empty() {
            return Err(invalid(
                "where[slugs]",
                "The slugs filter must list one or more valid post slugs.",
            ));
        }
        query.names = names;
        listed = true;
    }
    let asked: Vec<String> = strings(member(where_, "status"))
        .iter()
        .map(|status| hyscribe_kses::sanitize_key(status))
        .collect();
    let per_page = member(pagination, "per_page")
        .map(Value::to_int)
        .filter(|per_page| *per_page >= 1)
        .unwrap_or(if listed {
            MAX_PER_PAGE
        } else {
            DEFAULT_PER_PAGE
        })
        .min(MAX_PER_PAGE);
    let statuses: Vec<String> = if !asked.is_empty() {
        asked
    } else if !listed {
        vec!["publish".into()]
    } else {
        STATUSES
            .iter()
            .filter(|status| can_query_status(context, status, &post_type))
            .map(|status| (*status).into())
            .collect()
    };
    // `perm => readable`: private posts of the user's own, without
    // `read_private_posts`.
    let reads_private = context.can(&capability(&post_type, "read_private_posts"));
    query.statuses = statuses
        .into_iter()
        .map(|status| StatusFilter {
            author: (status == "private" && !reads_private).then_some(context.user),
            status,
            post_type: None,
        })
        .collect();
    let total = context.site.reads().count_posts(&query);
    let per_page = u64::try_from(per_page).unwrap_or(DEFAULT_PER_PAGE.unsigned_abs());
    let pages = total.div_ceil(per_page);
    let page = u64::try_from(page).unwrap_or(1);
    if total > 0 && page > pages {
        let message = "The page number requested is larger than the number of pages available.";
        return Err(RestError::status(
            "content_invalid_page_number",
            message,
            404,
        ));
    }
    query.limit = u32::try_from(per_page).unwrap_or(u32::MAX);
    query.offset = u32::try_from((page - 1) * per_page).unwrap_or(u32::MAX);
    let reads = context.site.reads();
    let request = render_request(context);
    let mut rendering = Rendering::new(context.site.theme(), reads, &request);
    let mut items = Vec::new();
    for post in reads.query(&query) {
        if post.post_type == post_type && readable(context, &post) {
            items.push(format_post(context, &post, &fields, &mut rendering)?);
        }
    }
    Ok(output(items, total, pages))
}

/// `check_read_permission()`: a published post, or one the user may read.
fn readable(context: &Context, post: &Post) -> bool {
    post.status == "publish" || context.can_for("read_post", post.id)
}

fn output(items: Vec<Value>, total: u64, pages: u64) -> Value {
    object([
        ("items", list(items)),
        (
            "pagination",
            object([("total", int(total)), ("total_pages", int(pages))]),
        ),
    ])
}

/// `format_post()`: a post that asks for its password shows where the user
/// may edit it, as do those its content renders.
fn format_post(
    context: &Context,
    post: &Post,
    fields: &[Vec<u8>],
    rendering: &mut Rendering,
) -> Result<Value, RestError> {
    let can_edit = context.can_for("edit_post", post.id);
    let required = context.post_password_required(post, false);
    let withheld = required && !can_edit;
    if required && can_edit {
        rendering.ask(Passwords::Given(post.id));
    }
    let formatted = post_fields(context, post, fields, rendering, (can_edit, withheld));
    rendering.ask(Passwords::Asked);
    formatted
}

/// `build_post_fields()`.
fn post_fields(
    context: &Context,
    post: &Post,
    fields: &[Vec<u8>],
    rendering: &mut Rendering,
    (can_edit, withheld): (bool, bool),
) -> Result<Value, RestError> {
    let wanted = |path: &str| included(path, fields);
    let kind = post.post_type.as_str();
    let mut data: Vec<(Key, Value)> = vec![(key("id"), int(post.id))];
    if wanted("type") {
        data.push((key("type"), text(post.post_type.clone())));
    }
    if wanted("status") {
        data.push((key("status"), text(post.status.clone())));
    }
    let dates = [
        ("date", (post.date.as_str(), post.date_gmt.as_str())),
        (
            "modified",
            (post.modified.as_str(), post.modified_gmt.as_str()),
        ),
    ];
    for (name, stored) in dates {
        let mut shown = Vec::new();
        for (part, gmt) in [("site", false), ("gmt", true)] {
            if wanted(&format!("{name}.{part}")) {
                shown.push((key(part), format_date(context, stored, gmt)));
            }
        }
        if !shown.is_empty() {
            data.push((key(name), Value::Array(shown)));
        }
    }
    if wanted("slug") {
        data.push((key("slug"), text(post.name.clone())));
    }
    if wanted("link") {
        data.push((key("link"), text(link(context, post))));
    }
    let renders = |field: &str| wanted(&format!("{field}.rendered"));
    if wanted("title") && supports(kind, "title") {
        let mut value = Vec::new();
        if can_edit && wanted("title.raw") {
            value.push((key("raw"), text(post.title.clone())));
        }
        if renders("title") {
            value.push((key("rendered"), text(admin_title(post))));
        }
        if !value.is_empty() {
            data.push((key("title"), Value::Array(value)));
        }
    }
    let rendered = [("excerpt", "excerpt"), ("content", "editor")];
    for (field, feature) in rendered {
        if !wanted(field) || !supports(kind, feature) {
            continue;
        }
        let mut value = Vec::new();
        if can_edit && wanted(&format!("{field}.raw")) {
            let raw = if field == "excerpt" {
                &post.excerpt
            } else {
                &post.content
            };
            value.push((key("raw"), text(raw.clone())));
        }
        if renders(field) {
            let html = if withheld {
                Vec::new()
            } else {
                let source = if field == "excerpt" {
                    &post.excerpt
                } else {
                    &post.content
                };
                let from_content =
                    field == "excerpt" && hyscribe_phpser::php_trim(source).is_empty();
                if (field == "content" || from_content)
                    && embeds_own(context, post.id, &post.content)
                {
                    return Err(RestError::not_ported());
                }
                if field == "excerpt" {
                    rendering.the_excerpt(post, None)
                } else {
                    rendering.the_content(post)
                }
            };
            value.push((key("rendered"), text(html)));
        }
        if wanted(&format!("{field}.protected")) {
            value.push((
                key("protected"),
                Value::Bool(!is_empty_string(&post.password)),
            ));
        }
        if !value.is_empty() {
            data.push((key(field), Value::Array(value)));
        }
    }
    if wanted("author") && supports(kind, "author") {
        let needs_user = wanted("author.name") || wanted("author.slug");
        let user = if needs_user {
            visible_author(context, post.author)
        } else {
            None
        };
        let mut author = Vec::new();
        if wanted("author.id") {
            author.push((key("id"), int(post.author)));
        }
        if wanted("author.name") {
            let name = user
                .as_ref()
                .map_or(Value::Null, |user| text(user.display_name.clone()));
            author.push((key("name"), name));
        }
        if wanted("author.slug") {
            let slug = user
                .as_ref()
                .map_or(Value::Null, |user| text(user.nicename.clone()));
            author.push((key("slug"), slug));
        }
        data.push((key("author"), Value::Array(author)));
    }
    let hierarchical = crate::types::post_type(kind)
        .and_then(|fields| fields.get_str("hierarchical"))
        == Some(&Value::Bool(true));
    if wanted("parent") && hierarchical {
        data.push((key("parent"), int(post.parent)));
    }
    Ok(Value::Array(data))
}
