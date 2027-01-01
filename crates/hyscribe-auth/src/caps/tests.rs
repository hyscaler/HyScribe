// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::hooks::{RegisteredTaxonomy, scoped};
use hyscribe_phpser::Value;
use hyscribe_testkit::hooks::registered;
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
    // `get_post_type_object()->cap->$key` of a registered type, core's and
    // none for a type nobody registered.
    assert_eq!(
        direct.type_cap("book", "edit_post").as_deref(),
        Some("change_one")
    );
    assert_eq!(
        direct.type_cap("book", "read_post").as_deref(),
        Some("read_post")
    );
    assert_eq!(
        direct.type_cap("post", "edit_posts").as_deref(),
        Some("edit_posts")
    );
    assert_eq!(direct.type_cap("magazine", "edit_post"), None);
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
}

/// A name and its arguments as JSON, decoded.
fn named(name: &str, args: &str) -> Vec<(String, Value)> {
    vec![(name.into(), json_decode(args.as_bytes()).unwrap())]
}

/// The taxonomy `ext_brand` of no type, registered with `args`.
fn taxonomy(args: &str) -> Vec<RegisteredTaxonomy> {
    vec![RegisteredTaxonomy {
        name: "ext_brand".into(),
        object_types: Vec::new(),
        args: json_decode(args.as_bytes()).unwrap(),
    }]
}

impl CapabilityData for Fixture {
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
/// is denied, but for installing and deleting plugins with `EXTENSION_BROWSER_INSTALL`.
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
                let allowed = browser_install
                    && matches!(f[2], "install_plugins" | "delete_plugins" | "delete_themes");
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

/// `EXTENSION_BROWSER_INSTALL` grants installing, uploading and deleting
/// plugins to administrators alone, and no other change of code or files.
#[test]
fn browser_install_is_for_administrators() {
    let mut data = fixture();
    let roles = br#"a:2:{s:13:"administrator";a:2:{s:4:"name";s:13:"Administrator";s:12:"capabilities";a:4:{s:15:"install_plugins";b:1;s:14:"delete_plugins";b:1;s:13:"delete_themes";b:1;s:13:"update_themes";b:1;}}s:6:"editor";a:2:{s:4:"name";s:6:"Editor";s:12:"capabilities";a:2:{s:15:"install_plugins";b:1;s:14:"delete_plugins";b:1;}}}"#;
    data.options.push(("wp_user_roles".into(), roles.to_vec()));
    data.users = vec![
        (1, br#"a:1:{s:13:"administrator";b:1;}"#.to_vec()),
        (2, br#"a:1:{s:6:"editor";b:1;}"#.to_vec()),
        (
            3,
            br#"a:4:{s:15:"install_plugins";b:1;s:14:"delete_plugins";b:1;s:13:"delete_themes";b:1;s:13:"update_themes";b:1;}"#.to_vec(),
        ),
        (4, br#"a:1:{s:13:"administrator";b:0;}"#.to_vec()),
    ];
    let can = |data: &Fixture, id, cap| User::load(data, "wp_", id).has_cap(data, cap, &[]);
    for cap in [
        "install_plugins",
        "upload_plugins",
        "delete_plugins",
        "update_extensions",
        "update_extension_themes",
        "delete_themes",
    ] {
        assert!((1..=4).all(|id| !can(&data, id, cap)), "{cap} off");
    }
    data.constants = vec!["EXTENSION_BROWSER_INSTALL".into()];
    for cap in [
        "install_plugins",
        "upload_plugins",
        "delete_plugins",
        "update_extensions",
        "update_extension_themes",
        "delete_themes",
    ] {
        assert!(can(&data, 1, cap), "{cap}");
        assert!((2..=4).all(|id| !can(&data, id, cap)), "{cap}");
    }
    let given = [
        "update_extensions",
        "update_extension_themes",
        "delete_themes",
    ];
    let others = FILE_MODS.iter();
    for cap in others.filter(|cap| !cap.ends_with("_plugins") && !given.contains(cap)) {
        assert!(!can(&data, 1, cap), "{cap}");
    }
    for cap in ["update_plugins", "edit_plugins"] {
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

/// What an extension's `user_has_cap` callback sees and answers.
type Seen = std::sync::Mutex<Vec<Vec<Value>>>;

/// A `user_has_cap` callback at 10 that answers `answer` over what it is
/// handed, or in its place where it is no array, for the checks of `own`.
struct Granting {
    answer: Value,
    own: Option<&'static str>,
    ran: bool,
    seen: Seen,
}

impl hooks::Dispatch for Granting {
    fn attached(&self, hook: &str) -> bool {
        hook == "user_has_cap"
    }
    fn decides_caps(&self, caps: &[String]) -> bool {
        self.own.is_none_or(|own| caps.iter().any(|cap| cap == own))
    }
    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        let mut given = vec![value.clone()];
        given.extend_from_slice(args);
        self.seen.lock().unwrap().push(given);
        match (value, &self.answer) {
            (Value::Array(mut all), Value::Array(answer)) => {
                merge(&mut all, answer);
                Value::Array(all)
            }
            (_, answer) => answer.clone(),
        }
    }
    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        let value = core(Some(10), value);
        core(None, self.filter(hook, value, args))
    }
    fn action(&self, _: &str, _: &[Value]) {}
    fn unrun(&self, _: &str) -> u64 {
        let calls = self.seen.lock().unwrap().len();
        u64::try_from(calls).unwrap() * u64::from(!self.ran)
    }
}

fn granting(answer: Value, own: Option<&'static str>, ran: bool) -> std::sync::Arc<Granting> {
    std::sync::Arc::new(Granting {
        answer,
        own,
        ran,
        seen: Seen::default(),
    })
}

fn within<R>(granting: &std::sync::Arc<Granting>, run: impl FnOnce() -> R) -> R {
    let dispatch: std::sync::Arc<dyn hooks::Dispatch> = granting.clone();
    scoped(&dispatch, run)
}

/// `reference/user-hooks/golden.php`: what `user_has_cap` is handed, after
/// core's own callbacks at 1, and what each answer decides. A check that
/// asks for `do_not_allow` is refused before it, which PHP refuses after.
#[test]
fn user_has_cap_is_filtered_as_in_php() {
    let golden = include_str!("../../tests/golden/user-has-cap.tsv");
    let decode = |hex: &str| hyscribe_phpser::unserialize(&unhex(hex)).unwrap();
    let mut data = fixture();
    data.posts = vec![CapPost {
        id: 1,
        author: 1,
        status: "publish".into(),
        post_type: "post".into(),
        parent: 0,
    }];
    let mut checked = 0;
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields[0] == "user" {
            let id = fields[1].parse().unwrap();
            data.users.retain(|(user, _)| *user != id);
            data.users.push((id, unhex(fields[2])));
        }
        let &["has", id, cap, args, answer, given, has] = &fields[..] else {
            continue;
        };
        let user = User::load(&data, "wp_", id.parse().unwrap());
        let args = decode(args);
        let args: Vec<Value> = args
            .as_array()
            .unwrap()
            .iter()
            .map(|(_, v)| v.clone())
            .collect();
        let granting = granting(decode(answer), None, true);
        let got = within(&granting, || user.has_cap(&data, cap, &args));
        assert_eq!(got, has == "1", "{id} {cap} {answer}");
        let seen = granting.seen.lock().unwrap().pop();
        if cap == "do_not_allow" {
            assert_eq!(seen, None);
            continue;
        }
        let mut seen = seen.unwrap();
        let Some(Value::Object { class, properties }) = seen.pop() else {
            panic!("no user");
        };
        assert_eq!(class, b"WP_User");
        seen.push(Value::Array(properties));
        let seen = Value::Array((0..).map(Key::Int).zip(seen).collect());
        assert_eq!(seen, decode(given), "{id} {cap}");
        checked += 1;
    }
    assert_eq!(checked, 42);
}

/// A callback that did not run to its end refuses the check it has a say in,
/// whatever the user holds, and no other.
#[test]
fn a_user_has_cap_callback_that_did_not_run_refuses() {
    let mut data = fixture();
    let caps = br#"a:2:{s:7:"ext_own";b:1;s:4:"read";b:1;}"#;
    data.users.push((90_000, caps.to_vec()));
    let user = User::load(&data, "wp_", 90_000);
    let failing = granting(Value::Array(Vec::new()), Some("ext_own"), false);
    within(&failing, || {
        assert!(!user.has_cap(&data, "ext_own", &[]));
        assert!(user.has_cap(&data, "read", &[]));
    });
    assert_eq!(failing.seen.lock().unwrap().len(), 1);
    assert!(user.has_cap(&data, "ext_own", &[]));
}

/// A visitor is never raised, and `do_not_allow` never given.
#[test]
fn user_has_cap_gives_a_visitor_nothing() {
    let data = fixture();
    let all = json_decode(br#"{"ext_own":true,"do_not_allow":true}"#).unwrap();
    let granting = granting(all, None, true);
    within(&granting, || {
        assert!(!User::load(&data, "wp_", 0).has_cap(&data, "ext_own", &[]));
        assert!(!User::load(&data, "wp_", 1).has_cap(&data, "delete_site", &[]));
    });
    assert!(granting.seen.lock().unwrap().is_empty());
}

/// Core's own callbacks give `install_languages` for any of three.
#[test]
fn core_s_grants_follow_what_a_user_holds() {
    for by in ["update_core", "install_plugins", "install_themes"] {
        let held = vec![(Key::String(by.as_bytes().to_vec()), Value::Bool(true))];
        assert!(core_grants(&held, "install_languages"), "{by}");
        let all = with_core_grants(Value::Array(held));
        assert!(holds(all.as_array().unwrap(), "install_languages"), "{by}");
    }
    assert!(!core_grants(&[], "install_languages"));
    assert_eq!(with_core_grants(Value::Null), Value::Null);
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
    data.terms = vec![(5000, "ext_brand".into()), (5001, "ext_unknown".into())];
    let admin = User::load(&data, "wp_", 1);
    let may = |data: &Fixture, caps: &str, cap: &str, id| {
        let args = format!(r#"{{"capabilities":{caps}}}"#);
        let request = registered(Vec::new(), taxonomy(&args));
        scoped(&request, || admin.has_cap(data, cap, &[Value::Int(id)]))
    };
    let own = r#"{"delete_terms":"ext_nobody","assign_terms":null}"#;
    assert!(may(&data, own, "edit_term", 5000));
    assert!(!may(&data, own, "delete_term", 5000));
    assert!(may(&data, own, "assign_term", 5000));
    assert!(!may(&data, own, "edit_term", 5001));
    assert!(!admin.has_cap(&data, "edit_term", &[Value::Int(5000)]));
    data.options
        .push(("default_ext_brand".into(), b"5000".to_vec()));
    assert!(!may(&data, "{}", "delete_term", 5000));
    data.options.clear();
    assert!(may(&data, "{}", "delete_term", 5000));
    for cap in ["edit_term", "delete_term", "assign_term"] {
        let own = format!(r#"{{"edit_terms":"{cap}"}}"#);
        assert!(!may(&data, &own, "edit_term", 5000));
    }
}

/// `WP_Taxonomy::set_props()`'s capabilities, the ones given over the rest.
#[test]
fn a_taxonomy_s_capabilities_are_the_given_and_core_s() {
    let args = r#"{"capabilities":{"manage_terms":"a","delete_terms":"b"}}"#;
    scoped(&registered(Vec::new(), taxonomy(args)), || {
        for (name, cap) in [
            ("manage_terms", "a"),
            ("edit_terms", "manage_categories"),
            ("delete_terms", "b"),
            ("assign_terms", "edit_posts"),
            ("bogus", ""),
        ] {
            assert_eq!(taxonomy_cap_of("ext_brand", name).as_deref(), Some(cap));
        }
        let core = taxonomy_cap_of("category", "manage_terms");
        assert_eq!(core.as_deref(), Some("manage_categories"));
        assert_eq!(taxonomy_cap_of("ext_unknown", "edit_terms"), None);
    });
    assert_eq!(taxonomy_cap_of("ext_brand", "edit_terms"), None);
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
    let request = registered(named("ext_ticket", args), Vec::new());
    let id = [Value::Int(9)];
    let own = scoped(&request, || User::load(&data, "wp_", 90_004));
    let unknown = User::load(&data, "wp_", 90_004);
    for cap in ["edit_post", "read_post", "delete_post"] {
        assert!(!own.has_cap(&data, cap, &id), "{cap}");
        assert!(unknown.has_cap(&data, cap, &id), "{cap}");
    }
    let edit = own.type_cap("ext_ticket", "edit_posts");
    assert_eq!(edit.as_deref(), Some("edit_tickets"));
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

/// The users of `held`, each its stored capabilities as JSON, over the roles
/// `roles`.
fn roled(roles: &str, held: &[(u64, &str)]) -> Fixture {
    let encoded = |json: &str| hyscribe_phpser::encode(&json_decode(json.as_bytes()).unwrap());
    Fixture {
        options: vec![("wp_user_roles".into(), encoded(roles))],
        users: held.iter().map(|(id, caps)| (*id, encoded(caps))).collect(),
        ..Fixture::default()
    }
}

const ROLES: &str = r#"{"boss":{"name":"Boss","capabilities":{"edit_users":true,"read":true,"write":true,"level_1":true}},
    "aide":{"name":"Aide","capabilities":{"read":true,"write":true}},
    "keeper":{"name":"Keeper","capabilities":{"keep":true,"read":true}}}"#;

#[test]
fn a_capability_named_after_a_role_does_not_assign_it() {
    let roles = r#"{"administrator":{"name":"Admin"},"copy":{"name":"Copy","capabilities":{"administrator":true}}}"#;
    let data = roled(
        roles,
        &[
            (1, r#"{"administrator":true}"#),
            (2, r#"{"copy":true}"#),
            (3, r#"{"administrator":false}"#),
        ],
    );
    let user = |id| User::load(&data, "wp_", id);
    assert!(user(1).holds_role("administrator"));
    assert!(user(2).holds("administrator"));
    assert!(!user(2).holds_role("administrator"));
    assert!(!user(3).holds_role("administrator"));
}

/// Who holds more is told by what each holds, from every role and of their
/// own, and never by the names of the roles.
#[test]
fn a_user_covers_who_holds_no_more() {
    let data = roled(
        ROLES,
        &[
            (1, r#"{"boss":true}"#),
            (2, r#"{"aide":true}"#),
            (3, r#"{"aide":true,"keeper":true}"#),
            (4, r#"{"aide":true,"own":true}"#),
            (5, r#"{"boss":true,"write":false}"#),
            (6, r#"{"aide":true,"keep":false}"#),
            (7, r#"{"boss":true,"keep":true}"#),
        ],
    );
    let user = |id| User::load(&data, "wp_", id);
    for (person, other, covers) in [
        (1, 1, true),
        (1, 2, true),
        (2, 1, false),
        (1, 3, false),
        (1, 4, false),
        (1, 5, true),
        (5, 1, false),
        (5, 2, false),
        (1, 6, true),
        (7, 3, true),
        (1, 7, false),
    ] {
        let both = (user(person), user(other));
        assert_eq!(both.0.covers(&both.1), covers, "{person} {other}");
        assert_eq!(
            both.0.covers_filtered(&data, &both.1),
            covers,
            "{person} {other}"
        );
    }
    assert!(user(1).holds("edit_users") && !user(2).holds("edit_users"));
    assert!(!user(5).holds("write") && !user(1).holds("do_not_allow"));
}

/// What a filter grants one user counts too, a capability neither holds as
/// long as a role names it.
#[test]
fn a_capability_a_filter_grants_is_compared() {
    struct Favours(u64);
    impl hooks::Dispatch for Favours {
        fn attached(&self, hook: &str) -> bool {
            hook == "user_has_cap"
        }
        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            let checked = args
                .get(1)
                .and_then(|args| args.get_str("1"))
                .map(Value::to_int);
            let mut all = value.as_array().unwrap().to_vec();
            if checked == i64::try_from(self.0).ok() {
                all.push((Key::String(b"keep".to_vec()), Value::Bool(true)));
            }
            Value::Array(all)
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let data = roled(ROLES, &[(1, r#"{"boss":true}"#), (2, r#"{"aide":true}"#)]);
    let covers = |favoured: u64| {
        let dispatch: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(Favours(favoured));
        let (person, other) = (User::load(&data, "wp_", 1), User::load(&data, "wp_", 2));
        assert!(person.covers(&other));
        scoped(&dispatch, || person.covers_filtered(&data, &other))
    };
    assert!(covers(1) && !covers(2));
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
