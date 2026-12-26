// SPDX-License-Identifier: Apache-2.0 OR MIT

//! HyScribe Events: a post type people sign up for, the plugin
//! docs/extensions/rust/first-plugin.md builds step by step.

#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use hyscribe_sdk::db::{self, Db};
use hyscribe_sdk::mail::{self, Message};
use hyscribe_sdk::{
    Plugin, SdkError, Value, admin, auth, clock, content, context, cron, format as fmt, hooks,
    options, query, rest, superglobals, wp,
};

const POST_TYPE: &str = "hs_event";
const NOTE: &str = "hs_events_note";
const GROUP: &str = "hs_events";
const SETTINGS: &str = "hs-events-settings";
const SIGNUPS: &str = "hs-events-signups";
const TABLE: &str = "hs_event_signups";
const DAILY: &str = "hs_events_daily";
const CLEAR: &str = "hs-events-clear";
const DAY: i64 = 86_400;

hyscribe_sdk::callbacks! {
    pub enum Callback {
        Content => content_note,
        FromName => from_name,
        SettingsPage => settings_page,
        NoteField => note_field,
        CleanNote => clean_note,
        SignupsPage => signups_page,
        SignupsLoad => signups_load,
        SignUp => sign_up,
        MaySignUp => may_sign_up,
        Daily => daily,
    }
}

type Answer = Result<Value, String>;

/// The SDK's error as the text the host logs.
fn why(error: SdkError) -> String {
    match error {
        SdkError::Denied(why) | SdkError::Invalid(why) | SdkError::Failed(why) => why,
    }
}

/// The plugin.
pub struct Events;

impl Plugin for Events {
    fn init() -> Result<(), String> {
        register().map_err(why)
    }

    fn activate() -> Result<(), String> {
        let ready = || {
            create_table()?;
            if cron::next(DAILY, &[]).is_none() {
                cron::schedule(clock::time()? + DAY, Some("daily"), DAILY, &[])?;
            }
            Ok(())
        };
        ready().map_err(why)
    }

    fn deactivate() -> Result<(), String> {
        cron::unschedule(DAILY, &[]).map(drop).map_err(why)
    }

    fn upgrade(_previous: &str) -> Result<(), String> {
        create_table().map_err(why)
    }

    fn uninstall() -> Result<(), String> {
        options::delete(NOTE).map_err(why)?;
        db::drop(TABLE).map_err(why)
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Answer {
        Callback::invoke(callback, args)
    }
}

fn register() -> Result<(), SdkError> {
    content::register_post_type(
        POST_TYPE,
        r#"{"label":"Events","public":true,"has_archive":true,"show_in_rest":true,"supports":["title","editor"]}"#,
    )?;

    hooks::on_filter("the_content", Callback::Content, 10, 1)?;
    hooks::on_filter("wp_mail_from_name", Callback::FromName, 10, 1)?;
    hooks::on_action(DAILY, Callback::Daily, 10, 0)?;

    admin::add_options_page(
        "Events",
        "Events",
        "manage_options",
        SETTINGS,
        Callback::SettingsPage,
    )?;
    let clean = Some(Callback::CleanNote.into());
    admin::register_setting(GROUP, NOTE, r#"{"type":"string"}"#, clean)?;
    admin::add_settings_section("hs_events_main", "", None, SETTINGS)?;
    admin::add_settings_field(
        NOTE,
        "Note",
        Callback::NoteField,
        SETTINGS,
        "hs_events_main",
        "{}",
    )?;

    let (title, icon) = ("Sign ups", "dashicons-groups");
    admin::add_menu_page(
        title,
        title,
        "manage_options",
        SIGNUPS,
        Callback::SignupsPage,
        icon,
        None,
    )?;
    hooks::on_action(
        "load-toplevel_page_hs-events-signups",
        Callback::SignupsLoad,
        10,
        0,
    )?;

    rest::route(
        "hs-events/v1",
        "/signups",
        &["POST"],
        Callback::SignUp,
        Callback::MaySignUp,
        r#"{"event":{"type":"integer","minimum":1,"required":true}}"#,
    )
}

fn create_table() -> Result<(), SdkError> {
    let table = db::table(TABLE)?;
    let collate = db::charset_collate()?;
    db::delta(&format!(
        "CREATE TABLE {table} (
  id bigint(20) unsigned NOT NULL AUTO_INCREMENT,
  event_id bigint(20) unsigned NOT NULL,
  user_id bigint(20) unsigned NOT NULL,
  created bigint(20) NOT NULL,
  PRIMARY KEY  (id),
  UNIQUE KEY event_user (event_id,user_id)
) {collate};"
    ))
    .map(drop)
}

/// The note the site's owner saved, or the default.
fn note() -> String {
    match options::get(NOTE) {
        Ok(Some(Value::Text(text))) if !text.is_empty() => text,
        _ => "Sign up to come.".to_string(),
    }
}

/// `the_content`: an event's page ends with the note.
fn content_note(args: Vec<Value>) -> Answer {
    let Some(Value::Text(html)) = args.into_iter().next() else {
        return Ok(Value::Null);
    };
    if !context::is_singular(&[POST_TYPE]).map_err(why)? {
        return Ok(Value::Text(html));
    }
    let note = fmt::esc_html(&note());
    Ok(format!("{html}<p class=\"hs-events-note\">{note}</p>").into())
}

/// `wp_mail_from_name`: core's "WordPress" becomes the site's name.
fn from_name(args: Vec<Value>) -> Answer {
    let given = args.into_iter().next().unwrap_or(Value::Null);
    if given.text() != Some("WordPress") {
        return Ok(given);
    }
    let name = options::get("blogname").map_err(why)?;
    Ok(name.unwrap_or(given))
}

fn settings_page(_: Vec<Value>) -> Answer {
    let fields = admin::settings_fields(GROUP).map_err(why)?;
    let sections = admin::do_settings_sections::<Events>(SETTINGS);
    Ok(format!(
        "<div class=\"wrap\"><h1>Events</h1><form method=\"post\" action=\"options.php\">{}{}{}</form></div>",
        String::from_utf8_lossy(&fields),
        String::from_utf8_lossy(&sections),
        admin::SUBMIT_BUTTON,
    )
    .into())
}

fn note_field(_: Vec<Value>) -> Answer {
    let note = fmt::esc_attr(&note());
    Ok(
        format!("<input type=\"text\" class=\"regular-text\" name=\"{NOTE}\" value=\"{note}\">")
            .into(),
    )
}

/// The setting's `sanitize_callback`: plain text of at most 200 characters.
fn clean_note(args: Vec<Value>) -> Answer {
    let raw = args.first().and_then(Value::text).unwrap_or_default();
    let plain = fmt::wp_strip_all_tags(raw, true).map_err(why)?;
    Ok(plain.chars().take(200).collect::<String>().into())
}

/// The Sign ups page: a form that clears an event's, with its own nonce.
fn signups_page(_: Vec<Value>) -> Answer {
    let nonce = wp::wp_nonce_field(CLEAR, "_wpnonce", false).map_err(why)?;
    Ok(format!(
        "<div class=\"wrap\"><h1>Sign ups</h1><form method=\"post\">{nonce}\
         <label>Event ID <input type=\"number\" name=\"event\" min=\"1\"></label> \
         <button class=\"button\">Clear its sign ups</button></form></div>"
    )
    .into())
}

/// `load-{$page_hook}`: runs before the page prints, so it can still redirect.
fn signups_load(_: Vec<Value>) -> Answer {
    let post = superglobals::post().map_err(why)?;
    let Some(event) = number(&post, "/event") else {
        return Ok(Value::Null);
    };
    let nonce = wp::check_admin_referer(CLEAR, "_wpnonce").map_err(why)?;
    if nonce.is_none() || !auth::can("manage_options", &[]) {
        admin::wp_die("This form has expired. Go back and try again.", "", 403).map_err(why)?;
        return Ok(Value::Null);
    }
    let table = db::table(TABLE).map_err(why)?;
    let mut wpdb = Db::default();
    if wpdb
        .delete(&table, &[("event_id", event.into())], &["%d"])
        .is_none()
    {
        return Err(wpdb.last_error);
    }
    admin::wp_safe_redirect("admin.php?page=hs-events-signups", 302).map_err(why)?;
    Ok(Value::Null)
}

/// The whole number at `path` of `json`, sent as a number or as a form's text.
fn number(json: &str, path: &str) -> Option<i64> {
    let json: serde_json::Value = serde_json::from_str(json).ok()?;
    let found = json.pointer(path)?;
    found.as_i64().or_else(|| found.as_str()?.parse().ok())
}

/// The route's `permission_callback`: anyone signed in.
fn may_sign_up(_: Vec<Value>) -> Answer {
    Ok(auth::can("read", &[]).into())
}

/// `POST /wp-json/hs-events/v1/signups`.
fn sign_up(args: Vec<Value>) -> Answer {
    let Some(Value::Json(request)) = args.first() else {
        return Err("a request is JSON".into());
    };
    let event = number(request, "/params/event").unwrap_or_default();
    let found = query::get_post(event.unsigned_abs()).map_err(why)?;
    if !found.is_some_and(|post| post.post_type == POST_TYPE && post.status == "publish") {
        return Ok(rest::error(
            "hs_events_none",
            "There is no such event.",
            404,
        ));
    }
    let table = db::table(TABLE).map_err(why)?;
    let user = i64::try_from(auth::current_user()).unwrap_or_default();
    let now = clock::time().map_err(why)?;
    let row = [
        ("event_id", event.into()),
        ("user_id", user.into()),
        ("created", now.into()),
    ];
    let mut wpdb = Db::default();
    match wpdb.replace(&table, &row, &["%d"]) {
        Some(_) => Ok(rest::response(201, &[], "{\"signed_up\":true}")),
        None => Err(wpdb.last_error),
    }
}

/// The daily event: mails the owner how many signed up since yesterday.
fn daily(_: Vec<Value>) -> Answer {
    let table = db::table(TABLE).map_err(why)?;
    let since = clock::time().map_err(why)? - DAY;
    let count = db::prepare(
        &format!("SELECT COUNT(*) FROM {table} WHERE created >= %d"),
        &[since.into()],
    );
    let count = Db::default().get_var(count, 0, 0).unwrap_or_default();
    let Some(Value::Text(to)) = options::get("admin_email").map_err(why)? else {
        return Ok(Value::Null);
    };
    let message = Message {
        to: [to].into(),
        subject: "Event sign ups".into(),
        body: format!(
            "Sign ups since yesterday: {}",
            String::from_utf8_lossy(&count)
        ),
        headers: Vec::new(),
        attachments: Vec::new(),
    };
    mail::send(&message).map(Value::Bool).map_err(why)
}

#[cfg(target_arch = "wasm32")]
#[allow(unsafe_code)]
mod component {
    hyscribe_sdk::plugin!(super::Events);
}

#[cfg(test)]
mod tests;
