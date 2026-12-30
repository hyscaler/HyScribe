// SPDX-License-Identifier: AGPL-3.0-or-later

//! `new WP_Query( $args )` for an extension (ADR 0022): the query variables
//! served, read as `WP_Query::get_posts()` reads them for a list, a search
//! of the post types named or a single post by `p`, and of the archives
//! those of a category or a tag by ID, the lists of IDs, slugs and terms
//! (`post__in` and the rest), a `tax_query` and a `date_query`. Every value is bound, and each list is bounded. A
//! query naming any other variable, or one these cannot answer as PHP does,
//! is not served.

use hyscribe_ext::OwnStatus;
use hyscribe_model::{Clause, Group, OrderBy, PostQuery, StatusFilter, TermFilter};
use hyscribe_phpser::{
    Key, Value, absint, is_empty_string, lookup, php_trim, stripslashes, urldecode,
};
use hyscribe_render::date::Zone;
use hyscribe_render::{order_by, order_by_named, search_count, search_terms};

mod dates;
mod meta;
pub(super) mod terms;

pub(super) use meta::{Asked as Meta, asked as meta, of_users as user_meta};

/// The query variables served.
const SERVED: [&str; 52] = [
    "post_type",
    "post_status",
    "posts_per_page",
    "nopaging",
    "offset",
    "paged",
    "orderby",
    "order",
    "title",
    "meta_query",
    "meta_key",
    "meta_value",
    "meta_compare",
    "meta_type",
    "meta_compare_key",
    "meta_type_key",
    "no_found_rows",
    "ignore_sticky_posts",
    "has_password",
    "cat",
    "tag_id",
    "post__in",
    "post__not_in",
    "post_parent",
    "post_parent__in",
    "post_parent__not_in",
    "author__in",
    "author__not_in",
    "post_name__in",
    "post_mime_type",
    "category__in",
    "category__not_in",
    "tag__in",
    "tag__not_in",
    "tax_query",
    "p",
    "s",
    "date_query",
    "author",
    "category_name",
    "tag",
    "tag_slug__in",
    "tag_slug__and",
    "category__and",
    "tag__and",
    "showposts",
    // What `WP_Query` caches or filters, which changes no answer here.
    "cache_results",
    "update_post_meta_cache",
    "update_post_term_cache",
    "update_menu_item_cache",
    "lazy_load_term_meta",
    "suppress_filters",
];

/// The most term clauses a query holds, `cat`, `tag_id`, the category and tag
/// lists and the clauses of a `tax_query` together: each is a subquery over
/// the term tables, so the work of a query grows with their number.
pub(super) const MAX_TERM_CLAUSES: usize = 8;

/// The most terms all the clauses hold together, children of a hierarchical
/// taxonomy's terms included: each is a value of the statement.
pub(super) const MAX_TERMS: usize = 256;

/// The statuses core registers, `get_post_stati()`.
const STATUSES: [&str; 12] = [
    "publish",
    "future",
    "draft",
    "pending",
    "private",
    "trash",
    "auto-draft",
    "inherit",
    "request-pending",
    "request-confirmed",
    "request-failed",
    "request-completed",
];

/// The statuses `exclude_from_search`, which `any` leaves out.
const UNSEARCHED: [&str; 2] = ["trash", "auto-draft"];

/// Who asks: in the admin or not, the user, whether they may read others'
/// private posts and private pages, and the statuses extensions registered.
pub(super) struct Asker {
    pub(super) admin: bool,
    pub(super) user: u64,
    pub(super) private_posts: bool,
    pub(super) private_pages: bool,
    pub(super) statuses: Vec<OwnStatus>,
}

/// A query as asked: what it selects, its page size unless `nopaging`, and
/// whether it counts `found_posts`.
#[derive(Debug, PartialEq)]
pub(super) struct Asked {
    pub(super) query: PostQuery,
    pub(super) per_page: Option<u32>,
    pub(super) counted: bool,
    /// The `tax_query`, its terms not looked up yet.
    pub(super) tax: Option<Group<terms::Asked>>,
}

/// The query `args` asks for, the site's `posts_per_page`, `sticky_posts`
/// and `category_children` options as stored and its `start_of_week`;
/// `None` when it is not served.
pub(super) fn wp_query(
    args: &Value,
    asker: &Asker,
    (per_page, sticky, hierarchy, start_of_week): (&[u8], &Value, &Value, i64),
    site: (Zone, i64),
    registered: terms::Registered<'_>,
) -> Option<Asked> {
    let entries = args.as_array().unwrap_or_default();
    let served = |(key, _): &(Key, Value)| matches!(key, Key::String(key) if SERVED.iter().any(|s| s.as_bytes() == key));
    if !entries.iter().all(served) {
        return None;
    }
    let get = |name| lookup(entries, name);
    let truthy = |name| get(name).is_some_and(|value| !value.is_empty());
    let single = single_post(entries)?;
    let post_types = post_types(get("post_type"));
    // `any` is for the extension to name, and an attachment's status is its
    // parent's, which a single post is read by.
    if post_types.iter().any(|name| name == "any")
        || single.is_some() && post_types.iter().any(|name| name == "attachment")
    {
        return None;
    }
    let mut query = PostQuery {
        post_types: post_types.clone(),
        ..PostQuery::default()
    };
    match get("post_status").filter(|status| !status.is_empty()) {
        Some(status) => {
            let asked = asked_statuses(status)?;
            // A single post of `any` status that a visitor may not read is
            // dropped after it is counted.
            if single.is_some() && asked.iter().any(|status| status == "any") {
                return None;
            }
            explicit_statuses(&mut query, &asked, &asker.statuses);
        }
        // A single post is read by the user's capability for it, a draft
        // by whoever may edit it, which a list does not do.
        None if single.is_some() && asker.user != 0 => return None,
        None => query.statuses = default_statuses(&post_types, asker)?,
    }
    // `showposts`, the older name, goes first.
    let shown = match get("showposts").filter(|shown| !shown.is_empty()) {
        Some(Value::Array(_)) => return None,
        shown => shown.map(|shown| Value::Int(shown.to_int())),
    };
    let asked_page = shown.as_ref().or(get("posts_per_page"));
    let per_page = hyscribe_admin::media::posts_per_page(asked_page, per_page)?;
    // A single post is not paged.
    let nopaging = single.is_some()
        || match get("nopaging") {
            Some(Value::Null) | None => per_page == -1,
            Some(nopaging) => !nopaging.is_empty(),
        };
    let mut page = 1;
    let per_page = if nopaging {
        query.limit = u32::MAX;
        None
    } else {
        let limit = u32::try_from(per_page).ok()?;
        page = get("paged").map_or(0, absint).max(1);
        let offset = match get("offset").filter(|offset| offset.is_numeric()) {
            Some(offset) => absint(offset),
            None => (page - 1).checked_mul(limit.into())?,
        };
        (query.limit, query.offset) = (limit, u32::try_from(offset).ok()?);
        Some(limit)
    };
    if let Some(title) =
        get("title").filter(|title| !matches!(title, Value::Array(_) | Value::Null))
    {
        let title = stripslashes(php_trim(&title.to_php_string()));
        query.title = (!title.is_empty()).then(|| String::from_utf8_lossy(&title).into_owned());
    }
    // `isset()`: a null `has_password` asks for neither.
    let has_password = get("has_password").filter(|has| **has != Value::Null);
    query.has_password = has_password.map(|has| !has.is_empty());
    let meta = meta(|name| lookup(entries, name))?;
    let authors = authors(get("author"));
    lists(&mut query, entries, &authors)?;
    query.order = order(get("orderby"), get("order"), &query, meta.as_ref())?;
    query.meta = meta.map(|meta| meta.query);
    let searching = search(&mut query, entries, asker.user != 0)?;
    if searching {
        relevance(&mut query, get("orderby"))?;
    }
    query.dates = dates::date_query(get("date_query"), start_of_week, site)?;
    if let Some(id) = single {
        query.include = Some(vec![id]);
    }
    query.terms = archive(get("cat"), get("tag_id"), hierarchy)?;
    query.terms.extend(term_lists(entries)?);
    let mut tax = terms::tax_query(get("tax_query"), registered)?;
    // `parse_tax_query()` puts the clauses of the other variables beside
    // those of a `tax_query`, under its `relation`.
    if let Some(tax) = tax.as_mut().filter(|tax| tax.any) {
        let listed = std::mem::take(&mut query.terms).into_iter();
        let listed = listed.map(|filter| Clause::One(terms::Asked::listed(filter)));
        tax.clauses.extend(listed);
    }
    let named = terms::named(entries)?;
    if !named.is_empty() {
        let tax = tax.get_or_insert_with(|| Group {
            any: false,
            clauses: Vec::new(),
        });
        tax.clauses.extend(named.into_iter().map(Clause::One));
    }
    let held: usize = query.terms.iter().map(|filter| filter.terms.len()).sum();
    let clauses = query.terms.len() + tax.as_ref().map_or(0, terms::count);
    if clauses > MAX_TERM_CLAUSES || held > MAX_TERMS {
        return None;
    }
    let mut top = tax.iter().flat_map(|tax| &tax.clauses);
    let archives: Vec<bool> = std::iter::from_fn(|| top.next().map(archive_of))
        .flatten()
        .collect();
    // An archive of a taxonomy reads every type the taxonomy is of.
    if archives.contains(&true) && get("post_type").is_none_or(Value::is_empty) {
        return None;
    }
    // An author, a category, a tag or another term of its own (`IN`) makes the query an
    // archive, never `is_home`; one that leaves terms out (`NOT IN`) does
    // not.
    let stuck = !asker.admin
        && single.is_none()
        && !searching
        && page <= 1
        && !truthy("ignore_sticky_posts")
        && archives.is_empty()
        && authors.is_empty()
        && query.terms.iter().all(|filter| filter.exclude);
    let stickies = sticky.as_array().unwrap_or_default();
    if stuck && !stickies.is_empty() {
        // `is_home`: an extension's post type with an archive would make it an archive.
        let core = |name: &String| ["post", "page", "attachment"].contains(&name.as_str());
        if matches!(get("post_type"), Some(Value::String(_))) && !post_types.iter().all(core) {
            return None;
        }
        let ids = stickies.iter().map(|(_, id)| match id {
            Value::Int(id) => u64::try_from(*id).ok(),
            _ => None,
        });
        query.sticky = ids.collect::<Option<_>>()?;
    }
    Some(Asked {
        query,
        per_page,
        counted: !truthy("no_found_rows"),
        tax,
    })
}

/// What the filtered `args` of the link dialog's query ask for, of the user
/// `user`, with the site's `category_children` and `start_of_week` options
/// as stored; `None` when it is not served, a `tax_query` among it.
pub(crate) fn link_query(
    args: &Value,
    user: u64,
    (children, start_of_week): &(Vec<u8>, Vec<u8>),
    site: (Zone, i64),
) -> Option<PostQuery> {
    let mut entries = args.as_array()?.to_vec();
    let named = |key: &Key, name: &str| *key == Key::String(name.into());
    let unused = [
        "suppress_filters",
        "update_post_term_cache",
        "update_post_meta_cache",
    ];
    entries.retain(|(key, _)| !unused.iter().any(|name| named(key, name)));
    for (key, value) in &mut entries {
        if named(key, "tax_query") {
            return None;
        }
        if named(key, "author") {
            let id = value.to_int();
            let list = if id.is_negative() {
                "author__not_in"
            } else {
                "author__in"
            };
            *key = Key::String(list.into());
            let ids = Some(id.saturating_abs()).filter(|id| *id != 0);
            let ids = ids.map(|id| (Key::Int(0), Value::Int(id)));
            *value = Value::Array(ids.into_iter().collect());
        }
    }
    let asker = Asker {
        admin: true,
        user,
        private_posts: false,
        private_pages: false,
        // The dialog lists published posts, whatever status is asked for.
        statuses: Vec::new(),
    };
    let children = match hyscribe_phpser::maybe_unserialize(children) {
        hyscribe_phpser::Maybe::Value(children) => children,
        _ => Value::Null,
    };
    let week = Value::String(start_of_week.clone()).to_int();
    let options = (&b"10"[..], &Value::Null, &children, week);
    let asked = wp_query(&Value::Array(entries), &asker, options, site, &|_| None)?;
    Some(asked.query)
}

/// The arguments of a REST collection's query as `rest_{$post_type}_query`
/// left them.
pub(crate) struct Listed<'a> {
    /// Every argument.
    pub(crate) args: &'a [(Key, Value)],
    /// The names of those changed.
    pub(crate) changed: &'a [&'a str],
    /// The `sticky_posts` option.
    pub(crate) sticky: Vec<u64>,
    pub(crate) start_of_week: i64,
    /// The site's time zone and the request's clock.
    pub(crate) site: (Zone, i64),
}

/// Puts what `listed` changed on the collection's `query`, the order again
/// from its arguments, and answers its `tax_query` if that changed; none
/// for an argument that is not served.
pub(crate) fn change_listed(
    query: &mut PostQuery,
    listed: &Listed<'_>,
    registered: terms::Registered<'_>,
) -> Option<Option<Group<terms::Asked>>> {
    let get = |name: &str| lookup(listed.args, name);
    let mut tax = None;
    let meta = meta(|name| lookup(listed.args, name))?;
    for name in listed.changed {
        let value = get(name);
        match *name {
            "post__in" => {
                query.include = Some(id_list(value)?).filter(|ids| !ids.is_empty());
            }
            "post__not_in" => query.exclude = id_list(value)?,
            "post_parent__in" => query.parents = id_list(value)?,
            "post_parent__not_in" => query.excluded_parents = id_list(value)?,
            "author__in" => query.authors = id_list(value)?,
            "author__not_in" => query.excluded_authors = id_list(value)?,
            "post_name__in" => query.names = names(value)?,
            "menu_order" => {
                query.menu_order = value.filter(|n| n.is_numeric()).map(Value::to_int);
            }
            "date_query" => {
                query.dates = dates::date_query(value, listed.start_of_week, listed.site)?
            }
            "tax_query" => {
                tax = terms::tax_query(value, registered)?;
                query.terms.clear();
                query.formats = None;
                query.tax = None;
            }
            "posts_per_page" => {
                let asked = value.filter(|n| n.is_numeric())?.to_int();
                query.limit = u32::try_from(asked)
                    .ok()
                    .filter(|n| (1..=100).contains(n))?;
            }
            "ignore_sticky_posts"
            | "paged"
            | "offset"
            | "order"
            | "orderby"
            | "meta_query"
            | "meta_key"
            | "meta_value"
            | "meta_compare"
            | "meta_type"
            | "meta_compare_key"
            | "meta_type_key" => {}
            _ => return None,
        }
    }
    // `WP_Query` reads these only without the lists that say which it finds.
    if query.include.is_some() {
        query.exclude.clear();
    }
    if !query.parents.is_empty() {
        query.excluded_parents.clear();
    }
    let page = get("paged").map_or(1, absint).max(1);
    let offset = match get("offset").filter(|offset| offset.is_numeric()) {
        Some(offset) => absint(offset),
        None => (page - 1).saturating_mul(query.limit.into()),
    };
    query.offset = u32::try_from(offset).unwrap_or(u32::MAX);
    let post = query.post_types == ["post"];
    let ignored = get("ignore_sticky_posts").is_none_or(|ignore| !ignore.is_empty());
    let home = post && !ignored && page == 1 && query.search.is_empty();
    query.sticky = if home {
        listed.sticky.clone()
    } else {
        Vec::new()
    };
    let by = get("orderby").map(|by| match by.as_bytes() {
        Some(b"id") => Value::String(b"ID".to_vec()),
        Some(b"include") => Value::String(b"post__in".to_vec()),
        Some(b"slug") => Value::String(b"post_name".to_vec()),
        Some(b"include_slugs") => Value::String(b"post_name__in".to_vec()),
        _ => by.clone(),
    });
    query.order = order(by.as_ref(), get("order"), query, meta.as_ref())?;
    if !query.search.is_empty() {
        relevance(query, by.as_ref())?;
    }
    query.meta = meta.map(|meta| meta.query);
    Some(tax)
}

/// [`terms::Asked::archive`] of a clause at the top of a `tax_query`; a
/// nested query makes no archive.
fn archive_of(clause: &Clause<terms::Asked>) -> Option<bool> {
    match clause {
        Clause::One(asked) => asked.archive(),
        Clause::Group(_) => None,
    }
}

/// `p`, the post a query is for, none for no post: a number above 0 makes the
/// query a single post's, which pages, sticks and takes terms no longer. Of
/// the variables that act differently for it, only those that nothing else
/// asks for are served with it.
fn single_post(entries: &[(Key, Value)]) -> Option<Option<u64>> {
    let get = |name| lookup(entries, name).filter(|value| **value != Value::Null);
    // `is_scalar()`, and not below 0.
    let id = get("p").filter(|p| !matches!(p, Value::Array(_)));
    let id = id.map_or(0, Value::to_int);
    let Some(id) = u64::try_from(id).ok().filter(|&id| id != 0) else {
        return Some(None);
    };
    const ALONE: [&str; 20] = [
        "s",
        "date_query",
        "cat",
        "tag_id",
        "category__in",
        "category__not_in",
        "tag__in",
        "tag__not_in",
        "tax_query",
        "post__in",
        "post__not_in",
        "offset",
        "paged",
        "author",
        "category_name",
        "tag",
        "tag_slug__in",
        "tag_slug__and",
        "category__and",
        "tag__and",
    ];
    ALONE
        .iter()
        .all(|name| get(name).is_none())
        .then_some(Some(id))
}

/// `s` as `parse_search()` reads it, which `search()` is for: the search
/// terms, the whole search for the relevance order and the word count;
/// whether the query is a search. A search with no `post_type` reads every
/// type, which the call names (`calls::query`), so here it is not served; a
/// value that is no scalar or is over 1600 bytes is an empty search, as
/// `parse_query()` makes it.
fn search(query: &mut PostQuery, entries: &[(Key, Value)], logged_in: bool) -> Option<bool> {
    let Some(asked) = lookup(entries, "s").filter(|asked| **asked != Value::Null) else {
        return Some(false);
    };
    if lookup(entries, "post_type").is_none_or(|kind| *kind == Value::Null) {
        return None;
    }
    let text = match asked {
        Value::Array(_) => Vec::new(),
        asked => asked.to_php_string(),
    };
    if text.is_empty() || text.len() > SEARCH_BYTES {
        return Some(true);
    }
    let text = String::from_utf8(stripslashes(&text)).ok()?;
    query.search = search_terms(&text);
    query.sentence = text.replace(['\r', '\n'], "");
    query.search_count = search_count(&text);
    query.logged_in = logged_in;
    Some(true)
}

/// The longest search `parse_query()` keeps.
const SEARCH_BYTES: usize = 1600;

/// The relevance order of a search: first, when `orderby` is empty and a
/// term is not left out, or is `relevance`, which with every term left out
/// makes `WP_Query` write an order that is not SQL. A search that is empty
/// or `0` is not ranked.
pub(super) fn relevance(query: &mut PostQuery, by: Option<&Value>) -> Option<()> {
    if is_empty_string(query.sentence.as_bytes()) {
        return Some(());
    }
    let titled = query.search.iter().any(|term| !term.starts_with('-'));
    let named = matches!(by, Some(Value::String(by)) if urldecode(by) == b"relevance");
    if named && !titled {
        return None;
    }
    if named || titled && by.is_none_or(Value::is_empty) {
        query.order.insert(0, (OrderBy::Relevance, false));
    }
    Some(())
}

/// A list a query variable takes: none for no value or an empty one, the IDs
/// `absint()`ed, in the order given, each once; `None` for a scalar, which
/// PHP's `array_map()` refuses, and for a list past the bound.
fn id_list(value: Option<&Value>) -> Option<Vec<u64>> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Some(Vec::new());
    };
    let Value::Array(entries) = value else {
        return None;
    };
    if entries.len() > hyscribe_ext::MAX_QUERY_LIST {
        return None;
    }
    let mut ids: Vec<u64> = Vec::new();
    for id in entries.iter().map(|(_, id)| absint(id)) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Some(ids)
}

/// The lists of IDs, slugs and mime types `WP_Query::get_posts()` turns into
/// the post, parent, author, name and mime type conditions, in its order of
/// precedence: `post__in` over `post__not_in`, `post_parent` over its lists,
/// `author__not_in` over `author__in`. Naming both `post__in` and
/// `post__not_in` is not served, as PHP drops the second from the condition
/// but not from the sticky posts.
fn lists(query: &mut PostQuery, entries: &[(Key, Value)], authors: &[i64]) -> Option<()> {
    let get = |name| lookup(entries, name);
    let included = id_list(get("post__in"))?;
    let excluded = id_list(get("post__not_in"))?;
    match (included.is_empty(), excluded.is_empty()) {
        (false, false) => return None,
        (false, true) => query.include = Some(included),
        (true, _) => query.exclude = excluded,
    }
    let parent = get("post_parent").filter(|parent| parent.is_numeric());
    let parent_in = id_list(get("post_parent__in"))?;
    let parent_out = id_list(get("post_parent__not_in"))?;
    match (parent, parent_in.is_empty()) {
        // `%d` of a negative number is a parent no post has.
        (Some(parent), _) => query.parents = vec![u64::try_from(parent.to_int()).ok()?],
        (None, false) => query.parents = parent_in,
        (None, true) => query.excluded_parents = parent_out,
    }
    let mut author_out = id_list(get("author__not_in"))?;
    let mut author_in = id_list(get("author__in"))?;
    for author in authors {
        let list = match author > &0 {
            true => &mut author_in,
            false => &mut author_out,
        };
        list.push(author.unsigned_abs());
    }
    match author_out.is_empty() {
        false => query.excluded_authors = author_out,
        true => query.authors = author_in,
    }
    query.names = names(get("post_name__in"))?;
    query.mime_types = mime_types(get("post_mime_type"))?;
    Some(())
}

/// `author`: IDs between commas, one below 1 to leave out; none for `0`.
fn authors(asked: Option<&Value>) -> Vec<i64> {
    let Some(asked) = asked.filter(|asked| !matches!(asked, Value::Array(_))) else {
        return Vec::new();
    };
    let kept = Value::String(id_text(asked));
    if kept.is_empty() || kept.is_numeric() && kept.to_int() == 0 {
        return Vec::new();
    }
    let kept = kept.to_php_string();
    let parts = kept.split(|&b| b == b',');
    parts
        .map(|id| Value::String(id.to_vec()).to_int())
        .collect()
}

/// `preg_replace( '|[^0-9,-]|', '', $ids )`.
fn id_text(ids: &Value) -> Vec<u8> {
    let mut text = ids.to_php_string();
    text.retain(|b| b.is_ascii_digit() || matches!(b, b',' | b'-'));
    text
}

/// `post_name__in`: each slug as `sanitize_title_for_query()` leaves it, in
/// the order given, each once; none for an empty list, `None` for a value
/// that is not a list of strings or is past the bound.
fn names(value: Option<&Value>) -> Option<Vec<String>> {
    let Some(value) = value.filter(|value| !value.is_empty()) else {
        return Some(Vec::new());
    };
    let Value::Array(entries) = value else {
        return None;
    };
    if entries.len() > hyscribe_ext::MAX_QUERY_LIST {
        return None;
    }
    let mut names: Vec<String> = Vec::new();
    for (_, name) in entries {
        let Value::String(name) = name else {
            return None;
        };
        // A slug is ASCII, whatever it was made of.
        let name = hyscribe_render::formatting::sanitize_title_for_query(name);
        let name = String::from_utf8_lossy(&name).into_owned();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Some(names)
}

/// `post_mime_type` of a single lowercase type, `image`, `image/*` or
/// `image/png`, as `wp_post_mime_type_where()` reads it: a type alone and a
/// wildcard match every subtype. Other forms (a list, a comma separated
/// string, a negation, `all`) are not served.
fn mime_types(value: Option<&Value>) -> Option<Vec<String>> {
    let Some(value) = value.filter(|value| !value.is_empty() || value.as_bytes() == Some(b"0"))
    else {
        return Some(Vec::new());
    };
    let text = String::from_utf8(value.as_bytes()?.to_vec()).ok()?;
    let name = |part: &str| {
        !part.is_empty()
            && part
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'+' | b'_' | b'-'))
    };
    let (kind, subtype) = match text.split_once('/') {
        Some((kind, subtype)) => (kind, Some(subtype)),
        None => (text.as_str(), None),
    };
    if !name(kind) || kind == "all" {
        return None;
    }
    match subtype {
        None | Some("*") => Some(vec![format!("{kind}/%")]),
        Some(subtype) if name(subtype) => Some(vec![text]),
        Some(_) => None,
    }
}

/// `category__in`, `category__not_in`, `tag__in` and `tag__not_in`, which
/// `parse_tax_query()` makes clauses of term IDs, a category's without its
/// children. A zero or an empty list of terms is not served.
fn term_lists(entries: &[(Key, Value)]) -> Option<Vec<TermFilter>> {
    let get = |name| lookup(entries, name);
    let mut clauses = Vec::new();
    for (name, taxonomy, exclude) in [
        ("category__in", "category", false),
        ("category__not_in", "category", true),
        ("tag__in", "post_tag", false),
        ("tag__not_in", "post_tag", true),
    ] {
        let terms = id_list(get(name))?;
        if terms.contains(&0) {
            return None;
        }
        if !terms.is_empty() {
            let taxonomy = taxonomy.into();
            clauses.push(TermFilter {
                taxonomy,
                terms,
                exclude,
            });
        }
    }
    Some(clauses)
}

/// `parse_tax_query()`'s clauses of `cat`, its categories by ID with their
/// children, those below 0 left out, and `tag_id`, `absint()`ed; an array of
/// tags is not served.
fn archive(cat: Option<&Value>, tag: Option<&Value>, hierarchy: &Value) -> Option<Vec<TermFilter>> {
    let filter = |taxonomy: &str, terms, exclude| TermFilter {
        taxonomy: taxonomy.into(),
        terms,
        exclude,
    };
    let cats = match cat {
        Some(Value::Array(cats)) if cats.len() > hyscribe_ext::MAX_QUERY_LIST => return None,
        Some(Value::Array(cats)) => cats.iter().map(|(_, cat)| id_text(cat)).collect(),
        cat => vec![cat.map(id_text).unwrap_or_default()],
    };
    let ids = cats.iter().flat_map(|ids| ids.split(|&b| b == b','));
    let ids = ids.map(|id| Value::String(id.to_vec()).to_int());
    let (out, within): (Vec<i64>, Vec<i64>) =
        ids.filter(|&id| id != 0).partition(|id| id.is_negative());
    let mut clauses = Vec::new();
    for (ids, exclude) in [(within, false), (out, true)] {
        if !ids.is_empty() {
            let ids = ids.into_iter().map(i64::unsigned_abs).collect();
            let ids = crate::query::with_children(hierarchy, ids);
            clauses.push(filter("category", ids, exclude));
        }
    }
    match tag {
        Some(Value::Array(_)) => return None,
        tag => match tag.map_or(0, absint) {
            0 => {}
            id => clauses.push(filter("post_tag", vec![id], false)),
        },
    }
    Some(clauses)
}

/// The post types a query reads: `post` for none.
pub(super) fn post_types(asked: Option<&Value>) -> Vec<String> {
    let mut types: Vec<String> = match asked.filter(|asked| !asked.is_empty()) {
        Some(Value::Array(types)) => types
            .iter()
            .filter_map(|(_, name)| name.as_bytes())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect(),
        Some(name) => vec![String::from_utf8_lossy(&name.to_php_string()).into_owned()],
        None => vec!["post".into()],
    };
    types.sort();
    types
}

/// `post_status` as `parse_query()` cleans it: a list of keys, or a comma
/// separated string of the characters it keeps.
pub(super) fn asked_statuses(status: &Value) -> Option<Vec<String>> {
    match status {
        Value::Array(statuses) => statuses
            .iter()
            .map(|(_, status)| status.as_bytes().map(hyscribe_kses::sanitize_key))
            .collect(),
        Value::String(status) => {
            let kept = status
                .iter()
                .filter(|&&b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b',' | b'-'));
            let kept: String = kept.map(|&b| char::from(b)).collect();
            Some(kept.split(',').map(String::from).collect())
        }
        _ => None,
    }
}

/// The statuses asked for: with `any`, every one but those left out of
/// searches that are not asked for too; else those registered, or any
/// status when none of them is.
fn explicit_statuses(query: &mut PostQuery, asked: &[String], own: &[OwnStatus]) {
    let asked_for = |status: &&str| asked.iter().any(|a| a == status);
    if asked_for(&"any") {
        let own = own.iter().filter(|status| !status.searched);
        let out = UNSEARCHED
            .into_iter()
            .chain(own.map(|status| &*status.name));
        let out = out.filter(|status| !asked_for(status));
        query.statuses_out = Some(out.map(String::from).collect());
        return;
    }
    let own = own.iter().map(|status| &*status.name);
    let registered = STATUSES.into_iter().chain(own).filter(asked_for);
    let registered: Vec<StatusFilter> = registered
        .map(|status| StatusFilter {
            status: status.into(),
            author: None,
            post_type: None,
        })
        .collect();
    if registered.is_empty() {
        query.statuses_out = Some(Vec::new());
    } else {
        query.statuses = registered;
    }
}

/// The statuses a query without `post_status` reads, for each post type:
/// published, in the admin those it lists under All, and for a user the
/// private ones they may read; `None` for a user and a post type core does
/// not register, whose capability is the extension's.
fn default_statuses(post_types: &[String], asker: &Asker) -> Option<Vec<StatusFilter>> {
    let mut statuses = Vec::new();
    for post_type in post_types {
        let mut of_type = vec!["publish"];
        if asker.admin {
            of_type.extend(["future", "draft", "pending"]);
        }
        let filter = |status: &str, author| StatusFilter {
            status: status.into(),
            author,
            post_type: Some(post_type.clone()),
        };
        statuses.extend(of_type.into_iter().map(|status| filter(status, None)));
        if asker.user != 0 {
            let others = match post_type.as_str() {
                "post" | "attachment" => asker.private_posts,
                "page" => asker.private_pages,
                _ => return None,
            };
            statuses.push(filter("private", (!others).then_some(asker.user)));
        }
    }
    Some(statuses)
}

/// Whether `by` leaves the database's order: `none`, `false` or an empty
/// list.
pub(super) fn unordered(by: &Value) -> bool {
    matches!(by, Value::Bool(false) | Value::Array(_)) && by.is_empty()
        || by.as_bytes() == Some(b"none")
}

/// The order: `none`, `false` or an empty list, which leave the database's,
/// are not served, nor a key of a meta query that does not sort every post.
/// A key no one knows is passed over, as in PHP.
pub(super) fn order(
    by: Option<&Value>,
    order: Option<&Value>,
    query: &PostQuery,
    meta: Option<&meta::Asked>,
) -> Option<Vec<(OrderBy, bool)>> {
    let ascending =
        matches!(order, Some(Value::String(order)) if order.eq_ignore_ascii_case(b"asc"));
    let by = by.cloned().unwrap_or(Value::Null);
    if unordered(&by) {
        return None;
    }
    let Some(meta) = meta else {
        return Some(order_by(&by, ascending, query));
    };
    let keys: Vec<Vec<u8>> = match &by {
        Value::Array(keys) => {
            let key = |(key, _): &(Key, Value)| urldecode(&key.to_php_string());
            keys.iter().map(key).collect()
        }
        by => {
            let by = urldecode(&by.to_php_string());
            by.split(|&b| b == b' ').map(<[u8]>::to_vec).collect()
        }
    };
    if keys.iter().any(|key| meta.order(key).is_none()) {
        return None;
    }
    let named = |key: &[u8]| meta.order(key).flatten();
    Some(order_by_named(&by, ascending, query, &named))
}

#[cfg(test)]
mod tests;
