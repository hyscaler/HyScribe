// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use std::time::Instant;

use crate::Limits;
use crate::tests::{TestSite, load};

fn spend(request: &Request, spent: Duration) {
    if let Some(ledger) = request.0.ledgers.first() {
        lock(ledger).spent = spent;
    }
}

fn faults(request: &Request) -> Vec<Fault> {
    request
        .reports()
        .into_iter()
        .map(|report| report.fault)
        .collect()
}

#[test]
fn a_call_gets_what_is_left_of_the_budget() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(
        request.filter("ext_echo", Value::Int(1), &[]),
        Value::Int(1)
    );
    spend(&request, Duration::from_millis(240));
    // The budget is computed, not timed: what is left of the request's, and
    // less than the call's own deadline.
    let extension = &request.0.extensions.list[0];
    let left = Shared::budget(extension, request.0.ledger(0));
    assert_eq!(
        left,
        extension.limits.request() - Duration::from_millis(240)
    );
    assert!(left < extension.limits.call());
    let started = Instant::now();
    assert_eq!(
        request.filter("ext_loop", Value::Int(2), &[]),
        Value::Int(2)
    );
    // A loaded machine only makes the call longer, so it is bounded below.
    assert!(started.elapsed() >= left - Duration::from_millis(1));
    assert_eq!(faults(&request), [Fault::Timeout]);
    Ok(())
}

#[test]
fn a_spent_budget_ends_the_extension_s_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    spend(&request, Duration::from_millis(250));
    assert_eq!(
        request.filter("ext_echo", Value::Int(1), &[]),
        Value::Int(1)
    );
    assert_eq!(
        request.filter("ext_echo", Value::Int(2), &[]),
        Value::Int(2)
    );
    assert_eq!(faults(&request), [Fault::Timeout]);
    Ok(())
}

#[test]
fn filters_run_among_core_s_callbacks_by_priority() -> Result<(), Fault> {
    use hyscribe_model::hooks::{Dispatch, apply_filters_core, core_removed, scoped};
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let dispatch: Arc<dyn Dispatch> = Arc::new(loaded.request(&site));
    let core = |upto: Option<i32>, mut value: Vec<u8>| {
        let step = match upto {
            Some(upto) => format!("[core<={upto}]"),
            None => "[core rest]".to_string(),
        };
        value.extend_from_slice(step.as_bytes());
        value
    };
    let run = || apply_filters_core("the_content", b"x".to_vec(), &mut { core });
    // The extension's callbacks at 9 and 10 run after core's of the same
    // priority; its priority 9 one does nothing with the page hooks off.
    let (content, removed) = scoped(&dispatch, || {
        (run(), core_removed("the_content", "wpautop", 10))
    });
    assert_eq!(
        String::from_utf8_lossy(&content),
        "x[core<=9][core<=10]<!-- ext -->[core rest]"
    );
    assert!(!removed);
    // With them on, it takes wptexturize and wpautop off at 9, and the
    // answer of a callback that is not text changes nothing.
    site.set_option("ext_hooks", "on");
    let content = scoped(&dispatch, || {
        assert!(!core_removed("the_content", "wpautop", 10));
        let content = run();
        assert!(core_removed("the_content", "wpautop", 10));
        assert!(core_removed("the_content", "wptexturize", 10));
        assert!(!core_removed("the_content", "wpautop", 11));
        content
    });
    let text = String::from_utf8_lossy(&content);
    assert!(text.starts_with("x[core<=9]<!--ext9-->"), "{text}");
    assert!(
        text.ends_with("[core<=10]<!-- ext -->[core rest]"),
        "{text}"
    );
    let by_filter = loaded.request(&site);
    let answer = by_filter.filtering("ext_echo", Value::Int(1), &[], &mut |_, v| v);
    assert_eq!(answer, Value::Int(1));
    Ok(())
}

#[test]
fn the_subsystems_hook_points_reach_the_extensions() -> Result<(), Fault> {
    use hyscribe_model::hooks::{Dispatch, apply_filters, do_action, scoped};
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let dispatch: Arc<dyn Dispatch> = Arc::new(loaded.request(&site));
    assert!(dispatch.attached("the_content"));
    assert!(!dispatch.attached("the_title"));
    let (content, order, title) = scoped(&dispatch, || {
        do_action("ext_action", &[&"w".to_string(), &2_i64]);
        (
            apply_filters("the_content", String::from("<p>x</p>"), &[]),
            apply_filters("ext_order", b"".to_vec(), &[]),
            apply_filters("the_title", String::from("Hi"), &[]),
        )
    });
    assert_eq!(content, "<p>x</p><!-- ext -->");
    assert_eq!(order, b"ab");
    assert_eq!(title, "Hi");
    assert_eq!(site.logged(), ["ext:seen"]);
    assert_eq!(apply_filters("the_content", String::from("x"), &[]), "x");
    Ok(())
}
