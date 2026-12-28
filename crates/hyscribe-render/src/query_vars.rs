// SPDX-License-Identifier: AGPL-3.0-or-later

//! `query_loop_block_query_vars`: the arguments of a query loop's own query
//! as PHP's array, and the query an extension's answer makes of them.

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, absint, decode, lookup};

use crate::core_blocks::Context;
use crate::query_loop::own_query;
use crate::site::{LoopFound, taxonomy_viewable};

/// The filter's name.
pub(crate) const QUERY_VARS: &str = "query_loop_block_query_vars";

/// The formats `get_post_format_slugs()` knows, after `standard`.
pub(crate) const FORMATS: [&[u8]; 10] = [
    b"standard",
    b"aside",
    b"chat",
    b"gallery",
    b"link",
    b"image",
    b"quote",
    b"status",
    b"video",
    b"audio",
];

/// What the arguments an extension changed find at `page` of the query in
/// `context`; none where they are core's own.
pub(crate) fn changed(context: &Context<'_>, page: i64) -> Option<LoopFound> {
    let block = context.query.as_ref()?.block.clone()?;
    let given = php_vars(context, own_query(context), page);
    let args = || vec![block, Value::Int(page)];
    let answer = hooks::apply_filters_taking_any(QUERY_VARS, given.clone(), args);
    (answer != given).then(|| context.site.loop_query(&answer))
}

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn text(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn list(items: impl IntoIterator<Item = Value>) -> Value {
    let items = items.into_iter().enumerate();
    Value::Array(
        items
            .map(|(at, item)| (Key::Int(i64::try_from(at).unwrap_or(i64::MAX)), item))
            .collect(),
    )
}

fn array(fields: Vec<(&str, Value)>) -> Value {
    let fields = fields.into_iter();
    Value::Array(fields.map(|(name, value)| (key(name), value)).collect())
}

/// `array_filter( array_map( 'intval', $ids ) )`, which keeps the keys.
fn ids(value: &Value) -> Vec<(Key, Value)> {
    let entries = value.as_array().unwrap_or_default().iter();
    entries
        .map(|(key, id)| (key.clone(), id.to_int()))
        .filter(|(_, id)| *id != 0)
        .map(|(key, id)| (key, Value::Int(id)))
        .collect()
}

/// The array `build_query_vars_from_query_block()` hands its filter.
fn php_vars(context: &Context<'_>, query: &Value, page: i64) -> Value {
    let site = context.site;
    let field = |name| query.get_str(name).filter(|value| **value != Value::Null);
    let filled = |name| field(name).filter(|value| !value.is_empty());
    let own = |name: &[u8]| {
        let mut kinds = site.post_types().iter();
        kinds.find(|kind| kind.name.as_bytes() == name)
    };
    let mut hierarchical = false;
    let mut post_type = text(b"post");
    if let Some(name @ Value::String(asked)) = filled("postType") {
        let own = own(asked);
        if matches!(&asked[..], b"post" | b"page" | b"attachment")
            || own.is_some_and(|kind| kind.viewable())
        {
            hierarchical = asked == b"page" || own.is_some_and(|kind| kind.hierarchical);
            post_type = name.clone();
        }
    }
    let mut excluded: Vec<Value> = Vec::new();
    let mut more: Vec<(&str, Value)> = Vec::new();
    let stored = || {
        let stored = site.option("sticky_posts").unwrap_or_default();
        decode(&stored).unwrap_or(Value::Null)
    };
    let values = |entries: &[(Key, Value)]| -> Vec<Value> {
        entries.iter().map(|(_, value)| value.clone()).collect()
    };
    match filled("sticky").and_then(Value::as_bytes) {
        Some(b"only") => {
            let sticky = Some(stored()).filter(|sticky| !sticky.is_empty());
            let sticky = sticky.unwrap_or_else(|| list([Value::Int(0)]));
            more.push(("post__in", sticky));
            more.push(("ignore_sticky_posts", Value::Int(1)));
        }
        Some(b"exclude") => excluded.extend(values(stored().as_array().unwrap_or_default())),
        Some(b"ignore") => more.push(("ignore_sticky_posts", Value::Int(1))),
        _ => {}
    }
    if let Some(ids_given) = filled("exclude") {
        excluded.extend(values(&ids(ids_given)));
    }
    if let (Some(_), Some(id)) = (filled("excludeCurrent"), context.post_id) {
        excluded.push(Value::Int(i64::try_from(id).unwrap_or(i64::MAX)));
    }
    if let Some(per_page) = field("perPage").filter(|value| value.is_numeric()) {
        let int = |value: &Value| i64::try_from(absint(value)).unwrap_or(i64::MAX);
        let offset = field("offset").filter(|value| value.is_numeric());
        let skipped = int(per_page).saturating_mul(page.saturating_sub(1));
        let offset = skipped.saturating_add(offset.map_or(0, int));
        more.push(("offset", Value::Int(offset)));
        more.push(("posts_per_page", Value::Int(int(per_page))));
    }
    let tax = with_formats(field("format"), tax_query(context, query));
    let mut order = text(b"DESC");
    if let Some(asked) = field("order") {
        let asked = asked.to_php_string().to_ascii_uppercase();
        if matches!(&asked[..], b"ASC" | b"DESC") {
            order = Value::String(asked);
        }
    }
    let orderby = field("orderBy").cloned().unwrap_or_else(|| text(b"date"));
    match field("author") {
        Some(authors @ Value::Array(_)) => more.push(("author__in", Value::Array(ids(authors)))),
        Some(Value::String(authors)) => {
            let authors = list(authors.split(|&b| b == b',').map(text));
            more.push(("author__in", Value::Array(ids(&authors))));
        }
        Some(Value::Int(author)) if *author > 0 => more.push(("author", Value::Int(*author))),
        _ => {}
    }
    if let Some(search) = filled("search") {
        more.push(("s", search.clone()));
    }
    if let Some(parents) = filled("parents").filter(|_| hierarchical) {
        let mut unique: Vec<(Key, Value)> = Vec::new();
        for (key, id) in parents.as_array().unwrap_or_default() {
            let id = Value::Int(id.to_int());
            if !unique.iter().any(|(_, kept)| *kept == id) {
                unique.push((key.clone(), id));
            }
        }
        more.push(("post_parent__in", Value::Array(unique)));
    }
    let mut vars = vec![
        ("post_type", post_type),
        ("order", order),
        ("orderby", orderby),
        ("post__not_in", list(excluded)),
        ("tax_query", tax),
    ];
    vars.extend(more);
    array(vars)
}

/// The `tax_query` of `categoryIds`, `tagIds` and `taxQuery`.
fn tax_query(context: &Context<'_>, query: &Value) -> Vec<Value> {
    let filled = |name| query.get_str(name).filter(|value| !value.is_empty());
    let clause = |taxonomy: &[u8], terms: &Value, operator: Option<&[u8]>| {
        let mut fields = vec![
            ("taxonomy", text(taxonomy)),
            ("terms", Value::Array(ids(terms))),
        ];
        fields.extend(operator.map(|operator| ("operator", text(operator))));
        fields.push(("include_children", Value::Bool(false)));
        array(fields)
    };
    let mut clauses: Vec<Value> = Vec::new();
    for (name, taxonomy) in [("categoryIds", &b"category"[..]), ("tagIds", b"post_tag")] {
        clauses.extend(filled(name).map(|terms| clause(taxonomy, terms, None)));
    }
    let Some(asked) = filled("taxQuery").and_then(Value::as_array) else {
        return clauses;
    };
    let conditions = |terms: &[(Key, Value)], operator: Option<&[u8]>| -> Vec<Value> {
        let named = terms
            .iter()
            .map(|(name, terms)| (name.to_php_string(), terms));
        let kept = named
            .filter(|(name, terms)| !terms.is_empty() && taxonomy_viewable(context.site, name));
        kept.map(|(name, terms)| clause(&name, terms, operator))
            .collect()
    };
    let parts = [key("include"), key("exclude")];
    if asked.iter().any(|(name, _)| !parts.contains(name)) {
        clauses.extend(conditions(asked, None));
        return clauses;
    }
    for (name, operator) in [("include", &b"IN"[..]), ("exclude", b"NOT IN")] {
        let terms = lookup(asked, name).and_then(Value::as_array);
        clauses.extend(conditions(terms.unwrap_or_default(), Some(operator)));
    }
    clauses
}

/// The `tax_query` of `clauses` and of the post formats `asked`.
fn with_formats(asked: Option<&Value>, clauses: Vec<Value>) -> Value {
    let mut formats: Vec<(Key, Vec<u8>)> = Vec::new();
    for (key, format) in asked.and_then(Value::as_array).unwrap_or_default() {
        let format = format.to_php_string();
        if FORMATS.contains(&&format[..]) {
            formats.push((key.clone(), format));
        }
    }
    let clause = |rest: Vec<(&str, Value)>| {
        let mut fields = vec![("taxonomy", text(b"post_format")), ("field", text(b"slug"))];
        fields.extend(rest);
        array(fields)
    };
    let mut either = vec![(key("relation"), text(b"OR"))];
    // Only the first `standard` is taken out of the list.
    if let Some(at) = formats.iter().position(|(_, format)| format == b"standard") {
        formats.remove(at);
        let missing = clause(vec![("operator", text(b"NOT EXISTS"))]);
        either.push((Key::Int(0), missing));
    }
    if !formats.is_empty() {
        let slugs = formats.into_iter();
        let slugs = slugs.map(|(key, format)| {
            let slug = [&b"post-format-"[..], &format].concat();
            (key, Value::String(slug))
        });
        let terms = Value::Array(slugs.collect());
        let at = i64::from(either.len() > 1);
        let within = clause(vec![("terms", terms), ("operator", text(b"IN"))]);
        either.push((Key::Int(at), within));
    }
    if either.len() == 1 {
        return list(clauses);
    }
    if clauses.is_empty() {
        return Value::Array(either);
    }
    Value::Array(vec![
        (key("relation"), text(b"AND")),
        (Key::Int(0), list(clauses)),
        (Key::Int(1), Value::Array(either)),
    ])
}

#[cfg(test)]
mod tests;
