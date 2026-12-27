// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::json_decode;

use super::*;

/// A shop's types: one with an archive, one searches leave out and one
/// without pages of its own.
fn kinds() -> Vec<PostType> {
    let kind =
        |name: &str, args: &str| PostType::registered(name, &json_decode(args.as_bytes()).unwrap());
    vec![
        kind("product", r#"{"public":true,"has_archive":true}"#),
        kind("ticket", r#"{"public":true,"exclude_from_search":true}"#),
        kind("order", "{}"),
    ]
}

fn of(args: &str, viewer: &Viewer) -> Option<Asked> {
    let stored = [b"5".to_vec(), Vec::new(), b"a:1:{i:0;i:7;}".to_vec()];
    let args = json_decode(args.as_bytes()).unwrap();
    asked(&args, viewer, (&stored, 1), &kinds(), &|_| None)
}

fn visitor(args: &str) -> Option<Asked> {
    of(args, &Viewer::default())
}

fn statuses(asked: &Asked) -> Vec<(&str, Option<u64>)> {
    let statuses = asked.query.statuses.iter();
    statuses
        .map(|filter| (filter.status.as_str(), filter.author))
        .collect()
}

/// Types without pages of their own are never listed, by name or by `any`,
/// which leaves out those searches do.
#[test]
fn only_types_with_pages_are_listed() {
    let listed = |given: &str| types(json_decode(given.as_bytes()).as_ref(), &kinds());
    assert_eq!(types(None, &kinds()), ["post"]);
    assert_eq!(listed(r#""product""#), ["product"]);
    assert_eq!(
        listed(r#"["order","ticket","page","none"]"#),
        ["ticket", "page"]
    );
    assert_eq!(
        listed(r#""any""#),
        ["post", "page", "attachment", "product"]
    );
    assert!(visitor(r#"{"post_type":"order"}"#).is_none());
    assert!(visitor("[]").is_none());
    assert!(visitor(r#""x""#).is_none());
}

/// Statuses only narrow what the viewer may see: the published posts, and
/// for a user the private ones they may read.
#[test]
fn statuses_never_widen_what_is_seen() {
    let published = [("publish", None)];
    for args in [
        r#"{"post_type":"post"}"#,
        r#"{"post_type":"post","post_status":""}"#,
        r#"{"post_type":"post","post_status":"any"}"#,
        r#"{"post_type":"post","post_status":["publish","draft"]}"#,
    ] {
        let asked = visitor(args).unwrap();
        assert_eq!(statuses(&asked), published, "{args}");
        assert!(!asked.query.logged_in);
    }
    for args in [
        r#"{"post_type":"post","post_status":"private,draft"}"#,
        r#"{"post_type":"post","post_status":[5]}"#,
    ] {
        assert!(visitor(args).is_none(), "{args}");
    }
    let user = Viewer {
        user: 3,
        read_private: vec!["product".into()],
        toolbar: false,
    };
    let own = of(r#"{"post_type":"post","post_status":"private"}"#, &user).unwrap();
    assert_eq!(statuses(&own), [("private", Some(3))]);
    assert!(own.query.logged_in);
    let any = of(r#"{"post_type":["post","product"]}"#, &user).unwrap();
    let mut all = statuses(&any);
    all.sort_unstable();
    all.dedup();
    let expected = [("private", None), ("private", Some(3)), ("publish", None)];
    assert_eq!(all, expected);
}

/// The sticky posts go first on a list of posts, not on a type's archive,
/// and `post__in` alone selects where none is looked for.
#[test]
fn sticky_posts_and_lists_of_ids() {
    let sticky = |args: &str| visitor(args).unwrap().query.sticky;
    assert_eq!(sticky(r#"{"post_type":"post"}"#), [7]);
    assert_eq!(sticky(r#"{"post_type":"product"}"#), [0; 0]);
    assert_eq!(
        sticky(r#"{"post_type":"post","ignore_sticky_posts":1}"#),
        [0; 0]
    );
    let only =
        r#"{"post_type":"post","ignore_sticky_posts":1,"post__in":[4,5],"post__not_in":[5]}"#;
    let query = visitor(only).unwrap().query;
    assert_eq!(query.include, Some(vec![4, 5]));
    assert_eq!(query.exclude, [0; 0]);
}
