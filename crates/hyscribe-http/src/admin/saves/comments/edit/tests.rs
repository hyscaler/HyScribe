// SPDX-License-Identifier: AGPL-3.0-or-later

//! `edit_comment()`'s checks and fields on the fixture, each test's writes
//! rolled back.

use hyscribe_db::{Connection, PostFields};
use hyscribe_phpser::Key;
use hyscribe_testkit::fixture_database;
use hyscribe_testkit::writes::check_writes;

use super::*;
use crate::admin::saves::tests::unfiltered::Unfiltered;
use crate::admin::saves::tests::{fields, writer};

const MOVED: &str = "The comment cannot be moved there because it or its replies would exceed the maximum threading depth.";
const INVALID: &str = "Invalid parent comment.";
const TYPE: &str = "The comment type cannot be changed.";
const MOVE: &str = "Sorry, you are not allowed to move this comment to that post.";

/// A site whose comment authors may not post unfiltered HTML.
const FILTERED: Unfiltered = Unfiltered {
    authors: false,
    denied: &[],
};

/// The request posting `query` as user 1.
fn asked(post: &[(Key, Value)]) -> Asked<'_> {
    crate::admin::saves::tests::asked("/hs-admin/comment", &[], post)
}

/// A comment on post 1 under `parent`, approved as `approved`.
fn reply(parent: u64, approved: &str) -> CommentFields {
    CommentFields {
        post_id: 1,
        date: "2026-11-01 00:00:00".into(),
        date_gmt: "2026-11-01 00:00:00".into(),
        approved: approved.into(),
        comment_type: "comment".into(),
        parent,
        ..CommentFields::default()
    }
}

/// A new parent is refused as `edit_comment()` refuses it: threading off,
/// the comment itself, a parent missing, on another post, of another type,
/// spam or trashed, held under an approved comment, among the comment's own
/// replies, or too deep for its subtree.
#[tokio::test(flavor = "multi_thread")]
async fn new_parents_are_checked_as_php_checks_them() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let b = w.insert_comment(&reply(1, "1")).await.unwrap();
    let other = w
        .insert_comment(&CommentFields {
            post_id: 2,
            ..reply(0, "1")
        })
        .await
        .unwrap();
    let ping = CommentFields {
        comment_type: "pingback".into(),
        ..reply(0, "1")
    };
    let ping = w.insert_comment(&ping).await.unwrap();
    let spam = w.insert_comment(&reply(0, "spam")).await.unwrap();
    let trash = w.insert_comment(&reply(0, "trash")).await.unwrap();
    let held = w.insert_comment(&reply(0, "0")).await.unwrap();
    let mut chain = vec![1];
    for _ in 0..4 {
        let last = *chain.last().unwrap();
        chain.push(w.insert_comment(&reply(last, "1")).await.unwrap());
    }
    let orphan = w.insert_comment(&reply(777_777_777, "1")).await.unwrap();
    let b = i64::try_from(b).unwrap();
    let id = |n: u64| i64::try_from(n).unwrap();
    let check = async |w: &mut Write<'_>, comment: i64, parent: i64, approved: Option<&[u8]>| {
        let found = w.comment(comment.unsigned_abs()).await.unwrap().unwrap();
        let post = found.post_id;
        parent_error(w, (comment, &found, post), parent, approved)
            .await
            .unwrap()
    };
    // Unchanged or top level: nothing to check.
    assert_eq!(check(w, b, 1, None).await, None);
    assert_eq!(check(w, b, 0, None).await, None);
    assert_eq!(
        check(w, b, b, None).await,
        Some("A comment cannot be a reply to itself.")
    );
    for parent in [
        999_999_999,
        -5,
        id(other),
        id(ping),
        id(spam),
        id(trash),
        id(held),
    ] {
        assert_eq!(check(w, b, parent, None).await, Some(INVALID), "{parent}");
    }
    assert_eq!(check(w, b, id(held), Some(b"0")).await, None);
    // Moved to post 2 with it, the comment there may be its parent.
    let found = w.comment(b.unsigned_abs()).await.unwrap().unwrap();
    let moved = parent_error(w, (b, &found, 2), id(other), None).await;
    assert_eq!(moved.unwrap(), None);
    assert_eq!(check(w, b, id(held), Some(b"approve")).await, Some(INVALID));
    let own = "A comment cannot be a reply to one of its own replies.";
    assert_eq!(check(w, 1, b, None).await, Some(own));
    // Comment 1's subtree is five deep, the chain's last at depth 5.
    assert_eq!(check(w, b, id(chain[3]), None).await, None);
    assert_eq!(check(w, b, id(chain[4]), None).await, Some(MOVED));
    assert_eq!(check(w, id(chain[1]), b, None).await, Some(MOVED));
    // A parent whose own parent is gone is at depth 2.
    assert_eq!(check(w, b, id(orphan), None).await, None);
    // Two comments replying to each other: their subtree is measured until
    // it cannot fit, which ends the loop.
    let looped = w.insert_comment(&reply(0, "1")).await.unwrap();
    let back = w.insert_comment(&reply(looped, "1")).await.unwrap();
    let mut first = w.comment(looped).await.unwrap().unwrap();
    first.parent = back;
    w.update_comment(looped, &first).await.unwrap();
    assert_eq!(check(w, id(looped), b, None).await, Some(MOVED));
    w.update_option("thread_comments_depth", b"0")
        .await
        .unwrap();
    assert_eq!(check(w, b, id(chain[4]), None).await, None);
    w.update_option("thread_comments", b"").await.unwrap();
    let off = "The comment parent cannot be changed because threaded comments are disabled.";
    assert_eq!(check(w, b, id(held), None).await, Some(off));
}

/// The edit screen's date, once a field differs from its hidden copy: a
/// whole valid date, else not ported.
#[test]
fn edited_dates_are_whole_and_valid() {
    let date = |query: &str| {
        let post = fields(query);
        edited_date(&asked(&post))
    };
    assert!(matches!(date("aa=2026&hidden_aa="), Ok(None)));
    assert!(matches!(date("aa=2026&hidden_aa=2026"), Ok(None)));
    let whole = "mm=02&jj=03&hh=04&mn=05&ss=06";
    let edited = date(&format!("edit_date=1&aa=2026&{whole}")).unwrap();
    assert_eq!(edited.as_deref(), Some("2026-02-03 04:05:06"));
    for (aa, mm, jj, valid) in [
        ("2024", "02", "29", true),
        ("2000", "02", "29", true),
        ("2026", "02", "28", true),
        ("2026", "02", "29", false),
        ("1900", "02", "29", false),
        ("2026", "04", "30", true),
        ("2026", "04", "31", false),
        ("2026", "06", "31", false),
        ("2026", "09", "31", false),
        ("2026", "11", "31", false),
        ("2026", "12", "31", true),
        ("2026", "13", "01", false),
        ("2026", "00", "01", false),
        ("2026", "01", "00", false),
    ] {
        let query = format!("hidden_aa=1&aa={aa}&mm={mm}&jj={jj}&hh=00&mn=00&ss=00");
        assert_eq!(date(&query).is_ok(), valid, "{aa}-{mm}-{jj}");
    }
    for time in [
        "hh=24&mn=00&ss=00",
        "hh=23&mn=60&ss=00",
        "hh=23&mn=59&ss=60",
    ] {
        let query = format!("edit_date=1&aa=2026&mm=01&jj=01&{time}");
        assert!(date(&query).is_err(), "{time}");
    }
    let last = date("edit_date=1&aa=2026&mm=01&jj=01&hh=23&mn=59&ss=59").unwrap();
    assert_eq!(last.as_deref(), Some("2026-01-01 23:59:59"));
    for odd in ["aa=26", "aa=2O26", "aa[]=2026"] {
        assert!(
            date(&format!("edit_date=1&{odd}&{whole}")).is_err(),
            "{odd}"
        );
    }
}

/// What PHP cannot save as asked is not ported, and the comment the
/// request names must exist.
#[tokio::test(flavor = "multi_thread")]
async fn odd_requests_save_nothing() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    for query in [
        "comment_ID=1&comment_meta[k]=v",
        "comment_ID=1&newcomment_author[]=x",
        "comment_ID=1&user_id=-1",
        "comment_ID=1&user_id=1a",
        "comment_ID=1&comment_author[]=x",
        "comment_ID=1&comment_karma[]=1",
        "comment_ID=1&comment_status[]=1",
        "comment_ID=1&newcomment_author_email[]=x",
        "comment_ID=1&newcomment_author_url[]=x",
        "comment_ID=1&comment_author_IP[]=x",
        "comment_ID=1&edit_date=1&aa=x",
        "comment_ID=1&content[]=x",
        "comment_ID=1&comment_agent[]=x",
        "comment_ID=1&comment_date[]=x",
    ] {
        let post = fields(query);
        let edited = edit_comment(&mut write, &asked(&post), &FILTERED, None).await;
        assert!(matches!(edited, Err(Error::Unported(_))), "{query}");
    }
    for query in ["comment_ID=-1", "comment_ID=999999999"] {
        let post = fields(query);
        let edited = edit_comment(&mut write, &asked(&post), &FILTERED, None).await;
        assert_eq!(edited.unwrap(), Err("Invalid comment ID."), "{query}");
    }
    // `comment_status` before `comment_approved`, Quick Edit's `status` first.
    let post = fields("comment_ID=1&comment_status=0&comment_approved=spam");
    edit_comment(&mut write, &asked(&post), &FILTERED, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(write.comment(1).await.unwrap().unwrap().approved, "0");
    let status = Some(b"spam".to_vec());
    edit_comment(&mut write, &asked(&post), &FILTERED, status)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(write.comment(1).await.unwrap().unwrap().approved, "spam");
}

/// A comment moved under a reply's reply, its own reply moving with it,
/// keeps nothing when a statement fails, each in turn.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_statement_moves_nothing() {
    let writer = writer().await;
    for budget in 0..100 {
        let mut write = writer.begin().await.unwrap();
        let moved = write.insert_comment(&reply(1, "1")).await.unwrap();
        write.insert_comment(&reply(moved, "1")).await.unwrap();
        let under = write.insert_comment(&reply(1, "1")).await.unwrap();
        let under = write.insert_comment(&reply(under, "1")).await.unwrap();
        write.fail_after(budget);
        let post = fields(&format!(
            "comment_ID={moved}&comment_parent={under}&content=Moved"
        ));
        match edit_comment(&mut write, &asked(&post), &FILTERED, None).await {
            Err(Error::Db(_)) => {}
            edited => return assert_eq!(edited.unwrap(), Ok(())),
        }
    }
    panic!("every statement budget failed");
}

/// A comment moved to another post keeps nothing when a statement fails,
/// each in turn, the new post's read among them.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_statement_leaves_the_comment_on_its_post() {
    let writer = writer().await;
    let post = fields("comment_ID=1&comment_post_ID=2");
    for budget in 0..100 {
        let mut write = writer.begin().await.unwrap();
        write.fail_after(budget);
        match edit_comment(&mut write, &asked(&post), &FILTERED, None).await {
            Err(Error::Db(_)) => {}
            edited => return assert_eq!(edited.unwrap(), Ok(())),
        }
    }
    panic!("every statement budget failed");
}

/// A kept parent's read and a note's reply count fail with the statement,
/// each budget in turn, until the refusal they lead to is the answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_read_of_the_kept_parent_or_replies_is_an_error() {
    let writer = writer().await;
    let answered = "A note with replies or reactions cannot be moved to another post.";
    for (refusal, note) in [(INVALID, false), (answered, true)] {
        let mut settled = false;
        for budget in 0..100 {
            let mut write = writer.begin().await.unwrap();
            let kind = |kind: &str, parent: u64| CommentFields {
                comment_type: kind.into(),
                ..reply(parent, "1")
            };
            let moved = match note {
                true => {
                    let moved = write.insert_comment(&kind("note", 0)).await.unwrap();
                    write.insert_comment(&kind("note", moved)).await.unwrap();
                    moved
                }
                false => write.insert_comment(&reply(1, "1")).await.unwrap(),
            };
            write.fail_after(budget);
            let post = fields(&format!("comment_ID={moved}&comment_post_ID=2"));
            match edit_comment(&mut write, &asked(&post), &FILTERED, None).await {
                Err(Error::Db(_)) => {}
                edited => {
                    assert_eq!(edited.unwrap(), Err(refusal), "{note}");
                    settled = true;
                    break;
                }
            }
        }
        assert!(settled, "every statement budget failed");
    }
}

/// With `DISALLOW_UNFILTERED_HTML` false, an administrator's edit is saved
/// unfiltered when the comment's author may post unfiltered HTML too, else
/// through kses, as `wp_update_comment()` adds `wp_filter_kses`.
#[tokio::test(flavor = "multi_thread")]
async fn unfiltered_html_needs_both_the_user_and_the_author() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let post = fields("comment_ID=1&content=%3Cscript%3Ex%3C%2Fscript%3E+%3Cb%3Ey%3C%2Fb%3E");
    for (authors, saved) in [(true, "<script>x</script> <b>y</b>"), (false, " <b>y</b>")] {
        let site = Unfiltered {
            authors,
            denied: &[],
        };
        edit_comment(&mut write, &asked(&post), &site, None)
            .await
            .unwrap()
            .unwrap();
        let comment = write.comment(1).await.unwrap().unwrap();
        assert_eq!(comment.content, saved.as_bytes(), "{authors}");
    }
}

/// A site that lacks `denied`, an administrator's otherwise.
fn lacking(denied: &'static [&'static str]) -> Unfiltered {
    Unfiltered {
        authors: false,
        denied,
    }
}

/// The type cannot change and a move needs the new post's permissions, as
/// the write oracle's `admin-comment-edited-moved` has PHP refuse them
/// before it moves comment 1 to page 2.
#[tokio::test(flavor = "multi_thread")]
async fn types_and_moves_are_refused_as_php_refuses_them() {
    let writer = writer().await;
    let lacking = lacking(&["edit_post", "moderate_comments"]);
    let action = async |conn: &mut Connection, ()| {
        let mut write = writer.begin_on(conn).await.unwrap();
        for (site, query, message) in [
            (&FILTERED, "comment_type=pingback", TYPE),
            (&FILTERED, "comment_type[]=comment", TYPE),
            (&FILTERED, "comment_post_ID=999999999", "Invalid post ID."),
            (&FILTERED, "comment_post_ID=x", "Invalid post ID."),
            (&FILTERED, "comment_post_ID=-2", "Invalid post ID."),
            (&lacking, "comment_post_ID=2", MOVE),
            (&lacking, "comment_post_ID=2&comment_type=note", TYPE),
        ] {
            let post = fields(&format!("comment_ID=1&{query}"));
            let edited = edit_comment(&mut write, &asked(&post), site, None).await;
            assert_eq!(edited.unwrap(), Err(message), "{query}");
        }
        let moved = fields("comment_ID=1&comment_post_ID=2&comment_type=comment&content=Moved.");
        let edited = edit_comment(&mut write, &asked(&moved), &FILTERED, None).await;
        assert_eq!(edited.unwrap(), Ok(()));
        write.commit().await.map_err(|err| err.to_string())
    };
    let setup = async |_: &mut Connection| Ok(());
    let db = fixture_database();
    let report = check_writes(&db, "admin-comment-edited-moved", setup, action);
    report.await.unwrap();
}

/// A comment moves where the user may edit the post or moderate, and a
/// note only to a post the user may edit and read, of a type with notes,
/// not in the Trash; a type sent as stored, slashed, is kept.
#[tokio::test(flavor = "multi_thread")]
async fn moves_follow_the_new_post_s_permissions() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let hello = w.post(1).await.unwrap().unwrap();
    let post = |post_type: &str, status: &str| PostFields {
        post_type: post_type.into(),
        status: status.into(),
        ..hello.clone()
    };
    let trashed = w.insert_post(&post("post", "trash")).await.unwrap();
    let media = w.insert_post(&post("attachment", "inherit")).await.unwrap();
    let note = CommentFields {
        comment_type: "note".into(),
        ..reply(0, "1")
    };
    let note = w.insert_comment(&note).await.unwrap();
    let quoted = CommentFields {
        comment_type: "it's".into(),
        ..reply(0, "1")
    };
    let quoted = w.insert_comment(&quoted).await.unwrap();
    let edit = async |w: &mut Write<'_>, site: &Unfiltered, comment: u64, query: &str| {
        let post = fields(&format!("comment_ID={comment}&{query}"));
        let edited = edit_comment(w, &asked(&post), site, None).await.unwrap();
        (edited, w.comment(comment).await.unwrap().unwrap().post_id)
    };
    let all = &FILTERED;
    assert_eq!(edit(w, all, 1, "comment_post_ID=1a").await, (Ok(()), 1));
    let moderating = lacking(&["edit_post"]);
    assert_eq!(
        edit(w, &moderating, 1, "comment_post_ID=2").await,
        (Ok(()), 2)
    );
    let editing = lacking(&["moderate_comments"]);
    assert_eq!(edit(w, &editing, 1, "comment_post_ID=1").await, (Ok(()), 1));
    let unsupported = "Sorry, this post type does not support notes.";
    for (site, query, answer, on) in [
        (&lacking(&["edit_post"]), "comment_post_ID=2", Err(MOVE), 1),
        (
            all,
            format!("comment_post_ID={media}").as_str(),
            Err(unsupported),
            1,
        ),
        (
            all,
            format!("comment_post_ID={trashed}").as_str(),
            Err(MOVE),
            1,
        ),
        (&lacking(&["read_post"]), "comment_post_ID=2", Err(MOVE), 1),
        (all, "comment_post_ID=2&comment_type=note", Ok(()), 2),
    ] {
        assert_eq!(edit(w, site, note, query).await, (answer, on), "{query}");
    }
    assert_eq!(edit(w, all, quoted, "comment_type=it's").await.0, Err(TYPE));
}

/// Moving a reply to another post requires its kept parent to be on the
/// destination post too, unless the parent is cleared or moved with it.
#[tokio::test(flavor = "multi_thread")]
async fn kept_parent_must_be_on_the_new_post() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let child = w.insert_comment(&reply(1, "1")).await.unwrap();
    let orphan = w.insert_comment(&reply(999_999_999, "1")).await.unwrap();
    let run = async |w: &mut Write<'_>, comment: u64, query: &str| {
        let post = fields(&format!("comment_ID={comment}&{query}"));
        edit_comment(w, &asked(&post), &FILTERED, None)
            .await
            .unwrap()
    };
    // Omitted or unchanged parent still on post 1 is refused.
    assert_eq!(run(w, child, "comment_post_ID=2").await, Err(INVALID));
    assert_eq!(
        run(w, child, "comment_post_ID=2&comment_parent=1").await,
        Err(INVALID)
    );
    // Missing kept parent is refused too.
    assert_eq!(run(w, orphan, "comment_post_ID=2").await, Err(INVALID));
    // Clearing the parent or choosing one on post 2 succeeds.
    assert_eq!(
        run(w, child, "comment_post_ID=2&comment_parent=0").await,
        Ok(())
    );
    assert_eq!(w.comment(child).await.unwrap().unwrap().post_id, 2);
    assert_eq!(w.comment(child).await.unwrap().unwrap().parent, 0);
    drop(write);

    // Moving a reply while setting a parent on post 2 also covers the kept
    // parent lookup's database error path.
    for budget in 0..100 {
        let mut write = writer.begin().await.unwrap();
        let child = write.insert_comment(&reply(1, "1")).await.unwrap();
        let on_two = write
            .insert_comment(&CommentFields {
                post_id: 2,
                ..reply(0, "1")
            })
            .await
            .unwrap();
        write.fail_after(budget);
        let query = format!("comment_ID={child}&comment_post_ID=2&comment_parent={on_two}");
        let post = fields(&query);
        match edit_comment(&mut write, &asked(&post), &FILTERED, None).await {
            Err(Error::Db(_)) => {}
            edited => {
                assert_eq!(edited.unwrap(), Ok(()));
                write.fail_after(usize::MAX);
                let saved = write.comment(child).await.unwrap().unwrap();
                assert_eq!((saved.post_id, saved.parent), (2, on_two));
                return;
            }
        }
    }
    panic!("every statement budget failed");
}

/// WordPress 7.2's refusals: a reaction is never edited, and the edit
/// screen dies for it with a 403; a parent kept through a move must be on
/// the new post; a note with replies or reactions stays on its post. An
/// administrator moves a comment and its parent together as before.
#[tokio::test(flavor = "multi_thread")]
async fn reactions_kept_parents_and_answered_notes_are_refused() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let w = &mut write;
    let typed = |kind: &str, parent: u64| CommentFields {
        comment_type: kind.into(),
        ..reply(parent, "1")
    };
    let note = w.insert_comment(&typed("note", 0)).await.unwrap();
    let reaction = w.insert_comment(&typed("reaction", note)).await.unwrap();
    let lone = w.insert_comment(&typed("note", 0)).await.unwrap();
    let child = w.insert_comment(&reply(1, "1")).await.unwrap();
    let edit = async |w: &mut Write<'_>, comment: u64, query: &str| {
        let post = fields(&format!("comment_ID={comment}&{query}"));
        let edited = edit_comment(w, &asked(&post), &FILTERED, None)
            .await
            .unwrap();
        (edited, w.comment(comment).await.unwrap().unwrap())
    };
    let (edited, kept) = edit(w, reaction, "content=Changed").await;
    assert_eq!(edited, Err(REACTION));
    assert_ne!(kept.content, b"Changed");
    assert_eq!(
        super::super::edit_refused(REACTION),
        hyscribe_admin::posts::Answer::Denied(REACTION)
    );
    assert_eq!(
        super::super::edit_refused(INVALID),
        hyscribe_admin::posts::Answer::Died(INVALID)
    );
    let answered = "A note with replies or reactions cannot be moved to another post.";
    let (edited, kept) = edit(w, note, "comment_post_ID=2").await;
    assert_eq!((edited, kept.post_id), (Err(answered), 1));
    let (edited, kept) = edit(w, lone, "comment_post_ID=2").await;
    assert_eq!((edited, kept.post_id), (Ok(()), 2));
    // Comment 1, the reply's parent, stays on post 1.
    for query in ["comment_post_ID=2", "comment_post_ID=2&comment_parent=1"] {
        let (edited, kept) = edit(w, child, query).await;
        assert_eq!((edited, kept.post_id), (Err(INVALID), 1), "{query}");
    }
    // Moved to the top level, or after its parent, it may go.
    let (edited, kept) = edit(w, child, "comment_post_ID=2&comment_parent=0").await;
    assert_eq!((edited, kept.post_id, kept.parent), (Ok(()), 2, 0));
    let parent = w.insert_comment(&reply(0, "1")).await.unwrap();
    let under = w.insert_comment(&reply(parent, "1")).await.unwrap();
    let (edited, _) = edit(w, parent, "comment_post_ID=2").await;
    assert_eq!(edited, Ok(()));
    let (edited, kept) = edit(w, under, "comment_post_ID=2").await;
    assert_eq!((edited, kept.post_id, kept.parent), (Ok(()), 2, parent));
    let orphan = w.insert_comment(&reply(777_777_777, "1")).await.unwrap();
    let (edited, _) = edit(w, orphan, "comment_post_ID=2").await;
    assert_eq!(edited, Err(INVALID));
}

/// The author's user and address are taken from a moderator alone, as the
/// REST API takes them; an administrator sets them as WordPress lets them.
#[tokio::test(flavor = "multi_thread")]
async fn only_moderators_set_the_author_s_user_and_address() {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let before = write.comment(1).await.unwrap().unwrap();
    let post = fields("comment_ID=1&user_id=704&comment_author_IP=10.0.0.9&content=Mine");
    let editing = lacking(&["moderate_comments"]);
    let edited = edit_comment(&mut write, &asked(&post), &editing, None).await;
    assert_eq!(edited.unwrap(), Ok(()));
    let saved = write.comment(1).await.unwrap().unwrap();
    assert_eq!(saved.content, b"Mine");
    assert_eq!(
        (saved.user_id, &saved.author_ip),
        (before.user_id, &before.author_ip)
    );
    // A malformed user from who may not set one is not read at all.
    let odd = fields("comment_ID=1&user_id=-1");
    let edited = edit_comment(&mut write, &asked(&odd), &editing, None).await;
    assert_eq!(edited.unwrap(), Ok(()));
    let edited = edit_comment(&mut write, &asked(&post), &FILTERED, None).await;
    assert_eq!(edited.unwrap(), Ok(()));
    let saved = write.comment(1).await.unwrap().unwrap();
    assert_eq!(
        (saved.user_id, saved.author_ip.as_slice()),
        (704, &b"10.0.0.9"[..])
    );
}
