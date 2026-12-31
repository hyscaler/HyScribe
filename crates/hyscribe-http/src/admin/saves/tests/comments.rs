// SPDX-License-Identifier: AGPL-3.0-or-later

//! The comments' moderation against the write oracle, and against the
//! answers `reference/admin-saves/golden.sh` recorded from PHP writing.

use hyscribe_admin::actions::action;

use super::super::comments::count_of;
use super::super::{Ajax, ajax_handler};
use super::*;

/// An ID no comment has (PHP's `HYSCRIBE_MISSING_ID`).
const MISSING: u64 = 1 << 40;

/// A request to the hs-admin screen `screen`, by user 1.
struct Request<'a> {
    screen: &'a str,
    get: String,
    post: String,
    now: i64,
}

impl Request<'_> {
    /// Its answer, `302<TAB>Location` for a redirect, as [`acted`].
    async fn saved(&self, writer: &Writer, admin: &Admin<'_>, conn: &mut Connection) -> String {
        self.send(writer, admin, conn).await.unwrap()
    }

    /// Its answer, or the error that stopped it, as [`acted`].
    async fn send(
        &self,
        writer: &Writer,
        admin: &Admin<'_>,
        conn: &mut Connection,
    ) -> Result<String, hyscribe_write::Error> {
        let (get, post) = (fields(&self.get), fields(&self.post));
        let uri = format!("/hs-admin/{}?{}", self.screen, self.get);
        let asked = Asked {
            now: self.now,
            form: None,
            ..asked(&uri, &get, &post)
        };
        let action = action(self.screen, &asked);
        if self.screen == "admin-ajax" {
            let handler = ajax_handler(&action).unwrap();
            return Ok(match acted(writer, conn, (handler, admin), &asked).await? {
                Ajax::Text(text) | Ajax::Xml(text) => text,
                // Its row is read once committed, outside the action.
                Ajax::CommentRow(_) => "row".into(),
                answer => panic!("{answer:?}"),
            });
        }
        let handler = handler(self.screen, &action).unwrap();
        match acted(writer, conn, (handler, admin), &asked).await? {
            Answer::Redirect(to) => Ok(format!("302\t{to}")),
            _ => panic!("{}", self.get),
        }
    }
}

fn request<'a>(screen: &'a str, get: &str, post: &str) -> Request<'a> {
    Request {
        screen,
        get: get.into(),
        post: post.into(),
        now: crate::now(),
    }
}

/// Each moderation's rows are PHP's: Spam and Empty Trash from the list,
/// Unapprove from `comment.php`, and the list's Ajax Unapprove and Trash.
#[tokio::test(flavor = "multi_thread")]
async fn moderations_write_php_s_rows() {
    // Comment writes take turns, or their gap locks deadlock.
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let spam = format!(
        "action=spam&delete_comments[]=1&delete_comments[]={MISSING}&_wp_http_referer=%2Fhs-admin%2Fedit-comments"
    );
    let empty = "action=-1&delete_all=Empty+Trash&comment_status=trash&pagegen_timestamp=2099-01-01+00%3A00%3A00";
    let cases = [
        ("admin-comments-spam", vec![("edit-comments", &*spam, "")]),
        (
            "admin-comments-empty-trash",
            vec![
                ("edit-comments", "action=trash&ids=1", ""),
                ("edit-comments", empty, ""),
            ],
        ),
        (
            "admin-comment-unapprove",
            vec![("comment", "action=unapprovecomment&c=1", "")],
        ),
        (
            "admin-comment-dim",
            vec![("admin-ajax", "", "action=dim-comment&id=1&new=unapproved")],
        ),
        (
            "admin-comment-ajax-trash",
            vec![("admin-ajax", "", "action=delete-comment&id=1&trash=1")],
        ),
        (
            "admin-comment-quick-edit",
            vec![(
                "admin-ajax",
                "",
                "action=edit-comment&comment_ID=1&comment_post_ID=1&newcomment_author=Ann&newcomment_author_email=ann%40example.test&newcomment_author_url=https%3A%2F%2Fexample.test&status=0&content=Edited+%3Cb%3Ereply%3C%2Fb%3E.&checkbox=1",
            )],
        ),
        (
            "admin-comment-edited",
            vec![(
                "comment",
                "",
                "action=editedcomment&comment_ID=1&comment_post_ID=1&newcomment_author=Ann+B&comment_status=spam&content=On+the+screen.&aa=2026&mm=02&jj=03&hh=04&mn=05&ss=06&hidden_aa=2025",
            )],
        ),
    ];
    for (golden, requests) in cases {
        let action = async |conn: &mut Connection, ()| {
            for (screen, get, post) in &requests {
                let request = request(screen, get, post);
                request.saved(&writer, &admin, conn).await;
            }
            Ok(())
        };
        let report = check_writes(&fixture_database(), golden, async |_| Ok(()), action).await;
        report.unwrap();
    }
}

/// The golden's `case`: its request, with PHP's time and nonce, and what
/// PHP answered under hs-admin's names, `302<TAB>Location` for a redirect.
fn golden_case(row: &str) -> (Request<'static>, String) {
    let [case, status, location, body] = row.split('\t').collect::<Vec<_>>()[..] else {
        panic!("{row}");
    };
    let [_, _, target, data, _, field] = case_row(CASES, case).unwrap()[..] else {
        panic!("{case}");
    };
    let body = String::from_utf8(unhex(body)).unwrap();
    let time = body.split("<time><![CDATA[").nth(1).unwrap_or(&body);
    let now = time.split(']').next().unwrap().parse().unwrap_or(0);
    // The nonce is in the Location PHP sends back to the request's URI.
    let nonce = location
        .split("_wpnonce=")
        .nth(1)
        .map_or("0", |n| n.get(..10).unwrap());
    let target = hs_admin_page(&format!("/wp-admin/{target}"));
    let (path, query) = target.split_once('?').unwrap_or((&target, ""));
    let screen = match path.trim_start_matches("/hs-admin/") {
        "admin-ajax" => "admin-ajax",
        "comment" => "comment",
        _ => "edit-comments",
    };
    let data = if data == "-" {
        String::new()
    } else {
        hs_admin_page(data)
    };
    let (get, post) = match data.as_str() {
        "" => (format!("{query}&{field}={nonce}"), String::new()),
        _ => (query.to_string(), format!("{data}&{field}={nonce}")),
    };
    let answer = match status {
        "302" => format!("302\t{}", hs_admin_page(location)),
        _ => body,
    };
    (
        Request {
            screen,
            get,
            post,
            now,
        },
        answer,
    )
}

/// Comment 1 moderated in turn, as `reference/admin-saves/golden.sh` had
/// PHP moderate it, each answered as PHP answered, the rows at the end
/// those Empty Trash leaves.
#[tokio::test(flavor = "multi_thread")]
async fn moderations_answer_as_php() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);

    let action = async |conn: &mut Connection, ()| {
        let rows = ANSWERS.lines().filter(|row| row.starts_with("moderate-"));
        for row in rows {
            let (request, php) = golden_case(row);
            let ours = request.saved(&writer, &admin, conn).await;
            assert_eq!(ours, php, "{row}");
        }
        Ok(())
    };
    let empty = "admin-comments-empty-trash";
    let report = check_writes(&fixture_database(), empty, async |_| Ok(()), action).await;
    report.unwrap();
}

/// A comment of a trashed post goes to the Trash through the list and
/// stays there: `post-trashed` is no status to restore, and
/// `wp_ajax_delete_comment()` answers `0`.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_trashed_comment_stays_in_the_trash() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        let comment = hyscribe_db::CommentFields {
            post_id: 1,
            author: b"A reader".to_vec(),
            date: "2026-11-01 00:00:00".into(),
            date_gmt: "2026-11-01 00:00:00".into(),
            content: b"A comment.".to_vec(),
            approved: "post-trashed".into(),
            comment_type: "comment".into(),
            ..hyscribe_db::CommentFields::default()
        };
        let id = write.insert_comment(&comment).await.unwrap();
        write.commit().await.unwrap();
        Ok::<_, String>(id)
    };
    let action = async |conn: &mut Connection, id: u64| {
        let trash = format!("action=delete-comment&id={id}&trash=1");
        request("admin-ajax", "", &trash)
            .saved(&writer, &admin, conn)
            .await;
        let untrash = format!("action=delete-comment&id={id}&untrash=1");
        let kept = request("admin-ajax", "", &untrash)
            .saved(&writer, &admin, conn)
            .await;
        assert_eq!(kept, "0");
        Ok(())
    };
    let golden = "admin-comment-ajax-untrash-kept";
    let report = check_writes(&fixture_database(), golden, setup, action).await;
    report.unwrap();
}

/// What PHP cannot go on with once it has written keeps nothing: an
/// array as the list's URL, or a page size `mt_rand()` refuses.
#[tokio::test(flavor = "multi_thread")]
async fn a_fatal_error_keeps_nothing() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let action = async |conn: &mut Connection, ()| {
        let trash = "action=delete-comment&id=1&trash=1";
        for more in ["_url[]=x", "_total=4&_per_page=-2&_page=1&_url=x"] {
            let fatal = request("admin-ajax", "", &format!("{trash}&{more}"));
            let answer = fatal.send(&writer, &admin, conn).await;
            assert!(matches!(answer, Err(hyscribe_write::Error::Unported(_))));
        }
        request("admin-ajax", "", trash)
            .saved(&writer, &admin, conn)
            .await;
        Ok(())
    };
    let golden = "admin-comment-ajax-trash";
    let report = check_writes(&fixture_database(), golden, async |_| Ok(()), action).await;
    report.unwrap();
}

/// `wp_count_comments()`'s counts by name, `None` for a view it lacks.
#[test]
fn the_list_s_views_are_counted() {
    let counts = [1, 2, 4, 8, 16];
    for (view, count) in [
        ("approved", Some(1)),
        ("moderated", Some(2)),
        ("spam", Some(4)),
        ("trash", Some(8)),
        ("post-trashed", Some(16)),
        ("all", Some(3)),
        ("total_comments", Some(7)),
        ("mine", None),
    ] {
        assert_eq!(count_of(&counts, view.as_bytes()), count, "{view}");
    }
}

/// A reply past what its checks read answers as `wp_ajax_replyto_comment()`
/// goes on: `-1` for a post gone or a held parent the user may not
/// approve, `1` for a post without a status, and a user gone is not logged
/// in. Nothing is kept.
#[tokio::test(flavor = "multi_thread")]
async fn replies_past_what_the_checks_read() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let mut write = writer.begin().await.unwrap();
    let held = hyscribe_db::CommentFields {
        post_id: 1,
        date: "2026-11-01 00:00:00".into(),
        date_gmt: "2026-11-01 00:00:00".into(),
        approved: "0".into(),
        comment_type: "comment".into(),
        ..hyscribe_db::CommentFields::default()
    };
    // Unseen by the site, which the user may not edit as far as it knows.
    let held = write.insert_comment(&held).await.unwrap();
    let mut statusless = write.post(2).await.unwrap().unwrap();
    statusless.status = String::new();
    write.update_post(2, &statusless).await.unwrap();
    for (query, user, answer) in [
        ("comment_post_ID=999999999&content=x".to_string(), 1, "-1"),
        (
            "comment_post_ID=1&content=x".to_string(),
            99,
            "Sorry, you must be logged in to reply to a comment.",
        ),
        ("comment_post_ID=2&content=x".to_string(), 1, "1"),
        (
            format!("comment_post_ID=1&comment_ID={held}&approve_parent=1&content=x"),
            1,
            "-1",
        ),
    ] {
        let post = fields(&query);
        let asked = Asked {
            user,
            form: None,
            ..asked("/hs-admin/admin-ajax", &[], &post)
        };
        let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
        assert!(
            matches!(replied, Ok(Ajax::Text(text)) if text == answer),
            "{query}"
        );
    }
    // A reply keeps the request's user agent and the type given.
    let post = fields("comment_post_ID=1&comment_ID=1&content=Typed&comment_type=trackback");
    let asked = Asked {
        ip: b"192.0.2.1",
        agent: b"An agent",
        form: None,
        ..asked("/hs-admin/admin-ajax", &[], &post)
    };
    let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
    assert!(matches!(replied, Ok(Ajax::CommentRow(_))));
    let id = write.post_comment_ids(1).await.unwrap()[0];
    let saved = write.comment(id).await.unwrap().unwrap();
    let kept = (saved.agent, saved.comment_type, saved.author_ip);
    assert_eq!(
        kept,
        (
            b"An agent".to_vec(),
            "trackback".into(),
            b"192.0.2.1".to_vec()
        )
    );
}

/// A reply of type `note`, `reaction` or anything but lowercase ASCII
/// letters, digits, `_` and `-` is refused with `-1` and writes nothing, as
/// `wp_ajax_replyto_comment()` dies (`reply-type-*` cases).
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_of_a_refused_type_is_refused() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let mut write = writer.begin().await.unwrap();
    let before = write.post_comment_ids(1).await.unwrap();
    for kind in [
        "note",
        "reaction",
        "Note",
        "REACTION",
        "a+b",
        "n%C3%B6te",
        "x%0Ay",
        "+",
        "",
    ] {
        let query = format!("comment_post_ID=1&comment_ID=1&content=x&comment_type={kind}");
        let post = fields(&query);
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
        assert!(
            matches!(replied, Ok(Ajax::Text(text)) if text == "-1"),
            "{kind}"
        );
    }
    assert_eq!(write.post_comment_ids(1).await.unwrap(), before);
    // A plain type is kept.
    let post = fields("comment_post_ID=1&comment_ID=1&content=x&comment_type=my_type-2");
    let asked = asked("/hs-admin/admin-ajax", &[], &post);
    let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
    assert!(matches!(replied, Ok(Ajax::CommentRow(_))));
}

/// A parent on another post is reset to 0, one on the post is kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_parent_on_another_post_is_reset() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let mut write = writer.begin().await.unwrap();
    let other = hyscribe_db::CommentFields {
        post_id: 2,
        date: "2026-11-01 00:00:00".into(),
        date_gmt: "2026-11-01 00:00:00".into(),
        approved: "1".into(),
        comment_type: "comment".into(),
        ..hyscribe_db::CommentFields::default()
    };
    let other = write.insert_comment(&other).await.unwrap();
    for (parent, kept) in [(other, 0), (1, 1)] {
        let query = format!("comment_post_ID=1&comment_ID={parent}&content=Reply{parent}");
        let post = fields(&query);
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
        assert!(matches!(replied, Ok(Ajax::CommentRow(_))), "{parent}");
        let id = write.post_comment_ids(1).await.unwrap()[0];
        let comment = write.comment(id).await.unwrap().unwrap();
        assert_eq!(comment.parent, kept, "{parent}");
    }
}

/// A reply `wp_new_comment()` cannot save, its browser's name no UTF-8, dies
/// with 1 as `wp_ajax_replyto_comment()` does when it finds no comment.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_that_is_not_saved_dies() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let mut write = writer.begin().await.unwrap();
    let post = fields("comment_post_ID=1&comment_ID=1&content=Reply");
    let asked = Asked {
        agent: b"Agent \xff",
        ..asked("/hs-admin/admin-ajax", &[], &post)
    };
    let replied = super::super::comments::reply(&mut write, &asked, &admin).await;
    assert!(matches!(replied, Err(Stop::Died(Ajax::Text(one))) if one == "1"));
    assert_eq!(write.post_comment_ids(1).await.unwrap(), [1]);
}

/// A reply that approves its held parent writes PHP's rows, each statement
/// failing in turn first.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_approves_its_held_parent() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let setup = async |conn: &mut Connection| {
        let mut write = writer.begin_on(conn).await.unwrap();
        hyscribe_write::comments::set_comment_status(&mut write, 1, "hold")
            .await
            .unwrap();
        write.commit().await.unwrap();
        Ok::<_, String>(())
    };
    let action = async |conn: &mut Connection, ()| {
        let query = "action=replyto-comment&comment_ID=1&comment_post_ID=1&approve_parent=1&content=+A+%3Cb%3Ereply%3C%2Fb%3E+%3Cscript%3Ex%3C%2Fscript%3E.+";
        request("admin-ajax", "", query)
            .saved(&writer, &admin, conn)
            .await;
        Ok(())
    };
    let report = check_writes(&fixture_database(), "admin-comment-reply", setup, action).await;
    report.unwrap();
}

/// With `DISALLOW_UNFILTERED_HTML` false, a reply is saved unfiltered only
/// with the form's `unfiltered-html-comment` nonce, else through
/// `wp_filter_kses`, as `wp_ajax_replyto_comment()` sets the filters.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_is_unfiltered_with_its_nonce() {
    use super::unfiltered::{NONCE, Unfiltered};
    let _turn = turn().await;
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let site = Unfiltered {
        authors: false,
        denied: &[],
    };
    for (nonce, saved) in [
        (NONCE, "<script>x</script> <b>y</b>"),
        ("9876543210", " <b>y</b>"),
    ] {
        let query = format!(
            "comment_post_ID=1&comment_ID=1&content=%3Cscript%3Ex%3C%2Fscript%3E+%3Cb%3Ey%3C%2Fb%3E+{nonce}&_wp_unfiltered_html_comment={nonce}"
        );
        let post = fields(&query);
        let asked = asked("/hs-admin/admin-ajax", &[], &post);
        let replied = super::super::comments::reply(&mut write, &asked, &site).await;
        assert!(matches!(replied, Ok(Ajax::CommentRow(_))), "{nonce}");
        let id = write.post_comment_ids(1).await.unwrap()[0];
        let comment = write.comment(id).await.unwrap().unwrap();
        assert_eq!(comment.content, format!("{saved} {nonce}").into_bytes());
    }
}

/// On a site whose `.env` sets `DISALLOW_UNFILTERED_HTML=false`, user 1, an
/// administrator, replies unfiltered with the nonce the site creates and
/// keeps an edit of their own comment unfiltered; a visitor's comment is
/// still filtered.
#[tokio::test(flavor = "multi_thread")]
async fn administrators_post_unfiltered_html_when_the_site_allows_it() {
    let _turn = turn().await;
    let writer = writer().await;
    let open = hyscribe_config::Constants {
        disallow_unfiltered_html: false,
        ..hyscribe_config::Constants::default()
    };
    let site = std::sync::Arc::try_unwrap(oracle_site().await)
        .ok()
        .unwrap()
        .with_constants(open)
        // A nonce salt, so the nonce is not empty.
        .with_salts(vec![
            ("NONCE_KEY", hyscribe_config::Secret::new("key")),
            ("NONCE_SALT", hyscribe_config::Secret::new("salt")),
        ]);
    let reads = LoginReads::new(&site, Handle::current(), crate::now());
    let admin = admin(&site, &reads);
    // The session's nonce, as the reply form prints it.
    let nonce = read(|| hyscribe_admin::login::Site::nonce(&reads, "unfiltered-html-comment"));
    assert!(!nonce.is_empty());
    let mut write = writer.begin().await.unwrap();
    let markup = "%3Cscript%3Ex%3C%2Fscript%3E";
    let query = format!(
        "comment_post_ID=1&comment_ID=1&content={markup}&_wp_unfiltered_html_comment={nonce}"
    );
    let post = fields(&query);
    const AJAX: &str = "/hs-admin/admin-ajax";
    let replied = super::super::comments::reply(&mut write, &asked(AJAX, &[], &post), &admin).await;
    assert!(matches!(replied, Ok(Ajax::CommentRow(_))));
    let reply = write.post_comment_ids(1).await.unwrap()[0];
    let saved = write.comment(reply).await.unwrap().unwrap().content;
    assert_eq!(saved, b"<script>x</script>");
    // The reply is user 1's; comment 1 is a visitor's.
    for (id, content) in [(reply, "<script>x</script>"), (1, "")] {
        let post = fields(&format!("comment_ID={id}&content={markup}&checkbox=1"));
        let edited =
            super::super::comments::quick_edit(&mut write, &asked(AJAX, &[], &post), &admin).await;
        assert!(matches!(edited, Ok(Ajax::CommentRow(_))), "{id}");
        let saved = write.comment(id).await.unwrap().unwrap().content;
        assert_eq!(saved, content.as_bytes(), "{id}");
    }
}

/// Approving through the row's link in a new tab, which sends no
/// `Referer`, goes back to the post's comments, as `comment.php` does
/// (`moderate-approve-bare` in `reference/admin-saves/cases.list`), not
/// to the Posts list.
#[tokio::test(flavor = "multi_thread")]
async fn approving_without_a_referer_returns_to_the_posts_comments() {
    use crate::admin::tests::{SAVES, logged_in, send, session_nonce};
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let site = std::sync::Arc::new(
        std::sync::Arc::into_inner(site)
            .unwrap()
            .with_writer(writer),
    );
    let nonce = session_nonce(&site, &cookies, "approve-comment_1").await;
    let uri = format!("/hs-admin/comment?action=approvecomment&c=1&_wpnonce={nonce}");
    let response = send(&site, "GET", &uri, &cookies, None).await;
    assert_eq!(response.status(), 302);
    let location = response
        .headers()
        .get("location")
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(
        location,
        "http://127.0.0.1:8081/hs-admin/edit-comments?p=1&approved=1"
    );
}

/// Approval from the list or Ajax mails another user's post author once,
/// the edit screen's nobody. A note asks `wp_notes_notify`, on by default,
/// not `comments_notify`.
#[tokio::test(flavor = "multi_thread")]
async fn approving_a_comment_mails_the_author_once() {
    let saves = Scratch::load().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let mut admin = admin(&site, &reads);
    let recorder = std::sync::Arc::new(crate::mail::tests::Recorder::default());
    let (mailer, _) = hyscribe_mail::Mailer::new(
        &hyscribe_config::Mail::default(),
        SITE.as_bytes(),
        recorder.clone(),
    );
    admin.outbox = crate::mail::Outbox::new(std::sync::Arc::new(mailer));
    let author = saves.user("writer").await;
    let mut write = saves.writer.begin().await.unwrap();
    let mut post = write.post(1).await.unwrap().unwrap();
    post.author = author;
    write.update_post(1, &post).await.unwrap();
    write.commit().await.unwrap();
    let hold = handler("comment", b"unapprovecomment").unwrap();
    let list = handler("edit-comments", b"approve").unwrap();
    let dim = ajax_handler(b"dim-comment").unwrap();
    let edit = handler("comment", b"editedcomment").unwrap();
    for action in ["list", "ajax", "edit", "off", "note", "note-off"] {
        saves
            .run((hold, &admin), ("action=unapprovecomment&c=1", ""))
            .await;
        assert!(recorder.taken().is_empty());
        let mut write = saves.writer.begin().await.unwrap();
        let off = match action {
            "off" => Some("comments_notify"),
            "note-off" => Some("wp_notes_notify"),
            _ => None,
        };
        if let Some(name) = off {
            hyscribe_write::options::update_option(&mut write, name, &Value::Int(0), None)
                .await
                .unwrap();
        }
        if action == "note" {
            hyscribe_write::options::delete_option(&mut write, "wp_notes_notify")
                .await
                .unwrap();
            let mut note = write.comment(1).await.unwrap().unwrap();
            note.comment_type = "note".into();
            write.update_comment(1, &note).await.unwrap();
        }
        write.commit().await.unwrap();
        for _ in 0..2 {
            match action {
                "ajax" => {
                    saves
                        .run((dim, &admin), ("", "action=dim-comment&id=1&new=approved"))
                        .await;
                }
                "edit" => {
                    let data = "action=editedcomment&comment_ID=1&comment_post_ID=1&comment_status=1&content=Edited";
                    saves.run((edit, &admin), ("", data)).await;
                }
                _ => {
                    saves
                        .run((list, &admin), ("action=approve&ids=1", ""))
                        .await;
                }
            }
        }
        let mails = recorder.taken();
        let sent = !matches!(action, "edit" | "off" | "note-off");
        assert_eq!(mails.len(), usize::from(sent), "{action}");
        for mail in mails {
            assert_eq!(mail.to, b"writer@example.test");
        }
    }
}

/// A moderation shows to the next read of the comment.
#[tokio::test(flavor = "multi_thread")]
async fn a_moderation_shows_to_the_next_read() {
    let saves = Scratch::load().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let approved = async || saves.db.comment_approved(1).await.unwrap();
    let handler = handler("comment", b"unapprovecomment").unwrap();
    let unapprove = saves.run((handler, &admin), ("action=unapprovecomment&c=1", ""));
    let (was, now) = hyscribe_testkit::cache::through(&saves.db, approved, unapprove).await;
    assert_eq!((was.as_deref(), now.as_deref()), (Some("1"), Some("0")));
}

struct ReplyChecks;

impl hyscribe_model::hooks::Dispatch for ReplyChecks {
    fn attached(&self, hook: &str) -> bool {
        matches!(
            hook,
            "wp_is_comment_flood" | "comment_flood_message" | "allow_empty_comment"
        )
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        match hook {
            "wp_is_comment_flood" => {
                assert_eq!(value, Value::Bool(false));
                assert_eq!(args.len(), 4);
                assert_eq!(args[1], Value::String(Vec::new()));
                assert_eq!(args[3], Value::Bool(false));
                Value::Bool(true)
            }
            "comment_flood_message" => {
                assert!(args.is_empty());
                Value::String(b"<script>no</script><strong>Wait</strong>".to_vec())
            }
            _ => unreachable!(),
        }
    }

    fn action(&self, _: &str, _: &[Value]) {
        unreachable!()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reply_passes_false_for_wp_error_and_filters_the_refusal() {
    let _turn = turn().await;
    let writer = writer().await;
    let site = oracle_site().await;
    let reads = LoginReads::new(&site, Handle::current(), 0);
    let admin = admin(&site, &reads);
    let mut write = writer.begin().await.unwrap();
    let post = fields("comment_post_ID=1&comment_ID=1&content=Reply");
    let asked = asked("/hs-admin/admin-ajax", &[], &post);
    let reply = super::super::comments::reply(&mut write, &asked, &admin);
    let result = hyscribe_model::hooks::within(Some(std::sync::Arc::new(ReplyChecks)), reply).await;
    let Err(Stop::Died(Ajax::Text(message))) = result else {
        panic!()
    };
    assert_eq!(message, "<strong>Wait</strong>");
    assert_eq!(write.post_comment_ids(1).await.unwrap(), [1]);
}
