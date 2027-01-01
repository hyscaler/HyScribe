// SPDX-License-Identifier: AGPL-3.0-or-later

use super::duplicates::open;
use super::headers::{hooks, second};
use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

const CHILD: &str = "/hs-admin/admin?page=ext-addon.php";
const TOP: &str = "/hs-admin/admin?page=hyscribe-test-top";

#[tokio::test(flavor = "multi_thread")]
async fn an_addon_owns_its_submenu_in_either_load_order() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, plugins, config, jars) = open(dir.path()).await;
    hooks(&config, "addon").await;
    let admin = &jars["administrator"];
    let editor = &jars["editor"];
    let manifest = MANIFEST.replace("\"ext_title\", ", "");
    assert_ne!(manifest, MANIFEST);
    assert_eq!(live(&site, CHILD, admin).await.status(), 404);
    for before in [true, false] {
        second(plugins.path(), &config, (&manifest, before)).await;
        hyscribe_db::cache::flush(&config);
        let page = page_of(live(&site, CHILD, admin).await).await;
        assert!(page.contains("<p>Child hyscribe-test_page_ext-addon</p>"));
        let top = page_of(live(&site, TOP, admin).await).await;
        assert!(top.contains("ext-top"));
        assert!(top.contains("admin?page=ext-addon.php"));
        let taken = "/hs-admin/admin?page=hyscribe-test-admin";
        let original = page_of(live(&site, taken, admin).await).await;
        assert!(original.contains("id=\"ext-admin\""));
        assert!(!original.contains("<p>Child "));
        let top = page_of(live(&site, TOP, editor).await).await;
        assert!(top.contains("ext-top"));
        assert!(!top.contains("ext-addon.php"));
        assert_eq!(live(&site, CHILD, editor).await.status(), 403);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_group_s_owner_reads_the_notice_and_only_when_asked() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, plugins, config, jars) = open(dir.path()).await;
    hooks(&config, "addon").await;
    let manifest = MANIFEST.replace("\"ext_title\", ", "");
    second(plugins.path(), &config, (&manifest, true)).await;
    hyscribe_db::cache::flush(&config);
    let admin = &jars["administrator"];
    let save = async |group: &str, page: &str| {
        let nonce = session_nonce(&site, admin, &format!("{group}-options")).await;
        let fields = format!("option_page={group}&action=update&_wpnonce={nonce}");
        let body = format!("{fields}&_wp_http_referer={page}&ext_form_note=hello");
        let response = posted(&site, "/hs-admin/options", admin, body).await;
        assert_eq!(response.status(), 302);
        let back = format!("{page}&settings-updated=true");
        assert_eq!(response.headers()["location"], back.as_str());
        back
    };
    let child = format!("{CHILD}&settings-updated=true");
    let bare = page_of(live(&site, &child, admin).await).await;
    assert!(bare.contains("<p>Child "));
    let under = "/hs-admin/options-general?page=hyscribe-test-top&settings-updated=true";
    let bare = page_of(live(&site, under, admin).await).await;
    assert!(bare.contains("id=\"ext-top\""));
    let other = save("hyscribe_test", CHILD).await;
    assert_eq!(other, child);
    let others = page_of(live(&site, &child, admin).await).await;
    assert!(others.contains("<p>Child "));
    assert!(!others.contains("Settings saved."));
    let top = save("hyscribe_test", TOP).await;
    let editor = page_of(live(&site, &top, &jars["editor"]).await).await;
    assert!(editor.contains("ext-top"));
    assert!(!editor.contains("Settings saved."));
    let page = page_of(live(&site, &top, admin).await).await;
    assert!(page.contains("ext-top"));
    assert!(!page.contains("Settings saved."));
    let settings = "/hs-admin/options-general?page=hyscribe-test&settings-updated=true";
    let page = page_of(live(&site, settings, admin).await).await;
    assert!(page.contains("Settings saved."));
    let back = save("addon_group", CHILD).await;
    second(plugins.path(), &config, (&manifest, false)).await;
    hyscribe_db::cache::flush(&config);
    let page = page_of(live(&site, &top, admin).await).await;
    assert!(page.contains("ext-top"));
    assert!(!page.contains("Settings saved."));
    let page = page_of(live(&site, &back, admin).await).await;
    let php = include_str!("../../../../../tests/golden/extension-admin.tsv");
    let saved = php
        .lines()
        .find(|line| line.starts_with("x30saved\t"))
        .unwrap();
    let html = hyscribe_testkit::unhex(saved.split('\t').nth(4).unwrap());
    let html = String::from_utf8(html).unwrap();
    let (before, after) = html
        .split_once("id=\"setting-error-settings_updated\"")
        .unwrap();
    let (_, open) = before.rsplit_once("<div").unwrap();
    let (text, _) = after.split_once("</div>").unwrap();
    let notice = format!("<div{open}id=\"setting-error-settings_updated\"{text}</div>");
    assert!(page.contains(&format!(
        "<p>Child hyscribe-test_page_ext-addon</p>{notice}"
    )));
    assert_eq!(page.matches("Settings saved.").count(), 1);
    let again = page_of(live(&site, &back, admin).await).await;
    assert!(!again.contains("Settings saved."));
    let tools = save("addon_group", "/hs-admin/tools?page=ext-extra").await;
    let page = page_of(live(&site, &tools, admin).await).await;
    assert!(page.contains(&format!("<p>Child tools_page_ext-extra</p>{notice}")));
    let back = save("addon_group", CHILD).await;
    {
        let mut slot = crate::extensions::lock(&site.settings_return);
        let saved = Arc::get_mut(slot.as_mut().unwrap()).unwrap();
        // As long as PHP keeps the transient.
        assert!((1..=30).contains(&(saved.until - crate::now())));
        saved.until = 0;
    }
    let expired = page_of(live(&site, &back, admin).await).await;
    assert!(expired.contains("<p>Child "));
    assert!(!expired.contains("Settings saved."));
    // A group of core's, which no plugin registered, saves beside them.
    save("writing", "/hs-admin/options-general?page=hyscribe-test").await;
}
