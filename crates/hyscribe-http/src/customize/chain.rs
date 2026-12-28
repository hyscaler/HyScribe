// SPDX-License-Identifier: AGPL-3.0-or-later

//! The settings a save of the Customizer's changeset works with (ADR 0037):
//! which setting an id names, core's or a theme's, and what its
//! `sanitize()` and `validate()` answer once the extensions' filters of
//! `customize_sanitize_{id}` and `customize_validate_{id}` stand around core's
//! own callback, at the priority PHP adds it at.

use std::cell::RefCell;

use hyscribe_ext::{CustomizeKind, Request};
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};
use hyscribe_write::options::Autoload;

use super::menus::{self, Menus};
use super::settings::{self, Core, Problem, Reads, Sanitized, Update};
use super::widgets::{self, Widget};
use crate::extensions::Running;
use crate::extensions::customize::Setting as ThemeSetting;

/// The priority `WP_Customize_Setting`'s constructor adds its callbacks at.
const PRIORITY: i32 = 10;

/// `WP_Error`'s code for a value that is not valid.
const INVALID: &str = "invalid_value";

/// What a save reads of the site to find and run a setting.
pub(crate) struct Site<'a> {
    pub(crate) reads: &'a dyn Reads,
    /// The extensions' request and the active theme's state, which holds the
    /// settings it registered, where the site has extensions.
    pub(crate) running: Option<&'a Running>,
    /// The active theme's stylesheet.
    pub(crate) stylesheet: &'a str,
}

/// A setting of the manager, a theme's with the request that runs its
/// callbacks.
pub(crate) enum Setting<'a> {
    Core(&'static Core),
    Menus(Menus),
    /// A setting of the Widgets panel, made on demand.
    Widget(Widget),
    Theme(ThemeSetting, &'a Request),
}

/// What `$wp_customize->get_setting( $id )` finds, or why the save cannot say.
pub(crate) enum Lookup<'a> {
    Known(Setting<'a>),
    /// No such setting: PHP's `unrecognized`.
    Missing,
    /// A setting whose saving is not ported, with what it needs.
    Unported(&'static str),
}

impl<'a> Lookup<'a> {
    /// The setting, when a save can say what PHP does with it.
    pub(crate) fn known(self) -> Option<Setting<'a>> {
        match self {
            Lookup::Known(setting) => Some(setting),
            Lookup::Missing | Lookup::Unported(_) => None,
        }
    }
}

/// The ids of the settings whose callbacks read an attachment.
const ATTACHMENTS: [&str; 2] = ["header_video", "header_image_data"];

impl<'a> Site<'a> {
    /// `$wp_customize->get_setting( $id )`: what a theme registered, which
    /// replaces core's of the same id, else core's.
    pub(crate) fn find(&self, id: &str) -> Lookup<'a> {
        let registered = self.running.and_then(|running| {
            let setting = running.theme.setting(id)?;
            Some((setting, &*running.request))
        });
        if let Some((setting, request)) = registered {
            let kind = setting.kind();
            // An option is the extension's own, as its manifest lists it.
            let own = kind != "option"
                || request.owns_option(setting.slug(), id.split('[').next().unwrap_or_default());
            let stored = ["theme_mod", "option"].contains(&kind.as_str());
            return if !own {
                Lookup::Missing
            } else if stored {
                Lookup::Known(Setting::Theme(setting, request))
            } else {
                Lookup::Unported("a setting of a theme stored other than as a mod or an option")
            };
        }
        if let Some(core) = settings::core(id, self.stylesheet) {
            return match () {
                () if !core.registered(self.reads) => Lookup::Missing,
                () if ATTACHMENTS.contains(&id) => {
                    Lookup::Unported("a setting about an attachment")
                }
                () => Lookup::Known(Setting::Core(core)),
            };
        }
        if id.starts_with("custom_css[") {
            return Lookup::Unported("the Additional CSS of another theme");
        }
        let hooked = [
            "customize_dynamic_setting_args",
            "customize_dynamic_setting_class",
            "widget_customizer_setting_args",
        ]
        .iter()
        .any(|hook| hooks::has_action(hook));
        if hooked {
            return Lookup::Unported("a dynamic setting");
        }
        if let Some(widget) = widgets::named(id).filter(|_| self.reads.classic_theme()) {
            return match widget {
                Ok(widget) => Lookup::Known(Setting::Widget(widget)),
                Err(why) => Lookup::Unported(why),
            };
        }
        menus::find(id, self.running).unwrap_or(Lookup::Missing)
    }

    /// The `$autoload` the option `base` is stored with: the `autoload` the
    /// last of the theme's settings of it was made with.
    pub(crate) fn autoload(&self, base: &str) -> Autoload {
        let settings = self.running.map(|running| {
            let mut settings = running.theme.customized(CustomizeKind::Setting);
            settings.retain(|setting| {
                setting.kind() == "option" && settings::split_id(setting.key()).0 == base
            });
            settings
        });
        let given = settings.iter().flatten().rev();
        let mut given = given.filter_map(ThemeSetting::autoload);
        given.next().unwrap_or(Autoload::On)
    }

    /// `apply_filters( $hook, $value, ...$args )` over the extensions'
    /// filters with `core` among them at priority 10, after theirs of the same
    /// priority: they attach as they load, before a setting is made. None
    /// where one of them did not run to its end.
    fn filtered(
        &self,
        hook: &str,
        (value, args): (Value, &[Value]),
        core: &mut dyn FnMut(Value) -> Value,
    ) -> Option<Value> {
        let request = self.running.map(|running| &*running.request);
        let Some(request) = request.filter(|request| request.attached(hook)) else {
            return Some(core(value));
        };
        let before = request.unrun(hook);
        let mut pending = true;
        let answered = request.filtering(hook, value, args, &mut |at, value| {
            if pending && at.is_none_or(|priority| priority > PRIORITY) {
                pending = false;
                return core(value);
            }
            value
        });
        (request.unrun(hook) == before).then_some(answered)
    }
}

/// The messages of a validity, an array's values or a text.
fn messages(validity: &Value) -> Vec<String> {
    let lossy = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    match validity {
        Value::Array(list) => list
            .iter()
            .map(|(_, message)| lossy(&message.to_php_string()))
            .collect(),
        Value::String(text) => vec![lossy(text)],
        _ => Vec::new(),
    }
}

/// A value that is not valid.
fn invalid() -> Problem {
    (INVALID.into(), "Invalid value.".into())
}

/// What a sanitize chain answered: null is a value that is never applied.
fn answer(answered: Value) -> Sanitized {
    match answered {
        Value::Null => Sanitized::Null,
        value => Sanitized::Value(value),
    }
}

impl Setting<'_> {
    /// `$setting->type`.
    pub(crate) fn kind(&self) -> String {
        match self {
            Setting::Core(core) => core.kind_name().into(),
            Setting::Menus(menus) => menus.kind().into(),
            Setting::Widget(_) => "option".into(),
            Setting::Theme(setting, _) => setting.kind(),
        }
    }

    /// What the setting's `update()` does with a value.
    pub(crate) fn update(&self) -> Update {
        match self {
            Setting::Core(core) => core.update,
            Setting::Menus(Menus::Created) => Update::Nothing,
            Setting::Menus(_) | Setting::Widget(_) | Setting::Theme(..) => Update::Store,
        }
    }

    /// `$setting->capability`.
    pub(crate) fn capability(&self) -> String {
        match self {
            Setting::Core(core) => core.capability.into(),
            Setting::Menus(_) => menus::CAPABILITY.into(),
            Setting::Widget(_) => "edit_theme_options".into(),
            Setting::Theme(setting, _) => setting.capability(),
        }
    }

    /// Whether the active theme supports what the setting needs, as
    /// `check_capabilities()` asks after the capability.
    pub(crate) fn supported(&self, site: &Site) -> bool {
        match self {
            Setting::Core(core) => core.supported(site.reads),
            Setting::Menus(menus) => menus.supported(site.reads),
            Setting::Widget(_) => true,
            Setting::Theme(setting, _) => {
                let needs = setting.theme_supports();
                let needs: Vec<&str> = needs.iter().map(String::as_str).collect();
                needs.is_empty() || site.reads.supports(&needs)
            }
        }
    }

    /// `$setting->sanitize( $value )` of the setting `id` outside a save,
    /// where an option's value also passes `sanitize_option()`.
    pub(crate) fn post_value(&self, site: &Site, id: &str, value: &Value) -> Sanitized {
        match self {
            Setting::Theme(setting, request) => {
                setting.post_value(request, &|name| site.reads.option(name), value.clone())
            }
            _ => self.sanitize(site, id, value),
        }
    }

    /// `$setting->sanitize( $value )` of the setting `id` while it is saved.
    pub(crate) fn sanitize(&self, site: &Site, id: &str, value: &Value) -> Sanitized {
        let hook = format!("customize_sanitize_{id}");
        let args = [Value::String(id.as_bytes().to_vec())];
        let own: Box<dyn Fn(&Value) -> Sanitized> = match self {
            Setting::Core(core) => Box::new(|value| core.sanitize(site.reads, value)),
            Setting::Widget(widget) => Box::new(|value| widget.sanitize(site.reads, value)),
            Setting::Menus(menus) => {
                let value = match menus.sanitize(site.reads, value) {
                    Sanitized::Value(value)
                        if value != Value::Bool(false)
                            || matches!(menus, Menus::Location | Menus::Created) =>
                    {
                        value
                    }
                    done => return done,
                };
                let given = (value, args.as_slice());
                let filtered =
                    site.filtered(&hook, given, &mut |value| menus.callback(site.reads, value));
                return answer(filtered.unwrap_or_default());
            }
            Setting::Theme(setting, request) => {
                return answer(setting.sanitize(request, value.clone()));
            }
        };
        let error = RefCell::new(None);
        let answered = site.filtered(
            &hook,
            (value.clone(), &args),
            &mut |value| match own(&value) {
                Sanitized::Value(value) => value,
                Sanitized::Null => Value::Null,
                Sanitized::Invalid(problems) => {
                    *error.borrow_mut() = Some(problems);
                    Value::Null
                }
            },
        );
        match error.into_inner() {
            Some(problems) => Sanitized::Invalid(problems),
            None => answer(answered.unwrap_or_default()),
        }
    }

    /// What `validate_setting_values()` finds wrong with a value that is not
    /// null: `validate()`, then `sanitize()`. The late application of
    /// `customize_validate_{id}` after `validate()` is left out: it asks the
    /// same filters the same question.
    pub(crate) fn problems(&self, site: &Site, id: &str, value: &Value) -> Vec<Problem> {
        let problems = self.validate(site, id, value);
        if !problems.is_empty() {
            return problems;
        }
        match self.post_value(site, id, value) {
            Sanitized::Value(_) => Vec::new(),
            Sanitized::Null => vec![invalid()],
            Sanitized::Invalid(problems) => problems,
        }
    }

    /// `$setting->validate( $value )` of the setting `id`: each problem with
    /// the code of its `WP_Error`; none where valid.
    pub(crate) fn validate(&self, site: &Site, id: &str, value: &Value) -> Vec<Problem> {
        let coded = |message: String, known: &[Problem]| {
            let code = known.iter().find(|(_, said)| *said == message);
            (code.map_or(INVALID, |(code, _)| code).to_string(), message)
        };
        let own = match self {
            Setting::Theme(setting, request) => {
                let messages = setting.validate(request, value);
                return messages
                    .into_iter()
                    .map(|message| coded(message, &[]))
                    .collect();
            }
            Setting::Core(core) => core.validate(site.reads, value),
            Setting::Widget(_) | Setting::Menus(_) => Vec::new(),
        };
        // `WP_Customize_Custom_CSS_Setting::validate()` returns its own
        // errors before the parent's filters run.
        if self.kind() == "custom_css" && !own.is_empty() {
            return own
                .into_iter()
                .map(|(code, text)| (code.to_string(), text))
                .collect();
        }
        let hook = format!("customize_validate_{id}");
        let args = [value.clone(), Value::String(id.as_bytes().to_vec())];
        let list = |texts: Vec<String>| {
            let items = texts.into_iter().zip(0..);
            let items = items.map(|(text, at)| (Key::Int(at), Value::String(text.into_bytes())));
            Value::Array(items.collect())
        };
        let answered = site.filtered(&hook, (list(Vec::new()), &args), &mut |so_far| {
            let mut texts = messages(&so_far);
            texts.extend(own.iter().map(|(_, message)| message.clone()));
            list(texts)
        });
        let Some(answered) = answered else {
            return vec![invalid()];
        };
        let found = messages(&answered);
        found
            .into_iter()
            .map(|message| coded(message, &own))
            .collect()
    }
}

#[cfg(test)]
mod tests;
