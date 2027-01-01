// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the links and reads refuse, bound and keep from an extension;
//! their answers are PHP's in `reference/reads/golden.sh`.

use std::sync::Arc;

use hyscribe_ext::ContextCall;
use hyscribe_phpser::{json_decode, json_encode};

use super::*;
use crate::extensions::Theme;
use crate::tests::classic::site_on;
use hyscribe_render::types::{PostType, Taxonomy};

/// Every post type but `secret`.
fn open(post_type: &str) -> bool {
    post_type != "secret"
}

/// What `name` answers for the JSON list `args`, as JSON.
fn told(theme: &Theme, name: &str, args: &str) -> Result<String, String> {
    let args = json_decode(args.as_bytes()).unwrap();
    let args = args.as_array().unwrap().iter();
    let call = ContextCall::Get(name.into(), args.map(|(_, arg)| arg.clone()).collect());
    let answer = theme.context(&call, &open)?;
    Ok(String::from_utf8(json_encode(&answer).unwrap()).unwrap())
}

/// The request's state reading `reference/reads/content.sql`, author
/// archives served or not, the users endpoint public.
async fn reading(author_archives: bool) -> (Theme, Arc<Site>) {
    reading_users(author_archives, true).await
}

/// [`reading`], with the users endpoint public or not.
async fn reading_users(author_archives: bool, public_users: bool) -> (Theme, Arc<Site>) {
    let db = crate::extensions::tests::reads_content().await;
    let site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let site = site.with_public_users(public_users);
    let site = Arc::new(site.with_author_archives(author_archives));
    let theme = Theme::default();
    theme.read_from(&site);
    (theme, site)
}

fn unserved() -> Result<String, String> {
    Err(UNSERVED.into())
}

/// Arguments the host does not port are not served: an ID that is not a
/// positive integer, a field or key it does not read, a type it does not link.
#[tokio::test(flavor = "multi_thread")]
async fn arguments_not_ported_are_not_served() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading(true).await;
    let cases = [
        ("get_permalink", "[0]"),
        ("get_permalink", "[\"1\"]"),
        ("get_permalink", "[]"),
        ("get_post_field", "[\"post_status\", 1]"),
        ("get_post_field", "[1, 1]"),
        ("the_title_attribute", "[0]"),
        ("force_balance_tags", "[1]"),
        ("get_term_link", "[0, \"category\"]"),
        ("get_term_link", "[1]"),
        ("get_author_posts_url", "[\"1\"]"),
        ("get_search_link", "[\"\"]"),
        ("get_search_link", "[1]"),
        ("get_the_author_meta", "[\"user_pass\", 1]"),
        ("get_the_author_meta", "[\"display_name\", 0]"),
        ("get_the_author_meta", "[\"user_email\", 1]"),
        ("get_the_author_meta", "[\"email\", 1]"),
        ("the_author_meta", "[\"email\", 1]"),
        ("the_author_meta", "[\"user_pass\", 1]"),
        ("the_author_meta", "[\"display_name\", 0]"),
        ("get_the_author_meta", "[\"user_description\", 1]"),
        ("get_the_author_meta", "[\"description\", 0]"),
        ("get_user_meta", "[1, \"description\"]"),
        ("get_user_meta", "[1, \"description\", false]"),
        ("get_user_meta", "[0, \"description\", true]"),
        ("get_user_meta", "[1, 1, true]"),
        ("count_user_posts", "[1, [\"post\"]]"),
        ("count_user_posts", "[1, [\"post\"], false]"),
        ("count_user_posts", "[0, [\"post\"], true]"),
        ("count_user_posts", "[1, [], true]"),
        ("count_user_posts", "[1, [1], true]"),
        ("count_user_posts", "[1, 1, true]"),
        ("get_users", "[1]"),
        (
            "get_users",
            "[{\"has_published_posts\":true,\"number\":1,\"role\":\"author\"}]",
        ),
        (
            "get_users",
            "[{\"has_published_posts\":true,\"number\":1,\"orderby\":\"email\"}]",
        ),
        (
            "get_users",
            "[{\"has_published_posts\":true,\"number\":1,\"offset\":-1}]",
        ),
        (
            "get_users",
            "[{\"has_published_posts\":true,\"number\":1,\"0\":1}]",
        ),
        ("get_the_terms", "[0, \"category\"]"),
        ("get_term", "[0, \"category\"]"),
        ("get_terms", "[\"category\"]"),
        ("get_terms", "[{\"number\":1}]"),
        ("get_terms", "[{\"taxonomy\":1,\"number\":1}]"),
        (
            "get_terms",
            "[{\"taxonomy\":[\"category\",\"post_tag\"],\"number\":1}]",
        ),
        ("get_terms", "[{\"taxonomy\":[1],\"number\":1}]"),
        ("get_terms", "[{\"taxonomy\":\"nav_menu\",\"number\":1}]"),
        (
            "get_terms",
            "[{\"taxonomy\":\"category\",\"number\":1,\"fields\":\"names\"}]",
        ),
        (
            "get_terms",
            "[{\"taxonomy\":\"category\",\"number\":1,\"child_of\":\"1\"}]",
        ),
        (
            "get_terms",
            "[{\"taxonomy\":\"category\",\"number\":1,\"parent\":\"811\"}]",
        ),
    ];
    for (name, args) in cases {
        assert_eq!(told(&theme, name, args), unserved(), "{name} {args}");
    }
    // A post of another type has no link built here.
    let (block, _site) = reading_type("wp_block").await;
    assert_eq!(told(&block, "get_permalink", "[831]"), unserved());
}

/// The state reading the content with post 831 of `post_type`.
async fn reading_type(post_type: &str) -> (Theme, Arc<Site>) {
    let (theme, site) = reading(true).await;
    let writer = hyscribe_db::Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let mut post = write.post(831).await.unwrap().unwrap();
    post.post_type = post_type.into();
    write.update_post(831, &post).await.unwrap();
    write.commit().await.unwrap();
    (theme, site)
}

/// [`reading_type`] over a site with the extension's type `ext_item`
/// registered.
async fn reading_registered(post_type: &str) -> (Theme, Arc<Site>) {
    let db = crate::extensions::tests::reads_content().await;
    let mut site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let json = json_decode(br#"{"public":true}"#).unwrap();
    let types = vec![hyscribe_render::types::PostType::registered(
        "ext_item", &json,
    )];
    site.rewriter = Arc::new(crate::rewrite::Rewriter::of_types(types, Vec::new()));
    let site = Arc::new(site);
    let theme = Theme::default();
    theme.read_from(&site);
    let writer = hyscribe_db::Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut write = writer.begin().await.unwrap();
    let mut post = write.post(831).await.unwrap().unwrap();
    post.post_type = post_type.into();
    write.update_post(831, &post).await.unwrap();
    write.commit().await.unwrap();
    (theme, site)
}

/// A post of a type the extension registered is linked, one of another
/// type is not, though types are registered.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_own_types_are_linked() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (ours, _site) = reading_registered("ext_item").await;
    let link = told(&ours, "get_permalink", "[831]").unwrap();
    assert!(link.contains("ext_item="), "{link}");
    let (other, _site) = reading_registered("wp_block").await;
    assert_eq!(told(&other, "get_permalink", "[831]"), unserved());
}

fn saves() -> hyscribe_config::Database {
    hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    }
}

/// A list names how many it reads, from 1 to 1000, so no call reads a
/// table whole.
#[tokio::test(flavor = "multi_thread")]
async fn lists_are_bounded() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading(true).await;
    let bounded = Err("a list names its number, from 1 to 1000".to_string());
    for number in ["", ",\"number\":0", ",\"number\":1001", ",\"number\":\"5\""] {
        let users = format!("[{{\"has_published_posts\":true{number}}}]");
        assert_eq!(told(&theme, "get_users", &users), bounded, "{number}");
        let terms = format!("[{{\"taxonomy\":\"post_tag\"{number}}}]");
        assert_eq!(told(&theme, "get_terms", &terms), bounded, "{number}");
    }
    let most = "[{\"taxonomy\":\"post_tag\",\"number\":1000,\"hide_empty\":false,\"fields\":\"ids\",\"offset\":null}]";
    assert_eq!(told(&theme, "get_terms", most), Ok("[821,822]".into()));
    let one = "[{\"taxonomy\":\"post_tag\",\"number\":1,\"hide_empty\":false,\"fields\":\"ids\"}]";
    assert_eq!(told(&theme, "get_terms", one), Ok("[821]".into()));
    // An empty `parent` sets none.
    let unset = "[{\"taxonomy\":\"post_tag\",\"number\":1,\"hide_empty\":false,\"fields\":\"ids\",\"parent\":\"\"}]";
    assert_eq!(told(&theme, "get_terms", unset), Ok("[821]".into()));
    let all = "[{\"taxonomy\":\"post_tag\",\"number\":1,\"offset\":1,\"hide_empty\":false,\"fields\":\"all\"}]";
    let all = told(&theme, "get_terms", all).unwrap();
    assert!(all.starts_with("[{\"term_id\":822,"), "{all}");
    // Users are listed only with published posts, in the order asked.
    let unlisted = Err("users are listed with has_published_posts".to_string());
    for published in [
        "",
        "\"has_published_posts\":false,",
        "\"has_published_posts\":null,",
    ] {
        let users = format!("[{{{published}\"number\":10}}]");
        assert_eq!(told(&theme, "get_users", &users), unlisted, "{published}");
    }
    let ids = |more: &str| {
        let users = format!("[{{\"has_published_posts\":true,\"number\":1000{more}}}]");
        let listed = told(&theme, "get_users", &users).unwrap();
        let listed = json_decode(listed.as_bytes()).unwrap();
        let users = listed.as_array().unwrap().iter();
        users
            .map(|(_, user)| user.get_str("ID").unwrap().to_int())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(""), [1, 801]);
    assert_eq!(ids(",\"order\":\"asc\""), [1, 801]);
    assert_eq!(ids(",\"order\":\"DESC\""), [801, 1]);
    assert_eq!(ids(",\"order\":null"), [801, 1]);
    assert_eq!(ids(",\"orderby\":\"user_login\",\"order\":1"), [801, 1]);
    assert_eq!(ids(",\"orderby\":\"id\",\"order\":\"desc\""), [801, 1]);
    assert_eq!(ids(",\"orderby\":\"name\""), [1, 801]);
    assert_eq!(ids(",\"offset\":1"), [801]);
}

/// A post of a type the extension may not read answers nothing of itself,
/// nor are its type's posts counted or its authors listed.
#[tokio::test(flavor = "multi_thread")]
async fn posts_are_read_of_readable_types_only() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_type("secret").await;
    let unreadable = Err(UNREADABLE.to_string());
    for (name, args) in [
        ("get_permalink", "[831]"),
        ("get_post_field", "[\"comment_count\", 831]"),
        ("get_post_field", "[\"ping_status\", 831]"),
        ("get_post_field", "[\"to_ping\", 831]"),
        ("get_post_field", "[\"pinged\", 831]"),
        ("the_title_attribute", "[831]"),
        ("get_the_terms", "[831, \"category\"]"),
        ("count_user_posts", "[801, [\"post\", \"secret\"], true]"),
        ("count_user_posts", "[801, \"secret\", true]"),
        (
            "get_users",
            "[{\"has_published_posts\":[\"secret\"],\"number\":1}]",
        ),
    ] {
        assert_eq!(told(&theme, name, args), unreadable, "{name} {args}");
    }
    let count = told(&theme, "count_user_posts", "[801, \"post\", true]");
    assert_eq!(count, Ok("\"0\"".into()));
}

/// `count_user_posts` fires `get_usernumposts` with the numeric string count,
/// user ID, sorted unique post types and `$public_only = true`.
#[tokio::test(flavor = "multi_thread")]
async fn count_user_posts_fires_get_usernumposts() {
    use std::sync::Mutex;

    use hyscribe_model::hooks::{Dispatch, scoped};

    struct Count(Mutex<Vec<(Value, Vec<Value>)>>);
    impl Dispatch for Count {
        fn attached(&self, hook: &str) -> bool {
            hook == "get_usernumposts"
        }

        fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
            self.0.lock().unwrap().push((value, args.to_vec()));
            Value::Int(42)
        }

        fn action(&self, _: &str, _: &[Value]) {}
    }
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading(true).await;
    let hook = Arc::new(Count(Mutex::default()));
    let dispatch: Arc<dyn Dispatch> = hook.clone();
    let got = scoped(&dispatch, || {
        told(
            &theme,
            "count_user_posts",
            "[801, [\"post\", \"page\", \"post\"], true]",
        )
    });
    assert_eq!(got, Ok("\"42\"".into()));
    let seen = hook.0.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].1[0], Value::Int(801));
    assert_eq!(
        seen[0].1[1],
        Value::Array(vec![
            (Key::Int(0), Value::String(b"page".to_vec())),
            (Key::Int(1), Value::String(b"post".to_vec())),
        ])
    );
    assert_eq!(seen[0].1[2], Value::Bool(true));
}

/// Without author archives only authors of published posts are read, and
/// none with the users endpoint closed too; with them, every user as PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn users_are_read_when_public_on_the_site() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (private, _site) = reading(false).await;
    let name = |theme: &Theme, user: u64| {
        let args = format!("[\"display_name\", {user}]");
        told(theme, "get_the_author_meta", &args).unwrap()
    };
    let url = |theme: &Theme, user: i64| {
        told(theme, "get_author_posts_url", &format!("[{user}]")).unwrap()
    };
    assert_eq!(name(&private, 801), "\"Wren Writer\"");
    assert_eq!(name(&private, 802), "\"\"");
    // Their meta likewise, as empty as a user's that is missing.
    let bio = |theme: &Theme, user: u64| {
        let args = format!("[\"description\", {user}]");
        told(theme, "get_the_author_meta", &args).unwrap()
    };
    let note = |theme: &Theme, user: u64| {
        let args = format!("[{user}, \"ext_note_a\", true]");
        told(theme, "get_user_meta", &args).unwrap()
    };
    assert_eq!(bio(&private, 801), "\"Writes <em>words<\\/em>\"");
    assert_eq!(bio(&private, 802), "\"\"");
    assert_eq!(note(&private, 802), "\"\"");
    assert_eq!(note(&private, 999), "\"\"");
    let login = told(&private, "get_the_author_meta", "[\"user_login\", 802]");
    assert_eq!(login, Ok("\"\"".into()));
    let printed = |user: u64| {
        let args = format!("[\"nicename\", {user}]");
        told(&private, "the_author_meta", &args).unwrap()
    };
    assert_eq!(printed(801), "\"writer-one\"");
    assert_eq!(printed(802), "\"\"");
    // When a user registered is told of a public user only.
    let since = |theme: &Theme, field: &str, user: u64| {
        let args = format!("[\"{field}\", {user}]");
        told(theme, "get_the_author_meta", &args).unwrap()
    };
    assert_eq!(
        since(&private, "user_registered", 801),
        "\"2026-11-01 00:00:00\""
    );
    assert_eq!(
        since(&private, "registered", 801),
        "\"2026-11-01 00:00:00\""
    );
    assert_eq!(since(&private, "user_registered", 802), "\"\"");
    assert_eq!(since(&private, "user_registered", 999), "\"\"");
    let home = "http:\\/\\/127.0.0.1:8081\\/";
    assert_eq!(url(&private, 801), format!("\"{home}?author=801\""));
    assert_eq!(url(&private, 802), format!("\"{home}?author=0\""));
    assert_eq!(url(&private, -5), format!("\"{home}?author=0\""));
    let (public, _site) = reading(true).await;
    assert_eq!(name(&public, 802), "\"Rae Reader\"");
    assert_eq!(bio(&public, 802), "\"Reads\"");
    assert_eq!(note(&public, 802), "\"seen\"");
    assert_eq!(url(&public, 802), format!("\"{home}?author=802\""));
    // As PHP links a user that is missing, or no user's ID.
    assert_eq!(url(&public, 999), format!("\"{home}?author=999\""));
    assert_eq!(url(&public, -5), format!("\"{home}?author=-5\""));
    // A site that lists no users to visitors lists none to an extension.
    let authors = "[{\"has_published_posts\":true,\"number\":10,\"orderby\":\"ID\"}]";
    let listed = |theme: &Theme| told(theme, "get_users", authors).unwrap();
    assert!(
        listed(&private).starts_with("[{\"ID\":1,"),
        "{}",
        listed(&private)
    );
    let (hidden, _site) = reading_users(false, false).await;
    assert_eq!(listed(&hidden), "[]");
    assert_eq!(name(&hidden, 801), "\"\"");
    assert_eq!(bio(&hidden, 801), "\"\"");
    assert_eq!(url(&hidden, 801), format!("\"{home}?author=0\""));
    let (archived, _site) = reading_users(true, false).await;
    assert!(listed(&archived).starts_with("[{\"ID\":1,"));
    assert_eq!(name(&archived, 802), "\"Rae Reader\"");
}

/// `get_user_by()` by slug, login or email: the value trimmed, a login
/// sanitized, and only a user the site shows found.
#[tokio::test(flavor = "multi_thread")]
async fn users_are_found_by_slug_login_and_email() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let by = |theme: &Theme, field: &str, value: &str| {
        let args = json_encode(&Value::Array(vec![
            (Key::Int(0), Value::String(field.into())),
            (Key::Int(1), Value::String(value.into())),
        ]))
        .unwrap();
        let found = told(theme, "get_user_by", &String::from_utf8(args).unwrap()).unwrap();
        found.split(',').next().unwrap_or_default().to_string()
    };
    let (public, _site) = reading(true).await;
    let reader = "{\"ID\":802";
    assert_eq!(by(&public, "slug", " reader\n"), reader);
    assert_eq!(by(&public, "login", "<b>reader</b>"), reader);
    assert_eq!(by(&public, "email", "reader@example.test"), reader);
    for (field, value) in [("slug", "nobody"), ("login", " "), ("email", "0")] {
        assert_eq!(by(&public, field, value), "false", "{field} {value}");
    }
    let (private, _site) = reading(false).await;
    assert_eq!(by(&private, "slug", "reader"), "false");
    assert_eq!(by(&private, "slug", "writer-one"), "{\"ID\":801");
    assert_eq!(
        told(&public, "get_user_by", "[\"nicename\", \"reader\"]"),
        unserved()
    );
    // An ID is a number here, not its text.
    let id = |id: &str| told(&public, "get_user_by", &format!("[\"ID\", {id}]"));
    assert!(id("802").unwrap().starts_with(reader));
    assert_eq!(id("0"), Ok("false".to_string()));
    assert_eq!(id("\"802\""), unserved());
    // An empty value finds no one before its field is looked at.
    assert_eq!(
        told(&public, "get_user_by", "[\"nicename\", \" \"]"),
        Ok("false".to_string())
    );
}

/// Outside a request that serves the site nothing is read, and a database
/// error is the call's.
#[tokio::test(flavor = "multi_thread")]
async fn reads_need_the_request_s_site() {
    let theme = Theme::default();
    let no_site = Err("the site is not read here".to_string());
    assert_eq!(told(&theme, "get_permalink", "[1]"), no_site);
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    theme.read_from(&site);
    let link = told(&theme, "get_permalink", "[1]");
    assert_eq!(link, Ok("\"http:\\/\\/127.0.0.1:8081\\/?p=1\"".into()));
    drop(site);
    assert_eq!(told(&theme, "get_permalink", "[1]"), no_site);
    let mut broken = Arc::try_unwrap(site_on(&hyscribe_testkit::fixture_database(), "").await)
        .ok()
        .unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    theme.read_from(&broken);
    let error = told(&theme, "get_permalink", "[1]").unwrap_err();
    assert!(error.contains("missing_"), "{error}");
}

/// `get_post_field( 'post_content' )` reads the stored content of a post of
/// a readable type, as the other text fields do.
#[tokio::test(flavor = "multi_thread")]
async fn post_content_is_a_field_read() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading(true).await;
    let content = told(&theme, "get_post_field", "[\"post_content\", 1]").unwrap();
    assert!(content.starts_with("\"<!-- wp:paragraph"), "{content}");
}

/// [`reading`] over a site where the extension registered the taxonomies
/// `ext_kind` (hierarchical, on `ext_item` and `post`) and `ext_flat`.
async fn reading_taxonomies() -> (Theme, Arc<Site>) {
    let db = crate::extensions::tests::reads_content().await;
    let mut site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let kind = json_decode(br#"{"hierarchical":true,"label":"Kinds"}"#).unwrap();
    let flat = json_decode(br#"{"public":false}"#).unwrap();
    let object_types = ["ext_item".to_string(), "post".to_string()];
    let taxonomies = vec![
        Taxonomy::registered("ext_kind", &object_types, &kind),
        Taxonomy::registered("ext_flat", &["ext_item".to_string()], &flat),
    ];
    site.rewriter = Arc::new(crate::rewrite::Rewriter::of_types(Vec::new(), taxonomies));
    let site = Arc::new(site);
    let theme = Theme::default();
    theme.read_from(&site);
    (theme, site)
}

/// `taxonomy_exists()`, `get_taxonomy()`, `get_taxonomies()` and
/// `get_object_taxonomies()` list the taxonomies core registers that an
/// extension reads and those it registered, in the order they are
/// registered, as `WP_Taxonomy` holds them.
#[tokio::test(flavor = "multi_thread")]
async fn taxonomies_are_discovered() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_taxonomies().await;
    let said = |name: &str, args: &str| told(&theme, name, args).unwrap();
    assert_eq!(said("taxonomy_exists", "[\"category\"]"), "true");
    assert_eq!(said("taxonomy_exists", "[\"ext_kind\"]"), "true");
    assert_eq!(said("taxonomy_exists", "[\"nope\"]"), "false");
    assert_eq!(said("is_taxonomy_hierarchical", "[\"category\"]"), "true");
    assert_eq!(said("is_taxonomy_hierarchical", "[\"ext_kind\"]"), "true");
    assert_eq!(said("is_taxonomy_hierarchical", "[\"post_tag\"]"), "false");
    assert_eq!(said("is_taxonomy_hierarchical", "[\"nope\"]"), "false");
    assert_eq!(
        said("get_taxonomy", "[\"post_tag\"]"),
        r#"{"name":"post_tag","label":"Tags","singular_name":"Tag","object_type":["post"],"hierarchical":false,"publicly_queryable":true,"_builtin":true}"#
    );
    let kind = said("get_taxonomy", "[\"ext_kind\"]");
    assert!(kind.contains(r#""label":"Kinds""#), "{kind}");
    assert!(
        kind.contains(r#""object_type":["ext_item","post"]"#),
        "{kind}"
    );
    assert!(kind.contains(r#""hierarchical":true"#), "{kind}");
    assert!(kind.ends_with(r#""_builtin":false}"#), "{kind}");
    assert_eq!(said("get_taxonomy", "[\"nope\"]"), "false");
    // The names, as `array_keys()` gives them; filters are `and`ed.
    let all = r#"{"category":"category","post_tag":"post_tag","post_format":"post_format","ext_kind":"ext_kind","ext_flat":"ext_flat"}"#;
    assert_eq!(said("get_taxonomies", "[]"), all);
    assert_eq!(said("get_taxonomies", "[[], \"names\"]"), all);
    assert_eq!(
        said("get_taxonomies", "[{\"_builtin\":false}]"),
        r#"{"ext_kind":"ext_kind","ext_flat":"ext_flat"}"#
    );
    let hierarchical = "[{\"hierarchical\":true,\"publicly_queryable\":true}]";
    assert_eq!(
        said("get_taxonomies", hierarchical),
        r#"{"category":"category","ext_kind":"ext_kind"}"#
    );
    let own = "[{\"object_type\":[\"ext_item\"]}]";
    assert_eq!(said("get_taxonomies", own), r#"{"ext_flat":"ext_flat"}"#);
    let objects = said("get_taxonomies", "[{\"_builtin\":false},\"objects\"]");
    assert!(
        objects.starts_with(r#"{"ext_kind":{"name":"ext_kind","#),
        "{objects}"
    );
    assert!(
        objects.contains(r#","ext_flat":{"name":"ext_flat","#),
        "{objects}"
    );
    assert_eq!(
        said("get_object_taxonomies", "[\"post\"]"),
        r#"["category","post_tag","post_format","ext_kind"]"#
    );
    assert_eq!(
        said("get_object_taxonomies", "[\"ext_item\", \"names\"]"),
        r#"["ext_kind","ext_flat"]"#
    );
    assert_eq!(said("get_object_taxonomies", "[\"page\"]"), "[]");
    let by_name = said("get_object_taxonomies", "[\"ext_item\", \"objects\"]");
    assert!(by_name.starts_with(r#"{"ext_kind":{"#), "{by_name}");
    // What PHP answers and the host does not port.
    for (name, args) in [
        ("get_taxonomies", "[1]"),
        ("get_taxonomies", "[[], \"other\"]"),
        ("get_taxonomies", "[{\"public\":true}]"),
        ("get_taxonomies", "[{\"hierarchical\":1}]"),
        ("get_taxonomies", "[{\"object_type\":1}]"),
        ("get_taxonomies", "[[true]]"),
        ("get_object_taxonomies", "[1]"),
        ("get_object_taxonomies", "[\"post\", \"other\"]"),
    ] {
        assert_eq!(told(&theme, name, args), unserved(), "{name} {args}");
    }
}

/// `get_term_by()` reads a term by its ID or its slug, `false` for none.
#[tokio::test(flavor = "multi_thread")]
async fn terms_are_found_by_slug_and_id() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_taxonomies().await;
    let by = |field: &str, value: &str, taxonomy: &str| {
        told(
            &theme,
            "get_term_by",
            &format!("[\"{field}\", {value}, \"{taxonomy}\"]"),
        )
    };
    let child = r#"{"term_id":812,"name":"Child","slug":"child","taxonomy":"category","description":"","parent":811,"count":1}"#;
    assert_eq!(by("slug", "\"child\"", "category"), Ok(child.into()));
    // The slug is sanitized as the term query does.
    assert_eq!(by("slug", "\"Child \"", "category"), Ok(child.into()));
    for field in ["id", "ID", "term_id"] {
        assert_eq!(by(field, "812", "category"), Ok(child.into()), "{field}");
    }
    assert_eq!(by("slug", "\"child\"", "post_tag"), Ok("false".into()));
    assert_eq!(by("id", "812", "post_tag"), Ok("false".into()));
    assert_eq!(by("id", "999", "category"), Ok("false".into()));
    assert_eq!(by("slug", "\"\"", "category"), Ok("false".into()));
    // No such taxonomy: false, as `taxonomy_exists()` fails.
    assert_eq!(by("slug", "\"child\"", "nope"), Ok("false".into()));
    // An own taxonomy without terms.
    assert_eq!(by("slug", "\"child\"", "ext_kind"), Ok("false".into()));
    assert_eq!(by("id", "812", "ext_kind"), Ok("false".into()));
    // A name is compared as the column collates, whatever the case, in its
    // taxonomy only, and asks the database for one row.
    assert_eq!(term_by_name("category", b"Child").limit, Some(1));
    for name in ["Child", "child", "CHILD"] {
        let name = format!("\"{name}\"");
        assert_eq!(by("name", &name, "category"), Ok(child.into()), "{name}");
    }
    assert_eq!(by("name", "\"Child\"", "post_tag"), Ok("false".into()));
    assert_eq!(by("name", "\"\"", "category"), Ok("false".into()));
    assert_eq!(by("name", "\"Nope\"", "category"), Ok("false".into()));
    assert_eq!(by("name", "\"Child\"", "nope"), Ok("false".into()));
    // Any other field, as its case, finds none, as `get_term_by()` does.
    for field in ["Slug", "NAME", "nope", "Id", ""] {
        assert_eq!(
            by(field, "\"child\"", "category"),
            Ok("false".into()),
            "{field}"
        );
        assert_eq!(by(field, "812", "category"), Ok("false".into()), "{field}");
    }
    // Not ported: a name the filters of a term's name would change, a field
    // of another table, a slug that is no string, an ID that is none.
    for name in [
        "\"a b\"",
        "\"a<b>\"",
        "\" a\"",
        "\"a \"",
        "\"a  b\"",
        "\" \"",
        "\"a%20b\"",
        "\"R&D\"",
        "1",
    ] {
        let said = by("name", name, "category");
        if name == "\"a b\"" {
            assert_eq!(said, Ok("false".into()), "{name}");
        } else {
            assert_eq!(said, unserved(), "{name}");
        }
    }
    for (field, value) in [
        ("term_taxonomy_id", "812"),
        ("slug", "1"),
        ("id", "0"),
        ("id", "\"812\""),
    ] {
        assert_eq!(by(field, value, "category"), unserved(), "{field} {value}");
    }
}

/// `get_terms()` also takes `include` and a taxonomy an extension
/// registered, and keeps its bounds.
#[tokio::test(flavor = "multi_thread")]
async fn terms_are_listed_by_include_and_of_own_taxonomies() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_taxonomies().await;
    let ids = |more: &str| {
        let args = format!("[{{\"number\":10,\"hide_empty\":false,\"fields\":\"ids\"{more}}}]");
        told(&theme, "get_terms", &args)
    };
    let tags = |more: &str| ids(&format!(",\"taxonomy\":\"post_tag\"{more}"));
    assert_eq!(tags(",\"include\":[822,821]"), Ok("[821,822]".into()));
    assert_eq!(
        tags(",\"include\":[822,821],\"orderby\":\"include\""),
        Ok("[822,821]".into())
    );
    assert_eq!(tags(",\"include\":[822,999]"), Ok("[822]".into()));
    assert_eq!(tags(",\"include\":[]"), Ok("[821,822]".into()));
    assert_eq!(tags(",\"include\":null"), Ok("[821,822]".into()));
    // Only terms of the taxonomy.
    assert_eq!(tags(",\"include\":[812]"), Ok("[]".into()));
    for bad in [
        ",\"include\":[0]",
        ",\"include\":[\"821\"]",
        ",\"include\":821",
    ] {
        assert_eq!(tags(bad), unserved(), "{bad}");
    }
    let many: Vec<String> = (1..=1001).map(|id| id.to_string()).collect();
    assert_eq!(
        tags(&format!(",\"include\":[{}]", many.join(","))),
        unserved()
    );
    // An extension's own taxonomies, hierarchical or not, hold none here.
    for taxonomy in ["ext_kind", "ext_flat"] {
        let own = ids(&format!(",\"taxonomy\":\"{taxonomy}\""));
        assert_eq!(own, Ok("[]".into()), "{taxonomy}");
        let used = format!("[{{\"taxonomy\":\"{taxonomy}\",\"number\":5,\"fields\":\"ids\"}}]");
        assert_eq!(
            told(&theme, "get_terms", &used),
            Ok("[]".into()),
            "{taxonomy}"
        );
    }
    // Core's others are not listed.
    assert_eq!(ids(",\"taxonomy\":\"nav_menu\""), unserved());
}

/// `get_terms()` finds terms by `search`, `slug`, `name` and `child_of`, as
/// the term query does, in bounds; `get_term_children()` lists what is below
/// a term.
#[tokio::test(flavor = "multi_thread")]
async fn terms_are_found_by_text_and_by_place_in_the_tree() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_taxonomies().await;
    let ids = |more: &str| {
        let args = format!(
            "[{{\"taxonomy\":\"category\",\"number\":10,\"hide_empty\":false,\"fields\":\"ids\"{more}}}]"
        );
        told(&theme, "get_terms", &args)
    };
    let all = Ok("[812,813,811,1]".to_string());
    let found = |ids: &str| Ok(ids.to_string());
    assert_eq!(ids(",\"search\":\"ar\""), found("[811]"));
    assert_eq!(ids(",\"search\":\"hil\""), found("[812]"));
    // A `%` is no wildcard; "0" and "" are no search.
    assert_eq!(ids(",\"search\":\"%\""), found("[]"));
    assert_eq!(ids(",\"search\":\"zzz\""), found("[]"));
    assert_eq!(ids(",\"search\":\"0\""), all);
    assert_eq!(ids(",\"name__like\":\"0\""), all);
    assert_eq!(ids(",\"search\":\"\""), all);
    assert_eq!(ids(",\"search\":null"), all);
    // Slugs are sanitized, names compared as they are.
    assert_eq!(ids(",\"slug\":\"Child \""), found("[812]"));
    assert_eq!(
        ids(",\"slug\":[\"Parent\",\"child\",\"nope\"]"),
        found("[812,811]")
    );
    assert_eq!(ids(",\"slug\":\"!!!\""), found("[]"));
    assert_eq!(ids(",\"slug\":[]"), all);
    assert_eq!(ids(",\"slug\":\"\""), all);
    assert_eq!(ids(",\"slug\":null"), all);
    assert_eq!(ids(",\"name\":\"\""), all);
    assert_eq!(ids(",\"name\":null"), all);
    assert_eq!(ids(",\"name\":\"PARENT\""), found("[811]"));
    assert_eq!(ids(",\"name\":[\"parent\",\"EMPTY\"]"), found("[813,811]"));
    assert_eq!(ids(",\"name\":\"Child\",\"slug\":\"parent\""), found("[]"));
    // Below a term, in the taxonomy it is of.
    assert_eq!(ids(",\"child_of\":811"), found("[812]"));
    assert_eq!(ids(",\"child_of\":812"), found("[]"));
    assert_eq!(ids(",\"child_of\":-811"), found("[]"));
    assert_eq!(ids(",\"child_of\":null"), all);
    assert_eq!(ids(",\"child_of\":811,\"search\":\"chi\""), found("[812]"));
    // Not served: the types and the sizes PHP would take another way.
    let long = "a".repeat(201);
    let many = vec!["\"a\""; 101].join(",");
    for bad in [
        ",\"search\":1".to_string(),
        format!(",\"search\":\"{long}\""),
        ",\"slug\":1".to_string(),
        ",\"slug\":[1]".to_string(),
        format!(",\"slug\":\"{long}\""),
        format!(",\"slug\":[{many}]"),
        format!(",\"name\":\"{long}\""),
        format!(",\"name\":[{many}]"),
        ",\"name\":[[]]".to_string(),
        ",\"name\":\"<b>\"".to_string(),
        ",\"child_of\":true".to_string(),
        ",\"child_of\":1.5".to_string(),
    ] {
        assert_eq!(ids(&bad), unserved(), "{bad}");
    }
    let children = |id: &str, taxonomy: &str| {
        told(
            &theme,
            "get_term_children",
            &format!("[{id}, \"{taxonomy}\"]"),
        )
    };
    assert_eq!(children("811", "category"), found("[812]"));
    assert_eq!(children("812", "category"), found("[]"));
    assert_eq!(children("999", "category"), found("[]"));
    assert_eq!(children("0", "category"), found("[]"));
    assert_eq!(children("-3", "category"), found("[]"));
    assert_eq!(children("811", "post_tag"), found("[]"));
    assert_eq!(children("811", "ext_kind"), found("[]"));
    assert_eq!(children("811", "nope"), unserved());
    assert_eq!(children("\"811\"", "category"), unserved());
    assert_eq!(told(&theme, "get_term_children", "[811]"), unserved());
}

/// What is below a term: its children by ID, then what is below each in
/// turn; a loop of parents is left where it returns, as is a term its own
/// parent.
#[test]
fn descendants_follow_core_s_order() {
    let tree = |pairs: &[(u64, u64)]| pairs.to_vec();
    let below = |id, pairs: &[(u64, u64)]| descendants(id, tree(pairs));
    let shape = [(7, 1), (2, 1), (5, 2), (3, 2), (9, 5), (4, 0), (8, 7)];
    assert_eq!(below(1, &shape), [2, 7, 3, 5, 9, 8]);
    assert_eq!(below(2, &shape), [3, 5, 9]);
    assert_eq!(below(9, &shape), Vec::<u64>::new());
    assert_eq!(below(4, &shape), Vec::<u64>::new());
    assert_eq!(below(1, &[(2, 1), (3, 2), (1, 3)]), [2, 3, 1]);
    assert_eq!(below(1, &[(2, 1), (2, 2)]), [2, 2]);
    assert_eq!(below(2, &[(2, 2)]), [2]);
}

/// `user_can()` answers for any user as PHP's does, for a post of a type
/// the extension may read when it takes one, and nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn any_user_s_capabilities_are_read() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading(true).await;
    let can = |user: &str, capability: &str, more: &str| {
        told(
            &theme,
            "user_can",
            &format!("[{user}, \"{capability}\"{more}]"),
        )
    };
    let yes = Ok("true".to_string());
    let no = Ok("false".to_string());
    assert_eq!(can("1", "manage_options", ""), yes);
    assert_eq!(can("1", "administrator", ""), yes);
    assert_eq!(can("801", "manage_options", ""), no);
    assert_eq!(can("801", "edit_posts", ""), yes);
    assert_eq!(can("802", "edit_posts", ""), no);
    assert_eq!(can("802", "read", ""), yes);
    // No user, and no such user, can do anything.
    assert_eq!(can("0", "read", ""), no);
    assert_eq!(can("-1", "read", ""), no);
    assert_eq!(can("999", "read", ""), no);
    // A post's capabilities with its ID: the author's own post only.
    assert_eq!(can("801", "edit_post", ", 831"), yes);
    assert_eq!(can("802", "edit_post", ", 831"), no);
    assert_eq!(can("1", "delete_post", ", 831"), yes);
    assert_eq!(can("801", "edit_page", ", 834"), no);
    assert_eq!(can("803", "edit_post", ", 831"), yes);
    assert_eq!(can("803", "edit_page", ", 834"), yes);
    assert_eq!(can("801", "edit_post", ", 832"), no);
    assert_eq!(can("802", "read_post", ", 831"), yes);
    // Without the post, as PHP maps it, none can.
    assert_eq!(can("1", "edit_post", ""), no);
    assert_eq!(can("1", "delete_page", ""), no);
    // A user's capabilities with its ID, whether or not the user is there.
    assert_eq!(can("1", "edit_user", ", 801"), yes);
    assert_eq!(can("1", "edit_user", ", 999"), yes);
    assert_eq!(can("801", "edit_user", ", 801"), yes);
    assert_eq!(can("801", "edit_user", ", 802"), no);
    assert_eq!(can("1", "delete_user", ", 802"), yes);
    assert_eq!(can("801", "delete_user", ", 801"), no);
    assert_eq!(can("1", "promote_user", ", 802"), yes);
    assert_eq!(can("801", "promote_user", ", 802"), no);
    // Not ported: another object's capability, more arguments, an ID that
    // names none, a user that is no integer.
    for (user, capability, more) in [
        ("801", "edit_comment", ", 1"),
        ("801", "edit_post", ", 831, 1"),
        ("801", "edit_post", ", 0"),
        ("801", "edit_post", ", \"831\""),
        ("801", "edit_user", ", 0"),
        ("801", "edit_user", ", 1, 2"),
        ("801", "edit_posts", ", 831"),
        ("\"801\"", "edit_posts", ""),
    ] {
        assert_eq!(
            can(user, capability, more),
            unserved(),
            "{user} {capability}{more}"
        );
    }
    // A post that is none, one a visitor does not see (the draft 3, the
    // private post 833) and one of a type the extension may not read all
    // answer false, though PHP says the administrator may: nothing of what
    // an extension may not read shows in an answer.
    for (user, capability, id) in [
        (801, "edit_post", 999),
        (1, "edit_post", 999),
        (1, "edit_post", 3),
        (1, "read_post", 833),
        (801, "edit_post", 833),
        (801, "delete_post", 833),
    ] {
        let args = format!("[{user}, \"{capability}\", {id}]");
        assert_eq!(told(&theme, "user_can", &args), no, "{args}");
    }
    let (secret, _site) = reading_type("secret").await;
    let hidden = told(&secret, "user_can", "[801, \"edit_post\", 831]");
    assert_eq!(hidden, no);
    let hidden = told(&secret, "user_can", "[1, \"delete_post\", 831]");
    assert_eq!(hidden, no);
}

/// `get_post_types()` and `get_post_type_object()` list the types core
/// registers and those the extension registered that it may read, in the
/// order they are registered, filtered by their booleans, as `WP_Post_Type`
/// holds them; a type it may not read is refused, as one that is none.
#[tokio::test(flavor = "multi_thread")]
async fn post_types_are_discovered() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = crate::extensions::tests::reads_content().await;
    let mut site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let public = json_decode(br#"{"public":true,"hierarchical":true}"#).unwrap();
    let hidden = json_decode(br#"{"public":false}"#).unwrap();
    let types = vec![
        PostType::registered("ext_pub", &public),
        PostType::registered("ext_hid", &hidden),
    ];
    site.rewriter = Arc::new(crate::rewrite::Rewriter::of_types(types, Vec::new()));
    let site = Arc::new(site);
    let theme = Theme::default();
    theme.read_from(&site);
    let said = |name: &str, args: &str| told(&theme, name, args).unwrap();
    let all = r#"{"post":"post","page":"page","attachment":"attachment","ext_pub":"ext_pub","ext_hid":"ext_hid"}"#;
    assert_eq!(said("get_post_types", "[]"), all);
    assert_eq!(said("get_post_types", "[[], \"names\"]"), all);
    assert_eq!(
        said("get_post_types", "[{\"public\":true,\"_builtin\":false}]"),
        r#"{"ext_pub":"ext_pub"}"#
    );
    assert_eq!(
        said("get_post_types", "[{\"hierarchical\":true}]"),
        r#"{"page":"page","ext_pub":"ext_pub"}"#
    );
    assert_eq!(
        said("get_post_types", "[{\"publicly_queryable\":false}]"),
        r#"{"page":"page","ext_hid":"ext_hid"}"#
    );
    assert_eq!(
        said("get_post_types", "[{\"exclude_from_search\":true}]"),
        r#"{"ext_hid":"ext_hid"}"#
    );
    let objects = said("get_post_types", "[{\"_builtin\":true},\"objects\"]");
    assert!(
        objects.starts_with(r#"{"post":{"name":"post","label":"Posts","public":true,"#),
        "{objects}"
    );
    assert!(objects.contains(r#""attachment":{"name":"attachment","label":"Media""#));
    assert_eq!(
        said("get_post_type_object", "[\"page\"]"),
        r#"{"name":"page","label":"Pages","public":true,"publicly_queryable":false,"hierarchical":true,"exclude_from_search":false,"_builtin":true}"#
    );
    let own = said("get_post_type_object", "[\"ext_hid\"]");
    assert!(own.contains(r#""public":false"#), "{own}");
    assert!(own.contains(r#""exclude_from_search":true"#), "{own}");
    assert!(own.ends_with(r#""_builtin":false}"#), "{own}");
    // A type the manifest names that nothing registered.
    assert_eq!(said("get_post_type_object", "[\"ext_gone\"]"), "false");
    // The ones it may not read: the answer is the same for a type there is.
    let refused = told(&theme, "get_post_type_object", "[\"secret\"]");
    assert_eq!(refused, Err(UNREADABLE.into()));
    let listed = told(&theme, "get_post_types", "[]").unwrap();
    assert!(!listed.contains("secret"), "{listed}");
    for (name, args) in [
        ("get_post_types", "[1]"),
        ("get_post_types", "[[], \"other\"]"),
        ("get_post_types", "[{\"label\":true}]"),
        ("get_post_types", "[{\"public\":1}]"),
        ("get_post_types", "[[true]]"),
        ("get_post_type_object", "[1]"),
    ] {
        assert_eq!(told(&theme, name, args), unserved(), "{name} {args}");
    }
}

/// `get_post_field()` of the four date fields reads that field's own
/// column.
#[tokio::test(flavor = "multi_thread")]
async fn post_dates_are_field_reads() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = crate::extensions::tests::reads_content().await;
    crate::tests::private_views::execute(
        &db,
        "UPDATE wp_posts SET post_date_gmt = '2026-11-02 09:09:09', post_modified = '2026-11-05 11:11:11', \
         post_modified_gmt = '2026-11-05 12:12:12' WHERE ID = 831",
    )
    .await;
    let site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let site = Arc::new(site);
    let theme = Theme::default();
    theme.read_from(&site);
    let said = |field: &str| told(&theme, "get_post_field", &format!("[\"{field}\", 831]"));
    assert_eq!(said("post_date"), Ok("\"2026-11-02 10:00:00\"".into()));
    assert_eq!(said("post_date_gmt"), Ok("\"2026-11-02 09:09:09\"".into()));
    assert_eq!(said("post_modified"), Ok("\"2026-11-05 11:11:11\"".into()));
    assert_eq!(
        said("post_modified_gmt"),
        Ok("\"2026-11-05 12:12:12\"".into())
    );
}

/// `get_post_field()` of `ping_status`, `to_ping` and `pinged` reads the
/// columns of that name: the status as `comment_status` is read, of any
/// post of a readable type, the addresses as the content is, of a post a
/// visitor sees; none for a post that is gone.
#[tokio::test(flavor = "multi_thread")]
async fn ping_fields_are_field_reads() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = crate::extensions::tests::reads_content().await;
    let update = "UPDATE wp_posts SET ping_status = 'closed', \
         to_ping = 'http://a.test/x\nhttp://b.test/y', pinged = 'http://c.test/z' WHERE ID = 831";
    crate::tests::private_views::execute(&db, update).await;
    let theme_of = async |db: &hyscribe_config::Database| {
        let site = Arc::try_unwrap(site_on(db, "").await).ok().unwrap();
        let site = Arc::new(site);
        let theme = Theme::default();
        theme.read_from(&site);
        (theme, site)
    };
    let (theme, _site) = theme_of(&db).await;
    let said =
        |field: &str, id: u64| told(&theme, "get_post_field", &format!("[\"{field}\", {id}]"));
    assert_eq!(said("ping_status", 831), Ok("\"closed\"".into()));
    assert_eq!(
        said("to_ping", 831),
        Ok("\"http:\\/\\/a.test\\/x\\nhttp:\\/\\/b.test\\/y\"".into())
    );
    assert_eq!(said("pinged", 831), Ok("\"http:\\/\\/c.test\\/z\"".into()));
    // A post that is gone has none, as for the other fields.
    for field in ["ping_status", "to_ping", "pinged"] {
        assert_eq!(said(field, 999_999), Ok("\"\"".into()), "{field}");
    }
    // A draft shows its status, but not the addresses.
    let draft = "UPDATE wp_posts SET post_status = 'draft' WHERE ID = 831";
    crate::tests::private_views::execute(&db, draft).await;
    let (theme, _site) = theme_of(&db).await;
    let said = |field: &str| told(&theme, "get_post_field", &format!("[\"{field}\", 831]"));
    assert_eq!(said("ping_status"), Ok("\"closed\"".into()));
    for field in ["to_ping", "pinged"] {
        assert_eq!(said(field), Err(HIDDEN.to_string()), "{field}");
    }
}

/// A search that is no text and an argument `get_terms()` is not served
/// with are refused.
#[tokio::test(flavor = "multi_thread")]
async fn terms_are_not_found_by_what_is_no_text() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let (theme, _site) = reading_taxonomies().await;
    let asked = |name: &str, value: Value| {
        let mut args = json_decode(br#"{"taxonomy":"category","number":10}"#).unwrap();
        let Value::Array(entries) = &mut args else {
            panic!("{args:?}");
        };
        entries.push((Key::String(name.as_bytes().to_vec()), value));
        let call = ContextCall::Get("get_terms".into(), vec![args]);
        theme.context(&call, &open)
    };
    assert!(asked("search", Value::String(b"a".to_vec())).is_ok());
    let binary = Value::String(vec![0xff]);
    for (name, value) in [
        ("search", binary.clone()),
        ("name__like", binary.clone()),
        ("slug", binary.clone()),
        ("name", binary),
        ("meta_key", Value::String(b"a".to_vec())),
    ] {
        assert_eq!(asked(name, value), Err(UNSERVED.into()), "{name}");
    }
}

/// A chain of `count` categories and as many pages, each the parent of the
/// next, the first of each under the last when `looped`.
fn chains(count: u64, looped: bool) -> String {
    let above = |n: u64, from: u64| match n {
        1 if looped => from + count,
        1 => 0,
        n => from + n - 1,
    };
    let rows = |row: &dyn Fn(u64) -> String| (1..=count).map(row).collect::<Vec<_>>().join(", ");
    let terms = rows(&|n| format!("({}, 'Chain {n}', 'c{n}', 0)", 500_000 + n));
    let parents = |n| above(n, 500_000);
    let kinds = rows(&|n| {
        let id = 500_000 + n;
        format!("({id}, {id}, 'category', '', {}, 0)", parents(n))
    });
    let pages = rows(&|n| {
        let (id, parent) = (600_000 + n, above(n, 600_000));
        format!(
            "({id}, 1, '2026-01-01 00:00:00', '2026-01-01 00:00:00', '', 'Page {n}', '', \
             'publish', 'closed', 'closed', 'p{n}', '', '', '2026-01-01 00:00:00', \
             '2026-01-01 00:00:00', '', {parent}, 'page')"
        )
    });
    format!(
        "INSERT INTO wp_terms (term_id, name, slug, term_group) VALUES {terms};\n\
         INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, parent, \
         count) VALUES {kinds};\n\
         INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, \
         post_title, post_excerpt, post_status, comment_status, ping_status, post_name, to_ping, \
         pinged, post_modified, post_modified_gmt, post_content_filtered, post_parent, post_type) \
         VALUES {pages};\n"
    )
}

/// A request's reads over `content`, and the site they read.
async fn requested(content: &str) -> (Theme, Arc<Site>) {
    let db = crate::extensions::tests::content_reads(content).await;
    let site = site_on(&db, "permalink_structure=/%25postname%25/").await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let page = site.db.for_request().of_page();
    let site = Arc::new(Site { db: page, ..site });
    let theme = Theme::default();
    theme.read_from(&site);
    (theme, site)
}

/// How many statements the server ran on every connection.
async fn statements() -> u64 {
    use sqlx::{ConnectOptions, Row};
    let config = hyscribe_testkit::fixture_database();
    let at = sqlx::mysql::MySqlConnectOptions::new()
        .host(&config.host)
        .port(config.port)
        .username(&config.user)
        .password(config.password.expose());
    let mut conn = at.connect().await.unwrap();
    let status = sqlx::raw_sql("SHOW GLOBAL STATUS LIKE 'Com_stmt_execute'");
    let row = status.fetch_one(&mut conn).await.unwrap();
    row.get::<String, _>(1).parse().unwrap()
}

/// The path of slugs from `from` down to `to`, `prefix` before each.
fn path(prefix: &str, numbers: impl Iterator<Item = u64>) -> String {
    let names = numbers.map(|n| format!("{prefix}{n}"));
    names.collect::<Vec<_>>().join("\\/")
}

/// The links of a chain of parents, and of a loop of them, which ends.
#[tokio::test(flavor = "multi_thread")]
async fn links_name_each_parent_once_and_a_loop_of_them_ends() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    const COUNT: u64 = 40;
    for looped in [false, true] {
        let (theme, _site) = requested(&chains(COUNT, looped)).await;
        for n in 1..=COUNT {
            // Up a loop, all the others come before it, each once.
            let first = if looped { n + 1 } else { COUNT + 1 };
            let numbers = || (first..=COUNT).chain(1..=n);
            let category = path("c", numbers());
            let link = told(
                &theme,
                "get_term_link",
                &format!("[{}, \"category\"]", 500_000 + n),
            );
            let expected = format!("\"http:\\/\\/127.0.0.1:8081\\/category\\/{category}\\/\"");
            assert_eq!(link.unwrap(), expected);
            let page = path("p", numbers());
            let link = told(&theme, "get_permalink", &format!("[{}]", 600_000 + n));
            let expected = format!("\"http:\\/\\/127.0.0.1:8081\\/{page}\\/\"");
            assert_eq!(link.unwrap(), expected);
        }
    }
}

/// What a product list of 60 costs an extension through `context.get`, and
/// the links of 1,000 categories in one chain: `cargo test --release -p
/// hyscribe-http --lib -- --ignored --nocapture request_costs`.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "a measurement"]
async fn request_costs() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    // 60 posts of no parent, copied from the pages.
    let columns = "post_author, post_date, post_date_gmt, post_content, post_title, post_excerpt, \
        post_status, comment_status, ping_status, post_name, to_ping, pinged, post_modified, \
        post_modified_gmt, post_content_filtered";
    let posts = format!(
        "INSERT INTO wp_posts (ID, {columns}) SELECT ID + 100000, {columns} FROM wp_posts \
         WHERE ID BETWEEN 600001 AND 600060;\n"
    );
    let content = [chains(1_000, false), posts].concat();
    let (theme, _site) = requested(&content).await;
    let timed = async |what: &str, calls: &[(&str, String)]| {
        let before = statements().await;
        let started = std::time::Instant::now();
        for (name, args) in calls {
            told(&theme, name, args).unwrap();
        }
        let took = started.elapsed();
        let ran = statements().await - before;
        eprintln!("{what}: {} calls, {ran} statements, {took:?}", calls.len());
    };
    let product = |id: u64| {
        let fields = ["post_title", "post_name", "post_excerpt", "post_date"];
        let fields = fields.map(|field| ("get_post_field", format!("[\"{field}\", {id}]")));
        let terms = ["category", "post_tag", "post_format"];
        let terms = terms.map(|of| ("get_the_terms", format!("[{id}, \"{of}\"]")));
        let link = [
            ("get_permalink", format!("[{id}]")),
            ("get_term_link", "[1, \"category\"]".to_string()),
        ];
        [&fields[..], &terms, &link].concat()
    };
    let list: Vec<_> = (700_001..=700_060).flat_map(product).collect();
    timed("a list of 60", &list).await;
    timed("the same list again", &list).await;
    let links = |from: u64, name: &'static str, rest: &str| {
        let args = |n| (name, format!("[{}{rest}]", from + n));
        (1..=1_000).map(args).collect::<Vec<_>>()
    };
    timed(
        "1,000 categories",
        &links(500_000, "get_term_link", ", \"category\""),
    )
    .await;
    timed("1,000 pages", &links(600_000, "get_permalink", "")).await;
    page_costs().await;
}

/// What the front page, whose menu lists the 1,000 pages in one chain, and
/// 100 of the categories in the REST API cost without an extension.
async fn page_costs() {
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let site = site_on(&config, "permalink_structure=/%25postname%25/").await;
    for path in [
        "/",
        "/?page_id=601000",
        "/?rest_route=/wp/v2/categories&per_page=100&orderby=id&order=desc",
    ] {
        let before = statements().await;
        let started = std::time::Instant::now();
        let request = axum::http::Request::builder()
            .uri(path)
            .header(axum::http::header::HOST, "127.0.0.1:8081")
            .extension(crate::Peer(std::net::Ipv4Addr::LOCALHOST.into()))
            .body(axum::body::Body::empty())
            .unwrap();
        let reply = tower::ServiceExt::oneshot(crate::router(site.clone()), request).await;
        let (parts, body) = reply.unwrap().into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let took = started.elapsed();
        let (ran, bytes) = (statements().await - before, body.len());
        let status = parts.status;
        eprintln!("{path}: 1 calls, {status}, {bytes} bytes, {ran} statements, {took:?}");
    }
}
