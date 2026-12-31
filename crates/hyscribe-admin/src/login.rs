// SPDX-License-Identifier: AGPL-3.0-or-later

//! The login screen, `wp-login.php`'s login action, at `/hs-login`.

use hyscribe_kses::{esc_attr, esc_html, esc_url, parse_url, str_contains, url_query};
use hyscribe_model::hooks::{Core, apply_filters, do_action, do_action_printing};
use hyscribe_phpser::{Value, addslashes, is_empty_string, parse_str, urlencode};
use hyscribe_render::formatting::sanitize_user;
use hyscribe_render::head::site_icon_tags;
use hyscribe_render::kses::wp_kses_post;

use crate::assets::{Assets, Urls, inline_script};
use crate::look::{login_style, mark_icon};
use crate::page::EDITOR_PREFETCH_STYLES;

pub mod actions;
pub mod authenticate;

use authenticate::{Account, Authenticate};

/// The auth cookie a request carries, as `wp_validate_auth_cookie()` finds it.
pub enum Session {
    /// No login cookie.
    None,
    /// A login cookie that fails `wp_validate_auth_cookie()`, expired or forged.
    Expired,
    /// A valid session of this user.
    User(Account),
}

/// A request to the login screen. Its values are as PHP sees them before
/// `wp_magic_quotes()`.
pub struct Request<'a> {
    /// `$_GET`.
    pub query: &'a Value,
    /// `$_POST`, for a POST.
    pub form: Option<&'a Value>,
    /// Whether the test cookie came back.
    pub test_cookie: bool,
    /// Whether a logged in cookie came, valid or not.
    pub logged_in_cookie: bool,
    /// What `wp_validate_auth_cookie()` made of the auth cookie.
    pub session: Session,
    /// The reset password cookie's value, `login:key`.
    pub reset_cookie: Option<&'a [u8]>,
    /// The login of the user the logged in cookie names, whom
    /// `determine_current_user` finds although the auth cookie, which a
    /// browser sends to `wp-admin` only, did not come: PHP's `$user_login`
    /// global, which the form starts with.
    pub current_login: &'a [u8],
    /// The `wp_lang` cookie, which an earlier login screen set.
    pub lang_cookie: &'a [u8],
    /// Shadow mode: the screen says so and nobody logs in.
    pub read_only: bool,
}

/// Shadow mode's answer to logging in and to every write.
pub const READ_ONLY: &str =
    "This site is read only: logging in needs HyScribe&#8217;s primary mode.";

/// A user's ID and password hash.
pub struct User {
    /// `ID`.
    pub id: u64,
    /// `user_login`.
    pub login: Vec<u8>,
    /// `user_pass`.
    pub pass: Vec<u8>,
    /// The `use_ssl` user option.
    pub use_ssl: bool,
    /// `user_activation_key`.
    pub activation_key: Vec<u8>,
}

/// A personal data request, `WP_User_Request`'s fields the confirmation
/// link reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserRequest {
    /// `ID`.
    pub id: u64,
    /// `email`.
    pub email: Vec<u8>,
    /// `action_name`.
    pub action_name: Vec<u8>,
    /// `status`.
    pub status: String,
    /// `confirm_key`: the fast hash of the key mailed, or none.
    pub confirm_key: Vec<u8>,
    /// `modified_timestamp`, or 0 for none.
    pub modified: i64,
}

/// The site the screen is for.
pub trait Site: Urls {
    /// `get_bloginfo( 'name', 'display' )`.
    fn blogname(&self) -> String;
    /// `get_bloginfo( 'name' )`, as stored.
    fn name(&self) -> String;
    /// `wp_create_nonce( $action )` for the current user.
    fn nonce(&self, action: &str) -> String;
    /// `get_option( 'blog_public' )`: search engines may index the site.
    fn public(&self) -> bool;
    /// `home_url( '/' )`.
    fn home_url(&self) -> String;
    /// The login screen's URL with `query`, `?...` or empty.
    fn login_url(&self, query: &str) -> String;
    /// `get_user_by( 'login', $login )`.
    fn user_by_login(&self, login: &[u8]) -> Option<User>;
    /// `get_user_by( 'email', $email )`.
    fn user_by_email(&self, email: &[u8]) -> Option<User>;
    /// `wp_check_password()` of `user`'s hash, where the site may refuse a
    /// guess without checking it.
    fn check_password(&self, user: &User, password: &[u8]) -> bool;
    /// `get_option( 'users_can_register' )`.
    fn can_register(&self) -> bool;
    /// `wp_get_user_request( $id )`, none for no personal data request.
    fn user_request(&self, id: u64) -> Option<UserRequest>;
    /// `wp_validate_redirect( $location, $fallback )` for a request to the
    /// login screen.
    fn validate_redirect(&self, location: &[u8], fallback: &[u8]) -> Vec<u8>;
    /// `get_site_icon_url( $size )`, `None` for no icon.
    fn site_icon(&self, size: i64) -> Option<Vec<u8>>;
    /// The site's own `authenticate` callbacks, added to core's or
    /// replacing them: none by default.
    fn authenticate<'a>(&'a self, _filters: &mut Authenticate<'a>) {}
    /// `do_action( 'wp_login_failed', $username, $error )`.
    fn wp_login_failed(&self, username: &[u8], error: &[Notice]);
    /// `do_action( 'wp_login', $user_login, $user )`.
    fn wp_login(&self, user_login: &[u8], user: &Account);
    /// The login form filters the destination after the cookie check. A
    /// successful signon runs this after the session has been kept.
    fn login_redirect(
        &self,
        to: Vec<u8>,
        _request: &Request,
        _user: Result<u64, &[Notice]>,
    ) -> Vec<u8> {
        to
    }
}

/// What the login screen answers.
pub enum Login {
    /// The login form or message screen, as HTML.
    Page(Vec<u8>),
    /// The credentials or the session are good: log `user` in and redirect.
    LoggedIn {
        /// The user's ID.
        user: u64,
        /// "Remember Me" was checked.
        remember: bool,
        /// The user's `use_ssl` asks for a secure cookie.
        secure: bool,
        /// Where to go: `$_REQUEST['redirect_to']`, slashed, or `admin_url()`.
        redirect_to: Vec<u8>,
    },
    /// The same, for the session expiry dialog (`interim-login`): log `user`
    /// in and answer with the page that tells the dialog to close.
    Interim {
        /// The user's ID.
        user: u64,
        /// "Remember Me" was checked.
        remember: bool,
        /// The user's `use_ssl` asks for a secure cookie.
        secure: bool,
        /// The destination handed to the filter even though the dialog closes.
        redirect_to: Vec<u8>,
    },
}

/// A `WP_Error` entry: its code, message and whether it is a message
/// rather than an error.
pub struct Notice {
    pub(crate) code: &'static str,
    text: String,
    info: bool,
}

impl Notice {
    /// The error's code and its message, as markup.
    pub fn error(&self) -> (&'static str, &str) {
        (self.code, &self.text)
    }
}

fn error(code: &'static str, text: String) -> Notice {
    Notice {
        code,
        text,
        info: false,
    }
}

fn message(code: &'static str, text: String) -> Notice {
    Notice {
        code,
        text,
        info: true,
    }
}

/// A string value, or none for an array or a missing key.
fn as_text(value: Option<&Value>) -> Option<&[u8]> {
    value.and_then(Value::as_bytes)
}

/// `set_url_scheme( $url, $scheme )` of a URL the site made.
pub(crate) fn set_url_scheme(url: &str, scheme: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    format!("{scheme}://{rest}")
}

/// The login screen's URL with `query`, under `force_ssl_admin()` when
/// `secure`.
fn login_url(site: &dyn Site, query: &str, secure: bool) -> String {
    let url = site.login_url(query);
    if secure {
        set_url_scheme(&url, "https")
    } else {
        url
    }
}

impl Request<'_> {
    /// `$_REQUEST[ $key ]`: the form's value over the query's.
    pub fn request(&self, key: &str) -> Option<&Value> {
        self.form
            .and_then(|form| form.get_str(key))
            .or_else(|| self.query.get_str(key))
    }

    /// `$_POST[ $key ]`, none for a GET.
    pub fn posted(&self, key: &str) -> Option<&Value> {
        self.form.and_then(|form| form.get_str(key))
    }

    /// `get_bloginfo( 'language' )` on the login screens: `determine_locale()`
    /// takes the locale named by `wp_lang`, in the query or else in its
    /// cookie, cleaned to letters, digits, `_` and `-`, else the site's.
    pub fn language(&self) -> String {
        let asked = match self.query.get_str("wp_lang") {
            Some(Value::String(name)) if !is_empty_string(name) => name.clone(),
            // A query's array has an element: `empty()` is false, and the
            // name is none.
            Some(Value::Array(_)) => Vec::new(),
            _ if !is_empty_string(self.lang_cookie) => self.lang_cookie.to_vec(),
            _ => Vec::new(),
        };
        let name: String = asked
            .iter()
            .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            .map(|&b| if b == b'_' { '-' } else { char::from(b) })
            .collect();
        if name.is_empty() {
            "en-US".into()
        } else {
            name
        }
    }

    /// `$_REQUEST['redirect_to']` where it is a string that is not empty,
    /// which `wp_prefetch_admin_assets()` reads: none is empty here.
    pub fn requested_redirect(&self) -> &[u8] {
        as_text(self.request("redirect_to"))
            .filter(|to| !is_empty_string(to))
            .unwrap_or_default()
    }

    /// The action `wp-login.php` takes: `login` for any it does not know.
    pub fn action(&self) -> String {
        let action = as_text(self.request("action")).unwrap_or(b"login");
        // `checkemail` overrides `key`, which overrides the action.
        if self.query.get_str("checkemail").is_some() {
            return "checkemail".into();
        }
        if self.query.get_str("key").is_some() {
            return "resetpass".into();
        }
        let known = [
            "confirm_admin_email",
            "postpass",
            "logout",
            "lostpassword",
            "retrievepassword",
            "resetpass",
            "rp",
            "register",
            "checkemail",
            "confirmaction",
            "login",
            "entered_recovery_mode",
        ];
        let action = String::from_utf8_lossy(action);
        if known.contains(&action.as_ref()) {
            action.into_owned()
        } else {
            "login".into()
        }
    }
}

/// The lost password link of the password errors.
fn lost_password(site: &dyn Site, secure: bool) -> String {
    format!(
        " <a href=\"{}\">Lost your password?</a>",
        login_url(site, "?action=lostpassword", secure)
    )
}

/// `wp_signon()` up to its cookies, which the caller sets: `wp_login` for
/// the user the `authenticate` filters find.
pub fn wp_signon(
    site: &dyn Site,
    session: &Session,
    (login, password): (&[u8], &[u8]),
    secure: bool,
) -> Result<u64, Vec<Notice>> {
    let mut filters = authenticate::core(site, session, secure);
    site.authenticate(&mut filters);
    let user = authenticate::wp_authenticate(site, &filters, login, password)?;
    site.wp_login(&user.login, &user);
    Ok(user.id)
}

/// The login action: a login, or the screen with what went wrong.
pub fn login(site: &dyn Site, request: &Request) -> Login {
    let action = request.action();
    let interim = request.request("interim-login").is_some();
    let customize = request.request("customize-login").is_some();
    let posted = |key| as_text(request.posted(key)).filter(|v| !is_empty_string(v));
    // A user with `use_ssl` gets `force_ssl_admin( true )` and a secure cookie.
    let secure = posted("log").is_some_and(|log| {
        let name = sanitize_user(log);
        let by_email = || match name.iter().position(|&b| b == b'@') {
            Some(at) if at > 0 => site.user_by_email(&name),
            _ => None,
        };
        site.user_by_login(&name)
            .or_else(by_email)
            .is_some_and(|user| user.use_ssl)
    });
    let redirect_to = match as_text(request.request("redirect_to")) {
        Some(to) => {
            let to = addslashes(to);
            match to.strip_prefix(b"http://") {
                Some(rest) if secure && str_contains(&to, b"wp-admin") => {
                    [&b"https://"[..], rest].concat()
                }
                _ => to,
            }
        }
        None if secure => set_url_scheme(&site.admin_url(""), "https").into_bytes(),
        None => site.admin_url("").into_bytes(),
    };
    let reauth = request.request("reauth").is_some_and(|v| !v.is_empty());
    let login = posted("log").unwrap_or_default();
    let password = addslashes(posted("pwd").unwrap_or_default());
    let remember = request.posted("rememberme").is_some_and(|v| !v.is_empty());
    let mut user = wp_signon(site, &request.session, (login, &password), secure);
    if !request.logged_in_cookie && request.posted("testcookie").is_some() && !request.test_cookie {
        user = Err(vec![error(
            "test_cookie",
            "<strong>Error:</strong> Cookies are blocked or not supported by your browser. You must <a href=\"https://developer.wordpress.org/advanced-administration/wordpress/cookies/#enable-cookies-in-your-browser\">enable cookies</a> to use HyScribe.".into(),
        )]);
    }
    let (mut errors, redirect_to) = match user {
        Ok(user) if !reauth && !request.read_only => {
            if interim {
                return Login::Interim {
                    user,
                    remember,
                    secure,
                    redirect_to,
                };
            }
            return Login::LoggedIn {
                user,
                remember,
                secure,
                redirect_to,
            };
        }
        Ok(id) => (
            Vec::new(),
            site.login_redirect(redirect_to, request, Ok(id)),
        ),
        Err(errors) => {
            let to = site.login_redirect(redirect_to, request, Err(&errors));
            (errors, to)
        }
    };
    let loggedout = request.query.get_str("loggedout");
    if loggedout.is_some_and(|v| !v.is_empty()) || reauth {
        errors.clear();
    }
    let unposted = request.form.is_none_or(Value::is_empty);
    let codes: Vec<&str> = errors.iter().map(|e| e.code).collect();
    if unposted && codes == ["empty_username", "empty_password"] {
        errors.clear();
    }
    let redirect_get = as_text(request.query.get_str("redirect_to"));
    if interim {
        if errors.is_empty() {
            errors.push(message(
                "expired",
                "Your session has expired. Please log in to continue where you left off.".into(),
            ));
        }
    } else if loggedout.is_some_and(|v| !v.is_empty()) {
        errors.push(message("loggedout", "You are now logged out.".into()));
    } else if as_text(request.query.get_str("registration")) == Some(b"disabled") {
        errors.push(error(
            "registerdisabled",
            "<strong>Error:</strong> User registration is currently not allowed.".into(),
        ));
    } else if str_contains(&redirect_to, b"about.php?updated") {
        errors.push(message(
            "updated",
            "<strong>You have successfully updated HyScribe!</strong> Please log back in to see what&#8217;s new.".into(),
        ));
    } else if action == "entered_recovery_mode" {
        errors.push(message(
            "enter_recovery_mode",
            "Recovery Mode Initialized. Please log in to continue.".into(),
        ));
    } else if let Some(to) =
        redirect_get.filter(|to| str_contains(to, b"wp-admin/authorize-application.php"))
    {
        let query = url_query(&addslashes(to)).map(|query| parse_str(&query));
        let app = query
            .as_ref()
            .and_then(|q| q.get_str("app_name"))
            .filter(|a| !a.is_empty());
        let text = match app {
            Some(app) => format!(
                "Please log in to {} to authorize <strong>{}</strong> to connect to your account.",
                site.blogname(),
                esc_html(&app.to_php_string())
            ),
            None => format!(
                "Please log in to {} to proceed with authorization.",
                site.blogname()
            ),
        };
        errors.push(message("authorize_application", text));
    }
    if request.read_only {
        errors.push(message("read_only", READ_ONLY.into()));
    }
    if reauth {
        // `wp_clear_auth_cookie()`: the caller expires the cookies.
        do_action("clear_auth_cookie", &[]);
    }
    // The reset password cookie's login, else the current user's, unless one
    // was posted.
    let mut user_login = request
        .reset_cookie
        .map_or(request.current_login.to_vec(), |cookie| {
            let login = cookie.split(|&b| b == b':').find(|part| !part.is_empty());
            sanitize_user(login.unwrap_or_default())
        });
    if request.posted("log").is_some() {
        user_login = match errors.first().map(|e| e.code) {
            Some("incorrect_password" | "empty_password") => {
                as_text(request.posted("log")).unwrap_or_default().to_vec()
            }
            _ => Vec::new(),
        };
    }
    let screen = Screen {
        action: &action,
        lang: request.language(),
        interim,
        customize,
        loggedout: errors.iter().any(|e| e.code == "loggedout"),
        errors: &errors,
        user_login: &user_login,
        remember,
        secure,
        redirect_to: &redirect_to,
        requested: request.requested_redirect(),
    };
    Login::Page(screen.render(site))
}

/// `wp_nonce_ays( 'log-out' )`: the page asking whether to log out, which
/// is sent with a 403.
pub fn logout_confirmation(site: &dyn Site, request: &Request) -> Vec<u8> {
    let title = format!("You are attempting to log out of {}", site.name());
    let redirect = as_text(request.request("redirect_to"))
        .map(addslashes)
        .unwrap_or_default();
    let mut query = String::from("?action=logout");
    if !is_empty_string(&redirect) {
        query.push_str(&format!(
            "&redirect_to={}",
            String::from_utf8_lossy(&urlencode(&redirect))
        ));
    }
    query.push_str(&format!("&_wpnonce={}", site.nonce("log-out")));
    // `wp_nonce_url()` escapes the URL as HTML.
    let url = esc_html(site.login_url(&query).as_bytes());
    let message = format!("{title}</p><p>Do you really want to <a href=\"{url}\">log out</a>?");
    crate::die::page(site.public(), &title, &message)
}

/// `esc_url()` of a URL.
fn url(text: &str) -> String {
    String::from_utf8_lossy(&esc_url(text.as_bytes())).into_owned()
}

/// What the login screen shows.
struct Screen<'a> {
    action: &'a str,
    lang: String,
    interim: bool,
    customize: bool,
    loggedout: bool,
    errors: &'a [Notice],
    user_login: &'a [u8],
    remember: bool,
    /// Under `force_ssl_admin()`.
    secure: bool,
    redirect_to: &'a [u8],
    /// `$_REQUEST['redirect_to']`, if it is a string that is not empty.
    requested: &'a [u8],
}

/// What `login_header()` and `login_footer()` print around an action's
/// markup.
struct Frame<'a> {
    title: &'a str,
    action: &'a str,
    /// `get_bloginfo( 'language' )`.
    lang: String,
    interim: bool,
    /// `$interim_login` is `'success'`: the dialog logged in.
    success: bool,
    customize: bool,
    loggedout: bool,
    /// Under `force_ssl_admin()`.
    secure: bool,
    /// `login_header()`'s `$message`, as markup.
    message: &'a str,
    errors: &'a [Notice],
    /// The scripts the action enqueues before `login_header()`.
    head_scripts: &'a [&'a str],
    /// The scripts the action enqueues after `login_header()`.
    scripts: &'a [&'a str],
    /// The action's markup between the notices and `login_footer()`.
    body: &'a str,
    /// `login_footer( $input_id )`.
    input_id: &'a str,
    /// `$_REQUEST['redirect_to']`, if it is a string that is not empty.
    requested: &'a [u8],
}

impl Frame<'_> {
    fn render(&self, site: &dyn Site) -> Vec<u8> {
        let mut assets = Assets::new();
        assets.enqueue_style("login");
        for script in self.head_scripts {
            assets.enqueue_script(script);
        }
        if self.customize {
            assets.enqueue_script("customize-base");
        }
        let blogname = site.blogname();
        let mut out = String::new();
        out.push_str(&format!("<!DOCTYPE html>\n\t<html lang=\"{}\">\n\t<head>\n\t<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" />\n", esc_attr(self.lang.as_bytes())));
        out.push_str(&format!(
            "\t<title>{} &lsaquo; {blogname} &#8212; HyScribe</title>\n\t",
            self.title
        ));
        if self.loggedout {
            out.push_str(&inline_script("if(\"sessionStorage\" in window){try{for(var key in sessionStorage){if(key.indexOf(\"wp-autosave-\")!=-1){sessionStorage.removeItem(key)}}}catch(e){}};"));
        }
        let robots = crate::die::robots(site.public(), true);
        let mut bytes = out.into_bytes();
        // The look's icon and mark (ADR 0008) after `wp_site_icon()`.
        let admin_url = |path: &str| {
            let url = site.admin_url(path);
            if self.secure {
                set_url_scheme(&url, "https")
            } else {
                url
            }
        };
        let mut icons = site_icon_tags(&|size| site.site_icon(size), false);
        if icons.is_empty() {
            icons = mark_icon(&admin_url);
        }
        let head = vec![
            Core::at(1, || {
                format!("<meta name='robots' content='{robots}' />\n").into_bytes()
            }),
            Core::at(9, || {
                let mut scripts = assets.print_head_scripts(site);
                scripts.extend(assets.print_admin_styles(site));
                scripts
            }),
            Core::late(10, || {
                b"\t<meta name='referrer' content='strict-origin-when-cross-origin' />\n\t\t<meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\" />\n\t".to_vec()
            }),
            Core::at(99, || icons.into_bytes()),
            Core::at(100, || login_style(&admin_url).into_bytes()),
        ];
        // What a callback prints goes into the page's head, ahead of `login_head`'s.
        bytes.extend(do_action_printing("login_enqueue_scripts", &[], Vec::new()));
        bytes.extend(do_action_printing("login_head", &[], head));
        for script in self.scripts {
            assets.enqueue_script(script);
        }
        let mut out = String::from("\t");
        let mut classes = vec![
            format!("login-action-{}", self.action),
            "wp-core-ui".into(),
            "admin-color-hyscribe".into(),
        ];
        if self.interim {
            out.push_str("\t<style>html{background-color: transparent;}</style>\n\t\t\t");
            classes.push("interim-login".into());
            if self.success {
                classes.push("interim-login-success".into());
            }
        }
        classes.push("locale-en-us".into());
        out.push_str(&format!(
            "</head>\n\t<body class=\"login no-js {}\">\n\t",
            esc_attr(classes.join(" ").as_bytes())
        ));
        out.push_str(&inline_script(
            "document.body.className = document.body.className.replace('no-js','js');",
        ));
        out.push('\n');
        if !self.title.is_empty() {
            out.push_str(&format!(
                "\t\t\t\t<h1 class=\"screen-reader-text\">{}</h1>\n",
                self.title
            ));
        }
        out.push_str(&format!("\t\t\t<div id=\"login\">\n\t\t<h1 role=\"presentation\" class=\"wp-login-logo\"><a href=\"{}\">HyScribe</a></h1>\n\t", url(&site.home_url())));
        // Markup, as `login_head`'s callbacks print it: under the sensitive grant.
        let message = apply_filters("login_message", self.message.to_string(), &[]);
        if !message.is_empty() {
            out.push_str(&format!("{message}\n"));
        }
        out.push_str(&self.notices());
        out.push_str(self.body);
        if self.success {
            out.push_str("\t\t\t\t</div>\n\t\t\t\t");
        } else if self.interim {
            out.push_str("\t</div>\n\t\n\t");
        } else {
            out.push_str(&format!(
                "\t\t<p id=\"backtoblog\">\n\t\t\t<a href=\"{}\">&larr; Go to {}</a>\t\t</p>\n\t\t\t</div>\n\t\t\n\t",
                url(&site.home_url()),
                site.blogname()
            ));
        }
        if !self.input_id.is_empty() {
            out.push_str(&format!("<script>\n\t\ttry{{document.getElementById('{}').focus();}}catch(e){{}}\n\t\tif(typeof wpOnload==='function')wpOnload();\n\t\t\n</script>\n", self.input_id));
        }
        let shake = [
            "empty_password",
            "empty_email",
            "invalid_email",
            "invalidcombo",
            "empty_username",
            "invalid_username",
            "incorrect_password",
            "retrieve_password_email_failure",
        ];
        bytes.extend(out.into_bytes());
        let assets = std::cell::RefCell::new(assets);
        let mut footer = Vec::new();
        if self.errors.first().is_some_and(|e| shake.contains(&e.code)) {
            footer.push(Core::late(12, || {
                inline_script("document.querySelector('form').classList.add('shake');").into_bytes()
            }));
        }
        footer.push(Core::at(20, || {
            assets.borrow_mut().print_footer_scripts(site)
        }));
        footer.push(Core::at(21, || {
            prefetch(site, &assets.borrow(), (self.requested, self.secure))
        }));
        bytes.extend(do_action_printing("login_footer", &[], footer));
        if self.success {
            if self.customize {
                // `wp_customize_url()`: the customizer, which the dialog's
                // parent window is.
                let customizer = url(&admin_url("customize.php"));
                bytes.extend(inline_script(&format!("setTimeout( function(){{ new wp.customize.Messenger({{ url: '{customizer}', channel: 'login' }}).send('login') }}, 1000 );")).into_bytes());
            }
            bytes.extend(b"\t\t\t\t</body></html>\n\t\t\t\t");
        } else {
            bytes.extend(b"\t</body>\n\t</html>\n\t");
        }
        bytes
    }

    /// `login_header()`'s errors, as the `login_errors` filter leaves them,
    /// then its messages.
    fn notices(&self) -> String {
        let mut out = String::new();
        let errors: Vec<&str> = self
            .errors
            .iter()
            .filter(|e| !e.info)
            .map(|e| e.text.as_str())
            .collect();
        let messages: String = self
            .errors
            .iter()
            .filter(|e| e.info)
            .map(|e| format!("<p>{}</p>", e.text))
            .collect();
        if !errors.is_empty() {
            let list = if let [only] = errors.as_slice() {
                format!("<p>{only}</p>")
            } else {
                let items: String = errors.iter().map(|e| format!("<li>{e}</li>")).collect();
                format!("<ul class=\"login-error-list\">{items}</ul>")
            };
            let list = apply_filters("login_errors", list, &[]);
            // `wp_admin_notice()`'s `wp_kses_post()`; no notice embeds a PDF.
            let list = wp_kses_post(list.as_bytes(), b"");
            out.push_str(&format!(
                "<div class=\"notice notice-error\" id=\"login_error\">{}</div>",
                String::from_utf8_lossy(&list)
            ));
        }
        if !messages.is_empty() {
            out.push_str(&format!(
                "<div class=\"notice notice-info message\" id=\"login-message\">{messages}</div>"
            ));
        }
        out
    }
}

/// The page the session expiry dialog gets once it logs in: `login_header()`
/// with its message, and the customizer's message to its parent window when
/// the dialog was opened from there.
pub fn interim_success(site: &dyn Site, request: &Request, secure: bool) -> Vec<u8> {
    Frame {
        title: "",
        action: &request.action(),
        lang: request.language(),
        interim: true,
        success: true,
        customize: request.request("customize-login").is_some(),
        loggedout: false,
        secure,
        message: "<p class=\"message\">You have logged in successfully.</p>",
        errors: &[],
        head_scripts: &[],
        scripts: &[],
        body: "",
        input_id: "",
        requested: request.requested_redirect(),
    }
    .render(site)
}

/// The block editor's own screens: `post-new.php`, and `post.php` to edit.
fn opens_block_editor(file: &str, query: &Value) -> bool {
    let file = file.strip_suffix(".php").unwrap_or(file);
    let edits = file == "post" && as_text(query.get_str("action")) == Some(&b"edit"[..]);
    if file != "post-new" && !edits {
        return false;
    }
    // `use_block_editor_for_post_type()`: the types that support the editor
    // and the REST API.
    match query.get_str("post_type") {
        None => true,
        Some(Value::String(kind)) => [
            &b"post"[..],
            b"page",
            b"wp_block",
            b"wp_navigation",
            b"wp_template",
            b"wp_template_part",
        ]
        .contains(&kind.as_slice()),
        Some(_) => false,
    }
}

/// A URL's port, the scheme's own when it names none.
fn port_of(parts: &hyscribe_kses::Parts) -> Option<u16> {
    parts.port.or(
        match parts
            .scheme
            .clone()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_slice()
        {
            b"http" => Some(80),
            b"https" => Some(443),
            _ => None,
        },
    )
}

/// `wp_prefetch_admin_assets()` on the login screens' footer: what the admin
/// screen the login leads to loads first, unless it is not this site's admin.
fn prefetch(site: &dyn Site, assets: &Assets, (requested, secure): (&[u8], bool)) -> Vec<u8> {
    // A user with `use_ssl` has `force_ssl_admin( true )`, so the admin is https.
    let mut admin_url = site.admin_url("");
    if secure {
        admin_url = set_url_scheme(&admin_url, "https");
    }
    let next = if requested.is_empty() {
        admin_url.clone().into_bytes()
    } else {
        site.validate_redirect(requested, admin_url.as_bytes())
    };
    let admin = parse_url(admin_url.as_bytes()).unwrap_or_default();
    let target = parse_url(&next).unwrap_or_default();
    let admin_path = admin.path.clone().unwrap_or_default();
    // `trailingslashit()` of the destination's path.
    let mut path = target.path.clone().unwrap_or_default();
    while matches!(path.last(), Some(b'/' | b'\\')) {
        path.pop();
    }
    path.push(b'/');
    if admin_path.is_empty() || !path.starts_with(&admin_path) {
        return Vec::new();
    }
    // Another host, scheme or port is another admin.
    if let Some(host) = &target.host {
        let lower = |part: &Option<Vec<u8>>| part.clone().unwrap_or_default().to_ascii_lowercase();
        if host.to_ascii_lowercase() != lower(&admin.host)
            || lower(&target.scheme) != lower(&admin.scheme)
            || port_of(&target) != port_of(&admin)
        {
            return Vec::new();
        }
    }
    let query = parse_str(target.query.as_deref().unwrap_or_default());
    let file = target.path.as_deref().unwrap_or_default();
    let file = file.rsplit(|b| *b == b'/').find(|part| !part.is_empty());
    let file = String::from_utf8_lossy(file.unwrap_or_default()).into_owned();
    let mut styles = vec![
        "wp-admin",
        "buttons",
        "admin-bar",
        "wp-auth-check",
        "wp-commands",
    ];
    if opens_block_editor(&file, &query) {
        styles.extend(EDITOR_PREFETCH_STYLES);
    }
    assets.prefetch(
        site,
        (&["jquery", "utils"], &styles),
        &String::from_utf8_lossy(&next),
    )
}

impl Screen<'_> {
    fn render(&self, site: &dyn Site) -> Vec<u8> {
        let body = self.form(site) + &self.footer(site);
        Frame {
            title: "Log In",
            action: self.action,
            lang: self.lang.clone(),
            interim: self.interim,
            success: false,
            customize: self.customize,
            loggedout: self.loggedout,
            secure: self.secure,
            message: "",
            errors: self.errors,
            head_scripts: &[],
            scripts: &["user-profile", "wp-tooltip"],
            body: &body,
            input_id: "",
            requested: self.requested,
        }
        .render(site)
    }

    fn form(&self, site: &dyn Site) -> String {
        let described = match self.errors.first() {
            Some(first) if first.info => " aria-describedby=\"login-message\"",
            Some(_) => " aria-describedby=\"login_error\"",
            None => "",
        };
        let mut out = format!(
            "\n\t\t<form name=\"loginform\" id=\"loginform\" action=\"{}\" method=\"post\">\n\t\t\t<p>\n\t\t\t\t<label for=\"user_login\">Username or Email Address</label>\n\t\t\t\t<input type=\"text\" name=\"log\" id=\"user_login\"{described} class=\"input ltr\" value=\"{}\" size=\"20\" autocapitalize=\"off\" autocomplete=\"username\" required=\"required\" />\n\t\t\t</p>\n\n",
            url(&login_url(site, "", self.secure)),
            esc_attr(self.user_login)
        );
        out.push_str(&format!("\t\t\t<div class=\"user-pass-wrap\">\n\t\t\t\t<label for=\"user_pass\">Password</label>\n\t\t\t\t<div class=\"wp-pwd\">\n\t\t\t\t\t<input type=\"password\" name=\"pwd\" id=\"user_pass\"{described} class=\"input password-input ltr\" value=\"\" size=\"20\" autocomplete=\"current-password\" spellcheck=\"false\" required=\"required\" />\n\t\t\t\t\t<button type=\"button\" class=\"button button-secondary wp-hide-pw hide-if-no-js\" data-toggle=\"0\" aria-label=\"Show password\">\n\t\t\t\t\t\t<span class=\"dashicons dashicons-visibility\" aria-hidden=\"true\"></span>\n\t\t\t\t\t</button>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t"));
        // `do_action( 'login_form' )`, after the password field.
        out.push_str(&String::from_utf8_lossy(&do_action_printing(
            "login_form",
            &[],
            Vec::new(),
        )));
        let checked = if self.remember {
            " checked='checked'"
        } else {
            ""
        };
        out.push_str(&format!("\t\t\t\t\t\t<p class=\"forgetmenot\">\n\t\t\t\t<input name=\"rememberme\" type=\"checkbox\" id=\"rememberme\" value=\"forever\" {checked} />\n\t\t\t\t<label for=\"rememberme\">Remember Me</label>\n"));
        out.push_str("\t\t\t\t<span class=\"wp-tooltip wp-is-toggletip\">\n\t\t\t\t<button aria-haspopup=\"dialog\" aria-label=\"Help\" class=\"wp-tooltip__toggle\" popovertarget=\"rememberme-help-toggletip\" type=\"button\"><span aria-hidden=\"true\" class=\"dashicons dashicons-editor-help\"></span></button>\n\t\t\t\t<span popover=\"hint\" id=\"rememberme-help-toggletip-hint\" class=\"wp-tooltip__bubble wp-tooltip__hint\" aria-hidden=\"true\"><span class=\"wp-tooltip__text\">Help</span></span><span popover=\"auto\" id=\"rememberme-help-toggletip\" class=\"wp-tooltip__bubble\" role=\"dialog\" aria-label=\"Help\" tabindex=\"-1\" autofocus><span id=\"rememberme-help-toggletip-text\" class=\"wp-tooltip__text\">Selecting &quot;Remember Me&quot; increases the length of time until you&#8217;re asked to log in again on this device. To keep your account secure, use this option only on your personal devices.</span><button type=\"button\" class=\"wp-tooltip__close\" popovertarget=\"rememberme-help-toggletip\" popovertargetaction=\"hide\" aria-label=\"Close\"><span class=\"dashicons dashicons-no-alt\" aria-hidden=\"true\"></span></button></span></span>\t\t\t</p>\n");
        out.push_str("\t\t\t<p class=\"submit\">\n\t\t\t\t<input type=\"submit\" name=\"wp-submit\" id=\"wp-submit\" class=\"button button-primary button-large\" value=\"Log In\" />\n");
        if self.interim {
            out.push_str(
                "\t\t\t\t\t\t\t\t\t<input type=\"hidden\" name=\"interim-login\" value=\"1\" />\n",
            );
        } else {
            out.push_str(&format!(
                "\t\t\t\t\t\t\t\t\t<input type=\"hidden\" name=\"redirect_to\" value=\"{}\" />\n",
                esc_attr(self.redirect_to)
            ));
        }
        if self.customize {
            out.push_str("\t\t\t\t\t\t\t\t\t\t<input type=\"hidden\" name=\"customize-login\" value=\"1\" />\n");
        }
        out.push_str("\t\t\t\t\t\t\t\t\t<input type=\"hidden\" name=\"testcookie\" value=\"1\" />\n\t\t\t</p>\n\t\t</form>\n\n");
        out
    }

    /// The links and the focus script.
    fn footer(&self, site: &dyn Site) -> String {
        let mut out = String::new();
        if self.interim {
            out.push_str("\t\t");
        } else {
            out.push_str(&format!(
                "\t\t\t\t\t<p id=\"nav\">\n\t\t\t\t<a class=\"wp-login-lost-password\" href=\"{}\">Lost your password?</a>\t\t\t</p>\n\t\t\t",
                url(&login_url(site, "?action=lostpassword", self.secure))
            ));
        }
        let target = if self.user_login.is_empty() || self.user_login == b"0" {
            let clear = self
                .errors
                .first()
                .is_some_and(|e| e.code == "invalid_username");
            format!(
                "d = document.getElementById( \"user_login\" );{}",
                if clear { "d.value = \"\";" } else { "" }
            )
        } else {
            "d = document.getElementById( \"user_pass\" ); d.value = \"\";".into()
        };
        out.push_str(&inline_script(&format!(
            "function wp_attempt_focus() {{setTimeout( function() {{try {{{target}d.focus(); d.select();}} catch( er ) {{}}}}, 200);}}\nwp_attempt_focus();\nif ( typeof wpOnload === 'function' ) {{ wpOnload() }}"
        )));
        if self.interim {
            out.push_str(&inline_script("\t\t\t( function() {\n\t\t\t\ttry {\n\t\t\t\t\tvar i, links = document.getElementsByTagName( 'a' );\n\t\t\t\t\tfor ( i in links ) {\n\t\t\t\t\t\tif ( links[i].href ) {\n\t\t\t\t\t\t\tlinks[i].target = '_blank';\n\t\t\t\t\t\t}\n\t\t\t\t\t}\n\t\t\t\t} catch( er ) {}\n\t\t\t}());\n\t\t\t"));
        }
        out
    }
}

#[cfg(test)]
mod tests;
