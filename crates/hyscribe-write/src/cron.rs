// SPDX-License-Identifier: AGPL-3.0-or-later

//! WP-Cron over the `cron` option as PHP stores it: the events posts
//! schedule and clear (`wp_schedule_single_event()`, `wp_schedule_event()`,
//! `wp_clear_scheduled_hook()` and `wp_next_scheduled()`), and `wp-cron.php`'s
//! run of a due event of a hook HyScribe runs ([`Hook`]): rescheduled when
//! recurring, unscheduled, and its job done or its extensions' callbacks
//! fired, in one action (ADR 0015, ADR 0017). Events of any other hook stay
//! in the option, untouched, for PHP WordPress.

use std::collections::BTreeSet;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use hyscribe_db::Write;
use hyscribe_model::hooks::{Dispatch, within};
use hyscribe_phpser::{Key, Value, encode, md5, strnatcasecmp, unserialize};

use crate::Error;
use crate::options::{Autoload, update_option};
use crate::posts::{Context, PostType};

mod jobs;
mod wp_cron;

use jobs::{
    check_and_publish_future_post, wp_delete_auto_drafts, wp_privacy_delete_old_export_files,
    wp_privacy_personal_data_cleanup_requests, wp_scheduled_delete,
};
pub use wp_cron::{Begun, Ran, begun, microtime, wp_cron};

type Result<T> = std::result::Result<T, Error>;

/// The events by timestamp, without the `version` entry.
type Crons = Vec<(Key, Value)>;

/// The hooks HyScribe runs, each a core job. Every other event, the update
/// checks and plugins' hooks among them, is left for PHP WordPress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// `publish_future_post`: [`check_and_publish_future_post`].
    PublishFuturePost,
    /// `wp_scheduled_delete`: [`wp_scheduled_delete`].
    ScheduledDelete,
    /// `delete_expired_transients`: `delete_expired_transients()`.
    DeleteExpiredTransients,
    /// `wp_scheduled_auto_draft_delete`: [`wp_delete_auto_drafts`].
    AutoDraftDelete,
    /// `wp_privacy_delete_old_export_files`: [`wp_privacy_delete_old_export_files`].
    DeleteOldExportFiles,
    /// `wp_privacy_personal_data_cleanup_requests`: [`wp_privacy_personal_data_cleanup_requests`].
    CleanupRequests,
    /// `wp_site_health_scheduled_check`: the host's [`SiteHealth::check`].
    SiteHealthCheck,
}

impl Job {
    const ALL: [Job; 7] = [
        Job::PublishFuturePost,
        Job::ScheduledDelete,
        Job::DeleteExpiredTransients,
        Job::AutoDraftDelete,
        Job::DeleteOldExportFiles,
        Job::CleanupRequests,
        Job::SiteHealthCheck,
    ];

    /// The job of the hook `hook`, if HyScribe runs it.
    fn of(hook: &Key) -> Option<Job> {
        let hook = hook.to_php_string();
        Job::ALL
            .into_iter()
            .find(|job| hook == job.hook().as_bytes())
    }

    /// The hook's name.
    pub fn hook(self) -> &'static str {
        match self {
            Job::PublishFuturePost => "publish_future_post",
            Job::ScheduledDelete => "wp_scheduled_delete",
            Job::DeleteExpiredTransients => "delete_expired_transients",
            Job::AutoDraftDelete => "wp_scheduled_auto_draft_delete",
            Job::DeleteOldExportFiles => "wp_privacy_delete_old_export_files",
            Job::CleanupRequests => "wp_privacy_personal_data_cleanup_requests",
            Job::SiteHealthCheck => "wp_site_health_scheduled_check",
        }
    }
}

/// The hook of a due event HyScribe runs: a core job, or a hook an active
/// extension answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hook {
    /// A core job.
    Core(Job),
    /// An extension's hook, which its callbacks answer.
    Extension(String),
}

impl Hook {
    /// The hook's name.
    pub fn name(&self) -> &str {
        match self {
            Hook::Core(job) => job.hook(),
            Hook::Extension(hook) => hook,
        }
    }
}

/// The post types extensions registered, each as its posts are written, an
/// error for one not ported.
pub type OwnTypes = [(String, Result<PostType>)];

/// The active extensions, as the cron runs their events.
pub trait Extensions {
    /// Whether an active extension answers the events of `hook`.
    fn answers(&self, hook: &str) -> bool;
    /// The recurrences the active extensions add to `wp_get_schedules()`.
    fn schedules(&self) -> Vec<Schedule>;
    /// `do_action_ref_array( $hook, $args )` over the extensions' callbacks,
    /// with no user, their database calls in `write`.
    fn fire<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        hook: &'a str,
        args: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>>;

    /// The post types the active extensions register, which a job that
    /// writes posts knows as PHP does once `init` has run.
    fn registrations<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Registrations> + 'a>> {
        Box::pin(async { Registrations::default() })
    }

    /// The event's action is over, `committed` or not: what the callbacks
    /// asked of the world outside the database (mail) goes out only when it
    /// committed, so a rolled back event, which is due again, sends nothing
    /// twice.
    fn settle(&self, committed: bool) -> Pin<Box<dyn Future<Output = ()> + '_>>;
}

/// The post types of the active extensions, for a job of core's.
#[derive(Default)]
pub struct Registrations {
    /// Each type with its arguments, whose posts a term's count includes.
    pub args: Vec<(String, Value)>,
    /// Each type as its posts' writes take it.
    pub types: Vec<(String, Result<PostType>)>,
}

/// The dispatcher of a core job: it knows the types and runs no callback.
struct Known(Vec<(String, Value)>);

impl Dispatch for Known {
    fn attached(&self, _hook: &str) -> bool {
        false
    }

    fn filter(&self, _hook: &str, value: Value, _args: &[Value]) -> Value {
        value
    }

    fn action(&self, _hook: &str, _args: &[Value]) {}

    fn post_types(&self) -> Vec<(String, Value)> {
        self.0.clone()
    }
}

/// The host's Site Health checks, which read the machine HyScribe runs on
/// and so cannot run in the write crate alone: the weekly
/// `wp_site_health_scheduled_check` (ADR 0017).
pub trait SiteHealth {
    /// `WP_Site_Health::wp_cron_scheduled_check()`: run the Status tab's
    /// checks and store its counts as the tab's own save stores them, in
    /// the event's action `write`.
    fn check<'a>(
        &'a self,
        write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + 'a>>;
}

/// The files of attachments the jobs delete: the uploads store's side of
/// `wp_delete_attachment_files()`, which only the host can reach, whether the
/// uploads are a folder or a bucket.
pub trait Files: Sync {
    /// Keeps `files`, each with the folder it must be within, to delete once
    /// the event's action commits.
    fn keep(&self, files: Vec<(Vec<u8>, Vec<u8>)>);

    /// The event's action is over: deletes what `keep` was given when it
    /// `committed`, forgets it otherwise.
    fn settle(&self, committed: bool);
}

/// What the jobs reach of the uploads.
#[derive(Clone, Copy)]
pub struct Uploads<'a> {
    /// The uploads folder's `wp-personal-data-exports` parent, on this machine.
    pub exports: &'a Path,
    /// The store the files of deleted attachments are in, `None` for a site
    /// with no uploads store, where an attachment's delete is not run.
    pub files: Option<&'a dyn Files>,
}

impl<'a> From<&'a Path> for Uploads<'a> {
    fn from(exports: &'a Path) -> Self {
        Uploads {
            exports,
            files: None,
        }
    }
}

/// A recurrence's name and interval in seconds.
pub type Schedule = (String, i64);

/// The `cron_schedules` filter: the recurrences extensions add, none until
/// the extension runtime exists (docs/EXTENSIONS.md).
pub fn cron_schedules(schedules: Vec<Schedule>) -> Vec<Schedule> {
    schedules
}

/// `wp_get_schedules()`: the filter's recurrences, then core's.
pub fn wp_get_schedules() -> Vec<Schedule> {
    wp_get_schedules_with(&[])
}

/// `wp_get_schedules()` where the `cron_schedules` filter adds `added`, the
/// recurrences the active extensions declare.
pub fn wp_get_schedules_with(added: &[Schedule]) -> Vec<Schedule> {
    with_core_schedules(cron_schedules(added.to_vec()))
}

/// `array_merge( $filtered, $core )`: a core name keeps the filter's place
/// but core's interval.
fn with_core_schedules(mut schedules: Vec<Schedule>) -> Vec<Schedule> {
    let core = [
        ("hourly", 3_600),
        ("twicedaily", 43_200),
        ("daily", 86_400),
        ("weekly", 604_800),
    ];
    for (name, interval) in core {
        match schedules.iter_mut().find(|(known, _)| known == name) {
            Some(known) => known.1 = interval,
            None => schedules.push((name.to_string(), interval)),
        }
    }
    schedules
}

/// A due event of a hook HyScribe runs, as `wp-cron.php` reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// The Unix time the event is due.
    pub at: i64,
    /// The event's hook.
    pub hook: Hook,
    /// The `$args` array the event was scheduled with, PHP-serialized in the option.
    pub args: Value,
    /// The recurrence and interval of a recurring event.
    pub recurrence: Option<Schedule>,
}

/// An event's arguments: none, or one post ID.
pub(crate) fn args(post: Option<u64>) -> Value {
    let id = post.map(|id| {
        (
            Key::Int(0),
            Value::Int(i64::try_from(id).unwrap_or(i64::MAX)),
        )
    });
    Value::Array(id.into_iter().collect())
}

/// `md5( serialize( $args ) )`, an event's key under its hook.
fn key(args: &Value) -> Key {
    Key::String(md5(&encode(args)).into_bytes())
}

fn name(text: &str) -> Key {
    Key::String(text.as_bytes().to_vec())
}

/// `isset( $cron[ $hook ][ $key ] )` of a timestamp's hooks.
fn has(hooks: &[(Key, Value)], hook: &str, key: &Key) -> bool {
    let hook = name(hook);
    let events = hooks.iter().rev().find(|(name, _)| *name == hook);
    let event = events.and_then(|(_, events)| events.get(key));
    event.is_some_and(|event| *event != Value::Null)
}

/// [`has`] of a timestamp's entry, which may not be an array.
fn has_value(cron: &Value, hook: &str, key: &Key) -> bool {
    cron.as_array().is_some_and(|hooks| has(hooks, hook, key))
}

/// `$entries[ $key ] = f( $entries[ $key ] )` for an array entry, which
/// keeps its place, or comes last when new.
fn update(entries: &mut Vec<(Key, Value)>, key: Key, f: impl FnOnce(Crons) -> Crons) {
    match entries.iter_mut().find(|(k, _)| *k == key) {
        Some((_, value)) => {
            let inner = match std::mem::take(value) {
                Value::Array(inner) => inner,
                _ => Vec::new(),
            };
            *value = Value::Array(f(inner));
        }
        None => entries.push((key, Value::Array(f(Vec::new())))),
    }
}

/// `wp_schedule_single_event()` on `crons` at `now`: nothing for a
/// duplicate within ten minutes.
fn add(crons: &mut Crons, (now, at): (i64, i64), hook: &str, args: &Value) {
    let key = key(args);
    let min = if at < now + 600 { 0 } else { at - 600 };
    let max = at.max(now) + 600;
    for (stamp, cron) in crons.iter() {
        let stamp = Value::String(stamp.to_php_string()).to_int();
        if stamp < min {
            continue;
        }
        if stamp > max {
            break;
        }
        if has_value(cron, hook, &key) {
            return;
        }
    }
    let event = vec![
        (name("schedule"), Value::Bool(false)),
        (name("args"), args.clone()),
    ];
    put(crons, at, hook, key, event);
}

/// `$crons[ $at ][ $hook ][ $key ] = $event`, the timestamps sorted.
fn put(crons: &mut Crons, at: i64, hook: &str, key: Key, event: Crons) {
    update(crons, Key::Int(at), |mut hooks| {
        update(&mut hooks, name(hook), |mut events| {
            update(&mut events, key, |_| event);
            events
        });
        hooks
    });
    crons.sort_by(|(a, _), (b, _)| strnatcasecmp(&a.to_php_string(), &b.to_php_string()));
}

/// `wp_unschedule_event()` on `crons` of the event of `hook` with `key`
/// at `at`, or at each timestamp that has it (`wp_clear_scheduled_hook()`),
/// dropping what that leaves empty: how many there were.
fn remove(crons: &mut Crons, at: Option<i64>, hook: &str, key: &Key) -> u32 {
    let (mut removed, named) = (0, name(hook));
    crons.retain_mut(|(stamp, cron)| {
        let Value::Array(hooks) = cron else {
            return true;
        };
        let found = has(hooks, hook, key);
        if at.map_or(!found, |at| *stamp != Key::Int(at)) {
            return true;
        }
        removed += u32::from(found);
        hooks.retain_mut(|(name, events)| {
            if *name != named {
                return true;
            }
            if let Value::Array(events) = events {
                events.retain(|(k, _)| k != key);
            }
            !events.is_empty()
        });
        !hooks.is_empty()
    });
    removed
}

/// `_get_cron_array()`.
async fn _get_cron_array(write: &mut Write<'_>) -> Result<Crons> {
    crate::Read::Action(write).crons().await
}

impl crate::Read<'_, '_> {
    async fn crons(&mut self) -> Result<Crons> {
        crons_of(&self.option_value("cron").await?.unwrap_or_default())
    }

    /// The first matching scheduled event in this session.
    pub async fn next_scheduled(&mut self, hook: &str, args: &Value) -> Result<Option<i64>> {
        Ok(next_scheduled(&self.crons().await?, hook, args))
    }
}

/// The events of the stored `cron` option, as `_get_cron_array()` reads it.
fn crons_of(stored: &[u8]) -> Result<Crons> {
    let Some(Value::Array(mut crons)) = unserialize(stored) else {
        return Ok(Vec::new());
    };
    let version = name("version");
    if !crons.iter().any(|(key, _)| *key == version) {
        return Err(Error::Unported("a cron array older than version 2"));
    }
    crons.retain(|(key, _)| *key != version);
    Ok(crons)
}

/// `_set_cron_array( $crons )`: whether the option changed.
async fn _set_cron_array(write: &mut Write<'_>, mut crons: Crons) -> Result<bool> {
    crons.push((name("version"), Value::Int(2)));
    update_option(write, "cron", &Value::Array(crons), Some(Autoload::On)).await
}

/// `wp_next_scheduled( $hook, $args )`: the timestamp of the first event
/// of `hook` with `args`, an array.
pub async fn wp_next_scheduled(
    write: &mut Write<'_>,
    hook: &str,
    args: &Value,
) -> Result<Option<i64>> {
    crate::Read::Action(write).next_scheduled(hook, args).await
}

/// [`wp_next_scheduled`] in `crons`.
fn next_scheduled(crons: &Crons, hook: &str, args: &Value) -> Option<i64> {
    let key = key(args);
    let next = crons.iter().find(|(_, cron)| has_value(cron, hook, &key));
    // `! $next`: a timestamp of 0 is none.
    let next = next.map(|(stamp, _)| Value::String(stamp.to_php_string()).to_int());
    next.filter(|&at| at != 0)
}

/// `wp_schedule_single_event( $at, $hook, $args )` at `now`, `args` an
/// array: nothing for a timestamp below 1.
pub async fn wp_schedule_single_event(
    write: &mut Write<'_>,
    (now, at): (i64, i64),
    hook: &str,
    args: &Value,
) -> Result<()> {
    if at <= 0 {
        return Ok(());
    }
    let mut crons = _get_cron_array(write).await?;
    // A duplicate leaves the option as it is, which writes nothing.
    add(&mut crons, (now, at), hook, args);
    _set_cron_array(write, crons).await.map(drop)
}

/// `wp_schedule_event( $at, $recurrence, $hook, $args )` on `crons`.
fn put_recurring(crons: &mut Crons, at: i64, hook: &str, args: Value, every: (&str, i64)) {
    let key = key(&args);
    let event = vec![
        (name("schedule"), Value::String(every.0.as_bytes().to_vec())),
        (name("args"), args),
        (name("interval"), Value::Int(every.1)),
    ];
    put(crons, at, hook, key, event);
}

/// `wp_schedule_event( $at, $recurrence, $hook, $args )`: false for a
/// timestamp below 1 or a recurrence [`wp_get_schedules`] does not know,
/// else whether the option changed.
pub async fn wp_schedule_event(
    write: &mut Write<'_>,
    at: i64,
    recurrence: &str,
    hook: &str,
    args: &Value,
) -> Result<bool> {
    wp_schedule_event_among(write, &wp_get_schedules(), (at, recurrence), hook, args).await
}

/// [`wp_schedule_event`] where `schedules` are the recurrences known.
pub async fn wp_schedule_event_among(
    write: &mut Write<'_>,
    schedules: &[Schedule],
    (at, recurrence): (i64, &str),
    hook: &str,
    args: &Value,
) -> Result<bool> {
    let every = schedules.iter().find(|(name, _)| name == recurrence);
    let Some((name, interval)) = every.filter(|_| at > 0) else {
        return Ok(false);
    };
    let mut crons = _get_cron_array(write).await?;
    put_recurring(&mut crons, at, hook, args.clone(), (name, *interval));
    _set_cron_array(write, crons).await
}

/// How many events of `hooks` wait in the `cron` option, which holds every
/// event in one row.
pub async fn pending_events(write: &mut Write<'_>, hooks: &BTreeSet<String>) -> Result<usize> {
    let mut count = 0;
    for (_, stamped) in _get_cron_array(write).await? {
        for (hook, events) in stamped.as_array().unwrap_or_default() {
            let named = String::from_utf8_lossy(&hook.to_php_string()).into_owned();
            if hooks.contains(&named) {
                count += events.as_array().map_or(0, <[_]>::len);
            }
        }
    }
    Ok(count)
}

/// `if ( ! wp_next_scheduled( $hook ) ) wp_schedule_event( $now, $recurrence, $hook )`:
/// how WordPress schedules each of its recurring jobs once.
pub(crate) async fn schedule_unless_scheduled(
    write: &mut Write<'_>,
    now: i64,
    recurrence: &str,
    hook: &str,
) -> Result<()> {
    let none = Value::Array(Vec::new());
    if wp_next_scheduled(write, hook, &none).await?.is_none() {
        wp_schedule_event(write, now, recurrence, hook, &none).await?;
    }
    Ok(())
}

/// The events a page view of the admin schedules that HyScribe's cron
/// runs, in PHP's order: `init`'s (`wp_schedule_delete_old_privacy_export_files()`
/// and `wp_schedule_personal_data_cleanup_requests()`), then those
/// `wp-admin/admin.php` schedules once the user is logged in.
pub async fn schedule_admin_events(write: &mut Write<'_>, now: i64) -> Result<()> {
    for (recurrence, job) in ADMIN_EVENTS {
        schedule_unless_scheduled(write, now, recurrence, job.hook()).await?;
    }
    Ok(())
}

/// What [`schedule_admin_events`] schedules, with each event's recurrence.
const ADMIN_EVENTS: [(&str, Job); 4] = [
    ("hourly", Job::DeleteOldExportFiles),
    ("daily", Job::CleanupRequests),
    ("daily", Job::ScheduledDelete),
    ("daily", Job::DeleteExpiredTransients),
];

/// Whether [`schedule_admin_events`] would write nothing over the stored
/// `cron` option: every event is there, or PHP's upgrade is not ported.
pub fn admin_events_scheduled(stored: &[u8]) -> bool {
    let none = Value::Array(Vec::new());
    crons_of(stored).map_or(true, |crons| {
        let scheduled = |(_, job): &(&str, Job)| next_scheduled(&crons, job.hook(), &none);
        ADMIN_EVENTS.iter().all(|event| scheduled(event).is_some())
    })
}

/// `wp_unschedule_event( $at, $hook, $args )`: false for a timestamp
/// below 1, else whether the option changed.
pub async fn wp_unschedule_event(
    write: &mut Write<'_>,
    at: i64,
    hook: &str,
    args: &Value,
) -> Result<bool> {
    if at <= 0 {
        return Ok(false);
    }
    let mut crons = _get_cron_array(write).await?;
    remove(&mut crons, Some(at), hook, &key(args));
    _set_cron_array(write, crons).await
}

/// `wp_clear_scheduled_hook( $hook, $args )`, `args` an array: the events
/// removed.
pub async fn wp_clear_scheduled_hook(
    write: &mut Write<'_>,
    hook: &str,
    args: &Value,
) -> Result<u32> {
    let mut crons = _get_cron_array(write).await?;
    let removed = remove(&mut crons, None, hook, &key(args));
    if removed > 0 {
        _set_cron_array(write, crons).await?;
    }
    Ok(removed)
}

/// `wp_reschedule_event()` of a recurring `event` at `now`: again at the
/// first of its interval's steps from its time that is after `now`.
fn reschedule(crons: &mut Crons, now: i64, event: &Event) {
    let Some((recurrence, interval)) = &event.recurrence else {
        return;
    };
    // An event not yet due moves a whole interval on from now.
    let behind = (now - event.at).max(0);
    let at = now + interval - behind % interval;
    let hook = event.hook.name();
    put_recurring(crons, at, hook, event.args.clone(), (recurrence, *interval));
}

/// `wp_get_ready_cron_jobs()` at `now` as `wp-cron.php` goes through them:
/// the due events of the hooks HyScribe runs, core's and those `extensions`
/// answer, in PHP's order. An event of a recurrence a plugin adds, or with
/// no arguments array, is left for PHP.
pub async fn wp_get_ready_cron_jobs(
    write: &mut Write<'_>,
    now: i64,
    (extensions, host): (Option<&dyn Extensions>, Option<&dyn SiteHealth>),
) -> Result<Vec<Event>> {
    let schedules = wp_get_schedules_with(&extensions.map(|e| e.schedules()).unwrap_or_default());
    let mut due = Vec::new();
    for (stamp, hooks) in _get_cron_array(write).await? {
        // A timestamp is an integer key; others sort after them.
        let Key::Int(at) = stamp else { break };
        if at > now {
            break;
        }
        for (hook, events) in hooks.as_array().unwrap_or_default() {
            let Some(hook) = runs(hook, extensions, host) else {
                continue;
            };
            for (_, event) in events.as_array().unwrap_or_default() {
                let recurrence = match event.get_str("schedule").filter(|s| !s.is_empty()) {
                    Some(schedule) => {
                        let schedule = schedule.to_php_string();
                        let known = schedules
                            .iter()
                            .find(|(name, _)| name.as_bytes() == schedule);
                        let Some(every) = known else { continue };
                        Some(every.clone())
                    }
                    None => None,
                };
                if let Some(args) = event
                    .get_str("args")
                    .filter(|args| args.as_array().is_some())
                {
                    let args = args.clone();
                    due.push(Event {
                        at,
                        hook: hook.clone(),
                        args,
                        recurrence,
                    });
                }
            }
        }
    }
    Ok(due)
}

/// The hook HyScribe runs of a stored hook name: core's job, else an
/// extension's that `extensions` answers. The Site Health check without a
/// `host` to read the machine stays PHP's, as any other PHP-only hook.
fn runs(
    hook: &Key,
    extensions: Option<&dyn Extensions>,
    host: Option<&dyn SiteHealth>,
) -> Option<Hook> {
    if let Some(job) = Job::of(hook) {
        if job == Job::SiteHealthCheck && host.is_none() {
            return None;
        }
        return Some(Hook::Core(job));
    }
    let name = String::from_utf8(hook.to_php_string()).ok()?;
    let answered = extensions.is_some_and(|extensions| extensions.answers(&name));
    answered.then_some(Hook::Extension(name))
}

/// `wp-cron.php`'s run of `event` at `ctx.now`, with no user: rescheduled
/// when recurring, unscheduled, then its job or `extensions`' callbacks,
/// all in the one action, so a job that fails leaves its event as it was.
/// `uploads` is the uploads folder, which holds the personal data exports,
/// and the store the files of the attachments it deletes are in.
/// `host` runs the Site Health check, which reads the machine; with none the
/// job is an error, as [`wp_get_ready_cron_jobs`] never lists it without one.
pub async fn run(
    write: &mut Write<'_>,
    (ctx, uploads): (&Context, Uploads<'_>),
    event: &Event,
    (extensions, host): (Option<&dyn Extensions>, Option<&dyn SiteHealth>),
) -> Result<()> {
    let mut crons = _get_cron_array(write).await?;
    reschedule(&mut crons, ctx.now, event);
    let hook = event.hook.name();
    remove(&mut crons, Some(event.at), hook, &key(&event.args));
    _set_cron_array(write, crons).await?;
    let job = match &event.hook {
        Hook::Core(job) => *job,
        Hook::Extension(hook) => {
            // do_action_ref_array() passes the arguments' values in order.
            let args = event.args.as_array().unwrap_or_default();
            let args = args.iter().map(|(_, arg)| arg.clone()).collect();
            return match extensions {
                Some(extensions) => extensions.fire(write, hook, args).await,
                None => Ok(()),
            };
        }
    };
    let posts = matches!(
        job,
        Job::PublishFuturePost | Job::ScheduledDelete | Job::AutoDraftDelete
    );
    let registered = match extensions {
        Some(extensions) if posts => extensions.registrations(write).await,
        _ => Registrations::default(),
    };
    let own = &registered.types[..];
    let known: Option<Arc<dyn Dispatch>> = match registered.args {
        args if args.is_empty() => None,
        args => Some(Arc::new(Known(args))),
    };
    let done = async {
        match job {
            Job::PublishFuturePost => {
                // do_action_ref_array() passes the arguments' values in order.
                let first = event.args.as_array().and_then(<[_]>::first);
                let post = first.map_or(0, |(_, post)| post.to_int());
                let post = u64::try_from(post).unwrap_or(0);
                check_and_publish_future_post(write, ctx, post, own).await
            }
            Job::ScheduledDelete => wp_scheduled_delete(write, ctx, uploads.files, own).await,
            Job::DeleteExpiredTransients => Ok(write.delete_expired_transients(ctx.now).await?),
            Job::AutoDraftDelete => wp_delete_auto_drafts(write, ctx, own).await,
            Job::DeleteOldExportFiles => {
                wp_privacy_delete_old_export_files(uploads.exports, ctx.now);
                Ok(())
            }
            Job::CleanupRequests => wp_privacy_personal_data_cleanup_requests(write, ctx).await,
            Job::SiteHealthCheck => match host {
                Some(host) => host.check(write).await,
                None => Err(Error::Unported("the Site Health check with no host")),
            },
        }
    };
    match known {
        // None leaves the hooks of the thread as they are.
        None => done.await,
        known => within(known, done).await,
    }
}

#[cfg(test)]
mod tests;
