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
use hyscribe_sdk::{Plugin, SdkError, Theme, Value, admin, blocks, hooks, options, template};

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
        Text => text,
        Title => title,
        Silent => silent,
        Dynamic => dynamic,
        Filtered => filtered,
        Described => described,
        Counted => counted,
        Pane => pane,
        Frame => frame,
        More => more,
        Classes => classes,
        Patterns => patterns,
        Sized => sized,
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
        &theme::register_block_pattern_category("t", "{\"label\":\"T\"}"),
        &theme::register_block_pattern_category("t", "{"),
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
        &customize::register_type(CustomizeKind::Section, "own-more", "<li></li>"),
        &customize::register_panel_type("own_panel", "a", "b"),
        &customize::register_type(CustomizeKind::Panel, "own", "a"),
        &customize::register_type(CustomizeKind::Control, "own", "<p></SCRIPT>"),
        &customize::register_type(CustomizeKind::Control, "own", "<!-- <p>"),
        &customize::register_type(CustomizeKind::Control, "o n", ""),
        &customize::register_type(CustomizeKind::Control, "", ""),
        &customize::register_type(CustomizeKind::Setting, "own", ""),
        &customize::register_type_like(CustomizeKind::Control, "own-color", "color"),
        &customize::change(
            CustomizeKind::Setting,
            "blogname",
            r#"{"transport":"postMessage"}"#,
        ),
        &customize::change(
            CustomizeKind::Setting,
            "blogname",
            r#"{"transport":"refresh","capability":"read"}"#,
        ),
        &customize::change(
            CustomizeKind::Panel,
            "p",
            r#"{"title":"P","description":"d","priority":1}"#,
        ),
        &customize::change(
            CustomizeKind::Section,
            "s",
            r#"{"title":"S","description":"","priority":2,"panel":"p","description_hidden":true}"#,
        ),
        &customize::change(
            CustomizeKind::Control,
            "c",
            r#"{"label":"C","description":"","priority":3,"section":"s","json":{"palette":[]}}"#,
        ),
        &customize::change(CustomizeKind::Partial, "x", r#"{"title":"X"}"#),
        &customize::change(CustomizeKind::Control, "c", "{"),
        &customize::change(CustomizeKind::Control, "c", "1"),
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
    if in_panels(note.as_ref()) {
        theme::register_nav_menus(&[("primary", "Primary"), ("footer", "Footer")]).map_err(why)?;
    }
    if note == Some(Value::Text("panels".into())) {
        theme::add_support("customize-selective-refresh-widgets", &[]).map_err(why)?;
    }
    // One that asks for HTML5 gets the comment lists of Twenty Twenty-One.
    if note == Some(Value::Text("html5".into())) {
        let kinds = Value::Json(r#"["comment-form","comment-list"]"#.into());
        theme::add_support("html5", &[kinds]).map_err(why)?;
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
    // The features of `reference/customize-refresh/refresh.php`.
    if refreshing(false)? {
        let header = Value::Json(r#"{"video":true,"width":1000,"height":250}"#.into());
        theme::add_support("custom-logo", &[]).map_err(why)?;
        theme::add_support("custom-header", &[header]).map_err(why)?;
        theme::add_support("custom-background", &[]).map_err(why)?;
    }
    Ok(Value::Null)
}

/// `init`: for a site that asks for them, the block patterns and categories
/// the option lists, a kind, a name and its properties a line.
fn patterns(_: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    let note = options::get("ext_note").map_err(why)?;
    let listed = note.as_ref().and_then(Value::text).unwrap_or_default();
    let listed = listed.strip_prefix("patterns\n").unwrap_or_default();
    for line in listed.lines() {
        let mut parts = line.splitn(3, '\t').map(String::from);
        let mut part = || parts.next().unwrap_or_default();
        let (kind, name, properties) = (part(), part(), part());
        match kind.as_str() {
            "category" => theme::register_block_pattern_category(&name, &properties),
            "style" => theme::register_block_style(&name, &properties),
            "support" => theme::add_support(&name, &[]),
            "tags" => tags(),
            "rendered" => rendered(&name, &properties),
            _ => theme::register_block_pattern(&name, &properties),
        }
        .map_err(why)?;
    }
    Ok(Value::Null)
}

/// Tags a theme's setup calls on `init`, where no page renders.
fn tags() -> Result<(), SdkError> {
    let text = [Value::Text("https://example.org/a".into())];
    template::print("esc_url", &text)?;
    template::print("wp_kses_post", &text)?;
    template::get("get_template_directory_uri", &[]).map(drop)
}

/// The pattern `name` of what `blocks` render as while `init` runs.
fn rendered(name: &str, blocks: &str) -> Result<(), SdkError> {
    let html = String::from_utf8_lossy(&blocks::do_blocks(blocks)?).replace('"', "'");
    let html = html.replace('\n', "");
    let properties = format!("{{\"title\":\"Rendered\",\"content\":\"{html}\"}}");
    theme::register_block_pattern(name, &properties)
}

/// Whether the option asks for menus: `menus`, or `panels` for widgets that
/// are refreshed by themselves too.
fn in_panels(note: Option<&Value>) -> bool {
    matches!(note.and_then(Value::text), Some("menus" | "panels"))
}

/// The assets of `reference/customize/hooks.php`, for a site that asks for them.
fn customizer(name: &str, after: &str, styled: bool) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    if options::get("ext_note").map_err(why)? != Some(Value::Text("customizer".into())) {
        return Ok(Value::Null);
    }
    let handle = format!("hyscribe-{name}");
    let script = Asset {
        kind: AssetKind::Script,
        handle: handle.clone(),
        src: format!("{name}.js"),
        deps: [after.into()].into(),
        version: Some("1.0".into()),
        placement: "true".into(),
    };
    assets::register(&script).map_err(why)?;
    assets::enqueue(AssetKind::Script, &handle).map_err(why)?;
    if styled {
        let style = Asset {
            kind: AssetKind::Style,
            src: format!("{name}.css"),
            deps: Vec::new(),
            placement: "all".into(),
            ..script
        };
        assets::register(&style).map_err(why)?;
        assets::enqueue(AssetKind::Style, &handle).map_err(why)?;
    }
    Ok(Value::Null)
}

/// `customize_controls_enqueue_scripts`.
fn pane(_: Vec<Value>) -> Answer {
    customizer("controls", "customize-controls", true)
}

/// `customize_preview_init`.
fn frame(_: Vec<Value>) -> Answer {
    customizer("preview", "customize-preview", false)
}

/// Whether the site asks for the partials of `reference/customize-refresh`,
/// and `own` for one of the theme's in place of core's logo.
fn refreshing(own: bool) -> Result<bool, String> {
    let note = options::get("ext_note").map_err(|e| format!("{e:?}"))?;
    let note = note.as_ref().and_then(Value::text);
    Ok(note == Some("refresh-own") || !own && note == Some("refresh"))
}

/// `widgets_init`: a footer sidebar, as Twenty Twenty-One registers it.
fn widgets(_: Vec<Value>) -> Answer {
    let args = r#"{"name":"Footer","id":"sidebar-1","before_widget":"<section id=\"%1$s\" class=\"widget %2$s\">","after_widget":"</section>","before_title":"<h2 class=\"widget-title\">","after_title":"</h2>"}"#;
    theme::register_sidebar(args).map_err(|e| format!("{e:?}"))?;
    Ok(Value::Null)
}

/// `customize_register`: a panel, a section, settings, a control and a
/// partial, as a theme adds them, with one replaced and one removed, or
/// nothing while `ext_note` is `bare`.
fn register(_: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    if options::get("ext_note").map_err(why)? == Some(Value::Text("bare".into())) {
        return Ok(Value::Null);
    }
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
    if options::get("ext_note").map_err(why)? == Some(Value::Text("types".into())) {
        types().map_err(why)?;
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
    if refreshing(false)? {
        partials()?;
    }
    Ok(Value::Null)
}

/// A type of each kind of the theme's own, one like core's, a control of
/// it, and core's site title presented otherwise.
fn types() -> Result<(), SdkError> {
    customize::register_panel_type("own-panel", "<li>panel</li>", "<li>frame</li>")?;
    customize::register_type(CustomizeKind::Section, "own-section", "<li>section</li>")?;
    customize::register_type(CustomizeKind::Control, "own-control", "<li>control</li>")?;
    customize::register_type_like(CustomizeKind::Control, "own-color", "color")?;
    let unlike = customize::register_type_like(CustomizeKind::Control, "own", "none");
    let taken = customize::register_type(CustomizeKind::Control, "color", "");
    if unlike.is_ok() || taken.is_ok() {
        return Err(SdkError::Failed("a type that cannot be registered".into()));
    }
    let color = r##"{"section":"title_tagline","settings":"hyscribe_plain","class":"WP_Customize_Color_Control","type":"own-color","json":{"palette":["#000000"]}}"##;
    customize::add(CustomizeKind::Control, "hyscribe_color", color, &[])?;
    let later = r#"{"transport":"postMessage"}"#;
    customize::change(CustomizeKind::Setting, "blogname", later)?;
    customize::change(
        CustomizeKind::Control,
        "hyscribe_color",
        r#"{"label":"Tint"}"#,
    )
}

/// The partials of `reference/customize-refresh/refresh.php`.
fn partials() -> Result<(), String> {
    let added: [(&str, &str, Option<Cb>); 6] = [
        (
            "hyscribe_mod",
            r#"{"selector":".hyscribe-text","settings":["hyscribe_text"],"container_inclusive":true,"fallback_refresh":false}"#,
            Some(Cb::Text),
        ),
        (
            "hyscribe_title",
            r#"{"selector":".site-title","settings":"blogname","type":"hyscribe"}"#,
            Some(Cb::Title),
        ),
        (
            "hyscribe_silent",
            r#"{"settings":["blogname"]}"#,
            Some(Cb::Silent),
        ),
        (
            "hyscribe_capped",
            r#"{"settings":["blogname"],"capability":"hyscribe_nobody"}"#,
            Some(Cb::Title),
        ),
        (
            "hyscribe_missing",
            r#"{"settings":["blogname","hyscribe_none"],"primary_setting":"hyscribe_none"}"#,
            Some(Cb::Title),
        ),
        ("hyscribe_gone", r#"{"settings":["blogname"]}"#, None),
    ];
    for (id, args, callback) in added {
        let callback = callback.map(|callback| ("render_callback", u32::from(callback)));
        let callbacks: Vec<_> = callback.into_iter().collect();
        customize::add(CustomizeKind::Partial, id, args, &callbacks)
            .map_err(|e| format!("{e:?}"))?;
    }
    customize::remove(CustomizeKind::Partial, "hyscribe_gone");
    if refreshing(true)? {
        let failing = [("render_callback", u32::from(Cb::Broken))];
        customize::add(CustomizeKind::Partial, "custom_logo", "{}", &failing)
            .map_err(|e| format!("{e:?}"))?;
    }
    // A setting whose callback answers null, which is no value to keep.
    let nothing = [("sanitize_callback", u32::from(Cb::Silent))];
    customize::add(CustomizeKind::Setting, "hyscribe_null", "{}", &nothing)
        .map_err(|e| format!("{e:?}"))
}

/// An argument as the JSON it crosses as.
fn json(value: Option<&Value>) -> String {
    match value {
        Some(Value::Json(json)) => json.clone(),
        Some(Value::Text(text)) => format!("\"{text}\""),
        Some(Value::Bool(on)) => format!("{on}"),
        _ => "null".into(),
    }
}

/// The `id` of the partial a callback is handed.
fn partial_id(args: &[Value], at: usize) -> String {
    let partial = json(args.get(at));
    let id = partial.split_once("\"id\":\"").map(|(_, rest)| rest);
    id.and_then(|rest| rest.split('"').next())
        .unwrap_or_default()
        .into()
}

/// The `render_callback` of `hyscribe_mod`: the mod, the partial and its container.
fn text(args: Vec<Value>) -> Answer {
    let held = theme::get_mod("hyscribe_text", None).map_err(|e| format!("{e:?}"))?;
    let held = held.as_ref().and_then(Value::text).unwrap_or_default();
    let (id, context) = (partial_id(&args, 0), json(args.get(1)));
    Ok(Value::Text(format!("<p>{held}|{id}|{context}</p>")))
}

/// The `render_callback` of `hyscribe_title`.
fn title(_: Vec<Value>) -> Answer {
    let name = [Value::Text("name".into()), Value::Text("display".into())];
    template::get("get_bloginfo", &name).map_err(|e| format!("{e:?}"))
}

/// A `render_callback` that prints nothing.
fn silent(_: Vec<Value>) -> Answer {
    Ok(Value::Null)
}

/// `customize_dynamic_partial_args`: the partial that is not registered.
fn dynamic(args: Vec<Value>) -> Answer {
    if args.get(1).and_then(Value::text) == Some("hyscribe_dynamic") {
        return Ok(Value::Json(r#"{"settings":["blogname"]}"#.into()));
    }
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// `customize_partial_render`: a mark after the one partial's markup.
fn filtered(args: Vec<Value>) -> Answer {
    if partial_id(&args, 1) == "hyscribe_mod" {
        return marked(&args, "<!--filtered-->");
    }
    Ok(args.into_iter().next().unwrap_or(Value::Null))
}

/// `customize_partial_render_hyscribe_dynamic`: what the filter is handed.
fn described(args: Vec<Value>) -> Answer {
    let (rendered, id) = (json(args.first()), partial_id(&args, 1));
    let context = json(args.get(2));
    Ok(Value::Text(format!("[{rendered},\"{id}\",{context}]")))
}

/// `customize_render_partials_response`: the partials asked for, counted.
fn counted(args: Vec<Value>) -> Answer {
    let response = json(args.first());
    let asked = json(args.get(2));
    let ids = ["custom_logo", "custom_header", "hyscribe_", "nope"];
    let count: usize = ids
        .iter()
        .map(|id| asked.matches(&format!("\"{id}")).count())
        .sum();
    // A list names its partials by number.
    let count = if asked.starts_with("[[") { 1 } else { count };
    let body = response.strip_suffix('}').unwrap_or(&response);
    Ok(Value::Json(format!("{body},\"hyscribe\":{count}}}")))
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

/// `sanitize_option_ext_note`: a size it refuses, one it warns of, one it
/// takes out of the option and one it stops at.
fn sized(args: Vec<Value>) -> Answer {
    let given = args.into_iter().next().unwrap_or(Value::Null);
    let held = match &given {
        Value::Json(json) => json.clone(),
        _ => return Ok(given),
    };
    let told = |message: &str, kind: &str| {
        admin::add_settings_error("ext_note", "ext_size", message, kind)
            .map_err(|e| format!("{e:?}"))
    };
    if held.contains(r#""size":"refused""#) {
        told("That size is refused.", "error")?;
    } else if held.contains(r#""size":"warned""#) {
        told("That size is odd.", "warning")?;
    } else if held.contains(r#""size":"broken""#) {
        panic!("a broken size");
    }
    Ok(Value::Json(held.replace(r#""size":"gone""#, "")))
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

/// `excerpt_more` while the site asks for it: the link Twenty Twenty-One
/// ends an excerpt with, of the post being rendered.
fn more(args: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    if options::get("ext_note").map_err(why)? != Some(Value::Text("excerpt".into())) {
        return Ok(args.into_iter().next().unwrap_or(Value::Null));
    }
    let link = template::get("get_permalink", &[]).map_err(why)?;
    let link = template::print("esc_url", &[link]).map_err(why)?;
    let title = template::get("get_the_title", &[]).map_err(why)?;
    Ok(Value::Text(format!(
        "&hellip; <a class=\"more-link\" href=\"{}\">Continue reading <span class=\"screen-reader-text\">{}</span></a>",
        String::from_utf8_lossy(&link),
        title.text().unwrap_or_default()
    )))
}

/// `body_class` while the site asks for it: the class Twenty Twenty-One
/// adds by the page's query.
fn classes(args: Vec<Value>) -> Answer {
    let why = |e: SdkError| format!("{e:?}");
    let given = args.into_iter().next().unwrap_or(Value::Null);
    let asked = options::get("ext_note").map_err(why)? == Some(Value::Text("excerpt".into()));
    match given {
        Value::Json(list) if asked => {
            let singular = template::is("is_singular", &[]).map_err(why)?;
            let class = if singular { "singular" } else { "hfeed" };
            let kept = list.trim_end_matches(']');
            Ok(Value::Json(format!("{kept},\"{class}\"]")))
        }
        given => Ok(given),
    }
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
        hooks::on_action("init", Cb::Patterns, 10, 0).map_err(why)?;
        hooks::on_action("widgets_init", Cb::Widgets, 10, 0).map_err(why)?;
        hooks::on_action("customize_register", Cb::Register, 10, 0).map_err(why)?;
        hooks::on_action("customize_controls_enqueue_scripts", Cb::Pane, 10, 0).map_err(why)?;
        hooks::on_action("customize_preview_init", Cb::Frame, 10, 0).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_text", Cb::Before, 5, 2).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_text", Cb::After, 20, 2).map_err(why)?;
        hooks::on_filter("customize_sanitize_hyscribe_typed", Cb::Before, 10, 2).map_err(why)?;
        hooks::on_filter("customize_validate_hyscribe_text", Cb::Notes, 20, 3).map_err(why)?;
        hooks::on_filter("customize_dynamic_partial_args", Cb::Dynamic, 10, 2).map_err(why)?;
        hooks::on_filter("customize_partial_render", Cb::Filtered, 10, 3).map_err(why)?;
        hooks::on_filter(
            "customize_partial_render_hyscribe_dynamic",
            Cb::Described,
            10,
            3,
        )
        .map_err(why)?;
        hooks::on_filter("customize_render_partials_response", Cb::Counted, 10, 3).map_err(why)?;
        hooks::on_filter("excerpt_more", Cb::More, 10, 1).map_err(why)?;
        hooks::on_filter("body_class", Cb::Classes, 10, 1).map_err(why)?;
        hooks::on_filter("sanitize_option_ext_note", Cb::Sized, 10, 1).map_err(why)?;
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

/// A page of the theme with its logo and header between marks.
fn refreshed() -> Result<Vec<u8>, String> {
    let print = |tag: &str| template::print(tag, &[]).map_err(|e| format!("{e:?}"));
    let mut page = b"<head>\n".to_vec();
    page.extend(print("wp_head")?);
    page.extend_from_slice(b"</head>\n<body><!--hs-->");
    page.extend(print("the_custom_logo")?);
    page.extend(print("the_custom_header_markup")?);
    page.extend_from_slice(b"<!--/hs-->\n");
    page.extend(print("wp_footer")?);
    page.extend_from_slice(b"</body>");
    Ok(page)
}

impl Theme for TestTheme {
    fn render(file: &str) -> Result<Vec<u8>, String> {
        match file {
            "index.php" | "front-page.php" if refreshing(false).unwrap_or(false) => refreshed(),
            // The head and footer come from the host, whose hooks reach
            // this theme's callbacks in its other instance.
            "index.php" => {
                let why = |e: SdkError| format!("{e:?}");
                let mut page = b"<head>\n".to_vec();
                page.extend(template::print("wp_head", &[]).map_err(why)?);
                page.extend_from_slice(b"</head>\n<main>index</main>\n");
                if template::is("is_customize_preview", &[]).map_err(why)? {
                    page.extend_from_slice(b"<!--previewed-->");
                }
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
                let note = options::get("ext_note").map_err(why)?;
                let panels = in_panels(note.as_ref());
                // The menu `Ext Values` where there is one, as
                // `reference/plugins/menus.php` prints it.
                for args in MENUS.into_iter().filter(|_| !panels) {
                    let args = [Value::Json(args.into())];
                    page.extend(template::print("wp_nav_menu", &args).map_err(why)?);
                }
                // A site that asks for menus gets those at its locations, and
                // the first, as `reference/customize-preview/menus.php` prints them.
                if panels {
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
