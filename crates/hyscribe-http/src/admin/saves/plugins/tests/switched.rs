// SPDX-License-Identifier: AGPL-3.0-or-later

//! The first page after a theme switch, which follows the switch up.

use super::keeps::{active, hooks};
use super::*;
use crate::admin::tests::{SAVES, page_of};

/// The page that follows a switch up has the extensions' theme JSON filters
/// and rewrite rules as every page after it, since core's resolver and
/// `check_theme_switched()` are of the same request.
#[tokio::test(flavor = "multi_thread")]
async fn the_page_after_a_switch_keeps_the_theme_json_filters() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _, _plugins, _, writer) = active(dir.path(), MANIFEST).await;
    hooks(&writer, "traced-more").await;
    let mut write = writer.begin().await.unwrap();
    for (name, value) in [
        ("stylesheet", "twentytwentyfour"),
        ("template", "twentytwentyfour"),
        ("theme_switched", "twentytwentyfive"),
    ] {
        let value = Value::String(value.as_bytes().to_vec());
        update_option(&mut write, name, &value, None).await.unwrap();
    }
    write.commit().await.unwrap();
    for view in ["first", "second"] {
        let response = live(&site, "/", "").await;
        assert_eq!(response.status(), 200, "{view}");
        assert!(page_of(response).await.contains("/*extu*/"), "{view}");
        let pending = site.db.option("theme_switched").await.unwrap();
        assert_eq!(pending.unwrap_or_default(), b"", "{view}");
    }
}
