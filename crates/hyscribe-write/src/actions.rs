// SPDX-License-Identifier: AGPL-3.0-or-later

//! The save actions a write fires for extensions (`save_post`,
//! `created_term`, `updated_option` and the rest), at PHP's points and with
//! its arguments, inside the write's transaction: while their callbacks
//! run, the database calls they make run in the write, so they see its rows
//! and roll back with it. With no extension on an action nothing is built.

use std::any::Any;
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;

use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

/// Database work of an extension's callback, run in the firing write.
pub type Job =
    Box<dyn for<'a, 'w> FnOnce(&'a mut Write<'w>) -> Pin<Box<dyn Future<Output = ()> + 'a>> + Send>;

thread_local! {
    static FIRING: RefCell<Option<mpsc::Sender<Job>>> = const { RefCell::new(None) };
}

/// The firing write's sender on this thread, taken off again when the
/// callbacks are done, also by a panic.
struct Firing;

impl Firing {
    fn on(sender: mpsc::Sender<Job>) -> Firing {
        FIRING.with(|firing| firing.replace(Some(sender)));
        Firing
    }
}

impl Drop for Firing {
    fn drop(&mut self) {
        FIRING.with(RefCell::take);
    }
}

/// Runs `job` in the write whose action this thread's callbacks answer;
/// gives it back when there is none.
pub fn run_in_firing_write(job: Job) -> Result<(), Job> {
    match FIRING.with(|firing| firing.borrow().clone()) {
        Some(sender) => sender.blocking_send(job).map_err(|unsent| unsent.0),
        None => Err(job),
    }
}

/// Whether this thread runs callbacks of a write's action.
pub fn firing() -> bool {
    FIRING.with(|firing| firing.borrow().is_some())
}

/// Whether an extension has a callback on `hook`: the arguments are built
/// only then.
pub fn fired(hook: &str) -> bool {
    hooks::has_action(hook)
}

/// Options whose values are secrets: core's keys and salts, and the key
/// `wp_salt()` keeps for a plugin's scheme.
const SECRET_OPTIONS: [&str; 9] = [
    "auth_key",
    "secure_auth_key",
    "logged_in_key",
    "nonce_key",
    "auth_salt",
    "secure_auth_salt",
    "logged_in_salt",
    "nonce_salt",
    "secret_key",
];

/// Whether the option `name` holds a secret, which no extension is handed.
pub(crate) fn secret_option(name: &[u8]) -> bool {
    SECRET_OPTIONS
        .iter()
        .any(|secret| name == secret.as_bytes())
}

/// Fields of a post, comment or user an action never hands an extension:
/// secrets, and the commenter's and the user's address and the commenter's
/// IP, which are personal.
const WITHHELD: [&[u8]; 6] = [
    b"post_password",
    b"comment_author_email",
    b"comment_author_IP",
    b"user_pass",
    b"user_activation_key",
    b"user_email",
];

/// `WP_User` as an action hands it to an extension: its `ID`, and its `data`
/// of the `ID` as text and the `user_login`. The password hash, the
/// activation key and the address never cross; the other fields are the
/// extension's to read with a grant.
pub fn wp_user(id: u64, login: &[u8]) -> Value {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let data = Value::Object {
        class: b"stdClass".to_vec(),
        properties: vec![
            (key("ID"), Value::String(id.to_string().into_bytes())),
            (key("user_login"), Value::String(login.to_vec())),
        ],
    };
    Value::Object {
        class: b"WP_User".to_vec(),
        properties: vec![
            (key("data"), data),
            (key("ID"), Value::Int(id.cast_signed())),
        ],
    }
}

/// What an extension is given of an action: nothing of a secret option or
/// user meta key, and the arguments without the withheld fields.
pub fn redacted(hook: &str, args: Vec<Value>) -> Option<Vec<Value>> {
    let text = |n: usize| args.get(n).and_then(Value::as_bytes).unwrap_or_default();
    let option = matches!(hook, "added_option" | "updated_option" | "deleted_option");
    if option && secret_option(text(0)) {
        return None;
    }
    let key = text(2);
    let user_meta = hook.ends_with("_user_meta");
    let secret_key = key == b"session_tokens"
        || key == b"_application_passwords"
        || key.ends_with(b"capabilities")
        || key.ends_with(b"user_level");
    if user_meta && secret_key {
        return None;
    }
    let keep = |(key, _): &(Key, Value)| !matches!(key, Key::String(name) if WITHHELD.contains(&&name[..]));
    let args = args.into_iter().map(|arg| match arg {
        Value::Object { class, properties } => Value::Object {
            class,
            properties: properties.into_iter().filter(keep).collect(),
        },
        Value::Array(entries) => Value::Array(entries.into_iter().filter(keep).collect()),
        other => other,
    });
    Some(args.collect())
}

/// `do_action( $hook, ...$args )` from within `write`: the callbacks run
/// on a blocking thread while this one runs their database work in the
/// write, so the caller's future holds nothing it cannot send.
pub fn do_action(write: &mut Write<'_>, hook: &str, args: Vec<Value>) {
    if !fired(hook) {
        return;
    }
    let Some(args) = redacted(hook, args) else {
        return;
    };
    let hook = hook.to_string();
    in_write(write, move || {
        let args: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
        hooks::do_action(&hook, &args);
    });
}

/// `apply_filters( $hook, $value, ...$args )` from within `write`, its
/// callbacks run as [`do_action`] runs them: the value they leave. The
/// caller checks that the hook is [`fired`] first.
pub(crate) fn apply_filters(
    write: &mut Write<'_>,
    hook: &str,
    value: Value,
    args: Vec<Value>,
) -> Value {
    let hook = hook.to_string();
    in_write(write, move || {
        let args: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
        hooks::apply_filters(&hook, value, &args)
    })
}

/// Runs `callbacks` on a blocking thread, the database work they send run
/// in `write` on this one, and gives back what they answered.
fn in_write<T: Send + 'static>(
    write: &mut Write<'_>,
    callbacks: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, mut jobs) = mpsc::channel::<Job>(1);
    let callbacks = hooks::carry(move || {
        let _firing = Firing::on(sender);
        callbacks()
    });
    tokio::task::block_in_place(|| {
        Handle::current().block_on(async {
            let callbacks = tokio::task::spawn_blocking(callbacks);
            while let Some(job) = jobs.recv().await {
                job(write).await;
            }
            callbacks
                .await
                .unwrap_or_else(|err| std::panic::resume_unwind(err.into_panic()))
        })
    })
}

#[cfg(test)]
mod tests;
