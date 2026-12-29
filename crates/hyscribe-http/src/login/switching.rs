// SPDX-License-Identifier: AGPL-3.0-or-later

//! User switching (ADR 0042): a person acts as another user, on a session
//! that records whose it is, and comes back to their own. Off unless
//! `USER_SWITCHING` is on.

use axum::http::{HeaderValue, StatusCode, header};
use hyscribe_admin::actions::Asked as Action;
use hyscribe_admin::assets::Urls;
use hyscribe_admin::login::{Request, Site as LoginSite};
use hyscribe_auth::caps::User as Capabilities;
use hyscribe_auth::cookie::{generate_auth_cookie, parse_auth_cookie};
use hyscribe_auth::sessions::{Origin, Person, Sessions, Standing, Switched};
use hyscribe_model::{Credentials, hooks};
use hyscribe_phpser::{Value, absint, addslashes};
use hyscribe_render::date::{Zone, format_unix};

use super::{
    Asked, LoginReads, Names, YEAR, agent, auth_cookies, cookie, cookies, expiration, is_ssl,
    redirected, remembered, salts, set_cookie,
};

/// The actions of `/hs-login`, named as the plugin User Switching names them.
const TO: &str = "switch_to_user";
const BACK: &str = "switch_to_olduser";

/// What a refused person is shown; the log says why.
const REFUSED: &str = "Could not switch users.";

/// What a switched person is shown where another person's secrets are.
pub(crate) const CLOSED: &str = "You are acting as another user, whose password, email address, sessions and personal data are closed to you. Switch back first.";

type Headers = Vec<(header::HeaderName, String)>;

/// The headers to send, or why the person stays who they are.
type Done = Result<String, &'static str>;

impl LoginReads<'_> {
    /// Whether the session `token` of user `id` lets them in: their own, or
    /// a switched one that still may be.
    pub(super) fn admits(&self, id: u64, token: &[u8]) -> bool {
        match self.standing(id, token) {
            None => false,
            Some(Standing::Own) => true,
            Some(Standing::Switched(from)) => self.may_go_on(&from, id),
        }
    }

    fn standing(&self, id: u64, token: &[u8]) -> Option<Standing> {
        let sessions = self.site.sessions.as_ref();
        sessions.and_then(|sessions| sessions.standing(id, token, self.now))
    }

    /// The sessions, where switching is on.
    fn switching(&self) -> Option<&Sessions> {
        let sessions = self.site.sessions.as_deref();
        sessions.filter(|_| self.site.user_switching)
    }

    /// Checked on every request: a switch lasts while the person's own
    /// session does, and while they may still edit user `id` and do all that
    /// `id` may.
    fn may_go_on(&self, from: &Switched, id: u64) -> bool {
        let found = self.switching().zip(self.person(from.user));
        let stands =
            found.is_some_and(|(sessions, user)| sessions.stands(from, person_of(&user), self.now));
        stands && self.outranks(from.user, id) && edits(self, &self.capabilities(from.user), id)
    }

    /// User `id` with their password's hash.
    fn person(&self, id: u64) -> Option<Credentials> {
        self.find(id).then(|| self.found(id)).flatten()
    }

    fn capabilities(&self, id: u64) -> Capabilities {
        Capabilities::load(self, self.site.db.prefix(), id)
    }

    /// Whether `person` edits users and holds all that user `id` holds, as
    /// stored.
    fn outranks(&self, person: u64, id: u64) -> bool {
        let person = self.capabilities(person);
        if !person.holds("edit_users") {
            return false;
        }
        let target = self.capabilities(id);
        (!target.holds_role("administrator") || person.holds_role("administrator"))
            && person.covers(&target)
    }

    /// Whose the current session is, where another person switched to it.
    pub(crate) fn switched(&self) -> Option<Switched> {
        self.switched_at(self.current.0, &self.current.1)
    }

    /// [`LoginReads::switched`] of user `id` at their session `token`.
    pub(crate) fn switched_at(&self, id: u64, token: &[u8]) -> Option<Switched> {
        self.switching()?;
        match self.standing(id, token)? {
            Standing::Own => None,
            Standing::Switched(from) => Some(from),
        }
    }

    /// The link that switches the current user, whose capabilities are
    /// `caps`, to user `id`, as HTML; `None` where they may not.
    pub(crate) fn switch_url(&self, caps: &Capabilities, id: u64) -> Option<String> {
        let may = self.switching().is_some()
            && id != self.current.0
            && self.switched().is_none()
            && edits(self, caps, id)
            && self.outranks(self.current.0, id);
        may.then(|| {
            let nonce = self.nonce(&format!("{TO}_{id}"));
            self.login_url(&format!(
                "?action={TO}&amp;user_id={id}&amp;_wpnonce={nonce}"
            ))
        })
    }

    /// Who the current user switched from, and the link back to them, as
    /// HTML.
    pub(crate) fn switch_back(&self) -> Option<hyscribe_admin::admin_bar::SwitchBack> {
        let from = self.switched()?.user;
        let user = self.reads.wait(self.site.db.user(from));
        let text = |text: &[u8]| String::from_utf8_lossy(text).into_owned();
        let nonce = self.nonce(&format!("{BACK}_{from}"));
        user.map(|user| hyscribe_admin::admin_bar::SwitchBack {
            name: format!("{} ({})", text(&user.display_name), text(&user.login)),
            url: self.login_url(&format!("?action={BACK}&amp;_wpnonce={nonce}")),
        })
    }

    /// The key that signs the cookie back. Made of a salt no extension is
    /// given, and of its own, so neither cookie stands for the other.
    fn back_key(&self) -> Option<Vec<u8>> {
        let salt = self.salt("logged_in");
        salt.map(|salt| [&salt[..], b"hyscribe_switch_back"].concat())
    }

    fn named(&self, id: u64) -> String {
        let user = self.reads.wait(self.site.db.user(id));
        let login = user.map(|user| String::from_utf8_lossy(&user.login).into_owned());
        login.map_or(format!("{id} (no such user)"), |login| {
            format!("{id} {login:?}")
        })
    }

    fn acting_as(&self, from: u64) -> String {
        let user = self.named(self.current.0);
        format!("{user}, switched from user {}", self.named(from))
    }

    /// The acting user's ID, with both logins and the person's ID during a switch.
    pub(crate) fn actor_for_log(&self) -> String {
        match self.switched() {
            Some(from) => self.acting_as(from.user),
            None => self.current.0.to_string(),
        }
    }

    /// Keeps what a switch came to in the log, with both users by ID and
    /// login and the client's address.
    fn log_switch(&self, what: &str, person: String, other: u64) {
        let client = self.address();
        let client = client.map_or("an unknown address".into(), |ip| ip.to_string());
        let time = format_unix("c", self.now, Zone::Utc);
        let line = format!(
            "{time} user switching: {what}: user {person}, other user {}, from {client}",
            self.named(other)
        );
        eprintln!("{line}");
        #[cfg(test)]
        self.site.switches.lock().unwrap().push(line);
    }
}

fn person_of(user: &Credentials) -> Person<'_> {
    Person {
        user: user.id,
        pass: &user.pass,
    }
}

/// `current_user_can( 'edit_user', $id )`, the extensions' filters included.
fn edits(reads: &LoginReads, caps: &Capabilities, id: u64) -> bool {
    let id = i64::try_from(id).unwrap_or(0);
    caps.has_cap(reads, "edit_user", &[Value::Int(id)])
}

/// `/hs-login`'s switching actions; `None` for any other, or with switching
/// off.
pub(super) fn answer(
    reads: &LoginReads,
    names: &Names,
    asked: &Asked,
    request: &Request,
    headers: &mut Headers,
) -> Option<(StatusCode, Vec<u8>)> {
    let sessions = reads.switching()?;
    let me = reads.current.0;
    let given = request.request("_wpnonce").map(Value::to_php_string);
    let verified = |action: &str| {
        let nonce = given.as_deref().unwrap_or_default();
        reads.verify_nonce(nonce, action)
    };
    let (other, from, done) = match request.request("action").and_then(Value::as_bytes)? {
        action if action == TO.as_bytes() => {
            let id = request.request("user_id").map_or(0, absint);
            let valid = verified(&format!("{TO}_{id}"));
            let from = reads.switched();
            let done = match valid {
                true if from.is_some() => Err("they are switched already"),
                true => switch_to((reads, sessions), names, asked, id, headers),
                false => Err("the link expired or is not theirs"),
            };
            (id, from, done)
        }
        action if action == BACK.as_bytes() => {
            let from = reads.switched();
            let person = from.as_ref().map_or(0, |from| from.user);
            let done = match from {
                None => Err("they are not switched, or no longer"),
                Some(from) if verified(&format!("{BACK}_{person}")) => {
                    switch_back((reads, sessions), names, asked, &from, headers)
                }
                Some(_) => Err("the link expired or is not theirs"),
            };
            (person, None, done)
        }
        _ => return None,
    };
    Some(match done {
        Ok(location) => redirected(headers, location),
        Err(why) => {
            // A stranger's try names nobody, and would let them fill the log.
            if me != 0 {
                let user = match from {
                    Some(from) => reads.acting_as(from.user),
                    None => reads.named(me),
                };
                reads.log_switch(&format!("refused, {why}"), user, other);
            }
            let title = "WordPress &rsaquo; Error";
            let page = hyscribe_admin::die::page(LoginSite::public(reads), title, REFUSED);
            (StatusCode::FORBIDDEN, page)
        }
    })
}

/// The current user switched to user `id`, past the nonce: where they go.
fn switch_to(
    (reads, sessions): (&LoginReads, &Sessions),
    names: &Names,
    asked: &Asked,
    id: u64,
    headers: &mut Headers,
) -> Done {
    let (me, token) = &reads.current;
    if id == *me {
        return Err("it is their own account");
    }
    let Some(target) = reads.person(id) else {
        return Err("there is no such user");
    };
    let (person, caps) = (reads.capabilities(*me), reads.capabilities(id));
    if !edits(reads, &person, id) {
        return Err("they may not edit the user");
    }
    if !reads.outranks(*me, id) || !person.covers_filtered(reads, &caps) {
        return Err("the user may do what they may not");
    }
    let secure = is_ssl(reads.site);
    let jar = asked.headers.get_all(header::COOKIE).iter();
    let jar = cookies(jar.map(HeaderValue::as_bytes));
    let remember = remembered(reads, cookie(&jar, &names.logged_in()));
    let origin = Origin {
        ip: b"",
        ua: agent(&asked.headers),
        login: reads.now,
    };
    let limit = (id, expiration(reads.now, remember));
    let user = reads.found(*me);
    let keys = salts(reads, secure).zip(reads.back_key());
    let started = user.zip(keys).and_then(|(user, keys)| {
        let at = (person_of(&user), &token[..]);
        let started = sessions.switch_to(at, limit, remember, &origin);
        started.ok().flatten().map(|started| (user, keys, started))
    });
    let Some((user, (salts, key), (session, back))) = started else {
        return Err("the session could not be kept");
    };
    hooks::do_action("clear_auth_cookie", &[]);
    let lasts = (session.expiration, remember);
    let session_of = (&target, session.token.as_bytes());
    let mut sent = auth_cookies(reads, names, session_of, lasts, secure, salts);
    let value = generate_auth_cookie(
        &user.login,
        &user.pass,
        session.expiration,
        back.as_bytes(),
        &key,
    );
    let expires = if remember { session.expiration } else { 0 };
    sent.push(set_cookie(
        &names.switch_back(),
        &value,
        (expires, reads.now),
        &names.login_path(),
        secure,
    ));
    headers.extend(sent.into_iter().map(|c| (header::SET_COOKIE, c)));
    // The plugin's action, whose tokens are handed empty as `set_auth_cookie`'s.
    hooks::do_action(TO, &[&id, me, &"", &""]);
    reads.log_switch("switched", reads.named(*me), id);
    Ok(match caps.has_cap(reads, "read", &[]) {
        true => reads.admin_url(""),
        false => reads.home_url(),
    })
}

/// The person `from` records back at their own session, past the nonce:
/// where they go.
fn switch_back(
    (reads, sessions): (&LoginReads, &Sessions),
    names: &Names,
    asked: &Asked,
    from: &Switched,
    headers: &mut Headers,
) -> Done {
    let (me, token) = &reads.current;
    let secure = is_ssl(reads.site);
    let jar = asked.headers.get_all(header::COOKIE).iter();
    let jar = cookies(jar.map(HeaderValue::as_bytes));
    let given = cookie(&jar, &names.switch_back()).and_then(parse_auth_cookie);
    let person = reads.found(from.user).zip(given.zip(reads.back_key()));
    let person = person.filter(|(user, (given, key))| {
        given.username == user.login && given.is_valid(&user.pass, key, reads.now, asked.post)
    });
    let Some((user, (given, _))) = person else {
        return Err("the browser has no valid cookie back");
    };
    let started = salts(reads, secure).and_then(|salts| {
        let to = (person_of(&user), given.token);
        let back = sessions.switch_back((*me, token), to, reads.now);
        back.ok().flatten().map(|session| (salts, session))
    });
    let Some((salts, session)) = started else {
        return Err("their own session is over");
    };
    hooks::do_action("clear_auth_cookie", &[]);
    let lasts = (session.expiration, from.remember);
    let session_of = (&user, session.token.as_bytes());
    let mut sent = auth_cookies(reads, names, session_of, lasts, secure, salts);
    sent.push(expired_back(names, reads.now, secure));
    headers.extend(sent.into_iter().map(|c| (header::SET_COOKIE, c)));
    hooks::do_action("switch_back_user", &[&user.id, me, &"", &""]);
    reads.log_switch("switched back", reads.named(user.id), *me);
    let lists = reads
        .capabilities(user.id)
        .has_cap(reads, "list_users", &[]);
    Ok(reads.admin_url(if lists { "users.php" } else { "" }))
}

/// The end of a switch by logging out: the cookie back, expired; none where
/// the session is not a switched one.
pub(super) fn logged_out(reads: &LoginReads, names: &Names) -> Option<String> {
    let from = reads.switched()?;
    let person = reads.named(from.user);
    reads.log_switch("logged out while switched", person, reads.current.0);
    Some(expired_back(names, reads.now, is_ssl(reads.site)))
}

/// Whether a switched person asks hs-admin's `screen` for what is the other
/// user's own: a new password or address, a mail that resets the password,
/// the end of their other sessions, or an export of personal data.
pub(crate) fn closed(reads: &LoginReads, screen: &str, asked: &Action) -> bool {
    let me = asked.user;
    let own = |id: Option<&Value>| {
        let id = id.map_or(0, absint);
        id == 0 || id == me
    };
    let filled = |name: &str| {
        let value = asked.post(name).map(Value::to_php_string);
        value.is_some_and(|value| !value.is_empty())
    };
    // As the save compares it with the stored one.
    let moves = || {
        let email = asked
            .post("email")
            .map(|email| addslashes(&email.to_php_string()));
        let user = reads.reads.wait(reads.site.db.user(me));
        email.is_some_and(|email| user.is_none_or(|user| user.email != email))
    };
    let asks = match screen {
        "export-personal-data" => true,
        "admin-ajax" => match &hyscribe_admin::actions::action(screen, asked)[..] {
            b"wp-privacy-export-personal-data" => true,
            b"destroy-sessions" | b"send-password-reset" => own(asked.post("user_id")),
            _ => false,
        },
        "profile" | "user-edit" if screen == "profile" || own(asked.request("user_id")) => {
            let link = ["newuseremail", "dismiss"].map(|name| asked.get(name).is_some());
            link.contains(&true) || filled("pass1") || filled("pass2") || moves()
        }
        _ => false,
    };
    asks && reads.switched().is_some()
}

fn expired_back(names: &Names, now: i64, secure: bool) -> String {
    let gone = (now - YEAR, now);
    set_cookie(
        &names.switch_back(),
        b" ",
        gone,
        &names.login_path(),
        secure,
    )
}

#[cfg(test)]
pub(crate) mod tests;
