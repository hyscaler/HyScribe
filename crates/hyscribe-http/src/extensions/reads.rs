// SPDX-License-Identifier: AGPL-3.0-or-later

//! The links and the reads of posts, terms and users an extension's
//! `context` answers anywhere in a request (SDK 0.6, ADR 0022), from the
//! code that builds them for HyScribe's own pages. The host has checked the
//! taxonomy and user grants; here a post is read of a readable type, a user
//! when public on the site, and a list up to its `number`.

use std::collections::{HashMap, HashSet};

use hyscribe_db::DbError;
use hyscribe_ext::lists::{MOST, UserColumn, UserFields, UserList, ascending, only, page};
use hyscribe_kses::{esc_attr, strip_tags};
use hyscribe_model::hooks::apply_filters;
use hyscribe_model::{
    ListedUser, Post, PostQuery, Term, TermQuery, User, UserField, UserOrder, UserQuery,
};
use hyscribe_phpser::{
    Key, Maybe, Value, is_empty_string, lookup, maybe_unserialize, php_trim, unserialize,
};
use hyscribe_render::attachment::post_status;
use hyscribe_render::balance::force_balance_tags;
use hyscribe_render::formatting::{sanitize_title, sanitize_user};
use hyscribe_render::permalinks::{
    author_posts_url, permalink, post_type_archive_link, search_link, term_link,
};
use hyscribe_render::post::the_title;
use hyscribe_render::site::Site as _;
use hyscribe_render::term_template::{TermArgs, keyed_terms, wp_term};
use hyscribe_render::types::Taxonomy;
use hyscribe_write::Read;
use std::time::Duration;
use tokio::runtime::Handle;

use super::UNSERVED;
use crate::Site;
use crate::admin::object;
use crate::extensions::user_can;
use crate::reads::Reads;

/// The `context.get` names answered over the request's site, off a page too.
pub(super) const NAMES: &[&str] = &[
    "get_permalink",
    "get_post_type_archive_link",
    "the_title_attribute",
    "force_balance_tags",
    "get_post_field",
    "get_term_link",
    "get_author_posts_url",
    "get_search_link",
    "get_the_author_meta",
    "the_author_meta",
    "get_user_meta",
    "count_user_posts",
    "get_users",
    "get_user_by",
    "get_the_terms",
    "get_term",
    "get_terms",
    "taxonomy_exists",
    "get_taxonomy",
    "is_taxonomy_hierarchical",
    "get_taxonomies",
    "get_object_taxonomies",
    "get_post_types",
    "get_post_type_object",
    "get_term_by",
    "get_term_children",
    "user_can",
];

/// What a read of a post answers when the extension may not read its type.
const UNREADABLE: &str = "the post's type is not in the manifest";

/// The post types whose links are built as PHP builds them, and whose
/// published posts make their authors public.
pub(super) const LINKED: [&str; 3] = ["post", "page", "attachment"];

/// The core taxonomies `get_terms()` lists as PHP does: those whose hierarchy
/// the host knows. The extensions' own are listed too.
const LISTED: [&str; 3] = ["category", "post_tag", "post_format"];

/// The taxonomies core registers that an extension may read, in the order
/// core registers them: name, label, singular label and whether
/// hierarchical. Their object type is `post`.
const CORE: [(&str, &str, &str, bool); 3] = [
    ("category", "Categories", "Category", true),
    ("post_tag", "Tags", "Tag", false),
    ("post_format", "Formats", "Format", false),
];

/// The post types core registers that an extension may read, in the order
/// core registers them: name, label, whether `publicly_queryable` and
/// whether hierarchical. All are public and in searches.
const CORE_TYPES: [(&str, &str, bool, bool); 3] = [
    ("post", "Posts", true, false),
    ("page", "Pages", false, true),
    ("attachment", "Media", true, false),
];

/// Which post types an extension may read.
type Readable<'a> = &'a (dyn Fn(&str) -> bool + Sync);

/// `name( ...$args )` of [`NAMES`] on `site`, read through `reads`.
pub(super) fn answer(
    (site, reads): (&Site, &Reads<'_>),
    name: &str,
    args: &[Value],
    readable: Readable<'_>,
) -> Result<Value, &'static str> {
    Ok(match (name, args) {
        ("get_permalink", [id]) => match post(reads, id, readable)? {
            Some(post)
                if LINKED.contains(&post.post_type.as_str())
                    || reads.post_types().iter().any(|k| k.name == post.post_type) =>
            {
                Value::String(permalink(reads, &post))
            }
            Some(_) => return Err(UNSERVED),
            None => Value::Bool(false),
        },
        ("get_post_type_archive_link", [Value::String(name)]) => {
            let link = post_type_archive_link(reads, &String::from_utf8_lossy(name));
            link.map_or(Value::Bool(false), Value::String)
        }
        ("get_post_field", [Value::String(field), id]) => {
            let post = post(reads, id, readable)?;
            let value = match &field[..] {
                b"comment_status" => post.map(|post| post.comment_status.into_bytes()),
                b"ping_status" => post.map(|post| post.ping_status.into_bytes()),
                b"comment_count" => post.map(|post| post.comment_count.to_string().into_bytes()),
                // The addresses to ping and already pinged are text of the post
                // as its content is: of a post a visitor sees.
                b"to_ping" => pings(site, reads, post)?.map(|pings| pings.0),
                b"pinged" => pings(site, reads, post)?.map(|pings| pings.1),
                field => shown(reads, post)?
                    .map(|post| match field {
                        b"post_title" => Ok(post.title),
                        b"post_excerpt" => Ok(post.excerpt),
                        b"post_content" => Ok(post.content),
                        b"post_name" => Ok(post.name),
                        b"post_mime_type" => Ok(post.mime_type.into_bytes()),
                        b"post_date" => Ok(post.date.into_bytes()),
                        b"post_date_gmt" => Ok(post.date_gmt.into_bytes()),
                        b"post_modified" => Ok(post.modified.into_bytes()),
                        b"post_modified_gmt" => Ok(post.modified_gmt.into_bytes()),
                        _ => Err(UNSERVED),
                    })
                    .transpose()?,
            };
            Value::String(value.unwrap_or_default())
        }
        // `the_title_attribute( array( 'post' => $id, 'echo' => false ) )`.
        // Null for no title, as its bare `return` answers.
        ("the_title_attribute", [id]) => {
            let title = shown(reads, post(reads, id, readable)?)?.map(|post| the_title(&post));
            match title.filter(|title| !title.is_empty()) {
                Some(title) => Value::String(esc_attr(&strip_tags(&title)).into_bytes()),
                None => Value::Null,
            }
        }
        ("force_balance_tags", [Value::String(text)]) => Value::String(force_balance_tags(text)),
        ("get_term_link", [id, Value::String(taxonomy)]) => {
            let taxonomy = String::from_utf8_lossy(taxonomy);
            match reads.term(positive(id)?, &taxonomy) {
                Some(term) => Value::String(term_link(reads, &taxonomy, &term)),
                None => Value::Bool(false),
            }
        }
        ("get_author_posts_url", [Value::Int(id)]) => {
            let author = u64::try_from(*id).ok();
            let public = || author.and_then(|id| public_user((site, reads), id));
            // A user who is not public links as user 0, which no site has.
            let shown = site.author_archives || public().is_some();
            Value::String(author_posts_url(reads, if shown { *id } else { 0 }))
        }
        ("get_search_link", [Value::String(search)]) if !search.is_empty() => {
            Value::String(search_link(reads, search))
        }
        ("get_the_author_meta" | "the_author_meta", [Value::String(field), id]) => {
            let value = author_meta((site, reads), field, positive(id)?)?;
            match name {
                "the_author_meta" => {
                    let hook = format!("the_author_{}", String::from_utf8_lossy(field));
                    Value::String(apply_filters(&hook, value, &[id]).to_php_string())
                }
                _ => value,
            }
        }
        ("get_user_meta", [id, Value::String(key), Value::Bool(true)]) => {
            let user = public_user((site, reads), positive(id)?);
            user_meta((site, reads), user.as_ref(), key)
        }
        // Published posts only, a query's default, as `$public_only` counts.
        ("count_user_posts", [id, types, Value::Bool(true)]) => {
            let author = positive(id)?;
            let query = PostQuery {
                post_types: post_types(types, readable)?,
                authors: vec![author],
                ..PostQuery::default()
            };
            let count = reads.wait(site.db.count_posts(&query));
            let (filtered, _) = hyscribe_model::hooks::filter_user_num_posts(
                count,
                author,
                &query.post_types,
                true,
            );
            Value::String(filtered.to_php_string())
        }
        // `WP_User::get_data_by()`: no user for an ID below 1.
        ("get_user_by", [Value::String(field), Value::Int(..=0)])
            if field.eq_ignore_ascii_case(b"id") =>
        {
            Value::Bool(false)
        }
        ("get_user_by", [Value::String(field), id]) if field.eq_ignore_ascii_case(b"id") => {
            match public_user((site, reads), positive(id)?) {
                Some(user) => public_profile(&user),
                None => Value::Bool(false),
            }
        }
        // `trim()`med, and a login as `sanitize_user()` leaves it.
        ("get_user_by", [Value::String(field), Value::String(value)]) => {
            let value = php_trim(value);
            let found = match &field[..] {
                _ if is_empty_string(value) => None,
                b"slug" => {
                    let asked = UserQuery {
                        nicenames: vec![value.to_vec()],
                        ..UserQuery::default()
                    };
                    reads
                        .wait(site.db.user_query(&asked))
                        .first()
                        .map(|user| user.id)
                }
                b"login" => by(reads, site, UserField::Login, &sanitize_user(value)),
                b"email" => by(reads, site, UserField::Email, value),
                _ => return Err(UNSERVED),
            };
            match found.and_then(|id| public_user((site, reads), id)) {
                Some(user) => public_profile(&user),
                None => Value::Bool(false),
            }
        }
        ("get_users", [Value::Array(asked)]) => {
            let query = user_query(asked, readable)?;
            let users = match shows_authors(site) {
                true => reads.wait(site.db.user_query(&query)),
                false => Vec::new(),
            };
            list(users.iter().map(public_profile))
        }
        ("get_the_terms", [id, Value::String(taxonomy)]) => {
            let taxonomy = String::from_utf8_lossy(taxonomy);
            let terms = match post(reads, id, readable)? {
                Some(post) => reads.post_terms(post.id, &taxonomy),
                None => Vec::new(),
            };
            match terms.is_empty() {
                true => Value::Bool(false),
                false => list(terms.iter().map(|term| wp_term(&taxonomy, term))),
            }
        }
        ("get_term", [id, Value::String(taxonomy)]) => {
            let taxonomy = String::from_utf8_lossy(taxonomy);
            let term = reads.term(positive(id)?, &taxonomy);
            term.map_or(Value::Null, |term| wp_term(&taxonomy, &term))
        }
        ("get_terms", [Value::Array(asked)]) => {
            let (args, ids) = term_args(reads, asked)?;
            let terms = keyed_terms(reads, &args);
            match ids {
                true => list(terms.iter().map(|(_, term)| int(term.id))),
                // The keys of PHP's array, which a list cut or thinned keeps.
                false => {
                    let keyed = |(key, term): &(usize, Term)| {
                        let key = i64::try_from(*key).unwrap_or(i64::MAX);
                        (Key::Int(key), wp_term(&args.taxonomy, term))
                    };
                    Value::Array(terms.iter().map(keyed).collect())
                }
            }
        }
        ("get_term_children", [Value::Int(id), Value::String(name)]) => {
            let taxonomy = known(reads, &String::from_utf8_lossy(name)).ok_or(UNSERVED)?;
            term_children(reads, *id, &taxonomy)
        }
        ("taxonomy_exists", [Value::String(name)]) => {
            Value::Bool(known(reads, &String::from_utf8_lossy(name)).is_some())
        }
        ("is_taxonomy_hierarchical", [Value::String(name)]) => Value::Bool(
            known(reads, &String::from_utf8_lossy(name)).is_some_and(|known| known.hierarchical),
        ),
        ("get_taxonomy", [Value::String(name)]) => {
            known(reads, &String::from_utf8_lossy(name)).map_or(Value::Bool(false), taxonomy_value)
        }
        ("get_taxonomies", [] | [_] | [_, _]) => {
            let filters = match args.first() {
                None => &[][..],
                Some(Value::Array(filters)) => filters,
                Some(_) => return Err(UNSERVED),
            };
            let mut kept = Vec::new();
            for each in taxonomies(reads) {
                if matches(&each, filters)? {
                    kept.push(each);
                }
            }
            output(kept, args.get(1), true)?
        }
        ("get_object_taxonomies", [Value::String(object)] | [Value::String(object), _]) => {
            let object = String::from_utf8_lossy(object);
            let of = taxonomies(reads)
                .into_iter()
                .filter(|known| known.object_types.iter().any(|kind| *kind == object));
            output(of.collect(), args.get(1), false)?
        }
        ("get_post_types", [] | [_] | [_, _]) => {
            let filters = match args.first() {
                None => &[][..],
                Some(Value::Array(filters)) => filters,
                Some(_) => return Err(UNSERVED),
            };
            let mut kept = Vec::new();
            for each in registered_types(reads)
                .into_iter()
                .filter(|t| readable(&t.name))
            {
                if type_matches(&each, filters)? {
                    kept.push(each);
                }
            }
            type_output(kept, args.get(1))?
        }
        // A type the extension may not read is refused, one that is none
        // alike, so that no answer shows which types a site has.
        ("get_post_type_object", [Value::String(name)]) => {
            let name = String::from_utf8_lossy(name);
            if !readable(&name) {
                return Err(UNREADABLE);
            }
            registered_types(reads)
                .into_iter()
                .find(|known| known.name == name)
                .map_or(Value::Bool(false), type_value)
        }
        // The `slug`, the `name` and the ID of a term, which `get_terms()` and
        // `get_term()` read the same way. Any other field finds none, as in
        // PHP, which also takes `Slug` for another field than `slug`.
        ("get_term_by", [Value::String(field), value, Value::String(taxonomy)]) => {
            let taxonomy = String::from_utf8_lossy(taxonomy);
            if known(reads, &taxonomy).is_none() {
                return Ok(Value::Bool(false));
            }
            let by = |query: TermQuery| reads.term_query(&query).into_iter().next();
            let found = match &field[..] {
                b"id" | b"ID" | b"term_id" => reads.term(positive(value)?, &taxonomy),
                b"slug" => {
                    let Value::String(slug) = value else {
                        return Err(UNSERVED);
                    };
                    // A slug is unique in its taxonomy, so one slug finds one
                    // term at most.
                    by(TermQuery {
                        taxonomy: taxonomy.clone().into_owned(),
                        slugs: vec![sanitize_title(slug)],
                        ..TermQuery::default()
                    })
                }
                b"name" => {
                    let Value::String(name) = value else {
                        return Err(UNSERVED);
                    };
                    plain_name(name)?;
                    by(term_by_name(&taxonomy, name))
                }
                b"term_taxonomy_id" => return Err(UNSERVED),
                _ => return Ok(Value::Bool(false)),
            };
            found.map_or(Value::Bool(false), |term| wp_term(&taxonomy, &term))
        }
        // No user, as ID 0 or less is, can do anything.
        ("user_can", [Value::Int(user), Value::String(_), ..]) if *user <= 0 => Value::Bool(false),
        ("user_can", [user, Value::String(capability), rest @ ..]) => {
            let user = positive(user)?;
            let capability = String::from_utf8_lossy(capability);
            let asked = match (&*capability, rest) {
                // Without a post, a post's capability is nobody's.
                (_, []) => Vec::new(),
                // A post's capability answers only for a post of a type the
                // extension may read that a visitor sees: any other post, as
                // one that is none, can be done nothing to, so what it asks
                // for does not show that the post is there.
                (cap, [id]) if POST_META.contains(&cap) => {
                    positive(id)?;
                    let seen = post(reads, id, readable).ok().flatten();
                    if seen.is_none_or(|post| post_status(reads, &post) != "publish") {
                        return Ok(Value::Bool(false));
                    }
                    vec![id.clone()]
                }
                // A user's: whether the user is there changes no answer.
                (cap, [id]) if USER_META.contains(&cap) => vec![int(positive(id)?)],
                _ => return Err(UNSERVED),
            };
            let now = (Handle::current(), crate::now());
            Value::Bool(user_can((site, now.0, now.1), user, (&capability, &asked)))
        }
        _ => return Err(UNSERVED),
    })
}

/// Fields `get_the_author_meta()` reads other than as the meta key of their
/// name: `wp_users` columns, their short names and `WP_User`'s renamed keys.
const NOT_META: [&[u8]; 13] = [
    b"ID",
    b"id",
    b"user_firstname",
    b"user_lastname",
    b"user_description",
    b"user_pass",
    b"user_email",
    b"user_activation_key",
    b"user_status",
    b"pass",
    b"email",
    b"activation_key",
    b"status",
];

/// `get_the_author_meta( $field, $id )` of a public user, empty for a hidden
/// one, through the `get_the_author_{$field}` filter.
fn author_meta(
    (site, reads): (&Site, &Reads<'_>),
    field: &[u8],
    id: u64,
) -> Result<Value, &'static str> {
    let user = public_user((site, reads), id);
    let column =
        |value: fn(User) -> Vec<u8>| Value::String(user.clone().map(value).unwrap_or_default());
    let field = match field {
        b"login" | b"nicename" | b"url" | b"registered" => [b"user_", field].concat(),
        _ => field.to_vec(),
    };
    let value = match &field[..] {
        b"display_name" => column(|user| user.display_name),
        b"user_nicename" => column(|user| user.nicename),
        b"user_url" => column(|user| user.url),
        b"user_login" => column(|user| user.login),
        b"user_registered" => {
            let since = |user: &User| reads.wait(site.db.user_registered(user.id));
            Value::String(user.as_ref().map_or_else(String::new, since).into_bytes())
        }
        field if NOT_META.contains(&field) => return Err(UNSERVED),
        key => user_meta((site, reads), user.as_ref(), key),
    };
    let hook = format!("get_the_author_{}", String::from_utf8_lossy(&field));
    Ok(apply_filters(&hook, value, &[&id, &id]))
}

/// `get_user_meta( $id, $key, true )` of a public user: the first value
/// unserialized, `''` for none and for a hidden user alike.
fn user_meta((site, reads): (&Site, &Reads<'_>), user: Option<&User>, key: &[u8]) -> Value {
    let key = String::from_utf8_lossy(key);
    let stored = user.and_then(|user| reads.wait(site.db.user_meta(user.id, &key)));
    match stored.as_deref().map(maybe_unserialize) {
        None => Value::String(Vec::new()),
        Some(Maybe::Plain(value)) => Value::String(value.to_vec()),
        Some(Maybe::Value(value)) => value,
        Some(Maybe::Invalid(_)) => Value::Bool(false),
    }
}

/// An ID above zero; the global post, term or user of none is not served.
fn positive(id: &Value) -> Result<u64, &'static str> {
    match id {
        Value::Int(id) if *id > 0 => Ok(id.unsigned_abs()),
        _ => Err(UNSERVED),
    }
}

fn int(n: u64) -> Value {
    Value::Int(i64::try_from(n).unwrap_or(i64::MAX))
}

fn list(values: impl Iterator<Item = Value>) -> Value {
    let entries = (0_i64..).zip(values);
    Value::Array(entries.map(|(n, value)| (Key::Int(n), value)).collect())
}

/// Whether the site shows visitors the authors of its published posts:
/// through the users endpoint (`REST_PUBLIC_USERS`) or author archives.
fn shows_authors(site: &Site) -> bool {
    site.public_users || site.author_archives
}

/// The user `id` when public on the site: any user where author archives
/// are served, else an author of a published post where it shows authors.
fn public_user((site, reads): (&Site, &Reads<'_>), id: u64) -> Option<User> {
    let types = LINKED.map(|name| (name.to_string(), false));
    let author = || shows_authors(site) && reads.wait(site.db.has_posts(id, &types));
    let public = site.author_archives || author();
    reads.user(id).filter(|_| public)
}

/// The ID of the user whose `field` is `value`, the first by ID.
fn by(reads: &Reads<'_>, site: &Site, field: UserField, value: &[u8]) -> Option<u64> {
    let found = reads.wait(site.db.credentials(field, value));
    found.map(|found| found.id)
}

/// The post `id`, none when there is none.
fn post(
    reads: &Reads<'_>,
    id: &Value,
    readable: Readable<'_>,
) -> Result<Option<Post>, &'static str> {
    match reads.post(positive(id)?) {
        Some(post) if !readable(&post.post_type) => Err(UNREADABLE),
        post => Ok(post),
    }
}

/// A post a visitor sees: published, an attachment by its parent's status.
fn shown(reads: &Reads<'_>, post: Option<Post>) -> Result<Option<Post>, &'static str> {
    match post {
        Some(post) if post_status(reads, &post) != "publish" => Err(HIDDEN),
        post => Ok(post),
    }
}

/// The `to_ping` and `pinged` columns of a post.
type PingColumns = (Vec<u8>, Vec<u8>);

/// `to_ping` and `pinged` of a post a visitor sees.
fn pings(
    site: &Site,
    reads: &Reads<'_>,
    post: Option<Post>,
) -> Result<Option<PingColumns>, &'static str> {
    let Some(post) = shown(reads, post)? else {
        return Ok(None);
    };
    Ok(reads.wait(site.db.post_pings(post.id)))
}

/// The capabilities of a post that take its ID, which `user_can()` answers
/// for a post of a type the extension may read.
const POST_META: [&str; 8] = [
    "edit_post",
    "delete_post",
    "read_post",
    "publish_post",
    "edit_page",
    "delete_page",
    "read_page",
    "publish_page",
];

/// The capabilities of a user that take the user's ID, which map to the
/// capability of all users whether or not the user exists.
const USER_META: [&str; 4] = ["edit_user", "delete_user", "promote_user", "remove_user"];

/// A term name that the filters of `sanitize_term_field()` leave as it is:
/// letters, digits and `-_.,` with single spaces inside.
pub(super) fn plain_name(name: &[u8]) -> Result<(), &'static str> {
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"-_.,".contains(byte);
    let spaced = name.split(|byte| *byte == b' ');
    match name.is_empty()
        || spaced
            .clone()
            .all(|word| !word.is_empty() && word.iter().all(plain))
    {
        true => Ok(()),
        false => Err(UNSERVED),
    }
}

/// The query of `get_term_by( 'name', ... )`: one row, as PHP asks for,
/// since names repeat within a taxonomy.
fn term_by_name(taxonomy: &str, name: &[u8]) -> TermQuery {
    TermQuery {
        taxonomy: taxonomy.into(),
        names: vec![name.to_vec()],
        limit: Some(1),
        ..TermQuery::default()
    }
}

/// A taxonomy as `get_taxonomy()` answers it.
struct Known {
    name: String,
    label: Vec<u8>,
    singular: Vec<u8>,
    object_types: Vec<String>,
    hierarchical: bool,
    queryable: bool,
    builtin: bool,
}

/// The taxonomies `get_taxonomies()` lists, in the order they are
/// registered: those of [`CORE`], then the extensions'.
fn taxonomies(reads: &Reads<'_>) -> Vec<Known> {
    let core = CORE.map(|(name, label, singular, hierarchical)| Known {
        name: name.into(),
        label: label.into(),
        singular: singular.into(),
        object_types: vec!["post".into()],
        hierarchical,
        queryable: true,
        builtin: true,
    });
    let registered = |taxonomy: &Taxonomy| Known {
        name: taxonomy.name.clone(),
        label: taxonomy.label.clone(),
        singular: taxonomy.singular.clone(),
        object_types: taxonomy.object_types.clone(),
        hierarchical: taxonomy.hierarchical,
        queryable: taxonomy.queryable,
        builtin: false,
    };
    let own = reads.taxonomies().iter().map(registered);
    core.into_iter().chain(own).collect()
}

/// The taxonomy `name`, none when none is registered.
fn known(reads: &Reads<'_>, name: &str) -> Option<Known> {
    taxonomies(reads)
        .into_iter()
        .find(|known| known.name == name)
}

/// `get_taxonomy( $name )`, null for none.
pub(crate) fn taxonomy_object(reads: &Reads<'_>, name: &str) -> Value {
    known(reads, name).map_or(Value::Null, taxonomy_value)
}

/// The taxonomy as the fields of `WP_Taxonomy` the host reads: its
/// `label` and `singular_name` are those of its `labels`.
fn taxonomy_value(taxonomy: Known) -> Value {
    let types = taxonomy.object_types.iter();
    let types = list(types.map(|kind| Value::String(kind.clone().into_bytes())));
    object(vec![
        ("name", Value::String(taxonomy.name.into_bytes())),
        ("label", Value::String(taxonomy.label)),
        ("singular_name", Value::String(taxonomy.singular)),
        ("object_type", types),
        ("hierarchical", Value::Bool(taxonomy.hierarchical)),
        ("publicly_queryable", Value::Bool(taxonomy.queryable)),
        ("_builtin", Value::Bool(taxonomy.builtin)),
    ])
}

/// `wp_filter_object_list( $wp_taxonomies, $args, 'and' )` for the fields
/// of [`taxonomy_value`] a list may filter by, as booleans or, for
/// `object_type`, a list of names.
fn matches(taxonomy: &Known, filters: &[(Key, Value)]) -> Result<bool, &'static str> {
    for (key, wanted) in filters {
        let Key::String(key) = key else {
            return Err(UNSERVED);
        };
        let held = match (&key[..], wanted) {
            (b"hierarchical", Value::Bool(wanted)) => taxonomy.hierarchical == *wanted,
            (b"publicly_queryable", Value::Bool(wanted)) => taxonomy.queryable == *wanted,
            (b"_builtin", Value::Bool(wanted)) => taxonomy.builtin == *wanted,
            (b"object_type", Value::Array(wanted)) => {
                let wanted: Vec<Vec<u8>> = wanted
                    .iter()
                    .map(|(_, kind)| kind.to_php_string())
                    .collect();
                let held: Vec<&[u8]> = taxonomy.object_types.iter().map(String::as_bytes).collect();
                wanted == held
            }
            _ => return Err(UNSERVED),
        };
        if !held {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A list of taxonomies as `$output` asks for it: their names, or their
/// fields by name. `get_taxonomies()` keeps the names as the keys of its
/// names too, as `wp_list_pluck()` keeps them; `get_object_taxonomies()`
/// lists them.
fn output(list_of: Vec<Known>, output: Option<&Value>, keyed: bool) -> Result<Value, &'static str> {
    let name = |known: &Known| Value::String(known.name.clone().into_bytes());
    let key = |known: &Known| Key::String(known.name.clone().into_bytes());
    match output.map(Value::to_php_string).as_deref() {
        None | Some(b"names") if keyed => Ok(Value::Array(
            list_of
                .iter()
                .map(|known| (key(known), name(known)))
                .collect(),
        )),
        None | Some(b"names") => Ok(list(list_of.iter().map(name))),
        Some(b"objects") => Ok(Value::Array(
            list_of
                .into_iter()
                .map(|known| (key(&known), taxonomy_value(known)))
                .collect(),
        )),
        Some(_) => Err(UNSERVED),
    }
}

/// A post type as `get_post_type_object()` answers it.
struct KnownType {
    name: String,
    label: Vec<u8>,
    public: bool,
    queryable: bool,
    hierarchical: bool,
    searchable: bool,
    builtin: bool,
}

/// The post types `get_post_types()` lists, in the order they are
/// registered: those of [`CORE_TYPES`], then the extensions'.
fn registered_types(reads: &Reads<'_>) -> Vec<KnownType> {
    let core = CORE_TYPES.map(|(name, label, queryable, hierarchical)| KnownType {
        name: name.into(),
        label: label.into(),
        public: true,
        queryable,
        hierarchical,
        searchable: true,
        builtin: true,
    });
    let own = reads.post_types().iter().map(|kind| KnownType {
        name: kind.name.clone(),
        label: kind.label.clone(),
        public: kind.public,
        queryable: kind.queryable,
        hierarchical: kind.hierarchical,
        searchable: !kind.exclude_from_search,
        builtin: false,
    });
    core.into_iter().chain(own).collect()
}

/// The post type as the fields of `WP_Post_Type` the host reads.
fn type_value(kind: KnownType) -> Value {
    object(vec![
        ("name", Value::String(kind.name.into_bytes())),
        ("label", Value::String(kind.label)),
        ("public", Value::Bool(kind.public)),
        ("publicly_queryable", Value::Bool(kind.queryable)),
        ("hierarchical", Value::Bool(kind.hierarchical)),
        ("exclude_from_search", Value::Bool(!kind.searchable)),
        ("_builtin", Value::Bool(kind.builtin)),
    ])
}

/// `wp_filter_object_list( $wp_post_types, $args, 'and' )` for the boolean
/// fields of [`type_value`].
fn type_matches(kind: &KnownType, filters: &[(Key, Value)]) -> Result<bool, &'static str> {
    for (key, wanted) in filters {
        let (Key::String(key), Value::Bool(wanted)) = (key, wanted) else {
            return Err(UNSERVED);
        };
        let held = match &key[..] {
            b"public" => kind.public,
            b"publicly_queryable" => kind.queryable,
            b"hierarchical" => kind.hierarchical,
            b"exclude_from_search" => !kind.searchable,
            b"_builtin" => kind.builtin,
            _ => return Err(UNSERVED),
        };
        if held != *wanted {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A list of post types as `$output` asks for it, `names` or `objects`,
/// both keyed by name as PHP keys them.
fn type_output(kinds: Vec<KnownType>, output: Option<&Value>) -> Result<Value, &'static str> {
    let key = |kind: &KnownType| Key::String(kind.name.clone().into_bytes());
    match output.map(Value::to_php_string).as_deref() {
        None | Some(b"names") => Ok(Value::Array(
            kinds
                .iter()
                .map(|kind| (key(kind), Value::String(kind.name.clone().into_bytes())))
                .collect(),
        )),
        Some(b"objects") => Ok(Value::Array(
            kinds
                .into_iter()
                .map(|kind| (key(&kind), type_value(kind)))
                .collect(),
        )),
        Some(_) => Err(UNSERVED),
    }
}

/// What a read of a post a visitor does not see answers.
const HIDDEN: &str = "a visitor does not see the post";

/// A post type or a list of them, each one the extension may read.
fn post_types(asked: &Value, readable: Readable<'_>) -> Result<Vec<String>, &'static str> {
    let names: Vec<&Value> = match asked {
        Value::Array(names) if !names.is_empty() => names.iter().map(|(_, name)| name).collect(),
        Value::String(_) => vec![asked],
        _ => return Err(UNSERVED),
    };
    let name = |name: &Value| match name {
        Value::String(name) => Ok(String::from_utf8_lossy(name).into_owned()),
        _ => Err(UNSERVED),
    };
    let types: Vec<String> = names
        .into_iter()
        .map(name)
        .collect::<Result<_, &'static str>>()?;
    match types.iter().all(|name| readable(name)) {
        true => Ok(types),
        false => Err(UNREADABLE),
    }
}

/// What an author archive shows of a user: never the address, the
/// password hash, the keys or the sign in name.
fn public_profile(user: &User) -> Value {
    object(vec![
        ("ID", int(user.id)),
        ("display_name", Value::String(user.display_name.clone())),
        ("user_nicename", Value::String(user.nicename.clone())),
        ("user_url", Value::String(user.url.clone())),
    ])
}

/// `get_users( $args )` of the users with published posts, the only users
/// listed without `[users] queries`, by `orderby` (`login`, `ID` or
/// `display_name`) and `order`.
fn user_query(asked: &[(Key, Value)], readable: Readable<'_>) -> Result<UserQuery, &'static str> {
    let served = [
        "has_published_posts",
        "number",
        "offset",
        "orderby",
        "order",
    ];
    only(asked, &served)?;
    let get = |name| lookup(asked, name);
    let published = match get("has_published_posts") {
        Some(Value::Bool(true)) => LINKED.map(String::from).to_vec(),
        Some(types @ Value::Array(_)) => post_types(types, readable)?,
        _ => return Err("users are listed with has_published_posts"),
    };
    let order = match get("orderby").map(Value::to_php_string).as_deref() {
        None | Some(b"login" | b"user_login") => UserOrder::Login,
        Some(b"ID" | b"id") => UserOrder::Id,
        Some(b"display_name" | b"name") => UserOrder::DisplayName,
        Some(_) => return Err(UNSERVED),
    };
    let (number, offset) = page(asked)?;
    Ok(UserQuery {
        published: Some(published),
        order: (order, !ascending(get("order"))),
        limit: Some(number),
        offset,
        ..UserQuery::default()
    })
}

/// The users `asked` for, for a person who may list users: as `get_users()`
/// answers them, or with the total as `WP_User_Query` holds them.
pub(super) async fn listed(mut read: Read<'_, '_>, asked: UserList) -> Result<Value, DbError> {
    let (counted, time) = (asked.counted, asked.time);
    let (users, total) = found(&mut read, asked.query.clone(), counted, time).await?;
    let users = match &asked.fields {
        UserFields::Column(name) => list(users.iter().map(|user| column(user, *name))),
        UserFields::Columns(names) => list(users.iter().map(|user| columns(user, names))),
        fields @ (UserFields::All | UserFields::ById) => {
            let roles = format!("{}user_roles", read.prefix());
            let defined = match &mut read {
                Read::Shadow(db) => db.option(&roles).await,
                Read::Action(write) => write.option_value(&roles).await,
            };
            let defined = entries(defined?);
            let shown = users
                .iter()
                .map(|user| (user.id, account(user, &defined, (asked.login, asked.email))));
            match fields {
                UserFields::ById => {
                    let by_id = shown.map(|(id, user)| (Key::Int(id.cast_signed()), user));
                    Value::Array(by_id.collect())
                }
                _ => list(shown.map(|(_, user)| user)),
            }
        }
    };
    Ok(match counted {
        true => object(vec![("results", users), ("total_users", int(total))]),
        false => users,
    })
}

/// A user's `column` as the database answers it, the ID a string too.
fn column(user: &ListedUser, column: UserColumn) -> Value {
    Value::String(match column {
        UserColumn::Id => user.id.to_string().into_bytes(),
        UserColumn::Login => user.login.clone(),
        UserColumn::Nicename => user.nicename.clone(),
        UserColumn::Email => user.email.clone(),
        UserColumn::Url => user.url.clone(),
        UserColumn::Registered => user.registered.clone().into_bytes(),
        UserColumn::DisplayName => user.display_name.clone(),
    })
}

/// The object `fields` as an array gives for a user: the columns in order,
/// and the ID again as `id`.
fn columns(user: &ListedUser, names: &[UserColumn]) -> Value {
    let mut fields: Vec<_> = names
        .iter()
        .map(|name| (name.name(), column(user, *name)))
        .collect();
    if names.contains(&UserColumn::Id) {
        fields.push(("id", column(user, UserColumn::Id)));
    }
    object(fields)
}

/// The users `query` lists, and with `counted` how many it has.
pub(super) async fn found(
    read: &mut Read<'_, '_>,
    query: UserQuery,
    counted: bool,
    time: Duration,
) -> Result<(Vec<ListedUser>, u64), DbError> {
    let query = UserQuery {
        caps_key: format!("{}capabilities", read.prefix()),
        ..query
    };
    let mut found = match read {
        Read::Shadow(db) => db.listed_users(&query, counted, time).await?,
        Read::Action(write) => write.listed_users(&query, counted, time).await?,
    };
    // The database compares without case; the role is the exact one.
    let only = |user: &ListedUser| {
        query
            .only
            .iter()
            .any(|caps| caps.as_bytes() == user.capabilities)
    };
    found.0.retain(|user| query.only.is_empty() || only(user));
    Ok(found)
}

/// A user as a list for who may list users tells of them: the profile and
/// the names of their roles, and where granted the sign in name with when
/// they registered, and the address; never the password hash, a key, a
/// session or a capability.
fn account(user: &ListedUser, defined: &[(Key, Value)], (login, email): (bool, bool)) -> Value {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let mut fields = vec![
        ("ID", int(user.id)),
        ("display_name", text(&user.display_name)),
        ("user_nicename", text(&user.nicename)),
        ("user_url", text(&user.url)),
    ];
    let registered = || ("user_registered", text(user.registered.as_bytes()));
    fields.extend(login.then(registered));
    let roles = role_names(Some(user.capabilities.clone()), defined);
    fields.push(("roles", roles));
    if login {
        fields.push(("user_login", text(&user.login)));
    }
    if email {
        fields.push(("user_email", text(&user.email)));
    }
    object(fields)
}

/// The array a stored value holds, empty for any other.
pub(super) fn entries(stored: Option<Vec<u8>>) -> Vec<(Key, Value)> {
    match unserialize(&stored.unwrap_or_default()) {
        Some(Value::Array(entries)) => entries,
        _ => Vec::new(),
    }
}

/// `WP_User->roles` of the capabilities meta `caps`: those of its names that
/// are roles `defined` on the site, held or not, as WordPress 7.2 reads them.
pub(super) fn role_names(caps: Option<Vec<u8>>, defined: &[(Key, Value)]) -> Value {
    let roles = entries(caps).into_iter().map(|(role, _)| role);
    let roles = roles.filter(|role| defined.iter().any(|(known, _)| known == role));
    list(roles.map(|role| Value::String(role.to_php_string())))
}

/// The most bytes of a search, a name or a slug: no column holds more.
const MOST_TEXT: usize = 200;

/// The most names or slugs one `get_terms()` call lists.
const MOST_NAMES: usize = 100;

/// A search, a name or a slug a term is compared with: UTF-8 within a
/// column's width.
fn term_text(text: &[u8]) -> Result<&str, &'static str> {
    let text = std::str::from_utf8(text).map_err(|_| UNSERVED)?;
    (text.len() <= MOST_TEXT).then_some(text).ok_or(UNSERVED)
}

/// The strings of a `name` or a `slug`, `(array) $value` of one, or a list of
/// at most [`MOST_NAMES`]; none for what `empty()` takes for no argument.
fn texts(value: Option<&Value>) -> Result<Vec<&[u8]>, &'static str> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(text)) if is_empty_string(text) => Ok(Vec::new()),
        Some(Value::String(text)) => Ok(vec![text]),
        Some(Value::Array(items)) if items.len() <= MOST_NAMES => items
            .iter()
            .map(|(_, item)| match item {
                Value::String(text) => Ok(&text[..]),
                _ => Err(UNSERVED),
            })
            .collect(),
        Some(_) => Err(UNSERVED),
    }
}

/// `get_term_children( $id, $taxonomy )` of a taxonomy, the IDs below `id`.
fn term_children(reads: &Reads<'_>, id: i64, taxonomy: &Known) -> Value {
    let terms = match taxonomy.hierarchical {
        true => reads.taxonomy_terms(&taxonomy.name),
        false => Vec::new(),
    };
    let tree: Vec<(u64, u64)> = terms.iter().map(|term| (term.id, term.parent)).collect();
    // No term has the parent 0 or less, where PHP's hierarchy keeps none.
    let found = descendants(u64::try_from(id).unwrap_or(0), tree);
    list(found.into_iter().map(int))
}

/// The terms below `id` of a tree of `(id, parent)` pairs: each parent's
/// children, in the order of their IDs, before those under them. A loop of
/// parents is cut where it returns to a term seen.
fn descendants(id: u64, mut tree: Vec<(u64, u64)>) -> Vec<u64> {
    tree.sort_unstable();
    let mut kids: HashMap<u64, Vec<u64>> = HashMap::new();
    for (term, parent) in tree.into_iter().filter(|&(_, parent)| parent > 0) {
        kids.entry(parent).or_default().push(term);
    }
    let mut found: Vec<u64> = Vec::new();
    let mut seen = HashSet::from([id]);
    let mut open: Vec<std::slice::Iter<'_, u64>> = Vec::new();
    if let Some(direct) = kids.get(&id) {
        found.extend(direct);
        open.push(direct.iter());
    }
    while let Some(level) = open.last_mut() {
        let Some(&child) = level.next() else {
            open.pop();
            continue;
        };
        if let Some(direct) = kids.get(&child).filter(|_| seen.insert(child)) {
            found.extend(direct);
            open.push(direct.iter());
        }
    }
    found
}

/// `get_terms( $args )` of one taxonomy of [`LISTED`] or one an extension
/// registered, and whether its `fields` asks for IDs.
fn term_args(reads: &Reads<'_>, asked: &[(Key, Value)]) -> Result<(TermArgs, bool), &'static str> {
    let served = [
        "taxonomy",
        "hide_empty",
        "number",
        "offset",
        "orderby",
        "order",
        "fields",
        "parent",
        "child_of",
        "include",
        "search",
        "slug",
        "name",
        "name__like",
    ];
    only(asked, &served)?;
    let get = |name| lookup(asked, name);
    let taxonomy = match get("taxonomy") {
        Some(Value::String(name)) => name,
        Some(Value::Array(names)) => match names.as_slice() {
            [(_, Value::String(name))] => name,
            _ => return Err(UNSERVED),
        },
        _ => return Err(UNSERVED),
    };
    let taxonomy = String::from_utf8_lossy(taxonomy).into_owned();
    let registered = || reads.taxonomies().iter().any(|own| own.name == taxonomy);
    if !LISTED.contains(&taxonomy.as_str()) && !registered() {
        return Err(UNSERVED);
    }
    let ids = match get("fields").map(Value::to_php_string).as_deref() {
        None | Some(b"all") => false,
        Some(b"ids") => true,
        Some(_) => return Err(UNSERVED),
    };
    // `'' !== $parent` sets one; an ID only.
    let parent = match get("parent") {
        None => None,
        Some(Value::String(parent)) if parent.is_empty() => None,
        Some(Value::Int(parent)) => Some(*parent),
        Some(_) => return Err(UNSERVED),
    };
    // Terms by ID, at most as many as a list holds.
    let include = match get("include") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(ids)) if i64::try_from(ids.len()).is_ok_and(|n| n <= MOST) => {
            let id = |(_, id): &(Key, Value)| positive(id);
            ids.iter().map(id).collect::<Result<_, _>>()?
        }
        Some(_) => return Err(UNSERVED),
    };
    let (number, offset) = page(asked)?;
    // `! empty( $args['search'] )`, of at most a column's width.
    let contained = |name| match get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if is_empty_string(text) => Ok(None),
        Some(Value::String(text)) => Ok(Some(term_text(text)?.to_string())),
        Some(_) => Err(UNSERVED),
    };
    let (search, name_like) = (contained("search")?, contained("name__like")?);
    let child_of = match get("child_of") {
        None | Some(Value::Null) => 0,
        Some(Value::Int(id)) => *id,
        Some(_) => return Err(UNSERVED),
    };
    let slugs = texts(get("slug"))?;
    let slugs = slugs
        .into_iter()
        .map(|slug| Ok(sanitize_title(term_text(slug)?.as_bytes())));
    let names = texts(get("name"))?;
    let names = names.into_iter().map(|name| {
        plain_name(term_text(name)?.as_bytes())?;
        Ok(name.to_vec())
    });
    let args = TermArgs {
        include,
        exclude: Vec::new(),
        taxonomy,
        parent,
        child_of,
        search,
        name_like,
        slugs: slugs.collect::<Result<_, &'static str>>()?,
        names: names.collect::<Result<_, &'static str>>()?,
        number,
        offset,
        order: get("order")
            .cloned()
            .unwrap_or(Value::String(b"ASC".to_vec())),
        orderby: get("orderby").map_or(b"name".to_vec(), Value::to_php_string),
        hide_empty: get("hide_empty").is_none_or(|hide| !hide.is_empty()),
    };
    Ok((args, ids))
}

#[cfg(test)]
mod tests;

/// A post as `WP_Post` holds its fields, for the extension of a copy.
pub(super) fn wp_post(post: &Post) -> Value {
    let text = |bytes: &[u8]| Value::String(bytes.to_vec());
    let fields = [
        ("ID", int(post.id)),
        ("post_author", int(post.author)),
        ("post_date", text(post.date.as_bytes())),
        ("post_date_gmt", text(post.date_gmt.as_bytes())),
        ("post_content", text(&post.content)),
        ("post_title", text(&post.title)),
        ("post_excerpt", text(&post.excerpt)),
        ("post_status", text(post.status.as_bytes())),
        ("comment_status", text(post.comment_status.as_bytes())),
        ("ping_status", text(post.ping_status.as_bytes())),
        ("post_password", text(&post.password)),
        ("post_name", text(&post.name)),
        ("post_modified", text(post.modified.as_bytes())),
        ("post_modified_gmt", text(post.modified_gmt.as_bytes())),
        ("post_parent", int(post.parent)),
        ("menu_order", Value::Int(post.menu_order)),
        ("post_type", text(post.post_type.as_bytes())),
        ("post_mime_type", text(post.mime_type.as_bytes())),
    ];
    let keyed = |(key, value): (&str, Value)| (Key::String(key.as_bytes().to_vec()), value);
    Value::Array(fields.into_iter().map(keyed).collect())
}
