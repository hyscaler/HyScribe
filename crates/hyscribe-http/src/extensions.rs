// SPDX-License-Identifier: AGPL-3.0-or-later

//! The extensions a request runs (MVP 11.3, ADR 0022): those `active_plugins`
//! names that are installed and approved, with the hooks of the request's
//! work answered by them, and the site their host calls reach. A page
//! view's database calls each run in a transaction of their own; an
//! action's run in the action's, while it waits for the extensions.

use std::collections::BTreeSet;
use std::future::Future;
use std::io::Read as _;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderValue, Method, header};
use hyscribe_auth::sessions::Sessions;
use hyscribe_config::{Constants, Secret};
use hyscribe_db::cache::{Table, Tables, Written};
use hyscribe_db::{Accounts, Allowance, Db, DbError, Open, Write, Writer};
use hyscribe_ext::lists::{UNSERVED, UserList};
use hyscribe_ext::sql::{
    Answer as Rows, Bounds, CheckedStatement, CoreIndex, Kind, Shown as Readers, Unanswered,
};
use hyscribe_ext::{
    Asset, AssetKind, Begun, Caps, DateCall, Fault, Found, Grants, Incoming, Kept, KeptCall, Mark,
    Message, NewPost, NotDone, ObjectKind, Outgoing, OwnStatus, OwnTaxonomy, OwnType, Post,
    Removal, Report, Request, SavedPost, SignedOn, Superglobals, TermCall, Termed, Unkept, Unmade,
    UploadAsk,
};
use hyscribe_fetch::{Args, Client};
use hyscribe_mail::{Mail, Mailer};
use hyscribe_model::PostQuery;
use hyscribe_model::hooks::{self, Dispatch};
use hyscribe_phpser::{Key, Value, lookup, stripslashes};
use hyscribe_render::date::{Zone, format_unix};
use hyscribe_write::Read;
use hyscribe_write::caps::Caps as UserCaps;
use hyscribe_write::comments::{
    Commenter, Moderation, NewComment, delete_comment, insert_comment, moderate, new_comment,
    spam_comment, trash_comment,
};
use hyscribe_write::cron;
use hyscribe_write::options::{
    Autoload, Meta, add_metadata, add_option, delete_metadata, delete_option,
    delete_site_transient, delete_transient, peek_transient, peek_transient_in, sanitize_option,
    sanitize_update, set_site_transient, set_transient, unexpired_transient_in, update_metadata,
    update_option, update_user_option,
};
use hyscribe_write::posts::{
    Context, PostArgs, PostType, Removal as Removed, wp_insert_attachment,
    wp_insert_core_post_data, wp_insert_page_data, wp_insert_post_data, wp_insert_registered_post,
    wp_remove_core_post, wp_remove_registered_post, wp_untrash_page, wp_update_core_post_data,
    wp_update_post_data,
};
use hyscribe_write::roles::{
    add_role, add_role_from, editable_roles, remove_role, set_cap, sync_role,
};
use hyscribe_write::terms::{
    DefaultTerm, Deletion, Registered, Taxonomy, TermArgs, TermError, TermRef, wp_delete_term,
    wp_insert_term, wp_set_object_terms, wp_update_post_term_count, wp_update_term,
};
use hyscribe_write::users::{UserData, update_login, wp_update_user};

use hyscribe_write::themes::write_theme_mods;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

use crate::Site;
use crate::uploads::attach::save;

mod accounts;
mod attachments;
pub(crate) mod comments;
pub(crate) mod customize;
mod dates;
mod helpers;
pub(crate) mod main_query;

mod images;
pub(crate) mod loops;
mod query;
mod reads;
mod site_info;
pub(crate) mod theme;
mod url_posts;
mod urls;
pub(crate) use accounts::Visit;
pub(crate) use query::{Listed, link_query};
pub(crate) use reads::taxonomy_object;
pub(crate) use theme::{Failed, Theme};

/// What a sign in name's change answers where no login sessions are kept
/// to end with it.
const NO_SESSIONS: &str = "a sign in name changes only where its sessions can end";

/// What a database call answers without a writer: shadow mode (ADR 0010).
const READ_ONLY: &str = "the site is read only";

/// What a write of an admin action answers before the extension's own checks.
pub(crate) const UNCHECKED: &str =
    "an admin action writes once a nonce and a capability passed in the request";

/// What `media_handle_upload` answers inside a transaction: its attachment
/// is written on connections of its own and would outlive a rollback.
const IN_TRANSACTION: &str =
    "media_handle_upload cannot run in a transaction or an action; call it outside";

/// What an extension's statement answers outside an action when its
/// database account could not be made (ADR 0025).
const NO_ACCOUNT: &str = "the extension has no database account";

/// What a call answers once the action it ran in has gone.
const GONE: &str = "the action ended";

/// What a request answers with outbound fetches off (`HTTP_OUTBOUND`), or
/// from an action, which fetches nothing.
const NO_FETCHES: &str = "outbound requests are off";

/// Database work of an extension's host call, run in an action's `Write`.
use hyscribe_write::actions::Job;

/// A write of an extension's to its site, counted when dropped.
struct Counted(Arc<Written>, String);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.write(&self.1);
    }
}

/// Where an extension's database calls run.
enum Through {
    /// Each in a transaction of its own, committed at once; an extension's
    /// statement on its own account when the site makes them, else a
    /// `SELECT` on the read session.
    Own(Option<Arc<Writer>>, Db, Option<Arc<Accounts>>, Handle),
    /// In the action's transaction, which runs the jobs sent while it waits,
    /// the writes of its site counted.
    Action(mpsc::Sender<Sent>, Arc<Written>),
}

/// How long an extension's transaction in a page view stays open: what its
/// calls may take in a request at most (`[limits] request_ms`).
const TRANSACTION: std::time::Duration = std::time::Duration::from_secs(2);

/// What a database call answers once its transaction was rolled back at its
/// time, and before the extension ended it.
const EXPIRED: &str = "the transaction ran out of time and was rolled back";

/// What an extension's statement answers, with accounts on, while another
/// extension's transaction holds the connection it would run on.
const ELSEWHERE: &str =
    "another extension's transaction is open, outside this extension's database account";

/// The transaction an extension holds open in a page view.
#[derive(Default)]
enum Opened {
    #[default]
    Closed,
    /// With the extensions in it: its own, then those of its savepoints.
    Open(Box<Open>, Handle, Vec<String>),
    /// Rolled back at its time, or a call is running in it.
    Lost,
}

impl Opened {
    fn closed(&self) -> bool {
        matches!(self, Opened::Closed)
    }

    /// Whether `tables` are as they were before it: none is open, or it did
    /// not write any of them.
    fn leaves(&self, tables: Tables) -> bool {
        match self {
            Opened::Closed => true,
            Opened::Open(open, ..) => !open.wrote(tables),
            Opened::Lost => false,
        }
    }

    /// Whether `slug`'s statements may run in it: one rolled back at its
    /// time answers that when they are sent.
    fn holds(&self, slug: &str) -> bool {
        match self {
            Opened::Open(_, _, slugs) => slugs.iter().any(|held| held == slug),
            _ => true,
        }
    }

    /// The savepoints' extensions, while it is open.
    fn slugs(&mut self) -> Option<&mut Vec<String>> {
        match self {
            Opened::Open(_, _, slugs) => Some(slugs),
            _ => None,
        }
    }

    /// What it holds, for a call to run in it: lost unless put back.
    fn take(&mut self) -> Opened {
        match self {
            Opened::Closed => Opened::Closed,
            _ => std::mem::replace(self, Opened::Lost),
        }
    }
}

/// The time the read of one user `[users] served` may show takes.
const STAFF_READ: std::time::Duration = std::time::Duration::from_millis(500);

/// A change of a comment that is there, by the user who may edit it.
enum CommentChange {
    Status(String),
    /// `$force`, and the comment types that may be deleted.
    Delete(bool, BTreeSet<String>),
    /// The comment types that may be marked, and those that may be deleted.
    Mark(Mark, BTreeSet<String>, BTreeSet<String>),
}

impl CommentChange {
    /// What a comment of type `kind` is not the extension's to do, on a site
    /// that keeps its trash for `days`.
    fn withheld(&self, kind: &str, days: u32) -> Option<&'static str> {
        match self {
            CommentChange::Delete(_, kinds) if !kinds.contains(kind) => Some("delete"),
            CommentChange::Mark(_, kinds, _) if !kinds.contains(kind) => Some("change"),
            // Without a trash PHP deletes it.
            CommentChange::Mark(Mark::Trash, _, deletes)
                if days == 0 && !deletes.contains(kind) =>
            {
                Some("delete")
            }
            _ => None,
        }
    }
}

/// The transaction a request's reads look into, with what is kept beside it
/// while one of them runs in it.
struct Lent {
    opened: Arc<std::sync::Mutex<Opened>>,
    beside: std::sync::Mutex<Option<(Handle, Vec<String>)>>,
}

impl hyscribe_db::Holder for Lent {
    fn wrote(&self, tables: Tables) -> bool {
        !lock(&self.opened).leaves(tables)
    }

    fn take(&self) -> Option<Open> {
        let Opened::Open(open, handle, slugs) = lock(&self.opened).take() else {
            return None;
        };
        *lock(&self.beside) = Some((handle, slugs));
        Some(*open)
    }

    fn give(&self, open: Option<Open>) {
        if let (Some(open), Some((handle, slugs))) = (open, lock(&self.beside).take()) {
            *lock(&self.opened) = Opened::Open(Box::new(open), handle, slugs);
        }
    }
}

/// Rolls back what `opened` holds at its time, also while its extension
/// does something else than ask the database.
async fn expire(opened: Arc<std::sync::Mutex<Opened>>, until: tokio::time::Instant) {
    tokio::time::sleep_until(until).await;
    let expired = {
        let mut opened = lock(&opened);
        // One opened since has a time of its own.
        if matches!(&*opened, Opened::Open(open, ..) if open.until() <= until) {
            std::mem::replace(&mut *opened, Opened::Lost)
        } else {
            Opened::Closed
        }
    };
    if let Opened::Open(open, ..) = expired {
        open.rollback().await;
    }
}

/// What the extensions' thread sends an action: a job, or that it is done.
enum Sent {
    Job(Job),
    Done,
}

/// Tells the action the extensions' thread is done, when it ends, also by
/// a panic.
struct Done(mpsc::Sender<Sent>);

impl Drop for Done {
    fn drop(&mut self) {
        let _ = self.0.blocking_send(Sent::Done);
    }
}

/// The client of an extension's requests, the site's `home` and the
/// runtime that runs them.
struct Outbound(Option<Arc<Client>>, String, Handle);

/// `settings_fields()` of each settings group, made for the admin page
/// the request serves (SDK 0.4).
#[derive(Default)]
pub(crate) struct Fields {
    groups: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    /// Published only after the options transaction commits.
    pub(crate) saved: std::sync::Mutex<Option<Arc<crate::admin::SettingsReturn>>>,
}

impl Fields {
    /// The groups' fields of the page about to be printed.
    pub(crate) fn set(&self, fields: std::collections::BTreeMap<String, Vec<u8>>) {
        *lock(&self.groups) = fields;
    }
}

/// A user's capabilities, `user_can( $user, $cap, ...$args )`.
pub(crate) type Can = Arc<dyn Fn(&str, &[Value]) -> bool + Send + Sync>;

/// Which users the site shows its visitors: the authors of published posts
/// where the users endpoint lists them (`REST_PUBLIC_USERS`), any user where
/// author archives are served (`AUTHOR_ARCHIVES`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Shown {
    pub(crate) public_users: bool,
    pub(crate) author_archives: bool,
}

/// Who the extensions' calls answer for. A REST request to an extension's
/// route (SDK 0.5) runs as the user the REST API authenticated, whose
/// capabilities the `auth` calls answer; no one elsewhere. The `meta`
/// interface's user reads also know the logged in user of an hs-admin
/// screen or a page, and which users the site shows (ADR 0022).
#[derive(Default)]
pub(crate) struct Viewer {
    rest: std::sync::Mutex<Option<(u64, Can)>>,
    /// The screen's or the page's user, and whether they may list users there.
    logged_in: std::sync::Mutex<Option<(u64, bool)>>,
    /// The current user's session token, which their nonces are made with.
    token: std::sync::Mutex<Vec<u8>>,
    /// Who sent the request, where its answer is still to be sent.
    visit: std::sync::Mutex<Option<Arc<Visit>>>,
    /// The session cookies an account call sets on the answer, the last
    /// call's.
    cookies: std::sync::Mutex<Vec<String>>,
    /// Whether an extension's admin action still has to check its nonce and
    /// capability, and writes nothing until then.
    unchecked: AtomicBool,
    /// The user the REST API let in by its nonce or a key, 0 for none.
    vouched: std::sync::atomic::AtomicU64,
    shown: Shown,
}

impl Viewer {
    /// No one yet, on a site that shows its visitors `shown`.
    pub(crate) fn showing(shown: Shown) -> Viewer {
        Viewer {
            shown,
            ..Viewer::default()
        }
    }

    /// The REST request's user and their capabilities.
    pub(crate) fn set(&self, user: u64, can: Can) {
        *lock(&self.rest) = Some((user, can));
    }

    /// An extension's route of the REST request runs as `user`, whom its nonce
    /// or key named.
    pub(crate) fn vouch(&self, user: u64) {
        self.vouched
            .store(user, std::sync::atomic::Ordering::Relaxed);
    }

    /// The logged in user of an hs-admin screen or a front end page, and
    /// whether they may list users there.
    pub(crate) fn log_in(&self, user: u64, lists_users: bool) {
        *lock(&self.logged_in) = Some((user, lists_users));
    }

    fn user(&self) -> u64 {
        lock(&self.rest).as_ref().map_or(0, |(user, _)| *user)
    }

    fn can(&self, capability: &str, args: &[Value]) -> bool {
        let can = lock(&self.rest).as_ref().map(|(_, can)| can.clone());
        can.is_some_and(|can| can(capability, args))
    }

    /// The REST request's user and whether they may list users, once set.
    fn rest_reader(&self) -> Option<(u64, bool)> {
        let user = lock(&self.rest).as_ref().map(|(user, _)| *user)?;
        Some((user, self.can("list_users", &[])))
    }

    fn logged_in(&self) -> (u64, bool) {
        lock(&self.logged_in).unwrap_or_default()
    }

    /// The request's user, 0 for a visitor, once it is known.
    fn known(&self) -> Option<u64> {
        let rest = lock(&self.rest).as_ref().map(|(user, _)| *user);
        rest.or_else(|| lock(&self.logged_in).map(|(user, _)| user))
    }

    /// Whether the page's logged in user has `capability`, on a blocking
    /// thread where a download's response is settled.
    pub(crate) fn allows(&self, site: &Site, capability: &str) -> bool {
        let user = self.logged_in().0;
        user_can(
            (site, Handle::current(), crate::now()),
            user,
            (capability, &[]),
        )
    }

    /// The current user's session token, once their login is read.
    pub(crate) fn session(&self, token: &[u8]) {
        *lock(&self.token) = token.to_vec();
    }

    /// Who sent the request.
    pub(crate) fn visited(&self, visit: Visit) {
        *lock(&self.visit) = Some(Arc::new(visit));
    }

    /// Whether the writes of the request wait for its action's own checks.
    pub(crate) fn hold_writes(&self, unchecked: bool) {
        self.unchecked.store(unchecked, Ordering::Relaxed);
    }

    /// The session cookies to send with the answer.
    pub(crate) fn cookies(&self) -> Vec<String> {
        lock(&self.cookies).clone()
    }
}

/// `wp_rand()`'s default `$max`, and the furthest from 0 a bound may be.
const MAX_RAND: u64 = 4_294_967_295;

/// `wp_get_current_user()` of user `id`: its ID and roles, its profile
/// when `shown`, its sign in name with it and its address; ID 0 for no one.
fn current_user(site: &Site, id: u64, (profile, login, email): (bool, bool, bool)) -> Value {
    use hyscribe_render::site::Site as _;
    let reads = crate::reads::Reads::new(site, Handle::current());
    let user = reads.user(id);
    let prefix = site.db.prefix();
    let caps = user
        .as_ref()
        .and_then(|user| reads.wait(site.db.user_meta(user.id, &format!("{prefix}capabilities"))));
    let defined = reads::entries(reads.option(&format!("{prefix}user_roles")));
    let roles = reads::role_names(caps, &defined);
    let mut fields = vec![
        (
            "ID",
            Value::Int(
                user.as_ref()
                    .map_or(0, |user| i64::try_from(user.id).unwrap_or(0)),
            ),
        ),
        ("roles", roles),
    ];
    if let (Some(user), true) = (&user, profile) {
        fields.push(("display_name", Value::String(user.display_name.clone())));
        fields.push(("user_nicename", Value::String(user.nicename.clone())));
        fields.push(("user_url", Value::String(user.url.clone())));
        if login {
            fields.push(("user_login", Value::String(user.login.clone())));
        }
    }
    if let (Some(user), true) = (&user, email) {
        fields.push(("user_email", Value::String(user.email.clone())));
    }
    // A failed read reads as no user, as the reads of `[users]` do.
    let _ = reads.finish();
    crate::admin::object(fields)
}

/// `user_can( $user, $cap, ...$args )` on `site`: no one can do anything.
pub(crate) fn user_can(
    (site, handle, now): (&Site, Handle, i64),
    user: u64,
    (cap, args): (&str, &[Value]),
) -> bool {
    // A hook may ask from within a write, whose thread runs its database work.
    tokio::task::block_in_place(|| {
        let reads = crate::login::LoginReads::new(site, handle, now);
        let caps = hyscribe_auth::caps::User::load(&reads, site.db.prefix(), user);
        user != 0 && caps.has_cap(&reads, cap, args)
    })
}

/// Who an action's extensions write posts as (`wp_insert_post()`): the
/// acting user, on the site at `home` with its admin at `admin`.
#[derive(Clone)]
pub(crate) struct Posting {
    pub(crate) user: u64,
    /// Activation and deactivation run without the request's session token.
    pub(crate) switched: bool,
    /// `is_admin()` of the request.
    pub(crate) is_admin: bool,
    pub(crate) home: String,
    pub(crate) admin: String,
    pub(crate) constants: Constants,
    /// The configured `SECRET_KEY` where `wp_salt()` takes it.
    pub(crate) secret: Option<Secret>,
    /// Which users the site shows its visitors.
    pub(crate) shown: Shown,
    /// The uploads folder, where its files are placed.
    pub(crate) uploads: Option<Arc<crate::Uploads>>,
    /// The login sessions, which a sign in name's change ends.
    pub(crate) sessions: Option<Arc<Sessions>>,
    /// Core's transport for the acting user's comment approvals.
    pub(crate) mailer: Option<Arc<Mailer>>,
}

impl Posting {
    /// What `user` writes with on `site`, 0 for no user, in a request that
    /// `is_admin()`.
    fn of(site: &Site, user: u64, is_admin: bool) -> Posting {
        Posting {
            user,
            switched: false,
            is_admin,
            home: site.home.clone(),
            admin: format!("{}/hs-admin/", site.home),
            constants: site.constants,
            secret: site.secret_key(),
            shown: site.shown(),
            uploads: site.uploads.clone(),
            sessions: site.sessions.clone(),
            mailer: Some(site.mailer.clone()),
        }
    }
}

impl Posting {
    /// The posts' context, `kses_init()` asking whether the user may post
    /// unfiltered HTML.
    async fn context(&self, write: &mut Write<'_>, can_publish: bool) -> Result<Context, DbError> {
        let caps = UserCaps::load(write, self.user, None, self.constants).await?;
        Ok(Context {
            user: self.user,
            can_publish,
            home: self.home.as_bytes().to_vec(),
            upload_host: hyscribe_render::link::host(self.admin.as_bytes()),
            unfiltered_html: caps.can("unfiltered_html", &[]),
            is_admin: self.is_admin,
            constants: self.constants,
            now: crate::now(),
        })
    }
}

/// How an extension's `wp_mail()` leaves.
enum Mailing {
    /// In a request: queued for the site's transport, on the runtime.
    Now(Arc<Mailer>, Handle),
    /// In a cron event: kept in the event's outbox, which is sent once the
    /// event's callbacks have run.
    Later(Arc<Outbox>),
}

/// The most messages one cron event's callbacks may leave to send, or one
/// request's extensions, within the relay's 60 a minute (ADR 0016).
const OUTBOX_MESSAGES: usize = 50;

/// The most bytes of messages, their attachments among them, one cron
/// event's outbox holds.
const OUTBOX_BYTES: usize = 2 << 20;

/// The messages a cron event's extensions mailed, kept until the event
/// ends, bounded in count and size so a looping callback cannot grow the
/// work that follows it.
#[derive(Default)]
pub(crate) struct Outbox {
    held: std::sync::Mutex<(Vec<Mail>, usize)>,
    /// Whether the event's callbacks have ended and its mail left.
    closed: std::sync::atomic::AtomicBool,
}

impl Outbox {
    /// Keeps `mail` to send, unless the outbox is full or closed: a callback
    /// that mails once the event's mail is out, from a mail hook, has none
    /// to send it with.
    fn keep(&self, mail: Mail) -> Result<(), String> {
        if self.closed.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("the event's mail has already been sent".into());
        }
        let size = mail.size();
        let mut held = lock(&self.held);
        if held.0.len() >= OUTBOX_MESSAGES || held.1 + size > OUTBOX_BYTES {
            return Err("the event's mail is more than an event may send".into());
        }
        held.1 += size;
        held.0.push(mail);
        Ok(())
    }

    /// Keeps the outbox from taking more: its messages are about to leave.
    fn close(&self) {
        self.closed.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// The messages kept, in the order they were mailed, the outbox empty.
    fn take(&self) -> Vec<Mail> {
        let mut held = lock(&self.held);
        held.1 = 0;
        std::mem::take(&mut held.0)
    }
}

/// The keys to the text `wanted` within `value`, an array of any depth.
fn keys_to(value: &Value, wanted: &[u8]) -> Option<Vec<Key>> {
    let Value::Array(entries) = value else {
        return (value.to_php_string() == wanted).then(Vec::new);
    };
    entries.iter().find_map(|(key, value)| {
        let mut keys = keys_to(value, wanted)?;
        keys.insert(0, key.clone());
        Some(keys)
    })
}

/// The `name` and `type` of the file of `$_FILES` whose `tmp_name` is
/// `tmp_name`, at the same keys as it: of `photos[]`, PHP keeps an array of
/// each.
fn sent_entry(files: &Value, tmp_name: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let fields = files.as_array()?;
    fields.iter().find_map(|(_, entry)| {
        let entry = entry.as_array()?;
        let part = |name: &str| lookup(entry, name);
        let keys = keys_to(part("tmp_name")?, tmp_name.as_bytes())?;
        let at = |name: &str| {
            let found = keys.iter().try_fold(part(name)?, |value, key| {
                let entries = value.as_array()?;
                entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
            });
            found.map(Value::to_php_string)
        };
        Some((
            at("name").unwrap_or_default(),
            at("type").unwrap_or_default(),
        ))
    })
}

/// The superglobals and files of the page view or REST request being
/// served; empty elsewhere. Whether an extension read one that requests for
/// the same page differ in, which keeps it out of the page cache (ADR 0027).
#[derive(Default)]
pub(crate) struct Held(
    std::sync::Mutex<(Arc<Superglobals>, Uploads)>,
    std::sync::atomic::AtomicBool,
    /// The post writes the request's extensions made.
    std::sync::atomic::AtomicU32,
    /// The user writes they made.
    std::sync::atomic::AtomicU32,
    /// The files of the request they asked to keep, and their bytes.
    std::sync::atomic::AtomicU32,
    std::sync::atomic::AtomicU64,
    /// The messages they mailed.
    std::sync::atomic::AtomicUsize,
);

/// The most post writes (inserts, updates, trashes, deletes and term writes)
/// the extensions of one request make, so a hook looping over them cannot
/// write without end inside the request's time.
const MAX_POST_WRITES: u32 = 500;

/// The most user writes (profile fields and sign in names) the extensions
/// of one request make.
const MAX_USER_WRITES: u32 = 20;

/// The most files of a request its extensions keep in the uploads folder,
/// and the least bytes of them that are allowed, twice `UPLOAD_MAX_SIZE`
/// where that is more, so a hook looping over them cannot fill the disk.
const MAX_KEPT_FILES: u32 = 10;
const MAX_KEPT_BYTES: u64 = 16 << 20;

/// What PHP answers for a name no upload of the request has (`is_uploaded_file()`).
const NOT_UPLOADED: &str = "Specified file failed upload test.";

/// The files of a request that arrived, by their `tmp_name`: slices of its
/// body, as no file is written.
pub(crate) type Uploads = Vec<(String, Bytes)>;

impl Held {
    /// Takes the file `tmp_name` out of the request: one kept is moved, as
    /// `move_uploaded_file()` moves it, and no later call finds it.
    fn moved(&self, tmp_name: &str) {
        lock(&self.0).1.retain(|(name, _)| name != tmp_name);
    }

    /// The request's superglobals and files, once it is read.
    pub(crate) fn set(&self, (superglobals, uploads): (Superglobals, Uploads)) {
        *lock(&self.0) = (Arc::new(superglobals), uploads);
    }

    /// `$_POST` as core rewrites it once the request is read.
    pub(crate) fn set_post(&self, post: Value) {
        let mut held = lock(&self.0);
        held.0 = Arc::new(Superglobals {
            post,
            ..(*held.0).clone()
        });
    }

    /// `$_REQUEST`, unslashed, read by the host itself.
    pub(crate) fn request(&self) -> Value {
        lock(&self.0).0.request.clone()
    }

    /// `$_POST` as an extension reads it.
    #[cfg(test)]
    pub(crate) fn post(&self) -> Value {
        lock(&self.0).0.post.clone()
    }
}

/// Whether the extensions of the page view on `site` keep it out of the
/// page cache: one read a superglobal requests for one page differ in, or
/// answered true to `donotcachepage`, `DONOTCACHEPAGE` as a filter.
pub(crate) fn refuse_cache(site: &Site) -> bool {
    site.running.as_ref().is_some_and(|running| {
        running
            .superglobals
            .1
            .load(std::sync::atomic::Ordering::Relaxed)
            || hyscribe_model::hooks::apply_filters("donotcachepage", false, &[])
    })
}

/// A request's superglobals and files, a POST's form read as PHP reads it
/// with `UPLOAD_MAX_SIZE` as `upload_max_filesize`, `$_GET` from the query
/// of `uri`, its path and query, made by `method`.
pub(crate) fn superglobals(
    site: &Site,
    (headers, body, peer): (&HeaderMap, &Bytes, Option<std::net::IpAddr>),
    (uri, method): (&str, &Method),
) -> (Superglobals, Uploads) {
    let post = method == Method::POST;
    let empty = || Value::Array(Vec::new());
    let (post, files, uploads) = match post.then(|| form(site, headers, body)).flatten() {
        Some(form) => form,
        None if post => {
            let path = uri.split('?').next().unwrap_or_default();
            let kind = headers.get(header::CONTENT_TYPE).map(HeaderValue::as_bytes);
            let fields = kind
                .filter(|_| path.ends_with(crate::comment_post::PATH))
                .and_then(crate::multipart::boundary)
                .and_then(|boundary| crate::multipart::comment_form(body, boundary));
            let post = fields.unwrap_or_else(|| crate::trackback::form(headers, body));
            (post, empty(), Vec::new())
        }
        None => (empty(), empty(), Vec::new()),
    };
    let remote = crate::comment_post::client_addr(site, headers, peer);
    let superglobals = globals(site, (headers, remote), (uri, post), (method, files));
    (superglobals, uploads)
}

/// `$_POST`, `$_FILES` and the files that arrived, by their `tmp_name`, of
/// a `multipart/form-data` body as PHP reads it with `UPLOAD_MAX_SIZE` as
/// `upload_max_filesize`; `None` for another body, or one it cannot read.
pub(crate) fn form(
    site: &Site,
    headers: &HeaderMap,
    body: &Bytes,
) -> Option<(Value, Value, Uploads)> {
    let form = crate::multipart::sent(headers, body)?;
    let (files, uploads) = arrived(site, &form, body);
    Some((form.post(), files, uploads))
}

/// `$_FILES` of `form`, read from `body`, and the files that arrived.
pub(crate) fn arrived(
    site: &Site,
    form: &crate::multipart::Form,
    body: &Bytes,
) -> (Value, Uploads) {
    let (files, arrived) = form.files(site.upload_max());
    let named = arrived.iter().enumerate();
    let uploads =
        named.map(|(n, bytes)| (crate::multipart::tmp_name(n + 1), body.slice_ref(bytes)));
    (files, uploads.collect())
}

/// Keeps a request's [`superglobals`] for the extensions running on `site`.
pub(crate) fn hold_superglobals(
    site: &Site,
    read: (&HeaderMap, &Bytes, Option<std::net::IpAddr>),
    asked: (&str, &Method),
) {
    if let Some(running) = &site.running {
        running.superglobals.set(superglobals(site, read, asked));
    }
}

/// The fields of the login screens that no extension reads, by any name, in
/// the form, the query or the request's address: the password and its
/// confirmation, the login and the address of an account, a reset key, a
/// protected post's password and the key of a personal data request.
const SECRET_FIELDS: [&[u8]; 13] = [
    b"pwd",
    b"log",
    b"pass1",
    b"pass2",
    b"pass1-text",
    b"user_pass",
    b"user_login",
    b"user_email",
    b"rp_key",
    b"key",
    b"login",
    b"post_password",
    b"confirm_key",
];

/// The fields the hs-admin forms take a password in: the administrator's own,
/// asked again before a permission is approved, and a user's new one.
const ADMIN_PASSWORDS: [&[u8]; 4] = [b"pwd", b"pass1", b"pass2", b"pass1-text"];

/// The fields a post's own password is in: the classic editor's, which posts
/// the one it has too, and Quick Edit's.
const POST_PASSWORDS: [&[u8]; 2] = [b"post_password", b"hidden_post_password"];

/// The post the classic editor autosaves in the heartbeat's data, whose form
/// `[admin] meta_boxes` alone gives when it is saved.
const AUTOSAVED: &[u8] = b"wp_autosave";

/// The fields no extension reads in the form or the query of the hs-admin
/// request for `path` of the fields `request`: the passwords, and on
/// `admin-ajax` a post's and the autosaved post in core's own actions, as an
/// extension's form posts its fields there too.
pub(crate) fn admin_withheld(path: &str, request: &Value) -> Vec<&'static [u8]> {
    let action = || request.get_str("action").map(Value::to_php_string);
    let core =
        |action: Vec<u8>| hyscribe_admin::actions::core_ajax(&String::from_utf8_lossy(&action));
    match path {
        "/hs-admin/admin-ajax" if action().is_some_and(core) => {
            [&POST_PASSWORDS[..], &[AUTOSAVED]].concat()
        }
        "/hs-admin/admin-ajax" => Vec::new(),
        "/hs-admin/post" | "/hs-admin/edit" => [&ADMIN_PASSWORDS[..], &POST_PASSWORDS].concat(),
        _ => ADMIN_PASSWORDS.to_vec(),
    }
}

/// The passwords no extension reads in a REST request for `route`: a user's
/// or a post's on core's routes, also inside a batch. An extension's own
/// route takes the fields it declares.
pub(crate) fn rest_passwords(route: &[u8]) -> &'static [&'static [u8]] {
    let route = route.trim_ascii_start().to_ascii_lowercase();
    let core = [&b"/wp/"[..], b"/batch/"];
    match core.iter().any(|space| route.starts_with(space)) {
        true => &[b"password"],
        false => &[],
    }
}

/// `value` without the entries named in `names`, at any depth.
fn without(value: Value, names: &[&[u8]]) -> Value {
    let Value::Array(entries) = value else {
        return value;
    };
    let named = |key: &Key| matches!(key, Key::String(key) if names.contains(&key.as_slice()));
    let kept = entries.into_iter().filter(|(key, _)| !named(key));
    Value::Array(
        kept.map(|(key, value)| (key, without(value, names)))
            .collect(),
    )
}

/// `held` without the fields `names` in `$_GET`, `$_POST`, `$_REQUEST`, the
/// request's address and its referer.
pub(crate) fn withhold(held: &mut Superglobals, names: &[&[u8]]) {
    for fields in [&mut held.get, &mut held.post, &mut held.request] {
        *fields = without(std::mem::take(fields), names);
    }
    let addresses = held
        .server
        .iter_mut()
        .filter(|(name, _)| name == "REQUEST_URI" || name == "HTTP_REFERER");
    for (_, address) in addresses {
        let path = address.iter().take_while(|&&byte| byte != b'?').count();
        let query = address.get(path + 1..).unwrap_or_default();
        let sent = hyscribe_phpser::parse_str(query);
        // The whole query goes, as a name can be sent in many encodings.
        if without(sent.clone(), names) != sent {
            address.truncate(path);
        }
    }
}

/// [`hold_superglobals`] of a login screen's request, for the hooks of its
/// forms and its `authenticate` filter: `$_GET`, `$_POST` and `$_REQUEST`
/// and the request's address lose [`SECRET_FIELDS`], so a check reads the
/// field it needs (a CAPTCHA's answer) and never a password or a key.
pub(crate) fn hold_login_superglobals(
    site: &Site,
    read: (&HeaderMap, &Bytes, Option<std::net::IpAddr>),
    asked: (&str, &Method),
) {
    let Some(running) = &site.running else {
        return;
    };
    let (mut held, uploads) = superglobals(site, read, asked);
    withhold(&mut held, &SECRET_FIELDS);
    running.superglobals.set((held, uploads));
}

/// The superglobals of a request from `remote` to `uri`, its path and
/// query, whose form is `post`, made by `method`.
pub(crate) fn globals(
    site: &Site,
    (headers, remote): (&HeaderMap, Vec<u8>),
    (uri, post): (&str, Value),
    (method, files): (&Method, Value),
) -> Superglobals {
    let query = uri.split_once('?').map_or("", |(_, query)| query);
    // The home URL's, never the `Host` header's, which the client sets.
    let host = hyscribe_render::link::host(site.home.as_bytes());
    // A header sent more than once, joined by commas as PHP's server
    // interface gives it.
    let joined = |name: header::HeaderName| {
        let values: Vec<&[u8]> = headers
            .get_all(name)
            .iter()
            .map(HeaderValue::as_bytes)
            .collect();
        (!values.is_empty()).then(|| values.join(&b", "[..]))
    };
    let sent = [
        ("REQUEST_URI", Some(uri.as_bytes().to_vec())),
        (
            "REMOTE_ADDR",
            Some(remote).filter(|remote| !remote.is_empty()),
        ),
        (
            "HTTP_USER_AGENT",
            headers
                .get(header::USER_AGENT)
                .map(|v| v.as_bytes().to_vec()),
        ),
        (
            "HTTP_REFERER",
            headers.get(header::REFERER).map(|v| v.as_bytes().to_vec()),
        ),
        ("HTTP_ACCEPT", joined(header::ACCEPT)),
        ("HTTP_ACCEPT_LANGUAGE", joined(header::ACCEPT_LANGUAGE)),
        ("SERVER_NAME", Some(server_name(&host).to_vec())),
        ("HTTP_HOST", Some(host.clone())),
        ("HTTPS", crate::login::is_ssl(site).then(|| b"on".to_vec())),
        ("REQUEST_METHOD", Some(method.as_str().as_bytes().to_vec())),
    ];
    let server = sent
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_string(), value?)));
    let get = hyscribe_phpser::parse_str(query.as_bytes());
    let entries = |value: &Value| value.as_array().unwrap_or_default().to_vec();
    let request = hyscribe_phpser::array_merge(entries(&get), entries(&post));
    let cookies = headers.get_all(header::COOKIE).iter();
    Superglobals {
        server: server.collect(),
        get,
        post,
        request: Value::Array(request),
        cookies: crate::login::cookies(cookies.map(HeaderValue::as_bytes)),
        files,
        headers: None,
        range: joined(header::RANGE),
    }
}

/// A request's headers by name, one sent more than once joined by commas,
/// as PHP's server interface gives them.
pub(crate) fn sent_headers(headers: &HeaderMap) -> Vec<(String, Vec<u8>)> {
    let joined = headers.keys().map(|name| {
        let values = headers.get_all(name).iter().map(HeaderValue::as_bytes);
        let values: Vec<&[u8]> = values.collect();
        (name.to_string(), values.join(&b", "[..]))
    });
    joined.collect()
}

/// `host` without its port, as `$_SERVER['SERVER_NAME']` names the site.
fn server_name(host: &[u8]) -> &[u8] {
    let port = host.iter().rposition(|&b| b == b':');
    let ported = port.filter(|&at| host.get(at + 1..).is_some_and(digits));
    ported.and_then(|at| host.get(..at)).unwrap_or(host)
}

/// Whether `port` is digits, at least one.
fn digits(port: &[u8]) -> bool {
    !port.is_empty() && port.iter().all(u8::is_ascii_digit)
}

/// How a new `secret_key` is drawn: at random, but in tests of a failure.
type Draw = dyn Fn() -> std::io::Result<String>;

/// `stored`, the `secret_key` option, when `wp_salt()` takes it, else a key
/// `generate` draws, which is new and to be stored.
fn secret_key(stored: Option<Value>, generate: &Draw) -> Result<(Vec<u8>, bool), String> {
    match stored.filter(|key| !key.is_empty()) {
        Some(key) => Ok((key.to_php_string(), false)),
        None => generate()
            .map(|key| (key.into_bytes(), true))
            .map_err(failed),
    }
}

/// The site an extension's host calls reach, once their grants are
/// checked: where their database calls run, how they fetch, what the
/// active theme's calls answer from, the admin page's settings fields,
/// who asks, how they mail, who an action's posts are written as, the
/// request's superglobals and the configured `SECRET_KEY` where
/// `wp_salt()` takes it, the transaction an extension holds open, and the
/// login sessions a sign in name's change ends.
struct Live(
    Through,
    Option<Outbound>,
    Arc<Theme>,
    Arc<Fields>,
    Arc<Viewer>,
    Option<Mailing>,
    Option<Posting>,
    Arc<Held>,
    Option<Secret>,
    Arc<std::sync::Mutex<Opened>>,
    Option<Arc<Sessions>>,
    Option<Arc<crate::Uploads>>,
);

/// `wp_update_user()` of a login: the rename and the end of the user's
/// sessions, undone to the savepoint when the sessions cannot be removed.
async fn rename_login(
    write: &mut Write<'_>,
    sessions: &Sessions,
    id: u64,
    login: &[u8],
) -> Result<Result<Result<u64, String>, String>, hyscribe_write::Error> {
    write.savepoint().await?;
    let end = || sessions.destroy_all(id);
    let changed = match update_login(write, id, login, end).await {
        Err(hyscribe_write::Error::Sessions(err)) => {
            write.rollback_to().await?;
            return Ok(Err(failed(err)));
        }
        done => refused(done)?,
    };
    write.release().await?;
    Ok(Ok(changed.map(|_| id)))
}

/// A user write's answer: PHP's `WP_Error` code where `hyscribe-write`
/// refused it.
fn refused<T>(
    result: Result<T, hyscribe_write::Error>,
) -> Result<Result<T, String>, hyscribe_write::Error> {
    match result {
        Err(hyscribe_write::Error::Refused(code)) => Ok(Err(code.to_string())),
        other => other.map(Ok),
    }
}

/// `wp_update_user()`'s `$userdata` of the user `id` with `fields`, each a
/// profile field of `[users] write`.
fn user_data(id: u64, fields: &[(String, String)]) -> Result<UserData, String> {
    let mut data = UserData {
        id,
        ..UserData::default()
    };
    for (field, value) in fields {
        let slot = match field.as_str() {
            "display_name" => &mut data.display_name,
            "user_nicename" => &mut data.user_nicename,
            "user_url" => &mut data.user_url,
            "first_name" => &mut data.first_name,
            "last_name" => &mut data.last_name,
            "nickname" => &mut data.nickname,
            "description" => &mut data.description,
            _ => return Err(format!("{field} is not a profile field")),
        };
        *slot = Some(value.clone().into_bytes());
    }
    Ok(data)
}

/// Sets the fields `$postarr` gives on `args`, unslashed, as `wp_insert_post()`
/// takes them over the post's own on an update.
fn given(postarr: &Value, args: &mut PostArgs) {
    let entries = postarr.as_array().unwrap_or_default();
    let field = |key| lookup(entries, key).map(|value| stripslashes(&value.to_php_string()));
    let text = |key| field(key).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
    let bytes = [
        ("post_title", &mut args.title),
        ("post_content", &mut args.content),
        ("post_content_filtered", &mut args.content_filtered),
        ("post_excerpt", &mut args.excerpt),
        ("post_password", &mut args.password),
        ("to_ping", &mut args.to_ping),
        ("guid", &mut args.guid),
    ];
    for (key, slot) in bytes {
        if let Some(value) = field(key) {
            *slot = value;
        }
    }
    let texts = [
        ("post_type", &mut args.post_type),
        ("post_status", &mut args.status),
        ("comment_status", &mut args.comment_status),
        ("ping_status", &mut args.ping_status),
        ("post_date", &mut args.date),
        ("post_date_gmt", &mut args.date_gmt),
        ("post_mime_type", &mut args.mime_type),
    ];
    for (key, slot) in texts {
        if let Some(value) = text(key) {
            *slot = value;
        }
    }
    if let Some(name) = field("post_name") {
        args.name = Some(name);
    }
    if let Some(parent) = lookup(entries, "post_parent") {
        args.parent = u64::try_from(parent.to_int()).unwrap_or_default();
    }
    if let Some(order) = lookup(entries, "menu_order") {
        args.menu_order = order.to_int();
    }
    if let Some(author) = lookup(entries, "post_author") {
        args.author = Some(author.to_int().unsigned_abs());
    }
}

/// The terms `other` gives a post. `tax_input` replaces the default category
/// the save gives, an empty list too, as PHP's `wp_set_post_terms()` does.
fn assigned(other: &SavedPost, args: &mut PostArgs) {
    if let Some(ids) = &other.category {
        let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
        let ids = ids.join(",").into_bytes();
        args.tax_input.push((Taxonomy::Category, ids));
    }
    if let Some(tags) = &other.tags {
        args.tax_input.push((Taxonomy::PostTag, tags.clone()));
    }
    let terms = other.terms.iter();
    args.registered_terms = terms
        .map(|(own, given)| (registered(own), given.clone()))
        .collect();
}

/// A taxonomy of the extension's as the term writes take it.
fn registered(own: &OwnTaxonomy) -> Registered {
    Registered {
        name: own.name.clone(),
        hierarchical: own.hierarchical,
        object_types: own.object_types.clone(),
        default_term: own.default_term,
        counter: own.counter.clone(),
    }
}

/// `wp_insert_term()` and `wp_update_term()`'s `$args`: texts slashed, as
/// the extension gave them, and `parent`.
fn term_args(args: &Value) -> TermArgs<'_> {
    let entries = args.as_array().unwrap_or_default();
    let text = |key| lookup(entries, key).and_then(Value::as_bytes);
    TermArgs {
        name: text("name"),
        slug: text("slug"),
        description: text("description"),
        parent: lookup(entries, "parent").map(Value::to_int),
        ..TermArgs::default()
    }
}

/// A term write's answer: PHP's `WP_Error` codes are answers too; a write
/// that is not ported, or the database's error, fails the call.
fn termed<T>(
    written: Result<T, TermError>,
    answer: impl FnOnce(T) -> Termed,
) -> Result<Termed, TermError> {
    let error = |code: &str, term: u64| Ok(Termed::Error(code.into(), term));
    match written {
        Ok(written) => Ok(answer(written)),
        Err(TermError::EmptyName) => error("empty_term_name", 0),
        Err(TermError::MissingParent) => error("missing_parent", 0),
        Err(TermError::InvalidName) => error("invalid_term_name", 0),
        Err(TermError::Exists(term)) => error("term_exists", term),
        Err(TermError::DuplicateSlug(_)) => error("duplicate_term_slug", 0),
        Err(TermError::InvalidTerm) => error("invalid_term", 0),
        Err(e) => Err(e),
    }
}

/// `$commentdata` as the write takes it: texts unslashed, as
/// `wp_insert_comment()` unslashes them.
fn comment_of(data: &Value) -> NewComment {
    let entries = data.as_array().unwrap_or_default();
    let text = |key| {
        let text = lookup(entries, key).and_then(Value::as_bytes);
        text.map(stripslashes).unwrap_or_default()
    };
    let string = |key| String::from_utf8_lossy(&text(key)).into_owned();
    let number = |key| lookup(entries, key).map_or(0, Value::to_int);
    let date = |key| lookup(entries, key).map(|_| string(key));
    NewComment {
        post_id: number("comment_post_ID").cast_unsigned(),
        author: text("comment_author"),
        author_email: text("comment_author_email"),
        author_url: text("comment_author_url"),
        author_ip: text("comment_author_IP"),
        date: date("comment_date"),
        date_gmt: date("comment_date_gmt"),
        content: text("comment_content"),
        karma: number("comment_karma"),
        approved: lookup(entries, "comment_approved").map(|status| match status {
            Value::Int(status) => status.to_string(),
            status => String::from_utf8_lossy(status.as_bytes().unwrap_or_default()).into_owned(),
        }),
        agent: text("comment_agent"),
        comment_type: string("comment_type"),
        parent: number("comment_parent").cast_unsigned(),
        user_id: number("user_id").cast_unsigned(),
    }
}

/// Runs `call`, a term write of the extension's own taxonomy.
async fn write_terms(write: &mut Write<'_>, call: TermCall) -> Result<Termed, TermError> {
    let ids = |ids: hyscribe_write::terms::TermIds| Termed::Ids(ids.term_id, ids.term_taxonomy_id);
    match call {
        TermCall::Insert(own, term, args) => {
            let taxonomy = registered(&own);
            termed(
                wp_insert_term(write, &taxonomy, &term, &term_args(&args)).await,
                ids,
            )
        }
        TermCall::Update(own, id, args) => {
            let taxonomy = registered(&own);
            termed(
                wp_update_term(write, &taxonomy, id, &term_args(&args)).await,
                ids,
            )
        }
        TermCall::Delete(own, id) => {
            let deleted = wp_delete_term(write, &registered(&own), id).await;
            termed(deleted, |deleted| {
                Termed::Deleted(matches!(deleted, Deletion::Deleted))
            })
        }
        TermCall::SetObject(own, object, terms, append) => {
            let terms: Vec<TermRef<'_>> = terms
                .iter()
                .map(|term| match term {
                    Value::Int(id) => TermRef::Id(id.cast_unsigned()),
                    term => TermRef::Text(term.as_bytes().unwrap_or_default()),
                })
                .collect();
            let taxonomy = registered(&own);
            let set = wp_set_object_terms(write, object, &terms, &taxonomy, append).await;
            termed(set, Termed::Set)
        }
        TermCall::Count(own, tt_ids) => {
            let counted = wp_update_post_term_count(write, &registered(&own), &tt_ids).await;
            termed(counted.map_err(TermError::Db), |()| Termed::Counted)
        }
        TermCall::SetCount(tt_id, count) => {
            let set = write.set_term_count(tt_id, count).await;
            termed(set.map_err(TermError::Db), |_| Termed::Counted)
        }
    }
}

/// `$postarr`'s `meta_input`, slashed as `update_post_meta()` takes it.
fn meta_input(postarr: &Value) -> Vec<(String, Value)> {
    let entries = postarr.as_array().unwrap_or_default();
    let meta = match lookup(entries, "meta_input") {
        Some(Value::Array(meta)) => meta.as_slice(),
        _ => &[],
    };
    let meta = meta.iter().map(|(key, value)| {
        let key = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        (key, value.clone())
    });
    meta.collect()
}

/// The post type an extension registered, as the post writes take it, or
/// why they do not take it.
pub(crate) fn write_type(own: &OwnType) -> Result<PostType, hyscribe_write::Error> {
    let post_type = PostType::registered(&own.name, &own.args)?;
    let post_type = post_type.with_taxonomies(own.taxonomies.iter().map(registered).collect());
    let names = |statuses: &mut dyn Iterator<Item = &OwnStatus>| -> Vec<String> {
        statuses.map(|status| status.name.clone()).collect()
    };
    let shown = names(&mut own.statuses.iter().filter(|status| status.public));
    let post_type = post_type.with_statuses(names(&mut own.statuses.iter()));
    Ok(post_type.with_public_statuses(shown))
}

/// The names of a post's meta its custom fields screen shows (the ones not
/// protected), each once, in the order stored.
fn shown_meta(meta: &[(Vec<u8>, Option<Vec<u8>>)]) -> Value {
    let mut seen = std::collections::BTreeSet::new();
    let names = meta.iter().map(|(name, _)| name);
    let names = names.filter(|name| !name.starts_with(b"_") && seen.insert(name.to_vec()));
    let names = names.map(|name| Value::String(name.clone()));
    Value::Array(
        (0_i64..)
            .zip(names)
            .map(|(at, name)| (Key::Int(at), name))
            .collect(),
    )
}

/// [`write_type`], its failure as the text the host's calls answer with.
fn own_type(own: &OwnType) -> Result<PostType, String> {
    write_type(own).map_err(failed)
}

/// A failure as the text the host's calls answer with: a database error or
/// the system's wording of a file's.
fn shown(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn failed(err: impl std::fmt::Debug) -> String {
    format!("{err:?}")
}

/// The name of an option as `update_option()` and `add_option()` trim it for
/// `sanitize_option()`. The settings error that adds is dropped, as a request
/// with no Settings screen does.
fn trimmed(name: &str) -> &str {
    name.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0B'])
}

fn autoload(on: Option<bool>) -> Option<Autoload> {
    on.map(|on| if on { Autoload::On } else { Autoload::Off })
}

/// An extension's database call, run in a `Write`, its answer kept by
/// the call itself: one instantiation for every kind of answer.
type Call = Box<
    dyn for<'a, 'w> FnOnce(
            &'a mut Write<'w>,
        ) -> Pin<Box<dyn Future<Output = Result<(), String>> + 'a>>
        + Send,
>;

/// The database work of a host call, answering `T` or an error.
type Work<T, E> = Box<
    dyn for<'a, 'w> FnOnce(&'a mut Write<'w>) -> Pin<Box<dyn Future<Output = Result<T, E>> + 'a>>
        + Send,
>;

type ReadWork<T, E> = Box<
    dyn for<'a, 'w> FnOnce(Read<'a, 'w>) -> Pin<Box<dyn Future<Output = Result<T, E>> + 'a>> + Send,
>;

pub(crate) fn lock<T>(slot: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    slot.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// `get_option()` and the transients answer `false` for none.
fn found(value: Value) -> Option<Value> {
    (value != Value::Bool(false)).then_some(value)
}

/// The meta table of an object kind.
fn meta(kind: ObjectKind) -> Meta {
    match kind {
        ObjectKind::Post => Meta::Post,
        ObjectKind::User => Meta::User,
        ObjectKind::Term => Meta::Term,
        ObjectKind::Comment => Meta::Comment,
    }
}

/// An optional value as PHP's meta functions default it: `''`.
/// `args` as the list PHP passes a cron function.
fn listed(args: &[Value]) -> Value {
    Value::Array((0..).map(Key::Int).zip(args.iter().cloned()).collect())
}

/// Refuses a write to the user meta `key`, or the user option of its name,
/// that would reach a session, a password or a role: the host's own check
/// beside the grant's, on the key as it is given.
fn open_meta(kind: ObjectKind, key: &str) -> Result<(), String> {
    let closed = hyscribe_ext::sql::secret_user_meta(key) || !hyscribe_ext::sql::plain_name(key);
    if kind == ObjectKind::User && closed {
        return Err(format!("{key} is user meta no extension writes"));
    }
    Ok(())
}

fn or_empty(value: Option<Value>) -> Value {
    value.unwrap_or(Value::String(Vec::new()))
}

/// A post as `query` hands it to a component.
fn record(post: hyscribe_model::Post) -> Post {
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).into_owned();
    Post {
        id: post.id,
        post_type: post.post_type,
        status: post.status,
        author: post.author,
        parent: post.parent,
        menu_order: i32::try_from(post.menu_order).unwrap_or(i32::MAX),
        name: text(post.name),
        title: text(post.title),
        content: text(post.content),
        excerpt: text(post.excerpt),
        date_gmt: post.date_gmt,
        modified_gmt: post.modified_gmt,
    }
}

/// Slack past a call's deadline before the outer wait drops a host future,
/// so a statement's watchdog (`GRACE` and `KILL QUERY`), an `ALTER TABLE`'s
/// kill, or an open transaction's rollback ends on the server first.
const OUTER_GRACE: std::time::Duration = std::time::Duration::from_millis(500);

/// The smaller of `time` and what is left before a named handler's deadline.
fn remaining(time: std::time::Duration) -> std::time::Duration {
    match hyscribe_ext::call_deadline() {
        Some(until) => time.min(until.saturating_duration_since(std::time::Instant::now())),
        None => time,
    }
}

/// A named handler keeps its wall deadline while Wasm is in the host.
/// The outer timeout waits [`OUTER_GRACE`] past the deadline so inner
/// database watchdogs and rollbacks end on the server before anything drops.
fn wait<T>(handle: &Handle, work: impl Future<Output = T>) -> Result<T, String> {
    let until = hyscribe_ext::call_deadline();
    tokio::task::block_in_place(|| handle.block_on(wait_for(until, work)))
}

/// [`wait`] for what may fail itself, that failure worded by `word`.
fn wait_read<T, E>(
    handle: &Handle,
    work: impl Future<Output = Result<T, E>>,
    word: fn(E) -> String,
) -> Result<T, String> {
    wait(handle, work).and_then(|read| read.map_err(word))
}

async fn wait_for<T>(
    until: Option<std::time::Instant>,
    work: impl Future<Output = T>,
) -> Result<T, String> {
    before(until, work)
        .await
        .ok_or_else(|| DbError::out_of_time().to_string())
}

fn expired(until: std::time::Instant) -> bool {
    tokio::time::Instant::now() >= tokio::time::Instant::from_std(until)
}

async fn before<T>(until: Option<std::time::Instant>, work: impl Future<Output = T>) -> Option<T> {
    match until {
        None => Some(work.await),
        Some(until) if expired(until) => None,
        Some(until) => {
            let cut = tokio::time::Instant::from_std(until) + OUTER_GRACE;
            tokio::time::timeout_at(cut, work).await.ok()
        }
    }
}

pub(crate) async fn during_call<T, E: From<DbError>>(
    work: impl Future<Output = Result<T, E>>,
) -> Result<T, E> {
    before(hyscribe_ext::call_deadline(), work)
        .await
        .ok_or_else(DbError::out_of_time)?
}

/// An uncommitted transaction that either commits once sent or rolls back
/// synchronously on the server when the call's deadline already passed.
pub(crate) enum Pending<'a> {
    Open(Open),
    Write(Write<'a>),
}

impl Pending<'_> {
    async fn rollback(self) {
        match self {
            Pending::Open(open) => open.rollback().await,
            Pending::Write(write) => write.rollback().await,
        }
    }

    async fn finish(self) -> Result<(), DbError> {
        match self {
            Pending::Open(open) => open.commit().await,
            Pending::Write(write) => write.commit().await,
        }
    }
}

pub(crate) trait Committable {
    fn commit(self) -> impl Future<Output = Result<(), DbError>>;
    fn rollback(self) -> impl Future<Output = ()>;
}

impl Committable for Pending<'_> {
    fn commit(self) -> impl Future<Output = Result<(), DbError>> {
        Pending::finish(self)
    }

    fn rollback(self) -> impl Future<Output = ()> {
        Pending::rollback(self)
    }
}

/// Once COMMIT is sent, only the database can say whether it took effect.
/// If the deadline passed first, the transaction rolls back on the server.
pub(crate) async fn commit(
    until: Option<std::time::Instant>,
    tx: impl Committable,
) -> Result<(), DbError> {
    if until.is_some_and(expired) {
        tx.rollback().await;
        return Err(DbError::out_of_time());
    }
    tx.commit().await
}

fn finish_commit(handle: &Handle, tx: impl Committable) -> Result<(), String> {
    let committed = commit(hyscribe_ext::call_deadline(), tx);
    tokio::task::block_in_place(|| handle.block_on(committed)).map_err(failed)
}

async fn run_alter(
    writer: &Writer,
    sql: &str,
    own: &[String],
    time: std::time::Duration,
) -> Result<Result<(), String>, DbError> {
    match hyscribe_db::delta::alter::read(sql, writer.prefix(), own) {
        Ok(alter) => writer.alter_own(&alter, time).await.map(Ok),
        Err(why) => Ok(Err(why)),
    }
}

/// `read`'s answer, or the failure of one the request no longer waits for.
async fn within<T>(
    until: std::time::Instant,
    read: impl Future<Output = Result<T, DbError>>,
) -> Result<T, DbError> {
    let read = tokio::time::timeout_at(until.into(), read);
    read.await.unwrap_or_else(|_| Err(DbError::out_of_time()))
}

/// The posts of `new WP_Query( $args )`; `None` when it is not served.
async fn posts_asked(
    read: &mut Read<'_, '_>,
    args: &Value,
    asker: &query::Asker,
    registered: query::terms::Registered<'_>,
    (until, allowance): (std::time::Instant, Allowance),
) -> Result<Option<Found>, DbError> {
    // The site's own reads are the host's time, not the query's, and end with
    // the request's.
    let options = async {
        let per_page = read.get_option("posts_per_page").await?;
        let sticky = read.get_option("sticky_posts").await?;
        let tree = read.get_option("category_children").await?;
        let week = read.get_option("start_of_week").await?.to_int();
        let zone = read.timezone().await?;
        Ok((per_page, sticky, tree, week, zone))
    };
    let (per_page, sticky, tree, week, zone) = within(until, options).await?;
    let per_page = per_page.to_php_string();
    let options = (&per_page[..], &sticky, &tree, week);
    let site = (zone, crate::now());
    let Some(mut asked) = query::wp_query(args, asker, options, site, registered) else {
        return Ok(None);
    };
    if let Some(tax) = asked.tax.take() {
        let held = asked.query.terms.iter().map(|filter| filter.terms.len());
        let mut left = query::MAX_TERMS.saturating_sub(held.sum());
        let terms = query::terms::looked_up(read, &tax, &mut left);
        match within(until, terms).await? {
            Some(tests) => asked.query.tax = tests,
            None => return Ok(None),
        }
    }
    found_posts(read, asked, allowance).await.map(Some)
}

/// `query`'s posts, `found_posts` and `max_num_pages` as `WP_Query` sets
/// them: none counted when it found no post or was told not to, every
/// post found without paging.
async fn found_posts(
    read: &mut Read<'_, '_>,
    asked: query::Asked,
    mut allowance: Allowance,
) -> Result<Found, DbError> {
    let posts = read.posts_by(&asked.query, &mut allowance).await?;
    let (total, max_pages) = match asked.per_page {
        _ if !asked.counted || posts.is_empty() => (0, 0),
        Some(per_page) => {
            let total = read.count_posts_by(&asked.query, &mut allowance).await?;
            let pages = total.div_ceil(per_page.into());
            (total, u32::try_from(pages).unwrap_or(u32::MAX))
        }
        None => (u64::try_from(posts.len()).unwrap_or(u64::MAX), 0),
    };
    let posts = posts.into_iter().map(record).collect();
    Ok(Found {
        posts,
        total,
        max_pages,
    })
}

/// `wp_mail()`'s arguments as one message: the recipients and headers of
/// lists joined as `wp_mail()` splits them from text; `None` for a
/// recipient with a comma or a header with a line break, which PHP takes
/// whole.
fn wp_mail_args(message: &Message, attachments: Vec<hyscribe_mail::Attachment>) -> Option<Mail> {
    let split = message.to.iter().any(|to| to.contains(','));
    let broken = message.headers.iter().any(|h| h.contains(['\r', '\n']));
    if split || broken {
        return None;
    }
    let headers: String = message.headers.iter().map(|h| format!("{h}\n")).collect();
    Some(Mail {
        to: message.to.join(",").into_bytes(),
        subject: message.subject.clone().into_bytes(),
        message: message.body.clone().into_bytes(),
        headers: headers.into_bytes(),
        attachments,
    })
}

/// The most files a message attaches, and their most bytes together.
const MAX_ATTACHMENTS: usize = 10;
const ATTACHED_BYTES: u64 = 10 << 20;

/// `$attachments` as `opened` finds each, none past the bounds.
fn attachments(
    paths: &[String],
    opened: impl Fn(&str) -> Option<hyscribe_ext::Opened>,
) -> Option<Vec<hyscribe_mail::Attachment>> {
    let mut left = ATTACHED_BYTES;
    let mut read = |path: &String| {
        let mut bytes = Vec::new();
        // One byte past what is left, so a file still growing shows it.
        let taken =
            opened(path).and_then(|file| (&*file.file).take(left + 1).read_to_end(&mut bytes).ok());
        left = left.checked_sub(bytes.len() as u64)?;
        Some(hyscribe_mail::Attachment {
            path: path.clone(),
            bytes: taken.map(|_| bytes.into()),
        })
    };
    if paths.len() > MAX_ATTACHMENTS {
        return None;
    }
    paths.iter().map(&mut read).collect()
}

impl Live {
    /// The file at `path`, `uploads/<folder>/...`, as [`Live::open_upload`]
    /// opens it; none in an action without a site.
    fn attached(&self, path: &str) -> Option<hyscribe_ext::Opened> {
        let path = path.strip_prefix("uploads/")?;
        match self.uploads() {
            Ok(uploads) => uploads.open_served(path),
            Err(_) => hyscribe_ext::Site::open_upload(self, path),
        }
    }

    /// On a page view's read session, which keeps what the request read; in
    /// a transaction or an action, which reads its own writes, on that.
    fn read<T: Send + 'static, E: std::fmt::Debug + 'static>(
        &self,
        work: ReadWork<T, E>,
    ) -> Result<T, String> {
        let outside = lock(&self.9).closed();
        self.read_in(outside, work)
    }

    /// [`Self::read`] of `table` alone: an open transaction that did not
    /// write it leaves the answer with what the request read, as PHP's
    /// object cache does.
    fn read_of<T: Send + 'static, E: std::fmt::Debug + 'static>(
        &self,
        table: Table,
        work: ReadWork<T, E>,
    ) -> Result<T, String> {
        let outside = lock(&self.9).leaves(Tables::NONE.with(table));
        self.read_in(outside, work)
    }

    fn read_in<T: Send + 'static, E: std::fmt::Debug + 'static>(
        &self,
        outside: bool,
        work: ReadWork<T, E>,
    ) -> Result<T, String> {
        if let Some((db, _, handle)) = self.read_session()
            && outside
        {
            return wait_read(handle, work(Read::Shadow(db)), failed);
        }
        self.ask(Box::new(move |write| work(Read::Action(write))))
    }

    /// `work`'s answer, run where this site's database calls run.
    fn ask<T: Send + 'static, E: std::fmt::Debug + 'static>(
        &self,
        work: Work<T, E>,
    ) -> Result<T, String> {
        let slot = Arc::new(std::sync::Mutex::new(None));
        let kept = slot.clone();
        let ran = self.run(Box::new(move |write| {
            Box::pin(async move {
                let answer = work(write).await.map_err(failed);
                answer.map(|answer| *lock(&kept) = Some(answer))
            })
        }));
        // Without `?`, so no instance has an error branch of its own.
        ran.and_then(|()| lock(&slot).take().ok_or(GONE.to_string()))
    }

    /// Refuses what an admin action changes before its own checks.
    fn held(&self) -> Result<(), String> {
        match self.4.unchecked.load(Ordering::Relaxed) {
            true => Err(UNCHECKED.into()),
            false => Ok(()),
        }
    }

    /// Runs `call` where this site's database calls run: in the write
    /// whose action the extension answers, if one is firing on this thread.
    fn run(&self, call: Call) -> Result<(), String> {
        let (answer, answered) = oneshot::channel();
        let job: Job = Box::new(move |write| {
            Box::pin(async move {
                let _ = answer.send(call(write).await);
            })
        });
        let job = match hyscribe_write::actions::run_in_firing_write(job) {
            Ok(()) => return answered.blocking_recv().unwrap_or(Err(GONE.into())),
            Err(job) => job,
        };
        self.held()?;
        match &self.0 {
            Through::Own(None, ..) => Err(READ_ONLY.into()),
            Through::Own(Some(writer), _, _, handle) => {
                let until = hyscribe_ext::call_deadline();
                let write = wait(handle, async {
                    let held = lock(&self.9).take();
                    match held {
                        Opened::Closed => {}
                        Opened::Lost => return Err(EXPIRED.into()),
                        Opened::Open(open, handle, slugs) => {
                            let limit = until.map(tokio::time::Instant::from_std);
                            let ran = open.run_until(limit, async |w| job(w).await).await;
                            let open = ran.ok_or(EXPIRED.to_string())?;
                            *lock(&self.9) = Opened::Open(Box::new(open), handle, slugs);
                            return answered.await.unwrap_or(Err(GONE.into())).map(|()| None);
                        }
                    }
                    let started = match until {
                        Some(until) => {
                            let left = until.saturating_duration_since(std::time::Instant::now());
                            Open::begin(writer.clone(), left).await.map(Pending::Open)
                        }
                        None => writer.begin().await.map(Pending::Write),
                    };
                    let pending = match started.map_err(failed)? {
                        Pending::Open(open) => {
                            let limit = until.map(tokio::time::Instant::from_std);
                            let ran = open.run_until(limit, async |w| job(w).await).await;
                            let open = ran.ok_or_else(|| DbError::out_of_time().to_string())?;
                            Pending::Open(open)
                        }
                        Pending::Write(mut write) => {
                            job(&mut write).await;
                            Pending::Write(write)
                        }
                    };
                    let done = answered.await.unwrap_or(Err(GONE.into()));
                    // The write's own hooks may have been cut by the page's
                    // end, so what they made is not whole.
                    if done.is_err() || self.2.page_expired() {
                        pending.rollback().await;
                        return done.and_then(|()| Err(DbError::out_of_time().to_string()));
                    }
                    Ok(Some(pending))
                })
                .and_then(|begun| begun)?;
                match write {
                    Some(pending) => finish_commit(handle, pending),
                    None => Ok(()),
                }
            }
            Through::Action(jobs, _) => {
                let sent = jobs.blocking_send(Sent::Job(job)).ok();
                let answer = sent.and_then(|()| answered.blocking_recv().ok());
                answer.unwrap_or(Err(GONE.into()))
            }
        }
    }

    /// Forgets the innermost savepoint's extension, a page view's
    /// transaction being open.
    fn left_savepoint(&self) {
        lock(&self.9).slugs().and_then(Vec::pop);
    }

    /// The read session of a page view, unless a write is firing an action
    /// on this thread, whose rows the extension reads in the write.
    fn read_session(&self) -> Option<(&Db, &Option<Arc<Accounts>>, &Handle)> {
        match &self.0 {
            Through::Own(_, reader, accounts, handle) if !hyscribe_write::actions::firing() => {
                Some((reader, accounts, handle))
            }
            _ => None,
        }
    }
}

impl Live {
    /// The count of the extensions' writes to the site the calls run on.
    fn written(&self) -> Arc<Written> {
        match &self.0 {
            Through::Own(_, db, ..) => db.written(),
            Through::Action(_, written) => Arc::clone(written),
        }
    }

    /// `wp_hash( $data, $scheme )` with a plugin's scheme: `wp_salt()` derives
    /// its salt from `SECRET_KEY`, else the `secret_key` option, drawn and
    /// stored when it is not set.
    fn wp_hash(&self, data: &[u8], scheme: &str, generate: &Draw) -> Result<Value, String> {
        use hyscribe_ext::Site as _;
        let key = match &self.8 {
            Some(key) => key.expose().as_bytes().to_vec(),
            None => {
                let stored = self.get_option("secret_key")?;
                let (key, new) = secret_key(stored, generate)?;
                if new {
                    // `update_site_option()` stores it out of the autoloaded options.
                    self.update_option("secret_key", Value::String(key.clone()), Some(false))?;
                }
                key
            }
        };
        let salt = hyscribe_auth::plugin_salt(scheme.as_bytes(), &key).ok_or(UNSERVED)?;
        let hash = hyscribe_phpser::hash_hmac_md5(data, &salt);
        Ok(Value::String(hash.into_bytes()))
    }

    /// `get_post( $id )` as `WP_Post`'s fields, or with `keys` the names of
    /// `get_post_custom_keys( $id )`, of a post of a type the extension may
    /// read that the person acting may `edit_post`, as the extension of a
    /// copy needs it. Any other post answers as none does, so the answer
    /// never shows that one is there; so does a visitor, a person without a
    /// request, and an action.
    fn post_to_copy(
        &self,
        id: &Value,
        readable: &(dyn Fn(&str) -> bool + Sync),
        keys: bool,
    ) -> Result<Value, String> {
        let (Value::Int(id), Some(site)) = (id, self.2.site()) else {
            return Err(UNSERVED.into());
        };
        let user = self.current();
        if self.6.is_some() || user == 0 || *id <= 0 {
            return Ok(Value::Null);
        }
        let id = id.cast_unsigned();
        let found = tokio::task::block_in_place(|| {
            let handle = Handle::current();
            let reads = crate::reads::Reads::new(&site, handle.clone());
            let post = reads.wait(site.db.post(id));
            let post = post.filter(|post| readable(&post.post_type));
            let ask = [Value::Int(id.cast_signed())];
            let now = crate::now();
            let may = post.is_some() && user_can((&site, handle, now), user, ("edit_post", &ask));
            let meta = match (may, keys) {
                (true, true) => reads.wait(site.db.object_meta(Meta::Post, id)),
                _ => Vec::new(),
            };
            reads.finish().map(|()| (post.filter(|_| may), meta))
        });
        let (post, meta) = found.map_err(failed)?;
        Ok(match (post, keys) {
            (None, _) => Value::Null,
            (Some(post), false) => reads::wp_post(&post),
            (Some(_), true) => shown_meta(&meta),
        })
    }

    /// `get_the_excerpt( $id )` in a REST route, of a post of a type the
    /// extension may read that the person asking may read: a published post
    /// for anyone, any other where `read_post` allows it. A protected post
    /// answers as WordPress does without its cookie. Any other post answers
    /// as none does.
    fn rest_excerpt(
        &self,
        id: &Value,
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        let (Value::Int(id), Some(site)) = (id, self.2.site()) else {
            return Err(UNSERVED.into());
        };
        if *id <= 0 {
            return Err(UNSERVED.into());
        }
        let user = self.current();
        let id = id.cast_unsigned();
        let found = tokio::task::block_in_place(|| {
            let handle = Handle::current();
            let reads = crate::reads::Reads::new(&site, handle.clone());
            let post = reads.wait(site.db.post(id));
            let post = post.filter(|post| readable(&post.post_type));
            let may = post.as_ref().is_some_and(|post| {
                let ask = [Value::Int(id.cast_signed())];
                hyscribe_render::attachment::post_status(&reads, post) == "publish"
                    || user_can((&site, handle, crate::now()), user, ("read_post", &ask))
            });
            let excerpt = post.filter(|_| may).map(|post| {
                let theme = crate::active_theme(&site, &reads);
                hyscribe_render::global::kept(|| hyscribe_render::the_excerpt(theme, &reads, &post))
            });
            reads.finish().map(|()| excerpt)
        });
        found
            .map_err(failed)?
            .map(Value::String)
            .ok_or_else(|| UNSERVED.to_string())
    }

    /// `determine_locale()`, its filters not fired: in an action, in Ajax, on
    /// hs-admin and for a request asking so the user's `locale`, else the
    /// site's. Not served before the user of hs-admin or such a request is
    /// known.
    fn determine_locale(&self) -> Result<Vec<u8>, String> {
        use hyscribe_ext::Site as _;
        let user = match (&self.6, self.2.admin() || self.2.user_locale()) {
            (Some(posting), _) => Some(posting.user),
            (None, _) if self.2.in_ajax() => Some(self.current()).filter(|user| *user != 0),
            (None, false) => None,
            (None, true) => Some(self.4.known().ok_or(UNSERVED)?),
        };
        let own = match user {
            Some(user) => self.get_meta(ObjectKind::User, user, "locale")?,
            None => Vec::new(),
        };
        let own = own.into_iter().next().filter(|locale| !locale.is_empty());
        let site = |locale: Option<Value>| locale.filter(|locale| !locale.is_empty());
        let locale = match own {
            Some(locale) => Some(locale),
            None => site(self.get_option("WPLANG")?),
        };
        Ok(locale.map_or(b"en_US".to_vec(), |locale| locale.to_php_string()))
    }

    /// `nonce` over the current user's login, none where the site is not read.
    fn nonces<T>(&self, nonce: impl FnOnce(&crate::login::LoginReads<'_>) -> T) -> Option<T> {
        let site = self.2.site()?;
        let mut reads = crate::login::LoginReads::new(&site, Handle::current(), crate::now());
        let user = hyscribe_ext::Site::current_user(self);
        reads.act_as(user, lock(&self.4.token).clone());
        Some(nonce(&reads))
    }

    /// `wp_timezone()`.
    fn timezone(&self) -> Result<Zone, String> {
        self.read(Box::new(|mut read| {
            Box::pin(async move { read.timezone().await })
        }))
    }

    /// `get_current_user_id()` of the user options: the REST route's user, an
    /// action's acting user, else the screen's or the page's logged in user.
    fn current(&self) -> u64 {
        let rest = lock(&self.4.rest).as_ref().map(|(user, _)| *user);
        let posting = || self.6.as_ref().map(|posting| posting.user);
        rest.or_else(posting)
            .unwrap_or_else(|| self.4.logged_in().0)
    }

    /// Who reads user meta through the `meta` interface, and whether they
    /// may list users where they read it: the REST route's user, an action's
    /// acting user, else the hs-admin screen's or the page's logged in user.
    fn reader(&self) -> Result<(u64, bool), String> {
        if let Some(reader) = self.4.rest_reader() {
            return Ok(reader);
        }
        let Some(posting) = &self.6 else {
            return Ok(self.4.logged_in());
        };
        let (user, constants) = (posting.user, posting.constants);
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let caps = UserCaps::load(write, user, None, constants).await;
                caps.map(|caps| (user, caps.can("list_users", &[])))
            })
        }))
    }

    /// `switch_to_locale( $locale )` with `en_US` alone installed: false for
    /// the locale in use and for any other. A switch to `en_US` is not served.
    fn switch_to_locale(&self, locale: &[u8]) -> Result<Value, String> {
        let switches = locale == b"en_US" && self.determine_locale()? != locale;
        match switches {
            true => Err(UNSERVED.into()),
            false => Ok(Value::Bool(false)),
        }
    }
}

impl hyscribe_ext::Site for Live {
    fn now(&self) -> u64 {
        u64::try_from(crate::now()).unwrap_or_default()
    }

    fn page_over(&self) -> bool {
        self.2.page_expired()
    }

    fn get_option(&self, name: &str) -> Result<Option<Value>, String> {
        if let Some(previewed) = self.2.previewed_option(name) {
            return Ok(Some(previewed));
        }
        let name = name.to_string();
        let asked: ReadWork<_, _> =
            Box::new(move |mut read| Box::pin(async move { read.get_option(&name).await }));
        self.read_of(Table::Options, asked).map(found)
    }

    fn update_option(&self, name: &str, value: Value, on: Option<bool>) -> Result<bool, String> {
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let value = sanitize_update(write, trimmed(&name), value).await?.value;
                update_option(write, &name, &value, autoload(on)).await
            })
        }))
    }

    fn add_option(&self, name: &str, value: Value, on: Option<bool>) -> Result<bool, String> {
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let sanitized = sanitize_option(write, trimmed(&name), value).await?;
                if sanitized.unchecked {
                    return Ok(false);
                }
                add_option(write, &name, &sanitized.value, autoload(on)).await
            })
        }))
    }

    fn delete_option(&self, name: &str) -> Result<bool, String> {
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { delete_option(write, &name).await })
        }))
    }

    fn get_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String> {
        if let Some((db, _, handle)) = self.read_session()
            && lock(&self.9).leaves(Tables::NONE.with(Table::Options))
        {
            let read = unexpired_transient_in(db, name, site);
            let read = wait_read(handle, read, failed)?;
            // One past its timeout is left to the writer below, which deletes it.
            if let Some(value) = read {
                return Ok(found(value));
            }
            if matches!(self.0, Through::Own(None, ..)) {
                return Ok(None);
            }
        }
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { Read::Action(write).transient(&name, site).await })
        }))
        .map(found)
    }

    fn peek_transient(&self, name: &str, site: bool) -> Result<Option<Value>, String> {
        // A page's reads go through its read session, which needs no writer.
        if let Some((reader, _, handle)) = self.read_session() {
            let peeked = peek_transient_in(reader, name, site);
            return wait_read(handle, peeked, failed).map(found);
        }
        let name = name.to_string();
        let peeked: Work<_, _> = Box::new(move |write| {
            Box::pin(async move { peek_transient(write, &name, site).await })
        });
        self.ask(peeked).map(found)
    }

    fn set_transient(
        &self,
        name: &str,
        value: Value,
        expiration: i64,
        site: bool,
    ) -> Result<bool, String> {
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                if site {
                    set_site_transient(write, &name, &value, expiration).await
                } else {
                    set_transient(write, &name, &value, expiration).await
                }
            })
        }))
    }

    fn delete_transient(&self, name: &str, site: bool) -> Result<bool, String> {
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                if site {
                    delete_site_transient(write, &name).await
                } else {
                    delete_transient(write, &name).await
                }
            })
        }))
    }

    fn fetch(
        &self,
        request: &Outgoing,
        allowed: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Incoming, String> {
        if !matches!(&*request.method, "GET" | "HEAD" | "OPTIONS") {
            self.held()?;
        }
        let Some(Outbound(Some(client), home, handle)) = &self.1 else {
            return Err(NO_FETCHES.into());
        };
        let mut args = Args::new(format!(
            "{}{home}",
            hyscribe_render::outbound::user_agent_prefix()
        ));
        args.timeout = remaining(std::time::Duration::from_secs(request.timeout.into()));
        let outgoing = hyscribe_fetch::Outgoing {
            method: &request.method,
            headers: &request.headers,
            body: &request.body,
        };
        let sent = client.send_within(
            request.url.as_bytes(),
            home.as_bytes(),
            (args, outgoing),
            allowed,
        );
        let fetched = wait_read(handle, sent, failed)?;
        Ok((fetched.status, fetched.headers, fetched.body))
    }

    fn role(&self, role: &str) -> Result<Option<Caps>, String> {
        let role = role.to_string();
        self.read(Box::new(move |read| {
            Box::pin(async move { read.role(&role).await })
        }))
    }

    fn add_role(
        &self,
        role: &str,
        display_name: &str,
        caps: &[(String, bool)],
    ) -> Result<bool, String> {
        let (role, name, caps) = (role.to_string(), display_name.to_string(), caps.to_vec());
        self.ask(Box::new(move |write| {
            Box::pin(async move { add_role(write, &role, &name, &caps).await })
        }))
    }

    fn add_role_from(
        &self,
        role: &str,
        display_name: &str,
        from: &str,
        only: Option<&[String]>,
    ) -> Result<bool, String> {
        let (role, name, from) = (role.to_string(), display_name.to_string(), from.to_string());
        let only = only.map(<[String]>::to_vec);
        self.ask(Box::new(move |write| {
            Box::pin(
                async move { add_role_from(write, &role, &name, &from, only.as_deref()).await },
            )
        }))
    }

    fn sync_role(&self, role: &str, from: &str, only: Option<&[String]>) -> Result<bool, String> {
        let (role, from) = (role.to_string(), from.to_string());
        let only = only.map(<[String]>::to_vec);
        self.ask(Box::new(move |write| {
            Box::pin(async move { sync_role(write, &role, &from, only.as_deref()).await })
        }))
    }

    fn remove_role(&self, role: &str) -> Result<bool, String> {
        let role = role.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { remove_role(write, &role).await })
        }))
    }

    fn role_cap(&self, role: &str, cap: &str, grant: Option<bool>) -> Result<bool, String> {
        let (role, cap) = (role.to_string(), cap.to_string());
        self.ask(Box::new(move |write| {
            Box::pin(async move { set_cap(write, &role, &cap, grant).await })
        }))
    }

    fn editable_roles(&self) -> Result<Vec<(String, String)>, String> {
        self.ask(Box::new(move |write| {
            Box::pin(async move { editable_roles(write).await })
        }))
    }

    fn get_meta(&self, kind: ObjectKind, id: u64, key: &str) -> Result<Vec<Value>, String> {
        let key = key.to_string();
        let asked: ReadWork<_, _> = Box::new(move |mut read| {
            Box::pin(async move { read.get_metadata(meta(kind), id, &key).await })
        });
        self.read_of(meta(kind).table(), asked)
    }

    fn add_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        unique: bool,
    ) -> Result<Option<u64>, String> {
        open_meta(kind, key)?;
        let key = key.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { add_metadata(write, meta(kind), id, &key, &value, unique).await })
        }))
    }

    fn update_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Value,
        previous: Option<Value>,
    ) -> Result<bool, String> {
        open_meta(kind, key)?;
        let (key, previous) = (key.to_string(), or_empty(previous));
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                update_metadata(write, meta(kind), id, &key, &value, &previous).await
            })
        }))
    }

    fn delete_meta(
        &self,
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Option<Value>,
    ) -> Result<bool, String> {
        open_meta(kind, key)?;
        let (key, value) = (key.to_string(), or_empty(value));
        self.ask(Box::new(move |write| {
            Box::pin(
                async move { delete_metadata(write, meta(kind), id, &key, &value, false).await },
            )
        }))
    }

    /// A user's own meta reads; any user's for one who may list users, on an
    /// hs-admin screen or in a REST route; else only a user the site shows
    /// its visitors, as the `[users]` reads answer (ADR 0022).
    /// A user `[users] served` shows is one more.
    fn shows_user_meta(&self, id: u64, grants: &Grants) -> Result<bool, String> {
        let (me, authors) = match self.shown_users()? {
            Readers::All => return Ok(true),
            Readers::Me(me) => (me, false),
            Readers::Authors(me) => (me, true),
        };
        if me != 0 && me == id || self.serves(id, grants)? {
            return Ok(true);
        }
        if !authors {
            return Ok(false);
        }
        let query = PostQuery {
            post_types: reads::LINKED.map(String::from).to_vec(),
            authors: vec![id],
            ..PostQuery::default()
        };
        self.read(Box::new(move |mut read| {
            Box::pin(async move { read.count_posts(&query).await.map(|n| n > 0) })
        }))
    }

    fn shown_users(&self) -> Result<Readers, String> {
        let (user, lists_users) = self.reader()?;
        let shown = self.4.shown;
        Ok(
            match (lists_users || shown.author_archives, shown.public_users) {
                (true, _) => Readers::All,
                (false, true) => Readers::Authors(user),
                (false, false) => Readers::Me(user),
            },
        )
    }

    fn public_post_type(&self, post_type: &str) -> bool {
        ["post", "page", "attachment"].contains(&post_type)
    }

    /// `new WP_Query( $args )`, which queries nothing for empty arguments.
    fn query(
        &self,
        args: &Value,
        statuses: &[OwnStatus],
        time: std::time::Duration,
    ) -> Result<Found, String> {
        if args.is_empty() {
            return Ok(Found::default());
        }
        let asker = query::Asker {
            admin: self.2.admin(),
            user: self.4.user(),
            private_posts: self.4.can("read_private_posts", &[]),
            private_pages: self.4.can("read_private_pages", &[]),
            statuses: statuses.to_vec(),
        };
        let args = args.clone();
        let own = self.2.site_handle().ok().map(|(site, _)| site);
        let until = self.2.waited_until();
        let allowance = Allowance {
            time,
            until: Some(until),
        };
        let asked: ReadWork<_, _> = Box::new(move |mut read| {
            Box::pin(async move {
                let registered = |name: &str| match name {
                    "category" => Some(true),
                    "post_tag" | "post_format" => Some(false),
                    name => own
                        .as_ref()
                        .and_then(|site| site.rewriter.taxonomy(name))
                        .map(|known| known.hierarchical),
                };
                posts_asked(&mut read, &args, &asker, &registered, (until, allowance)).await
            })
        });
        self.read(asked)
            .and_then(|found| found.ok_or(UNSERVED.to_string()))
    }

    /// `get_post( $id )`, as it reads a post of any type and status; the
    /// global post of an ID 0 is not served.
    fn post(&self, id: u64) -> Result<Option<Post>, String> {
        if id == 0 {
            return Err(UNSERVED.into());
        }
        let asked: ReadWork<_, _> =
            Box::new(move |mut read| Box::pin(async move { read.post(id).await }));
        self.read_of(Table::Posts, asked)
            .map(|post| post.map(record))
    }

    /// `wp_schedule_event()`, or `wp_schedule_single_event()` without a
    /// recurrence: refused for a timestamp below 1, a recurrence
    /// `wp_get_schedules()` does not know (core's and the extension's own),
    /// or when the extension has [`MAX_PENDING_EVENTS`] events waiting, where
    /// PHP answers false or keeps them all.
    fn schedule(
        &self,
        grants: &hyscribe_ext::Grants,
        at: i64,
        recurrence: Option<&str>,
        hook: &str,
        args: &[Value],
    ) -> Result<(), String> {
        if at <= 0 {
            return Err(format!("{at} is not a timestamp"));
        }
        let own = grants.recurrences();
        let schedules = cron::wp_get_schedules_with(&own);
        if let Some(recurrence) = recurrence.filter(|r| !schedules.iter().any(|(n, _)| n == r)) {
            return Err(format!("{recurrence} is not a recurrence"));
        }
        let (recurrence, hook) = (recurrence.map(str::to_string), hook.to_string());
        let (args, now) = (listed(args), crate::now());
        let hooks: std::collections::BTreeSet<String> = grants.cron_hooks().cloned().collect();
        let waiting: Work<_, _> = Box::new(move |write| {
            Box::pin(async move { cron::pending_events(write, &hooks).await })
        });
        if self.ask(waiting)? >= hyscribe_ext::MAX_PENDING_EVENTS {
            return Err("too many events of this extension wait to run".into());
        }
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                match recurrence {
                    Some(every) => {
                        let at = (at, every.as_str());
                        cron::wp_schedule_event_among(write, &schedules, at, &hook, &args)
                            .await
                            .map(drop)
                    }
                    None => cron::wp_schedule_single_event(write, (now, at), &hook, &args).await,
                }
            })
        }))
    }

    fn unschedule(&self, hook: &str, args: &[Value]) -> Result<u32, String> {
        let (hook, args) = (hook.to_string(), listed(args));
        self.ask(Box::new(move |write| {
            Box::pin(async move { cron::wp_clear_scheduled_hook(write, &hook, &args).await })
        }))
    }

    /// `wp_next_scheduled()`: none where the `cron` option does not read.
    fn next_scheduled(&self, hook: &str, args: &[Value]) -> Option<i64> {
        let (hook, args) = (hook.to_string(), listed(args));
        self.read(Box::new(move |mut read| {
            Box::pin(async move { read.next_scheduled(&hook, &args).await })
        }))
        .ok()
        .flatten()
    }

    /// `wp_mail()` through the site's transport, which answers true once the
    /// message is queued: neither the relay nor its limit keeps the visitor
    /// waiting, and a message past what a request sends or the queue holds
    /// is PHP's false. A cron event keeps its mail to send when its callbacks
    /// end, and answers it sent; the other actions' mail is not served.
    fn mail(&self, message: &Message) -> Result<bool, String> {
        self.held()?;
        let Some(mailing) = &self.5 else {
            return Err(UNSERVED.into());
        };
        let Some(files) = attachments(&message.attachments, |path| self.attached(path)) else {
            return Ok(false);
        };
        let mail = wp_mail_args(message, files).ok_or(UNSERVED.to_string())?;
        match mailing {
            Mailing::Now(mailer, handle) => {
                let mailed = &self.7.6;
                if mailed.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= OUTBOX_MESSAGES {
                    return Ok(false);
                }
                let queued = mailer.wp_mail(mail, "extension", false);
                wait(handle, queued)
            }
            Mailing::Later(outbox) => outbox.keep(mail).map(|()| true),
        }
    }

    /// The REST route's user, an action's acting user, else the hs-admin
    /// screen's or the page's logged in user, as [`Live::reader`] reads them.
    fn current_user(&self) -> u64 {
        self.current()
    }

    /// Any user's capability, as `user_can( $user, $capability )`: no user,
    /// no capability, and nothing in an action, which has no request's site.
    fn user_holds(&self, user: u64, capability: &str) -> bool {
        let site = self.2.site();
        let holds = |site: Arc<Site>| {
            user_can(
                (&site, Handle::current(), crate::now()),
                user,
                (capability, &[]),
            )
        };
        self.6.is_none() && site.is_some_and(holds)
    }

    fn hold_writes(&self, unchecked: bool) {
        self.4.hold_writes(unchecked);
    }

    /// The current user's own capabilities, never more.
    fn user_can(&self, capability: &str, args: &[Value]) -> bool {
        let _within = self.within();
        if self.4.rest_reader().is_some() {
            return self.4.can(capability, args);
        }
        // An action has no request's site: its acting user's capabilities
        // are read in its write, with what the action wrote so far.
        if let Some(posting) = &self.6 {
            let (user, constants) = (posting.user, posting.constants);
            let (capability, args) = (capability.to_string(), args.to_vec());
            let can = self.ask(Box::new(move |write| {
                Box::pin(async move {
                    let caps = UserCaps::load(write, user, None, constants).await;
                    caps.map(|caps| caps.can(&capability, &args))
                })
            }));
            return can.unwrap_or(false);
        }
        let user = self.current_user();
        let site = self.2.site();
        let on = |site: Arc<Site>| {
            user_can(
                (&site, Handle::current(), crate::now()),
                user,
                (capability, args),
            )
        };
        site.is_some_and(on)
    }

    /// `wp_create_nonce( $action )` for the current user and their session,
    /// a visitor's for `guest` where given.
    fn create_nonce(&self, action: &str, guest: Option<&str>) -> String {
        self.nonces(|reads| reads.guest_nonce(action, guest))
            .unwrap_or_default()
    }

    fn verify_nonce(&self, nonce: &str, action: &str, guest: Option<&str>) -> u8 {
        let state = self.nonces(|reads| reads.guest_nonce_state(nonce.as_bytes(), action, guest));
        state.unwrap_or_default()
    }

    /// `__()` with no translation loaded: the text as it is.
    fn translate(&self, _: &str, text: &str, _: Option<&str>) -> String {
        text.into()
    }

    /// `_n()` with no translation loaded: English's two forms.
    fn translate_plural(
        &self,
        _: &str,
        (single, plural): (&str, &str),
        number: u64,
        _: Option<&str>,
    ) -> String {
        if number == 1 { single } else { plural }.into()
    }

    fn register_asset(&self, slug: &str, asset: &Asset) -> Result<(), String> {
        self.2.register_asset(slug, asset)
    }

    fn register_remote_asset(
        &self,
        slug: &str,
        asset: &Asset,
        front: bool,
        admin: bool,
    ) -> Result<(), String> {
        self.2.register_remote_asset(slug, asset, front, admin)
    }

    fn admin_screen(&self) -> bool {
        self.2.screen()
    }

    fn admin_ajax(&self) -> bool {
        self.2.ajax()
    }

    fn admin_markup(&self, markup: &[u8]) -> Vec<u8> {
        hyscribe_render::kses::wp_kses_admin(markup)
    }

    fn enqueue(&self, kind: AssetKind, handle: &str) -> Result<(), String> {
        self.2.enqueue(kind, handle)
    }

    fn script_module(&self, slug: &str, module: &hyscribe_ext::ScriptModule) -> Result<(), String> {
        self.2.register_module(slug, module)
    }

    fn enqueue_script_module(&self, id: &str) -> Result<(), String> {
        self.2.enqueue_module(id)
    }

    fn interactivity(
        &self,
        store: hyscribe_ext::Store,
        namespace: &str,
        data: Option<Value>,
    ) -> Result<Value, String> {
        self.2.seed(store, namespace, data)
    }

    fn derive(&self, slug: &str, namespace: &str, path: &str, callback: u32) -> Result<(), String> {
        self.2.derive((slug, callback), namespace, path)
    }

    /// `wp_add_inline_script()` or `wp_add_inline_style()`; a style has no
    /// position, so `before` is a script's only.
    fn add_inline(
        &self,
        kind: AssetKind,
        handle: &str,
        data: &str,
        before: bool,
    ) -> Result<(), String> {
        self.2.add_inline(kind, handle, (data, before))
    }

    fn add_asset_data(
        &self,
        kind: AssetKind,
        handle: &str,
        data: (&str, &str),
    ) -> Result<bool, String> {
        self.2.add_data(kind, handle, data)
    }

    /// The `domain` and `path` choose the file PHP would load, and none is
    /// loaded on an English site.
    fn set_script_translations(
        &self,
        handle: &str,
        _: &str,
        _: Option<&str>,
    ) -> Result<bool, String> {
        self.2.set_script_translations(handle)
    }

    fn asset_call(&self, call: &hyscribe_ext::AssetCall) -> Result<Value, String> {
        self.2.asset_call(call)
    }

    fn enqueue_media(&self, post: Option<u64>) -> Result<(), String> {
        self.2.enqueue_media(post)
    }

    fn theme(&self, slug: &str, call: &hyscribe_ext::ThemeCall) -> Result<Value, String> {
        use hyscribe_ext::ThemeCall::{
            Customize, CustomizeType, Present, RemoveMod, SetMod, Uncustomize,
        };
        let _within = self.within();
        if let Some(answer) = self.2.pattern_call(slug, call) {
            return answer;
        }
        match call {
            Customize(kind, id, args, callbacks) => {
                self.2.customize_add(slug, (*kind, id, args, callbacks))
            }
            Uncustomize(kind, id) => Ok(Value::Bool(self.2.customize_remove(*kind, id))),
            CustomizeType(kind, name, templates) => self.2.customize_type(customize::Type {
                kind: *kind,
                name: name.clone(),
                templates: templates.clone(),
            }),
            Present(kind, id, args) => self.2.customize_change(slug, (*kind, id, args)),
            SetMod(..) | RemoveMod(_) => self.2.write_mod(call, &|stylesheet, name, mods| {
                let (theme, mods) = ((stylesheet.to_string(), name.to_string()), mods.to_vec());
                self.ask(Box::new(move |write| {
                    Box::pin(
                        async move { write_theme_mods(write, (&theme.0, &theme.1), &mods).await },
                    )
                }))
            }),
            _ => self.2.answer(call),
        }
    }

    fn context(
        &self,
        call: &hyscribe_ext::ContextCall,
        readable: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<Value, String> {
        use hyscribe_ext::ContextCall::{Conditional, Get, Hash};
        let _within = self.within();
        match call {
            Hash(data, scheme) => self.wp_hash(data, scheme, &hyscribe_auth::generate_key),
            // Hex, as raw bytes do not cross; never the salt.
            Get(name, args) if name == "hmac_sha256_salt" => {
                let data = args.first().map(Value::to_php_string).unwrap_or_default();
                let signed = self.nonces(|reads| reads.salt_hmac(&data)).flatten();
                Ok(Value::String(
                    hyscribe_phpser::bin2hex(&signed.ok_or(UNSERVED)?).into_bytes(),
                ))
            }
            Get(name, args) if name == "wp_get_current_user" => {
                let site = self.2.site().ok_or(UNSERVED)?;
                let shown = (
                    args.first() == Some(&Value::Bool(true)),
                    args.get(1) == Some(&Value::Bool(true)),
                    args.get(2) == Some(&Value::Bool(true)),
                );
                let user = hyscribe_ext::Site::current_user(self);
                Ok(tokio::task::block_in_place(|| {
                    current_user(&site, user, shown)
                }))
            }
            Get(name, args) if name == "wp_upload_dir" && self.2.site().is_none() => {
                let uploads = self.uploads()?;
                let time = args.first().cloned().unwrap_or_default();
                let dir = self.read_options(|option| urls::upload_dir_in(&uploads, option, &time));
                dir?.map_err(String::from)
            }
            // `answer_at()` has no uploads folder: that one is above.
            Get(name, args) if urls::NAMES.contains(&name.as_str()) && self.2.site().is_none() => {
                let home = match (&self.6, &self.1) {
                    (None, Some(outbound)) => outbound.1.clone(),
                    _ => self.posting()?.home,
                };
                let url = self.read_options(|option| urls::answer_at(&home, option, name, args));
                url?.map_err(String::from)
            }
            // `$_SERVER['REQUEST_URI']` is there before the page is.
            Get(name, args) if name == "REQUEST_URI" && args.is_empty() && !self.2.paged() => {
                // Read apart, as the address is no reason to keep the page
                // out of the page cache.
                let held = lock(&self.7.0).0.clone();
                let asked = held.server.iter().find(|(key, _)| key == name);
                let uri = asked.map(|(_, uri)| Value::String(uri.clone()));
                uri.ok_or(theme::NO_PAGE.to_string())
            }
            Get(name, args) if name == "wp_rand" => {
                let bound = |at: usize, default| match args.get(at) {
                    None | Some(Value::Null) => Ok(default),
                    Some(Value::Int(n)) if n.unsigned_abs() <= MAX_RAND => Ok(*n),
                    _ => Err(String::from(UNSERVED)),
                };
                let (min, max) = (bound(0, 0)?, bound(1, MAX_RAND as i64)?);
                // Its arguments are the older interface's; the draw is the
                // one `random.wp-rand` makes.
                hyscribe_ext::wp_rand_text(min, max).map(Value::Int)
            }
            Get(name, args) => match (name.as_str(), args.as_slice()) {
                ("get_post", [id]) => self.post_to_copy(id, readable, false),
                ("get_post_custom_keys", [id]) => self.post_to_copy(id, readable, true),
                // A page answers it over its own post and viewer.
                ("get_the_excerpt", [id]) if !self.2.paged() && self.4.rest_reader().is_some() => {
                    self.rest_excerpt(id, readable)
                }
                ("determine_locale", []) => self.determine_locale().map(Value::String),
                ("switch_to_locale", [Value::String(locale)]) => self.switch_to_locale(locale),
                // No switch is served, so there is none to go back from.
                ("restore_previous_locale", []) => Ok(Value::Bool(false)),
                _ => self.2.context(call, readable),
            },
            Conditional(name, args) if args.is_empty() && name == "is_user_logged_in" => {
                Ok(Value::Bool(self.current_user() != 0))
            }
            _ => self.2.context(call, readable),
        }
    }

    /// Any user for a person who may list users, under `[users] queries`;
    /// else the users `[users] served` shows them. The person is the REST
    /// route's user or the hs-admin screen's; the front end lists no users to
    /// anyone. A cron event, an activation, an upgrade and an uninstall have
    /// no such person, whoever started them, and list none.
    fn list_users(&self, list: &UserList, grants: &Grants) -> Result<Option<Value>, String> {
        let reader = self.4.rest_reader();
        let (_, lists_users) = reader.unwrap_or_else(|| self.4.logged_in());
        if self.2.site().is_none() {
            return Ok(None);
        }
        let mut list = list.clone();
        if !(lists_users && grants.user_queries) {
            list.query.only = self.served(grants)?;
            if list.query.only.is_empty() {
                return Ok(None);
            }
        }
        if let Some(meta) = &list.meta {
            list.query.meta = query::user_meta(meta).ok_or(UNSERVED)?;
        }
        self.read(Box::new(move |read| Box::pin(reads::listed(read, list))))
            .map(Some)
    }

    fn settings_fields(&self, group: &str) -> Result<Vec<u8>, String> {
        let fields = lock(&self.3.groups).get(group).cloned();
        fields.ok_or(format!("settings group {group} is not on this page"))
    }

    fn settings_notices(&self, errors: &[(String, String, String, String)]) -> Vec<u8> {
        hyscribe_admin::settings::extension_notices(errors).into_bytes()
    }

    /// Served in an action as the user acting; `wp_insert_post_data` fires on
    /// this thread between the two database steps, so its callbacks can call back.
    fn insert_post(&self, postarr: &Value, new: &NewPost) -> Result<u64, String> {
        let posting = self.posting()?;
        let mut args = PostArgs::default();
        given(postarr, &mut args);
        let meta = meta_input(postarr);
        let mut publish = false;
        let post_type = match new {
            NewPost::Own(own, terms) => {
                let terms = terms
                    .iter()
                    .map(|(own, given)| (self::registered(own), given.clone()));
                args.registered_terms = terms.collect();
                Some(own_type(own)?)
            }
            NewPost::Page => None,
            NewPost::Other(other) => {
                publish = other.publish;
                args.post_type.clone_from(&other.post_type);
                assigned(other, &mut args);
                other.registered.as_ref().map(own_type).transpose()?
            }
        };
        let core = matches!(new, NewPost::Other(_)) && post_type.is_none();
        let (ctx, mut prepared) = self.ask(Box::new(move |write| {
            Box::pin(async move {
                let ctx = posting.context(write, publish).await?;
                let prepared = match &post_type {
                    Some(post_type) => wp_insert_post_data(write, &ctx, args, post_type).await?,
                    None if core => wp_insert_core_post_data(write, &ctx, args).await?,
                    None => wp_insert_page_data(write, &ctx, args).await?,
                };
                Ok::<_, hyscribe_write::Error>((ctx, prepared))
            })
        }))?;
        let given: [&dyn std::any::Any; 3] = [postarr, postarr, &false];
        let data = hooks::apply_filters("wp_insert_post_data", prepared.data(), &given);
        prepared.filtered(&data);
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let inserted = wp_insert_registered_post(write, &ctx, prepared, &meta).await;
                inserted.map(|(id, _)| id)
            })
        }))
    }

    /// Served where `insert_post` is; the save's actions are the write's own.
    fn update_post(&self, postarr: &Value, post: &SavedPost) -> Result<u64, String> {
        let posting = self.posting()?;
        let post_type = post.registered.as_ref().map(own_type).transpose()?;
        let saved = post.clone();
        let id = lookup(postarr.as_array().unwrap_or_default(), "ID").map_or(0, Value::to_int);
        let (meta, changes) = (meta_input(postarr), postarr.clone());
        let (ctx, mut prepared) = self.ask(Box::new(move |write| {
            Box::pin(async move {
                let ctx = posting.context(write, saved.publish).await?;
                let change = |args: &mut PostArgs| {
                    given(&changes, args);
                    assigned(&saved, args);
                };
                let id = id.cast_unsigned();
                let prepared = match &post_type {
                    Some(own) => wp_update_post_data(write, &ctx, id, &change, own).await?,
                    None => {
                        let post = (id, saved.post_type.as_str());
                        wp_update_core_post_data(write, &ctx, post, &change).await?
                    }
                };
                Ok::<_, hyscribe_write::Error>((ctx, prepared))
            })
        }))?;
        let given: [&dyn std::any::Any; 3] = [postarr, postarr, &true];
        let data = hooks::apply_filters("wp_insert_post_data", prepared.data(), &given);
        prepared.filtered(&data);
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let stored = wp_insert_registered_post(write, &ctx, prepared, &meta).await;
                stored.map(|(id, _)| id)
            })
        }))
    }

    fn remove_post(
        &self,
        id: u64,
        (name, registered): (&str, Option<&OwnType>),
        removal: Removal,
    ) -> Result<bool, String> {
        let posting = self.posting()?;
        let post_type = registered.map(own_type).transpose()?;
        let name = name.to_string();
        let removal = match removal {
            Removal::Trash => Removed::Trash,
            Removal::Untrash => Removed::Untrash,
            Removal::Delete(force) => Removed::Delete(force),
        };
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let ctx = posting.context(write, false).await?;
                match &post_type {
                    Some(own) => wp_remove_registered_post(write, &ctx, id, removal, own).await,
                    None => wp_remove_core_post(write, &ctx, (id, &name), removal).await,
                }
            })
        }))
    }

    fn untrash_page(&self, id: u64) -> Result<bool, String> {
        let posting = self.posting()?;
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let ctx = posting.context(write, false).await?;
                wp_untrash_page(write, &ctx, id).await
            })
        }))
    }

    fn user_option(&self, name: &str) -> Result<Option<Value>, String> {
        let (user, name) = (self.current(), name.to_string());
        self.read(Box::new(move |mut read| {
            Box::pin(async move { read.get_user_option(user, &name).await })
        }))
        .map(found)
    }

    fn update_user_option(&self, name: &str, value: Value, global: bool) -> Result<bool, String> {
        open_meta(ObjectKind::User, name)?;
        let (user, name) = (self.current(), name.to_string());
        self.ask(Box::new(move |write| {
            Box::pin(async move { update_user_option(write, user, (&name, &value), global).await })
        }))
    }

    fn edits_user(&self, id: u64) -> Option<bool> {
        if self.6.as_ref().is_some_and(|posting| posting.user == 0) {
            return None;
        }
        let may = |id| self.user_can("edit_user", &[Value::Int(id)]);
        Some(self.current() != 0 && i64::try_from(id).is_ok_and(may))
    }

    fn update_user(
        &self,
        id: u64,
        fields: &[(String, String)],
    ) -> Result<Result<u64, String>, String> {
        self.writes_user()?;
        let data = user_data(id, fields)?;
        self.ask(Box::new(move |write| {
            Box::pin(async move { refused(wp_update_user(write, &data).await.map(|done| done.id)) })
        }))
    }

    /// The login and WordPress sessions change together. HyScribe's own
    /// sessions are files (ADR 0011). If removal fails, undo the change
    /// even inside an action or a transaction the extension may commit.
    fn update_login(&self, id: u64, login: &str) -> Result<Result<u64, String>, NotDone> {
        if id == self.current() && self.switched() {
            return Err(NotDone::Denied(accounts::SWITCHED.into()));
        }
        self.writes_user().map_err(NotDone::Failed)?;
        let sessions = self.10.clone().ok_or(NotDone::Failed(NO_SESSIONS.into()))?;
        let login = login.as_bytes().to_vec();
        self.ask(Box::new(move |write| {
            Box::pin(async move { rename_login(write, &sessions, id, &login).await })
        }))
        .flatten()
        .map_err(NotDone::Failed)
    }

    fn insert_user(
        &self,
        role: &str,
        fields: &[(String, String)],
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.create(role, fields, grants)
    }

    fn update_own(
        &self,
        fields: &[(String, String)],
        password: Option<&str>,
        grants: &Arc<Grants>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.change_own(fields, password, grants)
    }

    fn vouched(&self) -> bool {
        self.4.vouched.load(std::sync::atomic::Ordering::Relaxed) == self.current()
    }

    fn update_customer(
        &self,
        id: u64,
        fields: &[(String, String)],
        roles: &BTreeSet<String>,
    ) -> Result<Result<u64, String>, NotDone> {
        self.change_customer(id, fields, roles)
    }

    fn delete_customer(
        &self,
        id: u64,
        reassign: Option<u64>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, NotDone> {
        self.remove_customer(id, reassign, roles)
    }

    fn sign_on(&self, login: &str, password: &str, remember: bool) -> Result<SignedOn, NotDone> {
        self.sign_in(login, password, remember)
    }

    fn start_session(&self, id: u64, remember: bool) -> Result<(), NotDone> {
        self.begin_session(id, remember)
    }

    fn log_out(&self) -> Result<bool, NotDone> {
        self.end_session()
    }

    fn current_time(&self, kind: &str, gmt: bool) -> Result<Value, String> {
        let zone = if gmt { Zone::Utc } else { self.timezone()? };
        let now = crate::now();
        Ok(match kind {
            "timestamp" | "U" => Value::Int(now + dates::offset(now, zone)),
            "mysql" => Value::String(format_unix("Y-m-d H:i:s", now, zone).into_bytes()),
            format => Value::String(format_unix(format, now, zone).into_bytes()),
        })
    }

    /// In English for every locale, as PHP answers where no language files are
    /// installed; the `wp_date` and `date_i18n` filters are not fired.
    fn date(&self, call: &DateCall) -> Result<Value, String> {
        dates::answer(call, self.timezone()?, crate::now())
    }

    fn answers(&self) -> bool {
        self.6.is_none()
    }

    /// The kind of request a post write is served in, none in an action. A
    /// visitor sees no screen: a request for one is a page view until its
    /// user is known.
    fn serving(&self) -> Option<&'static str> {
        if self.6.is_some() {
            return None;
        }
        Some(if self.4.rest_reader().is_some() {
            "rest"
        } else if self.2.screen() && self.current() != 0 {
            "admin"
        } else {
            "page"
        })
    }

    fn settled(&self) -> bool {
        lock(&self.9).closed() && !hyscribe_write::actions::firing()
    }

    fn superglobals(&self) -> Arc<Superglobals> {
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        self.superglobals_alike()
    }

    fn superglobals_alike(&self) -> Arc<Superglobals> {
        lock(&self.7.0).0.clone()
    }

    fn uploaded(&self, tmp_name: &str) -> Option<Vec<u8>> {
        let held = lock(&self.7.0);
        let found = held.1.iter().find(|(name, _)| name == tmp_name);
        found.map(|(_, bytes)| bytes.to_vec())
    }

    fn database(&self) -> Result<(String, String), String> {
        self.read(Box::new(|read| {
            Box::pin(async move { Ok::<_, DbError>(read.database()) })
        }))
    }

    fn delta(&self, queries: &str, own: &BTreeSet<String>) -> Result<Vec<String>, Unmade> {
        self.written().change();
        let queries = queries.to_string();
        let own: Vec<String> = own.iter().cloned().collect();
        let delta = self.ask(Box::new(move |write| {
            Box::pin(async move {
                match hyscribe_db::delta::read(&queries, write.prefix(), &own) {
                    Ok(creates) => write.writer().delta(&creates).await.map(Ok),
                    Err(why) => Ok(Err(why)),
                }
            })
        }));
        let read = delta.map_err(Unmade::Failed);
        read.and_then(|read| read.map(|delta| delta.done).map_err(Unmade::Invalid))
    }

    fn drop_table(&self, name: &str) -> Result<(), String> {
        self.written().change();
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().drop_own(&name).await })
        }))
    }

    /// Outside an action, not in a write begun for the call: its end would
    /// drop the `ALTER TABLE` before it is killed on the server.
    fn alter_table(
        &self,
        sql: &str,
        own: &BTreeSet<String>,
        time: std::time::Duration,
    ) -> Result<(), Unmade> {
        self.written().change();
        let time = remaining(time);
        let sql = sql.to_string();
        let own: Vec<String> = own.iter().cloned().collect();
        let altered = match &self.0 {
            Through::Own(Some(writer), _, _, handle) if !hyscribe_write::actions::firing() => {
                let run = || wait(handle, run_alter(writer, &sql, &own, time));
                let ran = self.held().and_then(|()| run());
                ran.and_then(|ran| ran.map_err(failed))
            }
            _ => self.ask(Box::new(move |write| {
                Box::pin(async move { run_alter(write.writer(), &sql, &own, time).await })
            })),
        };
        let read = altered.map_err(Unmade::Failed);
        read.and_then(|read| read.map_err(Unmade::Invalid))
    }

    fn truncate_table(&self, name: &str) -> Result<(), String> {
        self.written().change();
        let name = name.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().truncate_own(&name).await })
        }))
    }

    /// Served where the post writes are, as the user acting: a moderator's
    /// comment is approved, a new comment is checked as PHP checks the
    /// current user's.
    fn insert_comment(&self, data: &Value, new: bool) -> Result<Result<u64, String>, String> {
        let posting = self.posting()?;
        let comment = comment_of(data);
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let context = hyscribe_write::comments::Context {
                    now: crate::now(),
                    home: posting.home.as_bytes(),
                    empty_trash_days: posting.constants.empty_trash_days,
                };
                if !new {
                    return insert_comment(write, context, &comment).await.map(Ok);
                }
                let caps = UserCaps::load(write, posting.user, None, posting.constants).await?;
                let commenter = Commenter {
                    moderate_comments: caps.can("moderate_comments", &[]),
                    manage_options: caps.can("manage_options", &[]),
                    unfiltered_html: caps.can("unfiltered_html", &[]),
                };
                let saved = new_comment(write, context, comment, commenter).await?;
                Ok(saved.map_err(|refused| refused.code().into()))
            })
        }))
    }

    /// `wp_set_comment_status()` as the signed in user, who must be able to
    /// edit the comment, never the visitor or the cron.
    fn set_comment_status(&self, id: u64, status: &str) -> Result<bool, Unkept> {
        let changed = self.change_comment(id, CommentChange::Status(status.to_string()))?;
        changed.ok_or_else(|| Unkept::Denied("there is no such comment".into()))
    }

    fn delete_comment(
        &self,
        id: u64,
        force: bool,
        kinds: &BTreeSet<String>,
    ) -> Result<bool, Unkept> {
        let deleted = self.change_comment(id, CommentChange::Delete(force, kinds.clone()))?;
        Ok(deleted.unwrap_or(false))
    }

    fn mark_comment(
        &self,
        id: u64,
        mark: Mark,
        (kinds, deletes): (&BTreeSet<String>, &BTreeSet<String>),
    ) -> Result<bool, Unkept> {
        let change = CommentChange::Mark(mark, kinds.clone(), deletes.clone());
        Ok(self.change_comment(id, change)?.unwrap_or(false))
    }

    /// Served where the post writes are.
    fn write_terms(&self, call: &TermCall) -> Result<Termed, String> {
        self.posting()?;
        let call = call.clone();
        self.ask(Box::new(move |write| {
            Box::pin(async move { write_terms(write, call).await })
        }))
    }

    fn statement(
        &self,
        slug: &str,
        statement: &CheckedStatement,
        mut bounds: Bounds,
    ) -> Result<Rows, Unanswered> {
        // Counted when the call ends, whichever way it does.
        let counted = statement.kind() != Kind::Select || statement.locking();
        let _counted = counted.then(|| Counted(self.written(), slug.to_string()));
        if counted {
            self.held().map_err(Unanswered::Failed)?;
        }
        bounds.time = remaining(bounds.time);
        if let Some((reader, accounts, handle)) = self.read_session() {
            // A row scoped table's rows are the checker's alone to hold.
            let accounts = accounts.as_ref().filter(|_| !statement.scoped());
            let own = accounts.map(|accounts| accounts.db(slug));
            let (closed, holds) = {
                let opened = lock(&self.9);
                (opened.closed(), opened.holds(slug))
            };
            let on = match (own, statement.kind()) {
                (Some(None), _) => return Err(Unanswered::Failed(NO_ACCOUNT.into())),
                (Some(_), _) if !holds => return Err(Unanswered::Failed(ELSEWHERE.into())),
                _ if !closed => None,
                // DDL, which the main account runs.
                (Some(Some(_)), Kind::Truncate) => None,
                (Some(Some(own)), _) => Some(own),
                // The read session is read only, and locks nothing.
                (None, Kind::Select) if !statement.locking() => Some(reader.clone()),
                (None, _) => None,
            };
            if let Some(db) = on {
                let ran = db.extension(slug, statement, bounds);
                let ran = wait(handle, ran).map_err(Unanswered::Failed);
                return ran.and_then(|answer| answer);
            }
        }
        let (slug, statement) = (slug.to_string(), statement.clone());
        let ran = self.ask(Box::new(move |write| {
            Box::pin(
                async move { Ok::<_, DbError>(write.extension(&slug, &statement, bounds).await) },
            )
        }));
        ran.map_err(Unanswered::Failed).and_then(|answer| answer)
    }

    fn writes(&self, slug: &str) -> u64 {
        let outside = match &self.0 {
            Through::Own(_, db, ..) => db.outside_writes(),
            Through::Action(..) => self
                .ask(Box::new(|write| {
                    Box::pin(async move { Ok::<_, DbError>(write.outside_writes()) })
                }))
                .unwrap_or_default(),
        };
        self.written().of(slug) + outside
    }

    /// A transaction on a connection of the writer's in a page view, none
    /// being open; else a savepoint in the one that is, the action's or
    /// another extension's.
    fn begin(&self, slug: &str) -> Result<Begun, String> {
        let closed = lock(&self.9).closed();
        match &self.0 {
            Through::Own(writer, _, accounts, handle)
                if closed && !hyscribe_write::actions::firing() =>
            {
                let accounts = accounts.as_ref();
                if accounts.is_some_and(|accounts| accounts.db(slug).is_none()) {
                    return Err(NO_ACCOUNT.into());
                }
                let writer = writer.clone().ok_or(READ_ONLY)?;
                let open = Open::begin(writer, TRANSACTION);
                wait_read(handle, open, failed).map(|open| {
                    let until = open.until();
                    let slugs = vec![slug.to_string()];
                    *lock(&self.9) = Opened::Open(Box::new(open), handle.clone(), slugs);
                    handle.spawn(expire(self.9.clone(), until));
                    Begun::Transaction
                })
            }
            _ => {
                let savepoint: Work<_, _> =
                    Box::new(|write| Box::pin(async move { write.savepoint().await }));
                self.ask(savepoint)?;
                if let Some(slugs) = lock(&self.9).slugs() {
                    slugs.push(slug.to_string());
                }
                Ok(Begun::Savepoint)
            }
        }
    }

    fn commit(&self, begun: Begun) -> Result<(), String> {
        if begun == Begun::Savepoint {
            let released = self.ask(Box::new(|write| {
                Box::pin(async move { write.release().await })
            }));
            self.left_savepoint();
            return released;
        }
        let held = std::mem::take(&mut *lock(&self.9));
        match held {
            Opened::Open(open, handle, _) => finish_commit(&handle, Pending::Open(*open)),
            _ => Err(EXPIRED.into()),
        }
    }

    /// A savepoint that is not rolled back fails its action, which keeps
    /// nothing then.
    fn rollback(&self, begun: Begun) {
        if begun == Begun::Savepoint {
            let undone: Work<_, _> =
                Box::new(|write| Box::pin(async move { write.rollback_to().await }));
            let _ = self.ask(undone);
            self.left_savepoint();
            return;
        }
        let held = std::mem::take(&mut *lock(&self.9));
        if let Opened::Open(open, handle, _) = held {
            tokio::task::block_in_place(|| handle.block_on(open.rollback()));
        }
    }

    fn core_index(&self, index: &CoreIndex, add: bool) -> Result<bool, String> {
        let index = index.clone();
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().core_index(&index, add).await })
        }))
    }

    /// On the read session in a page view; in an action on the writer, as
    /// the table its `dbDelta()` made is there for it.
    fn columns(&self, table: &str) -> Result<Vec<hyscribe_ext::Column>, String> {
        let table = table.to_string();
        if let Some((reader, _, handle)) = self.read_session() {
            let listed = reader.columns(&table);
            return wait_read(handle, listed, shown);
        }
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().columns(&table).await })
        }))
    }

    /// On the read session in a page view, on the writer in an action, as
    /// [`Self::columns`].
    fn has_table(&self, table: &str) -> Result<bool, String> {
        let table = table.to_string();
        if let Some((reader, _, handle)) = self.read_session() {
            let found = reader.has_table(&table);
            return wait_read(handle, found, shown);
        }
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().has_table(&table).await })
        }))
    }

    fn indexes(&self, table: &str) -> Result<Vec<hyscribe_ext::Index>, String> {
        let table = table.to_string();
        if let Some((reader, _, handle)) = self.read_session() {
            let listed = reader.indexes(&table);
            return wait_read(handle, listed, shown);
        }
        self.ask(Box::new(move |write| {
            Box::pin(async move { write.writer().indexes(&table).await })
        }))
    }

    fn the_content(&self, id: u64) -> Result<Option<Vec<u8>>, hyscribe_ext::Unread> {
        self.2.the_content(id)
    }

    fn main_query_var(
        &self,
        name: &str,
        value: &Value,
        vars: &std::collections::BTreeMap<String, Value>,
    ) -> Result<(), String> {
        // Only the list screens of the extensions' own types run it in hs-admin.
        if name == "s" && self.2.admin() {
            return main_query::unsearched(value);
        }
        main_query::served(name, value, vars, &self.2.posts_per_page())
    }

    fn url_to_postid(&self, url: &str) -> Result<u64, String> {
        self.2.url_to_postid(url)
    }

    fn attachment(
        &self,
        call: &hyscribe_ext::AttachmentCall,
    ) -> Result<Value, hyscribe_ext::Unread> {
        self.2.attachment(call)
    }

    fn open_upload(&self, path: &str) -> Option<hyscribe_ext::Opened> {
        self.2.site()?.uploads.as_ref()?.open_served(path)
    }

    /// Served where `insert_post` is, with an uploads folder.
    fn place_upload(&self, target: &str, bytes: &[u8]) -> Result<bool, String> {
        self.uploads()?.copy_new(target, bytes).map_err(failed)
    }

    fn insert_attachment(&self, attachment: &Value, file: &str) -> Result<u64, String> {
        let posting = self.6.clone().ok_or(UNSERVED.to_string())?;
        self.uploads()?;
        let mut args = PostArgs::default();
        given(attachment, &mut args);
        self.insert_file(posting, args, file)
    }

    /// Of an attachment whose `_wp_attached_file` is `file`, the metadata
    /// saved in the action, its sizes written as the uploads write them.
    fn attachment_metadata(&self, id: u64, file: &str) -> Result<Value, String> {
        let uploads = self.uploads()?;
        let attached: Work<_, DbError> = Box::new(move |write| {
            Box::pin(async move { write.meta_value(Meta::Post, id, "_wp_attached_file").await })
        });
        if self.ask(attached)?.as_deref() != Some(file.as_bytes()) {
            return Err(format!("{id} is not an attachment of {file}"));
        }
        let handled = uploads.read_upload(file).map_err(failed)?;
        let added = self.2.image_sizes();
        let sized = self.read_options(|option| crate::uploads::sized(option, &added))?;
        let generated = uploads.generate_with(sized, &handled, id).map_err(failed)?;
        let meta = generated.meta.clone();
        self.ask(Box::new(move |write| {
            Box::pin(async move { save(write, id, &generated).await })
        }))?;
        Ok(meta)
    }

    fn protect_folder(&self, folder: &str, htaccess: &str) -> Result<(), String> {
        self.uploads()?
            .protect(folder, htaccess.as_bytes())
            .map_err(failed)
    }

    fn edit_image(&self, edit: &hyscribe_ext::ImageEdit) -> Result<Value, hyscribe_ext::Unedited> {
        self.edited_image(edit)
    }

    /// Served in any request with an uploads folder, as the extension's
    /// own: an upload of `$_FILES` that arrived is kept from the request's
    /// held files.
    fn keep(&self, call: &KeptCall) -> Result<Kept, String> {
        if !matches!(call, KeptCall::List(..) | KeptCall::Read(..)) {
            self.held()?;
        }
        let uploads = self.11.clone().ok_or("the site has no uploads folder")?;
        let none = Kept::default;
        match call {
            KeptCall::List(folder, sub) => uploads
                .kept_list(folder, sub.as_deref())
                .map_err(shown)
                .map(|entries| Kept { entries, ..none() }),
            KeptCall::Read(folder, name, offset, limit) => uploads
                .kept_read((folder, name), (*offset, *limit))
                .map_err(shown)
                .map(|bytes| Kept { bytes, ..none() }),
            KeptCall::Append(folder, name, bytes, restart) => uploads
                .kept_append((folder, name), bytes, *restart)
                .map_err(shown)
                .map(|size| Kept { size, ..none() }),
            KeptCall::Take(folder, name, tmp_name) => {
                let arrived = self.uploaded(tmp_name).ok_or("no such file arrived")?;
                let size = uploads.kept_new((folder, name), &arrived).map_err(shown)?;
                self.7.moved(tmp_name);
                Ok(Kept { size, ..none() })
            }
            KeptCall::Remove(folder, name) => uploads
                .kept_remove((folder, name))
                .map_err(shown)
                .map(|removed| Kept { removed, ..none() }),
        }
    }
    /// `wp_handle_upload()` of a file of the request, under the media
    /// library's checks, for a user the manifest keeps files of.
    fn handle_upload(
        &self,
        ask: &UploadAsk,
        folder: &str,
    ) -> Result<Result<hyscribe_ext::Stored, String>, Unkept> {
        let kept = match self.keeping(ask)? {
            Ok(kept) => kept,
            Err(error) => return Ok(Err(error)),
        };
        let time = crate::uploads::attach::upload_time(&kept.site, None, crate::now());
        let folder = Some(folder).filter(|folder| !folder.is_empty());
        let handled =
            kept.uploads
                .handle_in(&kept.site, kept.sent, (&time, kept.who), (false, folder));
        if handled.is_ok() {
            self.7.moved(&ask.tmp_name);
        }
        handled.map_or_else(refusal, |handled| Ok(Ok(stored(handled))))
    }

    fn handled_contents(&self, offset: u64, limit: usize) -> Option<Vec<u8>> {
        crate::uploads::handled::contents(offset, limit)
    }

    /// A public file of an extension's own folders, written as the host
    /// writes uploads and never past the bounds of its files and bytes.
    fn put_public(
        &self,
        (folder, name): (&str, &str),
        bytes: &[u8],
        folders: &[String],
    ) -> Result<bool, Unkept> {
        let uploads = self.uploads_of()?;
        // What a request wrote is not a page to keep.
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        match uploads.put_public((folder, name), bytes, folders) {
            Ok(crate::uploads::Put::Written) => Ok(true),
            Ok(crate::uploads::Put::Same) => Ok(false),
            Ok(crate::uploads::Put::Full(why)) => Err(Unkept::Denied(why.into())),
            Err(why) => Err(Unkept::Failed(failed(why))),
        }
    }

    fn delete_public(&self, folder: &str, name: &str) -> Result<bool, Unkept> {
        let uploads = self.uploads_of()?;
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        uploads
            .delete_public((folder, name))
            .map_err(|why| Unkept::Failed(failed(why)))
    }

    /// `wp_handle_sideload()` of bytes an extension holds, as `handle_upload`
    /// keeps a file of the request: the bytes' size against the upload limit,
    /// the request's bounds, the prefilter of a sideload, the real type, a
    /// sanitized and numbered name. Whoever is acting, it is held to what a
    /// user without `unfiltered_html` and `unfiltered_upload` may send: the
    /// bytes are the extension's, not theirs.
    fn sideload(
        &self,
        folder: &str,
        name: &str,
        bytes: Vec<u8>,
    ) -> Result<Result<hyscribe_ext::Stored, String>, Unkept> {
        let (site, _, uploads, _writer) = self.uploading()?;
        let who = crate::uploads::Who {
            unfiltered_html: false,
            unfiltered_upload: false,
        };
        self.counted(&site, bytes.len() as u64)?;
        let sent = crate::uploads::Sent::new(
            name.as_bytes().to_vec(),
            Vec::new(),
            Bytes::from(bytes),
            site.upload_max(),
        );
        let time = crate::uploads::attach::upload_time(&site, None, crate::now());
        let handled = uploads.handle_in(&site, sent, (&time, who), (true, Some(folder)));
        handled.map_or_else(refusal, |handled| Ok(Ok(stored(handled))))
    }

    /// `media_handle_upload()` of a file of the request: the same checks and
    /// its attachment, its sizes and metadata, as the media library makes it.
    fn media_handle_upload(
        &self,
        ask: &UploadAsk,
        post: u64,
    ) -> Result<Result<u64, String>, Unkept> {
        if !lock(&self.9).closed() || hyscribe_write::actions::firing() {
            return Err(Unkept::Failed(IN_TRANSACTION.into()));
        }
        let kept = match self.keeping(ask)? {
            Ok(kept) => kept,
            Err(error) => return Ok(Err(error)),
        };
        let user = self.current();
        let parent = if post == 0 {
            None
        } else {
            let read = kept.site.db.post(post);
            let found = wait_read(&kept.handle, read, failed).map_err(Unkept::Failed)?;
            let edit = [Value::Int(i64::try_from(post).unwrap_or_default())];
            let site = (&*kept.site, kept.handle.clone(), crate::now());
            if !user_can(site, user, ("edit_post", &edit)) {
                let why = format!("post {post} is not one the user may edit");
                return Err(Unkept::Denied(why));
            }
            found
        };
        let time = crate::uploads::attach::upload_time(&kept.site, parent, crate::now());
        let prepared =
            kept.uploads
                .media_handle_upload(&kept.site, kept.sent, post, (&time, kept.who));
        let prepared = match prepared {
            Ok(prepared) => prepared,
            Err(refused) => return refusal(refused),
        };
        self.7.moved(&ask.tmp_name);
        let ctx = Context {
            user,
            can_publish: false,
            home: kept.site.home.as_bytes().to_vec(),
            upload_host: hyscribe_render::link::host(kept.site.raw_option("siteurl")),
            unfiltered_html: kept.who.unfiltered_html,
            is_admin: self.2.admin(),
            constants: kept.site.constants,
            now: crate::now(),
        };
        let actions = crate::uploads::attach::Actions::Pool(&kept.writer);
        let made = kept
            .uploads
            .complete_kept(&kept.site, actions, &ctx, &prepared);
        kept_answer(tokio::task::block_in_place(|| kept.handle.block_on(made)))
    }
}

/// The site, its database's runtime, the uploads folder and the writer of
/// a request or action that keeps files.
type Uploading = (Arc<Site>, Handle, Arc<crate::Uploads>, Arc<Writer>);

/// A file of the request to keep, once its user, the request's bounds and
/// the file are checked, with what the keeping reads.
struct Keeping {
    site: Arc<Site>,
    writer: Arc<Writer>,
    handle: Handle,
    uploads: Arc<crate::Uploads>,
    sent: crate::uploads::Sent,
    who: crate::uploads::Who,
}

/// What a kept upload's attachment answers: its ID whatever its metadata
/// did, as PHP does, and PHP's refusal otherwise.
fn kept_answer(
    made: Result<(u64, Option<crate::uploads::Refused>), crate::uploads::Refused>,
) -> Result<Result<u64, String>, Unkept> {
    match made {
        Ok(made) => Ok(Ok(crate::uploads::attach::kept(made))),
        Err(refused) => refusal(refused),
    }
}

/// A file the uploads took, as the extension is told of it.
fn stored(handled: crate::uploads::Handled) -> hyscribe_ext::Stored {
    hyscribe_ext::Stored {
        file: handled.file,
        url: String::from_utf8_lossy(&handled.url).into_owned(),
        mime: handled.mime,
    }
}

/// What a refused upload answers: PHP's own message as its error, what is
/// not ported or failed as a failure.
fn refusal<T>(refused: crate::uploads::Refused) -> Result<Result<T, String>, Unkept> {
    use crate::uploads::Refused;
    match refused {
        Refused::Message(message) => Ok(Err(message)),
        Refused::Error(_, message, _) => Ok(Err(message.to_string())),
        Refused::Unported => Err(Unkept::Failed(UNSERVED.into())),
        Refused::Failed(why) | Refused::Invalid(why) => Err(Unkept::Failed(why)),
    }
}

impl Live {
    /// Counts a user write of a request, which stays out of the page cache
    /// and may make [`MAX_USER_WRITES`] at most; an action's are not counted.
    fn writes_user(&self) -> Result<(), String> {
        if self.6.is_some() {
            return Ok(());
        }
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        let written = self.7.3.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match written < MAX_USER_WRITES {
            true => Ok(()),
            false => Err(format!(
                "a request makes at most {MAX_USER_WRITES} user writes"
            )),
        }
    }

    /// The file of the request that arrived as `ask.tmp_name`, kept only for
    /// a user the manifest keeps files of, within the bounds of a request:
    /// PHP's error for a name no upload of the request has.
    fn keeping(&self, ask: &UploadAsk) -> Result<Result<Keeping, String>, Unkept> {
        let (site, handle, uploads, writer) = self.uploading()?;
        let user = self.current();
        let can = |cap: &str| user_can((&*site, handle.clone(), crate::now()), user, (cap, &[]));
        let who = crate::uploads::Who {
            unfiltered_html: can("unfiltered_html"),
            unfiltered_upload: can("unfiltered_upload"),
        };
        if !(ask.who.visitors || ask.who.users && can("upload_files")) {
            let why = "the user may not upload files: [uploads] handle names users, who may, not visitors";
            return Err(Unkept::Denied(why.into()));
        }
        let held = lock(&self.7.0);
        let found = held.1.iter().find(|(name, _)| *name == ask.tmp_name);
        let entry = found.and_then(|(_, bytes)| {
            let sent = sent_entry(&held.0.files, &ask.tmp_name);
            sent.map(|(name, kind)| (bytes.clone(), name, kind))
        });
        drop(held);
        let Some((bytes, name, kind)) = entry else {
            return Ok(Err(NOT_UPLOADED.into()));
        };
        self.counted(&site, bytes.len() as u64)?;
        let sent = crate::uploads::Sent::new(name, kind, bytes, site.upload_max());
        Ok(Ok(Keeping {
            site,
            writer,
            handle,
            uploads,
            sent,
            who,
        }))
    }

    /// The site, its database's runtime, the uploads folder and the writer
    /// of a request or action that keeps files: a failure for one without
    /// an uploads folder or that cannot write.
    fn uploading(&self) -> Result<Uploading, Unkept> {
        self.held().map_err(Unkept::Denied)?;
        let (site, handle) = self
            .2
            .site_handle()
            .map_err(|why| Unkept::Failed(why.into()))?;
        let uploads = site
            .uploads
            .clone()
            .ok_or(Unkept::Failed("the site has no uploads folder".into()))?;
        let writer = site
            .writer
            .clone()
            .ok_or(Unkept::Failed(READ_ONLY.into()))?;
        Ok((site, handle, uploads, writer))
    }

    /// The uploads folder of a request or action that writes files, kept
    /// on this machine: a failure for a site without one or with a bucket.
    fn uploads_of(&self) -> Result<Arc<crate::Uploads>, Unkept> {
        self.held().map_err(Unkept::Denied)?;
        let uploads = self
            .11
            .clone()
            .ok_or(Unkept::Failed("the site has no uploads folder".into()))?;
        match uploads.place() {
            crate::uploads::Place::Folder(_) => Ok(uploads),
            crate::uploads::Place::Bucket(_) => Err(Unkept::Failed(
                "the uploads are kept in a bucket, which public files are not written to".into(),
            )),
        }
    }

    /// Counts a file of `size` bytes against the files and bytes a request
    /// keeps, which also keeps the request out of the page cache: refused
    /// past either bound.
    fn counted(&self, site: &Site, size: u64) -> Result<(), Unkept> {
        let files = self.7.4.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let total = self
            .7
            .5
            .fetch_add(size, std::sync::atomic::Ordering::Relaxed);
        let max_bytes = MAX_KEPT_BYTES.max(site.upload_max().saturating_mul(2));
        if files >= MAX_KEPT_FILES || total.saturating_add(size) > max_bytes {
            let why = format!(
                "a request keeps at most {MAX_KEPT_FILES} files and {} MiB of them",
                max_bytes >> 20
            );
            return Err(Unkept::Denied(why));
        }
        // What a request wrote is not a page to keep.
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    /// The host's own reads for a call (links, users, terms) in the
    /// extension's open transaction, where one is. A write's callbacks read in
    /// that write already.
    fn within(&self) -> Option<hyscribe_db::Within> {
        let open = !hyscribe_write::actions::firing() && !lock(&self.9).closed();
        open.then(|| {
            hyscribe_db::Within::new(Arc::new(Lent {
                opened: self.9.clone(),
                beside: std::sync::Mutex::default(),
            }))
        })
    }

    /// The stored capabilities of the users `[users] served` shows the person
    /// acting. A role with more than a customer's rights shows no one.
    fn served(&self, grants: &Grants) -> Result<Vec<String>, String> {
        use hyscribe_ext::Site as _;
        let mut stored = Vec::new();
        for (role, capability) in grants.served() {
            if !self.user_can(capability, &[]) {
                continue;
            }
            let held = self.role(role)?;
            let plain = held.is_some_and(|held| {
                let mut held = held.iter().filter(|(_, on)| *on);
                held.all(|(cap, _)| grants.modest(cap) && cap != capability)
            });
            if plain {
                let caps = vec![(Key::String(role.into()), Value::Bool(true))];
                let caps = hyscribe_phpser::encode(&Value::Array(caps));
                stored.push(String::from_utf8_lossy(&caps).into_owned());
            }
        }
        Ok(stored)
    }

    /// Whether `[users] served` shows user `id` to the person acting.
    fn serves(&self, id: u64, grants: &Grants) -> Result<bool, String> {
        let query = hyscribe_model::UserQuery {
            only: self.served(grants)?,
            include: vec![id],
            ..hyscribe_model::UserQuery::default()
        };
        if query.only.is_empty() {
            return Ok(false);
        }
        self.read(Box::new(move |mut read| {
            Box::pin(async move {
                let found = reads::found(&mut read, query, false, STAFF_READ).await?;
                Ok::<_, hyscribe_db::DbError>(!found.0.is_empty())
            })
        }))
    }

    /// `change` of comment `id` as the signed in user, who must be able to
    /// edit its post, never a visitor or the cron: none for no such comment.
    fn change_comment(&self, id: u64, change: CommentChange) -> Result<Option<bool>, Unkept> {
        let posting = self.posting().map_err(Unkept::Failed)?;
        if posting.user == 0 {
            let why = "changing a comment needs a signed in user";
            return Err(Unkept::Denied(why.into()));
        }
        let changed = self.ask(Box::new(move |write| {
            Box::pin(async move {
                let Some(comment) = write.comment(id).await? else {
                    return Ok::<_, hyscribe_write::Error>(Ok(None));
                };
                let kind = comment.comment_type.as_str();
                // Core keeps notes and reactions apart.
                if matches!(kind, "note" | "reaction") {
                    return Ok(Err("a note or a reaction is not served".to_string()));
                }
                let constants = posting.constants;
                if let Some(what) = change.withheld(kind, constants.empty_trash_days) {
                    return Ok(Err(format!(
                        "a comment of type {kind} is not its to {what}"
                    )));
                }
                let (user, post) = (posting.user, comment.post_id);
                let caps = UserCaps::load(write, user, Some(post), constants).await?;
                let post = [Value::Int(i64::try_from(post).unwrap_or(0))];
                if !caps.can("edit_post", &post) {
                    let why = "the user may not moderate that comment";
                    return Ok(Err(why.to_string()));
                }
                let context = hyscribe_write::comments::Context {
                    now: crate::now(),
                    home: posting.home.as_bytes(),
                    empty_trash_days: constants.empty_trash_days,
                };
                let notify = async |write: &mut Write<'_>, id| {
                    if let Some(mailer) = &posting.mailer {
                        let ctx = posting.context(write, false).await?;
                        crate::mail::queue_approval(write, &ctx, id, mailer).await?;
                    }
                    Ok::<(), DbError>(())
                };
                let changed = match change {
                    CommentChange::Status(status) => {
                        moderate(write, id, Moderation::Status(&status), notify).await?
                    }
                    CommentChange::Delete(force, _) => {
                        delete_comment(write, context, id, force).await?
                    }
                    CommentChange::Mark(mark, ..) => match mark {
                        Mark::Spam => spam_comment(write, context, id).await?,
                        Mark::Unspam => moderate(write, id, Moderation::Unspam, notify).await?,
                        Mark::Trash => trash_comment(write, context, id).await?,
                        Mark::Untrash => moderate(write, id, Moderation::Untrash, notify).await?,
                    },
                };
                Ok(Ok(Some(changed)))
            })
        }));
        changed.map_err(Unkept::Failed)?.map_err(Unkept::Denied)
    }

    /// Who a post write is made as: an action's acting user, else the
    /// request's, which stays out of the page cache and may write
    /// [`MAX_POST_WRITES`] times at most.
    fn posting(&self) -> Result<Posting, String> {
        if let Some(posting) = &self.6 {
            return Ok(posting.clone());
        }
        let site = self.2.site().ok_or(UNSERVED.to_string())?;
        let written = self.7.2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if written >= MAX_POST_WRITES {
            return Err(format!(
                "a request writes at most {MAX_POST_WRITES} posts, terms and comments"
            ));
        }
        // What a page view wrote is not a page to keep.
        self.7.1.store(true, std::sync::atomic::Ordering::Relaxed);
        Ok(Posting::of(&site, self.current(), self.2.admin()))
    }

    /// The uploads folder of an action's extensions: `failed` elsewhere,
    /// as `insert_post` is, and without one.
    fn uploads(&self) -> Result<Arc<crate::Uploads>, String> {
        let posting = self.6.as_ref().ok_or(UNSERVED.to_string())?;
        posting
            .uploads
            .clone()
            .ok_or("the site has no uploads folder".to_string())
    }

    /// `wp_insert_attachment( $args, $file )` as `posting` writes it: its ID.
    fn insert_file(&self, posting: Posting, args: PostArgs, file: &str) -> Result<u64, String> {
        let file = file.to_string();
        self.ask(Box::new(move |write| {
            Box::pin(async move {
                let ctx = posting.context(write, false).await?;
                wp_insert_attachment(write, &ctx, args, &file).await
            })
        }))
    }

    /// The option `name` as PHP reads it as a string, empty when not set;
    /// `siteurl` is the one `admin_url()` is under, as `WP_SITEURL` sets it.
    fn option_bytes(&self, name: &str) -> Result<Vec<u8>, String> {
        let admin = self.6.as_ref().map(|posting| posting.admin.as_str());
        let site_url = admin.and_then(|admin| admin.strip_suffix("/hs-admin/"));
        if name == "siteurl"
            && let Some(url) = site_url
        {
            return Ok(url.as_bytes().to_vec());
        }
        let value = hyscribe_ext::Site::get_option(self, name)?;
        Ok(value.map(|value| value.to_php_string()).unwrap_or_default())
    }

    /// `with` over the options it reads, failed when one of the reads fails.
    fn read_options<T>(
        &self,
        with: impl FnOnce(&dyn Fn(&str) -> Vec<u8>) -> T,
    ) -> Result<T, String> {
        let fault = std::cell::RefCell::new(None);
        let option = |name: &str| {
            self.option_bytes(name).unwrap_or_else(|why| {
                fault.borrow_mut().get_or_insert(why);
                Vec::new()
            })
        };
        let answer = with(&option);
        fault.into_inner().map_or(Ok(answer), Err)
    }
}

/// Makes the extension `id`'s database account for what `tables` grants,
/// with a new password, or drops the one it has where they grant nothing
/// (ADR 0025).
pub(crate) async fn account(
    accounts: &Accounts,
    id: &str,
    tables: &hyscribe_ext::Tables,
) -> Result<(), String> {
    if tables.is_empty() {
        return accounts.remove(id).await.map_err(failed);
    }
    let password = hyscribe_auth::generate_password(64, false);
    let listed = |list: &BTreeSet<String>| list.iter().cloned().collect::<Vec<_>>();
    let [own, read, write] = [&tables.own, &tables.read, &tables.write].map(listed);
    let granted = hyscribe_db::Granted {
        own: &own,
        read: &read,
        write: &write,
        personal: tables.personal,
    };
    let granted = accounts.grant(id, password, granted);
    granted.await.map_err(failed)
}

/// The plugin files of `active_plugins` as PHP walks it.
pub(crate) fn files(listed: &[(Key, Value)]) -> Vec<String> {
    listed.iter().filter_map(file).collect()
}

/// An entry's plugin file, when it is text.
fn file((_, entry): &(Key, Value)) -> Option<String> {
    match entry {
        Value::String(file) => String::from_utf8(file.clone()).ok(),
        _ => None,
    }
}

/// Logs what went wrong in the extensions to `out`, the error output as
/// the database error page's errors are logged: each fault once.
pub(crate) fn log(reports: &[Report], out: &mut dyn std::io::Write) {
    let mut lines: Vec<String> = Vec::new();
    for line in reports.iter().map(line) {
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    let _ = out.write_all(lines.concat().as_bytes());
}

/// A report's line in the log.
fn line(report: &Report) -> String {
    let (extension, hook) = (&report.extension, &report.hook);
    let (callback, fault) = (report.callback, &report.fault);
    format!("extension {extension}: {hook} {callback:?}: {fault:?}\n")
}

/// A page view's extensions, and the active theme's state their calls
/// answer from.
#[derive(Clone)]
pub(crate) struct Running {
    pub(crate) request: Arc<Request>,
    pub(crate) theme: Arc<Theme>,
    /// The settings fields of the admin page it serves.
    pub(crate) fields: Arc<Fields>,
    /// Who a REST request to an extension's route runs as.
    pub(crate) viewer: Arc<Viewer>,
    /// The request's superglobals.
    pub(crate) superglobals: Arc<Held>,
    /// The themes folder, where the active theme's files are.
    pub(crate) themes: std::path::PathBuf,
    /// The image sizes left out of the request's site, each logged once.
    pub(crate) left_out: Arc<std::sync::Mutex<BTreeSet<String>>>,
    /// The active package's theme as the REST API and hs-admin read it,
    /// built once one of them asks.
    pub(crate) packaged: Arc<std::sync::OnceLock<hyscribe_render::theme::Theme>>,
    /// The connection of the page the extensions run on, which keeps what it
    /// reads for their calls and its own.
    pub(crate) db: hyscribe_db::Db,
}

impl std::fmt::Debug for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Running")
    }
}

/// The extensions of a request for `path` on `site`, if any are active.
pub(crate) fn request(site: &Site, path: &str) -> Option<Running> {
    let runtime = site.extensions.as_ref();
    runtime.and_then(|runtime| {
        let outbound = Outbound(site.fetch.clone(), site.home.clone(), Handle::current());
        let theme = Arc::new(Theme::at(path));
        theme.for_site(site);
        theme.in_folders(runtime.plugins(), runtime.themes());
        let fields = Arc::new(Fields::default());
        let viewer = Arc::new(Viewer::showing(site.shown()));
        let superglobals = Arc::new(Held::default());
        let db = site.db.for_request();
        let page = db.of_page();
        let live = Live(
            Through::Own(
                site.writer.clone(),
                db,
                site.accounts.clone(),
                Handle::current(),
            ),
            Some(outbound),
            theme.clone(),
            fields.clone(),
            viewer.clone(),
            Some(Mailing::Now(site.mailer.clone(), Handle::current())),
            None,
            superglobals.clone(),
            site.secret_key(),
            Arc::default(),
            site.sessions.clone(),
            site.uploads.clone(),
        );
        let stored = site.options.get("active_plugins").map(Vec::as_slice);
        let listed = hyscribe_admin::plugins::option_array(stored).unwrap_or_default();
        let (stylesheet, template) = (site.option("stylesheet"), site.option("template"));
        let active = hyscribe_ext::Active {
            stylesheet: &stylesheet,
            template: &template,
            built_in: stylesheet == site.theme.slug(),
        };
        // The view loading the extensions holds their lock while it waits on
        // the database, which needs the workers the views queued behind it hold.
        let (request, reports) = tokio::task::block_in_place(|| {
            runtime.request(&files(&listed), Some(active), Arc::new(live))
        });
        log(&reports, &mut std::io::stderr());
        if request
            .as_ref()
            .is_some_and(|request| request.templates().is_some())
        {
            theme.classic();
        }
        request.map(|request| Running {
            db: page,
            request: Arc::new(request),
            theme,
            fields,
            viewer,
            superglobals,
            themes: runtime.themes().to_path_buf(),
            left_out: Arc::default(),
            packaged: Arc::default(),
        })
    })
}

/// The site's added image sizes: the theme's, then the extensions', at most
/// 32; one left out is logged to `out` once with its name and why.
pub(crate) fn merged_image_sizes(
    running: &Running,
    out: &mut dyn std::io::Write,
) -> Vec<hyscribe_model::image_sizes::AddedSize> {
    let mut sizes = Vec::new();
    let theme = running
        .theme
        .image_sizes()
        .into_iter()
        .map(|size| ("the theme", size));
    let request = running
        .request
        .image_sizes()
        .into_iter()
        .map(|size| ("an extension", size));
    for (source, size) in theme.chain(request) {
        let name = size.name.clone();
        if let Err(why) = hyscribe_model::image_sizes::add(&mut sizes, size) {
            let line = format!("image size {name} of {source} left out: {}\n", why.why());
            let first = running
                .left_out
                .lock()
                .is_ok_and(|mut seen| seen.insert(line.clone()));
            if first {
                let _ = out.write_all(line.as_bytes());
            }
        }
    }
    sizes
}

/// One extension upgrades at a time, so two requests never both run one's
/// `upgrade`.
static UPGRADING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What the Plugins screen says of an upgrade the site itself failed.
const UNKEPT: &str = "the site could not keep it, as the server's log tells";

/// The longest reason a notice carries.
pub(crate) const REASON_LIMIT: usize = 300;

/// A fault in words for the Plugins screen.
pub(crate) fn described(fault: &Fault) -> String {
    let (kind, detail) = match fault {
        Fault::Refused(why) => ("it was not loaded", why.as_str()),
        Fault::Trap(why) => ("it trapped", why.as_str()),
        Fault::Timeout => return "it ran past its time limit".into(),
        Fault::Stalled => return "it was kept waiting past its wall time limit".into(),
        Fault::Memory => return "it asked for more memory than its limit".into(),
        Fault::Guest(why) => ("it answered an error", why.as_str()),
        Fault::Value(why) => ("a value of its could not cross to the host", why.as_str()),
        Fault::Disabled => return "it was disabled after too many faults".into(),
        Fault::Revoked(why) => ("it was revoked", why.as_str()),
        Fault::Unrecorded(why) => ("its fault record could not be written", why.as_str()),
    };
    let detail: String = detail.chars().take(REASON_LIMIT).collect();
    format!("{kind}: {detail}")
}

/// The `upgrade` export (SDK 0.7, ADR 0025) of each active extension whose
/// version has not run it, each in an action of its own before the request
/// is served, `upgraded.txt` written once the action commits. Why one failed
/// is logged and kept for the Plugins screen, never told to whoever sent the
/// request, and it waits before it is tried again. Nothing in shadow mode.
pub(crate) fn upgrade(site: &Site) {
    let (Some(runtime), Some(writer)) = (site.extensions.as_deref(), site.writer.as_deref()) else {
        return;
    };
    let stored = site.options.get("active_plugins").map(Vec::as_slice);
    let active = files(&hyscribe_admin::plugins::option_array(stored).unwrap_or_default());
    let now = || u64::try_from(crate::now()).unwrap_or(0);
    let (pending, reports) = runtime.upgrades(&active, now());
    log(&reports, &mut std::io::stderr());
    if pending.is_empty() {
        return;
    }
    tokio::task::block_in_place(|| {
        Handle::current().block_on(async {
            let _one = UPGRADING.lock().await;
            for upgrade in runtime.upgrades(&active, now()).0 {
                let id = &upgrade.installed.manifest.id;
                // The database's own failure is not the extension's: it is
                // tried again by the next request.
                let write = match writer.begin().await {
                    Ok(write) => write,
                    Err(why) => {
                        eprintln!("extension {id}: upgrade: {why:?}");
                        continue;
                    }
                };
                if let Err(why) = upgrading(site, (runtime, write), &active, &upgrade).await {
                    eprintln!("extension {id}: upgrade: {why}");
                    if let Err(e) = runtime.upgrade_failed(&upgrade, &why, now()) {
                        eprintln!("extension {id}: upgrade: its failure is not kept: {e}");
                    }
                }
            }
        });
    });
}

/// One request at a time creates default terms, so two never both create one.
pub(crate) static CREATING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The most default terms one request creates: the next ones create the rest.
pub(crate) const CREATED_AT_ONCE: usize = 10;

/// The `default_term` of each taxonomy the request's extensions registered,
/// which `register_taxonomy()` creates on any request that finds none: the
/// site read again where this one wrote any, each taxonomy's in an action of
/// its own. A request that finds them kept only reads, and one that fails is
/// tried again by the next. Nothing in shadow mode.
pub(crate) async fn default_terms(site: &Site, running: &Running) -> Option<Site> {
    let writer = site.writer.as_deref()?;
    let mut wrote = false;
    let mut left = CREATED_AT_ONCE;
    for own in Dispatch::taxonomies(&*running.request) {
        let Some(default) = DefaultTerm::of(&own.args) else {
            continue;
        };
        let stored = site.options.get(&format!("default_term_{}", own.name));
        let kept = default.is_kept(&site.db, &own.name, stored.map(Vec::as_slice));
        // A database that fails is the page's to answer for.
        if kept.await.unwrap_or(true) {
            continue;
        }
        if left == 0 {
            break;
        }
        left -= 1;
        // The request's time limit ends the wait here, not in what blocks.
        let _one = CREATING.lock().await;
        let taxonomy = Registered::of(&own);
        let kept = keep_default(writer, &default, &taxonomy);
        match tokio::task::block_in_place(|| Handle::current().block_on(kept)) {
            Ok(new) => wrote |= new,
            Err(why) => eprintln!("taxonomy {}: its default term: {why:?}", own.name),
        }
    }
    if !wrote {
        return None;
    }
    site.reloaded().await.ok()
}

/// `default` of `taxonomy` found or created, and committed: whether it wrote.
async fn keep_default(
    writer: &Writer,
    default: &DefaultTerm,
    taxonomy: &Registered,
) -> Result<bool, TermError> {
    let mut write = writer.begin().await?;
    let wrote = default.keep(&mut write, taxonomy).await?;
    let committed = write.commit().await;
    committed.map(|()| wrote).map_err(TermError::from)
}

/// Runs one extension's `upgrade` in the action `write`, the extensions
/// active for `active` answering its hooks.
async fn upgrading(
    site: &Site,
    (runtime, mut write): (&hyscribe_ext::Runtime, Write<'_>),
    active: &[String],
    upgrade: &hyscribe_ext::Upgrade,
) -> Result<(), String> {
    let posting = Posting::of(site, 0, false);
    let made = Acted::new(
        &mut write,
        |live| {
            let (request, reports) = runtime.request(active, None, live);
            log(&reports, &mut std::io::stderr());
            request.ok_or("it does not load")
        },
        posting,
    );
    let mut acted = made.await?;
    let installed = &upgrade.installed;
    let (slug, previous) = (installed.manifest.id.clone(), upgrade.previous.clone());
    let run: Run = Box::new(move |request| {
        let at = request.index(&slug);
        at.map(|at| request.upgrade(at, &previous))
    });
    let ran = acted.run(&mut write, run).await;
    log(&acted.reports(), &mut std::io::stderr());
    let version = &installed.manifest.version;
    // An extension the request does not hold did not load.
    match ran.unwrap_or(Err(Fault::Refused("it does not load".into()))) {
        Ok(()) => {
            // The site's own failure is for the log, never the screen's words.
            let committed = write.commit().await.map_err(failed);
            let marked = || hyscribe_ext::installed::mark_upgraded(&installed.folder, version);
            let kept = committed.and_then(|()| marked().map_err(failed));
            kept.map_err(|why| {
                eprintln!("extension {}: upgrade: {why}", installed.manifest.id);
                UNKEPT.to_owned()
            })
        }
        Err(fault) => Err(described(&fault)),
    }
}

/// `hyscribe plugin delete`'s `uninstall` (SDK 0.7, ADR 0025): the inactive
/// extension's export run alone in an action of its own, as PHP runs
/// `uninstall.php` before deleting a plugin's files, its writes committed;
/// nothing for an extension of an earlier SDK. `active` is the plugin files
/// `active_plugins` names, whose declared indexes stay.
pub async fn uninstall(
    writer: &hyscribe_db::Writer,
    runtime: &hyscribe_ext::Runtime,
    installed: &hyscribe_ext::installed::Installed,
    active: &[String],
    constants: Constants,
) -> Result<(), String> {
    let mut write = writer.begin().await.map_err(failed)?;
    // A failed read fails the action's next statement.
    let home = write.option_value("home").await.unwrap_or_default();
    let home = String::from_utf8_lossy(&home.unwrap_or_default()).into_owned();
    let posting = Posting {
        user: 0,
        switched: false,
        // PHP deletes a plugin from its Plugins screen.
        is_admin: true,
        admin: format!("{home}/hs-admin/"),
        home,
        constants,
        secret: None,
        shown: Shown::default(),
        uploads: None,
        sessions: None,
        mailer: None,
    };
    let made = Acted::new(
        &mut write,
        |live| runtime.uninstalling(active, installed, live),
        posting,
    );
    let made = made.await;
    let mut acted = made.map_err(|fault| format!("it does not load: {fault:?}"))?;
    let slug = installed.manifest.id.clone();
    let run: Run = Box::new(move |request| {
        let at = request.index(&slug);
        at.map(|at| request.uninstall(at))
    });
    match acted.run(&mut write, run).await {
        Some(Ok(())) => {}
        fault => return Err(format!("its uninstall failed: {fault:?}")),
    }
    // The roles it added go with it, as no code is left to manage them.
    for role in &installed.manifest.grants.roles {
        remove_role(&mut write, role).await.map_err(failed)?;
    }
    write.commit().await.map_err(failed)
}

/// The active extensions as the cron runs their events (ADR 0017): the
/// hooks their grants name as actions, fired in the event's action with
/// no user.
pub struct Cron {
    runtime: Arc<hyscribe_ext::Runtime>,
    active: Vec<String>,
    hooks: hyscribe_ext::CronHooks,
    posting: Posting,
    /// The site its calls read, as each event finds it; none, and the calls
    /// that read one are not served.
    site: Option<Arc<Site>>,
    /// The transport their mail leaves by once an event's callbacks have
    /// run; none, their mail is not served.
    mailer: Option<Arc<Mailer>>,
    /// The mail of the event that ran, kept until its action has committed,
    /// each with the request whose extensions' mail hooks it fires.
    pending: std::sync::Mutex<Vec<Calls>>,
}

/// A cron event's mail and the request whose extensions answer its hooks.
type Calls = (Arc<dyn Dispatch>, Mail);

/// The extensions `active_plugins` names in `write`, as the cron runs them,
/// with the configured `constants` and `SECRET_KEY`, and the transport their
/// mail leaves by.
pub async fn cron_extensions(
    write: &mut Write<'_>,
    runtime: Arc<hyscribe_ext::Runtime>,
    (constants, secret, mailer): (Constants, Option<Secret>, Option<Arc<Mailer>>),
) -> Result<Cron, DbError> {
    let stored = write.option_value("active_plugins").await?;
    let listed = hyscribe_admin::plugins::option_array(stored.as_deref()).unwrap_or_default();
    let active = files(&listed);
    let home = write.option_value("home").await?.unwrap_or_default();
    let home = String::from_utf8_lossy(&home).into_owned();
    let posting = Posting {
        user: 0,
        switched: false,
        is_admin: false,
        admin: format!("{home}/hs-admin/"),
        home,
        constants,
        secret,
        shown: Shown::default(),
        uploads: None,
        sessions: None,
        mailer: None,
    };
    Ok(Cron {
        hooks: runtime.cron_hooks(&active),
        runtime,
        active,
        posting,
        site: None,
        mailer,
        pending: std::sync::Mutex::default(),
    })
}

/// The effective home URL for a command-line cron run's mail.
fn command_home<'a>(stored: &'a str, configured: Option<&'a str>) -> &'a str {
    configured.unwrap_or(stored)
}

impl Cron {
    /// `self` with mail leaving by a transport made of `mail` and `WP_HOME`
    /// when configured, else the stored home, for the command line's run.
    #[must_use]
    pub fn mailed_by(mut self, mail: &hyscribe_config::Mail, home_override: Option<&str>) -> Self {
        let hooks = Arc::new(hyscribe_mail::ExtHooks);
        let home = command_home(&self.posting.home, home_override);
        let (mailer, _) = Mailer::new(mail, home.as_bytes(), hooks);
        self.mailer = Some(Arc::new(mailer));
        self
    }

    /// `self` with the extensions' calls answered over `site`, as in a
    /// request of no user.
    #[must_use]
    pub fn over(self, site: Option<Arc<Site>>) -> Self {
        Cron { site, ..self }
    }

    /// A background request of the active extensions, its calls in `write`
    /// and its mail kept in `outbox`; none where none is active.
    async fn acted(
        &self,
        write: &mut Write<'_>,
        outbox: Option<Arc<Outbox>>,
    ) -> Result<Option<Acted>, DbError> {
        let theme = Arc::new(Theme::scheduled());
        let (mut site, mut posting) = (None, self.posting.clone());
        if let Some(configured) = &self.site {
            let now = Arc::new(configured.reloaded().await?);
            theme.for_site(&now);
            theme.in_folders(self.runtime.plugins(), self.runtime.themes());
            theme.read_from(&now);
            posting = Posting::of(&now, 0, false);
            site = Some(now);
        }
        let make = |live| {
            let (request, reports) = self.runtime.request(&self.active, None, live);
            log(&reports, &mut std::io::stderr());
            request.map(hyscribe_ext::Request::in_background).ok_or(())
        };
        let acted = Acted::mailing(write, make, posting, (theme, outbox)).await;
        Ok(acted.ok().map(|mut acted| {
            acted.site = site;
            acted
        }))
    }
}

/// `init`, which `wp-cron.php` fires as it loads WordPress, before any event.
fn init(request: &Request) {
    request.action("init", &[]);
}

impl cron::Extensions for Cron {
    fn answers(&self, hook: &str) -> bool {
        self.hooks.answers(hook)
    }

    fn schedules(&self) -> Vec<cron::Schedule> {
        self.hooks.schedules()
    }

    fn registrations<'a>(
        &'a self,
        write: &'a mut Write<'_>,
    ) -> Pin<Box<dyn Future<Output = cron::Registrations> + 'a>> {
        Box::pin(async move {
            let Ok(Some(mut acted)) = self.acted(write, None).await else {
                return cron::Registrations::default();
            };
            // The types are those registered on `init`.
            let run: Run = Box::new(|request| {
                init(request);
                None
            });
            acted.run(write, run).await;
            log(&acted.reports(), &mut std::io::stderr());
            cron::Registrations {
                args: Dispatch::post_types(&*acted.request),
                types: crate::rest::writes::types_of(&acted.request),
            }
        })
    }

    fn settle(&self, committed: bool) -> Pin<Box<dyn Future<Output = ()> + '_>> {
        Box::pin(async move {
            let pending = {
                let mut pending = lock(&self.pending);
                std::mem::take(&mut *pending)
            };
            if let (true, Some(mailer)) = (committed, &self.mailer) {
                let pending = pending.into_iter().map(|(calls, mail)| (Some(calls), mail));
                send_all(mailer, pending.collect()).await;
            }
        })
    }

    /// The hook's callbacks, each bounded by its extension's limits; one
    /// that faults is reported and the event counts as run, as a fatal
    /// error in a PHP callback leaves it unscheduled.
    fn fire<'a>(
        &'a self,
        write: &'a mut Write<'_>,
        hook: &'a str,
        args: Vec<Value>,
    ) -> Pin<Box<dyn Future<Output = Result<(), hyscribe_write::Error>> + 'a>> {
        Box::pin(async move {
            let outbox = self.mailer.as_ref().map(|_| Arc::new(Outbox::default()));
            if let Some(mut acted) = self.acted(write, outbox.clone()).await? {
                let hook = hook.to_string();
                let run: Run = Box::new(move |request| {
                    init(request);
                    request.action(&hook, &args);
                    None
                });
                acted.run(write, run).await;
                let reports = acted.reports();
                log(&reports, &mut std::io::stderr());
                // Mail a callback left before it faulted is never sent, and
                // none leaves before the action has committed.
                if let (Some(outbox), true) = (&outbox, reports.is_empty()) {
                    let calls: Arc<dyn Dispatch> = acted.request.clone();
                    outbox.close();
                    let mut pending = lock(&self.pending);
                    pending.extend(outbox.take().into_iter().map(|mail| (calls.clone(), mail)));
                }
            }
            Ok(())
        })
    }
}

/// `wp_mail()` of each of `mails` the event's extensions left, one after
/// another in their calls' order, as PHP's successive synchronous calls do,
/// the mail hooks of the extensions of the request that left it answering.
async fn send_all(mailer: &Arc<Mailer>, mails: Vec<(Option<Arc<dyn Dispatch>>, Mail)>) {
    for (calls, mail) in mails {
        // A message the relay refuses is logged by the mailer, as in a request.
        let _ = hooks::within(calls, mailer.wp_mail(mail, "extension", true)).await;
    }
}

/// Whether PHP's `is_admin()` is true for a request to `path`: hs-admin's,
/// or a PHP file of `wp-admin` that hs-admin answers.
pub(crate) fn admin_request(path: &str) -> bool {
    let wp_admin = path.strip_prefix("/wp-admin/");
    path.starts_with("/hs-admin/")
        || wp_admin.is_some_and(|file| file.is_empty() || file.ends_with(".php"))
}

/// `after_setup_theme`, fired once the extensions are loaded as
/// `wp-settings.php` fires it once the theme's `functions.php` is: the
/// features their callbacks add are the request's (ADR 0023), core adding
/// the block widgets editor at priority 1; then `widgets_init`, where the
/// sidebars are registered, and `init`, on every request as PHP fires them,
/// before `wp_loaded`, `parse_request`, `admin_init` and any REST route or
/// Ajax action.
pub(crate) fn after_setup_theme(theme: &theme::Theme) {
    tokio::task::block_in_place(|| {
        let setup = hooks::Core::at(1, || {
            theme.setup_widgets_block_editor();
            Vec::new()
        });
        theme.start(true);
        hooks::do_action_printing("after_setup_theme", &[], vec![setup]);
        hooks::do_action("widgets_init", &[]);
        hooks::do_action("init", &[]);
        theme.start(false);
    });
}

/// `customize_register`, fired where PHP's manager fires it on `wp_loaded`
/// (ADR 0037): the Customizer's own requests, never an ordinary page. The
/// theme's callbacks add their entries to the request's registry through the
/// `customize` calls, and the hook has no argument, `$wp_customize` being
/// the request's.
pub(crate) fn customize_register() {
    tokio::task::block_in_place(|| hooks::do_action("customize_register", &[]));
}

/// `customize_preview_init`, once the preview's values apply (ADR 0037); it
/// has no argument, as [`customize_register`]'s.
pub(crate) fn customize_preview_init() {
    tokio::task::block_in_place(|| hooks::do_action("customize_preview_init", &[]));
}

/// `running`'s request as the dispatcher of the hooks fired within it.
pub(crate) fn dispatch(running: &Running) -> Arc<dyn Dispatch> {
    running.request.clone()
}

/// `do_action( 'shutdown' )` of the request's extensions, once its answer
/// is built: a task of its own that runs after the response is on its way,
/// so a callback's work never holds the visitor. What it sends or answers
/// goes nowhere, as PHP's headers are out by then, and what it faults is
/// logged.
pub(crate) fn shutdown(running: Running, site: Arc<Site>) {
    if !running.request.attached("shutdown") {
        return;
    }
    let seen = running.request.reports().len();
    let calls = dispatch(&running);
    let served = async move {
        tokio::task::block_in_place(|| running.request.action("shutdown", &[]));
        // The callbacks read it, and nothing they reach keeps it.
        drop(site);
        let reports = running.request.reports();
        log(
            reports.get(seen..).unwrap_or_default(),
            &mut std::io::stderr(),
        );
    };
    tokio::spawn(hyscribe_model::hooks::within(Some(calls), served));
}

/// What an action runs of its extensions, and what it answers: a lifecycle
/// export's outcome, if it ran one.
pub(crate) type Run = Box<dyn FnOnce(&Request) -> Ran + Send>;
pub(crate) type Ran = Option<Result<(), hyscribe_ext::Fault>>;

/// Extensions run from an action: their database calls run in the action's
/// transaction while it waits for them.
pub(crate) struct Acted {
    request: Arc<Request>,
    sender: mpsc::Sender<Sent>,
    jobs: mpsc::Receiver<Sent>,
    /// The reads of the tables `write` wrote, made in it.
    reads: (mpsc::Sender<Job>, mpsc::Receiver<Job>),
    /// The site the calls read, which they hold weakly.
    site: Option<Arc<Site>>,
    written: Arc<Written>,
}

impl Acted {
    /// The request `make` gives over a site whose calls run in `write`,
    /// as the options the extensions' `init` reads do, its posts written
    /// as `posting` says; their mail is not served.
    pub(crate) async fn new<E: Send>(
        write: &mut Write<'_>,
        make: impl FnOnce(Arc<dyn hyscribe_ext::Site>) -> Result<Request, E> + Send,
        posting: Posting,
    ) -> Result<Acted, E> {
        let theme = Arc::new(Theme::new(true));
        Acted::mailing(write, make, posting, (theme, None)).await
    }

    /// [`Acted::new`] with the state of a request the calls answer over,
    /// whose extensions' mail, with an `outbox`, is kept in it.
    pub(crate) async fn mailing<E: Send>(
        write: &mut Write<'_>,
        make: impl FnOnce(Arc<dyn hyscribe_ext::Site>) -> Result<Request, E> + Send,
        posting: Posting,
        (theme, outbox): (Arc<Theme>, Option<Arc<Outbox>>),
    ) -> Result<Acted, E> {
        let (sender, mut jobs) = mpsc::channel(1);
        let (secret, sessions) = (posting.secret.clone(), posting.sessions.clone());
        let uploads = posting.uploads.clone();
        let live = Live(
            Through::Action(sender.clone(), write.written()),
            None,
            theme,
            Arc::default(),
            Arc::new(Viewer::showing(posting.shown)),
            outbox.map(Mailing::Later),
            Some(posting),
            Arc::default(),
            secret,
            Arc::default(),
            sessions,
            uploads,
        );
        let done = Done(sender.clone());
        let handle = Handle::current();
        let made = tokio::task::block_in_place(|| {
            std::thread::scope(|scope| {
                let making = scope.spawn(move || {
                    let _done = done;
                    make(Arc::new(live))
                });
                while let Some(Sent::Job(job)) = jobs.blocking_recv() {
                    handle.block_on(job(write));
                }
                making.join()
            })
        });
        let request = made.unwrap_or_else(|panic| std::panic::resume_unwind(panic))?;
        Ok(Acted {
            request: Arc::new(request),
            sender,
            jobs,
            reads: mpsc::channel(1),
            site: None,
            written: write.written(),
        })
    }

    /// Runs `run` on a blocking thread, the request answering its hooks,
    /// while the database calls it makes run in `write`.
    pub(crate) async fn run(&mut self, write: &mut Write<'_>, run: Run) -> Ran {
        let request = self.request.clone();
        let dispatch: Arc<dyn Dispatch> = request.clone();
        let done = Done(self.sender.clone());
        let (reads, wrote) = (self.reads.0.clone(), write.wrote());
        let task = tokio::task::spawn_blocking(move || {
            let _done = done;
            let _within = hyscribe_db::Within::action(reads, wrote);
            hooks::scoped(&dispatch, || run(&request))
        });
        // The actions a job's write fires reach this request's extensions.
        loop {
            let sent = tokio::select! {
                sent = self.jobs.recv() => sent,
                read = self.reads.1.recv() => read.map(Sent::Job),
            };
            let Some(Sent::Job(job)) = sent else {
                break;
            };
            hooks::within(Some(self.request.clone()), job(write)).await;
        }
        task.await
            .unwrap_or_else(|e| std::panic::resume_unwind(e.into_panic()))
    }

    /// What went wrong in the extensions so far.
    pub(crate) fn reports(&self) -> Vec<Report> {
        self.request.reports()
    }
}

/// An action's writes land when it ends, which counts as a write of every
/// extension, so one that read its own tables in `init` loads again.
impl Drop for Acted {
    fn drop(&mut self) {
        self.written.change();
    }
}

#[cfg(test)]
pub(crate) mod tests;
