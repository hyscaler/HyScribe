// SPDX-License-Identifier: AGPL-3.0-or-later

//! What each account call refuses, over the scratch database: PHP's side of
//! the flows is `admin::saves::plugins::tests::accounts`'s golden.

use std::sync::Mutex;

use hyscribe_auth::sessions::Sessions;
use hyscribe_ext::Site as _;
use hyscribe_model::hooks::{self, Dispatch};
use hyscribe_phpser::Value;

use super::super::tests::{asked, saves};
use super::super::{Theme, Through};
use super::*;
use crate::admin::tests::{SAVES, logged_in};
use crate::login::limits::checks::Checks;
use crate::mail::tests::Recorder;

pub(super) const PASSWORD: &str = "reference-only-password";

/// A request of a visitor over the default install, its mail recorded.
pub(super) struct Shop {
    pub(super) site: Arc<Site>,
    pub(super) live: Arc<Live>,
    pub(super) viewer: Arc<Viewer>,
    pub(super) mails: Arc<Recorder>,
    _dir: tempfile::TempDir,
}

/// The shop, its site changed by `change`.
pub(super) async fn shop(change: impl FnOnce(Site) -> Site) -> Shop {
    let config = saves();
    hyscribe_testkit::writes::load_default_install(&config)
        .await
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = logged_in(hyscribe_testkit::saves::name(), dir.path()).await;
    let writer = hyscribe_db::Writer::open(&config, hyscribe_config::Mode::Primary);
    let writer = writer.await.unwrap();
    let mails = Arc::new(Recorder::default());
    let off = hyscribe_config::Mail::default();
    let (mailer, _) = hyscribe_mail::Mailer::new(&off, b"http://a.test", mails.clone());
    let site = Site {
        mailer: Arc::new(mailer),
        ..Arc::try_unwrap(site).ok().unwrap().with_writer(writer)
    };
    let site = Arc::new(change(site));
    let theme = Arc::new(Theme::default());
    theme.read_from(&site);
    let viewer = Arc::new(Viewer::default());
    viewer.visited(visit(Ok(Some([192, 0, 2, 7].into()))));
    let live = Live(
        Through::Own(
            site.writer.clone(),
            site.db.clone(),
            None,
            Handle::current(),
        ),
        None,
        theme,
        Arc::default(),
        viewer.clone(),
        None,
        None,
        Arc::default(),
        None,
        Arc::default(),
        site.sessions.clone(),
        None,
    );
    Shop {
        site,
        live: Arc::new(live),
        viewer,
        mails,
        _dir: dir,
    }
}

fn visit(client: Result<Option<IpAddr>, Unnamed>) -> Visit {
    Visit {
        client,
        agent: b"Browser".to_vec(),
        logged_in: None,
    }
}

/// An extension that creates customers and has a capability of its own.
fn grants() -> Arc<Grants> {
    let set = |name: &str| [name.to_string()].into();
    Arc::new(Grants {
        user_creates: set("customer"),
        capabilities: set("shop_*"),
        ..Grants::default()
    })
}

pub(super) fn fields(fields: &[(&str, &str)]) -> Vec<(String, String)> {
    let fields = fields.iter();
    fields
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect()
}

impl Shop {
    /// The role `customer` with `caps`, over the one there was.
    pub(super) async fn role(&self, caps: &'static [(&'static str, bool)]) {
        asked(&self.live, move |live| {
            let caps: Vec<_> = caps
                .iter()
                .map(|(cap, on)| (cap.to_string(), *on))
                .collect();
            live.remove_role("customer").unwrap();
            assert!(live.add_role("customer", "Customer", &caps).unwrap());
        })
        .await;
    }

    /// A customer created with the login and password `login`.
    pub(super) async fn create(&self, login: &'static str) -> Result<Result<u64, String>, NotDone> {
        asked(&self.live, move |live| {
            let email = format!("{login}@shop.test");
            let given = [
                ("user_login", login),
                ("user_pass", login),
                ("user_email", &email),
            ];
            live.insert_user("customer", &fields(&given), &grants())
        })
        .await
    }

    async fn own(
        &self,
        given: &'static [(&'static str, &'static str)],
        password: Option<&'static str>,
    ) -> Result<Result<u64, String>, NotDone> {
        asked(&self.live, move |live| {
            live.update_own(&fields(given), password, &grants())
        })
        .await
    }

    pub(super) async fn sign(
        &self,
        login: &'static str,
        password: &'static str,
    ) -> Result<u64, String> {
        let signed = asked(&self.live, move |live| live.sign_on(login, password, false)).await;
        signed.unwrap().map_err(|errors| errors[0].0.clone())
    }

    /// `login`'s ID, none for no such user, as another connection reads it.
    async fn user(&self, login: &str) -> Option<u64> {
        let mut write = self.site.writer.as_ref().unwrap().begin().await.unwrap();
        write.user_id_by_login(login.as_bytes()).await.unwrap()
    }

    pub(super) fn sessions(&self, user: u64) -> usize {
        let sessions: &Sessions = self.site.sessions.as_ref().unwrap();
        sessions.count(user, crate::now())
    }
}

pub(super) fn code(code: &str) -> Result<Result<u64, String>, NotDone> {
    Ok(Err(code.to_string()))
}

/// Accounts count for their address with those made by registration, a
/// refused one not; one waits for its address's turn and a place under the
/// site wide cap, and none is made for a client the proxy does not name.
#[tokio::test(flavor = "multi_thread")]
async fn accounts_are_held_to_the_registration_limits() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    shop.role(&[("read", true)]).await;
    let client: IpAddr = [192, 0, 2, 7].into();
    let turn = shop.site.limiter.turn(Some(client));
    assert_eq!(shop.create("ann").await, code(LIMITED));
    drop(turn);
    shop.viewer.visited(visit(Err(Unnamed("unknown".into()))));
    assert_eq!(shop.create("ann").await, code(LIMITED));
    assert_eq!(shop.user("ann").await, None);
    shop.viewer.visited(visit(Ok(Some(client))));
    assert!(shop.create("ann").await.unwrap().is_ok());
    assert_eq!(shop.create("ann").await, code("existing_user_login"));
    assert!(shop.create("bob").await.unwrap().is_ok());
    assert!(shop.create("cat").await.unwrap().is_ok());
    assert_eq!(shop.create("dan").await, code(LIMITED));
    assert_eq!(shop.user("dan").await, None);
    shop.viewer.visited(visit(Ok(Some([192, 0, 2, 8].into()))));
    assert!(shop.create("dan").await.unwrap().is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_waits_for_a_place_under_the_cap() {
    let _saves = SAVES.lock().await;
    let shop = shop(|mut site| {
        let limiter = Arc::get_mut(&mut site.limiter).unwrap();
        limiter.checks = Checks::new(1, crate::login::tests::hurried);
        site
    })
    .await;
    shop.role(&[("read", true)]).await;
    let place = shop.site.limiter.checks.start();
    assert_eq!(shop.create("ann").await, code(LIMITED));
    drop(place);
    assert!(shop.create("ann").await.unwrap().is_ok());
}

/// The role is read as the account is made: one that holds more than `read`
/// and the extension's own, whoever gave it, creates none, and nor does one
/// the site lacks.
#[tokio::test(flavor = "multi_thread")]
async fn a_role_is_checked_as_it_is_given() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    let denied = |why: &str| Err(NotDone::Denied(why.into()));
    let none = "the site has no role customer";
    assert_eq!(shop.create("ann").await, denied(none));
    for (caps, cap) in [
        (&[("read", true), ("edit_posts", true)][..], "edit_posts"),
        (&[("manage_options", true)], "manage_options"),
        (&[("level_1", true)], "level_1"),
        (&[("other_plugin", true)], "other_plugin"),
    ] {
        shop.role(caps).await;
        let why = format!(
            "role customer holds {cap}: an account is created with read and the extension's own capabilities only"
        );
        assert_eq!(shop.create("ann").await, denied(&why));
    }
    asked(&shop.live, |live| {
        live.remove_role("customer").unwrap();
        assert!(
            live.add_role_from("customer", "C", "administrator", None)
                .unwrap()
        );
    })
    .await;
    assert!(matches!(shop.create("ann").await, Err(NotDone::Denied(_))));
    assert_eq!(shop.user("ann").await, None);
    // A capability denied by the role is not held.
    shop.role(&[("read", true), ("shop_buy", true), ("edit_posts", false)])
        .await;
    assert!(shop.create("ann").await.unwrap().is_ok());
}

/// A new password needs the current one, and so does a new address of an
/// account that may do more than a customer's; the address before is told
/// of each. A guess counts for the login limits.
#[tokio::test(flavor = "multi_thread")]
async fn an_account_is_changed_by_its_user() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    shop.role(&[("read", true), ("shop_buy", true)]).await;
    let name = &[("first_name", "Ann")];
    assert_eq!(shop.own(name, None).await, code("invalid_user_id"));
    let ann = shop.create("ann").await.unwrap().unwrap();
    shop.viewer.log_in(ann, false);
    assert_eq!(shop.own(name, None).await, Ok(Ok(ann)));
    assert!(shop.mails.taken().is_empty());
    let moved = &[("user_email", "new@shop.test")];
    assert_eq!(shop.own(moved, None).await, Ok(Ok(ann)));
    let mails = shop.mails.taken();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to, b"ann@shop.test");
    // Without a session of theirs, a new password sets no cookie.
    let pass = &[("user_pass", "new")];
    assert_eq!(shop.own(pass, None).await, code("empty_password"));
    assert_eq!(shop.own(pass, Some("0")).await, code("empty_password"));
    assert_eq!(shop.own(pass, Some("x")).await, code("incorrect_password"));
    assert_eq!(shop.own(pass, Some("ann")).await, Ok(Ok(ann)));
    assert_eq!(shop.mails.taken().len(), 1);
    assert!(shop.viewer.cookies().is_empty());
    shop.viewer.session(b"token");
    assert_eq!(shop.own(pass, Some("new")).await, Ok(Ok(ann)));
    assert_eq!(shop.viewer.cookies().len(), 2);
    let blank = &[("user_pass", "")];
    assert_eq!(shop.own(blank, None).await, Ok(Ok(ann)));
    // The administrator's address opens the site to who has it.
    shop.viewer.log_in(1, true);
    assert_eq!(shop.own(moved, None).await, code("empty_password"));
    assert_eq!(shop.own(moved, Some("x")).await, code("incorrect_password"));
    let same = &[("user_email", "admin@default-install.test")];
    assert_eq!(shop.own(same, None).await, Ok(Ok(1)));
    let taken = shop.own(moved, Some(PASSWORD)).await;
    assert_eq!(taken, code("existing_user_email"));
    let free = &[("user_email", "admin@shop.test")];
    assert_eq!(shop.own(free, Some(PASSWORD)).await, Ok(Ok(1)));
    // Past its limit an address is refused the right password too.
    shop.viewer.log_in(ann, false);
    for _ in 0..5 {
        assert_eq!(shop.own(pass, Some("x")).await, code("incorrect_password"));
    }
    assert_eq!(
        shop.own(pass, Some("new")).await,
        code("incorrect_password")
    );
    shop.viewer.visited(visit(Ok(Some([192, 0, 2, 9].into()))));
    assert_eq!(shop.own(pass, Some("new")).await, Ok(Ok(ann)));
}

/// A role that gained a capability since makes its user's address one the
/// current password guards.
#[tokio::test(flavor = "multi_thread")]
async fn a_customer_who_may_do_more_confirms_a_new_address() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    shop.role(&[("read", true)]).await;
    let ann = shop.create("ann").await.unwrap().unwrap();
    shop.viewer.log_in(ann, false);
    shop.role(&[("read", true), ("edit_posts", false)]).await;
    let first = &[("user_email", "one@shop.test")];
    assert_eq!(shop.own(first, None).await, Ok(Ok(ann)));
    shop.role(&[("read", true), ("edit_posts", true)]).await;
    let second = &[("user_email", "two@shop.test")];
    assert_eq!(shop.own(second, None).await, code("empty_password"));
    assert_eq!(shop.own(second, Some("ann")).await, Ok(Ok(ann)));
}

/// A sign in goes through the login limits: past them the right password
/// fails as a wrong one, as at the login screen, and a blank name and
/// password sign no one in.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_is_held_to_the_login_limits() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    shop.role(&[("read", true)]).await;
    let ann = shop.create("ann").await.unwrap().unwrap();
    assert_eq!(shop.sign("", "").await, Err("empty_username".into()));
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    assert_eq!((shop.sessions(ann), shop.viewer.cookies().len()), (1, 2));
    assert_eq!(shop.live.current(), 0);
    let turn = shop.site.limiter.turn(Some([192, 0, 2, 7].into()));
    assert_eq!(
        shop.sign("ann", "ann").await,
        Err("incorrect_password".into())
    );
    drop(turn);
    for _ in 0..5 {
        let wrong = shop.sign("ann", "wrong").await;
        assert_eq!(wrong, Err("incorrect_password".into()));
    }
    assert_eq!(
        shop.sign("ann", "ann").await,
        Err("incorrect_password".into())
    );
    assert_eq!(shop.sessions(ann), 1);
    // Another address still signs in, and none that names no client.
    shop.viewer.visited(visit(Ok(Some([192, 0, 2, 8].into()))));
    assert_eq!(shop.sign("ann", "ann").await, Ok(ann));
    shop.viewer.visited(visit(Err(Unnamed("unknown".into()))));
    assert_eq!(
        shop.sign("ann", "ann").await,
        Err("incorrect_password".into())
    );
}

/// A session makes its user the current one, with their own capabilities,
/// also for a REST route; logging out ends it and leaves no one.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_changes_who_the_request_is() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    shop.role(&[("read", true), ("shop_buy", true)]).await;
    let ann = shop.create("ann").await.unwrap().unwrap();
    shop.viewer.set(0, Arc::new(|_, _| true));
    let start = |id| asked(&shop.live, move |live| live.start_session(id, true));
    assert_eq!(start(ann).await, Ok(()));
    let can = |cap: &'static str| asked(&shop.live, move |live| live.user_can(cap, &[]));
    assert_eq!(shop.live.current_user(), ann);
    assert!(can("shop_buy").await && !can("edit_posts").await);
    assert_eq!(shop.viewer.logged_in(), (ann, false));
    let first = shop.viewer.cookies();
    assert!(first.iter().all(|cookie| cookie.contains("Max-Age=12")));
    // Again for who it is already: a new session, nothing else changed.
    shop.viewer.log_in(ann, true);
    let again = asked(&shop.live, move |live| live.start_session(ann, false)).await;
    assert_eq!(again, Ok(()));
    assert_eq!(shop.viewer.logged_in(), (ann, true));
    assert_eq!(shop.sessions(ann), 2);
    let second = shop.viewer.cookies();
    assert!(second.iter().all(|cookie| !cookie.contains("Max-Age")));
    // Their session's token is the request's cookie's.
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"",
        ua: b"",
        login: crate::now(),
    };
    let sessions = shop.site.sessions.clone().unwrap();
    let token = sessions.create(ann, crate::now() + 60, &origin).unwrap();
    shop.viewer.session(token.as_bytes());
    let out = || asked(&shop.live, |live| live.log_out());
    assert_eq!(out().await, Ok(true));
    assert_eq!(shop.sessions(ann), 2);
    assert_eq!((shop.live.current_user(), can("read").await), (0, false));
    let cleared = shop.viewer.cookies();
    assert_eq!(cleared.len(), 3);
    assert!(cleared.iter().all(|cookie| cookie.contains("Max-Age=0")));
    // No one is logged in now, and nothing more is sent.
    shop.viewer.set_cookies(Vec::new());
    assert_eq!(out().await, Ok(false));
    assert!(shop.viewer.cookies().is_empty());
    // A site that is gone gives no one anything.
    assert_eq!(start(ann).await, Ok(()));
    let rest = lock(&shop.viewer.rest).as_ref().map(|(_, can)| can.clone());
    let Shop { site, live, .. } = shop;
    drop((site, live));
    assert!(!rest.unwrap()("read", &[]));
}

/// Calls `live.start_session()` as a save's action fires.
struct Starting(Arc<Live>, Mutex<Option<Result<(), NotDone>>>);

impl Dispatch for Starting {
    fn attached(&self, hook: &str) -> bool {
        hook == "ext_saved"
    }
    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }
    fn action(&self, _: &str, _: &[Value]) {
        *lock(&self.1) = Some(self.0.start_session(1, false));
    }
}

/// No session rests on what could be undone, on a request with no answer,
/// or on a site that keeps none.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_start_only_where_they_stand() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    let unsettled = NotDone::Denied(UNSETTLED.into());
    let opened = asked(&shop.live, |live| {
        let begun = live.begin("shop").unwrap();
        let answers = (
            live.start_session(1, false),
            live.sign_on("admin", PASSWORD, false),
            live.update_own(&[], None, &grants()),
        );
        live.rollback(begun);
        answers
    });
    let (started, signed, changed) = opened.await;
    assert_eq!(started, Err(unsettled.clone()));
    assert_eq!(signed, Err(unsettled.clone()));
    assert_eq!(changed, Err(unsettled.clone()));
    let starting = Arc::new(Starting(shop.live.clone(), Mutex::default()));
    let mut write = shop.site.writer.as_ref().unwrap().begin().await.unwrap();
    hooks::within(Some(starting.clone()), async {
        hyscribe_write::actions::do_action(&mut write, "ext_saved", Vec::new());
    })
    .await;
    drop(write);
    assert_eq!(*lock(&starting.1), Some(Err(unsettled)));
    let unkept = NotDone::Failed(NOT_KEPT.into());
    let missing = asked(&shop.live, |live| live.start_session(999, false));
    assert_eq!(missing.await, Err(unkept.clone()));
    *lock(&shop.viewer.visit) = None;
    let unanswered = NotDone::Denied(NO_ANSWER.into());
    let (created, started, out) = asked(&shop.live, |live| {
        (
            live.insert_user("customer", &[], &grants()),
            live.start_session(1, false),
            live.log_out(),
        )
    })
    .await;
    assert_eq!(created, Err(unanswered.clone()));
    assert_eq!(started, Err(unanswered.clone()));
    assert_eq!(out, Err(unanswered));
    let shop = self::shop(|site| site.with_salts(Vec::new())).await;
    let signed = asked(&shop.live, |live| live.sign_on("admin", PASSWORD, false));
    assert_eq!(signed.await, Err(unkept));
}

/// In shadow mode no one signs in and nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_site_makes_no_account() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| Site {
        writer: None,
        sessions: None,
        ..site
    })
    .await;
    shop.viewer.log_in(1, false);
    let failed = NotDone::Failed(READ_ONLY.into());
    let signed = asked(&shop.live, |live| live.sign_on("admin", PASSWORD, false));
    assert_eq!(signed.await, Err(failed.clone()));
    assert_eq!(shop.create("ann").await, Err(failed.clone()));
    assert_eq!(shop.own(&[], None).await, Err(failed));
}

/// A database that fails fails each call, with no cookie sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_failing_database_signs_no_one_in() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site).await;
    let config = saves();
    let run = async |sql: &str| {
        let ran = hyscribe_testkit::writes::run_sql(&config, sql.into());
        ran.await.unwrap();
    };
    shop.viewer.log_in(1, false);
    // Every read answers, and the write of the user's meta does not.
    for event in ["INSERT", "UPDATE"] {
        run(&format!(
            "CREATE TRIGGER no_{event} BEFORE {event} ON wp_usermeta FOR EACH ROW \
             SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'"
        ))
        .await;
    }
    let own = shop.own(&[("first_name", "Ann")], None).await;
    assert!(matches!(own, Err(NotDone::Failed(_))), "{own:?}");
    run("DROP TRIGGER no_INSERT; DROP TRIGGER no_UPDATE").await;
    // The address's notice reads the site's name.
    run("RENAME TABLE wp_options TO wp_away").await;
    let own = shop.own(&[("first_name", "Ann")], None).await;
    assert!(matches!(own, Err(NotDone::Failed(_))), "{own:?}");
    run("RENAME TABLE wp_away TO wp_options; RENAME TABLE wp_usermeta TO wp_away").await;
    let own = shop.own(&[("first_name", "Ann")], None).await;
    assert!(matches!(own, Err(NotDone::Failed(_))), "{own:?}");
    for password in [PASSWORD, "wrong"] {
        let signed = asked(&shop.live, move |live| {
            live.sign_on("admin", password, false)
        })
        .await;
        assert!(matches!(signed, Err(NotDone::Failed(_))), "{signed:?}");
    }
    run("RENAME TABLE wp_away TO wp_usermeta; RENAME TABLE wp_users TO wp_away").await;
    let started = asked(&shop.live, |live| live.start_session(1, false)).await;
    assert!(matches!(started, Err(NotDone::Failed(_))), "{started:?}");
    assert!(shop.viewer.cookies().is_empty());
    run("RENAME TABLE wp_away TO wp_users").await;
}

/// A request's client, browser and logged in cookie are read from its
/// headers, the client as a trusted proxy names it.
#[tokio::test(flavor = "multi_thread")]
async fn a_visit_is_read_from_its_request() {
    let dir = tempfile::tempdir().unwrap();
    let (site, cookies) = logged_in("wordpress", dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = site.with_proxy(hyscribe_config::proxies::parse_list("10.0.0.0/8"));
    let mut headers = HeaderMap::new();
    let proxy = Some([10, 0, 0, 1].into());
    let bare = Visit::of(&site, &headers, proxy);
    assert_eq!((bare.client, bare.logged_in), (Ok(proxy), None));
    headers.insert(header::COOKIE, HeaderValue::try_from(cookies).unwrap());
    headers.insert(header::USER_AGENT, HeaderValue::from_static("Browser"));
    headers.insert("x-forwarded-for", HeaderValue::from_static("192.0.2.1"));
    let visit = Visit::of(&site, &headers, proxy);
    assert_eq!(visit.client, Ok(Some([192, 0, 2, 1].into())));
    assert_eq!(visit.agent, b"Browser");
    assert!(visit.logged_in.unwrap().starts_with(b"admin|"));
}

/// Under a session another person switched to, an extension starts no
/// session and changes none of the user's login, password or address.
#[tokio::test(flavor = "multi_thread")]
async fn a_switched_person_is_denied_the_user_s_account() {
    let _saves = SAVES.lock().await;
    let shop = shop(|site| site.with_user_switching(true)).await;
    shop.role(&[("read", true)]).await;
    let ann = shop.create("ann").await.unwrap().unwrap();
    let bob = shop.create("bob").await.unwrap().unwrap();
    let sessions = shop.site.sessions.clone().unwrap();
    let until = crate::now() + 600;
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"",
        ua: b"",
        login: crate::now(),
    };
    let own = sessions.create(1, until, &origin).unwrap();
    let pass = {
        let mut write = shop.site.writer.as_ref().unwrap().begin().await.unwrap();
        write.user(1).await.unwrap().unwrap().1.pass
    };
    let person = hyscribe_auth::sessions::Person {
        user: 1,
        pass: pass.as_bytes(),
    };
    let at = (person, own.as_bytes());
    let switched = sessions.switch_to(at, (ann, until), false, &origin);
    let (switched, _) = switched.unwrap().unwrap();
    shop.viewer.log_in(ann, false);
    shop.viewer.session(switched.token.as_bytes());
    let start = |id| asked(&shop.live, move |live| live.start_session(id, false));
    let denied = || NotDone::Denied(super::SWITCHED.into());
    assert_eq!(start(ann).await, Err(denied()));
    let rename = |id| asked(&shop.live, move |live| live.update_login(id, "renamed"));
    assert_eq!(rename(ann).await, Err(denied()));
    assert_eq!(shop.user("ann").await, Some(ann));
    assert_eq!(shop.sessions(ann), 1);
    assert_eq!(rename(bob).await, Ok(Ok(bob)));
    assert_eq!(shop.user("renamed").await, Some(bob));
    let changed = &[("user_pass", "new")];
    assert_eq!(shop.own(changed, Some("ann")).await, Err(denied()));
    let moved = &[("user_email", "new@shop.test")];
    assert_eq!(shop.own(moved, Some("ann")).await, Err(denied()));
    let kept = &[("first_name", "Ann"), ("user_email", "ann@shop.test")];
    assert_eq!(shop.own(kept, None).await, Ok(Ok(ann)));
    shop.viewer.session(b"another");
    assert_eq!(shop.own(moved, Some("ann")).await, Ok(Ok(ann)));
    assert_eq!(start(ann).await, Ok(()));
}
