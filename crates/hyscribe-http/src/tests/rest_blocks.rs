// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block registry's routes and the editor with the test extension's
//! card: who may read a block type and preview a block.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use hyscribe_phpser::{Value, json_decode};
use tower::ServiceExt;

use super::private_views::{execute, logged_in, site};
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

async fn answered(site: &Arc<Site>, request: Request<Body>) -> (u16, String) {
    let reply = crate::live(Arc::clone(site))
        .oneshot(request)
        .await
        .unwrap();
    let status = reply.status().as_u16();
    let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
    (status, String::from_utf8(body.unwrap().to_vec()).unwrap())
}

/// The site over `db` with the test extension of `plugins` loaded.
async fn extended(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    plugins: &std::path::Path,
) -> Arc<Site> {
    let writer = hyscribe_db::Writer::open(db, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = Arc::into_inner(site(db, dir, "").await).unwrap();
    Arc::new(site.with_writer(writer).with_extensions(plugins, plugins))
}

#[tokio::test(flavor = "multi_thread")]
async fn registered_blocks_and_their_previews_follow_the_editors_permissions() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..super::fixture_config()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(&db, include_str!("../../../../reference/rest/users.sql")).await;
    let active = "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; UPDATE wp_posts SET post_author = 702 WHERE ID = 1;";
    execute(&db, active).await;
    let dir = tempfile::tempdir().unwrap();
    let plugins = dir.path().join("plugins");
    let plugin = crate::extensions::tests::install(&plugins);
    let ctx = include_str!("../../../../reference/plugins/hyscribe-test/blocks/ctx/block.json");
    let bare = r#"{"name":"hyscribe-test/static","title":"Static"}"#;
    for (folder, json) in [("ctx", ctx), ("static", bare)] {
        let at = plugin.join("blocks").join(folder);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("block.json"), json).unwrap();
    }
    let site = extended(&db, dir.path(), &plugins).await;
    for (who, id, allowed) in [
        ("admin", 1, 200),
        ("author", 702, 200),
        ("subscriber", 704, 403),
        ("visitor", 0, 401),
    ] {
        let auth = if id == 0 {
            None
        } else {
            let cookie = logged_in(&site, who).await;
            let nonce = nonce_of(&site, &cookie, id, "wp_rest").await;
            Some((cookie, nonce))
        };
        let ask = async |route: &str, expected: u16| {
            let path = format!("/?rest_route=/wp/v2/{route}");
            let mut request = Request::get(path.as_str());
            if let Some((cookie, nonce)) = &auth {
                request = request
                    .header(header::COOKIE, cookie)
                    .header("x-wp-nonce", nonce);
            }
            let (status, body) = answered(&site, request.body(Body::empty()).unwrap()).await;
            assert_eq!(status, expected, "{who} {path}: {body}");
            json_decode(body.as_bytes()).unwrap()
        };
        let all = ask("block-types&_fields=name", allowed).await;
        let ours = ask("block-types/hyscribe-test&_fields=name,is_dynamic", allowed).await;
        let card = ask("block-types/hyscribe-test/card", allowed).await;
        let preview = "block-renderer/hyscribe-test/card&context=edit";
        let plain = ask(preview, allowed).await;
        let post = ask(
            &format!("{preview}&post_id=1&attributes[label]=add"),
            allowed,
        )
        .await;
        // Who may ask comes before whether the block exists.
        let missing = if allowed == 200 { 404 } else { allowed };
        let none = ask("block-types/hyscribe-test/missing", missing).await;
        let absent = ask("block-renderer/hyscribe-test/missing&context=edit", missing).await;
        let expected = if allowed == 200 {
            ("rest_block_type_invalid", "block_invalid")
        } else {
            ("rest_block_type_cannot_view", "block_cannot_read")
        };
        assert_eq!(none.get_str("code"), Some(&text(expected.0)));
        assert_eq!(absent.get_str("code"), Some(&text(expected.1)));
        if allowed != 200 {
            for response in [all, ours, card] {
                let code = text("rest_block_type_cannot_view");
                assert_eq!(response.get_str("code"), Some(&code));
            }
            for response in [plain, post] {
                assert_eq!(response.get_str("code"), Some(&text("block_cannot_read")));
            }
            continue;
        }
        let names: Vec<_> = all.as_array().unwrap().iter().map(|(_, b)| b).collect();
        let count = names.len();
        assert_eq!(
            names[count - 2].get_str("name"),
            Some(&text("hyscribe-test/static"))
        );
        assert_eq!(
            names[count - 1].get_str("name"),
            Some(&text("hyscribe-test/card"))
        );
        let before = names[count - 3].get_str("name").unwrap().to_php_string();
        assert!(before.starts_with(b"core/"), "core's come first");
        let ours = ours.as_array().unwrap();
        assert_eq!(ours.len(), 2);
        assert_eq!(ours[1].1.get_str("name"), Some(&text("hyscribe-test/card")));
        assert_eq!(ours[1].1.get_str("is_dynamic"), Some(&Value::Bool(true)));
        assert_eq!(ours[0].1.get_str("is_dynamic"), Some(&Value::Bool(false)));
        assert_eq!(card.get_str("title"), Some(&text("Test card")));
        assert!(card.get_path(&["_links", "wp:render-block"]).is_some());
        let attrs = br#"{"label":{"type":"string","default":"plain"},"lock":{"type":"object"},"metadata":{"type":"object"},"className":{"type":"string"},"style":{"type":"object"}}"#;
        assert_eq!(card.get_str("attributes"), json_decode(attrs).as_ref());
        let rendered = |body: &Value| {
            String::from_utf8(body.get_str("rendered").unwrap().to_php_string()).unwrap()
        };
        assert!(rendered(&plain).contains("label=plain"), "{plain:?}");
        let with = rendered(&post);
        assert!(
            with.contains("label=add") && with.contains("postId=1"),
            "{with}"
        );
        for id in [0, -1] {
            assert_eq!(ask(&format!("{preview}&post_id={id}"), 200).await, plain);
        }
        let page = if who == "admin" { 200 } else { 403 };
        ask(&format!("{preview}&post_id=2"), page).await;
        ask(&format!("{preview}&post_id=999999"), 403).await;
        for (attr, code) in [
            ("unknown", "rest_additional_properties_forbidden"),
            ("label][0", "rest_invalid_type"),
        ] {
            let path = format!("{preview}&attributes[{attr}]=a");
            let error = ask(&path, 400).await;
            assert_eq!(error.get_str("code"), Some(&text("rest_invalid_param")));
            let detail = error.get_path(&["data", "details", "attributes", "code"]);
            assert_eq!(detail, Some(&text(code)), "{error:?}");
        }
        let path = "block-renderer/hyscribe-test/static&context=edit";
        let error = ask(path, 404).await;
        assert_eq!(error.get_str("code"), Some(&text("block_invalid")));
    }
    // The editor's definitions hold the card; with the extension
    // deactivated the same editor holds none of its blocks.
    let cookie = logged_in(&site, "admin").await;
    let editor = async |site: &Arc<Site>| {
        let request = Request::get("/hs-admin/post?post=1&action=edit")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        answered(site, request).await
    };
    let (status, page) = editor(&site).await;
    assert_eq!(status, 200);
    let card = r#""hyscribe-test/card":{"apiVersion":3,"title":"Test card""#;
    assert!(page.contains(card), "the editor lists the card");
    assert!(page.contains(r#""hyscribe-test/static":{"#));
    let off = "UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins';";
    execute(&db, off).await;
    let site = extended(&db, dir.path(), &plugins).await;
    let (status, page) = editor(&site).await;
    assert_eq!(status, 200);
    assert!(!page.contains("hyscribe-test/card"), "deactivated");
}
