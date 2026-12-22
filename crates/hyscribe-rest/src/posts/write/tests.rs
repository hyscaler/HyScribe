// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::Post;

use super::*;

/// The stored post with the update merged over it: each field the update
/// sets, and the stored ones it leaves.
#[test]
fn a_merged_post_has_what_the_update_sets_over_the_stored_post() {
    let stored = Post {
        id: 9,
        title: b"old".to_vec(),
        content: b"old content".to_vec(),
        excerpt: b"old excerpt".to_vec(),
        name: b"old-slug".to_vec(),
        password: b"old".to_vec(),
        status: "draft".into(),
        date: "2026-01-01 00:00:00".into(),
        date_gmt: "2026-01-01 00:00:00".into(),
        author: 1,
        parent: 2,
        menu_order: 3,
        comment_status: "open".into(),
        ping_status: "open".into(),
        ..Post::default()
    };
    let nothing = merged_post(&stored, &Save::default());
    assert_eq!(nothing, stored);
    let save = Save {
        title: Some(b"new".to_vec()),
        content: Some(b"new content".to_vec()),
        excerpt: Some(b"new excerpt".to_vec()),
        slug: Some(b"new-slug".to_vec()),
        password: Some(b"new".to_vec()),
        status: Some("publish".into()),
        date: Some(("2026-02-02 00:00:00".into(), "2026-02-02 01:00:00".into())),
        author: Some(4),
        parent: Some(5),
        menu_order: Some(6),
        comment_status: Some("closed".into()),
        ping_status: Some("closed".into()),
        ..Save::default()
    };
    let merged = merged_post(&stored, &save);
    assert_eq!(merged.id, 9);
    assert_eq!(merged.title, b"new");
    assert_eq!(merged.content, b"new content");
    assert_eq!(merged.excerpt, b"new excerpt");
    assert_eq!(merged.name, b"new-slug");
    assert_eq!(merged.password, b"new");
    assert_eq!(merged.status, "publish");
    assert_eq!(merged.date, "2026-02-02 00:00:00");
    assert_eq!(merged.date_gmt, "2026-02-02 01:00:00");
    assert_eq!((merged.author, merged.parent, merged.menu_order), (4, 5, 6));
    assert_eq!(merged.comment_status, "closed");
    assert_eq!(merged.ping_status, "closed");
}
