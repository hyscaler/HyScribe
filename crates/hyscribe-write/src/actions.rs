// SPDX-License-Identifier: AGPL-3.0-or-later

//! The save actions a write fires for extensions (`save_post`,
//! `created_term`, `updated_option` and the rest), at PHP's points and with
//! its arguments, inside the write's transaction: while their callbacks
//! run, the database calls they make run in the write, so they see its rows
//! and roll back with it. With no extension on an action nothing is built.

use std::any::Any;
use std::cell::RefCell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hyscribe_db::{DbError, Within, Write, Wrote};
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::Error;
use crate::steps::Steps;

/// Database work of an extension's callback, run in the firing write.
pub use hyscribe_db::Job;

type CoreSlot = Arc<Mutex<Option<std::sync::mpsc::Sender<()>>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    static FIRING: RefCell<Option<mpsc::Sender<Job>>> = const { RefCell::new(None) };
}

/// The firing write's sender on this thread, whose reads of the tables it
/// `wrote` are made in the write; taken off again when the callbacks are
/// done, also by a panic.
struct Firing {
    _reads: Within,
}

impl Firing {
    fn on(sender: mpsc::Sender<Job>, wrote: Wrote) -> Firing {
        FIRING.with(|firing| firing.replace(Some(sender.clone())));
        Firing {
            _reads: Within::action(sender, wrote),
        }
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
    // A privacy request stores the address in its title, including in
    // pre_post_insert's array and the WP_Post of the closing actions.
    let request = match &value {
        Value::Object { properties, .. } | Value::Array(properties) => {
            hyscribe_phpser::lookup(properties, "post_type").and_then(Value::as_bytes)
                == Some(b"user_request")
        }
        _ => false,
    };
    let keep = |(key, _): &(Key, Value)| {
        !matches!(key, Key::String(name) if WITHHELD.contains(&&name[..])
            || user && ROLES.contains(&&name[..])
            || request && name == b"post_title")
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
    // `add_{$meta_type}_meta` is handed the object and the key, the others the row first.
    let adding = hook.starts_with("add_") && hook.ends_with("_meta");
    if let Some(name) = hooks::saved_transient(hook, &args)
        && hyscribe_sqlcheck::secret_option(std::str::from_utf8(name).ok()?)
    {
        return None;
    }
    let key = text(if adding { 1 } else { 2 });
    let user_meta = option.is_none() && hook.ends_with("_user_meta");
    let secret_key = key == b"session_tokens"
        || key == b"_application_passwords"
        || key == b"_new_email"
        || key.ends_with(b"capabilities")
        || key.ends_with(b"user_level");
    let post_meta = hook.ends_with("_post_meta") || hook.ends_with("_postmeta");
    let export = post_meta && EXPORT_META.contains(&key);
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
        hooks::count_unattached(hook, || args);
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

/// One part of `do_action( $hook, ...$args )` from within `write`, for an
/// action core has callbacks on amid the extensions': the callbacks whose
/// priority is within `priorities`, the part from `i32::MIN` counting the
/// action as done even with no callback attached.
pub fn do_action_between(
    write: &mut Write<'_>,
    hook: &'static str,
    args: Vec<Value>,
    priorities: (i32, i32),
) {
    if !fired(hook) {
        if priorities.0 == i32::MIN {
            hooks::count_unattached(hook, || args);
        }
        return;
    }
    in_write(write, move || {
        hooks::do_action_between(hook, &args, priorities);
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

/// Runs `job` in `write` without holding its `!Send` future across an
/// `.await` point.
fn run_job(write: &mut Write<'_>, job: Job) {
    tokio::task::block_in_place(|| Handle::current().block_on(job(write)));
}

/// The callbacks' thread of [`do_action_at`] while it runs: its job queue
/// and join handle.
struct Action {
    jobs: mpsc::Receiver<Job>,
    callbacks: tokio::task::JoinHandle<()>,
}

impl Action {
    /// Starts `hook`'s callbacks on a blocking thread with a core step at
    /// each of `priorities`.
    fn start(
        wrote: Wrote,
        hook: String,
        args: Vec<Value>,
        priorities: &[i32],
    ) -> (Action, CoreSlot) {
        let (sender, jobs) = mpsc::channel::<Job>(1);
        let run_core = Arc::new(Mutex::new(None));
        let ask_core = run_core.clone();
        let priorities = priorities.to_vec();
        let callbacks = hooks::carry(move || {
            let _firing = Firing::on(sender, wrote);
            let args: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
            let steps: Vec<hooks::CoreAction<'_>> = priorities
                .into_iter()
                .map(|priority| {
                    let ask_core = ask_core.clone();
                    let step: Box<dyn FnOnce() + '_> = Box::new(move || {
                        let (done, ran) = std::sync::mpsc::channel();
                        let wake: Job = Box::new(move |_| {
                            *lock(&ask_core) = Some(done);
                            Box::pin(async {})
                        });
                        let _ = run_in_firing_write(wake);
                        let _ = ran.recv();
                    });
                    (priority, step)
                })
                .collect();
            hooks::do_action_among(&hook, &args, steps);
        });
        let action = Action {
            jobs,
            callbacks: tokio::task::spawn_blocking(callbacks),
        };
        (action, run_core)
    }

    /// Runs the callbacks' jobs until core's turn comes, giving back the
    /// channel that unblocks the callbacks' thread once core has run.
    /// Callbacks end before core's turn only by a panic, which goes on here.
    async fn before_core(
        &mut self,
        write: &mut Write<'_>,
        run_core: &CoreSlot,
    ) -> std::sync::mpsc::Sender<()> {
        while let Some(job) = self.jobs.recv().await {
            run_job(write, job);
            if let Some(done) = lock(run_core).take() {
                return done;
            }
        }
        let ended = (&mut self.callbacks).await.err();
        std::panic::resume_unwind(
            ended
                .map(tokio::task::JoinError::into_panic)
                .unwrap_or(Box::new("core's turn never came")),
        )
    }

    /// Runs the remaining callbacks' jobs and joins their thread.
    async fn finish(mut self, write: &mut Write<'_>) {
        while let Some(job) = self.jobs.recv().await {
            run_job(write, job);
        }
        self.callbacks
            .await
            .unwrap_or_else(|err| std::panic::resume_unwind(err.into_panic()));
    }
}

/// `do_action( $hook, ...$args )` from within `write`, with `core` run
/// where a core callback of `priority` stands: after any extension's
/// callbacks of lower priority, and before those of `priority` and later.
pub(crate) async fn do_action_at<'w>(
    write: &mut Write<'w>,
    hook: &str,
    args: impl FnOnce() -> Vec<Value>,
    priority: i32,
    core: impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>,
) -> Result<(), Error> {
    let nothing = async |_: &mut Write<'w>| Ok(());
    do_action_in_steps(write, hook, args, (priority, core), (priority, nothing)).await
}

/// [`do_action_at`] with a core callback at two priorities: `first` at
/// `early`, `second` at `late`, each among the extensions' callbacks.
pub(crate) async fn do_action_around<'w>(
    write: &mut Write<'w>,
    hook: &str,
    args: impl FnOnce() -> Vec<Value>,
    (early, first): (i32, impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>),
    (late, second): (i32, impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>),
) -> Result<(), Error> {
    do_action_in_steps(write, hook, args, (early, first), (late, second)).await
}

/// `do_action( $hook, ...$args )` with the core step `first` at `early` and
/// `second` at `late`, in order: a step that fails stops the one after it,
/// and its error is the action's once the callbacks are done. An action no
/// extension hooks still counts for `did_action()`.
async fn do_action_in_steps<'w>(
    write: &mut Write<'w>,
    hook: &str,
    args: impl FnOnce() -> Vec<Value>,
    (early, first): (i32, impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>),
    (late, second): (i32, impl AsyncFnOnce(&mut Write<'w>) -> Result<(), Error>),
) -> Result<(), Error> {
    let shown = if fired(hook) {
        redacted(hook, args())
    } else {
        hooks::count_unattached(hook, args);
        None
    };
    let Some(args) = shown else {
        first(write).await?;
        return second(write).await;
    };
    let (mut action, run_core) =
        Action::start(write.wrote(), hook.to_string(), args, &[early, late]);
    let done = action.before_core(write, &run_core).await;
    let mut result = first(write).await;
    let _ = done.send(());
    let done = action.before_core(write, &run_core).await;
    if result.is_ok() {
        result = second(write).await;
    }
    let _ = done.send(());
    action.finish(write).await;
    result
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

/// [`apply_filters`] of a filter that decides, with [`hooks::Unrun`] where a
/// callback on it did not run to its end.
pub fn check_filters(
    write: &mut Write<'_>,
    hook: &str,
    value: Value,
    args: Vec<Value>,
) -> (Value, Option<hooks::Unrun>) {
    let hook = hook.to_string();
    in_write(write, move || {
        let args: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
        let (value, ran) = hooks::checked(&hook, || hooks::apply_filters(&hook, value, &args));
        (value, ran.err())
    })
}

/// Whether no callback is due on `hook`, a filter that decides and that the
/// host does not fire.
pub(crate) fn served(write: &mut Write<'_>, hook: &str) -> bool {
    let hook = hook.to_string();
    !fired(&hook) || in_write(write, move || hooks::unserved(&hook).is_ok())
}

/// [`apply_filters`] with core's own callback of the priority `core` names,
/// which answers the value beside it, ahead of the extensions' there.
pub(crate) fn apply_filters_around(
    write: &mut Write<'_>,
    hook: &str,
    value: Value,
    args: Vec<Value>,
    core: Option<(i32, Value)>,
) -> Value {
    let hook = hook.to_string();
    in_write(write, move || {
        let core = core.map(|(priority, answer)| {
            let answers: Box<dyn FnOnce(Value) -> Value> = Box::new(|_| answer);
            (priority, answers)
        });
        hooks::apply_filters_among_with(&hook, value, || args, core.into_iter().collect())
    })
}

/// The `update()` of an extension's widget `base` with the new instance and
/// the old one, run from within `write` as [`apply_filters`] runs callbacks.
pub fn update_widget(write: &mut Write<'_>, base: &str, instances: [Value; 2]) -> Option<Value> {
    let base = base.to_string();
    in_write(write, move || hooks::update_widget(&base, instances))
}

/// Runs `callbacks` on a blocking thread, the database work they send run
/// in `write` on this one, and gives back what they answered.
pub(crate) fn in_write<T: Send + 'static>(
    write: &mut Write<'_>,
    callbacks: impl FnOnce() -> T + Send + 'static,
) -> T {
    let (sender, mut jobs) = mpsc::channel::<Job>(1);
    let wrote = write.wrote();
    let callbacks = hooks::carry(move || {
        let _firing = Firing::on(sender, wrote);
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
