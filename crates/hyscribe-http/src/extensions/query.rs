// SPDX-License-Identifier: AGPL-3.0-or-later

//! `new WP_Query( $args )` for an extension (ADR 0022): the query variables
//! served, read as `WP_Query::get_posts()` reads them for a list, a search
//! of the post types named or a single post by `p`, and of the archives
//! those of a category or a tag by ID, the lists of IDs, slugs and terms
//! (`post__in` and the rest), a `tax_query` and a `date_query`. Every value is bound, and each list is bounded. A
//! query naming any other variable, or one these cannot answer as PHP does,
//! is not served.

use hyscribe_model::{
    Clause, Group, MetaClause, MetaCompare, MetaQuery, OrderBy, PostQuery, StatusFilter, TermFilter,
};
use hyscribe_phpser::{
    Key, Value, absint, is_empty_string, lookup, php_trim, stripslashes, urldecode,
};
use hyscribe_render::{order_by, search_count, search_terms};

mod dates;
pub(super) mod terms;

/// The query variables served.
const SERVED: [&str; 32] = [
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

/// `parse_orderby()`'s keys beside a meta query's own.
const ORDER_KEYS: [&str; 21] = [
    "post_name",
    "post_author",
    "post_date",
    "post_title",
    "post_modified",
    "post_parent",
    "post_type",
    "name",
    "author",
    "date",
    "title",
    "modified",
    "parent",
    "type",
    "ID",
    "menu_order",
    "comment_count",
    "rand",
    "post__in",
    "post_parent__in",
    "post_name__in",
];

/// Who asks: in the admin or not, the user, and whether they may read
/// others' private posts and private pages.
pub(super) struct Asker {
    pub(super) admin: bool,
    pub(super) user: u64,
    pub(super) private_posts: bool,
    pub(super) private_pages: bool,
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
            explicit_statuses(&mut query, &asked);
        }
        // A single post is read by the user's capability for it, a draft
        // by whoever may edit it, which a list does not do.
        None if single.is_some() && asker.user != 0 => return None,
        None => query.statuses = default_statuses(&post_types, asker)?,
    }
    let per_page = hyscribe_admin::media::posts_per_page(get("posts_per_page"), per_page)?;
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
    query.meta = get("meta_query").map_or(Some(None), meta_query)?;
    lists(&mut query, entries)?;
    query.order = order(get("orderby"), get("order"), &query)?;
    let searching = search(&mut query, entries, asker.user != 0)?;
    if searching {
        relevance(&mut query, get("orderby"))?;
    }
    query.dates = dates::date_query(get("date_query"), start_of_week)?;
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
    // A category, a tag or another term of its own (`IN`) makes the query an
    // archive, never `is_home`; one that leaves terms out (`NOT IN`) does
    // not.
    let stuck = !asker.admin
        && single.is_none()
        && !searching
        && page <= 1
        && !truthy("ignore_sticky_posts")
        && archives.is_empty()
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
/// as stored and the taxonomies of the extensions; `None` when it is not
/// served, a `tax_query` among it.
pub(crate) fn link_query(
    args: &Value,
    user: u64,
    (children, start_of_week): &(Vec<u8>, Vec<u8>),
    own: &[(String, bool)],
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
        if named(key, "author") {
            let id = value.to_int();
            let list = if id < 0 {
                "author__not_in"
            } else {
                "author__in"
            };
            *key = Key::String(list.into());
            let ids = if id == 0 {
                vec![]
            } else {
                vec![(Key::Int(0), Value::Int(id.saturating_abs()))]
            };
            *value = Value::Array(ids);
        }
    }
    let asker = Asker {
        admin: true,
        user,
        private_posts: false,
        private_pages: false,
    };
    let children = match hyscribe_phpser::maybe_unserialize(children) {
        hyscribe_phpser::Maybe::Value(children) => children,
        _ => Value::Null,
    };
    let week = Value::String(start_of_week.clone()).to_int();
    let registered = |name: &str| match name {
        "category" => Some(true),
        "post_tag" | "post_format" => Some(false),
        name => own
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, tree)| *tree),
    };
    let options = (&b"10"[..], &Value::Null, &children, week);
    let asked = wp_query(&Value::Array(entries), &asker, options, &registered)?;
    asked.tax.is_none().then_some(asked.query)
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
    const ALONE: [&str; 13] = [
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
fn relevance(query: &mut PostQuery, by: Option<&Value>) -> Option<()> {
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
fn lists(query: &mut PostQuery, entries: &[(Key, Value)]) -> Option<()> {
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
    let author_out = id_list(get("author__not_in"))?;
    let author_in = id_list(get("author__in"))?;
    match author_out.is_empty() {
        false => query.excluded_authors = author_out,
        true => query.authors = author_in,
    }
    query.names = names(get("post_name__in"))?;
    query.mime_types = mime_types(get("post_mime_type"))?;
    Some(())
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
/// children, and `tag_id`, `absint()`ed. A category left out (a negative
/// ID), which leaves the query `is_home`, is not served, nor an array.
fn archive(cat: Option<&Value>, tag: Option<&Value>, hierarchy: &Value) -> Option<Vec<TermFilter>> {
    let filter = |taxonomy: &str, terms| TermFilter {
        taxonomy: taxonomy.into(),
        terms,
        exclude: false,
    };
    let mut clauses = Vec::new();
    if [cat, tag]
        .iter()
        .flatten()
        .any(|v| matches!(v, Value::Array(_)))
    {
        return None;
    }
    if let Some(cat) = cat.filter(|cat| !cat.is_empty()) {
        // `preg_replace( '|[^0-9,-]|', '', $cat )`, then `intval()` of each
        // part between commas.
        let kept: Vec<u8> = cat
            .to_php_string()
            .into_iter()
            .filter(|b| b.is_ascii_digit() || matches!(b, b',' | b'-'))
            .collect();
        let mut ids = Vec::new();
        for part in kept.split(|&b| b == b',') {
            match Value::String(part.to_vec()).to_int() {
                id if id < 0 => return None,
                0 => {}
                id => ids.push(id.unsigned_abs()),
            }
        }
        if !ids.is_empty() {
            let ids = crate::query::with_children(hierarchy, ids);
            clauses.push(filter("category", ids));
        }
    }
    match tag.map(absint) {
        None | Some(0) => {}
        Some(id) => clauses.push(filter("post_tag", vec![id])),
    }
    Some(clauses)
}

/// The post types a query reads: `post` for none.
fn post_types(asked: Option<&Value>) -> Vec<String> {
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
fn asked_statuses(status: &Value) -> Option<Vec<String>> {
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
fn explicit_statuses(query: &mut PostQuery, asked: &[String]) {
    let asked_for = |status: &&str| asked.iter().any(|a| a == status);
    if asked_for(&"any") {
        let out = UNSEARCHED.into_iter().filter(|status| !asked_for(status));
        query.statuses_out = Some(out.map(String::from).collect());
        return;
    }
    let registered = STATUSES.into_iter().filter(asked_for);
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

/// Whether every key `by` names is one of core's, which a meta query
/// leaves in place.
pub(super) fn core_keys(by: &Value) -> bool {
    let keys: Vec<Vec<u8>> = match by {
        Value::Array(keys) => keys.iter().map(|(key, _)| key.to_php_string()).collect(),
        by => by
            .to_php_string()
            .split(|&b| b == b' ')
            .map(<[u8]>::to_vec)
            .collect(),
    };
    let core = |key: &Vec<u8>| key.is_empty() || ORDER_KEYS.iter().any(|k| k.as_bytes() == key);
    keys.iter().all(core)
}

/// The order: `none`, `false` or an empty list, which leave the database's,
/// are not served, nor, with a meta query, a key outside core's.
pub(super) fn order(
    by: Option<&Value>,
    order: Option<&Value>,
    query: &PostQuery,
) -> Option<Vec<(hyscribe_model::OrderBy, bool)>> {
    let ascending =
        matches!(order, Some(Value::String(order)) if order.eq_ignore_ascii_case(b"asc"));
    let by = by.cloned().unwrap_or(Value::Null);
    if unordered(&by) || query.meta.is_some() && !core_keys(&by) {
        return None;
    }
    Some(order_by(&by, ascending, query))
}

/// `meta_query` as `WP_Meta_Query` reads it, `None` inside for no clause:
/// first order clauses only, served as far as [`clause`] serves them; two
/// negative clauses on one key with `AND`, which share a join, are not.
pub(super) fn meta_query(asked: &Value) -> Option<Option<MetaQuery>> {
    let Value::Array(entries) = asked else {
        return Some(None);
    };
    let mut clauses = Vec::new();
    let mut negative = Vec::new();
    // A list as `relation`, PHP's `TypeError` in `strtoupper()`, has no
    // key: [`clause`] refuses it as it refuses a nested query.
    for (_, entry) in entries {
        if let Value::Array(fields) = entry {
            let (clause, compare, raw) = clause(fields)?;
            if ["!=", "NOT LIKE"].contains(&compare.as_str()) {
                negative.push(raw);
            }
            clauses.push(clause);
        }
    }
    let relation = lookup(entries, "relation").map(Value::to_php_string);
    let any = relation.is_some_and(|relation| relation.eq_ignore_ascii_case(b"or"));
    let mut seen = negative.iter().enumerate();
    let shared = seen.any(|(i, key)| negative.iter().take(i).any(|k| k == key));
    if !any && shared {
        return None;
    }
    Some((!clauses.is_empty()).then_some(MetaQuery { any, clauses }))
}

/// A first order clause and its `compare` as `get_sql_for_clause()` reads
/// it: a string `key`, `CHAR` values compared by `=`, `!=`, `LIKE`, `NOT
/// LIKE`, `REGEXP`, `RLIKE`, `NOT REGEXP` or `EXISTS`, to a string or an
/// integer.
fn clause(fields: &[(Key, Value)]) -> Option<(MetaClause, String, Vec<u8>)> {
    let get = |name| lookup(fields, name);
    let Some(Value::String(key)) = get("key") else {
        return None;
    };
    let cast = get("type").filter(|cast| !cast.is_empty());
    if get("compare_key").is_some()
        || get("type_key").is_some()
        || cast.is_some_and(|cast| !cast.to_php_string().eq_ignore_ascii_case(b"char"))
    {
        return None;
    }
    let value =
        get("value").filter(|value| !matches!(value, Value::Array(list) if list.is_empty()));
    // Without `compare`, a list value is `IN`, which a list refuses below.
    let compare = get("compare").filter(|compare| !matches!(compare, Value::Null));
    let compare = compare.map_or(Vec::new(), Value::to_php_string);
    let compare = String::from_utf8_lossy(&compare).to_ascii_uppercase();
    // `=`, `EXISTS` with a value, and an unknown comparison or none.
    let served = match compare.as_str() {
        "!=" => Some(MetaCompare::NotEqual),
        "LIKE" => Some(MetaCompare::Like),
        "NOT LIKE" => Some(MetaCompare::NotLike),
        "REGEXP" | "RLIKE" => Some(MetaCompare::Regexp),
        "NOT REGEXP" => Some(MetaCompare::NotRegexp),
        "IN" | "NOT IN" | "BETWEEN" | "NOT BETWEEN" | "NOT EXISTS" | ">" | ">=" | "<" | "<=" => {
            None
        }
        _ => Some(MetaCompare::Equal),
    }?;
    let value = match value {
        None => None,
        Some(Value::String(value)) => Some(php_trim(value).to_vec()),
        Some(Value::Int(value)) => Some(value.to_string().into_bytes()),
        Some(_) => return None,
    };
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let clause = MetaClause {
        key: text(php_trim(key)),
        value: value.map(|value| (served, text(&value))),
    };
    Some((clause, compare, key.clone()))
}

#[cfg(test)]
mod tests;
