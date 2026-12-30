// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Float, Key};

use super::*;
use crate::tests::{check, fails_at_each_step, rolled_back, text};

fn list(items: &[Value]) -> Value {
    let items = items.iter().enumerate();
    Value::Array(
        items
            .map(|(i, v)| (Key::Int(i as i64), v.clone()))
            .collect(),
    )
}

fn entries(items: &[(&str, Value)]) -> Value {
    let items = items.iter();
    Value::Array(
        items
            .map(|(k, v)| (Key::String(k.as_bytes().to_vec()), v.clone()))
            .collect(),
    )
}

#[tokio::test]
async fn updates_an_option() {
    check(
        "update-option",
        async |_| (),
        async |write, ()| {
            let renamed = update_option(write, "blogname", &text("A renamed site"), None).await;
            assert!(renamed.unwrap());
        },
    )
    .await;
}

#[tokio::test]
async fn adds_options() {
    check(
        "option-add",
        async |_| (),
        async |write, ()| {
            let mut add = async |name, value: Value, autoload| {
                add_option(write, name, &value, autoload).await.unwrap()
            };
            assert!(add("oracle_text", text("A value"), None).await);
            assert!(add("  oracle_trimmed  ", Value::Int(2), None).await);
            let nested = list(&[
                Value::Bool(true),
                Value::Null,
                Value::Float(Float::from_f64(1.5)),
            ]);
            let value = entries(&[("a", Value::Int(1)), ("b", nested)]);
            assert!(add("oracle_list", value, Some(Autoload::Off)).await);
            assert!(add("oracle_yes", text("x"), Some(Autoload::On)).await);
            assert!(add("oracle_no", text("x"), Some(Autoload::Off)).await);
            assert!(add("oracle_true", text("x"), Some(Autoload::On)).await);
            assert!(
                add(
                    "oracle_serialized",
                    text("a:1:{i:0;i:1;}"),
                    Some(Autoload::Auto)
                )
                .await
            );
            assert!(!add("blogname", text("Not added"), None).await);
            assert!(!add("", text("Not added"), None).await);
        },
    )
    .await;
}

/// An option an extension registered with a default has it while it is not
/// stored: an update to it writes nothing, any other adds the row.
#[tokio::test]
async fn a_registered_default_is_the_missing_option_s_value() {
    check(
        "option-default",
        async |_| (),
        async |write, ()| {
            let default = entries(&[("default", text("given"))]);
            let names = ["oracle_missing", "oracle_changed", "oracle_stored"];
            let settings = names.map(|name| (name.to_string(), default.clone()));
            let request = hyscribe_testkit::hooks::settings(settings.to_vec());
            let run = async {
                let [missing, changed, stored] = names;
                let read = get_option(write, missing).await.unwrap();
                assert_eq!(read, text("given"));
                let same = update_option(write, missing, &text("given"), None).await;
                assert!(!same.unwrap());
                let other = update_option(write, changed, &text("other"), None).await;
                assert!(other.unwrap());
                let added = add_option(write, stored, &text("given"), None).await;
                assert!(added.unwrap());
                let off = Some(Autoload::Off);
                let later = update_option(write, stored, &text("later"), off).await;
                assert!(later.unwrap());
                let refused = add_option(write, stored, &text("refused"), None).await;
                assert!(!refused.unwrap());
                assert!(!delete_option(write, missing).await.unwrap());
                assert_eq!(
                    get_option(write, "oracle_none").await.unwrap(),
                    Value::Bool(false)
                );
            };
            hyscribe_model::hooks::within(Some(request), run).await;
        },
    )
    .await;
}

#[tokio::test]
async fn updates_options() {
    let setup = async |write: &mut Write<'_>| {
        assert!(
            add_option(write, "oracle_off", &text("one"), None)
                .await
                .unwrap()
        );
        for (name, value) in [
            ("oracle_same", &b"one"[..]),
            ("oracle_auto", b"one"),
            ("oracle_large", b"one"),
            ("oracle_false", b"b:0;"),
        ] {
            write.add_option(name, value, "auto-on").await.unwrap();
        }
        write
            .update_option("siteurl", b"http://127.0.0.1:8081/")
            .await
            .unwrap();
        write.update_option("home", b"").await.unwrap();
    };
    check("option-update", setup, async |write, ()| {
        let mut update = async |name, value: Value, autoload| {
            update_option(write, name, &value, autoload).await.unwrap()
        };
        assert!(!update("oracle_same", text("one"), None).await);
        assert!(update("oracle_auto", list(&[text("x")]), None).await);
        let large = Value::String(vec![b'x'; 150_001]);
        assert!(update("oracle_large", large, None).await);
        assert!(update("oracle_off", text("two"), Some(Autoload::Off)).await);
        assert!(update("oracle_missing", text("new"), None).await);
        assert!(update("oracle_false", text("set"), None).await);
        assert!(!update("siteurl", text("http://127.0.0.1:8081"), None).await);
        assert!(!update("home", text("http://127.0.0.1:8081"), None).await);
    })
    .await;
}

#[tokio::test]
async fn deletes_options() {
    check(
        "option-delete",
        async |_| (),
        async |write, ()| {
            assert!(delete_option(write, "blogdescription").await.unwrap());
            assert!(!delete_option(write, "oracle_none").await.unwrap());
        },
    )
    .await;
}

/// The expiry stored for `name`, less the time now.
async fn lifetime(write: &mut Write<'_>, name: &str) -> i64 {
    let raw = write.option_value(name).await.unwrap().unwrap();
    stored(&raw).to_int() - now()
}

#[tokio::test]
async fn sets_transients() {
    check(
        "transient-set",
        async |_| (),
        async |write, ()| {
            assert!(set_transient(write, "oracle", &text("v"), 0).await.unwrap());
            let value = list(&[Value::Int(1)]);
            assert!(
                set_transient(write, "oracle_expiring", &value, 3600)
                    .await
                    .unwrap()
            );
            let expiry = lifetime(write, "_transient_timeout_oracle_expiring").await;
            assert!((3599..=3600).contains(&expiry), "{expiry}");
        },
    )
    .await;
}

#[tokio::test]
async fn updates_transients() {
    let setup = async |write: &mut Write<'_>| {
        set_transient(write, "oracle_a", &text("one"), 0)
            .await
            .unwrap();
        set_transient(write, "oracle_b", &text("one"), 3600)
            .await
            .unwrap();
        set_transient(write, "oracle_c", &text("one"), 0)
            .await
            .unwrap();
    };
    check("transient-update", setup, async |write, ()| {
        assert!(
            set_transient(write, "oracle_a", &text("two"), 0)
                .await
                .unwrap()
        );
        assert!(
            set_transient(write, "oracle_b", &text("two"), 7200)
                .await
                .unwrap()
        );
        assert!(
            set_transient(write, "oracle_c", &text("two"), 60)
                .await
                .unwrap()
        );
        for (name, expected) in [
            ("_transient_timeout_oracle_b", 7200),
            ("_transient_timeout_oracle_c", 60),
        ] {
            let expiry = lifetime(write, name).await;
            assert!(
                (expected - 1..=expected).contains(&expiry),
                "{name}: {expiry}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn sets_site_transients() {
    let setup = async |write: &mut Write<'_>| {
        set_site_transient(write, "oracle_kept", &text("one"), 3600)
            .await
            .unwrap();
        set_site_transient(write, "oracle_lasting", &text("one"), 0)
            .await
            .unwrap();
    };
    check("site-transient-set", setup, async |write, ()| {
        let mut set = async |name, value, expiration| {
            set_site_transient(write, name, &text(value), expiration)
                .await
                .unwrap()
        };
        assert!(set("oracle_new", "<html>a page</html>", 3600).await);
        assert!(set("oracle_plain", "a:1:{i:0;i:1;}", 0).await);
        assert!(set("oracle_kept", "two", 7200).await);
        assert!(set("oracle_lasting", "two", 0).await);
        let expiry = lifetime(write, "_site_transient_timeout_oracle_kept").await;
        assert!((7199..=7200).contains(&expiry), "{expiry}");
    })
    .await;
}

#[tokio::test]
async fn expires_site_transients() {
    let setup = async |write: &mut Write<'_>| {
        for name in ["oracle_old", "oracle_fresh"] {
            set_site_transient(
                write,
                name,
                &text(name.strip_prefix("oracle_").unwrap()),
                3600,
            )
            .await
            .unwrap();
        }
        let past = Value::Int(now() - 10);
        let off = Some(Autoload::Off);
        update_option(write, "_site_transient_timeout_oracle_old", &past, off)
            .await
            .unwrap();
        add_option(write, "_site_transient_timeout_oracle_lone", &past, off)
            .await
            .unwrap();
    };
    check("site-transient-expired", setup, async |write, ()| {
        expire_site_transient(write, "oracle_old").await.unwrap();
        expire_site_transient(write, "oracle_lone").await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn deletes_transients() {
    let setup = async |write: &mut Write<'_>| {
        set_transient(write, "oracle_a", &text("one"), 0)
            .await
            .unwrap();
        set_transient(write, "oracle_b", &text("one"), 3600)
            .await
            .unwrap();
    };
    check("transient-delete", setup, async |write, ()| {
        assert!(delete_transient(write, "oracle_a").await.unwrap());
        assert!(delete_transient(write, "oracle_b").await.unwrap());
        assert!(!delete_transient(write, "oracle_none").await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn expires_transients() {
    let setup = async |write: &mut Write<'_>| {
        for name in ["oracle_old", "oracle_fresh"] {
            let value = text(name.strip_prefix("oracle_").unwrap());
            set_transient(write, name, &value, 3600).await.unwrap();
        }
        set_transient(write, "oracle_kept", &text("kept"), 0)
            .await
            .unwrap();
        let past = Value::Int(now() - 10);
        let off = Some(Autoload::Off);
        update_option(write, "_transient_timeout_oracle_old", &past, None)
            .await
            .unwrap();
        for name in ["oracle_lone", "oracle_kept"] {
            let timeout = format!("_transient_timeout_{name}");
            add_option(write, &timeout, &past, off).await.unwrap();
        }
    };
    check("transient-expired", setup, async |write, ()| {
        let mut get = async |name| Read::Action(write).transient(name, false).await.unwrap();
        assert_eq!(get("oracle_old").await, Value::Bool(false));
        assert_eq!(get("oracle_fresh").await, text("fresh"));
        assert_eq!(get("oracle_lone").await, Value::Bool(false));
        assert_eq!(get("oracle_kept").await, text("kept"));
    })
    .await;
}

/// A timeout of this very second has not passed yet, as `$timeout <
/// time()` says; tried again if the second turns meanwhile.
#[tokio::test]
async fn a_timeout_of_now_is_not_past() {
    rolled_back(async |write| {
        loop {
            let at = now();
            let timeout = Value::Int(at);
            let off = Some(Autoload::Off);
            update_option(write, "_transient_oracle_now", &text("v"), off)
                .await
                .unwrap();
            update_option(write, "_transient_timeout_oracle_now", &timeout, off)
                .await
                .unwrap();
            let value = Read::Action(write)
                .transient("oracle_now", false)
                .await
                .unwrap();
            if now() == at {
                assert_eq!(value, text("v"));
                break;
            }
        }
    })
    .await;
}

/// A peek answers as the getters do and deletes nothing, over a writer and a
/// read session alike: a timeout past hides a transient unless it is
/// autoloaded or WordPress's own, and one stored as `false` is none.
#[tokio::test]
async fn peeks_transients_as_the_getters_answer() {
    use hyscribe_config::{Database, Mode};

    let _saves = crate::tests::SAVES.lock().await;
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let writer = hyscribe_db::Writer::open(&db, Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    let past = Value::Int(now() - 10);
    for (name, expiration) in [("fresh", 3600), ("gone", -60), ("kept", 0), ("falsy", 3600)] {
        set_transient(&mut write, name, &text("v"), expiration)
            .await
            .unwrap();
    }
    add_option(
        &mut write,
        "_transient_timeout_kept",
        &past,
        Some(Autoload::Off),
    )
    .await
    .unwrap();
    // Stored by a writer outside WordPress: a serialized `false`.
    write
        .update_option("_transient_timeout_falsy", b"b:0;")
        .await
        .unwrap();
    for (name, expiration) in [("fresh", 3600), ("gone", -60), ("update_plugins", -60)] {
        set_site_transient(&mut write, name, &text("v"), expiration)
            .await
            .unwrap();
    }
    write.commit().await.unwrap();
    let reads = hyscribe_db::Db::connect(&db).await.unwrap();
    let mut write = writer.begin().await.unwrap();
    let (v, none) = (text("v"), Value::Bool(false));
    let cases = [
        ("fresh", false, &v),
        ("gone", false, &none),
        ("kept", false, &v),
        ("falsy", false, &v),
        ("missing", false, &none),
        ("fresh", true, &v),
        ("gone", true, &none),
        ("update_plugins", true, &v),
        ("missing", true, &none),
    ];
    for (name, site, want) in cases {
        let by_write = peek_transient(&mut write, name, site).await.unwrap();
        assert_eq!(&by_write, want, "{name} {site}");
        let by_read = peek_transient_in(&reads, name, site).await.unwrap();
        let unexpired = unexpired_transient_in(&reads, name, site).await.unwrap();
        let kept = (name != "gone").then(|| want.clone());
        assert_eq!(unexpired, kept, "{name} {site}");
        assert_eq!(&by_read, want, "{name} {site} by a read session");
    }
    // A read session answers an expired transient as none and removes nothing.
    for site in [false, true] {
        let gone = Read::Shadow(&reads).transient("gone", site).await.unwrap();
        assert_eq!(gone, none, "{site}");
    }
    assert!(
        write
            .option_value("_transient_gone")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        write
            .option_value("_site_transient_gone")
            .await
            .unwrap()
            .is_some()
    );
}

#[tokio::test]
async fn deletes_and_keeps_site_transients() {
    let setup = async |write: &mut Write<'_>| {
        set_site_transient(write, "oracle_a", &text("one"), 0)
            .await
            .unwrap();
        set_site_transient(write, "oracle_b", &text("one"), 3600)
            .await
            .unwrap();
        let past = Value::Int(now() - 10);
        let off = Some(Autoload::Off);
        for name in ["update_core", "oracle_c"] {
            let option = format!("_site_transient_{name}");
            add_option(write, &option, &text("x"), off).await.unwrap();
            let timeout = format!("_site_transient_timeout_{name}");
            add_option(write, &timeout, &past, off).await.unwrap();
        }
    };
    check("site-transient-delete", setup, async |write, ()| {
        assert!(delete_site_transient(write, "oracle_a").await.unwrap());
        assert!(delete_site_transient(write, "oracle_b").await.unwrap());
        assert!(!delete_site_transient(write, "oracle_none").await.unwrap());
        let kept = Read::Action(write)
            .transient("update_core", true)
            .await
            .unwrap();
        assert_eq!(kept, text("x"));
        let gone = Read::Action(write)
            .transient("oracle_c", true)
            .await
            .unwrap();
        assert_eq!(gone, Value::Bool(false));
    })
    .await;
}

#[tokio::test]
async fn the_options_cache_names_are_refused() {
    rolled_back(async |write| {
        for name in ["alloptions", " notoptions "] {
            let value = text("x");
            let refused = [
                add_option(write, name, &value, None).await,
                update_option(write, name, &value, None).await,
                delete_option(write, name).await,
            ];
            for result in refused {
                assert!(matches!(result, Err(Error::Refused("protected option"))));
            }
        }
        assert!(!update_option(write, " 0 ", &text("x"), None).await.unwrap());
        // Only an empty home reads the site URL.
        let empty = get_option(write, "blogdescription").await.unwrap();
        assert_eq!(empty, text(""));
        assert!(!delete_option(write, "").await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn values_are_stored_as_php_stores_them() {
    let object = Value::Object {
        class: b"C".to_vec(),
        properties: Vec::new(),
    };
    assert_eq!(stored_bytes(&object), b"O:1:\"C\":0:{}");
    assert_eq!(stored_bytes(&text("b:1;")), b"s:4:\"b:1;\";");
    assert_eq!(stored_bytes(&text("plain")), b"plain");
    assert_eq!(stored_bytes(&Value::Bool(true)), b"1");
    assert_eq!(stored(b"a:1:{x}"), Value::Bool(false));
    assert_eq!(stored(b"i:5;"), Value::Int(5));
    assert_eq!(autoload_value(&[b'x'; 150_000], None), "auto");
    assert_eq!(
        autoload_value(&[b'x'; 150_001], Some(Autoload::Auto)),
        "auto-off"
    );
}

#[tokio::test]
async fn a_changed_autoload_alone_is_a_change() {
    rolled_back(async |write| {
        write.add_option("oracle_same", b"1", "auto").await.unwrap();
        // The values differ as PHP compares them, the stored bytes do not.
        let updated = update_option(write, "oracle_same", &Value::Int(1), None).await;
        assert!(!updated.unwrap());
        let updated = update_option(write, "oracle_same", &Value::Int(1), Some(Autoload::On));
        assert!(updated.await.unwrap());
        assert_eq!(
            write.option_autoload("oracle_same").await.unwrap().unwrap(),
            "on"
        );
    })
    .await;
}

/// `update_option()` without an `$autoload` keeps the flag of a row stored
/// with autoload off or no, as WordPress does, and evaluates an automatic
/// one again.
#[tokio::test]
async fn an_update_keeps_the_autoload_off_of_a_row() {
    rolled_back(async |write| {
        for (name, flag) in [("oracle_off", "off"), ("oracle_no", "no")] {
            write.add_option(name, b"1", flag).await.unwrap();
            let updated = update_option(write, name, &text("2"), None).await;
            assert!(updated.unwrap());
            assert_eq!(write.option_autoload(name).await.unwrap().unwrap(), flag);
        }
        write
            .add_option("oracle_auto", b"1", "auto-off")
            .await
            .unwrap();
        update_option(write, "oracle_auto", &text("2"), None)
            .await
            .unwrap();
        assert_eq!(
            write.option_autoload("oracle_auto").await.unwrap().unwrap(),
            "auto"
        );
    })
    .await;
}

mod meta;

#[tokio::test]
async fn options_return_each_database_error() {
    let setup = async |write: &mut Write<'_>| {
        write.update_option("home", b"").await.unwrap();
        set_transient(write, "oracle_a", &text("one"), 0)
            .await
            .unwrap();
        set_transient(write, "oracle_b", &text("one"), 60)
            .await
            .unwrap();
        let past = Value::Int(now() - 10);
        set_transient(write, "oracle_c", &text("one"), 60)
            .await
            .unwrap();
        update_option(write, "_transient_timeout_oracle_c", &past, None)
            .await
            .unwrap();
        set_site_transient(write, "oracle_e", &text("one"), 60)
            .await
            .unwrap();
        update_option(write, "_site_transient_timeout_oracle_e", &past, None)
            .await
            .unwrap();
    };
    fails_at_each_step(setup, async |write, ()| {
        Read::Action(write).transient("oracle_c", false).await?;
        Read::Action(write).transient("oracle_a", false).await?;
        Read::Action(write).transient("oracle_e", true).await?;
        update_option(write, "home", &text("http://127.0.0.1:8081"), None).await?;
        add_option(write, "oracle_new", &text("one"), None).await?;
        update_option(write, "oracle_new", &text("two"), None).await?;
        update_option(write, "oracle_new", &text("three"), Some(Autoload::On)).await?;
        update_option(write, "oracle_missing", &text("one"), None).await?;
        delete_option(write, "oracle_new").await?;
        set_transient(write, "oracle_n", &text("one"), 60).await?;
        set_transient(write, "oracle_a", &text("two"), 60).await?;
        set_transient(write, "oracle_b", &text("two"), 60).await?;
        delete_transient(write, "oracle_b").await?;
        set_site_transient(write, "oracle_s", &text("one"), 60).await?;
        set_site_transient(write, "oracle_s", &text("two"), 60).await?;
        expire_site_transient(write, "oracle_s").await?;
        set_site_transient(write, "oracle_t", &text("one"), 60).await?;
        Read::Action(write).transient("oracle_t", true).await?;
        delete_site_transient(write, "oracle_t").await?;
        Ok(())
    })
    .await;
}

/// The `settings_errors` transient a save keeps.
async fn kept(write: &mut Write<'_>) {
    let saved = entries(&[
        ("setting", text("general")),
        ("code", text("settings_updated")),
        ("message", text("Settings saved.")),
        ("type", text("success")),
    ]);
    set_transient(write, "settings_errors", &list(&[saved]), 30)
        .await
        .unwrap();
}

/// The screen a save sends back deletes the notices it shows, and an
/// expired transient, even an empty one; an empty one still current, or
/// one with no timeout, is left as it is.
#[tokio::test]
async fn shown_settings_errors_are_deleted() {
    check("admin-options-notice-shown", kept, async |write, ()| {
        settings_errors_shown(write, now()).await.unwrap();
    })
    .await;
    let expired = async |write: &mut Write<'_>| {
        kept(write).await;
        let past = Value::Int(now() - 60);
        update_option(write, "_transient_timeout_settings_errors", &past, None)
            .await
            .unwrap();
    };
    check(
        "admin-options-notice-expired",
        expired,
        async |write, ()| {
            settings_errors_shown(write, now()).await.unwrap();
        },
    )
    .await;
    // An empty list, whose timeout is `at`, shown at `now`: whether it is left.
    let left = async |write: &mut Write<'_>, at: Option<i64>, now: i64| {
        set_transient(write, "settings_errors", &list(&[]), 30)
            .await
            .unwrap();
        let timeout = "_transient_timeout_settings_errors";
        match at {
            Some(at) => {
                update_option(write, timeout, &Value::Int(at), None)
                    .await
                    .unwrap();
            }
            None => {
                delete_option(write, timeout).await.unwrap();
            }
        }
        settings_errors_shown(write, now).await.unwrap();
        let left = write
            .option_value("_transient_settings_errors")
            .await
            .unwrap();
        delete_option(write, "_transient_settings_errors")
            .await
            .unwrap();
        left.is_some()
    };
    rolled_back(async |write| {
        settings_errors_shown(write, 100).await.unwrap();
        assert!(left(write, Some(100), 100).await);
        assert!(!left(write, Some(99), 100).await);
        assert!(left(write, None, 100).await);
    })
    .await;
    let shown = async |write: &mut Write<'_>, ()| settings_errors_shown(write, now()).await;
    fails_at_each_step(kept, shown).await;
    fails_at_each_step(expired, shown).await;
}

/// A user option is the user's meta under the table prefix, else their
/// global one; `false` for neither and for no such user.
#[tokio::test]
async fn user_options_read_the_site_s_own_first() {
    rolled_back(async |write| {
        let got = async |write: &mut Write<'_>, user| {
            Read::Action(write).get_user_option(user, "ext_seen").await
        };
        assert_eq!(got(write, 1).await.unwrap(), Value::Bool(false));
        assert!(
            update_user_option(write, 1, ("ext_seen", &text("all")), true)
                .await
                .unwrap()
        );
        assert_eq!(got(write, 1).await.unwrap(), text("all"));
        assert!(
            update_user_option(write, 1, ("ext_seen", &text("site")), false)
                .await
                .unwrap()
        );
        assert!(
            !update_user_option(write, 1, ("ext_seen", &text("site")), false)
                .await
                .unwrap()
        );
        assert_eq!(got(write, 1).await.unwrap(), text("site"));
        let prefixed = get_metadata(write, Meta::User, 1, "wp_ext_seen")
            .await
            .unwrap();
        assert_eq!(prefixed, [text("site")]);
        write
            .add_meta(Meta::User, 999_999, "wp_ext_seen", Some(b"orphan"))
            .await
            .unwrap();
        assert_eq!(got(write, 999_999).await.unwrap(), Value::Bool(false));
        assert!(
            !update_user_option(write, 0, ("ext_seen", &text("x")), false)
                .await
                .unwrap()
        );
    })
    .await;
    fails_at_each_step(
        async |_| (),
        async |write, ()| {
            update_user_option(write, 1, ("ext_seen", &text("a")), false).await?;
            Read::Action(write).get_user_option(1, "ext_seen").await?;
            Ok(())
        },
    )
    .await;
}

/// Reading a transient's options fails with the database's error, from a
/// write at every step and from a read session over tables that are not
/// there.
#[tokio::test]
async fn peeking_a_transient_ends_with_the_databases_error() {
    crate::tests::fails_at_each_step(
        async |_: &mut Write<'_>| (),
        async |write, ()| peek_transient(write, "fresh", false).await.map(drop),
    )
    .await;
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let reads = hyscribe_db::Db::connect(&config).await.unwrap();
    assert!(peek_transient_in(&reads, "fresh", false).await.is_err());
    let failed = unexpired_transient_in(&reads, "fresh", false).await;
    assert!(failed.is_err());
}

/// Shadow mode reads the configured `home` and `siteurl` addresses instead
/// of the database rows, matching primary mode.
#[tokio::test]
async fn shadow_reads_configured_addresses() {
    let config = hyscribe_testkit::fixture_database();
    let plain = hyscribe_db::Db::connect(&config).await.unwrap();
    let urls = vec![
        ("home", "http://home.test".to_string()),
        ("siteurl", "http://site.test".to_string()),
    ];
    let configured = plain.clone().with_urls(urls);
    let mut read = Read::Shadow(&configured);
    assert_eq!(
        read.get_option("home").await.unwrap(),
        text("http://home.test")
    );
    assert_eq!(
        read.get_option("siteurl").await.unwrap(),
        text("http://site.test")
    );
    assert_eq!(
        read.get_option("blogname").await.unwrap(),
        text("HyScribe Default Install")
    );
    assert_eq!(
        Read::Shadow(&plain).get_option("home").await.unwrap(),
        text("http://default-install.test")
    );
}

/// Deletes the option its first `delete_option` action names, as a callback
/// that removes the row before the write does.
struct Racing(std::sync::atomic::AtomicBool);

impl hyscribe_model::hooks::Dispatch for Racing {
    fn attached(&self, hook: &str) -> bool {
        hook == "delete_option"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, args: &[Value]) {
        use crate::actions::{Job, run_in_firing_write};
        use std::sync::atomic::Ordering;

        if self.0.swap(true, Ordering::SeqCst) {
            return;
        }
        let name = String::from_utf8_lossy(args[0].as_bytes().unwrap()).into_owned();
        let job: Job = Box::new(move |write| {
            Box::pin(async move {
                assert!(delete_option(write, &name).await.unwrap());
            })
        });
        assert!(run_in_firing_write(job).is_ok());
    }
}

/// A delete whose row a callback already removed changes nothing and fires
/// no later action.
#[tokio::test(flavor = "multi_thread")]
async fn a_delete_of_a_row_a_callback_removed_is_false() {
    let racing = std::sync::Arc::new(Racing(false.into()));
    rolled_back(async |write| {
        let gone = hyscribe_model::hooks::within(Some(racing.clone()), async {
            delete_option(write, "blogdescription").await.unwrap()
        })
        .await;
        assert!(!gone);
        assert_eq!(
            get_option(write, "blogdescription").await.unwrap(),
            Value::Bool(false)
        );
    })
    .await;
}

/// A transient is read through a session that fails at each step, expired
/// or not, and over tables that are not there.
#[tokio::test]
async fn reading_a_transient_ends_with_the_databases_error() {
    let kept = async |write: &mut Write<'_>| {
        set_transient(write, "fresh", &text("v"), 30).await.unwrap();
    };
    let expired = async |write: &mut Write<'_>| {
        set_transient(write, "stale", &text("v"), 30).await.unwrap();
        update_option(write, "_transient_timeout_stale", &Value::Int(1), None)
            .await
            .unwrap();
    };
    fails_at_each_step(kept, async |write, ()| {
        let value = Read::Action(write).transient("fresh", false).await?;
        assert_eq!(value, text("v"));
        Ok(())
    })
    .await;
    fails_at_each_step(expired, async |write, ()| {
        let value = Read::Action(write).transient("stale", false).await?;
        assert_eq!(value, Value::Bool(false));
        Ok(())
    })
    .await;
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    let db = hyscribe_db::Db::connect(&config).await.unwrap();
    for site in [false, true] {
        let err = Read::Shadow(&db)
            .transient("fresh", site)
            .await
            .unwrap_err();
        assert!(format!("{err:?}").contains("missing_"), "{site}: {err:?}");
    }
}

/// A transient's actions: `set_transient_{name}` then `set_transient` once it
/// is set, `delete_transient_{name}` before it goes and `deleted_transient`
/// after it did, the site ones likewise, and no `deleted_` for one that was
/// not there.
#[tokio::test(flavor = "multi_thread")]
async fn transient_actions_follow_the_write() {
    use hyscribe_model::hooks::{Dispatch, within};
    use hyscribe_testkit::hooks::Recorder;
    use std::sync::Arc;

    rolled_back(async |write| {
        let recorder = Recorder::new(&[], &[]);
        let dispatch: Arc<dyn Dispatch> = recorder.clone();
        within(Some(dispatch), async {
            let value = text("v");
            assert!(set_transient(write, "oracle_t", &value, 60).await.unwrap());
            assert!(
                set_site_transient(write, "oracle_s", &value, 0)
                    .await
                    .unwrap()
            );
            // An update of the same value is no set, and sets nothing to tell.
            assert!(!set_transient(write, "oracle_t", &value, 60).await.unwrap());
            assert!(
                !set_site_transient(write, "oracle_s", &value, 0)
                    .await
                    .unwrap()
            );
            assert!(delete_transient(write, "oracle_t").await.unwrap());
            assert!(delete_site_transient(write, "oracle_s").await.unwrap());
            assert!(!delete_transient(write, "oracle_t").await.unwrap());
            assert!(!delete_site_transient(write, "oracle_s").await.unwrap());
        })
        .await;
        let mut fired = recorder.fired();
        // The options the transients are kept in fire their own.
        fired.retain(|(hook, _, _)| !hook.contains("option"));
        let hooks: Vec<_> = fired.iter().map(|(hook, _, _)| hook.as_str()).collect();
        let before = [
            "delete_transient_oracle_t",
            "delete_site_transient_oracle_s",
        ];
        assert_eq!(
            hooks,
            [
                "set_transient_oracle_t",
                "set_transient",
                "set_site_transient_oracle_s",
                "set_site_transient",
                before[0],
                "deleted_transient",
                before[1],
                "deleted_site_transient",
                before[0],
                before[1],
            ]
        );
        let name = text("oracle_t");
        let wait = Value::Int(60);
        assert_eq!(fired[0].2, [text("v"), wait.clone(), name.clone()]);
        assert_eq!(fired[1].2, [name.clone(), text("v"), wait]);
        assert_eq!(fired[4].2, std::slice::from_ref(&name));
        assert_eq!(fired[5].2, [name]);
    })
    .await;
}

/// A recorder that only the hooks it is given have a callback on.
pub(super) struct Only(
    pub(super) &'static [&'static str],
    pub(super) std::sync::Arc<hyscribe_testkit::hooks::Recorder>,
);

impl hyscribe_model::hooks::Dispatch for Only {
    fn attached(&self, hook: &str) -> bool {
        self.0.contains(&hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        self.1.filter(hook, value, args)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.1.action(hook, args);
    }
}

/// A transient's actions run for a callback on either of its two hooks.
#[tokio::test(flavor = "multi_thread")]
async fn a_callback_on_one_transient_action_hears_it() {
    use hyscribe_model::hooks::{Dispatch, within};
    use hyscribe_testkit::hooks::Recorder;
    use std::sync::Arc;

    rolled_back(async |write| {
        for (site, name, only) in [
            (false, "oracle_a", "set_transient_oracle_a"),
            (false, "oracle_b", "set_transient"),
            (true, "oracle_c", "set_site_transient_oracle_c"),
            (true, "oracle_d", "set_site_transient"),
        ] {
            let recorder = Recorder::new(&[], &[]);
            let only_it: &'static [&'static str] = Box::leak(Box::new([only]));
            let dispatch: Arc<dyn Dispatch> = Arc::new(Only(only_it, recorder.clone()));
            within(Some(dispatch), async {
                let value = text("v");
                match site {
                    false => set_transient(write, name, &value, 60).await.unwrap(),
                    true => set_site_transient(write, name, &value, 60).await.unwrap(),
                }
            })
            .await;
            let fired = recorder.fired();
            let heard: Vec<_> = fired.iter().map(|(hook, _, _)| hook.as_str()).collect();
            assert_eq!(heard, [only]);
        }
    })
    .await;
}
