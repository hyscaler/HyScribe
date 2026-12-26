// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::super::settings::Attachment;
use super::*;

/// A theme that supports menus, or not.
struct Stub(bool);

impl Reads for Stub {
    fn option(&self, _: &str) -> Value {
        Value::Null
    }
    fn supports(&self, args: &[&str]) -> bool {
        self.0 && args == ["menus"]
    }
    fn support(&self, _: &str, _: &str) -> Value {
        Value::Null
    }
    fn directory_uris(&self) -> (String, String) {
        Default::default()
    }
    fn attachment(&self, _: u64) -> Option<Attachment> {
        None
    }
    fn created_post(&self, id: u64) -> bool {
        id != 5
    }
}

fn json(text: &str) -> Value {
    json_decode(text.as_bytes()).unwrap()
}

fn sanitized(menus: Menus, value: &str) -> Value {
    match menus.sanitize(&Stub(true), &json(value)) {
        Sanitized::Value(value) => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_menu_s_setting_is_found_by_its_id() {
    let found = |id: &str| match find(id, None) {
        Some(Lookup::Known(super::super::chain::Setting::Menus(menus))) => Ok(menus),
        Some(Lookup::Unported(_)) => Err("unported"),
        Some(_) => Err("missing"),
        None => Err("other"),
    };
    assert_eq!(found("nav_menu[12]"), Ok(Menus::Menu(12)));
    assert_eq!(found("nav_menu[-12]"), Ok(Menus::Menu(-12)));
    assert_eq!(found("nav_menu_item[3]"), Ok(Menus::Item(3)));
    assert_eq!(found("nav_menu_item[-3]"), Ok(Menus::Item(-3)));
    for id in [
        "nav_menu[]",
        "nav_menu[-]",
        "nav_menu[a]",
        "nav_menu[1][2]",
        "nav_menu_item[1 ]",
    ] {
        assert_eq!(found(id), Err("missing"), "{id}");
    }
    for id in [
        "nav_menu[0]",
        "nav_menu[007]",
        "nav_menu_item[99999999999999999999]",
    ] {
        assert_eq!(found(id), Err("unported"), "{id}");
    }
    assert_eq!(found("nav_menu_locations[primary]"), Err("missing"));
    for id in ["nav_menu", "nav_menu[1", "nav_menu_locations[a", "blogname"] {
        assert_eq!(found(id), Err("other"), "{id}");
    }
}

#[test]
fn a_location_needs_a_theme_with_menus() {
    let (with, without) = (Stub(true), Stub(false));
    assert!(Menus::Location.supported(&with) && !Menus::Location.supported(&without));
    assert!(Menus::Menu(1).supported(&without) && Menus::Item(1).supported(&without));
    assert_eq!(sanitized(Menus::Location, "\"12abc\""), json("\"12abc\""));
    assert_eq!(
        Menus::Location.callback(&with, json("\" 12abc\"")),
        Value::Int(12)
    );
    assert_eq!(
        Menus::Menu(1).callback(&with, json("\"12\"")),
        json("\"12\"")
    );
    for menus in [Menus::Location, Menus::Created] {
        let null = menus.sanitize(&with, &Value::Null);
        assert_eq!(null, Sanitized::Null);
    }
}

/// The created posts are the IDs of posts the user may publish.
#[test]
fn created_posts_are_drafts_of_the_user() {
    assert_eq!(
        find(CREATED, None).map(|found| matches!(found, Lookup::Known(_))),
        Some(true)
    );
    assert_eq!(Menus::Created.kind(), "option");
    let given = json(r#"["3","x",5,0,3,7]"#);
    assert_eq!(sanitized(Menus::Created, r#"["3"]"#), json(r#"["3"]"#));
    let kept = Menus::Created.callback(&Stub(true), given);
    assert_eq!(kept, json("[3,7]"));
}

#[test]
fn a_menu_is_sanitized() {
    let menu = Menus::Menu(1);
    let given = r#"{"name":" <b> ","description":"A <i>b</i>","parent":"-3","auto_add":"0","x":1}"#;
    let kept = r#"{"name":"&lt;b&gt;","description":"A b","parent":0,"auto_add":false}"#;
    assert_eq!(sanitized(menu, given), json(kept));
    let kept = r#"{"name":"(unnamed)","description":"","parent":7,"auto_add":true}"#;
    assert_eq!(sanitized(menu, r#"{"parent":7,"auto_add":1}"#), json(kept));
    assert_eq!(sanitized(menu, "false"), Value::Bool(false));
    for value in ["true", "null", "\"text\"", "3"] {
        let answered = menu.sanitize(&Stub(true), &json(value));
        assert_eq!(answered, Sanitized::Null, "{value}");
    }
}

#[test]
fn an_item_is_sanitized() {
    let item = Menus::Item(1);
    let empty = r#"{"object_id":0,"object":"","menu_item_parent":0,"position":0,"type":"custom",
        "title":"","url":"","target":"","attr_title":"","description":"","classes":"","xfn":"",
        "status":"publish","original_title":"","nav_menu_term_id":0,"_invalid":false}"#;
    assert_eq!(sanitized(item, "[]"), json(empty));
    let given = r#"{"object_id":"5","object":"Pa ge","menu_item_parent":-4,"position":"2",
        "type":"post_Type","title":" A <script>x</script>b ","url":" http://a.test/ b",
        "target":"_Blank","attr_title":"<script>y</script>t","description":"<script>z</script>d",
        "classes":["a!","b"],"xfn":"c d!","status":"private","original_title":"o",
        "nav_menu_term_id":-9,"_invalid":1,"other":2}"#;
    let kept = r#"{"object_id":5,"object":"page","menu_item_parent":-4,"position":2,
        "type":"post_type","title":"A b","url":"http://a.test/%20b","target":"_blank",
        "attr_title":"t","description":"d","classes":"a b","xfn":"c d","status":"draft",
        "original_title":"o","nav_menu_term_id":-9,"_invalid":true}"#;
    assert_eq!(sanitized(item, given), json(kept));
    // A status that is given as publish stays publish.
    let published = sanitized(item, r#"{"status":"publish"}"#);
    assert_eq!(published.get_str("status"), Some(&json("\"publish\"")));
    let refused = item.sanitize(&Stub(true), &json(r#"{"url":"javascript:x"}"#));
    let problem = ("invalid_url".into(), "Invalid URL.".into());
    assert_eq!(refused, Sanitized::Invalid(vec![problem]));
    assert_eq!(sanitized(item, "false"), Value::Bool(false));
    assert_eq!(item.sanitize(&Stub(true), &json("1")), Sanitized::Null);
}

#[test]
fn a_published_item_stays_published() {
    let status = |given: &str| {
        let item = sanitized(Menus::Item(1), given);
        item.get_str("status").cloned()
    };
    assert_eq!(status(r#"{"status":"publish"}"#), Some(json("\"publish\"")));
    assert_eq!(status(r#"{"status":"draft"}"#), Some(json("\"draft\"")));
}

/// A site that does not say otherwise has no classic theme.
#[test]
fn a_site_has_no_classic_theme_unasked() {
    assert!(!Stub(true).classic_theme());
}
