// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_ajax_customize_save()` once its checks passed (ADR 0037, GitHub 48):
//! `WP_Customize_Manager::save()` of a changeset saved as a draft, as a
//! pending one or as an auto-draft, or published, over the settings of core
//! and of the active theme stored as options, theme mods and the
//! `custom_css` post, and over the widgets of the sidebars, the menus and
//! the pages and posts made for them. What is not
//! ported (a schedule, an autosave, a changeset another user holds the lock
//! of) answers 501 before anything is written.

use std::collections::HashMap;

use hyscribe_admin::actions::{self, Asked};
use hyscribe_auth::caps::post_type_cap;
use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, json_decode, json_encode, json_encode_pretty_slashes, lookup};
use hyscribe_render::IMAGE_SIZES;
use hyscribe_render::formatting::sanitize_text_field;
use hyscribe_write::Error;
use hyscribe_write::actions::{apply_filters, do_action, fired};
use hyscribe_write::caps::Caps;
use hyscribe_write::options;
use hyscribe_write::posts::Context;
use hyscribe_write::posts::changeset::{self, replaced};
use hyscribe_write::posts::custom_css::update_custom_css;
use hyscribe_write::themes::{get_theme_mod, remove_theme_mod, set_theme_mod};

use super::dashboard::context;
use super::posts::unfiltered_html;
use super::{Acting, Ajax, Saving, Stop, put, read, text};
use crate::admin::customize::env::{support_in, supports_in};
use crate::customize::chain::{Lookup, Setting, Site};
use crate::customize::menus::{CREATED, Menus};
use crate::customize::settings::{Attachment, Problem, Reads, Update, split_id};

mod menus;

use menus::Publishing;

/// Keyed entries of an array, in order.
type Entries = Vec<(Key, Value)>;

/// The most settings one save takes, which keeps its count a plain number.
const MAX_SETTINGS: usize = 500;

/// The most bytes of JSON one changeset holds.
const MAX_BYTES: usize = 1 << 20;

/// The site as core's settings read it in a save.
pub(super) struct Reading<'a>(pub(super) &'a dyn Acting, pub(super) &'a Context);

impl Reads for Reading<'_> {
    fn option(&self, name: &str) -> Value {
        let stored = self.0.option(name);
        stored.map_or(Value::Bool(false), |raw| options::stored(&raw))
    }
    /// `current_theme_supports( ...$args )`, a feature alone or with a key
    /// of its arguments, as the header's text and video are.
    fn supports(&self, args: &[&str]) -> bool {
        supports_in(&|feature| self.0.theme_support_args(feature), args)
    }
    /// `get_theme_support( $feature, $key )`.
    fn support(&self, feature: &str, key: &str) -> Value {
        support_in(&|feature| self.0.theme_support_args(feature), feature, key)
    }
    /// Only the default of a custom header reads them.
    fn directory_uris(&self) -> (String, String) {
        (String::new(), String::new())
    }
    /// The settings that read an attachment are not ported.
    fn attachment(&self, _: u64) -> Option<Attachment> {
        None
    }
    fn context(&self) -> Context {
        self.1.clone()
    }
    fn classic_theme(&self) -> bool {
        let running = self.0.running();
        running.is_some_and(|running| running.theme.is_classic())
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.0.wp_hash(data)
    }
    fn unfiltered_html(&self) -> bool {
        self.0.current_user_can("unfiltered_html", &[])
    }
    fn created_post(&self, id: u64) -> bool {
        let post = self.0.post(id);
        let post = post.filter(|post| matches!(post.status.as_str(), "auto-draft" | "draft"));
        post.is_some_and(|post| {
            let publish = post_type_cap(&post.post_type, "publish_posts");
            let edit = [Value::Int(id.cast_signed())];
            publish.is_some_and(|cap| self.0.current_user_can(&cap, &[]))
                && self.0.current_user_can("edit_post", &edit)
        })
    }
    fn image_sizes(&self) -> Vec<String> {
        let core = IMAGE_SIZES.map(String::from).into_iter();
        core.chain(self.0.added_image_names()).collect()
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

/// Whether no key of `entries` is a number, which `array_merge()` renumbers.
fn named_by_text(entries: &[(Key, Value)]) -> bool {
    entries.iter().all(|(key, _)| matches!(key, Key::String(_)))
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
                Value::Array(params) if named_by_text(params) => Ok((id, Some(params.clone()))),
                Value::Null => Ok((id, None)),
                _ => Err(Error::Unported(
                    "a setting's params that are not named by text",
                )),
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
    let drawn = hyscribe_auth::wp_generate_uuid4().ok();
    drawn.ok_or(Error::Unported("a random number"))
}

/// `$_POST['customize_changeset_status']` of a save, none for an
/// auto-draft. The checks refused any but `future`, which is a schedule.
fn status(asked: &Asked) -> Result<Option<&'static str>, Error> {
    let status = asked.post("customize_changeset_status");
    match status.map(Value::to_php_string).as_deref() {
        None => Ok(None),
        Some(b"draft") => Ok(Some("draft")),
        Some(b"pending") => Ok(Some("pending")),
        Some(b"publish") => Ok(Some("publish")),
        Some(_) => Err(Error::Unported("a scheduled changeset")),
    }
}

/// What PHP answers a save of a changeset that was already published, with
/// the UUID of the next.
fn already_published(write: &mut Write<'_>) -> Result<Ajax, Error> {
    let message = "The previous set of changes has already been published. \
        Please try saving your current set of changes again.";
    uuid4().map(|next| {
        let response = object(vec![
            ("message", value_of(message)),
            ("code", value_of("changeset_already_published")),
            ("next_changeset_uuid", value_of(&next)),
        ]);
        send(write, false, response)
    })
}

/// A setting a request names, with what the user may do with it.
struct Named<'a> {
    setting: Option<Setting<'a>>,
    /// `current_user_can( $setting->capability )`.
    allowed: bool,
    /// `$setting->check_capabilities()`: the capability and the theme's support.
    saves: bool,
}

/// One setting of the request: its id, the value it was given if any, and
/// the params `customize_changeset_data` gave it.
struct Entry {
    id: String,
    value: Option<Value>,
    params: Option<Entries>,
}

/// The entries of `input`, as `save_changeset_post()` goes through them:
/// those of the data, in order, then the other settings that have a value.
/// A setting with a value gets it in its params when they lack one.
fn entries(input: &Input) -> Vec<Entry> {
    let post_values = input.post_values();
    let posted = |id: &str| {
        let found = post_values.iter().find(|(known, _)| known == id);
        found.map(|(_, value)| value.clone())
    };
    let mut entries: Vec<Entry> = input
        .data
        .iter()
        .map(|(id, params)| {
            let value = posted(id);
            let params = match (params.clone(), &value) {
                (params, Some(value)) => {
                    let mut params = params.unwrap_or_default();
                    if lookup(&params, "value").is_none() {
                        set(&mut params, "value", value.clone());
                    }
                    Some(params)
                }
                (params, None) => params,
            };
            Entry {
                id: id.clone(),
                value,
                params,
            }
        })
        .collect();
    for (id, value) in &post_values {
        if !entries.iter().any(|entry| entry.id == *id) {
            entries.push(Entry {
                id: id.clone(),
                value: Some(value.clone()),
                params: Some(object(vec![("value", value.clone())])),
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

/// A setting's id and what is wrong with its value.
type Verdict<'a> = (&'a str, Vec<Problem>);

/// `validate_setting_values()`: what is wrong with each entry, none for a
/// valid one and no row for one with no value.
fn validities<'a>(
    chain: &Site<'_>,
    (entries, named): (&'a [Entry], &[Named<'_>]),
) -> Vec<Verdict<'a>> {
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
            Some(setting) => match &entry.value {
                None | Some(Value::Null) => continue,
                Some(value) => setting.problems(chain, &entry.id, value),
            },
        };
        validities.push((entry.id.as_str(), problems));
    }
    validities
}

/// `array_merge( $kept, $params )` of arrays keyed by names.
fn merge(kept: &[(Key, Value)], params: &[(Key, Value)]) -> Result<Entries, Error> {
    if !named_by_text(kept) {
        return Err(Error::Unported(
            "a setting of the changeset named by numbers",
        ));
    }
    let mut merged = kept.to_vec();
    for (key, value) in params {
        put(&mut merged, key.clone(), value.clone());
    }
    Ok(merged)
}

/// `$data` of `save_changeset_post()`: the settings `data` already holds,
/// changed by each entry that may be saved and is valid, as the changeset
/// keeps them.
fn changeset_data(
    (entries, named, validities): (&[Entry], &[Named<'_>], &[Verdict<'_>]),
    mut data: Entries,
    (stylesheet, user, now): (&str, u64, &str),
) -> Result<Entries, Error> {
    for (entry, named) in entries.iter().zip(named) {
        let Some(setting) = named.setting.as_ref().filter(|_| named.saves) else {
            continue;
        };
        let invalid = validities
            .iter()
            .any(|(id, problems)| *id == entry.id && !problems.is_empty());
        if invalid {
            continue;
        }
        let key = match setting.kind().as_str() {
            "theme_mod" => format!("{stylesheet}::{}", entry.id),
            _ => entry.id.clone(),
        };
        let key = key_of(key.as_bytes());
        let Some(params) = &entry.params else {
            data.retain(|(name, _)| *name != key);
            continue;
        };
        let at = data
            .iter()
            .position(|(name, _)| *name == key)
            .unwrap_or_else(|| {
                data.push((key.clone(), Value::Array(Vec::new())));
                data.len() - 1
            });
        let Some((_, Value::Array(kept))) = data.get_mut(at) else {
            return Err(Error::Unported(
                "a setting of the changeset that is no array",
            ));
        };
        let mut merged = merge(kept, params)?;
        if merged == *kept {
            continue;
        }
        for (name, value) in [
            ("type", value_of(&setting.kind())),
            ("user_id", Value::Int(user.cast_signed())),
            ("date_modified_gmt", value_of(now)),
        ] {
            set(&mut merged, name, value);
        }
        merged.retain(|(name, _)| *name != key_of(b"starter_content"));
        *kept = merged;
    }
    Ok(data)
}

/// An existing changeset a save goes on from: its ID, its status and the
/// settings it holds.
struct Kept {
    id: u64,
    status: String,
    data: Entries,
}

/// The changeset `id` as a save finds it once its row is locked, or the answer of one
/// already published, or what is left to a later port.
async fn kept(write: &mut Write<'_>, ctx: &Context, id: u64) -> Result<Result<Kept, Ajax>, Error> {
    let (author, status, content) = changeset::stored(write, id).await?;
    if author != ctx.user {
        return Err(Error::Unported("a changeset of another user"));
    }
    if changeset::locked_by_another(write, ctx, id).await? {
        return Err(Error::Unported("a changeset another user is editing"));
    }
    if ["publish", "trash"].contains(&status.as_str()) {
        return already_published(write).map(Err);
    }
    if !["draft", "pending", "auto-draft"].contains(&status.as_str()) {
        return Err(Error::Unported(
            "a changeset that is scheduled or of another status",
        ));
    }
    if changeset::has_autosaves(write, id).await? {
        return Err(Error::Unported("a changeset with autosaves"));
    }
    match json_decode(&content) {
        Some(Value::Array(data)) => Ok(Ok(Kept { id, status, data })),
        _ => Err(Error::Unported("a changeset PHP cannot read as settings")),
    }
}

pub(super) fn save<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let input = Input::read(asked)?;
        let status = status(asked)?;
        let (stylesheet, theme, existing) = read(|| {
            (
                site.stylesheet(),
                site.theme_name(),
                site.changeset(&input.uuid),
            )
        });
        let ctx = Context {
            unfiltered_html: unfiltered_html(write, asked.user, site.constants()).await?,
            ..context(
                asked.user,
                asked.home,
                &site.admin_url(""),
                site.constants(),
            )
        };
        let kept = match existing {
            Some((id, _)) => match kept(write, &ctx, id).await? {
                Ok(kept) => Some(kept),
                Err(answer) => return Err(Stop::Died(answer)),
            },
            None => None,
        };
        if let Some(running) = site.running() {
            let calls = crate::extensions::dispatch(running);
            hooks::within(Some(calls), async {
                crate::extensions::customize_register()
            })
            .await;
        }
        let reading = Reading(site, &ctx);
        let chain = Site {
            reads: &reading,
            running: site.running(),
            stylesheet: &stylesheet,
        };
        let entries = entries(&input);
        let named = read(|| resolve((site, &chain), &entries))?;
        for (id, params) in &input.data {
            if let Some(value) = params.as_ref().and_then(|p| lookup(p, "value")) {
                let args = vec![value.clone(), Value::Null];
                do_action(write, &format!("customize_post_value_set_{id}"), args);
                let args = vec![value_of(id), value.clone(), Value::Null];
                do_action(write, "customize_post_value_set", args);
            }
        }
        do_action(write, "customize_save_validation_before", vec![Value::Null]);
        let validities = read(|| validities(&chain, (&entries, &named)));
        let for_js = |validities: &[Verdict<'_>]| {
            let entries = validities
                .iter()
                .map(|(id, problems)| (key_of(id.as_bytes()), for_js(problems)));
            Value::Array(entries.collect())
        };
        let invalid = validities
            .iter()
            .filter(|(_, problems)| !problems.is_empty())
            .count();
        // A save with a status is all or nothing.
        if invalid > 0 && status.is_some() {
            let plural = if invalid == 1 { "setting" } else { "settings" };
            let message = format!("Unable to save due to {invalid} invalid {plural}.");
            let response = object(vec![
                ("message", value_of(&message)),
                ("code", value_of("transaction_fail")),
                ("setting_validities", for_js(&validities)),
            ]);
            return Err(Stop::Died(send(write, false, response)));
        }
        let now = changeset::gmt_now(write, &ctx).await?;
        let previous = kept.as_ref().map(|kept| kept.data.clone());
        let previous = previous.unwrap_or_default();
        let data = changeset_data(
            (&entries, &named, &validities),
            previous.clone(),
            (&stylesheet, asked.user, &now),
        )?;
        let mut saved = Value::Array(data);
        if fired("customize_changeset_save_data") {
            let title = input.title.clone().map_or(Value::Null, Value::String);
            let post_id = kept
                .as_ref()
                .map_or(Value::Bool(false), |kept| Value::Int(kept.id.cast_signed()));
            let context = object(vec![
                ("uuid", value_of(&input.uuid)),
                ("title", title),
                ("status", status.map_or(Value::Null, value_of)),
                ("date_gmt", Value::Null),
                ("post_id", post_id),
                ("previous_data", Value::Array(previous)),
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
        let id = match &kept {
            Some(kept) => {
                changeset::update(write, &ctx, kept.id, status, (title, &content)).await?;
                kept.id
            }
            None => {
                let status = status.unwrap_or("auto-draft");
                changeset::insert(write, &ctx, status, (&input.uuid, title, &content)).await?
            }
        };
        let stubs = saved.get_path(&[CREATED, "value"]);
        // PHP takes any ID here: only the user's own to publish are.
        let mut stubs = created(stubs);
        read(|| stubs.retain(|&id| reading.created_post(id)));
        changeset::keep_created(write, &ctx, id, &stubs).await?;
        let mut published = None;
        if status == Some("publish") {
            let theme = (&*stylesheet, &*theme);
            published = Some(publish(write, &ctx, (site, &chain), theme, &content).await?);
            changeset::trash(write, &ctx, id, "publish").await?;
            changeset::keep_created(write, &ctx, id, &stubs).await?;
        }
        if kept.is_none() {
            let _ = changeset::dismiss_auto_drafts(write, asked.user, id).await?;
        }
        let current = status.map(str::to_string);
        let current = current.or_else(|| kept.map(|kept| kept.status));
        let current = current.unwrap_or_else(|| "auto-draft".into());
        let mut response = object(vec![
            ("setting_validities", for_js(&validities)),
            ("changeset_status", value_of(&current)),
        ]);
        let next = match status {
            Some("publish") => uuid4().map(Some),
            _ => changeset::set_lock(write, &ctx, id).await.map(|()| None),
        };
        let next = next?.map(|uuid| (key_of(b"next_changeset_uuid"), value_of(&uuid)));
        response.extend(next);
        if let Some(published) = published {
            published.amend(write, &mut response).await?;
        }
        Ok(send(write, true, response))
    })
}

/// `ajax_insert_auto_draft_post()` past its checks: a post or page for the
/// changeset's menus, which the save publishes with them.
pub(super) fn create_post<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let (post_type, title) = actions::created_post(asked);
        let uuid = asked.request("customize_changeset_uuid");
        let uuid = uuid.map(Value::to_php_string).unwrap_or_default();
        let uuid = match hyscribe_kses::sanitize_key(&uuid) {
            // The one the manager adopts, or makes, where none is named.
            none if none.is_empty() => read(|| site.adopted_changeset()).map_or_else(uuid4, Ok),
            uuid => Ok(uuid),
        };
        let allowed = unfiltered_html(write, asked.user, site.constants()).await;
        let allowed = allowed.map_err(Error::from);
        let (unfiltered_html, uuid) = allowed.and_then(|on| uuid.map(|uuid| (on, uuid)))?;
        let ctx = Context {
            unfiltered_html,
            ..context(
                asked.user,
                asked.home,
                &site.admin_url(""),
                site.constants(),
            )
        };
        let id = changeset::create_post(write, &ctx, &uuid, (&post_type, &title)).await?;
        let query = if post_type == "page" { "page_id" } else { "p" };
        let url = format!("{}/?{query}={id}", asked.home);
        let data = object(vec![
            ("post_id", Value::Int(id.cast_signed())),
            ("url", value_of(&url)),
        ]);
        let body = object(vec![
            ("success", Value::Bool(true)),
            ("data", Value::Array(data)),
        ]);
        let json = json_encode(&Value::Array(body)).unwrap_or_default();
        Ok(Ajax::Json(String::from_utf8_lossy(&json).into_owned()))
    })
}

/// `WP_Customize_Manager::handle_changeset_trash_request()` past its checks:
/// trashes the user's own draft, pending or auto-draft changeset and any
/// draft posts made for its menus; another author's changeset, a locked one,
/// one with autosaves, a scheduled or published one, or a site without Trash
/// answers 501 before anything is written (ADR 0037).
pub(super) fn trash<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let Some((id, _)) = read(|| actions::changeset_of(site, asked)) else {
            return Err(Stop::Died(Ajax::Json(
                r#"{"success":false,"data":{"message":"No changes saved yet, so there is nothing to trash.","code":"non_existent_changeset"}}"#
                    .into(),
            )));
        };
        let ctx = context(
            asked.user,
            asked.home,
            &site.admin_url(""),
            site.constants(),
        );
        let (author, status, content) = changeset::stored(write, id).await?;
        let locked = changeset::locked_by_another(write, &ctx, id).await?;
        let autosaves = changeset::has_autosaves(write, id).await?;
        if author != ctx.user || locked || autosaves || site.constants().empty_trash_days == 0 {
            return Err(Error::Unported("trashing this changeset").into());
        }
        if status == "trash" {
            return Err(Stop::Died(Ajax::Json(
                r#"{"success":false,"data":{"message":"Changes have already been trashed.","code":"changeset_already_trashed"}}"#
                    .into(),
            )));
        }
        if !matches!(status.as_str(), "draft" | "pending" | "auto-draft") {
            return Err(Error::Unported("trashing a changeset in this status").into());
        }
        let reading = Reading(site, &ctx);
        let decoded = json_decode(&content).unwrap_or(Value::Null);
        let mut stubs = created(decoded.get_path(&[CREATED, "value"]));
        read(|| stubs.retain(|&stub| reading.created_post(stub)));
        changeset::trash(write, &ctx, id, &status).await?;
        changeset::keep_created(write, &ctx, id, &stubs).await?;
        Ok(Ajax::Json(
            r#"{"success":true,"data":{"message":"Changes trashed successfully."}}"#.into(),
        ))
    })
}

/// `WP_Customize_Manager::handle_dismiss_autosave_or_lock_request()` past
/// its checks: removes the user's own changeset lock and/or dismisses their
/// auto-draft changesets; another user's changeset, a lock held by another
/// user, or a changeset holding autosave revisions answers 501 before
/// anything is written (ADR 0037).
pub(super) fn dismiss<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let dismiss_lock = asked.post("dismiss_lock").is_some_and(|v| !v.is_empty());
        let dismiss_autosave = asked
            .post("dismiss_autosave")
            .is_some_and(|v| !v.is_empty());
        let ctx = context(
            asked.user,
            asked.home,
            &site.admin_url(""),
            site.constants(),
        );
        let id = read(|| actions::changeset_of(site, asked)).map(|(id, _)| id);
        let loaded = match id {
            Some(id) => {
                let (author, status, _) = changeset::stored(write, id).await?;
                let locked = changeset::locked_by_another(write, &ctx, id).await?;
                let autosaves = changeset::has_autosaves(write, id).await?;
                if author != ctx.user
                    || (dismiss_lock && locked)
                    || (dismiss_autosave && status != "auto-draft" && autosaves)
                {
                    return Err(Error::Unported("dismissing this changeset").into());
                }
                Some((id, status))
            }
            None => None,
        };
        if dismiss_lock {
            if let Some((id, _)) = loaded {
                changeset::clear_lock(write, id).await?;
            }
            if !dismiss_autosave {
                return Ok(Ajax::Json(
                    r#"{"success":true,"data":"changeset_lock_dismissed"}"#.into(),
                ));
            }
        }
        let keep = match loaded {
            None => Some(0),
            Some((id, status)) if status == "auto-draft" => Some(id),
            Some(_) => None,
        };
        match keep {
            Some(keep) => {
                let dismissed = changeset::dismiss_auto_drafts(write, asked.user, keep).await?;
                Ok(auto_draft_dismissed(dismissed))
            }
            None => Ok(Ajax::JsonStatus(
                axum::http::StatusCode::NOT_FOUND,
                r#"{"success":false,"data":"no_autosave_revision_to_delete"}"#.into(),
            )),
        }
    })
}

fn auto_draft_dismissed(dismissed: usize) -> Ajax {
    if dismissed > 0 {
        Ajax::Json(r#"{"success":true,"data":"auto_draft_dismissed"}"#.into())
    } else {
        Ajax::JsonStatus(
            axum::http::StatusCode::NOT_FOUND,
            r#"{"success":false,"data":"no_auto_draft_to_delete"}"#.into(),
        )
    }
}

/// The IDs of the posts made for a changeset's menus.
fn created(value: Option<&Value>) -> Vec<u64> {
    let ids = value.and_then(Value::as_array).unwrap_or_default().iter();
    let ids = ids.filter_map(|(_, id)| u64::try_from(id.to_int()).ok());
    ids.filter(|&id| id != 0).collect()
}

/// `$array[ $name ] = $value`: a name kept stays where it is.
fn set(entries: &mut Entries, name: &str, value: Value) {
    put(entries, key_of(name.as_bytes()), value);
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
            Some(Some((owner, id))) => (owner == stylesheet).then(|| id.to_string()),
            Some(None) => None,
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
    (saved, user): (&Saved, u64),
) -> Result<Option<(String, Value)>, Error> {
    let setting = match chain.find(&saved.id) {
        Lookup::Known(setting) => setting,
        Lookup::Missing => return Ok(None),
        Lookup::Unported(why) => return Err(Error::Unported(why)),
    };
    // What `update()` does with the value is decided here, where its kind is.
    let kind = match setting.update() {
        Update::Nothing => "nothing".to_string(),
        Update::RemoveMod => "remove_mod".to_string(),
        Update::Store | Update::HeaderImage => setting.kind(),
    };
    match sanitized(site, chain, &setting, (saved, user)) {
        Some(css) if kind == "custom_css" && !matches!(css, Value::String(_)) => {
            Err(Error::Unported("Additional CSS that is not text"))
        }
        value => Ok(value.map(|value| (kind, value))),
    }
}

/// `post_value()` of `saved`, which validates and sanitizes the value
/// again, none for a user who may not save the setting.
fn sanitized(
    site: &dyn Acting,
    chain: &Site<'_>,
    setting: &Setting<'_>,
    (saved, user): (&Saved, u64),
) -> Option<Value> {
    let allowed = site.user_can(user, &setting.capability()) && setting.supported(chain);
    if !allowed || !setting.validate(chain, &saved.id, &saved.value).is_empty() {
        return None;
    }
    setting.sanitize(chain, &saved.id, &saved.value).value()
}

/// The stored values the settings kept inside one change, each update the
/// next one's start: `$aggregated_multidimensionals`, by the kind and the
/// base of a setting.
type Roots = HashMap<(String, String), Value>;

/// The [`Roots`] of `settings`, read before one of them is saved.
async fn roots(
    write: &mut Write<'_>,
    chain: &Site<'_>,
    theme: (&str, &str),
    settings: &[Saved],
) -> Result<Roots, Error> {
    let mut roots = Roots::new();
    for saved in settings {
        let (base, keys) = split_id(&saved.id);
        let kind = match chain.find(&saved.id).known() {
            Some(setting @ (Setting::Theme(..) | Setting::Widget(_))) if !keys.is_empty() => {
                setting.kind()
            }
            _ => continue,
        };
        let held = match kind.as_str() {
            "option" => options::get_option(write, &base).await?,
            _ => get_theme_mod(write, theme, &base).await?,
        };
        roots.insert((kind, base), held);
    }
    Ok(roots)
}

/// `_wp_customize_publish_changeset()` and `_publish_changeset_values()`
/// over the JSON the changeset was written as: what the menus' settings did.
async fn publish<'a>(
    write: &mut Write<'_>,
    ctx: &Context,
    (site, chain): (&'a dyn Acting, &'a Site<'a>),
    theme: (&'a str, &'a str),
    content: &[u8],
) -> Result<Publishing<'a>, Error> {
    let settings = saved_settings(content, theme.0);
    let mut publishing = Publishing::new(write, (site, chain), theme, settings).await?;
    let mut roots = roots(write, chain, theme, &publishing.settings).await?;
    do_action(write, "customize_save", vec![Value::Null]);
    let mut at = 0;
    while let Some(saved) = publishing.settings.get(at) {
        at += 1;
        // A setting no one is recorded as saving is the publishing user's.
        let user = saved.user.unwrap_or(ctx.user);
        let Some((kind, value)) = read(|| to_store(site, chain, (saved, user)))? else {
            continue;
        };
        let id = saved.id.clone();
        let (base, keys) = split_id(&id);
        do_action(write, &format!("customize_save_{base}"), vec![Value::Null]);
        if let Some(Setting::Menus(menus)) = chain.find(&id).known() {
            let caps = Caps::load(write, user, None, site.constants()).await?;
            // `can_publish` is asked of a pending post, which no item is.
            let ctx = Context {
                user,
                unfiltered_html: caps.can("unfiltered_html", &[]),
                ..ctx.clone()
            };
            match menus {
                Menus::Location => publishing.store_location(write, &id, value).await?,
                Menus::Menu(menu) => publishing.menu(write, &ctx, (menu, &value)).await?,
                Menus::Item(item) => publishing.item(write, &ctx, item, value).await?,
                Menus::Created => {
                    for id in created(Some(&value)) {
                        changeset::publish_created(write, &ctx, id).await?;
                    }
                }
            }
            continue;
        }
        let value = match roots.get_mut(&(kind.clone(), base.clone())) {
            Some(root) if !keys.is_empty() => {
                *root = replaced(std::mem::take(root), &keys, value);
                root.clone()
            }
            _ => value,
        };
        match kind.as_str() {
            "option" => {
                let autoload = chain.autoload(&base);
                changeset::store_option(write, &base, (value, autoload)).await?;
            }
            // `WP_Customize_Filter_Setting::update()` stores nothing.
            "nothing" => {}
            "remove_mod" => remove_theme_mod(write, theme, &id).await?,
            "custom_css" => {
                // `edit_css` is `unfiltered_html`, as that user has it.
                let ctx = Context {
                    user,
                    unfiltered_html: unfiltered_html(write, user, site.constants()).await?,
                    ..ctx.clone()
                };
                // `empty( $css )`.
                let css = value.to_php_string();
                let css = if css == b"0" { Vec::new() } else { css };
                update_custom_css(write, &ctx, theme, &css).await?;
            }
            _ => set_theme_mod(write, theme, &base, value).await?,
        }
    }
    changeset::saved_after(write).await?;
    Ok(publishing)
}

#[cfg(test)]
mod tests;
