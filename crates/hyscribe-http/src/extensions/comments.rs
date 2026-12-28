// SPDX-License-Identifier: AGPL-3.0-or-later

//! The site's comments as the extensions' `comments_clauses` and
//! `comment_feed_where` leave them, applied in the query so that a list
//! keeps its length.

use std::borrow::Cow;

use hyscribe_db::Db;
use hyscribe_phpser::{Key, Value};

use crate::Site;

/// The query vars of a comment query on one post.
pub(crate) fn of_post(post: u64) -> [(&'static str, Value); 1] {
    [("post_id", Value::Int(post.cast_signed()))]
}

/// The connection for a `WP_Comment_Query` of the query vars `vars`.
pub(crate) fn limited(
    site: &Site,
    vars: impl IntoIterator<Item = (&'static str, Value)>,
) -> Cow<'_, Db> {
    let entries = vars.into_iter().collect();
    leaving_out(site, "comments_clauses", entries)
}

/// The connection for a comment feed, of `post` alone or of many posts.
pub(crate) fn fed(site: &Site, post: Option<u64>) -> Cow<'_, Db> {
    let entries = vec![
        ("p", Value::Int(post.unwrap_or_default().cast_signed())),
        ("withcomments", Value::Int(1)),
    ];
    tokio::task::block_in_place(|| leaving_out(site, "comment_feed_where", entries))
}

fn leaving_out<'a>(site: &'a Site, hook: &str, vars: Vec<(&'static str, Value)>) -> Cow<'a, Db> {
    let running = site.running.as_ref();
    let Some(running) = running.filter(|running| running.request.attached(hook)) else {
        return Cow::Borrowed(&site.db);
    };
    let entry = |(name, value): (&str, Value)| (Key::String(name.into()), value);
    let vars = Value::Array(vars.into_iter().map(entry).collect());
    Cow::Owned(site.db.limited(running.request.comment_limits(hook, &vars)))
}
