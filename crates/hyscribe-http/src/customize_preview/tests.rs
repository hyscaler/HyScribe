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

/// A previewed option is held as `update_option()` stores it: an array
/// serialized, and a text that would read back as serialized data too.
#[test]
fn a_previewed_option_is_held_as_it_is_stored() {
    let list = Value::Array(vec![(Key::Int(0), text("a"))]);
    assert_eq!(kept(&list), b"a:1:{i:0;s:1:\"a\";}");
    assert_eq!(kept(&text("a:0:{}")), b"s:6:\"a:0:{}\";");
    assert_eq!(kept(&text("plain")), b"plain");
    assert_eq!(kept(&Value::Int(3)), b"3");
}

/// What a visitor's preview of `site` reads.
fn front(site: &Site) -> Front<'_> {
    Front {
        site,
        running: None,
        ctx: Context {
            user: 0,
            can_publish: false,
            home: Vec::new(),
            upload_host: Vec::new(),
            unfiltered_html: false,
            constants: site.constants,
            now: 0,
        },
    }
}

/// The site answers what core's settings read of it: an option decoded, and
/// the folders of the active theme.
#[tokio::test(flavor = "multi_thread")]
async fn the_settings_read_the_site() {
    let site = crate::tests::oracle_site().await;
    let front = front(&site);
    use settings::Reads as _;
    assert_eq!(front.option("active_plugins"), Value::Array(Vec::new()));
    assert_eq!(front.option("show_on_front"), text("posts"));
    let theme = "http://127.0.0.1:8081/wp-content/themes/twentytwentyfive".to_string();
    assert_eq!(front.directory_uris(), (theme.clone(), theme));
}

/// A previewed item is the post its save would make, of the user previewing.
#[tokio::test(flavor = "multi_thread")]
async fn a_previewed_item_is_its_user_s_post() {
    let site = crate::tests::oracle_site().await;
    let front = front(&site);
    let chain = chain::Site {
        reads: &front,
        running: None,
        stylesheet: "",
    };
    let given = r#"{"title":"T","attr_title":"A","description":"D","position":4}"#;
    let given = json_decode(given.as_bytes()).unwrap();
    let previewed = menus::Previewed::new(&chain, &[("nav_menu_item[-3]".into(), given)], 7);
    let post = &previewed.items[0].post;
    assert_eq!((post.author, post.menu_order), (7, 4));
    let texts = [&post.title, &post.excerpt, &post.content];
    assert_eq!(texts, [b"T", b"A", b"D"]);
    let kind = (post.status.as_str(), post.post_type.as_str());
    assert_eq!(kind, ("publish", "nav_menu_item"));
}
