// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::long_calls::Call;
use crate::request::Fired;
use hyscribe_model::hooks::Unrun;

const AJAX: &str = "wp_ajax_ext_echo";
const FORM: &str = "parse_request";

fn shop(host: Host) -> Result<Loaded, Fault> {
    let names = "parse_request:action=order wp_ajax_ext_echo /ext/v1/form";
    shop_with(host, names, 50)
}

fn shop_with(host: Host, names: &str, call_ms: i64) -> Result<Loaded, Fault> {
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let mut grants = grants();
    grants.long_calls = guest::names(names);
    let extension = host.load(Package {
        kind: manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: component(),
        grants,
        limits: Limits::asked(&[("request_ms", 2000), ("call_ms", call_ms)]).unwrap(),
        folder: folder.path(),
    })?;
    Ok(Loaded {
        host,
        extensions: Arc::new(Extensions::new(vec![Arc::new(extension)])),
        folders: vec![folder],
    })
}

fn checkout(mode: &str, sent: &str) -> Arc<TestSite> {
    let site = TestSite::new();
    site.set_option("ext_hooks", mode);
    *held(&site.superglobals) = Arc::new(Superglobals {
        server: vec![("REMOTE_ADDR".into(), b"192.0.2.1".to_vec())],
        post: Value::Array(vec![(Key::String(b"action".to_vec()), text("order"))]),
        request: Value::Array(vec![(Key::String(b"nonce".to_vec()), text(sent))]),
        ..Superglobals::default()
    });
    site
}

/// Statement bounds in milliseconds. The clock stands still, so these are
/// exact, including the unchanged 500 ms ceiling on a single statement.
fn bounds(site: &TestSite) -> Vec<u64> {
    let mut log = held(&site.log);
    log.drain(..)
        .filter(|line| line.starts_with("statement "))
        .map(|line| {
            line.split_whitespace()
                .rev()
                .nth(2)
                .unwrap()
                .parse()
                .unwrap()
        })
        .collect()
}

#[test]
fn only_a_sent_nonce_promotes_the_named_form_callback() -> Result<(), Fault> {
    let loaded = shop(stepping(0, 0)?.0)?;
    for (mode, nonce, after) in [
        ("checkout", "nonce-checkout", 500),
        ("checkout-old", "nonce-checkout-old", 500),
        ("checkout-bad", "nonce-checkout-bad", 50),
        ("checkout", "another", 50),
    ] {
        let site = checkout(mode, nonce);
        site.set_user(0);
        let request = loaded.request(&site);
        request.front_post();
        request.action(FORM, &[]);
        assert_eq!(request.reports(), []);
        assert_eq!(bounds(&site), [50, after], "{mode} {nonce}");
        assert!(held(&loaded.host.long_calls).is_empty());
    }
    let site = checkout("checkout", "nonce-checkout");
    let request = loaded.request(&site);
    request.action(FORM, &[]);
    assert_eq!(bounds(&site), [50, 50]);
    request.front_post();
    request.filter(FORM, Value::Null, &[]);
    assert_eq!(bounds(&site), [50, 50]);
    for fired in [Fired::Step, Fired::PrintStep] {
        let chain = request.0.chain(FORM);
        request.0.fire(FORM, chain, &mut [], fired);
        assert_eq!(bounds(&site), [50, 50]);
    }
    request.action(FORM, &[]);
    assert_eq!(bounds(&site), [500, 500]);
    assert_eq!(
        request.callback("ext", callback("ParseRequest"), FORM, &[]),
        Some(Value::Int(1))
    );
    assert_eq!(bounds(&site), [50, 50]);
    request.action(AJAX, &[]);
    assert_eq!(bounds(&site), [50, 50]);
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn a_checked_form_needs_a_client_address() -> Result<(), Fault> {
    let loaded = shop(stepping(0, 0)?.0)?;
    let site = checkout("checkout", "nonce-checkout");
    let mut globals = (*site.superglobals()).clone();
    globals.server.clear();
    *held(&site.superglobals) = Arc::new(globals);
    let request = loaded.request(&site);
    request.front_post();
    request.action(FORM, &[]);
    assert_eq!(bounds(&site), [50, 50]);
    assert_eq!(request.reports(), []);
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

#[test]
fn naming_a_form_does_not_read_the_superglobals_on_a_page_view() -> Result<(), Fault> {
    let page = || {
        let site = TestSite::new();
        // The guest's second parse_request callback otherwise reads $_POST itself.
        site.set_option("ext_hooks", "public");
        site
    };
    let loaded = shop(stepping(0, 0)?.0)?;
    let site = page();
    let request = loaded.request(&site);
    request.action(FORM, &[]);
    assert!(!site.read_superglobals.load(Ordering::Relaxed));
    request.front_post();
    request.action(FORM, &[]);
    assert!(site.read_superglobals.load(Ordering::Relaxed));
    assert_eq!(request.reports(), []);
    let plain = shop_with(stepping(0, 0)?.0, "", 50)?;
    let site = page();
    let request = plain.request(&site);
    request.front_post();
    request.action(FORM, &[]);
    assert!(!site.read_superglobals.load(Ordering::Relaxed));
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn a_filter_on_a_fired_action_and_render_callbacks_keep_their_limit() -> Result<(), Fault> {
    let mut loaded = shop(stepping(0, 0)?.0)?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let registered = &mut Arc::get_mut(&mut extensions.list[0]).unwrap().registered;
    let mut hooks = registered.hooks.iter_mut();
    let hook = hooks.find(|h| h.hook == FORM).unwrap();
    hook.action = false;
    let callback = hook.callback;
    let mut hooks = registered.hooks.iter_mut();
    hooks.find(|h| h.hook == "init").unwrap().callback = callback;
    registered.shortcodes.push((FORM.into(), callback));
    let block = registered.blocks.len();
    registered.blocks.push(crate::extension::Block {
        path: FORM.into(),
        render: Some(callback),
        skips_inner: false,
    });
    let site = checkout("checkout", "nonce-checkout");
    let request = loaded.request(&site);
    request.front_post();
    request.0.vouch(0, 7);
    request.action("init", &[]);
    assert_eq!(bounds(&site), [50, 50]);
    request.action(FORM, &[]);
    assert_eq!(bounds(&site), [50, 50]);
    let answer = Some(Value::Int(1));
    assert_eq!(request.shortcode(FORM, Value::Null, Value::Null), answer);
    assert_eq!(bounds(&site), [50, 50]);
    let args = [Value::Null, Value::Null, Value::Null];
    assert_eq!(request.block(0, block, args), answer);
    assert_eq!(bounds(&site), [50, 50]);
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn a_checked_route_needs_its_own_name() -> Result<(), Fault> {
    let loaded = shop_with(stepping(0, 0)?.0, "/ext/v1/need", 500)?;
    let site = checkout("checkout", "absent");
    let request = loaded.request(&site);
    let (place, route) = request
        .routes()
        .into_iter()
        .find(|(_, route)| route.full() == "/ext/v1/form")
        .unwrap();
    let answer = request.route_call(place, route.callback, &[], Some(true));
    assert_eq!(answer, Ok(Some(Value::Int(1))));
    assert!(!site.logged().iter().any(|line| line == "handler deadline"));
    assert_eq!(bounds(&site), [500, 500]);
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn ajax_uses_only_its_own_check_and_releases_its_slot() -> Result<(), Fault> {
    let loaded = shop(stepping(0, 0)?.0)?;
    let site = checkout("checkout", "nonce-checkout");
    let ajax = || {
        let request = loaded.request(&site);
        request.ajax_action(AJAX);
        request.0.vouch(1, 7);
        request.0.vouch(0, 8);
        assert!(request.printing(AJAX, &[], &mut |_| Vec::new()).is_empty());
        request
    };
    let mut other = Call::new(&loaded.host.long_calls, &site.superglobals()).unwrap();
    assert!(other.admit());
    assert_eq!(ajax().reports(), []);
    assert_eq!(bounds(&site), [50, 50]);
    drop(other);
    site.set_option("ext_hooks", "checkout-trap");
    let mut globals = (*site.superglobals()).clone();
    globals.request = Value::Array(vec![(Key::Int(0), text("nonce-checkout-trap"))]);
    *held(&site.superglobals) = Arc::new(globals);
    let trapped = ajax();
    assert!(matches!(trapped.reports()[0].fault, Fault::Trap(_)));
    assert_eq!(bounds(&site), [50, 500]);
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

#[test]
fn only_the_rest_handler_gets_the_rest_check() -> Result<(), Fault> {
    let loaded = shop(stepping(0, 0)?.0)?;
    let site = checkout("checkout", "absent");
    for (nonce, time) in [(Some(true), 500), (Some(false), 50), (None, 50)] {
        let request = loaded.request(&site);
        let (place, route) = request
            .routes()
            .into_iter()
            .find(|(_, route)| route.full() == "/ext/v1/form")
            .unwrap();
        let answer = request.route_call(place, route.callback, &[], nonce);
        assert_eq!(answer, Ok(Some(Value::Int(1))));
        assert_eq!(
            site.logged().iter().any(|line| line == "handler deadline"),
            nonce.is_some()
        );
        assert_eq!(bounds(&site), [time, time]);
        assert_eq!(request.reports(), []);
    }
    let request = loaded.request(&site);
    let (place, route) = request
        .routes()
        .into_iter()
        .find(|(_, route)| route.full() == "/ext/v1/form")
        .unwrap();
    let permission = request.route_call(place, route.permission, &[], Some(true));
    assert_eq!(permission, Ok(Some(Value::Bool(true))));
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn epochs_stop_a_checked_guest_even_without_another_host_call() -> Result<(), Fault> {
    let loaded = shop(Host::new()?)?;
    let site = checkout("checkout-spin", "nonce-checkout-spin");
    let request = loaded.request(&site);
    request.ajax_action(AJAX);
    let began = Instant::now();
    request.action(AJAX, &[]);
    assert!(began.elapsed() >= Duration::from_millis(1_950));
    assert!(matches!(
        request.reports()[0].fault,
        Fault::Timeout | Fault::Stalled
    ));
    assert_eq!(bounds(&site)[1], 500);
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

/// Only one callback of a plugin is admitted for a longer call in a request;
/// later callbacks of that plugin keep their ordinary budget, while another
/// plugin still gets its own, and an unadmitted call does not spend the turn.
#[test]
fn only_one_longer_call_per_plugin_in_a_request() -> Result<(), Fault> {
    let host = stepping(0, 0)?.0;
    let mut folders = Vec::new();
    let mut list = Vec::new();
    for slug in ["ext", "other"] {
        let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
        let mut grants = grants();
        grants.long_calls = guest::names("parse_request:action=order");
        let extension = host.load(Package {
            kind: manifest::Kind::Plugin,
            sdk: "0.10",
            slug,
            wasm: component(),
            grants,
            limits: Limits::asked(&[("request_ms", 2000), ("call_ms", 50)]).unwrap(),
            folder: folder.path(),
        })?;
        folders.push(folder);
        list.push(Arc::new(extension));
    }
    let first = Arc::get_mut(&mut list[0]).unwrap();
    let hook = first
        .registered
        .hooks
        .iter()
        .find(|h| h.hook == FORM && h.action)
        .unwrap()
        .clone();
    first.registered.hooks.push(hook);
    let loaded = Loaded {
        host,
        extensions: Arc::new(Extensions::new(list)),
        folders,
    };

    let site = checkout("checkout", "nonce-checkout");
    let request = loaded.request(&site);
    request.front_post();
    request.action(FORM, &[]);
    assert_eq!(request.reports(), []);
    // Plugin 0 callback 1 admitted ([50, 500]), plugin 0 callback 2 ordinary
    // ([50, 50]), plugin 1 callback 1 admitted ([50, 500]).
    assert_eq!(bounds(&site), [50, 500, 50, 50, 50, 500]);
    assert!(held(&loaded.host.long_calls).is_empty());

    // A first callback that was not admitted leaves the plugin's turn unused.
    let site = checkout("checkout", "wrong");
    let request = loaded.request(&site);
    request.front_post();
    request.action(FORM, &[]);
    assert_eq!(bounds(&site), [50, 50, 50, 50, 50, 50]);
    let mut globals = (*site.superglobals()).clone();
    let key = Key::String(b"nonce".to_vec());
    globals.request = Value::Array(vec![(key, text("nonce-checkout"))]);
    *held(&site.superglobals) = Arc::new(globals);
    request.action(FORM, &[]);
    assert_eq!(request.reports(), []);
    assert_eq!(bounds(&site), [50, 500, 50, 50, 50, 500]);
    Ok(())
}

/// A manual wall clock (0 ms CPU) for deterministic longer-call tests.
#[derive(Default)]
struct WallClock(AtomicU64);

impl WallClock {
    fn set(&self, ms: u64) {
        self.0.store(ms, Ordering::Relaxed);
    }
}

impl Clock for WallClock {
    fn wall(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::Relaxed))
    }

    fn ran(&self) -> Duration {
        Duration::ZERO
    }
}

fn manual_shop() -> Result<(Loaded, Arc<WallClock>), Fault> {
    let clock = Arc::new(WallClock::default());
    let mut host = Host::new()?;
    host.clock = clock.clone();
    let loaded = shop(host)?;
    Ok((loaded, clock))
}

/// Whether one callback was stopped at the end of its time, and nothing else.
fn timed_out(reports: &[Report]) -> bool {
    matches!(
        reports,
        [Report {
            fault: Fault::Stalled | Fault::Timeout,
            ..
        }]
    )
}

fn run_route(ext: &Loaded, site: &Arc<TestSite>) -> (Result<Option<Value>, Unrun>, Vec<Report>) {
    let request = ext.request(site);
    let (place, route) = request
        .routes()
        .into_iter()
        .find(|(_, route)| route.full() == "/ext/v1/form")
        .unwrap();
    let answer = request.route_call(place, route.callback, &[], Some(true));
    (answer, request.reports())
}

/// A host call that commits past the deadline grants 100 ms once, during which
/// reads succeed and writes or HTTP requests are refused; failed commits,
/// uncommitted writes inside a transaction and reads get no grace.
#[test]
fn a_committed_write_gets_post_commit_grace_without_more_writes() -> Result<(), Fault> {
    let (loaded, clock) = manual_shop()?;

    // 1. transactions.commit succeeds past 2000 ms -> 100 ms grace, writes/HTTP blocked.
    clock.set(0);
    let site = checkout("checkout-commit", "nonce-checkout-commit");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "commit" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Ok(Some(text("true,true,true,true,true,true"))));
    assert_eq!(reports, []);
    assert_eq!(site.option("ext"), Some(text("in-tx")));
    let log = site.logged();
    let insert = "INSERT INTO wp_ext_log";
    assert!(!log.iter().any(|line| line.starts_with("fetch ")));
    assert!(!log.iter().any(|line| line.contains(insert)));

    // 2. transactions.commit fails past 2000 ms -> no grace.
    clock.set(0);
    let site = checkout("checkout-commit", "nonce-checkout-commit");
    site.set_option("ext_sql", "commit");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "commit" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Err(Unrun));
    assert!(timed_out(&reports));

    // 3. Standalone option write commits past 2000 ms -> grace, writes/HTTP blocked.
    clock.set(0);
    let site = checkout("checkout-autocommit", "nonce-checkout-autocommit");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "option:ext" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Ok(Some(text("true,true,true,true,true,true"))));
    assert_eq!(reports, []);
    assert_eq!(site.option("ext"), Some(text("saved")));

    // 4. Standalone SQL INSERT commits past 2000 ms -> grace, writes/HTTP blocked.
    clock.set(0);
    let site = checkout("checkout-sql-autocommit", "nonce-checkout-sql-autocommit");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event.starts_with("statement:INSERT") {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Ok(Some(text("true,true,true,true,true,true"))));
    assert_eq!(reports, []);

    // 5. Option write inside an open transaction past 2000 ms -> no grace, rolled back.
    clock.set(0);
    let site = checkout("checkout-in-tx", "nonce-checkout-in-tx");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "option:ext" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Err(Unrun));
    assert!(timed_out(&reports));
    let rolled = |line: &String| line == "rollback Transaction";
    assert!(site.logged().iter().any(rolled));

    // 6. SQL INSERT inside an open transaction past 2000 ms -> no grace, rolled back.
    clock.set(0);
    let site = checkout("checkout-in-tx-sql", "nonce-checkout-in-tx-sql");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event.starts_with("statement:INSERT") {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Err(Unrun));
    assert!(timed_out(&reports));
    let rolled = |line: &String| line == "rollback Transaction";
    assert!(site.logged().iter().any(rolled));

    // 7. Standalone SQL SELECT past 2000 ms -> no grace.
    clock.set(0);
    let site = checkout("checkout-select", "nonce-checkout-select");
    let c = clock.clone();
    let seen = Arc::new(AtomicU64::new(0));
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event.starts_with("statement:SELECT") && seen.fetch_add(1, Ordering::Relaxed) == 2 {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Err(Unrun));
    assert!(timed_out(&reports));

    // 8. images.save_attachment returning Ok(9) past 2000 ms -> grace.
    clock.set(0);
    let site = checkout("checkout-img-ok", "nonce-checkout-img-ok");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "edit_image" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(
        answer,
        Ok(Some(text("Ok(9):true,true,true,true,true,true")))
    );
    assert_eq!(reports, []);

    // 9. images.save_attachment returning Err(WP_Error) past 2000 ms -> no grace.
    clock.set(0);
    let site = checkout("checkout-img-err", "nonce-checkout-img-err");
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "edit_image" {
            c.set(2050);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Err(Unrun));
    assert!(timed_out(&reports));
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

/// A callback that already returned its answer keeps it even if the wall clock
/// crossed the deadline right as it returned.
#[test]
fn a_callback_that_returned_keeps_its_answer_past_the_deadline() -> Result<(), Fault> {
    struct ExpireOnReturn {
        countdown: AtomicU64,
        armed: AtomicBool,
        reached: AtomicU64,
    }
    impl Clock for ExpireOnReturn {
        fn wall(&self) -> Duration {
            if !self.armed.load(Ordering::Relaxed) {
                return Duration::ZERO;
            }
            let ord = Ordering::Relaxed;
            let next = |n: u64| n.checked_sub(1);
            let left = self.countdown.try_update(ord, ord, next);
            let ms = match left {
                Ok(n) if n > 0 => 1500,
                _ => 2050,
            };
            self.reached.store(ms, Ordering::Relaxed);
            Duration::from_millis(ms)
        }
        fn ran(&self) -> Duration {
            Duration::ZERO
        }
    }

    let clock = Arc::new(ExpireOnReturn {
        countdown: AtomicU64::new(5),
        armed: AtomicBool::new(false),
        reached: AtomicU64::new(0),
    });
    let mut host = Host::new()?;
    host.clock = clock.clone();
    let loaded = shop(host)?;
    let site = checkout("checkout", "nonce-checkout");
    let seen = Arc::new(AtomicU64::new(0));
    let c = clock.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event.starts_with("statement:SELECT") && seen.fetch_add(1, Ordering::Relaxed) == 1 {
            c.armed.store(true, Ordering::Relaxed);
        }
    }));
    let (answer, reports) = run_route(&loaded, &site);
    assert_eq!(answer, Ok(Some(Value::Int(1))));
    assert_eq!(reports, []);
    assert_eq!(clock.reached.load(Ordering::Relaxed), 2050);
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

/// Spinning inside post-commit grace is stopped by epochs after ~100 ms.
#[test]
fn spinning_in_post_commit_grace_is_stopped_by_epochs() -> Result<(), Fault> {
    let loaded = shop(Host::new()?)?;
    let site = checkout("checkout-grace-spin", "nonce-checkout-grace-spin");
    *held(&site.on_call) = Some(Arc::new(|event| {
        if event == "option:ext" {
            std::thread::sleep(Duration::from_millis(2_020));
        }
    }));
    let began = Instant::now();
    let (answer, reports) = run_route(&loaded, &site);
    let took = began.elapsed();
    assert_eq!(answer, Err(Unrun));
    assert_eq!(reports.len(), 1);
    assert!(took >= Duration::from_millis(2_080), "{took:?}");
    assert!(took < Duration::from_millis(2_800), "{took:?}");
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}

/// When all four places are taken, the callback drops its longer-call deadline
/// and runs on its ordinary budget, so host waits past 500 ms succeed and
/// freeing the places mid-call does not admit it.
#[test]
fn a_full_pool_leaves_the_call_on_its_ordinary_budget() -> Result<(), Fault> {
    let (loaded, clock) = manual_shop()?;
    let hold = |ip: &str| {
        let sent = Superglobals {
            server: vec![("REMOTE_ADDR".into(), ip.as_bytes().to_vec())],
            ..Superglobals::default()
        };
        let mut call = Call::new(&loaded.host.long_calls, &sent).unwrap();
        assert!(call.admit());
        call
    };
    let held_calls = Mutex::new(vec![
        hold("192.0.2.10"),
        hold("192.0.2.11"),
        hold("192.0.2.12"),
        hold("192.0.2.13"),
    ]);

    let site = checkout("checkout-http", "nonce-checkout-http");
    let c = clock.clone();
    let calls = Arc::new(held_calls);
    let to_drop = calls.clone();
    *held(&site.on_call) = Some(Arc::new(move |event| {
        if event == "fetch" {
            // Release all 4 places while in the host and pass 600 ms of wall time.
            held(&to_drop).clear();
            c.set(600);
        }
    }));
    let request = loaded.request(&site);
    request.front_post();
    request.action(FORM, &[]);
    assert_eq!(request.reports(), []);
    let log = site.logged();
    // Only the first statement, before verify_nonce tried to admit, ran under
    // the pre-check handler deadline.
    let is_deadline = |line: &&String| *line == "handler deadline";
    let deadlines = log.iter().filter(is_deadline).count();
    assert_eq!(deadlines, 1);
    assert_eq!(bounds(&site), [50, 50, 50]);
    assert!(held(&loaded.host.long_calls).is_empty());
    Ok(())
}
