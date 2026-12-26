// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, within};

use super::*;
use crate::posts::tests::rolled_back;
use crate::tests::{ONE_AT_A_TIME, admin};

const THEME: (&str, &str) = ("twentytwentyfive", "Twenty Twenty-Five");

/// An extension that answers the filter of the CSS data with `answer`.
struct Filtering(Value);

impl Dispatch for Filtering {
    fn attached(&self, hook: &str) -> bool {
        hook == "update_custom_css_data"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        self.0.clone()
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

fn css_mod(id: u64) -> (Key, Value) {
    (
        crate::themes::key("custom_css_post_id"),
        Value::Int(id.cast_signed()),
    )
}

/// The first save makes the post, its theme mod and its first revision, the
/// second changes the post and revises it.
#[tokio::test(flavor = "multi_thread")]
async fn the_css_post_is_made_then_updated() {
    let _one = ONE_AT_A_TIME.lock().await;
    let seen = rolled_back(async |w, ctx| {
        let first = update_custom_css(w, ctx, THEME, b"a { color: red; }").await?;
        let made = w.post(first).await?.unwrap();
        let revisions = w.revision_ids(first).await?.len();
        let mods = crate::options::get_option(w, "theme_mods_twentytwentyfive").await?;
        let second = update_custom_css(w, ctx, THEME, b"a { color: blue; }").await?;
        let changed = w.post(second).await?.unwrap();
        let after = w.revision_ids(second).await?.len();
        Ok((first, second, made, revisions, mods, changed, after))
    })
    .await
    .unwrap();
    let (first, second, made, revisions, mods, changed, after) = seen;
    assert_eq!(first, second);
    assert_eq!(mods, Value::Array(vec![css_mod(first)]));
    assert_eq!(made.post_type, "custom_css");
    assert_eq!(made.status, "publish");
    assert_eq!(made.title, b"twentytwentyfive");
    assert_eq!(made.name, b"twentytwentyfive");
    assert_eq!(made.comment_status, "closed");
    assert_eq!(made.content, b"a { color: red; }");
    assert_eq!(revisions, 1);
    assert_eq!(changed.content, b"a { color: blue; }");
    assert_eq!(after, 2);
}

/// A filter's answer is stored, and one that is not text is not ported.
#[tokio::test(flavor = "multi_thread")]
async fn the_css_filter_answers_text() {
    let _one = ONE_AT_A_TIME.lock().await;
    let both = Value::Array(vec![text("css", b"b {}"), text("preprocessed", b"$b")]);
    let dispatch: Arc<dyn Dispatch> = Arc::new(Filtering(both));
    let stored = rolled_back(async |w, ctx| {
        let id = within(Some(dispatch), update_custom_css(w, ctx, THEME, b"a {}")).await?;
        Ok(w.post(id).await?.unwrap())
    })
    .await
    .unwrap();
    assert_eq!(stored.content, b"b {}");
    assert_eq!(stored.content_filtered, b"$b");
    let answers = [
        Value::Bool(false),
        Value::Array(vec![text("css", b"b {}")]),
        Value::Array(vec![text("preprocessed", b"$b")]),
        Value::Array(vec![
            (Key::String(b"css".to_vec()), Value::Int(1)),
            text("preprocessed", b""),
        ]),
    ];
    for answer in answers {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Filtering(answer.clone()));
        let refused = rolled_back(async |w, ctx| {
            within(Some(dispatch), update_custom_css(w, ctx, THEME, b"a {}")).await
        })
        .await;
        assert!(matches!(refused, Err(Error::Unported(_))), "{answer:?}");
    }
}

/// A database error at any statement ends the update, of a post made before
/// too.
#[tokio::test]
async fn database_errors_end_the_css_update() {
    let css = async |w: &mut hyscribe_db::Write<'_>, css: &[u8]| {
        update_custom_css(w, &admin(), THEME, css).await.map(drop)
    };
    crate::tests::fails_at_each_step(
        async |_: &mut hyscribe_db::Write<'_>| (),
        async |w: &mut hyscribe_db::Write<'_>, ()| css(w, b"a {}").await,
    )
    .await;
    crate::tests::fails_at_each_step(
        async |w: &mut hyscribe_db::Write<'_>| css(w, b"a {}").await.unwrap(),
        async |w: &mut hyscribe_db::Write<'_>, ()| css(w, b"b {}").await,
    )
    .await;
}
