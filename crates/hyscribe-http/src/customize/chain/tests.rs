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
        ("nav_menus_created_posts", "known", "known"),
        ("nav_menu[3]", "known", "known"),
        ("nav_menu_item[3]", "known", "known"),
        ("nav_menu_locations[primary]", "missing", "missing"),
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
    // Another core callback's message keeps its code as well.
    let video = settings::core("external_header_video", "child").unwrap();
    let video = Setting::Core(video);
    let wrong = video.validate(&site, "external_header_video", &text("not a video"));
    let said = "Please enter a valid YouTube URL.";
    assert_eq!(wrong, vec![("invalid_url".to_string(), said.to_string())]);
    let right = text("https://www.youtube.com/watch?v=abc");
    assert!(
        video
            .validate(&site, "external_header_video", &right)
            .is_empty()
    );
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
    let running = crate::extensions::request(&site, "/hs-admin/");
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: running.as_ref(),
        stylesheet: "hyscribe-theme",
    };
    let args = [text("hyscribe_text")];
    let hook = "customize_sanitize_hyscribe_text";
    let mut mark = |value: Value| {
        text(&format!(
            "{}C",
            String::from_utf8_lossy(&value.to_php_string())
        ))
    };
    let filtered = chain.filtered(hook, (text("v"), &args), &mut mark);
    assert_eq!(filtered, Some(text("v5C20")));
    let hook = "customize_sanitize_nothing_attached";
    assert_eq!(
        chain.filtered(hook, (text("v"), &args), &mut mark),
        Some(text("vC"))
    );
}

/// A value a filter could not run over is never applied, a core setting's and
/// a theme's own.
#[tokio::test(flavor = "multi_thread")]
async fn a_value_that_was_not_checked_is_not_applied() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let calls = crate::extensions::dispatch(&running);
    hooks::within(Some(calls), async {
        crate::extensions::customize_register();
    })
    .await;
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: Some(&running),
        stylesheet: "hyscribe-theme",
    };
    let large = Value::String(vec![b'x'; 20 << 20]);
    let id = "hyscribe_text";
    let theme = running.theme.setting(id).unwrap();
    for setting in [
        Setting::Core(settings::core("blogname", "child").unwrap()),
        Setting::Theme(theme, &running.request),
    ] {
        let sanitized = setting.sanitize(&chain, id, &large);
        assert!(matches!(sanitized, Sanitized::Null));
        let problems = setting.validate(&chain, id, &large);
        let messages: Vec<_> = problems.into_iter().map(|(_, message)| message).collect();
        assert_eq!(messages, ["Invalid value."]);
        let sanitized = setting.sanitize(&chain, id, &text("x"));
        assert!(matches!(sanitized, Sanitized::Value(_)));
    }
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
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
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
    // One inside it is judged by what `sanitize_option()` leaves of the whole.
    let id = "ext_note[size]";
    let args = hyscribe_phpser::json_decode(br#"{"type":"option"}"#).unwrap();
    let entry = (CustomizeKind::Setting, id, &args, [].as_slice());
    running
        .theme
        .customize_add("hyscribe-theme", entry)
        .unwrap();
    let Lookup::Known(setting) = chain.find(id) else {
        panic!("not found");
    };
    let judged = |value: &str| setting.post_value(&chain, id, &text(value));
    assert!(matches!(judged("9"), Sanitized::Value(value) if value == text("9")));
    assert!(matches!(judged("gone"), Sanitized::Null));
    assert!(matches!(judged("refused"), Sanitized::Invalid(problems)
        if problems == [("ext_size".to_string(), "That size is refused.".to_string())]));
    assert!(matches!(judged("broken"), Sanitized::Null));
    // Neither a value that is none nor a theme mod's reaches that filter.
    let own = running.theme.setting(id).unwrap();
    let held = hyscribe_phpser::json_decode(br#"{"past":{"size":"refused"}}"#).unwrap();
    let none = own.post_value(&running.request, &|_| held.clone(), Value::Null);
    assert!(matches!(none, Sanitized::Null));
    let id = "ext_note[in][size]";
    let entry = (
        CustomizeKind::Setting,
        id,
        &Value::Array(Vec::new()),
        [].as_slice(),
    );
    running
        .theme
        .customize_add("hyscribe-theme", entry)
        .unwrap();
    let kept = running.theme.setting(id).unwrap();
    let kept = kept.post_value(&running.request, &|_| Value::Null, text("refused"));
    assert!(matches!(kept, Sanitized::Value(value) if value == text("refused")));
    assert!(matches!(chain.find("default_role"), Lookup::Missing));
    assert!(matches!(chain.find("mailserver_pass"), Lookup::Missing));
}

/// A deleted menu and markup in the Additional CSS are answered before the
/// extensions' filters; a menu's fields, a location and any other setting's
/// problems pass through them.
#[tokio::test(flavor = "multi_thread")]
async fn a_final_answer_skips_the_filters() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/hs-admin/");
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: running.as_ref(),
        stylesheet: "child",
    };
    let filtered = "hyscribe_text";
    let sanitized =
        |menus, id: &str, value: &Value| match Setting::Menus(menus).sanitize(&chain, id, value) {
            Sanitized::Value(value) => value,
            _ => panic!("{id}"),
        };
    let deleted = Value::Bool(false);
    let menu = Value::Array(vec![(Key::String(b"name".to_vec()), text("Main"))]);
    assert_eq!(sanitized(Menus::Menu(3), filtered, &deleted), deleted);
    assert_eq!(sanitized(Menus::Menu(3), filtered, &menu), text("520"));
    assert_eq!(sanitized(Menus::Location, "plain", &deleted), Value::Int(0));

    let validated = |core: &str, value: &str| {
        let setting = Setting::Core(settings::core(core, "child").unwrap());
        setting.validate(&chain, filtered, &text(value))
    };
    let problem = |code: &str, text: &str| (code.to_string(), text.to_string());
    let worse = [problem(INVALID, "Worse.")];
    let css = "custom_css[child]";
    assert_eq!(validated(css, "worse"), worse);
    assert_eq!(validated(css, "</style>")[0].0, "illegal_markup");
    let video = "external_header_video";
    assert_eq!(validated(video, "worse"), worse);
    let wrong = [problem("invalid_url", "Please enter a valid YouTube URL.")];
    assert_eq!(validated(video, "https://example.com/"), wrong);
}

/// A setting's callbacks are given its id after the value.
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_s_callbacks_are_told_its_id() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let calls = crate::extensions::dispatch(&running);
    hooks::within(Some(calls), async {
        crate::extensions::customize_register();
    })
    .await;
    let setting = running.theme.setting("hyscribe_text").unwrap();
    let answered = setting.validate(&running.request, &text("named"));
    assert_eq!(answered, ["Not hyscribe_text."]);
}

/// A plugin's filter of the priority of a setting's own callbacks runs before
/// them, as PHP's does (`reference/customize/order-golden.php`).
#[tokio::test(flavor = "multi_thread")]
async fn a_setting_s_own_callback_follows_the_filters_of_its_priority() {
    use crate::extensions::theme::tests::{content_db, with_test_theme};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', 'typed', 'on');";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let calls = crate::extensions::dispatch(&running);
    hooks::within(Some(calls), async {
        crate::extensions::customize_register();
    })
    .await;
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: Some(&running),
        stylesheet: "child",
    };
    let hooked = "hyscribe_typed";
    for line in include_str!("../../../tests/golden/customize-order.tsv").lines() {
        let [id, value, php] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let own = running.theme.setting(id);
        let setting = match own {
            Some(own) => Setting::Theme(own, &running.request),
            None => Setting::Core(settings::core(id, "child").unwrap()),
        };
        let Sanitized::Value(value) = setting.sanitize(&chain, hooked, &text(value)) else {
            panic!("{id}");
        };
        let php = hyscribe_phpser::json_decode(php.as_bytes()).unwrap();
        assert_eq!(value, php, "{id}");
    }
}

/// Only a setting that is found and saved as ported is known.
#[test]
fn a_setting_that_is_missing_or_not_ported_is_not_known() {
    let reads = Stub(true);
    let chain = Site {
        reads: &reads,
        running: None,
        stylesheet: "hyscribe-theme",
    };
    assert!(chain.find("blogname").known().is_some());
    assert!(chain.find("no_such_setting").known().is_none());
    assert!(chain.find("nav_menu[0]").known().is_none());
}

/// A site that does not say otherwise signs nothing, lets no one post any
/// HTML, and has made no post for a menu and added no image size.
#[test]
fn a_site_grants_nothing_unasked() {
    let reads = Stub(true);
    assert_eq!(reads.wp_hash(b"x"), None);
    assert!(!reads.unfiltered_html());
    assert!(!reads.created_post(1));
    assert_eq!(reads.image_sizes(), hyscribe_render::IMAGE_SIZES);
}
