// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;
use crate::tests::{Oracle, first_difference};

/// Every case of `reference/login/golden.sh`.
#[test]
fn the_login_screen_is_php_s() {
    let golden = include_str!("../../tests/golden/login.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let query = parse_str(f[1].as_bytes());
        let form = parse_str(f[2].as_bytes());
        let state = f[3];
        let request = Request {
            query: &query,
            form: (f[0] == "POST").then_some(&form),
            test_cookie: matches!(
                state,
                "1" | "resetpass" | "use_ssl" | "private" | "jar" | "all"
            ),
            logged_in_cookie: matches!(state, "jar" | "all"),
            session: match state {
                "expired" => Session::Expired,
                // The login's cookies as a request to wp-login.php carries
                // them: the auth cookie goes to wp-admin only.
                "all" => Session::User(Account {
                    id: 1,
                    login: b"admin".to_vec(),
                }),
                _ => Session::None,
            },
            reset_cookie: (state == "resetpass").then_some(&b"::<b>Ad  min:key"[..]),
            current_login: if matches!(state, "jar" | "all") {
                b"admin"
            } else {
                b""
            },
            lang_cookie: b"",
            read_only: false,
        };
        let oracle = Oracle {
            use_ssl: state == "use_ssl",
            private: state == "private",
            ..Oracle::default()
        };
        if request.action() == "logout" {
            assert_eq!(f[4], "403", "{line}");
            let ours = String::from_utf8(logout_confirmation(&oracle, &request)).unwrap();
            let php = String::from_utf8(unhex(f[5])).unwrap();
            if ours != php {
                failures.push(format!(
                    "{} {}{}",
                    f[0],
                    f[1],
                    first_difference(&php, &ours)
                ));
            }
            continue;
        }
        let ours = match (f[4], login(&oracle, &request)) {
            // Logged in, and sent on: the redirect is the host's.
            ("302", Login::LoggedIn { .. }) => continue,
            // The dialog's success page is the screen's to give.
            ("200", Login::Page(page)) => page,
            ("200", Login::Interim { secure, .. }) => interim_success(&oracle, &request, secure),
            _ => {
                failures.push(format!("{} {} {} {state}: {}", f[0], f[1], f[2], f[4]));
                continue;
            }
        };
        let ours = String::from_utf8(ours).unwrap();
        let php = String::from_utf8(unhex(f[5])).unwrap();
        if ours != php {
            let difference = first_difference(&php, &ours);
            failures.push(format!("{} {} {} {state}{difference}", f[0], f[1], f[2]));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        golden.lines().count(),
        failures.join("\n")
    );
}

/// A session of user 7.
fn seven() -> Account {
    Account {
        id: 7,
        login: b"seven".to_vec(),
    }
}

fn request<'a>(query: &'a Value, form: Option<&'a Value>, session: Session) -> Request<'a> {
    Request {
        query,
        form,
        test_cookie: true,
        logged_in_cookie: !matches!(session, Session::None),
        session,
        reset_cookie: None,
        current_login: b"",
        lang_cookie: b"",
        read_only: false,
    }
}

/// `wp-login.php`'s choice of action, before its switch.
#[test]
fn the_action_is_wp_login_php_s() {
    for (query, form, action) in [
        ("", "", "login"),
        ("action=lostpassword", "", "lostpassword"),
        ("action=lostpassword", "action=logout", "logout"),
        ("action=nope", "", "login"),
        ("action%5B%5D=logout", "", "login"),
        ("action=logout&key=x", "", "resetpass"),
        ("checkemail=confirm", "", "checkemail"),
        ("key=x&checkemail=confirm", "", "checkemail"),
    ] {
        let (query, form) = (parse_str(query.as_bytes()), parse_str(form.as_bytes()));
        let request = request(&query, Some(&form), Session::None);
        assert_eq!(request.action(), action, "{query:?} {form:?}");
    }
}

/// Good credentials, or a valid session with none, log in; with `reauth`
/// the screen shows as it does after a failed login.
#[test]
fn good_credentials_log_in() {
    let empty = Value::Array(Vec::new());
    let admin = "http://127.0.0.1:8081/wp-admin/";
    // Query, form, session, `use_ssl`, then the user (0 for the screen),
    // remember, secure and where to.
    let cases = [
        (
            "",
            "log=admin&pwd=reference-only-password&testcookie=1",
            Session::None,
            false,
            1,
            false,
            false,
            admin,
        ),
        (
            "",
            "log=admin%40default-install.test&pwd=+reference-only-password+&rememberme=forever",
            Session::None,
            false,
            1,
            true,
            false,
            admin,
        ),
        (
            "",
            "log=admin&pwd=reference-only-password",
            Session::None,
            true,
            1,
            false,
            true,
            "https://127.0.0.1:8081/wp-admin/",
        ),
        (
            "redirect_to=http%3A%2F%2Fx%2Fwp-admin%2F",
            "log=admin&pwd=reference-only-password",
            Session::None,
            true,
            1,
            false,
            true,
            "https://x/wp-admin/",
        ),
        (
            "redirect_to=%2Fx%22",
            "",
            Session::User(seven()),
            false,
            7,
            false,
            false,
            "/x\\\"",
        ),
        (
            "",
            "log=admin&pwd=wrong",
            Session::User(seven()),
            false,
            0,
            false,
            false,
            "",
        ),
        (
            "",
            "log=admin&pwd=",
            Session::User(seven()),
            false,
            0,
            false,
            false,
            "",
        ),
    ];
    for (query, form, session, use_ssl, user, remember, secure, to) in cases {
        let (query, form) = (parse_str(query.as_bytes()), parse_str(form.as_bytes()));
        let form = Some(&form).filter(|form| **form != empty);
        let outcome = login(
            &Oracle {
                use_ssl,
                ..Oracle::default()
            },
            &request(&query, form, session),
        );
        let Login::LoggedIn {
            user: id,
            remember: kept,
            secure: safe,
            redirect_to,
        } = outcome
        else {
            assert_eq!(user, 0, "{query:?} {form:?}");
            continue;
        };
        assert_eq!(
            (id, kept, safe, redirect_to),
            (user, remember, secure, to.as_bytes().to_vec())
        );
    }
    let golden = include_str!("../../tests/golden/login.tsv");
    let reauth = golden
        .lines()
        .find(|line| line.starts_with("POST\treauth=1\t"))
        .unwrap();
    let (query, form) = (
        parse_str(b"reauth=1"),
        parse_str(b"log=admin&pwd=reference-only-password"),
    );
    let Login::Page(page) = login(
        &Oracle::default(),
        &request(&query, Some(&form), Session::None),
    ) else {
        panic!("reauth logged in");
    };
    assert_eq!(page, unhex(reauth.rsplit('\t').next().unwrap()));
}

/// The session expiry dialog logs in as the ordinary form does, for the
/// same users, and answers with its own page; what the ordinary form turns
/// away it turns away, and the page it gives has no way to reflect the
/// request.
#[test]
fn the_dialog_logs_in_as_the_form_does() {
    let admin = "log=admin&pwd=reference-only-password";
    // The query, the form, the session, then whether it logs in.
    let cases = [
        (
            "interim-login=1",
            admin,
            Session::None,
            Some((false, false)),
        ),
        (
            "interim-login=1",
            "log=admin&pwd=reference-only-password&rememberme=forever",
            Session::None,
            Some((true, false)),
        ),
        (
            "",
            "log=admin&pwd=reference-only-password&interim-login=0",
            Session::None,
            Some((false, false)),
        ),
        (
            "interim-login=1",
            "",
            Session::User(seven()),
            Some((false, false)),
        ),
        (
            "interim-login=1",
            "log=admin&pwd=wrong",
            Session::None,
            None,
        ),
        ("interim-login=1", "log=admin&pwd=", Session::None, None),
        ("interim-login=1", "log=nobody&pwd=x", Session::None, None),
        ("interim-login=1", "", Session::None, None),
        ("interim-login=1", "", Session::Expired, None),
        ("interim-login=1&reauth=1", admin, Session::None, None),
        (
            "interim-login=1",
            "log=admin&pwd=wrong",
            Session::User(seven()),
            None,
        ),
    ];
    for (query, form, session, logs_in) in cases {
        let (query, form) = (parse_str(query.as_bytes()), parse_str(form.as_bytes()));
        let form = Some(&form).filter(|form| !form.is_empty());
        let oracle = Oracle::default();
        let asked = request(&query, form, session);
        let outcome = login(&oracle, &asked);
        match (outcome, logs_in) {
            (
                Login::Interim {
                    remember, secure, ..
                },
                Some(expected),
            ) => {
                assert_eq!((remember, secure), expected, "{query:?} {form:?}");
                let page = interim_success(&oracle, &asked, secure);
                let page = String::from_utf8(page).unwrap();
                assert!(page.contains("interim-login interim-login-success"));
                assert!(!page.contains("loginform"));
            }
            (Login::Page(page), None) => {
                let page = String::from_utf8(page).unwrap();
                assert!(
                    !page.contains("interim-login-success"),
                    "{query:?} {form:?}"
                );
            }
            _ => panic!("{query:?} {form:?} {logs_in:?}"),
        }
    }
    // A user whose `use_ssl` is on gets the secure cookie from the dialog too.
    let (query, form) = (parse_str(b"interim-login=1"), parse_str(admin.as_bytes()));
    let oracle = Oracle {
        use_ssl: true,
        ..Oracle::default()
    };
    let asked = request(&query, Some(&form), Session::None);
    let Login::Interim { secure, .. } = login(&oracle, &asked) else {
        panic!("not logged in");
    };
    assert!(secure);
    let page = interim_success(&oracle, &asked, secure);
    assert!(String::from_utf8(page).unwrap().contains("https://"));
    // Shadow mode logs nobody in, in the dialog as anywhere.
    let mut shadow = request(&query, Some(&form), Session::None);
    shadow.read_only = true;
    let Login::Page(page) = login(&Oracle::default(), &shadow) else {
        panic!("logged in read only");
    };
    assert!(
        !String::from_utf8(page)
            .unwrap()
            .contains("interim-login-success")
    );
}

/// The language of the login screens is `determine_locale()`'s: the locale
/// `wp_lang` names in the query, else in its cookie, cleaned.
#[test]
fn the_language_is_the_one_wp_lang_names() {
    let cases = [
        ("", &b""[..], "en-US"),
        ("wp_lang=de_DE", b"", "de-DE"),
        ("wp_lang=de_DE", b"fr_FR", "de-DE"),
        ("", b"fr_FR", "fr-FR"),
        ("wp_lang=", b"fr_FR", "fr-FR"),
        ("wp_lang=0", b"fr_FR", "fr-FR"),
        ("wp_lang=%3Cb%3E%22", b"fr_FR", "b"),
        ("wp_lang=%3C%22%3E", b"fr_FR", "en-US"),
        ("wp_lang%5B%5D=x", b"fr_FR", "en-US"),
        ("wp_lang%5B%5D=", b"fr_FR", "en-US"),
        ("", b"0", "en-US"),
        ("", b"%3Cb%3E", "3Cb3E"),
    ];
    for (query, cookie, language) in cases {
        let query = parse_str(query.as_bytes());
        let mut asked = request(&query, None, Session::None);
        asked.lang_cookie = cookie;
        assert_eq!(asked.language(), language, "{query:?} {cookie:?}");
    }
}

/// `wp_login` fires for the user the credentials or the session log in,
/// as `wp_signon()` fires it, also where the screen then asks again.
#[test]
fn a_login_fires_wp_login() {
    let oracle = Oracle::default();
    let empty = Value::Array(Vec::new());
    let form = parse_str(b"log=admin&pwd=reference-only-password");
    let reauth = parse_str(b"reauth=1");
    login(&oracle, &request(&empty, Some(&form), Session::None));
    login(&oracle, &request(&reauth, Some(&form), Session::None));
    login(&oracle, &request(&empty, None, Session::User(seven())));
    let wrong = parse_str(b"log=admin&pwd=wrong");
    login(
        &oracle,
        &request(&empty, Some(&wrong), Session::User(seven())),
    );
    assert_eq!(
        *oracle.fired.borrow(),
        [
            "wp_login admin 1 admin",
            "wp_login admin 1 admin",
            "wp_login seven 7 seven",
            "wp_login_failed admin [\"incorrect_password\"]",
        ]
    );
}

/// A site whose email lookup finds a `use_ssl` user for any address.
struct AnyEmail(Oracle);

impl Urls for AnyEmail {
    fn site_url(&self) -> String {
        self.0.site_url()
    }
    fn admin_url(&self, path: &str) -> String {
        self.0.admin_url(path)
    }
    fn fill(&self, text: &str) -> String {
        self.0.fill(text)
    }
}

impl Site for AnyEmail {
    fn blogname(&self) -> String {
        self.0.blogname()
    }
    fn name(&self) -> String {
        self.0.name()
    }
    fn nonce(&self, action: &str) -> String {
        self.0.nonce(action)
    }
    fn public(&self) -> bool {
        self.0.public()
    }
    fn home_url(&self) -> String {
        self.0.home_url()
    }
    fn login_url(&self, query: &str) -> String {
        self.0.login_url(query)
    }
    fn validate_redirect(&self, location: &[u8], fallback: &[u8]) -> Vec<u8> {
        self.0.validate_redirect(location, fallback)
    }
    fn user_by_login(&self, _: &[u8]) -> Option<User> {
        None
    }
    fn user_by_email(&self, _: &[u8]) -> Option<User> {
        self.0.user_by_email(b"admin@default-install.test")
    }
    fn check_password(&self, user: &User, password: &[u8]) -> bool {
        self.0.check_password(user, password)
    }
    fn can_register(&self) -> bool {
        self.0.can_register()
    }
    fn user_request(&self, id: u64) -> Option<UserRequest> {
        self.0.user_request(id)
    }
    fn site_icon(&self, size: i64) -> Option<Vec<u8>> {
        self.0.site_icon(size)
    }
    fn wp_login_failed(&self, username: &[u8], error: &[Notice]) {
        self.0.wp_login_failed(username, error);
    }
    fn wp_login(&self, user_login: &[u8], user: &Account) {
        self.0.wp_login(user_login, user);
    }
}

/// `use_ssl` is looked up by email only for a name with an `@` after its
/// first character, as `strpos()` is truthy.
#[test]
fn use_ssl_by_email_needs_an_at_past_the_start() {
    let site = AnyEmail(Oracle {
        use_ssl: true,
        ..Oracle::default()
    });
    assert!(!site.can_register() && site.user_request(1).is_none());
    for (log, secure) in [("x%40y", true), ("%40x", false)] {
        let form = parse_str(format!("log={log}&pwd=wrong").as_bytes());
        let query = Value::Array(Vec::new());
        let Login::Page(page) = login(&site, &request(&query, Some(&form), Session::None)) else {
            panic!("{log} logged in");
        };
        let page = String::from_utf8(page).unwrap();
        assert_eq!(
            page.contains("https://127.0.0.1:8081/wp-login.php"),
            secure,
            "{log}"
        );
    }
}

/// In shadow mode the screen says the site is read only, and good
/// credentials log nobody in.
#[test]
fn shadow_mode_logs_nobody_in() {
    let query = Value::Array(Vec::new());
    let form = parse_str(b"log=admin&pwd=reference-only-password");
    let mut shadow = request(&query, Some(&form), Session::None);
    shadow.read_only = true;
    let Login::Page(page) = login(&Oracle::default(), &shadow) else {
        panic!("logged in read only");
    };
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("<div class=\"notice notice-info message\" id=\"login-message\"><p>This site is read only: logging in needs HyScribe&#8217;s primary mode.</p></div>"));
    assert!(page.contains("aria-describedby=\"login-message\""));
}

/// A `redirect_to` that is not a string, where PHP fails, is left out.
#[test]
fn a_logout_link_leaves_out_an_array() {
    let query = parse_str(b"action=logout&redirect_to%5B%5D=x");
    let page = logout_confirmation(&Oracle::default(), &request(&query, None, Session::None));
    let page = String::from_utf8(page).unwrap();
    assert!(page.contains("wp-login.php?action=logout&amp;_wpnonce=%nonce:log-out%"));
}

/// What the login screen prefetches for a `redirect_to`, as a page.
fn prefetched(redirect: &str) -> String {
    let query = parse_str(format!("redirect_to={redirect}").as_bytes());
    let Login::Page(page) = login(&Oracle::default(), &request(&query, None, Session::None)) else {
        panic!("no page");
    };
    String::from_utf8(page).unwrap()
}

/// `wp_prefetch_admin_assets()` on the login screen: the admin's assets for
/// a login that lands in this site's admin, the editor's too for the block
/// editor's screens, and nothing for any other destination.
#[test]
fn the_login_prefetches_where_it_leads() {
    let admin = "http%3A%2F%2F127.0.0.1%3A8081%2Fwp-admin%2F";
    let plain = prefetched("");
    assert!(
        plain.contains(
            "<link rel='prefetch' href='http://127.0.0.1:8081/wp-includes/js/utils.min.js"
        )
    );
    assert!(plain.contains("as='script' />"));
    assert!(!plain.contains("edit-post"));
    assert!(prefetched(admin).contains("rel='prefetch'"));
    // The admin without its slash, and a screen of it.
    assert!(prefetched("http%3A%2F%2F127.0.0.1%3A8081%2Fwp-admin").contains("rel='prefetch'"));
    assert!(prefetched("%2Fwp-admin%2Findex.php").contains("rel='prefetch'"));
    // The block editor's screens add its styles.
    for editor in [
        "%2Fwp-admin%2Fpost-new.php",
        "%2Fwp-admin%2Fpost-new.php%3Fpost_type%3Dpage",
        "%2Fwp-admin%2Fpost.php%3Fpost%3D1%26action%3Dedit",
    ] {
        assert!(prefetched(editor).contains("edit-post"), "{editor}");
    }
    // Not the block editor: another action, a type without it, an array.
    for other in [
        "%2Fwp-admin%2Fpost.php%3Faction%3Dtrash",
        "%2Fwp-admin%2Fpost-new.php%3Fpost_type%3Dproduct",
        "%2Fwp-admin%2Fpost-new.php%3Fpost_type%5B%5D%3Dpost",
        "%2Fwp-admin%2Fusers.php",
    ] {
        let page = prefetched(other);
        assert!(page.contains("rel='prefetch'"), "{other}");
        assert!(!page.contains("edit-post"), "{other}");
    }
    // Elsewhere on the site, on another scheme, port or host: nothing.
    for away in [
        "%2Foutside",
        "%2F",
        "https%3A%2F%2F127.0.0.1%3A8081%2Fwp-admin%2F",
        "http%3A%2F%2F127.0.0.1%3A9999%2Fwp-admin%2F",
        "http%3A%2F%2F127.0.0.1%2Fwp-admin%2F",
    ] {
        assert!(!prefetched(away).contains("rel='prefetch'"), "{away}");
    }
    // Another host falls back to the admin, as `wp_validate_redirect()` does.
    assert!(prefetched("http%3A%2F%2Fother.test%2Fwp-admin%2F").contains("rel='prefetch'"));
}

#[test]
fn a_port_is_the_scheme_s_own_when_a_url_names_none() {
    let port = |url: &str| port_of(&parse_url(url.as_bytes()).unwrap());
    assert_eq!(port("http://a.test/"), Some(80));
    assert_eq!(port("HTTPS://a.test/"), Some(443));
    assert_eq!(port("https://a.test:8443/"), Some(8443));
    assert_eq!(port("ftp://a.test/"), None);
    assert_eq!(port("//a.test/"), None);
}

/// `login_enqueue_scripts` fires once on a login screen and `register_form`
/// once in the registration form, which a callback's markup joins.
#[test]
fn the_login_screens_fire_their_hooks() {
    let oracle = Oracle::default();
    let (query, form) = (parse_str(b""), parse_str(b""));
    let screen = request(&query, Some(&form), Session::None);
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || login(&oracle, &screen));
    let names: Vec<&str> = fired.iter().map(|(name, ..)| name.as_str()).collect();
    let enqueue = names
        .iter()
        .filter(|n| **n == "login_enqueue_scripts")
        .count();
    assert_eq!(enqueue, 1, "{names:?}");
    let before = names.iter().position(|n| *n == "login_enqueue_scripts");
    assert!(before < names.iter().position(|n| *n == "login_head"));
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
        actions::registration(&oracle, &screen, &[], (b"", b""))
    });
    let names: Vec<&str> = fired.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(
        names.iter().filter(|n| **n == "register_form").count(),
        1,
        "{names:?}"
    );
    // `login_errors` filters the error notice, which `wp_kses_post()` cleans.
    let bad = parse_str(b"log=admin&pwd=wrong");
    let answers = [(
        "login_errors",
        Value::String(b"<p>Custom</p><script>x</script>".to_vec()),
    )];
    let (outcome, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
        login(&oracle, &request(&query, Some(&bad), Session::None))
    });
    let Login::Page(page) = outcome else {
        panic!("logged in with wrong password");
    };
    let page = String::from_utf8(page).unwrap();
    assert!(
        page.contains("<div class=\"notice notice-error\" id=\"login_error\"><p>Custom</p></div>"),
        "{page}"
    );
    let notice = fired.iter().find(|(hook, ..)| hook == "login_errors");
    let given = notice.unwrap().1.to_php_string();
    assert!(
        String::from_utf8_lossy(&given).contains("The password you entered"),
        "{}",
        String::from_utf8_lossy(&given)
    );
}

/// `login_message` filters what stands over the form, printed as it is where
/// it is not empty; `clear_auth_cookie` fires before a screen that asks to
/// log in again, and on no other.
#[test]
fn the_login_message_and_a_reauth_fire_their_hooks() {
    let oracle = Oracle::default();
    let screen = |query: &str, answer: Option<&str>| {
        let query = parse_str(query.as_bytes());
        let request = request(&query, None, Session::None);
        let answers: Vec<_> = answer
            .map(|text| ("login_message", Value::String(text.as_bytes().to_vec())))
            .into_iter()
            .collect();
        let (outcome, fired) =
            hyscribe_testkit::hooks::recorded(&answers, || login(&oracle, &request));
        let Login::Page(page) = outcome else {
            panic!("no screen");
        };
        let names: Vec<String> = fired.into_iter().map(|(name, ..)| name).collect();
        (String::from_utf8(page).unwrap(), names)
    };
    let (plain, names) = screen("", None);
    assert!(names.iter().any(|name| name == "login_message"));
    assert!(!names.iter().any(|name| name == "clear_auth_cookie"));
    let (shown, _) = screen("", Some("<script>ext</script>"));
    assert_eq!(shown.replacen("<script>ext</script>\n", "", 1), plain);
    let (_, names) = screen("reauth=1", None);
    let at = |hook: &str| names.iter().position(|name| name == hook).unwrap();
    assert!(at("clear_auth_cookie") < at("login_head"));
}
