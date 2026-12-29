// SPDX-License-Identifier: AGPL-3.0-or-later

//! The query of a query loop whose arguments an extension changed through
//! `query_loop_block_query_vars`, read as `new WP_Query( $args )` reads them
//! but over what the visitor may see alone: post types with pages of their
//! own, published posts and the private ones the user may read. Whatever
//! else the arguments name finds nothing.

use std::time::{Duration, Instant};

use hyscribe_db::{Allowance, DbError};
use hyscribe_model::{PostQuery, StatusFilter, Viewer};
use hyscribe_phpser::{Key, Value, decode, lookup};
use hyscribe_render::site::LoopFound;
use hyscribe_render::types::PostType;
use hyscribe_write::Read;

use super::query::{self, Asked, Asker};
use crate::Site;

/// The most time the statements of one such query run.
const QUERY_TIME: Duration = Duration::from_secs(2);

/// The options `WP_Query` reads, as stored: `posts_per_page`,
/// `category_children` and `sticky_posts`, and `start_of_week`.
type Options<'a> = (&'a [Vec<u8>; 3], i64);

/// What `args` find for `viewer`.
pub(crate) async fn found(
    (site, read): (&Site, &mut Read<'_, '_>),
    viewer: &Viewer,
    options: Options<'_>,
    args: &Value,
    until: Option<Instant>,
) -> Result<LoopFound, DbError> {
    let registered = |name: &str| match name {
        "category" => Some(true),
        "post_tag" | "post_format" => Some(false),
        name => site.rewriter.taxonomy(name).map(|known| known.hierarchical),
    };
    let kinds = &site.rewriter.post_types;
    // `wp_timezone()` of the options loaded with the request, like the
    // other options the query is read with, so it asks for nothing.
    let clock = (site.zone(), crate::now());
    let Some(mut asked) = asked(args, viewer, options, clock, kinds, &registered) else {
        return Ok(LoopFound::default());
    };
    if let Some(tax) = asked.tax.take() {
        let held = asked.query.terms.iter().map(|filter| filter.terms.len());
        let mut left = query::MAX_TERMS.saturating_sub(held.sum());
        match query::terms::looked_up(read, &tax, &mut left).await? {
            Some(tests) => asked.query.tax = tests,
            None => return Ok(LoopFound::default()),
        }
    }
    let mut allowance = Allowance {
        time: QUERY_TIME,
        until,
    };
    let posts = read.posts_by(&asked.query, &mut allowance).await?;
    // `found_posts` is set before the sticky posts are added.
    let stuck = &asked.query.sticky;
    let empty = if posts.iter().any(|post| !stuck.contains(&post.id)) {
        false
    } else if stuck.is_empty() {
        true
    } else {
        let unstuck = PostQuery {
            sticky: Vec::new(),
            ..asked.query.clone()
        };
        let unstuck = read.posts_by(&unstuck, &mut allowance).await?;
        unstuck.is_empty()
    };
    let counted = asked.counted && !empty;
    let (total, pages) = match asked.per_page {
        _ if !counted => (0, 0),
        Some(per_page) => {
            let total = read.count_posts_by(&asked.query, &mut allowance).await?;
            (total, total.div_ceil(u64::from(per_page).max(1)))
        }
        None => (u64::try_from(posts.len()).unwrap_or(u64::MAX), 0),
    };
    Ok(LoopFound {
        posts,
        found: total,
        per_page: asked.per_page.map_or(-1, i64::from),
        pages: i64::try_from(pages).unwrap_or(i64::MAX),
    })
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

/// The query `args` ask for, held to what `viewer` may see; `None` for one
/// that finds nothing.
fn asked(
    args: &Value,
    viewer: &Viewer,
    (options, week): Options<'_>,
    clock: (hyscribe_render::date::Zone, i64),
    kinds: &[PostType],
    registered: query::terms::Registered<'_>,
) -> Option<Asked> {
    let mut entries = args.as_array().filter(|args| !args.is_empty())?.to_vec();
    let given = lookup(&entries, "post_type").cloned();
    let types = types(given.as_ref(), kinds);
    let first = types.first()?;
    let own = kinds.iter().find(|kind| kind.name == *first);
    let named = types.iter().map(|name| Value::String(name.clone().into()));
    let post_type = Value::Array((0..).map(Key::Int).zip(named).collect());
    // The list of a type's archive is no home list, which sticks posts.
    let archive =
        matches!(given, Some(Value::String(_))) && own.is_some_and(|kind| kind.archive.is_some());
    let mut set = |name: &str, value: Value| {
        entries.retain(|(k, _)| *k != key(name));
        entries.push((key(name), value));
    };
    set("post_type", post_type);
    if archive {
        set("ignore_sticky_posts", Value::Int(1));
    }
    let filled = |name: &str| lookup(&entries, name).is_some_and(|value| !value.is_empty());
    // `post__in` alone selects, once no sticky post is looked for.
    let only = filled("post__in") && filled("ignore_sticky_posts");
    let statuses = lookup(&entries, "post_status").filter(|status| !status.is_empty());
    let statuses = match statuses {
        Some(statuses) => Some(query::asked_statuses(statuses)?),
        None => None,
    };
    let left_out = |name: &Key| *name == key("post_status") || only && *name == key("post__not_in");
    entries.retain(|(name, _)| !left_out(name));
    let asker = Asker {
        admin: false,
        user: 0,
        private_posts: false,
        private_pages: false,
        statuses: Vec::new(),
    };
    let [per_page, children, sticky] = options;
    let value = |stored: &[u8]| decode(stored).unwrap_or(Value::Null);
    let options = (&per_page[..], &value(sticky), &value(children), week);
    let mut asked = query::wp_query(&Value::Array(entries), &asker, options, clock, registered)?;
    let mut readable = viewer.statuses(&types);
    if viewer.user == 0 {
        readable.push(StatusFilter {
            status: "publish".into(),
            ..StatusFilter::default()
        });
    }
    if let Some(statuses) = statuses.filter(|asked| !asked.iter().any(|status| status == "any")) {
        readable.retain(|filter| statuses.contains(&filter.status));
    }
    if readable.is_empty() {
        return None;
    }
    asked.query.statuses = readable;
    asked.query.logged_in = viewer.user != 0;
    Some(asked)
}

/// The post types `given` names that have pages of their own; `any` for
/// those searches do not leave out.
fn types(given: Option<&Value>, kinds: &[PostType]) -> Vec<String> {
    const CORE: [&str; 3] = ["post", "page", "attachment"];
    let named = query::post_types(given);
    let own = |name: &str| {
        kinds
            .iter()
            .any(|kind| kind.name == name && kind.viewable())
    };
    if named.iter().any(|name| name == "any") {
        let searched = kinds.iter().filter(|kind| !kind.exclude_from_search);
        let searched = searched.map(|kind| kind.name.as_str());
        let all = CORE.into_iter().chain(searched.filter(|name| own(name)));
        return all.map(String::from).collect();
    }
    let shown = named
        .into_iter()
        .filter(|name| CORE.contains(&name.as_str()) || own(name));
    shown.collect()
}

#[cfg(test)]
mod tests;
