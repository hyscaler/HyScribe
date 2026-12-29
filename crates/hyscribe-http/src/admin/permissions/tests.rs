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
        name: hyscribe_testkit::saves::name().into(),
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
    let (site, cookies) =
        crate::admin::tests::logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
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
    let nonce = session_nonce(site, cookies, &nonce_action(&Whose::Plugin(FILE.into()))).await;
    let checked: String = approve
        .iter()
        .map(|item| {
            format!(
                "&approve%5B%5D={}",
                String::from_utf8_lossy(&urlencode(item.as_bytes()))
            )
        })
        .collect();
    // The page each page item was shown holding: none, over the default
    // install.
    let pages: String = approve
        .iter()
        .filter(|item| item.starts_with(decisions::PAGES))
        .map(|item| format!("&{}=0", page_field(item)))
        .collect();
    format!("_wpnonce={nonce}&package={sha256}&pwd={password}{checked}{pages}")
}

/// The name of the field that posts the page `item` was shown holding.
fn page_field(item: &str) -> String {
    format!(
        "page%5B{}%5D",
        String::from_utf8_lossy(&urlencode(item.as_bytes()))
    )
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
    let editable = concat!(
        "value=\"roles.editable\" checked='checked' /> ",
        "the site&#039;s editable role slugs and display names</label>"
    );
    assert!(page.contains(editable), "{page}");
    assert!(
        at("Roles it copies").unwrap() < at("Reads of roles").unwrap(),
        "{page}"
    );
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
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
    let sha = found(&plugins).sha256;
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
        name: hyscribe_testkit::saves::name().into(),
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
    assert!(page.contains("Approving its hooks approves every hook"));
    // A form shown before the record was lost saves nothing over it; the
    // one that says so decides anew.
    let form = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let page = page_of(send(&site, "POST", SCREEN, &cookies, Some((FORM, &form))).await).await;
    assert!(
        page.contains(&format!("Nothing was changed: {LOST}.")),
        "{page}"
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "not decisions\n");
    let form = format!("{form}&unread=1");
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &form))).await;
    assert_eq!(response.status(), 302);
    assert_eq!(
        decisions::states(&found(&plugins)).0["hooks"],
        State::Approved
    );
    std::fs::write(&file, "not decisions\n").unwrap();
    // A permission it requires and lacks says why it does not run.
    let manifest = plugins
        .path()
        .join("hyscribe-test")
        .join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    let requiring = text.replacen(
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = [\"capabilities.mail\"]",
        1,
    );
    assert_ne!(requiring, text);
    std::fs::write(&manifest, requiring).unwrap();
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(page.contains("capabilities.mail is required"), "{page}");
    let sha256 = found(&plugins).sha256;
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
        "sdk = \"0.10\"",
        "sdk = \"0.10\"\nrequires = [\"capabilities.mail\"]",
        1,
    );
    assert_ne!(requiring, text);
    std::fs::write(&manifest, requiring).unwrap();
    let site = Arc::new(site.reloaded().await.unwrap());
    let sha = found(&plugins).sha256;
    let all = items::of(&found(&plugins).manifest);
    let approve: Vec<&str> = all.iter().map(String::as_str).collect();
    let right = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &right))).await;
    assert_eq!(response.status(), 302);
    let (states, _) = decisions::states(&found(&plugins));
    assert!(states.values().all(|state| *state == State::Approved));
}

/// A hook an update added is on the screen as a permission of its own,
/// decided there with the password.
#[tokio::test(flavor = "multi_thread")]
async fn an_added_hook_is_decided_on_the_screen() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    crate::extensions::tests::approve_every(&found(&plugins));
    let record = plugins.path().join("hyscribe-test").join(decisions::FILE);
    let decided = std::fs::read_to_string(&record).unwrap();
    let hook = "hooks.added-action:ext_event";
    std::fs::write(&record, format!("{decided}pending {hook}\n")).unwrap();
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    let row = format!(
        "<th scope=\"row\">Actions an update added</th>\n<td><fieldset><legend class=\"screen-reader-text\"><span>Actions an update added</span></legend><label for=\"permission-1\"><input name=\"approve[]\" type=\"checkbox\" id=\"permission-1\" value=\"{hook}\" checked='checked' /> ext_event</label> <span class=\"description\">Not yet decided</span>"
    );
    assert!(page.contains(&row), "{page}");
    let sha = found(&plugins).sha256;
    let all = items::of(&found(&plugins).manifest);
    let mut approve: Vec<&str> = all.iter().map(String::as_str).collect();
    // Left unchecked it is refused, without a password; one the update did
    // not add is not taken.
    approve.push("hooks.added-action:wp_head");
    let refusing = body(&site, &cookies, (&approve, &sha, "")).await;
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &refusing))).await;
    assert_eq!(response.status(), 302);
    let (states, _) = decisions::states(&found(&plugins));
    assert_eq!(states[hook], State::Refused);
    assert!(!states.contains_key("hooks.added-action:wp_head"));
    approve.push(hook);
    for (password, state) in [("wrong", State::Refused), (PASSWORD, State::Approved)] {
        let sent = body(&site, &cookies, (&approve, &sha, password)).await;
        send(&site, "POST", SCREEN, &cookies, Some((FORM, &sent))).await;
        let (states, _) = decisions::states(&found(&plugins));
        assert_eq!(states[hook], state, "{password}");
    }
}

/// An option that gives control over the site is warned of beside the
/// options, decided or not, and the warning asks nothing again.
#[tokio::test(flavor = "multi_thread")]
async fn an_option_that_controls_the_site_is_warned_of() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    let file = plugins.path().join("hyscribe-test/hyscribe.ext.toml");
    let manifest = std::fs::read_to_string(&file).unwrap();
    let wider = manifest.replacen("options = [\"ext\",", "options = [\"ext\", \"home\",", 1);
    std::fs::write(&file, wider).unwrap();
    let warning = "</fieldset><div class=\"notice notice-warning inline\"><p>Writing home moves the site&#039;s address, which can send every visitor to another site.</p></div></td>";
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert_eq!(page.matches(warning).count(), 1, "{page}");
    crate::extensions::tests::approve_every(&found(&plugins));
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert_eq!(page.matches(warning).count(), 1, "{page}");
    assert!(!page.contains("Not yet decided"), "{page}");
}

/// A theme's permissions are decided on the same screen under Appearance:
/// activating one with a hook undecided asks for it first, the save
/// activates it, and who may not switch themes is refused.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_permissions_are_decided_on_the_screen() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies, config) = crate::admin::tests::themed_site(dir.path(), "").await;
    let writer = Writer::open(&config, hyscribe_config::Mode::Primary)
        .await
        .unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap().with_writer(writer);
    let site = Arc::new(site);
    let themes = dir.path().join("themes");
    let theme = || installed::read(&themes, "hyscribe-theme", Kind::Theme).unwrap();
    // Its approval lacks a hook the manifest now has.
    let approval = theme().folder.join(installed::APPROVED);
    let approved = std::fs::read_to_string(&approval).unwrap();
    let fewer = approved.replace("\"wp_footer\", ", "");
    assert_ne!(fewer, approved);
    std::fs::write(&approval, fewer).unwrap();
    let hook = "hooks.added-action:wp_footer";
    assert_eq!(decisions::states(&theme()).0[hook], State::Pending);
    assert!(theme().approved);
    // The Themes screen links to its permissions, undecided or decided.
    let linked = async |label: &str| {
        let page = page_of(send(&site, "GET", "/hs-admin/themes", &cookies, None).await).await;
        let link = format!("/hs-admin/theme-permissions?theme=hyscribe-theme\">{label}</a>");
        assert_eq!(page.matches(&link).count(), 1, "{link}\n{page}");
    };
    linked("Decide its permissions").await;
    let nonce = session_nonce(&site, &cookies, "switch-theme_hyscribe-theme").await;
    let activate =
        format!("/hs-admin/themes?action=activate&stylesheet=hyscribe-theme&_wpnonce={nonce}");
    let screen = "/hs-admin/theme-permissions?theme=hyscribe-theme";
    let response = send(&site, "GET", &activate, &cookies, None).await;
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{screen}&activate=1")
    );
    let activating = format!("{screen}&activate=1");
    let page = page_of(send(&site, "GET", &activating, &cookies, None).await).await;
    assert!(
        page.contains("<h1>Permissions for hyscribe-theme</h1>"),
        "{page}"
    );
    assert!(
        page.contains(&format!("value=\"{hook}\" checked='checked' />")),
        "{page}"
    );
    assert!(
        page.contains("value=\"Activate with these permissions\""),
        "{page}"
    );
    let sha = theme().sha256;
    let nonce = session_nonce(&site, &cookies, "theme-permissions_hyscribe-theme").await;
    let sent = |nonce: &str, password: &str| {
        let mut body = format!("_wpnonce={nonce}&package={sha}&pwd={password}");
        for item in decisions::states(&theme()).0.keys() {
            let item = String::from_utf8_lossy(&urlencode(item.as_bytes())).into_owned();
            body.push_str(&format!("&approve%5B%5D={item}"));
        }
        body
    };
    // Neither another nonce nor a wrong password decides anything.
    let plugins_own = session_nonce(&site, &cookies, "plugin-permissions_hyscribe-theme").await;
    for (nonce, password) in [(&plugins_own, PASSWORD), (&nonce, "wrong")] {
        let body = sent(nonce, password);
        let response = send(&site, "POST", &activating, &cookies, Some((FORM, &body))).await;
        assert_ne!(response.status(), 302);
        assert_eq!(decisions::states(&theme()).0[hook], State::Pending);
    }
    let body = sent(&nonce, PASSWORD);
    let response = send(&site, "POST", &activating, &cookies, Some((FORM, &body))).await;
    let to = location(&response).to_string();
    let to = to.trim_start_matches("http://127.0.0.1:8081").to_string();
    assert!(
        to.starts_with("/hs-admin/themes?action=activate&stylesheet=hyscribe-theme&_wpnonce="),
        "{to}"
    );
    let decided = decisions::states(&theme()).0;
    assert!(decided.values().all(|state| *state == State::Approved));
    linked("Permissions").await;
    // The activation goes through, its faults forgotten and the decisions
    // written anew, which makes a running site load it again.
    let folder = theme().folder;
    let record = folder.join(decisions::FILE);
    let old = std::time::SystemTime::UNIX_EPOCH;
    let file = std::fs::File::options().write(true).open(&record).unwrap();
    file.set_modified(old).unwrap();
    drop(file);
    let response = send(&site, "GET", &to, &cookies, None).await;
    assert_eq!(
        location(&response),
        "http://127.0.0.1:8081/hs-admin/themes?activated=true"
    );
    assert_ne!(std::fs::metadata(&record).unwrap().modified().unwrap(), old);
    assert_eq!(decisions::states(&theme()).0, decided);
    let page =
        page_of(send(&site, "GET", &format!("{screen}&updated=1"), &cookies, None).await).await;
    assert!(page.contains("<p>Permissions saved.</p>"), "{page}");
    // Its screen decides without activating too.
    let body = sent(&nonce, "");
    let response = send(&site, "POST", screen, &cookies, Some((FORM, &body))).await;
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{screen}&updated=1")
    );
    // A required permission undecided stops it, and its activation asks.
    let manifest = folder.join(hyscribe_ext::manifest::FILE);
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, format!("{text}\n[limits]\ncall_ms = 100\n")).unwrap();
    assert!(!theme().approved);
    let response = send(&site, "GET", &to, &cookies, None).await;
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{activating}")
    );
    // Decisions that do not read refuse all, the limits it requires too.
    std::fs::write(folder.join(decisions::FILE), "x").unwrap();
    let response = send(&site, "GET", &to, &cookies, None).await;
    assert_eq!(
        location(&response),
        format!("http://127.0.0.1:8081{activating}")
    );
    let missing = "/hs-admin/theme-permissions?theme=twentytwentyfive";
    let response = send(&site, "GET", missing, &cookies, None).await;
    assert_eq!(response.status(), 500);
    assert!(page_of(response).await.contains(NO_THEME));
    crate::admin::media::tests::as_role(&config, "editor").await;
    let site = Arc::new(site.reloaded().await.unwrap());
    for (method, form) in [("GET", None), ("POST", Some((FORM, body.as_str())))] {
        let response = send(&site, method, screen, &cookies, form).await;
        assert_eq!(response.status(), 403, "{method}");
        assert!(page_of(response).await.contains(NOT_THEMES), "{method}");
    }
}

/// Each save is logged with who decided what.
#[tokio::test(flavor = "multi_thread")]
async fn a_save_is_logged() {
    use tokio::runtime::Handle;

    let _saves = SAVES.lock().await;
    let (site, cookies, _dir) = crate::login::switching::tests::switched_admin().await;
    let jar = crate::login::cookies([cookies.as_bytes()]);
    let approve = BTreeSet::from(["hooks".to_string(), "limits".to_string()]);
    tokio::task::spawn_blocking(move || {
        let mut reads = crate::login::LoginReads::new(&site, Handle::current(), crate::now());
        let items = (&approve, &BTreeSet::new());
        reads.act_as(3, Vec::new());
        assert_eq!(
            logged(("plugin", "x"), &reads, items),
            "plugin x: permissions decided by user 3: approved hooks, limits; refused none"
        );
        let (user, token) = reads.current_user(&jar, false).unwrap();
        reads.act_as(user, token);
        assert_eq!(
            logged(("theme", "y"), &reads, items),
            "theme y: permissions decided by user 1 \"admin\", switched from user 710 \"second\": approved hooks, limits; refused none"
        );
    })
    .await
    .unwrap();
}

const PAGE_ITEM: &str = "templates.pages:ext_shop_page";

/// Runs `sql` on the scratch database and reloads the site over it.
async fn changed(site: &Arc<crate::Site>, sql: &str) -> Arc<crate::Site> {
    let config = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::run_sql(&config, sql.to_string())
        .await
        .unwrap();
    hyscribe_db::cache::flush(&config);
    Arc::new(site.reloaded().await.unwrap())
}

/// A page's permission names the page its option holds, by title, or says
/// none is chosen; approving binds the page the form showed, a page that
/// changed since is a new approval that asks for the password, a form that
/// showed another page is refused, and what was approved stays bound to its
/// page.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_is_approved_as_the_form_shows_it() {
    let _saves = SAVES.lock().await;
    let (site, cookies, plugins, _dir) = served().await;
    let shop = include_str!("../../../../../reference/plugins/templates.sql");
    let option = |value: &str| {
        format!(
            "DELETE FROM wp_options WHERE option_name = 'ext_shop_page'; \
             INSERT INTO wp_options (option_name, option_value, autoload) \
             VALUES ('ext_shop_page', '{value}', 'auto')"
        )
    };
    let site = changed(&site, &format!("{shop}\n{}", option("7502"))).await;
    let sha = found(&plugins).sha256;
    let all = items::of(&found(&plugins).manifest);
    let approve: Vec<&str> = all.iter().map(String::as_str).collect();
    let field = page_field(PAGE_ITEM);
    // Shown holding the shop, unchecked, with the page it will bind.
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains(&format!(
            "value=\"{PAGE_ITEM}\" {} Shop (page 7502), the page the option ext_shop_page holds now</label><input type=\"hidden\" name=\"page[{PAGE_ITEM}]\" value=\"7502\" />",
            "/>"
        )),
        "{page}"
    );
    // A form that showed no page, or another, is refused.
    let showed_none = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let page =
        page_of(send(&site, "POST", SCREEN, &cookies, Some((FORM, &showed_none))).await).await;
    assert!(
        page.contains("holds another page than the form showed"),
        "{page}"
    );
    assert!(decisions::bound(&found(&plugins)).is_empty());
    // Approved as shown, it binds the shop.
    let shown = showed_none.replace(&format!("{field}=0"), &format!("{field}=7502"));
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &shown))).await;
    assert_eq!(response.status(), 302);
    let bound = decisions::bound(&found(&plugins));
    assert_eq!(
        bound,
        std::collections::BTreeMap::from([("ext_shop_page".to_string(), 7502)])
    );
    // As long as the option holds it, the approval stands, checked.
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains(&format!(
            "value=\"{PAGE_ITEM}\" checked='checked' /> Shop (page 7502)"
        )),
        "{page}"
    );
    assert!(
        !page.contains("The page changed since you approved it"),
        "{page}"
    );
    // The extension moves its option to the cart: the screen shows the
    // approval as changed and unchecked.
    let site = changed(&site, &option("7503")).await;
    let page = page_of(send(&site, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains("Cart (page 7503), the page the option ext_shop_page holds now"),
        "{page}"
    );
    assert!(
        page.contains("The page changed since you approved it: approve it again"),
        "{page}"
    );
    assert!(
        !page.contains(&format!("value=\"{PAGE_ITEM}\" checked")),
        "{page}"
    );
    // Saving the form as it was shown before keeps nothing for the cart.
    let old = body(&site, &cookies, (&approve, &sha, PASSWORD)).await;
    let old = old.replace(&format!("{field}=0"), &format!("{field}=7502"));
    let page = page_of(send(&site, "POST", SCREEN, &cookies, Some((FORM, &old))).await).await;
    assert!(
        page.contains("holds another page than the form showed"),
        "{page}"
    );
    assert_eq!(decisions::bound(&found(&plugins))["ext_shop_page"], 7502);
    // Approving the cart needs the password, then binds it.
    let cart = old.replace(&format!("{field}=7502"), &format!("{field}=7503"));
    let wrong = cart.replace(&format!("pwd={PASSWORD}"), "pwd=wrong");
    let page = page_of(send(&site, "POST", SCREEN, &cookies, Some((FORM, &wrong))).await).await;
    assert!(page.contains("the password is not yours"), "{page}");
    assert_eq!(decisions::bound(&found(&plugins))["ext_shop_page"], 7502);
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &cart))).await;
    assert_eq!(response.status(), 302);
    assert_eq!(decisions::bound(&found(&plugins))["ext_shop_page"], 7503);
    // Saving what is bound again, with the page unchanged, needs no password.
    let again = cart.replace(&format!("pwd={PASSWORD}"), "pwd=");
    let response = send(&site, "POST", SCREEN, &cookies, Some((FORM, &again))).await;
    assert_eq!(response.status(), 302);
    // No page chosen, or a value that is no published page, is said so.
    let none = changed(
        &site,
        "DELETE FROM wp_options WHERE option_name = 'ext_shop_page'",
    )
    .await;
    let page = page_of(send(&none, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains("no page is chosen: the option ext_shop_page holds none"),
        "{page}"
    );
    assert!(
        page.contains("The page changed since you approved it: approve it again"),
        "{page}"
    );
    let gone = changed(&site, &option("7504")).await;
    let page = page_of(send(&gone, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains("the option ext_shop_page holds 7504, which is not a published page"),
        "{page}"
    );
    // A draft is no published page.
    let draft = changed(
        &site,
        &format!(
            "{}; UPDATE wp_posts SET post_status = 'draft' WHERE ID = 7503",
            option("7503")
        ),
    )
    .await;
    let page = page_of(send(&draft, "GET", SCREEN, &cookies, None).await).await;
    assert!(
        page.contains("the option ext_shop_page holds 7503, which is not a published page"),
        "{page}"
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
    let sha = found(&plugins).sha256;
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
    // A host to send visitors to comes from its own field, by its own rule.
    let (_, said) = with("&new_redirect_hosts=localhost", PASSWORD, &fewer).await;
    assert!(
        said.contains("localhost is not a host name") && said.contains("at least two"),
        "{said}"
    );
    let (_, said) = with("&new_redirect_hosts=files.example", "wrong", &fewer).await;
    assert!(said.contains("the password is not yours"), "{said}");
    let (status, _) = with("&new_redirect_hosts=Files.example", PASSWORD, &fewer).await;
    assert_eq!(status, 302);
    let redirect = "http.redirect_hosts:files.example";
    let hosts = decisions::named_hosts(&found(&plugins));
    assert_eq!(hosts[redirect].decision, decisions::Decision::Approve);
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(page.contains(&format!(
        "value=\"{redirect}\" checked='checked' /> files.example</label>"
    )));
    let (status, _) = with("", "", &fewer).await;
    assert_eq!(status, 302);
    let hosts = decisions::named_hosts(&found(&plugins));
    assert_eq!(hosts[redirect].decision, decisions::Decision::Refuse);
    // The most hosts, counting those named already: three are, so sixty-one
    // more make exactly the most, and one more past them is refused.
    let named_already = decisions::named_hosts(&found(&plugins)).len();
    assert_eq!(named_already, 3);
    let fits: Vec<String> = (0..61).map(|n| format!("g{n}.example")).collect();
    let (status, to) = with(&fits.join("%0A"), PASSWORD, &approve).await;
    assert_eq!(status, 302, "{to}");
    assert_eq!(decisions::named_hosts(&found(&plugins)).len(), 64);
    let (_, said) = with("one-more.example", PASSWORD, &approve).await;
    assert!(
        said.contains("no more than 64 hosts may be named"),
        "{said}"
    );
    assert_eq!(decisions::named_hosts(&found(&plugins)).len(), 64);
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
    std::fs::write(
        &manifest,
        text.replacen("\ndynamic = true\nredirect_dynamic = true\n", "\n", 1),
    )
    .unwrap();
    let site = Arc::new(site.reloaded().await.unwrap());
    let page = page_of(send(&site, "GET", &screen, &cookies, None).await).await;
    assert!(!page.contains("new_hosts"), "{page}");
    assert!(!page.contains("new_redirect_hosts"), "{page}");
    let sha = found(&plugins).sha256;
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

/// A site that runs no extensions has none whose permissions to decide.
#[tokio::test(flavor = "multi_thread")]
async fn a_site_without_extensions_has_none_to_decide() {
    let site = crate::tests::oracle_site().await;
    tokio::task::block_in_place(|| {
        let handle = tokio::runtime::Handle::current();
        let reads = crate::login::LoginReads::new(&site, handle, crate::now());
        let admin = Admin::new(&reads, &site, hyscribe_model::User::default());
        for whose in [Whose::Plugin(FILE.into()), Whose::Theme("ext".into())] {
            assert!(super::found(&admin, &whose).is_none());
        }
    });
}
