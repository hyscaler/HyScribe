// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Value;
use hyscribe_testkit::hooks::recorded;

use super::{Closing, Discussed, comments_hash};

/// 2026-01-15 00:00:00 UTC.
const NOW: i64 = 1_768_435_200;

const POST: Discussed<'_> = Discussed {
    id: 7,
    comments: "open",
    pings: "closed",
    post_type: "post",
    date_gmt: "2026-01-01 00:00:00",
};

fn closing<'a>(old_posts: &'a [u8], days_old: &'a [u8], now: i64) -> Closing<'a> {
    Closing {
        old_posts,
        days_old,
        now,
    }
}

/// `_close_comments_for_old_post()`: only posts with a date, once older than
/// the days set, to the second.
#[test]
fn old_posts_close() {
    let open = |closing: Closing<'_>, post| closing.comments_open(post);
    assert!(open(closing(b"1", b"14", NOW), POST));
    assert!(!open(closing(b"1", b"14", NOW + 1), POST));
    assert!(open(closing(b"", b"14", NOW + 1), POST));
    assert!(open(closing(b"0", b"14", NOW + 1), POST));
    assert!(open(closing(b"1", b"0", NOW + 1), POST));
    let page = Discussed {
        post_type: "page",
        ..POST
    };
    assert!(open(closing(b"1", b"14", NOW + 1), page));
    let undated = Discussed {
        date_gmt: "0000-00-00 00:00:00",
        ..POST
    };
    assert!(open(closing(b"1", b"14", NOW + 1), undated));
    let closed = Discussed {
        comments: "closed",
        ..POST
    };
    assert!(!open(closing(b"", b"14", NOW), closed));
}

/// Each function asks its own filter with its own status and the post's ID,
/// and takes an answer by its truth.
#[test]
fn the_filters_decide() {
    let of = closing(b"", b"14", NOW);
    let (open, fired) = recorded(&[], || (of.comments_open(POST), of.pings_open(POST)));
    assert_eq!(open, (true, false));
    let asked = |hook: &str, open| (hook.to_string(), Value::Bool(open), vec![Value::Int(7)]);
    assert_eq!(
        fired,
        [asked("comments_open", true), asked("pings_open", false)]
    );
    let answers = [
        ("comments_open", Value::String(b"0".to_vec())),
        ("pings_open", Value::String(b"yes".to_vec())),
    ];
    let (open, _) = recorded(&answers, || (of.comments_open(POST), of.pings_open(POST)));
    assert_eq!(open, (false, true));
}

/// Pings close with an old post's comments.
#[test]
fn old_posts_close_pings() {
    let pinged = Discussed {
        pings: "open",
        ..POST
    };
    assert!(closing(b"1", b"14", NOW).pings_open(pinged));
    assert!(!closing(b"1", b"14", NOW + 1).pings_open(pinged));
}

#[test]
fn the_link_s_anchor() {
    assert_eq!(comments_hash(&Value::String(b"0".to_vec())), b"#respond");
    assert_eq!(comments_hash(&Value::Int(2)), b"#comments");
}
