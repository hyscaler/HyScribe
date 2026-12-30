// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_insert_post()` and `wp_update_post()` of a post of a type an extension
//! registered, in two steps around `wp_insert_post_data`, whose hooks the
//! caller fires, and its trash, untrash and delete.

use hyscribe_auth::caps::TypeCaps;
use hyscribe_db::{PostFields, Write};
use hyscribe_phpser::{Key, Value, lookup, stripslashes, wp_slash};
use hyscribe_render::permalinks::{Permalinks, registered_post_link};
use hyscribe_render::types;

use crate::actions::{apply_filters, fired};
use crate::caps::Caps;

use crate::terms::Registered;

use super::{
    Context, Error, Kind, PostArgs, Result, existing, hooks, link, prepare, store, trash,
    update_args,
};

/// What `wp_insert_post()` reads of a registered type's shape and supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Traits {
    pub(super) hierarchical: bool,
    /// It supports `editor`, `title` and `excerpt`, so an empty post is refused.
    pub(super) empty_refused: bool,
    pub(super) comments: bool,
    pub(super) trackbacks: bool,
    pub(super) revisions: bool,
    /// Whether it has core's categories, and core's tags.
    pub(super) core_terms: (bool, bool),
}

/// A post type an extension registered, as `WP_Post_Type::set_props()` and
/// `add_supports()` set it from its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostType {
    name: String,
    pub(super) traits: Traits,
    pub(crate) delete_with_user: bool,
    /// Its query var and rewrite, which its posts' links take.
    link: types::PostType,
    /// Its capabilities, which reading a private post of it asks.
    caps: TypeCaps,
    /// The taxonomies registered for it.
    taxonomies: Vec<Registered>,
    /// The post statuses the extension registered, besides core's draft,
    /// publish and future, which its posts may have.
    statuses: Vec<String>,
    /// Those of `statuses` registered as public.
    shown: Vec<String>,
}

impl PostType {
    /// `register_post_type( $name, $args )`'s type, `args` as decoded.
    pub fn registered(name: &str, args: &Value) -> Result<PostType> {
        let entries = args.as_array().unwrap_or_default();
        if !matches!(
            lookup(entries, "supports"),
            None | Some(Value::Bool(false) | Value::Array(_))
        ) {
            return Err(Error::Unported("supports neither an array nor false"));
        }
        if !matches!(lookup(entries, "query_var"), None | Some(Value::Bool(_))) {
            return Err(Error::Unported("a query_var other than true or false"));
        }
        Ok(Self::from_args(name, args))
    }

    /// Deletion also takes types whose query variables a save cannot write.
    pub(crate) fn from_args(name: &str, args: &Value) -> PostType {
        let link = types::PostType::registered(name, args);
        let supported = |feature: &[u8]| link.supports.iter().any(|given| given == feature);
        let named = |taxonomy: &[u8]| types::names_taxonomy(args, taxonomy);
        PostType {
            name: name.to_string(),
            delete_with_user: match args.get_str("delete_with_user") {
                None | Some(Value::Null) => supported(b"author"),
                Some(value) => !value.is_empty(),
            },
            traits: Traits {
                hierarchical: link.hierarchical,
                empty_refused: [&b"editor"[..], b"title", b"excerpt"]
                    .iter()
                    .all(|feature| supported(feature)),
                comments: supported(b"comments"),
                trackbacks: supported(b"trackbacks"),
                revisions: supported(b"revisions"),
                core_terms: (named(b"category"), named(b"post_tag")),
            },
            link,
            caps: TypeCaps::registered(args),
            taxonomies: Vec::new(),
            statuses: Vec::new(),
            shown: Vec::new(),
        }
    }

    /// Its name.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The taxonomies registered for it, in the order registered.
    pub(super) fn taxonomies(&self) -> &[Registered] {
        &self.taxonomies
    }

    /// The taxonomy `name` registered for it.
    #[must_use]
    pub fn taxonomy(&self, name: &[u8]) -> Option<&Registered> {
        self.taxonomies
            .iter()
            .find(|taxonomy| taxonomy.name.as_bytes() == name)
    }

    /// The type with the taxonomies registered for it.
    #[must_use]
    pub fn with_taxonomies(self, taxonomies: Vec<Registered>) -> PostType {
        PostType { taxonomies, ..self }
    }

    /// The type with the post statuses its extension registered.
    #[must_use]
    pub fn with_statuses(self, statuses: Vec<String>) -> PostType {
        PostType { statuses, ..self }
    }

    /// The type with those of its extension's statuses that are public.
    #[must_use]
    pub fn with_public_statuses(self, shown: Vec<String>) -> PostType {
        PostType { shown, ..self }
    }

    /// The type with `private` and `auto-draft` as well, which core's own
    /// screens and REST controllers give any type's posts.
    #[must_use]
    pub fn with_core_statuses(mut self) -> PostType {
        self.statuses
            .extend(["private", "auto-draft"].map(String::from));
        self
    }

    /// Whether the type's posts may have `status`: a draft, pending,
    /// published or scheduled, or one its extension registered.
    #[must_use]
    pub fn serves(&self, status: &str) -> bool {
        ["draft", "pending", "publish", "future"].contains(&status)
            || self.statuses.iter().any(|s| s == status)
    }
}

/// Whether post `id` is there to write, refused when it is not of the type
/// `name`.
pub(super) async fn is_of(write: &mut Write<'_>, id: u64, name: &str) -> Result<bool> {
    let Some(post) = write.post(id).await? else {
        return Ok(false);
    };
    if post.post_type != name {
        return Err(Error::Refused("invalid_post_type"));
    }
    Ok(true)
}

/// Refuses a type other than `post` and `page`.
fn core(name: &str) -> Result<()> {
    match name {
        "post" | "page" => Ok(()),
        _ => Err(Error::Unported("a type other than post and page")),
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
    /// `$postarr` and `$unsanitized_postarr`, where [`Prepared::filter`] hands
    /// them on.
    pub(super) given: Option<(Value, Value)>,
}

/// The filter an insert or update of a post, a page or an extension's post
/// hands its row to before it is stored.
const INSERT_DATA: &str = "wp_insert_post_data";

/// The filter an attachment's row is handed to instead.
const ATTACHMENT_DATA: &str = "wp_insert_attachment_data";

/// Whether an extension is on a filter of a row to store.
pub(super) fn rows_filtered() -> bool {
    fired(INSERT_DATA) || fired(ATTACHMENT_DATA)
}

/// The filter a save of `kind` hands its row to. PHP's [`INSERT_DATA`] also
/// runs for menu items, privacy requests, revisions, templates and the other
/// types core keeps for itself, whose rows no extension changes here.
pub(super) fn data_filter(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Attachment => Some(ATTACHMENT_DATA),
        Kind::Post | Kind::Page | Kind::Registered(_) => Some(INSERT_DATA),
        _ => None,
    }
}

/// [`postarr`] with the `file` an attachment's insert is given, its path
/// within the uploads folder, false for an update.
pub(super) fn attachment_postarr(args: &PostArgs, file: Option<&str>) -> Value {
    let file = file.map_or(Value::Bool(false), |file| {
        wp_slash(Value::String(file.as_bytes().to_vec()))
    });
    let mut fields = postarr_fields(args);
    fields.push((Key::String(b"file".to_vec()), file));
    Value::Array(fields)
}

/// `$postarr` as `wp_insert_post()` reads it, slashed: the fields of `args`,
/// without what else a caller sent along with them.
pub(super) fn postarr(args: &PostArgs) -> Value {
    Value::Array(postarr_fields(args))
}

/// The fields of [`postarr`], in order.
fn postarr_fields(args: &PostArgs) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    // `wp_parse_args()`'s default.
    let status = match args.status.as_str() {
        "" => "draft",
        status => status,
    };
    let mut fields = vec![("ID", int(args.id))];
    if let Some(author) = args.author {
        fields.push(("post_author", int(author)));
    }
    fields.extend([
        ("post_date", text(args.date.as_bytes())),
        ("post_date_gmt", text(args.date_gmt.as_bytes())),
        ("post_content", text(&args.content)),
        ("post_content_filtered", text(&args.content_filtered)),
        ("post_title", text(&args.title)),
        ("post_excerpt", text(&args.excerpt)),
        ("post_status", text(status.as_bytes())),
        ("post_type", text(args.post_type.as_bytes())),
        ("comment_status", text(args.comment_status.as_bytes())),
        ("ping_status", text(args.ping_status.as_bytes())),
        ("post_password", text(&args.password)),
        ("to_ping", text(&args.to_ping)),
        ("pinged", text(&args.pinged)),
        ("post_parent", int(args.parent)),
        ("menu_order", Value::Int(args.menu_order)),
        ("post_mime_type", text(args.mime_type.as_bytes())),
        ("guid", text(&args.guid)),
    ]);
    if !args.page_template.is_empty() {
        fields.push(("page_template", text(&args.page_template)));
    }
    if let Some(name) = &args.name {
        fields.push(("post_name", text(name)));
    }
    if let Some(category) = &args.category {
        let ids = category.iter().zip(0..);
        let ids = ids.map(|(&id, n)| (Key::Int(n), int(id))).collect();
        fields.push(("post_category", Value::Array(ids)));
    }
    let fields = fields.into_iter();
    let fields = fields.map(|(key, value)| (Key::String(key.into()), wp_slash(value)));
    fields.collect()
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

/// The unslashed columns of `wp_insert_post()`, in PHP's compact order.
pub(super) fn columns(f: &PostFields, author: Value) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let values = [
        author,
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
    keys.zip(values).collect()
}

impl Prepared {
    /// `$data` as `wp_insert_post_data` is given it: the row, slashed.
    pub fn data(&self) -> Value {
        let fields = columns(&self.fields, int(self.fields.author));
        wp_slash(Value::Array(fields))
    }

    /// `apply_filters( 'wp_insert_post_data', $data, $postarr,
    /// $unsanitized_postarr, $update )` from within `write`, or the
    /// attachments' filter.
    pub fn filter(&mut self, write: &mut Write<'_>) {
        if let (Some((postarr, unsanitized)), Some(hook)) =
            (self.given.take(), data_filter(self.kind))
        {
            let args = vec![postarr, unsanitized, Value::Bool(self.before.is_some())];
            let data = apply_filters(write, hook, self.data(), args);
            self.filtered(&data);
        }
    }

    /// Takes the filter's answer, unslashed, only where it reads back as a row
    /// of the same post type; keeps the row otherwise.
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

/// `wp_insert_post( $postarr )` of a new page an extension inserts, up to its
/// `wp_insert_post_data` filter; [`wp_insert_registered_post`] stores it.
pub async fn wp_insert_page_data(
    write: &mut Write<'_>,
    ctx: &Context,
    mut args: PostArgs,
) -> Result<Prepared> {
    args.post_type = "page".into();
    prepare(write, ctx, args, None, None).await
}

/// `wp_insert_post( $postarr )` of a new post or page for the user acting,
/// `args.post_type` which of the two, up to its `wp_insert_post_data` filter:
/// its categories and tags as the save sets them.
pub async fn wp_insert_core_post_data(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
) -> Result<Prepared> {
    core(&args.post_type)?;
    prepare(write, ctx, args, None, None).await
}

/// `wp_update_post( $postarr )` of post `id` of `post_type`, `change` setting
/// the fields `$postarr` gives, up to its `wp_insert_post_data` filter.
pub async fn wp_update_post_data(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    change: &dyn Fn(&mut PostArgs),
    post_type: &PostType,
) -> Result<Prepared> {
    if !is_of(write, id, &post_type.name).await? {
        return Err(Error::Refused("invalid_post"));
    }
    let args = update_args(write, ctx, id, change, Some(post_type)).await?;
    prepare(write, ctx, args, None, Some(post_type)).await
}

/// `wp_update_post( $postarr )` of post `id`, a post or a page as `name`
/// says, for the user acting, up to its `wp_insert_post_data` filter.
pub async fn wp_update_core_post_data(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, name): (u64, &str),
    change: &dyn Fn(&mut PostArgs),
) -> Result<Prepared> {
    core(name)?;
    if !is_of(write, id, name).await? {
        return Err(Error::Refused("invalid_post"));
    }
    let args = update_args(write, ctx, id, change, None).await?;
    prepare(write, ctx, args, None, None).await
}

/// The rest of [`wp_insert_post_data`]'s insert or [`wp_update_post_data`]'s
/// update, `meta` as its `meta_input`, with the revision an update makes
/// where the type supports them: the post's ID and row, before the hooks
/// the caller fires.
pub async fn wp_insert_registered_post(
    write: &mut Write<'_>,
    ctx: &Context,
    prepared: Prepared,
    meta: &[(String, Value)],
) -> Result<(u64, PostFields)> {
    let (id, kind, update) = store(write, ctx, prepared, (meta, true)).await?;
    if update {
        hooks::save_revision(write, ctx, kind, id).await?;
    }
    Ok((id, existing(write, id).await?))
}

/// [`wp_insert_registered_post`] of an update while `DOING_AUTOSAVE`, which
/// makes no revision.
pub async fn wp_autosave_registered_post(
    write: &mut Write<'_>,
    ctx: &Context,
    prepared: Prepared,
) -> Result<()> {
    store(write, ctx, prepared, (&[], true)).await.map(drop)
}

/// What becomes of a post of a type an extension registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removal {
    /// `wp_trash_post()`.
    Trash,
    /// `wp_untrash_post()`, to a draft.
    Untrash,
    /// `wp_untrash_post()` with `wp_untrash_post_set_previous_status()`: to
    /// the status it was trashed from.
    UntrashPrevious,
    /// `wp_delete_post( $id, $force_delete )`.
    Delete(bool),
}

/// `wp_trash_post()`, `wp_untrash_post()` or `wp_delete_post()` of post `id`
/// of `post_type`: false for no such post, as PHP answers.
pub async fn wp_remove_registered_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    removal: Removal,
    post_type: &PostType,
) -> Result<bool> {
    if !is_of(write, id, &post_type.name).await? {
        return Ok(false);
    }
    removed(write, ctx, id, removal, Some(post_type)).await
}

/// `wp_trash_post()`, `wp_untrash_post()` or `wp_delete_post()` of post `id`,
/// a post or a page as `name` says: false for no such post.
pub async fn wp_remove_core_post(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, name): (u64, &str),
    removal: Removal,
) -> Result<bool> {
    core(name)?;
    if !is_of(write, id, name).await? {
        return Ok(false);
    }
    removed(write, ctx, id, removal, None).await
}

async fn removed(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    removal: Removal,
    post_type: Option<&PostType>,
) -> Result<bool> {
    match removal {
        Removal::Trash => trash::trash(write, ctx, id, post_type).await,
        Removal::Untrash => trash::untrash(write, ctx, (id, false), post_type).await,
        Removal::UntrashPrevious => trash::untrash(write, ctx, (id, true), post_type).await,
        Removal::Delete(force) => trash::delete(write, ctx, (id, force), post_type).await,
    }
}

/// `get_post_permalink( $id )` of a post of `post_type`: its permastruct or
/// query variable for a published post, one of a public status its extension
/// registered, or a private one the user acting may read, else its type and ID.
pub(super) async fn guid(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, post): (u64, &PostFields),
    post_type: &PostType,
) -> std::result::Result<Vec<u8>, hyscribe_db::DbError> {
    let structure = write.option_value("permalink_structure").await?;
    let structure = String::from_utf8_lossy(&structure.unwrap_or_default()).into_owned();
    // `wp_force_plain_post_permalink()`.
    let shown = match post.status.as_str() {
        "publish" => true,
        "private" => {
            let caps = Caps::load(write, ctx.user, Some(id), ctx.constants).await?;
            caps.can_read((&post_type.name, &post_type.caps), id)
        }
        status => post_type.shown.iter().any(|shown| shown == status),
    };
    let slug = if post_type.traits.hierarchical {
        link::page_uri(write, id, post).await?
    } else {
        String::from_utf8_lossy(&post.name).into_owned()
    };
    let home = String::from_utf8_lossy(&ctx.home);
    let links = Permalinks::new(&structure, "", "");
    let link = registered_post_link((&home, &links), &post_type.link, (id, &slug), shown);
    Ok(link.into_bytes())
}

#[cfg(test)]
mod tests;
