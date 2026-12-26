// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widgets and page templates of SDK 0.9, over the test extension.

use hyscribe_model::hooks::{Dispatch, ExtWidget};

use super::*;

/// `$args` as a widget's callback is handed them, and an instance.
fn arguments() -> [Value; 2] {
    let text = |name: &str, value: &str| (Key::String(name.into()), text(value));
    let wrappers = Value::Array(vec![
        text("before_widget", "<section id=\"ext_widget-2\">"),
        text("after_widget", "</section>"),
    ]);
    [wrappers, Value::Array(vec![text("title", "Hey")])]
}

/// The extension registers the widget and the template its manifest names,
/// and the request serves the widget's class and what its callback prints.
#[test]
fn an_extension_registers_a_widget_and_serves_it() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    let [widget] = extension.widgets() else {
        panic!("{:?}", extension.widgets());
    };
    assert_eq!(
        (
            widget.id_base.as_str(),
            widget.name.as_str(),
            widget.class_name.as_str(),
            widget.description.as_str()
        ),
        (
            "ext_widget",
            "Ext Widget",
            "widget_ext",
            "A widget of the test extension"
        )
    );
    let [template] = extension.page_templates() else {
        panic!("{:?}", extension.page_templates());
    };
    assert_eq!(template.file, "templates/ext-archive.php");
    let request = loaded.request(&TestSite::new());
    let class = ExtWidget {
        id_base: "ext_widget".into(),
        name: "Ext Widget".into(),
        class_name: "widget_ext".into(),
        description: "A widget of the test extension".into(),
    };
    assert_eq!(request.widget_forms(), std::slice::from_ref(&class));
    assert_eq!(request.widget_type("ext_widget"), Some(class));
    assert_eq!(request.widget_type("search"), None);
    let printed = request.render_widget("ext_widget", arguments());
    let wrappers =
        r#"{"before_widget":"<section id=\"ext_widget-2\">","after_widget":"<\/section>"}"#;
    let expected = format!("<b class=\"ext-widget\">{wrappers}|{{\"title\":\"Hey\"}}</b>");
    assert_eq!(printed, Some(expected.into_bytes()));
    assert_eq!(request.render_widget("search", arguments()), None);
    let title = |title: &str| {
        let title = (Key::String(b"title".to_vec()), text(title));
        Value::Array(vec![title])
    };
    let form = request.widget_form("ext_widget", "3", &title("a \"b\""));
    let form = String::from_utf8(form.unwrap()).unwrap();
    assert!(
        form.contains("name=\"widget-ext_widget[3][title]\""),
        "{form}"
    );
    assert!(form.contains("value=\"a &quot;b&quot;\""), "{form}");
    let update = |new| request.update_widget("ext_widget", [title(new), title("Old")]);
    let kept = update("<b>New</b>").unwrap();
    assert_eq!(kept.get_str("title"), Some(&text("New")));
    assert_eq!(kept.get_str("was"), Some(&text("Old")));
    assert_eq!(update("refuse"), Some(Value::Bool(false)));
    assert_eq!(request.widget_form("search", "3", &title("")), None);
    assert_eq!(request.update_widget("search", arguments()), None);
    // A disabled extension serves no widget.
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(request.widget_type("ext_widget"), None);
    assert_eq!(request.widget_forms(), []);
    assert_eq!(request.render_widget("ext_widget", arguments()), None);
    Ok(())
}

/// As in PHP's widget factory and global registry, the last registration of
/// an `id_base` supplies its display callback.
#[test]
fn the_last_widget_registration_of_a_base_wins() -> Result<(), Fault> {
    let loaded = load(&["ext", "other"], Limits::default())?;
    assert_eq!(
        loaded.extensions.widget_names.get("ext_widget"),
        Some(&(1, 0))
    );
    Ok(())
}

/// A widget no callback of a stopped extension answers is not printed.
#[test]
fn a_widget_of_a_stopped_extension_is_skipped() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    request.filter("ext_trap", Value::Null, &[]);
    assert_eq!(request.render_widget("ext_widget", arguments()), None);
    Ok(())
}

fn queried(post_type: Option<&str>, taxonomy: Option<&str>) -> Queried {
    Queried {
        post_type: post_type.map(String::from),
        taxonomy: taxonomy.map(String::from),
        ..Default::default()
    }
}

/// A request of a published page, the option `ext_shop_page` as it reads.
fn page(id: u64, held: Option<&str>) -> Queried {
    Queried {
        post_type: Some("page".into()),
        page: Some(id),
        options: held
            .map(|held| ("ext_shop_page".to_string(), held.as_bytes().to_vec()))
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

/// The page the administrator approved for the extension's option takes
/// its template while the option holds exactly that page; no other page,
/// no other value of the option and no other option does.
#[test]
fn template_include_takes_the_approved_page() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let own = "templates/ext-archive.php";
    assert_eq!(
        request.page_options().into_iter().collect::<Vec<_>>(),
        ["ext_shop_page"]
    );
    site.set_option("ext_template", own);
    let taken = request.template_include("page.php", &page(7502, Some("7502")));
    assert_eq!(taken.map(|included| included.file), Some(own.to_string()));
    for refused in [
        page(7503, Some("7503")),
        page(7503, Some("7502")),
        page(7502, Some("7503")),
        page(7502, Some("07502")),
        page(7502, Some("7502 ")),
        page(7502, Some("")),
        page(7502, None),
        Queried {
            page: None,
            ..page(7502, Some("7502"))
        },
    ] {
        assert_eq!(
            request.template_include("page.php", &refused),
            None,
            "{refused:?}"
        );
    }
    // The option, read as the request stands, is what decides.
    let moved = Queried {
        options: [("ext_shop_page".to_string(), b"7503".to_vec())].into(),
        ..page(7502, None)
    };
    assert_eq!(request.template_include("page.php", &moved), None);
    // A disabled extension takes no page, and asks for no option.
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(
        request.template_include("page.php", &page(7502, Some("7502"))),
        None
    );
    assert!(request.page_options().is_empty());
    Ok(())
}

/// `template_include`: a name the extension listed replaces the pick for
/// a request of its own post type or taxonomy, and for no other.
#[test]
fn template_include_takes_an_own_template_for_an_own_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let own = "templates/ext-archive.php";
    // No callback answer changes the pick.
    assert_eq!(
        request.template_include("single.php", &queried(Some("ext_item"), None)),
        None
    );
    site.set_option("ext_template", own);
    let included = request.template_include("single.php", &queried(Some("ext_item"), None));
    let included = included.expect("the extension's own template");
    assert_eq!((included.ext, included.file.as_str()), (0, own));
    let by_taxonomy = request.template_include("index.php", &queried(None, Some("ext_kind")));
    assert_eq!(by_taxonomy, Some(included.clone()));
    let both = request.template_include("index.php", &queried(Some("post"), Some("ext_kind")));
    assert_eq!(both, Some(included));
    // A request of core's, or of no type, keeps the theme's template.
    for kind in [
        queried(Some("post"), None),
        queried(None, Some("category")),
        queried(Some("post"), Some("category")),
        queried(None, None),
    ] {
        assert_eq!(
            request.template_include("single.php", &kind),
            None,
            "{kind:?}"
        );
    }
    // A name the extension did not list, or the pick itself, changes nothing.
    let own_request = queried(Some("ext_item"), None);
    site.set_option("ext_template", "templates/other.php");
    assert_eq!(request.template_include("single.php", &own_request), None);
    site.set_option("ext_template", "single.php");
    assert_eq!(request.template_include("single.php", &own_request), None);
    site.set_option("ext_template", "");
    assert_eq!(request.template_include("single.php", &own_request), None);
    Ok(())
}

/// A disabled extension takes no page.
#[test]
fn a_disabled_extension_takes_no_template() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_template", "templates/ext-archive.php");
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let own = queried(Some("ext_item"), None);
    assert_eq!(request.template_include("single.php", &own), None);
    Ok(())
}

/// A template name is taken only from the extension whose callback answered
/// it, never from another extension that owns a template of the same name.
#[test]
fn a_template_name_belongs_to_the_extension_that_answered() -> Result<(), Fault> {
    let mut loaded = load(&["ext", "other"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).expect("the only extensions reference");
    let first = Arc::get_mut(&mut extensions.list[0]).expect("the only extension reference");
    first.registered.post_types.clear();
    first.registered.taxonomies.clear();
    let second = Arc::get_mut(&mut extensions.list[1]).expect("the only extension reference");
    second
        .registered
        .hooks
        .retain(|hook| hook.hook != "template_include");
    let site = TestSite::new();
    site.set_option("ext_template", "templates/ext-archive.php");
    let own = queried(Some("ext_item"), None);
    assert!(second.owns(&own));
    let request = loaded.request(&site);
    assert_eq!(request.template_include("single.php", &own), None);
    Ok(())
}

/// A template prints in the extension's instance for rendering, the
/// theme's parts around it; a fault stops it for the request.
#[test]
fn a_page_template_prints_and_a_fault_stops_it() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_template", "templates/ext-archive.php");
    let own = queried(Some("ext_item"), None);
    let included = request.template_include("single.php", &own).unwrap();
    let printed = request.render_template(&included)?;
    let expected = "<main class=\"ext-template\">templates/ext-archive.php</main>";
    assert_eq!(String::from_utf8_lossy(&printed), expected);
    // The extension is not rendering, so it prints again.
    assert_eq!(request.render_template(&included)?, printed);
    // One that is rendering is not asked again.
    let busy = request.while_rendering(included.ext, || request.render_template(&included));
    assert_eq!(
        busy,
        Err(Fault::Refused("the extension is rendering".into()))
    );
    request.filter("ext_trap", Value::Null, &[]);
    let stopped = request.render_template(&included);
    assert_eq!(
        stopped,
        Err(Fault::Refused("stopped in this request".into()))
    );
    let extension = loaded.extensions.list().first().ok_or(Fault::Disabled)?;
    extension
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(request.render_template(&included), Err(Fault::Disabled));
    let missing = Included { ext: 9, ..included };
    assert_eq!(
        request.render_template(&missing),
        Err(Fault::Refused("no extension".into()))
    );
    Ok(())
}

/// A template whose callback answers an error is that error, in the
/// request's reports.
#[test]
fn a_page_template_that_refuses_answers_its_reason() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_template", "templates/ext-archive.php");
    site.set_option("ext_part", "refuse");
    let own = queried(Some("ext_item"), None);
    let included = request.template_include("single.php", &own).unwrap();
    assert_eq!(
        request.render_template(&included),
        Err(Fault::Guest(
            "HyScribe Test refuses: <b>no</b> & stop.".into()
        ))
    );
    Ok(())
}

/// The theme's parts as a call outside a page asks for them: none where
/// the theme has none, a name that is not a file, and a theme not there.
#[test]
fn the_theme_s_parts_are_served_with_their_limits() -> Result<(), Fault> {
    let loaded = load_with(Grants {
        comment_display: false,
        ..grants()
    })?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let answered = round(&request, "ext_part");
    let ok = "Ok([])".to_string();
    let bytes = r#"Err(SdkError::Failed("a file name"))"#;
    let no_theme = r#"Err(SdkError::Failed("Refused(\"no theme\")"))"#;
    let fail = format!("Err(SdkError::Failed(\"{FAIL}\"))");
    let long = r#"Err(SdkError::Invalid("a part's name is at most 255 bytes"))"#;
    let display =
        r#"Err(SdkError::Denied("a page's comments need [comments] display in the manifest"))"#;
    let steps = [ok.as_str(), bytes, no_theme, fail.as_str(), no_theme, long];
    let sidebar = [ok.as_str(), fail.as_str(), long, display];
    let steps = [&steps[..], &sidebar].concat().join(" ");
    let rest = answered.strip_prefix(&steps);
    assert!(
        rest.is_some_and(|rest| rest.contains("have_posts")),
        "{answered}"
    );
    // With the permission the site is asked.
    let loaded = load(&["ext"], Limits::default())?;
    let answered = round(&loaded.request(&site), "ext_part");
    assert!(
        !answered.contains("a page's comments need [comments] display in the manifest"),
        "{answered}"
    );
    assert!(answered.contains("comment_form"), "{answered}");
    Ok(())
}

/// Without `[templates] theme_part` a template prints the refusal in the
/// place of the theme's header and footer.
#[test]
fn a_template_without_the_theme_s_parts_prints_the_refusal() -> Result<(), Fault> {
    let loaded = load_with(Grants {
        theme_part: false,
        ..grants()
    })?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    site.set_option("ext_template", "templates/ext-archive.php");
    let included = request
        .template_include("single.php", &queried(Some("ext_item"), None))
        .unwrap();
    let printed = request.render_template(&included)?;
    let denied = r#"SdkError::Denied("the theme's header and footer need [templates] theme_part")"#;
    let expected =
        format!("{denied}<main class=\"ext-template\">templates/ext-archive.php</main>{denied}");
    assert_eq!(String::from_utf8_lossy(&printed), expected);
    Ok(())
}

/// The widget and the template the manifest does not name stop `init`.
#[test]
fn a_widget_or_a_template_the_manifest_does_not_name_stops_init() {
    let mut without = grants();
    without.widgets.remove("ext_widget");
    let denied = load_with(without).err();
    assert_eq!(
        denied,
        Some(Fault::Refused(
            "widget ext_widget is not in the manifest".into()
        ))
    );
    let mut without = grants();
    without.templates.clear();
    let denied = load_with(without).err();
    assert_eq!(
        denied,
        Some(Fault::Refused(
            "template templates/ext-archive.php is not in the manifest".into()
        ))
    );
}

/// The test extension loaded alone with `grants`.
fn load_with(grants: Grants) -> Result<Loaded, Fault> {
    let host = Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: guest::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    Ok(Loaded {
        host,
        extensions: Arc::new(Extensions::new(vec![Arc::new(extension)])),
        folders: vec![folder],
    })
}
