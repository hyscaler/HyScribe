// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A PHP value crossing a hook.

use alloc::string::String;

/// A PHP value: arrays and objects as the JSON `wp_json_encode()` writes.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`, a PHP `bool`.
    Bool(bool),
    /// A PHP `int`, 64-bit signed.
    Int(i64),
    /// A PHP `float`, an IEEE 754 double.
    Float(f64),
    /// A PHP `string`, held as UTF-8 text.
    Text(String),
    /// An array or object, as JSON.
    Json(String),
}

impl Value {
    /// The text of a `Text` value; `None` for every other variant.
    pub fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The number of an `Int` value; `None` for every other variant.
    pub fn int(&self) -> Option<i64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Value {
        Value::Text(text.into())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Value {
        Value::Text(text)
    }
}

impl From<i64> for Value {
    fn from(n: i64) -> Value {
        Value::Int(n)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}

#[cfg(test)]
mod tests;
