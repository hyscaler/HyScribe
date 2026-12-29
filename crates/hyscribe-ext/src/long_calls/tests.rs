// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use hyscribe_phpser::{Key, Value};

#[test]
fn the_permission_names_the_ajax_action() {
    assert_eq!(
        words("wp_ajax_save"),
        "Allow Ajax action wp_ajax_save up to 2 seconds after a nonce check. Other visitors may have to wait longer."
    );
}

#[test]
fn the_permission_names_the_rest_route() {
    assert_eq!(
        words("/ext/v1/save"),
        "Allow REST route /ext/v1/save up to 2 seconds after a nonce check. Other visitors may have to wait longer."
    );
}

fn client(pool: &Pool, ip: &str) -> Option<Call> {
    let sent = Superglobals {
        server: vec![
            ("HTTP_HOST".into(), b"192.0.2.1".to_vec()),
            ("REMOTE_ADDR".into(), ip.as_bytes().to_vec()),
        ],
        ..Superglobals::default()
    };
    Call::new(pool, &sent)
}

#[test]
fn four_clients_and_one_slot_each() {
    let pool = Pool::default();
    assert!(Call::new(&pool, &Superglobals::default()).is_none());
    assert!(client(&pool, "unknown").is_none());
    let sent = Superglobals {
        server: vec![("REMOTE_ADDR".into(), b"\xff".to_vec())],
        ..Superglobals::default()
    };
    assert!(Call::new(&pool, &sent).is_none());
    let mut first = client(&pool, "192.0.2.1").unwrap();
    assert!(first.pending());
    assert!(first.admit());
    assert!(!first.pending());
    assert!(first.admit());
    assert_eq!(first.limit(), Duration::from_secs(2));
    assert!(!client(&pool, "::ffff:192.0.2.1").unwrap().admit());
    assert!(!client(&pool, "192.0.2.1").unwrap().admit());
    let mut others = ["192.0.2.2", "192.0.2.3", "2001:db8::4"].map(|ip| client(&pool, ip).unwrap());
    assert!(others.iter_mut().all(Call::admit));
    assert!(!client(&pool, "2001:db8::5").unwrap().admit());
    drop(first);
    assert!(client(&pool, "2001:db8::5").unwrap().admit());
    assert!(client(&pool, "192.0.2.1").unwrap().admit());
    drop(others);
    assert!(lock(&pool).is_empty());
}

#[test]
fn a_form_is_named_by_its_posted_value_only() {
    let names = ["parse_request:action=order", "wp_ajax_save", "/ext/v1/save"];
    let grants = Grants {
        long_calls: names.map(String::from).into(),
        ..Grants::default()
    };
    let field = |value| Value::Array(vec![(Key::String(b"action".to_vec()), value)]);
    let mut sent = Superglobals {
        request: field(Value::String(b"order".to_vec())),
        ..Superglobals::default()
    };
    let matches = |sent: &Superglobals| Post::Form.matches(&grants, "parse_request", sent);
    assert!(!matches(&sent));
    sent.post = field(Value::Int(1));
    assert!(!matches(&sent));
    sent.post = field(Value::String(b"orders".to_vec()));
    assert!(!matches(&sent));
    sent.post = sent.request.clone();
    assert!(matches(&sent));
    assert!(!Post::Form.matches(&grants, "wp_loaded", &sent));
    let ajax = Post::Ajax("wp_ajax_save".into());
    assert!(ajax.matches(&grants, "wp_ajax_save", &sent));
    assert!(!ajax.matches(&grants, "wp_ajax_nopriv_save", &sent));
    assert!(!ajax.matches(&Grants::default(), "wp_ajax_save", &sent));
}

#[test]
fn the_earliest_deadline_bounds_nested_waits() {
    let now = Instant::now();
    let later = now + LIMIT;
    assert_eq!(call_deadline(), None);
    let outer = Wait::enter(later);
    assert_eq!(call_deadline(), Some(later));
    {
        let _inner = Wait::enter(now);
        let _nested = Wait::enter(later);
        assert_eq!(call_deadline(), Some(now));
    }
    assert_eq!(call_deadline(), Some(later));
    assert_eq!(within_deadline(now, call_deadline), Some(now));
    assert_eq!(call_deadline(), Some(later));
    drop(outer);
    assert_eq!(call_deadline(), None);
}

#[test]
fn post_commit_grace_is_granted_once() {
    let pool = Pool::default();
    let mut admitted = client(&pool, "192.0.2.1").unwrap();
    assert!(admitted.admit());
    assert!(!admitted.in_grace());
    assert!(admitted.grant_grace(Duration::from_millis(2050)));
    assert!(admitted.in_grace());
    assert!(!admitted.pending());
    assert_eq!(admitted.limit(), Duration::from_millis(2050) + POST_COMMIT);
    assert!(!admitted.grant_grace(Duration::from_millis(2200)));
    assert_eq!(admitted.limit(), Duration::from_millis(2050) + POST_COMMIT);
    // A pending call granted grace cannot promote and holds no slot to release.
    let mut pending = client(&pool, "192.0.2.1").unwrap();
    assert!(pending.pending());
    assert!(pending.grant_grace(Duration::from_millis(520)));
    assert!(!pending.pending());
    assert!(pending.in_grace());
    assert_eq!(pending.limit(), Duration::from_millis(520) + POST_COMMIT);
    drop(pending);
    assert_eq!(lock(&pool).len(), 1);
    drop(admitted);
    assert!(lock(&pool).is_empty());
}
