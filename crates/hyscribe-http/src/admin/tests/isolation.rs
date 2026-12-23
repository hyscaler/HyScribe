// SPDX-License-Identifier: AGPL-3.0-or-later

//! The `Document-Isolation-Policy` header of WordPress 7.2 on the screens
//! that upload media in the browser, on `wordpress_saves`, as
//! `reference/isolation/golden.sh` recorded PHP's answers.

use sqlx::{Connection as _, Executor as _};

use super::list_search::{hs_uri, loaded};
use super::saves::tests::hs;
use super::*;

/// Sets the saved media library mode of user 1, or none.
async fn saved_mode(stored: &str) {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let mut sql = "DELETE FROM wp_usermeta WHERE meta_key = 'wp_media_library_mode'".to_string();
    if stored != "-" {
        sql.push_str(&format!(
            "; INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES (1, 'wp_media_library_mode', '{stored}')"
        ));
    }
    conn.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(sql)))
        .await
        .unwrap();
    hyscribe_db::cache::flush(&db);
}

/// The `User-Agent` of a recorded browser.
fn agent(browser: &str) -> &'static str {
    match browser {
        "chrome137" => {
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/137.0.0.0 Safari/537.36"
        }
        "chrome136" => {
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36"
        }
        "firefox" => "Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0",
        _ => "",
    }
}

/// The site editor and block editor rows HyScribe leaves to
/// PHP at least; a post it has not been asked to view is left to PHP too.
const UNPORTED: usize = 9;

/// `reference/isolation/scripts.py` over `body`: each opening script tag,
/// then the text of an inline script that sets the client-side media flags
/// or the upload pipeline's settings.
fn script_tags(body: &str) -> String {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some((_, found)) = rest.split_once("<script") {
        let Some((attributes, text)) = found.split_once('>') else {
            break;
        };
        out.push(format!("<script{attributes}>"));
        let (inline, after) = text.split_once("</script>").unwrap_or((text, ""));
        if [
            "__clientSideMediaProcessing",
            "__documentIsolationPolicy",
            "_wpMediaUploadPipelineSettings",
        ]
        .iter()
        .any(|name| inline.contains(name))
        {
            out.push(inline.to_string());
        }
        rest = after;
    }
    out.join("\n")
}

/// Each screen answers with the header where PHP does, and with the status
/// it does, for each browser, host, role and saved mode.
#[tokio::test(flavor = "multi_thread")]
async fn the_isolation_header_is_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let golden = include_str!("../../../tests/golden/isolation.tsv");
    let scripts = include_str!("../../../tests/golden/isolation-scripts.tsv");
    let (mut compared, mut unported, mut scripted) = (0, 0, 0);
    let mut failures = Vec::new();
    for role in [
        "administrator",
        "editor",
        "author",
        "contributor",
        "subscriber",
    ] {
        loaded(role).await;
        for line in golden.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f[1] != role {
                continue;
            }
            saved_mode(f[4]).await;
            let (site, cookies) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
            let uri = hs_uri(f[0]);
            let request = axum::http::Request::builder()
                .uri(&uri)
                .header(header::HOST, f[2])
                .header(header::USER_AGENT, agent(f[3]))
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .unwrap();
            let response = router(Arc::clone(&site)).oneshot(request).await.unwrap();
            // The site editor's own page is not rendered yet: HyScribe
            // answers 501 and PHP serves it, so there is no response to carry
            // the header.
            if response.status().as_u16() == 501 {
                assert!(
                    ["site-editor.php", "post.php", "post-new.php"]
                        .iter()
                        .any(|screen| f[0].starts_with(screen)),
                    "{role} {line}"
                );
                unported += 1;
                continue;
            }
            let ours = response
                .headers()
                .get("document-isolation-policy")
                .map_or("-", |value| value.to_str().unwrap());
            assert_eq!(ours, f[6], "{role} {line}");
            assert_eq!(
                response.status().as_u16().to_string(),
                f[5],
                "{role} {line}"
            );
            compared += 1;
            // The script tags of the pages that carry the upload pipeline.
            let wanted = scripts.lines().find(|row| {
                let g: Vec<&str> = row.split('\t').collect();
                g[..5] == f[..5]
            });
            if let (Some(row), 200) = (wanted, response.status().as_u16()) {
                let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .unwrap();
                let ours = script_tags(&String::from_utf8_lossy(&body));
                let php =
                    String::from_utf8(hyscribe_testkit::unhex(row.split('\t').nth(5).unwrap()))
                        .unwrap();
                scripted += 1;
                if ours != hs(&php) {
                    failures.push(format!("{role} {}: {}", f[0], diff(&hs(&php), &ours)));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(scripted > 20, "{scripted}");
    assert_eq!(compared + unported, golden.lines().count());
    assert!(unported >= UNPORTED, "{unported}");
}

/// The first lines two script lists differ at.
fn diff(php: &str, ours: &str) -> String {
    let (php, ours): (Vec<&str>, Vec<&str>) = (php.lines().collect(), ours.lines().collect());
    let at = php
        .iter()
        .zip(&ours)
        .position(|(a, b)| a != b)
        .unwrap_or(php.len().min(ours.len()));
    format!(
        "line {at}\n  php:  {:?}\n  ours: {:?}",
        php.get(at),
        ours.get(at)
    )
}

/// The block editor's screens are isolated for posts and pages only, however
/// the post is named: by id, or by `post_type` on the new post screen.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_isolates_posts_and_pages_only() {
    use hyscribe_admin::isolation::Screen;
    let site = oracle_site().await;
    let handle = Handle::current();
    let answers = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&site, handle, now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        [
            ("post", "post=1"),
            ("post", "post=2"),
            ("post", "post=999"),
            ("post", ""),
            ("post-new", ""),
            ("post-new", "post_type=page"),
            ("post-new", "post_type=attachment"),
            ("post-new", "post_type[]=page"),
        ]
        .map(|(screen, query)| {
            matches!(
                isolation_screen(&admin, screen, query),
                Some(Screen::Editor)
            )
        })
    })
    .await
    .unwrap();
    assert_eq!(answers, [true, true, false, false, true, true, false, true]);
}
