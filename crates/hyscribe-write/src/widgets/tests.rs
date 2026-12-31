// SPDX-License-Identifier: AGPL-3.0-or-later

//! What hyscribe-http's tests do not replay from PHP: every statement
//! failing, and the options PHP would convert or die on.

use super::*;
use crate::options::delete_option;
use crate::tests::{fails_at_each_step, rolled_back, text as string};

/// A list of widgets.
fn list(ids: &[&str]) -> Value {
    let ids = ids.iter().zip(0..);
    Value::Array(ids.map(|(id, at)| (Key::Int(at), string(id))).collect())
}

fn sidebars(lists: &[(&str, &[&str])]) -> Entries {
    let lists = lists.iter();
    lists.map(|(id, ids)| (key(id), list(ids))).collect()
}

async fn store(write: &mut Write<'_>, name: &str, value: Value) {
    update_option(write, name, &value, None).await.unwrap();
}

fn unported<T>(answer: Result<T, Error>) -> bool {
    matches!(answer, Err(Error::Unported(_)))
}

/// Every statement of the screen's retrieval and saves can fail.
#[tokio::test(flavor = "multi_thread")]
async fn each_statement_can_fail() {
    let setup = async |write: &mut Write<'_>| {
        let lists = sidebars(&[("wp_inactive_widgets", &["block-6"]), ("old", &["block-2"])]);
        store(write, "sidebars_widgets", Value::Array(lists)).await;
    };
    fails_at_each_step(setup, async |write, ()| {
        let shown = retrieve(
            write,
            ("twentytwentyfive", "Twenty Twenty-Five"),
            vec![key("sidebar-1")],
        )
        .await?;
        let instance = Value::Array(vec![(key("content"), string("x"))]);
        first_settings(write, "ext_first").await?;
        first_settings(write, "ext_first").await?;
        save_instance(write, "block", Some((Key::Int(2), instance))).await?;
        delete_instance(write, "block", b"block-3").await?;
        assert_eq!(stored_sidebars(write).await?, shown);
        let theme = ("twentytwentyfive", "Twenty Twenty-Five");
        retrieve_registered(write, theme, &[key("sidebar-1")]).await?;
        next_number(write, "block").await?;
        assign(write, b"block-4", b"sidebar-1").await?;
        set_sidebar(write, b"sidebar-1", vec![string("block-5")]).await?;
        clear_inactive(write, shown).await
    })
    .await;
}

/// Widgets of a sidebar the theme registers no more stay in it, those of an
/// empty one leave, and a sidebar without a list gets one.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_theme_s_sidebars_are_stored() {
    rolled_back(async |write| {
        let kept = sidebars(&[
            (
                "wp_inactive_widgets",
                &["block-3", "block-4", "block-5", "block-6"],
            ),
            ("sidebar-1", &[]),
            ("old", &["block-2"]),
        ]);
        let stored = [kept.clone(), sidebars(&[("empty", &[])])].concat();
        store(write, "sidebars_widgets", Value::Array(stored.clone())).await;
        let registered = || vec![key("sidebar-1")];
        let shown = retrieve(
            write,
            ("twentytwentyfive", "Twenty Twenty-Five"),
            registered(),
        )
        .await;
        assert_eq!(shown.unwrap(), kept);
        // The sidebars are as registered once the empty one is left out.
        assert_eq!(stored_sidebars(write).await.unwrap(), stored);
        let two = vec![key("sidebar-1"), key("sidebar-2")];
        let shown = retrieve(write, ("twentytwentyfive", "Twenty Twenty-Five"), two)
            .await
            .unwrap();
        assert_eq!(shown.last(), Some(&(key("old"), list(&["block-2"]))));
        assert!(shown.contains(&(key("sidebar-2"), list(&[]))));
        assert_eq!(stored_sidebars(write).await.unwrap(), shown);
        // Without the option each of the theme's sidebars starts empty.
        delete_option(write, "sidebars_widgets").await.unwrap();
        let shown = retrieve(
            write,
            ("twentytwentyfive", "Twenty Twenty-Five"),
            registered(),
        )
        .await;
        let all = ["block-2", "block-3", "block-4", "block-5", "block-6"];
        let empty = sidebars(&[("wp_inactive_widgets", &all), ("sidebar-1", &[])]);
        assert_eq!(shown.unwrap(), empty);
        // No theme sidebar and no list: nothing to retrieve.
        delete_option(write, "sidebars_widgets").await.unwrap();
        let none = retrieve(
            write,
            ("twentytwentyfive", "Twenty Twenty-Five"),
            Vec::new(),
        )
        .await;
        assert_eq!(none.unwrap(), Vec::new());
    })
    .await;
}

/// The sidebars a site registers are answered as they are retrieved and
/// stored: an empty one the theme has gets its list, and the widgets no
/// sidebar holds are inactive.
#[tokio::test(flavor = "multi_thread")]
async fn registered_sidebars_are_answered_as_stored() {
    rolled_back(async |write| {
        let lists = sidebars(&[("wp_inactive_widgets", &["block-6"]), ("old", &["block-2"])]);
        store(write, "sidebars_widgets", Value::Array(lists)).await;
        let theme = ("twentytwentyfive", "Twenty Twenty-Five");
        let shown = retrieve_registered(write, theme, &[key("sidebar-1")]).await;
        let shown = shown.unwrap();
        assert!(
            shown.iter().any(|(id, _)| *id == key("sidebar-1")),
            "{shown:?}"
        );
        assert_eq!(stored_sidebars(write).await.unwrap(), shown);
    })
    .await;
}

/// A class without its option, or with one from before WordPress 2.8, is
/// not ported; text in its place reads as no settings.
#[tokio::test(flavor = "multi_thread")]
async fn settings_php_would_convert_are_not_ported() {
    rolled_back(async |write| {
        let old = Value::Array(vec![(Key::Int(2), list(&["x"]))]);
        store(write, "widget_text", old).await;
        assert!(unported(get_settings(write, "text").await));
        delete_option(write, "widget_text").await.unwrap();
        assert!(unported(save_instance(write, "text", None).await));
        store(write, "widget_text", string("x")).await;
        assert_eq!(get_settings(write, "text").await.unwrap(), Vec::new());
        store(write, "widget_text", list(&[])).await;
        assert_eq!(get_settings(write, "text").await.unwrap(), Vec::new());
        // Saved with no instance, only the mark of the new form is stored.
        save_instance(write, "text", None).await.unwrap();
        let marked = Value::Array(vec![(key("_multiwidget"), Value::Int(1))]);
        assert_eq!(get_option(write, "widget_text").await.unwrap(), marked);
        let template = Value::Array(vec![
            (key("__i__"), list(&["x"])),
            (key("_multiwidget"), Value::Int(1)),
            (Key::Int(3), list(&["y"])),
        ]);
        store(write, "widget_text", template).await;
        let settings = get_settings(write, "text").await.unwrap();
        assert_eq!(settings, [(Key::Int(3), list(&["y"]))]);
        // A class's first settings are written once and kept as they are after.
        first_settings(write, "ext_first").await.unwrap();
        assert_eq!(get_option(write, "widget_ext_first").await.unwrap(), marked);
        let one = Value::Array(vec![
            (Key::Int(2), list(&["kept"])),
            (key("_multiwidget"), Value::Int(1)),
        ]);
        store(write, "widget_ext_first", one.clone()).await;
        first_settings(write, "ext_first").await.unwrap();
        assert_eq!(get_option(write, "widget_ext_first").await.unwrap(), one);
    })
    .await;
}

/// Only the instance named is deleted, by its class's own number.
#[tokio::test(flavor = "multi_thread")]
async fn an_instance_is_deleted_by_its_id() {
    rolled_back(async |write| {
        let instances = Value::Array(vec![
            (Key::Int(2), list(&["two"])),
            (key("x"), list(&["word"])),
            (Key::Int(3), list(&["three"])),
            (key("_multiwidget"), Value::Int(1)),
        ]);
        store(write, "widget_text", instances).await;
        for id in [&b"text-x"[..], b"block-3", b"text-4", b"text-2"] {
            delete_instance(write, "text", id).await.unwrap();
        }
        let left = get_settings(write, "text").await.unwrap();
        let expected = [(key("x"), list(&["word"])), (Key::Int(3), list(&["three"]))];
        assert_eq!(left, expected);
    })
    .await;
}

/// Clearing deletes each inactive widget's instance and no other, and skips
/// a widget whose class has no settings.
#[tokio::test(flavor = "multi_thread")]
async fn inactive_widgets_are_cleared_with_their_instances() {
    rolled_back(async |write| {
        let instances = Value::Array(vec![
            (Key::Int(2), list(&["two"])),
            (Key::Int(3), list(&["three"])),
            (key("_multiwidget"), Value::Int(1)),
        ]);
        store(write, "widget_text", instances).await;
        let lists = |inactive: &[&str]| {
            sidebars(&[
                ("wp_inactive_widgets", inactive),
                ("sidebar-1", &["text-3"]),
            ])
        };
        clear_inactive(write, lists(&["gone-4", "text-2"]))
            .await
            .unwrap();
        let left = get_settings(write, "text").await.unwrap();
        assert_eq!(left, [(Key::Int(3), list(&["three"]))]);
        assert_eq!(stored_sidebars(write).await.unwrap(), lists(&[]));
    })
    .await;
}

/// Sidebars that have a version keep it.
#[tokio::test(flavor = "multi_thread")]
async fn a_version_is_not_replaced() {
    rolled_back(async |write| {
        let version = vec![(key("array_version"), Value::Int(4))];
        set_sidebars_widgets(write, version.clone()).await.unwrap();
        let stored = get_option(write, "sidebars_widgets").await.unwrap();
        assert_eq!(stored, Value::Array(version));
    })
    .await;
}

/// PHP dies unsetting an instance in settings that are no array.
#[tokio::test(flavor = "multi_thread")]
async fn inactive_widgets_with_odd_settings_are_not_cleared() {
    rolled_back(async |write| {
        store(write, "widget_text", string("x")).await;
        let odd = sidebars(&[("wp_inactive_widgets", &["text-2"])]);
        assert!(unported(clear_inactive(write, odd).await));
        // A list that is none is left as it is.
        let none = vec![(key("wp_inactive_widgets"), string("x"))];
        clear_inactive(write, none.clone()).await.unwrap();
        assert_eq!(stored_sidebars(write).await.unwrap(), none);
    })
    .await;
}

/// `array_splice()`'s offsets, the widget taken from its old place, lists
/// that are none left alone.
#[test]
fn a_widget_is_placed_as_php_splices_it() {
    for (position, expected) in [
        (0, ["x", "a", "b"]),
        (1, ["a", "x", "b"]),
        (2, ["a", "b", "x"]),
        (9, ["a", "b", "x"]),
        (-1, ["a", "x", "b"]),
        (-2, ["x", "a", "b"]),
        (-9, ["x", "a", "b"]),
    ] {
        let mut all = sidebars(&[("one", &["x"]), ("two", &["a", "x", "b"])]);
        all.push((key("odd"), string("x")));
        place(&mut all, &key("two"), position, b"x");
        let mut after = sidebars(&[("one", &[]), ("two", &expected)]);
        after.push((key("odd"), string("x")));
        assert_eq!(all, after, "{position}");
    }
}

/// A new widget's number follows its class's highest one, and is 2 for the
/// first; past the integers it is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_widget_takes_the_next_number() {
    rolled_back(async |write| {
        assert_eq!(next_number(write, "block").await.unwrap(), 7);
        assert_eq!(next_number(write, "calendar").await.unwrap(), 2);
        let last = Value::Array(vec![
            (Key::Int(i64::MAX), list(&["x"])),
            (key("_multiwidget"), Value::Int(1)),
        ]);
        store(write, "widget_text", last).await;
        assert!(unported(next_number(write, "text").await));
    })
    .await;
}

/// A widget is taken out of every other sidebar once and added at the end of
/// its own, one made for it if need be; an empty sidebar takes it out alone.
#[tokio::test(flavor = "multi_thread")]
async fn a_widget_is_assigned_to_one_sidebar() {
    rolled_back(async |write| {
        let gaps = |ids: &[(i64, &str)]| {
            let ids = ids.iter().map(|(at, id)| (Key::Int(*at), string(id)));
            Value::Array(ids.collect())
        };
        let lists = vec![
            (
                key("a"),
                gaps(&[(0, "block-2"), (4, "block-3"), (5, "block-2")]),
            ),
            (Key::Int(5), gaps(&[(2, "block-4")])),
        ];
        store(write, "sidebars_widgets", Value::Array(lists)).await;
        assign(write, b"block-2", b"5").await.unwrap();
        assign(write, b"block-3", b"new").await.unwrap();
        assign(write, b"block-4", b"").await.unwrap();
        let expected = vec![
            (key("a"), gaps(&[(5, "block-2")])),
            (Key::Int(5), gaps(&[(3, "block-2")])),
            (key("new"), gaps(&[(0, "block-3")])),
        ];
        assert_eq!(stored_sidebars(write).await.unwrap(), expected);
        // A list whose next key is past the integers, and one that is no list.
        for value in [gaps(&[(i64::MAX, "block-2")]), string("x")] {
            let lists = Value::Array(vec![(key("a"), value)]);
            store(write, "sidebars_widgets", lists).await;
            assert!(unported(assign(write, b"block-9", b"a").await));
        }
    })
    .await;
}

/// The widgets given to a sidebar leave the others, and those it listed
/// before go after the inactive ones.
#[tokio::test(flavor = "multi_thread")]
async fn a_sidebar_s_widgets_are_replaced() {
    rolled_back(async |write| {
        let lists = sidebars(&[
            ("a", &["block-2", "block-3"]),
            ("b", &["block-4", "block-5"]),
        ]);
        store(write, "sidebars_widgets", Value::Array(lists)).await;
        let given = || vec![string("block-3"), string("block-4")];
        set_sidebar(write, b"a", given()).await.unwrap();
        let kept = Value::Array(vec![(Key::Int(1), string("block-5"))]);
        let expected = vec![
            (key("a"), list(&["block-3", "block-4"])),
            (key("b"), kept.clone()),
            (key("wp_inactive_widgets"), list(&["block-2"])),
        ];
        assert_eq!(stored_sidebars(write).await.unwrap(), expected);
        set_sidebar(write, b"a", Vec::new()).await.unwrap();
        let expected = vec![
            (key("a"), list(&[])),
            (key("b"), kept),
            (
                key("wp_inactive_widgets"),
                list(&["block-2", "block-3", "block-4"]),
            ),
        ];
        assert_eq!(stored_sidebars(write).await.unwrap(), expected);
        // The inactive ones past the integers.
        let last = Value::Array(vec![(Key::Int(i64::MAX), string("block-2"))]);
        let lists = Value::Array(vec![(key("wp_inactive_widgets"), last)]);
        store(write, "sidebars_widgets", lists).await;
        assert!(unported(set_sidebar(write, b"a", Vec::new()).await));
        store(
            write,
            "sidebars_widgets",
            Value::Array(vec![(key("a"), string("x"))]),
        )
        .await;
        assert!(unported(set_sidebar(write, b"a", Vec::new()).await));
    })
    .await;
}

/// The next key of a list skips its names, and there is none past the integers.
#[test]
fn a_list_s_next_key_is_php_s() {
    let list =
        |keys: Vec<Key>| -> Entries { keys.into_iter().map(|key| (key, Value::Null)).collect() };
    assert_eq!(next_key(&list(vec![])).unwrap(), 0);
    assert_eq!(
        next_key(&list(vec![Key::Int(4), key("k"), Key::Int(2)])).unwrap(),
        5
    );
    assert_eq!(next_key(&list(vec![key("k")])).unwrap(), 0);
    assert!(unported(next_key(&list(vec![Key::Int(i64::MAX)]))));
}
