// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions' post types and taxonomies on `/wp/v2/types`,
//! `/wp/v2/types/<name>`, `/wp/v2/taxonomies` and
//! `/wp/v2/taxonomies/<name>`.

use hyscribe_phpser::{Key, Value, encode, json_decode};
use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use super::writes::{Asked, on};
use super::{Oracle, content, posts, serve_with, site};
use crate::posts::meta::MetaWrite;
use crate::posts::write::{Outcome, Write};
use crate::response::text;
use crate::{Registered, Served, Site};

fn json(raw: &str) -> Value {
    json_decode(raw.as_bytes()).unwrap()
}

/// A type listed in one of core's taxonomies other than the categories and
/// tags is not written here: its delete takes the ID alone, and no `force`.
#[test]
fn a_type_not_written_deletes_by_id_alone() {
    use crate::posts::{Kind, Own, type_endpoints};

    let taxonomies = vec![("post_format".to_string(), "post_format".to_string())];
    let own = Own::of("ext_formats", &json("{}"), taxonomies).unwrap();
    assert!(!Kind::Own(own).writes());
    let endpoints = type_endpoints(Kind::Own(own), true);
    let delete = endpoints.last().unwrap();
    let names: Vec<&str> = delete.args.iter().map(|arg| arg.name).collect();
    assert_eq!(names, ["id"]);
}

pub(super) fn post_type(name: &str, args: &str) -> Registered {
    Registered::PostType {
        name: name.into(),
        args: json(args),
    }
}

fn taxonomy(name: &str, types: &[&str], args: &str) -> Registered {
    Registered::Taxonomy {
        name: name.into(),
        object_types: types.iter().map(|ty| (*ty).into()).collect(),
        args: json(args),
    }
}

fn with(registered: Vec<Registered>, pretty: bool) -> Oracle {
    Oracle {
        registered,
        ..Oracle::over(content::default_install(), pretty)
    }
}

fn with_caps(registered: Vec<Registered>, extra: &[&str]) -> Oracle {
    with_caps_over(registered, extra, false)
}

fn with_caps_over(registered: Vec<Registered>, extra: &[&str], pretty: bool) -> Oracle {
    let default = content::default_install();
    let caps = std::iter::once("administrator")
        .chain(extra.iter().copied())
        .map(|cap| (Key::String(cap.as_bytes().to_vec()), Value::Bool(true)))
        .collect();
    let mut usermeta = default.usermeta.clone();
    usermeta.push((1, "wp_capabilities".into(), encode(&Value::Array(caps))));
    let content = Box::leak(Box::new(content::Content {
        options: default.options.clone(),
        usermeta,
        users: default.users.clone(),
        ..content::Content::default()
    }));
    Oracle {
        registered,
        ..Oracle::over(content, pretty)
    }
}

fn ask(site: &Oracle, who: &str, method: &str, target: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: method.into(),
        target: target.into(),
        flags: if site.fixture.pretty {
            "pretty".into()
        } else {
            String::new()
        },
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    serve_with(site, &case)
}

fn get(site: &Oracle, who: &str, target: &str) -> (u16, Value) {
    let served = ask(site, who, "GET", target);
    let body = json_decode(&served.body).unwrap();
    (served.status, body)
}

fn keys(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|(key, _)| String::from_utf8(key.to_php_string()).unwrap())
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, item)| String::from_utf8(item.to_php_string()).unwrap())
        .collect()
}

/// The default `Site::registered()` returns none, and a site with no
/// extensions answers the same bytes as before.
#[test]
fn site_without_registered_objects_uses_default() {
    let plain = posts::Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: false,
            state: None,
        },
        deny: &[],
    };
    assert!(Site::registered(&plain).is_empty());
    assert_eq!(plain.extension_block_styles(), (false, Vec::new()));
    assert!(plain.nav_menus().is_empty() && plain.packaged_themes().is_empty());
    assert!(plain.extension_variations(b"core/post-terms").is_empty());
    let base = Oracle::over(content::default_install(), false);
    let empty = with(Vec::new(), false);
    for route in [
        "/?rest_route=/wp/v2/types",
        "/?rest_route=/wp/v2/taxonomies",
    ] {
        assert_eq!(
            ask(&base, "visitor", "GET", route),
            ask(&empty, "visitor", "GET", route)
        );
    }
}

/// Core objects come first, then extensions' in registration order; a name
/// registered again keeps its place; objects without `show_in_rest` are
/// omitted from collections and refused on their single routes as PHP does.
#[test]
fn types_and_taxonomies_follow_registration_order_and_hide_unexposed() {
    let site = with(
        vec![
            post_type("ext_hidden", r#"{"public":true}"#),
            post_type("ext_book", r#"{"show_in_rest":true,"label":"Books"}"#),
            post_type("ext_note", r#"{"show_in_rest":true,"label":"Notes"}"#),
            post_type("ext_book", r#"{"show_in_rest":true,"label":"Volumes"}"#),
            taxonomy("ext_secret", &["post", "ext_book"], r#"{"public":true}"#),
            taxonomy(
                "ext_genre",
                &["ext_book", "post", "ext_book"],
                r#"{"show_in_rest":true,"label":"Genres"}"#,
            ),
            taxonomy(
                "ext_mood",
                &["ext_note"],
                r#"{"show_in_rest":true,"label":"Moods"}"#,
            ),
            taxonomy(
                "ext_genre",
                &["ext_book", "post", "ext_book"],
                r#"{"show_in_rest":true,"label":"Topics"}"#,
            ),
        ],
        false,
    );

    let (status, types) = get(&site, "visitor", "/?rest_route=/wp/v2/types");
    assert_eq!(status, 200);
    let type_names = keys(&types);
    assert_eq!(
        type_names,
        [
            "post",
            "page",
            "attachment",
            "nav_menu_item",
            "wp_block",
            "wp_template",
            "wp_template_part",
            "wp_global_styles",
            "wp_navigation",
            "wp_font_family",
            "wp_font_face",
            "ext_book",
            "ext_note",
        ]
    );
    assert_eq!(
        types.get_path(&["ext_book", "name"]),
        Some(&text("Volumes"))
    );
    assert_eq!(types.get_path(&["ext_note", "name"]), Some(&text("Notes")));
    assert_eq!(
        strings(types.get_path(&["post", "taxonomies"]).unwrap()),
        ["category", "post_tag", "ext_genre"]
    );
    assert_eq!(
        strings(types.get_path(&["ext_book", "taxonomies"]).unwrap()),
        ["ext_genre"]
    );

    let (status, taxonomies) = get(&site, "visitor", "/?rest_route=/wp/v2/taxonomies");
    assert_eq!(status, 200);
    assert_eq!(
        keys(&taxonomies),
        [
            "category",
            "post_tag",
            "nav_menu",
            "wp_pattern_category",
            "ext_genre",
            "ext_mood",
        ]
    );
    assert_eq!(
        taxonomies.get_path(&["ext_genre", "name"]),
        Some(&text("Topics"))
    );
    assert_eq!(
        strings(taxonomies.get_path(&["ext_genre", "types"]).unwrap()),
        ["ext_book", "post"]
    );

    // Unexposed post type vs unknown post type.
    let (status, body) = get(&site, "visitor", "/?rest_route=/wp/v2/types/ext_hidden");
    assert_eq!(status, 401);
    assert_eq!(body.get_str("code"), Some(&text("rest_cannot_read_type")));
    assert_eq!(
        body.get_str("message"),
        Some(&text("Cannot view post type."))
    );
    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/types/ext_hidden",
    );
    assert_eq!(status, 403);
    assert_eq!(body.get_str("code"), Some(&text("rest_cannot_read_type")));
    let (status, body) = get(&site, "visitor", "/?rest_route=/wp/v2/types/ext_unknown");
    assert_eq!(status, 404);
    assert_eq!(body.get_str("code"), Some(&text("rest_type_invalid")));

    // Unexposed taxonomy vs unknown taxonomy (`Allow` only when permission passes).
    let hidden = ask(
        &site,
        "visitor",
        "GET",
        "/?rest_route=/wp/v2/taxonomies/ext_secret",
    );
    assert_eq!(hidden.status, 401);
    assert_eq!(
        json_decode(&hidden.body).unwrap().get_str("code"),
        Some(&text("rest_forbidden"))
    );
    let headers = rest_headers(&hidden.headers);
    assert!(!headers.iter().any(|h| h.starts_with("allow:")));
    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/taxonomies/ext_secret",
    );
    assert_eq!(status, 403);
    assert_eq!(body.get_str("code"), Some(&text("rest_forbidden")));

    let missing = ask(
        &site,
        "visitor",
        "GET",
        "/?rest_route=/wp/v2/taxonomies/ext_unknown",
    );
    assert_eq!(missing.status, 404);
    assert_eq!(
        json_decode(&missing.body).unwrap().get_str("code"),
        Some(&text("rest_taxonomy_invalid"))
    );
    assert!(rest_headers(&missing.headers).contains(&"allow: GET".to_string()));

    // HEAD returns an empty body on single routes and still checks permissions.
    let head_type = ask(
        &site,
        "visitor",
        "HEAD",
        "/?rest_route=/wp/v2/types/ext_book",
    );
    assert_eq!((head_type.status, head_type.body.is_empty()), (200, true));
    let head_tax = ask(
        &site,
        "visitor",
        "HEAD",
        "/?rest_route=/wp/v2/taxonomies/ext_genre",
    );
    assert_eq!((head_tax.status, head_tax.body.is_empty()), (200, true));
    let denied_type = ask(
        &site,
        "visitor",
        "HEAD",
        "/?rest_route=/wp/v2/types/ext_book&context=edit",
    );
    assert_eq!(
        (denied_type.status, denied_type.body.is_empty()),
        (401, true)
    );
    let denied_tax = ask(
        &site,
        "visitor",
        "HEAD",
        "/?rest_route=/wp/v2/taxonomies/ext_genre&context=edit",
    );
    assert_eq!((denied_tax.status, denied_tax.body.is_empty()), (401, true));
}

/// `context=edit` checks each type's `edit_posts` and each taxonomy's
/// `assign_terms`, for visitor, subscriber, editor and administrator, and
/// unexposed objects never unlock the collection.
#[test]
fn edit_context_checks_each_objects_own_capabilities() {
    let site = with(
        vec![
            post_type(
                "ext_open",
                r#"{"show_in_rest":true,"capabilities":{"edit_posts":"read"}}"#,
            ),
            post_type(
                "ext_admin",
                r#"{"show_in_rest":true,"capabilities":{"edit_posts":"manage_options"}}"#,
            ),
            post_type(
                "ext_hidden_open",
                r#"{"show_in_rest":false,"capabilities":{"edit_posts":"read"}}"#,
            ),
            taxonomy(
                "ext_tag_open",
                &["ext_open"],
                r#"{"show_in_rest":true,"capabilities":{"assign_terms":"read"}}"#,
            ),
            taxonomy(
                "ext_tag_admin",
                &["ext_admin"],
                r#"{"show_in_rest":true,"capabilities":{"assign_terms":"manage_options"}}"#,
            ),
            taxonomy(
                "ext_tag_hidden",
                &["ext_open"],
                r#"{"show_in_rest":false,"capabilities":{"assign_terms":"read"}}"#,
            ),
        ],
        false,
    );

    // Types collection with `context=edit`.
    let (status, body) = get(&site, "visitor", "/?rest_route=/wp/v2/types&context=edit");
    assert_eq!(status, 401);
    assert_eq!(body.get_str("code"), Some(&text("rest_cannot_view")));

    let (status, body) = get(
        &site,
        "subscriber",
        "/?rest_route=/wp/v2/types&context=edit",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&body), ["ext_open"]);

    let (status, body) = get(&site, "editor", "/?rest_route=/wp/v2/types&context=edit");
    assert_eq!(status, 200);
    let editor_types = keys(&body);
    assert!(editor_types.contains(&"ext_open".to_string()));
    assert!(!editor_types.contains(&"ext_admin".to_string()));

    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/types&context=edit",
    );
    assert_eq!(status, 200);
    let admin_types = keys(&body);
    assert!(admin_types.contains(&"ext_open".to_string()));
    assert!(admin_types.contains(&"ext_admin".to_string()));
    assert!(!admin_types.contains(&"ext_hidden_open".to_string()));

    // Single type routes with `context=edit`.
    for (who, want) in [
        ("visitor", 401),
        ("subscriber", 200),
        ("administrator", 200),
    ] {
        let (status, body) = get(
            &site,
            who,
            "/?rest_route=/wp/v2/types/ext_open&context=edit",
        );
        assert_eq!(status, want, "{who}");
        if want == 200 {
            assert_eq!(
                body.get_path(&["capabilities", "edit_posts"]),
                Some(&text("read"))
            );
            assert_eq!(
                body.get_path(&["capabilities", "create_posts"]),
                Some(&text("read"))
            );
            assert_eq!(
                body.get_path(&["capabilities", "edit_published_posts"]),
                None
            );
        } else {
            assert_eq!(body.get_str("code"), Some(&text("rest_forbidden_context")));
        }
    }
    for (who, want) in [
        ("visitor", 401),
        ("subscriber", 403),
        ("editor", 403),
        ("administrator", 200),
    ] {
        let (status, body) = get(
            &site,
            who,
            "/?rest_route=/wp/v2/types/ext_admin&context=edit",
        );
        assert_eq!(status, want, "{who}");
        if want != 200 {
            assert_eq!(body.get_str("code"), Some(&text("rest_forbidden_context")));
        }
    }

    // Taxonomies collection and `type=` filter with `context=edit`.
    let (status, body) = get(
        &site,
        "visitor",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
    );
    assert_eq!(status, 401);
    assert_eq!(body.get_str("code"), Some(&text("rest_cannot_view")));

    let (status, body) = get(
        &site,
        "subscriber",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&body), ["ext_tag_open"]);

    let (status, body) = get(
        &site,
        "editor",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
    );
    assert_eq!(status, 200);
    let editor_taxes = keys(&body);
    assert!(editor_taxes.contains(&"ext_tag_open".to_string()));
    assert!(!editor_taxes.contains(&"ext_tag_admin".to_string()));

    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
    );
    assert_eq!(status, 200);
    let admin_taxes = keys(&body);
    assert!(admin_taxes.contains(&"ext_tag_open".to_string()));
    assert!(admin_taxes.contains(&"ext_tag_admin".to_string()));
    assert!(!admin_taxes.contains(&"ext_tag_hidden".to_string()));

    let (status, body) = get(
        &site,
        "subscriber",
        "/?rest_route=/wp/v2/taxonomies&type=ext_open&context=edit",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&body), ["ext_tag_open"]);
    for who in ["subscriber", "editor"] {
        let (status, body) = get(
            &site,
            who,
            "/?rest_route=/wp/v2/taxonomies&type=ext_admin&context=edit",
        );
        assert_eq!(status, 403, "{who}");
        assert_eq!(body.get_str("code"), Some(&text("rest_cannot_view")));
    }
    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/taxonomies&type=ext_admin&context=edit",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&body), ["ext_tag_admin"]);

    let empty = ask(
        &site,
        "visitor",
        "GET",
        "/?rest_route=/wp/v2/taxonomies&type=ext_none",
    );
    assert_eq!(
        (empty.status, empty.body.as_slice()),
        (200, b"{}".as_slice())
    );
    let (status, body) = get(
        &site,
        "administrator",
        "/?rest_route=/wp/v2/taxonomies&type=ext_none&context=edit",
    );
    assert_eq!(status, 403);
    assert_eq!(body.get_str("code"), Some(&text("rest_cannot_view")));

    // Single taxonomy routes with `context=edit`.
    for (who, want) in [
        ("visitor", 401),
        ("subscriber", 200),
        ("administrator", 200),
    ] {
        let (status, body) = get(
            &site,
            who,
            "/?rest_route=/wp/v2/taxonomies/ext_tag_open&context=edit",
        );
        assert_eq!(status, want, "{who}");
        if want != 200 {
            assert_eq!(body.get_str("code"), Some(&text("rest_forbidden_context")));
        }
    }
    for (who, want) in [
        ("visitor", 401),
        ("subscriber", 403),
        ("editor", 403),
        ("administrator", 200),
    ] {
        let (status, body) = get(
            &site,
            who,
            "/?rest_route=/wp/v2/taxonomies/ext_tag_admin&context=edit",
        );
        assert_eq!(status, want, "{who}");
        if want != 200 {
            assert_eq!(body.get_str("code"), Some(&text("rest_forbidden_context")));
        }
    }

    // Hidden objects with a `read` capability never pass collection `context=edit`.
    let hidden_only = with(
        vec![
            post_type(
                "ext_hidden_open",
                r#"{"show_in_rest":false,"capabilities":{"edit_posts":"read"}}"#,
            ),
            taxonomy(
                "ext_tag_hidden",
                &["post"],
                r#"{"show_in_rest":false,"capabilities":{"assign_terms":"read"}}"#,
            ),
        ],
        false,
    );
    for route in [
        "/?rest_route=/wp/v2/types&context=edit",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
    ] {
        let (status, body) = get(&hidden_only, "subscriber", route);
        assert_eq!(status, 403, "{route}");
        assert_eq!(body.get_str("code"), Some(&text("rest_cannot_view")));
    }
}

/// Core types gain shown extension taxonomies registered over them, and
/// core taxonomies gain extension types that name them in `taxonomies`.
#[test]
fn core_objects_cross_associate_with_extension_objects() {
    let site = with(
        vec![
            taxonomy("ext_brand", &["post"], r#"{"show_in_rest":true}"#),
            taxonomy("ext_internal", &["post"], r#"{"show_in_rest":false}"#),
            post_type(
                "ext_book",
                r#"{"show_in_rest":true,"taxonomies":["category","ext_brand","ext_internal","no_such","category"]}"#,
            ),
            post_type(
                "ext_hidden_cat",
                r#"{"show_in_rest":false,"taxonomies":["category"]}"#,
            ),
        ],
        false,
    );

    let (_, post) = get(&site, "visitor", "/?rest_route=/wp/v2/types/post");
    assert_eq!(
        strings(post.get_str("taxonomies").unwrap()),
        ["category", "post_tag", "ext_brand"]
    );
    let (_, book) = get(&site, "visitor", "/?rest_route=/wp/v2/types/ext_book");
    assert_eq!(
        strings(book.get_str("taxonomies").unwrap()),
        ["category", "ext_brand"]
    );
    let (_, category) = get(&site, "visitor", "/?rest_route=/wp/v2/taxonomies/category");
    assert_eq!(
        strings(category.get_str("types").unwrap()),
        ["post", "ext_book", "ext_hidden_cat"]
    );
    let (_, brand) = get(&site, "visitor", "/?rest_route=/wp/v2/taxonomies/ext_brand");
    assert_eq!(
        strings(brand.get_str("types").unwrap()),
        ["post", "ext_book"]
    );
    let (_, for_book) = get(
        &site,
        "visitor",
        "/?rest_route=/wp/v2/taxonomies&type=ext_book",
    );
    assert_eq!(keys(&for_book), ["category", "ext_brand"]);
    let (_, for_post) = get(&site, "visitor", "/?rest_route=/wp/v2/taxonomies&type=post");
    assert_eq!(keys(&for_post), ["category", "post_tag", "ext_brand"]);
}

/// `WP_Post_Type` defaults and overrides: capabilities, `map_meta_cap`,
/// supports, visibility, viewable, labels and template fields.
#[test]
fn post_type_defaults_capabilities_supports_and_labels_match_php() {
    let registered = vec![
        post_type("ext_plain", r#"{"show_in_rest":true}"#),
        post_type(
            "ext_hier",
            r#"{"show_in_rest":true,"hierarchical":true,"public":true,"publicly_queryable":null,"show_ui":null,"show_in_nav_menus":null,"capability_type":"page","capabilities":{},"map_meta_cap":null,"supports":[],"template":null,"template_lock":""}"#,
        ),
        post_type(
            "ext_product",
            r#"{"show_in_rest":true,"public":true,"publicly_queryable":false,"show_ui":false,"show_in_nav_menus":false,"description":"Shop items","has_archive":"shop","menu_icon":"dashicons-cart","capability_type":"product","supports":["title","excerpt"],"rest_base":"products","rest_namespace":"shop/v1","template":[["core/paragraph"]],"template_lock":"all","label":"Products","labels":{"name":""}}"#,
        ),
        post_type(
            "ext_story",
            r#"{"show_in_rest":true,"capability_type":["story","stories"],"map_meta_cap":true,"capabilities":{"create_posts":"do_not_allow"},"supports":{"editor":{"notes":true},"autosave":{"interval":60}},"label":"Ignored","labels":{"name":"Stories","singular_name":"Story","name_admin_bar":"Add Story","menu_name":"Story Menu","all_items":"Every Story","archives":"Story Log","template_name":"Story Layout"}}"#,
        ),
        post_type(
            "ext_nomap",
            r#"{"show_in_rest":true,"map_meta_cap":false,"supports":false,"rest_base":"","rest_namespace":""}"#,
        ),
        post_type(
            "ext_editor",
            r#"{"show_in_rest":true,"supports":["title","editor"]}"#,
        ),
        post_type("ext_bool_sup", r#"{"show_in_rest":true,"supports":true}"#),
    ];
    let default_site = with(registered.clone(), false);
    for name in ["ext_product", "ext_story"] {
        let target = format!("/?rest_route=/wp/v2/types/{name}&context=edit");
        let (status, body) = get(&default_site, "administrator", &target);
        assert_eq!(status, 403, "{name}");
        assert_eq!(body.get_str("code"), Some(&text("rest_forbidden_context")));
    }
    let site = with_caps(registered, &["edit_products", "edit_stories"]);
    let read = |name: &str| {
        let target = format!("/?rest_route=/wp/v2/types/{name}&context=edit");
        let (status, body) = get(&site, "administrator", &target);
        assert_eq!(status, 200, "{name}");
        body
    };

    let plain = read("ext_plain");
    assert_eq!(plain.get_str("description"), Some(&text("")));
    assert_eq!(plain.get_str("hierarchical"), Some(&Value::Bool(false)));
    assert_eq!(plain.get_str("has_archive"), Some(&Value::Bool(false)));
    assert_eq!(plain.get_str("viewable"), Some(&Value::Bool(false)));
    assert_eq!(
        plain.get_path(&["visibility", "show_ui"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        plain.get_path(&["visibility", "show_in_nav_menus"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(plain.get_str("name"), Some(&text("Posts")));
    assert_eq!(plain.get_str("slug"), Some(&text("ext_plain")));
    assert_eq!(plain.get_str("icon"), Some(&Value::Null));
    assert_eq!(plain.get_str("rest_base"), Some(&text("ext_plain")));
    assert_eq!(plain.get_str("rest_namespace"), Some(&text("wp/v2")));
    assert_eq!(plain.get_str("template"), Some(&Value::Array(Vec::new())));
    assert_eq!(plain.get_str("template_lock"), Some(&Value::Bool(false)));
    assert_eq!(
        keys(plain.get_str("supports").unwrap()),
        ["title", "editor", "autosave"]
    );
    assert_eq!(
        plain.get_path(&["capabilities", "edit_published_posts"]),
        Some(&text("edit_published_posts"))
    );
    assert_eq!(
        plain.get_path(&["capabilities", "create_posts"]),
        Some(&text("edit_posts"))
    );
    assert_eq!(
        plain.get_path(&["labels", "parent_item_colon"]),
        Some(&Value::Null)
    );
    assert_eq!(
        plain.get_path(&["labels", "menu_name"]),
        Some(&text("Posts"))
    );
    assert_eq!(
        plain.get_path(&["labels", "name_admin_bar"]),
        Some(&text("ext_plain"))
    );
    assert_eq!(plain.get_path(&["labels", "template_name"]), None);

    let hier = read("ext_hier");
    assert_eq!(hier.get_str("hierarchical"), Some(&Value::Bool(true)));
    assert_eq!(hier.get_str("viewable"), Some(&Value::Bool(true)));
    assert_eq!(
        hier.get_path(&["visibility", "show_ui"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        hier.get_path(&["visibility", "show_in_nav_menus"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        hier.get_path(&["capabilities", "edit_post"]),
        Some(&text("edit_page"))
    );
    assert_eq!(
        hier.get_path(&["capabilities", "edit_published_posts"]),
        Some(&text("edit_published_pages"))
    );
    assert_eq!(
        keys(hier.get_str("supports").unwrap()),
        ["title", "editor", "autosave"]
    );
    assert_eq!(hier.get_str("template"), Some(&Value::Array(Vec::new())));
    assert_eq!(hier.get_str("template_lock"), Some(&Value::Bool(false)));
    assert_eq!(hier.get_str("name"), Some(&text("Pages")));
    assert_eq!(
        hier.get_path(&["labels", "parent_item_colon"]),
        Some(&text("Parent Page:"))
    );
    assert_eq!(
        hier.get_path(&["labels", "menu_name"]),
        Some(&text("Pages"))
    );
    assert_eq!(
        hier.get_path(&["labels", "name_admin_bar"]),
        Some(&text("ext_hier"))
    );
    assert_eq!(hier.get_path(&["labels", "template_name"]), None);

    let product = read("ext_product");
    assert_eq!(product.get_str("viewable"), Some(&Value::Bool(false)));
    assert_eq!(
        product.get_path(&["visibility", "show_ui"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        product.get_path(&["visibility", "show_in_nav_menus"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(product.get_str("description"), Some(&text("Shop items")));
    assert_eq!(product.get_str("has_archive"), Some(&text("shop")));
    assert_eq!(product.get_str("icon"), Some(&text("dashicons-cart")));
    assert_eq!(product.get_str("rest_base"), Some(&text("products")));
    assert_eq!(product.get_str("rest_namespace"), Some(&text("shop/v1")));
    assert_eq!(
        product.get_str("template"),
        Some(&json(r#"[["core/paragraph"]]"#))
    );
    assert_eq!(product.get_str("template_lock"), Some(&text("all")));
    assert_eq!(
        product.get_path(&["capabilities", "edit_post"]),
        Some(&text("edit_product"))
    );
    assert_eq!(
        product.get_path(&["capabilities", "edit_posts"]),
        Some(&text("edit_products"))
    );
    assert_eq!(
        product.get_path(&["capabilities", "edit_published_posts"]),
        None
    );
    assert_eq!(
        keys(product.get_str("supports").unwrap()),
        ["title", "excerpt"]
    );
    assert_eq!(product.get_str("name"), Some(&text("Products")));
    assert_eq!(
        product.get_path(&["labels", "singular_name"]),
        Some(&text("Products"))
    );
    assert_eq!(
        product.get_path(&["labels", "name_admin_bar"]),
        Some(&text("Products"))
    );
    assert_eq!(
        product.get_path(&["labels", "menu_name"]),
        Some(&text("Products"))
    );
    assert_eq!(
        product.get_path(&["labels", "all_items"]),
        Some(&text("Products"))
    );
    assert_eq!(
        product.get_path(&["labels", "archives"]),
        Some(&text("Products"))
    );
    assert_eq!(
        product.get_path(&["labels", "template_name"]),
        Some(&text("Single item: Products"))
    );

    let story = read("ext_story");
    assert_eq!(
        story.get_path(&["capabilities", "edit_post"]),
        Some(&text("edit_story"))
    );
    assert_eq!(
        story.get_path(&["capabilities", "edit_posts"]),
        Some(&text("edit_stories"))
    );
    assert_eq!(
        story.get_path(&["capabilities", "edit_published_posts"]),
        Some(&text("edit_published_stories"))
    );
    assert_eq!(
        story.get_path(&["capabilities", "create_posts"]),
        Some(&text("do_not_allow"))
    );
    assert_eq!(
        story.get_path(&["supports", "editor"]),
        Some(&json(r#"[{"notes":true}]"#))
    );
    assert_eq!(
        story.get_path(&["supports", "autosave"]),
        Some(&json(r#"[{"interval":60}]"#))
    );
    assert_eq!(story.get_str("name"), Some(&text("Stories")));
    assert_eq!(
        story.get_path(&["labels", "singular_name"]),
        Some(&text("Story"))
    );
    assert_eq!(
        story.get_path(&["labels", "name_admin_bar"]),
        Some(&text("Add Story"))
    );
    assert_eq!(
        story.get_path(&["labels", "menu_name"]),
        Some(&text("Story Menu"))
    );
    assert_eq!(
        story.get_path(&["labels", "all_items"]),
        Some(&text("Every Story"))
    );
    assert_eq!(
        story.get_path(&["labels", "archives"]),
        Some(&text("Story Log"))
    );
    assert_eq!(
        story.get_path(&["labels", "template_name"]),
        Some(&text("Story Layout"))
    );

    let nomap = read("ext_nomap");
    assert_eq!(
        nomap.get_path(&["capabilities", "edit_published_posts"]),
        None
    );
    assert_eq!(nomap.get_str("supports"), Some(&Value::Array(Vec::new())));
    assert_eq!(nomap.get_str("rest_base"), Some(&text("ext_nomap")));
    assert_eq!(nomap.get_str("rest_namespace"), Some(&text("wp/v2")));

    let editor = read("ext_editor");
    assert_eq!(
        keys(editor.get_str("supports").unwrap()),
        ["title", "editor", "autosave"]
    );

    let bool_sup = read("ext_bool_sup");
    assert_eq!(
        bool_sup.get_str("supports"),
        Some(&Value::Array(Vec::new()))
    );
}

/// `WP_Taxonomy` defaults and overrides: visibility, `show_cloud`,
/// capabilities, `rest_namespace` fallback in `wp:items`, and labels.
#[test]
fn taxonomy_defaults_visibility_and_labels_match_php() {
    let site = with(
        vec![
            taxonomy("ext_flat", &["post"], r#"{"show_in_rest":true}"#),
            taxonomy(
                "ext_tree",
                &["post"],
                r#"{"show_in_rest":true,"hierarchical":true,"public":false,"show_ui":true,"show_admin_column":true,"show_in_quick_edit":false,"show_tagcloud":false,"description":"Nested","rest_base":"trees","rest_namespace":"shop/v1","helps":"Use commas","no_tagcloud":"Nothing here","capabilities":{"manage_terms":"manage_trees","assign_terms":"edit_pages"},"label":"Trees","labels":{"singular_name":"Tree"}}"#,
            ),
            taxonomy(
                "ext_empty_ns",
                &["post"],
                r#"{"show_in_rest":true,"rest_base":"","rest_namespace":"","helps":"Ignored","no_tagcloud":"Ignored","labels":{"singular_name":null,"separate_items_with_commas":"Keep commas","not_found":"Keep none"}}"#,
            ),
            taxonomy(
                "ext_tmpl",
                &["post"],
                r#"{"show_in_rest":true,"labels":{"name":"Badges","singular_name":"Badge","template_name":"Badge Page"}}"#,
            ),
        ],
        false,
    );
    let read = |name: &str| {
        let target = format!("/?rest_route=/wp/v2/taxonomies/{name}&context=edit");
        let (status, body) = get(&site, "administrator", &target);
        assert_eq!(status, 200, "{name}");
        body
    };

    let flat = read("ext_flat");
    assert_eq!(flat.get_str("name"), Some(&text("Tags")));
    assert_eq!(flat.get_str("slug"), Some(&text("ext_flat")));
    assert_eq!(flat.get_str("description"), Some(&text("")));
    assert_eq!(flat.get_str("hierarchical"), Some(&Value::Bool(false)));
    assert_eq!(flat.get_str("show_cloud"), Some(&Value::Bool(true)));
    assert_eq!(flat.get_str("rest_base"), Some(&text("ext_flat")));
    assert_eq!(flat.get_str("rest_namespace"), Some(&text("wp/v2")));
    assert_eq!(
        flat.get_path(&["visibility", "public"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        flat.get_path(&["visibility", "publicly_queryable"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        flat.get_path(&["visibility", "show_admin_column"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        flat.get_path(&["visibility", "show_in_nav_menus"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        flat.get_path(&["visibility", "show_in_quick_edit"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        flat.get_path(&["visibility", "show_ui"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        flat.get_path(&["capabilities", "manage_terms"]),
        Some(&text("manage_categories"))
    );
    assert_eq!(
        flat.get_path(&["capabilities", "assign_terms"]),
        Some(&text("edit_posts"))
    );
    assert_eq!(
        flat.get_path(&["labels", "popular_items"]),
        Some(&text("Popular Tags"))
    );
    assert_eq!(
        flat.get_path(&["labels", "parent_item"]),
        Some(&Value::Null)
    );
    assert_eq!(flat.get_path(&["labels", "menu_name"]), Some(&text("Tags")));
    assert_eq!(
        flat.get_path(&["labels", "name_admin_bar"]),
        Some(&text("ext_flat"))
    );
    assert_eq!(
        flat.get_path(&["labels", "template_name"]),
        Some(&text("Tag Archives"))
    );

    let tree = read("ext_tree");
    assert_eq!(tree.get_str("name"), Some(&text("Trees")));
    assert_eq!(tree.get_str("description"), Some(&text("Nested")));
    assert_eq!(tree.get_str("hierarchical"), Some(&Value::Bool(true)));
    assert_eq!(tree.get_str("show_cloud"), Some(&Value::Bool(false)));
    assert_eq!(tree.get_str("rest_base"), Some(&text("trees")));
    assert_eq!(tree.get_str("rest_namespace"), Some(&text("shop/v1")));
    assert_eq!(
        tree.get_path(&["visibility", "public"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        tree.get_path(&["visibility", "publicly_queryable"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        tree.get_path(&["visibility", "show_admin_column"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        tree.get_path(&["visibility", "show_in_nav_menus"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        tree.get_path(&["visibility", "show_in_quick_edit"]),
        Some(&Value::Bool(false))
    );
    assert_eq!(
        tree.get_path(&["visibility", "show_ui"]),
        Some(&Value::Bool(true))
    );
    assert_eq!(
        tree.get_path(&["capabilities", "manage_terms"]),
        Some(&text("manage_trees"))
    );
    assert_eq!(
        tree.get_path(&["capabilities", "assign_terms"]),
        Some(&text("edit_pages"))
    );
    assert_eq!(
        tree.get_path(&["labels", "parent_item"]),
        Some(&text("Parent Category"))
    );
    assert_eq!(
        tree.get_path(&["labels", "popular_items"]),
        Some(&Value::Null)
    );
    assert_eq!(
        tree.get_path(&["labels", "separate_items_with_commas"]),
        Some(&text("Use commas"))
    );
    assert_eq!(
        tree.get_path(&["labels", "not_found"]),
        Some(&text("Nothing here"))
    );
    assert_eq!(
        tree.get_path(&["labels", "name_admin_bar"]),
        Some(&text("Tree"))
    );
    assert_eq!(
        tree.get_path(&["labels", "template_name"]),
        Some(&text("Tree Archives"))
    );
    assert_eq!(
        tree.get_path(&["_links", "wp:items", "0", "href"]),
        Some(&text(
            "http://127.0.0.1:8081/index.php?rest_route=/shop/v1/trees"
        ))
    );

    let empty_ns = read("ext_empty_ns");
    assert_eq!(empty_ns.get_str("rest_base"), Some(&text("ext_empty_ns")));
    assert_eq!(empty_ns.get_str("rest_namespace"), Some(&text("")));
    assert_eq!(
        empty_ns.get_path(&["_links", "wp:items", "0", "href"]),
        Some(&text(
            "http://127.0.0.1:8081/index.php?rest_route=/wp/v2/ext_empty_ns"
        ))
    );
    assert_eq!(
        empty_ns.get_path(&["labels", "separate_items_with_commas"]),
        Some(&text("Keep commas"))
    );
    assert_eq!(
        empty_ns.get_path(&["labels", "not_found"]),
        Some(&text("Keep none"))
    );
    assert_eq!(
        empty_ns.get_path(&["labels", "singular_name"]),
        Some(&Value::Null)
    );
    assert_eq!(empty_ns.get_path(&["labels", "template_name"]), None);

    let tmpl = read("ext_tmpl");
    assert_eq!(
        tmpl.get_path(&["labels", "template_name"]),
        Some(&text("Badge Page"))
    );
}

/// `_links`, `_fields`, `context`, `_embed`, `_envelope` and pretty
/// permalinks go through the same path as core's entries.
#[test]
fn links_fields_context_embed_and_envelope_work_like_core() {
    let items = vec![
        post_type(
            "ext_book",
            r#"{"show_in_rest":true,"label":"Books","labels":{"singular_name":"Book"},"rest_base":"books","rest_namespace":"shop/v1","taxonomies":["category"]}"#,
        ),
        taxonomy(
            "ext_genre",
            &["ext_book"],
            r#"{"show_in_rest":true,"label":"Genres","rest_base":"genres","rest_namespace":"shop/v1"}"#,
        ),
    ];
    let plain = with(items.clone(), false);
    let pretty = with(items, true);

    let (status, book) = get(&plain, "visitor", "/?rest_route=/wp/v2/types/ext_book");
    assert_eq!(status, 200);
    assert_eq!(book.get_str("capabilities"), None);
    assert_eq!(book.get_str("labels"), None);
    assert_eq!(book.get_str("supports"), None);
    assert_eq!(book.get_str("visibility"), None);
    assert_eq!(book.get_str("viewable"), None);
    assert_eq!(
        book.get_path(&["_links", "collection", "0", "href"]),
        Some(&text(
            "http://127.0.0.1:8081/index.php?rest_route=/wp/v2/types"
        ))
    );
    assert_eq!(
        book.get_path(&["_links", "wp:items", "0", "href"]),
        Some(&text(
            "http://127.0.0.1:8081/index.php?rest_route=/shop/v1/books"
        ))
    );

    let (status, embed_type) = get(
        &plain,
        "visitor",
        "/?rest_route=/wp/v2/types/ext_book&context=embed",
    );
    assert_eq!(status, 200);
    assert_eq!(
        keys(&embed_type),
        [
            "name",
            "slug",
            "icon",
            "rest_base",
            "rest_namespace",
            "template",
            "template_lock",
            "_links",
        ]
    );

    let (status, filtered) = get(
        &plain,
        "administrator",
        "/?rest_route=/wp/v2/types/ext_book&context=edit&_fields=labels.name,slug,_links.collection",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&filtered), ["labels", "slug", "_links"]);
    // PHP holds the labels as an object, which `_fields` keeps whole.
    let labels = keys(filtered.get_str("labels").unwrap());
    assert!(labels.len() > 10 && labels.contains(&"name".to_string()));
    let (_, capabilities) = get(
        &plain,
        "administrator",
        "/?rest_route=/wp/v2/types/ext_book&context=edit&_fields=capabilities.edit_posts",
    );
    let capabilities = keys(capabilities.get_str("capabilities").unwrap());
    assert!(capabilities.contains(&"edit_posts".to_string()));
    assert!(capabilities.contains(&"delete_posts".to_string()));
    assert_eq!(
        keys(filtered.get_str("_links").unwrap()),
        ["collection", "wp:items", "curies"]
    );

    let (status, embedded) = get(
        &plain,
        "visitor",
        "/?rest_route=/wp/v2/types/ext_book&_embed&_fields=slug,_links",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&embedded), ["slug", "_links"]);

    let (status, wrapped) = get(
        &plain,
        "visitor",
        "/?rest_route=/wp/v2/types/ext_book&_envelope",
    );
    assert_eq!(status, 200);
    assert_eq!(wrapped.get_str("status"), Some(&Value::Int(200)));
    assert_eq!(wrapped.get_path(&["body", "slug"]), Some(&text("ext_book")));

    let (status, embed_tax) = get(
        &plain,
        "visitor",
        "/?rest_route=/wp/v2/taxonomies/ext_genre&context=embed",
    );
    assert_eq!(status, 200);
    assert_eq!(
        keys(&embed_tax),
        ["name", "slug", "rest_base", "rest_namespace", "_links"]
    );

    let (status, filtered_tax) = get(
        &plain,
        "visitor",
        "/?rest_route=/wp/v2/taxonomies/ext_genre&_fields=slug,_links&_embed",
    );
    assert_eq!(status, 200);
    assert_eq!(keys(&filtered_tax), ["slug", "_links"]);

    let (status, pretty_type) = get(&pretty, "visitor", "/wp-json/wp/v2/types/ext_book");
    assert_eq!(status, 200);
    assert_eq!(
        pretty_type.get_path(&["_links", "collection", "0", "href"]),
        Some(&text("http://127.0.0.1:8081/wp-json/wp/v2/types"))
    );
    assert_eq!(
        pretty_type.get_path(&["_links", "wp:items", "0", "href"]),
        Some(&text("http://127.0.0.1:8081/wp-json/shop/v1/books"))
    );

    let (status, pretty_tax) = get(&pretty, "visitor", "/wp-json/wp/v2/taxonomies/ext_genre");
    assert_eq!(status, 200);
    assert_eq!(
        pretty_tax.get_path(&["_links", "collection", "0", "href"]),
        Some(&text("http://127.0.0.1:8081/wp-json/wp/v2/taxonomies"))
    );
    assert_eq!(
        pretty_tax.get_path(&["_links", "wp:items", "0", "href"]),
        Some(&text("http://127.0.0.1:8081/wp-json/shop/v1/genres"))
    );
}

/// A request reads the registrations once: the check that allows an answer
/// and the answer are of the same snapshot, whatever happens to the
/// extensions meanwhile.
#[test]
fn a_request_reads_the_registrations_once() {
    let site = with_caps(
        vec![
            post_type("ext_book", r#"{"show_in_rest":true}"#),
            taxonomy("genre", &["ext_book"], r#"{"show_in_rest":true}"#),
        ],
        &[],
    );
    let reads = || {
        site.registered_reads
            .load(std::sync::atomic::Ordering::SeqCst)
    };
    let routes = [
        "/?rest_route=/wp/v2/types",
        "/?rest_route=/wp/v2/types/ext_book&context=edit",
        "/?rest_route=/wp/v2/taxonomies&context=edit",
        "/?rest_route=/wp/v2/taxonomies/genre&context=edit",
    ];
    for route in routes {
        let before = reads();
        assert_eq!(ask(&site, "administrator", "GET", route).status, 200);
        // One more is `within()`'s, which makes the request's dispatcher.
        assert_eq!(reads() - before, 2, "{route}");
    }
}

/// A capability a type maps to `edit_post` (`$post_type_meta_caps`) needs a
/// post, so a type or taxonomy naming it as its own check refuses a user
/// who holds it; where the type does not map its meta capabilities, it is
/// an ordinary one.
#[test]
fn a_mapped_meta_capability_is_no_collection_capability() {
    let mapped = |map: &str| {
        let args = format!(
            r#"{{"show_in_rest":true,"capability_type":"book","map_meta_cap":{map},"capabilities":{{"edit_posts":"edit_book"}}}}"#
        );
        with_caps(
            vec![
                post_type("ext_book", &args),
                taxonomy(
                    "genre",
                    &["ext_book"],
                    r#"{"show_in_rest":true,"capabilities":{"assign_terms":"edit_book"}}"#,
                ),
            ],
            &["edit_book"],
        )
    };
    let edit = ["/?rest_route=/wp/v2/types/ext_book&context=edit"];
    let tax = ["/?rest_route=/wp/v2/taxonomies/genre&context=edit"];
    let on = mapped("true");
    for route in edit.iter().chain(&tax) {
        assert_eq!(
            ask(&on, "administrator", "GET", route).status,
            403,
            "{route}"
        );
    }
    let (status, _) = get(
        &on,
        "administrator",
        "/?rest_route=/wp/v2/types&context=edit",
    );
    assert_eq!(status, 200);
    let (_, body) = get(
        &on,
        "administrator",
        "/?rest_route=/wp/v2/types&context=edit",
    );
    assert!(!keys(&body).contains(&"ext_book".to_string()));
    let off = mapped("false");
    assert_eq!(ask(&off, "administrator", "GET", edit[0]).status, 200);
    assert_eq!(ask(&off, "administrator", "GET", tax[0]).status, 200);
}

/// The objects `reference/rest/own-types.php` registers, as an extension's
/// `init` does, in its order; the post type it names `Ext.Book` is
/// `extbook`, as `sanitize_key()` leaves it, which the host does before it
/// registers it.
fn php_registrations() -> Vec<Registered> {
    vec![
        post_type(
            "ext_book",
            r#"{"show_in_rest":true,"public":true,"label":"Books","labels":{"singular_name":"Book"},"description":"Shelf books.","has_archive":"books","menu_icon":"dashicons-book","supports":["title","editor","excerpt"],"taxonomies":["category"],"rest_base":"books","rest_namespace":"shop/v1","template":[["core/paragraph"]],"template_lock":"all"}"#,
        ),
        post_type(
            "ext_page",
            r#"{"show_in_rest":true,"hierarchical":true,"capability_type":"page","supports":[]}"#,
        ),
        post_type(
            "ext_admin",
            r#"{"show_in_rest":true,"capability_type":"product","capabilities":{"edit_posts":"manage_options"},"supports":false}"#,
        ),
        post_type(
            "ext_open",
            r#"{"show_in_rest":true,"capabilities":{"edit_posts":"read"},"supports":["title"]}"#,
        ),
        post_type("ext_hidden", r#"{"public":true,"show_in_rest":false}"#),
        post_type(
            "ext_mapped",
            r#"{"show_in_rest":true,"capability_type":"mapped","map_meta_cap":true,"capabilities":{"edit_posts":"edit_mapped"},"supports":["title"]}"#,
        ),
        post_type(
            "ext_unmapped",
            r#"{"show_in_rest":true,"capability_type":"unmapped","map_meta_cap":false,"capabilities":{"edit_posts":"edit_unmapped"},"supports":["title"]}"#,
        ),
        post_type(
            "ext_exist",
            r#"{"show_in_rest":true,"capabilities":{"edit_posts":"exist"},"supports":["title"]}"#,
        ),
        post_type("extbook", r#"{"show_in_rest":true,"supports":["title"]}"#),
        taxonomy(
            "ext_mapped_tax",
            &["ext_mapped"],
            r#"{"show_in_rest":true,"capabilities":{"assign_terms":"edit_mapped"}}"#,
        ),
        taxonomy(
            "ext_unmapped_tax",
            &["ext_unmapped"],
            r#"{"show_in_rest":true,"capabilities":{"assign_terms":"edit_unmapped"}}"#,
        ),
        taxonomy(
            "ext_exist_tax",
            &["ext_exist"],
            r#"{"show_in_rest":true,"capabilities":{"assign_terms":"exist"}}"#,
        ),
        taxonomy(
            "ext_genre",
            &["ext_book", "post"],
            r#"{"show_in_rest":true,"hierarchical":true,"label":"Genres","labels":{"singular_name":"Genre"},"description":"Book genres.","rest_base":"genres","rest_namespace":"shop/v1","show_admin_column":true}"#,
        ),
        taxonomy(
            "ext_tag",
            &["ext_open"],
            r#"{"show_in_rest":true,"capabilities":{"assign_terms":"read"},"helps":"Comma separated.","no_tagcloud":"No tags yet."}"#,
        ),
        taxonomy(
            "ext_admin_tax",
            &["ext_admin"],
            r#"{"show_in_rest":true,"public":false,"show_ui":true,"capabilities":{"assign_terms":"manage_options"},"rest_namespace":""}"#,
        ),
        taxonomy(
            "ext_secret",
            &["ext_book", "post"],
            r#"{"public":true,"show_in_rest":false}"#,
        ),
    ]
}

/// Every answer of `own-types.tsv`, PHP's over the objects
/// `reference/rest/own-types.php` registers, for the visitor and each role:
/// status, headers and body. The administrator holds `edit_mapped` and
/// `edit_unmapped`, as the plugin grants them.
#[test]
fn own_types_answer_as_php() {
    let golden = include_str!("../../tests/golden/own-types.tsv");
    let cases = rest_cases(golden);
    assert_eq!(cases.len(), 6 * 61);
    let caps = ["edit_mapped", "edit_unmapped"];
    let sites = (
        with_caps_over(php_registrations(), &caps, false),
        with_caps_over(php_registrations(), &caps, true),
    );
    let mut failures = Vec::new();
    for case in &cases {
        let site = if case.flag("pretty") {
            &sites.1
        } else {
            &sites.0
        };
        let served = serve_with(site, case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        let mut php = case.headers.clone();
        php.sort();
        let ours = rest_headers(&served.headers);
        let body = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if served.status != case.status || ours != php || served.body != case.body {
            failures.push(format!(
                "{what}\n  php {} {}\n  our {} {}",
                case.status,
                body(&case.body),
                served.status,
                body(&served.body)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The default install with `reference/rest/own-posts.sql`, the
/// administrator holding `caps` as well.
pub(super) fn posts_site(registered: Vec<Registered>, caps: &[&str], pretty: bool) -> Oracle {
    posts_site_with(registered, caps, pretty, |_| {})
}

/// [`posts_site`] with its content changed by `edit`.
fn posts_site_with(
    registered: Vec<Registered>,
    caps: &[&str],
    pretty: bool,
    edit: impl FnOnce(&mut content::Content),
) -> Oracle {
    let content = content::default_install_with(OWN_POSTS);
    posts_site_over(content, (registered, caps, pretty), edit)
}

const OWN_POSTS: &str = include_str!("../../../../reference/rest/own-posts.sql");

/// As [`posts_site_with`], over `content`.
fn posts_site_over(
    mut content: content::Content,
    (registered, caps, pretty): (Vec<Registered>, &[&str], bool),
    edit: impl FnOnce(&mut content::Content),
) -> Oracle {
    let caps = std::iter::once("administrator")
        .chain(caps.iter().copied())
        .map(|cap| (Key::String(cap.as_bytes().to_vec()), Value::Bool(true)))
        .collect();
    content
        .usermeta
        .retain(|(user, name, _)| !(*user == 1 && name == "wp_capabilities"));
    content
        .usermeta
        .push((1, "wp_capabilities".into(), encode(&Value::Array(caps))));
    edit(&mut content);
    Oracle {
        registered,
        metas: own_meta(),
        ..Oracle::over(Box::leak(Box::new(content)), pretty)
    }
}

/// Gives the thread's front end the post types of `registered`.
fn front_end_reads(registered: &[Registered]) {
    let types: Vec<_> = registered
        .iter()
        .filter_map(|item| match item {
            Registered::PostType { name, args } => {
                Some(hyscribe_render::types::PostType::registered(name, args))
            }
            Registered::Taxonomy { .. } => None,
        })
        .collect();
    super::site::OWN_TYPES.set(Box::leak(types.into_boxed_slice()));
}

/// Gives the thread's front end the taxonomies of `registered`.
fn front_end_taxonomies(registered: &[Registered]) {
    let taxonomies: Vec<hyscribe_render::types::Taxonomy> = registered
        .iter()
        .filter_map(|item| match item {
            Registered::Taxonomy {
                name,
                object_types,
                args,
            } => Some(hyscribe_render::types::Taxonomy::registered(
                name,
                object_types,
                args,
            )),
            Registered::PostType { .. } => None,
        })
        .collect();
    super::site::OWN_TAXONOMIES.set(Box::leak(taxonomies.into_boxed_slice()));
}

/// The post meta of `reference/rest/own-posts.php`.
fn own_meta() -> Vec<crate::RegisteredMeta> {
    let meta = |subtype: &str, key: &str, args: &str| crate::RegisteredMeta {
        subtype: subtype.into(),
        key: key.into(),
        args: json(args),
    };
    let shown = r#""show_in_rest":true"#;
    vec![
        meta(
            "ext_ticket",
            "ext_priority",
            &format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        meta(
            "ext_note",
            "ext_priority",
            &format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        meta(
            "ext_ticket",
            "ext_labels",
            &format!(r#"{{"type":"string","single":false,{shown}}}"#),
        ),
        meta(
            "ext_ticket",
            "ext_count",
            &format!(r#"{{"type":"integer","single":true,"default":3,{shown}}}"#),
        ),
        meta(
            "ext_ticket",
            "_ext_secret",
            &format!(r#"{{"type":"string","single":true,{shown}}}"#),
        ),
        meta(
            "ext_ticket",
            "ext_unshown",
            r#"{"type":"string","single":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_yes",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_no",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_word",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_odd",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_void",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_unset",
            r#"{"type":"boolean","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_off",
            r#"{"type":"boolean","single":true,"show_in_rest":false}"#,
        ),
        meta(
            "ext_fields",
            "ext_shaped",
            r#"{"type":"string","single":true,"show_in_rest":{"schema":{"enum":["a","b"]}}}"#,
        ),
        meta(
            "ext_fields",
            "ext_bare",
            r#"{"type":"string","single":true,"show_in_rest":{"schema":{"enum":["a","b"]}}}"#,
        ),
        meta(
            "ext_fields",
            "ext_many",
            r#"{"type":"integer","single":false,"show_in_rest":true}"#,
        ),
        meta(
            "",
            "ext_again",
            r#"{"type":"string","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "",
            "ext_all",
            r#"{"type":"string","single":true,"show_in_rest":true}"#,
        ),
        meta(
            "ext_fields",
            "ext_again",
            r#"{"type":"integer","single":true,"show_in_rest":true}"#,
        ),
    ]
}

/// The post types of `reference/rest/own-posts.php` on `wp/v2/<rest_base>`
/// answer as PHP does for a visitor and each role: the reads of items.
#[test]
fn own_posts_answer_as_php() {
    let golden = include_str!("../../tests/golden/own-posts.tsv");
    let cases = rest_cases(golden);
    assert_eq!(cases.len(), 6 * 50);
    let registered = vec![
        taxonomy(
            "ext_ticket_kind",
            &["ext_ticket"],
            r#"{"show_in_rest":true,"labels":{"name":"Kinds","singular_name":"Kind"},"capabilities":{"assign_terms":"ext_none_cap"}}"#,
        ),
        post_type(
            "ext_ticket",
            r#"{"labels":{"name":"Tickets","singular_name":"Ticket"},"public":true,"show_in_rest":true,"rest_base":"ext-tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","editor","excerpt","author","custom-fields","revisions","comments","thumbnail"],"taxonomies":["ext_ticket_kind"]}"#,
        ),
        post_type(
            "ext_note",
            r#"{"public":true,"show_in_rest":true,"supports":["title"]}"#,
        ),
        post_type(
            "ext_fields",
            r#"{"public":true,"show_in_rest":true,"supports":["title","custom-fields"]}"#,
        ),
        post_type(
            "ext_private",
            r#"{"public":false,"show_ui":true,"show_in_rest":true,"supports":["title"]}"#,
        ),
        post_type("ext_hidden", r#"{"public":true,"show_in_rest":false}"#),
    ];
    let caps = [
        "edit_tickets",
        "edit_others_tickets",
        "delete_tickets",
        "publish_tickets",
        "read_private_tickets",
        "delete_private_tickets",
        "delete_published_tickets",
        "delete_others_tickets",
        "edit_private_tickets",
        "edit_published_tickets",
    ];
    let over = |pretty| posts_site(registered.clone(), &caps, pretty);
    let sites = (over(false), over(true));
    front_end_reads(&registered);
    front_end_taxonomies(&registered);
    let mut failures = Vec::new();
    for case in &cases {
        let site = if case.flag("pretty") {
            &sites.1
        } else {
            &sites.0
        };
        let served = serve_with(site, case);
        let mut php = case.headers.clone();
        php.sort();
        let body = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        if served.status != case.status
            || rest_headers(&served.headers) != php
            || served.body != case.body
        {
            failures.push(
                format!(
                    "{} {} {} {}\n  php {} {}\n  our {} {}",
                    case.who,
                    case.method,
                    case.target,
                    case.flags,
                    case.status,
                    body(&case.body),
                    served.status,
                    body(&served.body)
                ) + &format!(
                    "\n  headers {php:?}\n  ours {:?}",
                    rest_headers(&served.headers)
                ),
            );
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The taxonomies `reference/rest/core-taxes.sql` has the plugin register for
/// posts and pages.
fn core_taxes() -> Vec<Registered> {
    vec![
        taxonomy(
            "ext_topic",
            &["post", "page"],
            r#"{"hierarchical":true,"show_in_rest":true,"rest_base":"topics","labels":{"name":"Topics","singular_name":"Topic"}}"#,
        ),
        taxonomy(
            "ext_mark",
            &["post", "page"],
            r#"{"show_in_rest":true,"labels":{"name":"Marks","singular_name":"Mark"}}"#,
        ),
        taxonomy(
            "ext_kept",
            &["post"],
            r#"{"show_in_rest":true,"public":false,"show_ui":true,"capabilities":{"manage_terms":"ext_manage","edit_terms":"ext_edit","delete_terms":"ext_delete","assign_terms":"ext_assign"}}"#,
        ),
        taxonomy("ext_plain", &["post"], r#"{"show_admin_column":true}"#),
    ]
}

/// The site of `reference/rest/core-taxes.sql`.
fn core_taxes_site() -> Oracle {
    let state = include_str!("../../../../reference/rest/core-taxes.sql");
    let content = content::default_install_with(state);
    let caps: &[&str] = &["ext_manage", "ext_edit"];
    let mut site = posts_site_over(content, (core_taxes(), caps, false), |_| {});
    site.metas = Vec::new();
    front_end_taxonomies(&site.registered);
    site
}

/// The fields, links, filters and descriptions of taxonomies on core's types
/// are PHP's (`core-taxes.tsv`), but in the content the plugin's own filter
/// marks; its writes are compared where they are written.
#[test]
fn taxonomies_on_core_s_types_answer_as_php() {
    let golden = include_str!("../../tests/golden/core-taxes.tsv");
    let site = core_taxes_site();
    let marked = |body: &[u8]| String::from_utf8_lossy(body).contains("<!-- ext -->");
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in rest_cases(golden) {
        let read = ["GET", "OPTIONS"].contains(&case.method.as_str());
        if !read || marked(&case.body) {
            continue;
        }
        let served = serve_with(&site, &case);
        if served.status != case.status || served.body != case.body {
            failures.push(format!(
                "{} {} {}\n  php {} {}\n  our {} {}",
                case.who,
                case.method,
                case.target,
                case.status,
                String::from_utf8_lossy(&case.body),
                served.status,
                String::from_utf8_lossy(&served.body)
            ));
        }
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, 173 + 6 * 5);
}

/// The site of `reference/rest/term-filters.sql`, once `edit` changed it.
fn term_filters_site(edit: impl FnOnce(&mut content::Content)) -> Oracle {
    let state = include_str!("../../../../reference/rest/term-filters.sql");
    let content = content::default_install_with(state);
    let topic = taxonomy(
        "ext_topic",
        &["ext_ticket", "post", "page"],
        r#"{"hierarchical":true,"show_in_rest":true,"rest_base":"topics"}"#,
    );
    let site = posts_site_over(content, (vec![topic], &[], false), edit);
    front_end_taxonomies(&site.registered);
    site
}

/// The filters of posts and pages by the terms under others, by every term
/// and by either of several are PHP's (`term-filters.tsv`), which the
/// extension's own type is compared with where it is registered.
#[test]
fn posts_are_filtered_by_terms_as_php() {
    let golden = include_str!("../../tests/golden/term-filters.tsv");
    let site = term_filters_site(|_| {});
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in rest_cases(golden) {
        if !["posts&", "pages&"]
            .iter()
            .any(|of| case.target.contains(&format!("/wp/v2/{of}")))
        {
            continue;
        }
        let served = serve_with(&site, &case);
        if served.status != case.status || served.body != case.body {
            failures.push(format!(
                "{} {}\n  php {} {}\n  our {} {}",
                case.who,
                case.target,
                case.status,
                String::from_utf8_lossy(&case.body),
                served.status,
                String::from_utf8_lossy(&served.body)
            ));
        }
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, 6 * 56);
}

/// The terms under others are read from the terms where no hierarchy is
/// stored; more than a query takes are not served, and a hierarchy that runs
/// in a circle ends.
#[test]
fn the_terms_a_filter_reads_are_bounded() {
    let of = |id: u64, edit: &dyn Fn(&mut content::Content)| {
        let site = term_filters_site(edit);
        let children = format!("categories[terms]={id}&categories[include_children]=1");
        let target = format!("/?rest_route=/wp/v2/posts&_fields=id&{children}");
        let served = ask(&site, "visitor", "GET", &target);
        (served.status == 200).then(|| String::from_utf8(served.body).unwrap())
    };
    let listed = |edit: &dyn Fn(&mut content::Content)| of(9831, edit);
    let found = Some(r#"[{"id":9871},{"id":9872}]"#.to_string());
    // The terms at the top are under none, not under 0.
    let unstored = |content: &mut content::Content| {
        content.options.remove("category_children");
    };
    assert_eq!(listed(&unstored), found);
    assert_eq!(of(0, &unstored).as_deref(), Some("[]"));
    let asked = |hierarchy: &str| {
        listed(&|content| {
            let stored = hierarchy.as_bytes().to_vec();
            content.options.insert("category_children".into(), stored);
        })
    };
    assert_eq!(asked(""), found);
    assert_eq!(asked("s:1:\"x\";"), found);
    // The fixture has four categories.
    let crowded = |terms: u64| {
        listed(&|content| {
            content.options.remove("category_children");
            let row = |id| content::Row {
                taxonomy: "category".into(),
                term: hyscribe_model::Term {
                    id,
                    parent: 1,
                    ..hyscribe_model::Term::default()
                },
                group: 0,
                taxonomy_id: id,
            };
            content.terms.extend((20_000..20_000 + terms - 4).map(row));
        })
    };
    assert_eq!(crowded(5_000), found);
    assert_eq!(crowded(5_001), None);
    let under = |count: usize| {
        let ids = (0..count).map(|i| format!("i:{i};i:{};", 20_000 + i));
        let ids: String = ids.collect();
        format!("a:1:{{i:9831;a:{count}:{{{ids}}}}}")
    };
    // The term asked for is one of the 5000.
    assert!(asked(&under(4_999)).is_some());
    assert_eq!(asked(&under(5_000)), None);
    // The terms of every filter count together.
    let two = |count: usize| {
        let site = term_filters_site(|content| {
            let stored = under(count).into_bytes();
            content.options.insert("category_children".into(), stored);
        });
        let filters = "categories[terms]=9831&categories[include_children]=1&tags=900000";
        let target = format!("/?rest_route=/wp/v2/posts&{filters}");
        ask(&site, "visitor", "GET", &target).status
    };
    assert_eq!((two(4_998), two(4_999)), (200, 501));
    let circle = "a:2:{i:9831;a:1:{i:0;i:9833;}i:9833;a:2:{i:0;i:9831;i:1;i:9833;}}";
    assert_eq!(asked(circle), found);
}

/// A parent's terms and the terms with posts under them are read from the
/// terms where no hierarchy is stored; a taxonomy with more terms than a
/// query takes is not served.
#[test]
fn the_terms_under_a_parent_are_read_from_the_terms() {
    let list = |edit: &dyn Fn(&mut content::Content), target: &str| {
        let site = term_filters_site(|content| edit(content));
        let served = ask(&site, "visitor", "GET", target);
        (served.status, String::from_utf8(served.body).unwrap())
    };
    let under = "/?rest_route=/wp/v2/categories&parent=9831&_fields=id&orderby=id";
    let kept = "/?rest_route=/wp/v2/categories&hide_empty=1&_fields=id&orderby=id";
    for target in [under, kept] {
        let stored = list(&|_| {}, target);
        assert_eq!(stored.0, 200, "{target}");
        let unstored = |content: &mut content::Content| {
            content.options.remove("category_children");
        };
        assert_eq!(list(&unstored, target), stored, "{target}");
        let no_array = |content: &mut content::Content| {
            content
                .options
                .insert("category_children".into(), b"x".to_vec());
        };
        assert_eq!(list(&no_array, target), stored, "{target}");
    }
    assert_ne!(list(&|_| {}, under).1, "[]");
    let crowded = |content: &mut content::Content| {
        content.options.remove("category_children");
        let row = |id| content::Row {
            taxonomy: "category".into(),
            term: hyscribe_model::Term {
                id,
                parent: 1,
                ..hyscribe_model::Term::default()
            },
            group: 0,
            taxonomy_id: id,
        };
        content.terms.extend((20_000..25_001).map(row));
    };
    assert_eq!(list(&crowded, under).0, 501);
    // A list that needs no hierarchy reads none.
    let top = "/?rest_route=/wp/v2/categories&parent=0&_fields=id";
    assert_eq!(list(&crowded, top).0, 200);
    let tags = |content: &mut content::Content| {
        crowded(content);
        for row in content.terms.iter_mut().filter(|row| row.term.id >= 20_000) {
            row.taxonomy = "post_tag".into();
        }
    };
    let used = "/?rest_route=/wp/v2/tags&hide_empty=1&_fields=id";
    assert_eq!(list(&tags, used).0, 200);
}

/// A read's lists hold 5000 items together, whoever sends them in a body,
/// which a URL has no room for: more are not served, and none is compared
/// with every other.
#[test]
fn the_items_a_read_lists_are_bounded() {
    let site = term_filters_site(|_| {});
    let asked = |method: &str, route: &str, body: String| {
        let case = RestCase {
            who: "administrator".into(),
            method: method.into(),
            target: format!("/?rest_route=/wp/v2/{route}"),
            flags: "json".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: body.into_bytes(),
        };
        serve_with(&site, &case).status
    };
    let ids = |count: u32| {
        let ids = (0..count).map(|id| format!("\"{}\"", 900_000 + id));
        ids.collect::<Vec<_>>().join(",")
    };
    for (route, name) in [
        ("posts", "include"),
        ("posts", "exclude"),
        ("posts", "author"),
        ("posts", "categories"),
        ("posts", "tags_exclude"),
        ("pages", "parent"),
        ("comments", "exclude"),
        ("comments", "author_exclude"),
        ("categories", "include"),
        ("tags", "exclude"),
        ("tags", "slug"),
        ("users", "include"),
        ("users", "exclude"),
        ("media", "parent_exclude"),
        ("search", "exclude"),
    ] {
        let list = |count| format!("{{\"{name}\":[{}]}}", ids(count));
        assert_eq!(asked("GET", route, list(4_990)), 200, "{route} {name}");
        assert_eq!(asked("GET", route, list(5_001)), 501, "{route} {name}");
        assert_eq!(asked("HEAD", route, list(5_001)), 501, "{route} {name}");
        // A text is a list of what its commas part.
        let text = format!("{{\"{name}\":\"{}\"}}", ids(200_000).replace('"', ""));
        assert_eq!(asked("GET", route, text), 501, "{route} {name}");
    }
    // The lists count together, and those in a filter's own arguments.
    let two = |count| format!("{{\"include\":[{}],\"exclude\":[1]}}", ids(count));
    assert_eq!(asked("GET", "categories", two(4_999)), 200);
    assert_eq!(asked("GET", "categories", two(5_000)), 501);
    let terms = |count| format!("{{\"categories\":{{\"terms\":[{}]}}}}", ids(count));
    assert_eq!(asked("GET", "posts", terms(4_990)), 200);
    assert_eq!(asked("GET", "posts", terms(5_000)), 501);
    // What a write sends is its own checks' to bound.
    let written = format!("{{\"title\":\"a\",\"slug\":[{}]}}", ids(5_001));
    assert_eq!(asked("POST", "posts", written), 400);
}

/// A post is asked to have at most 256 terms of a taxonomy: they are counted
/// for each post.
#[test]
fn the_terms_a_post_has_all_of_are_bounded() {
    let site = term_filters_site(|_| {});
    let asked = |count: u32| {
        let terms: Vec<String> = (0..count).map(|id| (900_000 + id).to_string()).collect();
        let terms = terms.join(",");
        let filter = format!("categories[terms]={terms}&categories[operator]=AND");
        let target = format!("/?rest_route=/wp/v2/posts&{filter}");
        ask(&site, "visitor", "GET", &target).status
    };
    assert_eq!(asked(256), 200);
    assert_eq!(asked(257), 501);
}

/// A route described without arguments or a schema gains nothing of an
/// extension's taxonomies.
#[test]
fn a_description_without_arguments_is_left() {
    let site = core_taxes_site();
    let bare = json(r#"{"endpoints":[{"methods":["GET"]}],"schema":{"type":"object"}}"#);
    // The taxonomies are linked for the request the thread serves.
    assert_eq!(get(&site, "visitor", "/?rest_route=/wp/v2/posts/1").0, 200);
    assert_eq!(crate::posts::Kind::Post.own_taxonomies().len(), 3);
    let linked = crate::described::linked("/wp/v2/posts", bare.clone());
    assert_eq!(linked, bare);
}

/// The terms of an extension's taxonomy are saved with a post as the type's
/// own are, by who may assign them.
#[test]
fn a_post_s_save_has_the_terms_of_an_extension_s_taxonomy() {
    let site = core_taxes_site();
    let saved = |body: &str| {
        let asked = Asked::new("administrator", "PUT", "/wp/v2/posts/1", body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        let terms = plan.map(|plan| match plan.write {
            Write::Save(save) => save.registered_terms,
            other => panic!("{other:?}"),
        });
        (terms, served.status)
    };
    let body = r#"{"topics":[9802],"ext_mark":[9804,9803]}"#;
    let terms = vec![("ext_topic", vec![9802]), ("ext_mark", vec![9804, 9803])];
    assert_eq!(saved(body), (Some(terms), 200));
    assert_eq!(saved(r#"{"title":"x"}"#), (Some(Vec::new()), 200));
    assert_eq!(saved(r#"{"ext_kept":[9805]}"#), (None, 403));
}

/// A `rest_base` with a slash is the type's, not core posts', and a type
/// registered under another base answers its own route only.
#[test]
fn a_base_with_a_slash_is_served_as_its_type() {
    let ticket = |base: &str| {
        let args = format!(
            r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}","supports":["title"]}}"#
        );
        posts_site(vec![post_type("ext_ticket", &args)], &[], false)
    };
    let site = ticket("shop/orders");
    let (status, body) = get(&site, "visitor", "/?rest_route=/wp/v2/shop/orders/9801");
    assert_eq!(status, 200);
    assert_eq!(body.get_str("type"), Some(&text("ext_ticket")));
    let (status, body) = get(&site, "visitor", "/?rest_route=/wp/v2/shop/orders");
    assert_eq!(status, 200);
    assert_eq!(body.as_array().unwrap().len(), 2);
    let (status, _) = get(&site, "visitor", "/?rest_route=/wp/v2/shop");
    assert_eq!(status, 404);
    // The registration changes between requests: the old base is gone.
    let other = ticket("tickets");
    let (status, _) = get(&other, "visitor", "/?rest_route=/wp/v2/shop/orders/9801");
    assert_eq!(status, 404);
    let (status, body) = get(&other, "visitor", "/?rest_route=/wp/v2/tickets/9801");
    assert_eq!(status, 200);
    assert_eq!(body.get_str("type"), Some(&text("ext_ticket")));
}

/// A registration is kept once: the same fields and taxonomies give the same
/// type, labels that differ too, and other fields, taxonomies or names another.
#[test]
fn a_registration_is_kept_once() {
    use crate::posts::Own;
    let fields = json(r#"{"rest_base":"kept-once","supports":{"title":true}}"#);
    let other = json(r#"{"rest_base":"kept-twice","supports":{"title":true}}"#);
    let labelled =
        json(r#"{"rest_base":"kept-once","supports":{"title":true},"labels":{"name":"12 left"}}"#);
    let of = |name: &str, fields: &Value, taxonomies: &[(&str, &str)]| {
        let taxonomies = taxonomies
            .iter()
            .map(|(name, base)| (name.to_string(), base.to_string()));
        Own::of(name, fields, taxonomies.collect()).unwrap()
    };
    let first = of("ext_kept", &fields, &[]);
    assert!(std::ptr::eq(first, of("ext_kept", &fields, &[])));
    assert!(std::ptr::eq(first, of("ext_kept", &labelled, &[])));
    assert!(!std::ptr::eq(first, of("ext_kept", &other, &[])));
    assert!(!std::ptr::eq(first, of("ext_other", &fields, &[])));
    let zones = of("ext_kept", &fields, &[("ext_zone", "zones")]);
    assert!(!std::ptr::eq(first, zones));
    assert!(!std::ptr::eq(
        zones,
        of("ext_kept", &fields, &[("ext_zone", "areas")])
    ));
    assert!(std::ptr::eq(
        zones,
        of("ext_kept", &fields, &[("ext_zone", "zones")])
    ));
}

/// What is kept for the process is bounded: 32 registrations of a type,
/// none of them past 16 KiB, and those kept go on being served.
#[test]
fn the_registrations_kept_are_bounded() {
    use crate::posts::Own;
    let based = |base: String| {
        Value::Array(vec![(
            Key::String(b"rest_base".to_vec()),
            text(base.as_bytes()),
        )])
    };
    let of = |name: &str, base: String| Own::of(name, &based(base), Vec::new());
    for n in 0..32 {
        assert!(of("ext_many", format!("many-{n}")).is_some(), "{n}");
    }
    assert!(of("ext_many", "many-32".into()).is_none());
    assert!(of("ext_many", "many-31".into()).is_some());
    // Serialized: `a:1:{s:9:"rest_base";s:<5 digits>:"...";}`.
    let around = hyscribe_phpser::encode(&based("b".repeat(10_000))).len() - 10_000;
    let most = (16 << 10) - around;
    assert!(of("ext_big", "b".repeat(most + 1)).is_none());
    assert!(of("ext_big", "b".repeat(most)).is_some());
    let zones = |base: usize| {
        let zones = vec![("zone".to_string(), "z".repeat(base))];
        Own::of("ext_zoned", &based("b".repeat(10_000)), zones)
    };
    let most = most - 10_000 - "zone".len();
    assert!(zones(most + 1).is_none());
    assert!(zones(most).is_some());
    // A request of a type that can be kept no more serves no route of it.
    let ticket = |base: &str| {
        let args = format!(
            r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}","supports":["title"]}}"#
        );
        posts_site(vec![post_type("ext_many", &args)], &[], false)
    };
    let route = |base: &str| format!("/?rest_route=/wp/v2/{base}");
    assert_eq!(get(&ticket("many-33"), "visitor", &route("many-33")).0, 404);
}

/// A taxonomy's registration is kept once for the fields its terms are
/// served by, whatever its labels, and within the bounds of a post type's.
#[test]
fn the_taxonomies_kept_are_bounded() {
    use crate::terms::Own;
    let of = |name: &str, base: &str, label: &str| {
        let fields = Value::Array(vec![
            (Key::String(b"rest_base".to_vec()), text(base.as_bytes())),
            (Key::String(b"name".to_vec()), text(label.as_bytes())),
        ]);
        Own::of(name, &fields)
    };
    let first = of("ext_zone_kept", "zones-0", "1 left").unwrap();
    let labelled = of("ext_zone_kept", "zones-0", "2 left").unwrap();
    assert!(std::ptr::eq(first, labelled));
    let other = of("ext_zone_other", "zones-0", "1 left").unwrap();
    assert!(!std::ptr::eq(first, other));
    for n in 1..32 {
        let base = format!("zones-{n}");
        assert!(of("ext_zone_kept", &base, "").is_some(), "{n}");
    }
    assert!(of("ext_zone_kept", "zones-32", "").is_none());
    assert!(of("ext_zone_kept", "zones-31", "").is_some());
    // Serialized: `a:1:{s:9:"rest_base";s:<5 digits>:"...";}`.
    let only = Value::Array(vec![(
        Key::String(b"rest_base".to_vec()),
        text(b"b".repeat(10_000)),
    )]);
    let around = hyscribe_phpser::encode(&only).len() - 10_000;
    let most = (16 << 10) - around;
    assert!(of("ext_zone_big", &"b".repeat(most + 1), "").is_none());
    assert!(of("ext_zone_big", &"b".repeat(most), "").is_some());
}

/// The bounds themselves: the last registration that fits and the first
/// that does not, by name, in all and in bytes.
#[test]
fn a_registration_is_kept_while_there_is_room() {
    use crate::posts::room;
    assert!(room((31, 1023), 16 << 10));
    assert!(!room((32, 1023), 16 << 10));
    assert!(!room((31, 1024), 16 << 10));
    assert!(!room((31, 1023), (16 << 10) + 1));
}

/// A taxonomy's terms are served under its own base, in the requests of the
/// site that registered it.
#[test]
fn a_taxonomy_is_served_where_it_is_registered() {
    let zone = |base: &str| {
        let args = format!(r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}"}}"#);
        posts_site(vec![taxonomy("ext_zone", &["post"], &args)], &[], false)
    };
    let status =
        |site: &Oracle, base: &str| get(site, "visitor", &format!("/?rest_route=/wp/v2/{base}")).0;
    let zones = zone("zones");
    assert_eq!(status(&zones, "zones"), 200);
    assert_eq!(status(&zones, "areas"), 404);
    assert_eq!(status(&zone("areas"), "zones"), 404);
    let none = posts_site(Vec::new(), &[], false);
    assert_eq!(status(&none, "zones"), 404);
}

/// A taxonomy under another namespace is not served on `wp/v2`, and one on a
/// route core serves leaves core's terms there.
#[test]
fn a_taxonomy_takes_no_route_of_another() {
    let zone = |given: &str| {
        let args = format!(r#"{{"public":true,"show_in_rest":true,{given}}}"#);
        posts_site(vec![taxonomy("ext_zone", &["post"], &args)], &[], false)
    };
    let shop = zone(r#""rest_namespace":"shop/v1","rest_base":"zones""#);
    let (status, _) = get(&shop, "visitor", "/?rest_route=/wp/v2/zones");
    assert_eq!(status, 404);
    let categories = zone(r#""rest_base":"categories""#);
    let (status, body) = get(&categories, "visitor", "/?rest_route=/wp/v2/categories/1");
    assert_eq!(status, 200);
    assert_eq!(body.get_str("taxonomy"), Some(&text("category")));
}

/// A visitor reads the terms of a published post only where its own type is
/// viewable, whatever the site's other types are.
#[test]
fn the_terms_of_a_hidden_type_s_post_are_not_a_visitor_s() {
    let status = |public: bool| {
        let ticket = format!(
            r#"{{"public":{public},"show_in_rest":true,"map_meta_cap":true,"supports":["title"]}}"#
        );
        let mut registered = vec![
            taxonomy(
                "ext_zone",
                &["ext_ticket"],
                r#"{"public":true,"show_in_rest":true,"rest_base":"zones"}"#,
            ),
            post_type("ext_ticket", &ticket),
        ];
        if !public {
            registered.push(post_type("ext_lease", r#"{"public":true}"#));
        }
        front_end_reads(&registered);
        let site = posts_site(registered, &[], false);
        get(&site, "visitor", "/?rest_route=/wp/v2/zones&post=9801").0
    };
    assert_eq!(status(true), 200);
    assert_eq!(status(false), 401);
}

/// A type under another namespace is not served on `wp/v2`.
#[test]
fn a_type_of_another_namespace_is_not_on_wp_v2() {
    let site = posts_site(
        vec![post_type(
            "ext_ticket",
            r#"{"public":true,"show_in_rest":true,"rest_namespace":"shop/v1","rest_base":"orders","supports":["title"]}"#,
        )],
        &[],
        false,
    );
    for route in ["/wp/v2/orders", "/wp/v2/orders/9801", "/wp/v2/ext_ticket"] {
        let (status, _) = get(&site, "visitor", &format!("/?rest_route={route}"));
        assert_eq!(status, 404, "{route}");
    }
}

/// The types a request reads are its own site's: the next request on the
/// thread, of a site with other registrations or none, never sees them,
/// also after a panic, and a type under a route core serves does not take
/// it over.
#[test]
fn a_request_never_sees_the_registrations_of_the_one_before() {
    let ticket = |base: &str| {
        let args = format!(
            r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}","supports":["title"]}}"#
        );
        posts_site(vec![post_type("ext_ticket", &args)], &[], false)
    };
    let route = |base: &str| format!("/?rest_route=/wp/v2/{base}/9801");
    let with = ticket("tickets");
    assert_eq!(get(&with, "visitor", &route("tickets")).0, 200);
    // A site with none.
    let none = posts_site(Vec::new(), &[], false);
    assert_eq!(get(&none, "visitor", &route("tickets")).0, 404);
    // Another base.
    let other = ticket("orders");
    assert_eq!(get(&other, "visitor", &route("tickets")).0, 404);
    assert_eq!(get(&other, "visitor", &route("orders")).0, 200);
    // After a panic in the middle of a request.
    let panicked = std::panic::catch_unwind(|| {
        let site = ticket("tickets");
        let _ = ask(&site, "visitor", "GET", &route("tickets"));
        panic!("a request that fails");
    });
    assert!(panicked.is_err());
    assert_eq!(get(&none, "visitor", &route("tickets")).0, 404);
    // An early refusal before any route is read.
    let refused = ask(&with, "visitor", "POST", &route("tickets"));
    assert_eq!(refused.status, 401);
    assert_eq!(get(&none, "visitor", &route("tickets")).0, 404);
    // A type on core's `posts` route leaves core's controller alone.
    let posts = ticket("posts");
    let (status, body) = get(&posts, "visitor", "/?rest_route=/wp/v2/posts/1");
    assert_eq!(status, 200);
    assert_eq!(body.get_str("type"), Some(&text("post")));
}

/// The kind a route is of: an extension's type is only known from the
/// request's registrations, and a route of no type is refused.
#[test]
fn a_route_of_no_type_is_refused() {
    use crate::posts::Kind;
    for (route, name) in [
        ("/wp/v2/posts/(?P<id>[\\d]+)", "post"),
        ("/wp/v2/pages", "page"),
        ("/wp/v2/media", "attachment"),
    ] {
        assert_eq!(Kind::of(route).unwrap().name(), name, "{route}");
    }
    for route in ["/wp/v2/ext-tickets", "/wp/v2/", "/", "/ext/v1/posts"] {
        let refused = Kind::of(route).unwrap_err();
        assert_eq!(refused.data, crate::RestError::not_ported().data, "{route}");
    }
}

/// View configs, entity actions and fields, template lookups and `can_edit_any`
/// follow the post types and taxonomies extensions register.
#[test]
fn own_entities_and_templates_follow_catalog() {
    let registered = vec![
        taxonomy(
            "ext_ticket_kind",
            &["ext_ticket"],
            r#"{"show_in_rest":true,"capabilities":{"manage_terms":"manage_kinds"}}"#,
        ),
        taxonomy("ext_hidden_tax", &["ext_ticket"], r#"{}"#),
        post_type(
            "ext_ticket",
            r#"{"labels":{"name":"Tickets","singular_name":"Ticket"},"public":true,"show_in_rest":true,"rest_base":"ext-tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","editor","excerpt","author","revisions","comments"],"taxonomies":["ext_ticket_kind"]}"#,
        ),
        post_type(
            "ext_lease",
            r#"{"labels":{"name":"Leases","singular_name":"Lease"},"public":true,"show_in_rest":true,"rest_base":"ext-leases","capability_type":"lease","hierarchical":true,"supports":["title","editor","page-attributes","thumbnail","post-formats"]}"#,
        ),
        post_type(
            "ext_private",
            r#"{"public":false,"show_in_rest":true,"hierarchical":true,"supports":["title"]}"#,
        ),
        post_type(
            "ext_notes",
            r#"{"public":true,"show_in_rest":true,"supports":{"editor":{"notes":true},"page-attributes":true}}"#,
        ),
        post_type("ext_hidden", r#"{"public":true,"show_in_rest":false}"#),
    ];
    let default = content::default_install();
    let caps = |names: &[&str]| {
        let entries = names
            .iter()
            .map(|cap| (Key::String(cap.as_bytes().to_vec()), Value::Bool(true)))
            .collect();
        encode(&Value::Array(entries))
    };
    let mut usermeta = default.usermeta.clone();
    let admin = caps(&[
        "administrator",
        "edit_tickets",
        "edit_leases",
        "manage_kinds",
    ]);
    usermeta.push((1, "wp_capabilities".into(), admin));
    // User 703 holds only the tickets' capability, no core `edit_posts`.
    let ticket_only = caps(&["read", "edit_tickets"]);
    usermeta.push((703, "wp_capabilities".into(), ticket_only));
    let content = Box::leak(Box::new(content::Content {
        options: default.options.clone(),
        usermeta,
        users: default.users.clone(),
        ..content::Content::default()
    }));
    let site = Oracle {
        registered,
        ..Oracle::over(content, false)
    };
    assert!(site.core_links().is_empty());
    let catalog = crate::own_types::Catalog::over(&site);
    let ticket = catalog.post_type("ext_ticket").unwrap();
    assert_eq!(crate::own_types::fields_name(ticket), "ext_ticket");
    assert!(catalog.post_type("ext_hidden").is_none());
    assert!(catalog.taxonomy("ext_ticket_kind").is_some());
    assert!(catalog.taxonomy("ext_hidden_tax").is_none());

    // View config: permission checks and the type's own `all_items` label.
    let ticket_view = "/?rest_route=/wp/v2/view-config&kind=postType&name=ext_ticket";
    let (status, body) = get(&site, "administrator", ticket_view);
    assert_eq!(status, 200);
    assert_eq!(
        body.get_path(&["view_list", "0", "title"]),
        Some(&text("Tickets"))
    );
    let kind_view = "/?rest_route=/wp/v2/view-config&kind=taxonomy&name=ext_ticket_kind";
    let hidden_type = "/?rest_route=/wp/v2/view-config&kind=postType&name=ext_hidden";
    let hidden_tax = "/?rest_route=/wp/v2/view-config&kind=taxonomy&name=ext_hidden_tax";
    for (who, target, expected) in [
        ("visitor", ticket_view, 401),
        ("editor", ticket_view, 403),
        ("administrator", hidden_type, 404),
        ("administrator", kind_view, 200),
        ("editor", kind_view, 403),
        ("administrator", hidden_tax, 404),
    ] {
        assert_eq!(get(&site, who, target).0, expected, "{who} {target}");
    }

    // Entity actions and fields reflect each type's supports and visibility.
    let ids = |who: &str, route: &str, name: &str, key: &str| -> Vec<String> {
        let target = format!("/?rest_route=/wp/v2/{route}&kind=postType&name={name}");
        let (status, body) = get(&site, who, &target);
        assert_eq!(status, 200, "{who} {target}");
        body.get_str(key)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, item)| {
                String::from_utf8(item.get_str("id").unwrap().to_php_string()).unwrap()
            })
            .collect()
    };
    let ticket_actions = ids("contributor", "entity-actions", "ext_ticket", "actions");
    assert!(ticket_actions.contains(&"view-post".into()));
    assert!(ticket_actions.contains(&"view-post-revisions".into()));
    assert!(ticket_actions.contains(&"rename-post".into()));
    assert!(!ticket_actions.contains(&"order-pages".into()));

    let lease_actions = ids("administrator", "entity-actions", "ext_lease", "actions");
    assert!(lease_actions.contains(&"view-post".into()));
    assert!(lease_actions.contains(&"order-pages".into()));
    assert!(!lease_actions.contains(&"view-post-revisions".into()));

    let private_actions = ids("administrator", "entity-actions", "ext_private", "actions");
    assert!(!private_actions.contains(&"view-post".into()));

    let ticket_fields = ids("contributor", "entity-fields", "ext_ticket", "fields");
    for expected in [
        "author",
        "comment_status",
        "discussion",
        "excerpt",
        "slug",
        "title",
    ] {
        assert!(ticket_fields.contains(&expected.into()), "{expected}");
    }
    assert!(!ticket_fields.contains(&"parent".into()));
    assert!(!ticket_fields.contains(&"notesCount".into()));

    let lease_fields = ids("administrator", "entity-fields", "ext_lease", "fields");
    for expected in ["featured_media", "format", "parent", "slug"] {
        assert!(lease_fields.contains(&expected.into()), "{expected}");
    }

    let private_fields = ids("administrator", "entity-fields", "ext_private", "fields");
    assert!(!private_fields.contains(&"slug".into()));

    let notes_fields = ids("administrator", "entity-fields", "ext_notes", "fields");
    assert!(notes_fields.contains(&"notesCount".into()));

    // A parent takes both a hierarchical type and `page-attributes`.
    assert!(!private_fields.contains(&"parent".into()));
    assert!(!notes_fields.contains(&"parent".into()));

    // Templates lookup: a user with only `edit_tickets` passes `can_edit_any`,
    // and the hierarchy resolves `single-<ext>` and `single-<ext>-<post>` to `single`.
    for slug in ["single-ext_ticket", "single-ext_lease-lease-one"] {
        let target = format!("/?rest_route=/wp/v2/templates/lookup&slug={slug}");
        let (status, body) = get(&site, "contributor", &target);
        assert_eq!(status, 200, "{slug}");
        let single = text("twentytwentyfive//single");
        assert_eq!(body.get_str("id"), Some(&single), "{slug}");
        assert_eq!(get(&site, "subscriber", &target).0, 403, "{slug}");
    }
    let tax = crate::templates::query::hierarchy(
        b"taxonomy-ext_ticket_kind-bug",
        false,
        b"",
        (&catalog.types, &catalog.taxonomies),
    );
    let expected_tax = [
        &b"taxonomy-ext_ticket_kind-bug"[..],
        b"taxonomy-ext_ticket_kind",
        b"taxonomy",
        b"archive",
        b"index",
    ];
    let expected_tax: Vec<Vec<u8>> = expected_tax.into_iter().map(<[u8]>::to_vec).collect();
    assert_eq!(tax, expected_tax);
}

/// A type under a base core serves besides the posts' leaves that route to
/// core's controller, and a method no endpoint of an extension's route takes
/// is refused as it is on core's like route.
#[test]
fn an_extensions_routes_take_the_methods_of_the_routes_they_are_like() {
    let ticket = |base: &str| {
        let args = format!(
            r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}","supports":["title"]}}"#
        );
        posts_site(vec![post_type("ext_ticket", &args)], &[], false)
    };
    let none = posts_site(Vec::new(), &[], false);
    let route = |base: &str| format!("/?rest_route=/wp/v2/{base}");
    let tags = ticket("tags");
    assert_eq!(
        ask(&tags, "visitor", "GET", &route("tags")),
        ask(&none, "visitor", "GET", &route("tags"))
    );
    let site = ticket("tickets");
    for (own, like) in [("tickets", "posts"), ("tickets/9801", "posts/1")] {
        let own = ask(&site, "visitor", "PROPFIND", &route(own));
        let like = ask(&site, "visitor", "PROPFIND", &route(like));
        assert_eq!(
            own.status,
            like.status,
            "{}",
            String::from_utf8_lossy(&own.body)
        );
    }
    let genres = with(
        vec![taxonomy("ext_genre", &["post"], r#"{"show_in_rest":true}"#)],
        false,
    );
    let own = ask(&genres, "visitor", "PROPFIND", &route("ext_genre"));
    let like = ask(&genres, "visitor", "PROPFIND", &route("tags"));
    assert_eq!(own.status, like.status);
}

/// An extension's taxonomy answers on its own route under `wp/v2`, as core's
/// taxonomy it is like does, and a method the route has no endpoint for is
/// refused.
#[test]
fn an_extensions_taxonomy_answers_on_its_route() {
    let site = with(
        vec![taxonomy(
            "ext_genre",
            &["post"],
            r#"{"show_in_rest":true,"rest_base":"genres"}"#,
        )],
        false,
    );
    let (status, terms) = get(&site, "visitor", "/?rest_route=/wp/v2/genres");
    assert_eq!(status, 200);
    assert_eq!(terms, Value::Array(Vec::new()));
    let (status, missing) = get(&site, "visitor", "/?rest_route=/wp/v2/genres/99");
    assert_eq!(status, 404);
    assert_eq!(missing.get_str("code"), Some(&text("rest_term_invalid")));
    let (status, _) = get(&site, "visitor", "/?rest_route=/wp/v2/nothings");
    assert_eq!(status, 404);
}

/// A taxonomy whose base another's starts with leaves a path to that other
/// when it has no endpoint for the method, as PHP goes on to the next route,
/// and a base that is no regular expression matches no path.
#[test]
fn a_route_without_the_method_leaves_the_path_to_the_next() {
    let genre = |name: &str, base: &str| {
        taxonomy(
            name,
            &["post"],
            &format!(r#"{{"show_in_rest":true,"rest_base":"{base}"}}"#),
        )
    };
    let site = with(
        vec![
            genre("ext_broken", "gen(res"),
            genre("ext_ninth", "genres/9"),
            genre("ext_genre", "genres"),
        ],
        false,
    );
    let route = "/?rest_route=/wp/v2/genres/9";
    let (status, listed) = get(&site, "visitor", route);
    assert_eq!((status, listed), (200, Value::Array(Vec::new())));
    let deleted = ask(&site, "visitor", "DELETE", route);
    let body = json_decode(&deleted.body).unwrap();
    assert_eq!(body.get_str("code"), Some(&text("rest_term_invalid")));
    let unserved = ask(&site, "visitor", "PROPFIND", route);
    assert_eq!(unserved.status, 404);
}

/// A post type whose base is no pattern has no route, and the types after it
/// keep theirs.
#[test]
fn a_type_whose_base_is_no_pattern_has_no_route() {
    let kind = |name: &str, base: &str| {
        let args = format!(r#"{{"public":true,"show_in_rest":true,"rest_base":"{base}"}}"#);
        post_type(name, &args)
    };
    let site = posts_site(
        vec![kind("ext_broken", "tick(et"), kind("ext_note", "notes")],
        &[],
        false,
    );
    let (status, note) = get(&site, "visitor", "/?rest_route=/wp/v2/notes/9805");
    assert_eq!((status, note.get_str("id")), (200, Some(&Value::Int(9805))));
    let (status, _) = get(&site, "visitor", "/?rest_route=/wp/v2/tick(et");
    assert_eq!(status, 404);
}

/// An attachment inherits its parent's status only where the parent's type is
/// shown in REST: comments on one of a hidden type are not read.
#[test]
fn a_comment_on_an_attachment_of_a_hidden_type_is_not_read() {
    let hidden = post_type("ext_hidden", r#"{"public":true,"show_in_rest":false}"#);
    let under = |parent: u64| {
        let site = posts_site_with(vec![hidden.clone()], &[], false, |content| {
            let mut row = content.comments[0].clone();
            (row.comment.id, row.comment.post_id) = (9_901, 9_901);
            content.comments.push(row);
            content.posts.push(hyscribe_model::Post {
                id: 9_901,
                parent,
                post_type: "attachment".into(),
                status: "inherit".into(),
                ..hyscribe_model::Post::default()
            });
        });
        get(&site, "visitor", "/?rest_route=/wp/v2/comments/9901").0
    };
    assert_eq!(under(1), 200);
    assert_eq!(under(9_806), 401);
}

/// A ticket's registration, whose posts the administrator edits.
fn ticket() -> Registered {
    post_type(
        "ext_ticket",
        r#"{"public":true,"show_in_rest":true,"supports":["title","editor","custom-fields","revisions"]}"#,
    )
}

/// The meta a write of the ticket 9802 plans, and its error once written.
fn ticket_meta(site: &Oracle, meta: &str) -> (Vec<(String, MetaWrite)>, Option<Value>) {
    meta_of(site, 9802, meta)
}

/// As [`ticket_meta`], of the ticket `id`.
fn meta_of(site: &Oracle, id: u64, meta: &str) -> (Vec<(String, MetaWrite)>, Option<Value>) {
    let body = format!(r#"{{"meta":{meta}}}"#);
    let route = format!("/wp/v2/ext_ticket/{id}");
    let asked = Asked::new("administrator", "POST", &route, &body);
    let (plan, _) = on(site, &asked, Outcome::Written(id));
    let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
        panic!("no save for {meta}");
    };
    let error = save.meta_error.map(|error| error.into_data());
    (save.registered_meta, error)
}

/// A null deletes what is stored, which may be nothing; a list no one may
/// write is refused once the post is written.
#[test]
fn a_ticket_s_meta_is_deleted_or_refused() {
    let mut site = posts_site(vec![ticket()], &[], false);
    site.metas.push(crate::RegisteredMeta {
        subtype: "ext_ticket".into(),
        key: "_ext_list".into(),
        args: json(r#"{"type":"string","single":false,"show_in_rest":true}"#),
    });
    assert_eq!(
        ticket_meta(&site, r#"{"ext_priority":null}"#),
        (vec![], None)
    );
    let set = ticket_meta(&site, r#"{"ext_priority":"high"}"#);
    let high = MetaWrite::Set(text("high"));
    assert_eq!(set, (vec![("ext_priority".into(), high)], None));
    let (writes, error) = ticket_meta(&site, r#"{"_ext_list":["a"]}"#);
    assert_eq!(writes, []);
    let error = error.unwrap();
    assert_eq!(error.get_str("code"), Some(&text("rest_cannot_update")));
    assert_eq!(error.get_path(&["data", "status"]), Some(&Value::Int(403)));
}

/// The meta stored for a ticket is changed row by row, and only where it
/// changes; a value its schema refuses, and one no one may write, is told
/// once the post is written.
#[test]
fn a_ticket_s_stored_meta_changes_as_its_schema_allows() {
    let odd = OWN_POSTS.replace("'ext_count','7'", "'ext_count','many'");
    let content = content::default_install_with(&odd);
    let site = posts_site_over(content, (vec![ticket()], &[], false), |_| ());
    let written = |meta: &str| meta_of(&site, 9801, meta);
    let name = |key: &str| key.to_string();
    let deleted = vec![(name("ext_priority"), MetaWrite::Delete)];
    assert_eq!(written(r#"{"ext_priority":null}"#), (deleted, None));
    assert_eq!(written(r#"{"ext_priority":"high"}"#), (vec![], None));
    let rows = MetaWrite::Rows {
        remove: vec![text("a")],
        add: vec![text("c")],
    };
    let changed = vec![(name("ext_labels"), rows)];
    assert_eq!(written(r#"{"ext_labels":["b","c"]}"#), (changed, None));
    for (meta, code, status) in [
        (r#"{"ext_count":null}"#, "rest_invalid_stored_value", 500),
        (
            r#"{"ext_labels":["a",null]}"#,
            "rest_invalid_stored_value",
            500,
        ),
        (r#"{"ext_count":"x"}"#, "rest_invalid_type", 400),
        (r#"{"_ext_secret":null}"#, "rest_cannot_delete", 403),
        (r#"{"_ext_secret":"x"}"#, "rest_cannot_update", 403),
    ] {
        let (writes, error) = written(meta);
        assert_eq!(writes, [], "{meta}");
        let error = error.unwrap();
        assert_eq!(error.get_str("code"), Some(&text(code)), "{meta}");
        let told = error.get_path(&["data", "status"]);
        assert_eq!(told, Some(&Value::Int(status)), "{meta}");
    }
}

/// Data given for a code before its last is kept beside it, as the errors
/// after the first are, and only then.
#[test]
fn an_error_keeps_the_data_given_before() {
    let odd = OWN_POSTS.replace("'ext_count','7'", "'ext_count','many'");
    let content = content::default_install_with(&odd);
    let site = posts_site_over(content, (vec![ticket()], &[], false), |_| ());
    let kept = |meta: &str| {
        let error = meta_of(&site, 9801, meta).1.unwrap();
        let errors = error.get_str("additional_errors");
        let errors = errors.map(|errors| errors.as_array().unwrap().len());
        (error.get_str("additional_data").cloned(), errors)
    };
    assert_eq!(kept(r#"{"ext_count":null}"#), (None, None));
    let both = kept(r#"{"ext_count":null,"ext_labels":["a",null]}"#);
    assert_eq!(both, (Some(json(r#"[{"status":500}]"#)), Some(1)));
}

/// The description of an extension's post names its own taxonomy, has the
/// links of what the type supports and none of the arguments it does not.
#[test]
fn a_description_is_of_the_type_s_own_supports_and_taxonomies() {
    let kinds = taxonomy(
        "ext_kind",
        &["ext_ticket"],
        r#"{"show_in_rest":true,"hierarchical":true}"#,
    );
    let site = posts_site(vec![ticket(), kinds], &[], false);
    let target = "/?rest_route=/wp/v2/ext_ticket/9801";
    let served = ask(&site, "visitor", "OPTIONS", target);
    let described = json_decode(&served.body).unwrap();
    let args = described.get_path(&["endpoints", "1", "args"]).unwrap();
    let properties = described.get_path(&["schema", "properties"]).unwrap();
    for own in [args, properties] {
        assert_eq!(own.get_str("sticky"), None);
        let terms = own.get_path(&["ext_kind", "description"]).unwrap();
        let said = String::from_utf8(terms.to_php_string()).unwrap();
        assert!(said.contains("in the ext_kind taxonomy"), "{said}");
    }
    let kind = properties.get_path(&["slug", "type"]);
    assert_eq!(kind, Some(&text("string")));
    let meta = properties.get_path(&["meta", "properties"]).unwrap();
    assert!(meta.get_str("ext_priority").is_some(), "{meta:?}");
    let links = described.get_path(&["schema", "links"]).unwrap();
    let links = links.as_array().unwrap().iter();
    let actions: Vec<_> = links.filter_map(|(_, link)| link.get_str("rel")).collect();
    let publish = text("https://api.w.org/action-publish");
    assert!(actions.contains(&&publish), "{actions:?}");
}

/// A batch takes a write of an extension's type as it takes one of a post.
#[test]
fn a_batch_reaches_an_extension_s_type() {
    let site = posts_site(vec![ticket()], &[], false);
    let body = r#"{"requests":[{"method":"DELETE","path":"/wp/v2/ext_ticket/9801"}]}"#;
    let asked = Asked::new("visitor", "POST", "/batch/v1", body);
    let (plan, served) = on(&site, &asked, Outcome::Written(9801));
    assert!(plan.is_none());
    assert_eq!(served.status, 207);
    let body = json_decode(&served.body).unwrap();
    let answer = body.get_path(&["responses", "0", "body", "code"]);
    assert_eq!(answer, Some(&text("rest_cannot_delete")));
}

/// Meta of a type REST answers have no value for here, or of none, is left
/// out.
#[test]
fn a_meta_of_another_type_is_left_out() {
    let mut site = posts_site(vec![ticket()], &[], false);
    for (key, args) in [
        (
            "ext_array",
            r#"{"type":"array","single":true,"show_in_rest":true}"#,
        ),
        ("ext_none", r#"{"single":true,"show_in_rest":true}"#),
    ] {
        site.metas.push(crate::RegisteredMeta {
            subtype: "ext_ticket".into(),
            key: key.into(),
            args: json(args),
        });
    }
    let (status, post) = get(&site, "visitor", "/?rest_route=/wp/v2/ext_ticket/9801");
    assert_eq!(status, 200);
    let shown = keys(post.get_str("meta").unwrap());
    assert!(shown.iter().any(|key| key == "ext_priority"), "{shown:?}");
    assert!(
        !shown
            .iter()
            .any(|key| key == "ext_array" || key == "ext_none")
    );
}

/// The user meta an extension registered with `show_in_rest` is in the
/// users' `meta`, in the view context and, after the persisted preferences,
/// in the edit one, cast to its type; a key not shown in REST, of another
/// type than string, integer and boolean, or not registered is not.
#[test]
fn registered_user_meta_is_served_with_the_user() {
    let default = content::default_install();
    let mut usermeta = default.usermeta.clone();
    for (key, value) in [
        ("ext_nick", "Ada"),
        ("ext_count", "7"),
        ("ext_quiet", "q"),
        ("ext_unregistered", "u"),
    ] {
        usermeta.push((1, key.into(), value.as_bytes().to_vec()));
    }
    let content = Box::leak(Box::new(content::Content {
        options: default.options.clone(),
        usermeta,
        users: default.users.clone(),
        ..content::Content::default()
    }));
    let meta = |key: &str, args: &str| crate::RegisteredMeta {
        subtype: String::new(),
        key: key.into(),
        args: json(args),
    };
    let site = Oracle {
        user_metas: vec![
            meta(
                "ext_nick",
                r#"{"type":"string","single":true,"show_in_rest":true}"#,
            ),
            meta(
                "ext_count",
                r#"{"type":"integer","single":true,"show_in_rest":true}"#,
            ),
            meta("ext_list", r#"{"type":"string","show_in_rest":true}"#),
            meta("ext_quiet", r#"{"type":"string","single":true}"#),
            meta(
                "ext_object",
                r#"{"type":"object","single":true,"show_in_rest":true}"#,
            ),
        ],
        ..Oracle::over(content, false)
    };
    let (status, user) = get(&site, "administrator", "/?rest_route=/wp/v2/users/1");
    assert_eq!(status, 200);
    let shown = user.get_str("meta").unwrap();
    assert_eq!(keys(shown), ["ext_nick", "ext_count", "ext_list"]);
    assert_eq!(shown.get_str("ext_nick"), Some(&text("Ada")));
    assert_eq!(shown.get_str("ext_count"), Some(&Value::Int(7)));
    assert!(shown.get_str("ext_list").unwrap().is_empty());
    let target = "/?rest_route=/wp/v2/users/1&context=edit";
    let (_, user) = get(&site, "administrator", target);
    let edit = keys(user.get_str("meta").unwrap());
    let kept = ["persisted_preferences", "ext_nick", "ext_count", "ext_list"];
    assert_eq!(edit, kept);
    // Without a registered key the view context's `meta` is empty.
    let bare = Oracle::over(content, false);
    let (_, user) = get(&bare, "administrator", "/?rest_route=/wp/v2/users/1");
    assert!(user.get_str("meta").unwrap().is_empty());
}

/// An autosave with a meta that is kept in revisions is not ported; one
/// without it is planned.
#[test]
fn an_autosave_of_a_revisioned_meta_is_not_ported() {
    let mut site = posts_site(vec![ticket()], &[], false);
    for (key, kept) in [("ext_kept", "true"), ("ext_loose", "false")] {
        site.metas.push(crate::RegisteredMeta {
            subtype: "ext_ticket".into(),
            key: key.into(),
            args: json(&format!(
                r#"{{"type":"string","single":true,"show_in_rest":true,"revisions_enabled":{kept}}}"#
            )),
        });
    }
    let autosaved = |body: &str| {
        let target = "/wp/v2/ext_ticket/9802/autosaves";
        let asked = Asked::new("administrator", "POST", target, body);
        let (plan, served) = on(&site, &asked, Outcome::Written(9802));
        (plan.is_some(), served.status)
    };
    assert_eq!(autosaved(r#"{"meta":{"ext_kept":"x"}}"#), (false, 501));
    assert_eq!(autosaved(r#"{"meta":{"ext_loose":"x"}}"#), (true, 200));
    assert_eq!(autosaved(r#"{"title":"x"}"#), (true, 200));
}

/// A taxonomy whose base is one of the type's own arguments has one entry in
/// the description, as its array has one key.
#[test]
fn a_description_lists_an_argument_once() {
    let site = posts_site(
        vec![
            ticket(),
            taxonomy(
                "ext_slug",
                &["ext_ticket"],
                r#"{"show_in_rest":true,"rest_base":"slug"}"#,
            ),
        ],
        &[],
        false,
    );
    let served = ask(
        &site,
        "visitor",
        "OPTIONS",
        "/?rest_route=/wp/v2/ext_ticket",
    );
    assert_eq!(served.status, 200);
    let described = json_decode(&served.body).unwrap();
    let args = described.get_path(&["endpoints", "1", "args"]).unwrap();
    let named = keys(args).into_iter().filter(|name| name == "slug");
    assert_eq!(named.count(), 1);
}

/// An extension's block styles are those of their own block, after the
/// theme's or in their place.
#[test]
fn a_block_type_lists_the_block_styles_of_extensions() {
    let styles = |block_styles, block: &str| {
        let site = Oracle {
            block_styles,
            ..Oracle::over(content::default_install(), false)
        };
        let target = format!("/?rest_route=/wp/v2/block-types/core/{block}&_fields=styles");
        let (_, body) = get(&site, "administrator", &target);
        let listed = body.get_str("styles").and_then(Value::as_array).unwrap();
        let named = |(_, style): &(Key, Value)| style.get_str("name").unwrap().to_php_string();
        listed.iter().map(named).collect::<Vec<_>>()
    };
    let own = || vec![("core/list".to_string(), json(r#"{"name":"own"}"#))];
    let plain = styles((false, Vec::new()), "list");
    assert!(!plain.is_empty());
    let added = [plain.clone(), vec![b"own".to_vec()]].concat();
    assert_eq!(styles((false, own()), "list"), added);
    assert_eq!(styles((true, own()), "list"), [b"own"]);
    let other = styles((false, Vec::new()), "separator");
    assert_eq!(styles((false, own()), "separator"), other);
}

/// A menu item of a type or taxonomy an extension registers names its
/// labels whether or not REST shows it.
#[test]
fn menu_items_name_the_labels_of_registered_objects() {
    let mut sql = String::new();
    let rows = [
        (891, "post_type_archive", "ext_secret"),
        (892, "post_type", "ext_secret"),
        (893, "taxonomy", "ext_quirk"),
        (894, "post_type", "ext_shown"),
        (895, "taxonomy", "ext_open"),
        (896, "post_type", "ext_plain"),
        (897, "taxonomy", "ext_bare"),
    ];
    for (id, kind, object) in rows {
        sql.push_str(&format!(
            "INSERT INTO `wp_posts` VALUES ({id},1,'2026-11-07 10:00:00','2026-11-07 10:00:00','','','','publish','closed','closed','','{id}','','','2026-11-07 10:00:00','2026-11-07 10:00:00','',0,'',1,'nav_menu_item','',0);\n\
             INSERT INTO `wp_postmeta` VALUES ({id}1,{id},'_menu_item_type','{kind}'),({id}2,{id},'_menu_item_object','{object}'),({id}3,{id},'_menu_item_object_id','0');\n"
        ));
    }
    sql.push_str(
        "INSERT INTO `wp_posts` VALUES (898,1,'2026-11-07 10:00:00','2026-11-07 10:00:00','','Own title','','publish','closed','closed','','898','','','2026-11-07 10:00:00','2026-11-07 10:00:00','',0,'',1,'nav_menu_item','',0);\n\
         INSERT INTO `wp_postmeta` VALUES (8981,898,'_menu_item_type','post_type'),(8982,898,'_menu_item_object','ext_plain'),(8983,898,'_menu_item_object_id','0');\n",
    );
    let content: &'static content::Content =
        Box::leak(Box::new(content::default_install_with(&sql)));
    let site = Oracle {
        registered: vec![
            post_type(
                "ext_secret",
                r#"{"labels":{"singular_name":"Secret","archives":"All secrets"}}"#,
            ),
            post_type(
                "ext_shown",
                r#"{"show_in_rest":true,"labels":{"singular_name":"Shown"}}"#,
            ),
            taxonomy("ext_quirk", &["post"], r#"{"label":"Quirks"}"#),
            taxonomy(
                "ext_open",
                &["post"],
                r#"{"show_in_rest":true,"label":"Open"}"#,
            ),
            post_type("ext_plain", "{}"),
            taxonomy("ext_bare", &["post"], "{}"),
        ],
        ..Oracle::over(content, false)
    };
    let query = "&context=edit&_fields=title,type_label,invalid";
    let item = |id: u64| {
        let target = format!("/?rest_route=/wp/v2/menu-items/{id}{query}");
        let (status, item) = get(&site, "administrator", &target);
        assert_eq!(status, 200, "{id}");
        item
    };
    let label = |item: &Value| item.get_path(&["type_label"]).map(Value::to_php_string);
    let invalid = |item: &Value| item.get_path(&["invalid"]).cloned();
    let archive = item(891);
    assert_eq!(
        archive.get_path(&["title", "raw"]),
        Some(&text("All secrets"))
    );
    assert_eq!(invalid(&archive), Some(Value::Bool(false)));
    let secret = item(892);
    assert_eq!(label(&secret), Some(b"Secret".to_vec()));
    assert_eq!(invalid(&secret), Some(Value::Bool(true)));
    assert_eq!(label(&item(893)), Some(b"Quirks".to_vec()));
    assert_eq!(label(&item(894)), Some(b"Shown".to_vec()));
    assert_eq!(label(&item(895)), Some(b"Open".to_vec()));
    // Without labels of their own, those of a post and a tag.
    assert_eq!(label(&item(896)), Some(b"Post".to_vec()));
    assert_eq!(label(&item(897)), Some(b"Tag".to_vec()));
    // A title of its own is the item's, not the object's.
    let titled = item(898);
    assert_eq!(titled.get_path(&["title", "raw"]), Some(&text("Own title")));
}
