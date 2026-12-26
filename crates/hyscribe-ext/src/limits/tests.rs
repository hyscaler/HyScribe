// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn defaults_and_their_units() {
    let limits = Limits::default();
    assert_eq!(limits, DEFAULT);
    assert_eq!(limits.call(), Duration::from_millis(50));
    assert_eq!(limits.request(), Duration::from_millis(250));
    assert_eq!(limits.memory(), 16 << 20);
    assert_eq!(limits.db_rows(), 10_000);
    assert_eq!(limits.db_bytes(), 8 << 20);
}

/// Half the memory, unless a call has no time to read that much.
#[test]
fn a_value_s_room_follows_the_memory_and_the_time() {
    let room = |call_ms, memory_mib| {
        let limits = Limits {
            call_ms,
            memory_mib,
            ..DEFAULT
        };
        limits.room()
    };
    assert_eq!(room(50, 16), 8 << 20);
    assert_eq!(room(50, 64), 8 << 20);
    assert_eq!(room(100, 64), 16 << 20);
    assert_eq!(room(500, 16), 8 << 20);
    assert_eq!(room(500, 64), 32 << 20);
}

#[test]
fn wall_time_bounds_a_budget_at_ten_times_it() {
    let bounds = bounded(Duration::from_millis(50));
    assert_eq!(bounds.ran, Duration::from_millis(50));
    assert_eq!(bounds.wall, Duration::from_millis(500));
    // Under the request's own limit, at the most a manifest may ask for.
    assert!(bounded(CEILING.request()).wall < Duration::from_secs(30));
}

#[test]
fn asks_within_the_ceiling() {
    assert_eq!(Limits::asked(&[]), Ok(DEFAULT));
    let asked = Limits::asked(&[("call_ms", 200), ("request_ms", 1_000), ("memory_mib", 32)]);
    assert_eq!(
        asked,
        Ok(Limits {
            call_ms: 200,
            request_ms: 1_000,
            memory_mib: 32,
            ..DEFAULT
        })
    );
    let edges = [
        ("call_ms", 500),
        ("request_ms", 250),
        ("memory_mib", 64),
        ("db_rows", 100_000),
        ("db_mib", 32),
    ];
    let edged = Limits {
        request_ms: 250,
        ..CEILING
    };
    assert_eq!(Limits::asked(&edges), Ok(edged));
    let low = [("db_rows", 10_000), ("db_mib", 8)];
    assert_eq!(Limits::asked(&low), Ok(DEFAULT));
    assert_eq!(
        Limits::asked(&[("call_ms", 50), ("request_ms", 2_000), ("memory_mib", 16)]),
        Ok(Limits {
            request_ms: 2_000,
            ..DEFAULT
        })
    );
}

#[test]
fn refuses_rather_than_clamps() {
    let refused = |key: &str, value: i64| Limits::asked(&[(key, value)]).err();
    let call = Some("[limits] call_ms must be from 50 to 500".to_string());
    assert_eq!(refused("call_ms", 49), call);
    assert_eq!(refused("call_ms", 501), call);
    assert_eq!(refused("call_ms", -1), call);
    let request = Some("[limits] request_ms must be from 250 to 2000".to_string());
    assert_eq!(refused("request_ms", 249), request);
    assert_eq!(refused("request_ms", 2_001), request);
    let memory = Some("[limits] memory_mib must be from 16 to 64".to_string());
    assert_eq!(refused("memory_mib", 15), memory);
    assert_eq!(refused("memory_mib", 65), memory);
    let rows = Some("[limits] db_rows must be from 10000 to 100000".to_string());
    assert_eq!(refused("db_rows", 9_999), rows);
    assert_eq!(refused("db_rows", 100_001), rows);
    let mib = Some("[limits] db_mib must be from 8 to 32".to_string());
    assert_eq!(refused("db_mib", 7), mib);
    assert_eq!(refused("db_mib", 33), mib);
    assert_eq!(
        refused("fuel", 1),
        Some("[limits] has no key fuel".to_string())
    );
}
