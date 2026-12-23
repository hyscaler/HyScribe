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

use hyscribe_db::{DbError, Write};
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::steps::Steps;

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

/// Fields of a post, comment or user an action never hands an extension:
/// secrets, and the commenter's and the user's address and the commenter's
/// IP, which are personal.
const WITHHELD: &[&[u8]] = &[
    b"post_password",
    b"comment_author_email",
    b"comment_author_IP",
    b"user_pass",
    b"user_activation_key",
    b"user_email",
];

/// The actions a write hands a user or a user's fields.
const USER_ACTIONS: [&str; 4] = [
    "delete_user",
    "deleted_user",
    "profile_update",
    "user_register",
];

/// A user's roles and capabilities, which the [`USER_ACTIONS`] hand no
/// extension, as none reads another user's.
const ROLES: [&[u8]; 5] = [b"caps", b"cap_key", b"roles", b"allcaps", b"role"];

/// `value` without the [`WITHHELD`] fields, nor with `user` a user's
/// [`ROLES`], at any depth: a `WP_User` holds its row in `data`.
pub(crate) fn withheld(value: Value, user: bool) -> Value {
    let keep = |(key, _): &(Key, Value)| {
        !matches!(key, Key::String(name) if WITHHELD.contains(&&name[..])
            || user && ROLES.contains(&&name[..]))
    };
    let strip = |entries: Vec<(Key, Value)>| {
        let kept = entries.into_iter().filter(keep);
        kept.map(|(key, value)| (key, withheld(value, user)))
            .collect()
    };
    match value {
        Value::Object { class, properties } => Value::Object {
            class,
            properties: strip(properties),
        },
        Value::Array(entries) => Value::Array(strip(entries)),
        other => other,
    }
}

/// The meta of a personal data request that holds its export: a person's
/// data while it is put together, and the file it is in.
const EXPORT_META: [&[u8]; 5] = [
    b"_export_data_raw",
    b"_export_data_grouped",
    b"_export_file_name",
    b"_export_file_path",
    b"_export_file_url",
];

/// What an extension is given of an action: nothing of a secret option,
/// user meta key or personal data export, and the arguments without the
/// withheld fields.
pub fn redacted(hook: &str, args: Vec<Value>) -> Option<Vec<Value>> {
    let text = |n: usize| args.get(n).and_then(Value::as_bytes).unwrap_or_default();
    let option = hooks::saved_option(hook, &args);
    if let Some(name) = option
        && hyscribe_sqlcheck::secret_option(std::str::from_utf8(name).ok()?)
    {
        return None;
    }
    let key = text(2);
    let user_meta = option.is_none() && hook.ends_with("_user_meta");
    let secret_key = key == b"session_tokens"
        || key == b"_application_passwords"
        || key.ends_with(b"capabilities")
        || key.ends_with(b"user_level");
    let export = hook.ends_with("_post_meta") && EXPORT_META.contains(&key);
    if user_meta && secret_key || export {
        return None;
    }
    let user = USER_ACTIONS.contains(&hook);
    let args = args.into_iter().map(|arg| withheld(arg, user));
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

/// An extension's `update_count_callback` of `taxonomy` over `tt_ids`, run
/// as [`do_action`] runs callbacks: whether it ran.
pub(crate) fn count_callback(
    write: &mut Write<'_>,
    (taxonomy, callback): (&str, &str),
    tt_ids: &[u64],
) -> bool {
    let (taxonomy, callback, tt_ids) =
        (taxonomy.to_string(), callback.to_string(), tt_ids.to_vec());
    in_write(write, move || {
        hooks::term_count(&taxonomy, &callback, &tt_ids)
    })
}

/// `do_action( $hook, ...$args )` as a step of a write.
pub(crate) async fn fire<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    hook: &str,
    args: Vec<Value>,
) {
    let fire = async |w: &mut Write<'_>| {
        do_action(w, hook, args);
        Ok::<(), DbError>(())
    };
    steps.run(fire).await;
}

/// Runs the extension callbacks around a core user count update.
pub(crate) async fn fire_between<E: From<DbError>>(
    steps: &mut Steps<'_, '_, E>,
    hook: &'static str,
    args: Vec<Value>,
    priorities: (i32, i32),
) {
    let fire = async |w: &mut Write<'_>| {
        in_write(w, move || {
            hooks::do_action_between(hook, &args, priorities);
        });
        Ok::<(), DbError>(())
    };
    steps.run(fire).await;
}

/// `apply_filters( $hook, $value, ...$args )` from within `write`, its
/// callbacks run as [`do_action`] runs them: the value they leave. The
/// caller checks that the hook is [`fired`] first.
pub fn apply_filters(write: &mut Write<'_>, hook: &str, value: Value, args: Vec<Value>) -> Value {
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
