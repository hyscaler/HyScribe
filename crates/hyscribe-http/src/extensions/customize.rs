// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's registrations (ADR 0037, stage 2): what a theme's
//! `customize_register` callbacks add through the `customize` interface,
//! kept in the order PHP's manager keeps them, and what a setting answers
//! from them: its type, capability, transport and default, and its
//! `sanitize()` and `validate()`. The screen, the preview and the saves
//! that read them are the next stages.

use hyscribe_admin::customize::{Templated, core_template, own_template, template_like};
use hyscribe_ext::{CustomizeKind, Request, TypeTemplates};
use hyscribe_phpser::{Key, Value, wp_array_set};
use hyscribe_write::options::Autoload;
use hyscribe_write::posts::changeset::replaced;

use crate::customize::settings::{Sanitized, nested, split_id};

/// The entries one request keeps, across the five kinds.
const MAX_ENTRIES: usize = 1000;

/// What `WP_Customize_Setting::validate()` answers for a null value.
const INVALID: &str = "Invalid value.";

/// The priority `WP_Customize_Setting`'s constructor adds its callbacks at.
const PRIORITY: i32 = 10;

/// The types of its own a request keeps.
const MAX_TYPES: usize = 100;

/// The panels, sections, settings, controls and partials a theme added, what
/// it changed of the ones it did not add, and the types it registered.
#[derive(Default)]
pub(crate) struct Registry(Vec<Entry>, Vec<Entry>, Vec<Type>);

/// A type of panel, section or control a theme registered.
#[derive(Clone)]
pub(crate) struct Type {
    pub(crate) kind: CustomizeKind,
    pub(crate) name: String,
    pub(crate) templates: TypeTemplates,
}

#[derive(Clone)]
pub(crate) struct Entry {
    kind: CustomizeKind,
    /// The id, a setting's as the manager keeps it.
    pub(crate) id: String,
    /// The arguments as an array, as `add_setting()` takes them.
    pub(crate) args: Value,
    /// `sanitize_callback` and the others, by number.
    callbacks: Vec<(String, u32)>,
    /// The extension that added it, which owns the callbacks.
    slug: String,
}

impl Entry {
    /// The extension that added it.
    pub(crate) fn slug(&self) -> &str {
        &self.slug
    }

    /// The extension that added it and the number of its callback of `role`
    /// (`active_callback`, `render_callback`), the last one named.
    pub(crate) fn callback(&self, role: &str) -> Option<(&str, u32)> {
        let mut named = self.callbacks.iter().rev();
        let (_, number) = named.find(|(name, _)| name == role)?;
        Some((&self.slug, *number))
    }
}

/// The id a setting is kept under: `WP_Customize_Setting` rebuilds it from
/// its base and the keys between brackets.
fn keyed(kind: CustomizeKind, id: &str) -> String {
    if kind != CustomizeKind::Setting {
        return id.to_string();
    }
    let flat = id.replace(']', "");
    let mut parts = flat.split('[');
    let base = parts.next().unwrap_or_default();
    let keys: Vec<&str> = parts.collect();
    if keys.is_empty() {
        base.to_string()
    } else {
        format!("{base}[{}]", keys.join("]["))
    }
}

/// Where the templates of the types of `kind` are printed.
fn places(kind: CustomizeKind) -> Templated {
    match kind {
        CustomizeKind::Panel => Templated::Panel,
        CustomizeKind::Section => Templated::Section,
        _ => Templated::Control,
    }
}

impl Registry {
    /// `$wp_customize->add_panel()` and the others: an entry of the same
    /// kind and id is replaced where it stood, as an array key is.
    pub(crate) fn add(
        &mut self,
        slug: &str,
        (kind, id, args, callbacks): (CustomizeKind, &str, &Value, &[(String, u32)]),
    ) -> Result<(), String> {
        if !matches!(args, Value::Array(_)) {
            return Err(format!("the arguments of {id} are not a JSON object"));
        }
        let id = keyed(kind, id);
        if id.is_empty() {
            return Err("an entry needs an id".to_string());
        }
        let entry = Entry {
            kind,
            id,
            args: args.clone(),
            callbacks: callbacks.to_vec(),
            slug: slug.to_string(),
        };
        let held = |held: &&mut Entry| held.kind == kind && held.id == entry.id;
        if let Some(old) = self.0.iter_mut().find(held) {
            *old = entry;
            return Ok(());
        }
        if self.0.len() >= MAX_ENTRIES {
            return Err(format!("a request keeps at most {MAX_ENTRIES} entries"));
        }
        self.0.push(entry);
        Ok(())
    }

    /// `$wp_customize->remove_panel()` and the others: whether one was kept.
    pub(crate) fn remove(&mut self, kind: CustomizeKind, id: &str) -> bool {
        let id = keyed(kind, id);
        let before = self.0.len();
        self.0.retain(|held| !(held.kind == kind && held.id == id));
        self.0.len() != before
    }

    /// `$wp_customize->get_control( $id )->$property = $value` for each of
    /// `args`: laid over an entry a theme added, and kept for one that core
    /// adds.
    pub(crate) fn change(
        &mut self,
        slug: &str,
        (kind, id, args): (CustomizeKind, &str, &Value),
    ) -> Result<(), String> {
        let id = keyed(kind, id);
        let of_id = |held: &&mut Entry| held.kind == kind && held.id == id;
        let held = match self.0.iter_mut().find(of_id) {
            Some(held) => Some(held),
            None => self.1.iter_mut().find(of_id),
        };
        if let Some(held) = held {
            for (key, value) in args.as_array().into_iter().flatten() {
                let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
                wp_array_set(&mut held.args, &[&key], value.clone());
            }
            return Ok(());
        }
        if self.1.len() >= MAX_ENTRIES {
            return Err(format!("a request changes at most {MAX_ENTRIES} entries"));
        }
        self.1.push(Entry {
            kind,
            id,
            args: args.clone(),
            callbacks: Vec::new(),
            slug: slug.to_string(),
        });
        Ok(())
    }

    /// What was changed of the entries of `kind` that core adds.
    pub(crate) fn changes(&self, kind: CustomizeKind) -> Vec<Entry> {
        let of_kind = self.1.iter().filter(|held| held.kind == kind);
        of_kind.cloned().collect()
    }

    /// `$wp_customize->register_panel_type()` and the others: a type
    /// registered again takes the place of the one before.
    pub(crate) fn register(&mut self, added: Type) -> Result<(), String> {
        let place = places(added.kind);
        let known = |name: &str| core_template(place, name).is_some();
        if known(&added.name) {
            return Err(format!("{} is a type of core's", added.name));
        }
        if let TypeTemplates::Core(core) = &added.templates
            && !known(core)
        {
            return Err(format!("{core} is not a type of core's to be like"));
        }
        self.2
            .retain(|held| !(held.kind == added.kind && held.name == added.name));
        if self.2.len() >= MAX_TYPES {
            return Err(format!("a request keeps at most {MAX_TYPES} types"));
        }
        self.2.push(added);
        Ok(())
    }

    /// The `<script>` elements of the types registered of `kind`.
    pub(crate) fn templates(&self, kind: CustomizeKind) -> String {
        let of_kind = self.2.iter().filter(|held| held.kind == kind);
        let printed = of_kind.map(|held| match &held.templates {
            TypeTemplates::Own(own) => own_template(places(kind), &held.name, own),
            TypeTemplates::Core(core) => template_like(places(kind), &held.name, core),
        });
        printed.collect()
    }

    /// The entries of `kind`, in the order they were added.
    pub(crate) fn of(&self, kind: CustomizeKind) -> Vec<Setting> {
        let entries = self.0.iter().filter(|held| held.kind == kind);
        entries.cloned().map(Setting).collect()
    }

    /// The entries of `kind`, in the order kept.
    pub(crate) fn entries(&self, kind: CustomizeKind) -> Vec<Entry> {
        let of_kind = self.0.iter().filter(|held| held.kind == kind);
        of_kind.cloned().collect()
    }

    /// `$wp_customize->get_setting( $id )`.
    pub(crate) fn setting(&self, id: &str) -> Option<Setting> {
        let id = keyed(CustomizeKind::Setting, id);
        let held = |held: &&Entry| held.kind == CustomizeKind::Setting && held.id == id;
        self.0.iter().find(held).cloned().map(Setting)
    }
}

/// A setting as `WP_Customize_Setting` holds it.
pub(crate) struct Setting(Entry);

impl Setting {
    /// The id the setting is kept under.
    pub(crate) fn key(&self) -> &str {
        &self.0.id
    }

    /// The extension that added it, which owns its callbacks.
    pub(crate) fn slug(&self) -> &str {
        &self.0.slug
    }

    /// `$entry->active()`, without the filter: its `active_callback`, true
    /// where it has none and false where the callback does not answer.
    pub(crate) fn active(&self, request: &Request) -> bool {
        let Some(number) = self.callback("active_callback") else {
            return true;
        };
        let called = request.callback(&self.0.slug, number, "customize_active", &[]);
        called.is_some_and(|answer| !answer.is_empty())
    }

    /// An argument as text, `default` where it is not given (PHP's
    /// `isset()` takes a null for not given).
    fn text(&self, key: &str, default: &str) -> String {
        match self
            .0
            .args
            .get_str(key)
            .filter(|value| **value != Value::Null)
        {
            Some(value) => String::from_utf8_lossy(&value.to_php_string()).into_owned(),
            None => default.to_string(),
        }
    }

    /// `$setting->type`: where the value is stored.
    pub(crate) fn kind(&self) -> String {
        self.text("type", "theme_mod")
    }

    /// `$setting->capability`, which a user needs to change it.
    pub(crate) fn capability(&self) -> String {
        self.text("capability", "edit_theme_options")
    }

    /// `$setting->theme_supports`: the arguments of `current_theme_supports()`
    /// a theme must satisfy for the setting to be saved, none for any theme.
    pub(crate) fn theme_supports(&self) -> Vec<String> {
        let lossy = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
        match self.0.args.get_str("theme_supports") {
            Some(Value::Array(list)) => list.iter().map(|(_, item)| lossy(item)).collect(),
            Some(Value::String(feature)) if !feature.is_empty() => {
                vec![lossy(&Value::String(feature.clone()))]
            }
            _ => Vec::new(),
        }
    }

    /// `$setting->default`: what its control shows where nothing is stored.
    pub(crate) fn default_value(&self) -> Value {
        let given = self.0.args.get_str("default");
        given
            .filter(|value| **value != Value::Null)
            .cloned()
            .unwrap_or(Value::String(Vec::new()))
    }

    /// The setting's `callback` of `role` (`sanitize_callback`), the last
    /// one named.
    fn callback(&self, role: &str) -> Option<u32> {
        let mut named = self.0.callbacks.iter().rev();
        named
            .find(|(name, _)| name == role)
            .map(|(_, number)| *number)
    }

    /// `apply_filters( $hook, $value, ...$args )` over the extensions'
    /// filters with the setting's own callback of `role` among them at the
    /// priority the constructor adds it at, after those of the same priority,
    /// which attached as they loaded. A callback that does not answer
    /// gives `fault`, and so does a filter that does not run to its end.
    fn through(
        &self,
        request: &Request,
        (hook, role): (&str, &str),
        (value, args): (Value, &[Value]),
        fault: &Value,
    ) -> Value {
        let mut pending = self.callback(role);
        let before = request.unrun(hook);
        let answered = request.filtering(hook, value, args, &mut |at, value| {
            if at.is_some_and(|priority| priority <= PRIORITY) {
                return value;
            }
            let Some(number) = pending.take() else {
                return value;
            };
            let mut given = vec![value];
            given.extend_from_slice(args);
            request
                .callback(&self.0.slug, number, hook, &given)
                .unwrap_or_else(|| fault.clone())
        });
        if request.unrun(hook) == before {
            answered
        } else {
            fault.clone()
        }
    }

    /// The setting's id as a value, the second argument of its callbacks.
    fn id(&self) -> Value {
        Value::String(self.0.id.clone().into_bytes())
    }

    /// `$setting->sanitize( $value )`: the `customize_sanitize_{id}` filters.
    /// A callback that does not answer makes the value null, which is invalid
    /// and never applied.
    pub(crate) fn sanitize(&self, request: &Request, value: Value) -> Value {
        let hook = format!("customize_sanitize_{}", self.0.id);
        let args = [self.id()];
        self.through(
            request,
            (&hook, "sanitize_callback"),
            (value, &args),
            &Value::Null,
        )
    }

    /// `$setting->sanitize( $value )` outside a save: an option's value is
    /// also taken through `sanitize_option()` of its option, `stored` as the
    /// site has it, whose settings errors make it invalid.
    pub(crate) fn post_value(
        &self,
        request: &Request,
        stored: &dyn Fn(&str) -> Value,
        value: Value,
    ) -> Sanitized {
        let answer = |value| match value {
            Value::Null => Sanitized::Null,
            value => Sanitized::Value(value),
        };
        let value = self.sanitize(request, value);
        let (base, keys) = split_id(&self.0.id);
        let hook = format!("sanitize_option_{base}");
        if value == Value::Null || self.kind() != "option" || !request.attached(&hook) {
            return answer(value);
        }
        let root = match keys.is_empty() {
            true => value,
            false => replaced(stored(&base), &keys, value),
        };
        let args = [Value::String(base.into_bytes()), root.clone()];
        let before = request.unrun(&hook);
        let (root, errors) = request.keeping_settings_errors(|| request.filter(&hook, root, &args));
        if request.unrun(&hook) != before {
            return Sanitized::Null;
        }
        match errors.is_empty() {
            true => answer(nested(root, &keys).unwrap_or_default()),
            false => Sanitized::Invalid(errors),
        }
    }

    /// The `autoload` the setting was made with, which its option is stored
    /// with; none where none is given.
    pub(crate) fn autoload(&self) -> Option<Autoload> {
        let given = self.0.args.get_str("autoload")?;
        match given {
            Value::Null => None,
            Value::Bool(true) => Some(Autoload::On),
            Value::Bool(false) => Some(Autoload::Off),
            Value::String(text) if text == b"on" || text == b"yes" => Some(Autoload::On),
            Value::String(text) if text == b"off" || text == b"no" => Some(Autoload::Off),
            _ => Some(Autoload::Auto),
        }
    }

    /// `$setting->js_value()` of `value`: the `customize_sanitize_js_{id}`
    /// filters, the setting's own `sanitize_js_callback` among them.
    pub(crate) fn for_js(&self, request: &Request, value: Value) -> Value {
        let hook = format!("customize_sanitize_js_{}", self.0.id);
        let args = [self.id()];
        self.through(
            request,
            (&hook, "sanitize_js_callback"),
            (value, &args),
            &Value::Null,
        )
    }

    /// `$setting->validate( $value )`: the messages of the
    /// `customize_validate_{id}` filters, none where the value is valid. A
    /// filter answers the messages so far, an array of them or one text; a
    /// callback that does not answer makes the value invalid.
    pub(crate) fn validate(&self, request: &Request, value: &Value) -> Vec<String> {
        if *value == Value::Null {
            return vec![INVALID.to_string()];
        }
        let hook = format!("customize_validate_{}", self.0.id);
        let args = [value.clone(), self.id()];
        let fault = Value::Array(vec![(Key::Int(0), Value::String(INVALID.into()))]);
        let answered = self.through(
            request,
            (&hook, "validate_callback"),
            (Value::Array(Vec::new()), &args),
            &fault,
        );
        messages(&answered)
    }
}

/// The messages a validity holds: an array's values or a text.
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

#[cfg(test)]
mod tests;
