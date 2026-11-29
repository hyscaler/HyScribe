// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_insert_post()` of a new post of a type an extension registered: the
//! `register_post_type()` arguments the save reads, the `$data` its
//! `wp_insert_post_data` filter is given and what it takes back, and the
//! GUID `get_post_permalink()` gives the post. The caller fires the
//! extensions' hooks between the two steps.

use hyscribe_db::{PostFields, Write};
use hyscribe_phpser::{Key, Value, lookup, stripslashes, wp_slash};

use super::{Context, Error, Kind, PostArgs, Result, existing, prepare, store};

/// What `wp_insert_post()` reads of a registered type's shape and supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Traits {
    pub(super) hierarchical: bool,
    /// It supports `editor`, `title` and `excerpt`, so an empty post is refused.
    pub(super) empty_refused: bool,
    pub(super) comments: bool,
    pub(super) trackbacks: bool,
}

/// A post type an extension registered, as `WP_Post_Type::set_props()` and
/// `add_supports()` set it from its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostType {
    pub(super) traits: Traits,
    /// `query_var`: the type's name, or none.
    query_var: Option<Vec<u8>>,
    /// `rewrite` is not `false`.
    rewrite: bool,
}

impl PostType {
    /// `register_post_type( $name, $args )`'s type, `args` as decoded.
    pub fn registered(name: &str, args: &Value) -> Result<PostType> {
        let entries = args.as_array().unwrap_or_default();
        let truthy = |key| lookup(entries, key).is_some_and(|value| !value.is_empty());
        // The default supports, `title` and `editor`, change nothing it reads.
        let supports: Vec<Vec<u8>> = match lookup(entries, "supports") {
            None | Some(Value::Bool(false)) => Vec::new(),
            Some(Value::Array(features)) => features
                .iter()
                .map(|(key, feature)| match feature {
                    Value::Array(_) => key.to_php_string(),
                    feature => feature.to_php_string(),
                })
                .collect(),
            Some(_) => return Err(Error::Unported("supports neither an array nor false")),
        };
        let supported = |feature: &[u8]| supports.iter().any(|given| given == feature);
        let query_var = match lookup(entries, "query_var") {
            None | Some(Value::Bool(true)) => Some(name.as_bytes().to_vec()),
            Some(Value::Bool(false)) => None,
            Some(_) => return Err(Error::Unported("a query_var other than true or false")),
        };
        Ok(PostType {
            traits: Traits {
                hierarchical: truthy("hierarchical"),
                empty_refused: [&b"editor"[..], b"title", b"excerpt"]
                    .iter()
                    .all(|feature| supported(feature)),
                comments: supported(b"comments"),
                trackbacks: supported(b"trackbacks"),
            },
            query_var,
            rewrite: lookup(entries, "rewrite") != Some(&Value::Bool(false)),
        })
    }
}

/// `wp_insert_post()` of a registered type up to its `wp_insert_post_data`
/// filter: the row it writes, and what the rest of it needs.
pub struct Prepared {
    pub(super) args: PostArgs,
    pub(super) fields: PostFields,
    pub(super) kind: Kind,
    pub(super) before: Option<PostFields>,
    pub(super) previous: String,
    pub(super) category: Vec<u64>,
    pub(super) file: Option<String>,
    pub(super) registered: Option<PostType>,
}

/// `$data`'s keys, in `compact()`'s order.
const DATA: [&str; 21] = [
    "post_author",
    "post_date",
    "post_date_gmt",
    "post_content",
    "post_content_filtered",
    "post_title",
    "post_excerpt",
    "post_status",
    "post_type",
    "comment_status",
    "ping_status",
    "post_password",
    "post_name",
    "to_ping",
    "pinged",
    "post_modified",
    "post_modified_gmt",
    "post_parent",
    "menu_order",
    "post_mime_type",
    "guid",
];

fn int(n: u64) -> Value {
    Value::Int(n.cast_signed())
}

impl Prepared {
    /// `$data` as `wp_insert_post_data` is given it: the row, slashed.
    pub fn data(&self) -> Value {
        let f = &self.fields;
        let text = |text: &[u8]| Value::String(text.to_vec());
        let values = [
            int(f.author),
            text(f.date.as_bytes()),
            text(f.date_gmt.as_bytes()),
            text(&f.content),
            text(&f.content_filtered),
            text(&f.title),
            text(&f.excerpt),
            text(f.status.as_bytes()),
            text(f.post_type.as_bytes()),
            text(f.comment_status.as_bytes()),
            text(f.ping_status.as_bytes()),
            text(&f.password),
            text(&f.name),
            text(&f.to_ping),
            text(&f.pinged),
            text(f.modified.as_bytes()),
            text(f.modified_gmt.as_bytes()),
            int(f.parent),
            Value::Int(f.menu_order),
            text(f.mime_type.as_bytes()),
            text(&f.guid),
        ];
        let keys = DATA.iter().map(|key| Key::String(key.as_bytes().to_vec()));
        wp_slash(Value::Array(keys.zip(values).collect()))
    }

    /// Takes `data`, the filter's answer, unslashed, where it reads back as
    /// a row of the same post type, each of `$data`'s keys and no other;
    /// keeps the row as it was otherwise.
    pub fn filtered(&mut self, data: &Value) {
        if let Some(fields) = row(data).filter(|row| row.post_type == self.fields.post_type) {
            self.fields = fields;
        }
    }
}

/// The row `data` holds, if it reads back as one.
fn row(data: &Value) -> Option<PostFields> {
    let entries = data.as_array().unwrap_or_default();
    let typed = |key: &&str| match lookup(entries, key) {
        Some(Value::Int(n)) => INTS.contains(key) && (*n >= 0 || *key == "menu_order"),
        Some(Value::String(text)) => {
            !INTS.contains(key) && (!TEXTS.contains(key) || std::str::from_utf8(text).is_ok())
        }
        _ => false,
    };
    let read = entries.len() == DATA.len() && DATA.iter().all(typed);
    // Each key is there and of its type once `read`.
    let value = |key| lookup(entries, key).cloned().unwrap_or_default();
    let bytes = |key| stripslashes(&value(key).to_php_string());
    let text = |key| String::from_utf8_lossy(&bytes(key)).into_owned();
    let int = |key| value(key).to_int();
    read.then(|| PostFields {
        author: int("post_author").cast_unsigned(),
        date: text("post_date"),
        date_gmt: text("post_date_gmt"),
        content: bytes("post_content"),
        content_filtered: bytes("post_content_filtered"),
        title: bytes("post_title"),
        excerpt: bytes("post_excerpt"),
        status: text("post_status"),
        post_type: text("post_type"),
        comment_status: text("comment_status"),
        ping_status: text("ping_status"),
        password: bytes("post_password"),
        name: bytes("post_name"),
        to_ping: bytes("to_ping"),
        pinged: bytes("pinged"),
        modified: text("post_modified"),
        modified_gmt: text("post_modified_gmt"),
        parent: int("post_parent").cast_unsigned(),
        menu_order: int("menu_order"),
        mime_type: text("post_mime_type"),
        guid: bytes("guid"),
    })
}

/// `$data`'s integers.
const INTS: [&str; 3] = ["post_author", "post_parent", "menu_order"];

/// `$data`'s keys of columns read back as text, so valid UTF-8.
const TEXTS: [&str; 9] = [
    "post_date",
    "post_date_gmt",
    "post_status",
    "post_type",
    "comment_status",
    "ping_status",
    "post_modified",
    "post_modified_gmt",
    "post_mime_type",
];

/// `wp_insert_post( $postarr )` of a new post of `post_type`, which an
/// extension registered, up to its `wp_insert_post_data` filter.
pub async fn wp_insert_post_data(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
    post_type: &PostType,
) -> Result<Prepared> {
    prepare(write, ctx, args, None, Some(post_type)).await
}

/// The rest of [`wp_insert_post_data`]'s `wp_insert_post()`, `meta` updated
/// as its `meta_input`, up to the hooks the caller fires: the post's ID
/// and its row.
pub async fn wp_insert_registered_post(
    write: &mut Write<'_>,
    ctx: &Context,
    prepared: Prepared,
    meta: &[(String, Value)],
) -> Result<(u64, PostFields)> {
    let (id, ..) = store(write, ctx, prepared, meta).await?;
    Ok((id, existing(write, id).await?))
}

/// `get_post_permalink( $id )` of a post of `post_type` with plain links:
/// its query variable for a published post, else its type and ID.
pub(super) async fn guid(
    write: &mut Write<'_>,
    home: &[u8],
    (id, post): (u64, &PostFields),
    post_type: &PostType,
) -> Result<Vec<u8>> {
    let published = post.status == "publish";
    let structure = write.option_value("permalink_structure").await?;
    if published && post_type.rewrite && structure.is_some_and(|structure| !structure.is_empty()) {
        return Err(Error::Unported("a pretty link of an extension's post type"));
    }
    let query = match &post_type.query_var {
        Some(var) if published => {
            if post_type.traits.hierarchical && post.parent != 0 {
                return Err(Error::Unported(
                    "a link of a post of an extension's type with a parent",
                ));
            }
            [var, &b"="[..], &post.name].concat()
        }
        _ => format!("post_type={}&p={id}", post.post_type).into_bytes(),
    };
    Ok([home, &b"/?"[..], &query].concat())
}

#[cfg(test)]
mod tests;
