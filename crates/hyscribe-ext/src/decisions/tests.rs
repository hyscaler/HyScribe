// SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::PathBuf;

use super::*;

const MANIFEST: &str = include_str!("../../guest/hyscribe.ext.toml");
/// The plugin file the test extension stands in for.
const PLUGIN_FILE: &str = "hyscribe-test/hyscribe-test.php";
const SHA: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

/// A plugins folder with the test extension's manifest, `text`, installed
/// as `hyscribe-test`.
fn plugin(text: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("hyscribe-test");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(manifest::FILE), text).unwrap();
    (dir, folder)
}

/// Every item `found` asks for approved, as `hyscribe plugin grants
/// --approve-all` approves them.
pub(crate) fn approve_every(found: &Installed) {
    let every = items::of(&found.manifest);
    let asked = Asked {
        approve: &every,
        refuse: &BTreeSet::new(),
        seen: None,
        user: 0,
        at: now(),
    };
    let plugins = found.folder.parent().unwrap();
    decide(plugins, &found.manifest.id, asked).unwrap();
}

fn found(dir: &Path) -> Installed {
    installed::read(dir, "hyscribe-test", Kind::Plugin).unwrap()
}

/// What deciding `approve` and `refuse` asks, by user 1 at time 7.
fn asked<'a>(approve: &'a BTreeSet<String>, refuse: &'a BTreeSet<String>) -> Asked<'a> {
    Asked {
        approve,
        refuse,
        seen: None,
        user: 1,
        at: 7,
    }
}

fn decisions() -> Decisions {
    let decided = |decision, at, user| Decided { decision, at, user };
    Decisions {
        package: (
            "hyscribe-test".into(),
            "0.1.0".into(),
            SHA.into(),
            PLUGIN_FILE.into(),
        ),
        items: [
            ("capabilities.mail", decided(Decision::Approve, 1, 0)),
            ("http.hosts:api.test", decided(Decision::Refuse, 2, 1)),
            ("hooks", decided(Decision::Approve, 3, 2)),
        ]
        .map(|(item, decided)| (item.to_owned(), decided))
        .into(),
        pages: BTreeMap::new(),
        undecided: BTreeSet::new(),
    }
}

#[test]
fn the_file_reads_back_as_written() {
    let decisions = decisions();
    let text = decisions.text();
    assert_eq!(
        text,
        format!(
            "hyscribe-grants 1\npackage hyscribe-test 0.1.0 {SHA} {PLUGIN_FILE}\napprove capabilities.mail 1 0\napprove hooks 3 2\nrefuse http.hosts:api.test 2 1\n"
        )
    );
    assert_eq!(Decisions::parse(text.as_bytes()), Some(decisions.clone()));
    assert_eq!(decisions.approved(), set(&["capabilities.mail", "hooks"]));
    // A theme's names no plugin file.
    let mut theme = decisions;
    theme.package.3 = String::new();
    let text = theme.text();
    let package = format!("package hyscribe-test 0.1.0 {SHA}\n");
    assert!(text.contains(&package), "{text}");
    assert_eq!(Decisions::parse(text.as_bytes()), Some(theme));
}

/// Every departure from the format makes the whole file unreadable.
#[test]
fn anything_else_does_not_read() {
    let good = decisions().text();
    let head = format!("hyscribe-grants 1\npackage hyscribe-test 0.1.0 {SHA} {PLUGIN_FILE}\n");
    let mut bad = vec![
        String::new(),
        good.trim_end().to_owned(),
        good.replace("hyscribe-grants 1", "hyscribe-grants 2"),
        good.replace(
            &format!("package hyscribe-test 0.1.0 {SHA} {PLUGIN_FILE}\n"),
            "",
        ),
        good.replace("package hyscribe-test", "package Hyscribe-Test"),
        good.replace("0.1.0", "0.1.0/x"),
        good.replace(SHA, &SHA.to_uppercase()),
        good.replace(SHA, SHA.get(1..).unwrap()),
        good.replace(PLUGIN_FILE, "hyscribe-test"),
        good.replace(PLUGIN_FILE, &format!("{PLUGIN_FILE} x")),
        good.replace(SHA, &format!("{SHA} x")),
        good.replace("approve hooks", "allow hooks"),
        good.replace("approve hooks", "approve hookz"),
        good.replace("approve hooks", "approve http.hosts:"),
        good.replace("approve hooks", "approve nothing.here:x"),
        good.replace("approve hooks 3", "approve hooks x"),
        good.replace("approve hooks 3 2", "approve hooks 3"),
        good.replace("approve hooks 3 2", "approve hooks"),
        good.replace("approve hooks 3 2", "approve hooks 3 x"),
        good.replace(&format!("0.1.0 {SHA} {PLUGIN_FILE}"), ""),
        good.replace(&format!("{SHA} {PLUGIN_FILE}"), ""),
        good.replace("approve hooks 3 2", "approve hooks 3 2 1"),
        good.replace("approve hooks 3 2", "approve  hooks 3 2"),
        good.replace("approve hooks 3 2", "approve hooks 3 2\r"),
        format!("{good}refuse hooks 4 1\n"),
        format!("{good}\n"),
        format!("{head}{}\n", "x".repeat(MAX_BYTES as usize)),
    ];
    bad.push(String::from_utf8_lossy(&[0xff]).into_owned());
    for text in &bad {
        assert_eq!(Decisions::parse(text.as_bytes()), None, "{text:?}");
    }
    assert_eq!(Decisions::parse(&[b'h', 0xff, b'\n']), None);
    // The largest file that reads is read.
    let line = "approve http.hosts:";
    let mut big = head.clone();
    let mut n = 0;
    while big.len() < MAX_BYTES as usize - 400 {
        big.push_str(&format!("{line}h{n}.test 1 1\n"));
        n += 1;
    }
    assert!(Decisions::parse(big.as_bytes()).is_some());
}

/// A file of [`MAX_BYTES`] reads; one byte more does not, however good
/// its first [`MAX_BYTES`].
#[test]
fn the_largest_file_reads() {
    let (_dir, folder) = plugin(MANIFEST);
    let mut exact = format!("hyscribe-grants 1\npackage hyscribe-test 0.1.0 {SHA} {PLUGIN_FILE}\n");
    let max = usize::try_from(MAX_BYTES).unwrap();
    for n in 0.. {
        let line = format!("approve http.hosts:h{n}.test 1 1\n");
        let left = max - exact.len();
        if left > 2 * line.len() {
            exact.push_str(&line);
            continue;
        }
        // The last line takes what is left in its two numbers.
        let digits = left - line.len() + 2;
        let at = "1".repeat(digits / 2);
        let user = "1".repeat(digits - digits / 2);
        exact.push_str(&format!("approve http.hosts:h{n}.test {at} {user}\n"));
        break;
    }
    assert_eq!(exact.len(), max);
    fs::write(folder.join(FILE), &exact).unwrap();
    assert!(matches!(read(&folder), Ok(Some(_))));
    fs::write(folder.join(FILE), exact + "\n").unwrap();
    assert!(read(&folder).is_err());
}

#[test]
fn a_folder_without_the_file_has_no_decisions() {
    let (dir, folder) = plugin(MANIFEST);
    assert_eq!(read(&folder), Ok(None));
    let installed = found(dir.path());
    assert!(!installed.approved);
    assert_eq!(approved(&installed), Ok(None));
    assert_eq!(effective(&installed), Ok(None));
    let (states, unread) = states(&installed);
    assert_eq!(unread, None);
    assert!(states.values().all(|state| *state == State::Pending));
    assert_eq!(states.len(), items::of(&installed.manifest).len());
}

/// A file that does not read counts as every item refused: the plugin runs
/// with nothing, and a mandatory item stops it.
#[test]
fn a_file_that_does_not_read_refuses_everything() {
    let (dir, folder) = plugin(MANIFEST);
    fs::write(folder.join(FILE), "hyscribe-grants 1\n").unwrap();
    let installed = found(dir.path());
    let why = format!("{} does not read", folder.join(FILE).display());
    assert_eq!(read(&folder), Err(why.clone()));
    assert_eq!(approved(&installed), Err(why.clone()));
    let (grants, _) = effective(&installed).unwrap().unwrap();
    let nothing = Grants {
        plugin_file: grants.plugin_file.clone(),
        ..Grants::default()
    };
    assert_eq!(grants, nothing);
    let (states, unread) = states(&installed);
    assert_eq!(unread, Some(why));
    assert!(states.values().all(|state| *state == State::Refused));
    let requiring = MANIFEST.replacen("sdk = \"0.10\"", "sdk = \"0.10\"\nrequires = ['hooks']", 1);
    fs::write(folder.join(manifest::FILE), requiring).unwrap();
    let installed = found(dir.path());
    assert!(!installed.approved);
    assert_eq!(
        effective(&installed),
        Err("hooks is required: the extension does not run without it".into())
    );
}

/// A link is never followed: neither one in the file's place nor the
/// plugin's folder itself; nor is a pipe, which would block, read.
#[cfg(unix)]
#[test]
fn a_link_or_a_pipe_does_not_read() {
    let (dir, folder) = plugin(MANIFEST);
    let elsewhere = dir.path().join("elsewhere");
    fs::write(&elsewhere, decisions().text()).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.join(FILE)).unwrap();
    assert!(read(&folder).is_err());
    fs::remove_file(folder.join(FILE)).unwrap();
    // macOS has no `mknodat()` in rustix, so the command makes the pipe.
    let made = std::process::Command::new("mkfifo")
        .arg(folder.join(FILE))
        .status();
    assert!(made.unwrap().success());
    assert!(read(&folder).is_err());
    fs::remove_file(folder.join(FILE)).unwrap();
    fs::write(folder.join(FILE), decisions().text()).unwrap();
    assert!(read(&folder).unwrap().is_some());
    let linked = dir.path().join("linked");
    std::os::unix::fs::symlink(&folder, &linked).unwrap();
    assert!(read(&linked).is_err());
    // The folder a decision is written in is not followed either.
    let plugins = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(&folder, plugins.path().join("hyscribe-test")).unwrap();
    let none = BTreeSet::new();
    assert_eq!(
        decide(
            plugins.path(),
            "hyscribe-test",
            asked(&set(&["hooks"]), &none)
        ),
        Err("hyscribe-test is not an installed plugin".into())
    );
    assert_eq!(read(&folder).unwrap(), Some(decisions()));
}

/// A plugin approved whole by an earlier version, `approved.ext.toml`
/// beside it, keeps that copy's items, but those an update renewed.
#[test]
fn an_earlier_whole_approval_is_read_as_decisions() {
    let (dir, folder) = plugin(MANIFEST);
    let copy = MANIFEST.replace(
        "hosts = [\"api.test\", \"redirect.test\"]",
        "hosts = [\"api.test\"]",
    );
    fs::write(folder.join(APPROVED), &copy).unwrap();
    let installed = found(dir.path());
    assert!(installed.approved);
    let all = items::of(&installed.manifest);
    let mut expected = all.clone();
    expected.remove("http.hosts:redirect.test");
    assert_eq!(approved(&installed), Ok(Some(expected)));
    let (states, _) = states(&installed);
    assert_eq!(states["http.hosts:redirect.test"], State::Pending);
    assert_eq!(states["http.hosts:api.test"], State::Approved);
    // Limits other than the copy's, or an item it makes mandatory, wait.
    let limited = format!("{MANIFEST}\n[limits]\ncall_ms = 100\n");
    let limited = limited.replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['request.client']",
        1,
    );
    fs::write(folder.join(manifest::FILE), &limited).unwrap();
    let installed = found(dir.path());
    assert!(!installed.approved);
    let migrated = approved(&installed).unwrap().unwrap();
    assert!(!migrated.contains("limits") && !migrated.contains("request.client"));
    // The first decision writes them down and the copy goes.
    let none = BTreeSet::new();
    let approve = set(&["limits", "request.client"]);
    let written = decide(dir.path(), "hyscribe-test", asked(&approve, &none)).unwrap();
    assert!(!folder.join(APPROVED).exists());
    assert_eq!(read(&folder).unwrap(), Some(written.clone()));
    assert_eq!(written.items["hooks"].user, 0);
    assert_eq!(written.items["limits"].user, 1);
    assert!(found(dir.path()).approved);
    let refuse = set(&["http.hosts:api.test"]);
    decide(dir.path(), "hyscribe-test", asked(&none, &refuse)).unwrap();
    let (now, _) = super::states(&found(dir.path()));
    assert_eq!(now["http.hosts:api.test"], State::Refused);
    assert_eq!(now["hooks"], State::Approved);
    // A copy that does not read is no approval.
    fs::remove_file(folder.join(FILE)).unwrap();
    fs::write(folder.join(APPROVED), "[x]").unwrap();
    assert_eq!(approved(&found(dir.path())), Ok(None));
}

#[test]
fn a_decision_is_recorded_and_kept() {
    let (dir, folder) = plugin(MANIFEST);
    let plugins = dir.path();
    let none = BTreeSet::new();
    let approve = set(&["hooks", "capabilities.mail"]);
    let refuse = set(&["http.hosts:api.test"]);
    let sha = found(plugins).sha256;
    assert_eq!(sha, signature::sha256(MANIFEST.as_bytes()));
    let written = decide(plugins, "hyscribe-test", asked(&approve, &refuse)).unwrap();
    assert_eq!(
        written.package,
        (
            "hyscribe-test".into(),
            "0.1.0".into(),
            sha.clone(),
            PLUGIN_FILE.into()
        )
    );
    assert_eq!(written.approved(), approve);
    assert_eq!(
        written.items["http.hosts:api.test"],
        Decided {
            decision: Decision::Refuse,
            at: 7,
            user: 1
        }
    );
    // Items not named keep theirs; a decision changes one.
    let again = Asked {
        seen: Some(&sha),
        user: 2,
        at: 9,
        ..asked(&refuse, &none)
    };
    let written = decide(plugins, "hyscribe-test", again).unwrap();
    assert_eq!(
        written.approved(),
        set(&["hooks", "capabilities.mail", "http.hosts:api.test"])
    );
    assert_eq!(written.items["hooks"].at, 7);
    assert_eq!(written.items["http.hosts:api.test"].user, 2);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(folder.join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    // An item the manifest no longer has goes at the next write.
    let fewer = MANIFEST.replace("\nmail = true\n", "\n");
    fs::write(folder.join(manifest::FILE), &fewer).unwrap();
    let written = decide(plugins, "hyscribe-test", asked(&none, &none)).unwrap();
    assert!(!written.items.contains_key("capabilities.mail"));
    assert_eq!(written.package.2, signature::sha256(fewer.as_bytes()));
    // A file that does not read is decided anew.
    fs::write(folder.join(FILE), "x").unwrap();
    let written = decide(plugins, "hyscribe-test", asked(&refuse, &none)).unwrap();
    assert_eq!(written.items.len(), 1);
}

#[test]
fn a_decision_is_refused_and_changes_nothing() {
    let (dir, folder) = plugin(
        MANIFEST
            .replacen("sdk = \"0.10\"", "sdk = \"0.10\"\nrequires = ['hooks']", 1)
            .replacen("dynamic = true", "", 1)
            .as_str(),
    );
    let plugins = dir.path();
    let none = BTreeSet::new();
    let (other, nothing) = (set(&["http.hosts:other.test"]), set(&["nothing"]));
    let (mail, hooks) = (set(&["capabilities.mail"]), set(&["hooks"]));
    let cases = [
        (
            asked(&other, &none),
            "http.hosts:other.test is not a permission hyscribe-test asks for",
        ),
        (
            asked(&none, &nothing),
            "nothing is not a permission hyscribe-test asks for",
        ),
        (
            asked(&mail, &mail),
            "capabilities.mail cannot be both approved and refused",
        ),
        (
            asked(&none, &hooks),
            "hooks is required by hyscribe-test: it does not run without it, so it cannot be refused",
        ),
        (
            Asked {
                seen: Some(SHA),
                ..asked(&hooks, &none)
            },
            STALE,
        ),
    ];
    for (asked, why) in cases {
        assert_eq!(decide(plugins, "hyscribe-test", asked), Err(why.into()));
        assert!(!folder.join(FILE).exists());
    }
    assert_eq!(
        decide(plugins, "other", asked(&none, &none)),
        Err("other is not an installed plugin".into())
    );
    // A theme is never decided item by item.
    let theme = include_str!("../../guest/theme/hyscribe.ext.toml");
    let themes = tempfile::tempdir().unwrap();
    let folder = themes.path().join("hyscribe-theme");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(manifest::FILE), theme).unwrap();
    assert_eq!(
        decide(themes.path(), "hyscribe-theme", asked(&none, &none)),
        Err("hyscribe-theme is not an installed plugin".into())
    );
    // Nor is one whose lock cannot be taken, or whose file cannot be written.
    let gone = dir.path().join("gone");
    assert!(
        decide(&gone, "hyscribe-test", asked(&none, &none))
            .unwrap_err()
            .starts_with("cannot lock")
    );
    fs::create_dir(dir.path().join("hyscribe-test").join(FILE)).unwrap();
    assert!(
        decide(plugins, "hyscribe-test", asked(&set(&["hooks"]), &none))
            .unwrap_err()
            .starts_with("cannot write")
    );
}

/// A small generator of item subsets, the same every run.
fn subsets(all: &BTreeSet<String>, count: usize) -> Vec<BTreeSet<String>> {
    let items: Vec<&String> = all.iter().collect();
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut picked = Vec::new();
    for _ in 0..count {
        let mut subset = BTreeSet::new();
        for item in &items {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if seed.is_multiple_of(2) {
                subset.insert((*item).clone());
            }
        }
        picked.push(subset);
    }
    for item in &items {
        picked.push(BTreeSet::from([(*item).clone()]));
        let mut less = all.clone();
        less.remove(*item);
        picked.push(less);
    }
    picked
}

/// Whatever is decided, and whatever names `grants.txt` holds beyond the
/// manifest, a plugin runs with no more than its manifest asks for and its
/// approved items give: every item of its effective grants is an approved
/// item of its manifest.
#[test]
fn a_plugin_never_runs_with_more_than_manifest_and_approval_give() {
    let text = format!("{MANIFEST}personal = true\n").replacen("dynamic = true", "", 1);
    let (dir, folder) = plugin(&text);
    let manifest = found(dir.path()).manifest;
    let all = items::of(&manifest);
    let strangers = set(&[
        "http.hosts:evil.test",
        "capabilities.options:siteurl",
        "database.write:users",
    ]);
    for subset in subsets(&all, 200) {
        let mut decisions = decisions();
        decisions.items.clear();
        for item in subset.iter().chain(&strangers) {
            let approve = Decided {
                decision: Decision::Approve,
                at: 1,
                user: 1,
            };
            decisions.items.insert(item.clone(), approve);
        }
        fs::write(folder.join(FILE), decisions.text()).unwrap();
        let installed = found(dir.path());
        let Ok(Some((grants, limits))) = effective(&installed) else {
            panic!("{subset:?}");
        };
        assert_eq!(limits, manifest.limits);
        let ran = Manifest {
            grants,
            ..manifest.clone()
        };
        let given = items::of(&ran);
        assert!(given.is_subset(&subset), "{:?}", given.difference(&subset));
        assert!(given.is_subset(&all));
        // What is approved is given, but for what goes with another.
        let lost: BTreeSet<_> = subset.difference(&given).collect();
        let goes_with_another = |item: &&String| {
            *item == "database.read:users"
                || item.starts_with("roles.core_capabilities:")
                || item.starts_with("users.create:")
                || item.starts_with("users.customers:")
                || item.starts_with("users.delete_customers:")
                || item.starts_with("users.served:")
                || item.starts_with("request.script_cookies:")
                || item.starts_with("templates.pages:")
                || item.starts_with("rest.own_nonce:")
                || item.starts_with("capabilities.change_posts:")
                || item.starts_with("taxonomies.assign:")
        };
        assert!(lost.iter().all(goes_with_another), "{lost:?}");
    }
}

#[test]
fn an_update_renews_changed_limits_and_newly_required_items() {
    let old = Manifest::parse(MANIFEST.as_bytes()).unwrap();
    assert_eq!(renewed(Some(&old), &old), BTreeSet::new());
    let text = MANIFEST.replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = ['hooks', 'request.client']",
        1,
    );
    let requiring = Manifest::parse(text.as_bytes()).unwrap();
    assert_eq!(
        renewed(Some(&old), &requiring),
        set(&["hooks", "request.client"])
    );
    // Fewer required items renew nothing.
    assert_eq!(renewed(Some(&requiring), &old), BTreeSet::new());
    let limited =
        Manifest::parse(format!("{MANIFEST}\n[limits]\ncall_ms = 100\n").as_bytes()).unwrap();
    assert_eq!(renewed(Some(&old), &limited), set(&["limits"]));
    assert_eq!(
        renewed(None, &requiring),
        set(&[
            "hooks",
            "limits",
            "request.client",
            "rest.own_nonce:ext/store"
        ])
    );
    // Its nonce's action is part of what was approved.
    let action = "nonce_action = \"ext_store\"";
    assert!(MANIFEST.contains(action));
    let other = MANIFEST.replace(action, "nonce_action = \"ext_other\"");
    let other = Manifest::parse(other.as_bytes()).unwrap();
    assert_eq!(
        renewed(Some(&old), &other),
        set(&["rest.own_nonce:ext/store"])
    );
}

#[test]
fn a_swap_carries_what_an_update_keeps() {
    let (dir, staging) = plugin(MANIFEST);
    let old = format!("{MANIFEST}\n[limits]\ncall_ms = 200\n");
    let old = Manifest::parse(old.as_bytes()).unwrap();
    // Nothing to carry, or a file that does not read, is left as it is.
    assert!(carry(&staging, None, &old).is_ok());
    fs::write(staging.join(FILE), "x").unwrap();
    assert!(carry(&staging, None, &old).is_ok());
    assert_eq!(fs::read(staging.join(FILE)).unwrap(), b"x");
    let mut decisions = decisions();
    let approve = Decided {
        decision: Decision::Approve,
        at: 1,
        user: 1,
    };
    decisions.items.insert("limits".into(), approve);
    fs::write(staging.join(FILE), decisions.text()).unwrap();
    // The same limits and requirements keep every decision.
    assert!(carry(&staging, Some(&old), &old).is_ok());
    assert_eq!(read(&staging).unwrap(), Some(decisions.clone()));
    // Nothing dropped, nothing copied: the files are not written again.
    fs::write(staging.join(APPROVED), MANIFEST).unwrap();
    assert!(carry(&staging, Some(&old), &old).is_ok());
    assert!(staging.join(APPROVED).exists());
    fs::remove_file(staging.join(APPROVED)).unwrap();
    let text = format!("{MANIFEST}\n[limits]\ncall_ms = 100\n");
    let text = text.replacen("sdk = \"0.10\"", "sdk = \"0.10\"\nrequires = ['hooks']", 1);
    let new = Manifest::parse(text.as_bytes()).unwrap();
    assert!(carry(&staging, Some(&old), &new).is_ok());
    let carried = read(&staging).unwrap().unwrap();
    assert_eq!(
        carried.items.keys().collect::<Vec<_>>(),
        ["capabilities.mail", "http.hosts:api.test"]
    );
    // What it would keep is what the installed one approved, less those.
    fs::write(staging.join(FILE), decisions.text()).unwrap();
    let installed = found(dir.path());
    assert_eq!(kept_through(&installed, &new), set(&["capabilities.mail"]));
    assert_eq!(
        kept_through(&installed, &installed.manifest.clone()),
        set(&["capabilities.mail", "hooks"])
    );
    // A file it cannot write over fails the swap.
    let readonly = staging.join(format!("{FILE}.new"));
    fs::create_dir(&readonly).unwrap();
    fs::create_dir(readonly.join("in")).unwrap();
    assert!(carry(&staging, Some(&old), &new).is_err());
}

/// An item one update drops and a later one asks for again waits for
/// approval, a host the owner named under `[http] dynamic` too.
#[test]
fn an_item_dropped_and_asked_for_again_is_pending() {
    let hosts = "hosts = [\"api.test\", \"redirect.test\"]";
    let one = "hosts = [\"redirect.test\"]";
    assert!(MANIFEST.contains(hosts) && MANIFEST.contains("dynamic = true"));
    let full = Manifest::parse(MANIFEST.as_bytes()).unwrap();
    let naming = MANIFEST.replace(hosts, one);
    let fewer = naming.replace("dynamic = true", "dynamic = false");
    let naming = Manifest::parse(naming.as_bytes()).unwrap();
    let fewer = Manifest::parse(fewer.as_bytes()).unwrap();
    let (dir, folder) = plugin(MANIFEST);
    let named = "http.hosts:named.test";
    let approve = set(&["http.hosts:api.test", "http.hosts:redirect.test", named]);
    let none = BTreeSet::new();
    decide(dir.path(), "hyscribe-test", asked(&approve, &none)).unwrap();
    assert_eq!(approved(&found(dir.path())), Ok(Some(approve)));
    // The host the owner named stays while the manifest lets them name one.
    carry(&folder, Some(&full), &naming).unwrap();
    let kept = set(&["http.hosts:redirect.test", named]);
    assert_eq!(approved(&found(dir.path())), Ok(Some(kept)));
    carry(&folder, Some(&naming), &fewer).unwrap();
    carry(&folder, Some(&fewer), &full).unwrap();
    let kept = set(&["http.hosts:redirect.test"]);
    assert_eq!(approved(&found(dir.path())), Ok(Some(kept)));
    let (states, _) = states(&found(dir.path()));
    assert_eq!(states["http.hosts:api.test"], State::Pending);
}

/// The same for a plugin an earlier version approved whole: the first
/// update writes its copy down as decisions, under the file the copy names.
#[test]
fn a_whole_approval_loses_what_an_update_drops() {
    let hosts = "hosts = [\"api.test\", \"redirect.test\"]";
    let full = Manifest::parse(MANIFEST.as_bytes()).unwrap();
    let fewer = MANIFEST.replace(hosts, "hosts = [\"redirect.test\"]");
    let fewer = fewer.replace("dynamic = true", "dynamic = false");
    let fewer = Manifest::parse(fewer.as_bytes()).unwrap();
    let (dir, folder) = plugin(MANIFEST);
    fs::write(folder.join(APPROVED), MANIFEST).unwrap();
    let mut left = items::of(&full);
    left.retain(|item| items::allows(&fewer, item));
    carry(&folder, Some(&full), &fewer).unwrap();
    assert!(!folder.join(APPROVED).exists());
    let written = read(&folder).unwrap().unwrap();
    assert_eq!(written.approved(), left);
    assert_eq!(written.package.3, PLUGIN_FILE);
    assert_eq!(written.pages[PAGE_ITEM], 0);
    carry(&folder, Some(&fewer), &full).unwrap();
    assert_eq!(approved(&found(dir.path())), Ok(Some(left)));
    // A copy that does not read is no approval, and stays.
    fs::remove_file(folder.join(FILE)).unwrap();
    fs::write(folder.join(APPROVED), "[x]").unwrap();
    carry(&folder, Some(&full), &fewer).unwrap();
    assert!(folder.join(APPROVED).exists() && !folder.join(FILE).exists());
}

#[test]
fn now_is_after_the_files_were_first_written() {
    assert!(now() > 1_765_000_000);
}

const PAGE_ITEM: &str = "templates.pages:ext_shop_page";

/// The decisions with the page item approved for page 12.
fn paged() -> Decisions {
    let mut decisions = decisions();
    let approve = Decided {
        decision: Decision::Approve,
        at: 4,
        user: 1,
    };
    decisions.items.insert(PAGE_ITEM.into(), approve);
    decisions.pages.insert(PAGE_ITEM.into(), 12);
    decisions
}

/// The page an approval is for is kept beside it, and a file whose page
/// records do not match its decisions does not read.
#[test]
fn the_page_of_an_approval_is_kept_beside_it() {
    let decisions = paged();
    let text = decisions.text();
    assert!(text.ends_with(&format!("approve {PAGE_ITEM} 4 1\npage {PAGE_ITEM} 12\n")));
    assert_eq!(Decisions::parse(text.as_bytes()), Some(decisions));
    let approve = format!("approve {PAGE_ITEM} 4 1\n");
    let page = format!("page {PAGE_ITEM} 12\n");
    let bad = [
        // A page of an item that is refused, or not decided, or not a page item.
        text.replace(&approve, &format!("refuse {PAGE_ITEM} 4 1\n")),
        text.replace(&approve, ""),
        text.replace(&page, "page hooks 12\n"),
        text.replace(&page, "page capabilities.mail 12\n"),
        text.replace(&page, "page templates.pages: 12\n"),
        // Two for one item, or a number that is not one.
        format!("{text}{page}"),
        text.replace("12\n", "x\n"),
        text.replace("12\n", "-1\n"),
        text.replace("12\n", "\n"),
        text.replace("12\n", "12 1\n"),
        text.replace("page templates", "pages templates"),
    ];
    for text in &bad {
        assert_eq!(Decisions::parse(text.as_bytes()), None, "{text:?}");
    }
    // An approval with no page record is for no page.
    let bare = text.replace(&page, "");
    assert_eq!(Decisions::parse(bare.as_bytes()).unwrap().pages.len(), 0);
}

/// An option holds a page only as its ID written in decimal.
#[test]
fn an_option_holds_a_page_as_its_id_alone() {
    for (held, page) in [
        (Some("12"), 12),
        (Some("1"), 1),
        (Some("18446744073709551615"), u64::MAX),
        (Some("0"), 0),
        (Some("012"), 0),
        (Some(" 12"), 0),
        (Some("12 "), 0),
        (Some("+12"), 0),
        (Some("-12"), 0),
        (Some("12.0"), 0),
        (Some("1e1"), 0),
        (Some("12abc"), 0),
        (Some("18446744073709551616"), 0),
        (Some(""), 0),
        (None, 0),
    ] {
        assert_eq!(page_of(held.map(str::as_bytes)), page, "{held:?}");
    }
    assert_eq!(page_of(Some(&[0xff])), 0);
}

/// Approving a page binds the page given, a later decision on other items
/// keeps it, approving again with none unbinds it to no page, and refusing
/// drops it. What the extension runs with holds the page bound.
#[test]
fn approving_a_page_binds_it_until_it_is_decided_again() {
    let (dir, folder) = plugin(MANIFEST);
    let plugins = dir.path();
    let none = BTreeSet::new();
    let page = set(&[PAGE_ITEM, "capabilities.options:ext_shop_page"]);
    let bind = |page| BTreeMap::from([(PAGE_ITEM.to_string(), page)]);
    let written = decide_pages(
        (plugins, Kind::Plugin),
        "hyscribe-test",
        asked(&page, &none),
        &bind(12),
    )
    .unwrap();
    assert_eq!(written.pages, bind(12));
    assert_eq!(read(&folder).unwrap(), Some(written));
    assert_eq!(
        bound(&found(dir.path())),
        BTreeMap::from([("ext_shop_page".to_string(), 12)])
    );
    // Other decisions keep it, whatever page they are given for it.
    let hooks = set(&["hooks"]);
    let written = decide_pages(
        (plugins, Kind::Plugin),
        "hyscribe-test",
        asked(&hooks, &none),
        &bind(99),
    )
    .unwrap();
    assert_eq!(written.pages, bind(12));
    // Approving it again binds the page now given, or none.
    let written = decide_pages(
        (plugins, Kind::Plugin),
        "hyscribe-test",
        asked(&page, &none),
        &bind(13),
    )
    .unwrap();
    assert_eq!(written.pages, bind(13));
    let written = decide(plugins, "hyscribe-test", asked(&page, &none)).unwrap();
    assert_eq!(written.pages, bind(0));
    // What runs holds the page bound, and the option that goes with it.
    let installed = found(dir.path());
    decide_pages(
        (plugins, Kind::Plugin),
        "hyscribe-test",
        asked(&page, &none),
        &bind(12),
    )
    .unwrap();
    let (grants, _) = effective(&installed).unwrap().unwrap();
    assert_eq!(
        grants.page_ids,
        BTreeMap::from([("ext_shop_page".to_string(), 12)])
    );
    assert!(grants.template_pages.contains("ext_shop_page"));
    assert!(grants.options.contains("ext_shop_page"));
    // Refusing it drops the page; an item not approved has none.
    let refuse = set(&[PAGE_ITEM]);
    let written = decide(plugins, "hyscribe-test", asked(&none, &refuse)).unwrap();
    assert_eq!(written.pages, BTreeMap::new());
    assert_eq!(bound(&found(dir.path())), BTreeMap::new());
    // Decisions that do not read bind no page.
    fs::write(folder.join(FILE), "x").unwrap();
    assert_eq!(bound(&found(dir.path())), BTreeMap::new());
    // An earlier whole approval approves a page for none.
    fs::remove_file(folder.join(FILE)).unwrap();
    installed::approve(&found(dir.path())).unwrap();
    assert_eq!(bound(&found(dir.path())), BTreeMap::new());
    let written = decide(plugins, "hyscribe-test", asked(&none, &none)).unwrap();
    assert_eq!(written.pages, bind(0));
}

/// An update that makes a page item mandatory renews it, and the page it
/// was approved for goes with the decision.
#[test]
fn a_renewed_page_item_loses_its_page() {
    let (_dir, staging) = plugin(MANIFEST);
    let old = Manifest::parse(MANIFEST.as_bytes()).unwrap();
    fs::write(staging.join(FILE), paged().text()).unwrap();
    let text = MANIFEST.replacen(
        "sdk = \"0.10\"",
        &format!("sdk = \"0.10\"\nrequires = ['{PAGE_ITEM}']"),
        1,
    );
    let new = Manifest::parse(text.as_bytes()).unwrap();
    assert!(carry(&staging, Some(&old), &new).is_ok());
    let carried = read(&staging).unwrap().unwrap();
    assert!(!carried.items.contains_key(PAGE_ITEM));
    assert!(carried.pages.is_empty());
    // An update that renews nothing keeps the page.
    fs::write(staging.join(FILE), paged().text()).unwrap();
    assert!(carry(&staging, Some(&old), &old).is_ok());
    assert_eq!(read(&staging).unwrap(), Some(paged()));
}

/// A host the owner names, which the manifest does not list, is recorded
/// beside the manifest's items, granted while its flag is approved, listed
/// by [`named_hosts`] and dropped with the flag's table in the manifest.
#[test]
fn hosts_the_owner_names_are_recorded_and_granted() {
    let (dir, folder) = plugin(MANIFEST);
    let installed = found(dir.path());
    let plugins = dir.path();
    assert!(named_hosts(&installed).is_empty());
    let named = "http.hosts:hooks.example";
    let approve = set(&[named, "http.dynamic-hosts", "hooks"]);
    decide(plugins, "hyscribe-test", asked(&approve, &BTreeSet::new())).unwrap();
    let hosts = named_hosts(&installed);
    assert_eq!(hosts.keys().collect::<Vec<_>>(), [named]);
    assert_eq!(hosts[named].decision, Decision::Approve);
    assert_eq!((hosts[named].at, hosts[named].user), (7, 1));
    assert!(approved(&installed).unwrap().unwrap().contains(named));
    let (grants, _) = effective(&installed).unwrap().unwrap();
    assert!(grants.host("hooks.example") && grants.host("HOOKS.example"));
    // An item that is neither the manifest's nor a host is refused.
    let wrong = set(&["http.hosts:Hooks Example"]);
    let why = decide(plugins, "hyscribe-test", asked(&wrong, &BTreeSet::new()));
    assert_eq!(
        why.unwrap_err(),
        "http.hosts:Hooks Example is not a permission hyscribe-test asks for"
    );
    // Refused, it is kept and no longer granted.
    decide(
        plugins,
        "hyscribe-test",
        asked(&BTreeSet::new(), &set(&[named])),
    )
    .unwrap();
    assert_eq!(named_hosts(&installed)[named].decision, Decision::Refuse);
    let (grants, _) = effective(&installed).unwrap().unwrap();
    assert!(!grants.host("hooks.example"));
    // A manifest that no longer asks to have hosts named drops them.
    fs::write(
        folder.join(manifest::FILE),
        MANIFEST.replace("\ndynamic = true\n", "\n"),
    )
    .unwrap();
    let plain = found(dir.path());
    assert!(named_hosts(&plain).is_empty());
    decide(
        plugins,
        "hyscribe-test",
        asked(&set(&["hooks"]), &BTreeSet::new()),
    )
    .unwrap();
    let text = fs::read_to_string(folder.join(FILE)).unwrap();
    assert!(!text.contains("hooks.example"), "{text}");
    // An unreadable file names none.
    fs::write(folder.join(FILE), "x").unwrap();
    assert!(named_hosts(&found(dir.path())).is_empty());
}

/// The hosts the owner names to send visitors to are kept the same way and
/// grant no request, as a host for requests grants no redirect.
#[test]
fn redirect_hosts_the_owner_names_are_recorded_and_granted() {
    let (dir, folder) = plugin(MANIFEST);
    let named = "http.redirect_hosts:files.example";
    let request = "http.hosts:hooks.example";
    let flags = ["http.dynamic-hosts", "http.dynamic-redirect-hosts", "hooks"];
    let approve = &set(&flags) | &set(&[named, request]);
    decide(
        dir.path(),
        "hyscribe-test",
        asked(&approve, &BTreeSet::new()),
    )
    .unwrap();
    let installed = found(dir.path());
    let hosts = named_hosts(&installed);
    assert_eq!(hosts.keys().collect::<Vec<_>>(), [request, named]);
    let (grants, _) = effective(&installed).unwrap().unwrap();
    assert!(grants.redirects_to("https://files.example/a.zip"));
    assert!(!grants.redirects_to("https://hooks.example/"));
    assert!(grants.host("hooks.example") && !grants.host("files.example"));
    // An address, a single label and a pattern are no host to name.
    for wrong in [
        "127.0.0.1",
        "localhost",
        "*.example.com",
        "files.example:8443",
    ] {
        let item = set(&[&format!("http.redirect_hosts:{wrong}")]);
        let why = decide(dir.path(), "hyscribe-test", asked(&item, &BTreeSet::new()));
        assert!(why.unwrap_err().contains("is not a permission"), "{wrong}");
    }
    let refuse = set(&[named]);
    decide(
        dir.path(),
        "hyscribe-test",
        asked(&BTreeSet::new(), &refuse),
    )
    .unwrap();
    let (grants, _) = effective(&found(dir.path())).unwrap().unwrap();
    assert!(!grants.redirects_to("https://files.example/a.zip"));
    // A manifest that no longer asks for the owner's hosts drops them.
    let text = MANIFEST.replace("redirect_dynamic = true\n", "");
    fs::write(folder.join(manifest::FILE), text).unwrap();
    let hosts = named_hosts(&found(dir.path()));
    assert_eq!(hosts.keys().collect::<Vec<_>>(), [request]);
}

/// An installed plugin of SDK 0.8 that names `login_head` as a plain hook,
/// as 0.2.8 let it, stays active when the hook becomes sensitive, and waits
/// for that permission alone, whether its approval was of the whole
/// manifest or item by item, or it is installed anew.
#[test]
fn a_hook_made_sensitive_waits_for_approval() {
    let text = "[extension]\nkind = 'plugin'\nid = 'hyscribe-test'\nversion = '3.56'\nsdk = '0.8'\n\
        replaces = 'hyscribe-test/hyscribe-test.php'\nlicense = 'GPL-2.0-or-later'\nname = 'Code'\n\
        [hooks]\nactions = ['wp_head', 'login_head', 'login_footer']\n";
    let (head, foot) = ("hooks.sensitive:login_head", "hooks.sensitive:login_footer");
    let none = BTreeSet::new();
    let runs = |dir: &Path, hook: &str| {
        let (grants, _) = effective(&found(dir)).unwrap().unwrap();
        grants.hook(hook, true).is_ok()
    };
    for before in ["whole", "items", "new"] {
        let (dir, folder) = plugin(text);
        match before {
            "whole" => fs::write(folder.join(APPROVED), text).unwrap(),
            _ => {
                assert_eq!(approved(&found(dir.path())), Ok(None));
                let hooks = set(&["hooks"]);
                decide(dir.path(), "hyscribe-test", asked(&hooks, &none)).unwrap();
            }
        }
        assert_eq!(installed::list(dir.path()).len(), 1, "{before}");
        let installed = found(dir.path());
        assert!(installed.approved, "{before}");
        let (now, _) = states(&installed);
        assert_eq!(now["hooks"], State::Approved, "{before}");
        assert_eq!(now[head], State::Pending, "{before}");
        assert_eq!(now[foot], State::Pending, "{before}");
        assert!(runs(dir.path(), "wp_head"), "{before}");
        assert!(!runs(dir.path(), "login_head"), "{before}");
        decide(dir.path(), "hyscribe-test", asked(&set(&[head]), &none)).unwrap();
        assert!(runs(dir.path(), "wp_head"), "{before}");
        assert!(runs(dir.path(), "login_head"), "{before}");
        assert!(!runs(dir.path(), "login_footer"), "{before}");
    }
}

/// The manifest of a plugin or theme, `kind`, of `sdk` with these actions
/// and `more` in its `[hooks]`, put in `folder`.
fn put(folder: &Path, kind: &str, sdk: &str, actions: &str, more: &str) -> Manifest {
    let replaces = match kind {
        "plugin" => "replaces = 'hyscribe-test/hyscribe-test.php'\nname = 'Code'\n",
        _ => "",
    };
    let text = format!(
        "[extension]\nkind = '{kind}'\nid = 'hyscribe-test'\nversion = '1'\nsdk = '{sdk}'\n\
         license = 'MIT'\n{replaces}[hooks]\nactions = [{actions}]\n{more}"
    );
    fs::write(folder.join(manifest::FILE), &text).unwrap();
    Manifest::parse(text.as_bytes()).unwrap()
}

/// An extension of an SDK before 0.10 has `[admin] scripts` without asking;
/// an update to 0.10 without the item loses it, and one that asks for it
/// waits for approval as any new item does.
#[test]
fn an_update_that_asks_for_admin_scripts_waits_for_approval() {
    let (dir, folder) = plugin("");
    let none = BTreeSet::new();
    let scripts = || {
        let installed = found(dir.path());
        effective(&installed).unwrap().unwrap().0.admin_scripts
    };
    let old = put(&folder, "plugin", "0.9", "'admin_head'", "");
    decide(dir.path(), "hyscribe-test", asked(&set(&["hooks"]), &none)).unwrap();
    assert!(scripts());
    let bare = put(&folder, "plugin", "0.10", "'admin_head'", "");
    carry(&folder, Some(&old), &bare).unwrap();
    assert!(!scripts());
    let asking = put(
        &folder,
        "plugin",
        "0.10",
        "'admin_head'",
        "[admin]\nscripts = true\n",
    );
    carry(&folder, Some(&bare), &asking).unwrap();
    let (now, _) = states(&found(dir.path()));
    assert_eq!(now[items::ADMIN_SCRIPTS], State::Pending);
    assert_eq!(now["hooks"], State::Approved);
    assert!(!scripts());
    let approve = set(&[items::ADMIN_SCRIPTS]);
    decide(dir.path(), "hyscribe-test", asked(&approve, &none)).unwrap();
    assert!(scripts());
    decide(dir.path(), "hyscribe-test", asked(&none, &approve)).unwrap();
    assert!(!scripts());
}

const FOOTER: &str = "hooks.added-action:wp_footer";
const FOOTER_FILTER: &str = "hooks.added-filter:wp_footer";
const HEAD_FILTER: &str = "hooks.added-filter:wp_head";
const TAG: &str = "hooks.added-shortcode:shop";

/// The hooks and shortcodes an update adds to an approved plugin wait, each
/// on its own, while it runs on without them; one decided is not asked
/// again, and one a later version drops, a downgrade included, is.
#[test]
fn the_hooks_an_update_adds_wait_for_approval() {
    let (dir, folder) = plugin("");
    let none = BTreeSet::new();
    let update = |old: &Manifest, actions: &str, more: &str| {
        let new = put(&folder, "plugin", "0.10", actions, more);
        carry(&folder, Some(old), &new).unwrap();
        new
    };
    let runs = |hook: &str, action: bool| {
        let installed = found(dir.path());
        assert!(installed.approved);
        let (grants, _) = effective(&installed).unwrap().unwrap();
        grants.hook(hook, action).is_ok()
    };
    let first = put(&folder, "plugin", "0.10", "'wp_head'", "");
    decide(dir.path(), "hyscribe-test", asked(&set(&["hooks"]), &none)).unwrap();
    // `wp_head`, approved as an action, is asked for as a filter.
    let more = "filters = ['wp_head', 'wp_footer']\nshortcodes = ['shop']\n";
    let second = update(&first, "'wp_head', 'wp_footer'", more);
    let (now, _) = states(&found(dir.path()));
    assert_eq!(
        now,
        BTreeMap::from([
            ("hooks".to_owned(), State::Approved),
            (FOOTER.to_owned(), State::Pending),
            (FOOTER_FILTER.to_owned(), State::Pending),
            (HEAD_FILTER.to_owned(), State::Pending),
            (TAG.to_owned(), State::Pending),
        ])
    );
    assert!(runs("wp_head", true) && !runs("wp_head", false));
    assert!(!runs("wp_footer", true) && !runs("wp_footer", false));
    let shop = || {
        let granted = effective(&found(dir.path())).unwrap().unwrap().0;
        granted.shortcodes.contains("shop")
    };
    assert!(!shop());
    // The hooks approved before are no permission of their own.
    assert_eq!(
        decide(
            dir.path(),
            "hyscribe-test",
            asked(&set(&["hooks.added-action:wp_head"]), &none)
        ),
        Err("hooks.added-action:wp_head is not a permission hyscribe-test asks for".into())
    );
    // Deciding another item leaves them waiting, the same version too.
    decide(dir.path(), "hyscribe-test", asked(&set(&["hooks"]), &none)).unwrap();
    assert_eq!(states(&found(dir.path())).0, now);
    carry(&folder, Some(&second), &second).unwrap();
    assert_eq!(states(&found(dir.path())).0, now);
    let (action, others) = (set(&[FOOTER]), set(&[TAG, HEAD_FILTER]));
    decide(dir.path(), "hyscribe-test", asked(&action, &others)).unwrap();
    // One approved as an action is no filter, nor the other way about.
    assert!(runs("wp_footer", true) && !runs("wp_footer", false) && !shop());
    let filter = set(&[FOOTER_FILTER]);
    decide(dir.path(), "hyscribe-test", asked(&filter, &none)).unwrap();
    assert!(runs("wp_footer", true) && runs("wp_footer", false));
    assert!(runs("wp_head", true) && !runs("wp_head", false));
    // Decided, they are not asked again.
    let third = update(&second, "'wp_head', 'wp_footer', 'wp_loaded'", more);
    let (now, _) = states(&found(dir.path()));
    assert_eq!(now[FOOTER], State::Approved);
    assert_eq!(now[FOOTER_FILTER], State::Approved);
    assert_eq!(now[HEAD_FILTER], State::Refused);
    assert_eq!(now[TAG], State::Refused);
    assert_eq!(now["hooks.added-action:wp_loaded"], State::Pending);
    assert!(runs("wp_footer", true) && !shop());
    // A downgrade forgets what it lacks, so the next update asks again.
    let back = update(&third, "'wp_head'", "");
    let (now, _) = states(&found(dir.path()));
    assert_eq!(now, BTreeMap::from([("hooks".into(), State::Approved)]));
    update(&back, "'wp_head', 'wp_footer'", more);
    let (now, _) = states(&found(dir.path()));
    assert_eq!(now[FOOTER], State::Pending);
    assert_eq!(now[TAG], State::Pending);
    // Its hooks refused as a whole take these with them.
    decide(dir.path(), "hyscribe-test", asked(&set(&[FOOTER]), &none)).unwrap();
    decide(dir.path(), "hyscribe-test", asked(&none, &set(&["hooks"]))).unwrap();
    assert!(!runs("wp_footer", true) && !runs("wp_head", true));
}

/// A new HyScribe asks nothing by itself: an installed version whose hooks
/// were approved, one name's action and filter too, has nothing pending, nor
/// has the same version installed again.
#[test]
fn an_installed_version_s_hooks_are_not_asked_again() {
    let (dir, folder) = plugin("");
    let more = "filters = ['wp_head']\nshortcodes = ['wp_head']\n";
    let manifest = put(&folder, "plugin", "0.10", "'wp_head'", more);
    let hooks = set(&["hooks"]);
    let none = BTreeSet::new();
    decide(dir.path(), "hyscribe-test", asked(&hooks, &none)).unwrap();
    let record = fs::read(folder.join(FILE)).unwrap();
    let all = BTreeMap::from([("hooks".to_owned(), State::Approved)]);
    assert_eq!(states(&found(dir.path())).0, all);
    carry(&folder, Some(&manifest), &manifest).unwrap();
    assert_eq!(fs::read(folder.join(FILE)).unwrap(), record);
    // One approved whole by an earlier HyScribe, the same.
    fs::remove_file(folder.join(FILE)).unwrap();
    fs::copy(folder.join(manifest::FILE), folder.join(APPROVED)).unwrap();
    assert_eq!(states(&found(dir.path())).0, all);
}

/// Where no hook was approved, or all are asked for again, the one
/// permission covers what the update adds.
#[test]
fn hooks_not_approved_are_decided_with_what_an_update_adds() {
    let none = BTreeSet::new();
    let (_dir, folder) = plugin("");
    let hooked = |actions, more| put(&folder, "plugin", "0.10", actions, more);
    let (old, new) = (
        hooked("'wp_head'", ""),
        hooked("'wp_head', 'wp_footer'", ""),
    );
    assert_eq!(added_hooks(&none, Some(&old), &new), none);
    let approved = set(&["hooks"]);
    assert_eq!(added_hooks(&approved, Some(&old), &new), set(&[FOOTER]));
    assert_eq!(added_hooks(&approved, Some(&old), &old), none);
    // Required since, `hooks` waits itself.
    let mut requiring = new.clone();
    requiring.requires = set(&["hooks"]);
    assert_eq!(added_hooks(&approved, Some(&old), &requiring), none);
    // With no old version known, each is asked.
    let every = set(&[FOOTER, "hooks.added-action:wp_head"]);
    assert_eq!(added_hooks(&approved, None, &new), every);
    // Approved while sensitive, a hook is not asked again; refused, it is.
    let sensitive = hooked("'wp_head'", "sensitive = ['login_head']\n");
    let mut plain = sensitive.clone();
    plain.grants.sensitive.clear();
    plain.grants.actions.insert("login_head".into());
    let head = set(&["hooks.added-action:login_head"]);
    assert_eq!(added_hooks(&approved, Some(&sensitive), &plain), head);
    let both = set(&["hooks", "hooks.sensitive:login_head"]);
    assert_eq!(added_hooks(&both, Some(&sensitive), &plain), none);
    // A shortcode of that name is another thing, which was not approved.
    let mut tagged = sensitive.clone();
    tagged.grants.shortcodes.insert("login_head".into());
    let tag = set(&["hooks.added-shortcode:login_head"]);
    assert_eq!(added_hooks(&both, Some(&sensitive), &tagged), tag);
}

/// A whole approval counts every hook of the plugin's installed version as
/// decided, and the update that writes it down does not approve the hooks
/// made sensitive since.
#[test]
fn a_whole_approval_is_written_down_with_the_hooks_an_update_adds() {
    let (dir, folder) = plugin("");
    let old = put(&folder, "plugin", "0.8", "'wp_head', 'login_head'", "");
    fs::copy(folder.join(manifest::FILE), folder.join(APPROVED)).unwrap();
    let old_with = put(
        &folder,
        "plugin",
        "0.8",
        "'wp_head', 'wp', 'login_head'",
        "",
    );
    assert_eq!(old.made_sensitive, set(&["login_head"]));
    let (now, _) = states(&found(dir.path()));
    let head = "hooks.sensitive:login_head";
    assert_eq!(
        now,
        BTreeMap::from([
            ("hooks".to_owned(), State::Approved),
            (head.to_owned(), State::Pending),
        ])
    );
    let actions = "'wp_head', 'wp', 'login_head', 'wp_footer'";
    let new = put(&folder, "plugin", "0.8", actions, "");
    carry(&folder, Some(&old_with), &new).unwrap();
    assert!(!folder.join(APPROVED).exists());
    let (now, _) = states(&found(dir.path()));
    assert_eq!(
        now,
        BTreeMap::from([
            ("hooks".to_owned(), State::Approved),
            (FOOTER.to_owned(), State::Pending),
            (head.to_owned(), State::Pending),
        ])
    );
}

/// A theme goes by the same decisions: its activation's approval is read as
/// them, its hooks made sensitive and those added since wait, and each is
/// decided on its own.
#[test]
fn a_theme_s_permissions_are_decided_as_a_plugin_s() {
    let (dir, folder) = plugin("");
    let theme = || installed::read(dir.path(), "hyscribe-test", Kind::Theme).unwrap();
    let runs = |hook: &str| {
        let (grants, _) = effective(&theme()).unwrap().unwrap();
        grants.hook(hook, true).is_ok()
    };
    put(&folder, "theme", "0.8", "'wp_head', 'login_head'", "");
    assert_eq!(effective(&theme()), Ok(None));
    assert!(!theme().approved);
    installed::approve(&theme()).unwrap();
    assert!(theme().approved && runs("wp_head") && !runs("login_head"));
    let actions = "'wp_head', 'login_head', 'wp_footer'";
    put(&folder, "theme", "0.8", actions, "");
    assert!(theme().approved && runs("wp_head"));
    assert!(!runs("login_head") && !runs("wp_footer"));
    let head = "hooks.sensitive:login_head";
    let (now, _) = states(&theme());
    assert_eq!(
        now,
        BTreeMap::from([
            ("hooks".to_owned(), State::Approved),
            (FOOTER.to_owned(), State::Pending),
            (head.to_owned(), State::Pending),
        ])
    );
    let none = BTreeSet::new();
    let approve = set(&[FOOTER, head]);
    let pages = BTreeMap::new();
    let themes = (dir.path(), Kind::Theme);
    decide_pages(themes, "hyscribe-test", asked(&approve, &none), &pages).unwrap();
    assert!(!folder.join(APPROVED).exists());
    assert!(runs("wp_head") && runs("login_head") && runs("wp_footer"));
    // It is no plugin, and a plugin is no theme.
    let error = decide(dir.path(), "hyscribe-test", asked(&none, &none));
    assert_eq!(
        error.unwrap_err(),
        "hyscribe-test is not an installed plugin"
    );
    put(&folder, "plugin", "0.8", "'wp_head'", "");
    let error = decide_pages(themes, "hyscribe-test", asked(&none, &none), &pages);
    assert_eq!(
        error.unwrap_err(),
        "hyscribe-test is not an installed theme"
    );
}

/// The hooks that wait are lines of the file, read as strictly as the rest.
#[test]
fn an_added_hook_waits_in_the_file() {
    let mut decisions = decisions();
    decisions.undecided = set(&[FOOTER, TAG]);
    let text = decisions.text();
    let lines = format!("pending {FOOTER}\npending {TAG}\n");
    assert!(text.ends_with(&lines), "{text}");
    assert_eq!(Decisions::parse(text.as_bytes()), Some(decisions));
    for bad in [
        format!("{text}pending {TAG}\n"),
        format!("{text}pending hooks\n"),
        format!("{text}pending capabilities.options:ext\n"),
        format!("{text}pending hooks.added-action:\n"),
        format!("{text}pending hooks.added-action\n"),
        format!("{text}pending hooks.added-action:x y\n"),
        format!("{text}pending hooks.added:wp_footer\n"),
        text.replace(&lines, &format!("approve {FOOTER} 1 0\npending {FOOTER}\n")),
    ] {
        assert_eq!(Decisions::parse(bad.as_bytes()), None, "{bad}");
    }
}

/// Decisions too long to be read again are not written.
#[test]
fn decisions_larger_than_is_read_are_not_written() {
    let dir = tempfile::tempdir().unwrap();
    let mut decisions = decisions();
    decisions.undecided = (0..1000)
        .map(|n| format!("hooks.added-action:{n:0>64}"))
        .collect();
    let error = decisions.write(dir.path()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "grants.txt would be larger than 65536 bytes"
    );
    assert!(!dir.path().join(FILE).exists());
    // The longest that is read is written.
    decisions.undecided.clear();
    let left = MAX_BYTES as usize - decisions.text().len();
    let line = "pending hooks.added-action:".len() + 1;
    let (count, last) = (left / 200, left % 200);
    let name = |n: usize, length: usize| format!("hooks.added-action:{n:0>0$}", length - line);
    decisions.undecided = (1..count).map(|n| name(n, 200)).collect();
    decisions.undecided.insert(name(count, 200 - 20));
    decisions.undecided.insert(name(count + 1, last + 20));
    assert_eq!(decisions.text().len() as u64, MAX_BYTES);
    decisions.write(dir.path()).unwrap();
    assert_eq!(read(dir.path()), Ok(Some(decisions)));
}

#[test]
fn longer_calls_are_optional_and_decided_separately() {
    let form = "hooks.long_calls:parse_request:action=order";
    let ajax = "hooks.long_calls:wp_ajax_ext_echo";
    let rest = "hooks.long_calls:/ext/v1/form";
    let names = "['parse_request:action=order', 'wp_ajax_ext_echo', '/ext/v1/form']";
    let manifest = MANIFEST.replace("[hooks]", &format!("[hooks]\nlong_calls = {names}"));
    let (dir, _) = plugin(&manifest);
    let installed = found(dir.path());
    let pending = states(&installed).0;
    for item in [form, ajax, rest] {
        assert_eq!(pending[item], State::Pending);
        assert!(items::cautious(item, &|_, _| false));
        assert!(!items::mandatory(&installed.manifest).contains(item));
        let (heading, words) = items::described(&installed.manifest, item).unwrap();
        assert_eq!(heading, "Longer calls after a nonce check");
        assert!(words.contains("2 seconds after a nonce check"));
        let listed = installed.manifest.grants.listed();
        assert!(
            listed
                .iter()
                .any(|(h, lines)| *h == heading && lines.contains(&words))
        );
    }
    let yes = set(&["hooks", form, rest, "rest.namespaces:ext/v1"]);
    let no = set(&[ajax]);
    decide(dir.path(), "hyscribe-test", asked(&yes, &no)).unwrap();
    let read = found(dir.path());
    let decided = states(&read).0;
    assert_eq!(decided[form], State::Approved);
    assert_eq!(decided[ajax], State::Refused);
    assert_eq!(decided[rest], State::Approved);
    let (grants, _) = effective(&read).unwrap().unwrap();
    assert_eq!(
        grants.long_calls,
        set(&["parse_request:action=order", "/ext/v1/form"])
    );
}
