// SPDX-License-Identifier: AGPL-3.0-or-later

//! `comments_open()`, `pings_open()` and `get_comments_number()` with the
//! filters of their names. A callback's own error leaves the answer it was
//! handed, and a filter that did not run to its end closes the post.

use hyscribe_model::Post;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters_among_untyped_with, apply_filters_taking_any, checked,
};
use hyscribe_phpser::{Value, is_empty_string};

use crate::date::{self, Zone};
use crate::site::Site;

/// The fields of a post that decide whether it is open.
#[derive(Clone, Copy)]
pub struct Discussed<'a> {
    /// `ID`.
    pub id: u64,
    /// `comment_status`.
    pub comments: &'a str,
    /// `ping_status`.
    pub pings: &'a str,
    /// `post_type`.
    pub post_type: &'a str,
    /// `post_date_gmt`.
    pub date_gmt: &'a str,
}

/// The options `_close_comments_for_old_post()` reads, and the time.
#[derive(Clone, Copy)]
pub struct Closing<'a> {
    /// `close_comments_for_old_posts`.
    pub old_posts: &'a [u8],
    /// `close_comments_days_old`.
    pub days_old: &'a [u8],
    /// `time()`.
    pub now: i64,
}

impl Closing<'_> {
    /// Whether `_close_comments_for_old_post()` closes an open `post`.
    fn closes(&self, post: &Discussed<'_>) -> bool {
        if is_empty_string(self.old_posts) {
            return false;
        }
        let days = Value::String(self.days_old.to_vec()).to_int();
        if days == 0 || post.post_type != "post" || post.date_gmt == "0000-00-00 00:00:00" {
            return false;
        }
        let age = self.now - date::stored_unix(post.date_gmt, Zone::Utc);
        age > days.saturating_mul(86_400)
    }

    /// `comments_open( $post )`.
    pub fn comments_open(&self, post: Discussed<'_>) -> bool {
        self.open("comments_open", post.comments, post)
    }

    /// `pings_open( $post )`.
    pub fn pings_open(&self, post: Discussed<'_>) -> bool {
        self.open("pings_open", post.pings, post)
    }

    /// `apply_filters( $hook, 'open' === $status, $post_id )`, core closing
    /// old posts at 10; an answer of any type counts by its truth.
    fn open(&self, hook: &str, status: &str, post: Discussed<'_>) -> bool {
        let old: CoreFilter<'_> = (
            10,
            Box::new(|open: Value| match !open.is_empty() && self.closes(&post) {
                true => Value::Bool(false),
                false => open,
            }),
        );
        let args = || vec![Value::Int(post.id.cast_signed())];
        let open = Value::Bool(status == "open");
        let (open, ran) = checked(hook, || {
            apply_filters_among_untyped_with(hook, open, args, vec![old])
        });
        ran.is_ok() && !open.is_empty()
    }
}

/// `run` over the site's options and `post`.
fn asked<T>(
    (site, now): (&dyn Site, i64),
    post: &Post,
    run: impl FnOnce(Closing<'_>, Discussed<'_>) -> T,
) -> T {
    let option = |name| site.option(name).unwrap_or_default();
    let closing = Closing {
        old_posts: &option("close_comments_for_old_posts"),
        days_old: &option("close_comments_days_old"),
        now,
    };
    run(closing, Discussed::from(post))
}

impl<'a> From<&'a Post> for Discussed<'a> {
    fn from(post: &'a Post) -> Discussed<'a> {
        Discussed {
            id: post.id,
            comments: &post.comment_status,
            pings: &post.ping_status,
            post_type: &post.post_type,
            date_gmt: &post.date_gmt,
        }
    }
}

/// `comments_open( $post )` at `now`.
pub(crate) fn comments_open(site: &dyn Site, now: i64, post: &Post) -> bool {
    asked((site, now), post, |closing, post| {
        closing.comments_open(post)
    })
}

/// `pings_open( $post )` at `now`.
pub(crate) fn pings_open(site: &dyn Site, now: i64, post: &Post) -> bool {
    asked((site, now), post, |closing, post| closing.pings_open(post))
}

/// `get_comments_number( $post )`: the count as text, or what the
/// extensions' callbacks answer for it, of any type.
pub fn comments_number(post: &Post) -> Value {
    let count = Value::String(post.comment_count.to_string().into_bytes());
    let args = || vec![Value::Int(post.id.cast_signed())];
    apply_filters_taking_any("get_comments_number", count, args)
}

/// The anchor `get_comments_link()` gives a post with `number` comments.
pub(crate) fn comments_hash(number: &Value) -> &'static [u8] {
    match number.is_empty() {
        true => b"#respond",
        false => b"#comments",
    }
}

#[cfg(test)]
mod tests;
