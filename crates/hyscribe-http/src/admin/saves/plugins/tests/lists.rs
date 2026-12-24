// SPDX-License-Identifier: AGPL-3.0-or-later

//! The list screens of the test extension's post types against PHP's
//! (`reference/admin-lists/golden.sh`): core's lists of its types, and the
//! columns, cells, actions, views and filters its hooks change.

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// Each screen of `extension-lists.tsv` in its state, as the administrator.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_lists_are_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    raw_sql(
        &config,
        include_str!("../../../../../../../reference/admin-lists/content.sql"),
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) =
        served(hyscribe_testkit::saves::name(), open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"1".to_vec());
    update_option(&mut write, "ext_catalog", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-lists.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [state, path, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut write = writer.begin().await.unwrap();
        match state {
            "plain" => delete_option(&mut write, "ext_hooks").await.map(drop),
            state => {
                let state = Value::String(state.as_bytes().to_vec());
                update_option(&mut write, "ext_hooks", &state, None)
                    .await
                    .map(drop)
            }
        }
        .unwrap();
        write.commit().await.unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{state} {path}");
        same(&compared(&php), &compared(&page_of(response).await), path);
        seen += 1;
    }
    assert_eq!(seen, 10);

    // The list still prints PHP's controls for actions hs-admin refuses.
    let nonce = session_nonce(&site, &cookies, "inlineeditnonce").await;
    let body = format!(
        "action=inline-save&screen=edit-ext_product&post_type=ext_product&post_ID=970&_inline_edit={nonce}"
    );
    let quick = posted(&site, "/hs-admin/admin-ajax", &cookies, body).await;
    assert_eq!(quick.status(), 501);
    let nonce = session_nonce(&site, &cookies, "bulk-posts").await;
    for action in [
        "action=edit&bulk_edit=Update",
        "action=trash",
        "action=untrash",
        "action=delete",
        "delete_all=Empty+Trash&post_status=trash",
    ] {
        let uri =
            format!("/hs-admin/edit?post_type=ext_product&{action}&post[]=970&_wpnonce={nonce}");
        assert_eq!(live(&site, &uri, &cookies).await.status(), 501, "{action}");
    }
    for action in ["trash", "untrash", "delete"] {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-post_970")).await;
        let uri = format!("/hs-admin/post?post=970&action={action}&_wpnonce={nonce}");
        assert_eq!(live(&site, &uri, &cookies).await.status(), 400, "{action}");
    }
    for (uri, status) in [
        ("/hs-admin/post?post=970&action=edit", 501),
        ("/hs-admin/post-new?post_type=ext_product", 500),
    ] {
        assert_eq!(live(&site, uri, &cookies).await.status(), status, "{uri}");
    }
    // A taxonomy's query variable, and `taxonomy` with `term`, filter the list.
    for (query, shown) in [
        ("ext_product_cat=shirts", true),
        ("taxonomy=ext_product_cat&term=shirts", true),
        ("ext_product_cat=summer", false),
        ("taxonomy=ext_product_cat&term=nothing", false),
        (
            "ext_product_cat=shirts&taxonomy=ext_product_tag&term=summer",
            true,
        ),
        (
            "ext_product_cat=shirts&taxonomy=ext_product_tag&term=shirts",
            false,
        ),
    ] {
        let uri = format!("/hs-admin/edit?post_type=ext_product&{query}");
        let response = live(&site, &uri, &cookies).await;
        assert_eq!(response.status(), 200, "{query}");
        let page = page_of(response).await;
        assert_eq!(page.contains("Blue Shirt"), shown, "{query}");
        assert!(!page.contains("Red Hat"), "{query}");
    }
    for query in [
        "ext_product_cat=shirts,summer",
        "ext_product_cat=a%2Fb",
        "ext_product_cat=%FF",
        "taxonomy=%FF",
    ] {
        let uri = format!("/hs-admin/edit?post_type=ext_product&{query}");
        assert_eq!(live(&site, &uri, &cookies).await.status(), 501, "{query}");
    }
    // An empty value or no term filters by nothing.
    for query in [
        "ext_product_cat=",
        "taxonomy=ext_product_cat",
        "taxonomy=ext_product_cat&term=",
    ] {
        let uri = format!("/hs-admin/edit?post_type=ext_product&{query}");
        let response = live(&site, &uri, &cookies).await;
        assert_eq!(response.status(), 200, "{query}");
        let page = page_of(response).await;
        assert!(page.contains("Blue Shirt"), "{query}");
        assert!(page.contains("Red Hat"), "{query}");
    }
    // Terms arguments that are not ported and name no taxonomy are not served.
    let uri = "/hs-admin/edit-tags?x=1";
    assert_eq!(live(&site, uri, &cookies).await.status(), 501);
    // Its per page option is saved as core's are, another type's is not.
    let nonce = session_nonce(&site, &cookies, "screen-options-nonce").await;
    for (name, status) in [("ext_product", 302), ("ext_other", 501)] {
        let body = format!(
            "wp_screen_options%5Boption%5D=edit_{name}_per_page&wp_screen_options%5Bvalue%5D=50&screenoptionnonce={nonce}"
        );
        let uri = format!("/hs-admin/edit?post_type={name}");
        let response = posted(&site, &uri, &cookies, body).await;
        assert_eq!(response.status(), status, "{name}");
    }
    // An author may edit their own product without edit_others_posts.
    crate::admin::media::tests::as_role(&config, "author").await;
    let uri = "/hs-admin/edit?post_type=ext_product";
    let page = page_of(live(&site, uri, &cookies).await).await;
    assert!(page.contains("post?post=970&amp;action=edit"));
    crate::admin::media::tests::as_role(&config, "administrator").await;
}
