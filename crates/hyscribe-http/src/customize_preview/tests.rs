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
            is_admin: false,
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

/// `noindex` joins the robots meta of a page, or adds one before the head
/// ends; a meta left open is no meta, so one is added.
#[test]
fn noindex_joins_the_robots_meta_or_adds_one() {
    let meta = "<meta name='robots' content='max-image-preview:large' />";
    let joined = "<meta name='robots' content='max-image-preview:large, noindex, follow' />";
    assert_eq!(
        super::noindex(format!("<head>{meta}</head>")),
        format!("<head>{joined}</head>")
    );
    let added = "<head><meta name='robots' content='noindex, follow' />\n</head>";
    assert_eq!(super::noindex("<head></head>".into()), added);
    let open = "<head><meta name='robots' content='max-image</head>";
    let said = "<head><meta name='robots' content='max-image<meta name='robots' content='noindex, follow' />\n</head>";
    assert_eq!(super::noindex(open.into()), said);
}

/// A page of a site that previews nothing is served as it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_without_a_preview_is_not_dressed() {
    let site = crate::tests::oracle_site().await;
    assert_eq!(super::dress(&site, "<html></html>".into()), "<html></html>");
}

/// A request of the site with the test theme active, before its
/// `customize_register`, and the user 1.
async fn themed(sql: &str, dir: &std::path::Path) -> (Arc<Site>, Arc<Viewer>) {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(&format!("{active}{sql}")).await;
    let (site, _) = with_test_theme(&db, dir).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    site.running = Some(crate::extensions::request(&site, false).unwrap());
    let (site, handle) = (Arc::new(site), Handle::current());
    let reading = site.clone();
    let viewer = tokio::task::spawn_blocking(move || {
        let reads = LoginReads::new(&reading, handle, now());
        Arc::new(Viewer::read(&reads, 1, Vec::new()))
    });
    (site, viewer.await.unwrap())
}

/// The keys between a setting's brackets reach into the option it is stored
/// in, and a setting of a type of the theme's own is shown its default and
/// lays nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_reaches_into_its_option() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let stored = "INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('ext_note', 'a:1:{s:1:\"a\";a:2:{s:1:\"b\";s:3:\"old\";s:1:\"c\";s:4:\"kept\";}}', 'on');";
    let dir = tempfile::tempdir().unwrap();
    let (site, viewer) = themed(stored, dir.path()).await;
    let running = site.running.as_ref().unwrap();
    for (kind, id, json) in [
        (
            CustomizeKind::Setting,
            "ext_note[a][b]",
            r#"{"type":"option"}"#,
        ),
        (
            CustomizeKind::Setting,
            "ext_note[a][c]",
            r#"{"type":"option"}"#,
        ),
        (
            CustomizeKind::Setting,
            "own",
            r#"{"type":"own_kind","default":"d"}"#,
        ),
        (CustomizeKind::Panel, "nav_menus", "{}"),
    ] {
        let args = json_decode(json.as_bytes()).unwrap();
        let entry = (kind, id, &args, [].as_slice());
        running
            .theme
            .customize_add("hyscribe-theme", entry)
            .unwrap();
    }
    let laid = |values: Vec<(String, Value)>| {
        let (site, viewer, handle) = (site.clone(), viewer.clone(), Handle::current());
        tokio::task::spawn_blocking(move || {
            let (prepared, _) = settings(&site, &viewer, handle, ("hyscribe-theme", values));
            let mut chrome = Chrome::default();
            let laid = lay(&site, "hyscribe-theme", &prepared, &mut chrome);
            (laid, chrome)
        })
    };
    let shown = |laid: &Laid, id: &str| {
        let found = laid.shown.iter().find(|(shown, _)| shown == id);
        found.map(|(_, value)| value.clone())
    };
    let posted = vec![
        ("ext_note[a][b]".to_string(), text("new")),
        ("own".to_string(), text("posted")),
    ];
    let (changed, chrome) = laid(posted).await.unwrap();
    assert_eq!(
        changed.options.get("ext_note").map(Vec::as_slice),
        Some(&br#"a:1:{s:1:"a";a:2:{s:1:"b";s:3:"new";s:1:"c";s:4:"kept";}}"#[..])
    );
    assert_eq!(changed.options.len(), 1);
    assert_eq!(shown(&changed, "ext_note[a][b]"), Some(text("new")));
    assert_eq!(shown(&changed, "ext_note[a][c]"), Some(text("kept")));
    assert_eq!(shown(&changed, "own"), Some(text("d")));
    let named = chrome.panels.iter().filter(|(id, _)| id == "nav_menus");
    assert_eq!(named.count(), 1);
    // Nothing posted: what is stored is shown, and nothing is laid.
    let (kept, _) = laid(Vec::new()).await.unwrap();
    assert!(kept.options.is_empty());
    assert_eq!(shown(&kept, "ext_note[a][b]"), Some(text("old")));
}

/// Core's settings read a serialized option as the array it holds, and a
/// preview looks at no attachment.
#[tokio::test(flavor = "multi_thread")]
async fn the_settings_read_the_site_s_options() {
    use settings::Reads;
    let site = crate::tests::oracle_site().await;
    let front = Front {
        site: &site,
        running: None,
        ctx: Context {
            user: 1,
            can_publish: false,
            home: site.home.clone().into(),
            upload_host: Vec::new(),
            unfiltered_html: false,
            constants: site.constants,
            now: 0,
            is_admin: false,
        },
    };
    assert_eq!(front.option("active_plugins"), Value::Array(Vec::new()));
    assert_eq!(front.option("show_on_front"), text("posts"));
    assert!(front.attachment(1).is_none());
}
