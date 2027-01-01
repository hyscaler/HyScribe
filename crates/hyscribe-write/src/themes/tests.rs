// SPDX-License-Identifier: AGPL-3.0-or-later

//! Switching themes against the write oracle (`reference/writes/actions-themes.php`).

use hyscribe_db::Write;
use hyscribe_phpser::{Key, Value};

use super::*;
use crate::options::update_option;
use crate::options::{delete_option, set_site_transient};
use crate::tests::{check, fails_at_each_step, rolled_back, text};

const FIVE: (&str, &str) = ("twentytwentyfive", "Twenty Twenty-Five");
const FOUR: (&str, &str) = ("twentytwentyfour", "Twenty Twenty-Four");
const THREE: (&str, &str) = ("twentytwentythree", "Twenty Twenty-Three");
/// The fixture child of Twenty Twenty-Five.
const CHILD: (&str, &str) = ("hyscribe-fixture-child", "HyScribe Fixture Child");

/// The site every oracle case starts from (`$themes_base`): no pattern
/// cache, and the mods PHP's first page view writes.
async fn base(write: &mut Write<'_>) {
    for prefix in [
        "_site_transient_wp_theme_files_patterns-",
        "_site_transient_timeout_wp_theme_files_patterns-",
    ] {
        for (name, _) in write.options_starting(prefix).await.unwrap() {
            delete_option(write, &name).await.unwrap();
        }
    }
    delete_option(write, "theme_mods_twentytwentyfive")
        .await
        .unwrap();
    delete_option(write, "theme_mods_hyscribe-fixture-child")
        .await
        .unwrap();
    let mods = Value::Array(vec![(
        Key::String(b"custom_css_post_id".to_vec()),
        Value::Int(-1),
    )]);
    update_option(write, "theme_mods_twentytwentyfive", &mods, None)
        .await
        .unwrap();
}

/// [`check`] of an oracle case, which starts from [`base`].
async fn check_case<T>(
    name: &str,
    setup: impl AsyncFnOnce(&mut Write<'_>) -> T,
    action: impl AsyncFnOnce(&mut Write<'_>, T),
) {
    let setup = async |write: &mut Write<'_>| {
        base(write).await;
        setup(write).await
    };
    check(name, setup, action).await;
}

/// The next load of a site whose active theme is `theme`.
async fn next_load(write: &mut Write<'_>, theme: (&str, &str)) {
    if after_switch_theme(write, theme.0, theme.1, Registered::default(), None)
        .await
        .unwrap()
    {
        theme_switch_done(write).await.unwrap();
    }
}

/// The `sidebars_widgets` option with these sidebars and their widgets.
async fn sidebars(write: &mut Write<'_>, entries: &[(&str, &[&str])]) {
    let list = |ids: &[&str]| {
        let ids = ids.iter().zip(0..);
        Value::Array(ids.map(|(id, at)| (Key::Int(at), text(id))).collect())
    };
    let mut option: Vec<(Key, Value)> = entries
        .iter()
        .map(|(name, ids)| (Key::String(name.as_bytes().to_vec()), list(ids)))
        .collect();
    option.push((Key::String(b"array_version".to_vec()), Value::Int(3)));
    update_option(write, "sidebars_widgets", &Value::Array(option), None)
        .await
        .unwrap();
}

/// The widgets in the states a site leaves them in
/// (`$themes_widgets` of the oracle).
async fn widgets(write: &mut Write<'_>) {
    let instance = |title: &str, content: &str| {
        Value::Array(vec![
            (Key::String(b"title".to_vec()), text(title)),
            (Key::String(b"text".to_vec()), text(content)),
        ])
    };
    let texts = Value::Array(vec![
        (Key::Int(2), instance("T", "x")),
        (Key::Int(3), instance("U", "y")),
        (Key::String(b"_multiwidget".to_vec()), Value::Int(1)),
    ]);
    update_option(write, "widget_text", &texts, None)
        .await
        .unwrap();
    let list = |ids: &[&str]| {
        let ids = ids.iter().zip(0..);
        Value::Array(ids.map(|(id, at)| (Key::Int(at), text(id))).collect())
    };
    let sidebars = Value::Array(vec![
        (
            Key::String(b"wp_inactive_widgets".to_vec()),
            list(&["text-2"]),
        ),
        (
            Key::String(b"orphaned_widgets_1".to_vec()),
            list(&["text-3"]),
        ),
        (
            Key::String(b"sidebar-1".to_vec()),
            list(&["block-2", "gone-2", "block-3"]),
        ),
        (Key::String(b"sidebar-2".to_vec()), list(&[])),
        (Key::String(b"array_version".to_vec()), Value::Int(3)),
    ]);
    update_option(write, "sidebars_widgets", &sidebars, None)
        .await
        .unwrap();
}

/// The switch of a request, and what the next load adds, are PHP's.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_is_php_s() {
    for (name, to) in [
        ("admin-themes-activate-twentytwentyfour", FOUR),
        ("admin-themes-activate-twentytwentythree", THREE),
    ] {
        check_case(
            name,
            async |_| {},
            async |write, ()| {
                switch_theme(write, to, to.0, FIVE, Some(Value::Array(Vec::new())))
                    .await
                    .unwrap()
            },
        )
        .await;
    }
    check_case(
        "admin-themes-activate-active",
        async |_| {},
        async |write, ()| {
            switch_theme(write, FIVE, FIVE.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap()
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_load_is_php_s() {
    check_case(
        "admin-themes-next-load-twentytwentyfour",
        async |write| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap()
        },
        async |write, ()| next_load(write, FOUR).await,
    )
    .await;
    check_case(
        "admin-themes-via-customizer",
        async |write| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            let on = Value::Bool(true);
            update_option(write, "theme_switched_via_customizer", &on, None)
                .await
                .unwrap();
        },
        async |write, ()| next_load(write, FOUR).await,
    )
    .await;
}

/// A child theme is switched to with its parent as the `template`, and
/// switched from as any theme is.
#[tokio::test(flavor = "multi_thread")]
async fn a_child_theme_is_switched_as_php_switches_it() {
    let to_child = async |write: &mut Write<'_>| {
        switch_theme(write, CHILD, FIVE.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
    };
    check_case(
        "admin-themes-activate-hyscribe-fixture-child",
        async |_| {},
        async |write, ()| to_child(write).await,
    )
    .await;
    let there = async |write: &mut Write<'_>| {
        to_child(write).await;
        next_load(write, CHILD).await;
    };
    check_case(
        "admin-themes-next-load-hyscribe-fixture-child",
        to_child,
        async |write, ()| next_load(write, CHILD).await,
    )
    .await;
    check_case("admin-themes-child-to-parent", there, async |write, ()| {
        switch_theme(write, FIVE, FIVE.0, CHILD, Some(Value::Array(Vec::new())))
            .await
            .unwrap()
    })
    .await;
    check_case("admin-themes-child-to-other", there, async |write, ()| {
        switch_theme(write, FOUR, FOUR.0, CHILD, Some(Value::Array(Vec::new())))
            .await
            .unwrap()
    })
    .await;
    check_case(
        "admin-themes-next-load-child-to-parent",
        async |write| {
            there(write).await;
            switch_theme(write, FIVE, FIVE.0, CHILD, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
        },
        async |write, ()| next_load(write, FIVE).await,
    )
    .await;
}

/// A site that switched to a theme and back gets its widgets back.
#[tokio::test(flavor = "multi_thread")]
async fn switching_back_is_php_s() {
    let there = async |write: &mut Write<'_>| {
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FOUR).await;
    };
    check_case("admin-themes-switch-back", there, async |write, ()| {
        switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
            .await
            .unwrap()
    })
    .await;
    check_case(
        "admin-themes-next-load-back",
        async |write| {
            there(write).await;
            switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
        },
        async |write, ()| next_load(write, FIVE).await,
    )
    .await;
}

/// Widgets that are orphaned, inactive, gone and empty are carried over as
/// PHP carries them, and come back to the sidebars the theme had but those
/// still inactive.
#[tokio::test(flavor = "multi_thread")]
async fn widgets_are_carried_as_php_carries_them() {
    check_case(
        "admin-themes-widgets-carried",
        widgets,
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            next_load(write, FOUR).await;
        },
    )
    .await;
    let kept = async |write: &mut Write<'_>| {
        let list = |ids: &[&str]| {
            let ids = ids.iter().zip(0..);
            Value::Array(ids.map(|(id, at)| (Key::Int(at), text(id))).collect())
        };
        let sidebars = Value::Array(vec![
            (
                Key::String(b"wp_inactive_widgets".to_vec()),
                list(&["block-6"]),
            ),
            (
                Key::String(b"sidebar-1".to_vec()),
                list(&["block-2", "block-3"]),
            ),
            (
                Key::String(b"sidebar-2".to_vec()),
                list(&["block-4", "block-5"]),
            ),
            (Key::String(b"array_version".to_vec()), Value::Int(3)),
        ]);
        update_option(write, "sidebars_widgets", &sidebars, None)
            .await
            .unwrap();
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FOUR).await;
    };
    check_case("admin-themes-widgets-revived", kept, async |write, ()| {
        switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FIVE).await;
    })
    .await;
}

/// The pattern caches of the two themes are deleted, named after PHP's
/// folder for them, and another theme's is left.
#[tokio::test(flavor = "multi_thread")]
async fn pattern_caches_are_deleted_as_php_deletes_them() {
    let caches = async |write: &mut Write<'_>| {
        for stylesheet in [FIVE.0, FOUR.0, "other"] {
            let pattern = Value::Array(vec![(
                Key::String(b"slug".to_vec()),
                text(&format!("{stylesheet}/one")),
            )]);
            let patterns = Value::Array(vec![(Key::String(b"one.php".to_vec()), pattern)]);
            let cache = Value::Array(vec![
                (Key::String(b"version".to_vec()), text("1")),
                (Key::String(b"patterns".to_vec()), patterns),
            ]);
            let folder = format!("/var/www/html/wp-content/themes/{stylesheet}");
            let name = format!(
                "wp_theme_files_patterns-{}",
                hyscribe_phpser::md5(folder.as_bytes())
            );
            set_site_transient(write, &name, &cache, 86_400)
                .await
                .unwrap();
        }
    };
    check_case("admin-themes-pattern-caches", caches, async |write, ()| {
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap()
    })
    .await;
}

/// A site without a sidebar gets its widgets back to the inactive ones.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_sidebars_is_php_s() {
    let none = async |write: &mut Write<'_>| {
        let version = Key::String(b"array_version".to_vec());
        let sidebars = Value::Array(vec![(version, Value::Int(3))]);
        update_option(write, "sidebars_widgets", &sidebars, None)
            .await
            .unwrap();
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FOUR).await;
        switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
    };
    check_case("admin-themes-no-sidebars", none, async |write, ()| {
        next_load(write, FIVE).await;
    })
    .await;
}

/// A widget the theme had that is not inactive now, and every sidebar
/// emptied, as the oracle's cases of those names.
#[tokio::test(flavor = "multi_thread")]
async fn widgets_the_site_changed_are_php_s() {
    let kept = async |write: &mut Write<'_>| {
        let all: [(&str, &[&str]); 3] = [
            ("wp_inactive_widgets", &["block-6"]),
            ("sidebar-1", &["block-2", "block-3"]),
            ("sidebar-2", &["block-4", "block-5"]),
        ];
        sidebars(write, &all).await;
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FOUR).await;
    };
    check_case(
        "admin-themes-widgets-lost",
        async |write| {
            kept(write).await;
            let inactive: [(&str, &[&str]); 1] = [(
                "wp_inactive_widgets",
                &["block-3", "block-4", "block-5", "block-6"],
            )];
            sidebars(write, &inactive).await;
        },
        async |write, ()| {
            switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            next_load(write, FIVE).await;
        },
    )
    .await;
    check_case(
        "admin-themes-widgets-emptied",
        async |write| {
            kept(write).await;
            let none: [(&str, &[&str]); 2] = [("wp_inactive_widgets", &[]), ("sidebar-1", &[])];
            sidebars(write, &none).await;
        },
        async |write, ()| {
            switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            next_load(write, FIVE).await;
        },
    )
    .await;
}

/// Inactive and orphaned widgets come before the others, whatever the order.
#[tokio::test(flavor = "multi_thread")]
async fn widgets_are_ordered_as_php_orders_them() {
    let mixed = async |write: &mut Write<'_>| {
        let all: [(&str, &[&str]); 4] = [
            ("sidebar-1", &["block-2"]),
            ("wp_inactive_widgets", &["block-3"]),
            ("sidebar-2", &["block-4"]),
            ("orphaned_widgets_2", &["block-5"]),
        ];
        sidebars(write, &all).await;
    };
    check_case("admin-themes-widgets-order", mixed, async |write, ()| {
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        next_load(write, FOUR).await;
    })
    .await;
}

/// A theme without mods, whether the site kept the theme's name or not.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_without_mods_is_php_s() {
    check_case(
        "admin-themes-no-mods",
        async |write| {
            delete_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap()
        },
    )
    .await;
    check_case(
        "admin-themes-no-mods-named",
        async |write| {
            delete_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap();
            update_option(write, "current_theme", &text(FIVE.1), None)
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap()
        },
    )
    .await;
}

/// Menu locations, no widgets option, and mods that are not an array.
#[tokio::test(flavor = "multi_thread")]
async fn odd_sites_are_php_s() {
    let mods = |locations: bool| {
        let css = (Key::String(b"custom_css_post_id".to_vec()), Value::Int(-1));
        let primary = Value::Array(vec![(Key::String(b"primary".to_vec()), Value::Int(7))]);
        let menus = (Key::String(b"nav_menu_locations".to_vec()), primary);
        Value::Array(if locations {
            vec![css, menus]
        } else {
            vec![css]
        })
    };
    check_case(
        "admin-themes-menu-locations",
        async |write| {
            update_option(write, "theme_mods_twentytwentyfive", &mods(true), None)
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            next_load(write, FOUR).await;
        },
    )
    .await;
    check_case(
        "admin-themes-no-widgets-option",
        async |write| {
            delete_option(write, "sidebars_widgets").await.unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            next_load(write, FOUR).await;
        },
    )
    .await;
    check_case(
        "admin-themes-broken-mods",
        async |write| {
            update_option(write, "theme_mods_twentytwentyfive", &text("broken"), None)
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap()
        },
    )
    .await;
}

/// Without a switch nothing is done on the next load.
#[tokio::test(flavor = "multi_thread")]
async fn no_switch_leaves_the_next_load_alone() {
    rolled_back(async |write| {
        assert!(
            !after_switch_theme(write, FIVE.0, FIVE.1, Registered::default(), None)
                .await
                .unwrap()
        );
    })
    .await;
}

/// Every statement of a switch and of the next load can fail, with widgets
/// to carry over, with them to bring back, and with menu locations.
#[tokio::test(flavor = "multi_thread")]
async fn each_statement_can_fail() {
    let load = async |write: &mut Write<'_>, theme: (&str, &str)| -> Result<(), crate::Error> {
        if after_switch_theme(write, theme.0, theme.1, BLOCK, None).await? {
            theme_switch_done(write).await?;
        }
        Ok(())
    };
    fails_at_each_step(widgets, async |write, ()| {
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new()))).await?;
        load(write, FOUR).await
    })
    .await;
    fails_at_each_step(
        async |write: &mut Write<'_>| {
            let on = Value::Bool(true);
            update_option(write, "theme_switched_via_customizer", &on, None)
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new()))).await?;
            load(write, FOUR).await
        },
    )
    .await;
    fails_at_each_step(
        async |write: &mut Write<'_>| {
            let menus = Value::Array(vec![(Key::String(b"primary".to_vec()), Value::Int(7))]);
            let mods = Value::Array(vec![(Key::String(b"nav_menu_locations".to_vec()), menus)]);
            update_option(write, "theme_mods_twentytwentyfive", &mods, None)
                .await
                .unwrap();
        },
        async |write, ()| {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new()))).await?;
            load(write, FOUR).await?;
            switch_theme(write, FIVE, FIVE.0, FOUR, Some(Value::Array(Vec::new()))).await?;
            load(write, FIVE).await
        },
    )
    .await;
}

/// A theme's mods are written, or with none left deleted with those kept
/// under its name, each statement able to fail; the rows are checked by
/// the write oracle through the host (`theme-mods-*`).
#[tokio::test(flavor = "multi_thread")]
async fn theme_mods_write_and_delete() {
    let theme = ("twentytwentyfive", "Twenty Twenty-Five");
    let mods = [(Key::String(b"a".to_vec()), Value::Int(1))];
    fails_at_each_step(
        async |write: &mut Write<'_>| {
            crate::options::add_option(write, "mods_Twenty Twenty-Five", &text("old"), None)
                .await
                .unwrap();
        },
        async |write, ()| {
            assert!(write_theme_mods(write, theme, &mods).await?);
            assert!(!write_theme_mods(write, theme, &mods).await?);
            assert!(write_theme_mods(write, theme, &[]).await?);
            assert_eq!(
                get_option(write, "mods_Twenty Twenty-Five").await?,
                Value::Bool(false)
            );
            assert!(!write_theme_mods(write, theme, &[]).await?);
            Ok(())
        },
    )
    .await;
}

#[test]
fn the_array_cast_keeps_properties_and_drops_null() {
    let properties = vec![(key("custom_logo"), Value::Int(8))];
    let object = Value::Object {
        class: b"stdClass".to_vec(),
        properties: properties.clone(),
    };
    assert_eq!(array_cast(object), properties);
    assert!(array_cast(Value::Null).is_empty());
    assert_eq!(array_cast(text("x")), vec![(Key::Int(0), text("x"))]);
}

/// `get_theme_mods()` moves the outgoing option. `switch_theme()` copies
/// the incoming one and fills only empty locations.
#[tokio::test(flavor = "multi_thread")]
async fn old_mods_survive_a_switch() {
    let other = vec![(key("second"), Value::Int(2))];
    for incoming in [None, Some(Vec::new()), Some(other)] {
        rolled_back(async |write| {
            delete_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap();
            let old = "mods_Twenty Twenty-Five";
            let new = "mods_Twenty Twenty-Four";
            let locations = Value::Array(vec![(key("first"), Value::Int(1))]);
            let outgoing = Value::Array(vec![(key("nav_menu_locations"), locations.clone())]);
            update_option(write, old, &outgoing, None).await.unwrap();
            let mut defaults = vec![(key("custom_logo"), Value::Int(77))];
            if let Some(own) = incoming {
                defaults.push((key("nav_menu_locations"), Value::Array(own)));
            }
            let original = Value::Array(defaults.clone());
            update_option(write, new, &original, None).await.unwrap();
            switch_theme(write, FOUR, FOUR.0, FIVE, None).await.unwrap();
            assert_eq!(get_option(write, old).await.unwrap(), Value::Bool(false));
            let kept = get_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap();
            assert_eq!(kept.get_str("nav_menu_locations"), Some(&locations));
            assert!(kept.get_str("sidebars_widgets").is_some());
            assert_eq!(get_option(write, new).await.unwrap(), original);
            let own = original.get_str("nav_menu_locations");
            if own.is_none_or(Value::is_empty) {
                set(&mut defaults, key("nav_menu_locations"), locations);
            }
            let copied = get_option(write, "theme_mods_twentytwentyfour")
                .await
                .unwrap();
            assert_eq!(copied, Value::Array(defaults));
        })
        .await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_named_option_moves_only_in_the_admin() {
    rolled_back(async |write| {
        let current = "mods_Renamed";
        let modern = "theme_mods_twentytwentyfive";
        update_option(write, "current_theme", &text("Renamed"), None)
            .await
            .unwrap();
        delete_option(write, modern).await.unwrap();
        let mods = Value::Array(vec![(key("custom_logo"), Value::Int(8))]);
        update_option(write, current, &mods, None).await.unwrap();
        let found = theme_mods_lookup(write, FIVE.0, FIVE.1, false)
            .await
            .unwrap();
        assert_eq!(found.as_deref(), mods.as_array());
        assert_eq!(get_option(write, current).await.unwrap(), mods);
        assert!(write.option_value(modern).await.unwrap().is_none());
        let logo = get_theme_mod(write, FIVE, "custom_logo").await.unwrap();
        assert_eq!(logo, Value::Int(8));
        assert_eq!(
            get_option(write, current).await.unwrap(),
            Value::Bool(false)
        );
        assert_eq!(get_option(write, modern).await.unwrap(), mods);
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn moving_a_named_option_propagates_database_errors() {
    fails_at_each_step(
        async |write| {
            delete_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap();
            update_option(write, "current_theme", &text("Old"), None)
                .await
                .unwrap();
            update_option(write, "mods_Old", &text("invalid"), None)
                .await
                .unwrap();
        },
        async |write, ()| {
            assert!(theme_mods(write, FIVE.0, FIVE.1).await?.is_empty());
            assert_eq!(
                get_option(write, "theme_mods_twentytwentyfive").await?,
                text("invalid")
            );
            assert!(write.option_value("mods_Old").await?.is_none());
            Ok(())
        },
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn links_join_the_widgets_after_archives() {
    rolled_back(async |write| {
        let settings = Value::Array(vec![
            (Key::Int(4), Value::Array(Vec::new())),
            (key("_multiwidget"), Value::Int(1)),
        ]);
        update_option(write, "widget_links", &settings, None)
            .await
            .unwrap();
        let before = registered_widgets(write).await.unwrap();
        assert!(before.iter().all(|widget| widget.base != "links"));
        update_option(write, "link_manager_enabled", &Value::Int(1), None)
            .await
            .unwrap();
        let registered = registered_widgets(write).await.unwrap();
        let bases: Vec<_> = registered
            .iter()
            .map(|widget| widget.base.as_str())
            .collect();
        let at = bases.iter().position(|base| *base == "links").unwrap();
        assert_eq!(bases[at - 1], "archives");
        assert_eq!(registered[at].id, b"links-4");
        assert_eq!(bases[at + 1], "media_audio");
        sidebars(write, &[("lost", &["links-4"])]).await;
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        let seen = std::sync::Arc::new(Switches::default());
        let dispatch: std::sync::Arc<dyn hooks::Dispatch> = seen.clone();
        hooks::within(Some(dispatch), async {
            next_load(write, FOUR).await;
            next_load(write, FOUR).await;
        })
        .await;
        let calls = seen.0.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "after_switch_theme");
        let kept = get_option(write, "sidebars_widgets").await.unwrap();
        let inactive = kept.get_str("wp_inactive_widgets").unwrap();
        assert_eq!(
            inactive.as_array().unwrap().last().unwrap().1,
            text("links-4")
        );
        let again = after_switch_theme(write, FOUR.0, FOUR.1, Registered::default(), None).await;
        assert!(!again.unwrap());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_individual_sidebars_are_repaired() {
    rolled_back(async |write| {
        update_option(write, "sidebars_widgets", &Value::Int(1), None)
            .await
            .unwrap();
        let refused = switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new()))).await;
        assert!(matches!(refused, Err(Error::Unported(_))));
    })
    .await;
    rolled_back(async |write| {
        let odd = Value::Array(vec![
            (key("sidebar-1"), text("x")),
            (key("orphaned_widgets_1"), text("orphan")),
            (key("wp_inactive_widgets"), text("kept")),
        ]);
        update_option(write, "sidebars_widgets", &odd, None)
            .await
            .unwrap();
        switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
            .await
            .unwrap();
        let old = Value::Array(vec![
            (key("sidebar-1"), Value::Array(listed(&["block-2"]))),
            (key("sidebar-2"), text("y")),
        ]);
        let kept = Value::Array(vec![(key("data"), old)]);
        set_theme_mod(write, FOUR, "sidebars_widgets", kept)
            .await
            .unwrap();
        let registered = Registered {
            menus: &[],
            sidebars: &["sidebar-1".into(), "sidebar-2".into()],
            block_theme: false,
        };
        let finish = after_switch_theme(write, FOUR.0, FOUR.1, registered, None).await;
        assert!(finish.unwrap());
        theme_switch_done(write).await.unwrap();
        let again = after_switch_theme(write, FOUR.0, FOUR.1, registered, None).await;
        assert!(!again.unwrap());
        let stored = get_option(write, "sidebars_widgets").await.unwrap();
        for name in ["sidebar-1", "sidebar-2"] {
            assert_eq!(stored.get_str(name), Some(&Value::Array(Vec::new())));
        }
        let inactive = stored.get_str("wp_inactive_widgets").unwrap();
        let widgets: Vec<_> = inactive.as_array().unwrap().iter().map(|w| &w.1).collect();
        assert!(widgets.ends_with(&[&text("orphan"), &text("kept")]));
    })
    .await;
}

/// A widget's template ID, which a lost widget is not counted for.
#[test]
fn templates_are_widgets_without_instances() {
    for (id, template) in [
        ("text-1", true),
        ("text-0", true),
        ("text-2", false),
        ("text-10", false),
        ("text-", false),
        ("-1", false),
        ("text", false),
        ("text-x", false),
        ("text-+1", false),
    ] {
        assert_eq!(is_template(id.as_bytes()), template, "{id}");
    }
}

/// The classic theme the test theme package stands in for in the oracle
/// (reference/writes/themes), and what its setup registers.
const CLASSIC: (&str, &str) = ("hyscribe-theme", "HyScribe Theme");
const CLASSIC_TWO: (&str, &str) = ("hyscribe-theme-two", "HyScribe Theme Two");

fn classic_sidebars() -> Vec<String> {
    vec!["sidebar-1".into()]
}

fn two_menus() -> Vec<String> {
    ["main-menu", "site-footer", "social", "7"]
        .map(String::from)
        .to_vec()
}

fn two_sidebars() -> Vec<String> {
    ["left-column", "footer-area", "top"]
        .map(String::from)
        .to_vec()
}

/// `$wp_registered_sidebars` of [`CLASSIC`], as `register_sidebar()` keeps
/// its arguments.
fn classic_registered() -> Value {
    let field = |name: &str, value: &str| (key(name), text(value));
    let args = vec![
        field("name", "Footer"),
        field("id", "sidebar-1"),
        field("description", ""),
        field("class", ""),
        field(
            "before_widget",
            "<section id=\"%1$s\" class=\"widget %2$s\">",
        ),
        field("after_widget", "</section>"),
        field("before_title", "<h2 class=\"widget-title\">"),
        field("after_title", "</h2>"),
        field("before_sidebar", ""),
        field("after_sidebar", ""),
        (key("show_in_rest"), Value::Bool(false)),
    ];
    Value::Array(vec![(key("sidebar-1"), Value::Array(args))])
}

/// The next load of a site whose active theme is `theme`, which registered
/// `menus` and `sidebars`.
async fn next_load_of(
    write: &mut Write<'_>,
    theme: (&str, &str),
    menus: &[String],
    sidebars: &[String],
) {
    let registered = Registered {
        menus,
        sidebars,
        block_theme: false,
    };
    if after_switch_theme(write, theme.0, theme.1, registered, None)
        .await
        .unwrap()
    {
        theme_switch_done(write).await.unwrap();
    }
}

/// `Registered` of an embedded block theme, which registers nothing itself.
const BLOCK: Registered<'static> = Registered {
    menus: &[],
    sidebars: &[],
    block_theme: true,
};

/// The next load of a site whose active theme is the block theme `theme`,
/// with the sidebars it keeps registered.
async fn next_block_load(write: &mut Write<'_>, theme: (&str, &str)) {
    if after_switch_theme(write, theme.0, theme.1, BLOCK, None)
        .await
        .unwrap()
    {
        theme_switch_done(write).await.unwrap();
    }
}

/// Widgets in the sidebars, one inactive (`$themes_kept`).
async fn kept_widgets(write: &mut Write<'_>) {
    let all: [(&str, &[&str]); 3] = [
        ("wp_inactive_widgets", &["block-6"]),
        ("sidebar-1", &["block-2", "block-3"]),
        ("sidebar-2", &["block-4", "block-5"]),
    ];
    sidebars(write, &all).await;
}

/// To a classic theme and back to a block theme: two sidebars carried to
/// the one it registered, and the block theme keeping its sidebars.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_is_switched_to_and_from_as_php_does() {
    let to_classic = async |write: &mut Write<'_>| {
        switch_theme(write, CLASSIC, CLASSIC.0, FIVE, None)
            .await
            .unwrap();
    };
    check_case(
        "admin-themes-to-classic",
        kept_widgets,
        async |write, ()| {
            to_classic(write).await;
        },
    )
    .await;
    let switched = async |write: &mut Write<'_>| {
        kept_widgets(write).await;
        to_classic(write).await;
    };
    check_case(
        "admin-themes-next-load-classic",
        switched,
        async |write, ()| {
            next_load_of(write, CLASSIC, &[], &classic_sidebars()).await;
        },
    )
    .await;
    let loaded = async |write: &mut Write<'_>| {
        kept_widgets(write).await;
        to_classic(write).await;
        next_load_of(write, CLASSIC, &[], &classic_sidebars()).await;
    };
    let to_block = async |write: &mut Write<'_>| {
        let kept = Some(classic_registered());
        switch_theme(write, FIVE, FIVE.0, CLASSIC, kept)
            .await
            .unwrap();
    };
    check_case(
        "admin-themes-classic-to-block",
        loaded,
        async |write, ()| {
            to_block(write).await;
        },
    )
    .await;
    let back = async |write: &mut Write<'_>| {
        loaded(write).await;
        to_block(write).await;
    };
    check_case(
        "admin-themes-next-load-classic-to-block",
        back,
        async |write, ()| {
            next_block_load(write, FIVE).await;
        },
    )
    .await;
    // Widgets placed under the classic theme stay in its sidebar through the
    // block theme, which registers it again, and back.
    let through = async |write: &mut Write<'_>| {
        loaded(write).await;
        let placed: [(&str, &[&str]); 2] = [
            ("wp_inactive_widgets", &["block-2"]),
            ("sidebar-1", &["block-6", "block-5", "block-3", "block-4"]),
        ];
        sidebars(write, &placed).await;
        to_block(write).await;
        next_block_load(write, FIVE).await;
    };
    check_case(
        "admin-themes-classic-through-block",
        through,
        async |write, ()| {
            to_classic(write).await;
            next_load_of(write, CLASSIC, &[], &classic_sidebars()).await;
        },
    )
    .await;
}

/// The kept sidebars are read by their `id`: entries that are no array or
/// have no string or integer `id` left out, a repeated `id` in the place of
/// the first; none for a theme that keeps none or keeps something else.
#[tokio::test(flavor = "multi_thread")]
async fn kept_sidebars_are_read_by_their_id() {
    rolled_back(async |write| {
        assert!(
            super::classic_sidebars(write, FOUR)
                .await
                .unwrap()
                .is_empty()
        );
        set_theme_mod(write, FOUR, "wp_classic_sidebars", text("x"))
            .await
            .unwrap();
        assert!(
            super::classic_sidebars(write, FOUR)
                .await
                .unwrap()
                .is_empty()
        );
        let args =
            |id: Value, name: &str| Value::Array(vec![(key("id"), id), (key("name"), text(name))]);
        let kept = Value::Array(vec![
            (Key::Int(0), text("not an array")),
            (
                key("none"),
                Value::Array(vec![(key("name"), text("no id"))]),
            ),
            (key("odd"), args(Value::Bool(true), "odd")),
            (key("a"), args(text("zzz"), "first")),
            (key("b"), args(Value::Int(7), "seven")),
            (key("c"), args(text("8"), "eight")),
            (key("d"), args(text("zzz"), "last")),
        ]);
        set_theme_mod(write, FOUR, "wp_classic_sidebars", kept)
            .await
            .unwrap();
        let read = super::classic_sidebars(write, FOUR).await.unwrap();
        let expected = vec![
            (key("zzz"), args(text("zzz"), "last")),
            (Key::Int(7), args(Value::Int(7), "seven")),
            (Key::Int(8), args(text("8"), "eight")),
        ];
        assert_eq!(read, expected);
        // PHP registers the kept ones first (`widgets_init` priority 1), the
        // theme's own after, over a kept one of the same id.
        let own = vec![(key("new"), text("new")), (Key::Int(7), text("own"))];
        let all = super::with_classic_sidebars(write, FOUR, own)
            .await
            .unwrap();
        let expected = vec![
            (key("zzz"), args(text("zzz"), "last")),
            (Key::Int(7), text("own")),
            (Key::Int(8), args(text("8"), "eight")),
            (key("new"), text("new")),
        ];
        assert_eq!(all, expected);
    })
    .await;
}

/// A block theme's kept sidebars join those the site registered, once
/// each; a classic theme's are not read.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_block_theme_registers_its_kept_sidebars() {
    for block_theme in [true, false] {
        rolled_back(async |write| {
            let zzz = Value::Array(vec![(key("id"), text("zzz"))]);
            let kept = Value::Array(vec![(Key::Int(0), zzz)]);
            set_theme_mod(write, FOUR, "wp_classic_sidebars", kept)
                .await
                .unwrap();
            let all: [(&str, &[&str]); 2] = [
                ("wp_inactive_widgets", &[]),
                ("somewhere-else", &["block-2"]),
            ];
            sidebars(write, &all).await;
            update_option(write, "theme_switched", &text(FIVE.0), None)
                .await
                .unwrap();
            let own = ["zzz".to_string()];
            let registered = Registered {
                menus: &[],
                sidebars: if block_theme { &own[..] } else { &[] },
                block_theme,
            };
            let switched = after_switch_theme(write, FOUR.0, FOUR.1, registered, None).await;
            assert!(switched.unwrap());
            let stored = get_option(write, "sidebars_widgets").await.unwrap();
            let inactive = stored.get_str("wp_inactive_widgets").unwrap();
            let inactive = inactive.as_array().unwrap();
            let moved = inactive
                .iter()
                .any(|(_, widget)| *widget == text("block-2"));
            // The one sidebar left is mapped to the one registered.
            let mapped = stored.get_str("zzz") == Some(&Value::Array(listed(&["block-2"])));
            assert_eq!(
                (mapped, moved),
                (block_theme, !block_theme),
                "{block_theme}"
            );
        })
        .await;
    }
}

/// Between classic themes: widgets and menu locations mapped by the phrases
/// their ids share, and back to a theme that kept its own.
#[tokio::test(flavor = "multi_thread")]
async fn classic_themes_map_menus_and_widgets_as_php_does() {
    let to_two = async |write: &mut Write<'_>, from: (&str, &str)| {
        switch_theme(write, CLASSIC_TWO, CLASSIC_TWO.0, from, None)
            .await
            .unwrap();
        next_load_of(write, CLASSIC_TWO, &two_menus(), &two_sidebars()).await;
    };
    let to_one = async |write: &mut Write<'_>, from: (&str, &str)| {
        switch_theme(write, CLASSIC, CLASSIC.0, from, None)
            .await
            .unwrap();
        next_load_of(write, CLASSIC, &[], &classic_sidebars()).await;
    };
    let setup = async |write: &mut Write<'_>| {
        widgets(write).await;
        to_one(write, FIVE).await;
        let all: [(&str, &[&str]); 5] = [
            ("wp_inactive_widgets", &["text-2"]),
            ("sidebar-1", &["block-2"]),
            ("primary-sidebar", &["block-3"]),
            ("left-bar", &["block-4"]),
            ("header", &["block-5"]),
        ];
        sidebars(write, &all).await;
        let menu = |name: &str, id: i64| (key(name), Value::Int(id));
        let locations = Value::Array(vec![
            menu("primary", 2),
            menu("menu-2", 3),
            menu("header-top", 4),
            menu("social", 0),
            menu("footer", 5),
        ]);
        set_theme_mod(write, CLASSIC, "nav_menu_locations", locations)
            .await
            .unwrap();
    };
    check_case(
        "admin-themes-classic-to-classic",
        setup,
        async |write, ()| {
            to_two(write, CLASSIC).await;
        },
    )
    .await;
    let setup = async |write: &mut Write<'_>| {
        kept_widgets(write).await;
        switch_theme(write, CLASSIC_TWO, CLASSIC_TWO.0, FIVE, None)
            .await
            .unwrap();
        next_load_of(write, CLASSIC_TWO, &two_menus(), &two_sidebars()).await;
        let locations = Value::Array(vec![(key("main-menu"), Value::Int(2))]);
        set_theme_mod(write, CLASSIC_TWO, "nav_menu_locations", locations)
            .await
            .unwrap();
        to_one(write, CLASSIC_TWO).await;
    };
    check_case("admin-themes-classic-back", setup, async |write, ()| {
        to_two(write, CLASSIC).await;
    })
    .await;
}

/// `wp_map_nav_menu_locations()` past the cases the oracle records: one
/// location each way, and a location of a theme registering none.
#[test]
fn menu_locations_map_as_php_maps_them() {
    let entry = |name: &str, id: i64| {
        (
            Key::from_php_string(name.as_bytes().to_vec()),
            Value::Int(id),
        )
    };
    let keys = |names: &[&str]| {
        names
            .iter()
            .map(|name| Key::from_php_string(name.as_bytes().to_vec()))
            .collect::<Vec<_>>()
    };
    // Just one location each: mapped whatever its name.
    let one = map_nav_menu_locations(vec![], vec![entry("anything", 4)], &keys(&["else"]));
    assert_eq!(one, vec![entry("else", 4)]);
    // None left over once the same names are mapped.
    let same = map_nav_menu_locations(
        vec![entry("gone", 1), entry("a", 9)],
        vec![entry("a", 2), entry("b", 3)],
        &keys(&["a", "b"]),
    );
    assert_eq!(same, vec![entry("a", 2), entry("b", 3)]);
    // A matching location without a menu maps nothing, nor does another
    // location's menu in its place.
    let empty = map_nav_menu_locations(
        vec![],
        vec![entry("zzz", 9), entry("header-top", 0)],
        &keys(&["main-menu"]),
    );
    assert_eq!(empty, vec![]);
    // Nothing to map.
    assert_eq!(
        map_nav_menu_locations(vec![entry("a", 1)], vec![], &keys(&["a"])),
        vec![entry("a", 1)]
    );
}

/// Menu locations kept as something other than an array are not ported.
#[tokio::test(flavor = "multi_thread")]
async fn odd_menu_locations_are_refused() {
    rolled_back(async |write| {
        update_option(write, "theme_switch_menu_locations", &text("x"), None)
            .await
            .unwrap();
        update_option(write, "theme_switched", &text("twentytwentyfive"), None)
            .await
            .unwrap();
        let refused = after_switch_theme(write, FIVE.0, FIVE.1, Registered::default(), None).await;
        assert!(matches!(refused, Err(Error::Unported(_))));
    })
    .await;
}

/// Widgets as `wp_map_sidebars_widgets()` lists them: `ids` in order.
fn listed(ids: &[&str]) -> Widgets {
    ids.iter()
        .zip(0..)
        .map(|(id, at)| (Key::Int(at), text(id)))
        .collect()
}

fn ids(names: &[&str]) -> Vec<Vec<u8>> {
    names.iter().map(|name| name.as_bytes().to_vec()).collect()
}

/// `wp_map_sidebars_widgets()` past the cases the oracle records: one
/// sidebar each way, a numbered sidebar matched by the groups, and the
/// sidebars the theme had brought back over what was mapped.
#[test]
fn sidebars_map_as_php_maps_them() {
    let inactive = key("wp_inactive_widgets");
    // One sidebar each way: mapped whatever its name, orphans made inactive.
    let one = map_sidebars_widgets(
        vec![
            (inactive.clone(), listed(&["a"])),
            (key("orphaned_widgets_1"), listed(&["o"])),
            (key("old"), listed(&["b"])),
        ],
        &[key("x")],
        None,
        &[],
    );
    let expected = vec![
        (inactive.clone(), listed(&["a", "o"])),
        (key("x"), listed(&["b"])),
    ];
    assert_eq!(one, expected);
    // A numbered sidebar matches no group; `footer-area` takes `sidebar-2`'s.
    let grouped = map_sidebars_widgets(
        vec![
            (key("sidebar-2"), listed(&["c"])),
            (key("misc"), listed(&["d"])),
        ],
        &[Key::Int(7), key("footer-area")],
        None,
        &[],
    );
    let expected = vec![
        (inactive.clone(), listed(&["d"])),
        (Key::Int(7), Widgets::new()),
        (key("footer-area"), listed(&["c"])),
    ];
    assert_eq!(grouped, expected);
    // A theme registering the inactive sidebar keeps it in its place, and
    // sidebars matching nothing end there.
    let kept = map_sidebars_widgets(
        vec![(key("qq"), listed(&["b"])), (key("kk"), listed(&["c"]))],
        &[inactive.clone(), key("zz")],
        None,
        &[],
    );
    let expected = vec![
        (inactive.clone(), listed(&["b", "c"])),
        (key("zz"), Widgets::new()),
    ];
    assert_eq!(kept, expected);
    // What the theme had: an inactive widget it used made active again, a
    // widget now shown elsewhere left there, a numbered sidebar renumbered.
    let previous = Value::Array(vec![
        (key("s2"), Value::Array(listed(&["w1", "w3", "w4"]))),
        (key("s1"), Value::Array(listed(&["w9"]))),
        (key("orphaned_widgets_1"), Value::Array(listed(&["w5"]))),
        (key("e"), Value::Array(Vec::new())),
        (Key::Int(4), Value::Array(listed(&["w6"]))),
    ]);
    let restored = map_sidebars_widgets(
        vec![
            (inactive.clone(), listed(&["w1", "w2"])),
            (key("s1"), listed(&["w3"])),
        ],
        &[key("s1"), key("s3")],
        Some(&previous),
        &ids(&["w1", "w2", "w3", "w4", "w6", "w9"]),
    );
    let expected = vec![
        (inactive, vec![(Key::Int(1), text("w2"))]),
        (key("s1"), listed(&["w3"])),
        (key("s3"), Widgets::new()),
        (
            key("s2"),
            vec![(Key::Int(0), text("w1")), (Key::Int(2), text("w4"))],
        ),
        (Key::Int(0), listed(&["w6"])),
    ];
    assert_eq!(restored, expected);
}

/// A sidebar that is not a list is cleared; only a registered one with
/// widgets also leaves the theme's earlier sidebars, and only where they are
/// a list.
#[test]
fn sidebars_that_are_not_lists_are_cleared() {
    let mut previous = Some(Value::Array(vec![
        (key("s1"), Value::Array(listed(&["w1"]))),
        (key("s2"), Value::Array(listed(&["w2"]))),
    ]));
    let lists = mapped_lists(
        vec![
            (key("s1"), text("w1")),
            (key("s2"), text("")),
            (key("gone"), text("w3")),
            (key("orphaned_widgets_1"), text("w4")),
        ],
        &[key("s1"), key("s2")],
        &mut previous,
    );
    let expected = vec![
        (key("s1"), Widgets::new()),
        (key("s2"), Widgets::new()),
        (key("gone"), Widgets::new()),
        (key("orphaned_widgets_1"), vec![(Key::Int(0), text("w4"))]),
    ];
    assert_eq!(lists, expected);
    let kept = Value::Array(vec![(key("s2"), Value::Array(listed(&["w2"])))]);
    assert_eq!(previous, Some(kept));
    for mut previous in [None, Some(text("s1"))] {
        let was = previous.clone();
        let lists = mapped_lists(vec![(key("s1"), text("w1"))], &[key("s1")], &mut previous);
        assert_eq!(lists, vec![(key("s1"), Widgets::new())]);
        assert_eq!(previous, was);
    }
}

/// Sidebars already the ones the theme registered, or none, are left as
/// they are by `retrieve_widgets()`, the widgets they lack not gathered.
#[tokio::test(flavor = "multi_thread")]
async fn sidebars_already_registered_are_left_alone() {
    for all in [&[("sidebar-1", &["block-2"][..])][..], &[]] {
        rolled_back(async |write| {
            sidebars(write, all).await;
            update_option(write, "theme_switched", &text(FIVE.0), None)
                .await
                .unwrap();
            let before = get_option(write, "sidebars_widgets").await.unwrap();
            next_load_of(write, CLASSIC, &[], &classic_sidebars()).await;
            let after = get_option(write, "sidebars_widgets").await.unwrap();
            assert_eq!(after, before);
        })
        .await;
    }
}

/// Answers `widget_type()` for the class `promo`, the one an extension
/// registered.
struct Promo;

impl hyscribe_model::hooks::Dispatch for Promo {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn widget_type(&self, id_base: &str) -> Option<hyscribe_model::hooks::ExtWidget> {
        (id_base == "promo").then(|| hyscribe_model::hooks::ExtWidget {
            id_base: "promo".into(),
            name: "Promo".into(),
            class_name: "widget_promo".into(),
            description: String::new(),
        })
    }
}

/// A widget class an extension registered counts as registered: its
/// instances stay in their sidebars where `retrieve_widgets()` removes the
/// unregistered ones, and an option no class is registered for does not.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_widgets_are_registered() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Promo);
    rolled_back(async |write| {
        let kept = Value::Array(vec![(Key::Int(2), Value::Array(Vec::new()))]);
        update_option(write, "widget_promo", &kept, None)
            .await
            .unwrap();
        update_option(write, "widget_other", &kept, None)
            .await
            .unwrap();
        let ids = |widgets: &[RegisteredWidget]| -> Vec<String> {
            widgets
                .iter()
                .map(|widget| String::from_utf8_lossy(&widget.id).into_owned())
                .collect()
        };
        let without = registered_widgets(write).await.unwrap();
        assert!(!ids(&without).contains(&"promo-2".to_string()));
        let sidebar = Key::String(b"sidebar-1".to_vec());
        let listed = Value::Array(vec![
            (Key::Int(0), text("promo-2")),
            (Key::Int(1), text("promo-9")),
            (Key::Int(2), text("other-2")),
        ]);
        let stored = vec![(sidebar.clone(), listed)];
        let (registered, left) = hyscribe_model::hooks::within(Some(dispatch), async {
            let registered = registered_widgets(write).await.unwrap();
            let left = retrieve_widgets(write, FIVE, &[sidebar], stored, false).await;
            (registered, left.unwrap())
        })
        .await;
        let found = ids(&registered);
        assert!(found.contains(&"promo-2".to_string()));
        assert!(!found.contains(&"promo-9".to_string()));
        assert!(!found.contains(&"other-2".to_string()));
        let widgets = left[0].1.as_array().unwrap();
        assert_eq!(widgets, [(Key::Int(0), text("promo-2"))]);
    })
    .await;
}

/// A read of an extension's widget option that fails ends the listing with
/// the database's error.
#[tokio::test(flavor = "multi_thread")]
async fn listing_an_extension_s_widgets_fails_with_the_database() {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Promo);
    fails_at_each_step(
        async |write| {
            let kept = Value::Array(vec![(Key::Int(2), Value::Array(Vec::new()))]);
            update_option(write, "widget_promo", &kept, None)
                .await
                .unwrap();
        },
        async |write, ()| {
            let dispatch = dispatch.clone();
            let widgets =
                hyscribe_model::hooks::within(Some(dispatch), registered_widgets(write)).await?;
            assert!(
                widgets
                    .iter()
                    .any(|widget| widget.id.as_slice() == b"promo-2")
            );
            Ok(())
        },
    )
    .await;
}

/// The calls an extension's callbacks on the theme switch actions got.
#[derive(Default)]
struct Switches(std::sync::Mutex<Vec<(String, Vec<Value>)>>);

impl hyscribe_model::hooks::Dispatch for Switches {
    fn attached(&self, hook: &str) -> bool {
        matches!(hook, "switch_theme" | "after_switch_theme")
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, args: &[Value]) {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push((hook.to_string(), args.to_vec()));
    }
}

/// `switch_theme` is handed the new theme's name, and the new and old
/// themes as their stylesheet and name; `after_switch_theme` on the next
/// load the old theme's name and the old theme.
#[tokio::test(flavor = "multi_thread")]
async fn extensions_hear_the_switch_and_the_next_load() {
    let seen = std::sync::Arc::new(Switches::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        base(write).await;
        hyscribe_model::hooks::within(Some(dispatch), async {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            assert!(
                after_switch_theme(write, FOUR.0, FOUR.1, Registered::default(), Some(FIVE.1))
                    .await
                    .unwrap()
            );
        })
        .await;
    })
    .await;
    let calls = seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let theme = |(stylesheet, name): (&str, &str)| {
        Value::Array(vec![
            (Key::String(b"stylesheet".to_vec()), text(stylesheet)),
            (Key::String(b"name".to_vec()), text(name)),
        ])
    };
    assert_eq!(calls[0].0, "switch_theme");
    assert_eq!(calls[0].1, [text(FOUR.1), theme(FOUR), theme(FIVE)]);
    let after: Vec<_> = calls
        .iter()
        .filter(|c| c.0 == "after_switch_theme")
        .collect();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].1, [text(FIVE.1), theme(FIVE)]);
}

/// What PHP's callbacks on the theme switch actions are handed
/// (`reference/themes/switch-hooks-golden.sh`), as `hook<TAB>JSON` lines of
/// a case.
fn switch_golden(case: &str) -> Vec<String> {
    let golden = include_str!("../../tests/golden/switch-hooks.tsv");
    let prefix = format!("{case}\t");
    let rows = golden.lines().filter_map(|line| line.strip_prefix(&prefix));
    rows.map(str::to_string).collect()
}

/// The lines of `calls`, as the golden has them.
fn switch_lines(calls: &[(String, Vec<Value>)]) -> Vec<String> {
    calls
        .iter()
        .map(|(hook, args)| {
            let args = Value::Array(
                args.iter()
                    .enumerate()
                    .map(|(at, arg)| (Key::Int(at as i64), arg.clone()))
                    .collect(),
            );
            let json = hyscribe_phpser::json_encode(&args).unwrap();
            format!("{hook}\t{}", String::from_utf8(json).unwrap())
        })
        .collect()
}

/// The switch actions are handed what PHP hands them: after a switch, and on
/// the next load.
#[tokio::test(flavor = "multi_thread")]
async fn the_switch_actions_are_handed_what_php_hands_them() {
    let seen = std::sync::Arc::new(Switches::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        base(write).await;
        hyscribe_model::hooks::within(Some(dispatch), async {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            let after =
                after_switch_theme(write, FOUR.0, FOUR.1, Registered::default(), Some(FIVE.1));
            assert!(after.await.unwrap());
        })
        .await;
    })
    .await;
    let calls = seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(switch_lines(&calls), switch_golden("switch"));
}

/// Counts the actions no callback is attached to.
#[derive(Default)]
struct Counting(std::sync::Mutex<Vec<String>>);

impl hyscribe_model::hooks::Dispatch for Counting {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn counted(&self, hook: &str, _: &[Value]) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(hook.to_string());
    }
}

/// A switch and a next load with no callback on the actions count each
/// action once, though the later one is told in two parts.
#[tokio::test(flavor = "multi_thread")]
async fn unattached_switch_actions_are_counted_once() {
    let seen = std::sync::Arc::new(Counting::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = seen.clone();
    rolled_back(async |write| {
        base(write).await;
        hyscribe_model::hooks::within(Some(dispatch), async {
            switch_theme(write, FOUR, FOUR.0, FIVE, Some(Value::Array(Vec::new())))
                .await
                .unwrap();
            after_switch_theme(write, FOUR.0, FOUR.1, Registered::default(), None)
                .await
                .unwrap();
        })
        .await;
    })
    .await;
    let counted = seen.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    assert_eq!(counted, ["switch_theme", "after_switch_theme"]);
}

/// `remove_theme_mod()` drops the one mod, leaves the others, does nothing
/// for a mod that is not set, and deletes the theme's option when none is
/// left.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_mod_is_removed_as_php_removes_it() {
    rolled_back(async |write| {
        let mods = async |write: &mut Write<'_>| {
            get_option(write, "theme_mods_twentytwentyfive")
                .await
                .unwrap()
        };
        delete_option(write, "theme_mods_twentytwentyfive")
            .await
            .unwrap();
        remove_theme_mod(write, FIVE, "ghost").await.unwrap();
        assert_eq!(mods(write).await, Value::Bool(false));
        set_theme_mod(write, FIVE, "keep", Value::Int(1))
            .await
            .unwrap();
        set_theme_mod(write, FIVE, "drop", Value::Int(2))
            .await
            .unwrap();
        remove_theme_mod(write, FIVE, "drop").await.unwrap();
        let kept = Value::Array(vec![(key("keep"), Value::Int(1))]);
        assert_eq!(mods(write).await, kept);
        remove_theme_mod(write, FIVE, "keep").await.unwrap();
        assert_eq!(mods(write).await, Value::Bool(false));
    })
    .await;
    fails_at_each_step(
        async |write: &mut Write<'_>| {
            let set = set_theme_mod(write, FIVE, "drop", Value::Int(2)).await;
            set.unwrap();
        },
        async |write, ()| remove_theme_mod(write, FIVE, "drop").await,
    )
    .await;
}
