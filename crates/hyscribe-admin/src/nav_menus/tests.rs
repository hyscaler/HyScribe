// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus screen against what PHP answers the requests of
//! `reference/menus/cases.list`, over the site `reference/menus/*.sql` make.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_model::{OrderBy, Post, PostQuery, Term, TermOrder, TermQuery};
use hyscribe_phpser::{addslashes, parse_str, remove_query_arg};
use hyscribe_testkit::{Dump, SqlValue, default_install, hs_admin_page, unhex};

use super::*;
use crate::admin_bar::Browser;
use crate::page::REMOVABLE;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

const CASES: &str = include_str!("../../../../reference/menus/cases.list");
const GOLDEN: &str = include_str!("../../../hyscribe-http/tests/golden/menus.tsv");
const CONTENT: &str = include_str!("../../../../reference/menus/content.sql");
const FRONT: &str = include_str!("../../../../reference/menus/front.sql");
const BARE: &str = include_str!("../../../../reference/menus/bare.sql");
const FIVE: &str = include_str!("../../../../reference/menus/five.sql");

/// The text of a column.
fn bytes(value: &SqlValue) -> Vec<u8> {
    match value {
        SqlValue::Text(text) => text.clone(),
        SqlValue::Number(number) => number.clone().into_bytes(),
        SqlValue::Null => Vec::new(),
    }
}

fn text(value: &SqlValue) -> String {
    String::from_utf8(bytes(value)).unwrap()
}

fn int(value: &SqlValue) -> u64 {
    text(value).parse().unwrap()
}

/// Rows of the statements `sql` holds, one statement on a line each, the
/// column lists of the two inserts that give one standing for tables.
fn dump(sql: &str) -> Dump {
    let sql = sql
        .replace("),\n(", "),(")
        .replace(
            "`wp_options` (option_name, option_value, autoload)",
            "`options`",
        )
        .replace(
            "INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES\n",
            "INSERT INTO `usermeta` VALUES ",
        )
        .replace(
            "INSERT INTO wp_options (option_name, option_value, autoload) VALUES",
            "-- ",
        );
    Dump::parse(sql.as_bytes()).unwrap()
}

/// `UPDATE wp_options SET option_value = '..' WHERE option_name = '..';` of
/// `sql`, as name and value.
fn updates(sql: &str) -> Vec<(String, Vec<u8>)> {
    let head = "UPDATE wp_options SET option_value = '";
    let lines = sql.lines().filter_map(|line| line.strip_prefix(head));
    let split = |line: &str| {
        let (value, rest) = line.split_once("' WHERE option_name = '")?;
        let name = rest.strip_suffix("';")?;
        Some((name.to_string(), value.as_bytes().to_vec()))
    };
    lines.filter_map(split).collect()
}

/// A post of the dump's row.
fn post(row: &[SqlValue]) -> Post {
    Post {
        id: int(&row[0]),
        author: int(&row[1]),
        date: text(&row[2]),
        date_gmt: text(&row[3]),
        content: bytes(&row[4]),
        title: bytes(&row[5]),
        excerpt: bytes(&row[6]),
        status: text(&row[7]),
        comment_status: text(&row[8]),
        ping_status: text(&row[9]),
        password: bytes(&row[10]),
        name: bytes(&row[11]),
        modified: text(&row[14]),
        modified_gmt: text(&row[15]),
        parent: int(&row[17]),
        guid: bytes(&row[18]),
        menu_order: i64::try_from(int(&row[19])).unwrap(),
        post_type: text(&row[20]),
        mime_type: text(&row[21]),
        comment_count: i64::try_from(int(&row[22])).unwrap(),
    }
}

/// What the default install and `content.sql` hold.
struct Content {
    posts: Vec<Post>,
    /// The post meta of each post.
    meta: HashMap<u64, Vec<(String, Vec<u8>)>>,
    /// Each term with its taxonomy.
    terms: Vec<(String, Term)>,
    /// The terms each object is in.
    relations: Vec<(u64, u64)>,
    /// The options `content.sql` sets.
    options: Vec<(String, Vec<u8>)>,
}

fn content() -> &'static (Content, Content) {
    static CONTENT_ROWS: OnceLock<(Content, Content)> = OnceLock::new();
    CONTENT_ROWS.get_or_init(|| {
        let install = default_install(hyscribe_testkit::TEST_INSTALL).unwrap();
        (read(&install), read(&dump(CONTENT)))
    })
}

fn read(dump: &Dump) -> Content {
    let mut meta: HashMap<u64, Vec<(String, Vec<u8>)>> = HashMap::new();
    for row in dump.table("wp_postmeta") {
        let entry = (text(&row[2]), bytes(&row[3]));
        meta.entry(int(&row[1])).or_default().push(entry);
    }
    let names: HashMap<u64, (Vec<u8>, Vec<u8>)> = dump
        .table("wp_terms")
        .map(|row| (int(&row[0]), (bytes(&row[1]), bytes(&row[2]))))
        .collect();
    let terms = dump.table("wp_term_taxonomy").map(|row| {
        let (name, slug) = names[&int(&row[1])].clone();
        let term = Term {
            id: int(&row[1]),
            name,
            slug,
            description: bytes(&row[3]),
            parent: int(&row[4]),
            count: int(&row[5]),
        };
        (text(&row[2]), term)
    });
    Content {
        posts: dump.table("wp_posts").map(post).collect(),
        meta,
        terms: terms.collect(),
        relations: dump
            .table("wp_term_relationships")
            .map(|row| (int(&row[0]), int(&row[1])))
            .collect(),
        options: dump
            .table("options")
            .map(|row| (text(&row[0]), bytes(&row[1])))
            .collect(),
    }
}

thread_local! {
    /// The queries the screen has asked the site for on this thread.
    static ASKED: RefCell<(Vec<PostQuery>, Vec<TermQuery>)> =
        const { RefCell::new((Vec::new(), Vec::new())) };
}

/// What `run` makes of a request, with the posts and terms it asked the site for.
pub(super) fn asking<R>(run: impl FnOnce() -> R) -> (R, Vec<PostQuery>, Vec<TermQuery>) {
    ASKED.with(|asked| asked.take());
    let result = run();
    let (posts, terms) = ASKED.with(|asked| asked.take());
    (result, posts, terms)
}

/// The values a preview gives a new menu and an item in it.
pub(crate) fn previewed(id: &str) -> Option<Value> {
    let json = match id {
        "nav_menu[-1]" => r#"{"name":"Drafted","parent":0}"#,
        "nav_menu_item[-2]" => r#"{"type":"post_type","object":"page","object_id":2}"#,
        _ => return None,
    };
    hyscribe_phpser::json_decode(json.as_bytes())
}

/// A variant `m48...` of `reference/menus/variants.php` over the states of
/// `reference/menus/*.sql`, as `m48two+content+many`.
#[derive(Clone, Debug)]
pub(crate) struct Menus {
    variant: &'static str,
    states: Vec<&'static str>,
}

impl Menus {
    pub(crate) fn of(variant: &'static str) -> Option<Menus> {
        let mut parts = variant.split('+');
        let name = parts.next().filter(|name| name.starts_with("m48"))?;
        Some(Menus {
            variant: name,
            states: parts.collect(),
        })
    }

    /// Whether a changeset's settings are previewed over the state.
    pub(crate) fn previews(&self) -> bool {
        self.has("previewed")
    }

    fn has(&self, state: &str) -> bool {
        self.states.contains(&state)
    }

    /// `get_registered_nav_menus()`.
    pub(crate) fn registered(&self) -> Vec<(String, String)> {
        let primary = ("primary", "Primary <b>main</b> \"menu\"");
        let places: Vec<(&str, &str)> = match self.variant {
            "m48one" => vec![primary],
            "m48two" | "m48hook" => vec![primary, ("footer", "Footer")],
            "m48five" => ["primary", "two", "three", "four", "five"]
                .map(|name| (name, "A place"))
                .to_vec(),
            _ => Vec::new(),
        };
        places
            .into_iter()
            .map(|(name, label)| (name.into(), label.into()))
            .collect()
    }

    /// The register of a sidebar, with no menus.
    pub(crate) fn sidebar(&self) -> bool {
        self.variant == "m48sidebar"
    }

    pub(crate) fn posts(&self) -> Vec<Post> {
        let (install, added) = content();
        let mut posts = install.posts.clone();
        if self.has("bare") {
            for post in posts.iter_mut().filter(|post| post.id != 2) {
                post.status = "draft".into();
            }
        }
        if self.has("content") {
            posts.extend(added.posts.clone());
        }
        if self.has("ranked") {
            // A newer title that holds the words apart, an older one that holds them together.
            posts.extend(
                [
                    (951, "A world hello", "2026-11-06 10:00:00"),
                    (952, "Hello world", "2026-11-05 10:00:00"),
                ]
                .map(|(id, title, date)| Post {
                    id,
                    author: 1,
                    date: date.into(),
                    title: title.as_bytes().to_vec(),
                    status: "publish".into(),
                    post_type: "post".into(),
                    ..Post::default()
                }),
            );
        }
        if self.has("unpublished") {
            for post in &mut posts {
                post.status = "draft".into();
            }
        }
        if self.has("gaps") {
            // The items are kept in the reverse of their ids.
            for post in posts
                .iter_mut()
                .filter(|post| post.post_type == "nav_menu_item")
            {
                post.menu_order = 1000 - i64::try_from(post.id).unwrap();
            }
        }
        if self.has("ghost") {
            // A type that is not registered, which holds a post.
            posts.push(Post {
                id: 960,
                author: 1,
                title: b"Hello ghost".to_vec(),
                status: "publish".into(),
                post_type: "ghost".into(),
                ..Post::default()
            });
        }
        if self.has("added") {
            // An item for a term holds its description, as saved.
            let (_, news) = added.terms.iter().find(|(_, term)| term.id == 904).unwrap();
            let described = news.description.clone();
            posts.extend([937, 938, 939].map(|id| Post {
                content: if id == 938 {
                    described.clone()
                } else {
                    Vec::new()
                },
                id,
                author: 1,
                status: "draft".into(),
                menu_order: 1,
                post_type: "nav_menu_item".into(),
                // The title of a page that is gone is all the item has.
                title: if id == 939 {
                    b"Gone".to_vec()
                } else {
                    Vec::new()
                },
                ..Post::default()
            }));
        }
        for post in &mut posts {
            if self.has("front") && post.id == 3 {
                post.status = "publish".into();
            }
            if self.has("front") && post.id == 936 {
                post.password = b"x".to_vec();
            }
        }
        posts
    }

    /// The post meta `key` of `post`.
    pub(crate) fn meta(&self, post: &Post, key: &str) -> Option<Vec<u8>> {
        if self.has("added") && (937..=939).contains(&post.id) {
            // What `wp_update_nav_menu_item()` stores for the items of `ajax-add`.
            let (kind, object, object_id) = match post.id {
                937 => ("custom", "custom", "937"),
                938 => ("taxonomy", "category", "904"),
                _ => ("post_type", "page", "9999"),
            };
            let value = match key.strip_prefix("_menu_item_")? {
                "type" => kind,
                "object" => object,
                "object_id" => object_id,
                "menu_item_parent" => "0",
                "classes" => "a:1:{i:0;s:0:\"\";}",
                "url" if post.id == 937 => "https://example.test/",
                "url" | "target" | "xfn" => "",
                _ => return None,
            };
            return Some(value.as_bytes().to_vec());
        }
        let (install, added) = content();
        [install, added]
            .iter()
            .filter_map(|content| content.meta.get(&post.id))
            .flatten()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.clone())
    }

    /// Every term of every taxonomy.
    fn terms(&self) -> Vec<(String, Term)> {
        let (install, added) = content();
        let mut terms = install.terms.clone();
        if self.has("content") {
            terms.extend(added.terms.clone());
        }
        if self.has("ghost") {
            let term = Term {
                id: 961,
                name: b"Ghost term".to_vec(),
                slug: b"ghost-term".to_vec(),
                ..Term::default()
            };
            terms.push(("ghost".into(), term));
        }
        if self.has("lone") {
            terms.retain(|(taxonomy, term)| taxonomy != "nav_menu" || term.id == 901);
        }
        if self.has("many") {
            let tags = (1..=308u64).map(|at| {
                let term = Term {
                    id: 1000 + at,
                    name: format!("Tag {at:03}").into_bytes(),
                    slug: format!("tag-{at:03}").into_bytes(),
                    ..Term::default()
                };
                ("post_tag".to_string(), term)
            });
            terms.extend(tags);
        }
        terms
    }

    pub(crate) fn post_terms(&self, post: &Post, taxonomy: &str) -> Vec<Term> {
        let (install, added) = content();
        let relations = install.relations.iter().chain(&added.relations);
        let ids: Vec<u64> = relations
            .filter(|(object, _)| *object == post.id)
            .map(|(_, term)| *term)
            .collect();
        let terms = self.terms().into_iter();
        let mut found: Vec<Term> = terms
            .filter(|(known, term)| known == taxonomy && ids.contains(&term.id))
            .map(|(_, term)| term)
            .collect();
        found.sort_by_key(|term| term.id);
        found
    }

    /// `get_terms()` of `query`.
    pub(crate) fn list_terms(&self, query: &TermQuery) -> Vec<Term> {
        ASKED.with(|asked| asked.borrow_mut().1.push(query.clone()));
        let (install, added) = content();
        let within = |id: u64| {
            let mut relations = install.relations.iter().chain(&added.relations);
            query.objects.is_empty()
                || relations.any(|(object, term)| *term == id && query.objects.contains(object))
        };
        let lower = |bytes: &[u8]| String::from_utf8_lossy(bytes).to_lowercase();
        let mut found: Vec<Term> = self
            .terms()
            .into_iter()
            .filter(|(taxonomy, term)| {
                let names = std::iter::once(&query.taxonomy).chain(&query.taxonomies);
                let slugs = &query.slugs;
                names.into_iter().any(|name| name == taxonomy)
                    && within(term.id)
                    && (query.include.is_empty() || query.include.contains(&term.id))
                    && !query.exclude.contains(&term.id)
                    && query.parent.is_none_or(|parent| parent == term.parent)
                    && (!query.nonempty || term.count > 0)
                    && (slugs.is_empty() || slugs.contains(&term.slug))
                    && query
                        .name_like
                        .as_deref()
                        .is_none_or(|like| lower(&term.name).contains(&like.to_lowercase()))
                    && query.search.as_deref().is_none_or(|search| {
                        let search = search.to_lowercase();
                        lower(&term.name).contains(&search) || lower(&term.slug).contains(&search)
                    })
            })
            .map(|(_, term)| term)
            .collect();
        if let Some((order, descending)) = query.order {
            found.sort_by(|a, b| {
                let order = match order {
                    TermOrder::Name => lower(&a.name).cmp(&lower(&b.name)),
                    TermOrder::Slug => lower(&a.slug).cmp(&lower(&b.slug)),
                    TermOrder::Count => a.count.cmp(&b.count),
                    _ => a.id.cmp(&b.id),
                };
                if descending { order.reverse() } else { order }
            });
        }
        let skip = usize::try_from(query.offset).unwrap();
        let take = query
            .limit
            .map_or(usize::MAX, |n| usize::try_from(n).unwrap());
        found.into_iter().skip(skip).take(take).collect()
    }

    /// `wp_count_terms()`.
    pub(crate) fn count_terms(&self, taxonomy: &str, search: Option<&str>) -> u64 {
        let query = TermQuery {
            taxonomy: taxonomy.into(),
            search: search.map(String::from),
            ..TermQuery::default()
        };
        self.list_terms(&query).len() as u64
    }

    /// `WP_Query` of `query`, as the posts' tests' site has it.
    pub(crate) fn list_posts(&self, query: &PostQuery) -> (Vec<Post>, u64) {
        ASKED.with(|asked| asked.borrow_mut().0.push(query.clone()));
        let lower = |bytes: &[u8]| String::from_utf8_lossy(bytes).to_lowercase();
        let mut found: Vec<Post> = self
            .posts()
            .into_iter()
            .filter(|post| {
                let status = match &query.statuses_out {
                    Some(out) => !out.contains(&post.status),
                    None if query.statuses.is_empty() => post.status == "publish",
                    None => query.statuses.iter().any(|f| f.status == post.status),
                };
                let in_terms = |filter: &hyscribe_model::TermFilter| {
                    let terms = self.post_terms(post, &filter.taxonomy);
                    let any = terms.iter().any(|term| filter.terms.contains(&term.id));
                    any != filter.exclude
                };
                let searched = |term: &String| {
                    let (term, wanted) = match term.strip_prefix('-') {
                        Some(term) => (term.to_lowercase(), false),
                        None => (term.to_lowercase(), true),
                    };
                    let columns: [(&str, &[u8]); 3] = [
                        ("post_title", &post.title),
                        ("post_excerpt", &post.excerpt),
                        ("post_content", &post.content),
                    ];
                    let found = columns.iter().any(|(column, value)| {
                        let wanted = query.search_columns.is_empty()
                            || query.search_columns.iter().any(|c| c == column);
                        wanted && lower(value).contains(&term)
                    });
                    found == wanted
                };
                (query.post_types.is_empty() || query.post_types.contains(&post.post_type))
                    && status
                    && !query.exclude.contains(&post.id)
                    && query.terms.iter().all(in_terms)
                    && query.search.iter().all(searched)
            })
            .collect();
        found.sort_by(|a, b| {
            let orders = query.order.iter().map(|&(column, ascending)| {
                let order = match column {
                    OrderBy::Relevance => crate::posts::content::rank(a, query)
                        .cmp(&crate::posts::content::rank(b, query)),
                    OrderBy::Title => lower(&a.title).cmp(&lower(&b.title)),
                    OrderBy::MenuOrder => a.menu_order.cmp(&b.menu_order),
                    OrderBy::Id => a.id.cmp(&b.id),
                    _ => a.date.cmp(&b.date),
                };
                if ascending || column == OrderBy::Relevance {
                    order
                } else {
                    order.reverse()
                }
            });
            // Ties come in the order of the last column, as the database gives them.
            let last = query.order.last().is_none_or(|&(_, ascending)| ascending);
            let ties = if last {
                a.id.cmp(&b.id)
            } else {
                b.id.cmp(&a.id)
            };
            orders
                .into_iter()
                .find(|order| order.is_ne())
                .unwrap_or(ties)
        });
        let total = found.len() as u64;
        let page = found
            .into_iter()
            .skip(query.offset as usize)
            .take(query.limit as usize)
            .collect();
        (page, total)
    }

    /// Whether `post` is the static front page.
    pub(crate) fn front(&self, post: &Post) -> bool {
        let option = |name| self.option(name).unwrap_or_default();
        option("show_on_front") == b"page"
            && option("page_on_front") == post.id.to_string().as_bytes()
    }

    /// The option `name` the states set.
    pub(crate) fn option(&self, name: &str) -> Option<Vec<u8>> {
        let (_, added) = content();
        let mut options = Vec::new();
        if self.has("content") {
            options.extend(added.options.clone());
        }
        for (state, sql) in [("front", FRONT), ("bare", BARE), ("five", FIVE)] {
            if self.has(state) {
                options.extend(updates(sql));
            }
        }
        if self.has("front") {
            options.push(("sticky_posts".into(), b"a:1:{i:0;i:1;}".to_vec()));
        }
        let own = |pairs: &[(&str, &str)]| -> Vec<(String, Vec<u8>)> {
            pairs
                .iter()
                .map(|(name, value)| (name.to_string(), value.as_bytes().to_vec()))
                .collect()
        };
        // Menu 901 at three of five locations.
        if self.has("three") {
            let places = "a:1:{s:18:\"nav_menu_locations\";a:5:{s:7:\"primary\";i:901;s:3:\"two\";i:901;s:5:\"three\";i:901;s:4:\"four\";i:902;s:4:\"five\";i:0;}}";
            options.extend(own(&[("theme_mods_twentytwentyfive", places)]));
        }
        // A static front page without a posts page, and a posts front page with one.
        if self.has("nopostspage") {
            let page = [
                ("show_on_front", "page"),
                ("page_on_front", "2"),
                ("page_for_posts", "0"),
            ];
            options.extend(own(&page));
        }
        if self.has("postsfront") {
            options.extend(own(&[
                ("show_on_front", "posts"),
                ("page_for_posts", "935"),
            ]));
        }
        let last = options.into_iter().rev();
        last.into_iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value)
    }

    /// The user option `name` of user 1.
    pub(crate) fn user_option(&self, name: &str) -> Option<Vec<u8>> {
        if !self.has("front") {
            return None;
        }
        let rows = dump(&FRONT.replace(", '", ",'"));
        let mut meta = rows.table("usermeta");
        meta.find(|row| text(&row[1]) == name)
            .map(|row| bytes(&row[2]))
    }
}

/// What `reference/menus/variants.php` prints in `m48hook`: the arguments
/// `wp_nav_menu_item_custom_fields` hands its callbacks.
struct Fields;

impl Dispatch for Fields {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_nav_menu_item_custom_fields"
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn printing(
        &self,
        _: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let [id, item, depth, walked, current] = args else {
            panic!("{args:?}");
        };
        let object = |value: &Value| match value {
            Value::Object { class, properties } => {
                (Value::String(class.clone()), properties.clone())
            }
            _ => panic!("{value:?}"),
        };
        let ((class, properties), (args, _)) = (object(item), object(walked));
        let shown = [
            "ID",
            "post_title",
            "post_status",
            "menu_order",
            "db_id",
            "menu_item_parent",
            "object_id",
            "object",
            "type",
            "type_label",
            "url",
            "title",
            "target",
            "attr_title",
            "description",
            "classes",
            "xfn",
            "_invalid",
            "label",
        ];
        let shown = shown.map(|name| {
            let value = lookup(&properties, name).cloned();
            (Key::String(name.into()), value.unwrap_or(Value::Null))
        });
        let list = |items: Vec<Value>| Value::Array((0..).map(Key::Int).zip(items).collect());
        let printed = list(vec![
            id.clone(),
            Value::Array(shown.to_vec()),
            depth.clone(),
            list(vec![class, args]),
            current.clone(),
        ]);
        let json = hyscribe_phpser::json_encode(&printed).unwrap();
        let mut out = format!(
            "<p class=\"ext-fields\">{}</p>",
            hyscribe_kses::esc_html(&json)
        );
        out.push_str(&String::from_utf8(core(None)).unwrap());
        out.into_bytes()
    }
}

#[test]
fn the_variants_are_read() {
    let menus = Menus::of("m48five+content+many").unwrap();
    assert_eq!(menus.variant, "m48five");
    assert_eq!(menus.states, ["content", "many"]);
    assert!(Menus::of("w84all").is_none());
}

/// `page` with its times and nonces masked, and of a screen what
/// `reference/menus/golden.sh` keeps.
fn kept(case: &str, page: &str) -> String {
    let mut page = page.to_string();
    for (mark, digits_after) in [("\"time\":\"", "\""), ("cancel=", "#")] {
        let mut parts = page.split(mark).map(str::to_string);
        let mut out = parts.next().unwrap();
        for part in parts {
            let (time, after) = part.split_once(digits_after).unwrap();
            let time = match time.parse::<u64>() {
                Ok(_) => "%time%",
                Err(_) => time,
            };
            out.push_str(&format!("{mark}{time}{digits_after}{after}"));
        }
        page = out;
    }
    let part = |open: &str, close: &str| {
        let at = page.find(open)?;
        let rest = page.get(at..)?;
        let end = rest.find(close)? + close.len();
        rest.get(..end)
    };
    let screen = (!case.starts_with("page-")).then(|| {
        let body = part("<body", ">")?;
        let data = part("var menus = ", ";\n").or_else(|| part("var menus = ", ";"))?;
        let screen = part("<div id=\"screen-meta\"", "</div><!-- /.wrap-->")?;
        let screen = screen.strip_suffix("</div><!-- /.wrap-->")?;
        Some(format!("{body}\n{}\n{screen}", data.trim_end()))
    });
    unnonced(&screen.flatten().unwrap_or(page))
}

/// `text` with its nonces masked: PHP's `%nonce:<action>%` and any ten
/// hexadecimal digits standing alone.
fn unnonced(text: &str) -> String {
    let mut placed = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("%nonce:") {
        placed.push_str(rest.get(..at).unwrap());
        placed.push_str("%nonce%");
        let tail = rest.get(at + 1..).unwrap();
        rest = tail.get(tail.find('%').unwrap() + 1..).unwrap();
    }
    placed.push_str(rest);
    let mut out = String::new();
    let mut word = String::new();
    for c in placed.chars().chain(['\0']) {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
            continue;
        }
        let nonce = word.len() == 10 && word.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f'));
        out.push_str(if nonce { "%nonce%" } else { &word });
        word.clear();
        out.push(c);
    }
    out.pop();
    out
}

/// Our answer to a read of `cases.list`: the status, the `Location` and the
/// body, or `None` for a request that writes.
fn ours(role: &Role, [method, target, body]: [&str; 3]) -> Option<(u16, String, String)> {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = format!("/hs-admin/{}", path.replace(".php", ""));
    let uri = if query.is_empty() {
        path.clone()
    } else {
        format!("{path}?{query}")
    };
    let get = parse_str(query.as_bytes());
    let form = parse_str(body.as_bytes());
    let entries = |value: &Value| value.as_array().unwrap_or_default().to_vec();
    let (get, post) = (entries(&get), entries(&form));
    let asked = Asked {
        get: &get,
        post: &post,
        referer: None,
        uri: uri.as_bytes(),
        home: SITE,
        user: 1,
        now: 1_794_500_000,
        ip: b"127.0.0.1",
        agent: b"",
        form: None,
    };
    let action = asked.request("action").map(Value::to_php_string);
    let action = action.unwrap_or_default();
    if path.ends_with("admin-ajax") {
        let read = match &action[..] {
            b"menu-get-metabox" => metabox(role, &asked),
            b"menu-quick-search" => quick_search(role, &asked).into_bytes(),
            _ => return None,
        };
        return Some((200, String::new(), String::from_utf8(read).unwrap()));
    }
    let writes =
        method == "POST" || !(action.is_empty() || action == b"edit" || action == b"locations");
    if writes || (action == b"locations" && role.registered_menus().is_empty()) {
        return None;
    }
    if let Some(refusal) = refused(role) {
        return Some(match refusal {
            Answer::Denied(message) => (403, String::new(), message.into()),
            Answer::Died(message) => (500, String::new(), message.into()),
            _ => unreachable!(),
        });
    }
    let selected = asked.request("menu").map_or(0, Value::to_int);
    let done = Done {
        selected,
        ..Done::default()
    };
    let view = match view(role, &asked, done) {
        Shown::Redirect(to) => return Some((302, to, String::new())),
        Shown::View(view) => view,
    };
    let url = format!(
        "{SITE}{}",
        String::from_utf8(addslashes(uri.as_bytes())).unwrap()
    );
    let canonical = String::from_utf8(remove_query_arg(&REMOVABLE, url.as_bytes())).unwrap();
    let slashed = String::from_utf8(addslashes(uri.as_bytes())).unwrap();
    let frame = request(&canonical, &slashed, &BROWSER);
    match view.page(role, &asked, &frame) {
        Answer::Page(page) => Some((200, String::new(), page)),
        Answer::Denied(message) => Some((403, String::new(), message.into())),
        _ => unreachable!(),
    }
}

/// The reads of `cases.list`, over the sites their states make.
#[test]
fn the_menus_screen_is_php_s() {
    let mut golden = GOLDEN.lines();
    let mut failures = Vec::new();
    let mut compared = 0;
    for case in CASES.lines().filter(|line| !line.starts_with('#')) {
        let case: Vec<&str> = case.split('\t').collect();
        let [name, variant, state, role, method, target, body] = case[..] else {
            panic!("{case:?}");
        };
        let php: Vec<&str> = golden.next().unwrap().split('\t').collect();
        assert_eq!(php[0], name);
        let states = state.split('+').filter(|state| *state != "-");
        let variant = if variant == "-" {
            String::new()
        } else {
            std::iter::once(variant)
                .chain(states)
                .collect::<Vec<_>>()
                .join("+")
        };
        let role: &'static str = Box::leak(format!("{variant}:{role}").into_boxed_str());
        // The administrator's requests: the rest are refused before the screen.
        if role.ends_with(":editor") && target.starts_with("admin-ajax") {
            continue;
        }
        let run = || ours(&Role(role), [method, target, body]);
        let dispatch: std::sync::Arc<dyn Dispatch> = std::sync::Arc::new(Fields);
        let answered = if role.starts_with("m48hook") {
            scoped(&dispatch, run)
        } else {
            run()
        };
        let Some((status, location, page)) = answered else {
            continue;
        };
        compared += 1;
        let expected = String::from_utf8(unhex(php[3])).unwrap();
        let expected = unnonced(&hs_admin_page(&expected));
        let page = if status == 302 || status >= 400 {
            String::new()
        } else {
            kept(name, &page)
        };
        let to = php[2].replace("wp-admin/", "hs-admin/").replace(".php", "");
        if (status.to_string().as_str(), location.as_str()) != (php[1], to.as_str()) {
            failures.push(format!("{name}: {status} {location}"));
        } else if status < 400 && page != expected {
            failures.push(format!("{name}: {}", first_difference(&expected, &page)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(compared > 40, "{compared}");
}

fn role(variant: &str, name: &str) -> Role {
    Role(Box::leak(format!("{variant}:{name}").into_boxed_str()))
}

fn entries(query: &str) -> Vec<(Key, Value)> {
    parse_str(query.as_bytes())
        .as_array()
        .unwrap_or_default()
        .to_vec()
}

/// The view of `GET nav-menus?<query>` after an action that left `done`, or
/// as a plain request when there is none, and what `run` makes of it.
fn viewed<R>(
    role: &Role,
    query: &str,
    done: Option<Done>,
    run: impl FnOnce(View, &Asked, &str) -> R,
) -> R {
    let get = entries(query);
    let uri = format!("/hs-admin/nav-menus?{query}");
    let asked = Asked {
        get: &get,
        post: &[],
        referer: None,
        uri: uri.as_bytes(),
        home: SITE,
        user: 1,
        now: 1_794_500_000,
        ip: b"127.0.0.1",
        agent: b"",
        form: None,
    };
    let done = done.unwrap_or_else(|| Done {
        selected: asked.request("menu").map_or(0, Value::to_int),
        ..Done::default()
    });
    match view(role, &asked, done) {
        Shown::View(shown) => run(*shown, &asked, &uri),
        Shown::Redirect(to) => panic!("{to}"),
    }
}

/// The screen's page for `query` in a browser.
fn page_in(role: &Role, query: &str, done: Option<Done>, browser: &Browser) -> String {
    viewed(role, query, done, |view, asked, uri| {
        let canonical = format!("{SITE}{uri}");
        match view.page(role, asked, &request(&canonical, uri, browser)) {
            Answer::Page(page) => page,
            _ => panic!("no page"),
        }
    })
}

fn page_of(role: &Role, query: &str) -> String {
    page_in(role, query, None, &BROWSER)
}

/// `get_post_type_archive_link( 'post' )`: the posts page when the front page is
/// a page and a posts page is set, else the home page.
#[test]
fn the_posts_archive_is_the_posts_page_or_the_home_page() {
    let link = |variant: &str, name: &str| {
        String::from_utf8(archive_url(&role(variant, "administrator"), name)).unwrap()
    };
    assert_eq!(link("m48two+content", "post"), SITE);
    assert_eq!(
        link("m48two+content+front", "post"),
        format!("{SITE}/?page_id=935")
    );
    assert_eq!(link("m48two+content+nopostspage", "post"), SITE);
    assert_eq!(link("m48two+content+postsfront", "post"), SITE);
    assert_eq!(link("m48two+content+front", "page"), "");
}

/// A view keeps the menu edited only when it changes, and the boxes and
/// fields hidden only until the user chooses.
#[test]
fn a_view_keeps_what_php_keeps() {
    let php =
        include_str!("../../../hyscribe-testkit/tests/golden/writes/admin-menus-first-view.tsv");
    let php: Vec<&str> = php
        .lines()
        .filter(|line| line.contains("\t+\tmeta_value\t"))
        .map(|line| line.rsplit('\t').next().unwrap())
        .collect();
    let kept = |variant: &str, query: &str| -> Vec<(String, String)> {
        let user = role(variant, "administrator");
        viewed(&user, query, None, |view, _, _| {
            let meta = view.user_meta(&user);
            let meta = meta.iter().map(|(key, value)| {
                let value = match value {
                    Value::Int(id) => id.to_string(),
                    list => String::from_utf8(hyscribe_phpser::encode(list)).unwrap(),
                };
                (key.to_string(), value)
            });
            meta.collect()
        })
    };
    let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
    // Main is the first menu by name in PHP, the menu 908 here.
    let first = [
        pair("nav_menu_recently_edited", "908"),
        pair("managenav-menuscolumnshidden", php[1]),
        pair("metaboxhidden_nav-menus", php[2]),
    ];
    assert_eq!(kept("m48two+content", ""), first);
    assert_eq!(kept("m48two+content", "menu=902"), first[1..]);
    // The user has chosen, and was last at 902.
    let chosen = "m48two+content+front";
    assert_eq!(
        kept(chosen, "menu=901"),
        [pair("nav_menu_recently_edited", "901")]
    );
    for query in ["", "menu=902", "menu=9999"] {
        assert_eq!(kept(chosen, query), [], "{query}");
    }
}

/// The tab of a box is the search's when one is asked for, and an empty
/// search, or `0`, is none.
#[test]
fn a_box_opens_on_the_tab_asked_for() {
    let user = role("m48two+content", "administrator");
    let tabs = |query: &str| -> Vec<String> {
        let page = page_of(&user, query);
        let tabs = page.split("id=\"posttype-page-tabs\"").nth(1).unwrap();
        let tabs = tabs.split("</ul>").next().unwrap();
        tabs.split("<li")
            .skip(1)
            .map(|tab| tab.split('>').next().unwrap().to_string())
            .collect()
    };
    let (plain, active) = (" ", "  class=\"tabs\"");
    assert_eq!(tabs("menu=901"), [active, plain, plain]);
    assert_eq!(tabs("menu=901&page-tab=all"), [plain, active, plain]);
    for search in ["", "0"] {
        let query = format!("menu=901&page-tab=all&quick-search-posttype-page={search}");
        assert_eq!(tabs(&query), [plain, active, plain], "{search:?}");
    }
    let query = "menu=901&page-tab=all&quick-search-posttype-page=x";
    assert_eq!(tabs(query), [plain, plain, active]);
}

/// A site with one menu says to edit it, with two or more it lists them.
#[test]
fn one_menu_is_edited_and_several_are_chosen_from() {
    let lone = page_of(&role("m48two+content+lone", "administrator"), "menu=901");
    assert!(lone.contains("add-edit-menu-action"));
    assert!(!lone.contains("select-menu-to-edit"));
    let several = page_of(&role("m48two+content", "administrator"), "menu=901");
    assert!(several.contains("select-menu-to-edit"));
    assert!(!several.contains("add-edit-menu-action"));
}

/// A menu's choice names up to three locations and says there are more.
#[test]
fn a_menu_lists_three_locations_at_most() {
    let choice = |variant: &str| {
        let page = page_of(&role(variant, "administrator"), "menu=902");
        let from = page.find("<option value=\"901\"").unwrap();
        let option = page.get(from..).unwrap();
        option
            .split("</option>")
            .next()
            .unwrap()
            .trim_end()
            .to_string()
    };
    assert!(choice("m48five+content+five").ends_with("(A place, A place, A place &hellip;)"));
    assert!(choice("m48five+content+three").ends_with("(A place, A place, A place)"));
}

/// The title an action left is the menu's name, and an empty one is the menu's own.
#[test]
fn the_name_an_action_left_is_shown() {
    let user = role("m48two+content", "administrator");
    let name = |title: &[u8]| {
        let done = Done {
            selected: 902,
            title: title.to_vec(),
            ..Done::default()
        };
        let page = page_in(&user, "menu=902", Some(done), &BROWSER);
        let from = page.find("id=\"menu-name\"").unwrap();
        let value = page.get(from..).unwrap().split("value=\"").nth(1).unwrap();
        value.split('"').next().unwrap().to_string()
    };
    assert_eq!(name(b""), "Side");
    assert_eq!(name(b"Typed"), "Typed");
}

/// Deleting a menu, or none asked for, shows the first menu by name.
#[test]
fn the_screen_after_a_delete_shows_the_first_menu() {
    let user = role("m48two+content", "administrator");
    let selected = |query: &str| viewed(&user, query, None, |view, _, _| view.selected);
    assert_eq!(selected("action=delete&menu=901"), 908);
    assert_eq!(selected("menu=901"), 901);
    assert_eq!(selected(""), 908);
}

/// The first-menu view resets any supplied menu ID to 0, as PHP does.
#[test]
fn the_first_menu_view_resets_an_invalid_menu_id() {
    let selected = |user: &Role| viewed(user, "menu=999", None, |view, _, _| view.selected);
    let first = role("m48one", "administrator");
    assert_eq!(selected(&first), 0);
    let page = page_of(&first, "menu=999");
    assert!(page.contains("name=\"menu\" id=\"menu\" value=\"0\""));
    assert!(page.contains("value=\"Create Menu\""));
    // With existing menus, an unknown ID is kept as supplied.
    let existing = role("m48one+content", "administrator");
    assert_eq!(selected(&existing), 999);
}

/// What an action said is printed with the class of its kind.
#[test]
fn messages_are_printed_by_kind() {
    let user = role("m48two+content", "administrator");
    let messages = [
        Message::Updated("It is done.".into()),
        Message::Error("It is not.".into()),
        Message::ItemError("An item is not.".into()),
    ];
    let done = Done {
        selected: 901,
        messages: messages.to_vec(),
        ..Done::default()
    };
    let page = page_in(&user, "menu=901", Some(done), &BROWSER);
    for (message, class) in [
        ("It is done.", "updated"),
        ("It is not.", "error"),
        ("An item is not.", "error"),
    ] {
        let notice = page
            .split(message)
            .next()
            .unwrap()
            .rsplit("<div")
            .next()
            .unwrap();
        assert!(notice.contains(class), "{message}: {notice}");
    }
    let dismissible = |message: &str| {
        let notice = page
            .split(message)
            .next()
            .unwrap()
            .rsplit("<div")
            .next()
            .unwrap();
        notice.contains("is-dismissible")
    };
    assert!(dismissible("It is done.") && dismissible("It is not."));
    assert!(!dismissible("An item is not."));
}

/// A phone gets the touch events of the menu's drag and drop.
#[test]
fn a_phone_gets_touch_events() {
    let user = role("m48two+content", "administrator");
    let touch = "id=\"jquery-touch-punch-js\"";
    assert!(!page_of(&user, "menu=901").contains(touch));
    let phone = Browser {
        user_agent: b"Mozilla/5.0 (Linux; Android 14) Mobile",
        ..BROWSER
    };
    assert!(page_in(&user, "menu=901", None, &phone).contains(touch));
}

/// A search that has more than one word finds the titles with the phrase
/// before the ones with the words apart, whatever their dates.
#[test]
fn a_search_ranks_the_phrase_first() {
    let user = role("m48two+content+ranked", "administrator");
    let found = |query: &str| {
        let post = entries(query);
        let get = entries("");
        let asked = Asked {
            get: &get,
            post: &post,
            referer: None,
            uri: b"/hs-admin/admin-ajax",
            home: SITE,
            user: 1,
            now: 1_794_500_000,
            ip: b"127.0.0.1",
            agent: b"",
            form: None,
        };
        let found = quick_search(&user, &asked);
        let ids = found
            .lines()
            .map(|line| line.split_once("\"ID\":").unwrap().1);
        ids.map(|id| id.split(',').next().unwrap().parse::<u64>().unwrap())
            .collect::<Vec<_>>()
    };
    let ranked = "action=menu-quick-search&type=quick-search-posttype-post&q=hello+world";
    assert_eq!(found(ranked), [952, 1, 951]);
    let word = "action=menu-quick-search&type=quick-search-posttype-post&q=hello";
    assert_eq!(found(word), [951, 952, 1]);
}

/// The items an Ajax add saved come back as the screen's rows, as PHP prints them,
/// with an extension's fields among them.
#[test]
fn added_items_are_php_s() {
    let case = |name: &str| {
        GOLDEN
            .lines()
            .find(|line| line.starts_with(&format!("{name}\t")))
            .unwrap()
    };
    for (name, variant) in [
        ("ajax-add", "m48two+content+added"),
        ("hook-ajax-add", "m48hook+content+added"),
    ] {
        let php = String::from_utf8(unhex(case(name).split('\t').nth(3).unwrap())).unwrap();
        let expected = unnonced(&hs_admin_page(&php));
        let user = role(variant, "administrator");
        let run = || crate::menu::clean_links(&added_items(&user, &[937, 938, 939]));
        let dispatch: std::sync::Arc<dyn Dispatch> = std::sync::Arc::new(Fields);
        let ours = if name.starts_with("hook") {
            scoped(&dispatch, run)
        } else {
            run()
        };
        let ours = kept(name, &ours);
        assert_eq!(
            ours,
            expected,
            "{name}: {}",
            first_difference(&expected, &ours)
        );
    }
}

/// A search says so when it finds nothing, and lists what it finds otherwise.
#[test]
fn a_search_without_a_hit_says_so() {
    let user = role("m48two+content", "administrator");
    let search = |words: &str| {
        let query = format!("menu=901&page-tab=search&quick-search-posttype-page={words}");
        let page = page_of(&user, &query);
        let from = page.find("id=\"page-search-checklist\"").unwrap();
        page.get(from..)
            .unwrap()
            .split("</ul>")
            .next()
            .unwrap()
            .to_string()
    };
    let none = "No results found.";
    assert!(search("zzzzqq").contains(none));
    let hit = search("sample");
    assert!(!hit.contains(none) && hit.contains("Sample Page"), "{hit}");
}

/// `_wp_ajax_menu_quick_search()` of the form `query` as the administrator.
fn ajax_found(user: &Role, query: &str) -> String {
    let post = entries(query);
    let get = entries("");
    let asked = Asked {
        get: &get,
        post: &post,
        referer: None,
        uri: b"/hs-admin/admin-ajax",
        home: SITE,
        user: 1,
        now: 1_794_500_000,
        ip: b"127.0.0.1",
        agent: b"",
        form: None,
    };
    quick_search(user, &asked)
}

/// The box of a post type lists its posts by title, fifty to a page from the
/// page asked for, and its fifteen newest.
#[test]
fn a_post_type_box_asks_for_its_posts_as_php_does() {
    let user = role("m48two+content", "administrator");
    let main = PostQuery {
        post_types: vec!["post".into()],
        order: vec![(OrderBy::Title, true)],
        limit: 50,
        ..PostQuery::default()
    };
    let recent = PostQuery {
        order: vec![(OrderBy::Date, false)],
        limit: 15,
        ..main.clone()
    };
    let (_, posts, _) = asking(|| page_of(&user, "menu=901"));
    assert!(posts.contains(&main), "{posts:?}");
    assert!(posts.contains(&recent), "{posts:?}");
    let (_, posts, _) = asking(|| page_of(&user, "menu=901&post-tab=all&paged=3"));
    let third = PostQuery {
        offset: 100,
        ..main
    };
    assert!(posts.contains(&third), "{posts:?}");
    // The pages go by their order in the tree first.
    let (_, posts, _) = asking(|| page_of(&user, "menu=901"));
    let pages: Vec<&PostQuery> = posts.iter().filter(|q| q.post_types == ["page"]).collect();
    let order = vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)];
    assert!(pages.iter().any(|q| q.limit == 50 && q.order == order));
    let newest = vec![(OrderBy::Date, false)];
    assert!(pages.iter().any(|q| q.limit == 15 && q.order == newest));
}

/// A post type box's search finds its type only, five newest first, as a
/// logged in user.
#[test]
fn a_post_type_box_searches_as_php_does() {
    let user = role("m48two+content", "administrator");
    let query = "menu=901&post-tab=search&quick-search-posttype-post=foo";
    let (_, posts, _) = asking(|| page_of(&user, query));
    let found = posts.iter().find(|q| q.limit == 5).unwrap();
    assert_eq!(found.post_types, ["post"]);
    assert_eq!(found.order, [(OrderBy::Date, false)]);
    assert_eq!(found.search, ["foo"]);
    assert!(found.logged_in);
}

/// A taxonomy box lists its terms by name, fifty to a page from the page
/// asked for, its ten most used, and the searched ones by use.
#[test]
fn a_taxonomy_box_asks_for_its_terms_as_php_does() {
    let user = role("m48two+content+many", "administrator");
    let query = "menu=901&post_tag-tab=all&paged=2&quick-search-taxonomy-post_tag=tag";
    let (_, _, terms) = asking(|| page_of(&user, query));
    let of = |query: TermQuery| TermQuery {
        taxonomy: "post_tag".into(),
        ..query
    };
    let all = of(TermQuery {
        order: Some((TermOrder::Name, false)),
        limit: Some(50),
        offset: 50,
        ..TermQuery::default()
    });
    let used = of(TermQuery {
        order: Some((TermOrder::Count, true)),
        nonempty: true,
        limit: Some(10),
        ..TermQuery::default()
    });
    let found = of(TermQuery {
        order: Some((TermOrder::Count, true)),
        name_like: Some("tag".into()),
        nonempty: true,
        ..TermQuery::default()
    });
    for expected in [all, used, found] {
        assert!(terms.contains(&expected), "{expected:?} in {terms:?}");
    }
}

/// The quick search asks for ten titles, the phrase first when there is one,
/// and for ten terms by name.
#[test]
fn the_quick_search_asks_as_php_does() {
    let user = role("m48two+content", "administrator");
    let posts = |form: &str| {
        let (_, posts, _) = asking(|| ajax_found(&user, form));
        posts
            .into_iter()
            .filter(|q| q.limit == 10)
            .collect::<Vec<_>>()
    };
    let kind = "action=menu-quick-search&type=quick-search-posttype";
    let words = posts(&format!("{kind}-post&q=hello+world"));
    assert!(!words.is_empty());
    let query = &words[0];
    assert_eq!(query.post_types, ["post"]);
    assert_eq!(query.search_columns, ["post_title"]);
    assert_eq!(
        query.order,
        [(OrderBy::Relevance, false), (OrderBy::Date, false)]
    );
    assert_eq!(query.limit, 10);
    assert!(query.logged_in);
    let empty = posts(&format!("{kind}-post&q="));
    assert!(!empty.is_empty());
    assert_eq!(empty[0].order, [(OrderBy::Date, false)]);
    let pages = posts(&format!("{kind}-page&q=sample"));
    assert_eq!(
        pages[0].order,
        [(OrderBy::MenuOrder, false), (OrderBy::Title, false)]
    );
    let form = "action=menu-quick-search&type=quick-search-taxonomy-category&q=new";
    let (_, _, terms) = asking(|| ajax_found(&user, form));
    let expected = TermQuery {
        taxonomy: "category".into(),
        order: Some((TermOrder::Name, false)),
        name_like: Some("new".into()),
        limit: Some(10),
        ..TermQuery::default()
    };
    assert!(terms.contains(&expected), "{terms:?}");
}

/// A term asked for by its ID is looked up alone.
#[test]
fn a_term_is_looked_up_by_its_id() {
    let user = role("m48two+content", "administrator");
    let form = "action=menu-quick-search&type=get-post-item&object_type=category&ID=904";
    let (found, _, terms) = asking(|| ajax_found(&user, form));
    assert!(found.contains("\"ID\":904"), "{found}");
    let expected = TermQuery {
        taxonomy: "category".into(),
        include: vec![904],
        ..TermQuery::default()
    };
    assert!(terms.contains(&expected), "{terms:?}");
}

/// A type or taxonomy that is not registered finds nothing, though rows hold its name.
#[test]
fn the_quick_search_finds_registered_types_only() {
    let user = role("m48two+content+ghost", "administrator");
    let form = "action=menu-quick-search&type=quick-search-";
    assert_eq!(
        ajax_found(&user, &format!("{form}posttype-ghost&q=hello")),
        ""
    );
    assert_eq!(
        ajax_found(&user, &format!("{form}taxonomy-ghost&q=ghost")),
        ""
    );
}

/// A menu's items are numbered in the order they come in, whatever their stored order.
#[test]
fn the_items_of_a_menu_are_numbered_in_their_order() {
    let user = role("m48two+content+gaps", "administrator");
    let (page, posts, _) = asking(|| page_of(&user, "menu=901"));
    let items = posts.iter().filter(|q| q.post_types == ["nav_menu_item"]);
    assert!(items.count() >= 1, "{posts:?}");
    let positions: Vec<(u64, i64)> = page
        .split("name=\"menu-item-position[")
        .skip(1)
        .map(|part| {
            let (id, rest) = part.split_once("]\" value=\"").unwrap();
            let position = rest.split('"').next().unwrap();
            (id.parse().unwrap(), position.parse().unwrap())
        })
        .collect();
    assert!(positions.len() > 2, "{positions:?}");
    let mut ids: Vec<u64> = positions.iter().map(|(id, _)| *id).collect();
    ids.sort_by(|a, b| b.cmp(a));
    for (id, position) in positions {
        let rank = ids.iter().position(|&known| known == id).unwrap() + 1;
        assert_eq!(position, i64::try_from(rank).unwrap(), "{id}");
    }
}

/// The screen is the one chosen by an action, whatever was edited last, when
/// no menu is asked for.
#[test]
fn a_menu_an_action_chose_stays_selected() {
    let user = role("m48two+content+front", "administrator");
    let done = Done {
        selected: 901,
        ..Done::default()
    };
    assert_eq!(
        viewed(&user, "", Some(done), |view, _, _| view.selected),
        901
    );
    assert_eq!(viewed(&user, "", None, |view, _, _| view.selected), 902);
}

/// The first menu is made on a page of the site, and a site with none sent to
/// the screen that adds a menu.
#[test]
fn a_site_with_no_published_page_adds_its_first_menu_by_redirect() {
    let user = role("m48one+unpublished", "administrator");
    let get = entries("menu=999");
    let asked = Asked {
        get: &get,
        post: &[],
        referer: None,
        uri: b"/hs-admin/nav-menus?menu=999",
        home: SITE,
        user: 1,
        now: 1_794_500_000,
        ip: b"127.0.0.1",
        agent: b"",
        form: None,
    };
    let done = Done {
        selected: 999,
        ..Done::default()
    };
    match view(&user, &asked, done) {
        Shown::Redirect(to) => assert!(to.contains("action=edit&menu=0"), "{to}"),
        Shown::View(_) => panic!("a view"),
    }
}
