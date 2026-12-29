// SPDX-License-Identifier: AGPL-3.0-or-later

//! These tests write to the scratch database of the default install
//! fixture: start it with `reference/default-install/db.sh up`.

use std::sync::Arc;

use axum::body::Body;
use hyscribe_auth::cookie::parse_auth_cookie;
use hyscribe_config::{Database, Mode};
use hyscribe_model::UserField;
use hyscribe_model::hooks::{self, Dispatch};
use hyscribe_phpser::{Key, urldecode};
use hyscribe_testkit::writes::{load_default_install, run_sql};
use tokio::runtime::Handle;
use tower::ServiceExt;

use super::*;
use crate::admin::tests::{SAVES, nonce_of, salted};
use crate::login::tests::{Reply, all};
use crate::{Site, live, now};

/// The users of `reference/rest/users.sql` and six more: a second
/// administrator, who edits users as a subscriber, who holds two roles, who
/// holds a capability no role names, who holds nothing, and one with a line
/// break in the login.
const MORE: &str = "INSERT INTO wp_users (ID, user_login, user_pass, user_nicename, user_email, user_registered, display_name)
  SELECT n.id, n.login, u.user_pass, n.nice, CONCAT(n.nice, '@example.test'), '2026-11-01 00:00:00', n.nice FROM wp_users u JOIN (
    SELECT 710 id, 'second' login, 'second' nice UNION ALL SELECT 711, 'helper', 'helper'
    UNION ALL SELECT 712, 'double', 'double' UNION ALL SELECT 713, 'special', 'special'
    UNION ALL SELECT 714, 'nothing', 'nothing' UNION ALL SELECT 715, CONCAT('two', CHAR(10), 'lines'), 'lines') n WHERE u.ID = 1;
INSERT INTO wp_usermeta (user_id, meta_key, meta_value) VALUES
  (710, 'wp_capabilities', 'a:1:{s:13:\"administrator\";b:1;}'),
  (711, 'wp_capabilities', 'a:3:{s:10:\"subscriber\";b:1;s:10:\"edit_users\";b:1;s:10:\"list_users\";b:1;}'),
  (712, 'wp_capabilities', 'a:2:{s:10:\"subscriber\";b:1;s:6:\"editor\";b:1;}'),
  (713, 'wp_capabilities', 'a:2:{s:10:\"subscriber\";b:1;s:9:\"ext_vault\";b:1;}'),
  (715, 'wp_capabilities', 'a:1:{s:10:\"subscriber\";b:1;}'),
  (704, 'show_admin_bar_front', 'false');";

const ADMIN: u64 = 1;
const EDITOR: u64 = 701;
const SUBSCRIBER: u64 = 704;
const SECOND: u64 = 710;
const HELPER: u64 = 711;

/// A site with user switching on, in primary mode over the scratch
/// database.
struct Office {
    site: Arc<Site>,
    db: Database,
    dir: tempfile::TempDir,
}

async fn office() -> Office {
    office_at("http://127.0.0.1:8081").await
}

/// The second administrator acting as the first, with their hs-admin cookies.
pub(crate) async fn switched_admin() -> (Site, String, tempfile::TempDir) {
    let office = office().await;
    let mut browser = office.login("second", false).await;
    let reply = browser.switch(&office, SECOND, ADMIN).await;
    assert_eq!(reply.status, StatusCode::FOUND);
    let site = office.site.reloaded().await.unwrap();
    (site, browser.sent("/hs-admin/"), office.dir)
}

async fn office_at(url: &str) -> Office {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    load_default_install(&db).await.unwrap();
    let users = include_str!("../../../../../reference/rest/users.sql");
    run_sql(&db, format!("{users}{MORE}")).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let site = site_at(&db, url, dir.path())
        .await
        .with_user_switching(true);
    let site = Arc::new(site);
    Office { site, db, dir }
}

async fn site_at(db: &Database, url: &str, sessions: &std::path::Path) -> Site {
    let read = hyscribe_db::Db::connect(db).await.unwrap();
    let url = Some(url.to_string());
    let site = Site::load(read, url.clone(), url).await.unwrap();
    let writer = hyscribe_db::Writer::open(db, Mode::Primary).await.unwrap();
    salted(site)
        .with_writer(writer)
        .with_sessions(Sessions::new(sessions))
}

impl Office {
    async fn sql(&self, sql: &str) {
        run_sql(&self.db, sql.into()).await.unwrap();
    }

    /// The site as it is with switching set to `on`.
    async fn turned(&self, on: bool) -> Office {
        let site = site_at(&self.db, "http://127.0.0.1:8081", self.dir.path()).await;
        Office {
            site: Arc::new(site.with_user_switching(on)),
            db: self.db.clone(),
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn sessions(&self, user: u64) -> usize {
        let sessions = self.site.sessions.as_ref().unwrap();
        sessions.count(user, now())
    }

    /// The lines logged since the last look.
    fn logged(&self) -> Vec<String> {
        std::mem::take(&mut *self.site.switches.lock().unwrap())
    }

    async fn login(&self, login: &str, remember: bool) -> Browser {
        let mut browser = Browser::default();
        let remember = if remember { "&rememberme=forever" } else { "" };
        let form = format!("log={login}&pwd=reference-only-password{remember}");
        let reply = browser.post(self, "/hs-login", &form).await;
        assert_eq!(reply.status, StatusCode::FOUND, "{login}");
        browser
    }

    /// An administrator's browser, switched to `user`.
    async fn switched(&self, user: u64) -> Browser {
        let mut browser = self.login("admin", false).await;
        let reply = browser.switch(self, ADMIN, user).await;
        assert_eq!(reply.status, StatusCode::FOUND);
        assert_eq!(self.logged().len(), 1);
        browser
    }
}

/// A browser: each cookie's name, value and path.
#[derive(Clone, Default)]
struct Browser(Vec<(String, String, String)>);

impl Browser {
    async fn get(&mut self, office: &Office, uri: &str) -> Reply {
        self.ask(office, "GET", uri, "", &[]).await
    }

    async fn post(&mut self, office: &Office, uri: &str, form: &str) -> Reply {
        self.ask(office, "POST", uri, form, &[]).await
    }

    async fn ask(
        &mut self,
        office: &Office,
        method: &str,
        uri: &str,
        form: &str,
        headers: &[(&str, &str)],
    ) -> Reply {
        let mut request = axum::http::Request::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, "127.0.0.1:8081")
            .header(header::USER_AGENT, "Agent/1.0")
            .header(header::COOKIE, self.sent(uri))
            .extension(crate::Peer([192, 0, 2, 5].into()));
        if method == "POST" {
            request = request.header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let request = request.body(Body::from(form.to_string())).unwrap();
        let app = live(Arc::clone(&office.site));
        let response = app.oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = axum::body::to_bytes(response.into_body(), usize::MAX);
        let body = String::from_utf8_lossy(&body.await.unwrap()).into_owned();
        for cookie in all(&headers, header::SET_COOKIE) {
            self.keep(&cookie);
        }
        Reply {
            status,
            headers,
            body,
        }
    }

    fn sent(&self, uri: &str) -> String {
        let sent = self.0.iter().filter(|(_, _, path)| uri.starts_with(path));
        let sent: Vec<String> = sent
            .map(|(name, value, _)| format!("{name}={value}"))
            .collect();
        sent.join("; ")
    }

    fn keep(&mut self, cookie: &str) {
        let (pair, rest) = cookie.split_once(';').unwrap();
        let (name, value) = pair.split_once('=').unwrap();
        let path = rest
            .split("path=")
            .nth(1)
            .unwrap()
            .split(';')
            .next()
            .unwrap();
        self.0
            .retain(|(known, _, at)| (known.as_str(), at.as_str()) != (name, path));
        if !rest.contains("Max-Age=0") {
            self.0.push((name.into(), value.into(), path.into()));
        }
    }

    /// The value of the cookie whose name begins with `prefix`.
    fn cookie(&self, prefix: &str) -> Option<String> {
        let found = self.0.iter().find(|(name, ..)| name.starts_with(prefix));
        found.map(|(_, value, _)| value.clone())
    }

    fn back(&self) -> Option<String> {
        self.cookie("hyscribe_switch_back_")
    }

    async fn nonce(&self, office: &Office, user: u64, action: &str) -> String {
        nonce_of(&office.site, &self.sent("/hs-admin"), user, action).await
    }

    /// `user`, whom this browser logs in, asking to switch to `target`.
    async fn switch(&mut self, office: &Office, user: u64, target: u64) -> Reply {
        let nonce = self
            .nonce(office, user, &format!("switch_to_user_{target}"))
            .await;
        let uri = format!("/hs-login?action=switch_to_user&user_id={target}&_wpnonce={nonce}");
        self.get(office, &uri).await
    }

    /// `user`, whom this browser logs in, asking to be `person` again.
    async fn switch_back(&mut self, office: &Office, user: u64, person: u64) -> Reply {
        let nonce = self
            .nonce(office, user, &format!("switch_to_olduser_{person}"))
            .await;
        let uri = format!("/hs-login?action=switch_to_olduser&_wpnonce={nonce}");
        self.get(office, &uri).await
    }

    /// Whom hs-admin and the front end take this browser for.
    async fn who(&self, office: &Office) -> Option<String> {
        let profile = self.clone().get(office, "/hs-admin/profile").await;
        let front = self.clone().get(office, "/").await;
        let login = |page: &str| {
            let at = page.split_once("<span class='username'")?.1;
            Some(at.split_once('>')?.1.split_once('<')?.0.to_string())
        };
        let found = login(&profile.body);
        if let Some(found) = &found {
            // The toolbar there is a matter of the user's own taste.
            assert!(login(&front.body).is_none_or(|front| front == *found));
        } else {
            assert_eq!(profile.status, StatusCode::FOUND);
            assert!(location(&profile).contains("/hs-login?redirect_to="));
            assert!(!front.body.contains("wp-admin-bar-logout"));
        }
        found
    }
}

fn location(reply: &Reply) -> &str {
    reply
        .headers
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
}

/// A refusal says nothing but that it is one, sets no login, and leaves no
/// session behind.
fn assert_refused(reply: &Reply, what: &str) {
    assert_eq!(reply.status, StatusCode::FORBIDDEN, "{what}");
    assert!(reply.body.contains(REFUSED), "{what}");
    let set = all(&reply.headers, header::SET_COOKIE);
    assert!(
        set.iter().all(|c| c.starts_with("hyscribe_test_cookie=")),
        "{set:?}"
    );
}

/// The address of the link whose text begins with `text`.
fn link<'a>(page: &'a str, text: &str) -> Option<String> {
    let (before, _) = page.split_once(&format!(">{text}"))?;
    let tag: &'a str = before.rsplit_once("<a ")?.1;
    let (_, href) = tag.split_once("href=")?;
    let quote = href.chars().next()?;
    let href = href.get(1..)?.split_once(quote)?.0;
    let href = href.replace("&amp;", "&").replace("&#038;", "&");
    href.strip_prefix("http://127.0.0.1:8081")
        .map(str::to_string)
}

/// An administrator follows "Switch To" from the Users list, works as the
/// subscriber, and comes back from the front end's toolbar, though the
/// subscriber turned that off. Both are logged; no token is.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_switches_and_comes_back() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.login("admin", true).await;
    let own = browser.clone();
    let list = browser.get(&office, "/hs-admin/users?s=subscriber").await;
    let to = link(&list.body, "Switch To").expect("a link");
    assert!(
        to.starts_with("/hs-login?action=switch_to_user&user_id=704&_wpnonce="),
        "{to}"
    );
    let edit = browser
        .get(&office, "/hs-admin/user-edit?user_id=704")
        .await;
    assert_eq!(link(&edit.body, "Switch To"), Some(to.clone()));
    let mine = browser.get(&office, "/hs-admin/users?s=admin").await;
    assert_eq!(link(&mine.body, "Switch To"), None);
    let hash = md5_of_the_site();
    let switched = browser.get(&office, &to).await;
    assert_eq!(switched.status, StatusCode::FOUND);
    assert_eq!(location(&switched), "http://127.0.0.1:8081/hs-admin/");
    let set = all(&switched.headers, header::SET_COOKIE);
    let back = set.last().unwrap();
    assert!(
        back.starts_with(&format!("hyscribe_switch_back_{hash}=admin%7C")),
        "{back}"
    );
    assert!(
        back.ends_with("; path=/hs-login; HttpOnly; SameSite=Lax"),
        "{back}"
    );
    assert!(back.contains("; expires=") && !back.contains("secure"));
    assert_eq!(browser.who(&office).await.as_deref(), Some("subscriber"));
    let front = browser.get(&office, "/").await;
    let from = link(&front.body, "Switch back to admin (admin)").expect("a link");
    let screen = browser.get(&office, "/hs-admin/profile").await;
    assert!(screen.body.contains("You are acting as subscriber."));
    assert_eq!(
        link(&screen.body, "Switch back to admin (admin)"),
        Some(from.clone())
    );
    let returned = browser.get(&office, &from).await;
    assert_eq!(returned.status, StatusCode::FOUND);
    assert_eq!(location(&returned), "http://127.0.0.1:8081/hs-admin/users");
    assert_eq!(browser.who(&office).await.as_deref(), Some("admin"));
    let set = all(&returned.headers, header::SET_COOKIE);
    assert!(
        set.iter()
            .any(|c| c.starts_with("hyscribe_logged_in_") && c.contains("; expires="))
    );
    assert_eq!(browser.back(), None);
    assert_eq!(
        (office.sessions(ADMIN), office.sessions(SUBSCRIBER)),
        (1, 0)
    );
    // The token before the switch is over.
    assert_eq!(own.who(&office).await, None);
    let lines = office.logged();
    let told = |line: &str, what: &str| {
        let (time, rest) = line.split_once(' ').unwrap();
        assert!(time.ends_with("+00:00") && time.starts_with("20"), "{line}");
        assert_eq!(
            rest,
            format!(
                "user switching: {what}: user 1 \"admin\", other user 704 \"subscriber\", from 192.0.2.5"
            )
        );
    };
    assert_eq!(lines.len(), 2);
    told(&lines[0], "switched");
    told(&lines[1], "switched back");
}

fn md5_of_the_site() -> String {
    hyscribe_phpser::md5(b"http://127.0.0.1:8081")
}

/// Off, the actions are ones the login screen does not know, no link is
/// shown, and shadow mode is as good as off.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_there_unless_it_is_on() {
    let _saves = SAVES.lock().await;
    let on = office().await;
    let off = on.turned(false).await;
    let mut browser = on.login("admin", false).await;
    let nonce = browser.nonce(&on, ADMIN, "switch_to_user_704").await;
    for screen in ["/hs-admin/users", "/hs-admin/user-edit?user_id=704"] {
        assert!(browser.get(&on, screen).await.body.contains("Switch To"));
        assert!(!browser.get(&off, screen).await.body.contains("Switch To"));
    }
    let mut shadow = Arc::try_unwrap(on.turned(true).await.site).ok().unwrap();
    shadow.sessions = None;
    let shadow = Office {
        site: Arc::new(shadow),
        db: on.db.clone(),
        dir: tempfile::tempdir().unwrap(),
    };
    for (action, office) in [
        ("switch_to_user", &off),
        ("switch_to_olduser", &off),
        ("switch_to_user", &shadow),
    ] {
        let uri = |action| format!("/hs-login?action={action}&user_id=704&_wpnonce={nonce}");
        let ours = browser.clone().get(office, &uri(action)).await;
        let unknown = browser.clone().get(office, &uri("nobodyknows")).await;
        assert_eq!(
            (ours.status, ours.body),
            (unknown.status, unknown.body),
            "{action}"
        );
    }
    assert_eq!(on.sessions(SUBSCRIBER), 0);
    assert!(off.logged().is_empty() && shadow.logged().is_empty());
    // Another action is the login screen's with switching on too.
    let lost = browser.get(&on, "/hs-login?action=lostpassword").await;
    assert_eq!(lost.status, StatusCode::OK);
}

/// Every switch that may not be is refused alike, and the log says why.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_is_refused_unless_all_allows_it() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mine = "the user may do what they may not";
    for (login, user, target, why) in [
        ("admin", ADMIN, ADMIN, "it is their own account"),
        ("admin", ADMIN, 999, "there is no such user"),
        ("admin", ADMIN, 0, "there is no such user"),
        ("editor", EDITOR, SUBSCRIBER, "they may not edit the user"),
        ("helper", HELPER, ADMIN, mine),
        ("helper", HELPER, EDITOR, mine),
        ("helper", HELPER, 712, mine),
        ("admin", ADMIN, 713, mine),
    ] {
        let mut browser = office.login(login, false).await;
        let what = format!("{login} to {target}");
        assert_refused(&browser.switch(&office, user, target).await, &what);
        let lines = office.logged();
        assert_eq!(lines.len(), 1, "{what}");
        assert!(
            lines[0].contains(&format!(" refused, {why}: user {user} ")),
            "{lines:?}"
        );
        assert_eq!(browser.who(&office).await.as_deref(), Some(login));
        let list = browser.get(&office, "/hs-admin/users").await;
        let link = format!("user_id={target}&amp;_wpnonce=");
        assert!(
            !list.body.contains(&format!("switch_to_user&amp;{link}")),
            "{what}"
        );
    }
    assert!(office.sessions(712) + office.sessions(713) == 0);
    for (login, user, target) in [
        ("admin", ADMIN, SECOND),
        ("admin", ADMIN, 712),
        ("helper", HELPER, SUBSCRIBER),
    ] {
        let mut browser = office.login(login, false).await;
        let reply = browser.switch(&office, user, target).await;
        assert_eq!(reply.status, StatusCode::FOUND, "{login} to {target}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn copying_the_role_does_not_make_an_administrator() {
    use hyscribe_write::roles::add_role_from;
    use hyscribe_write::users::set_role;

    let _saves = SAVES.lock().await;
    let office = office().await;
    let switched = office.switched(SECOND).await;
    let mut write = office.site.writer.as_ref().unwrap().begin().await.unwrap();
    let copied = add_role_from(&mut write, "copy", "Copy", "administrator", None);
    assert!(copied.await.unwrap());
    set_role(&mut write, ADMIN, b"copy").await.unwrap();
    write.commit().await.unwrap();
    hyscribe_db::cache::flush(&office.db);
    let site = office.turned(true).await;
    assert_eq!(switched.who(&site).await, None);
    let mut browser = site.login("admin", false).await;
    let refused = browser.switch(&site, ADMIN, SECOND).await;
    assert_refused(&refused, "a copy of administrator");
    assert!(site.logged()[0].contains("the user may do what they may not"));
    let allowed = browser.switch(&site, ADMIN, EDITOR).await;
    assert_eq!(allowed.status, StatusCode::FOUND);
}

/// The nonce is of the action, the target and the session; without a
/// session there is no switch, whatever else a request carries.
#[tokio::test(flavor = "multi_thread")]
async fn a_link_works_for_its_target_and_session_only() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.login("admin", false).await;
    let other = office.login("admin", false).await;
    let to = |nonce: &str| format!("/hs-login?action=switch_to_user&user_id=704&_wpnonce={nonce}");
    let nonces = [
        String::new(),
        "0123456789".into(),
        browser.nonce(&office, ADMIN, "switch_to_user_703").await,
        browser.nonce(&office, ADMIN, "switch_to_olduser_704").await,
        other.nonce(&office, ADMIN, "switch_to_user_704").await,
    ];
    for nonce in nonces {
        assert_refused(&browser.get(&office, &to(&nonce)).await, &nonce);
        assert!(office.logged()[0].contains("refused, the link expired or is not theirs"));
    }
    let bare = "/hs-login?action=switch_to_user&user_id=704";
    assert_refused(&browser.get(&office, bare).await, "no nonce");
    let back = "/hs-login?action=switch_to_olduser&_wpnonce=";
    assert_refused(&browser.get(&office, back).await, "back from nowhere");
    let lines = office.logged();
    assert!(lines[1].contains("refused, they are not switched, or no longer: user 1 \"admin\", other user 0 (no such user)"), "{lines:?}");
    // The visitor's own nonce, and a password or key in the headers.
    let good = to(&browser.nonce(&office, ADMIN, "switch_to_user_704").await);
    let site = Arc::clone(&office.site);
    let handle = Handle::current();
    let visitor = tokio::task::spawn_blocking(move || {
        LoginSite::nonce(&LoginReads::new(&site, handle, now()), "switch_to_user_704")
    });
    let visitor = to(&visitor.await.unwrap());
    let basic = "Basic YWRtaW46cmVmZXJlbmNlLW9ubHktcGFzc3dvcmQ=";
    for uri in [&good, &visitor] {
        for headers in [&[][..], &[("authorization", basic)]] {
            let mut nobody = Browser::default();
            let reply = nobody.ask(&office, "GET", uri, "", headers).await;
            assert_refused(&reply, uri);
        }
    }
    assert!(office.logged().is_empty());
    assert_eq!(office.sessions(SUBSCRIBER), 0);
    // As a form too.
    let form = good.split_once('?').unwrap().1;
    let reply = browser.post(&office, "/hs-login", form).await;
    assert_eq!(reply.status, StatusCode::FOUND);
}

/// A switched person switches back before they switch again, and is offered
/// no other switch.
#[tokio::test(flavor = "multi_thread")]
async fn a_switched_session_does_not_switch() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SECOND).await;
    let list = browser.get(&office, "/hs-admin/users").await;
    assert!(list.body.contains("user-704") && !list.body.contains("Switch To"));
    for target in [SUBSCRIBER, ADMIN] {
        let reply = browser.switch(&office, SECOND, target).await;
        assert_refused(&reply, "a second switch");
        let lines = office.logged();
        assert!(lines[0].contains("refused, they are switched already: user 710 "));
        assert!(lines[0].contains(&format!("other user {target} ")));
        assert!(lines[0].contains("switched from user 1 \"admin\""));
    }
    let expired = "/hs-login?action=switch_to_user&user_id=704";
    assert_refused(&browser.get(&office, expired).await, "missing nonce");
    assert!(office.logged()[0].contains("switched from user 1 \"admin\""));
    assert_eq!(browser.who(&office).await.as_deref(), Some("second"));
}

/// Refuses `edit_user`, or takes `read` from the administrator.
struct Refuses(&'static str);

impl Dispatch for Refuses {
    fn attached(&self, hook: &str) -> bool {
        hook == self.0
    }
    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        let refused = Value::String(b"do_not_allow".to_vec());
        if self.0 == "map_meta_cap" {
            let edits = args[0].as_bytes() == Some(b"edit_user");
            return if edits {
                Value::Array(vec![(Key::Int(0), refused)])
            } else {
                value
            };
        }
        let theirs = args[1].get_str("1").map(Value::to_int) == Some(1);
        let mut all = value.as_array().unwrap().to_vec();
        all.retain(|(cap, _)| !theirs || *cap != Key::String(b"read".to_vec()));
        Value::Array(all)
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// An extension's refusal counts: of the edit, and of a capability the
/// target has.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_filters_refuse_a_switch() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.login("admin", false).await;
    for (hook, why) in [
        ("map_meta_cap", "they may not edit the user"),
        ("user_has_cap", "the user may do what they may not"),
    ] {
        let dispatch: Arc<dyn Dispatch> = Arc::new(Refuses(hook));
        let reply = browser.switch(&office, ADMIN, SUBSCRIBER);
        let reply = hooks::within(Some(dispatch), reply).await;
        assert_refused(&reply, hook);
        assert!(office.logged()[0].contains(why), "{hook}");
    }
}

/// An extension that no longer lets the person edit the user ends the
/// switch at the next request.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_refusal_ends_a_switch() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let browser = office.switched(SUBSCRIBER).await;
    let dispatch: Arc<dyn Dispatch> = Arc::new(Refuses("map_meta_cap"));
    let who = hooks::within(Some(dispatch), browser.who(&office)).await;
    assert_eq!(who, None);
    assert_eq!(browser.who(&office).await.as_deref(), Some("subscriber"));
}

/// Of two switches from one session, the first to come back gives that
/// session a new token, and the other ends with the old one.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_switches_from_one_session_one_comes_back() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut one = office.login("admin", false).await;
    let mut two = one.clone();
    for (browser, target) in [(&mut one, SUBSCRIBER), (&mut two, EDITOR)] {
        let reply = browser.switch(&office, ADMIN, target).await;
        assert_eq!(reply.status, StatusCode::FOUND);
    }
    let back = one.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_eq!(back.status, StatusCode::FOUND);
    let back = two.switch_back(&office, EDITOR, ADMIN).await;
    assert_refused(&back, "the second return");
    assert_eq!(two.who(&office).await, None);
    assert_eq!(one.who(&office).await.as_deref(), Some("admin"));
}

/// The user logged out everywhere takes the switched session with it, and
/// with it the way back; the person's own session is untouched.
#[tokio::test(flavor = "multi_thread")]
async fn the_user_logged_out_everywhere_ends_a_switch() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SUBSCRIBER).await;
    let sessions = office.site.sessions.as_ref().unwrap();
    sessions.destroy_all(SUBSCRIBER).unwrap();
    let back = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_refused(&back, "after the user's logout");
    assert_eq!(browser.who(&office).await, None);
    assert_eq!(office.sessions(ADMIN), 1);
}

/// Switched off, a cookie back and its link are the login screen's to
/// ignore: nobody is let in and no session changes.
#[tokio::test(flavor = "multi_thread")]
async fn the_way_back_is_gone_once_switching_is_off() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SUBSCRIBER).await;
    assert!(browser.back().is_some());
    let off = office.turned(false).await;
    let reply = browser.switch_back(&off, SUBSCRIBER, ADMIN).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(reply.body.contains("id=\"loginform\""));
    let set = all(&reply.headers, header::SET_COOKIE);
    assert!(
        set.iter().all(|c| !c.starts_with("hyscribe_logged_in_")),
        "{set:?}"
    );
    assert_eq!(browser.who(&off).await, None);
    assert_eq!(
        (office.sessions(ADMIN), office.sessions(SUBSCRIBER)),
        (1, 1)
    );
}

/// A switched person's page, its way back on it, is never kept for the next
/// visitor, nor a visitor's page shown to them.
#[tokio::test(flavor = "multi_thread")]
async fn a_switched_person_s_page_is_not_cached() {
    let _saves = SAVES.lock().await;
    let mut office = office().await;
    let cache = tempfile::tempdir().unwrap();
    let on = hyscribe_config::PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 30,
        cdn_ttl: None,
    };
    let site = Arc::try_unwrap(office.site).ok().unwrap();
    office.site = Arc::new(site.with_page_cache_in(cache.path(), on).unwrap());
    let mut browser = office.switched(SUBSCRIBER).await;
    for _ in 0..2 {
        let theirs = browser.get(&office, "/").await;
        assert!(theirs.body.contains("Switch back to admin"));
        let visitor = Browser::default().get(&office, "/").await;
        assert_eq!(visitor.status, StatusCode::OK);
        assert!(!visitor.body.contains("Switch back"));
    }
}

/// The hooks a switch and a return fire are told who, never a token.
#[tokio::test(flavor = "multi_thread")]
async fn the_hooks_of_a_switch_are_handed_no_token() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.login("admin", false).await;
    let recorder = hyscribe_testkit::hooks::Recorder::new(
        &[
            ("clear_auth_cookie", Value::Null),
            ("set_auth_cookie", Value::Null),
            ("switch_to_user", Value::Null),
            ("switch_back_user", Value::Null),
        ],
        &[],
    );
    let dispatch = || Some(recorder.clone() as Arc<dyn Dispatch>);
    hooks::within(dispatch(), browser.switch(&office, ADMIN, SUBSCRIBER)).await;
    hooks::within(dispatch(), browser.switch_back(&office, SUBSCRIBER, ADMIN)).await;
    let fired = recorder.fired();
    assert!(fired.iter().all(|(hook, ..)| hook != "wp_login"));
    let fired: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook.contains("cookie") || hook.contains("switch_"))
        .collect();
    let named: Vec<&str> = fired.iter().map(|fired| fired.0.as_str()).collect();
    let set = [
        "clear_auth_cookie",
        "set_auth_cookie",
        "set_logged_in_cookie",
    ];
    let expected = [
        &set[..],
        &["switch_to_user"],
        &set[..],
        &["switch_back_user"],
    ];
    assert_eq!(named, expected.concat());
    let none = || Value::String(Vec::new());
    let (person, target) = (Value::Int(1), Value::Int(704));
    assert_eq!(fired[3].2, [target.clone(), person.clone(), none(), none()]);
    assert_eq!(fired[7].2, [person, target, none(), none()]);
    for at in [1, 2, 5, 6] {
        let args = &fired[at].2;
        assert_eq!((&args[0], args.last()), (&none(), Some(&none())));
    }
}

/// The way back closes and the switched session ends with whatever would
/// have ended the person's own: they log in again.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_ends_with_the_person_s_own_session() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let subscriber = "a:1:{s:10:\"subscriber\";b:1;}";
    let caps = |user: u64, caps: &str| {
        format!(
            "UPDATE wp_usermeta SET meta_value = '{caps}' WHERE user_id = {user} AND meta_key = 'wp_capabilities'"
        )
    };
    let admin = "a:1:{s:13:\"administrator\";b:1;}";
    let changed = "UPDATE wp_users SET user_pass = CONCAT(user_pass, 'x') WHERE ID = 1";
    let restored = "UPDATE wp_users SET user_pass = (SELECT p FROM (SELECT user_pass p FROM wp_users WHERE ID = 701) u) WHERE ID = 1";
    let moved = "UPDATE wp_users SET ID = 9999 WHERE ID = 1";
    let moved_back = "UPDATE wp_users SET ID = 1 WHERE ID = 9999";
    for (what, end, undo) in [
        (
            "a changed password",
            changed.to_string(),
            restored.to_string(),
        ),
        ("a deleted account", moved.into(), moved_back.into()),
        (
            "a lowered role",
            caps(ADMIN, subscriber),
            caps(ADMIN, admin),
        ),
        (
            "a role that edits no users",
            caps(ADMIN, "a:1:{s:6:\"editor\";b:1;}"),
            caps(ADMIN, admin),
        ),
        (
            "a raised target",
            caps(
                SUBSCRIBER,
                "a:2:{s:10:\"subscriber\";b:1;s:9:\"ext_vault\";b:1;}",
            ),
            caps(SUBSCRIBER, subscriber),
        ),
        (
            "a deleted target",
            "UPDATE wp_users SET ID = 9999 WHERE ID = 704".into(),
            "UPDATE wp_users SET ID = 704 WHERE ID = 9999".into(),
        ),
    ] {
        let mut browser = office.switched(SUBSCRIBER).await;
        assert_eq!(
            browser.who(&office).await.as_deref(),
            Some("subscriber"),
            "{what}"
        );
        office.sql(&end).await;
        assert_eq!(browser.who(&office).await, None, "{what}");
        let reply = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
        assert_refused(&reply, what);
        office.sql(&undo).await;
    }
    for what in ["an expired session", "an ended session"] {
        let mut browser = office.switched(SUBSCRIBER).await;
        let file = office.dir.path().join(ADMIN.to_string());
        match what {
            "an expired session" => {
                let kept = std::fs::read_to_string(&file).unwrap();
                let past: Vec<&str> = kept.split("expiration\";i:").collect();
                let past = past.join("expiration\";i:-");
                std::fs::write(&file, past).unwrap();
            }
            _ => {
                let sessions = office.site.sessions.as_ref().unwrap();
                sessions.destroy_all(ADMIN).unwrap();
            }
        }
        assert_eq!(browser.who(&office).await, None, "{what}");
        assert_refused(&browser.switch_back(&office, SUBSCRIBER, ADMIN).await, what);
    }
    // Turned off, a switched session lets nobody in.
    let browser = office.switched(SUBSCRIBER).await;
    assert_eq!(browser.who(&office.turned(false).await).await, None);
    assert_eq!(
        browser.who(&office.turned(true).await).await.as_deref(),
        Some("subscriber")
    );
}

/// A person lowered to less than they were, but not below the user they act
/// as, comes back to what they are now.
#[tokio::test(flavor = "multi_thread")]
async fn a_return_is_to_the_rights_of_the_moment() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SUBSCRIBER).await;
    office
        .sql("UPDATE wp_usermeta SET meta_value = 'a:2:{s:10:\"subscriber\";b:1;s:10:\"edit_users\";b:1;}' WHERE user_id = 1 AND meta_key = 'wp_capabilities'")
        .await;
    let returned = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_eq!(returned.status, StatusCode::FOUND);
    assert_eq!(location(&returned), "http://127.0.0.1:8081/hs-admin/");
    assert_eq!(browser.who(&office).await.as_deref(), Some("admin"));
    let users = browser.get(&office, "/hs-admin/options-general").await;
    assert_eq!(users.status, StatusCode::FORBIDDEN);
}

/// The cookies of a switch are worth nothing after the return, and after a
/// logout, which ends the person's own session too.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_can_be_replayed() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SUBSCRIBER).await;
    let mut stolen = browser.clone();
    let returned = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_eq!(returned.status, StatusCode::FOUND);
    assert_refused(
        &stolen.switch_back(&office, SUBSCRIBER, ADMIN).await,
        "after a return",
    );
    assert_eq!(stolen.who(&office).await, None);
    assert_eq!(browser.who(&office).await.as_deref(), Some("admin"));
    office.logged();
    let own = office.login("admin", false).await;
    let mut browser = own.clone();
    browser.switch(&office, ADMIN, SUBSCRIBER).await;
    office.logged();
    let mut stolen = browser.clone();
    let screen = browser.get(&office, "/hs-admin/profile").await;
    let out = link(&screen.body, "Log Out").expect("a link");
    let out = browser.get(&office, &out).await;
    let expired = all(&out.headers, header::SET_COOKIE);
    // Dated a year ago, as `wp_clear_auth_cookie()` dates the login's own.
    let ended = |name: &str| {
        let cookie = expired.iter().find(|c| c.starts_with(name));
        cookie.and_then(|c| c.split_once("=%20; ")).unwrap().1
    };
    let (date, rest) = ended("hyscribe_switch_back_").split_once("; ").unwrap();
    assert!(rest.starts_with("Max-Age=0; path=/hs-login;"), "{rest}");
    assert!(ended("hyscribe_logged_in_").starts_with(date), "{date}");
    assert!(browser.back().is_none() && browser.cookie("hyscribe_logged_in_").is_none());
    let lines = office.logged();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains("logged out while switched: user 1 \"admin\", other user 704 "));
    assert_refused(
        &stolen.switch_back(&office, SUBSCRIBER, ADMIN).await,
        "after a logout",
    );
    assert_eq!(
        (stolen.who(&office).await, own.who(&office).await),
        (None, None)
    );
    // The login screen after it offers no way back.
    let screen = browser
        .get(&office, location(&out).split_once("8081").unwrap().1)
        .await;
    assert!(!screen.body.contains("Switch back"));
}

/// Two browsers switch at once and come back each to its own session; the
/// way back of one is none for the other, for the user's own session, or in
/// place of a login.
#[tokio::test(flavor = "multi_thread")]
async fn a_way_back_is_of_its_own_browser() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let (mut one, mut two) = (
        office.switched(SUBSCRIBER).await,
        office.switched(SUBSCRIBER).await,
    );
    let with = |browser: &Browser, back: Option<String>| {
        let mut browser = browser.clone();
        browser
            .0
            .retain(|(name, ..)| !name.starts_with("hyscribe_switch_back_"));
        let name = format!("hyscribe_switch_back_{}", md5_of_the_site());
        browser
            .0
            .extend(back.map(|back| (name, back, "/hs-login".into())));
        browser
    };
    let over = "refused, their own session is over: user 704 \"subscriber\", other user 1 ";
    let lost = "refused, the browser has no valid cookie back: user 704 ";
    let back = one.back().unwrap();
    let signed_for_another = back.replacen("admin%7C", "second%7C", 1);
    let longer = {
        let value = urldecode(back.as_bytes());
        let expiration = parse_auth_cookie(&value).unwrap().expiration.to_vec();
        let expiration = String::from_utf8(expiration).unwrap();
        back.replacen(&expiration, "99999999999", 1)
    };
    for (given, why) in [
        (two.back(), over),
        (None, lost),
        (Some("admin".into()), lost),
        (Some(signed_for_another), lost),
        (Some(longer), lost),
        (one.cookie("hyscribe_logged_in_"), lost),
    ] {
        let mut mixed = with(&one, given.clone());
        assert_refused(&mixed.switch_back(&office, SUBSCRIBER, ADMIN).await, why);
        let lines = office.logged();
        assert!(lines[0].contains(why), "{given:?} {lines:?}");
    }
    let subscriber = office.login("subscriber", false).await;
    let mut theirs = with(&subscriber, Some(back.clone()));
    let reply = theirs.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_refused(&reply, "the user's own session");
    let page = theirs.get(&office, "/hs-admin/profile").await;
    assert!(!page.body.contains("Switch back") && page.body.contains("name=\"pass1\""));
    // As a login's cookies it is a visitor's.
    let mut forged = subscriber.clone();
    for (_, value, _) in &mut forged.0 {
        *value = back.clone();
    }
    assert_eq!(forged.who(&office).await, None);
    for browser in [&mut one, &mut two] {
        let reply = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
        assert_eq!(reply.status, StatusCode::FOUND);
        assert_eq!(browser.who(&office).await.as_deref(), Some("admin"));
    }
    assert_eq!(subscriber.who(&office).await.as_deref(), Some("subscriber"));
}

/// The nonce of a return is of the switched session and its person.
#[tokio::test(flavor = "multi_thread")]
async fn a_return_needs_its_own_link() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.switched(SUBSCRIBER).await;
    for action in ["switch_to_olduser_710", "switch_to_user_1"] {
        let nonce = browser.nonce(&office, SUBSCRIBER, action).await;
        let uri = format!("/hs-login?action=switch_to_olduser&_wpnonce={nonce}");
        assert_refused(&browser.get(&office, &uri).await, action);
        let lines = office.logged();
        assert!(lines[0].contains("refused, the link expired or is not theirs: user 704 \"subscriber\", other user 1 \"admin\""), "{lines:?}");
    }
    let back = browser.switch_back(&office, SUBSCRIBER, ADMIN).await;
    assert_eq!(back.status, StatusCode::FOUND);
}

/// A session file that cannot be written refuses the switch. A user who may
/// not read hs-admin starts at the home page, a login with a line break is
/// one line of the log, and on https every cookie is secure.
#[tokio::test(flavor = "multi_thread")]
async fn odd_users_and_places() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut browser = office.login("admin", false).await;
    let blocked = office.dir.path().join("704.new");
    std::fs::create_dir(&blocked).unwrap();
    let reply = browser.switch(&office, ADMIN, SUBSCRIBER).await;
    assert_refused(&reply, "no session file");
    assert!(office.logged()[0].contains("refused, the session could not be kept"));
    let reply = browser.switch(&office, ADMIN, 714).await;
    assert_eq!(location(&reply), "http://127.0.0.1:8081/");
    let back = all(&reply.headers, header::SET_COOKIE).pop().unwrap();
    assert!(back.starts_with("hyscribe_switch_back_") && !back.contains("expires="));
    let mut browser = office.login("admin", false).await;
    office.logged();
    browser.switch(&office, ADMIN, 715).await;
    let lines = office.logged();
    assert!(lines[0].contains("other user 715 \"two\\nlines\"") && !lines[0].contains('\n'));
    let secure = office_at("https://127.0.0.1:8081").await;
    let mut browser = secure.login("admin", false).await;
    for (user, to) in [(ADMIN, SUBSCRIBER), (SUBSCRIBER, ADMIN)] {
        let reply = match to {
            SUBSCRIBER => browser.switch(&secure, user, to).await,
            _ => browser.switch_back(&secure, user, to).await,
        };
        assert_eq!(reply.status, StatusCode::FOUND);
        let set = all(&reply.headers, header::SET_COOKIE);
        let ours = set
            .iter()
            .filter(|cookie| !cookie.starts_with("hyscribe_test"));
        assert!(
            ours.clone().count() >= 3 && ours.clone().all(|c| c.contains("; secure;")),
            "{set:?}"
        );
    }
}

/// What is the user's own stays closed to who acts as them, and open to
/// everyone at their own session.
#[tokio::test(flavor = "multi_thread")]
async fn the_user_s_secrets_stay_closed() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let mut switched = office.switched(SECOND).await;
    let mut own = office.login("second", false).await;
    let profile = "/hs-admin/profile";
    let ajax = "/hs-admin/admin-ajax";
    let same = "email=second%40example.test&nickname=second";
    for (closed, method, uri, form) in [
        (true, "POST", profile, "email=mine%40example.test"),
        (true, "POST", profile, "pass1=new&pass2=new"),
        (true, "POST", profile, "pass2=new"),
        (true, "POST", profile, "user_id=710&pass1=new"),
        (true, "POST", "/hs-admin/user-edit", "user_id=710&email=x"),
        (true, "GET", "/hs-admin/profile?newuseremail=x", ""),
        (true, "GET", "/hs-admin/profile?dismiss=new_email", ""),
        (
            true,
            "GET",
            "/hs-admin/profile?user_id=1&dismiss=710_new_email",
            "",
        ),
        (true, "POST", profile, "user_id=1&pass1=new"),
        (true, "GET", "/hs-admin/export-personal-data", ""),
        (true, "POST", ajax, "action=destroy-sessions"),
        (true, "POST", ajax, "action=destroy-sessions&user_id=710"),
        (true, "POST", ajax, "action=wp-privacy-export-personal-data"),
        (true, "POST", ajax, "action=send-password-reset&user_id=710"),
        (
            false,
            "POST",
            ajax,
            "action=send-password-reset&user_id=704",
        ),
        (false, "POST", ajax, "action=destroy-sessions&user_id=704"),
        (false, "POST", ajax, "action=wp-privacy-erase-personal-data"),
        (false, "POST", profile, same),
        (false, "POST", profile, "pass1=&pass2="),
        (false, "GET", profile, ""),
        (
            false,
            "POST",
            "/hs-admin/user-edit",
            "user_id=704&pass1=n&email=x",
        ),
        (false, "GET", "/hs-admin/users?newuseremail=x", ""),
    ] {
        let what = format!("{method} {uri} {form}");
        let reply = switched.ask(&office, method, uri, form, &[]).await;
        assert_eq!(reply.body.contains(CLOSED), closed, "{what}");
        assert!(!closed || reply.status == StatusCode::FORBIDDEN, "{what}");
        let reply = own.ask(&office, method, uri, form, &[]).await;
        assert!(!reply.body.contains(CLOSED), "{what}");
    }
    let rest = switched.nonce(&office, SECOND, "wp_rest").await;
    for (route, sent, status) in [
        ("users/me", "password=new", 403),
        ("users/710", "email=mine%40example.test", 403),
        ("users/me", "description=kept", 200),
    ] {
        let uri = format!("/?rest_route=/wp/v2/{route}");
        let nonce = [("x-wp-nonce", rest.as_str())];
        let reply = switched.ask(&office, "POST", &uri, sent, &nonce).await;
        assert_eq!(
            reply.status.as_u16(),
            status,
            "{route} {sent} {}",
            reply.body
        );
    }
    // No route or form makes an application password, for anyone.
    for (uri, form) in [
        (
            "/?rest_route=/wp/v2/users/me/application-passwords",
            "name=mine",
        ),
        (profile, "new_application_password_name=mine"),
        (profile, "revoke-all-application-passwords=1"),
    ] {
        let nonce = [("x-wp-nonce", rest.as_str())];
        let reply = switched.ask(&office, "POST", uri, form, &nonce).await;
        assert_ne!(reply.status, StatusCode::CREATED, "{uri} {form}");
    }
    let kept = "SELECT meta_value FROM wp_usermeta WHERE meta_key = '_application_passwords'";
    let kept = hyscribe_testkit::writes::read_sql(&office.db, kept.into());
    assert!(kept.await.unwrap().is_empty());
    assert_eq!(switched.who(&office).await.as_deref(), Some("second"));
}

/// The switched session keeps the browser that asked for it, and a switch
/// whose sender is not known is logged as one.
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_keeps_where_it_came_from() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let browser = office.login("admin", false).await;
    let nonce = browser.nonce(&office, ADMIN, "switch_to_user_704").await;
    let request = axum::http::Request::builder()
        .uri(format!(
            "/hs-login?action=switch_to_user&user_id=704&_wpnonce={nonce}"
        ))
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::USER_AGENT, "Agent/2.0")
        .header(header::COOKIE, browser.sent("/hs-login"))
        .body(Body::empty())
        .unwrap();
    let app = live(Arc::clone(&office.site));
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::FOUND);
    let lines = office.logged();
    assert!(lines[0].contains("from an unknown address"), "{lines:?}");
    let kept = std::fs::read(office.dir.path().join(SUBSCRIBER.to_string())).unwrap();
    let kept = String::from_utf8_lossy(&kept);
    assert!(kept.contains("Agent/2.0"), "{kept}");
}

/// A form sent within the hour after the way back ended is still taken, as
/// `wp_validate_auth_cookie()` takes one; a link is not.
#[tokio::test(flavor = "multi_thread")]
async fn a_form_may_come_back_an_hour_late() {
    let _saves = SAVES.lock().await;
    let office = office().await;
    let browser = office.switched(SUBSCRIBER).await;
    let back = urldecode(browser.back().unwrap().as_bytes());
    let given = parse_auth_cookie(&back).unwrap();
    let user = office.site.db.credentials(UserField::Login, b"admin").await;
    let user = user.unwrap().unwrap();
    let site = Arc::clone(&office.site);
    let handle = Handle::current();
    let salt = tokio::task::spawn_blocking(move || {
        LoginReads::new(&site, handle, now())
            .salt("logged_in")
            .unwrap()
    });
    // The site's own salt, and a purpose no login cookie is signed for.
    let key = [&salt.await.unwrap()[..], b"hyscribe_switch_back"].concat();
    let late = |by: i64| {
        let ended = now() - by;
        let value = generate_auth_cookie(&user.login, &user.pass, ended, given.token, &key);
        let value = String::from_utf8(value).unwrap().replace('|', "%7C");
        let mut browser = browser.clone();
        for (name, kept, _) in &mut browser.0 {
            if name.starts_with("hyscribe_switch_back_") {
                kept.clone_from(&value);
            }
        }
        browser
    };
    let (mut minute, mut hours) = (late(60), late(7200));
    let nonce = minute
        .nonce(&office, SUBSCRIBER, "switch_to_olduser_1")
        .await;
    let form = format!("action=switch_to_olduser&_wpnonce={nonce}");
    let link = format!("/hs-login?{form}");
    assert_refused(&minute.get(&office, &link).await, "a link");
    assert_refused(
        &hours.post(&office, "/hs-login", &form).await,
        "two hours late",
    );
    for line in office.logged() {
        assert!(line.contains("no valid cookie back"), "{line}");
    }
    let reply = minute.post(&office, "/hs-login", &form).await;
    assert_eq!(reply.status, StatusCode::FOUND);
    assert_eq!(minute.who(&office).await.as_deref(), Some("admin"));
}
