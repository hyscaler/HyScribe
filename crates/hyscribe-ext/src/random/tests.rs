// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::{Arc, Mutex};

use hyscribe_model::hooks::{Dispatch, scoped};
use hyscribe_phpser::Value;

use super::*;

/// Each draw past the limit is `invalid`; at the limit it is drawn.
#[test]
fn draws_are_bounded() {
    fn over<T>() -> Result<T, SdkError> {
        Err(SdkError::Invalid("at most 65536 at once".into()))
    }
    assert_eq!(random_bytes(MAX_DRAW + 1), over());
    assert_eq!(random_bytes(MAX_DRAW).map(|bytes| bytes.len()), Ok(65_536));
    assert_eq!(random_bytes(0), Ok(Vec::new()));
    assert_ne!(random_bytes(16), random_bytes(16));
    assert_eq!(wp_generate_password(MAX_DRAW + 1, true, true), over());
    let password = wp_generate_password(MAX_DRAW, false, false).unwrap();
    assert_eq!(password.len(), 65_536);
    assert!(password.bytes().all(|b| b.is_ascii_alphanumeric()));
}

/// `wp_rand()` either way round, and a UUID's version and variant.
#[test]
fn numbers_and_uuids_are_drawn() {
    assert_eq!(wp_rand(5, 5), Ok(5));
    assert!((1..=3).contains(&wp_rand(3, 1).unwrap()));
    let uuid = wp_generate_uuid4().unwrap();
    assert_eq!((uuid.len(), uuid.get(14..15)), (36, Some("4")));
    assert_ne!(uuid, wp_generate_uuid4().unwrap());
}

/// The host's own call draws as the interface does, and tells a refusal as text.
#[test]
fn a_host_draw_answers_in_text() {
    assert_eq!(wp_rand_text(5, 5), Ok(5));
    let refused = as_text::<i64>(Err(SdkError::Invalid("why".into())));
    assert_eq!(refused, Err("Invalid(\"why\")".into()));
}

/// The source failing is `failed`.
#[test]
fn a_failing_source_fails() {
    let failed = drawn::<()>(Err(std::io::Error::other("empty")));
    assert_eq!(
        failed,
        Err(SdkError::Failed("the random source failed: empty".into()))
    );
}

/// A `random_password` callback with what PHP passes it.
struct Filtering(Mutex<Vec<Value>>);

impl Dispatch for Filtering {
    fn attached(&self, hook: &str) -> bool {
        hook == "random_password"
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        let mut seen = self.0.lock().unwrap();
        seen.push(value);
        seen.extend_from_slice(args);
        Value::String(b"chosen".to_vec())
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The password goes through `random_password` with its length and flags.
#[test]
fn passwords_are_filtered() {
    let filtering = Arc::new(Filtering(Mutex::new(Vec::new())));
    let dispatch: Arc<dyn Dispatch> = filtering.clone();
    let password = scoped(&dispatch, || wp_generate_password(3, true, false));
    assert_eq!(password, Ok("chosen".into()));
    let seen = filtering.0.lock().unwrap();
    let drawn = seen[0].to_php_string();
    assert_eq!(drawn.len(), 3);
    assert_eq!(
        seen[1..],
        [Value::Int(3), Value::Bool(true), Value::Bool(false)]
    );
}

/// The clocks: seconds and microseconds since the epoch, none before it,
/// and nanoseconds in whole microseconds.
#[test]
fn clocks_read_as_php_reads_them() {
    let at = UNIX_EPOCH + Duration::new(1_765_000_000, 123_456_789);
    assert_eq!(microtime(at), (1_765_000_000, 123_456));
    assert_eq!(microtime(UNIX_EPOCH - Duration::from_secs(1)), (0, 0));
    assert_eq!(hrtime(Duration::new(2, 3_456_789)), 2_003_456_000);
    assert_eq!(hrtime(Duration::MAX), u64::MAX / 1000 * 1000);
    let now = microtime(SystemTime::now()).0;
    assert!(now > 1_765_000_000);
}
