// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post types and taxonomies an extension registers, as
//! `WP_Post_Type::set_props()` and `WP_Taxonomy::set_props()` set what the
//! front end reads of them: query vars, rewrites, archives and labels.

use hyscribe_phpser::{Key, Value, lookup};

use crate::formatting::sanitize_title_with_dashes;

/// `EP_PERMALINK`.
pub const EP_PERMALINK: i64 = 1;
/// `EP_ATTACHMENT`.
pub const EP_ATTACHMENT: i64 = 2;
/// `EP_DATE`.
pub const EP_DATE: i64 = 4;
/// `EP_YEAR`.
pub const EP_YEAR: i64 = 8;
/// `EP_MONTH`.
pub const EP_MONTH: i64 = 16;
/// `EP_DAY`.
pub const EP_DAY: i64 = 32;
/// `EP_ROOT`.
pub const EP_ROOT: i64 = 64;
/// `EP_COMMENTS`.
pub const EP_COMMENTS: i64 = 128;
/// `EP_SEARCH`.
pub const EP_SEARCH: i64 = 256;
/// `EP_CATEGORIES`.
pub const EP_CATEGORIES: i64 = 512;
/// `EP_TAGS`.
pub const EP_TAGS: i64 = 1024;
/// `EP_AUTHORS`.
pub const EP_AUTHORS: i64 = 2048;
/// `EP_PAGES`.
pub const EP_PAGES: i64 = 4096;

/// `add_permastruct()`'s arguments, as `array_intersect_key()` and
/// `wp_parse_args()` leave them, with the structure's slug.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permastruct {
    /// `rewrite['slug']`.
    pub slug: String,
    /// `with_front`: after `WP_Rewrite::$front`, else after its root.
    pub with_front: bool,
    /// `ep_mask`, the endpoints its rules take.
    pub ep_mask: i64,
    /// `paged`, `feed`, `forcomments` and `walk_dirs`, as
    /// `generate_rewrite_rules()` takes them.
    pub paged: bool,
    /// `feed`.
    pub feed: bool,
    /// `forcomments`.
    pub forcomments: bool,
    /// `walk_dirs`.
    pub walk_dirs: bool,
    /// `endpoints`: whether the endpoints apply to its rules.
    pub endpoints: bool,
}

impl Permastruct {
    /// The permastruct of `rewrite`, an array, over `feed`'s default.
    fn of(rewrite: &[(Key, Value)], slug: String, ep_mask: i64, feed: bool) -> Permastruct {
        let flag = |key, default| lookup(rewrite, key).map_or(default, |value| !value.is_empty());
        Permastruct {
            slug,
            with_front: flag("with_front", true),
            ep_mask,
            paged: flag("paged", true),
            feed,
            forcomments: flag("forcomments", false),
            walk_dirs: flag("walk_dirs", true),
            endpoints: flag("endpoints", true),
        }
    }

    /// The structure `add_permastruct()` keeps: `WP_Rewrite::$front` or
    /// `$root` before `{slug}/%{name}%`.
    pub fn structure(&self, name: &str, front: &str, root: &str) -> String {
        let before = if self.with_front { front } else { root };
        format!("{before}{}/%{name}%", self.slug)
    }
}

/// A post type an extension registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostType {
    /// Its name, `post_type`'s value.
    pub name: String,
    /// `public`.
    pub public: bool,
    /// `publicly_queryable`.
    pub queryable: bool,
    /// `hierarchical`: its posts are looked up by path, as pages are.
    pub hierarchical: bool,
    /// `exclude_from_search`.
    pub exclude_from_search: bool,
    /// `query_var`, none when `false`.
    pub query_var: Option<String>,
    /// `has_archive`: the archive's slug, `true` being the rewrite slug.
    pub archive: Option<String>,
    /// The archive's paging, `rewrite['pages']`.
    pub archive_pages: bool,
    /// The archive's feeds, `rewrite['feeds']`.
    pub archive_feeds: bool,
    /// `rewrite`, none when `false`.
    pub rewrite: Option<Permastruct>,
    /// `randomable`.
    pub randomable: bool,
    /// Whether `supports` names `post-formats`.
    pub formats: bool,
    /// `labels->name`.
    pub label: Vec<u8>,
    /// `supports`: the features `add_post_type_support()` gets.
    pub supports: Vec<Vec<u8>>,
    /// `taxonomies`.
    pub taxonomies: Vec<Vec<u8>>,
    /// `description`.
    pub description: Vec<u8>,
}

/// A taxonomy an extension registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Taxonomy {
    /// Its name, `taxonomy`'s value.
    pub name: String,
    /// `$object_type`.
    pub object_types: Vec<String>,
    /// `public`.
    pub public: bool,
    /// `publicly_queryable`.
    pub queryable: bool,
    /// `hierarchical`: its terms have parents.
    pub hierarchical: bool,
    /// `query_var`, none when `false` or not queryable.
    pub query_var: Option<String>,
    /// `rewrite`, none when `false`.
    pub rewrite: Option<Permastruct>,
    /// `rewrite['hierarchical']`: a term's path of slugs in its links.
    pub rewrite_hierarchical: bool,
    /// `labels->name`.
    pub label: Vec<u8>,
    /// `labels->singular_name`.
    pub singular: Vec<u8>,
}

/// `$args[ $key ]` when it is not `null`.
fn given<'a>(args: &'a [(Key, Value)], key: &str) -> Option<&'a Value> {
    lookup(args, key).filter(|value| **value != Value::Null)
}

fn truthy(args: &[(Key, Value)], key: &str, default: bool) -> bool {
    given(args, key).map_or(default, |value| !value.is_empty())
}

/// A `query_var` as `set_props()` makes it of `given`: `true` is `name`,
/// text is sanitized, `false` none.
fn query_var(given: Option<&Value>, name: &str) -> Option<String> {
    let var = taken_var(given, name)?;
    // `WP::add_query_var()` leaves core's own variables to core.
    (!CORE_QUERY_VARS.contains(&var.as_str())).then_some(var)
}

/// The variables `WP::$public_query_vars` starts with.
const CORE_QUERY_VARS: &[&str] = &[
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
];

/// The variable `given` asks for before core's own are left out.
fn taken_var(given: Option<&Value>, name: &str) -> Option<String> {
    match given {
        Some(Value::Bool(false)) => None,
        None | Some(Value::Bool(true)) => Some(name.to_string()),
        Some(value) => Some(lossy(&sanitize_title_with_dashes(
            &value.to_php_string(),
            false,
        ))),
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `_get_custom_object_labels()`'s `name` and `singular_name`: the given
/// labels, `label` for a missing name, else `defaults`.
fn labels(args: &[(Key, Value)], defaults: [&str; 2]) -> [Vec<u8>; 2] {
    let labels = given(args, "labels")
        .and_then(Value::as_array)
        .unwrap_or_default();
    let text = |key| given(labels, key).map(Value::to_php_string);
    let name = text("name")
        .filter(|name| !Value::String(name.clone()).is_empty())
        .or_else(|| given(args, "label").map(Value::to_php_string));
    let singular = text("singular_name").or_else(|| name.clone());
    [
        name.unwrap_or_else(|| defaults[0].into()),
        singular.unwrap_or_else(|| defaults[1].into()),
    ]
}

/// `WP_Post_Type::add_supports()`: the features `supports` names, keys where
/// they have arguments; a title and an editor for none, nothing for `false`.
fn supports(given: Option<&Value>) -> Vec<Vec<u8>> {
    let mut features = match given {
        Some(Value::Array(features)) if !features.is_empty() => features
            .iter()
            .map(|(key, value)| match value {
                Value::Array(_) => key.to_php_string(),
                feature => feature.to_php_string(),
            })
            .collect(),
        Some(given) if !given.is_empty() || *given == Value::Bool(false) => Vec::new(),
        _ => vec![b"title".to_vec(), b"editor".to_vec()],
    };
    // An editor saves by itself.
    if features.iter().any(|feature| feature == b"editor") {
        features.push(b"autosave".to_vec());
    }
    features
}

impl PostType {
    /// `register_post_type( $name, $args )`'s type on the front end.
    pub fn registered(name: &str, args: &Value) -> PostType {
        let args = args.as_array().unwrap_or_default();
        let public = truthy(args, "public", false);
        let queryable = truthy(args, "publicly_queryable", public);
        let has_archive = given(args, "has_archive").filter(|value| !value.is_empty());
        let rewrite = match given(args, "rewrite") {
            Some(Value::Bool(false)) => None,
            Some(Value::Array(rewrite)) => Some(&rewrite[..]),
            _ => Some(&[][..]),
        };
        let slug = rewrite
            .and_then(|rewrite| given(rewrite, "slug"))
            .filter(|slug| !slug.is_empty())
            .map_or_else(|| name.to_string(), |slug| lossy(&slug.to_php_string()));
        let flag = |key, default| {
            rewrite
                .and_then(|rewrite| given(rewrite, key))
                .map_or(default, |value| !value.is_empty())
        };
        // `feeds` follows `has_archive` unless both are given.
        let feeds = has_archive.is_some() && flag("feeds", true);
        let ep_mask = rewrite
            .and_then(|rewrite| given(rewrite, "ep_mask"))
            .or_else(|| given(args, "permalink_epmask"))
            .map_or(EP_PERMALINK, Value::to_int);
        let hierarchical = truthy(args, "hierarchical", false);
        let defaults = if hierarchical {
            ["Pages", "Page"]
        } else {
            ["Posts", "Post"]
        };
        let [label, _] = labels(args, defaults);
        PostType {
            name: name.to_string(),
            public,
            queryable,
            hierarchical,
            exclude_from_search: truthy(args, "exclude_from_search", !public),
            query_var: query_var(lookup(args, "query_var"), name),
            archive: has_archive.map(|archive| match archive {
                Value::Bool(true) => slug.clone(),
                archive => lossy(&archive.to_php_string()),
            }),
            archive_pages: flag("pages", true),
            archive_feeds: feeds,
            rewrite: rewrite.map(|rewrite| {
                // `add_permastruct()` takes `feeds` as its `feed`.
                let mut permastruct = Permastruct::of(rewrite, slug.clone(), ep_mask, feeds);
                permastruct.paged = flag("paged", true);
                permastruct
            }),
            randomable: truthy(args, "randomable", queryable && has_archive.is_some()),
            formats: given(args, "supports")
                .and_then(Value::as_array)
                .is_some_and(|supports| {
                    supports.iter().any(|(key, value)| match key {
                        Key::Int(_) => value.as_bytes() == Some(b"post-formats"),
                        Key::String(key) => key.as_slice() == b"post-formats",
                    })
                }),
            label,
            supports: supports(given(args, "supports")),
            description: given(args, "description")
                .map(Value::to_php_string)
                .unwrap_or_default(),
            taxonomies: named_taxonomies(args),
        }
    }

    /// `is_post_type_viewable()`.
    pub fn viewable(&self) -> bool {
        self.queryable
    }
}

/// The names in a post type's `taxonomies` argument.
fn named_taxonomies(args: &[(Key, Value)]) -> Vec<Vec<u8>> {
    let named = given(args, "taxonomies").and_then(Value::as_array);
    let named = named.unwrap_or_default().iter();
    named.map(|(_, name)| name.to_php_string()).collect()
}

/// Whether a post type registered with `args` names `taxonomy` in its
/// `taxonomies`.
pub fn names_taxonomy(args: &Value, taxonomy: &[u8]) -> bool {
    let args = args.as_array().unwrap_or_default();
    named_taxonomies(args).iter().any(|name| name == taxonomy)
}

impl Taxonomy {
    /// `register_taxonomy( $name, $object_type, $args )` on the front end.
    pub fn registered(name: &str, object_types: &[String], args: &Value) -> Taxonomy {
        let args = args.as_array().unwrap_or_default();
        let public = truthy(args, "public", true);
        let queryable = truthy(args, "publicly_queryable", public);
        let hierarchical = truthy(args, "hierarchical", false);
        let rewrite = match given(args, "rewrite") {
            Some(Value::Bool(false)) => None,
            Some(Value::Array(rewrite)) => Some(&rewrite[..]),
            _ => Some(&[][..]),
        };
        let slug = rewrite
            .and_then(|rewrite| given(rewrite, "slug"))
            .filter(|slug| !slug.is_empty())
            .map_or_else(
                || lossy(&sanitize_title_with_dashes(name.as_bytes(), false)),
                |slug| lossy(&slug.to_php_string()),
            );
        let defaults = if hierarchical {
            ["Categories", "Category"]
        } else {
            ["Tags", "Tag"]
        };
        let [label, singular] = labels(args, defaults);
        Taxonomy {
            name: name.to_string(),
            object_types: object_types.to_vec(),
            public,
            queryable,
            hierarchical,
            // The default is the name, sanitized as any text is.
            query_var: query_var(
                Some(lookup(args, "query_var").unwrap_or(&Value::String(name.into()))),
                name,
            )
            .filter(|_| queryable),
            rewrite_hierarchical: rewrite
                .is_some_and(|rewrite| truthy(rewrite, "hierarchical", false)),
            rewrite: rewrite.map(|rewrite| {
                let ep_mask = given(rewrite, "ep_mask").map_or(0, Value::to_int);
                let feed = truthy(rewrite, "feed", true);
                Permastruct::of(rewrite, slug, ep_mask, feed)
            }),
            label,
            singular,
        }
    }

    /// The rewrite tag's regex: a path of slugs for a hierarchical rewrite.
    pub fn tag_regex(&self) -> &'static str {
        if self.hierarchical && self.rewrite_hierarchical {
            "(.+?)"
        } else {
            "([^/]+)"
        }
    }
}
