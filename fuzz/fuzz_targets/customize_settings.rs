// SPDX-License-Identifier: AGPL-3.0-or-later

//! The values a Customizer save or preview gives core's settings, a menu and
//! a menu's item: any JSON is sanitized without a panic, an address kept
//! holds nothing that ends an attribute, a color is one, Additional CSS that
//! passes closes no `style` tag, and a menu's texts hold no script.

#![no_main]

use hyscribe_http::fuzzing::{Attachment, Menus, Reads, Sanitized, core};
use hyscribe_phpser::{Value, json_decode};
use libfuzzer_sys::fuzz_target;

const SETTINGS: [&str; 24] = [
    "blogname",
    "blogdescription",
    "site_icon",
    "custom_logo",
    "header_text",
    "header_textcolor",
    "background_color",
    "header_video",
    "external_header_video",
    "header_image",
    "header_image_data",
    "background_image",
    "background_image_thumb",
    "background_preset",
    "background_position_x",
    "background_position_y",
    "background_size",
    "background_repeat",
    "background_attachment",
    "show_on_front",
    "page_on_front",
    "page_for_posts",
    "custom_css[fuzz]",
    "nav_menu_locations[main]",
];

/// A site whose theme supports everything and whose attachments are all
/// pictures.
struct Fuzzed;

impl Reads for Fuzzed {
    fn option(&self, _: &str) -> Value {
        Value::String(b"option".to_vec())
    }
    fn supports(&self, _: &[&str]) -> bool {
        true
    }
    fn support(&self, _: &str, _: &str) -> Value {
        Value::String(b"abcdef".to_vec())
    }
    fn directory_uris(&self) -> (String, String) {
        let uri = "https://example.org/wp-content/themes/fuzz";
        (uri.into(), uri.into())
    }
    fn attachment(&self, id: u64) -> Option<Attachment> {
        Some(Attachment {
            mime: "image/png".into(),
            file: "/uploads/a.png".into(),
            size: id,
        })
    }
}

fn ends_attribute(url: &Value) -> bool {
    url.to_php_string().iter().any(|b| b"\"<> ".contains(b))
}

fn closes_style(css: &[u8]) -> bool {
    css.windows(8)
        .any(|tag| tag[..7].eq_ignore_ascii_case(b"</style") && b" \t\x0c\r\n/>".contains(&tag[7]))
}

// The first byte picks the setting; the rest is its value's JSON, or its
// text where it is none.
fuzz_target!(|data: &[u8]| {
    let Some((&pick, json)) = data.split_first() else {
        return;
    };
    let value = json_decode(json).unwrap_or_else(|| Value::String(json.to_vec()));
    if let Some(core) = SETTINGS
        .get(usize::from(pick) % (SETTINGS.len() + 2))
        .and_then(|id| core(id, "fuzz"))
    {
        let id = core.id;
        let problems = core.validate(&Fuzzed, &value);
        if id == "custom_css" && problems.is_empty() {
            assert!(!closes_style(&value.to_php_string()));
        }
        let Sanitized::Value(kept) = core.sanitize(&Fuzzed, &value) else {
            return;
        };
        match id {
            "background_image" | "background_image_thumb" | "external_header_video" => {
                assert!(!ends_attribute(&kept), "{kept:?}");
            }
            "background_color" | "header_textcolor" => {
                let color = kept.to_php_string();
                let color = color.strip_suffix(b"\n").unwrap_or(&color);
                assert!(color == b"blank" || color.iter().all(u8::is_ascii_hexdigit));
            }
            "header_image_data" => {
                let image = kept.get_str("choice").unwrap_or(&kept);
                for name in ["url", "thumbnail_url"] {
                    assert!(!image.get_str(name).is_some_and(ends_attribute), "{kept:?}");
                }
            }
            _ => {}
        }
    }
    for menu in [Menus::Location, Menus::Menu(-1), Menus::Item(-1)] {
        let Sanitized::Value(kept) = menu.sanitize(&Fuzzed, &value) else {
            continue;
        };
        if menu == Menus::Location {
            continue;
        }
        assert!(!kept.get_str("url").is_some_and(ends_attribute), "{kept:?}");
        for name in ["name", "title", "attr_title", "description"] {
            let text = kept.get_str(name).map(Value::to_php_string);
            let text = text.unwrap_or_default().to_ascii_lowercase();
            assert!(!text.windows(7).any(|w| w == b"<script"), "{kept:?}");
        }
        // Sanitizing again what is kept keeps an array an array.
        assert!(!matches!(menu.sanitize(&Fuzzed, &kept), Sanitized::Null));
    }
});
