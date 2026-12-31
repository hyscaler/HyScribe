// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::Dispatch;
use hyscribe_phpser::Value;
use hyscribe_testkit::unhex;

use super::*;

#[test]
fn registered_meta_caps_follow_the_posts_author_and_status() {
    let args = json_decode(
        br#"{"capability_type":"book","map_meta_cap":true,"capabilities":{
            "edit_post":"change_one","read_post":"see_one","delete_post":"remove_one",
            "edit_others_posts":"change_others","read_private_posts":"see_hidden",
            "publish_posts":"release"
        }}"#,
    )
    .unwrap();
    let caps = json_decode(
        br#"{"change_others":true,"edit_private_books":true,"see_hidden":true,
        "delete_books":true,"release":true,"change_one":true}"#,
    )
    .unwrap();
    let data = Fixture {
        users: vec![(1, hyscribe_phpser::encode(&caps))],
        posts: [(1, 1), (2, 2)]
            .map(|(id, author)| CapPost {
                id,
                author,
                status: "private".into(),
                post_type: "book".into(),
                parent: 0,
            })
            .to_vec(),
        ..Fixture::default()
    };
    let mut user = User::load(&data, "wp_", 1);
    user.register_post_type("book", TypeCaps::registered(&args));
    for (cap, mine, theirs) in [
        ("edit_post", false, true),
        ("change_one", false, true),
        ("read_post", false, true),
        ("see_one", false, true),
        ("delete_post", true, false),
        ("remove_one", true, false),
        ("publish_post", true, true),
    ] {
        assert_eq!(user.has_cap(&data, cap, &[Value::Int(1)]), mine, "{cap}");
        assert_eq!(user.has_cap(&data, cap, &[Value::Int(2)]), theirs, "{cap}");
    }
    assert!(!user.has_cap(&data, "change_one", &[]));
    let mut direct = User::load(&data, "wp_", 1);
    let args = json_decode(br#"{"capabilities":{"edit_post":"change_one"}}"#).unwrap();
    direct.register_post_type("book", TypeCaps::registered(&args));
    assert!(direct.has_cap(&data, "change_one", &[]));
    assert!(direct.has_cap(&data, "edit_post", &[Value::Int(1)]));
    assert!(!direct.has_cap(&data, "delete_post", &[Value::Int(1)]));
}

/// The data `reference/capabilities/golden.sh` inserted and rolled back.
#[derive(Default)]
struct Fixture {
    options: Vec<(String, Vec<u8>)>,
    users: Vec<(u64, Vec<u8>)>,
    posts: Vec<CapPost>,
    post_meta: Vec<(u64, String, Vec<u8>)>,
    comments: Vec<(u64, u64)>,
    terms: Vec<(u64, String)>,
    constants: Vec<String>,
    own: Option<(String, OwnCaps)>,
}

impl CapabilityData for Fixture {
    fn own_taxonomy_caps(&self, taxonomy: &str) -> Option<OwnCaps> {
        let (name, caps) = self.own.as_ref()?;
        (name == taxonomy).then(|| caps.clone())
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let found = self.options.iter().rev().find(|(n, _)| n == name);
        found.map(|(_, value)| value.clone())
    }
    fn user_meta(&self, user_id: u64, key: &str) -> Option<Vec<u8>> {
        let found = self.users.iter().find(|(id, _)| *id == user_id);
        found
            .filter(|_| key == "wp_capabilities")
            .map(|(_, caps)| caps.clone())
    }
    fn user_exists(&self, user_id: u64) -> bool {
        self.users.iter().any(|(id, _)| *id == user_id) && user_id != 999_999
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        self.posts.iter().find(|post| post.id == id).cloned()
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        let found = self.post_meta.iter().find(|(p, k, _)| *p == id && k == key);
        found.map(|(_, _, value)| value.clone())
    }
    fn comment_post(&self, id: u64) -> Option<u64> {
        self.comments
            .iter()
            .find(|(c, _)| *c == id)
            .map(|(_, post)| *post)
    }
    fn constant(&self, name: &str) -> bool {
        self.constants.iter().any(|c| c == name)
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        self.terms
            .iter()
            .find(|(t, _)| *t == id)
            .map(|(_, taxonomy)| taxonomy.clone())
    }
}

/// Every check of `reference/capabilities/golden.sh`; changing code or files
/// is denied, but for installing plugins with `EXTENSION_BROWSER_INSTALL`.
#[test]
fn capabilities_match_php() {
    for browser_install in [false, true] {
        match_php(browser_install);
    }
}

fn match_php(browser_install: bool) {
    let golden = include_str!("../../tests/golden/capabilities.tsv");
    let mut data = Fixture::default();
    if browser_install {
        data.constants.push("EXTENSION_BROWSER_INSTALL".into());
    }
    let mut failures = Vec::new();
    let mut checks = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let number = |n: usize| f[n].parse::<u64>().unwrap();
        match f[0] {
            "option" => data.options.push((f[1].to_string(), unhex(f[2]))),
            "user" => data.users.push((number(1), unhex(f[2]))),
            "post" => data.posts.push(CapPost {
                id: number(1),
                author: number(2),
                status: f[3].to_string(),
                post_type: f[4].to_string(),
                parent: number(5),
            }),
            "postmeta" => data
                .post_meta
                .push((number(1), f[2].to_string(), unhex(f[3]))),
            "comment" => data.comments.push((number(1), number(2))),
            "term" => data.terms.push((number(1), f[2].to_string())),
            _ => {
                checks += 1;
                let args = match hyscribe_phpser::decode(&unhex(f[3])).ok() {
                    Some(Value::Array(args)) => args.into_iter().map(|(_, v)| v).collect(),
                    _ => Vec::new(),
                };
                let user = User::load(&data, "wp_", number(1));
                let ours = user.has_cap(&data, f[2], &args);
                let allowed = browser_install && f[2] == "install_plugins";
                let php = f[4] == "1" && (allowed || !FILE_MODS.contains(&f[2]));
                if ours != php {
                    failures.push(format!(
                        "user {} {} {}: php {php}",
                        f[1],
                        f[2],
                        String::from_utf8_lossy(&unhex(f[3]))
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {checks} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(checks, 15972);
}

/// The golden's data, every option as last set.
fn fixture() -> Fixture {
    let golden = include_str!("../../tests/golden/capabilities.tsv");
    let mut data = Fixture::default();
    for line in golden.lines().filter(|line| !line.starts_with("can\t")) {
        let f: Vec<&str> = line.split('\t').collect();
        let number = |n: usize| f[n].parse::<u64>().unwrap();
        match f[0] {
            "option" => data.options.push((f[1].to_string(), unhex(f[2]))),
            "user" => data.users.push((number(1), unhex(f[2]))),
            _ => {}
        }
    }
    data
}

/// The constants WordPress reads from `wp-config.php`: unfiltered HTML and
/// uploads, and multisite, whose rules are not ported, so nothing is granted.
#[test]
fn constants_change_the_capabilities() {
    let mut data = fixture();
    let admin = User::load(&data, "wp_", 1);
    assert!(admin.has_cap(&data, "unfiltered_html", &[]));
    assert!(!admin.has_cap(&data, "unfiltered_upload", &[]));
    data.constants = vec![
        "DISALLOW_UNFILTERED_HTML".into(),
        "ALLOW_UNFILTERED_UPLOADS".into(),
    ];
    assert!(!admin.has_cap(&data, "unfiltered_html", &[]));
    assert!(!admin.has_cap(&data, "edit_css", &[]));
    assert!(admin.has_cap(&data, "unfiltered_upload", &[]));
    data.constants = vec!["MULTISITE".into()];
    assert!(!admin.has_cap(&data, "read", &[]));
}

/// `EXTENSION_BROWSER_INSTALL` grants installing and uploading plugins to
/// administrators alone, and no other change of code or files.
#[test]
fn browser_install_is_for_administrators() {
    let mut data = fixture();
    let roles = br#"a:2:{s:13:"administrator";a:2:{s:4:"name";s:13:"Administrator";s:12:"capabilities";a:1:{s:15:"install_plugins";b:1;}}s:6:"editor";a:2:{s:4:"name";s:6:"Editor";s:12:"capabilities";a:1:{s:15:"install_plugins";b:1;}}}"#;
    data.options.push(("wp_user_roles".into(), roles.to_vec()));
    data.users = vec![
        (1, br#"a:1:{s:13:"administrator";b:1;}"#.to_vec()),
        (2, br#"a:1:{s:6:"editor";b:1;}"#.to_vec()),
        (3, br#"a:1:{s:15:"install_plugins";b:1;}"#.to_vec()),
        (4, br#"a:1:{s:13:"administrator";b:0;}"#.to_vec()),
    ];
    let can = |data: &Fixture, id, cap| User::load(data, "wp_", id).has_cap(data, cap, &[]);
    for cap in ["install_plugins", "upload_plugins"] {
        assert!((1..=4).all(|id| !can(&data, id, cap)), "{cap} off");
    }
    data.constants = vec!["EXTENSION_BROWSER_INSTALL".into()];
    for cap in ["install_plugins", "upload_plugins"] {
        assert!(can(&data, 1, cap), "{cap}");
        assert!((2..=4).all(|id| !can(&data, id, cap)), "{cap}");
    }
    for cap in FILE_MODS.iter().filter(|cap| !cap.ends_with("_plugins")) {
        assert!(!can(&data, 1, cap), "{cap}");
    }
    for cap in ["update_plugins", "delete_plugins", "edit_plugins"] {
        assert!(!can(&data, 1, cap), "{cap}");
    }
}

/// Attachments that are each other's parents have no status, which PHP
/// never finds: reading one then needs `edit_others_posts`.
#[test]
fn a_loop_of_parents_has_no_status() {
    let mut data = fixture();
    for (id, parent) in [(90_001, 90_002), (90_002, 90_001)] {
        data.posts.push(CapPost {
            id,
            author: 1,
            status: "inherit".into(),
            post_type: "attachment".into(),
            parent,
        });
    }
    let subscriber = data.users.iter().map(|(id, _)| *id).find(|id| {
        let user = User::load(&data, "wp_", *id);
        user.has_cap(&data, "read", &[]) && !user.has_cap(&data, "edit_posts", &[])
    });
    let subscriber = User::load(&data, "wp_", subscriber.unwrap());
    let admin = User::load(&data, "wp_", 1);
    assert!(!subscriber.has_cap(&data, "read_post", &[Value::Int(90_001)]));
    assert!(admin.has_cap(&data, "read_post", &[Value::Int(90_001)]));
}

/// `map_meta_cap` is filtered with the capability, the user and the
/// arguments: an answer takes the place of core's capabilities.
#[test]
fn map_meta_cap_is_filtered() {
    use hyscribe_model::hooks::{Dispatch, scoped};
    struct Mapping;
    impl Dispatch for Mapping {
        fn attached(&self, hook: &str) -> bool {
            hook == "map_meta_cap"
        }
        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            let asked = args.first().map(Value::to_php_string);
            let given = [
                Value::Int(1),
                Value::Array(vec![(Key::Int(0), Value::Int(7))]),
            ];
            match asked.as_deref() {
                Some(b"ext_edit") if args.get(1..) == Some(&given[..]) => {
                    Value::Array(vec![(Key::Int(0), Value::String(b"edit_posts".to_vec()))])
                }
                _ => value,
            }
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let data = fixture();
    let admin = User::load(&data, "wp_", 1);
    let dispatch: std::sync::Arc<dyn Dispatch> = std::sync::Arc::new(Mapping);
    scoped(&dispatch, || {
        assert!(admin.has_cap(&data, "ext_edit", &[Value::Int(7)]));
        assert!(!admin.has_cap(&data, "ext_edit", &[]));
        assert!(admin.has_cap(&data, "edit_posts", &[]));
    });
    assert!(!admin.has_cap(&data, "ext_edit", &[Value::Int(7)]));
}

/// A denied capability stays denied for a user granted `do_not_allow`, or
/// any other name, as PHP unsets `do_not_allow` before checking.
#[test]
fn do_not_allow_is_never_granted() {
    let mut data = fixture();
    let caps = br#"a:3:{s:12:"do_not_allow";b:1;s:5:"xyzzy";b:1;s:0:"";b:1;}"#;
    data.users.push((90_000, caps.to_vec()));
    let user = User::load(&data, "wp_", 90_000);
    assert!(user.has_cap(&data, "xyzzy", &[]));
    assert!(!user.has_cap(&data, "delete_site", &[]));
    assert!(!user.has_cap(&data, "do_not_allow", &[]));
}

/// The roles that grant a capability, in the order the option lists them;
/// `wp_roles()->roles` keeps a role without a name.
#[test]
fn roles_grant_capabilities() {
    let data = fixture();
    assert_eq!(
        roles_with(&data, "wp_", "edit_posts"),
        [
            "administrator",
            "editor",
            "author",
            "contributor",
            "nameless"
        ]
    );
    assert_eq!(
        roles_with(&data, "wp_", "manage_options"),
        ["administrator"]
    );
    assert_eq!(roles_with(&data, "wp_", "no_such_cap"), [] as [String; 0]);
    assert_eq!(
        roles_with(&Fixture::default(), "wp_", "read"),
        [] as [String; 0]
    );
}

/// `$user->allcaps`: the role's capabilities, then the role itself, as the
/// REST API's users route shows them.
#[test]
fn allcaps_are_the_roles_then_the_users_own() {
    let data = fixture();
    let admin = User::load(&data, "wp_", 1);
    let names: Vec<Vec<u8>> = admin
        .allcaps()
        .iter()
        .map(|(key, _)| key.to_php_string())
        .collect();
    assert_eq!(
        names.first().map(Vec::as_slice),
        Some(&b"switch_themes"[..])
    );
    assert_eq!(names.last().map(Vec::as_slice), Some(&b"administrator"[..]));
}

/// What the registry tells of post types and taxonomies.
#[test]
fn registered_types_and_taxonomies() {
    assert!(post_type_exists("page") && !post_type_exists("nope"));
    assert_eq!(
        taxonomy_cap("post_tag", "manage_terms").as_deref(),
        Some("manage_post_tags")
    );
    assert_eq!(taxonomy_cap("post_tag", "nope").as_deref(), Some(""));
    assert_eq!(taxonomy_cap("nope", "manage_terms"), None);
    assert_eq!(
        post_type_cap("page", "read_private_posts").as_deref(),
        Some("read_private_pages")
    );
    assert_eq!(post_type_cap("page", "nope").as_deref(), Some(""));
    assert_eq!(post_type_cap("nope", "read_private_posts"), None);
    assert_eq!(post_status_flags("publish"), Some((true, false)));
    assert_eq!(post_status_flags("private"), Some((false, true)));
    assert_eq!(post_status_flags("nope"), None);
}

/// The capabilities core's `user_has_cap` filters grant from others, and
/// the same ones when the user holds them directly.
#[test]
fn filter_grants_come_from_others_or_the_user() {
    let mut data = fixture();
    let own = br#"a:3:{s:14:"resume_plugins";b:1;s:13:"resume_themes";b:1;s:23:"view_site_health_checks";b:1;}"#;
    data.users.push((90_001, own.to_vec()));
    let direct = User::load(&data, "wp_", 90_001);
    for cap in ["resume_plugins", "resume_themes", "view_site_health_checks"] {
        assert!(direct.has_cap(&data, cap, &[]), "{cap}");
    }
    let none = br#"a:1:{s:5:"xyzzy";b:1;}"#;
    data.users.push((90_002, none.to_vec()));
    let bare = User::load(&data, "wp_", 90_002);
    for cap in ["resume_plugins", "resume_themes", "view_site_health_checks"] {
        assert!(!bare.has_cap(&data, cap, &[]), "{cap}");
    }
    let given = br#"a:3:{s:16:"activate_plugins";b:1;s:13:"switch_themes";b:1;s:15:"install_plugins";b:1;}"#;
    data.users.push((90_003, given.to_vec()));
    let derived = User::load(&data, "wp_", 90_003);
    for cap in ["resume_plugins", "resume_themes", "view_site_health_checks"] {
        assert!(derived.has_cap(&data, cap, &[]), "{cap}");
    }
}

/// A taxonomy an extension registered maps its terms' capabilities as
/// core's do, and one nobody registered grants nothing.
#[test]
fn an_extension_s_taxonomy_maps_its_term_capabilities() {
    let mut data = fixture();
    let own = |edit: &str, delete: &str| OwnCaps {
        manage_terms: "manage_categories".into(),
        edit_terms: edit.into(),
        delete_terms: delete.into(),
        assign_terms: "edit_posts".into(),
    };
    data.own = Some(("ext_brand".into(), own("manage_categories", "ext_nobody")));
    data.terms = vec![(5000, "ext_brand".into()), (5001, "ext_unknown".into())];
    let admin = User::load(&data, "wp_", 1);
    let term = |id| [Value::Int(id)];
    assert!(admin.has_cap(&data, "edit_term", &term(5000)));
    assert!(!admin.has_cap(&data, "delete_term", &term(5000)));
    assert!(admin.has_cap(&data, "assign_term", &term(5000)));
    assert!(!admin.has_cap(&data, "edit_term", &term(5001)));
    data.options
        .push(("default_ext_brand".into(), b"5000".to_vec()));
    data.own = Some((
        "ext_brand".into(),
        own("manage_categories", "manage_categories"),
    ));
    assert!(!admin.has_cap(&data, "delete_term", &term(5000)));
    data.options.clear();
    assert!(admin.has_cap(&data, "delete_term", &term(5000)));
    assert_eq!(
        taxonomy_cap_of(&data, "ext_brand", "edit_terms").as_deref(),
        Some("manage_categories")
    );
    assert_eq!(
        taxonomy_cap_of(&data, "category", "manage_terms").as_deref(),
        Some("manage_categories")
    );
    assert_eq!(taxonomy_cap_of(&data, "ext_unknown", "edit_terms"), None);
    assert_eq!(own("a", "b").get("bogus"), "");
    assert_eq!(own("a", "b").get("manage_terms"), "manage_categories");
    assert_eq!(own("a", "b").get("delete_terms"), "b");
    for cap in ["edit_term", "delete_term", "assign_term"] {
        data.own = Some(("ext_brand".into(), own(cap, "manage_categories")));
        assert!(!admin.has_cap(&data, "edit_term", &term(5000)));
    }
}

/// A request whose extension registered `ext_ticket` with these arguments.
struct Types(Value);

impl Dispatch for Types {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn post_types(&self) -> Vec<(String, Value)> {
        vec![("ext_ticket".into(), self.0.clone())]
    }
}

/// A user loaded in a request knows the post types its extensions
/// registered; without them a post of the type falls to core's capability.
#[test]
fn a_loaded_user_knows_the_request_s_post_types() {
    let mut data = fixture();
    let held = br#"a:2:{s:17:"edit_others_posts";b:1;s:12:"edit_tickets";b:1;}"#;
    data.users.push((90_004, held.to_vec()));
    data.posts.push(CapPost {
        id: 9,
        author: 1,
        status: "draft".into(),
        post_type: "ext_ticket".into(),
        parent: 0,
    });
    let args = r#"{"capability_type":["ticket","tickets"],"map_meta_cap":true}"#;
    let request: Arc<dyn Dispatch> = Arc::new(Types(json_decode(args.as_bytes()).unwrap()));
    // It has no callbacks: only its types count.
    request.action("init", &[]);
    assert!(!request.attached("init"));
    assert_eq!(
        request.filter("map_meta_cap", Value::Int(1), &[]),
        Value::Int(1)
    );
    let id = [Value::Int(9)];
    let own = hyscribe_model::hooks::scoped(&request, || User::load(&data, "wp_", 90_004));
    let unknown = User::load(&data, "wp_", 90_004);
    for cap in ["edit_post", "read_post", "delete_post"] {
        assert!(!own.has_cap(&data, cap, &id), "{cap}");
        assert!(unknown.has_cap(&data, cap, &id), "{cap}");
    }
}

#[test]
fn a_type_names_its_capabilities_from_a_pair_and_creates_with_its_own() {
    let name = |json: &[u8], key: &str| TypeCaps::registered(&json_decode(json).unwrap()).name(key);
    // A pair gives the singular and the plural of the names.
    let pair = br#"{"capability_type":["story","stories"]}"#;
    assert_eq!(name(pair, "edit_post"), "edit_story");
    assert_eq!(name(pair, "edit_posts"), "edit_stories");
    assert_eq!(name(pair, "publish_posts"), "publish_stories");
    // A name alone takes an s for the plural.
    assert_eq!(
        name(br#"{"capability_type":"book"}"#, "edit_posts"),
        "edit_books"
    );
    // create_posts is the edit capability unless the type gives its own.
    assert_eq!(name(pair, "create_posts"), "edit_stories");
    let given = br#"{"capability_type":"book","capabilities":{"create_posts":"write_books"}}"#;
    assert_eq!(name(given, "create_posts"), "write_books");
    assert_eq!(name(given, "edit_posts"), "edit_books");
}

/// A personal data request is for those who manage them, where PHP lets an
/// editor read, edit and delete it.
#[test]
fn personal_data_requests_are_the_administrators() {
    let caps = |given: &str| hyscribe_phpser::encode(&json_decode(given.as_bytes()).unwrap());
    let editor = caps(
        r#"{"read":true,"edit_posts":true,"edit_others_posts":true,"edit_private_posts":true,
        "read_private_posts":true,"delete_posts":true,"delete_others_posts":true,
        "delete_private_posts":true}"#,
    );
    let post = |id, status: &str, post_type: &str| CapPost {
        id,
        author: 9,
        status: status.into(),
        post_type: post_type.into(),
        parent: 0,
    };
    let data = Fixture {
        users: vec![(1, caps(r#"{"manage_options":true}"#)), (2, editor)],
        posts: vec![
            post(10, "request-pending", "user_request"),
            post(12, "private", "post"),
        ],
        ..Fixture::default()
    };
    let can = |user, cap, id| User::load(&data, "wp_", user).has_cap(&data, cap, &[Value::Int(id)]);
    for cap in ["read_post", "edit_post", "delete_post"] {
        assert!(can(2, cap, 12), "{cap}");
        assert!(!can(2, cap, 10), "{cap}");
        assert!(can(1, cap, 10), "{cap}");
    }
}
