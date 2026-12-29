// SPDX-License-Identifier: AGPL-3.0-or-later

//! A visitor's account (SDK 0.9's `users`): created, signed in and out and
//! changed by its own user, as a shop's checkout and account pages do.
//! Passwords are hashed and checked here, sessions made here: the
//! extension is handed neither.

use std::net::IpAddr;
use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, header};
use hyscribe_admin::login::{Session, wp_signon};
use hyscribe_auth::caps::User as Capabilities;
use hyscribe_auth::sessions::Standing;
use hyscribe_ext::{Caps, Grants, NotDone, SignedOn};
use hyscribe_phpser::{addslashes, is_empty_string};
use hyscribe_write::Read;
use hyscribe_write::users::{UserData, create_account, wp_update_user};
use tokio::runtime::Handle;

use super::{Can, Live, READ_ONLY, Viewer, Work, failed, lock, refused, user_can};
use crate::Site;
use crate::comment_post::{Unnamed, client_ip};
use crate::login::{self, Keeping, LoginReads, Names};
use crate::mail::{Outbox, queue_changes};

/// What an account call answers where no request waits for its answer.
const NO_ANSWER: &str = "no answer is sent from here";

/// What a session call answers while a transaction could still undo what it
/// rests on.
const UNSETTLED: &str = "a session starts outside a transaction and a save's hooks";

/// What a call answers when the session or its cookies could not be made.
const NOT_KEPT: &str = "the session could not be kept";

/// What a call answers a person switched to another user for a session, or
/// for that user's login, password or address.
pub(super) const SWITCHED: &str = "a switched person switches back first";

/// The code past the registration limits, `register_new_user()`'s own for an
/// account it could not make.
const LIMITED: &str = "registerfail";

/// Who sent a request: whom the login limits count, the browser a session
/// records, and the logged in cookie, whose lifetime a renewed one keeps.
pub(crate) struct Visit {
    client: Result<Option<IpAddr>, Unnamed>,
    agent: Vec<u8>,
    logged_in: Option<Vec<u8>>,
}

impl Visit {
    /// The request with `headers`, from the socket's `peer`.
    pub(crate) fn of(site: &Site, headers: &HeaderMap, peer: Option<IpAddr>) -> Visit {
        let jar = headers.get_all(header::COOKIE).iter();
        let jar = login::cookies(jar.map(HeaderValue::as_bytes));
        let name = Names::new(site).logged_in();
        Visit {
            client: client_ip(site, headers, peer),
            agent: login::agent(headers).to_vec(),
            logged_in: login::cookie(&jar, &name).map(<[u8]>::to_vec),
        }
    }
}

mod customers;

impl Viewer {
    /// `wp_set_current_user( $user )` for the rest of the request.
    fn becomes(&self, user: u64, can: Can) {
        if let Some(rest) = lock(&self.rest).as_mut() {
            *rest = (user, can);
        }
        *lock(&self.logged_in) = Some((user, false));
    }

    fn set_cookies(&self, cookies: Vec<String>) {
        *lock(&self.cookies) = cookies;
    }
}

/// `$userdata` with `fields` as typed, slashed as `$_POST` holds them.
fn user_fields(id: u64, role: Option<&str>, fields: &[(String, String)]) -> UserData {
    let field = |name: &str| {
        let given = fields.iter().rev().find(|(field, _)| field == name);
        given.map(|(_, value)| addslashes(value.as_bytes()))
    };
    UserData {
        id,
        user_login: field("user_login"),
        user_pass: field("user_pass"),
        user_email: field("user_email"),
        first_name: field("first_name"),
        last_name: field("last_name"),
        display_name: field("display_name"),
        role: role.map(|role| role.as_bytes().to_vec()),
        ..UserData::default()
    }
}

/// Why no account is created with `role`, whose capabilities are `held` as
/// it is about to be: none when it holds no more than it may.
fn barred(role: &str, held: Option<Caps>, grants: &Grants) -> Option<String> {
    let Some(held) = held else {
        return Some(format!("the site has no role {role}"));
    };
    let more = held.iter().find(|(cap, on)| *on && !grants.modest(cap));
    more.map(|(cap, _)| {
        format!("role {role} holds {cap}: an account is created with read and the extension's own capabilities only")
    })
}

/// Whether user `id` may do more than an account `grants` creates.
fn holds_more(reads: &LoginReads, id: u64, grants: &Grants) -> bool {
    let user = Capabilities::load(reads, reads.site.db.prefix(), id);
    user.allcaps().iter().any(|(name, held)| {
        let name = name.to_php_string();
        !held.is_empty() && !grants.within(&String::from_utf8_lossy(&name))
    })
}

/// The reads are done: the error of one that failed.
fn finished(reads: LoginReads) -> Result<(), NotDone> {
    let done = reads.reads.finish();
    done.map_err(|err| NotDone::Failed(failed(err)))
}

impl Live {
    /// The site and the visitor of a request still to be answered.
    fn visited(&self) -> Result<(Arc<Site>, Arc<Visit>), NotDone> {
        self.held().map_err(NotDone::Denied)?;
        let visit = lock(&self.4.visit).clone();
        let visited = self.2.site().zip(visit);
        visited.ok_or(NotDone::Denied(NO_ANSWER.into()))
    }

    /// [`Live::visited`], with nothing written that could still be undone.
    fn settled_visit(&self) -> Result<(Arc<Site>, Arc<Visit>), NotDone> {
        if !hyscribe_ext::Site::settled(self) {
            return Err(NotDone::Denied(UNSETTLED.into()));
        }
        self.visited()
    }

    /// What the login code reads for `visit`.
    fn reads<'a>(&self, site: &'a Site, visit: &Visit) -> LoginReads<'a> {
        let mut reads = LoginReads::new(site, Handle::current(), crate::now());
        reads.counted_as(visit.client.clone());
        reads
    }

    /// Whether the request's session is one its person switched to.
    pub(super) fn switched(&self) -> bool {
        if let Some(posting) = &self.6 {
            return posting.switched;
        }
        self.10.as_ref().is_some_and(|sessions| {
            let token = lock(&self.4.token);
            let standing = sessions.standing(self.current(), &token, crate::now());
            matches!(standing, Some(Standing::Switched(_)))
        })
    }

    /// `wp_insert_user()` of a new account with `role`. Its hash makes it a
    /// password check for the login limits, and it counts for its address as
    /// an account made by registration.
    pub(super) fn create(
        &self,
        role: &str,
        fields: &[(String, String)],
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        let (site, visit) = self.visited()?;
        let (limiter, now) = (&site.limiter, crate::now());
        let named = visit.client.as_ref().ok();
        let turn = named.and_then(|client| limiter.turn(*client));
        let place = turn.as_ref().and_then(|_| limiter.checks.start());
        let client = named.copied().flatten();
        if place.is_none() || limiter.registrations_full(client, now) {
            return Ok(Err(LIMITED.into()));
        }
        let data = user_fields(0, Some(role), fields);
        let (role, grants, admin) = (role.to_string(), Arc::clone(grants), self.2.admin());
        // The role is read in the transaction that gives it.
        let create: Work<_, _> = Box::new(move |write| {
            Box::pin(async move {
                let held = Read::Action(write).role(&role).await;
                match held.map(|held| barred(&role, held, &grants)) {
                    Ok(None) => refused(create_account(write, data, admin).await).map(Ok),
                    other => other.map(|why| Err(why.unwrap_or_default())),
                }
            })
        });
        let created = self.ask(create).map_err(NotDone::Failed)?;
        let created = created.map_err(NotDone::Denied)?;
        if created.is_ok() {
            limiter.registered(client, now);
        }
        Ok(created)
    }

    /// `wp_update_user()` of the current user, their current `password`
    /// checked before a new one, and before a new address where the account
    /// may do more than a customer's: who has the address can reset the
    /// password.
    pub(super) fn change_own(
        &self,
        fields: &[(String, String)],
        password: Option<&str>,
        grants: &Grants,
    ) -> Result<Result<u64, String>, NotDone> {
        let (site, visit) = self.settled_visit()?;
        let id = self.current();
        let mut reads = self.reads(&site, &visit);
        reads.act_as(id, lock(&self.4.token).clone());
        let before: Work<_, _> =
            Box::new(move |write| Box::pin(async move { write.user(id).await }));
        let before = self.ask(before).map_err(NotDone::Failed)?;
        let Some((_, before)) = before.filter(|_| reads.find(id)) else {
            return finished(reads).map(|()| Err("invalid_user_id".into()));
        };
        let data = user_fields(id, None, fields);
        let new_pass = data
            .user_pass
            .as_deref()
            .is_some_and(|p| !is_empty_string(p));
        let mut email = fields.iter().filter(|(field, _)| field == "user_email");
        let moves = email.any(|(_, email)| email.as_bytes() != before.email);
        if (new_pass || moves) && self.switched() {
            return Err(NotDone::Denied(SWITCHED.into()));
        }
        if new_pass || moves && holds_more(&reads, id, grants) {
            let password = addslashes(password.unwrap_or_default().as_bytes());
            if is_empty_string(&password) {
                return Ok(Err("empty_password".into()));
            }
            if !reads.confirms(id, &password) {
                return Ok(Err("incorrect_password".into()));
            }
        }
        let (home, outbox) = (site.home.clone(), Outbox::new(Arc::clone(&site.mailer)));
        let update: Work<_, _> = Box::new(move |write| {
            Box::pin(async move {
                match wp_update_user(write, &data).await {
                    Ok(updated) => {
                        let told = queue_changes(write, &home, &updated, &outbox).await;
                        told.map(|()| Ok(outbox)).map_err(Into::into)
                    }
                    Err(err) => refused(Err(err)),
                }
            })
        });
        let updated = self.ask(update).map_err(NotDone::Failed)?;
        if let Ok(outbox) = &updated {
            reads.reads.block_on(outbox.send());
            let names = Names::new(&site);
            let (logged_in, secure) = (visit.logged_in.as_deref(), login::is_ssl(&site));
            let renewed = login::renewed_cookies(&reads, &names, logged_in, secure);
            // Without a session of theirs, as in an action's request, none.
            if !renewed.is_empty() && !reads.session_token().is_empty() {
                self.4.set_cookies(renewed);
            }
        }
        finished(reads).map(|()| updated.map(|_| id))
    }

    /// `wp_signon()` with the login screen's callbacks, limits and writes.
    pub(super) fn sign_in(
        &self,
        login: &str,
        password: &str,
        remember: bool,
    ) -> Result<SignedOn, NotDone> {
        let (site, visit) = self.settled_visit()?;
        if site.sessions.is_none() {
            return Err(NotDone::Failed(READ_ONLY.into()));
        }
        let reads = self.reads(&site, &visit);
        // `$_POST['pwd']` is slashed, the name is not.
        let password = addslashes(password.as_bytes());
        let given = (login.as_bytes(), &password[..]);
        // No auth cookie: a blank name and password sign no one in again.
        let signed = wp_signon(&reads, &Session::None, given, login::is_ssl(&site));
        let id = match signed {
            Ok(id) => id,
            Err(errors) => {
                finished(reads)?;
                let errors = errors.iter().map(|notice| notice.error());
                let errors = errors.map(|(code, text)| (code.to_string(), text.to_string()));
                return Ok(Err(errors.collect()));
            }
        };
        self.keep(reads, &visit, id, (remember, true))?;
        Ok(Ok(id))
    }

    /// `wp_set_current_user()` and `wp_set_auth_cookie()` of user `id`.
    pub(super) fn begin_session(&self, id: u64, remember: bool) -> Result<(), NotDone> {
        let (site, visit) = self.settled_visit()?;
        if self.switched() {
            return Err(NotDone::Denied(SWITCHED.into()));
        }
        let reads = self.reads(&site, &visit);
        reads.find(id);
        self.keep(reads, &visit, id, (remember, false))?;
        if self.current() != id {
            // The request's site holds the viewer, which holds it weakly.
            let (site, handle, now) = (Arc::downgrade(&site), Handle::current(), crate::now());
            let can: Can = Arc::new(move |cap, args| {
                let site = site.upgrade();
                site.is_some_and(|site| user_can((&site, handle.clone(), now), id, (cap, args)))
            });
            self.4.becomes(id, can);
        }
        Ok(())
    }

    /// A session of user `id`, `reads` having found them, its cookies set on
    /// the request's answer.
    fn keep(
        &self,
        reads: LoginReads,
        visit: &Visit,
        id: u64,
        (remember, signon): (bool, bool),
    ) -> Result<(), NotDone> {
        let names = Names::new(reads.site);
        let keeping = Keeping {
            remember,
            secure: login::is_ssl(reads.site),
            signon,
        };
        let cookies = login::wp_set_auth_cookie(&reads, &names, &visit.agent, (id, keeping));
        finished(reads)?;
        let cookies = cookies.ok_or(NotDone::Failed(NOT_KEPT.into()))?;
        self.4.set_cookies(cookies);
        Ok(())
    }

    /// `wp_logout()`: false where no one is logged in.
    pub(super) fn end_session(&self) -> Result<bool, NotDone> {
        let (site, visit) = self.visited()?;
        let id = self.current();
        if id == 0 {
            return Ok(false);
        }
        let mut reads = self.reads(&site, &visit);
        reads.act_as(id, lock(&self.4.token).clone());
        self.4
            .set_cookies(login::wp_logout(&reads, &Names::new(&site)));
        self.4.becomes(0, Arc::new(|_, _| false));
        Ok(true)
    }
}

#[cfg(test)]
mod tests;
