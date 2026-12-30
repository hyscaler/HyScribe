// SPDX-License-Identifier: AGPL-3.0-or-later

//! The pane of the variants of `reference/customize/golden.sh`: themes the
//! fixture does not have, over a fake site that answers as each variant's
//! filters do.

use std::collections::HashMap;
use std::sync::Arc;

use hyscribe_admin::customize::Enqueue;
use hyscribe_phpser::{Key, Value};

use super::env::{Changeset, Env, Fetched, Posted, Store, merged, post_value};
use super::menus::{Changes, Customized};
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

fn assoc(entries: Vec<(&str, Value)>) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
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
    headers: Vec<(u64, Value)>,
    /// The settings with bracket ids, script values and input attributes.
    own2: bool,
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
    /// The IDs of the attachments whose model the library cannot give.
    unported_for: Vec<&'static str>,
    /// The Additional CSS post's content, none where its post is not ported.
    css: Option<&'static str>,
    /// Whether the extension owns no option.
    no_options: bool,
    /// The sidebars of the Widgets panel, none without one.
    shelves: Vec<&'static str>,
    /// The menu locations the theme registers.
    locations: Vec<&'static str>,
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
            headers: Vec::new(),
            own2: false,
            registry: Registry::default(),
            mods: HashMap::new(),
            fault: false,
            denied: Vec::new(),
            granted: Vec::new(),
            bare: false,
            plain_editor: false,
            library: false,
            unported: false,
            unported_for: Vec::new(),
            css: Some(""),
            no_options: false,
            shelves: Vec::new(),
            locations: Vec::new(),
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
    fn classic_theme(&self) -> bool {
        self.theme == "twentytwentyone"
    }

    fn option(&self, name: &str) -> Value {
        if self.bare {
            return Value::Bool(false);
        }
        if let Some(value) = self.options.get(name) {
            return text(value);
        }
        if name == "own_opts" && self.own2 {
            return assoc(vec![("color", text("teal"))]);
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

    fn attachment(&self, id: u64) -> Option<Attachment> {
        (self.library && id == 905).then(|| Attachment {
            mime: "image/jpeg".into(),
            file: "banner.jpg".into(),
            size: 21_000,
        })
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
    fn widgets(
        &self,
        _: &[(String, Option<Value>)],
        _: (&str, bool),
    ) -> Option<hyscribe_admin::widgets::Customized> {
        use hyscribe_admin::widgets;
        let shelf = |id: &&str| widgets::Shelf {
            id: (*id).into(),
            name: (*id).into(),
            description: String::new(),
            count: 0,
            forms: Vec::new(),
        };
        (!self.shelves.is_empty()).then(|| widgets::Customized {
            settings: "{}".into(),
            templates: String::new(),
            instances: Vec::new(),
            registered: Vec::new(),
            lists: Vec::new(),
            sidebars: self.shelves.iter().map(shelf).collect(),
            blocks: false,
        })
    }

    fn attachment_js(&self, value: &Value) -> Fetched {
        let wanted = text_of(value);
        if self.unported || self.unported_for.contains(&wanted.as_str()) {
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

    fn owns_option(&self, _: &Entry) -> bool {
        !self.no_options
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

    fn js_value(&self, entry: &Entry, value: Value) -> Value {
        match (&value, entry.callback("sanitize_js_callback")) {
            (Value::String(bytes), Some(_)) => {
                let upper = String::from_utf8_lossy(bytes).to_uppercase();
                text(&format!("{upper} &amp; js"))
            }
            _ => value,
        }
    }

    fn posted(&self, id: &str, value: &Value) -> Posted {
        if self.own2 {
            let store = match id.starts_with("own_opts[") {
                true => Store::Option,
                false => Store::Mod,
            };
            return Posted::Known {
                store,
                name: id.into(),
                value: Some(value.clone()),
            };
        }
        post_value(self, None, self.theme, (id, value))
    }

    // The recorded themes register no menu location.
    fn menus(&self, _: &HashMap<String, Value>, _: &Changes) -> Customized {
        let named = |place: &&str| (place.to_string(), "Place".to_string());
        Customized {
            registered: self.locations.iter().map(named).collect(),
            data: "the site's menus".into(),
            ..Customized::default()
        }
    }

    fn custom_css(&self, _stylesheet: &str) -> Option<Vec<u8>> {
        self.css.map(|css| css.as_bytes().to_vec())
    }

    fn login_url(&self) -> String {
        "http://127.0.0.1:8081/hs-login".into()
    }

    fn uploaded_headers(&self) -> Vec<(u64, Value)> {
        self.headers.clone()
    }

    fn registered(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.registry.entries(kind)
    }

    fn changed(&self, kind: CustomizeKind) -> Vec<Entry> {
        self.registry.changes(kind)
    }

    fn call(&self, entry: &Entry, role: &str, args: &[Value]) -> Option<Value> {
        entry.callback(role)?;
        if self.fault {
            return None;
        }
        match role {
            "active_callback" => Some(Value::Bool(false)),
            "to_json" => {
                let mut answer = vec![("label", text("Label: Width"))];
                for key in ["desktop", "mobile"] {
                    let setting = args[1].get_str(key).unwrap();
                    let held = |name| setting.get_str(name).unwrap().clone();
                    let link = format!("data-customize-setting-link=\"{}\"", text_of(&held("id")));
                    let entry = [("link", text(&link)), ("value", held("value"))];
                    let entry = entry.into_iter().chain([("default", held("default"))]);
                    answer.push((key, assoc(entry.collect())));
                }
                Some(assoc(answer))
            }
            _ if text_of(&args[0]) == "own_note[none]" => Some(text("<h3>A note</h3>")),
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
        uri: String::new(),
        rich: true,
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

/// The changeset 928 of `reference/customize/changesets.sql`, which holds
/// values kept inside an option and a mod.
fn nested_changeset() -> Changeset {
    let values = [
        ("own_group[title]", "Changed"),
        ("own_group[none]", "given"),
        ("own_opts[color]", "pink"),
    ];
    Changeset {
        id: 928,
        status: "draft".into(),
        date: "%date%".into(),
        time: 1_778_051_296,
        values: values
            .map(|(id, value)| (id.to_string(), text(value)))
            .to_vec(),
        editable: true,
        lock_user: None,
        autosaved: false,
    }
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
fn own2_registry() -> Registry {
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
    use CustomizeKind::{Control, Section, Setting};
    add(
        Section,
        "own_attrs",
        r#"{"title":"Own attributes","priority":5}"#,
        &[],
    );
    let settings = [
        ("own_group[title]", r#"{"default":"Group"}"#, false),
        ("own_group[size]", r#"{"default":3}"#, false),
        ("own_group[none]", r#"{"default":"dflt"}"#, false),
        (
            "own_opts[color]",
            r#"{"type":"option","default":"red"}"#,
            false,
        ),
        ("own_js", r#"{"default":"say \"hi\" & <b>go</b>"}"#, true),
        ("own_js_int", r#"{"default":4}"#, true),
        ("own_range", r#"{"default":5}"#, false),
        ("own_area", r#"{"default":"Lines"}"#, false),
        ("own_plain", r#"{"default":"p"}"#, false),
        ("own_given", r#"{"default":"g"}"#, false),
    ];
    for (id, json, script) in settings {
        let callbacks: &[(&str, u32)] = if script {
            &[("sanitize_js_callback", 3)]
        } else {
            &[]
        };
        add(Setting, id, json, callbacks);
    }
    let controls = [
        ("own_group[title]", r#""label":"Group title""#),
        (
            "own_group[size]",
            r#""type":"number","label":"Group size","input_attrs":{"min":1,"max":9,"step":2}"#,
        ),
        ("own_group[none]", r#""label":"Group none""#),
        ("own_opts[color]", r#""label":"Colour""#),
        (
            "own_js",
            r#""label":"Script value","input_attrs":{"placeholder":"Say \"x\" & <y>","class":"own-input","data-n":true}"#,
        ),
        ("own_js_int", r#""label":"Script int""#),
        (
            "own_range",
            r#""type":"range","label":"Range","input_attrs":{"min":0}"#,
        ),
        (
            "own_area",
            r#""type":"textarea","label":"Area","input_attrs":{"cols":20,"rows":3}"#,
        ),
        (
            "own_plain",
            r#""type":"textarea","label":"Area plain","input_attrs":{"maxlength":40}"#,
        ),
        (
            "own_given",
            r#""label":"Given value","input_attrs":{"value":"fixed"}"#,
        ),
    ];
    for (id, json) in controls {
        add(
            Control,
            id,
            &format!("{{\"section\":\"own_attrs\",{json}}}"),
            &[],
        );
    }
    registry
}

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

/// A registration of a test: its kind, id, arguments and callbacks.
type OwnRow<'a> = (CustomizeKind, &'a str, String, &'a [(&'a str, u32)]);

/// What `reference/customize/own-registrations.php` registers and changes in
/// the c48own3 variant.
fn own3_registry() -> Registry {
    let none: &[(&str, u32)] = &[];
    let render: &[(&str, u32)] = &[("render_callback", 1)];
    let to_json: &[(&str, u32)] = &[("to_json", 2)];
    let both = r#""settings":{"desktop":"own_desktop","mobile":"own_mobile"}"#;
    let named = |id: &str, args: &str| {
        let comma = if args.is_empty() { "" } else { "," };
        format!(r#"{{{args}{comma}"section":"own_named","label":"{id}"}}"#)
    };
    let mut rows: Vec<OwnRow> = vec![
        (
            Panel,
            "own_panel3",
            r#"{"title":"Own three","description":"About","type":"own-panel","json":{"badge":"New <b>&</b>"}}"#.into(),
            none,
        ),
        (
            Section,
            "own_upsell",
            r#"{"title":"More","priority":0,"type":"own-upsell","json":{"pro_url":"https://example.com/?a=1&b=2","id":"own_upsell"}}"#.into(),
            none,
        ),
        (Section, "own_named", r#"{"title":"Named","panel":"own_panel3"}"#.into(), none),
        (Section, "own_denied", r#"{"title":"Denied","capability":"manage_network"}"#.into(), none),
        (Section, "own_in_themes", r#"{"title":"In themes","panel":"themes"}"#.into(), none),
        (Setting, "own_desktop", r#"{"default":20}"#.into(), none),
        (Setting, "own_mobile", r#"{"default":"5"}"#.into(), none),
        (Setting, "own_tint", r##"{"default":"#ff0000"}"##.into(), none),
        (Setting, "own_shade", r#"{"default":""}"#.into(), none),
        (Setting, "own_picture", r#"{"default":"https://example.com/a.png"}"#.into(), none),
        (Setting, "own_file", "{}".into(), none),
        (Setting, "own_kind", r#"{"type":"own_storage","default":{"x":1}}"#.into(), none),
        (
            Control,
            "own_range[both]",
            format!(r#"{{"section":"own_named","label":"Width",{both},"type":"own-range","templated":true,"json":{{"units":["px","%"]}}}}"#),
            to_json,
        ),
        (
            Control,
            "own_tint",
            r##"{"section":"own_named","label":"Tint","class":"WP_Customize_Color_Control","type":"own-color","json":{"palette":["#000000","#ffffff"]}}"##.into(),
            none,
        ),
        (
            Control,
            "own_shade",
            r#"{"section":"own_named","label":"Shade","class":"WP_Customize_Color_Control","mode":"hue"}"#.into(),
            none,
        ),
        (
            Control,
            "own_picture",
            r#"{"section":"own_named","label":"Picture &amp; frame","class":"WP_Customize_Image_Control"}"#.into(),
            none,
        ),
        (
            Control,
            "own_file",
            r#"{"section":"own_named","label":"File","class":"WP_Customize_Upload_Control"}"#.into(),
            none,
        ),
        (
            Control,
            "own_note[none]",
            r#"{"section":"title_tagline","label":"A note","settings":[],"type":"own-note"}"#.into(),
            render,
        ),
    ];
    let plain = [
        ("own_plain_both", both.to_string()),
        ("own_plain_list", r#""settings":["own_desktop"]"#.into()),
        (
            "own_plain_none",
            r#""settings":[],"type":"checkbox""#.into(),
        ),
        (
            "own_plain_radio",
            format!(r#"{both},"type":"radio","choices":{{"a":"A"}}"#),
        ),
        (
            "own_plain_select",
            format!(r#"{both},"type":"select","choices":{{"a":"A"}}"#),
        ),
        ("own_plain_area", format!(r#"{both},"type":"textarea""#)),
        (
            "own_plain_pages",
            format!(r#"{both},"type":"dropdown-pages""#),
        ),
        ("own_no_setting", String::new()),
        (
            "own_one_missing",
            r#""settings":{"default":"own_tint","other":"own_gone"}"#.into(),
        ),
        (
            "own_other_kind",
            r#""settings":"own_kind","type":"hidden""#.into(),
        ),
    ];
    for (id, args) in &plain {
        rows.push((Control, id, named(id, args), none));
    }
    for (id, section) in [
        ("own_no_section", "own_gone"),
        ("own_in_denied", "own_denied"),
    ] {
        let args = format!(r#"{{"settings":"own_tint","section":"{section}","label":"{id}"}}"#);
        rows.push((Control, id, args, none));
    }
    let mut registry = Registry::default();
    for (kind, id, json, callbacks) in rows {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let callbacks = callbacks
            .iter()
            .map(|(role, number)| (role.to_string(), *number));
        let callbacks: Vec<_> = callbacks.collect();
        registry
            .add("theme", (kind, id, &args, &callbacks))
            .unwrap();
    }
    for (kind, id, json) in [
        (Setting, "blogname", r#"{"transport":"postMessage"}"#),
        (Setting, "blogdescription", r#"{"transport":"postMessage"}"#),
        (Control, "blogname", r#"{"priority":3}"#),
        (Control, "blogname", r#"{"label":"Name & <b>all</b>"}"#),
        (
            Control,
            "blogdescription",
            r#"{"section":"own_named","description":"Say <em>it</em>"}"#,
        ),
        (
            Section,
            "title_tagline",
            r#"{"title":"Identity &amp; more","priority":130}"#,
        ),
        (
            Section,
            "static_front_page",
            r#"{"description":"","panel":"own_panel3"}"#,
        ),
    ] {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        registry.change("theme", (kind, id, &args)).unwrap();
    }
    registry
}

fn upload_url(file: &str) -> String {
    format!("http://127.0.0.1:8081/wp-content/uploads/2026/05/{file}")
}

/// The custom headers of `reference/customize/uploads.sql` for Twenty
/// Twenty-One, as PHP lists them.
pub(crate) fn uploads() -> Vec<(u64, Value)> {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let image =
        |id: i64, file: &str, alt: &str, parent: Value, size: Option<(i64, i64)>, stamp: &str| {
            let url = text(&upload_url(file));
            let mut data = vec![
                (key("attachment_id"), Value::Int(id)),
                (key("url"), url.clone()),
                (key("thumbnail_url"), url),
                (key("alt_text"), text(alt)),
                (key("attachment_parent"), parent),
            ];
            if let Some((width, height)) = size {
                data.push((key("width"), Value::Int(width)));
                data.push((key("height"), Value::Int(height)));
            }
            data.push((key("timestamp"), text(stamp)));
            (id.cast_unsigned(), Value::Array(data))
        };
    vec![
        image(
            951,
            "crop-one.jpg",
            "First crop",
            Value::Int(905),
            Some((1000, 250)),
            "1778000000",
        ),
        image(
            952,
            "crop-two.jpg",
            "",
            Value::Int(905),
            Some((900, 200)),
            "",
        ),
        image(955, "crop-bare.jpg", "", text(""), None, ""),
    ]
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
        "c48own2" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.own2 = true;
            site.registry = own2_registry();
            site.mods.insert(
                "own_group",
                assoc(vec![
                    ("title", text("Stored <b>title</b>")),
                    ("size", Value::Int(7)),
                ]),
            );
            site
        }
        "c48own3" => {
            let mut site = Fake::new("twentytwentyfive", "Twenty Twenty-Five");
            site.registry = own3_registry();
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
        "c48tt1up" | "c48tt1upcur" => {
            let mut site = variant("c48tt1head");
            site.library = true;
            site.headers = uploads();
            if name == "c48tt1upcur" {
                site.mods
                    .insert("header_image", text(&upload_url("crop-one.jpg")));
            }
            site
        }
        _ => {
            let site = classic
                .with("custom-background", background())
                .with("custom-logo", logo(name == "c48tt1logo"));
            match name {
                "c48tt1head" | "c48tt1up" | "c48tt1upcur" => site.with(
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
        let (name, opened) = f[0].split_once(':').unwrap_or((f[0], ""));
        let site = variant(name);
        let inputs = Inputs {
            changeset: (!opened.is_empty()).then(nested_changeset),
            uuid: match opened {
                "" => "%uuid%".into(),
                _ => "aaaaaaaa-0000-4000-8000-000000000008".into(),
            },
            ..inputs()
        };
        let shown = pane(&site, &inputs).unwrap();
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
    assert_eq!(golden.lines().count(), 27);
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

/// What cannot be shown is left out alone, and the rest of the screen is
/// served.
#[test]
fn a_registration_that_cannot_be_shown_is_left_out() {
    let served = |extra: &[Row]| {
        let mut all = vec![SECTION, SETTING, CONTROL];
        all.extend_from_slice(extra);
        script(&with(registry(&all))).unwrap()
    };
    let none: &'static [(&'static str, u32)] = &[];
    let control = "c[\"c1\"] = ";
    let plain = served(&[]);
    assert!(plain.contains(control));
    // An entry with the id of core's only presents core's.
    for (extra, shown) in [
        (
            (Setting, "blogname", "{}", none),
            "s[\"blogname\"] = {\"value\":\"HyScribe Default Install\"",
        ),
        (
            (Panel, "themes", r#"{"title":"T"}"#, none),
            "\"title\":\"Twenty Twenty-Five\"",
        ),
        (
            (Section, "colors", r#"{"title":"Paint"}"#, none),
            "\"title\":\"Paint\"",
        ),
        (
            (Control, "blogname", r#"{"label":"Name"}"#, none),
            "\"label\":\"Name\"",
        ),
    ] {
        let page = served(&[extra]);
        assert!(
            page.contains(shown) && page.contains(control),
            "{}",
            extra.1
        );
        let script = |page: &str, line: &str| page.lines().filter(|l| l.starts_with(line)).count();
        for line in ["s[\"blogname\"]", "c[\"blogname\"]"] {
            assert_eq!(script(&page, line), 1, "{}", extra.1);
        }
    }
    // Attributes that could break out of the tag, that have no name or no
    // text, and what is no list of attributes.
    for args in [
        r#"{"section":"s1","input_attrs":{"a\" onfocus=\"x":"b"}}"#,
        r#"{"section":"s1","input_attrs":{"":"b"}}"#,
        r#"{"section":"s1","input_attrs":{"a":["b"]}}"#,
        r#"{"section":"s1","input_attrs":"a"}"#,
    ] {
        assert_eq!(served(&[(Control, "c1", args, none)]), plain, "{args}");
    }
    // A callback that does not answer prints nothing.
    let render: &'static [(&'static str, u32)] = &[("render_callback", 1)];
    let args = r#"{"section":"s1","type":"own"}"#;
    let mut broken = with(registry(&[SECTION, SETTING, (Control, "c1", args, render)]));
    assert!(script(&broken).unwrap().contains("Custom "));
    broken.fault = true;
    assert!(
        script(&broken)
            .unwrap()
            .contains("customize-control-own\\\"\\u003E\\u003C/li\\u003E")
    );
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
    site.headers = uploads();
    assert!(script(&site).is_some(), "uploaded headers");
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
    // So is one that a single control reads: the video, the background and
    // the header image each leave the pane out.
    for (id, control) in [("903", "video"), ("904", "background"), ("905", "header")] {
        let mut site = variant("c48tt1med");
        site.unported_for.push(id);
        assert!(script(&site).is_none(), "an unported {control}");
    }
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
    use hyscribe_admin::menu::MenuUser;
    use hyscribe_ext::ThemeCall;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let mods = r#"INSERT INTO wp_options (option_name, option_value) VALUES ('theme_mods_hyscribe-theme', 'a:1:{s:4:"mine";s:1:"x";}'), ('theme_mods_other', 's:1:"x";');
        INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (905, '_wp_attachment_is_custom_header', 'hyscribe-theme'), (903, '_wp_attached_file', '2026/05/Pair.png'), (904, '_wp_attached_file', '2026/05/pair.png');"#;
    let media = include_str!("../../../../../reference/customize/media.sql");
    let headers = include_str!("../../../../../reference/customize/uploads.sql")
        .split_once("-- cleanup")
        .unwrap()
        .0
        .replace("'twentytwentyone'", "'hyscribe-theme'")
        .replace("last_used_twentytwentyone", "last_used_hyscribe-theme");
    let mods = format!(
        "{mods}{}{headers}",
        media.split_once("-- cleanup").unwrap().0
    );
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
        let listed = env.uploaded_headers();
        // The ones of its own theme that are public, by ID, as PHP lists them.
        let ids: Vec<u64> = listed.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, [905, 951, 952, 955]);
        assert_eq!(listed[1..], uploads()[..]);
        assert!(env.has_pages());
        assert!(env.dropdown_pages("n", "2").contains("Sample Page"));
        assert!(env.support_args("custom-header") == Value::Bool(false));
        // The menu's Customize, Header and Background follow these.
        assert!(MenuUser::customizes(&admin) && admin.theme_supports("custom-logo"));
        assert!(!admin.theme_supports("custom-header"));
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
        assert_eq!(env.attachment_js(&Value::Int(901)), Fetched::Found(found));
        let uploads = "wp-content/uploads/2026/05/icon.png";
        for url in [
            format!("http://127.0.0.1:8081/{uploads}"),
            format!("https://127.0.0.1:8081/{uploads}"),
            "2026/05/ICON.png".to_string(),
        ] {
            assert_eq!(env.attachment_id(&url), 901, "{url}");
        }
        assert_eq!(env.attachment_id("http://127.0.0.1:8081/elsewhere.jpg"), 0);
        // Of files whose names differ in case alone, the one named.
        assert_eq!(env.attachment_id("2026/05/Pair.png"), 903);
        assert_eq!(env.attachment_id("2026/05/pair.png"), 904);
        assert!(!env.dirty("blogname"));
        // What the theme registers once the manager's hook has run.
        assert!(env.registered(CustomizeKind::Section).is_empty());
        site.running
            .as_ref()
            .unwrap()
            .request
            .action("customize_register", &[]);
        let sections = env.registered(CustomizeKind::Section);
        assert_eq!(sections.len(), 3);
        assert!(env.call(&sections[0], "active_callback", &[]).is_some());
        assert!(env.call(&sections[0], "render_callback", &[]).is_none());
        let panels = env.registered(CustomizeKind::Panel);
        assert!(env.call(&panels[0], "active_callback", &[]).is_none());
        // A setting's script value goes through its own callback, a setting
        // without one keeps the value, and so does one that is not the theme's.
        let settings = env.registered(CustomizeKind::Setting);
        let setting = |id: &str| settings.iter().find(|entry| entry.id == id).unwrap();
        assert!(env.owns_option(setting("ext_note")));
        assert!(!env.owns_option(setting("hyscribe_plain")));
        for (id, kept) in [("ext_note", Store::Option), ("hyscribe_text", Store::Mod)] {
            let Posted::Known { store, .. } = env.posted(id, &text("a")) else {
                panic!("{id}");
            };
            assert_eq!(store, kept, "{id}");
        }
        assert_eq!(
            env.js_value(setting("hyscribe_text"), text("a")),
            text("a10")
        );
        assert_eq!(
            env.js_value(setting("hyscribe_plain"), text("a")),
            text("a")
        );
        let own = registry(&[(Setting, "unknown", "{}", &[("sanitize_js_callback", 1)])])
            .entries(Setting)
            .remove(0);
        assert_eq!(env.js_value(&own, text("a")), text("a"));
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
            assert!(env.uploaded_headers().is_empty() && !env.has_pages());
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
        let own = registry(&[(Setting, "own", "{}", &[("sanitize_js_callback", 1)])])
            .entries(Setting)
            .remove(0);
        assert_eq!(env.js_value(&own, text("a")), text("a"));
    })
    .await
    .unwrap();
}

/// A changeset is found by its UUID, with who holds it and their avatar.
#[tokio::test(flavor = "multi_thread")]
async fn the_admin_finds_a_changeset_and_who_holds_it() {
    use super::env::Changesets as _;
    const UUID: &str = "11111111-2222-4333-8444-555555555555";
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let rows = format!(
        "INSERT INTO wp_users (ID, user_login, user_email, display_name) \
         VALUES (990, 'holder', 'holder@example.org', 'Holder'); \
         INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, post_name, to_ping, pinged, \
         post_content_filtered, post_type) VALUES (9801, 1, '2026-11-01 10:00:00', \
         '2026-11-01 10:00:00', '{{}}', '', '', 'draft', '{UUID}', '', '', '', \
         'customize_changeset'); \
         INSERT INTO wp_postmeta (post_id, meta_key, meta_value) \
         VALUES (9801, '_edit_lock', '9999999999:990');"
    );
    let (site, _, _) = crate::admin::tests::themed_site(dir.path(), &rows).await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
        reads.act_as(1, Vec::new());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = crate::admin::Admin::new(&reads, &site, user);
        assert!(admin.changeset("none").is_none());
        let found = admin.changeset(UUID).unwrap();
        assert_eq!((found.id, found.status.as_str()), (9801, "draft"));
        assert!(found.editable && !found.autosaved);
        let holder = found.lock_user.unwrap();
        assert_eq!(holder.get_str("id"), Some(&Value::Int(990)));
        assert_eq!(holder.get_str("name"), Some(&text("Holder")));
        let avatar = holder.get_str("avatar").unwrap().to_php_string();
        assert!(String::from_utf8(avatar).unwrap().contains("?s=128&"));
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
    let held = changes(&[("nav_menu[01]", text("x"))]);
    assert!(opened(&site, held).is_none());
    // A block theme has no widget settings; a classic one whose panel is not
    // shown has one that cannot be.
    let widgets = || changes(&[("sidebars_widgets[sidebar-1]", assoc(vec![]))]);
    assert!(opened(&site, widgets()).is_some());
    assert!(opened(&variant("c48tt1"), widgets()).is_none());
}

/// A schedule has passed only when its time is before now.
#[test]
fn a_schedule_has_passed_before_now_only() {
    let at = |status: &str, time: i64| Changeset {
        status: status.into(),
        time,
        ..changes(&[])
    };
    assert!(super::lapsed(&at("future", 99), 100));
    assert!(!super::lapsed(&at("future", 100), 100));
    assert!(!super::lapsed(&at("future", 101), 100));
    assert!(!super::lapsed(&at("draft", 99), 100));
}

/// The values a changeset holds are `unsanitized_post_values()`': a theme
/// mod of the active stylesheet by its bare id, others by theirs, a later
/// value over an earlier one, and none for an entry with no value.
#[test]
fn a_changeset_s_values_are_read_as_php_reads_them() {
    let read = |json: &str| super::env::saved_values(json.as_bytes(), "twentytwentyfive");
    let pair = |id: &str, value: Value| (id.to_string(), value);
    let json = r#"{
        "twentytwentyfive::own_text":{"value":"a","type":"theme_mod"},
        "twentytwentyone::own_text":{"value":"other theme","type":"theme_mod"},
        "twentytwentyfive::":{"value":"no id","type":"theme_mod"},
        "plain":{"value":"no namespace","type":"theme_mod"},
        "blogname":{"value":"opt","type":"option"},
        "nothing":{"type":"option"},
        "twentytwentyfive::own_text ":{"value":"b","type":"theme_mod"},
        "blogname ":{"value":"x","type":"option"}
    }"#;
    assert_eq!(
        read(json),
        [
            pair("own_text", text("a")),
            pair("blogname", text("opt")),
            pair("own_text ", text("b")),
            pair("blogname ", text("x")),
        ]
    );
    // A theme mod's bare id can meet another setting's: the later value is
    // kept where the id first stood.
    let twice = r#"{
        "a":{"value":1,"type":"option"},
        "b":{"value":3,"type":"option"},
        "twentytwentyfive::a":{"value":2,"type":"theme_mod"},
        "":{"value":4,"type":"theme_mod"}
    }"#;
    assert_eq!(
        read(twice),
        [pair("a", Value::Int(2)), pair("b", Value::Int(3))]
    );
    assert!(read("not json").is_empty() && read("[]").is_empty());
}

/// What a site stores for a mod that is a theme's, as a stored theme mod
/// shows, and `has_pages` and the library through the changeset's view.
#[test]
fn the_previewed_site_answers_as_the_site_does() {
    let mut site = variant("c48tt1med");
    site.pages = false;
    site.library = true;
    let previewed = super::preview::Previewed {
        inner: &site,
        preview: super::preview::Preview::default(),
    };
    assert!(!previewed.has_pages());
    let menus = previewed.menus(&HashMap::new(), &Changes::default());
    assert_eq!(menus.data, "the site's menus");
    assert!(previewed.widgets(&[], ("", false)).is_none());
    // What a changeset's value makes of a setting is the site's own answer.
    let value = text("Posted");
    let posted = previewed.posted("blogname", &value);
    assert_eq!(posted, site.posted("blogname", &value));
    assert!(matches!(posted, Posted::Known { .. }));
    assert!(!site.dirty("blogname"));
    let found = previewed.attachment(905).unwrap();
    assert_eq!((found.mime.as_str(), found.size), ("image/jpeg", 21_000));
    assert!(previewed.attachment(1).is_none());
    site.pages = true;
    let previewed = super::preview::Previewed {
        inner: &site,
        preview: super::preview::Preview::default(),
    };
    assert!(previewed.has_pages());
}

/// A setting stored as an option the extension does not own is left out,
/// neither shown nor stored.
#[test]
fn an_option_the_extension_does_not_own_is_left_out() {
    let rows: [Row; 1] = [(Setting, "default_role", r#"{"type":"option"}"#, &[])];
    let mut site = with(registry(&rows));
    assert!(script(&site).unwrap().contains("default_role"));
    site.no_options = true;
    assert!(!script(&site).unwrap().contains("default_role"));
}

/// A control's id is escaped where a theme's text enters its markup.
#[test]
fn a_control_s_id_is_escaped_in_its_markup() {
    use super::controls::{Attrs, Field, dropdown_pages, radio};
    let attrs = Attrs::default();
    let field = Field {
        id: "x\"><b>",
        kind: "radio",
        label: "L",
        description: "d",
        value: "",
        link: Some("x"),
        attrs: &attrs,
    };
    for markup in [
        radio(&field, &[("a", "A")]),
        dropdown_pages(&field, "", true),
    ] {
        assert!(!markup.contains("x\"><b>"), "{markup}");
        assert!(markup.contains("x&quot;&gt;&lt;b&gt;"), "{markup}");
    }
}

/// The Additional CSS is the post the theme mod names, over the one named
/// after the theme.
#[tokio::test(flavor = "multi_thread")]
async fn the_additional_css_is_the_theme_mod_s_post() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let css = include_str!("../../../../../reference/customize/css.sql")
        .split_once("-- cleanup")
        .unwrap()
        .0
        .replace("'twentytwentyone'", "'hyscribe-theme'");
    let named = b"body { margin: 0; }".to_vec();
    let kept = b"a { color: red; }\n/* it's \"quoted\" & </style> */".to_vec();
    for (id, content) in [
        (911, kept),
        (0, named.clone()),
        (-5, named),
        (-1, Vec::new()),
    ] {
        let sql = format!(
            "{css} INSERT INTO wp_options (option_name, option_value) VALUES \
            ('theme_mods_hyscribe-theme', 'a:1:{{s:18:\"custom_css_post_id\";i:{id};}}');"
        );
        let (site, _, _) = crate::admin::tests::themed_site(dir.path(), &sql).await;
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
            reads.act_as(1, Vec::new());
            let user = reads.reads.wait(site.db.user(1)).unwrap();
            let admin = crate::admin::Admin::new(&reads, &site, user);
            let env: &dyn Env = &admin;
            assert_eq!(env.custom_css("hyscribe-theme"), Some(content), "{id}");
        })
        .await
        .unwrap();
    }
}

/// A changeset is autosaved where its user has an autosave of it.
#[tokio::test(flavor = "multi_thread")]
async fn a_changeset_is_autosaved_for_its_user_alone() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let add = include_str!("../../../../../reference/customize/changesets.sql")
        .split_once("-- cleanup")
        .unwrap()
        .0;
    for (change, autosaved) in [
        ("ID = 931", true),
        ("post_author = 2", false),
        ("post_parent = 929", false),
    ] {
        let sql = format!("{add} UPDATE wp_posts SET {change} WHERE ID = 931;");
        let (site, _, _) = crate::admin::tests::themed_site(dir.path(), &sql).await;
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let mut reads = crate::login::LoginReads::new(&site, handle, crate::now());
            reads.act_as(1, Vec::new());
            let user = reads.reads.wait(site.db.user(1)).unwrap();
            let admin = crate::admin::Admin::new(&reads, &site, user);
            let changesets: &dyn super::env::Changesets = &admin;
            let opened = changesets.changeset("aaaaaaaa-0000-4000-8000-000000000010");
            assert_eq!(opened.unwrap().autosaved, autosaved, "{change}");
        })
        .await
        .unwrap();
    }
}

/// A stored address no attachment has shows none, not the default one, and
/// only a background or a header is looked up by its address.
#[test]
fn an_address_s_attachment_is_looked_up_for_the_controls_that_do() {
    let control = |site: &Fake, id: &str| {
        let start = format!("c[\"{id}\"] = ");
        let script = script(site).unwrap();
        let line = script.lines().find(|line| line.starts_with(&start));
        line.unwrap().to_string()
    };
    let mut site = variant("c48tt1bgdef");
    let elsewhere = text("http://example.com/elsewhere.jpg");
    site.mods.insert("background_image", elsewhere);
    let background = control(&site, "background_image");
    assert!(background.contains("\"attachment\":null"), "{background}");
    let mut site = variant("c48icon");
    let wall = "http://127.0.0.1:8081/wp-content/uploads/2026/05/wall.jpg";
    site.options.insert("site_icon", wall);
    let icon = control(&site, "site_icon");
    assert!(icon.contains("\"attachment\":null"), "{icon}");
}

/// A control's input attributes may be named by a number, and one whose name
/// is not text is left out.
#[test]
fn input_attributes_are_named_by_numbers_or_by_text() {
    let attrs = |name: Option<Key>| {
        let mut registry = registry(&[SECTION, SETTING]);
        let mut args = vec![("section", text("s1"))];
        if let Some(name) = name {
            args.push(("input_attrs", Value::Array(vec![(name, text("v"))])));
        }
        registry
            .add("theme", (Control, "c1", &assoc(args), &[]))
            .unwrap();
        script(&with(registry)).unwrap()
    };
    let plain = attrs(None);
    assert_ne!(attrs(Some(Key::Int(5))), plain);
    assert_eq!(attrs(Some(Key::String(b"a\xff".to_vec()))), plain);
}

/// A setting inside a stored mod takes its default where the mod is not
/// stored or is no array, and its value where the key is set.
#[test]
fn a_setting_inside_a_mod_reads_its_keys() {
    let value = |site: &Fake, id: &str| {
        let shown = script(site).unwrap();
        let start = format!("s[\"{id}\"] = ");
        let line = shown.lines().find(|line| line.starts_with(&start));
        line.unwrap().to_string()
    };
    let mut site = variant("c48own2");
    assert!(value(&site, "own_group[title]").contains("Stored"));
    assert!(value(&site, "own_group[none]").contains("\"value\":\"dflt\""));
    site.mods.insert("own_group", text("not an array"));
    assert!(value(&site, "own_group[title]").contains("\"value\":\"Group\""));
    site.mods.remove("own_group");
    assert!(value(&site, "own_group[title]").contains("\"value\":\"Group\""));
}

/// What a changeset's value makes of a setting kept as a theme mod.
#[test]
fn a_posted_theme_mod_is_kept_as_one() {
    let site = variant("c48tt1med");
    let posted = site.posted("background_color", &text("ff0000"));
    let known = Posted::Known {
        store: Store::Mod,
        name: "background_color".into(),
        value: Some(text("ff0000")),
    };
    assert_eq!(posted, known);
}

/// The section of the menus' locations says how many the theme has.
#[test]
fn the_locations_are_counted() {
    let site = variant("c48css");
    for (count, title, said) in [
        (1, "View Location", "display menus in one location."),
        (2, "View All Locations", "display menus in 2 locations."),
    ] {
        let places = (0..count).map(|at| (format!("place-{at}"), "Place".to_string()));
        let shown = Customized {
            registered: places.collect(),
            ..Customized::default()
        };
        let panel = super::menus::panel(&site, &shown, &super::own::Last::default());
        let locations = &panel.sections[0].item;
        assert_eq!(locations.id, "menu_locations");
        assert_eq!(locations.json.get_str("title"), Some(&text(title)));
        let described = text_of(locations.json.get_str("description").unwrap());
        assert!(described.contains(said), "{described}");
    }
}

/// The widgets' controls are numbered after the last of the menus'.
#[test]
fn the_pane_knows_its_last_control() {
    let mut site = variant("c48css");
    site.locations = vec!["one", "two", "three"];
    let shown = pane(&site, &inputs()).unwrap();
    let (_, controls) = shown.script.split_once("(function ( c ){").unwrap();
    assert!(controls.contains("nav_menu_locations[three]"), "{controls}");
    let numbers = controls.split("\"instanceNumber\":").skip(1);
    let numbers = numbers.map(|rest| {
        let mut parts = rest.split(|digit: char| !digit.is_ascii_digit());
        parts.next().unwrap().parse::<i64>().unwrap()
    });
    assert_eq!(numbers.max(), Some(shown.controls));
}

/// A location registered without a name has no title over its menus.
#[test]
fn a_location_without_a_name_has_no_title() {
    let site = variant("c48css");
    for (label, titled) in [("Place", true), ("", false)] {
        let shown = Customized {
            registered: vec![("place".to_string(), label.to_string())],
            ..Customized::default()
        };
        let panel = super::menus::panel(&site, &shown, &super::own::Last::default());
        let id = "nav_menu_locations[place]";
        let control = panel.controls.iter().find(|control| control.id == id);
        let markup = text_of(control.unwrap().json.get_str("content").unwrap());
        assert!(markup.contains("create-menu"), "{markup}");
        assert_eq!(
            markup.contains("customize-control-title"),
            titled,
            "{markup}"
        );
    }
}

/// Core's sections and controls are presented as a theme changes them: one
/// whose section is not there is not shown, and what a control of the theme's
/// adds to the page is added once.
#[test]
fn core_s_entries_follow_a_theme_s_changes() {
    let sections = |site: &Fake| {
        let script = script(site).unwrap();
        let main = script.split("var _wpCustomizeSettings = ").nth(1).unwrap();
        let main = main.split(";\n").next().unwrap();
        let main = hyscribe_phpser::json_decode(main.as_bytes()).unwrap();
        main.get_str("sections").unwrap().clone()
    };
    let of = |sections: &Value, id: &str, key: &str| {
        let section = sections.get_str(id).unwrap();
        section.get_str(key).unwrap().clone()
    };
    let core = with(Registry::default());
    let plain = sections(&core);
    let hidden = "description_hidden";
    assert_eq!(of(&plain, "title_tagline", hidden), Value::Bool(false));
    assert_eq!(
        of(&plain, "installed_themes", "instanceNumber"),
        Value::Int(1)
    );
    let mut own = registry(&[SECTION, SETTING]);
    let class = r#"{"section":"s1","class":"WP_Customize_Media_Control"}"#;
    let control = hyscribe_phpser::json_decode(class.as_bytes()).unwrap();
    own.add("theme", (Control, "c1", &control, &[])).unwrap();
    for (kind, id, json) in [
        (Section, "title_tagline", r#"{"description_hidden":true}"#),
        (Control, "blogdescription", r#"{"section":"nowhere"}"#),
        (Control, "blogname", r#"{"section":"s1"}"#),
    ] {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        own.change("theme", (kind, id, &args)).unwrap();
    }
    let mut site = with(own);
    site.shelves = vec!["one", "two"];
    let changed = sections(&site);
    assert_eq!(of(&changed, "title_tagline", hidden), Value::Bool(true));
    // The sidebars' sections are made before the themes' one.
    assert_eq!(
        of(&changed, "installed_themes", "instanceNumber"),
        Value::Int(3)
    );
    let shown = pane(&site, &inputs()).unwrap();
    assert!(shown.script.contains("c[\"blogname\"] = "));
    assert!(shown.script.contains("c[\"c1\"] = "));
    assert!(!shown.script.contains("c[\"blogdescription\"] = "));
    let enqueues = pane(&core, &inputs()).unwrap().enqueues;
    assert!(enqueues.contains(&Enqueue::Media));
    assert_eq!(shown.enqueues, enqueues);
}

/// A theme's control of a class of core's adds to the page what the class
/// does, where no control of core's has.
#[test]
fn a_control_s_class_enqueues_its_scripts() {
    let enqueues = |class: &str| {
        let mut own = registry(&[SECTION, SETTING]);
        let json = format!(r#"{{"section":"s1","class":"{class}"}}"#);
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        own.add("theme", (Control, "c1", &args, &[])).unwrap();
        let mut site = with(own);
        site.denied.push("manage_options");
        pane(&site, &inputs()).unwrap().enqueues
    };
    let plain = enqueues("WP_Customize_Control");
    assert!(!plain.contains(&Enqueue::Media));
    let views = Enqueue::Script("customize-views");
    for (class, added) in [
        ("WP_Customize_Media_Control", vec![Enqueue::Media]),
        ("WP_Customize_Upload_Control", vec![Enqueue::Media]),
        ("WP_Customize_Image_Control", vec![Enqueue::Media]),
        (
            "WP_Customize_Cropped_Image_Control",
            vec![views, Enqueue::Media],
        ),
    ] {
        let expected = [plain.clone(), added].concat();
        assert_eq!(enqueues(class), expected, "{class}");
    }
}

/// A media control with no setting shows no value.
#[test]
fn a_media_control_without_a_setting_has_no_value() {
    let mut own = registry(&[SECTION]);
    let json = r#"{"section":"s1","class":"WP_Customize_Media_Control","settings":[]}"#;
    let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    own.add("theme", (Control, "c1", &args, &[])).unwrap();
    let shown = script(&with(own)).unwrap();
    assert!(shown.contains("c[\"c1\"] = "));
    assert!(shown.contains("canUpload"));
}

/// Without `edit_theme_options` the pane has no widgets.
#[test]
fn the_widgets_are_for_who_may_edit_theme_options() {
    let mut site = variant("c48css");
    site.denied.push("edit_theme_options");
    assert!(pane(&site, &inputs()).unwrap().widgets.is_none());
}

/// A previewed location is laid over the theme's mods, stored or not, and a
/// read that fails while the preview is shown fails the request.
#[tokio::test(flavor = "multi_thread")]
async fn a_previewed_location_is_read_as_a_mod() {
    use crate::admin::Admin;
    use hyscribe_admin::posts::PostsSite;
    const MODS: &str = "theme_mods_twentytwentyfive";
    let writer = crate::admin::saves::tests::writer().await;
    let mut write = writer.begin().await.unwrap();
    write.fail_after(0);
    let failed = write.option_value("home").await.unwrap_err();
    let site = crate::tests::oracle_site().await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    let changes = Changes {
        locations: vec![("primary".to_string(), Value::Int(7))],
        ..Changes::default()
    };
    let laid = |site: &crate::Site, failed: Option<hyscribe_db::DbError>| {
        let handle = tokio::runtime::Handle::current();
        let reads = crate::login::LoginReads::new(site, handle, crate::now());
        let admin = Admin::new(&reads, site, hyscribe_model::User::default());
        let options = HashMap::from([("blogname".to_string(), Value::Int(9))]);
        let mods = super::menus::previewing(&admin, (&options, &changes), |admin| {
            failed
                .into_iter()
                .for_each(|err| admin.reads.reads.fail(err));
            assert_eq!(PostsSite::option(admin, "blogname"), Some(b"9".to_vec()));
            PostsSite::option(admin, MODS)
        });
        let mods = hyscribe_phpser::unserialize(&mods.unwrap()).unwrap();
        (mods, reads.reads.finish().is_err())
    };
    let location = |mods: &Value| mods.get_path(&["nav_menu_locations", "primary"]).cloned();
    tokio::task::block_in_place(|| {
        Arc::make_mut(&mut site.options).insert(MODS.into(), b"a:1:{s:1:\"k\";i:1;}".to_vec());
        let (mods, ended) = laid(&site, None);
        assert_eq!((location(&mods), ended), (Some(Value::Int(7)), false));
        assert_eq!(mods.get_str("k"), Some(&Value::Int(1)));
        Arc::make_mut(&mut site.options).remove(MODS);
        let (mods, ended) = laid(&site, Some(failed));
        assert_eq!((location(&mods), ended), (Some(Value::Int(7)), true));
    });
}

/// What a theme sets as the `json` of a control of core's is part of that
/// control's JSON in the pane.
#[test]
fn a_theme_s_json_for_a_core_control_reaches_the_pane() {
    let mut own = Registry::default();
    let args = r#"{"json":{"own_marker":"yes"}}"#;
    let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
    own.change("theme", (Control, "blogname", &args)).unwrap();
    let shown = script(&with(own)).unwrap();
    assert!(shown.contains("own_marker"));
    assert!(
        !script(&with(Registry::default()))
            .unwrap()
            .contains("own_marker")
    );
}

/// `customize_refresh_nonces` returns the 6 base nonces plus `update-widget`
/// (on classic themes only) and `customize-menus` (when `edit_theme_options`),
/// and runs extension callbacks on `customize_refresh_nonces` at their priority.
#[tokio::test(flavor = "multi_thread")]
async fn refresh_nonces_filters_core_and_extension_nonces() {
    use std::sync::Mutex;

    use hyscribe_model::hooks::{Dispatch, scoped};

    use crate::admin::Admin;

    struct Hook {
        priority: i32,
        seen: Mutex<Vec<(Vec<String>, Vec<Value>)>>,
    }
    impl Dispatch for Hook {
        fn attached(&self, hook: &str) -> bool {
            hook == "customize_refresh_nonces"
        }

        fn filter(&self, _: &str, mut value: Value, args: &[Value]) -> Value {
            let keys: Vec<String> = value
                .as_array()
                .unwrap_or_default()
                .iter()
                .map(|(k, _)| String::from_utf8(k.to_php_string()).unwrap())
                .collect();
            self.seen.lock().unwrap().push((keys, args.to_vec()));
            hyscribe_phpser::wp_array_set(&mut value, &["ext"], text("ok"));
            value
        }

        fn filtering(
            &self,
            hook: &str,
            value: Value,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>, Value) -> Value,
        ) -> Value {
            let value = core(Some(self.priority), value);
            let value = self.filter(hook, value, args);
            core(None, value)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }

    let keys_of = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|(k, _)| String::from_utf8(k.to_php_string()).unwrap())
            .collect()
    };
    let base = || assoc(vec![("save", text("s"))]);
    assert_eq!(keys_of(&super::filter_nonces(base(), None, None)), ["save"]);
    assert_eq!(
        keys_of(&super::filter_nonces(
            base(),
            Some(text("w")),
            Some(text("m"))
        )),
        ["save", "update-widget", "customize-menus"]
    );
    for (priority, seen_keys, out_keys) in [
        (
            5,
            vec!["save"],
            vec!["save", "ext", "update-widget", "customize-menus"],
        ),
        (
            10,
            vec!["save"],
            vec!["save", "ext", "update-widget", "customize-menus"],
        ),
        (
            11,
            vec!["save", "update-widget", "customize-menus"],
            vec!["save", "update-widget", "customize-menus", "ext"],
        ),
    ] {
        let hook = Arc::new(Hook {
            priority,
            seen: Mutex::default(),
        });
        let dispatch: Arc<dyn Dispatch> = hook.clone();
        let out = scoped(&dispatch, || {
            super::filter_nonces(base(), Some(text("w")), Some(text("m")))
        });
        assert_eq!(keys_of(&out), out_keys, "priority {priority}");
        let seen = hook.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0, seen_keys, "priority {priority}");
        assert_eq!(seen[0].1, [Value::Null]);
    }

    let site = crate::tests::oracle_site().await;
    let handle = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| {
        let mut reads = crate::login::LoginReads::new(&site, handle.clone(), crate::now());
        reads.act_as(1, b"tok".to_vec());
        let user = reads.reads.wait(site.db.user(1)).unwrap();
        let admin = Admin::new(&reads, &site, user);
        let json = super::refresh_nonces(&admin);
        let parsed = hyscribe_phpser::json_decode(&json).unwrap();
        assert_eq!(parsed.get_str("success"), Some(&Value::Bool(true)));
        let data = parsed.get_str("data").unwrap();
        assert_eq!(
            keys_of(data),
            [
                "save",
                "preview",
                "switch_themes",
                "dismiss_autosave_or_lock",
                "override_lock",
                "trash",
                "customize-menus",
            ]
        );
        // Without `edit_theme_options`, neither `update-widget` nor `customize-menus`.
        let mut guest_reads = crate::login::LoginReads::new(&site, handle, crate::now());
        guest_reads.act_as(0, Vec::new());
        let guest = Admin::new(&guest_reads, &site, hyscribe_model::User::default());
        let guest_json = super::refresh_nonces(&guest);
        let guest_parsed = hyscribe_phpser::json_decode(&guest_json).unwrap();
        assert_eq!(
            keys_of(guest_parsed.get_str("data").unwrap()),
            [
                "save",
                "preview",
                "switch_themes",
                "dismiss_autosave_or_lock",
                "override_lock",
                "trash",
            ]
        );
    });
}
