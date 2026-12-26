// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The test theme (ADR 0023): drives every call of the SDK's `theme`
//! world for the host's tests, each round answering what the host said as
//! text, and renders templates that print, call back into the host,
//! misbehave or take their time. Built on `hyscribe-sdk` with its `theme`
//! feature, without `std`.

#![no_std]

extern crate alloc;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Debug;
use core::hint::black_box;

use hyscribe_sdk::assets::{self, Asset, AssetKind};
use hyscribe_sdk::customize::{self, CustomizeKind};
use hyscribe_sdk::theme::{self, TemplateFile};
use hyscribe_sdk::{Plugin, SdkError, Theme, Value, hooks, options, template};

hyscribe_sdk::callbacks! {
    enum Cb {
        Calls => calls,
        Head => head,
        Styles => styles,
        Meta => meta,
        Late => late,
        Setup => setup,
        Widgets => widgets,
        Register => register,
        Before => before,
        Sanitize => sanitize,
        After => after,
        Check => check,
        Notes => notes,
        Broken => broken,
        Listed => listed,
    }
}

struct TestTheme;

type Answer = Result<Value, String>;

fn rounds(steps: &[&dyn Debug]) -> String {
    let all: Vec<String> = steps.iter().map(|step| format!("{step:?}")).collect();
    all.join(" ")
}

/// Every call of `template`, `theme-setup` and `customize` in a request.
fn calls(_: Vec<Value>) -> Answer {
    let one = [Value::Int(1)];
    let crop = Value::Bool(true);
    let bad = Value::Json("{".into());
    let looped = (
        template::have_posts(),
        template::the_post(),
        template::in_the_loop(),
        template::rewind_posts(),
        template::wp_reset_postdata(),
    );
    Ok(Value::Text(rounds(&[
        &looped,
        &template::is("is_home", &one),
        &template::is("is_page", &[]),
        &template::is("fail", &[]),
        &template::is("is_home", &[bad.clone()]),
        &template::print("the_title", &one),
        &template::print("bytes", &[]),
        &template::print("fail", &[]),
        &template::print("the_title", &[bad.clone()]),
        &template::get("get_the_ID", &one),
        &template::get("bytes", &[]),
        &template::get("fail", &[]),
        &template::get("get_the_ID", &[bad.clone()]),
        &template::get_header(None, &[]),
        &template::get_footer(Some("x"), &one),
        &template::get_sidebar(Some("bytes"), &[]),
        &template::get_template_part("template-parts/content", Some("page"), &[]),
        &template::get_template_part("none", None, &[bad.clone()]),
        &theme::add_support("title-tag", &[]),
        &theme::add_support("html5", &[bad.clone()]),
        &theme::remove_support("title-tag"),
        &theme::remove_support("fail"),
        &theme::register_nav_menus(&[("menu-1", "Header"), ("menu-2", "Footer")]),
        &theme::register_sidebar("{\"id\":\"sidebar-1\"}"),
        &theme::register_sidebar("{"),
        &theme::add_image_size("wide", 1200, 0, &crop),
        &theme::add_image_size("wide", 1200, 0, &bad),
        &theme::set_post_thumbnail_size(800, 600, &crop),
        &theme::set_post_thumbnail_size(800, 600, &bad),
        &theme::add_editor_style(&["editor.css", "./more.css"]),
        &theme::add_editor_style(&["../x.css"]),
        &theme::set_content_width(800),
        &theme::register_block_style("core/button", "{\"name\":\"outline\"}"),
        &theme::register_block_style("core/button", "{"),
        &theme::register_block_pattern("t/hero", "{\"title\":\"Hero\"}"),
        &theme::register_block_pattern("t/hero", "{"),
        &theme::get_mod("color", None),
        &theme::set_mod("color", &Value::Text("red".into())),
        &theme::get_mod("color", Some(&Value::Text("blue".into()))),
        &theme::get_mod("width", Some(&Value::Int(3))),
        &theme::get_mod("bytes", None),
        &theme::get_mod("color", Some(&bad)),
        &theme::set_mod("color", &bad),
        &theme::remove_mod("color"),
        &theme::remove_mod("color"),
        &customize::add(
            CustomizeKind::Section,
            "links",
            "{}",
            &[("active_callback", 1)],
        ),
        &customize::add(CustomizeKind::Setting, "links", "{", &[]),
        &customize::remove(CustomizeKind::Control, "x"),
        &customize::remove(CustomizeKind::Panel, "y"),
        &theme::templates(&[]),
    ])))
}

/// `ext_theme_head`, which the host fires while the theme renders: run in
/// the theme's other instance.
fn head(args: Vec<Value>) -> Answer {
    let head = args.first().and_then(Value::text).unwrap_or_default();
    Ok(Value::Text(format!("{head}<!-- theme hook -->")))
}

/// `wp_enqueue_scripts`: its stylesheet and core's `comment-reply`.
fn styles(_: Vec<Value>) -> Answer {
    let style = Asset {
        kind: AssetKind::Style,
        handle: "hyscribe-theme".into(),
        src: "style.css".into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: "all".into(),
    };
    let why = |e: SdkError| format!("{e:?}");
    assets::register(&style).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hyscribe-theme").map_err(why)?;
    assets::enqueue(AssetKind::Script, "comment-reply").map_err(why)?;
    Ok(Value::Null)
}

/// `wp_footer`: a stylesheet enqueued after the head, which the host moves
/// into it.
fn late(_: Vec<Value>) -> Answer {
    let style = Asset {
        kind: AssetKind::Style,
        handle: "hyscribe-late".into(),
        src: "late.css".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    let why = |e: SdkError| format!("{e:?}");
    assets::register(&style).map_err(why)?;
    assets::enqueue(AssetKind::Style, "hyscribe-late").map_err(why)?;
    Ok(Value::Null)
}

/// `after_setup_theme`: feed links outside the admin, as a theme's setup
/// adds its features, and the classic Widgets screen.
fn setup(_: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    theme::remove_support("widgets-block-editor");
    if !template::is("is_admin", &[]).map_err(why)? {
        theme::add_support("automatic-feed-links", &[]).map_err(why)?;
    }
    theme::add_image_size("theme_wide", 1000, 0, &Value::Bool(false)).map_err(why)?;
    // A site that asks for it gets the features of core's own header, background and logo settings.
    let note = options::get("ext_note").map_err(why)?;
    // One that asks for menus gets two locations.
    if note == Some(Value::Text("menus".into())) {
        theme::register_nav_menus(&[("primary", "Primary"), ("footer", "Footer")]).map_err(why)?;
    }
    // One that asks for block styles gets those listed, a block and its properties a line.
    let styles = note.as_ref().and_then(Value::text).unwrap_or_default();
    for line in styles.strip_prefix("styles\n").unwrap_or_default().lines() {
        let (block, properties) = line.split_once('\t').unwrap_or_default();
        theme::register_block_style(block, properties).map_err(why)?;
    }
    if note == Some(Value::Text("supports".into())) {
        theme::register_nav_menus(&[("hyscribe-menu", "Header")]).map_err(why)?;
        for feature in ["custom-background", "custom-header", "custom-logo"] {
            theme::add_support(feature, &[]).map_err(why)?;
        }
    }
    Ok(Value::Null)
}

/// `widgets_init`: a footer sidebar, as Twenty Twenty-One registers it.
fn widgets(_: Vec<Value>) -> Answer {
    let args = r#"{"name":"Footer","id":"sidebar-1","before_widget":"<section id=\"%1$s\" class=\"widget %2$s\">","after_widget":"</section>","before_title":"<h2 class=\"widget-title\">","after_title":"</h2>"}"#;
    theme::register_sidebar(args).map_err(|e| format!("{e:?}"))?;
    Ok(Value::Null)
}

/// `customize_register`: a panel, a section, settings, a control and a
/// partial, as a theme adds them, with one replaced and one removed.
fn register(_: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    let number = u32::from;
    let panel = r#"{"title":"Panel"}"#;
    let section = r#"{"title":"Links","panel":"hyscribe_panel"}"#;
    let text = r##"{"default":"hello","transport":"postMessage"}"##;
    customize::add(CustomizeKind::Panel, "hyscribe_panel", panel, &[]).map_err(why)?;
    customize::add(
        CustomizeKind::Section,
        "hyscribe_links",
        section,
        &[("active_callback", number(Cb::Check))],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Setting,
        "hyscribe_text",
        text,
        &[
            ("sanitize_callback", number(Cb::Sanitize)),
            ("sanitize_js_callback", number(Cb::Sanitize)),
            ("validate_callback", number(Cb::Check)),
        ],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Setting,
        "hyscribe_broken]",
        "{}",
        &[
            ("sanitize_callback", number(Cb::Broken)),
            ("validate_callback", number(Cb::Broken)),
        ],
    )
    .map_err(why)?;
    customize::add(CustomizeKind::Setting, "hyscribe_plain", "{}", &[]).map_err(why)?;
    if options::get("ext_note").map_err(why)? == Some(Value::Text("typed".into())) {
        let typed = r#"{"type":"hyscribe","default":"typed"}"#;
        let sanitize = [("sanitize_callback", number(Cb::Sanitize))];
        customize::add(CustomizeKind::Setting, "hyscribe_typed", typed, &sanitize).map_err(why)?;
    }
    // An option the manifest does not name is refused.
    let own = r#"{"type":"option","capability":"manage_options","default":null}"#;
    if customize::add(CustomizeKind::Setting, "default_role", own, &[]).is_ok() {
        return Err("an option of WordPress's was registered".into());
    }
    customize::add(
        CustomizeKind::Setting,
        "ext_note",
        r#"{"type":"option","default":"none"}"#,
        &[],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Setting,
        "hyscribe_gated",
        r#"{"theme_supports":"hyscribe-missing","default":"g"}"#,
        &[],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Setting,
        "hyscribe_denied",
        r#"{"capability":"hyscribe_nobody","default":"d"}"#,
        &[],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Section,
        "hyscribe_hidden",
        "{}",
        &[("active_callback", number(Cb::Broken))],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Section,
        "hyscribe_shown",
        "{}",
        &[("active_callback", number(Cb::Sanitize))],
    )
    .map_err(why)?;
    customize::add(
        CustomizeKind::Control,
        "hyscribe_text",
        r#"{"section":"hyscribe_links"}"#,
        &[],
    )
    .map_err(why)?;
    customize::add(CustomizeKind::Partial, "hyscribe_text", "{}", &[]).map_err(why)?;
    customize::add(CustomizeKind::Section, "hyscribe_gone", "{}", &[]).map_err(why)?;
    customize::remove(CustomizeKind::Section, "hyscribe_gone");
    Ok(Value::Null)
}

/// What a callback of the `customize_sanitize_hyscribe_text` chain answers:
/// its text with a mark, to show the order they ran in.
fn marked(args: &[Value], mark: &str) -> Answer {
    let text = args.first().and_then(Value::text).unwrap_or_default();
    Ok(Value::Text(format!("{text}{mark}")))
}

/// A `wp_list_comments()` callback, which the theme hands the host by its
/// number: what it prints from the comment, the arguments and the depth.
fn listed(args: Vec<Value>) -> Answer {
    Ok(Value::Text(rounds(&[&args])))
}

/// A sanitize filter at priority 5, before the setting's own callback.
fn before(args: Vec<Value>) -> Answer {
    marked(&args, "5")
}

/// The setting's `sanitize_callback`, at priority 10.
fn sanitize(args: Vec<Value>) -> Answer {
    marked(&args, "10")
}

/// A sanitize filter at priority 20, after it.
fn after(args: Vec<Value>) -> Answer {
    marked(&args, "20")
}

/// The setting's `validate_callback`: `bad` is not valid. Also the
/// section's `active_callback`, which answers the same. `named` is refused
/// by the setting's id.
fn check(args: Vec<Value>) -> Answer {
    let value = args.get(1).and_then(Value::text);
    if value == Some("named") {
        let id = args.get(2).and_then(Value::text).unwrap_or_default();
        return Ok(Value::Json(format!(r#"["Not {id}."]"#)));
    }
    let bad = value == Some("bad");
    Ok(Value::Json(
        if bad { r#"["Too bad."]"# } else { "[]" }.into(),
    ))
}

/// A validate filter at priority 20: `worse` adds its own message to those
/// before it, anything else leaves them.
fn notes(args: Vec<Value>) -> Answer {
    let worse = args.get(1).and_then(Value::text) == Some("worse");
    match args.into_iter().next() {
        Some(_) if worse => Ok(Value::Json(r#"["Worse."]"#.into())),
        Some(validity) => Ok(validity),
        None => Ok(Value::Null),
    }
}

/// A callback that fails.
fn broken(_: Vec<Value>) -> Answer {
    Err("broken".into())
}

/// `wp_head`, an action that prints what its callback answers.
fn meta(_: Vec<Value>) -> Answer {
    let mut printed = String::from("<meta name=\"theme\">\n");
    if let Some(Value::Text(text)) =
        theme::get_mod("hyscribe_text", None).map_err(|e| format!("{e:?}"))?
    {
        printed.push_str(&format!(
            "<meta name=\"hyscribe-text\" content=\"{text}\">\n"
        ));
    }
    for (name, tag) in [("hyscribe_gated", "gated"), ("hyscribe_denied", "denied")] {
        if let Some(Value::Text(text)) = theme::get_mod(name, None).map_err(|e| format!("{e:?}"))? {
            printed.push_str(&format!(
                "<meta name=\"hyscribe-{tag}\" content=\"{text}\">\n"
            ));
        }
    }
    if let Some(Value::Text(text)) = options::get("ext_note").map_err(|e| format!("{e:?}"))? {
        printed.push_str(&format!("<meta name=\"ext-note\" content=\"{text}\">\n"));
    }
    if matches!(template::is("is_customize_preview", &[]), Ok(true)) {
        printed.push_str("<meta name=\"hyscribe-preview\">\n");
    }
    Ok(Value::Text(printed))
}

/// The arguments of the three menus `front-page.php` prints.
const MENUS: [&str; 3] = [
    r#"{"menu":"Ext Values","theme_location":"ext-none","container":"nav","container_aria_label":"Main","fallback_cb":false}"#,
    r#"{"menu":"Ext Values","theme_location":"ext-none","items_wrap":"%3$s","container":false,"depth":1,"link_before":"<span>","link_after":"</span>","fallback_cb":false}"#,
    r#"{"menu":"Ext Values","theme_location":"ext-none","item_spacing":"discard","menu_id":"third","fallback_cb":false,"ext_extra":"kept"}"#,
];

/// What the calls answer in `init`, which has no request.
const IN_INIT: &str = r#"false Err(SdkError::Failed("runs in a request, not in init")) Err(SdkError::Failed("runs in a request, not in init")) Err(SdkError::Failed("runs in a request, not in init")) Err(SdkError::Failed("runs in a request, not in init")) None Err(SdkError::Invalid("../x.php is not a PHP file inside the theme")) Err(SdkError::Invalid("x.html is not a PHP file inside the theme"))"#;

fn file(file: &str, name: Option<&str>, post_types: &[&str]) -> TemplateFile {
    TemplateFile {
        file: file.into(),
        name: name.map(String::from),
        post_types: post_types
            .iter()
            .map(|post_type| String::from(*post_type))
            .collect(),
    }
}

impl Plugin for TestTheme {
    fn init() -> Result<(), String> {
        let why = |e: SdkError| format!("{e:?}");
        hooks::on_filter("ext_theme", Cb::Calls, 10, 1).map_err(why)?;
        hooks::on_filter("ext_theme_head", Cb::Head, 10, 1).map_err(why)?;
        hooks::on_action("wp_enqueue_scripts", Cb::Styles, 10, 0).map_err(why)?;
        hooks::on_action("wp_head", Cb::Meta, 10, 0).map_err(why)?;
        hooks::on_action("wp_footer", Cb::Late, 10, 0).map_err(why)?;
        hooks::on_action("after_setup_theme", Cb::Setup, 10, 0).map_err(why)?;
        hooks::on_action("widgets_init", Cb::Widgets, 10, 0).map_err(why)?;
        hooks::on_action("customize_register", Cb::Register, 10, 0).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_text", Cb::Before, 5, 2).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_text", Cb::After, 20, 2).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_typed", Cb::Before, 10, 2).map_err(why)?;
        hooks::on_filter("customize_validate_hyscribe_text", Cb::Notes, 20, 3).map_err(why)?;
        theme::templates(&[
            file("index.php", None, &[]),
            file("single.php", None, &[]),
            file("page-wide.php", Some("Wide"), &["page", "post"]),
            file("template-parts/header.php", None, &[]),
            file("header.php", None, &[]),
            file("footer.php", None, &[]),
            file("front-page.php", None, &[]),
            file("search.php", None, &[]),
            file("searchform.php", None, &[]),
        ])
        .map_err(why)?;
        let answered = rounds(&[
            &template::have_posts(),
            &theme::get_mod("color", None),
            &template::print("the_title", &[]),
            &theme::add_support("title-tag", &[]),
            &theme::register_sidebar("{}"),
            &template::get_header(None, &[]),
            &theme::templates(&[file("../x.php", None, &[])]),
            &theme::templates(&[file("x.html", None, &[])]),
        ]);
        if answered == IN_INIT {
            Ok(())
        } else {
            Err(answered)
        }
    }

    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn deactivate() -> Result<(), String> {
        Ok(())
    }

    fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
        Cb::invoke(callback, args)
    }
}

impl Theme for TestTheme {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        match file {
            // The head and footer come from the host, whose hooks reach
            // this theme's callbacks in its other instance.
            "index.php" => {
                let why = |e: SdkError| format!("{e:?}");
                let mut page = b"<head>\n".to_vec();
                page.extend(template::print("wp_head", &[]).map_err(why)?);
                page.extend_from_slice(b"</head>\n<main>index</main>\n");
                page.extend(template::print("wp_footer", &[]).map_err(why)?);
                Ok(page)
            }
            // What a plugin's page template includes of the theme: the head
            // and, past the footer sidebar, the footer.
            "header.php" => {
                let why = |e: SdkError| format!("{e:?}");
                let mut page = b"<head>\n".to_vec();
                page.extend(template::print("wp_head", &[]).map_err(why)?);
                page.extend_from_slice(b"</head>\n<header>theme</header>\n");
                Ok(page)
            }
            "footer.php" => {
                let why = |e: SdkError| format!("{e:?}");
                let sidebar = [Value::Text("sidebar-1".into())];
                let mut page = Vec::new();
                if template::is("is_active_sidebar", &sidebar).map_err(why)? {
                    page.extend(template::print("dynamic_sidebar", &sidebar).map_err(why)?);
                }
                page.extend_from_slice(b"<footer>theme</footer>\n");
                page.extend(template::print("wp_footer", &[]).map_err(why)?);
                Ok(page)
            }
            "single.php" => core::arch::wasm32::unreachable(),
            // The tags the host answers over the page being rendered, the
            // sidebar its `widgets_init` registered among them.
            "front-page.php" => {
                let why = |e: SdkError| format!("{e:?}");
                let front = template::is("is_front_page", &[]).map_err(why)?;
                let mut page = b"<body ".to_vec();
                page.extend(template::print("body_class", &[]).map_err(why)?);
                page.extend_from_slice(if front { b">front" } else { b">other" });
                let sidebar = [Value::Text("sidebar-1".into())];
                if template::is("is_active_sidebar", &sidebar).map_err(why)? {
                    page.extend(template::print("dynamic_sidebar", &sidebar).map_err(why)?);
                }
                // The menu `Ext Values` where there is one, as
                // `reference/plugins/menus.php` prints it.
                for args in MENUS {
                    let args = [Value::Json(args.into())];
                    page.extend(template::print("wp_nav_menu", &args).map_err(why)?);
                }
                // A site that asks for menus gets those at its locations, and
                // the first, as `reference/customize-preview/menus.php` prints them.
                if options::get("ext_note").map_err(why)? == Some(Value::Text("menus".into())) {
                    for location in ["primary", "footer", ""] {
                        let args =
                            format!(r#"{{"theme_location":"{location}","fallback_cb":false}}"#);
                        page.extend_from_slice(b"<!--menu-->");
                        page.extend(
                            template::print("wp_nav_menu", &[Value::Json(args)]).map_err(why)?,
                        );
                        page.extend_from_slice(b"<!--/menu-->");
                    }
                }
                // Asked to by a mod, it sets and removes its mods.
                if theme::get_mod("oracle_write", None).map_err(why)? == Some(Value::Bool(true)) {
                    let written = (
                        theme::set_mod("color", &Value::Text("red".into())),
                        theme::remove_mod("oracle_write"),
                        theme::get_mod("color", None),
                    );
                    page.extend(format!(" {written:?}").into_bytes());
                }
                page.extend_from_slice(b"</body>");
                Ok(page)
            }
            // `get_search_form()` with the theme's own `searchform.php`,
            // rendered here with the arguments the host answers.
            "search.php" => {
                let form = template::get_search_form::<TestTheme>(&[], |args| {
                    let prefix = [Value::Text("search-form-".into())];
                    let id =
                        template::get("wp_unique_id", &prefix).map_err(|e| format!("{e:?}"))?;
                    let id = id.text().unwrap_or_default();
                    Ok(format!("<form id=\"{id}\" data-args='{args:?}'>").into_bytes())
                })?;
                Ok([&b"<main>"[..], &form, b"</main>"].concat())
            }
            "slow.php" => template::print("slow", &[]).map_err(|e| format!("{e:?}")),
            "trap.php" => core::arch::wasm32::unreachable(),
            "spin.php" => {
                let mut n = 0u64;
                loop {
                    n = black_box(n.wrapping_add(1));
                }
            }
            _ => Err(format!("no template {file}")),
        }
    }
}

hyscribe_sdk::theme!(TestTheme);
