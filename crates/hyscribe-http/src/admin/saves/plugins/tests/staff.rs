// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a shop's staff asks of the test extension, against PHP's
//! (`reference/shop-staff/golden.sh`): reviews marked as spam, trashed and
//! put back by who may edit them.

use super::duplicates::{played, with_people};
use crate::admin::tests::SAVES;

const COMMENT_ROWS: &str =
    include_str!("../../../../../../../reference/shop-staff/comment-rows.sql");

/// Every line of `reference/shop-staff/comments.list`: PHP's answer, and the
/// statuses, `_wp_trash_meta_*` and counts it leaves.
#[tokio::test(flavor = "multi_thread")]
async fn a_review_is_marked_as_php_marks_it() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let content = include_str!("../../../../../../../reference/shop-staff/comments.sql");
    let (site, _plugins, config, jars) = with_people(dir.path(), content).await;
    let golden = include_str!("../../../../../tests/golden/extension-staff-comments.tsv");
    let seen = played(&site, &config, &jars, ("ext_staff", golden, COMMENT_ROWS)).await;
    assert_eq!(seen, 28);
}
