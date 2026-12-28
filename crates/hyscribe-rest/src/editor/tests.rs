// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers on the editors' routes, `tests/golden/editor.tsv`
//! from `reference/rest/editor.list`, and on the block editor's preloads,
//! `tests/golden/preloads.tsv` from `reference/rest/preloads.list` over
//! `preloads.sql`, replayed for every identity.

use std::sync::OnceLock;

use hyscribe_phpser::{Key, Value};
use hyscribe_render::theme::PluginPatterns;
use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use crate::templates::tests::CREDIT;
use crate::tests::content::{Content, default_install_with};
use crate::tests::{changed, get, serve_case, serve_over, sha256_hex};

/// The identities PHP lets read the editors' registries.
const EDITORS: [&str; 4] = ["administrator", "editor", "author", "contributor"];

/// `case` as `who`.
fn as_who(case: &RestCase, who: &str) -> RestCase {
    RestCase {
        who: who.into(),
        method: case.method.clone(),
        target: case.target.clone(),
        flags: case.flags.clone(),
        status: case.status,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    }
}

/// The themes list and an inactive theme, PHP's answers to which depend on
/// the themes its site has: recorded as no identity that may read them,
/// answered here from the embedded themes (`themes-<stylesheet>.tsv` holds
/// PHP's).
fn reads_themes(case: &RestCase) -> bool {
    let route = "/?rest_route=/wp/v2/themes";
    let rest = case.target.strip_prefix(route);
    rest.is_some_and(|rest| !rest.starts_with('/') || rest == "/twentytwentyfour")
}

/// `case`, skipped as `who`: the themes are served, but for the list that
/// has the active theme's links, whose global styles post this site lacks, so
/// that reading it writes (`theme-writes.list` has it); the rest is refused.
fn skipped_as(case: &RestCase, who: &str) {
    let case = as_who(case, who);
    if reads_themes(&case) && who == "administrator" {
        let writes = case.target.ends_with("/wp/v2/themes");
        let status = serve_case(&case).status;
        assert_eq!(status, if writes { 501 } else { 200 }, "{}", case.target);
    } else {
        not_ported(&case);
    }
}

fn not_ported(case: &RestCase) {
    let served = serve_case(case);
    let what = format!("{} {} {}", case.who, case.method, case.target);
    assert_eq!(served.status, 501, "{what}");
    assert!(
        served.headers.is_empty() && served.body.is_empty(),
        "{what}"
    );
}

/// Every recorded answer is PHP's; a request PHP answers by writing, or
/// was not sent as an identity because it would, is answered 501.
#[test]
fn answers_match_php() {
    let cases = rest_cases(include_str!("../../tests/golden/editor.tsv"));
    assert_eq!(cases.len(), 314);
    for case in &cases {
        if case.status == 0 {
            EDITORS
                .iter()
                .for_each(|who| not_ported(&as_who(case, who)));
            continue;
        }
        if let Some((_, skipped)) = case.flags.split_once("skip=") {
            skipped.split('+').for_each(|who| skipped_as(case, who));
        }
        let served = serve_case(case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        assert_eq!(
            String::from_utf8_lossy(&served.body),
            String::from_utf8_lossy(&case.body),
            "{what}"
        );
    }
}

/// A site whose active theme is `slug`, with the global styles post PHP
/// creates for it (`reference/rest/theme-<slug>.sql`).
fn themed(slug: &str) -> &'static Content {
    static CONTENT: OnceLock<Vec<(&str, Content)>> = OnceLock::new();
    let themes = CONTENT.get_or_init(|| {
        // The template is the stylesheet's parent for a child theme.
        let state = |slug: &str, template: &str, sql: &str| {
            let options = format!(
                "INSERT INTO `wp_options` VALUES (9901,'template','{template}','yes'),(9902,'stylesheet','{slug}','yes');\n"
            );
            default_install_with(&format!("{options}{sql}"))
        };
        vec![
            (
                "ipsum",
                state(
                    "ipsum",
                    "ipsum",
                    include_str!("../../../../reference/rest/theme-ipsum.sql"),
                ),
            ),
            (
                "twentytwentyfour",
                state(
                    "twentytwentyfour",
                    "twentytwentyfour",
                    include_str!("../../../../reference/rest/theme-twentytwentyfour.sql"),
                ),
            ),
            (
                "twentytwentythree",
                state(
                    "twentytwentythree",
                    "twentytwentythree",
                    include_str!("../../../../reference/rest/theme-twentytwentythree.sql"),
                ),
            ),
            (
                "hyscribe-fixture-child",
                state(
                    "hyscribe-fixture-child",
                    "twentytwentyfive",
                    include_str!("../../../../reference/rest/theme-hyscribe-fixture-child.sql"),
                ),
            ),
        ]
    });
    &themes.iter().find(|(known, _)| *known == slug).unwrap().1
}

/// Every answer of `reference/rest/theme.list` over a site with `slug`
/// active is PHP's, as each identity: the larger bodies by hash, the
/// footer's credit naming HyScribe.
fn themed_answers(slug: &str, golden: &str, count: usize) {
    answers_over(themed(slug), golden, count);
}

/// Every answer of `golden` over `content`, as [`themed_answers`].
fn answers_over(content: &'static Content, golden: &str, count: usize) {
    let cases = rest_cases(golden);
    assert_eq!(cases.len(), count);
    for case in &cases {
        let served = serve_over(content, case);
        let what = format!("{} {} {}", case.who, case.method, case.target);
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = if case.flag("hash") {
            sha256_hex(&served.body)
        } else {
            served.body
        };
        let php = String::from_utf8_lossy(&case.body).replace(CREDIT[0], CREDIT[1]);
        assert_eq!(String::from_utf8_lossy(&body), php, "{what}");
    }
}

/// Ipsum, WordPress 7.2's default theme: its theme routes, templates and
/// parts (its sidebar variants are template types of its own), the patterns
/// and the Search block it gives an ARIA label.
#[test]
fn ipsum_answers_match_php() {
    let golden = include_str!("../../tests/golden/theme-ipsum.tsv");
    themed_answers("ipsum", golden, 426);
}

#[test]
fn twenty_twenty_four_answers_match_php() {
    let golden = include_str!("../../tests/golden/theme-twentytwentyfour.tsv");
    themed_answers("twentytwentyfour", golden, 360);
}

#[test]
fn twenty_twenty_three_answers_match_php() {
    let golden = include_str!("../../tests/golden/theme-twentytwentythree.tsv");
    themed_answers("twentytwentythree", golden, 348);
}

/// The fixture child of Twenty Twenty-Five (10.3): the theme routes, its
/// templates and parts over its parent's, the patterns of both.
#[test]
fn the_fixture_child_s_answers_match_php() {
    let golden = include_str!("../../tests/golden/theme-hyscribe-fixture-child.tsv");
    themed_answers("hyscribe-fixture-child", golden, 396);
}

/// A site over `sql`, kept for the run of the tests.
fn leaked(sql: &str) -> &'static Content {
    Box::leak(Box::new(default_install_with(sql)))
}

/// The themes list, `reference/rest/themes.list` over the default install,
/// where Twenty Twenty-Five is active and the others' global styles posts
/// are `reference/rest/themes.sql`'s, and over a site with Twenty
/// Twenty-Four or the fixture child active: every installed theme, the
/// status filter, the fields and links of each, as PHP answers each identity.
#[test]
fn the_themes_list_matches_php() {
    let sql = include_str!("../../../../reference/rest/themes-twentytwentyfive.sql");
    let golden = include_str!("../../tests/golden/themes-twentytwentyfive.tsv");
    answers_over(leaked(sql), golden, 24 * 6);
}

#[test]
fn the_themes_list_over_twenty_twenty_four_matches_php() {
    let golden = include_str!("../../tests/golden/themes-twentytwentyfour.tsv");
    let sql = include_str!("../../../../reference/rest/themes-twentytwentyfour.sql");
    let options = "INSERT INTO `wp_options` VALUES (9901,'template','twentytwentyfour','yes'),(9902,'stylesheet','twentytwentyfour','yes');\n";
    answers_over(leaked(&format!("{options}{sql}")), golden, 24 * 6);
}

#[test]
fn the_themes_list_over_the_fixture_child_matches_php() {
    let golden = include_str!("../../tests/golden/themes-hyscribe-fixture-child.tsv");
    let sql = include_str!("../../../../reference/rest/themes-hyscribe-fixture-child.sql");
    let options = "INSERT INTO `wp_options` VALUES (9901,'template','twentytwentyfive','yes'),(9902,'stylesheet','hyscribe-fixture-child','yes');\n";
    answers_over(leaked(&format!("{options}{sql}")), golden, 24 * 6);
}

fn preloads() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        default_install_with(include_str!("../../../../reference/rest/preloads.sql"))
    })
}

/// Descriptions of routes not ported, which PHP gives.
const UNDESCRIBED: [&str; 2] = [
    "/?rest_route=/wp/v2/plugins",
    "/?rest_route=/wp/v2/global-styles/901/revisions",
];

/// Every ported route's description, the active theme and the site
/// editor's preloads are PHP's, the larger bodies by hash.
#[test]
fn preloads_match_php() {
    let cases = rest_cases(include_str!("../../tests/golden/preloads.tsv"));
    assert_eq!(cases.len(), 785);
    let mut unported = 0;
    for case in &cases {
        if let Some((_, skipped)) = case.flags.split_once("skip=") {
            for who in skipped.split('+') {
                let served = serve_over(preloads(), &as_who(case, who));
                let status = if reads_themes(case) && who == "administrator" {
                    200
                } else {
                    501
                };
                assert_eq!(served.status, status, "{who} {}", case.target);
            }
        }
        let served = serve_over(preloads(), case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        if served.status == 501 {
            assert!(UNDESCRIBED.contains(&case.target.as_str()), "{what}");
            assert!(served.headers.is_empty() && served.body.is_empty());
            unported += 1;
            continue;
        }
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = if case.flag("hash") {
            sha256_hex(&served.body)
        } else {
            served.body
        };
        let php = String::from_utf8_lossy(&case.body).replace(CREDIT[0], CREDIT[1]);
        assert_eq!(String::from_utf8_lossy(&body), php, "{what}");
    }
    assert_eq!(unported, 6 * UNDESCRIBED.len());
}

/// The registered patterns, as PHP gives them with the pattern directory out
/// of reach (the theme footer's credit names HyScribe), as each identity.
#[test]
fn block_patterns_match_php() {
    let cases = rest_cases(include_str!("../../tests/golden/block-patterns.tsv"));
    assert_eq!(cases.len(), 144);
    for case in &cases {
        let served = serve_case(case);
        let what = format!("{} {} {}", case.who, case.method, case.target);
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = String::from_utf8_lossy(&case.body).replace(CREDIT[0], CREDIT[1]);
        assert_eq!(String::from_utf8_lossy(&served.body), body, "{what}");
    }
}

/// The old core categories PHP renames, which no registered pattern has
/// but `query`.
#[test]
fn old_categories_are_migrated() {
    let name =
        |at: usize, name: &str| (Key::Int(at as i64), Value::String(name.as_bytes().to_vec()));
    let old = Value::Array(vec![
        name(0, "buttons"),
        name(1, "columns"),
        name(2, "query"),
        name(3, "text"),
    ]);
    let new = Value::Array(vec![
        name(0, "call-to-action"),
        name(1, "text"),
        name(2, "posts"),
        name(3, "text"),
    ]);
    assert_eq!(super::patterns::migrated(&old), new);
    assert_eq!(
        super::patterns::migrated(&Value::Bool(true)),
        Value::Bool(true)
    );
}

/// Theme file URLs in pattern content, nested patterns included, are the
/// site's own, whatever address the theme export ran under.
#[test]
fn pattern_urls_follow_the_site() {
    let site = changed(&[("siteurl", b"https://wp.test")]);
    let target = "/?rest_route=/wp/v2/block-patterns/patterns&_fields=content";
    let served = get(site, "administrator", target);
    let body = String::from_utf8_lossy(&served.body);
    let own = r"https:\/\/wp.test\/wp-content\/themes\/twentytwentyfive\/assets\/images\/";
    assert!(body.contains(own));
    assert!(!body.contains("127.0.0.1"));
}

/// A pattern naming a pattern that is not the theme's (core's or the pattern
/// directory's) is not ported.
#[test]
fn a_foreign_pattern_block_is_not_ported() {
    let content = "<!-- wp:pattern {\"slug\":\"core/nope\"} /-->";
    let pattern = Value::Array(vec![(
        Key::String(b"content".to_vec()),
        Value::String(content.as_bytes().to_vec()),
    )]);
    let wanted = vec![b"content".to_vec()];
    let theme = hyscribe_render::theme::twentytwentyfive();
    let served = super::patterns::prepared(
        (&theme, &PluginPatterns::default()),
        &[&pattern],
        &wanted,
        b"http://example.test",
    );
    assert!(served.is_err());
}

/// A theme the site names that HyScribe does not have is not ported.
#[test]
fn a_missing_theme_is_not_ported() {
    let state = "INSERT INTO `wp_options` VALUES (9901,'stylesheet','gone','yes');\n";
    let content: &'static Content = Box::leak(Box::new(default_install_with(state)));
    for target in [
        "/?rest_route=/wp/v2/themes&status=active&_fields=stylesheet",
        "/?rest_route=/wp/v2/themes&_fields=stylesheet",
        "/?rest_route=/wp/v2/themes/twentytwentyfive&_fields=stylesheet",
        "/?rest_route=/wp/v2/block-patterns/patterns",
        "/?rest_route=/wp/v2/block-patterns/patterns&_fields=name",
    ] {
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
        assert_eq!(serve_over(content, &case).status, 501, "{target}");
    }
}

/// A pattern registered again takes the place of the one of its name, and
/// one of core's taken out is gone.
#[test]
fn registered_again_keeps_its_place() {
    use super::patterns::{is_core_pattern, is_core_pattern_category, merged};
    let item = |name: &str, title: &str| {
        let text = |text: &str| Value::String(text.into());
        let key = |name: &str| Key::String(name.into());
        Value::Array(vec![(key("name"), text(name)), (key("title"), text(title))])
    };
    let core = ["a", "b", "c"].map(|name| (Key::Int(0), item(name, "core")));
    let added = [item("b", "own"), item("d", "own"), item("d", "again")];
    let all = merged((&core, &["a".to_string()]), added.iter());
    let expected = [item("b", "own"), item("c", "core"), item("d", "again")];
    assert_eq!(all, expected.iter().collect::<Vec<_>>());
    assert!(is_core_pattern("core/query-standard-posts"));
    assert!(!is_core_pattern("own/hero"));
    assert!(is_core_pattern_category("text"));
    assert!(!is_core_pattern_category("own"));
}
