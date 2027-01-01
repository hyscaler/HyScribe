// SPDX-License-Identifier: AGPL-3.0-or-later

//! What an extension without `[admin] scripts` answers where hs-admin prints
//! it, on a screen and in core's Ajax, through the whole site.

use super::headers::{active_with, hooks};
use super::*;
use crate::admin::tests::{SAVES, page_of};

/// The filters the test extension's `scripted` callback answers here, which
/// its manifest does not ask for.
const MORE: &str = "filters = [\"default_avatar_select\", \"wp_prepare_attachment_for_js\", ";

/// An attachment for the media library to list.
const ATTACHMENT: &str = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, \
    post_content, post_title, post_excerpt, post_status, comment_status, ping_status, \
    post_name, to_ping, pinged, post_modified, post_modified_gmt, post_content_filtered, \
    post_parent, guid, post_type, post_mime_type) VALUES (9901, 1, '2024-01-01 00:00:00', \
    '2024-01-01 00:00:00', '', 'Scripted', '', 'inherit', 'open', 'closed', 'scripted', '', \
    '', '2024-01-01 00:00:00', '2024-01-01 00:00:00', '', 0, \
    'http://127.0.0.1:8081/wp-content/uploads/scripted.png', 'attachment', 'image/png')";

/// The Discussion settings, whose default avatars a filter's answer is, and
/// the media library's Ajax list, whose data its templates print, keep the
/// extension's script with the item and lose it without; a script's filter
/// on every script tag of the screen is not taken without it either.
#[tokio::test(flavor = "multi_thread")]
async fn admin_answers_lose_their_scripts_without_the_item() {
    let _saves = SAVES.lock().await;
    for granted in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let manifest = MANIFEST.replacen("filters = [", MORE, 1);
        let manifest = match granted {
            true => manifest,
            false => manifest.replacen("\nscripts = true\n", "\n", 1),
        };
        let (site, cookies, _plugins, config) = active_with(dir.path(), false, &manifest).await;
        raw_sql(&config, ATTACHMENT).await;
        hyscribe_db::cache::flush(&config);
        let on = "default_avatar_select,wp_prepare_attachment_for_js,script_loader_tag";
        hooks(&config, &format!("on:scripted:{on}")).await;
        let screen = live(&site, "/hs-admin/options-discussion", &cookies).await;
        assert_eq!(screen.status(), 200, "{granted}");
        let screen = page_of(screen).await;
        assert!(screen.contains("Mystery Person"), "{granted}: {screen}");
        assert_eq!(
            screen.contains("<script>ext()"),
            granted,
            "{granted}: {screen}"
        );
        let body = "action=query-attachments&query%5Bposts_per_page%5D=10".to_string();
        let listed = posted(&site, "/hs-admin/admin-ajax", &cookies, body).await;
        let listed = page_of(listed).await;
        assert!(listed.contains(r#""success":true"#), "{granted}: {listed}");
        assert_eq!(
            listed.contains("<script>ext()"),
            granted,
            "{granted}: {listed}"
        );
    }
}
