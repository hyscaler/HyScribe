// SPDX-License-Identifier: AGPL-3.0-or-later

//! The term screens of the test extension's taxonomies against PHP's
//! (`reference/admin-terms/golden.sh`): their labels, capabilities,
//! hierarchy and menus, listed, searched and edited, for each role.

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};
use axum::http::header::LOCATION;

/// Attaching `ext_label` to posts requires the post type grant that the
/// other guest tests deliberately leave out.
async fn term_site(
    writer: Option<Writer>,
    dir: &Path,
) -> (Arc<crate::Site>, String, tempfile::TempDir) {
    // The extension owns `post` here, so it is no other type to copy.
    let manifest = MANIFEST.replacen("post_types = [", r#"post_types = ["post", "#, 1);
    let manifest = manifest.replacen(r#"other_posts = ["post", "#, "other_posts = [", 1);
    let manifest = manifest.replacen(r#"change_posts = ["post", "#, "change_posts = [", 1);
    served_with(hyscribe_testkit::saves::name(), writer, dir, &manifest).await
}

/// User 1 as `role`, as `reference/admin-menu/as-role.php` makes them.
fn as_role(role: &str) -> String {
    format!(
        "UPDATE wp_usermeta SET meta_value = 'a:1:{{s:{}:\"{role}\";b:1;}}' WHERE user_id = 1 AND meta_key = 'wp_capabilities'",
        role.len()
    )
}

/// The path and query of `location`, from the screen it names.
fn screen_of(location: &str) -> String {
    let at = location
        .find("/hs-admin/")
        .or_else(|| location.find("/wp-admin/"));
    location
        .get(at.unwrap_or_default()..)
        .unwrap()
        .replace("/wp-admin/", "/hs-admin/")
        .replace(".php", "")
}

/// Each screen of `extension-terms.tsv` as its role.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_term_screens_are_php_s() {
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
        include_str!("../../../../../../../reference/admin-terms/content.sql"),
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) = term_site(open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"1".to_vec());
    for option in ["ext_catalog", "ext_term_screens"] {
        update_option(&mut write, option, &on, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let golden = std::fs::read_to_string("tests/golden/extension-terms.tsv").unwrap();
    let mut seen = 0;
    for line in golden.lines() {
        let [role, path, status, location, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        raw_sql(&config, &as_role(role)).await;
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{role} {path}");
        if !location.is_empty() {
            let ours = response.headers()[LOCATION].to_str().unwrap().to_string();
            assert_eq!(screen_of(&ours), screen_of(location), "{role} {path}");
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        same(
            &compared(&php),
            &compared(&page_of(response).await),
            &format!("{role} {path}"),
        );
        seen += 1;
    }
    assert_eq!(seen, golden.lines().count());
    assert!(seen > 25);
}

/// Authors can manage brands, editors can also edit them, and only
/// administrators can delete them. A bad nonce stops even an administrator.
#[tokio::test(flavor = "multi_thread")]
async fn brand_saves_check_the_nonce_and_the_taxonomy_capability() {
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
        include_str!("../../../../../../../reference/admin-terms/content.sql"),
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, _plugins) = term_site(open().await, dir.path()).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"1".to_vec());
    for option in ["ext_catalog", "ext_term_screens"] {
        update_option(&mut write, option, &on, None).await.unwrap();
    }
    write.commit().await.unwrap();
    let set_role = async |role: &str| {
        let mut write = writer.begin().await.unwrap();
        let caps = Value::Array(vec![(Key::String(role.into()), Value::Bool(true))]);
        update_metadata(
            &mut write,
            Meta::User,
            1,
            "wp_capabilities",
            &caps,
            &Value::Null,
        )
        .await
        .unwrap();
        write.commit().await.unwrap();
    };
    let hidden = live(&site, "/hs-admin/edit-tags?taxonomy=ext_hidden", &cookies).await;
    assert_eq!(hidden.status(), 500);
    assert!(
        page_of(hidden)
            .await
            .contains("not allowed to edit terms in this taxonomy")
    );
    let private = live(
        &site,
        "/hs-admin/term?taxonomy=ext_private&tag_ID=997&post_type=ext_product",
        &cookies,
    )
    .await;
    assert_eq!(private.status(), 200);
    assert!(!page_of(private).await.contains("id='wp-admin-bar-view'"));
    let labels = live(&site, "/hs-admin/edit-tags?taxonomy=ext_label", &cookies).await;
    assert_eq!(labels.status(), 200);
    let page = page_of(labels).await;
    assert!(page.contains("Notes") && page.contains("Parent Category"));
    assert!(page.contains("Assign a parent term to create a hierarchy."));
    let brands = "/hs-admin/edit-tags?taxonomy=ext_brand&post_type=ext_product";
    for (role, edit, delete) in [
        ("author", false, false),
        ("editor", true, false),
        ("administrator", true, true),
    ] {
        set_role(role).await;
        let response = live(&site, brands, &cookies).await;
        assert_eq!(response.status(), 200, "{role}");
        let page = page_of(response).await;
        assert!(page.contains("Brands") && page.contains("Zenith"));
        assert!(page.contains("edit-tags?taxonomy=ext_brand&amp;post_type=ext_gadget"));
        assert_eq!(
            page.contains("edit-tags?taxonomy=ext_product_cat&amp;post_type=ext_product"),
            role != "author"
        );
        assert_eq!(page.contains(r#"id="addtag""#), edit, "{role}");
        assert_eq!(page.contains(r#"id="inline-edit""#), edit, "{role}");
        assert_eq!(page.contains("Update brand"), edit, "{role}");
        assert_eq!(page.contains("bulk-action-selector-top"), delete, "{role}");
        assert_eq!(page.contains(r#"id="cb-select-995""#), delete, "{role}");
        assert!(!page.contains("tag to category converter"));
    }
    let list = "/hs-admin/edit-tags";
    let ajax = "/hs-admin/admin-ajax";
    let add = "action=add-tag&screen=edit-ext_brand&tag-name=New+brand";
    let quick = "action=inline-save-tax&tax_ID=995&name=Bright&slug=bright&description=Ignored";
    let before = site.db.taxonomy_terms("ext_brand").await.unwrap();
    assert_eq!(before.len(), 2);
    for (uri, fields, key, action, role, denial) in [
        (
            list,
            add,
            "_wpnonce_add-tag",
            "add-tag",
            "author",
            "create terms in this taxonomy",
        ),
        (ajax, add, "_wpnonce_add-tag", "add-tag", "author", "-1"),
        (
            list,
            "action=editedtag&tag_ID=995&name=Changed",
            "_wpnonce",
            "update-tag_995",
            "author",
            "edit this item",
        ),
        (
            ajax,
            quick,
            "_inline_edit",
            "taxinlineeditnonce",
            "author",
            "-1",
        ),
        (
            list,
            "action=delete&tag_ID=995",
            "_wpnonce",
            "delete-tag_995",
            "editor",
            "delete this item",
        ),
        (
            ajax,
            "action=delete-tag&tag_ID=995",
            "_ajax_nonce",
            "delete-tag_995",
            "editor",
            "-1",
        ),
        (
            list,
            "action=delete&delete_tags[]=994&delete_tags[]=995",
            "_wpnonce",
            "bulk-tags",
            "editor",
            "delete these items",
        ),
    ] {
        let valid = session_nonce(&site, &cookies, action).await;
        for (user, nonce) in [("administrator", "wrong"), (role, valid.as_str())] {
            set_role(user).await;
            let body = format!("taxonomy=ext_brand&{fields}&{key}={nonce}");
            let response = posted(&site, uri, &cookies, body).await;
            let denied = user == role;
            let status = if denied && uri == ajax { 200 } else { 403 };
            assert_eq!(response.status(), status, "{uri} {fields} {user}");
            let page = page_of(response).await;
            if uri == ajax {
                assert_eq!(page, "-1", "{fields} {user}");
            } else {
                let reason = if denied {
                    denial
                } else {
                    "The link you followed has expired."
                };
                assert!(page.contains(reason), "{fields} {user}: {page}");
            }
            assert_eq!(site.db.taxonomy_terms("ext_brand").await.unwrap(), before);
        }
    }

    set_role("editor").await;
    let nonce = session_nonce(&site, &cookies, "taxinlineeditnonce").await;
    let body = format!("taxonomy=ext_brand&post_type=ext_gadget&{quick}&_inline_edit={nonce}");
    let response = posted(&site, ajax, &cookies, body).await;
    assert_eq!(response.status(), 200);
    let row = page_of(response).await;
    assert!(
        row.starts_with(r#"<tr id="tag-995" class="level-0">"#),
        "{row}"
    );
    assert!(row.contains(r#"<div class="name">Bright</div>"#));
    assert!(row.contains(r#"<div class="slug">bright</div>"#));
    assert!(row.contains("taxonomy=ext_brand") && row.contains("post_type=ext_gadget"));
    assert!(row.contains("Quiet") && !row.contains("Ignored"));
    assert!(row.contains("editinline") && !row.contains("delete-tag"));
    let terms = site.db.taxonomy_terms("ext_brand").await.unwrap();
    let saved = terms.iter().find(|term| term.id == 995).unwrap();
    assert_eq!(saved.name, b"Bright");
    assert_eq!(saved.slug, b"bright");
    assert_eq!(saved.description, b"Quiet");

    let nonce = session_nonce(&site, &cookies, "add-tag").await;
    let body = format!("taxonomy=ext_brand&post_type=ext_product&{add}&_wpnonce_add-tag={nonce}");
    let response = posted(&site, ajax, &cookies, body).await;
    assert_eq!(response.status(), 200);
    let xml = page_of(response).await;
    assert!(
        xml.contains("<notice><![CDATA[Item added.]]></notice>"),
        "{xml}"
    );
    assert!(xml.contains("<taxonomy><![CDATA[ext_brand]]></taxonomy>"));
    assert!(xml.contains("<noparents><![CDATA[]]></noparents>"));
    let terms = site.db.taxonomy_terms("ext_brand").await.unwrap();
    let added = terms.iter().find(|term| term.name == b"New brand").unwrap();
    assert!(xml.contains(&format!(r#"<parents><![CDATA[<tr id="tag-{}""#, added.id)));
    assert!(xml.contains("post_type=ext_product"));
    assert!(xml.contains("editinline") && !xml.contains("delete-tag"));
}
