// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's screen (`customize.php`, ADR 0037): who is let in, which
//! arguments end the request before the page is built, and the page.

mod controls;
pub(crate) mod env;
pub(crate) mod menus;
mod model;
mod own;
mod preview;
mod widgets;

use hyscribe_admin::actions::{ActionSite, Asked};
use hyscribe_admin::admin_bar::Browser;
use hyscribe_admin::customize::{Frame, page};
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::nav_menus::customize::{available, found};
use hyscribe_admin::page::{Request, without_removable};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_ext::CustomizeKind::{Control, Panel, Section};
use hyscribe_kses::sanitize_key;
use hyscribe_phpser::{Value, parse_str, remove_query_arg};
use hyscribe_render::date::format_unix;

use self::env::{Changeset, Changesets, Env};
use self::model::Inputs;
use self::preview::Preview;
use super::Admin;
use crate::customize_preview::{posted_values, put};

/// `wp_die()`'s message for a user who may not edit the changeset opened.
const NOT_EDITABLE: &str = "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit this changeset.</p>";

/// `wp_die()`'s message for a user without `customize`.
const REFUSED: &str = "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to customize this site.</p>";

/// The screen's answer: a refusal for a user who cannot customize, then for
/// a `changeset_uuid` that is none, else the page; none where it shows
/// something that is not ported.
pub(super) fn customize(admin: &Admin, query: &str, request: &Request) -> Option<Answer> {
    if !MenuUser::can(admin, "customize") {
        return Some(Answer::Denied(REFUSED));
    }
    let get = parse_str(query.as_bytes());
    let given = match requested(&get) {
        Ok(given) => given,
        Err(()) => return Some(Answer::Died("Invalid changeset UUID")),
    };
    // Another theme to preview and an autosave to restore are not ported.
    let stylesheet = Env::stylesheet(admin);
    let theme = get.get_str("theme").or(get.get_str("customize_theme"));
    let other = theme.is_some_and(|theme| theme.as_bytes() != Some(stylesheet.as_bytes()));
    if other || get_truthy(&get, "customize_autosaved") {
        return None;
    }
    let (uuid, changeset) = loaded(admin, given);
    if let Some(changeset) = &changeset {
        if !changeset.editable {
            return Some(Answer::Denied(NOT_EDITABLE));
        }
        if lapsed(changeset, admin.reads.now) {
            // The page publishes it with a script of its own.
            return None;
        }
        if matches!(changeset.status.as_str(), "publish" | "trash") {
            let url = remove_query_arg(&[b"changeset_uuid".as_slice()], &request_uri(query));
            let link = String::from_utf8_lossy(&hyscribe_kses::esc_url(&url)).into_owned();
            return Some(Answer::Forbidden(format!(
                "<h1>An error occurred while saving your changeset.</h1><p>Please try again or start a new changeset. This changeset cannot be further modified.</p><p><a href=\"{link}\">Customize New Changes</a></p>"
            )));
        }
    }
    let restorable = changeset
        .is_none()
        .then(|| admin.restorable_changeset())
        .flatten();
    // Where PHP's manager fires it, on the screen's own request.
    if let Some(running) = &admin.site.running {
        tokio::task::block_in_place(|| running.request.action("customize_register", &[]));
    }
    let env: &dyn Env = admin;
    let home = env.home_url();
    let preview = match get.get_str("url") {
        None => home.clone(),
        Some(Value::String(url)) => validated(admin, &sanitized(url), &home),
        Some(_) => return None,
    };
    let returned = match get.get_str("return") {
        Some(Value::String(url)) => {
            let clean = without_removable(url);
            validated(admin, &sanitized(&clean), "")
        }
        _ => String::new(),
    };
    let return_url = if !returned.is_empty() {
        returned
    } else {
        let referer = hyscribe_admin::comments::CommentEditSite::referer(admin)
            .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        match referer {
            Some(referer) if !excluded(&referer) => referer,
            _ => preview.clone(),
        }
    };
    let (zone, now) = PostsSite::clock(admin);
    let browser: &Browser = request.browser;
    let ios = browser.is_mobile() && {
        let agent = String::from_utf8_lossy(browser.user_agent);
        ["iPad", "iPod", "iPhone"]
            .iter()
            .any(|device| agent.contains(device))
    };
    let inputs = Inputs {
        uuid,
        uri: request.uri.to_string(),
        rich: hyscribe_admin::editor::form::rich_editing(admin, browser),
        changeset,
        restorable,
        preview_url: preview,
        return_url,
        autofocus: autofocus(&get),
        date: format_unix("Y-m-d H:i:s", now, zone),
        millis: now * 1000,
        mobile: browser.is_mobile(),
        ios,
    };
    let pane = model::pane(env, &inputs)?;
    // The head's icons are made of the stored one.
    if pane.icon_previewed {
        return None;
    }
    let blogname = crate::bloginfo_display(&pane.title);
    let frame = Frame {
        return_url: &inputs.return_url,
        blogname: &blogname,
        site_title: &pane.title,
        block_theme: hyscribe_admin::page::has_block_theme(admin),
        embed_responsive: hyscribe_admin::widgets::block_editor(admin),
        ios,
        theme_active: true,
        title_template: "Customize: %s",
        enqueues: &pane.enqueues,
        widgets: pane
            .widgets
            .as_ref()
            .map(|(data, templates)| (data.as_str(), templates.as_str())),
        menus: (&pane.menus, &pane.menu_templates),
        own_templates: admin
            .site
            .running
            .as_ref()
            .map_or_else(Default::default, |running| {
                [Panel, Section, Control].map(|kind| running.theme.customize_templates(kind))
            }),
        controls: pane.controls,
        header_templates: pane.header_templates,
        address: (request.canonical, request.origin),
        pane: &pane.script,
    };
    Some(Answer::Page(page(admin, browser, &frame)))
}

/// What `ajax_load_available_items()` or `ajax_search_available_items()`
/// sends as its success or its error, with the values of the changeset the
/// request names or adopts and those it posts with the preview's nonce; none
/// where one of them is of a setting that is not ported.
pub(super) fn menu_items(
    admin: &Admin,
    asked: &Asked,
    search: bool,
) -> Option<Result<Value, Value>> {
    let named = asked.request("customize_changeset_uuid");
    let named = named.and_then(Value::as_bytes).map(sanitize_key);
    let (_, changeset) = loaded(admin, named.filter(|uuid| !uuid.is_empty()));
    let open = |changeset: &Changeset| {
        changeset.editable && !matches!(changeset.status.as_str(), "publish" | "trash")
    };
    let changeset = changeset.filter(open);
    let mut values = changeset.map(|changeset| changeset.values);
    let values = values.get_or_insert_default();
    let nonce = asked.post("nonce").map(Value::to_php_string);
    let action = format!("preview-customize_{}", Env::stylesheet(admin));
    if nonce.is_some_and(|nonce| ActionSite::verify_nonce(admin, &nonce, &action)) {
        let posted = asked.post("customized").map(Value::to_php_string);
        for value in posted_values(&posted.unwrap_or_default()) {
            put(values, value);
        }
    }
    let Preview { options, menus, .. } = Preview::of(admin, values)?;
    let list = if search { found } else { available };
    Some(menus::previewing(admin, (&options, &menus), |admin| {
        list(admin, asked, &menus.created)
    }))
}

/// `WP_Customize_Manager::refresh_nonces()`: `wp_send_json_success( $this->get_nonces() )`.
pub(super) fn refresh_nonces(admin: &Admin) -> Vec<u8> {
    let stylesheet = Env::stylesheet(admin);
    let key = |name: &str| hyscribe_phpser::Key::String(name.as_bytes().to_vec());
    let nonce = |action: &str| Value::String(Env::nonce(admin, action).into_bytes());
    let base = Value::Array(vec![
        (key("save"), nonce(&format!("save-customize_{stylesheet}"))),
        (
            key("preview"),
            nonce(&format!("preview-customize_{stylesheet}")),
        ),
        (key("switch_themes"), nonce("switch_themes")),
        (
            key("dismiss_autosave_or_lock"),
            nonce("customize_dismiss_autosave_or_lock"),
        ),
        (
            key("override_lock"),
            nonce("customize_override_changeset_lock"),
        ),
        (key("trash"), nonce("trash_customize_changeset")),
    ]);
    let can_edit = MenuUser::can(admin, "edit_theme_options");
    let widgets = can_edit && !hyscribe_admin::page::has_block_theme(admin);
    let update_widget = widgets.then(|| nonce("update-widget"));
    let menus = can_edit.then(|| nonce("customize-menus"));
    let nonces = filter_nonces(base, update_widget, menus);
    let body = Value::Array(vec![
        (key("success"), Value::Bool(true)),
        (key("data"), nonces),
    ]);
    hyscribe_phpser::json_encode(&body).unwrap_or_default()
}

/// `apply_filters( 'customize_refresh_nonces', $nonces, $this )`:
/// `WP_Customize_Widgets::refresh_nonces()` and
/// `WP_Customize_Nav_Menus::filter_nonces()` are added at 10 on
/// `plugins_loaded`, after the callbacks an extension attaches at load, so
/// they stand at 11 among core's, after extensions' of 10.
fn filter_nonces(nonces: Value, update_widget: Option<Value>, menus: Option<Value>) -> Value {
    let mut core: Vec<hyscribe_model::hooks::CoreFilter<'_>> = Vec::new();
    if let Some(widget) = update_widget {
        core.push((
            11,
            Box::new(move |mut nonces| {
                hyscribe_phpser::wp_array_set(&mut nonces, &["update-widget"], widget);
                nonces
            }),
        ));
    }
    if let Some(menus) = menus {
        core.push((
            11,
            Box::new(move |mut nonces| {
                hyscribe_phpser::wp_array_set(&mut nonces, &["customize-menus"], menus);
                nonces
            }),
        ));
    }
    hyscribe_model::hooks::apply_filters_among_untyped_with(
        "customize_refresh_nonces",
        nonces,
        || vec![Value::Null],
        core,
    )
}

/// Whether a scheduled changeset's time has come, as `customize.php` finds
/// it before it opens the changeset.
fn lapsed(changeset: &Changeset, now: i64) -> bool {
    changeset.status == "future" && changeset.time < now
}

/// The changeset the request names, empty where none: its UUID and where
/// the changeset is, or a fresh UUID. The latest unpublished changeset is
/// adopted where no UUID is given.
fn loaded(env: &dyn Changesets, given: Option<String>) -> (String, Option<Changeset>) {
    let adopted = || {
        let uuid = env.adoptable_changeset()?;
        env.changeset(&uuid).map(|found| (uuid, found))
    };
    match given {
        Some(uuid) => {
            let found = env.changeset(&uuid);
            (uuid, found)
        }
        None => match adopted() {
            Some((uuid, found)) => (uuid, Some(found)),
            None => (hyscribe_auth::wp_generate_uuid4().unwrap_or_default(), None),
        },
    }
}

/// `$_GET['changeset_uuid']` sanitized, where it is given; `Err` for one
/// that is no UUID. The preview's `customize_changeset_uuid` stands in for
/// it where it is not given.
fn requested(get: &Value) -> Result<Option<String>, ()> {
    let key = |name: &str| match get.get_str(name) {
        None => None,
        Some(Value::String(bytes)) => Some(hyscribe_kses::sanitize_key(bytes)),
        Some(_) => Some(String::new()),
    };
    let uuid = key("changeset_uuid")
        .or_else(|| key("customize_changeset_uuid").filter(|uuid| !uuid.is_empty()));
    match uuid {
        Some(uuid) if !hyscribe_admin::actions::is_uuid(&uuid) => Err(()),
        other => Ok(other),
    }
}

/// Whether `get` holds a value for `name` that PHP's `empty()` does not take
/// for none.
fn get_truthy(get: &Value, name: &str) -> bool {
    get.get_str(name).is_some_and(|value| !value.is_empty())
}

/// The changeset whose edit lock the view takes: the one the request names
/// or adopts, for a user who may customize.
pub(super) fn lock_target(admin: &Admin, get: &Value) -> Option<u64> {
    if !MenuUser::can(admin, "customize") {
        return None;
    }
    let given = requested(get).ok()?;
    loaded(admin, given)
        .1
        .filter(|changeset| changeset.editable)
        .map(|changeset| changeset.id)
}

/// `$_SERVER['REQUEST_URI']` of the screen, which is only asked for where the
/// request names a changeset and so has a query.
fn request_uri(query: &str) -> Vec<u8> {
    [b"/hs-admin/customize?".as_slice(), query.as_bytes()].concat()
}

/// `wp_validate_redirect( sanitize_url( $url ), $fallback )`.
fn validated(admin: &Admin, url: &[u8], fallback: &str) -> String {
    let valid = hyscribe_admin::profile::ProfileSite::validate_redirect(admin, url, fallback);
    String::from_utf8_lossy(&valid).into_owned()
}

fn sanitized(url: &[u8]) -> Vec<u8> {
    hyscribe_kses::esc_url_raw(url)
}

/// Whether the page that sent the user is the Customizer's own or the
/// login: it is not a place to return to.
fn excluded(referer: &str) -> bool {
    let path = referer.split(['?', '#']).next().unwrap_or_default();
    let base = path.rsplit('/').next().unwrap_or_default();
    matches!(
        base,
        "customize.php" | "customize" | "wp-login.php" | "hs-login"
    )
}

/// `$_GET['autofocus']`: what it holds for `panel`, `section` and
/// `control`, a value that is no string as an empty one.
fn autofocus(get: &Value) -> Vec<(&'static str, String)> {
    let Some(focus) = get.get_str("autofocus") else {
        return Vec::new();
    };
    ["panel", "section", "control"]
        .into_iter()
        .filter_map(|key| {
            let value = focus.get_str(key)?;
            Some((
                key,
                String::from_utf8_lossy(value.as_bytes().unwrap_or_default()).into_owned(),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests;
