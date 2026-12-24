// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_customize_save()` once its checks passed (ADR 0037, GitHub 48):
//! `WP_Customize_Manager::save()` of a new changeset published at once, over
//! the settings of core and of the active theme stored as options, theme
//! mods and the `custom_css` post. What is not ported (a draft, a schedule,
//! an autosave, a lock, the dynamic settings of menus and widgets) answers
//! 501 before anything is written.

use hyscribe_admin::actions::Asked;
use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, json_decode, json_encode, json_encode_pretty_slashes, lookup};
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_write::Error;
use hyscribe_write::actions::{apply_filters, do_action, fired};
use hyscribe_write::posts::Context;
use hyscribe_write::posts::changeset;
use hyscribe_write::posts::custom_css::update_custom_css;
use hyscribe_write::themes::set_theme_mod;

use super::dashboard::context;
use super::posts::unfiltered_html;
use super::{Acting, Ajax, Saving, Stop, read, text};
use crate::customize::chain::{Lookup, Setting, Site};
use crate::customize::settings::{Attachment, Problem, Reads, Sanitized};

/// Keyed entries of an array, in order.
type Entries = Vec<(Key, Value)>;

/// The most settings one save takes, which keeps its count a plain number.
const MAX_SETTINGS: usize = 500;

/// The most bytes of JSON one changeset holds.
const MAX_BYTES: usize = 1 << 20;

/// The site as core's settings read it in a save.
struct Reading<'a>(&'a dyn Acting);

impl Reads for Reading<'_> {
    /// Only defaults read options, which a save does not ask for.
    fn option(&self, _: &str) -> Value {
        Value::Bool(false)
    }
    /// A feature with no arguments: those of a custom header or background
    /// are asked of themes that never support them.
    fn supports(&self, args: &[&str]) -> bool {
        matches!(args, [feature] if self.0.theme_supports(feature))
    }
    /// Only a custom header's or background's arguments are asked.
    fn support(&self, _: &str, _: &str) -> Value {
        Value::Bool(false)
    }
    /// Only the default of a custom header reads them.
    fn directory_uris(&self) -> (String, String) {
        (String::new(), String::new())
    }
    /// The settings that read an attachment are not ported.
    fn attachment(&self, _: u64) -> Option<Attachment> {
        None
    }
}

/// What a request asks of the save, as `$_POST` gives it.
struct Input {
    uuid: String,
    title: Option<Vec<u8>>,
    /// `customize_changeset_data`: each setting's params, none for a null.
    data: Vec<(String, Option<Entries>)>,
    /// `customized`: each setting's value.
    customized: Vec<(String, Value)>,
}

/// The keys of `entries` as setting ids, none of them numbers, which
/// `array_merge()` would renumber.
fn ids(entries: &[(Key, Value)]) -> Result<Vec<(String, &Value)>, Error> {
    entries
        .iter()
        .map(|(key, value)| match key {
            Key::String(id) => Ok((text(id), value)),
            Key::Int(_) => Err(Error::Unported("a setting named by a number")),
        })
        .collect()
}

impl Input {
    fn read(asked: &Asked) -> Result<Input, Error> {
        let uuid = asked
            .request("customize_changeset_uuid")
            .map(Value::to_php_string)
            .unwrap_or_default();
        let title = asked.post("customize_changeset_title");
        let title = title.map(|title| sanitize_text_field(&title.to_php_string()));
        let decoded = |name: &str| {
            let given = asked.post(name).filter(|given| !given.is_empty());
            let decoded = given.map(|given| json_decode(&given.to_php_string()));
            match decoded.flatten() {
                Some(Value::Array(entries)) => Ok(entries),
                _ if given.is_some_and(|given| !matches!(given, Value::String(_))) => {
                    Err(Error::Unported("changes that are not JSON text"))
                }
                _ => Ok(Vec::new()),
            }
        };
        let data = decoded("customize_changeset_data")?;
        let data = ids(&data)?
            .into_iter()
            .map(|(id, params)| match params {
                Value::Array(params) => Ok((id, Some(params.clone()))),
                Value::Null => Ok((id, None)),
                _ => Err(Error::Unported("a setting's params that are not an array")),
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let customized = decoded("customized")?;
        let customized = ids(&customized)?
            .into_iter()
            .map(|(id, value)| (id, value.clone()))
            .collect::<Vec<_>>();
        if data.len() + customized.len() > MAX_SETTINGS {
            return Err(Error::Unported("more settings than one save takes"));
        }
        Ok(Input {
            uuid: hyscribe_kses::sanitize_key(&uuid),
            title,
            data,
            customized,
        })
    }

    /// `unsanitized_post_values()` once each `value` of the data was set:
    /// the values `customized` gave, in order, and those of the data, a
    /// setting seen again keeping its place.
    fn post_values(&self) -> Vec<(String, Value)> {
        let mut values = self.customized.clone();
        for (id, params) in &self.data {
            let value = params.as_ref().and_then(|params| lookup(params, "value"));
            let Some(value) = value else { continue };
            match values.iter_mut().find(|(known, _)| known == id) {
                Some((_, kept)) => *kept = value.clone(),
                None => values.push((id.clone(), value.clone())),
            }
        }
        values
    }
}

fn key_of(name: &[u8]) -> Key {
    Key::String(name.to_vec())
}

fn value_of(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// An array of `name => value` pairs.
fn object(pairs: Vec<(&str, Value)>) -> Entries {
    pairs
        .into_iter()
        .map(|(name, value)| (key_of(name.as_bytes()), value))
        .collect()
}

/// `prepare_setting_validity_for_js()`: true, or each code's messages
/// joined, in the order their codes first came.
fn for_js(problems: &[Problem]) -> Value {
    if problems.is_empty() {
        return Value::Bool(true);
    }
    let mut codes: Vec<(&str, Vec<&str>)> = Vec::new();
    for (code, message) in problems {
        match codes.iter_mut().find(|(known, _)| known == code) {
            Some((_, messages)) => messages.push(message),
            None => codes.push((code, vec![message])),
        }
    }
    let coded = codes.into_iter().map(|(code, messages)| {
        let notice = object(vec![
            ("message", value_of(&messages.join(" "))),
            ("data", Value::Null),
        ]);
        (code, Value::Array(notice))
    });
    Value::Array(object(coded.collect()))
}

/// `wp_send_json_success()` or `wp_send_json_error()` of `response`, which
/// the filter `customize_save_response` has seen.
fn send(write: &mut Write<'_>, success: bool, response: Entries) -> Ajax {
    let mut response = Value::Array(response);
    if fired("customize_save_response") {
        response = apply_filters(
            write,
            "customize_save_response",
            response,
            vec![Value::Null],
        );
    }
    let body = object(vec![("success", Value::Bool(success)), ("data", response)]);
    let json = json_encode(&Value::Array(body)).unwrap_or_default();
    Ajax::Json(String::from_utf8_lossy(&json).into_owned())
}

/// `wp_generate_uuid4()`.
fn uuid4() -> Result<String, Error> {
    hyscribe_auth::wp_generate_uuid4().map_err(|_| Error::Unported("a random number"))
}

/// `$_POST['customize_changeset_status']` of a save, which is published.
fn published(asked: &Asked) -> bool {
    let status = asked.post("customize_changeset_status");
    status.map(Value::to_php_string).as_deref() == Some(b"publish")
}

/// What PHP answers a save of a changeset that was already published, with
/// the UUID of the next.
fn already_published(write: &mut Write<'_>) -> Result<Ajax, Error> {
    let message = "The previous set of changes has already been published. \
        Please try saving your current set of changes again.";
    let response = object(vec![
        ("message", value_of(message)),
        ("code", value_of("changeset_already_published")),
        ("next_changeset_uuid", value_of(&uuid4()?)),
    ]);
    Ok(send(write, false, response))
}

/// A setting a request names, with what the user may do with it.
struct Named<'a> {
    setting: Option<Setting<'a>>,
    /// `current_user_can( $setting->capability )`.
    allowed: bool,
    /// `$setting->check_capabilities()`: the capability and the theme's support.
    saves: bool,
}

/// One setting of the request: its id, its value if it has one, and the
/// params `customize_changeset_data` gave it.
struct Entry {
    id: String,
    value: Value,
    params: Option<Entries>,
}

/// The entries of `input`, as `save_changeset_post()` goes through them:
/// those of the data, in order, then the other settings that have a value.
fn entries(input: &Input) -> Vec<Entry> {
    let post_values = input.post_values();
    let value_of = |id: &str| {
        let found = post_values.iter().find(|(known, _)| known == id);
        found.map_or(Value::Null, |(_, value)| value.clone())
    };
    let mut entries: Vec<Entry> = input
        .data
        .iter()
        .map(|(id, params)| Entry {
            id: id.clone(),
            value: value_of(id),
            params: params.clone(),
        })
        .collect();
    for (id, value) in &post_values {
        if !entries.iter().any(|entry| entry.id == *id) {
            let params = Some(object(vec![("value", value.clone())]));
            entries.push(Entry {
                id: id.clone(),
                value: value.clone(),
                params,
            });
        }
    }
    entries
}

/// Each entry's setting, found and checked for the user, or the reason the
/// save cannot say what PHP does.
fn resolve<'a>(
    (site, chain): (&dyn Acting, &Site<'a>),
    entries: &[Entry],
) -> Result<Vec<Named<'a>>, Error> {
    entries
        .iter()
        .map(|entry| match chain.find(&entry.id) {
            Lookup::Unported(why) => Err(Error::Unported(why)),
            Lookup::Missing => Ok(Named {
                setting: None,
                allowed: false,
                saves: false,
            }),
            Lookup::Known(setting) => {
                let allowed = site.current_user_can(&setting.capability(), &[]);
                let saves = allowed && setting.supported(chain);
                Ok(Named {
                    setting: Some(setting),
                    allowed,
                    saves,
                })
            }
        })
        .collect()
}

/// `validate_setting_values()`: what is wrong with each entry, none for a
/// valid one and no row for one with no value.
fn validities<'a>(
    chain: &Site<'_>,
    (entries, named): (&'a [Entry], &[Named<'_>]),
) -> Vec<(&'a str, Vec<Problem>)> {
    let mut validities = Vec::new();
    for (entry, named) in entries.iter().zip(named) {
        let problems = match &named.setting {
            None => vec![(
                "unrecognized".into(),
                "Setting does not exist or is unrecognized.".into(),
            )],
            Some(_) if !named.allowed => vec![(
                "unauthorized".into(),
                "Unauthorized to modify setting due to capability.".into(),
            )],
            Some(_) if entry.value == Value::Null => continue,
            Some(setting) => setting.problems(chain, &entry.id, &entry.value),
        };
        validities.push((entry.id.as_str(), problems));
    }
    validities
}

/// `$data` of `save_changeset_post()`: the setting of each entry that may
/// be saved, as the changeset keeps it.
fn changeset_data(
    (entries, named): (&[Entry], &[Named<'_>]),
    (stylesheet, user, now): (&str, u64, &str),
) -> Vec<(String, Entries)> {
    let mut data = Vec::new();
    for (entry, named) in entries.iter().zip(named) {
        let Some(setting) = named.setting.as_ref().filter(|_| named.saves) else {
            continue;
        };
        let Some(mut params) = entry.params.clone() else {
            continue;
        };
        if lookup(&params, "value").is_none_or(|kept| *kept == Value::Null) {
            set(&mut params, "value", entry.value.clone());
        }
        let key = match setting.kind().as_str() {
            "theme_mod" => format!("{stylesheet}::{}", entry.id),
            _ => entry.id.clone(),
        };
        for (name, value) in [
            ("type", value_of(&setting.kind())),
            ("user_id", Value::Int(user.cast_signed())),
            ("date_modified_gmt", value_of(now)),
        ] {
            set(&mut params, name, value);
        }
        params.retain(|(name, _)| *name != key_of(b"starter_content"));
        data.push((key, params));
    }
    data
}

pub(super) fn save<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let input = Input::read(asked)?;
        if !published(asked) {
            return Err(Error::Unported("a changeset that is not published at once").into());
        }
        let (stylesheet, theme, existing) = read(|| {
            (
                site.stylesheet(),
                site.theme_name(),
                site.changeset(&input.uuid),
            )
        });
        if existing.is_some() {
            let status = existing.map_or_else(String::new, |(_, status)| status);
            if !["publish", "trash"].contains(&status.as_str()) {
                return Err(Error::Unported("a changeset that is a draft").into());
            }
            return Err(Stop::Died(already_published(write)?));
        }
        if let Some(running) = site.running() {
            let calls = crate::extensions::dispatch(running);
            hooks::within(Some(calls), async {
                crate::extensions::customize_register()
            })
            .await;
        }
        let reading = Reading(site);
        let chain = Site {
            reads: &reading,
            running: site.running(),
            stylesheet: &stylesheet,
        };
        let entries = entries(&input);
        let named = read(|| resolve((site, &chain), &entries))?;
        for entry in &entries {
            if let Some(value) = entry.params.as_ref().and_then(|p| lookup(p, "value")) {
                let id = &entry.id;
                let args = vec![value.clone(), Value::Null];
                do_action(write, &format!("customize_post_value_set_{id}"), args);
                let args = vec![value_of(id), value.clone(), Value::Null];
                do_action(write, "customize_post_value_set", args);
            }
        }
        do_action(write, "customize_save_validation_before", vec![Value::Null]);
        let validities = read(|| validities(&chain, (&entries, &named)));
        let for_js = |validities: &[(&str, Vec<Problem>)]| {
            let entries = validities
                .iter()
                .map(|(id, problems)| (key_of(id.as_bytes()), for_js(problems)));
            Value::Array(entries.collect())
        };
        let invalid = validities
            .iter()
            .filter(|(_, problems)| !problems.is_empty())
            .count();
        if invalid > 0 {
            let plural = if invalid == 1 { "setting" } else { "settings" };
            let message = format!("Unable to save due to {invalid} invalid {plural}.");
            let response = object(vec![
                ("message", value_of(&message)),
                ("code", value_of("transaction_fail")),
                ("setting_validities", for_js(&validities)),
            ]);
            return Err(Stop::Died(send(write, false, response)));
        }
        let ctx = Context {
            unfiltered_html: unfiltered_html(write, asked.user, site.constants()).await?,
            ..context(
                asked.user,
                asked.home,
                &site.admin_url(""),
                site.constants(),
            )
        };
        let now = changeset::gmt_now(write, &ctx).await?;
        let data = changeset_data((&entries, &named), (&stylesheet, asked.user, &now));
        let data = data
            .into_iter()
            .map(|(id, params)| (key_of(id.as_bytes()), Value::Array(params)));
        let mut saved = Value::Array(data.collect());
        if fired("customize_changeset_save_data") {
            let title = input.title.clone().map_or(Value::Null, Value::String);
            let context = object(vec![
                ("uuid", value_of(&input.uuid)),
                ("title", title),
                ("status", value_of("publish")),
                ("date_gmt", Value::Null),
                ("post_id", Value::Bool(false)),
                ("previous_data", Value::Array(Vec::new())),
                ("manager", Value::Null),
            ]);
            let args = vec![Value::Array(context)];
            saved = apply_filters(write, "customize_changeset_save_data", saved, args);
        }
        let content = json_encode_pretty_slashes(&saved).unwrap_or_default();
        if content.len() > MAX_BYTES {
            return Err(Error::Unported("a changeset past the bytes one save takes").into());
        }
        let title = input.title.as_deref().filter(|title| *title != b"0");
        let title = title.unwrap_or_default();
        let id = changeset::insert_published(write, &ctx, (&input.uuid, title, &content)).await?;
        publish(write, &ctx, (site, &chain), (&stylesheet, &theme), &content).await?;
        changeset::trash(write, &ctx, id).await?;
        changeset::dismiss_auto_drafts(write, asked.user).await?;
        let response = object(vec![
            ("setting_validities", for_js(&validities)),
            ("changeset_status", value_of("publish")),
            ("next_changeset_uuid", value_of(&uuid4()?)),
        ]);
        Ok(send(write, true, response))
    })
}

/// `$array[ $name ] = $value`: a name kept stays where it is.
fn set(entries: &mut Entries, name: &str, value: Value) {
    let name = key_of(name.as_bytes());
    match entries.iter_mut().find(|(known, _)| *known == name) {
        Some((_, kept)) => *kept = value,
        None => entries.push((name, value)),
    }
}

/// A setting of a changeset about to be published: its id and value, and
/// the user who saved it.
struct Saved {
    id: String,
    value: Value,
    user: Option<u64>,
}

/// The settings of the changeset `content` that are this theme's, in order.
fn saved_settings(content: &[u8], stylesheet: &str) -> Vec<Saved> {
    let Some(Value::Array(data)) = json_decode(content) else {
        return Vec::new();
    };
    let mut saved = Vec::new();
    for (raw, params) in &data {
        let (raw, Value::Array(params)) = (text(&raw.to_php_string()), params) else {
            continue;
        };
        let Some(value) = lookup(params, "value") else {
            continue;
        };
        let theme_mod = lookup(params, "type") == Some(&value_of("theme_mod"));
        let id = match theme_mod.then(|| raw.split_once("::")) {
            Some(Some((owner, id))) if !owner.is_empty() && !id.is_empty() => {
                (owner == stylesheet).then(|| id.to_string())
            }
            Some(_) => None,
            None => Some(raw.clone()),
        };
        let user = lookup(params, "user_id").filter(|user| **user != Value::Null);
        let user = user.map(|user| user.to_int().cast_unsigned());
        saved.extend(id.map(|id| Saved {
            id,
            value: value.clone(),
            user,
        }));
    }
    saved
}

/// What `WP_Customize_Setting::save()` stores for `saved`: the kind of the
/// setting and its value, none where it saves nothing.
fn to_store(
    site: &dyn Acting,
    chain: &Site<'_>,
    saved: &Saved,
) -> Result<Option<(String, Value)>, Error> {
    let setting = match chain.find(&saved.id) {
        Lookup::Known(setting) => setting,
        Lookup::Missing => return Ok(None),
        Lookup::Unported(why) => return Err(Error::Unported(why)),
    };
    let allowed = saved
        .user
        .is_none_or(|user| site.user_can(user, &setting.capability()));
    if !allowed || !setting.supported(chain) {
        return Ok(None);
    }
    // `post_value()` validates and sanitizes the value again.
    if !setting.validate(chain, &saved.id, &saved.value).is_empty() {
        return Ok(None);
    }
    let kind = setting.kind();
    Ok(match setting.sanitize(chain, &saved.id, &saved.value) {
        Sanitized::Value(css) if kind == "custom_css" && !matches!(css, Value::String(_)) => {
            return Err(Error::Unported("Additional CSS that is not text"));
        }
        Sanitized::Value(value) => Some((kind, value)),
        _ => None,
    })
}

/// `_wp_customize_publish_changeset()` and `_publish_changeset_values()`
/// over the JSON the changeset was written as.
async fn publish(
    write: &mut Write<'_>,
    ctx: &Context,
    (site, chain): (&dyn Acting, &Site<'_>),
    (stylesheet, theme): (&str, &str),
    content: &[u8],
) -> Result<(), Error> {
    let settings = saved_settings(content, stylesheet);
    do_action(write, "customize_save", vec![Value::Null]);
    for saved in settings {
        let Some((kind, value)) = read(|| to_store(site, chain, &saved))? else {
            continue;
        };
        let id = &saved.id;
        let base = id.split_once('[').map_or(id.as_str(), |(base, _)| base);
        do_action(write, &format!("customize_save_{base}"), vec![Value::Null]);
        match kind.as_str() {
            "option" => changeset::store_option(write, id, value).await?,
            "custom_css" => {
                // `edit_css` is `unfiltered_html`, which the saving user has.
                let ctx = Context {
                    user: saved.user.unwrap_or(ctx.user),
                    unfiltered_html: true,
                    ..ctx.clone()
                };
                // `empty( $css )`.
                let css = value.to_php_string();
                let css = if css == b"0" { Vec::new() } else { css };
                update_custom_css(write, &ctx, (stylesheet, theme), &css).await?;
            }
            _ => set_theme_mod(write, (stylesheet, theme), id, value).await?,
        }
    }
    changeset::saved_after(write).await
}

#[cfg(test)]
mod tests;
