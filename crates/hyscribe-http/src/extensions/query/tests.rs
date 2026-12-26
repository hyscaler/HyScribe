// SPDX-License-Identifier: AGPL-3.0-or-later

//! How the query variables are read; the queries' answers are PHP's in
//! `reference/rest/extension.list`.

use hyscribe_model::{DateCheck, DateCompare, DateUnit, OrderBy};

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
    let tree = hyscribe_phpser::decode(b"a:2:{i:2;a:1:{i:0;i:5;}i:5;a:1:{i:0;i:7;}}").unwrap();
    let registered = |name: &str| match name {
        "category" => Some(true),
        "post_tag" | "ext_color" => Some(false),
        _ => None,
    };
    wp_query(&args, asker, (b"10", &sticky, &tree, 1), &registered)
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
    assert_eq!(asked(r#"{"name":"x"}"#), None);
    assert_eq!(asked(r#"{"pagename":1}"#), None);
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

/// `cat`: its categories with their children, as `parse_tax_query()` reads
/// a list cleaned of all but digits, commas and minus signs; a category
/// left out, or an array, is not served.
#[test]
fn categories_with_their_children() {
    let terms = |args: &str| query(args).terms;
    let category = |terms: &[u64]| TermFilter {
        taxonomy: "category".into(),
        terms: terms.to_vec(),
        exclude: false,
    };
    assert_eq!(terms(r#"{"cat":2}"#), [category(&[2, 5, 7])]);
    assert_eq!(
        terms(r#"{"cat":"3, 2x,0,,1-9"}"#),
        [category(&[3, 2, 1, 5, 7])]
    );
    assert_eq!(terms(r#"{"cat":1.5}"#), [category(&[15])]);
    assert_eq!(terms(r#"{"cat":true}"#), [category(&[1])]);
    for none in [
        r#"{"cat":"0"}"#,
        r#"{"cat":","}"#,
        r#"{"cat":""}"#,
        r#"{"cat":null}"#,
    ] {
        assert_eq!(terms(none), Vec::<TermFilter>::new(), "{none}");
    }
    assert_eq!(asked(r#"{"cat":"1,-2"}"#), None);
    assert_eq!(asked(r#"{"cat":[1]}"#), None);
}

/// `tag_id`, `absint()`ed: a tag by its ID; 0 asks for none; an array is
/// not served.
#[test]
fn a_tag_by_its_id() {
    let tag = |id| TermFilter {
        taxonomy: "post_tag".into(),
        terms: vec![id],
        exclude: false,
    };
    assert_eq!(query(r#"{"tag_id":"-4"}"#).terms, [tag(4)]);
    assert_eq!(query(r#"{"tag_id":4,"cat":"7"}"#).terms.len(), 2);
    assert_eq!(query(r#"{"tag_id":"x"}"#).terms, Vec::<TermFilter>::new());
    assert_eq!(query(r#"{"tag_id":""}"#).terms, Vec::<TermFilter>::new());
    assert_eq!(asked(r#"{"tag_id":[4]}"#), None);
}

/// A category or a tag makes the query an archive, which puts no sticky
/// post first.
#[test]
fn archives_put_no_sticky_post_first() {
    let sticky = |args: &str| asked_by(&VISITOR, args, "[5]").unwrap().query.sticky;
    assert_eq!(sticky(r#"{"cat":"0"}"#), [5]);
    assert_eq!(sticky(r#"{"cat":2}"#), Vec::<u64>::new());
    assert_eq!(sticky(r#"{"tag_id":3}"#), Vec::<u64>::new());
}

/// `post__in` and `post__not_in`: the IDs `absint()`ed, in the order given
/// and each once, the first in place of the second; both, a scalar and a
/// list past the bound are not served.
#[test]
fn post_lists_as_wp_query_reads_them() {
    let read = query(r#"{"post__in":[7,"3",7,-2,"x"],"orderby":"post__in"}"#);
    assert_eq!(read.include, Some(vec![7, 3, 2, 0]));
    assert_eq!(read.order, [(OrderBy::Included, true)]);
    assert_eq!(query(r#"{"post__not_in":[4,"4",5]}"#).exclude, [4, 5]);
    let empty = query(r#"{"post__in":[],"post__not_in":[]}"#);
    assert_eq!((empty.include, empty.exclude), (None, Vec::new()));
    assert_eq!(asked(r#"{"post__in":[1],"post__not_in":[2]}"#), None);
    assert_eq!(asked(r#"{"post__in":"1,2"}"#), None);
    let long: Vec<String> = (0..=hyscribe_ext::MAX_QUERY_LIST)
        .map(|n| n.to_string())
        .collect();
    assert_eq!(
        asked(&format!(r#"{{"post__in":[{}]}}"#, long.join(","))),
        None
    );
    let most = &long[1..];
    let most = asked(&format!(r#"{{"post__in":[{}]}}"#, most.join(",")));
    assert_eq!(most.unwrap().query.include.map(|ids| ids.len()), Some(256));
}

/// `post_parent` over `post_parent__in` over `post_parent__not_in`, as the
/// `elseif` of `get_posts()` has them; a parent that is not a number reads
/// as none, a negative one is not served.
#[test]
fn parents_as_wp_query_reads_them() {
    let parents = |args: &str| {
        let query = query(args);
        (query.parents, query.excluded_parents)
    };
    assert_eq!(parents(r#"{"post_parent":0}"#), (vec![0], Vec::new()));
    assert_eq!(parents(r#"{"post_parent":"7"}"#), (vec![7], Vec::new()));
    let both = r#"{"post_parent":3,"post_parent__in":[4],"post_parent__not_in":[5]}"#;
    assert_eq!(parents(both), (vec![3], Vec::new()));
    let lists = r#"{"post_parent__in":[4,4,6],"post_parent__not_in":[5]}"#;
    assert_eq!(parents(lists), (vec![4, 6], Vec::new()));
    let out = r#"{"post_parent":"","post_parent__not_in":[5]}"#;
    assert_eq!(parents(out), (Vec::new(), vec![5]));
    assert_eq!(asked(r#"{"post_parent":-1}"#), None);
    assert_eq!(asked(r#"{"post_parent__in":5}"#), None);
}

/// `author__not_in` over `author__in`.
#[test]
fn authors_as_wp_query_reads_them() {
    let authors = |args: &str| {
        let query = query(args);
        (query.authors, query.excluded_authors)
    };
    assert_eq!(authors(r#"{"author__in":[2,3]}"#), (vec![2, 3], Vec::new()));
    assert_eq!(authors(r#"{"author__not_in":[2]}"#), (Vec::new(), vec![2]));
    let both = r#"{"author__in":[2,3],"author__not_in":[3]}"#;
    assert_eq!(authors(both), (Vec::new(), vec![3]));
    assert_eq!(asked(r#"{"author__in":"2"}"#), None);
}

/// `post_name__in`: each slug cleaned as `sanitize_title_for_query()` does,
/// each once, in the order given.
#[test]
fn names_as_wp_query_reads_them() {
    let names = |args: &str| query(args).names;
    assert_eq!(
        names(r#"{"post_name__in":["Hello World","b","hello-world"]}"#),
        ["hello-world", "b"]
    );
    assert!(names(r#"{"post_name__in":[]}"#).is_empty());
    assert_eq!(asked(r#"{"post_name__in":"a"}"#), None);
    assert_eq!(asked(r#"{"post_name__in":[1]}"#), None);
    let long: Vec<String> = (0..=hyscribe_ext::MAX_QUERY_LIST)
        .map(|n| format!("\"p{n}\""))
        .collect();
    assert_eq!(
        asked(&format!(r#"{{"post_name__in":[{}]}}"#, long.join(","))),
        None
    );
    let most = format!(r#"{{"post_name__in":[{}]}}"#, long[1..].join(","));
    assert!(asked(&most).is_some());
}

/// `post_mime_type` of one type: a kind alone or with `*` any subtype.
#[test]
fn mime_types_as_wp_query_reads_them() {
    let mime = |args: &str| query(args).mime_types;
    assert_eq!(mime(r#"{"post_mime_type":"image"}"#), ["image/%"]);
    assert_eq!(mime(r#"{"post_mime_type":"image/*"}"#), ["image/%"]);
    assert_eq!(
        mime(r#"{"post_mime_type":"image/svg+xml"}"#),
        ["image/svg+xml"]
    );
    assert!(mime(r#"{"post_mime_type":""}"#).is_empty());
    for other in [
        r#"["image"]"#,
        r#""image,audio""#,
        r#""Image""#,
        r#""all""#,
        r#""image/""#,
        r#""/png""#,
        r#""image/a b""#,
        "1",
    ] {
        assert_eq!(
            asked(&format!(r#"{{"post_mime_type":{other}}}"#)),
            None,
            "{other}"
        );
    }
}

/// `category__in` and the rest: clauses of term IDs, a category's without
/// its children; they make an archive unless they leave terms out.
#[test]
fn term_lists_as_wp_query_reads_them() {
    let terms = |args: &str| query(args).terms;
    let clause = |taxonomy: &str, terms: &[u64], exclude| TermFilter {
        taxonomy: taxonomy.into(),
        terms: terms.to_vec(),
        exclude,
    };
    assert_eq!(
        terms(r#"{"category__in":[2,2],"tag__in":[3]}"#),
        [
            clause("category", &[2], false),
            clause("post_tag", &[3], false)
        ]
    );
    assert_eq!(
        terms(r#"{"category__not_in":[2],"tag__not_in":[4]}"#),
        [
            clause("category", &[2], true),
            clause("post_tag", &[4], true)
        ]
    );
    assert!(terms(r#"{"category__in":[],"tag__in":null}"#).is_empty());
    assert_eq!(asked(r#"{"category__in":[0]}"#), None);
    assert_eq!(asked(r#"{"tag__in":3}"#), None);
    let sticky = |args: &str| asked_by(&VISITOR, args, "[5]").unwrap().query.sticky;
    assert_eq!(sticky(r#"{"category__in":[2]}"#), Vec::<u64>::new());
    assert_eq!(sticky(r#"{"category__not_in":[2]}"#), [5]);
}

/// The clauses of `cat` and the rest stand beside a `tax_query`, under its
/// relation when that is `OR`; the clauses at its top make an archive, which
/// a taxonomy of an extension's reads only of the types named.
#[test]
fn a_tax_query_beside_the_other_variables() {
    let group = |args: &str| asked(args).unwrap().tax.unwrap();
    let tag = r#"{"taxonomy":"post_tag","terms":[3]}"#;
    assert_eq!(asked(r#"{"tax_query":[]}"#).unwrap().tax, None);
    let all = format!(r#"{{"cat":1,"tax_query":[{tag}]}}"#);
    assert_eq!(group(&all).clauses.len(), 1);
    assert_eq!(query(&all).terms.len(), 1);
    let any = format!(r#"{{"cat":1,"tag__not_in":[4],"tax_query":{{"relation":"OR","0":{tag}}}}}"#);
    assert!(query(&any).terms.is_empty());
    let any = group(&any);
    assert!(any.any);
    let listed = |taxonomy: &str, terms: &[u64], exclude| {
        Clause::One(terms::Asked::listed(TermFilter {
            taxonomy: taxonomy.into(),
            terms: terms.to_vec(),
            exclude,
        }))
    };
    assert_eq!(any.clauses.len(), 3);
    assert_eq!(any.clauses.get(1), Some(&listed("category", &[1], false)));
    assert_eq!(any.clauses.get(2), Some(&listed("post_tag", &[4], true)));

    let sticky = |clauses: &str, kind: &str| {
        let args = format!(r#"{{"tax_query":[{clauses}]{kind}}}"#);
        asked_by(&VISITOR, &args, "[5]").map(|asked| asked.query.sticky)
    };
    assert_eq!(sticky(tag, ""), Some(Vec::new()));
    let out = r#"{"taxonomy":"ext_color","terms":[3],"operator":"NOT IN"}"#;
    assert_eq!(sticky(out, ""), Some(vec![5]));
    assert_eq!(sticky(&format!("[{tag}]"), ""), Some(vec![5]));
    let own = r#"{"taxonomy":"ext_color","terms":[3]}"#;
    assert_eq!(sticky(own, ""), None);
    assert_eq!(sticky(own, r#","post_type":"""#), None);
    assert!(sticky(own, r#","post_type":"post""#).is_some());
    assert!(sticky(&format!("[{own}]"), "").is_some());
    assert_eq!(sticky("1", ""), Some(vec![5]));
    assert_eq!(asked(r#"{"tax_query":[{"terms":[1]}]}"#), None);
}

/// A query holds at most eight term clauses, however they are asked for.
#[test]
fn term_clauses_are_bounded() {
    let clauses = |n: usize| vec![r#"{"taxonomy":"post_tag","terms":[3]}"#; n].join(",");
    let tags = |n: usize| asked(&format!(r#"{{"tax_query":[{}]}}"#, clauses(n)));
    assert!(tags(MAX_TERM_CLAUSES).is_some());
    assert_eq!(tags(MAX_TERM_CLAUSES + 1), None);
    // `cat`, `tag_id` and the four lists count with the clauses.
    for relation in ["AND", "OR"] {
        let mixed = |n: usize| {
            asked(&format!(
                r#"{{"cat":"1","tag_id":3,"category__in":[2],"category__not_in":[3],
                "tag__in":[4],"tag__not_in":[5],
                "tax_query":{{"relation":"{relation}","0":[{}]}}}}"#,
                clauses(n)
            ))
        };
        assert!(mixed(2).is_some());
        assert_eq!(mixed(3), None);
    }
}

/// The terms of the lists together are at most 256; those of a `tax_query`
/// are counted with them as they are looked up.
#[test]
fn listed_terms_are_bounded() {
    let ids: Vec<String> = (10..10 + MAX_TERMS - 1).map(|id| id.to_string()).collect();
    let (one, two) = ids.split_at(100);
    let args = |category: u32| {
        asked(&format!(
            r#"{{"tag__in":[{}],"tag__not_in":[{}],"cat":{category}}}"#,
            one.join(","),
            two.join(",")
        ))
    };
    assert!(args(1).is_some());
    // A category's children are terms of the statement too.
    assert_eq!(args(2), None);
}

/// `p`: a single post, which neither pages nor sticks, and for which a
/// visitor's statuses are a list's.
#[test]
fn a_single_post_as_wp_query_reads_it() {
    let found = asked_by(
        &VISITOR,
        r#"{"p":"5","post_type":"page","posts_per_page":3}"#,
        "[7]",
    );
    let found = found.unwrap();
    assert_eq!(found.query.include, Some(vec![5]));
    assert_eq!((found.per_page, found.query.limit), (None, u32::MAX));
    assert!(found.query.sticky.is_empty());
    assert_eq!(
        found.query.statuses,
        [filter("publish", None, Some("page"))]
    );
    // Not a post: a list, as `(int)` and `is_scalar()` leave it.
    for list in ["0", "-3", "\"x\"", "[5]", "null", "false"] {
        let list = query(&format!(r#"{{"p":{list}}}"#));
        assert_eq!(list.include, None, "{list:?}");
    }
    assert_eq!(query(r#"{"p":5.9}"#).include, Some(vec![5]));
    assert_eq!(query(r#"{"p":true}"#).include, Some(vec![1]));
    // What a single post reads otherwise is not served beside it.
    for other in [
        r#""s":"x""#,
        r#""date_query":{"year":2024}"#,
        r#""cat":1"#,
        r#""tag_id":1"#,
        r#""category__in":[1]"#,
        r#""category__not_in":[1]"#,
        r#""tag__in":[1]"#,
        r#""tag__not_in":[1]"#,
        r#""tax_query":[]"#,
        r#""post__in":[1]"#,
        r#""post__not_in":[1]"#,
        r#""offset":1"#,
        r#""paged":2"#,
    ] {
        assert_eq!(asked(&format!(r#"{{"p":5,{other}}}"#)), None, "{other}");
    }
    assert!(asked(r#"{"p":5,"s":null,"paged":null}"#).is_some());
    assert_eq!(asked(r#"{"p":5,"post_type":["page","attachment"]}"#), None);
    assert_eq!(asked(r#"{"post_type":"any"}"#), None);
    // A user's single post is by their capability for it; a status asked
    // for is a list's, but `any` is not.
    let user = Asker { user: 3, ..VISITOR };
    assert_eq!(asked_by(&user, r#"{"p":5}"#, "[]"), None);
    let drafts = asked_by(&user, r#"{"p":5,"post_status":"draft"}"#, "[]").unwrap();
    assert_eq!(drafts.query.statuses, [filter("draft", None, None)]);
    assert_eq!(asked(r#"{"p":5,"post_status":["any"]}"#), None);
    assert!(asked(r#"{"post_status":["any"]}"#).is_some());
}

/// `s`: its terms, the whole search, the word count and the relevance order
/// before the date's, for a search by a post type named.
#[test]
fn a_search_as_wp_query_reads_it() {
    let found = |args: &str| query(&format!(r#"{{"post_type":"post",{args}}}"#));
    let ranked = vec![(OrderBy::Relevance, false), (OrderBy::Date, false)];
    let apple = found(r#""s":"apple \"red pie\" the""#);
    assert_eq!(apple.search, ["apple", "red pie"]);
    assert_eq!(apple.sentence, r#"apple "red pie" the"#);
    assert_eq!((apple.search_count, apple.logged_in), (3, false));
    assert_eq!(apple.order, ranked);
    let user = Asker { user: 3, ..VISITOR };
    let searched = asked_by(&user, r#"{"post_type":"post","s":"apple"}"#, "[]").unwrap();
    assert!(searched.query.logged_in);
    // Slashes and line breaks are PHP's to drop.
    let slashed = found(r#""s":"a\\\\b\r\nc""#);
    assert_eq!(slashed.sentence, r"a\bc");
    // No `post_type` reads every type, which the extension names.
    assert_eq!(asked(r#"{"s":"apple"}"#), None);
    assert_eq!(asked(r#"{"s":"apple","post_type":null}"#), None);
    // Ranked when `orderby` is empty or `relevance`, and not otherwise.
    assert_eq!(found(r#""s":"apple","orderby":"""#).order, ranked);
    assert_eq!(found(r#""s":"apple","orderby":"relevance""#).order, ranked);
    assert_eq!(
        found(r#""s":"apple","orderby":"rele%76ance""#).order,
        ranked
    );
    let asc = found(r#""s":"apple","orderby":"relevance","order":"asc""#).order;
    assert_eq!(asc, [(OrderBy::Relevance, false), (OrderBy::Date, true)]);
    let titled = found(r#""s":"apple","orderby":"title""#).order;
    assert_eq!(titled, [(OrderBy::Title, false)]);
    let listed = found(r#""s":"apple","orderby":{"title":"asc"}"#).order;
    assert_eq!(listed, [(OrderBy::Title, true)]);
    // Every term left out leaves no title to rank, and `relevance` asks for
    // an order that is not SQL.
    let left_out = found(r#""s":"-apple""#);
    assert_eq!(left_out.order, [(OrderBy::Date, false)]);
    let unranked = r#"{"post_type":"post","s":"-apple","orderby":"relevance"}"#;
    assert_eq!(asked(unranked), None);
    // An empty search, `0` and a list are not ranked, nor is one of 1601 bytes.
    for (search, sentence) in [(r#""""#, ""), ("0", "0"), ("[1]", "")] {
        let search = found(&format!(r#""s":{search}"#));
        assert_eq!(search.sentence, sentence);
        assert_eq!(search.order, [(OrderBy::Date, false)], "{sentence}");
    }
    let long = found(&format!(r#""s":"{}""#, "a".repeat(SEARCH_BYTES + 1)));
    assert!(long.search.is_empty());
    let kept = found(&format!(r#""s":"{}""#, "a".repeat(SEARCH_BYTES)));
    assert_eq!(kept.search.len(), 1);
    // A search is no home list, even an empty one; a null `s` is none.
    let stuck = |args: &str| asked_by(&VISITOR, args, "[5]").unwrap().query.sticky;
    assert_eq!(stuck(r#"{"post_type":"post","s":""}"#), Vec::<u64>::new());
    assert_eq!(stuck(r#"{"post_type":"post","s":null}"#), [5]);
}

/// `date_query` is read by its own module; here it is a variable of a query.
#[test]
fn a_date_query_is_a_variable() {
    let dated = query(r#"{"date_query":{"week":3}}"#).dates.unwrap();
    let Some(Clause::Group(clause)) = dated.clauses.first() else {
        panic!("a clause of a date_query is a group");
    };
    let Some(Clause::One(test)) = clause.clauses.first() else {
        panic!("a condition of a clause is one");
    };
    let third = DateCompare::One(hyscribe_model::Comparison::Equal, 3);
    assert_eq!(test.check, DateCheck::Part(DateUnit::Week(1), third));
    assert_eq!(asked(r#"{"date_query":{"before":"yesterday"}}"#), None);
    // A dated list is still a home list, whose sticky posts come first.
    let sticky = asked_by(&VISITOR, r#"{"date_query":{"year":2024}}"#, "[5]");
    assert_eq!(sticky.unwrap().query.sticky, [5]);
}

/// A second list that is no list, or a text that is no UTF-8, is not
/// served, wherever it stands among the others.
#[test]
fn lists_and_texts_that_cannot_be_read_are_not_served() {
    for args in [
        r#"{"post__not_in":"1,2"}"#,
        r#"{"post_parent__not_in":5}"#,
        r#"{"post_parent__in":[1],"post_parent__not_in":"5"}"#,
        r#"{"author__not_in":"2"}"#,
        r#"{"post_name__in":[1]}"#,
    ] {
        assert_eq!(asked(args), None, "{args}");
    }
    let bytes = Value::String(b"image/\xff".to_vec());
    assert_eq!(mime_types(Some(&bytes)), None);
}

/// A search that is no UTF-8 is not served.
#[test]
fn a_search_of_bytes_is_refused() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let search = |text: &[u8]| {
        let mut query = PostQuery::default();
        let entries = [
            (key("post_type"), Value::String(b"post".to_vec())),
            (key("s"), Value::String(text.to_vec())),
        ];
        let searched = super::search(&mut query, &entries, false);
        (searched, query.search)
    };
    assert_eq!(search(b"a"), (Some(true), vec!["a".to_string()]));
    assert_eq!(search(b"a\xff"), (None, Vec::new()));
}

/// What a filter leaves of the link dialog's query: the flags of its caches
/// say nothing, an author may be left out, and a `tax_query` is not served.
#[test]
fn the_link_dialog_s_query_is_read() {
    let tree = b"a:2:{i:2;a:1:{i:0;i:5;}i:5;a:1:{i:0;i:7;}}".to_vec();
    let options = (tree, b"1".to_vec());
    let linked = |args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        link_query(&args, 1, &options)
    };
    let flags = r#"{"suppress_filters":true,"update_post_term_cache":false,"update_post_meta_cache":false,"posts_per_page":20}"#;
    let whole = linked(flags).unwrap();
    assert_eq!(whole.limit, 20);
    let author = |id: &str| {
        let query = linked(&format!(r#"{{"author":{id}}}"#)).unwrap();
        (query.authors, query.excluded_authors)
    };
    assert_eq!(author("3"), (vec![3], vec![]));
    assert_eq!(author("\"-3\""), (vec![], vec![3]));
    assert_eq!(author("0"), (vec![], vec![]));
    let category = linked(r#"{"cat":2}"#).unwrap().terms;
    assert_eq!(
        category.first().map(|filter| &*filter.terms),
        Some(&[2, 5, 7][..])
    );
    assert_eq!(linked(r#"{"tax_query":[]}"#), None);
    assert_eq!(linked(r#"{"wp_link":1}"#), None);
    assert_eq!(link_query(&Value::Null, 1, &options), None);
}
