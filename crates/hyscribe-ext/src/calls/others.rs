// SPDX-License-Identifier: AGPL-3.0-or-later

//! `posts::insert` of a post of a type the extension did not register
//! (`[capabilities] other_posts`, ADR 0036), and the reads that go with it:
//! the source post of a copy, its custom fields and its meta. Everything here
//! runs for a person acting in a request, never for a visitor, an activation
//! or a cron event, and does no more than that person's own screens and REST
//! routes would let them do.

use hyscribe_auth::caps::{TypeCaps, post_type_cap};
use hyscribe_phpser::{Key, Value, lookup};

use hyscribe_sqlcheck::{plain_name, secret_user_meta};

use super::{OwnType, SdkError, Site, State, denied, failed, own_taxonomy_of, postarr, wrote};
use crate::extension::Registrations;
use crate::grants::plain_key;
use crate::{NewPost, ObjectKind, OtherPost};

/// The statuses a post is inserted with for a person.
const CORE_STATUSES: [&[u8]; 5] = [b"draft", b"pending", b"private", b"publish", b"future"];

/// The statuses of a type another extension registered: what its writes
/// serve without that extension's own statuses.
const REGISTERED_STATUSES: [&[u8]; 3] = [b"draft", b"publish", b"future"];

/// The keys of `$postarr` beside the fields a new post is written from.
const MORE: [&str; 2] = ["post_author", "tax_input"];

/// The categories and the tags a person may assign, each if given.
type Assigned = (Option<Vec<u64>>, Option<Vec<u8>>);

/// The most terms `tax_input` names for a taxonomy.
const MOST_TERMS: usize = 100;

/// The protected meta that is never copied, whatever the manifest names:
/// WordPress's own bookkeeping, which points at files, locks and trashes.
const NEVER_META: [&str; 6] = [
    "_wp_",
    "_edit_",
    "_menu_item_",
    "_customize_",
    "_oembed_",
    "_encloseme",
];

/// The protected keys and prefixes `NEVER_META` leaves out, besides
/// `_pingme`, compared without case as the database compares keys.
fn never(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    NEVER_META.iter().any(|prefix| key.starts_with(prefix)) || key == "_pingme"
}

/// Whether the row of `key` may be a protected key's: `_`, or a first
/// character that may not count when the database compares keys (a control
/// or format character, a mark, a full width `_`), leaving the next one
/// first. The letters listed always count.
fn protected(key: &str) -> bool {
    !key.starts_with(|first: char| {
        matches!(first, '!'..='^' | '`'..='~'
            | '\u{c0}'..='\u{24f}' // Latin
            | '\u{386}'..='\u{481}' | '\u{48a}'..='\u{52f}' // Greek, Cyrillic
            | '\u{5d0}'..='\u{5ea}' | '\u{621}'..='\u{63a}' | '\u{641}'..='\u{64a}' // Hebrew, Arabic
            | '\u{904}'..='\u{939}' | '\u{e01}'..='\u{e2e}' // Devanagari, Thai
            | '\u{3041}'..='\u{3096}' | '\u{30a1}'..='\u{30fa}' // Kana
            | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}') // Han, Hangul
    })
}

/// The post types of a person's reads and writes here: the ones the
/// manifest names in `other_posts`, and the extension's own.
pub(super) fn readable(state: &State, post_type: &str) -> bool {
    state.grants.other_post(post_type).is_ok() || state.grants.post_type(post_type).is_ok()
}

/// Whether the request is a person's: a REST route, a page, a form post or
/// a screen of a signed in user, and one the manifest's `post_writes`
/// serves. An action (the Plugins screen's, the cron's) and a visitor
/// are refused, so nothing is written for a person who is not there.
fn person(state: &State, site: &dyn Site) -> Result<(), SdkError> {
    let kind = site.serving().ok_or_else(|| {
        denied(
            "a post of another type is written for a person in a request, not in an action".into(),
        )
    })?;
    state.grants.post_write(kind).map_err(denied)?;
    match site.current_user() {
        0 => Err(denied("no one is signed in".into())),
        _ => Ok(()),
    }
}

/// The capability `key` of the type: `create_posts`, `publish_posts`,
/// `edit_others_posts` or `edit_posts`.
fn type_cap(registered: Option<&OwnType>, post_type: &str, key: &str) -> String {
    match registered {
        Some(own) => TypeCaps::registered(&own.args).name(key),
        None => post_type_cap(post_type, key).unwrap_or_default(),
    }
}

/// The type `name` of another extension, with the taxonomies and statuses
/// it registered for it, among what the extensions registered. An extension's
/// own types are never named in `other_posts`, so none is found here.
pub(super) fn registered_in<'a>(
    others: impl Iterator<Item = &'a Registrations>,
    name: &str,
) -> Result<Option<OwnType>, SdkError> {
    if name == "post" || name == "page" {
        return Ok(None);
    }
    for registered in others {
        let Some((_, args)) = registered.post_types.iter().find(|(own, _)| own == name) else {
            continue;
        };
        let taxonomies = registered.taxonomies.iter();
        let taxonomies =
            taxonomies.filter(|taxonomy| taxonomy.object_types.iter().any(|t| t == name));
        return Ok(Some(OwnType {
            name: name.to_string(),
            args: args.clone(),
            taxonomies: taxonomies.map(own_taxonomy_of).collect(),
            statuses: registered
                .post_statuses
                .iter()
                .map(|(status, _)| status.clone())
                .collect(),
        }));
    }
    Err(SdkError::Invalid(
        "a post type of WordPress or of another extension".into(),
    ))
}

/// A whole number of `value` above zero.
fn id(value: &Value) -> Option<u64> {
    match value {
        Value::Int(id) if *id > 0 => Some(id.cast_unsigned()),
        Value::String(text) => std::str::from_utf8(text)
            .ok()
            .filter(|text| !text.starts_with('0') && text.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|text| text.parse().ok()),
        _ => None,
    }
}

/// `tax_input` of a post, as the person may assign it: `category` a list of
/// term IDs and `post_tag` a text or a list of texts, of the type `post`
/// alone. Whoever may create a post may edit posts, which is all assigning
/// categories and tags takes.
fn terms(entries: &[(Key, Value)], post_type: &str) -> Result<Assigned, SdkError> {
    let given = match lookup(entries, "tax_input") {
        None => return Ok((None, None)),
        Some(Value::Array(given)) => given,
        Some(_) => return Err(SdkError::Invalid("tax_input is an object".into())),
    };
    let (mut category, mut tags) = (None, None);
    for (name, list) in given {
        let name = String::from_utf8_lossy(&name.to_php_string()).into_owned();
        if post_type != "post" || !["category", "post_tag"].contains(&name.as_str()) {
            return Err(SdkError::Invalid(format!("tax_input {name} is not served")));
        }
        let Value::Array(list) = list else {
            if name == "post_tag" && matches!(list, Value::String(_)) {
                tags = Some(list.to_php_string());
                continue;
            }
            return Err(SdkError::Invalid(format!("tax_input {name} is a list")));
        };
        if list.len() > MOST_TERMS {
            return Err(SdkError::Invalid(format!(
                "tax_input {name} names at most {MOST_TERMS} terms"
            )));
        }
        if name == "category" {
            let ids: Option<Vec<u64>> = list
                .iter()
                .filter(|(_, term)| !term.is_empty())
                .map(|(_, term)| id(term))
                .collect();
            let ids = ids.ok_or(SdkError::Invalid("a category is a term's ID".into()))?;
            category = Some(ids);
        } else {
            let mut names = Vec::new();
            for (_, term) in list.iter().filter(|(_, term)| !term.is_empty()) {
                let Value::String(term) = term else {
                    return Err(SdkError::Invalid("a tag is a text".into()));
                };
                if term.contains(&b',') {
                    return Err(SdkError::Invalid("a tag has no comma".into()));
                }
                names.push(term.clone());
            }
            tags = Some(names.join(&b','));
        }
    }
    Ok((category, tags))
}

/// `$postarr`'s `meta_input` for a person: a key the screen of custom
/// fields shows (not protected), or a protected key the manifest's
/// `[meta] keys` names that is not WordPress's own bookkeeping; the featured
/// image `_thumbnail_id` besides, of an image attachment.
fn meta(state: &State, site: &dyn Site, entries: &[(Key, Value)]) -> Result<(), SdkError> {
    let given = match lookup(entries, "meta_input") {
        None => &[][..],
        Some(Value::Array(given)) => given,
        Some(_) => return Err(SdkError::Invalid("meta_input is an object".into())),
    };
    for (key, value) in given {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        plain_key(&key).map_err(denied)?;
        if key == "_thumbnail_id" {
            featured(site, value)?;
        } else if key.contains('\\') {
            // The write drops it, so another key than this one is written.
            return Err(denied(format!("meta key {key} holds a backslash")));
        } else if protected(&key) || secret_user_meta(&key) {
            if never(&key) || secret_user_meta(&key) || !plain_name(&key) {
                return Err(denied(format!("{key} is WordPress's own meta")));
            }
            state.grants.meta(&key).map_err(denied)?;
        }
    }
    Ok(())
}

/// A featured image: the ID of an image attachment, as `set_post_thumbnail()`
/// finds one.
fn featured(site: &dyn Site, value: &Value) -> Result<(), SdkError> {
    let attachment = id(value).ok_or(SdkError::Invalid(
        "_thumbnail_id is an attachment's ID".into(),
    ))?;
    let found = site.post(attachment).map_err(failed)?;
    match found {
        Some(post) if post.post_type == "attachment" => Ok(()),
        _ => Err(SdkError::Invalid(
            "_thumbnail_id is an attachment's ID".into(),
        )),
    }
}

/// `wp_insert_post( $postarr )` of a new post of the type `post_type`,
/// which the extension named in `[capabilities] other_posts`, for the person
/// acting: only what that person may do. Create, publish, set another author
/// and assign terms are checked as WordPress's own screens and REST routes
/// check them, and the text is sanitized as that person's own save is.
pub(super) fn insert(
    state: &State,
    postarr_value: Value,
    post_type: &str,
) -> Result<u64, SdkError> {
    let (site, shared, _) = state.live()?;
    let site = site.as_ref();
    state.grants.other_post(post_type).map_err(denied)?;
    person(state, site)?;
    let all = shared
        .extensions
        .list
        .iter()
        .map(|extension| &extension.registered);
    let registered = registered_in(all, post_type)?;
    insert_for(state, site, registered, postarr_value, post_type)
}

/// [`insert`] of a post of `post_type`, which is another extension's if
/// `registered` gives it.
pub(super) fn insert_for(
    state: &State,
    site: &dyn Site,
    registered: Option<OwnType>,
    postarr_value: Value,
    post_type: &str,
) -> Result<u64, SdkError> {
    let postarr = postarr(postarr_value, &MORE)?;
    let entries = postarr.as_array().unwrap_or_default();
    let cap = |key: &str| type_cap(registered.as_ref(), post_type, key);
    if !site.user_can(&cap("create_posts"), &[]) {
        return Err(denied(format!(
            "the person acting may not create {post_type} posts"
        )));
    }
    let publish = site.user_can(&cap("publish_posts"), &[]);
    let status = lookup(entries, "post_status").map(Value::to_php_string);
    let served_statuses: &[&[u8]] = match registered {
        Some(_) => &REGISTERED_STATUSES,
        None => &CORE_STATUSES,
    };
    if status
        .as_ref()
        .is_some_and(|status| !served_statuses.contains(&status.as_slice()))
    {
        return Err(SdkError::Invalid(
            "a post is a draft, pending, private, published or scheduled".into(),
        ));
    }
    let publishing = |status: &[u8]| [&b"private"[..], b"publish", b"future"].contains(&status);
    let lifted = status.as_deref().is_some_and(publishing)
        || ["post_date", "post_date_gmt", "post_password"]
            .iter()
            .any(|key| lookup(entries, key).is_some_and(|value| !value.is_empty()));
    if lifted && !publish {
        return Err(denied(format!(
            "the person acting may not publish {post_type} posts"
        )));
    }
    if let Some(author) = lookup(entries, "post_author") {
        let author = id(author).ok_or(SdkError::Invalid("post_author is a user's ID".into()))?;
        if author != site.current_user()
            && !(site.user_can(&cap("edit_others_posts"), &[])
                && site.user_holds(author, &cap("edit_posts")))
        {
            return Err(denied(
                "the person acting may not make that user the author".into(),
            ));
        }
    }
    if let Some(parent) = lookup(entries, "post_parent").filter(|parent| !parent.is_empty()) {
        let parent = id(parent).ok_or(SdkError::Invalid("post_parent is a post's ID".into()))?;
        if !site.user_can("read_post", &[Value::Int(parent.cast_signed())]) {
            return Err(denied("the person acting may not read that parent".into()));
        }
    }
    meta(state, site, entries)?;
    let (category, tags) = terms(entries, post_type)?;
    let other = OtherPost {
        post_type: post_type.to_string(),
        registered,
        publish,
        category,
        tags,
    };
    wrote(state);
    site.insert_post(&postarr, &NewPost::Other(other))
        .map_err(failed)
}

/// The post `id` of a type the extension may read for the person: what
/// `edit_post` says that person may open, and none for any other, so a
/// refusal never shows that a post is there.
pub(super) fn editable(state: &State, id: u64) -> Result<Option<crate::Post>, SdkError> {
    let (site, _, _) = state.live()?;
    let site = site.as_ref();
    if site.serving().is_none() || site.current_user() == 0 {
        return Ok(None);
    }
    let Some(post) = site.post(id).map_err(failed)? else {
        return Ok(None);
    };
    let may = readable(state, &post.post_type)
        && site.user_can("edit_post", &[Value::Int(id.cast_signed())]);
    Ok(may.then_some(post))
}

/// A meta read of a post the person may edit and the manifest does not
/// name: a key the custom fields screen shows (not protected) of a post of a
/// type the extension may read, as the person's own screen would list it.
pub(super) fn screen_meta(state: &State, kind: ObjectKind, id: u64, key: &str) -> bool {
    kind == ObjectKind::Post
        && !key.starts_with('_')
        && !secret_user_meta(key)
        && editable(state, id).is_ok_and(|post| post.is_some())
}
