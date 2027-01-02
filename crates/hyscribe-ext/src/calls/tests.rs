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

/// `to_ping` is a field of `$postarr`, a text as the others; `pinged`, which
/// only the pings write, is not.
#[test]
fn postarr_takes_to_ping_as_text() {
    let given = json(r#"{"post_title":"A","to_ping":"http://a.test/"}"#).unwrap();
    assert_eq!(postarr(given.clone(), &[]), Ok(given));
    let listed = json(r#"{"to_ping":["http://a.test/"]}"#).unwrap();
    let not_text = SdkError::Invalid("to_ping is a string or a number".into());
    assert_eq!(postarr(listed, &[]), Err(not_text));
    let pinged = json(r#"{"pinged":"http://a.test/"}"#).unwrap();
    let unserved = SdkError::Invalid("pinged is not served".into());
    assert_eq!(postarr(pinged, &[]), Err(unserved));
}

#[test]
fn taxonomy_names_are_lower_case_and_not_cores() {
    assert_eq!(own_name("ext_brand", "Taxonomy", &CORE_TAXONOMIES), Ok(()));
    for name in [
        "Category",
        "CATEGORY",
        "category",
        "Post_Tag",
        "nav_menu",
        "Ext_Brand",
    ] {
        assert!(
            own_name(name, "Taxonomy", &CORE_TAXONOMIES).is_err(),
            "{name}"
        );
    }
    let names = ["Category".to_string()];
    let mut store = granting(&names);
    let refused = register_taxonomy(
        store.data_mut(),
        ("Category".into(), Vec::new(), "{}".into()),
    );
    assert!(refused.is_err());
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
fn template_arguments_read_from_vals_with_their_shape_checked() {
    let blank = template_args(None);
    assert_eq!((blank.title, blank.description), (None, None));
    assert_eq!((blank.content, blank.post_types), (Vec::new(), Vec::new()));
    let some = |text: &str| Val::Option(Some(Box::new(Val::String(text.into()))));
    let record = Val::Record(vec![
        ("title".into(), some("T")),
        ("description".into(), Val::Option(None)),
        (
            "content".into(),
            Val::List(vec![Val::U8(1), Val::Bool(true), Val::U8(3)]),
        ),
        (
            "post-types".into(),
            Val::List(vec![Val::String("page".into())]),
        ),
    ]);
    let args = template_args(Some(&record));
    assert_eq!((args.title, args.description), (Some("T".into()), None));
    assert_eq!(args.content, [1, 0, 3]);
    assert_eq!(args.post_types, ["page"]);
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
        (Some("tools.php"), Some(5.0))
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

/// A store in `init` whose manifest grants every name in `names`.
fn granting(names: &[String]) -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let grants = crate::Grants {
        post_types: names.iter().cloned().collect(),
        taxonomies: names.iter().cloned().collect(),
        post_statuses: names.iter().cloned().collect(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    State::store(
        &engine,
        (&grants, &slug),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    )
}

/// An extension registers at most 64 post types and 1024 taxonomies. A name
/// registered again replaces the first, in its place, as a PHP array's key
/// does.
#[test]
fn types_are_bounded_and_registered_again_in_place() {
    let names: Vec<String> = (0..=1024).map(|n| format!("t{n}")).collect();
    let mut store = granting(&names);
    let state = store.data_mut();
    let kind = |state: &mut State, name: &str, args: &str| {
        register_post_type(state, (name.into(), args.into()))
    };
    for name in &names[..64] {
        assert_eq!(kind(state, name, "{}"), Ok(()));
    }
    let many = Err(SdkError::Invalid(
        "an extension registers at most 64 post types".into(),
    ));
    assert_eq!(kind(state, "t64", "{}"), many);
    assert_eq!(kind(state, "t3", r#"{"public":true}"#), Ok(()));
    let registered = &state.registered;
    assert_eq!(registered.post_types.len(), 64);
    // Registered again, it is one more in the order.
    assert_eq!(registered.order.len(), 65);
    assert_eq!(registered.post_types[3].0, "t3");
    assert_eq!(
        json_encode(&registered.post_types[3].1),
        Some(br#"{"public":true}"#.to_vec())
    );
    let tax = |state: &mut State, name: &str, args: &str| {
        register_taxonomy(state, (name.into(), vec!["t0".into()], args.into()))
    };
    for name in &names[..1024] {
        assert_eq!(tax(state, name, "{}"), Ok(()));
    }
    let many = Err(SdkError::Invalid(
        "an extension registers at most 1024 taxonomies".into(),
    ));
    assert_eq!(tax(state, "t1024", "{}"), many);
    assert_eq!(tax(state, "t5", r#"{"public":false}"#), Ok(()));
    let registered = &state.registered;
    assert_eq!(registered.taxonomies.len(), 1024);
    assert_eq!(registered.taxonomies[1023].name, "t1023");
    assert_eq!(registered.order.len(), 65 + 1025);
    assert_eq!(registered.taxonomies[5].name, "t5");
    assert_eq!(
        json_encode(&registered.taxonomies[5].args),
        Some(br#"{"public":false}"#.to_vec())
    );
    // The two registered again above count, and the last one past the bound
    // changes nothing.
    for _ in 2..MAX_AGAIN {
        assert_eq!(tax(state, "t5", "{}"), Ok(()));
    }
    let why = format!(
        "an extension registers types and taxonomies again, and changes features, at most {MAX_AGAIN} times"
    );
    let past = tax(state, "t5", r#"{"public":true}"#);
    assert_eq!(past, Err(SdkError::Invalid(why)));
    let kept = json_encode(&state.registered.taxonomies[5].args);
    assert_eq!(kept, Some(b"[]".to_vec()));
}

/// The arguments of a type or taxonomy are bounded where they are
/// registered: their size, their nesting and the entries of a list, each
/// at its edge.
#[test]
fn registration_arguments_are_bounded() {
    let names = ["a".to_string()];
    let mut store = granting(&names);
    let state = store.data_mut();
    let nested = |levels: usize| format!("{}1{}", "[".repeat(levels), "]".repeat(levels));
    let supports = |count: usize| {
        let each: Vec<String> = (0..count).map(|n| format!("\"f{n}\"")).collect();
        format!(r#"{{"supports":[{}]}}"#, each.join(","))
    };
    let template = |levels: usize| format!(r#"{{"template":{}}}"#, nested(levels));
    let padded = |len: usize| {
        let head = r#"{"description":""#;
        let fill = len - head.len() - 2;
        format!(r#"{head}{}"}}"#, "x".repeat(fill))
    };
    let refused = |what: &str| Err(SdkError::Invalid(what.into()));
    let size = |what: &str| format!("{what} is at most {MAX_TYPE_ARGS} bytes");
    let shape = "the arguments of a post type or taxonomy nest at most 16 levels and hold at most 256 entries in a list";
    let fits = [supports(256), template(15), padded(MAX_TYPE_ARGS)];
    for args in fits {
        assert_eq!(
            register_post_type(state, ("a".into(), args.clone())),
            Ok(())
        );
        let tax = register_taxonomy(state, ("a".into(), Vec::new(), args));
        assert_eq!(tax, Ok(()));
    }
    let past = [
        (supports(257), shape.to_string(), shape.to_string()),
        (template(16), shape.to_string(), shape.to_string()),
        (
            padded(MAX_TYPE_ARGS + 1),
            size("a post type's arguments"),
            size("a taxonomy's arguments"),
        ),
    ];
    for (args, error, taxonomy_error) in past {
        let kind = register_post_type(state, ("a".into(), args.clone()));
        assert_eq!(kind, refused(&error));
        let tax = register_taxonomy(state, ("a".into(), Vec::new(), args));
        assert_eq!(tax, refused(&taxonomy_error));
    }
}

/// A post type's name is `sanitize_key()`'d as PHP does, and the grant is
/// for the name that results; a taxonomy's is not, and one that
/// `sanitize_key()` would change is refused.
#[test]
fn a_post_type_name_is_sanitized_before_the_grant() {
    let mut store = granting(&["extbook".to_string(), "Ext.Tax".to_string()]);
    let state = store.data_mut();
    assert_eq!(
        register_post_type(state, ("Ext.Book".into(), "{}".into())),
        Ok(())
    );
    assert_eq!(state.registered.post_types[0].0, "extbook");
    let tax = register_taxonomy(state, ("Ext.Tax".into(), Vec::new(), "{}".into()));
    assert!(matches!(tax, Err(SdkError::Invalid(_))), "{tax:?}");
    assert!(state.registered.taxonomies.is_empty());
    let mut store = granting(&["Ext.Book".to_string()]);
    let state = store.data_mut();
    let kind = register_post_type(state, ("Ext.Book".into(), "{}".into()));
    assert!(kind.is_err());
    assert!(state.registered.post_types.is_empty());
}

/// A slug is plain: a rewrite slug and a string `has_archive` that hold
/// regex syntax, or run past 128 bytes, are refused; the paths shops use,
/// with rewrite tags and non-Latin letters, are not.
#[test]
fn slugs_hold_no_regex_syntax() {
    let names = ["a".to_string()];
    let mut store = granting(&names);
    let state = store.data_mut();
    let refused = Err(SdkError::Invalid(
        "a slug is at most 128 letters, digits, _, - and /, with %tags%".into(),
    ));
    let long = "a".repeat(129);
    let bad = [
        "(.*)", "a.b", "a|b", "a b", "/a", "a/", "a//b", "%a", "%%", "%A%", "%a b%", "a%", &long,
        "a?", "a$", "^a", "[a]",
    ];
    for slug in bad {
        let rewrite = format!(r#"{{"rewrite":{{"slug":"{slug}"}}}}"#);
        let archive = format!(r#"{{"has_archive":"{slug}"}}"#);
        for args in [rewrite, archive] {
            let kind = register_post_type(state, ("a".into(), args.clone()));
            assert_eq!(kind, refused, "{args}");
            let tax = register_taxonomy(state, ("a".into(), Vec::new(), args.clone()));
            assert_eq!(tax, refused, "{args}");
        }
    }
    let good = [
        "shop",
        "product-category",
        "shop/%product_cat%",
        "a/b/c",
        &"a".repeat(128),
        "produit_é",
        "商品",
        "%a-b%/x",
    ];
    for slug in good {
        let args = format!(r#"{{"rewrite":{{"slug":"{slug}"}},"has_archive":"{slug}"}}"#);
        assert_eq!(
            register_post_type(state, ("a".into(), args)),
            Ok(()),
            "{slug}"
        );
    }
    let by_hand = |args: &str| crate::slugs_valid(&json_decode(args.as_bytes()).unwrap());
    assert!(by_hand(r#"{"rewrite":{"slug":"shop/%product_cat%"}}"#));
    assert!(!by_hand(r#"{"has_archive":"(.*)"}"#));
    // Not strings: no slug to check.
    for args in [
        r#"{"has_archive":true,"rewrite":{"slug":""}}"#,
        r#"{"has_archive":false,"rewrite":false}"#,
        r#"{"rewrite":{"slug":null},"has_archive":null}"#,
        r#"{"rewrite":{"slug":12}}"#,
        "[]",
    ] {
        assert_eq!(
            register_post_type(state, ("a".into(), args.into())),
            Ok(()),
            "{args}"
        );
    }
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

/// `add_menu_page()` takes a position between two of core's, any finite
/// number, which stands for the page's own.
#[test]
fn a_page_s_position_may_be_a_fraction() {
    let mut store = in_init();
    let state = store.data_mut();
    let field = |name: &str, value| (name.to_string(), value);
    let string = |text: &str| Val::String(text.into());
    let page = |slug: &str| {
        Val::Record(vec![
            field("parent", Val::Option(None)),
            field("page-title", string("P")),
            field("menu-title", string("P")),
            field("capability", string("read")),
            field("slug", string(slug)),
            field("callback", Val::U32(1)),
            field("icon", string("")),
            field("position", Val::Option(Some(Box::new(Val::S32(3))))),
        ])
    };
    assert_eq!(add_page_at(state, &[page("a"), Val::Float64(58.5)]), Ok(()));
    assert_eq!(add_page(state, admin_page(&[page("b")])), Ok(()));
    let refused = Err(SdkError::Invalid("a position is a number".into()));
    for position in [f64::NAN, f64::INFINITY] {
        assert_eq!(
            add_page_at(state, &[page("c"), Val::Float64(position)]),
            refused
        );
    }
    assert_eq!(add_page_at(state, &[page("c")]), refused);
    let held = state.registered.pages.iter();
    let held: Vec<_> = held
        .map(|page| (page.slug.as_str(), page.position))
        .collect();
    assert_eq!(held, [("a", Some(58.5)), ("b", Some(3.0))]);
}

/// `remove_submenu_page()` takes any entry of a menu the extension added,
/// and one of core's as the manifest names it; one the site withheld is
/// left and `init` goes on.
#[test]
fn a_menu_entry_is_hidden_as_the_manifest_names_it() {
    let hiding = |item: &str| crate::Grants {
        hidden_items: [item.to_string()].into(),
        ..crate::Grants::default()
    };
    let granted = hiding("tools.php/import.php");
    let declared = crate::Grants {
        hidden_items: ["tools.php/import.php", "tools.php/export.php"]
            .map(String::from)
            .into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(granted, declared);
    let state = store.data_mut();
    let item = |menu: &str, item: &str| (menu.to_string(), item.to_string());
    let page = |slug: &str, parent: Option<&str>| AdminPage {
        parent: parent.map(String::from),
        page_title: "P".into(),
        menu_title: "P".into(),
        capability: "read".into(),
        slug: slug.into(),
        callback: 1,
        icon: String::new(),
        position: None,
    };
    let own = item("own", "own");
    assert!(matches!(
        remove_submenu_page(state, own.clone()),
        Err(SdkError::Denied(_))
    ));
    assert_eq!(add_page(state, page("own", None)), Ok(()));
    assert_eq!(add_page(state, page("under", Some("tools.php"))), Ok(()));
    let kept = [
        own,
        item("tools.php", "under"),
        item("tools.php", "import.php"),
    ];
    for entry in &kept {
        assert_eq!(remove_submenu_page(state, entry.clone()), Ok(()));
    }
    assert_eq!(
        remove_submenu_page(state, item("tools.php", "export.php")),
        Ok(())
    );
    for other in ["erase.php", "another"] {
        let refused = remove_submenu_page(state, item("tools.php", other));
        assert!(matches!(refused, Err(SdkError::Denied(_))), "{other}");
    }
    // A page named as core's file does not make core's entry its own.
    let taken = ["export-personal-data.php", "plugin-install.php"];
    for (slug, menu) in taken.into_iter().zip(["tools.php", "plugins.php"]) {
        assert_eq!(add_page(state, page(slug, Some(menu))), Ok(()));
        let refused = remove_submenu_page(state, item(menu, slug));
        assert!(matches!(refused, Err(SdkError::Denied(_))), "{slug}");
    }
    let long = "a".repeat(MAX_TEXT + 1);
    let refused = remove_submenu_page(state, item("own", &long));
    assert!(matches!(refused, Err(SdkError::Invalid(_))));
    assert_eq!(state.registered.hidden_items, kept);
    for n in kept.len()..MAX_PAGES {
        assert_eq!(
            remove_submenu_page(state, item("own", &n.to_string())),
            Ok(())
        );
    }
    assert_eq!(
        remove_submenu_page(state, item("own", "past")),
        too_many(MAX_PAGES, "hidden menu entries")
    );
    let (mut store, _request, _) = live_store(crate::Grants::default());
    let late = remove_submenu_page(store.data_mut(), item("own", "own"));
    assert_eq!(late, Err(SdkError::Denied(IN_INIT.into())));
}

/// `register_setting()` takes the arguments the host reads, and
/// `get_option()` answers the default the option was last registered with.
#[test]
fn a_setting_has_a_default_and_a_place_in_rest() {
    let grants = crate::Grants {
        options: ["ext_a".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants.clone(), grants);
    let state = store.data_mut();
    let mut register = |args: &str| {
        let setting = (
            "ext".to_string(),
            "ext_a".to_string(),
            args.to_string(),
            None,
        );
        register_setting(state, setting)
    };
    let unknown =
        "a setting's arguments are its type, label, description, default and show_in_rest";
    for args in [r#"{"group":"x"}"#, "1", r#"["string"]"#] {
        assert_eq!(
            register(args),
            Err(SdkError::Invalid(unknown.into())),
            "{args}"
        );
    }
    let shown = "a setting's show_in_rest is true, false, or a name and a schema";
    for rest in [
        "1",
        "\"yes\"",
        r#"{"prepare_callback":"x"}"#,
        r#"{"name":""}"#,
        r#"{"name":"a/b"}"#,
        r#"{"name":5}"#,
        r#"{"schema":true}"#,
        &format!(r#"{{"name":"{}"}}"#, "a".repeat(65)),
    ] {
        let args = format!(r#"{{"show_in_rest":{rest}}}"#);
        assert_eq!(
            register(&args),
            Err(SdkError::Invalid(shown.into())),
            "{rest}"
        );
    }
    for args in [
        "{}",
        r#"{"show_in_rest":false}"#,
        r#"{"show_in_rest":{"name":"ext-A_1","schema":{"minimum":1}},"default":1}"#,
        r#"{"type":"integer","label":"A","description":"a","default":2,"show_in_rest":true}"#,
    ] {
        assert_eq!(register(args), Ok(()), "{args}");
    }
    let settings = &state.registered.settings;
    assert_eq!(
        registered_default(settings.iter(), "ext_a"),
        Some(Value::Int(2))
    );
    assert_eq!(registered_default(settings.iter(), "ext_b"), None);
    let read = get_option(state, "ext_a").unwrap();
    assert_eq!(read.map(|read| lifted(read).unwrap()), Some(Value::Int(2)));
}

/// Init checks core files, post types and known pages. A slug that may
/// name another plugin's menu is resolved once all plugins have loaded.
#[test]
fn a_page_s_parent_is_a_menu() {
    let mut store = granting(&["ext_ticket".to_string()]);
    let state = store.data_mut();
    let page = |slug: &str, parent: Option<&str>| AdminPage {
        parent: parent.map(String::from),
        page_title: "P".into(),
        menu_title: "P".into(),
        capability: "read".into(),
        slug: slug.into(),
        callback: 1,
        icon: String::new(),
        position: None,
    };
    let own = Some("edit.php?post_type=ext_ticket");
    let refused = |parent: &str| Err(SdkError::Invalid(format!("{parent} is not a menu")));
    assert_eq!(
        add_page(state, page("a", own)),
        refused("edit.php?post_type=ext_ticket")
    );
    assert_eq!(
        register_post_type(state, ("ext_ticket".into(), "{}".into())),
        Ok(())
    );
    assert_eq!(add_page(state, page("a", own)), Ok(()));
    assert_eq!(
        add_page(state, page("b", Some("edit.php?post_type=ext_gone"))),
        refused("edit.php?post_type=ext_gone")
    );
    assert_eq!(add_page(state, page("c", None)), Ok(()));
    assert_eq!(add_page(state, page("d", Some("c"))), Ok(()));
    assert_eq!(
        add_page(state, page("e", Some("edit.php?post_type=page"))),
        Ok(())
    );
    assert_eq!(add_page(state, page("f", Some("a"))), refused("a"));
    assert_eq!(add_page(state, page("f", Some("f"))), refused("f"));
    assert_eq!(add_page(state, page("f", Some("../x"))), refused("../x"));
    assert_eq!(add_page(state, page("f", Some("other.php"))), Ok(()));
    // A submenu page named like its own menu is that menu's first entry,
    // once; a page that is itself a submenu entry is no menu for one.
    assert_eq!(add_page(state, page("c", Some("c"))), Ok(()));
    let added = Err(SdkError::Invalid("page c is added".into()));
    assert_eq!(add_page(state, page("c", Some("c"))), added);
    assert_eq!(add_page(state, page("c", None)), added);
    assert_eq!(add_page(state, page("d", Some("d"))), refused("d"));
    // Another menu's slug is no excuse for the same slug under it.
    assert_eq!(add_page(state, page("c", Some("other.php"))), added);
}

/// A route is refused at registration unless its namespace is granted,
/// not empty, without a slash at either end and not core's, its route a
/// regex REST routes use and its arguments' callbacks the extension's by
/// number; an extension registers at most 256 in a namespace and 768 in
/// all.
#[test]
fn routes_are_checked_when_registered() {
    let engine = wasmtime::Engine::default();
    let namespaces = [
        "", "/ext", "ext/", "wp/v2", "ext/v1", "ext/v2", "ext/v3", "ext/v4",
    ];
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
        allow_batch: false,
        schema: String::new(),
        replace: false,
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
    let full = invalid("a namespace holds at most 256 routes of an extension");
    assert_eq!(register_route(state, route("ext/v1", "/y", "{}")), full);
    let first = state.registered.routes.first().map(|route| route.owns(7));
    assert_eq!((state.registered.routes.len(), first), (256, Some(true)));
    for namespace in ["ext/v2", "ext/v3"] {
        for _ in 0..256 {
            assert_eq!(register_route(state, route(namespace, "/x", "{}")), Ok(()));
        }
    }
    let many = invalid("an extension registers at most 768 routes");
    assert_eq!(register_route(state, route("ext/v4", "/y", "{}")), many);
    assert_eq!(register_route(state, route("ext/v1", "/y", "{}")), full);
    assert_eq!(state.registered.routes.len(), 768);
}

/// A route's schema (SDK 0.9) is a JSON object within its bounds, shared
/// by the routes that give the same; `override` puts a route in the place
/// of those the extension registered on its path before.
#[test]
fn route_schemas_and_overrides() {
    let engine = wasmtime::Engine::default();
    let grants = crate::Grants {
        rest: ["ext/v1".to_string()].into(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let state = store.data_mut();
    let route = |path: &str, callback: u32, schema: &str, replace: bool| RouteIn {
        namespace: "ext/v1".into(),
        path: path.into(),
        methods: vec!["GET".into()],
        callback,
        permission: 2,
        args: "{}".into(),
        allow_batch: false,
        schema: schema.into(),
        replace,
    };
    let crossed = route_options_in(&[
        Val::Record(vec![
            ("namespace".into(), Val::String("ext/v1".into())),
            ("path".into(), Val::String("/a".into())),
        ]),
        Val::String("{}".into()),
        Val::Bool(true),
    ]);
    assert_eq!(
        (&*crossed.path, &*crossed.schema, crossed.replace),
        ("/a", "{}", true)
    );
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let object = invalid("a route's schema is a JSON object");
    for given in ["[1]", "\"x\"", "5"] {
        assert_eq!(
            register_route(state, route("/a", 1, given, false)),
            object,
            "{given}"
        );
    }
    let json = invalid("not JSON");
    assert_eq!(register_route(state, route("/a", 1, "{", false)), json);
    let big = format!("{{\"t\":\"{}\"}}", "x".repeat(256 << 10));
    let long = invalid("a route's schema is at most 256 KiB");
    assert_eq!(register_route(state, route("/a", 1, &big, false)), long);
    let schema = r#"{"title":"a"}"#;
    for path in ["/a", "/b", "/c"] {
        assert_eq!(register_route(state, route(path, 1, schema, false)), Ok(()));
    }
    let routes = &state.registered.routes;
    let shared = |n: usize| routes[n].schema.clone().unwrap();
    assert!(Arc::ptr_eq(&shared(0), &shared(2)));
    assert_eq!(&*shared(1), schema);
    // Fifteen distinct schemas of a quarter MiB and the first fill 4 MiB but
    // a quarter MiB less 13 bytes; a sixteenth is refused, one given before
    // is not.
    let each = |n: usize| format!("{{\"t\":\"{n:02}{}\"}}", "x".repeat((256 << 10) - 10));
    for n in 0..15 {
        let path = format!("/s{n}");
        assert_eq!(
            register_route(state, route(&path, 1, &each(n), false)),
            Ok(())
        );
    }
    let full = invalid("an extension's route schemas are at most 4 MiB");
    assert_eq!(
        register_route(state, route("/t", 1, &each(99), false)),
        full
    );
    assert_eq!(
        register_route(state, route("/t", 1, &each(3), false)),
        Ok(())
    );
    // What is left, to the byte.
    let last = format!("{{\"t\":\"{}\"}}", "x".repeat((256 << 10) - 21));
    assert_eq!(register_route(state, route("/u", 1, &last, false)), Ok(()));
    // `/b` again, then overridden: in the first one's place, alone.
    assert_eq!(register_route(state, route("/b", 4, "", false)), Ok(()));
    assert_eq!(register_route(state, route("/b", 5, "", true)), Ok(()));
    assert_eq!(register_route(state, route("/d", 6, "", true)), Ok(()));
    let routes = &state.registered.routes;
    let callbacks: Vec<(String, u32)> = routes
        .iter()
        .filter(|r| ["/a", "/b", "/c", "/d"].contains(&r.path.as_str()))
        .map(|r| (r.path.clone(), r.callback))
        .collect();
    let expected = [("/a", 1), ("/b", 5), ("/c", 1), ("/d", 6)];
    let expected: Vec<(String, u32)> = expected.iter().map(|(p, c)| ((*p).into(), *c)).collect();
    assert_eq!(callbacks, expected);
    assert_eq!(routes[1].schema, None);
    // Past init, a route is refused as any registration is.
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    state.phase = Phase::Live {
        site,
        shared: std::sync::Weak::new(),
        me: 0,
    };
    let denied = Err(SdkError::Denied(IN_INIT.into()));
    assert_eq!(register_route(state, route("/z", 1, "{}", false)), denied);
}

/// Endpoints and rewrite tags (SDK 0.9) are checked and bounded before
/// anything else; their query vars are added as PHP adds them; a tag PHP
/// turns away changes nothing.
#[test]
fn endpoints_and_tags_are_checked_and_bounded() {
    let mut store = in_init();
    let state = store.data_mut();
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let named = invalid(
        "an endpoint and its query var are at most 64 bytes of letters, digits, _ and - between single slashes",
    );
    let endpoint =
        |name: &str, places, var: Option<&str>| (name.to_string(), places, var.map(String::from));
    for bad in ["", "/a", "a/", "a//b", "a.b", "a(b", "a b", &"x".repeat(65)] {
        assert_eq!(add_endpoint(state, endpoint(bad, 1, None)), named, "{bad}");
        assert_eq!(
            add_endpoint(state, endpoint("a", 1, Some(bad))),
            named,
            "{bad}"
        );
    }
    let places = invalid("an endpoint's places are bits of EP_ALL");
    assert_eq!(add_endpoint(state, endpoint("a", 8192, None)), places);
    assert_eq!(
        add_endpoint(
            state,
            endpoint("wc/file/transient", 8191, Some("wc/file/transient"))
        ),
        Ok(())
    );
    assert_eq!(
        add_endpoint(state, endpoint(&"x".repeat(64), 0, Some("ext_x"))),
        Ok(())
    );
    assert_eq!(add_endpoint(state, endpoint("orders", 4096, None)), Ok(()));
    for n in 3..32 {
        assert_eq!(
            add_endpoint(state, endpoint(&format!("e{n}"), 1, None)),
            Ok(())
        );
    }
    let many = invalid("an extension adds at most 32 endpoints");
    assert_eq!(add_endpoint(state, endpoint("f", 1, None)), many);
    let first = state.registered.endpoints.first().cloned();
    let wc = "wc/file/transient".to_string();
    assert_eq!(
        first,
        Some(Endpoint {
            name: wc.clone(),
            places: 8191,
            query_var: Some(wc.clone())
        })
    );
    assert_eq!(state.registered.query_vars, [wc, "ext_x".to_string()]);
    // A tag PHP's check turns away changes nothing.
    let tag = |tag: &str, regex: &str, query: &str| {
        (tag.to_string(), regex.to_string(), query.to_string())
    };
    for ignored in ["", "%", "%%", "x", "%x", "x%", "xx%"] {
        assert_eq!(add_tag(state, tag(ignored, "(", "")), Ok(()), "{ignored}");
    }
    let tagged = invalid("a rewrite tag is 1 to 64 letters, digits, _ and - between two %");
    let long = format!("%{}%", "x".repeat(65));
    for bad in ["%%%", "%a b%", "%a/b%", &long] {
        assert_eq!(add_tag(state, tag(bad, "(.+)", "")), tagged, "{bad}");
    }
    let unread = invalid("a tag's regex is of the syntax rewrite rules use, of at most 1024 bytes");
    assert_eq!(add_tag(state, tag("%a%", "(", "")), unread);
    assert_eq!(add_tag(state, tag("%a%", &"a".repeat(1025), "")), unread);
    let query = invalid("a tag's query is at most 1024 bytes");
    assert_eq!(add_tag(state, tag("%a%", "(.+)", &"q".repeat(1025))), query);
    let exact = format!("%{}%", "x".repeat(64));
    assert_eq!(
        add_tag(state, tag(&exact, &"a".repeat(1024), &"q".repeat(1024))),
        Ok(())
    );
    assert_eq!(add_tag(state, tag("%ext_tag%", "([0-9]+)", "")), Ok(()));
    assert_eq!(add_tag(state, tag("%ext_zero%", "([0-9]+)", "0")), Ok(()));
    assert_eq!(
        add_tag(state, tag("%ext_code%", "([a-z]{2})", "code=")),
        Ok(())
    );
    for n in 4..32 {
        assert_eq!(
            add_tag(state, tag(&format!("%t{n}%"), "(.+)", "t=")),
            Ok(())
        );
    }
    let many = invalid("an extension adds at most 32 rewrite tags");
    assert_eq!(add_tag(state, tag("%u%", "(.+)", "u=")), many);
    let queries: Vec<&str> = state
        .registered
        .tags
        .iter()
        .take(4)
        .map(|t| t.query.as_str())
        .collect();
    assert_eq!(queries[1..], ["ext_tag=", "ext_zero=", "code="]);
    assert_eq!(state.registered.query_vars[2..], ["ext_tag", "ext_zero"]);
    let kinds = state
        .registered
        .order
        .iter()
        .map(|kind| format!("{kind:?}"));
    let kinds: Vec<String> = kinds.collect();
    assert_eq!(kinds.len(), 64);
    assert_eq!((kinds[0].as_str(), kinds[63].as_str()), ("Endpoint", "Tag"));
    // Off `init`, refused once checked.
    let (mut store, _request, _site) = live_store(crate::Grants::default());
    let state = store.data_mut();
    let denied = Err(SdkError::Denied(IN_INIT.into()));
    assert_eq!(add_endpoint(state, endpoint("a", 1, None)), denied);
    assert_eq!(add_tag(state, tag("%a%", "(.+)", "")), denied);
    assert_eq!(add_tag(state, tag("a", "(", "")), Ok(()));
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
    for n in 1..1024 {
        assert_eq!(
            add_rule(state, rule(&format!("a{n}$"), "index.php?x=1")),
            Ok(())
        );
    }
    let rules = invalid("an extension adds at most 1024 rules");
    assert_eq!(add_rule(state, rule("b$", "index.php?x=1")), rules);
    assert_eq!(state.registered.rules.len(), 1024);
    assert_eq!(state.registered.rules[1023].regex, "a1023$");
    assert_eq!(state.registered.order.len(), 1024);
    let named = invalid("a query var is 1 to 64 letters, digits, _ and -");
    for bad in ["", "a b", "a.b", &"x".repeat(65)] {
        assert_eq!(add_query_var(state, bad.into()), named, "{bad}");
    }
    for good in ["a", "A_b-9", &"x".repeat(64), "a"] {
        assert_eq!(add_query_var(state, good.into()), Ok(()), "{good}");
    }
    for n in 3..1024 {
        assert_eq!(add_query_var(state, format!("v{n}")), Ok(()));
    }
    assert_eq!(state.registered.query_vars.len(), 1024);
    let vars = invalid("an extension adds at most 1024 query vars");
    assert_eq!(add_query_var(state, "w".into()), vars);
    assert_eq!(state.registered.query_vars[1023], "v1023");
    // One already added is no more.
    assert_eq!(add_query_var(state, "v3".into()), Ok(()));
    // An endpoint's or a tag's var counts among them, and refused, adds nothing.
    assert_eq!(add_endpoint(state, ("w".into(), 1, Some("w".into()))), vars);
    assert_eq!(
        add_tag(state, ("%w%".into(), "(.+)".into(), String::new())),
        vars
    );
    assert_eq!(
        add_endpoint(state, ("w".into(), 1, Some("v3".into()))),
        Ok(())
    );
    assert_eq!(add_endpoint(state, ("w".into(), 1, None)), Ok(()));
    assert!(state.registered.tags.is_empty());
    assert_eq!(state.registered.endpoints.len(), 2);
    let in_init = Err(SdkError::Failed(IN_REQUEST.into()));
    let status = invalid("a status from 200 to 599, but a redirection");
    let sent = |status| respond(state, (status, Vec::new(), Vec::new()));
    // Status 0, the page's own, is SDK 0.9's; earlier extensions get it
    // refused as before.
    for code in [0, 199, 300, 399, 600] {
        assert_eq!(sent(code), status, "{code}");
    }
    for code in [200, 400, 599] {
        assert_eq!(sent(code), in_init, "{code}");
    }
    state.page_status = true;
    assert_eq!(respond(state, (0, Vec::new(), Vec::new())), in_init);
    assert_eq!(respond(state, (199, Vec::new(), Vec::new())), status);
    state.page_status = false;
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
        let args = lifted_all(args).unwrap();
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
    let args = lifted_all(args).unwrap();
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
        editable_roles: true,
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
    assert_eq!(editable_roles(state), Err(none()));
    assert_eq!(meta_grant(state, ObjectKind::User, "k", true), Err(none()));
    assert_eq!(url_to_postid(state, "/x"), Err(none()));
    assert_eq!(insert_post(state, "{}"), Err(none()));
    assert_eq!(update_post(state, "{}"), Err(none()));
    assert_eq!(remove_post(state, 1, Removal::Trash), Err(none()));
    let post = crate::Post::default();
    assert_eq!(others::update(state, Value::Null, &post), Err(none()));
    assert_eq!(others::remove(state, &post, Removal::Trash), Err(none()));
    assert_eq!(query(state, "{}"), Err(none()));
    assert_eq!(count_posts(state, ("t".into(), vec![1])), Err(none()));
    assert_eq!(set_count(state, ("t".into(), 1, 1)), Err(none()));
    assert_eq!(cookie(state, "k"), Err(none()));
    let place = (String::from("ext/a"), String::from("b"), 1);
    assert_eq!(derive(state, place), Err(none()));
    let get = |name: &str, args: Vec<Lifted>| {
        lifted_all(args).and_then(|args| context_get(state, name.into(), args))
    };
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
    let localized = localize(state, "h".into(), "a".into(), r#"{"\u0000k":"v"}"#);
    assert_eq!(localized, Err(none()));
    let localized = localize(state, "h".into(), "a".into(), "{");
    assert_eq!(localized, Err(SdkError::Invalid("not JSON".into())));
}

/// A list of users is made in a request only, and a value of a `context`
/// call that does not decode fails before any name is looked at.
#[test]
fn a_list_of_users_needs_a_request() {
    use crate::value::Kind;
    let mut store = granted_in_init();
    let mut get = |json: &str| {
        let args = vec![(Kind::Json, 0, 0.0, json.to_string())];
        let (answer,) = context_value(store.data_mut(), "get_users".into(), args).unwrap();
        answer.err()
    };
    let none = SdkError::Failed(IN_REQUEST.into());
    assert_eq!(get(r#"{"number":5}"#), Some(none));
    let undecoded = SdkError::Invalid("a value that does not decode".into());
    assert_eq!(get("{"), Some(undecoded));
}

/// A list of users a request makes fails for an argument the host does not
/// serve, and a call whose time is spent ends where it was made.
#[test]
fn a_list_of_users_ends_with_its_reason() {
    use crate::value::Kind;
    let grants = crate::Grants {
        profiles: true,
        logins: true,
        user_queries: true,
        ..crate::Grants::default()
    };
    let (mut store, _request, _site) = live_store(grants);
    let mut get = |json: &str| {
        let args = vec![(Kind::Json, 0, 0.0, json.to_string())];
        context_value(store.data_mut(), "get_users".into(), args)
    };
    let (answer,) = get(r#"{"unserved":1}"#).unwrap();
    assert!(matches!(answer, Err(SdkError::Failed(_))), "{answer:?}");
    // A store no call began has no time left.
    assert!(get(r#"{"number":5}"#).is_err());
}

/// A comment is written in a request, from JSON.
#[test]
fn a_comment_is_written_in_a_request_from_json() {
    let mut store = in_init();
    let none = || SdkError::Failed(IN_REQUEST.into());
    assert_eq!(insert_comment(store.data_mut(), "{}"), Err(none()));
    assert_eq!(new_comment(store.data_mut(), "{}"), Err(none()));
    let (store, _request, _site) = live_store(crate::Grants::default());
    let not_json = || SdkError::Invalid("not JSON".into());
    assert_eq!(insert_comment(store.data(), "{"), Err(not_json()));
    assert_eq!(new_comment(store.data(), "{"), Err(not_json()));
}

/// Pages and term writes check their grants and arguments
/// before they ask the site, and with none to ask fail there.
#[test]
fn page_and_term_calls_check_before_the_site() {
    let engine = wasmtime::Engine::default();
    let mut grants = crate::Grants::default();
    let (ungranted, slug) = (Arc::new(crate::Grants::default()), Arc::from("ext"));
    let clock = crate::clock::machine();
    let store = State::store(&engine, (&ungranted, &slug), Phase::Init, 1 << 20, &clock);
    let page = r#"{"post_type":"page"}"#;
    let refused = insert_post(store.data(), page);
    assert_eq!(
        refused,
        Err(SdkError::Denied(
            "post type page is not in the manifest's [capabilities] core_posts".into()
        ))
    );
    grants.core_posts = ["page".to_string()].into();
    let grants = Arc::new(grants);
    let mut store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let state = store.data_mut();
    state.lifecycle = Some(Lifecycle::Activate);
    let none = || SdkError::Failed(IN_REQUEST.into());
    let not_json = || SdkError::Invalid("not JSON".into());
    assert_eq!(insert_post(state, page).unwrap_err(), none());
    assert_eq!(update_post(state, "{").unwrap_err(), not_json());
    let term = ("t".to_string(), "A".to_string(), "{".to_string());
    assert_eq!(insert_term(state, term).unwrap_err(), not_json());
    assert_eq!(
        update_term(state, ("t".into(), 1, "{".into())).unwrap_err(),
        not_json()
    );
    assert_eq!(delete_term(state, ("t".into(), 1)).unwrap_err(), none());
    let set = (1, "1".to_string(), "t".to_string(), false);
    assert_eq!(set_object_terms(state, set).unwrap_err(), none());
}

/// The signed in user's own address marks the answer as theirs, which no
/// shared cache keeps; a visitor has none, and without the grant none is told.
#[test]
fn a_person_s_own_address_is_kept_from_shared_caches() {
    for (own_email, user, personal) in [
        (true, 7, true),
        (true, 0, false),
        (false, 7, false),
        (false, 0, false),
    ] {
        let grants = crate::Grants {
            own_email,
            ..crate::Grants::default()
        };
        let site = crate::tests::TestSite::new();
        site.set_user(user);
        let (store, request, _) = live_over(grants, site);
        let asked = || context_get(store.data(), "wp_get_current_user".into(), Vec::new());
        assert!(asked().is_ok(), "{:?}", asked());
        assert_eq!(request.sending().personal, personal, "{own_email} {user}");
        drop(request);
        let ended = SdkError::Failed("the request ended".into());
        assert_eq!(asked(), Err(ended));
    }
}

/// A user the site does not show has no meta to tell, whatever is stored.
#[test]
fn a_hidden_user_s_meta_is_told_as_none() {
    let grants = crate::Grants {
        user_meta: strings(["x"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(grants);
    for user in [1, 2] {
        let stored = Value::String(b"kept".to_vec());
        site.add_meta(ObjectKind::User, user, "x", stored, false)
            .unwrap();
    }
    let told = |user: u64| get_meta(store.data(), (ObjectKind::User, user, "x".into()));
    assert_eq!(told(1).unwrap().len(), 1);
    assert_eq!(told(2).unwrap().len(), 0);
}

/// A post is written in an action as the grants allow, and in a request of
/// a kind only where `[capabilities] post_writes` names it.
#[test]
fn a_request_writes_posts_where_its_grant_names() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let grants = crate::Grants {
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(grants);
    let state = store.data();
    // An action takes no grant.
    assert_eq!(served(state, site.as_ref()), Ok(()));
    let kind = |name: &str| {
        site.update_option("ext_serving", text(name), None).unwrap();
        served(state, site.as_ref())
    };
    assert_eq!(kind("rest"), Ok(()));
    for name in ["page", "admin"] {
        let why = format!(
            "posts are not written in a {name} request: not in the manifest's [capabilities] post_writes"
        );
        assert_eq!(kind(name), Err(SdkError::Denied(why)));
    }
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
        InitRead::Option("o".to_string(), None),
        InitRead::Option("o".to_string(), Some(Value::Int(7))),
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
        image_sizes: names(&["img"]),
        widgets: names(&["w"]),
        post_statuses: names(&["s"]),
        database: crate::Tables {
            own: names(&["log"]),
            ..crate::Tables::default()
        },
        ..crate::Grants::default()
    }
}

/// A constant the manifest names but the site withheld reads as not
/// defined; one the manifest does not name is denied.
#[test]
fn a_withheld_constant_reads_as_not_defined() {
    let declared = crate::Grants {
        constants: ["EXT_LIMIT".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(crate::Grants::default(), declared);
    let state = store.data_mut();
    assert_eq!(constant(state, "EXT_LIMIT"), Ok(None));
    assert_eq!(
        constant(state, "OTHER"),
        Err(SdkError::Denied(
            "constant OTHER is not in the manifest's [constants] read".into()
        ))
    );
}

/// A plugin of SDK 0.8 adds its callback to a hook made sensitive since:
/// `init` goes on, and the callback is taken once the hook is approved.
#[test]
fn a_callback_on_a_hook_made_sensitive_waits() {
    let text = "[extension]\nkind = 'plugin'\nid = 'ext'\nversion = '1'\nsdk = '0.8'\n\
        replaces = 'ext/ext.php'\nlicense = 'MIT'\nname = 'Ext'\n\
        [hooks]\nactions = ['wp_head', 'login_head']\n";
    let manifest = crate::Manifest::parse(text.as_bytes()).unwrap();
    let hook = |name: &str| (name.to_string(), HookKind::Action, 1, 10, 1);
    let added = |approved: &[&str]| {
        let approved = approved.iter().map(|item| (*item).to_string()).collect();
        let (grants, _) = crate::items::granted(&manifest, &approved).unwrap();
        let mut store = withheld_in_init(grants, manifest.grants.clone());
        let state = store.data_mut();
        assert_eq!(add(state, hook("login_head")), Ok(()));
        assert_eq!(add(state, hook("wp_head")), Ok(()));
        let hooks = state.registered.hooks.iter();
        hooks.map(|hook| hook.hook.clone()).collect::<Vec<_>>()
    };
    assert_eq!(added(&["hooks"]), ["wp_head"]);
    assert_eq!(
        added(&["hooks", "hooks.sensitive:login_head"]),
        ["login_head", "wp_head"]
    );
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
        allow_batch: false,
        schema: String::new(),
        replace: false,
    };
    assert_eq!(register_route(state, route("ns/v1")), Ok(()));
    assert_eq!(add_shortcode(state, ("s".into(), 1)), Ok(()));
    assert_eq!(register_post_type(state, ("t".into(), "{}".into())), Ok(()));
    assert_eq!(
        register_post_status(state, ("s".into(), "{}".into())),
        Ok(())
    );
    assert!(state.registered.post_statuses.is_empty());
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
    let crop = || (crate::value::Kind::Boolean, 1, 0.0, String::new());
    assert_eq!(add_image_size(state, ("img".into(), 1, 1, crop())), Ok(()));
    assert_eq!(register_widget_form(state, ("w".into(), 1, 2)), Ok(()));
    let registered = &state.registered;
    assert!(registered.image_sizes.is_empty() && registered.widgets.is_empty());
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
    assert_eq!(
        add_image_size(state, ("big".into(), 1, 1, crop())),
        denied("image size big is not in the manifest")
    );
    assert_eq!(
        register_widget_form(state, ("q".into(), 1, 2)),
        denied("widget q is not in the manifest")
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

/// An extension registers at most 16 post statuses, each with the
/// arguments `register_post_status()` takes that the host serves; a name
/// registered again keeps its place.
#[test]
fn post_statuses_are_bounded_and_checked() {
    let names: Vec<String> = (0..17).map(|n| format!("s{n}")).collect();
    let mut store = granting(&names);
    let state = store.data_mut();
    let status = |state: &mut State, name: &str, args: &str| {
        register_post_status(state, (name.into(), args.into()))
    };
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(status(state, "s0", "{"), invalid("not JSON"));
    assert_eq!(
        status(state, "s0", "1"),
        invalid("the arguments are an object")
    );
    assert_eq!(
        status(state, "s0", r#"{"nope":1}"#),
        invalid("nope is not served")
    );
    let long = format!(r#"{{"label":"{}"}}"#, "x".repeat(201));
    for (args, key) in [
        (r#"{"label":1}"#, "label"),
        (&long, "label"),
        (r#"{"label_count":["a"]}"#, "label_count"),
        (r#"{"label_count":["a",1]}"#, "label_count"),
        (r#"{"label_count":"a"}"#, "label_count"),
        (r#"{"public":"yes"}"#, "public"),
        (r#"{"exclude_from_search":1}"#, "exclude_from_search"),
        (
            r#"{"show_in_admin_all_list":null}"#,
            "show_in_admin_all_list",
        ),
        (
            r#"{"show_in_admin_status_list":[]}"#,
            "show_in_admin_status_list",
        ),
    ] {
        let why = format!("{key} is of another type");
        assert_eq!(status(state, "s0", args), invalid(&why), "{args}");
    }
    let given = r#"{"label":"Held","label_count":["Held (%s)","Held (%s)"],"public":false,"exclude_from_search":true,"show_in_admin_all_list":false,"show_in_admin_status_list":false}"#;
    assert_eq!(status(state, "s0", given), Ok(()));
    for name in &names[1..16] {
        assert_eq!(status(state, name, "{}"), Ok(()));
    }
    let many = invalid("an extension registers at most 16 post statuses");
    assert_eq!(status(state, "s16", "{}"), many);
    assert_eq!(status(state, "s3", r#"{"label":"Three"}"#), Ok(()));
    let registered = &state.registered.post_statuses;
    assert_eq!(registered.len(), 16);
    assert_eq!(registered[3].0, "s3");
    assert_eq!(
        json_encode(&registered[3].1),
        Some(br#"{"label":"Three"}"#.to_vec())
    );
    let denied = Err(SdkError::Denied(
        "post status other is not in the manifest".into(),
    ));
    assert_eq!(status(state, "other", "{}"), denied);
    // Past init, a status that passed every check is refused.
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    state.phase = Phase::Live {
        site,
        shared: std::sync::Weak::new(),
        me: 0,
    };
    assert_eq!(
        status(state, "s0", "{}"),
        Err(SdkError::Denied(IN_INIT.into()))
    );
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
    // A source it does not declare it copies from is not denied outright: its
    // capabilities are checked one by one, which asks the site.
    assert_eq!(add_role_from(state, from("editor")), none());
    assert_eq!(sync_role(state, ("r".into(), "editor".into())), none());
    // An undeclared capability of a granted role is denied.
    assert_eq!(
        add_role(state, ("r".into(), "R".into(), unknown)),
        denied(
            "capability ext_z is not its own in [roles] capabilities, or one it may give role r"
        )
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
        Err(SdkError::Denied(
            "[database] alter is not in the manifest, or not approved".into()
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

/// The uploads calls check their grant, then their arguments, before they
/// reach the site, which `init` has none of.
#[test]
fn uploads_are_checked_before_the_site() {
    let engine = wasmtime::Engine::default();
    let grants = crate::Grants {
        upload_files: ["a.png".to_string()].into(),
        upload_folders: ["logs".to_string()].into(),
        serve_folders: ["downloads".to_string()].into(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut store = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let package = tempfile::tempdir().unwrap();
    std::fs::create_dir(package.path().join("public")).unwrap();
    std::fs::write(package.path().join("public/x.png"), b"x").unwrap();
    store.data_mut().folder = package.path().into();
    let state = store.data();
    fn none<T>() -> Result<T, SdkError> {
        Err(SdkError::Failed(IN_REQUEST.into()))
    }
    fn denied<T>(path: &str) -> Result<T, SdkError> {
        let why = format!("{path} is not a file the manifest's [uploads] grants");
        Err(SdkError::Denied(why))
    }
    assert_eq!(copy_file(state, "x.png", "b.png"), denied("b.png"));
    let missing = Err(SdkError::Invalid(
        "y.png is not a file of the package".into(),
    ));
    assert_eq!(copy_file(state, "y.png", "a.png"), missing);
    assert_eq!(copy_file(state, "x.png", "a.png"), none());
    assert_eq!(copy_file(state, "x.png", "logs/c.png"), none());
    assert_eq!(
        copy_file(state, "x.png", "logs/d/c.png"),
        denied("logs/d/c.png")
    );
    assert_eq!(insert_attachment(state, "{}", "b.png"), denied("b.png"));
    fn invalid<T>(why: &str) -> Result<T, SdkError> {
        Err(SdkError::Invalid(why.into()))
    }
    assert_eq!(insert_attachment(state, "{", "a.png"), invalid("not JSON"));
    assert_eq!(
        insert_attachment(state, "1", "a.png"),
        invalid("$attachment is an object")
    );
    let id = r#"{"ID":3}"#;
    assert_eq!(
        insert_attachment(state, id, "a.png"),
        invalid("ID is not served")
    );
    let nested = r#"{"guid":[1]}"#;
    let not_text = invalid("guid is a string or a number");
    assert_eq!(insert_attachment(state, nested, "a.png"), not_text);
    let fields = r#"{"guid":"g","post_mime_type":"image/png","post_title":"t","post_content":"","post_excerpt":"","post_status":"inherit"}"#;
    assert_eq!(insert_attachment(state, fields, "a.png"), none());
    assert_eq!(generate_metadata(state, 1, "b.png"), denied("b.png"));
    assert_eq!(generate_metadata(state, 1, "a.png"), none());
    let folder = Err(SdkError::Denied(
        "x is not a folder the manifest's [uploads] grants".into(),
    ));
    assert_eq!(protect_folder(state, "x", "deny from all"), folder);
    let htaccess = invalid(".htaccess is deny from all or Options -Indexes");
    assert_eq!(protect_folder(state, "logs", "Allow from all"), htaccess);
    assert_eq!(protect_folder(state, "logs", "deny from all"), none());
    assert_eq!(protect_folder(state, "logs", "Options -Indexes"), none());
    let bounded = |path: String| serve(state, (path, "a.pdf".into(), None, false));
    let longest = format!("downloads/{}", "a".repeat(MAX_PATH - "downloads/".len()));
    let deepest = format!("downloads{}", "/a".repeat(MAX_PATH_STEPS - 1));
    let too_long = format!("downloads/{}", "a".repeat(MAX_PATH));
    let too_deep = format!("downloads/{}a", "a/".repeat(MAX_PATH_STEPS));
    let bounds = invalid("a path of at most 4096 bytes and 64 steps");
    assert_eq!(bounded(longest), none());
    assert_eq!(bounded(deepest), none());
    assert_eq!(bounded(too_long), bounds);
    assert_eq!(bounded(too_deep), bounds);
    assert_eq!(bounded("downloads/a.pdf".into()), none());
}

/// A request's files are kept for the users or visitors the manifest names,
/// in a folder it grants, and what the site answers crosses as it is: PHP's
/// error as the inner error, a refusal as `denied`, a failure as `failed`.
#[test]
fn a_requests_files_are_kept_as_the_manifest_and_site_say() {
    let engine = wasmtime::Engine::default();
    let clock = crate::clock::machine();
    let slug: Arc<str> = Arc::from("ext");
    let grants = |handle: &[&str]| crate::Grants {
        upload_handle: handle.iter().map(|who| who.to_string()).collect(),
        upload_folders: ["logs".to_string()].into(),
        ..crate::Grants::default()
    };
    let none_granted = Arc::new(grants(&[]));
    let mut store = State::store(
        &engine,
        (&none_granted, &slug),
        Phase::Init,
        1 << 20,
        &clock,
    );
    let state = store.data_mut();
    let handle = "files of a request are not kept: not in the manifest's [uploads] handle";
    assert_eq!(
        handle_upload(state, "ok".into(), ""),
        Err(SdkError::Denied(handle.into()))
    );
    assert_eq!(
        media_handle_upload(state, "ok".into(), 0),
        Err(SdkError::Denied(handle.into()))
    );
    state.grants = Arc::new(grants(&["visitors"]));
    let outside = "x is not a folder the manifest's [uploads] grants";
    assert_eq!(
        handle_upload(state, "ok".into(), "x"),
        Err(SdkError::Denied(outside.into()))
    );
    // Granted, but in `init`, which has no request.
    let none = || SdkError::Failed(IN_REQUEST.into());
    assert_eq!(handle_upload(state, "ok".into(), "logs"), Err(none()));
    assert_eq!(
        add_policy_content(state, ("A".into(), "a".into())),
        Err(none())
    );
    assert_eq!(media_handle_upload(state, "ok".into(), 0), Err(none()));
    assert_eq!(kept_list(state, "logs"), Err(none()));
    assert_eq!(kept_read(state, ("logs/a.csv".into(), 0, 1)), Err(none()));
    let append = ("logs/a.csv".to_string(), vec![1], false);
    assert_eq!(kept_append(state, append), Err(none()));
    let (store, _request, _site) = live_store(grants(&["visitors"]));
    let state = store.data();
    let json = r#"{"file":"logs\/ok","url":"http:\/\/x.test\/logs\/ok","type":"text\/plain"}"#;
    assert_eq!(
        handle_upload(state, "ok".into(), "logs"),
        Ok(Ok(json.into()))
    );
    let error = "Sorry, you are not allowed to upload this file type.";
    assert_eq!(
        handle_upload(state, "refused".into(), "logs"),
        Ok(Err(error.into()))
    );
    assert_eq!(
        handle_upload(state, "denied".into(), "logs"),
        Err(SdkError::Denied("no".into()))
    );
    let fault = || SdkError::Failed("the database went away".into());
    assert_eq!(handle_upload(state, "failed".into(), ""), Err(fault()));
    assert_eq!(media_handle_upload(state, "ok".into(), 4), Ok(Ok(9)));
    assert_eq!(
        media_handle_upload(state, "refused".into(), 0),
        Ok(Err("File is empty.".into()))
    );
    assert_eq!(
        media_handle_upload(state, "denied".into(), 0),
        Err(SdkError::Denied("no".into()))
    );
    assert_eq!(media_handle_upload(state, "failed".into(), 0), Err(fault()));
}

/// A file being uploaded is read where the manifest asks, while its filter
/// runs, 1 MiB a call and 64 MiB of a request.
#[test]
fn a_handled_file_is_read_within_its_bounds() {
    let grants = |contents: bool| crate::Grants {
        upload_contents: contents,
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(grants(false));
    let flag = "reading the files people upload is not in the manifest's [uploads] contents";
    let refused = read_handled(store.data(), (0, 1));
    assert_eq!(refused, Err(SdkError::Denied(flag.into())));
    let site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants(true), site.clone());
    let state = store.data();
    let outside = read_handled(state, (0, 1));
    assert!(matches!(outside, Err(SdkError::Denied(why)) if why.contains("callback of")));
    site.set_option("ext_handled", "67108865");
    assert_eq!(
        read_handled(state, (0, (1 << 20) + 1)),
        Err(SdkError::Invalid("a read is at most 1 MiB".into()))
    );
    assert_eq!(read_handled(state, (67_108_862, 9)).unwrap().len(), 3);
    assert_eq!(read_handled(state, (70_000_000, 9)), Ok(Vec::new()));
    assert_eq!(
        read_handled(state, (0, (1 << 20) - 3)).unwrap().len(),
        (1 << 20) - 3
    );
    for _ in 1..64 {
        assert_eq!(read_handled(state, (0, 1 << 20)).unwrap().len(), 1 << 20);
    }
    let over = "a request reads at most 64 MiB of files being uploaded";
    assert_eq!(
        read_handled(state, (0, 1)),
        Err(SdkError::Invalid(over.into()))
    );
    assert_eq!(read_handled(state, (70_000_000, 1)), Ok(Vec::new()));
}

/// A sideload is for the folders and the flag the manifest names, a name of
/// 1 to 255 bytes, and at most the bytes a request writes; what the site
/// answers crosses as it is.
#[test]
fn bytes_are_sideloaded_as_the_manifest_and_site_say() {
    let engine = wasmtime::Engine::default();
    let clock = crate::clock::machine();
    let slug: Arc<str> = Arc::from("ext");
    let grants = |sideload: bool| crate::Grants {
        upload_sideload: sideload,
        upload_folders: ["logs".to_string()].into(),
        ..crate::Grants::default()
    };
    let none_granted = Arc::new(grants(false));
    let mut store = State::store(
        &engine,
        (&none_granted, &slug),
        Phase::Init,
        1 << 20,
        &clock,
    );
    let state = store.data_mut();
    let args =
        |folder: &str, name: &str, len: usize| (folder.to_string(), name.to_string(), vec![1; len]);
    let flag = "writing files from bytes is not in the manifest's [uploads] sideload";
    assert_eq!(
        sideload(state, args("logs", "a.txt", 1)),
        Err(SdkError::Denied(flag.into()))
    );
    state.grants = Arc::new(grants(true));
    let named = "a sideload names one of the manifest's [uploads] folders";
    assert_eq!(
        sideload(state, args("", "a.txt", 1)),
        Err(SdkError::Denied(named.into()))
    );
    let outside = "x is not a folder the manifest's [uploads] grants";
    assert_eq!(
        sideload(state, args("x", "a.txt", 1)),
        Err(SdkError::Denied(outside.into()))
    );
    let name = || SdkError::Invalid("a file name is 1 to 255 bytes".into());
    assert_eq!(sideload(state, args("logs", "", 1)), Err(name()));
    let long = "a".repeat(MAX_SIDELOAD_NAME + 1);
    assert_eq!(sideload(state, args("logs", &long, 1)), Err(name()));
    // Granted, but in `init`, which has no request.
    assert_eq!(
        sideload(state, args("logs", "a.txt", 1)),
        Err(SdkError::Failed(IN_REQUEST.into()))
    );
    let (store, _request, _site) = live_store(grants(true));
    let state = store.data();
    let json =
        r#"{"file":"logs\/a.txt","url":"http:\/\/x.test\/logs\/a.txt","type":"text\/plain"}"#;
    assert_eq!(
        sideload(state, args("logs", "a.txt", 3)),
        Ok(Ok(json.into()))
    );
    let longest = "a".repeat(MAX_SIDELOAD_NAME);
    assert!(sideload(state, args("logs", &longest, 1)).is_ok());
    assert_eq!(
        sideload(state, args("logs", "refused", 1)),
        Ok(Err("File is empty.".into()))
    );
    assert_eq!(
        sideload(state, args("logs", "denied", 1)),
        Err(SdkError::Denied("no".into()))
    );
    let fault = SdkError::Failed("the database went away".into());
    assert_eq!(sideload(state, args("logs", "failed", 1)), Err(fault));
    // In a request, the person acting may upload files or the extension keeps
    // what visitors send; refused, nothing counts and nothing is written.
    let handling = |who: &[&str]| crate::Grants {
        upload_handle: strings_of(who),
        ..grants(true)
    };
    for (who, cap, kept) in [
        (&[][..], None, false),
        (&["users"], None, false),
        (&["visitors"], None, true),
        (&[], Some("upload_files"), true),
    ] {
        let test_site = crate::tests::TestSite::new();
        test_site.set_option("ext_serving", "page");
        test_site.set_caps(cap.as_slice());
        let (store, _request, _site) = live_over(handling(who), test_site.clone());
        let answer = sideload(store.data(), args("logs", "a.txt", 1));
        let refused = Err(SdkError::Denied(NO_UPLOADS.into()));
        assert_eq!(answer == refused, !kept, "{who:?} {cap:?}: {answer:?}");
        assert_eq!(answer.is_ok(), kept, "{who:?} {cap:?}");
        assert_eq!(test_site.logged().is_empty(), !kept, "{who:?} {cap:?}");
    }
    // A request writes 16 MiB at most to its files: seven bytes were.
    let bytes = (16 << 20) - 7;
    assert!(sideload(state, args("logs", "big.txt", bytes)).is_ok());
    let past = SdkError::Invalid("a request writes at most 16 MiB to kept files".into());
    assert_eq!(sideload(state, args("logs", "more.txt", 1)), Err(past));
}

/// `put-file` and `delete-file` are for a type and a folder of the manifest's
/// only, at most 4 MiB a file and 16 MiB a request; what the site answers
/// crosses as it is.
#[test]
fn public_files_are_written_as_the_manifest_and_site_say() {
    let engine = wasmtime::Engine::default();
    let clock = crate::clock::machine();
    let slug: Arc<str> = Arc::from("ext");
    let grants = |kinds: &[&str]| crate::Grants {
        upload_write: kinds.iter().map(|kind| kind.to_string()).collect(),
        upload_folders: ["assets".to_string()].into(),
        ..crate::Grants::default()
    };
    let none_granted = Arc::new(grants(&[]));
    let mut store = State::store(
        &engine,
        (&none_granted, &slug),
        Phase::Init,
        1 << 20,
        &clock,
    );
    let state = store.data_mut();
    let put = |path: &str, len: usize| (path.to_string(), vec![1; len]);
    let kind = "css files are not in the manifest's [uploads] write";
    assert_eq!(
        put_file(state, put("assets/a.css", 1)),
        Err(SdkError::Denied(kind.into()))
    );
    assert_eq!(
        delete_file(state, "assets/a.css"),
        Err(SdkError::Denied(kind.into()))
    );
    state.grants = Arc::new(grants(&["css"]));
    let never = "html is not one of css, js, json, txt, csv, map";
    for path in [
        "assets/a.html",
        "assets/a.svg",
        "assets/a.php",
        "assets/a",
        "assets/css",
    ] {
        assert!(
            matches!(put_file(state, put(path, 1)), Err(SdkError::Denied(_))),
            "{path} {never}"
        );
    }
    let outside = "other/a.css is not a file of a folder the manifest's [uploads] folders names";
    assert_eq!(
        put_file(state, put("other/a.css", 1)),
        Err(SdkError::Denied(outside.into()))
    );
    for path in [
        "assets/.a.css",
        "assets/../a.css",
        "assets/sub/a.css",
        "a.css",
    ] {
        assert!(
            matches!(put_file(state, put(path, 1)), Err(SdkError::Denied(_))),
            "{path}"
        );
    }
    let js = "js files are not in the manifest's [uploads] write";
    assert_eq!(
        put_file(state, put("assets/a.js", 1)),
        Err(SdkError::Denied(js.into()))
    );
    // Granted, but in `init`, which has no request.
    assert_eq!(
        put_file(state, put("assets/a.css", 1)),
        Err(SdkError::Failed(IN_REQUEST.into()))
    );
    assert_eq!(
        delete_file(state, "assets/a.css"),
        Err(SdkError::Failed(IN_REQUEST.into()))
    );
    let site = crate::tests::TestSite::new();
    let (store, _request, _) = live_over(grants(&["css", "map"]), site.clone());
    let state = store.data();
    assert_eq!(put_file(state, put("assets/a.css", 3)), Ok(true));
    assert_eq!(put_file(state, put("assets/b.min.css", 1)), Ok(true));
    assert_eq!(put_file(state, put("assets/a.js.map", 1)), Ok(true));
    assert_eq!(put_file(state, put("assets/same.css", 1)), Ok(false));
    assert_eq!(
        put_file(state, put("assets/denied.css", 1)),
        Err(SdkError::Denied("no".into()))
    );
    let fault = SdkError::Failed("the database went away".into());
    assert_eq!(put_file(state, put("assets/failed.css", 1)), Err(fault));
    let too_big = SdkError::Invalid("a file is at most 4 MiB".into());
    let big = crate::MAX_PUBLIC_FILE + 1;
    assert_eq!(put_file(state, put("assets/big.css", big)), Err(too_big));
    assert_eq!(delete_file(state, "assets/a.css"), Ok(true));
    assert_eq!(delete_file(state, "assets/gone.css"), Ok(false));
    assert_eq!(
        delete_file(state, "assets/denied.css"),
        Err(SdkError::Denied("no".into()))
    );
    let logged = site.logged();
    assert_eq!(logged[0], r#"put assets/a.css 3 ["assets"]"#);
    assert_eq!(logged[1], r#"put assets/b.min.css 1 ["assets"]"#);
    assert!(
        logged.contains(&"delete assets/a.css".to_string()),
        "{logged:?}"
    );
    // A request writes 16 MiB of files at most: the failed ones too count.
    let max = crate::MAX_PUBLIC_FILE;
    for n in 0..3 {
        assert_eq!(
            put_file(state, put(&format!("assets/m{n}.css"), max)),
            Ok(true)
        );
    }
    let past = SdkError::Invalid("a request writes at most 16 MiB to kept files".into());
    let mut refused = None;
    for n in 3..5 {
        refused = put_file(state, put(&format!("assets/m{n}.css"), max)).err();
    }
    assert_eq!(refused, Some(past));
}

/// A package's file is a plain file of its `public/` folder, no larger
/// than 16 MiB, never a path or link leading out of it.
#[test]
fn a_package_file_stays_in_its_public_folder() {
    let dir = tempfile::tempdir().unwrap();
    let public = dir.path().join("public");
    std::fs::create_dir_all(public.join("assets")).unwrap();
    std::fs::write(public.join("assets/a.png"), b"PNG").unwrap();
    std::fs::write(dir.path().join("secret.txt"), b"secret").unwrap();
    std::fs::write(public.join("big.bin"), vec![0; (MAX_COPY + 1) as usize]).unwrap();
    std::fs::write(public.join("max.bin"), vec![0; MAX_COPY as usize]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), public.join("out.txt")).unwrap();
    assert_eq!(package_file(&public, "assets/a.png"), Ok(b"PNG".to_vec()));
    assert_eq!(
        package_file(&public, "max.bin").map(|bytes| bytes.len() as u64),
        Ok(MAX_COPY)
    );
    let unread = |source: &str| {
        Err(SdkError::Invalid(format!(
            "{source} is not a file of the package"
        )))
    };
    for source in [
        "../secret.txt",
        "/etc/passwd",
        "assets",
        "missing.png",
        "a//b",
    ] {
        assert_eq!(package_file(&public, source), unread(source), "{source}");
    }
    #[cfg(unix)]
    assert_eq!(package_file(&public, "out.txt"), unread("out.txt"));
    let big = Err(SdkError::Invalid("big.bin is larger than 16 MiB".into()));
    assert_eq!(package_file(&public, "big.bin"), big);
}

/// A taxonomy's term writes are served over the extension's own post
/// types, posts and pages, counted as core counts them; its
/// `assign_terms` capability is `edit_posts` unless it names its own.
#[test]
fn taxonomies_whose_term_writes_are_ported() {
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let taxonomy = |args: Vec<(&str, Value)>| Taxonomy {
        name: "ext_cat".into(),
        object_types: vec!["ext_item".into()],
        args: Value::Array(
            args.into_iter()
                .map(|(k, v)| (Key::String(k.into()), v))
                .collect(),
        ),
    };
    let own = |hierarchical| OwnTaxonomy {
        name: "ext_cat".into(),
        hierarchical,
        object_types: vec!["ext_item".into()],
        counter: None,
        default_term: false,
    };
    let types = (&["ext_item"][..], &[][..]);
    assert_eq!(
        ported(&taxonomy(vec![]), types),
        Ok((own(false), "edit_posts".into()))
    );
    let caps = Value::Array(vec![(
        Key::String(b"assign_terms".to_vec()),
        text("ext_assign"),
    )]);
    let given = taxonomy(vec![
        ("hierarchical", Value::Bool(true)),
        ("default_term", text("")),
        ("update_count_callback", text("_update_post_term_count")),
        ("capabilities", caps),
    ]);
    assert_eq!(ported(&given, types), Ok((own(true), "ext_assign".into())));
    let empty = taxonomy(vec![("update_count_callback", text(""))]);
    assert_eq!(ported(&empty, types), Ok((own(false), "edit_posts".into())));
    let unported = |what: &str| Err(SdkError::Failed(format!("{what} is not ported")));
    let defaulted = OwnTaxonomy {
        default_term: true,
        ..own(false)
    };
    assert_eq!(
        ported(
            &taxonomy(vec![("default_term", text("Uncategorized"))]),
            types
        ),
        Ok((defaulted, "edit_posts".into()))
    );
    let counted = taxonomy(vec![("update_count_callback", text("_shop_term_recount"))]);
    assert_eq!(
        ported(&counted, types),
        unported("a count callback the extension did not add as an action")
    );
    let hook = |action| Hook {
        hook: "_shop_term_recount".into(),
        action,
        callback: 1,
        priority: 10,
        accepted_args: 2,
    };
    let own_counted = OwnTaxonomy {
        counter: Some("_shop_term_recount".into()),
        ..own(false)
    };
    let counts = (types.0, &[hook(true)][..]);
    assert_eq!(
        ported(&counted, counts),
        Ok((own_counted, "edit_posts".into()))
    );
    // A filter of that name is no action to run.
    let filtered = (types.0, &[hook(false)][..]);
    assert_eq!(
        ported(&counted, filtered),
        unported("a count callback the extension did not add as an action")
    );
    assert_eq!(
        ported(&taxonomy(vec![]), (&["ext_note"], &[])),
        unported("a taxonomy of post types that are not posts, pages or an extension's")
    );
    // Linked to core's posts and pages, alone or with an extension's type.
    let linked = |types: &[&str]| Taxonomy {
        object_types: strings_of(types).into_iter().collect(),
        ..taxonomy(vec![])
    };
    for of in [&["post"][..], &["page", "post"], &["ext_item", "post"]] {
        assert!(ported(&linked(of), types).is_ok(), "{of:?}");
    }
    for of in [&["attachment"][..], &["post", "nav_menu_item"]] {
        assert!(ported(&linked(of), types).is_err(), "{of:?}");
    }
}

/// A site that answers a term write with another kind of answer than the
/// call asks for is a failure, not a guess.
#[test]
fn a_term_answer_of_another_kind_is_a_failure() {
    let ids_given = Termed::Ids(1, 2);
    let (deleted_given, set_given) = (Termed::Deleted(true), Termed::Set(vec![3]));
    assert_eq!(ids(ids_given.clone()), Some((1, 2)));
    assert_eq!(deleted(deleted_given.clone()), Some(true));
    assert_eq!(set(set_given.clone()), Some(vec![3]));
    assert_eq!(ids(set_given.clone()), None);
    assert_eq!(deleted(ids_given.clone()), None);
    assert_eq!(set(deleted_given), None);
    assert_eq!(
        termed(set_given, ids),
        Err(SdkError::Failed("Set([3]) does not answer the call".into()))
    );
    assert_eq!(termed(ids_given, ids), Ok(Ok((1, 2))));
    assert_eq!(termed(Termed::Deleted(false), deleted), Ok(Ok(false)));
    assert_eq!(termed(Termed::Set(vec![4]), set), Ok(Ok(vec![4])));
    assert_eq!(
        termed(Termed::Ids(1, 2), deleted),
        Err(SdkError::Failed(
            "Ids(1, 2) does not answer the call".into()
        ))
    );
    assert_eq!(
        termed(Termed::Ids(1, 2), set),
        Err(SdkError::Failed(
            "Ids(1, 2) does not answer the call".into()
        ))
    );
    let error = Termed::Error("term_exists".into(), 5);
    let refused = || ("term_exists".to_string(), 5);
    assert_eq!(termed(error.clone(), deleted), Ok(Err(refused())));
    assert_eq!(termed(error.clone(), set), Ok(Err(refused())));
    assert_eq!(termed(error, ids), Ok(Err(refused())));
}

/// A taxonomy of `tax_input` the extension may not write or did not register
/// is left out; one that is not ported fails the insert.
#[test]
fn tax_input_leaves_out_what_php_leaves_out() {
    let own = || OwnTaxonomy {
        name: "ext_cat".into(),
        hierarchical: false,
        object_types: vec![],
        counter: None,
        default_term: false,
    };
    let found = (own(), "edit_posts".to_string());
    assert_eq!(left_out(Ok(found.clone())), Ok(Some(found)));
    assert_eq!(left_out(Err(SdkError::Denied("no".into()))), Ok(None));
    assert_eq!(left_out(Err(SdkError::Invalid("no".into()))), Ok(None));
    assert_eq!(
        left_out(Err(SdkError::Failed("not ported".into()))),
        Err(SdkError::Failed("not ported".into()))
    );
}

/// A store in a request over the test site, with the manifest `grants` and
/// the request that keeps its phase alive.
fn live_store(grants: crate::Grants) -> (wasmtime::Store<State>, crate::Request, Arc<dyn Site>) {
    live_over(grants, crate::tests::TestSite::new())
}

/// [`live_store`] over `site`.
fn live_over(
    grants: crate::Grants,
    site: Arc<dyn Site>,
) -> (wasmtime::Store<State>, crate::Request, Arc<dyn Site>) {
    let host = crate::Host::new().unwrap();
    let extensions = Arc::new(crate::extension::Extensions::new(Vec::new()));
    let request = crate::Request::new(&host, &extensions, site.clone());
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut store = State::store(&host.engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    store.data_mut().phase = Phase::Live {
        site: site.clone(),
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    (store, request, site)
}

fn strings<const N: usize>(names: [&str; N]) -> std::collections::BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// A `[meta] keys` grant names post meta: it writes no user's meta, which
/// takes `[users] meta`, as reading it does.
#[test]
fn a_post_meta_grant_writes_no_user_meta() {
    let text = |text: &str| (crate::value::Kind::Text, 0, 0.0, text.to_string());
    let denied = || SdkError::Denied("user meta x is not in the manifest's [users] meta".into());
    let post = crate::Grants {
        meta: strings(["x"]),
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(post);
    let state = store.data();
    let add = (ObjectKind::User, 1, "x".to_string(), text("v"), false);
    assert_eq!(add_meta(state, add), Err(denied()));
    let update = (
        ObjectKind::User,
        1,
        "x".to_string(),
        text("v"),
        Some(text("w")),
    );
    assert_eq!(update_meta(state, update), Err(denied()));
    let delete = (ObjectKind::User, 1, "x".to_string(), None);
    assert_eq!(delete_meta(state, delete), Err(denied()));
    // The same grant still writes a post's.
    let add = (ObjectKind::Post, 1, "x".to_string(), text("v"), false);
    assert_eq!(add_meta(state, add), Ok(Some(1)));

    let users = crate::Grants {
        user_meta: strings(["x"]),
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(users);
    let state = store.data();
    let add = (ObjectKind::User, 1, "x".to_string(), text("v"), false);
    assert_eq!(add_meta(state, add), Ok(Some(1)));
    let update = (
        ObjectKind::User,
        1,
        "x".to_string(),
        text("v"),
        Some(text("w")),
    );
    assert_eq!(update_meta(state, update), Ok(false));
    let delete = (ObjectKind::User, 1, "x".to_string(), None);
    assert_eq!(delete_meta(state, delete), Ok(true));
}

fn caps(role: &str, named: &[(&str, bool)]) -> (String, crate::site::Caps) {
    let caps = named.iter().map(|(cap, on)| (cap.to_string(), *on));
    (role.to_string(), caps.collect())
}

/// Why `roles.add` may not give `role` the capability `cap`.
fn not_given(cap: &str, role: &str) -> SdkError {
    SdkError::Denied(format!(
        "capability {cap} is not its own in [roles] capabilities, or one it may give role {role}"
    ))
}

/// `roles.add-from` copies a role's capabilities only where `roles.add`
/// could give each: a prefix under `[roles] capabilities` covers none of
/// WordPress's own, and one withheld copies nothing.
#[test]
fn add_from_needs_each_capability_it_copies() {
    let from = |source: &str| ("mine".to_string(), "Mine".to_string(), source.to_string());
    let bare = crate::Grants {
        roles: strings(["mine"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(bare.clone());
    let denied = || not_given("manage_options", "mine");
    assert_eq!(
        add_role_from(store.data(), from("administrator")),
        Err(denied())
    );
    assert_eq!(site.role("mine"), Ok(None));
    let prefixed = crate::Grants {
        capabilities: strings(["manage_*", "ext_*", "read"]),
        core_capabilities: strings(["edit_posts"]),
        ..bare.clone()
    };
    let (store, _request, site) = live_store(prefixed.clone());
    assert_eq!(
        add_role_from(store.data(), from("administrator")),
        Err(denied())
    );
    assert_eq!(site.role("mine"), Ok(None));
    // Its own capabilities, `read` and the core ones it names are copied.
    let base = caps(
        "base",
        &[("ext_cap", true), ("read", true), ("edit_posts", false)],
    );
    site.add_role("base", "Base", &base.1).unwrap();
    assert_eq!(add_role_from(store.data(), from("base")), Ok(true));
    assert_eq!(site.role("mine"), Ok(Some(base.1.clone())));
    // A source that is no role copies nothing.
    let none = (
        "mine".to_string(),
        "Other".to_string(),
        "nobody".to_string(),
    );
    site.remove_role("mine").unwrap();
    assert_eq!(add_role_from(store.data(), none), Ok(false));
    assert_eq!(site.role("mine"), Ok(None));
    // One of its capabilities withheld: nothing copied, no denial.
    let (mut store, _request, site) = live_store(crate::Grants {
        core_capabilities: strings([]),
        ..prefixed.clone()
    });
    store.data_mut().declared = Arc::new(prefixed);
    site.add_role("base", "Base", &base.1).unwrap();
    assert_eq!(add_role_from(store.data(), from("base")), Ok(false));
    assert_eq!(site.role("mine"), Ok(None));
}

/// A source the manifest lists under `[roles] copy_from` and the owner
/// approved is copied as stored, whatever the manifest names under
/// `[roles] capabilities`; one it lists that is refused or pending changes
/// nothing, and one it does not list keeps the per capability check.
#[test]
fn an_approved_source_is_copied_without_naming_its_capabilities() {
    let from = |source: &str| ("mine".to_string(), "Mine".to_string(), source.to_string());
    let sync = |source: &str| ("mine".to_string(), source.to_string());
    let approved = crate::Grants {
        roles: strings(["mine"]),
        copy_from: strings(["administrator"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(approved.clone());
    assert_eq!(add_role_from(store.data(), from("administrator")), Ok(true));
    let copied = caps("mine", &[("manage_options", true)]);
    assert_eq!(site.role("mine"), Ok(Some(copied.1)));
    // Brought in line with the source, a capability it differs on is taken.
    let held = caps("mine", &[("manage_options", false)]);
    let (store, _request, site) = live_store(approved.clone());
    site.add_role("mine", "Mine", &held.1).unwrap();
    assert_eq!(sync_role(store.data(), sync("administrator")), Ok(true));
    let synced = caps("mine", &[("manage_options", true)]);
    assert_eq!(site.role("mine"), Ok(Some(synced.1)));
    // Listed but not approved: nothing is copied or changed.
    let (mut store, _request, site) = live_store(crate::Grants {
        copy_from: strings([]),
        ..approved.clone()
    });
    store.data_mut().declared = Arc::new(approved.clone());
    assert_eq!(
        add_role_from(store.data(), from("administrator")),
        Ok(false)
    );
    assert_eq!(site.role("mine"), Ok(None));
    site.add_role("mine", "Mine", &held.1).unwrap();
    assert_eq!(sync_role(store.data(), sync("administrator")), Ok(false));
    assert_eq!(site.role("mine"), Ok(Some(held.1)));
    // Not listed: the capabilities copied have to be ones it may give.
    let unlisted = crate::Grants {
        copy_from: strings(["editor"]),
        ..approved
    };
    let (store, _request, site) = live_store(unlisted);
    let denied = || not_given("manage_options", "mine");
    assert_eq!(
        add_role_from(store.data(), from("administrator")),
        Err(denied())
    );
    assert_eq!(site.role("mine"), Ok(None));
    let held = caps("mine", &[("manage_options", false)]);
    site.add_role("mine", "Mine", &held.1).unwrap();
    assert_eq!(
        sync_role(store.data(), sync("administrator")),
        Err(denied())
    );
}

/// `roles.sync` needs each capability it changes to be one `roles.add`
/// may give; one the values agree on, or the roles do not share, is neither
/// checked nor taken.
#[test]
fn sync_needs_each_capability_it_changes() {
    let sync = |source: &str| ("mine".to_string(), source.to_string());
    let bare = crate::Grants {
        roles: strings(["mine"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(bare.clone());
    let mine = caps("mine", &[("manage_options", false), ("read", true)]);
    site.add_role("mine", "Mine", &mine.1).unwrap();
    let denied = || Err(not_given("manage_options", "mine"));
    assert_eq!(sync_role(store.data(), sync("administrator")), denied());
    assert_eq!(site.role("mine"), Ok(Some(mine.1.clone())));
    // A role the source agrees with, and a missing source, change nothing.
    assert_eq!(sync_role(store.data(), sync("mine")), Ok(true));
    assert_eq!(sync_role(store.data(), sync("nobody")), Ok(false));
    let named = crate::Grants {
        capabilities: strings(["ext_*", "read", "manage_*"]),
        ..bare
    };
    let (store, _request, site) = live_store(named.clone());
    let mine = caps("mine", &[("ext_cap", false), ("read", true)]);
    site.add_role("mine", "Mine", &mine.1).unwrap();
    let base = caps("base", &[("ext_cap", true), ("manage_options", true)]);
    site.add_role("base", "Base", &base.1).unwrap();
    assert_eq!(sync_role(store.data(), sync("base")), Ok(true));
    let mut synced = site.role("mine").unwrap().unwrap();
    synced.sort();
    let want = caps("mine", &[("ext_cap", true), ("read", true)]);
    assert_eq!(synced, want.1);
    // A capability of WordPress's own it would change, though a prefix
    // names it.
    site.role_cap("mine", "manage_options", Some(false))
        .unwrap();
    assert_eq!(sync_role(store.data(), sync("base")), denied());
    // One withheld: nothing changes, no denial.
    let (mut store, _request, site) = live_store(crate::Grants {
        capabilities: strings(["read"]),
        ..named.clone()
    });
    store.data_mut().declared = Arc::new(named);
    site.add_role("mine", "Mine", &mine.1).unwrap();
    site.add_role("base", "Base", &base.1).unwrap();
    assert_eq!(sync_role(store.data(), sync("base")), Ok(false));
    assert_eq!(site.role("mine"), Ok(Some(mine.1)));
}

/// An options grant naming WordPress's own user meta reads and writes none
/// of it through the user options, before the site is reached.
#[test]
fn user_options_refuse_wordpress_own_user_meta() {
    let grants = crate::Grants {
        options: strings(["show_admin_bar_front", "admin_color", "locale", "mine"]),
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(grants);
    let state = store.data();
    for name in CORE_USER_META {
        let refused = || SdkError::Denied(format!("{name} is not a user option"));
        let value = (crate::value::Kind::Null, 0, 0.0, String::new());
        assert_eq!(get_user_option(state, name), Err(refused()));
        let update = (name.to_string(), value, false);
        assert_eq!(update_user_option(state, update), Err(refused()));
    }
    assert_eq!(get_user_option(state, "mine"), Ok(None));
}

/// Neither a user option nor a user's meta reaches WordPress's own by
/// another spelling, which the database would take for the same row.
#[test]
fn other_spellings_of_wordpress_own_user_meta_are_refused() {
    let text = || (crate::value::Kind::Text, 0, 0.0, "x".to_string());
    let names = [
        "Capabilities",
        "User_Level",
        "capabilitie\\s",
        "User_Pass",
        "LOCALE",
    ];
    let grants = crate::Grants {
        options: strings(names),
        user_meta: strings(["W*", "l*", "L*"]),
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(grants);
    let state = store.data();
    for name in names {
        let refused = || SdkError::Denied(format!("{name} is not a user option"));
        assert_eq!(get_user_option(state, name), Err(refused()));
        let update = (name.to_string(), text(), false);
        assert_eq!(update_user_option(state, update), Err(refused()));
    }
    let update = |key: &str| {
        let write = (ObjectKind::User, 1, key.to_string(), text(), None);
        update_meta(state, write)
    };
    for key in ["Wp_Note", "LOCALE"] {
        let own = SdkError::Denied(format!("{key} is WordPress's own user meta"));
        assert_eq!(update(key), Err(own));
    }
    assert!(update("W").is_ok());
    assert!(update("locale_note").is_ok());
}

/// A site that fails to read a role stops the copy and the sync before
/// anything is written.
#[test]
fn role_reads_that_fail_stop_the_calls() {
    let grants = crate::Grants {
        roles: strings(["mine", "ext_fail"]),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(grants);
    let state = store.data();
    let failed = || SdkError::Failed("the database went away".into());
    let copy = (
        "mine".to_string(),
        "Mine".to_string(),
        "ext_fail".to_string(),
    );
    assert_eq!(add_role_from(state, copy), Err(failed()));
    assert_eq!(site.role("mine"), Ok(None));
    site.add_role("mine", "Mine", &[]).unwrap();
    let from = ("mine".to_string(), "ext_fail".to_string());
    assert_eq!(sync_role(state, from), Err(failed()));
    let role = ("ext_fail".to_string(), "mine".to_string());
    assert_eq!(sync_role(state, role), Err(failed()));
}

/// A plugin adds the image sizes its manifest names, at most 32, each side
/// at most 4096, and only in `init`.
#[test]
fn image_sizes_are_granted_and_bounded() {
    let engine = wasmtime::Engine::default();
    let names = (0..40)
        .map(|n| format!("s{n}"))
        .chain(["ok".into(), "huge".into()]);
    let grants = Arc::new(crate::Grants {
        image_sizes: names.collect(),
        ..crate::Grants::default()
    });
    let mut store = State::store(
        &engine,
        (&grants, &Arc::from("ext")),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    );
    let state = store.data_mut();
    let crop = || (crate::value::Kind::Boolean, 1, 0.0, String::new());
    let size = |name: &str, side: u32| (name.to_string(), side, side, crop());
    let denied = add_image_size(state, size("other", 1));
    assert!(matches!(denied, Err(SdkError::Denied(_))), "{denied:?}");
    let bad = (crate::value::Kind::Json, 0, 0.0, "{".to_string());
    let undecoded = add_image_size(state, ("ok".into(), 1, 1, bad));
    assert!(
        matches!(undecoded, Err(SdkError::Invalid(_))),
        "{undecoded:?}"
    );
    let huge = add_image_size(state, size("huge", 100_000));
    assert_eq!(
        huge,
        Err(SdkError::Invalid(
            "an image size's width and height are at most 99999".into()
        ))
    );
    assert_eq!(add_image_size(state, size("ok", 99_999)), Ok(()));
    for n in 1..32 {
        assert_eq!(
            add_image_size(state, size(&format!("s{n}"), 1)),
            Ok(()),
            "{n}"
        );
    }
    let full = add_image_size(state, size("s33", 1));
    assert_eq!(
        full,
        Err(SdkError::Invalid(
            "a site adds at most 32 image sizes".into()
        ))
    );
    assert_eq!(add_image_size(state, size("s1", 2)), Ok(()));
    assert_eq!(state.registered.image_sizes.len(), 32);
}

/// A taxonomy's name is as `sanitize_key()` leaves it and is no core name in
/// any case; a post type's is `sanitize_key()`'d first, so only a core name
/// it leaves is refused.
#[test]
fn registered_names_are_lower_case_and_no_core_name() {
    let kinds = ["Post", "PAGE", "wp_block", "WP_Template"];
    let taxonomies = [
        "ext_Item", "a b", "ext.item", "Category", "POST_TAG", "category", "nav_menu", "wp_theme",
    ];
    let mut granted: Vec<String> = kinds.map(String::from).into();
    granted.extend(["post", "page", "ext_item", "ab", "extitem"].map(String::from));
    granted.extend(["wp_block", "wp_template"].map(String::from));
    granted.extend(taxonomies.map(String::from));
    let mut store = granting(&granted);
    let state = store.data_mut();
    for name in kinds {
        let kind = register_post_type(state, (name.into(), "{}".into()));
        assert!(matches!(kind, Err(SdkError::Invalid(_))), "{name}");
    }
    for name in taxonomies {
        let tax = register_taxonomy(state, (name.into(), Vec::new(), "{}".into()));
        assert!(matches!(tax, Err(SdkError::Invalid(_))), "{name}");
    }
    assert!(state.registered.post_types.is_empty());
    assert!(state.registered.taxonomies.is_empty());
}

/// A template's arguments: titled `title`, or not at all.
fn sized_template_args(title: Option<&str>, content: usize) -> TemplateArgs {
    TemplateArgs {
        title: title.map(Into::into),
        description: Some("About".into()),
        content: vec![b'x'; content],
        post_types: vec!["page".into()],
    }
}

/// A plugin registers the block templates its manifest names, under its
/// own namespace or the folder of the plugin it stands in for, with
/// PHP's checks of a name, at most 64 of at most 256 KiB, in `init` only;
/// it unregisters its own.
#[test]
fn block_templates_are_granted_and_bounded() {
    let engine = wasmtime::Engine::default();
    let slugs = (0..70).map(|n| format!("t{n}"));
    let grants = Arc::new(crate::Grants {
        block_templates: slugs.chain(["single-product".into()]).collect(),
        plugin_file: Some("shop/shop.php".into()),
        ..crate::Grants::default()
    });
    let mut store = State::store(
        &engine,
        (&grants, &Arc::from("ext")),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    );
    let state = store.data_mut();
    let register = |state: &mut State, name: &str, args| {
        register_block_template(state, (name.to_string(), args))
    };
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(
        register(state, "Ext//t0", sized_template_args(None, 1)),
        invalid("Template names must not contain uppercase characters.")
    );
    assert_eq!(
        register(state, "t0", sized_template_args(None, 1)),
        invalid(
            "Template names must contain a namespace prefix. Example: my-plugin//my-custom-template"
        )
    );
    assert_eq!(
        register(state, "other//t0", sized_template_args(None, 1)),
        Err(SdkError::Denied(
            "other is not the extension's own namespace".into()
        ))
    );
    assert_eq!(
        register(state, "ext//single", sized_template_args(None, 1)),
        Err(SdkError::Denied(
            "block template single is not in the manifest".into()
        ))
    );
    assert_eq!(
        register(state, "ext//single-product", sized_template_args(None, 2)),
        Ok(())
    );
    assert_eq!(
        register(
            state,
            "shop//single-product",
            sized_template_args(Some("Shop"), 2)
        ),
        Ok(())
    );
    assert_eq!(
        register(state, "ext//single-product", sized_template_args(None, 2)),
        invalid("The template is already registered.")
    );
    assert_eq!(
        register(state, "ext//t0", sized_template_args(None, 256 * 1024)),
        invalid("a block template or template part is at most 256 KiB")
    );
    let registered = &state.registered.block_templates;
    assert_eq!(registered[0].title, b"ext//single-product");
    assert_eq!(registered[0].description, b"About");
    assert_eq!(registered[0].content, b"xx");
    assert_eq!(registered[0].post_types, ["page"]);
    assert_eq!(registered[1].plugin, "shop");
    assert_eq!(registered[1].title, b"Shop");
    for n in 0..62 {
        let name = format!("ext//t{n}");
        assert_eq!(
            register(state, &name, sized_template_args(None, 1)),
            Ok(()),
            "{n}"
        );
    }
    assert_eq!(
        register(state, "ext//t62", sized_template_args(None, 1)),
        invalid("an extension registers at most 64 block templates and 64 template parts")
    );
    assert_eq!(unregister_block_template(state, "ext//t0"), Ok(()));
    assert_eq!(
        unregister_block_template(state, "ext//t0"),
        invalid("The template is not registered.")
    );
    assert_eq!(
        unregister_block_template(state, "else//t1"),
        Err(SdkError::Denied(
            "else is not the extension's own namespace".into()
        ))
    );
    assert_eq!(state.registered.block_templates.len(), 63);
    // Past init, neither.
    state.phase = Phase::Live {
        site: crate::tests::TestSite::new(),
        shared: std::sync::Weak::new(),
        me: 0,
    };
    let past = Err(SdkError::Denied("registered in init only".into()));
    assert_eq!(
        register(state, "ext//t62", sized_template_args(None, 1)),
        past
    );
    assert_eq!(unregister_block_template(state, "ext//t1"), past);
}

/// A template the manifest declares but the site withheld answers as
/// registered and is not; a plugin that stands in for none has only its id
/// as namespace.
#[test]
fn a_withheld_block_template_is_dropped() {
    let declared = crate::Grants {
        block_templates: ["tpl".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(crate::Grants::default(), declared);
    let state = store.data_mut();
    let args = sized_template_args(None, 1);
    assert_eq!(
        register_block_template(state, ("ext//tpl".into(), args)),
        Ok(())
    );
    assert!(state.registered.block_templates.is_empty());
    let foreign = register_block_template(
        state,
        ("ext-test//tpl".into(), sized_template_args(None, 1)),
    );
    assert!(matches!(foreign, Err(SdkError::Denied(_))), "{foreign:?}");
}

/// A part's arguments: titled `title` or not, in an area or not.
fn sized_part_args(title: Option<&str>, area: Option<&str>, content: usize) -> PartArgs {
    PartArgs {
        title: title.map(Into::into),
        description: Some("About".into()),
        area: area.map(Into::into),
        content: vec![b'x'; content],
    }
}

/// A plugin registers the template parts its manifest names, in its own
/// namespace or that of the plugin it stands in for, in a known area, each
/// once, at most 64 of at most 256 KiB, in `init` only.
#[test]
fn block_template_parts_are_granted_and_bounded() {
    let engine = wasmtime::Engine::default();
    let slugs = (0..70).map(|n| format!("p{n}"));
    let grants = Arc::new(crate::Grants {
        block_template_parts: slugs.chain(["checkout-header".into()]).collect(),
        plugin_file: Some("shop/shop.php".into()),
        ..crate::Grants::default()
    });
    let mut store = State::store(
        &engine,
        (&grants, &Arc::from("ext")),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    );
    let state = store.data_mut();
    let register = |state: &mut State, name: &str, args| {
        register_block_template_part(state, (name.to_string(), args))
    };
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(
        register(state, "Ext//p0", sized_part_args(None, None, 1)),
        invalid("Template names must not contain uppercase characters.")
    );
    assert_eq!(
        register(state, "other//p0", sized_part_args(None, None, 1)),
        Err(SdkError::Denied(
            "other is not the extension's own namespace".into()
        ))
    );
    assert_eq!(
        register(state, "ext//header", sized_part_args(None, None, 1)),
        Err(SdkError::Denied(
            "block template part header is not in the manifest".into()
        ))
    );
    assert_eq!(
        register(state, "ext//p0", sized_part_args(None, Some("sidebar"), 1)),
        invalid("a template part's area is uncategorized, header, footer or navigation-overlay")
    );
    assert_eq!(
        register(
            state,
            "ext//checkout-header",
            sized_part_args(Some("Header"), Some("header"), 2)
        ),
        Ok(())
    );
    assert_eq!(
        register(
            state,
            "shop//checkout-header",
            sized_part_args(None, None, 2)
        ),
        Ok(())
    );
    assert_eq!(
        register(
            state,
            "ext//checkout-header",
            sized_part_args(None, None, 2)
        ),
        invalid("The template is already registered.")
    );
    assert_eq!(
        register(
            state,
            "ext//p0",
            sized_part_args(None, None, 256 * 1024 + 1)
        ),
        invalid("a block template or template part is at most 256 KiB")
    );
    let parts = &state.registered.block_template_parts;
    assert_eq!(parts[0].title, b"Header");
    assert_eq!(parts[0].area, "header");
    assert_eq!(parts[0].description, b"About");
    assert_eq!(parts[0].content, b"xx");
    assert_eq!(parts[1].plugin, "shop");
    assert_eq!(parts[1].title, b"checkout-header");
    assert_eq!(parts[1].area, "uncategorized");
    for n in 0..62 {
        let name = format!("ext//p{n}");
        assert_eq!(
            register(state, &name, sized_part_args(None, None, 1)),
            Ok(()),
            "{n}"
        );
    }
    assert_eq!(
        register(state, "ext//p62", sized_part_args(None, None, 1)),
        invalid("an extension registers at most 64 block templates and 64 template parts")
    );
    // Past init, not.
    state.phase = Phase::Live {
        site: crate::tests::TestSite::new(),
        shared: std::sync::Weak::new(),
        me: 0,
    };
    assert_eq!(
        register(state, "ext//p63", sized_part_args(None, None, 1)),
        Err(SdkError::Denied("registered in init only".into()))
    );
}

/// A part the manifest declares but the site withheld answers as
/// registered and is not.
#[test]
fn a_withheld_block_template_part_is_dropped() {
    let declared = crate::Grants {
        block_template_parts: ["part".to_string()].into(),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(crate::Grants::default(), declared);
    let state = store.data_mut();
    let args = sized_part_args(None, None, 1);
    assert_eq!(
        register_block_template_part(state, ("ext//part".into(), args)),
        Ok(())
    );
    assert!(state.registered.block_template_parts.is_empty());
}

/// A read in `init` of the extension's own data is for an extension with
/// `[init] reads`, loading on a site: else it answers as every call that
/// runs in a request does, or says it loads on none.
#[test]
fn a_read_in_init_needs_its_grant_and_a_site() {
    let engine = wasmtime::Engine::default();
    let clock = crate::clock::machine();
    let store = |init_reads| {
        let grants = crate::Grants {
            transients: strings(["ext_cache", "other_cache"]),
            init_reads,
            ..crate::Grants::default()
        };
        let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
        State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock)
    };
    let read = |state: &mut State| get_transient(state, ("ext_cache".into(), false));
    let request = || SdkError::Failed(IN_REQUEST.into());
    let mut without = store(false);
    assert_eq!(read(without.data_mut()), Err(request()));
    assert_eq!(database(without.data()), Err(request()));
    let mut alone = store(true);
    let none = || SdkError::Failed("init loads on no site".into());
    assert_eq!(read(alone.data_mut()), Err(none()));
    assert_eq!(database(alone.data()), Err(none()));
    assert_eq!(alone.data().init_reads, Vec::new());
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    alone.data_mut().init_site = Some(site);
    assert_eq!(read(alone.data_mut()), Ok(None));
    assert_eq!(
        alone.data().init_reads,
        vec![InitRead::Transient("ext_cache".into(), false, None)]
    );
    for n in 0..1024 {
        alone
            .data_mut()
            .init_reads
            .push(InitRead::Option(format!("o{n}"), None));
    }
    let full = SdkError::Invalid("init reads at most 1024 options and transients".into());
    assert_eq!(
        get_transient(alone.data_mut(), ("other_cache".into(), false)),
        Err(full)
    );
}

/// A store in `init` whose manifest grants every name the cap tests use.
fn capped_in_init() -> wasmtime::Store<State> {
    let engine = wasmtime::Engine::default();
    let names = |prefix: &str| -> std::collections::BTreeSet<String> {
        (0..=MAX_HOOKS).map(|n| format!("{prefix}{n}")).collect()
    };
    let grants = crate::Grants {
        actions: ["h".to_string()].into(),
        shortcodes: names("t"),
        options: names("o"),
        meta: ["m*".to_string()].into(),
        capabilities: ["own_*".to_string()].into(),
        post_types: ["book".to_string()].into(),
        taxonomies: ["genre".to_string()].into(),
        image_sizes: ["card".to_string()].into(),
        ..crate::Grants::default()
    };
    let (grants, slug) = (Arc::new(grants), Arc::from("ext"));
    let clock = crate::clock::machine();
    State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock)
}

fn too_many(max: usize, what: &str) -> Result<(), SdkError> {
    Err(SdkError::Invalid(format!(
        "an extension registers at most {max} {what}"
    )))
}

/// Each registration list takes its cap and refuses the one past it, the
/// reason logged once for the extension.
#[test]
fn registration_lists_are_capped() {
    let mut store = capped_in_init();
    let state = store.data_mut();
    let hook = |n: usize| ("h".to_string(), HookKind::Action, n as u32, 10, 1);
    for n in 0..MAX_HOOKS {
        assert_eq!(add(state, hook(n)), Ok(()));
    }
    assert!(!state.registered.capped);
    assert_eq!(add(state, hook(0)), too_many(MAX_HOOKS, "hooks"));
    assert!(state.registered.capped);
    assert_eq!(state.registered.hooks.len(), MAX_HOOKS);
    // A setting's sanitize filter is a hook too.
    let setting =
        |n: usize, sanitize| ("g".to_string(), format!("o{n}"), "{}".to_string(), sanitize);
    assert_eq!(
        register_setting(state, setting(0, Some(1))),
        too_many(MAX_HOOKS, "hooks")
    );
    assert_eq!(register_setting(state, setting(0, None)), Ok(()));
    assert_eq!(state.registered.hooks.len(), MAX_HOOKS);

    for n in 0..MAX_SHORTCODES {
        assert_eq!(add_shortcode(state, (format!("t{n}"), 1)), Ok(()));
    }
    let past = add_shortcode(state, (format!("t{MAX_SHORTCODES}"), 1));
    assert_eq!(past, too_many(MAX_SHORTCODES, "shortcodes"));
    assert_eq!(state.registered.shortcodes.len(), MAX_SHORTCODES);

    let meta = |n: usize| {
        (
            ObjectKind::Post,
            "p".to_string(),
            format!("m{n}"),
            "{}".to_string(),
        )
    };
    for n in 0..MAX_META {
        assert_eq!(register_meta(state, meta(n)), Ok(()));
    }
    assert_eq!(
        register_meta(state, meta(0)),
        too_many(MAX_META, "meta keys")
    );
    assert_eq!(state.registered.meta.len(), MAX_META);

    for n in 1..MAX_SETTINGS {
        assert_eq!(register_setting(state, setting(n, None)), Ok(()));
    }
    assert_eq!(state.registered.settings.len(), MAX_SETTINGS);
    let past = register_setting(state, setting(MAX_SETTINGS, None));
    assert_eq!(past, too_many(MAX_SETTINGS, "settings"));
}

/// A capability mapped again, a section or a field added again take their
/// place and count once, at the cap as before it.
#[test]
fn registration_lists_at_their_caps_take_replacements() {
    let mut store = capped_in_init();
    let state = store.data_mut();
    let map = |n: usize| (format!("own_{n}"), vec!["read".to_string()]);
    for n in 0..MAX_META_CAPS {
        assert_eq!(map_meta_cap(state, map(n)), Ok(()));
    }
    assert_eq!(map_meta_cap(state, map(0)), Ok(()));
    let past = map_meta_cap(state, map(MAX_META_CAPS));
    assert_eq!(past, too_many(MAX_META_CAPS, "mapped capabilities"));
    assert_eq!(state.registered.meta_caps.len(), MAX_META_CAPS);

    let section = |n: usize| (format!("s{n}"), "T".to_string(), None, "p".to_string());
    for n in 0..MAX_SECTIONS {
        assert_eq!(add_section(state, section(n)), Ok(()));
    }
    assert_eq!(add_section(state, section(0)), Ok(()));
    let past = add_section(state, section(MAX_SECTIONS));
    assert_eq!(past, too_many(MAX_SECTIONS, "settings sections"));
    assert_eq!(state.registered.sections.len(), MAX_SECTIONS);

    let field = |n: usize| {
        (
            format!("f{n}"),
            "F".to_string(),
            1,
            "p".to_string(),
            "s".to_string(),
            "{}".to_string(),
        )
    };
    for n in 0..MAX_FIELDS {
        assert_eq!(add_field(state, field(n)), Ok(()));
    }
    assert_eq!(add_field(state, field(0)), Ok(()));
    let past = add_field(state, field(MAX_FIELDS));
    assert_eq!(past, too_many(MAX_FIELDS, "settings fields"));
    assert_eq!(state.registered.fields.len(), MAX_FIELDS);
}

/// An admin page's titles, slug and icon are at most `MAX_TEXT` bytes, and
/// an extension adds at most `MAX_PAGES` pages.
#[test]
fn admin_pages_are_capped() {
    let mut store = in_init();
    let state = store.data_mut();
    let page = |slug: &str, title: &str| AdminPage {
        parent: None,
        page_title: title.into(),
        menu_title: "P".into(),
        capability: "read".into(),
        slug: slug.into(),
        callback: 1,
        icon: String::new(),
        position: None,
    };
    let long = Err(SdkError::Invalid(format!(
        "a page's titles, slug, icon and parent is at most {MAX_TEXT} bytes"
    )));
    assert_eq!(add_page(state, page("a", &"x".repeat(MAX_TEXT + 1))), long);
    assert_eq!(add_page(state, page(&"a".repeat(MAX_TEXT + 1), "P")), long);
    let icon = AdminPage {
        icon: format!("dashicons-{}", "a".repeat(MAX_TEXT)),
        ..page("b", "P")
    };
    assert_eq!(add_page(state, icon), long);
    let menu = AdminPage {
        menu_title: "x".repeat(MAX_TEXT + 1),
        ..page("c", "P")
    };
    assert_eq!(add_page(state, menu), long);
    assert_eq!(add_page(state, page("d", &"x".repeat(MAX_TEXT))), Ok(()));
    for n in 1..MAX_PAGES {
        assert_eq!(add_page(state, page(&format!("p{n}"), "P")), Ok(()));
    }
    let past = add_page(state, page("last", "P"));
    assert_eq!(past, too_many(MAX_PAGES, "admin pages"));
    assert_eq!(state.registered.pages.len(), MAX_PAGES);
}

fn too_long(what: &str, max: usize) -> Result<(), SdkError> {
    Err(SdkError::Invalid(format!("{what} is at most {max} bytes")))
}

/// A name, a key or a JSON argument past its length is refused for that
/// call, and one at the length is taken.
#[test]
fn registration_lengths_are_capped() {
    let mut store = capped_in_init();
    let state = store.data_mut();
    let (name, over) = ("n".repeat(MAX_NAME), "n".repeat(MAX_NAME + 1));
    let args = format!("{{\"k\":\"{}\"}}", "a".repeat(MAX_ARGS));

    let hook = |hook: &str| (hook.to_string(), HookKind::Action, 1, 10, 1);
    assert_eq!(add(state, hook(&over)), too_long("a hook name", MAX_NAME));
    assert_eq!(
        add_shortcode(state, (over.clone(), 1)),
        too_long("a shortcode tag", MAX_NAME)
    );

    let meta = |key: &str, subtype: &str, args: &str| {
        (ObjectKind::Post, subtype.into(), key.into(), args.into())
    };
    let past = too_long("a meta key and its subtype", MAX_NAME);
    assert_eq!(register_meta(state, meta(&over, "p", "{}")), past);
    assert_eq!(register_meta(state, meta("m1", &over, "{}")), past);
    let past = too_long("a meta key's arguments", MAX_ARGS);
    assert_eq!(register_meta(state, meta("m1", "p", &args)), past);

    let setting =
        |group: &str, option: &str, args: &str| (group.into(), option.into(), args.into(), None);
    let past = too_long("a setting's group and option", MAX_NAME);
    assert_eq!(register_setting(state, setting(&over, "o1", "{}")), past);
    assert_eq!(register_setting(state, setting("g", &over, "{}")), past);
    let past = too_long("a setting's arguments", MAX_ARGS);
    assert_eq!(register_setting(state, setting("g", "o1", &args)), past);

    let section = |id: &str, title: &str, page: &str| (id.into(), title.into(), None, page.into());
    let past = too_long("a section's id and page", MAX_NAME);
    assert_eq!(add_section(state, section(&over, "T", "p")), past);
    assert_eq!(add_section(state, section("s", "T", &over)), past);
    let title = "t".repeat(MAX_TEXT + 1);
    let past = too_long("a section's title", MAX_TEXT);
    assert_eq!(add_section(state, section("s", &title, "p")), past);

    let field = |id: &str, title: &str, page: &str, section: &str, args: &str| {
        (
            id.into(),
            title.into(),
            1,
            page.into(),
            section.into(),
            args.into(),
        )
    };
    let past = too_long("a field's id, page and section", MAX_NAME);
    assert_eq!(add_field(state, field(&over, "F", "p", "s", "{}")), past);
    assert_eq!(add_field(state, field("f", "F", &over, "s", "{}")), past);
    assert_eq!(add_field(state, field("f", "F", "p", &over, "{}")), past);
    let past = too_long("a field's title", MAX_TEXT);
    assert_eq!(add_field(state, field("f", &title, "p", "s", "{}")), past);
    let past = too_long("a field's arguments", MAX_ARGS);
    assert_eq!(add_field(state, field("f", "F", "p", "s", &args)), past);

    let past = too_long("a capability", MAX_NAME);
    assert_eq!(
        map_meta_cap(state, (format!("own_{over}"), vec!["read".into()])),
        past
    );
    assert_eq!(
        map_meta_cap(state, ("own_a".into(), vec![over.clone()])),
        past
    );

    let past = too_long("a post type's arguments", MAX_TYPE_ARGS);
    assert_eq!(
        register_post_type(state, ("book".into(), args.clone())),
        past
    );
    let taxonomy = |types: Vec<String>, args: &str| ("genre".to_string(), types, args.to_string());
    let past = too_long("a taxonomy's arguments", MAX_TYPE_ARGS);
    assert_eq!(register_taxonomy(state, taxonomy(vec![], &args)), past);
    let types = vec!["post".to_string(); MAX_LIST + 1];
    assert_eq!(
        register_taxonomy(state, taxonomy(types, "{}")),
        too_many_entries("a taxonomy's post types")
    );

    let image = |name: &str| {
        (
            name.to_string(),
            1,
            1,
            (crate::value::Kind::Boolean, 0, 0.0, String::new()),
        )
    };
    assert_eq!(
        add_image_size(state, image(&over)),
        too_long("an image size's name", MAX_NAME)
    );
    let block = |path: &str| (path.to_string(), None);
    assert_eq!(
        register_block(state, block(&over), false),
        too_long("a block's folder", MAX_NAME)
    );

    let crop = (crate::value::Kind::Boolean, 0, 0.0, String::new());
    assert_eq!(
        theme_image_size(state, (over.clone(), 1, 1, crop)),
        too_long("a name", MAX_NAME)
    );
    assert_eq!(
        supported(state, over.clone(), Vec::new()),
        too_long("a name", MAX_NAME)
    );

    // At the length a name goes through to the checks after it.
    assert_ne!(
        add_shortcode(state, (name.clone(), 1)),
        too_long("a shortcode tag", MAX_NAME)
    );
    assert_ne!(
        register_block(state, block(&name), true),
        too_long("a block's folder", MAX_NAME)
    );
}

fn too_many_entries(what: &str) -> Result<(), SdkError> {
    Err(SdkError::Invalid(format!(
        "{what} holds at most {MAX_LIST} entries"
    )))
}

/// A block template's post types are at most [`MAX_LIST`] entries, empty
/// strings included, before the template is registered.
#[test]
fn a_block_templates_post_types_are_counted() {
    let engine = wasmtime::Engine::default();
    let grants = Arc::new(crate::Grants {
        block_templates: ["t".to_string()].into(),
        ..crate::Grants::default()
    });
    let mut store = State::store(
        &engine,
        (&grants, &Arc::from("ext")),
        Phase::Init,
        1 << 20,
        &crate::clock::machine(),
    );
    let state = store.data_mut();
    let with = |count: usize| TemplateArgs {
        post_types: vec![String::new(); count],
        ..sized_template_args(None, 1)
    };
    let past = register_block_template(state, ("ext//t".into(), with(MAX_LIST + 1)));
    assert_eq!(
        past,
        Err(SdkError::Invalid(format!(
            "a template's post types holds at most {MAX_LIST} entries"
        )))
    );
    assert!(state.registered.block_templates.is_empty());
    let edge = register_block_template(state, ("ext//t".into(), with(MAX_LIST)));
    assert_eq!(edge, Ok(()));
}

/// What an extension hands a theme call as JSON is refused by its bytes and
/// its entries before it is decoded.
#[test]
fn crossed_json_is_bounded_before_it_decodes() {
    use crate::value::Kind;

    let list = |entries: usize| {
        let items = vec!["0"; entries].join(",");
        (Kind::Json, 0, 0.0, format!("[{items}]"))
    };
    assert_eq!(crossed_within(&[&list(MAX_LIST)], "a list"), Ok(()));
    assert_eq!(
        crossed_within(&[&list(MAX_LIST + 1)], "a list"),
        too_many_entries("a list")
    );
    let ints: Vec<String> = (1..=40_000).map(|n| n.to_string()).collect();
    let flood = (Kind::Json, 0, 0.0, format!("[{}]", ints.join(",")));
    assert!(flood.3.len() < MAX_ARGS);
    assert_eq!(
        crossed_within(&[&flood], "a flood"),
        too_many_entries("a flood")
    );
    // Entries add up over the arguments of one call.
    let (half, rest) = (list(MAX_LIST / 2), list(MAX_LIST / 2 + 2));
    assert_eq!(
        crossed_within(&[&half, &rest], "arguments"),
        too_many_entries("arguments")
    );
    // Commas and quotes inside strings are not entries.
    let text = r#"["a,b,\"c,d", "e"]"#;
    let quoted = (Kind::Json, 0, 0.0, text.to_string());
    assert_eq!(crossed_within(&[&quoted], "a string"), Ok(()));
    let commas = (Kind::Json, 0, 0.0, format!("\"{}\"", ",".repeat(1000)));
    assert_eq!(crossed_within(&[&commas], "commas"), Ok(()));
    // A string ends at its closing quote, not at an escaped one, and an
    // escaped backslash does not escape the quote after it.
    let many = ",0".repeat(MAX_LIST);
    let json = |text: String| (Kind::Json, 0, 0.0, text);
    for closed in [r#"["a"{many}]"#, r#"["\\"{many}]"#, r#"["\"b"{many}]"#] {
        let closed = json(closed.replace("{many}", &many));
        assert_eq!(
            crossed_within(&[&closed], "closed"),
            too_many_entries("closed"),
            "{}",
            closed.3
        );
    }
    let open = json(format!(r#"["\",{}"]"#, ",".repeat(MAX_LIST + 1)));
    assert_eq!(crossed_within(&[&open], "open"), Ok(()));
    let open = json(format!(r#"["\\\",{}"]"#, ",".repeat(MAX_LIST + 1)));
    assert_eq!(crossed_within(&[&open], "open"), Ok(()));
    // Only JSON is scanned; text of a kind that is not JSON is bytes only.
    let plain = (Kind::Text, 0, 0.0, ",".repeat(1000));
    assert_eq!(crossed_within(&[&plain], "text"), Ok(()));
    let big = (Kind::Text, 0, 0.0, "x".repeat(MAX_ARGS + 1));
    assert_eq!(crossed_within(&[&big], "text"), too_long("text", MAX_ARGS));

    let mut store = in_init();
    let state = store.data_mut();
    assert_eq!(
        theme_image_size(state, ("s".into(), 1, 1, flood.clone())),
        too_many_entries("an image size's crop")
    );
    assert_eq!(
        supported(state, "x".into(), vec![flood.clone()]),
        too_many_entries("a theme support's arguments")
    );
    assert_eq!(
        with_args(state, vec![flood], |args| ThemeCall::AddSupport(
            "x".into(),
            args
        )),
        too_many_entries("a theme call's arguments").map(|()| Value::Null)
    );
}

/// A route's namespace, path, arguments and methods are bounded.
#[test]
fn route_lengths_are_capped() {
    let mut store = in_init();
    let state = store.data_mut();
    let over = "n".repeat(MAX_NAME + 1);
    let route = |namespace: &str, path: &str, methods: usize, args: &str| RouteIn {
        namespace: namespace.into(),
        path: path.into(),
        methods: vec!["GET".to_string(); methods],
        callback: 1,
        permission: 2,
        args: args.into(),
        allow_batch: false,
        schema: String::new(),
        replace: false,
    };
    let past = too_long("a route's namespace and path", MAX_NAME);
    assert_eq!(register_route(state, route(&over, "/p", 1, "{}")), past);
    assert_eq!(
        register_route(state, route("a/v1", &format!("/{over}"), 1, "{}")),
        past
    );
    let args = format!("{{\"k\":\"{}\"}}", "a".repeat(MAX_ARGS));
    let past = too_long("a route's arguments", MAX_ARGS);
    assert_eq!(register_route(state, route("a/v1", "/p", 1, &args)), past);
    assert_eq!(
        register_route(state, route("a/v1", "/p", MAX_LIST + 1, "{}")),
        too_many_entries("a route's methods")
    );
}

/// Blocks and template files count against their lists, a call's files
/// together.
#[test]
fn blocks_and_templates_are_capped() {
    let mut store = in_init();
    let state = store.data_mut();
    for n in 0..MAX_BLOCKS {
        assert_eq!(
            register_block(state, (format!("b{n}"), None), false),
            Ok(())
        );
    }
    let past = register_block(state, ("last".into(), None), false);
    assert_eq!(past, too_many(MAX_BLOCKS, "blocks"));
    assert_eq!(state.registered.blocks.len(), MAX_BLOCKS);

    let file = |n: usize| TemplateFile {
        file: format!("t{n}.php"),
        name: Some(format!("T{n}")),
        post_types: vec!["page".into()],
    };
    let typed = |count| TemplateFile {
        post_types: vec!["post".into(); count],
        ..file(0)
    };
    assert_eq!(
        templates(state, vec![file(0), typed(MAX_LIST + 1)]),
        too_many_entries("a template's post types")
    );
    assert!(state.registered.templates.is_empty());
    let batch = |from: usize, to: usize| {
        (from..to)
            .map(|n| if n == 0 { typed(MAX_LIST) } else { file(n) })
            .collect::<Vec<_>>()
    };
    for from in (0..MAX_TEMPLATES).step_by(MAX_LIST) {
        assert_eq!(templates(state, batch(from, from + MAX_LIST)), Ok(()));
    }
    assert_eq!(state.registered.templates.len(), MAX_TEMPLATES);
    let past = templates(state, batch(0, 1));
    assert_eq!(past, too_many(MAX_TEMPLATES, "template files"));
    assert_eq!(templates(state, Vec::new()), Ok(()));
    assert_eq!(
        templates(state, batch(0, MAX_LIST + 1)),
        too_many_entries("a call's template files")
    );
    let long = TemplateFile {
        name: Some("n".repeat(MAX_NAME + 1)),
        ..file(0)
    };
    assert_eq!(
        templates(state, vec![long]),
        too_long("a template's file, name and post types", MAX_NAME)
    );
}

/// A source of another site reaches the site only where the manifest names
/// its host, with the kinds of page it is approved for; anything else is
/// refused before the site hears of it.
#[test]
fn a_remote_asset_reaches_the_site_only_from_an_approved_host() {
    let grants = crate::Grants {
        remote_hosts: strings(["cdn.example.com"]),
        remote_admin_hosts: strings(["admin.example.com"]),
        ..crate::Grants::default()
    };
    let site = crate::tests::TestSite::new();
    let (mut store, _request, _) = live_over(grants, site.clone());
    let state = store.data_mut();
    let asset = |src: &str| Asset {
        kind: AssetKind::Style,
        handle: "remote".into(),
        src: src.into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    for src in [
        "https://cdn.example.com/a.css",
        "https://admin.example.com/a.css",
    ] {
        assert_eq!(register_asset(state, asset(src)), Ok(()));
    }
    let failed = Asset {
        handle: "remote_fail".into(),
        ..asset("https://cdn.example.com/fail.css")
    };
    assert_eq!(
        register_asset(state, failed),
        Err(SdkError::Failed(crate::tests::FAIL.into()))
    );
    for src in [
        "https://other.example.com/a.css",
        "https://cdn.example.com@evil.test/a.css",
        "http://cdn.example.com/a.css",
    ] {
        assert!(register_asset(state, asset(src)).is_err(), "{src}");
    }
    assert_eq!(
        site.logged(),
        [
            "remote ext true false https://cdn.example.com/a.css",
            "remote ext false true https://admin.example.com/a.css",
        ]
    );
}

/// A script's placement is its `in_footer`: "true", or "false" or empty for
/// the head. The call refuses any other, naming those taken, before the
/// site hears of it, so every site answers the same; a style's placement is
/// its medium, any text.
#[test]
fn a_script_s_placement_is_refused_by_the_call_unless_taken() {
    let site = crate::tests::TestSite::new();
    let (mut store, _request, _) = live_over(crate::Grants::default(), site.clone());
    let state = store.data_mut();
    let asset = |kind, placement: &str| Asset {
        kind,
        handle: "h".into(),
        src: "a.js".into(),
        deps: Vec::new(),
        version: None,
        placement: placement.into(),
    };
    let why = "a script's placement \"maybe\" is not taken: \"true\" (in the footer), \
               \"false\" or empty (in the head) are";
    assert_eq!(
        register_asset(state, asset(AssetKind::Script, "maybe")),
        Err(SdkError::Invalid(why.into()))
    );
    for placement in ["true", "false", ""] {
        let script = asset(AssetKind::Script, placement);
        assert_eq!(register_asset(state, script), Ok(()), "{placement:?}");
    }
    let style = asset(AssetKind::Style, "screen and (min-width: 40em)");
    assert_eq!(register_asset(state, style), Ok(()));
    let logged = site.logged();
    assert_eq!(logged.len(), 4, "{logged:?}");
    assert!(!logged.iter().any(|line| line.contains("maybe")));
}

/// What the site holds for an extension (assets, a theme's setup) is
/// counted over all its calls, and a call past the cap is refused, not
/// answered by the site.
#[test]
fn site_registrations_are_capped() {
    let mut store = in_init();
    let state = store.data_mut();
    let asset = |handle: &str| Asset {
        kind: AssetKind::Script,
        handle: handle.into(),
        src: "a.js".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    let over = "n".repeat(MAX_NAME + 1);
    let past = too_long("an asset's handle, source and dependencies", MAX_NAME);
    assert_eq!(register_asset(state, asset(&over)), past);
    let deps = Asset {
        deps: vec![over.clone()],
        ..asset("h")
    };
    assert_eq!(register_asset(state, deps), past);
    let version = Asset {
        version: Some(over.clone()),
        ..asset("h")
    };
    assert_eq!(register_asset(state, version), past);
    let deps = Asset {
        deps: vec!["d".into(); MAX_LIST + 1],
        ..asset("h")
    };
    assert_eq!(
        register_asset(state, deps),
        too_many_entries("an asset's dependencies")
    );
    assert_eq!(state.sited.load(Ordering::Relaxed), 0);

    let wrong = register_asset(state, asset("h"));
    assert!(wrong.is_err());
    assert_eq!(state.sited.load(Ordering::Relaxed), 0);
    for _ in 0..MAX_SITED {
        assert!(sited(state, || Ok(())).is_ok());
    }
    let past = too_such(MAX_SITED);
    assert_eq!(sited(state, || Ok(())), past);
    assert_eq!(sited(state, || Ok(())), past);
    assert_eq!(register_asset(state, asset("h")), past);
    assert_eq!(
        register_sidebar(state, "{}"),
        Err(too_such_error(MAX_SITED))
    );
    assert_eq!(supported(state, "menus".into(), Vec::new()), past);
    let menus = vec![("main".to_string(), "Main".to_string())];
    assert_eq!(nav_menus(state, menus), past);
    assert_eq!(editor_style(state, vec!["a.css".into()]), past);
    let entry = (
        CustomizeKind::Section,
        "s".to_string(),
        "{}".to_string(),
        Vec::new(),
    );
    assert_eq!(customize(state, entry), past);
    assert_eq!(
        sited_args(state, "n".into(), "{}", ThemeCall::BlockStyle),
        past
    );
}

fn too_such_error(max: usize) -> SdkError {
    SdkError::Invalid(format!(
        "an extension makes at most {max} such registrations"
    ))
}

fn too_such(max: usize) -> Result<(), SdkError> {
    Err(too_such_error(max))
}

/// The lengths of a theme's setup calls are checked before the site is asked.
#[test]
fn theme_setup_lengths_are_capped() {
    let mut store = in_init();
    let state = store.data_mut();
    let over = "n".repeat(MAX_NAME + 1);
    let args = format!("{{\"k\":\"{}\"}}", "a".repeat(MAX_ARGS));
    assert_eq!(
        register_sidebar(state, &args),
        Err(SdkError::Invalid(format!(
            "a sidebar's arguments is at most {MAX_ARGS} bytes"
        )))
    );
    assert_eq!(
        sited_args(state, over.clone(), "{}", ThemeCall::BlockPattern),
        too_long("a name", MAX_NAME)
    );
    assert_eq!(
        sited_args(state, "n".into(), &args, ThemeCall::BlockStyle),
        too_long("arguments", MAX_ARGS)
    );
    assert_eq!(
        supported(
            state,
            "x".into(),
            vec![(crate::value::Kind::Boolean, 1, 0.0, String::new()); MAX_LIST + 1]
        ),
        too_many_entries("a theme support's arguments")
    );
    let many = vec![("a".to_string(), "A".to_string()); MAX_LIST + 1];
    assert_eq!(
        nav_menus(state, many),
        too_many_entries("a call's menu locations")
    );
    let long = vec![("a".to_string(), "A".repeat(MAX_TEXT + 1))];
    assert_eq!(
        nav_menus(state, long),
        too_long("a menu location's slug and name", MAX_TEXT)
    );
    assert_eq!(
        editor_style(state, vec![over.clone()]),
        too_long("an editor style's file", MAX_NAME)
    );
    assert_eq!(
        editor_style(state, vec!["a.css".into(); MAX_LIST + 1]),
        too_many_entries("an editor style's files")
    );
    let entry = |id: &str, args: &str, callbacks: usize| {
        (
            CustomizeKind::Section,
            id.to_string(),
            args.to_string(),
            vec![("c".to_string(), 1); callbacks],
        )
    };
    let past = too_long("a customizer entry's id and callbacks", MAX_NAME);
    assert_eq!(customize(state, entry(&over, "{}", 0)), past);
    assert_eq!(
        customize(state, entry("s", &args, 0)),
        too_long("a customizer entry's arguments", MAX_ARGS)
    );
    assert_eq!(
        customize(state, entry("s", "{}", MAX_LIST + 1)),
        too_many_entries("a customizer entry's callbacks")
    );
    assert_eq!(state.sited.load(Ordering::Relaxed), 0);
}

/// A refusal is logged for the first call past a cap only.
#[test]
fn first_refusals_are_told_once() {
    let mut capped = false;
    assert!(first_refusal(&mut capped));
    assert!(capped);
    assert!(!first_refusal(&mut capped));
    assert!(first_past(MAX_SITED, MAX_SITED));
    assert!(!first_past(MAX_SITED + 1, MAX_SITED));
    assert!(!first_past(MAX_SITED - 1, MAX_SITED));
}

/// A setting stored as an option is refused unless the option is the
/// extension's own, and never a core or secret one.
#[test]
fn a_setting_stored_as_an_option_is_the_extension_s_own() {
    let (mut store, _request, _) = live_store(crate::Grants::default());
    let state = store.data_mut();
    let option = |id: &str| {
        let args = r#"{"type":"option"}"#.to_string();
        (CustomizeKind::Setting, id.to_string(), args, Vec::new())
    };
    state.grants = Arc::new(crate::Grants {
        options: [
            "ext_note".to_string(),
            "default_role".to_string(),
            "mailserver_]pass".to_string(),
            "auth_]key".to_string(),
        ]
        .into(),
        ..crate::Grants::default()
    });
    // A `]` the registry drops from the id does not hide the option's name.
    for id in [
        "default_role",
        "mailserver_pass",
        "mailserver_]pass",
        "auth_]key",
        "other_note",
        "other[a]",
    ] {
        let refused = customize(state, option(id));
        assert!(matches!(refused, Err(SdkError::Denied(_))), "{id}");
    }
    assert!(customize(state, option("ext_note")).is_ok());
    // Only a setting of type option names an option: a setting of another
    // type, and a control with that type, are not checked against the options.
    let other = |kind, args: &str| (kind, "other_note".to_string(), args.to_string(), Vec::new());
    assert!(
        customize(
            state,
            other(CustomizeKind::Setting, r#"{"type":"theme_mod"}"#)
        )
        .is_ok()
    );
    assert!(customize(state, other(CustomizeKind::Setting, "{}")).is_ok());
    assert!(customize(state, other(CustomizeKind::Control, r#"{"type":"option"}"#)).is_ok());
}

/// A pattern and a category of them reach the site while `init` runs, and in
/// no hook fired inside it or after it.
#[test]
fn patterns_are_registered_while_init_runs() {
    let site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(crate::Grants::default(), site.clone());
    let reached = || {
        let logged = site.logged();
        logged
            .iter()
            .filter(|line| line.contains("Pattern"))
            .count()
    };
    for call in [ThemeCall::BlockPattern, ThemeCall::PatternCategory] {
        let before = reached();
        for (hook, taken) in [("wp_loaded", 0), ("init", 1), ("ext_inside", 1)] {
            request.0.entered(hook, true);
            let answer = pattern(store.data(), "x".into(), "{}", call);
            assert_eq!(answer.is_ok(), hook == "init", "{hook}: {answer:?}");
            assert_eq!(reached() - before, taken, "{hook}");
        }
    }
}

#[test]
fn refused_setup_calls_leave_the_last_registration_free() {
    use crate::value::Kind;

    let (mut store, _request, _) = live_store(crate::Grants::default());
    let state = store.data_mut();
    state.sited.store(MAX_SITED - 1, Ordering::Relaxed);
    let asset = |handle: &str, src: &str| Asset {
        kind: AssetKind::Script,
        handle: handle.into(),
        src: src.into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    assert!(register_asset(state, asset("h", "../bad")).is_err());
    assert!(register_asset(state, asset("fail", "a.js")).is_err());
    assert!(editor_style(state, vec!["../bad".into()]).is_err());
    assert!(register_sidebar(state, "{").is_err());
    let bad = (CustomizeKind::Section, "s".into(), "{".into(), Vec::new());
    assert!(customize(state, bad).is_err());
    let invalid = (Kind::Json, 0, 0.0, "{".into());
    assert!(sited_args(state, "x".into(), "{", ThemeCall::BlockPattern).is_err());
    // Outside the site's `init` action neither registry takes one.
    let elsewhere = "block patterns and their categories are registered on init";
    for call in [ThemeCall::BlockPattern, ThemeCall::PatternCategory] {
        let refused = pattern(state, "x".into(), "{}", call);
        assert_eq!(refused, Err(SdkError::Invalid(elsewhere.into())));
    }
    for category in [false, true] {
        let refused = unregister_pattern(state, "x".into(), category);
        assert_eq!(refused, Err(SdkError::Invalid(elsewhere.into())));
        let long = unregister_pattern(state, "x".repeat(MAX_NAME + 1), category);
        let why = format!("a name is at most {MAX_NAME} bytes");
        assert_eq!(long, Err(SdkError::Invalid(why)));
    }
    assert!(theme_image_size(state, ("x".into(), 1, 1, invalid.clone())).is_err());
    assert!(supported(state, "x".into(), vec![invalid]).is_err());
    let arg = |size| (Kind::Text, 0, 0.0, "a".repeat(size));
    let past = too_long("a theme support's arguments", MAX_ARGS);
    assert_eq!(supported(state, "x".into(), vec![arg(MAX_ARGS + 1)]), past);
    let split = vec![arg(1), arg(MAX_ARGS)];
    assert_eq!(supported(state, "x".into(), split), past);
    assert_eq!(state.sited.load(Ordering::Relaxed), MAX_SITED - 1);
    let exact = vec![arg(1), arg(MAX_ARGS - 1)];
    assert_eq!(supported(state, "x".into(), exact), Ok(()));
    assert_eq!(state.sited.load(Ordering::Relaxed), MAX_SITED);
    assert_eq!(
        supported(state, "y".into(), Vec::new()),
        too_such(MAX_SITED)
    );
}

#[test]
fn switching_nonces_are_the_host_s_alone() {
    for action in [
        "switch_to_user_704",
        "switch_to_olduser_1",
        "switch_to_user_",
        "switch_to_olduser_anything",
    ] {
        let site = crate::tests::TestSite::new();
        let nonce = site.create_nonce(action, None);
        let field = Key::String(b"_wpnonce".to_vec());
        *crate::tests::held(&site.superglobals) = Arc::new(crate::site::Superglobals {
            request: Value::Array(vec![(field, Value::String(nonce.as_bytes().to_vec()))]),
            ..Default::default()
        });
        let (store, request, _site) = live_over(crate::Grants::default(), site);
        let state = store.data();
        assert_eq!(created(state, action), "");
        assert_eq!(verified(state, &nonce, action), 0);
        let action = Value::String(action.as_bytes().to_vec());
        let field = Value::String(b"_wpnonce".to_vec());
        let args = vec![action.clone(), field];
        let admin = context_get(state, "check_admin_referer".into(), args);
        let ajax = context_get(state, "check_ajax_referer".into(), vec![action]);
        assert_eq!(admin, Ok(Value::Bool(false)));
        assert_eq!(ajax, Ok(Value::Bool(false)));
        assert!((0..10).all(|user| !request.0.vouched(0, user)));
    }
    let (store, _request, site) = live_store(crate::Grants::default());
    for action in ["switch_to_user", "switch_to_olduser", "x_switch_to_user_1"] {
        let nonce = site.create_nonce(action, None);
        assert_eq!(created(store.data(), action), nonce);
        assert_eq!(verified(store.data(), &nonce, action), 1);
    }
}

/// A visitor's nonce session (SDK 0.9) is named only under `[capabilities]
/// guest_nonces`, in a request, and only as a session a user's ID is not;
/// then the nonces of the actions the grant begins, made, checked and asked
/// for by `check_admin_referer()` and `check_ajax_referer()`, are the
/// session's, and every other action's stay the user's.
#[test]
fn a_guest_nonce_session_is_granted_checked_and_kept_to_its_actions() {
    use crate::value::Kind;
    let (mut store, _request, _site) = live_store(crate::Grants::default());
    let denied = SdkError::Denied("[capabilities] guest_nonces is not in the manifest".into());
    let named = set_guest_nonce_subject(store.data_mut(), "t".into());
    assert_eq!(named, Err(denied));
    let granted = crate::Grants {
        guest_nonces: strings(["ext_guest"]),
        ..crate::Grants::default()
    };
    let engine = wasmtime::Engine::default();
    let (grants, slug) = (Arc::new(granted.clone()), Arc::from("ext"));
    let clock = crate::clock::machine();
    let mut init = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let named = set_guest_nonce_subject(init.data_mut(), "t".into());
    assert_eq!(named, Err(SdkError::Failed(IN_REQUEST.into())));
    let site = crate::tests::TestSite::new();
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    *crate::tests::held(&site.superglobals) = Arc::new(crate::site::Superglobals {
        request: Value::Array(vec![
            (key("n"), text("nonce-ext_guest_cart-t_1")),
            (key("_ajax_nonce"), text("nonce-ext_store")),
        ]),
        ..Default::default()
    });
    let (mut store, _request, _site) = live_over(granted, site);
    let state = store.data_mut();
    let invalid = Err(SdkError::Invalid(
        "a visitor's nonce session is 1 to 64 letters, digits, _ and -, not digits alone".into(),
    ));
    for subject in [
        String::new(),
        "12".into(),
        "a b".into(),
        "é".into(),
        "a".repeat(65),
    ] {
        assert_eq!(
            set_guest_nonce_subject(state, subject.clone()),
            invalid,
            "{subject}"
        );
    }
    assert_eq!(state.guest, None);
    for subject in ["1a".into(), "-".into(), "a".repeat(64), "t_1".into()] {
        assert_eq!(set_guest_nonce_subject(state, subject), Ok(()));
    }
    assert_eq!(guest(state, "ext_guest_cart"), Some("t_1"));
    assert_eq!(guest(state, "ext_guest"), Some("t_1"));
    assert_eq!(guest(state, "ext_gues"), None);
    assert_eq!(guest(state, "wp_rest"), None);
    let text = |text: &str| (Kind::Text, 0, 0.0, text.to_string());
    let get = |name: &str, args: Vec<Lifted>| lifted_context(state, name.into(), args);
    let referer = get(
        "check_admin_referer",
        vec![text("ext_guest_cart"), text("n")],
    );
    assert_eq!(referer, Ok(Value::Int(1)));
    let other = get("check_admin_referer", vec![text("ext_other"), text("n")]);
    assert_eq!(other, Ok(Value::Bool(false)));
    assert_eq!(
        get("check_ajax_referer", vec![text("ext_store")]),
        Ok(Value::Int(1))
    );
    let session = get(
        "check_ajax_referer",
        vec![text("ext_guest_cart"), text("n")],
    );
    assert_eq!(session, Ok(Value::Int(1)));
    let unsessioned = get("check_ajax_referer", vec![text("ext_guest_x")]);
    assert_eq!(unsessioned, Ok(Value::Bool(false)));
}

/// A token's HMAC (SDK 0.9) is signed by the site only under `[capabilities]
/// salt_hmac`, of at most 8 KiB, with a request to ask.
#[test]
fn salt_hmacs_need_their_grant_and_a_bound() {
    use crate::value::Kind;
    let text = |text: &str| (Kind::Text, 0, 0.0, text.to_string());
    let (store, _request, _site) = live_store(crate::Grants::default());
    let asked = lifted_context(store.data(), "hmac_sha256_salt".into(), vec![text("d")]);
    let denied = SdkError::Denied("[capabilities] salt_hmac is not in the manifest".into());
    assert_eq!(asked, Err(denied));
    let granted = crate::Grants {
        salt_hmac: true,
        ..crate::Grants::default()
    };
    let (store, _request, _site) = live_store(granted.clone());
    let state = store.data();
    let get = |data: String| lifted_context(state, "hmac_sha256_salt".into(), vec![text(&data)]);
    let signed = "0a".repeat(32).into_bytes();
    assert_eq!(get("d".repeat(8 << 10)), Ok(Value::String(signed)));
    let long = SdkError::Invalid("hmac_sha256_salt signs at most 8192 bytes".into());
    assert_eq!(get("d".repeat((8 << 10) + 1)), Err(long));
    let json = (Kind::Json, 0, 0.0, "[1]".to_string());
    let array = lifted_context(state, "hmac_sha256_salt".into(), vec![json]);
    assert_eq!(
        array,
        Err(SdkError::Invalid("hmac_sha256_salt takes text".into()))
    );
    let engine = wasmtime::Engine::default();
    let (grants, slug) = (Arc::new(granted), Arc::from("ext"));
    let clock = crate::clock::machine();
    let init = State::store(&engine, (&grants, &slug), Phase::Init, 1 << 20, &clock);
    let asked = lifted_context(init.data(), "hmac_sha256_salt".into(), vec![text("d")]);
    assert_eq!(asked, Err(SdkError::Failed(IN_REQUEST.into())));
}

/// The grants and the declared manifest of the admin screens' registrations:
/// two widgets, two items and the Permalinks screen, of which `declared`
/// names one more of each the site withheld.
fn admin_stores() -> wasmtime::Store<State> {
    let grants = crate::Grants {
        dashboard_widgets: strings(["w", "x"]),
        bar_nodes: strings(["n", "m"]),
        core_settings: strings(["permalink"]),
        ..crate::Grants::default()
    };
    let declared = crate::Grants {
        dashboard_widgets: strings(["w", "x", "gone"]),
        bar_nodes: strings(["n", "m", "gone"]),
        core_settings: strings(["permalink"]),
        ..crate::Grants::default()
    };
    withheld_in_init(grants, declared)
}

/// A widget is registered as given, an empty context and priority as core's
/// defaults; a bad one, a second of one id and one past 16 are refused; one
/// the site withheld is dropped and one undeclared is denied.
#[test]
fn dashboard_widgets_are_registered_within_bounds() {
    let mut store = admin_stores();
    let state = store.data_mut();
    let widget = |id: &str, context: &str, priority: &str| {
        (
            id.to_string(),
            "Title".to_string(),
            7,
            "edit_posts".to_string(),
            context.to_string(),
            priority.to_string(),
        )
    };
    assert_eq!(add_dashboard_widget(state, widget("w", "", "")), Ok(()));
    assert_eq!(
        add_dashboard_widget(state, widget("x", "side", "high")),
        Ok(())
    );
    let added: Vec<_> = state
        .registered
        .dashboard_widgets
        .iter()
        .map(|w| (w.id.as_str(), w.context.as_str(), w.priority.as_str()))
        .collect();
    assert_eq!(added, [("w", "normal", "core"), ("x", "side", "high")]);
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(
        add_dashboard_widget(state, widget("w", "", "")),
        invalid("widget w is added")
    );
    assert_eq!(
        add_dashboard_widget(state, widget("w", "bottom", "")),
        invalid("a widget's context is normal, side, column3 or column4")
    );
    assert_eq!(
        add_dashboard_widget(state, widget("w", "", "first")),
        invalid("a widget's priority is high, core, default or low")
    );
    let mut untitled = widget("w", "", "");
    untitled.1 = String::new();
    let why = "a widget has an id, a title of at most 1024 bytes and a capability";
    assert_eq!(add_dashboard_widget(state, untitled), invalid(why));
    let mut long = widget("w", "", "");
    long.1 = "t".repeat(1025);
    assert_eq!(add_dashboard_widget(state, long), invalid(why));
    let mut kept = widget("w", "", "");
    kept.1 = "t".repeat(1024);
    assert_eq!(
        add_dashboard_widget(state, kept),
        invalid("widget w is added")
    );
    let mut open = widget("w", "", "");
    open.3 = String::new();
    assert_eq!(add_dashboard_widget(state, open), invalid(why));
    // Withheld: answered as made, nothing registered.
    assert_eq!(add_dashboard_widget(state, widget("gone", "", "")), Ok(()));
    assert_eq!(state.registered.dashboard_widgets.len(), 2);
    assert_eq!(
        add_dashboard_widget(state, widget("other", "", "")),
        Err(SdkError::Denied(
            "dashboard widget other is not in the manifest's [admin] dashboard_widgets".into()
        ))
    );
}

/// Widgets and admin bar items are added in `init` only.
#[test]
fn widgets_and_items_are_refused_after_init() {
    let grants = crate::Grants {
        dashboard_widgets: ["w".to_string()].into(),
        bar_nodes: ["n".to_string()].into(),
        ..crate::Grants::default()
    };
    let (mut store, _request, _site) = live_store(grants);
    let state = store.data_mut();
    let denied = Err(SdkError::Denied(IN_INIT.into()));
    let text = |text: &str| text.to_string();
    let widget = (text("w"), text("T"), 1, text("read"), text(""), text(""));
    assert_eq!(add_dashboard_widget(state, widget), denied);
    let node = (
        text("n"),
        text(""),
        text("T"),
        text("/"),
        text(""),
        text("both"),
        10,
    );
    assert_eq!(add_bar_node(state, node), denied);
    assert_eq!(set_bar_node_class(state, (text("n"), text("c"))), denied);
}

/// An extension adds at most 16 widgets and 32 admin bar items.
#[test]
fn widgets_and_items_are_counted() {
    let many = |prefix: &str, n: usize| -> std::collections::BTreeSet<String> {
        (0..=n).map(|n| format!("{prefix}{n}")).collect()
    };
    let grants = crate::Grants {
        dashboard_widgets: many("w", 16),
        bar_nodes: many("n", 32),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants.clone(), grants);
    let state = store.data_mut();
    for n in 0..16 {
        let widget = (
            format!("w{n}"),
            "T".into(),
            1,
            "read".into(),
            "".into(),
            "".into(),
        );
        assert_eq!(add_dashboard_widget(state, widget), Ok(()));
    }
    let widget = (
        "w16".to_string(),
        "T".into(),
        1,
        "read".into(),
        "".into(),
        "".into(),
    );
    assert_eq!(
        add_dashboard_widget(state, widget),
        Err(SdkError::Invalid(
            "an extension adds at most 16 dashboard widgets".into()
        ))
    );
    let node = |n: usize| {
        (
            format!("n{n}"),
            "".into(),
            "T".into(),
            "/".into(),
            "".into(),
            "both".into(),
            10,
        )
    };
    for n in 0..32 {
        assert_eq!(add_bar_node(state, node(n)), Ok(()));
    }
    assert_eq!(
        add_bar_node(state, node(32)),
        Err(SdkError::Invalid(
            "an extension adds at most 32 admin bar items".into()
        ))
    );
}

/// An item is registered as given and bounded: a plain id and parent, a
/// short title and link, a screen and a priority of the range; the site's
/// withholding drops it, an undeclared id is denied.
#[test]
fn admin_bar_items_are_registered_within_bounds() {
    let mut store = admin_stores();
    let state = store.data_mut();
    let node = |id: &str, parent: &str, screens: &str, priority: i32| {
        (
            id.to_string(),
            parent.to_string(),
            "Title".to_string(),
            "https://x.test/".to_string(),
            String::new(),
            screens.to_string(),
            priority,
        )
    };
    assert_eq!(
        add_bar_node(state, node("n", "site-name", "front", 31)),
        Ok(())
    );
    assert_eq!(add_bar_node(state, node("m", "", "admin", 0)), Ok(()));
    let added: Vec<_> = state
        .registered
        .bar_nodes
        .iter()
        .map(|n| {
            (
                n.id.as_str(),
                n.parent.as_str(),
                n.screens.as_str(),
                n.priority,
            )
        })
        .collect();
    assert_eq!(
        added,
        [("n", "site-name", "front", 31), ("m", "", "admin", 0)]
    );
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(
        add_bar_node(state, node("n", "", "both", 1)),
        invalid("item n is added")
    );
    assert_eq!(
        add_bar_node(state, node("n", "Site Name", "both", 1)),
        invalid("an item's id and parent are letters, digits, _ and -")
    );
    assert_eq!(
        add_bar_node(state, node("n", "", "side", 1)),
        invalid("an item shows on front, admin or both")
    );
    assert_eq!(
        add_bar_node(state, node("n", "", "both", -1)),
        invalid("an item's priority is 0 to 10000")
    );
    assert_eq!(
        add_bar_node(state, node("n", "", "both", 10_001)),
        invalid("an item's priority is 0 to 10000")
    );
    let mut long = node("n", "", "both", 10_000);
    long.2 = "t".repeat(1025);
    let why = "an item's title is at most 1024 bytes and its link 2048";
    assert_eq!(add_bar_node(state, long), invalid(why));
    let mut far = node("n", "", "both", 10_000);
    far.3 = "h".repeat(2049);
    assert_eq!(add_bar_node(state, far), invalid(why));
    let mut edge = node("n", "", "both", 10_000);
    edge.2 = "t".repeat(1024);
    edge.3 = "h".repeat(2048);
    assert_eq!(add_bar_node(state, edge), invalid("item n is added"));
    assert_eq!(add_bar_node(state, node("gone", "", "both", 1)), Ok(()));
    assert_eq!(state.registered.bar_nodes.len(), 2);
    let class = |id: &str, class: &str| (id.to_string(), class.to_string());
    assert_eq!(set_bar_node_class(state, class("m", "open now")), Ok(()));
    // One the site withheld is dropped as its item was.
    assert_eq!(set_bar_node_class(state, class("gone", "x")), Ok(()));
    let other = set_bar_node_class(state, class("other", "x"));
    assert!(matches!(other, Err(SdkError::Denied(_))), "{other:?}");
    let long = "c".repeat(MAX_NAME + 1);
    assert!(matches!(
        set_bar_node_class(state, class("n", &long)),
        Err(SdkError::Invalid(_))
    ));
    let classes: Vec<_> = state
        .registered
        .bar_nodes
        .iter()
        .map(|n| &*n.class)
        .collect();
    assert_eq!(classes, ["", "open now"]);
    state.registered.bar_nodes.clear();
    assert_eq!(
        set_bar_node_class(state, class("n", "x")),
        invalid("item n is not added")
    );
    assert_eq!(
        add_bar_node(state, node("other", "", "both", 1)),
        Err(SdkError::Denied(
            "admin bar item other is not in the manifest's [admin] bar_nodes".into()
        ))
    );
}

/// A section or field on the Permalinks screen is registered when the
/// manifest's `[admin] core_settings` names it, dropped when the site
/// withheld it and denied when it does not name it; no other core screen
/// takes one.
#[test]
fn sections_on_the_permalinks_screen_are_granted() {
    let section = |page: &str| ("s".to_string(), "Title".to_string(), None, page.to_string());
    let field = |page: &str| {
        (
            "f".to_string(),
            "Field".to_string(),
            1,
            page.to_string(),
            "optional".to_string(),
            "{}".to_string(),
        )
    };
    let mut store = admin_stores();
    let state = store.data_mut();
    assert_eq!(add_section(state, section("permalink")), Ok(()));
    assert_eq!(add_field(state, field("permalink")), Ok(()));
    assert_eq!(
        (
            state.registered.sections.len(),
            state.registered.fields.len()
        ),
        (1, 1)
    );
    let own = |page: &str| SdkError::Invalid(format!("{page} is not a settings page of its own"));
    assert_eq!(add_section(state, section("general")), Err(own("general")));
    assert_eq!(add_field(state, field("general")), Err(own("general")));
    // The site withheld the screen: both answer as made and register nothing.
    let declared = crate::Grants {
        core_settings: strings(["permalink"]),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(crate::Grants::default(), declared);
    let state = store.data_mut();
    assert_eq!(add_section(state, section("permalink")), Ok(()));
    assert_eq!(add_field(state, field("permalink")), Ok(()));
    assert!(state.registered.sections.is_empty() && state.registered.fields.is_empty());
    // The manifest does not name it.
    let mut store = withheld_in_init(crate::Grants::default(), crate::Grants::default());
    let state = store.data_mut();
    let denied = SdkError::Denied(
        "settings screen permalink is not in the manifest's [admin] core_settings".into(),
    );
    assert_eq!(add_section(state, section("permalink")), Err(denied));
}

/// `roles.editable` needs its manifest grant, a logged in user who holds
/// `edit_users`, `promote_users` or `manage_options`, preserves the site's
/// role order and translates each display name with `before_last_bar()` and
/// the `User role` context in the `default` domain.
#[test]
fn editable_roles_need_grant_capability_and_translate_in_order() {
    let no_grant = Err(SdkError::Denied(
        "[roles] editable is not in the manifest".into(),
    ));
    let no_cap = Err(SdkError::Denied(
        "editable roles need edit_users, promote_users or manage_options".into(),
    ));
    let grants = crate::Grants {
        editable_roles: true,
        ..crate::Grants::default()
    };
    let host = crate::Host::new().unwrap();
    let extensions = Arc::new(crate::extension::Extensions::new(Vec::new()));
    let test_site = crate::tests::TestSite::new();
    let site: Arc<dyn Site> = test_site.clone();
    let request = crate::Request::new(&host, &extensions, site.clone());
    let make = |effective: crate::Grants, declared: crate::Grants| {
        let (effective, slug) = (Arc::new(effective), Arc::from("ext"));
        let clock = crate::clock::machine();
        let mut store = State::store(
            &host.engine,
            (&effective, &slug),
            Phase::Init,
            1 << 20,
            &clock,
        );
        store.data_mut().declared = Arc::new(declared);
        store.data_mut().phase = Phase::Live {
            site: site.clone(),
            shared: Arc::downgrade(&request.0),
            me: 0,
        };
        store
    };
    // Without the grant, or when withheld, denied even for an administrator.
    test_site.set_caps(&["manage_options"]);
    let bare = make(crate::Grants::default(), crate::Grants::default());
    assert_eq!(editable_roles(bare.data()), no_grant);
    let withheld = make(crate::Grants::default(), grants.clone());
    assert_eq!(editable_roles(withheld.data()), no_grant);

    let store = make(grants.clone(), grants);
    // A visitor is denied even when caps are set, and a user without any of
    // the three capabilities is denied too.
    test_site.set_user(0);
    assert_eq!(editable_roles(store.data()), no_cap);
    test_site.set_user(7);
    test_site.set_caps(&[]);
    assert_eq!(editable_roles(store.data()), no_cap);
    // Each of the three capabilities alone suffices; roles come back in
    // stored order with `before_last_bar()` and `User role` translation.
    test_site
        .add_role("zeta", "Shop Manager|User role", &[])
        .unwrap();
    test_site.add_role("alpha", "A|B|User role", &[]).unwrap();
    test_site.add_role("empty", "|User role", &[]).unwrap();
    let expected = vec![
        (
            "administrator".into(),
            "Administrator|User role@default".into(),
        ),
        ("zeta".into(), "Shop Manager|User role@default".into()),
        ("alpha".into(), "A|B|User role@default".into()),
        ("empty".into(), "|User role@default".into()),
    ];
    for cap in ["edit_users", "promote_users", "manage_options"] {
        test_site.set_caps(&[cap]);
        assert_eq!(editable_roles(store.data()), Ok(expected.clone()), "{cap}");
    }
    // A failure reading the site's roles propagates as `SdkError::Failed`.
    test_site.set_option("ext_roles", "fail");
    assert_eq!(
        editable_roles(store.data()),
        Err(SdkError::Failed("the database went away".into()))
    );
}

/// A type to send a file as is `type/subtype` of header token characters.
#[test]
fn a_media_type_is_two_tokens() {
    for kind in ["text/plain", "application/x-ext", "image/svg+xml", "a/b"] {
        assert!(media_type(kind), "{kind}");
    }
    for kind in [
        "",
        "text",
        "text/",
        "/plain",
        "/",
        "te xt/plain",
        "text/pl ain",
        "text/plain;x=y",
        "text/plain/x",
        "text\n/plain",
        "t\u{e9}xt/plain",
        "text/pl\u{e9}in",
    ] {
        assert!(!media_type(kind), "{kind:?}");
    }
}

/// `context.get` with the arguments as they cross the guest's boundary.
fn lifted_context(state: &State, name: String, args: Vec<Lifted>) -> Result<Value, SdkError> {
    lifted_all(args).and_then(|args| context_get(state, name, args))
}

/// A block composes in its render callback alone, so never in `init`.
#[test]
fn a_block_is_composed_in_a_request_only() {
    let mut store = in_init();
    store.data_mut().grants = Arc::new(Grants {
        render_blocks: true,
        ..Grants::default()
    });
    let none = Err(SdkError::Failed(IN_REQUEST.into()));
    assert_eq!(compose_html(store.data(), (Vec::new(),)), none);
}

/// A store's data is merged on the site of a request: in `init` a call that
/// passed every check says it runs in a request.
#[test]
fn a_store_is_merged_in_a_request_only() {
    let mut store = in_init();
    let state = store.data_mut();
    for kind in [Store::State, Store::Config] {
        assert_eq!(
            interactivity(state, kind, ("ext/cart".into(), Some("[1]".into()))),
            Err(SdkError::Failed(IN_REQUEST.into()))
        );
    }
}

/// A recurrence the manifest adds and the owner withheld is denied when an
/// event names it; one that is approved, or that no manifest adds (WordPress's
/// own, or unknown), goes on to the site, which a store in `init` has none of.
#[test]
fn a_withheld_recurrence_is_denied_to_a_cron_event() {
    let names = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect();
    let declared = crate::Grants {
        actions: names(&["h"]),
        schedules: names(&["kept=60", "withheld=120"]),
        ..crate::Grants::default()
    };
    let grants = crate::Grants {
        actions: names(&["h"]),
        schedules: names(&["kept=60"]),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(grants, declared);
    let state = store.data_mut();
    let event =
        |recurrence: Option<&str>| (1, recurrence.map(String::from), "h".to_string(), vec![]);
    let in_init = Err(SdkError::Failed(IN_REQUEST.into()));
    assert_eq!(
        schedule(state, event(Some("withheld"))),
        Err(SdkError::Denied(
            "recurrence withheld is not approved".into()
        ))
    );
    for name in [Some("kept"), Some("daily"), Some("unknown"), None] {
        assert_eq!(schedule(state, event(name)), in_init, "{name:?}");
    }
}

/// A count write's answer reaches the guest as the site gave it: a failed
/// write, a code and an answer that is no count are each an error.
#[test]
fn a_count_write_answers_as_the_site_did() {
    let (store, _request, site) = live_store(crate::Grants::default());
    let state = store.data();
    let own = || crate::site::OwnTaxonomy {
        name: "t".into(),
        hierarchical: false,
        object_types: Vec::new(),
        counter: None,
        default_term: false,
    };
    let count = |id| TermCall::Count(own(), vec![id]);
    assert_eq!(counted(state, site.as_ref(), &count(1)), Ok(()));
    assert_eq!(
        counted(state, site.as_ref(), &count(71)),
        Err(failed(crate::tests::FAIL.to_string()))
    );
    assert_eq!(
        counted(state, site.as_ref(), &count(72)),
        Err(SdkError::Failed("invalid_term".into()))
    );
    assert_eq!(
        counted(state, site.as_ref(), &count(73)),
        Err(SdkError::Failed(
            "Ids(5, 6) does not answer the call".into()
        ))
    );
}

/// A page is untrashed by an activation or an upgrade of an extension that
/// names `page` in `core_posts`, in a request its `post_writes` serve.
#[test]
fn a_page_is_untrashed_only_where_granted() {
    let grants = |core_posts: &[&str], post_writes: &[&str]| crate::Grants {
        core_posts: strings_of(core_posts),
        post_writes: strings_of(post_writes),
        ..crate::Grants::default()
    };
    let (store, _request, site) = live_store(grants(&[], &[]));
    assert_eq!(
        untrash_page(store.data(), site.as_ref(), 1),
        Err(SdkError::Denied(
            "post type page is not in the manifest's [capabilities] core_posts".into()
        ))
    );
    let test_site = crate::tests::TestSite::new();
    let (mut store, _request, site) = live_over(grants(&["page"], &[]), test_site.clone());
    assert_eq!(
        untrash_page(store.data(), site.as_ref(), 1),
        Err(SdkError::Failed(
            "a page is untrashed in activate and upgrade only".into()
        ))
    );
    store.data_mut().lifecycle = Some(Lifecycle::Activate);
    assert_eq!(untrash_page(store.data(), site.as_ref(), 1), Ok(true));
    test_site.set_option("ext_serving", "rest");
    assert!(matches!(
        untrash_page(store.data(), site.as_ref(), 1),
        Err(SdkError::Denied(why)) if why.contains("not written in a rest request")
    ));
}

fn strings_of(names: &[&str]) -> std::collections::BTreeSet<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn a_comment_status_write_requires_the_live_request() {
    let grants = crate::Grants {
        comment_status: true,
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_store(grants);
    let state = store.data();
    assert_eq!(set_comment_status(state, (3, "approve".into())), Ok(true));
    drop(request);
    assert_eq!(
        set_comment_status(state, (3, "approve".into())),
        Err(SdkError::Failed("the request ended".into()))
    );
}

/// A comment is deleted or marked, and a file being uploaded read, in the
/// live request alone.
#[test]
fn comments_and_uploads_are_handled_in_the_live_request_alone() {
    let grants = crate::Grants {
        comment_status: true,
        comment_delete: true,
        comment_types: strings(["ext_note"]),
        upload_contents: true,
        ..crate::Grants::default()
    };
    let site = crate::tests::TestSite::new();
    site.set_option("ext_handled", "3");
    let (store, request, _site) = live_over(grants, site.clone());
    let state = store.data();
    assert_eq!(read_handled(state, (1, 8)), Ok(b"aa".to_vec()));
    drop(request);
    let before = site.logged().len();
    let ended = SdkError::Failed("the request ended".into());
    assert_eq!(read_handled(state, (1, 8)), Err(ended.clone()));
    assert_eq!(delete_comment(state, (3, true)), Err(ended.clone()));
    assert_eq!(mark_comment(state, 3, Mark::Spam), Err(ended));
    assert_eq!(site.logged().len(), before);
}

/// An insert of a post of another type, for the person acting: refused for
/// a visitor, in an action and without the grant, and held to what the
/// person may do.
#[test]
fn a_post_of_another_type_is_written_for_the_person() {
    let grants = crate::Grants {
        other_posts: strings(["post", "page", "product"]),
        post_writes: strings(["rest"]),
        meta: strings(["_ext_kept"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(grants, test_site.clone());
    let state = store.data();
    let insert = |postarr: &str| insert_post(state, postarr);
    let denied = |why: &str| matches!(insert_post(state, r#"{"post_type":"post","post_title":"T"}"#), Err(SdkError::Denied(found)) if found.contains(why));
    // An action has no person: the post is none of the extension's own.
    assert!(denied("is not in the manifest"));
    test_site.set_option("ext_serving", "page");
    assert!(denied("not written in a page request"));
    test_site.set_option("ext_serving", "rest");
    test_site.set_option("ext_vouched", "1");
    test_site.set_user(0);
    assert!(denied("no one is signed in"));
    test_site.set_user(2);
    // `edit_posts` is held, `publish_posts` and `edit_others_posts` are not.
    let post = r#"{"post_type":"post","post_title":"T","post_content":"C"}"#;
    assert_eq!(insert(post), Ok(7));
    let refused = |postarr: &str, why: &str| {
        assert!(
            matches!(insert(postarr), Err(SdkError::Denied(found)) if found.contains(why)),
            "{postarr}"
        );
    };
    refused(
        r#"{"post_type":"post","post_status":"publish"}"#,
        "may not publish",
    );
    refused(
        r#"{"post_type":"post","post_status":"private"}"#,
        "may not publish",
    );
    refused(
        r#"{"post_type":"post","post_password":"x"}"#,
        "may not publish",
    );
    refused(
        r#"{"post_type":"post","post_date":"2026-12-24 00:00:00"}"#,
        "may not publish",
    );
    refused(r#"{"post_type":"post","post_author":5}"#, "author");
    refused(
        r#"{"post_type":"post","meta_input":{"_wp_attached_file":"x"}}"#,
        "own meta",
    );
    refused(
        r#"{"post_type":"post","meta_input":{"_edit_lock":"x"}}"#,
        "own meta",
    );
    // The database or the write would take each of these for a protected key.
    for key in [
        "_Edit_Lock",
        "\u{ff3f}wp_attached_file",
        "\u{ad}_wp_attached_file",
        "\u{345}_wp_attached_file",
        " _wp_attached_file",
        "_ext_k\u{e9}pt",
    ] {
        let postarr = format!(r#"{{"post_type":"post","meta_input":{{"{key}":"x"}}}}"#);
        refused(&postarr, "own meta");
    }
    refused(
        r#"{"post_type":"post","meta_input":{"\\_wp_attached_file":"x"}}"#,
        "backslash",
    );
    refused(
        r#"{"post_type":"post","meta_input":{"_other":"x"}}"#,
        "not in the manifest",
    );
    // The slashes a write strips hide no key of WordPress's own.
    for key in [
        r"\\_edit_lock",
        r"\\_wp_attached_file",
        r"wp\\_capabilities",
        r"a\u0000b",
    ] {
        refused(
            &format!(r#"{{"post_type":"post","meta_input":{{"{key}":"x"}}}}"#),
            "a backslash or a control character",
        );
    }
    for key in ["pre\u{e7}o", "\u{4fa1}\u{683c}_a", "a_b"] {
        let postarr = format!(r#"{{"post_type":"post","meta_input":{{"{key}":"x"}}}}"#);
        assert_eq!(insert(&postarr), Ok(7), "{key}");
    }
    // Own author, meta the screen shows and a protected key the manifest names.
    assert_eq!(
        insert(
            r#"{"post_type":"post","post_author":2,"meta_input":{"color":"red","_ext_kept":"1"}}"#
        ),
        Ok(7)
    );
    let invalid = |postarr: &str| {
        assert!(
            matches!(insert(postarr), Err(SdkError::Invalid(_))),
            "{postarr}"
        )
    };
    invalid(r#"{"post_type":"post","post_status":"trash"}"#);
    invalid(r#"{"post_type":"post","post_author":"x"}"#);
    invalid(r#"{"post_type":"post","tax_input":{"genre":[1]}}"#);
    test_site.set_caps(&["edit_pages"]);
    invalid(r#"{"post_type":"page","tax_input":{"category":[1]}}"#);
    test_site.set_caps(&[]);
    invalid(r#"{"post_type":"post","tax_input":{"category":["x"]}}"#);
    invalid(r#"{"post_type":"post","tax_input":{"post_tag":["a,b"]}}"#);
    invalid(r#"{"post_type":"post","tax_input":"x"}"#);
    invalid(r#"{"post_type":"post","tax_input":{"post_tag":[1]}}"#);
    invalid(r#"{"post_type":"post","tax_input":{"category":5}}"#);
    // Only the tags take a text, and a whole number above zero is an ID.
    invalid(r#"{"post_type":"post","tax_input":{"category":"News"}}"#);
    invalid(r#"{"post_type":"post","tax_input":{"category":"5"}}"#);
    invalid(r#"{"post_type":"post","tax_input":{"post_tag":5}}"#);
    invalid(r#"{"post_type":"post","post_author":0}"#);
    invalid(r#"{"post_type":"post","meta_input":{"_thumbnail_id":"x"}}"#);
    invalid(r#"{"post_type":"post","meta_input":{"_thumbnail_id":1}}"#);
    assert!(matches!(
        insert(r#"{"post_type":"post","meta_input":{"_thumbnail_id":99}}"#),
        Err(SdkError::Failed(_))
    ));
    invalid(r#"{"post_type":"post","meta_input":5}"#);
    invalid(r#"{"post_type":"post","post_parent":"x"}"#);
    invalid(r#"{"post_type":"post","ID":4}"#);
    // Terms the person may assign cross.
    assert_eq!(
        insert(r#"{"post_type":"post","tax_input":{"category":[3,0],"post_tag":["a","b"]}}"#),
        Ok(7)
    );
    assert_eq!(
        insert(r#"{"post_type":"post","tax_input":{"post_tag":"a, b"}}"#),
        Ok(7)
    );
    refused(
        r#"{"post_type":"post","post_parent":45}"#,
        "read that parent",
    );
    // A type that is not named is not written.
    let page = r#"{"post_type":"product"}"#;
    assert!(matches!(
        insert(page),
        Err(SdkError::Failed(_) | SdkError::Denied(_) | SdkError::Invalid(_))
    ));
    // Someone who may publish and edit others' posts does.
    test_site.set_caps(&["publish_posts", "edit_others_posts"]);
    assert_eq!(
        insert(r#"{"post_type":"post","post_status":"publish","post_author":3}"#),
        Ok(7)
    );
    refused(r#"{"post_type":"post","post_author":4}"#, "author");
    // A parent the person may read is one.
    test_site.set_caps(&["read_post"]);
    assert_eq!(insert(r#"{"post_type":"post","post_parent":45}"#), Ok(7));
    let notes = test_site.logged();
    assert!(notes.iter().any(|note| note.contains("SavedPost {")));
    assert!(notes.iter().any(|note| note.contains("publish: true")));
    drop(request);
    assert_eq!(
        insert(r#"{"post_type":"post"}"#),
        Err(SdkError::Failed("the request ended".into()))
    );
}

/// A custom field of a post the person may edit is read without a key in
/// the manifest; protected keys, other kinds, visitors and posts of a type
/// the extension may not read still need it.
#[test]
fn the_custom_fields_of_an_editable_post_are_read() {
    let grants = crate::Grants {
        other_posts: strings(["post"]),
        post_writes: strings(["rest"]),
        meta: strings(["named"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(grants, test_site.clone());
    let state = store.data();
    let shown = |kind, id, key: &str| others::screen_meta(state, kind, id, key);
    assert!(!shown(ObjectKind::Post, 1, "color"));
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(2);
    assert!(!shown(ObjectKind::Post, 1, "color"));
    test_site.set_caps(&["edit_post"]);
    assert!(shown(ObjectKind::Post, 1, "color"));
    assert!(!shown(ObjectKind::Post, 1, "_color"));
    assert!(!shown(ObjectKind::Post, 1, "session_tokens"));
    assert!(!shown(ObjectKind::User, 1, "color"));
    assert!(!shown(ObjectKind::Post, 3, "color"));
    assert!(!shown(ObjectKind::Post, 404, "color"));
    // The read goes through for the person, and is denied once nobody acts.
    let read = || get_meta(state, (ObjectKind::Post, 1, "color".into()));
    assert_eq!(read(), Ok(Vec::new()));
    assert!(matches!(
        get_meta(state, (ObjectKind::Post, 1, "color_fail".into())),
        Err(SdkError::Failed(_))
    ));
    assert!(matches!(
        others::editable(state, 99),
        Err(SdkError::Failed(_))
    ));
    // A key the manifest names asks nothing about the person.
    let checks = || {
        let notes = test_site.logged();
        notes.iter().filter(|note| *note == "may edit").count()
    };
    let before = checks();
    let named = get_meta(state, (ObjectKind::Post, 1, "named".into()));
    assert_eq!((named, checks()), (Ok(Vec::new()), before));
    assert_eq!((read(), checks()), (Ok(Vec::new()), before + 1));
    test_site.set_user(0);
    assert!(!shown(ObjectKind::Post, 1, "color"));
    assert!(matches!(read(), Err(SdkError::Denied(_))));
    drop(request);
    assert_eq!(
        others::editable(state, 1),
        Err(SdkError::Failed("the request ended".into()))
    );
}

/// A type another extension registered is found with the statuses given;
/// WordPress's own and unknown ones are not.
#[test]
fn a_type_of_another_extension_is_found() {
    let loaded = crate::tests::load(&["ext"], crate::Limits::default()).unwrap();
    let request = loaded.request(&crate::tests::TestSite::new());
    let find = |name| others::type_of(&request.0, name);
    for core in ["post", "page"] {
        assert_eq!(find(core), Ok(None), "{core}");
    }
    let (found, assigned) = find("ext_item").unwrap().unwrap();
    assert_eq!(found.name, "ext_item");
    let kinds: Vec<&str> = found.taxonomies.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(kinds, ["ext_kind", "ext_cat", "ext_odd"]);
    let assigned: Vec<_> = assigned
        .iter()
        .map(|(name, taxonomy)| (name.as_str(), taxonomy.is_ok()))
        .collect();
    assert_eq!(
        assigned,
        [("ext_kind", true), ("ext_cat", true), ("ext_odd", false)]
    );
    assert_eq!(found.statuses, request.0.statuses());
    assert!(!found.statuses.is_empty());
    assert!(matches!(find("review"), Err(SdkError::Invalid(_))));
}

/// A taxonomy that an extension registered for a type of another's is the
/// type's, but its terms are not assigned with the type's own.
#[test]
fn a_taxonomy_added_to_another_s_type_is_not_assigned_with_it() {
    let limits = crate::Limits::default();
    let mut loaded = crate::tests::load(&["ext", "second"], limits).unwrap();
    let extensions = std::sync::Arc::get_mut(&mut loaded.extensions).unwrap();
    let second = std::sync::Arc::get_mut(&mut extensions.list[1]).unwrap();
    let types = &mut second.registered.post_types;
    types.retain(|(name, _)| name != "ext_item");
    let request = loaded.request(&crate::tests::TestSite::new());
    let (found, assigned) = others::type_of(&request.0, "ext_item").unwrap().unwrap();
    assert_eq!(found.taxonomies.len(), 3);
    assert_eq!(assigned, []);
}

/// A post of another extension's type is written with that type's own
/// capabilities and the statuses its writes serve.
#[test]
fn a_post_of_a_registered_type_is_written_for_the_person() {
    let grants = crate::Grants {
        other_posts: strings(["post"]),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, site) = live_over(grants, test_site.clone());
    let state = store.data();
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(2);
    let own = || crate::OwnType {
        name: "product".into(),
        args: Value::Array(Vec::new()),
        taxonomies: Vec::new(),
        statuses: vec![crate::OwnStatus {
            name: "on_hold".into(),
            public: false,
            searched: false,
        }],
    };
    let insert = |postarr: &str| {
        let postarr = json(postarr).unwrap();
        others::insert_for(
            state,
            site.as_ref(),
            Some((own(), Vec::new())),
            postarr,
            "product",
        )
    };
    test_site.set_caps(&["create_posts", "edit_posts"]);
    assert_eq!(insert(r#"{"post_type":"product","post_title":"A"}"#), Ok(7));
    let pending = insert(r#"{"post_type":"product","post_status":"pending"}"#);
    assert!(matches!(pending, Err(SdkError::Invalid(_))), "{pending:?}");
    let held = insert(r#"{"post_type":"product","post_status":"on_hold"}"#);
    assert!(matches!(held, Err(SdkError::Invalid(_))), "{held:?}");
    let publish = insert(r#"{"post_type":"product","post_status":"publish"}"#);
    assert!(
        matches!(publish, Err(SdkError::Denied(why)) if why.contains("may not publish")),
        "publishing takes the type's own capability"
    );
    test_site.set_caps(&[]);
    // A type's own capabilities decide, not `edit_posts` of posts.
    let created = insert(r#"{"post_type":"product"}"#);
    assert!(
        matches!(created, Err(SdkError::Denied(_)) | Ok(_)),
        "{created:?}"
    );
    // No person in an action.
    let grants = crate::Grants {
        other_posts: strings(["post"]),
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_over(grants, crate::tests::TestSite::new());
    let post = json(r#"{"post_type":"post"}"#).unwrap();
    let insert = |post_type| others::insert(store.data(), post.clone(), post_type);
    let in_action = insert("post");
    assert!(
        matches!(&in_action, Err(SdkError::Denied(why)) if why.contains("not in an action")),
        "{in_action:?}"
    );
    assert!(matches!(insert("product"), Err(SdkError::Denied(_))));
    drop(request);
    let ended = SdkError::Failed("the request ended".into());
    assert_eq!(insert("post"), Err(ended));
}

/// A post of a type an active extension registered is written through that
/// registration, and one of a type none registered is refused.
#[test]
fn a_post_is_written_by_the_registration_of_its_type() {
    let grants = crate::Grants {
        other_posts: strings(["product", "review"]),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let mut loaded = crate::tests::load(&["other"], crate::Limits::default()).unwrap();
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let other = Arc::get_mut(&mut extensions.list[0]).unwrap();
    let (name, args) = ("product".to_string(), Value::Array(Vec::new()));
    let product = crate::extension::Registered::PostType(name.clone(), args.clone());
    other.registered.order.push(product);
    other.registered.post_types.push((name, args));
    let test_site = crate::tests::TestSite::new();
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(2);
    test_site.set_caps(&["edit_posts"]);
    let request = loaded.request(&test_site);
    let (mut store, _request, site) = live_over(grants, test_site.clone());
    store.data_mut().phase = Phase::Live {
        site,
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    let insert = |post_type: &str| {
        let postarr = format!(r#"{{"post_type":"{post_type}","post_title":"A"}}"#);
        others::insert(store.data(), json(&postarr).unwrap(), post_type)
    };
    assert_eq!(insert("product"), Ok(7));
    assert!(matches!(insert("review"), Err(SdkError::Invalid(_))));
}

/// `wp_update_post()` of a type of its own takes no author or terms, which
/// are given for another type's post alone.
#[test]
fn a_post_of_its_own_type_is_updated_without_an_author_or_terms() {
    let grants = crate::Grants {
        post_types: strings(["ext_item"]),
        ..crate::Grants::default()
    };
    let mut loaded = crate::tests::load(&["other"], crate::Limits::default()).unwrap();
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let own = &mut Arc::get_mut(&mut extensions.list[0]).unwrap().registered;
    let (name, args) = ("ext_item".to_string(), Value::Array(Vec::new()));
    let item = crate::extension::Registered::PostType(name.clone(), args.clone());
    own.order.push(item);
    own.post_types.push((name, args));
    let test_site = crate::tests::TestSite::new();
    let request = loaded.request(&test_site);
    let (mut store, _request, site) = live_over(grants, test_site.clone());
    store.data_mut().phase = Phase::Live {
        site,
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    let update = |postarr: &str| update_post(store.data(), postarr);
    for (field, postarr) in [
        ("post_author", r#"{"ID":7,"post_author":2}"#),
        ("tax_input", r#"{"ID":7,"tax_input":{"ext_kind":[1]}}"#),
    ] {
        let why = format!("{field} is not served");
        assert_eq!(update(postarr), Err(SdkError::Invalid(why)));
    }
    let written = || {
        let logged = test_site.logged().into_iter();
        logged
            .filter(|line| line.starts_with("update "))
            .collect::<Vec<_>>()
    };
    assert_eq!(written(), Vec::<String>::new());
    assert_eq!(update(r#"{"ID":7,"post_title":"T"}"#), Ok(70));
    let kept = r#"update {"ID":7,"post_title":"T"} of ext_item ["ext_kind", "ext_cat", "ext_odd"]"#;
    assert_eq!(written(), [kept]);
}

/// A search that names no type fails with the reading of the types there are,
/// rather than searching none.
#[test]
fn a_search_fails_with_the_types_it_asks_for() {
    let test_site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(crate::Grants::default(), test_site.clone());
    test_site.set_option("ext_types", "fail");
    let searched = query(store.data(), r#"{"s":"a"}"#);
    let failed = searched.map(|found| found.posts.len());
    assert!(matches!(failed, Err(SdkError::Failed(_))), "{failed:?}");
}

/// The terms of a post of another extension's type: of the taxonomies that
/// extension registered for it, each named to be read and assigned, where
/// the person may assign them.
#[test]
fn the_terms_of_another_extension_are_assigned_where_named() {
    let taxonomy = |name: &str, args: &str| {
        let taxonomy = crate::extension::Taxonomy {
            name: name.into(),
            object_types: vec!["product".into()],
            args: json(args).unwrap(),
        };
        (name.to_string(), ported(&taxonomy, (&["product"], &[])))
    };
    let taxonomies = vec![
        taxonomy("brand", r#"{"hierarchical":true}"#),
        taxonomy("label", r#"{"capabilities":{"assign_terms":"label_it"}}"#),
        taxonomy("odd", r#"{"update_count_callback":"none"}"#),
        taxonomy("unread", "{}"),
        taxonomy("unnamed", "{}"),
    ];
    let grants = crate::Grants {
        other_posts: strings(["product"]),
        post_writes: strings(["rest"]),
        read_taxonomies: strings(["brand", "label", "odd", "unnamed", "score"]),
        assign_taxonomies: strings(["brand", "label", "odd", "unread", "score"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, site) = live_over(grants, test_site.clone());
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(2);
    let insert = |tax_input: &str| {
        let own = crate::OwnType {
            name: "product".into(),
            args: Value::Array(Vec::new()),
            taxonomies: Vec::new(),
            statuses: Vec::new(),
        };
        let postarr = json(&format!(
            r#"{{"post_type":"product","tax_input":{tax_input}}}"#
        ))
        .unwrap();
        let of = Some((own, taxonomies.clone()));
        others::insert_for(store.data(), site.as_ref(), of, postarr, "product")
    };
    let sent = |tax_input: &str| {
        assert_eq!(insert(tax_input), Ok(7), "{tax_input}");
        let note = test_site.logged().pop().unwrap();
        note.split(" terms: ").last().unwrap().to_string()
    };
    let note = sent(r#"{"brand":[3,0,4],"label":"a, b"}"#);
    assert!(
        note.contains("brand") && note.contains("hierarchical: true"),
        "{note}"
    );
    assert!(
        note.contains("Int(3)") && !note.contains("Int(0), Int(0)"),
        "{note}"
    );
    assert!(
        !note.contains("label"),
        "not assignable by the person: {note}"
    );
    test_site.set_caps(&["label_it"]);
    assert!(sent(r#"{"label":"a, b"}"#).contains("label"));
    let refused = |tax_input: &str| insert(tax_input).unwrap_err();
    for name in ["score", "none", "category"] {
        let why = refused(&format!(r#"{{"{name}":[1]}}"#));
        assert_eq!(
            why,
            SdkError::Invalid(format!("tax_input {name} is not served"))
        );
    }
    for (name, list) in [("unread", "read"), ("unnamed", "assign")] {
        let why = refused(&format!(r#"{{"{name}":[1]}}"#));
        assert!(
            matches!(&why, SdkError::Denied(why) if why.contains(&format!("[taxonomies] {list}"))),
            "{name}: {why:?}"
        );
    }
    assert!(matches!(refused(r#"{"odd":[1]}"#), SdkError::Failed(_)));
    assert!(matches!(
        refused(r#"{"brand":[[1]]}"#),
        SdkError::Invalid(_)
    ));
    let list = |most: usize| format!(r#"{{"brand":[{}]}}"#, vec!["1"; most].join(","));
    assert!(matches!(refused(&list(101)), SdkError::Invalid(why) if why.contains("at most 100")));
    assert_eq!(insert(&list(100)), Ok(7));
}

/// A page is made in a person's form post once the extension checked a nonce
/// they sent; the REST API let its user in by then.
#[test]
fn a_page_is_made_after_the_person_s_nonce() {
    let grants = crate::Grants {
        other_posts: strings(["post", "page"]),
        post_writes: strings(["rest", "page", "admin"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(grants, test_site.clone());
    test_site.set_user(2);
    test_site.set_caps(&["edit_posts", "edit_pages"]);
    let insert = |post_type: &str| {
        let postarr = format!(r#"{{"post_type":"{post_type}","post_title":"A"}}"#);
        insert_post(store.data(), &postarr)
    };
    let made = |kind: &str| {
        test_site.set_option("ext_serving", kind);
        insert("page").map_err(|why| format!("{why:?}"))
    };
    // Nor in the hooks before the REST API checked its nonce.
    for kind in ["page", "admin", "rest"] {
        assert!(
            made(kind)
                .unwrap_err()
                .contains("after a nonce they sent passed")
        );
    }
    assert_eq!(insert("post"), Ok(7));
    test_site.set_option("ext_vouched", "1");
    assert_eq!(made("rest"), Ok(7));
    test_site.delete_option("ext_vouched").unwrap();
    // Another extension's check and another person's nonce are not theirs.
    request.0.vouch(1, 2);
    request.0.vouch(0, 9);
    assert!(made("admin").is_err());
    request.0.vouch(0, 2);
    for kind in ["page", "admin"] {
        assert_eq!(made(kind), Ok(7));
    }
}

/// A post of another type is changed for a signed in person in a request,
/// only where its type is named to be changed and that person could change it.
#[test]
fn a_post_of_another_type_is_changed_for_the_person() {
    let grants = |change: &[&str]| crate::Grants {
        other_posts: strings(["post", "page", "secret"]),
        change_posts: strings_of(change),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants(&["post", "secret"]), test_site.clone());
    let state = store.data();
    let update = |postarr: &str| update_post(state, postarr);
    let denied = |found: Result<u64, SdkError>, why: &str| {
        assert!(
            matches!(&found, Err(SdkError::Denied(said)) if said.contains(why)),
            "{found:?}"
        );
    };
    let title = r#"{"ID":1,"post_title":"T"}"#;
    // In an action, and of a type that is not named, it is none of its own.
    denied(update(title), "post type post is not in the manifest");
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(0);
    denied(update(title), "no one is signed in");
    assert!(matches!(
        remove_post(state, 1, Removal::Trash),
        Err(SdkError::Denied(_))
    ));
    test_site.set_user(2);
    denied(
        update(r#"{"ID":45,"post_title":"T"}"#),
        "post type page is not in the manifest",
    );
    // What the person may not edit answers as no post does, even when
    // `post_type` differs.
    assert_eq!(update(title), Ok(0));
    assert_eq!(update(r#"{"ID":1,"post_type":"page"}"#), Ok(0));
    assert_eq!(remove_post(state, 1, Removal::Trash), Ok(false));
    // The person's right was asked, and nothing was written.
    assert!(test_site.logged().iter().all(|line| line == "may edit"));
    test_site.set_caps(&["edit_post"]);
    assert_eq!(update(title), Ok(70));
    let note = test_site.logged().pop().unwrap();
    assert!(
        note.contains(r#"update {"ID":1,"post_title":"T"} as SavedPost"#),
        "{note}"
    );
    assert!(note.contains("publish: false"), "{note}");
    for lifted in [
        r#""post_status":"publish""#,
        r#""post_password":null"#,
        r#""post_date":null"#,
    ] {
        denied(
            update(&format!(r#"{{"ID":1,{lifted}}}"#)),
            "may not publish",
        );
    }
    assert!(matches!(
        update(r#"{"ID":1,"post_type":"page"}"#),
        Err(SdkError::Invalid(why)) if why.contains("the post's own")
    ));
    assert_eq!(
        update(r#"{"ID":1,"post_type":"post","tax_input":{"category":[3]}}"#),
        Ok(70)
    );
    assert!(
        test_site
            .logged()
            .pop()
            .unwrap()
            .contains("category: Some([3])")
    );
    // A post in the trash is restored first.
    test_site.set_option("ext_status", "trash");
    assert!(matches!(update(title), Err(SdkError::Invalid(why)) if why.contains("in the trash")));
    // The status a post has is not a change of it.
    test_site.set_option("ext_status", "publish");
    assert_eq!(update(r#"{"ID":1,"post_status":"publish"}"#), Ok(70));
    test_site.set_option("ext_status", "odd");
    assert_eq!(update(r#"{"ID":1,"post_status":"odd"}"#), Ok(70));
    // They may edit it, so the refusal tells them nothing new.
    let removed = remove_post(state, 1, Removal::Trash);
    assert!(matches!(&removed, Err(SdkError::Denied(why)) if why.contains("may not delete")));
    test_site.set_caps(&["delete_post"]);
    for removal in [Removal::Trash, Removal::Untrash, Removal::Delete(true)] {
        assert_eq!(remove_post(state, 1, removal), Ok(true));
        assert_eq!(
            test_site.logged().pop().unwrap(),
            format!("{removal:?} 1 of post")
        );
    }
    // A type no active extension registers is not a type to write.
    assert!(matches!(
        remove_post(state, 3, Removal::Trash),
        Err(SdkError::Invalid(_))
    ));
    test_site.set_caps(&["edit_post"]);
    assert!(matches!(update(r#"{"ID":3}"#), Err(SdkError::Invalid(_))));
    // A page is restored for the person too, outside an activation.
    let site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants(&["page"]), site.clone());
    site.set_option("ext_serving", "rest");
    site.set_user(2);
    site.set_caps(&["delete_post"]);
    assert_eq!(remove_post(store.data(), 45, Removal::Untrash), Ok(true));
    assert_eq!(site.logged(), ["Untrash 45 of page"]);
}

/// The terms of a copy's source, of a type read for the person alone, are
/// read where that person may edit it, and answer as for no post elsewhere.
#[test]
fn the_terms_of_a_source_are_read_for_who_may_edit_it() {
    let grants = |other: &[&str]| crate::Grants {
        other_posts: strings_of(other),
        read_taxonomies: strings(["brand"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants(&["secret"]), test_site.clone());
    let terms = |state: &State, id: i64| {
        let args = vec![Value::Int(id), Value::String(b"brand".to_vec())];
        context_get(state, "get_the_terms".into(), args)
    };
    let answered = |readable| Ok(Value::Array(vec![(Key::Int(0), Value::Bool(readable))]));
    let none = Ok(Value::Bool(false));
    let state = store.data();
    test_site.set_caps(&["edit_post"]);
    test_site.set_user(2);
    assert_eq!(terms(state, 3), none, "in an action");
    test_site.set_option("ext_serving", "admin");
    assert_eq!(terms(state, 3), answered(true));
    // A type read for anyone, and no post, are left to the site.
    for id in [1, 0, 12] {
        assert_eq!(terms(state, id), answered(false), "{id}");
    }
    assert_eq!(terms(state, 99), Err(failed(crate::tests::FAIL.into())));
    test_site.set_caps(&[]);
    assert_eq!(terms(state, 3), none, "a person who may not edit it");
    test_site.set_caps(&["edit_post"]);
    test_site.set_user(0);
    assert_eq!(terms(state, 3), none, "a visitor");
    let (store, _request, _site) = live_over(grants(&["page"]), test_site.clone());
    assert_eq!(terms(store.data(), 3), answered(false), "not named");
    let (store, _request, _site) = live_over(grants(&[]), test_site);
    assert_eq!(
        terms(store.data(), 99),
        answered(false),
        "no grant, no read"
    );
}

/// The terms, authors and meta of a copy are bounded, and a source's reads
/// need the grant.
#[test]
fn the_terms_of_a_copy_are_bounded() {
    let grants = crate::Grants {
        other_posts: strings(["post"]),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants, test_site.clone());
    let state = store.data();
    test_site.set_option("ext_serving", "rest");
    test_site.set_user(2);
    let many: Vec<String> = (1..=101).map(|n| n.to_string()).collect();
    let postarr = format!(
        r#"{{"post_type":"post","tax_input":{{"category":[{}]}}}}"#,
        many.join(",")
    );
    assert!(matches!(
        insert_post(state, &postarr),
        Err(SdkError::Invalid(why)) if why.contains("at most 100")
    ));
    let author = r#"{"post_type":"post","post_author":[1]}"#;
    assert!(matches!(
        insert_post(state, author),
        Err(SdkError::Invalid(_))
    ));
    let thumbnail = r#"{"post_type":"post","meta_input":{"_thumbnail_id":[1]}}"#;
    assert!(matches!(
        insert_post(state, thumbnail),
        Err(SdkError::Invalid(_))
    ));
    assert_eq!(read_grants(state, "get_post", &[]), Ok(()));
    let children = [Value::Int(0), Value::String(b"category".to_vec())];
    let denied = read_grants(state, "get_term_children", &children);
    assert!(matches!(denied, Err(SdkError::Denied(_))), "{denied:?}");
    // Without any grant for another type the source is not read.
    let none = crate::Grants::default();
    let (store, _request, _site) = live_over(none, crate::tests::TestSite::new());
    let denied = read_grants(store.data(), "get_post", &[]);
    assert!(matches!(denied, Err(SdkError::Denied(why)) if why.contains("other_posts")));
    let denied = read_grants(store.data(), "get_post_custom_keys", &[]);
    assert!(matches!(denied, Err(SdkError::Denied(_))));
}

/// The host's work on shortcodes is the call's time, and no more content is
/// read than may be made.
#[test]
#[cfg_attr(
    all(target_os = "macos", target_arch = "x86_64"),
    ignore = "Rosetta's thread clock reads too low for a timeout (ADR 0022)"
)]
fn shortcodes_are_bounded_and_timed() {
    let ms = Duration::from_millis;
    let budget = |ran| crate::limits::bounded(ms(ran));
    let expand =
        |state: &mut State, content: &str| do_shortcode(state, &Value::String(content.into())).ok();
    let grants = crate::Grants::default;
    let (mut store, _request, _site) = live_over(grants(), crate::tests::TestSite::new());
    crate::host::begin(&mut store, budget(500));
    let done = Value::String(b"done busy".to_vec());
    assert_eq!(expand(store.data_mut(), "busy"), Some(Ok(done)));
    let used = store.data().meter.used();
    assert!(used.wall >= ms(20) && used.ran < ms(400), "{used:?}");
    assert!(used.ran > ms(2), "{used:?}");
    let most = "a".repeat(MAX_EXPANDED);
    let made = expand(store.data_mut(), &most);
    assert!(matches!(made, Some(Err(SdkError::Failed(why))) if why.contains("over 8 MiB")));
    let read = expand(store.data_mut(), &format!("{most}a"));
    assert!(matches!(read, Some(Err(SdkError::Invalid(why))) if why.contains("at most 8 MiB")));
    let list = do_shortcode(store.data_mut(), &Value::Array(Vec::new())).ok();
    assert!(matches!(list, Some(Err(SdkError::Invalid(_)))));
    crate::host::begin(&mut store, budget(1));
    assert_eq!(expand(store.data_mut(), "busy"), None);
    store.data_mut().phase = Phase::Init;
    let init = expand(store.data_mut(), "x");
    assert!(matches!(init, Some(Err(_))));
}

/// `do_blocks()` needs `render_blocks`, and has the bounds of the shortcodes.
#[test]
fn blocks_are_rendered_for_a_grant_within_bounds() {
    let budget = |ms| crate::limits::bounded(Duration::from_millis(ms));
    let grants = crate::Grants::default();
    let (mut store, _request, _site) = live_over(grants, crate::tests::TestSite::new());
    let denied = do_blocks(store.data_mut(), b"busy".to_vec()).ok();
    assert!(matches!(denied, Some(Err(SdkError::Denied(why))) if why.contains("render_blocks")));
    let grants = crate::Grants {
        render_blocks: true,
        ..crate::Grants::default()
    };
    let (mut store, _request, _site) = live_over(grants, crate::tests::TestSite::new());
    crate::host::begin(&mut store, budget(500));
    let mut render = |text: &str| do_blocks(store.data_mut(), text.into()).ok();
    let done = Value::String(b"done busy".to_vec());
    assert_eq!(render("busy"), Some(Ok(done)));
    let most = "a".repeat(MAX_EXPANDED);
    let made = render(&most);
    assert!(matches!(made, Some(Err(SdkError::Failed(why))) if why.contains("over 8 MiB")));
    let read = render(&format!("{most}a"));
    assert!(matches!(read, Some(Err(SdkError::Invalid(why))) if why.contains("at most 8 MiB")));
}

/// A call has no more than the request's other calls left it, those still
/// running included.
#[test]
fn a_call_has_what_the_others_left() {
    let ms = |ms| crate::limits::bounded(Duration::from_millis(ms));
    let grants = crate::Grants::default();
    let (mut store, _request, _site) = live_over(grants, crate::tests::TestSite::new());
    let spent = crate::clock::Spent::default();
    store.data_mut().meter.adds_to(spent.clone());
    store.data_mut().whole = ms(60);
    crate::host::begin(&mut store, ms(50));
    assert_eq!(store.data().all_left(), ms(50));
    spent.add(ms(45));
    assert_eq!(store.data().all_left(), ms(15));
    spent.add(ms(45));
    assert_eq!(store.data().all_left(), ms(0));
}

/// A comment's check refuses with a status of 400 or more, also through an
/// action an extension fires inside it.
#[test]
fn a_comment_is_not_refused_with_a_low_status_by_another_name() {
    let site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(crate::Grants::default(), site);
    let die = |status| wp_die(store.data(), ("m".into(), "t".into(), status));
    let load = "load-tools_page_ext";
    request.0.entered(load, false);
    assert!(matches!(die(403), Err(SdkError::Denied(_))));
    request.0.entered("pre_comment_on_post", true);
    request.0.entered(load, false);
    assert!(matches!(die(399), Err(SdkError::Invalid(why)) if why.contains("400 to 599")));
    assert_eq!(die(400), Ok(()));
}

/// A post with a password is read to copy it under `[database] personal`
/// alone, as a copy without it would show what it protects.
#[test]
fn a_protected_post_is_not_read_to_copy_without_the_grant() {
    let grants = |personal| crate::Grants {
        other_posts: strings(["post"]),
        database: crate::Tables {
            personal,
            ..crate::Tables::default()
        },
        ..crate::Grants::default()
    };
    let read = |personal, password: &str| {
        let site = crate::tests::TestSite::new();
        site.set_option("ext_copied_password", password);
        let (mut store, _request, _site) = live_over(grants(personal), site);
        let args = vec![Value::Int(1)];
        let read = context_get(store.data_mut(), "get_post".into(), args);
        read.map(|post| post.get_str("post_password").cloned())
    };
    let password = |text: &str| Ok(Some(Value::String(text.into())));
    assert!(matches!(
        read(false, "secret"),
        Err(SdkError::Denied(why)) if why.contains("[database] personal")
    ));
    assert_eq!(read(true, "secret"), password("secret"));
    assert_eq!(read(false, ""), password(""));
}

/// What reaches the site of a copy is exact: the IDs of its categories and
/// featured image, its tags, and what the person's registered type names.
#[test]
fn the_terms_and_the_image_of_a_copy_reach_the_site_exactly() {
    let grants = crate::Grants {
        other_posts: strings(["post", "page"]),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let test_site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(grants, test_site.clone());
    let state = store.data();
    test_site.set_option("ext_serving", "rest");
    test_site.set_option("ext_vouched", "1");
    test_site.set_user(2);
    let sent = |postarr: &str| {
        assert_eq!(insert_post(state, postarr), Ok(7), "{postarr}");
        let notes = test_site.logged();
        let note = notes.last().unwrap();
        note.split(" as ").last().unwrap().to_string()
    };
    let tags = |text: &str| format!("tags: Some({:?})", text.as_bytes());
    let note =
        sent(r#"{"post_type":"post","tax_input":{"category":[3,"5",0,""],"post_tag":["a","b"]}}"#);
    assert!(note.contains("category: Some([3, 5])"), "{note}");
    assert!(note.contains(&tags("a,b")), "{note}");
    let note = sent(r#"{"post_type":"post","tax_input":{"post_tag":"x, y"}}"#);
    assert!(note.contains("category: None"), "{note}");
    assert!(note.contains(&tags("x, y")), "{note}");
    let note = sent(r#"{"post_type":"post","tax_input":{"category":[]}}"#);
    assert!(note.contains("category: Some([])"), "{note}");
    let note = sent(r#"{"post_type":"post","meta_input":{"_thumbnail_id":"49"}}"#);
    assert!(note.contains("post_type: \"post\""), "{note}");
    assert_eq!(
        insert_post(
            state,
            r#"{"post_type":"post","meta_input":{"_thumbnail_id":49}}"#
        ),
        Ok(7)
    );
    for bad in [
        r#""49x""#, r#""049""#, r#""""#, "0", "-49", "45", "404", "1.5", "[49]",
    ] {
        let postarr = format!(r#"{{"post_type":"post","meta_input":{{"_thumbnail_id":{bad}}}}}"#);
        let found = insert_post(state, &postarr);
        assert!(
            matches!(found, Err(SdkError::Invalid(_))),
            "{bad}: {found:?}"
        );
    }
    for bad in [r#"["x"]"#, "[-3]", r#"["03"]"#, "[1.5]", "[[3]]"] {
        let postarr = format!(r#"{{"post_type":"post","tax_input":{{"category":{bad}}}}}"#);
        let found = insert_post(state, &postarr);
        assert!(
            matches!(found, Err(SdkError::Invalid(_))),
            "{bad}: {found:?}"
        );
    }
    // Exactly 100 terms are served; one more is not.
    let hundred: Vec<String> = (1..=100).map(|n| n.to_string()).collect();
    let postarr = format!(
        r#"{{"post_type":"post","tax_input":{{"category":[{}]}}}}"#,
        hundred.join(",")
    );
    assert_eq!(insert_post(state, &postarr), Ok(7));
    // A tag list names texts without commas; a page takes no terms and a tax
    // other than the two is not served on a post.
    let page = r#"{"post_type":"page","tax_input":{"post_tag":["a"]}}"#;
    test_site.set_caps(&["edit_pages"]);
    assert!(matches!(
        insert_post(state, page),
        Err(SdkError::Invalid(_))
    ));
    test_site.set_caps(&[]);
    let post = r#"{"post_type":"post","tax_input":{"genre":["a"]}}"#;
    assert!(matches!(
        insert_post(state, post),
        Err(SdkError::Invalid(_))
    ));
    let tag = r#"{"post_type":"post","tax_input":{"post_tag":[""," ","b"]}}"#;
    let note = sent(tag);
    assert!(note.contains(&tags(" ,b")), "{note}");
    // A named type that no extension registered is not a type to write.
    let grants = crate::Grants {
        other_posts: strings(["product"]),
        post_writes: strings(["rest"]),
        ..crate::Grants::default()
    };
    let site = crate::tests::TestSite::new();
    site.set_option("ext_serving", "rest");
    site.set_user(2);
    let (store, _request, _site) = live_over(grants, site);
    let unknown = insert_post(store.data(), r#"{"post_type":"product"}"#);
    assert!(matches!(unknown, Err(SdkError::Invalid(why)) if why.contains("another extension")));
}

/// A store in `init` granted `post` and `page` meta boxes, of a manifest
/// declaring `gone` too.
fn box_store() -> wasmtime::Store<State> {
    let grants = crate::Grants {
        meta_boxes: strings(["post", "page"]),
        ..crate::Grants::default()
    };
    let declared = crate::Grants {
        meta_boxes: strings(["post", "page", "gone"]),
        ..crate::Grants::default()
    };
    withheld_in_init(grants, declared)
}

type Box10 = (String, String, u32, Vec<String>, String, String);

/// The arguments of `add-meta-box`.
fn meta_box(id: &str, screens: &[&str], context: &str, priority: &str) -> Box10 {
    let screens = screens.iter().map(|name| (*name).to_string()).collect();
    (
        id.into(),
        "T".into(),
        3,
        screens,
        context.into(),
        priority.into(),
    )
}

/// A meta box is registered as given, an empty context and priority as
/// `add_meta_box()`'s defaults; each post type becomes a box of its own, one
/// the site withheld is dropped and one undeclared is denied.
#[test]
fn meta_boxes_are_registered_per_post_type() {
    let mut store = box_store();
    let state = store.data_mut();
    let both = meta_box("a", &["post", "page", "post"], "", "");
    assert_eq!(add_meta_box(state, both), Ok(()));
    let events = &state.registered.meta_box_events;
    let seen: Vec<_> = events
        .iter()
        .map(|event| match event {
            BoxEvent::Add(added) => (
                added.id.as_str(),
                added.screen.as_str(),
                added.context.as_str(),
                added.priority.as_str(),
            ),
            BoxEvent::Remove { .. } => ("", "", "", ""),
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("a", "post", "advanced", "default"),
            ("a", "page", "advanced", "default")
        ]
    );
    // Withheld: answered as made, nothing registered.
    let withheld = meta_box("b", &["gone"], "side", "high");
    assert_eq!(add_meta_box(state, withheld), Ok(()));
    assert_eq!(state.registered.meta_box_events.len(), 2);
    let undeclared = meta_box("b", &["other"], "side", "high");
    assert_eq!(
        add_meta_box(state, undeclared),
        Err(SdkError::Denied(
            "post type other is not in the manifest's [admin] meta_boxes".into()
        ))
    );
}

/// A box has a plain ID that is none of core's, a title, a context and a
/// priority `add_meta_box()` takes, and one to eight post types.
#[test]
fn a_bad_meta_box_is_refused() {
    let mut store = box_store();
    let state = store.data_mut();
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let id = "a meta box has an id of letters, digits, _ and -, and none of core's";
    for bad in [
        "",
        "a b",
        "submitdiv",
        "postcustom",
        "tagsdiv-ext",
        "revisionsdiv",
    ] {
        let refused = add_meta_box(state, meta_box(bad, &["post"], "", ""));
        assert_eq!(refused, invalid(id), "{bad}");
    }
    let mut untitled = meta_box("a", &["post"], "", "");
    untitled.1 = String::new();
    let why = "a meta box has a title of at most 1024 bytes";
    assert_eq!(add_meta_box(state, untitled), invalid(why));
    let mut long = meta_box("a", &["post"], "", "");
    long.1 = "t".repeat(1025);
    assert_eq!(add_meta_box(state, long), invalid(why));
    let mut kept = meta_box("a", &["post"], "", "");
    kept.1 = "t".repeat(1024);
    assert_eq!(add_meta_box(state, kept), Ok(()));
    assert_eq!(
        add_meta_box(state, meta_box("b", &["post"], "bottom", "")),
        invalid("a meta box's context is normal, side or advanced")
    );
    assert_eq!(
        add_meta_box(state, meta_box("b", &["post"], "", "first")),
        invalid("a meta box's priority is high, core, default or low")
    );
    let screens = "a meta box is on one to eight post types";
    for bad in [&[][..], &["Post"], &["a/b"], &[""], &["p"; 9]] {
        let refused = add_meta_box(state, meta_box("b", bad, "", ""));
        assert_eq!(refused, invalid(screens), "{bad:?}");
    }
    let long = "p".repeat(21);
    let refused = add_meta_box(state, meta_box("b", &[&long], "", ""));
    assert_eq!(refused, invalid(screens));
}

/// A box is on up to eight post types, and a post type's key is lower case
/// letters, digits, `_` and `-`, up to 20.
#[test]
fn a_meta_box_takes_eight_post_types_and_their_plain_keys() {
    let names = ["a_b", "c-d", "e1", "p", "q", "r", "s", "t", "u"];
    let named = || crate::Grants {
        meta_boxes: strings(names),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(named(), named());
    let state = store.data_mut();
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let screens = "a meta box is on one to eight post types";
    assert_eq!(
        add_meta_box(state, meta_box("a", &names[..8], "", "")),
        Ok(())
    );
    assert_eq!(
        add_meta_box(state, meta_box("b", &names, "", "")),
        invalid(screens)
    );
    let long = "x".repeat(20);
    let granted = crate::Grants {
        meta_boxes: strings([long.as_str(), "_-"]),
        ..crate::Grants::default()
    };
    let mut store = withheld_in_init(granted.clone(), granted);
    let state = store.data_mut();
    assert_eq!(
        add_meta_box(state, meta_box("c", &[&long, "_-"], "", "")),
        Ok(())
    );
    let mut store = box_store();
    let state = store.data_mut();
    let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let remove = |state: &mut State, names: &[&str]| {
        remove_meta_box(state, ("a".into(), list(names), "side".into()))
    };
    assert_eq!(remove(state, &names[..8]), Ok(()));
    assert_eq!(remove(state, &names), invalid(screens));
    assert_eq!(remove(state, &["post", "Page"]), invalid(screens));
    assert_eq!(remove(state, &[]), invalid(screens));
    assert_eq!(remove(state, &[long.as_str(), "_-", "0"]), Ok(()));
    assert_eq!(remove(state, &[&"x".repeat(21)]), invalid(screens));
    assert_eq!(remove(state, &["a b"]), invalid(screens));
    assert_eq!(remove(state, &[""]), invalid(screens));
}

/// An extension adds at most 16 boxes, counted by ID: the same ID on more
/// post types or added again is one.
#[test]
fn meta_boxes_are_counted_by_id() {
    let mut store = box_store();
    let state = store.data_mut();
    for n in 0..16 {
        let added = add_meta_box(state, meta_box(&format!("b{n}"), &["post", "page"], "", ""));
        assert_eq!(added, Ok(()), "{n}");
    }
    assert_eq!(
        add_meta_box(state, meta_box("b3", &["post"], "side", "")),
        Ok(())
    );
    assert_eq!(
        add_meta_box(state, meta_box("b16", &["post"], "", "")),
        Err(SdkError::Invalid(
            "an extension adds at most 16 meta boxes".into()
        ))
    );
}

/// `remove-meta-box` is recorded for each post type, with a plain ID and a
/// context core knows, and counts no box.
#[test]
fn meta_boxes_are_removed_by_id_and_context() {
    let mut store = box_store();
    let state = store.data_mut();
    let screens = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    let removed = remove_meta_box(
        state,
        ("a".into(), screens(&["post", "page"]), "side".into()),
    );
    assert_eq!(removed, Ok(()));
    let [
        BoxEvent::Remove {
            screen, context, ..
        },
        BoxEvent::Remove { screen: page, .. },
    ] = &state.registered.meta_box_events[..]
    else {
        panic!("{:?}", state.registered.meta_box_events.len());
    };
    assert_eq!(
        (screen.as_str(), context.as_str(), page.as_str()),
        ("post", "side", "page")
    );
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    assert_eq!(
        remove_meta_box(state, ("a b".into(), screens(&["post"]), "side".into())),
        invalid("a meta box has an id and a context of normal, side or advanced")
    );
    assert_eq!(
        remove_meta_box(state, ("a".into(), screens(&["post"]), "".into())),
        invalid("a meta box has an id and a context of normal, side or advanced")
    );
    assert_eq!(
        remove_meta_box(state, ("a".into(), Vec::new(), "side".into())),
        invalid("a meta box is on one to eight post types")
    );
}

/// Meta boxes are added in `init` or while the editor's `add_meta_boxes`
/// callbacks run, and in no other request.
#[test]
fn meta_boxes_are_refused_outside_their_hooks() {
    let grants = crate::Grants {
        meta_boxes: strings(["post"]),
        ..crate::Grants::default()
    };
    let (mut store, request, _site) = live_store(grants);
    let state = store.data_mut();
    let denied = Err(SdkError::Denied(
        "added in init, or on add_meta_boxes, add_meta_boxes_{$post_type}, do_meta_boxes or dbx_post_advanced".into(),
    ));
    assert_eq!(
        add_meta_box(state, meta_box("a", &["post"], "", "")),
        denied
    );
    let screens = vec!["post".to_string()];
    assert_eq!(
        remove_meta_box(state, ("a".into(), screens, "side".into())),
        denied
    );
    drop(request);
    assert_eq!(
        add_meta_box(state, meta_box("a", &["post"], "", "")),
        Err(SdkError::Failed("the request ended".into()))
    );
}

/// While the main query's hooks run, a global conditional tag is the
/// query's; the site answers before and after.
#[test]
fn a_conditional_tag_is_the_main_query_s_while_its_hooks_run() {
    use crate::main_query::MainQuery;
    let (store, request, _site) = live_store(crate::Grants::default());
    let is = |name: &str| context_is(store.data(), name.into(), Vec::new());
    assert_eq!((is("is_home"), is("is_search")), (Ok(true), Ok(false)));
    let flags = ["is_search".to_string()].into();
    let query = MainQuery::new(Default::default(), flags, Default::default());
    *request.0.main_query.lock().unwrap() = Some(query);
    assert_eq!((is("is_home"), is("is_search")), (Ok(false), Ok(true)));
    *request.0.main_query.lock().unwrap() = None;
    assert_eq!(is("is_home"), Ok(true));
}

/// The search leaves the list of a type the extension registered, never
/// another's, also where the extension set the type to its own.
#[test]
fn a_list_s_search_is_its_own_extension_s() {
    use crate::main_query::MainQuery;
    let grants = crate::Grants {
        post_types: strings(["ext_item"]),
        ..crate::Grants::default()
    };
    let mut loaded = crate::tests::load(&["other"], crate::Limits::default()).unwrap();
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let own = &mut Arc::get_mut(&mut extensions.list[0]).unwrap().registered;
    let (name, args) = ("ext_item".to_string(), Value::Array(Vec::new()));
    let item = crate::extension::Registered::PostType(name.clone(), args.clone());
    own.order.push(item);
    own.post_types.push((name, args));
    let test_site = crate::tests::TestSite::new();
    let request = loaded.request(&test_site);
    let (mut store, _request, site) = live_over(grants, test_site.clone());
    store.data_mut().phase = Phase::Live {
        site,
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let set = |name: &str, value: &str| {
        main_query::set(store.data(), name, crossed(&text(value)).unwrap())
    };
    let answered = SdkError::Denied("answered on pre_get_posts only".into());
    assert_eq!(set("s", ""), Err(answered));
    request.0.entered("pre_get_posts", true);
    let list = |of: &str| {
        let vars = [("post_type".to_string(), text(of)), ("s".into(), text("a"))];
        let query = MainQuery::new(vars.into(), Default::default(), Default::default());
        *request.0.main_query.lock().unwrap() = Some(query);
    };
    list("ext_item");
    assert_eq!(set("s", ""), Ok(()));
    list("ext_other");
    assert_eq!(set("post_type", "ext_item"), Ok(()));
    let other = "post type ext_other is not in the manifest";
    assert_eq!(set("s", ""), Err(SdkError::Denied(other.into())));
}

/// A privacy policy text is suggested on `admin_init` or after it, once for
/// the same name and text, neither empty, within the bounds.
#[test]
fn a_policy_text_is_suggested_from_admin_init_on() {
    use hyscribe_model::hooks::Dispatch as _;
    let (store, request, _site) = live_store(crate::Grants::default());
    let state = store.data();
    let add = |name: &str, text: &str| add_policy_content(state, (name.into(), text.into()));
    let early = Err(SdkError::Denied(
        "a policy text is suggested in hs-admin, from admin_init on".into(),
    ));
    assert_eq!(add("A", "a"), early);
    request.0.entered("admin_menu", true);
    assert_eq!(add("A", "a"), early);
    request.0.entered("admin_init", true);
    for (name, text) in [("A", "a"), ("A", "a"), ("", "b"), ("B", ""), ("A", "b")] {
        assert_eq!(add(name, text), Ok(()));
    }
    let two = |name: &str, text: &str| (name.to_string(), text.to_string());
    assert_eq!(request.policy_content(), [two("A", "a"), two("A", "b")]);
    let long = Err(SdkError::Invalid(
        "a policy text has a name of at most 1024 bytes and is at most 64 KiB".into(),
    ));
    let (name, text) = ("n".repeat(MAX_TITLE), "t".repeat(MAX_POLICY));
    assert_eq!(add(&name, &text), Ok(()));
    assert_eq!(add(&format!("{name}n"), "t"), long);
    assert_eq!(add("N", &format!("{text}t")), long);
    for n in 3..64 {
        assert_eq!(add("Many", &n.to_string()), Ok(()));
    }
    let full = "a request takes at most 64 policy texts";
    assert_eq!(add("Many", "more"), Err(SdkError::Invalid(full.into())));
    // One it holds already is no more.
    assert_eq!(add("A", "a"), Ok(()));
    assert_eq!(request.policy_content().len(), 64);
}

/// After `admin_init` ran, a policy text is taken in any later action.
#[test]
fn a_policy_text_is_suggested_after_admin_init() {
    use hyscribe_model::hooks::{Dispatch, count_unattached, scoped};
    let (store, request, _site) = live_store(crate::Grants::default());
    let request = Arc::new(request);
    let dispatch: Arc<dyn Dispatch> = request.clone();
    scoped(&dispatch, || count_unattached("admin_init", Vec::new));
    let added = add_policy_content(store.data(), ("A".into(), "a".into()));
    assert_eq!(added, Ok(()));
    assert_eq!(request.policy_content().len(), 1);
}

/// On `admin_init` and as a core screen loads a redirect stays on the site: a
/// host the site approved counts on the other hooks that redirect only.
#[test]
fn admin_init_and_core_screens_redirect_to_no_approved_host() {
    let grants = crate::Grants {
        redirect_hosts: ["pay.example".to_string()].into(),
        ..crate::Grants::default()
    };
    for (hook, approved) in [
        ("admin_init", false),
        ("load-edit.php", false),
        ("load-tools_page_ext", true),
        ("wp_ajax_x.php", true),
    ] {
        let (store, request, _site) = live_store(grants.clone());
        request.0.entered(hook, true);
        let (to, by) = ("https://pay.example/x".to_string(), "Ext".to_string());
        assert_eq!(
            redirect(store.data(), (to.clone(), 302, by.clone())),
            Ok(())
        );
        let answer = crate::request::Answer::Redirect(to, 302, by, approved);
        assert_eq!(request.answer(), Some(answer), "{hook}");
    }
}

/// A download follows the nonce on an extension's own page, and never comes
/// from a core screen, which has not asked its own capability yet.
#[test]
fn a_core_screen_serves_no_download() {
    let grants = crate::Grants {
        serve_folders: ["downloads".to_string()].into(),
        ..crate::Grants::default()
    };
    for (hook, own) in [("load-edit.php", false), ("load-tools_page_ext", true)] {
        let site = crate::tests::TestSite::new();
        let (store, request, _site) = live_over(grants.clone(), site.clone());
        request.0.entered(hook, true);
        // A hook the extension fires within it changes nothing.
        request.0.entered("load-own", false);
        site.set_user(1);
        request.0.vouch(0, 1);
        let file = ("downloads/a.pdf".into(), "a.pdf".into(), None, false);
        let sent = serve(store.data(), file);
        match own {
            true => assert_eq!(sent, Ok(())),
            false => assert!(
                matches!(&sent, Err(SdkError::Denied(why)) if why.contains("own page")),
                "{sent:?}"
            ),
        }
        assert_eq!(request.answer().is_some(), own);
    }
}

/// A download from an extension's own page follows a nonce the request sent,
/// checked by that extension for the current user: one the extension made
/// and checked in the same call, another extension's check or another
/// user's is not enough.
#[test]
fn a_download_follows_a_nonce_the_request_sent() {
    let grants = crate::Grants {
        serve_folders: ["downloads".to_string()].into(),
        ..crate::Grants::default()
    };
    let refused = Err(SdkError::Denied(
        "a download from an admin page follows a nonce the request sent".into(),
    ));
    for sent in [false, true] {
        let site = crate::tests::TestSite::new();
        site.set_user(1);
        let nonce = site.create_nonce("ext-files", None);
        if sent {
            let field = Key::String(b"_wpnonce".to_vec());
            *crate::tests::held(&site.superglobals) = Arc::new(crate::site::Superglobals {
                request: Value::Array(vec![(field, Value::String(nonce.as_bytes().to_vec()))]),
                ..Default::default()
            });
        }
        let (store, request, _site) = live_over(grants.clone(), site.clone());
        request.0.entered("load-tools_page_ext", true);
        let file = || ("downloads/a.pdf".into(), "a.pdf".into(), None, false);
        // Another extension's check, or one of another user's, counts for none.
        request.0.vouch(1, 1);
        request.0.vouch(0, 2);
        assert_eq!(serve(store.data(), file()), refused);
        assert_eq!(verified(store.data(), &nonce, "ext-files"), 1);
        let served = serve(store.data(), file());
        assert_eq!(served == Ok(()), sent, "{served:?}");
        assert_eq!(request.answer().is_some(), sent);
    }
}

/// A Help tab or sidebar is set in the load action of the extension's own
/// page only, never in `init`.
#[test]
fn help_is_refused_outside_a_load_action() {
    let (mut store, _request, _site) = live_store(crate::Grants::default());
    let state = store.data_mut();
    let denied = Err(SdkError::Denied("answered on load-* only".into()));
    let tab = ("a".to_string(), "T".to_string(), "C".to_string(), 10);
    assert_eq!(add_help_tab(state, tab), denied);
    assert_eq!(set_help(state, None, Some("S".into())), denied);
    // A tab PHP drops is dropped before the hook is asked.
    let nameless = (String::new(), "T".to_string(), "C".to_string(), 10);
    assert_eq!(add_help_tab(state, nameless), denied);
    let long = ("a".to_string(), "T".repeat(1025), "C".to_string(), 10);
    assert_eq!(
        add_help_tab(state, long),
        Err(SdkError::Invalid(
            "a help tab's title is at most 1024 bytes".into()
        ))
    );
}

/// A help tab and the sidebar take up to 64 KiB, a title up to 1024 bytes,
/// and a tab with no id or title, or one PHP reads as none, is dropped.
#[test]
fn help_is_bounded_and_drops_a_tab_with_no_id_or_title() {
    let (store, request, _site) =
        live_over(crate::Grants::default(), crate::tests::TestSite::new());
    let state = store.data();
    request.0.entered("load-tools_page_ext", true);
    request.loading_page(0);
    let tab = |content: usize| HelpTab {
        id: "a".into(),
        title: "T".into(),
        content: "x".repeat(content),
        priority: 10,
    };
    let big = Err(SdkError::Invalid("help is at most 64 KiB of markup".into()));
    assert_eq!(set_help(state, Some(tab(MAX_HELP)), None), Ok(()));
    assert_eq!(set_help(state, Some(tab(MAX_HELP + 1)), None), big);
    assert_eq!(set_help(state, None, Some("s".repeat(MAX_HELP))), Ok(()));
    assert_eq!(set_help(state, None, Some("s".repeat(MAX_HELP + 1))), big);
    let (tabs, sidebar) = request.help();
    assert_eq!((tabs.len(), sidebar.len()), (1, MAX_HELP));
    let add =
        |id: &str, title: &str| add_help_tab(state, (id.into(), title.into(), "C".into(), 10));
    assert_eq!(add("b", &"t".repeat(MAX_TITLE)), Ok(()));
    assert_eq!(
        add("b", &"t".repeat(MAX_TITLE + 1)),
        Err(SdkError::Invalid(
            "a help tab's title is at most 1024 bytes".into()
        ))
    );
    for (id, title) in [("", "T"), ("0", "T"), ("c", ""), ("c", "0")] {
        assert_eq!(add(id, title), Ok(()), "{id:?} {title:?}");
    }
    let (tabs, _) = request.help();
    let ids: Vec<_> = tabs.iter().map(|tab| tab.id.as_str()).collect();
    assert_eq!(ids, ["a", "b"]);
}

/// The fields of a save of the editor's meta boxes reach an extension with
/// boxes on the type only; every other read, and every other request, sees
/// them as posted.
#[test]
fn a_meta_box_save_is_read_by_the_extension_with_boxes_there() {
    let site = crate::tests::TestSite::new();
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let posted = Value::Array(vec![(key("f"), Value::String(b"v".to_vec()))]);
    *crate::tests::held(&site.superglobals) = Arc::new(crate::site::Superglobals {
        post: posted,
        ..Default::default()
    });
    let granted = crate::Grants {
        meta_boxes: strings(["post"]),
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_over(granted, site.clone());
    let read = |state: &State| superglobal(state, Global::Post);
    assert_eq!(read(store.data()), Ok("{\"f\":\"v\"}".into()));
    request.saving_meta_boxes("post");
    assert_eq!(read(store.data()), Ok("{\"f\":\"v\"}".into()));
    request.saving_meta_boxes("page");
    assert_eq!(read(store.data()), Ok("[]".into()));
    let (store, request, _site) = live_over(crate::Grants::default(), site);
    request.saving_meta_boxes("post");
    assert_eq!(read(store.data()), Ok("[]".into()));
    assert_eq!(superglobal(store.data(), Global::Files), Ok("[]".into()));
}

/// A read of what two requests for one page may differ in marks the page;
/// one of its address, or of a form only a `POST` sends, does not.
#[test]
fn reads_alike_in_every_request_for_a_page_do_not_mark_it() {
    type Read = fn(&State) -> bool;
    let reads: [(Read, bool); 7] = [
        (|s| superglobal(s, Global::Post).is_ok(), false),
        (|s| superglobal(s, Global::Files).is_ok(), false),
        (|s| server(s, "REQUEST_URI").is_ok(), false),
        (|s| superglobal(s, Global::Get).is_ok(), true),
        (|s| superglobal(s, Global::Request).is_ok(), true),
        (|s| server(s, "REQUEST_METHOD").is_ok(), true),
        (|s| server(s, "HTTP_USER_AGENT").is_ok(), true),
    ];
    for (at, (read, marks)) in reads.into_iter().enumerate() {
        let site = crate::tests::TestSite::new();
        let granted = crate::Grants {
            client: true,
            ..crate::Grants::default()
        };
        let (store, _request, _site) = live_over(granted, site.clone());
        assert!(read(store.data()), "{at}");
        let marked = site.read_superglobals.load(Ordering::Relaxed);
        assert_eq!(marked, marks, "{at}");
    }
}

/// `add_post_type_support()` and `remove_post_type_support()` change a type
/// the extension registered, in `init`: not one of core's, one not yet
/// registered, a withheld one, a name that is none or too long, nor past
/// `init`.
#[test]
fn post_type_support_is_for_the_extension_s_own_types() {
    let names: Vec<String> = ["book".to_string()].into();
    let mut store = granting(&names);
    let state = store.data_mut();
    let call = |state: &mut State, name: &str, feature: &str, change| {
        post_type_support(state, (name.into(), feature.into()), change)
    };
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    let unregistered = invalid("post type book is not one this extension registered");
    assert_eq!(call(state, "book", "excerpt", Change::Add), unregistered);
    assert_eq!(
        register_post_type(state, ("book".into(), "{}".into())),
        Ok(())
    );
    assert_eq!(call(state, "book", "excerpt", Change::Add), Ok(()));
    assert_eq!(call(state, "book", "title", Change::Remove), Ok(()));
    let args = state.registered.post_types[0].1.as_array().unwrap();
    let kept = json_decode(br#"["editor","autosave","excerpt"]"#).unwrap();
    assert_eq!(lookup(args, "supports"), Some(&kept));
    assert_eq!(
        call(state, "book", "", Change::Add),
        invalid("Feature names must be between 1 and 40 characters in length.")
    );
    let long = "x".repeat(41);
    assert!(call(state, "book", &long, Change::Add).is_err());
    assert_eq!(call(state, "book", &"x".repeat(40), Change::Add), Ok(()));
    assert_eq!(
        call(state, "book", "autosave", Change::Remove),
        invalid("autosave is removed only from a type that does not support editor")
    );
    // Registered again, a type keeps its features, and these are counted.
    let again = |state: &mut State| {
        let args = r#"{"supports":["author"]}"#;
        register_post_type(state, ("book".into(), args.into()))
    };
    assert_eq!(again(state), Ok(()));
    let args = &state.registered.post_types[0].1;
    let kept = lookup(args.as_array().unwrap(), "supports").unwrap();
    let kept = kept.as_array().unwrap().iter();
    let kept: Vec<_> = kept.map(|(_, name)| name.to_php_string()).collect();
    assert!(kept.contains(&b"excerpt".to_vec()) && kept.contains(&b"author".to_vec()));
    while state.registered.again < MAX_AGAIN {
        assert_eq!(again(state), Ok(()));
    }
    let past = invalid(
        "an extension registers types and taxonomies again, and changes features, at most 256 times",
    );
    assert_eq!(again(state), past);
    assert_eq!(call(state, "book", "title", Change::Add), past);
    // Not the type of another, nor core's.
    let other = call(state, "magazine", "title", Change::Remove);
    assert!(matches!(other, Err(SdkError::Denied(_))), "{other:?}");
    let core = call(state, "post", "title", Change::Remove);
    assert!(matches!(core, Err(SdkError::Denied(_))), "{core:?}");
    // Past `init` nothing is registered.
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    state.phase = Phase::Live {
        site,
        shared: std::sync::Weak::new(),
        me: 0,
    };
    assert_eq!(
        call(state, "book", "title", Change::Add),
        Err(SdkError::Denied(IN_INIT.into()))
    );
    // A type the site withheld is dropped, its calls answered as made.
    let mut store = withheld_in_init(crate::Grants::default(), declared());
    let state = store.data_mut();
    assert_eq!(call(state, "t", "title", Change::Add), Ok(()));
    assert!(state.registered.post_types.is_empty());
}

/// The memory limit holds for all of a store's memories together, and the
/// table limit for all of its tables.
#[test]
fn memories_and_tables_are_bounded_together() {
    use wasmtime::ResourceLimiter;
    let mut store = in_init();
    let state = store.data_mut();
    let half = 1 << 19;
    assert!(state.memory_growing(0, half, None).unwrap());
    assert!(!state.memory_growing(0, half + 1, None).unwrap());
    assert!(state.over);
    // The refused one holds nothing, and a memory that grows counts once.
    assert!(state.memory_growing(0, half / 2, None).unwrap());
    assert!(!state.over);
    assert!(state.memory_growing(half / 2, half, None).unwrap());
    assert!(!state.memory_growing(half, half + 1, None).unwrap());
    assert!(state.table_growing(0, 6000, None).unwrap());
    assert!(!state.table_growing(0, 4001, None).unwrap());
    assert!(state.table_growing(6000, 10_000, None).unwrap());
    assert!(!state.table_growing(0, 1, None).unwrap());
    let counts = (state.instances(), state.tables(), state.memories());
    assert_eq!(counts, (256, 256, 16));
}

/// A chain is kept once a call however often it is asked for, one with no
/// step of others not at all, and its hook's name is bounded.
#[test]
fn chains_are_kept_once() {
    let loaded = crate::tests::load(&["ext", "ext-b"], crate::Limits::default()).unwrap();
    let request = loaded.request(&crate::tests::TestSite::new());
    let (mut store, _own, site) = live_store(crate::Grants::default());
    let state = store.data_mut();
    state.phase = Phase::Live {
        site,
        shared: Arc::downgrade(&request.0),
        me: 0,
    };
    let (token, links) = chain(state, "ext_chain".into()).unwrap();
    assert_eq!(chain(state, "ext_chain".into()), Ok((token, links)));
    assert_eq!(state.chains.len(), 1);
    let (other, _) = chain(state, "ext_action".into()).unwrap();
    assert_ne!(other, token);
    assert_eq!(state.chains.len(), 2);
    assert_eq!(
        chain(state, "none".into()).map(|(_, links)| links.len()),
        Ok(0)
    );
    assert_eq!(
        chain(state, "x".repeat(256)).map(|(_, links)| links.len()),
        Ok(0)
    );
    assert_eq!(state.chains.len(), 2);
    let long = SdkError::Invalid("a hook name is at most 256 bytes".into());
    assert_eq!(chain(state, "x".repeat(257)), Err(long));
    // Removing a callback between others' steps changes the chain's steps, so
    // asking again keeps a new token instead of returning the old steps.
    let hooks = request.0.extensions.list()[0].hooks();
    let own = |h: &&Hook| h.hook == "ext_chain" && h.priority == 20;
    let second = hooks.iter().find(own).unwrap();
    assert!(remove(state, ("ext_chain".into(), second.callback, 20)));
    let (merged, links) = chain(state, "ext_chain".into()).unwrap();
    assert_ne!(merged, token);
    assert_eq!(links.len(), 2);
    assert_eq!(state.chains.len(), 3);
    assert_eq!(chain(state, "ext_chain".into()), Ok((merged, links)));
    assert_eq!(state.chains.len(), 3);
    let arg = (crate::value::Kind::Text, 0, 0.0, "x".to_string());
    let ran = run_step(state, (merged, 0, vec![arg.clone()]), Fired::Step).unwrap();
    assert_eq!(ran.3, "x1@ext-b2@ext-b");
    // What a filter answers is not printed.
    let printed = run_step(state, (merged, 0, vec![arg]), Fired::PrintStep).unwrap();
    assert_eq!(printed.3, "");
}

#[test]
fn a_read_of_init_is_kept_once_and_bounded() {
    let mut store = granted_in_init();
    let state = store.data_mut();
    let read = |n: usize| InitRead::Option(format!("o{n}"), None);
    for n in 0..1024 {
        assert_eq!(keep_read(state, "o", read(n)), Ok(()));
        assert_eq!(keep_read(state, "o", read(n)), Ok(()));
    }
    assert_eq!(state.init_reads.len(), 1024);
    let full = || SdkError::Invalid("init reads at most 1024 options and transients".into());
    assert_eq!(get_option(state, "o"), Err(full()));
    assert_eq!(keep_read(state, "o", read(1024)), Err(full()));
    assert_eq!(keep_read(state, "o", read(1023)), Ok(()));
    let long = SdkError::Invalid("the name of what init reads is at most 256 bytes".into());
    assert_eq!(keep_read(state, &"o".repeat(257), read(0)), Err(long));
}

#[test]
fn the_keys_and_the_address_of_a_query_are_bounded() {
    let store = in_init();
    let get = |name: &str, keys: usize, uri: usize| {
        let keys = (0..keys).map(|n| (Key::Int(n as i64), Value::Int(1)));
        let args = vec![Value::Array(keys.collect()), Value::String(vec![b'a'; uri])];
        context_get(store.data(), name.into(), args).map(drop)
    };
    let keys = || SdkError::Invalid("the keys of a query holds at most 256 entries".into());
    let address = || SdkError::Invalid("a URL is at most 8 KiB".into());
    for name in ["add_query_arg", "remove_query_arg"] {
        assert_eq!(get(name, 256, 8192), Ok(()), "{name}");
        assert_eq!(get(name, 257, 1), Err(keys()), "{name}");
        assert_eq!(get(name, 1, 8193), Err(address()), "{name}");
    }
}

/// A request takes 2 MiB of calls about scripts and styles from an
/// extension, a short one counted as 1 KiB.
#[test]
fn asset_calls_are_bounded_together() {
    let (store, _request, _) = live_store(crate::Grants::default());
    let state = store.data();
    let held = || state.asset_code.load(Ordering::Relaxed);
    let is = || AssetCall::Is(AssetKind::Script, "h".into(), "enqueued".into());
    assert!(asset_call(state, is()).is_ok());
    assert_eq!(held(), 1024);
    let code = "x".repeat((2 << 20) - 2048 - 1);
    assert!(asset_site(state, &["h", &code]).is_ok());
    assert_eq!(held(), (2 << 20) - 1024);
    let full = || {
        SdkError::Invalid("a request takes at most 2097152 bytes of script and style calls, each counted as at least 1024".into())
    };
    assert_eq!(asset_code(state, &[&"x".repeat(1025)]), Err(full()));
    assert_eq!(asset_code(state, &["x"]), Ok(()));
    let script = || (AssetKind::Script, "h".to_string());
    let (kind, handle) = script();
    assert_eq!(
        asset_call(state, AssetCall::Dequeue(kind, handle)),
        Err(full())
    );
    let (kind, handle) = script();
    assert_eq!(
        asset_call(state, AssetCall::Deregister(kind, handle)),
        Err(full())
    );
    assert_eq!(asset_call(state, is()), Err(full()));
    assert_eq!(localize(state, "h".into(), "n".into(), "{}"), Err(full()));
    let module = (
        "m".into(),
        String::new(),
        Vec::new(),
        None,
        false,
        String::new(),
    );
    assert_eq!(register_module(state, module), Err(full()));
    assert_eq!(asset_site(state, &["h"]).err(), Some(full()));
}

/// A module's dependencies and version count with its name.
#[test]
fn a_script_module_counts_all_its_texts() {
    let (store, _request, _) = live_store(crate::Grants::default());
    let deps = vec![("d".repeat(1000), false), ("e".repeat(1000), true)];
    let version = Some("1".repeat(48));
    let module = (
        "m".into(),
        "a.js".into(),
        deps,
        version,
        false,
        String::new(),
    );
    assert_eq!(register_module(store.data(), module), Ok(()));
    assert_eq!(store.data().asset_code.load(Ordering::Relaxed), 2053);
}

#[test]
fn an_error_of_a_guest_is_cut_between_characters() {
    assert_eq!(crate::request::cut("é".repeat(2048)).len(), 4096);
    assert_eq!(
        crate::request::cut(format!("x{}", "é".repeat(2048))).len(),
        4095
    );
}

/// `init` is told the site's addresses and its own names, each address kept as
/// a read, and nothing on no site or past the bound.
#[test]
fn init_asks_for_addresses() {
    let mut store = granted_in_init();
    let state = store.data_mut();
    state.grants = Arc::new(crate::Grants {
        plugin_file: Some("ext/ext.php".into()),
        ..crate::Grants::default()
    });
    let text = |text: &str| Value::String(text.into());
    let ask = |state: &mut State, name: &str, args: &[Value]| {
        init_address(state, name.into(), args.to_vec())
    };
    let own = ask(state, "plugin_basename", &[]);
    assert_eq!(own, Ok(text("ext/ext.php")));
    let two = ask(state, "plugins_url", &[text("a"), text("b")]);
    assert!(matches!(two, Err(SdkError::Invalid(_))), "{two:?}");
    let none = SdkError::Failed("init loads on no site".into());
    assert_eq!(ask(state, "home_url", &[]), Err(none));
    let site: Arc<dyn Site> = crate::tests::TestSite::new();
    state.init_site = Some(site);
    let url = ask(state, "plugins_url", &[text("icon.svg")]).unwrap();
    assert_eq!(url, text("plugins_url(icon.svg,ext/ext.php)"));
    let args = vec![text("icon.svg"), text("ext/ext.php")];
    let call = ContextCall::Get("plugins_url".into(), args);
    assert_eq!(state.init_reads, [InitRead::Address(call, url)]);
    let failed = ask(state, "home_url", &[text("fail")]);
    assert!(matches!(failed, Err(SdkError::Failed(_))), "{failed:?}");
    let long = "x".repeat(MAX_ARGS - "home_url()".len());
    assert!(ask(state, "home_url", &[text(&long)]).is_ok());
    let over = ask(state, "home_url", &[text(&format!("{long}x"))]);
    let why = format!("an address is at most {MAX_ARGS} bytes");
    assert_eq!(over, Err(SdkError::Invalid(why)));
    state.init_reads.clear();
    let home = ask(state, "home_url", &[text("/a")]).unwrap();
    assert_eq!(home, text("home_url(/a)"));
    let call = ContextCall::Get("home_url".into(), vec![text("/a")]);
    assert_eq!(state.init_reads, [InitRead::Address(call, home)]);
    let asked = (crate::value::Kind::Text, 0, 0.0, "/a".to_string());
    let got = context_value(state, "home_url".into(), vec![asked]);
    let got = got.unwrap().0.map(|lifted| lifted.3);
    assert_eq!(got, Ok("home_url(/a)".to_string()));
    let read = |n: usize| InitRead::Option(format!("o{n}"), None);
    state.init_reads = (0..MAX_INIT_READS).map(read).collect();
    let full = ask(state, "home_url", &[]);
    assert!(matches!(full, Err(SdkError::Invalid(_))), "{full:?}");
}

/// Comments are limited in the filter of their query alone.
#[test]
fn comments_are_limited_in_their_query_s_filter_only() {
    let (mut store, _request, _site) = live_store(crate::Grants::default());
    let value = (crate::value::Kind::Text, 0, 0.0, "review".to_string());
    let args = ("comment_type".to_string(), "=".to_string(), value);
    let why = "answered on comments_clauses or comment_feed_where only";
    let denied = Err(SdkError::Denied(why.into()));
    assert_eq!(limit_comments(store.data_mut(), args), denied);
}

#[test]
fn a_comment_condition_is_kept_or_no_comment_matches() {
    use hyscribe_sqlcheck::clauses::{CommentColumn, CommentLimits, Compare, Operand, Scalar};

    let (mut store, request, _site) = live_store(crate::Grants::default());
    request.0.entered("comments_clauses", true);
    let limits = &request.0.comment_limits;
    let add = |state: &mut State, column: &str, compare: &str| {
        let value = (crate::value::Kind::Text, 0, 0.0, "review".to_string());
        limit_comments(state, (column.into(), compare.into(), value))
    };
    let state = store.data_mut();
    let column = "wp_comments.comment_type";
    let invalid = |why: &str| Err(SdkError::Invalid(why.into()));
    for (name, compare, why) in [
        (
            "comment_author_email",
            "=",
            "a column is one of the comments' or of their post's that are served",
        ),
        (column, "REGEXP", "an unknown comparison"),
        (column, "IN", "IN takes a list"),
    ] {
        *lock(limits) = CommentLimits::default();
        assert_eq!(add(state, column, "!="), Ok(()));
        let key = CommentColumn::Comment("comment_type");
        let review = Operand::One(Scalar::Text("review".into()));
        assert_eq!(
            lock(limits).conditions(),
            &[(key, Compare::NotEqual, review)]
        );
        assert_eq!(add(state, name, compare), invalid(why));
        assert_eq!(*lock(limits), CommentLimits::nothing());
    }
    *lock(limits) = CommentLimits::default();
    for _ in 0..64 {
        assert_eq!(add(state, column, "="), Ok(()));
    }
    assert_eq!(lock(limits).conditions().len(), 64);
    let full = invalid("a query of comments takes at most 64 conditions");
    assert_eq!(add(state, column, "="), full);
    assert_eq!(*lock(limits), CommentLimits::nothing());
}

#[test]
fn a_comment_filter_without_a_table_prefix_lists_nothing() {
    let site = crate::tests::TestSite::new();
    site.set_option("ext_sql", "prefix");
    let (mut store, request, _site) = live_over(crate::Grants::default(), site);
    request.0.entered("comment_feed_where", true);
    let value = (crate::value::Kind::Text, 0, 0.0, "review".to_string());
    let args = ("comment_type".into(), "=".into(), value);
    let failed = Err(SdkError::Failed(crate::tests::FAIL.into()));
    assert_eq!(limit_comments(store.data_mut(), args), failed);
    assert!(lock(&request.0.comment_limits).is_nothing());
}

/// An answer to a query loop's filter names the meta keys and taxonomies its
/// manifest reads, in lists as long as a query's.
#[test]
fn a_loop_s_changed_arguments_are_granted_and_bounded() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let grants = crate::Grants::default();
    let answered = |answer: &str| loop_vars(&grants, &json("{}"), &json(answer));
    assert_eq!(answered("5"), Ok(()));
    assert_eq!(answered(r#"{"post_type":"post","post__in":[1]}"#), Ok(()));
    let other = answered(r#"{"tax_query":[{"taxonomy":"other","terms":[1]}]}"#);
    assert!(matches!(other, Err(SdkError::Denied(_))), "{other:?}");
    let meta = answered(r#"{"meta_query":[[{"key":"k"}]]}"#);
    assert!(matches!(meta, Err(SdkError::Denied(_))), "{meta:?}");
    assert_eq!(answered(r#"{"meta_key":""}"#), Ok(()));
    let named = answered(r#"{"meta_key":"k"}"#);
    assert!(matches!(named, Err(SdkError::Denied(_))), "{named:?}");
    let ids = vec!["1"; crate::MAX_QUERY_LIST + 1].join(",");
    let long = answered(&format!(r#"{{"post__in":[{ids}]}}"#));
    assert!(matches!(long, Err(SdkError::Invalid(_))), "{long:?}");
}

/// What the block or an earlier extension put in a query loop's arguments is
/// left as it is or taken out without a grant, never changed, added to or
/// sorted by.
#[test]
fn a_loop_s_arguments_of_others_are_left_or_granted() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let given = r#"{"post_type":"post","orderby":"date","order":"DESC","tax_query":{"relation":"AND","0":[{"taxonomy":"theirs","terms":[1]}]},"meta_query":[{"key":"_theirs","value":"1"}],"meta_key":"_also","meta_value":"1"}"#;
    let reads = crate::Grants {
        read_meta: ["_theirs".into(), "_also".into()].into(),
        read_taxonomies: ["theirs".into()].into(),
        ..crate::Grants::default()
    };
    let none = crate::Grants::default();
    let told = |names: &[&str], to: Option<&str>| {
        let mut args = json(given).as_array().unwrap().to_vec();
        for name in names {
            args.retain(|(key, _)| *key != Key::String((*name).into()));
            args.extend(to.map(|to| (Key::String((*name).into()), json(to))));
        }
        let answer = Value::Array(args);
        assert_eq!(
            loop_vars(&reads, &json(given), &answer),
            Ok(()),
            "{names:?}"
        );
        loop_vars(&none, &json(given), &answer)
    };
    let changed = |name: &str, to: &str| told(&[name], Some(to));
    assert_eq!(changed("post_type", r#""page""#), Ok(()));
    assert_eq!(changed("posts_per_page", "3"), Ok(()));
    for (name, to) in [
        // Other terms, then the same under another relation.
        ("tax_query", r#"[{"taxonomy":"theirs","terms":[2]}]"#),
        (
            "tax_query",
            r#"{"relation":"OR","0":[{"taxonomy":"theirs","terms":[1]}]}"#,
        ),
        ("meta_query", r#"[{"key":"_theirs","value":"2"}]"#),
        ("meta_value", r#""2""#),
        ("meta_compare", r#""NOT EXISTS""#),
        ("meta_type", r#""SIGNED""#),
        ("meta_compare_key", r#""=""#),
        ("meta_type_key", r#""BINARY""#),
        ("orderby", r#""meta_value""#),
        ("order", r#""ASC""#),
    ] {
        let told = changed(name, to);
        assert!(matches!(told, Err(SdkError::Denied(_))), "{name}: {told:?}");
    }
    // Without the first clause, `meta_value` sorts by the next one's values.
    let next = told(&["meta_key", "meta_value"], None);
    assert!(matches!(next, Err(SdkError::Denied(_))), "{next:?}");
    let meta = ["meta_query", "meta_key", "meta_value"];
    assert_eq!(told(&meta, None), Ok(()));
    assert_eq!(told(&["tax_query"], None), Ok(()));
}

/// A store's objects are arrays at every depth, but for an empty one.
#[test]
fn a_store_s_objects_are_arrays() {
    let data = json_decode_objects(br#"{"a":{"7":{}}}"#).unwrap();
    let empty = Value::Object {
        class: b"stdClass".to_vec(),
        properties: Vec::new(),
    };
    let inner = Value::Array(vec![(Key::Int(7), empty)]);
    let stored = Value::Array(vec![(Key::String(b"a".to_vec()), inner)]);
    assert_eq!(store_data(data), Some(stored));
    assert_eq!(store_data(Value::Int(1)), None);
}

/// The own tables drop and change where the grant and the checks say so:
/// in activation and an upgrade, else for a signed in person whose nonce and
/// capability this extension checked, before any statement.
#[test]
fn own_tables_change_where_the_checks_passed() {
    let grants = |alter| crate::Grants {
        database: crate::Tables {
            own: strings(["log"]),
            alter,
            ..crate::Tables::default()
        },
        ..crate::Grants::default()
    };
    let site = crate::tests::TestSite::new();
    let (mut store, request, _site) = live_over(grants(true), site.clone());
    let state = store.data_mut();
    let alter = |state: &mut State| alter_table(state, "ALTER TABLE wp_log DROP KEY a");
    let denied = |done: Result<(), SdkError>, why: &str| match done {
        Err(SdkError::Denied(said)) => assert!(said.contains(why), "{said}"),
        done => panic!("{why}: {done:?}"),
    };
    const UNCHECKED: &str = "a nonce and a capability";
    for lifecycle in [Lifecycle::Activate, Lifecycle::Upgrade] {
        state.lifecycle = Some(lifecycle);
        assert_eq!(alter(state), Ok(()));
        assert_eq!(drop_table(state, "log"), Ok(()));
    }
    let done = ["alter {\"log\"} ALTER TABLE wp_log DROP KEY a", "drop log"];
    assert_eq!(site.logged(), [done, done].concat());
    denied(drop_table(state, "other"), "[database] own");
    for lifecycle in [Lifecycle::Deactivate, Lifecycle::Uninstall] {
        state.lifecycle = Some(lifecycle);
        denied(alter(state), UNCHECKED);
    }
    assert_eq!(drop_table(state, "log"), Ok(()));
    // An action's hooks and the cron, then a request.
    state.lifecycle = None;
    site.set_user(1);
    request.0.vouch(0, 1);
    request.0.allow(0);
    denied(alter(state), UNCHECKED);
    site.set_option("ext_serving", "admin");
    assert_eq!(alter(state), Ok(()));
    assert_eq!(drop_table(state, "log"), Ok(()));
    site.set_user(2);
    denied(alter(state), UNCHECKED);
    denied(drop_table(state, "log"), UNCHECKED);
    site.set_option("ext_serving", "rest");
    denied(alter(state), UNCHECKED);
    site.set_option("ext_vouched", "1");
    assert_eq!(alter(state), Ok(()));
    site.set_user(0);
    denied(alter(state), UNCHECKED);
    site.set_option("ext_serving", "page");
    request.0.vouch(0, 0);
    denied(alter(state), UNCHECKED);
    site.set_user(1);
    // What the site refuses, and its time.
    let not_one = alter_table(state, "DROP TABLE wp_log");
    assert!(matches!(not_one, Err(SdkError::Invalid(_))));
    state.altering = MAX_ALTERING - Duration::from_nanos(1);
    assert_eq!(alter(state), Ok(()));
    // The change is given what is left of it.
    assert_eq!(
        site.option("ext_alter_time"),
        Some(Value::String(b"1ns".to_vec()))
    );
    state.altering = MAX_ALTERING;
    assert!(matches!(alter(state), Err(SdkError::Failed(why)) if why.contains("too long")));
    state.altering = Duration::ZERO;
    // In a longer call, ALTER TABLE is bounded by the call's remaining time.
    let budget = crate::limits::bounded(Duration::from_millis(500));
    crate::host::begin(&mut store, budget);
    let state = store.data_mut();
    let pool = crate::long_calls::Pool::default();
    let sent = crate::Superglobals {
        server: vec![("REMOTE_ADDR".into(), b"192.0.2.1".to_vec())],
        ..crate::Superglobals::default()
    };
    state.long_call = crate::long_calls::Call::new(&pool, &sent);
    assert_eq!(alter(state), Ok(()));
    let time = site.option("ext_alter_time").unwrap().to_php_string();
    let shown = String::from_utf8_lossy(&time);
    assert!(!time.ends_with(b"60s"), "{shown}");
    state.altering = MAX_ALTERING - Duration::from_nanos(1);
    assert_eq!(alter(state), Ok(()));
    let expected = Some(Value::String(b"1ns".to_vec()));
    assert_eq!(site.option("ext_alter_time"), expected);
    state.long_call = None;
    state.altering = Duration::ZERO;
    // A save's hooks or an open transaction, whoever's; not in an upgrade.
    site.set_option("ext_unsettled", "1");
    let unsettled = "no save and no transaction open";
    denied(alter(state), unsettled);
    denied(drop_table(state, "log"), unsettled);
    state.lifecycle = Some(Lifecycle::Upgrade);
    assert_eq!(alter(state), Ok(()));
    state.lifecycle = None;
    site.delete_option("ext_unsettled").unwrap();
    state.queried = true;
    assert!(matches!(alter(state), Err(SdkError::Invalid(why)) if why.contains("first statement")));
    // A capability alone, and no grant.
    let (mut store, request, _site) = live_over(grants(true), site.clone());
    request.0.allow(0);
    denied(alter(store.data_mut()), UNCHECKED);
    let (mut store, request, _site) = live_over(grants(true), site.clone());
    request.0.vouch(0, 1);
    denied(alter(store.data_mut()), UNCHECKED);
    site.set_option("ext_serving", "rest");
    denied(alter(store.data_mut()), UNCHECKED);
    let (mut store, _request, _site) = live_over(grants(false), site.clone());
    store.data_mut().lifecycle = Some(Lifecycle::Activate);
    denied(alter(store.data_mut()), "[database] alter");
    denied(drop_table(store.data_mut(), "log"), "[database] alter");
    // In `init` no request is there to have checked anything.
    let (mut store, _request, _site) = live_over(grants(true), site);
    store.data_mut().phase = Phase::Init;
    let init = Err(SdkError::Failed(IN_REQUEST.into()));
    assert_eq!(alter(store.data_mut()), init);
}

/// The time the changes take is kept.
#[test]
fn the_time_of_a_change_is_kept() {
    let site = crate::tests::TestSite::new();
    let (mut store, _request, _site) = live_over(crate::Grants::default(), site);
    let state = store.data_mut();
    let slow = |_: &State| std::thread::sleep(Duration::from_millis(5));
    altering(state, slow);
    let once = state.altering;
    assert!(once >= Duration::from_millis(5));
    altering(state, slow);
    assert!(state.altering >= once + Duration::from_millis(5));
}

#[test]
fn a_page_callback_can_enqueue_media_but_an_unrelated_hook_cannot() {
    let site = crate::tests::TestSite::new();
    let (store, request, _site) = live_over(crate::Grants::default(), site.clone());
    assert_eq!(enqueue_media(store.data(), Some(7)), Ok(()));
    request.0.entered("admin_init", true);
    let why = "answered on admin_enqueue_scripts or load-* only";
    assert_eq!(
        enqueue_media(store.data(), None),
        Err(SdkError::Denied(why.into()))
    );
    assert_eq!(site.logged(), ["media Some(7)"]);
}

/// The media scripts are asked for in a request, not in `init`.
#[test]
fn media_scripts_are_not_enqueued_in_init() {
    let site = crate::tests::TestSite::new();
    let (mut store, _request, _site) = live_over(crate::Grants::default(), site);
    store.data_mut().phase = Phase::Init;
    let init = Err(SdkError::Failed(IN_REQUEST.into()));
    assert_eq!(enqueue_media(store.data(), None), init);
}

/// A customizer type's name and templates, and an entry's id and changes,
/// stay within their bounds before anything else is looked at.
#[test]
fn the_customizer_s_registrations_are_bounded() {
    let site = crate::tests::TestSite::new();
    let (store, _request, _site) = live_over(crate::Grants::default(), site);
    let state = store.data();
    let bounded =
        |what: &str, max: usize| Err(SdkError::Invalid(format!("{what} is at most {max} bytes")));
    let core = || TypeTemplates::Core("default".into());
    let long = "x".repeat(MAX_NAME + 1);
    let kind = CustomizeKind::Control;
    assert_eq!(
        customize_type(state, (kind, long.clone()), core()),
        bounded("a customizer type's name", MAX_NAME)
    );
    let big = TypeTemplates::Own(vec!["x".repeat(MAX_ARGS + 1)]);
    assert_eq!(
        customize_type(state, (kind, "own".into()), big),
        bounded("a customizer type's template", MAX_ARGS)
    );
    assert_eq!(
        customize_change(state, (kind, long, "{}".into())),
        bounded("a customizer entry's id", MAX_NAME)
    );
    let args = " ".repeat(MAX_ARGS + 1);
    assert_eq!(
        customize_change(state, (kind, "x".into(), args)),
        bounded("a customizer entry's arguments", MAX_ARGS)
    );
}

/// Without `[admin] scripts`, on an hs-admin screen, its own scripts, script
/// modules, localized data and Customizer templates are refused; a style
/// goes on, and off a screen, or with the item, every one goes on.
#[test]
fn own_scripts_on_admin_screens_need_admin_scripts() {
    fn is_refused<T>(answer: &Result<T, SdkError>) -> bool {
        let refused = crate::grants::ADMIN_SCRIPTS_REFUSED;
        matches!(answer, Err(SdkError::Denied(message)) if message == refused)
    }
    let asset = |kind: AssetKind| Asset {
        kind,
        handle: "ext-own".into(),
        src: "own.js".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    let module = || {
        let deps: Vec<(String, bool)> = Vec::new();
        (
            "ext-mod".into(),
            "mod.js".into(),
            deps,
            None,
            false,
            String::new(),
        )
    };
    let own = || TypeTemplates::Own(vec!["<# if ( data.a ) { #>a<# } #>".into()]);
    for (granted, screen) in [(false, true), (false, false), (true, true)] {
        let site = crate::tests::TestSite::new();
        site.screen.store(screen, Ordering::Relaxed);
        let grants = crate::Grants {
            admin_scripts: granted,
            ..crate::Grants::default()
        };
        let (store, _request, _site) = live_over(grants, site);
        let state = store.data();
        let held = !granted && screen;
        let script = register_asset(state, asset(AssetKind::Script));
        assert_eq!(is_refused(&script), held, "{script:?}");
        let style = register_asset(state, asset(AssetKind::Style));
        assert!(!is_refused(&style), "{style:?}");
        let moduled = register_module(state, module());
        assert_eq!(is_refused(&moduled), held, "{moduled:?}");
        let localized = localize(state, "ext-own".into(), "extOwn".into(), "{}");
        assert_eq!(is_refused(&localized), held, "{localized:?}");
        let typed = customize_type(state, (CustomizeKind::Control, "own".into()), own());
        assert_eq!(is_refused(&typed), held, "{typed:?}");
        let core = TypeTemplates::Core("default".into());
        let plain = customize_type(state, (CustomizeKind::Control, "plain".into()), core);
        assert!(!is_refused(&plain), "{plain:?}");
        assert_eq!(own_script(state, AssetKind::Style), Ok(()));
    }
}

/// A screen is told apart from another by each of its parts.
#[test]
fn screens_compare_and_print() {
    let screen = CurrentScreen {
        id: "edit-page".into(),
        base: "edit".into(),
        action: String::new(),
        post_type: "page".into(),
        taxonomy: String::new(),
        is_block_editor: true,
    };
    assert_eq!(screen.clone(), screen);
    let other = CurrentScreen {
        is_block_editor: false,
        ..screen.clone()
    };
    assert_ne!(screen, other);
    assert!(format!("{screen:?}").contains("edit-page"));
}

#[test]
fn comment_cookies_can_be_removed_and_restored_only_at_ten() {
    use hyscribe_model::hooks::Dispatch;

    let hook = "set_comment_cookies";
    let function = "wp_set_comment_cookies";
    let grants = crate::Grants {
        actions: strings([hook]),
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_store(grants);
    let change = |priority, remove| {
        core_filter(
            store.data(),
            (hook.into(), function.into(), priority),
            remove,
        )
    };
    assert!(matches!(change(9, true), Err(SdkError::Invalid(_))));
    assert_eq!(change(10, true), Ok(true));
    assert!(request.core_removed(hook, function, 10));
    assert_eq!(change(10, true), Ok(false));
    assert_eq!(change(10, false), Ok(true));
    assert!(!request.core_removed(hook, function, 10));
}

/// The image block's lightbox is a filter of `render_block_core/image` at 15,
/// taken off and put back as a filter, at that priority only.
#[test]
fn the_image_lightbox_is_a_filter_at_15() {
    use hyscribe_model::hooks::Dispatch;

    let hook = "render_block_core/image";
    let function = "block_core_image_render_lightbox";
    let grants = crate::Grants {
        filters: strings([hook]),
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_store(grants);
    let change = |priority, remove| {
        core_filter(
            store.data(),
            (hook.into(), function.into(), priority),
            remove,
        )
    };
    assert!(matches!(change(10, true), Err(SdkError::Invalid(_))));
    assert_eq!(change(15, true), Ok(true));
    assert!(request.core_removed(hook, function, 15));
    assert_eq!(change(15, true), Ok(false));
    assert_eq!(change(15, false), Ok(true));
    assert!(!request.core_removed(hook, function, 15));
}

#[test]
fn the_site_icon_is_on_wp_head_at_99() {
    use hyscribe_model::hooks::Dispatch;

    let grants = crate::Grants {
        actions: strings(["wp_head"]),
        ..crate::Grants::default()
    };
    let (store, request, _site) = live_store(grants);
    let change = |priority, remove| {
        core_filter(
            store.data(),
            ("wp_head".into(), "wp_site_icon".into(), priority),
            remove,
        )
    };
    assert!(matches!(change(98, true), Err(SdkError::Invalid(_))));
    assert_eq!(change(99, true), Ok(true));
    assert!(request.core_removed("wp_head", "wp_site_icon", 99));
    assert_eq!(change(99, false), Ok(true));
    assert!(!request.core_removed("wp_head", "wp_site_icon", 99));
}
