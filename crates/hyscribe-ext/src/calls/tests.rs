// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Key;

use super::*;

#[test]
fn names_within_wordpress_limits() {
    assert_eq!(named("x", "Post type", 20), Ok(()));
    assert_eq!(named(&"é".repeat(20), "Post type", 20), Ok(()));
    let long =
        SdkError::Invalid("Post type names must be between 1 and 20 characters in length.".into());
    assert_eq!(named(&"x".repeat(21), "Post type", 20), Err(long));
    let empty =
        SdkError::Invalid("Taxonomy names must be between 1 and 32 characters in length.".into());
    assert_eq!(named("", "Taxonomy", 32), Err(empty));
}

#[test]
fn records_read_from_vals_with_their_shape_checked() {
    assert!(fields(None).is_empty());
    assert!(fields(Some(&Val::Bool(true))).is_empty());
    assert_eq!(text(None), "");
    assert_eq!(texts(Some(&Val::U32(1))), Vec::<String>::new());
    assert_eq!(number(None), 0);
    assert_eq!(id(None), 0);
    let empty = asset(&[]);
    assert_eq!(
        (empty.kind, empty.version, empty.handle),
        (AssetKind::Script, None, String::new())
    );
    let route = route_in(&[]);
    assert_eq!(
        (route.path, route.methods, route.callback),
        (String::new(), Vec::new(), 0)
    );
    assert_eq!(message(&[]).to, Vec::<String>::new());
}

#[test]
fn the_post_types_a_query_reads() {
    let args = |post_type: Option<Value>| {
        let entries = post_type.map(|value| (Key::String(b"post_type".to_vec()), value));
        Value::Array(entries.into_iter().collect())
    };
    let text = |name: &str| Value::String(name.as_bytes().to_vec());
    assert_eq!(post_types(&args(None)), Ok(vec!["post".to_string()]));
    assert_eq!(
        post_types(&args(Some(text("page")))),
        Ok(vec!["page".to_string()])
    );
    let list = Value::Array(vec![(Key::Int(0), text("a")), (Key::Int(1), text("b"))]);
    assert_eq!(
        post_types(&args(Some(list))),
        Ok(vec!["a".to_string(), "b".to_string()])
    );
    let invalid = Err(SdkError::Invalid(
        "post_type names the post types read".into(),
    ));
    assert_eq!(post_types(&args(Some(text("any")))), invalid);
    assert_eq!(post_types(&args(Some(Value::Int(1)))), invalid);
    assert_eq!(
        post_types(&Value::Null),
        Err(SdkError::Invalid("query variables are an object".into()))
    );
}

/// `admin.page`'s position read from its record.
#[test]
fn a_page_s_position_is_read() {
    let some = |value: Val| Val::Option(Some(Box::new(value)));
    let record = Val::Record(
        [
            ("parent", some(Val::String("tools.php".into()))),
            ("page-title", Val::String("P".into())),
            ("menu-title", Val::String("M".into())),
            ("capability", Val::String("read".into())),
            ("slug", Val::String("p".into())),
            ("callback", Val::U32(3)),
            ("icon", Val::String(String::new())),
            ("position", some(Val::S32(5))),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .to_vec(),
    );
    let page = admin_page(&[record]);
    assert_eq!(
        (page.parent.as_deref(), page.position),
        (Some("tools.php"), Some(5))
    );
    assert_eq!(admin_page(&[]).position, None);
}

/// A store in `init`, taking registrations.
fn in_init() -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let (grants, slug) = (Arc::new(crate::Grants::default()), Arc::from("ext"));
    State::store(
        &engine,
        (&grants, &slug),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    )
}

/// A field added again takes its own first place, not another's; one
/// whose arguments are not JSON is refused.
#[test]
fn a_field_added_again_keeps_its_place() {
    let mut store = in_init();
    let state = store.data_mut();
    let add = |state: &mut State, id: &str, title: &str| {
        let args = (
            id.into(),
            title.into(),
            1,
            "p".into(),
            "s".into(),
            "{}".into(),
        );
        add_field(state, args)
    };
    for (id, title) in [("a", "A"), ("b", "B"), ("a", "A2")] {
        assert_eq!(add(state, id, title), Ok(()));
    }
    let titles: Vec<_> = state
        .registered
        .fields
        .iter()
        .map(|f| f.title.as_str())
        .collect();
    assert_eq!(titles, ["A2", "B"]);
    let args = (
        "c".into(),
        "C".into(),
        1,
        "p".into(),
        "s".into(),
        "[".into(),
    );
    let refused = SdkError::Invalid("not JSON".into());
    assert_eq!(add_field(state, args), Err(refused));
    assert_eq!(state.registered.fields.len(), 2);
}

/// A page's icon is a dashicons class the menu prints as it is, or none.
#[test]
fn a_page_s_icon_is_a_plain_class() {
    let mut store = in_init();
    let state = store.data_mut();
    let page = |slug: &str, icon: &str| AdminPage {
        parent: None,
        page_title: "P".into(),
        menu_title: "P".into(),
        capability: "read".into(),
        slug: slug.into(),
        callback: 1,
        icon: icon.into(),
        position: None,
    };
    assert_eq!(add_page(state, page("a", "dashicons-admin-tools")), Ok(()));
    assert_eq!(add_page(state, page("b", "")), Ok(()));
    let refused = Err(SdkError::Invalid(
        "an icon is a dashicons class, or none".into(),
    ));
    for icon in ["dashicons-x' data-x='y", "dashicons-X", "x.svg"] {
        assert_eq!(add_page(state, page("c", icon)), refused, "{icon}");
    }
    assert_eq!(state.registered.pages.len(), 2);
}

/// A route is refused at registration unless its namespace is granted,
/// not empty, without a slash at either end and not core's, its route a
/// regex REST routes use and its arguments' callbacks the extension's by
/// number; an extension registers at most 256.
#[test]
fn routes_are_checked_when_registered() {
    let engine = wasmtime::Engine::default();
    let namespaces = ["", "/ext", "ext/", "wp/v2", "ext/v1"];
    let grants = crate::Grants {
        rest: namespaces.iter().map(|n| (*n).to_string()).collect(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let state = store.data_mut();
    let route = |namespace: &str, path: &str, args: &str| RouteIn {
        namespace: namespace.into(),
        path: path.into(),
        methods: vec!["GET".into()],
        callback: 1,
        permission: 2,
        args: args.into(),
    };
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let slashed = invalid("a namespace neither empty nor starting or ending with /");
    for namespace in ["", "/ext", "ext/"] {
        assert_eq!(register_route(state, route(namespace, "/x", "{}")), slashed);
    }
    let core = invalid("a namespace of core's");
    assert_eq!(register_route(state, route("wp/v2", "/x", "{}")), core);
    let regex = invalid("a route is a regex of the syntax REST routes use");
    assert_eq!(
        register_route(state, route("ext/v1", "/(?=x)", "{}")),
        regex
    );
    let args = invalid("args is an object of the arguments' schemas");
    assert_eq!(register_route(state, route("ext/v1", "/x", "5")), args);
    let named = invalid("each argument is named, and its schema an object");
    for given in [r#"["a"]"#, r#"{"0":{}}"#, r#"{"a":"b"}"#] {
        assert_eq!(
            register_route(state, route("ext/v1", "/x", given)),
            named,
            "{given}"
        );
    }
    let numbered = invalid("an argument's callback is one of the extension's, by number");
    for given in [
        r#"{"a":{"validate_callback":"rest_validate_request_arg"}}"#,
        r#"{"a":{"sanitize_callback":-1}}"#,
        r#"{"a":{"sanitize_callback":true}}"#,
    ] {
        assert_eq!(
            register_route(state, route("ext/v1", "/x", given)),
            numbered,
            "{given}"
        );
    }
    let kept =
        r#"{"a":{"validate_callback":7,"sanitize_callback":false},"b":{"sanitize_callback":null}}"#;
    for _ in 0..256 {
        assert_eq!(register_route(state, route("ext/v1", "/x", kept)), Ok(()));
    }
    let many = invalid("an extension registers at most 256 routes");
    assert_eq!(register_route(state, route("ext/v1", "/y", "{}")), many);
    let first = state.registered.routes.first().map(|route| route.owns(7));
    assert_eq!((state.registered.routes.len(), first), (256, Some(true)));
}

/// Rules, query vars and answers are checked and bounded before anything
/// else, an answer then refused in `init`.
#[test]
fn rules_query_vars_and_answers_are_bounded() {
    let mut store = in_init();
    let state = store.data_mut();
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let rule = |regex: &str, query: &str| (regex.to_string(), query.to_string(), true);
    let unread =
        invalid("a rule is a regex of the syntax rewrite rules use, of at most 1024 bytes");
    assert_eq!(add_rule(state, rule("(", "index.php?x=1")), unread);
    assert_eq!(
        add_rule(state, rule(&"a".repeat(1025), "index.php?x=1")),
        unread
    );
    let query = invalid("a rule's query is index.php? and query vars, of at most 1024 bytes");
    assert_eq!(add_rule(state, rule("a$", "other.php?x=1")), query);
    let long = format!("index.php?{}", "x".repeat(1015));
    assert_eq!(add_rule(state, rule("a$", &long)), query);
    let exact = format!("index.php?{}", "x".repeat(1014));
    assert_eq!(add_rule(state, rule(&"a".repeat(1024), &exact)), Ok(()));
    for n in 1..64 {
        assert_eq!(
            add_rule(state, rule(&format!("a{n}$"), "index.php?x=1")),
            Ok(())
        );
    }
    let rules = invalid("an extension adds at most 64 rules");
    assert_eq!(add_rule(state, rule("b$", "index.php?x=1")), rules);
    assert_eq!(state.registered.rules.len(), 64);
    let named = invalid("a query var is 1 to 64 letters, digits, _ and -");
    for bad in ["", "a b", "a.b", &"x".repeat(65)] {
        assert_eq!(add_query_var(state, bad.into()), named, "{bad}");
    }
    for good in ["a", "A_b-9", &"x".repeat(64), "a"] {
        assert_eq!(add_query_var(state, good.into()), Ok(()), "{good}");
    }
    for n in 3..64 {
        assert_eq!(add_query_var(state, format!("v{n}")), Ok(()));
    }
    assert_eq!(state.registered.query_vars.len(), 64);
    let vars = invalid("an extension adds at most 64 query vars");
    assert_eq!(add_query_var(state, "w".into()), vars);
    let in_init = Err(SdkError::Failed(IN_REQUEST.into()));
    let status = invalid("a status from 200 to 599, but a redirection");
    let sent = |status| respond(state, (status, Vec::new(), Vec::new()));
    for code in [199, 300, 399, 600] {
        assert_eq!(sent(code), status, "{code}");
    }
    for code in [200, 400, 599] {
        assert_eq!(sent(code), in_init, "{code}");
    }
    let sized = invalid("at most 64 headers of 1024 bytes and 8 MiB of body");
    let header = |name: usize, value: usize| ("x".repeat(name), "y".repeat(value));
    let headers = |n| vec![header(1, 1); n];
    assert_eq!(respond(state, (200, headers(65), Vec::new())), sized);
    assert_eq!(respond(state, (200, headers(64), Vec::new())), in_init);
    assert_eq!(
        respond(state, (200, vec![header(1, 1024)], Vec::new())),
        sized
    );
    assert_eq!(
        respond(state, (200, vec![header(24, 1000)], Vec::new())),
        in_init
    );
    assert_eq!(
        respond(state, (200, Vec::new(), vec![0; (8 << 20) + 1])),
        sized
    );
    assert_eq!(respond(state, (200, Vec::new(), vec![0; 8 << 20])), in_init);
    let moved = invalid("a redirection status, and a location and name of at most 1024 bytes");
    let to =
        |location: &str, status, by: &str| redirect(state, (location.into(), status, by.into()));
    for code in [299, 400] {
        assert_eq!(to("/x", code, "by"), moved, "{code}");
    }
    for code in [300, 399] {
        assert_eq!(to("/x", code, "by"), in_init, "{code}");
    }
    assert_eq!(to(&"x".repeat(1022), 301, "by"), in_init);
    assert_eq!(to(&"x".repeat(1023), 301, "by"), moved);
    assert_eq!(set_404(state), in_init);
}

/// A statement whose printed text parses to another tree is the checker's
/// bug: the guest is told it is invalid, and nothing runs.
#[test]
fn a_round_trip_failure_is_invalid() {
    assert_eq!(
        refused(Refused::RoundTrip),
        SdkError::Invalid("the statement did not print as it was checked".into())
    );
}

/// The plugin's own file and folder: a theme has none, and no other
/// plugin's can be named.
#[test]
fn the_own_package_names_only_its_own_file() {
    let store = in_init();
    let theme = own_package(store.data(), "plugin_basename", Vec::new());
    let none = "a theme has no plugin file for plugin_basename";
    assert_eq!(theme, Err(SdkError::Invalid(none.into())));
    let engine = wasmtime::Engine::default();
    let grants = crate::Grants {
        plugin_file: Some("ext/main.php".into()),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let own = |name: &str, args: Vec<Value>| own_package(store.data(), name, args);
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    assert_eq!(own("plugin_basename", Vec::new()), Ok(text("ext/main.php")));
    let folder = text("/wp-content/plugins/ext/");
    assert_eq!(own("plugin_dir_path", Vec::new()), Ok(folder));
    let other = own("plugins_url", vec![text("a.js"), text("other/x.php")]);
    let only = "plugins_url takes its path only";
    assert_eq!(other, Err(SdkError::Invalid(only.into())));
    let failed = Err(SdkError::Failed(IN_REQUEST.into()));
    assert_eq!(own("plugin_dir_url", Vec::new()), failed);
    assert!(own("plugins_url", vec![text("a.js")]).is_err());
}

/// `add_query_arg()` and `remove_query_arg()` answer as PHP does
/// (`reference/sdk/helpers-golden.php`), with the arguments it gives them.
#[test]
fn query_args_answer_as_php() {
    use crate::value::Kind;
    let store = in_init();
    let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
    let lifted = |kind, text: &str| (kind, 0, 0.0, text.to_string());
    let golden = include_str!("../../../hyscribe-sdk/tests/golden/helpers.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let [function, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let args = match function {
            "add_query_arg" => r#"{"c":"x y","b":false,"n":"1"}"#,
            "remove_query_arg" => r#"["c","d"]"#,
            _ => continue,
        };
        let args = vec![lifted(Kind::Json, args), lifted(Kind::Text, &unhex(input))];
        let answer = context_get(store.data(), function.into(), args);
        assert_eq!(
            answer,
            Ok(Value::String(hyscribe_testkit::unhex(output))),
            "{line}"
        );
        seen += 1;
    }
    assert_eq!(seen, 6);
    // A numeric key is an integer key to PHP.
    let args = vec![lifted(Kind::Json, r#"{"0":"a"}"#), lifted(Kind::Text, "/x")];
    let answer = context_get(store.data(), "add_query_arg".into(), args);
    assert_eq!(answer, Ok(Value::String(b"/x?0=a".to_vec())));
}

/// A store in `init` whose manifest names an option, a role, a role it
/// copies and a capability, so each call goes on to the site, which it has
/// none of.
fn granted_in_init() -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let grants = crate::Grants {
        options: ["o".to_string()].into(),
        roles: ["r".to_string()].into(),
        capabilities: ["c".to_string()].into(),
        copy_from: ["editor".to_string()].into(),
        cookies: ["k".to_string()].into(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock)
}

/// Calls that need the request's site fail before they do anything when
/// there is none, each with the same answer.
#[test]
fn calls_without_a_request_fail_at_the_site() {
    use crate::value::Kind;
    let store = granted_in_init();
    let state = store.data();
    let none = || SdkError::Failed(IN_REQUEST.into());
    let null = || (Kind::Null, 0, 0.0, String::new());
    let bad = || (Kind::Json, 0, 0.0, "{".to_string());
    let call = DateCall::WpDate("Y".into(), None);
    assert_eq!(date(state, call).unwrap_err(), none());
    let set = (String::from("o"), null(), None);
    assert_eq!(set_option(state, set, true), Err(none()));
    assert_eq!(delete_option(state, "o"), Err(none()));
    assert_eq!(get_user_option(state, "o"), Err(none()));
    let user = (String::from("o"), null(), false);
    assert_eq!(update_user_option(state, user), Err(none()));
    assert_eq!(get_role(state, "r"), Err(none()));
    let role = (String::from("r"), String::from("R"), Vec::new());
    assert_eq!(add_role(state, role), Err(none()));
    let from = (String::from("r"), String::from("R"), String::from("editor"));
    assert_eq!(add_role_from(state, from), Err(none()));
    let sync = (String::from("r"), String::from("editor"));
    assert_eq!(sync_role(state, sync), Err(none()));
    assert_eq!(meta_grant(state, ObjectKind::User, "k", true), Err(none()));
    assert_eq!(url_to_postid(state, "/x"), Err(none()));
    assert_eq!(insert_post(state, "{}"), Err(none()));
    assert_eq!(update_post(state, "{}"), Err(none()));
    assert_eq!(remove_post(state, 1, Removal::Trash), Err(none()));
    assert_eq!(cookie(state, "k"), Err(none()));
    let get = |name: &str, args: Vec<Lifted>| context_get(state, name.into(), args);
    assert_eq!(get("wp_get_current_user", Vec::new()), Err(none()));
    let text = |text: &str| (Kind::Text, 0, 0.0, text.to_string());
    let json = |json: &str| (Kind::Json, 0, 0.0, json.to_string());
    assert_eq!(
        get("check_admin_referer", vec![text("a"), text("n")]),
        Err(none())
    );
    assert_eq!(get("check_ajax_referer", vec![text("a")]), Err(none()));
    let invalid = |name: &str| Err(SdkError::Invalid(format!("{name} takes text")));
    let uri = vec![json("{}"), json("[1]")];
    assert_eq!(get("add_query_arg", uri.clone()), invalid("add_query_arg"));
    let uri = vec![json("[]"), json("[1]")];
    assert_eq!(get("remove_query_arg", uri), invalid("remove_query_arg"));
    // Lifting a value that is not JSON fails before the site is asked.
    let bad_size = image_size(bad());
    let undecoded = || SdkError::Invalid("a value that does not decode".into());
    assert_eq!(bad_size, Err(undecoded()));
    assert_eq!(attachment_image(state, 1, bad(), ""), Err(undecoded()));
    let attributes = attachment_image(state, 1, text("thumbnail"), "1");
    assert_eq!(
        attributes,
        Err(SdkError::Invalid("the attributes are an object".into()))
    );
    assert_eq!(dynamic_sidebar(state, bad()), Err(undecoded()));
    // A script object and an unknown JSON text.
    let localized = localize(state, "h".into(), "a_$".into(), "{}");
    assert_eq!(localized, Err(none()));
    let localized = localize(state, "h".into(), "a".into(), "{");
    assert_eq!(localized, Err(SdkError::Invalid("not JSON".into())));
}

/// `init` reads granted options from the site it loads on, each read kept;
/// on no site it reads none, and an option it is not granted is refused.
#[test]
fn init_reads_granted_options_and_keeps_each_read() {
    let mut store = granted_in_init();
    let state = store.data_mut();
    let denied = SdkError::Denied("option x is not in the manifest".into());
    assert_eq!(get_option(state, "x"), Err(denied));
    assert_eq!(get_option(state, "o"), Ok(None));
    let site = crate::tests::TestSite::new();
    site.update_option("o", Value::Int(7), None).unwrap();
    let site: Arc<dyn Site> = site;
    state.init_site = Some(site.clone());
    assert_eq!(get_option(state, "o").map(|got| got.is_some()), Ok(true));
    let read = vec![
        ("o".to_string(), None),
        ("o".to_string(), Some(Value::Int(7))),
    ];
    assert_eq!(state.init_reads, read);
    state.init_reads.clear();
    state.grants = Arc::new(crate::Grants {
        options: ["o_fail".to_string()].into(),
        ..crate::Grants::default()
    });
    let failed = SdkError::Failed("the database went away".into());
    assert_eq!(get_option(state, "o_fail"), Err(failed));
    assert_eq!(state.init_reads, Vec::new());
    // Past init, from the request's site, while the request lasts.
    state.phase = Phase::Live {
        site,
        shared: std::sync::Weak::new(),
        me: 0,
    };
    let ended = SdkError::Failed("the request ended".into());
    assert_eq!(get_option(state, "o_fail"), Err(ended));
    assert_eq!(state.init_reads, Vec::new());
}

/// A store in `init` that runs with `grants` of a manifest declaring
/// `declared` (ADR 0032).
fn withheld_in_init(grants: crate::Grants, declared: crate::Grants) -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    store.data_mut().declared = Arc::new(declared);
    store
}

/// The manifest the withheld calls are checked against: one name of each
/// list a registration or a role call reads.
fn declared() -> crate::Grants {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    crate::Grants {
        actions: names(&["a"]),
        sensitive: names(&["map_meta_cap"]),
        shortcodes: names(&["s"]),
        options: names(&["o"]),
        meta: names(&["m"]),
        post_types: names(&["t", "u"]),
        taxonomies: names(&["x"]),
        rest: names(&["ns/v1"]),
        roles: names(&["r"]),
        capabilities: names(&["ext_c", "ext_d"]),
        copy_from: names(&["author"]),
        database: crate::Tables {
            own: names(&["log"]),
            ..crate::Tables::default()
        },
        ..crate::Grants::default()
    }
}

/// A registration the manifest declares but the site withheld answers as
/// made and registers nothing; one it does not declare is denied; past
/// `init` a withheld one is refused as any registration is.
#[test]
fn a_withheld_registration_is_dropped() {
    let mut store = withheld_in_init(crate::Grants::default(), declared());
    let state = store.data_mut();
    let hook = |name: &str| (name.to_string(), HookKind::Action, 1, 10, 1);
    assert_eq!(add(state, hook("a")), Ok(()));
    assert_eq!(add(state, hook("map_meta_cap")), Ok(()));
    let route = |namespace: &str| RouteIn {
        namespace: namespace.into(),
        path: "/x".into(),
        methods: vec!["GET".into()],
        callback: 1,
        permission: 2,
        args: "{}".into(),
    };
    assert_eq!(register_route(state, route("ns/v1")), Ok(()));
    assert_eq!(add_shortcode(state, ("s".into(), 1)), Ok(()));
    assert_eq!(register_post_type(state, ("t".into(), "{}".into())), Ok(()));
    let taxonomy = ("x".into(), vec!["t".into()], "{}".into());
    assert_eq!(register_taxonomy(state, taxonomy), Ok(()));
    let meta = (ObjectKind::Post, "post".into(), "m".into(), "{}".into());
    assert_eq!(register_meta(state, meta), Ok(()));
    let setting = ("ext".into(), "o".into(), "{}".into(), Some(3));
    assert_eq!(register_setting(state, setting), Ok(()));
    assert_eq!(
        map_meta_cap(state, ("ext_c".into(), vec!["edit_posts".into()])),
        Ok(())
    );
    let registered = &state.registered;
    assert!(registered.hooks.is_empty() && registered.routes.is_empty());
    assert!(registered.shortcodes.is_empty() && registered.post_types.is_empty());
    assert!(registered.taxonomies.is_empty() && registered.meta.is_empty());
    assert!(registered.settings.is_empty() && registered.meta_caps.is_empty());
    // A name the manifest does not declare is a bug of the port's.
    let denied = |why: &str| Err(SdkError::Denied(why.into()));
    assert_eq!(add(state, hook("b")), denied("b is not in the manifest"));
    assert_eq!(
        register_route(state, route("other/v1")),
        denied("REST namespace other/v1 is not in the manifest")
    );
    assert_eq!(
        add_shortcode(state, ("z".into(), 1)),
        denied("shortcode z is not in the manifest")
    );
    assert_eq!(
        register_post_type(state, ("q".into(), "{}".into())),
        denied("post type q is not in the manifest")
    );
    let other = (ObjectKind::Post, "post".into(), "n".into(), "{}".into());
    assert_eq!(
        register_meta(state, other),
        denied("meta key n is not in the manifest")
    );
    let other = ("ext".into(), "p".into(), "{}".into(), None);
    assert_eq!(
        register_setting(state, other),
        denied("option p is not in the manifest")
    );
    assert_eq!(
        map_meta_cap(state, ("ext_z".into(), Vec::new())),
        denied("ext_z is not its own capability in [roles] capabilities")
    );
    // Past init, a withheld registration is refused as any is.
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    state.phase = Phase::Live {
        site,
        shared: std::sync::Weak::new(),
        me: 0,
    };
    assert_eq!(add(state, hook("a")), Err(SdkError::Denied(IN_INIT.into())));
}

/// A taxonomy granted for a withheld post type is registered without it;
/// one for a post type the manifest does not declare is denied.
#[test]
fn a_taxonomy_leaves_out_a_withheld_post_type() {
    let grants = crate::Grants {
        taxonomies: ["x".to_string()].into(),
        post_types: ["u".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants, declared());
    let state = store.data_mut();
    let taxonomy = ("x".into(), vec!["t".into(), "u".into()], "{}".into());
    assert_eq!(register_taxonomy(state, taxonomy), Ok(()));
    assert_eq!(state.registered.taxonomies[0].object_types, ["u"]);
    let taxonomy = ("x".into(), vec!["q".into()], "{}".into());
    assert_eq!(
        register_taxonomy(state, taxonomy),
        Err(SdkError::Denied(
            "post type q is not in the manifest".into()
        ))
    );
}

/// A role call of a withheld role, capability or role it copies answers
/// `false` and asks the site nothing, whatever capabilities it names; an
/// undeclared role, role it copies, or capability of a granted role is
/// denied; a granted one goes on to the site, which a store in `init` has
/// none of.
#[test]
fn a_withheld_role_call_changes_nothing() {
    let grants = crate::Grants {
        capabilities: ["ext_d".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants, declared());
    let state = store.data_mut();
    let none = || Err(SdkError::Failed(IN_REQUEST.into()));
    let caps = vec![("ext_c".to_string(), true), ("ext_d".to_string(), true)];
    assert_eq!(
        add_role(state, ("r".into(), "R".into(), caps.clone())),
        Ok(false)
    );
    let from = |from: &str| ("r".to_string(), "R".to_string(), from.to_string());
    assert_eq!(add_role_from(state, from("author")), Ok(false));
    assert_eq!(sync_role(state, ("r".into(), "author".into())), Ok(false));
    assert_eq!(remove_role(state, "r"), Ok(false));
    assert_eq!(role_cap(state, "editor", "ext_c", Some(true)), Ok(false));
    assert_eq!(role_cap(state, "editor", "ext_d", Some(true)), none());
    let denied = |why: &str| Err(SdkError::Denied(why.into()));
    assert_eq!(
        add_role(state, ("q".into(), "Q".into(), Vec::new())),
        denied("role q is not in the manifest")
    );
    // A role it does not declare it copies is denied, whatever is withheld.
    let not_copied = "role editor is not one it copies from in the manifest";
    assert_eq!(add_role_from(state, from("editor")), denied(not_copied));
    assert_eq!(
        sync_role(state, ("r".into(), "editor".into())),
        denied(not_copied)
    );
    let undeclared = ("q".to_string(), "Q".to_string(), "author".to_string());
    assert_eq!(
        add_role_from(state, undeclared),
        denied("role q is not in the manifest")
    );
    // A withheld role answers `false` before its capabilities are asked.
    let unknown = vec![("ext_z".to_string(), true)];
    assert_eq!(
        add_role(state, ("r".into(), "R".into(), unknown.clone())),
        Ok(false)
    );
    assert_eq!(
        remove_role(state, "q"),
        denied("role q is not in the manifest")
    );
    // In `uninstall`, a declared role is removed whatever was approved.
    state.lifecycle = Some(Lifecycle::Uninstall);
    assert_eq!(remove_role(state, "r"), none());
    assert_eq!(
        remove_role(state, "q"),
        denied("role q is not in the manifest")
    );
    // With the role granted, the call goes on, the withheld capability left out.
    state.grants = Arc::new(crate::Grants {
        roles: ["r".to_string()].into(),
        ..(*state.grants).clone()
    });
    assert_eq!(add_role(state, ("r".into(), "R".into(), caps)), none());
    // Its source withheld, a copy or a sync answers `false` and asks the
    // site nothing; approved, it goes on.
    assert_eq!(add_role_from(state, from("author")), Ok(false));
    assert_eq!(sync_role(state, ("r".into(), "author".into())), Ok(false));
    state.grants = Arc::new(crate::Grants {
        copy_from: ["author".to_string()].into(),
        ..(*state.grants).clone()
    });
    assert_eq!(add_role_from(state, from("author")), none());
    assert_eq!(sync_role(state, ("r".into(), "author".into())), none());
    // An undeclared capability of a granted role is denied.
    assert_eq!(
        add_role(state, ("r".into(), "R".into(), unknown)),
        denied("capability ext_z is not in the manifest")
    );
}

/// `dbDelta()` with every own table withheld fails, as its tables are not
/// there to make; `DROP TABLE` in `uninstall` takes any table the manifest
/// declares its own, approved or not, and no other.
#[test]
fn own_tables_withheld_fail_but_uninstall_drops_them() {
    let mut store = withheld_in_init(crate::Grants::default(), declared());
    let state = store.data_mut();
    state.lifecycle = Some(Lifecycle::Activate);
    assert_eq!(
        delta(state, "CREATE TABLE log (id int)"),
        Err(SdkError::Failed(
            "none of its own tables is approved".into()
        ))
    );
    assert_eq!(
        drop_table(state, "log"),
        Err(SdkError::Failed(
            "a table is dropped in uninstall only".into()
        ))
    );
    state.lifecycle = Some(Lifecycle::Uninstall);
    assert_eq!(
        drop_table(state, "log"),
        Err(SdkError::Failed(IN_REQUEST.into()))
    );
    assert!(matches!(
        drop_table(state, "other"),
        Err(SdkError::Denied(_))
    ));
    state.declared = Arc::new(crate::Grants::default());
    assert_eq!(
        delta(state, "CREATE TABLE log (id int)"),
        Err(SdkError::Denied(
            "[database] own is not in the manifest".into()
        ))
    );
}

/// A granted meta key WordPress keeps of its own users is still refused
/// as a user's meta to register.
#[test]
fn a_granted_core_user_meta_key_is_not_registered() {
    let grants = crate::Grants {
        meta: ["nickname".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants.clone(), grants);
    let state = store.data_mut();
    let meta = (
        ObjectKind::User,
        "user".into(),
        "nickname".into(),
        "{}".into(),
    );
    assert!(register_meta(state, meta).is_err());
    assert!(state.registered.meta.is_empty());
}
