// SPDX-License-Identifier: AGPL-3.0-or-later

//! `edit_comment()` from `wp-admin/includes/comment.php`: the comment of
//! `$_POST['comment_ID']` saved from the edit screen or Quick Edit.

use hyscribe_admin::actions::Asked;
use hyscribe_db::{CommentFields, Write};
use hyscribe_phpser::{Value, addslashes};
use hyscribe_write::Error;
use hyscribe_write::comments::{CommentEdit, Context, update_comment};

use super::super::{Acting, read, text};
use super::comment_status;

/// The `$_POST` field `name`, a string; an array PHP's filters cannot take.
fn field(asked: &Asked, name: &str) -> Result<Option<Vec<u8>>, Error> {
    match asked.post(name) {
        Some(Value::Array(_)) => Err(Error::Unported("an array as a comment's field")),
        given => Ok(given.map(Value::to_php_string)),
    }
}

/// The field `name`, else `old`, as `edit_comment()` copies `newcomment_*`.
fn renamed(asked: &Asked, new: &str, old: &str) -> Result<Option<Vec<u8>>, Error> {
    Ok(field(asked, new)?.or(field(asked, old)?))
}

/// A number column as given; text MySQL would turn into a number is not
/// ported.
fn number(asked: &Asked, name: &str) -> Result<Option<i64>, Error> {
    let Some(given) = field(asked, name)? else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(&given);
    let parsed = text.parse::<i64>().ok().filter(|n| n.to_string() == text);
    parsed
        .map(Some)
        .ok_or(Error::Unported("a number column as text"))
}

fn unsigned(asked: &Asked, name: &str) -> Result<Option<u64>, Error> {
    let given = number(asked, name)?;
    given
        .map(|n| u64::try_from(n).map_err(|_| Error::Unported("a negative ID")))
        .transpose()
}

/// `edit_comment()`'s `wp_die()` for a reaction (7.2), sent with a 403.
pub(super) const REACTION: &str =
    "Reactions cannot be edited. Remove the reaction and add a new one instead.";

/// `edit_comment()` with `wp_update_comment( $_POST, true )`: `Err` with
/// the `WP_Error`'s message PHP dies with, as the screen or Ajax sends it,
/// or [`REACTION`].
///
/// The author's user and address are taken only from a user who may
/// moderate comments, as the REST API takes them; PHP takes them from any
/// user who may edit the comment.
pub(super) async fn edit_comment(
    write: &mut Write<'_>,
    asked: &Asked<'_>,
    site: &dyn Acting,
    status: Option<Vec<u8>>,
) -> Result<Result<(), &'static str>, Error> {
    if asked.post("comment_meta").is_some() {
        return Err(Error::Unported("comment meta from the request"));
    }
    let id = asked.post("comment_ID").map_or(0, Value::to_int);
    // `$_POST['status']` from Quick Edit, else the edit screen's radio.
    let approved = match status {
        Some(status) => Some(status),
        None => renamed(asked, "comment_status", "comment_approved")?,
    };
    let comment = match u64::try_from(id) {
        Ok(id) => write.comment_for_update(id).await?,
        Err(_) => None,
    };
    let Some(comment) = comment else {
        return Ok(Err("Invalid comment ID."));
    };
    // Reactions are only validated on creation (7.2): removing one is a delete.
    if comment.comment_type == "reaction" {
        return Ok(Err(REACTION));
    }
    // The type cannot change (WordPress 7.1.5); PHP compares the slashed `$_POST`.
    let given_type = asked.post("comment_type");
    if given_type.is_some_and(|given| {
        given.as_bytes().map(addslashes).as_deref() != Some(comment.comment_type.as_bytes())
    }) {
        return Ok(Err("The comment type cannot be changed."));
    }
    // Moving the comment to another post is checked against that post.
    let mut post_id = comment.post_id;
    let target = asked.post("comment_post_ID").map(Value::to_int);
    if let Some(target) = target.filter(|&target| u64::try_from(target) != Ok(post_id)) {
        let moved = (id.unsigned_abs(), &comment);
        if let Some(refused) = target_error(write, site, moved, target).await? {
            return Ok(Err(refused));
        }
        post_id = target.unsigned_abs();
    }
    let parent = asked.post("comment_parent").map(Value::to_int);
    if let Some(parent) = parent
        && let Some(invalid) =
            parent_error(write, (id, &comment, post_id), parent, approved.as_deref()).await?
    {
        return Ok(Err(invalid));
    }
    // The checks above run only when the parent changes; a kept parent must
    // be on the destination post too.
    if post_id != comment.post_id {
        // A negative parent was refused above, so its sign is no concern here.
        let kept = parent.map_or(comment.parent, i64::unsigned_abs);
        if kept != 0 {
            let found = write.comment(kept).await?;
            if found.is_none_or(|found| found.post_id != post_id) {
                return Ok(Err("Invalid parent comment."));
            }
        }
    }
    let moderates = read(|| site.current_user_can("moderate_comments", &[]));
    let id = id.unsigned_abs();
    let text = |bytes: Vec<u8>| text(&bytes);
    let edit = CommentEdit {
        id,
        post_id: target.map(|_| post_id),
        author: renamed(asked, "newcomment_author", "comment_author")?,
        author_email: renamed(asked, "newcomment_author_email", "comment_author_email")?,
        author_url: renamed(asked, "newcomment_author_url", "comment_author_url")?,
        author_ip: match moderates {
            true => field(asked, "comment_author_IP")?,
            false => None,
        },
        date: edited_date(asked)?.map_or_else(
            || field(asked, "comment_date").map(|d| d.map(text)),
            |d| Ok(Some(d)),
        )?,
        content: renamed(asked, "content", "comment_content")?,
        karma: number(asked, "comment_karma")?,
        approved: approved.map(text),
        agent: field(asked, "comment_agent")?,
        comment_type: given_type.map(|_| comment.comment_type.clone()),
        parent: parent.map(i64::unsigned_abs),
        user_id: match moderates {
            true => unsigned(asked, "user_id")?,
            false => None,
        },
    };
    let context = Context {
        now: asked.now,
        home: asked.home.as_bytes(),
        empty_trash_days: site.constants().empty_trash_days,
    };
    // Through kses unless both the user and the comment's author may post
    // unfiltered HTML.
    let kses = read(|| {
        let theirs = site.user_can(comment.user_id, "unfiltered_html");
        !(site.current_user_can("unfiltered_html", &[]) & theirs)
    });
    // The comment and its post were found above, so it is updated.
    // An approval made here mails nobody: PHP's notice hangs on
    // `wp_set_comment_status()`, which this screen never calls.
    update_comment(write, context, &edit, kses).await?;
    Ok(Ok(()))
}

/// `edit_comment()`'s date from the edit screen's fields once one differs
/// from its hidden copy. PHP clamps a day, hour, minute or second out of
/// range, then MySQL refuses or reads what is not a whole valid date: such
/// a date is not ported.
fn edited_date(asked: &Asked) -> Result<Option<String>, Error> {
    let units = ["aa", "mm", "jj", "hh", "mn"];
    let changed = units.iter().any(|unit| {
        let hidden = asked.post(&format!("hidden_{unit}"));
        hidden.is_some_and(|h| !h.is_empty()) && hidden != asked.post(unit)
    });
    let edit = asked.post("edit_date").is_some_and(|e| !e.is_empty());
    if !changed && !edit {
        return Ok(None);
    }
    let fields = [
        ("aa", 4),
        ("mm", 2),
        ("jj", 2),
        ("hh", 2),
        ("mn", 2),
        ("ss", 2),
    ];
    let mut parts = [0; 6];
    for (part, (name, width)) in parts.iter_mut().zip(fields) {
        let given = field(asked, name)?.unwrap_or_default();
        let number = (given.len() == width && given.iter().all(u8::is_ascii_digit))
            .then(|| String::from_utf8_lossy(&given).parse::<u32>().ok())
            .flatten();
        *part = number.ok_or(Error::Unported("a date part MySQL would not read"))?;
    }
    let [year, month, day, hour, minute, second] = parts;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let valid = (1..=12).contains(&month)
        && (1..=days).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    match valid {
        true => Ok(Some(format!(
            "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
        ))),
        false => Err(Error::Unported("a date out of range")),
    }
}

/// `_wp_check_comment_target_post()`: `None` when the user may move the
/// comment `id` to the post `target`, else the error's message.
async fn target_error(
    write: &mut Write<'_>,
    site: &dyn Acting,
    (id, comment): (u64, &CommentFields),
    target: i64,
) -> Result<Option<&'static str>, Error> {
    // A negative ID, like 0, finds no post.
    let found = match u64::try_from(target) {
        Ok(target) => write.post(target).await?,
        Err(_) => None,
    };
    let Some(post) = found else {
        return Ok(Some("Invalid post ID."));
    };
    let target = [Value::Int(target)];
    let can = |cap: &str, args: &[Value]| read(|| site.current_user_can(cap, args));
    let note = comment.comment_type.eq_ignore_ascii_case("note");
    let refused = Some("Sorry, you are not allowed to move this comment to that post.");
    if !can("edit_post", &target) && (note || !can("moderate_comments", &[])) {
        return Ok(refused);
    }
    if !note {
        return Ok(None);
    }
    if !hyscribe_rest::supports_notes(&post.post_type) {
        return Ok(Some("Sorry, this post type does not support notes."));
    }
    if post.status == "trash" || !can("read_post", &target) {
        return Ok(refused);
    }
    // Replies and reactions stay on the note's post (7.2).
    if write.has_note_children(id).await? {
        return Ok(Some(
            "A note with replies or reactions cannot be moved to another post.",
        ));
    }
    Ok(None)
}

/// `edit_comment()`'s checks of a new parent for the comment on `post`:
/// `None` when it may be the comment's parent, else the error's message.
async fn parent_error(
    write: &mut Write<'_>,
    (id, comment, post): (i64, &CommentFields, u64),
    parent: i64,
    approved: Option<&[u8]>,
) -> Result<Option<&'static str>, Error> {
    if parent == 0 || i64::try_from(comment.parent) == Ok(parent) {
        return Ok(None);
    }
    let threaded = write.option_value("thread_comments").await?;
    if threaded.is_none_or(|t| Value::String(t).is_empty()) {
        return Ok(Some(
            "The comment parent cannot be changed because threaded comments are disabled.",
        ));
    }
    if parent == id {
        return Ok(Some("A comment cannot be a reply to itself."));
    }
    let found = match u64::try_from(parent) {
        Ok(parent) => write.comment(parent).await?,
        Err(_) => None,
    };
    let invalid = Ok(Some("Invalid parent comment."));
    let Some(found) = found else {
        return invalid;
    };
    let status = comment_status(&found.approved);
    let approved = approved.map_or(comment.approved.as_bytes(), |a| a);
    if found.post_id != post
        || found.comment_type != comment.comment_type
        || matches!(status, Some("spam" | "trash"))
        || matches!(approved, b"1" | b"approve") && status != Some("approved")
    {
        return invalid;
    }
    // The new parent's ancestors, which must not include the comment.
    let mut depth = 1;
    let mut seen = Vec::new();
    let mut ancestor = found;
    let mut at = parent.unsigned_abs();
    while ancestor.parent != 0 && !seen.contains(&at) {
        if i64::try_from(ancestor.parent) == Ok(id) {
            return Ok(Some(
                "A comment cannot be a reply to one of its own replies.",
            ));
        }
        seen.push(at);
        depth += 1;
        at = ancestor.parent;
        let Some(next) = write.comment(at).await? else {
            break;
        };
        ancestor = next;
    }
    let most = write.option_value("thread_comments_depth").await?;
    let most = Value::String(most.unwrap_or_default()).to_int();
    if most != 0 {
        // The comment's replies move with it: the subtree's height, one
        // level at a time while it can still fit.
        let (mut height, mut level) = (1, vec![id.unsigned_abs()]);
        while !level.is_empty() && depth + height <= most {
            level = write.comment_child_ids(&level).await?;
            if !level.is_empty() {
                height += 1;
            }
        }
        if depth + height > most {
            return Ok(Some(
                "The comment cannot be moved there because it or its replies would exceed the maximum threading depth.",
            ));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests;
