// SPDX-License-Identifier: AGPL-3.0-or-later

//! The rules flush of `wp_random_content_flush_rewrite_rules_for_post()`,
//! against PHP's behaviour read from `wp-includes/query.php` and
//! `reference/random/golden.sh`'s requests.

use super::*;
use crate::posts::{Context, PostArgs, wp_delete_post, wp_insert_post, wp_update_post};
use crate::tests::{ONE_AT_A_TIME, admin, connection, writer};
use hyscribe_model::hooks::{Dispatch, scoped, within};
use hyscribe_phpser::Value;
use std::sync::Arc;

/// Runs `f` as an action on the fixture inside a transaction rolled back.
async fn rolled_back<T>(
    f: impl AsyncFnOnce(&mut Write<'_>, &Context) -> Result<T, Error>,
) -> Result<T, Error> {
    let writer = writer().await;
    let mut conn = connection().await;
    let mut outer = sqlx::Connection::begin(&mut conn).await.unwrap();
    let mut write = writer.begin_on(&mut outer).await.unwrap();
    f(&mut write, &admin()).await
}

async fn set(write: &mut Write<'_>, name: &str, value: &str) {
    let value = Value::String(value.as_bytes().to_vec());
    update_option(write, name, &value, None).await.unwrap();
}

/// Whether the stored rules have the rule of the random base.
async fn has_base_rule(write: &mut Write<'_>, regex: &str) -> bool {
    match get_option(write, "rewrite_rules").await.unwrap() {
        Value::Array(rules) => rules
            .iter()
            .any(|(key, _)| key.to_php_string() == regex.as_bytes()),
        _ => false,
    }
}

fn page(name: &str) -> PostArgs {
    PostArgs {
        title: name.as_bytes().to_vec(),
        name: Some(name.as_bytes().to_vec()),
        post_type: "page".into(),
        status: "publish".into(),
        author: Some(1),
        ..PostArgs::default()
    }
}

/// The sentinel a flush replaces: a stored value that is no rules.
const STALE: &str = "stale";

async fn start(write: &mut Write<'_>, structure: &str) {
    set(write, "permalink_structure", structure).await;
    set(write, "rewrite_rules", STALE).await;
}

async fn flushed(write: &mut Write<'_>) -> bool {
    get_option(write, "rewrite_rules").await.unwrap() != Value::String(STALE.into())
}

#[tokio::test]
async fn a_flush_stores_the_rules_without_a_taken_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, _| {
        set(w, "permalink_structure", "/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        assert!(has_base_rule(w, "random/author/([^/]+)/?$").await);
        // A published page of the base's name has the request.
        set(w, "wp_random_base", "sample-page").await;
        flush_rewrite_rules(w).await?;
        assert!(!has_base_rule(w, "sample-page/?$").await);
        assert!(has_base_rule(w, "sample-page/tag/([^/]+)/?$").await);
        // So does a post, where the structure is the post name alone.
        set(w, "wp_random_base", "hello-world").await;
        flush_rewrite_rules(w).await?;
        assert!(!has_base_rule(w, "hello-world/?$").await);
        set(w, "permalink_structure", "/%year%/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "hello-world/?$").await);
        // Plain permalinks have no rules.
        set(w, "permalink_structure", "").await;
        flush_rewrite_rules(w).await?;
        assert_eq!(
            get_option(w, "rewrite_rules").await?,
            Value::String(Vec::new())
        );
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn the_rules_are_flushed_as_a_page_takes_or_leaves_the_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        set(w, "permalink_structure", "/%postname%/").await;
        flush_rewrite_rules(w).await?;
        assert!(has_base_rule(w, "random/?$").await);
        let id = wp_insert_post(w, ctx, page("random")).await?;
        assert!(!has_base_rule(w, "random/?$").await);
        // Renamed away, the page leaves the base.
        wp_update_post(w, ctx, id, &|args| args.name = Some(b"elsewhere".to_vec())).await?;
        assert!(has_base_rule(w, "random/?$").await);
        wp_update_post(w, ctx, id, &|args| args.name = Some(b"random".to_vec())).await?;
        assert!(!has_base_rule(w, "random/?$").await);
        // Deleted, it leaves the base too.
        wp_delete_post(w, ctx, id, true).await?;
        assert!(has_base_rule(w, "random/?$").await);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn a_post_flushes_only_where_posts_share_the_base() {
    let _one = ONE_AT_A_TIME.lock().await;
    let post = || PostArgs {
        post_type: "post".into(),
        ..page("random")
    };
    rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        let id = wp_insert_post(w, ctx, post()).await?;
        assert!(flushed(w).await);
        assert!(!has_base_rule(w, "random/?$").await);
        wp_delete_post(w, ctx, id, true).await?;
        assert!(has_base_rule(w, "random/?$").await);
        // With a date in the permalink a post has its own URLs.
        start(w, "/%year%/%postname%/").await;
        wp_insert_post(w, ctx, post()).await?;
        assert!(!flushed(w).await);
        Ok(())
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn other_posts_and_settings_leave_the_rules_alone() {
    let _one = ONE_AT_A_TIME.lock().await;
    rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        // Another name, a child page, another type.
        wp_insert_post(w, ctx, page("elsewhere")).await?;
        let child = PostArgs {
            parent: 2,
            ..page("random")
        };
        wp_insert_post(w, ctx, child).await?;
        let other = PostArgs {
            post_type: "wp_block".into(),
            ..page("random")
        };
        wp_insert_post(w, ctx, other).await?;
        assert!(!flushed(w).await);
        // Draft pages are saved, and flush for they may have been published.
        let draft = PostArgs {
            status: "draft".into(),
            ..page("random")
        };
        wp_insert_post(w, ctx, draft).await?;
        assert!(flushed(w).await);
        // No pretty permalinks, no flush.
        start(w, "").await;
        wp_insert_post(w, ctx, page("random")).await?;
        assert!(!flushed(w).await);
        Ok(())
    })
    .await
    .unwrap();
}

/// A dispatcher turning the redirect off.
struct Off;

impl Dispatch for Off {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_enable_random_content_redirect"
    }
    fn filter(&self, _hook: &str, _value: Value, _args: &[Value]) -> Value {
        Value::Bool(false)
    }
    fn action(&self, _hook: &str, _args: &[Value]) {}
}

#[tokio::test]
async fn a_turned_off_redirect_has_no_rules_and_no_flush() {
    let _one = ONE_AT_A_TIME.lock().await;
    let off: Arc<dyn Dispatch> = Arc::new(Off);
    assert!(!scoped(&off, random_enabled));
    let run = rolled_back(async |w, ctx| {
        start(w, "/%postname%/").await;
        wp_insert_post(w, ctx, page("random")).await?;
        assert!(!flushed(w).await);
        flush_rewrite_rules(w).await?;
        assert!(flushed(w).await);
        assert!(!has_base_rule(w, "random/?$").await);
        assert!(!has_base_rule(w, "random/author/([^/]+)/?$").await);
        Ok(())
    });
    within(Some(off), run).await.unwrap();
}

/// Each statement of a flush that fails fails the action, whichever it is.
#[tokio::test]
async fn a_failing_statement_fails_the_flush() {
    let _one = ONE_AT_A_TIME.lock().await;
    // A page at the base, flushed on the structure that shares it with
    // posts and on one that does not, and a post flushed on the first.
    let cases = [
        ("/%postname%/", "page"),
        ("/%year%/%postname%/", "page"),
        ("/%postname%/", "post"),
    ];
    for (structure, kind) in cases {
        let mut budget = 0;
        loop {
            let result = rolled_back(async |w, ctx| {
                set(w, "permalink_structure", structure).await;
                let args = PostArgs {
                    post_type: kind.into(),
                    ..page("random")
                };
                let id = wp_insert_post(w, ctx, args).await?;
                let post = w.post(id).await?;
                w.fail_after(budget);
                random_content_flush(w, id, post.as_ref(), None).await?;
                // A deletion has the post's fields at hand, not its row.
                random_content_flush(w, id, None, post.as_ref()).await?;
                flush_rewrite_rules(w).await
            })
            .await;
            match result {
                Err(Error::Db(_)) => budget += 1,
                done => {
                    done.unwrap();
                    break;
                }
            }
        }
        assert!(budget > 3, "{structure} {kind}");
    }
}
