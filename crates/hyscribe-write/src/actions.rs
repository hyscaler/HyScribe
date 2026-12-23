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
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use hyscribe_db::Write;
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::Error;

/// Database work of an extension's callback, run in the firing write.
pub type Job =
    Box<dyn for<'a, 'w> FnOnce(&'a mut Write<'w>) -> Pin<Box<dyn Future<Output = ()> + 'a>> + Send>;

type CoreSlot = Arc<Mutex<Option<std::sync::mpsc::Sender<()>>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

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
/// secrets, and the commenter's address and IP, which are personal.
const WITHHELD: [&[u8]; 5] = [
    b"post_password",
    b"comment_author_email",
    b"comment_author_IP",
    b"user_pass",
    b"user_activation_key",
];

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
    /// `priority`.
    fn start(hook: String, args: Vec<Value>, priority: i32) -> (Action, CoreSlot) {
        let (sender, jobs) = mpsc::channel::<Job>(1);
        let run_core = Arc::new(Mutex::new(None));
        let ask_core = run_core.clone();
        let callbacks = hooks::carry(move || {
            let _firing = Firing::on(sender);
            let args: Vec<&dyn Any> = args.iter().map(|arg| arg as &dyn Any).collect();
            let step: hooks::CoreAction<'_> = (
                priority,
                Box::new(move || {
                    let (done, ran) = std::sync::mpsc::channel();
                    let wake: Job = Box::new(move |_| {
                        *lock(&ask_core) = Some(done);
                        Box::pin(async {})
                    });
                    let _ = run_in_firing_write(wake);
                    let _ = ran.recv();
                }),
            );
            hooks::do_action_among(&hook, &args, vec![step]);
        });
        let action = Action {
            jobs,
            callbacks: tokio::task::spawn_blocking(callbacks),
        };
        (action, run_core)
    }

    /// Runs the callbacks' jobs until core's turn comes, giving back the
    /// channel that unblocks the callbacks' thread once core has run, or
    /// `None` if the callbacks ended first.
    async fn before_core(
        &mut self,
        write: &mut Write<'_>,
        run_core: CoreSlot,
    ) -> Option<std::sync::mpsc::Sender<()>> {
        while let Some(job) = self.jobs.recv().await {
            run_job(write, job);
            if let Some(done) = lock(&run_core).take() {
                return Some(done);
            }
        }
        None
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
    let Some(args) = fired(hook).then(|| redacted(hook, args())).flatten() else {
        return core(write).await;
    };
    let (mut action, run_core) = Action::start(hook.to_string(), args, priority);
    let result = match action.before_core(write, run_core).await {
        Some(done) => {
            let result = core(write).await;
            let _ = done.send(());
            result
        }
        None => Ok(()),
    };
    action.finish(write).await;
    result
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
