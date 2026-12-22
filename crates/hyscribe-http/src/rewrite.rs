// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rewrite rules of a permalink structure (`WP_Rewrite::rewrite_rules()`,
//! in `hyscribe_render::rewrite_rules`) compiled, and `WP::parse_request()`'s
//! matching of a request's path against them.

use std::sync::{Arc, Mutex, PoisonError};

use crate::{Site, lossy, page_exists};
use hyscribe_db::DbError;
use hyscribe_ext::Rewritten;
use hyscribe_phpser::{Pattern, Value, parse_str, urldecode, urlencode};
use hyscribe_render::permalinks::Permalinks;
pub(crate) use hyscribe_render::rewrite_rules::{
    AddedRule, Endpoint, Registered, Settings, Tag, page_by_path, page_by_path_of, page_path,
    rules, verbose_page_rules,
};
use hyscribe_render::types::{PostType, Taxonomy};

const INDEX: &str = "index.php";

/// What the extensions registered as the rules' generator takes it.
pub(crate) fn registered(rewritten: &[Rewritten]) -> Vec<Registered> {
    rewritten
        .iter()
        .map(|each| match each {
            Rewritten::Rule(rule) => Registered::Rule(AddedRule {
                regex: rule.regex.clone(),
                query: rule.query.clone(),
                top: rule.top,
            }),
            Rewritten::PostType(name, args) => {
                Registered::PostType(PostType::registered(name, args))
            }
            Rewritten::Taxonomy(taxonomy) => Registered::Taxonomy(Taxonomy::registered(
                &taxonomy.name,
                &taxonomy.object_types,
                &taxonomy.args,
            )),
            Rewritten::Endpoint(endpoint) => Registered::Endpoint(Endpoint {
                name: endpoint.name.clone(),
                places: endpoint.places.into(),
                query_var: endpoint.query_var.clone(),
            }),
            Rewritten::Tag(tag) => Registered::Tag(Tag {
                tag: tag.tag.clone(),
                regex: tag.regex.clone(),
                query: tag.query.clone(),
            }),
        })
        .collect()
}

#[cfg(test)]
impl Rewriter {
    /// A rewriter with plain permalinks and the extensions' types.
    pub(crate) fn of_types(post_types: Vec<PostType>, taxonomies: Vec<Taxonomy>) -> Rewriter {
        Rewriter {
            post_types,
            taxonomies,
            ..Rewriter::default()
        }
    }
}

/// A site's rules, compiled once: each regex with its pattern and query,
/// and whether verbose page rules apply. Empty with plain permalinks.
#[derive(Debug, Default)]
pub(crate) struct Rewriter {
    rules: Vec<(String, Pattern, String)>,
    verbose: bool,
    /// The random content base's own rule, which a page or post holding
    /// the base takes the request from.
    random: Option<RandomBase>,
    /// The extensions' post types and taxonomies, in the order registered.
    pub(crate) post_types: Vec<PostType>,
    pub(crate) taxonomies: Vec<Taxonomy>,
}

/// The rule of the random base (`random/?$`), which `random_rewrite_rules()`
/// leaves out while a published page, or with `%postname%` alone a post,
/// holds the base.
#[derive(Debug)]
struct RandomBase {
    regex: String,
    slug: String,
    share: bool,
}

impl Rewriter {
    pub(crate) fn new(settings: &Settings) -> Rewriter {
        let mut rewriter = compile(rules(settings), verbose_page_rules(settings.structure));
        rewriter.random = settings.random_base.map(|slug| RandomBase {
            regex: format!(
                "{}{slug}/?$",
                Permalinks::new(settings.structure, "", "").root()
            ),
            slug: slug.to_string(),
            share: hyscribe_render::rewrite_rules::shares_base(settings.structure),
        });
        for registered in settings.registered {
            match registered {
                Registered::PostType(kind) => rewriter.post_types.push(kind.clone()),
                Registered::Taxonomy(taxonomy) => rewriter.taxonomies.push(taxonomy.clone()),
                _ => {}
            }
        }
        rewriter
    }

    /// An extension's post type a visitor may query, by name.
    pub(crate) fn viewable(&self, name: &str) -> Option<&PostType> {
        let mut types = self.post_types.iter();
        types.find(|kind| kind.name == name && kind.viewable())
    }

    /// An extension's taxonomy, by name.
    pub(crate) fn taxonomy(&self, name: &str) -> Option<&Taxonomy> {
        self.taxonomies
            .iter()
            .find(|taxonomy| taxonomy.name == name)
    }

    /// The query vars the extensions' post types and taxonomies add:
    /// `WP::add_query_var()` of a viewable type's and a queryable
    /// taxonomy's.
    pub(crate) fn type_query_vars(&self) -> impl Iterator<Item = &String> {
        let types = self.post_types.iter().filter(|kind| kind.viewable());
        let types = types.filter_map(|kind| kind.query_var.as_ref());
        types.chain(self.taxonomies.iter().filter_map(|t| t.query_var.as_ref()))
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }
}

/// The last two rules compiled and what they were compiled from: a request
/// with extensions compiles core's, then with theirs.
#[derive(Debug, Default)]
pub(crate) struct Compiled(Mutex<Vec<(Vec<String>, Arc<Rewriter>)>>);

impl Compiled {
    /// The rules for `settings`, compiled again only when they change, as
    /// compiling takes most of a millisecond.
    pub(crate) fn rewriter(&self, settings: &Settings) -> Arc<Rewriter> {
        let mut key: Vec<String> = [
            settings.structure,
            settings.category_base,
            settings.tag_base,
            settings.page_on_front,
            settings.home_path,
            settings.random_base.unwrap_or("-"),
        ]
        .map(String::from)
        .into();
        key.extend(settings.registered.iter().map(|each| format!("{each:?}")));
        for (name, slug) in settings.random_types {
            key.extend([name.clone(), slug.clone()]);
        }
        let last = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // A callback on `random_rewrite_rules` may answer anything.
        if hyscribe_model::hooks::has_action("random_rewrite_rules") {
            return Arc::new(Rewriter::new(settings));
        }
        if let Some((_, rewriter)) = last().iter().find(|(seen, _)| *seen == key) {
            return Arc::clone(rewriter);
        }
        let rewriter = Arc::new(Rewriter::new(settings));
        let mut kept = last();
        kept.truncate(1);
        kept.insert(0, (key, Arc::clone(&rewriter)));
        rewriter
    }
}

/// Rules whose regex the matcher does not read are left out.
fn compile(rules: Vec<(String, String)>, verbose: bool) -> Rewriter {
    Rewriter {
        rules: rules
            .into_iter()
            .filter_map(|(regex, query)| Some((Pattern::new(&regex)?, regex, query)))
            .map(|(pattern, regex, query)| (regex, pattern, query))
            .collect(),
        verbose,
        ..Rewriter::default()
    }
}

impl RandomBase {
    /// `random_rewrite_rules()`'s check: a published page, or with `share`
    /// a post, is at the base, as `get_page_by_path()` finds it.
    async fn taken(&self, site: &Site) -> Result<bool, DbError> {
        let parts = page_path(&self.slug);
        let mut names = parts.clone();
        names.sort();
        names.dedup();
        let (pages, posts) = tokio::try_join!(site.db.named_pages(&names), async {
            if self.share {
                site.db.named_posts(&names).await
            } else {
                Ok(Vec::new())
            }
        })?;
        Ok(hyscribe_render::rewrite_rules::taken(
            page_by_path(&parts, &pages),
            page_by_path_of(&parts, &posts, "post"),
            self.share,
        ))
    }
}

/// What `WP::parse_request()` makes of a request's path.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Parsed {
    /// `matched_rule`, empty for none.
    pub(crate) rule: String,
    /// `matched_query`: the rule's query with the captures put in.
    pub(crate) query: String,
    /// The query vars the rule gives, before the request's own.
    pub(crate) vars: Vec<(String, Vec<u8>)>,
    /// No rule matched a path that needed one: `error=404`.
    pub(crate) not_found: bool,
    /// `WP::$request`: the requested path the rules were matched against.
    pub(crate) request: String,
}

/// The paths PHP sees for a request that reaches WordPress: `PATH_INFO` is
/// set for `/index.php/...`, as Apache sets it.
fn server_paths(home_path: &str, path: &str) -> (String, String) {
    let index = format!("{home_path}/index.php");
    match path
        .strip_prefix(&index)
        .filter(|rest| rest.starts_with('/'))
    {
        Some(info) => {
            // `rawurldecode()`, which leaves '+' alone.
            let info = urldecode(info.replace('+', "%2B").as_bytes());
            let info = String::from_utf8_lossy(&info).into_owned();
            (format!("{index}{info}"), info)
        }
        None => (index, String::new()),
    }
}

/// `WP::parse_request()`'s rule matching for the path of a request.
pub(crate) async fn parse_request(
    site: &Site,
    rewriter: &Rewriter,
    home_path: &str,
    path: &str,
) -> Result<Parsed, DbError> {
    let (php_self, pathinfo) = server_paths(home_path, path);
    let pathinfo = pathinfo.replace('%', "%25");
    let home = home_path.trim_matches('/');
    // `preg_replace( '|^home|i', '' )`, then trimmed of slashes.
    let strip = |s: &str| -> String {
        let s = s.trim_matches('/');
        let rest = s
            .get(..home.len())
            .filter(|start| !home.is_empty() && start.eq_ignore_ascii_case(home))
            .and_then(|_| s.get(home.len()..))
            .unwrap_or(s);
        rest.trim_matches('/').to_string()
    };
    let req_uri = if pathinfo.is_empty() {
        path.to_string()
    } else {
        path.replace(&pathinfo, "")
    };
    let (req_uri, pathinfo, php_self) = (strip(&req_uri), strip(&pathinfo), strip(&php_self));
    let index_info = Pattern::new("^.*index.php$").and_then(|p| p.captures(pathinfo.as_bytes()));
    let (requested_path, requested_file) = if !pathinfo.is_empty() && index_info.is_none() {
        (pathinfo, req_uri)
    } else {
        let req_uri = if req_uri == INDEX {
            String::new()
        } else {
            req_uri
        };
        (req_uri.clone(), req_uri)
    };
    let mut parsed = Parsed {
        not_found: true,
        request: requested_path.clone(),
        ..Parsed::default()
    };
    // PHP's `empty()`: "0" is empty too.
    let empty = |s: &str| s.is_empty() || s == "0";
    if !empty(&requested_path) {
        let mut request_match = requested_path.clone();
        for (regex, pattern, query) in &rewriter.rules {
            if !requested_file.is_empty()
                && regex.starts_with(&requested_file)
                && requested_file != requested_path
            {
                request_match = format!("{requested_file}/{requested_path}");
            }
            let raw = request_match.as_bytes();
            let decoded = urldecode(raw);
            let Some((subject, captures)) = pattern
                .captures(raw)
                .map(|c| (raw, c))
                .or_else(|| pattern.captures(&decoded).map(|c| (&decoded[..], c)))
            else {
                continue;
            };
            // A page or post holding the base has the request, as it has no rule.
            if let Some(random) = rewriter.random.as_ref().filter(|r| r.regex == *regex)
                && random.taken(site).await?
            {
                continue;
            }
            // An unset group is an empty capture.
            let captures: Vec<&[u8]> = captures
                .iter()
                .map(|c| {
                    c.and_then(|(start, end)| subject.get(start..end))
                        .unwrap_or_default()
                })
                .collect();
            if rewriter.verbose
                && let Some(n) = page_capture(query)
                && !page_exists(site, captures.get(n).copied().unwrap_or_default()).await?
            {
                continue;
            }
            parsed.rule = regex.clone();
            // Everything up to the last '?' goes.
            let template = query
                .rsplit_once('?')
                .filter(|(head, _)| !head.is_empty())
                .map_or(query.as_str(), |(_, q)| q);
            parsed.query = substitute(template, &captures);
            parsed.vars = flat(&parse_str(parsed.query.as_bytes()));
            parsed.not_found = false;
            break;
        }
    }
    if empty(&requested_path) || requested_file == php_self {
        parsed.not_found = false;
    }
    Ok(parsed)
}

/// `WP::$public_query_vars`, with those core's `query_vars` filters add.
pub(crate) const PUBLIC_QUERY_VARS: [&str; 51] = [
    "m",
    "p",
    "posts",
    "w",
    "cat",
    "withcomments",
    "withoutcomments",
    "s",
    "search",
    "exact",
    "sentence",
    "calendar",
    "page",
    "paged",
    "more",
    "tb",
    "pb",
    "author",
    "order",
    "orderby",
    "year",
    "monthnum",
    "day",
    "hour",
    "minute",
    "second",
    "name",
    "category_name",
    "tag",
    "feed",
    "author_name",
    "pagename",
    "page_id",
    "error",
    "attachment",
    "attachment_id",
    "subpost",
    "subpost_id",
    "preview",
    "robots",
    "favicon",
    "taxonomy",
    "term",
    "cpage",
    "post_type",
    "embed",
    "random",
    "post_format",
    "rest_route",
    "sitemap",
    "sitemap-subtype",
];

/// Whether `name` is a public query var, which `WP::parse_request()` reads.
pub(crate) fn is_query_var(name: &str) -> bool {
    PUBLIC_QUERY_VARS.contains(&name)
}

impl Parsed {
    /// The query vars the path gives, where the request's query does not
    /// set them: the rule's public ones and those `added`, term names with
    /// their spaces back as '+', and `error=404` when no rule matched.
    pub(crate) fn query_vars(&self, added: &[String]) -> Vec<(String, Vec<u8>)> {
        let mut vars: Vec<(String, Vec<u8>)> = self
            .vars
            .iter()
            .filter(|(name, _)| is_query_var(name) || added.contains(name))
            .map(|(name, value)| {
                let value = if matches!(name.as_str(), "category_name" | "tag" | "post_format") {
                    value
                        .iter()
                        .map(|b| if *b == b' ' { b'+' } else { *b })
                        .collect()
                } else {
                    value.clone()
                };
                (name.clone(), value)
            })
            .collect();
        if self.not_found {
            vars.push(("error".into(), b"404".to_vec()));
        }
        vars
    }
}

/// The capture a verbose page rule takes its page path from:
/// `pagename=$matches[N]`.
fn page_capture(query: &str) -> Option<usize> {
    let (_, rest) = query.split_once("pagename=$matches[")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (digits, tail) = rest.split_at_checked(end).unwrap_or_default();
    if tail.starts_with(']') {
        digits.parse().ok()
    } else {
        None
    }
}

/// `WP_MatchesMapRegex::apply()`: each `$matches[N]` (N from 1) as its
/// capture, urlencoded, or nothing. The `addslashes()` after it changes
/// nothing urlencoded.
fn substitute(template: &str, captures: &[&[u8]]) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(at) = rest.find("$matches[") {
        out.push_str(rest.get(..at).unwrap_or_default());
        let after = rest.get(at + 9..).unwrap_or_default();
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        let index = after
            .get(..digits)
            .filter(|d| !d.starts_with('0') && !d.is_empty());
        match index.zip(after.get(digits..).filter(|r| r.starts_with(']'))) {
            Some((index, tail)) => {
                let value = index
                    .parse()
                    .ok()
                    .and_then(|i: usize| captures.get(i))
                    .copied()
                    .unwrap_or_default();
                out.push_str(&String::from_utf8_lossy(&urlencode(value)));
                rest = tail.get(1..).unwrap_or_default();
            }
            None => {
                out.push_str("$matches[");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The string values of `parse_str()`'s result.
fn flat(value: &Value) -> Vec<(String, Vec<u8>)> {
    value
        .as_array()
        .unwrap_or_default()
        .iter()
        .filter_map(|(key, value)| Some((lossy(&key.to_php_string()), value.as_bytes()?.to_vec())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every request of `reference/rewrite/request-golden.sh`.
    #[tokio::test]
    async fn requests_parse_as_in_php() {
        use hyscribe_phpser::json_decode;
        let site = crate::tests::oracle_site().await;
        let golden = include_str!("../tests/golden/parse-request.tsv");
        let mut rewriters = std::collections::HashMap::new();
        let mut cases = 0;
        for line in golden.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let setup: Vec<&str> = fields[0].split('|').collect();
            let settings = Settings {
                structure: setup[0],
                category_base: setup[1],
                tag_base: setup[2],
                page_on_front: setup[3],
                home_path: "",
                registered: &[],
                random_base: Some("random"),
                random_types: &[],
            };
            let rewriter = rewriters
                .entry(fields[0])
                .or_insert_with(|| Rewriter::new(&settings));
            let uri = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
            let (path, query) = uri.split_once('?').unwrap_or((&uri, ""));
            let parsed = parse_request(&site, rewriter, "", path).await.unwrap();
            // The request's `error` never survives parsing.
            let mut ours: Vec<(String, Vec<u8>)> = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .map(|(k, v)| (k.to_string(), urldecode(v.as_bytes())))
                .filter(|(k, _)| PUBLIC_QUERY_VARS.contains(&k.as_str()) && k != "error")
                .collect();
            let get: Vec<String> = ours.iter().map(|(k, _)| k.clone()).collect();
            ours.extend(
                parsed
                    .query_vars(&[])
                    .into_iter()
                    .filter(|(k, _)| !get.contains(k)),
            );
            ours.sort();
            let php = json_decode(&hyscribe_testkit::unhex(fields[2])).unwrap();
            let field = |name: &str| php.get_str(name).unwrap().to_php_string();
            // `_post_format_request()`, which HyScribe applies later, is
            // undone: the format slug's prefix and the post types it sets.
            let mut vars: Vec<(String, Vec<u8>)> = php
                .get_str("vars")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .filter(|(k, _)| k.to_php_string() != b"post_type")
                .map(|(k, v)| {
                    let v = v.as_bytes().unwrap();
                    let format = k.to_php_string() == b"post_format";
                    let v = v
                        .strip_prefix(b"post-format-")
                        .filter(|_| format)
                        .unwrap_or(v);
                    (String::from_utf8(k.to_php_string()).unwrap(), v.to_vec())
                })
                .collect();
            vars.sort();
            let context = format!("{} {uri}", fields[0]);
            assert_eq!(parsed.rule.as_bytes(), field("rule"), "{context}");
            assert_eq!(parsed.query.as_bytes(), field("query"), "{context}");
            assert_eq!(ours, vars, "{context}");
            cases += 1;
        }
        assert_eq!(cases, 1988);
    }

    #[tokio::test]
    async fn odd_rules_and_queries() {
        let rules: Vec<(String, String)> = [
            ("(?=x)", "index.php?x=1"),
            ("(a)/?$", "index.php?pagename=$matches[1]"),
            (
                "a/?$",
                "q=$matches[1]&r=$matches[x&s=$matches[0]&t=$matches[2&u[]=1",
            ),
        ]
        .map(|(r, q)| (r.to_string(), q.to_string()))
        .into();
        let rewriter = compile(rules, true);
        assert_eq!(rewriter.rules.len(), 2);
        // The verbose page rule's page is not there.
        let site = crate::tests::oracle_site().await;
        let parsed = parse_request(&site, &rewriter, "", "/a/").await.unwrap();
        assert_eq!(parsed.rule, "a/?$");
        assert_eq!(
            parsed.query,
            "q=&r=$matches[x&s=$matches[0]&t=$matches[2&u[]=1"
        );
        let vars: Vec<String> = parsed.vars.iter().map(|(k, _)| k.clone()).collect();
        assert_eq!(vars, ["q", "r", "s", "t"]);
        assert_eq!(page_capture("pagename=$matches[2]"), Some(2));
        for query in ["x", "pagename=$matches[2", "pagename=$matches[]"] {
            assert_eq!(page_capture(query), None, "{query}");
        }
        let parsed = Parsed {
            vars: vec![
                ("category_name".into(), b"a b".to_vec()),
                ("name".into(), b"a b".to_vec()),
                ("secret".into(), b"x".to_vec()),
            ],
            ..Parsed::default()
        };
        assert_eq!(
            parsed.query_vars(&[]),
            [
                ("category_name".to_string(), b"a+b".to_vec()),
                ("name".to_string(), b"a b".to_vec())
            ]
        );
    }

    /// The test extension's rules among core's where PHP puts a plugin's
    /// `add_rewrite_rule()` on `init` (`reference/front-routes/golden.sh`),
    /// a regex added twice in its first place with its last query, and one
    /// of core's keeping core's query.
    #[test]
    fn an_extension_s_rules_go_where_php_puts_a_plugin_s() {
        let rule = |regex: &str, query: &str, top| {
            Registered::Rule(AddedRule {
                regex: regex.into(),
                query: query.into(),
                top,
            })
        };
        let added = front_rules();
        let settings = |registered| Settings {
            structure: "/%postname%/",
            registered,
            random_base: Some("random"),
            random_types: &[],
            ..Settings::default()
        };
        let ours: String = rules(&settings(&added))
            .iter()
            .map(|(regex, query)| format!("{regex}\t{query}\n"))
            .collect();
        assert_eq!(ours, include_str!("../tests/golden/extension-rules.tsv"));
        let twice = [
            rule("a$", "index.php?a=1", true),
            rule("b$", "index.php?b=1", true),
            rule("a$", "index.php?a=2", true),
            rule("^wp-json/?$", "index.php?x=1", true),
            rule("^wp-json/?$", "index.php?x=1", false),
            rule("(.?.+?)/embed/?$", "index.php?x=1", false),
        ];
        let made = rules(&settings(&twice));
        let at = |regex: &str| made.iter().position(|(r, _)| r == regex);
        let query = |regex: &str| at(regex).and_then(|n| made.get(n)).map(|(_, q)| q.as_str());
        assert_eq!(at("a$"), Some(7));
        assert_eq!(at("b$"), Some(8));
        assert_eq!(query("a$"), Some("index.php?a=2"));
        assert_eq!(query("^wp-json/?$"), Some("index.php?rest_route=/"));
        assert_eq!(
            query("(.?.+?)/embed/?$"),
            Some("index.php?pagename=$matches[1]&embed=true")
        );
        assert_eq!(made.len(), 99);
    }

    /// The test extension's rules, as the plugin it stands in for adds them
    /// on `init`.
    fn front_rules() -> Vec<Registered> {
        let rule = |regex: &str, query: &str, top| {
            Registered::Rule(AddedRule {
                regex: regex.into(),
                query: query.into(),
                top,
            })
        };
        vec![
            rule(
                "ext-([a-z]+?)([0-9]+)?\\.xml$",
                "index.php?ext_map=$matches[1]&ext_n=$matches[2]",
                true,
            ),
            rule("ext\\.css$", "index.php?ext_style=1", true),
            rule("ext-late/?$", "index.php?ext_late=1", true),
            rule("ext-early$", "index.php?ext_early=1", true),
            rule("wp-sitemap\\.xml$", "index.php?ext_map=core", true),
            rule("([^/]+)-ext$", "index.php?ext_map=$matches[1]", false),
        ]
    }

    /// The shop's post types and taxonomies of the test extension's
    /// `ext_catalog` state, then its rules, and the types' random rules.
    fn catalog() -> (Vec<Registered>, Vec<(String, String)>) {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let product = ["ext_product".to_string()];
        let taxonomy =
            |name, args| Registered::Taxonomy(Taxonomy::registered(name, &product, &json(args)));
        let kind = |name, args| Registered::PostType(PostType::registered(name, &json(args)));
        let types = [
            (
                "ext_product",
                r#"{"public":true,"has_archive":"ext-shop","rewrite":{"slug":"ext-product","with_front":false,"feeds":true}}"#,
            ),
            ("ext_gadget", r#"{"public":true,"has_archive":true}"#),
            (
                "ext_doc",
                r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"ext-docs"}}"#,
            ),
        ];
        let random = crate::random::rule_types(
            types
                .iter()
                .map(|(name, args)| (name.to_string(), json(args)))
                .collect(),
        );
        let mut registered = vec![
            taxonomy(
                "ext_product_cat",
                r#"{"hierarchical":true,"rewrite":{"slug":"ext-product-category","with_front":false,"hierarchical":true}}"#,
            ),
            taxonomy(
                "ext_product_tag",
                r#"{"rewrite":{"slug":"ext-product-tag","with_front":false}}"#,
            ),
            taxonomy(
                "ext_cat_plain",
                r#"{"hierarchical":true,"rewrite":{"slug":"ext-cat-plain"}}"#,
            ),
            taxonomy("ext_cat_off", r#"{"hierarchical":true,"rewrite":false}"#),
            taxonomy(
                "ext_flat_path",
                r#"{"rewrite":{"slug":"ext-flat-path","hierarchical":true}}"#,
            ),
            kind(types[0].0, types[0].1),
            kind(types[1].0, types[1].1),
            kind(types[2].0, types[2].1),
        ];
        registered.extend(front_rules());
        (registered, random)
    }

    /// A shop's post types and taxonomies make PHP's rules under two
    /// structures (`reference/catalog/golden.sh`).
    #[test]
    fn an_extension_s_types_rules_are_php_s() {
        let (registered, random) = catalog();
        let golden = include_str!("../tests/golden/catalog-rules.tsv");
        let mut setups = 0;
        for setup in golden.split("setup\t").skip(1) {
            let (structure, expected) = setup.split_once('\n').unwrap();
            let settings = Settings {
                structure,
                registered: &registered,
                random_base: Some("random"),
                random_types: &random,
                ..Settings::default()
            };
            let ours: String = rules(&settings)
                .iter()
                .map(|(regex, query)| format!("{regex}\t{query}\n"))
                .collect();
            assert_eq!(ours, expected, "{structure}");
            setups += 1;
        }
        assert_eq!(setups, 2);
    }

    /// The endpoints and rewrite tags of the test extension's
    /// `ext_endpoints` state, as the extension layer hands them over: each
    /// endpoint's query var, `None` for PHP's `false`, and each tag's query.
    fn endpoints() -> Vec<Registered> {
        let endpoint = |name: &str, places, var: Option<&str>| {
            Registered::Endpoint(Endpoint {
                name: name.into(),
                places,
                query_var: var.map(String::from),
            })
        };
        let tag = |tag: &str, regex: &str, query: &str| {
            Registered::Tag(Tag {
                tag: tag.into(),
                regex: regex.into(),
                query: query.into(),
            })
        };
        vec![
            endpoint("ext-api", 8191, Some("ext-api")),
            endpoint("ext/file/x", 8191, Some("ext/file/x")),
            endpoint("ext-orders", 4096, Some("ext-orders")),
            endpoint("ext-pay", 4096 | 64, Some("ext_pay")),
            endpoint("ext-none", 64 | 1, None),
            endpoint("ext-year", 8 | 256 | 2048 | 128, Some("ext-year")),
            endpoint("ext-orders", 4096 | 2, Some("ext-orders")),
            tag("%ext_code%", "([a-z]{2})", "ext_code="),
            tag("%ext_num%", "([0-9]+)", "ext_num="),
            tag("%post_id%", "([0-9]{1,9})", "p="),
            tag("%author%", "([a-z0-9-]+)", "author_name="),
            tag("%ext_product_tag%", "([a-z-]+)", "ext_product_tag="),
        ]
    }

    /// Endpoints follow each structure whose places fit, after its comment
    /// page rule and before its own, an attachment's two forms with
    /// `$matches[3]`, the year, month and day of a date archive by their
    /// folder, and a permastruct only while it takes endpoints; tags replace
    /// core's and a taxonomy's in place, the random rules' too, as
    /// `WP_Rewrite::generate_rewrite_rules()` makes them.
    #[test]
    fn an_extension_s_endpoints_and_tags_make_php_s_rules() {
        let made = |structure: &str, front: &str, registered: &[Registered]| {
            let settings = Settings {
                structure,
                page_on_front: front,
                registered,
                random_base: Some("random"),
                ..Settings::default()
            };
            rules(&settings)
        };
        // The rules that follow `regex`, as `regex<TAB>query` lines.
        let after = |made: &[(String, String)], regex: &str, n: usize| -> Vec<String> {
            let at = made.iter().position(|(r, _)| r == regex).unwrap();
            let next = made.iter().skip(at + 1).take(n);
            next.map(|(r, q)| format!("{r}\t{q}")).collect()
        };
        let query = |made: &[(String, String)], regex: &str| {
            let found = made.iter().find(|(r, _)| r == regex);
            found.map(|(_, q)| q.clone())
        };
        let mut registered = front_rules();
        registered.extend(endpoints());
        let pretty = made("/%postname%/", "0", &registered);
        let ep = "(/(.*))?/?$";
        assert_eq!(
            after(&pretty, "page/?([0-9]{1,})/?$", 4),
            [
                format!("ext-api{ep}\tindex.php?&ext-api=$matches[2]"),
                format!("ext/file/x{ep}\tindex.php?&ext/file/x=$matches[2]"),
                format!("ext-pay{ep}\tindex.php?&ext_pay=$matches[2]"),
                format!("ext-none{ep}\tindex.php?&=$matches[2]"),
            ]
        );
        let name = "index.php?name=$matches[1]";
        let attachment = "index.php?attachment=$matches[1]";
        assert_eq!(
            after(&pretty, "([^/]+)/comment-page-([0-9]{1,})/?$", 10),
            [
                format!("([^/]+)/ext-api{ep}\t{name}&ext-api=$matches[3]"),
                format!("([^/]+)/ext/file/x{ep}\t{name}&ext/file/x=$matches[3]"),
                format!("([^/]+)/ext-none{ep}\t{name}&=$matches[3]"),
                format!("[^/]+/([^/]+)/ext-api{ep}\t{attachment}&ext-api=$matches[3]"),
                format!("[^/]+/attachment/([^/]+)/ext-api{ep}\t{attachment}&ext-api=$matches[3]"),
                format!("[^/]+/([^/]+)/ext/file/x{ep}\t{attachment}&ext/file/x=$matches[3]"),
                format!(
                    "[^/]+/attachment/([^/]+)/ext/file/x{ep}\t{attachment}&ext/file/x=$matches[3]"
                ),
                format!("[^/]+/([^/]+)/ext-orders{ep}\t{attachment}&ext-orders=$matches[3]"),
                format!(
                    "[^/]+/attachment/([^/]+)/ext-orders{ep}\t{attachment}&ext-orders=$matches[3]"
                ),
                "([^/]+)(?:/([0-9]+))?/?$\tindex.php?name=$matches[1]&page=$matches[2]".into(),
            ]
        );
        let page = "index.php?pagename=$matches[1]";
        assert_eq!(
            after(&pretty, "(.?.+?)/comment-page-([0-9]{1,})/?$", 5),
            [
                format!("(.?.+?)/ext-api{ep}\t{page}&ext-api=$matches[3]"),
                format!("(.?.+?)/ext/file/x{ep}\t{page}&ext/file/x=$matches[3]"),
                format!("(.?.+?)/ext-orders{ep}\t{page}&ext-orders=$matches[3]"),
                format!("(.?.+?)/ext-pay{ep}\t{page}&ext_pay=$matches[3]"),
                format!(".?.+?/([^/]+)/ext-api{ep}\t{attachment}&ext-api=$matches[3]"),
            ]
        );
        let year = "index.php?year=$matches[1]";
        assert_eq!(
            after(&pretty, "([0-9]{4})/page/?([0-9]{1,})/?$", 4),
            [
                format!("([0-9]{{4}})/ext-api{ep}\t{year}&ext-api=$matches[3]"),
                format!("([0-9]{{4}})/ext/file/x{ep}\t{year}&ext/file/x=$matches[3]"),
                format!("([0-9]{{4}})/ext-year{ep}\t{year}&ext-year=$matches[3]"),
                format!("([0-9]{{4}})/?$\t{year}"),
            ]
        );
        // The month takes no `EP_YEAR` endpoint.
        assert_eq!(
            query(
                &pretty,
                &format!("([0-9]{{4}})/([0-9]{{1,2}})/ext-year{ep}")
            ),
            None
        );
        let found = [
            (
                format!("search/(.+)/ext-year{ep}"),
                "index.php?s=$matches[1]&ext-year=$matches[3]",
            ),
            (
                format!("author/([a-z0-9-]+)/ext-year{ep}"),
                "index.php?author_name=$matches[1]&ext-year=$matches[3]",
            ),
            (
                format!("comments/ext-year{ep}"),
                "index.php?&ext-year=$matches[2]",
            ),
            (
                format!("category/(.+?)/ext-api{ep}"),
                "index.php?category_name=$matches[1]&ext-api=$matches[3]",
            ),
            (
                format!("tag/([^/]+)/ext-api{ep}"),
                "index.php?tag=$matches[1]&ext-api=$matches[3]",
            ),
            (
                "random/author/([a-z0-9-]+)/?$".into(),
                "index.php?author_name=$matches[1]&random=1",
            ),
        ];
        for (regex, expected) in found {
            assert_eq!(query(&pretty, &regex).as_deref(), Some(expected), "{regex}");
        }
        for absent in [
            format!("type/([^/]+)/ext-api{ep}"),
            format!("ext-year{ep}"),
            format!("([^/]+)/ext-pay{ep}"),
            format!("(.?.+?)/ext-none{ep}"),
            format!("[^/]+/([^/]+)/ext-pay{ep}"),
        ] {
            assert_eq!(query(&pretty, &absent), None, "{absent}");
        }
        // A page on the front keeps its comment page rule before them.
        let front = made("/%postname%/", "2", &registered);
        assert_eq!(
            after(&front, "page/?([0-9]{1,})/?$", 2),
            [
                "comment-page-([0-9]{1,})/?$\tindex.php?&page_id=2&cpage=$matches[1]".to_string(),
                format!("ext-api{ep}\tindex.php?&ext-api=$matches[2]"),
            ]
        );
        // Each tag's own `$matches[n]`, the endpoint's two after them.
        let coded = made("/%ext_code%/%postname%/", "0", &registered);
        let both = "index.php?ext_code=$matches[1]&name=$matches[2]";
        for (regex, expected) in [
            (
                format!("([a-z]{{2}})/ext-api{ep}"),
                "index.php?ext_code=$matches[1]&ext-api=$matches[3]".to_string(),
            ),
            (
                format!("([a-z]{{2}})/([^/]+)/ext-api{ep}"),
                format!("{both}&ext-api=$matches[4]"),
            ),
            (
                "([a-z]{2})/([^/]+)(?:/([0-9]+))?/?$".into(),
                format!("{both}&page=$matches[3]"),
            ),
        ] {
            assert_eq!(query(&coded, &regex), Some(expected), "{regex}");
        }
        let archives = made("/archives/%post_id%", "0", &registered);
        assert_eq!(
            query(&archives, "archives/([0-9]{1,9})(?:/([0-9]+))?/?$").as_deref(),
            Some("index.php?p=$matches[1]&page=$matches[2]")
        );
        assert_eq!(
            query(
                &archives,
                &format!("archives/date/([0-9]{{4}})/ext-year{ep}")
            )
            .as_deref(),
            Some("index.php?year=$matches[1]&ext-year=$matches[3]")
        );
        // A type's permastruct takes them, a taxonomy's of no places and
        // one that takes no endpoints do not; a taxonomy's tag replaced.
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let (mut shop, random) = catalog();
        let plain = r#"{"public":true,"rewrite":{"endpoints":false}}"#;
        shop.push(Registered::PostType(PostType::registered(
            "ext_plain",
            &json(plain),
        )));
        shop.extend(endpoints());
        let settings = Settings {
            structure: "/%postname%/",
            registered: &shop,
            random_base: Some("random"),
            random_types: &random,
            ..Settings::default()
        };
        let catalog = rules(&settings);
        assert_eq!(
            query(&catalog, &format!("ext-product/([^/]+)/ext-api{ep}")).as_deref(),
            Some("index.php?ext_product=$matches[1]&ext-api=$matches[3]")
        );
        assert_eq!(
            query(&catalog, "ext-product-tag/([a-z-]+)/?$").as_deref(),
            Some("index.php?ext_product_tag=$matches[1]")
        );
        for absent in [
            format!("ext-product-tag/([a-z-]+)/ext-api{ep}"),
            format!("ext_plain/([^/]+)/ext-api{ep}"),
        ] {
            assert_eq!(query(&catalog, &absent), None, "{absent}");
        }
        assert!(query(&catalog, "ext_plain/([^/]+)/embed/?$").is_some());
        // The month's and the day's folders take their own.
        let dated = [Registered::Endpoint(Endpoint {
            name: "ext-md".into(),
            places: 16 | 32,
            query_var: Some("ext-md".into()),
        })];
        let dated = made("/%postname%/", "0", &dated);
        let month = "([0-9]{4})/([0-9]{1,2})";
        let day = format!("{month}/([0-9]{{1,2}})");
        assert_eq!(
            query(&dated, &format!("{month}/ext-md{ep}")).as_deref(),
            Some("index.php?year=$matches[1]&monthnum=$matches[2]&ext-md=$matches[4]")
        );
        assert!(query(&dated, &format!("{day}/ext-md{ep}")).is_some());
        assert_eq!(query(&dated, &format!("([0-9]{{4}})/ext-md{ep}")), None);
    }

    /// Every setup of `reference/rewrite/golden.sh`.
    #[test]
    fn rules_match_php() {
        let golden = include_str!("../tests/golden/rewrite-rules.tsv");
        let mut setups = 0;
        for setup in golden.split("setup\t").skip(1) {
            let (head, expected) = setup.split_once('\n').unwrap();
            let fields: Vec<&str> = head.split('\t').collect();
            let settings = Settings {
                structure: fields[0],
                category_base: fields[1],
                tag_base: fields[2],
                page_on_front: fields[3],
                home_path: "",
                registered: &[],
                random_base: Some("random"),
                random_types: &[],
            };
            let ours: String = rules(&settings)
                .iter()
                .map(|(regex, query)| format!("{regex}\t{query}\n"))
                .collect();
            assert_eq!(ours, expected, "{head}");
            setups += 1;
        }
        assert_eq!(setups, 16);
        assert!(rules(&Settings::default()).is_empty());
        let under = rules(&Settings {
            structure: "/%postname%/",
            home_path: "/blog",
            ..Settings::default()
        });
        assert!(!under.iter().any(|(r, _)| r == "robots\\.txt$"));
        assert_eq!(under.len(), 89);
    }

    /// A dispatcher with a callback on `random_rewrite_rules`.
    struct Callback;

    impl hyscribe_model::hooks::Dispatch for Callback {
        fn attached(&self, hook: &str) -> bool {
            hook == "random_rewrite_rules"
        }
        fn filter(&self, _hook: &str, value: Value, _args: &[Value]) -> Value {
            value
        }
        fn action(&self, _hook: &str, _args: &[Value]) {}
    }

    /// The rules vary with the post types that are randomable, and are not
    /// kept where a callback may answer anything.
    #[tokio::test(flavor = "multi_thread")]
    async fn compiled_rules_follow_random_types_and_callbacks() {
        let compiled = Compiled::default();
        let types = [("book".to_string(), "books".to_string())];
        let plain = Settings {
            structure: "/%postname%/",
            ..Settings::default()
        };
        let typed = Settings {
            random_types: &types,
            ..plain
        };
        let first = compiled.rewriter(&typed);
        assert!(Arc::ptr_eq(&first, &compiled.rewriter(&typed)));
        assert!(!Arc::ptr_eq(&first, &compiled.rewriter(&plain)));
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Callback);
        hyscribe_model::hooks::scoped(&dispatch, || {
            let one = compiled.rewriter(&typed);
            assert!(!Arc::ptr_eq(&one, &compiled.rewriter(&typed)));
            // A callback on one of the hooks runs the build where it may wait.
            let built = crate::built_where_callbacks_may_block(&|| compiled.rewriter(&plain));
            assert!(!Arc::ptr_eq(&built, &compiled.rewriter(&plain)));
            assert_eq!(
                dispatch.filter("random_rewrite_rules", Value::Bool(true), &[]),
                Value::Bool(true)
            );
            dispatch.action("random_rewrite_rules", &[]);
        });
        let kept = crate::built_where_callbacks_may_block(&|| compiled.rewriter(&plain));
        assert!(Arc::ptr_eq(&kept, &compiled.rewriter(&plain)));
    }

    /// A rule whose regex the matcher cannot read is left out.
    #[test]
    fn an_unreadable_rule_is_left_out() {
        let rewriter = compile(
            vec![
                ("(".into(), "index.php?a=1".into()),
                ("ok/?$".into(), "index.php?b=1".into()),
            ],
            false,
        );
        assert_eq!(rewriter.rules.len(), 1);
    }
}
