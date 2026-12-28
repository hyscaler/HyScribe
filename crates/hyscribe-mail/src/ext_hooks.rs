// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_mail()`'s hook points over the extensions' callbacks (ADR 0016, ADR
//! 0022). An extension attaches to one only with the sensitive grant for
//! its name approved, which the host's registry enforces when the callback
//! is added, so nothing here is reached by an extension without it. The
//! arrays cross as WordPress builds them, with its keys in its order, and
//! what a callback answers is read back strictly: an answer of another
//! shape, or a message larger than [`MAX_ANSWER`], leaves the message as it
//! was. The mailer checks what it takes back again, as it checks a message
//! that was never filtered.
//!
//! A callback that mails runs with no mail hooks of its own, so one that
//! calls `wp_mail()` from its own `wp_mail` filter cannot loop.
//!
//! Not served: `phpmailer_init`, which hands over PHPMailer's object (ADR
//! 0022 refuses it), embeds, and the attachments a filter adds: it may take
//! some off the message's own, which the host read under the mailing
//! extension's grants, and any other it names is dropped.

use std::any::Any;
use std::cell::{Cell, RefCell};

use hyscribe_kses::str_replace;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters, apply_filters_among_untyped_with, apply_filters_among_with,
    count_unattached, do_action, has_action, has_filter,
};
use hyscribe_phpser::{Key, Value, lookup, php_trim};

use crate::{Attachment, Hooks, Mail};

/// The most bytes of recipients, subject, body and headers an answer of a
/// `wp_mail` filter may hold: the size of a cron event's outbox.
const MAX_ANSWER: usize = 2 << 20;

/// `PHPMailer\PHPMailer\Exception::getCode()` of a message that was not sent.
const EXCEPTION_CODE: i64 = 2;

thread_local! {
    static INSIDE: Cell<bool> = const { Cell::new(false) };
    /// The message the `wp_mail` filter gave back and the array it was read
    /// from, which `pre_wp_mail` is handed as it stands, as PHP hands it.
    static FILTERED: RefCell<Option<(Mail, Value)>> = const { RefCell::new(None) };
}

/// Whether this thread is running a mail hook's callbacks, which a message
/// it sends then skips.
pub(crate) fn inside() -> bool {
    INSIDE.get()
}

/// Marks the thread as running a mail hook until dropped.
struct Entered(bool);

impl Entered {
    fn new() -> Entered {
        Entered(INSIDE.replace(true))
    }
}

impl Drop for Entered {
    fn drop(&mut self) {
        INSIDE.set(self.0);
    }
}

/// The kinds of message whose hooks carry its text to the extensions: the
/// ones that hold no key or link that signs someone in, resets a password or
/// confirms a change, which an extension must not read or edit. A kind
/// that is not listed, new ones included, is kept from them (the sender's
/// filters still run). The extensions' own mail is listed: the extension
/// wrote it.
const OPEN: [&str; 8] = [
    "extension",
    "wp_notify_moderator",
    "wp_notify_postauthor",
    "wp_password_change_notification",
    "wp_privacy_request_confirmed",
    "wp_privacy_send_erasure_fulfillment_notification",
    "wp_site_admin_email_change_notification",
    "wp_update_user",
];

/// The mail hooks, answered by the extensions that attached to them.
pub struct ExtHooks;

fn text(bytes: &[u8]) -> Value {
    Value::String(bytes.to_vec())
}

fn list(items: Vec<Value>) -> Value {
    Value::Array(
        items
            .into_iter()
            .zip(0..)
            .map(|(v, n)| (Key::Int(n), v))
            .collect(),
    )
}

/// `$attachments`: the paths as the message gave them.
fn paths(mail: &Mail) -> Value {
    let paths = mail.attachments.iter();
    list(paths.map(|file| text(file.path.as_bytes())).collect())
}

fn named(entries: Vec<(&str, Value)>) -> Vec<(Key, Value)> {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    entries
        .into_iter()
        .map(|(name, v)| (key(name), v))
        .collect()
}

/// `compact( 'to', 'subject', 'message', 'headers', 'attachments', 'embeds' )`
/// as `wp_mail()` hands it to its filters.
fn atts(mail: &Mail) -> Value {
    Value::Array(named(vec![
        ("to", text(&mail.to)),
        ("subject", text(&mail.subject)),
        ("message", text(&mail.message)),
        ("headers", text(&mail.headers)),
        ("attachments", paths(mail)),
        ("embeds", list(Vec::new())),
    ]))
}

/// A header line's name and content, each trimmed, `None` for a line without
/// a colon.
fn header(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let mut parts = php_trim(line).splitn(2, |&b| b == b':');
    match (parts.next(), parts.next()) {
        (Some(name), Some(content)) => Some((php_trim(name), php_trim(content))),
        _ => None,
    }
}

/// The headers `wp_mail()` keeps in its `$headers` once it has read the
/// ones it understands: each other one by name, the last of a name winning.
fn others(headers: &[u8]) -> Value {
    let mut kept: Vec<(Key, Value)> = Vec::new();
    let lines = str_replace(headers, b"\r\n", b"\n");
    for line in lines.split(|&b| b == b'\n') {
        let Some((name, content)) = header(line) else {
            continue;
        };
        let known = [&b"from"[..], b"content-type", b"cc", b"bcc", b"reply-to"];
        if known.contains(&name.to_ascii_lowercase().as_slice()) {
            continue;
        }
        let key = Key::from_php_string(name.to_vec());
        let content = text(php_trim(content));
        match kept.iter_mut().find(|(known, _)| *known == key) {
            Some(slot) => slot.1 = content,
            None => kept.push((key, content)),
        }
    }
    Value::Array(kept)
}

/// `$mail_data` of `wp_mail_succeeded` and `wp_mail_failed`: the recipients
/// split as `wp_mail()` splits them, and the headers it kept.
fn data(mail: &Mail) -> Vec<(&'static str, Value)> {
    let to = mail.to.split(|&b| b == b',').map(text).collect();
    vec![
        ("to", list(to)),
        ("subject", text(&mail.subject)),
        ("message", text(&mail.message)),
        ("headers", others(&mail.headers)),
        ("attachments", paths(mail)),
        ("embeds", list(Vec::new())),
    ]
}

/// `new WP_Error( 'wp_mail_failed', $why, $mail_data )` with the code of the
/// exception added, as PHP's serialization holds it.
fn error(mail: &Mail, why: &str) -> Value {
    let mut data = data(mail);
    data.push(("phpmailer_exception_code", Value::Int(EXCEPTION_CODE)));
    let code = || Key::String(b"wp_mail_failed".to_vec());
    let properties = vec![
        (
            Key::String(b"errors".to_vec()),
            Value::Array(vec![(code(), list(vec![text(why.as_bytes())]))]),
        ),
        (
            Key::String(b"error_data".to_vec()),
            Value::Array(vec![(code(), Value::Array(named(data)))]),
        ),
        (
            Key::String(b"\0WP_Error\0additional_data".to_vec()),
            Value::Array(Vec::new()),
        ),
    ];
    Value::Object {
        class: b"WP_Error".to_vec(),
        properties,
    }
}

/// A list of strings joined by `separator`.
fn joined(value: &Value, separator: u8) -> Option<Vec<u8>> {
    let parts: Option<Vec<&[u8]>> = value
        .as_array()?
        .iter()
        .map(|(_, v)| v.as_bytes())
        .collect();
    Some(parts?.join(&separator))
}

/// What core's own callback of the `wp_mail` filter,
/// `wp_staticize_emoji_for_email()`, asks of `wp_mail_content_type`: the
/// type of the message's headers, `text/plain` without one.
fn content_type(atts: &Value) -> Option<Vec<u8>> {
    atts.get_str("message")
        .filter(|message| **message != Value::Null)?;
    let headers = match atts.get_str("headers") {
        Some(Value::String(headers)) => str_replace(headers, b"\r\n", b"\n"),
        Some(Value::Array(lines)) => {
            let lines: Vec<&[u8]> = lines
                .iter()
                .filter_map(|(_, line)| line.as_bytes())
                .collect();
            lines.join(&b'\n')
        }
        _ => Vec::new(),
    };
    let found = headers.split(|&b| b == b'\n').find_map(|line| {
        let (name, content) = header(line)?;
        let kind = content.split(|&b| b == b';').next().unwrap_or_default();
        name.eq_ignore_ascii_case(b"content-type")
            .then(|| php_trim(kind).to_vec())
    });
    Some(found.unwrap_or_else(|| b"text/plain".to_vec()))
}

/// The attachments of `was` that `answer`, a list of paths or their lines,
/// names, in its order.
fn attached(answer: Option<&Value>, was: &Mail) -> Vec<Attachment> {
    let lines = match answer {
        None => return was.attachments.clone(),
        Some(Value::String(lines)) => str_replace(lines, b"\r\n", b"\n"),
        Some(value) => joined(value, b'\n').unwrap_or_default(),
    };
    let named = |line: &[u8]| {
        let mut files = was.attachments.iter();
        files.find(|file| file.path.as_bytes() == line).cloned()
    };
    // A path said over and over is no larger a message.
    let lines = lines.split(|&b| b == b'\n').filter_map(named);
    lines.take(was.attachments.len()).collect()
}

/// The message `answer` of the `wp_mail` filter makes of `was`, as
/// `wp_mail()` reads its array back: a key that is not set keeps its value,
/// recipients and headers may be lists, a subject and a body are strings;
/// none where the array is of another shape or too large.
fn answered(answer: &Value, was: &Mail) -> Option<Mail> {
    // The filter keeps the type of what it was given, an array.
    let entries = answer.as_array().unwrap_or_default();
    let field = |name: &str| lookup(entries, name).filter(|value| **value != Value::Null);
    let set = |name: &str, was: &[u8], lists: Option<u8>| match (field(name), lists) {
        (None, _) => Some(was.to_vec()),
        (Some(Value::String(bytes)), _) => Some(bytes.clone()),
        (Some(value), Some(separator)) => joined(value, separator),
        _ => None,
    };
    let message = Mail {
        to: set("to", &was.to, Some(b','))?,
        subject: set("subject", &was.subject, None)?,
        message: set("message", &was.message, None)?,
        headers: set("headers", &was.headers, Some(b'\n'))?,
        attachments: attached(field("attachments"), was),
    };
    let size = [
        &message.to,
        &message.subject,
        &message.message,
        &message.headers,
    ];
    (size.iter().map(|part| part.len()).sum::<usize>() <= MAX_ANSWER).then_some(message)
}

/// `do_action( $hook, ...$args )`, the arguments made only when an
/// extension has a callback on it.
fn fire(hook: &str, args: impl FnOnce() -> Vec<Value>) {
    let _inside = Entered::new();
    if has_action(hook) {
        let args = args();
        let refs: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
        do_action(hook, &refs);
    } else {
        count_unattached(hook, args);
    }
}

impl Hooks for ExtHooks {
    fn opens(&self, kind: &str) -> bool {
        OPEN.contains(&kind)
    }

    fn wp_mail(&self, mail: Mail) -> Mail {
        if !has_filter("wp_mail") && !has_filter("wp_mail_content_type") {
            return mail;
        }
        let _inside = Entered::new();
        // Core's callback, at priority 10 before the extensions' of it,
        // asks `wp_mail_content_type` for the message's type.
        let asks = |atts: Value| {
            if let Some(kind) = content_type(&atts) {
                let _ = apply_filters("wp_mail_content_type", kind, &[]);
            }
            atts
        };
        let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(asks))];
        let answer = apply_filters_among_with("wp_mail", atts(&mail), Vec::new, core);
        let (filtered, array) = match answered(&answer, &mail) {
            Some(filtered) => (filtered, answer),
            None => (mail.clone(), atts(&mail)),
        };
        FILTERED.replace(Some((filtered.clone(), array)));
        filtered
    }

    fn pre_wp_mail(&self, mail: &Mail) -> Option<bool> {
        let filtered = FILTERED.take();
        if !has_filter("pre_wp_mail") {
            return None;
        }
        let _inside = Entered::new();
        let args = || match filtered {
            Some((filtered, array)) if filtered == *mail => vec![array],
            _ => vec![atts(mail)],
        };
        let answer = apply_filters_among_untyped_with("pre_wp_mail", Value::Null, args, Vec::new());
        (answer != Value::Null).then(|| !answer.is_empty())
    }

    fn wp_mail_from(&self, from_email: Vec<u8>) -> Vec<u8> {
        let _inside = Entered::new();
        apply_filters("wp_mail_from", from_email, &[])
    }

    fn wp_mail_from_name(&self, from_name: Vec<u8>) -> Vec<u8> {
        let _inside = Entered::new();
        apply_filters("wp_mail_from_name", from_name, &[])
    }

    fn wp_mail_content_type(&self, content_type: Vec<u8>) -> Vec<u8> {
        let _inside = Entered::new();
        apply_filters("wp_mail_content_type", content_type, &[])
    }

    fn wp_mail_charset(&self, charset: Vec<u8>) -> Vec<u8> {
        let _inside = Entered::new();
        apply_filters("wp_mail_charset", charset, &[])
    }

    fn wp_mail_succeeded(&self, mail: &Mail) {
        fire("wp_mail_succeeded", || {
            vec![Value::Array(named(data(mail)))]
        });
    }

    fn wp_mail_failed(&self, mail: &Mail, why: &str) {
        fire("wp_mail_failed", || vec![error(mail, why)]);
    }
}

#[cfg(test)]
mod tests;
