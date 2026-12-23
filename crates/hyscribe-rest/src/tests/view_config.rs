// SPDX-License-Identifier: AGPL-3.0-or-later

//! `/wp/v2/view-config` answered as PHP 7.2
//! answers them for a visitor and each role, over the default install.

#[test]
fn view_config_answers_as_php() {
    let goldens = [(
        super::content::default_install(),
        include_str!("../../tests/golden/view-config.tsv"),
        false,
    )];
    let (failures, not_served) = super::mismatches(&goldens, true, &|_| false);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 0);
}

fn view_list(content: &'static super::Content, kind: &str) -> (u16, String) {
    let target = format!("/?rest_route=/wp/v2/view-config&kind=postType&name={kind}");
    let served = super::get(content, "administrator", &target);
    (
        served.status,
        String::from_utf8_lossy(&served.body).into_owned(),
    )
}

/// A pattern category a user made is a view of the patterns, after the
/// registered ones by label, and one that names a registered category takes
/// that category's place with its own label.
#[test]
fn pattern_categories_of_users_are_views() {
    let state = "INSERT INTO `wp_terms` VALUES (9701,'My banners','banner',0),(9702,'Zebras','zebras',0);\n\
INSERT INTO `wp_term_taxonomy` VALUES (9701,9701,'wp_pattern_category','',0,0),(9702,9702,'wp_pattern_category','',0,0);\n";
    let content = Box::leak(Box::new(super::content::default_install_with(state)));
    let (status, text) = view_list(content, "wp_block");
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#"{"title":"My banners","slug":"banner"}"#),
        "{text}"
    );
    assert!(!text.contains(r#""title":"Banners""#), "{text}");
    assert!(
        text.contains(r#"{"title":"Zebras","slug":"zebras"}"#),
        "{text}"
    );
}

/// A template that cannot be listed, one titled by its slug, fails the view
/// list of the templates as the template list is, 501.
#[test]
fn templates_not_listed_fail_their_view_list() {
    let state = concat!(
        "INSERT INTO `wp_terms` VALUES (761,'twentytwentyfive','twentytwentyfive',0);\n",
        "INSERT INTO `wp_term_taxonomy` VALUES (761,761,'wp_theme','',0,1);\n",
        "INSERT INTO `wp_posts` VALUES (762,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','x','','','publish','closed','closed','','single-book','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0);\n",
        "INSERT INTO `wp_term_relationships` VALUES (762,761,0);\n",
    );
    let content = Box::leak(Box::new(super::content::default_install_with(state)));
    let (status, text) = view_list(content, "wp_template");
    assert_eq!(status, 501, "{text}");
}

/// The views of the templates: one for each author, those the site's own
/// users made after the registered ones; a template saved from a plugin
/// that is gone is shown by the theme's slug, as PHP falls back to it.
#[test]
fn template_authors_are_views() {
    let custom = include_str!("../../../../reference/rest/templates-custom.sql");
    let state = custom.split("\n-- cleanup\n").next().unwrap();
    let content = Box::leak(Box::new(super::content::default_install_with(state)));
    let (status, text) = view_list(content, "wp_template");
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#""title":"Twenty Twenty-Five","slug":"Twenty Twenty-Five""#),
        "{text}"
    );
    let authors = text.matches(r#""field":"author""#).count();
    assert!(authors >= 2, "{text}");
    let plugin =
        format!("{state}\nINSERT INTO `wp_postmeta` VALUES (9999,712,'origin','plugin');\n");
    let content = Box::leak(Box::new(super::content::default_install_with(&plugin)));
    let (status, text) = view_list(content, "wp_template");
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#""title":"twentytwentyfive","slug":"twentytwentyfive""#),
        "{text}"
    );
}
