// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers on the templates' routes and a site's global
//! styles post, `tests/golden/templates.tsv` over the default install and
//! `templates-custom.tsv` over `reference/rest/templates-custom.sql`,
//! replayed for every identity.

use std::sync::OnceLock;

use hyscribe_phpser::json_encode;
use hyscribe_testkit::{RestCase, rest_cases, rest_headers, unhex};

use super::content::hooked;
use super::query::{Kind, file_slugs, hierarchy};
use crate::response::{list, text};
use crate::tests::content::{Content, default_install, default_install_with};
use crate::tests::serve_over;

/// `get_item()` reads only the theme's file for `source=plugin` too, as
/// for `source=theme`.
#[test]
fn a_plugin_source_is_the_theme_file() {
    let content = custom();
    let ask = |source: &str| RestCase {
        who: "administrator".into(),
        method: "GET".into(),
        target: format!("/?rest_route=/wp/v2/templates/twentytwentyfive//index&source={source}"),
        flags: String::new(),
        status: 200,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    let theme = serve_over(content, &ask("theme"));
    assert_eq!(serve_over(content, &ask("plugin")), theme);
    assert_ne!(serve_over(content, &ask("x")), theme);
}

/// Each case of `reference/rest/hierarchy-golden.php`.
#[test]
fn hierarchies_are_php_s() {
    let golden = include_str!("../../tests/golden/hierarchy.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (slug, prefix) = (unhex(fields[0]), unhex(fields[2]));
        let ours = hierarchy(&slug, fields[1] == "1", &prefix);
        let ours = list(ours.into_iter().map(text).collect());
        let what = String::from_utf8_lossy(&slug).into_owned();
        assert_eq!(json_encode(&ours).unwrap(), fields[3].as_bytes(), "{what}");
    }
    assert_eq!(golden.lines().count(), 44);
}

/// Each of the theme's parts reads the same wrapped in a template part
/// block, as PHP hooks it, or not.
#[test]
fn theme_parts_need_no_wrapper() {
    let theme = hyscribe_render::theme::twentytwentyfive();
    for slug in file_slugs(&theme, Kind::Part) {
        let (content, _) = theme.part(slug.as_bytes()).unwrap();
        let stylesheet = b"twentytwentyfive";
        assert_eq!(
            hooked(content, true, stylesheet),
            hooked(content, false, stylesheet),
            "{slug}"
        );
    }
}

/// The theme footer's credit, which names HyScribe, as JSON.
pub(crate) const CREDIT: [&str; 2] = [
    "Designed with <a href=\\\"https:\\/\\/wordpress.org\\\" rel=\\\"nofollow\\\">WordPress<\\/a>",
    "Designed with <a href=\\\"https:\\/\\/github.com\\/hyscaler\\/HyScribe\\\" rel=\\\"nofollow\\\">HyScribe<\\/a>",
];

/// Templates and global styles whose answers are not ported.
const UNPORTED: &str = concat!(
    "INSERT INTO `wp_terms` VALUES (761,'twentytwentyfive','twentytwentyfive',0);\n",
    "INSERT INTO `wp_term_taxonomy` VALUES (761,761,'wp_theme','',0,4);\n",
    "INSERT INTO `wp_posts` VALUES ",
    "(761,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','x','','','publish','closed','closed','','page-about','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0),",
    "(762,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','x','Plugged','','publish','closed','closed','','plugged','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0),",
    "(763,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','<!-- wp:pattern {\"slug\":\"core/query-standard-posts\"} /-->','Cored','','publish','closed','closed','','cored','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0),",
    "(764,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','{\"version\":3,\"isGlobalStylesUserThemeJSON\":true,\"styles\":{\"background\":{\"backgroundImage\":{\"url\":\"x.png\"}}}}','Pictured','','publish','closed','closed','','wp-global-styles-twentytwentyfive','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_global_styles','',0);\n",
    "INSERT INTO `wp_term_relationships` VALUES (761,761,0),(762,761,0),(763,761,0),(764,761,0);\n",
    "INSERT INTO `wp_postmeta` VALUES (761,762,'origin','plugin');\n",
);

fn custom() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        default_install_with(include_str!(
            "../../../../reference/rest/templates-custom.sql"
        ))
    })
}

fn replay(golden: &str, content: &'static Content) -> usize {
    let cases = rest_cases(golden);
    for case in &cases {
        let served = serve_over(content, case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = String::from_utf8_lossy(&case.body).replace(CREDIT[0], CREDIT[1]);
        assert_eq!(String::from_utf8_lossy(&served.body), body, "{what}");
    }
    cases.len()
}

#[test]
fn answers_match_php_over_the_default_install() {
    let golden = include_str!("../../tests/golden/templates.tsv");
    assert_eq!(replay(golden, default_install()), 6 * 85);
}

#[test]
fn answers_match_php_over_customised_templates() {
    let golden = include_str!("../../tests/golden/templates-custom.tsv");
    assert_eq!(replay(golden, custom()), 6 * 42);
}

/// A template titled after the page its slug names, one a plugin added,
/// one with a pattern of core's, and the lists that hold them, a theme file
/// found by `realpath()`, an empty lookup's fields, global styles naming a
/// theme file, a route of the templates' not ported, and every write are
/// answered 501.
#[test]
fn what_is_not_ported_answers_501() {
    let content: &'static Content = Box::leak(Box::new(default_install_with(UNPORTED)));
    let targets = [
        (
            "GET",
            "/?rest_route=/wp/v2/templates/twentytwentyfive//page-about",
        ),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/twentytwentyfive//plugged",
        ),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/twentytwentyfive//cored",
        ),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/twentytwentyfive%252F%252Fa%252Eb",
        ),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/lookup&slug=&_fields=id",
        ),
        ("GET", "/?rest_route=/wp/v2/global-styles/764"),
        ("GET", "/?rest_route=/wp/v2/templates"),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/lookup&slug=page-about",
        ),
        (
            "GET",
            "/?rest_route=/wp/v2/templates/twentytwentyfive//index/revisions",
        ),
    ];
    for (method, target) in targets {
        let case = RestCase {
            who: "administrator".into(),
            method: method.into(),
            target: target.into(),
            flags: String::new(),
            status: 501,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        let served = serve_over(content, &case);
        assert_eq!(served.status, 501, "{method} {target}");
        assert!(served.headers.is_empty() && served.body.is_empty());
    }
}

/// A pattern block naming a pattern the theme does not have, and that is not
/// core's, is skipped as PHP skips an unregistered pattern; core's are not
/// ported.
#[test]
fn an_unregistered_pattern_is_left_as_it_is() {
    let theme = hyscribe_render::theme::load("twentytwentyfour", None);
    let resolve = |content: &[u8]| super::content::resolve_patterns(&theme, content, b"http://x");
    for slug in ["clients-section", "other/x", "twentytwentyfive/header"] {
        let content = format!("<!-- wp:pattern {{\"slug\":\"{slug}\"}} /-->");
        assert_eq!(resolve(content.as_bytes()).unwrap(), content.as_bytes());
    }
    assert!(resolve(b"<!-- wp:pattern {\"slug\":\"core/x\"} /-->").is_err());
}

/// A theme pattern's bundled image is under the site's own content URL, not
/// the exported site's: what a template read answers on a site elsewhere.
#[test]
fn a_pattern_resolves_its_theme_urls_under_the_site() {
    let theme = hyscribe_render::theme::load("twentytwentyfive", None);
    let content = b"<!-- wp:pattern {\"slug\":\"twentytwentyfive/hidden-404\"} /-->";
    let own = b"http://127.0.0.1:8180";
    let resolved = super::content::resolve_patterns(&theme, content, own).unwrap();
    let resolved = String::from_utf8(resolved).unwrap();
    let image =
        "http://127.0.0.1:8180/wp-content/themes/twentytwentyfive/assets/images/404-image.webp";
    assert!(resolved.contains(image), "{resolved}");
    assert!(!resolved.contains("127.0.0.1:8081"));
}

/// Hooked types of an extension: a filter of `hooked_block_types` adds a
/// block after the title of a template, and last in a template part.
struct AfterTitle(std::sync::Mutex<Vec<Vec<u8>>>);

impl hyscribe_model::hooks::Dispatch for AfterTitle {
    fn attached(&self, hook: &str) -> bool {
        hook == "hooked_block_types"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        let anchor = args.get(1).and_then(hyscribe_phpser::Value::as_bytes);
        let mut types = value.as_array().unwrap_or_default().to_vec();
        // The kinds of template the filter is handed.
        if let Some(kind) = args
            .get(2)
            .and_then(|c| c.get_str("type"))
            .and_then(hyscribe_phpser::Value::as_bytes)
        {
            self.0.lock().unwrap().push(kind.to_vec());
        }
        // The template the filter is handed is the whole template.
        let whole = args.get(2).is_some_and(|context| {
            let field = |name: &str| {
                context
                    .get_str(name)
                    .and_then(hyscribe_phpser::Value::as_bytes)
            };
            field("title") == Some(&b"T"[..])
                && field("description") == Some(&b"About"[..])
                && field("status") == Some(&b"publish"[..])
                && field("source") == Some(&b"theme"[..])
                && field("content") == Some(&b"<!-- wp:post-title /-->"[..])
        });
        let named =
            anchor == Some(&b"core/post-title"[..]) || anchor == Some(&b"core/template-part"[..]);
        if whole && named {
            types.push((
                hyscribe_phpser::Key::Int(0),
                hyscribe_phpser::Value::String(b"ext/late".to_vec()),
            ));
        }
        hyscribe_phpser::Value::Array(types)
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// A template to hook: titled `T`, in part or not.
fn template_of(kind: super::query::Kind, content: &[u8]) -> super::query::Template {
    super::query::Template {
        id: b"theme//index".to_vec(),
        theme: b"theme".to_vec(),
        content: content.to_vec(),
        slug: b"index".to_vec(),
        source: "theme",
        origin: None,
        kind,
        description: b"About".to_vec(),
        title: b"T".to_vec(),
        status: "publish".into(),
        wp_id: 0,
        has_theme_file: true,
        is_custom: true,
        author: 0,
        post_types: None,
        area: None,
        modified: None,
        date: None,
    }
}

#[test]
fn a_template_is_hooked_by_extensions() {
    use super::content::extension_hooked;
    use super::query::Kind;
    let spy = std::sync::Arc::new(AfterTitle(std::sync::Mutex::new(Vec::new())));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = spy.clone();
    let content = b"<!-- wp:post-title /-->";
    let page = template_of(Kind::Template, content);
    let part = template_of(Kind::Part, content);
    assert!(extension_hooked(&page, b"theme", None).is_none());
    let (template, part) = hyscribe_model::hooks::scoped(&dispatch, || {
        (
            extension_hooked(&page, b"theme", None),
            extension_hooked(&part, b"theme", None),
        )
    });
    let template = String::from_utf8(template.unwrap()).unwrap();
    assert!(template.contains("<!-- wp:ext/late /-->"), "{template}");
    assert!(part.is_some());
    // A template is handed over as one, and a part as a part.
    let kinds = spy.0.lock().unwrap();
    assert!(kinds.iter().any(|kind| kind == b"wp_template"));
    assert!(kinds.iter().any(|kind| kind == b"wp_template_part"));
    let (first, last) = (kinds.first().unwrap(), kinds.last().unwrap());
    assert_eq!(
        (first.as_slice(), last.as_slice()),
        (&b"wp_template"[..], &b"wp_template_part"[..])
    );
}
