// SPDX-License-Identifier: AGPL-3.0-or-later

//! The test extension's meta boxes and Help tabs (SDK 0.10) against PHP's:
//! the Help panel of its page (`reference/plugins/golden.sh`, `x49help`),
//! the boxes of the block editor (`reference/post-edit/editor-golden.sh`)
//! and what the editor's `meta-box-loader` save writes
//! (`reference/writes/actions-boxes.php`).

use std::collections::BTreeMap;

use super::*;
use crate::admin::tests::{SAVES, page_of, session_nonce};

/// The post meta the write oracle's case `name` added, but its lock: key to
/// value, with the golden's escapes read back.
fn written(name: &str) -> BTreeMap<String, String> {
    let golden = match name {
        "post" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-post.tsv"
        ),
        "page" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-page.tsv"
        ),
        "bad-nonce" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-bad-nonce.tsv"
        ),
        "new-post" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-new-post.tsv"
        ),
        "author-own" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-author-own.tsv"
        ),
        "editor-other-post" => include_str!(
            "../../../../../../hyscribe-testkit/tests/golden/writes/admin-meta-boxes-editor-other-post.tsv"
        ),
        other => panic!("{other}"),
    };
    let mut keys: BTreeMap<&str, &str> = BTreeMap::new();
    let mut values: BTreeMap<&str, &str> = BTreeMap::new();
    for line in golden
        .lines()
        .filter(|line| line.starts_with("wp_postmeta\t"))
    {
        let [_, row, "+", column, value] = line.split('\t').collect::<Vec<_>>()[..] else {
            continue;
        };
        match column {
            "meta_key" => keys.insert(row, value),
            "meta_value" => values.insert(row, value),
            _ => None,
        };
    }
    keys.into_iter()
        .filter(|(_, key)| *key != "_edit_lock")
        .map(|(row, key)| {
            let value = values.get(row).copied().unwrap_or_default();
            (
                key.to_string(),
                user_free(key, &value.replace("\\\\", "\\")),
            )
        })
        .collect()
}

/// A meta value but for the user who saved it, which the oracle's users
/// (701 to 704) and this test's one account (user 1 in each role) differ in.
fn user_free(key: &str, value: &str) -> String {
    match key {
        "_edit_last" => "a user".into(),
        _ => value.into(),
    }
}

/// The meta of post `id`, as the database holds it, but its lock and the
/// sample page's template, which the oracle's golden lists only as added.
async fn kept(config: &hyscribe_config::Database, id: u64) -> BTreeMap<String, String> {
    let sql = format!(
        "SELECT meta_key, meta_value FROM wp_postmeta WHERE post_id = {id} AND meta_key NOT IN ('_edit_lock', '_wp_page_template')"
    );
    rows_of(config, &sql)
        .await
        .into_iter()
        .map(|row| {
            let [Some(key), Some(value)] = &row[..] else {
                panic!("{row:?}");
            };
            (key.clone(), user_free(key, value))
        })
        .collect()
}

/// The request the editor's `requestMetaBoxUpdates()` posts: the box fields
/// of `fields` with their nonces (a bad one for each name in `bad`), and
/// `comment_status`, `ping_status`, `sticky` and `post_author`.
async fn saved(
    (site, cookies): (&std::sync::Arc<crate::Site>, &str),
    id: u64,
    (fields, bad, more): (&[(&str, &str)], &[&str], &str),
) -> axum::response::Response {
    let loader = session_nonce(site, cookies, "meta-box-loader").await;
    let update = session_nonce(site, cookies, &format!("update-post_{id}")).await;
    let mut body = format!(
        "_wpnonce={update}&action=editpost&post_ID={id}&comment_status=closed&ping_status=closed&post_author=1{more}"
    );
    for (name, value) in fields {
        let nonce = match bad.contains(name) {
            true => "0123456789".to_string(),
            false => session_nonce(site, cookies, &format!("ext_box_{name}")).await,
        };
        body += &format!(
            "&{name}_nonce={nonce}&{name}={}",
            String::from_utf8(hyscribe_phpser::urlencode(value.as_bytes())).unwrap()
        );
    }
    let uri = format!(
        "/hs-admin/post?post={id}&action=edit&meta-box-loader=1&meta-box-loader-nonce={loader}"
    );
    posted(site, &uri, cookies, body).await
}

const SIDE: &str = "A \"side\" value & <b>more</b>";
const ALL: [(&str, &str); 5] = [
    ("ext_box_side", SIDE),
    ("ext_box_normal", "Normal"),
    ("ext_box_late", "Late \\ slash"),
    ("ext_box_adv", "Advanced"),
    ("ext_box_normal_core", "Core"),
];

/// The Help tabs and sidebar of the extension's page, as PHP prints them.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_help_is_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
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
    let state = |text: &str| Value::String(text.as_bytes().to_vec());
    update_option(&mut write, "ext_hooks", &state("help"), None)
        .await
        .unwrap();
    update_option(&mut write, "ext_title", &state("Hello World"), None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let golden = include_str!("../../../../../tests/golden/extension-admin.tsv");
    let mut seen = 0;
    for asked_as in ["administrator", "editor"] {
        crate::admin::media::tests::as_role(&config, asked_as).await;
        for line in golden.lines().filter(|line| line.starts_with("x49help\t")) {
            let [_, path, role, status, page] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            if role != asked_as {
                continue;
            }
            let php = String::from_utf8(hyscribe_testkit::unhex(page)).unwrap();
            let php = hyscribe_testkit::hs_admin_page(&php);
            let asked = format!("/hs-admin/{}", path.replacen(".php", "", 1));
            let response = live(&site, &asked, &cookies).await;
            assert_eq!(response.status().as_str(), status, "{role}");
            same(&compared(&php), &compared(&page_of(response).await), path);
            seen += 1;
        }
    }
    crate::admin::media::tests::as_role(&config, "administrator").await;
    assert_eq!(seen, 2);
}

/// The block editor prints the extension's boxes, each fed by its callback,
/// and the editor's save writes what PHP's does for each role, a post of
/// another author, a wrong box nonce and a new post.
#[tokio::test(flavor = "multi_thread")]
async fn the_extension_s_boxes_print_and_save_as_php_s() {
    let _saves = SAVES.lock().await;
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    // A post and a page of another author.
    raw_sql(
        &config,
        "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_url, user_registered, user_activation_key, user_status, display_name) VALUES \
         (2, 'other', '', 'other', 'other@example.com', '', '2026-01-01 00:00:00', '', 0, 'Other')",
    )
    .await;
    raw_sql(
        &config,
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, post_name, post_modified, post_modified_gmt, post_content_filtered, post_type, to_ping, pinged) VALUES \
         (981, 2, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'Theirs', 'Theirs', '', 'publish', 'theirs', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'post', '', ''), \
         (982, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'Draft', 'Mine', '', 'draft', 'mine', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'post', '', ''), \
         (983, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00', 'Its content.', 'A meta box post', '', 'auto-draft', '', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'post', '', '')",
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
    let on = Value::String(b"on".to_vec());
    update_option(&mut write, "ext_boxes", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let at = (&site, cookies.as_str());

    // The editor prints the boxes, in core's order and with their callbacks.
    let page = page_of(live(&site, "/hs-admin/post?post=1&action=edit", &cookies).await).await;
    for found in [
        "<p>Box ext_box_side of post 1</p>",
        "<p>Box ext_box_normal of post 1</p>",
        "<p>Box ext_box_late of post 1</p>",
        "<p>Box ext_box_adv of post 1</p>",
        "<p>Box ext_box_normal_core of post 1</p>",
    ] {
        assert!(page.contains(found), "{found}");
    }
    assert!(!page.contains("ext_box_gone") && !page.contains("ext_box_page_side"));
    let order = |page: &str| {
        let at = |id: &str| page.find(&format!("id=\"{id}\"")).unwrap();
        [
            at("ext_box_normal_core"),
            at("ext_box_normal"),
            at("ext_box_adv"),
            at("ext_box_late"),
        ]
    };
    let [core, normal, adv, late] = order(&page);
    assert!(core < normal && normal < adv && adv < late);
    let page = page_of(live(&site, "/hs-admin/post?post=2&action=edit", &cookies).await).await;
    assert!(page.contains("<p>Box ext_box_page_side of post 2</p>"));
    assert!(!page.contains("<p>Box ext_box_side of post 2</p>"));

    // The administrator's save of a post, with the sticky field.
    let response = saved(at, 1, (&ALL, &[], "&sticky=sticky")).await;
    assert_eq!(response.status(), 302, "{:?}", response.headers());
    let location = response.headers()[axum::http::header::LOCATION]
        .to_str()
        .unwrap();
    assert_eq!(
        location,
        "http://127.0.0.1:8081/hs-admin/post?post=1&action=edit&message=4"
    );
    assert_eq!(kept(&config, 1).await, written("post"));
    let sticky = rows_of(
        &config,
        "SELECT option_value FROM wp_options WHERE option_name = 'sticky_posts'",
    )
    .await;
    assert_eq!(sticky[0][0].as_deref(), Some("a:1:{i:0;i:1;}"));

    // A page: its own boxes, and none of the post's.
    let page_fields = [
        ("ext_box_normal", "Page normal"),
        ("ext_box_page_side", "Page side"),
        ("ext_box_adv", "Page advanced"),
    ];
    let response = saved(at, 2, (&page_fields, &[], "")).await;
    assert_eq!(response.status(), 302);
    assert_eq!(kept(&config, 2).await, written("page"));

    // A wrong nonce of two boxes leaves those two alone.
    raw_sql(&config, "DELETE FROM wp_postmeta WHERE post_id = 1").await;
    let response = saved(at, 1, (&ALL, &["ext_box_side", "ext_box_adv"], "")).await;
    assert_eq!(response.status(), 302);
    assert_eq!(kept(&config, 1).await, written("bad-nonce"));

    // A new post, which a box's save turns into a draft.
    let response = saved(at, 983, (&ALL, &[], "&auto_draft=1")).await;
    assert_eq!(response.status(), 302);
    assert_eq!(kept(&config, 983).await, written("new-post"));
    let status = rows_of(&config, "SELECT post_status FROM wp_posts WHERE ID = 983").await;
    assert_eq!(status[0][0].as_deref(), Some("draft"));

    // The editor edits another's post, an author their own and not another's.
    crate::admin::media::tests::as_role(&config, "editor").await;
    let response = saved(at, 981, (&ALL, &[], "")).await;
    assert_eq!(response.status(), 302);
    let mut theirs = written("editor-other-post");
    assert_eq!(kept(&config, 981).await, std::mem::take(&mut theirs));
    crate::admin::media::tests::as_role(&config, "author").await;
    let response = saved(at, 982, (&ALL, &[], "")).await;
    assert_eq!(response.status(), 302);
    assert_eq!(kept(&config, 982).await, written("author-own"));
    // The editor's save moved the post to the author the form named.
    raw_sql(
        &config,
        "UPDATE wp_posts SET post_author = 2 WHERE ID = 981",
    )
    .await;
    raw_sql(&config, "DELETE FROM wp_postmeta WHERE post_id = 981").await;
    let response = saved(at, 981, (&ALL, &[], "")).await;
    assert_eq!(response.status(), 500);
    let page = page_of(response).await;
    assert!(
        page.contains("Sorry, you are not allowed to edit this post."),
        "{page}"
    );
    assert!(kept(&config, 981).await.is_empty());
    // A contributor draft is saved without a sticky post.
    crate::admin::media::tests::as_role(&config, "contributor").await;
    let response = saved(at, 982, (&ALL, &[], "&sticky=sticky")).await;
    assert_eq!(response.status(), 302);
    let sticky = rows_of(
        &config,
        "SELECT option_value FROM wp_options WHERE option_name = 'sticky_posts'",
    )
    .await;
    assert_eq!(sticky[0][0].as_deref(), Some("a:0:{}"));
    kept(&config, 982).await;

    // Checks come first, as PHP's: a bad loader nonce or post nonce, and an
    // array for a text, write nothing.
    crate::admin::media::tests::as_role(&config, "administrator").await;
    raw_sql(&config, "DELETE FROM wp_postmeta WHERE post_id = 1").await;
    let update = session_nonce(&site, &cookies, "update-post_1").await;
    let body = format!(
        "_wpnonce={update}&action=editpost&post_ID=1&comment_status=closed&ping_status=closed&ext_box_side=x"
    );
    let bad =
        "/hs-admin/post?post=1&action=edit&meta-box-loader=1&meta-box-loader-nonce=0123456789";
    let loader = session_nonce(&site, &cookies, "meta-box-loader").await;
    let good = format!(
        "/hs-admin/post?post=1&action=edit&meta-box-loader=1&meta-box-loader-nonce={loader}"
    );
    let classic = "/hs-admin/post?post=1&action=edit";
    let stale = body.replace(&update, "0123456789");
    let mut statuses = Vec::new();
    for (uri, form) in [
        (bad, body.clone()),
        (good.as_str(), format!("{body}&content[]=x")),
        (good.as_str(), stale),
    ] {
        statuses.push(posted(&site, uri, &cookies, form).await.status().as_u16());
    }
    assert_eq!(statuses, [403, 501, 403]);
    assert!(kept(&config, 1).await.is_empty());
    // A box may send tags, as `edit_post()` takes them.
    let tagged = format!("{body}&tags_input=ext");
    assert_eq!(posted(&site, &good, &cookies, tagged).await.status(), 302);
    let tags = "SELECT t.name FROM wp_terms AS t JOIN wp_term_taxonomy AS x USING (term_id) \
                JOIN wp_term_relationships AS r USING (term_taxonomy_id) \
                WHERE r.object_id = 1 AND x.taxonomy = 'post_tag'";
    let tags = rows_of(&config, tags).await;
    assert_eq!(tags[0][0].as_deref(), Some("ext"));
    // Without the loader the request is the classic form's, whose box has no
    // nonce here.
    let response = posted(&site, classic, &cookies, body).await;
    assert_eq!(response.status(), 302);
    let left = kept(&config, 1).await;
    let left: Vec<&str> = left.keys().map(String::as_str).collect();
    assert_eq!(left, ["_edit_last", "_encloseme", "_pingme"]);
    // A type of core's with no edit screen is not saved.
    raw_sql(
        &config,
        "UPDATE wp_posts SET post_type = 'wp_block' WHERE ID = 981",
    )
    .await;
    raw_sql(&config, "DELETE FROM wp_postmeta WHERE post_id = 981").await;
    let update = session_nonce(&site, &cookies, "update-post_981").await;
    let form = format!("_wpnonce={update}&action=editpost&post_ID=981&post_title=Other");
    let response = posted(&site, "/hs-admin/post", &cookies, form).await;
    assert_eq!(response.status(), 501);
    assert!(kept(&config, 981).await.is_empty());
}

/// The first hook of a meta box save reads its form only where the stored
/// post is of a type the extension may add boxes to: not for a post of
/// another type or one that does not exist, whatever the request says.
#[tokio::test(flavor = "multi_thread")]
async fn a_box_form_is_withheld_from_the_first_hook() {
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
        "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, post_status, post_name, post_modified, post_modified_gmt, post_content_filtered, post_type, to_ping, pinged) VALUES \
         (984, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'Other', '', 'publish', 'other', '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'elsewhere', '', '')",
    )
    .await;
    let open = async || {
        Writer::open(&config, hyscribe_config::Mode::Primary)
            .await
            .unwrap()
    };
    let writer = open().await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let boxes = r#"meta_boxes = ["post", "page", "ext_record"]"#;
    assert!(MANIFEST.contains(boxes));
    let manifest = MANIFEST.replace(boxes, r#"meta_boxes = ["post"]"#);
    let name = hyscribe_testkit::saves::name();
    let (site, cookies, _plugins) = served_with(name, open().await, dir.path(), &manifest).await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let uri = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&plugin_status=all&paged=1&s=&_wpnonce={nonce}"
    );
    assert_eq!(live(&site, &uri, &cookies).await.status(), 302);
    let mut write = writer.begin().await.unwrap();
    let on = Value::String(b"form".to_vec());
    update_option(&mut write, "ext_boxes", &on, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    let mut read = Vec::new();
    for (query, id) in [
        ("post=1&meta-box-loader=1", "post_ID=1&"),
        ("post=1&meta-box-loader=1", "post_ID=984&post_type=post&"),
        ("post=1&meta-box-loader=1", "post_ID=99999&"),
        ("post=1&meta-box-loader=1", ""),
        // The classic editor's own form, of a type the boxes are not for.
        ("post=984", "post_ID=984&"),
        // The same of core's types.
        ("post=1", "post_ID=1&"),
        ("post=2", "post_ID=2&"),
    ] {
        raw_sql(
            &config,
            "DELETE FROM wp_options WHERE option_name = 'ext_probe'",
        )
        .await;
        let uri = format!("/hs-admin/post?{query}&action=edit");
        let body = format!("{id}action=editpost&ext_box_side=secret");
        posted(&site, &uri, &cookies, body).await;
        let kept = "SELECT option_value FROM wp_options WHERE option_name = 'ext_probe'";
        read.push(!rows_of(&config, kept).await.is_empty());
    }
    assert_eq!(read, [true, false, false, false, false, true, false]);
}
