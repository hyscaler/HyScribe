// SPDX-License-Identifier: AGPL-3.0-or-later

//! The arguments of a list of users against the grants, without a site.

use hyscribe_phpser::json_decode;

use super::*;

const TIME: Duration = Duration::from_millis(5);

/// Every grant a list of users reads.
fn grants() -> Grants {
    let mut grants = Grants {
        profiles: true,
        logins: true,
        user_queries: true,
        ..Grants::default()
    };
    grants.database.personal = true;
    grants
}

fn entries(json: &str) -> Vec<(Key, Value)> {
    let value = json_decode(json.as_bytes()).unwrap();
    value.as_array().unwrap().to_vec()
}

/// The list `json` asks for, its `number` 5, with `grants`.
fn asked(grants: &Grants, json: &str) -> Result<UserList, Unlisted> {
    let mut args = entries(json);
    args.insert(0, (Key::String(b"number".to_vec()), Value::Int(5)));
    UserList::new(grants, (&args, false), TIME)
}

fn query(json: &str) -> UserQuery {
    asked(&grants(), json).unwrap().query
}

fn failed(json: &str) -> &'static str {
    match asked(&grants(), json) {
        Err(Unlisted::Failed(why)) => why,
        other => panic!("{json}: {other:?}"),
    }
}

fn denied(grants: &Grants, json: &str) -> String {
    match asked(grants, json) {
        Err(Unlisted::Denied(why)) => why,
        other => panic!("{json}: {other:?}"),
    }
}

fn names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

/// `get_users()` with `has_published_posts` stays the visitors' list.
#[test]
fn a_list_beyond_published_authors_is_told_apart() {
    let args = |json: &str| [Value::Array(entries(json))];
    let counted = |name: &str, args: &[Value]| of_users(name, args).map(|(_, counted)| counted);
    let wide = args(r#"{"number":5}"#);
    assert_eq!(counted("get_users", &wide), Some(false));
    assert_eq!(counted("WP_User_Query", &wide), Some(true));
    assert_eq!(counted("get_terms", &wide), None);
    let authors = args(r#"{"has_published_posts":true}"#);
    assert_eq!(counted("get_users", &authors), None);
    assert_eq!(counted("WP_User_Query", &authors), Some(true));
    assert_eq!(counted("get_users", &[]), None);
    assert_eq!(counted("get_users", &[Value::Int(1)]), None);
}

#[test]
fn a_list_is_what_wp_user_query_makes_of_its_arguments() {
    let list = asked(&grants(), "{}").unwrap();
    let plain = UserQuery {
        limit: Some(5),
        ..UserQuery::default()
    };
    let expected = UserList {
        query: plain,
        counted: false,
        fields: UserFields::All,
        login: true,
        email: true,
        time: TIME,
        meta: None,
    };
    assert_eq!(list, expected);
    let roles = query(
        r#"{"role":"customer, vip","role__in":["a","b","a"],"role__not_in":"editor","offset":3}"#,
    );
    assert_eq!(roles.every_role, names(&["customer", "vip"]));
    assert_eq!(roles.roles, names(&["a", "b"]));
    assert_eq!(roles.excluded_roles, names(&["editor"]));
    assert_eq!((roles.limit, roles.offset), (Some(5), 3));
    let none = query(r#"{"role":"0","role__in":null,"role__not_in":[]}"#);
    let named = [none.every_role, none.roles, none.excluded_roles];
    assert_eq!(named.concat(), names(&[]));
    assert_eq!(
        query(r#"{"role":["x","y"]}"#).every_role,
        names(&["x", "y"])
    );
    assert_eq!(query(r#"{"role":7}"#).every_role, names(&[]));
    let ids = query(r#"{"include":"3,1 3","exclude":[2]}"#);
    assert_eq!((ids.include, ids.exclude), (vec![3, 1], vec![]));
    let ids = query(r#"{"include":[],"exclude":[2,"-4"]}"#);
    assert_eq!((ids.include, ids.exclude), (vec![], vec![2, 4]));
}

#[test]
fn a_list_is_ordered_by_a_column_of_the_user() {
    for (orderby, order) in [
        ("", UserOrder::Login),
        ("login", UserOrder::Login),
        ("user_login", UserOrder::Login),
        ("nicename", UserOrder::Nicename),
        ("user_nicename", UserOrder::Nicename),
        ("email", UserOrder::Email),
        ("user_email", UserOrder::Email),
        ("url", UserOrder::Url),
        ("user_url", UserOrder::Url),
        ("registered", UserOrder::Registered),
        ("user_registered", UserOrder::Registered),
        ("name", UserOrder::DisplayName),
        ("display_name", UserOrder::DisplayName),
        ("ID", UserOrder::Id),
        ("id", UserOrder::Id),
        ("include", UserOrder::Login),
    ] {
        let found = query(&format!(r#"{{"orderby":"{orderby}"}}"#));
        assert_eq!(found.order, (order, false), "{orderby}");
    }
    let include = query(r#"{"orderby":"include","include":[2,1],"order":"desc"}"#);
    assert_eq!(include.order, (UserOrder::Include, true));
    for orderby in ["post_count", "meta_value", "user_pass"] {
        assert_eq!(failed(&format!(r#"{{"orderby":"{orderby}"}}"#)), UNSERVED);
    }
}

#[test]
fn a_search_reads_the_columns_wp_user_query_picks() {
    let every = &EVERY_COLUMN[..];
    for (search, columns, text, anchored) in [
        ("ann", every, "ann", (true, true)),
        ("*ann*", every, "ann", (false, false)),
        ("**ann", every, "ann", (false, true)),
        (" ann* ", every, "ann", (true, false)),
        ("a*n", every, "a*n", (true, true)),
        ("*", every, "", (false, false)),
        ("*a@b*", &["user_email"], "a@b", (false, false)),
        ("12", &["user_login", "ID"], "12", (true, true)),
        ("http://x", &["user_url"], "http://x", (true, true)),
        ("https://x*", &["user_url"], "https://x", (true, false)),
        ("httpx", every, "httpx", (true, true)),
    ] {
        let found = query(&format!(r#"{{"search":"{search}"}}"#));
        let expected = Some((names(columns), text.to_string()));
        assert_eq!(
            (found.search, found.anchored),
            (expected, anchored),
            "{search}"
        );
    }
    for empty in [r#""""#, r#""0""#, r#"" ""#, "null"] {
        assert_eq!(query(&format!(r#"{{"search":{empty}}}"#)).search, None);
    }
    let columns = |json: &str| {
        let found = query(&format!(r#"{{"search":"ann","search_columns":{json}}}"#));
        found.search.unwrap().0
    };
    let named = columns(r#"["display_name","user_pass","ID"]"#);
    assert_eq!(named, names(&["ID", "display_name"]));
    // No column WordPress searches is as if none were named.
    assert_eq!(columns(r#"["user_pass"]"#), names(every));
    assert_eq!(columns("[]"), names(every));
    assert_eq!(
        failed(r#"{"search":"ann","search_columns":"user_url"}"#),
        UNSERVED
    );
}

/// A list past its bound is refused before each entry is compared to all.
#[test]
fn long_lists_are_refused_at_once() {
    let ids: Vec<String> = (1..=400_000).map(|n| n.to_string()).collect();
    let ids = ids.join(",");
    let began = std::time::Instant::now();
    assert_eq!(
        failed(&format!(r#"{{"include":"{ids}"}}"#)),
        "a list names at most 1000 users"
    );
    assert_eq!(
        failed(&format!(r#"{{"role":"{ids}"}}"#)),
        "a list names at most 20 roles"
    );
    assert!(began.elapsed() < Duration::from_secs(20));
}

/// What a list may take: its page, its users, roles and text.
#[test]
fn a_list_is_bounded() {
    let grants = grants();
    let sized = |json: &str| UserList::new(&grants, (&entries(json), true), TIME);
    let number = Unlisted::Failed("a list names its number, from 1 to 1000");
    for json in [
        "{}",
        r#"{"number":0}"#,
        r#"{"number":1001}"#,
        r#"{"number":-1}"#,
    ] {
        assert_eq!(sized(json), Err(number.clone()), "{json}");
    }
    let most = sized(r#"{"number":1000}"#).unwrap();
    assert_eq!((most.query.limit, most.counted), (Some(1000), true));
    assert_eq!(failed(r#"{"offset":-1}"#), UNSERVED);
    let list = |count: usize| {
        (1..=count)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join(",")
    };
    for name in ["include", "exclude"] {
        let ids = |count| format!(r#"{{"{name}":"{}"}}"#, list(count));
        assert!(asked(&grants, &ids(1000)).is_ok());
        assert_eq!(failed(&ids(1001)), "a list names at most 1000 users");
    }
    for name in ["role", "role__in", "role__not_in"] {
        let roles = |count| format!(r#"{{"{name}":[{}]}}"#, list(count));
        assert!(asked(&grants, &roles(20)).is_ok());
        assert_eq!(failed(&roles(21)), "a list names at most 20 roles");
    }
    let search = |count| format!(r#"{{"search":"{}"}}"#, "a".repeat(count));
    assert!(asked(&grants, &search(1000)).is_ok());
    assert_eq!(failed(&search(1001)), "a search is at most 1000 bytes");
    for name in ["has_published_posts", "capability", "who"] {
        assert_eq!(failed(&format!(r#"{{"{name}":"x"}}"#)), UNSERVED, "{name}");
    }
}

/// Neither a search nor an order tells of an address without `[database]
/// personal`, or of a sign in name or a registration date without `[users]
/// logins`, named or not.
#[test]
fn a_hidden_column_is_neither_searched_nor_sorted_by() {
    let mut no_email = grants();
    no_email.database.personal = false;
    let no_login = Grants {
        logins: false,
        ..grants()
    };
    let email = "user_email needs [database] personal";
    let login = "[users] logins is not in the manifest";
    let id = r#""orderby":"ID""#;
    for asked_for in [
        r#""orderby":"email""#.to_string(),
        r#""orderby":"user_email""#.into(),
        format!(r#"{id},"search":"*a*","search_columns":["user_email"]"#),
        format!(r#"{id},"search":"*a*","search_columns":["ID","user_email"]"#),
        format!(r#"{id},"search":"*a*""#),
        format!(r#"{id},"search":"a@b.test""#),
        format!(r#"{id},"search":"*a*","search_columns":["user_pass"]"#),
    ] {
        let json = format!("{{{asked_for}}}");
        assert_eq!(denied(&no_email, &json), email, "{json}");
        assert!(asked(&grants(), &json).is_ok(), "{json}");
    }
    for asked_for in [
        String::new(),
        r#""orderby":"login""#.into(),
        r#""orderby":"include""#.into(),
        r#""orderby":"registered""#.into(),
        r#""orderby":"user_registered","order":"desc""#.into(),
        format!(r#"{id},"search":"*a*","search_columns":["user_login"]"#),
        format!(r#"{id},"search":"*a*""#),
        format!(r#"{id},"search":"12""#),
    ] {
        let json = format!("{{{asked_for}}}");
        assert_eq!(denied(&no_login, &json), login, "{json}");
        assert!(asked(&grants(), &json).is_ok(), "{json}");
    }
    let shown = format!(
        r#"{{{id},"search":"*a*","search_columns":["display_name","user_url","user_nicename","ID"]}}"#
    );
    let list = asked(&no_email, &shown).unwrap();
    assert_eq!((list.login, list.email), (true, false));
    let list = asked(&no_login, &shown).unwrap();
    assert_eq!((list.login, list.email), (false, true));
    // The lists themselves need their own permission, and the profiles'.
    let unlisted = Grants {
        user_queries: false,
        ..grants()
    };
    let queries = "[users] queries is not in the manifest";
    assert_eq!(denied(&unlisted, &shown), queries);
    let unprofiled = Grants {
        profiles: false,
        ..grants()
    };
    let profiles = "[users] profiles is not in the manifest";
    assert_eq!(denied(&unprofiled, &shown), profiles);
}

/// A list compares the user meta the extension reads and no other's, one
/// key or a few clauses; a value of any key, and both forms, are not served.
#[test]
fn a_list_compares_the_meta_it_reads() {
    let granted = Grants {
        user_meta: ["ext_*".to_string()].into(),
        ..grants()
    };
    let meta = |json: &str| asked(&granted, json).map(|list| list.meta);
    let clauses = |json: &str| Ok(json_decode(json.as_bytes()));
    assert_eq!(meta("{}"), Ok(None));
    for none in [
        r#"{"meta_key":"","meta_value":"","meta_query":[]}"#,
        r#"{"meta_value":null}"#,
        r#"{"meta_value":[]}"#,
    ] {
        assert_eq!(meta(none), Ok(None), "{none}");
    }
    assert_eq!(
        meta(r#"{"meta_key":"ext_a","meta_value":0,"meta_compare":"!="}"#),
        clauses(r#"[{"key":"ext_a","value":0,"compare":"!="}]"#)
    );
    assert_eq!(
        meta(r#"{"meta_key":"ext_a","meta_value":""}"#),
        clauses(r#"[{"key":"ext_a"}]"#)
    );
    let query = r#"{"relation":"OR","0":{"key":"ext_a"},"1":{"key":"description"}}"#;
    assert_eq!(
        meta(&format!(r#"{{"meta_query":{query}}}"#)),
        clauses(query)
    );
    for unserved in [
        r#"{"meta_value":"x"}"#,
        r#"{"meta_compare":"!="}"#,
        r#"{"meta_value":"x","meta_query":[{"key":"ext_a"}]}"#,
        r#"{"meta_key":"ext_a","meta_query":[{"key":"ext_a"}]}"#,
        r#"{"meta_query":"ext_a"}"#,
        r#"{"meta_query":[{"value":"x"}]}"#,
        r#"{"meta_query":[[{"key":"ext_a"}]]}"#,
        r#"{"meta_key":["ext_a"]}"#,
    ] {
        assert_eq!(
            meta(unserved),
            Err(Unlisted::Failed(UNSERVED)),
            "{unserved}"
        );
    }
    for (key, why) in [
        (
            "other",
            "user meta other is not in the manifest's [users] meta",
        ),
        (
            "wp_capabilities",
            "wp_capabilities is user meta no extension reads",
        ),
    ] {
        for json in [
            format!(r#"{{"meta_key":"{key}"}}"#),
            format!(r#"{{"meta_query":[{{"key":"ext_a"}},{{"key":"{key}"}}]}}"#),
        ] {
            assert_eq!(meta(&json), Err(Unlisted::Denied(why.into())), "{json}");
        }
    }
    let many = |n: usize| {
        format!(
            r#"{{"meta_query":[{}]}}"#,
            vec![r#"{"key":"ext_a"}"#; n].join(",")
        )
    };
    assert!(meta(&many(5)).is_ok());
    let why = "a list compares at most 5 meta keys";
    assert_eq!(meta(&many(6)), Err(Unlisted::Failed(why)));
}

/// `fields` as `WP_User_Query` reads it, within what the grants tell.
#[test]
fn fields_are_columns_the_grants_tell() {
    use UserColumn::*;
    let fields = |json: &str| {
        let list = asked(&grants(), &format!(r#"{{"fields":{json}}}"#));
        list.unwrap().fields
    };
    assert_eq!(fields(r#""all""#), UserFields::All);
    assert_eq!(fields(r#""all_with_meta""#), UserFields::ById);
    for (name, column) in [
        ("id", Id),
        ("ID", Id),
        ("USER_URL", Id),
        ("nickname", Id),
        ("user_login", Login),
        ("user_nicename", Nicename),
        ("user_email", Email),
        ("user_url", Url),
        ("user_registered", Registered),
        ("display_name", DisplayName),
    ] {
        let one = fields(&format!(r#""{name}""#));
        assert_eq!(one, UserFields::Column(column), "{name}");
    }
    for (names, columns) in [
        ("[]", vec![Id]),
        (r#"["nickname"]"#, vec![Id]),
        (
            r#"["Display_Name","ID","id","nickname"]"#,
            vec![DisplayName, Id],
        ),
        (r#"["user_email","user_login"]"#, vec![Email, Login]),
    ] {
        assert_eq!(fields(names), UserFields::Columns(columns), "{names}");
    }
    let never = "a password hash and an activation key are never told";
    for secret in ["user_pass", "user_activation_key"] {
        for asked in [
            format!(r#""{secret}""#),
            format!(r#"["ID","{}"]"#, secret.to_uppercase()),
        ] {
            let why = denied(&grants(), &format!(r#"{{"fields":{asked}}}"#));
            assert_eq!(why, never, "{asked}");
        }
    }
    for unserved in [r#""user_status""#, r#"["user_status"]"#, "7", "null"] {
        assert_eq!(failed(&format!(r#"{{"fields":{unserved}}}"#)), UNSERVED);
    }
    let bare = Grants {
        profiles: true,
        user_queries: true,
        ..Grants::default()
    };
    for (asked, why) in [
        (r#""user_login""#, "[users] logins is not in the manifest"),
        (r#"["user_login"]"#, "[users] logins is not in the manifest"),
        (
            r#""user_registered""#,
            "[users] logins is not in the manifest",
        ),
        (r#""user_email""#, "user_email needs [database] personal"),
        (r#"["user_email"]"#, "user_email needs [database] personal"),
    ] {
        let told = denied(&bare, &format!(r#"{{"orderby":"ID","fields":{asked}}}"#));
        assert_eq!(told, why, "{asked}");
    }
}
