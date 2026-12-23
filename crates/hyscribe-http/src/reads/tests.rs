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

/// Every read of a request's registered templates shares the one list.
#[tokio::test(flavor = "multi_thread")]
async fn registered_templates_are_shared_within_a_request() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Site::load(db, None, None).await.unwrap();
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let first = RenderSite::registered_templates(&reads);
        let second = RenderSite::registered_templates(&reads);
        assert!(Arc::ptr_eq(&first, &second));
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}

/// A list's posts come with their meta and terms: reading them asks nothing
/// more and answers what a read of each answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_query_primes_its_posts_meta_and_terms() {
    let db = hyscribe_db::Db::connect(&fixture_config()).await.unwrap();
    let site = Arc::new(Site::load(db, None, None).await.unwrap());
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let reads = Reads::new(&site, handle);
        let query = PostQuery {
            post_types: vec!["post".into(), "page".into()],
            limit: 10,
            ..PostQuery::default()
        };
        let posts = RenderSite::query(&reads, &query);
        assert_eq!(posts.len(), 2);
        let primed = site.waits.load(std::sync::atomic::Ordering::Relaxed);
        for post in &posts {
            let one = reads.wait(site.db.post_terms(post.id, "category"));
            assert_eq!(RenderSite::post_terms(&reads, post.id, "category"), one);
            assert!(RenderSite::post_terms(&reads, post.id, "pa_colour").is_empty());
            let one = reads.wait(site.db.post_meta(post.id, "_wp_page_template"));
            assert_eq!(
                RenderSite::post_meta(&reads, post.id, "_wp_page_template"),
                one
            );
            assert_eq!(
                RenderSite::post_meta(&reads, post.id, "_thumbnail_id"),
                None
            );
            assert_eq!(RenderSite::post(&reads, post.id).as_ref(), Some(post));
        }
        // Only the reads of each post the test made itself.
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            primed + 4
        );
        RenderSite::query(&reads, &query);
        assert_eq!(
            site.waits.load(std::sync::atomic::Ordering::Relaxed),
            primed + 5
        );
        assert_eq!(reads.primed_meta(4, "_thumbnail_id"), None);
        assert!(reads.finish().is_ok());
    })
    .await
    .unwrap();
}
