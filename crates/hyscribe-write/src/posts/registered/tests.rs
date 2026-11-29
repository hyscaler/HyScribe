// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's post types as their arguments describe them, and the
//! two steps of their posts' insert; the rows themselves are checked
//! against PHP's by the Plugins screen's activation (`admin-plugins-activate-posts`).

use hyscribe_db::Writer;
use hyscribe_phpser::json_decode;

use super::*;
use crate::tests::{ONE_AT_A_TIME, admin, connection, writer};

fn args(json: &str) -> Value {
    json_decode(json.as_bytes()).unwrap()
}

/// Every database call of both steps can fail, and ends the insert.
#[tokio::test]
async fn database_errors_end_every_step() {
    let post_type = PostType::registered("ext_item", &args("{}")).unwrap();
    crate::tests::fails_at_each_step(
        async |_| (),
        async |w, ()| {
            let ctx = admin();
            let prepared = wp_insert_post_data(w, &ctx, item("publish", b"A"), &post_type).await?;
            let meta = [("_ext".to_string(), Value::String(b"a".to_vec()))];
            wp_insert_registered_post(w, &ctx, prepared, &meta)
                .await
                .map(drop)
        },
    )
    .await;
}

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
    };
    assert_eq!(plain.traits, none);
    assert_eq!(plain.query_var.as_deref(), Some(&b"ext_item"[..]));
    assert!(plain.rewrite);
    assert_eq!(traits(r#"{"supports":false,"hierarchical":0}"#), none);
    let all = r#"{"supports":["title","editor","excerpt","comments"],"hierarchical":"1","query_var":false,"rewrite":false}"#;
    let full = PostType::registered("ext_item", &args(all)).unwrap();
    let expected = Traits {
        hierarchical: true,
        empty_refused: true,
        comments: true,
        trackbacks: false,
    };
    assert_eq!(full.traits, expected);
    assert_eq!((full.query_var, full.rewrite), (None, false));
    let keyed = traits(r#"{"supports":{"editor":{"a":1},"x":"title","y":"trackbacks"}}"#);
    assert_eq!((keyed.empty_refused, keyed.trackbacks), (false, true));
    let true_var = PostType::registered("ext_item", &args(r#"{"query_var":true}"#)).unwrap();
    assert_eq!(true_var.query_var.as_deref(), Some(&b"ext_item"[..]));
    for unported in [r#"{"supports":"title"}"#, r#"{"query_var":"x"}"#] {
        let refused = PostType::registered("ext_item", &args(unported));
        assert!(matches!(refused, Err(Error::Unported(_))), "{unported}");
    }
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

/// A published post's GUID has its query variable, a draft's its type and
/// ID; its comment and ping statuses follow its supports; an empty post is
/// refused only where it supports the editor, a title and an excerpt.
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
    let private = rolled_back(async |w, ctx| insert(w, ctx, item("private", b"A"), &full).await);
    assert!(matches!(private.await, Err(Error::Unported(_))));
    let parented = rolled_back(async |w, ctx| {
        let args = PostArgs {
            parent: 1,
            ..item("publish", b"A")
        };
        insert(w, ctx, args, &full).await
    });
    assert!(matches!(parented.await, Err(Error::Unported(_))));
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

/// Pretty permalinks give a published post of a type with rewrites a link
/// not ported; a draft, or a type without rewrites, keeps its plain one.
#[tokio::test]
async fn pretty_links_are_not_ported() {
    let _one = ONE_AT_A_TIME.lock().await;
    let rewritten = PostType::registered("ext_item", &args("{}")).unwrap();
    let plain = PostType::registered("ext_item", &args(r#"{"rewrite":false}"#)).unwrap();
    let pretty = async |w: &mut Write<'_>, ctx: &Context, status, post_type: &PostType| {
        let structure = Value::String(b"/%postname%/".to_vec());
        crate::options::update_option(w, "permalink_structure", &structure, None).await?;
        let prepared = wp_insert_post_data(w, ctx, item(status, b"A"), post_type).await?;
        wp_insert_registered_post(w, ctx, prepared, &[]).await
    };
    let refused = rolled_back(async |w, ctx| pretty(w, ctx, "publish", &rewritten).await);
    assert!(matches!(refused.await, Err(Error::Unported(_))));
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
