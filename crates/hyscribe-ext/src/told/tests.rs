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
    let of = |hook: &str, grants: &Grants| {
        let told = told(grants, hook, &args).unwrap();
        let told = told.iter().map(|arg| {
            let json = hyscribe_phpser::json_encode(arg).unwrap();
            String::from_utf8(json).unwrap().replace(":\"x\"", "")
        });
        told.collect::<Vec<_>>().join(" ")
    };
    // Each action of a user's write tells the same of them.
    let said = |grants: &Grants| {
        let first = of("profile_update", grants);
        for hook in ["user_register", "delete_user", "deleted_user"] {
            assert_eq!(of(hook, grants), first, "{hook}");
        }
        first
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
        r#"1 {"ID","data":{"ID","user_nicename","user_url","user_status","display_name","description","filter"}} {"ID","nickname","meta_input":[]}"#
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

/// A login's user is told as the extension's grants read them, and an
/// object that is no user passes whole. Who logs out, and whose cookies are
/// set, is told by their ID alone.
#[test]
fn a_login_tells_its_user_field_by_field() {
    let object = |class: &str| {
        let data = ["ID", "user_login", "display_name"];
        let data = data.map(|name| (Key::String(name.into()), text("x")));
        Value::Object {
            class: class.into(),
            properties: vec![(Key::String(b"data".to_vec()), Value::Array(data.into()))],
        }
    };
    let redirect = [text("/next"), text("/asked"), object("WP_User")];
    for grants in [grants(false, false, &[]), grants(true, true, &[])] {
        let given = told(&grants, "login_redirect", &redirect).unwrap();
        let login = [text("ann"), object("WP_User")];
        let account = told(&grants, "wp_login", &login).unwrap();
        assert_eq!(given[..2], redirect[..2]);
        assert_eq!(given[2], account[1]);
    }
    let error = hyscribe_model::form_errors::wp_error(&[("invalid_username", "ann")]);
    let failed = [text("/next"), text("/asked"), error.clone()];
    let hidden = told(&grants(false, false, &[]), "login_redirect", &failed).unwrap();
    assert_eq!(hidden[..2], failed[..2]);
    assert_eq!(hidden[2], without_texts(&error));
    let shown = told(&grants(true, true, &[]), "login_redirect", &failed).unwrap();
    assert_eq!(shown[..], failed);
    let args = [text("ann"), object("WP_User")];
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
    let none = grants(false, false, &[]);
    let errors = [text("ann"), text("ann@a.test"), object("WP_Error")];
    let given = told(&none, "register_post", &errors).unwrap();
    assert_eq!(given[..], [text(""), text(""), object("WP_Error")]);
    for hook in ["wp_logout", "set_auth_cookie", "set_logged_in_cookie"] {
        let ids = [Value::Int(7), text("auth")];
        assert_eq!(told(&none, hook, &ids).unwrap()[..], ids, "{hook}");
    }
    let reset = [Value::Bool(true), text("ann"), object("WP_User")];
    let reset_said = |grants: &Grants| {
        let told = told(grants, "send_retrieve_password_email", &reset).unwrap();
        let told = told.iter().map(hyscribe_phpser::json_encode);
        let told = told.map(|json| String::from_utf8(json.unwrap()).unwrap());
        told.collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        reset_said(&grants(false, false, &[])),
        r#"true "" {"data":{"ID":"x"}}"#
    );
    assert_eq!(
        reset_said(&grants(true, false, &[])),
        r#"true "" {"data":{"ID":"x","display_name":"x"}}"#
    );
    assert_eq!(
        reset_said(&grants(true, true, &[])),
        r#"true "ann" {"data":{"ID":"x","user_login":"x","display_name":"x"}}"#
    );
}

/// A comment takes another type from `preprocess_comment` only where the
/// extension's `[comments] types` names it; what else it answers stands, as
/// does another filter's answer.
#[test]
fn a_comment_s_type_changes_as_granted() {
    let data = |kind: &str| {
        let kind = (Key::String(b"comment_type".to_vec()), text(kind));
        let content = (Key::String(b"comment_content".to_vec()), text("c"));
        Value::Array(vec![kind, content])
    };
    let grants = Grants {
        comment_types: BTreeSet::from(["review".to_string()]),
        ..Grants::default()
    };
    let kept = |hook: &str, kind: &str| {
        let answer = answered(&grants, hook, &data("comment"), data(kind));
        (
            answer.get_str("comment_type").cloned(),
            answer.get_str("comment_content").cloned(),
        )
    };
    let hook = "preprocess_comment";
    assert_eq!(
        kept(hook, "review"),
        (Some(text("review")), Some(text("c")))
    );
    assert_eq!(
        kept(hook, "comment"),
        (Some(text("comment")), Some(text("c")))
    );
    // Left as it was, so the next callback is handed a type.
    assert_eq!(
        kept(hook, "pingback"),
        (Some(text("comment")), Some(text("c")))
    );
    let untyped = answered(&grants, hook, &Value::Array(Vec::new()), data("pingback"));
    assert_eq!(untyped.get_str("comment_type"), Some(&Value::Null));
    assert_eq!(kept("ext_echo", "pingback").0, Some(text("pingback")));
    let gone = answered(&grants, hook, &data("comment"), Value::Bool(false));
    assert_eq!(gone, Value::Bool(false));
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
    // `add_user_meta` names the user, then the key, then the value.
    let adding = |key: &str, value: &str| [Value::Int(1), text(key), text(value)];
    let (own, other) = (adding("ext_a", "first_name"), adding("first_name", "ext_a"));
    assert_eq!(
        told(&grants, "add_user_meta", &own).as_deref(),
        Some(&own[..])
    );
    assert_eq!(told(&grants, "add_user_meta", &other), None);
    // A registration without the name it is of.
    for hook in ["register_post_type_args", "register_taxonomy_args"] {
        assert_eq!(told(&grants, hook, &[Value::Null]), None, "{hook}");
    }
}

/// An option's save action is told as it is to an extension that reads the
/// option, and to none when the name is not text or is not read.
#[test]
fn an_option_action_is_told_only_for_an_option_that_is_read() {
    let reads = Grants {
        read_options: ["blogname".to_string()].into_iter().collect(),
        ..Grants::default()
    };
    let args = |name: &[u8]| [Value::String(name.to_vec()), text("old"), text("new")];
    let named = args(b"blogname");
    assert_eq!(told(&reads, "updated_option", &named).unwrap().len(), 3);
    assert!(told(&reads, "updated_option", &args(b"secret_thing")).is_none());
    assert!(told(&reads, "added_option", &args(&[0xff, 0xfe])).is_none());
}

/// The filters before an option's update are told of an option the
/// extension reads, never of a secret one even when granted by name, and of
/// none they do not name; their answer is kept where it writes the option.
#[test]
fn a_filter_before_an_update_is_told_of_an_option_that_is_read() {
    let names = |names: &[&str]| names.iter().map(ToString::to_string).collect();
    let grants = Grants {
        options: names(&["ext_note", "auth_key"]),
        read_options: names(&["ext_seen"]),
        ..Grants::default()
    };
    // `pre_update_option_{$option}`: the value, the old value, the option.
    let named = |option: &str| {
        let hook = format!("pre_update_option_{option}");
        let args = [text("new"), text("old"), text(option)];
        let rest = args.get(1..).unwrap();
        let heard = told(&grants, &hook, &args).is_some();
        let option = updated_option(&hook, rest).unwrap();
        assert_eq!(hears_update(&grants, option), heard, "{hook}");
        (heard, writes_update(&grants, option))
    };
    assert_eq!(named("ext_note"), (true, true));
    assert_eq!(named("ext_seen"), (true, false));
    assert_eq!(named("blogname"), (true, false));
    assert_eq!(named("auth_key"), (false, false));
    assert_eq!(named("admin_email"), (false, false));
    // `pre_update_option`: the value, the option, the old value.
    let generic = |option: Value| {
        let args = [text("new"), option, text("old")];
        let heard = told(&grants, "pre_update_option", &args).is_some();
        let option = updated_option("pre_update_option", args.get(1..).unwrap());
        (heard, writes_update(&grants, option.unwrap()))
    };
    assert_eq!(generic(text("ext_note")), (true, true));
    assert_eq!(generic(text("blogname")), (true, false));
    assert_eq!(generic(text("auth_key")), (false, false));
    assert_eq!(generic(Value::Int(1)), (false, false));
    assert_eq!(generic(Value::String(vec![0xff])), (false, false));
    assert_eq!(generic(text("")), (false, false));
    assert!(told(&grants, "pre_update_option", &[text("new")]).is_none());
    assert!(told(&grants, "pre_update_option_", &[text("new")]).is_none());
    // Only these two hooks name an option so.
    for hook in ["pre_update_optionx", "pre_update", "update_option_ext_note"] {
        assert_eq!(updated_option(hook, &[text("ext_note")]), None, "{hook}");
    }
    assert!(!writes_update(&grants, None));
}

/// A new comment's data reaches `preprocess_comment` and
/// `pre_comment_approved` with the commenter's IP address only under
/// `[comments] client`; every other value and hook is told as it was.
#[test]
fn a_comments_ip_address_is_told_under_its_grant_only() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let data = Value::Array(vec![
        (key("comment_author"), text("Ann")),
        (key("comment_author_IP"), text("192.0.2.1")),
        (key("comment_agent"), text("Browser")),
    ]);
    let without = Value::Array(vec![
        (key("comment_author"), text("Ann")),
        (key("comment_agent"), text("Browser")),
    ]);
    let asking = Grants {
        comment_client: true,
        ..Grants::default()
    };
    let holding = Grants::default();
    for hook in [
        "preprocess_comment",
        "duplicate_comment_id",
        "pre_comment_approved",
    ] {
        let args = [Value::Int(1), data.clone()];
        let given = told(&holding, hook, &args).unwrap();
        assert_eq!(given.as_ref(), [Value::Int(1), without.clone()], "{hook}");
        let given = told(&asking, hook, &args).unwrap();
        assert_eq!(given.as_ref(), args, "{hook}");
    }
    // An answer without the address, or with another, leaves the given one.
    let hook = "preprocess_comment";
    let forged = Value::Array(vec![(key("comment_author_IP"), text("203.0.113.9"))]);
    let address = |answer: &Value| answer.get_str("comment_author_IP").cloned();
    for answer in [without.clone(), forged.clone()] {
        let kept = answered(&holding, hook, &data, answer);
        assert_eq!(address(&kept), Some(text("192.0.2.1")));
        let entries = kept.as_array().unwrap().iter();
        let count = entries.filter(|(name, _)| *name == key("comment_author_IP"));
        assert_eq!(count.count(), 1);
    }
    let unknown = answered(&holding, hook, &without, forged.clone());
    assert_eq!(address(&unknown), None);
    // Who is shown it may change it or leave it out.
    assert_eq!(answered(&asking, hook, &data, forged.clone()), forged);
    assert_eq!(answered(&asking, hook, &data, without.clone()), without);
    let args = [data.clone()];
    let given = told(&holding, "comment_post", &args).unwrap();
    assert_eq!(given.as_ref(), args);
}

/// `authenticate` is handed the username as typed, never the password,
/// and the user core decided on without a login unless `[users] logins`.
#[test]
fn authenticate_is_never_told_the_password() {
    let user = wp_user_of(1, b"admin");
    let args = [user, text("admin"), text("secret")];
    for logins in [false, true] {
        let told = told(&grants(true, logins, &[]), "authenticate", &args).unwrap();
        assert_eq!(told[1], text("admin"));
        assert_eq!(told[2], text(""));
        let seen = json(&told[0]);
        assert_eq!(seen.contains("admin"), logins, "{seen}");
        assert!(seen.contains("\"ID\":1"), "{seen}");
    }
    let told = told(&grants(false, false, &[]), "authenticate", &[Value::Null]).unwrap();
    assert_eq!(*told, [Value::Null]);
}

fn json(value: &Value) -> String {
    String::from_utf8(hyscribe_phpser::json_encode(value).unwrap()).unwrap()
}

fn wp_user_of(id: i64, login: &[u8]) -> Value {
    hyscribe_model::form_errors::wp_user(id as u64, Some(login))
}

/// `wp_authenticate_user` is never told the password, nor a login without
/// its grant; `wp_login_failed` is told the name as typed and the messages
/// that repeat it with `[users] logins` alone, and the codes always.
#[test]
fn a_sign_in_s_hooks_are_told_by_grant() {
    let failed = [
        text("s3cret"),
        hyscribe_model::form_errors::wp_error(&[("incorrect_password", "for s3cret")]),
    ];
    for logins in [false, true] {
        let grants = grants(true, logins, &[]);
        let args = [wp_user_of(1, b"admin"), text("secret")];
        let user = told(&grants, "wp_authenticate_user", &args).unwrap();
        assert_eq!(json(&user[0]).contains("admin"), logins);
        assert_eq!(user[1], text(""));
        let seen = told(&grants, "wp_login_failed", &failed).unwrap();
        assert_eq!(seen[0] == failed[0], logins);
        let error = json(&seen[1]);
        assert_eq!(error.contains("s3cret"), logins, "{error}");
        assert!(error.contains("incorrect_password"), "{error}");
    }
    let odd = told(
        &grants(false, false, &[]),
        "wp_login_failed",
        &[Value::Int(1)],
    )
    .unwrap();
    assert_eq!(*odd, [Value::Int(1)]);
}

/// The lost password hooks are handed a user without a login unless
/// `[users] logins`, and errors and booleans as they are.
#[test]
fn the_lost_password_hooks_are_told_a_user_by_grant() {
    let errors = hyscribe_model::form_errors::wp_error(&[("c", "m")]);
    let args = [errors.clone(), wp_user_of(2, b"nobody")];
    for hook in [
        "lostpassword_post",
        "lostpassword_errors",
        "lostpassword_user_data",
        "resetpass_form",
    ] {
        let without = told(&grants(false, false, &[]), hook, &args).unwrap();
        assert_eq!(without[0], errors);
        assert!(!json(&without[1]).contains("nobody"), "{hook}");
        let with = told(&grants(true, true, &[]), hook, &args).unwrap();
        assert!(json(&with[1]).contains("nobody"), "{hook}");
    }
    let given = [errors, Value::Bool(false)];
    let told = told(&grants(false, false, &[]), "lostpassword_post", &given).unwrap();
    assert_eq!(*told, given);
}

/// A post's password is in no hook's argument without `[database] personal`,
/// at any depth, and stays in a row a filter answers without it.
#[test]
fn a_post_s_password_goes_under_personal_alone() {
    let json = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let object = |properties| Value::Object {
        class: "WP_Post".into(),
        properties,
    };
    let entries = |value: Value| value.as_array().unwrap().to_vec();
    let whole = json(r#"{"ID":1,"post_password":"s","post_name":"n"}"#);
    let left = json(r#"{"ID":1,"post_name":"n"}"#);
    let args = [
        text("page"),
        object(entries(whole.clone())),
        Value::Array(vec![(Key::Int(0), object(entries(whole.clone())))]),
    ];
    let without = [
        text("page"),
        object(entries(left.clone())),
        Value::Array(vec![(Key::Int(0), object(entries(left.clone())))]),
    ];
    let mut grants = Grants::default();
    for hook in ["add_meta_boxes", "ext_any", "wp_insert_post_data"] {
        assert_eq!(told(&grants, hook, &args).unwrap()[..], without, "{hook}");
    }
    // Arguments without one are handed on, not copied.
    let kept = told(&grants, "ext_any", &without).unwrap();
    assert!(matches!(kept, Cow::Borrowed(_)));
    let row = |grants: &Grants, given: &Value, answer: &str| {
        let answer = answered(grants, "wp_insert_post_data", given, json(answer));
        String::from_utf8(hyscribe_phpser::json_encode(&answer).unwrap()).unwrap()
    };
    let back = r#"{"ID":2,"post_password":"s","post_name":"n"}"#;
    assert_eq!(row(&grants, &whole, r#"{"ID":2,"post_name":"n"}"#), back);
    assert_eq!(row(&grants, &whole, "[]"), r#"{"post_password":"s"}"#);
    let set = r#"{"post_password":"t"}"#;
    assert_eq!(row(&grants, &whole, set), set);
    assert_eq!(row(&grants, &left, "[1]"), "[1]");
    assert_eq!(row(&grants, &whole, "false"), "false");
    grants.database.personal = true;
    assert_eq!(told(&grants, "add_meta_boxes", &args).unwrap()[..], args);
    assert_eq!(row(&grants, &whole, "[1]"), "[1]");
}

/// An author's field is told as its read is granted: what a page shows to
/// any extension, a sign in name and a registration date under `logins`, meta
/// by its name.
#[test]
fn an_author_s_field_is_told_as_it_is_read() {
    let args = [text("x"), Value::Int(1), Value::Int(1)];
    let (plain, all) = (grants(false, false, &[]), grants(true, true, &["ext_a"]));
    let of = |hook: &str| {
        let told = [&plain, &all].map(|grants| told(grants, hook, &args));
        assert!(told.iter().flatten().all(|told| told.as_ref() == args));
        told.map(|told| told.is_some())
    };
    for field in AUTHOR_SHOWN {
        assert_eq!(of(&format!("the_author_{field}")), [true, true], "{field}");
    }
    assert_eq!(of("the_author"), [true, true]);
    for (field, want) in [
        ("description", [true, true]),
        ("user_login", [false, true]),
        ("login", [false, true]),
        ("user_registered", [false, true]),
        ("registered", [false, true]),
        ("ext_a", [false, true]),
        ("ext_b", [false, false]),
        ("session_tokens", [false, false]),
        ("user_pass", [false, false]),
        ("pass", [false, false]),
        ("user_email", [false, false]),
        ("email", [false, false]),
        ("user_activation_key", [false, false]),
        ("activation_key", [false, false]),
        ("user_status", [false, false]),
        ("status", [false, false]),
    ] {
        for hook in ["the_author_", "get_the_author_"] {
            assert_eq!(of(&format!("{hook}{field}")), want, "{hook}{field}");
        }
    }
}

/// What a type or taxonomy is registered with is told to an extension that
/// may register the name itself.
#[test]
fn a_registration_is_told_as_its_name_is_granted() {
    let grants = Grants {
        post_types: ["ext_a".to_string()].into(),
        taxonomies: ["ext_b".to_string()].into(),
        ..Grants::default()
    };
    let told = |hook: &str, name: &str| told(&grants, hook, &[Value::Null, text(name)]).is_some();
    for (hook, name, heard) in [
        ("register_post_type_args", "ext_a", true),
        ("register_post_type_args", "ext_b", false),
        ("register_post_type_args", "post", false),
        ("register_ext_c_post_type_args", "ext_c", false),
        ("register_taxonomy_args", "ext_b", true),
        ("register_taxonomy_args", "ext_a", false),
        ("register_category_taxonomy_args", "category", false),
        ("register_sidebar_args", "ext_c", true),
    ] {
        assert_eq!(told(hook, name), heard, "{hook} {name}");
    }
}

/// A collection's filter leaves what was asked by already as it was, or asks
/// only by what is granted, at any depth of a query.
#[test]
fn a_query_asks_only_by_what_is_granted() {
    let value = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
    let grants = Grants {
        meta: ["_stock".to_string()].into(),
        read_taxonomies: ["product_visibility".to_string()].into(),
        ..Grants::default()
    };
    let given = r#""meta_key":"asked","tax_query":[{"taxonomy":"held"}]"#;
    let asks = |answer: &str| {
        let given = value(&format!("{{{given}}}"));
        crate::calls::conditions(&grants, &given, &value(answer)).is_ok()
    };
    let held = |more: &str| format!("{{{given}{more}}}");
    let tax = r#""tax_query":[{"taxonomy":"held"}]"#;
    for granted in [
        "{}",
        "[]",
        "false",
        r#"{"meta_key":""}"#,
        r#"{"meta_key":"_stock"}"#,
        r#"{"meta_query":[{"key":["_stock"]},[{"key":"_stock"}]]}"#,
        r#"{"tax_query":[[{"taxonomy":"product_visibility"}]]}"#,
        &held(r#","post__in":[1]"#),
        &format!(r#"{{"meta_key":"_stock","orderby":"meta_value",{tax}}}"#),
    ] {
        assert!(asks(granted), "{granted}");
    }
    for refused in [
        r#"{"meta_key":"_secret"}"#,
        r#"{"meta_key":["_stock","_secret"]}"#,
        r#"{"meta_query":[{"key":"_stock"},[{"key":"_secret"}]]}"#,
        r#"{"meta_query":[{"key":["_stock","_secret"]}]}"#,
        r#"{"tax_query":[[{"taxonomy":"private"}]]}"#,
        r#"{"meta_key":"held"}"#,
        r#"{"tax_query":[{"taxonomy":"asked"}]}"#,
        r#"{"tax_query":{"relation":"OR","0":{"taxonomy":"held"},"1":{"taxonomy":"product_visibility"}}}"#,
        &held(r#","meta_value":"1""#),
        &held(r#","meta_compare":">""#),
        &held(r#","meta_type":"NUMERIC""#),
        &held(r#","meta_compare_key":"=""#),
        &held(r#","meta_type_key":"BINARY""#),
        &held(r#","orderby":"meta_value""#),
        &held(r#","order":"asc""#),
        &held(r#","meta_query":[{"key":"_stock"}]"#),
    ] {
        assert!(!asks(refused), "{refused}");
    }
}

/// A user the REST API answers is told to a filter only where the manifest
/// reads the profiles.
#[test]
fn a_rest_user_is_told_under_profiles_only() {
    let args = [Value::Null];
    let mut grants = Grants::default();
    assert!(told(&grants, "rest_prepare_user", &args).is_none());
    assert!(told(&grants, "rest_prepare_post", &args).is_some());
    grants.profiles = true;
    assert!(told(&grants, "rest_prepare_user", &args).is_some());
}

/// An answer to `user_has_cap` gives and takes the extension's own
/// capabilities alone: not WordPress's, not another's, and not a role's name,
/// which installing a plugin asks for too.
#[test]
fn a_user_is_given_the_extension_s_own_capabilities_alone() {
    let grants = Grants {
        capabilities: ["ext_*", "administrator", "manage_options"]
            .map(String::from)
            .into(),
        ..Grants::default()
    };
    let held = |caps: &[(&str, bool)]| {
        let caps = caps.iter();
        let caps = caps.map(|(cap, on)| (Key::String(cap.as_bytes().to_vec()), Value::Bool(*on)));
        Value::Array(caps.collect())
    };
    let given = held(&[("edit_posts", true), ("ext_a", true), ("shop_own", true)]);
    let answer = held(&[
        ("edit_posts", false),
        ("manage_options", true),
        ("administrator", true),
        ("level_10", true),
        ("shop_own", false),
        ("shop_more", true),
        ("do_not_allow", true),
        ("ext_b", true),
    ]);
    assert_eq!(
        answered(&grants, "user_has_cap", &given, answer),
        held(&[("edit_posts", true), ("shop_own", true), ("ext_b", true)])
    );
    assert_eq!(
        answered(&grants, "user_has_cap", &given, Value::Null),
        held(&[("edit_posts", true), ("shop_own", true)])
    );
}

#[test]
fn flood_checks_keep_the_address_slots_and_cookie_users_keep_their_grants() {
    let ip = text("192.0.2.1");
    let mut grants = Grants::default();
    for hook in ["check_comment_flood", "wp_is_comment_flood"] {
        let mut args = vec![ip.clone(), text(""), text("date"), Value::Bool(true)];
        let mut expected = args.clone();
        expected[0] = text("");
        if hook == "wp_is_comment_flood" {
            args.insert(0, Value::Bool(false));
            expected.insert(0, Value::Bool(false));
        }
        grants.comment_client = false;
        assert_eq!(told(&grants, hook, &args).unwrap().as_ref(), expected);
        grants.comment_client = true;
        assert_eq!(told(&grants, hook, &args).unwrap().as_ref(), args);
    }
    let args = [text("comment"), wp_user_of(4, b"reader"), Value::Bool(true)];
    let given = told(&grants, "set_comment_cookies", &args).unwrap();
    assert_eq!(given[0], args[0]);
    assert_eq!(given[1], user(&grants, args[1].clone(), false));
    assert_ne!(given[1], args[1]);
    assert_eq!(given[2], args[2]);
    // Arguments that stop before the slot are handed on as they are.
    let short = [text("comment")];
    let given = told(&grants, "set_comment_cookies", &short).unwrap();
    assert_eq!(given.as_ref(), short);
    grants.comment_client = false;
    for (hook, short) in [
        ("check_comment_flood", Vec::new()),
        ("wp_is_comment_flood", vec![Value::Bool(false)]),
    ] {
        let given = told(&grants, hook, &short).unwrap();
        assert_eq!(given.as_ref(), short, "{hook}");
    }
}
