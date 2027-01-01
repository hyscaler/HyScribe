// SPDX-License-Identifier: AGPL-3.0-or-later

//! The two steps of an extension's post insert; its rows are checked against
//! PHP's by the activation golden `admin-plugins-activate-posts`.

use hyscribe_db::Writer;
use hyscribe_phpser::json_decode;

use super::*;
use crate::terms::Taxonomy;
use crate::tests::{ONE_AT_A_TIME, admin, connection, writer};

fn args(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

/// A flat taxonomy of the extension's, counted as core counts.
fn taxonomy(name: &str) -> Registered {
    Registered {
        name: name.into(),
        hierarchical: false,
        object_types: Vec::new(),
        counter: None,
        default_term: false,
    }
}

/// Every database call of both steps can fail, and ends the insert.
#[tokio::test]
async fn database_errors_end_every_step() {
    let post_type = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    let post_type = post_type.with_taxonomies(vec![taxonomy("ext_kind")]);
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let ctx = admin();
            let prepared = wp_insert_post_data(w, &ctx, item("publish", b"A"), &post_type).await?;
            let meta = [("_ext".to_string(), Value::String(b"a".to_vec()))];
            let (id, _) = wp_insert_registered_post(w, &ctx, prepared, &meta).await?;
            let change = |args: &mut PostArgs| args.content = b"B".to_vec();
            let prepared = wp_update_post_data(w, &ctx, id, &change, &post_type).await?;
            wp_insert_registered_post(w, &ctx, prepared, &meta).await?;
            for removal in [Removal::Trash, Removal::Untrash, Removal::Delete(true)] {
                wp_remove_registered_post(w, &ctx, id, removal, &post_type).await?;
            }
            Ok(())
        },
    )
    .await;
    // And the terms of its taxonomies an insert sets.
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let mut given = item("publish", b"A");
            let kind = crate::terms::Registered {
                name: "ext_kind".into(),
                hierarchical: false,
                object_types: vec!["ext_item".into()],
                default_term: false,
                counter: None,
            };
            given.registered_terms = vec![(kind, Value::String(b"Red".to_vec()))];
            let prepared = wp_insert_post_data(w, &admin(), given, &post_type).await?;
            let (id, _) = wp_insert_registered_post(w, &admin(), prepared, &[]).await?;
            let removal = Removal::Delete(true);
            wp_remove_registered_post(w, &admin(), id, removal, &post_type).await?;
            Ok(())
        },
    )
    .await;
    // A private post's link asks whether the person may read it.
    let post_type = post_type.with_core_statuses();
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let given = item("private", b"A");
            let prepared = wp_insert_post_data(w, &admin(), given, &post_type).await?;
            let written = wp_insert_registered_post(w, &admin(), prepared, &[]).await;
            written.map(drop)
        },
    )
    .await;
}

/// Every database call of a change of a post or a page can fail.
#[tokio::test]
async fn database_errors_end_every_core_step() {
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let ctx = admin();
            let change = |args: &mut PostArgs| args.content = b"B".to_vec();
            let prepared = wp_update_core_post_data(w, &ctx, (1, "post"), &change).await?;
            wp_insert_registered_post(w, &ctx, prepared, &[]).await?;
            for removal in [Removal::Trash, Removal::Untrash, Removal::Delete(true)] {
                wp_remove_core_post(w, &ctx, (1, "post"), removal).await?;
            }
            Ok(())
        },
    )
    .await;
}

/// A type that supports revisions.
const REVISIONED: &str = r#"{"supports":["title","editor","revisions"]}"#;

fn traits(json: &str) -> Traits {
    PostType::registered("ext_item", &args(json))
        .unwrap()
        .traits
}

#[test]
fn types_read_as_register_post_type_sets_them() {
    let plain = PostType::registered("ext_item", &args("{}")).unwrap();
    let none = Traits {
        hierarchical: false,
        empty_refused: false,
        comments: false,
        trackbacks: false,
        revisions: false,
        core_terms: (false, false),
    };
    assert_eq!(plain.traits, none);
    assert_eq!(plain.link.query_var.as_deref(), Some("ext_item"));
    assert!(plain.link.rewrite.is_some());
    assert_eq!(traits(r#"{"supports":false,"hierarchical":0}"#), none);
    let all = r#"{"supports":["title","editor","excerpt","comments","revisions"],"hierarchical":"1","query_var":false,"rewrite":false,"taxonomies":["category"]}"#;
    let full = PostType::registered("ext_item", &args(all)).unwrap();
    let expected = Traits {
        hierarchical: true,
        empty_refused: true,
        comments: true,
        trackbacks: false,
        revisions: true,
        core_terms: (true, false),
    };
    assert_eq!(full.traits, expected);
    assert!(full.link.query_var.is_none() && full.link.rewrite.is_none());
    let keyed = traits(r#"{"supports":{"editor":{"a":1},"x":"title","y":"trackbacks"}}"#);
    assert_eq!((keyed.empty_refused, keyed.trackbacks), (false, true));
    for (named, taxonomies) in [
        ("post_tag", &[Taxonomy::PostTag][..]),
        (
            r#"category","post_tag"#,
            &[Taxonomy::Category, Taxonomy::PostTag],
        ),
        ("ext_kind", &[]),
    ] {
        let read = traits(&format!(r#"{{"taxonomies":["{named}"]}}"#));
        assert_eq!(Kind::Registered(read).taxonomies(), taxonomies);
    }
    let true_var = PostType::registered("ext_item", &args(r#"{"query_var":true}"#)).unwrap();
    assert_eq!(true_var.link.query_var.as_deref(), Some("ext_item"));
    for unported in [r#"{"supports":"title"}"#, r#"{"query_var":"x"}"#] {
        let refused = PostType::registered("ext_item", &args(unported));
        assert!(matches!(refused, Err(Error::Unported(_))), "{unported}");
    }
    let held = plain.with_statuses(vec!["ext_hold".into()]);
    assert!(held.serves("ext_hold"));
    // `private` as `wp_insert_post()` takes it of any type; an auto-draft
    // and a status nobody registered are not served.
    assert!(held.serves("private"));
    assert!(!held.serves("auto-draft") && !held.serves("ext_other"));
    assert!(held.with_core_statuses().serves("auto-draft"));
}

/// Runs `f` on the fixture as the administrator, rolled back.
async fn rolled_back<T>(f: impl AsyncFnOnce(&mut Write<'_>, &Context) -> Result<T>) -> Result<T> {
    let writer: Writer = writer().await;
    let mut conn = connection().await;
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    f(&mut write, &admin()).await
}

fn item(status: &str, title: &[u8]) -> PostArgs {
    PostArgs {
        post_type: "ext_item".into(),
        status: status.into(),
        title: title.to_vec(),
        ..PostArgs::default()
    }
}

/// The row as `$data`, slashed, and the filter's answer taken back
/// unslashed only where it reads back as a row of the same type.
#[tokio::test]
async fn the_filter_takes_a_row_of_the_same_type_only() {
    let _one = ONE_AT_A_TIME.lock().await;
    let post_type = PostType::registered("ext_item", &args("{}")).unwrap();
    let prepared = rolled_back(async |w, ctx| {
        wp_insert_post_data(w, ctx, item("draft", b"It's"), &post_type).await
    });
    let mut prepared = prepared.await.unwrap();
    let data = prepared.data();
    let entries = data.as_array().unwrap();
    let keys: Vec<Vec<u8>> = entries.iter().map(|(key, _)| key.to_php_string()).collect();
    assert_eq!(keys, DATA.map(|key| key.as_bytes().to_vec()));
    assert_eq!(
        lookup(entries, "post_title"),
        Some(&Value::String(b"It\\'s".to_vec()))
    );
    assert_eq!(lookup(entries, "post_author"), Some(&Value::Int(1)));
    assert_eq!(lookup(entries, "post_parent"), Some(&Value::Int(0)));
    assert_eq!(lookup(entries, "menu_order"), Some(&Value::Int(0)));
    let with = |key: &str, value: Value| {
        let mut entries = entries.to_vec();
        let at = entries
            .iter()
            .position(|(k, _)| k.to_php_string() == key.as_bytes());
        entries[at.unwrap()].1 = value;
        Value::Array(entries)
    };
    let seen = |f: &PostFields| {
        (
            f.post_type.clone(),
            f.author,
            f.title.clone(),
            f.date.clone(),
        )
    };
    let kept = seen(&prepared.fields);
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    for refused in [
        with("post_type", text("page")),
        with("post_author", text("1")),
        with("post_author", Value::Int(-1)),
        with("post_title", Value::Int(1)),
        with("guid", Value::Null),
        with("post_date", Value::String(vec![0xff])),
        Value::Array(entries[1..].to_vec()),
        Value::Array([entries, &[(Key::String(b"ID".to_vec()), Value::Int(9))]].concat()),
        text("a row"),
    ] {
        prepared.filtered(&refused);
        assert_eq!(seen(&prepared.fields), kept);
    }
    prepared.filtered(&with("post_excerpt", text("A \\\"quote\\\"")));
    assert_eq!(prepared.fields.excerpt, b"A \"quote\"");
    assert_eq!(prepared.fields.title, b"It's");
    assert_eq!(prepared.fields.menu_order, 0);
    // A negative menu order and content not UTF-8 are taken, as the columns take them.
    let mut odd = with("menu_order", Value::Int(-1));
    if let Value::Array(entries) = &mut odd {
        entries[3].1 = Value::String(vec![0xff]);
    }
    prepared.filtered(&odd);
    assert_eq!(
        (prepared.fields.menu_order, prepared.fields.content),
        (-1, vec![0xff])
    );
}

/// GUIDs, comment and ping statuses, empty posts and slugs follow the type's
/// arguments.
#[tokio::test]
async fn registered_posts_are_written_as_their_type_says() {
    let _one = ONE_AT_A_TIME.lock().await;
    let comments = PostType::registered("ext_item", &args(r#"{"supports":["comments"]}"#));
    let comments = comments.unwrap();
    let trackbacks = PostType::registered("ext_item", &args(r#"{"supports":["trackbacks"]}"#));
    let trackbacks = trackbacks.unwrap();
    let insert = async |w: &mut Write<'_>, ctx: &Context, args, post_type: &PostType| {
        let prepared = wp_insert_post_data(w, ctx, args, post_type).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await
    };
    let rows = rolled_back(async |w, ctx| {
        let meta = [("_ext".to_string(), Value::String(b"a\\'b".to_vec()))];
        let prepared = wp_insert_post_data(w, ctx, item("publish", b"A form"), &comments).await?;
        let (first, row) = wp_insert_registered_post(w, ctx, prepared, &meta).await?;
        let kept = crate::options::get_metadata(w, crate::options::Meta::Post, first, "_ext");
        let kept = kept.await?;
        let (_, draft) = insert(w, ctx, item("draft", b""), &trackbacks).await?;
        Ok((first, row, kept, draft))
    });
    let (first, row, kept, draft) = rows.await.unwrap();
    assert_eq!(row.guid, b"http://127.0.0.1:8081/?ext_item=a-form");
    assert_eq!(
        (row.comment_status.as_str(), row.ping_status.as_str()),
        ("open", "closed")
    );
    assert_eq!(kept, [Value::String(b"a'b".to_vec())]);
    let plain = format!("http://127.0.0.1:8081/?post_type=ext_item&p={}", first + 1);
    assert_eq!(draft.guid, plain.as_bytes());
    assert_eq!(
        (draft.comment_status.as_str(), draft.ping_status.as_str()),
        ("closed", "open")
    );
    let full = r#"{"supports":["editor","title","excerpt"],"hierarchical":true}"#;
    let full = PostType::registered("ext_item", &args(full)).unwrap();
    let empty = rolled_back(async |w, ctx| insert(w, ctx, item("draft", b""), &full).await);
    assert!(matches!(empty.await, Err(Error::Refused("empty_content"))));
    let held = rolled_back(async |w, ctx| insert(w, ctx, item("ext_gone", b"A"), &full).await);
    assert!(matches!(held.await, Err(Error::Unported(_))));
    let parented = rolled_back(async |w, ctx| {
        let args = PostArgs {
            parent: 1,
            ..item("publish", b"A")
        };
        insert(w, ctx, args, &full).await
    });
    assert_eq!(
        parented.await.unwrap().1.guid,
        b"http://127.0.0.1:8081/?ext_item=hello-world/a"
    );
    // Not hierarchical, a parent leaves the link as it is.
    let flat = rolled_back(async |w, ctx| {
        let args = PostArgs {
            parent: 1,
            ..item("publish", b"A")
        };
        insert(w, ctx, args, &comments).await
    });
    assert_eq!(
        flat.await.unwrap().1.guid,
        b"http://127.0.0.1:8081/?ext_item=a"
    );
    let top = rolled_back(async |w, ctx| insert(w, ctx, item("publish", b"A"), &full).await);
    assert_eq!(
        top.await.unwrap().1.guid,
        b"http://127.0.0.1:8081/?ext_item=a"
    );
    let hidden = PostType::registered("ext_item", &args(r#"{"query_var":false}"#)).unwrap();
    let plain = rolled_back(async |w, ctx| insert(w, ctx, item("publish", b"A"), &hidden).await);
    let plain = plain.await.unwrap();
    let link = format!("http://127.0.0.1:8081/?post_type=ext_item&p={}", plain.0);
    assert_eq!(plain.1.guid, link.as_bytes());
    // A hierarchical type's names are unique among siblings only.
    let names = async |post_type: &PostType| {
        rolled_back(async |w, ctx| {
            let mut names = Vec::new();
            for parent in [0, 1] {
                let args = PostArgs {
                    parent,
                    date: "2099-01-01 00:00:00".into(),
                    ..item("future", b"A")
                };
                names.push(insert(w, ctx, args, post_type).await?.1.name);
            }
            Ok(names)
        })
        .await
        .unwrap()
    };
    assert_eq!(names(&full).await, [b"a".to_vec(), b"a".to_vec()]);
    assert_eq!(names(&comments).await, [b"a".to_vec(), b"a-2".to_vec()]);
}

/// Pretty permalinks give a published post of a type with rewrites a link of
/// its slug, and a private one where the user acting may read it; a draft, or a
/// type without rewrites, keeps its plain one.
#[tokio::test]
async fn pretty_links_follow_the_type_s_rewrite() {
    let _one = ONE_AT_A_TIME.lock().await;
    let rewritten = PostType::registered("ext_item", &args("{}")).unwrap();
    let plain = PostType::registered("ext_item", &args(r#"{"rewrite":false}"#)).unwrap();
    let pretty = async |w: &mut Write<'_>, ctx: &Context, status, post_type: &PostType| {
        let structure = Value::String(b"/%postname%/".to_vec());
        crate::options::update_option(w, "permalink_structure", &structure, None).await?;
        let prepared = wp_insert_post_data(w, ctx, item(status, b"A"), post_type).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await
    };
    let shown = rolled_back(async |w, ctx| {
        let (id, row) = pretty(w, ctx, "publish", &rewritten).await?;
        let types = vec![
            ("other".into(), args("{}")),
            ("ext_item".into(), args("{}")),
        ];
        let registered = hyscribe_testkit::hooks::registered(types, Vec::new());
        let link = crate::posts::permalink(w, ctx, id, &row);
        assert_eq!(
            hyscribe_model::hooks::within(Some(registered), link).await?,
            row.guid
        );
        let plain = format!("http://127.0.0.1:8081/?post_type=ext_item&p={id}");
        // Types registered that are none of the post's leave the plain link.
        let others =
            hyscribe_testkit::hooks::registered(vec![("other".into(), args("{}"))], Vec::new());
        let link = crate::posts::permalink(w, ctx, id, &row);
        assert_eq!(
            hyscribe_model::hooks::within(Some(others), link).await?,
            plain.as_bytes()
        );
        assert_eq!(
            crate::posts::permalink(w, ctx, id, &row).await?,
            plain.as_bytes()
        );
        Ok((id, row))
    });
    assert_eq!(
        shown.await.unwrap().1.guid,
        b"http://127.0.0.1:8081/ext_item/a/"
    );
    let private = PostType::registered("ext_item", &args(r#"{"map_meta_cap":true}"#))
        .unwrap()
        .with_core_statuses();
    for (user, link) in [
        (1, &b"http://127.0.0.1:8081/ext_item/a/"[..]),
        (0, b"http://127.0.0.1:8081/?post_type="),
    ] {
        let kept = rolled_back(async |w, ctx| {
            let ctx = Context {
                user,
                ..ctx.clone()
            };
            pretty(w, &ctx, "private", &private).await
        });
        assert!(kept.await.unwrap().1.guid.starts_with(link), "{user}");
    }
    let draft = rolled_back(async |w, ctx| pretty(w, ctx, "draft", &rewritten).await);
    assert!(
        draft
            .await
            .unwrap()
            .1
            .guid
            .starts_with(b"http://127.0.0.1:8081/?post_type=")
    );
    let kept = rolled_back(async |w, ctx| pretty(w, ctx, "publish", &plain).await);
    assert_eq!(
        kept.await.unwrap().1.guid,
        b"http://127.0.0.1:8081/?ext_item=a"
    );
}

/// A post or a page is changed as the type it is, and a post of another
/// type, or one that is not there, is not.
#[tokio::test]
async fn posts_and_pages_change_as_the_type_named() {
    let _one = ONE_AT_A_TIME.lock().await;
    let changed = rolled_back(async |w, ctx| {
        let change = |args: &mut PostArgs| args.content = b"B".to_vec();
        let prepared = wp_update_core_post_data(w, ctx, (1, "post"), &change).await?;
        let (id, row) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let revisions = w.revision_ids(1).await?.len();
        let mut answers = Vec::new();
        for removal in [
            Removal::Trash,
            Removal::Trash,
            Removal::Untrash,
            Removal::Untrash,
            Removal::Delete(false),
        ] {
            answers.push(wp_remove_core_post(w, ctx, (1, "post"), removal).await?);
        }
        // `wp_delete_post()` without force trashes a post first.
        let status = w.post(1).await?.map(|post| post.status);
        answers.push(wp_remove_core_post(w, ctx, (1, "post"), Removal::Delete(false)).await?);
        let gone = w.post(1).await?.is_none();
        Ok((id, row.content, revisions, answers, status, gone))
    });
    assert_eq!(
        changed.await.unwrap(),
        (
            1,
            b"B".to_vec(),
            1,
            vec![true, false, true, false, true, true],
            Some("trash".into()),
            true
        )
    );
    let update = async |of: (u64, &'static str)| {
        let ready = rolled_back(async |w, ctx| {
            wp_update_core_post_data(w, ctx, of, &|_| ())
                .await
                .map(drop)
        });
        ready.await
    };
    let trash = async |of: (u64, &'static str)| {
        rolled_back(async |w, ctx| wp_remove_core_post(w, ctx, of, Removal::Trash).await).await
    };
    update((2, "page")).await.unwrap();
    let missing = update((999_999, "post")).await;
    assert!(matches!(missing, Err(Error::Refused("invalid_post"))));
    assert!(!trash((999_999, "post")).await.unwrap());
    for of in [(1, "page"), (2, "post")] {
        for refused in [update(of).await, trash(of).await.map(drop)] {
            let other = matches!(refused, Err(Error::Refused("invalid_post_type")));
            assert!(other, "{of:?}");
        }
    }
    assert!(matches!(
        update((1, "ext_item")).await,
        Err(Error::Unported(_))
    ));
    assert!(matches!(
        trash((1, "ext_item")).await,
        Err(Error::Unported(_))
    ));
}

/// An extension's post is updated, trashed and deleted as its own type
/// only, with revisions where the type supports them, and its terms of the
/// type's taxonomies go with it.
#[tokio::test]
async fn registered_posts_change_as_their_own_type() {
    let _one = ONE_AT_A_TIME.lock().await;
    let revisioned = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    let plain = PostType::registered("ext_item", &args("{}")).unwrap();
    let edited = async |w: &mut Write<'_>, ctx: &Context, post_type: &PostType| {
        let prepared = wp_insert_post_data(w, ctx, item("publish", b"A"), post_type).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let change = |args: &mut PostArgs| args.content = b"B".to_vec();
        let prepared = wp_update_post_data(w, ctx, id, &change, post_type).await?;
        let (_, row) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let revisions = w.revision_ids(id).await?.len();
        let trashed = wp_remove_registered_post(w, ctx, id, Removal::Trash, post_type).await?;
        let again = wp_remove_registered_post(w, ctx, id, Removal::Trash, post_type).await?;
        let back = wp_remove_registered_post(w, ctx, id, Removal::Untrash, post_type).await?;
        let not_trashed = wp_remove_registered_post(w, ctx, id, Removal::Untrash, post_type);
        let answers = [trashed, again, back, not_trashed.await?];
        let status = w.post(id).await?.unwrap().status;
        let removal = Removal::Delete(false);
        let deleted = wp_remove_registered_post(w, ctx, id, removal, post_type).await?;
        let gone = w.post(id).await?.is_none();
        Ok((row.content, revisions, answers, status, deleted, gone))
    };
    let (content, revisions, answers, status, deleted, gone) =
        rolled_back(async |w, ctx| edited(w, ctx, &revisioned).await)
            .await
            .unwrap();
    assert_eq!((content, revisions), (b"B".to_vec(), 1));
    assert_eq!(answers, [true, false, true, false]);
    assert_eq!((status.as_str(), deleted, gone), ("draft", true, true));
    let unrevised = rolled_back(async |w, ctx| edited(w, ctx, &plain).await).await;
    assert_eq!(unrevised.unwrap().1, 0);
    let missing = rolled_back(async |w, ctx| {
        let change = |_: &mut PostArgs| ();
        let updated = wp_update_post_data(w, ctx, 999_999, &change, &plain)
            .await
            .map(drop);
        let removed = wp_remove_registered_post(w, ctx, 999_999, Removal::Trash, &plain).await?;
        Ok((updated, removed))
    });
    let (updated, removed) = missing.await.unwrap();
    assert!(matches!(updated, Err(Error::Refused("invalid_post"))));
    assert!(!removed);
    let other = rolled_back(async |w, ctx| {
        wp_remove_registered_post(w, ctx, 1, Removal::Trash, &plain).await
    });
    assert!(matches!(
        other.await,
        Err(Error::Refused("invalid_post_type"))
    ));
    // Post 1 has a category, as a post of a type with that taxonomy.
    let post = PostType::registered("post", &args("{}")).unwrap();
    let categorized = post.with_taxonomies(vec![taxonomy("post_tag"), taxonomy("category")]);
    let named = |name: &[u8]| categorized.taxonomy(name).map(|found| found.name.clone());
    assert_eq!(named(b"category").as_deref(), Some("category"));
    assert_eq!(named(b"post_tag").as_deref(), Some("post_tag"));
    assert_eq!(named(b"ext_gone"), None);
    let termed = rolled_back(async |w, ctx| {
        let before = w.object_terms(1, "category").await?.len();
        let deleted = wp_remove_registered_post(w, ctx, 1, Removal::Delete(true), &categorized);
        let deleted = deleted.await?;
        Ok((before, deleted, w.object_terms(1, "category").await?.len()))
    });
    assert_eq!(termed.await.unwrap(), (1, true, 0));
    // The trash is an update's only, and a status nobody registered is not
    // ported; `private` is stored as `wp_update_post()` stores it.
    let trashed = rolled_back(async |w, ctx| {
        let prepared = wp_insert_post_data(w, ctx, item("trash", b"A"), &plain).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await
    });
    assert!(matches!(trashed.await, Err(Error::Unported(_))));
    let changed = async |status: &'static str| {
        rolled_back(async |w, ctx| {
            let prepared = wp_insert_post_data(w, ctx, item("draft", b"A"), &plain).await?;
            let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            let change = |args: &mut PostArgs| args.status = status.into();
            let prepared = wp_update_post_data(w, ctx, id, &change, &plain).await?;
            wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            Ok(w.post(id).await?.unwrap().status)
        })
        .await
    };
    assert_eq!(changed("private").await.unwrap(), "private");
    assert!(matches!(
        changed("ext_other").await,
        Err(Error::Unported(_))
    ));
}

/// With `EMPTY_TRASH_DAYS` at 0 the trash deletes an extension's post.
#[tokio::test]
async fn registered_posts_are_deleted_without_a_trash() {
    let _one = ONE_AT_A_TIME.lock().await;
    let plain = PostType::registered("ext_item", &args("{}")).unwrap();
    let gone = rolled_back(async |w, ctx| {
        let mut ctx = ctx.clone();
        ctx.constants.empty_trash_days = 0;
        let prepared = wp_insert_post_data(w, &ctx, item("draft", b"A"), &plain).await?;
        let (id, _) = wp_insert_registered_post(w, &ctx, prepared, &[]).await?;
        let trashed = wp_remove_registered_post(w, &ctx, id, Removal::Trash, &plain).await?;
        Ok((trashed, w.post(id).await?.is_none()))
    });
    assert_eq!(gone.await.unwrap(), (true, true));
}

/// `tax_input` of an extension's flat taxonomies, as a text of names and as
/// a list with a name, gives the new post those terms, each made where new.
#[tokio::test]
async fn registered_terms_come_from_texts_and_lists() {
    let _one = ONE_AT_A_TIME.lock().await;
    let post_type = PostType::registered("ext_item", &args("{}")).unwrap();
    let flat = |name: &str| crate::terms::Registered {
        name: name.into(),
        hierarchical: false,
        object_types: vec!["ext_item".into()],
        default_term: false,
        counter: None,
    };
    // An ID of no term of the taxonomy is skipped, as PHP skips it.
    let green = Value::Array(vec![
        (Key::Int(0), Value::String(b"Green".to_vec())),
        (Key::Int(1), Value::String(b"Teal".to_vec())),
        (Key::Int(2), Value::Int(1)),
    ]);
    let counted = rolled_back(async |w, ctx| {
        let mut given = item("publish", b"A");
        given.registered_terms = vec![
            (flat("ext_kind"), Value::String(b"Red, Blue".to_vec())),
            (flat("ext_tag"), green),
        ];
        let prepared = wp_insert_post_data(w, ctx, given, &post_type).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let kinds = w.object_terms(id, "ext_kind").await?.len();
        Ok((kinds, w.object_terms(id, "ext_tag").await?.len()))
    })
    .await;
    assert_eq!(counted.unwrap(), (2, 2));
}

/// Records the count callbacks it is asked to run.
#[derive(Default)]
struct Counts(std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Counts {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn term_count(&self, taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push(format!("{taxonomy} {callback} {}", tt_ids.len()));
        true
    }
}

/// A published insert counts the terms it set a second time as its status
/// moves to publish, each taxonomy of the type by its own callback in the
/// order registered, and one with no terms counts nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_publish_counts_the_terms_of_each_taxonomy_of_the_type() {
    let _one = ONE_AT_A_TIME.lock().await;
    let seen = std::sync::Arc::new(Counts::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    let kind = |name: &str, counter: Option<&str>| Registered {
        name: name.into(),
        hierarchical: false,
        object_types: vec!["ext_item".into()],
        counter: counter.map(Into::into),
        default_term: false,
    };
    let (first, second, empty) = (
        kind("ext_first", Some("count_first")),
        kind("ext_second", Some("count_second")),
        kind("ext_empty", Some("count_empty")),
    );
    let post_type = PostType::registered("ext_item", &args("{}")).unwrap();
    let post_type = post_type.with_taxonomies(vec![first.clone(), second.clone(), empty]);
    hyscribe_model::hooks::within(Some(dispatch), async {
        rolled_back(async |w, ctx| {
            let mut given = item("publish", b"Counted");
            let red = Value::String(b"Red".to_vec());
            given.registered_terms = vec![(first, red.clone()), (second, red)];
            let prepared = wp_insert_post_data(w, ctx, given, &post_type).await?;
            wp_insert_registered_post(w, ctx, prepared, &[]).await
        })
        .await
        .unwrap();
    })
    .await;
    let told = seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(
        told,
        [
            "ext_first count_first 1",
            "ext_second count_second 1",
            "ext_first count_first 1",
            "ext_second count_second 1",
        ]
    );
}

/// Retitles each row it is handed and keeps what came with it.
#[derive(Default)]
struct Retitles(std::sync::Mutex<Vec<(Value, Vec<Value>)>>);

impl hyscribe_model::hooks::Dispatch for Retitles {
    fn attached(&self, hook: &str) -> bool {
        hook == INSERT_DATA
    }

    fn filter(&self, _: &str, value: Value, given: &[Value]) -> Value {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push((value.clone(), given.to_vec()));
        let Value::Array(mut row) = value else {
            return value;
        };
        for (key, value) in &mut row {
            if *key == Key::String("post_title".into()) {
                *value = Value::String(b"It\\'s changed".to_vec());
            }
        }
        Value::Array(row)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `wp_insert_post_data` is handed the rows of posts and pages, slashed, with
/// `$postarr` before and after `sanitize_post()`, on inserts and updates; a
/// menu item's and an attachment's row reach no callback.
#[tokio::test(flavor = "multi_thread")]
async fn the_filter_runs_for_posts_and_pages_and_no_other_core_type() {
    let _one = ONE_AT_A_TIME.lock().await;
    let seen = std::sync::Arc::new(Retitles::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    let titles = hyscribe_model::hooks::within(Some(dispatch), async {
        rolled_back(async |w, ctx| {
            let of = |post_type: &str| PostArgs {
                post_type: post_type.into(),
                category: (post_type == "post").then(|| vec![1]),
                page_template: match post_type {
                    "page" => b"default".to_vec(),
                    _ => Vec::new(),
                },
                name: Some(b"kept-name".to_vec()),
                ..item("draft", b"It's <b onclick=\"x()\">here</b>")
            };
            let mut titles = Vec::new();
            for post_type in ["post", "page", "nav_menu_item"] {
                let id = crate::posts::wp_insert_post(w, ctx, of(post_type)).await?;
                titles.push(w.post(id).await?.unwrap().title);
            }
            let id = crate::posts::wp_insert_post(w, ctx, of("post")).await?;
            let change = |args: &mut PostArgs| args.content = b"B".to_vec();
            crate::posts::wp_update_post(w, ctx, id, &change).await?;
            Ok(titles)
        })
        .await
        .unwrap()
    })
    .await;
    assert_eq!(titles[..2], [b"It's changed", b"It's changed"]);
    assert_ne!(titles[2], b"It's changed");
    let seen = seen.0.lock().unwrap_or_else(|e| e.into_inner());
    let types = seen.iter().map(|(row, given)| {
        let update = given[2] == Value::Bool(true);
        (row.get_str("post_type").unwrap().to_php_string(), update)
    });
    let expected = [
        ("post", false),
        ("page", false),
        ("post", false),
        ("post", true),
    ];
    let expected = expected.map(|(kind, update)| (kind.as_bytes().to_vec(), update));
    assert_eq!(types.collect::<Vec<_>>(), expected);
    let text = |value: &Value, key: &str| value.get_str(key).map(Value::to_php_string);
    let (row, given) = &seen[0];
    assert!(text(row, "post_title").unwrap().starts_with(b"It\\'s"));
    assert!(
        text(&given[0], "post_title")
            .unwrap()
            .starts_with(b"It\\'s")
    );
    assert_eq!(text(&given[0], "ID").unwrap(), b"0");
    assert_eq!(text(&given[0], "post_name").unwrap(), b"kept-name");
    assert_eq!(text(&given[0], "page_template"), None);
    let category = given[0].get_str("post_category").unwrap();
    assert_eq!(category.get_str("0"), Some(&Value::Int(1)));
    assert_eq!(text(&seen[1].1[0], "page_template").unwrap(), b"default");
    assert_eq!(seen[1].1[0].get_str("post_category"), None);
    // An update names the post it writes.
    assert_ne!(text(&seen[3].1[0], "ID").unwrap(), b"0");
}

/// Updating, autosaving or trashing a post of an extension's type with
/// core's categories keeps the categories already set on it.
#[tokio::test]
async fn a_categorised_registered_post_keeps_its_categories() {
    use crate::posts::{Revisioned, wp_create_post_autosave, wp_update_post_quietly};
    use crate::terms::{Taxonomy, TermRef, wp_set_object_terms};
    async fn cats(w: &mut Write<'_>, id: u64) -> Result<Vec<u64>> {
        let terms = w.object_terms(id, "category").await?;
        Ok(terms.into_iter().map(|(term, _)| term).collect())
    }
    let _one = ONE_AT_A_TIME.lock().await;
    let categorised =
        PostType::registered("ext_closed", &args(r#"{"taxonomies":["category"]}"#)).unwrap();
    let kept = rolled_back(async |w, ctx| {
        let mut draft = item("draft", b"Filed");
        draft.post_type = "ext_closed".into();
        let prepared = wp_insert_post_data(w, ctx, draft, &categorised).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        wp_set_object_terms(w, id, &[TermRef::Id(1)], Taxonomy::Category, false).await?;
        let rename = |args: &mut PostArgs| args.title = b"Renamed".to_vec();
        let prepared = wp_update_post_data(w, ctx, id, &rename, &categorised).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let after_update = cats(w, id).await?;
        wp_update_post_quietly(w, ctx, id, &rename, Some(&categorised)).await?;
        let after_quiet = cats(w, id).await?;
        let revisioned = Revisioned {
            title: Some(b"Autosaved".to_vec()),
            content: None,
            excerpt: None,
        };
        wp_create_post_autosave(w, ctx, id, &revisioned, &rename, Some(&categorised)).await?;
        let after_autosave = cats(w, id).await?;
        wp_remove_registered_post(w, ctx, id, Removal::Trash, &categorised).await?;
        let after_trash = cats(w, id).await?;
        Ok([after_update, after_quiet, after_autosave, after_trash])
    })
    .await
    .unwrap();
    assert_eq!(kept, [vec![1], vec![1], vec![1], vec![1]]);
}

/// An extension's hierarchical type has its link made from its parents' paths,
/// and a new post of it is an auto-draft; every database call of both can
/// fail.
#[tokio::test]
async fn database_errors_end_a_hierarchical_link_and_a_new_post() {
    let hierarchical = r#"{"hierarchical":true,"supports":["title","editor"]}"#;
    let post_type = PostType::registered("ext_item", &args(hierarchical)).unwrap();
    let post_type = post_type.with_core_statuses();
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let ctx = admin();
            let mut child = item("publish", b"A");
            child.parent = 2;
            let prepared = wp_insert_post_data(w, &ctx, child, &post_type).await?;
            wp_insert_registered_post(w, &ctx, prepared, &[]).await?;
            let edited = crate::posts::Edited::NewOf(&post_type);
            crate::posts::block_editor_view(w, &ctx, edited, None).await?;
            Ok(())
        },
    )
    .await;
}

/// The block editor on a new post of an extension's type writes that type's
/// auto-draft and hands back its ID.
#[tokio::test]
async fn a_new_post_of_the_type_is_its_auto_draft() {
    let _one = ONE_AT_A_TIME.lock().await;
    let post_type = PostType::registered("ext_item", &args("{}")).unwrap();
    let post_type = post_type.with_core_statuses();
    let made = rolled_back(async |w, ctx| {
        let edited = crate::posts::Edited::NewOf(&post_type);
        let (id, _) = crate::posts::block_editor_view(w, ctx, edited, None).await?;
        let post = w.post(id).await?;
        Ok(post.map(|post| (post.post_type, post.status)))
    });
    let expected = ("ext_item".to_string(), "auto-draft".to_string());
    assert_eq!(made.await.unwrap(), Some(expected));
}

/// `post-new.php` of an extension's type edits a new auto-draft of it, as
/// `get_default_post_to_edit()` inserts it.
#[tokio::test]
async fn a_new_post_of_an_extension_s_type_is_an_auto_draft() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    let kind = kind.with_core_statuses();
    let post = rolled_back(async |w, ctx| {
        let edited = crate::posts::Edited::NewOf(&kind);
        let (id, _) = crate::posts::block_editor_view(w, ctx, edited, None).await?;
        Ok(w.post(id).await?)
    });
    let post = post.await.unwrap().unwrap();
    assert_eq!(
        (&*post.post_type, &*post.status, &*post.title),
        ("ext_item", "auto-draft", &b"Auto Draft"[..])
    );
}

/// An autosave of a post in place is stored, and makes no revision.
#[tokio::test]
async fn an_autosaved_registered_post_makes_no_revision() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind =
        PostType::registered("ext_kept", &args(r#"{"supports":["title","revisions"]}"#)).unwrap();
    let (autosaved, updated) = rolled_back(async |w, ctx| {
        let mut draft = item("draft", b"First");
        draft.post_type = "ext_kept".into();
        let prepared = wp_insert_post_data(w, ctx, draft, &kind).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let title = |title: &'static [u8]| move |args: &mut PostArgs| args.title = title.to_vec();
        let prepared = wp_update_post_data(w, ctx, id, &title(b"Second"), &kind).await?;
        wp_autosave_registered_post(w, ctx, prepared).await?;
        let stored = w.post(id).await?.unwrap().title;
        let autosaved = (stored, w.revision_ids(id).await?.len());
        let prepared = wp_update_post_data(w, ctx, id, &title(b"Third"), &kind).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        Ok((autosaved, w.revision_ids(id).await?.len()))
    })
    .await
    .unwrap();
    assert_eq!(autosaved, (b"Second".to_vec(), 0));
    assert_eq!(updated, 1);
}

/// A revision restored to a post of an extension's type runs
/// `wp_insert_post_data` as its saves do.
#[tokio::test(flavor = "multi_thread")]
async fn a_restored_revision_of_the_type_runs_the_filter() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    let seen = std::sync::Arc::new(Retitles::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    let title = rolled_back(async |w, ctx| {
        let prepared = wp_insert_post_data(w, ctx, item("publish", b"First"), &kind).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let rename = |args: &mut PostArgs| args.title = b"Second".to_vec();
        let prepared = wp_update_post_data(w, ctx, id, &rename, &kind).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let revision = w.revision_ids(id).await?[0];
        let restored = hyscribe_model::hooks::within(
            Some(dispatch),
            crate::posts::wp_restore_post_revision(w, ctx, revision, Some(&kind)),
        );
        assert_eq!(restored.await?, id);
        Ok(w.post(id).await?.unwrap().title)
    });
    assert_eq!(title.await.unwrap(), b"It's changed");
    let seen = seen.0.lock().unwrap_or_else(|e| e.into_inner());
    let titles = seen.iter().map(|(row, _)| row.get_str("post_title"));
    assert_eq!(
        titles.collect::<Vec<_>>(),
        [Some(&Value::String(b"Second".to_vec()))]
    );
}

/// Keeps as many revisions as it says.
struct Keeps(i64);

impl hyscribe_model::hooks::Dispatch for Keeps {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_ext_item_revisions_to_keep"
    }

    fn filter(&self, _: &str, _: Value, given: &[Value]) -> Value {
        assert!(matches!(given, [Value::Object { .. }]), "{given:?}");
        Value::Int(self.0)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `wp_revisions_to_keep()` of a save: none are made, or the oldest beyond
/// it are deleted, never an autosave.
#[tokio::test(flavor = "multi_thread")]
async fn a_type_keeps_the_revisions_its_filter_says() {
    use crate::posts::{Revisioned, wp_create_post_autosave};
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    for (keep, left) in [(-1, 4), (0, 0), (1, 1), (2, 2), (9, 4)] {
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Keeps(keep));
        let saves = rolled_back(async |w, ctx| {
            let prepared = wp_insert_post_data(w, ctx, item("publish", b"0"), &kind).await?;
            let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            let mut names = Vec::new();
            for title in [b"1", b"2", b"3", b"4"] {
                let rename = |args: &mut PostArgs| args.title = title.to_vec();
                let prepared = wp_update_post_data(w, ctx, id, &rename, &kind).await?;
                wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            }
            let made = w.revision_ids(id).await?;
            for made in &made {
                names.push(w.post(*made).await?.unwrap().title);
            }
            if keep == 1 {
                // The autosave counts and stays, as in PHP.
                let given = Revisioned {
                    title: Some(b"Autosaved".to_vec()),
                    content: None,
                    excerpt: None,
                };
                let same = |_: &mut PostArgs| {};
                let ctx = &Context {
                    user: 2,
                    ..ctx.clone()
                };
                wp_create_post_autosave(w, ctx, id, &given, &same, Some(&kind)).await?;
                let rename = |args: &mut PostArgs| args.title = b"5".to_vec();
                let prepared = wp_update_post_data(w, ctx, id, &rename, &kind).await?;
                wp_insert_registered_post(w, ctx, prepared, &[]).await?;
                let mut kept = Vec::new();
                for made in w.revision_ids(id).await? {
                    kept.push(w.post(made).await?.unwrap().title);
                }
                assert!(kept.contains(&b"Autosaved".to_vec()), "{kept:?}");
                assert!(!kept.contains(&b"4".to_vec()), "{kept:?}");
            }
            Ok(names)
        });
        let titles = hyscribe_model::hooks::within(Some(dispatch), saves).await;
        let titles = titles.unwrap();
        let newest = ["4", "3", "2", "1"].map(|title| title.as_bytes().to_vec());
        assert_eq!(titles, newest[..left], "{keep}");
    }
}

/// Restores trashed posts with the status it holds, keeps one revision and
/// follows each save.
struct Follows(&'static str);

impl hyscribe_model::hooks::Dispatch for Follows {
    fn attached(&self, hook: &str) -> bool {
        [
            "wp_untrash_post_status",
            "wp_ext_item_revisions_to_keep",
            "wp_after_insert_post",
        ]
        .contains(&hook)
    }

    fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
        match hook {
            "wp_untrash_post_status" => Value::String(self.0.into()),
            _ => Value::Int(1),
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

fn follows(status: &'static str) -> Option<std::sync::Arc<dyn hyscribe_model::hooks::Dispatch>> {
    Some(std::sync::Arc::new(Follows(status)))
}

#[tokio::test(flavor = "multi_thread")]
async fn pre_trash_can_keep_a_registered_post() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args("{}")).unwrap();
    let kept = rolled_back(async |w, ctx| {
        let data = wp_insert_post_data(w, ctx, item("publish", b"A"), &kind).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, data, &[]).await?;
        let answers = [("pre_trash_post", Value::Bool(false))];
        let hooks = hyscribe_testkit::hooks::Recorder::new(&answers, &[]);
        let trash = wp_remove_registered_post(w, ctx, id, Removal::Trash, &kind);
        assert!(!hyscribe_model::hooks::within(Some(hooks), trash).await?);
        Ok(w.post(id).await?.unwrap().status)
    });
    assert_eq!(kept.await.unwrap(), "publish");
}

/// A trashed post of the type goes back to the status a filter answers
/// where the type has it, else to a draft.
#[tokio::test(flavor = "multi_thread")]
async fn a_restored_post_takes_a_status_its_type_has() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args("{}")).unwrap();
    for (answered, expected) in [("pending", "pending"), ("ext_none", "draft")] {
        let restored = rolled_back(async |w, ctx| {
            let prepared = wp_insert_post_data(w, ctx, item("publish", b"A"), &kind).await?;
            let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
            for removal in [Removal::Trash, Removal::Untrash] {
                assert!(wp_remove_registered_post(w, ctx, id, removal, &kind).await?);
            }
            Ok(w.post(id).await?.unwrap().status)
        });
        let restored = hyscribe_model::hooks::within(follows(answered), restored).await;
        assert_eq!(restored.unwrap(), expected, "{answered}");
    }
}

/// A quiet update of a post that is not there is refused.
#[tokio::test]
async fn a_quiet_update_needs_its_post() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args("{}")).unwrap();
    let updated = rolled_back(async |w, ctx| {
        let missing = crate::tests::MISSING;
        Ok(crate::posts::wp_update_post_quietly(w, ctx, missing, &|_| {}, Some(&kind)).await)
    });
    let updated = updated.await.unwrap().map(drop);
    assert!(matches!(updated, Err(Error::Refused("invalid_post"))));
}

/// Every database call can fail of a save with a featured image an extension
/// follows, of the revisions it leaves over, and of one restored.
#[tokio::test(flavor = "multi_thread")]
async fn database_errors_end_followed_saves() {
    use crate::posts::{wp_after_insert_post, wp_restore_post_revision, wp_update_post_quietly};
    let kind = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let saves = async {
                let ctx = admin();
                let prepared = wp_insert_post_data(w, &ctx, item("publish", b"0"), &kind).await?;
                let (id, _) = wp_insert_registered_post(w, &ctx, prepared, &[]).await?;
                for (title, image) in [(b"1", 5), (b"2", 0)] {
                    let change = |args: &mut PostArgs| {
                        args.title = title.to_vec();
                        args.thumbnail = Some(image);
                    };
                    let updated = wp_update_post_quietly(w, &ctx, id, &change, Some(&kind)).await?;
                    // Its rows are read anew, as in a request of its own.
                    w.uncache_post(id);
                    let before = Some(&updated.1);
                    wp_after_insert_post(w, &ctx, (id, before), Some(&kind)).await?;
                }
                let revisions = w.revision_ids(id).await?;
                assert_eq!(revisions.len(), 1);
                let restored = wp_restore_post_revision(w, &ctx, revisions[0], Some(&kind)).await?;
                assert_eq!(restored, id);
                Ok(())
            };
            hyscribe_model::hooks::within(follows("draft"), saves).await
        },
    )
    .await;
}

/// `wp_publish_post()` of a post whose type nobody registers is refused.
#[tokio::test]
async fn a_post_of_an_unknown_type_is_not_published() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args("{}")).unwrap();
    let published = rolled_back(async |w, ctx| {
        let prepared = wp_insert_post_data(w, ctx, item("draft", b"A"), &kind).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let refused = crate::posts::wp_publish_post(w, ctx, id, None).await;
        Ok((refused, w.post(id).await?.unwrap().status))
    });
    let (refused, status) = published.await.unwrap();
    assert!(refused.is_err());
    assert_eq!(status, "draft");
}

/// A post just inserted has no revision, and a post that is not there none
/// to make.
#[tokio::test]
async fn only_an_update_makes_a_revision() {
    let _one = ONE_AT_A_TIME.lock().await;
    let kind = PostType::registered("ext_item", &args(REVISIONED)).unwrap();
    let (kept, missing) = rolled_back(async |w, ctx| {
        let prepared = wp_insert_post_data(w, ctx, item("publish", b"A"), &kind).await?;
        let (id, _) = wp_insert_registered_post(w, ctx, prepared, &[]).await?;
        let after = crate::posts::wp_after_insert_post;
        after(w, ctx, (id, None), Some(&kind)).await?;
        let kept = w.revision_ids(id).await?;
        let missing = after(w, ctx, (crate::tests::MISSING, None), Some(&kind)).await;
        Ok((kept, missing))
    })
    .await
    .unwrap();
    assert_eq!(kept, []);
    assert!(missing.is_err());
}
