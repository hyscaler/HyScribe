// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers on the routes of synced patterns, navigation
//! menus and classic menus, `tests/golden/patterns.tsv` over
//! `reference/rest/patterns.sql`, replayed for every identity.

use std::sync::OnceLock;

use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use crate::tests::content::{Content, default_install_with};
use crate::tests::serve_over;

fn patterns() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        default_install_with(include_str!("../../../../reference/rest/patterns.sql"))
    })
}

#[test]
fn answers_match_php() {
    let cases = rest_cases(include_str!("../../tests/golden/patterns.tsv"));
    for case in &cases {
        let served = serve_over(patterns(), case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(served.status, case.status, "{what}");
        // A deliberate difference: a low role is shown less than PHP shows
        // it (`RestCase::kept_private`), so only the status is PHP's.
        if case.kept_private() {
            continue;
        }
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = String::from_utf8_lossy(&case.body);
        assert_eq!(String::from_utf8_lossy(&served.body), body, "{what}");
    }
    assert_eq!(cases.len(), 6 * 132);
}

/// `content` serves `target` to the administrator.
fn get(content: &'static Content, target: &str) -> crate::Served {
    let case = RestCase {
        who: "administrator".into(),
        method: "GET".into(),
        target: target.into(),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    serve_over(content, &case)
}

/// Without `nav_menu_options`, as on the default install, a menu adds no
/// new pages, and a location the theme's mods give a category is no menu's
/// and links from no category; an item of a post no route shows, as a
/// revision, links to no object.
#[test]
fn plain_menus_and_items_of_hidden_objects() {
    let state = concat!(
        "INSERT INTO `wp_options` VALUES (9801,'theme_mods_twentytwentyfive',",
        "'a:1:{s:18:\"nav_menu_locations\";a:1:{s:7:\"primary\";i:1;}}','auto');\n",
        "INSERT INTO `wp_terms` VALUES (870,'Plain','plain',0);\n",
        "INSERT INTO `wp_term_taxonomy` VALUES (870,870,'nav_menu','',0,0);\n",
        "INSERT INTO `wp_posts` VALUES ",
        "(876,1,'2026-11-07 10:00:00','2026-11-07 10:00:00','','','','publish','closed','closed','','876','','','2026-11-07 10:00:00','2026-11-07 10:00:00','',0,'',4,'nav_menu_item','',0),",
        "(877,1,'2026-11-07 10:00:00','2026-11-07 10:00:00','','Kept','','inherit','closed','closed','','877','','','2026-11-07 10:00:00','2026-11-07 10:00:00','',1,'',0,'revision','',0);\n",
        "INSERT INTO `wp_postmeta` VALUES (876,876,'_menu_item_type','post_type'),",
        "(877,876,'_menu_item_object','page'),",
        "(878,876,'_menu_item_object_id','877');\n",
    );
    let content: &'static Content = Box::leak(Box::new(default_install_with(state)));
    // `rest_get_route_for_post()` of a revision is empty: no object link.
    let item = get(content, "/?rest_route=/wp/v2/menu-items/876");
    assert_eq!(item.status, 200);
    assert!(!String::from_utf8_lossy(&item.body).contains("menu-item-object"));
    let served = get(
        content,
        "/?rest_route=/wp/v2/menus/870&_fields=locations,auto_add",
    );
    assert_eq!(served.body, br#"{"locations":[],"auto_add":false}"#);
    let category = get(content, "/?rest_route=/wp/v2/categories/1").body;
    assert!(!String::from_utf8_lossy(&category).contains("menu-location"));
}

/// The items of `rows` as `(id, type, object, object_id, title)`, in the
/// order of ids, over a default install with their posts and meta.
fn items_over(rows: &[(u64, &str, &str, &str, &str)]) -> &'static Content {
    let mut sql = String::new();
    for (id, kind, object, object_id, title) in rows {
        sql.push_str(&format!(
            "INSERT INTO `wp_posts` VALUES ({id},1,'2026-11-07 10:00:00','2026-11-07 10:00:00','','{title}','','publish','closed','closed','','{id}','','','2026-11-07 10:00:00','2026-11-07 10:00:00','',0,'',1,'nav_menu_item','',0);\n"
        ));
        for (n, (name, value)) in [("type", kind), ("object", object), ("object_id", object_id)]
            .into_iter()
            .enumerate()
        {
            let meta = id * 10 + n as u64;
            sql.push_str(&format!(
                "INSERT INTO `wp_postmeta` VALUES ({meta},{id},'_menu_item_{name}','{value}');\n"
            ));
        }
    }
    Box::leak(Box::new(default_install_with(&sql)))
}

fn item_json(content: &'static Content, id: u64, query: &str) -> hyscribe_phpser::Value {
    let served = get(
        content,
        &format!("/?rest_route=/wp/v2/menu-items/{id}&{query}"),
    );
    assert_eq!(served.status, 200, "{id}");
    hyscribe_phpser::json_decode(&served.body).unwrap()
}

/// An archive's item has the title of its type's archives label and the
/// link of the archive, `false` where the type has none; one of a type
/// that is not registered is invalid with no title. Types and taxonomies
/// WordPress registers and does not show in REST give their labels.
#[test]
fn menu_items_of_archives_and_hidden_objects() {
    let content = items_over(&[
        (881, "post_type_archive", "post", "0", ""),
        (882, "post_type_archive", "page", "0", ""),
        (883, "post_type_archive", "revision", "0", "Own"),
        (884, "post_type_archive", "ghost", "0", "Own"),
        (885, "post_type", "revision", "0", ""),
        (886, "taxonomy", "post_format", "0", ""),
        (887, "post_type_archive", "customize_changeset", "0", ""),
        (888, "taxonomy", "ghost", "0", ""),
        (889, "post_type", "ghost", "0", ""),
        (890, "custom", "", "0", ""),
        (891, "post_type", "post", "1", ""),
        (892, "taxonomy", "category", "1", ""),
    ]);
    let fields = "_fields=title,url,type_label,invalid&context=edit";
    let text = |value: &hyscribe_phpser::Value, path: &[&str]| {
        String::from_utf8_lossy(&value.get_path(path).unwrap().to_php_string()).into_owned()
    };
    let item = item_json(content, 881, fields);
    assert_eq!(text(&item, &["title", "raw"]), "Post Archives");
    assert_eq!(text(&item, &["type_label"]), "Post Type Archive");
    assert!(text(&item, &["url"]).starts_with("http"));
    assert_eq!(
        item.get_path(&["invalid"]),
        Some(&hyscribe_phpser::Value::Bool(false))
    );
    let item = item_json(content, 882, fields);
    assert_eq!(text(&item, &["title", "raw"]), "Page Archives");
    assert_eq!(
        item.get_path(&["url"]),
        Some(&hyscribe_phpser::Value::Bool(false))
    );
    let item = item_json(content, 883, fields);
    assert_eq!(text(&item, &["title", "raw"]), "Own");
    let item = item_json(content, 884, fields);
    // `title` is never set on the item, and the post reads it as `''`.
    assert_eq!(
        item.get_path(&["title", "raw"]),
        Some(&hyscribe_phpser::Value::String(Vec::new()))
    );
    assert_eq!(text(&item, &["title", "rendered"]), "");
    assert_eq!(
        item.get_path(&["invalid"]),
        Some(&hyscribe_phpser::Value::Bool(true))
    );
    let item = item_json(content, 885, fields);
    assert_eq!(text(&item, &["type_label"]), "Revision");
    assert_eq!(
        item.get_path(&["invalid"]),
        Some(&hyscribe_phpser::Value::Bool(true))
    );
    let item = item_json(content, 886, fields);
    assert_eq!(text(&item, &["type_label"]), "Format");
    assert_eq!(text(&item, &["title", "raw"]), "#0 (no title)");
    let item = item_json(content, 887, fields);
    assert_eq!(text(&item, &["title", "raw"]), "All Changesets");
    let item = item_json(content, 888, fields);
    assert_eq!(text(&item, &["type_label"]), "ghost");
    assert_eq!(
        item.get_path(&["invalid"]),
        Some(&hyscribe_phpser::Value::Bool(true))
    );
    let item = item_json(content, 889, fields);
    assert_eq!(text(&item, &["type_label"]), "ghost");
    // A custom link keeps its own, empty title.
    let item = item_json(content, 890, fields);
    assert_eq!(text(&item, &["title", "raw"]), "");
    assert_eq!(text(&item, &["type_label"]), "Custom Link");
    // An item with no title of its own takes the title of its object.
    let item = item_json(content, 891, fields);
    assert_eq!(text(&item, &["title", "raw"]), "Hello world!");
    let item = item_json(content, 892, fields);
    assert_eq!(text(&item, &["title", "raw"]), "Uncategorized");
    let listed = get(content, "/?rest_route=/wp/v2/menu-items&per_page=100");
    assert_eq!(listed.status, 200);
}
