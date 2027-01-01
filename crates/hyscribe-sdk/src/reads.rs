// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Links and reads of posts, terms and users (SDK 0.6), the host's, by
//! WordPress's names: they answer in a request, on a page or before one.
//! A post is read of a type the extension may read, a term of a taxonomy
//! under `[taxonomies] read`, a user under `[users] profiles`, a user's own
//! meta under `[users] meta`. Arrays and objects come back as JSON.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::format::text;
use crate::{SdkError, Value, context};

/// An ID as the argument it crosses as; one past PHP's integers names
/// nothing, as the largest of them does.
fn id(id: u64) -> Value {
    Value::Int(i64::try_from(id).unwrap_or(i64::MAX))
}

/// A link PHP answers `false` for: none.
fn link(answer: Result<Value, SdkError>) -> Result<Option<String>, SdkError> {
    match answer? {
        Value::Bool(false) => Ok(None),
        link => text(Ok(link)).map(Some),
    }
}

/// A count PHP answers as a numeric string.
fn count(answer: Result<Value, SdkError>) -> Result<u64, SdkError> {
    let count = text(answer)?;
    let not_a_count = |_| SdkError::Failed(format!("{count:?} is not a count"));
    count.parse().map_err(not_a_count)
}

/// `get_permalink( $post )` of a post, a page or an attachment: none
/// where PHP answers `false`, for no such post.
pub fn get_permalink(post: u64) -> Result<Option<String>, SdkError> {
    link(context::get("get_permalink", &[id(post)]))
}

/// `get_term_link( $term, $taxonomy )`: none where PHP answers a
/// `WP_Error`, for no such term.
pub fn get_term_link(term: u64, taxonomy: &str) -> Result<Option<String>, SdkError> {
    link(context::get("get_term_link", &[id(term), taxonomy.into()]))
}

/// `get_author_posts_url( $author_id )`.
pub fn get_author_posts_url(author: u64) -> Result<String, SdkError> {
    text(context::get("get_author_posts_url", &[id(author)]))
}

/// `get_search_link( $query )` of a search that is not empty.
pub fn get_search_link(query: &str) -> Result<String, SdkError> {
    text(context::get("get_search_link", &[query.into()]))
}

/// `get_post_field( 'comment_status', $post )`: empty for no such post.
pub fn comment_status(post: u64) -> Result<String, SdkError> {
    let args = [Value::from("comment_status"), id(post)];
    text(context::get("get_post_field", &args))
}

/// `get_post_field( 'comment_count', $post )`: none for no such post.
pub fn comment_count(post: u64) -> Result<Option<u64>, SdkError> {
    let args = [Value::from("comment_count"), id(post)];
    let answer = context::get("get_post_field", &args);
    match answer {
        Ok(Value::Text(none)) if none.is_empty() => Ok(None),
        answer => count(answer).map(Some),
    }
}

/// `get_post_field( $field, $post )` of `post_title`, `post_excerpt`,
/// `post_content`, `post_name`, `post_mime_type`, the four dates, `to_ping`
/// or `pinged` of a post a visitor sees, as stored: empty for no such post.
/// `ping_status` is read as `comment_status` is, of any post of a type the
/// manifest reads.
pub fn get_post_field(field: &str, post: u64) -> Result<String, SdkError> {
    text(context::get("get_post_field", &[field.into(), id(post)]))
}

/// `the_title_attribute( array( 'post' => $post, 'echo' => false ) )` of a
/// post a visitor sees: none for no title.
pub fn the_title_attribute(post: u64) -> Result<Option<String>, SdkError> {
    match context::get("the_title_attribute", &[id(post)])? {
        Value::Null => Ok(None),
        title => text(Ok(title)).map(Some),
    }
}

/// `force_balance_tags( $text )`.
pub fn force_balance_tags(html: &str) -> Result<String, SdkError> {
    text(context::get("force_balance_tags", &[html.into()]))
}

/// `get_the_author_meta( $field, $user_id )` of `display_name`,
/// `user_nicename` or `user_url`, of `user_login` and `user_registered`
/// under `[users] logins`, and of user meta as [`get_user_meta`] reads it:
/// empty for no such user.
pub fn get_the_author_meta(field: &str, user: u64) -> Result<String, SdkError> {
    text(context::get(
        "get_the_author_meta",
        &[field.into(), id(user)],
    ))
}

/// What `the_author_meta( $field, $user_id )` prints: the same fields under
/// the same grants, through the `the_author_{$field}` filter as well.
pub fn the_author_meta(field: &str, user: u64) -> Result<String, SdkError> {
    text(context::get("the_author_meta", &[field.into(), id(user)]))
}

/// `get_user_meta( $user_id, $key, true )`: `description` and the contact
/// methods under `[users] profiles`, its own keys under `[users] meta`.
pub fn get_user_meta(user: u64, key: &str) -> Result<Value, SdkError> {
    context::get("get_user_meta", &[id(user), key.into(), Value::Bool(true)])
}

/// `count_user_posts( $userid, $post_types, true )`: the user's published
/// posts of those types.
pub fn count_user_posts(user: u64, post_types: &[&str]) -> Result<u64, SdkError> {
    let listed: Vec<String> = post_types.iter().map(|t| crate::json::string(t)).collect();
    let types = Value::Json(format!("[{}]", listed.join(",")));
    count(context::get(
        "count_user_posts",
        &[id(user), types, Value::Bool(true)],
    ))
}

/// `get_users( $args )`, `$args` as JSON: the users with published posts
/// (`has_published_posts` true or a list of post types), `number` of them
/// from 1 to 1000 from `offset`, by `orderby` (`login`, `ID` or
/// `display_name`) and `order`; each user's `ID`, `display_name`,
/// `user_nicename` and `user_url`.
///
/// Without `has_published_posts`, any user, under `[users] queries` and
/// while the person acting may list users (SDK 0.9): by `role`, `role__in`,
/// `role__not_in`, `include`, `exclude`, `search` in `search_columns`,
/// `orderby` (a column of the user, or `include`) and `order`; each user's
/// `roles` too, `user_login` and `user_registered` under `[users] logins`
/// and `user_email` under `[database] personal`. A search in one of these
/// columns, which `search` reads unless `search_columns` names others, or
/// an order by one, needs its permission; the order is by login unless
/// `orderby` names another. `fields` answers a column (`"ID"`,
/// `"display_name"`) as a list of strings, or a list of columns as an object
/// of strings for each user. A cron event, an activation, an upgrade and an
/// uninstall have no person acting and are denied.
pub fn get_users(args: &str) -> Result<Value, SdkError> {
    context::get("get_users", &[Value::Json(args.into())])
}

/// `new WP_User_Query( $args )` (SDK 0.9), `$args` as [`get_users`] takes
/// them under `[users] queries`: its `results`, and `total_users`, how many
/// users it selects without `number` and `offset`.
pub fn wp_user_query(args: &str) -> Result<Value, SdkError> {
    context::get("WP_User_Query", &[Value::Json(args.into())])
}

/// `get_the_terms( $post, $taxonomy )`: the terms, each with its
/// `term_id`, `name`, `slug`, `taxonomy`, `description`, `parent` and
/// `count`, or `Value::Bool( false )` for none.
pub fn get_the_terms(post: u64, taxonomy: &str) -> Result<Value, SdkError> {
    context::get("get_the_terms", &[id(post), taxonomy.into()])
}

/// `get_term( $term, $taxonomy )`: the term, `Value::Null` for none.
pub fn get_term(term: u64, taxonomy: &str) -> Result<Value, SdkError> {
    context::get("get_term", &[id(term), taxonomy.into()])
}

/// `get_terms( $args )`, `$args` as JSON: `taxonomy` (`category`,
/// `post_tag`, `post_format` or one an extension registered, each under
/// `[taxonomies] read`), `hide_empty`, `number` from 1 to 1000, `offset`,
/// `orderby`, `order`, `parent`, `child_of`, `include` (at most 1000 term
/// IDs), `search` (at most 200 bytes), `slug` and `name` (a string or a list
/// of at most 100, each of at most 200 bytes, a name of letters, digits,
/// `-_.,` and single spaces), `name__like` (at most 200 bytes) and
/// `fields` (`all` or `ids`).
pub fn get_terms(args: &str) -> Result<Value, SdkError> {
    context::get("get_terms", &[Value::Json(args.into())])
}

/// `get_term_children( $term, $taxonomy )` of a taxonomy under `[taxonomies]
/// read`: the IDs of the terms below `term` at any depth, each parent's
/// children before those under them, as a JSON list; none for a taxonomy
/// that is not hierarchical.
pub fn get_term_children(term: u64, taxonomy: &str) -> Result<Value, SdkError> {
    context::get("get_term_children", &[id(term), taxonomy.into()])
}

/// An answer that is a `bool`.
fn flag(answer: Result<Value, SdkError>) -> Result<bool, SdkError> {
    match answer? {
        Value::Bool(flag) => Ok(flag),
        other => Err(SdkError::Failed(format!("{other:?} is no bool"))),
    }
}

/// `taxonomy_exists( $taxonomy )` of a taxonomy under `[taxonomies] read`.
pub fn taxonomy_exists(taxonomy: &str) -> Result<bool, SdkError> {
    flag(context::get("taxonomy_exists", &[taxonomy.into()]))
}

/// `get_taxonomy( $taxonomy )` of a taxonomy under `[taxonomies] read`: its
/// `name`, `label`, `singular_name`, `object_type`, `hierarchical`,
/// `publicly_queryable` and `_builtin`, or `Value::Bool( false )` for none.
pub fn get_taxonomy(taxonomy: &str) -> Result<Value, SdkError> {
    context::get("get_taxonomy", &[taxonomy.into()])
}

/// `get_taxonomies( $args, $output )`, `$args` as JSON, of the taxonomies
/// under `[taxonomies] read` and its own: filtered by `object_type` (a
/// list of post types), `hierarchical`, `publicly_queryable` and
/// `_builtin`; `output` is `names` (an object of each name by itself, as
/// PHP's array is keyed) or `objects`, which [`get_taxonomy`] describes, by
/// name.
pub fn get_taxonomies(args: &str, output: &str) -> Result<Value, SdkError> {
    let args = [Value::Json(args.into()), output.into()];
    context::get("get_taxonomies", &args)
}

/// `get_object_taxonomies( $object_type, $output )`: the taxonomies of a
/// post type under `[taxonomies] read` and its own: a list of names, or the
/// objects [`get_taxonomies`] gives, by name.
pub fn get_object_taxonomies(object_type: &str, output: &str) -> Result<Value, SdkError> {
    context::get(
        "get_object_taxonomies",
        &[object_type.into(), output.into()],
    )
}

/// `get_post_type_object( $post_type )` of a type the manifest reads
/// (`[capabilities] post_types` and the core ones it names, or `post`, `page` and
/// `attachment`): its `name`, `label`, `public`, `publicly_queryable`,
/// `hierarchical`, `exclude_from_search` and `_builtin`, or `Value::Bool(
/// false )` for a type of the manifest that is not registered. A type the
/// manifest does not name is refused.
pub fn get_post_type_object(post_type: &str) -> Result<Value, SdkError> {
    context::get("get_post_type_object", &[post_type.into()])
}

/// `get_post_types( $args, $output )`, `$args` as JSON, of the post types
/// the manifest reads: filtered by the booleans `public`,
/// `publicly_queryable`, `hierarchical`, `exclude_from_search` and
/// `_builtin`; `output` is `names` (an object of each name by itself, as
/// PHP's array is keyed) or `objects`, which [`get_post_type_object`]
/// describes, by name.
pub fn get_post_types(args: &str, output: &str) -> Result<Value, SdkError> {
    let args = [Value::Json(args.into()), output.into()];
    context::get("get_post_types", &args)
}

/// `get_term_by( $field, $value, $taxonomy )` of `slug` (a string) or `id`
/// (a term ID): the term as [`get_term`] gives it, `Value::Bool( false )`
/// for none.
pub fn get_term_by(field: &str, value: &Value, taxonomy: &str) -> Result<Value, SdkError> {
    let args = [field.into(), value.clone(), taxonomy.into()];
    context::get("get_term_by", &args)
}
