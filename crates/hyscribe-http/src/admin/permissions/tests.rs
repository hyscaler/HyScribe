// SPDX-License-Identifier: AGPL-3.0-or-later

use std::sync::Arc;

use hyscribe_db::Writer;

use super::*;
use crate::admin::tests::{SAVES, location, page_of, send, session_nonce};
use crate::extensions::tests::{FILE, install_undecided};

const SCREEN: &str = "/hs-admin/plugin-permissions?plugin=hyscribe-test%2Fhyscribe-test.php";
const FORM: &str = "application/x-www-form-urlencoded";
const PASSWORD: &str = "reference-only-password";

/// hs-admin over a fresh `wordpress_saves`, writing, with the test
/// extension installed and nothing decided, its login cookies, and the
/// folders.
async fn served() -> (
    Arc<crate::Site>,
    String,
    tempfile::TempDir,
    tempfile::TempDir,
) {
    let config = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let plugins = tempfile::tempdir().unwrap();
    install_undecided(plugins.path());
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = crate::admin::tests::logged_in("wordpress_saves", dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site
        .with_extensions(plugins.path(), plugins.path())
        .with_writer(writer);
    (Arc::new(site), cookies, plugins, dir)
}

fn found(plugins: &tempfile::TempDir) -> Installed {
    installed::find(plugins.path(), FILE).unwrap()
}

/// The form's body: `approve` checked, the shown manifest's SHA-256 and
/// `password`.
async fn body(
    site: &Arc<crate::Site>,
    cookies: &str,
    (approve, sha256, password): (&[&str], &str, &str),
) -> String {
    let nonce = session_nonce(site, cookies, &nonce_action(FILE)).await;
    let checked: String = approve
        .iter()
        .map(|item| {
            format!(
                "&approve%5B%5D={}",
                String::from_utf8_lossy(&urlencode(item.as_bytes()))
            )
        })
        .collect();
    format!("_wpnonce={nonce}&package={sha256}&pwd={password}{checked}")
}

/// An activation with nothing decided goes to the screen, whose save with
/// the password records every decision and activates; a later save that
/// only refuses needs no password, one that approves does, checked as a
/// login checks it; a stale form and a bad nonce change nothing, and one
/// who may not activate plugins is refused the screen and its save.
#[tokio::test(flavor = "multi_thread")]
async fn the_screen_decides_and_activates() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    let nonce = session_nonce(&site, &cookies, &format!("activate-plugin_{FILE}")).await;
    let activate = format!(
        "/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
    );
    let response = send(&site, "GET", &activate, &cookies, None).await;
    assert_eq!(response.status(), 302);
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{SCREEN}&activate=1")
    );
    let screen = format!("{SCREEN}&activate=1");
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(
        page.contains("value=\"Activate with these permissions\""),
        "{page}"
    );
    assert!(page.contains("value=\"hooks\" checked='checked' /> its actions, filters and shortcodes</label> <span class=\"description\">Not yet decided</span>"), "{page}");
    // The headings come in the Plugins screen's order, not the items'.
    let at = |heading: &str| page.find(&format!("<th scope=\"row\">{heading}</th>"));
    assert!(at("Hooks").unwrap() < at("Options").unwrap(), "{page}");
    // A cautious one is shown unchecked.
    assert!(
        page.contains("value=\"http.hosts:api.test\" /> api.test</label>"),
        "{page}"
    );
    // A copy of the administrator is cautious; one of the author is not,
    // until the author holds a capability that manages the site.
    let copy = |role: &str, checked: &str| {
        format!(
            "value=\"roles.copy_from:{role}\"{checked} /> creates roles with the capabilities of {role}</label>"
        )
    };
    assert!(page.contains(&copy("administrator", "")), "{page}");
    assert!(
        page.contains(&copy("author", " checked='checked'")),
        "{page}"
    );
    let config = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap()
        .unwrap();
    let mut write = writer.begin().await.unwrap();
    hyscribe_write::roles::set_cap(&mut write, "author", "manage_options", Some(true))
        .await
        .unwrap();
    write.commit().await.unwrap();
    hyscribe_db::cache::flush(&config);
    let reloaded = Arc::new(site.reloaded().await.unwrap());
    let page = page_of(send(&reloaded, "GET", &screen, &cookies, None).await).await;
    assert!(page.contains(&copy("author", "")), "{page}");
    let sha = decisions::manifest_sha256(&found(&plugins)).unwrap();
    let all = items::of(&found(&plugins).manifest);
    // The test extension's `init` probes every item, so it loads only
    // with all of them: the cautious one is checked by hand.
    let approve: Vec<&str> = all.iter().map(String::as_str).collect();
    // A wrong password approves nothing.
    let wrong = body(&site, &cookies, (&approve, &sha, "wrong")).await;
    let response = send(&site, "POST", &screen, &cookies, Some((FORM, &wrong))).await;
    assert_eq!(response.status(), 200);
    let page = page_of(response).await;
    assert!(
        page.contains("<p>Nothing was changed: the password is not yours.</p>"),
        "{page}"
    );
    assert!(
        !plugins
            .path()
            .join("hyscribe-test")
            .join(decisions::FILE)
            .exists()
    );
    let right = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let response = send(&site, "POST", &screen, &cookies, Some((FORM, &right))).await;
    assert_eq!(response.status(), 302);
    let to = location(&response).to_string();
    assert!(to.starts_with("http://127.0.0.1:8081/hs-admin/plugins?action=activate&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce="), "{to}");
    let (states, _) = decisions::states(&found(&plugins));
    assert!(states.values().all(|state| *state == State::Approved));
    let response = send(
        &site,
        "GET",
        to.trim_start_matches("http://127.0.0.1:8081"),
        &cookies,
        None,
    )
    .await;
    assert_eq!(response.status(), 302);
    assert!(
        location(&response).contains("activate=true"),
        "{}",
        location(&response)
    );
    // Refusing more needs no password.
    let fewer: Vec<&str> = approve
        .iter()
        .copied()
        .filter(|item| *item != "capabilities.mail")
        .collect();
    let refusing = body(&site, &cookies, (&fewer, &sha, "")).await;
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &refusing))).await;
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{SCREEN}&updated=1")
    );
    let page =
        page_of(send(&site, "GET", &format!("{SCREEN}&updated=1"), &cookies, None).await).await;
    assert!(page.contains("<p>Permissions saved.</p>"), "{page}");
    assert!(
        page.contains("value=\"capabilities.mail\" /> wp_mail()</label>"),
        "{page}"
    );
    // A form of another manifest changes nothing.
    let stale = body(&site, &cookies, (&approve, &"0".repeat(64), PASSWORD)).await;
    let page = page_of(send(&site, "POST", SCREEN, &cookies, Some((FORM, &stale))).await).await;
    assert!(
        page.contains(&format!("Nothing was changed: {}.", decisions::STALE)),
        "{page}"
    );
    assert_eq!(
        decisions::states(&found(&plugins)).0["capabilities.mail"],
        State::Refused
    );
    // A bad nonce changes nothing.
    let forged = right.replacen("_wpnonce=", "_wpnonce=1", 1);
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &forged))).await;
    assert_ne!(response.status(), 302);
    assert_eq!(
        decisions::states(&found(&plugins)).0["capabilities.mail"],
        State::Refused
    );
    // A plugin that is not installed.
    let missing = "/hs-admin/plugin-permissions?plugin=missing%2Fmissing.php";
    let response = send(&site, "GET", missing, &cookies, None).await;
    assert_eq!(response.status(), 500);
    assert!(page_of(response).await.contains(MISSING));
    // One who may not activate plugins is refused.
    let config = hyscribe_config::Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    // A form with nothing checked refuses every permission it may refuse.
    let nothing = body(&site, &cookies, (&[], &sha, "")).await;
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &nothing))).await;
    assert_eq!(response.status(), 302);
    let (states, _) = decisions::states(&found(&plugins));
    assert!(states.values().all(|state| *state == State::Refused));
    // Deactivating a plugin that no longer loads with what is decided
    // still deactivates it, its `deactivate` not run.
    let nonce = session_nonce(&site, &cookies, &format!("deactivate-plugin_{FILE}")).await;
    let deactivate = format!(
        "/hs-admin/plugins?action=deactivate&plugin=hyscribe-test%2Fhyscribe-test.php&_wpnonce={nonce}"
    );
    let response = send(&site, "GET", &deactivate, &cookies, None).await;
    assert_eq!(response.status(), 302);
    assert!(
        location(&response).contains("deactivate=true"),
        "{}",
        location(&response)
    );
    // Decisions that do not read count as every permission refused.
    let file = plugins.path().join("hyscribe-test").join(decisions::FILE);
    std::fs::write(&file, "not decisions\n").unwrap();
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains("every permission counts as refused."),
        "{page}"
    );
    // A permission it requires and lacks says why it does not run.
    let manifest = plugins
        .path()
        .join("hyscribe-test")
        .join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    let requiring = text.replacen(
        "sdk = \"0.9\"",
        "sdk = \"0.9\"\nrequires = [\"capabilities.mail\"]",
        1,
    );
    assert_ne!(requiring, text);
    std::fs::write(&manifest, requiring).unwrap();
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(page.contains("capabilities.mail is required"), "{page}");
    let sha256 = decisions::manifest_sha256(&found(&plugins)).unwrap();
    for role in ["editor", "subscriber"] {
        crate::admin::media::tests::as_role(&config, role).await;
        let site = Arc::new(site.reloaded().await.unwrap());
        for (method, sent) in [("GET", None), ("POST", Some((FORM, right.as_str())))] {
            let response = send(&site, method, SCREEN, &cookies, sent).await;
            assert_eq!(response.status(), 403, "{role} {method}");
            let page = page_of(response).await;
            assert!(page.contains(NOT_ALLOWED), "{role} {method}");
            assert!(!page.contains(&sha256) && !page.contains("capabilities.mail"));
        }
    }
    assert_eq!(
        decisions::states(&found(&plugins)).0["capabilities.mail"],
        State::Refused
    );
}

/// A required item the form posts too stays approved: what the form checks
/// and what the manifest requires are joined, not told apart.
#[tokio::test(flavor = "multi_thread")]
async fn a_required_item_posted_stays_approved() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    let manifest = plugins
        .path()
        .join("hyscribe-test")
        .join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    let requiring = text.replacen(
        "sdk = \"0.9\"",
        "sdk = \"0.9\"\nrequires = [\"capabilities.mail\"]",
        1,
    );
    assert_ne!(requiring, text);
    std::fs::write(&manifest, requiring).unwrap();
    let site = Arc::new(site.reloaded().await.unwrap());
    let sha = decisions::manifest_sha256(&found(&plugins)).unwrap();
    let all = items::of(&found(&plugins).manifest);
    let approve: Vec<&str> = all.iter().map(String::as_str).collect();
    let right = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &right))).await;
    assert_eq!(response.status(), 302);
    let (states, _) = decisions::states(&found(&plugins));
    assert!(states.values().all(|state| *state == State::Approved));
}

/// Each save is logged with who decided what.
#[test]
fn a_save_is_logged() {
    let approve = BTreeSet::from(["hooks".to_string(), "limits".to_string()]);
    assert_eq!(
        logged("x", 3, (&approve, &BTreeSet::new())),
        "plugin x: permissions decided by user 3: approved hooks, limits; refused none"
    );
}

/// A plugin that asks to have hosts named gets them from the form's
/// textarea: each approved with the password, shown beside the manifest's
/// hosts, refused by unchecking it, and bounded in number and in form; one
/// that does not ask takes none.
#[tokio::test(flavor = "multi_thread")]
async fn the_owner_names_hosts_for_a_plugin_that_asks_for_them() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    let sha = decisions::manifest_sha256(&found(&plugins)).unwrap();
    let all = items::of(&found(&plugins).manifest);
    let approve: Vec<&str> = all.iter().map(String::as_str).collect();
    let screen = SCREEN.to_string();
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(page.contains("<textarea name=\"new_hosts\""), "{page}");
    let with = async |typed: &str, password: &str, checked: &[&str]| {
        let form = body(&site, &cookies, (checked, &sha, password)).await;
        let form = format!("{form}&new_hosts={typed}");
        let response = send(&site, "POST", &screen, &cookies, Some((FORM, &form))).await;
        (response.status(), page_of_or_location(response).await)
    };
    // What is not a host name refuses the save and changes nothing.
    let (status, said) = with("hooks.example%0A%2Fbad", PASSWORD, &approve).await;
    assert_eq!(status, 200);
    assert!(said.contains("/bad is not a host name"), "{said}");
    assert!(
        !plugins
            .path()
            .join("hyscribe-test")
            .join(decisions::FILE)
            .exists()
    );
    // The password is asked for a new host.
    let (_, said) = with("hooks.example", "wrong", &approve).await;
    assert!(said.contains("the password is not yours"), "{said}");
    // Two hosts, one in capitals, separated as the textarea allows.
    let (status, to) = with(
        "Hooks.Example%2C+other.example%0D%0A%0D%0A",
        PASSWORD,
        &approve,
    )
    .await;
    assert_eq!(status, 302, "{to}");
    let hosts = decisions::named_hosts(&found(&plugins));
    let named: Vec<&str> = hosts.keys().map(String::as_str).collect();
    assert_eq!(
        named,
        ["http.hosts:hooks.example", "http.hosts:other.example"]
    );
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(
        page.contains(
            "value=\"http.hosts:hooks.example\" checked='checked' /> hooks.example</label>"
        ),
        "{page}"
    );
    // Unchecked, a host is refused, and needs no password for it.
    let fewer: Vec<&str> = approve
        .iter()
        .copied()
        .chain(["http.hosts:other.example"])
        .collect();
    let (status, _) = with("", "", &fewer).await;
    assert_eq!(status, 302);
    let hosts = decisions::named_hosts(&found(&plugins));
    assert_eq!(
        hosts["http.hosts:hooks.example"].decision,
        decisions::Decision::Refuse
    );
    assert_eq!(
        hosts["http.hosts:other.example"].decision,
        decisions::Decision::Approve
    );
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(
        page.contains("value=\"http.hosts:hooks.example\" /> hooks.example</label>"),
        "{page}"
    );
    // The most hosts.
    let many: Vec<String> = (0..65).map(|n| format!("h{n}.example")).collect();
    let (_, said) = with(&many.join("%0A"), PASSWORD, &approve).await;
    assert!(
        said.contains("no more than 64 hosts may be named"),
        "{said}"
    );
    // A plugin that does not ask to have hosts named takes none.
    let manifest = plugins
        .path()
        .join("hyscribe-test")
        .join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, text.replacen("dynamic = true\n", "", 1)).unwrap();
    let site = Arc::new(site.reloaded().await.unwrap());
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(!page.contains("new_hosts"), "{page}");
    let sha = decisions::manifest_sha256(&found(&plugins)).unwrap();
    let form = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let form = format!("{form}&new_hosts=hooks.example");
    let page = page_of(send(&site, "POST", &screen, &cookies, Some((FORM, &form))).await).await;
    assert!(
        page.contains("names no hosts of its own to approve"),
        "{page}"
    );
}

/// The page of an answer, or where it redirects to.
async fn page_of_or_location(response: axum::response::Response) -> String {
    if response.status() == 302 {
        return location(&response).to_string();
    }
    page_of(response).await
}
