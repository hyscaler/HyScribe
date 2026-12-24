// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pane of the variants of `reference/customize/golden.sh`: themes the
//! fixture does not have, over a fake site that answers as each variant's
//! filters do.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_admin::customize::Enqueue;
use hyscribe_phpser::{Key, Value};

use super::env::{Changeset, Env, Fetched, Posted, merged, post_value};
use super::model::{Inputs, pane};
use crate::customize::settings::{Attachment, Reads};
use crate::extensions::customize::{Entry, Registry};
use hyscribe_ext::CustomizeKind;

fn text_of(value: &Value) -> String {
    String::from_utf8_lossy(&value.to_php_string()).into_owned()
}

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
    /// The capabilities the user lacks besides the default ones, and those
    /// she has besides.
    denied: Vec<&'static str>,
    granted: Vec<&'static str>,
    /// Whether no option is stored.
    bare: bool,
    /// Whether the user turned code highlighting off.
    plain_editor: bool,
    /// The attachments of `customize-attachments.json`, by ID.
    library: bool,
    /// Whether the media library cannot give their models.
    unported: bool,
    /// The Additional CSS post's content, none where its post is not ported.
    css: Option<&'static str>,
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
            denied: Vec::new(),
            granted: Vec::new(),
            bare: false,
            plain_editor: false,
            library: false,
            unported: false,
            css: Some(""),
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
        if self.bare {
            return Value::Bool(false);
        }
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

/// What PHP's `wp_prepare_attachment_for_js()` gave for the media of
/// `reference/customize/media.sql`, by ID.
fn library() -> Vec<(String, Value)> {
    let text = include_str!("../../../tests/golden/customize-attachments.json");
    let all = hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    all.as_array()
        .unwrap()
        .iter()
        .map(|(id, value)| {
            (
                String::from_utf8(id.to_php_string()).unwrap(),
                value.clone(),
            )
        })
        .collect()
}

impl Env for Fake {
    fn attachment_js(&self, value: &Value) -> Fetched {
        let wanted = text_of(value);
        if self.unported {
            return Fetched::Unported;
        }
        match library().into_iter().find(|(id, _)| *id == wanted) {
            Some((_, found)) if self.library && !matches!(found, Value::Null) => {
                Fetched::Found(found)
            }
            _ => Fetched::Missing,
        }
    }

    fn attachment_id(&self, url: &str) -> u64 {
        // A file whose attachment is gone.
        if self.library && url.ends_with("/ghost.jpg") {
            return 999;
        }
        let found = library().into_iter().find(|(_, model)| {
            self.library && model.get_str("url").is_some_and(|own| text_of(own) == url)
        });
        found.map_or(0, |(id, _)| id.parse().unwrap())
    }

    fn can(&self, capability: &str) -> bool {
        self.install
            || self.granted.contains(&capability)
            || ![
                "install_themes",
                "edit_css",
                "unfiltered_html",
                "manage_network",
            ]
            .contains(&capability)
                && !self.denied.contains(&capability)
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
        !self.plain_editor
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

    fn site_url(&self) -> String {
        "http://127.0.0.1:8081".into()
    }

    fn changeset(&self, _uuid: &str) -> Option<Changeset> {
        None
    }

    fn adoptable_changeset(&self) -> Option<String> {
        None
    }

    fn restorable_changeset(&self) -> Option<String> {
        None
    }

    fn posted(&self, id: &str, value: &Value) -> Posted {
        post_value(self, None, self.theme, (id, value))
    }

    fn custom_css(&self, _stylesheet: &str) -> Option<Vec<u8>> {
        self.css.map(|css| css.as_bytes().to_vec())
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
        changeset: None,
        restorable: None,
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
    let image = match name {
        "c48tt1bgdef" => "http://127.0.0.1:8081/wp-content/uploads/2026/05/wall.jpg",
        "c48tt1bgdoc" => "http://127.0.0.1:8081/wp-content/themes/twentytwentyone/readme.txt",
        _ => "",
    };
    let background = || {
        args(vec![
            ("default-color", text("d1e4dd")),
            ("default-image", text(image)),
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
        "c48css" | "c48csscontent" | "c48cssplain" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.granted.push("edit_css");
            site.css = Some(if name == "c48css" {
                ""
            } else {
                "a { color: red; }\n/* it's \"quoted\" & </style> */"
            });
            site.plain_editor = name == "c48cssplain";
            site
        }
        "c48icon" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.library = true;
            site.options.insert("site_icon", "901");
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
                "c48tt1css" => {
                    let mut site = site;
                    site.granted.push("edit_css");
                    site.css = Some("body { margin: 0; }");
                    site
                }
                "c48tt1bgdef" | "c48tt1bgdoc" => {
                    let mut site = site;
                    site.library = true;
                    site
                }
                "c48tt1med" | "c48tt1gone" => {
                    let mut site = site.with(
                        "custom-header",
                        args(vec![
                            ("width", Value::Int(1000)),
                            ("height", Value::Int(250)),
                            ("video", Value::Bool(true)),
                        ]),
                    );
                    site.library = true;
                    let (icon, logo, video, back, header) = if name == "c48tt1med" {
                        let url = |file: &str| {
                            text(&format!(
                                "http://127.0.0.1:8081/wp-content/uploads/2026/05/{file}"
                            ))
                        };
                        (
                            "901",
                            Value::Int(902),
                            Value::Int(903),
                            url("wall.jpg"),
                            url("banner.jpg"),
                        )
                    } else {
                        (
                            "999",
                            Value::Int(999),
                            Value::Int(999),
                            text("http://127.0.0.1:8081/elsewhere.jpg"),
                            text("remove-header"),
                        )
                    };
                    site.options.insert("site_icon", icon);
                    site.mods.insert("custom_logo", logo);
                    site.mods.insert("header_video", video);
                    site.mods.insert("background_image", back);
                    site.mods.insert("header_image", header);
                    site
                }
                "c48tt1wide" | "c48tt1tall" | "c48tt1flex" | "c48tt1vwide" | "c48tt1vtall" => {
                    let mut given = Vec::new();
                    match name {
                        "c48tt1wide" => given.push(("width", Value::Int(1000))),
                        "c48tt1tall" => given.push(("height", Value::Int(300))),
                        "c48tt1vwide" => {
                            given.push(("width", Value::Int(640)));
                            given.push(("video", Value::Bool(true)));
                        }
                        "c48tt1vtall" => {
                            given.push(("height", Value::Int(360)));
                            given.push(("video", Value::Bool(true)));
                        }
                        _ => {}
                    }
                    site.with("custom-header", args(given))
                }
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
    assert_eq!(golden.lines().count(), 22);
}

fn registry(entries: &[Row]) -> Registry {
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
    let none: &'static [(&'static str, u32)] = &[];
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
            "a control with a list of settings",
            (Control, "c2", r#"{"section":"s1","settings":["c1"]}"#, none),
        ),
        (
            "a control without settings",
            (Control, "c2", r#"{"section":"s1","settings":[]}"#, none),
        ),
    ] {
        assert!(served(&[extra]).is_none(), "{name}");
    }
    let render: &'static [(&'static str, u32)] = &[("render_callback", 1)];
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
    let none: &'static [(&'static str, u32)] = &[];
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
        (
            Section,
            "s6",
            r#"{"title":"S6","panel":"p3","priority":1}"#,
            none,
        ),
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
    assert!(has(
        "\"title\":\"P3\",\"content\":\"\",\"active\":true,\"instanceNumber\":4,"
    ));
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
    // A stored option is the value, over the default.
    site.options.insert("b", "stored");
    assert!(
        script(&site)
            .unwrap()
            .contains("s[\"b\"] = {\"value\":\"stored\"")
    );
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
    limited.denied.push("publish_pages");
    assert!(!button(&limited));
}

/// What the pane cannot print as PHP prints it, because a value is stored
/// that a control draws by script or a list is read, is not served.
#[test]
fn stored_media_and_other_unported_values_are_not_served() {
    let head = || variant("c48tt1head");
    assert!(script(&head()).is_some());
    let mut site = head();
    site.install = true;
    assert!(script(&site).is_none(), "installing themes");
    let mut site = variant("c48css");
    site.css = None;
    assert!(script(&site).is_none(), "an additional CSS post not ported");
    let mut site = head();
    site.uploads = true;
    assert!(script(&site).is_none(), "uploaded headers");
    // A model the media library cannot give is not served.
    let mut site = variant("c48icon");
    site.unported = true;
    assert!(script(&site).is_none(), "an unported attachment");
    let mut site = variant("c48tt1gone");
    site.unported = true;
    assert!(
        script(&site).is_none(),
        "an unported attachment of a header"
    );
    // A header image of a file whose attachment is gone has none.
    let mut site = variant("c48tt1med");
    site.mods.insert(
        "header_image",
        text("http://127.0.0.1:8081/wp-content/uploads/ghost.jpg"),
    );
    let shown = script(&site).unwrap();
    assert!(shown.contains("c[\"header_image\"]") && !shown.contains("\"id\":905"));
    // A stored header that is the default one, and no stored options.
    let mut site = head();
    site.mods.insert(
        "header_image",
        text("http://127.0.0.1:8081/wp-content/themes/twentytwentyone/images/header.jpg"),
    );
    assert!(script(&site).is_some());
    let mut site = head();
    site.bare = true;
    assert!(script(&site).is_some());
    // A site without a page has no dropdown to draw, and without highlighting
    // Additional CSS has no word of it.
    let mut site = head();
    site.pages = false;
    let empty = "name=\\\"_customize-dropdown-pages-page_on_front\\\"\\u003E\\u003Coption value=\\\"0\\\"\\u003E";
    assert!(script(&site).unwrap().contains(empty));
    assert!(script(&head()).unwrap().contains("highlights code syntax"));
    let mut site = head();
    site.plain_editor = true;
    assert!(!script(&site).unwrap().contains("highlights code syntax"));
    // Additional CSS is no setting the pane holds.
    let id = crate::customize::settings::custom_css_id("twentytwentyfive");
    let core = crate::customize::settings::core(&id, "twentytwentyfive").unwrap();
    assert_eq!(super::model::value(&head(), core), text(""));
}

/// The checkbox and the header control print what their templates print for
/// a description and for a user who may not upload.
#[test]
fn descriptions_and_uploads_change_the_markup() {
    let mut site = with(registry(&[
        SECTION,
        SETTING,
        (
            Control,
            "c1",
            r#"{"section":"s1","type":"checkbox","label":"L","description":"D"}"#,
            &[],
        ),
    ]));
    assert!(
        script(&site)
            .unwrap()
            .contains("customize-control-description")
    );
    site = variant("c48tt1head");
    site.denied.push("upload_files");
    let shown = script(&site).unwrap();
    assert!(!shown.contains("button remove"));
}

/// The reads of the screen over the database: the theme's mods, its uploaded
/// headers, published pages, the features and registrations of the theme
/// the request runs, and without extensions none of those.
#[tokio::test(flavor = "multi_thread")]
async fn the_admin_answers_the_pane_s_reads() {
    use crate::admin::Admin;
    use hyscribe_ext::ThemeCall;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mods = r#"INSERT INTO wp_options (option_name, option_value) VALUES ('theme_mods_hyscribe-theme', 'a:1:{s:4:"mine";s:1:"x";}'), ('theme_mods_other', 's:1:"x";');
        INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (1, '_wp_attachment_is_custom_header', 'hyscribe-theme');"#;
    let media = include_str!("../../../../../reference/customize/media.sql");
    let mods = format!("{mods}{}", media.split_once("-- cleanup").unwrap().0);
    let mods = mods.as_str();
    let (site, _, _) = crate::admin::tests::themed_site(dir.path(), mods).await;
    let running = site.running.as_ref().unwrap();
    let logo = hyscribe_phpser::json_decode(br#"{"width":100}"#).unwrap();
    let added = ThemeCall::AddSupport("custom-logo".into(), vec![logo]);
    running.theme.answer(&added).unwrap();
    let handle = tokio::runtime::Handle::current();
    let themed = Arc::clone(&site);
    tokio::task::spawn_blocking(move || {
        let site = themed;
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let env: &dyn Env = &admin;
        assert_eq!(env.theme_mod("mine"), Some(text("x")));
        assert_eq!(env.theme_mod("none"), None);
        assert!(env.uploaded_headers() && env.has_pages());
        assert!(env.dropdown_pages("n", "2").contains("Sample Page"));
        assert!(env.support_args("custom-header") == Value::Bool(false));
        assert!(env.supports(&["custom-logo"]) && env.supports(&["custom-logo", "width"]));
        assert!(!env.supports(&["custom-logo", "unlink-homepage-logo"]));
        assert!(!env.supports(&["nothing"]) && !env.supports(&[]));
        assert_eq!(env.support("custom-logo", "width"), Value::Int(100));
        assert_eq!(env.support("nothing", "width"), Value::Bool(false));
        let uri = "http://127.0.0.1:8081/wp-content/themes/hyscribe-theme";
        assert_eq!(env.directory_uris(), (uri.to_string(), uri.to_string()));
        assert!(env.attachment(1).is_none() && env.syntax_highlighting());
        // Which values are an attachment, and which file is whose.
        for value in [
            Value::Int(1),
            Value::Int(-5),
            Value::Bool(true),
            text("none"),
        ] {
            assert_eq!(env.attachment_js(&value), Fetched::Missing, "{value:?}");
        }
        let Fetched::Found(found) = env.attachment_js(&text("901")) else {
            panic!("the site icon is an attachment");
        };
        assert_eq!(found.get_str("id"), Some(&Value::Int(901)));
        let uploads = "wp-content/uploads/2026/05/icon.png";
        for url in [
            format!("http://127.0.0.1:8081/{uploads}"),
            format!("https://127.0.0.1:8081/{uploads}"),
            "2026/05/ICON.png".to_string(),
        ] {
            assert_eq!(env.attachment_id(&url), 901, "{url}");
        }
        assert_eq!(env.attachment_id("http://127.0.0.1:8081/elsewhere.jpg"), 0);
        // What the theme registers once the manager's hook has run.
        assert!(env.registered(CustomizeKind::Section).is_empty());
        site.running
            .as_ref()
            .unwrap()
            .request
            .action("customize_register", &[]);
        let sections = env.registered(CustomizeKind::Section);
        assert_eq!(sections.len(), 1);
        assert!(env.call(&sections[0], "active_callback", &[]).is_some());
        assert!(env.call(&sections[0], "render_callback", &[]).is_none());
        let panels = env.registered(CustomizeKind::Panel);
        assert!(env.call(&panels[0], "active_callback", &[]).is_none());
    })
    .await
    .unwrap();
    // Mods that are no array, and none at all, with no page.
    let broken = "INSERT INTO wp_options (option_name, option_value) VALUES ('theme_mods_hyscribe-theme', 'plain'); UPDATE wp_usermeta SET meta_value = 'false' WHERE meta_key = 'syntax_highlighting';";
    let gone = "DELETE FROM wp_options WHERE option_name = 'theme_mods_hyscribe-theme';";
    for state in [broken, gone] {
        let drafts =
            format!("UPDATE wp_posts SET post_status = 'draft' WHERE post_type = 'page';{state}");
        let (site, _, _) = crate::admin::tests::themed_site(dir.path(), &drafts).await;
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
            reads.act_as(1, Vec::new());
            let user = reads.reads.wait(site.db.user(1)).unwrap();
            let admin = Admin::new(&reads, &site, user);
            let env: &dyn Env = &admin;
            assert_eq!(env.theme_mod("mine"), None);
            assert!(!env.uploaded_headers() && !env.has_pages());
            assert_eq!(env.syntax_highlighting(), state == gone);
            assert!(env.dropdown_pages("n", "2").is_empty());
        })
        .await
        .unwrap();
    }
    // Without extensions the theme registers and supports nothing.
    let (site, _) = crate::admin::tests::logged_in("wordpress", dir.path()).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let env: &dyn Env = &admin;
        assert!(env.registered(CustomizeKind::Setting).is_empty());
        assert!(env.support_args("custom-logo") == Value::Bool(false));
        let callbacks: &'static [(&'static str, u32)] = &[("active_callback", 1)];
        let entry = registry(&[(Section, "s1", "{}", callbacks)])
            .entries(Section)
            .remove(0);
        assert!(env.call(&entry, "active_callback", &[]).is_none());
    })
    .await
    .unwrap();
}

/// The header video's controls are active unless the theme's own callback
/// is the front page's, which the Customizer's screen never is.
#[test]
fn the_header_video_follows_its_theme_s_callback() {
    for (callback, active) in [("is_front_page", false), ("other", true), ("", true)] {
        let site = Fake::new("twentytwentyone", "Twenty Twenty-One").with(
            "custom-header",
            args(vec![
                ("video", Value::Bool(true)),
                ("video-active-callback", text(callback)),
            ]),
        );
        let shown = script(&site).unwrap();
        let line = shown
            .lines()
            .find(|line| line.starts_with("c[\"header_video\"]"))
            .unwrap();
        assert_eq!(line.contains("\"active\":true"), active, "{callback}");
    }
}

/// `add_theme_support( 'custom-logo' )` makes the logo flexible only where
/// it names neither a width nor a height.
#[test]
fn a_logo_is_flexible_only_without_a_size() {
    let flexible = |given: Option<Value>| {
        let merged = super::env::merged("custom-logo", given.as_ref());
        (
            merged.get_str("flex-width").cloned(),
            merged.get_str("flex-height").cloned(),
        )
    };
    let on = Some(Value::Bool(true));
    assert_eq!(flexible(Some(args(vec![]))), (on.clone(), on));
    for given in [("width", 50), ("height", 60)] {
        let map = args(vec![(given.0, Value::Int(given.1))])
            .get(&Key::Int(0))
            .cloned();
        let (width, height) = flexible(map);
        assert_eq!(
            (width, height),
            (Some(Value::Bool(false)), Some(Value::Bool(false)))
        );
    }
}

fn changes(values: &[(&str, Value)]) -> Changeset {
    Changeset {
        id: 7,
        status: "draft".into(),
        date: "2099-01-01 00:00:00".into(),
        time: 4_070_908_800,
        values: values
            .iter()
            .map(|(id, value)| (id.to_string(), value.clone()))
            .collect(),
        editable: true,
        lock_user: None,
        autosaved: true,
    }
}

fn opened(site: &Fake, changeset: Changeset) -> Option<super::model::Pane> {
    let inputs = Inputs {
        changeset: Some(changeset),
        ..inputs()
    };
    pane(site, &inputs)
}

/// A changeset's values are what the pane shows, as dirty settings; the
/// ones that are invalid, none or unknown change nothing.
#[test]
fn a_changeset_s_values_are_previewed() {
    let site = variant("c48css");
    let plain = pane(&site, &inputs()).unwrap();
    assert!(plain.script.contains("\"dirty\":false"));
    assert!(!plain.script.contains("\"dirty\":true"));
    assert_eq!(plain.title, "HyScribe Default Install");
    let held = changes(&[
        ("blogname", text("Changed")),
        ("blogdescription", Value::Null),
        ("no_such_setting", text("x")),
        ("custom_css[twentytwentyfive]", text("a { color: red; }")),
    ]);
    let shown = opened(&site, held).unwrap();
    assert_eq!(shown.title, "Changed");
    assert!(!shown.icon_previewed);
    assert!(shown.script.contains("a { color: red; }"));
    assert!(shown.script.contains("\"dirty\":true"));
    assert!(shown.script.contains("\"status\":\"draft\""));
    assert!(shown.script.contains("\"hasAutosaveRevision\":true"));
    assert!(
        shown
            .script
            .contains("\"publishDate\":\"2099-01-01 00:00:00\"")
    );
    // A site icon the changeset holds is not printed by the head's icons.
    let shown = opened(&site, changes(&[("site_icon", text("12"))])).unwrap();
    assert!(shown.icon_previewed);
}

/// A setting that is not ported leaves the screen unserved.
#[test]
fn a_changeset_of_settings_that_are_not_ported_is_not_served() {
    let site = variant("c48css");
    let held = changes(&[("nav_menu[-1]", text("x"))]);
    assert!(opened(&site, held).is_none());
}
