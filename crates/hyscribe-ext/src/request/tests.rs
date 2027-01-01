// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use std::sync::Arc;
use std::time::Duration;

use crate::tests::{TestSite, load, load_stepping};
use crate::{Grants, Limits};

/// The admin's filters whose answers it prints as markup, by name and by
/// each pattern, and none of the others.
#[test]
fn admin_markup_filters_are_named() {
    let markup = [
        "admin_footer_text",
        "screen_settings",
        "post_row_actions",
        "plugin_action_links_a/a.php",
        "views_edit-post",
        "bulk_actions-edit-post",
        "manage_posts_columns",
        "manage_category_custom_column",
        "default_avatar_select",
        "avatar_defaults",
        "enter_title_here",
        "wp_editor_settings",
        "get_avatar",
        "wp_prepare_attachment_for_js",
        "wp_privacy_personal_data_erasure_page",
        "the_content",
    ];
    for hook in markup {
        assert!(admin_markup_filter(hook), "{hook}");
    }
    let other = [
        "the_editor_content",
        "row_actions_x",
        "my_plugin_action_links",
        "my_views_x",
        "my_bulk_actions-x",
        "manage_options",
        "posts_columns",
        "category_custom_column",
    ];
    for hook in other {
        assert!(!admin_markup_filter(hook), "{hook}");
    }
}

/// On an hs-admin screen a string with a tag passes the admin's kses list,
/// in an array too; others, and every string off a screen, stay.
#[test]
fn admin_values_pass_kses_where_held() {
    let host = crate::Host::new().unwrap();
    let extensions = Arc::new(Extensions::new(Vec::new()));
    let site = TestSite::new();
    let dyn_site: Arc<dyn Site> = site.clone();
    let request = Request::new(&host, &extensions, dyn_site);
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let given = Value::Array(vec![
        (Key::Int(0), text("<b>a</b>")),
        (Key::Int(1), text("plain")),
        (Key::Int(2), Value::Int(3)),
    ]);
    assert!(!request.0.admin_held(0));
    assert_eq!(request.0.admin_shown(0, b"<b>".to_vec()), b"<b>");
    assert_eq!(request.0.admin_text(0, "<b>".into()), "<b>");
    site.screen.store(true, Ordering::Relaxed);
    assert!(request.0.admin_held(0));
    let expected = Value::Array(vec![
        (Key::Int(0), text("kses[<b>a</b>]")),
        (Key::Int(1), text("plain")),
        (Key::Int(2), Value::Int(3)),
    ]);
    assert_eq!(request.0.admin_value(given), expected);
    assert_eq!(request.0.admin_shown(0, b"<b>".to_vec()), b"kses[<b>]");
    assert_eq!(request.0.admin_text(0, "<b>".into()), "kses[<b>]");
    // A Help tab's content and the sidebar pass it too; the tab's title
    // is printed escaped and stays.
    lock(&request.0.help).page = Some(0);
    let tab = HelpTab {
        id: "t".into(),
        title: "<i>T</i>".into(),
        content: "<b>c</b>".into(),
        priority: 10,
    };
    let set = request.0.set_help(0, Some(tab), Some("<b>s</b>".into()));
    assert_eq!(set, Ok(()));
    let (tabs, sidebar) = request.help();
    let shown: Vec<_> = tabs
        .iter()
        .map(|tab| (tab.title.as_str(), tab.content.as_str()))
        .collect();
    assert_eq!(shown, [("<i>T</i>", "kses[<b>c</b>]")]);
    assert_eq!(sidebar, "kses[<b>s</b>]");
}

fn ms(ran: u64, wall: u64) -> Times {
    Times {
        ran: Duration::from_millis(ran),
        wall: Duration::from_millis(wall),
    }
}

fn spend(request: &Request, spent: Times) {
    if let Some(ledger) = request.0.ledgers.first() {
        lock(ledger).spent = Spent::default();
        lock(ledger).spent.add(spent);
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
    let loaded = load_stepping(5, 5, Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let extension = &request.0.extensions.list[0];
    assert_eq!(
        request.0.budget(extension, &request.0.ledger(0)),
        ms(50, 500)
    );
    // What is left of the request's, less than the call's own, on each
    // clock apart: wall time at ten times the budget.
    spend(&request, ms(240, 2_100));
    assert_eq!(
        request.0.budget(extension, &request.0.ledger(0)),
        ms(10, 400)
    );
    spend(&request, ms(240, 240));
    assert_eq!(
        request.0.budget(extension, &request.0.ledger(0)),
        ms(10, 500)
    );
    assert_eq!(
        request.filter("ext_loop", Value::Int(2), &[]),
        Value::Int(2)
    );
    assert_eq!(faults(&request), [Fault::Timeout]);
    Ok(())
}

#[test]
fn a_spent_budget_ends_the_extension_s_request() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    spend(&request, ms(250, 2_500));
    assert_eq!(
        request.filter("ext_echo", Value::Int(1), &[]),
        Value::Int(1)
    );
    assert_eq!(
        request.filter("ext_echo", Value::Int(2), &[]),
        Value::Int(2)
    );
    assert_eq!(faults(&request), [Fault::Timeout]);
    assert_eq!(loaded.record(0).map(|r| r.faults().len()), Some(1));
    // Wall time spent alone is the machine's: stopped, and not counted.
    let request = loaded.request(&TestSite::new());
    spend(&request, ms(200, 2_500));
    assert_eq!(
        request.filter("ext_echo", Value::Int(1), &[]),
        Value::Int(1)
    );
    assert_eq!(faults(&request), [Fault::Stalled]);
    assert_eq!(loaded.record(0).map(|r| r.faults().len()), Some(1));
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

fn caps(names: &[&str]) -> Value {
    let names = names.iter().zip(0..);
    Value::Array(
        names
            .map(|(name, n)| (Key::Int(n), Value::String(name.as_bytes().to_vec())))
            .collect(),
    )
}

/// `map_meta_cap` (SDK 0.8): each of the capabilities core asks for that an
/// extension maps is replaced by what it maps to, before its callbacks run;
/// a disabled extension maps none.
#[test]
fn own_capabilities_map_to_core_s() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert!(request.attached(MAP_META_CAP));
    let asked = [
        Value::String(b"ext_edit".to_vec()),
        Value::Int(1),
        caps(&[]),
    ];
    let mapped = request.filter(
        MAP_META_CAP,
        caps(&["ext_edit", "read", "ext_manage"]),
        &asked,
    );
    assert_eq!(mapped, caps(&["edit_posts", "read", "manage_options"]));
    let odd = Value::Array(vec![(Key::Int(3), Value::Int(1))]);
    let rekeyed = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    assert_eq!(request.filter(MAP_META_CAP, odd, &asked), rekeyed);
    assert_eq!(
        request.filter(MAP_META_CAP, Value::Null, &asked),
        Value::Null
    );
    let disabled = &loaded.extensions.list[0].disabled;
    disabled.store(true, std::sync::atomic::Ordering::Relaxed);
    // The test extension also has a callback of its own on the hook.
    assert!(request.attached(MAP_META_CAP));
    let kept = request.filter(MAP_META_CAP, caps(&["ext_edit"]), &asked);
    assert_eq!(kept, caps(&["ext_edit"]));
    Ok(())
}

/// A `map_meta_cap` callback runs for its extension's own capabilities and
/// its answer is taken only when it is a list of core ones; an extension
/// that maps a capability is attached to the hook with no callback on it.
#[test]
fn map_meta_cap_callbacks_run_for_own_capabilities() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let ask = |cap: &str| {
        let asked = [
            Value::String(cap.as_bytes().to_vec()),
            Value::Int(1),
            caps(&[]),
        ];
        request.filter(MAP_META_CAP, caps(&[cap]), &asked)
    };
    assert_eq!(ask("ext_probe"), caps(&["publish_posts"]));
    assert_eq!(ask("ext_bad"), caps(&["ext_bad"]));
    assert_eq!(ask("edit_pages"), caps(&["edit_pages"]));
    let bare = Arc::new(Extensions {
        list: loaded.extensions.list.clone(),
        pages: Vec::new(),
        failed: Vec::new(),
        chains: std::collections::BTreeMap::new(),
        block_names: std::collections::BTreeMap::new(),
        widget_names: std::collections::BTreeMap::new(),
        block_hooks: Vec::new(),
        others: Vec::new(),
        filters_types: false,
    });
    let request = Request::new(&loaded.host, &bare, site);
    assert!(request.attached(MAP_META_CAP));
    assert!(!request.attached("ext_echo"));
    bare.list[0]
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!request.attached(MAP_META_CAP));
    Ok(())
}

/// A `map_meta_cap` callback's answer is taken only as a list of core
/// capabilities.
#[test]
fn map_meta_cap_callbacks_map_to_core_s() {
    assert!(core_caps(Some(&caps(&["manage_options", "level_1"]))));
    assert!(core_caps(Some(&caps(&[]))));
    assert!(!core_caps(Some(&caps(&["read", "ext_cap"]))));
    let int = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    assert!(!core_caps(Some(&int)));
    assert!(!core_caps(Some(&Value::Null)));
    assert!(!core_caps(None));
}

/// What `has_cap()` fires `user_has_cap` with for user 1 and `cap`.
fn asks_of(cap: &str) -> [Value; 3] {
    let user = Value::Object {
        class: b"WP_User".to_vec(),
        properties: vec![(Key::String(b"ID".to_vec()), Value::Int(1))],
    };
    let mut named = vec![(Key::Int(0), Value::String(cap.as_bytes().to_vec()))];
    named.push((Key::Int(1), Value::Int(1)));
    [caps(&[cap]), Value::Array(named), user]
}

fn holding(caps: &[(&str, bool)]) -> Value {
    let caps = caps.iter();
    let caps = caps.map(|(cap, on)| (Key::String(cap.as_bytes().to_vec()), Value::Bool(*on)));
    Value::Array(caps.collect())
}

/// A `user_has_cap` callback has a say in the checks of its extension's own
/// capabilities, is not run for another, and changes no other; a disabled
/// extension's has none.
#[test]
fn user_has_cap_callbacks_decide_own_capabilities() -> Result<(), Fault> {
    let site = TestSite::new();
    site.set_option("ext_hooks", "user-hooks");
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&site);
    let dispatch: &dyn hyscribe_model::hooks::Dispatch = &request;
    let decides = |cap: &str| dispatch.decides_caps(&[cap.to_string()]);
    assert!(decides("ext_lent"));
    for other in ["manage_options", "administrator", "shop_own", "exist"] {
        assert!(!decides(other), "{other}");
    }
    let held = holding(&[("edit_posts", true), ("ext_cap", true), ("read", true)]);
    let ask = |cap: &str| request.filter(USER_HAS_CAP, held.clone(), &asks_of(cap));
    let lent = [
        ("edit_posts", true),
        ("read", true),
        ("ext_lent", true),
        ("ext_open", false),
        ("ext_cap", false),
    ];
    let mut got = ask("ext_lent").as_array().unwrap().to_vec();
    got.sort_by_key(|(key, _)| {
        lent.iter()
            .position(|(cap, _)| *key == Key::String(cap.as_bytes().to_vec()))
    });
    assert_eq!(Value::Array(got), holding(&lent));
    assert_eq!(ask("read"), held);
    assert_eq!(request.unrun(USER_HAS_CAP), 0);
    let disabled = &loaded.extensions.list[0].disabled;
    disabled.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(!dispatch.decides_caps(&["ext_lent".to_string()]));
    Ok(())
}

/// A callback that asks for its own capability while it is asked is entered
/// again as far as there are instances, then counted as not run.
#[test]
fn user_has_cap_past_its_instances_is_not_answered() -> Result<(), Fault> {
    let site = TestSite::new();
    site.set_option("ext_hooks", "user-hooks");
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&site);
    let held = holding(&[("edit_posts", true)]);
    let ask = || request.filter(USER_HAS_CAP, held.clone(), &asks_of("ext_lent"));
    let own = request.0.slots[0].try_lock().unwrap();
    assert_ne!(ask(), held);
    assert_eq!(request.unrun(USER_HAS_CAP), 0);
    let nested: Vec<_> = request
        .0
        .nested
        .iter()
        .map(|slots| slots[0].try_lock().unwrap())
        .collect();
    assert_eq!(ask(), held);
    assert_eq!(request.unrun(USER_HAS_CAP), 1);
    drop((own, nested));
    assert_ne!(ask(), held);
    Ok(())
}

#[test]
fn a_comment_filter_past_its_instances_leaves_no_comments() -> Result<(), Fault> {
    let mut loaded = load(&["ext"], Limits::default())?;
    let chains = &mut Arc::get_mut(&mut loaded.extensions).unwrap().chains;
    let echo = chains["ext_echo"].clone();
    for hook in COMMENT_CLAUSES {
        chains.insert(hook.into(), echo.clone());
    }
    let request = loaded.request(&TestSite::new());
    let args = Value::Array(Vec::new());
    let limits = |hook| request.comment_limits(hook, &args);
    *lock(&request.0.comment_limits) = CommentLimits::nothing();
    let own = request.0.slots[0].try_lock().unwrap();
    assert!(limits("comments_clauses").is_empty());
    assert_eq!(request.0.nested_made(), 1);
    let nested: Vec<_> = request
        .0
        .nested
        .iter()
        .map(|slots| slots[0].try_lock().unwrap())
        .collect();
    for hook in COMMENT_CLAUSES {
        assert_eq!(limits(hook), CommentLimits::nothing());
        assert_eq!(request.unrun(hook), 1);
    }
    drop((own, nested));
    for hook in COMMENT_CLAUSES {
        assert!(limits(hook).is_empty());
        assert_eq!(request.unrun(hook), 1);
    }
    assert!(lock(&request.0.comment_limits).is_nothing());
    Ok(())
}

/// An answer carries 12288 bytes of cookies and headers from all the
/// extensions, whoever sent them; a cookie set again counts once.
#[test]
fn an_answer_s_bytes_are_shared_by_the_extensions() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let full = Err(FULL.to_string());
    let request = loaded.request(&site);
    let long = "v".repeat(1023);
    for _ in 0..10 {
        assert_eq!(request.0.send(0, "x", &long), Ok(()));
    }
    let cookie = |len: usize| Cookie {
        name: "a".into(),
        value: vec![b'c'; len],
        expires: 0,
        scripts: false,
    };
    assert_eq!(request.0.send(1, "x", &long), Ok(()));
    assert_eq!(request.0.send(1, "x", &"v".repeat(976)), full);
    assert_eq!(request.0.set_cookie(1, cookie(851)), full);
    assert_eq!(request.0.send(1, "x", &"v".repeat(975)), Ok(()));
    assert_eq!(request.0.nocache(1), full);
    assert_eq!(request.0.set_cookie(1, cookie(0)), full);
    let request = loaded.request(&site);
    for _ in 0..8 {
        assert_eq!(request.0.send(0, "x", &long), Ok(()));
    }
    // A cookie set again by its own extension counts once.
    for _ in 0..2 {
        assert_eq!(request.0.set_cookie(1, cookie(3934)), Ok(()));
    }
    assert_eq!(request.0.nocache(0), full);
    assert_eq!(request.0.set_cookie(1, cookie(3806)), Ok(()));
    assert_eq!(request.0.nocache(0), Ok(()));
    // Another extension's of the same name is a cookie of its own.
    assert_eq!(request.0.set_cookie(0, cookie(0)), full);
    let sending = request.sending();
    assert_eq!((sending.cookies.len(), sending.headers.len()), (1, 9));
    Ok(())
}

/// Two extensions set one name, as overlapping grants (`ext_*` and
/// `ext_a_*`) let them: neither replaces the other's, each its own.
#[test]
fn a_cookie_of_another_extension_stays() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let cookie = |value: &[u8]| Cookie {
        name: "ext_a_1".into(),
        value: value.to_vec(),
        expires: 0,
        scripts: false,
    };
    assert_eq!(request.0.set_cookie(0, cookie(b"first")), Ok(()));
    assert_eq!(request.0.set_cookie(1, cookie(b"second")), Ok(()));
    assert_eq!(request.0.set_cookie(1, cookie(b"third")), Ok(()));
    let values: Vec<Vec<u8>> = request
        .sending()
        .cookies
        .into_iter()
        .map(|c| c.value)
        .collect();
    assert_eq!(values, [b"first".to_vec(), b"third".to_vec()]);
    Ok(())
}

/// An extension's 16 cookies are its own count: another extension of the
/// request still sets its own.
#[test]
fn each_extension_counts_its_own_cookies() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let cookie = |name: String| Cookie {
        name,
        value: Vec::new(),
        expires: 0,
        scripts: false,
    };
    for n in 0..16 {
        assert_eq!(request.0.set_cookie(1, cookie(format!("c{n}"))), Ok(()));
    }
    let many = Err("an extension sets at most 16 cookies of 8192 bytes".to_string());
    assert_eq!(request.0.set_cookie(1, cookie("e".into())), many);
    assert_eq!(request.0.set_cookie(0, cookie("d".into())), Ok(()));
    assert_eq!(request.sending().cookies.len(), 17);
    Ok(())
}

/// A filtered array's entries go with the extension that set each, core's
/// and one only passed on as they were, and the same name added twice apart.
#[test]
fn entries_are_credited_to_who_set_them() -> Result<(), Fault> {
    let loaded = load(&["ext", "ext-b"], Limits::default())?;
    let site = TestSite::new();
    let name = |name: &str| Some(name.as_bytes().to_vec());
    let entry = |name, value: &str, by| Credited {
        name,
        value: value.into(),
        by,
    };
    let string = |text: &str| Value::String(text.into());
    let core = || {
        Value::Array(vec![
            (Key::String(b"X-A".to_vec()), string("1")),
            (Key::String(b"X-N".to_vec()), Value::Int(2)),
            (Key::String(b"X-F".to_vec()), Value::Bool(false)),
        ])
    };
    let page = |request: &Request| -> Vec<Credited> {
        let all = request.credited("wp_headers", core()).into_iter();
        all.filter(|e| e.name == name("X-Ext-Page")).collect()
    };
    let request = loaded.request(&site);
    let given = [entry(name("X-A"), "1", None), entry(name("X-N"), "2", None)];
    assert_eq!(request.credited("wp_headers", core()), given);
    assert_eq!(request.credited("ext_missing", core()), given);
    assert_eq!(request.credited("ext_missing", Value::Null), []);
    // Both answer the same value here, so it stays the first one's.
    for (state, twice) in [("by-each", true), ("by-first", false)] {
        site.set_option("ext_hooks", state);
        let request = loaded.request(&site);
        let set = page(&request);
        assert_eq!(set.iter().map(|e| e.by).collect::<Vec<_>>(), [Some(0)]);
        let link = Value::Array(vec![(Key::Int(0), string("Link"))]);
        let mut names = vec![entry(None, "Link", None), entry(None, "Nonce", Some(0))];
        if twice {
            names.push(entry(None, "Nonce", Some(1)));
        }
        assert_eq!(request.credited("rest_exposed_cors_headers", link), names);
    }
    Ok(())
}

/// A taxonomy object reads `hierarchical` with PHP's truthiness.
#[test]
fn a_taxonomy_object_reads_hierarchical_as_php_truthiness() {
    for (given, expected) in [(Value::Bool(false), false), (Value::Bool(true), true)] {
        let registered = Taxonomy {
            name: "ext_kind".into(),
            object_types: vec!["ext_item".into()],
            args: Value::Array(vec![(Key::String(b"hierarchical".to_vec()), given)]),
        };
        let Value::Object { properties, .. } = wp_taxonomy(&registered) else {
            panic!("a taxonomy object");
        };
        let hierarchical = hyscribe_phpser::lookup(&properties, "hierarchical");
        assert_eq!(hierarchical, Some(&Value::Bool(expected)));
    }
}

/// Where an extension prints an action, another's callback added as an action
/// prints its answer, and one added as a filter prints nothing.
#[test]
fn a_printed_step_prints_an_action_s_answer_alone() {
    let loaded = load(&["ext"], Limits::default()).unwrap();
    let request = loaded.request(&TestSite::new());
    let step = |hook: &str| {
        let entries = request.0.chain(hook).to_vec();
        let mut args = [Value::String(b"w".to_vec())];
        request.0.fire(hook, &entries, &mut args, Fired::PrintStep)
    };
    assert_eq!(step("ext_action"), b"seen:w");
    assert_eq!(step("ext_chain"), b"");
}

/// What the test extension is told of `args` on `hook`, loaded with `grants`:
/// its `ext_echo` callback answers its first argument, none when not called.
fn told(grants: crate::Grants, hook: &str, first: Value, rest: &[Value]) -> Option<Value> {
    let host = crate::Host::new().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let extension = host.load(crate::Package {
        kind: crate::manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: crate::tests::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    });
    let extensions = Arc::new(crate::Extensions::new(vec![Arc::new(extension.unwrap())]));
    let request = Request::new(&host, &extensions, TestSite::new());
    let mut args = vec![first];
    args.extend_from_slice(rest);
    let entries = request.0.chain("ext_echo").to_vec();
    // Printed, a call answers nothing when it is not made.
    if hook.ends_with("_user_meta") {
        let printed = request.0.fire(hook, &entries, &mut args, Fired::Print);
        return (!printed.is_empty()).then_some(Value::String(printed));
    }
    request.0.fire(hook, &entries, &mut args, Fired::Filter);
    args.into_iter().next()
}

/// An action about a user tells an extension only what its grants read: the
/// login under `[users] logins`, the profile under `profiles`, user meta as
/// `[users] meta` names it.
#[test]
fn user_actions_tell_what_the_grants_read() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let grants = || crate::Grants {
        user_meta: BTreeSet::from(["ext_title".to_string()]),
        ..crate::tests::grants()
    };
    let bare = || crate::Grants {
        profiles: false,
        logins: false,
        user_meta: BTreeSet::new(),
        database: crate::Tables::default(),
        ..grants()
    };
    let user = hyscribe_phpser::json_decode(
        br#"{"ID":1,"data":{"ID":"1","user_login":"ann","user_url":"u"},"user_login":"ann","first_name":"Ann"}"#,
    )
    .unwrap();
    let json = |value: Option<Value>| {
        String::from_utf8(hyscribe_phpser::json_encode(&value.unwrap()).unwrap()).unwrap()
    };
    assert_eq!(
        json(told(grants(), "profile_update", user.clone(), &[])),
        r#"{"ID":1,"data":{"ID":"1","user_login":"ann","user_url":"u"},"user_login":"ann"}"#
    );
    assert_eq!(
        json(told(bare(), "profile_update", user.clone(), &[])),
        r#"{"ID":1,"data":{"ID":"1"}}"#
    );
    // Another action's arguments are its own.
    assert_eq!(told(bare(), "ext_echo", user.clone(), &[]), Some(user));
    assert_eq!(
        told(grants(), "retrieve_password", text("ann"), &[]),
        Some(text("ann"))
    );
    assert_eq!(
        told(bare(), "retrieve_password", text("ann"), &[]),
        Some(text(""))
    );
    let meta = |key: &str| [Value::Int(1), text(key), text("v")];
    assert_eq!(
        told(grants(), "updated_user_meta", text("9"), &meta("ext_title")),
        Some(text("9"))
    );
    let other = told(
        grants(),
        "updated_user_meta",
        text("9"),
        &meta("first_name"),
    );
    assert_eq!(other, None);
}

/// The user meta keys a request lists are the user keys the extension holds a
/// `[users] meta` grant for: no post key, no key outside the grant, and never
/// one core keeps secret.
#[test]
fn the_users_meta_keys_are_those_granted() {
    use crate::{MetaKey, ObjectKind};
    let host = crate::Host::new().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let grants = crate::Grants {
        user_meta: BTreeSet::from(["ext_title".to_string(), "ext_note_*".to_string()]),
        ..crate::tests::grants()
    };
    let mut extension = host
        .load(crate::Package {
            kind: crate::manifest::Kind::Plugin,
            sdk: "0.10",
            slug: "ext",
            wasm: crate::tests::component(),
            grants,
            limits: Limits::default(),
            folder: folder.path(),
        })
        .unwrap();
    let key = |kind, name: &str| MetaKey {
        kind,
        subtype: String::new(),
        key: name.into(),
        args: Value::Null,
    };
    let granted = [
        key(ObjectKind::User, "ext_title"),
        key(ObjectKind::User, "ext_note_a"),
    ];
    extension.registered.meta = vec![
        granted[0].clone(),
        key(ObjectKind::User, "other"),
        key(ObjectKind::Post, "ext_title"),
        key(ObjectKind::User, "session_tokens"),
        granted[1].clone(),
    ];
    let extensions = Arc::new(crate::Extensions::new(vec![Arc::new(extension)]));
    let request = Request::new(&host, &extensions, TestSite::new());
    assert_eq!(request.user_meta_keys(), granted);
    // The post key stays with the posts.
    assert_eq!(
        request.post_meta_keys(),
        [key(ObjectKind::Post, "ext_title")]
    );
    extensions.list[0].disabled.store(true, Ordering::Relaxed);
    assert!(request.user_meta_keys().is_empty());
}

/// A cron event's request gives an extension granted `[hooks] background`
/// 30 seconds, less what it spent; one without the grant, and any request
/// that is not a cron event's, keeps the limits of a page.
#[test]
fn a_cron_event_runs_in_the_background_envelope() -> Result<(), Fault> {
    let loaded = load_stepping(5, 5, Limits::default())?;
    let page = loaded.request(&TestSite::new());
    let extension = &page.0.extensions.list[0];
    assert!(extension.grants.background);
    assert_eq!(page.0.budget(extension, &page.0.ledger(0)), ms(50, 500));
    let event = loaded.request(&TestSite::new()).in_background();
    assert_eq!(
        event.0.budget(extension, &event.0.ledger(0)),
        ms(30_000, 60_000)
    );
    spend(&event, ms(1_000, 2_000));
    assert_eq!(
        event.0.budget(extension, &event.0.ledger(0)),
        ms(29_000, 58_000)
    );
    // The same extension without the grant.
    let host = crate::Host::new()?;
    let folder = tempfile::tempdir().map_err(|e| Fault::Refused(e.to_string()))?;
    let grants = Grants {
        background: false,
        ..crate::tests::grants()
    };
    let plain = host.load(crate::Package {
        kind: crate::manifest::Kind::Plugin,
        sdk: "0.10",
        slug: "ext",
        wasm: crate::tests::component(),
        grants,
        limits: Limits::default(),
        folder: folder.path(),
    })?;
    let set = Arc::new(crate::Extensions::new(vec![Arc::new(plain)]));
    let site: Arc<dyn crate::Site> = TestSite::new();
    let event = Request::new(&host, &set, site).in_background();
    let extension = &event.0.extensions.list[0];
    assert_eq!(event.0.budget(extension, &event.0.ledger(0)), ms(50, 500));
    Ok(())
}

/// A hook a cron event fires sends its requests as a page's hook does: to a
/// granted host through the site's client, and not to another.
#[test]
fn a_cron_event_sends_http_requests() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let event = loaded.request(&site).in_background();
    event.action("ext_http", &[]);
    let logged = site.logged();
    assert!(
        logged.first().is_some_and(|line| line
            .starts_with("fetch Outgoing { method: \"POST\", url: \"https://api.test/verify\"")),
        "{logged:?}"
    );
    Ok(())
}

/// The `WP_Taxonomy` a count callback is handed keeps the arguments the
/// taxonomy was registered with, except `name`, `object_type` and
/// `hierarchical`, which it states itself from the registration.
#[test]
fn a_count_callback_s_taxonomy_object_states_its_own_name_types_and_hierarchy() {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let key = |key: &str| Key::String(key.into());
    let taxonomy = |hierarchical: Option<Value>| {
        let mut args = vec![
            (key("public"), Value::Bool(true)),
            (key("name"), text("spoofed")),
            (key("object_type"), text("spoofed")),
        ];
        args.extend(hierarchical.map(|value| (key("hierarchical"), value)));
        wp_taxonomy(&Taxonomy {
            name: "ext_tally".into(),
            object_types: vec!["ext_note".into(), "ext_item".into()],
            args: Value::Array(args),
        })
    };
    let properties = |value: Value| match value {
        Value::Object { class, properties } => {
            assert_eq!(class, b"WP_Taxonomy");
            properties
        }
        other => panic!("{other:?}"),
    };
    for (given, expected) in [
        (Some(Value::Bool(true)), true),
        (Some(Value::Int(1)), true),
        (Some(Value::Int(0)), false),
        (Some(text("")), false),
        (None, false),
    ] {
        assert_eq!(
            properties(taxonomy(given)),
            [
                (key("public"), Value::Bool(true)),
                (key("name"), text("ext_tally")),
                (
                    key("object_type"),
                    Value::Array(vec![
                        (Key::Int(0), text("ext_note")),
                        (Key::Int(1), text("ext_item")),
                    ])
                ),
                (key("hierarchical"), Value::Bool(expected)),
            ]
        );
    }
}

#[test]
fn option_actions_count_only_for_extensions_that_can_read_the_option() -> Result<(), Fault> {
    let mut loaded = load(&["ext", "ext-b"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let first = Arc::get_mut(&mut extensions.list[0]).unwrap();
    Arc::make_mut(&mut first.grants)
        .read_options
        .insert("admin_email".into());
    let request = loaded.request(&TestSite::new());
    let did = |hook: &str| [0, 1].map(|ext| request.0.did_action(ext, hook));
    for verb in ["add", "update", "delete"] {
        let hook = format!("{verb}_option_admin_email");
        request.action(&hook, &[Value::String(b"blogname".to_vec())]);
        assert_eq!(did(&hook), [1, 0]);
        let hook = format!("{verb}_option_wp_user_roles");
        request.action(&hook, &[]);
        assert_eq!(did(&hook), [0, 0]);
        let hook = format!("{verb}_option");
        for name in ["admin_email", "users_can_register", "mailserver_pass"] {
            request.action(&hook, &[Value::String(name.into())]);
        }
        assert_eq!(did(&hook), [2, 1]);
    }
    request.action("updated_option", &[Value::String(b"admin_email".to_vec())]);
    assert_eq!(did("updated_option"), [1, 0]);
    request.action("shutdown", &[]);
    assert_eq!(did("shutdown"), [1, 1]);
    Ok(())
}

/// An extension's widget form passes the admin's kses list without the item
/// whatever the request, as the block widgets editor asks the REST API for
/// it, and stays as it is with the item.
#[test]
fn a_held_widget_form_passes_kses() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;

    for granted in [false, true] {
        let mut loaded = load(&["ext"], Limits::default())?;
        let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
        let first = Arc::get_mut(&mut extensions.list[0]).unwrap();
        Arc::make_mut(&mut first.grants).admin_scripts = granted;
        let request = loaded.request(&TestSite::new());
        let form = request.widget_form("ext_widget", "3", &Value::Null);
        let form = String::from_utf8(form.unwrap()).unwrap();
        assert_eq!(form.starts_with("kses[<p><label"), !granted, "{form}");
        assert!(form.contains("<p><label"), "{form}");
    }
    Ok(())
}

/// A held answer of a script's filter is not taken; one of the editor's
/// settings or an avatar's keeps the setting it was handed, and has none
/// where it was handed none; one of a markup filter is what kses makes of it.
#[test]
fn held_answers_keep_what_runs_as_code() {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let marked = |value: Value| Value::Array(vec![(key("marked"), value)]);
    let attrs = || {
        let attr = (key("extra_attr"), text("onload=x()"));
        Value::Array(vec![attr, (key("alt"), text("a"))])
    };
    let script = text("<script>x()</script>");
    assert_eq!(
        admin_answer("script_loader_tag", None, script, marked),
        None
    );
    let inline = admin_answer("wp_inline_script_attributes", None, attrs(), marked);
    assert_eq!(inline, None);
    assert!(admin_markup_filter("the_title"));
    let footer = admin_answer("admin_footer_text", None, text("t"), marked);
    assert_eq!(footer, Some(marked(text("t"))));
    let given = Value::Array(vec![(key("extra_attr"), text(""))]);
    let kept = Value::Array(vec![(key("extra_attr"), text("")), (key("alt"), text("a"))]);
    let avatar = admin_answer("get_avatar_data", Some(&given), attrs(), marked);
    assert_eq!(avatar, Some(kept));
    // None handed, none kept; one the answer lacks is put back after it.
    let without = Value::Array(vec![(key("alt"), text("a"))]);
    assert_eq!(setting_kept("extra_attr", None, attrs()), without);
    let assets = Value::Array(vec![(key("__unstableResolvedAssets"), text("core"))]);
    let back = Value::Array(vec![
        (key("alt"), text("a")),
        (key("__unstableResolvedAssets"), text("core")),
    ]);
    let settings = setting_kept("__unstableResolvedAssets", Some(&assets), without);
    assert_eq!(settings, back);
    assert_eq!(
        setting_kept("extra_attr", Some(&given), text("x")),
        text("x")
    );
    let editor = kept_setting("block_editor_settings_all");
    assert_eq!(editor, Some("__unstableResolvedAssets"));
    assert_eq!(kept_setting("pre_get_avatar_data"), Some("extra_attr"));
    assert_eq!(kept_setting("the_content"), None);
}

/// A widget registered without `form()` has none and nothing to update, and
/// one whose callbacks the extension does not have prints and keeps nothing.
#[test]
fn a_widget_without_a_form_answers_none() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;

    for form in [None, Some((u32::MAX, u32::MAX))] {
        let mut loaded = load(&["ext"], Limits::default())?;
        let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
        let extension = Arc::get_mut(&mut extensions.list[0]).unwrap();
        extension.registered.widgets[0].form = form;
        let request = loaded.request(&TestSite::new());
        assert_eq!(request.widget_forms().len(), form.iter().count());
        assert!(request.widget_type("ext_widget").is_some());
        assert_eq!(request.widget_form("ext_widget", "3", &Value::Null), None);
        let instances = [Value::Null, Value::Null];
        assert_eq!(request.update_widget("ext_widget", instances), None);
    }
    Ok(())
}

/// A form callback that answers no text prints no form: here the widget's
/// `update()`, which answers an instance, stands in for its `form()`.
#[test]
fn a_form_that_answers_no_text_prints_none() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;

    let mut loaded = load(&["ext"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    let extension = Arc::get_mut(&mut extensions.list[0]).unwrap();
    let widget = &mut extension.registered.widgets[0];
    let (_, update) = widget.form.unwrap();
    widget.form = Some((update, update));
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.widget_form("ext_widget", "3", &Value::Null), None);
    let instances = [Value::Null, Value::Null];
    assert!(request.update_widget("ext_widget", instances).is_some());
    Ok(())
}

#[test]
fn missing_block_registrations_answer_none() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;

    let args = [Value::Null, Value::Null, Value::Null];
    let mut loaded = load(&["ext"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    Arc::get_mut(&mut extensions.list[0])
        .unwrap()
        .registered
        .blocks
        .clear();
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.block(0, 0, args.clone()), None);
    assert_eq!(request.block_assets("hyscribe-test/card"), None);

    let mut loaded = load(&["ext"], Limits::default())?;
    let extensions = Arc::get_mut(&mut loaded.extensions).unwrap();
    Arc::get_mut(&mut extensions.list[0])
        .unwrap()
        .block_types
        .clear();
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.block_assets("hyscribe-test/card"), None);
    Ok(())
}

#[test]
fn live_meta_boxes_and_help_tabs_keep_their_limits() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let event = |n: usize| {
        BoxEvent::Add(crate::MetaBox {
            id: format!("box{n}"),
            title: "Box".into(),
            callback: 1,
            screen: "post".into(),
            context: "normal".into(),
            priority: "default".into(),
            early: false,
        })
    };
    let events = (0..=MAX_META_BOXES).map(event).collect();
    let full = Err("an extension adds at most 16 meta boxes".to_string());
    assert_eq!(request.0.add_box_events(0, events), full);
    assert!(lock(&request.0.box_events).is_empty());
    // Exactly the most is allowed, and each extension counts its own.
    let events = (0..MAX_META_BOXES).map(event).collect();
    assert_eq!(request.0.add_box_events(0, events), Ok(()));
    let events = (MAX_META_BOXES..2 * MAX_META_BOXES).map(event).collect();
    assert_eq!(request.0.add_box_events(1, events), Ok(()));
    assert_eq!(lock(&request.0.box_events).len(), 2 * MAX_META_BOXES);
    assert_eq!(request.0.add_box_events(0, vec![event(99)]), full);
    lock(&request.0.box_events).clear();

    lock(&request.0.help).page = Some(0);
    let tab = |n: usize| HelpTab {
        id: format!("tab{n}"),
        title: format!("Tab {n}"),
        content: "Content".into(),
        priority: 10,
    };
    for n in 0..MAX_HELP_TABS {
        assert_eq!(request.0.set_help(0, Some(tab(n)), None), Ok(()));
    }
    let full = Err("a page has at most 16 help tabs".to_string());
    assert_eq!(request.0.set_help(0, Some(tab(MAX_HELP_TABS)), None), full);
    let mut replacement = tab(0);
    replacement.title = "Replacement".into();
    assert_eq!(request.0.set_help(0, Some(replacement), None), Ok(()));
    let (tabs, _) = request.help();
    assert_eq!(tabs.len(), MAX_HELP_TABS);
    assert_eq!(tabs[0].title, "Replacement");
    Ok(())
}

#[test]
fn rendering_and_lifecycle_calls_refuse_excess_depth() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let _entered: Vec<_> = (0..crate::depth::DEPTH)
        .map(|_| crate::depth::enter().unwrap())
        .collect();
    let refused = || Fault::Refused("extensions call one another more than 8 deep".into());
    let included = crate::Included {
        ext: 0,
        callback: 0,
        file: "templates/ext-archive.php".into(),
    };
    assert_eq!(request.render_template(&included), Err(refused()));
    assert_eq!(request.activate(0), Err(refused()));
    assert_eq!(request.reports(), []);
    Ok(())
}

#[test]
fn a_split_action_counts_from_the_start_even_without_a_listener() -> Result<(), Fault> {
    use hyscribe_model::hooks::{Dispatch, do_action_between, scoped};

    let loaded = load(&["ext"], Limits::default())?;
    let request = Arc::new(loaded.request(&TestSite::new()));
    let dispatch: Arc<dyn Dispatch> = request.clone();
    let hook = "user_register";
    assert!(!request.attached(hook));
    scoped(&dispatch, || {
        assert_eq!(request.0.did_action(0, hook), 0);
        do_action_between(hook, &[], (i32::MIN, 9));
        assert_eq!(request.0.did_action(0, hook), 1);
        do_action_between(hook, &[], (10, i32::MAX));
        assert_eq!(request.0.did_action(0, hook), 1);
    });
    Ok(())
}

/// Nothing is called for an extension that is not there, and an answer to
/// a query loop's filter needs one, and what it was given.
#[test]
fn a_callback_of_no_extension_answers_nothing() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    assert_eq!(request.callback_nested("nobody", 1, "x", &[]), None);
    let vars = Value::Array(Vec::new());
    assert!(request.0.may_query(
        0,
        ("query_loop_block_query_vars", 1),
        Some(&vars),
        Some(&vars)
    ));
    assert!(!request.0.may_query(
        9,
        ("query_loop_block_query_vars", 1),
        Some(&vars),
        Some(&vars)
    ));
    assert!(
        !request
            .0
            .may_query(0, ("query_loop_block_query_vars", 1), None, Some(&vars))
    );
    assert!(
        !request
            .0
            .may_query(0, ("query_loop_block_query_vars", 1), Some(&vars), None)
    );
    assert_eq!(faults(&request), []);
    Ok(())
}

/// An answer to a collection's filter that asks by what is not granted counts
/// as a callback that did not run, which refuses the collection.
#[test]
fn a_collection_asked_by_what_is_not_granted_is_refused() -> Result<(), Fault> {
    const HOOK: &str = "rest_post_query";
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let given = [json(r#"{"order":"desc"}"#)];
    let may = |ext: usize, given: &[Value], answer: Option<&str>| {
        let answer = answer.map(json);
        request.0.may_collect(ext, HOOK, given, answer.as_ref())
    };
    assert!(may(0, &given, Some(r#"{"meta_key":"_ext"}"#)));
    assert!(!may(0, &given, None));
    assert!(!may(0, &[], Some("{}")));
    assert!(!may(9, &given, Some("{}")));
    assert_eq!((request.unrun(HOOK), request.reports().len()), (0, 0));
    assert!(!may(0, &given, Some(r#"{"meta_key":"_secret"}"#)));
    assert_eq!((request.unrun(HOOK), request.reports().len()), (1, 1));
    Ok(())
}

#[test]
fn a_visitor_s_repeated_refusals_count_even_when_reported_once() -> Result<(), Fault> {
    let mut loaded = load(&["ext"], Limits::default())?;
    let chains = &mut Arc::get_mut(&mut loaded.extensions).unwrap().chains;
    let hook = "rest_post_query";
    let loops = "query_loop_block_query_vars";
    chains.insert(hook.into(), chains[loops].clone());
    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    site.set_option("ext_hooks", "loops");
    let request = loaded.request(&site);
    let json = |s: &str| hyscribe_phpser::json_decode(s.as_bytes()).unwrap();
    let given = json(r#"{"post_type":"post"}"#);
    let block = json(r#"{"name":"a/b","context":{"query":{"ext":"secret"}}}"#);
    let args = [block, Value::Int(1)];
    for count in 1..=2 {
        assert_eq!(request.filter(hook, given.clone(), &args), given);
        assert_eq!(request.unrun(hook), count);
    }
    assert_eq!(request.filter(loops, given.clone(), &args), given);
    assert_eq!(request.unrun(loops), 0);
    let reports = request.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].hook, hook);
    assert!(matches!(&reports[0].fault, Fault::Value(why) if why.contains("_secret")));
    Ok(())
}

/// A later callback cannot make a failed query filter look successful.
#[test]
fn each_collection_callback_must_return_arguments() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let given = [Value::Array(Vec::new())];
    let hook = "rest_post_query";
    let may = |json: &str| {
        let answer = hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        request.0.may_collect(0, hook, &given, Some(&answer))
    };
    assert!(may(r#"{"errors":[]}"#));
    assert!(may(r#"{"error_data":[]}"#));
    assert!(!may(r#"{"errors":[],"error_data":[]}"#));
    assert!(may(r#"{"code":"failed"}"#));
    assert!(may(r#"{"message":"failed"}"#));
    assert!(!may(
        r#"{"code":"failed","message":"no","data":{"status":403}}"#
    ));
    assert!(!may("false"));
    assert!(may("{}"));
    assert_eq!(request.unrun(hook), 3);
    Ok(())
}

/// An extension's own error on a collection query counts even if the
/// next callback returns the original arguments.
#[test]
fn only_a_rest_query_counts_a_guest_error_as_unrun() -> Result<(), Fault> {
    let loaded = load(&["ext"], Limits::default())?;
    let request = loaded.request(&TestSite::new());
    let mut entries = request.0.chain("ext_error").to_vec();
    entries.extend_from_slice(request.0.chain("ext_echo"));
    for (hook, failures) in [
        ("rest_post_query", 1),
        ("rest_prepare_post", 0),
        ("another_query", 0),
    ] {
        let mut args = [Value::Array(Vec::new())];
        request.0.fire(hook, &entries, &mut args, Fired::Filter);
        assert_eq!(args, [Value::Array(Vec::new())]);
        assert_eq!(request.unrun(hook), failures, "{hook}");
    }
    Ok(())
}

/// An extension hides its own entries and core's, never another's page.
#[test]
fn another_extension_s_entry_is_not_hidden() {
    let page = |slug: &str| AdminPage {
        parent: Some("own".into()),
        page_title: String::new(),
        menu_title: String::new(),
        capability: "read".into(),
        slug: slug.into(),
        callback: 0,
        icon: String::new(),
        position: None,
    };
    let pages = [(0, page("own-a")), (1, page("theirs"))];
    let item = |slug: &str| ("own".to_string(), slug.to_string());
    let hidden = [(0, item("own-a")), (0, item("theirs")), (0, item("core"))];
    let kept = without_others(hidden.into_iter(), &pages);
    assert_eq!(kept, [item("own-a"), item("core")]);
}

/// The errors a filter adds are handed over and leave the request's own
/// as they were; a notice that is no error is dropped.
#[test]
fn errors_added_while_it_runs_are_taken() -> Result<(), Fault> {
    let request = load(&["ext"], Limits::default())?.request(&TestSite::new());
    let add = |code: &str, kind: &str| {
        let error = ["ext_title", code, "m", kind].map(String::from);
        let [setting, code, message, kind] = error;
        lock(&request.0.settings_errors).push((0, (setting, code, message, kind)));
    };
    add("before", "error");
    let (answer, errors) = request.keeping_settings_errors(|| {
        add("bad", "error");
        add("fine", "success");
        7
    });
    assert_eq!(answer, 7);
    assert_eq!(errors, [("bad".to_string(), "m".to_string())]);
    let kept = request.0.settings_errors(0, "");
    assert_eq!(kept.len(), 1);
    Ok(())
}

/// `get_option()` reads the default of any extension's registration.
#[test]
fn the_default_of_a_registered_option_is_found() -> Result<(), Fault> {
    let request = load(&["ext"], Limits::default())?.request(&TestSite::new());
    let default = |name: &str| request.0.option_default(name);
    assert_eq!(default("ext_shown"), Some(Value::Int(7)));
    let own = Value::String(b"unshown".to_vec());
    assert_eq!(default("ext_unshown"), Some(own));
    assert_eq!(default("ext_none"), None);
    Ok(())
}

/// An extension whose `init` failed counts each remembered deciding hook as
/// unrun on every dispatch path, and only owns its own capabilities on
/// `user_has_cap`.
#[test]
fn a_failed_start_counts_remembered_hooks_as_unrun() -> Result<(), Fault> {
    use crate::extension::FailedStart;
    use hyscribe_model::hooks::Dispatch;

    let host = Host::new()?;
    let mut grants = Grants::default();
    grants.capabilities.insert("ext_cap".into());
    let hooks = [
        "post_password_required",
        "upload_mimes",
        "pre_comment_on_post",
        "register_post",
        "rest_pre_dispatch",
        "comments_clauses",
        USER_HAS_CAP,
    ];
    let failed = Arc::new(FailedStart {
        grants: Arc::new(grants),
        hooks: hooks.into_iter().map(String::from).collect(),
    });
    let mut extensions = Extensions::new(Vec::new());
    extensions.failed = vec![failed];
    let extensions = Arc::new(extensions);
    let request = Request::new(&host, &extensions, TestSite::new());
    let dispatch: &dyn Dispatch = &request;

    assert!(request.attached("post_password_required"));
    assert!(request.attached(USER_HAS_CAP));
    assert!(!request.attached("the_content"));
    assert!(!request.attached("authenticate"));

    assert!(dispatch.decides_caps(&["ext_cap".into()]));
    assert!(!dispatch.decides_caps(&["manage_options".into()]));

    request.filter("post_password_required", Value::Bool(false), &[]);
    assert_eq!(request.unrun("post_password_required"), 1);
    request.filter("the_content", Value::String(Vec::new()), &[]);
    assert_eq!(request.unrun("the_content"), 0);

    let empty = Value::Array(Vec::new());
    request.filtering("upload_mimes", empty, &[], &mut |_, v| v);
    assert_eq!(request.unrun("upload_mimes"), 1);

    request.action("pre_comment_on_post", &[]);
    assert_eq!(request.unrun("pre_comment_on_post"), 1);
    request.acting("register_post", &[], &mut |_| {});
    assert_eq!(request.unrun("register_post"), 1);
    let _ = request.printing("register_post", &[], &mut |_| Vec::new());
    assert_eq!(request.unrun("register_post"), 2);
    request.action_between("pre_comment_on_post", &[], (i32::MIN, 10));
    request.action_between("pre_comment_on_post", &[], (11, i32::MAX));
    assert_eq!(request.unrun("pre_comment_on_post"), 2);
    // A filter split in parts counts the failed start once, in its first.
    let part = |range| request.filter_between("post_password_required", Value::Null, &[], range);
    part((10, i32::MAX));
    assert_eq!(request.unrun("post_password_required"), 1);
    part((i32::MIN, 9));
    assert_eq!(request.unrun("post_password_required"), 2);

    dispatch.uncrossed("rest_pre_dispatch", true);
    assert_eq!(request.unrun("rest_pre_dispatch"), 1);
    assert_eq!(
        request.comment_limits("comments_clauses", &Value::Array(Vec::new())),
        CommentLimits::nothing()
    );
    assert_eq!(request.unrun("comments_clauses"), 1);

    // `user_has_cap` counts only when one of the asked capabilities is its own.
    let held = holding(&[("manage_options", true), ("ext_cap", true)]);
    request.filter(USER_HAS_CAP, held.clone(), &asks_of("manage_options"));
    assert_eq!(request.unrun(USER_HAS_CAP), 0);
    request.filter(USER_HAS_CAP, held.clone(), &asks_of("ext_cap"));
    assert_eq!(request.unrun(USER_HAS_CAP), 1);
    request.filtering(USER_HAS_CAP, held, &asks_of("ext_cap"), &mut |_, v| v);
    assert_eq!(request.unrun(USER_HAS_CAP), 2);

    // A failed start without `user_has_cap` never claims even its own capability.
    let mut own = Grants::default();
    own.capabilities.insert("ext_cap".into());
    let mut plain = Extensions::new(Vec::new());
    plain.failed = vec![Arc::new(FailedStart {
        grants: Arc::new(own),
        hooks: BTreeSet::from(["post_password_required".into()]),
    })];
    let plain = Request::new(&host, &Arc::new(plain), TestSite::new());
    assert!(!Dispatch::decides_caps(&plain, &["ext_cap".into()]));
    Ok(())
}

#[test]
fn a_filter_split_around_core_runs_each_callback_once() -> Result<(), Fault> {
    use hyscribe_model::hooks::Dispatch;
    let loaded = load(&["ext"], Limits::default())?;
    let site = TestSite::new();
    let request = loaded.request(&site);
    let run =
        |range| request.filter_between("the_content", Value::String(b"x".to_vec()), &[], range);
    assert_eq!(run((i32::MIN, 9)), Value::String(b"x".to_vec()));
    assert_eq!(run((10, 10)), Value::String(b"x<!-- ext -->".to_vec()));
    assert_eq!(run((11, i32::MAX)), Value::String(b"x".to_vec()));
    Ok(())
}
