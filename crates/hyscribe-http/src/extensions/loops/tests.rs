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
    asked(
        &args,
        viewer,
        (&stored, 1),
        (hyscribe_render::date::Zone::Utc, 1_830_283_200),
        &kinds(),
        &|_| None,
    )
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
        ["page", "ticket"]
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
        read: true,
        read_private: vec!["product".into()],
        edit_others: Vec::new(),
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
    assert_eq!(sticky(r#"{"post_type":["product"]}"#), [7]);
    assert_eq!(sticky(r#"{"post_type":"any"}"#), [7]);
    assert_eq!(
        sticky(r#"{"post_type":"post","ignore_sticky_posts":1}"#),
        [0; 0]
    );
    let only =
        r#"{"post_type":"post","ignore_sticky_posts":1,"post__in":[4,5],"post__not_in":[5]}"#;
    let query = visitor(only).unwrap().query;
    assert_eq!(query.include, Some(vec![4, 5]));
    assert_eq!(query.exclude, [0; 0]);
    // PHP leaves the second list out of the sticky posts, which is not served.
    assert!(visitor(r#"{"post__in":[4],"post__not_in":[5]}"#).is_none());
    let without = visitor(r#"{"ignore_sticky_posts":1,"post__not_in":[5]}"#);
    assert_eq!(without.unwrap().query.exclude, [5]);
}

/// What a query finds, whether a statement fails, in its place, or the time
/// is up.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_query_is_looked_up() {
    let config = hyscribe_testkit::fixture_database();
    let group = r#"{"public":true,"hierarchical":true}"#;
    let group = json_decode(group.as_bytes()).unwrap();
    let group = hyscribe_render::types::Taxonomy::registered("ext_group", &["post".into()], &group);
    let rewriter = crate::rewrite::Rewriter::of_types(kinds(), vec![group]);
    let site = crate::tests::site_over(rewriter, config.clone()).await;
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let viewer = Viewer::default();
    // The post 1 is the one sticky post there is.
    let stored = [b"5".to_vec(), Vec::new(), b"a:1:{i:0;i:1;}".to_vec()];
    let ids: Vec<String> = (1..=query::MAX_TERMS).map(|id| id.to_string()).collect();
    let ids = ids.join(",");
    let terms = r#"[{"taxonomy":"category","terms":[1]}]"#;
    for (args, listed, total, per_page, pages) in [
        (r#"{"post_type":"post"}"#.to_string(), 1, 1, 5, 1),
        (r#"{"post_type":"page","posts_per_page":-1}"#.into(), 1, 1, -1, 0),
        (r#"{"post_type":"post","no_found_rows":true}"#.into(), 1, 0, 5, 0),
        // The sticky post alone is no post found.
        (r#"{"post_type":"post","offset":1}"#.into(), 1, 0, 5, 0),
        (r#"{"post_type":"post","s":"zzz","ignore_sticky_posts":1}"#.into(), 0, 0, 5, 0),
        (format!(r#"{{"post_type":"post","cat":1,"tax_query":{terms}}}"#), 1, 1, 5, 1),
        (
            r#"{"post_type":"post","ignore_sticky_posts":1,"tax_query":[{"taxonomy":"ext_group","terms":[1]}]}"#.into(),
            0, 0, 5, 0,
        ),
        (
            r#"{"post_type":"post","ignore_sticky_posts":1,"tax_query":[{"taxonomy":"post_tag","terms":[1]}]}"#.into(),
            0, 0, 5, 0,
        ),
        // More terms than a query looks up find nothing.
        (format!(r#"{{"post_type":"post","category__in":[{ids}],"tax_query":{terms}}}"#), 0, 0, 0, 0),
        (r#"{"post_type":"order"}"#.into(), 0, 0, 0, 0),
    ] {
        let value = json_decode(args.as_bytes()).unwrap();
        let expected = (listed, total, per_page, pages);
        let past = Instant::now().checked_sub(QUERY_TIME);
        let mut late = Read::Shadow(&site.db);
        let late = found((&site, &mut late), &viewer, (&stored, 1), &value, past).await;
        let mut failed = 0;
        for budget in 0.. {
            let mut write = writer.begin().await.unwrap();
            write.fail_after(budget);
            let mut read = Read::Action(&mut write);
            let Ok(found) = found((&site, &mut read), &viewer, (&stored, 1), &value, None).await
            else {
                failed += 1;
                continue;
            };
            let found = (found.posts.len(), found.found, found.per_page, found.pages);
            assert_eq!(found, expected, "{args}");
            break;
        }
        assert_eq!(late.is_err(), failed > 0, "{args}");
    }
}
