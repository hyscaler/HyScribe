// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_model::hooks::{Dispatch, within};

use super::*;
use crate::posts::tests::{Keeping, rolled_back};
use crate::tests::{ONE_AT_A_TIME, admin};

const UUID: &str = "c0ffee00-0000-4000-8000-000000000001";

/// A title is filtered as a post's is, unless the user may post unfiltered
/// HTML.
#[tokio::test]
async fn a_title_is_filtered_unless_the_user_may_not_be() {
    let _one = ONE_AT_A_TIME.lock().await;
    let title = b"  <script>alert(1)</script>Name ".as_slice();
    let titles = rolled_back(async |w, _| {
        let mut titles = Vec::new();
        for unfiltered_html in [false, true] {
            let ctx = Context {
                unfiltered_html,
                ..admin()
            };
            let uuid = format!("{UUID}{unfiltered_html}");
            let id = insert_published(w, &ctx, (&uuid, title, b"{}")).await?;
            let post = w.post(id).await?.unwrap();
            assert_eq!(post.post_type, "customize_changeset");
            assert_eq!(post.status, "publish");
            titles.push(post.title);
        }
        Ok(titles)
    })
    .await
    .unwrap();
    assert_eq!(titles[0], b"Name");
    assert_eq!(titles[1], b"<script>alert(1)</script>Name");
}

/// A publish ends the site being fresh, unless an extension took core's
/// callback off `customize_save_after`.
#[tokio::test(flavor = "multi_thread")]
async fn publishing_ends_a_fresh_site_unless_its_callback_is_off() {
    let _one = ONE_AT_A_TIME.lock().await;
    for (off, ends) in [(&[][..], true), (&["customize_save_after"][..], false)] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Keeping(off));
        let kept = rolled_back(async |w, _| {
            assert_eq!(w.option_value("fresh_site").await?, Some(b"1".to_vec()));
            within(Some(dispatch), saved_after(w)).await?;
            Ok(w.option_value("fresh_site").await?)
        })
        .await
        .unwrap();
        let expected = if ends { b"0" } else { b"1" };
        assert_eq!(kept, Some(expected.to_vec()), "{off:?}");
    }
}
