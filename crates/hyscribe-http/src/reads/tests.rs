// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use super::*;
use crate::tests::fixture_config;

/// A logged in user whose nonce's salts cannot be read fails the page, and
/// one whose account is gone is a visitor to the comment form.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_comment_form_read_fails_the_page() {
    let ok = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(ok, None, None).await.unwrap());
    let viewer = crate::viewer::of_user(&site, 1).await;
    assert!(viewer.is_some());
    let mut site = Arc::into_inner(site).unwrap();
    let mut config = fixture_config();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    site.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let mut reads = Reads::new(&site, handle.clone());
        reads.read_as(viewer.clone());
        let admin = User {
            id: 1,
            display_name: b"admin".to_vec(),
            ..User::default()
        };
        reads.users.borrow_mut().insert(1, Some(admin));
        assert_eq!(RenderSite::logged_in(&reads, 1), None);
        assert!(reads.finish().is_err());
        let mut gone = Reads::new(&site, handle);
        gone.read_as(viewer);
        gone.users.borrow_mut().insert(1, None);
        assert_eq!(RenderSite::logged_in(&gone, 1), None);
        assert!(gone.finish().is_ok());
    })
    .await
    .unwrap();
}
