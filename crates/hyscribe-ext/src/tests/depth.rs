// SPDX-License-Identifier: AGPL-3.0-or-later

//! Extensions nesting into one another, each with its Wasm stack nearly full.

use super::*;
use crate::THREAD_STACK;
use crate::depth::DEPTH;

/// Frames of `ext_dive` that fill nine tenths of a Wasm stack: the most a
/// call takes before it traps, found by halving.
fn nearly_full(loaded: &Loaded) -> i64 {
    let site = TestSite::new();
    let (mut fits, mut traps) = (0_i64, 1 << 16);
    while traps - fits > 1 {
        let frames = fits.midpoint(traps);
        // Ten minutes apart, so the faults do not disable the extension.
        site.now.fetch_add(601, Ordering::Relaxed);
        let request = loaded.request(&site);
        let ran = request.filter("ext_dive", Value::Int(frames), &[]);
        match ran {
            Value::Int(-1) => fits = frames,
            _ => traps = frames,
        }
    }
    assert!(fits > 1_000, "{fits}");
    fits * 9 / 10
}

/// `extensions` of them diving into one another on a thread of `stack` bytes:
/// how many ran inside one another, and the request's reports.
fn dive(extensions: usize, stack: usize) -> std::thread::Result<(Value, Vec<Report>)> {
    let frames = nearly_full(&load(&["ext"], Limits::default()).unwrap());
    let run = move || {
        let slugs: Vec<String> = (0..extensions).map(|n| format!("ext-{n}")).collect();
        let slugs: Vec<&str> = slugs.iter().map(String::as_str).collect();
        let loaded = load(&slugs, Limits::default()).unwrap();
        let request = loaded.request(&TestSite::new());
        let ran = request.filter("ext_dive", Value::Int(frames), &[]);
        (ran, request.reports())
    };
    let thread = std::thread::Builder::new().stack_size(stack);
    thread.spawn(run).unwrap().join()
}

#[test]
fn a_ninth_call_inside_the_others_is_refused() {
    let (ran, reports) = dive(DEPTH + 2, THREAD_STACK).unwrap();
    assert_eq!(ran, Value::Int(-8));
    let [report] = &reports[..] else {
        panic!("{reports:?}");
    };
    // The tenth is refused after it, untold.
    assert_eq!((&*report.extension, &*report.hook), ("ext-8", "ext_dive"));
    let why = "extensions call one another more than 8 deep";
    assert_eq!(report.fault, Fault::Refused(why.into()));
}

/// The tests' own threads and runtimes get the stack of the server's.
#[test]
fn cargo_gives_the_tests_the_same_stack() {
    let config = include_str!("../../../../.cargo/config.toml");
    let stack = format!("RUST_MIN_STACK = \"{THREAD_STACK}\"");
    assert!(config.contains(&stack), "{stack}");
}

/// Tokio's default of 2 MiB does not hold them: the process aborts, so the
/// calls run in a child.
#[test]
fn a_default_stack_overflows() {
    const CHILD: &str = "HYSCRIBE_TEST_DIVE";
    if std::env::var_os(CHILD).is_some() {
        let ran = dive(DEPTH, 2 << 20);
        panic!("no overflow: {ran:?}");
    }
    let name = "tests::depth::a_default_stack_overflows";
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name])
        .env(CHILD, "1")
        .output()
        .unwrap();
    // Ended by a signal, or on Windows by an exception's code, not a panic's 101.
    let said = String::from_utf8_lossy(&child.stdout).into_owned();
    assert_ne!(child.status.code(), Some(101), "{said}");
    assert!(!child.status.success(), "{said}");
}
