// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's preview (ADR 0037): a page of the site answered with a
//! user's unsaved values for that one request.
//!
//! A request that names a changeset UUID is the manager's. Only a logged in
//! user with `edit_theme_options` is previewed: the values come from the
//! `customized` form field, taken when the nonce `preview-customize_{theme}`
//! verifies, and from a changeset the user wrote. Each registered setting is
//! then held to its own capability and theme support, validated and
//! sanitized by its callbacks, and the result is laid over the options the
//! page reads (`theme_mods_{theme}` and the options an extension's manifest
//! grants it) in the request's own [`Overlay`]. It reaches the render only,
//! never the queries, a feed, the REST API, a write or the page cache: the
//! response is `no-store`, `noindex` and framed by the same origin only.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use hyscribe_admin::assets::Assets;
use hyscribe_auth::caps::post_type_cap;
use hyscribe_ext::{AssetKind, CustomizeKind};
use hyscribe_kses::{esc_html, sanitize_key};
use hyscribe_phpser::{
    Key, Maybe, Value, absint, encode, hash_hmac_md5, is_serialized, json_decode,
    json_encode_localized, maybe_unserialize, wp_array_set,
};
use hyscribe_render::IMAGE_SIZES;
use hyscribe_render::formatting::html_entity_decode_quotes;
use hyscribe_write::posts::Context;
use tokio::runtime::Handle;

use crate::admin::customize::env::{directory_uris_of, support_args_of, support_in, supports_in};
use crate::customize::chain;
use crate::customize::menus::{CREATED, Menus};
use crate::customize::settings::{self, Problem, Sanitized, Update};
use crate::customize::widgets::{self, Widget};
use crate::extensions::Running;
use crate::login::LoginReads;
use crate::reads::Reads;
use crate::{Site, now, sending, viewer::Viewer};
use partials::{Partial, Refresh};

/// The settings one request previews, and the bytes of JSON it reads them from.
const MAX_SETTINGS: usize = 1000;
const MAX_JSON: usize = 1 << 20;

pub(crate) mod menus;

/// What the user needs to preview: `customize` maps to this.
const CAPABILITY: &str = "edit_theme_options";

pub(crate) mod page;
pub(crate) mod partials;

const ROBOTS: &str = "noindex, nofollow, noarchive";

/// Theme mods by their path in the mods array.
pub(crate) type Patch = Vec<(Vec<String>, Value)>;

/// The values laid over the options for one request.
#[derive(Debug)]
pub(crate) struct Overlay {
    values: HashMap<String, Vec<u8>>,
    /// Set once the manager's checks passed and a page is asked for: before
    /// it, and for any answer but a page, the values never apply.
    live: AtomicBool,
    chrome: Chrome,
    /// The theme mods the preview changed, by their path in the mods array.
    patch: Patch,
    /// The previewed Additional CSS.
    css: Option<Vec<u8>>,
    /// The previewed menus and their items.
    menus: menus::Previewed,
    /// What the page printed, for a page of the front end.
    page: Option<page::Page>,
}

impl Overlay {
    fn new(
        values: HashMap<String, Vec<u8>>,
        chrome: Chrome,
        (patch, css): (Patch, Option<Vec<u8>>),
        menus: menus::Previewed,
    ) -> Self {
        Self {
            values,
            live: AtomicBool::new(false),
            chrome,
            patch,
            css,
            menus,
            page: None,
        }
    }

    /// The page the frame is told of, once the values apply.
    pub(crate) fn page(&self) -> Option<&page::Page> {
        self.page.as_ref().filter(|_| self.is_live())
    }

    /// The previewed menus and items, once the values apply.
    pub(crate) fn menus(&self) -> Option<&menus::Previewed> {
        self.is_live().then_some(&self.menus)
    }

    /// The previewed bytes of the option `name`, once the render began.
    pub(crate) fn get(&self, name: &str) -> Option<&[u8]> {
        if !self.live.load(Ordering::Acquire) {
            return None;
        }
        self.values.get(name).map(Vec::as_slice)
    }

    /// The previewed Additional CSS, once the values apply.
    pub(crate) fn css(&self) -> Option<&[u8]> {
        self.css.as_deref().filter(|_| self.is_live())
    }

    /// Whether the values apply.
    pub(crate) fn is_live(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }

    /// `stored` mods with the previewed ones over them, none while the
    /// values do not apply or no mod was previewed.
    pub(crate) fn patched_mods(&self, stored: &[(Key, Value)]) -> Option<Vec<(Key, Value)>> {
        if !self.is_live() || self.patch.is_empty() {
            return None;
        }
        let mut mods = Value::Array(stored.to_vec());
        for (path, value) in &self.patch {
            let path: Vec<&str> = path.iter().map(String::as_str).collect();
            wp_array_set(&mut mods, &path, value.clone());
        }
        mods.as_array().map(<[_]>::to_vec)
    }

    /// The changes of a request that prints no page of the front end.
    pub(crate) fn over(values: HashMap<String, Vec<u8>>, menus: menus::Previewed) -> Self {
        Self::new(values, Chrome::default(), (Patch::new(), None), menus)
    }

    #[cfg(test)]
    pub(crate) fn laid(values: HashMap<String, Vec<u8>>, patch: Patch) -> Self {
        let menus = menus::Previewed::default();
        Self::new(values, Chrome::default(), (patch, None), menus)
    }

    /// The render begins: the values apply from here on.
    pub(crate) fn go_live(&self) {
        self.live.store(true, Ordering::Release);
    }
}

/// The settings' values, and which panels, sections and controls the page
/// makes active.
#[derive(Clone, Debug, Default)]
struct Told {
    values: Vec<(String, Value)>,
    panels: Vec<(String, bool)>,
    sections: Vec<(String, bool)>,
    controls: Vec<(String, bool)>,
}

/// What the preview's scripts carry.
#[derive(Debug, Default)]
pub(crate) struct Chrome {
    uuid: String,
    autosaved: bool,
    channel: Option<String>,
    stylesheet: String,
    dirty: Vec<String>,
    validities: Vec<(String, Vec<Problem>)>,
    told: Told,
    nonces: Vec<(&'static str, String)>,
    own: String,
    classic: bool,
    /// The partials the user may refresh.
    partials: Vec<Partial>,
    /// Set for a request that asks for partials instead of the page.
    refresh: Option<Refresh>,
}

/// What a request's manager keys say.
pub struct Asked {
    uuid: String,
    channel: Option<String>,
    theme: Vec<u8>,
    autosaved: bool,
    customized: Option<Vec<u8>>,
    nonce: Option<Vec<u8>>,
    /// The request's path and query without the manager's keys.
    own: String,
    /// The `partials` field of a form that asks for partials.
    partials: Option<Option<Vec<u8>>>,
}

impl Asked {
    /// `_wp_customize_include()`'s test: a changeset UUID in the query or
    /// the form, named by `sanitize_key()`. The posted values and nonce are
    /// the form's alone.
    pub fn of(
        query: &HashMap<String, String>,
        (form, post): (&Value, bool),
        uri: &axum::http::Uri,
    ) -> Option<Asked> {
        let posted = |name: &str| form.get_str(name).map(Value::to_php_string);
        let given = |name: &str| {
            let text = query.get(name).map(|text| text.as_bytes().to_vec());
            posted(name).or(text).filter(|value| !value.is_empty())
        };
        let raw = given("customize_changeset_uuid")?;
        let channel = given("customize_messenger_channel").map(|channel| sanitize_key(&channel));
        let refresh = form.get_str("wp_customize_render_partials");
        let refresh = refresh.is_some_and(|asked| post && !asked.is_empty());
        let theme = given("customize_theme").or_else(|| given("theme"));
        Some(Asked {
            uuid: sanitize_key(&raw),
            channel: channel.filter(|channel| !channel.is_empty()),
            theme: theme.unwrap_or_default(),
            autosaved: given("customize_autosaved").is_some_and(|value| value != b"0"),
            customized: post.then(|| posted("customized")).flatten(),
            nonce: post
                .then(|| posted("nonce").or_else(|| posted("customize_preview_nonce")))
                .flatten(),
            own: own_url(uri),
            partials: refresh.then(|| posted("partials")),
        })
    }
}

/// `remove_query_arg()` of the keys the manager adds, over the request URI.
pub fn own_url(uri: &axum::http::Uri) -> String {
    const REMOVABLE: [&str; 4] = [
        "customize_theme",
        "customize_changeset_uuid",
        "customize_messenger_channel",
        "customize_autosaved",
    ];
    let kept: Vec<&str> = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| !REMOVABLE.contains(&pair.split('=').next().unwrap_or_default()))
        .collect();
    match kept.is_empty() {
        true => uri.path().to_string(),
        false => format!("{}?{}", uri.path(), kept.join("&")),
    }
}

/// How a request goes on.
pub(crate) enum Begun {
    /// As any page: nothing is previewed.
    Ordinary,
    /// The manager's `wp_die()`.
    Refused(Response),
    /// The overlay is set, and goes live when the page renders.
    Previewing,
}

/// The manager's gate and the overlay, before `wp_loaded`.
pub(crate) async fn begin(site: &Arc<Site>, asked: Asked, viewer: Option<&Arc<Viewer>>) -> Begun {
    if !hyscribe_admin::actions::is_uuid(&asked.uuid) {
        return Begun::Refused(died(site, &asked, "Invalid changeset UUID", None));
    }
    let customize = match viewer {
        Some(viewer) => {
            let (site, viewer, handle) = (Arc::clone(site), Arc::clone(viewer), Handle::current());
            let can = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
                viewer.can_now(&site, handle, CAPABILITY, 0)
            }));
            can.await.unwrap_or(false)
        }
        None => false,
    };
    let found = match site.db.changeset(&asked.uuid).await {
        Ok(found) => found,
        Err(err) => return Begun::Refused(crate::html(crate::database_error(site, &err))),
    };
    let Some(viewer) = viewer.filter(|_| customize) else {
        return match found {
            // PHP previews a changeset for anyone who names its UUID; here
            // only its author sees it (ADR 0037).
            Some(_) => Begun::Ordinary,
            None => Begun::Refused(died(site, &asked, "Non-existent changeset UUID.", Some(0))),
        };
    };
    let stylesheet = site.option("stylesheet");
    if !asked.theme.is_empty() && asked.theme != stylesheet.as_bytes() {
        let message = "Previewing another theme is not supported.";
        let mut refused = died(site, &asked, message, None);
        *refused.status_mut() = StatusCode::NOT_IMPLEMENTED;
        return Begun::Refused(refused);
    }
    match prepare(site, &asked, viewer, (&stylesheet, found)).await {
        Ok(overlay) => {
            // Once per request: a second call finds the first's.
            let _ = site.overlay.set(overlay);
            Begun::Previewing
        }
        Err(err) => Begun::Refused(crate::html(crate::database_error(site, &err))),
    }
}

/// `wp_die( $message, '', 500 )` of the manager, where a messenger channel
/// has its frame told (`$error` is the code it gets).
fn died(site: &Site, asked: &Asked, message: &str, error: Option<i64>) -> Response {
    let title = "WordPress &rsaquo; Error";
    let mut message = message.to_string();
    if let (Some(channel), Some(error)) = (&asked.channel, error) {
        message.push_str(&frame_error(site, channel, error));
    }
    let page = hyscribe_admin::die::page(site.public(), title, &message);
    let mut headers = crate::login::nocache();
    headers.push((header::CONTENT_TYPE, "text/html; charset=UTF-8".to_string()));
    crate::login::response(StatusCode::INTERNAL_SERVER_ERROR, headers, page)
}

/// The scripts that tell the Customizer's frame its preview failed.
fn frame_error(site: &Site, channel: &str, error: i64) -> String {
    let siteurl = site.option("siteurl");
    let data = Value::Array(vec![
        (
            Key::String(b"messengerArgs".to_vec()),
            Value::Array(vec![
                (Key::String(b"channel".to_vec()), text(channel)),
                (
                    Key::String(b"url".to_vec()),
                    text(&format!("{siteurl}/hs-admin/customize")),
                ),
            ]),
        ),
        (Key::String(b"error".to_vec()), Value::Int(error)),
    ]);
    let json = json_encode_localized(&data).unwrap_or_default();
    let json = String::from_utf8_lossy(&json);
    let version = VERSION.trim();
    format!(
        concat!(
            "<script id=\"jquery-core-js\" src=\"{u}/wp-includes/js/jquery/jquery.min.js?ver=3.7.1\"></script>\n",
            "<script id=\"jquery-migrate-js\" src=\"{u}/wp-includes/js/jquery/jquery-migrate.min.js?ver=3.6.0\"></script>\n",
            "<script id=\"underscore-js\" src=\"{u}/wp-includes/js/underscore.min.js?ver=1.13.8\"></script>\n",
            "<script id=\"customize-base-js\" src=\"{u}/wp-includes/js/customize-base.min.js?ver={v}\"></script>\n",
            "<script>\n",
            "\t\t\t( function( api, settings ) {{\n",
            "\t\t\t\tvar preview = new api.Messenger( settings.messengerArgs );\n",
            "\t\t\t\tpreview.send( 'iframe-loading-error', settings.error );\n",
            "\t\t\t}} )( wp.customize, {j} );\n",
            "\t\t\t\n",
            "//# sourceURL=WP_Customize_Manager%3A%3Awp_die\n",
            "</script>\n",
        ),
        u = siteurl,
        v = version,
        j = json,
    )
}

/// The code of a problem that has none of its own.
const INVALID: &str = "invalid_value";

const VERSION: &str = include_str!("../../../wordpress/VERSION");

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn string_key(key: &Key) -> String {
    String::from_utf8_lossy(&key.to_php_string()).into_owned()
}

/// One setting after its callbacks.
struct Prepared {
    id: String,
    kind: String,
    /// Core's own setting of this id, which shapes what the frame is shown.
    core: Option<&'static settings::Core>,
    /// The Widgets panel's setting this is, which shapes it too.
    widget: Option<Widget>,
    /// Whether the value is laid over what the page reads: a theme mod, or
    /// an option core or the extension owns.
    applies: bool,
    /// The sanitized value of a valid posted one.
    value: Option<Value>,
    /// What the validation of a posted value found.
    invalid: Vec<Problem>,
    posted: bool,
    /// What the setting's own default is.
    default: Value,
    /// Whether the user may see and change it.
    allowed: bool,
}

/// What the request carries.
struct Carried {
    /// The user's own changeset's values, then the posted ones over them.
    values: Vec<(String, Value)>,
    /// The ids posted.
    dirty: Vec<String>,
    /// Whether its partials may render: the nonce is the user's, and the
    /// changeset it names, if any, is too.
    trusted: bool,
}

async fn carried(
    site: &Arc<Site>,
    asked: &Asked,
    viewer: &Arc<Viewer>,
    (stylesheet, found): (&str, Option<(u64, String)>),
) -> Result<Carried, hyscribe_db::DbError> {
    let mut values: Vec<(String, Value)> = Vec::new();
    let mut foreign = false;
    if let Some((id, _)) = found.filter(|(_, status)| status != "trash") {
        let post = site.db.post(id).await?;
        let mine = post.filter(|post| post.author == viewer.seen.user);
        foreign = mine.is_none();
        for entry in mine
            .map(|post| changeset_values(&post.content, stylesheet))
            .unwrap_or_default()
        {
            put(&mut values, entry);
        }
    }
    let mut dirty = Vec::new();
    let verified = verified(site, asked, viewer, stylesheet).await;
    if verified {
        for (id, value) in posted_values(asked.customized.as_deref().unwrap_or_default()) {
            dirty.push(id.clone());
            put(&mut values, (id, value));
        }
    }
    Ok(Carried {
        values,
        dirty,
        trusted: verified && !foreign,
    })
}

/// The values a changeset's JSON holds for this theme, at most
/// [`MAX_SETTINGS`], none from JSON over [`MAX_JSON`] bytes or that is no
/// array of entries.
pub fn changeset_values(content: &[u8], stylesheet: &str) -> Vec<(String, Value)> {
    let Some(Value::Array(entries)) = Some(content)
        .filter(|json| json.len() <= MAX_JSON)
        .and_then(json_decode)
    else {
        return Vec::new();
    };
    let taken = entries.iter().take(MAX_SETTINGS);
    taken
        .filter_map(|(key, params)| changeset_entry(&string_key(key), params, stylesheet))
        .collect()
}

/// The values of a posted `customized`, as [`changeset_values`] reads them.
pub fn posted_values(json: &[u8]) -> Vec<(String, Value)> {
    let Some(Value::Array(entries)) = Some(json)
        .filter(|json| json.len() <= MAX_JSON)
        .and_then(json_decode)
    else {
        return Vec::new();
    };
    let taken = entries.into_iter().take(MAX_SETTINGS);
    taken
        .map(|(key, value)| (string_key(&key), value))
        .collect()
}

pub(crate) fn put(values: &mut Vec<(String, Value)>, (id, value): (String, Value)) {
    match values.iter_mut().find(|(held, _)| *held == id) {
        Some(held) => held.1 = value,
        None => values.push((id, value)),
    }
}

/// A changeset's entry as `unsanitized_post_values()` takes it: a theme mod
/// only if it was saved under this theme.
fn changeset_entry(id: &str, params: &Value, stylesheet: &str) -> Option<(String, Value)> {
    let value = params.get_str("value")?.clone();
    let theme_mod = params
        .get_str("type")
        .is_some_and(|kind| kind.to_php_string() == b"theme_mod");
    if !theme_mod {
        return Some((id.to_string(), value));
    }
    let (owner, setting) = id.split_once("::")?;
    (!setting.is_empty() && owner == stylesheet).then(|| (setting.to_string(), value))
}

/// Whether what the form posts may be used: its nonce is the user's for
/// previewing or saving this theme.
async fn verified(site: &Arc<Site>, asked: &Asked, viewer: &Arc<Viewer>, stylesheet: &str) -> bool {
    let Some(nonce) = asked.nonce.clone() else {
        return false;
    };
    let (site, handle, now) = (Arc::clone(site), Handle::current(), now());
    let (user, token) = (viewer.seen.user, viewer.token.clone());
    let actions = [
        format!("preview-customize_{stylesheet}"),
        format!("save-customize_{stylesheet}"),
    ];
    let checked = tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, handle, now);
        reads.act_as(user, token);
        actions
            .iter()
            .any(|action| reads.verify_nonce(&nonce, action))
    });
    checked.await.unwrap_or(false)
}

async fn prepare(
    site: &Arc<Site>,
    asked: &Asked,
    viewer: &Arc<Viewer>,
    (stylesheet, found): (&str, Option<(u64, String)>),
) -> Result<Overlay, hyscribe_db::DbError> {
    let carried = carried(site, asked, viewer, (stylesheet, found)).await?;
    let (values, trusted) = (carried.values, carried.trusted);
    let order: Vec<String> = values.iter().map(|(id, _)| id.clone()).collect();
    let running = site.running.as_ref();
    let classic = running.is_some_and(|running| running.theme.is_classic());
    let mut chrome = Chrome {
        uuid: asked.uuid.clone(),
        autosaved: asked.autosaved,
        channel: asked.channel.clone(),
        stylesheet: stylesheet.to_string(),
        dirty: carried.dirty,
        validities: Vec::new(),
        told: Told::default(),
        nonces: nonces(site, viewer, (stylesheet, classic)),
        own: asked.own.clone(),
        classic,
        partials: Vec::new(),
        refresh: asked
            .partials
            .clone()
            .map(|partials| Refresh { partials, trusted }),
    };
    if site.running.is_some() {
        crate::extensions::customize_register();
    }
    let (held, handle) = (Arc::clone(site), Handle::current());
    let previewer = viewer;
    let (viewer, own) = (Arc::clone(viewer), stylesheet.to_string());
    let job = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
        let reads = LoginReads::new(&held, handle.clone(), now());
        let salt = held.salt("auth", |name| {
            hyscribe_render::site::Site::option(&reads.reads, name)
        });
        let front = Front {
            site: &held,
            running: held.running.as_ref(),
            handle: handle.clone(),
            viewer: &viewer,
            ctx: Context {
                user: viewer.seen.user,
                can_publish: false,
                home: held.home.clone().into(),
                upload_host: Vec::new(),
                unfiltered_html: viewer.can_now(&held, handle.clone(), "unfiltered_html", 0),
                is_admin: false,
                constants: held.constants,
                now: 0,
            },
            salt: salt.as_deref(),
        };
        let (prepared, menus) = settings((&held, &front), &viewer, handle.clone(), (&own, values));
        let mut partials = partials::registered(held.running.as_ref());
        partials.retain(|partial| {
            let capability = partial.capability.as_deref();
            capability.is_none_or(|name| viewer.can_now(&held, handle.clone(), name, 0))
        });
        let before = reads.reads.mods(&own, false);
        let ctx = front.ctx;
        (prepared, salt, ctx, menus, partials, before)
    }));
    let Ok((prepared, salt, ctx, menus, mut partials, before)) = job.await else {
        let none = menus::Previewed::default();
        return Ok(Overlay::new(
            HashMap::new(),
            chrome,
            (Vec::new(), None),
            none,
        ));
    };
    let front = Front {
        site,
        running: site.running.as_ref(),
        handle: Handle::current(),
        viewer: previewer,
        ctx,
        salt: salt.as_deref(),
    };
    let laid = lay((site, &front), (stylesheet, before), &prepared, &mut chrome);
    chrome.told.values = laid.shown;
    chrome.told.values.extend(menus.shown.iter().cloned());
    chrome.validities.extend(menus.validities.iter().cloned());
    partials.retain(|partial| partials::permitted(partial, &chrome));
    chrome.partials = partials;
    let at = |id: &String| order.iter().position(|posted| posted == id);
    chrome.validities.sort_by_key(|(id, _)| at(id));
    let page = page::Page::new(chrome.refresh.is_some());
    let css = (laid.patch, laid.css);
    let mut overlay = Overlay::new(laid.options, chrome, css, menus);
    overlay.page = Some(page);
    Ok(overlay)
}

fn nonces(
    site: &Site,
    viewer: &Viewer,
    (stylesheet, classic): (&str, bool),
) -> Vec<(&'static str, String)> {
    let mut reads = LoginReads::new(site, Handle::current(), now());
    reads.act_as(viewer.seen.user, viewer.token.clone());
    let actions = [
        ("save", format!("save-customize_{stylesheet}")),
        ("preview", format!("preview-customize_{stylesheet}")),
        ("switch_themes", "switch_themes".to_string()),
        (
            "dismiss_autosave_or_lock",
            "customize_dismiss_autosave_or_lock".to_string(),
        ),
        (
            "override_lock",
            "customize_override_changeset_lock".to_string(),
        ),
        ("trash", "trash_customize_changeset".to_string()),
        ("update-widget", "update-widget".to_string()),
        ("customize-menus", "customize-menus".to_string()),
    ];
    let actions = actions.into_iter();
    let nonces = actions
        .filter(|(name, _)| classic || *name != "update-widget")
        .map(|(name, action)| (name, reads.guest_nonce(&action, None)));
    // The salt may be one the database keeps.
    tokio::task::block_in_place(|| nonces.collect())
}

/// What core's settings read of the site while a preview checks them.
struct Front<'a> {
    site: &'a Arc<Site>,
    running: Option<&'a Running>,
    handle: Handle,
    viewer: &'a Viewer,
    /// Who previews, for the HTML the texts of an item or a widget keep.
    ctx: Context,
    /// `wp_salt( 'auth' )`, which signs the widgets' instances.
    salt: Option<&'a [u8]>,
}

impl Front<'_> {
    fn support_args(&self, feature: &str) -> Value {
        support_args_of(self.running, feature)
    }
}

impl settings::Reads for Front<'_> {
    fn option(&self, name: &str) -> Value {
        match maybe_unserialize(self.site.raw_option(name)) {
            Maybe::Value(value) => value,
            _ => Value::String(self.site.raw_option(name).to_vec()),
        }
    }

    fn supports(&self, args: &[&str]) -> bool {
        supports_in(&|feature| self.support_args(feature), args)
    }

    fn support(&self, feature: &str, key: &str) -> Value {
        support_in(&|feature| self.support_args(feature), feature, key)
    }

    fn directory_uris(&self) -> (String, String) {
        let site = self.site;
        directory_uris_of(
            &site.option("siteurl"),
            &site.option("template"),
            &site.option("stylesheet"),
        )
    }

    fn attachment(&self, id: u64) -> Option<settings::Attachment> {
        use hyscribe_render::site::Site as _;
        let reads = Reads::new(self.site, self.handle.clone());
        let post = reads
            .post(id)
            .filter(|post| post.post_type == "attachment")?;
        let file = reads.post_meta(id, "_wp_attached_file").unwrap_or_default();
        let size = self.site.uploads.as_ref();
        let size = size.and_then(|uploads| uploads.file_size(&file).flatten());
        Some(settings::Attachment {
            mime: post.mime_type,
            file: String::from_utf8_lossy(&file).into_owned(),
            size: size.unwrap_or(0),
        })
    }

    fn context(&self) -> Context {
        self.ctx.clone()
    }

    fn classic_theme(&self) -> bool {
        self.running
            .is_some_and(|running| running.theme.is_classic())
    }

    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hash_hmac_md5(data, self.salt?))
    }

    fn unfiltered_html(&self) -> bool {
        self.ctx.unfiltered_html
    }

    fn created_post(&self, id: u64) -> bool {
        use hyscribe_render::site::Site as _;
        let post = Reads::new(self.site, self.handle.clone()).post(id);
        let post = post.filter(|post| matches!(post.status.as_str(), "auto-draft" | "draft"));
        post.is_some_and(|post| {
            let can = |cap: &str, id| self.viewer.can_now(self.site, self.handle.clone(), cap, id);
            let publish = post_type_cap(&post.post_type, "publish_posts");
            publish.is_some_and(|cap| can(&cap, 0)) && can("edit_post", id)
        })
    }

    fn image_sizes(&self) -> Vec<String> {
        let added = self.site.added_image_sizes().into_iter();
        let core = IMAGE_SIZES.map(String::from).into_iter();
        core.chain(added.map(|size| size.name)).collect()
    }
}

/// Whether a core setting's value is laid over what the page reads: what
/// `update()` stores or removes, and the header image, which `update()`
/// leaves to its data.
fn previewable(core: &settings::Core) -> bool {
    core.id == "header_image" || core.update != Update::Nothing
}

/// What `sanitize_option()` makes of a previewed option, as PHP's preview
/// shows it: the options of the Customizer's own settings only.
fn as_option(core: &settings::Core, value: Value) -> Value {
    if core.kind_name() != "option" {
        return value;
    }
    match core.id {
        "blogname" | "blogdescription" => {
            Value::String(esc_html(&value.to_php_string()).into_bytes())
        }
        "page_on_front" | "page_for_posts" | "site_icon" => {
            Value::Int(i64::try_from(absint(&value)).unwrap_or(i64::MAX))
        }
        "show_on_front" if value.as_bytes() != Some(b"page") => Value::String(b"posts".to_vec()),
        _ => value,
    }
}

/// Each registered setting held to its capability and theme support, its
/// value validated and sanitized by its callbacks: a theme's, then core's.
fn settings(
    (site, front): (&Arc<Site>, &Front),
    viewer: &Viewer,
    handle: Handle,
    (stylesheet, values): (&str, Vec<(String, Value)>),
) -> (Vec<Prepared>, menus::Previewed) {
    let running = site.running.as_ref();
    let mut prepared = Vec::new();
    if let Some(running) = running {
        theme_settings(
            (site, front),
            running,
            viewer,
            &handle,
            &values,
            &mut prepared,
        );
    }
    let chain = chain::Site {
        reads: front,
        running,
        stylesheet,
    };
    let custom_css = settings::custom_css_id(stylesheet);
    let core = settings::CORE.iter().map(|core| (core.id, core));
    let css = settings::core(&custom_css, stylesheet).map(|core| (custom_css.as_str(), core));
    for (id, core) in core.chain(css) {
        let replaced = running.is_some_and(|running| running.theme.setting(id).is_some());
        if replaced || !core.registered(front) || !previewable(core) {
            continue;
        }
        let setting = chain::Setting::Core(core);
        let can = viewer.can_now(site, handle.clone(), core.capability, 0);
        let allowed = can && setting.supported(&chain);
        let given = values.iter().find(|(given, _)| given == id).map(|(_, v)| v);
        let problems = given.map_or_else(Vec::new, |value| setting.problems(&chain, id, value));
        let clean = given.filter(|_| problems.is_empty());
        let value = clean
            .and_then(|value| setting.sanitize(&chain, id, value).value())
            .map(|value| as_option(core, value));
        prepared.push(Prepared {
            id: id.to_string(),
            kind: core.kind_name().to_string(),
            core: Some(core),
            widget: None,
            applies: true,
            value: value.filter(|value| {
                let array = matches!(value, Value::Array(_));
                allowed && (!array || core.update == Update::HeaderImage)
            }),
            invalid: problems,
            posted: given.is_some_and(|value| *value != Value::Null),
            default: core.default_value(front),
            allowed,
        });
    }
    let can = viewer.can_now(site, handle, CAPABILITY, 0);
    widget_settings((site, &chain), &values, can, &mut prepared);
    let changed = menus::Previewed::new(&chain, &values, viewer.seen.user);
    prepared.push(created_posts(&chain, &values, can));
    if let Some(running) = running {
        // A theme with a location supports menus, which it cannot take back.
        let allowed = can;
        let locations = running.theme.menus();
        for (id, given) in &values {
            let location = crate::customize::menus::location(id);
            if !location.is_some_and(|name| locations.iter().any(|(known, _)| known == name)) {
                continue;
            }
            prepared.push(Prepared {
                id: id.clone(),
                kind: "theme_mod".into(),
                core: None,
                widget: None,
                applies: true,
                value: allowed.then(|| Value::Int(given.to_int())),
                invalid: Vec::new(),
                posted: true,
                default: Value::Int(0),
                allowed,
            });
        }
    }
    (prepared, changed)
}

/// The setting of the posts made for the changeset's menus.
fn created_posts(chain: &chain::Site, values: &[(String, Value)], allowed: bool) -> Prepared {
    let setting = chain::Setting::Menus(Menus::Created);
    let given = values.iter().find(|(id, _)| id == CREATED);
    let value = given.map(|(_, value)| setting.sanitize(chain, CREATED, value));
    Prepared {
        id: CREATED.into(),
        kind: setting.kind(),
        core: None,
        widget: None,
        applies: true,
        value: value.and_then(|value| match value {
            settings::Sanitized::Value(ids) if allowed => Some(ids),
            _ => None,
        }),
        invalid: Vec::new(),
        posted: given.is_some(),
        default: Value::Array(Vec::new()),
        allowed,
    }
}

/// The settings of the Widgets panel, which a classic theme has: those the
/// values name, then each registered widget's and each registered sidebar's.
fn widget_settings(
    (site, chain): (&Site, &chain::Site),
    values: &[(String, Value)],
    allowed: bool,
    prepared: &mut Vec<Prepared>,
) {
    if !chain.reads.classic_theme() {
        return;
    }
    let named = |id: &str| match chain.find(id) {
        chain::Lookup::Known(chain::Setting::Widget(widget)) => Some(widget),
        _ => None,
    };
    let ids = values.iter().map(|(id, _)| id.clone());
    let mut ids: Vec<String> = ids.filter(|id| named(id).is_some()).collect();
    let posted: Vec<_> = ids.iter().filter_map(|id| widgets::numbered(id)).collect();
    let stored = |name: &str| site.options.get(name).cloned();
    let registered = widgets::registered(&stored, &posted).into_iter();
    let registered = registered.map(|(base, number)| format!("widget_{base}[{number}]"));
    let sidebars = chain.running.map(|running| running.theme.registered().1);
    let sidebars = sidebars.unwrap_or_default().into_iter();
    let sidebars = sidebars.map(|sidebar| String::from_utf8_lossy(&sidebar.id).into_owned());
    let sidebars = std::iter::once("wp_inactive_widgets".to_string()).chain(sidebars);
    let sidebars = sidebars.map(|sidebar| format!("sidebars_widgets[{sidebar}]"));
    for id in registered.chain(sidebars) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    for (id, widget) in ids
        .into_iter()
        .filter_map(|id| named(&id).map(|widget| (id, widget)))
    {
        let setting = chain::Setting::Widget(widget.clone());
        let given = values.iter().find(|(known, _)| *known == id);
        let given = given.map(|(_, value)| value);
        let problems = given.map_or_else(Vec::new, |value| setting.problems(chain, &id, value));
        let clean = given.filter(|_| allowed && problems.is_empty());
        let value = clean.and_then(|value| setting.sanitize(chain, &id, value).value());
        prepared.push(Prepared {
            id,
            kind: setting.kind(),
            core: None,
            widget: Some(widget),
            applies: true,
            value,
            invalid: problems,
            posted: given.is_some(),
            default: Value::Array(Vec::new()),
            allowed,
        });
    }
}

/// The settings a theme registered.
fn theme_settings(
    (site, front): (&Arc<Site>, &Front),
    running: &Running,
    viewer: &Viewer,
    handle: &Handle,
    values: &[(String, Value)],
    prepared: &mut Vec<Prepared>,
) {
    let theme = &running.theme;
    let request = &running.request;
    for setting in theme.customized(CustomizeKind::Setting) {
        let can = viewer.can_now(site, handle.clone(), &setting.capability(), 0);
        let supported = setting
            .theme_supports()
            .iter()
            .all(|feature| !theme.theme_support(feature).is_empty());
        let given = values
            .iter()
            .find(|(id, _)| id == setting.key())
            .map(|(_, value)| value);
        let coded = |message: String| (INVALID.to_string(), message);
        let invalid = given.map_or_else(Vec::new, |value| setting.validate(request, value));
        let mut invalid: Vec<Problem> = invalid.into_iter().map(coded).collect();
        let clean = given.filter(|_| invalid.is_empty());
        let stored = |name: &str| settings::Reads::option(front, name);
        let value = match clean.map(|value| setting.post_value(request, &stored, value.clone())) {
            None => None,
            Some(Sanitized::Value(value)) => Some(value),
            Some(Sanitized::Null) => {
                invalid.push(coded("Invalid value.".into()));
                None
            }
            Some(Sanitized::Invalid(problems)) => {
                invalid = problems;
                None
            }
        };
        let kind = setting.kind();
        let (base, _) = settings::split_id(setting.key());
        let applies = match kind.as_str() {
            "theme_mod" => true,
            "option" => request.owns_option(setting.slug(), &base),
            _ => false,
        };
        let kind_is_not_option = kind != "option";
        prepared.push(Prepared {
            id: setting.key().to_string(),
            kind,
            core: None,
            widget: None,
            applies,
            value: value.filter(|_| can && supported),
            invalid,
            posted: given.is_some_and(|value| *value != Value::Null),
            default: setting.default_value(),
            // An option the theme does not own is neither read nor shown.
            allowed: can && supported && (applies || kind_is_not_option),
        });
    }
}

/// The stored option as an array, empty where it is none or no array.
fn stored(site: &Site, name: &str) -> Value {
    match maybe_unserialize(site.raw_option(name)) {
        Maybe::Value(array @ Value::Array(_)) => array,
        _ => Value::Array(Vec::new()),
    }
}

/// How a previewed option is held: `maybe_serialize()`, which also
/// serializes a text that would read back as serialized data.
fn kept(value: &Value) -> Vec<u8> {
    let text = value.to_php_string();
    match value {
        Value::Array(_) => encode(value),
        _ if is_serialized(&text, false) => encode(&Value::String(text)),
        _ => text,
    }
}

/// What the settings lay over the options, what each shows, the theme mods
/// they change and the Additional CSS.
struct Laid {
    options: HashMap<String, Vec<u8>>,
    shown: Vec<(String, Value)>,
    patch: Patch,
    css: Option<Vec<u8>>,
}

/// The values to lay over the options, and what each setting shows.
fn lay(
    (site, front): (&Site, &Front),
    (stylesheet, before): (&str, Value),
    prepared: &[Prepared],
    chrome: &mut Chrome,
) -> Laid {
    let widgets = prepared.iter().filter(|setting| setting.widget.is_some());
    let widgets = widgets.filter_map(|setting| widgets::numbered(&setting.id));
    let widgets: Vec<Vec<u8>> = widgets
        .map(|(base, number)| format!("{base}-{number}").into_bytes())
        .collect();
    let running = site.running.as_ref();
    let mut patch = Vec::new();
    let mods_name = format!("theme_mods_{stylesheet}");
    let mut mods = before.clone();
    let mut options: HashMap<String, Value> = HashMap::new();
    let mut laid_mods = false;
    let mut css = None;
    let mut shown = Vec::new();
    for setting in prepared {
        let (base, keys) = settings::split_id(&setting.id);
        let path: Vec<&str> = std::iter::once(base.as_str())
            .chain(keys.iter().map(String::as_str))
            .collect();
        let kept = original(site, setting, (&before, &path, &base, &keys));
        // PHP registers the widgets before it previews by their default the
        // instances nobody posted, so those are not laid.
        let instance = matches!(setting.widget, Some(Widget::Instance(_)));
        let previewed = match (&setting.value, setting.applies, &kept) {
            (Some(value), true, _) => Some(value.clone()),
            // As `WP_Customize_Setting::preview()` does, a setting of a
            // theme with nothing stored is previewed as its default.
            (None, true, None)
                if setting.allowed && setting.core.is_none() && (setting.posted || !instance) =>
            {
                Some(setting.default.clone())
            }
            _ => None,
        };
        if let Some(value) = &previewed {
            match setting.kind.as_str() {
                "theme_mod" => {
                    wp_array_set(&mut mods, &path, value.clone());
                    patch.push((
                        path.iter().map(|step| (*step).to_string()).collect(),
                        value.clone(),
                    ));
                    laid_mods = true;
                }
                "custom_css" => css = Some(value.to_php_string()),
                _ => {
                    let held = options
                        .entry(base.clone())
                        .or_insert_with(|| stored(site, &base));
                    match keys.is_empty() {
                        true => *held = value.clone(),
                        false => {
                            let steps: Vec<&str> = keys.iter().map(String::as_str).collect();
                            wp_array_set(held, &steps, value.clone());
                            // `wp_convert_widget_settings()` marks what lacks it.
                            if instance {
                                wp_array_set(held, &["_multiwidget"], Value::Int(1));
                            }
                        }
                    }
                }
            }
        }
        let current = previewed
            .or(kept)
            .unwrap_or_else(|| setting.default.clone());
        if setting.posted {
            chrome
                .validities
                .push((setting.id.clone(), setting.invalid.clone()));
        }
        if setting.allowed {
            let current = match (setting.core, &setting.widget) {
                (Some(core), _) => core.for_js(current),
                (None, Some(widget)) => widget.for_js(front, &widgets, current),
                (None, None) => current,
            };
            shown.push((setting.id.clone(), js_value(current)));
        }
    }
    let mut laid = HashMap::new();
    if laid_mods {
        laid.insert(mods_name, encode(&mods));
    }
    for (name, value) in options {
        laid.insert(name, kept(&value));
    }
    chrome_active(running, chrome);
    Laid {
        options: laid,
        shown,
        patch,
        css,
    }
}

/// `WP_Customize_Setting::js_value()`: a text with its entities decoded.
fn js_value(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(html_entity_decode_quotes(&text)),
        other => other,
    }
}

/// The value a setting has stored apart from the preview, none where it has
/// none (a null is none).
fn original(
    site: &Site,
    setting: &Prepared,
    (mods, path, base, keys): (&Value, &[&str], &str, &[String]),
) -> Option<Value> {
    let found = match setting.kind.as_str() {
        "theme_mod" => mods.get_path(path).cloned(),
        "option" => {
            let raw = site.raw_option(base);
            let value = match maybe_unserialize(raw) {
                Maybe::Value(value) => value,
                _ => Value::String(raw.to_vec()),
            };
            match (raw.is_empty(), keys.is_empty()) {
                (true, _) => None,
                (false, true) => Some(value),
                (false, false) => {
                    let steps: Vec<&str> = keys.iter().map(String::as_str).collect();
                    value.get_path(&steps).cloned()
                }
            }
        }
        _ => None,
    };
    found.filter(|value| *value != Value::Null)
}

fn chrome_active(running: Option<&Running>, chrome: &mut Chrome) {
    let Some(running) = running else {
        core_chrome(&mut chrome.told);
        return;
    };
    let active = |kind| {
        let entries = running.theme.customized(kind);
        entries
            .iter()
            .map(|entry| (entry.key().to_string(), entry.active(&running.request)))
            .collect::<Vec<_>>()
    };
    chrome.told.panels = active(CustomizeKind::Panel);
    chrome.told.sections = active(CustomizeKind::Section);
    chrome.told.controls = active(CustomizeKind::Control);
    core_chrome(&mut chrome.told);
}

/// What core's own panels, sections and controls are said to be in the
/// preview's `activePanels`, `activeSections` and `activeControls`. The
/// script deactivates a construct PHP made that these leave out, so every
/// one core registers is named, active, until its `active_callback` is
/// answered for the page (the Homepage Settings section, the header video
/// controls). The Menus and Widgets panels' are [`page::panels`].
fn core_chrome(told: &mut Told) {
    const SECTIONS: &[&str] = &[
        "title_tagline",
        "colors",
        "header_image",
        "background_image",
        "static_front_page",
        "custom_css",
        "installed_themes",
        "wporg_themes",
    ];
    const CONTROLS: &[&str] = &[
        "blogname",
        "blogdescription",
        "header_text",
        "site_icon",
        "custom_logo",
        "display_header_text",
        "header_textcolor",
        "background_color",
        "header_video",
        "external_header_video",
        "header_image",
        "background_image",
        "background_preset",
        "background_position",
        "background_size",
        "background_repeat",
        "background_attachment",
        "show_on_front",
        "page_on_front",
        "page_for_posts",
        "custom_css",
    ];
    name(&mut told.panels, "themes", true);
    for id in SECTIONS {
        name(&mut told.sections, id, true);
    }
    for id in CONTROLS {
        name(&mut told.controls, id, true);
    }
}

/// Says whether `id` is active, unless a theme's own of that id has.
fn name(told: &mut Vec<(String, bool)>, id: &str, active: bool) {
    if !told.iter().any(|(known, _)| known == id) {
        told.push((id.to_string(), active));
    }
}

impl Overlay {
    /// What the preview's frame is given.
    pub(crate) fn chrome(&self) -> &Chrome {
        &self.chrome
    }
}

fn pairs(entries: &[(String, bool)]) -> Value {
    let key = |id: &String| Key::String(id.clone().into_bytes());
    Value::Array(
        entries
            .iter()
            .map(|(id, on)| (key(id), Value::Bool(*on)))
            .collect(),
    )
}

fn object(entries: Vec<(&str, Value)>) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

/// What each posted value's validation found, as
/// `prepare_setting_validity_for_js()` gives it: `true` for a valid one, else
/// the messages of each code.
fn validities(chrome: &Chrome) -> Value {
    let notes = |problems: &[Problem]| {
        let mut codes: Vec<(Key, Vec<&str>)> = Vec::new();
        for (code, message) in problems {
            let code = Key::String(code.clone().into_bytes());
            match codes.iter_mut().find(|(held, _)| *held == code) {
                Some((_, messages)) => messages.push(message),
                None => codes.push((code, vec![message])),
            }
        }
        let note = |messages: Vec<&str>| {
            object(vec![
                ("message", text(&messages.join(" "))),
                ("data", Value::Null),
            ])
        };
        let codes = codes.into_iter();
        Value::Array(codes.map(|(code, said)| (code, note(said))).collect())
    };
    let validities = chrome.validities.iter().map(|(id, problems)| {
        let validity = match problems.is_empty() {
            true => Value::Bool(true),
            false => notes(problems),
        };
        (Key::String(id.clone().into_bytes()), validity)
    });
    Value::Array(validities.collect())
}

/// `customize_preview_settings()`'s data: the manager's keys for the frame.
fn settings_json(site: &Site, chrome: &Chrome, told: &Told) -> String {
    let home = format!("{}/", site.home);
    let host = home
        .split_once("://")
        .map_or(home.as_str(), |(_, rest)| rest);
    let host = host.split('/').next().unwrap_or_default();
    let nonces = chrome
        .nonces
        .iter()
        .map(|(name, nonce)| (*name, text(nonce)))
        .collect();
    let l10n = [
        ("shiftClickToEdit", "Shift-click to edit this element."),
        ("linkUnpreviewable", "This link is not live-previewable."),
        ("formUnpreviewable", "This form is not live-previewable."),
    ];
    let data = object(vec![
        (
            "changeset",
            object(vec![
                ("uuid", text(&chrome.uuid)),
                ("autosaved", Value::Bool(chrome.autosaved)),
            ]),
        ),
        (
            "timeouts",
            object(vec![
                ("selectiveRefresh", Value::Int(250)),
                ("keepAliveSend", Value::Int(1000)),
            ]),
        ),
        (
            "theme",
            object(vec![
                ("stylesheet", text(&chrome.stylesheet)),
                ("active", Value::Bool(true)),
                ("isBlockTheme", Value::Bool(!chrome.classic)),
            ]),
        ),
        (
            "url",
            object(vec![
                ("self", text(&chrome.own)),
                ("allowed", Value::Array(vec![(Key::Int(0), text(&home))])),
                (
                    "allowedHosts",
                    Value::Array(vec![(Key::Int(0), text(host))]),
                ),
                ("isCrossDomain", Value::Bool(false)),
            ]),
        ),
        (
            "channel",
            chrome.channel.as_deref().map_or(Value::Null, text),
        ),
        ("activePanels", pairs(&told.panels)),
        ("activeSections", pairs(&told.sections)),
        ("activeControls", pairs(&told.controls)),
        ("settingValidities", validities(chrome)),
        ("nonce", object(nonces)),
        (
            "l10n",
            object(l10n.map(|(key, message)| (key, text(message))).to_vec()),
        ),
        (
            "_dirty",
            Value::Array(
                chrome
                    .dirty
                    .iter()
                    .enumerate()
                    .map(|(at, id)| (Key::Int(at.cast_signed() as i64), text(id)))
                    .collect(),
            ),
        ),
    ]);
    String::from_utf8_lossy(&json_encode_localized(&data).unwrap_or_default()).into_owned()
}

/// `customize_preview_settings()`: the settings and each shown value.
fn settings_script(site: &Site, chrome: &Chrome, told: &Told) -> String {
    let mut script = format!(
        "<script>\n\t\t\tvar _wpCustomizeSettings = {};\n\t\t\t_wpCustomizeSettings.values = {{}};\n\t\t\t(function( v ) {{\n",
        settings_json(site, chrome, told),
    );
    let lines: Vec<String> = told
        .values
        .iter()
        .map(|(id, value)| {
            let id = json_encode_localized(&text(id)).unwrap_or_default();
            let json = json_encode_localized(value).unwrap_or_default();
            format!(
                "v[{}] = {};",
                String::from_utf8_lossy(&id),
                String::from_utf8_lossy(&json)
            )
        })
        .collect();
    script.push_str("\t\t\t\t");
    script.push_str(&lines.join("\n"));
    script.push_str("\n\t\t\t})( _wpCustomizeSettings.values );\n\t\t\n//# sourceURL=WP_Customize_Manager%3A%3Acustomize_preview_settings\n</script>\n");
    script
}

const LOADING_STYLE: &str = "\t\t<style>
\t\t\tbody.wp-customizer-unloading {
\t\t\t\topacity: 0.25;
\t\t\t\tcursor: progress !important;
\t\t\t\t-webkit-transition: opacity 0.5s;
\t\t\t\ttransition: opacity 0.5s;
\t\t\t}
\t\t\tbody.wp-customizer-unloading * {
\t\t\t\tpointer-events: none !important;
\t\t\t}
\t\t\tform.customize-unpreviewable,
\t\t\tform.customize-unpreviewable input,
\t\t\tform.customize-unpreviewable select,
\t\t\tform.customize-unpreviewable button,
\t\t\ta.customize-unpreviewable,
\t\t\tarea.customize-unpreviewable {
\t\t\t\tcursor: not-allowed !important;
\t\t\t}
\t\t</style>
";

/// `WP_Customize_Manager::remove_frameless_preview_messenger_channel()`.
const FRAMELESS_SCRIPT: &str = "\t\t<script>
\t\t( function() {
\t\t\tif ( parent !== window ) {
\t\t\t\treturn;
\t\t\t}
\t\t\tconst url = new URL( location.href );
\t\t\tif ( url.searchParams.has( 'customize_messenger_channel' ) ) {
\t\t\t\turl.searchParams.delete( 'customize_messenger_channel' );
\t\t\t\tlocation.replace( url );
\t\t\t}
\t\t} )();
\t\t
//# sourceURL=WP_Customize_Manager%3A%3Aremove_frameless_preview_messenger_channel
</script>
";

/// The scripts of the preview, for the page's own footer to print among
/// the theme's.
fn preview_scripts(classic: bool) -> impl Iterator<Item = &'static str> {
    let core = ["customize-preview", "customize-selective-refresh"].into_iter();
    let widgets = classic.then_some("customize-preview-widgets");
    let menus = std::iter::once("customize-preview-nav-menus");
    core.chain(widgets).chain(menus)
}

/// `WP_Customize_Widgets::print_preview_css()`.
const WIDGETS_STYLE: &str = "\t\t<style>
\t\t.widget-customizer-highlighted-widget {
\t\t\toutline: none;
\t\t\t-webkit-box-shadow: 0 0 2px rgba(30, 140, 190, 0.8);
\t\t\tbox-shadow: 0 0 2px rgba(30, 140, 190, 0.8);
\t\t\tposition: relative;
\t\t\tz-index: 1;
\t\t}
\t\t</style>
\t\t";

/// The scripts of the preview `document` has not printed, for a page with
/// no footer of the theme's.
fn scripts(site: &Site, document: &str, classic: bool) -> String {
    let printed: Vec<String> = document
        .split("<script")
        .skip(1)
        .filter_map(|tag| {
            let tag = tag.split_once('>').map_or(tag, |(tag, _)| tag);
            tag.split_once("id=\"")?.1.split_once('"')
        })
        .filter_map(|(id, _)| Some(id.strip_suffix("-js")?.to_string()))
        .collect();
    let mut assets = Assets::new();
    preview_scripts(classic).for_each(|script| assets.enqueue_script(script));
    assets.scripts_done(&printed);
    let urls = LoginReads::new(site, Handle::current(), now());
    let mut html = assets.print_head_scripts(&urls);
    html.extend(assets.print_footer_scripts(&urls));
    String::from_utf8_lossy(&html).into_owned()
}

/// The preview's own markup in a page: `noindex` among the robots, the
/// loading style and stylesheet in the head, and the scripts and settings
/// before the body ends.
pub(crate) fn dress(
    site: &Site,
    viewer: &Viewer,
    document: String,
) -> Result<String, hyscribe_db::DbError> {
    let Some(overlay) = site.overlay.get() else {
        return Ok(document);
    };
    let chrome = overlay.chrome();
    let mut told = chrome.told.clone();
    let widgets = tokio::task::block_in_place(|| page::panels(site, viewer, &mut told))?;
    let siteurl = site.option("siteurl");
    let version = VERSION.trim();
    let style = if chrome.classic { WIDGETS_STYLE } else { "" };
    let frameless = chrome.channel.as_ref().map_or("", |_| FRAMELESS_SCRIPT);
    let head = format!(
        "{style}<link rel='stylesheet' id='customize-preview-css' href='{siteurl}/wp-includes/css/customize-preview.min.css?ver={version}' media='all' />\n{LOADING_STYLE}{frameless}"
    );
    let scripts = tokio::task::block_in_place(|| scripts(site, &document, chrome.classic));
    let foot = [
        scripts,
        page::menus_script(overlay),
        settings_script(site, chrome, &told),
        partials::exports(chrome),
        widgets,
    ]
    .concat();
    let document = noindex(document);
    let mut document = insert_before(document, "</head>", &head);
    // A page whose theme prints no closing tag still gets the scripts.
    if !document.contains("</body>") {
        document.push_str(&foot);
        return Ok(document);
    }
    Ok(insert_before(document, "</body>", &foot))
}

fn insert_before(mut document: String, marker: &str, added: &str) -> String {
    if let Some(at) = document.rfind(marker) {
        document.insert_str(at, added);
    }
    document
}

/// `wp_robots_no_robots()`: `noindex, follow` joins the robots meta, or is one.
fn noindex(document: String) -> String {
    let marker = "<meta name='robots' content='";
    let split = document
        .split_once(marker)
        .and_then(|(before, rest)| Some((before, rest.split_once('\'')?)));
    match split {
        Some((before, (directives, after))) => {
            format!("{before}{marker}{directives}, noindex, follow'{after}")
        }
        None => insert_before(
            document,
            "</head>",
            "<meta name='robots' content='noindex, follow' />\n",
        ),
    }
}

/// `customize_preview_init()`'s headers on top of the page's own.
pub(crate) fn mark(headers: &mut HeaderMap) {
    sending::close(headers);
    let robots = HeaderValue::from_static(ROBOTS);
    headers.insert("x-robots", robots.clone());
    headers.insert("x-robots-tag", robots);
    headers.insert(
        header::X_FRAME_OPTIONS,
        HeaderValue::from_static("SAMEORIGIN"),
    );
}

/// The query keys of answers that are no page: a preview never reaches them.
const NOT_PAGES: [&str; 7] = [
    "feed",
    "sitemap",
    "sitemap-stylesheet",
    "robots",
    "rest_route",
    "doing_wp_cron",
    "xmlrpc",
];

/// The manager's keys of a page request, none for anything but a page.
pub(crate) fn wanted(
    query: &HashMap<String, String>,
    (headers, body, post): (&HeaderMap, &[u8], bool),
    uri: &axum::http::Uri,
) -> Option<Asked> {
    let page = query.keys().all(|key| !NOT_PAGES.contains(&key.as_str()));
    let form = match post {
        true => crate::trackback::form(headers, body),
        false => Value::Array(Vec::new()),
    };
    Asked::of(query, (&form, post), uri).filter(|_| page && !crate::trackback::is_file(uri.path()))
}

/// The render begins: the previewed values apply from here on, to the mods
/// the request has read too.
pub(crate) fn go_live(site: &Site) {
    site.overlay.get().into_iter().for_each(Overlay::go_live);
    if let Some(running) = &site.running {
        running.theme.forget_mods();
        for script in preview_scripts(running.theme.is_classic()) {
            // A script of core's is always queued.
            let _ = running.theme.enqueue(AssetKind::Script, script);
        }
    }
}

#[cfg(test)]
mod tests;
