// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic themes of `reference/package-themes/themes` as a package
//! gives them, for the `e5pk` variants of the block editor.

use std::sync::OnceLock;

use hyscribe_phpser::{Key, Value, json_decode};
use hyscribe_render::theme::{Package, Theme, classic_global_styles, packaged};

/// A fixture's file.
macro_rules! file {
    ($path:literal) => {
        include_bytes!(concat!(
            "../../../../reference/package-themes/themes/",
            $path
        ))
    };
}

/// The calls of a `supports.json` as `$_wp_theme_features` keeps them.
fn supports(json: &[u8]) -> Vec<(String, Value)> {
    let calls = json_decode(json).unwrap();
    let calls = calls.as_array().unwrap().iter().map(|(_, call)| {
        let call = call.as_array().unwrap();
        let args = call.iter().skip(1).map(|(_, arg)| arg.clone());
        let args: Vec<(Key, Value)> = (0..).map(Key::Int).zip(args).collect();
        let feature = String::from_utf8(call[0].1.to_php_string()).unwrap();
        let value = if args.is_empty() {
            Value::Bool(true)
        } else {
            Value::Array(args)
        };
        (feature, value)
    });
    calls.collect()
}

/// `add_editor_style( 'editor.css' )` of `hs-plain`.
pub(super) fn editor_style() -> (Vec<u8>, String) {
    let at = "http://127.0.0.1:8081/wp-content/themes/hs-plain/editor.css";
    (file!("hs-plain/editor.css").to_vec(), at.into())
}

fn built(slug: &str) -> Theme {
    let json = file!("hs-json/theme.json").as_slice();
    let added = |name: &str| (name.to_string(), Value::Bool(true));
    let (style, files, features) = match slug {
        "hs-plain" => {
            let mut features = supports(file!("hs-plain/supports.json"));
            features.extend([added("editor-style"), added("menus")]);
            (
                file!("hs-plain/style.css").as_slice(),
                (None, None),
                features,
            )
        }
        "hs-json" => {
            let mut features = supports(file!("hs-json/supports.json"));
            features.push(added("block-templates"));
            (
                file!("hs-json/style.css").as_slice(),
                (Some(json), None),
                features,
            )
        }
        _ => {
            let mut features = supports(file!("hs-json/supports.json"));
            features.extend([added("align-wide"), added("block-templates")]);
            let files = (None, Some(json));
            (file!("hs-json-child/style.css").as_slice(), files, features)
        }
    };
    let support = |feature: &str| {
        let found = features.iter().find(|(name, _)| name == feature);
        found.map_or(Value::Bool(false), |(_, value)| value.clone())
    };
    let global = classic_global_styles(files, None, &support);
    let formats = features.iter().any(|(name, _)| name == "post-formats");
    let template = |file: &str, name: &str, types: &[&str]| {
        let types = types.iter().map(|name| name.to_string());
        (file.to_string(), name.to_string(), types.collect())
    };
    let templates = vec![
        template("page-plain.php", "Plain page", &["page"]),
        template("page-wide.php", "Wide page", &["page", "post"]),
    ];
    packaged(Package {
        slug: slug.into(),
        template: slug.trim_end_matches("-child").into(),
        style: String::from_utf8(style.to_vec()).unwrap(),
        global: global.into(),
        features,
        formats: if formats {
            vec!["aside", "quote", "gallery"]
        } else {
            Vec::new()
        },
        templates: if slug == "hs-plain" {
            templates
        } else {
            Vec::new()
        },
        variations: Box::new(Default::default),
    })
}

/// The fixture `slug`, built once.
pub(super) fn theme(slug: &str) -> &'static Theme {
    static THEMES: [OnceLock<Theme>; 3] = [const { OnceLock::new() }; 3];
    let at = ["hs-plain", "hs-json", "hs-json-child"];
    let at = at.iter().position(|known| *known == slug).unwrap();
    THEMES[at].get_or_init(|| built(slug))
}
