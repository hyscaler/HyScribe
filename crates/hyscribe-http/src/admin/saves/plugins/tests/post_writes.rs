// SPDX-License-Identifier: AGPL-3.0-or-later

//! The kind of request `[capabilities] post_writes` serves a post write in.

use super::*;
use crate::admin::tests::{SAVES, page_of};

/// An Ajax request is served where `post_writes` names `page`, and not where
/// it names the hs-admin screens alone, whoever sends it.
#[tokio::test(flavor = "multi_thread")]
async fn an_ajax_request_writes_posts_as_a_page_does() {
    let _saves = SAVES.lock().await;
    let both = r#"post_writes = ["rest", "page"]"#;
    assert!(MANIFEST.contains(both));
    for (kind, answer) in [("admin", "denied"), ("page", "written")] {
        let dir = tempfile::tempdir().unwrap();
        let named = format!("post_writes = [\"{kind}\"]");
        let manifest = MANIFEST.replace(both, &named);
        let (site, admin, _plugins, _) = user_lists::shop(dir.path(), &manifest, "").await;
        for cookies in [admin.as_str(), ""] {
            let said = live(&site, "/hs-admin/admin-ajax?action=ext_write", cookies).await;
            assert_eq!(said.status(), 200);
            assert_eq!(page_of(said).await, answer, "{kind}");
        }
    }
}
