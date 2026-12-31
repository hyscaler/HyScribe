// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Ajax actions of the personal data screens against PHP
//! (`reference/privacy/golden.sh`), and what keeps an export to the person
//! who asked: whose data enters it, its name, where it is kept and who is
//! given it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::http::header;
use sqlx::{Connection as _, Row as _};

use super::*;
use crate::admin::tests::{SAVES, page_of, sha256};
use crate::login::LoginReads;
use crate::mail::tests::Recorder;
use crate::tests::PINNED_NOW;
use crate::tests::private_views::{execute, logged_in, site};
use crate::{Site, Uploads};

const FORM: &str = "application/x-www-form-urlencoded";

/// The budget that has a write fail where it begins.
const BEGIN_FAILS: usize = usize::MAX - 1;

/// `write` begun, after the writes the site lets run whole: failing where
/// it begins, or counting its statements against the site's budget.
pub(super) async fn limited<'w>(
    (budget, skip): &(AtomicUsize, AtomicUsize),
    write: Result<Write<'w>, hyscribe_db::DbError>,
) -> Result<Write<'w>, hyscribe_db::DbError> {
    let mut write = write.expect("a write begins");
    let left = budget.load(Ordering::Relaxed);
    if skip
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
        .is_ok()
    {
        return Ok(write);
    }
    if left == BEGIN_FAILS {
        write.fail_after(0);
        return Err(write.option_value("home").await.unwrap_err());
    }
    if left != usize::MAX {
        write.fail_after(left);
    }
    Ok(write)
}

/// The scratch database the test holds, as the golden script leaves the oracle's database.
async fn database() -> hyscribe_config::Database {
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    let loaded = hyscribe_testkit::writes::load_default_install(&db);
    loaded.await.unwrap();
    for sql in [
        include_str!("../../../../../reference/rest/users.sql"),
        include_str!("../../../../../reference/privacy/content.sql"),
    ] {
        execute(&db, sql).await;
    }
    db
}

/// The site over `db` that writes, its uploads in `dir` and its mails kept.
async fn writing(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
) -> (Arc<Site>, Arc<Recorder>) {
    let mails = Arc::new(Recorder::default());
    let writer = hyscribe_db::Writer::open(db, hyscribe_config::Mode::Primary).await;
    let site = Arc::into_inner(site(db, dir, "").await).unwrap();
    let limits = hyscribe_config::ImageLimits::default();
    let uploads = Uploads::new(dir.join("uploads"), 1 << 20, limits);
    let site = site.with_writer(writer.unwrap()).with_uploads(uploads);
    let off = hyscribe_config::Mail::default();
    let (site, _) = site.with_mail(&off, mails.clone());
    (Arc::new(site), mails)
}

/// `wp_create_nonce( $action )` at `now` for the user `cookie` logs in.
async fn nonce(site: &Arc<Site>, cookie: &str, action: String, now: i64) -> String {
    let (site, cookie) = (Arc::clone(site), cookie.to_string());
    let made = tokio::task::spawn_blocking(move || {
        let mut reads = LoginReads::new(&site, tokio::runtime::Handle::current(), now);
        let jar = crate::login::cookies([cookie.as_bytes()]);
        if let Some((user, token)) = reads.current_user(&jar, true) {
            reads.act_as(user, token);
        }
        hyscribe_admin::login::Site::nonce(&reads, &action)
    });
    made.await.unwrap()
}

/// `method` on `uri` with `cookie` and the form `form`, as served with
/// extensions.
async fn send(
    site: &Arc<Site>,
    method: &str,
    uri: &str,
    cookie: &str,
    form: Option<(&str, &str)>,
) -> Response {
    let request = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:8081")
        .header(header::COOKIE, cookie);
    let request = match form {
        Some((kind, _)) => request.header(header::CONTENT_TYPE, kind),
        None => request,
    };
    let body = form.map_or_else(String::new, |(_, body)| body.to_string());
    let request = request.body(axum::body::Body::from(body)).unwrap();
    let answer = tower::ServiceExt::oneshot(crate::live(Arc::clone(site)), request);
    answer.await.unwrap()
}

/// The status and body `admin-ajax` answers `body` with at `now`, its
/// `%nonce%` the user's for the action and request it names.
async fn asked(site: &Arc<Site>, cookie: &str, body: &str, now: i64) -> (u16, String) {
    let part = |name: &str| {
        let pairs = body.split('&').filter_map(|pair| pair.split_once('='));
        let mut found = pairs.filter(|(key, _)| *key == name);
        found.next().map_or("", |(_, value)| value)
    };
    let action = format!("{}-{}", part("action"), part("id"));
    let body = body.replace("%nonce%", &nonce(site, cookie, action, now).await);
    let sent = send(
        site,
        "POST",
        "/hs-admin/admin-ajax",
        cookie,
        Some((FORM, &body)),
    );
    let response = PINNED_NOW.scope(now, sent).await;
    let status = response.status().as_u16();
    (status, page_of(response).await)
}

/// The text of `sql`'s rows, a line each, sorted.
async fn rows(db: &hyscribe_config::Database, sql: &'static str) -> Vec<String> {
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let rows = sqlx::query(sql).fetch_all(&mut conn).await.unwrap();
    let text = |row: &sqlx::mysql::MySqlRow| {
        let line: Vec<u8> = row.try_get_unchecked(0).unwrap();
        String::from_utf8(line).unwrap()
    };
    let lines: Vec<String> = rows.iter().map(text).collect();
    let lines = masked(&lines.join("\n"));
    let mut lines: Vec<String> = lines.lines().map(str::to_string).collect();
    lines.sort();
    lines
}

/// `text` with the key of every export file `%key%`.
fn masked(text: &str) -> String {
    const NAME: &str = "wp-personal-data-file-";
    let mut parts = text.split(NAME);
    let mut out = parts.next().unwrap().to_string();
    for part in parts {
        let key = part.get(..32).filter(|_| part.get(32..36) == Some(".zip"));
        let random = key.is_some_and(|key| key.bytes().all(|b| b.is_ascii_alphanumeric()));
        out.push_str(NAME);
        if random {
            out.push_str("%key%");
        }
        out.push_str(part.get(if random { 32 } else { 0 }..).unwrap());
    }
    out
}

/// The lines of `ours` that `theirs` lacks, each after `mark`.
fn only(ours: &[String], theirs: &[String], mark: char) -> String {
    let mut left = theirs.to_vec();
    let mut out = String::new();
    for line in ours {
        match left.iter().position(|other| other == line) {
            Some(at) => drop(left.remove(at)),
            None => out.push_str(&format!("{mark}{line}\n")),
        }
    }
    out
}

/// The entries of the ZIP archive `bytes`, found from its directory, each
/// checked against its own header, size and checksum.
fn unzipped(bytes: &[u8]) -> Vec<(String, String)> {
    let number = |at: usize, len: usize| {
        let bytes = bytes.get(at..at + len).unwrap().iter().rev();
        bytes.fold(0usize, |n, b| n << 8 | usize::from(*b))
    };
    let end = bytes.len() - 22;
    assert_eq!(bytes.get(end..end + 8), Some(&b"PK\x05\x06\0\0\0\0"[..]));
    let (count, mut at) = (number(end + 8, 2), number(end + 16, 4));
    assert_eq!((number(end + 10, 2), number(end + 20, 2)), (count, 0));
    assert_eq!(at + number(end + 12, 4), end);
    let mut found = Vec::new();
    for _ in 0..count {
        assert_eq!(bytes.get(at..at + 6), Some(&b"PK\x01\x02\x14\x03"[..]));
        // The mode of a plain file, and the header the directory repeats.
        assert_eq!(number(at + 38, 4), 0o100_644 << 16);
        let local = number(at + 42, 4);
        assert_eq!(bytes.get(local..local + 4), Some(&b"PK\x03\x04"[..]));
        let shared = |from: usize| bytes.get(from..from + 26).unwrap();
        assert_eq!(shared(at + 6), shared(local + 4));
        assert_eq!((number(at + 10, 2), number(at + 14, 2)), (8, 0x21));
        let name = number(at + 28, 2);
        let named = |from: usize| bytes.get(from..from + name).unwrap().to_vec();
        assert_eq!(named(at + 46), named(local + 30));
        let data = local + 30 + name;
        let packed = bytes.get(data..data + number(at + 20, 4)).unwrap();
        let body = miniz_oxide::inflate::decompress_to_vec(packed).unwrap();
        assert_eq!(body.len(), number(at + 24, 4));
        assert_eq!(crc32fast::hash(&body) as usize, number(at + 16, 4));
        let text = |bytes| String::from_utf8(bytes).unwrap();
        found.push((text(named(at + 46)), text(body)));
        at += 46 + name;
    }
    assert_eq!(at, end);
    found
}

/// The exports folder as `reference/privacy/files.php` prints it, `seen`
/// the files it printed before.
fn files(dir: &std::path::Path, seen: &mut Vec<(String, Vec<u8>)>) -> String {
    let folder = dir.join("uploads/wp-personal-data-exports");
    let found = std::fs::read_dir(folder).into_iter().flatten();
    let mut found: Vec<(String, Vec<u8>)> = found
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, std::fs::read(entry.path()).unwrap())
        })
        .collect();
    found.sort();
    let mut names: Vec<String> = found.iter().map(|(name, _)| masked(name)).collect();
    names.sort();
    let mut out = format!("files|{}\n", names.join("|"));
    for file in &found {
        if seen.contains(file) {
            continue;
        }
        let (name, bytes) = file;
        if name == "index.php" {
            out.push_str(&format!("entry|index.php\n{}", text_of(bytes)));
            continue;
        }
        for (name, body) in unzipped(bytes) {
            let body = mask_on(&mask_on(&body, "\"On\",\"value\":\""), "On</th><td>");
            out.push_str(&format!("entry|{name}\n{body}\n"));
        }
    }
    *seen = found;
    out
}

/// `body` with the 19 characters after each `marker` `%now%`, as `files.php`
/// masks the report's time, in whatever zone the site is.
fn mask_on(body: &str, marker: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(at) = rest.find(marker) {
        let (head, tail) = rest.split_at(at + marker.len());
        out.push_str(head);
        let time = tail.get(..19).filter(|time| {
            time.bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b':' | b' '))
        });
        out.push_str(if time.is_some() { "%now%" } else { "" });
        rest = if time.is_some() {
            tail.get(19..).unwrap_or_default()
        } else {
            tail
        };
    }
    out.push_str(rest);
    out
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

/// A field of the golden: hex, or the hash of the hex of a long one.
fn golden_field(text: &str) -> String {
    let hex: String = text.bytes().map(|b| format!("{b:02x}")).collect();
    match hex.len() > 40_000 {
        true => format!("sha256:{}", sha256(&hex)),
        false => hex,
    }
}

/// Every request of `reference/privacy/cases.list`, in order: its answer,
/// the rows it changed, the mails it sent and the files it wrote are PHP's.
/// The second page of a long erasure alone does more than PHP's, which
/// skips the comments the first page left.
#[tokio::test(flavor = "multi_thread")]
async fn requests_are_carried_out_as_php_does() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let made = writing(&db, dir.path()).await;
    let golden = include_str!("../../../tests/golden/privacy.tsv");
    carried_out(&db, dir.path(), made, golden, "privacy").await;
    assert_eq!(golden.lines().count(), 55);
}

/// The same for `extension.list`, with the test extension's exporters and
/// erasers after core's: their pages, their place in the file, entries and
/// answers that are not as WordPress asks, and what they show in the admin.
#[tokio::test(flavor = "multi_thread")]
async fn an_extension_s_exporters_and_erasers_answer_as_php() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    execute(
        &db,
        "UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}'
           WHERE option_name = 'active_plugins';
         INSERT INTO wp_options (option_name, option_value, autoload)
           VALUES ('ext_hooks', 'personal', 'auto');",
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let plugins = crate::admin::saves::plugins::tests::approved();
    let (site, mails) = writing(&db, dir.path()).await;
    let site = Arc::into_inner(site).unwrap();
    let site = Arc::new(site.with_extensions(plugins.path(), plugins.path()));
    let golden = include_str!("../../../tests/golden/privacy-extension.tsv");
    let made = (site, mails);
    carried_out(&db, dir.path(), made, golden, "privacy-extension").await;
    assert_eq!(golden.lines().count(), 33);
}

/// `reference/privacy/gaps.php`: the export expiry its option gives and,
/// with its pages option, callbacks at 9 and 11 around core's on the page
/// filters.
#[derive(Default)]
struct Gaps {
    expiry: std::sync::atomic::AtomicI64,
    pages: std::sync::atomic::AtomicBool,
    reached: std::sync::Mutex<Vec<&'static str>>,
}

impl Gaps {
    fn page_hook(hook: &str) -> bool {
        hook == EXPORT_PAGE || hook == ERASURE_PAGE
    }

    fn pages(&self) -> bool {
        self.pages.load(Ordering::SeqCst)
    }
}

impl hyscribe_model::hooks::Dispatch for Gaps {
    fn attached(&self, hook: &str) -> bool {
        match hook {
            "wp_privacy_export_expiration" => self.expiry.load(Ordering::SeqCst) != 0,
            _ => Self::page_hook(hook) && self.pages(),
        }
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        Value::Int(self.expiry.load(Ordering::SeqCst))
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        if !Self::page_hook(hook) {
            return core(None, self.filter(hook, value, args));
        }
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut response = value;
        if let Value::Array(parts) = &mut response {
            let json = hyscribe_phpser::json_encode(&Value::Array(
                args.iter()
                    .enumerate()
                    .map(|(at, arg)| (Key::Int(at as i64), arg.clone()))
                    .collect(),
            ));
            parts.push((key("before"), Value::String(json.unwrap())));
        }
        let mut response = core(Some(10), response);
        if hyscribe_model::hooks::halted() {
            self.reached.lock().unwrap().push("halted");
            return core(None, response);
        }
        self.reached.lock().unwrap().push("after");
        if let Value::Array(parts) = &mut response {
            let names: Vec<String> = parts
                .iter()
                .map(|(name, _)| String::from_utf8_lossy(&name.to_php_string()).into_owned())
                .collect();
            parts.push((key("after"), Value::String(names.join(",").into_bytes())));
        }
        core(None, response)
    }
}

/// Every request of `reference/privacy/gaps.list`, in order: the lists over
/// requests that expired and the rows they change, an export mailed in a
/// zone of the site and under a changed expiry, and callbacks around core's
/// on the page filters, as PHP answers them.
#[tokio::test(flavor = "multi_thread")]
async fn the_gaps_are_answered_as_php_does() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let made = writing(&db, dir.path()).await;
    let golden = include_str!("../../../tests/golden/privacy-gaps.tsv");
    carried_out(&db, dir.path(), made, golden, "privacy-gaps").await;
}

/// What an admin page has of personal data, as `golden.sh` keeps it: the
/// counts of exporters and erasers, and the policy guide's sections but
/// core's.
fn page_parts(page: &str) -> String {
    const HEADING: &str = "<h4 class=\"privacy-settings-accordion-heading\">";
    let mut parts = Vec::new();
    for count in ["data-exporters-count=\"", "data-erasers-count=\""] {
        let found = page.split(count).skip(1);
        parts.extend(found.map(|rest| format!("{count}{}\"", rest.split('"').next().unwrap())));
    }
    let core = "privacy-settings-accordion-block-1\"";
    let sections = page
        .split(HEADING)
        .skip(1)
        .filter(|part| !part.contains(core));
    for section in sections {
        let Some((start, rest)) = section.split_once("</button>\n\t\t\t\t</div>") else {
            continue;
        };
        let last = rest.split_once("</div>").unwrap().0;
        parts.push(format!(
            "{HEADING}{start}</button>\n\t\t\t\t</div>{last}</div>"
        ));
    }
    parts.join("\n")
}

/// Every row of `golden`, the requests of `<name>.tsv`, in order, against
/// `made`'s site over `db`, its uploads in `dir`.
async fn carried_out(
    db: &hyscribe_config::Database,
    dir: &std::path::Path,
    (site, mails): (Arc<Site>, Arc<Recorder>),
    golden: &str,
    name: &str,
) {
    let mut jars = vec![("visitor", String::new())];
    for (who, login) in [
        ("administrator", "admin"),
        ("editor", "editor"),
        ("subscriber", "subscriber"),
        ("keeper", "keeper"),
    ] {
        jars.push((who, logged_in(&site, login).await));
    }
    let state = include_str!("../../../../../reference/privacy/state.sql");
    // PHP's long fields, when recorded here, to show where ours differ.
    let raw = std::fs::read_to_string(format!("../../target/pages/{name}.tsv")).unwrap_or_default();
    let gaps = Arc::new(Gaps::default());
    let dispatch: Option<Arc<dyn hyscribe_model::hooks::Dispatch>> =
        (name == "privacy-gaps").then(|| gaps.clone() as Arc<_>);
    let (mut before, mut seen) = (rows(db, state).await, Vec::new());
    let mut failures = Vec::new();
    let run = async {
        let mut skipped = 0;
        for (at, line) in golden.lines().enumerate() {
            let fields: Vec<&str> = line.split('\t').collect();
            if let [who @ ("!sql" | "!expiry" | "!pages"), _, arg] = fields[..] {
                match who {
                    "!sql" => {
                        execute(db, arg).await;
                        hyscribe_db::cache::flush(db);
                        before = rows(db, state).await;
                    }
                    "!expiry" => gaps.expiry.store(arg.parse().unwrap(), Ordering::SeqCst),
                    _ => gaps.pages.store(true, Ordering::SeqCst),
                }
                skipped += 1;
                continue;
            }
            let [who, flags, body, status, time, answer, did] = fields[..] else {
                panic!("{line}");
            };
            let now: i64 = time.parse().unwrap();
            let (_, cookie) = jars.iter().find(|(known, _)| *known == who).unwrap();
            if flags == "page" {
                // The list's view fails the requests that expired, as PHP's does.
                let uri = format!("/hs-admin/{}", body.replacen(".php", "", 1));
                let page = page_of(send(&site, "GET", &uri, cookie, None).await).await;
                let php = String::from_utf8(hyscribe_testkit::unhex(answer)).unwrap();
                assert_eq!(page_parts(&page), php, "{uri}: {page:.900}");
                if !did.is_empty() || name == "privacy-gaps" {
                    let after = rows(db, state).await;
                    let done = only(&before, &after, '-') + &only(&after, &before, '+');
                    let php = String::from_utf8(hyscribe_testkit::unhex(did)).unwrap();
                    let mut php: Vec<_> = php.lines().collect();
                    let mut done: Vec<_> = done.lines().collect();
                    php.sort();
                    done.sort();
                    assert_eq!(done, php, "{uri}");
                    before = after;
                }
                continue;
            }
            mails.fail(flags == "nomail");
            let (ours, page) = asked(&site, cookie, body, now).await;
            let after = rows(db, state).await;
            let mut done = only(&before, &after, '-') + &only(&after, &before, '+');
            for mail in mails.taken() {
                let fields = [&mail.to, &mail.subject, &mail.message].map(|field| text_of(field));
                done.push_str(&masked(&format!("mail|{}\n", fields.join("|"))));
            }
            done.push_str(&files(dir, &mut seen));
            before = after;
            if body.contains("id=7712&eraser=1&page=2") {
                let php = String::from_utf8(hyscribe_testkit::unhex(did)).unwrap();
                assert!(!php.contains("bulk|"), "PHP leaves the rest: {php}");
                assert!(done.contains("-bulk|Bulk|bulk@example.test|198.51.100.23|Bulk/1.0|3\n"));
                assert!(
                    done.contains("+bulk|Anonymous||198.51.100.0||503\n"),
                    "{done}"
                );
                assert!(page.contains("\"items_removed\":true"), "{page}");
                continue;
            }
            let fields = [
                ("status", ours.to_string(), status, 3),
                ("answer", golden_field(&masked(&page)), answer, 5),
                ("did", golden_field(&done), did, 6),
            ];
            for (name, ours, php, column) in fields {
                if ours == php {
                    continue;
                }
                let mut recorded = raw.lines().filter(|l| !l.starts_with('!'));
                let php = recorded
                    .nth(at - skipped)
                    .and_then(|l| l.split('\t').nth(column));
                let php = php.filter(|_| column > 3).map(hyscribe_testkit::unhex);
                let php = php.map(|php| String::from_utf8(php).unwrap());
                let shown = if name == "did" { &done } else { &page };
                let differ = php.map(|php| crate::tests::first_difference(&php, shown));
                failures.push(format!("{at} {who} {body} {name}: {ours:.200} {differ:?}"));
            }
        }
    };
    hyscribe_model::hooks::within(dispatch, run).await;
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The status of requests 7704 and 7712, pending and past the day a
/// confirmation key lasts.
const EXPIRED: &str = "SELECT CONCAT_WS('|', ID, post_status, post_password) FROM wp_posts \
                       WHERE ID IN (7704, 7712) ORDER BY ID";

/// The lists of requests mark the pending ones over a day old failed before
/// they show, as `_wp_personal_data_cleanup_requests()` does, for who may
/// see them and on a view of the list alone; a site that writes nothing
/// shows them as they are.
#[tokio::test(flavor = "multi_thread")]
async fn the_lists_fail_the_requests_that_expired_before_they_show() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let shadow = self::site(&db, dir.path(), "").await;
    let (site, _) = writing(&db, dir.path()).await;
    let (admin, editor) = (
        logged_in(&site, "admin").await,
        logged_in(&site, "editor").await,
    );
    let pending = ["7704|request-pending|key", "7712|request-pending|key"];
    assert_eq!(rows(&db, EXPIRED).await, pending);
    let get = async |path: &str, cookie: &str| {
        let sent = send(&site, "GET", path, cookie, None).await;
        let status = sent.status().as_u16();
        (status, page_of(sent).await)
    };
    // Who may not see the list, a form that is not a view and an
    // argument that is not ported leave them pending.
    for (path, cookie) in [
        ("/hs-admin/export-personal-data", &editor),
        ("/hs-admin/export-personal-data?action=delete", &admin),
        ("/hs-admin/erase-personal-data?action=delete", &admin),
    ] {
        let (status, _) = get(path, cookie).await;
        assert_ne!(status, 200, "{path}");
        assert_eq!(rows(&db, EXPIRED).await, pending, "{path}");
    }
    let posted = send(
        &site,
        "POST",
        "/hs-admin/export-personal-data",
        &admin,
        None,
    )
    .await;
    assert_ne!(posted.status().as_u16(), 200);
    assert_eq!(rows(&db, EXPIRED).await, pending);
    let sent = send(
        &shadow,
        "GET",
        "/hs-admin/erase-personal-data",
        &admin,
        None,
    )
    .await;
    assert_eq!(sent.status().as_u16(), 200);
    assert_eq!(rows(&db, EXPIRED).await, pending);
    let (status, page) = get("/hs-admin/erase-personal-data", &admin).await;
    assert_eq!(status, 200, "{page:.300}");
    let failed = ["7704|request-failed|", "7712|request-failed|"];
    assert_eq!(rows(&db, EXPIRED).await, failed);
    // The list then shows them failed.
    assert!(page.contains("Failed"), "{page:.300}");
    // The export screen cleans them as well.
    execute(&db, "UPDATE wp_posts SET post_status = 'request-pending', post_password = 'key', post_modified = '2020-01-01 00:00:00', post_modified_gmt = '2020-01-01 00:00:00' WHERE ID IN (7704, 7712)").await;
    let (status, _) = get("/hs-admin/export-personal-data", &admin).await;
    assert_eq!(status, 200);
    assert_eq!(rows(&db, EXPIRED).await, failed);
}

/// The date the export mail gives is the time in UTC whatever the site's
/// zone, as `date_i18n()` of a time that is its own offset reads it, and the
/// time the file is kept is `wp_privacy_export_expiration`'s.
#[tokio::test(flavor = "multi_thread")]
async fn the_export_mail_dates_the_deletion_as_date_i18n_does() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    // 23:00 UTC on 30 December 2026; the site's zone is 14 hours on.
    let now = 1_798_671_600;
    execute(
        &db,
        "UPDATE wp_options SET option_value = '14' WHERE option_name = 'gmt_offset'",
    )
    .await;
    let (site, mails) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let dated = async |expiration: Option<i64>| {
        let mut last = String::new();
        for exporter in 1..=3 {
            let body = format!(
                "action=wp-privacy-export-personal-data&id=7702&exporter={exporter}&page=1&sendAsEmail=true&security=%nonce%"
            );
            let asking = asked(&site, &admin, &body, now);
            let answers = [(
                "wp_privacy_export_expiration",
                Value::Int(expiration.unwrap_or(0)),
            )];
            let recorder = hyscribe_testkit::hooks::Recorder::new(&answers, &[]);
            let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
            let within = expiration.map(|_| dispatch);
            let (status, page) = hyscribe_model::hooks::within(within, asking).await;
            assert_eq!(status, 200, "{page}");
            assert!(page.starts_with("{\"success\":true"), "{page}");
            last = page;
        }
        let sent = mails.taken();
        assert_eq!(sent.len(), 1, "{last}");
        text_of(&sent[0].message)
    };
    let plain = dated(None).await;
    assert!(plain.contains("on January 2, 2027,"), "{plain}");
    let shorter = dated(Some(86_400)).await;
    assert!(shorter.contains("on December 31, 2026,"), "{shorter}");
}

/// The filters of a page of an exporter and of an eraser are given PHP's
/// arguments and what core's callback at 10 makes of what they answer: a
/// response that is no exporter's page passes untouched, and the answer is
/// what the page sends.
#[tokio::test(flavor = "multi_thread")]
async fn the_filters_of_a_page_see_it_and_may_replace_it() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let through = async |hook: &str, answer: Option<Value>, body: &str| {
        let answers: Vec<(&str, Value)> = answer.into_iter().map(|a| (hook, a)).collect();
        let recorder = hyscribe_testkit::hooks::Recorder::new(&answers, &[]);
        let dispatch: Arc<dyn hyscribe_model::hooks::Dispatch> = recorder.clone();
        let asking = asked(&site, &admin, body, crate::now());
        let (_, page) = hyscribe_model::hooks::within(Some(dispatch), asking).await;
        let fired: Vec<_> = recorder
            .fired()
            .into_iter()
            .filter(|f| f.0 == hook)
            .collect();
        (page, fired)
    };
    let export = "action=wp-privacy-export-personal-data&id=7701&exporter=1&page=1&sendAsEmail=true&security=%nonce%";
    let (page, fired) = through("wp_privacy_personal_data_export_page", None, export).await;
    assert!(
        page.starts_with("{\"success\":true,\"data\":{\"data\":["),
        "{page}"
    );
    let (response, args) = (&fired[0].1, &fired[0].2);
    assert_eq!(response.get_str("done"), Some(&Value::Bool(true)));
    let email = Value::String(b"subject@example.test".to_vec());
    let wanted = [Value::Int(1), email, Value::Int(1), Value::Int(7701)];
    assert_eq!(args[..4], wanted);
    assert_eq!(args[4], Value::Bool(true));
    assert_eq!(args[5], Value::String(b"wordpress-user".to_vec()));
    // An answer that is no page of an exporter is what the page sends.
    let strange = Value::Array(vec![(key("note"), Value::String(b"kept".to_vec()))]);
    let (page, _) = through(
        "wp_privacy_personal_data_export_page",
        Some(strange),
        export,
    )
    .await;
    assert_eq!(page, "{\"success\":true,\"data\":{\"note\":\"kept\"}}");
    let (page, _) = through(
        "wp_privacy_personal_data_export_page",
        Some(Value::Bool(false)),
        export,
    )
    .await;
    assert_eq!(page, "{\"success\":true,\"data\":false}");
    // A page whose data is no list is what the page sends.
    let flat = Value::Array(vec![
        (key("data"), Value::String(b"flat".to_vec())),
        (key("done"), Value::Bool(true)),
    ]);
    let (page, _) = through("wp_privacy_personal_data_export_page", Some(flat), export).await;
    assert_eq!(
        page,
        "{\"success\":true,\"data\":{\"data\":\"flat\",\"done\":true}}"
    );
    // The last page's URL takes the place of one the answer holds.
    let middle =
        "action=wp-privacy-export-personal-data&id=7701&exporter=2&page=1&security=%nonce%";
    asked(&site, &admin, middle, crate::now()).await;
    let last = "action=wp-privacy-export-personal-data&id=7701&exporter=3&page=1&security=%nonce%";
    let held = Value::Array(vec![
        (key("data"), Value::Array(vec![])),
        (key("done"), Value::Bool(true)),
        (key("url"), Value::String(b"held".to_vec())),
    ]);
    let (page, _) = through("wp_privacy_personal_data_export_page", Some(held), last).await;
    assert!(!page.contains("held"), "{page}");
    assert_eq!(page.matches("\"url\"").count(), 1, "{page}");
    // Core's callback follows an answer that is a page, as it does a
    // page of the exporter's own.
    let page = Value::Array(vec![
        (key("data"), Value::Array(vec![])),
        (key("done"), Value::Bool(false)),
        (key("extra"), Value::Int(1)),
    ]);
    let (page, _) = through("wp_privacy_personal_data_export_page", Some(page), export).await;
    assert_eq!(
        page,
        "{\"success\":true,\"data\":{\"data\":[],\"done\":false,\"extra\":1}}"
    );
    // An erasure is completed only by a page that says it is the last, and
    // only when its answer is one of an eraser's.
    let erase = "action=wp-privacy-erase-personal-data&id=7711&eraser=1&page=1&security=%nonce%";
    let status = "SELECT CONCAT_WS('|', post_status) FROM wp_posts WHERE ID = 7711";
    let hook = "wp_privacy_personal_data_erasure_page";
    let cut = Value::Array(vec![
        (key("items_removed"), Value::Bool(false)),
        (key("done"), Value::Bool(true)),
    ]);
    let (page, fired) = through(hook, Some(cut), erase).await;
    assert_eq!(
        page,
        "{\"success\":true,\"data\":{\"items_removed\":false,\"done\":true}}"
    );
    assert_eq!(rows(&db, status).await, ["request-confirmed"]);
    let args = &fired[0].2;
    assert_eq!(
        args[..3],
        [
            Value::Int(1),
            Value::String(b"subject@example.test".to_vec()),
            Value::Int(1)
        ]
    );
    assert_eq!(
        (&args[3], &args[4]),
        (
            &Value::Int(7711),
            &Value::String(b"wordpress-comments".to_vec())
        )
    );
    let (page, _) = through(hook, Some(Value::Bool(false)), erase).await;
    assert_eq!(page, "{\"success\":true,\"data\":false}");
    let note = Value::Array(vec![(key("done"), Value::Bool(true))]);
    let (_, _) = through(hook, Some(note), erase).await;
    assert_eq!(rows(&db, status).await, ["request-confirmed"]);
    let open = Value::Array(vec![
        (key("items_removed"), Value::Bool(false)),
        (key("items_retained"), Value::Bool(false)),
        (key("messages"), Value::Array(vec![])),
        (key("done"), Value::Bool(false)),
    ]);
    let (_, _) = through(hook, Some(open), erase).await;
    assert_eq!(rows(&db, status).await, ["request-confirmed"]);
    let (page, _) = through(hook, None, erase).await;
    assert!(page.contains("\"done\":true"), "{page}");
    assert_eq!(rows(&db, status).await, ["request-completed"]);
}

/// A user who may erase others' data but not delete users is refused the
/// erase list, and the requests stay as they are.
#[tokio::test(flavor = "multi_thread")]
async fn an_eraser_who_may_not_delete_users_leaves_the_requests_alone() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let caps = "UPDATE wp_usermeta SET meta_value = \
        'a:2:{s:4:\"read\";b:1;s:14:\"manage_options\";b:1;}' \
        WHERE user_id = 1 AND meta_key = 'wp_capabilities'";
    execute(&db, caps).await;
    hyscribe_db::cache::flush(&db);
    let admin = logged_in(&site, "admin").await;
    let sent = send(&site, "GET", "/hs-admin/erase-personal-data", &admin, None).await;
    let (status, page) = (sent.status().as_u16(), page_of(sent).await);
    assert_eq!(status, 500);
    assert!(
        page.contains("not allowed to erase personal data"),
        "{page:.300}"
    );
    let pending = ["7704|request-pending|key", "7712|request-pending|key"];
    assert_eq!(rows(&db, EXPIRED).await, pending);
}

/// A write that cannot be made stops the view before its list.
#[tokio::test(flavor = "multi_thread")]
async fn a_cleanup_that_fails_ends_the_view() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    execute(&db, "RENAME TABLE wp_posts TO wp_posts_kept").await;
    let sent = send(&site, "GET", "/hs-admin/export-personal-data", &admin, None).await;
    let page = page_of(sent).await;
    execute(&db, "RENAME TABLE wp_posts_kept TO wp_posts").await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page:.300}"
    );
}

/// A database that refuses the update marking an expired request failed
/// ends the view with the error page and leaves the requests as they were.
#[tokio::test(flavor = "multi_thread")]
async fn a_cleanup_the_database_refuses_leaves_the_requests_pending() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let pending = ["7704|request-pending|key", "7712|request-pending|key"];
    let view = async |path: &str| {
        let sent = send(&site, "GET", path, &admin, None).await;
        let status = sent.status().as_u16();
        (status, page_of(sent).await)
    };
    // A database that refuses the update marking a request failed.
    let trigger = "CREATE TRIGGER no_failing BEFORE UPDATE ON wp_posts FOR EACH ROW \
                   SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'";
    execute(&db, trigger).await;
    let (status, page) = view("/hs-admin/export-personal-data").await;
    execute(&db, "DROP TRIGGER no_failing").await;
    assert_eq!(status, 500);
    assert!(
        page.contains("Error establishing a database connection"),
        "{page:.300}"
    );
    assert_eq!(rows(&db, EXPIRED).await, pending);
}

/// The pages of the export of the request `id`, and the last one's answer.
async fn exported_to_the_end(site: &Arc<Site>, cookie: &str, id: u64) -> String {
    let mut last = String::new();
    for exporter in 1..=3 {
        let body = format!(
            "action=wp-privacy-export-personal-data&id={id}&exporter={exporter}&page=1&security=%nonce%"
        );
        let (status, page) = asked(site, cookie, &body, crate::now()).await;
        assert_eq!(status, 200, "{page}");
        assert!(page.starts_with("{\"success\":true"), "{page}");
        last = page;
    }
    last
}

/// The names in the exports folder but `index.php`.
fn exports(dir: &std::path::Path) -> Vec<String> {
    let folder = dir.join("uploads/wp-personal-data-exports");
    let found = std::fs::read_dir(folder).into_iter().flatten();
    let names = found.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    names.filter(|name| name != "index.php").collect()
}

/// An export's file is served at its URL, from no cache, and gone once it
/// is deleted; the folder shows nothing of what it holds; its name is
/// drawn anew for each request, and one a request holds that is not a
/// random one is not written to.
#[tokio::test(flavor = "multi_thread")]
async fn an_export_is_found_only_by_its_random_name() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let named = "INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES \
                 (7703, '_export_file_name', 'wp-personal-data-file-guess.zip')";
    execute(&db, named).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let site = Arc::into_inner(site).unwrap();
    let on = hyscribe_config::PageCache {
        on: true,
        ttl: 600,
        max_size: 1 << 20,
        cdn_ttl: Some(60),
    };
    let site = Arc::new(site.with_page_cache_in(dir.path(), on).unwrap());
    let admin = logged_in(&site, "admin").await;
    let mut names = Vec::new();
    for id in [7701, 7702, 7703] {
        let answer = exported_to_the_end(&site, &admin, id).await;
        let url = "http:\\/\\/127.0.0.1:8081\\/wp-content\\/uploads\\/wp-personal-data-exports\\/";
        let name = answer.split(url).nth(1).unwrap().trim_end_matches("\"}}");
        assert_eq!(masked(name), "wp-personal-data-file-%key%.zip");
        names.push(name.to_string());
    }
    let mut kept = exports(dir.path());
    kept.sort();
    names.sort();
    assert_eq!(kept, names);
    names.dedup();
    assert_eq!(names.len(), 3);
    let folder = "/wp-content/uploads/wp-personal-data-exports";
    for path in [folder.to_string(), format!("{folder}/")] {
        let response = send(&site, "GET", &path, "", None).await;
        assert_ne!(response.status(), StatusCode::OK, "{path}");
        let page = page_of(response).await;
        assert!(!page.contains("wp-personal-data-file"), "{page}");
    }
    let path = format!("{folder}/{}", names[0]);
    for _ in 0..2 {
        let response = send(&site, "GET", &path, "", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get("cdn-cache-control").is_none());
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment"
        );
    }
    let file = dir.path().join("uploads/wp-personal-data-exports");
    std::fs::remove_file(file.join(&names[0])).unwrap();
    let response = send(&site, "GET", &path, "", None).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// An address the database's collation takes for the person's own, such as
/// one with an accent, is another's: neither its comments nor its user are
/// exported, and its comments are not erased, however many come first.
#[tokio::test(flavor = "multi_thread")]
async fn another_person_s_data_never_enters_an_export() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let others = "UPDATE wp_comments SET comment_author_email = 'güest@example.test' \
                  WHERE comment_author_email = 'bulk@example.test'; \
                  UPDATE wp_users SET user_email = 'güest@example.test' WHERE ID = 706";
    execute(&db, others).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    exported_to_the_end(&site, &admin, 7702).await;
    let folder = dir.path().join("uploads/wp-personal-data-exports");
    let bytes = std::fs::read(folder.join(&exports(dir.path())[0])).unwrap();
    for (name, body) in unzipped(&bytes) {
        assert!(body.contains("A guest"), "{name} {body}");
        for other in ["güest", "Bulk", "bulk", "User ID", "/file"] {
            assert!(!body.contains(other), "{name} {body}");
        }
    }
    // The guest's comment first, then a page of the other address alone,
    // which ends the erasure instead of coming again.
    for (page, removed) in [(1, true), (2, false)] {
        let body = format!(
            "action=wp-privacy-erase-personal-data&id=7713&eraser=1&page={page}&security=%nonce%"
        );
        let (_, answer) = asked(&site, &admin, &body, crate::now()).await;
        let ours = format!(
            "{{\"success\":true,\"data\":{{\"items_removed\":{removed},\"items_retained\":false,\"messages\":[],\"done\":{}}}}}",
            !removed
        );
        assert_eq!(answer, ours);
    }
    let left = "SELECT CONCAT(COUNT(*), '') FROM wp_comments WHERE comment_author = 'Bulk'";
    assert_eq!(rows(&db, left).await, ["503"]);
}

/// HyScribe's own sessions of the person are in their export as
/// WordPress's are.
#[tokio::test(flavor = "multi_thread")]
async fn sessions_kept_here_are_exported() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let own = "UPDATE wp_posts SET post_title = 'keeper@example.test' WHERE ID = 7701";
    execute(&db, own).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let sessions = site.sessions.as_ref().unwrap();
    let origin = hyscribe_auth::sessions::Origin {
        ip: b"192.0.2.44",
        ua: b"Browser",
        login: crate::now(),
    };
    let token = sessions.create(707, crate::now() + 60, &origin).unwrap();
    let body = "action=wp-privacy-export-personal-data&id=7701&exporter=1&page=1&security=%nonce%";
    let (_, page) = asked(&site, &admin, body, crate::now()).await;
    assert!(page.contains("\"group_id\":\"session-tokens\""), "{page}");
    assert!(page.contains("{\"name\":\"IP\",\"value\":\"192.0.2.44\"}"));
    assert!(page.contains("{\"name\":\"User Agent\",\"value\":\"Browser\"}"));
    assert!(!page.contains(&token));
    // Starting the first page again replaces what the earlier run kept.
    let raw = "SELECT meta_value FROM wp_postmeta \
               WHERE post_id = 7701 AND meta_key = '_export_data_raw'";
    let kept = rows(&db, raw).await;
    assert_eq!(kept.len(), 1);
    let (status, _) = asked(&site, &admin, body, crate::now()).await;
    assert_eq!(status, 200);
    assert_eq!(rows(&db, raw).await, kept);
}

/// A site that writes nothing carries out no request, and one without an
/// uploads folder writes no export; a read that fails stops an export
/// before its file, with nothing of the page kept.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_carried_out_in_part() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let shadow = site(&db, dir.path(), "").await;
    let admin = logged_in(&shadow, "admin").await;
    let last = "action=wp-privacy-export-personal-data&id=7701&exporter=3&page=1&security=%nonce%";
    let erase = "action=wp-privacy-erase-personal-data&id=7711&eraser=1&page=1&security=%nonce%";
    for body in [last, erase] {
        let (status, page) = asked(&shadow, &admin, body, crate::now()).await;
        assert_eq!((status, page.as_str()), (403, READ_ONLY));
    }
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let bare = Arc::into_inner(shadow).unwrap();
    let bare = Arc::new(bare.with_writer(writer.unwrap()));
    let (_, page) = asked(&bare, &admin, last, crate::now()).await;
    assert_eq!(
        page,
        "{\"success\":false,\"data\":\"Unable to create personal data export folder.\"}"
    );
    let state = include_str!("../../../../../reference/privacy/state.sql");
    let (site, _) = writing(&db, dir.path()).await;
    let count = "SELECT CONCAT(COUNT(*), '') FROM wp_postmeta_kept";
    execute(&db, "DELETE FROM wp_postmeta WHERE post_id = 7701").await;
    let before = rows(&db, state).await;
    execute(&db, "RENAME TABLE wp_postmeta TO wp_postmeta_kept").await;
    let held = rows(&db, count).await;
    let (_, page) = asked(&site, &admin, last, crate::now()).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
    assert_eq!(rows(&db, count).await, held);
    execute(&db, "RENAME TABLE wp_postmeta_kept TO wp_postmeta").await;
    // An erasure whose comments cannot be read is not completed.
    execute(&db, "RENAME TABLE wp_comments TO wp_comments_kept").await;
    let (_, page) = asked(&site, &admin, erase, crate::now()).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
    execute(&db, "RENAME TABLE wp_comments_kept TO wp_comments").await;
    assert_eq!(rows(&db, state).await, before);
    // A read that fails through `Reads` stops an export before its page is kept.
    let pretty_sql = "UPDATE wp_options SET option_value = '/%category%/%postname%/' \
                      WHERE option_name = 'permalink_structure'";
    execute(&db, pretty_sql).await;
    let (pretty, _) = writing(&db, dir.path()).await;
    let step = "action=wp-privacy-export-personal-data&id=7701&exporter=2&page=1&security=%nonce%";
    let hide = "RENAME TABLE wp_term_relationships TO wp_term_relationships_kept";
    let show = "RENAME TABLE wp_term_relationships_kept TO wp_term_relationships";
    execute(&db, hide).await;
    let (_, page) = asked(&pretty, &admin, step, crate::now()).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
    execute(&db, show).await;
    assert_eq!(rows(&db, state).await, before);
    assert!(exports(dir.path()).is_empty());
}

/// A request carried out with each statement budget short of it failing
/// first: the page is an error that keeps nothing of its writes, and the
/// budget that succeeds does the work.
async fn carried_out_after_each_failure(
    site: &Arc<Site>,
    cookie: &str,
    body: &str,
    (now, whole): (i64, usize),
) {
    for budget in 0.. {
        site.write_budget.0.store(budget, Ordering::Relaxed);
        site.write_budget.1.store(whole, Ordering::Relaxed);
        let (_, page) = asked(site, cookie, body, now).await;
        if page.starts_with("{\"success\":true") {
            break;
        }
        assert!(
            page.contains("Error establishing a database connection"),
            "{page}"
        );
    }
    site.write_budget.0.store(usize::MAX, Ordering::Relaxed);
}

/// A request whose write, after `whole` that run, cannot begin: an error
/// page, with the writes before it kept.
async fn refused_at_begin(site: &Arc<Site>, cookie: &str, body: &str, (now, whole): (i64, usize)) {
    site.write_budget.0.store(BEGIN_FAILS, Ordering::Relaxed);
    site.write_budget.1.store(whole, Ordering::Relaxed);
    let (_, page) = asked(site, cookie, body, now).await;
    assert!(
        page.contains("Error establishing a database connection"),
        "{page}"
    );
    site.write_budget.0.store(usize::MAX, Ordering::Relaxed);
}

/// A write that fails stops the page it is on, at each of its statements:
/// an export's last page with its mail, and an erasure with its notice.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_write_stops_the_page() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, mails) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let pages = "action=wp-privacy-export-personal-data&id=7701&sendAsEmail=true&security=%nonce%";
    for exporter in 1..=2 {
        let (status, _) = asked(
            &site,
            &admin,
            &format!("{pages}&exporter={exporter}&page=1"),
            crate::now(),
        )
        .await;
        assert_eq!(status, 200);
    }
    let now = crate::now() + 3600;
    let last = format!("{pages}&exporter=3&page=1");
    for whole in [0, 1] {
        refused_at_begin(&site, &admin, &last, (now, whole)).await;
    }
    carried_out_after_each_failure(&site, &admin, &last, (now, 0)).await;
    let erase = "action=wp-privacy-erase-personal-data&id=7711&eraser=1&page=1&security=%nonce%";
    for whole in [0, 1] {
        refused_at_begin(&site, &admin, erase, (now, whole)).await;
    }
    carried_out_after_each_failure(&site, &admin, erase, (now, 0)).await;
    // The person's notice alone, after the comments and the completion.
    let told = "action=wp-privacy-erase-personal-data&id=7713&eraser=1&page=1&security=%nonce%";
    refused_at_begin(&site, &admin, told, (now, 2)).await;
    carried_out_after_each_failure(&site, &admin, told, (now, 2)).await;
    let completed = "SELECT CONCAT(post_id, post_status) FROM wp_postmeta m \
                     JOIN wp_posts p ON p.ID = m.post_id \
                     WHERE m.meta_key = '_wp_user_notified' AND post_id = 7711";
    assert_eq!(rows(&db, completed).await, ["7711request-completed"]);
    // What a save stores is dated by the request's clock.
    let at = "SELECT CONCAT(post_id, ':', meta_value) FROM wp_postmeta \
              WHERE meta_key = '_wp_user_request_completed_timestamp'";
    let stamped = [7701, 7711, 7713].map(|id| format!("{id}:{now}"));
    assert_eq!(rows(&db, at).await, stamped);
    assert!(mails.taken().len() >= 2);
}

/// What cannot be put in the export's file stops it: an address that is no
/// text, though a file of a person's with no URL is left out of their list.
#[tokio::test(flavor = "multi_thread")]
async fn an_export_that_cannot_be_encoded_is_not_written() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let more = "ALTER TABLE wp_postmeta MODIFY meta_value LONGBLOB; \
        INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_modified, post_modified_gmt, \
          post_content, post_title, post_excerpt, post_status, post_password, post_name, to_ping, pinged, \
          post_content_filtered, post_type, post_mime_type, guid, comment_status, ping_status) VALUES \
          (9001, 705, '2026-10-28 08:00:00', '2026-10-28 08:00:00', '2026-10-28 08:00:00', '2026-10-28 08:00:00', \
           '', 'no url', '', 'inherit', '', 'no-url', '', '', '', 'attachment', 'image/png', '', 'open', 'closed'), \
          (9002, 705, '2026-10-28 08:00:00', '2026-10-28 08:00:00', '2026-10-28 08:00:00', '2026-10-28 08:00:00', \
           '', 'not text', '', 'inherit', '', 'not-text', '', '', '', 'attachment', 'image/png', '', 'open', 'closed'); \
        INSERT INTO wp_postmeta (post_id, meta_key, meta_value) VALUES (9002, '_wp_attached_file', UNHEX('ff'))";
    execute(&db, more).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let mut last = String::new();
    for exporter in 1..=3 {
        let body = format!(
            "action=wp-privacy-export-personal-data&id=7701&exporter={exporter}&page=1&security=%nonce%"
        );
        last = asked(&site, &admin, &body, crate::now()).await.1;
    }
    assert_eq!(
        last,
        "{\"success\":false,\"data\":\"Unable to encode the personal data for export.\"}"
    );
    assert!(exports(dir.path()).is_empty());
    // The callbacks after core's stop are not run, as PHP's exit allows.
    let gaps = Arc::new(Gaps::default());
    gaps.pages.store(true, Ordering::SeqCst);
    let dispatch: Option<Arc<dyn hyscribe_model::hooks::Dispatch>> = Some(gaps.clone());
    let body = "action=wp-privacy-export-personal-data&id=7701&exporter=3&page=1&security=%nonce%";
    let ask = asked(&site, &admin, body, crate::now());
    let (_, answer) = hyscribe_model::hooks::within(dispatch, ask).await;
    assert!(answer.contains("Unable to encode"), "{answer}");
    assert_eq!(*gaps.reached.lock().unwrap(), ["halted"]);
}

/// The key a plugin files its exporter under is text in the error the screen
/// prints as markup.
#[test]
fn an_exporter_s_key_is_escaped() {
    let key = Key::String(b"<img src=x onerror=alert(1)>".to_vec());
    for entry in [Value::Null, Value::Array(Vec::new())] {
        let Err(Stop::Error(message)) = called(&key, &entry, 1, true) else {
            panic!("an entry that is no exporter");
        };
        assert!(
            message.contains("&lt;img src=x onerror=alert(1)&gt;"),
            "{message}"
        );
        assert!(!message.contains('<'), "{message}");
    }
}

/// An integer key of the exporters stays an integer for the filters.
#[test]
fn an_exporter_s_integer_key_stays_one() {
    assert_eq!(key_value(&Key::Int(3)), Value::Int(3));
    let key = Key::String(b"wordpress-user".to_vec());
    assert_eq!(key_value(&key), Value::String(b"wordpress-user".to_vec()));
}

/// wp-admin/includes/privacy-tools.php:73 and
/// class-wp-privacy-requests-table.php:228, in settings_errors() order.
fn form_notices(case: &str) -> String {
    let who = "username_or_email_for_privacy_request";
    let retry = "privacy_action_email_retry";
    let bulk = "bulk_action";
    let duplicate = "An incomplete personal data request for this email address already exists.";
    let messages = match case {
        "pending" => vec![(who, true, "Confirmation request initiated successfully.")],
        "duplicate" | "confirmed" => vec![(who, false, duplicate)],
        "login" => vec![(who, true, "Request added successfully.")],
        "unknown" => vec![(
            who,
            false,
            "Unable to add this request. A valid email address or username must be supplied.",
        )],
        "invalid" => vec![
            ("action_type", false, "Invalid personal data action."),
            (who, false, "Invalid action name."),
        ],
        "retry" => vec![(retry, true, "Confirmation request sent again successfully.")],
        "invalid-retry" => vec![(retry, false, "Invalid personal data request.")],
        "failed-retry" => vec![(
            retry,
            false,
            "Unable to send personal data export confirmation email.",
        )],
        "resend" => vec![
            (bulk, false, "1 confirmation request failed to resend."),
            (bulk, true, "2 confirmation requests re-sent successfully."),
        ],
        "failed-resend" => vec![(bulk, false, "2 confirmation requests failed to resend.")],
        "complete" => vec![(bulk, true, "1 request marked as complete.")],
        "complete-many" => vec![(bulk, true, "2 requests marked as complete.")],
        "complete-none" => vec![(bulk, true, "0 requests marked as complete.")],
        "delete" => vec![(bulk, true, "1 request deleted successfully.")],
        "delete-many" => vec![
            (bulk, false, "1 request failed to delete."),
            (bulk, true, "2 requests deleted successfully."),
        ],
        _ => panic!("{case}"),
    };
    messages.into_iter().map(|(code, success, message)| {
        let kind = if success { "success" } else { "error" };
        format!("<div class=\"notice notice-{kind} is-dismissible settings-error\" id=\"setting-error-{code}\"><p><strong>{message}</strong></p></div>")
    }).collect()
}

/// The list after the save, including the rows just added, changed or removed.
fn form_rows(page: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for row in page.split("<tr id=\"request-").skip(1) {
        let status = row
            .split_once("class=\"status-")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        let mailto = row.split_once("<a href=\"mailto:").unwrap().1;
        let email = mailto
            .split_once("\">")
            .unwrap()
            .1
            .split_once("</a>")
            .unwrap()
            .0;
        rows.push(format!("{status}:{email}"));
    }
    rows.sort();
    rows
}

/// Each confirmation carries the new key, never its hash. wp-includes/user.php:4943,5100.
async fn check_link(writer: &Writer, mail: &hyscribe_mail::Mail) {
    let body = std::str::from_utf8(&mail.message).unwrap();
    let link = body
        .split_once("/wp-login.php?action=confirmaction&request_id=")
        .unwrap()
        .1;
    let (id, rest) = link.split_once("&confirm_key=").unwrap();
    let key = rest.lines().next().unwrap();
    assert_eq!(key.len(), 20);
    assert!(key.bytes().all(|b| b.is_ascii_alphanumeric()));
    let mut write = writer.begin().await.unwrap();
    let row = write.post(id.parse().unwrap()).await.unwrap().unwrap();
    assert_eq!(row.status, "request-pending");
    assert_eq!(row.title, mail.to);
    assert_eq!(
        row.password,
        hyscribe_auth::wp_fast_hash(key.as_bytes()).as_bytes()
    );
    let description = match row.name.as_slice() {
        b"export_personal_data" => "Export Personal Data",
        b"remove_personal_data" => "Erase Personal Data",
        _ => panic!("unknown action"),
    };
    assert_eq!(
        mail.subject,
        format!("[HyScribe Default Install] Confirm Action: {description}").as_bytes()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn privacy_forms_match_php() {
    let _saves = SAVES.lock().await;
    let db = hyscribe_config::Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    execute(
        &db,
        include_str!("../../../../../reference/privacy-requests/content.sql"),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let (site, mails) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let add = nonce(&site, &admin, "personal-data-request".into(), crate::now()).await;
    let bulk = nonce(&site, &admin, "bulk-privacy_requests".into(), crate::now()).await;
    let list = include_str!("../../../../../reference/privacy-requests/forms.list");
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/privacy-forms.tsv");
    let recorded = path
        .exists()
        .then(|| std::fs::read_to_string(path).unwrap());
    let mut screens = Vec::new();
    for line in list.lines().filter(|line| !line.starts_with('#')) {
        let parts: Vec<_> = line.split_whitespace().collect();
        let [case, screen, method, form, fields] = parts[..] else {
            panic!("{line}")
        };
        mails.fail(case.starts_with("failed-"));
        let token = if form == "add" { &add } else { &bulk };
        let body = format!("{fields}&_wpnonce={token}");
        let mut uri = format!("/hs-admin/{screen}-personal-data");
        let form = if method == "GET" {
            uri.push('?');
            uri.push_str(&body);
            None
        } else {
            Some((FORM, body.as_str()))
        };
        let response = send(&site, method, &uri, &admin, form).await;
        assert_eq!(response.status().as_u16(), 200, "{case}");
        let page = page_of(response).await;
        let notices = page
            .split_once("<hr class=\"wp-header-end\" />")
            .unwrap()
            .1
            .split_once("<form action=")
            .unwrap()
            .0
            .trim();
        assert_eq!(notices, form_notices(case), "{case}");
        let rows = form_rows(&page);
        let visible = |value: &str| rows.iter().any(|row| row == value);
        match case {
            "pending" | "duplicate" => assert!(visible("request-pending:visitor@example.test")),
            "login" | "confirmed" => {
                assert!(visible("request-confirmed:admin@default-install.test"))
            }
            "retry" => assert!(visible("request-pending:failed@example.test")),
            "failed-retry" => assert!(visible("request-pending:erase-failed@example.test")),
            "resend" => assert!(visible("request-pending:done@example.test")),
            "complete" => assert!(visible("request-completed:pending@example.test")),
            "complete-many" => assert!(visible("request-completed:erase-confirmed@example.test")),
            "delete" => assert!(!visible("request-completed:pending@example.test")),
            "delete-many" => assert!(!visible("request-completed:erase-confirmed@example.test")),
            _ => assert!(!rows.is_empty()),
        }
        let sent = mails.taken();
        let count = match case {
            "pending" | "retry" | "failed-retry" => 1,
            "resend" | "failed-resend" => 2,
            _ => 0,
        };
        assert_eq!(sent.len(), count, "{case}");
        for mail in sent {
            check_link(site.writer.as_ref().unwrap(), &mail).await;
        }
        let hex = golden_field(notices);
        screens.push(format!("{case}\t{hex}\t{}", rows.join(",")));
    }
    assert_eq!(screens.len(), 16);
    if let Some(php) = recorded {
        assert_eq!(screens, php.lines().collect::<Vec<_>>());
    }
    let stored = "SELECT CONCAT_WS('|', post_author, post_title, post_name, post_content, post_status, comment_status, ping_status, LENGTH(post_password)) FROM wp_posts WHERE ID > 874 AND post_type = 'user_request'";
    assert_eq!(
        rows(&db, stored).await,
        [
            "0|visitor@example.test|export_personal_data|[]|request-pending|closed|closed|49",
            "1|admin@default-install.test|remove_personal_data|[]|request-confirmed|closed|closed|0"
        ]
    );
    let meta = "SELECT CONCAT_WS('|', post_id, meta_key) FROM wp_postmeta WHERE post_id IN (861, 871, 872) OR post_id > 874";
    assert_eq!(rows(&db, meta).await, Vec::<String>::new());
}

/// wp-admin/export-personal-data.php runs the form, cleanup, then the
/// table. An expired duplicate blocks the first submission only.
#[tokio::test(flavor = "multi_thread")]
async fn privacy_checks_and_cleanup_surround_the_form() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, mails) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let shadow = self::site(&db, dir.path(), "").await;
    let path = "/hs-admin/export-personal-data";
    let add = nonce(&site, &admin, "personal-data-request".into(), crate::now()).await;
    let bulk = nonce(&site, &admin, "bulk-privacy_requests".into(), crate::now()).await;
    let fields = "action=add_export_personal_data_request&type_of_action=export_personal_data&username_or_email_for_privacy_request=bulk&send_confirmation_email=0";
    let body = format!("{fields}&_wpnonce={add}");
    let refused = send(&site, "POST", path, &admin, Some((FORM, fields))).await;
    assert_eq!(refused.status().as_u16(), 403);
    let refused = send(&shadow, "POST", path, &admin, Some((FORM, &body))).await;
    assert_eq!(refused.status().as_u16(), 501);
    let pending = ["7704|request-pending|key", "7712|request-pending|key"];
    assert_eq!(rows(&db, EXPIRED).await, pending);
    let post = async |body: &str| {
        let response = send(&site, "POST", path, &admin, Some((FORM, body))).await;
        assert_eq!(response.status().as_u16(), 200);
        page_of(response).await
    };
    let page = post(&body).await;
    assert!(page.contains(&form_notices("duplicate")));
    assert_eq!(
        rows(&db, EXPIRED).await,
        ["7704|request-failed|", "7712|request-failed|"]
    );
    assert!(mails.taken().is_empty());
    mails.fail(true);
    let page = post(&body).await;
    assert!(page.contains(&form_notices("pending")));
    assert_eq!(mails.taken().len(), 1);
    mails.fail(false);
    let retry = format!(
        "privacy_action_email_retry[7704]=&request_id=7704,7704,1&action=complete&_wpnonce={bulk}"
    );
    let page = post(&retry).await;
    assert!(page.contains(&(form_notices("retry") + &form_notices("complete"))));
    let sent = mails.taken();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].to, b"bulk@example.test");
    let complete = "SELECT CONCAT_WS('|', post_status, LENGTH(post_password), meta_key) FROM wp_posts JOIN wp_postmeta ON post_id=ID WHERE ID=7704";
    assert_eq!(
        rows(&db, complete).await,
        ["request-completed|49|_wp_user_request_completed_timestamp"]
    );
    let page = post(&format!("action=delete&request_id=1,99999&_wpnonce={bulk}")).await;
    assert!(page.contains("2 requests failed to delete."));
    assert!(!page.contains("deleted successfully."));
    assert_eq!(
        rows(&db, "SELECT post_type FROM wp_posts WHERE ID = 1").await,
        ["post"]
    );
    let page = post(&format!(
        "action=complete&filter_action=1&request_id=7701&_wpnonce={bulk}"
    ))
    .await;
    assert!(!page.contains("setting-error-bulk_action"));
    assert!(page.contains("id=\"request-7701\" class=\"status-request-confirmed\""));
    let page = post(&format!(
        "action=add_export_personal_data_request&_wpnonce={add}"
    ))
    .await;
    assert_eq!(page.matches("Invalid personal data action.").count(), 2);
    assert!(page.contains(&form_notices("unknown")));
    let page = post(&format!(
        "action=add_export_personal_data_request&type_of_action=export_personal_data&_wpnonce={add}"
    ))
    .await;
    assert_eq!(page.matches("Invalid personal data action.").count(), 1);
    let page = post(&format!("action=add_export_personal_data_request&username_or_email_for_privacy_request=a%40example.test&_wpnonce={add}")).await;
    assert_eq!(page.matches("Invalid personal data action.").count(), 2);
    assert!(page.contains("Invalid action name."));
    assert!(mails.taken().is_empty());
}

/// The key and a later cleanup write commit together, or no mail leaves.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_cleanup_discards_the_confirmation_mail() {
    let _saves = SAVES.lock().await;
    let db = database().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, mails) = writing(&db, dir.path()).await;
    let admin = logged_in(&site, "admin").await;
    let add = nonce(&site, &admin, "personal-data-request".into(), crate::now()).await;
    let body = format!(
        "action=add_export_personal_data_request&type_of_action=export_personal_data&username_or_email_for_privacy_request=rollback%40example.test&send_confirmation_email=1&_wpnonce={add}"
    );
    execute(&db, "CREATE TRIGGER stop_cleanup BEFORE UPDATE ON wp_posts FOR EACH ROW BEGIN IF NEW.post_status = 'request-failed' THEN SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'refused'; END IF; END").await;
    let response = send(
        &site,
        "POST",
        "/hs-admin/export-personal-data",
        &admin,
        Some((FORM, &body)),
    )
    .await;
    execute(&db, "DROP TRIGGER stop_cleanup").await;
    assert_eq!(response.status().as_u16(), 500);
    assert!(mails.taken().is_empty());
    assert!(
        rows(
            &db,
            "SELECT post_title FROM wp_posts WHERE post_title = 'rollback@example.test'"
        )
        .await
        .is_empty()
    );
}
