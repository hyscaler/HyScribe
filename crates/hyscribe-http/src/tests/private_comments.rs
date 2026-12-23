// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a visitor and the administrator see of comments while a plugin
//! keeps a comment type private, as PHP answers with the plugin's own
//! query filters (`reference/plugins/private-comments-golden.sh`).

use super::private_views::{execute, logged_in, site};
use super::{PINNED_NOW, answer_with, as_wordpress, fixture_config};
use crate::admin::tests::{SAVES, sha256};
use crate::router;
use std::sync::Arc;

/// What `reference/plugins/private-comments-marks.py` keeps of a page.
const MARKS: [(&str, &str); 9] = [
    (" id=\"comment-", "\""),
    (" id='comment-", "'"),
    (" id=\"li-comment-", "\""),
    ("<ul class='subsubsub'>", "</ul>"),
    ("<span class=\"displaying-num\">", "</span>"),
    ("<li class=\"comment-count\">", "</li>"),
    ("<span class=\"ab-label awaiting-mod", "</span>"),
    ("<span class=\"awaiting-mod", "</span></span>"),
    ("<span class=\"comment-count-", "</span>"),
];

/// The marks of `page`, one a line, as the golden keeps them.
fn marks(page: &str) -> String {
    let of = |(start, end): &(&str, &str)| {
        let found = page.split(start).skip(1);
        found
            .map(|rest| format!("{start}{}\n", rest.split(end).next().unwrap()))
            .collect::<String>()
    };
    MARKS.iter().map(of).collect()
}

/// Every request of `reference/plugins/private-comments.list` answers as
/// PHP does with a published and a held comment of a private type on the
/// first post: the lists, feeds, blocks, counts, screens and REST answers
/// leave them out, and a read by ID, the post's stored count and the posts
/// list's held count keep them.
#[tokio::test(flavor = "multi_thread")]
async fn a_private_comment_type_is_left_out_as_php_leaves_it_out() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let content = include_str!("../../../../reference/plugins/private-comments.sql");
    execute(&db, content).await;
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let site = site(&db, dir.path(), "").await;
    site.db.set_private_comment_types(&["ext_private".into()]);
    let admin = logged_in(&site, "admin").await;
    let ask = async |path: &str, cookie: &str, now: i64| {
        let answer = answer_with(router(Arc::clone(&site)), "GET", path, cookie);
        PINNED_NOW.scope(now, answer).await
    };
    let nonce = "/hs-admin/admin-ajax?action=rest-nonce";
    let hash = "comment_author_email_868d72495b7d63175cfbaed4ef4dd9ea";
    let held = format!("{hash}=held%40example.test");
    // PHP's answers, when recorded here, to show where ours differ.
    let raw = std::fs::read_to_string("../../target/pages/private-comments.tsv");
    let raw = raw.unwrap_or_default();
    let mut failures = Vec::new();
    let golden = include_str!("../../tests/golden/private-comments.tsv");
    for (at, line) in golden.lines().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [who, path, status, total, time, answer] = fields[..] else {
            panic!("{line}");
        };
        let path = String::from_utf8(hyscribe_testkit::unhex(path)).unwrap();
        let now = time.parse().unwrap();
        let cookie = match who {
            "admin" => admin.as_str(),
            "held" => held.as_str(),
            _ => "",
        };
        let mut asked = path.replace("/wp-admin/", "/hs-admin/");
        asked = asked.replace("/index.php", "/").replace(".php", "");
        if asked.contains("%nonce%") {
            let nonce = ask(nonce, cookie, now).await.body;
            asked = asked.replace("%nonce%", &nonce);
        }
        let reply = ask(&asked, cookie, now).await;
        let counted = reply.headers.get("x-wp-total");
        let counted = counted.map_or("", |v| v.to_str().unwrap());
        let page = as_wordpress(reply.body);
        let marked = who == "admin" && !path.contains("rest_route");
        let (ours, php) = if marked {
            let php = String::from_utf8(hyscribe_testkit::unhex(answer)).unwrap();
            let php = php.replace("/wp-admin/", "/hs-admin/").replace(".php", "");
            (marks(&page), php)
        } else {
            (sha256(&page), answer.to_string())
        };
        if (reply.status.as_str(), counted, &ours) != (status, total, &php) {
            let theirs = raw.lines().nth(at).and_then(|l| l.split('\t').nth(5));
            let theirs = theirs.map(|hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
            let differ = match theirs {
                Some(theirs) if !marked => super::first_difference(&theirs, &page),
                _ => super::first_difference(&php, &ours),
            };
            let status = reply.status;
            failures.push(format!("{who} {path}: {status} {counted} {differ}"));
        }
    }
    site.db.set_private_comment_types(&[]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 26);
}
