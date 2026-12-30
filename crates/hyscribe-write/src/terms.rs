// SPDX-License-Identifier: AGPL-3.0-or-later

//! Terms: `wp_insert_term()`, `wp_update_term()`, `wp_delete_term()`, relationships and counts.
//!
//! Each function writes inside the caller's [`Write`], so an action is one
//! transaction (ADR 0012); an action whose function fails must not be
//! committed. Texts are taken slashed, as the PHP functions take them. The
//! core taxonomies of [`Taxonomy`] are ported, and the taxonomies an
//! extension registers ([`Registered`]).

use hyscribe_db::{DbError, TermRow};
use hyscribe_model::hooks::RegisteredTaxonomy;
use hyscribe_phpser::{Key, Value, php_trim, stripslashes};
use hyscribe_render::formatting::sanitize_title;
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::types;

use crate::options::{add_named, delete_named};
use crate::steps::{Steps, step};
use crate::{Error, name_filters};

mod default;
mod edit;
mod fired;
mod objects;

pub use default::DefaultTerm;
pub use edit::{Deletion, wp_delete_term, wp_insert_term, wp_update_term};
pub(crate) use objects::count_on_transition;
pub use objects::{
    TermList, TermRef, wp_remove_object_terms, wp_set_object_terms, wp_set_post_categories,
    wp_set_post_terms, wp_update_post_term_count,
};

/// The categories of links, which are no posts: its counts count every object.
pub(crate) const LINK_CATEGORY: &str = "link_category";

/// A core taxonomy whose terms these functions write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taxonomy {
    /// `category`, hierarchical.
    Category,
    /// `post_tag`.
    PostTag,
    /// `post_format`, whose terms `set_post_format()` names.
    PostFormat,
    /// `wp_theme`, the theme a template or global styles post belongs to.
    WpTheme,
    /// `wp_pattern_category`, the synced patterns' categories.
    PatternCategory,
    /// `wp_template_part_area`.
    TemplatePartArea,
    /// `nav_menu`, a classic menu, which only [`crate::menus`] writes.
    NavMenu,
}

impl Taxonomy {
    /// The taxonomy's name.
    pub fn name(self) -> &'static str {
        match self {
            Taxonomy::Category => "category",
            Taxonomy::PostTag => "post_tag",
            Taxonomy::PostFormat => "post_format",
            Taxonomy::WpTheme => "wp_theme",
            Taxonomy::PatternCategory => "wp_pattern_category",
            Taxonomy::TemplatePartArea => "wp_template_part_area",
            Taxonomy::NavMenu => "nav_menu",
        }
    }

    /// The taxonomy named `name`, if its terms are written as they are;
    /// post formats are not.
    pub fn named(name: &str) -> Option<Taxonomy> {
        [
            Taxonomy::Category,
            Taxonomy::PostTag,
            Taxonomy::WpTheme,
            Taxonomy::PatternCategory,
            Taxonomy::TemplatePartArea,
        ]
        .into_iter()
        .find(|taxonomy| taxonomy.name() == name)
    }

    /// The post types `_update_post_term_count()` counts of the taxonomy
    /// named `name`: core's, then those extensions registered with it.
    pub(crate) fn counted(name: &str) -> Vec<String> {
        let core: &[&str] = match name {
            "wp_theme" => &["wp_template", "wp_template_part", "wp_global_styles"],
            "wp_pattern_category" => &["wp_block"],
            "wp_template_part_area" => &["wp_template_part"],
            "nav_menu" => &["nav_menu_item"],
            LINK_CATEGORY => &["link"],
            _ => &["post"],
        };
        let own = hyscribe_model::hooks::post_types().into_iter();
        let own = own.filter(|(_, args)| types::names_taxonomy(args, name.as_bytes()));
        let core = core.iter().map(ToString::to_string);
        core.chain(own.map(|(own, _)| own)).collect()
    }

    fn hierarchical(self) -> bool {
        self == Taxonomy::Category
    }
}

/// A taxonomy an extension registered, as its terms' writes read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registered {
    /// `$taxonomy`.
    pub name: String,
    /// Its `hierarchical` argument.
    pub hierarchical: bool,
    /// `$object_type`: the post types whose published posts
    /// `_update_post_term_count()` counts.
    pub object_types: Vec<String>,
    /// Whether it has a `default_term`, kept in `default_term_<name>`.
    pub default_term: bool,
    /// Its `update_count_callback`, when it is not `_update_post_term_count()`:
    /// the name of a callback of the extension's own.
    pub counter: Option<String>,
}

impl Registered {
    /// The taxonomy as an extension of the request registered it.
    pub fn of(own: &RegisteredTaxonomy) -> Registered {
        let given = |name: &str| own.args.get_str(name).filter(|value| !value.is_empty());
        let counter = given("update_count_callback").map(Value::to_php_string);
        let counter = counter.map(|name| String::from_utf8_lossy(&name).into_owned());
        Registered {
            name: own.name.clone(),
            hierarchical: given("hierarchical").is_some(),
            object_types: own.object_types.clone(),
            default_term: given("default_term").is_some(),
            counter: counter.filter(|name| name != "_update_post_term_count"),
        }
    }

    /// The core taxonomy `name` that is neither the categories nor the tags,
    /// for the terms a form sends of it by name.
    pub fn core(name: &str) -> Option<Registered> {
        let others = [
            "nav_menu",
            LINK_CATEGORY,
            "post_format",
            "wp_theme",
            "wp_template_part_area",
            "wp_pattern_category",
        ];
        others.contains(&name).then(|| Registered {
            name: name.to_string(),
            hierarchical: false,
            object_types: Taxonomy::counted(name),
            default_term: false,
            counter: None,
        })
    }

    /// The taxonomies the request's extensions registered for `post_type`,
    /// one of core's.
    pub(crate) fn linked(post_type: &str) -> Vec<Registered> {
        let own = hyscribe_model::hooks::taxonomies();
        let linked = own
            .iter()
            .filter(|own| own.object_types.iter().any(|name| name == post_type));
        linked.map(Registered::of).collect()
    }
}

/// The taxonomy a term write is of: a core one, or one an extension
/// registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaxonomyRef<'a> {
    /// A core taxonomy.
    Core(Taxonomy),
    /// An extension's.
    Registered(&'a Registered),
}

impl From<Taxonomy> for TaxonomyRef<'_> {
    fn from(taxonomy: Taxonomy) -> Self {
        TaxonomyRef::Core(taxonomy)
    }
}

impl<'a> From<&'a Registered> for TaxonomyRef<'a> {
    fn from(taxonomy: &'a Registered) -> Self {
        TaxonomyRef::Registered(taxonomy)
    }
}

impl<'a> TaxonomyRef<'a> {
    /// The taxonomy's name.
    pub fn name(self) -> &'a str {
        match self {
            TaxonomyRef::Core(taxonomy) => taxonomy.name(),
            TaxonomyRef::Registered(taxonomy) => &taxonomy.name,
        }
    }

    fn hierarchical(self) -> bool {
        match self {
            TaxonomyRef::Core(taxonomy) => taxonomy.hierarchical(),
            TaxonomyRef::Registered(taxonomy) => taxonomy.hierarchical,
        }
    }

    /// The post types its counts count.
    fn counted(self) -> Vec<String> {
        match self {
            TaxonomyRef::Core(taxonomy) => Taxonomy::counted(taxonomy.name()),
            TaxonomyRef::Registered(taxonomy) => taxonomy.object_types.clone(),
        }
    }
}

/// Why a term function failed: PHP's `WP_Error` codes, then the refusals
/// PHP does not have.
#[derive(Debug)]
pub enum TermError {
    /// `empty_term_name`.
    EmptyName,
    /// `missing_parent`.
    MissingParent,
    /// `invalid_term_name`: the name sanitizes to nothing.
    InvalidName,
    /// `term_exists`, with the ID of the term that has the name.
    Exists(u64),
    /// `duplicate_term_slug`, with the slug.
    DuplicateSlug(Vec<u8>),
    /// `invalid_term`: no such term in the taxonomy.
    InvalidTerm,
    /// PHP would do what is not ported yet.
    Unported(&'static str),
    /// The database failed.
    Db(DbError),
}

/// Of the writes on a term's deletion, which refuse only what is not ported.
impl From<Error> for TermError {
    fn from(err: Error) -> TermError {
        match err {
            Error::Db(err) => TermError::Db(err),
            Error::Unported(what) | Error::Refused(what) => TermError::Unported(what),
            Error::InvalidText(_) | Error::Random(_) | Error::Sessions(_) => {
                TermError::Unported("a menu item's row")
            }
        }
    }
}

/// The arguments of `wp_insert_term()` and `wp_update_term()`, slashed;
/// `None` is an argument not given.
#[derive(Clone, Copy, Debug, Default)]
pub struct TermArgs<'a> {
    /// `name`, which only `wp_update_term()` takes from here.
    pub name: Option<&'a [u8]>,
    /// `slug`.
    pub slug: Option<&'a [u8]>,
    /// `description`.
    pub description: Option<&'a [u8]>,
    /// `parent`.
    pub parent: Option<i64>,
    /// `alias_of`: the slug of the term whose group the term joins.
    pub alias_of: Option<&'a [u8]>,
    /// `term_group`, which only `wp_update_term()` writes.
    pub term_group: Option<i64>,
}

/// A term's IDs, as the PHP functions return them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TermIds {
    /// `term_id`.
    pub term_id: u64,
    /// `term_taxonomy_id`.
    pub term_taxonomy_id: u64,
}

impl From<&TermRow> for TermIds {
    fn from(term: &TermRow) -> TermIds {
        TermIds {
            term_id: term.term_id,
            term_taxonomy_id: term.term_taxonomy_id,
        }
    }
}

impl From<DbError> for TermError {
    fn from(err: DbError) -> TermError {
        TermError::Db(err)
    }
}

/// The `pre_term_name` filters of a slashed name, unslashed.
pub(crate) fn sanitize_name(name: &[u8]) -> Vec<u8> {
    stripslashes(&name_filters(name))
}

/// The `pre_term_description` filter of a slashed description, unslashed.
fn sanitize_description(description: &[u8]) -> Vec<u8> {
    wp_kses_data(&stripslashes(description))
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The slug filter `term_exists()` gives `get_terms()` for an unslashed,
/// trimmed text: none when the slug is empty.
fn exists_slug(text: &[u8]) -> Option<String> {
    let slug = sanitize_title(text);
    (!slug.is_empty()).then(|| lossy(&sanitize_title(&slug)))
}

/// `term_exists( $term, $taxonomy )`: the term `term` names in `taxonomy`.
async fn existing(
    steps: &mut Steps<'_, '_, TermError>,
    taxonomy: TaxonomyRef<'_>,
    term: TermRef<'_>,
) -> Option<TermRow> {
    let text = match term {
        TermRef::Id(0) => return None,
        TermRef::Id(id) => return step!(steps, term_in(taxonomy.name(), id)),
        TermRef::Text(text) => stripslashes(text),
    };
    let text = php_trim(&text);
    if text.is_empty() {
        return None;
    }
    let slug = exists_slug(text);
    if let Some(term) = step!(steps, term_by_slug(taxonomy.name(), slug.as_deref())) {
        return Some(term);
    }
    let name = lossy(&sanitize_name(text));
    step!(steps, term_by_name(taxonomy.name(), &name))
}

/// `get_term_by( 'slug', $slug, $taxonomy )`.
async fn term_by_slug(
    steps: &mut Steps<'_, '_, TermError>,
    taxonomy: TaxonomyRef<'_>,
    slug: &[u8],
) -> Option<TermRow> {
    if slug.is_empty() {
        return None;
    }
    let slug = lossy(&sanitize_title(slug));
    step!(steps, term_by_slug(taxonomy.name(), Some(&slug)))
}

/// `_get_term_hierarchy()` computed: each parent with its children, both
/// in term ID order.
async fn hierarchy(
    steps: &mut Steps<'_, '_, TermError>,
    taxonomy: TaxonomyRef<'_>,
) -> Vec<(u64, Vec<u64>)> {
    let mut children: Vec<(u64, Vec<u64>)> = Vec::new();
    for (term, parent) in step!(steps, term_parents(taxonomy.name())) {
        match children.iter_mut().find(|(p, _)| *p == parent) {
            Some((_, terms)) => terms.push(term),
            None if parent > 0 => children.push((parent, vec![term])),
            None => {}
        }
    }
    children
}

/// Whether `get_terms()` looks under `parent`: a hierarchical taxonomy's
/// parent with children (the `{$taxonomy}_children` option it keeps).
async fn in_hierarchy(
    steps: &mut Steps<'_, '_, TermError>,
    taxonomy: TaxonomyRef<'_>,
    parent: u64,
) -> bool {
    parent == 0
        || taxonomy.hierarchical()
            && hierarchy(steps, taxonomy)
                .await
                .iter()
                .any(|(p, _)| *p == parent)
}

/// `clean_taxonomy_cache()`'s writes: a hierarchical taxonomy's
/// `{$taxonomy}_children` option deleted and added again.
async fn clean_taxonomy(steps: &mut Steps<'_, '_, TermError>, taxonomy: TaxonomyRef<'_>) {
    if !taxonomy.hierarchical() {
        return;
    }
    let option = format!("{}_children", taxonomy.name());
    steps.run(async |w| delete_named(w, &option).await).await;
    let id = |n: u64| Value::Int(n as i64);
    let children = hierarchy(steps, taxonomy)
        .await
        .into_iter()
        .map(|(parent, terms)| {
            let terms = terms.into_iter().enumerate();
            let terms = terms.map(|(i, term)| (Key::Int(i as i64), id(term)));
            (Key::Int(parent as i64), Value::Array(terms.collect()))
        });
    let children = Value::Array(children.collect());
    steps
        .run(async |w| add_named(w, &option, &children, None).await)
        .await;
}

#[cfg(test)]
mod tests;
