// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::{ONE_AT_A_TIME, admin, writer};

#[test]
fn days_are_those_gmdate_prints() {
    assert_eq!(day("2026-01-02 03:04:05"), "2026-01-02");
    assert_eq!(day(super::super::ZERO_DATE), "-0001-11-30");
}

/// Versions as `_wp_get_post_revision_version()` reads them.
#[test]
fn a_revision_s_name_has_its_version() {
    let versions = [
        ("12-revision-v1", 1),
        ("12-autosave-v20", 20),
        ("12-revision-v0", 0),
        ("12-revision-v", 0),
        ("12-revision-v1x", 0),
        ("12-revision-2", 0),
        ("12-revision", 0),
        ("12-other-v1", 0),
        ("-revision-v1", 0),
        ("x-revision-v1", 0),
        ("revision", 0),
        ("12-revision-v99999999999999999999", u64::MAX),
    ];
    for (name, version) in versions {
        assert_eq!(revision_version(name.as_bytes()), version, "{name}");
    }
}

/// The names and authors page 2's revisions are left with, oldest first,
/// from the `(name, author)` given, with `lock` as the option PHP upgrades
/// under, and whether that is still there.
async fn upgraded(
    own: Option<&PostType>,
    old: &[(&str, u64)],
    lock: Option<&str>,
) -> (Vec<(String, u64)>, bool) {
    let writer = writer().await;
    let mut write = writer.begin().await.unwrap();
    let page = write.post(2).await.unwrap().unwrap();
    for (day, (name, author)) in old.iter().enumerate() {
        let revision = PostFields {
            name: name.as_bytes().to_vec(),
            author: *author,
            content: name.as_bytes().to_vec(),
            parent: 2,
            status: "inherit".into(),
            post_type: "revision".into(),
            date: format!("2026-01-0{} 10:00:00", day + 1),
            ..page.clone()
        };
        write.insert_post(&revision).await.unwrap();
    }
    let option = "revision-upgrade-2";
    if let Some(lock) = lock {
        let lock = Value::String(lock.into());
        update_option(&mut write, option, &lock, None)
            .await
            .unwrap();
    }
    let ctx = Context {
        now: 1_800_000_000,
        ..admin()
    };
    upgrade_revisions(&mut write, &ctx, (2, own)).await.unwrap();
    let mut left = Vec::new();
    for id in write.revision_ids(2).await.unwrap() {
        let row = write.post(id).await.unwrap().unwrap();
        left.insert(0, (String::from_utf8(row.name).unwrap(), row.author));
    }
    let held = write.option_value(option).await.unwrap().is_some();
    (left, held)
}

/// As `save-old-revisions*` of `reference/classic-editor/posts.list` were
/// recorded, before the save.
#[tokio::test]
async fn old_revisions_are_upgraded_as_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let rows = |rows: &[(&str, u64)]| -> Vec<(String, u64)> {
        rows.iter().map(|(n, a)| (n.to_string(), *a)).collect()
    };
    let old = [("2-revision", 1), ("2-revision-2", 2), ("2-autosave", 3)];
    let new = rows(&[
        ("2-revision-v1", 1),
        ("2-revision-v1", 1),
        ("2-autosave-v1", 2),
        ("2-revision-v1", 1),
    ]);
    assert_eq!(upgraded(None, &old, None).await, (new.clone(), false));
    // A lock an hour old or more is taken over, one under it or of no time kept.
    for (lock, taken) in [
        ("1799996400", true),
        ("1799996401", false),
        ("5", true),
        ("0", false),
        ("", false),
    ] {
        let left = match taken {
            true => (new.clone(), false),
            false => (rows(&old), true),
        };
        assert_eq!(upgraded(None, &old, Some(lock)).await, left, "{lock}");
    }
    let mixed = [("2-revision", 1), ("2-revision-2", 2), ("2-revision-v1", 3)];
    let left = rows(&[
        ("2-revision-v1", 1),
        ("2-revision-v1", 1),
        ("2-revision-v1", 3),
    ]);
    assert_eq!(upgraded(None, &mixed, None).await, (left, false));
    let odd = [
        ("2-revision-v0", 2),
        ("2-revision-v2", 1),
        ("2-revision-x", 3),
        ("odd-autosave", 2),
    ];
    let left = rows(&[
        ("2-revision-v0", 2),
        ("2-revision-v2", 1),
        ("2-revision-x", 3),
        ("odd-autosave", 3),
    ]);
    assert_eq!(upgraded(None, &odd, None).await, (left, false));
    let newest = [("2-revision-v1", 2), ("2-revision-2", 1)];
    let kept = (rows(&newest), false);
    assert_eq!(upgraded(None, &newest, None).await, kept);
    assert_eq!(upgraded(None, &[], None).await, (Vec::new(), false));
    // A type of an extension without revisions keeps its rows.
    let own = |json: &str| {
        let args = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        PostType::registered("ext_item", &args).unwrap()
    };
    let without = own("{}");
    assert_eq!(
        upgraded(Some(&without), &old, None).await,
        (rows(&old), false)
    );
    let with = own(r#"{"supports":["title","revisions"]}"#);
    assert_eq!(upgraded(Some(&with), &old, None).await, (new, false));
}
