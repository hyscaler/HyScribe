// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_authenticate()`: the `authenticate` filter with core's callbacks,
//! which a site adds to or replaces, and the extensions' among them, then
//! `wp_login_failed`. An extension only refuses: it never signs anyone in,
//! and an extension's answer that is not an error changes nothing.

use std::cell::RefCell;

use hyscribe_kses::esc_html;
use hyscribe_model::form_errors::{wp_error, wp_user};
use hyscribe_model::hooks::{CoreFilter, apply_filters_among_untyped_with, do_action};
use hyscribe_phpser::{Value, is_empty_string, php_trim};
use hyscribe_render::formatting::{is_email, sanitize_user};
use hyscribe_render::kses::refusal_messages;

use super::{Notice, Session, Site, User, error, lost_password};

/// The code of an error an extension refused with: its own is not kept,
/// only its messages, which the screen prints.
const EXTENSION_CODE: &str = "extension_check";

/// A `WP_User` as the login hooks pass it on: its ID and `user_login`.
#[derive(Clone)]
pub struct Account {
    /// `ID`.
    pub id: u64,
    /// `user_login`.
    pub login: Vec<u8>,
}

/// What an `authenticate` callback is passed and returns.
pub enum Authenticated {
    /// `null`: no callback has decided.
    Undecided,
    /// A `WP_User`: the credentials are good.
    User(Account),
    /// A `WP_Error`.
    Error(Vec<Notice>),
}

/// An `authenticate` callback: `( $user, $username, $password )`.
pub type Callback<'a> = Box<dyn Fn(Authenticated, &[u8], &[u8]) -> Authenticated + 'a>;

struct Filter<'a> {
    name: &'static str,
    priority: i32,
    callback: Callback<'a>,
}

/// The `authenticate` filter's callbacks, in the order they run.
pub struct Authenticate<'a>(Vec<Filter<'a>>);

impl<'a> Authenticate<'a> {
    /// `add_filter( 'authenticate', $callback, $priority )`: after the
    /// callbacks of a lower or the same priority.
    pub fn add(&mut self, name: &'static str, priority: i32, callback: Callback<'a>) {
        let at = self.0.partition_point(|filter| filter.priority <= priority);
        self.0.insert(
            at,
            Filter {
                name,
                priority,
                callback,
            },
        );
    }

    /// The callback `name` replaced at its priority; false for none.
    pub fn replace(&mut self, name: &str, callback: Callback<'a>) -> bool {
        let found = self.0.iter_mut().find(|filter| filter.name == name);
        found.map(|filter| filter.callback = callback).is_some()
    }

    /// `apply_filters( 'authenticate', null, $username, $password )` over
    /// core's callbacks, what they decide, and the messages the extensions'
    /// callbacks refused with. The extensions are handed the username and an
    /// empty password, never the password, and run only for a username and
    /// a password both given, where core would refuse a blank field alone.
    fn apply(&self, username: &[u8], password: &[u8]) -> (Authenticated, Vec<String>) {
        let state = RefCell::new(Authenticated::Undecided);
        let refused = RefCell::new(Vec::new());
        let last = RefCell::new(Value::Null);
        let observe = |answer: &Value| {
            if *answer != *last.borrow() {
                refused.borrow_mut().extend(refusal_messages(answer));
                *last.borrow_mut() = answer.clone();
            }
        };
        let core: Vec<CoreFilter<'_>> = self
            .0
            .iter()
            .map(|filter| {
                let step = |answer: Value| {
                    observe(&answer);
                    let before = state.replace(Authenticated::Undecided);
                    let after = (filter.callback)(before, username, password);
                    let shown = shown(&after);
                    *state.borrow_mut() = after;
                    *last.borrow_mut() = shown.clone();
                    shown
                };
                (
                    filter.priority,
                    Box::new(step) as Box<dyn FnOnce(Value) -> Value + '_>,
                )
            })
            .collect();
        let blank = is_empty_string(username) || is_empty_string(password);
        let given = || vec![Value::String(username.to_vec()), Value::String(Vec::new())];
        let answer = match blank {
            true => core
                .into_iter()
                .fold(Value::Null, |value, (_, step)| step(value)),
            false => apply_filters_among_untyped_with("authenticate", Value::Null, given, core),
        };
        observe(&answer);
        (state.into_inner(), refused.into_inner())
    }
}

/// `$user` as the extensions are handed it.
fn shown(user: &Authenticated) -> Value {
    match user {
        Authenticated::Undecided => Value::Null,
        Authenticated::User(account) => wp_user(account.id, Some(&account.login)),
        Authenticated::Error(errors) => error_of(errors),
    }
}

/// `errors` as the `WP_Error` the extensions are handed.
pub fn error_of(errors: &[Notice]) -> Value {
    let pairs: Vec<(&str, &str)> = errors.iter().map(Notice::error).collect();
    wp_error(&pairs)
}

/// What the extensions refuse a user core found with at
/// `wp_authenticate_user`, before its password is checked, so a refusal
/// tells nothing of it; they are handed an empty password.
fn held(user: &User) -> Vec<String> {
    let shown = wp_user(user.id, Some(&user.login));
    let password = || vec![Value::String(Vec::new())];
    let answer =
        apply_filters_among_untyped_with("wp_authenticate_user", shown, password, Vec::new());
    refusal_messages(&answer)
}

/// The errors an extension's messages make.
fn refusal(messages: Vec<String>) -> Vec<Notice> {
    let notices = messages.into_iter();
    notices.map(|text| error(EXTENSION_CODE, text)).collect()
}

/// The result of `wp_check_password()` for a `user` found by its `kind` of
/// name, unless an extension refuses the user first.
fn checked(
    site: &dyn Site,
    (user, password): (User, &[u8]),
    (kind, name): (&str, &[u8]),
    secure: bool,
) -> Authenticated {
    let refused = held(&user);
    if !refused.is_empty() {
        return Authenticated::Error(refusal(refused));
    }
    if site.check_password(&user, password) {
        return Authenticated::User(Account {
            id: user.id,
            login: user.login,
        });
    }
    Authenticated::Error(vec![error(
        "incorrect_password",
        format!(
            "<strong>Error:</strong> The password you entered for the {kind} <strong>{}</strong> is incorrect.{}",
            esc_html(name),
            lost_password(site, secure)
        ),
    )])
}

/// The errors of a blank field: `name`'s, the password's, or both.
fn blank(user: Authenticated, name: (&[u8], &str), password: &[u8]) -> Authenticated {
    if let Authenticated::Error(_) = user {
        return user;
    }
    let mut errors = Vec::new();
    if is_empty_string(name.0) {
        let text = format!("<strong>Error:</strong> The {} field is empty.", name.1);
        errors.push(error("empty_username", text));
    }
    if is_empty_string(password) {
        let text = "<strong>Error:</strong> The password field is empty.";
        errors.push(error("empty_password", text.into()));
    }
    Authenticated::Error(errors)
}

/// Core's callbacks, `wp_authenticate_cookie()` as `wp_signon()` adds it,
/// with `session` as the auth cookie and `secure` as `force_ssl_admin()`.
pub(super) fn core<'a>(site: &'a dyn Site, session: &'a Session, secure: bool) -> Authenticate<'a> {
    let mut filters = Authenticate(Vec::new());
    filters.add(
        "wp_authenticate_username_password",
        20,
        Box::new(move |user, username, password| {
            if let Authenticated::User(_) = user {
                return user;
            }
            if is_empty_string(username) || is_empty_string(password) {
                return blank(user, (username, "username"), password);
            }
            match site.user_by_login(username) {
                Some(found) => checked(site, (found, password), ("username", username), secure),
                None => Authenticated::Error(vec![error(
                    "invalid_username",
                    format!(
                        "<strong>Error:</strong> The username <strong>{}</strong> is not registered on this site. If you are unsure of your username, try your email address instead.",
                        esc_html(username)
                    ),
                )]),
            }
        }),
    );
    filters.add(
        "wp_authenticate_email_password",
        20,
        Box::new(move |user, email, password| {
            if let Authenticated::User(_) = user {
                return user;
            }
            if is_empty_string(email) || is_empty_string(password) {
                return blank(user, (email, "email"), password);
            }
            if !is_email(email) {
                return user;
            }
            match site.user_by_email(email) {
                Some(found) => checked(site, (found, password), ("email address", email), secure),
                None => Authenticated::Error(vec![error(
                    "invalid_email",
                    "Unknown email address. Check again or try your username.".into(),
                )]),
            }
        }),
    );
    filters.add(
        "wp_authenticate_cookie",
        30,
        Box::new(move |user, username, password| {
            let empty = is_empty_string(username) && is_empty_string(password);
            match session {
                _ if matches!(user, Authenticated::User(_)) || !empty => user,
                Session::User(account) => Authenticated::User(account.clone()),
                Session::Expired => Authenticated::Error(vec![error(
                    "expired_session",
                    "Please log in again.".into(),
                )]),
                Session::None => user,
            }
        }),
    );
    // A single site marks no user as a spammer.
    filters.add(
        "wp_authenticate_spam_check",
        99,
        Box::new(|user, _, _| user),
    );
    filters
}

/// `wp_authenticate()` over `filters`, firing `wp_login_failed` for a
/// failure other than a blank field. An extension's refusal is what the
/// screen shows whatever core decided. It ends a login core accepted, which
/// then counts for no one: no `wp_login`, no failure and no trust for the
/// address; where core refused, core's failure counts as before. The
/// extensions' `wp_login_failed` is handed what the screen shows, as PHP's.
pub(super) fn wp_authenticate(
    site: &dyn Site,
    filters: &Authenticate,
    username: &[u8],
    password: &[u8],
) -> Result<Account, Vec<Notice>> {
    let username = sanitize_user(username);
    let (core, refused) = filters.apply(&username, php_trim(password));
    let decided = !matches!(core, Authenticated::Undecided);
    // What the screen shows instead of what failed, when an extension refused.
    let (failure, instead) = match (core, refused.is_empty()) {
        (Authenticated::User(account), true) => return Ok(account),
        (Authenticated::User(_), false) => {
            let shown = refusal(refused);
            failed(&username, &shown);
            return Err(shown);
        }
        (Authenticated::Undecided, true) => {
            let failed = error(
                "authentication_failed",
                "<strong>Error:</strong> Invalid username, email address or incorrect password."
                    .into(),
            );
            (vec![failed], None)
        }
        (Authenticated::Undecided, false) => (refusal(refused), None),
        // The screen shows the refusal whatever core decided, so it never
        // tells a right password from a wrong one; core's failure counts.
        (Authenticated::Error(errors), true) => (errors, None),
        (Authenticated::Error(errors), false) => (errors, Some(refusal(refused))),
    };
    let code = failure.first().map(|e| e.code);
    let counts = !matches!(code, Some("empty_username" | "empty_password"));
    // An extension that held a user before its password was checked refuses
    // for no one, as above.
    if counts && !(code == Some(EXTENSION_CODE) && decided) {
        site.wp_login_failed(&username, &failure);
    }
    let shown = instead.unwrap_or(failure);
    if counts {
        failed(&username, &shown);
    }
    Err(shown)
}

/// `do_action( 'wp_login_failed', $username, $error )` for the extensions.
fn failed(username: &[u8], errors: &[Notice]) {
    let name = Value::String(username.to_vec());
    do_action("wp_login_failed", &[&name, &error_of(errors)]);
}

#[cfg(test)]
mod tests;
