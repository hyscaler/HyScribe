// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::admin_bar::Browser;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

const GOLDEN: &str = include_str!("../../tests/golden/widgets.tsv");
const OPTIONS: &str = include_str!("../../../../reference/widgets/options.tsv");
/// The browser `reference/widgets/golden.sh` asks with in `w84rich`.
const CHROME: Browser = Browser {
    user_agent: b"Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36",
    mobile_hint: None,
    isolated: false,
};

/// The option `name` of `reference/widgets/options.tsv` for `variant`,
/// `w84rich` having `w84all`'s and `w84access` `w84tt1`'s, or of a `w84x` variant of the tests' own;
/// `Some(None)` for an option the variant has not.
pub(crate) fn option(variant: &str, name: &str) -> Option<Option<Vec<u8>>> {
    const SCALAR: &[u8] = b"a:2:{i:2;s:1:\"x\";s:12:\"_multiwidget\";i:1;}";
    let own: &[u8] = match (variant, name) {
        ("w84xnone", "sidebars_widgets") => return Some(None),
        ("w84xnameless", "sidebars_widgets") => {
            b"a:4:{s:19:\"wp_inactive_widgets\";a:0:{}s:9:\"sidebar-1\";a:0:{}s:5:\"w84-n\";a:0:{}s:13:\"array_version\";i:3;}"
        }
        ("w84xplaced", "sidebars_widgets") => {
            b"a:3:{s:19:\"wp_inactive_widgets\";a:0:{}s:9:\"sidebar-1\";a:1:{i:0;s:6:\"text-2\";}s:13:\"array_version\";i:3;}"
        }
        ("w84xinactive", "sidebars_widgets") => {
            b"a:3:{s:19:\"wp_inactive_widgets\";a:1:{i:0;s:6:\"text-2\";}s:9:\"sidebar-1\";a:0:{}s:13:\"array_version\";i:3;}"
        }
        ("w84xplaced" | "w84xinactive" | "w84xscalar", "widget_text") => SCALAR,
        ("w84xmods", "theme_mods_twentytwentyone") => b"a:1:{s:16:\"sidebars_widgets\";a:0:{}}",
        ("w84xmodsplain", "theme_mods_twentytwentyone") => b"a:1:{s:16:\"sidebars_widgets\";s:0:\"\";}",
        ("w84xlist", "sidebars_widgets") => {
            b"a:2:{s:9:\"sidebar-1\";s:1:\"x\";s:13:\"array_version\";i:3;}"
        }
        ("w84xstring", "sidebars_widgets") => b"s:1:\"x\";",
        ("w84xown", "widget_my-pages") => {
            b"a:3:{i:7;a:0:{}s:1:\"x\";a:0:{}s:12:\"_multiwidget\";i:1;}"
        }
        ("w84xownold", "widget_my-pages") => b"a:1:{i:7;a:0:{}}",
        ("w84xold", "widget_text") => b"a:1:{i:2;a:0:{}}",
        ("w84xcontent", "widget_text") => {
            b"a:2:{i:2;a:3:{s:4:\"text\";s:15:\"<p>x</TEXTAREA>\";s:6:\"filter\";s:7:\"content\";s:6:\"visual\";N;}s:12:\"_multiwidget\";i:1;}"
        }
        _ => b"",
    };
    if !own.is_empty() {
        return Some(Some(own.to_vec()));
    }
    let variant = match variant {
        "w84rich" => "w84all",
        "w84access" => "w84tt1",
        variant => variant,
    };
    OPTIONS.lines().find_map(|line| {
        let f: Vec<&str> = line.split('\t').collect();
        (f[0] == variant && f[1] == name).then(|| Some(unhex(f[2])))
    })
}

/// The user options of `w84access` and the `w84x` variants.
pub(crate) fn user_option(variant: &str, name: &str) -> Option<&'static [u8]> {
    match (variant, name) {
        ("w84access", "user-settings") => Some(b"widgets_access=on"),
        ("w84xcode", "syntax_highlighting") => Some(b"false"),
        ("w84xpointers", "dismissed_wp_pointers") => {
            Some(b"wp496_privacy,text_widget_custom_html,text_widget_paste_html")
        }
        _ => None,
    }
}

/// The classic menus `reference/widgets/variants.php` gives `variant`.
pub(crate) fn nav_menus(variant: &str) -> Vec<hyscribe_model::Term> {
    if !["w84all", "w84rich"].contains(&variant) {
        return Vec::new();
    }
    let menu = |id: u64, name: &str| hyscribe_model::Term {
        id,
        name: name.as_bytes().to_vec(),
        ..hyscribe_model::Term::default()
    };
    vec![menu(7, "Main <b>&</b>"), menu(8, "Footer")]
}

/// A sidebar `register_sidebar()` makes of `args`, the `number`th.
fn sidebar(args: &[(&str, &str)], number: usize) -> Sidebar {
    let args = args
        .iter()
        .map(|(key, value)| {
            (
                Key::String(key.as_bytes().to_vec()),
                Value::String(value.as_bytes().to_vec()),
            )
        })
        .collect();
    Sidebar::registered(&Value::Array(args), number).unwrap()
}

impl WidgetsSite for Role {
    /// Twenty Twenty-One's footer in the `w84` variants, with the
    /// sidebars `reference/widgets/variants.php` adds.
    fn sidebars(&self) -> Vec<Sidebar> {
        if self.menus().is_some_and(|menus| menus.sidebar()) {
            return vec![sidebar(&[("name", "Side"), ("id", "side")], 1)];
        }
        if !self.variant().starts_with("w84") {
            return Vec::new();
        }
        let footer = [
            ("name", "Footer"),
            ("id", "sidebar-1"),
            ("description", "Add widgets here to appear in your footer."),
        ];
        let mut sidebars = vec![sidebar(&footer, 1)];
        match self.variant() {
            "w84three" => {
                let header = [
                    ("name", "Header <b>&</b> \"top\""),
                    ("id", "w84-a"),
                    ("description", "Shown <em>above</em> & <script>x</script>"),
                ];
                sidebars.push(sidebar(&header, 2));
                sidebars.push(sidebar(
                    &[("name", "Below"), ("id", "w84-b"), ("class", "extra \"x\"")],
                    3,
                ));
            }
            "w84new" => sidebars.push(sidebar(&[("id", "w84-new")], 2)),
            "w84xnameless" => sidebars.push(sidebar(&[("id", "w84-n"), ("name", "")], 2)),
            _ => {}
        }
        sidebars
    }
    fn supports(&self, feature: &str) -> bool {
        if let Some(menus) = self.menus() {
            return match feature {
                "menus" => !menus.registered().is_empty(),
                "widgets" => menus.sidebar(),
                "post-formats" => !crate::posts::PostsSite::post_formats(self).is_empty(),
                _ => false,
            };
        }
        if self.variant().starts_with("e5pk") {
            return crate::page::PageSite::active_theme(self)
                .support(feature)
                .is_some();
        }
        // The variants of `reference/customize-links/golden.sh`.
        let headed = ["lnblockhead", "lnhead", "lnoptions"].contains(&self.variant());
        let classic = self.variant().starts_with("w84")
            || ["lnclassic", "lnhead", "lnoptions"].contains(&self.variant());
        match feature {
            "customize-selective-refresh-widgets" => self.variant() == "w84xrefresh",
            "custom-background" => classic || headed,
            "custom-header" => headed,
            "widgets" => classic,
            "widgets-block-editor" => !classic || self.variant() == "w84block",
            _ => false,
        }
    }
    /// What the view of `w84xretrieved` stored: a widget moved from the
    /// sidebar the theme registers no more.
    fn retrieved(&self) -> Option<Vec<(Key, Value)>> {
        let list = |id: &str| {
            let id = Value::String(id.as_bytes().to_vec());
            Value::Array(vec![(Key::Int(0), id)])
        };
        (self.variant() == "w84xretrieved").then(|| {
            vec![
                (Key::String(INACTIVE.to_vec()), list("block-2")),
                (Key::String(b"sidebar-1".to_vec()), list("block-3")),
            ]
        })
    }
}

/// Our answer for `query` as `role` from `browser`.
fn answer(role: &Role, query: &str, browser: &Browser) -> Option<Answer> {
    let path = format!("/hs-admin/widgets{query}");
    let url = format!("{SITE}{path}");
    let canonical = hyscribe_phpser::remove_query_arg(&[b"message", b"error"], url.as_bytes());
    let canonical = String::from_utf8(canonical).unwrap();
    widgets(
        role,
        query.trim_start_matches('?'),
        &request(&canonical, &path, browser),
    )
}

/// The link to the Customizer needs `customize`, which an extension may deny
/// to a user who reaches the screen.
#[test]
fn the_live_preview_needs_the_capability() {
    let url = format!("{SITE}/hs-admin/widgets");
    let request = request(&url, "/hs-admin/widgets", &BROWSER);
    let link = |role| crate::page::live_preview(&Role(role), &request, "panel%5D=widgets");
    assert_eq!(link("editor"), "");
    assert!(link("administrator").contains("customize"));
}

/// Every page of `reference/widgets/golden.sh` as PHP answers it.
#[test]
fn the_widgets_screen_is_php_s() {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in GOLDEN.lines().filter(|line| line.starts_with("page\t")) {
        count += 1;
        let f: Vec<&str> = line.split('\t').collect();
        let (variant, query, role, status) = (f[1], f[2], f[3], f[4]);
        let name: &'static str = Box::leak(format!("{variant}:{role}").into_boxed_str());
        let role = Role(name);
        let browser = if variant == "w84rich" {
            &CHROME
        } else {
            &BROWSER
        };
        // A nonce in the page's address is printed as a query string takes it.
        let sent = "%nonce:widgets-access%";
        let php = String::from_utf8(unhex(f[5])).unwrap();
        let php = php.replace(sent, "0123456789");
        let ours = match answer(&role, &query.replace(sent, "0123456789"), browser) {
            Some(Answer::Page(page)) => Some(Answer::Page(page.replace(sent, "0123456789"))),
            ours => ours,
        };
        let failure = match (status, ours) {
            ("200", Some(Answer::Page(ours))) if ours == hs_admin_page(&php) => continue,
            ("200", Some(Answer::Page(ours))) => first_difference(&hs_admin_page(&php), &ours),
            ("403" | "500", Some(Answer::Denied(message) | Answer::Died(message)))
                if php.contains(message) =>
            {
                continue;
            }
            _ => "not the recorded answer".into(),
        };
        failures.push(format!("{name} {query}: {failure}"));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(count, 35);
}

/// The `use_widgets_block_editor` filter picks the screen whatever the theme
/// supports, by what PHP reads as true.
#[test]
fn the_filter_picks_the_widgets_screen() {
    let classic = |variant: &'static str, answer: Value| {
        let answers = [("use_widgets_block_editor", answer)];
        hyscribe_testkit::hooks::recorded(&answers, || classic_screen(&Role(variant))).0
    };
    let on = || Value::String(b"1".to_vec());
    assert!(classic("w84block:administrator", Value::Bool(false)));
    assert!(classic("w84block:administrator", Value::Int(0)));
    assert!(!classic("w84block:administrator", on()));
    assert!(!classic("w84tt1:administrator", on()));
    let screen = || classic_screen(&Role("w84tt1:administrator"));
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], screen);
    let asked = (
        "use_widgets_block_editor".into(),
        Value::Bool(false),
        vec![],
    );
    assert_eq!(fired, [asked]);
}

/// The states `retrieve_widgets()` stores, and the block widgets editor,
/// are not ported; the others are what PHP leaves as they were.
#[test]
fn what_php_would_store_is_not_answered() {
    let mut count = 0;
    for line in GOLDEN.lines().filter(|line| line.starts_with("writes\t")) {
        count += 1;
        let f: Vec<&str> = line.split('\t').collect();
        let role = Role(Box::leak(
            format!("{}:administrator", f[1]).into_boxed_str(),
        ));
        let ours = answer(&role, "", &BROWSER);
        let editor = GOLDEN
            .lines()
            .find(|editor| editor.starts_with(&format!("editor\t{}\t", f[1])));
        let classic = editor.unwrap().ends_with("\tclassic");
        assert_eq!(classic, classic_screen(&role), "{line}");
        match (f[2], classic) {
            ("0", true) => assert!(matches!(ours, Some(Answer::Page(_))), "{line}"),
            ("1", _) => assert!(ours.is_none(), "{line}"),
            _ => assert!(
                ours.is_some_and(|ours| !matches!(ours, Answer::Page(_))),
                "{line}"
            ),
        }
    }
    assert_eq!(count, 7);
}

/// What answers 501: the code editor turned off,
/// arguments not ported, a widget not registered, and the widgets
/// `retrieve_widgets()` or `WP_Widget::get_settings()` would store.
#[test]
fn what_is_not_ported_answers_501() {
    let text = "?editwidget=text-2&sidebar=wp_inactive_widgets&key=0";
    for (variant, query) in [
        ("w84xcode", ""),
        ("w84tt1", "?x=1"),
        ("w84tt1", "?message[]=0"),
        ("w84tt1", "?editwidget=nope-9"),
        ("w84xmods", ""),
        ("w84xlist", ""),
        ("w84xstring", ""),
        ("w84xold", ""),
        ("w84xscalar", text),
        ("w84xnone", ""),
        ("w84xplaced", ""),
        ("w84xinactive", ""),
    ] {
        let role = Role(Box::leak(
            format!("{variant}:administrator").into_boxed_str(),
        ));
        assert!(
            answer(&role, query, &BROWSER).is_none(),
            "{variant} {query}"
        );
    }
}

/// The page of `query` as the administrator in `variant`.
fn page(variant: &str, query: &str, browser: &Browser) -> String {
    let role = Role(Box::leak(
        format!("{variant}:administrator").into_boxed_str(),
    ));
    match answer(&role, query, browser) {
        Some(Answer::Page(page)) => page,
        _ => panic!("no page for {variant} {query}"),
    }
}

/// A text widget of the block era is not legacy, a closing textarea tag
/// in its text escaped; mods of a theme with no widgets of then are
/// read past; dismissed pointers are left out; a phone gets touch events;
/// a new widget of a class not registered is the asked one's form.
#[test]
fn the_screen_s_other_states() {
    let text = "?editwidget=text-2&sidebar=wp_inactive_widgets&key=0";
    let content = page("w84xcontent", text, &BROWSER);
    assert!(
        content.contains("hidden><p>x&lt;/textarea></textarea>"),
        "{content}"
    );
    assert!(page("w84xmodsplain", "", &BROWSER).contains("<div id=\"sidebar-1\""));
    let nameless = page("w84xnameless", "", &BROWSER);
    assert!(nameless.contains("<div id=\"w84-n\" class=\"widgets-sortables\"></div>"));
    let shown = page("w84tt1", "", &BROWSER);
    let dismissed = page("w84xpointers", "", &BROWSER);
    for pointer in ["custom-html-widget-pointer", "paste-html-pointer"] {
        let class = format!("class=\"wp-pointer {pointer} wp-pointer-top\"");
        assert!(
            shown.contains(&class) && !dismissed.contains(&class),
            "{pointer}"
        );
    }
    let phone = Browser {
        mobile_hint: Some(b"?1"),
        ..BROWSER
    };
    assert!(page("w84tt1", "", &phone).contains("id=\"jquery-touch-punch-js\""));
    let asked = "?editwidget=archives-1&addnew=1&num=2&base=nope";
    assert!(page("w84tt1", asked, &BROWSER).contains("value=\"archives-1\""));
}

/// A text widget saved before the visual editor is legacy where it has
/// markup, or line breaks and no paragraphs of its own.
#[test]
fn legacy_texts_are_told_from_the_others() {
    let text = |value: &str| Value::String(value.into());
    let two = "a\nb";
    for (fields, legacy) in [
        (vec![("text", text("x"))], false),
        (vec![("text", text("\nx\n"))], false),
        (vec![("text", text(two))], true),
        (
            vec![("text", text(two)), ("filter", Value::Bool(true))],
            false,
        ),
        (
            vec![("text", text(two)), ("filter", text("content"))],
            false,
        ),
        (vec![("text", text("<b>x</b>"))], true),
        (
            vec![("text", text("<b>x</b>")), ("filter", Value::Bool(true))],
            true,
        ),
        (
            vec![("text", text("<b>x</b>")), ("visual", Value::Bool(true))],
            false,
        ),
        (
            vec![("text", text("x")), ("visual", Value::Bool(false))],
            true,
        ),
        (vec![("text", text(""))], false),
        (vec![], false),
    ] {
        let fields = fields.into_iter();
        let instance = fields.map(|(name, value)| (Key::String(name.into()), value));
        let instance = Value::Array(instance.collect());
        assert_eq!(is_legacy_text(&instance), legacy, "{instance:?}");
    }
}

/// The helpers' edges: integer keys, a class not known, text not UTF-8,
/// closing textarea tags in any case.
#[test]
fn edges_are_php_s() {
    for (at, index) in [
        ("0", true),
        ("12", true),
        ("00", false),
        ("01", false),
        ("", false),
        ("1x", false),
    ] {
        assert_eq!(is_index(at), index, "{at}");
    }
    // Each class core registers has its name, and no other.
    assert!(core_widgets().all(|base| Kind::of(base).is_some()));
    assert!(Kind::of("nope").is_none());
    let five = Value::Array(vec![(Key::String(b"items".to_vec()), Value::Int(5))]);
    let (_, options) = rss(&five)
        .into_iter()
        .find(|(name, _)| *name == "options")
        .unwrap();
    assert!(options.contains("<option value='5'  selected='selected'>5</option>"));
    let blank = Value::Array(vec![(
        Key::String(b"error".to_vec()),
        Value::String(Vec::new()),
    )]);
    assert!(
        rss(&blank)
            .iter()
            .all(|(name, value)| *name != "error" || value.is_empty())
    );
    assert_eq!(format_for_editor(b"<a>\xff"), b"");
    assert_eq!(format_for_editor(b"<a>&"), b"&lt;a&gt;&amp;");
    assert_eq!(
        textarea_closed(b"a</TEXTAREA>b</textarea"),
        "a&lt;/textarea>b&lt;/textarea"
    );
}

/// The view stores what `retrieve_widgets()` changes for a user the classic
/// screen lets in, asked for what is ported.
#[test]
fn the_view_stores_changed_sidebars() {
    for (role, query, stores) in [
        ("w84new:administrator", "", true),
        ("w84empty:administrator", "message=0", true),
        ("w84tt1:administrator", "", false),
        ("w84new:editor", "", false),
        ("w84new:administrator", "x=1", false),
        ("w84access:administrator", "", false),
        ("w84block:administrator", "", false),
        ("default:administrator", "", false),
        ("w84xretrieved:administrator", "", false),
    ] {
        assert_eq!(to_retrieve(&Role(role), query), stores, "{role} {query}");
    }
}

/// The screen lists the widgets as its view stored them.
#[test]
fn the_stored_sidebars_are_shown() {
    let page = page("w84xretrieved", "", &BROWSER);
    let (left, right) = page.split_once("id=\"widgets-right\"").unwrap();
    assert!(left.contains("value=\"block-2\"") && right.contains("value=\"block-3\""));
    assert!(!left.contains("value=\"block-3\"") && !right.contains("value=\"block-2\""));
}

/// The form a save answers: a widget's own or its class's template, for
/// TinyMCE where the browser takes it.
#[test]
fn a_saved_widget_s_form_is_answered() {
    let role = Role("w84tt1:administrator");
    let instance = Value::Array(vec![
        (
            Key::String(b"text".to_vec()),
            Value::String(b"a & b".to_vec()),
        ),
        (Key::String(b"visual".to_vec()), Value::Bool(true)),
    ]);
    let form = |browser| saved_form(&role, "text", Some(("7", &instance)), browser).unwrap();
    assert!(form(&BROWSER).contains("hidden>a & b</textarea>"));
    assert!(form(&CHROME).contains("hidden>a &amp; b</textarea>"));
    assert!(form(&BROWSER).contains("widget-text[7][text]"));
    let template = saved_form(&role, "text", None, &BROWSER).unwrap();
    assert!(template.contains("widget-text[__i__][text]"));
}

/// `sidebar_admin_setup` fires before the screen prints, not for a request
/// it does not answer.
#[test]
fn the_screen_fires_its_setup() {
    let fired = |query: &str| {
        let ask = || answer(&Role("w84tt1:administrator"), query, &BROWSER);
        let (_, fired) = hyscribe_testkit::hooks::recorded(&[], ask);
        fired.iter().any(|(hook, ..)| hook == "sidebar_admin_setup")
    };
    assert!(fired("") && !fired("?x=1"));
}

/// The widgets of extensions: `my-pages`, with a form and no description,
/// and `pages`, which gives way to core's.
struct Own;

impl hooks::Dispatch for Own {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn widget_type(&self, id_base: &str) -> Option<hooks::ExtWidget> {
        let mut own = self.widget_forms().into_iter();
        own.find(|widget| widget.id_base == id_base)
    }

    fn widget_form(&self, id_base: &str, number: &str, _: &Value) -> Option<Vec<u8>> {
        (id_base == "my-pages").then(|| format!("FORM-{number}").into_bytes())
    }

    fn widget_forms(&self) -> Vec<hooks::ExtWidget> {
        let own = |id_base: &str, description: &str| hooks::ExtWidget {
            id_base: id_base.into(),
            name: "<i>My</i> & pages".into(),
            class_name: "c".into(),
            description: description.into(),
        };
        vec![
            own("my-pages", ""),
            own("pages", "Mine"),
            own("told", "<b>"),
        ]
    }
}

/// A widget of an extension is listed before its option exists, its title
/// standing for no description, and its IDs count for a core class whose
/// base ends its own, as PHP's pattern matches them.
#[test]
fn an_extension_s_widgets_are_listed_after_core_s() {
    let own: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Own);
    hooks::scoped(&own, || {
        let kind = |base: &str| Kind::of(base).unwrap();
        assert_eq!(kind("my-pages").description, "My &amp; pages");
        assert_eq!(kind("told").description, "&lt;b&gt;");
        assert_eq!(kind("told").name, "<i>My</i> & pages");
        assert_eq!(kind("pages").name, "Pages");
        let listed = |role| registered_widgets(&|name| Role(role).option(name));
        let bare = listed("w84tt1:administrator").unwrap();
        let count = |base: &str| bare.iter().filter(|w| w.base == base).count();
        assert_eq!(
            (count("pages"), count("my-pages"), count("told")),
            (1, 1, 1)
        );
        let first = bare.iter().find(|w| w.base == "my-pages").unwrap();
        assert_eq!(first.id, b"my-pages-1");
        assert!(first.instance.is_none());
        assert!(listed("w84xownold:administrator").is_none());
        let page = page("w84xown", "", &BROWSER);
        let control = |base: &str| {
            let id = format!("name=\"id_base\" class=\"id_base\" value=\"{base}\" />");
            let (before, after) = page.split_once(&id).unwrap();
            let form = before.rsplit("<div class=\"widget-content\">").next();
            let multi = after.split("class=\"multi_number\" value=\"").nth(1);
            let multi = multi.unwrap().split('"').next().unwrap().to_string();
            (form.unwrap().contains("FORM-__i__"), multi)
        };
        assert_eq!(control("my-pages"), (true, "8".into()));
        assert_eq!(control("pages"), (false, "8".into()));
        assert_eq!(control("told"), (false, "2".into()));
    });
}

/// A form registered for a class the request then does not know.
struct Unknown;

impl hooks::Dispatch for Unknown {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn widget_forms(&self) -> Vec<hooks::ExtWidget> {
        vec![hooks::ExtWidget {
            id_base: "ghost".into(),
            name: "Ghost".into(),
            class_name: "ghost".into(),
            description: String::new(),
        }]
    }
}

/// A widget of a class that is not known has no form to edit, alone or in a
/// sidebar of the Customizer.
#[test]
fn a_widget_of_an_unknown_class_has_no_form() {
    let unknown: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Unknown);
    hooks::scoped(&unknown, || {
        let role = Role("w84tt1:administrator");
        assert!(answer(&role, "?editwidget=ghost-1&key=0", &BROWSER).is_none());
        let ghost = Value::Array(vec![(Key::Int(0), Value::String(b"ghost-1".to_vec()))]);
        let posted = [("sidebars_widgets[sidebar-1]".to_string(), Some(ghost))];
        assert!(customize::customized(&role, &posted, ("/hs-admin/customize", false)).is_none());
    });
}

/// The Customizer's list of widgets names each by its class and number, and
/// tells a class without an instance apart.
#[test]
fn registered_widgets_are_listed_by_class_and_number() {
    let text = |stored: &'static [u8]| {
        registered_ids(&move |name| match name {
            "widget_text" => Some(stored.to_vec()),
            _ => Some(b"a:0:{}".to_vec()),
        })
    };
    let listed = text(b"a:2:{i:7;a:0:{}s:12:\"_multiwidget\";i:1;}").unwrap();
    let of = |class: &str| {
        let found = listed.iter().filter(|((base, _), _)| base == class);
        found
            .map(|((_, number), first)| (number.as_str(), *first))
            .collect::<Vec<_>>()
    };
    assert_eq!(of("text"), [("7", false)]);
    assert_eq!(of("search"), [("1", true)]);
}
