// SPDX-License-Identifier: AGPL-3.0-or-later

//! Where `wp_after_insert_post` fires among the save actions of the REST
//! API's saves, against `reference/save-hooks/rest-cases.php`'s golden.

use std::sync::{Arc, Mutex};

use hyscribe_config::Mode;
use hyscribe_db::Writer;
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::Value;
use hyscribe_rest::{Outcome, Upload};
use hyscribe_write::options::{Meta, update_metadata};
use hyscribe_write::posts::{PostArgs, wp_insert_attachment};
use sqlx::Connection as _;

use super::writes::{fresh, fresh_with, planned, saves, saves_conn, saves_site, styles_rows};
use crate::mail::tests::outbox;
use crate::uploads::attach::Actions;
use crate::uploads::{Sent, Who};

/// The actions the golden keeps, each with what it tells of it.
#[derive(Default)]
struct Saves(Mutex<Vec<String>>);

impl Dispatch for Saves {
    fn attached(&self, hook: &str) -> bool {
        [
            "added_post_meta",
            "updated_post_meta",
            "deleted_post_meta",
            "set_object_terms",
            "save_post",
            "wp_after_insert_post",
        ]
        .contains(&hook)
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        let text = |value: &Value| String::from_utf8(value.to_php_string()).unwrap();
        let field = |post: &Value, name: &str| {
            let Value::Object { properties, .. } = post else {
                return None;
            };
            let mut named = properties.iter();
            let found = named.find(|(key, _)| key.to_php_string() == name.as_bytes());
            found.map(|(_, value)| text(value))
        };
        let update = || match &args[2] {
            Value::Bool(update) => *update,
            other => panic!("{other:?}"),
        };
        let told = match hook {
            "set_object_terms" => text(&args[3]),
            "save_post" => format!("{} {}", field(&args[1], "post_type").unwrap(), update()),
            "wp_after_insert_post" => {
                let before = field(&args[3], "post_title");
                format!("{} {}", update(), before.as_deref().unwrap_or("null"))
            }
            _ => text(&args[2]),
        };
        self.0.lock().unwrap().push(format!("{hook}\t{told}"));
    }
}

/// A fresh database with the global styles post the site editor's first view
/// writes.
async fn styled() {
    let mut sql = styles_rows();
    sql.push(
        "UPDATE wp_posts SET post_title = 'Custom Styles', post_content = \
         '{\"version\":3,\"isGlobalStylesUserThemeJSON\":true}' WHERE ID = 4;",
    );
    fresh_with(&sql.join("\n")).await;
}

/// The REST API's saves fire `wp_after_insert_post` where PHP's do: after
/// the terms, the template and the meta, for an upload before its metadata,
/// and for an attachment changed after its alt text.
#[tokio::test(flavor = "multi_thread")]
async fn rest_saves_fire_their_after_hooks_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    styled().await;
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let writer = Writer::open(&saves(), Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let mut conn = saves_conn().await;
    let now = crate::now();
    let post = planned(
        &site,
        "POST",
        "/?rest_route=/wp/v2/posts",
        r#"{"title":"x"}"#,
    )
    .await;
    let ctx = crate::rest::writes::context(&site, &post.plan, now);
    let mut write = writer.begin_on(&mut conn).await.unwrap();
    let before = PostArgs {
        title: b"Before".to_vec(),
        mime_type: "image/jpeg".into(),
        ..PostArgs::default()
    };
    let media = wp_insert_attachment(&mut write, &ctx, before, "before.jpg").await;
    let media = media.unwrap();
    let metadata = br#"a:5:{s:5:"width";i:1200;s:6:"height";i:800;s:4:"file";s:10:"before.jpg";s:8:"filesize";i:100;s:5:"sizes";a:0:{}}"#;
    let metadata = hyscribe_phpser::unserialize(metadata).unwrap();
    let (key, any) = ("_wp_attachment_metadata", Value::Null);
    let kept = update_metadata(&mut write, Meta::Post, media, key, &metadata, &any).await;
    kept.unwrap();
    let media = format!("media/{media}");
    write.commit().await.unwrap();

    let all = r#""categories":[1],"format":"aside","meta":{"footnotes":"[]"}"#;
    let created = format!(r#"{{"title":"New","status":"publish",{all}}}"#);
    let changed = format!(r#"{{"title":"Changed",{all}}}"#);
    let saves = [
        ("post-create", "posts", &*created),
        ("post-create-title", "posts", r#"{"title":"New"}"#),
        (
            "page-create",
            "pages",
            r#"{"title":"New","template":"page-no-title"}"#,
        ),
        ("post-update", "posts/1", &changed),
        (
            "post-update-terms",
            "posts/1",
            r#"{"categories":[1],"format":"aside"}"#,
        ),
        (
            "page-update-template",
            "pages/2",
            r#"{"template":"page-no-title"}"#,
        ),
        ("media-create", "", "An alt"),
        ("media-create-plain", "", ""),
        (
            "media-update",
            &media,
            r#"{"title":"After","alt_text":"An alt"}"#,
        ),
        ("media-update-title", &media, r#"{"title":"After"}"#),
    ];
    let page = "templates/twentytwentyfive//page";
    let content = r#"{"content":"<!-- wp:post-title /-->"}"#;
    let linked = r#"{"title":"Before","url":"http://example.test/","status":"publish"}"#;
    let saves = saves.map(|(case, route, body)| (case, route.to_string(), body));
    let mut saves = saves.to_vec();
    saves.extend([
        (
            "template-create",
            "templates".into(),
            r#"{"slug":"ext-landing","title":"Landing","content":"<!-- wp:post-title /-->"}"#,
        ),
        ("template-customise", page.into(), content),
        ("template-update", page.into(), r#"{"title":"After"}"#),
        (
            "part-create",
            "template-parts".into(),
            r#"{"slug":"ext-part","title":"Part","area":"header","content":"<!-- wp:site-title /-->"}"#,
        ),
        (
            "menu-item-create",
            "menu-items".into(),
            r#"{"title":"Link","url":"http://example.test/","status":"publish"}"#,
        ),
        ("menu-item-update", "menu-items".into(), r#"{"title":"After"}"#),
        (
            "styles-update",
            "global-styles/4".into(),
            r#"{"title":"After"}"#,
        ),
    ]);
    let mut ours = Vec::new();
    for (case, mut route, body) in saves {
        // What the update changes, saved before it.
        let before = match case {
            "template-update" => Some((page, content)),
            "menu-item-update" => Some(("menu-items", linked)),
            _ => None,
        };
        if let Some((target, body)) = before {
            let target = format!("/?rest_route=/wp/v2/{target}");
            let pending = planned(&site, "POST", &target, body).await;
            let write = writer.begin_on(&mut conn).await;
            let acting = (&ctx, &[][..], &[][..]);
            let run = crate::rest::writes::act(write, &pending.plan, acting, outbox());
            assert!(matches!(run.await.unwrap(), Outcome::Written(_)), "{case}");
        }
        if case == "menu-item-update" {
            let item = "SELECT MAX(ID) FROM wp_posts WHERE post_type = 'nav_menu_item'";
            let item: (u64,) = sqlx::query_as(item).fetch_one(&mut conn).await.unwrap();
            route = format!("menu-items/{}", item.0);
        }
        let fired = Arc::new(Saves::default());
        let mut outer = conn.begin().await.unwrap();
        if route.is_empty() {
            let limits = hyscribe_config::ImageLimits::default();
            let uploads = crate::Uploads::new(dir.path().join("uploads"), 2 << 20, limits);
            let notes = &b"Plain notes.\n"[..];
            let sent = Sent::new(
                b"notes.txt".to_vec(),
                b"text/plain".to_vec(),
                notes.into(),
                2 << 20,
            );
            let upload = Upload {
                alt_text: (!body.is_empty()).then(|| body.into()),
                ..Upload::default()
            };
            let who = Who {
                unfiltered_html: false,
                unfiltered_upload: false,
            };
            let time = "2026-12-01 10:00:00";
            let prepared = uploads.rest_upload(&site, (sent, false), &upload, (time, who));
            let prepared = prepared.unwrap();
            let actions = Actions::On(&writer, &mut outer, None);
            let run = uploads.complete(&site, actions, &ctx, &prepared);
            within(Some(fired.clone()), run).await.unwrap();
        } else {
            let target = format!("/?rest_route=/wp/v2/{route}");
            let pending = planned(&site, "POST", &target, body).await;
            let ctx = crate::rest::writes::context(&site, &pending.plan, now);
            let write = writer.begin_on(&mut outer).await;
            let acting = (&ctx, &[][..], &[][..]);
            let run = crate::rest::writes::act(write, &pending.plan, acting, outbox());
            let outcome = within(Some(fired.clone()), run).await.unwrap();
            assert!(matches!(outcome, Outcome::Written(_)), "{case}");
        }
        outer.rollback().await.unwrap();
        let fired = fired.0.lock().unwrap();
        ours.extend(fired.iter().map(|line| format!("{case}\t{line}")));
    }
    let golden = include_str!("../../../tests/golden/rest-save-hooks.tsv");
    let php: Vec<&str> = golden
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    assert!(ours == php, "ours:\n{}", ours.join("\n"));
    fresh().await;
}
