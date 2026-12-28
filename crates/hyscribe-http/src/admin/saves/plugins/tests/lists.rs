// SPDX-License-Identifier: AGPL-3.0-or-later

//! The list screens of the test extension's post types against PHP's
//! (`reference/admin-lists/golden.sh`): core's lists of its types, and the
//! columns, cells, actions, views and filters its hooks change.

use tokio::runtime::Handle;

use super::*;
use crate::admin::Admin;
use crate::admin::saves::{Ajax, ajax_served, image_editor};
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// `admin-ajax.php` fires `admin_init` once, also when its answer reads the
/// rows again as the action left them, and the site icon of the login screen
/// and the feeds fires none.
async fn admin_init_fires_once(site: &Arc<crate::Site>) {
    let now = site.reloaded().await.unwrap();
    let running = crate::extensions::request(&now, "/hs-admin/").unwrap();
    let now = crate::Site {
        running: Some(running.clone()),
        ..now
    };
    let user = now.db.user(1).await.unwrap().unwrap();
    let asking = || {
        let mut reads = crate::login::LoginReads::new(&now, Handle::current(), 0);
        crate::admin::site_icon(&reads, 32);
        assert_eq!(admin_inits(&running), 0);
        reads.act_as(1, b"token".to_vec());
        let admin = Admin::new(&reads, &now, user);
        assert_eq!(admin_inits(&running), 1);
        let message = image_editor::Message::Msg("Image restored");
        let saved = image_editor::Saved {
            id: 970,
            scale: false,
            size: None,
            thumbnail: None,
        };
        for answer in [
            Ajax::PostRow(970),
            Ajax::Attachment(970),
            Ajax::ImageEditor(970, message),
            Ajax::ImageSaved(saved),
        ] {
            ajax_served(&admin, &asked("/hs-admin/admin-ajax", &[], &[]), answer);
            assert_eq!(admin_inits(&running), 1);
        }
    };
    let calls = crate::extensions::dispatch(&running);
    tokio::task::block_in_place(|| hyscribe_model::hooks::scoped(&calls, asking));
}

/// `did_action( 'admin_init' )` as the test extension's Ajax action answers it.
fn admin_inits(running: &crate::extensions::Running) -> u32 {
    running.request.action("wp_ajax_ext_hooks", &[]);
    let Some(hyscribe_ext::Answer::Sent(_, _, body)) = running.request.answer() else {
        panic!("no answer");
    };
    let body = String::from_utf8(body).unwrap();
    let (_, count) = body.split_once("\"admin_init\":").unwrap();
    count.trim_end_matches('}').parse().unwrap()
}

/// The test extension's catalog over `reference/admin-lists/content.sql`: the
/// database, its writer, the site and the administrator's cookies, and the
/// plugins folder it runs from.
async fn catalog(
    dir: &std::path::Path,
) -> (
    hyscribe_config::Database,
    Writer,
    Arc<crate::Site>,
    String,
    tempfile::TempDir,
) {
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
    let (site, cookies, plugins) = served(hyscribe_testkit::saves::name(), open().await, dir).await;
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
    // What the extension gives holders of `edit_others_posts` in PHP.
    for cap in crate::admin::saves::tests::types::TICKET_CAPS {
        hyscribe_write::roles::set_cap(&mut write, "administrator", cap, Some(true))
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    (config, writer, site, cookies, plugins)
}

/// Each screen of `extension-lists.tsv` in its state, as the administrator.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_lists_are_php_s() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (config, writer, site, cookies, _plugins) = catalog(dir.path()).await;
    let on = Value::String(b"1".to_vec());
    let golden = include_str!("../../../../../tests/golden/extension-lists.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [state, path, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let mut write = writer.begin().await.unwrap();
        // The state of the types of the extension's own screens is an option
        // of its own, not a state of its hooks.
        let (hooks, screens) = match state {
            "plain" => (None, None),
            "screens" => (None, Some(on.clone())),
            state => (Some(Value::String(state.as_bytes().to_vec())), None),
        };
        for (name, value) in [("ext_hooks", hooks), ("ext_screens", screens)] {
            match value {
                Some(value) => update_option(&mut write, name, &value, None)
                    .await
                    .map(drop),
                None => delete_option(&mut write, name).await.map(drop),
            }
            .unwrap();
        }
        write.commit().await.unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
        let php = hyscribe_testkit::hs_admin_page(&php);
        let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
        let response = live(&site, &asked, &cookies).await;
        assert_eq!(response.status().as_str(), status, "{state} {path}");
        same(&compared(&php), &compared(&page_of(response).await), path);
        seen += 1;
    }
    assert_eq!(seen, 25);

    // The list still prints PHP's controls for actions hs-admin refuses.
    let nonce = session_nonce(&site, &cookies, "inlineeditnonce").await;
    let body = format!(
        "action=inline-save&screen=edit-ext_product&post_type=ext_product&post_ID=970&_inline_edit={nonce}\
         &post_title=Blue+Shirt&post_name=renamed-shirt&post_author=1&_status=publish&post_view=list&post_status=&comment_status=open"
    );
    let quick = posted(&site, "/hs-admin/admin-ajax", &cookies, body).await;
    assert_eq!(quick.status(), 200);
    let row = page_of(quick).await;
    assert!(row.contains("id=\"post-970\""), "{row}");
    assert!(row.contains("renamed-shirt"), "{row}");
    // The columns are those of the type's list, not of the posts'.
    assert!(!row.contains("column-categories"), "{row}");
    admin_init_fires_once(&site).await;
    // Bulk Edit of the type's post, sent back to its list.
    let nonce = session_nonce(&site, &cookies, "bulk-posts").await;
    let uri = format!(
        "/hs-admin/edit?post_type=ext_product&action=edit&bulk_edit=Update&post[]=970&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    for (uri, status) in [
        ("/hs-admin/post?post=970&action=edit", 200),
        ("/hs-admin/post-new?post_type=ext_product", 200),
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
        // Vars of core's and of a type, which the list does not filter by.
        "second=1",
        "ext_product=blue-shirt",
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
    // The draft goes to the Trash, comes back and is deleted, by the list's
    // bulk actions and a guide page by `post.php`, as PHP answers.
    let nonce = session_nonce(&site, &cookies, "bulk-posts").await;
    for (action, status) in [
        ("trash", 302),
        ("untrash", 302),
        ("untrash", 500),
        ("trash", 302),
        ("delete", 302),
        ("delete", 500),
    ] {
        let uri = format!(
            "/hs-admin/edit?post_type=ext_product&action={action}&post[]=971&_wpnonce={nonce}"
        );
        assert_eq!(
            live(&site, &uri, &cookies).await.status(),
            status,
            "{action}"
        );
    }
    for (action, status) in [
        ("trash", 302),
        ("untrash", 302),
        ("trash", 302),
        ("delete", 302),
        ("delete", 410),
    ] {
        let nonce = session_nonce(&site, &cookies, &format!("{action}-post_981")).await;
        let uri = format!("/hs-admin/post?post=981&action={action}&_wpnonce={nonce}");
        assert_eq!(
            live(&site, &uri, &cookies).await.status(),
            status,
            "{action}"
        );
    }
}

/// Quick Edit of a page answers the row of the pages' list, with the fields of
/// a type whose posts have parents and no column of the posts' own; one of a
/// product gives it the terms of its hierarchical taxonomy by ID.
#[tokio::test(flavor = "multi_thread")]
async fn quick_edit_answers_the_row_of_its_own_list() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (config, _writer, site, cookies, _plugins) = catalog(dir.path()).await;
    let nonce = session_nonce(&site, &cookies, "inlineeditnonce").await;
    let quick = async |more: &str| {
        let body = format!(
            "action=inline-save&_inline_edit={nonce}&post_author=1&_status=publish&post_view=list\
             &post_status=&comment_status=open&{more}"
        );
        let answer = posted(&site, "/hs-admin/admin-ajax", &cookies, body).await;
        assert_eq!(answer.status(), 200, "{more}");
        page_of(answer).await
    };
    let page = "screen=edit-page&post_type=page&post_ID=2&post_title=Sample+again\
                &post_name=sample-again&post_parent=0&menu_order=3&page_template=default";
    let row = quick(page).await;
    assert!(row.contains("id=\"post-2\""), "{row}");
    assert!(row.contains("<div class=\"menu_order\">3</div>"), "{row}");
    assert!(!row.contains("column-categories"), "{row}");
    // The list is the one the request names, as in PHP, not the post's own.
    let post = "screen=edit-page&post_type=post&post_ID=1&post_title=Hello&post_name=hello-world";
    let row = quick(post).await;
    assert!(row.contains("id=\"post-1\""), "{row}");
    assert!(!row.contains("column-categories"), "{row}");
    let term = "SELECT CAST(t.term_id AS CHAR) FROM wp_terms AS t \
                INNER JOIN wp_term_taxonomy AS tt ON tt.term_id = t.term_id \
                WHERE tt.taxonomy = 'ext_product_cat' AND t.slug = 'shirts'";
    let shirts = read(&config, term).await.remove(0);
    let held = "SELECT t.slug FROM wp_terms AS t \
                INNER JOIN wp_term_taxonomy AS tt ON tt.term_id = t.term_id \
                INNER JOIN wp_term_relationships AS r ON r.term_taxonomy_id = tt.term_taxonomy_id \
                WHERE tt.taxonomy = 'ext_product_cat' AND r.object_id = 970";
    raw_sql(
        &config,
        "DELETE FROM wp_term_relationships WHERE object_id = 970",
    )
    .await;
    assert!(read(&config, held).await.is_empty());
    let product = format!(
        "screen=edit-ext_product&post_type=ext_product&post_ID=970&post_title=Shirt&post_name=shirt\
         &tax_input[ext_product_cat][]=0&tax_input[ext_product_cat][]={shirts}"
    );
    quick(&product).await;
    assert_eq!(read(&config, held).await, ["shirts"]);
}

/// The one column `sql` selects.
async fn read(config: &hyscribe_config::Database, sql: &'static str) -> Vec<String> {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .database(&config.name)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = <sqlx::MySqlConnection as sqlx::Connection>::connect_with(&options)
        .await
        .unwrap();
    sqlx::query_scalar(sql).fetch_all(&mut conn).await.unwrap()
}
