// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rewrite rules `WP_Rewrite::rewrite_rules()` generates for a
//! permalink structure: regexes in the order requests are matched against
//! them, each with the query it stands for.

use std::collections::HashMap;

use hyscribe_model::Post;

use crate::formatting::sanitize_title_for_query;
use crate::permalinks::{Permalinks, tokens};
use crate::types::{
    EP_ATTACHMENT, EP_AUTHORS, EP_CATEGORIES, EP_COMMENTS, EP_DATE, EP_DAY, EP_MONTH, EP_PAGES,
    EP_PERMALINK, EP_ROOT, EP_SEARCH, EP_TAGS, EP_YEAR, Permastruct, PostType, Taxonomy,
};
use hyscribe_phpser::{rawurlencode, urldecode};

/// The options the rules depend on.
#[derive(Debug, Default)]
pub struct Settings<'a> {
    /// `permalink_structure`.
    pub structure: &'a str,
    /// `category_base`.
    pub category_base: &'a str,
    /// `tag_base`.
    pub tag_base: &'a str,
    /// `page_on_front`.
    pub page_on_front: &'a str,
    /// The path of the home URL, which keeps the robots, favicon and
    /// sitemap rules out when it is not the root.
    pub home_path: &'a str,
    /// What the extensions registered on `init`, after core's, in order:
    /// their rules, and their post types and taxonomies, whose archive
    /// rules, rewrite tags and permastructs follow.
    pub registered: &'a [Registered],
    /// The random content base (`WP_Rewrite::get_random_base()`), or
    /// `None` when `wp_enable_random_content_redirect` turns the rules off.
    pub random_base: Option<&'a str>,
    /// The randomable post types an extension registered with a rewrite, as
    /// their name and archive slug: each has a rule under the random base.
    pub random_types: &'a [(String, String)],
}

/// What an extension registered that makes rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Registered {
    /// `add_rewrite_rule()`.
    Rule(AddedRule),
    /// `register_post_type()`.
    PostType(PostType),
    /// `register_taxonomy()`.
    Taxonomy(Taxonomy),
    /// `add_rewrite_endpoint()`.
    Endpoint(Endpoint),
    /// `add_rewrite_tag()`.
    Tag(Tag),
}

/// An endpoint an extension added with `add_rewrite_endpoint()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// `$name`, the path text after a structure's own.
    pub name: String,
    /// `$places`: the `EP_*` bits of the structures it follows.
    pub places: i64,
    /// `$query_var`, `None` for `false`.
    pub query_var: Option<String>,
}

/// A rewrite tag an extension added with `add_rewrite_tag()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// `%name%`.
    pub tag: String,
    /// The regex it stands for in a structure.
    pub regex: String,
    /// The query it adds, `name=` and the like.
    pub query: String,
}

/// A rule an extension added with `add_rewrite_rule()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedRule {
    /// The regex.
    pub regex: String,
    /// The query it stands for.
    pub query: String,
    /// Whether it was added to the top.
    pub top: bool,
}

const INDEX: &str = "index.php";
const FEED_REGEX2: &str = "(feed|rdf|rss|rss2|atom)/?$";
const TRACKBACK_REGEX: &str = "trackback/?$";
const PAGE_REGEX: &str = "page/?([0-9]{1,})/?$";
const COMMENT_REGEX: &str = "comment-page-([0-9]{1,})/?$";
const EMBED_REGEX: &str = "embed/?$";

/// `generate_rewrite_rules()`'s arguments: the endpoint mask, which
/// decides which comment page rules and endpoints a structure gets, and
/// whether it is paged, has feeds, has comment feeds, walks its folders and
/// takes endpoints.
#[derive(Clone, Copy, PartialEq)]
struct Mask {
    ep: i64,
    paged: bool,
    feed: bool,
    forcomments: bool,
    walk_dirs: bool,
    endpoints: bool,
}

impl Mask {
    const NONE: Mask = Mask {
        ep: 0,
        paged: true,
        feed: true,
        forcomments: false,
        walk_dirs: true,
        endpoints: true,
    };
    const COMMENTS: Mask = Mask {
        ep: EP_COMMENTS,
        paged: false,
        forcomments: true,
        walk_dirs: false,
        ..Mask::NONE
    };
    /// `%pagename%` is one folder, so PHP's `walk_dirs` of false and this
    /// mask's true make the same rules.
    const PAGES: Mask = Mask::at(EP_PAGES);

    /// A random archive: one rule, without feeds, paging or an embed.
    const RANDOM: Mask = Mask {
        paged: false,
        feed: false,
        walk_dirs: false,
        ..Mask::NONE
    };

    /// An extension's permastruct.
    fn of(permastruct: &Permastruct) -> Mask {
        Mask {
            ep: permastruct.ep_mask,
            paged: permastruct.paged,
            feed: permastruct.feed,
            forcomments: permastruct.forcomments,
            walk_dirs: permastruct.walk_dirs,
            endpoints: permastruct.endpoints,
        }
    }

    /// A core structure's mask: `ep` and the defaults.
    const fn at(ep: i64) -> Mask {
        Mask { ep, ..Mask::NONE }
    }
}

/// Rules in PHP array order: setting a regex already there keeps its place.
#[derive(Default)]
struct Rules {
    entries: Vec<(String, String)>,
    positions: HashMap<String, usize>,
}

impl Rules {
    fn set(&mut self, regex: String, query: String) {
        let at = *self
            .positions
            .entry(regex.clone())
            .or_insert(self.entries.len());
        match self.entries.get_mut(at) {
            Some(rule) => rule.1 = query,
            None => self.entries.push((regex, query)),
        }
    }

    /// `array_merge( $self, $later )`.
    fn merge(mut self, later: Rules) -> Rules {
        for (regex, query) in later.entries {
            self.set(regex, query);
        }
        self
    }

    /// `later`'s rules after these, but those whose regex these have.
    fn extend(mut self, later: Rules) -> Rules {
        for (regex, query) in later.entries {
            if !self.positions.contains_key(&regex) {
                self.set(regex, query);
            }
        }
        self
    }
}

impl<const N: usize> From<[(String, String); N]> for Rules {
    fn from(rules: [(String, String); N]) -> Rules {
        let mut made = Rules::default();
        for (regex, query) in rules {
            made.set(regex, query);
        }
        made
    }
}

/// `WP_Rewrite`: the rewrite tags with their regexes and query vars, the
/// page on the front, which gets the root's comment page rule, the
/// extensions' post types, whose tags make a structure a permalink's, and
/// their endpoints: the regex after a structure's, the places it goes and
/// the query it appends, by regex in the order first added.
struct Rewrite<'a> {
    tags: HashMap<String, (String, String)>,
    page_on_front: &'a str,
    types: Vec<(String, bool)>,
    endpoints: Vec<(String, i64, String)>,
}

/// The rules, in order.
pub fn rules(settings: &Settings) -> Vec<(String, String)> {
    let structure = settings.structure;
    if structure.is_empty() {
        return Vec::new();
    }
    let links = Permalinks::new(structure, settings.category_base, settings.tag_base);
    let (front, root) = (links.front(), links.root());
    let mut rewrite = Rewrite {
        tags: [
            ("%year%", "([0-9]{4})", "year="),
            ("%monthnum%", "([0-9]{1,2})", "monthnum="),
            ("%day%", "([0-9]{1,2})", "day="),
            ("%hour%", "([0-9]{1,2})", "hour="),
            ("%minute%", "([0-9]{1,2})", "minute="),
            ("%second%", "([0-9]{1,2})", "second="),
            ("%postname%", "([^/]+)", "name="),
            ("%post_id%", "([0-9]+)", "p="),
            ("%author%", "([^/]+)", "author_name="),
            ("%pagename%", "([^/]+?)", "pagename="),
            ("%search%", "(.+)", "s="),
            ("%category%", "(.+?)", "category_name="),
            ("%post_tag%", "([^/]+)", "tag="),
            ("%post_format%", "([^/]+)", "post_format="),
        ]
        .map(|(tag, regex, query)| (tag.into(), (regex.into(), query.into())))
        .into(),
        page_on_front: settings.page_on_front,
        types: Vec::new(),
        endpoints: Vec::new(),
    };
    // The extensions' rewrite tags, endpoints and permastructs, in the
    // order registered.
    let mut permastructs = Vec::new();
    for registered in settings.registered {
        let (name, regex, query, permastruct) = match registered {
            Registered::Rule(_) => continue,
            Registered::Endpoint(endpoint) => {
                rewrite.add_endpoint(endpoint);
                continue;
            }
            Registered::Tag(tag) => {
                rewrite.add_tag(&tag.tag, &tag.regex, &tag.query);
                continue;
            }
            Registered::PostType(kind) => {
                rewrite.types.push((kind.name.clone(), kind.hierarchical));
                let (regex, var) = if kind.hierarchical {
                    ("(.+?)", "pagename")
                } else {
                    ("([^/]+)", "name")
                };
                let query = kind.query_var.as_ref().map_or_else(
                    || format!("post_type={}&{var}=", kind.name),
                    |var| format!("{var}="),
                );
                (&kind.name, regex, query, &kind.rewrite)
            }
            Registered::Taxonomy(taxonomy) => {
                let query = taxonomy.query_var.as_ref().map_or_else(
                    || format!("taxonomy={}&term=", taxonomy.name),
                    |var| format!("{var}="),
                );
                let regex = taxonomy.tag_regex();
                (&taxonomy.name, regex, query, &taxonomy.rewrite)
            }
        };
        let Some(permastruct) = permastruct else {
            continue;
        };
        rewrite.add_tag(&format!("%{name}%"), regex, &query);
        let structure = permastruct.structure(name, front, root);
        permastructs.push((structure, Mask::of(permastruct)));
    }
    let extra: Vec<Rules> = [
        ("category", EP_CATEGORIES),
        ("post_tag", EP_TAGS),
        ("post_format", 0),
    ]
    .iter()
    .filter_map(|(taxonomy, ep)| {
        let mask = Mask::at(*ep);
        links
            .term_structure(taxonomy)
            .map(|structure| (structure, mask))
    })
    .chain(permastructs)
    .map(|(structure, mask)| rewrite.generate(&structure, mask))
    .collect();

    let mut top = Rules::from(
        [
            ("^wp-json/?$", "index.php?rest_route=/"),
            ("^wp-json/(.*)?", "index.php?rest_route=/$matches[1]"),
            ("^index.php/wp-json/?$", "index.php?rest_route=/"),
            (
                "^index.php/wp-json/(.*)?",
                "index.php?rest_route=/$matches[1]",
            ),
            ("^wp-sitemap\\.xml$", "index.php?sitemap=index"),
            (
                "^wp-sitemap-([a-z]+?)-([a-z\\d_-]+?)-(\\d+?)\\.xml$",
                "index.php?sitemap=$matches[1]&sitemap-subtype=$matches[2]&paged=$matches[3]",
            ),
            (
                "^wp-sitemap-([a-z]+?)-(\\d+?)\\.xml$",
                "index.php?sitemap=$matches[1]&paged=$matches[2]",
            ),
        ]
        .map(|(r, q)| (r.to_string(), q.to_string())),
    );
    // A plugin's rules from `init` follow core's top rules; a regex of
    // core's keeps core's query.
    let added = |top: bool| {
        let mut rules = Rules::default();
        for registered in settings.registered {
            match registered {
                Registered::Rule(rule) if rule.top == top => {
                    rules.set(rule.regex.clone(), rule.query.clone());
                }
                Registered::PostType(kind) if top => {
                    for (regex, query) in archive_rules(kind, front, root) {
                        rules.set(regex, query);
                    }
                }
                _ => {}
            }
        }
        rules
    };
    top = top.extend(added(true));
    for rules in extra {
        top = top.merge(rules);
    }
    let random = random_rules(settings, &links, &rewrite, &top);
    if matches!(settings.home_path, "" | "/") {
        top = top.merge(Rules::from(
            [
                ("robots\\.txt$", "index.php?robots=1"),
                ("favicon\\.ico$", "index.php?favicon=1"),
                ("sitemap\\.xml", "index.php?sitemap=index"),
            ]
            .map(|(r, q)| (r.to_string(), q.to_string())),
        ));
    }
    top = top.merge(Rules::from(
        [
            (
                ".*wp-(atom|rdf|rss|rss2|feed|commentsrss2)\\.php$",
                "index.php?feed=old",
            ),
            (".*wp-app\\.php(/.*)?$", "index.php?error=403"),
            (".*wp-register.php$", "index.php?register=true"),
        ]
        .map(|(r, q)| (r.to_string(), q.to_string())),
    ));

    let post = rewrite.generate(structure, Mask::at(EP_PERMALINK));
    let date = rewrite.generate(&links.date_structure(), Mask::at(EP_DATE));
    let root_rules = rewrite.generate(&format!("{root}/"), Mask::at(EP_ROOT));
    let comments = rewrite.generate(&format!("{root}comments"), Mask::COMMENTS);
    let search = rewrite.generate(&format!("{root}search/%search%"), Mask::at(EP_SEARCH));
    let author = rewrite.generate(&format!("{front}author/%author%"), Mask::at(EP_AUTHORS));
    // `page_rewrite_rules()` widens the page name tag once the post rules
    // are built.
    rewrite.add_tag("%pagename%", "(.?.+?)", "pagename=");
    let page = rewrite.generate(&format!("{root}%pagename%"), Mask::PAGES);
    let verbose = verbose_page_rules(structure);
    let (first, second) = if verbose { (page, post) } else { (post, page) };
    [
        random, root_rules, comments, search, author, date, first, second,
    ]
    .into_iter()
    .fold(top, Rules::merge)
    .extend(added(false))
    .entries
}

/// `use_verbose_page_rules`: the structure starts with a token that page
/// paths could be mistaken for.
pub fn verbose_page_rules(structure: &str) -> bool {
    let first = structure
        .split_once('%')
        .and_then(|(_, rest)| rest.split_once('%'))
        .map(|(token, _)| token);
    matches!(first, Some("postname" | "category" | "tag" | "author"))
}

fn preg_index(n: usize) -> String {
    format!("$matches[{n}]")
}

impl Rewrite<'_> {
    /// `WP_Rewrite::add_rewrite_tag()`: a tag already there takes the new
    /// regex and query in its place.
    fn add_tag(&mut self, tag: &str, regex: &str, query: &str) {
        self.tags
            .insert(tag.to_string(), (regex.to_string(), query.to_string()));
    }

    /// `generate_rewrite_rules()`'s `$ep_query_append` entry of an
    /// endpoint: its name matched with anything after it, the query var
    /// it fills, as text (`false` is empty).
    fn add_endpoint(&mut self, endpoint: &Endpoint) {
        let regex = format!("{}(/(.*))?/?$", endpoint.name);
        let query = format!("&{}=", endpoint.query_var.as_deref().unwrap_or_default());
        match self.endpoints.iter_mut().find(|(seen, ..)| *seen == regex) {
            Some(seen) => (seen.1, seen.2) = (endpoint.places, query),
            None => self.endpoints.push((regex, endpoint.places, query)),
        }
    }

    /// `str_replace( $this->rewritecode, $replacements, $subject )` in one
    /// pass: each `%tag%` the rewrite knows is replaced wherever it sits,
    /// after a stray `%` or a multi-byte character too.
    fn replace(&self, subject: &str, query: bool) -> String {
        let mut out = String::with_capacity(subject.len());
        let mut at = 0;
        while let Some(start) = subject.get(at..).and_then(|s| s.find('%')) {
            let start = at + start;
            out.push_str(subject.get(at..start).unwrap_or_default());
            let close = subject
                .get(start + 1..)
                .and_then(|s| s.find('%'))
                .map(|i| start + 1 + i);
            let known = close
                .and_then(|end| subject.get(start..=end))
                .and_then(|tag| self.tags.get(tag));
            match (close, known) {
                (Some(end), Some((regex, var))) => {
                    out.push_str(if query { var } else { regex });
                    at = end + 1;
                }
                _ => {
                    out.push('%');
                    at = start + 1;
                }
            }
        }
        out.push_str(subject.get(at..).unwrap_or_default());
        out
    }

    /// `generate_rewrite_rules()`.
    fn generate(&self, structure: &str, mask: Mask) -> Rules {
        let endpoints: &[(String, i64, String)] =
            if mask.endpoints { &self.endpoints } else { &[] };
        let (paged, for_comments, walk_dirs) = (mask.paged, mask.forcomments, mask.walk_dirs);
        let feed_regex = format!("feed/{FEED_REGEX2}");
        let front = structure
            .get(..structure.find('%').unwrap_or(0))
            .unwrap_or_default();
        let mut queries: Vec<String> = Vec::new();
        for (i, token) in tokens(structure).into_iter().enumerate() {
            let previous = queries.last().map(|q| format!("{q}&")).unwrap_or_default();
            queries.push(format!(
                "{previous}{}{}",
                self.replace(token, true),
                preg_index(i + 1)
            ));
        }
        let rest = if front == "/" || front.is_empty() {
            structure.to_string()
        } else {
            structure.replace(front, "")
        };
        let rest = rest.trim_matches('/');
        let dirs: Vec<&str> = if walk_dirs {
            rest.split('/').collect()
        } else {
            vec![rest]
        };
        let mut post_rewrite = Rules::default();
        let mut path = front.trim_start_matches('/').to_string();
        for dir in dirs {
            let specific = match dir {
                "%year%" => EP_YEAR,
                "%monthnum%" => EP_MONTH,
                "%day%" => EP_DAY,
                _ => 0,
            };
            path = format!("{path}{dir}/").trim_start_matches('/').to_string();
            let mut regex = self.replace(&path, false);
            let num_toks = tokens(&path).len();
            let query = num_toks
                .checked_sub(1)
                .and_then(|i| queries.get(i))
                .cloned()
                .unwrap_or_default();
            let next = preg_index(num_toks + 1);
            let feed_query = format!(
                "{INDEX}?{query}&feed={next}{}",
                if for_comments { "&withcomments=1" } else { "" }
            );
            let embed = (
                format!("{regex}{EMBED_REGEX}"),
                format!("{INDEX}?{query}&embed=true"),
            );
            let mut rewrite = if mask.feed {
                Rules::from([
                    (format!("{regex}{feed_regex}"), feed_query.clone()),
                    (format!("{regex}{FEED_REGEX2}"), feed_query),
                    embed.clone(),
                ])
            } else {
                Rules::default()
            };
            if paged {
                rewrite.set(
                    format!("{regex}{PAGE_REGEX}"),
                    format!("{INDEX}?{query}&paged={next}"),
                );
            }
            if mask.ep & (EP_PAGES | EP_PERMALINK) != 0 {
                rewrite.set(
                    format!("{regex}{COMMENT_REGEX}"),
                    format!("{INDEX}?{query}&cpage={next}"),
                );
            } else if mask.ep & EP_ROOT != 0 && !matches!(self.page_on_front, "" | "0") {
                rewrite.set(
                    format!("{regex}{COMMENT_REGEX}"),
                    format!(
                        "{INDEX}?{query}&page_id={}&cpage={next}",
                        self.page_on_front
                    ),
                );
            }
            // The endpoints whose places fit.
            let after = preg_index(num_toks + 2);
            for (ep_regex, places, ep_query) in endpoints {
                if places & mask.ep != 0 || places & specific != 0 {
                    rewrite.set(
                        format!("{regex}{ep_regex}"),
                        format!("{INDEX}?{query}{ep_query}{after}"),
                    );
                }
            }
            if num_toks > 0 {
                let time = [
                    "%year%",
                    "%monthnum%",
                    "%day%",
                    "%hour%",
                    "%minute%",
                    "%second%",
                ];
                let post = ["%postname%", "%post_id%", "%pagename%"]
                    .iter()
                    .any(|t| path.contains(t))
                    || time.iter().all(|t| path.contains(t));
                // Else the first of the extensions' post types it has.
                let custom = (!post)
                    .then(|| {
                        let mut types = self.types.iter();
                        types.find(|(name, _)| path.contains(&format!("%{name}%")))
                    })
                    .flatten();
                let page = match custom {
                    Some((_, hierarchical)) => *hierarchical,
                    None => path.contains("%pagename%"),
                };
                let post = post || custom.is_some();
                if post {
                    let trackback = (
                        format!("{regex}{TRACKBACK_REGEX}"),
                        format!("{INDEX}?{query}&tb=1"),
                    );
                    let base: String = regex.trim_end_matches('/').replace(['(', ')'], "");
                    let attachment = format!("{INDEX}?attachment={}", preg_index(1));
                    let sub = |sub: &str| {
                        Rules::from([
                            (format!("{sub}?$"), attachment.clone()),
                            (
                                format!("{sub}{TRACKBACK_REGEX}"),
                                format!("{attachment}&tb=1"),
                            ),
                            (
                                format!("{sub}{feed_regex}"),
                                format!("{attachment}&feed={}", preg_index(2)),
                            ),
                            (
                                format!("{sub}{FEED_REGEX2}"),
                                format!("{attachment}&feed={}", preg_index(2)),
                            ),
                            (
                                format!("{sub}{COMMENT_REGEX}"),
                                format!("{attachment}&cpage={}", preg_index(2)),
                            ),
                            (
                                format!("{sub}{EMBED_REGEX}"),
                                format!("{attachment}&embed=true"),
                            ),
                        ])
                    };
                    // An attachment's endpoints, at both of its forms.
                    for (ep_regex, places, ep_query) in endpoints {
                        if places & EP_ATTACHMENT != 0 {
                            for sub in ["/([^/]+)/", "/attachment/([^/]+)/"] {
                                rewrite.set(
                                    format!("{base}{sub}{ep_regex}"),
                                    format!("{attachment}{ep_query}{}", preg_index(3)),
                                );
                            }
                        }
                    }
                    regex = format!("{}(?:/([0-9]+))?/?$", regex.trim_end_matches('/'));
                    rewrite.set(regex, format!("{INDEX}?{query}&page={next}"));
                    rewrite = Rules::from([embed, trackback]).merge(rewrite);
                    if !page {
                        rewrite = rewrite.merge(sub(&format!("{base}/([^/]+)/")));
                    }
                    rewrite = sub(&format!("{base}/attachment/([^/]+)/")).merge(rewrite);
                } else {
                    rewrite.set(format!("{regex}?$"), format!("{INDEX}?{query}"));
                }
            }
            post_rewrite = rewrite.merge(post_rewrite);
        }
        post_rewrite
    }
}

/// `WP_Post_Type::add_rewrite_rules()`'s rules of a post type's archive,
/// which `add_rewrite_rule()` puts at the top as the type registers.
fn archive_rules(kind: &PostType, front: &str, root: &str) -> Vec<(String, String)> {
    let (Some(rewrite), Some(slug)) = (&kind.rewrite, &kind.archive) else {
        return Vec::new();
    };
    let base = if rewrite.with_front {
        format!("{}{slug}", front.get(1..).unwrap_or_default())
    } else {
        format!("{root}{slug}")
    };
    let query = format!("{INDEX}?post_type={}", kind.name);
    let mut rules = vec![(format!("{base}/?$"), query.clone())];
    if kind.archive_feeds {
        let feed = format!("{query}&feed=$matches[1]");
        rules.push((format!("{base}/feed/{FEED_REGEX2}"), feed.clone()));
        rules.push((format!("{base}/{FEED_REGEX2}"), feed));
    }
    if kind.archive_pages {
        let paged = format!("{query}&paged=$matches[1]");
        rules.push((format!("{base}/page/([0-9]{{1,}})/?$"), paged));
    }
    rules
}

/// `WP_Rewrite::random_rewrite_rules()` without the check for a page or
/// post at the base, which a request makes (see [`taken`]), and
/// `rewrite_rules()`'s steps on them: the rules `top` already has go, then
/// the `random_rewrite_rules` filter.
fn random_rules(settings: &Settings, links: &Permalinks, rewrite: &Rewrite, top: &Rules) -> Rules {
    let Some(slug) = settings.random_base else {
        return Rules::default();
    };
    let base = format!("{}{slug}", links.root());
    let mut rules = Rules::default();
    let mut add = |regex: String, query| {
        if !top.positions.contains_key(&regex) {
            rules.set(regex, query);
        }
    };
    add(format!("{base}/?$"), format!("{INDEX}?random=1"));
    // The author archive, then the taxonomies' in registration order.
    let mut archives = vec![
        ("author", "author"),
        (links.category_slug(), "category"),
        (links.tag_slug(), "post_tag"),
        ("type", "post_format"),
    ];
    // An extension's taxonomy with a permastruct, of a randomable post type.
    let randomable: Vec<&str> = settings
        .registered
        .iter()
        .filter_map(|registered| match registered {
            Registered::PostType(kind) if kind.randomable => Some(kind.name.as_str()),
            _ => None,
        })
        .chain(["post"])
        .collect();
    for registered in settings.registered {
        let Registered::Taxonomy(taxonomy) = registered else {
            continue;
        };
        let of_random = taxonomy
            .object_types
            .iter()
            .any(|t| randomable.contains(&t.as_str()));
        if let Some(permastruct) = taxonomy
            .rewrite
            .as_ref()
            .filter(|_| taxonomy.queryable && of_random)
        {
            archives.push((&permastruct.slug, &taxonomy.name));
        }
    }
    for (slug, tag) in archives {
        let archive = rewrite.generate(&format!("{base}/{slug}/%{tag}%"), Mask::RANDOM);
        for (regex, query) in archive.entries {
            add(regex, format!("{query}&random=1"));
        }
    }
    for (name, slug) in settings.random_types {
        add(
            format!("{base}/{slug}/?$"),
            format!("{INDEX}?post_type={name}&random=1"),
        );
    }
    filtered(rules)
}

/// `apply_filters( 'random_rewrite_rules', $rules )`: an answer that is not
/// an array of text keys and values leaves the rules as they were.
fn filtered(rules: Rules) -> Rules {
    use hyscribe_phpser::{Key, Value};
    if !hyscribe_model::hooks::has_action("random_rewrite_rules") {
        return rules;
    }
    let given = Value::Array(
        rules
            .entries
            .iter()
            .map(|(regex, query)| {
                (
                    Key::String(regex.clone().into_bytes()),
                    Value::String(query.clone().into_bytes()),
                )
            })
            .collect(),
    );
    let answer = hyscribe_model::hooks::apply_filters("random_rewrite_rules", given, &[]);
    let Some(items) = answer.as_array() else {
        return rules;
    };
    let text = |bytes: &[u8]| String::from_utf8(bytes.to_vec()).ok();
    let mut made = Rules::default();
    for (key, value) in items {
        let regex = text(&key.to_php_string());
        let query = value.as_bytes().and_then(text);
        if let Some((regex, query)) = regex.zip(query) {
            made.set(regex, query);
        }
    }
    made
}

/// `WP_Rewrite::get_random_base()` of the `wp_random_base` option's value
/// (`get_option()`'s, which `_wp_filter_taxonomy_base()` has trimmed): the
/// default `random` when it is empty.
pub fn random_base(option: &[u8]) -> String {
    let base = taxonomy_base(option);
    if base.is_empty() {
        "random".into()
    } else {
        base
    }
}

/// `untrailingslashit()` and `_wp_filter_taxonomy_base()`, which `get_option()`
/// runs over `wp_random_base`: the slashes at both ends and a leading
/// `/index.php/` gone.
pub fn taxonomy_base(option: &[u8]) -> String {
    let text = String::from_utf8_lossy(option);
    let text = text.trim_end_matches(['/', '\\']);
    let text = text.strip_prefix("/index.php/").unwrap_or(text);
    text.trim_matches('/').to_string()
}

/// `WP_Rewrite::post_permalinks_share_random_base()`: the structure is the
/// post name alone, as `/%postname%/`.
pub fn shares_base(structure: &str) -> bool {
    let root = Permalinks::new(structure, "", "").root();
    let alone = format!("/{root}%postname%");
    !structure.is_empty() && (structure == alone || structure == format!("{alone}/"))
}

/// Whether a page, or with `share` a post, publicly viewable holds the
/// random base: the part of `random_rewrite_rules()` that reads the
/// database. `page` and `post` are what `get_page_by_path()` finds for the
/// base as a page and as a post.
pub fn taken(page: Option<&Post>, post: Option<&Post>, share: bool) -> bool {
    page.into_iter().chain(post.filter(|_| share)).any(viewable)
}

/// `is_post_publicly_viewable()` of a page, post or attachment: published,
/// an attachment as `get_post_status()` resolves it.
fn viewable(post: &Post) -> bool {
    if post.post_type != "attachment" {
        return post.status == "publish";
    }
    // An attachment that inherits from a parent is published, or not, as the
    // parent is; one the path finds has none, so it is published.
    !matches!(post.status.as_str(), "private" | "trash" | "auto-draft")
}

/// `get_page_by_path()`'s parts of `path`: its names between slashes, each
/// through `sanitize_title_for_query()`.
pub fn page_path(path: &str) -> Vec<Vec<u8>> {
    let path = rawurlencode(&urldecode(path.as_bytes()));
    let path = String::from_utf8_lossy(&path)
        .replace("%2F", "/")
        .replace("%20", " ");
    path.trim_matches('/')
        .split('/')
        .map(|part| sanitize_title_for_query(part.as_bytes()))
        .collect()
}

/// `get_page_by_path()`'s choice among `pages`: one named the last of
/// `parts` whose parents are named the parts before it, up to a top level
/// one, a page before an attachment.
pub fn page_by_path<'a>(parts: &[Vec<u8>], pages: &'a [Post]) -> Option<&'a Post> {
    page_by_path_of(parts, pages, "page")
}

/// [`page_by_path`] of a post of `post_type`, which it prefers to an
/// attachment.
pub fn page_by_path_of<'a>(
    parts: &[Vec<u8>],
    pages: &'a [Post],
    post_type: &str,
) -> Option<&'a Post> {
    let by_id = |id: u64| pages.iter().find(|page| page.id == id);
    let mut found = None;
    for page in pages.iter().filter(|page| Some(&page.name) == parts.last()) {
        let mut count = 0;
        let mut at = page;
        while let Some(parent) = (at.parent != 0).then(|| by_id(at.parent)).flatten() {
            count += 1;
            match parts
                .len()
                .checked_sub(count + 1)
                .and_then(|i| parts.get(i))
            {
                Some(name) if *name == parent.name => at = parent,
                _ => break,
            }
        }
        // Every name on the way up matched, the last name included.
        if at.parent == 0 && parts.len() == count + 1 {
            found = Some(page);
            if page.post_type == post_type {
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use hyscribe_model::hooks::{Dispatch, scoped};
    use hyscribe_phpser::{Key, Value};
    use std::sync::Arc;

    fn settings(base: Option<&'static str>) -> Settings<'static> {
        Settings {
            structure: "/%postname%/",
            random_base: base,
            random_types: &[],
            ..Settings::default()
        }
    }

    fn query<'a>(made: &'a [(String, String)], regex: &str) -> Option<&'a str> {
        made.iter()
            .find(|(seen, _)| seen == regex)
            .map(|(_, query)| query.as_str())
    }

    fn post(post_type: &str, status: &str) -> Post {
        Post {
            post_type: post_type.into(),
            status: status.into(),
            ..Post::default()
        }
    }

    /// Expected values read from `WP_Rewrite::generate_rewrite_rules()`:
    /// `str_replace` over the whole path and over each `%.+?%` token.
    #[test]
    fn stray_percent_signs_leave_tags_replaced() {
        let post = |structure: &str, regex: &str, want: &str| {
            let made = rules(&Settings {
                structure,
                ..Settings::default()
            });
            assert_eq!(query(&made, regex), Some(want), "{structure}");
        };
        post(
            "/50%/%postname%/",
            "50%/([^/]+)(?:/([0-9]+))?/?$",
            "index.php?%/%$matches[1]&page=$matches[2]",
        );
        post(
            "/%%postname%/",
            "%([^/]+)(?:/([0-9]+))?/?$",
            "index.php?%name=$matches[1]&page=$matches[2]",
        );
        post(
            "/%\u{e9}/%postname%/",
            "%\u{e9}/([^/]+)(?:/([0-9]+))?/?$",
            "index.php?%\u{e9}/%$matches[1]&page=$matches[2]",
        );
        let made = rules(&Settings {
            structure: "/%postname%/",
            category_base: "%e3%82%ab",
            ..Settings::default()
        });
        assert_eq!(
            query(&made, "%e3%82%ab/(.+?)/?$"),
            Some("index.php?%e3%$matches[1]&%ab/%$matches[2]")
        );
    }

    #[test]
    fn replacing_tags_keeps_a_lone_percent_and_the_text_after_it() {
        let made = Rewrite {
            tags: HashMap::from([("%a%".to_string(), ("(A)".to_string(), "a=".to_string()))]),
            page_on_front: "",
            types: Vec::new(),
            endpoints: Vec::new(),
        };
        assert_eq!(made.replace("%a%x%a%", false), "(A)x(A)");
        assert_eq!(made.replace("%a%x%a%", true), "a=xa=");
        assert_eq!(made.replace("x%%a%y%", false), "x%(A)y%");
        assert_eq!(made.replace("%\u{e9}%a%", false), "%\u{e9}(A)");
        assert_eq!(made.replace("%", false), "%");
        assert_eq!(made.replace("%%", false), "%%");
    }

    #[test]
    fn the_random_base_has_its_rules() {
        let made = rules(&settings(Some("random")));
        assert_eq!(query(&made, "random/?$"), Some("index.php?random=1"));
        let expected = [
            (
                "random/author/([^/]+)/?$",
                "index.php?author_name=$matches[1]&random=1",
            ),
            (
                "random/category/(.+?)/?$",
                "index.php?category_name=$matches[1]&random=1",
            ),
            (
                "random/tag/([^/]+)/?$",
                "index.php?tag=$matches[1]&random=1",
            ),
            (
                "random/type/([^/]+)/?$",
                "index.php?post_format=$matches[1]&random=1",
            ),
        ];
        for (regex, want) in expected {
            assert_eq!(query(&made, regex), Some(want), "{regex}");
        }
        // `generate_rewrite_rules()` is told to add no paging, feed or embed.
        let random = made.iter().filter(|(seen, _)| seen.starts_with("random/"));
        assert_eq!(random.count(), 1 + expected.len());
        // They come before the rules of the root, which would take them.
        let at = |regex: &str| made.iter().position(|(seen, _)| seen == regex);
        assert!(at("random/?$") < at("(.?.+?)/embed/?$"));
        assert!(
            rules(&settings(None))
                .iter()
                .all(|(_, q)| !q.contains("random=1"))
        );
    }

    #[test]
    fn the_random_base_follows_the_taxonomy_bases_and_the_root() {
        let made = rules(&Settings {
            structure: "/index.php/%postname%/",
            category_base: "topics",
            tag_base: "labels",
            random_base: Some("any"),
            random_types: &[],
            ..Settings::default()
        });
        assert_eq!(
            query(&made, "index.php/any/topics/(.+?)/?$"),
            Some("index.php?category_name=$matches[1]&random=1")
        );
        assert!(query(&made, "index.php/any/labels/([^/]+)/?$").is_some());
        assert!(query(&made, "index.php/any/?$").is_some());
    }

    #[test]
    fn the_random_base_takes_the_taxonomy_bases_as_get_option_answers() {
        // `_wp_filter_taxonomy_base()` trims the slashes and `/index.php/`.
        let made = rules(&Settings {
            structure: "/%postname%/",
            category_base: "/topics/",
            tag_base: "/index.php/labels",
            random_base: Some("random"),
            ..Settings::default()
        });
        assert!(query(&made, "random/topics/(.+?)/?$").is_some());
        assert!(query(&made, "random/labels/([^/]+)/?$").is_some());
        // Nor to walk the folders, which an encoded base has after its `%`.
        let made = rules(&Settings {
            category_base: "%e3%82%ab",
            ..settings(Some("random"))
        });
        let encoded = made.iter().filter(|(r, _)| r.starts_with("random/%e3"));
        let encoded: Vec<&str> = encoded.map(|(regex, _)| regex.as_str()).collect();
        assert_eq!(encoded, ["random/%e3%82%ab/(.+?)/?$"]);
        // Slashes alone are no base.
        let made = rules(&Settings {
            structure: "/%postname%/",
            category_base: "/",
            random_base: Some("random"),
            ..Settings::default()
        });
        assert!(query(&made, "random/category/(.+?)/?$").is_some());
    }

    /// A type or taxonomy with no query var queries by name, one with no
    /// rewrite makes no rules, and a random archive of a taxonomy with no
    /// query var does the same.
    #[test]
    fn types_without_a_query_var_or_a_rewrite_query_by_name() {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let items = ["ext_item".to_string()];
        let registered = [
            Registered::PostType(PostType::registered(
                "ext_item",
                &json(r#"{"public":true,"has_archive":true,"query_var":false,"randomable":true}"#),
            )),
            Registered::PostType(PostType::registered(
                "ext_hidden",
                &json(r#"{"public":true,"rewrite":false}"#),
            )),
            Registered::Taxonomy(Taxonomy::registered(
                "ext_group",
                &items,
                &json(r#"{"query_var":false}"#),
            )),
            Registered::Taxonomy(Taxonomy::registered(
                "ext_off",
                &items,
                &json(r#"{"rewrite":false}"#),
            )),
            // A taxonomy a visitor may not query is left out of the random rules.
            Registered::Taxonomy(Taxonomy::registered(
                "ext_closed",
                &items,
                &json(r#"{"publicly_queryable":false}"#),
            )),
            // A taxonomy of a type that is not randomable is left out of the random rules.
            Registered::Taxonomy(Taxonomy::registered(
                "ext_plain",
                &["ext_hidden".to_string()],
                &json(r#"{"query_var":false}"#),
            )),
        ];
        let made = rules(&Settings {
            registered: &registered,
            ..settings(Some("random"))
        });
        assert!(
            made.iter()
                .any(|(r, q)| !r.starts_with("random/") && q.contains("taxonomy=ext_plain"))
        );
        for name in ["ext_plain", "ext_closed"] {
            let var = format!("taxonomy={name}");
            assert!(
                made.iter()
                    .all(|(r, q)| !(r.starts_with("random/") && q.contains(&var)))
            );
        }
        assert!(
            made.iter()
                .any(|(_, q)| q.starts_with("index.php?post_type=ext_item&name="))
        );
        assert!(
            made.iter()
                .any(|(_, q)| q.starts_with("index.php?taxonomy=ext_group&term="))
        );
        assert!(made.iter().any(|(r, q)| r.starts_with("random/")
            && q.starts_with("index.php?taxonomy=ext_group&term=")));
        assert!(made.iter().all(|(_, q)| !q.contains("ext_hidden")));
        assert!(made.iter().all(|(_, q)| !q.contains("ext_off")));
    }

    /// A query var core owns is left to core, one of its own kept.
    #[test]
    fn a_core_query_var_is_not_an_extension_s() {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let object = ["ext_item".to_string()];
        for var in [
            "name", "pagename", "p", "page_id", "cat", "tag", "feed", "paged", "s",
        ] {
            let args = json(&format!(r#"{{"public":true,"query_var":"{var}"}}"#));
            assert_eq!(
                PostType::registered("ext_item", &args).query_var,
                None,
                "{var}"
            );
            let taxonomy = Taxonomy::registered("ext_group", &object, &args);
            assert_eq!(taxonomy.query_var, None, "{var}");
        }
        let args = json(r#"{"public":true,"query_var":"item"}"#);
        let kept = PostType::registered("ext_item", &args).query_var;
        assert_eq!(kept.as_deref(), Some("item"));
    }

    /// An archive's feed and page rules follow its `feeds` and `pages`.
    #[test]
    fn an_archive_without_feeds_or_pages_has_the_one_rule() {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let archive = |rewrite: &str| {
            let args = format!(r#"{{"public":true,"has_archive":true,"rewrite":{rewrite}}}"#);
            PostType::registered("ext_item", &json(&args))
        };
        let count = |rewrite: &str| {
            let kind = archive(rewrite);
            archive_rules(&kind, "", "").len()
        };
        assert_eq!(count(r#"{"feeds":false,"pages":false}"#), 1);
        assert_eq!(count(r#"{"feeds":true,"pages":false}"#), 3);
        assert_eq!(count(r#"{"feeds":false,"pages":true}"#), 2);
        assert_eq!(count(r#"{"feeds":true,"pages":true}"#), 4);
        // Without the front the archive's rules go from the root.
        let rootless = archive(r#"{"with_front":false}"#);
        assert_eq!(
            archive_rules(&rootless, "/blog/", "r/")[0].0,
            "r/ext_item/?$"
        );
        let fronted = archive(r#"{"with_front":true}"#);
        assert_eq!(
            archive_rules(&fronted, "/blog/", "r/")[0].0,
            "blog/ext_item/?$"
        );
    }

    /// `exclude_from_search`, `publicly_queryable` and `randomable` follow
    /// `public` and `has_archive` unless given.
    #[test]
    fn a_type_s_visibility_defaults_follow_public_and_its_archive() {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let kind = |args: &str| PostType::registered("ext_doc", &json(args));
        let private = kind(r#"{"public":false}"#);
        assert!(private.exclude_from_search);
        assert!(!private.viewable());
        let public = kind(r#"{"public":true}"#);
        assert!(!public.exclude_from_search);
        assert!(public.viewable());
        let opened = kind(r#"{"public":false,"publicly_queryable":true,"has_archive":true}"#);
        assert!(opened.viewable());
        assert!(opened.randomable);
        // Randomable needs both a queryable type and an archive.
        assert!(!kind(r#"{"public":true}"#).randomable);
        assert!(!kind(r#"{"public":false,"has_archive":true}"#).randomable);
        assert!(!kind(r#"{"publicly_queryable":true}"#).randomable);
        assert!(kind(r#"{"public":true,"has_archive":true}"#).randomable);
    }

    /// A hierarchical type with no labels is named as pages are.
    #[test]
    fn a_hierarchical_post_type_is_labelled_as_pages() {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let label = |args: &str| PostType::registered("ext_doc", &json(args)).label;
        assert_eq!(label(r#"{"hierarchical":true}"#), b"Pages");
        assert_eq!(label(r#"{"hierarchical":false}"#), b"Posts");
    }

    #[test]
    fn a_randomable_post_type_has_a_rule_under_the_base() {
        let types = [("rnd_note".to_string(), "notes".to_string())];
        let made = rules(&Settings {
            random_types: &types,
            ..settings(Some("random"))
        });
        assert_eq!(
            query(&made, "random/notes/?$"),
            Some("index.php?post_type=rnd_note&random=1")
        );
    }

    #[test]
    fn a_rule_added_on_top_keeps_its_place() {
        let added = [Registered::Rule(AddedRule {
            regex: "random/?$".into(),
            query: "index.php?mine=1".into(),
            top: true,
        })];
        let made = rules(&Settings {
            registered: &added,
            ..settings(Some("random"))
        });
        assert_eq!(query(&made, "random/?$"), Some("index.php?mine=1"));
        assert_eq!(made.iter().filter(|(r, _)| r == "random/?$").count(), 1);
    }

    struct Answer(Value);

    impl Dispatch for Answer {
        fn attached(&self, hook: &str) -> bool {
            hook == "random_rewrite_rules"
        }
        fn filter(&self, _hook: &str, _value: Value, _args: &[Value]) -> Value {
            self.0.clone()
        }
        fn action(&self, _hook: &str, _args: &[Value]) {}
    }

    fn filtered_by(answer: Value) -> Vec<(String, String)> {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Answer(answer));
        scoped(&dispatch, || {
            // An action of the hook is no business of the rules.
            hyscribe_model::hooks::do_action("random_rewrite_rules", &[]);
            rules(&settings(Some("random")))
        })
    }

    #[test]
    fn the_random_rules_are_filtered() {
        let item =
            |key: &[u8], value: &[u8]| (Key::String(key.to_vec()), Value::String(value.to_vec()));
        let made = filtered_by(Value::Array(vec![
            item(b"mine/?$", b"index.php?random=1&mine=1"),
            item(b"\xff", b"bad"),
            (Key::String(b"x".to_vec()), Value::Int(3)),
        ]));
        assert_eq!(query(&made, "mine/?$"), Some("index.php?random=1&mine=1"));
        assert!(query(&made, "random/?$").is_none());
        assert!(query(&made, "x").is_none());
        // What is no array leaves the rules as they were.
        let kept = filtered_by(Value::Bool(false));
        assert_eq!(query(&kept, "random/?$"), Some("index.php?random=1"));
    }

    #[test]
    fn the_base_is_the_option_or_random() {
        assert_eq!(random_base(b""), "random");
        assert_eq!(random_base(b"/"), "random");
        assert_eq!(random_base(b"/any/"), "any");
        assert_eq!(random_base(b"/index.php/any"), "any");
        assert_eq!(taxonomy_base(b"/a/b\\"), "a/b");
    }

    #[test]
    fn only_the_post_name_alone_shares_the_base() {
        assert!(shares_base("/%postname%/"));
        assert!(shares_base("/%postname%"));
        assert!(shares_base("/index.php/%postname%/"));
        assert!(!shares_base("/%year%/%postname%/"));
        assert!(!shares_base("/blog/%postname%/"));
        assert!(!shares_base(""));
    }

    #[test]
    fn a_published_page_or_shared_post_takes_the_base() {
        let page = post("page", "publish");
        let draft = post("page", "draft");
        let posted = post("post", "publish");
        assert!(taken(Some(&page), None, false));
        assert!(!taken(Some(&draft), None, false));
        assert!(!taken(None, None, true));
        assert!(!taken(None, Some(&posted), false));
        assert!(taken(None, Some(&posted), true));
        assert!(taken(Some(&post("attachment", "inherit")), None, false));
        assert!(!taken(Some(&post("attachment", "private")), None, false));
        assert!(!taken(Some(&post("attachment", "trash")), None, false));
        assert!(!taken(Some(&post("attachment", "auto-draft")), None, false));
    }

    #[test]
    fn a_nested_page_is_found_through_its_parents() {
        let mut parent = post("page", "publish");
        (parent.id, parent.name) = (1, "parent".into());
        let mut child = post("page", "publish");
        (child.id, child.parent, child.name) = (2, 1, "child".into());
        let mut stray = post("page", "publish");
        (stray.id, stray.parent, stray.name) = (3, 9, "child".into());
        let pages = [stray.clone(), child.clone(), parent.clone()];
        assert_eq!(
            page_by_path(&page_path("parent/child"), &pages),
            Some(&child)
        );
        assert_eq!(page_by_path(&page_path("parent"), &pages), Some(&parent));
        assert_eq!(page_by_path(&page_path("other/child"), &pages), None);
        assert_eq!(page_by_path(&page_path("child"), &[child, stray]), None);
    }

    #[test]
    fn a_page_is_found_by_the_type_asked() {
        let mut page = post("page", "publish");
        page.name = "random".into();
        let mut posted = post("post", "publish");
        posted.name = "random".into();
        let pages = [posted.clone(), page.clone()];
        let parts = page_path("random");
        assert_eq!(page_by_path(&parts, &pages), Some(&page));
        assert_eq!(page_by_path_of(&parts, &pages, "post"), Some(&posted));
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
    /// `ext_catalog` state, then its rules.
    fn catalog() -> Vec<Registered> {
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let product = ["ext_product".to_string()];
        let taxonomy =
            |name, args| Registered::Taxonomy(Taxonomy::registered(name, &product, &json(args)));
        let kind = |name, args| Registered::PostType(PostType::registered(name, &json(args)));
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
            kind(
                "ext_product",
                r#"{"public":true,"has_archive":"ext-shop","rewrite":{"slug":"ext-product","with_front":false,"feeds":true}}"#,
            ),
            kind("ext_gadget", r#"{"public":true,"has_archive":true}"#),
            kind(
                "ext_doc",
                r#"{"public":true,"hierarchical":true,"rewrite":{"slug":"ext-docs"}}"#,
            ),
        ];
        registered.extend(front_rules());
        registered
    }

    /// The endpoints and rewrite tags of the test extension's
    /// `ext_endpoints` state: each endpoint's query var, `None` for PHP's
    /// `false`.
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

    /// The rules of each setup of `reference/endpoints/setups.list` are
    /// PHP's, in PHP's order, byte for byte (`reference/endpoints/golden.sh`),
    /// the random content rules, which this test leaves out of the settings,
    /// aside.
    #[test]
    fn an_extension_s_endpoints_and_tags_make_php_s_rules() {
        let golden = include_str!("../../hyscribe-http/tests/golden/extension-endpoints.tsv");
        let render = |lines: String| -> String {
            lines
                .lines()
                .filter(|line| !line.contains("random=1"))
                .map(|line| format!("{line}\n"))
                .collect()
        };
        let mut setups = 0;
        for setup in golden.split("setup\t").skip(1) {
            let (head, expected) = setup.split_once('\n').unwrap();
            let [structure, shop, front]: [&str; 3] =
                head.split('\t').collect::<Vec<_>>().try_into().unwrap();
            let mut registered = match shop {
                "1" => catalog(),
                _ => front_rules(),
            };
            registered.extend(endpoints());
            let settings = Settings {
                structure,
                page_on_front: front,
                registered: &registered,
                random_base: Some("random"),
                ..Settings::default()
            };
            let ours: String = rules(&settings)
                .iter()
                .map(|(regex, query)| format!("{regex}\t{query}\n"))
                .collect();
            let (ours, expected) = (render(ours), render(expected.to_string()));
            let at = ours.bytes().zip(expected.bytes()).position(|(a, b)| a != b);
            assert!(ours == expected, "{head}: differs at {at:?}");
            setups += 1;
        }
        assert_eq!(setups, 8);
    }

    /// Two cases PHP's recording does not cover, worked out from
    /// `WP_Rewrite::generate_rewrite_rules()` and
    /// `WP_Rewrite::rewrite_rules()`: a type registered with
    /// `rewrite.endpoints` false gets no endpoint rules (its `ep_mask` is
    /// `EP_NONE`), and the month's and the day's date folders take the
    /// endpoints of `EP_MONTH` and `EP_DAY`, each with its own captures.
    #[test]
    fn endpoints_of_the_dated_folders_and_of_types_without_them() {
        let query = |made: &[(String, String)], regex: &str| {
            let found = made.iter().find(|(r, _)| r == regex);
            found.map(|(_, q)| q.clone())
        };
        let ep = "(/(.*))?/?$";
        let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        let mut shop = catalog();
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
            ..Settings::default()
        };
        let catalog = rules(&settings);
        assert_eq!(
            query(&catalog, &format!("ext_plain/([^/]+)/ext-api{ep}")),
            None
        );
        assert!(query(&catalog, "ext_plain/([^/]+)/embed/?$").is_some());
        let dated = [Registered::Endpoint(Endpoint {
            name: "ext-md".into(),
            places: 16 | 32,
            query_var: Some("ext-md".into()),
        })];
        let settings = Settings {
            structure: "/%postname%/",
            registered: &dated,
            random_base: Some("random"),
            ..Settings::default()
        };
        let dated = rules(&settings);
        let month = "([0-9]{4})/([0-9]{1,2})";
        let day = format!("{month}/([0-9]{{1,2}})");
        assert_eq!(
            query(&dated, &format!("{month}/ext-md{ep}")).as_deref(),
            Some("index.php?year=$matches[1]&monthnum=$matches[2]&ext-md=$matches[4]")
        );
        assert!(query(&dated, &format!("{day}/ext-md{ep}")).is_some());
        assert_eq!(query(&dated, &format!("([0-9]{{4}})/ext-md{ep}")), None);
    }
}
