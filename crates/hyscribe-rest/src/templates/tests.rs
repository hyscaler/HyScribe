// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers on the templates' routes and a site's global
//! styles post, `tests/golden/templates.tsv` over the default install and
//! `templates-custom.tsv` over `reference/rest/templates-custom.sql`,
//! replayed for every identity.

use std::sync::OnceLock;

use hyscribe_phpser::{Value, json_encode};
use hyscribe_render::theme::PluginPatterns;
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
    let core = (crate::types::post_types(), crate::taxonomies::taxonomies());
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (slug, prefix) = (unhex(fields[0]), unhex(fields[2]));
        let ours = hierarchy(&slug, fields[1] == "1", &prefix, core);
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

/// A template titled after the page its slug names, one with a pattern of
/// core's, and the lists that hold them, a theme file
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
    let resolve = |content: &[u8]| {
        super::content::Resolver::new((&theme, &PluginPatterns::default()), b"http://x")
            .resolved(content)
    };
    for slug in ["clients-section", "other/x", "twentytwentyfive/header"] {
        let content = format!("<!-- wp:pattern {{\"slug\":\"{slug}\"}} /-->");
        assert_eq!(resolve(content.as_bytes()).unwrap(), content.as_bytes());
    }
    assert!(resolve(b"<!-- wp:pattern {\"slug\":\"core/x\"} /-->").is_err());
}

/// A package's theme with the patterns `patterns`, by name.
fn patterned(patterns: &[(String, String)]) -> hyscribe_render::theme::Theme {
    use hyscribe_render::theme::{Package, Registers, classic_global_styles, packaged};
    let entry = |(name, content): &(String, String)| {
        let mut entry = Value::Array(Vec::new());
        for (key, value) in [("name", name), ("title", name), ("content", content)] {
            hyscribe_phpser::wp_array_set(&mut entry, &[key], text(value.as_bytes().to_vec()));
        }
        (name.clone(), entry)
    };
    let global = classic_global_styles((None, None), None, &|_| Value::Bool(false));
    packaged(Package {
        slug: "kite".into(),
        template: "kite".into(),
        style: String::new(),
        global: std::sync::Arc::new(global),
        features: Vec::new(),
        formats: Vec::new(),
        templates: Vec::new(),
        variations: Box::new(Default::default),
        parts: Box::new(Default::default),
        registers: Registers {
            patterns: patterns.iter().map(entry).collect(),
            ..Default::default()
        },
    })
}

fn pattern_block(slug: &str) -> String {
    format!("<!-- wp:pattern {{\"slug\":\"{slug}\"}} /-->")
}

/// A pattern inside itself is taken out, however far in, and named again
/// after it is resolved again. One named `core/` is the theme's own.
#[test]
fn a_pattern_inside_itself_is_taken_out() {
    let named = |name: &str, content: String| (name.to_string(), content);
    let theme = patterned(&[
        named("t/a", format!("x{}y", pattern_block("t/b"))),
        named(
            "t/b",
            format!("1{}{}2", pattern_block("t/a"), pattern_block("core/c")),
        ),
        named("core/c", "c".into()),
    ]);
    let resolve = |content: &str| {
        super::content::Resolver::new((&theme, &PluginPatterns::default()), b"http://x")
            .resolved(content.as_bytes())
    };
    let both = [pattern_block("t/a"), pattern_block("t/a")].concat();
    assert_eq!(resolve(&both).unwrap(), b"x1c2yx1c2y");
    assert!(resolve(&pattern_block("core/d")).is_err());
}

/// Patterns resolved are bounded in size, and in how deep they nest: past
/// either a pattern block stays as it is.
#[test]
fn resolved_patterns_are_bounded() {
    use hyscribe_render::blocks::MAX_BLOCK_DEPTH;
    use hyscribe_render::template::MOST_INSERTED;
    let theme = patterned(&[
        ("t/most".into(), "a".repeat(MOST_INSERTED - 1)),
        ("t/one".into(), "b".into()),
    ]);
    let [most, one] = ["t/most", "t/one"].map(pattern_block);
    let content = format!("{most}{one}{one}");
    let resolved = super::content::Resolver::new((&theme, &PluginPatterns::default()), b"http://x")
        .resolved(content.as_bytes());
    let resolved = String::from_utf8(resolved.unwrap()).unwrap();
    assert!(
        resolved.ends_with(&format!("ab{one}")),
        "{}",
        resolved.len()
    );

    let chain: Vec<(String, String)> = (0..MAX_BLOCK_DEPTH + 2)
        .map(|n| {
            (
                format!("t/{n}"),
                format!("{n},{}", pattern_block(&format!("t/{}", n + 1))),
            )
        })
        .collect();
    let theme = patterned(&chain);
    let resolved = super::content::Resolver::new((&theme, &PluginPatterns::default()), b"http://x")
        .resolved(pattern_block("t/0").as_bytes())
        .unwrap();
    let last = MAX_BLOCK_DEPTH - 1;
    let end = format!("{last},{}", pattern_block(&format!("t/{MAX_BLOCK_DEPTH}")));
    let resolved = String::from_utf8(resolved).unwrap();
    assert!(resolved.ends_with(&end), "{resolved}");
}

/// A theme pattern's bundled image is under the site's own content URL, not
/// the exported site's: what a template read answers on a site elsewhere.
#[test]
fn a_pattern_resolves_its_theme_urls_under_the_site() {
    let theme = hyscribe_render::theme::load("twentytwentyfive", None);
    let content = b"<!-- wp:pattern {\"slug\":\"twentytwentyfive/hidden-404\"} /-->";
    let own = b"http://127.0.0.1:8180";
    let resolved = super::content::Resolver::new((&theme, &PluginPatterns::default()), own)
        .resolved(content)
        .unwrap();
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
        plugin: None,
    }
}

/// `get_block_templates`: keeps the first, leaves out the second and answers
/// what the test sets, noting the arguments.
struct Kept(
    std::sync::Mutex<Vec<hyscribe_phpser::Value>>,
    Option<&'static str>,
);

impl hyscribe_model::hooks::Dispatch for Kept {
    fn attached(&self, hook: &str) -> bool {
        hook == "get_block_templates"
    }

    fn filter(
        &self,
        _: &str,
        value: hyscribe_phpser::Value,
        args: &[hyscribe_phpser::Value],
    ) -> hyscribe_phpser::Value {
        self.0.lock().unwrap().extend(args.iter().cloned());
        let mut found = value.as_array().unwrap().to_vec();
        found.truncate(1);
        let more = self
            .1
            .map(|json| hyscribe_phpser::json_decode(json.as_bytes()).unwrap());
        match more {
            Some(hyscribe_phpser::Value::Array(more)) => found.extend(more),
            Some(other) => return other,
            None => {}
        }
        hyscribe_phpser::Value::Array(found)
    }

    fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
}

/// The templates a filter leaves, one it does not change with all it had, one
/// it adds as a new `WP_Block_Template` is, and none without a slug.
#[test]
fn a_filter_changes_the_templates_found() {
    use super::query::{Kind, Query, Template, filtered};
    use hyscribe_phpser::{Value, json_decode};
    let first = Template {
        wp_id: 7,
        source: "custom",
        post_types: Some(vec![Value::String(b"post".to_vec())]),
        area: Some(b"header".to_vec()),
        modified: Some("2026-11-12T00:00:00".into()),
        date: Some("2026-11-11T00:00:00".into()),
        plugin: Some(b"shop".to_vec()),
        origin: Some(b"theme".to_vec()),
        author: 3,
        ..template_of(Kind::Template, b"one")
    };
    let second = Template {
        slug: b"second".to_vec(),
        ..template_of(Kind::Template, b"two")
    };
    let found = || vec![first.clone(), second.clone()];
    let query = Query {
        slug_in: vec![b"index".to_vec()],
        post_type: Some(b"post".to_vec()),
        area: Some(b"header".to_vec()),
        wp_id: None,
    };
    let run = |query: &Query, more| {
        let kept = std::sync::Arc::new(Kept(std::sync::Mutex::new(Vec::new()), more));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = kept.clone();
        let made =
            hyscribe_model::hooks::scoped(&dispatch, || filtered(query, Kind::Template, found()));
        let args = kept.0.lock().unwrap().clone();
        (made, args)
    };
    assert_eq!(filtered(&query, Kind::Template, found()), found());
    let added = r#"[{"slug":"own","id":"shop//own","theme":"shop","source":"plugin","content":"c","wp_id":9,"author":"2","has_theme_file":true,"is_custom":false,"post_types":["page"],"area":"footer","date":"d"},{"slug":""},{"title":"none"},{"slug":"bare","source":"custom"}]"#;
    let (made, args) = run(&query, Some(added));
    let own = Template {
        id: b"shop//own".to_vec(),
        theme: b"shop".to_vec(),
        content: b"c".to_vec(),
        slug: b"own".to_vec(),
        source: "plugin",
        origin: None,
        kind: Kind::Template,
        description: Vec::new(),
        title: Vec::new(),
        status: String::new(),
        wp_id: 9,
        has_theme_file: true,
        is_custom: false,
        author: 2,
        post_types: Some(vec![Value::String(b"page".to_vec())]),
        area: Some(b"footer".to_vec()),
        modified: None,
        date: Some("d".into()),
        plugin: None,
    };
    let bare = Template {
        slug: b"bare".to_vec(),
        source: "custom",
        is_custom: true,
        has_theme_file: false,
        id: Vec::new(),
        theme: Vec::new(),
        content: Vec::new(),
        wp_id: 0,
        author: 0,
        post_types: None,
        area: None,
        date: None,
        ..own.clone()
    };
    assert_eq!(made, [first.clone(), own, bare]);
    let asked =
        r#"{"slug__in":["index"],"area":"header","post_type":"post","slug__not_in":["index"]}"#;
    let kind = Value::String(b"wp_template".to_vec());
    assert_eq!(args, [json_decode(asked.as_bytes()).unwrap(), kind]);
    // An answer that is no list leaves what was found.
    let one = Query {
        wp_id: Some(Value::Int(7)),
        ..Query::default()
    };
    let (made, args) = run(&one, Some("false"));
    assert_eq!(made, found());
    assert_eq!(args.first(), Some(&json_decode(br#"{"wp_id":7}"#).unwrap()));
    // What crossed as it was has every field again.
    let object = |template: &Template| filtered_object(template);
    assert_eq!(object(&first), first);
    assert_eq!(object(&second), second);
}

/// `template` as an answer that changed its title alone holds it, but that
/// title.
fn filtered_object(template: &super::query::Template) -> super::query::Template {
    struct Retitled;
    impl hyscribe_model::hooks::Dispatch for Retitled {
        fn attached(&self, _: &str) -> bool {
            true
        }
        fn filter(
            &self,
            _: &str,
            value: hyscribe_phpser::Value,
            _: &[hyscribe_phpser::Value],
        ) -> hyscribe_phpser::Value {
            let mut found = value.as_array().unwrap().to_vec();
            for (_, one) in &mut found {
                if let hyscribe_phpser::Value::Array(fields) = one {
                    fields.reverse();
                }
            }
            hyscribe_phpser::Value::Array(found)
        }
        fn action(&self, _: &str, _: &[hyscribe_phpser::Value]) {}
    }
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Retitled);
    let query = super::query::Query::default();
    let found = vec![template.clone()];
    let made = hyscribe_model::hooks::scoped(&dispatch, || {
        super::query::filtered(&query, template.kind, found)
    });
    made.into_iter().next().unwrap()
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

/// As the administrator, `method` of `target` over `content`.
fn ask(content: &'static Content, method: &str, target: &str) -> crate::Served {
    let case = RestCase {
        who: "administrator".into(),
        method: method.into(),
        target: target.into(),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    serve_over(content, &case)
}

/// The JSON of an answer, whose status must be 200.
fn json_of(served: &crate::Served) -> Value {
    assert_eq!(
        served.status,
        200,
        "{}",
        String::from_utf8_lossy(&served.body)
    );
    hyscribe_phpser::json_decode(&served.body).unwrap()
}

/// The text at `path` in `value`.
fn at(value: &Value, path: &[&str]) -> Option<String> {
    let found = path
        .iter()
        .try_fold(value, |value, key| value.get_str(key))?;
    Some(String::from_utf8_lossy(&found.to_php_string()).into_owned())
}

/// The slugs of a list.
fn slugs(list: &Value) -> Vec<String> {
    let items = list.as_array().unwrap_or_default().iter();
    items.filter_map(|(_, item)| at(item, &["slug"])).collect()
}

/// What the test's thread has extensions register, for `run`.
fn with_registered<T>(run: impl FnOnce() -> T) -> T {
    use hyscribe_model::block_templates::RegisteredTemplate;
    let template = |plugin: &str, slug: &str, title: &str, author: &str| RegisteredTemplate {
        plugin: plugin.into(),
        slug: slug.into(),
        title: title.into(),
        description: format!("{title} described").into_bytes(),
        content: b"<!-- wp:post-title /-->".to_vec(),
        post_types: vec!["product".into()],
        author: author.into(),
    };
    let registered = vec![
        template("shop", "single-product", "Product", "Shop"),
        template("other", "single-product", "Other product", "Other"),
        template("shop", "404", "Missing", "Shop"),
        template("shop", "index", "Shop index", "Shop"),
        template("shop", "plain", "Plain registered", "Shop"),
        template("shop", "my-custom", "Mine registered", "Shop"),
        RegisteredTemplate {
            post_types: Vec::new(),
            ..template("loose", "page-cart", "Cart", "")
        },
    ];
    crate::tests::site::REGISTERED.set(registered);
    let answer = run();
    crate::tests::site::REGISTERED.set(Vec::new());
    answer
}

/// The registry's templates as `WP_REST_Templates_Controller` answers them:
/// one of a slug the theme has no file of, under any theme's ID and as
/// its `source=plugin`, the first of a slug registered twice; a theme file
/// of a registered slug, which keeps its own; the lists, which hold every
/// registration, a post type's and the lookup; and no template part.
#[test]
fn registered_templates_are_answered() {
    with_registered(|| {
        let content = default_install();
        let get = |target: &str| {
            json_of(&ask(
                content,
                "GET",
                &format!("/?rest_route=/wp/v2/{target}"),
            ))
        };
        let product = get("templates/twentytwentyfive//single-product&context=edit");
        let field = |name: &str| at(&product, &[name]).unwrap_or_default();
        assert_eq!(field("id"), "twentytwentyfive//single-product");
        assert_eq!(field("source"), "plugin");
        assert_eq!(field("origin"), "plugin");
        assert_eq!(at(&product, &["title", "raw"]).unwrap(), "Product");
        assert_eq!(field("description"), "Product described");
        assert_eq!(
            at(&product, &["content", "raw"]).unwrap(),
            "<!-- wp:post-title /-->"
        );
        assert_eq!(product.get_str("has_theme_file"), Some(&Value::Bool(false)));
        assert_eq!(product.get_str("is_custom"), Some(&Value::Bool(true)));
        assert_eq!(product.get_str("author"), Some(&Value::Int(0)));
        assert_eq!(field("author_text"), "Shop");
        assert_eq!(field("original_source"), "plugin");
        assert_eq!(field("plugin"), "shop");
        let elsewhere = get("templates/elsewhere//single-product&context=edit");
        assert_eq!(elsewhere, product);
        let source = get("templates/twentytwentyfive//single-product&context=edit&source=plugin");
        assert_eq!(source, product);
        // Without a name, its namespace.
        let cart = get("templates/twentytwentyfive//page-cart");
        assert_eq!(at(&cart, &["author_text"]).unwrap(), "loose");
        assert_eq!(at(&cart, &["plugin"]).unwrap(), "loose");
        let missing = get("templates/twentytwentyfive//404&context=edit");
        assert_eq!(at(&missing, &["source"]).unwrap(), "theme");
        assert_eq!(at(&missing, &["title", "raw"]).unwrap(), "Page: 404");
        assert_eq!(
            at(&missing, &["author_text"]).unwrap(),
            "Twenty Twenty-Five"
        );
        assert_eq!(at(&missing, &["plugin"]).unwrap(), "shop");
        let theme = hyscribe_render::theme::twentytwentyfive();
        let files = file_slugs(&theme, Kind::Template).count();
        let all = slugs(&get("templates"));
        let registered = [
            "single-product",
            "single-product",
            "plain",
            "my-custom",
            "page-cart",
        ];
        assert_eq!(all.len(), files + registered.len(), "{all:?}");
        assert_eq!(all[files..], registered);
        let products = slugs(&get("templates&post_type=product"));
        assert!(
            products[products.len() - 4..] == registered[..4],
            "{products:?}"
        );
        let posts = slugs(&get("templates&post_type=post"));
        assert!(
            !posts.iter().any(|slug| registered.contains(&slug.as_str())),
            "{posts:?}"
        );
        let found = get("templates/lookup&slug=single-product");
        assert_eq!(
            at(&found, &["id"]).unwrap(),
            "twentytwentyfive//single-product"
        );
        assert!(!slugs(&get("template-parts")).contains(&"single-product".to_string()));
        // The template-parts route answers the template of the slug, as
        // PHP's lookup of a file template does, without the area.
        let part = get("template-parts/twentytwentyfive//single-product");
        assert_eq!(at(&part, &["type"]).unwrap(), "wp_template");
        assert_eq!(at(&part, &["area"]), None);
        let none = ask(
            content,
            "GET",
            "/?rest_route=/wp/v2/template-parts/twentytwentyfive//nothing",
        );
        assert_eq!(none.status, 404);
    });
}

/// The template parts of two plugins for `run`.
fn with_parts<T>(run: impl FnOnce() -> T) -> T {
    use hyscribe_model::block_templates::RegisteredPart;
    let part = |plugin: &str, slug: &str, area: &str, author: &str| RegisteredPart {
        plugin: plugin.into(),
        slug: slug.into(),
        title: format!("{slug} title").into_bytes(),
        description: format!("{slug} described").into_bytes(),
        area: area.into(),
        content: b"<!-- wp:template-part {\"slug\":\"header\"} /-->".to_vec(),
        author: author.into(),
    };
    crate::tests::site::REGISTERED_PARTS.set(vec![
        part("shop", "checkout-header", "header", "Shop"),
        part("shop", "mini-cart", "uncategorized", "Shop"),
        part("shop", "footer", "footer", "Shop"),
        part("other", "other-part", "footer", ""),
    ]);
    let answer = run();
    crate::tests::site::REGISTERED_PARTS.set(Vec::new());
    answer
}

/// A plugin's parts as `WP_REST_Templates_Controller` answers them for a
/// plugin that adds them through the template filters: of the plugin's
/// theme, `plugin` sourced and originated, with a theme file of their own,
/// listed after the theme's parts unless it has the slug, by area; found
/// by their ID; the plugin's name as the author.
#[test]
fn registered_parts_are_answered() {
    with_parts(|| {
        let content = default_install();
        let status =
            |target: &str| ask(content, "GET", &format!("/?rest_route=/wp/v2/{target}")).status;
        let get = |target: &str| {
            json_of(&ask(
                content,
                "GET",
                &format!("/?rest_route=/wp/v2/{target}"),
            ))
        };
        let part = get("template-parts/shop/shop//checkout-header&context=edit");
        let field = |name: &str| at(&part, &[name]).unwrap_or_default();
        assert_eq!(field("id"), "shop/shop//checkout-header");
        assert_eq!(field("theme"), "shop/shop");
        assert_eq!(field("type"), "wp_template_part");
        assert_eq!(field("source"), "plugin");
        assert_eq!(field("origin"), "plugin");
        assert_eq!(field("area"), "header");
        assert_eq!(
            at(&part, &["title", "raw"]).unwrap(),
            "checkout-header title"
        );
        assert_eq!(field("description"), "checkout-header described");
        assert_eq!(part.get_str("has_theme_file"), Some(&Value::Bool(true)));
        assert_eq!(part.get_str("wp_id"), Some(&Value::Int(0)));
        assert_eq!(field("original_source"), "plugin");
        assert_eq!(field("author_text"), "Shop");
        assert_eq!(field("status"), "publish");
        // The theme's own part within it is the theme's.
        assert!(
            at(&part, &["content", "raw"])
                .unwrap()
                .contains(r#""theme":"twentytwentyfive""#)
        );
        let nameless = get("template-parts/other/other//other-part");
        assert_eq!(at(&nameless, &["author_text"]).unwrap(), "other/other");
        assert_eq!(at(&nameless, &["area"]).unwrap(), "footer");
        // A part of another plugin's theme, of the bare namespace or of a
        // slug it lacks is none, and none is a template's.
        for missing in [
            "template-parts/shop/shop//other-part",
            "template-parts/shop//checkout-header",
            "template-parts/shop/shop//none",
            "templates/shop/shop//checkout-header",
        ] {
            assert_eq!(status(missing), 404, "{missing}");
        }
        // The list, after the theme's parts, which keep the slug `footer`.
        let theme = hyscribe_render::theme::twentytwentyfive();
        let files = file_slugs(&theme, Kind::Part).count();
        let all = slugs(&get("template-parts"));
        assert_eq!(all.len(), files + 3, "{all:?}");
        assert_eq!(all[files..], ["checkout-header", "mini-cart", "other-part"]);
        assert_eq!(all.iter().filter(|slug| *slug == "footer").count(), 1);
        let footers = slugs(&get("template-parts&area=footer"));
        assert_eq!(footers.last().unwrap(), "other-part");
        assert!(!footers.contains(&"checkout-header".to_string()));
        let asked = slugs(&get("template-parts&area=header"));
        assert_eq!(asked.last().unwrap(), "checkout-header");
        // The templates' list holds none.
        assert!(!slugs(&get("templates")).contains(&"mini-cart".to_string()));
    });
}

/// Saved templates of a registered slug take its title and description
/// when they have none, and come from the extension.
#[test]
fn saved_templates_of_a_registered_slug_name_the_extension() {
    with_registered(|| {
        let content = custom();
        let get = |target: &str| {
            json_of(&ask(
                content,
                "GET",
                &format!("/?rest_route=/wp/v2/templates/{target}"),
            ))
        };
        let plain = get("twentytwentyfive//plain&context=edit");
        let field = |name: &str| at(&plain, &[name]).unwrap_or_default();
        assert_eq!(field("source"), "custom");
        assert_eq!(field("origin"), "plugin");
        assert_eq!(at(&plain, &["title", "raw"]).unwrap(), "Plain registered");
        assert_eq!(field("description"), "Plain registered described");
        assert_eq!(field("original_source"), "plugin");
        assert_eq!(field("author_text"), "Shop");
        let mine = get("twentytwentyfive//my-custom&context=edit");
        assert_eq!(at(&mine, &["title", "raw"]).unwrap(), "My Custom");
        assert_eq!(
            at(&mine, &["description"]).unwrap(),
            "Mine registered described"
        );
        let index = get("twentytwentyfive//index&context=edit");
        assert_eq!(at(&index, &["title", "raw"]).unwrap(), "Index");
        assert_eq!(at(&index, &["description"]).unwrap(), "My index");
        assert_eq!(at(&index, &["original_source"]).unwrap(), "plugin");
        assert_eq!(at(&index, &["plugin"]).unwrap(), "shop");
    });
}

/// A saved template of a plugin no longer registered names the theme.
#[test]
fn a_saved_template_of_a_plugin_gone_names_the_theme() {
    let content: &'static Content = Box::leak(Box::new(default_install_with(UNPORTED)));
    let target = "/?rest_route=/wp/v2/templates/twentytwentyfive//plugged";
    let plugged = json_of(&ask(content, "GET", target));
    assert_eq!(at(&plugged, &["original_source"]).unwrap(), "plugin");
    assert_eq!(at(&plugged, &["author_text"]).unwrap(), "twentytwentyfive");
    assert!(plugged.get_str("plugin").is_none());
}
