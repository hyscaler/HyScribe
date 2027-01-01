// SPDX-License-Identifier: AGPL-3.0-or-later

//! Each port against the rows PHP WordPress wrote for the same action
//! (`reference/writes/actions-comments.php`), as user 1 unless noted.

use super::*;
use crate::tests::{MISSING, check, fails_at_each_step, nothing, rolled_back};

/// The oracle's `home_url()`.
const HOME: &[u8] = b"http://127.0.0.1:8081";

/// The oracle's user 1, an administrator without `unfiltered_html`.
const ADMIN: Commenter = Commenter {
    moderate_comments: true,
    manage_options: true,
    unfiltered_html: false,
};

fn context() -> Context<'static> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    Context {
        now: i64::try_from(now.unwrap().as_secs()).unwrap(),
        home: HOME,
        empty_trash_days: 30,
    }
}

/// The actions' `$comment`: a comment on post 1 by a reader.
fn reader(approved: &str) -> NewComment {
    NewComment {
        post_id: 1,
        author: b"A reader".to_vec(),
        author_email: b"reader@example.test".to_vec(),
        author_url: b"https://reader.example.test".to_vec(),
        author_ip: b"192.0.2.1".to_vec(),
        content: b"A comment.".to_vec(),
        approved: Some(approved.into()),
        agent: b"Oracle".to_vec(),
        ..NewComment::default()
    }
}

/// The actions' `$submit` data.
fn submitted() -> NewComment {
    NewComment {
        content: b"A new comment.".to_vec(),
        approved: None,
        ..reader("")
    }
}

/// The fixture's approved commenter.
fn known(content: &[u8]) -> NewComment {
    NewComment {
        author: b"A WordPress Commenter".to_vec(),
        author_email: b"wapuu@wordpress.example".to_vec(),
        content: content.to_vec(),
        ..submitted()
    }
}

async fn submit(
    write: &mut Write<'_>,
    comment: NewComment,
    commenter: Commenter,
) -> Result<u64, Refused> {
    new_comment(write, context(), comment, commenter)
        .await
        .unwrap()
}

async fn insert(write: &mut Write<'_>, comment: NewComment) -> u64 {
    insert_comment(write, context(), &comment).await.unwrap()
}

/// A setup that sets the option `name`.
fn option(name: &'static str, value: &'static [u8]) -> impl AsyncFnOnce(&mut Write<'_>) {
    async move |write: &mut Write<'_>| {
        write.update_option(name, value).await.unwrap();
    }
}

/// With the trash off, a disallowed word sends a comment to spam, as
/// `wp_check_comment_data()` decides by `EMPTY_TRASH_DAYS`.
#[tokio::test]
async fn disallowed_words_are_spam_without_the_trash() {
    rolled_back(async |write| {
        write
            .update_option("disallowed_keys", b"badword")
            .await
            .unwrap();
        let context = Context {
            empty_trash_days: 0,
            ..context()
        };
        let comment = known(b"A badword.");
        let id = new_comment(write, context, comment, Commenter::default());
        let id = id.await.unwrap().unwrap();
        assert_eq!(write.comment(id).await.unwrap().unwrap().approved, "spam");
    })
    .await;
}

#[tokio::test]
async fn inserts_and_approves() {
    // Approved when `comment_approved` is not given; PHP gave `1`.
    check("insert-comment", nothing, async |write, ()| {
        let comment = NewComment {
            approved: None,
            ..reader("")
        };
        insert(write, comment).await;
    })
    .await;
    check(
        "approve-comment",
        async |write| insert(write, reader("0")).await,
        async |write, id| assert!(set_comment_status(write, id, "approve").await.unwrap()),
    )
    .await;
}

/// `wp_new_comment()`'s data with HTML in every field.
fn html() -> NewComment {
    NewComment {
        user_id: 1,
        author: b" <b>Admin</b> & co's\t%41name ".to_vec(),
        author_email: b" ADMIN<i>@</i>Example.test ".to_vec(),
        author_url: b" https://example.test/a b<b>c</b> ".to_vec(),
        author_ip: b"192.0.2.1<script>, ::1".to_vec(),
        agent: b"Agent ".repeat(50),
        content: b"<a href=\"https://example.test\" class=\"x\" rel=\"me\">out</a> \
            <A HREF='http://127.0.0.1:8081/about'>in</A> <a\nhref=\"https://split.test\">split</a> \
            <span class=\"wp-note-mention user-2 user-0 evil\">@me</span> \
            <script>alert(1)</script> &#147;quoted&#148; it's \"fine\" \\ <b>bold"
            .to_vec(),
        ..submitted()
    }
}

#[tokio::test]
async fn new_comments_are_filtered() {
    check("new-comment-held", nothing, async |write, ()| {
        submit(write, submitted(), ADMIN).await.unwrap();
    })
    .await;
    check("new-comment-by-admin", nothing, async |write, ()| {
        submit(write, html(), ADMIN).await.unwrap();
    })
    .await;
    let unfiltered = Commenter {
        unfiltered_html: true,
        ..ADMIN
    };
    check("new-comment-unfiltered", nothing, async |write, ()| {
        submit(write, html(), unfiltered).await.unwrap();
    })
    .await;
    let balanced = known(b"<b>Bold <i>both</b> it's");
    check(
        "new-comment-balanced",
        option("use_balanceTags", b"1"),
        async |write, ()| {
            submit(write, balanced, ADMIN).await.unwrap();
        },
    )
    .await;
}

#[tokio::test]
async fn new_comments_follow_the_discussion_options() {
    check("new-comment-links", nothing, async |write, ()| {
        let two = known(b"See https://a.test and www.b.test.");
        submit(write, two, ADMIN).await.unwrap();
        submit(write, known(b"Only https://c.test here."), ADMIN)
            .await
            .unwrap();
    })
    .await;
    check(
        "new-comment-moderation",
        option("comment_moderation", b"1"),
        async |write, ()| {
            submit(write, known(b"A new comment."), ADMIN)
                .await
                .unwrap();
        },
    )
    .await;
    check(
        "new-comment-moderation-key",
        option("moderation_keys", "\n  0\nSPAM#Wörd\n🙂\n".as_bytes()),
        async |write, ()| {
            let content = known("This has spam#wÖrd in it.".as_bytes());
            submit(write, content, ADMIN).await.unwrap();
            let agent = NewComment {
                agent: "a SPAM#WÖRD agent".as_bytes().to_vec(),
                ..known(b"A new comment.")
            };
            submit(write, agent, ADMIN).await.unwrap();
            submit(write, known(b"This is clean."), ADMIN)
                .await
                .unwrap();
            submit(write, known(b"Nice :)"), ADMIN).await.unwrap();
        },
    )
    .await;
    check(
        "new-comment-disallowed",
        option("disallowed_keys", b"\nbadword\n<i>\n"),
        async |write, ()| {
            submit(write, known(b"A bad<b>word</b> here."), ADMIN)
                .await
                .unwrap();
            let own = NewComment {
                user_id: 1,
                content: b"My own badword.".to_vec(),
                ..submitted()
            };
            submit(write, own, ADMIN).await.unwrap();
            submit(write, known(b"A clean comment."), ADMIN)
                .await
                .unwrap();
            let tagged = NewComment {
                author: b"A WordPress <i>Commenter</i>".to_vec(),
                ..known(b"A new comment.")
            };
            submit(write, tagged, ADMIN).await.unwrap();
        },
    )
    .await;
    check(
        "new-comment-unchecked",
        option("comment_previously_approved", b"0"),
        async |write, ()| {
            submit(write, submitted(), ADMIN).await.unwrap();
        },
    )
    .await;
    check("new-comment-blank-email", nothing, async |write, ()| {
        let blank = NewComment {
            author_email: b"  ".to_vec(),
            ..submitted()
        };
        submit(write, blank, ADMIN).await.unwrap();
    })
    .await;
    check(
        "new-comment-not-flood",
        async |write| {
            let then = format_unix(MYSQL, context().now - 15, Zone::Utc);
            let earlier = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                date: Some(then.clone()),
                date_gmt: Some(then),
                ..reader("1")
            };
            insert(write, earlier).await;
        },
        async |write, ()| {
            let again = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..submitted()
            };
            submit(write, again, Commenter::default()).await.unwrap();
        },
    )
    .await;
}

#[tokio::test]
async fn new_comments_by_others() {
    let unfiltered = Commenter {
        unfiltered_html: true,
        ..ADMIN
    };
    check("new-comment-anonymous", nothing, async |write, ()| {
        let anonymous = NewComment {
            author_email: Vec::new(),
            content:
                b"&#100; &#129; &#130; &#1300; <a download rel=\"me  me\" href=\"/about\">x</a> \
                <a href=\"mailto:x@example.test\">m</a>"
                    .to_vec(),
            ..submitted()
        };
        submit(write, anonymous, unfiltered).await.unwrap();
    })
    .await;
    check("new-comment-pingback", nothing, async |write, ()| {
        let pingback = NewComment {
            comment_type: "pingback".into(),
            date: Some("2026-01-02 03:04:05".into()),
            date_gmt: Some("0".into()),
            author_url: b"https://elsewhere.test/post".to_vec(),
            ..known(b"A new comment.")
        };
        submit(write, pingback, ADMIN).await.unwrap();
    })
    .await;
    let author = Commenter {
        moderate_comments: false,
        ..ADMIN
    };
    check("new-comment-by-author", nothing, async |write, ()| {
        let own = NewComment {
            user_id: 1,
            content: b"By the author.".to_vec(),
            ..submitted()
        };
        submit(write, own, author).await.unwrap();
        write.reassign_posts(1, 2).await.unwrap();
        let other = NewComment {
            user_id: 1,
            author: b"admin".to_vec(),
            author_email: b"admin@default-install.test".to_vec(),
            content: b"Not the author.".to_vec(),
            ..submitted()
        };
        submit(write, other, author).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn new_comments_by_name_and_date() {
    check(
        "new-comment-backdated",
        async |write| {
            let earlier = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                date: Some("2020-01-01 00:00:00".into()),
                date_gmt: Some("2020-01-01 00:00:00".into()),
                ..reader("1")
            };
            insert(write, earlier).await;
        },
        async |write, ()| {
            let backdated = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                date: Some("2020-01-01 00:00:05".into()),
                date_gmt: Some("2020-01-01 00:00:05".into()),
                ..submitted()
            };
            submit(write, backdated, Commenter::default())
                .await
                .unwrap();
        },
    )
    .await;
    let nameless = |comment: NewComment| NewComment {
        author: Vec::new(),
        author_email: b"nameless@example.test".to_vec(),
        ..comment
    };
    check(
        "new-comment-no-author",
        async |write| {
            insert(write, nameless(reader("1"))).await;
        },
        async |write, ()| {
            submit(write, nameless(submitted()), ADMIN).await.unwrap();
        },
    )
    .await;
}

#[tokio::test]
async fn new_comments_reply_and_are_refused() {
    check(
        "new-comment-replies",
        async |write| {
            (
                insert(write, reader("spam")).await,
                insert(write, reader("0")).await,
            )
        },
        async |write, (spam, held)| {
            for (n, parent) in [1, spam, held, MISSING].into_iter().enumerate() {
                let reply = NewComment {
                    user_id: 1,
                    parent,
                    content: format!("Reply {n}.").into_bytes(),
                    ..submitted()
                };
                submit(write, reply, ADMIN).await.unwrap();
            }
        },
    )
    .await;
    check("new-comment-duplicate", nothing, async |write, ()| {
        let fixture = write.comment(1).await.unwrap().unwrap();
        let dupe = known(&fixture.content);
        let refused = submit(write, dupe.clone(), ADMIN).await;
        assert_eq!(refused, Err(Refused::Duplicate));
        let reply = NewComment { parent: 1, ..dupe };
        submit(write, reply, ADMIN).await.unwrap();
    })
    .await;
    check(
        "new-comment-flood",
        async |write| {
            let earlier = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..reader("1")
            };
            insert(write, earlier).await;
        },
        async |write, ()| {
            let visitor = Commenter::default();
            let other = NewComment {
                author_ip: b"192.0.2.8".to_vec(),
                author_email: b"other@example.test".to_vec(),
                ..submitted()
            };
            submit(write, other, visitor).await.unwrap();
            let again = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..submitted()
            };
            assert_eq!(submit(write, again, visitor).await, Err(Refused::Flood));
        },
    )
    .await;
}

#[tokio::test]
async fn updates() {
    check("update-comment", nothing, async |write, ()| {
        let content = b"Edited <script>x</script> <a href=\"https://example.test\">it's</a>";
        let edit = CommentEdit {
            id: 1,
            author: Some(b"Edited <i>name</i>".to_vec()),
            content: Some(content.to_vec()),
            date: Some("2026-11-01 10:00:00".into()),
            approved: Some("hold".into()),
            ..CommentEdit::default()
        };
        let changed = update_comment(write, context(), &edit, true).await;
        assert_eq!(changed.unwrap(), Some(true));
    })
    .await;
    check(
        "update-comment-moved",
        async |write| insert(write, reader("0")).await,
        async |write, id| {
            let update = async |write: &mut Write<'_>, edit: CommentEdit| {
                update_comment(write, context(), &edit, true).await.unwrap()
            };
            let same = CommentEdit {
                id,
                ..CommentEdit::default()
            };
            assert_eq!(update(write, same.clone()).await, Some(false));
            let missing = CommentEdit {
                id: MISSING,
                ..CommentEdit::default()
            };
            assert_eq!(update(write, missing).await, None);
            let nowhere = CommentEdit {
                post_id: Some(MISSING),
                ..same.clone()
            };
            assert_eq!(update(write, nowhere).await, None);
            let moved = CommentEdit {
                post_id: Some(2),
                author_email: Some(b"new@example.test".to_vec()),
                author_url: Some(b"https://new.example.test".to_vec()),
                author_ip: Some(b"192.0.2.9".to_vec()),
                karma: Some(3),
                approved: Some("approve".into()),
                agent: Some(b"New agent".to_vec()),
                comment_type: Some("pingback".into()),
                parent: Some(1),
                user_id: Some(1),
                ..same
            };
            assert_eq!(update(write, moved).await, Some(true));
            let spam = CommentEdit {
                id: 1,
                post_id: Some(0),
                approved: Some("spam".into()),
                ..CommentEdit::default()
            };
            assert_eq!(update(write, spam).await, Some(true));
        },
    )
    .await;
}

#[tokio::test]
async fn missing_comments_and_statuses() {
    check("comment-missing", nothing, async |write, ()| {
        assert!(!trash_comment(write, context(), MISSING).await.unwrap());
        assert!(!spam_comment(write, context(), MISSING).await.unwrap());
        assert!(!restore_comment(write, MISSING).await.unwrap());
        assert!(!untrash_comment(write, MISSING).await.unwrap());
        assert!(!set_comment_status(write, 1, "bogus").await.unwrap());
        assert!(
            !delete_comment(write, context(), MISSING, false)
                .await
                .unwrap()
        );
        assert!(set_comment_status(write, 1, "0").await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn statuses_change() {
    check("hold-comment", nothing, async |write, ()| {
        assert!(set_comment_status(write, 1, "hold").await.unwrap());
    })
    .await;
    check(
        "status-unchanged",
        async |write| {
            write.set_comment_count(1, 5).await.unwrap();
        },
        async |write, ()| {
            assert!(!set_comment_status(write, 1, "approve").await.unwrap());
            insert(write, reader("0")).await;
        },
    )
    .await;
    check("spam-comment", nothing, async |write, ()| {
        assert!(spam_comment(write, context(), 1).await.unwrap());
    })
    .await;
    check(
        "unspam-comment",
        async |write| assert!(spam_comment(write, context(), 1).await.unwrap()),
        async |write, ()| assert!(restore_comment(write, 1).await.unwrap()),
    )
    .await;
}

#[tokio::test]
async fn trash_and_delete() {
    check(
        "trash-comment-with-notes",
        async |write| {
            let note = NewComment {
                comment_type: "note".into(),
                parent: 1,
                ..reader("1")
            };
            insert(write, note).await;
        },
        async |write, ()| assert!(trash_comment(write, context(), 1).await.unwrap()),
    )
    .await;
    check("trash-comment", nothing, async |write, ()| {
        assert!(trash_comment(write, context(), 1).await.unwrap());
        assert!(!trash_comment(write, context(), 1).await.unwrap());
    })
    .await;
    check(
        "untrash-comment",
        async |write| {
            let held = insert(write, reader("0")).await;
            assert!(trash_comment(write, context(), held).await.unwrap());
            (held, insert(write, reader("trash")).await)
        },
        async |write, (held, trash)| {
            assert!(untrash_comment(write, held).await.unwrap());
            assert!(untrash_comment(write, trash).await.unwrap());
        },
    )
    .await;
    let replied = async |write: &mut Write<'_>| {
        let reply = insert(
            write,
            NewComment {
                parent: 1,
                ..reader("1")
            },
        )
        .await;
        insert(
            write,
            NewComment {
                parent: reply,
                ..reader("0")
            },
        )
        .await;
        for value in [b"a", b"b"] {
            let meta = write
                .add_meta(Meta::Comment, reply, "oracle", Some(value))
                .await;
            meta.unwrap();
        }
        reply
    };
    check("delete-comment", replied, async |write, reply| {
        assert!(delete_comment(write, context(), reply, true).await.unwrap());
    })
    .await;
    // `EMPTY_TRASH_DAYS` 0 deletes unforced as `wp_delete_comment()` forced.
    check("delete-comment", replied, async |write, reply| {
        let no_trash = Context {
            empty_trash_days: 0,
            ..context()
        };
        assert!(delete_comment(write, no_trash, reply, false).await.unwrap());
    })
    .await;
    // So does `wp_trash_comment()`, which then calls it forced.
    check("delete-comment", replied, async |write, reply| {
        let no_trash = Context {
            empty_trash_days: 0,
            ..context()
        };
        assert!(trash_comment(write, no_trash, reply).await.unwrap());
    })
    .await;
    check("delete-comment-to-trash", nothing, async |write, ()| {
        assert!(delete_comment(write, context(), 1, false).await.unwrap());
    })
    .await;
    check(
        "delete-trashed-comment",
        async |write| assert!(trash_comment(write, context(), 1).await.unwrap()),
        async |write, ()| assert!(delete_comment(write, context(), 1, false).await.unwrap()),
    )
    .await;
    check(
        "trash-note",
        async |write| {
            let note = NewComment {
                comment_type: "note".into(),
                ..reader("1")
            };
            let note = insert(write, note).await;
            let children = [("1", "01"), ("0", "03"), ("spam", "02"), ("1", "04")];
            for (n, (approved, second)) in children.into_iter().enumerate() {
                let date = format!("2026-01-01 00:00:{second}");
                let child = NewComment {
                    comment_type: if n == 3 { "comment" } else { "note" }.into(),
                    parent: note,
                    date: Some(date.clone()),
                    date_gmt: Some(date),
                    ..reader(approved)
                };
                insert(write, child).await;
            }
            note
        },
        async |write, note| assert!(trash_comment(write, context(), note).await.unwrap()),
    )
    .await;
    check(
        "trash-note-reactions",
        async |write| {
            let at = |kind: &str, parent: u64, approved: &str, second: &str| {
                let date = format!("2026-01-01 00:00:{second}");
                NewComment {
                    comment_type: kind.into(),
                    parent,
                    date: Some(date.clone()),
                    date_gmt: Some(date),
                    ..reader(approved)
                }
            };
            let note = insert(write, at("note", 0, "1", "00")).await;
            let reply = insert(write, at("note", note, "1", "01")).await;
            for (parent, approved, second) in [(note, "1", "02"), (note, "0", "03")] {
                insert(write, at("reaction", parent, approved, second)).await;
            }
            for (parent, approved, second) in [(reply, "1", "04"), (note, "1", "05")] {
                insert(write, at("reaction", parent, approved, second)).await;
            }
            note
        },
        async |write, note| assert!(trash_comment(write, context(), note).await.unwrap()),
    )
    .await;
    check(
        "delete-note-reactions",
        async |write| {
            let at = |kind: &str, parent: u64, approved: &str, second: &str| {
                let date = format!("2026-01-01 00:00:{second}");
                NewComment {
                    comment_type: kind.into(),
                    parent,
                    date: Some(date.clone()),
                    date_gmt: Some(date),
                    ..reader(approved)
                }
            };
            let top = NewComment {
                comment_type: "note".into(),
                ..reader("1")
            };
            let note = insert(write, top).await;
            let reply = NewComment {
                comment_type: "note".into(),
                parent: note,
                ..reader("1")
            };
            insert(write, reply).await;
            for (second, approved) in [("00", "1"), ("01", "0"), ("02", "spam"), ("03", "trash")] {
                insert(write, at("reaction", note, approved, second)).await;
            }
            note
        },
        async |write, note| assert!(delete_comment(write, context(), note, true).await.unwrap()),
    )
    .await;
    check(
        "untrash-note",
        async |write| {
            let at = |parent: u64, second: &str| {
                let date = format!("2026-01-01 00:00:{second}");
                NewComment {
                    comment_type: "note".into(),
                    parent,
                    date: Some(date.clone()),
                    date_gmt: Some(date),
                    ..reader("1")
                }
            };
            let note = insert(write, at(0, "00")).await;
            let mut replies = Vec::new();
            for second in ["01", "02", "03"] {
                replies.push(insert(write, at(note, second)).await);
            }
            assert!(trash_comment(write, context(), note).await.unwrap());
            assert!(untrash_comment(write, replies[0]).await.unwrap());
            note
        },
        async |write, note| assert!(untrash_comment(write, note).await.unwrap()),
    )
    .await;
}

/// A trashed note's recorded replies are read as PHP reads them: each as its
/// number, and only a note replying to it that is in the trash comes back.
#[tokio::test]
async fn an_untrashed_note_restores_the_replies_it_recorded() {
    rolled_back(async |write| {
        let trashed = async |write: &mut Write<'_>, parent: u64, kind: &str| {
            let comment = NewComment {
                comment_type: kind.into(),
                parent,
                ..reader("trash")
            };
            insert(write, comment).await
        };
        let status = async |write: &mut Write<'_>, id: u64| {
            write.comment(id).await.unwrap().unwrap().approved
        };
        let record = async |write: &mut Write<'_>, id: u64, list: &str| {
            let list = Some(list.as_bytes());
            write
                .add_meta(Meta::Comment, id, TRASH_CHILDREN, list)
                .await
                .unwrap();
        };
        let top = trashed(write, 0, "note").await;
        let reply = trashed(write, top, "note").await;
        let plain = trashed(write, top, "comment").await;
        let other = trashed(write, 0, "note").await;
        let digits = reply.to_string();
        let list = format!(
            "a:5:{{i:0;s:{}:\"{digits}\";i:1;i:{plain};i:2;i:{other};i:3;i:-1;i:4;N;}}",
            digits.len()
        );
        record(write, top, &list).await;
        assert!(untrash_comment(write, top).await.unwrap());
        assert_eq!(status(write, top).await, "0");
        assert_eq!(status(write, reply).await, "0");
        for id in [plain, other] {
            assert_eq!(status(write, id).await, "trash");
        }
        assert!(
            write
                .meta_value(Meta::Comment, top, TRASH_CHILDREN)
                .await
                .unwrap()
                .is_none()
        );

        // A reply that cannot be restored fails the untrash, not the note's own.
        let top = trashed(write, 0, "note").await;
        let reply = trashed(write, top, "note").await;
        let bogus = Some(&b"bogus"[..]);
        write
            .add_meta(Meta::Comment, reply, TRASH_STATUS, bogus)
            .await
            .unwrap();
        record(write, top, &format!("a:1:{{i:0;i:{reply};}}")).await;
        assert!(!untrash_comment(write, top).await.unwrap());
        assert_eq!(status(write, top).await, "0");
        assert_eq!(status(write, reply).await, "trash");

        // Only a top level note restores what it recorded.
        let top = trashed(write, 0, "note").await;
        let under = trashed(write, top, "note").await;
        let child = trashed(write, under, "note").await;
        let plain = trashed(write, 0, "comment").await;
        let beneath = trashed(write, plain, "note").await;
        for (parent, kept) in [(under, child), (plain, beneath)] {
            record(write, parent, &format!("a:1:{{i:0;i:{kept};}}")).await;
            assert!(untrash_comment(write, parent).await.unwrap());
            assert_eq!(status(write, kept).await, "trash");
            let recorded = write.meta_value(Meta::Comment, parent, TRASH_CHILDREN);
            assert!(recorded.await.unwrap().is_some());
        }

        // A record that is no list restores the note alone.
        for text in ["x", "i:1;"] {
            let top = trashed(write, 0, "note").await;
            let reply = trashed(write, top, "note").await;
            record(write, top, text).await;
            assert!(untrash_comment(write, top).await.unwrap());
            assert_eq!(status(write, reply).await, "trash");
        }
    })
    .await;
}

/// The REST API's create, as user 1, then held: approved as a moderator's
/// and filtered, with the address and agent given; a duplicate refused.
#[tokio::test]
async fn rest_comments_are_allowed_then_inserted() {
    check("rest-comments-create", nothing, async |write, ()| {
        let comment = NewComment {
            post_id: 1,
            parent: 1,
            author: b"Named <b>one</b>".to_vec(),
            author_email: b"named@example.test".to_vec(),
            author_url: b"https://named.example.test/".to_vec(),
            author_ip: b"127.0.0.1".to_vec(),
            date: Some("2026-01-02 03:04:05".into()),
            date_gmt: Some("2026-01-02 03:04:05".into()),
            content: b"<p onclick=\"x()\">Hi</p> <a href=\"https://example.test/\">link</a>"
                .to_vec(),
            ..NewComment::default()
        };
        let inserted = allow_and_insert_comment(write, context(), comment, ADMIN).await;
        let id = inserted.unwrap().unwrap();
        // Held already: no moderator's comment by name is approved.
        assert!(!set_comment_status(write, id, "hold").await.unwrap());
        let fixture = write.comment(1).await.unwrap().unwrap();
        let refused = allow_and_insert_comment(write, context(), known(&fixture.content), ADMIN);
        assert_eq!(refused.await.unwrap(), Err(Refused::Duplicate));
    })
    .await;
}

#[tokio::test]
async fn every_failed_statement_fails_the_action() {
    fails_at_each_step(nothing, async |write, ()| {
        let reply = NewComment {
            parent: 1,
            ..reader("1")
        };
        let id = insert_comment(write, context(), &reply).await?;
        let _ = new_comment(write, context(), submitted(), ADMIN).await?;
        let _ = allow_and_insert_comment(write, context(), reader(""), ADMIN).await?;
        // A visitor's comment reads the last one for the flood check.
        let visitor = NewComment {
            content: b"A visitor's comment.".to_vec(),
            ..submitted()
        };
        let _ = new_comment(write, context(), visitor, Commenter::default()).await?;
        let edit = CommentEdit {
            id,
            content: Some(b"Edited.".to_vec()),
            ..CommentEdit::default()
        };
        update_comment(write, context(), &edit, true).await?;
        set_comment_status(write, id, "hold").await?;
        spam_comment(write, context(), id).await?;
        restore_comment(write, id).await?;
        trash_comment(write, context(), id).await?;
        delete_comment(write, context(), id, true).await?;
        Ok(())
    })
    .await;
}

/// Each commenter cookie value comes out of `sanitize_comment_cookies()` as
/// PHP leaves it (`reference/comments/cookies-golden.php`).
#[test]
fn commenter_cookies_are_sanitized_as_php() {
    let golden = include_str!("../../tests/golden/comment-cookies.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [kind, value, php] = fields[..] else {
            panic!("{line}");
        };
        let cookie = match kind {
            "author" => CommentCookie::Author,
            "email" => CommentCookie::Email,
            _ => CommentCookie::Url,
        };
        let value = hyscribe_testkit::unhex(value);
        let ours = sanitize_comment_cookie(cookie, &value);
        let php = hyscribe_testkit::unhex(php);
        if ours != php {
            failures.push(format!(
                "{kind} {:?}: {:?} not {:?}",
                String::from_utf8_lossy(&value),
                String::from_utf8_lossy(&ours),
                String::from_utf8_lossy(&php)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), COOKIE_CASES);
}

/// The lines of `reference/comments/cookies-golden.php`'s golden.
const COOKIE_CASES: usize = 81;

/// Records the actions fired on `transition_comment_status`, the one hook
/// it is attached to.
#[derive(Default)]
struct Transitions(std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Transitions {
    fn attached(&self, hook: &str) -> bool {
        hook == "transition_comment_status"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, hook: &str, _: &[hyscribe_phpser::Value]) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(hook.into());
    }
}

/// A deleted comment's transition fires when it is the only one of the
/// two delete hooks a callback is on.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_fires_the_transition_alone() {
    let seen = std::sync::Arc::new(Transitions::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        let id = insert(write, reader("1")).await;
        hyscribe_model::hooks::within(Some(dispatch), async {
            assert!(delete_comment(write, context(), id, true).await.unwrap());
        })
        .await;
    })
    .await;
    let fired = seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(fired, ["transition_comment_status"]);
}

/// Records the actions fired on the one hook it is attached to.
struct Only(&'static str, std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Only {
    fn attached(&self, hook: &str) -> bool {
        hook == self.0
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        value
    }

    fn action(&self, hook: &str, _: &[hyscribe_phpser::Value]) {
        let mut fired = self.1.lock().unwrap_or_else(|e| e.into_inner());
        fired.push(hook.into());
    }

    fn post_types(&self) -> Vec<(String, hyscribe_phpser::Value)> {
        vec![("book".into(), hyscribe_phpser::Value::Null)]
    }
}

/// A callback on any one of the actions after a recount hears it, one for a
/// post type of an extension too.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_count_is_told_to_either_action() {
    for hook in [
        "edit_post_post",
        "edit_post",
        "clean_post_cache",
        "edit_post_book",
    ] {
        let seen = std::sync::Arc::new(Only(hook, Default::default()));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        rolled_back(async |write| {
            let mut comment = reader("1");
            if hook == "edit_post_book" {
                let mut book = write.post(1).await.unwrap().unwrap();
                book.post_type = "book".into();
                comment.post_id = write.insert_post(&book).await.unwrap();
            }
            hyscribe_model::hooks::within(Some(dispatch), async {
                insert(write, comment).await;
            })
            .await;
        })
        .await;
        let fired = seen.1.lock().unwrap_or_else(|e| e.into_inner()).clone();
        assert!(fired.iter().any(|fired| fired == hook), "{hook}: {fired:?}");
    }
}

/// What a `preprocess_comment` answer changes: the name, the URL, the text,
/// the type and the parent, unslashed, and nothing of the post, the user or
/// the commenter; a text too long, a value that is no text and an answer
/// that is no array change nothing.
#[test]
fn preprocess_comment_changes_what_it_may() {
    let given = || NewComment {
        post_id: 3,
        user_id: 4,
        author: b"Ann".to_vec(),
        author_email: b"ann@example.test".to_vec(),
        author_url: b"http://ann.test".to_vec(),
        author_ip: b"192.0.2.1".to_vec(),
        agent: b"Browser".to_vec(),
        content: b"Text".to_vec(),
        parent: 5,
        ..NewComment::default()
    };
    let after = |answer: &str| {
        let mut comment = given();
        let answer = hyscribe_phpser::json_decode(answer.as_bytes()).unwrap();
        fired::preprocessed(&mut comment, &answer);
        format!("{comment:?}")
    };
    let kept = format!("{:?}", given());
    let changed = NewComment {
        author: b"O'Neil".to_vec(),
        author_url: b"u".to_vec(),
        content: b"New".to_vec(),
        comment_type: "review".into(),
        parent: 6,
        ..given()
    };
    let answer = r#"{"comment_post_ID":9,"user_id":1,"user_ID":1,"comment_author_email":"x","comment_author_IP":"x","comment_agent":"x","comment_approved":1,"comment_author":"O\\'Neil","comment_author_url":"u","comment_content":"New","comment_type":"review","comment_parent":"6"}"#;
    assert_eq!(after(answer), format!("{changed:?}"));
    for answer in ["{}", "false", r#"{"comment_author":1,"comment_type":null}"#] {
        assert_eq!(after(answer), kept, "{answer}");
    }
    for (name, most) in [
        ("comment_author", 245),
        ("comment_author_url", 200),
        ("comment_content", 65_525),
        ("comment_type", 20),
    ] {
        let of = |length: usize| format!(r#"{{"{name}":"{}"}}"#, "a".repeat(length));
        assert_ne!(after(&of(most)), kept, "{name}");
        assert_eq!(after(&of(most + 1)), kept, "{name}");
    }
}

/// `comment_post`'s arguments: the status as PHP leaves it, a number for
/// `0` and `1` and text for the rest, the empty type as `comment`, and the
/// keys `wp_new_comment()` ends with.
#[test]
fn comment_post_is_given_php_s_arguments() {
    let comment = |approved: &str, kind: &str| NewComment {
        post_id: 3,
        comment_type: kind.into(),
        approved: Some(approved.into()),
        date: Some("2026-12-01 10:00:00".into()),
        ..NewComment::default()
    };
    let status = |approved: &str, kind: &str| {
        let args = fired::comment_post(9, &comment(approved, kind));
        (args[0].clone(), args[1].clone())
    };
    assert_eq!(status("0", ""), (Value::Int(9), Value::Int(0)));
    assert_eq!(status("1", "review").1, Value::Int(1));
    assert_eq!(status("spam", "").1, Value::String(b"spam".to_vec()));
    let args = fired::comment_post(9, &comment("1", "0"));
    let Value::Array(data) = &args[2] else {
        panic!("{args:?}");
    };
    let key = |name: &str| {
        data.iter()
            .find(|(key, _)| *key == Key::String(name.into()))
    };
    assert_eq!(
        key("comment_type").unwrap().1,
        Value::String(b"comment".to_vec())
    );
    assert_eq!(key("comment_post_ID").unwrap().1, Value::Int(3));
    assert_eq!(key("filtered").unwrap().1, Value::Bool(true));
    let date = Value::String(b"2026-12-01 10:00:00".to_vec());
    assert_eq!(key("comment_date").unwrap().1, date);
    let blank = fired::comment_post(9, &NewComment::default());
    let Value::Array(data) = &blank[2] else {
        panic!("{blank:?}");
    };
    let date = data
        .iter()
        .find(|(key, _)| *key == Key::String("comment_date".into()));
    assert_eq!(date.unwrap().1, Value::String(Vec::new()));
}

/// Answers `pre_comment_approved` with `answer` and keeps what it was given.
struct Approving(
    hyscribe_phpser::Value,
    std::sync::Mutex<Vec<(hyscribe_phpser::Value, hyscribe_phpser::Value)>>,
);

impl hyscribe_model::hooks::Dispatch for Approving {
    fn attached(&self, hook: &str) -> bool {
        hook == "pre_comment_approved"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let mut seen = self.1.lock().unwrap_or_else(|e| e.into_inner());
        seen.push((value, args[0].clone()));
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// `pre_comment_approved` ends `wp_check_comment_data()`: its answer is the
/// stored status when it is one of PHP's (`hold` and `approve` as `wp_insert_comment()`
/// reads them), any other answer leaves the status the options decided, and
/// the callback is handed that status as a number and the comment's data
/// with the IP address and the dates but not the email address.
#[tokio::test(flavor = "multi_thread")]
async fn pre_comment_approved_sets_the_status() {
    use hyscribe_phpser::Value;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    // What the options decide with no callback attached.
    let baseline = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let kept = baseline.clone();
    rolled_back(async |write| {
        let id = submit(write, known(b"A held comment."), Commenter::default()).await;
        *kept.lock().unwrap() = write.comment(id.unwrap()).await.unwrap().unwrap().approved;
    })
    .await;
    let decided = baseline.lock().unwrap().clone();
    let cases = [
        (Value::Int(0), "0"),
        (Value::Int(1), "1"),
        (text("spam"), "spam"),
        (text("trash"), "trash"),
        (text("hold"), "0"),
        (text("approve"), "1"),
        (text("1"), "1"),
        (text("0"), "0"),
        (text("garbage"), decided.as_str()),
        (Value::Int(2), decided.as_str()),
        (Value::Bool(true), decided.as_str()),
        (Value::Null, decided.as_str()),
    ];
    for (answer, stored) in cases {
        let seen = std::sync::Arc::new(Approving(answer.clone(), Default::default()));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        rolled_back(async |write| {
            let comment = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..known(b"A held comment.")
            };
            let id = hyscribe_model::hooks::within(Some(dispatch), async {
                submit(write, comment, Commenter::default()).await
            })
            .await
            .unwrap();
            let kept = write.comment(id).await.unwrap().unwrap();
            assert_eq!(kept.approved, stored, "{answer:?}");
        })
        .await;
        let seen = seen.1.lock().unwrap_or_else(|e| e.into_inner());
        let (status, data) = &seen[0];
        assert!(matches!(status, Value::Int(0 | 1)), "{status:?}");
        assert_eq!(data.get_str("comment_author_IP"), Some(&text("192.0.2.7")));
        assert_eq!(data.get_str("comment_author_email"), None);
        assert!(data.get_str("comment_date_gmt").is_some());
    }
}

/// `pre_comment_approved` is handed what the discussion options decided and
/// ends `wp_check_comment_data()`, in each state PHP recorded
/// (`reference/pre-comment-approved/golden.sh`): what it is given is PHP's,
/// on the text as sent and, unless it answered trash or spam, again on the
/// filtered text with the first answer, and what a status stores is PHP's for `0`, `1`, `spam` and `trash` (as
/// numbers or text). Where PHP stores what no query reads, `hold` and
/// `approve` as such, or an answer of no status, it stores `0`, `1` and
/// what the options decided: a comment is never stored with a status
/// nothing lists.
#[tokio::test(flavor = "multi_thread")]
async fn pre_comment_approved_is_given_and_stores_as_php_does() {
    use hyscribe_phpser::{Key, Value, encode, unserialize};
    let golden = include_str!("../../tests/golden/pre-comment-approved.tsv");
    let rows: Vec<Vec<&str>> = golden
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(rows.len(), 52);
    let decided = |state: &str| {
        rows.iter()
            .find(|row| row[0] == state && row[1] == "s:4:\"none\";")
            .unwrap()[3]
    };
    let mut checked = 0;
    for row in &rows {
        let [state, answer, given, stored, calls] = row[..] else {
            panic!("{row:?}");
        };
        let (content, setup): (&[u8], Option<(&str, &[u8])>) = match state {
            "default" => (b"A held comment.", None),
            "markup" => (br#"A <b onclick="x()">held</b> comment."#, None),
            "moderation" => (b"A held comment.", Some(("comment_moderation", b"1"))),
            _ => (b"A badword.", Some(("disallowed_keys", b"badword"))),
        };
        let seen = std::sync::Arc::new(match answer {
            "s:4:\"none\";" => Approving(Value::Null, Default::default()),
            _ => Approving(unserialize(answer.as_bytes()).unwrap(), Default::default()),
        });
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        let attach = answer != "s:4:\"none\";";
        // A status the answer sets is stored, but for the ones PHP stores
        // as no query reads them and an answer that is no status.
        let expected = match answer {
            "s:4:\"hold\";" => "0",
            "s:7:\"approve\";" => "1",
            "s:7:\"garbage\";" | "i:2;" | "b:1;" | "N;" => decided(state),
            _ => stored,
        };
        rolled_back(async |write| {
            if let Some((name, value)) = setup {
                write.update_option(name, value).await.unwrap();
            }
            let comment = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..known(content)
            };
            let id = hyscribe_model::hooks::within(attach.then_some(dispatch), async {
                submit(write, comment, Commenter::default()).await
            })
            .await
            .unwrap();
            let kept = write.comment(id).await.unwrap().unwrap();
            assert_eq!(kept.approved, expected, "{state} {answer}");
        })
        .await;
        if attach {
            let seen = seen.1.lock().unwrap_or_else(|e| e.into_inner());
            assert_eq!(encode(&seen[0].0), given.as_bytes(), "{state} {answer}");
            // PHP hands on an answer that is no status as it is.
            let handed = |approved: &Value| match expected == stored && *approved != Value::Null {
                true => approved.to_php_string(),
                false => expected.into(),
            };
            let Value::Array(mut calls) = unserialize(calls.as_bytes()).unwrap() else {
                panic!("{calls}");
            };
            // An answer that is no status leaves a trash, which ends it.
            if ["spam", "trash"].contains(&expected) {
                calls.truncate(1);
            }
            assert_eq!(seen.len(), calls.len(), "{state} {answer}");
            for ((status, data), (_, call)) in seen.iter().zip(&calls) {
                let at = |index| call.get(&Key::Int(index)).unwrap();
                assert_eq!(status, at(0), "{state} {answer}");
                let content = data.get_str("comment_content").unwrap().to_php_string();
                let content = Value::String(hyscribe_phpser::stripslashes(&content));
                assert_eq!(&content, at(1), "{state} {answer}");
                let approved = data.get_str("comment_approved").map(Value::to_php_string);
                let first = at(2).get_str("comment_approved").map(handed);
                assert_eq!(approved, first, "{state} {answer}");
                let filtered = at(2).get_str("filtered");
                assert_eq!(data.get_str("filtered"), filtered, "{state} {answer}");
            }
        }
        checked += 1;
    }
    assert_eq!(checked, 52);
}

/// The REST API's create runs `wp_allow_comment()` too, so the filter
/// reaches it, and a status it answers is stored.
#[tokio::test(flavor = "multi_thread")]
async fn pre_comment_approved_reaches_the_rest_create() {
    let answer = hyscribe_phpser::Value::String(b"spam".to_vec());
    let seen = std::sync::Arc::new(Approving(answer, Default::default()));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        let id = hyscribe_model::hooks::within(Some(dispatch), async {
            allow_and_insert_comment(write, context(), known(b"Via REST."), Commenter::default())
                .await
                .unwrap()
                .unwrap()
        })
        .await;
        assert_eq!(write.comment(id).await.unwrap().unwrap().approved, "spam");
    })
    .await;
}

/// Answers `preprocess_comment` with the data it was given, changed by
/// `edit`, and keeps what it was given.
struct Preprocessing(
    fn(hyscribe_phpser::Value) -> hyscribe_phpser::Value,
    std::sync::Mutex<Vec<hyscribe_phpser::Value>>,
);

impl hyscribe_model::hooks::Dispatch for Preprocessing {
    fn attached(&self, hook: &str) -> bool {
        hook == "preprocess_comment"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        _: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let mut seen = self.1.lock().unwrap_or_else(|e| e.into_inner());
        seen.push(value.clone());
        (self.0)(value)
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// The commenter's address is the request's whatever `preprocess_comment`
/// answers: a callback that gives back the data it was handed (which has
/// no `comment_author_IP` where its extension holds no `[comments]
/// client`), one that leaves the key out, and one that sets another
/// address, all leave the stored address as it was (PHP would take the
/// last one; HyScribe never does, with or without the grant).
#[tokio::test(flavor = "multi_thread")]
async fn preprocess_comment_never_changes_the_stored_address() {
    use hyscribe_phpser::{Key, Value};
    fn without(value: Value) -> Value {
        match value {
            Value::Array(mut data) => {
                data.retain(|(key, _)| *key != Key::String(b"comment_author_IP".to_vec()));
                Value::Array(data)
            }
            other => other,
        }
    }
    fn forged(value: Value) -> Value {
        match without(value) {
            Value::Array(mut data) => {
                let ip = Value::String(b"203.0.113.9".to_vec());
                data.push((Key::String(b"comment_author_IP".to_vec()), ip));
                Value::Array(data)
            }
            other => other,
        }
    }
    let given: [fn(Value) -> Value; 3] = [|value| value, without, forged];
    for answer in given {
        let seen = std::sync::Arc::new(Preprocessing(answer, Default::default()));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        rolled_back(async |write| {
            let comment = NewComment {
                author_ip: b"192.0.2.7".to_vec(),
                ..known(b"Its address stays.")
            };
            let id = hyscribe_model::hooks::within(Some(dispatch), async {
                submit(write, comment, Commenter::default()).await
            })
            .await
            .unwrap();
            let kept = write.comment(id).await.unwrap().unwrap();
            assert_eq!(kept.author_ip, b"192.0.2.7");
        })
        .await;
        let seen = seen.1.lock().unwrap_or_else(|e| e.into_inner());
        let ip = Value::String(b"192.0.2.7".to_vec());
        assert_eq!(seen[0].get_str("comment_author_IP"), Some(&ip));
    }
}

/// `status:hex( content ):hex( author )` of what a comment hook was handed.
fn told(status: &hyscribe_phpser::Value, data: &hyscribe_phpser::Value) -> String {
    use hyscribe_phpser::{Value, bin2hex, stripslashes};
    let text = |name: &str| {
        let text = data.get_str(name).map(Value::to_php_string);
        bin2hex(&stripslashes(&text.unwrap_or_default()))
    };
    let status = status.to_php_string();
    let status = String::from_utf8_lossy(&status);
    format!(
        "{status}:{}:{}",
        text("comment_content"),
        text("comment_author")
    )
}

/// Answers `pre_comment_approved` with a status, or what it was given, and
/// keeps what it and `comment_post` were told.
struct Telling(
    Option<hyscribe_phpser::Value>,
    std::sync::Mutex<[Vec<String>; 2]>,
);

impl hyscribe_model::hooks::Dispatch for Telling {
    fn attached(&self, hook: &str) -> bool {
        ["pre_comment_approved", "comment_post"].contains(&hook)
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        self.1.lock().unwrap()[0].push(told(&value, &args[0]));
        self.0.clone().unwrap_or(value)
    }

    fn action(&self, _: &str, args: &[hyscribe_phpser::Value]) {
        self.1.lock().unwrap()[1].push(told(&args[1], &args[2]));
    }
}

/// A comment the database refuses, for invalid UTF-8 or a text longer than
/// its column, is stripped, filtered and allowed once more, and what the
/// hooks are told and the row stored are PHP's
/// (`reference/pre-comment-approved/invalid.php`).
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_the_database_refuses_is_stripped_as_php_strips_it() {
    use hyscribe_phpser::{Value, bin2hex};
    let golden = include_str!("../../tests/golden/pre-comment-approved-invalid.tsv");
    let mut checked = 0;
    for line in golden.lines() {
        let row: Vec<&str> = line.split('\t').collect();
        let [case, fields, answer, outcome, stored, calls, said] = row[..] else {
            panic!("{line}");
        };
        let fields = hyscribe_phpser::json_decode(fields.as_bytes()).unwrap();
        let field = |name: &str, default: &str| match fields.get_str(name) {
            Some(Value::String(hex)) => hyscribe_testkit::unhex(&String::from_utf8_lossy(hex)),
            _ => default.into(),
        };
        let comment = NewComment {
            author: field("comment_author", "Ann"),
            author_email: field("comment_author_email", "ann@example.test"),
            author_url: field("comment_author_url", ""),
            content: field("comment_content", "A plain comment."),
            author_ip: b"192.0.2.7".to_vec(),
            agent: field("comment_agent", "Oracle"),
            ..submitted()
        };
        let seen = std::sync::Arc::new(Telling(
            match answer {
                "none" => None,
                "0" => Some(Value::Int(0)),
                answer => Some(Value::String(answer.into())),
            },
            Default::default(),
        ));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
        rolled_back(async |write| {
            if case == "content-duplicate" {
                let said = NewComment {
                    author: b"Ann".to_vec(),
                    author_email: b"ann@example.test".to_vec(),
                    content: b"Said already".to_vec(),
                    date: Some("2026-10-27 08:00:00".into()),
                    date_gmt: Some("2026-10-27 08:00:00".into()),
                    ..submitted()
                };
                insert(write, said).await;
            }
            if case == "content-disallowed" {
                let words = write.update_option("disallowed_keys", b"badword").await;
                words.unwrap();
            }
            let made = hyscribe_model::hooks::within(Some(dispatch), async {
                submit(write, comment, Commenter::default()).await
            })
            .await;
            let (ended, row) = match made {
                Ok(id) => {
                    let kept = write.comment(id).await.unwrap().unwrap();
                    let row = [
                        &kept.author[..],
                        &kept.author_email,
                        &kept.author_url,
                        &kept.content,
                        &kept.agent,
                        kept.approved.as_bytes(),
                    ];
                    ("id".to_string(), row.map(bin2hex).join("|"))
                }
                Err(Refused::Unsaved) => ("false".into(), String::new()),
                Err(refused) => (format!("error:{}", refused.code()), String::new()),
            };
            assert_eq!((&*ended, &*row), (outcome, stored), "{case} {answer}");
        })
        .await;
        let seen = seen.1.lock().unwrap();
        assert_eq!(seen[0].join(","), calls, "{case} {answer}");
        assert_eq!(seen[1].join(","), said, "{case} {answer}");
        checked += 1;
    }
    assert_eq!(checked, 63);
}

/// A comment `preprocess_comment` did not run to its end on is refused before
/// anything is written, and one its approval did not is held, but for the
/// spam and the trash another callback made it.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_that_was_not_checked_is_refused_or_held() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::unrun;

    let submitted = async |write: &mut Write<'_>, hook: &str, answer: Option<Value>| {
        let ann = NewComment {
            author_ip: b"192.0.2.7".to_vec(),
            ..known(b"A fair comment.")
        };
        let submitted = submit(write, ann, Commenter::default());
        within(Some(unrun(&[hook], answer)), submitted).await
    };
    rolled_back(async |write| {
        let before = write.comment_counts(1).await.unwrap();
        let refused = submitted(write, "preprocess_comment", None).await;
        assert_eq!(refused, Err(Refused::Unchecked));
        assert_eq!(Refused::Unchecked.code(), "comment_not_checked");
        assert_eq!(write.comment_counts(1).await.unwrap(), before);
    })
    .await;
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    for (hook, answer, stored) in [
        ("another_hook", None, "1"),
        ("pre_comment_approved", None, "0"),
        ("pre_comment_approved", Some(Value::Int(1)), "0"),
        ("pre_comment_approved", Some(text("spam")), "spam"),
        ("pre_comment_approved", Some(text("trash")), "trash"),
    ] {
        rolled_back(async |write| {
            let id = submitted(write, hook, answer).await.unwrap();
            let kept = write.comment(id).await.unwrap().unwrap();
            assert_eq!(kept.approved, stored, "{hook}");
        })
        .await;
    }
}

/// Each refusal's code is WordPress's.
#[test]
fn a_refusal_has_wordpress_s_code() {
    assert_eq!(Refused::Duplicate.code(), "comment_duplicate");
    assert_eq!(Refused::Flood.code(), "comment_flood");
    assert_eq!(Refused::Unsaved.code(), "comment_save_error");
}

#[derive(Default)]
struct Checks {
    answers: Vec<(&'static str, Value)>,
    seen: std::sync::Mutex<Vec<(String, Vec<Value>)>>,
    late: bool,
    fail: bool,
}

impl hyscribe_model::hooks::Dispatch for Checks {
    fn attached(&self, hook: &str) -> bool {
        self.answers.iter().any(|(name, _)| *name == hook)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.seen.lock().unwrap().push((hook.into(), args.to_vec()));
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let mut all = vec![value];
        all.extend_from_slice(args);
        self.action(hook, &all);
        let (_, answer) = self.answers.iter().find(|(name, _)| *name == hook).unwrap();
        answer.clone()
    }

    fn filter_between(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        (from, to): (i32, i32),
    ) -> Value {
        let priority = if self.late { 11 } else { 10 };
        if (from..=to).contains(&priority) {
            self.filter(hook, value, args)
        } else {
            value
        }
    }

    fn unrun(&self, hook: &str) -> u64 {
        let seen = self.seen.lock().unwrap();
        u64::from(self.fail && seen.iter().any(|(name, _)| name == hook))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn duplicate_hooks_precede_the_flood_check_and_keep_the_database_id_as_text() {
    use std::sync::Arc;

    rolled_back(async |write| {
        let id = insert(write, submitted()).await;
        let hooks = Arc::new(Checks {
            answers: vec![
                ("duplicate_comment_id", Value::Bool(true)),
                ("comment_duplicate_trigger", Value::Null),
                (
                    "comment_duplicate_message",
                    Value::String(b"Again".to_vec()),
                ),
                ("check_comment_flood", Value::Null),
            ],
            ..Checks::default()
        });
        let save = submit(write, submitted(), ADMIN);
        let refused = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
        assert_eq!(refused, Err(Refused::DuplicateMessage("Again".into())));
        let seen = hooks.seen.lock().unwrap();
        let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "duplicate_comment_id",
                "comment_duplicate_trigger",
                "comment_duplicate_message"
            ]
        );
        assert_eq!(seen[0].1[0], Value::String(id.to_string().into_bytes()));
        let data = &seen[0].1[1];
        assert_eq!(data.get_str("comment_author_email"), None);
        assert_eq!(data.get_str("comment_post_ID"), Some(&Value::Int(1)));
        assert!(data.get_str("comment_author_IP").is_some());
        assert_eq!(seen[1].1[0].get_str("comment_author_IP"), None);
        assert_eq!(seen[2].1, [Value::String(allow::DUPLICATE.into())]);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_flood_filters_run_around_the_throttle_and_only_take_booleans() {
    use std::sync::Arc;

    rolled_back(async |write| {
        let now = context().now;
        let date = |time| format_unix(MYSQL, time, Zone::Utc);
        let earlier = NewComment {
            date_gmt: Some(date(now - 14)),
            ..reader("1")
        };
        insert(write, earlier).await;
        for (index, (late, fail, inner, outer, triggered, refused)) in [
            (false, false, Value::Null, Value::Bool(false), true, true),
            (
                false,
                false,
                Value::Bool(false),
                Value::Bool(false),
                false,
                false,
            ),
            (
                false,
                false,
                Value::Bool(false),
                Value::Bool(true),
                false,
                true,
            ),
            (
                true,
                false,
                Value::Bool(true),
                Value::Bool(false),
                true,
                false,
            ),
            (true, false, Value::Int(0), Value::Int(0), true, true),
            (
                true,
                true,
                Value::Bool(false),
                Value::Bool(false),
                true,
                true,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let early = !late && outer == Value::Bool(true);
            let hooks = Arc::new(Checks {
                answers: vec![
                    ("duplicate_comment_id", Value::Int(0)),
                    ("check_comment_flood", Value::Null),
                    ("wp_is_comment_flood", outer),
                    ("comment_flood_filter", inner),
                    ("comment_flood_trigger", Value::Null),
                    ("comment_flood_message", Value::String(b"Wait".to_vec())),
                ],
                late,
                fail,
                ..Checks::default()
            });
            let comment = NewComment {
                date_gmt: Some(date(now)),
                content: format!("Comment {index}").into_bytes(),
                ..submitted()
            };
            let save = submit(write, comment, Commenter::default());
            let result = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
            if fail {
                assert_eq!(result, Err(Refused::Flood));
            } else if refused {
                assert_eq!(result, Err(Refused::FloodMessage("Wait".into())));
            } else {
                result.unwrap();
            }
            let seen = hooks.seen.lock().unwrap();
            let names: Vec<_> = seen.iter().map(|(name, _)| name.as_str()).collect();
            let mut expected = vec!["duplicate_comment_id", "check_comment_flood"];
            if !late {
                expected.push("wp_is_comment_flood");
            }
            if !early {
                expected.push("comment_flood_filter");
            }
            if triggered {
                expected.push("comment_flood_trigger");
            }
            if late {
                expected.push("wp_is_comment_flood");
            }
            if refused {
                expected.push("comment_flood_message");
            }
            assert_eq!(names, expected);
            assert_eq!(
                seen[1].1,
                [
                    Value::String(b"192.0.2.1".to_vec()),
                    Value::String(Vec::new()),
                    Value::String(date(now).into_bytes()),
                    Value::Bool(true)
                ]
            );
            let args = |hook: &str| &seen.iter().find(|(name, _)| name == hook).unwrap().1;
            let given = args("wp_is_comment_flood");
            assert_eq!(given[0], Value::Bool(late));
            assert_eq!(&given[1..], seen[1].1.as_slice());
            if !early {
                let times = args("comment_flood_filter");
                assert_eq!(times[0], Value::Bool(true));
                assert_eq!(times[2], Value::Int(now));
                if triggered {
                    assert_eq!(args("comment_flood_trigger"), &times[1..]);
                }
            }
        }
    })
    .await;
}

#[test]
fn a_duplicate_filter_answers_with_a_boolean_or_a_number() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let cases = [
        (Value::Bool(true), Some(true)),
        (Value::Bool(false), Some(false)),
        (Value::Int(7), Some(true)),
        (Value::Int(0), Some(false)),
        (text(""), Some(false)),
        (text("12"), Some(true)),
        (text("0"), Some(false)),
        (text("a"), None),
        (Value::String(vec![0xff]), None),
        (Value::Null, None),
    ];
    for (answer, decided) in cases {
        assert_eq!(allow::duplicate_id(&answer), decided, "{answer:?}");
    }
}

#[test]
fn a_public_comment_has_neither_email_nor_address() {
    let row = hyscribe_db::CommentFields {
        post_id: 3,
        author_email: b"a@b.test".to_vec(),
        author_ip: b"192.0.2.1".to_vec(),
        content: b"Hi".to_vec(),
        ..hyscribe_db::CommentFields::default()
    };
    let Value::Object { class, properties } = public_comment(9, &row) else {
        panic!()
    };
    assert_eq!(class, b"WP_Comment");
    let text = |text: &[u8]| Some(Value::String(text.to_vec()));
    let property = |name| hyscribe_phpser::lookup(&properties, name).cloned();
    assert_eq!(property("comment_ID"), text(b"9"));
    assert_eq!(property("comment_post_ID"), text(b"3"));
    assert_eq!(property("comment_content"), text(b"Hi"));
    assert_eq!(property("comment_author_email"), None);
    assert_eq!(property("comment_author_IP"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_note_or_a_reaction_is_stored_approved_under_its_type() {
    rolled_back(async |write| {
        for (reaction, kind) in [(false, "note"), (true, "reaction")] {
            let id = insert_note(write, context(), reader(""), false, reaction).await;
            let row = write.comment(id.unwrap()).await.unwrap().unwrap();
            assert_eq!(
                (row.comment_type.as_str(), row.approved.as_str()),
                (kind, "1")
            );
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_is_stored_and_asks_the_flood_filter_without_wp_error() {
    use std::sync::Arc;

    rolled_back(async |write| {
        let hooks = Arc::new(Checks {
            answers: vec![
                ("duplicate_comment_id", Value::Int(0)),
                ("check_comment_flood", Value::Null),
                ("wp_is_comment_flood", Value::Bool(false)),
            ],
            ..Checks::default()
        });
        let save = reply_comment(write, context(), submitted(), ADMIN);
        let id = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
        let row = write.comment(id.unwrap().unwrap()).await.unwrap().unwrap();
        assert_eq!(row.content, b"A new comment.");
        let seen = hooks.seen.lock().unwrap();
        let flood = seen.iter().find(|(name, _)| name == "wp_is_comment_flood");
        assert_eq!(flood.unwrap().1[4], Value::Bool(false));
        let check = seen.iter().find(|(name, _)| name == "check_comment_flood");
        assert_eq!(check.unwrap().1[3], Value::Bool(false));
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_rest_api_gives_the_duplicate_filter_its_own_data() {
    use std::sync::Arc;

    rolled_back(async |write| {
        let keys = |data: &Value| match data {
            Value::Array(entries) => entries
                .iter()
                .map(|(key, _)| String::from_utf8(key.to_php_string()).unwrap())
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        let date = Some("2026-01-02 03:04:05".to_string());
        let base = ["comment_content", "comment_post_ID", "comment_parent"];
        let more = ["comment_author_IP", "comment_agent"];
        let tail = ["comment_author", "comment_author_url"];
        for (user_id, date, middle) in [
            (0, None, vec!["comment_type", "comment_date_gmt"]),
            (
                2,
                date,
                vec![
                    "comment_date",
                    "comment_date_gmt",
                    "comment_type",
                    "user_id",
                ],
            ),
        ] {
            let hooks = Arc::new(Checks {
                answers: vec![("duplicate_comment_id", Value::Int(0))],
                ..Checks::default()
            });
            let comment = NewComment {
                user_id,
                date,
                date_gmt: Some("2026-01-02 03:04:05".into()),
                ..submitted()
            };
            let save = allow_and_insert_comment(write, context(), comment, ADMIN);
            let saved = hyscribe_model::hooks::within(Some(hooks.clone()), save).await;
            saved.unwrap().unwrap();
            let seen = hooks.seen.lock().unwrap();
            let expected: Vec<&str> = [&base[..], &more, &middle, &tail].concat();
            assert_eq!(keys(&seen[0].1[1]), expected);
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_duplicate_message_over_the_bound_leaves_the_default() {
    use std::sync::Arc;

    let most = hyscribe_model::form_errors::MOST_BYTES;
    rolled_back(async |write| {
        insert(write, submitted()).await;
        for (length, kept) in [(most, true), (most + 1, false)] {
            let message = "m".repeat(length);
            let hooks = Arc::new(Checks {
                answers: vec![(
                    "comment_duplicate_message",
                    Value::String(message.clone().into_bytes()),
                )],
                ..Checks::default()
            });
            let save = submit(write, submitted(), ADMIN);
            let refused = hyscribe_model::hooks::within(Some(hooks), save).await;
            let expected = if kept {
                Refused::DuplicateMessage(message)
            } else {
                Refused::Duplicate
            };
            assert_eq!(refused, Err(expected));
        }
    })
    .await;
}
