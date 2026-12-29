// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn failed(times: u64, at: u64) -> Failed {
    Failed {
        version: "1.2".into(),
        times,
        at,
        reason: "no".into(),
    }
}

/// The record reads back as it was written, and nothing else reads.
#[test]
fn a_record_reads_strictly() {
    let record = Failed {
        reason: "it said: <b>no</b> \u{e9}".into(),
        ..failed(2, 7)
    };
    let text = record.text();
    assert_eq!(text, "failed 1.2 2 7 it said: <b>no</b> \u{e9}\n");
    assert_eq!(Failed::parse(text.as_bytes()), Some(record));
    let long = format!("failed 1 1 1 {}\n", "a".repeat(MAX_REASON + 1));
    for bytes in [
        "",
        "failed 1.2 2 7 no",
        "failed 1.2\n",
        "failed 1.2 2\n",
        "failed 1.2 2 7\n",
        "failed 1.2 0 7 no\n",
        "failed 1.2 2 x no\n",
        "failed a/b 2 7 no\n",
        "failed 1.2 2 7 no\nmore\n",
        "waited 1.2 2 7 no\n",
        &long,
    ] {
        assert_eq!(Failed::parse(bytes.as_bytes()), None, "{bytes}");
    }
    assert_eq!(Failed::parse(b"failed 1.2 2 7 \xff\n"), None);
}

/// A reason is kept on one line and cut.
#[test]
fn a_reason_is_one_bounded_line() {
    assert_eq!(reason("a\nb\r\tc\u{1b}[1m"), "a b  c [1m");
    let long = reason(&"\u{e9}".repeat(MAX_REASON + 5));
    assert_eq!(long.chars().count(), MAX_REASON);
}

/// Each failure of a version in a row doubles the wait, to a day; another
/// version starts over.
#[test]
fn the_wait_doubles_to_a_day() {
    let waits = [(1, 300), (2, 600), (3, 1200), (9, 76_800), (10, 86_400)];
    for (times, wait) in waits.into_iter().chain([(u64::MAX, 86_400)]) {
        assert_eq!(failed(times, 5).due(), 5 + wait, "{times}");
    }
    let first = failed(1, 1000);
    assert!(!first.waits(999) && first.waits(1000) && first.waits(1299) && !first.waits(1300));
    let second = Failed::after(Some(&first), "1.2", "no", 2000);
    assert_eq!(second, failed(2, 2000));
    assert_eq!(Failed::after(Some(&second), "1.3", "no", 1).times, 1);
    assert_eq!(Failed::after(None, "1.2", "no", 1), failed(1, 1));
}

/// A record is taken away once, or is not there; one that cannot go is an
/// error, and one that does not read is none.
#[test]
fn a_record_is_kept_in_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    assert_eq!(read(folder), None);
    clear(folder).unwrap();
    write(folder, &failed(1, 1)).unwrap();
    assert_eq!(read(folder), Some(failed(1, 1)));
    clear(folder).unwrap();
    assert!(!folder.join(FILE).exists());
    std::fs::create_dir(folder.join(FILE)).unwrap();
    assert_eq!(read(folder), None);
    assert!(clear(folder).is_err());
}
