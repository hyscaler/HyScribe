// SPDX-License-Identifier: AGPL-3.0-or-later

//! The sidebars, widgets and widget types: `widgets.tsv` over
//! `reference/rest/widgets.sql`'s retrieved widgets, `widgets-default.tsv`
//! on the default install, whose widgets PHP stores as it reads them, and
//! the states in which `retrieve_widgets()` or `get_settings()` would
//! store them, or a widget is not the block widget.

use std::sync::OnceLock;

use hyscribe_model::hooks::{Dispatch, ExtWidget, scoped};
use hyscribe_render::classic::Sidebar;

use super::content::default_install_with;
use super::*;

const WIDGETS_SQL: &str = include_str!("../../../../reference/rest/widgets.sql");

fn retrieved() -> &'static Content {
    static CONTENT: OnceLock<Content> = OnceLock::new();
    CONTENT.get_or_init(|| default_install_with(WIDGETS_SQL))
}

#[test]
fn widgets_match_php() {
    let golden = include_str!("../../tests/golden/widgets.tsv");
    let goldens = [(retrieved(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &|_| false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((rest_cases(golden).len(), not_served), (6 * 35, 0));
}

/// The sidebars and widgets of the default install are answered as PHP
/// answers the refused check, and 501 to the administrator whose request
/// PHP would store; its widget types are served.
#[test]
fn stored_widgets_are_not_served() {
    let golden = include_str!("../../tests/golden/widgets-default.tsv");
    let refused = |case: &RestCase| case.flag("refused");
    let goldens = [(content::default_install(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &refused);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Only the administrator's four refused requests stay unserved: every
    // other one is answered as PHP answers the refused check.
    assert_eq!((rest_cases(golden).len(), not_served), (6 * 6, 4));
    // A visitor's OPTIONS is described as on a ported state, as PHP
    // answers anyone; a POST from one who fails the check is refused.
    let served = |method: &str| {
        let case = RestCase {
            who: "visitor".into(),
            method: method.into(),
            target: "/?rest_route=/wp/v2/widgets".into(),
            flags: String::new(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        serve_over(content::default_install(), &case).status
    };
    assert_eq!((served("OPTIONS"), served("POST")), (200, 401));
}

/// Where `retrieve_widgets()` would store, a request that fails the
/// widgets' permission check is answered as PHP answers it, without
/// PHP's store: 401 for a visitor and 403 for one without
/// `edit_theme_options`, on the list and the single routes alike, with the
/// 501 left for the administrator who passes it.
#[test]
fn refused_widget_requests_come_before_a_store() {
    let storing = with(&option("sidebars_widgets", r#"s:1:\"x\";"#));
    let targets = [
        "/?rest_route=/wp/v2/sidebars",
        "/?rest_route=/wp/v2/sidebars/wp_inactive_widgets",
        "/?rest_route=/wp/v2/sidebars/nope",
        "/?rest_route=/wp/v2/widgets",
        "/?rest_route=/wp/v2/widgets&sidebar=wp_inactive_widgets",
        "/?rest_route=/wp/v2/widgets/nope",
    ];
    for target in targets {
        let (visitor, editor, admin) = (
            get(storing, "visitor", target),
            get(storing, "editor", target),
            get(storing, "administrator", target),
        );
        assert_eq!(
            (visitor.status, editor.status, admin.status),
            (401, 403, 501),
            "{target}"
        );
        for (who, served, status) in [("visitor", &visitor, 401), ("editor", &editor, 403)] {
            let data = hyscribe_phpser::json_decode(&served.body).unwrap();
            assert_eq!(
                data.get_str("code"),
                Some(&text("rest_cannot_manage_widgets")),
                "{who} {target}"
            );
            let message = "Sorry, you are not allowed to manage widgets on this site.";
            assert_eq!(
                data.get_str("message"),
                Some(&text(message)),
                "{who} {target}"
            );
            assert_eq!(
                data.get_path(&["data", "status"]),
                Some(&Value::Int(status)),
                "{who} {target}"
            );
        }
    }
}

/// The default install with `rows` added, leaked for the tests.
fn with(rows: &str) -> &'static Content {
    Box::leak(Box::new(default_install_with(rows)))
}

/// An option's row, as mysqldump writes it.
fn option(name: &str, value: &str) -> String {
    format!("INSERT INTO `wp_options` VALUES (9950,'{name}','{value}','auto');\n")
}

/// The administrator's status for `target` over `content`.
fn status(content: &'static Content, target: &str) -> u16 {
    get(content, "administrator", target).status
}

/// `retrieve_widgets()` leaves nothing to store where the sidebars' widgets
/// are empty or only their version, and stores them changed for a list by
/// name, a string, or sidebars it maps to the inactive one; so does the
/// theme's widgets from before.
#[test]
fn widgets_php_would_store_are_not_served() {
    let sidebars = "/?rest_route=/wp/v2/sidebars";
    for empty in [r#"s:0:\"\";"#, r#"a:1:{s:13:\"array_version\";i:3;}"#] {
        let content = with(&option("sidebars_widgets", empty));
        assert_eq!(
            get(content, "administrator", sidebars).body,
            b"[]",
            "{empty}"
        );
        let inactive = get(
            content,
            "administrator",
            "/?rest_route=/wp/v2/sidebars/wp_inactive_widgets",
        );
        let data = hyscribe_phpser::json_decode(&inactive.body).unwrap();
        assert_eq!(data.get_str("widgets"), Some(&Value::Array(Vec::new())));
    }
    for stored in [
        r#"s:1:\"x\";"#,
        r#"a:2:{s:19:\"wp_inactive_widgets\";a:1:{s:1:\"k\";s:7:\"block-2\";}s:13:\"array_version\";i:3;}"#,
        r#"a:2:{s:9:\"sidebar-1\";a:1:{s:1:\"k\";s:7:\"block-2\";}s:13:\"array_version\";i:3;}"#,
        r#"a:6:{s:19:\"wp_inactive_widgets\";s:7:\"block-2\";s:18:\"orphaned_widgets_1\";a:1:{i:0;s:7:\"block-3\";}s:18:\"orphaned_widgets_2\";N;s:9:\"sidebar-1\";a:2:{i:0;s:7:\"block-4\";i:1;s:8:\"block-99\";}s:9:\"sidebar-2\";s:1:\"x\";s:13:\"array_version\";i:3;}"#,
    ] {
        assert_eq!(
            status(with(&option("sidebars_widgets", stored)), sidebars),
            501,
            "{stored}"
        );
    }
    let old = r#"a:1:{s:16:\"sidebars_widgets\";a:2:{s:4:\"time\";i:1;s:4:\"data\";a:0:{}}}"#;
    let mods = [WIDGETS_SQL, &option("theme_mods_twentytwentyfive", old)].concat();
    assert_eq!(status(with(&mods), sidebars), 501);
    // The block widgets listed as `retrieve_widgets()` leaves them, but in
    // another sidebar, with one that is no widget, missing some, or
    // without their version.
    let blocks = r#"i:0;s:7:\"block-2\";i:1;s:7:\"block-3\";i:2;s:7:\"block-4\";i:3;s:7:\"block-5\";i:4;s:7:\"block-6\";"#;
    let version = r#"s:13:\"array_version\";i:3;"#;
    for stored in [
        format!(r#"a:2:{{s:9:\"sidebar-1\";a:5:{{{blocks}}}{version}}}"#),
        format!(
            r#"a:2:{{s:19:\"wp_inactive_widgets\";a:6:{{{blocks}i:5;s:8:\"block-99\";}}{version}}}"#
        ),
        format!(r#"a:2:{{s:19:\"wp_inactive_widgets\";a:1:{{i:0;s:7:\"block-2\";}}{version}}}"#),
        format!(r#"a:1:{{s:19:\"wp_inactive_widgets\";a:5:{{{blocks}}}}}"#),
    ] {
        assert_eq!(
            status(with(&option("sidebars_widgets", &stored)), sidebars),
            501,
            "{stored}"
        );
    }
    let stored = format!(r#"a:2:{{s:19:\"wp_inactive_widgets\";a:5:{{{blocks}}}{version}}}"#);
    assert_eq!(
        status(with(&option("sidebars_widgets", &stored)), sidebars),
        200
    );
}

/// `get_settings()` stores a widget's settings that are missing, `false`
/// or in the old form; settings that are not an array are none.
#[test]
fn widget_settings_php_would_store_are_not_served() {
    let sidebars = "/?rest_route=/wp/v2/sidebars";
    for stored in ["b:0;", "a:1:{i:2;a:0:{}}"] {
        let rows = [WIDGETS_SQL, &option("widget_text", stored)].concat();
        assert_eq!(status(with(&rows), sidebars), 501, "{stored}");
    }
    let rows = [WIDGETS_SQL, &option("widget_text", r#"s:1:\"x\";"#)].concat();
    assert_eq!(status(with(&rows), sidebars), 200);
    let base = retrieved();
    let mut options = base.options.clone();
    options.remove("widget_text");
    let missing: &'static Content = Box::leak(Box::new(Content {
        options,
        usermeta: base.usermeta.clone(),
        users: base.users.clone(),
        reads: base.reads,
        ..Content::default()
    }));
    assert_eq!(status(missing, sidebars), 501);
}

/// The form alone, or the instance alone, as `_fields` asks for them.
#[test]
fn a_widget_s_form_or_instance_is_served_alone() {
    let target = "/?rest_route=/wp/v2/widgets/block-2&context=edit&_fields=";
    for field in ["rendered_form", "instance"] {
        let served = get(retrieved(), "administrator", &format!("{target}{field}"));
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        let value = data.get_str(field).cloned().unwrap_or_default();
        assert!(!matches!(value, Value::Null), "{field}");
    }
}

/// Only the block widget's form and instance are ported, with content
/// that is a string and the salts to sign it.
#[test]
fn other_widgets_forms_are_not_served() {
    let text = r#"a:2:{i:2;a:1:{s:4:\"text\";s:1:\"x\";}s:12:\"_multiwidget\";i:1;}"#;
    let listed = r#"a:2:{s:19:\"wp_inactive_widgets\";a:6:{i:0;s:7:\"block-2\";i:1;s:7:\"block-3\";i:2;s:7:\"block-4\";i:3;s:7:\"block-5\";i:4;s:7:\"block-6\";i:5;s:6:\"text-2\";}s:13:\"array_version\";i:3;}"#;
    let rows = [
        option("widget_text", text),
        option("sidebars_widgets", listed),
    ];
    let content = with(&rows.concat().replace("9950,'sidebars", "9951,'sidebars"));
    let widgets = "/?rest_route=/wp/v2/widgets";
    let served = get(content, "administrator", widgets);
    assert!(String::from_utf8_lossy(&served.body).contains(r#""id":"text-2""#));
    assert_eq!(status(content, &format!("{widgets}&context=edit")), 501);
    let number = r#"a:2:{i:2;a:1:{s:7:\"content\";i:5;}s:12:\"_multiwidget\";i:1;}"#;
    let listed = r#"a:2:{s:19:\"wp_inactive_widgets\";a:1:{i:0;s:7:\"block-2\";}s:13:\"array_version\";i:3;}"#;
    let rows = [
        option("widget_block", number),
        option("sidebars_widgets", listed),
    ];
    let content = with(&rows.concat().replace("9950,'sidebars", "9951,'sidebars"));
    assert_eq!(status(content, widgets), 200);
    assert_eq!(status(content, &format!("{widgets}&context=edit")), 501);
    let unsalted = Oracle {
        salts: false,
        ..Oracle::over(retrieved(), false)
    };
    let case = RestCase {
        who: "administrator".into(),
        method: "GET".into(),
        target: format!("{widgets}/block-2&context=edit"),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    assert_eq!(serve_with(&unsalted, &case).status, 501);
}

/// `OPTIONS` over the widgets' and sidebars' routes is the route's
/// description for anyone, so a visitor cannot tell a stored form of the
/// widgets from a ported one by its status; the administrator, whose
/// `Allow` header would store them, still gets 501.
#[test]
fn options_do_not_tell_visitors_the_stored_form() {
    let storing = with(&option("sidebars_widgets", r#"s:1:\"x\";"#));
    let options = |content: &'static Content, who: &str, target: &str| {
        let case = RestCase {
            who: who.into(),
            method: "OPTIONS".into(),
            target: target.into(),
            flags: String::new(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        serve_over(content, &case)
    };
    for route in ["sidebars", "sidebars/x", "widgets", "widgets/x"] {
        let target = format!("/?rest_route=/wp/v2/{route}");
        for who in ["visitor", "editor"] {
            let stored = options(storing, who, &target);
            let ported = options(retrieved(), who, &target);
            assert_eq!(stored.status, 200, "{who} {route}");
            assert_eq!(stored.body, ported.body, "{who} {route}");
        }
        assert_eq!(
            options(storing, "administrator", &target).status,
            501,
            "{route}"
        );
    }
}

/// An extension's class with its form.
struct Promo;

impl Dispatch for Promo {
    fn attached(&self, _: &str) -> bool {
        false
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn widget_type(&self, id_base: &str) -> Option<ExtWidget> {
        self.widget_forms()
            .into_iter()
            .find(|own| own.id_base == id_base)
    }
    fn widget_forms(&self) -> Vec<ExtWidget> {
        vec![ExtWidget {
            id_base: "promo".into(),
            name: "Promo &quot;one&quot;".into(),
            class_name: "widget_promo".into(),
            description: "A promo".into(),
        }]
    }
}

/// The retrieved install with an extension's widget, whose sidebars list it,
/// a text widget and one no class has.
pub(super) fn listing() -> Oracle {
    let settings = |value: &str| format!(r#"a:2:{{i:2;{value}s:12:\"_multiwidget\";i:1;}}"#);
    let promo = settings(r#"a:1:{s:5:\"title\";s:1:\"x\";}"#);
    let written = settings(r#"a:1:{s:4:\"text\";s:1:\"x\";}"#);
    let rows = [
        WIDGETS_SQL,
        &option("widget_promo", &promo).replace("9950", "9951"),
        &option("widget_text", &written).replace("9950", "9952"),
    ];
    let listed = |ids: &[&str]| crate::response::list(ids.iter().map(|id| text(*id)).collect());
    let key = |name: &str| Key::String(name.into());
    let sidebar = Sidebar {
        id: b"sidebar-1".to_vec(),
        name: b"Footer".to_vec(),
        class: Vec::new(),
        before_widget: b"%3$s".to_vec(),
        after_widget: Vec::new(),
        before_title: Vec::new(),
        after_title: Vec::new(),
        before_sidebar: Vec::new(),
        after_sidebar: Vec::new(),
        args: vec![(key("id"), text("sidebar-1"))],
    };
    Oracle {
        sidebars: vec![sidebar],
        retrieved: Some(vec![
            (
                key("wp_inactive_widgets"),
                listed(&["block-2", "gone-2", "text-2", "promo-2"]),
            ),
            (key("sidebar-1"), listed(&["block-3"])),
        ]),
        ..Oracle::over(with(&rows.concat()), false)
    }
}

/// [`answered`] with the extension of [`Promo`] running.
fn asked(site: &Oracle, route: (&str, &str), body: &str, after: (&Oracle, Outcome)) -> Served {
    let promo: std::sync::Arc<dyn Dispatch> = std::sync::Arc::new(Promo);
    scoped(&promo, || answered(site, route, body, after))
}

/// What the administrator's `method` to `/wp/v2/{route}` with the JSON
/// `body` comes to over `site`, a write answered over `after` as `outcome`.
fn answered(
    site: &Oracle,
    (method, route): (&str, &str),
    body: &str,
    (after, outcome): (&Oracle, Outcome),
) -> Served {
    let (path, query) = route.split_once('?').unwrap_or((route, ""));
    let get = parse_str(query.as_bytes());
    let get = get.as_array().unwrap_or_default().to_vec();
    let route = format!("/wp/v2/{path}");
    let request = Request {
        method,
        route: route.as_bytes(),
        uri: b"/",
        get: &get,
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        method_override: None,
        content_type: Some(b"application/json"),
        body: body.as_bytes(),
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        host: None,
        now: 0,
        client: None,
    };
    let answered = match crate::answer(site, &request) {
        Answer::Write(pending) => crate::written(after, &request, *pending, outcome),
        answered => answered,
    };
    answered.served().unwrap()
}

/// A form that deletes the widget is not taken for one that leaves it, and a
/// request that changes nothing tells no extension of a save.
#[test]
fn a_widget_s_form_deletes_changes_or_leaves_it() {
    let site = listing();
    let put = |body: &str| {
        let route = ("PUT", "widgets/block-2");
        let ask = || answered(&site, route, body, (&site, Outcome::Written(2)));
        let (served, fired) = hyscribe_testkit::hooks::recorded(&[], ask);
        let saved = fired
            .iter()
            .any(|fired| fired.0 == "rest_after_save_widget");
        (served.status, saved)
    };
    assert_eq!(put(r#"{"form_data":"delete_widget=1"}"#), (501, false));
    assert_eq!(put(r#"{"form_data":"delete_widget="}"#), (200, false));
    let changed = r#"{"form_data":"widget-block[2][content]=x"}"#;
    assert_eq!(put(changed), (200, true));
}

/// The actions of the widgets' writes are handed WordPress's arguments: a
/// saved widget with the sidebar it was in, one only moved none at all.
#[test]
fn the_actions_of_a_widget_s_writes_name_its_sidebar() {
    let mut site = listing();
    site.sidebars[0].before_widget = b"<div>".to_vec();
    let told = |hook: &str, route: (&str, &str), body: &str| {
        let ask = || answered(&site, route, body, (&site, Outcome::Written(2)));
        let (served, fired) = hyscribe_testkit::hooks::recorded(&[], ask);
        assert!(served.status < 300, "{route:?}");
        let mut fired = fired.into_iter().filter(|fired| fired.0 == hook);
        fired.next().map(|(_, _, args)| args)
    };
    let inactive = || text("wp_inactive_widgets");
    let method = |request: &Value| {
        let Value::Object { class, properties } = request else {
            panic!("{request:?}");
        };
        assert_eq!(class, b"WP_REST_Request");
        hyscribe_phpser::lookup(properties, "method").cloned()
    };
    let hook = "rest_after_save_widget";
    let route = ("PUT", "widgets/block-2");
    assert_eq!(told(hook, route, r#"{"sidebar":"sidebar-1"}"#), None);
    let both = r#"{"sidebar":"sidebar-1","form_data":"widget-block[2][content]=x"}"#;
    let args = told(hook, route, both).unwrap();
    assert_eq!(args[..2], [text("block-2"), inactive()]);
    assert_eq!(method(&args[2]), Some(text("PUT")));
    assert_eq!(args[3], Value::Bool(false));

    for body in ["{}", r#"{"force":true}"#] {
        let route = ("DELETE", "widgets/block-2");
        let args = told("rest_delete_widget", route, body).unwrap();
        assert_eq!(args[..2], [text("block-2"), inactive()], "{body}");
        assert!(matches!(&args[2], Value::Object { class, .. } if class == b"WP_REST_Response"));
        assert_eq!(method(&args[3]), Some(text("DELETE")));
    }

    let hook = "rest_save_sidebar";
    let body = r#"{"widgets":["block-2"]}"#;
    let args = told(hook, ("PUT", "sidebars/wp_inactive_widgets"), body).unwrap();
    let named = object([("id", inactive()), ("name", text("Inactive widgets"))]);
    assert_eq!(args[0], named);
    assert_eq!(method(&args[1]), Some(text("PUT")));
    let args = told(hook, ("PUT", "sidebars/sidebar-1"), body).unwrap();
    assert_eq!(args[0], Value::Array(site.sidebars[0].args.clone()));
}

/// A preview is the site's page for the widget and the instance it is sent.
#[test]
fn a_widget_is_previewed_with_its_instance() {
    let site = listing();
    let route = ("POST", "widget-types/block/render");
    let sent = r#"{"instance":{"hash":"x"}}"#;
    let served = asked(&site, route, sent, (&site, Outcome::Written(0)));
    assert_eq!(served.status, 200);
    let preview = br#"{"preview":"block {\"hash\":\"x\"}"}"#;
    assert_eq!(served.body, preview);
}

/// An instance is signed only where the answer has it.
#[test]
fn an_instance_is_made_where_it_is_shown() {
    let unsalted = Oracle {
        salts: false,
        ..listing()
    };
    let get = |query: &str| {
        let route = format!("widgets/block-2{query}");
        let after = (&unsalted, Outcome::Written(0));
        asked(&unsalted, ("GET", &route), "", after).status
    };
    assert_eq!(get("?_fields=instance"), 200);
    assert_eq!(get("?context=edit&_fields=id"), 200);
    assert_eq!(get("?context=edit&_fields=instance"), 501);
}

/// A sidebar is inactive under a block theme, which has none on its pages.
#[test]
fn a_block_theme_s_sidebar_is_inactive() {
    let site = listing();
    let route = ("GET", "sidebars/sidebar-1");
    let served = asked(&site, route, "", (&site, Outcome::Written(0)));
    let sidebar = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(sidebar.get_str("status"), Some(&text("inactive")));
}

/// Requests to the widgets' routes PHP serves in ways not ported, and those
/// it refuses.
#[test]
fn widget_writes_not_ported_are_not_served() {
    let site = listing();
    let unsalted = Oracle {
        salts: false,
        ..listing()
    };
    let signed = r#"{"instance":{"encoded":"YTowOnt9","hash":"x"}}"#;
    let form = |form: &str| format!(r#"{{"id_base":"text","form_data":"{form}"}}"#);
    let written = || Outcome::Written(2);
    for (method, route, body, status) in [
        ("PUT", "widgets/block-99999999999999999999", "{}", 501),
        ("PUT", "widgets/block-9", "{}", 404),
        ("DELETE", "widgets/block-9", "{}", 404),
        ("PUT", "sidebars/nope", r#"{"widgets":[]}"#, 501),
        ("POST", "widgets", &form(""), 501),
        ("POST", "widgets", &form("widget-text=x"), 501),
        (
            "POST",
            "widgets",
            &form("widget-text[2][text]=x&delete_widget=1"),
            501,
        ),
        ("POST", "widgets", &form("id_base=text"), 501),
        (
            "POST",
            "widgets",
            r#"{"id_base":"promo","instance":{"raw":{"a":1}}}"#,
            400,
        ),
        // The text widget's form is not printed here.
        ("PUT", "widgets/text-2", r#"{"sidebar":"sidebar-1"}"#, 501),
        ("DELETE", "widgets/text-2", r#"{"force":true}"#, 501),
        (
            "POST",
            "widget-types/text/encode",
            r#"{"id":"text","form_data":"widget-text[2][text]=x"}"#,
            501,
        ),
        // A site that draws no previews.
        ("POST", "widget-types/text/render", "{}", 501),
        (
            "POST",
            "widget-types/block/render",
            r#"{"instance":7}"#,
            400,
        ),
    ] {
        let served = asked(&site, (method, route), body, (&site, written()));
        assert_eq!(served.status, status, "{method} {route} {body}");
    }
    let encode = ("POST", "widget-types/block/encode");
    let served = asked(&unsalted, encode, signed, (&unsalted, written()));
    assert_eq!(served.status, 501);
    // The salts are gone by the time the answer is made.
    let instance = object([("content", text("x"))]);
    let made = || Outcome::Cached(vec![("block".into(), instance.clone())]);
    let sent = r#"{"form_data":"widget-block[2][content]=x"}"#;
    assert_eq!(asked(&site, encode, sent, (&site, made())).status, 200);
    assert_eq!(asked(&site, encode, sent, (&unsalted, made())).status, 501);
    let delete = ("DELETE", "widgets/block-2");
    assert_eq!(asked(&site, delete, "", (&site, written())).status, 200);
    assert_eq!(asked(&site, delete, "", (&unsalted, written())).status, 501);
}

/// A widget a sidebar lists that no class registered is left out of the list
/// and refused alone; one whose sidebar's markup is not ported is 501.
#[test]
fn listed_widgets_no_class_has_are_refused() {
    let site = listing();
    let get = |route: &str| asked(&site, ("GET", route), "", (&site, Outcome::Written(0)));
    let ids = |served: Served| {
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        let widgets = data.as_array().unwrap().iter();
        let ids = widgets.map(|(_, widget)| widget.get_str("id").unwrap().to_php_string());
        ids.map(|id| String::from_utf8(id).unwrap())
            .collect::<Vec<_>>()
    };
    let inactive = "widgets?sidebar=wp_inactive_widgets";
    assert_eq!(ids(get(inactive)), ["block-2", "text-2", "promo-2"]);
    let gone = get("widgets/gone-2");
    assert_eq!(gone.status, 500);
    let gone = hyscribe_phpser::json_decode(&gone.body).unwrap();
    assert_eq!(gone.get_str("code"), Some(&text("rest_invalid_widget")));
    assert_eq!(get("widgets/block-3").status, 501);
}

/// An extension's class is a widget type, in the order of the IDs, and its
/// instance is given encoded alone.
#[test]
fn an_extension_s_class_is_a_widget_type() {
    let site = listing();
    let get = |route: &str| {
        let served = asked(&site, ("GET", route), "", (&site, Outcome::Written(0)));
        assert_eq!(served.status, 200, "{route}");
        hyscribe_phpser::json_decode(&served.body).unwrap()
    };
    let types = get("widget-types");
    let ids: Vec<Vec<u8>> = types
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, own)| own.get_str("id").unwrap().to_php_string())
        .collect();
    assert!(ids.is_sorted() && ids.contains(&b"promo".to_vec()));
    let own = get("widget-types/promo");
    assert_eq!(own.get_str("name"), Some(&text("Promo \"one\"")));
    assert_eq!(own.get_str("description"), Some(&text("A promo")));
    assert_eq!(own.get_str("classname"), Some(&text("widget_promo")));
    assert_eq!(own.get_str("is_multi"), Some(&Value::Bool(true)));
    let instance = get("widgets/promo-2?context=edit&_fields=instance");
    let instance = instance.get_str("instance").unwrap();
    assert!(instance.get_str("encoded").is_some() && instance.get_str("raw").is_none());
}

/// The error code of `served`, `None` for an answer that is none.
fn code(served: &Served) -> Option<String> {
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    let code = data.get_str("code")?.to_php_string();
    Some(String::from_utf8(code).unwrap())
}

/// A widget is made from an instance the site signed, and one that is
/// changed, unsigned or of no class is refused.
#[test]
fn a_widget_is_made_from_the_instance_the_site_signed() {
    let site = listing();
    let written = || Outcome::Written(2);
    let instance = br#"a:1:{s:7:"content";s:1:"x";}"#;
    let encoded = hyscribe_phpser::base64_encode(instance);
    let hash = site.wp_hash(instance).unwrap();
    let signed = |base: &str, hash: &str| {
        format!(r#"{{"id_base":"{base}","instance":{{"encoded":"{encoded}","hash":"{hash}"}}}}"#)
    };
    let made = asked(
        &site,
        ("POST", "widgets"),
        &signed("block", &hash),
        (&site, written()),
    );
    let widget = hyscribe_phpser::json_decode(&made.body).unwrap();
    assert_eq!(made.status, 201);
    assert_eq!(widget.get_str("id"), Some(&text("block-2")));
    assert_eq!(
        widget.get_str("sidebar"),
        Some(&text("wp_inactive_widgets"))
    );
    for body in [
        signed("block", "x"),
        signed("nope", &hash),
        r#"{"sidebar":"sidebar-1"}"#.into(),
        r#"{"id_base":"block","instance":{"hash":"x"}}"#.into(),
    ] {
        let served = asked(&site, ("POST", "widgets"), &body, (&site, written()));
        assert_eq!(served.status, 400, "{body}");
        assert_eq!(
            code(&served).as_deref(),
            Some("rest_invalid_widget"),
            "{body}"
        );
    }
    let raw = r#"{"id_base":"block","instance":{"raw":{"content":"x"}}}"#;
    let made = asked(&site, ("POST", "widgets"), raw, (&site, written()));
    assert_eq!(made.status, 201);
    // A class's form is made of the instance alone where no form is sent.
    let body = signed("block", &hash);
    let encode = ("POST", "widget-types/block/encode");
    let served = asked(&site, encode, &body, (&site, written()));
    let shown = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(served.status, 200);
    let shown = shown.get_path(&["instance", "hash"]);
    assert_eq!(shown, Some(&text(hash)));
}

/// A widget deleted for good is answered as it was, and a sidebar with the
/// widgets it holds.
#[test]
fn a_deleted_widget_and_a_changed_sidebar_are_answered() {
    let site = listing();
    let ask = |method: &str, route: &str, body: &str| {
        let served = asked(&site, (method, route), body, (&site, Outcome::Written(0)));
        assert_eq!(served.status, 200, "{method} {route}");
        hyscribe_phpser::json_decode(&served.body).unwrap()
    };
    let gone = ask("DELETE", "widgets/block-2", r#"{"force":true}"#);
    assert_eq!(gone.get_str("deleted"), Some(&Value::Bool(true)));
    let id = gone.get_path(&["previous", "id"]);
    assert_eq!(id, Some(&text("block-2")));
    let about = gone.get_path(&["_links", "about"]);
    assert!(about.is_some(), "{gone:?}");
    let alone = ask(
        "DELETE",
        "widgets/block-2?_fields=deleted",
        r#"{"force":true}"#,
    );
    assert_eq!(alone, object([("deleted", Value::Bool(true))]));
    let sidebar = ask(
        "PUT",
        "sidebars/wp_inactive_widgets",
        r#"{"widgets":["block-2"]}"#,
    );
    assert_eq!(sidebar.get_str("id"), Some(&text("wp_inactive_widgets")));
}

/// A core widget without settings has an empty object for its raw instance.
#[test]
fn an_empty_instance_is_an_empty_object() {
    let empty = r#"a:2:{i:2;a:0:{}s:12:\"_multiwidget\";i:1;}"#;
    let rows = [WIDGETS_SQL, &option("widget_search", empty)].concat();
    let listed = crate::response::list(vec![text("search-2")]);
    let site = Oracle {
        retrieved: Some(vec![(Key::String(b"wp_inactive_widgets".to_vec()), listed)]),
        ..Oracle::over(with(&rows), false)
    };
    let route = "widgets/search-2?context=edit&_fields=instance";
    let served = asked(&site, ("GET", route), "", (&site, Outcome::Written(0)));
    let body = String::from_utf8(served.body).unwrap();
    assert_eq!(served.status, 200);
    assert!(body.contains(r#""raw":{}"#), "{body}");
}

/// A site with a `show_in_rest` sidebar (`sidebar-1`), a private sidebar
/// (`sidebar-2`) and inactive widgets.
fn shown_site() -> Oracle {
    let listed = |ids: &[&str]| crate::response::list(ids.iter().map(|id| text(*id)).collect());
    let key = |name: &str| Key::String(name.into());
    let public = Sidebar {
        id: b"sidebar-1".to_vec(),
        name: b"Main".to_vec(),
        class: b"main-side".to_vec(),
        before_widget: b"<section id=\"%1$s\" class=\"widget %2$s\">".to_vec(),
        after_widget: b"</section>".to_vec(),
        before_title: b"<h2>".to_vec(),
        after_title: b"</h2>".to_vec(),
        before_sidebar: Vec::new(),
        after_sidebar: Vec::new(),
        args: vec![(key("show_in_rest"), Value::Bool(true))],
    };
    let private = Sidebar {
        id: b"sidebar-2".to_vec(),
        name: b"Private".to_vec(),
        args: Vec::new(),
        ..public.clone()
    };
    Oracle {
        sidebars: vec![public, private],
        retrieved: Some(vec![
            (key("sidebar-1"), listed(&["block-2", "block-3"])),
            (key("sidebar-2"), listed(&["block-5"])),
            (key("wp_inactive_widgets"), listed(&["block-4"])),
        ]),
        ..Oracle::over(retrieved(), false)
    }
}

/// A REST request sent to `site` as `who`.
fn sent(site: &Oracle, who: &str, method: &str, target: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: method.into(),
        target: target.into(),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    serve_with(site, &case)
}

/// A JSON REST request sent to `site` as `who`.
fn sent_json(site: &Oracle, who: &str, method: &str, target: &str, body: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: method.into(),
        target: target.into(),
        flags: "json".into(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: body.as_bytes().to_vec(),
    };
    serve_with(site, &case)
}

/// Asserts that `body` never holds a widget's form, raw or encoded instance.
fn assert_no_widget_settings(body: &[u8], what: &str) {
    let text = String::from_utf8_lossy(body);
    for secret in [
        "rendered_form",
        "\"instance\"",
        "\"encoded\"",
        "\"hash\"",
        "\"raw\"",
    ] {
        assert!(!text.contains(secret), "{what} leaked {secret}: {text}");
    }
}

/// On a `show_in_rest` sidebar, `context=edit` on the widgets' routes needs
/// `edit_theme_options`, while `view` and `embed` keep the rendered widget
/// without its form or instance.
#[test]
fn widget_edit_context_needs_edit_theme_options() {
    let site = shown_site();
    let edit_targets = [
        "/?rest_route=/wp/v2/widgets&context=edit",
        "/?rest_route=/wp/v2/widgets&context=edit&sidebar=sidebar-1",
        "/?rest_route=/wp/v2/widgets&context=edit&sidebar=sidebar-2",
        "/?rest_route=/wp/v2/widgets&context=edit&_embed=about",
        "/?rest_route=/wp/v2/widgets/block-3&context=edit",
    ];
    for target in edit_targets {
        for (who, want) in [("visitor", 401), ("editor", 403)] {
            let get = sent(&site, who, "GET", target);
            assert_eq!(get.status, want, "{who} GET {target}");
            assert!(
                !rest_headers(&get.headers)
                    .iter()
                    .any(|line| line.starts_with("allow:")),
                "{who} GET {target}: {:?}",
                get.headers
            );
            let data = hyscribe_phpser::json_decode(&get.body).unwrap();
            assert_eq!(
                data.get_str("code"),
                Some(&text("rest_forbidden_context")),
                "{who} {target}"
            );
            assert_eq!(
                data.get_str("message"),
                Some(&text("Sorry, you are not allowed to edit widgets.")),
                "{who} {target}"
            );
            assert_eq!(
                data.get_path(&["data", "status"]),
                Some(&Value::Int(i64::from(want))),
                "{who} {target}"
            );
            let head = sent(&site, who, "HEAD", target);
            assert_eq!(head.status, want, "{who} HEAD {target}");
            assert!(head.body.is_empty(), "{who} HEAD {target}");
            assert!(
                !rest_headers(&head.headers)
                    .iter()
                    .any(|line| line.starts_with("allow:")),
                "{who} HEAD {target}"
            );
        }
        // Administrators still get the form and signed raw instance.
        let admin = sent(&site, "administrator", "GET", target);
        assert_eq!(admin.status, 200, "admin {target}");
        let body = String::from_utf8_lossy(&admin.body);
        assert!(body.contains("\"rendered_form\""), "{target}");
        assert!(body.contains("\"instance\""), "{target}");
        assert!(body.contains("\"raw\""), "{target}");
    }
    // `context=edit` in a JSON body is refused the same way.
    for (who, want) in [("visitor", 401), ("editor", 403)] {
        let served = sent_json(
            &site,
            who,
            "GET",
            "/?rest_route=/wp/v2/widgets",
            r#"{"context":"edit"}"#,
        );
        assert_eq!(served.status, want, "{who} json body");
        assert_eq!(
            code(&served).as_deref(),
            Some("rest_forbidden_context"),
            "{who} json body"
        );
    }
    // Inactive, private and missing widgets keep `rest_cannot_manage_widgets`.
    for id in ["block-4", "block-5", "nope"] {
        let target = format!("/?rest_route=/wp/v2/widgets/{id}&context=edit");
        for (who, want) in [("visitor", 401), ("editor", 403)] {
            let served = sent(&site, who, "GET", &target);
            assert_eq!(served.status, want, "{who} {target}");
            assert_eq!(
                code(&served).as_deref(),
                Some("rest_cannot_manage_widgets"),
                "{who} {target}"
            );
        }
    }
    // `view` and `embed` keep the rendered widget without its settings, even
    // when `_fields` asks for them.
    let public_targets = [
        "/?rest_route=/wp/v2/widgets",
        "/?rest_route=/wp/v2/widgets&context=view",
        "/?rest_route=/wp/v2/widgets&context=embed",
        "/?rest_route=/wp/v2/widgets&_fields=id,rendered,rendered_form,instance",
        "/?rest_route=/wp/v2/widgets/block-3",
        "/?rest_route=/wp/v2/widgets/block-3&context=view&_fields=id,rendered,rendered_form,instance",
        "/?rest_route=/wp/v2/widgets/block-3&context=embed&_fields=id,rendered,rendered_form,instance",
    ];
    for target in public_targets {
        for who in ["visitor", "editor"] {
            let get = sent(&site, who, "GET", target);
            assert_eq!(get.status, 200, "{who} {target}");
            assert!(
                String::from_utf8_lossy(&get.body).contains("\"rendered\":\"<section"),
                "{who} {target}"
            );
            assert_no_widget_settings(&get.body, &format!("{who} {target}"));
            let head = sent(&site, who, "HEAD", target);
            assert_eq!(head.status, 200, "{who} HEAD {target}");
            assert!(head.body.is_empty());
        }
    }
    // `OPTIONS` omits `GET` from `Allow` on `context=edit` and keeps it on `view`.
    for who in ["visitor", "editor"] {
        for target in [
            "/?rest_route=/wp/v2/widgets&context=edit",
            "/?rest_route=/wp/v2/widgets/block-3&context=edit",
        ] {
            let served = sent(&site, who, "OPTIONS", target);
            assert_eq!(served.status, 200, "{who} OPTIONS {target}");
            assert!(
                !rest_headers(&served.headers)
                    .iter()
                    .any(|line| line.starts_with("allow:")),
                "{who} OPTIONS {target}: {:?}",
                served.headers
            );
        }
        for target in [
            "/?rest_route=/wp/v2/widgets",
            "/?rest_route=/wp/v2/widgets/block-3",
        ] {
            let served = sent(&site, who, "OPTIONS", target);
            assert_eq!(served.status, 200, "{who} OPTIONS {target}");
            assert!(
                rest_headers(&served.headers).contains(&"allow: GET".to_string()),
                "{who} OPTIONS {target}: {:?}",
                served.headers
            );
        }
    }
    // Refusal still comes before a store where `retrieve_widgets()` would store.
    let storing = Oracle {
        retrieved: None,
        ..Oracle::over(with(&option("sidebars_widgets", r#"s:1:\"x\";"#)), false)
    };
    let storing = Oracle {
        sidebars: site.sidebars.clone(),
        ..storing
    };
    for (who, want) in [("visitor", 401), ("editor", 403)] {
        let target = "/?rest_route=/wp/v2/widgets&context=edit";
        let served = sent(&storing, who, "GET", target);
        assert_eq!(served.status, want, "{who} storing");
        assert_eq!(
            code(&served).as_deref(),
            Some("rest_forbidden_context"),
            "{who} storing"
        );
    }
}

/// Sidebars, `_embed`, preloads, `widget-types`' `encode` and `render`, and
/// `batch/v1` never leak stored widget settings to visitors or editors.
#[test]
fn related_widget_routes_never_leak_settings() {
    let site = shown_site();
    for who in ["visitor", "editor"] {
        for target in [
            "/?rest_route=/wp/v2/sidebars&context=edit&_embed",
            "/?rest_route=/wp/v2/sidebars/sidebar-1&context=edit&_embed",
            "/?rest_route=/wp/v2/widgets&_embed=about",
        ] {
            let served = sent(&site, who, "GET", target);
            assert_eq!(served.status, 200, "{who} {target}");
            assert_no_widget_settings(&served.body, &format!("{who} {target}"));
        }
    }
    // Preloads refuse `context=edit` for visitors and editors, and keep it for admins.
    for path in [
        b"/wp/v2/widgets?context=edit&per_page=-1&_embed=about".as_slice(),
        b"/wp/v2/widgets/block-3?context=edit".as_slice(),
    ] {
        for who in ["visitor", "editor"] {
            let user = role(who).1;
            let preloaded = crate::preload(&site, (user, b"127.0.0.1:8081", b"", 0), "GET", path);
            assert_eq!(preloaded, Preloaded::Left, "{who}");
        }
        let admin = crate::preload(&site, (1, b"127.0.0.1:8081", b"", 0), "GET", path);
        let Preloaded::Kept(data, _) = admin else {
            panic!("admin preload refused");
        };
        let json = String::from_utf8(hyscribe_phpser::json_encode(&data).unwrap()).unwrap();
        assert!(json.contains("\"rendered_form\"") && json.contains("\"instance\""));
    }
    // `widget-types`' `encode` and `render`, and `batch/v1` writes, all need `edit_theme_options`.
    let batch_url = "/?rest_route=/batch/v1";
    for (who, want) in [("visitor", 401), ("editor", 403)] {
        for (target, body) in [
            (
                "/?rest_route=/wp/v2/widget-types/block/encode",
                r#"{"form_data":"widget-block[2][content]=x"}"#,
            ),
            (
                "/?rest_route=/wp/v2/widget-types/block/render",
                r#"{"instance":{"raw":{"content":"x"}}}"#,
            ),
        ] {
            let served = sent_json(&site, who, "POST", target, body);
            assert_eq!(served.status, want, "{who} {target}");
            assert_eq!(
                code(&served).as_deref(),
                Some("rest_cannot_manage_widgets"),
                "{who} {target}"
            );
        }
        let batch = r#"{"requests":[
            {"method":"POST","path":"/wp/v2/widgets","body":{"id_base":"block","sidebar":"sidebar-1","instance":{"raw":{"content":"x"}}}},
            {"method":"PUT","path":"/wp/v2/widgets/block-3?context=edit","body":{"sidebar":"sidebar-1"}},
            {"method":"DELETE","path":"/wp/v2/widgets/block-3","body":{"force":true}}
        ]}"#;
        let served = sent_json(&site, who, "POST", batch_url, batch);
        assert_eq!(served.status, 207, "{who} batch");
        assert_no_widget_settings(&served.body, &format!("{who} batch"));
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        let responses = data.get_str("responses").unwrap().as_array().unwrap();
        assert_eq!(responses.len(), 3);
        for (_, item) in responses {
            assert_eq!(
                item.get_str("status"),
                Some(&Value::Int(i64::from(want))),
                "{who} batch item"
            );
            assert_eq!(
                item.get_path(&["body", "code"]),
                Some(&text("rest_cannot_manage_widgets")),
                "{who} batch item"
            );
        }
        // A batch refuses `GET` and routes that do not allow batching.
        let get_batch = r#"{"requests":[{"method":"GET","path":"/wp/v2/widgets?context=edit"}]}"#;
        let served = sent_json(&site, who, "POST", batch_url, get_batch);
        assert_eq!(served.status, 400, "{who} batch GET");
        assert_eq!(code(&served).as_deref(), Some("rest_invalid_param"));
        let encode_batch = r#"{"requests":[{"method":"POST","path":"/wp/v2/widget-types/block/encode","body":{"form_data":"widget-block[2][content]=x"}}]}"#;
        let served = sent_json(&site, who, "POST", batch_url, encode_batch);
        assert_eq!(served.status, 207, "{who} batch encode");
        assert_no_widget_settings(&served.body, &format!("{who} batch encode"));
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        assert_eq!(
            data.get_path(&["responses", "0", "status"]),
            Some(&Value::Int(400)),
            "{who} batch encode"
        );
        assert_eq!(
            data.get_path(&["responses", "0", "body", "code"]),
            Some(&text("rest_batch_not_allowed")),
            "{who} batch encode"
        );
    }
}

/// `POST /wp/v2/widgets` with an `id` saves that widget instead of making a
/// new one, assigns it to its sidebar, returns 201 and fires
/// `rest_after_save_widget` with `creating = false`.
#[test]
fn post_widget_with_id_saves_that_widget() {
    let mut site = listing();
    site.sidebars[0].before_widget = b"<div>".to_vec();
    let planned = |site: &Oracle, body: &str| {
        let request = Request {
            method: "POST",
            route: b"/wp/v2/widgets",
            uri: b"/",
            get: &[],
            post: &[],
            cookie_user: 1,
            origin: None,
            nonce: Some(b"%nonce%"),
            own_nonce: None,
            method_override: None,
            content_type: Some(b"application/json"),
            body: body.as_bytes(),
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            host: None,
            now: 0,
            client: None,
        };
        let promo: std::sync::Arc<dyn Dispatch> = std::sync::Arc::new(Promo);
        scoped(&promo, || crate::answer(site, &request))
    };
    let post = |site: &Oracle, body: &str, written: u64| {
        let ask = || {
            answered(
                site,
                ("POST", "widgets"),
                body,
                (site, Outcome::Written(written)),
            )
        };
        let (served, fired) = hyscribe_testkit::hooks::recorded(&[], ask);
        let saved = fired
            .into_iter()
            .find(|(hook, ..)| hook == "rest_after_save_widget")
            .map(|(_, _, args)| args);
        (served, saved)
    };
    let saved_plan = |body: &str| match planned(&site, body) {
        Answer::Write(pending) => match pending.plan.write {
            crate::Write::Widget(Some(write)) => match *write {
                crate::WidgetWrite::Save(save) => save,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        },
        Answer::Served(served) | Answer::Fatal(served) => panic!("{served:?}"),
    };

    // Existing widget updated with an instance and moved to `sidebar-1`,
    // ignoring `id_base` as PHP does when `id` is set.
    let body = r#"{"id":"block-2","id_base":"text","sidebar":"sidebar-1","instance":{"raw":{"content":"<p>Updated</p>"}}}"#;
    let save = saved_plan(body);
    assert_eq!((save.base.as_str(), save.number), ("block", Some(2)));
    assert!(save.fields.is_some());
    assert_eq!(save.sidebar.as_deref(), Some(b"sidebar-1".as_slice()));
    let (served, args) = post(&site, body, 6);
    assert_eq!(served.status, 201);
    let widget = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(widget.get_str("id"), Some(&text("block-2")));
    assert_eq!(widget.get_str("sidebar"), Some(&text("sidebar-1")));
    let args = args.unwrap();
    assert_eq!(args[..2], [text("block-2"), text("sidebar-1")]);
    let Value::Object { class, properties } = &args[2] else {
        panic!("{args:?}");
    };
    assert_eq!(class, b"WP_REST_Request");
    assert_eq!(
        hyscribe_phpser::lookup(properties, "method"),
        Some(&text("POST"))
    );
    assert_eq!(args[3], Value::Bool(false));

    // Existing stored widget without instance or form_data: still 201 and
    // fires `rest_after_save_widget` with `creating = false`.
    let body = r#"{"id":"block-2","sidebar":"sidebar-1"}"#;
    let save = saved_plan(body);
    assert_eq!((save.base.as_str(), save.number), ("block", Some(2)));
    assert!(save.fields.is_none());
    let (served, args) = post(&site, body, 6);
    assert_eq!(served.status, 201);
    let widget = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(widget.get_str("id"), Some(&text("block-2")));
    assert_eq!(widget.get_str("sidebar"), Some(&text("sidebar-1")));
    let args = args.unwrap();
    assert_eq!(args[..2], [text("block-2"), text("sidebar-1")]);
    assert_eq!(args[3], Value::Bool(false));

    // New widget without `id`: 201 with the assigned number and `creating = true`.
    let body =
        r#"{"id_base":"block","sidebar":"sidebar-1","instance":{"raw":{"content":"<p>New</p>"}}}"#;
    let save = saved_plan(body);
    assert_eq!((save.base.as_str(), save.number), ("block", None));
    let (served, args) = post(&site, body, 2);
    assert_eq!(served.status, 201);
    let args = args.unwrap();
    assert_eq!(args[..2], [text("block-2"), text("sidebar-1")]);
    assert_eq!(args[3], Value::Bool(true));

    // Unstored `id` with an instance plans saving that number.
    let body =
        r#"{"id":"block-9","sidebar":"sidebar-1","instance":{"raw":{"content":"<p>Nine</p>"}}}"#;
    let save = saved_plan(body);
    assert_eq!((save.base.as_str(), save.number), ("block", Some(9)));
    assert!(save.fields.is_some());

    // Invalid class or empty `id` returns 400.
    for body in [r#"{"id":"nope-2"}"#, r#"{"id":""}"#] {
        let (served, _) = post(&site, body, 2);
        assert_eq!(served.status, 400, "{body}");
        assert_eq!(
            code(&served).as_deref(),
            Some("rest_invalid_widget"),
            "{body}"
        );
    }

    // Non-canonical `id`, missing number, or unstored `id` without fields returns 501.
    for body in [
        r#"{"id":"block","instance":{"raw":{"content":"x"}}}"#,
        r#"{"id":"block-02","instance":{"raw":{"content":"x"}}}"#,
        r#"{"id":"block-9"}"#,
        r#"{"id":"calendar-1"}"#,
    ] {
        let (served, _) = post(&site, body, 2);
        assert_eq!(served.status, 501, "{body}");
    }

    // Missing or non-array `widget_{base}` option has no stored instance.
    let no_promo = Oracle::over(retrieved(), false);
    let route = ("POST", "widgets");
    let outcome = (&no_promo, Outcome::Written(2));
    let served = asked(&no_promo, route, r#"{"id":"promo-2"}"#, outcome);
    assert_eq!(served.status, 501);
    let bad_text = Oracle::over(
        with(&[WIDGETS_SQL, &option("widget_text", r#"s:1:\"x\";"#)].concat()),
        false,
    );
    assert_eq!(post(&bad_text, r#"{"id":"text-2"}"#, 2).0.status, 501);
}
