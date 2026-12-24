// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The test add-on (ADR 0035): a second small extension that gives the test
//! extension a form tag and a widget, as an add-on of Contact Form 7 or
//! Elementor gives its parent a tag or a widget. It attaches to filters
//! named after its components; the parent applies them with plain values
//! (text and JSON) and uses what they answer. Built on `hyscribe-sdk`,
//! without `std`.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use hyscribe_sdk::format::esc_html;
use hyscribe_sdk::{Plugin, Value, hooks};

hyscribe_sdk::callbacks! {
    enum Cb {
        Stars => stars,
        Boom => boom,
        Controls => controls,
        Render => render,
    }
}

struct Addon;

type Answer = Result<Value, String>;

/// The argument at `at` as text, JSON as its text, empty where it is
/// neither.
fn arg(args: &[Value], at: usize) -> String {
    match args.get(at) {
        Some(Value::Text(text) | Value::Json(text)) => text.clone(),
        _ => String::new(),
    }
}

/// `ext_form_tag_render_stars( '', $name, $options )`: the markup of the
/// tag `[stars name]`. The options cross as JSON text, which is all the
/// parent chose to tell; nothing of the parent's grants comes with them.
fn stars(args: Vec<Value>) -> Answer {
    let name = esc_html(&arg(&args, 1));
    let options = esc_html(&arg(&args, 2));
    Ok(Value::Text(format!(
        "<span class=\"stars\" data-name=\"{name}\" data-options=\"{options}\">*****</span>"
    )))
}

/// A tag that traps, to show what a fault in the add-on costs the parent.
fn boom(_: Vec<Value>) -> Answer {
    core::arch::wasm32::unreachable()
}

/// `ext_widget_controls_banner( [] )`: the widget's controls as the parent
/// reads them, a JSON list.
fn controls(args: Vec<Value>) -> Answer {
    let own = r#"{"name":"title","type":"text","default":"Welcome"}"#;
    let listed = match args.first() {
        Some(Value::Json(list)) if list.len() > 2 => {
            format!("{},{own}]", list.trim_end_matches(']'))
        }
        _ => format!("[{own}]"),
    };
    Ok(Value::Json(listed))
}

/// `ext_widget_render_banner( '', $settings )`: the widget's markup from
/// the settings JSON the parent hands over.
fn render(args: Vec<Value>) -> Answer {
    let settings = esc_html(&arg(&args, 2));
    Ok(Value::Text(format!(
        "<div class=\"banner\" data-settings=\"{settings}\"></div>"
    )))
}

impl Plugin for Addon {
    fn init() -> Result<(), String> {
        let hooks_and_callbacks = [
            ("ext_form_tag_render_stars", Cb::Stars),
            ("ext_form_tag_render_boom", Cb::Boom),
            ("ext_widget_controls_banner", Cb::Controls),
            ("ext_widget_render_banner", Cb::Render),
        ];
        for (hook, callback) in hooks_and_callbacks {
            hooks::on_filter(hook, callback, 10, 3).map_err(|e| format!("{e:?}"))?;
        }
        Ok(())
    }

    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

hyscribe_sdk::plugin!(Addon);
