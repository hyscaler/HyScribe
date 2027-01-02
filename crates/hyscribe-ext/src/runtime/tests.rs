// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::PathBuf;

use hyscribe_phpser::{Key, Value};

use super::*;
use crate::Answer;
use crate::faults;
use crate::site::Superglobals;
use crate::tests::{TestSite, Waiting, component};

const MANIFEST: &[u8] = include_bytes!("../../guest/hyscribe.ext.toml");
const FILE: &str = "hyscribe-test/hyscribe-test.php";

/// A plugins folder with the test extension installed, not yet approved.
fn installed() -> (tempfile::TempDir, PathBuf, Runtime) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("hyscribe-test");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(manifest::FILE), MANIFEST).unwrap();
    std::fs::write(folder.join(COMPONENT), component()).unwrap();
    let runtime = Runtime::new(dir.path(), &dir.path().join("themes"));
    (dir, folder, runtime)
}

fn approve(runtime: &Runtime) {
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    crate::decisions::tests::approve_every(&found);
}

fn files(files: &[&str]) -> Vec<String> {
    files.iter().map(|file| (*file).to_string()).collect()
}

fn site() -> Arc<dyn Site> {
    TestSite::new()
}

/// The set a request runs over.
fn set_of(request: &Request) -> *const Extensions {
    Arc::as_ptr(&request.0.extensions)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

#[test]
fn runs_only_what_is_installed_and_approved() {
    let (_dir, _, runtime) = installed();
    let listed = files(&[FILE, "missing/missing.php", "hello.php", "../x/x.php"]);
    let (request, reports) = runtime.request(&listed, None, site());
    assert!(request.is_none());
    assert_eq!(reports, Vec::new());
    approve(&runtime);
    let (request, reports) = runtime.request(&files(&["missing/missing.php", FILE]), None, site());
    let request = request.unwrap();
    assert_eq!(reports, Vec::new());
    assert_eq!(request.index("hyscribe-test"), Some(0));
    assert_eq!(request.index("other"), None);
    assert_eq!(request.filter("ext_echo", text("x"), &[]), text("x"));
    assert!(runtime.request(&[], None, site()).0.is_none());
    assert!(format!("{runtime:?}").starts_with("Runtime { plugins: "));
}

#[test]
fn loads_each_version_once() {
    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    let first = runtime.request(&files(&[FILE]), None, site()).0.unwrap();
    let again = runtime.request(&files(&[FILE]), None, site()).0.unwrap();
    assert_eq!(set_of(&first), set_of(&again));
    // Approving again writes a new file: a new version.
    approve(&runtime);
    let approved = runtime.request(&files(&[FILE]), None, site()).0.unwrap();
    assert_ne!(set_of(&first), set_of(&approved));
    // An update that does not load is reported once, and runs nothing.
    std::fs::write(folder.join(COMPONENT), b"not wasm").unwrap();
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    assert!(request.is_none());
    assert!(
        matches!(
            reports.as_slice(),
            [Report { extension, hook, callback: None, fault: Fault::Refused(_) }]
                if extension == "hyscribe-test" && hook == "load"
        ),
        "{reports:?}"
    );
    assert_eq!(runtime.request(&files(&[FILE]), None, site()).1, Vec::new());
    std::fs::remove_file(folder.join(COMPONENT)).unwrap();
    let reports = runtime.request(&files(&[FILE]), None, site()).1;
    assert!(matches!(
        reports.as_slice(),
        [Report {
            fault: Fault::Refused(_),
            ..
        }]
    ));
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(runtime.request(&files(&[FILE]), None, site()).1, Vec::new());
}

/// Where a stalled `init` stands: from when it is tried again, and its wait.
fn stalled(runtime: &Runtime) -> Option<(Duration, Duration)> {
    match runtime.cache.lock().unwrap().loaded.get(FILE) {
        Some((_, Kept::Stalled { from, wait, .. })) => Some((*from, *wait)),
        _ => None,
    }
}

/// An `init` the machine stalls is left out for a wait that doubles from 1
/// second to 30, then runs again from the package compiled the first time.
#[test]
fn a_stalled_init_waits_and_runs_again_without_compiling() {
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    let mut host = Host::new().unwrap();
    let on = Arc::new(AtomicBool::new(true));
    let clock = Arc::new(Waiting {
        engine: host.engine.clone(),
        on: on.clone(),
        at: Mutex::default(),
    });
    host.clock = clock.clone();
    assert!(runtime.host.set(Ok(host)).is_ok());
    let set = |at: Duration| *clock.at.lock().unwrap() = at;
    let stalls = || {
        let (request, reports) = runtime.request(&files(&[FILE]), None, site());
        let request = request.unwrap();
        assert_eq!(request.index("hyscribe-test"), None);
        assert!(request.attached("rest_pre_dispatch"));
        assert!(
            matches!(
                reports.as_slice(),
                [Report { extension, hook, callback: None, fault: Fault::Stalled }]
                    if extension == "hyscribe-test" && hook == "load"
            ),
            "{reports:?}"
        );
        let (from, wait) = stalled(&runtime).unwrap();
        // The wait counts from the end of the stall, the clock's last reading.
        assert_eq!(from, *clock.at.lock().unwrap() + wait);
        (from, wait.as_secs())
    };
    let mut waits = Vec::new();
    let mut from = Duration::ZERO;
    for _ in 0..7 {
        set(from);
        let (next, wait) = stalls();
        waits.push(wait);
        from = next;
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
    // An activation's `init` stalls like any other.
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let activating = runtime.activating(&[], &found, site());
    assert!(matches!(activating, Err(Fault::Stalled)));

    // The files as they stand would not compile, at the version loaded.
    let path = folder.join(COMPONENT);
    let before = version(&folder);
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.write_all(&vec![0; component().len()]).unwrap();
    file.set_modified(modified).unwrap();
    drop(file);
    assert_eq!(version(&folder), before);

    // Until the wait is over nothing runs and nothing is reported, while
    // its deciding hooks stay refused.
    on.store(false, Ordering::Relaxed);
    set(from - Duration::from_millis(1));
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    let request = request.unwrap();
    assert_eq!(request.index("hyscribe-test"), None);
    assert!(request.attached("rest_pre_dispatch"));
    assert_eq!(reports, Vec::new());
    set(from);
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    assert_eq!(request.unwrap().index("hyscribe-test"), Some(0));
    assert_eq!(reports, Vec::new());
    assert_eq!(stalled(&runtime), None);

    // A new version compiles, and a stall of it waits 1 second again.
    std::fs::write(&path, component()).unwrap();
    on.store(true, Ordering::Relaxed);
    let (from, wait) = stalls();
    assert_eq!(wait, 1);
    set(from);
    assert_eq!(stalls().1, 2);
    // New files end a wait at once: they are compiled, the old package dropped.
    std::fs::write(&path, b"not wasm").unwrap();
    let reports = runtime.request(&files(&[FILE]), None, site()).1;
    assert!(
        matches!(
            reports.as_slice(),
            [Report {
                fault: Fault::Refused(_),
                ..
            }]
        ),
        "{reports:?}"
    );
    assert_eq!(stalled(&runtime), None);
}

#[test]
fn a_disabled_extension_is_not_loaded() {
    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    std::fs::write(folder.join(faults::FILE), "nonsense").unwrap();
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    assert!(request.is_none());
    assert!(matches!(
        reports.as_slice(),
        [Report {
            fault: Fault::Disabled,
            ..
        }]
    ));
}

#[test]
fn activates_with_the_grants_its_activation_approves() {
    let (_dir, folder, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let undecided = runtime.activating(&[], &found, site());
    assert!(
        matches!(undecided, Err(Fault::Refused(why)) if why == "its permissions are not decided")
    );
    approve(&runtime);
    let request = runtime.activating(&[], &found, site()).unwrap();
    assert_eq!(request.activate(0), Ok(()));
    let active = files(&[FILE]);
    let request = runtime.activating(&active, &found, site()).unwrap();
    assert_eq!(request.index("hyscribe-test"), Some(0));
    assert_eq!(request.activate(1), Ok(()));
    std::fs::write(folder.join(COMPONENT), b"not wasm").unwrap();
    let refused = runtime.activating(&[], &found, site());
    assert!(matches!(refused, Err(Fault::Refused(_))));
}

/// The test extension's page hooks: off without `ext_hooks`, then changing
/// the page with a count of the instance's calls, or trapping.
#[test]
fn the_page_hooks_follow_ext_hooks() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    let on = |site: &Arc<TestSite>| {
        let dyn_site: Arc<dyn Site> = site.clone();
        runtime.request(&files(&[FILE]), None, dyn_site).0.unwrap()
    };
    let classes = || Value::Array(vec![(hyscribe_phpser::Key::Int(0), text("home"))]);
    let request = on(&site);
    assert_eq!(request.filter("body_class", classes(), &[]), classes());
    let footer = text("<span>Thanks</span>");
    assert_eq!(
        request.filter("admin_footer_text", footer.clone(), &[]),
        footer
    );
    site.set_option("ext_hooks", "on");
    let request = on(&site);
    let listed = request.filter("body_class", classes(), &[]);
    let expected = ["home", "ext-body", "ext-n1"].map(text);
    let values: Vec<Value> = listed
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, v)| v.clone())
        .collect();
    assert_eq!(values, expected);
    let empty = request.filter("body_class", Value::Array(Vec::new()), &[]);
    assert_eq!(empty.as_array().map(<[_]>::len), Some(2));
    let footer = request.filter("admin_footer_text", text("<span>Thanks</span>"), &[]);
    let expected = "<span>Thanks</span><span id=\"ext-footer\">ext-n3</span>";
    assert_eq!(footer, text(expected));
    assert_eq!(
        request.filter("admin_footer_text", Value::Int(1), &[]),
        Value::Int(1)
    );
    // A fresh instance per request starts its count again.
    let fresh = on(&site).filter("admin_footer_text", text(""), &[]);
    assert_eq!(fresh, text("<span id=\"ext-footer\">ext-n1</span>"));
    site.set_option("ext_hooks", "frame");
    let hidden = [
        ("ext-frame", "ext-frame"),
        ("ext-frame", "ext-frame-more"),
        ("ext-frame", "ext-frame-none"),
        ("options-general.php", "options-writing.php"),
    ];
    let hidden = hidden.map(|(menu, item)| (menu.to_string(), item.to_string()));
    assert_eq!(on(&site).hidden_items(), hidden);
    site.set_option("ext_hooks", "trap");
    for hook in ["body_class", "admin_footer_text"] {
        let request = on(&site);
        assert_eq!(request.filter(hook, text("x"), &[]), text("x"));
        assert!(matches!(
            request.reports().as_slice(),
            [Report {
                fault: Fault::Trap(_),
                ..
            }]
        ));
    }
}

/// The test extension's `wp_head` callbacks print among core's by priority,
/// and its `wp_robots` callbacks run before and after core's.
#[test]
fn the_head_hooks_run_among_core_s() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    let on = |site: &Arc<TestSite>| {
        let dyn_site: Arc<dyn Site> = site.clone();
        runtime.request(&files(&[FILE]), None, dyn_site).0.unwrap()
    };
    let mut core = |upto: Option<i32>| format!("[{upto:?}]").into_bytes();
    let off = on(&site).printing("wp_head", &[], &mut core);
    assert_eq!(off, b"[Some(0)][Some(1)][Some(10)][None]");
    let mut seen = Vec::new();
    let mut robots = |upto: Option<i32>, value: Value| {
        seen.push(upto);
        value
    };
    let empty = Value::Array(Vec::new());
    // As the hook points call it, through the dispatcher.
    let request: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(on(&site));
    let kept = request.filtering("wp_robots", empty.clone(), &[], &mut robots);
    assert_eq!((kept, seen), (empty.clone(), vec![Some(5), Some(20), None]));
    site.set_option("ext_hooks", "head");
    let request = on(&site);
    let printed = String::from_utf8(request.printing("wp_head", &[], &mut core)).unwrap();
    let meta = |at: u8| format!("<meta name=\"ext-head\" content=\"{at}\" />\n");
    let expected = format!(
        "[Some(0)]{}[Some(1)]{}[Some(10)]{}[None]",
        meta(0),
        meta(1),
        meta(10)
    );
    assert_eq!(printed, expected);
    // Core's callbacks see the extension's directives at 5, and it sees
    // theirs at 20.
    let mut core_robots = |upto: Option<i32>, value: Value| match upto {
        Some(20) => {
            let mut entries = value.as_array().unwrap().to_vec();
            entries.push((
                hyscribe_phpser::Key::String(b"core".to_vec()),
                Value::Bool(true),
            ));
            Value::Array(entries)
        }
        _ => value,
    };
    let robots = request.filtering("wp_robots", empty, &[], &mut core_robots);
    let names: Vec<Vec<u8>> = robots
        .as_array()
        .unwrap()
        .iter()
        .map(|(name, _)| name.to_php_string())
        .collect();
    let expected = [
        "max-image-preview",
        "ext-first",
        "core",
        "ext-last",
        "ext-off",
    ];
    assert_eq!(names, expected.map(|name| name.as_bytes().to_vec()));
    // A core callback that halts, as PHP's exit does, ends the chain: the
    // callbacks after it do not run.
    let mut halting = |upto: Option<i32>, value: Value| {
        if upto == Some(20) {
            hyscribe_model::hooks::halt();
        }
        value
    };
    let halted = request.filtering("wp_robots", Value::Array(Vec::new()), &[], &mut halting);
    let names: Vec<Vec<u8>> = halted
        .as_array()
        .unwrap()
        .iter()
        .map(|(name, _)| name.to_php_string())
        .collect();
    let expected = ["max-image-preview", "ext-first"];
    assert_eq!(names, expected.map(|name| name.as_bytes().to_vec()));
    assert!(!hyscribe_model::hooks::halted());
    assert_eq!(
        request.filter("pre_get_document_title", text(""), &[]),
        text("")
    );
    site.set_option("ext_hooks", "title");
    let titled = on(&site).filter("pre_get_document_title", text(""), &[]);
    assert_eq!(titled, text("Ext & <i>Raw</i>"));
    // With `remove`, its callback at 0 takes core's canonical link and
    // title tags off, granted by `wp_head` among its actions.
    site.set_option("ext_hooks", "remove");
    let removing: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(on(&site));
    removing.printing("wp_head", &[], &mut core);
    for (function, priority) in [
        ("rel_canonical", 10),
        ("_wp_render_title_tag", 1),
        ("_block_template_render_title_tag", 1),
    ] {
        assert!(
            removing.core_removed("wp_head", function, priority),
            "{function}"
        );
    }
    assert!(!removing.core_removed("wp_head", "wp_robots", 1));
    // `Dispatch::acting` runs core's callbacks up to each priority before
    // the extension's callbacks of that priority.
    let removing: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(on(&site));
    let mut seen = Vec::new();
    removing.acting("wp_head", &[], &mut |upto| {
        let gone = removing.core_removed("wp_head", "rel_canonical", 10);
        seen.push((upto, gone));
    });
    let expected = [
        (Some(0), false),
        (Some(1), true),
        (Some(10), true),
        (None, true),
    ];
    assert_eq!(seen, expected);
}

const THEME: &[u8] = include_bytes!("../../guest/theme/hyscribe.ext.toml");

/// A themes folder beside the plugins folder, with the test theme
/// installed and approved, and a theme with a manifest only.
fn themes(dir: &tempfile::TempDir) -> PathBuf {
    let themes = dir.path().join("themes");
    let folder = themes.join("hyscribe-theme");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(manifest::FILE), THEME).unwrap();
    std::fs::write(folder.join(COMPONENT), crate::tests::theme_component()).unwrap();
    let found = installed::theme(&themes, "hyscribe-theme", "hyscribe-theme").unwrap();
    installed::approve(&found).unwrap();
    let parent = themes.join("parent");
    std::fs::create_dir_all(&parent).unwrap();
    let named = String::from_utf8_lossy(THEME).replace("hyscribe-theme", "parent");
    std::fs::write(parent.join(manifest::FILE), named).unwrap();
    themes
}

#[test]
fn loads_the_active_theme_after_the_plugins() {
    let (dir, _, runtime) = installed();
    approve(&runtime);
    let folder = themes(&dir);
    assert_eq!(runtime.themes(), folder);
    let theme = |stylesheet, template| {
        Some(Active {
            stylesheet,
            template,
            built_in: stylesheet == "twentytwentyfive",
        })
    };
    let both = runtime.request(
        &files(&[FILE]),
        theme("hyscribe-theme", "hyscribe-theme"),
        site(),
    );
    let request = both.0.unwrap();
    assert_eq!(both.1, Vec::new());
    assert_eq!(request.index("hyscribe-test"), Some(0));
    assert_eq!(request.index("hyscribe-theme"), Some(1));
    // Each owns the options its own manifest names, and no other's.
    assert!(request.owns_option("hyscribe-theme", "ext_note"));
    assert!(request.owns_option("hyscribe-test", "ext_hooks"));
    assert!(!request.owns_option("hyscribe-theme", "ext_hooks"));
    assert!(!request.owns_option("hyscribe-test", "ext_note"));
    assert!(!request.owns_option("other", "ext_note"));
    let index = |request: &Request| {
        let files = request.templates().unwrap_or_default();
        files.iter().any(|template| template.file == "index.php")
    };
    assert!(index(&request));
    let child = runtime
        .request(&[], theme("hyscribe-theme", "parent"), site())
        .0;
    assert_eq!(
        child.and_then(|request| request.index("hyscribe-theme")),
        Some(0)
    );
    // A child whose parent is not installed does not run: the site is
    // served with the default theme, said once.
    let gone = || loading("hyscribe-theme", Fault::Refused(GONE.into()));
    let orphan = runtime.request(&[], theme("hyscribe-theme", "gone"), site());
    assert!(orphan.0.is_none());
    assert_eq!(orphan.1, [gone()]);
    let orphan = runtime.request(&[], theme("hyscribe-theme", "gone"), site());
    assert!(orphan.0.is_none() && orphan.1.is_empty());
    // Neither does a theme that is only a manifest, nor a plugin's slug;
    // the theme installed without its approval says why, once, and each
    // theme whose folder is gone says why, once. An unnamable stylesheet
    // stays silent, as does a theme that is built in.
    let why = |stylesheet: &str| match stylesheet {
        "parent" => Some(loading("parent", Fault::Refused(UNAPPROVED.into()))),
        "hyscribe-test" => Some(loading(stylesheet, Fault::Refused(GONE.into()))),
        _ => None,
    };
    for stylesheet in ["parent", "hyscribe-test", "../x", "twentytwentyfive"] {
        let request = runtime.request(&[], theme(stylesheet, stylesheet), site());
        assert!(request.0.is_none(), "{stylesheet}");
        assert_eq!(request.1, Vec::from_iter(why(stylesheet)), "{stylesheet}");
        let again = runtime.request(&[], theme(stylesheet, stylesheet), site());
        assert!(
            again.0.is_none() && again.1.is_empty(),
            "{stylesheet} again"
        );
    }
    let alone = runtime.request(&[], theme("hyscribe-theme", "hyscribe-theme"), site());
    assert!(alone.0.is_some_and(|request| index(&request)));
    assert!(format!("{runtime:?}").contains("themes: "));
}

/// A child theme stops with its parent: one the registry revoked, or whose
/// origin does not read, is not served under the child's name either. The
/// reason names the parent, is said once, and goes with the revocation.
#[test]
fn a_child_of_a_revoked_parent_is_not_served() {
    let (dir, _, runtime) = installed();
    let parent = themes(&dir).join("parent");
    let child = Some(Active {
        stylesheet: "hyscribe-theme",
        template: "parent",
        built_in: false,
    });
    assert!(runtime.request(&[], child, site()).0.is_some());
    let revoked = crate::origin::Origin {
        signer: None,
        sha256: "0".repeat(64),
        revoked: Some((1, "CVE-1".into())),
    };
    let file = parent.join(crate::origin::FILE);
    let unread = "origin.txt does not read";
    for (origin, why) in [(revoked.text(), "CVE-1"), ("nonsense".into(), unread)] {
        std::fs::write(&file, origin).unwrap();
        let refused = runtime.request(&[], child, site());
        assert!(refused.0.is_none(), "{why}");
        let fault = Fault::Revoked(format!("its parent theme parent: {why}"));
        assert_eq!(refused.1, [loading("hyscribe-theme", fault)]);
        let again = runtime.request(&[], child, site());
        assert!(again.0.is_none() && again.1.is_empty(), "{why}");
    }
    std::fs::remove_file(&file).unwrap();
    assert!(runtime.request(&[], child, site()).0.is_some());
}

/// A theme its faults disable is served as one refused when it loads: out
/// of the set, its reason said once, the site standing with the default
/// theme until hs-admin's Themes screen activates it again, which clears
/// the faults and approves it (ADR 0022).
#[test]
fn a_disabled_theme_falls_back_to_the_default() -> Result<(), Fault> {
    let (dir, _, runtime) = installed();
    let folder = themes(&dir);
    let active = Some(Active {
        stylesheet: "hyscribe-theme",
        template: "hyscribe-theme",
        built_in: false,
    });
    let request = runtime.request(&files(&[FILE]), active, site()).0.unwrap();
    // A single fault stands as it is: the request answers the error.
    assert!(matches!(request.render("trap.php"), Err(Fault::Trap(_))));
    // Two more, each in its own request. The third disables the theme,
    // and its own request still answers the error.
    for _ in 1..3 {
        let request = runtime.request(&[], active, site()).0.unwrap();
        assert!(matches!(request.render("trap.php"), Err(Fault::Trap(_))));
    }
    // The next request is served without the theme, the reason said once
    // with how the theme is enabled again, and stays silent from then on.
    let fallback = runtime.request(&[], active, site());
    assert!(fallback.0.is_none());
    assert_eq!(
        fallback.1,
        [loading("hyscribe-theme", Fault::Refused(DISABLED.into()))]
    );
    for _ in 0..2 {
        let again = runtime.request(&[], active, site());
        assert!(again.0.is_none() && again.1.is_empty());
    }
    // Activation on the Themes screen: the faults go, the theme is approved
    // again, and it runs.
    let found = installed::theme(runtime.themes(), "hyscribe-theme", "hyscribe-theme").unwrap();
    faults::clear(&folder.join("hyscribe-theme"))
        .and_then(|()| installed::approve(&found))
        .unwrap();
    let back = runtime.request(&[], active, site());
    assert!(back.1.is_empty());
    assert!(back.0.unwrap().render("index.php").is_ok());
    Ok(())
}

/// An approved extension of SDK 0.7 or later upgrades once a version: while
/// `upgraded.txt` names another version or none. One that does not read is
/// reported; files left as they were are not read again.
#[test]
fn upgrades_wait_until_their_version_ran() {
    let (_dir, folder, runtime) = installed();
    let listed = files(&[FILE, "missing/missing.php", "hello.php", "../x/x.php"]);
    let (pending, reports) = runtime.upgrades(&listed, 9);
    assert!(pending.is_empty() && reports.is_empty());
    approve(&runtime);
    let (pending, _) = runtime.upgrades(&listed, 9);
    let [upgrade] = pending.as_slice() else {
        panic!("{pending:?}");
    };
    assert_eq!(
        (upgrade.file.as_str(), upgrade.previous.as_str()),
        (FILE, "")
    );
    assert_eq!(upgrade.installed.manifest.version, "0.1.0");
    installed::mark_upgraded(&folder, "0.0.1").unwrap();
    let (pending, _) = runtime.upgrades(&listed, 9);
    assert_eq!(pending.first().map(|u| u.previous.as_str()), Some("0.0.1"));
    installed::mark_upgraded(&folder, "0.1.0").unwrap();
    assert!(runtime.upgrades(&listed, 9).0.is_empty());
    std::fs::write(folder.join(UPGRADED), "0.1.0 \n").unwrap();
    let (pending, reports) = runtime.upgrades(&listed, 9);
    assert!(pending.is_empty());
    let why = format!("{} does not read", folder.join(UPGRADED).display());
    assert_eq!(reports, [loading("hyscribe-test", Fault::Refused(why))]);
    assert_eq!(runtime.upgrades(&listed, 9), (Vec::new(), Vec::new()));
}

/// An upgrade that failed waits, across a restart too, until its time comes,
/// a permission is decided or another version is installed; its record goes
/// once the upgrade ran.
#[test]
fn a_failed_upgrade_waits() {
    let (dir, folder, runtime) = installed();
    approve(&runtime);
    let listed = files(&[FILE]);
    let pending = |runtime: &Runtime, now| runtime.upgrades(&listed, now).0;
    let first = pending(&runtime, 1000).remove(0);
    runtime.upgrade_failed(&first, "it\nsaid no", 1000).unwrap();
    assert!(pending(&runtime, 1000).is_empty() && pending(&runtime, 1299).is_empty());
    let restarted = Runtime::new(dir.path(), &dir.path().join("themes"));
    assert!(pending(&restarted, 1299).is_empty() && pending(&restarted, 1299).is_empty());
    let second = pending(&restarted, 1300).remove(0);
    let kept = second.installed.failed_upgrade.clone().unwrap();
    assert_eq!((kept.times, kept.reason.as_str()), (1, "it said no"));
    restarted.upgrade_failed(&second, "no", 1300).unwrap();
    assert!(pending(&runtime, 1899).is_empty());
    assert_eq!(pending(&runtime, 1900).len(), 1);
    // The permissions decided again.
    approve(&runtime);
    assert!(!folder.join(upgrades::FILE).exists());
    let third = pending(&runtime, 1301).remove(0);
    runtime.upgrade_failed(&third, "no", 1301).unwrap();
    // Another version: the record is of the one before.
    let text = std::fs::read_to_string(folder.join(manifest::FILE)).unwrap();
    let newer = text.replace("version = \"0.1.0\"", "version = \"0.2.0\"");
    std::fs::write(folder.join(manifest::FILE), newer).unwrap();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    assert_eq!(found.failed_upgrade, None);
    assert_eq!(pending(&runtime, 1302).len(), 1);
    installed::mark_upgraded(&folder, "0.2.0").unwrap();
    assert!(!folder.join(upgrades::FILE).exists());
    // One that cannot be kept waits in memory.
    std::fs::remove_file(folder.join(UPGRADED)).unwrap();
    std::fs::create_dir(folder.join(upgrades::FILE)).unwrap();
    let last = pending(&runtime, 2000).remove(0);
    assert!(runtime.upgrade_failed(&last, "no", 2000).is_err());
    assert!(pending(&runtime, 2299).is_empty());
    assert_eq!(pending(&runtime, 2300).len(), 1);
}

/// An earlier SDK's extension never upgrades: the same package, which asks
/// for nothing, is upgraded under the SDK it is written for.
#[test]
fn earlier_sdks_never_upgrade() {
    let manifest = std::str::from_utf8(MANIFEST).unwrap();
    let (extension, _) = manifest.split_once("[capabilities]").unwrap();
    for (sdk, upgrades) in [("0.10", 1), ("0.6", 0)] {
        let (_dir, folder, runtime) = installed();
        let asked = extension.replace("sdk = \"0.10\"", &format!("sdk = \"{sdk}\""));
        std::fs::write(folder.join(manifest::FILE), asked).unwrap();
        approve(&runtime);
        let (pending, _) = runtime.upgrades(&files(&[FILE]), 9);
        assert_eq!(pending.len(), upgrades, "{sdk}");
    }
}

/// `uninstall` runs over the extension alone, as its manifest asks.
#[test]
fn uninstalling_loads_the_extension_alone() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let request = runtime.uninstalling(&[], &found, site()).unwrap();
    assert_eq!(request.index("hyscribe-test"), Some(0));
    assert_eq!(request.uninstall(0), Ok(()));
}

/// `uninstall` runs for a plugin nobody decided the permissions of.
#[test]
fn uninstalling_takes_an_extension_without_decisions() {
    let (_dir, _, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    assert!(!found.approved);
    let request = runtime.uninstalling(&[], &found, site()).unwrap();
    assert_eq!(request.uninstall(0), Ok(()));
}

/// An index another active plugin declares too stays in `uninstall`; one
/// that is only installed holds none.
#[test]
fn uninstalling_keeps_an_index_another_declares() {
    let (dir, _, runtime) = installed();
    approve(&runtime);
    let manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
    let other = dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let renamed = manifest
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/");
    std::fs::write(other.join(manifest::FILE), renamed).unwrap();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let drops = |active: &[&str]| {
        let site = TestSite::new();
        site.set_option("ext_hooks", "index");
        let request = runtime.uninstalling(&files(active), &found, site.clone());
        let request = request.unwrap();
        assert_eq!(request.uninstall(0), Ok(()));
        let logged = site.logged().into_iter();
        logged.filter(|line| line.starts_with("index")).count()
    };
    assert_eq!(drops(&["third/third.php", "other/hyscribe-test.php"]), 0);
    assert_eq!(drops(&["third/third.php"]), 1);
    let elsewhere = std::fs::read_to_string(other.join(manifest::FILE)).unwrap();
    let elsewhere = elsewhere.replace("comments.ext_idx_type(", "comments.ext_idx_other(");
    std::fs::write(other.join(manifest::FILE), elsewhere).unwrap();
    assert_eq!(drops(&["other/hyscribe-test.php"]), 1);
}

/// A port renamed for HyScribe runs for the original plugin's file in
/// `active_plugins`, from its own folder, and upgrades by it; one installed
/// while the runtime runs is seen, as installing renames a folder into the
/// plugins folder, and a second folder claiming the file stops both.
#[test]
fn runs_a_renamed_port_for_its_plugin_file() {
    const CF7: &str = "contact-form-7/wp-contact-form-7.php";
    let (dir, _, runtime) = installed();
    let manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
    let port = |id: &str| {
        manifest
            .replace("id = \"hyscribe-test\"", &format!("id = \"{id}\""))
            .replace("\"hyscribe-test/hyscribe-test.php\"", &format!("\"{CF7}\""))
    };
    let listed = files(&[CF7]);
    assert!(runtime.request(&listed, None, site()).0.is_none());
    assert!(runtime.upgrades(&listed, 9).0.is_empty());
    let staging = dir.path().join(".hyscribe-forms.new");
    std::fs::create_dir(&staging).unwrap();
    std::fs::write(staging.join(manifest::FILE), port("hyscribe-forms")).unwrap();
    std::fs::write(staging.join(COMPONENT), component()).unwrap();
    let folder = dir.path().join("hyscribe-forms");
    std::fs::rename(&staging, &folder).unwrap();
    crate::decisions::tests::approve_every(&installed::find(runtime.plugins(), CF7).unwrap());
    let request = runtime.request(&listed, None, site()).0.unwrap();
    assert_eq!(request.index("hyscribe-forms"), Some(0));
    assert_eq!(request.index("hyscribe-test"), None);
    // The test extension's own file is not the port's.
    assert!(runtime.request(&files(&[FILE]), None, site()).0.is_none());
    let (pending, _) = runtime.upgrades(&listed, 9);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].installed.folder, folder);
    installed::mark_upgraded(&folder, "0.1.0").unwrap();
    assert!(runtime.upgrades(&listed, 9).0.is_empty());
    // A fault is reported by its id, not by the folder of its file.
    std::fs::write(folder.join(UPGRADED), "x").unwrap();
    let (_, reports) = runtime.upgrades(&listed, 9);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].extension, "hyscribe-forms");
    std::fs::write(folder.join(COMPONENT), b"not wasm").unwrap();
    let (request, reports) = runtime.request(&listed, None, site());
    assert!(request.is_none());
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].extension, "hyscribe-forms");
    let twin = dir.path().join("twin");
    std::fs::create_dir(&twin).unwrap();
    std::fs::write(twin.join(manifest::FILE), port("twin")).unwrap();
    assert!(runtime.request(&listed, None, site()).0.is_none());
    assert!(runtime.upgrades(&listed, 9).0.is_empty());
}

/// The post types the request's first extension registered.
fn types(request: &Request) -> Vec<String> {
    let types = request.0.extensions.list[0].post_types().iter();
    types.map(|(name, _)| name.clone()).collect()
}

/// An extension whose `init` read an option loads again once the option
/// changes, its fault record going on from memory, not from its file; one
/// disabled since stays loaded.
#[test]
fn an_option_init_read_loads_it_again_when_it_changes() {
    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    let on: Arc<dyn Site> = site.clone();
    let active = files(&[FILE]);
    let first = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(!types(&first).contains(&"ext_stored".to_string()));
    let again = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!(set_of(&first), set_of(&again));
    let fault = faults::Counted {
        at: 1,
        kind: faults::Kind::Trap,
        hook: "ext_trap".into(),
    };
    first.0.extensions.list[0].count(fault);
    let counted = first.0.extensions.list[0].record();
    std::fs::remove_file(folder.join(faults::FILE)).unwrap();
    site.update_option("ext_types", text("ext_stored"), None)
        .unwrap();
    let stored = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_ne!(set_of(&first), set_of(&stored));
    assert!(types(&stored).contains(&"ext_stored".to_string()));
    assert_eq!(stored.0.extensions.list[0].record(), counted);
    stored.0.extensions.list[0]
        .disabled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    site.update_option("ext_types", text("ext_item_named_too_long"), None)
        .unwrap();
    let kept = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!(set_of(&stored), set_of(&kept));
    // Enabled again, it loads anew and its `init` fails on that name, once.
    kept.0.extensions.list[0]
        .disabled
        .store(false, std::sync::atomic::Ordering::Relaxed);
    let (failed, reports) = runtime.request(&active, None, on.clone());
    let failed = failed.unwrap();
    assert_eq!(failed.index("hyscribe-test"), None);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(failed.attached("comments_open"));
    assert!(runtime.request(&active, None, on).1.is_empty());
}

/// A taxonomy under the manifest's wildcard is registered once a stored
/// name asks for it, any other name fails the load.
#[test]
fn a_wildcard_registers_the_taxonomies_under_it() {
    let (_dir, _folder, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    let on: Arc<dyn Site> = site.clone();
    let active = files(&[FILE]);
    let names = |request: &Request| -> Vec<String> {
        let taxonomies = request.0.extensions.list[0].taxonomies().iter();
        taxonomies.map(|taxonomy| taxonomy.name.clone()).collect()
    };
    site.update_option("ext_types", text("tax:ext_pa_color"), None)
        .unwrap();
    let loaded = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(names(&loaded).contains(&"ext_pa_color".to_string()));
    site.update_option("ext_types", text("tax:ext_paint"), None)
        .unwrap();
    let (failed, reports) = runtime.request(&active, None, on);
    let failed = failed.unwrap();
    assert_eq!(failed.index("hyscribe-test"), None);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(failed.attached("comments_open"));
}

/// The filters of an extension's registrations are asked before the
/// request reads them, so the arguments they answer are the request's.
#[test]
fn registrations_are_read_past_their_filters() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    site.update_option("ext_screens", text("again"), None)
        .unwrap();
    let request = runtime.request(&files(&[FILE]), None, site).0.unwrap();
    let types = request.post_types();
    let (_, closed) = types.iter().find(|(name, _)| name == "ext_closed").unwrap();
    assert_eq!(closed.get_str("rest_base"), Some(&text("ext-shut")));
    assert_eq!(closed.get_str("description"), Some(&text("Shut.")));
    let taxonomies = request.taxonomies();
    let hidden = taxonomies.iter().find(|t| t.name == "ext_hidden").unwrap();
    assert_eq!(
        hidden.args.get_str("description"),
        Some(&text("ext_hidden of ext_ticket"))
    );
    assert_eq!(
        hidden.args.get_str("show_in_rest"),
        Some(&Value::Bool(true))
    );
    let links = request.core_links();
    let of_these = ["ext_closed", "ext_ticket"];
    let links = links.iter().map(|(on, name)| (&**on, &**name));
    let links: Vec<_> = links.filter(|(_, name)| of_these.contains(name)).collect();
    assert_eq!(
        links,
        [
            ("post_tag", "ext_ticket"),
            ("category", "ext_closed"),
            ("category", "ext_ticket"),
        ]
    );
}

/// The folder, runtime and site of a load, and its first request's answer.
type Loaded = (
    tempfile::TempDir,
    Runtime,
    Arc<TestSite>,
    (Option<Request>, Vec<Report>),
);

/// A request over `site` with the option `ext_init` set to `from`.
fn loaded_from(from: &str, refuse: bool) -> Loaded {
    let (dir, _, runtime) = installed();
    approve(&runtime);
    if refuse {
        let found = installed::find(runtime.plugins(), FILE).unwrap();
        let refuse = std::collections::BTreeSet::from(["init.reads".to_string()]);
        let approve = &items::of(&found.manifest) - &refuse;
        let asked = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 1,
        };
        decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
    }
    let site = TestSite::new();
    site.update_option("ext_init", text(from), None).unwrap();
    let on: Arc<dyn Site> = site.clone();
    let first = runtime.request(&files(&[FILE]), None, on);
    (dir, runtime, site, first)
}

/// The statements the site ran.
fn statements(site: &TestSite) -> usize {
    let log = site.log.lock().unwrap();
    log.iter()
        .filter(|line| line.starts_with("statement"))
        .count()
}

/// A transient `init` read, as WooCommerce reads the one holding its
/// attribute rows, registers what it names and loads again once it
/// changes, is deleted or runs out; and the same without `[init] reads`
/// is refused as a call in `init` always was.
#[test]
fn a_transient_init_read_loads_it_again_when_it_changes() {
    let (_dir, runtime, site, (first, reports)) = loaded_from("transient", false);
    assert_eq!(reports, Vec::new());
    let on: Arc<dyn Site> = site.clone();
    let active = files(&[FILE]);
    let first = first.unwrap();
    assert!(!types(&first).contains(&"ext_stored".to_string()));
    site.set_transient("ext_cache", text("ext_stored"), 0, false)
        .unwrap();
    let stored = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(types(&stored).contains(&"ext_stored".to_string()));
    let same = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!(set_of(&stored), set_of(&same));
    let checks = site.logged().into_iter().filter(|s| s == "peek ext_cache");
    assert_eq!(checks.count(), 2);
    site.delete_transient("ext_cache", false).unwrap();
    let gone = runtime.request(&active, None, on).0.unwrap();
    assert!(!types(&gone).contains(&"ext_stored".to_string()));
}

/// An address `init` asked for is asked for again, and only another one
/// loads the extension again.
#[test]
fn an_address_init_read_is_compared_with_the_site_s() {
    let site: Arc<dyn Site> = TestSite::new();
    let read = |answered: &str| {
        let call = crate::ContextCall::Get("home_url".into(), vec![text("/a")]);
        unchanged(&InitRead::Address(call, text(answered)), &site)
    };
    assert!(read("home_url(/a)"));
    assert!(!read("home_url(/b)"));
}

/// A transient read in `init` answers as before where the site withheld
/// `[init] reads`.
#[test]
fn a_transient_init_read_is_refused_without_its_grant() {
    let (_dir, _, _, (request, reports)) = loaded_from("transient", true);
    assert_eq!(request.unwrap().index("hyscribe-test"), None);
    let said = format!("{reports:?}");
    assert!(said.contains("runs in a request, not in init"), "{said}");
}

/// A `SELECT` of its own table in `init` runs once and again after a write
/// of the host's, never a write nor another table.
#[test]
fn a_statement_init_read_loads_it_again_after_a_write() {
    let (_dir, runtime, site, (first, reports)) = loaded_from("rows", false);
    assert_eq!(reports, Vec::new());
    let first = first.unwrap();
    assert!(types(&first).contains(&"ext_stored".to_string()));
    assert_eq!(statements(&site), 2);
    let kept = &first.0.extensions.list[0].init_reads;
    let kept = kept
        .iter()
        .filter(|read| matches!(read, InitRead::Writes(..)));
    assert_eq!(kept.count(), 1);
    let on: Arc<dyn Site> = site.clone();
    let active = files(&[FILE]);
    let again = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!((set_of(&first), statements(&site)), (set_of(&again), 2));
    site.writes
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let after = runtime.request(&active, None, on).0.unwrap();
    assert_ne!(set_of(&again), set_of(&after));
    assert_eq!(statements(&site), 4);
}

/// Neither a write of its own table nor a read of another is let through
/// in `init`.
#[test]
fn a_statement_in_init_reads_only_its_own_tables() {
    for (from, kept) in [
        ("write", "ext_doc"),
        ("posts", "ext_gadget"),
        ("lock", "ext_gadget"),
    ] {
        let (_dir, _, site, (request, reports)) = loaded_from(from, false);
        assert_eq!(reports, Vec::new());
        assert!(
            types(&request.unwrap()).contains(&kept.to_string()),
            "{from}"
        );
        assert_eq!(statements(&site), 0, "{from}");
    }
}

/// The test extension's endpoints and tags (SDK 0.9), after its rules in
/// the order added, with their query vars: a tag PHP turns away is not
/// among them, an empty query is the name's.
#[test]
fn endpoints_and_tags_follow_the_rules_in_order() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    site.update_option("ext_endpoints", text("1"), None)
        .unwrap();
    let on: Arc<dyn Site> = site;
    let request = runtime.request(&files(&[FILE]), None, on).0.unwrap();
    let rewritten = request.rewritten();
    let endpoint = |name: &str, places, var: Option<&str>| {
        crate::Rewritten::Endpoint(crate::Endpoint {
            name: name.into(),
            places,
            query_var: var.map(String::from),
        })
    };
    let tag = |tag: &str, regex: &str, query: &str| {
        crate::Rewritten::Tag(crate::Tag {
            tag: tag.into(),
            regex: regex.into(),
            query: query.into(),
        })
    };
    let added = [
        endpoint("ext-api", 8191, Some("ext-api")),
        endpoint("ext/file/x", 8191, Some("ext/file/x")),
        endpoint("ext-orders", 4096, Some("ext-orders")),
        endpoint("ext-pay", 4160, Some("ext_pay")),
        endpoint("ext-none", 65, None),
        endpoint("ext-year", 2440, Some("ext-year")),
        endpoint("ext-orders", 4098, Some("ext-orders")),
        tag("%ext_code%", "([a-z]{2})", "ext_code="),
        tag("%ext_num%", "([0-9]+)", "ext_num="),
        tag("%post_id%", "([0-9]{1,9})", "p="),
        tag("%author%", "([a-z0-9-]+)", "author_name="),
        tag("%ext_product_tag%", "([a-z-]+)", "ext_product_tag="),
    ];
    let tail = rewritten.len().checked_sub(added.len()).unwrap();
    assert_eq!(rewritten[tail..], added);
    assert!(matches!(rewritten[tail - 1], crate::Rewritten::Rule(_)));
    // The dispatcher hands the same list to the writes that store the rules.
    use hyscribe_model::hooks::{Dispatch, RewriteItem};
    let items = Dispatch::rewritten(&request);
    assert_eq!(items.len(), rewritten.len());
    let mut seen = [false; 5];
    for (item, own) in items.iter().zip(&rewritten) {
        match (item, own) {
            (RewriteItem::Rule(regex, query, top), crate::Rewritten::Rule(rule)) => {
                assert_eq!((regex, query, *top), (&rule.regex, &rule.query, rule.top));
                seen[0] = true;
            }
            (RewriteItem::PostType(name, args), crate::Rewritten::PostType(own, given)) => {
                assert_eq!((name, args), (own, given));
                seen[1] = true;
            }
            (RewriteItem::Taxonomy(item), crate::Rewritten::Taxonomy(own)) => {
                assert_eq!(item.name, own.name);
                assert_eq!(item.object_types, own.object_types);
                seen[2] = true;
            }
            (RewriteItem::Endpoint(name, places, var), crate::Rewritten::Endpoint(own)) => {
                assert_eq!(
                    (name, *places, var),
                    (&own.name, own.places, &own.query_var)
                );
                seen[3] = true;
            }
            (RewriteItem::Tag(tag, regex, query), crate::Rewritten::Tag(own)) => {
                assert_eq!((tag, regex, query), (&own.tag, &own.regex, &own.query));
                seen[4] = true;
            }
            _ => panic!("{item:?} is not {own:?}"),
        }
    }
    // Rules, endpoints and tags are there; types and taxonomies need another
    // state, which `Request::rewritten` and its mapping do alike.
    assert!(seen[0] && seen[3] && seen[4]);
    let vars = request.query_vars();
    let vars: Vec<&str> = vars.iter().map(String::as_str).skip(9).collect();
    let own = ["ext-api", "ext/file/x", "ext-orders", "ext_pay", "ext-year"];
    assert_eq!(vars, [&own[..], &["ext_num", "ext_product_tag"]].concat());
}

/// The cron fires a hook to the approved active extensions that name it
/// as an action, never a sensitive one they do not.
#[test]
fn the_cron_hooks_are_the_active_extensions_actions() {
    let (_dir, _, runtime) = installed();
    assert!(!runtime.cron_hooks(&files(&[FILE])).answers("ext_event"));
    approve(&runtime);
    let hooks = runtime.cron_hooks(&files(&[FILE, "missing/missing.php"]));
    assert!(hooks.answers("ext_event"));
    assert!(!hooks.answers("ext_cron"));
    assert!(!hooks.answers("wp_version_check"));
    assert!(!runtime.cron_hooks(&[]).answers("ext_event"));
    // Its recurrences are the manifest's, once approved.
    let schedules = [
        ("ext_minute".to_owned(), 60),
        ("ext_week".to_owned(), 604_800),
    ];
    assert_eq!(hooks.schedules(), schedules);
    assert!(
        runtime
            .cron_hooks(&files(&["missing/missing.php"]))
            .schedules()
            .is_empty()
    );
}

/// An extension loads and runs without a hook an update added that waits:
/// what it registers on it is left out, and nothing is reported.
#[test]
fn a_hook_an_update_added_is_left_out_until_approved() {
    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    let record = folder.join(decisions::FILE);
    let decided = std::fs::read_to_string(&record).unwrap();
    let wait = |hooks: &[&str]| {
        let lines = hooks
            .iter()
            .map(|hook| format!("pending hooks.added-{hook}\n"));
        std::fs::write(&record, decided.clone() + &lines.collect::<String>()).unwrap();
    };
    let active = files(&[FILE]);
    let heard = || {
        let (request, reports) = runtime.request(&active, None, site());
        assert_eq!(reports, Vec::new());
        request.unwrap().attached("the_content")
    };
    wait(&["filter:the_content"]);
    assert!(!heard());
    // The guest's `init` checks what scheduling this event answers it, so no
    // request runs while its hook waits.
    wait(&["action:ext_event", "filter:the_content"]);
    assert!(!runtime.cron_hooks(&active).answers("ext_event"));
    let approve = [
        "hooks.added-action:ext_event",
        "hooks.added-filter:the_content",
    ];
    let approve = approve.map(str::to_owned).into();
    let asked = decisions::Asked {
        approve: &approve,
        refuse: &Default::default(),
        seen: None,
        user: 1,
        at: 1,
    };
    decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
    assert!(heard());
    assert!(runtime.cron_hooks(&active).answers("ext_event"));
}

/// A recurrence two extensions both declare is known to neither, so one
/// cannot change the other's reschedules; one declared once is known.
#[test]
fn a_recurrence_two_extensions_declare_is_known_to_neither() {
    let with = |entries: &[&str]| Grants {
        schedules: entries.iter().map(|entry| (*entry).to_owned()).collect(),
        ..Grants::default()
    };
    let hooks = CronHooks(vec![
        with(&["shared=60", "mine=120"]),
        with(&["shared=300", "yours=600"]),
    ]);
    let own = [("mine".to_owned(), 120), ("yours".to_owned(), 600)];
    assert_eq!(hooks.schedules(), own);
}

/// The comment types a plugin keeps private are those of its manifest for
/// as long as it is active, approved or not, and follow the manifest when
/// it changes.
#[test]
fn the_private_comment_types_are_the_active_plugins_manifest_types() {
    let (_dir, folder, runtime) = installed();
    let active = files(&[FILE, "missing/missing.php"]);
    assert_eq!(runtime.private_comment_types(&active), ["ext_private"]);
    // Asked again, it answers from what it kept: a manifest of the same
    // size and time, rewritten, is not read again.
    let path = folder.join(manifest::FILE);
    let time = std::fs::metadata(&path).unwrap().modified().unwrap();
    let same = String::from_utf8_lossy(MANIFEST).replace("ext_private", "ext_privatf");
    std::fs::write(&path, same).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(time).unwrap();
    drop(file);
    assert_eq!(runtime.private_comment_types(&active), ["ext_private"]);
    assert!(runtime.private_comment_types(&[]).is_empty());
    assert!(
        runtime
            .private_comment_types(&files(&["missing/missing.php"]))
            .is_empty()
    );
    // Read again when the manifest changes, and once more when it goes back.
    let changed = String::from_utf8_lossy(MANIFEST).replace("ext_private", "ext_other");
    std::fs::write(folder.join(manifest::FILE), format!("{changed}\n")).unwrap();
    assert_eq!(runtime.private_comment_types(&active), ["ext_other"]);
    std::fs::write(folder.join(manifest::FILE), MANIFEST).unwrap();
    assert_eq!(runtime.private_comment_types(&active), ["ext_private"]);
}

/// Each permission of the test extension refused alone: no call of its
/// `init` traps or fails, and it loads, unless the transcript of answers its
/// `init` checks itself against (`IN_INIT`) changed with the refusal; that
/// is the guest's own check, run once every registration went through.
#[test]
fn each_permission_refused_alone_runs_without_a_fault() {
    let (_dir, _, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let all = items::of(&found.manifest);
    for item in all.difference(&items::mandatory(&found.manifest)) {
        let refuse = std::collections::BTreeSet::from([item.clone()]);
        let approve = &all - &refuse;
        let asked = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 1,
        };
        decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
        let (request, reports) = runtime.request(&files(&[FILE]), None, site());
        let transcript = "Err(SdkError::Failed(\"runs in a request, not in init\"))\n";
        match reports.as_slice() {
            [] => {
                let echoed = request.unwrap().filter("ext_echo", text("x"), &[]);
                assert_eq!(echoed, text("x"), "{item}");
            }
            [
                Report {
                    hook,
                    fault: Fault::Refused(said),
                    ..
                },
            ] => {
                assert!(
                    hook == "load" && said.starts_with(transcript),
                    "{item}: {said}"
                );
            }
            _ => panic!("{item}: {reports:?}"),
        }
    }
}

/// A required permission withheld stops the extension with why, at the
/// next request, and approving it runs it again at the one after.
#[test]
fn a_required_permission_withheld_stops_it() {
    let (_dir, folder, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let mail = std::collections::BTreeSet::from(["capabilities.mail".to_string()]);
    let approve = &items::of(&found.manifest) - &mail;
    let none = std::collections::BTreeSet::new();
    let asked = |approve| decisions::Asked {
        approve,
        refuse: &none,
        seen: None,
        user: 1,
        at: 1,
    };
    decisions::decide(runtime.plugins(), "hyscribe-test", asked(&approve)).unwrap();
    let manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
    let requiring = manifest.replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = [\"capabilities.mail\"]",
        1,
    );
    std::fs::write(folder.join(manifest::FILE), requiring).unwrap();
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    assert!(request.is_none());
    let why = "capabilities.mail is required: the extension does not run without it; approve it on its Permissions screen in hs-admin";
    assert!(
        matches!(reports.as_slice(), [Report { fault: Fault::Refused(said), .. }] if said == why),
        "{reports:?}"
    );
    // Nor does it activate.
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let refused = runtime.activating(&[], &found, site());
    assert!(
        matches!(&refused, Err(Fault::Refused(said)) if said == why),
        "{:?}",
        refused.err()
    );
    decisions::decide(runtime.plugins(), "hyscribe-test", asked(&mail)).unwrap();
    let (request, reports) = runtime.request(&files(&[FILE]), None, site());
    assert!(request.is_some());
    assert_eq!(reports, Vec::new());
}

/// `init` reads the constants the runtime is configured with: `EXT_LIMIT`
/// at 42 registers a post type.
#[test]
fn init_reads_the_configured_constants() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let set = [("EXT_LIMIT".to_string(), "42".to_string())];
    let runtime = runtime.with_constants(set.into_iter().collect());
    let on: Arc<dyn Site> = TestSite::new();
    let request = runtime.request(&files(&[FILE]), None, on).0.unwrap();
    assert!(types(&request).contains(&"ext_limited".to_string()));
}

/// The test extension's `init` fails with the answers the host gave its
/// registrations while the option `ext_probe` names a mode, which the
/// report of the load carries.
fn probed(mode: &str, more_templates: bool) -> String {
    let (_dir, folder, runtime) = installed();
    if more_templates {
        let manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
        let names: String = (0..128)
            .map(|n| format!(", \"templates/t{n}.php\""))
            .collect();
        let own = "own = [\"templates/ext-archive.php\"";
        let wider = manifest.replacen(own, &format!("{own}{names}"), 1);
        assert_ne!(wider, manifest);
        std::fs::write(folder.join(manifest::FILE), wider).unwrap();
    }
    approve(&runtime);
    let site = TestSite::new();
    site.update_option("ext_probe", text(mode), None).unwrap();
    let on: Arc<dyn Site> = site;
    let (request, reports) = runtime.request(&files(&[FILE]), None, on);
    assert_eq!(request.unwrap().index("hyscribe-test"), None);
    match reports.as_slice() {
        [
            Report {
                fault: Fault::Refused(said),
                ..
            },
        ] => said.clone(),
        other => panic!("{other:?}"),
    }
}

/// A page ID in `ext_probe`, as the untrash state keeps it, names no mode:
/// `init` loads.
#[test]
fn a_probe_option_naming_no_mode_loads() {
    let (_dir, _folder, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    site.update_option("ext_probe", text("45"), None).unwrap();
    let on: Arc<dyn Site> = site;
    let (request, reports) = runtime.request(&files(&[FILE]), None, on);
    assert!(request.is_some(), "{reports:?}");
    assert!(reports.is_empty(), "{reports:?}");
}

/// A widget's registration is checked, bounded and counted by the host.
#[test]
fn a_widget_registration_is_checked_and_bounded() {
    let said = probed("widgets", false);
    let invalid = |why: &str| format!("Err(SdkError::Invalid(\"{why}\"))");
    let base = "is not an id_base: at most 64 of a-z, 0-9, _ and -";
    let expected = [
        invalid(&format!("Bad {base}")),
        invalid(&format!(" {base}")),
        invalid(&format!("{} {base}", "a".repeat(65))),
        invalid("ext_widget is registered already"),
        invalid("a widget's texts are at most 1000 bytes"),
        "Ok(())x1".into(),
        "Err(SdkError::Denied(\"widget ext_other is not in the manifest\"))".into(),
        "Ok(())x14".into(),
        invalid("at most 16 widgets an extension"),
        "Err(SdkError::Denied(\"widget ext_other is not in the manifest\"))".into(),
        invalid("ext_w16 is no widget still without a form"),
        invalid("ext_widget is no widget still without a form"),
    ];
    assert!(said.contains(&expected.join(" ")), "{said}");
}

/// A page template's file is checked, named by the manifest, added once and
/// counted.
#[test]
fn a_page_template_is_checked_and_bounded() {
    let said = probed("templates", true);
    let invalid = |why: &str| format!("Err(SdkError::Invalid(\"{why}\"))");
    let expected = [
        invalid("../x.php is not a PHP file inside the package"),
        invalid("x.html is not a PHP file inside the package"),
        invalid("templates/ext-archive.php is added already"),
        "Err(SdkError::Denied(\"template templates/other.php is not in the manifest\"))".into(),
        "Ok(())x127".into(),
        invalid("at most 128 page templates an extension"),
    ];
    assert!(said.contains(&expected.join(" ")), "{said}");
}

/// The widgets, items and Permalinks sections of the `ext_admin` state
/// (SDK 0.9): what is registered, in the order added, what a widget and
/// the sections print, and nothing without the state.
#[test]
fn the_admin_surfaces_follow_ext_admin() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let active = files(&[FILE]);
    let bare = runtime.request(&active, None, site()).0.unwrap();
    assert!(bare.dashboard_widgets().is_empty() && bare.bar_nodes().is_empty());
    assert!(bare.settings_sections("permalink").is_empty());
    assert!(bare.settings_fields("permalink", "optional").is_empty());
    let on = TestSite::new();
    on.set_option("ext_admin", "1");
    let site: Arc<dyn Site> = on.clone();
    let request = runtime.request(&active, None, site).0.unwrap();
    let widgets: Vec<_> = request
        .dashboard_widgets()
        .into_iter()
        .map(|(ext, w)| (ext, w.id, w.title, w.capability, w.context, w.priority))
        .collect();
    let widget = |id: &str, title: &str, cap: &str, context: &str, priority: &str| {
        let (id, title, cap) = (id.to_string(), title.to_string(), cap.to_string());
        (0, id, title, cap, context.to_string(), priority.to_string())
    };
    assert_eq!(
        widgets,
        [
            widget("ext_widget", "Ext Widget", "edit_posts", "normal", "core"),
            widget(
                "ext_widget_side",
                "Ext <em>Side</em>",
                "edit_posts",
                "side",
                "high"
            ),
            widget(
                "ext_widget_late",
                "Ext Late",
                "manage_options",
                "normal",
                "low"
            ),
        ]
    );
    let body = "<p class=\"ext-widget\" id=\"ext_widget_side-body\">Widget ext_widget_side</p>";
    assert_eq!(request.widget(0, "ext_widget_side"), body.as_bytes());
    assert!(request.widget(0, "nope").is_empty() && request.widget(5, "ext_widget").is_empty());
    let nodes: Vec<_> = request
        .bar_nodes()
        .into_iter()
        .map(|(_, n)| (n.id, n.parent, n.capability, n.screens, n.priority))
        .collect();
    let node = |id: &str, parent: &str, cap: &str, screens: &str, priority: i32| {
        let (id, parent, cap) = (id.to_string(), parent.to_string(), cap.to_string());
        (id, parent, cap, screens.to_string(), priority)
    };
    assert_eq!(
        nodes,
        [
            node("ext-bar", "", "edit_posts", "both", 90),
            node("ext-bar-child", "ext-bar", "", "both", 90),
            node("ext-bar-late", "site-name", "", "front", 31),
            node("ext-bar-admin", "", "manage_options", "admin", 5),
        ]
    );
    let field = |name: &str| {
        format!(
            "<input name=\"{name}\" id=\"{name}\" type=\"text\" value=\"\" class=\"regular-text\" />"
        )
    };
    let sections = String::from_utf8(request.settings_sections("permalink")).unwrap();
    assert!(sections.starts_with("<h2 id=\"wp-settings-section-ext_permalink-"));
    let tail = format!(
        ">Ext permalinks</h2>\n<p class=\"ext-permalink-section\">Ext permalink settings</p><table class=\"form-table\" role=\"presentation\"><tr><th scope=\"row\"><label for=\"ext_permalink_tag\">Ext tag</label></th><td>{}</td></tr></table>",
        field("ext_permalink_tag")
    );
    assert!(sections.ends_with(&tail), "{sections}");
    let rows = String::from_utf8(request.settings_fields("permalink", "optional")).unwrap();
    let row = format!(
        "<tr><th scope=\"row\">Ext base</th><td>{}</td></tr>",
        field("ext_permalink_base")
    );
    assert_eq!(rows, row);
    assert!(request.settings_fields("permalink", "other").is_empty());
    assert!(request.settings_sections("general").is_empty());
    on.set_option("ext_admin", "limit");
    assert_eq!(request.widget(0, "ext_widget"), vec![b'x'; 256 << 10]);
    on.set_option("ext_admin", "large");
    assert!(request.widget(0, "ext_widget").is_empty());
    assert!(request.reports().is_empty());
}

/// A page named like a file, shown to those with either of its two
/// capabilities (SDK 0.9), answers an export from its load action with a
/// download: `respond` is allowed there, as on the front end.
#[test]
fn a_file_named_page_answers_its_export_from_the_load_action() {
    let (_dir, _, runtime) = installed();
    approve(&runtime);
    let active = files(&[FILE]);
    let none = runtime.request(&active, None, site()).0.unwrap();
    assert!(
        none.pages()
            .iter()
            .all(|(_, page)| !page.slug.ends_with(".php"))
    );
    let on = TestSite::new();
    on.set_option("ext_hooks", "file");
    let site: Arc<dyn Site> = on.clone();
    let (request, reports) = runtime.request(&active, None, site);
    let request = request.unwrap();
    assert_eq!(reports, Vec::new());
    let pages: Vec<_> = request
        .pages()
        .into_iter()
        .map(|(_, page)| (page.parent, page.capability, page.slug))
        .filter(|(_, _, slug)| slug.ends_with(".php"))
        .collect();
    let parent = Some("hyscribe-test-file.php".to_string());
    let sub = "hyscribe-test-file-sub.php".to_string();
    assert_eq!(
        pages,
        [
            (
                None,
                "hyscribe_none|manage_options".to_string(),
                "hyscribe-test-file.php".to_string()
            ),
            (parent, "manage_options".to_string(), sub),
        ]
    );
    let load = "load-toplevel_page_hyscribe-test-file";
    request.action(load, &[]);
    assert_eq!(request.answer(), None);
    let get = Value::Array(vec![(Key::String(b"ext_export".to_vec()), text("1"))]);
    *crate::tests::held(&on.superglobals) = Arc::new(Superglobals {
        get,
        ..Superglobals::default()
    });
    request.action(load, &[]);
    let headers = [
        ("Content-Type", "text/csv; charset=UTF-8"),
        ("Content-Disposition", "attachment; filename=\"ext.csv\""),
    ];
    let headers = headers.map(|(name, value)| (name.to_string(), value.to_string()));
    assert_eq!(
        request.answer(),
        Some(Answer::Sent(
            200,
            headers.to_vec(),
            b"id,name\n1,Ext\n".to_vec()
        ))
    );
    let page =
        "<div class=\"wrap\"><h1>HyScribe Test File</h1><p id=\"ext-file\">ext-file</p></div>";
    assert_eq!(
        request.page(0, "hyscribe-test-file.php").as_deref(),
        Some(page.as_bytes())
    );
}

/// Each item of the admin surfaces refused alone leaves the others and the
/// extension running with no fault.
#[test]
fn a_withheld_admin_surface_is_left_out() {
    let (_dir, _, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let all = items::of(&found.manifest);
    let withheld = [
        ("admin.dashboard_widgets:ext_widget_side", "widget"),
        ("admin.bar_nodes:ext-bar-late", "node"),
        ("admin.core_settings:permalink", "screen"),
    ];
    for (item, what) in withheld {
        let refuse = std::collections::BTreeSet::from([item.to_string()]);
        let approve = &all - &refuse;
        let asked = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 1,
        };
        decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
        let on = TestSite::new();
        on.set_option("ext_admin", "1");
        let site: Arc<dyn Site> = on;
        let (request, reports) = runtime.request(&files(&[FILE]), None, site);
        assert!(reports.is_empty(), "{item}: {reports:?}");
        let request = request.unwrap();
        let widgets = request.dashboard_widgets().len();
        let nodes = request.bar_nodes().len();
        let printed = request.settings_sections("permalink").len()
            + request.settings_fields("permalink", "optional").len();
        let expected = match what {
            "widget" => (2, 4, true),
            "node" => (3, 3, true),
            _ => (3, 4, false),
        };
        assert_eq!((widgets, nodes, printed > 0), expected, "{item}");
    }
}

/// Without `[admin] scripts`, what the extension prints on an hs-admin screen
/// passes the admin's kses list, which the test site marks `kses[...]`: its
/// pages and their titles, dashboard widgets and their titles, toolbar items,
/// settings sections and fields, meta boxes and their titles, a printing
/// action and a filter the admin prints. With the item, or off a screen, it
/// stays as it printed it.
#[test]
fn admin_markup_passes_kses_without_admin_scripts() {
    let (_dir, _, runtime) = installed();
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let all = items::of(&found.manifest);
    let shown = |refused: bool, screen: bool| {
        let refuse: std::collections::BTreeSet<String> = refused
            .then(|| items::ADMIN_SCRIPTS.to_string())
            .into_iter()
            .collect();
        let approve = &all - &refuse;
        let asked = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 1,
        };
        decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
        let on = TestSite::new();
        on.set_option("ext_admin", "1");
        on.set_option("ext_boxes", "on");
        on.set_option("ext_hooks", "on");
        on.screen
            .store(screen, std::sync::atomic::Ordering::Relaxed);
        let site: Arc<dyn Site> = on;
        let (request, reports) = runtime.request(&files(&[FILE]), None, site);
        assert!(reports.is_empty(), "{reports:?}");
        let request = request.unwrap();
        let mut printed = Vec::new();
        let mut add = |bytes: Vec<u8>| printed.push(String::from_utf8(bytes).unwrap());
        add(request.widget(0, "ext_widget_side"));
        add(request.settings_fields("permalink", "optional"));
        add(request.page(0, "hyscribe-test-top").unwrap());
        placed(&request, "post");
        add(request.meta_box("ext_box_side", 7).unwrap());
        let footer = request.filter("admin_footer_text", text("<b>x</b>"), &[]);
        add(footer.as_bytes().unwrap().to_vec());
        let titles = request
            .dashboard_widgets()
            .into_iter()
            .map(|(_, w)| w.title);
        let titles = titles.chain(request.bar_nodes().into_iter().map(|(_, n)| n.title));
        let pages = request.pages().into_iter();
        let titles = titles.chain(pages.flat_map(|(_, p)| [p.page_title, p.menu_title]));
        let boxes = request
            .meta_boxes("post", &Value::Array(Vec::new()))
            .into_iter();
        printed.extend(titles.chain(boxes.map(|found| found.title)));
        // A filter the admin does not print as markup keeps its answer.
        let classes = Value::Array(vec![(Key::Int(0), text("<i>x</i>"))]);
        let classes = request.filter("body_class", classes, &[]);
        let first = classes
            .as_array()
            .and_then(|entries| entries.first().cloned());
        assert_eq!(first.map(|(_, class)| class), Some(text("<i>x</i>")));
        printed
    };
    let held = shown(true, true);
    assert!(held.len() > 8, "{held:?}");
    assert!(
        held.iter().all(|text| text.starts_with("kses[")),
        "{held:?}"
    );
    for (refused, screen) in [(false, true), (true, false)] {
        let printed = shown(refused, screen);
        assert_eq!(printed.len(), held.len());
        assert!(
            printed.iter().all(|text| !text.starts_with("kses[")),
            "{printed:?}"
        );
    }
}

/// Without `[admin] scripts`, on an hs-admin screen and in `admin-ajax.php`
/// (the test site marks the admin's kses list `kses[...]`): a markup
/// filter's answer passes the list, whether the host asks for the filter or
/// a step of a chain carries it; a script's filter keeps its value; the
/// editor's canvas assets stay as given while its other settings are the
/// extension's; in Ajax what a printing action of core's prints is held, and
/// the extension's own Ajax action prints as it is. With the item, or on the
/// front end, every answer is taken as it is.
#[test]
fn admin_filters_are_held_without_admin_scripts() {
    let (dir, folder, _) = installed();
    let more = "filters = [\"default_avatar_select\", \"manage_posts_custom_column\", ";
    let widened = String::from_utf8_lossy(MANIFEST).replacen("filters = [", more, 1);
    std::fs::write(folder.join(manifest::FILE), widened).unwrap();
    let runtime = Runtime::new(dir.path(), &dir.path().join("themes"));
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let all = items::of(&found.manifest);
    let script = "<script>ext()</script>";
    for (refused, screen, ajax) in [
        (true, true, false),
        (true, false, true),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let case = format!("{refused} {screen} {ajax}");
        let held = refused && (screen || ajax);
        let refuse: std::collections::BTreeSet<String> = refused
            .then(|| items::ADMIN_SCRIPTS.to_string())
            .into_iter()
            .collect();
        let approve = &all - &refuse;
        let asked = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 1,
        };
        decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
        let on = TestSite::new();
        let hooks = concat!(
            "on:scripted:default_avatar_select,manage_posts_custom_column,",
            "mce_external_plugins,block_editor_settings_all"
        );
        on.set_option("ext_hooks", hooks);
        on.screen
            .store(screen, std::sync::atomic::Ordering::Relaxed);
        on.ajax.store(ajax, std::sync::atomic::Ordering::Relaxed);
        let site: Arc<dyn Site> = on;
        let (request, reports) = runtime.request(&files(&[FILE]), None, site);
        assert!(reports.is_empty(), "{reports:?}");
        let request = request.unwrap();
        let marked = |text: String| match held {
            true => format!("kses[{text}]"),
            false => text,
        };
        // A filter the admin prints, as the host asks for it.
        let avatars = request.filter("default_avatar_select", text("<b>a</b>"), &[]);
        let expected = marked(format!("<b>a</b>{script}"));
        assert_eq!(avatars, text(&expected), "{case}");
        // As a step of a chain an extension runs.
        let entries = request.0.chain("admin_footer_text").to_vec();
        let mut footer = [text("x")];
        let step = crate::request::Fired::Step;
        request
            .0
            .fire("admin_footer_text", &entries, &mut footer, step);
        let footer = String::from_utf8_lossy(footer[0].as_bytes().unwrap()).into_owned();
        assert_eq!(footer.starts_with("kses[x<span"), held, "{case}: {footer}");
        // A script's filter keeps its value.
        let plugins = request.filter("mce_external_plugins", Value::Array(Vec::new()), &[]);
        assert_eq!(plugins.get_str("ext").is_none(), held, "{case}");
        // The editor keeps its canvas assets, and the extension's settings.
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let given = Value::Array(vec![(key("__unstableResolvedAssets"), text("core"))]);
        let settings = request.filter("block_editor_settings_all", given, &[]);
        let assets = settings.get_str("__unstableResolvedAssets");
        assert_eq!(assets == Some(&text("core")), held, "{case}");
        assert_eq!(settings.get_str("ext"), Some(&text(script)), "{case}");
        // What a printing action prints.
        let mut none = |_: Option<i32>| Vec::new();
        let column = request.printing("manage_posts_custom_column", &[text("a")], &mut none);
        let expected = marked(format!("a{script}"));
        assert_eq!(String::from_utf8(column).unwrap(), expected, "{case}");
        if ajax {
            let own = request.printing("wp_ajax_ext_echo", &[], &mut none);
            assert_eq!(own, b"pong", "{case}");
        }
    }
}

/// A request of the test extension with `ext_boxes` and `ext_hooks` as given.
fn boxed(boxes: &str, hooks: &str) -> (tempfile::TempDir, Runtime, Arc<TestSite>) {
    let (dir, _, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    if !boxes.is_empty() {
        site.set_option("ext_boxes", boxes);
    }
    if !hooks.is_empty() {
        site.set_option("ext_hooks", hooks);
    }
    (dir, runtime, site)
}

/// The boxes of the editor of a post type, as `(id, context, priority)`.
fn placed(request: &Request, kind: &str) -> Vec<(String, String, String)> {
    let post = Value::Array(Vec::new());
    let boxes = request.meta_boxes(kind, &post);
    boxes
        .into_iter()
        .map(|found| (found.id, found.context, found.priority))
        .collect()
}

/// The meta boxes of the `ext_boxes` state (SDK 0.10): those of `init`, those
/// the `add_meta_boxes` callbacks add, one added and taken down again, one
/// of core's ID and one of a type nobody granted left out, and a box of the
/// page type from the hook of its own.
#[test]
fn the_meta_boxes_follow_ext_boxes() {
    let (_dir, runtime, site) = boxed("on", "");
    let none = runtime.request(&files(&[FILE]), None, TestSite::new()).0;
    assert!(placed(&none.unwrap(), "post").is_empty());
    let on: Arc<dyn Site> = site;
    let (request, reports) = runtime.request(&files(&[FILE]), None, on);
    assert_eq!(reports, Vec::new());
    let request = request.unwrap();
    let boxes = |kind| {
        placed(&request, kind)
            .into_iter()
            .map(|(id, context, priority)| format!("{id} {context} {priority}"))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        boxes("post"),
        [
            "ext_box_side side high",
            "ext_box_normal normal default",
            "ext_box_late advanced low",
            "ext_box_adv advanced default",
            "ext_box_normal_core normal core",
        ]
    );
    assert_eq!(
        boxes("page"),
        [
            "ext_box_normal normal default",
            "ext_box_late advanced low",
            "ext_box_adv advanced default",
            "ext_box_normal_core normal core",
            "ext_box_page_side side low",
        ]
    );
    // A type no box is added to has none of the extension's.
    assert!(boxes("ext_item").iter().all(|found| found.contains("core")));
    placed(&request, "post");
    let printed = String::from_utf8(request.meta_box("ext_box_side", 7).unwrap()).unwrap();
    assert!(printed.starts_with("<p>Box ext_box_side of post 7</p><input type=\"hidden\" name=\"ext_box_side_nonce\" value=\""));
    assert!(printed.ends_with("<input type=\"text\" name=\"ext_box_side\" value=\"\" />"));
    assert_eq!(request.meta_box("ext_box_gone", 7), None);
    assert_eq!(request.meta_box("submitdiv", 7), None);
}

/// A box whose callback fails or prints more than a box may is left out, the
/// others stay.
#[test]
fn a_failing_meta_box_is_left_out() {
    let (_dir, runtime, site) = boxed("fault", "");
    let on: Arc<dyn Site> = site;
    let request = runtime.request(&files(&[FILE]), None, on).0.unwrap();
    placed(&request, "post");
    assert_eq!(request.meta_box("ext_box_adv", 3), None);
    assert!(request.meta_box("ext_box_side", 3).is_some());
    let reports = request.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].hook, "ext_box_adv");
}

/// The Help tabs and sidebar of the `help` state (SDK 0.10): in the order
/// WordPress sorts them, one replacing another of its ID, an ID cleaned as
/// `sanitize_html_class()` does, a tab with no title dropped, one too long
/// refused, and none outside the page's own load action.
#[test]
fn the_help_panel_follows_the_load_action() {
    let (_dir, runtime, site) = boxed("", "help");
    let on: Arc<dyn Site> = site.clone();
    let request = runtime.request(&files(&[FILE]), None, on).0.unwrap();
    let load = "load-toplevel_page_hyscribe-test-top";
    request.action(load, &[]);
    let (tabs, sidebar) = request.help();
    assert!(tabs.is_empty() && sidebar.is_empty());
    request.loading_page(0);
    request.action(load, &[]);
    let (tabs, sidebar) = request.help();
    let seen: Vec<_> = tabs
        .iter()
        .map(|tab| {
            (
                tab.id.as_str(),
                tab.title.as_str(),
                tab.content.as_str(),
                tab.priority,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("extoverview", "Stripped id", "<p>Stripped</p>", 1),
            ("ext-early", "Early", "<p>Early</p>", 5),
            ("ext-overview", "Overview", "<p>Second overview</p>", 10),
            ("ext-late", "Late <b>Tab</b>", "<p>Late</p>", 20),
            ("ext-same", "Same priority", "<p>Same</p>", 20),
        ]
    );
    assert_eq!(
        sidebar,
        "<p><strong>For more information:</strong></p><p>Ext sidebar</p>"
    );
    // The call that follows the last tab answers each as it did: the
    // oversized tab is refused.
    let Some(Value::String(ran)) = site.option("ext_ran") else {
        panic!("{:?}", site.option("ext_ran"));
    };
    let ran = String::from_utf8(ran).unwrap();
    let refused = "Err(SdkError::Invalid(\"help is at most 64 KiB of markup\"))|";
    assert!(ran.ends_with(refused), "{ran}");
    // Another extension's page leaves the panel as it was.
    request.loading_page(5);
    request.action(load, &[]);
    assert!(request.help().0.is_empty());
}

/// Only deciding hooks are remembered across a failed `init`; sign in and
/// `map_meta_cap` stay open so nobody is locked out.
#[test]
fn deciding_hooks_exclude_sign_in_and_non_deciding_ones() {
    for hook in [
        "user_registration_email",
        "register_post",
        "registration_errors",
        "lostpassword_user_data",
        "lostpassword_post",
        "lostpassword_errors",
        "pre_comment_on_post",
        "preprocess_comment",
        "pre_comment_approved",
        "comments_open",
        "pings_open",
        "comments_clauses",
        "comment_feed_where",
        "upload_mimes",
        "wp_check_filetype_and_ext",
        "wp_handle_upload_prefilter",
        "wp_handle_sideload_prefilter",
        "wp_handle_upload",
        "rest_authentication_errors",
        "rest_endpoints",
        "rest_pre_dispatch",
        "rest_request_before_callbacks",
        "rest_dispatch_request",
        "rest_preprocess_comment",
        "post_password_required",
        "pre_update_option",
        "user_has_cap",
        "get_usernumposts",
        "rest_pre_insert_post",
        "rest_prepare_post",
        "rest_post_query",
        "pre_update_option_blogname",
        "sanitize_option_blogname",
        "customize_sanitize_blogname",
        "customize_validate_blogname",
    ] {
        assert!(deciding(hook), "{hook}");
    }
    for hook in [
        "authenticate",
        "wp_authenticate_user",
        "wp_login_failed",
        "login_errors",
        "map_meta_cap",
        "login_head",
        "wp_mail",
        "the_content",
        "rest_pre_insert_",
        "rest_prepare_",
        "rest__query",
        "pre_update_option_",
        "sanitize_option_",
        "customize_sanitize_",
        "customize_validate_",
    ] {
        assert!(!deciding(hook), "{hook}");
    }
}

/// The filters before an option's update answer for an option the
/// extension writes; of one it only reads the value stays, and of one it
/// does not read, a secret among them, it is told nothing. After a failed
/// start, they are unrun only for an option it would be told of.
#[test]
fn a_filter_before_an_update_changes_only_options_it_writes() {
    let (dir, folder, _) = installed();
    let filters = "filters = [\"pre_update_option\", \"pre_update_option_ext_title\", ";
    let sensitive =
        "sensitive = [\"pre_update_option_blogname\", \"pre_update_option_admin_email\", ";
    let manifest = String::from_utf8_lossy(MANIFEST)
        .replacen("filters = [", filters, 1)
        .replacen("sensitive = [", sensitive, 1);
    std::fs::write(folder.join(manifest::FILE), manifest).unwrap();
    let runtime = Runtime::new(dir.path(), &dir.path().join("themes"));
    approve(&runtime);
    let site = TestSite::new();
    let hooks = concat!(
        "on:answers:pre_update_option,pre_update_option_ext_title,",
        "pre_update_option_blogname,pre_update_option_admin_email"
    );
    site.set_option("ext_hooks", hooks);
    let active = files(&[FILE]);
    let on: Arc<dyn Site> = site.clone();
    let (request, reports) = runtime.request(&active, None, on.clone());
    assert!(reports.is_empty(), "{reports:?}");
    let request = request.unwrap();
    let (answered, new) = (text("answered by the extension"), text("new"));
    for (option, changed) in [
        ("ext_title", true),
        ("blogname", false),
        ("admin_email", false),
        ("auth_key", false),
    ] {
        let expected = if changed { &answered } else { &new };
        let rest = [text(option), text("old")];
        let generic = request.filter("pre_update_option", new.clone(), &rest);
        assert_eq!(&generic, expected, "{option}");
        let named = format!("pre_update_option_{option}");
        let named = request.filter(&named, new.clone(), &[text("old"), text(option)]);
        assert_eq!(&named, expected, "{option}");
        assert_eq!(request.unrun("pre_update_option"), 0);
    }

    site.set_option("ext_hooks", "start:trap");
    let (failed, _) = runtime.request(&active, None, on);
    let failed = failed.unwrap();
    assert_eq!(failed.index("hyscribe-test"), None);
    let unrun = |hook: &str, rest: &[Value]| {
        let before = failed.unrun(hook);
        assert_eq!(failed.filter(hook, text("new"), rest), text("new"));
        failed.unrun(hook) - before
    };
    let generic = |option: &str| unrun("pre_update_option", &[text(option), text("old")]);
    assert_eq!(generic("blogname"), 1);
    assert_eq!(generic("admin_email"), 0);
    let named = |option: &str| {
        let hook = format!("pre_update_option_{option}");
        unrun(&hook, &[text("old"), text(option)])
    };
    assert_eq!(named("blogname"), 1);
    assert_eq!(named("admin_email"), 0);
    // A value that does not name an option is refused as before.
    assert_eq!(unrun("pre_update_option", &[]), 1);
}

/// Before a plugin has ever started well, a trap, timeout or memory fault in
/// `init` refuses the deciding sensitive hooks its manifest was granted,
/// lasts across requests, keeps sign in open and records visitor faults for
/// the Plugins screen without disabling it.
#[test]
#[cfg_attr(
    all(target_os = "macos", target_arch = "x86_64"),
    ignore = "Rosetta's thread clock reads too low for a timeout (ADR 0022)"
)]
fn a_failed_start_before_good_start_uses_granted_sensitive_hooks() {
    use hyscribe_model::hooks::Dispatch;

    let (_dir, folder, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    site.now.store(1_000, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap");
    let active = files(&[FILE]);
    let on: Arc<dyn Site> = site.clone();

    let (first, reports) = runtime.request(&active, None, on.clone());
    let first = first.unwrap();
    assert_eq!(first.index("hyscribe-test"), None);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(matches!(reports[0].fault, Fault::Trap(_)));
    // Deciding sensitive hooks granted by the manifest count as unrun.
    for hook in [
        "rest_pre_dispatch",
        "rest_pre_insert_post",
        "preprocess_comment",
        "pre_comment_on_post",
        "lostpassword_errors",
        "wp_handle_upload",
        "post_password_required",
        "user_has_cap",
    ] {
        assert!(first.attached(hook), "{hook}");
    }
    // Sign in and non-deciding sensitive hooks stay untouched.
    for hook in [
        "authenticate",
        "wp_authenticate_user",
        "wp_login_failed",
        "login_errors",
        "map_meta_cap",
        "login_head",
        "wp_mail",
        "comments_open",
    ] {
        assert!(!first.attached(hook), "{hook}");
    }
    assert!(Dispatch::decides_caps(&first, &["ext_cap".into()]));
    assert!(!Dispatch::decides_caps(&first, &["manage_options".into()]));
    assert_eq!(
        faults::visitors(&folder).map(|v| v.text()).as_deref(),
        Some("visitors 1 1000 trap init\n")
    );

    // Lasts across requests without re-running `init` or re-logging.
    let (second, reports) = runtime.request(&active, None, on.clone());
    let second = second.unwrap();
    assert!(reports.is_empty(), "{reports:?}");
    assert_eq!(set_of(&first), set_of(&second));
    assert!(second.attached("rest_pre_dispatch"));

    // Timeout within 60 seconds is quiet for visitors; memory fault after 60s
    // writes and logs again, and visitors never disable the plugin.
    site.now.store(1_030, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:spin");
    let (spun, reports) = runtime.request(&active, None, on.clone());
    assert!(spun.unwrap().attached("post_password_required"));
    assert!(reports.is_empty(), "{reports:?}");
    assert_eq!(
        faults::visitors(&folder).map(|v| v.text()).as_deref(),
        Some("visitors 1 1000 trap init\n")
    );

    site.now.store(1_060, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:grow");
    let (grown, reports) = runtime.request(&active, None, on.clone());
    assert!(grown.unwrap().attached("post_password_required"));
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].fault, Fault::Memory);
    assert_eq!(
        faults::visitors(&folder).map(|v| v.text()).as_deref(),
        Some("visitors 3 1060 memory init\n")
    );

    // An unwritable visitor fault record is reported beside the fault.
    let taken = folder.join(faults::VISITORS);
    std::fs::remove_file(&taken).unwrap();
    std::fs::create_dir_all(taken.join("x")).unwrap();
    site.now.store(1_120, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap:comments_open");
    let (unrecorded, reports) = runtime.request(&active, None, on.clone());
    let unrecorded = unrecorded.unwrap();
    assert!(unrecorded.attached("post_password_required"));
    assert!(!unrecorded.attached("comments_open"));
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(matches!(reports[0].fault, Fault::Unrecorded(_)));
    assert!(matches!(reports[1].fault, Fault::Trap(_)));

    // Once the option is fixed, `init` runs again from the compiled package.
    site.set_option("ext_hooks", "start:only:comments_open");
    let (recovered, reports) = runtime.request(&active, None, on);
    assert!(reports.is_empty(), "{reports:?}");
    let recovered = recovered.unwrap();
    assert_eq!(recovered.index("hyscribe-test"), Some(0));
    assert!(recovered.attached("comments_open"));
    assert!(!recovered.attached("rest_pre_dispatch"));
}

/// After a plugin has started well, a failed start remembers only the
/// deciding hooks it attached (never those of a failed run, never shrunk by
/// a visitor's reload, and omitting `rest_prepare_user` without profiles).
#[test]
#[cfg_attr(
    all(target_os = "macos", target_arch = "x86_64"),
    ignore = "Rosetta's thread clock reads too low for a timeout (ADR 0022)"
)]
fn a_failed_start_remembers_attached_hooks_and_never_shrinks_for_visitors() {
    let (_dir, folder, runtime) = installed();
    let manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
    let manifest = manifest.replacen("filters = [", "filters = [\"rest_prepare_user\", ", 1);
    std::fs::write(folder.join(manifest::FILE), manifest).unwrap();
    // Withhold `[users] profiles` so `rest_prepare_user` is skipped.
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let refuse = BTreeSet::from(["users.profiles".to_string()]);
    let approve_rest = &items::of(&found.manifest) - &refuse;
    let asked = decisions::Asked {
        approve: &approve_rest,
        refuse: &refuse,
        seen: None,
        user: 1,
        at: 1,
    };
    decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();

    let site = TestSite::new();
    site.set_option("ext_visits", "1");
    site.now.store(2_000, std::sync::atomic::Ordering::Relaxed);
    let active = files(&[FILE]);
    let on: Arc<dyn Site> = site.clone();

    site.set_option(
        "ext_hooks",
        "start:only:comments_open,post_password_required,rest_prepare_user,the_content",
    );
    let good = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!(good.index("hyscribe-test"), Some(0));

    // A later good start adds its deciding hooks and a visitor's reload with
    // fewer hooks cannot shrink what is remembered; a failed run's hooks are
    // never taken.
    site.set_option("ext_hooks", "start:only:comments_open,pings_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    site.set_option("ext_hooks", "start:only:");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    site.set_option("ext_hooks", "start:trap:pre_comment_on_post");
    let failed = runtime.request(&active, None, on.clone()).0.unwrap();
    assert_eq!(failed.index("hyscribe-test"), None);
    assert!(failed.attached("comments_open"));
    assert!(failed.attached("pings_open"));
    assert!(failed.attached("post_password_required"));
    assert!(!failed.attached("rest_pre_dispatch"));
    assert!(!failed.attached("pre_comment_on_post"));
    assert!(!failed.attached("rest_prepare_user"));
    assert!(!failed.attached("the_content"));

    // With `[users] profiles` approved (even without `logins`),
    // `rest_prepare_user` is remembered.
    let refuse = BTreeSet::from(["users.logins".to_string()]);
    let approve_rest = &items::of(&found.manifest) - &refuse;
    let asked = decisions::Asked {
        approve: &approve_rest,
        refuse: &refuse,
        seen: None,
        user: 1,
        at: 2,
    };
    decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
    site.set_option("ext_hooks", "start:only:rest_prepare_user");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    site.now.store(2_050, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap");
    let with_profiles = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(with_profiles.attached("rest_prepare_user"));

    // Starting well with no deciding hooks on a fresh version leaves nothing
    // to refuse if a later start fails.
    approve(&runtime);
    site.set_option("ext_hooks", "start:only:the_content");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    site.now.store(2_100, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap");
    assert!(runtime.request(&active, None, on.clone()).0.is_none());
    assert!(runtime.request(&active, None, on.clone()).0.is_none());

    // Visitor faults from callbacks carry over when `init` reloads after an
    // option change, keeping the quiet window and the count.
    faults::clear(&folder).unwrap();
    approve(&runtime);
    site.now.store(2_200, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "on");
    let running = runtime.request(&active, None, on.clone()).0.unwrap();
    running.filter("ext_trap", text("x"), &[]);
    assert_eq!(
        faults::visitors(&folder).map(|v| v.text()).as_deref(),
        Some("visitors 1 2200 trap ext_trap\n")
    );
    site.now.store(2_230, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap");
    let (_, reports) = runtime.request(&active, None, on.clone());
    assert!(reports.is_empty(), "{reports:?}");
    site.now.store(2_260, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:spin");
    let (_, reports) = runtime.request(&active, None, on);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(
        faults::visitors(&folder).map(|v| v.text()).as_deref(),
        Some("visitors 3 2260 timeout init\n")
    );
}

/// Remembered hooks start anew on permission change, update and activation;
/// an inactive plugin or one disabled by three manager faults is not asked.
#[test]
#[cfg_attr(
    all(target_os = "macos", target_arch = "x86_64"),
    ignore = "Rosetta's thread clock reads too low for a timeout (ADR 0022)"
)]
fn remembered_hooks_start_anew_and_turned_off_plugins_are_not_asked() {
    let (dir, folder, runtime) = installed();
    approve(&runtime);
    let site = TestSite::new();
    let active = files(&[FILE]);
    let on: Arc<dyn Site> = site.clone();

    // Start well with `comments_open` remembered.
    site.set_option("ext_hooks", "start:only:comments_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );

    // Permissions change: refuses `rest_pre_dispatch`, starts anew so a
    // failed start before a good start uses the new granted sensitive hooks.
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    let refuse = BTreeSet::from(["hooks.sensitive:rest_pre_dispatch".to_string()]);
    let approve_rest = &items::of(&found.manifest) - &refuse;
    let asked = decisions::Asked {
        approve: &approve_rest,
        refuse: &refuse,
        seen: None,
        user: 1,
        at: 1,
    };
    decisions::decide(runtime.plugins(), "hyscribe-test", asked).unwrap();
    site.set_option("ext_hooks", "start:err");
    let (after_perms, reports) = runtime.request(&active, None, on.clone());
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(matches!(reports[0].fault, Fault::Refused(_)));
    let after_perms = after_perms.unwrap();
    assert!(!after_perms.attached("comments_open"));
    assert!(!after_perms.attached("rest_pre_dispatch"));
    assert!(after_perms.attached("post_password_required"));
    // A second request while the error stands keeps refusing, and a direct
    // failed-to-failed permission change replaces the cached set.
    let (still_err, reports) = runtime.request(&active, None, on.clone());
    assert!(reports.is_empty(), "{reports:?}");
    assert!(still_err.unwrap().attached("post_password_required"));
    approve(&runtime);
    let after_reapprove = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(after_reapprove.attached("rest_pre_dispatch"));

    // Update (new manifest version): starts anew.
    site.set_option("ext_hooks", "start:only:comments_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    let manifest = std::fs::read_to_string(folder.join(manifest::FILE)).unwrap();
    let updated = manifest.replace("version = \"0.1.0\"", "version = \"0.10.0\"");
    std::fs::write(folder.join(manifest::FILE), updated).unwrap();
    site.set_option("ext_hooks", "start:err");
    let after_update = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(!after_update.attached("comments_open"));
    assert!(after_update.attached("post_password_required"));

    // Activation starts anew too: both the remembered set and the cached
    // load clear so the next request re-remembers what it attaches.
    site.set_option("ext_hooks", "start:only:comments_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    let found = installed::find(runtime.plugins(), FILE).unwrap();
    assert!(runtime.activating(&[], &found, on.clone()).is_ok());
    site.set_option("ext_hooks", "start:err");
    let after_activate = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(!after_activate.attached("comments_open"));
    assert!(after_activate.attached("post_password_required"));
    site.set_option("ext_hooks", "start:only:comments_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    assert!(runtime.activating(&[], &found, on.clone()).is_ok());
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    site.set_option("ext_hooks", "start:err");
    let re_remembered = runtime.request(&active, None, on.clone()).0.unwrap();
    assert!(re_remembered.attached("comments_open"));
    assert!(!re_remembered.attached("post_password_required"));

    // Activating another plugin carries an active plugin's failed start.
    let other_dir = dir.path().join("other");
    std::fs::create_dir(&other_dir).unwrap();
    let other_manifest = String::from_utf8(MANIFEST.to_vec()).unwrap();
    let other_manifest = other_manifest
        .replace("id = \"hyscribe-test\"", "id = \"other\"")
        .replace("replaces = \"hyscribe-test/", "replaces = \"other/")
        .replace("\"ext_catalog\", ", "");
    std::fs::write(other_dir.join(manifest::FILE), other_manifest).unwrap();
    std::fs::write(other_dir.join(COMPONENT), component()).unwrap();
    let other = installed::find(runtime.plugins(), "other/hyscribe-test.php").unwrap();
    crate::decisions::tests::approve_every(&other);
    let activating = runtime.activating(&active, &other, on.clone()).unwrap();
    assert!(activating.attached("comments_open"));

    // Turned off (not in `active_plugins`): not asked.
    assert!(runtime.request(&[], None, on.clone()).0.is_none());

    // Three faults in manager requests disable the plugin: the third request
    // still refuses, and the next request is not asked.
    approve(&runtime);
    site.now.store(3_000, std::sync::atomic::Ordering::Relaxed);
    site.set_option("ext_hooks", "start:trap");
    let (first, reports) = runtime.request(&active, None, on.clone());
    assert!(first.is_some());
    assert_eq!(reports.len(), 1, "{reports:?}");
    site.set_option("ext_hooks", "start:spin");
    assert!(runtime.request(&active, None, on.clone()).0.is_some());
    site.set_option("ext_hooks", "start:grow");
    let (third, reports) = runtime.request(&active, None, on.clone());
    assert!(third.unwrap().attached("post_password_required"));
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert_eq!(reports[0].fault, Fault::Memory);
    assert!(faults::read(&folder).unwrap().disabled().is_some());
    assert!(runtime.request(&active, None, on.clone()).0.is_none());

    // Unwritable `faults.txt` on a manager's failed `init` reports Unrecorded.
    faults::clear(&folder).unwrap();
    approve(&runtime);
    let taken = folder.join(faults::FILE);
    site.set_option("ext_hooks", "start:only:comments_open");
    assert_eq!(
        runtime
            .request(&active, None, on.clone())
            .0
            .unwrap()
            .index("hyscribe-test"),
        Some(0)
    );
    std::fs::create_dir_all(taken.join("x")).unwrap();
    site.set_option("ext_hooks", "start:trap");
    let (_, reports) = runtime.request(&active, None, on);
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(matches!(reports[0].fault, Fault::Unrecorded(_)));
    assert!(matches!(reports[1].fault, Fault::Trap(_)));
}
