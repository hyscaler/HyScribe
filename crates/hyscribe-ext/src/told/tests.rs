// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::BTreeSet;

use super::*;

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn grants(profiles: bool, logins: bool, meta: &[&str]) -> Grants {
    Grants {
        profiles,
        logins,
        user_meta: meta
            .iter()
            .map(ToString::to_string)
            .collect::<BTreeSet<_>>(),
        ..Grants::default()
    }
}

/// Every field of a `WP_User`, its row and the fields given, each a name.
#[test]
fn a_user_is_told_field_by_field() {
    let object = |class: &str, properties| Value::Object {
        class: class.into(),
        properties,
    };
    let fields = |names: &[&str]| -> Vec<(Key, Value)> {
        let names = names.iter();
        names
            .map(|name| (Key::String(name.as_bytes().to_vec()), text("x")))
            .collect()
    };
    let row = [
        "ID",
        "user_login",
        "user_nicename",
        "user_url",
        "user_registered",
        "user_status",
        "display_name",
        "description",
        "first_name",
        "wp_capabilities",
        "filter",
    ];
    let mut given = fields(&["ID", "user_login", "nickname"]);
    // A meta key is a meta key, whatever it is named.
    let mut input = fields(&["user_login", "ID", "data", "meta_input", "ext_a"]);
    input.push((Key::Int(7), text("x")));
    given.push((Key::String(b"meta_input".to_vec()), Value::Array(input)));
    let mut user = fields(&["ID"]);
    let data = object("stdClass", fields(&row));
    user.push((Key::String(b"data".to_vec()), data));
    let args = [Value::Int(1), object("WP_User", user), Value::Array(given)];
    let said = |grants: &Grants| {
        let told = told(grants, "profile_update", &args).unwrap();
        let told = told.iter().map(|arg| {
            let json = hyscribe_phpser::json_encode(arg).unwrap();
            String::from_utf8(json).unwrap().replace(":\"x\"", "")
        });
        told.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        said(&grants(false, false, &[])),
        r#"1 {"ID","data":{"ID","user_status","filter"}} {"ID","meta_input":[]}"#
    );
    // A login needs both grants, as a read of it does.
    assert_eq!(
        said(&grants(false, true, &["first_name", "ext_*", "7"])),
        r#"1 {"ID","data":{"ID","user_status","first_name","filter"}} {"ID","meta_input":{"ext_a","7"}}"#
    );
    assert_eq!(
        said(&grants(true, false, &["nickname"])),
        r#"1 {"ID","data":{"ID","user_nicename","user_url","user_registered","user_status","display_name","description","filter"}} {"ID","nickname","meta_input":[]}"#
    );
    assert_eq!(
        said(&grants(true, true, &[])),
        r#"1 {"ID","data":{"ID","user_login","user_nicename","user_url","user_registered","user_status","display_name","description","filter"}} {"ID","user_login","meta_input":[]}"#
    );
}

/// A new account's fields are told as an updated one's.
#[test]
fn a_new_user_is_told_field_by_field() {
    let given = ["user_login", "first_name", "display_name", "user_pass"];
    let given = given.map(|name| (Key::String(name.into()), text("x")));
    let args = [Value::Int(9), Value::Array(given.into())];
    let said = |grants: &Grants| {
        let told = told(grants, "user_register", &args).unwrap();
        String::from_utf8(hyscribe_phpser::json_encode(&told[1]).unwrap()).unwrap()
    };
    assert_eq!(said(&grants(false, false, &[])), "[]");
    assert_eq!(
        said(&grants(true, true, &["first_name"])),
        r#"{"user_login":"x","first_name":"x","display_name":"x"}"#
    );
}

/// A plugin's own meta named as a user's parts are is its own, whole.
#[test]
fn meta_named_as_a_user_s_parts_is_told_whole() {
    let args = [hyscribe_phpser::json_decode(
        br#"{"meta_input":{"data":{"user_login":"a"},"meta_input":{"b":"c"}}}"#,
    )
    .unwrap()];
    let grants = grants(false, false, &["data", "meta_input"]);
    let given = told(&grants, "profile_update", &args).unwrap();
    assert_eq!(given[..], args);
}

/// A login handed first needs its grant; the address after it none reads.
#[test]
fn a_login_handed_first_needs_its_grant() {
    let args = [text("ann"), text("ann@a.test"), Value::Int(0)];
    for hook in ["register_post", "retreive_password", "retrieve_password"] {
        let some = told(&grants(true, true, &[]), hook, &args).unwrap();
        assert_eq!(some[..], [text("ann"), text(""), Value::Int(0)], "{hook}");
        let none = told(&grants(true, false, &[]), hook, &args).unwrap();
        assert_eq!(none[..], [text(""), text(""), Value::Int(0)], "{hook}");
    }
}

/// A login names its user as the extension's grants read them.
#[test]
fn a_login_tells_its_user_field_by_field() {
    let names = ["ID", "user_login", "display_name"];
    let data = names.map(|name| (Key::String(name.into()), text("x")));
    let user = Value::Object {
        class: b"WP_User".to_vec(),
        properties: vec![(Key::String(b"data".to_vec()), Value::Array(data.into()))],
    };
    let args = [text("ann"), user];
    let said = |grants: &Grants| {
        let told = told(grants, "wp_login", &args).unwrap();
        let told = told.iter().map(hyscribe_phpser::json_encode);
        let told = told.map(|json| String::from_utf8(json.unwrap()).unwrap());
        told.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        said(&grants(false, false, &[])),
        r#""" {"data":{"ID":"x"}}"#
    );
    assert_eq!(
        said(&grants(true, false, &[])),
        r#""" {"data":{"ID":"x","display_name":"x"}}"#
    );
    assert_eq!(
        said(&grants(true, true, &[])),
        r#""ann" {"data":{"ID":"x","user_login":"x","display_name":"x"}}"#
    );
    // Who logs out is told by their ID alone.
    let id = [Value::Int(7)];
    let out = told(&grants(false, false, &[]), "wp_logout", &id);
    assert_eq!(out.unwrap()[..], id);
}

/// User meta is told as it is read; every other action's arguments pass.
#[test]
fn user_meta_is_told_as_it_is_read() {
    let grants = grants(true, false, &["ext_a"]);
    let args = |key: &str| [Value::Int(9), Value::Int(1), text(key), text("v")];
    for (hook, key, passes) in [
        ("updated_user_meta", "ext_a", true),
        ("added_user_meta", "description", true),
        ("deleted_user_meta", "first_name", false),
        ("updated_post_meta", "first_name", true),
        ("save_post", "first_name", true),
    ] {
        let args = args(key);
        let expected = passes.then_some(&args[..]);
        assert_eq!(told(&grants, hook, &args).as_deref(), expected, "{hook}");
    }
    assert_eq!(told(&grants, "updated_user_meta", &[]), None);
}
