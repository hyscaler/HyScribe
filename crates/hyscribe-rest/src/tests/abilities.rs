// SPDX-License-Identifier: AGPL-3.0-or-later

//! `the Abilities API (`/wp-abilities/v1`)` answered as PHP 7.2
//! answers them for a visitor and each role, over the default install.

#[test]
fn abilities_answer_as_php() {
    let goldens = [(
        super::content::default_install(),
        include_str!("../../tests/golden/abilities.tsv"),
        false,
    )];
    let (failures, not_served) = super::mismatches(&goldens, true, &|case| {
        // PHP's answers a visitor and the wrong methods get never reach
        // the ability that reads the PHP environment.
        case.status == 200
            && case.method == "GET"
            && case.target.contains("get-environment-info/run")
    });
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 1);
}

/// Ipsum's ability is registered while Ipsum is the active theme: listed,
/// filtered and read as PHP does, and refused (501) where PHP runs it.
#[test]
fn a_theme_s_ability_answers_as_php() {
    static CONTENT: std::sync::OnceLock<super::Content> = std::sync::OnceLock::new();
    let content = CONTENT.get_or_init(|| {
        super::content::default_install_with(include_str!(
            "../../../../reference/rest/abilities-ipsum.sql"
        ))
    });
    let golden = include_str!("../../tests/golden/abilities-ipsum.tsv");
    let guide_runs = |case: &super::RestCase| case.status == 200 && case.target.contains("/run");
    let (failures, not_served) = super::mismatches(&[(content, golden, false)], true, &guide_runs);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 1);
}

/// The content query over posts and pages of every status, by each role,
/// in the time zone of Kolkata, as PHP answers it.
#[test]
fn content_queries_answer_as_php() {
    static CONTENT: std::sync::OnceLock<super::Content> = std::sync::OnceLock::new();
    let content = CONTENT.get_or_init(|| {
        super::content::default_install_with(include_str!(
            "../../../../reference/rest/abilities-content.sql"
        ))
    });
    let golden = include_str!("../../tests/golden/abilities-content.tsv");
    let (failures, not_served) = super::mismatches(&[(content, golden, false)], true, &|_| false);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 0);
}

/// A deliberate difference (docs/COMPATIBILITY.md): drafts asked for by an
/// author are their own alone, in the list and its total; an editor gets
/// everyone's, as in PHP.
#[test]
fn content_queries_count_only_the_drafts_the_user_may_see() {
    let content = super::content::default_install_with(include_str!(
        "../../../../reference/rest/abilities-content.sql"
    ));
    let content: &'static Content = Box::leak(Box::new(content));
    let target = run_of(
        "content-query",
        "&input[where][type]=post&input[where][status][]=draft&input[fields][]=id",
    );
    let page = |who| body(&asked(content, who, &target, false));
    let author = page("author");
    assert!(
        author.contains(r#"{"id":9803}"#) && !author.contains("9816"),
        "{author}"
    );
    assert!(author.contains(r#""total":1,"#), "{author}");
    let editor = page("editor");
    assert!(
        editor.contains("9803") && editor.contains("9816"),
        "{editor}"
    );
    assert!(editor.contains(r#""total":2,"#), "{editor}");
}

use hyscribe_phpser::parse_str;

use super::{Content, Oracle, Request, Served, content, serve};

fn body(served: &Served) -> String {
    String::from_utf8_lossy(&served.body).into_owned()
}

/// A `GET` of `target` as `who` over `content`, with or without the cookie
/// of a post password.
fn asked(content: &'static Content, who: &str, target: &str, postpass: bool) -> Served {
    let oracle = Oracle::over(content, false);
    let (path, query) = target.split_once('?').unwrap();
    let get = parse_str(query.as_bytes()).as_array().unwrap().to_vec();
    let route = super::route(path, &get);
    // The cookie of the password `secret`, which post 9901 has.
    let cookie = hyscribe_auth::postpass::hash_post_password_with(b"secret", [3; 6]);
    let user = super::role(who).1;
    let request = Request {
        method: "GET",
        route: &route,
        uri: target.as_bytes(),
        get: &get,
        post: &[],
        cookie_user: user,
        origin: None,
        nonce: (user != 0).then_some(b"%nonce%"),
        own_nonce: None,
        remote_addr: b"",
        postpass: postpass.then_some(&cookie[..]),
        user_agent: None,
        method_override: None,
        content_type: None,
        body: b"",
        host: Some(b"127.0.0.1:8081"),
        now: 0,
        client: None,
    };
    serve(&oracle, &request)
}

fn run_of(name: &str, query: &str) -> String {
    format!("/?rest_route=/wp-abilities/v1/abilities/core/{name}/run{query}")
}

/// The default install with `set` stored and `unset` not stored.
fn options(set: &[(&str, &[u8])], unset: &[&str]) -> &'static Content {
    let default = content::default_install();
    let mut options = default.options.clone();
    for (name, value) in set {
        options.insert((*name).into(), value.to_vec());
    }
    for name in unset {
        options.remove(*name);
    }
    Box::leak(Box::new(Content {
        options,
        users: default.users.clone(),
        usermeta: default.usermeta.clone(),
        ..Content::default()
    }))
}

/// `core/get-site-info` without fields gives all of them in order, a field
/// asked twice once, and the language of the `WPLANG` option.
#[test]
fn site_info_gives_every_field() {
    let default = content::default_install();
    let all = asked(
        default,
        "administrator",
        &run_of("get-site-info", ""),
        false,
    );
    let all = body(&all);
    let order = [
        "name",
        "description",
        "url",
        "wpurl",
        "admin_email",
        "charset",
        "language",
        "version",
    ];
    let at: Vec<usize> = order
        .iter()
        .map(|field| all.find(&format!("\"{field}\":")).unwrap())
        .collect();
    assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{all}");
    assert!(
        all.contains(r#""charset":"UTF-8","language":"en-US""#),
        "{all}"
    );
    let twice = "&input[fields][]=charset&input[fields][]=charset";
    let twice = asked(
        default,
        "administrator",
        &run_of("get-site-info", twice),
        false,
    );
    assert_eq!(body(&twice), r#"{"charset":"UTF-8"}"#);
    let german = options(&[("WPLANG", b"de_DE")], &[]);
    let german = asked(german, "administrator", &run_of("get-site-info", ""), false);
    assert!(body(&german).contains(r#""language":"de-DE""#));
}

/// `core/get-user-info` without fields gives the user's own, in order.
#[test]
fn user_info_gives_every_field() {
    let default = content::default_install();
    let served = asked(
        default,
        "administrator",
        &run_of("get-user-info", ""),
        false,
    );
    let text = body(&served);
    let order = [
        "id",
        "display_name",
        "user_nicename",
        "user_login",
        "roles",
        "locale",
        "first_name",
        "last_name",
        "nickname",
        "description",
        "user_url",
    ];
    let at: Vec<usize> = order
        .iter()
        .map(|field| text.find(&format!("\"{field}\":")).unwrap())
        .collect();
    assert!(at.windows(2).all(|pair| pair[0] < pair[1]), "{text}");
}

/// `core/settings-get` leaves out a setting never stored and with no
/// default, or stored as a value its schema refuses, and reads a boolean
/// stored as the empty string as false.
#[test]
fn settings_leave_out_what_they_cannot_give() {
    let setting = |content, name: &str| {
        let query = format!("&input[fields][]={name}");
        body(&asked(
            content,
            "administrator",
            &run_of("settings-get", &query),
            false,
        ))
    };
    let missing = options(&[], &["default_post_format"]);
    assert_eq!(setting(missing, "default_post_format"), "{}");
    let refused = options(&[("posts_per_page", b"many")], &[]);
    assert_eq!(setting(refused, "posts_per_page"), "{}");
    let stored = options(&[("posts_per_page", b"7")], &[]);
    assert_eq!(setting(stored, "posts_per_page"), r#"{"posts_per_page":7}"#);
    let off = options(&[("use_smilies", b"")], &[]);
    assert_eq!(setting(off, "use_smilies"), r#"{"use_smilies":false}"#);
}

/// A caller who may list users and asks for authors of a type no one views
/// gets no users, without a query.
#[test]
fn users_with_published_posts_of_an_unviewable_type_are_none() {
    let default = content::default_install();
    let query = "&input[where][has_published_posts][]=attachment";
    let served = asked(
        default,
        "administrator",
        &run_of("users-query", query),
        false,
    );
    assert_eq!(served.status, 200);
    assert_eq!(
        body(&served),
        r#"{"items":[],"pagination":{"total":0,"total_pages":0}}"#
    );
}

/// The content query of a post that is password protected where the
/// request carries a password cookie, of content that embeds a page
/// of the site itself, and of a post with no dates stored.
#[test]
fn content_queries_of_posts_that_cannot_be_rendered() {
    let post = |id: u64, date: &str, password: &str, content: &str| {
        format!(
            "('{id}',1,'{date}','{date}','{content}','T{id}','','publish','open','open','{password}','p{id}','','','{date}','{date}','',0,'http://wp.test/?p={id}',0,'post','',0)"
        )
    };
    let state = format!(
        "INSERT INTO `wp_posts` VALUES {},{},{};",
        post(9901, "2026-11-01 10:00:00", "secret", "Hidden"),
        post(
            9902,
            "2026-11-01 10:00:00",
            "",
            "http://127.0.0.1:8081/?p=1"
        ),
        post(9903, "0000-00-00 00:00:00", "", "Undated"),
    );
    let site: &'static Content = Box::leak(Box::new(content::default_install_with(&state)));
    let query = |id: u64, fields: &str| {
        run_of(
            "content-query",
            &format!("&input[where][type]=post&input[where][ids][]={id}{fields}"),
        )
    };
    let content = "&input[fields][]=content";
    let protected = asked(site, "administrator", &query(9901, content), true);
    assert_eq!(protected.status, 200, "{}", body(&protected));
    // A reader who may not edit it sees its content only with a cookie of its password.
    let hidden = asked(site, "subscriber", &query(9901, content), false);
    assert!(!body(&hidden).contains("Hidden"), "{}", body(&hidden));
    let shown = asked(site, "subscriber", &query(9901, content), true);
    assert!(body(&shown).contains("Hidden"), "{}", body(&shown));
    let embeds = asked(site, "administrator", &query(9902, content), false);
    assert_eq!(embeds.status, 200, "{}", body(&embeds));
    let dates = "&input[fields][]=date&input[fields][]=modified.gmt";
    let undated = asked(site, "administrator", &query(9903, dates), false);
    assert_eq!(undated.status, 200, "{}", body(&undated));
    assert!(
        body(&undated).contains(r#""date":{"site":null,"gmt":null},"modified":{"gmt":null}"#),
        "{}",
        body(&undated)
    );
    // A reader who cannot edit has no raw content to be given.
    let raw = "&input[fields][]=content.raw";
    let served = asked(site, "subscriber", &query(9903, raw), false);
    assert!(!body(&served).contains("content"), "{}", body(&served));
    // A field gives only the parts asked for, and none when none is.
    for (fields, has, hasnt) in [
        (
            "&input[fields][]=title.rendered",
            "\"rendered\":\"T9903\"",
            "protected",
        ),
        (
            "&input[fields][]=content.protected",
            "\"protected\":false",
            "rendered",
        ),
    ] {
        let served = asked(site, "administrator", &query(9903, fields), false);
        let text = body(&served);
        assert!(text.contains(has) && !text.contains(hasnt), "{text}");
        assert!(!text.contains("excerpt"), "{text}");
    }
}

/// `format_post()` lets the posts a post renders go without their passwords
/// only where the post itself is protected and the user may edit it.
#[test]
fn a_content_query_unlocks_from_a_protected_post_only() {
    let post = |id: u64, password: &str, content: &str| {
        format!(
            "('{id}',1,'2026-11-01 10:00:00','2026-11-01 10:00:00','{content}','T{id}','','publish','open','open','{password}','p{id}','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://wp.test/?p={id}',0,'post','',0)"
        )
    };
    let list = r#"<!-- wp:query {"query":{"perPage":9,"postType":"post"}} --><!-- wp:post-template --><!-- wp:post-title /--><!-- /wp:post-template --><!-- /wp:query -->"#;
    let state = format!(
        "INSERT INTO `wp_posts` VALUES {},{},{};",
        post(9901, "secret", "Hidden"),
        post(9902, "", list),
        post(9903, "secret", list),
    );
    let site: &'static Content = Box::leak(Box::new(content::default_install_with(&state)));
    super::site::EDITS.set(true);
    for (id, state) in [(9902, "required"), (9903, "protected")] {
        let query = format!(
            "&input[where][type]=post&input[where][ids][]={id}&input[fields][]=content.rendered"
        );
        let served = asked(
            site,
            "administrator",
            &run_of("content-query", &query),
            false,
        );
        let text = body(&served);
        let class = text.split("post-9901 ").nth(1).expect(&text);
        let class = class.split('"').next().unwrap();
        assert!(
            class.contains(&format!("post-password-{state}")),
            "{id}: {class}"
        );
    }
}

/// The users query gives each field it is asked for, an email as it is
/// stored when it is one.
#[test]
fn users_query_gives_the_profile_fields() {
    let default = content::default_install();
    let fields = ["description", "url", "first_name", "last_name", "nickname"]
        .iter()
        .chain(&["locale", "email", "name", "id"])
        .map(|field| format!("&input[fields][]={field}"))
        .collect::<String>();
    let query = format!("{fields}&input[where][ids][]=701");
    let served = asked(
        default,
        "administrator",
        &run_of("users-query", &query),
        false,
    );
    assert_eq!(served.status, 200);
    let text = body(&served);
    for field in [
        "description",
        "url",
        "first_name",
        "last_name",
        "nickname",
        "locale",
        "name",
    ] {
        assert!(text.contains(&format!("\"{field}\":")), "{field} {text}");
    }
    assert!(text.contains(r#""email":"editor@example.test""#), "{text}");
}

/// The users query gives no email for an address that is none.
#[test]
fn users_query_gives_null_for_a_bad_email() {
    let state = "INSERT INTO `wp_users` VALUES (9001,'odd','','odd','not-an-email','','2026-11-01 00:00:00','',0,'odd');";
    let site: &'static Content = Box::leak(Box::new(content::default_install_with(state)));
    let query = "&input[fields][]=email&input[where][ids][]=9001";
    let served = asked(site, "administrator", &run_of("users-query", query), false);
    assert_eq!(served.status, 200, "{}", body(&served));
    assert!(
        body(&served).contains(r#""email":null"#),
        "{}",
        body(&served)
    );
}

/// The `wp-postpass_` cookie of the request reaches what a read renders: a
/// cookie that opens the post leaves it with the `post-password-protected`
/// class and its excerpt in a block, no cookie asks for the password.
#[test]
fn the_password_cookie_reaches_a_read_s_rendering() {
    let state = "INSERT INTO `wp_posts` VALUES ('9901',1,'2026-11-01 10:00:00','2026-11-01 10:00:00','An excerpt','T9901','','publish','open','open','secret','p9901','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://wp.test/?p=9901',0,'post','',0);";
    let site: &'static Content = Box::leak(Box::new(content::default_install_with(state)));
    let classes = "/?rest_route=/wp/v2/posts/9901&_fields=class_list";
    for (cookie, class) in [
        (true, "post-password-protected"),
        (false, "post-password-required"),
    ] {
        let served = asked(site, "administrator", classes, cookie);
        let body = body(&served);
        assert!(body.contains(&format!("\"{class}\"")), "{body}");
    }
    let excerpt = "/?rest_route=/wp/v2/block-renderer/core/post-excerpt&context=edit&post_id=9901";
    let opened = body(&asked(site, "administrator", excerpt, true));
    assert!(opened.contains("An excerpt"), "{opened}");
    let closed = body(&asked(site, "administrator", excerpt, false));
    assert!(!closed.contains("An excerpt"), "{closed}");
    assert!(closed.contains("There is no excerpt because this is a protected post."));
}

/// `core/content-query` checks author visibility with `count_user_posts()`,
/// so `get_usernumposts` decides whether a subscriber sees another author's
/// slug and fails closed when unrun.
#[test]
fn get_usernumposts_decides_visible_author_in_content_query() {
    use std::sync::Arc;

    use hyscribe_model::hooks::scoped;
    use hyscribe_phpser::Value;

    let site = content::default_install_more();
    let target = run_of(
        "content-query",
        "&input[where][type]=post&input[fields][]=author.slug",
    );
    let by_slug = run_of(
        "content-query",
        "&input[where][type]=post&input[where][status][]=draft&input[fields][]=author.slug",
    );
    let run = |who: &str, path: &str| body(&asked(site, who, path, false));
    assert!(run("subscriber", &target).contains(r#""slug":"admin""#));
    let (hidden, _) = hyscribe_testkit::hooks::recorded(
        &[("get_usernumposts", Value::String(b"0".to_vec()))],
        || run("subscriber", &target),
    );
    assert!(!hidden.contains(r#""slug":"admin""#), "{hidden}");
    assert!(hidden.contains(r#""slug":null"#), "{hidden}");
    let broken: Arc<dyn hyscribe_model::hooks::Dispatch> =
        hyscribe_testkit::hooks::unrun(&["get_usernumposts"], None);
    let closed = scoped(&broken, || run("subscriber", &target));
    assert!(!closed.contains(r#""slug":"admin""#), "{closed}");
    assert!(run("editor", &by_slug).contains(r#""slug":null"#));
    let (shown, _) = hyscribe_testkit::hooks::recorded(
        &[("get_usernumposts", Value::String(b"1".to_vec()))],
        || run("editor", &by_slug),
    );
    assert!(shown.contains(r#""slug":"contributor""#), "{shown}");
}
