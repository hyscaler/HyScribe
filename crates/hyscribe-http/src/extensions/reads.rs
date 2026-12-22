// SPDX-License-Identifier: AGPL-3.0-or-later

//! The links and the reads of posts, terms and users an extension's
//! `context` answers anywhere in a request (SDK 0.6, ADR 0022), from the
//! code that builds them for HyScribe's own pages. The host has checked the
//! taxonomy and user grants; here a post is read of a readable type, a user
//! when public on the site, and a list up to its `number`.

use hyscribe_ext::lists::{UserList, ascending, only, page};
use hyscribe_kses::{esc_attr, strip_tags};
use hyscribe_model::{ListedUser, Post, PostQuery, Term, User, UserField, UserOrder, UserQuery};
use hyscribe_phpser::{
    Key, Maybe, Value, is_empty_string, lookup, maybe_unserialize, php_trim, unserialize,
};
use hyscribe_render::attachment::post_status;
use hyscribe_render::balance::force_balance_tags;
use hyscribe_render::formatting::sanitize_user;
use hyscribe_render::permalinks::{
    author_posts_url, permalink, post_type_archive_link, search_link, term_link,
};
use hyscribe_render::post::the_title;
use hyscribe_render::site::Site as _;
use hyscribe_render::term_template::{TermArgs, keyed_terms};

use super::UNSERVED;
use crate::Site;
use crate::admin::object;
use crate::reads::Reads;

/// The `context.get` names answered over the request's site, off a page too.
pub(super) const NAMES: [&str; 16] = [
    "get_permalink",
    "get_post_type_archive_link",
    "the_title_attribute",
    "force_balance_tags",
    "get_post_field",
    "get_term_link",
    "get_author_posts_url",
    "get_search_link",
    "get_the_author_meta",
    "get_user_meta",
    "count_user_posts",
    "get_users",
    "get_user_by",
    "get_the_terms",
    "get_term",
    "get_terms",
];

/// What a read of a post answers when the extension may not read its type.
const UNREADABLE: &str = "the post's type is not in the manifest";

/// The post types whose links are built as PHP builds them, and whose
/// published posts make their authors public.
pub(super) const LINKED: [&str; 3] = ["post", "page", "attachment"];

/// The taxonomies `get_terms()` lists as PHP does: those whose hierarchy
/// the host knows.
const LISTED: [&str; 3] = ["category", "post_tag", "post_format"];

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
                b"comment_count" => post.map(|post| post.comment_count.to_string().into_bytes()),
                field => shown(reads, post)?
                    .map(|post| match field {
                        b"post_title" => Ok(post.title),
                        b"post_excerpt" => Ok(post.excerpt),
                        b"post_content" => Ok(post.content),
                        b"post_name" => Ok(post.name),
                        b"post_mime_type" => Ok(post.mime_type.into_bytes()),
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
        ("get_the_author_meta", [Value::String(field), id]) => {
            let user = public_user((site, reads), positive(id)?);
            let column = |value: fn(User) -> Vec<u8>| {
                Value::String(user.clone().map(value).unwrap_or_default())
            };
            match &field[..] {
                b"display_name" => column(|user| user.display_name),
                b"user_nicename" => column(|user| user.nicename),
                b"user_url" => column(|user| user.url),
                b"user_login" => column(|user| user.login),
                field if NOT_META.contains(&field) => return Err(UNSERVED),
                key => user_meta((site, reads), user.as_ref(), key),
            }
        }
        ("get_user_meta", [id, Value::String(key), Value::Bool(true)]) => {
            let user = public_user((site, reads), positive(id)?);
            user_meta((site, reads), user.as_ref(), key)
        }
        // Published posts only, a query's default, as `$public_only` counts.
        ("count_user_posts", [id, types, Value::Bool(true)]) => {
            let query = PostQuery {
                post_types: post_types(types, readable)?,
                authors: vec![positive(id)?],
                ..PostQuery::default()
            };
            let count = reads.wait(site.db.count_posts(&query));
            Value::String(count.to_string().into_bytes())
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
            let (args, ids) = term_args(asked)?;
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
        _ => return Err(UNSERVED),
    })
}

/// Fields `get_the_author_meta()` reads other than as the meta key of their
/// name: `wp_users` columns, their short names and `WP_User`'s renamed keys.
const NOT_META: [&[u8]; 18] = [
    b"ID",
    b"id",
    b"user_firstname",
    b"user_lastname",
    b"user_description",
    b"user_pass",
    b"user_email",
    b"user_registered",
    b"user_activation_key",
    b"user_status",
    b"login",
    b"pass",
    b"nicename",
    b"email",
    b"url",
    b"registered",
    b"activation_key",
    b"status",
];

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

/// A term as `WP_Term` holds the fields the host reads.
fn wp_term(taxonomy: &str, term: &Term) -> Value {
    object(vec![
        ("term_id", int(term.id)),
        ("name", Value::String(term.name.clone())),
        ("slug", Value::String(term.slug.clone())),
        ("taxonomy", Value::String(taxonomy.as_bytes().to_vec())),
        ("description", Value::String(term.description.clone())),
        ("parent", int(term.parent)),
        ("count", int(term.count)),
    ])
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
pub(super) fn listed(
    (site, reads): (&Site, &Reads<'_>),
    asked: &UserList,
) -> Result<Value, hyscribe_db::DbError> {
    let prefix = site.db.prefix();
    let query = UserQuery {
        caps_key: format!("{prefix}capabilities"),
        ..asked.query.clone()
    };
    let found = site.db.listed_users(&query, asked.counted, asked.time);
    let (users, total) = reads.block_on(found)?;
    let defined = reads.option(&format!("{prefix}user_roles"));
    let defined = entries(defined);
    let shown = |user: &ListedUser| account(user, &defined, (asked.login, asked.email));
    let users = list(users.iter().map(shown));
    Ok(match asked.counted {
        true => object(vec![("results", users), ("total_users", int(total))]),
        false => users,
    })
}

/// A user as a list for who may list users tells of them: the profile, when
/// they registered and the names of their roles, the sign in name and the
/// address where granted; never the password hash, a key, a session or a
/// capability.
fn account(user: &ListedUser, defined: &[(Key, Value)], (login, email): (bool, bool)) -> Value {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let mut fields = vec![
        ("ID", int(user.id)),
        ("display_name", text(&user.display_name)),
        ("user_nicename", text(&user.nicename)),
        ("user_url", text(&user.url)),
        ("user_registered", text(user.registered.as_bytes())),
        (
            "roles",
            role_names(Some(user.capabilities.clone()), defined),
        ),
    ];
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

/// `get_terms( $args )` of one taxonomy of [`LISTED`], and whether its
/// `fields` asks for IDs.
fn term_args(asked: &[(Key, Value)]) -> Result<(TermArgs, bool), &'static str> {
    let served = [
        "taxonomy",
        "hide_empty",
        "number",
        "offset",
        "orderby",
        "order",
        "fields",
        "parent",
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
    if !LISTED.contains(&taxonomy.as_str()) {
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
    let (number, offset) = page(asked)?;
    let args = TermArgs {
        taxonomy,
        parent,
        number,
        offset,
        order: get("order")
            .cloned()
            .unwrap_or(Value::String(b"ASC".to_vec())),
        orderby: get("orderby").map_or(b"name".to_vec(), Value::to_php_string),
        hide_empty: get("hide_empty").is_none_or(|hide| !hide.is_empty()),
        ..TermArgs::default()
    };
    Ok((args, ids))
}

#[cfg(test)]
mod tests;
