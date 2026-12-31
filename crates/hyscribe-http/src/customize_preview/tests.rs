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
        "header_image_data",
        "background_image",
    ] {
        assert!(previewable(core(id)), "{id}");
    }
    assert!(!previewable(core("active_theme")));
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

/// The user `id` of `site`.
fn viewer(site: &Site, id: u64) -> Viewer {
    tokio::task::block_in_place(|| {
        let reads = LoginReads::new(site, Handle::current(), now());
        Viewer::read(&reads, id, Vec::new())
    })
}

/// What `viewer`'s preview of `site` reads.
fn front<'a>(site: &'a Arc<Site>, viewer: &'a Viewer) -> Front<'a> {
    Front {
        site,
        running: site.running.as_ref(),
        handle: Handle::current(),
        viewer,
        ctx: Context {
            user: viewer.seen.user,
            can_publish: false,
            home: Vec::new(),
            upload_host: Vec::new(),
            unfiltered_html: false,
            constants: site.constants,
            now: 0,
            is_admin: false,
        },
        salt: None,
    }
}

/// The site answers what core's settings read of it: an option decoded, and
/// the folders of the active theme.
#[tokio::test(flavor = "multi_thread")]
async fn the_settings_read_the_site() {
    let site = crate::tests::oracle_site().await;
    let visitor = viewer(&site, 0);
    let front = front(&site, &visitor);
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
    let visitor = viewer(&site, 0);
    let front = front(&site, &visitor);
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
    let dressed = super::dress(&site, &viewer(&site, 1), "<html></html>".into());
    assert_eq!(dressed.unwrap(), "<html></html>");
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
    site.running = Some(crate::extensions::request(&site, "/").unwrap());
    let site = Arc::new(site);
    let viewer = Arc::new(viewer(&site, 1));
    (site, viewer)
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
            let front = front(&site, &viewer);
            let own = ("hyscribe-theme", values);
            let (prepared, _) = settings((&site, &front), &viewer, handle, own);
            let mut chrome = Chrome::default();
            let slug = "hyscribe-theme";
            let before = Reads::new(&site, front.handle.clone()).mods(slug, false);
            let laid = lay((&site, &front), (slug, before), &prepared, &mut chrome);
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
    // Core's own setting of the posts made for menus is previewed as its
    // default, and of the theme's only the one stored in its option.
    let names = |laid: &Laid| {
        let mut names: Vec<String> = laid.options.keys().cloned().collect();
        names.sort();
        names
    };
    assert_eq!(names(&changed), ["ext_note", CREATED]);
    assert_eq!(shown(&changed, "ext_note[a][b]"), Some(text("new")));
    assert_eq!(shown(&changed, "ext_note[a][c]"), Some(text("kept")));
    assert_eq!(shown(&changed, "own"), Some(text("d")));
    let named = chrome
        .told
        .panels
        .iter()
        .filter(|(id, _)| id == "nav_menus");
    assert_eq!(named.count(), 1);
    // Nothing posted: what is stored is shown, and nothing is laid.
    let (kept, _) = laid(Vec::new()).await.unwrap();
    assert_eq!(names(&kept), [CREATED]);
    assert_eq!(shown(&kept, "ext_note[a][b]"), Some(text("old")));
}

/// A post that is no attachment is none to the settings.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_is_no_attachment() {
    use settings::Reads as _;
    let site = crate::tests::oracle_site().await;
    let visitor = viewer(&site, 0);
    let front = front(&site, &visitor);
    let none = tokio::task::block_in_place(|| front.attachment(1).is_none());
    assert!(none);
}

/// A menu printed twice with the same arguments is told once.
#[test]
fn a_menu_printed_twice_is_told_once() {
    use hyscribe_render::site::Previewing as _;
    let page = page::Page::new(false);
    let args = |menu: i64| object(vec![("menu", Value::Int(menu))]);
    page.menu("aa", &args(1));
    page.menu("aa", &args(1));
    page.menu("bb", &args(2));
    let told = object(vec![("aa", args(1)), ("bb", args(2))]);
    assert_eq!(page.menus(), told);
}

/// Partials are asked for by a form that says so, never by a query.
#[test]
fn partials_are_asked_for_by_a_form() {
    let query = HashMap::from([("customize_changeset_uuid".to_string(), "u".to_string())]);
    let uri = "/".parse().unwrap();
    let asked = |said: &str, post: bool| {
        let form = Value::Array(vec![
            (
                Key::String(b"wp_customize_render_partials".to_vec()),
                text(said),
            ),
            (Key::String(b"partials".to_vec()), text("{}")),
        ]);
        Asked::of(&query, (&form, post), &uri).unwrap().partials
    };
    assert_eq!(asked("1", true), Some(Some(b"{}".to_vec())));
    assert_eq!(asked("1", false), None);
    assert_eq!(asked("", true), None);
    assert_eq!(asked("", false), None);
}

/// The nonce of a widget's save is given where the theme has classic widgets.
#[tokio::test(flavor = "multi_thread")]
async fn the_widgets_nonce_is_a_classic_theme_s() {
    let site = crate::tests::oracle_site().await;
    let user = viewer(&site, 1);
    let names = |classic: bool| {
        let given = tokio::task::block_in_place(|| nonces(&site, &user, ("t", classic)));
        given.into_iter().map(|(name, _)| name).collect::<Vec<_>>()
    };
    let block = names(false);
    assert!(!block.contains(&"update-widget"));
    assert!(block.contains(&"customize-menus") && block.contains(&"save"));
    let classic = names(true);
    assert!(classic.contains(&"update-widget"));
    assert_eq!(classic.len(), block.len() + 1);
}

/// A preview knows the theme's kind, whether its user may post any HTML and
/// every image size, the theme's own among them.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_reads_the_theme_and_its_user() {
    use settings::Reads as _;
    let site = crate::tests::oracle_site().await;
    let user = viewer(&site, 1);
    let mut front = front(&site, &user);
    assert!(!front.classic_theme());
    assert!(!front.unfiltered_html());
    front.ctx.unfiltered_html = true;
    assert!(front.unfiltered_html());
    let sizes = front.image_sizes();
    for size in ["thumbnail", "medium", "medium_large", "large", "2048x2048"] {
        assert!(sizes.iter().any(|known| known == size), "{size}: {sizes:?}");
    }
}

/// A post the panel made for a menu is the preview's to show while it is a
/// draft its user may edit and publish.
#[tokio::test(flavor = "multi_thread")]
async fn a_created_post_is_one_its_user_may_publish() {
    use settings::Reads as _;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let users = include_str!("../../../../reference/rest/users.sql");
    let posts = "INSERT INTO wp_posts (ID, post_author, post_status, post_type, post_title, post_content, \
        post_excerpt, to_ping, pinged, post_content_filtered) VALUES \
        (801, 702, 'auto-draft', 'post', 'A', '', '', '', '', ''), \
        (802, 702, 'draft', 'post', 'B', '', '', '', '', ''), \
        (803, 702, 'publish', 'post', 'C', '', '', '', '', ''), \
        (804, 703, 'draft', 'post', 'D', '', '', '', '', '');";
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed(&format!("{users}{posts}"), dir.path()).await;
    for (user, id, may) in [
        (1, 801, true),
        (1, 802, true),
        (1, 803, false),
        (1, 899, false),
        (702, 801, true),
        // An author may publish, but not edit another's.
        (702, 804, false),
        // A contributor may edit their own, but not publish it.
        (703, 804, false),
        (704, 801, false),
    ] {
        let user_seen = viewer(&site, user);
        let front = front(&site, &user_seen);
        let created = tokio::task::block_in_place(|| front.created_post(id));
        assert_eq!(created, may, "{user} {id}");
    }
}

/// What a user without the capability posts is laid nowhere, core's own
/// setting gives way to one of the theme's of its name, and the active theme
/// is no setting of the preview.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_is_laid_for_who_may_change_it() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = themed("", dir.path()).await;
    let args = json_decode(br#"{"type":"option"}"#).unwrap();
    let entry = (
        CustomizeKind::Setting,
        "blogdescription",
        &args,
        [].as_slice(),
    );
    let theme = &site.running.as_ref().unwrap().theme;
    theme.customize_add("hyscribe-theme", entry).unwrap();
    let posted = [
        ("blogname", text("A")),
        ("blogdescription", text("B")),
        (
            "sidebars_widgets[wp_inactive_widgets]",
            Value::Array(Vec::new()),
        ),
        (CREATED, Value::Array(Vec::new())),
    ];
    for (user, may) in [(1, true), (0, false)] {
        let user = viewer(&site, user);
        let front = front(&site, &user);
        let values = posted.clone().map(|(id, value)| (id.to_string(), value));
        let own = ("hyscribe-theme", values.to_vec());
        let (prepared, _) = tokio::task::block_in_place(|| {
            settings((&site, &front), &user, Handle::current(), own)
        });
        assert!(prepared.iter().all(|setting| setting.id != "active_theme"));
        for (id, _) in &posted {
            let named: Vec<_> = prepared.iter().filter(|given| given.id == *id).collect();
            let [setting] = named[..] else {
                panic!("{id}: {}", named.len());
            };
            // An option the theme does not own is not shown.
            let shown = may && *id != "blogdescription";
            assert_eq!(setting.allowed, shown, "{id}");
            assert_eq!(setting.value.is_some(), may, "{id}");
        }
    }
}

/// The messages of a problem's code are told together, each code apart.
#[test]
fn a_value_s_problems_are_told_by_their_code() {
    let problem = |code: &str, said: &str| (code.to_string(), said.to_string());
    let chrome = Chrome {
        validities: vec![
            ("good".into(), Vec::new()),
            (
                "bad".into(),
                vec![
                    problem("one", "First."),
                    problem("two", "Second."),
                    problem("one", "Third."),
                ],
            ),
        ],
        ..Chrome::default()
    };
    let told =
        String::from_utf8(hyscribe_phpser::json_encode(&validities(&chrome)).unwrap()).unwrap();
    let said = r#"{"good":true,"bad":{"one":{"message":"First. Third.","data":null},"two":{"message":"Second.","data":null}}}"#;
    assert_eq!(told, said);
}

/// What core registers is told active, but where the theme has said of its
/// own of that id whether it is.
#[test]
fn a_theme_s_own_word_on_a_section_stands() {
    let mut told = Told {
        sections: vec![("colors".to_string(), false)],
        ..Told::default()
    };
    core_chrome(&mut told);
    let said = |id: &str| {
        let found = told.sections.iter().filter(|(known, _)| known == id);
        found.map(|(_, active)| *active).collect::<Vec<_>>()
    };
    assert_eq!(said("colors"), [false]);
    assert_eq!(said("custom_css"), [true]);
}

/// The preview of a changeset not stored yet, with nothing posted.
fn unposted() -> Asked {
    let uuid = "11111111-2222-4333-8444-555555555555".to_string();
    let query = HashMap::from([("customize_changeset_uuid".to_string(), uuid)]);
    let form = Value::Array(Vec::new());
    Asked::of(&query, (&form, false), &"/".parse().unwrap()).unwrap()
}

/// A widget's settings are signed with the stored salt where the
/// configuration has none.
#[tokio::test(flavor = "multi_thread")]
async fn widgets_are_signed_with_the_stored_salt() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let salts = "REPLACE INTO wp_options (option_name, option_value, autoload) VALUES \
        ('auth_key', 'stored key', 'on'), ('auth_salt', 'stored salt', 'on');";
    let dir = tempfile::tempdir().unwrap();
    let (site, viewer) = themed(salts, dir.path()).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    site.salts = Vec::new();
    let site = Arc::new(site);
    let asked = unposted();
    let laid = prepare(&site, &asked, &viewer, ("hyscribe-theme", None));
    let laid = laid.await.unwrap();
    let widget = laid.chrome.told.values.iter();
    let widget = widget.into_iter().find(|(id, _)| id == "widget_block[2]");
    let field = |name: &str| widget.unwrap().1.get_str(name).unwrap().to_php_string();
    let signed = hyscribe_phpser::base64_decode(&field("encoded_serialized_instance"));
    let hash = hash_hmac_md5(&signed, b"stored keystored salt");
    assert_eq!(field("instance_hash_key"), hash.into_bytes());
}

/// Callbacks of which the one on `map_meta_cap` stops its request.
struct Stops;

impl hyscribe_model::hooks::Dispatch for Stops {
    fn attached(&self, hook: &str) -> bool {
        assert_ne!(hook, "map_meta_cap");
        false
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// Settings whose reading stops part way are laid nowhere, the changeset's
/// title among them.
#[tokio::test(flavor = "multi_thread")]
async fn settings_that_cannot_be_read_are_not_laid() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let held = "INSERT INTO wp_posts (ID, post_author, post_status, post_type, post_title, \
        post_content, post_excerpt, to_ping, pinged, post_content_filtered) VALUES (9801, 1, \
        'draft', 'customize_changeset', '', '{\"blogname\":{\"value\":\"T\"}}', '', '', '', '');";
    let dir = tempfile::tempdir().unwrap();
    let (site, viewer) = themed(held, dir.path()).await;
    let asked = unposted();
    let found = Some((9801, "draft".to_string()));
    let read = async || {
        let prepared = prepare(&site, &asked, &viewer, ("hyscribe-theme", found.clone()));
        prepared.await.unwrap()
    };
    assert!(read().await.values.contains_key("blogname"));
    let stops: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(Stops);
    let stopped = hyscribe_model::hooks::within(Some(stops), read()).await;
    assert!(stopped.values.is_empty() && stopped.patch.is_empty());
}

/// A previewed page whose panels cannot be read is an error, not a page
/// without its scripts.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_whose_panels_cannot_be_read_is_an_error() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, viewer) = themed("", dir.path()).await;
    let overlay = Overlay::over(HashMap::new(), menus::Previewed::default());
    site.overlay.set(overlay).unwrap();
    let dressed = || dress(&site, &viewer, "<html></html>".into());
    // The theme prints no footer, so the preview's scripts are added.
    let page = dressed().unwrap();
    assert!(page.contains("id=\"customize-preview-js\""), "{page}");
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let rename = async |from: &str, to: &str| {
        let sql = format!("RENAME TABLE {from} TO {to}");
        hyscribe_testkit::writes::run_sql(&db, sql).await.unwrap();
    };
    rename("wp_users", "wp_users_away").await;
    let failed = dressed().is_err();
    rename("wp_users_away", "wp_users").await;
    assert!(failed);
}
