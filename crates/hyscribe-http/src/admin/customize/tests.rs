// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pane of the variants of `reference/customize/golden.sh`: themes the
//! fixture does not have, over a fake site that answers as each variant's
//! filters do.

use std::collections::HashMap;

use hyscribe_admin::customize::Enqueue;
use hyscribe_phpser::{Key, Value};

use super::env::{Env, merged};
use super::model::{Inputs, pane};
use crate::customize::settings::{Attachment, Reads};
use crate::extensions::customize::{Entry, Registry};
use hyscribe_ext::CustomizeKind;

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn args(entries: Vec<(&str, Value)>) -> Value {
    let map = Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    );
    Value::Array(vec![(Key::Int(0), map)])
}

/// A site with a theme's features, options and mods.
struct Fake {
    theme: &'static str,
    name: &'static str,
    features: Vec<(&'static str, Value)>,
    options: HashMap<&'static str, &'static str>,
    pages: bool,
    install: bool,
    uploads: bool,
    registry: Registry,
    mods: HashMap<&'static str, Value>,
    /// What a callback answers, none where it fails.
    fault: bool,
    /// Whether the user may publish pages.
    publisher: bool,
}

impl Fake {
    fn new(theme: &'static str, name: &'static str) -> Fake {
        Fake {
            theme,
            name,
            features: Vec::new(),
            options: HashMap::new(),
            pages: true,
            install: false,
            uploads: false,
            registry: Registry::default(),
            mods: HashMap::new(),
            fault: false,
            publisher: true,
        }
    }

    fn with(mut self, feature: &'static str, given: Value) -> Fake {
        self.features.push((feature, given));
        self
    }

    fn url(&self, path: &str) -> String {
        format!(
            "http://127.0.0.1:8081/hs-admin/{}",
            path.trim_end_matches(".php")
        )
    }
}

impl Reads for Fake {
    fn option(&self, name: &str) -> Value {
        if let Some(value) = self.options.get(name) {
            return text(value);
        }
        let stored = match name {
            "blogname" => "HyScribe Default Install",
            "blogdescription" | "page_on_front" | "page_for_posts" => {
                return if name == "blogdescription" {
                    text("")
                } else {
                    text("0")
                };
            }
            "show_on_front" => "posts",
            "site_icon" => "0",
            _ => return Value::Bool(false),
        };
        text(stored)
    }

    fn supports(&self, args: &[&str]) -> bool {
        let Some((feature, keys)) = args.split_first() else {
            return false;
        };
        match (self.support_args(feature), keys.first()) {
            (Value::Bool(false), _) => false,
            (_, None) => true,
            (support, Some(key)) => support.get_str(key).is_some_and(|value| !value.is_empty()),
        }
    }

    fn support(&self, feature: &str, key: &str) -> Value {
        self.support_args(feature)
            .get_str(key)
            .cloned()
            .unwrap_or(Value::Bool(false))
    }

    fn directory_uris(&self) -> (String, String) {
        let uri = format!("http://127.0.0.1:8081/wp-content/themes/{}", self.theme);
        (uri.clone(), uri)
    }

    fn attachment(&self, _id: u64) -> Option<Attachment> {
        None
    }
}

impl Env for Fake {
    fn can(&self, capability: &str) -> bool {
        self.install
            || ![
                "install_themes",
                "edit_css",
                "unfiltered_html",
                "manage_network",
            ]
            .contains(&capability)
                && (self.publisher || capability != "publish_pages")
    }

    fn stylesheet(&self) -> String {
        self.theme.into()
    }

    fn theme_name(&self) -> String {
        self.name.into()
    }

    fn nonce(&self, _action: &str) -> String {
        "%nonce%".into()
    }

    fn theme_mod(&self, name: &str) -> Option<Value> {
        self.mods.get(name).cloned()
    }

    fn dropdown_pages(&self, name: &str, selected: &str) -> String {
        if !self.pages {
            return String::new();
        }
        let mark = if selected == "2" {
            " selected=\"selected\""
        } else {
            ""
        };
        let options =
            format!("\t<option class=\"level-0\" value=\"2\"{mark}>Sample Page</option>\n");
        hyscribe_admin::settings::pages_dropdown(name, &options)
    }

    fn has_pages(&self) -> bool {
        self.pages
    }

    fn syntax_highlighting(&self) -> bool {
        true
    }

    fn profile_url(&self) -> String {
        self.url("profile.php")
    }

    fn admin_url(&self, path: &str) -> String {
        self.url(path)
    }

    fn home_url(&self) -> String {
        "http://127.0.0.1:8081/".into()
    }

    fn login_url(&self) -> String {
        "http://127.0.0.1:8081/hs-login".into()
    }

    fn uploaded_headers(&self) -> bool {
        self.uploads
    }

    fn registered(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.registry.entries(kind)
    }

    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value> {
        entry.callback(role)?;
        if self.fault {
            return None;
        }
        match role {
            "active_callback" => Some(Value::Bool(false)),
            _ => {
                let label = String::from_utf8_lossy(&args[2].to_php_string()).into_owned();
                Some(text(&format!("<span class=\"own\">Custom {label}</span>")))
            }
        }
    }

    fn support_args(&self, feature: &str) -> Value {
        match self.features.iter().find(|(known, _)| *known == feature) {
            None => Value::Bool(false),
            Some((_, given)) => merged(feature, given.get(&Key::Int(0))),
        }
    }
}

fn inputs() -> Inputs {
    Inputs {
        uuid: "%uuid%".into(),
        preview_url: "http://127.0.0.1:8081/".into(),
        return_url: "http://127.0.0.1:8081/".into(),
        autofocus: Vec::new(),
        date: "%date%".into(),
        millis: 0,
        mobile: false,
        ios: false,
    }
}

fn sha256(text: &str) -> String {
    super::super::tests::sha256(text)
}

/// The data the controls localize, as `reference/customize/pane.php` hashes it.
fn localized(enqueues: &[Enqueue]) -> String {
    let mut found: Vec<(&str, String)> = enqueues
        .iter()
        .filter_map(|step| match step {
            Enqueue::Localize(handle, name, json) => {
                Some((*handle, format!("var {name} = {json};\n")))
            }
            _ => None,
        })
        .collect();
    found.sort_by_key(|(handle, _)| *handle != "customize-controls");
    found.into_iter().map(|(_, line)| line).collect()
}

/// What `reference/customize/own-registrations.php` registers, as an
/// extension's calls add it.
fn own_registry() -> Registry {
    let mut registry = Registry::default();
    let mut add = |kind, id: &str, json: &str, callbacks: &[(&str, u32)]| {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let callbacks: Vec<(String, u32)> = callbacks
            .iter()
            .map(|(role, number)| (role.to_string(), *number))
            .collect();
        registry
            .add("theme", (kind, id, &args, &callbacks))
            .unwrap();
    };
    use CustomizeKind::{Control, Panel, Section, Setting};
    add(
        Panel,
        "own_panel",
        r#"{"title":"Own panel & more","description":"Panel <em>text</em>","priority":30}"#,
        &[],
    );
    add(
        Section,
        "own_links",
        r#"{"title":"Own links","panel":"own_panel","priority":40,"description":"Links section"}"#,
        &[],
    );
    add(
        Section,
        "own_top",
        r#"{"title":"Own top","priority":5}"#,
        &[],
    );
    add(
        Section,
        "own_hidden",
        r#"{"title":"Own hidden","priority":6}"#,
        &[("active_callback", 1)],
    );
    add(
        Section,
        "own_denied",
        r#"{"title":"Own denied","capability":"manage_network"}"#,
        &[],
    );
    add(
        Setting,
        "own_text",
        r#"{"default":"hello","transport":"postMessage"}"#,
        &[],
    );
    add(
        Setting,
        "own_note",
        r#"{"default":"<b>Note</b> & more"}"#,
        &[],
    );
    add(Setting, "own_flag", r#"{"default":true}"#, &[]);
    add(Setting, "own_choice", r#"{"default":"b"}"#, &[]);
    add(Setting, "own_radio", r#"{"default":"r2"}"#, &[]);
    add(Setting, "own_page", r#"{"default":2}"#, &[]);
    add(
        Setting,
        "own_url",
        r#"{"default":"https://example.com/"}"#,
        &[],
    );
    add(
        Setting,
        "own_opt",
        r#"{"type":"option","capability":"manage_options","default":"x"}"#,
        &[],
    );
    add(Setting, "own_custom", r#"{"default":"c"}"#, &[]);
    add(
        Setting,
        "own_secret",
        r#"{"capability":"manage_network","default":"s"}"#,
        &[],
    );
    add(
        Control,
        "own_text",
        r#"{"section":"own_links","label":"Own text","description":"Say <em>hello</em>","priority":20}"#,
        &[],
    );
    add(
        Control,
        "own_note",
        r#"{"section":"own_links","type":"textarea","label":"Note & co"}"#,
        &[],
    );
    add(
        Control,
        "own_flag",
        r#"{"section":"own_top","type":"checkbox","label":"Flag"}"#,
        &[],
    );
    add(
        Control,
        "own_choice",
        r#"{"section":"own_top","type":"select","label":"Choice","description":"Pick one","choices":{"a":"Alpha","b":"Beta & co"}}"#,
        &[],
    );
    add(
        Control,
        "own_radio",
        r#"{"section":"own_top","type":"radio","label":"Radio","choices":{"r1":"One","r2":"Two"}}"#,
        &[],
    );
    add(
        Control,
        "own_page",
        r#"{"section":"own_links","type":"dropdown-pages","label":"Page"}"#,
        &[],
    );
    add(
        Control,
        "own_url",
        r#"{"section":"own_links","type":"url","label":"Address"}"#,
        &[],
    );
    add(
        Control,
        "own_opt",
        r#"{"section":"own_top","label":"Option","priority":5}"#,
        &[],
    );
    add(
        Control,
        "own_custom",
        r#"{"section":"own_top","type":"own_custom","label":"Thing"}"#,
        &[("render_callback", 2)],
    );
    add(
        Control,
        "own_secret",
        r#"{"section":"own_top","label":"Secret"}"#,
        &[],
    );
    add(
        Control,
        "own_hidden_control",
        r#"{"section":"own_top","label":"Inactive","settings":"own_text"}"#,
        &[("active_callback", 1)],
    );
    registry
}

fn variant(name: &str) -> Fake {
    let background = || {
        args(vec![
            ("default-color", text("d1e4dd")),
            ("default-image", text("")),
        ])
    };
    let logo = |text_support: bool| {
        let mut entries = vec![
            ("height", Value::Int(100)),
            ("width", Value::Int(200)),
            ("flex-width", Value::Bool(true)),
            ("flex-height", Value::Bool(true)),
        ];
        if text_support {
            entries.push((
                "header-text",
                Value::Array(vec![
                    (Key::Int(0), text("site-title")),
                    (Key::Int(1), text("site-description")),
                ]),
            ));
        }
        args(entries)
    };
    let classic = Fake::new("twentytwentyone", "Twenty Twenty-One");
    match name {
        "c48" => Fake::new("twentytwentyfive", "Twenty Twenty-Five"),
        "c48own" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.registry = own_registry();
            site
        }
        "c48opts" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.options.insert("blogname", "My <b>site</b> & \"co\"");
            site.options
                .insert("blogdescription", "Just <i>another</i> & site");
            site.options.insert("show_on_front", "page");
            site.options.insert("page_on_front", "2");
            site
        }
        "c48tt1bare" => classic
            .with("custom-logo", Value::Bool(true))
            .with("custom-background", Value::Bool(true)),
        _ => {
            let site = classic
                .with("custom-background", background())
                .with("custom-logo", logo(name == "c48tt1logo"));
            match name {
                "c48tt1head" => site.with(
                    "custom-header",
                    args(vec![
                        ("default-image", text("%s/images/header.jpg")),
                        ("width", Value::Int(1000)),
                        ("height", Value::Int(250)),
                        ("flex-height", Value::Bool(true)),
                        ("header-text", Value::Bool(true)),
                        ("default-text-color", text("1a2b3c")),
                        ("video", Value::Bool(true)),
                    ]),
                ),
                "c48tt1plain" => site.with(
                    "custom-header",
                    args(vec![
                        ("width", Value::Int(800)),
                        ("height", Value::Int(200)),
                        ("header-text", Value::Bool(false)),
                    ]),
                ),
                _ => site,
            }
        }
    }
}

/// Each variant's pane, and what its controls localize, are PHP's.
#[test]
fn the_panes_of_the_variants_are_php_s() {
    let golden = include_str!("../../../tests/golden/customize-panes.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let site = variant(f[0]);
        let shown = pane(&site, &inputs()).unwrap();
        if sha256(&shown.script) != f[1] {
            let kept = format!(
                "{}/../../target/pages/customize-hyscribe",
                env!("CARGO_MANIFEST_DIR")
            );
            std::fs::create_dir_all(&kept).unwrap();
            std::fs::write(format!("{kept}/pane-{}.txt", f[0]), &shown.script).unwrap();
            std::fs::write(
                format!("{kept}/localized-{}.txt", f[0]),
                localized(&shown.enqueues),
            )
            .unwrap();
        }
        assert_eq!(sha256(&shown.script), f[1], "{}", f[0]);
        assert_eq!(sha256(&localized(&shown.enqueues)), f[2], "{}", f[0]);
    }
    assert_eq!(golden.lines().count(), 8);
}

fn registry(entries: &[(CustomizeKind, &str, &str, &[(&str, u32)])]) -> Registry {
    let mut registry = Registry::default();
    for (kind, id, json, callbacks) in entries {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let callbacks: Vec<(String, u32)> = callbacks
            .iter()
            .map(|(role, number)| (role.to_string(), *number))
            .collect();
        registry
            .add("theme", (*kind, id, &args, &callbacks))
            .unwrap();
    }
    registry
}

fn script(site: &Fake) -> Option<String> {
    pane(site, &inputs()).map(|pane| pane.script)
}

fn with(registry: Registry) -> Fake {
    let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
    site.registry = registry;
    site
}

use CustomizeKind::{Control, Panel, Section, Setting};

type Row = (
    CustomizeKind,
    &'static str,
    &'static str,
    &'static [(&'static str, u32)],
);

const SECTION: Row = (Section, "s1", r#"{"title":"S"}"#, &[]);
const SETTING: Row = (Setting, "c1", "{}", &[]);
const CONTROL: Row = (Control, "c1", r#"{"section":"s1"}"#, &[]);

/// What the pane does not print as PHP prints it is not served.
#[test]
fn registrations_that_are_not_ported_are_not_served() {
    let served = |extra: &[Row]| {
        let mut all = vec![SECTION, SETTING, CONTROL];
        all.extend_from_slice(extra);
        script(&with(registry(&all)))
    };
    assert!(served(&[]).is_some());
    let none: &[(&str, u32)] = &[];
    for (name, extra) in [
        ("a setting with keys", (Setting, "k[a]", "{}", none)),
        (
            "a setting of another type",
            (Setting, "t", r#"{"type":"x"}"#, none),
        ),
        (
            "a setting with a script callback",
            (Setting, "j", "{}", &[("sanitize_js_callback", 1)][..]),
        ),
        ("a setting of core's", (Setting, "blogname", "{}", none)),
        ("the themes panel", (Panel, "themes", "{}", none)),
        ("a section of core's", (Section, "colors", "{}", none)),
        (
            "a section in core's panel",
            (Section, "w", r#"{"panel":"widgets"}"#, none),
        ),
        ("a control of core's", (Control, "blogname", "{}", none)),
        (
            "a control with input attributes",
            (
                Control,
                "c1",
                r#"{"section":"s1","input_attrs":{"a":"b"}}"#,
                none,
            ),
        ),
        (
            "a control of a setting not registered",
            (Control, "c2", r#"{"section":"s1"}"#, none),
        ),
        (
            "a control whose settings lack the default",
            (
                Control,
                "c2",
                r#"{"section":"s1","settings":{"x":"c1"}}"#,
                none,
            ),
        ),
        (
            "a control without settings",
            (Control, "c2", r#"{"section":"s1","settings":[]}"#, none),
        ),
    ] {
        assert!(served(&[extra]).is_none(), "{name}");
    }
    let render: &[(&str, u32)] = &[("render_callback", 1)];
    let mut broken = with(registry(&[
        SECTION,
        SETTING,
        (Control, "c1", r#"{"section":"s1"}"#, render),
    ]));
    assert!(script(&broken).is_some());
    broken.fault = true;
    assert!(script(&broken).is_none());
}

/// What the user or the theme does not allow is left out, as
/// `prepare_controls()` leaves it, and the other types print as the
/// templates do.
#[test]
fn registrations_follow_capabilities_and_types() {
    let none: &[(&str, u32)] = &[];
    let mut site = with(registry(&[
        (
            Panel,
            "p1",
            r#"{"title":"P","capability":"manage_network"}"#,
            none,
        ),
        (
            Panel,
            "p2",
            r#"{"title":"P2","theme_supports":["custom-logo"]}"#,
            none,
        ),
        (
            Panel,
            "p3",
            r#"{"title":"P3","auto_expand_sole_section":true,"type":"x"}"#,
            none,
        ),
        (Section, "s1", r#"{"title":"S","panel":"p1"}"#, none),
        (Section, "s2", r#"{"title":"S2","panel":"p9"}"#, none),
        (
            Section,
            "s3",
            r#"{"title":"S3","panel":"p3","description_hidden":1}"#,
            none,
        ),
        (
            Section,
            "s4",
            r#"{"title":"S4","theme_supports":"custom-header"}"#,
            none,
        ),
        (Section, "s5", r#"{"title":"S5","capability":""}"#, none),
        (Setting, "a", r#"{"default":"x"}"#, none),
        (Setting, "b", r#"{"type":"option","default":"y"}"#, none),
        (Setting, "c", r#"{"capability":"manage_network"}"#, none),
        (Setting, "d", r#"{"theme_supports":"custom-header"}"#, none),
        (
            Control,
            "ca",
            r#"{"section":"s2","type":"select","settings":"a"}"#,
            none,
        ),
        (
            Control,
            "cb",
            r#"{"section":"s3","type":"radio","settings":"a","choices":[["x"],"two"]}"#,
            none,
        ),
        (
            Control,
            "cc",
            r#"{"section":"s3","type":"dropdown-pages","settings":"a","allow_addition":true}"#,
            none,
        ),
        (
            Control,
            "cd",
            r#"{"section":"s3","settings":"a","capability":"manage_network"}"#,
            none,
        ),
        (Control, "ce", r#"{"section":"s3","settings":"c"}"#, none),
        (Control, "cf", r#"{"section":"s3","settings":"d"}"#, none),
        (Control, "cg", r#"{"section":"s9","settings":"a"}"#, none),
        (
            Control,
            "ch",
            r#"{"section":"s5","settings":"a","capability":"read"}"#,
            none,
        ),
        (
            Control,
            "b",
            r#"{"section":"s5","settings":{"default":"b","x":"a"}}"#,
            none,
        ),
    ]));
    site.mods.insert("a", text("stored"));
    let shown = script(&site).unwrap();
    let has = |part: &str| shown.contains(part);
    // The panels the user may use and the theme supports.
    assert!(!has("\"p1\"") && !has("\"p2\"") && has("\"p3\""));
    assert!(has("\"autoExpandSoleSection\":true") && has("\"description_hidden\":true"));
    // A section of a panel that is not there, of one the user may not see
    // and one the theme does not support are left out, their controls not.
    assert!(!has("\"s1\":") && !has("\"s2\":") && !has("\"s4\":") && has("\"s3\":"));
    assert!(has("c[\"ca\"]") && has("c[\"cb\"]") && has("c[\"ch\"]") && has("c[\"b\"]"));
    assert!(!has("c[\"cd\"]") && !has("c[\"ce\"]") && !has("c[\"cf\"]") && !has("c[\"cg\"]"));
    // A select without choices prints its item only, a dropdown its button.
    assert!(has("customize-control-select\\\"\\u003E\\u003C/li\\u003E"));
    assert!(has("add-new-toggle"));
    // A stored value over the default, an option's default, a map of settings.
    assert!(has("s[\"a\"] = {\"value\":\"stored\"") && has("s[\"b\"] = {\"value\":\"y\""));
    assert!(has("\"settings\":{\"default\":\"b\",\"x\":\"a\"}"));
    assert!(!has("s[\"c\"]") && !has("s[\"d\"]"));
    // Without the right to publish pages the button is not printed.
    let mut limited = with(registry(&[
        SECTION,
        SETTING,
        (
            Control,
            "c1",
            r#"{"section":"s1","type":"dropdown-pages","allow_addition":true}"#,
            none,
        ),
    ]));
    let button = |site: &Fake| {
        let shown = script(site).unwrap();
        let line = shown.lines().find(|line| line.starts_with("c[\"c1\"]"));
        line.unwrap().contains("add-new-toggle")
    };
    assert!(button(&limited));
    limited.publisher = false;
    assert!(!button(&limited));
}
