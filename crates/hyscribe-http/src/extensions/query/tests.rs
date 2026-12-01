// SPDX-License-Identifier: AGPL-3.0-or-later

//! How the query variables are read; the queries' answers are PHP's in
//! `reference/rest/extension.list`.

use hyscribe_model::OrderBy;

use super::*;

const VISITOR: Asker = Asker {
    admin: false,
    user: 0,
    private_posts: false,
    private_pages: false,
};

fn asked_by(asker: &Asker, args: &str, sticky: &str) -> Option<Asked> {
    let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
    let sticky = hyscribe_phpser::json_decode(sticky.as_bytes()).unwrap();
    wp_query(&args, asker, (b"10", &sticky))
}

fn asked(args: &str) -> Option<Asked> {
    asked_by(&VISITOR, args, "[]")
}

fn query(args: &str) -> PostQuery {
    asked(args).unwrap().query
}

fn filter(status: &str, author: Option<u64>, post_type: Option<&str>) -> StatusFilter {
    StatusFilter {
        status: status.into(),
        author,
        post_type: post_type.map(String::from),
    }
}

/// Only the variables served are read; any other is not served.
#[test]
fn other_variables_are_not_served() {
    assert!(asked("{}").is_some());
    assert_eq!(asked(r#"{"s":"x"}"#), None);
    assert_eq!(asked(r#"{"p":1}"#), None);
    assert_eq!(asked("[1]"), None);
}

/// `post_type`: `post` for none or an empty one, a list sorted.
#[test]
fn post_types_as_wp_query_reads_them() {
    assert_eq!(query("{}").post_types, ["post"]);
    assert_eq!(query(r#"{"post_type":""}"#).post_types, ["post"]);
    assert_eq!(query(r#"{"post_type":[]}"#).post_types, ["post"]);
    let both = query(r#"{"post_type":["page","post"]}"#);
    assert_eq!(both.post_types, ["page", "post"]);
    assert_eq!(
        query(r#"{"post_type":["post","page"]}"#).post_types,
        ["page", "post"]
    );
}

/// Without `post_status`: each type's published posts, in the admin those
/// it lists under All, and for a user the private ones they may read,
/// others' or their own; a user's query of a type core does not register
/// is not served.
#[test]
fn default_statuses_follow_who_asks() {
    let statuses =
        |asker: &Asker, args: &str| asked_by(asker, args, "[]").map(|a| a.query.statuses);
    assert_eq!(
        statuses(&VISITOR, "{}"),
        Some(vec![filter("publish", None, Some("post"))])
    );
    let admin = Asker {
        admin: true,
        ..VISITOR
    };
    let listed = ["publish", "future", "draft", "pending"].map(|s| filter(s, None, Some("post")));
    assert_eq!(statuses(&admin, "{}"), Some(listed.to_vec()));
    let reader = Asker {
        user: 5,
        private_posts: true,
        ..VISITOR
    };
    let types = r#"{"post_type":["attachment","page","post"]}"#;
    let expected = vec![
        filter("publish", None, Some("attachment")),
        filter("private", None, Some("attachment")),
        filter("publish", None, Some("page")),
        filter("private", Some(5), Some("page")),
        filter("publish", None, Some("post")),
        filter("private", None, Some("post")),
    ];
    assert_eq!(statuses(&reader, types), Some(expected));
    let pages = Asker {
        private_pages: true,
        ..reader
    };
    let page = statuses(&pages, r#"{"post_type":"page"}"#).unwrap();
    assert_eq!(page.last(), Some(&filter("private", None, Some("page"))));
    assert_eq!(statuses(&reader, r#"{"post_type":"ext_item"}"#), None);
    assert!(statuses(&VISITOR, r#"{"post_type":"ext_item"}"#).is_some());
}

/// `post_status`: a list of keys or a comma separated string, cleaned as
/// `parse_query()` cleans it; `any` all but those left out of searches not
/// named too, and only statuses no one registers any status.
#[test]
fn explicit_statuses_as_wp_query_reads_them() {
    let read = |status: &str| {
        let query = query(&format!(r#"{{"post_status":{status}}}"#));
        (query.statuses, query.statuses_out)
    };
    let out = |statuses: &[&str]| Some(statuses.iter().map(|s| String::from(*s)).collect());
    assert_eq!(
        read(r#""any""#),
        (Vec::new(), out(&["trash", "auto-draft"]))
    );
    assert_eq!(read(r#""any,trash""#), (Vec::new(), out(&["auto-draft"])));
    assert_eq!(
        read(r#"["Any","auto-draft","trash"]"#),
        (Vec::new(), out(&[]))
    );
    let drafts = vec![filter("draft", None, None), filter("private", None, None)];
    assert_eq!(read(r#""Pdraft,private""#), (drafts.clone(), None));
    assert_eq!(read(r#"["private","DRAFT"]"#), (drafts, None));
    assert_eq!(read(r#""bogus""#), (Vec::new(), out(&[])));
    // An empty one is no `post_status`; other values are not served.
    assert_eq!(read(r#""""#).0, [filter("publish", None, Some("post"))]);
    assert_eq!(asked(r#"{"post_status":5}"#), None);
    assert_eq!(asked(r#"{"post_status":[5]}"#), None);
}

/// Paging: the site's page size by default, `nopaging` or -1 for all,
/// `offset` before `paged`; sizes and pages past the integers are not
/// served.
#[test]
fn paging_as_wp_query_reads_it() {
    let paged = |args: &str| asked(args).map(|a| (a.query.limit, a.query.offset, a.per_page));
    assert_eq!(paged("{}"), Some((10, 0, Some(10))));
    assert_eq!(
        paged(r#"{"posts_per_page":3,"paged":"3"}"#),
        Some((3, 6, Some(3)))
    );
    assert_eq!(
        paged(r#"{"posts_per_page":-1,"paged":3}"#),
        Some((u32::MAX, 0, None))
    );
    assert_eq!(
        paged(r#"{"nopaging":1,"offset":4}"#),
        Some((u32::MAX, 0, None))
    );
    assert_eq!(
        paged(r#"{"nopaging":null,"posts_per_page":2}"#),
        Some((2, 0, Some(2)))
    );
    let offset = r#"{"posts_per_page":2,"paged":5,"offset":"-3"}"#;
    assert_eq!(paged(offset), Some((2, 3, Some(2))));
    assert_eq!(
        paged(r#"{"paged":2,"offset":"x"}"#),
        Some((10, 10, Some(10)))
    );
    assert_eq!(paged(r#"{"nopaging":false,"posts_per_page":-1}"#), None);
    assert_eq!(paged(r#"{"posts_per_page":"x"}"#), None);
    assert_eq!(paged(r#"{"paged":9223372036854775807}"#), None);
    assert_eq!(paged(r#"{"offset":9999999999}"#), None);
    assert!(asked("{}").unwrap().counted);
    assert!(!asked(r#"{"no_found_rows":true}"#).unwrap().counted);
}

/// `title`: a scalar, trimmed and unslashed; an empty one, a list or null
/// is none.
#[test]
fn the_title_as_wp_query_reads_it() {
    let title = |value: &str| query(&format!(r#"{{"title":{value}}}"#)).title;
    assert_eq!(title(r#"" A \\\"b\\\" ""#), Some(r#"A "b""#.into()));
    assert_eq!(title("7"), Some("7".into()));
    assert_eq!(title(r#"" ""#), None);
    assert_eq!(title(r#"["a"]"#), None);
    assert_eq!(title("null"), None);
}

/// `has_password`: PHP's truth of a value that is set; null asks for neither.
#[test]
fn has_password_as_wp_query_reads_it() {
    let has = |value: &str| query(&format!(r#"{{"has_password":{value}}}"#)).has_password;
    assert_eq!(has("true"), Some(true));
    assert_eq!(has("1"), Some(true));
    assert_eq!(has("false"), Some(false));
    assert_eq!(has(r#""0""#), Some(false));
    assert_eq!(has("null"), None);
    assert_eq!(query("{}").has_password, None);
}

/// The order: the date's by default, `order` ascending only for `ASC`;
/// none at all is not served, nor a meta key among the keys.
#[test]
fn the_order_as_wp_query_reads_it() {
    let order = |args: &str| asked(args).map(|a| a.query.order);
    assert_eq!(order("{}"), Some(vec![(OrderBy::Date, false)]));
    assert_eq!(
        order(r#"{"order":"asc"}"#),
        Some(vec![(OrderBy::Date, true)])
    );
    assert_eq!(order(r#"{"order":1}"#), Some(vec![(OrderBy::Date, false)]));
    let two = r#"{"orderby":"menu_order title","order":"ASC"}"#;
    assert_eq!(
        order(two),
        Some(vec![(OrderBy::MenuOrder, true), (OrderBy::Title, true)])
    );
    assert_eq!(
        order(r#"{"orderby":""}"#),
        Some(vec![(OrderBy::Date, false)])
    );
    for none in [r#""none""#, "false", "[]"] {
        assert_eq!(order(&format!(r#"{{"orderby":{none}}}"#)), None, "{none}");
    }
    let meta = r#""meta_query":[{"key":"_k"}]"#;
    let with_meta = |by: &str| order(&format!(r#"{{{meta},"orderby":{by}}}"#));
    assert_eq!(
        with_meta(r#""ID  title""#),
        Some(vec![(OrderBy::Id, false), (OrderBy::Title, false)])
    );
    assert_eq!(
        with_meta(r#"{"title":"ASC"}"#),
        Some(vec![(OrderBy::Title, true)])
    );
    assert_eq!(with_meta(r#""meta_value""#), None);
    assert_eq!(with_meta(r#"{"_k":"ASC"}"#), None);
    assert_eq!(
        order(r#"{"orderby":"meta_value"}"#),
        Some(vec![(OrderBy::Date, false)])
    );
}

fn meta(clauses: &str) -> Option<Option<MetaQuery>> {
    let args = format!(r#"{{"meta_query":{clauses}}}"#);
    asked(&args).map(|asked| asked.query.meta)
}

fn clause(key: &str, value: Option<(MetaCompare, &str)>) -> MetaClause {
    MetaClause {
        key: key.into(),
        value: value.map(|(compare, value)| (compare, value.into())),
    }
}

/// First order clauses, each compared as `get_sql_for_clause()` compares:
/// an unknown `compare` as `=`, `EXISTS` with a value as `=`, values
/// trimmed, `relation` `OR` in any case.
#[test]
fn meta_clauses_as_wp_meta_query_reads_them() {
    let one = |fields: &str| meta(&format!("[{{{fields}}}]")).map(|meta| meta.unwrap().clauses);
    let compared = [
        (r#""compare":"=""#, MetaCompare::Equal),
        (r#""compare":"exists""#, MetaCompare::Equal),
        (r#""compare":"~""#, MetaCompare::Equal),
        (r#""compare":"!=""#, MetaCompare::NotEqual),
        (r#""compare":"like""#, MetaCompare::Like),
        (r#""compare":"NOT LIKE""#, MetaCompare::NotLike),
        (r#""compare":"REGEXP""#, MetaCompare::Regexp),
        (r#""compare":"rlike""#, MetaCompare::Regexp),
        (r#""compare":"NOT REGEXP""#, MetaCompare::NotRegexp),
        (r#""compare":null"#, MetaCompare::Equal),
    ];
    for (compare, served) in compared {
        let fields = format!(r#""key":" _k ","value":" v ",{compare}"#);
        assert_eq!(
            one(&fields),
            Some(vec![clause("_k", Some((served, "v")))]),
            "{compare}"
        );
    }
    assert_eq!(
        one(r#""key":"_k","value":5"#),
        Some(vec![clause("_k", Some((MetaCompare::Equal, "5")))])
    );
    let keyed = Some(vec![clause("_k", None)]);
    assert_eq!(one(r#""key":"_k","compare":"EXISTS""#), keyed);
    assert_eq!(one(r#""key":"_k","value":[]"#), keyed);
    assert_eq!(one(r#""key":"_k","type":"char""#), keyed);
    assert_eq!(one(r#""key":"_k","type":"""#), keyed);
    let both = r#"{"relation":"or","a":{"key":"_a"},"b":5,"c":{"key":"_c","value":"x"}}"#;
    let either = MetaQuery {
        any: true,
        clauses: vec![
            clause("_a", None),
            clause("_c", Some((MetaCompare::Equal, "x"))),
        ],
    };
    assert_eq!(meta(both), Some(Some(either)));
    assert!(!meta(r#"[{"key":"_a"}]"#).unwrap().unwrap().any);
    // None at all, or not a list.
    assert_eq!(meta("[]"), Some(None));
    assert_eq!(meta(r#""x""#), Some(None));
    assert_eq!(meta(r#"{"relation":"AND"}"#), Some(None));
}

/// What `get_sql_for_clause()` reads otherwise is not served: other
/// comparisons, casts and key comparisons, lists, null and other values,
/// nested queries, clauses with no key and a list as `relation`.
#[test]
fn other_meta_clauses_are_not_served() {
    let unserved = [
        r#"[{"key":"_k","compare":"IN","value":"a"}]"#,
        r#"[{"key":"_k","value":["a"]}]"#,
        r#"[{"key":"_k","compare":"=","value":["a"]}]"#,
        r#"[{"key":"_k","compare":"NOT EXISTS"}]"#,
        r#"[{"key":"_k","compare":">","value":"1"}]"#,
        r#"[{"key":"_k","compare":"BETWEEN","value":"1,2"}]"#,
        r#"[{"key":"_k","value":null}]"#,
        r#"[{"key":"_k","value":true}]"#,
        r#"[{"key":"_k","type":"NUMERIC"}]"#,
        r#"[{"key":"_k","compare_key":"LIKE"}]"#,
        r#"[{"key":"_k","type_key":"BINARY"}]"#,
        r#"[{"key":["_a","_b"]}]"#,
        r#"[{"value":"x"}]"#,
        r#"[[{"key":"_k"}]]"#,
        r#"{"relation":["OR"],"a":{"key":"_k"}}"#,
    ];
    for clauses in unserved {
        assert_eq!(meta(clauses), None, "{clauses}");
    }
}

/// Two negative clauses on one key share a join under `AND`, so they are
/// not served; on other keys, of another kind or under `OR` they are.
#[test]
fn negative_clauses_on_one_key_are_served_apart_only() {
    let negative = r#"{"key":"_k","compare":"!=","value":"a"}"#;
    let unlike = r#"{"key":"_k","compare":"NOT LIKE","value":"b"}"#;
    let other = r#"{"key":"_o","compare":"!=","value":"a"}"#;
    assert_eq!(meta(&format!("[{negative},{unlike}]")), None);
    assert_eq!(meta(&format!("[{unlike},{other},{unlike}]")), None);
    assert!(meta(&format!("[{negative},{other}]")).unwrap().is_some());
    let regexp = r#"{"key":"_k","compare":"NOT REGEXP","value":"a"}"#;
    assert!(meta(&format!("[{negative},{regexp}]")).unwrap().is_some());
    let or = format!(r#"{{"relation":"OR","a":{negative},"b":{unlike}}}"#);
    assert!(meta(&or).unwrap().is_some());
}

/// Sticky posts go first on a front end query of the first page that does
/// not ignore them; a single post type of an extension's, which may have
/// an archive, and IDs that are not integers are not served.
#[test]
fn sticky_posts_as_the_home_query_puts_them() {
    let sticky =
        |asker: &Asker, args: &str, ids: &str| asked_by(asker, args, ids).map(|a| a.query.sticky);
    assert_eq!(sticky(&VISITOR, "{}", "[5,7]"), Some(vec![5, 7]));
    assert_eq!(
        sticky(&VISITOR, r#"{"post_type":["ext_item"]}"#, "[5]"),
        Some(vec![5])
    );
    assert_eq!(
        sticky(&VISITOR, r#"{"post_type":"page"}"#, "[5]"),
        Some(vec![5])
    );
    let none = Some(Vec::new());
    assert_eq!(sticky(&VISITOR, "{}", "[]"), none);
    assert_eq!(sticky(&VISITOR, "{}", r#""5""#), none);
    assert_eq!(sticky(&VISITOR, r#"{"paged":2}"#, "[5]"), none);
    assert_eq!(
        sticky(&VISITOR, r#"{"ignore_sticky_posts":1}"#, "[5]"),
        none
    );
    let admin = Asker {
        admin: true,
        ..VISITOR
    };
    assert_eq!(sticky(&admin, "{}", "[5]"), none);
    assert_eq!(sticky(&VISITOR, r#"{"post_type":"ext_item"}"#, "[5]"), None);
    assert_eq!(sticky(&VISITOR, r#"{"post_type":"ext_item"}"#, "[]"), none);
    assert_eq!(sticky(&VISITOR, "{}", r#"["5"]"#), None);
    assert_eq!(sticky(&VISITOR, "{}", "[-5]"), None);
}
