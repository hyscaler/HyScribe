// SPDX-License-Identifier: AGPL-3.0-or-later

//! The term actions extensions are given (`created_term`, `edited_term`,
//! `delete_term` and their taxonomy's), with PHP's arguments.

use hyscribe_db::{DbError, TermRow, Write};
use hyscribe_phpser::{Key, Value, addslashes};

use super::{Taxonomy, TaxonomyRef, TermError};
use crate::Error;
use crate::actions::{do_action_at, fire, fired};
use crate::steps::Steps;

fn text(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn int(n: u64) -> Value {
    Value::Int(n.cast_signed())
}

/// An array of named values, in order.
fn array(entries: Vec<(&str, Value)>) -> Value {
    let entries = entries
        .into_iter()
        .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value));
    Value::Array(entries.collect())
}

/// `get_term()` of a row, as `wp_delete_term()` hands the deleted term on.
pub(super) fn wp_term(row: &TermRow, taxonomy: TaxonomyRef<'_>) -> Value {
    let properties = [
        ("term_id", int(row.term_id)),
        ("name", text(&row.name)),
        ("slug", text(&row.slug)),
        ("term_group", Value::Int(row.term_group)),
        ("term_taxonomy_id", int(row.term_taxonomy_id)),
        ("taxonomy", text(taxonomy.name().as_bytes())),
        ("description", text(&row.description)),
        ("parent", int(row.parent)),
        ("count", Value::Int(row.count)),
        ("filter", text(b"raw")),
    ];
    let properties = properties.map(|(name, value)| (Key::String(name.into()), value));
    Value::Object {
        class: b"WP_Term".to_vec(),
        properties: properties.into(),
    }
}

/// `get_taxonomy()` as the count's filter hands it on: a `WP_Taxonomy` with
/// its name, its object types and whether it is hierarchical.
pub(super) fn wp_taxonomy(taxonomy: TaxonomyRef<'_>) -> Value {
    let types = taxonomy.counted().into_iter().zip(0..);
    let types = types.map(|(name, n)| (Key::Int(n), text(name.as_bytes())));
    let properties = [
        ("name", text(taxonomy.name().as_bytes())),
        ("object_type", Value::Array(types.collect())),
        ("hierarchical", Value::Bool(taxonomy.hierarchical())),
    ];
    let properties = properties.map(|(name, value)| (Key::String(name.into()), value));
    Value::Object {
        class: b"WP_Taxonomy".to_vec(),
        properties: properties.into(),
    }
}

/// The action of a term's row `$hook( $id, $taxonomy, $args )`.
pub(super) async fn row<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    hook: &str,
    id: u64,
    taxonomy: TaxonomyRef<'_>,
    args: &Value,
) {
    if fired(hook) {
        let args = vec![int(id), text(taxonomy.name().as_bytes()), args.clone()];
        fire(steps, hook, args).await;
    }
}

/// `wp_insert_term()`'s `$args` as its actions see them: the defaults,
/// the name and taxonomy, sanitized for the database.
pub(super) fn inserted_args(
    taxonomy: TaxonomyRef<'_>,
    (name, description, slug): (&[u8], &[u8], &[u8]),
    (alias_of, parent): (&[u8], u64),
) -> Value {
    array(vec![
        ("alias_of", text(alias_of)),
        ("description", text(&addslashes(description))),
        ("parent", int(parent)),
        ("slug", given_slug(taxonomy, slug)),
        ("name", text(&addslashes(name))),
        ("taxonomy", text(taxonomy.name().as_bytes())),
        ("filter", text(b"db")),
    ])
}

/// `wp_update_term()`'s `$args` as its actions see them: the term's own
/// fields under the defaults, the given ones in their place.
pub(super) fn updated_args(
    term: &TermRow,
    taxonomy: TaxonomyRef<'_>,
    (name, description, slug): (&[u8], &[u8], &[u8]),
    (alias_of, parent, term_group): (&[u8], u64, i64),
) -> Value {
    array(vec![
        ("alias_of", text(alias_of)),
        ("description", text(&addslashes(description))),
        ("parent", int(parent)),
        ("slug", given_slug(taxonomy, slug)),
        ("term_id", int(term.term_id)),
        ("name", text(&addslashes(name))),
        ("term_group", Value::Int(term_group)),
        ("term_taxonomy_id", int(term.term_taxonomy_id)),
        ("taxonomy", text(taxonomy.name().as_bytes())),
        ("count", Value::Int(term.count)),
        ("filter", text(b"db")),
    ])
}

/// The `slug` argument: `wp_update_nav_menu_object()` gives a menu's none.
fn given_slug(taxonomy: TaxonomyRef<'_>, slug: &[u8]) -> Value {
    match taxonomy {
        TaxonomyRef::Core(Taxonomy::NavMenu) => Value::Null,
        _ => text(slug),
    }
}

/// The actions once a term is `created` or `edited`: that pair, then
/// `saved_term` and `saved_{$taxonomy}`, told whether it is an update.
pub(super) async fn saved<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    done: &str,
    ids: (Value, Value),
    taxonomy: TaxonomyRef<'_>,
    args: &Value,
) {
    let any = format!("{done}_term");
    let update = Value::Bool(done == "edited");
    let given = [args.clone()];
    pair(steps, (&any, done), ids.clone(), taxonomy, &given).await;
    let given = [update, args.clone()];
    pair(steps, ("saved_term", "saved"), ids, taxonomy, &given).await;
}

/// `pre_delete_term( $term, $taxonomy )`, before anything of it changes.
pub(super) async fn before_deletion<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    term: u64,
    taxonomy: TaxonomyRef<'_>,
) {
    let args = vec![int(term), text(taxonomy.name().as_bytes())];
    fire(steps, "pre_delete_term", args).await;
}

/// The actions of a term taxonomy's row alone, or of the rows of a deleted
/// term's children: `$hook( $tt_ids )`.
pub(super) async fn tt_ids<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    hook: &str,
    ids: &Value,
) {
    fire(steps, hook, vec![ids.clone()]).await;
}

/// The actions of an object's terms added or removed:
/// `$hook( $object_id, $tt_ids, $taxonomy )`.
pub(super) async fn related<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    hook: &str,
    object: u64,
    tt_ids: &Value,
    taxonomy: TaxonomyRef<'_>,
) {
    if fired(hook) {
        let args = vec![
            int(object),
            tt_ids.clone(),
            text(taxonomy.name().as_bytes()),
        ];
        fire(steps, hook, args).await;
    }
}

/// IDs as the database gives them to PHP, a list of strings.
pub(super) fn id_strings(ids: &[u64]) -> Value {
    let ids = ids.iter().zip(0..);
    Value::Array(ids.map(|(id, n)| (Key::Int(n), id_string(*id))).collect())
}

/// An ID as the database gives it to PHP.
pub(super) fn id_string(id: u64) -> Value {
    Value::String(id.to_string().into_bytes())
}

/// The pair of actions a term write fires, one of every taxonomy with the
/// taxonomy among its arguments, then `{$done}_{$taxonomy}`:
/// `( $term_id, $tt_id, [$taxonomy,] ...$more )`.
pub(super) async fn pair<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    (any, own): (&str, &str),
    (term_id, tt_id): (Value, Value),
    taxonomy: TaxonomyRef<'_>,
    more: &[Value],
) {
    let own = format!("{own}_{}", taxonomy.name());
    if !fired(any) && !fired(&own) {
        return;
    }
    let mut args = vec![
        term_id.clone(),
        tt_id.clone(),
        text(taxonomy.name().as_bytes()),
    ];
    args.extend_from_slice(more);
    fire(steps, any, args).await;
    let mut args = vec![term_id, tt_id];
    args.extend_from_slice(more);
    fire(steps, &own, args).await;
}

/// `delete_term`, with `core` run at priority 10 among its callbacks, then
/// `delete_{$taxonomy}`.
pub(super) async fn deleted<'w>(
    steps: &mut Steps<'_, 'w, TermError>,
    (term_id, tt_id): (Value, Value),
    taxonomy: TaxonomyRef<'_>,
    more: &[Value],
    core: impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>,
) {
    let delete_args = || {
        let mut args = vec![
            term_id.clone(),
            tt_id.clone(),
            text(taxonomy.name().as_bytes()),
        ];
        args.extend_from_slice(more);
        args
    };
    steps
        .run(async |w| do_action_at(w, "delete_term", delete_args, 10, core).await)
        .await;
    let own = format!("delete_{}", taxonomy.name());
    let mut args = vec![term_id, tt_id];
    args.extend_from_slice(more);
    fire(steps, &own, args).await;
}
