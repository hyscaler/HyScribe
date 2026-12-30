// SPDX-License-Identifier: AGPL-3.0-or-later

//! `/hs-login`: `wp-login.php`'s login action (hyscribe-admin) over the
//! database, with HyScribe's own cookies and sessions (ADR 0011).

use std::cell::{Cell, RefCell};
use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyscribe_admin::assets::{Urls, admin_links, cookie_path};
use hyscribe_admin::login::actions::{self, Action, Reset};
use hyscribe_admin::login::authenticate::{Account, Authenticate};
use hyscribe_admin::login::{
    self, Login, Notice, Request, Session, Site as LoginSite, User, UserRequest,
};
use hyscribe_auth::caps::{CapPost, CapabilityData, User as Capabilities};
use hyscribe_auth::cookie::{generate_auth_cookie, parse_auth_cookie};
use hyscribe_auth::sessions::Origin;
use hyscribe_auth::{create_nonce, nonce_tick};
use hyscribe_model::{Credentials, UserField, hooks};
use hyscribe_phpser::{Value, addslashes, md5, parse_str, rawurlencode, urldecode, urlencode};
use hyscribe_render::site::Site as RenderSite;
use hyscribe_write::users::{clear_activation_key, wp_set_password, wp_user};
use tokio::runtime::Handle;

use crate::comment_post::Unnamed;
use crate::reads::Reads;
use crate::redirect::{wp_safe_redirect, wp_sanitize_redirect, wp_validate_redirect};
use crate::{Site, now};

pub(crate) const PATH: &str = "/hs-login";

const DAY: i64 = 86_400;

/// The login limits' `authenticate` callback and its priority, ahead of
/// core's password checks at 20 (ADR 0018).
const LIMITS: (&str, i32) = ("hyscribe_login_limits", 10);

pub(crate) const YEAR: i64 = 365 * DAY;

/// HyScribe's cookie names, which never stand for a PHP WordPress login,
/// and their paths.
pub(crate) struct Names {
    /// `COOKIEHASH`.
    pub(crate) hash: String,
    /// `COOKIEPATH`, from the home URL.
    pub(crate) path: String,
    /// `SITECOOKIEPATH`, from the site URL.
    site_path: String,
}

impl Names {
    pub(crate) fn new(site: &Site) -> Names {
        let siteurl = site.option("siteurl");
        Names {
            hash: md5(siteurl.as_bytes()),
            path: cookie_path(&site.home),
            site_path: cookie_path(&siteurl),
        }
    }

    /// `SITECOOKIEPATH`.
    pub(crate) fn site_path(&self) -> &str {
        &self.site_path
    }

    fn test(&self) -> String {
        "hyscribe_test_cookie".into()
    }

    /// The login screen's path, the site's folder included.
    fn login_path(&self) -> String {
        format!("{}hs-login", self.site_path)
    }

    /// `AUTH_COOKIE`, or `SECURE_AUTH_COOKIE` when `secure`.
    pub(crate) fn auth(&self, secure: bool) -> String {
        format!("hyscribe_{}{}", if secure { "sec_" } else { "" }, self.hash)
    }

    /// `LOGGED_IN_COOKIE`.
    pub(crate) fn logged_in(&self) -> String {
        format!("hyscribe_logged_in_{}", self.hash)
    }

    fn reset(&self) -> String {
        format!("hyscribe-resetpass-{}", self.hash)
    }

    /// The cookie that leads a switched person back (ADR 0042).
    fn switch_back(&self) -> String {
        format!("hyscribe_switch_back_{}", self.hash)
    }

    /// The paths a cookie for the whole site goes to: `COOKIEPATH`, and
    /// `SITECOOKIEPATH` when it differs.
    fn site_paths(&self) -> Vec<&str> {
        let mut paths = vec![self.path.as_str()];
        if self.site_path != self.path {
            paths.push(&self.site_path);
        }
        paths
    }
}

/// `setcookie()`, with `HttpOnly` and `SameSite=Lax` added
/// (docs/SECURITY_MODEL.md): `expires` 0 for a session cookie.
pub(crate) fn set_cookie(
    name: &str,
    value: &[u8],
    (expires, now): (i64, i64),
    path: &str,
    secure: bool,
) -> String {
    php_cookie(name, value, (expires, now), path, secure) + "; HttpOnly; SameSite=Lax"
}

/// `setcookie()` as PHP sends it, for a cookie scripts read.
pub(crate) fn php_cookie(
    name: &str,
    value: &[u8],
    (expires, now): (i64, i64),
    path: &str,
    secure: bool,
) -> String {
    let mut cookie = format!("{name}={}", String::from_utf8_lossy(&rawurlencode(value)));
    if expires > 0 {
        let at = UNIX_EPOCH + Duration::from_secs(expires.unsigned_abs());
        let max_age = (expires - now).max(0);
        cookie.push_str(&format!(
            "; expires={}; Max-Age={max_age}",
            httpdate::fmt_http_date(at)
        ));
    }
    cookie.push_str(&format!("; path={path}"));
    if secure {
        cookie.push_str("; secure");
    }
    cookie
}

/// `$_COOKIE` from the Cookie headers' values: each name's first value,
/// both decoded. PHP also turns dots
/// and spaces in names into underscores, which HyScribe's names have none of.
pub fn cookies<'a>(values: impl IntoIterator<Item = &'a [u8]>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut cookies: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let pairs = values
        .into_iter()
        .flat_map(|value| value.split(|&b| b == b';'));
    for pair in pairs {
        let pair = hyscribe_phpser::php_trim(pair);
        let mut halves = pair.splitn(2, |&b| b == b'=');
        let name = urldecode(halves.next().unwrap_or_default());
        let value = urldecode(halves.next().unwrap_or_default());
        if !name.is_empty() && !cookies.iter().any(|(known, _)| *known == name) {
            cookies.push((name, value));
        }
    }
    cookies
}

/// What a page's rendering reads of the visitor's password cookie: the
/// `wp-postpass_` cookie's value and the `Referer` header, when sent.
pub(crate) fn postpass_request(
    site: &Site,
    headers: &HeaderMap,
) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let jar = cookies(
        headers
            .get_all(header::COOKIE)
            .iter()
            .map(HeaderValue::as_bytes),
    );
    let name = format!("wp-postpass_{}", Names::new(site).hash);
    let referer = headers
        .get(header::REFERER)
        .map(|value| value.as_bytes().to_vec());
    (cookie(&jar, &name).map(<[u8]>::to_vec), referer)
}

pub(crate) fn cookie<'a>(cookies: &'a [(Vec<u8>, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    cookies
        .iter()
        .find(|(known, _)| known == name.as_bytes())
        .map(|(_, value)| value.as_slice())
}

/// What the login screen reads, on a blocking thread.
pub(crate) struct LoginReads<'a> {
    pub(crate) reads: Reads<'a>,
    pub(crate) site: &'a Site,
    pub(crate) now: i64,
    /// The users found, for the cookies of the one who logs in and for the
    /// current user.
    found: RefCell<Vec<Credentials>>,
    /// `wp_get_current_user()`'s ID and session token, from the logged in
    /// cookie: 0 and none for a visitor.
    current: (u64, Vec<u8>),
    /// `user-profile`'s user: the request's `user_id`, cast to an integer.
    profile_user: i64,
    /// A post as a writer action reads it, which capability checks see in
    /// place of the site's.
    pub(crate) action_post: Option<CapPost>,
    /// The client's address, which the login limits count; behind a proxy
    /// whose entry names none, no password is checked.
    client: Result<Option<IpAddr>, Unnamed>,
    /// The accounts whose password was checked, and whether it matched.
    checked: RefCell<Vec<(u64, bool)>>,
    /// The account and password of a match whose hash is in an old format,
    /// which `wp_authenticate_username_password()` hashes again.
    rehash: RefCell<Option<(u64, Vec<u8>)>>,
    /// The request guesses a password: a non-blank one.
    guess: Cell<bool>,
    /// The guess's turn to check passwords, which the login limits give.
    turn: RefCell<Option<limits::Turn>>,
    /// A check found no free one in time, so the guess is not counted.
    capped: Cell<bool>,
}

impl<'a> LoginReads<'a> {
    /// The address the login limits count, which a proxy entry that names
    /// none never reaches: such a guess takes no turn.
    fn address(&self) -> Option<IpAddr> {
        self.client.as_ref().ok().copied().flatten()
    }

    pub(crate) fn new(site: &'a Site, handle: Handle, now: i64) -> LoginReads<'a> {
        LoginReads {
            reads: Reads::new(site, handle),
            site,
            now,
            found: RefCell::default(),
            current: (0, Vec::new()),
            profile_user: 0,
            action_post: None,
            client: Ok(None),
            checked: RefCell::default(),
            rehash: RefCell::default(),
            guess: Cell::default(),
            turn: RefCell::default(),
            capped: Cell::default(),
        }
    }

    /// `get_user_locale( $id )`: the user's own, else the site's.
    pub(crate) fn locale(&self, id: u64) -> Vec<u8> {
        self.user_meta(id, "locale")
            .filter(|locale| !locale.is_empty())
            .or_else(|| self.reads.option("WPLANG").filter(|lang| !lang.is_empty()))
            .unwrap_or_else(|| b"en_US".to_vec())
    }

    fn credentials(&self, field: UserField, value: &[u8]) -> Option<Credentials> {
        let found = self.reads.wait(self.site.db.credentials(field, value))?;
        self.found.borrow_mut().push(found.clone());
        Some(found)
    }

    /// A user found before, by ID.
    fn found(&self, id: u64) -> Option<Credentials> {
        self.found
            .borrow()
            .iter()
            .find(|user| user.id == id)
            .cloned()
    }

    /// `wp_salt( $scheme )`.
    fn salt(&self, scheme: &str) -> Option<Vec<u8>> {
        self.site.salt(scheme, |name| self.reads.option(name))
    }

    /// `get_user_option( $option )`: the site's own meta first.
    pub(crate) fn user_option(&self, id: u64, option: &str) -> Option<Vec<u8>> {
        let prefixed = format!("{}{option}", self.site.db.prefix());
        self.reads
            .wait(self.site.db.user_meta(id, &prefixed))
            .or_else(|| self.reads.wait(self.site.db.user_meta(id, option)))
    }

    fn user(&self, found: Option<Credentials>) -> Option<User> {
        found.map(|user| User {
            login: user.login,
            use_ssl: self
                .user_option(user.id, "use_ssl")
                .is_some_and(|v| !Value::String(v).is_empty()),
            id: user.id,
            pass: user.pass,
            activation_key: user.activation_key,
        })
    }

    /// `wp_validate_auth_cookie()` of the auth cookie, with the session:
    /// the secure one's salt over HTTPS.
    pub(crate) fn session(&self, cookie: Option<&[u8]>, post: bool, https: bool) -> Session {
        if cookie.is_none_or(<[u8]>::is_empty) {
            return Session::None;
        }
        let user = self
            .auth_user(cookie, post, https)
            .and_then(|(id, _)| self.found(id));
        user.map_or(Session::Expired, |user| {
            Session::User(Account {
                id: user.id,
                login: user.login,
            })
        })
    }

    /// The user of a valid auth cookie, the secure one over HTTPS, and its
    /// session token.
    pub(crate) fn auth_user(
        &self,
        cookie: Option<&[u8]>,
        post: bool,
        https: bool,
    ) -> Option<(u64, Vec<u8>)> {
        self.validate(cookie?, post, if https { "secure_auth" } else { "auth" })
    }

    /// `wp_validate_logged_in_cookie()`: the user of a valid logged in
    /// cookie and its session token.
    pub(crate) fn logged_in_user(
        &self,
        cookie: Option<&[u8]>,
        post: bool,
    ) -> Option<(u64, Vec<u8>)> {
        self.validate(cookie?, post, "logged_in")
    }

    /// The user `determine_current_user` finds outside the admin, with
    /// their session token: the auth cookie's (`wp_validate_auth_cookie()`),
    /// else the logged in cookie's; `grace` for a POST or Ajax request.
    pub(crate) fn current_user(
        &self,
        jar: &[(Vec<u8>, Vec<u8>)],
        grace: bool,
    ) -> Option<(u64, Vec<u8>)> {
        let names = Names::new(self.site);
        let https = is_ssl(self.site);
        self.auth_user(cookie(jar, &names.auth(https)), grace, https)
            .or_else(|| self.logged_in_user(cookie(jar, &names.logged_in()), grace))
    }

    /// The user of a valid cookie of `scheme` and its session token.
    fn validate(&self, cookie: &[u8], post: bool, scheme: &str) -> Option<(u64, Vec<u8>)> {
        let parsed = parse_auth_cookie(cookie)?;
        self.site.sessions.as_ref()?;
        let user = self.credentials(UserField::Login, parsed.username)?;
        let salt = self.salt(scheme)?;
        let good = parsed.is_valid(&user.pass, &salt, self.now, post)
            && self.admits(user.id, parsed.token);
        good.then(|| (user.id, parsed.token.to_vec()))
    }

    /// The request comes from `client`, whom the login limits count.
    pub(crate) fn counted_as(&mut self, client: Result<Option<IpAddr>, Unnamed>) {
        self.client = client;
    }

    /// The request guesses a password: it takes its address's one turn to
    /// check passwords.
    fn guessing(&self) {
        self.guess.set(true);
        match &self.client {
            Ok(client) => *self.turn.borrow_mut() = self.site.limiter.turn(*client),
            // No turn: refused for this request alone, never as the proxy.
            Err(unnamed) => eprintln!(
                "login refused: the proxy's last X-Forwarded-For entry {:?} names no address",
                unnamed.0
            ),
        }
    }

    /// Reads user `id` for their cookies and their password: whether they
    /// are there.
    pub(crate) fn find(&self, id: u64) -> bool {
        let user = self.reads.wait(self.site.db.user(id));
        user.and_then(|user| self.credentials(UserField::Login, &user.login))
            .is_some_and(|found| found.id == id)
    }

    /// `wp_check_password()` of user `id`, found before, counted by the
    /// login limits as a login's is.
    pub(crate) fn confirms(&self, id: u64, password: &[u8]) -> bool {
        self.guessing();
        let user = self.user(self.found(id));
        let matched = user.is_some_and(|user| self.check_password(&user, password));
        if matched {
            let checked = [(id, true)];
            self.site.limiter.record(self.address(), &checked, self.now);
        } else {
            self.wp_login_failed(&[], &[]);
        }
        matched
    }

    /// Acts for a logged in user: their nonces.
    pub(crate) fn act_as(&mut self, user: u64, token: Vec<u8>) {
        self.current = (user, token);
    }

    /// Renders for `user`, the one it acts for or 0 for a visitor: what
    /// the blocks show and the private posts they list.
    pub(crate) fn render_as(&mut self, user: u64) {
        let viewer = (user != 0).then(|| {
            let token = self.current.1.clone();
            std::sync::Arc::new(crate::viewer::Viewer::read(self, user, token))
        });
        self.reads.read_as(viewer);
    }

    /// `wp_get_session_token()`.
    pub(crate) fn session_token(&self) -> &[u8] {
        &self.current.1
    }

    /// `wp_verify_nonce( $nonce, $action )` for the current user.
    pub(crate) fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        self.nonce_state(nonce, action) > 0
    }

    /// `wp_verify_nonce()`'s answer: 1 for this tick's nonce, 2 for the
    /// tick before's, else 0.
    pub(crate) fn nonce_state(&self, nonce: &[u8], action: &str) -> u8 {
        self.guest_nonce_state(nonce, action, None)
    }

    /// Who a nonce is made for: the current user's ID, or for a visitor
    /// `guest` where given, as a `nonce_user_logged_out` filter answers.
    fn nonce_subject(&self, guest: Option<&str>) -> String {
        match (self.current.0, guest) {
            (0, Some(guest)) => guest.to_owned(),
            (user, _) => user.to_string(),
        }
    }

    /// [`LoginReads::nonce_state`] for [`LoginReads::nonce_subject`].
    pub(crate) fn guest_nonce_state(&self, nonce: &[u8], action: &str, guest: Option<&str>) -> u8 {
        let (subject, token) = (self.nonce_subject(guest), &self.current.1);
        self.salt("nonce").map_or(0, |salt| {
            let tick = nonce_tick(self.now);
            hyscribe_auth::verify_nonce(nonce, &salt, tick, action, subject.as_str(), token)
        })
    }

    /// `wp_create_nonce( $action )` for [`LoginReads::nonce_subject`].
    pub(crate) fn guest_nonce(&self, action: &str, guest: Option<&str>) -> String {
        let (subject, token) = (self.nonce_subject(guest), &self.current.1);
        self.salt("nonce").map_or(String::new(), |salt| {
            create_nonce(&salt, nonce_tick(self.now), action, subject, token)
        })
    }

    /// `hash_hmac( 'sha256', $data, '@' . wp_salt(), true )`, where the
    /// `auth` salt is set.
    pub(crate) fn salt_hmac(&self, data: &[u8]) -> Option<Vec<u8>> {
        self.salt("auth")
            .map(|salt| hyscribe_auth::salt_hmac(data, &salt))
    }
}

impl Urls for LoginReads<'_> {
    fn site_url(&self) -> String {
        self.site.option("siteurl")
    }

    /// `/wp-admin/<screen>.php` is `/hs-admin/<screen>` (ADR 0008).
    fn admin_url(&self, path: &str) -> String {
        format!(
            "{}/hs-admin/{}",
            self.site_url(),
            hyscribe_admin::menu::link(path)
        )
    }

    fn fill(&self, text: &str) -> String {
        // Every placeholder has a percent sign.
        if !text.contains('%') {
            return text.to_owned();
        }
        let rest_url = if self.site.permalinks().pretty() {
            format!("{}/wp-json/", self.site.home)
        } else {
            format!("{}/index.php?rest_route=/", self.site.home)
        };
        let admin_path = format!("{}hs-admin/", cookie_path(&self.site_url()));
        let text = admin_links(text, "%admin_url%", &self.admin_url(""));
        admin_links(&text, "\"%admin_path%", &format!("\"{admin_path}"))
            .replace("%rest_url%", &rest_url)
            .replace("%site_url%", &self.site_url())
            .replace("%nonce:wp_rest%", &self.nonce("wp_rest"))
            .replace(
                "%nonce:reset-password-for-user%",
                &self.nonce("reset-password-for-0"),
            )
            .replace("%user_id%", &self.profile_user.to_string())
            .replace("%time%", &self.now.to_string())
    }
}

impl LoginSite for LoginReads<'_> {
    fn blogname(&self) -> String {
        self.site.name()
    }

    fn name(&self) -> String {
        self.site.option("blogname")
    }

    fn public(&self) -> bool {
        self.site.public()
    }

    /// `wp_create_nonce( $action )` for the current user.
    fn nonce(&self, action: &str) -> String {
        self.guest_nonce(action, None)
    }

    fn home_url(&self) -> String {
        format!("{}/", self.site.home)
    }

    fn login_url(&self, query: &str) -> String {
        format!("{}{PATH}{query}", self.site_url())
    }

    fn validate_redirect(&self, location: &[u8], fallback: &[u8]) -> Vec<u8> {
        let host = hyscribe_kses::url_host(self.site.home.as_bytes()).unwrap_or_default();
        let folder = hyscribe_render::permalinks::home_path(&self.site.home);
        wp_validate_redirect(&wp_sanitize_redirect(location), &host, fallback, folder)
    }

    fn user_by_login(&self, login: &[u8]) -> Option<User> {
        self.user(self.credentials(UserField::Login, login))
    }

    fn user_by_email(&self, email: &[u8]) -> Option<User> {
        self.user(self.credentials(UserField::Email, email))
    }

    /// `wp_check_password()` on the guess's turn; without one, for a refused
    /// account or with no free check in time, a wrong password, unhashed.
    fn check_password(&self, user: &User, password: &[u8]) -> bool {
        if self.turn.borrow().is_none() {
            return false;
        }
        let limiter = &self.site.limiter;
        let _check = match limiter.check(self.address(), user.id, self.now) {
            Ok(check) => check,
            Err(limits::Unchecked::Limited) => return false,
            Err(limits::Unchecked::Busy) => {
                self.capped.set(true);
                return false;
            }
        };
        let matched = hyscribe_auth::check_password(password, &user.pass);
        self.checked.borrow_mut().push((user.id, matched));
        if matched && hyscribe_auth::password_needs_rehash(&user.pass) {
            *self.rehash.borrow_mut() = Some((user.id, password.to_vec()));
        }
        matched
    }

    fn can_register(&self) -> bool {
        !Value::String(self.site.raw_option("users_can_register").to_vec()).is_empty()
    }

    fn user_request(&self, id: u64) -> Option<UserRequest> {
        let post = self.reads.wait(self.site.db.post(id))?;
        (post.post_type == "user_request").then(|| UserRequest {
            id,
            email: post.title,
            action_name: post.name,
            status: post.status,
            confirm_key: post.password,
            // `strtotime( $post->post_modified_gmt )`; a date that is none is 0.
            modified: hyscribe_render::date::strtotime(&post.modified_gmt).unwrap_or(0),
        })
    }

    fn site_icon(&self, size: i64) -> Option<Vec<u8>> {
        crate::admin::site_icon(self, size)
    }

    /// The login limits: a guess takes its address's one turn to check
    /// passwords, which a concurrent guess of the address finds taken.
    fn authenticate<'a>(&'a self, filters: &mut Authenticate<'a>) {
        let (name, priority) = LIMITS;
        let limits = move |user, _: &[u8], password: &[u8]| {
            if !hyscribe_phpser::is_empty_string(password) {
                self.guessing();
            }
            user
        };
        filters.add(name, priority, Box::new(limits));
    }

    /// A failed guess counts for its address and the accounts checked.
    fn wp_login_failed(&self, _: &[u8], _: &[Notice]) {
        if self.guess.get() && !self.capped.get() && self.client.is_ok() {
            let checked = self.checked.borrow();
            self.site.limiter.record(self.address(), &checked, self.now);
        }
    }

    /// A login trusts its address for its account.
    fn wp_login(&self, _: &[u8], user: &Account) {
        let login = [(user.id, true)];
        self.site.limiter.record(self.address(), &login, self.now);
    }

    fn login_redirect(
        &self,
        to: Vec<u8>,
        request: &Request,
        user: Result<u64, &[Notice]>,
    ) -> Vec<u8> {
        if !hooks::has_filter("login_redirect") {
            return to;
        }
        let requested = request.request("redirect_to").and_then(Value::as_bytes);
        let requested = addslashes(requested.unwrap_or_default());
        let result = match user {
            Ok(id) => login_user(self, id),
            Err(errors) => login::authenticate::error_of(errors),
        };
        hooks::apply_filters("login_redirect", to, &[&requested, &result])
    }
}

/// What the login's redirect and the REST API ask of a user's capabilities,
/// with the posts and terms they name; an unknown constant is taken at its
/// safer value.
impl CapabilityData for LoginReads<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.reads.option(name)
    }

    fn user_meta(&self, user_id: u64, key: &str) -> Option<Vec<u8>> {
        self.reads.wait(self.site.db.user_meta(user_id, key))
    }

    fn user_exists(&self, user_id: u64) -> bool {
        self.found.borrow().iter().any(|user| user.id == user_id)
            || self.reads.wait(self.site.db.user(user_id)).is_some()
    }

    fn post(&self, id: u64) -> Option<CapPost> {
        if let Some(post) = self.action_post.as_ref().filter(|post| post.id == id) {
            return Some(post.clone());
        }
        self.reads.post(id).map(|post| CapPost {
            id: post.id,
            author: post.author,
            status: post.status,
            post_type: post.post_type,
            parent: post.parent,
        })
    }

    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.reads.wait(self.site.db.post_meta(id, key))
    }

    fn comment_post(&self, id: u64) -> Option<u64> {
        let comment = self.reads.wait(self.site.db.any_comment(id));
        comment.map(|comment| comment.post_id)
    }

    fn term_taxonomy(&self, id: u64) -> Option<String> {
        self.reads.wait(self.site.db.term_taxonomy(id))
    }

    fn constant(&self, name: &str) -> bool {
        self.site.constants.defined(name)
    }
}

/// `is_ssl()`: HyScribe serves HTTP, so a site whose URL is https is reached
/// over a TLS proxy and its cookies stay on HTTPS (ADMIN.md).
pub(crate) fn is_ssl(site: &Site) -> bool {
    is_https(&site.option("siteurl"))
}

/// [`is_ssl`] of a site at `siteurl`.
pub(crate) fn is_https(siteurl: &str) -> bool {
    siteurl.to_ascii_lowercase().starts_with("https:")
}

/// The request as the login screen sees it.
pub(crate) struct Asked {
    pub(crate) post: bool,
    pub(crate) query: Option<String>,
    pub(crate) headers: HeaderMap,
    pub(crate) form: Value,
    /// The socket peer, which `client_ip` resolves against `TRUSTED_PROXIES`.
    pub(crate) peer: Option<IpAddr>,
}

/// The login screen's response.
pub(crate) async fn respond(site: &Arc<Site>, asked: Asked) -> Response {
    let site = Arc::clone(site);
    let now = now();
    let handle = Handle::current();
    joined(
        tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            answer(&site, &asked, now, handle)
        }))
        .await,
    )
}

/// The answer, or a server error if working it out panicked.
pub(crate) fn joined(answer: Result<Response, tokio::task::JoinError>) -> Response {
    match answer {
        Ok(response) => response,
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// `nocache_headers()`.
pub(crate) fn nocache() -> Vec<(header::HeaderName, String)> {
    vec![
        (header::EXPIRES, "Wed, 11 Jan 1984 05:00:00 GMT".to_string()),
        (
            header::CACHE_CONTROL,
            "no-cache, must-revalidate, max-age=0, no-store, private".to_string(),
        ),
    ]
}

/// The headers every login screen response carries: `nocache_headers()`,
/// `send_frame_options_header()` and the test cookie.
fn headers(names: &Names, https: bool) -> Vec<(header::HeaderName, String)> {
    let mut headers = nocache();
    headers.push((header::X_FRAME_OPTIONS, "SAMEORIGIN".to_string()));
    headers.push((header::CONTENT_TYPE, "text/html; charset=UTF-8".to_string()));
    for path in names.site_paths() {
        let cookie = set_cookie(&names.test(), b"WP Cookie check", (0, 0), path, https);
        headers.push((header::SET_COOKIE, cookie));
    }
    headers
}

/// `wp-login.php`'s `wp_lang` cookie, which a login screen opened with a
/// `wp_lang` query sets for the language it asks for: the text it names,
/// cleaned, for the browser's session.
fn language_cookie(
    query: &Value,
    names: &Names,
    https: bool,
) -> Option<(header::HeaderName, String)> {
    let asked = query.get_str("wp_lang")?;
    // `sanitize_text_field()` of an array is an empty string, and PHP's
    // `setcookie()` of an empty value deletes the cookie.
    let lang = match asked {
        Value::String(text) => hyscribe_render::formatting::sanitize_text_field(text),
        _ => Vec::new(),
    };
    let cookie = if lang.is_empty() {
        set_cookie("wp_lang", b"deleted", (1, 1), &names.path, https)
    } else {
        set_cookie("wp_lang", &lang, (0, 0), &names.path, https)
    };
    Some((header::SET_COOKIE, cookie))
}

pub(crate) fn response(
    status: StatusCode,
    headers: Vec<(header::HeaderName, String)>,
    body: Vec<u8>,
) -> Response {
    let mut response = (status, body).into_response();
    for (name, value) in headers {
        // Encoded cookies and sanitized URLs; only a control character in the
        // configured site URLs could leave one empty.
        let value = HeaderValue::try_from(value).unwrap_or(HeaderValue::from_static(""));
        if name == header::SET_COOKIE {
            response.headers_mut().append(name, value);
        } else {
            response.headers_mut().insert(name, value);
        }
    }
    response
}

fn answer(site: &Site, asked: &Asked, now: i64, handle: Handle) -> Response {
    let names = Names::new(site);
    let https = is_ssl(site);
    let query = parse_str(asked.query.as_deref().unwrap_or_default().as_bytes());
    let cookies = cookies(
        asked
            .headers
            .get_all(header::COOKIE)
            .iter()
            .map(HeaderValue::as_bytes),
    );
    let mut reads = LoginReads::new(site, handle, now);
    reads.profile_user = query.get_str("user_id").map_or(0, Value::to_int);
    reads.client = crate::comment_post::client_ip(site, &asked.headers, asked.peer);
    if let Some(current) = cookie(&cookies, &names.logged_in())
        .and_then(|cookie| reads.validate(cookie, asked.post, "logged_in"))
    {
        reads.current = current;
    }
    let current_login = match reads.current.0 {
        0 => Vec::new(),
        id => reads
            .reads
            .wait(reads.site.db.user(id))
            .map_or(Vec::new(), |user| user.login),
    };
    let request = Request {
        query: &query,
        form: asked.post.then_some(&asked.form),
        test_cookie: cookie(&cookies, &names.test()).is_some_and(|v| !v.is_empty()),
        logged_in_cookie: cookie(&cookies, &names.logged_in()).is_some_and(|v| !v.is_empty()),
        session: reads.session(cookie(&cookies, &names.auth(https)), asked.post, https),
        reset_cookie: cookie(&cookies, &names.reset()),
        current_login: &current_login,
        lang_cookie: cookie(&cookies, "wp_lang").unwrap_or_default(),
        read_only: site.sessions.is_none(),
    };
    let mut headers = headers(&names, https);
    headers.extend(language_cookie(&query, &names, https));
    if let Some(answer) = switching::answer(&reads, &names, asked, &request, &mut headers) {
        return finished(site, reads, Some(answer), headers);
    }
    let action = request.action();
    let outcome = match action.as_str() {
        "logout" => {
            let (status, body) = logout(&reads, &names, &request, &mut headers);
            return response(status, headers, body);
        }
        "postpass" => {
            let answer = postpass(&reads, &names, asked, &request, &mut headers);
            return finished(site, reads, Some(answer), headers);
        }
        "login" | "entered_recovery_mode" => login::login(&reads, &request),
        "lostpassword" | "retrievepassword" if asked.post => {
            let (answer, _mail) = reset::lost_password(&reads, &request, &action, &mut headers);
            return finished(site, reads, Some(answer), headers);
        }
        "register" if asked.post && reads.can_register() => {
            let (answer, _mail) = reset::register(&reads, &request, &mut headers);
            return finished(site, reads, Some(answer), headers);
        }
        // What the other actions' forms post is not ported; a registration
        // nobody may make is turned away as it is when asked for.
        _ if asked.post && !["resetpass", "rp", "register"].contains(&action.as_str()) => {
            return response(StatusCode::NOT_IMPLEMENTED, headers, Vec::new());
        }
        _ => {
            let answer = other_action(&reads, &names, &request, asked, &mut headers);
            return finished(site, reads, Some(answer), headers);
        }
    };
    let answer = match outcome {
        Login::Page(page) => {
            let reauth = request.request("reauth").is_some_and(|v| !v.is_empty());
            let mut ended = match reauth {
                true => expired_auth_cookies(&names, now),
                false => Vec::new(),
            };
            if request.reset_cookie.is_some() {
                ended.push(expired_reset(&names, now, https));
            }
            headers.extend(ended.into_iter().map(|c| (header::SET_COOKIE, c)));
            Some((StatusCode::OK, page))
        }
        // The session expiry dialog's login: the same session and cookies as
        // the ordinary form's, and a page that tells the dialog to close.
        Login::Interim {
            user,
            remember,
            secure,
            redirect_to,
        } => session(
            &reads,
            &names,
            &asked.headers,
            (user, remember, secure || https),
        )
        .map(|cookies| {
            reads.login_redirect(redirect_to, &request, Ok(user));
            let page = login::interim_success(&reads, &request, secure);
            headers.extend(cookies.into_iter().map(|c| (header::SET_COOKIE, c)));
            (StatusCode::OK, page)
        }),
        Login::LoggedIn {
            user,
            remember,
            secure,
            redirect_to,
        } => logged_in(
            &reads,
            &names,
            &asked.headers,
            (user, remember, secure || https),
            (redirect_to, &request),
        )
        .map(|(cookies, location)| {
            headers.extend(cookies.into_iter().map(|c| (header::SET_COOKIE, c)));
            // `wp_redirect()` sends nothing for an empty location, or "0".
            if hyscribe_phpser::is_empty_string(location.as_bytes()) {
                return (StatusCode::OK, Vec::new());
            }
            redirected(&mut headers, location)
        }),
    };
    finished(site, reads, answer, headers)
}

/// `wp_redirect( $location )`'s 302.
pub(crate) fn redirected(
    headers: &mut Vec<(header::HeaderName, String)>,
    location: String,
) -> (StatusCode, Vec<u8>) {
    headers.push((header::LOCATION, location));
    headers.push(crate::redirect_by());
    (StatusCode::FOUND, Vec::new())
}

/// The response once the reads are done: the database's error page if one
/// failed.
fn finished(
    site: &Site,
    reads: LoginReads,
    answer: Option<(StatusCode, Vec<u8>)>,
    headers: Vec<(header::HeaderName, String)>,
) -> Response {
    match (reads.reads.finish(), answer) {
        (Err(err), _) => crate::html(crate::database_error(site, &err)),
        (Ok(()), Some((status, body))) => response(status, headers, body),
        (Ok(()), None) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// The reset password cookie, which holds a key, expired.
fn expired_reset(names: &Names, now: i64, secure: bool) -> String {
    let gone = (now - YEAR, now);
    set_cookie(&names.reset(), b" ", gone, &names.login_path(), secure)
}

/// A GET of an action other than logging in or out, or the reset password
/// form posted; the reset password cookie goes to the login screen's path
/// only.
fn other_action(
    reads: &LoginReads,
    names: &Names,
    request: &Request,
    asked: &Asked,
    headers: &mut Vec<(header::HeaderName, String)>,
) -> (StatusCode, Vec<u8>) {
    let query = asked
        .query
        .as_deref()
        .map_or(String::new(), |q| format!("?{q}"));
    let path = names.login_path();
    let uri = addslashes(format!("{path}{query}").as_bytes());
    let secure = is_ssl(reads.site);
    match actions::action(reads, request, &request.action(), (&uri, reads.now)) {
        Action::Page(page) => (StatusCode::OK, page),
        Action::Died(page) => (StatusCode::INTERNAL_SERVER_ERROR, page),
        Action::Redirect(to, reset) => {
            let cookie = match reset {
                Reset::Keep => None,
                Reset::Set(value) => {
                    Some(set_cookie(&names.reset(), &value, (0, 0), &path, secure))
                }
                Reset::Expire => Some(expired_reset(names, reads.now, secure)),
            };
            headers.extend(cookie.map(|c| (header::SET_COOKIE, c)));
            let host = hyscribe_kses::url_host(reads.site.home.as_bytes()).unwrap_or_default();
            let fallback = reads.admin_url("");
            let folder = hyscribe_render::permalinks::home_path(&reads.site.home);
            let to = wp_validate_redirect(
                &wp_sanitize_redirect(&to),
                &host,
                fallback.as_bytes(),
                folder,
            );
            redirected(headers, String::from_utf8_lossy(&to).into_owned())
        }
        Action::ResetPassword(id, password) => {
            let (answer, _notice) =
                reset::reset(reads, request, &request.action(), (id, &password));
            answer
        }
        Action::ConfirmRequest(found, id) => reset::confirm(reads, request, (&found, id)).0,
        Action::NotPorted => (StatusCode::NOT_IMPLEMENTED, Vec::new()),
    }
}

/// The logout action: with a good nonce, `wp_logout()` and the redirect;
/// without, the page asking whether to log out.
fn logout(
    reads: &LoginReads,
    names: &Names,
    request: &Request,
    headers: &mut Vec<(header::HeaderName, String)>,
) -> (StatusCode, Vec<u8>) {
    let nonce = request.request("_wpnonce").map(Value::to_php_string);
    if !nonce.is_some_and(|nonce| reads.verify_nonce(&nonce, "log-out")) {
        return (
            StatusCode::FORBIDDEN,
            login::logout_confirmation(reads, request),
        );
    }
    let cleared = wp_logout(reads, names).into_iter();
    headers.extend(cleared.map(|cookie| (header::SET_COOKIE, cookie)));
    let redirect_to = match request
        .request("redirect_to")
        .and_then(Value::as_bytes)
        .filter(|to| !hyscribe_phpser::is_empty_string(to))
    {
        Some(to) => addslashes(to),
        None => {
            let locale = reads.locale(reads.current.0);
            let locale = String::from_utf8_lossy(&locale).into_owned();
            reads
                .login_url(&format!("?loggedout=true&wp_lang={locale}"))
                .into_bytes()
        }
    };
    let location = wp_safe_redirect(reads.site, &redirect_to, &reads.admin_url(""));
    redirected(headers, location)
}

/// `wp_logout()` of the current user: `wp_destroy_current_session()`, then
/// the cookies `wp_clear_auth_cookie()` sends and the action `wp_logout`.
pub(crate) fn wp_logout(reads: &LoginReads, names: &Names) -> Vec<String> {
    let (user, token) = &reads.current;
    let back = switching::logged_out(reads, names);
    // A visitor has no session token, so no session to end.
    if let Some(sessions) = reads.site.sessions.as_ref().filter(|_| !token.is_empty()) {
        // A session that cannot be removed expires all the same.
        let _ = sessions.destroy(*user, token, reads.now);
    }
    // `wp_clear_auth_cookie()`, which clears them whatever a callback did.
    hooks::do_action("clear_auth_cookie", &[]);
    hooks::do_action("wp_logout", &[user]);
    let expired = expired_auth_cookies(names, reads.now).into_iter();
    expired.chain(back).collect()
}

/// The cookies `wp_clear_auth_cookie()` sends once its action has run: the
/// login's, expired.
fn expired_auth_cookies(names: &Names, now: i64) -> Vec<String> {
    let expired = (now - YEAR, now);
    let admin_path = format!("{}hs-admin", names.site_path);
    let auth = [names.auth(false), names.auth(true)];
    let auth = auth.map(|name| set_cookie(&name, b" ", expired, &admin_path, false));
    let paths = names.site_paths().into_iter();
    let logged_in = paths.map(|path| set_cookie(&names.logged_in(), b" ", expired, path, false));
    auth.into_iter().chain(logged_in).collect()
}

/// `wp_get_referer()` as `wp-login.php` reads it: `_wp_http_referer` when it
/// is a string that is not empty, else the `Referer` header, unless that is
/// this request's own address, and kept on the site's host.
fn wp_get_referer(reads: &LoginReads, asked: &Asked, request: &Request) -> Option<Vec<u8>> {
    let given = request
        .request("_wp_http_referer")
        .filter(|referer| !referer.is_empty())
        .and_then(Value::as_bytes);
    let sent = asked
        .headers
        .get(header::REFERER)
        .map(HeaderValue::as_bytes);
    let raw = given.or(sent.filter(|sent| !hyscribe_phpser::is_empty_string(sent)))?;
    let query = asked
        .query
        .as_deref()
        .map_or(String::new(), |q| format!("?{q}"));
    let uri = format!("{}{query}", Names::new(reads.site).login_path());
    let here = format!("{}{uri}", reads.site.home.trim_end_matches('/'));
    if raw == uri.as_bytes() || raw == here.as_bytes() {
        return None;
    }
    let valid = reads.validate_redirect(raw, b"");
    (!valid.is_empty()).then_some(valid)
}

/// What `wp-login.php?action=postpass` makes of the form of a protected
/// post's password: the `wp-postpass_` cookie, which holds the phpass hash
/// of whatever was typed (nothing here knows whether it was right; the post
/// checks it on the next view), then a safe redirect to `redirect_to` or
/// the page the visitor came from.
///
/// Hashing costs 2^13 rounds over the password, so it takes a turn of the
/// client's network and a permit of the site wide cap, as a login's check
/// does, and is turned away with a 503 without one.
fn postpass(
    reads: &LoginReads,
    names: &Names,
    asked: &Asked,
    request: &Request,
    headers: &mut Vec<(header::HeaderName, String)>,
) -> (StatusCode, Vec<u8>) {
    // `$_POST['redirect_to'] ?? wp_get_referer()`: a text, or false.
    let posted = asked.form.get_str("redirect_to");
    let redirect_to = match posted {
        Some(posted) => Some(posted.to_php_string()),
        None => wp_get_referer(reads, asked, request),
    };
    let fallback = reads.admin_url("");
    let redirect = |headers: &mut Vec<_>| {
        let Some(to) = &redirect_to else {
            return (StatusCode::OK, Vec::new());
        };
        let location = wp_safe_redirect(reads.site, to, &fallback);
        // `wp_redirect()` sends nothing for no location, or "0".
        match hyscribe_phpser::is_empty_string(location.as_bytes()) {
            true => (StatusCode::OK, Vec::new()),
            false => redirected(headers, location),
        }
    };
    let Some(Value::String(password)) = asked.form.get_str("post_password") else {
        return redirect(headers);
    };
    // `parse_url( $redirect_to )` raises a `TypeError` for an array.
    if matches!(posted, Some(Value::Array(_))) {
        return fatal(reads);
    }
    let limiter = &reads.site.limiter;
    let Some(_turn) = limiter.turn(reads.address()) else {
        return busy(reads, headers);
    };
    let Some(_check) = limiter.checks.start() else {
        return busy(reads, headers);
    };
    let hash = hyscribe_auth::postpass::hash_post_password(password);
    let day = 10 * DAY;
    let expires =
        hyscribe_model::hooks::apply_filters("post_password_expires", reads.now + day, &[]);
    let secure = redirect_to
        .as_deref()
        .filter(|to| !hyscribe_phpser::is_empty_string(to))
        .is_some_and(|to| hyscribe_kses::url_scheme(to).as_deref() == Some(b"https".as_slice()));
    let cookie = set_cookie(
        &format!("wp-postpass_{}", names.hash),
        &hash,
        (expires, reads.now),
        &names.path,
        secure,
    );
    headers.push((header::SET_COOKIE, cookie));
    redirect(headers)
}

/// A turn or a permit that did not come in time: nothing is hashed, and
/// the visitor is asked to try again.
fn busy(
    reads: &LoginReads,
    headers: &mut Vec<(header::HeaderName, String)>,
) -> (StatusCode, Vec<u8>) {
    headers.push((header::RETRY_AFTER, "1".to_string()));
    let message = "<p>Too many requests at once. Please try again in a moment.</p>";
    let page = hyscribe_admin::die::page(reads.site.public(), "WordPress &rsaquo; Error", message);
    (StatusCode::SERVICE_UNAVAILABLE, page)
}

/// PHP's critical error page, for the `TypeError` that an array given as
/// `redirect_to` raises.
fn fatal(reads: &LoginReads) -> (StatusCode, Vec<u8>) {
    let page = hyscribe_admin::die::page(
        reads.site.public(),
        "WordPress &rsaquo; Error",
        crate::CRITICAL_MAILED,
    );
    (StatusCode::INTERNAL_SERVER_ERROR, page)
}

/// When a login's cookies and session expire: in two weeks when remembered,
/// else in two days.
fn expiration(now: i64, remember: bool) -> i64 {
    now + if remember { 14 * DAY } else { 2 * DAY }
}

/// The salts of the auth cookie, the secure one's when `secure`, and of the
/// logged in cookie.
fn salts(reads: &LoginReads, secure: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    let scheme = if secure { "secure_auth" } else { "auth" };
    reads.salt(scheme).zip(reads.salt("logged_in"))
}

/// `wp_set_auth_cookie()`'s cookies for `user` on the session `token` until
/// `expiration`, remembered or not and secure or not, signed with `salts`.
fn auth_cookies(
    reads: &LoginReads,
    names: &Names,
    (user, token): (&Credentials, &[u8]),
    (expiration, remember): (i64, bool),
    secure: bool,
    (auth_salt, logged_in_salt): (Vec<u8>, Vec<u8>),
) -> Vec<String> {
    let expires = if remember { expiration + DAY / 2 } else { 0 };
    let cookie =
        |salt: &[u8]| generate_auth_cookie(&user.login, &user.pass, expiration, token, salt);
    let (auth, logged_in) = (cookie(&auth_salt), cookie(&logged_in_salt));
    // `do_action( 'set_auth_cookie', $cookie, $expire, $expiration, $user_id, $scheme, $token )`
    // and `set_logged_in_cookie` after it, before the cookies are sent. The
    // cookie and the token each sign in as the user, so both are handed
    // empty, whatever an extension's grants.
    let scheme = if secure { "secure_auth" } else { "auth" };
    for (hook, scheme) in [
        ("set_auth_cookie", scheme),
        ("set_logged_in_cookie", "logged_in"),
    ] {
        let withheld = "";
        hooks::do_action(
            hook,
            &[
                &withheld,
                &expires,
                &expiration,
                &user.id,
                &scheme,
                &withheld,
            ],
        );
    }
    let home = reads.site.home.to_ascii_lowercase();
    let secure_logged_in = secure && home.starts_with("https:");
    let admin_path = format!("{}hs-admin", names.site_path);
    let mut cookies = vec![set_cookie(
        &names.auth(secure),
        &auth,
        (expires, reads.now),
        &admin_path,
        secure,
    )];
    for path in names.site_paths() {
        cookies.push(set_cookie(
            &names.logged_in(),
            &logged_in,
            (expires, reads.now),
            path,
            secure_logged_in,
        ));
    }
    cookies
}

/// Whether the login behind the `logged_in` cookie was remembered: it has
/// more than two days left.
fn remembered(reads: &LoginReads, logged_in: Option<&[u8]>) -> bool {
    logged_in.and_then(parse_auth_cookie).is_some_and(|cookie| {
        Value::String(cookie.expiration.to_vec()).to_int() - reads.now > 2 * DAY
    })
}

/// The cookies `wp_update_user()` sets again when an action changed the
/// current user's password, on the session they came with, remembered when
/// the logged in cookie outlasts two days; none when it did not.
pub(crate) fn renewed_cookies(
    reads: &LoginReads,
    names: &Names,
    logged_in: Option<&[u8]>,
    secure: bool,
) -> Vec<String> {
    let (id, token) = &reads.current;
    let before = reads.found(*id);
    let after = before.and_then(|before| {
        let after = reads.site.db.credentials(UserField::Login, &before.login);
        reads
            .reads
            .wait(after)
            .filter(|after| after.pass != before.pass)
    });
    let remember = remembered(reads, logged_in);
    let lasts = (expiration(reads.now, remember), remember);
    let renewed = after.zip(salts(reads, secure)).map(|(user, salts)| {
        // `wp_clear_auth_cookie()`, whose cookies the new ones replace.
        hooks::do_action("clear_auth_cookie", &[]);
        auth_cookies(reads, names, (&user, token), lasts, secure, salts)
    });
    renewed.unwrap_or_default()
}

/// `wp_signon()`'s writes for `user`, who logged in: a password whose hash
/// is in an old format hashed again (`wp_authenticate_username_password()`)
/// and a pending reset key cleared. The user as written, for the cookies.
fn signon_writes(
    reads: &LoginReads,
    mut user: Credentials,
) -> Result<Credentials, hyscribe_write::Error> {
    let rehash = reads.rehash.take().filter(|(id, _)| *id == user.id);
    let writer = reads.site.writer.as_ref();
    let Some(writer) = writer.filter(|_| rehash.is_some() || !user.activation_key.is_empty())
    else {
        return Ok(user);
    };
    reads.reads.block_on(async {
        let mut write = crate::extensions::during_call(writer.begin()).await?;
        let written = match rehash {
            Some((id, password)) => {
                let set = wp_set_password(&mut write, &password, id);
                let pass = crate::extensions::during_call(set).await;
                pass.map(|pass| user.pass = pass.into_bytes())
            }
            None => {
                let clear = clear_activation_key(&mut write, user.id);
                crate::extensions::during_call(clear).await
            }
        };
        // A statement that failed fails the commit.
        crate::extensions::commit(
            hyscribe_ext::call_deadline(),
            crate::extensions::Pending::Write(write),
        )
        .await?;
        user.activation_key.clear();
        written.map(|()| user)
    })
}

/// How a login keeps its session: remembered or not, with secure cookies or
/// not, and after `wp_signon()`'s writes or not.
#[derive(Clone, Copy)]
pub(crate) struct Keeping {
    pub(crate) remember: bool,
    pub(crate) secure: bool,
    pub(crate) signon: bool,
}

/// `wp_set_auth_cookie()` of user `id`, found before, from the browser
/// `agent`: a new session and its cookies, or `None` when it cannot be kept.
pub(crate) fn wp_set_auth_cookie(
    reads: &LoginReads,
    names: &Names,
    agent: &[u8],
    (id, keeping): (u64, Keeping),
) -> Option<Vec<String>> {
    let site = reads.site;
    let (remember, secure) = (keeping.remember, keeping.secure);
    // The user was found by the check that let them in, and a site with no
    // sessions never lets anyone in, so neither is missing here.
    reads
        .found(id)
        .zip(site.sessions.as_ref())
        .and_then(|(user, sessions)| {
            let Some(salts) = salts(reads, secure) else {
                // Keys and salts the installation never got: name them to the log
                // once, not on every try, beside the bare refusal.
                if let Some(line) = site.missing_salts_once(|name| reads.reads.option(name)) {
                    eprintln!("{line}");
                }
                return None;
            };
            let user = match keeping.signon {
                true => signon_writes(reads, user).ok()?,
                false => user,
            };
            let expiration = expiration(reads.now, remember);
            let origin = Origin {
                ip: b"",
                ua: agent,
                login: reads.now,
            };
            let token = sessions.create(id, expiration, &origin).ok()?;
            let session = (&user, token.as_bytes());
            let lasts = (expiration, remember);
            let cookies = auth_cookies(reads, names, session, lasts, secure, salts);
            if keeping.signon {
                fire_wp_login(reads, &user);
            }
            Some(cookies)
        })
}

/// `do_action( 'wp_login', $user->user_login, $user )`, the user as an
/// action hands them to an extension: without the password hash, the reset
/// key, the address and the roles. They are read only while one hears it.
fn fire_wp_login(reads: &LoginReads, user: &Credentials) {
    if !hooks::has_action("wp_login") {
        return;
    }
    let account = login_user(reads, user.id);
    hooks::do_action("wp_login", &[&user.login, &account]);
}

fn login_user(reads: &LoginReads, id: u64) -> Value {
    let db = &reads.site.db;
    let found = reads.reads.wait(db.user(id)).unwrap_or_default();
    let row = hyscribe_db::UserFields {
        nicename: found.nicename,
        url: found.url,
        registered: reads.reads.wait(db.user_registered(id)),
        display_name: found.display_name,
        ..Default::default()
    };
    wp_user(id, &found.login, &row)
}

/// The `User-Agent` a session records.
pub(crate) fn agent(headers: &HeaderMap) -> &[u8] {
    headers
        .get(header::USER_AGENT)
        .map_or(&b""[..], HeaderValue::as_bytes)
}

/// `wp_set_auth_cookie()` as `wp_signon()` calls it: the session kept and its
/// cookies, or `None` when the session cannot be kept.
fn session(
    reads: &LoginReads,
    names: &Names,
    headers: &HeaderMap,
    (id, remember, secure): (u64, bool, bool),
) -> Option<Vec<String>> {
    let keeping = Keeping {
        remember,
        secure,
        signon: true,
    };
    wp_set_auth_cookie(reads, names, agent(headers), (id, keeping))
}

/// `wp_set_auth_cookie()` and the redirect after a login: the cookies and
/// where to go, or `None` when the session cannot be kept.
fn logged_in(
    reads: &LoginReads,
    names: &Names,
    headers: &HeaderMap,
    (id, remember, secure): (u64, bool, bool),
    (redirect_to, request): (Vec<u8>, &Request),
) -> Option<(Vec<String>, String)> {
    let cookies = session(reads, names, headers, (id, remember, secure));
    cookies.map(|cookies| {
        let redirect_to = reads.login_redirect(redirect_to, request, Ok(id));
        let caps = Capabilities::load(reads, reads.site.db.prefix(), id);
        let can = |cap: &str| caps.has_cap(reads, cap, &[]);
        (cookies, location(reads, &can, (id, secure), &redirect_to))
    })
}

/// Where the login screen sends a user who logged in, who `can` what; with
/// `force_ssl_admin()` when `secure`.
fn location(
    reads: &LoginReads,
    can: &dyn Fn(&str) -> bool,
    (id, secure): (u64, bool),
    redirect_to: &[u8],
) -> String {
    let scheme = |url: String| match url.strip_prefix("http://") {
        Some(rest) if secure => format!("https://{rest}"),
        _ => url,
    };
    let mut redirect_to = redirect_to.to_vec();
    // An administrator whose email has not been confirmed for six months
    // confirms it first.
    let lifespan = Value::String(
        reads
            .reads
            .option("admin_email_lifespan")
            .unwrap_or_default(),
    )
    .to_int();
    if can("manage_options") && reads.now > lifespan {
        let locale = reads.locale(id);
        let back = if hyscribe_phpser::is_empty_string(&redirect_to) {
            String::new()
        } else {
            format!(
                "redirect_to={}&",
                String::from_utf8_lossy(&urlencode(&redirect_to))
            )
        };
        // `add_query_arg()` leaves the locale as it is.
        redirect_to = scheme(reads.login_url(&format!(
            "?{back}action=confirm_admin_email&wp_lang={}",
            String::from_utf8_lossy(&locale)
        )))
        .into_bytes();
    }
    let admin = scheme(reads.admin_url(""));
    let to_admin = hyscribe_phpser::is_empty_string(&redirect_to)
        || redirect_to == b"wp-admin/"
        || redirect_to == admin.as_bytes();
    let location = if !to_admin {
        let host = hyscribe_kses::url_host(reads.site.home.as_bytes()).unwrap_or_default();
        wp_validate_redirect(
            &redirect_to,
            &host,
            admin.as_bytes(),
            hyscribe_render::permalinks::home_path(&reads.site.home),
        )
    } else if can("edit_posts") {
        redirect_to
    } else if can("read") {
        scheme(reads.admin_url("profile.php")).into_bytes()
    } else {
        reads.home_url().into_bytes()
    };
    // Into hs-admin by its screens' clean URLs (ADR 0008).
    hyscribe_admin::menu::clean_links(&String::from_utf8_lossy(&wp_sanitize_redirect(&location)))
}

pub(crate) mod limits;
mod reset;
pub(crate) mod switching;

#[cfg(test)]
pub(crate) mod tests;
