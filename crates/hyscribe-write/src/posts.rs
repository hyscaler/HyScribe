// SPDX-License-Identifier: AGPL-3.0-or-later

//! Posts: `wp_insert_post()`, `wp_update_post()`, `wp_trash_post()`,
//! `wp_untrash_post()` and `wp_delete_post()`, with the hooks a default
//! install runs on them. Each runs inside the caller's [`Write`], which the
//! caller commits. Posts and pages are ported; other types, and what a
//! default install never reaches, answer [`Error::Unported`], and the
//! caller's action rolls back.

use std::borrow::Cow;

use hyscribe_config::Constants;
use hyscribe_db::{PostFields, Write};
use hyscribe_kses::sanitize_key;
use hyscribe_phpser::{Key, Value};
use hyscribe_render::custom_css::wp_strip_custom_css_from_blocks;
use hyscribe_render::formatting::{sanitize_title, sanitize_title_with};
use hyscribe_render::post::POST_FORMATS;

use crate::caps::Caps;
use crate::options::{Meta, add_metadata, delete_metadata, get_metadata, update_metadata};
use crate::terms::{
    Registered, Taxonomy, TaxonomyRef, TermError, TermList, TermRef, wp_set_post_categories,
    wp_set_post_terms,
};
use crate::{Error, cron};

mod autosave;
pub mod changeset;
pub mod custom_css;
mod date;
pub(crate) mod fired;
mod hooks;
mod link;
mod registered;
mod site;
mod slug;
pub(crate) mod trash;

pub use autosave::{Revisioned, lock_holder, wp_create_editor_autosave, wp_create_post_autosave};
pub use date::checkdate as wp_checkdate;
pub use fired::wp_post;
pub use hooks::upgrade_revisions;
pub use registered::{
    PostType, Prepared, Removal, wp_autosave_registered_post, wp_insert_core_post_data,
    wp_insert_page_data, wp_insert_post_data, wp_insert_registered_post, wp_remove_core_post,
    wp_remove_registered_post, wp_update_core_post_data, wp_update_post_data,
};
pub use slug::unique_sample;
pub(crate) use trash::delete_term_menu_items;
pub use trash::{
    AttachmentDeleted, stick_post, unstick_post, wp_delete_attachment, wp_delete_post,
    wp_trash_post, wp_untrash_page, wp_untrash_post,
};

/// Who writes and where: what the PHP functions read from the request and
/// the configuration rather than the database.
#[derive(Clone, Debug)]
pub struct Context {
    /// `get_current_user_id()`.
    pub user: u64,
    /// Whether the user can publish the post: `publish_posts` of its type,
    /// or `publish_post` on an update.
    pub can_publish: bool,
    /// `home_url()`, without a trailing slash.
    pub home: Vec<u8>,
    /// The host of `wp_upload_dir()`'s URL, with `:port` where it has one,
    /// as `wp_kses_post()` takes it.
    pub upload_host: Vec<u8>,
    /// `current_user_can( 'unfiltered_html' )`: `kses_init()` leaves the
    /// post's fields unfiltered for such a user.
    pub unfiltered_html: bool,
    /// `is_admin()`: hs-admin's requests, `admin-ajax` among them.
    pub is_admin: bool,
    /// The configuration's constants capability checks read.
    pub constants: Constants,
    /// `time()`.
    pub now: i64,
}

/// The current permalink for a comment notice, including the rewrite
/// registered by the extension that owns the post type.
pub async fn permalink(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    post: &PostFields,
) -> std::result::Result<Vec<u8>, hyscribe_db::DbError> {
    let own = (!is_core_type(&post.post_type))
        .then(|| {
            let mut own = hyscribe_model::hooks::post_types().into_iter();
            own.find(|(name, _)| *name == post.post_type)
        })
        .flatten();
    if let Some((name, args)) = own {
        let kind = PostType::from_args(&name, &args);
        return registered::guid(write, ctx, (id, post), &kind).await;
    }
    link::permalink(write, ctx, id, post).await
}

/// `get_post_field( 'guid', $post_id )` in the display context, which an
/// update writes back: `is_admin()` strips its tags and passes it through
/// kses too.
fn kept_guid(ctx: &Context, guid: &[u8]) -> Vec<u8> {
    if !ctx.is_admin {
        return hyscribe_kses::esc_url(guid);
    }
    let url = hyscribe_kses::esc_url(&hyscribe_kses::wp_strip_all_tags(guid, false));
    hyscribe_render::kses::wp_kses_data(&url)
}

/// `wp_insert_post()`'s `$postarr`, unslashed.
#[derive(Clone, Debug, Default)]
pub struct PostArgs {
    /// `ID`: the post to update, or 0 for a new one.
    pub id: u64,
    /// `post_author`; the current user when `None`.
    pub author: Option<u64>,
    /// `post_date`, `YYYY-MM-DD hh:mm:ss` in the site's time zone, or empty.
    pub date: String,
    /// `post_date_gmt`, or empty.
    pub date_gmt: String,
    /// `post_content`.
    pub content: Vec<u8>,
    /// `post_content_filtered`.
    pub content_filtered: Vec<u8>,
    /// `post_title`.
    pub title: Vec<u8>,
    /// `post_excerpt`.
    pub excerpt: Vec<u8>,
    /// `post_status`; `draft` when empty.
    pub status: String,
    /// `post_type`; `post` when empty.
    pub post_type: String,
    /// `comment_status`; the type's default when empty.
    pub comment_status: String,
    /// `ping_status`; the type's default when empty.
    pub ping_status: String,
    /// `post_password`.
    pub password: Vec<u8>,
    /// `post_name`; on an update, `None` keeps the post's.
    pub name: Option<Vec<u8>>,
    /// `to_ping`.
    pub to_ping: Vec<u8>,
    /// `pinged`.
    pub pinged: Vec<u8>,
    /// `post_parent`.
    pub parent: u64,
    /// `menu_order`.
    pub menu_order: i64,
    /// `post_mime_type`.
    pub mime_type: String,
    /// `post_category`: term IDs; on an update, `None` keeps the post's.
    pub category: Option<Vec<u64>>,
    /// `import_id`: the ID to give a new post if no post has it.
    pub import_id: u64,
    /// `edit_date`: `wp_update_post()` keeps a draft's date only with it.
    pub edit_date: bool,
    /// `page_template`: `default`, or empty for none given.
    pub page_template: Vec<u8>,
    /// The slugs of `get_page_templates()` for the post, which a caller that
    /// knows them gives: a `page_template` not among them is stored as
    /// `default`, as PHP stores it. Without them only a template the post
    /// keeps is ported.
    pub listed_templates: Option<Vec<Vec<u8>>>,
    /// `tax_input`: the terms of a flat taxonomy as `wp_set_post_terms()`
    /// takes them, slashed; the caller passes only taxonomies whose terms
    /// the user may assign.
    pub tax_input: Vec<(Taxonomy, Vec<u8>)>,
    /// `tags_input`, for a type with core's tags: a text or a list, slashed;
    /// the caller passes it only for a user who may assign them.
    pub tags_input: Option<Value>,
    /// `tax_input` of the taxonomies an extension registered: a text, or a
    /// list of IDs and texts, slashed; the caller passes only those the
    /// user may assign.
    pub registered_terms: Vec<(Registered, Value)>,
    /// `meta_input`: meta values `update_post_meta()` writes, slashed.
    pub meta_input: Vec<(&'static str, Value)>,
    /// `_thumbnail_id` of a type that has featured images: the image to set,
    /// or 0 to remove the one it has.
    pub thumbnail: Option<u64>,
    /// `guid`: a new attachment's URL; other posts' is their permalink.
    pub guid: Vec<u8>,
    /// `context`: an attachment's `_wp_attachment_context`, such as `custom-logo`.
    pub context: Vec<u8>,
}

impl From<TermError> for Error {
    fn from(err: TermError) -> Error {
        match err {
            TermError::Db(err) => Error::Db(err),
            TermError::Unported(what) => Error::Unported(what),
            // Terms given by ID that do not exist are skipped instead.
            _ => Error::Refused("invalid_term"),
        }
    }
}

type Result<T> = std::result::Result<T, Error>;

/// The statuses `wp_insert_post()` and `wp_unique_post_slug()` give no slug.
const UNSLUGGED: [&str; 3] = ["draft", "pending", "auto-draft"];

/// `'0000-00-00 00:00:00'`.
const ZERO_DATE: &str = "0000-00-00 00:00:00";

/// The post types ported: what WordPress registers of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Post,
    Page,
    Revision,
    /// `wp_global_styles`, which only the theme's first one is created of.
    GlobalStyles,
    /// A privacy request, which `_wp_personal_data_cleanup_requests()` updates.
    UserRequest,
    /// `wp_navigation`, the navigation block's menus.
    Navigation,
    /// `wp_block`, a synced pattern.
    Block,
    /// `wp_template`, a template the site editor saved.
    Template,
    /// `wp_template_part`.
    TemplatePart,
    /// An attachment, which only [`wp_insert_attachment`] makes.
    Attachment,
    /// `nav_menu_item`, a classic menu's item, which [`crate::menus`] saves.
    MenuItem,
    /// `custom_css`, the post that keeps a theme's Additional CSS.
    CustomCss,
    /// A type an extension registered.
    Registered(registered::Traits),
}

impl Kind {
    /// The kind of a post of `post_type`, which an extension registered as
    /// `registered` where given.
    fn of_registered(post_type: &str, registered: Option<&PostType>) -> Result<Kind> {
        match registered {
            Some(registered) => Ok(Kind::Registered(registered.traits)),
            None => Kind::of(post_type),
        }
    }

    fn of(post_type: &str) -> Result<Kind> {
        match post_type {
            "post" => Ok(Kind::Post),
            "page" => Ok(Kind::Page),
            "revision" => Ok(Kind::Revision),
            "wp_global_styles" => Ok(Kind::GlobalStyles),
            "user_request" => Ok(Kind::UserRequest),
            "wp_navigation" => Ok(Kind::Navigation),
            "wp_block" => Ok(Kind::Block),
            "wp_template" => Ok(Kind::Template),
            "wp_template_part" => Ok(Kind::TemplatePart),
            "attachment" => Ok(Kind::Attachment),
            "nav_menu_item" => Ok(Kind::MenuItem),
            "custom_css" => Ok(Kind::CustomCss),
            _ => Err(Error::Unported("a post type other than post and page")),
        }
    }

    fn hierarchical(self) -> bool {
        match self {
            Kind::Registered(traits) => traits.hierarchical,
            kind => kind == Kind::Page,
        }
    }

    /// Whether `wp_insert_post()` refuses an empty post: a type that
    /// supports the editor, a title and an excerpt.
    fn refuses_empty(self) -> bool {
        match self {
            Kind::Post | Kind::Block | Kind::Template | Kind::TemplatePart => true,
            Kind::Registered(traits) => traits.empty_refused,
            _ => false,
        }
    }

    /// `get_object_taxonomies()`.
    fn taxonomies(self) -> &'static [Taxonomy] {
        match self {
            Kind::Post => &[Taxonomy::Category, Taxonomy::PostTag, Taxonomy::PostFormat],
            Kind::Block => &[Taxonomy::PatternCategory],
            Kind::Template | Kind::GlobalStyles => &[Taxonomy::WpTheme],
            Kind::TemplatePart => &[Taxonomy::WpTheme, Taxonomy::TemplatePartArea],
            Kind::MenuItem => &[Taxonomy::NavMenu],
            Kind::Page
            | Kind::Revision
            | Kind::UserRequest
            | Kind::Navigation
            | Kind::Attachment
            | Kind::CustomCss => &[],
            Kind::Registered(traits) => match traits.core_terms {
                (true, true) => &[Taxonomy::Category, Taxonomy::PostTag],
                (true, false) => &[Taxonomy::Category],
                (false, true) => &[Taxonomy::PostTag],
                (false, false) => &[],
            },
        }
    }
}

/// A term of a `tax_input` list: an integer is an ID (the host never passes
/// a negative one), anything else a text.
fn term_ref(term: &Value) -> TermRef<'_> {
    match term {
        Value::Int(id) => TermRef::Id(id.cast_unsigned()),
        term => TermRef::Text(term.as_bytes().unwrap_or_default()),
    }
}

/// `wp_set_post_terms( $id, $given, $taxonomy )` of a text or a list.
async fn set_given_terms(
    write: &mut Write<'_>,
    id: u64,
    given: &Value,
    taxonomy: TaxonomyRef<'_>,
) -> Result<()> {
    let (list, text) = match given {
        Value::Array(list) => (
            list.iter().map(|(_, term)| term_ref(term)).collect(),
            Vec::new(),
        ),
        _ => (Vec::<TermRef<'_>>::new(), given.to_php_string()),
    };
    let terms = match given {
        Value::Array(_) => TermList::List(&list),
        _ => TermList::Text(&text),
    };
    wp_set_post_terms(write, id, terms, taxonomy, false).await?;
    Ok(())
}

/// The taxonomies extensions registered for a post of `post_type`:
/// `registered`'s own, or those linked to a type of core's.
fn own_taxonomies<'a>(registered: Option<&'a PostType>, post_type: &str) -> Cow<'a, [Registered]> {
    match registered {
        Some(registered) => Cow::Borrowed(registered.taxonomies()),
        None => Cow::Owned(Registered::linked(post_type)),
    }
}

/// `default_term_<name>` of `taxonomy`, for a post without a term of it.
async fn default_term(
    write: &mut Write<'_>,
    id: u64,
    taxonomy: &Registered,
) -> Result<Option<u64>> {
    if !taxonomy.default_term || !write.object_terms(id, &taxonomy.name).await?.is_empty() {
        return Ok(None);
    }
    let default = site::option_int(write, &format!("default_term_{}", taxonomy.name)).await?;
    Ok((default != 0).then_some(default))
}

/// The terms `wp_insert_post()` sets of the extensions' taxonomies `own`:
/// those `given`, and the default term where a post has none and `ctx`'s
/// user may assign it. An empty choice keeps the terms of such a taxonomy.
async fn filed(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, mut given): (u64, Vec<(Registered, Value)>),
    own: &[Registered],
) -> Result<Vec<(Registered, Value)>> {
    for taxonomy in own.iter().filter(|own| own.default_term) {
        let chosen =
            |(own, terms): &(Registered, Value)| own.name != taxonomy.name || !terms.is_empty();
        given.retain(chosen);
        if given.iter().any(|(own, _)| own.name == taxonomy.name) {
            continue;
        }
        let Some(default) = default_term(write, id, taxonomy).await? else {
            continue;
        };
        let assign = hyscribe_auth::caps::taxonomy_cap_of(&taxonomy.name, "assign_terms");
        let caps = Caps::load(write, ctx.user, None, ctx.constants).await?;
        if assign.is_some_and(|cap| caps.can(&cap, &[])) {
            let default = Value::Int(default.cast_signed());
            given.push((taxonomy.clone(), Value::Array(vec![(Key::Int(0), default)])));
        }
    }
    Ok(given)
}

/// PHP's truthiness of a string: neither empty nor `"0"`.
fn truthy(value: &[u8]) -> bool {
    !value.is_empty() && value != b"0"
}

/// `get_post( $id )` of a post the caller needs.
async fn existing(write: &mut Write<'_>, id: u64) -> Result<PostFields> {
    let post = write.post(id).await?;
    post.ok_or(Error::Refused("invalid_post"))
}

/// `wp_insert_post( $postarr )`: the post's ID.
pub async fn wp_insert_post(write: &mut Write<'_>, ctx: &Context, args: PostArgs) -> Result<u64> {
    let (id, kind, update) = insert(write, ctx, args, None).await?;
    // wp_after_insert_post: wp_save_post_revision_on_insert(), which an
    // attachment's insert returns before.
    if update && kind != Kind::Attachment {
        hooks::save_revision(write, ctx, kind, id).await?;
    }
    Ok(id)
}

/// `wp_insert_post( $postarr, true, false )`: the new post's ID, its after
/// hooks left to the caller, which fires them with [`wp_after_insert_post`].
/// The post's type is described by `registered` where an extension
/// registered it.
pub async fn wp_insert_post_quietly(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
    registered: Option<&PostType>,
) -> Result<u64> {
    let mut prepared = prepare(write, ctx, args, None, registered).await?;
    prepared.filter(write);
    let (id, ..) = store(write, ctx, prepared, (&[], false)).await?;
    Ok(id)
}

/// `wp_after_insert_post( $post, $update, $post_before )` of a post already
/// stored, `before` its row before an update: its action, then the revision
/// `wp_save_post_revision_on_insert()` makes of an update where the post
/// differs from its last, footnotes included. The post's type is described
/// by `registered` where an extension registered it.
pub async fn wp_after_insert_post(
    write: &mut Write<'_>,
    ctx: &Context,
    (id, before): (u64, Option<&PostFields>),
    registered: Option<&PostType>,
) -> Result<()> {
    let post = existing(write, id).await?;
    let value = fired::post_for(write, id, &["wp_after_insert_post"]).await?;
    fired::after_insert(write, (id, &value), before.is_some(), before).await?;
    // An attachment has no revisions.
    if before.is_none() || post.post_type == "attachment" {
        return Ok(());
    }
    // The post was just written, so `insert()` took its type.
    let kind = Kind::of_registered(&post.post_type, registered).unwrap_or(Kind::Post);
    hooks::save_revision(write, ctx, kind, id).await
}

/// `wp_update_post( $postarr )`: `change` sets the fields to change on the
/// post's own, as the keys of `$postarr` would.
pub async fn wp_update_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    change: &dyn Fn(&mut PostArgs),
) -> Result<u64> {
    update(write, ctx, id, change, None).await
}

/// `wp_update_post()` of a post of a type `registered` describes where an
/// extension registered it, with its revision.
async fn update(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    change: &dyn Fn(&mut PostArgs),
    registered: Option<&PostType>,
) -> Result<u64> {
    let args = update_args(write, ctx, id, change, registered).await?;
    let mut prepared = prepare(write, ctx, args, None, registered).await?;
    prepared.filter(write);
    let (id, kind, update) = store(write, ctx, prepared, (&[], true)).await?;
    if update && kind != Kind::Attachment {
        hooks::save_revision(write, ctx, kind, id).await?;
    }
    Ok(id)
}

/// `wp_update_post( $postarr, true, false )`: the post updated without its
/// after hooks, which the caller fires with [`wp_after_insert_post`] and
/// the post as it was before, also returned. The post's type is described
/// by `registered` where an extension registered it.
pub async fn wp_update_post_quietly(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    change: &dyn Fn(&mut PostArgs),
    registered: Option<&PostType>,
) -> Result<(u64, PostFields)> {
    if let Some(own) = registered
        && !registered::is_of(write, id, own.name()).await?
    {
        return Err(Error::Refused("invalid_post"));
    }
    let before = existing(write, id).await?;
    let args = update_args(write, ctx, id, change, registered).await?;
    let mut prepared = prepare(write, ctx, args, None, registered).await?;
    prepared.filter(write);
    let (id, ..) = store(write, ctx, prepared, (&[], false)).await?;
    Ok((id, before))
}

/// `wp_update_post()`'s arguments for `wp_insert_post()`: the post's own,
/// changed by `change`.
async fn update_args(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    change: &dyn Fn(&mut PostArgs),
    registered: Option<&PostType>,
) -> Result<PostArgs> {
    let post = existing(write, id).await?;
    let categorised = match registered {
        Some(own) => own.traits.core_terms.0,
        None => post.post_type == "post",
    };
    let category = if categorised {
        let terms = write.object_terms(id, "category").await?;
        terms.into_iter().map(|(term, _)| term).collect()
    } else {
        Vec::new()
    };
    let draft = UNSLUGGED.contains(&post.status.as_str()) && post.date_gmt == ZERO_DATE;
    let mut args = PostArgs {
        id,
        author: Some(post.author),
        date: post.date,
        date_gmt: post.date_gmt,
        content: post.content,
        content_filtered: post.content_filtered,
        title: post.title,
        excerpt: post.excerpt,
        status: post.status,
        post_type: post.post_type,
        comment_status: post.comment_status,
        ping_status: post.ping_status,
        password: post.password,
        name: Some(post.name),
        to_ping: post.to_ping,
        pinged: post.pinged,
        parent: post.parent,
        menu_order: post.menu_order,
        mime_type: post.mime_type,
        category: Some(category.clone()),
        import_id: 0,
        edit_date: false,
        page_template: Vec::new(),
        listed_templates: None,
        tax_input: Vec::new(),
        tags_input: None,
        registered_terms: Vec::new(),
        meta_input: Vec::new(),
        thumbnail: None,
        guid: Vec::new(),
        context: Vec::new(),
    };
    // get_post( $id, ARRAY_A ) gives the post's `page_template` too.
    let kept = get_metadata(write, Meta::Post, id, "_wp_page_template").await?;
    args.page_template = kept.first().map(Value::to_php_string).unwrap_or_default();
    change(&mut args);
    // Passed categories replace the post's only when there are some.
    if args.category.as_ref().is_none_or(Vec::is_empty) {
        args.category = Some(category);
    }
    // Drafts are not given a date unless the user asked for one.
    if draft && !args.edit_date {
        args.date = date::Dates::read(write, ctx.now).await?.local_now();
        args.date_gmt = String::new();
    }
    Ok(args)
}

/// `wp_insert_attachment( $args, $file )` of a new attachment for the file
/// at `file` within the uploads folder: its ID, before the `add_attachment`
/// action the caller fires.
pub async fn wp_insert_attachment(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
    file: &str,
) -> Result<u64> {
    let args = PostArgs {
        id: 0,
        post_type: "attachment".into(),
        ..args
    };
    let (id, ..) = insert(write, ctx, args, Some(file)).await?;
    Ok(id)
}

/// `wp_unique_post_slug( $slug, $id, $status, $post_type, $parent )`, the
/// type described by `registered` where an extension registered it.
pub async fn wp_unique_post_slug(
    write: &mut Write<'_>,
    slug: Vec<u8>,
    (id, status): (u64, &str),
    (post_type, registered): (&str, Option<&PostType>),
    parent: u64,
) -> Result<Vec<u8>> {
    let kind = Kind::of_registered(post_type, registered)?;
    slug::unique(write, slug, id, (status, kind, post_type), parent).await
}

/// `get_default_post_to_edit( $post_type, true )`: a new `auto-draft`, with
/// the daily deletion of old ones scheduled; a post takes the default format
/// where the theme `formats` posts.
pub async fn get_default_post_to_edit(
    write: &mut Write<'_>,
    ctx: &Context,
    (post_type, formats): (&str, bool),
) -> Result<u64> {
    let id = wp_insert_post_quietly(write, ctx, auto_draft(post_type), None).await?;
    if formats && post_type == "post" {
        let format = write.option_value("default_post_format").await?;
        if let Some(format) = format.filter(|format| truthy(format)) {
            set_post_format(write, id, &format).await?;
        }
    }
    wp_after_insert_post(write, ctx, (id, None), None).await?;
    schedule_auto_draft_delete(write, ctx).await?;
    Ok(id)
}

/// `set_post_format( $id, $format )`, an unknown format as none.
pub async fn set_post_format(write: &mut Write<'_>, id: u64, format: &[u8]) -> Result<()> {
    let slug = sanitize_key(format);
    let known = POST_FORMATS.iter().skip(1).any(|(known, _)| *known == slug);
    let term = if known {
        format!("post-format-{slug}")
    } else {
        String::new()
    };
    let term = TermList::Text(term.as_bytes());
    wp_set_post_terms(write, id, term, Taxonomy::PostFormat, false).await?;
    Ok(())
}

/// [`get_default_post_to_edit`] of a type an extension registered.
pub async fn default_registered_post(
    write: &mut Write<'_>,
    ctx: &Context,
    post_type: &PostType,
) -> Result<u64> {
    let args = auto_draft(post_type.name());
    let mut prepared = wp_insert_post_data(write, ctx, args, post_type).await?;
    prepared.filter(write);
    let (id, _) = wp_insert_registered_post(write, ctx, prepared, &[]).await?;
    schedule_auto_draft_delete(write, ctx).await?;
    Ok(id)
}

/// The post `get_default_post_to_edit()` inserts.
fn auto_draft(post_type: &str) -> PostArgs {
    PostArgs {
        title: b"Auto Draft".to_vec(),
        status: "auto-draft".into(),
        post_type: post_type.into(),
        ..PostArgs::default()
    }
}

/// The daily deletion of old auto-drafts, scheduled unless it is.
async fn schedule_auto_draft_delete(write: &mut Write<'_>, ctx: &Context) -> Result<()> {
    let hook = "wp_scheduled_auto_draft_delete";
    cron::schedule_unless_scheduled(write, ctx.now, "daily", hook).await
}

/// `current_time( 'mysql' )`.
pub(crate) async fn current_time(write: &mut Write<'_>, now: i64) -> Result<String> {
    Ok(date::Dates::read(write, now).await?.local_now())
}

/// The content a theme's first global styles post is created with.
const GLOBAL_STYLES: &[u8] = br#"{"version": 3, "isGlobalStylesUserThemeJSON": true }"#;

/// `WP_Theme_JSON_Resolver::get_user_global_styles_post_id()` for the theme
/// `stylesheet`: its newest published `wp_global_styles` post, created
/// when it has none.
pub async fn get_user_global_styles_post_id(
    write: &mut Write<'_>,
    ctx: &Context,
    stylesheet: &str,
) -> Result<u64> {
    if let Some(term) = write.term_by_slug("wp_theme", Some(stylesheet)).await? {
        let mut newest: Option<(String, u64)> = None;
        for id in write.term_object_ids(term.term_taxonomy_id).await? {
            let post = existing(write, id).await?;
            let styles = post.post_type == "wp_global_styles" && post.status == "publish";
            if styles && newest.as_ref().is_none_or(|(date, _)| post.date > *date) {
                newest = Some((post.date, id));
            }
        }
        if let Some((_, id)) = newest {
            return Ok(id);
        }
    }
    let args = PostArgs {
        content: GLOBAL_STYLES.to_vec(),
        status: "publish".into(),
        title: b"Custom Styles".to_vec(),
        post_type: "wp_global_styles".into(),
        name: Some(
            format!(
                "wp-global-styles-{}",
                String::from_utf8_lossy(&hyscribe_phpser::urlencode(stylesheet.as_bytes()))
            )
            .into_bytes(),
        ),
        ..PostArgs::default()
    };
    let id = wp_insert_post(write, ctx, args).await?;
    // `tax_input`, which every user who may edit posts may assign.
    let theme = [TermRef::Text(stylesheet.as_bytes())];
    wp_set_post_terms(write, id, TermList::List(&theme), Taxonomy::WpTheme, false).await?;
    Ok(id)
}

/// Whether the theme mods `mods` keep `wp_get_custom_css_post()`'s finding
/// of no post, `custom_css_post_id` -1, which it does not look up again.
pub fn custom_css_none_kept(mods: &[(Key, Value)]) -> bool {
    let key = crate::themes::key("custom_css_post_id");
    mods.iter().any(|(k, v)| *k == key && *v == Value::Int(-1))
}

/// `wp_get_custom_css_post()`'s lookup for the active theme `stylesheet`
/// (named `name`), kept in its theme mod `custom_css_post_id`: the post, or
/// `-1` once it found none. The newest `custom_css` post of the theme's name
/// counts, of any status.
pub async fn custom_css_post_lookup(
    write: &mut Write<'_>,
    stylesheet: &str,
    name: &str,
) -> Result<Option<u64>> {
    custom_css_lookup(write, stylesheet, name, true).await
}

/// A front end lookup can cache the CSS post without deleting legacy mods.
pub async fn custom_css_lookup(
    write: &mut Write<'_>,
    stylesheet: &str,
    name: &str,
    admin: bool,
) -> Result<Option<u64>> {
    let mut mods = crate::themes::theme_mods_lookup(write, stylesheet, name, admin)
        .await?
        .ok_or(Error::Unported("theme mods that are not an array"))?;
    if custom_css_none_kept(&mods) {
        return Ok(None);
    }
    let key = crate::themes::key("custom_css_post_id");
    let found = mods.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
    let kept = match found {
        // No post has the ID 0, so `$post_id > 0` is the conversion's.
        Some(Value::Int(id)) => match u64::try_from(id) {
            Ok(id) => write.post(id).await?.map(|_| id),
            Err(_) => None,
        },
        _ => None,
    };
    if kept.is_some() {
        return Ok(kept);
    }
    let named = sanitize_title(stylesheet.as_bytes());
    let post = write.custom_css_post_id(&named).await?;
    let value = post.map_or(Value::Int(-1), |id| Value::Int(id.cast_signed()));
    match mods.iter_mut().find(|(k, _)| *k == key) {
        Some((_, kept)) => *kept = value,
        None => mods.push((key, value)),
    }
    crate::options::update_option(
        write,
        &crate::themes::mods_option(stylesheet),
        &Value::Array(mods),
        None,
    )
    .await?;
    Ok(post)
}

/// The post a block editor's view is of.
#[derive(Clone, Copy, Debug)]
pub enum Edited<'a> {
    /// `post-new.php` of a post type, and whether the theme has post
    /// formats: a new auto-draft.
    New(&'a str, bool),
    /// `post-new.php` of a post type an extension registered.
    NewOf(&'a PostType),
    /// `post.php?action=edit` of a post.
    Existing(u64),
    /// The same of a post another user holds the lock of, which they keep.
    Held(u64),
}

/// What a view of the block editor writes, in PHP's order: a new post's
/// auto-draft, the theme's global styles post its preloads name, the edit
/// lock, and the custom CSS lookup; the edited post's ID and the global
/// styles post's. `theme` is the active theme's stylesheet and name, none
/// for a site served with a theme that is not its own: no global styles
/// post (its ID is 0) and no theme mods are written for it.
pub async fn block_editor_view(
    write: &mut Write<'_>,
    ctx: &Context,
    edited: Edited<'_>,
    theme: Option<(&str, &str)>,
) -> Result<(u64, u64)> {
    // The theme pattern cache transient PHP also writes is skipped.
    let held = matches!(edited, Edited::Held(_));
    let id = match edited {
        Edited::New(post_type, formats) => {
            get_default_post_to_edit(write, ctx, (post_type, formats)).await?
        }
        Edited::NewOf(post_type) => default_registered_post(write, ctx, post_type).await?,
        Edited::Existing(id) | Edited::Held(id) => id,
    };
    let styles = match theme {
        Some((stylesheet, _)) => get_user_global_styles_post_id(write, ctx, stylesheet).await?,
        None => 0,
    };
    if !held {
        // `wp_set_post_lock()`.
        let lock = Value::String(format!("{}:{}", ctx.now, ctx.user).into_bytes());
        let any = Value::String(Vec::new());
        update_metadata(write, Meta::Post, id, "_edit_lock", &lock, &any).await?;
    }
    if let Some((stylesheet, name)) = theme {
        custom_css_post_lookup(write, stylesheet, name).await?;
    }
    Ok((id, styles))
}

/// What a view of the site editor writes, in PHP's order: the custom CSS
/// lookup of its settings, then the theme's global styles post its
/// preloads name, whose ID it gives. `theme` is as for [`block_editor_view`].
pub async fn site_editor_view(
    write: &mut Write<'_>,
    ctx: &Context,
    (stylesheet, name): (&str, &str),
) -> Result<u64> {
    custom_css_post_lookup(write, stylesheet, name).await?;
    get_user_global_styles_post_id(write, ctx, stylesheet).await
}

/// `wp_restore_post_revision( $revision )` of a revision: its post given
/// the revision's title, content, excerpt and footnotes.
pub async fn wp_restore_post_revision(
    write: &mut Write<'_>,
    ctx: &Context,
    revision_id: u64,
    registered: Option<&PostType>,
) -> Result<u64> {
    let revision = existing(write, revision_id).await?;
    let (title, content, excerpt) = (revision.title, revision.content, revision.excerpt);
    let change = |args: &mut PostArgs| {
        args.title.clone_from(&title);
        args.content.clone_from(&content);
        args.excerpt.clone_from(&excerpt);
    };
    let id = match registered {
        Some(kind) => {
            let mut prepared =
                wp_update_post_data(write, ctx, revision.parent, &change, kind).await?;
            prepared.filter(write);
            wp_insert_registered_post(write, ctx, prepared, &[])
                .await?
                .0
        }
        None => wp_update_post(write, ctx, revision.parent, &change).await?,
    };
    let user = Value::Int(ctx.user.cast_signed());
    update_metadata(write, Meta::Post, id, "_edit_last", &user, &Value::Null).await?;
    // The `wp_restore_post_revision` action: wp_restore_post_revision_meta().
    let none = Value::String(Vec::new());
    delete_metadata(write, Meta::Post, id, "footnotes", &none, false).await?;
    let footnotes = get_metadata(write, Meta::Post, revision_id, "footnotes").await?;
    hooks::copy_footnotes(write, ctx, footnotes, id).await?;
    Ok(id)
}

/// Whether `name` is one of core's types that posts are written of.
pub(crate) fn is_core_type(name: &str) -> bool {
    Kind::of(name).is_ok()
}

/// `wp_publish_post( $post )`, which cron's `publish_future_post` runs, the
/// post's type `registered` where an extension registered it.
pub async fn wp_publish_post(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
    registered: Option<&PostType>,
) -> Result<()> {
    fired::load(write, id).await?;
    let Some(post) = write.post(id).await? else {
        return Ok(());
    };
    if post.status == "publish" {
        return Ok(());
    }
    let kind = Kind::of_registered(&post.post_type, registered)?;
    if kind == Kind::Attachment {
        return Err(Error::Unported("publishing an attachment"));
    }
    let own = own_taxonomies(registered, &post.post_type);
    let filed = kind.taxonomies().contains(&Taxonomy::Category);
    if filed && write.object_terms(id, "category").await?.is_empty() {
        let default = site::option_int(write, "default_category").await?;
        if default != 0 {
            let terms = TermList::List(&[TermRef::Id(default)]);
            wp_set_post_terms(write, id, terms, Taxonomy::Category, false).await?;
        }
    }
    for taxonomy in own.iter() {
        if let Some(default) = default_term(write, id, taxonomy).await? {
            let terms = TermList::List(&[TermRef::Id(default)]);
            wp_set_post_terms(write, id, terms, taxonomy, false).await?;
        }
    }
    write.set_post_status(id, "publish").await?;
    fired::clean_post_cache(write, id);
    // Only the status changed, as PHP changes it on the post it read.
    let status = (("publish", post.status.as_str()), post.post_type.as_str());
    let value = fired::saved_post(write, id, status, None).await?;
    hooks::transition(
        write,
        ctx,
        kind,
        ("publish", &post.status),
        (id, &value),
        &own,
    )
    .await?;
    fired::edited(write, id, &value, &post.post_type);
    fired::saved(write, (id, &value), &post.post_type, true);
    fired::after_insert(write, (id, &value), true, Some(&post)).await?;
    hooks::save_revision(write, ctx, kind, id).await
}

/// The theme's global styles, which global styles posts are filtered
/// with: the site's own change only how fluid font sizes print, never
/// whether a value is safe.
fn styles() -> &'static hyscribe_render::theme::Theme {
    static THEME: std::sync::OnceLock<hyscribe_render::theme::Theme> = std::sync::OnceLock::new();
    THEME.get_or_init(hyscribe_render::theme::twentytwentyfive)
}

/// `sanitize_post( $postarr, 'db' )` with a default install's filters:
/// kses only for a user who may not post unfiltered HTML.
pub(crate) fn sanitize(mut args: PostArgs, ctx: &Context) -> PostArgs {
    args.title = hyscribe_phpser::php_trim(&args.title).to_vec();
    args.content = crate::convert_invalid_entities(&args.content);
    args.excerpt = crate::convert_invalid_entities(&args.excerpt);
    if !ctx.unfiltered_html {
        let post_kses = |text: &[u8]| hyscribe_render::kses::wp_kses_post(text, &ctx.upload_host);
        // content_save_pre, custom CSS first for want of `edit_css`. It goes once
        // more at the end: the legacy kses parser drops null bytes, which can
        // make a block of a comment. WordPress keeps that block's CSS.
        let styles = |text: &[u8]| {
            let stripped = wp_strip_custom_css_from_blocks(text);
            let text = stripped.as_deref().unwrap_or(text);
            let filtered = styles().global_styles().filter_global_styles_post(text);
            let kept = post_kses(filtered.as_deref().unwrap_or(text));
            wp_strip_custom_css_from_blocks(&kept).unwrap_or(kept)
        };
        args.title = hyscribe_render::kses::wp_kses_data(&args.title);
        args.content = styles(&args.content);
        args.content_filtered = styles(&args.content_filtered);
        args.excerpt = post_kses(&args.excerpt);
    }
    for key in [
        &mut args.status,
        &mut args.post_type,
        &mut args.comment_status,
        &mut args.ping_status,
    ] {
        *key = hyscribe_kses::sanitize_key(key.as_bytes());
    }
    args.mime_type
        .retain(|c| c.is_ascii_alphanumeric() || "-+*./".contains(c));
    args
}

/// `sanitize_trackback_urls( $to_ping )`.
fn sanitize_trackback_urls(to_ping: &[u8]) -> Vec<u8> {
    let urls: Vec<Vec<u8>> = hyscribe_phpser::php_trim(to_ping)
        .split(|b| matches!(b, b'\r' | b'\n' | b'\t' | b' '))
        .filter(|url| {
            let lower = url.to_ascii_lowercase();
            let rest = lower
                .strip_prefix(b"http://")
                .or_else(|| lower.strip_prefix(b"https://"));
            rest.is_some_and(|rest| !rest.is_empty())
        })
        .map(hyscribe_kses::esc_url_raw)
        .collect();
    urls.join(&b'\n')
}

/// `wpdb::process_fields()`'s check of a post row: each text column must be
/// valid UTF-8, as `strip_invalid_text()` would leave it, and `post_name`
/// fits its 200-character column, else PHP writes nothing.
fn valid_text(fields: &PostFields) -> Result<()> {
    let columns: [(&str, &[u8]); 9] = [
        ("post_content", &fields.content),
        ("post_content_filtered", &fields.content_filtered),
        ("post_title", &fields.title),
        ("post_excerpt", &fields.excerpt),
        ("post_password", &fields.password),
        ("post_name", &fields.name),
        ("to_ping", &fields.to_ping),
        ("pinged", &fields.pinged),
        ("guid", &fields.guid),
    ];
    let invalid: Vec<&str> = columns
        .iter()
        .filter(|(column, text)| {
            !std::str::from_utf8(text)
                .is_ok_and(|text| *column != "post_name" || text.chars().count() <= 200)
        })
        .map(|(column, _)| *column)
        .collect();
    let last_error = match invalid.as_slice() {
        [] => return Ok(()),
        [column] => format!(
            "WordPress database error: Processing the value for the following field failed: \
             {column}. The supplied value may be too long or contains invalid data."
        ),
        columns => format!(
            "WordPress database error: Processing the values for the following fields failed: \
             {}. The supplied values may be too long or contain invalid data.",
            columns.join(", ")
        ),
    };
    Err(Error::InvalidText(last_error))
}

/// `wp_insert_post()` up to its `wp_insert_post` action, or for the upload
/// at `file` up to `add_attachment`: the post's ID and kind, and whether it
/// was an update.
async fn insert(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
    file: Option<&str>,
) -> Result<(u64, Kind, bool)> {
    let mut prepared = prepare(write, ctx, args, file, None).await?;
    prepared.filter(write);
    store(write, ctx, prepared, (&[], true)).await
}

/// `wp_insert_post()` up to its `wp_insert_post_data` filter: the row it
/// writes, of a type `registered` describes when an extension registered it.
async fn prepare(
    write: &mut Write<'_>,
    ctx: &Context,
    args: PostArgs,
    file: Option<&str>,
    registered: Option<&PostType>,
) -> Result<Prepared> {
    let postarr = |args: &PostArgs| match args.post_type.as_str() {
        "attachment" => registered::attachment_postarr(args, file),
        _ => registered::postarr(args),
    };
    let handed = registered::rows_filtered().then(|| postarr(&args));
    let mut args = sanitize(args, ctx);
    let author = *args.author.get_or_insert(ctx.user);
    fired::load(write, args.id).await?;
    let before = match args.id {
        0 => None,
        id => Some(existing(write, id).await?),
    };
    let post_id = args.id;
    let previous = before
        .as_ref()
        .map_or("new", |post| post.status.as_str())
        .to_string();
    let post_type = if args.post_type.is_empty() {
        "post".to_string()
    } else {
        args.post_type.clone()
    };
    let kind = match file {
        Some(_) => Kind::Attachment,
        None => Kind::of_registered(&post_type, registered)?,
    };
    if kind == Kind::Attachment && before.is_none() && file.is_none() {
        return Err(Error::Unported("a new attachment but by an upload"));
    }
    let given = handed
        .filter(|_| registered::data_filter(kind).is_some_and(crate::actions::fired))
        .map(|unsanitized| (postarr(&args), unsanitized));
    if kind.refuses_empty()
        && !truthy(&args.content)
        && !truthy(&args.title)
        && !truthy(&args.excerpt)
    {
        return Err(Error::Refused("empty_content"));
    }
    let mut status = if args.status.is_empty() {
        "draft".to_string()
    } else {
        args.status.clone()
    };
    // An extension's post goes to the trash from an update only.
    let trashed = status == "trash" && before.is_some();
    if registered.is_some_and(|post_type| !post_type.serves(&status)) && !trashed {
        return Err(Error::Unported(
            "an extension's post of a status the extension did not register",
        ));
    }
    let kept = ["inherit", "private", "trash", "auto-draft"];
    if kind == Kind::Attachment && !kept.contains(&status.as_str()) {
        status = "inherit".into();
    }
    // An update keeps its categories, a new post (ID 0) has none; with
    // none, wp_set_post_categories() gives the default one.
    let category: Vec<u64> = match &args.category {
        Some(given) => given.iter().copied().filter(|&term| term != 0).collect(),
        None => {
            let terms = write.object_terms(post_id, "category").await?;
            terms.into_iter().map(|(term, _)| term).collect()
        }
    };
    let mut name = match (&args.name, &before) {
        (Some(name), _) => name.clone(),
        (None, Some(before)) => before.name.clone(),
        (None, None) => Vec::new(),
    };
    if status == "pending" && !ctx.can_publish {
        name.clear();
    }
    name = if truthy(&name) {
        // The old sanitization a kept name passes gives the same slug.
        sanitize_title(&name)
    } else if UNSLUGGED.contains(&status.as_str()) {
        Vec::new()
    } else {
        sanitize_title(&args.title)
    };
    let dates = date::Dates::read(write, ctx.now).await?;
    let post_date = dates.resolve(&args.date, &args.date_gmt)?;
    let post_date_gmt = if args.date_gmt.is_empty() || args.date_gmt == ZERO_DATE {
        if UNSLUGGED.contains(&status.as_str()) {
            ZERO_DATE.to_string()
        } else {
            dates.gmt_from(&post_date)
        }
    } else {
        date::canonical(&args.date_gmt)?.to_string()
    };
    let (modified, modified_gmt) = if before.is_some() || post_date == ZERO_DATE {
        (dates.local_now(), dates.gmt_now())
    } else {
        (post_date.clone(), post_date_gmt.clone())
    };
    if kind != Kind::Attachment && (status == "publish" || status == "future") {
        let future = date::Dates::unix_gmt(&post_date_gmt) - ctx.now >= 60;
        status = if future { "future" } else { "publish" }.into();
    }
    let comment_status = match (args.comment_status.as_str(), &before) {
        ("", Some(_)) => "closed".to_string(),
        ("", None) => site::default_status(write, kind, "default_comment_status").await?,
        (given, _) => given.to_string(),
    };
    let ping_status = match args.ping_status.as_str() {
        "" => site::default_status(write, kind, "default_ping_status").await?,
        given => given.to_string(),
    };
    let password = if status == "private" {
        Vec::new()
    } else {
        args.password.clone()
    };
    let parent = hooks::parent_without_loop(write, args.parent, post_id).await?;
    if previous == "trash" && status != "trash" {
        let key = "_wp_desired_post_slug";
        let desired = get_metadata(write, Meta::Post, post_id, key).await?;
        if let Some(desired) = desired.first().filter(|slug| !slug.is_empty()) {
            name = desired.to_php_string();
            let any = Value::String(Vec::new());
            delete_metadata(write, Meta::Post, post_id, key, &any, false).await?;
        }
    }
    if status != "trash" && truthy(&name) {
        slug::suffix_trashed_namesakes(write, &name, post_id).await?;
    }
    if status == "trash" && previous != "trash" && previous != "new" {
        name = slug::suffix_trashed(write, post_id).await?;
    }
    let name = slug::unique(write, name, post_id, (&status, kind, &post_type), parent).await?;
    let fields = PostFields {
        author,
        date: post_date,
        date_gmt: post_date_gmt,
        content: std::mem::take(&mut args.content),
        content_filtered: std::mem::take(&mut args.content_filtered),
        title: std::mem::take(&mut args.title),
        excerpt: std::mem::take(&mut args.excerpt),
        status,
        post_type,
        comment_status,
        ping_status,
        password,
        name,
        to_ping: sanitize_trackback_urls(&args.to_ping),
        pinged: std::mem::take(&mut args.pinged),
        modified,
        modified_gmt,
        parent,
        menu_order: args.menu_order,
        mime_type: std::mem::take(&mut args.mime_type),
        guid: match &before {
            Some(post) => kept_guid(ctx, &post.guid),
            None => std::mem::take(&mut args.guid),
        },
    };
    Ok(Prepared {
        args,
        fields,
        kind,
        before,
        previous,
        category,
        file: file.map(str::to_string),
        registered: registered.cloned(),
        given,
    })
}

/// The rest of `wp_insert_post()` once its `wp_insert_post_data` filter
/// ran over `prepared`, `meta` updated beside its own `meta_input`, and
/// `wp_after_insert_post()` with `after_hooks`.
async fn store(
    write: &mut Write<'_>,
    ctx: &Context,
    prepared: Prepared,
    (meta, after_hooks): (&[(String, Value)], bool),
) -> Result<(u64, Kind, bool)> {
    let Prepared {
        args,
        mut fields,
        kind,
        before,
        previous,
        category,
        file,
        registered,
        given: _,
    } = prepared;
    let (post_id, parent) = (args.id, fields.parent);
    valid_text(&fields)?;
    let id = if let Some(old) = &before {
        fired::before_update(write, post_id, &fields, old.author);
        write.update_post(post_id, &fields).await?;
        post_id
    } else if args.import_id != 0 && write.post(args.import_id).await?.is_none() {
        fired::before_insert(write, &fields, Some(args.import_id));
        write.insert_post_with_id(args.import_id, &fields).await?
    } else {
        fired::before_insert(write, &fields, None);
        write.insert_post(&fields).await?
    };
    if !truthy(&fields.name) && !UNSLUGGED.contains(&fields.status.as_str()) {
        let fallback = id.to_string();
        let title = sanitize_title_with(&fields.title, fallback.as_bytes(), b"save");
        let status = (fields.status.as_str(), kind, fields.post_type.as_str());
        fields.name = slug::unique(write, title, id, status, parent).await?;
        valid_text(&fields)?;
        write.set_post_name(id, &fields.name).await?;
        fired::clean_post_cache(write, id);
    }
    if kind.taxonomies().contains(&Taxonomy::Category) {
        fired::load(write, id).await?;
        let terms: Vec<TermRef<'_>> = category.iter().map(|&term| TermRef::Id(term)).collect();
        wp_set_post_categories(write, id, &terms, false).await?;
    }
    let tagged = kind.taxonomies().contains(&Taxonomy::PostTag);
    if let Some(tags) = args.tags_input.as_ref().filter(|_| tagged) {
        set_given_terms(write, id, tags, Taxonomy::PostTag.into()).await?;
    }
    for (taxonomy, terms) in &args.tax_input {
        wp_set_post_terms(write, id, TermList::Text(terms), *taxonomy, false).await?;
    }
    let own = own_taxonomies(registered.as_ref(), &fields.post_type);
    let mut given_terms = args.registered_terms;
    if fields.status != "auto-draft" {
        given_terms = filed(write, ctx, (id, given_terms), &own).await?;
    }
    for (taxonomy, terms) in &given_terms {
        set_given_terms(write, id, terms, taxonomy.into()).await?;
    }
    let given = args.meta_input.iter().map(|(key, value)| (*key, value));
    let more = meta.iter().map(|(key, value)| (key.as_str(), value));
    for (key, value) in given.chain(more) {
        update_metadata(write, Meta::Post, id, key, value, &Value::Null).await?;
    }
    fired::load(write, id).await?;
    if before.is_none() && fields.guid.is_empty() {
        let guid = match &registered {
            Some(registered) => registered::guid(write, ctx, (id, &fields), registered).await?,
            None => link::permalink(write, ctx, id, &fields).await?,
        };
        write.set_post_guid(id, &guid).await?;
    }
    let any = Value::String(Vec::new());
    match args.thumbnail {
        Some(0) => {
            delete_metadata(write, Meta::Post, id, "_thumbnail_id", &any, false).await?;
        }
        Some(image) => {
            let image = Value::Int(image.cast_signed());
            update_metadata(write, Meta::Post, id, "_thumbnail_id", &image, &any).await?;
        }
        None => {}
    }
    if let Some(file) = &file {
        // update_attached_file()
        let file = Value::String(file.as_bytes().to_vec());
        update_metadata(write, Meta::Post, id, "_wp_attached_file", &file, &any).await?;
        if !args.context.is_empty() {
            let context = Value::String(args.context.clone());
            let key = "_wp_attachment_context";
            add_metadata(write, Meta::Post, id, key, &context, true).await?;
        }
    }
    fired::clean_post_cache(write, id);
    fired::load(write, id).await?;
    // An attachment fires `add_attachment` alone.
    if file.is_some() {
        return Ok((id, kind, false));
    }
    // An attachment's update fires `attachment_updated` alone.
    if let (Kind::Attachment, Some(before)) = (kind, &before) {
        hooks::post_updated(write, kind, id, before).await?;
        return Ok((id, kind, true));
    }
    let template = truthy(&args.page_template).then_some(args.page_template);
    if let Some(template) = &template {
        let known = template == b"default";
        let stored = match &args.listed_templates {
            // An invalid template is stored as `default`.
            Some(listed) if !known && !listed.contains(template) => b"default".to_vec(),
            Some(_) => template.clone(),
            None => {
                // A template the post keeps is written again as it is.
                if !known {
                    let kept = get_metadata(write, Meta::Post, id, "_wp_page_template").await?;
                    if !kept.contains(&Value::String(template.clone())) {
                        return Err(Error::Unported("a page template of the theme"));
                    }
                }
                template.clone()
            }
        };
        let template = Value::String(stored);
        update_metadata(write, Meta::Post, id, "_wp_page_template", &template, &any).await?;
    }
    let status = (fields.status.as_str(), previous.as_str());
    let post = fired::saved_post(write, id, (status, &fields.post_type), template).await?;
    hooks::transition(write, ctx, kind, status, (id, &post), &own).await?;
    let update = before.is_some();
    if let Some(before) = &before {
        fired::edited(write, id, &post, &fields.post_type);
        if crate::actions::fired("post_updated") {
            let after = fired::get_post(write, id).await?;
            let comments = write.post_comment_count(id).await?;
            let before = fired::wp_post(id, before, comments);
            fired::post_action(write, "post_updated", (id, &after), &[before]);
        }
        hooks::post_updated(write, kind, id, before).await?;
    }
    fired::saved(write, (id, &post), &fields.post_type, update);
    if after_hooks {
        fired::after_insert(write, (id, &post), update, before.as_ref()).await?;
    }
    Ok((id, kind, update))
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod editor_tests;
