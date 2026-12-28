// SPDX-License-Identifier: AGPL-3.0-or-later

//! The descriptions (`OPTIONS`) of the routes of an extension's post types
//! and taxonomies: core's of the like route, with the arguments, properties
//! and links the registration gives and leaves out.

use hyscribe_phpser::{Key, Value};

use crate::Context;
use crate::posts::{Kind, prepare};
use crate::response::{list, text};

/// The properties of a post's schema in the order PHP adds them, those of
/// its taxonomies after.
const PROPERTIES: [&str; 25] = [
    "date",
    "date_gmt",
    "guid",
    "id",
    "link",
    "modified",
    "modified_gmt",
    "slug",
    "status",
    "type",
    "password",
    "permalink_template",
    "generated_slug",
    "class_list",
    "parent",
    "title",
    "content",
    "author",
    "excerpt",
    "featured_media",
    "comment_status",
    "ping_status",
    "menu_order",
    "format",
    "meta",
];

/// The description of the route `regex` of an extension's type or taxonomy,
/// with `%rest_url%` before its links.
pub(crate) fn own(context: &Context, regex: &str) -> Value {
    let (described, base) = match crate::terms::own_like(regex) {
        Some((name, like)) => {
            let mut described = core(like);
            put(&mut described, &["schema", "title"], text(name));
            let taxonomy = ["schema", "properties", "taxonomy", "enum"];
            put(&mut described, &taxonomy, list(vec![text(name)]));
            (described, like)
        }
        None => {
            let history = crate::posts::history_kind(regex);
            let kind = history.or_else(|| crate::posts::own_route(regex).map(|(kind, _)| kind));
            let named = kind.zip(crate::posts::like(regex));
            let described = named
                .map(|(kind, like)| post_type(context, regex, (kind, like, history.is_some())));
            return described.unwrap_or_default();
        }
    };
    self_link(described, base, regex)
}

/// Core's description of the route `regex`.
fn core(regex: &str) -> Value {
    crate::descriptions()
        .get_str(regex)
        .cloned()
        .unwrap_or_default()
}

/// Puts `new` at `path`, where something is.
fn put(value: &mut Value, path: &[&str], new: Value) {
    let mut at = value;
    for name in path {
        let Value::Array(entries) = at else { return };
        let mut entries = entries.iter_mut();
        let Some((_, found)) = entries.find(|(key, _)| key.to_php_string() == name.as_bytes())
        else {
            return;
        };
        at = found;
    }
    *at = new;
}

/// `described` with the link to itself of the route `like` leading to `regex`.
fn self_link(described: Value, like: &str, regex: &str) -> Value {
    let from = format!("%rest_url%{like}");
    replaced(&described, &[(&from, &format!("%rest_url%{regex}"))])
}

/// `value` with `from` in its strings and keys made `to`, for the first pair
/// each has.
fn replaced(value: &Value, pairs: &[(&str, &str)]) -> Value {
    let string = |given: &[u8]| {
        let string = String::from_utf8_lossy(given);
        let pair = pairs.iter().find(|(from, _)| string.contains(from));
        pair.map_or_else(
            || given.to_vec(),
            |(from, to)| string.replace(from, to).into_bytes(),
        )
    };
    match value {
        Value::String(given) => Value::String(string(given)),
        Value::Array(entries) => {
            let entries = entries.iter().map(|(key, value)| {
                let key = match key {
                    Key::String(name) => Key::String(string(name)),
                    Key::Int(i) => Key::Int(*i),
                };
                (key, replaced(value, pairs))
            });
            Value::Array(entries.collect())
        }
        other => other.clone(),
    }
}

/// The description of the route `regex` of an extension's post type `kind`,
/// like core's `like`; `history` for its revisions or autosaves.
fn post_type(context: &Context, regex: &str, (kind, like, history): (Kind, &str, bool)) -> Value {
    let mut described = core(like);
    let title = text(kind.name());
    let title = match history {
        true => text(format!("{}-revision", kind.name())),
        false => title,
    };
    put(&mut described, &["schema", "title"], title);
    // A page's description has what a post's lacks.
    let pages = core(&like.replacen("/posts", "/pages", 1));
    let given = crate::endpoints(regex).unwrap_or_default();
    let listed = described.get_str("endpoints").cloned().unwrap_or_default();
    let endpoints = listed.as_array().unwrap_or_default().iter();
    let endpoints = endpoints.zip(given).enumerate();
    let endpoints = endpoints.map(|(i, ((_, endpoint), given))| {
        let i = i.to_string();
        let args = |of: &Value| of.get_path(&["endpoints", &i, "args"]).cloned();
        let [post, page] = [&described, &pages].map(|of| args(of).unwrap_or_default());
        let mut names: Vec<&str> = Vec::new();
        for arg in &given.args {
            if !names.contains(&arg.name) {
                names.push(arg.name);
            }
        }
        let mut endpoint = endpoint.clone();
        let args = members(context, kind, &names, (&post, &page));
        put(&mut endpoint, &["args"], args);
        endpoint
    });
    // A revision's own arguments are core's, whatever its post.
    let revision = history && like.ends_with("(?P<id>[\\d]+)");
    let endpoints = match revision {
        true => listed.clone(),
        false => list(endpoints.collect()),
    };
    if !history {
        let read = |of: &Value| of.get_path(&["schema", "properties"]).cloned();
        let [post, page] = [&described, &pages].map(|of| read(of).unwrap_or_default());
        let has = |name: &&str| prepare::properties(kind).iter().any(|(own, _)| own == name);
        let taxonomies = kind.taxonomies().iter().map(|(_, base)| *base);
        let names: Vec<&str> = PROPERTIES
            .into_iter()
            .chain(["template"])
            .filter(has)
            .collect();
        let names = [names, taxonomies.collect()].concat();
        let properties = members(context, kind, &names, (&post, &page));
        put(&mut described, &["schema", "properties"], properties);
        let links = links(kind, described.get_path(&["schema", "links"]));
        put(&mut described, &["schema", "links"], links);
    }
    put(&mut described, &["endpoints"], endpoints);
    let base = format!("/wp/v2/{}", kind.base());
    self_link(described, "/wp/v2/posts", &base)
}

/// The arguments or properties `names` of `kind`, as core describes a post's
/// or, where it has none, a page's.
fn members(context: &Context, kind: Kind, names: &[&str], (post, page): (&Value, &Value)) -> Value {
    let described = |name: &str| {
        if let Some(member) = term_member(kind, name) {
            return term_described(member, name, post);
        }
        if name == "meta" {
            return post.get_str("meta").cloned().map(|mut meta| {
                let schemas = prepare::meta_schemas(context, kind);
                put(&mut meta, &["properties"], schemas);
                meta
            });
        }
        // Only a page's list is ordered by `menu_order`.
        let first = match name {
            "orderby" if kind.supports("page-attributes") => page,
            _ => post,
        };
        first.get_str(name).or_else(|| page.get_str(name)).cloned()
    };
    let members = names.iter().filter_map(|name| {
        let key = Key::String(name.as_bytes().to_vec());
        described(name).map(|described| (key, described))
    });
    Value::Array(members.collect())
}

/// The argument or property `name`, of the taxonomy of a [`term_member`], as
/// `post` describes that of core's taxonomy as nested as it is.
fn term_described((taxonomy, base, like): Member, name: &str, post: &Value) -> Option<Value> {
    let from = if like.1 == "category" {
        "category taxonomy"
    } else {
        "post_tag taxonomy"
    };
    let to = format!("{taxonomy} taxonomy");
    let shown = format!("{} taxonomy", like.0);
    let pairs = [
        (from, to.as_str()),
        (shown.as_str(), &format!("{base} taxonomy")),
    ];
    let exclude = if name == base { "" } else { "_exclude" };
    let found = post.get_str(&format!("{}{exclude}", like.0));
    found.map(|found| replaced(found, &pairs))
}

/// Core's description of the route `regex`, `described`, with the taxonomies
/// extensions registered for posts or pages where it is one of theirs.
pub(crate) fn linked(regex: &str, described: Value) -> Value {
    let base = regex.trim_start_matches("/wp/v2/").split('/').next();
    let mut kinds = [Kind::Post, Kind::Page].into_iter();
    let kind = kinds.find(|kind| base == Some(kind.base()) && !kind.own_taxonomies().is_empty());
    let Some(kind) = kind else {
        return described;
    };
    let mut described = described;
    let own = kind.own_taxonomies().iter().map(|(_, base)| *base);
    let posts = core("/wp/v2/posts");
    let args = |i: &str| posts.get_path(&["endpoints", i, "args"]).cloned();
    let (listed, saved) = (args("0").unwrap_or_default(), args("1").unwrap_or_default());
    let member = |name: &str, of: &Value| {
        let described = of.get_str(name).cloned();
        let described = described.or_else(|| {
            term_member(kind, name).and_then(|member| term_described(member, name, of))
        });
        described.map(|described| (Key::String(name.as_bytes().to_vec()), described))
    };
    let filters: Vec<_> = kind
        .taxonomies()
        .first()
        .filter(|(_, base)| own.clone().any(|own| own == *base))
        .and_then(|_| member("tax_relation", &listed))
        .into_iter()
        .chain(own.clone().flat_map(|base| {
            let exclude = format!("{base}_exclude");
            let members = [member(base, &listed), member(&exclude, &listed)];
            members.into_iter().flatten()
        }))
        .collect();
    let values: Vec<_> = own.filter_map(|base| member(base, &saved)).collect();
    let endpoints = described.get_str("endpoints").and_then(Value::as_array);
    let last = endpoints.map_or(0, <[_]>::len);
    for i in 0..last {
        let path = ["endpoints", &i.to_string(), "args"];
        let Some(Value::Array(mut args)) = described.get_path(&path).cloned() else {
            continue;
        };
        let has = |name: &str| {
            args.iter()
                .any(|(key, _)| key.to_php_string() == name.as_bytes())
        };
        let (own, after) = match (has("search"), has("template")) {
            (true, _) => (&filters, "tags_exclude"),
            (_, true) => (&values, "tags"),
            _ => continue,
        };
        let after = args
            .iter()
            .position(|(key, _)| key.to_php_string() == after.as_bytes());
        let at = after.map_or(args.len(), |after| after + 1);
        args.splice(at..at, own.iter().cloned());
        put(&mut described, &path, Value::Array(args));
    }
    let schema = &["schema", "properties"];
    let properties = described.get_path(schema).and_then(Value::as_array);
    let links = described
        .get_path(&["schema", "links"])
        .and_then(Value::as_array);
    if let (Some(properties), Some(links)) = (properties, links) {
        let saved = posts.get_path(schema).cloned().unwrap_or_default();
        let own = kind.own_taxonomies().iter();
        let own = own.filter_map(|(_, base)| member(base, &saved));
        let properties = properties.iter().cloned().chain(own).collect();
        let core = posts.get_path(&["schema", "links"]);
        let items = format!("/wp/v2/{}/", kind.base());
        let own = term_links(kind.own_taxonomies(), core).into_iter();
        let own = own.map(|link| replaced(&link, &[("/wp/v2/posts/", &items)]));
        let links = links
            .iter()
            .map(|(_, link)| link.clone())
            .chain(own)
            .collect();
        put(&mut described, schema, Value::Array(properties));
        put(&mut described, &["schema", "links"], list(links));
    }
    described
}

/// A taxonomy, its REST base, and the base and name of core's taxonomy as
/// nested as it is.
type Member = (&'static str, &'static str, (&'static str, &'static str));

/// The taxonomy an argument or property `name` of `kind` is of.
fn term_member(kind: Kind, name: &str) -> Option<Member> {
    let named = name.strip_suffix("_exclude").unwrap_or(name);
    let mut taxonomies = kind.taxonomies().iter();
    let (taxonomy, base) = taxonomies.find(|(_, base)| *base == name || *base == named)?;
    let like = match crate::terms::hierarchical(taxonomy) {
        true => ("categories", "category"),
        false => ("tags", "post_tag"),
    };
    Some((taxonomy, base, like))
}

/// The target link of the action `name` among `core`'s, a post's.
fn action(core: Option<&Value>, name: &str) -> Option<Value> {
    let rel = format!("https://api.w.org/action-{name}");
    let mut links = core.and_then(Value::as_array).unwrap_or_default().iter();
    let found = links.find(|(_, link)| link.get_str("rel") == Some(&text(rel.as_str())));
    found.map(|(_, link)| link.clone())
}

/// The target links of `taxonomies`, from those of core's tags.
fn term_links(taxonomies: &[(&str, &str)], core: Option<&Value>) -> Vec<Value> {
    let links = taxonomies.iter().flat_map(|(taxonomy, base)| {
        let links = ["assign-tags", "create-tags"].into_iter();
        links
            .filter_map(|name| action(core, name))
            .map(move |link| {
                let named = format!("{taxonomy} taxonomy");
                replaced(&link, &[("post_tag taxonomy", &named), ("tags", base)])
            })
    });
    links.collect()
}

/// The target links of a post's schema that `kind` has: without sticking,
/// with its author's where it has one, and its taxonomies' own.
fn links(kind: Kind, core: Option<&Value>) -> Value {
    let mut names = vec!["publish", "unfiltered-html"];
    if kind.supports("author") {
        names.push("assign-author");
    }
    names.push("trash");
    let own = names.into_iter().filter_map(|name| action(core, name));
    list(own.chain(term_links(kind.taxonomies(), core)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(items: Vec<(&str, Value)>) -> Value {
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        Value::Array(items.into_iter().map(|(n, v)| (key(n), v)).collect())
    }

    /// A path is followed to its end, and a name or a level that is not
    /// there leaves the value as it is.
    #[test]
    fn put_replaces_only_what_is_there() {
        let schema = || map(vec![("a", map(vec![("b", text("old"))]))]);
        let mut value = schema();
        put(&mut value, &["a", "b"], text("new"));
        assert_eq!(value, map(vec![("a", map(vec![("b", text("new"))]))]));
        for path in [&["x"][..], &["a", "x"], &["a", "b", "c"]] {
            let mut value = schema();
            put(&mut value, path, text("new"));
            assert_eq!(value, schema(), "{path:?}");
        }
        let mut scalar = text("old");
        put(&mut scalar, &["a"], text("new"));
        assert_eq!(scalar, text("old"));
        put(&mut scalar, &[], text("new"));
        assert_eq!(scalar, text("new"));
    }
}
