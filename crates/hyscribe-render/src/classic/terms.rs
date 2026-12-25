// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags that list the terms of a post: `get_the_category()`,
//! `wp_get_object_terms()`, `wp_get_post_terms()` and
//! `wp_get_post_categories()`. A term is handed as an extension's reads hand
//! it ([`wp_term`]); `get_the_category()` adds the old names of a
//! category's fields (`cat_ID`, `cat_name` and the others) as PHP does. The taxonomies are those of an extension's reads:
//! `category`, `post_tag`, `post_format` and the ones an extension
//! registered; a post is one a viewer sees, as [`Classic::named_post`]
//! says, and any other has no terms. A filter on the arguments or the
//! answer of `wp_get_object_terms()` makes the tag unserved while one is
//! attached, as its arguments are not ported.

use std::collections::HashSet;

use hyscribe_model::hooks::{apply_filters, has_filter};
use hyscribe_model::{Term, TermOfObject, TermQuery};
use hyscribe_phpser::{Key, Value};

use super::{Classic, Scope, Unserved};
use crate::post::post_format_string;
use crate::term_template::{parse_orderby, wp_term};

/// The most posts, or taxonomies, one read of terms names.
const MOST_OBJECTS: usize = 100;

/// The taxonomies an extension's reads list, besides those it registers.
const LISTED: [&str; 3] = ["category", "post_tag", "post_format"];

/// The filters of `wp_get_object_terms()` whose arguments are not ported.
const FILTERS: [&str; 3] = [
    "wp_get_object_terms_args",
    "get_object_terms",
    "wp_get_object_terms",
];

/// What `fields` asks of `WP_Term_Query`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fields {
    All,
    Ids,
    Names,
    Slugs,
    IdName,
    IdSlug,
    IdParent,
    TaxonomyIds,
    AllWithObject,
    Count,
    /// A name `format_terms()` does not know, which gives no terms.
    Unknown,
}

impl Fields {
    fn of(name: &[u8]) -> Fields {
        match name {
            b"all" => Fields::All,
            b"ids" => Fields::Ids,
            b"names" => Fields::Names,
            b"slugs" => Fields::Slugs,
            b"id=>name" => Fields::IdName,
            b"id=>slug" => Fields::IdSlug,
            b"id=>parent" => Fields::IdParent,
            b"tt_ids" => Fields::TaxonomyIds,
            b"all_with_object_id" => Fields::AllWithObject,
            b"count" => Fields::Count,
            _ => Fields::Unknown,
        }
    }
}

/// `$args` of `wp_get_object_terms()`: what is served of them.
struct Args {
    fields: Fields,
    orderby: Vec<u8>,
    order: Value,
}

impl Args {
    /// `wp_parse_args( $args )` of an array, or an empty string, over
    /// `fields` as the default.
    fn parse(given: Option<&Value>, fields: Fields) -> Result<Args, Unserved> {
        let mut args = Args {
            fields,
            orderby: b"name".to_vec(),
            order: Value::String(b"ASC".to_vec()),
        };
        let entries = match given {
            None | Some(Value::Null) => &[][..],
            Some(Value::String(text)) if text.is_empty() => &[][..],
            Some(Value::Array(entries)) => entries,
            Some(_) => return Err(Unserved),
        };
        for (key, value) in entries {
            let Key::String(name) = key else {
                return Err(Unserved);
            };
            match &name[..] {
                b"fields" => args.fields = Fields::of(&value.to_php_string()),
                b"orderby" => args.orderby = value.to_php_string(),
                b"order" => args.order = value.clone(),
                // Without effect on the terms.
                b"update_term_meta_cache" => {}
                _ => return Err(Unserved),
            }
        }
        Ok(args)
    }
}

/// `taxonomy_exists()` of a taxonomy an extension's reads list.
fn listed(scope: &Scope<'_>, taxonomy: &str) -> bool {
    LISTED.contains(&taxonomy) || scope.site.registered_taxonomy(taxonomy).is_some()
}

/// `_make_cat_compat()`: the old names of a category's fields, as copies.
fn compat(term: Value) -> Value {
    let Value::Array(mut fields) = term else {
        return term;
    };
    let field = |name: &str| {
        let found = fields
            .iter()
            .find(|(key, _)| *key == Key::String(name.into()));
        found.map(|(_, value)| value.clone()).unwrap_or(Value::Null)
    };
    let aliases = [
        ("cat_ID", "term_id"),
        ("category_count", "count"),
        ("category_description", "description"),
        ("cat_name", "name"),
        ("category_nicename", "slug"),
        ("category_parent", "parent"),
    ];
    let added: Vec<(Key, Value)> = aliases
        .iter()
        .map(|(alias, from)| (Key::String(alias.as_bytes().to_vec()), field(from)))
        .collect();
    fields.extend(added);
    Value::Array(fields)
}

/// A list as PHP's array.
fn list(values: impl IntoIterator<Item = Value>) -> Value {
    let values = values.into_iter().enumerate();
    Value::Array(values.map(|(at, v)| (Key::Int(at as i64), v)).collect())
}

impl Classic {
    /// The tags of this module, none for another name or arguments.
    pub(super) fn terms_tag(
        &self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, Unserved> {
        let one = |at: usize| args.get(at);
        Ok(Some(match (name, args.len()) {
            ("get_the_category", 0..=1) => self.category_list(scope, one(0))?,
            ("wp_get_object_terms", 2..=3) => {
                let args = Args::parse(one(2), Fields::All)?;
                self.object_terms(scope, one(0), one(1), &args)?
            }
            ("wp_get_post_terms", 0..=3) => {
                let args = Args::parse(one(2), Fields::All)?;
                let post = one(0).cloned().unwrap_or(Value::Int(0));
                let taxonomy = one(1).cloned();
                let taxonomy = taxonomy.unwrap_or(Value::String(b"post_tag".to_vec()));
                self.object_terms(scope, Some(&post), Some(&taxonomy), &args)?
            }
            ("wp_get_post_categories", 0..=2) => {
                let args = Args::parse(one(1), Fields::Ids)?;
                let post = one(0).cloned().unwrap_or(Value::Int(0));
                let category = Value::String(b"category".to_vec());
                self.object_terms(scope, Some(&post), Some(&category), &args)?
            }
            _ => return Ok(None),
        }))
    }

    /// `get_the_category( $post_id )`: the post's categories, `get_the_categories`
    /// filtered; the aliases `_make_cat_compat()` adds (`cat_name`) are not.
    fn category_list(&self, scope: &Scope<'_>, post_id: Option<&Value>) -> Result<Value, Unserved> {
        let post = self.named_post(scope, post_id)?;
        let terms = post.map_or_else(Vec::new, |post| scope.site.post_terms(post.id, "category"));
        let categories = list(terms.iter().map(|term| compat(wp_term("category", term))));
        let given = post_id.cloned().unwrap_or(Value::Bool(false));
        Ok(apply_filters("get_the_categories", categories, &[&given]))
    }

    /// `wp_get_object_terms( $object_ids, $taxonomies, $args )` of the
    /// posts a viewer sees among the objects.
    fn object_terms(
        &self,
        scope: &Scope<'_>,
        objects: Option<&Value>,
        taxonomies: Option<&Value>,
        args: &Args,
    ) -> Result<Value, Unserved> {
        if FILTERS.iter().any(|hook| has_filter(hook)) {
            return Err(Unserved);
        }
        let names: Vec<&Value> = match taxonomies {
            Some(Value::Array(names)) => names.iter().map(|(_, name)| name).collect(),
            Some(one) if !one.is_empty() => vec![one],
            _ => Vec::new(),
        };
        let ids = match objects {
            Some(Value::Array(ids)) if ids.len() <= MOST_OBJECTS => {
                let ids = ids.iter().map(|(_, id)| id.to_int());
                ids.collect::<Vec<i64>>()
            }
            Some(Value::Array(_)) => return Err(Unserved),
            Some(one) => vec![one.to_int()],
            None => Vec::new(),
        };
        // `empty( $object_ids ) || empty( $taxonomies )`, whose answer
        // is a count of '0'.
        if ids.iter().all(|id| *id == 0) || names.is_empty() {
            return Ok(shaped(&[], args, false));
        }
        if names.len() > MOST_OBJECTS {
            return Err(Unserved);
        }
        let named = names.into_iter().map(|name| match name {
            Value::String(name) => Some(String::from_utf8_lossy(name).into_owned())
                .filter(|name| listed(scope, name))
                .ok_or(Unserved),
            _ => Err(Unserved),
        });
        let mut taxonomies = named.collect::<Result<Vec<String>, Unserved>>()?;
        // `term_order` is the order of the objects' own, which is not read.
        let term_order = args.orderby.eq_ignore_ascii_case(b"term_order");
        let order = parse_orderby(&args.orderby, false).filter(|_| !term_order);
        let Some(order) = order else {
            return Err(Unserved);
        };
        let ascending =
            matches!(&args.order, Value::String(order) if order.eq_ignore_ascii_case(b"asc"));
        let objects: Vec<u64> = ids
            .into_iter()
            .filter(|id| self.seen(scope, *id))
            .map(i64::unsigned_abs)
            .collect();
        if objects.is_empty() {
            return Ok(shaped(&[], args, false));
        }
        let formats = taxonomies.iter().any(|name| name == "post_format");
        let query = TermQuery {
            taxonomy: taxonomies.remove(0),
            taxonomies,
            objects,
            order: order.map(|order| (order, !ascending)),
            ..TermQuery::default()
        };
        let mut rows = scope.site.object_terms(&query);
        for row in &mut rows {
            if row.taxonomy == "post_format" {
                row.term.name = format_name(&row.term.slug);
            }
        }
        Ok(shaped(&rows, args, formats))
    }

    /// Whether a post `id` is one a viewer sees.
    fn seen(&self, scope: &Scope<'_>, id: i64) -> bool {
        id > 0 && matches!(self.named_post(scope, Some(&Value::Int(id))), Ok(Some(_)))
    }
}

/// `rows` as `fields` of the arguments asks for them: a term once, but
/// with its object, or counted, once for each object that has it. With
/// `formats` among the taxonomies every one of the names is taken as a post
/// format's slug, as `_post_format_get_terms()` takes it, a label too.
fn shaped(rows: &[TermOfObject], args: &Args, formats: bool) -> Value {
    let int = |n: u64| Value::Int(int_key(n));
    let text = |text: &[u8]| Value::String(text.to_vec());
    let mut seen = HashSet::new();
    let once: Vec<&TermOfObject> = rows.iter().filter(|row| seen.insert(row.term.id)).collect();
    let keyed = |value: &dyn Fn(&Term) -> Value| {
        let entries = once
            .iter()
            .map(|row| (Key::Int(int_key(row.term.id)), value(&row.term)));
        Value::Array(entries.collect())
    };
    let listed = |value: &dyn Fn(&TermOfObject) -> Value| list(once.iter().map(|row| value(row)));
    match args.fields {
        Fields::All => listed(&|row| wp_term(&row.taxonomy, &row.term)),
        Fields::Ids => listed(&|row| int(row.term.id)),
        Fields::Names if formats => listed(&|row| Value::String(format_name(&row.term.name))),
        Fields::Names => listed(&|row| text(&row.term.name)),
        Fields::Slugs => listed(&|row| text(&row.term.slug)),
        Fields::TaxonomyIds => listed(&|row| int(row.taxonomy_id)),
        Fields::IdName => keyed(&|term| text(&term.name)),
        Fields::IdSlug => keyed(&|term| text(&term.slug)),
        Fields::IdParent => keyed(&|term| int(term.parent)),
        Fields::AllWithObject => list(rows.iter().map(|row| {
            let mut fields = wp_term(&row.taxonomy, &row.term);
            if let Value::Array(fields) = &mut fields {
                fields.push((Key::String(b"object_id".to_vec()), int(row.object)));
            }
            fields
        })),
        Fields::Count => Value::String(rows.len().to_string().into_bytes()),
        Fields::Unknown => list([]),
    }
}

/// The name of the post format `slug` names, prefixed or not.
fn format_name(slug: &[u8]) -> Vec<u8> {
    post_format_string(slug).as_bytes().to_vec()
}

/// A term's ID as an array key.
fn int_key(id: u64) -> i64 {
    i64::try_from(id).unwrap_or(i64::MAX)
}
