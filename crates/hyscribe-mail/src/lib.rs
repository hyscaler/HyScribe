// SPDX-License-Identifier: AGPL-3.0-or-later

//! The emails WordPress 7.2 sends, each built as its function hands it to
//! `wp_mail()`: recipient, subject, body and headers, with every filter at
//! its default, in English, and [`Mailer`], the one `wp_mail()` that sends
//! them through the SMTP relay (ADR 0016). The caller reads the site, the
//! users and the capabilities, and makes the keys. PHP is the oracle:
//! `reference/mail/golden.sh` records every message.
//!
//! Where each one is sent from, once its action has committed:
//! - [`retrieve_password`]: hs-admin's password reset for users (bulk and
//!   Ajax, `hyscribe-http`'s `saves/users.rs` and `saves/user_edit.rs`) and
//!   the lost password form (`login/reset.rs`), each waited for
//! - [`new_user_to_admin`], [`new_user_to_user`]: Add User
//!   (`edit_user_created_user`) and the registration form (`register_new_user`,
//!   `login/reset.rs`)
//! - [`email_change_request`]: one's own profile save (`saves/user_edit.rs`)
//! - [`new_admin_email`], [`admin_email_changed`]: the General settings save
//!   and the `adminhash` confirmation (`saves/options.rs`)
//! - the notice of `after_password_reset` (`login/reset.rs`), [`password_reset_to_admin`]
//! - [`notify_postauthor`], [`notify_moderator`]: `comment_post` of the
//!   comment form (`comment_post.rs`); hs-admin's replies send none yet
//! - [`password_changed`], [`email_changed`]: `wp_update_user()` of Edit
//!   User and the profile (`saves/user_edit.rs`) and of the REST API's
//!   user updates (`rest/writes.rs`)
//! - not sent yet: [`application_password_created`], for the REST API's
//!   application password creation, which is not ported
//! - [`request_confirmed`]: the confirmation link of a personal data request
//!   (`login/reset.rs`)
//! - [`user_request_named`]: a new or repeated confirmation request
//!   (`admin/saves/requests.rs`), [`erasure_fulfilled`] and [`export_ready`]
//!   on completing the work (`admin/privacy.rs`)

mod attachment;
mod comments;
mod decode;
mod ext_hooks;
mod headers;
mod hooks;
mod mailer;
mod privacy;
mod transport;
mod unsubscribe;
mod users;

pub use attachment::Attachment;
pub use comments::{Comment, Post, PostAuthor, notify_moderator, notify_postauthor};
pub use decode::wp_specialchars_decode;
pub use ext_hooks::ExtHooks;
pub use headers::{Headers, breaks_line, parse as parse_headers};
pub use hooks::{Hooks, NoHooks};
pub use mailer::{Mailer, Outgoing, Recipient};
pub use privacy::{
    Action, erasure_fulfilled, export_ready, request_confirmed, user_request, user_request_named,
};
pub use unsubscribe::Unsubscribe;
pub use users::{
    User, admin_email_changed, application_password_created, email_change_request, email_changed,
    new_admin_email, new_user_to_admin, new_user_to_user, password_changed,
    password_reset_to_admin, retrieve_password,
};

use hyscribe_kses::str_replace;

/// One `wp_mail()` call's arguments.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mail {
    /// The recipient's address.
    pub to: Vec<u8>,
    /// The subject.
    pub subject: Vec<u8>,
    /// The plain text body.
    pub message: Vec<u8>,
    /// Headers, one per `\n` terminated line; empty for `wp_mail()`'s own.
    pub headers: Vec<u8>,
    /// The files attached, in order.
    pub attachments: Vec<Attachment>,
}

impl Mail {
    /// The bytes it holds.
    pub fn size(&self) -> usize {
        let parts = [&self.to, &self.subject, &self.message, &self.headers];
        let files = self.attachments.iter().flat_map(|file| &file.bytes);
        let files = files.map(|bytes| bytes.len());
        parts.iter().map(|part| part.len()).chain(files).sum()
    }
}

/// What every message reads of the site.
#[derive(Debug, Clone, Copy)]
pub struct Site<'a> {
    /// The `blogname` option as stored, which `esc_html()` encoded.
    pub name: &'a [u8],
    /// `home_url()`.
    pub home: &'a [u8],
    /// `site_url()` in the login scheme, without a trailing slash.
    pub site: &'a [u8],
    /// `admin_url()`, ending in `/wp-admin/`.
    pub admin: &'a [u8],
    /// The `admin_email` option.
    pub admin_email: &'a [u8],
}

impl Site<'_> {
    /// `wp_specialchars_decode( get_option( 'blogname' ), ENT_QUOTES )`.
    fn title(&self) -> Vec<u8> {
        wp_specialchars_decode(self.name, true)
    }
}

/// `[%s] $what`, the subject of most messages.
fn subject(title: &[u8], what: &[u8]) -> Vec<u8> {
    [b"[", title, b"] ", what].concat()
}

/// `str_replace()` of each `###NAME###` placeholder in turn.
fn fill(text: &[u8], values: &[(&[u8], &[u8])]) -> Vec<u8> {
    values.iter().fold(text.to_vec(), |text, (name, value)| {
        str_replace(&text, &[b"###", *name, b"###"].concat(), value)
    })
}

/// A message to `to` with no headers of its own.
fn mail(to: &[u8], subject: Vec<u8>, message: Vec<u8>) -> Mail {
    Mail {
        to: to.to_vec(),
        subject,
        message,
        headers: Vec::new(),
        attachments: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
