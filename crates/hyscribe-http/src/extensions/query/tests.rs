// SPDX-License-Identifier: AGPL-3.0-or-later

//! How the query variables are read; the queries' answers are PHP's in
//! `reference/rest/extension.list`.

use hyscribe_model::{
    DateCheck, DateCompare, DateUnit, MetaCast, MetaClause, MetaCompare, MetaQuery, MetaTest,
    OrderBy,
};

use super::*;

/// The site's time zone and the request's clock: UTC at 20:00 on 31 Dec 2027.
const SITE: (hyscribe_render::date::Zone, i64) = (hyscribe_render::date::Zone::Utc, 1_830_283_200);

const VISITOR: Asker = Asker {
    admin: false,
    user: 0,
    private_posts: false,
    private_pages: false,
    statuses: Vec::new(),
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
    wp_query(&args, asker, (b"10", &sticky, &tree, 1), SITE, &registered)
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
        statuses: Vec::new(),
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
    // One an extension registered is read by name, and left out of `any`
    // unless it is searched.
    let own = |name: &str, searched| OwnStatus {
        name: name.into(),
        public: false,
        searched,
    };
    let asker = Asker {
        statuses: vec![own("ext_hold", false), own("ext_open", true)],
        ..VISITOR
    };
    let read = |status: &str| {
        let args = format!(r#"{{"post_status":"{status}"}}"#);
        let query = asked_by(&asker, &args, "[]").unwrap().query;
        (query.statuses, query.statuses_out)
    };
    assert_eq!(
        read("ext_open,publish,ext_gone"),
        (
            vec![
                filter("publish", None, None),
                filter("ext_open", None, None)
            ],
            None
        )
    );
    assert_eq!(
        read("any"),
        (Vec::new(), out(&["trash", "auto-draft", "ext_hold"]))
    );
    assert_eq!(
        read("any,ext_hold"),
        (Vec::new(), out(&["trash", "auto-draft"]))
    );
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
    let by = |by, ascending| Some(vec![(by, ascending)]);
    assert_eq!(with_meta(r#""meta_value""#), by(OrderBy::Meta(0), false));
    assert_eq!(
        with_meta(r#""meta_value_num""#),
        by(OrderBy::MetaNumber(0), false)
    );
    assert_eq!(with_meta(r#"{"_k":"ASC"}"#), by(OrderBy::Meta(0), true));
    assert_eq!(with_meta(r#""_other""#), by(OrderBy::Date, false));
    assert_eq!(with_meta(r#""rand""#), by(OrderBy::Random, true));
    assert_eq!(
        order(r#"{"orderby":"meta_value"}"#),
        Some(vec![(OrderBy::Date, false)])
    );
}

/// A clause of a meta query sorts by its name, its place counted in depth,
/// duplicate names suffixed `-1`, `-2`, ... as `WP_Meta_Query` names them;
/// one not every post found has a row of does not.
#[test]
fn a_clause_sorts_by_its_name() {
    let order = |meta: &str, by: &str| {
        let args = format!(r#"{{"meta_query":{meta},"orderby":"{by}"}}"#);
        asked(&args).map(|asked| asked.query.order)
    };
    let by = |by| Some(vec![(by, false)]);
    let nested = r#"{"a":{"key":"_a"},"b":{"title":{"key":"_b"},"ID":{"key":"_c"}}}"#;
    assert_eq!(order(nested, "a"), by(OrderBy::Meta(0)));
    assert_eq!(order(nested, "_a"), by(OrderBy::Meta(0)));
    assert_eq!(order(nested, "title"), by(OrderBy::Meta(1)));
    assert_eq!(order(nested, "ID"), by(OrderBy::Id));
    assert_eq!(order(nested, "b"), by(OrderBy::Date));
    assert_eq!(order(nested, "_b"), by(OrderBy::Date));
    for alias in ["mt1", "wp_postmeta", "wp_postmeta-1"] {
        assert_eq!(order(nested, alias), None, "{alias}");
    }
    assert_eq!(order(nested, "mtx"), by(OrderBy::Date));
    assert_eq!(order(nested, "wp_postmeta-x"), by(OrderBy::Date));
    let either = r#"{"relation":"OR","a":{"key":"_a"},"b":{"key":"_b"}}"#;
    assert_eq!(order(either, "a"), None);
    assert_eq!(order(either, "b"), None);
    assert_eq!(order(either, "meta_value"), None);
    assert_eq!(order(either, "date"), by(OrderBy::Date));
    let one = r#"{"relation":"OR","a":{"key":"_a"}}"#;
    assert_eq!(order(one, "a"), by(OrderBy::Meta(0)));
    let missing = r#"{"a":{"key":"_a","compare":"NOT EXISTS"}}"#;
    assert_eq!(order(missing, "a"), None);
    let twice = r#"{"a":{"key":"_a"},"b":{"a":{"key":"_b"}}}"#;
    assert_eq!(order(twice, "a"), by(OrderBy::Meta(0)));
    assert_eq!(order(twice, "a-1"), by(OrderBy::Meta(1)));
    assert_eq!(order(twice, "a-2"), by(OrderBy::Date));
    let thrice = r#"{"a":{"key":"_a"},"a-1":{"key":"_b"},"x":{"a":{"key":"_c"}}}"#;
    assert_eq!(order(thrice, "a"), by(OrderBy::Meta(0)));
    assert_eq!(order(thrice, "a-1"), by(OrderBy::Meta(1)));
    assert_eq!(order(thrice, "a-2"), by(OrderBy::Meta(2)));
    // An unnamed clause before a clause named like a join alias keeps it from
    // sorting, whereas without an unnamed clause before it the name sorts.
    let shadowed = r#"{"0":{"key":"_a"},"mt1":{"key":"_b"},"wp_postmeta":{"key":"_c"}}"#;
    assert_eq!(order(shadowed, "mt1"), None);
    assert_eq!(order(shadowed, "wp_postmeta"), None);
    let unshadowed = r#"{"a":{"key":"_a"},"mt1":{"key":"_b"}}"#;
    assert_eq!(order(unshadowed, "mt1"), by(OrderBy::Meta(1)));
    // An empty name or `"0"` is none, as PHP names such a clause itself.
    let query = hyscribe_phpser::json_decode(br#"{"":{"key":"_a"}}"#).unwrap();
    let asked = meta::asked(|name| (name == "meta_query").then_some(&query));
    assert_eq!(asked.flatten().unwrap().order(b""), Some(None));
    let zero = Value::Array(vec![(
        Key::String(b"0".to_vec()),
        hyscribe_phpser::json_decode(br#"{"key":"_a"}"#).unwrap(),
    )]);
    let asked = meta::asked(|name| (name == "meta_query").then_some(&zero));
    assert_eq!(asked.flatten().unwrap().order(b"0"), Some(None));
}

/// `meta_key` and its value make a clause before those of a `meta_query`,
/// both to be met; a value without a key is not served.
#[test]
fn a_meta_key_is_the_first_clause() {
    let meta = |args: &str| asked(args).map(|asked| asked.query.meta);
    let key = || Clause::One(clause("_k", None));
    let alone = MetaQuery {
        any: false,
        clauses: vec![key()],
    };
    assert_eq!(meta(r#"{"meta_key":"_k"}"#), Some(Some(alone.clone())));
    for exact in [
        r#"{"meta_key":"_k","meta_compare_key":"="}"#,
        r#"{"meta_key":"_k","meta_compare_key":"exists"}"#,
        r#"{"meta_key":"_k","meta_compare_key":"~"}"#,
        r#"{"meta_key":"_k","meta_compare_key":""}"#,
        r#"{"meta_key":"_k","meta_type_key":""}"#,
    ] {
        assert_eq!(meta(exact), Some(Some(alone.clone())), "{exact}");
    }
    assert_eq!(meta(r#"{"meta_compare_key":"="}"#), Some(None));
    assert_eq!(meta(r#"{"meta_type_key":""}"#), Some(None));
    let both =
        r#"{"meta_key":"_k","meta_query":{"relation":"OR","0":{"key":"_a"},"1":{"key":"_b"}}}"#;
    let either = MetaQuery {
        any: true,
        clauses: vec![
            Clause::One(clause("_a", None)),
            Clause::One(clause("_b", None)),
        ],
    };
    let both_met = MetaQuery {
        any: false,
        clauses: vec![key(), Clause::Group(either)],
    };
    assert_eq!(meta(both), Some(Some(both_met)));
    for none in ["null", "\"\"", "[]"] {
        let empty = format!(r#"{{"meta_value":{none}}}"#);
        assert_eq!(meta(&empty), Some(None), "{none}");
    }
    for unserved in [
        r#"{"meta_value":"x"}"#,
        r#"{"meta_value":0}"#,
        r#"{"meta_key":["_a"]}"#,
        r#"{"meta_key":5}"#,
        r#"{"meta_key":"_k","meta_value":true}"#,
        r#"{"meta_key":"_k","meta_compare":["="]}"#,
        r#"{"meta_key":"_k","meta_compare_key":"LIKE"}"#,
        r#"{"meta_key":"_k","meta_compare_key":["="]}"#,
        r#"{"meta_key":"_k","meta_type_key":"BINARY"}"#,
        r#"{"meta_compare_key":"LIKE"}"#,
        r#"{"meta_compare_key":["="]}"#,
        r#"{"meta_type_key":"BINARY"}"#,
        r#"{"meta_key":"_k","meta_query":[{"value":"x"}]}"#,
    ] {
        assert_eq!(meta(unserved), None, "{unserved}");
    }
    let clauses = |n: usize| vec![r#"{"key":"_a"}"#; n].join(",");
    let held = |n| {
        meta(&format!(
            r#"{{"meta_key":"_k","meta_query":[{}]}}"#,
            clauses(n)
        ))
    };
    assert!(held(59).is_some());
    assert_eq!(held(60), None);
}

fn meta(clauses: &str) -> Option<Option<MetaQuery>> {
    let args = format!(r#"{{"meta_query":{clauses}}}"#);
    asked(&args).map(|asked| asked.query.meta)
}

fn clause(key: &str, value: Option<(MetaCompare, &str)>) -> MetaClause {
    MetaClause {
        key: key.into(),
        test: value.map_or(MetaTest::Exists, |(compare, value)| {
            MetaTest::Is(compare, value.into())
        }),
        cast: MetaCast::Char,
    }
}

/// Lists, ranges, no row and casts.
#[test]
fn meta_values_are_compared_as_lists_and_ranges_by_type() {
    let one = |fields: &str| {
        let meta = meta(&format!(r#"[{{"key":"_k",{fields}}}]"#))?.unwrap();
        let clause = meta.first_order()[0].clone();
        Some((clause.test, clause.cast))
    };
    let texts = |values: &[&str]| values.iter().map(|v| v.to_string()).collect();
    let within = |yes, values: &[&str]| Some((MetaTest::In(yes, texts(values)), MetaCast::Char));
    assert_eq!(one(r#""value":["a",5]"#), within(true, &["a", "5"]));
    assert_eq!(
        one(r#""compare":"not in","value":"a,, b\n""#),
        within(false, &["a", "b", ""])
    );
    assert_eq!(one(r#""compare":"IN","value":7"#), within(true, &["7"]));
    let long = |n: usize| format!(r#""value":[{}]"#, vec!["1"; n].join(","));
    assert!(one(&long(hyscribe_ext::MAX_QUERY_LIST)).is_some());
    assert_eq!(one(&long(hyscribe_ext::MAX_QUERY_LIST + 1)), None);
    let between = |yes, low: &str, high: &str| {
        let test = MetaTest::Between(yes, [low.into(), high.into()]);
        Some((test, MetaCast::Signed))
    };
    assert_eq!(
        one(r#""compare":"BETWEEN","value":[1,2,3],"type":"NUMERIC""#),
        between(true, "1", "2")
    );
    assert_eq!(
        one(r#""compare":"NOT BETWEEN","value":"1 2","type":"signed""#),
        between(false, "1", "2")
    );
    assert_eq!(
        one(r#""compare":"NOT EXISTS","value":true"#),
        Some((MetaTest::Missing, MetaCast::Char))
    );
    let casts = [
        ("CHAR", MetaCast::Char),
        ("money", MetaCast::Char),
        ("UNSIGNED", MetaCast::Unsigned),
        ("date", MetaCast::Date),
        ("DATETIME", MetaCast::DateTime),
        ("TIME", MetaCast::Time),
        ("DECIMAL", MetaCast::Decimal(10, 0)),
        ("DECIMAL(65)", MetaCast::Decimal(65, 0)),
        ("DECIMAL(5,5)", MetaCast::Decimal(5, 5)),
        ("DECIMAL(40, 30)", MetaCast::Decimal(40, 30)),
    ];
    for (name, cast) in casts {
        let fields = format!(r#""compare":">=","value":" 1 ","type":"{name}""#);
        let test = MetaTest::Is(MetaCompare::AtLeast, "1".into());
        assert_eq!(one(&fields), Some((test, cast)), "{name}");
    }
    // Digits that are no text are no size.
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let clause = |kind: &[u8]| {
        let fields = [("key", &b"a"[..]), ("value", b"1"), ("type", kind)];
        let fields = fields.map(|(name, value)| (key(name), Value::String(value.to_vec())));
        let clauses = Value::Array(vec![(Key::Int(0), Value::Array(fields.to_vec()))]);
        let args = Value::Array(vec![(key("meta_query"), clauses)]);
        wp_query(
            &args,
            &VISITOR,
            (b"10", &Value::Null, &Value::Null, 1),
            SITE,
            &|_| None,
        )
    };
    assert!(clause(b"DECIMAL(5)").is_some());
    assert_eq!(clause(b"DECIMAL(\xff)"), None);
}

/// First order clauses, each compared as `get_sql_for_clause()` compares:
/// an unknown `compare` as `=`, `EXISTS` with a value as `=`, values
/// trimmed, `relation` `OR` in any case.
#[test]
fn meta_clauses_as_wp_meta_query_reads_them() {
    let one = |fields: &str| {
        let meta = meta(&format!("[{{{fields}}}]"))?.unwrap();
        Some(meta.first_order().into_iter().cloned().collect::<Vec<_>>())
    };
    let compared = [
        (r#""compare":"=""#, MetaCompare::Equal),
        (r#""compare":"exists""#, MetaCompare::Equal),
        (r#""compare":"~""#, MetaCompare::Equal),
        (r#""compare":"!=""#, MetaCompare::NotEqual),
        (r#""compare":">""#, MetaCompare::More),
        (r#""compare":">=""#, MetaCompare::AtLeast),
        (r#""compare":"<""#, MetaCompare::Less),
        (r#""compare":"<=""#, MetaCompare::AtMost),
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
    assert_eq!(one(r#""key":"_k","compare_key":"=""#), keyed);
    assert_eq!(one(r#""key":"_k","compare_key":"exists""#), keyed);
    assert_eq!(one(r#""key":"_k","compare_key":"~""#), keyed);
    assert_eq!(
        one(r#""key":"_k","compare_key":null,"type_key":null"#),
        keyed
    );
    let both = r#"{"relation":"or","a":{"key":"_a"},"b":5,"c":{"key":"_c","value":"x"}}"#;
    let either = MetaQuery {
        any: true,
        clauses: vec![
            Clause::One(clause("_a", None)),
            Clause::One(clause("_c", Some((MetaCompare::Equal, "x")))),
        ],
    };
    assert_eq!(meta(both), Some(Some(either)));
    assert!(!meta(r#"[{"key":"_a"}]"#).unwrap().unwrap().any);
    // None at all, or not a list.
    assert_eq!(meta("[]"), Some(None));
    assert_eq!(meta(r#""x""#), Some(None));
    assert_eq!(meta(r#"{"relation":"AND"}"#), Some(None));
    assert_eq!(meta("[[],[[]]]"), Some(None));
    let nested = |depth: usize| {
        let (open, close) = ("[".repeat(depth), "]".repeat(depth));
        meta(&format!(r#"{open}{{"key":"_k"}}{close}"#))
    };
    assert!(nested(4).unwrap().is_some());
    assert_eq!(nested(5), None);
    let many = |n: usize| meta(&format!("[{}]", vec![r#"{"key":"_k"}"#; n].join(",")));
    assert!(many(60).is_some());
    assert_eq!(many(61), None);
}

/// What `get_sql_for_clause()` reads otherwise is not served:
/// casts and key comparisons, lists where one value is compared, null and
/// other values, a range of one, clauses with no key and a list as
/// `relation`.
#[test]
fn other_meta_clauses_are_not_served() {
    let unserved = [
        r#"[{"key":"_k","compare":"=","value":["a"]}]"#,
        r#"[{"key":"_k","compare":"BETWEEN","value":"1"}]"#,
        r#"[{"key":"_k","compare":"BETWEEN","value":{"a":1,"b":2}}]"#,
        r#"[{"key":"_k","value":{"1":"a"}}]"#,
        r#"[{"key":"_k","value":[null]}]"#,
        r#"[{"key":"_k","compare":"IN","value":true}]"#,
        r#"[{"key":" _k","compare":"NOT EXISTS"}]"#,
        r#"[{"key":"_k","compare":["="]}]"#,
        r#"[{"key":"_k","compare":"REGEXP","value":"1","type":"NUMERIC"}]"#,
        r#"[{"key":"_k","compare":"NOT REGEXP","value":"1","type":"DATE"}]"#,
        r#"[{"key":"_k","type":["DATE"]}]"#,
        r#"[{"key":"_k","type":"BINARY"}]"#,
        r#"[{"key":"_k","type":"NUMERIC(10,2)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(66)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(0)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(5,6)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(40,31)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(5,)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(+5)"}]"#,
        r#"[{"key":"_k","type":"DECIMAL(5"}]"#,
        r#"[{"key":"_k","value":null}]"#,
        r#"[{"key":"_k","value":true}]"#,
        r#"[{"key":"_k","compare_key":"LIKE"}]"#,
        r#"[{"key":"_k","compare_key":"!="}]"#,
        r#"[{"key":"_k","compare_key":"NOT LIKE"}]"#,
        r#"[{"key":"_k","compare_key":"IN"}]"#,
        r#"[{"key":"_k","compare_key":"NOT IN"}]"#,
        r#"[{"key":"_k","compare_key":"NOT EXISTS"}]"#,
        r#"[{"key":"_k","compare_key":"REGEXP"}]"#,
        r#"[{"key":"_k","compare_key":"RLIKE"}]"#,
        r#"[{"key":"_k","compare_key":"NOT REGEXP"}]"#,
        r#"[{"key":"_k","compare_key":["="]}]"#,
        r#"[{"key":"_k","type_key":"BINARY"}]"#,
        r#"[{"key":"_k","type_key":"CHAR"}]"#,
        r#"[{"key":["_a","_b"]}]"#,
        r#"[{"value":"x"}]"#,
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
/// a list or a text cleaned of all but digits, commas and minus signs, those
/// below 0 left out.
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
    assert_eq!(terms(r#"{"cat":[1,"3"]}"#), [category(&[1, 3])]);
    let out = TermFilter {
        exclude: true,
        ..category(&[2, 5, 7])
    };
    assert_eq!(terms(r#"{"cat":"1,-2"}"#), [category(&[1]), out]);
    let long = |n: usize| asked(&format!(r#"{{"cat":[{}]}}"#, vec!["0"; n].join(",")));
    assert!(long(hyscribe_ext::MAX_QUERY_LIST).is_some());
    assert_eq!(long(hyscribe_ext::MAX_QUERY_LIST + 1), None);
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
    assert_eq!(sticky(r#"{"cat":-2}"#), [5]);
    assert_eq!(sticky(r#"{"author":"0"}"#), [5]);
    assert_eq!(sticky(r#"{"author":2}"#), Vec::<u64>::new());
    assert_eq!(sticky(r#"{"tag":"x"}"#), Vec::<u64>::new());
}

/// A value of another kind than the variable takes, a term of 0 and a list
/// past the bound are not served.
#[test]
fn slugs_and_lists_of_another_kind_are_not_served() {
    let long = vec![r#""a""#; hyscribe_ext::MAX_QUERY_LIST + 1].join(",");
    for args in [
        r#"{"category_name":["a"]}"#.to_owned(),
        r#"{"category_name":true}"#.to_owned(),
        r#"{"tag":["a"]}"#.to_owned(),
        r#"{"tag":false}"#.to_owned(),
        r#"{"tag_slug__in":"a"}"#.to_owned(),
        r#"{"tag_slug__and":[1]}"#.to_owned(),
        r#"{"tag__and":"1"}"#.to_owned(),
        r#"{"category__and":[1,0]}"#.to_owned(),
        r#"{"showposts":[1]}"#.to_owned(),
        format!(r#"{{"tag_slug__in":[{long}]}}"#),
    ] {
        assert_eq!(asked(&args), None, "{args}");
    }
    assert!(asked(r#"{"tag":null}"#).is_some());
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

/// A user list takes first order clauses compared as text, whichever way
/// they are joined; an order of values, a list, a cast, a key left out and a
/// query in the query are refused.
#[test]
fn a_user_list_compares_meta_as_text() {
    let of = |asked: &str| {
        super::meta::of_users(&hyscribe_phpser::json_decode(asked.as_bytes()).unwrap())
    };
    let of_one = |fields: &str| of(&format!(r#"[{{"key":"tier"{fields}}}]"#));
    let one = |test| {
        Some(Some(MetaQuery {
            any: false,
            clauses: vec![Clause::One(MetaClause {
                key: "tier".into(),
                test,
                cast: MetaCast::Char,
            })],
        }))
    };
    assert_eq!(of("[]"), Some(None));
    assert_eq!(of(r#"{"relation":["OR"]}"#), None);
    assert_eq!(of_one(""), one(MetaTest::Exists));
    for (compare, read) in [
        ("=", MetaCompare::Equal),
        ("!=", MetaCompare::NotEqual),
        ("LIKE", MetaCompare::Like),
        ("NOT LIKE", MetaCompare::NotLike),
        ("REGEXP", MetaCompare::Regexp),
        ("NOT REGEXP", MetaCompare::NotRegexp),
    ] {
        let fields = format!(r#","value":"a","compare":"{compare}""#);
        assert_eq!(of_one(&fields), one(MetaTest::Is(read, "a".into())));
    }
    for refused in [
        ">",
        ">=",
        "<",
        "<=",
        "IN",
        "NOT IN",
        "BETWEEN",
        "NOT EXISTS",
    ] {
        let fields = format!(r#","value":"1,2","compare":"{refused}""#);
        assert_eq!(of_one(&fields), None, "{refused}");
    }
    assert_eq!(of_one(r#","value":"1","type":"NUMERIC""#), None);
    assert_eq!(of(r#"[{"key":"tier"},[{"key":"tier"}]]"#), None);
    let either = of(r#"{"relation":"OR","0":{"key":"tier"},"1":{"key":"tier"}}"#);
    let either = either.unwrap().unwrap();
    assert_eq!((either.any, either.clauses.len()), (true, 2));
}

/// What a filter leaves of the link dialog's query: the flags of its caches
/// say nothing, an author may be left out, and a `tax_query` is not served.
#[test]
fn the_link_dialog_s_query_is_read() {
    let tree = b"a:2:{i:2;a:1:{i:0;i:5;}i:5;a:1:{i:0;i:7;}}".to_vec();
    let options = (tree, b"1".to_vec());
    let linked = |args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        link_query(&args, 1, &options, SITE)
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
    // A tree that does not unserialize gives no children.
    let broken = (b"a:1:{".to_vec(), b"1".to_vec());
    let args = hyscribe_phpser::json_decode(br#"{"cat":2}"#).unwrap();
    let category = link_query(&args, 1, &broken, SITE).unwrap().terms;
    assert_eq!(
        category.first().map(|filter| &*filter.terms),
        Some(&[2][..])
    );
    assert_eq!(linked(r#"{"tax_query":[]}"#), None);
    assert_eq!(linked(r#"{"wp_link":1}"#), None);
    assert_eq!(link_query(&Value::Null, 1, &options, SITE), None);
}

/// A collection's `orderby` is its column's in `WP_Query`, and its first
/// page of posts alone has the sticky ones, when asked not to ignore them.
#[test]
fn a_changed_collection_is_ordered_and_stuck_as_asked() {
    let changed = |post_type: &str, args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let mut query = PostQuery {
            post_types: vec![post_type.into()],
            limit: 10,
            include: Some(vec![3, 1]),
            names: vec!["b".into()],
            ..PostQuery::default()
        };
        let listed = Listed {
            args: args.as_array().unwrap(),
            changed: &["ignore_sticky_posts"],
            sticky: vec![5],
            start_of_week: 1,
            site: SITE,
        };
        change_listed(&mut query, &listed, &|_| None).unwrap();
        query
    };
    let column = |by: &str| {
        let args = format!(r#"{{"orderby":"{by}","order":"asc"}}"#);
        changed("post", &args).order.first().map(|(by, _)| *by)
    };
    assert_eq!(column("id"), Some(OrderBy::Id));
    assert_eq!(column("include"), Some(OrderBy::Included));
    assert_eq!(column("slug"), Some(OrderBy::Name));
    assert_eq!(column("include_slugs"), column("post_name__in"));
    assert_ne!(column("include_slugs"), column("date"));
    let sticky = |post_type: &str, args: &str| changed(post_type, args).sticky;
    let kept = r#"{"ignore_sticky_posts":false}"#;
    assert_eq!(sticky("post", kept), [5]);
    assert!(sticky("page", kept).is_empty());
    assert!(sticky("post", "{}").is_empty());
    let second = r#"{"ignore_sticky_posts":false,"paged":2}"#;
    assert!(sticky("post", second).is_empty());
}

/// A `tax_query` a filter changed takes the place of the terms the request
/// asked for; one it took away leaves none.
#[test]
fn a_changed_tax_query_replaces_the_terms_asked_for() {
    let changed = |args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let mut query = PostQuery {
            post_types: vec!["post".into()],
            limit: 10,
            terms: vec![hyscribe_model::TermFilter {
                taxonomy: "category".into(),
                terms: vec![1],
                exclude: false,
            }],
            ..PostQuery::default()
        };
        let listed = Listed {
            args: args.as_array().unwrap(),
            changed: &["tax_query"],
            sticky: Vec::new(),
            start_of_week: 1,
            site: SITE,
        };
        let tax = change_listed(&mut query, &listed, &|_| None).unwrap();
        assert!(query.terms.is_empty() && query.tax.is_none());
        tax.map(|tax| tax.clauses.len())
    };
    let clause = r#"{"taxonomy":"category","field":"term_id","terms":[2]}"#;
    assert_eq!(changed(&format!(r#"{{"tax_query":[{clause}]}}"#)), Some(1));
    assert_eq!(changed("{}"), None);
    // `meta_compare_key` and `meta_type_key` are checked when changed on a collection.
    for (var, args, ok) in [
        (
            "meta_compare_key",
            r#"{"meta_key":"_k","meta_compare_key":"="}"#,
            true,
        ),
        (
            "meta_compare_key",
            r#"{"meta_key":"_k","meta_compare_key":"LIKE"}"#,
            false,
        ),
        (
            "meta_type_key",
            r#"{"meta_key":"_k","meta_type_key":""}"#,
            true,
        ),
        (
            "meta_type_key",
            r#"{"meta_key":"_k","meta_type_key":"BINARY"}"#,
            false,
        ),
    ] {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let mut query = PostQuery {
            post_types: vec!["post".into()],
            limit: 10,
            ..PostQuery::default()
        };
        let listed = Listed {
            args: args.as_array().unwrap(),
            changed: &[var],
            sticky: Vec::new(),
            start_of_week: 1,
            site: SITE,
        };
        assert_eq!(
            change_listed(&mut query, &listed, &|_| None).is_some(),
            ok,
            "{var} {args:?}"
        );
    }
}
