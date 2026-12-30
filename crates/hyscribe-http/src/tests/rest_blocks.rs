// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block registry and previews with the test plugin's card and asset block.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, header};
use hyscribe_phpser::{Value, json_decode};

use super::discussion::{answered, extended, stored};
use super::private_views::{execute, logged_in};
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of};

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

#[tokio::test(flavor = "multi_thread")]
async fn registered_blocks_and_their_previews_follow_the_editors_permissions() {
    let _saves = SAVES.lock().await;
    let db = stored("blocks", "-").await;
    execute(&db, include_str!("../../../../reference/rest/users.sql")).await;
    execute(&db, "UPDATE wp_posts SET post_author = 702 WHERE ID = 1").await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    for (folder, json) in [
        (
            "ctx",
            include_str!("../../../../reference/plugins/hyscribe-test/blocks/ctx/block.json"),
        ),
        (
            "assets",
            include_str!("../../../../reference/plugins/hyscribe-test/blocks/assets/block.json"),
        ),
        ("static", "not JSON"),
    ] {
        let at = plugin.join("blocks").join(folder);
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("block.json"), json).unwrap();
    }
    let site = Arc::new(extended(&db, dir.path()).await);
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
        let (unknown_type, unknown_block) = if allowed == 200 {
            (404, 404)
        } else {
            (allowed, allowed)
        };
        let missing = ask("block-types/hyscribe-test/missing", unknown_type).await;
        let absent = ask(
            "block-renderer/hyscribe-test/missing&context=edit",
            unknown_block,
        )
        .await;
        let expected = if allowed == 200 {
            ("rest_block_type_invalid", "block_invalid")
        } else {
            ("rest_block_type_cannot_view", "block_cannot_read")
        };
        assert_eq!(missing.get_str("code"), Some(&text(expected.0)));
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
        let names: Vec<_> = all
            .as_array()
            .unwrap()
            .iter()
            .rev()
            .take(3)
            .map(|(_, item)| item.get_str("name").unwrap().clone())
            .collect();
        assert_eq!(
            names,
            [
                "hyscribe-test/assets",
                "hyscribe-test/card",
                "core/post-comments"
            ]
            .map(text)
        );
        let pair = br#"[{"is_dynamic":true,"name":"hyscribe-test/card"},{"is_dynamic":false,"name":"hyscribe-test/assets"}]"#;
        assert_eq!(ours, json_decode(pair).unwrap());
        assert_eq!(card.get_str("title"), Some(&text("Test card")));
        assert_eq!(card.get_str("supports"), Some(&Value::Array(Vec::new())));
        assert!(card.get_path(&["_links", "wp:render-block"]).is_some());
        let attrs = br#"{"label":{"type":"string","default":"plain"},"lock":{"type":"object"},"metadata":{"type":"object"},"className":{"type":"string"},"style":{"type":"object"}}"#;
        assert_eq!(card.get_str("attributes"), json_decode(attrs).as_ref());
        let assets = ask("block-types/hyscribe-test/assets", 200).await;
        assert_eq!(assets.get_str("is_dynamic"), Some(&Value::Bool(false)));
        let first = text("hyscribe-test-assets-style");
        assert_eq!(assets.get_str("style"), Some(&first));
        assert_eq!(assets.get_path(&["style_handles", "0"]), Some(&first));
        assert_eq!(
            assets.get_path(&["style_handles", "1"]),
            Some(&text("hyscribe-test-assets-style-2"))
        );
        let rendered = |body: &Value| {
            String::from_utf8(body.get_str("rendered").unwrap().to_php_string()).unwrap()
        };
        assert_eq!(
            rendered(&plain),
            r#"<i class="ext-bc">name=hyscribe-test/card;label=plain;postId=null;postType=null;queryId=null;perPage=null;scope=null;filtered=yes;extra=null;undecl=null;keys=1;inner=0;loop=false;id=false</i>"#
        );
        assert_eq!(
            rendered(&post),
            r#"<i class="ext-bc">name=hyscribe-test/card;label=add;postId=1;postType=post;queryId=null;perPage=null;scope=null;filtered=yes;extra=added;undecl=null;keys=4;inner=0;loop=false;id=1</i>"#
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
            assert_eq!(detail, Some(&text(code)));
        }
        for name in ["assets", "unknown"] {
            let path = format!("block-renderer/hyscribe-test/{name}&context=edit");
            let error = ask(&path, 404).await;
            assert_eq!(error.get_str("code"), Some(&text("block_invalid")));
        }
    }
    // The editor's definitions hold them; once the extension is
    // deactivated the same editor holds none of its blocks.
    let cookie = logged_in(&site, "admin").await;
    let editor = async |site: &Arc<Site>| {
        let request = Request::get("/hs-admin/post?post=1&action=edit")
            .header(header::COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        let (status, page) = answered(site, request).await;
        assert_eq!(status, 200);
        page
    };
    let page = editor(&site).await;
    let card = r#""hyscribe-test/card":{"apiVersion":3,"title":"Test card""#;
    assert!(page.contains(card), "the editor lists the card");
    assert!(page.contains(r#""hyscribe-test/assets":{"#));
    let off = "UPDATE wp_options SET option_value = 'a:0:{}' WHERE option_name = 'active_plugins'";
    execute(&db, off).await;
    let site = Arc::new(extended(&db, dir.path()).await);
    let page = editor(&site).await;
    assert!(!page.contains("hyscribe-test/card"), "deactivated");
}
