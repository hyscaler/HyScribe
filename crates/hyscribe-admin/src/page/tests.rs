// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::menu::MenuUser;
use crate::tests::Role;

/// An administrator whose site and options a test sets.
#[derive(Default)]
struct Fake {
    color: Option<&'static [u8]>,
    preferences: Option<&'static [u8]>,
    home: &'static str,
    site: &'static str,
    /// The stored user settings.
    stored: Option<&'static [u8]>,
    /// The settings cookie.
    settings: Option<&'static str>,
    /// The user's role, an administrator when empty.
    role: &'static str,
    /// Whether an extension adds the top level page `my-page`.
    extension_page: bool,
    /// Whether an extension registered and enqueued a script module.
    modules: bool,
    /// The media templates an extension's `wp_enqueue_media()` adds.
    media: std::cell::Cell<&'static str>,
    /// How many times `enqueue_block_types()` ran.
    block_types: std::cell::Cell<usize>,
    /// The `block_assets_phase()` calls made on the screen.
    block_assets: std::cell::RefCell<Vec<bool>>,
}

impl MenuUser for Fake {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn own_types(&self) -> Vec<crate::own_types::OwnType> {
        Vec::new()
    }
    fn can(&self, cap: &str) -> bool {
        Role(if self.role.is_empty() {
            "administrator"
        } else {
            self.role
        })
        .can(cap)
    }
    fn moderated_comments(&self) -> u64 {
        0
    }
    fn transient(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        let page = crate::menu::PluginPage {
            parent: None,
            page_title: "My page".into(),
            menu_title: "My page".into(),
            capability: "read".into(),
            slug: "my-page".into(),
            icon: String::new(),
            position: None,
        };
        if self.extension_page {
            vec![page]
        } else {
            Vec::new()
        }
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

impl BarSite for Fake {
    fn archive_link(&self, _: &str) -> Option<String> {
        None
    }
    fn home_url(&self) -> String {
        format!("{}/", self.home)
    }
    fn admin_url(&self, path: &str) -> String {
        format!("{}/hs-admin/{path}", self.site)
    }
    fn blogname(&self) -> String {
        "Tools".into()
    }
    fn logout_url(&self) -> String {
        String::new()
    }
    fn names(&self) -> (String, String) {
        ("admin".into(), "admin".into())
    }
    fn avatar(&self, _: i64) -> String {
        String::new()
    }
}

impl Urls for Fake {
    fn site_url(&self) -> String {
        self.site.into()
    }
    fn admin_url(&self, path: &str) -> String {
        BarSite::admin_url(self, path)
    }
    fn fill(&self, text: &str) -> String {
        text.into()
    }
}

impl PageSite for Fake {
    fn additional_css(&self) -> Vec<u8> {
        Vec::new()
    }
    /// An extension's `ext_ticket` edited by who edits pages, with the block
    /// editor, and its `ext_note`, with none.
    fn own_editor(&self, kind: &str) -> Option<(String, bool)> {
        match kind {
            "ext_ticket" => Some(("edit_pages".into(), true)),
            "ext_note" => Some(("edit_pages".into(), false)),
            _ => None,
        }
    }
    fn extension_media(&self, _: &mut Assets, _: &Browser) -> String {
        self.media.get().into()
    }
    fn enqueue_block_types(&self) {
        self.block_types.set(self.block_types.get() + 1);
    }
    fn block_assets_phase(&self, running: bool) {
        self.block_assets.borrow_mut().push(running);
    }
    fn entity_modules(&self) -> Vec<String> {
        Vec::new()
    }
    fn plugin_files(&self) -> Vec<String> {
        Vec::new()
    }
    fn user_option(&self, _: &str) -> Option<Vec<u8>> {
        self.stored.map(<[u8]>::to_vec)
    }
    fn settings_cookie(&self) -> Option<String> {
        self.settings.map(str::to_string)
    }
    fn user_id(&self) -> u64 {
        7
    }
    fn active_theme(&self) -> &hyscribe_render::theme::Theme {
        static THEME: std::sync::OnceLock<hyscribe_render::theme::Theme> =
            std::sync::OnceLock::new();
        THEME.get_or_init(hyscribe_render::theme::twentytwentyfive)
    }
    fn nonce(&self, action: &str) -> String {
        format!("<{action}>")
    }
    fn admin_color(&self) -> Option<Vec<u8>> {
        self.color.map(<[u8]>::to_vec)
    }
    fn preferences(&self) -> Option<Vec<u8>> {
        self.preferences.map(<[u8]>::to_vec)
    }
    fn login_url(&self) -> String {
        format!("{}/hs-login", self.site)
    }
    fn template(&self) -> String {
        "a b".into()
    }
    fn stylesheet(&self) -> String {
        "a b".into()
    }
    fn font_faces(&self, _: bool) -> Vec<u8> {
        Vec::new()
    }
    fn installed_themes(&self) -> Vec<crate::appearance::InstalledTheme> {
        Vec::new()
    }
    fn extension_modules(&self) -> (Vec<PageModule>, Vec<String>) {
        let module = |id: &str, src: &str, version: Option<&str>, fetchpriority: &str| PageModule {
            id: id.into(),
            src: src.into(),
            version: version.map(Into::into),
            fetchpriority: fetchpriority.into(),
            dependencies: Vec::new(),
            data: None,
        };
        match self.modules {
            true => (
                vec![
                    module(
                        "ext/admin",
                        "/wp-content/plugins/x/admin.js",
                        Some("1.0"),
                        "high",
                    ),
                    module(
                        "ext/bare",
                        "/wp-content/plugins/x/bare.js",
                        Some(""),
                        "auto",
                    ),
                    module("ext/alias", "", None, "auto"),
                ],
                ["ext/admin", "ext/bare", "ext/alias"]
                    .map(String::from)
                    .to_vec(),
            ),
            false => (Vec::new(), Vec::new()),
        }
    }
}

fn site() -> Fake {
    Fake {
        home: "https://example.test",
        site: "https://example.test/wp",
        ..Fake::default()
    }
}

fn page<'a>(help: &'a [HelpTab<'a>], sidebar: &'a str, typenow: &'a str) -> Page<'a> {
    Page {
        screen: Screen {
            pagenow: "tools.php",
            typenow,
            taxonomy: "",
            parent_file: None,
            submenu_file: None,
            plugin_page: None,
        },
        id: "x'y",
        title: "Tools",
        help,
        sidebar,
        screen_options: "",
        styles: &[],
        scripts: &[],
        late_scripts: &[],
        script_data: &[],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content: "",
        canonical: "https://example.test/wp/hs-admin/tools",
        origin: "https://example.test",
        view: None,
    }
}

fn render(site: &Fake, page: &Page) -> String {
    admin_page(site, page, &Browser::default()).unwrap()
}

/// A site with no extension theme gives the block editor no styles of one.
#[test]
fn no_extension_theme_adds_no_editor_styles() {
    assert!(site().extension_editor_styles().is_empty());
}

#[test]
fn a_scheme_without_a_stylesheet() {
    let site = Fake {
        color: Some(b"fresh"),
        ..site()
    };
    let html = render(&site, &page(&[], "", ""));
    assert!(!html.contains("id='colors-css'"));
    assert!(html.contains("\"base\":\"#c3c4c7\",\"focus\":\"#72aee6\""));
    assert!(html.contains(" admin-color-fresh "));
}

/// No scheme, WordPress's `modern` or an unknown one shows HyScribe's own (ADR 0008).
#[test]
fn hyscribe_is_the_default() {
    for color in [None, Some(&b"modern"[..]), Some(b"teal")] {
        let site = Fake { color, ..site() };
        let html = render(&site, &page(&[], "", ""));
        assert!(html.contains("/wp/hs-admin/css/colors/hyscribe/colors.min.css?ver="));
        assert!(html.contains("\"base\":\"#f1f2f3\""));
        assert!(html.contains(" admin-color-hyscribe "), "{color:?}");
    }
}

#[test]
fn the_title_the_head_script_and_the_body() {
    let html = render(&site(), &page(&[], "", "page"));
    assert!(html.contains("<title>Tools &#8212; HyScribe</title>"));
    assert!(html.contains(
        "\"ajaxurl\":\"/wp/hs-admin/admin-ajax\",\"pagenow\":\"x'y\",\"typenow\":\"page\""
    ));
    assert!(html.contains("<script>\nfunction addLoadEvent( func ) {"));
    assert!(html.contains("<script>\nObject.assign( window, {"));
    assert!(html.contains("<link rel=\"expect\" href=\"#wpcontent\" blocking=\"render\""));
    assert!(html.contains("<script>\ndocument.body.className = document.body.className.replace( 'no-js', 'js' );\n</script>"));
    assert!(html.contains(
        "<script>\nif ( typeof wpOnload === 'function' ) {\n\twpOnload();\n}\n</script>\n</body>"
    ));
    assert!(html.contains("tools-php auto-fold admin-bar post-type-page branch-"));
    assert!(html.contains(" wp-theme-ab\">"));
    assert!(html.contains("\"url\":\"/wp/\",\"uid\":\"7\""));
    assert!(html.contains("\"secure\":\"1\""));
    assert!(html.contains("var userId = 7;"));
    assert!(html.contains("var serverData = \"\";\n\t\t\t\tvar userId = \"7\";"));
}

fn list(args: &[&str]) -> Value {
    let args = args.iter().zip(0..);
    let args = args.map(|(arg, n)| (Key::Int(n), Value::String(arg.as_bytes().to_vec())));
    Value::Array(args.collect())
}

/// `removable_query_args` filters what the canonical URL leaves out; with
/// nothing to leave out the head has none, and an answer that is no list
/// changes nothing. The media grid leaves `error` alone, whatever a callback
/// at 10 answered.
#[test]
fn the_removable_arguments_go_through_their_filter() {
    let url = b"https://example.test/wp/hs-admin/edit?message=1&ext_note=2&kept=3";
    let ran = |answer: Option<Value>, grid: bool| {
        let answers: Vec<_> = answer
            .map(|answer| ("removable_query_args", answer))
            .into_iter()
            .collect();
        let extras = Extras {
            grid,
            ..Extras::default()
        };
        let run = || {
            let page = page(&[], "", "");
            let html = admin_page_with(&site(), &page, &Browser::default(), &extras).unwrap();
            let clean = String::from_utf8(without_removable(url)).unwrap();
            let args = removable_query_args(grid);
            (clean, html.contains("wp-admin-canonical"), args)
        };
        hyscribe_testkit::hooks::recorded(&answers, run)
    };
    let edit = "https://example.test/wp/hs-admin/edit";
    let ((clean, printed, args), fired) = ran(None, false);
    assert_eq!(clean, format!("{edit}?ext_note=2&kept=3"));
    assert!(printed);
    assert_eq!(args, REMOVABLE);
    let given = fired
        .iter()
        .find(|(hook, ..)| hook == "removable_query_args");
    let core: Vec<&str> = REMOVABLE
        .map(|arg| std::str::from_utf8(arg).unwrap())
        .to_vec();
    assert_eq!(given.unwrap().1, list(&core));
    let ((clean, printed, _), _) = ran(Some(list(&["ext_note", "message"])), false);
    assert_eq!((clean, printed), (format!("{edit}?kept=3"), true));
    let ((clean, printed, args), _) = ran(Some(list(&[])), false);
    assert_eq!(clean.as_bytes(), url);
    assert!(!printed && args.is_empty());
    let ((clean, ..), _) = ran(Some(Value::Null), false);
    assert_eq!(clean, format!("{edit}?ext_note=2&kept=3"));
    let ((_, printed, args), _) = ran(Some(list(&[])), true);
    assert!(printed);
    assert_eq!(args, [b"error"]);
}

/// `admin_footer_text` gets the thanks as hs-admin's look words them.
#[test]
fn the_footer_text_goes_through_its_filter() {
    let answers = [(
        "admin_footer_text",
        Value::String(b"<b>Thanks</b>".to_vec()),
    )];
    let (html, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || render(&site(), &page(&[], "", "")));
    assert!(html.contains("\"alignleft\">\n\t\t<b>Thanks</b>\t</p>"));
    let thanks = format!(
        "<span id=\"footer-thankyou\">Thank you for creating with HyScribe. HyScribe is developed and supported by <a href=\"https://hyscaler.com\">HyScaler</a>. Need help porting your site or plugins? <a href=\"{}\">Contact us</a>.</span>",
        porting_mailto("https://example.test/", env!("CARGO_PKG_VERSION"))
    );
    assert!(thanks.contains("subject=Porting%20help%20for%20example.test&amp;body="));
    let thanks = Value::String(thanks.into_bytes());
    let given = fired.iter().find(|(hook, ..)| hook == "admin_footer_text");
    assert_eq!(
        given.map(|(_, value, args)| (value, args.len())),
        Some((&thanks, 0))
    );
}

/// `admin_body_class` starts from nothing and what it answers comes before
/// the screen's own classes, printed through `esc_attr()`.
#[test]
fn the_body_class_goes_through_its_filter() {
    let body = |html: &str| {
        let at = html.find("<body class=\"").unwrap() + 13;
        let rest = html.get(at..).unwrap();
        rest.get(..rest.find('"').unwrap()).unwrap().to_string()
    };
    let plain = body(&render(&site(), &page(&[], "", "")));
    let answers = [(
        "admin_body_class",
        Value::String(b"woocommerce-admin <b>x</b>".to_vec()),
    )];
    let (html, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || render(&site(), &page(&[], "", "")));
    let shown = body(&html);
    assert_eq!(
        shown,
        plain.replacen(
            "wp-admin wp-core-ui no-js ",
            "wp-admin wp-core-ui no-js woocommerce-admin &lt;b&gt;x&lt;/b&gt; ",
            1
        )
    );
    let given = fired.iter().find(|(hook, ..)| hook == "admin_body_class");
    assert_eq!(
        given.map(|(_, value, args)| (value, args.len())),
        Some((&Value::String(Vec::new()), 0))
    );
}

/// The hooks `admin-header.php` and `admin-footer.php` fire for the screen's
/// `$hook_suffix`, in PHP's order, each printing where it is fired: a core
/// screen's suffix is its file.
#[test]
fn the_screens_own_hooks_fire_in_php_s_order() {
    let prints = [
        ("admin_print_styles-tools.php", "<!--S-->"),
        ("admin_print_scripts-tools.php", "<!--P-->"),
        ("admin_head-tools.php", "<!--H-->"),
        ("admin_head", "<!--h-->"),
        ("admin_footer", "<!--f-->"),
        ("admin_print_footer_scripts-tools.php", "<!--F-->"),
        ("admin_footer-tools.php", "<!--O-->"),
    ];
    let (html, fired) = hyscribe_testkit::hooks::recorded_printing(&[], &prints, || {
        render(&site(), &page(&[], "", ""))
    });
    let at = |mark: &str| html.find(mark).unwrap_or_else(|| panic!("{mark}"));
    let marks = ["<!--S-->", "<!--P-->", "<!--H-->", "<!--h-->"].map(at);
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]), "{marks:?}");
    let marks = ["<!--f-->", "<!--F-->", "<!--O-->"].map(at);
    assert!(marks.windows(2).all(|pair| pair[0] < pair[1]), "{marks:?}");
    assert!(at("<!--O-->") < at("<!-- wpwrap -->"));
    let names: Vec<&str> = fired
        .iter()
        .map(|(hook, ..)| hook.as_str())
        .filter(|hook| hook.starts_with("admin_") && !hook.ends_with("_text"))
        .collect();
    assert_eq!(
        names,
        [
            "admin_enqueue_scripts",
            "admin_print_styles-tools.php",
            "admin_print_scripts-tools.php",
            "admin_head-tools.php",
            "admin_head",
            "admin_body_class",
            "admin_notices",
            "admin_footer",
            "admin_print_footer_scripts-tools.php",
            "admin_footer-tools.php",
        ]
    );
    // PHP hands the suffixed hooks nothing.
    let given = |name: &str| fired.iter().find(|(hook, ..)| hook == name).unwrap();
    for name in ["admin_head-tools.php", "admin_footer-tools.php"] {
        assert!(given(name).2.is_empty(), "{name}");
    }
}

/// The block editors fire `enqueue_block_editor_assets`, then
/// `enqueue_block_assets`, before `admin_enqueue_scripts`; no other screen
/// does.
#[test]
fn the_block_editors_fire_their_assets_action_first() {
    let order = |fired: &[(String, Value, Vec<Value>)]| {
        fired
            .iter()
            .filter(|(hook, ..)| {
                hook.starts_with("enqueue_block_") || hook == "admin_enqueue_scripts"
            })
            .map(|(hook, ..)| hook.clone())
            .collect::<Vec<_>>()
    };
    let plain_site = site();
    let (_, plain) =
        hyscribe_testkit::hooks::recorded(&[], || render(&plain_site, &page(&[], "", "")));
    assert_eq!(order(&plain), ["admin_enqueue_scripts"]);
    assert_eq!(plain_site.block_types.get(), 0);
    assert!(plain_site.block_assets.borrow().is_empty());
    let editor = Extras {
        block_editor: true,
        ..Extras::default()
    };
    let editor_site = site();
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        admin_page_with(
            &editor_site,
            &page(&[], "", ""),
            &Browser::default(),
            &editor,
        )
    });
    assert_eq!(
        order(&fired),
        [
            "enqueue_block_editor_assets",
            "enqueue_block_assets",
            "admin_enqueue_scripts"
        ]
    );
    assert_eq!(editor_site.block_types.get(), 1);
    assert_eq!(*editor_site.block_assets.borrow(), [true, false]);
    assert!(editor_site.canvas_assets(&mut Assets::new()).is_empty());
    let given = fired
        .iter()
        .find(|(hook, ..)| hook == "enqueue_block_editor_assets");
    assert!(given.is_some_and(|(_, _, args)| args.is_empty()));
}

/// An extension's page is `$page_hook`, as `get_plugin_page_hookname()` makes it.
#[test]
fn an_extension_page_fires_its_page_hook_suffix() {
    let mut extension = page(&[], "", "");
    extension.screen.pagenow = "admin.php";
    extension.screen.plugin_page = Some("my-page");
    extension.id = "toplevel_page_my-page";
    let with_page = Fake {
        extension_page: true,
        ..site()
    };
    let prints = [("admin_head-toplevel_page_my-page", "<!--H-->")];
    let (html, fired) =
        hyscribe_testkit::hooks::recorded_printing(&[], &prints, || render(&with_page, &extension));
    assert!(html.contains("<!--H-->"));
    for name in [
        "admin_print_styles-toplevel_page_my-page",
        "admin_print_scripts-toplevel_page_my-page",
        "admin_print_footer_scripts-toplevel_page_my-page",
        "admin_footer-toplevel_page_my-page",
    ] {
        assert!(fired.iter().any(|(hook, ..)| hook == name), "{name}");
    }
    assert!(!fired.iter().any(|(hook, ..)| hook.ends_with("tools.php")));
}

/// `get_user_setting()`'s `mfold` folds the menu and a truthy `unfold` stops
/// it folding by itself; the cookie wins over the stored settings.
#[test]
fn the_menu_folds_as_the_user_set_it() {
    for (cookie, classes) in [
        (None, "tools-php folded auto-fold admin-bar "),
        (Some("mfold=o&unfold=1"), "tools-php admin-bar "),
        (Some("unfold=0"), "tools-php auto-fold admin-bar "),
    ] {
        let site = Fake {
            settings: cookie,
            stored: Some(b"mfold=f"),
            ..site()
        };
        assert!(
            render(&site, &page(&[], "", "")).contains(classes),
            "{cookie:?}"
        );
    }
}

#[test]
fn stored_preferences() {
    for (stored, data) in [
        (&b"a:1:{s:1:\"a\";s:2:\"<b\";}"[..], "{\"a\":\"\\u003Cb\"}"),
        (b"plain", "\"plain\""),
        (b"a:2:{}", "false"),
    ] {
        let site = Fake {
            preferences: Some(stored),
            ..site()
        };
        let html = render(&site, &page(&[], "", ""));
        assert!(
            html.contains(&format!("var serverData = {data};")),
            "{data}"
        );
    }
}

#[test]
fn another_home_host_and_origin() {
    let other = Fake {
        home: "https://Other.test:8080",
        ..site()
    };
    let html = render(
        &other,
        &Page {
            origin: "http://example.test",
            view: None,
            ..page(&[], "", "")
        },
    );
    assert!(html.contains("request = (function(){ var xhr"));
    assert!(html.contains("<div id=\"wp-auth-check-wrap\" class=\"hidden fallback\">"));
    assert!(!html.contains("wp-auth-check-form"));
    assert!(html.contains("</span></button>\n\t\t<div class=\"wp-auth-fallback\">"));
    let same = render(&site(), &page(&[], "", ""));
    assert!(same.contains("request = true;"));
    assert!(same.contains(
        "data-src=\"https://example.test/wp/hs-login?interim-login=1&#038;wp_lang=en_US\""
    ));
}

#[test]
fn help_tabs_and_their_sidebar() {
    let tabs = [
        HelpTab {
            id: "a\"",
            title: "<A>",
            content: "<p>a</p>",
        },
        HelpTab {
            id: "b",
            title: "B",
            content: "<p>b</p>",
        },
    ];
    let html = render(&site(), &page(&tabs, "", ""));
    assert!(html.contains("class=\"hidden no-sidebar\""));
    assert!(html.contains("<li id=\"tab-link-a&quot;\" class=\"active\">"));
    assert!(html.contains("<li id=\"tab-link-b\">"));
    assert!(html.contains("\t&lt;A&gt;\t"));
    assert!(html.contains("<div id=\"tab-panel-b\" class=\"help-tab-content\">"));
    assert!(!html.contains("contextual-help-sidebar"));
    assert!(html.contains("id=\"contextual-help-link\""));
    let bare = render(&site(), &page(&[], "", ""));
    assert!(!bare.contains("screen-meta-links"));
    assert!(bare.contains(
        "\t\t\t</div>\n\t\t\t\t</div>\n\t\t\n<div class=\"clear\"></div></div><!-- wpbody-content -->"
    ));
}

#[test]
fn a_denied_screen_has_no_page() {
    let page = page(&[], "", "");
    assert!(admin_page(&Role("subscriber"), &page, &Browser::default()).is_none());
}

#[test]
fn page_classes_and_escapes() {
    assert_eq!(admin_page_class("a.b..c/d_e-f"), "a-b-c-d_e-f");
    assert_eq!(
        esc_js("a'b\"c\\\\d\\e\r\nf<\\"),
        "a\\'b&quot;c\\\\de\\nf&lt;"
    );
    assert_eq!(
        esc_js("&#x27;&#X27;&#39;&#27;&#x39;&#X0027;x\\0\0y"),
        "\\'\\'\\'&amp;#27;&#x39;\\'x\\0\\0y"
    );
}

#[test]
fn versions_as_classes() {
    let classes = |v| version_classes(v);
    assert_eq!(classes("7.1.3"), ("7-1".into(), "7-1-3".into()));
    assert_eq!(classes("7.0.2-RC1"), ("7".into(), "7-0-2".into()));
    assert_eq!(classes("8"), ("8".into(), "8".into()));
    assert_eq!(classes("10.2.3"), ("10-2".into(), "10-2-3".into()));
}

#[test]
fn phones_and_ipv6_hosts() {
    let phone = Browser {
        user_agent: b"Android",
        mobile_hint: None,
        isolated: false,
    };
    let html = admin_page(&site(), &page(&[], "", ""), &phone).unwrap();
    assert!(html.contains(" locale-en-us mobile no-customize-support "));
    assert!(html.contains("class=\"nojq nojs mobile\""));
    let ipv6 = Fake {
        home: "http://[::2]",
        site: "http://[::1]",
        ..site()
    };
    assert!(render(&ipv6, &page(&[], "", "")).contains("request = (function(){"));
}

/// Screen options without help tabs get their link alone.
#[test]
fn screen_options_without_help() {
    let page = Page {
        screen_options: "<div id=\"screen-options-wrap\"></div>",
        ..page(&[], "", "")
    };
    let html = render(&site(), &page);
    assert!(html.contains("id=\"show-settings-link\""));
    assert!(!html.contains("id=\"contextual-help-link\""));
}

/// Chromium's version is the digits after the first `Chrome/` with any,
/// cast as PHP casts them.
#[test]
fn chromium_versions_are_php_s() {
    let version = |agent: &str| chromium_version(agent.as_bytes());
    assert_eq!(
        version("Mozilla/5.0 Chrome/137.0.0.0 Safari/537.36"),
        Some(137)
    );
    assert_eq!(version("Chrome/x Chrome/140.1"), Some(140));
    assert_eq!(version("Chrome/ Chrome/"), None);
    assert_eq!(version("Chrome/"), None);
    assert_eq!(version("Chromium/137"), None);
    assert_eq!(version(""), None);
    assert_eq!(version("Chrome/007"), Some(7));
    assert_eq!(version("Chrome/99999999999999999999999"), Some(i64::MAX));
}

/// A host of `localhost` or under it is a secure context, whatever its
/// port or case; a name only containing it is not.
#[test]
fn localhost_is_a_secure_context() {
    assert!(localhost("http://localhost:8081"));
    assert!(localhost("http://LOCALHOST"));
    assert!(localhost("http://site.localhost:80"));
    assert!(localhost("http://:localhost"));
    assert!(!localhost("http://localhost.example.test"));
    assert!(!localhost("http://127.0.0.1:8081"));
    assert!(!localhost("http://"));
}

/// `wp_prefetch_admin_assets()` on the Dashboard and the post lists fetches
/// the block editor's styles for whoever may edit that post type, and only
/// there.
#[test]
fn the_editor_is_prefetched_from_its_entrances() {
    let screen = |site: &Fake, pagenow: &'static str, typenow: &'static str| {
        let mut page = page(&[], "", typenow);
        page.screen.pagenow = pagenow;
        render(site, &page)
    };
    let admin = site();
    for (pagenow, typenow) in [("index.php", ""), ("edit.php", ""), ("edit.php", "post")] {
        let html = screen(&admin, pagenow, typenow);
        assert!(
            html.contains("<link rel='prefetch' href='https://example.test/wp/wp-includes/css/dist/edit-post/style.min.css"),
            "{pagenow} {typenow}"
        );
        assert!(html.contains("//# sourceURL=wp_prefetch_admin_assets"));
    }
    assert!(screen(&admin, "edit.php", "page").contains("rel='prefetch'"));
    // Other screens, and post types with no editor entrance here, none.
    assert!(!screen(&admin, "tools.php", "").contains("rel='prefetch'"));
    assert!(!screen(&admin, "edit.php", "product").contains("rel='prefetch'"));
    // A site with no extensions has no such types.
    assert_eq!(Role("administrator").own_editor("ext_ticket"), None);
    // An extension's type with a block editor, for who holds its capability.
    let own = screen(&admin, "edit.php", "ext_ticket");
    assert!(own.contains("rel='prefetch'"));
    assert!(!screen(&admin, "edit.php", "ext_note").contains("rel='prefetch'"));
    let contributor = Fake {
        role: "contributor",
        ..site()
    };
    assert!(!screen(&contributor, "edit.php", "ext_ticket").contains("rel='prefetch'"));
    // A subscriber cannot edit posts, nor a contributor pages.
    let subscriber = Fake {
        role: "subscriber",
        ..site()
    };
    assert!(!screen(&subscriber, "index.php", "").contains("rel='prefetch'"));
    let contributor = Fake {
        role: "contributor",
        ..site()
    };
    assert!(screen(&contributor, "edit.php", "post").contains("rel='prefetch'"));
    assert!(!screen(&contributor, "edit.php", "page").contains("rel='prefetch'"));
}

/// `wp_is_meta_box_reordering_enabled()`: on unless the option says
/// `disabled`, which every screen's body class shows.
#[test]
fn meta_box_reordering_is_on_unless_disabled() {
    let off = Fake {
        stored: Some(b"disabled"),
        ..site()
    };
    assert!(!meta_box_reordering(&off));
    assert!(
        render(&off, &page(&[], "", "")).contains(" svg meta-box-reordering-disabled wp-theme-")
    );
    for stored in [None, Some(&b"enabled"[..])] {
        let on = Fake { stored, ..site() };
        assert!(meta_box_reordering(&on));
        assert!(!render(&on, &page(&[], "", "")).contains("meta-box-reordering-disabled"));
    }
}

/// `wp_admin_notice()` lists each class once, even one given twice or one the
/// notice has already.
#[test]
fn a_class_is_listed_once() {
    assert_eq!(
        admin_notice("m", "", "notice  updated updated", false),
        "<div class=\"notice updated\">m</div>"
    );
}

/// The script modules an extension registered and enqueued are printed in
/// the footer beside the screen's own, with the version and priority they
/// were registered with, and one with no file has no tag.
#[test]
fn an_extension_s_script_modules_print_in_the_footer() {
    let with = Fake {
        modules: true,
        ..site()
    };
    let html = render(&with, &page(&[], "", ""));
    assert!(
        html.contains(
            r#"id="ext/admin-js-module" src="https://example.test/wp/wp-content/plugins/x/admin.js?ver=1.0""#
        ),
        "{html}"
    );
    assert!(html.contains(r#"fetchpriority="high""#), "{html}");
    assert!(
        html.contains(
            r#"id="ext/bare-js-module" src="https://example.test/wp/wp-content/plugins/x/bare.js""#
        ),
        "{html}"
    );
    assert!(!html.contains("ext/alias-js-module"), "{html}");
    let without = render(&site(), &page(&[], "", ""));
    assert!(!without.contains("ext/admin"));
}

/// The sites a screen's scripts and styles come from are hinted before its
/// styles, as core's `admin_print_styles` callback of priority 1 does; a
/// screen of local ones has no hint.
#[test]
fn the_sites_of_a_screen_s_assets_are_hinted_before_its_styles() {
    let queue = |assets: &mut Assets| {
        assets.register_style("far", "https://css.test/a.css", "1");
        assets.enqueue_style("far");
        assets.register_script("far", "https://js.test/a.js", &[], "1");
        assets.enqueue_script("far");
    };
    let extras = Extras {
        assets: Some(&queue),
        ..Extras::default()
    };
    let help = page(&[], "", "");
    let html = admin_page_with(&site(), &help, &Browser::default(), &extras).unwrap();
    let hints = "<link rel='dns-prefetch' href='//js.test' />\n\
                 <link rel='dns-prefetch' href='//css.test' />\n";
    let (before, after) = html.split_once(hints).unwrap();
    assert!(!before.contains("rel='stylesheet'"), "{before}");
    assert!(after.contains("https://css.test/a.css?ver=1"));
    assert!(!render(&site(), &help).contains("dns-prefetch"));
}

/// A module the screen's file enqueued, which an extension enqueued too, is
/// queued once, so it prints once.
#[test]
fn a_module_queued_by_the_screen_and_an_extension_prints_once() {
    let with = Fake {
        modules: true,
        ..site()
    };
    let queued = [String::from("ext/admin")];
    let extras = Extras {
        modules: &queued,
        ..Extras::default()
    };
    let html = admin_page_with(&with, &page(&[], "", ""), &Browser::default(), &extras).unwrap();
    assert_eq!(
        html.matches(r#"id="ext/admin-js-module""#).count(),
        1,
        "{html}"
    );
    assert!(html.contains(r#"id="ext/bare-js-module""#), "{html}");
}

/// An extension's `wp_enqueue_media()` adds its templates, unless the screen
/// enqueued the media library first, as the library's grid does.
#[test]
fn the_first_media_enqueue_wins() {
    let site = Fake {
        media: "<script id=\"tmpl-extension-media\"></script>".into(),
        ..site()
    };
    let html = render(&site, &page(&[], "", ""));
    assert!(html.contains("tmpl-extension-media"));
    let data = [("media-views", String::from("var _wpMediaViewsL10n = {};"))];
    let own = Page {
        script_data: &data,
        ..page(&[], "", "")
    };
    let html = render(&site, &own);
    assert!(!html.contains("tmpl-extension-media"));
    // Asked by a page's own callback, after the head.
    let late = self::site();
    let callback = || {
        late.media.set("<script id=\"tmpl-late\"></script>");
        ("<p>Mine</p>".to_string(), false)
    };
    let extras = Extras {
        callback: Some(&callback),
        ..Extras::default()
    };
    let page = page(&[], "", "");
    let html = admin_page_with(&late, &page, &Browser::default(), &extras).unwrap();
    assert_eq!(
        html.split_once("<p>Mine</p>")
            .unwrap()
            .1
            .matches("tmpl-late")
            .count(),
        1
    );
}

#[test]
fn a_site_without_extensions_has_no_block_styles_of_theirs() {
    assert_eq!(site().extension_block_styles(), (false, Vec::new()));
}

/// `in_admin_header` prints between the toolbar and the body's wrapper, and
/// is handed nothing.
#[test]
fn the_header_prints_after_the_toolbar() {
    let prints = [("in_admin_header", "<!--header-->")];
    let (html, fired) = hyscribe_testkit::hooks::recorded_printing(&[], &prints, || {
        render(&site(), &page(&[], "", ""))
    });
    let at = |mark: &str| html.find(mark).unwrap_or_else(|| panic!("{mark}"));
    assert!(at("<div id=\"wpcontent\">") < at("<!--header-->"));
    assert!(at("<!--header-->") < at("<div id=\"wpbody\" role=\"main\">"));
    assert!(html.contains("<div id=\"wpadminbar\""));
    let given: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "in_admin_header")
        .collect();
    assert_eq!(
        given,
        [&("in_admin_header".to_string(), Value::Null, Vec::new())]
    );
}
