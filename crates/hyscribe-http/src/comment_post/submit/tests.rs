// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_config::Mode;
use hyscribe_db::Writer;
use hyscribe_testkit::fixture_database;
use sqlx::Connection as _;

use crate::admin::tests::logged_in;
use crate::comment_post::tests::{
    cases, comment_count, connect, last_comment, php, post, recorded,
};

/// A comment on a protected post is saved only with the `wp-postpass_`
/// cookie that opens it, and answers as PHP answered the same posts
/// (`password`, `password-cookie`, `password-wrong-cookie` and
/// `password-plain-cookie` of `reference/comment-post/cases.list`): a
/// refusal is an empty answer that writes nothing, a saved comment a redirect
/// to it.
#[tokio::test(flavor = "multi_thread")]
async fn a_protected_post_takes_a_comment_for_its_cookie_only() {
    let _turn = crate::admin::saves::tests::turn().await;
    let _writes = crate::admin::tests::COMMENT_ROWS.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in("wordpress", dir.path()).await;
    let writer = Writer::open(&fixture_database(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut failures = Vec::new();
    let names = [
        "password",
        "password-cookie",
        "password-wrong-cookie",
        "password-plain-cookie",
    ];
    let mut saved = 0;
    for case in cases().iter().filter(|case| names.contains(&case.name)) {
        let php = php(case.name);
        let mut conn = connect().await;
        let mut tx = conn.begin().await.unwrap();
        for query in case.setup.split("; ") {
            sqlx::query(query).execute(&mut *tx).await.unwrap();
        }
        let before = comment_count(&mut tx).await;
        let response = post((&*site, &writer), &mut tx, (case.body, case.cookie), None).await;
        let (id, hash) = last_comment(&mut tx).await;
        let ours = recorded(response, id, &hash).await;
        let written = comment_count(&mut tx).await - before;
        tx.rollback().await.unwrap();
        // Only a redirect is a saved comment.
        let wanted = i64::from(php.0 == 302);
        saved += wanted;
        if ours != php || written != wanted {
            failures.push(format!("{}: {:?} wrote {written}", case.name, ours.0));
        }
    }
    assert_eq!(saved, 1);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
