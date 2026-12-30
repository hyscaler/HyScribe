// SPDX-License-Identifier: AGPL-3.0-or-later

//! The terms of objects: `wp_set_object_terms()`, `wp_remove_object_terms()`,
//! `wp_set_post_terms()`, `wp_set_post_categories()`, and the counts they
//! recompute (`wp_update_term_count_now()`).

use hyscribe_db::{DbError, Write};
use hyscribe_phpser::{Key, Value, is_empty_string, php_trim};

use super::edit::insert;
use super::fired::{id_string, id_strings, related, wp_taxonomy};
use super::{Registered, Taxonomy, TaxonomyRef, TermArgs, TermError, TermIds, existing};
use crate::actions::{apply_filters, count_callback, do_action, fired};
use crate::steps::{Steps, step};

/// A term as the PHP functions take one: an ID, or a text matched as a
/// slug, then as a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermRef<'a> {
    /// An integer: a term ID.
    Id(u64),
    /// A string, slashed.
    Text(&'a [u8]),
}

impl TermRef<'_> {
    /// PHP's `'' === trim( $term )`.
    fn is_blank(self) -> bool {
        matches!(self, TermRef::Text(text) if php_trim(text).is_empty())
    }
}

/// The terms `wp_set_post_terms()` takes: a comma separated text, or a
/// list.
#[derive(Clone, Copy, Debug)]
pub enum TermList<'a> {
    /// Names or slugs separated by commas, slashed.
    Text(&'a [u8]),
    /// A list.
    List(&'a [TermRef<'a>]),
}

/// Why a count failed: the database, or an `update_count_callback` that did
/// not run to its end, which fails the write as PHP's fatal error does.
#[derive(Debug)]
pub(crate) enum CountError {
    Db(DbError),
    Callback,
}

impl From<DbError> for CountError {
    fn from(err: DbError) -> CountError {
        CountError::Db(err)
    }
}

impl From<CountError> for TermError {
    fn from(err: CountError) -> TermError {
        match err {
            CountError::Db(err) => TermError::Db(err),
            CountError::Callback => TermError::Unported(CALLBACK_FAILED),
        }
    }
}

const CALLBACK_FAILED: &str = "an update_count_callback that did not run";

/// `_update_term_count_on_transition_post_status()` of one of the taxonomies
/// of post `id`: its terms are counted where only one of the `new` and `old`
/// statuses counts.
pub(crate) async fn count_on_transition(
    write: &mut Write<'_>,
    (new, old): (&str, &str),
    id: u64,
    taxonomy: TaxonomyRef<'_>,
) -> Result<(), TermError> {
    let statuses = counted_statuses(write, taxonomy);
    let counts = |status: &str| statuses.iter().any(|counted| counted == status);
    if counts(new) == counts(old) {
        return Ok(());
    }
    let terms = write.object_terms(id, taxonomy.name()).await?;
    let tt_ids: Vec<u64> = terms.into_iter().map(|(_, tt_id)| tt_id).collect();
    Ok(count(write, &tt_ids, taxonomy).await?)
}

/// The filter of the post statuses a term count counts.
const COUNTED: &str = "update_post_term_count_statuses";

/// The most statuses an answer of [`COUNTED`] may count.
const MOST_COUNTED: usize = 64;

/// `apply_filters( 'update_post_term_count_statuses', array( 'publish' ),
/// $taxonomy )`: an answer that is no array, or one too long, leaves
/// `publish`, and an entry that is no text is no post's status.
fn counted_statuses(write: &mut Write<'_>, taxonomy: TaxonomyRef<'_>) -> Vec<String> {
    let published = vec!["publish".to_string()];
    if !fired(COUNTED) {
        return published;
    }
    let given = list(vec![Value::String(b"publish".to_vec())]);
    let answer = apply_filters(write, COUNTED, given, vec![wp_taxonomy(taxonomy)]);
    let Value::Array(statuses) = answer else {
        return published;
    };
    if statuses.len() > MOST_COUNTED {
        return published;
    }
    let texts = statuses.iter().filter_map(|(_, status)| status.as_bytes());
    texts
        .filter_map(|status| String::from_utf8(status.to_vec()).ok())
        .collect()
}

/// `post_type_exists( $name )`: core's types and those extensions registered.
fn is_registered_post_type(name: &str) -> bool {
    hyscribe_auth::caps::post_type_exists(name)
        || hyscribe_model::hooks::post_types()
            .iter()
            .any(|(own, _)| own == name)
}

/// `wp_update_term_count_now( $tt_ids, $taxonomy )`: the extension's
/// `update_count_callback` where the taxonomy names one, else
/// `_update_post_term_count()` when every object type is a registered post
/// type, else `_update_generic_term_count()`.
async fn count(
    write: &mut Write<'_>,
    tt_ids: &[u64],
    taxonomy: TaxonomyRef<'_>,
) -> Result<(), CountError> {
    // `wp_update_term_count()` counts nothing for no terms.
    if tt_ids.is_empty() {
        return Ok(());
    }
    if let TaxonomyRef::Registered(Registered {
        counter: Some(callback),
        name,
        ..
    }) = taxonomy
    {
        return match count_callback(write, (name, callback), tt_ids) {
            true => Ok(()),
            false => Err(CountError::Callback),
        };
    }
    let all_posts = taxonomy.counted().into_iter().all(|kind| {
        let kind = kind
            .strip_prefix("attachment:")
            .map_or(kind.as_str(), |_| "attachment");
        is_registered_post_type(kind)
    });
    if all_posts {
        post_count(write, tt_ids, taxonomy).await?;
    } else {
        generic_count(write, tt_ids, taxonomy).await?;
    }
    Ok(())
}

/// `_update_post_term_count( $tt_ids, $taxonomy )` of an extension's
/// taxonomy, which its own `update_count_callback` may run.
pub async fn wp_update_post_term_count(
    write: &mut Write<'_>,
    taxonomy: &Registered,
    tt_ids: &[u64],
) -> Result<(), DbError> {
    post_count(write, tt_ids, taxonomy.into()).await
}

/// Stores `count` on `tt_id` with PHP's count actions.
async fn store_count(
    write: &mut Write<'_>,
    taxonomy: TaxonomyRef<'_>,
    tt_id: u64,
    count: u64,
) -> Result<(), DbError> {
    let name = || Value::String(taxonomy.name().as_bytes().to_vec());
    let told = vec![id_value(tt_id), name(), id_value(count)];
    do_action(write, "update_term_count", told);
    let edited = vec![id_value(tt_id), name(), Value::Array(Vec::new())];
    do_action(write, "edit_term_taxonomy", edited.clone());
    write.set_term_count(tt_id, count).await?;
    do_action(write, "edited_term_taxonomy", edited);
    Ok(())
}

/// `_update_generic_term_count( $tt_ids, $taxonomy )`, with its actions.
async fn generic_count(
    write: &mut Write<'_>,
    tt_ids: &[u64],
    taxonomy: TaxonomyRef<'_>,
) -> Result<(), DbError> {
    for &tt_id in tt_ids {
        let count = write.term_object_count(tt_id).await?;
        store_count(write, taxonomy, tt_id, count).await?;
    }
    Ok(())
}

/// `_update_post_term_count( $tt_ids, $taxonomy )`, with its actions.
async fn post_count(
    write: &mut Write<'_>,
    tt_ids: &[u64],
    taxonomy: TaxonomyRef<'_>,
) -> Result<(), DbError> {
    let mut check_attachments = false;
    let counted = taxonomy.counted();
    let mut types = std::collections::BTreeSet::new();
    for kind in &counted {
        let kind = kind.split(':').next().unwrap_or_default();
        if kind == "attachment" {
            check_attachments = true;
        } else if is_registered_post_type(kind) {
            types.insert(kind);
        }
    }
    let types: Vec<&str> = types.into_iter().collect();
    let statuses = counted_statuses(write, taxonomy);
    let statuses: Vec<&str> = statuses.iter().map(String::as_str).collect();
    for &tt_id in tt_ids {
        let mut count = 0;
        if check_attachments {
            count += write.term_attachment_count(tt_id, &statuses).await?;
        }
        if !types.is_empty() {
            count += write.term_post_count(tt_id, &statuses, &types).await?;
        }
        store_count(write, taxonomy, tt_id, count).await?;
    }
    Ok(())
}

/// `wp_set_object_terms( $object_id, $terms, $taxonomy, $append )`: the
/// term taxonomy IDs of `terms`. A text naming no term becomes a new term;
/// without `append`, the object's other terms of `taxonomy` are removed.
pub async fn wp_set_object_terms(
    write: &mut Write<'_>,
    object: u64,
    terms: &[TermRef<'_>],
    taxonomy: impl Into<TaxonomyRef<'_>>,
    append: bool,
) -> Result<Vec<u64>, TermError> {
    let taxonomy = taxonomy.into();
    let mut steps = Steps::new(write);
    let set = set_object_terms(&mut steps, object, terms, taxonomy, append).await;
    steps.finish(set)
}

pub(super) async fn set_object_terms(
    steps: &mut Steps<'_, '_, TermError>,
    object: u64,
    terms: &[TermRef<'_>],
    taxonomy: TaxonomyRef<'_>,
    append: bool,
) -> Result<Vec<u64>, TermError> {
    let old = if append {
        Vec::new()
    } else {
        step!(steps, object_terms(object, taxonomy.name()))
    };
    let (mut tt_ids, mut added) = (Vec::new(), Vec::new());
    // `term_exists()` gives IDs as strings, `wp_insert_term()` as integers.
    let mut given = Vec::new();
    for &term in terms.iter().filter(|term| !term.is_blank()) {
        let (ids, found) = match (existing(steps, taxonomy, term).await, term) {
            (Some(row), _) => (TermIds::from(&row), true),
            (None, TermRef::Id(_)) => continue,
            (None, TermRef::Text(text)) => (
                insert(steps, taxonomy, text, &TermArgs::default()).await?,
                false,
            ),
        };
        let tt_id = ids.term_taxonomy_id;
        tt_ids.push(tt_id);
        let told = match found {
            true => id_string(tt_id),
            false => id_value(tt_id),
        };
        if !step!(steps, has_relationship(object, tt_id)) {
            related(steps, "add_term_relationship", object, &told, taxonomy).await;
            step!(steps, add_relationship(object, tt_id));
            related(steps, "added_term_relationship", object, &told, taxonomy).await;
            added.push(tt_id);
        }
        given.push(told);
    }
    steps.run(async |w| count(w, &added, taxonomy).await).await;
    let old_tt_ids: Vec<Value> = old.iter().map(|&(_, tt_id)| id_value(tt_id)).collect();
    let gone = old.into_iter().filter(|(_, tt_id)| !tt_ids.contains(tt_id));
    let gone: Vec<TermRef<'_>> = gone.map(|(id, _)| TermRef::Id(id)).collect();
    remove_object_terms(steps, object, &gone, taxonomy).await;
    if fired("set_object_terms") {
        let terms = terms.iter().map(|term| match term {
            TermRef::Id(id) => id_value(*id),
            TermRef::Text(text) => Value::String(text.to_vec()),
        });
        let args = vec![
            id_value(object),
            list(terms.collect()),
            list(given),
            Value::String(taxonomy.name().as_bytes().to_vec()),
            Value::Bool(append),
            list(old_tt_ids),
        ];
        let fire = async |w: &mut Write<'_>| {
            do_action(w, "set_object_terms", args);
            Ok::<(), DbError>(())
        };
        steps.run(fire).await;
    }
    Ok(tt_ids)
}

fn id_value(id: u64) -> Value {
    Value::Int(id.cast_signed())
}

/// A PHP list.
fn list(items: Vec<Value>) -> Value {
    Value::Array((0..).map(Key::Int).zip(items).collect())
}

/// `wp_remove_object_terms( $object_id, $terms, $taxonomy )`: whether a
/// relationship was deleted.
pub async fn wp_remove_object_terms(
    write: &mut Write<'_>,
    object: u64,
    terms: &[TermRef<'_>],
    taxonomy: impl Into<TaxonomyRef<'_>>,
) -> Result<bool, TermError> {
    let taxonomy = taxonomy.into();
    let mut steps = Steps::new(write);
    let removed = remove_object_terms(&mut steps, object, terms, taxonomy).await;
    steps.finish(Ok(removed))
}

pub(super) async fn remove_object_terms(
    steps: &mut Steps<'_, '_, TermError>,
    object: u64,
    terms: &[TermRef<'_>],
    taxonomy: TaxonomyRef<'_>,
) -> bool {
    let mut tt_ids = Vec::new();
    // A text naming no term gives PHP a null ID, which matches nothing.
    for &term in terms.iter().filter(|term| !term.is_blank()) {
        if let Some(row) = existing(steps, taxonomy, term).await {
            tt_ids.push(row.term_taxonomy_id);
        }
    }
    if tt_ids.is_empty() {
        return false;
    }
    let told = id_strings(&tt_ids);
    related(steps, "delete_term_relationships", object, &told, taxonomy).await;
    let deleted = step!(steps, remove_relationships(object, &tt_ids));
    related(steps, "deleted_term_relationships", object, &told, taxonomy).await;
    steps.run(async |w| count(w, &tt_ids, taxonomy).await).await;
    deleted > 0
}

/// `wp_set_post_terms( $post_id, $terms, $taxonomy, $append )`: `None`
/// for post 0. A hierarchical taxonomy takes IDs only, as integers.
pub async fn wp_set_post_terms(
    write: &mut Write<'_>,
    post: u64,
    terms: TermList<'_>,
    taxonomy: impl Into<TaxonomyRef<'_>>,
    append: bool,
) -> Result<Option<Vec<u64>>, TermError> {
    let taxonomy = taxonomy.into();
    let mut steps = Steps::new(write);
    let set = set_post_terms(&mut steps, post, terms, taxonomy, append).await;
    steps.finish(set)
}

async fn set_post_terms(
    steps: &mut Steps<'_, '_, TermError>,
    post: u64,
    terms: TermList<'_>,
    taxonomy: TaxonomyRef<'_>,
    append: bool,
) -> Result<Option<Vec<u64>>, TermError> {
    if post == 0 {
        return Ok(None);
    }
    let mut list: Vec<TermRef<'_>> = match terms {
        TermList::Text(text) if is_empty_string(text) => Vec::new(),
        TermList::Text(text) => trim_commas(text)
            .split(|&b| b == b',')
            .map(TermRef::Text)
            .collect(),
        TermList::List(list) => list.to_vec(),
    };
    if taxonomy.hierarchical() {
        let mut ids = Vec::new();
        for term in list {
            // `intval()`; `term_exists()` takes the ID's absolute value.
            let id = match term {
                TermRef::Id(id) => id,
                TermRef::Text(text) => Value::String(text.to_vec()).to_int().unsigned_abs(),
            };
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        list = ids.into_iter().map(TermRef::Id).collect();
    }
    let set = set_object_terms(steps, post, &list, taxonomy, append).await;
    set.map(Some)
}

/// `trim( $terms, " \n\t\r\0\x0B," )`.
fn trim_commas(text: &[u8]) -> &[u8] {
    let strip = |b: &u8| b" \n\t\r\0\x0B,".contains(b);
    let start = text.iter().position(|b| !strip(b)).unwrap_or(text.len());
    let end = text
        .iter()
        .rposition(|b| !strip(b))
        .map_or(start, |i| i + 1);
    text.get(start..end).unwrap_or_default()
}

/// `wp_set_post_categories( $post_id, $post_categories, $append )`: no
/// categories give a post the default category. A single empty text
/// changes nothing (PHP's `true`, here `Some` of nothing).
pub async fn wp_set_post_categories(
    write: &mut Write<'_>,
    post: u64,
    categories: &[TermRef<'_>],
    append: bool,
) -> Result<Option<Vec<u64>>, TermError> {
    let mut steps = Steps::new(write);
    let default;
    let (list, append) = match categories {
        [] => match step!(steps, post(post)) {
            Some(row) if row.post_type == "post" && row.status != "auto-draft" => {
                default = step!(steps, option_value("default_category"));
                let id = default.as_deref().unwrap_or_default();
                (vec![TermRef::Text(id)], false)
            }
            _ => (Vec::new(), append),
        },
        [TermRef::Text([])] => return Ok(Some(Vec::new())),
        _ => (categories.to_vec(), append),
    };
    let list = TermList::List(&list);
    let set = set_post_terms(&mut steps, post, list, Taxonomy::Category.into(), append).await;
    steps.finish(set)
}
