// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{Value, decode};
use hyscribe_testkit::unhex;

use super::*;
use crate::tests::{fails_at_each_step, rolled_back};

/// Every value of `reference/settings-saves/sanitize-golden.php`, as PHP
/// sanitizes it over the fixture: what PHP stops on is not ported, and nor
/// is invalid UTF-8 beside other text in the site title.
#[tokio::test]
async fn sanitizes_as_php() {
    let golden = include_str!("../../../tests/golden/sanitize-option.tsv");
    rolled_back(async |write| {
        let mut failures = Vec::new();
        for line in golden.lines() {
            let [option, value, sanitized, error] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("{line}");
            };
            let value = decode(&unhex(value)).unwrap();
            let ours = sanitize_option(write, option, value.clone()).await;
            let unported = option == "blogname" && value.as_bytes() == Some(b"caf\xc3\xa9\xff");
            let same = match (sanitized, ours) {
                ("fatal", Err(Error::Unported(_))) => true,
                (_, Err(Error::Unported(_))) => unported,
                (sanitized, Ok(ours)) => {
                    let php = decode(&unhex(sanitized)).unwrap();
                    ours.value == php && ours.error.unwrap_or_default() == error
                }
                (_, Err(err)) => panic!("{option}: {err:?}"),
            };
            if !same {
                failures.push(format!("{option} {value:?}"));
            }
        }
        assert!(failures.is_empty(), "{failures:#?}");
        assert_eq!(golden.lines().count(), 210);
    })
    .await;
}

/// The reads on the way: the stored value of a refused one, the language
/// and the roles.
#[tokio::test]
async fn fails_at_each_read() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    for (option, value) in [("home", "x"), ("WPLANG", "de_DE"), ("default_role", "king")] {
        fails_at_each_step(
            async |_| (),
            async |write, ()| sanitize_option(write, option, text(value)).await.map(drop),
        )
        .await;
    }
}

/// A refused address keeps the one the configuration sets, as PHP's
/// `get_option()` gives it through `WP_HOME`.
#[tokio::test]
async fn configured_addresses_are_kept() {
    let config = hyscribe_testkit::fixture_database();
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary).await;
    let urls = vec![("home", "http://configured.test".to_string())];
    let writer = writer.unwrap().unwrap().with_urls(urls);
    let mut write = writer.begin().await.unwrap();
    let refused = Value::String(b"x".to_vec());
    let kept = sanitize_option(&mut write, "home", refused).await.unwrap();
    assert_eq!(
        kept.value,
        Value::String(b"http://configured.test".to_vec())
    );
}

/// Answers each filter before an update with its name, what it was handed
/// and the option as the firing write holds it.
struct BeforeUpdate;

impl hyscribe_model::hooks::Dispatch for BeforeUpdate {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("pre_update_option")
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let (sender, stored) = std::sync::mpsc::channel();
        let job: crate::actions::Job = Box::new(move |write| {
            Box::pin(async move {
                let stored = get_option(write, "blogname").await.unwrap();
                sender.send(stored.to_php_string()).unwrap();
            })
        });
        assert!(crate::actions::run_in_firing_write(job).is_ok());
        let mut parts = vec![hook.as_bytes().to_vec(), value.to_php_string()];
        parts.extend(args.iter().map(Value::to_php_string));
        parts.push(stored.recv().unwrap());
        Value::String(parts.join(&b'|'))
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// `update_option()`'s filters run after `sanitize_option()`, in the write:
/// `pre_update_option_{$option}` handed the value, the old value and the
/// option, then `pre_update_option` handed its answer, the option and the
/// old value; what they answer is the value to save. A secret option, and
/// an option whose sanitizing did not run to its end, reach neither.
#[tokio::test(flavor = "multi_thread")]
async fn the_filters_before_an_update_follow_sanitize_option() {
    use hyscribe_model::hooks::{Dispatch, within};
    use std::sync::Arc;

    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    rolled_back(async |write| {
        let old = get_option(write, "blogname").await.unwrap().to_php_string();
        let old = String::from_utf8(old).unwrap();
        let dispatch: Arc<dyn Dispatch> = Arc::new(BeforeUpdate);
        let saved = sanitize_update(write, "blogname", text("a & b"));
        let saved = within(Some(dispatch.clone()), saved).await.unwrap();
        let named = format!("pre_update_option_blogname|a &amp; b|{old}|blogname|{old}");
        let expected = format!("pre_update_option|{named}|blogname|{old}|{old}");
        assert_eq!(saved.value, text(&expected));
        assert!(!saved.unchecked && saved.error.is_none());
        let secret = sanitize_update(write, "auth_salt", text("s"));
        let secret = within(Some(dispatch), secret).await.unwrap();
        assert_eq!(secret.value, text("s"));
        // Past the value's check, the filters are not reached.
        let unrun = hyscribe_testkit::hooks::unrun(&["sanitize_option_blogname"], None);
        let kept = within(Some(unrun), sanitize_update(write, "blogname", text("x")));
        let kept = kept.await.unwrap();
        assert_eq!((kept.value, kept.unchecked), (text(&old), true));
    })
    .await;
    // The read of the old value, and of the value kept.
    fails_at_each_step(
        async |_| (),
        async |write, ()| {
            let unrun = hyscribe_testkit::hooks::unrun(&["pre_update_option"], None);
            let saved = sanitize_update(write, "blogname", text("x"));
            within(Some(unrun), saved).await.map(drop)
        },
    )
    .await;
}

/// An option keeps its value where a check of it did not run to its end:
/// `sanitize_option_{$option}`, and the two filters before an update. A
/// secret option is on none of them.
#[tokio::test(flavor = "multi_thread")]
async fn an_option_that_was_not_checked_keeps_its_value() {
    use hyscribe_model::hooks::within;
    use hyscribe_testkit::hooks::unrun;

    let new = || Value::String(b"New".to_vec());
    let saved = async |write: &mut Write<'_>, hook: &str, option: &str| {
        let saved = sanitize_update(write, option, new());
        within(Some(unrun(&[hook], None)), saved).await.unwrap()
    };
    rolled_back(async |write| {
        let old = get_option(write, "blogname").await.unwrap();
        for hook in [
            "sanitize_option_blogname",
            "pre_update_option_blogname",
            "pre_update_option",
        ] {
            let kept = saved(write, hook, "blogname").await;
            assert_eq!(kept.value, old, "{hook}");
            assert!(kept.unchecked);
            assert!(kept.error.unwrap().contains("could not be checked"));
        }
        let missing = saved(write, "sanitize_option_ext_none", "ext_none").await;
        assert_eq!(
            (missing.value, missing.unchecked),
            (Value::Bool(false), true)
        );
        let other = saved(write, "pre_update_option_home", "blogname").await;
        assert_eq!((other.value, other.unchecked), (new(), false));
        for hook in ["sanitize_option_auth_salt", "pre_update_option"] {
            let secret = saved(write, hook, "auth_salt").await;
            assert_eq!((secret.value, secret.unchecked), (new(), false), "{hook}");
        }
        // `add_option()` runs no filter before an update.
        let added = sanitize_option(write, "blogname", new());
        let added = within(Some(unrun(&["pre_update_option"], None)), added).await;
        assert_eq!(added.unwrap().value, new());
    })
    .await;
}
