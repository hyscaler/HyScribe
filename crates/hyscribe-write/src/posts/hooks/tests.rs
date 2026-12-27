// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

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
