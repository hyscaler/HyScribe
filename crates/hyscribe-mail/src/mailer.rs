// SPDX-License-Identifier: AGPL-3.0-or-later

//! The one `wp_mail()` (ADR 0016): WordPress's filters in its order, the
//! header injection checks, then the relay, through a bounded queue that
//! one background task empties at most 60 messages a minute. A message
//! that cannot be sent is logged and dropped, never failing the request.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use hyscribe_config::SmtpTls;
use hyscribe_config::proxies::counted_as;
use hyscribe_kses::url_host;
use lettre::Message;
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use crate::ext_hooks::inside;
use crate::headers::{breaks_line, parse};
use crate::hooks::Hooks;
use crate::transport::{LIMIT, Relay, mailbox, message};
use crate::unsubscribe::Unsubscribe;
use crate::{Attachment, Mail};

/// The one log line of a message: its kind, the recipient's domain, the
/// outcome and the time taken since `started`; never a subject, body or address.
macro_rules! log {
    ($kind:expr, $domain:expr, $outcome:expr, $started:expr $(,)?) => {
        eprintln!(
            "mail {} to {}: {} in {} ms",
            $kind,
            $domain,
            $outcome,
            $started.elapsed().as_millis()
        )
    };
}

/// How many messages leave, wait and are waited for.
#[derive(Clone, Copy)]
struct Limits {
    /// The most messages sent in a `window`; the rest wait in the queue.
    per_window: usize,
    window: Duration,
    /// The most messages waiting that a caller waits for, and the most that
    /// none does; past it a message is refused.
    queue: usize,
    /// The most bytes of the messages waiting that no caller waits for.
    bytes: usize,
    /// The longest a caller waits for its message.
    wait: Duration,
}

/// ADR 0016's: 60 messages a minute, 1,000 waiting in 32 MiB, 30 seconds a caller.
const LIMITS: Limits = Limits {
    per_window: 60,
    window: Duration::from_secs(60),
    queue: 1000,
    bytes: 32 << 20,
    wait: LIMIT,
};

/// The password reset mails one account may be sent in an hour.
const PER_ACCOUNT: usize = 3;

/// The password reset mails one client address may ask for in an hour.
const PER_ADDRESS: usize = 10;

/// The most accounts or addresses tracked; past it resets are refused.
const TRACKED: usize = 10_000;

/// The kind of the messages extensions send, by the mail permission alone.
const EXTENSION: &str = "extension";

const HOUR: Duration = Duration::from_secs(3600);

/// A recipient, `Name <address>` split as `wp_mail()` splits it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipient {
    /// The name shown, possibly empty.
    pub name: String,
    /// The address.
    pub address: String,
}

/// A message past `wp_mail()`'s filters and checks, as the `phpmailer_init`
/// stand-in receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// The sender address: always `MAIL_FROM` or WordPress's default.
    pub from: String,
    /// The sender's name shown.
    pub from_name: String,
    /// The recipients.
    pub to: Vec<Recipient>,
    /// The `Reply-To` addresses.
    pub reply_to: Vec<Recipient>,
    /// How to unsubscribe, from an extension's message.
    pub unsubscribe: Option<Unsubscribe>,
    /// The subject.
    pub subject: String,
    /// The body.
    pub body: String,
    /// Whether the body is `text/html` rather than `text/plain`.
    pub html: bool,
    /// The files attached.
    pub attachments: Vec<Attachment>,
}

/// What `wp_mail_succeeded` or `wp_mail_failed` of a message nobody waits
/// for tells the hooks of the request that mailed it, once the relay has
/// answered.
type Told = Box<dyn FnOnce(Result<(), String>) + Send>;

/// A message waiting for the relay.
struct Job {
    kind: &'static str,
    domain: String,
    message: Message,
    /// Where a waiting caller hears the result, which it tells the hooks.
    done: Option<oneshot::Sender<Result<(), String>>>,
    /// What a message nobody waits for tells the hooks.
    told: Option<Told>,
    queued: Instant,
    _weight: Weight,
}

/// The bytes a waiting message takes of the queue's, given back when it leaves.
struct Weight(Arc<AtomicUsize>, usize);

impl Weight {
    fn of(atts: &Mail, held: &Arc<AtomicUsize>) -> Weight {
        let bytes = atts.size();
        held.fetch_add(bytes, Ordering::Relaxed);
        Weight(Arc::clone(held), bytes)
    }
}

impl Drop for Weight {
    fn drop(&mut self) {
        self.0.fetch_sub(self.1, Ordering::Relaxed);
    }
}

/// The two queues to the relay: a message a caller waits for leaves before
/// those none does, so a shop's notices never hold up a password reset.
struct Queues {
    waited: mpsc::Sender<Job>,
    others: mpsc::Sender<Job>,
    held: Arc<AtomicUsize>,
    bytes: usize,
}

/// Which hooks a message fires.
#[derive(Clone, Copy)]
struct Fire {
    /// The sender's filters, which carry no part of the message.
    values: bool,
    /// The hooks that carry the message.
    message: bool,
}

/// The mail transport: `wp_mail()` and the password reset limits.
pub struct Mailer {
    /// The queues to the relay; none while mail is off.
    jobs: Option<Queues>,
    /// The sender address of every message.
    from: String,
    /// How long a caller waits.
    wait: Duration,
    hooks: Arc<dyn Hooks>,
    resets: Mutex<Resets>,
    /// How many messages have been built, for their IDs.
    built: AtomicU64,
}

impl std::fmt::Debug for Mailer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mailer")
            .field("on", &self.jobs.is_some())
            .finish_non_exhaustive()
    }
}

impl Mailer {
    /// The transport of `mail` for the site at `home`, with `hooks`, and
    /// the line the start log says of it. With a relay it sends from a
    /// task of the current runtime.
    pub fn new(
        mail: &hyscribe_config::Mail,
        home: &[u8],
        hooks: Arc<dyn Hooks>,
    ) -> (Mailer, String) {
        // The store is read only for a relay.
        let roots: Vec<Vec<u8>> = match mail.smtp {
            Some(_) => hyscribe_fetch::host_certificates()
                .iter()
                .map(|der| der.to_vec())
                .collect(),
            None => Vec::new(),
        };
        Mailer::start(mail, home, hooks, &roots, LIMITS)
    }

    /// [`Mailer::new`] trusting `roots`, within `limits`.
    fn start(
        mail: &hyscribe_config::Mail,
        home: &[u8],
        hooks: Arc<dyn Hooks>,
        roots: &[Vec<u8>],
        limits: Limits,
    ) -> (Mailer, String) {
        let host = url_host(home).unwrap_or_default();
        let host = String::from_utf8_lossy(&host).into_owned();
        // `wp_mail()`'s default sender: the host without `www.`.
        let sender = format!("wordpress@{}", host.strip_prefix("www.").unwrap_or(&host));
        let mut mailer = Mailer {
            jobs: None,
            from: mail.from.clone().unwrap_or(sender),
            wait: limits.wait,
            hooks,
            resets: Mutex::default(),
            built: AtomicU64::new(0),
        };
        let Some(smtp) = &mail.smtp else {
            return (mailer, "mail off: SMTP_HOST is not set".into());
        };
        if smtp.tls != SmtpTls::None && roots.is_empty() {
            let line = "mail off: no certificate store was found to check the relay's";
            return (mailer, line.into());
        }
        let ehlo = if host.is_empty() { "localhost" } else { &host };
        let relay = match Relay::new(smtp, &smtp.host, roots, ehlo) {
            Ok(relay) => relay,
            Err(err) => return (mailer, format!("mail off: the relay's TLS: {err}")),
        };
        let (waited, first) = mpsc::channel(limits.queue);
        let (others, then) = mpsc::channel(limits.queue);
        tokio::spawn(work((first, then), relay, limits));
        mailer.jobs = Some(Queues {
            waited,
            others,
            held: Arc::default(),
            bytes: limits.bytes,
        });
        (
            mailer,
            format!("mail on through {}:{}", smtp.host, smtp.port),
        )
    }

    /// `wp_mail( $to, $subject, $message, $headers )` for a message of
    /// `kind` (for the log): whether it was sent, once the relay has
    /// answered if `wait`, else once it is queued. A message sent from a
    /// mail hook's callback fires no hooks, and one of a kind its hooks do
    /// not open to fires only the sender's filters.
    pub async fn wp_mail(&self, mail: Mail, kind: &'static str, wait: bool) -> bool {
        let started = Instant::now();
        let nested = inside();
        let fire = Fire {
            values: !nested,
            message: !nested && self.hooks.opens(kind),
        };
        let atts = if fire.message {
            blocking(|| self.hooks.wp_mail(mail))
        } else {
            mail
        };
        if let Some(sent) = fire
            .message
            .then(|| blocking(|| self.hooks.pre_wp_mail(&atts)))
            .flatten()
        {
            return sent;
        }
        let domain = domain(&atts.to);
        let (out, message) = match blocking(|| self.prepare(&atts, kind, fire.values)) {
            Ok(prepared) => prepared,
            Err(why) => return self.failed(&atts, fire, (kind, &domain), why, started),
        };
        let replaced = fire
            .message
            .then(|| blocking(|| self.hooks.phpmailer_init(&out)))
            .flatten();
        if let Some(sent) = replaced {
            if !sent {
                let why = "not sent by phpmailer_init";
                return self.failed(&atts, fire, (kind, &domain), why, started);
            }
            log!(kind, &domain, "sent by phpmailer_init", started);
            blocking(|| self.hooks.wp_mail_succeeded(&atts));
            return true;
        }
        let Some(queues) = &self.jobs else {
            return self.failed(&atts, fire, (kind, &domain), "mail is off", started);
        };
        let (done, result) = oneshot::channel();
        let told = (fire.message && !wait).then(|| self.told(atts.clone()));
        let job = Job {
            kind,
            domain: domain.clone(),
            message,
            done: wait.then_some(done),
            told,
            queued: started,
            _weight: Weight::of(&atts, &queues.held),
        };
        let full = !wait && queues.held.load(Ordering::Relaxed) > queues.bytes;
        let queue = if wait { &queues.waited } else { &queues.others };
        if full || queue.try_send(job).is_err() {
            return self.failed(&atts, fire, (kind, &domain), "the queue is full", started);
        }
        // The relay's task logs every message it takes.
        if !wait {
            return true;
        }
        let outcome = match tokio::time::timeout(self.wait, result).await {
            Ok(Ok(outcome)) => outcome,
            _ => Err("not sent in time".into()),
        };
        if fire.message {
            blocking(|| match &outcome {
                Ok(()) => self.hooks.wp_mail_succeeded(&atts),
                Err(why) => self.hooks.wp_mail_failed(&atts, why),
            });
        }
        outcome.is_ok()
    }

    /// What the hooks of the request mailing `atts` are told of its outcome.
    fn told(&self, atts: Mail) -> Told {
        let hooks = Arc::clone(&self.hooks);
        let tell =
            hyscribe_model::hooks::carry_with(move |outcome: Result<(), String>| match outcome {
                Ok(()) => hooks.wp_mail_succeeded(&atts),
                Err(why) => hooks.wp_mail_failed(&atts, &why),
            });
        Box::new(tell)
    }

    /// `retrieve_password()`'s mail to `account` asked for from `address`,
    /// waited for, within the password reset limits.
    pub async fn retrieve_password(
        &self,
        mail: Mail,
        account: u64,
        address: Option<IpAddr>,
    ) -> bool {
        let kind = "retrieve_password";
        let allowed = self
            .resets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .allow(account, address, Instant::now());
        if let Err(limit) = allowed {
            log!(
                kind,
                &domain(&mail.to),
                &format!("not sent: {limit}"),
                Instant::now(),
            );
            return false;
        }
        self.wp_mail(mail, kind, true).await
    }

    /// Whether [`Mailer::retrieve_password`] would refuse a mail to
    /// `account` asked for from `address` now, over the password reset
    /// limits; counts nothing.
    pub fn reset_refused(&self, account: u64, address: Option<IpAddr>) -> bool {
        self.resets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .check(account, address, Instant::now())
            .is_err()
    }

    /// `wp_mail()`'s headers, filters and checks over `atts`: the message
    /// as hooks see it and as the relay takes it, else why it is refused.
    fn prepare(
        &self,
        atts: &Mail,
        kind: &str,
        values: bool,
    ) -> Result<(Outgoing, Message), &'static str> {
        let filtered = |value: Vec<u8>, filter: &Filter| {
            if values {
                filter(&*self.hooks, value)
            } else {
                value
            }
        };
        if breaks_line(&atts.subject) || breaks_line(&atts.to) {
            return Err("refused: a line break in the subject or recipient");
        }
        let headers = parse(&atts.headers, kind == EXTENSION)
            .ok_or("refused: a line break in the headers")?;
        if let [_, ..] = headers.dropped.as_slice() {
            eprintln!("mail {kind}: {} headers dropped", headers.dropped.len());
        }
        // The address is always `MAIL_FROM`'s: the filter sets nothing.
        let from = headers
            .from_email
            .unwrap_or_else(|| self.from.clone().into_bytes());
        let _ = filtered(from, &|hooks, value| hooks.wp_mail_from(value));
        let from_name = headers.from_name.unwrap_or_else(|| b"WordPress".to_vec());
        let from_name = filtered(from_name, &|hooks, value| hooks.wp_mail_from_name(value));
        let content_type = headers
            .content_type
            .unwrap_or_else(|| b"text/plain".to_vec());
        let content_type = filtered(content_type, &|hooks, value| {
            hooks.wp_mail_content_type(value)
        });
        let html = match &content_type[..] {
            b"text/plain" => false,
            b"text/html" => true,
            _ => return Err("refused: a content type other than text/plain or text/html"),
        };
        let charset = headers.charset.unwrap_or_else(|| b"UTF-8".to_vec());
        let charset = filtered(charset, &|hooks, value| hooks.wp_mail_charset(value));
        if !charset.eq_ignore_ascii_case(b"UTF-8") {
            return Err("refused: a charset other than UTF-8");
        }
        // One that is no address is left out, as `wp_mail()` goes on past
        // what PHPMailer refuses.
        let taken = |entry: &[u8]| recipient(entry).filter(|r| mailbox(r).is_some());
        let reply_to = headers.reply_to.iter().filter_map(|r| taken(r)).collect();
        let to = atts.to.split(|&b| b == b',').filter_map(taken).collect();
        if breaks_line(&from_name) {
            return Err("refused: a line break in the sender's name");
        }
        let out = Outgoing {
            from: self.from.clone(),
            from_name: text(&from_name),
            to,
            reply_to,
            unsubscribe: headers.unsubscribe,
            subject: text(&atts.subject),
            body: text(&atts.message),
            html,
            attachments: atts.attachments.clone(),
        };
        let id = self.built.fetch_add(1, Ordering::Relaxed);
        let at = self.from.rsplit_once('@').map_or("", |(_, domain)| domain);
        let id = format!("<{}.{id}@{at}>", now_nanos());
        let message = message(&out, &id).ok_or("refused: no address the parser takes")?;
        Ok((out, message))
    }

    /// A message refused or not sent: logged, `wp_mail_failed` told, false.
    fn failed(
        &self,
        atts: &Mail,
        fire: Fire,
        (kind, domain): (&str, &str),
        why: &str,
        started: Instant,
    ) -> bool {
        log!(kind, domain, why, started);
        if fire.message {
            blocking(|| self.hooks.wp_mail_failed(atts, why));
        }
        false
    }
}

/// The nanoseconds of the system clock, which make message IDs unique
/// across restarts.
fn now_nanos() -> u128 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.unwrap_or_default().as_nanos()
}

/// Bytes as text, as the library takes them.
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One address of `wp_mail()`'s list, `Name <address>` split as its
/// `/(.*)<(.+)>/` splits it, both trimmed; none unless UTF-8.
fn recipient(entry: &[u8]) -> Option<Recipient> {
    let open = entry.iter().rposition(|&b| b == b'<');
    let close = entry.iter().rposition(|&b| b == b'>');
    let (name, address) = match (open, close) {
        (Some(open), Some(close)) if close > open + 1 => {
            let name = entry.get(..open).unwrap_or_default();
            (name, entry.get(open + 1..close).unwrap_or_default())
        }
        _ => (&b""[..], entry),
    };
    let trimmed = |bytes: &[u8]| String::from_utf8(hyscribe_phpser::php_trim(bytes).to_vec()).ok();
    Some(Recipient {
        name: trimmed(name)?,
        address: trimmed(address)?,
    })
}

/// The domain of the first recipient of `to`, for the log, with nothing
/// but letters, digits, dots and hyphens.
fn domain(to: &[u8]) -> String {
    let first = to.split(|&b| b == b',').next().unwrap_or_default();
    let after = first
        .iter()
        .rposition(|&b| b == b'@')
        .map_or(&[][..], |at| first.get(at + 1..).unwrap_or_default());
    let kept = after
        .iter()
        .take_while(|b| b.is_ascii_alphanumeric() || b"-.".contains(b));
    kept.map(|&b| char::from(b)).collect()
}

/// The relay's task: each message in turn, those waited for first, at most
/// `limits.per_window` in a window; one whose waiting caller has given up is dropped. A waiting
/// caller tells the hooks of the outcome itself; for any other the hooks
/// of the request that mailed it are told by a task of their own, in order,
/// so a slow callback, or one that mails, never holds the relay's queue.
async fn work(
    (mut waited, mut others): (mpsc::Receiver<Job>, mpsc::Receiver<Job>),
    relay: Relay,
    limits: Limits,
) {
    let (outcomes, mut waiting) = mpsc::unbounded_channel::<(Told, Result<(), String>)>();
    tokio::spawn(async move {
        while let Some((told, outcome)) = waiting.recv().await {
            let _ = tokio::task::spawn_blocking(move || told(outcome)).await;
        }
    });
    let mut recent: VecDeque<Instant> = VecDeque::new();
    loop {
        if recent.len() >= limits.per_window
            && let Some(first) = recent.pop_front()
        {
            tokio::time::sleep_until(first + limits.window).await;
        }
        let job = tokio::select! {
            biased;
            Some(job) = waited.recv() => job,
            Some(job) = others.recv() => job,
            else => return,
        };
        let outcome = if job.done.as_ref().is_some_and(oneshot::Sender::is_closed) {
            Err("not sent in time".to_string())
        } else {
            recent.push_back(Instant::now());
            relay.deliver(&job.message).await
        };
        match &outcome {
            Ok(code) => log!(job.kind, &job.domain, &format!("sent, {code}"), job.queued),
            Err(why) => log!(
                job.kind,
                &job.domain,
                &format!("not sent: {why}"),
                job.queued,
            ),
        }
        let outcome = outcome.map(|_| ());
        if let Some(told) = job.told {
            let _ = outcomes.send((told, outcome.clone()));
        }
        if let Some(done) = job.done {
            let _ = done.send(outcome);
        }
    }
}

/// When each account and client address was last sent a password reset.
#[derive(Default)]
struct Resets {
    accounts: HashMap<u64, Vec<Instant>>,
    addresses: HashMap<IpAddr, Vec<Instant>>,
}

impl Resets {
    /// Whether a reset mail to `account` from `address` at `now` is within
    /// the limits, else the one it is over, named; counts nothing.
    fn check(
        &mut self,
        account: u64,
        address: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), &'static str> {
        prune(&mut self.accounts, now);
        prune(&mut self.addresses, now);
        if self.accounts.len() >= TRACKED || self.addresses.len() >= TRACKED {
            return Err("too many password resets in the hour to track");
        }
        if self.accounts.get(&account).map_or(0, Vec::len) >= PER_ACCOUNT {
            return Err("the account's limit of 3 password resets an hour");
        }
        let sent = |address| self.addresses.get(&counted_as(address)).map_or(0, Vec::len);
        if address.is_some_and(|address| sent(address) >= PER_ADDRESS) {
            return Err("the client address's limit of 10 password resets an hour");
        }
        Ok(())
    }

    /// Counts a reset mail to `account` from `address` at `now`, unless it
    /// is over a limit, which is named.
    fn allow(
        &mut self,
        account: u64,
        address: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), &'static str> {
        self.check(account, address, now)?;
        if let Some(address) = address {
            let times = self.addresses.entry(counted_as(address)).or_default();
            times.push(now);
        }
        self.accounts.entry(account).or_default().push(now);
        Ok(())
    }
}

/// `times` without the times over an hour before `now`, and without the
/// keys left with none.
fn prune<K>(times: &mut HashMap<K, Vec<Instant>>, now: Instant) {
    times.retain(|_, times| {
        times.retain(|&time| now.duration_since(time) < HOUR);
        !times.is_empty()
    });
}

#[cfg(test)]
mod tests;

/// A sender's filter of the hooks, called with the value it filters.
type Filter = dyn Fn(&dyn Hooks, Vec<u8>) -> Vec<u8>;

/// Runs the hooks' `work`, which may wait for an extension's host call, off
/// the async workers where the runtime has several, as the extension's own
/// calls are made.
fn blocking<R>(work: impl FnOnce() -> R) -> R {
    let several = tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if several {
        tokio::task::block_in_place(work)
    } else {
        work()
    }
}
