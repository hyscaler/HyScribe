// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the preview makes of core's settings before it lays them: the
//! values `sanitize_option()` and `js_value()` give, and which settings it
//! lays at all.

use super::*;

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn core(id: &str) -> &'static settings::Core {
    settings::core(id, "t").unwrap()
}

/// The options of the Customizer's own settings take what `sanitize_option()`
/// makes of them, as PHP's preview shows them: titles escaped, page IDs and
/// the icon as unsigned integers, and the front page setting one of its two
/// values.
#[test]
fn options_are_sanitized_as_php_previews_them() {
    let clean = |id: &str, value: Value| as_option(core(id), value);
    assert_eq!(
        clean("blogname", text("<b>&\"")),
        text("&lt;b&gt;&amp;&quot;")
    );
    assert_eq!(clean("blogdescription", text("<i>")), text("&lt;i&gt;"));
    for id in ["page_on_front", "page_for_posts", "site_icon"] {
        assert_eq!(clean(id, text("abc")), Value::Int(0), "{id}");
        assert_eq!(clean(id, text("-3")), Value::Int(3), "{id}");
        assert_eq!(clean(id, Value::Int(7)), Value::Int(7), "{id}");
    }
    assert_eq!(clean("show_on_front", text("page")), text("page"));
    assert_eq!(clean("show_on_front", text("junk")), text("posts"));
    assert_eq!(clean("show_on_front", Value::Int(1)), text("posts"));
    // A theme mod keeps the value its own callback made.
    assert_eq!(clean("header_textcolor", text("<b>")), text("<b>"));
    assert_eq!(clean("custom_logo", text("-3")), text("-3"));
}

/// The frame is shown a text with its entities decoded, as
/// `WP_Customize_Setting::js_value()` gives it, and any other value as it is.
#[test]
fn the_frame_is_shown_decoded_texts() {
    assert_eq!(
        js_value(text("&lt;a&gt; &amp; &quot;&#039;")),
        text("<a> & \"'")
    );
    assert_eq!(js_value(Value::Int(3)), Value::Int(3));
    assert_eq!(js_value(Value::Bool(false)), Value::Bool(false));
}

/// A setting is laid over the page where its update stores a value, and
/// where it removes one or keeps the header image's data; the active theme
/// stores nothing.
#[test]
fn what_an_update_stores_is_laid() {
    for id in [
        "blogname",
        "page_on_front",
        "header_textcolor",
        "header_image",
        "background_image",
    ] {
        assert!(previewable(core(id)), "{id}");
    }
    assert!(!previewable(core("active_theme")));
    assert!(!previewable(core("header_image_data")));
    assert!(previewable(settings::core("custom_css[t]", "t").unwrap()));
}
