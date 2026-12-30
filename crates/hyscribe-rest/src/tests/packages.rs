// SPDX-License-Identifier: AGPL-3.0-or-later

//! The themes, menu locations and editor routes under a classic theme
//! installed as a package, against PHP's answers with Twenty Twenty-One
//! active (`reference/package-themes/golden.sh`).

use std::sync::{Arc, OnceLock};

use hyscribe_phpser::{Key, Value, json_decode, json_encode, unserialize};
use hyscribe_render::theme::{Package, Registers, Theme, classic_global_styles, packaged};
use hyscribe_testkit::{RestCase, rest_cases, rest_headers, unhex};

use super::content::{Content, default_install_with};
use super::{Oracle, serve_with};
use crate::{Context, PackagedTheme};

/// A theme package as the site serves it.
pub(super) struct Served {
    pub(super) theme: Theme,
    /// The menu locations its setup registers.
    pub(super) menus: Vec<(String, String)>,
}

/// `$_wp_theme_features` of Twenty Twenty-One and its `style.css`, as PHP
/// has them.
fn recorded() -> Vec<(String, Value)> {
    let rows = include_str!("../../../hyscribe-http/tests/golden/package-supports.tsv").lines();
    let rows = rows.map(|row| {
        let (name, value) = row.split_once('\t').unwrap();
        (name.to_string(), unserialize(&unhex(value)).unwrap())
    });
    rows.collect()
}

/// The packages of the oracle's site, and a child whose parent it lacks.
pub(super) fn installed() -> Vec<PackagedTheme> {
    let style = recorded().into_iter().find(|(name, _)| name == "style.css");
    let theme = |slug: &str, style: &[u8], screenshot| PackagedTheme {
        slug: slug.into(),
        style: style.to_vec(),
        screenshot,
    };
    vec![
        theme(
            "twentytwentyone",
            &style.unwrap().1.to_php_string(),
            Some("png"),
        ),
        theme("orphan", b"Theme Name: Orphan\nTemplate: gone", None),
        theme(
            "hs-json",
            include_bytes!("../../../../reference/package-themes/themes/hs-json/style.css"),
            None,
        ),
        theme(
            "hs-json-child",
            include_bytes!("../../../../reference/package-themes/themes/hs-json-child/style.css"),
            None,
        ),
        theme(
            "hs-plain",
            include_bytes!("../../../../reference/package-themes/themes/hs-plain/style.css"),
            Some("png"),
        ),
    ]
}

/// The theme `slug` with `features`, its menu locations and `registers`.
fn package(
    slug: &str,
    features: Vec<(String, Value)>,
    menus: &[(&str, &str)],
    registers: Registers,
) -> Served {
    let support = |feature: &str| {
        let mut known = features.iter();
        let known = known.find(|(name, _)| name == feature);
        known.map_or(Value::Bool(false), |(_, value)| value.clone())
    };
    let global = classic_global_styles((None, None), None, &support);
    let formats = [
        "aside", "chat", "gallery", "link", "image", "quote", "status", "video", "audio",
    ];
    let formats = if support("post-formats") == Value::Bool(false) {
        Vec::new()
    } else {
        formats.to_vec()
    };
    Served {
        theme: packaged(Package {
            slug: slug.into(),
            template: slug.into(),
            style: String::new(),
            global: Arc::new(global),
            features,
            formats,
            templates: vec![(
                "page-wide.php".into(),
                "Wide".into(),
                vec!["page".into(), "own".into()],
            )],
            variations: Box::new(|| (Vec::new(), Vec::new())),
            parts: Box::new(Default::default),
            registers,
        }),
        menus: menus
            .iter()
            .map(|(name, label)| (name.to_string(), label.to_string()))
            .collect(),
    }
}

/// The site with Twenty Twenty-One active, and `options` more.
fn site(options: &str) -> Oracle {
    static PACKAGE: OnceLock<Served> = OnceLock::new();
    let served = PACKAGE.get_or_init(|| {
        let mut features = recorded();
        features.retain(|(name, _)| name != "style.css");
        let menus = [("primary", "Primary menu"), ("footer", "Secondary menu")];
        package("twentytwentyone", features, &menus, Registers::default())
    });
    let active = "INSERT INTO `wp_options` VALUES (9901,'template','twentytwentyone','yes'),\
        (9902,'stylesheet','twentytwentyone','yes');\n";
    let state = include_str!("../../../../reference/rest/package-twentytwentyone.sql");
    let content = default_install_with(&format!("{active}{options}{state}"));
    let content: &'static Content = Box::leak(Box::new(content));
    Oracle {
        package: Some(served),
        ..Oracle::over(content, false)
    }
}

/// What `who` is answered at `target`.
fn asked(site: &Oracle, method: &str, target: &str) -> (u16, String) {
    let case = RestCase {
        who: "administrator".into(),
        method: method.into(),
        target: format!("/?rest_route=/wp/v2/{target}"),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    let served = serve_with(site, &case);
    (served.status, String::from_utf8(served.body).unwrap())
}

/// `body`, a list of themes, without Twenty Twenty-Two, embedded here and
/// not among the oracle's themes.
fn without_twenty_two(body: &[u8]) -> Vec<u8> {
    let listed = json_decode(body).unwrap();
    let listed = listed.as_array().unwrap().iter();
    let listed = listed.filter(|(_, theme)| {
        let slug = theme.get_str("stylesheet").and_then(Value::as_bytes);
        slug != Some(b"twentytwentytwo")
    });
    let listed = (0..)
        .map(Key::Int)
        .zip(listed.map(|(_, theme)| theme.clone()));
    json_encode(&Value::Array(listed.collect())).unwrap()
}

#[test]
fn a_package_s_routes_answer_as_php() {
    let cases = rest_cases(include_str!(
        "../../tests/golden/package-twentytwentyone.tsv"
    ));
    let site = site("");
    let routes = [
        "/wp/v2/themes",
        "/wp/v2/menu-locations",
        "/wp/v2/entity-",
        "/wp/v2/view-config",
        "/wp/v2/template",
        "/wp/v2/types",
        "/core/template-part&",
        "/core/navigation-link&",
    ];
    let mut seen = 0;
    for case in &cases {
        if !routes.iter().any(|route| case.target.contains(route)) {
            continue;
        }
        seen += 1;
        let served = serve_with(&site, case);
        let what = format!("{} {} {}", case.who, case.method, case.target);
        assert_eq!(served.status, case.status, "{what}");
        let lists = case.target.contains("/themes&") && served.status == 200;
        let every = lists && !case.target.contains("status=active");
        let (mut ours, mut php) = (rest_headers(&served.headers), case.headers.clone());
        let body = if every {
            ours.retain(|header| !header.to_lowercase().starts_with("x-wp-total:"));
            php.retain(|header| !header.to_lowercase().starts_with("x-wp-total:"));
            without_twenty_two(&served.body)
        } else {
            served.body
        };
        php.sort();
        assert_eq!(ours, php, "{what}");
        assert_eq!(
            String::from_utf8_lossy(&body),
            String::from_utf8_lossy(&case.body),
            "{what}"
        );
    }
    assert!(seen > 100, "{seen}");
}

/// A classic theme's patterns are listed after core's, or alone where it took
/// `core-block-patterns` off.
#[test]
fn a_package_lists_core_s_patterns_while_it_supports_them() {
    let active = "INSERT INTO `wp_options` VALUES (9901,'template','twentytwentyone','yes'),\
        (9902,'stylesheet','twentytwentyone','yes');\n";
    let content: &'static Content = Box::leak(Box::new(default_install_with(active)));
    let listed = |features: Vec<(String, Value)>| {
        let own = json_decode(br#"{"name":"own/a","title":"A","content":"<p>a</p>"}"#).unwrap();
        let registers = Registers {
            patterns: vec![("own/a".into(), own)],
            ..Registers::default()
        };
        let served = package("twentytwentyone", features, &[], registers);
        let site = Oracle {
            package: Some(Box::leak(Box::new(served))),
            ..Oracle::over(content, false)
        };
        let (status, body) = asked(&site, "GET", "block-patterns/patterns&_fields=name");
        assert_eq!(status, 200, "{body}");
        let patterns = json_decode(body.as_bytes()).unwrap();
        let patterns = patterns.as_array().unwrap().iter();
        let names = patterns.map(|(_, pattern)| pattern.get_str("name").unwrap().to_php_string());
        names.collect::<Vec<_>>()
    };
    let own = b"own/a".to_vec();
    assert_eq!(listed(Vec::new()), [own.as_slice()]);
    let both = listed(vec![("core-block-patterns".into(), Value::Bool(true))]);
    assert!(both.len() > 1 && both[0].starts_with(b"core/"), "{both:?}");
    assert_eq!(both.last(), Some(&own));
}

/// A location has the menu the theme's mods assign it, a link to one that
/// exists, and PHP's error for one not registered.
#[test]
fn a_menu_location_names_its_menu() {
    let mods = "INSERT INTO `wp_options` VALUES (9903,'theme_mods_twentytwentyone',\
        'a:1:{s:18:\\\"nav_menu_locations\\\";a:2:{s:7:\\\"primary\\\";i:77;s:6:\\\"footer\\\";i:78;}}','yes');\n\
        INSERT INTO `wp_terms` VALUES (77,'Main','main',0);\n\
        INSERT INTO `wp_term_taxonomy` VALUES (77,77,'nav_menu','',0,0);\n";
    let site = site(mods);
    let (status, primary) = asked(&site, "GET", "menu-locations/primary");
    assert_eq!(status, 200);
    assert!(
        primary.starts_with(r#"{"name":"primary","description":"Primary menu","menu":77,"#),
        "{primary}"
    );
    assert!(
        primary.contains(r#""wp:menu":[{"embeddable":true,"href":"http:\/\/127.0.0.1:8081\/index.php?rest_route=\/wp\/v2\/menus\/77"}]"#),
        "{primary}"
    );
    // The menu of the other is gone: its number stays, without a link.
    let (_, footer) = asked(&site, "GET", "menu-locations/footer");
    assert!(footer.contains(r#""menu":78"#), "{footer}");
    assert!(!footer.contains("wp:menu"), "{footer}");
    let (_, named) = asked(&site, "GET", "menu-locations/footer&_fields=name");
    assert_eq!(named, r#"{"name":"footer"}"#);
    let (_, all) = asked(&site, "GET", "menu-locations");
    assert!(all.starts_with(r#"{"primary":{"name""#), "{all}");
    assert!(all.contains(r#""footer":{"name""#), "{all}");
    assert_eq!(asked(&site, "HEAD", "menu-locations"), (200, String::new()));
    let (status, missing) = asked(&site, "GET", "menu-locations/nowhere");
    assert_eq!(status, 404);
    assert!(missing.contains("rest_menu_location_invalid"), "{missing}");
}

/// A child whose parent is not installed is no theme of the site, and the
/// others are in the order of their folders.
#[test]
fn a_child_without_its_parent_is_not_listed() {
    let site = site("");
    let (_, listed) = asked(&site, "GET", "themes&_fields=stylesheet");
    let listed = json_decode(listed.as_bytes()).unwrap();
    let listed = listed.as_array().unwrap().iter();
    let slugs: Vec<Vec<u8>> = listed
        .map(|(_, theme)| theme.get_str("stylesheet").unwrap().to_php_string())
        .filter(|slug| slug.starts_with(b"hs-") || slug.starts_with(b"o"))
        .collect();
    // `hs-json-child/` sorts before `hs-json/`.
    assert_eq!(slugs, [&b"hs-json-child"[..], b"hs-json", b"hs-plain"]);
    let (status, orphan) = asked(&site, "GET", "themes/orphan");
    assert_eq!(status, 404);
    assert!(orphan.contains("rest_theme_not_found"), "{orphan}");
}

/// A theme's page templates are for the post types they name.
#[test]
fn a_package_s_page_templates_are_accepted() {
    let site = site(
        "INSERT INTO `wp_posts` VALUES (902,1,'2026-11-02 10:00:00','2026-11-02 10:00:00','x','Mine','','publish','closed','closed','','mine','','','2026-11-02 10:00:00','2026-11-02 10:00:00','',0,'http://127.0.0.1:8081/?p=902',0,'wp_template','',0);\n\
         INSERT INTO `wp_term_relationships` VALUES (902,901,0);\n",
    );
    let templates = |site: &Oracle, post_type: &[u8]| {
        let context = Context {
            catalog: Default::default(),
            site,
            user: 1,
            head: false,
            uri: b"/",
            parameters: false,
            remote_addr: b"",
            postpass: None,
            postpass_checks: Default::default(),
            user_agent: None,
            host: b"",
            now: 0,
            given: (None, None),
            endpoint_nonce: None,
        };
        let listed = crate::templates::post_templates(&context, post_type);
        listed.ok().unwrap()
    };
    assert_eq!(templates(&site, b"page"), [b"page-wide.php"]);
    assert_eq!(templates(&site, b"own"), [b"page-wide.php"]);
    // A template saved for the theme counts only with block templates.
    assert!(templates(&site, b"post").is_empty());
    // A block theme's own are for the public types.
    let block = Oracle::over(super::content::default_install(), false);
    assert_eq!(templates(&block, b"page"), [b"page-no-title"]);
    assert!(templates(&block, b"own").is_empty());
}

/// `wp_is_block_theme()` decides whether a template part can be duplicated.
#[test]
fn a_classic_theme_duplicates_no_template_parts() {
    let target = "entity-actions&kind=postType&name=wp_template_part";
    let (status, classic) = asked(&site(""), "GET", target);
    assert_eq!(status, 200, "{classic}");
    assert!(!classic.contains("duplicate-template-part"), "{classic}");
    let block = Oracle::over(super::content::default_install(), false);
    let (_, block) = asked(&block, "GET", target);
    assert!(block.contains("duplicate-template-part"), "{block}");
}

/// `$categories['uncategorized'] ??= __( 'Uncategorized' )`: the label a
/// theme registers stands, and the default fills in for one without.
#[test]
fn a_theme_s_uncategorized_patterns_keep_its_label() {
    let views = |category: &str| {
        let category = (
            "uncategorized".into(),
            json_decode(category.as_bytes()).unwrap(),
        );
        let registers = Registers {
            categories: vec![category],
            ..Registers::default()
        };
        let served = package("twentytwentyone", Vec::new(), &[], registers);
        let site = Oracle {
            package: Some(Box::leak(Box::new(served))),
            ..site("")
        };
        let (status, body) = asked(&site, "GET", "view-config&kind=postType&name=wp_block");
        assert_eq!(status, 200, "{body}");
        assert_eq!(body.matches("\"uncategorized\"").count(), 1, "{body}");
        body
    };
    let own = views(r#"{"name":"uncategorized","label":"Loose"}"#);
    let entry = r#"{"title":"Loose","slug":"uncategorized"}"#;
    assert!(own.contains(entry), "{own}");
    let bare = views(r#"{"name":"uncategorized"}"#);
    let entry = r#"{"title":"Uncategorized","slug":"uncategorized"}"#;
    assert!(bare.contains(entry), "{bare}");
}

#[test]
fn a_package_can_name_an_embedded_parent() {
    let mut site = site("");
    site.embedded_child = true;
    let fields = "&_fields=stylesheet,template,is_block_theme";
    let (status, listed) = asked(&site, "GET", &format!("themes{fields}"));
    assert_eq!(status, 200);
    let (status, child) = asked(&site, "GET", &format!("themes/local-child{fields}"));
    assert_eq!(status, 200);
    assert_eq!(
        child,
        r#"{"stylesheet":"local-child","template":"twentytwentyfive","is_block_theme":true}"#
    );
    assert!(listed.contains(&child));
}
