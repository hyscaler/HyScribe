// SPDX-License-Identifier: AGPL-3.0-or-later

//! PHP values crossing into a component and back (`types.value`): scalars
//! as they are, strings as UTF-8 text, arrays and objects as the JSON
//! `wp_json_encode()` writes. What cannot cross (a string that is not
//! UTF-8, a serialized payload) or is larger than the guest has room for
//! does not: the callback is not called.

use std::borrow::Cow;

use hyscribe_phpser::{Float, Key, Value, json_decode, json_encode};
use wasmtime::component::{ComponentType, Lift, Lower};

/// What an extension and the log are told of a value over its room.
pub(crate) const TOO_LARGE: &str = "larger than the extension's [limits] allow";

/// Why a value does not cross.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Uncrossed {
    /// It is not UTF-8, or a serialized payload.
    Unencodable,
    /// Receiving it could take more of the guest's memory or time than its
    /// limits leave it.
    TooLarge,
}

/// What a guest may hold of a byte of text or of a file, and of a byte of JSON it parses.
pub(crate) const TEXT: usize = 2;
const JSON: usize = 3;
/// And, once parsed, of an item, a list and an object: the first node of a
/// `BTreeMap` has room for eleven entries.
const ITEM: usize = 64;
const LIST: usize = 112;
const OBJECT: usize = 448;

/// `types.value-kind`.
#[derive(ComponentType, Lift, Lower, Clone, Copy, Debug, PartialEq, Eq)]
#[component(enum)]
#[repr(u8)]
pub(crate) enum Kind {
    #[component(name = "null")]
    Null,
    #[component(name = "boolean")]
    Boolean,
    #[component(name = "int")]
    Int,
    #[component(name = "float")]
    Float,
    #[component(name = "text")]
    Text,
    #[component(name = "json")]
    Json,
}

/// `types.value` as the host lowers it, its text borrowed where it can be.
pub(crate) type Lowered<'a> = (Kind, i64, f64, &'a str);

/// `types.value` as the host lifts it.
pub(crate) type Lifted = (Kind, i64, f64, String);

/// A value ready to lower: a string where it lies, JSON once encoded.
pub(crate) struct Crossing<'a>(Kind, i64, f64, Cow<'a, str>);

impl Crossing<'_> {
    pub(crate) fn lowered(&self) -> Lowered<'_> {
        (self.0, self.1, self.2, &self.3)
    }

    /// An array or null as JSON.
    pub(crate) fn into_json(self) -> String {
        match self.0 {
            Kind::Null => "null".into(),
            _ => self.3.into_owned(),
        }
    }
}

/// `value` ready to cross, or none when it cannot.
pub(crate) fn lower(value: &Value) -> Option<Crossing<'_>> {
    let scalar = |kind, int, float| Some(Crossing(kind, int, float, Cow::Borrowed("")));
    match value {
        Value::Null => scalar(Kind::Null, 0, 0.0),
        Value::Bool(b) => scalar(Kind::Boolean, i64::from(*b), 0.0),
        Value::Int(n) => scalar(Kind::Int, *n, 0.0),
        Value::Float(f) => scalar(Kind::Float, 0, f.to_f64()),
        Value::String(bytes) => std::str::from_utf8(bytes)
            .ok()
            .map(|text| Crossing(Kind::Text, 0, 0.0, Cow::Borrowed(text))),
        _ => json_encode(value)
            .and_then(|json| String::from_utf8(json).ok())
            .map(|json| Crossing(Kind::Json, 0, 0.0, Cow::Owned(json))),
    }
}

/// Every value in `values` ready to cross to a guest with `room` for them
/// all, or why one cannot.
pub(crate) fn lower_all(values: &[Value], mut room: usize) -> Result<Vec<Crossing<'_>>, Uncrossed> {
    let crossing = values.iter().map(|value| {
        let (crossed, left) = lower_within(value, room)?;
        room = left;
        Ok(crossed)
    });
    crossing.collect()
}

/// `value` ready to cross to a guest with `room` for it, and the room left.
pub(crate) fn lower_within(value: &Value, room: usize) -> Result<(Crossing<'_>, usize), Uncrossed> {
    let (own, text) = parts(value);
    let each = match value {
        Value::String(_) => TEXT,
        _ => JSON,
    };
    let left = |text: usize| {
        let weight = own.saturating_add(text.saturating_mul(each));
        room.checked_sub(weight).ok_or(Uncrossed::TooLarge)
    };
    // Before it is encoded too, which can make six bytes of one.
    left(text)?;
    let crossed = lower(value).ok_or(Uncrossed::Unencodable)?;
    let left = left(crossed.3.len())?;
    Ok((crossed, left))
}

/// What the lists, objects and items of `value` weigh, and the length of
/// its text.
fn parts(value: &Value) -> (usize, usize) {
    let (own, entries) = match value {
        Value::String(text) => return (0, text.len()),
        Value::Array(entries) => {
            let mut places = entries.iter().zip(0..);
            let list = places.all(|((key, _), place)| *key == Key::Int(place));
            (if list { LIST } else { OBJECT }, entries)
        }
        Value::Object { properties, .. } => (OBJECT, properties),
        _ => return (0, 0),
    };
    entries
        .iter()
        .fold((own, 0), |(weight, text), (key, item)| {
            let named = match key {
                Key::String(name) => name.len(),
                Key::Int(_) => 0,
            };
            let (inner, within) = parts(item);
            (
                weight.saturating_add(ITEM).saturating_add(inner),
                text.saturating_add(named).saturating_add(within),
            )
        })
}

/// A value the component answered, or none for JSON that does not decode.
pub(crate) fn lift((kind, int, float, text): Lifted) -> Option<Value> {
    match kind {
        Kind::Null => Some(Value::Null),
        Kind::Boolean => Some(Value::Bool(int != 0)),
        Kind::Int => Some(Value::Int(int)),
        Kind::Float => Some(Value::Float(Float::from_f64(float))),
        Kind::Text => Some(Value::String(text.into_bytes())),
        Kind::Json => json_decode(text.as_bytes()),
    }
}

/// Values a component handed the host, or none when one does not decode.
pub(crate) fn lift_all(values: Vec<Lifted>) -> Option<Vec<Value>> {
    values.into_iter().map(lift).collect()
}

#[cfg(test)]
mod tests;
