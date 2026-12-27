// SPDX-License-Identifier: AGPL-3.0-or-later

//! The widgets' writes the goldens do not hold: an extension's class, a feed,
//! and what is not ported, which stores nothing.

use std::sync::Arc;

use hyscribe_db::{DbError, Writer};
use hyscribe_model::hooks::{Dispatch, within};

use hyscribe_phpser::{Key, Value};
use hyscribe_rest::{Outcome, WidgetSave, WidgetWrite};
use hyscribe_write::Error;
use tokio::runtime::Handle;

use super::super::widgets::{act, allowed, retrieved};
use super::writes::{fresh, fresh_with, saves, saves_conn, saves_site};
use crate::admin::saves::widgets::tests::Promo;
use crate::admin::saves::widgets::{Allowed, instance_of};

fn string(value: &str) -> Value {
    Value::String(value.into())
}

fn titled(title: &str) -> Value {
    Value::Array(vec![(Key::String(b"title".to_vec()), string(title))])
}

fn save(base: &str, number: Option<i64>, fields: Option<(Option<Key>, Value)>) -> WidgetWrite {
    WidgetWrite::Save(WidgetSave {
        base: base.into(),
        number,
        fields,
        sidebar: Some(b"sidebar-1".to_vec()),
    })
}

/// What the option `name` holds.
async fn stored(name: &str) -> Option<String> {
    let query = "SELECT option_value FROM wp_options WHERE option_name = ?";
    let query = sqlx::query_scalar::<_, String>(query).bind(name.to_string());
    query.fetch_optional(&mut saves_conn().await).await.unwrap()
}

async fn acted(
    writer: &Writer,
    widget: &WidgetWrite,
    feed: Option<Result<Vec<u8>, Vec<u8>>>,
) -> Result<Outcome, Error> {
    let allowed = Allowed {
        unfiltered_html: false,
        sizes: Vec::new(),
        feed,
    };
    act(writer.begin().await, widget, allowed).await
}

/// An extension's class is updated by its own `update()`: its first widget is
/// number 2, one it refuses is not made, and one it has no form for is not
/// saved.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_class_updates_its_widgets() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
    let writer = &writer.unwrap().unwrap();
    let new = || Some((None, titled("sent")));
    let unported = |answer: Result<Outcome, Error>, why: &str| {
        assert!(
            matches!(answer, Err(Error::Unported(said)) if said == why),
            "{why}"
        );
    };
    let promo = |answer: Option<Option<Value>>| -> Option<Arc<dyn Dispatch>> {
        Some(Arc::new(Promo(answer)))
    };
    let widget = save("promo", None, new());
    let answer = within(promo(None), acted(writer, &widget, None)).await;
    unported(answer, "a widget registered without its form");
    let refuses = promo(Some(Some(Value::Bool(false))));
    let answer = within(refuses.clone(), acted(writer, &widget, None)).await;
    unported(answer, "a new widget without an instance");
    let other = save("promo", None, Some((Some(Key::Int(9)), titled("sent"))));
    let keeps = promo(Some(Some(titled("kept"))));
    let answer = within(keeps.clone(), acted(writer, &other, None)).await;
    unported(answer, "a new widget under another's number");
    assert_eq!(stored("widget_promo").await, None);
    let made = within(keeps.clone(), acted(writer, &widget, None)).await;
    assert_eq!(made.unwrap(), Outcome::Written(2));
    let kept = "a:2:{i:2;a:1:{s:5:\"title\";s:4:\"kept\";}s:12:\"_multiwidget\";i:1;}";
    assert_eq!(stored("widget_promo").await.as_deref(), Some(kept));
    let sidebars = stored("sidebars_widgets").await.unwrap();
    assert!(
        sidebars.contains("i:2;s:7:\"block-4\";i:3;s:7:\"promo-2\";}"),
        "{sidebars}"
    );
    // A stored one its class refuses keeps what it had.
    let again = save("promo", Some(2), new());
    let answer = within(refuses, acted(writer, &again, None)).await;
    assert_eq!(answer.unwrap(), Outcome::Written(2));
    assert_eq!(stored("widget_promo").await.as_deref(), Some(kept));
    let encode = WidgetWrite::Encode {
        base: "promo".into(),
        new: titled("sent"),
        old: Value::Array(Vec::new()),
    };
    let made = within(keeps, acted(writer, &encode, None)).await;
    let made_of = vec![("promo".to_string(), titled("kept"))];
    assert_eq!(made.unwrap(), Outcome::Cached(made_of));
}

/// The feed of an RSS widget is fetched where its address is not the stored
/// one, by the number its form gives or its own.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_feed_is_fetched_before_the_write() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh_with(
        "DELETE FROM wp_options WHERE option_name = 'widget_rss';\n\
         INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
         ('widget_rss', 'a:2:{i:2;a:1:{s:3:\"url\";s:14:\"http://h.test/\";}s:12:\"_multiwidget\";i:1;}', 'auto')",
    )
    .await;
    let two = Key::Int(2);
    assert_eq!(instance_of(None, &two), None);
    assert_eq!(instance_of(Some(b"x".to_vec()), &two), None);
    let dir = tempfile::tempdir().unwrap();
    let site = saves_site(dir.path()).await;
    let url = |url: &str| Value::Array(vec![(Key::String(b"url".to_vec()), string(url))]);
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let fetches = |widget: &WidgetWrite| {
            let allowed = allowed(&site, false, widget, (0, &handle));
            allowed.feed.is_some()
        };
        let (known, other) = ("http://h.test/", "http://other.test/");
        let two = || Some(Key::Int(2));
        for (widget, expected) in [
            (save("rss", Some(2), Some((None, url(known)))), false),
            (save("rss", None, Some((two(), url(known)))), false),
            (save("rss", Some(2), Some((None, url(other)))), true),
            (save("rss", Some(3), Some((None, url(known)))), true),
            (save("rss", None, Some((None, url(known)))), true),
            (save("rss", Some(2), Some((None, titled("x")))), false),
            (save("rss", Some(2), None), false),
            (save("text", None, Some((None, url(other)))), false),
        ] {
            assert_eq!(fetches(&widget), expected, "{widget:?}");
        }
        for (base, new, expected) in [
            ("rss", known, false),
            ("rss", other, true),
            ("text", other, false),
        ] {
            let widget = WidgetWrite::Encode {
                base: base.into(),
                new: url(new),
                old: url(known),
            };
            assert_eq!(fetches(&widget), expected, "{widget:?}");
        }
    })
    .await
    .unwrap();
}

/// Each statement of a widget's writes can fail, and a transaction that does
/// not begin is its error.
#[tokio::test(flavor = "multi_thread")]
async fn each_statement_can_fail() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    fresh().await;
    let writer = Writer::open(&saves(), hyscribe_config::Mode::Primary).await;
    let writer = &writer.unwrap().unwrap();
    let content = Value::Array(vec![(Key::String(b"content".to_vec()), string("x"))]);
    let delete = |id: &str, force| WidgetWrite::Delete {
        id: id.into(),
        base: "block".into(),
        sidebar: b"sidebar-1".to_vec(),
        force,
    };
    let writes = [
        save("block", None, Some((None, content.clone()))),
        delete("block-2", true),
        delete("block-3", false),
        WidgetWrite::Sidebar {
            id: b"sidebar-1".to_vec(),
            widgets: vec![string("block-4")],
        },
        WidgetWrite::Encode {
            base: "promo".into(),
            new: content.clone(),
            old: Value::Array(Vec::new()),
        },
    ];
    let spent = |error: Error| match error {
        Error::Db(error) => error,
        other => panic!("{other:?}"),
    };
    let registered = [Key::String(b"sidebar-1".to_vec())];
    let theme = ("twentytwentyfive", "Twenty Twenty-Five");
    let promo: Arc<dyn Dispatch> = Arc::new(Promo(Some(Some(content))));
    within(Some(promo), async {
        for budget in 0.. {
            let mut write = writer.begin().await.unwrap();
            write.fail_after(budget);
            let Err(error) = retrieved(Ok(write), theme, &registered).await else {
                break;
            };
            let begun: Result<_, DbError> = Err(spent(error));
            assert!(retrieved(begun, theme, &registered).await.is_err());
        }
        for widget in &writes {
            for budget in 0.. {
                let mut write = writer.begin().await.unwrap();
                write.fail_after(budget);
                let allowed = || Allowed {
                    unfiltered_html: false,
                    sizes: Vec::new(),
                    feed: None,
                };
                let Err(error) = act(Ok(write), widget, allowed()).await else {
                    break;
                };
                assert!(act(Err(spent(error)), widget, allowed()).await.is_err());
            }
        }
    })
    .await;
}
