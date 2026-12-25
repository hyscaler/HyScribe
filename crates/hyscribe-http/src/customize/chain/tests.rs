// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_ext::CustomizeKind;

use super::super::settings::Attachment;
use super::*;

/// A theme that supports everything, or nothing.
struct Stub(bool);

impl Reads for Stub {
    fn option(&self, _: &str) -> Value {
        Value::Bool(false)
    }
    fn supports(&self, _: &[&str]) -> bool {
        self.0
    }
    fn support(&self, _: &str, _: &str) -> Value {
        Value::Bool(false)
    }
    fn directory_uris(&self) -> (String, String) {
        (String::new(), String::new())
    }
    fn attachment(&self, _: u64) -> Option<Attachment> {
        None
    }
    fn classic_theme(&self) -> bool {
        self.0
    }
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// The setting `id` of a site whose theme supports `supported`.
fn known(reads: &Stub, id: &str) -> Option<&'static Core> {
    let site = Site {
        reads,
        running: None,
        stylesheet: "child",
    };
    match site.find(id) {
        Lookup::Known(Setting::Core(core)) => Some(core),
        _ => None,
    }
}

fn lookup_of(reads: &Stub, id: &str) -> &'static str {
    let site = Site {
        reads,
        running: None,
        stylesheet: "child",
    };
    match site.find(id) {
        Lookup::Known(_) => "known",
        Lookup::Missing => "missing",
        Lookup::Unported(_) => "unported",
    }
}

/// A setting is found as the manager finds it, or named for what is left out.
#[test]
fn a_setting_is_found_or_left_out() {
    let (all, none) = (Stub(true), Stub(false));
    for (id, with, without) in [
        ("blogname", "known", "known"),
        ("no_such_setting", "missing", "missing"),
        ("header_text", "missing", "known"),
        ("header_video", "unported", "unported"),
        ("custom_css[child]", "known", "known"),
        ("custom_css[other]", "unported", "unported"),
        ("nav_menus_created_posts", "unported", "unported"),
        ("nav_menu[3]", "unported", "unported"),
        ("nav_menu_item[3]", "unported", "unported"),
        ("nav_menu_locations[primary]", "unported", "unported"),
        ("sidebars_widgets[sidebar-1]", "known", "missing"),
        ("sidebars_widgets", "missing", "missing"),
        ("sidebars_widgets[]", "missing", "missing"),
        ("sidebars_widgets[a", "missing", "missing"),
        ("sidebars_widgets[a][b]", "unported", "missing"),
        ("widget_text[2]", "known", "missing"),
        ("widget_recent-posts[0]", "known", "missing"),
        ("widget_text", "unported", "missing"),
        ("widget_text[02]", "unported", "missing"),
        ("widget_text[-2]", "unported", "missing"),
        ("widget_text[a]", "unported", "missing"),
        ("widget_text[2", "unported", "missing"),
        ("widget_nothing[2]", "unported", "missing"),
        ("widget_", "missing", "missing"),
    ] {
        assert_eq!(lookup_of(&all, id), with, "{id}");
        assert_eq!(lookup_of(&none, id), without, "{id}");
    }
    // The extensions' own dynamic settings are left out wherever they hook.
    let (found, _) = hyscribe_testkit::hooks::recorded(&[], || lookup_of(&none, "no_such_setting"));
    assert_eq!(found, "unported");
}

/// A core setting's type and capability, and what its theme must support.
#[test]
fn a_core_setting_has_its_type_and_capability() {
    let (all, none) = (Stub(true), Stub(false));
    let name = Setting::Core(known(&none, "blogname").unwrap());
    assert_eq!(name.kind(), "option");
    assert_eq!(name.capability(), "manage_options");
    assert!(name.supported(&Site {
        reads: &none,
        running: None,
        stylesheet: "child",
    }));
    let color = Setting::Core(known(&all, "background_color").unwrap());
    assert_eq!(color.kind(), "theme_mod");
    assert_eq!(color.capability(), "edit_theme_options");
    let unsupporting = Site {
        reads: &none,
        running: None,
        stylesheet: "child",
    };
    assert!(!color.supported(&unsupporting));
}

/// A setting of the Widgets panel is an option whoever may edit widgets
/// saves, and what it takes is what its callback says.
#[test]
fn a_widget_setting_is_judged_by_its_callback() {
    let all = Stub(true);
    let site = Site {
        reads: &all,
        running: None,
        stylesheet: "child",
    };
    let id = "widget_text[2]";
    let Lookup::Known(setting) = site.find(id) else {
        panic!("not found");
    };
    assert_eq!(setting.kind(), "option");
    assert_eq!(setting.capability(), "edit_theme_options");
    assert!(setting.supported(&site));
    assert!(setting.validate(&site, id, &text("x")).is_empty());
    let invalid = ("invalid_value".to_string(), "Invalid value.".to_string());
    assert_eq!(setting.problems(&site, id, &text("x")), [invalid]);
    assert!(
        setting
            .problems(&site, id, &Value::Array(Vec::new()))
            .is_empty()
    );
}

/// What is wrong with a value is what core's callbacks say of it.
#[test]
fn a_value_is_judged_as_core_judges_it() {
    let all = Stub(true);
    let site = Site {
        reads: &all,
        running: None,
        stylesheet: "child",
    };
    let repeat = Setting::Core(known(&all, "background_repeat").unwrap());
    let invalid = "Invalid value.";
    let wrong = repeat.problems(&site, "background_repeat", &text("sideways"));
    assert_eq!(wrong.len(), 1);
    assert_eq!(wrong[0].0, "invalid_value");
    assert!(
        repeat
            .problems(&site, "background_repeat", &text("repeat"))
            .is_empty()
    );
    // A value its callback answers null for is invalid as a whole.
    let color = Setting::Core(known(&all, "background_color").unwrap());
    let nothing = color.problems(&site, "background_color", &text("not a color"));
    assert_eq!(
        nothing,
        vec![("invalid_value".to_string(), invalid.to_string())]
    );
    // A core callback's own message keeps its code.
    let css = Setting::Core(settings::core("custom_css[child]", "child").unwrap());
    let markup = css.validate(
        &site,
        "custom_css[child]",
        &text("a { color: red; }</style>"),
    );
    assert_eq!(markup.len(), 1);
    assert_eq!(markup[0].0, "illegal_markup");
}

/// The messages of an extension's validity, whatever it answers.
#[test]
fn a_validity_answers_its_messages() {
    let list = Value::Array(vec![(Key::Int(0), text("one")), (Key::Int(1), text("two"))]);
    assert_eq!(messages(&list), ["one", "two"]);
    assert_eq!(messages(&text("only")), ["only"]);
    assert!(messages(&Value::Int(3)).is_empty());
}

/// A core callback stands among the extensions' filters at priority 10:
/// after those before it and before those after.
#[tokio::test(flavor = "multi_thread")]
async fn core_stands_among_the_filters_at_priority_ten() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, true);
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: running.as_ref(),
        stylesheet: "hyscribe-theme",
    };
    let args = [text("hyscribe_text")];
    let hook = "customize_sanitize_hyscribe_text";
    let mark = |value: Value| {
        text(&format!(
            "{}C",
            String::from_utf8_lossy(&value.to_php_string())
        ))
    };
    let filtered = chain.filtered(hook, (text("v"), &args), mark);
    assert_eq!(filtered, text("v5C20"));
    let hook = "customize_sanitize_nothing_attached";
    assert_eq!(chain.filtered(hook, (text("v"), &args), mark), text("vC"));
}

/// A theme's setting whose sanitize callback answers nothing is null.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_setting_that_sanitizes_to_nothing_is_null() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, true).unwrap();
    let calls = crate::extensions::dispatch(&running);
    hooks::within(Some(calls), async {
        crate::extensions::customize_register()
    })
    .await;
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: Some(&running),
        stylesheet: "hyscribe-theme",
    };
    let Lookup::Known(setting) = chain.find("hyscribe_broken]") else {
        panic!("not found");
    };
    let sanitized = setting.sanitize(&chain, "hyscribe_broken]", &text("x"));
    assert!(matches!(sanitized, Sanitized::Null));
    let Lookup::Known(setting) = chain.find("hyscribe_text") else {
        panic!("not found");
    };
    let sanitized = setting.sanitize(&chain, "hyscribe_text", &text("x"));
    assert!(matches!(sanitized, Sanitized::Value(value) if value == text("x51020")));
    // A setting that needs a feature is saved only where the theme has it.
    let forms = [
        ("needs_logo", r#"{"theme_supports":"custom-logo"}"#),
        (
            "needs_list",
            r#"{"theme_supports":["custom-header","video"]}"#,
        ),
        ("needs_none", r#"{"theme_supports":""}"#),
    ];
    for (id, json) in forms {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        let added = running
            .theme
            .customize_add("hyscribe-theme", (CustomizeKind::Setting, id, &args, &[]));
        added.unwrap();
    }
    for has in [true, false] {
        let reads = Stub(has);
        let chain = Site {
            reads: &reads,
            running: Some(&running),
            stylesheet: "hyscribe-theme",
        };
        for (id, needs) in [
            ("needs_logo", true),
            ("needs_list", true),
            ("needs_none", false),
        ] {
            let Lookup::Known(setting) = chain.find(id) else {
                panic!("{id} not found");
            };
            assert_eq!(setting.supported(&chain), has || !needs, "{id} {has}");
        }
    }
    // An option setting is found only where the extension's manifest owns it.
    for id in ["ext_note", "default_role", "mailserver_pass"] {
        let args = hyscribe_phpser::json_decode(br#"{"type":"option"}"#).unwrap();
        let added = running
            .theme
            .customize_add("hyscribe-theme", (CustomizeKind::Setting, id, &args, &[]));
        added.unwrap();
    }
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: Some(&running),
        stylesheet: "hyscribe-theme",
    };
    assert!(matches!(chain.find("ext_note"), Lookup::Known(_)));
    assert!(matches!(chain.find("default_role"), Lookup::Missing));
    assert!(matches!(chain.find("mailserver_pass"), Lookup::Missing));
}
