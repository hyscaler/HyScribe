// SPDX-License-Identifier: AGPL-3.0-or-later

//! Personal data requests carried out (`wp-admin/includes/ajax-actions.php`
//! and `privacy-tools.php`): the Ajax actions the Export and Erase Personal
//! Data screens send, one page of one exporter or eraser a request. The
//! last page of an export writes its file, then gives its URL or mails it
//! to the person; the last page of an erasure completes the request and
//! tells them. `hyscribe_admin::actions` checks the capabilities and the
//! nonce before. A read or write that fails stops the page before the file
//! is written or the request is completed.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::Asked;
use hyscribe_admin::tools::personal_data::{
    About, ERASERS, EXPORTERS, datum, erasers, exporters, grouped, list, pair, report,
};
use hyscribe_db::{Meta, Write, Writer};
use hyscribe_kses::{esc_html, esc_url};
use hyscribe_model::UserField;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters, apply_filters_among_untyped_with, do_action, personal_data,
};
use hyscribe_model::{CommentOrder, CommentQuery, CommentRow, OrderBy, PostQuery};
use hyscribe_phpser::{Key, Maybe, Value, json_encode, lookup, maybe_unserialize, php_trim};
use hyscribe_render::attachment::{attachment_url, upload_baseurl};
use hyscribe_render::date::{Zone, format_unix};
use hyscribe_render::formatting::is_email;
use hyscribe_render::kses::wp_kses_data;
use hyscribe_write::posts::Context;
use hyscribe_write::privacy;

use super::saves::Acting;
use super::{Admin, HTML, JSON, READ_ONLY, ajax_text, failed, object, text};

/// The comments a page of core's exporter and eraser takes.
const COMMENTS: u64 = 500;

/// The attachments a page of core's exporter takes.
const ATTACHMENTS: u32 = 50;

/// How long an export file is kept by default, in seconds (`DAY_IN_SECONDS`
/// thrice).
const KEPT: i64 = 3 * 86_400;

/// Why a page stops.
enum Stop {
    /// `wp_send_json_error()`'s message.
    Error(String),
    /// A read or write that failed.
    Failed(hyscribe_write::Error),
}

impl From<&str> for Stop {
    fn from(message: &str) -> Stop {
        Stop::Error(message.into())
    }
}

/// A page of an exporter: its items, and whether it was the last.
struct Exported {
    data: Value,
    done: Value,
}

impl Exported {
    fn new(data: Vec<Value>, done: bool) -> Exported {
        Exported {
            data: list(data),
            done: Value::Bool(done),
        }
    }
}

/// A page of an eraser, as it answers.
struct Erased {
    removed: Value,
    retained: Value,
    messages: Value,
    done: Value,
}

/// What the action asks for once checked: the request, its address, the
/// exporter or eraser by its place from 1, and the page.
struct Turn {
    request: u64,
    /// The request's `post_status`.
    status: String,
    email: Vec<u8>,
    index: usize,
    page: u64,
    called: Called,
    /// The key of the exporter or eraser in its list, `$exporter_key`.
    key: Value,
    /// Whether it is the last of the list.
    last: bool,
}

/// An exporter or eraser as its list holds it.
struct Called {
    name: String,
    callback: Vec<u8>,
}

/// `wp_send_json_success( $data )`, or `wp_send_json_error( $data )`.
fn json(success: bool, data: Value) -> Response {
    let answer = object(vec![("success", Value::Bool(success)), ("data", data)]);
    let answer = json_encode(&answer).unwrap_or_default();
    ajax_text(StatusCode::OK, JSON, answer)
}

/// `outcome` as the action answers it.
fn answered(admin: &Admin, outcome: Result<Value, Stop>) -> Response {
    match outcome {
        Ok(data) => json(true, data),
        Err(Stop::Error(message)) => json(false, text(message)),
        Err(Stop::Failed(err)) => failed(admin, err),
    }
}

/// `wp_ajax_wp_privacy_export_personal_data()` past its nonce.
pub(super) fn export(admin: &Admin, asked: &Asked) -> Response {
    match &admin.site.writer {
        Some(writer) => answered(admin, export_page(admin, writer, asked)),
        None => ajax_text(StatusCode::FORBIDDEN, HTML, READ_ONLY.into()),
    }
}

/// `wp_ajax_wp_privacy_erase_personal_data()` past its nonce.
pub(super) fn erase(admin: &Admin, asked: &Asked) -> Response {
    match &admin.site.writer {
        Some(writer) => answered(admin, erase_page(admin, writer, asked)),
        None => ajax_text(StatusCode::FORBIDDEN, HTML, READ_ONLY.into()),
    }
}

/// The checks of both actions after the nonce: a request of `action` whose
/// address is one, then the places `field` and `page` name, the first in
/// the exporters or erasers.
fn turn(admin: &Admin, asked: &Asked, (action, field): (&str, &str)) -> Result<Turn, Stop> {
    let export = field == "exporter";
    let id = asked.post("id").map_or(0, Value::to_int).unsigned_abs();
    let reads = &admin.reads.reads;
    let request = reads.wait(admin.site.db.post(id));
    let request = request
        .filter(|post| post.post_type == "user_request" && post.name == action.as_bytes())
        .ok_or("Invalid request type.")?;
    let (email, status) = (request.title, request.status);
    if !is_email(&email) {
        return Err(Stop::from(match export {
            true => "A valid email address must be given.",
            false => "Invalid email address in request.",
        }));
    }
    let index = asked.post(field).ok_or(match export {
        true => "Missing exporter index.",
        false => "Missing eraser index.",
    })?;
    let page = asked.post("page").ok_or("Missing page index.")?;
    let (index, page) = (index.to_int(), page.to_int());
    let index = usize::try_from(index).unwrap_or_default();
    if index < 1 {
        return Err(Stop::from(match export {
            true => "Exporter index cannot be negative.",
            false => "Eraser index cannot be less than one.",
        }));
    }
    let all = match export {
        true => exporters(),
        false => erasers(),
    };
    let Some((key, entry)) = all.get(index - 1) else {
        return Err(Stop::from(match export {
            true => "Exporter index is out of range.",
            false => "Eraser index is out of range.",
        }));
    };
    let page = u64::try_from(page).unwrap_or_default();
    if page < 1 {
        return Err(Stop::from("Page index cannot be less than one."));
    }
    Ok(Turn {
        request: id,
        status,
        email,
        index,
        page,
        called: called(key, entry, index, export)?,
        key: key_value(key),
        last: index == all.len(),
    })
}

/// The key of a list's entry as PHP hands it to a filter: an integer stays one.
fn key_value(key: &Key) -> Value {
    match key {
        Key::Int(n) => Value::Int(*n),
        Key::String(text) => Value::String(text.clone()),
    }
}

/// The `entry` of the list at `key`, the `index`th, once it is one.
fn called(key: &Key, entry: &Value, index: usize, export: bool) -> Result<Called, Stop> {
    // The screen prints an error as markup, which WordPress leaves to the key.
    let key = esc_html(&key.to_php_string());
    let stop = |message: String| Err(Stop::Error(message));
    if entry.as_array().is_none() {
        return stop(match export {
            true => format!("Expected an array describing the exporter at index {key}."),
            false => format!("Expected an array describing the eraser at index {index}."),
        });
    }
    let name = entry.get_str(match export {
        true => "exporter_friendly_name",
        false => "eraser_friendly_name",
    });
    let Some(name) = name else {
        return stop(match export {
            true => format!("Exporter array at index {key} does not include a friendly name."),
            false => format!("Eraser array at index {index} does not include a friendly name."),
        });
    };
    let name = esc_html(&name.to_php_string());
    match entry.get_str("callback") {
        Some(callback) => Ok(Called {
            callback: callback.to_php_string(),
            name,
        }),
        None => stop(match export {
            true => format!("Exporter does not include a callback: {name}."),
            false => format!("Eraser does not include a callback: {name}."),
        }),
    }
}

/// `call_user_func( $callback, $email_address, $page )` of an extension's,
/// one of the filter `list`.
fn answer_of(list: &str, turn: &Turn) -> Option<Value> {
    let callback = String::from_utf8_lossy(&turn.called.callback);
    let page = Value::Int(turn.page.try_into().unwrap_or(i64::MAX));
    personal_data(list, &callback, [text(turn.email.as_slice()), page])
}

/// The page `turn` asks of its exporter.
fn exported(admin: &Admin, turn: &Turn) -> Result<Exported, Stop> {
    match turn.called.callback.as_slice() {
        b"wp_user_personal_data_exporter" => return Ok(user(admin, &turn.email)),
        b"wp_comments_personal_data_exporter" => return Ok(comments(admin, turn)),
        b"wp_media_personal_data_exporter" => return Ok(media(admin, turn)),
        _ => {}
    }
    let name = &turn.called.name;
    let stop = |message: String| Stop::Error(message);
    let page = answer_of(EXPORTERS, turn).ok_or_else(|| {
        stop(format!(
            "Exporter callback is not a valid callback: {name}."
        ))
    })?;
    let expected = |what: &str| stop(format!("Expected {what} from exporter: {name}."));
    if page.as_array().is_none() {
        return Err(expected("response as an array"));
    }
    let data = page.get_str("data");
    let data = data.ok_or_else(|| expected("data in response array"))?;
    if data.as_array().is_none() {
        return Err(expected("data array in response array"));
    }
    let done = page.get_str("done");
    Ok(Exported {
        data: data.clone(),
        done: done
            .ok_or_else(|| expected("done (boolean) in response array"))?
            .clone(),
    })
}

/// The filter of a page of an exporter, which core's callback at 10 turns
/// into the export file.
const EXPORT_PAGE: &str = "wp_privacy_personal_data_export_page";

/// The filter of a page of an eraser, which core's callback at 10 completes
/// the request by.
const ERASURE_PAGE: &str = "wp_privacy_personal_data_erasure_page";

/// `$response` as the filter of `hook` is given it with core's callback at
/// 10 among the extensions' callbacks: the arguments after the response are
/// the places, address and page of `turn` (`$send_as_email` after them for an
/// export). A stop of `core` ends the page, as `wp_send_json_error()` does.
fn filtered(
    hook: &str,
    response: Value,
    (turn, mail): (&Turn, Option<bool>),
    core: impl FnOnce(Value) -> Result<Value, Stop>,
) -> Result<Value, Stop> {
    let stopped = std::cell::RefCell::new(None);
    let run = |response: Value| match core(response.clone()) {
        Ok(response) => response,
        Err(stop) => {
            *stopped.borrow_mut() = Some(stop);
            hyscribe_model::hooks::halt();
            response
        }
    };
    let index = i64::try_from(turn.index).unwrap_or(i64::MAX);
    let page = i64::try_from(turn.page).unwrap_or(i64::MAX);
    let args = || {
        let mut args = vec![
            Value::Int(index),
            text(turn.email.as_slice()),
            Value::Int(page),
            Value::Int(i64::try_from(turn.request).unwrap_or(i64::MAX)),
        ];
        args.extend(mail.map(Value::Bool));
        args.push(turn.key.clone());
        args
    };
    let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(run))];
    let answer = apply_filters_among_untyped_with(hook, response, args, core);
    let _ = hyscribe_model::hooks::halted();
    stopped.into_inner().map_or(Ok(answer), Err)
}

fn export_page(admin: &Admin, writer: &Writer, asked: &Asked) -> Result<Value, Stop> {
    let turn = turn(admin, asked, ("export_personal_data", "exporter"))?;
    let page = exported(admin, &turn)?;
    read(admin)?;
    let mail = asked.post("sendAsEmail").and_then(Value::as_bytes) == Some(b"true");
    let response = object(vec![("data", page.data), ("done", page.done)]);
    let core = |response| process_export(admin, writer, (&turn, mail), response);
    filtered(EXPORT_PAGE, response, (&turn, Some(mail)), core)
}

/// `wp_privacy_process_personal_data_export_page()`: `response` as it is for
/// one that is not an exporter's page, else the file written at the last page
/// and mailed or its URL added.
fn process_export(
    admin: &Admin,
    writer: &Writer,
    (turn, mail): (&Turn, bool),
    response: Value,
) -> Result<Value, Stop> {
    let Value::Array(mut entries) = response else {
        return Ok(response);
    };
    let found = (lookup(&entries, "done"), lookup(&entries, "data"));
    let (Some(done), Some(data)) = found else {
        return Ok(Value::Array(entries));
    };
    let Some(given) = data.as_array() else {
        return Ok(Value::Array(entries));
    };
    let first = turn.index == 1 && turn.page == 1;
    let last = turn.last && !done.is_empty();
    let given = given.to_vec();
    let id = turn.request;
    let kept = written(admin, writer, async |write| {
        let raw = privacy::add_export_page(write, id, (first, last), given).await?;
        Ok(match raw {
            None => None,
            Some(raw) => Some((raw, privacy::export_file_name(write, id, fresh_name).await?)),
        })
    })?;
    let Some((raw, name)) = kept else {
        return Ok(Value::Array(entries));
    };
    write_file(admin, turn, &raw, &name)?;
    let url = export_url(admin, &name);
    if mail {
        send_export(admin, writer, turn, &url)?;
    } else {
        let key = Key::String(b"url".to_vec());
        match entries.iter_mut().find(|(known, _)| *known == key) {
            Some(entry) => entry.1 = text(url),
            None => entries.push((key, text(url))),
        }
    }
    Ok(Value::Array(entries))
}

/// Whether every read of the page so far was answered.
fn read(admin: &Admin) -> Result<(), Stop> {
    match admin.reads.reads.met_error() {
        true => Err(Stop::from("Unable to read the personal data.")),
        false => Ok(()),
    }
}

/// What `act` writes, committed when it answers.
fn written<T>(
    admin: &Admin,
    writer: &Writer,
    act: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, hyscribe_write::Error>,
) -> Result<T, Stop> {
    let done = admin.reads.reads.block_on(async {
        let write = writer.begin().await;
        #[cfg(test)]
        let write = tests::limited(&admin.site.write_budget, write).await;
        committed(write, act).await
    });
    done.map_err(Stop::Failed)
}

/// `act` in `write` once begun, committed when it answers.
async fn committed<T>(
    write: Result<Write<'_>, hyscribe_db::DbError>,
    act: impl AsyncFnOnce(&mut Write<'_>) -> Result<T, hyscribe_write::Error>,
) -> Result<T, hyscribe_write::Error> {
    let mut write = write?;
    let done = act(&mut write).await?;
    write.commit().await.map(|()| done).map_err(Into::into)
}

/// A new export file's name, its key drawn from the kernel.
fn fresh_name() -> std::io::Result<String> {
    let key = hyscribe_auth::generate_password(32, false);
    key.map(|key| format!("wp-personal-data-file-{key}.zip"))
}

/// `wp_privacy_exports_url() . $name`.
fn export_url(admin: &Admin, name: &str) -> Vec<u8> {
    let base = upload_baseurl(&|option: &str| admin.site.raw_option(option).to_vec());
    [
        &base,
        format!("/{}/{name}", crate::uploads::EXPORTS).as_bytes(),
    ]
    .concat()
}

/// `wp_privacy_generate_personal_data_export_file()`: the report of the
/// `raw` data as `name`, over the file the request had.
fn write_file(admin: &Admin, turn: &Turn, raw: &Value, name: &str) -> Result<(), Stop> {
    let groups = hyscribe_write::options::unslash(&grouped(raw));
    do_action("wp_privacy_personal_data_export_file", &[&turn.request]);
    let site = admin.site;
    let about = About {
        email: &turn.email,
        name: site.raw_option("blogname"),
        url: site.home.as_bytes(),
        time: &format_unix("Y-m-d H:i:s", admin.reads.now, site.zone()),
    };
    let report = report(&about, &groups).ok_or("Unable to encode the personal data for export.")?;
    let files = [
        ("export.json", &report.json[..]),
        ("index.html", report.html.as_bytes()),
    ];
    let uploads = site.uploads.as_ref();
    let uploads = uploads.ok_or("Unable to create personal data export folder.")?;
    uploads.keep_export(name, &zip(&files)).map_err(Stop::from)
}

/// `wp_privacy_send_personal_data_export_email()`, then the request
/// completed once the mail is sent.
fn send_export(admin: &Admin, writer: &Writer, turn: &Turn, url: &[u8]) -> Result<(), Stop> {
    let id = turn.request;
    let status = turn.status.as_str();
    if status != "request-confirmed" && status != "request-completed" {
        return Err(Stop::from(
            "Invalid request status when sending personal data export email.",
        ));
    }
    let kept = apply_filters("wp_privacy_export_expiration", Value::Int(KEPT), &[]).to_int();
    let format = admin.site.option("date_format");
    // `date_i18n()` takes the moment as a time already in the site's zone.
    let until = format_unix(&format, admin.reads.now + kept, Zone::Utc);
    let kind = "wp_privacy_send_personal_data_export_email";
    let mail = |site: &hyscribe_mail::Site<'_>| {
        hyscribe_mail::export_ready(site, &turn.email, until.as_bytes(), url)
    };
    if !sent(admin, kind, mail) {
        return Err(Stop::from("Unable to send personal data export email."));
    }
    let ctx = context(admin);
    written(admin, writer, async |write| {
        privacy::completed_request(write, &ctx, id).await
    })
}

/// `wp_mail()` of what `mail` writes for the site: whether it was sent.
fn sent(
    admin: &Admin,
    kind: &'static str,
    mail: impl FnOnce(&hyscribe_mail::Site<'_>) -> hyscribe_mail::Mail,
) -> bool {
    let site = admin.site;
    let mail = mail(&hyscribe_mail::Site {
        name: site.raw_option("blogname"),
        home: site.home.as_bytes(),
        site: site.raw_option("siteurl"),
        admin: Acting::admin_url(admin, "").as_bytes(),
        admin_email: site.raw_option("admin_email"),
    });
    let reads = &admin.reads.reads;
    reads.block_on(site.mailer.wp_mail(mail, kind, true))
}

/// The context of the request's update, by the administrator at work.
fn context(admin: &Admin) -> Context {
    let site = Acting::admin_url(admin, "");
    let made = super::saves::dashboard::context;
    Context {
        now: admin.reads.now,
        ..made(admin.user.id, &admin.site.home, &site, admin.site.constants)
    }
}

/// `$name => $value` pairs without the empty values.
fn pairs(values: Vec<(&str, Value)>) -> Vec<Value> {
    let given = values.into_iter().filter(|(_, value)| !value.is_empty());
    given.map(|(name, value)| pair(name, value)).collect()
}

/// Whether two addresses are the same but for the case of their letters.
/// The database's collation says more of them are, such as `é` and `e`,
/// and another person's data must not enter the export.
fn same(address: &[u8], asked: &[u8]) -> bool {
    php_trim(address).eq_ignore_ascii_case(php_trim(asked))
}

/// The user of `get_user_by( 'email', $email )`, the address compared as
/// [`same`] does.
fn user_of(admin: &Admin, email: &[u8]) -> Option<hyscribe_model::User> {
    let (db, reads) = (&admin.site.db, &admin.reads.reads);
    let found = reads.wait(db.credentials(UserField::Email, php_trim(email)))?;
    let user = reads.wait(db.user(found.id));
    user.filter(|user| same(&user.email, email))
}

/// `wp_user_personal_data_exporter()`: the profile, the location kept for
/// the events widget and the sessions, WordPress's in the user's meta and
/// HyScribe's own.
fn user(admin: &Admin, email: &[u8]) -> Exported {
    let mut data = Vec::new();
    let Some(user) = user_of(admin, email) else {
        return Exported::new(data, true);
    };
    let (db, reads) = (&admin.site.db, &admin.reads.reads);
    let meta = |key: &str| reads.wait(db.user_meta(user.id, key));
    let registered = reads.wait(db.user_registered(user.id));
    let profile = pairs(vec![
        ("User ID", text(user.id.to_string())),
        ("User Login Name", text(user.login)),
        ("User Nice Name", text(user.nicename)),
        ("User Email", text(user.email)),
        ("User URL", text(user.url)),
        ("User Registration Date", text(registered)),
        ("User Display Name", text(user.display_name)),
        ("User Nickname", text(meta("nickname").unwrap_or_default())),
        ("User First Name", text(user.first_name)),
        ("User Last Name", text(user.last_name)),
        ("User Description", text(user.description)),
    ]);
    let group = ["user", "User", "User&#8217;s profile data."];
    data.push(datum(group, &format!("user-{}", user.id), profile));
    let stored = |raw: Option<Vec<u8>>| match maybe_unserialize(&raw.unwrap_or_default()) {
        Maybe::Value(value) => value,
        _ => Value::Null,
    };
    let location = db.meta_values(Meta::User, user.id, "community-events-location");
    if let Some(location) = reads.wait(location).into_iter().next() {
        let location = stored(location);
        let part = |name: &str| location.get_str(name).cloned().unwrap_or_default();
        let parts = pairs(vec![
            ("City", part("description")),
            ("Country", part("country")),
            ("Latitude", part("latitude")),
            ("Longitude", part("longitude")),
            ("IP", part("ip")),
        ]);
        let group = [
            "community-events-location",
            "Community Events Location",
            "User&#8217;s location data used for the Community Events in the WordPress Events and News dashboard widget.",
        ];
        let item = format!("community-events-location-{}", user.id);
        data.push(datum(group, &item, parts));
    }
    let kept = stored(meta("session_tokens"));
    let own = admin.site.sessions.as_ref();
    let own = own.map(|own| own.all(user.id, admin.reads.now));
    let kept = kept.as_array().unwrap_or_default().iter().cloned();
    for (key, session) in kept.chain(own.unwrap_or_default()) {
        data.push(session_token(user.id, &key, &session));
    }
    Exported::new(data, true)
}

/// A session of the user `id` as the exporter gives it.
fn session_token(id: u64, key: &Key, session: &Value) -> Value {
    let part = |name: &str| session.get_str(name).cloned().unwrap_or_default();
    let date = |name: &str| match part(name) {
        time if time.is_empty() => Value::Null,
        // `date_i18n()` reads the time as one of the site's zone already.
        time => text(format_unix("F d, Y H:i A", time.to_int(), Zone::Utc)),
    };
    let parts = pairs(vec![
        ("Expiration", date("expiration")),
        ("IP", part("ip")),
        ("User Agent", part("ua")),
        ("Last Login", date("login")),
    ]);
    let key = key.to_php_string();
    let item = format!("session-tokens-{id}-{}", String::from_utf8_lossy(&key));
    let group = [
        "session-tokens",
        "Session Tokens",
        "User&#8217;s Session Tokens data.",
    ];
    datum(group, &item, parts)
}

/// `get_comments()` of the address, held and approved, [`COMMENTS`] from
/// `offset` in the order of their IDs: those of the person, and whether
/// these were the last.
fn comments_of(admin: &Admin, email: &[u8], offset: u64) -> (Vec<CommentRow>, bool) {
    let query = CommentQuery {
        approved: Some(vec!["0".into(), "1".into()]),
        excluded_types: vec!["note".into(), "reaction".into()],
        author_email: Some(email.to_vec()),
        order: vec![(CommentOrder::Id, false)],
        limit: Some(COMMENTS),
        offset,
        ..CommentQuery::default()
    };
    let reads = &admin.reads.reads;
    let mut found = reads.wait(admin.site.db.comment_query(&query));
    let last = (found.len() as u64) < COMMENTS;
    found.retain(|row| same(&row.comment.author_email, email));
    (found, last)
}

/// `wp_comments_personal_data_exporter()`.
fn comments(admin: &Admin, turn: &Turn) -> Exported {
    let offset = (turn.page - 1).saturating_mul(COMMENTS);
    let (rows, done) = comments_of(admin, &turn.email, offset);
    let data = rows.into_iter().map(|row| {
        let comment = row.comment;
        let link = admin.comment_url(comment.id);
        let url = String::from_utf8_lossy(&esc_url(link.as_bytes())).into_owned();
        let shown = esc_html(link.as_bytes());
        let link = format!("<a href=\"{url}\" target=\"_blank\">{shown}</a>");
        let parts = pairs(vec![
            ("Comment Author", text(comment.author)),
            ("Comment Author Email", text(comment.author_email)),
            ("Comment Author URL", text(comment.author_url)),
            ("Comment Author IP", text(comment.author_ip)),
            ("Comment Author User Agent", text(row.agent)),
            ("Comment Date", text(comment.date)),
            ("Comment Content", text(comment.content)),
            ("Comment URL", text(link)),
        ]);
        let group = ["comments", "Comments", "User&#8217;s comment data."];
        datum(group, &format!("comment-{}", comment.id), parts)
    });
    Exported::new(data.collect(), done)
}

/// `wp_media_personal_data_exporter()`.
fn media(admin: &Admin, turn: &Turn) -> Exported {
    let Some(user) = user_of(admin, &turn.email) else {
        return Exported::new(Vec::new(), true);
    };
    let skipped = (turn.page - 1).saturating_mul(ATTACHMENTS.into());
    let query = PostQuery {
        post_types: vec!["attachment".into()],
        statuses_out: Some(vec!["trash".into(), "auto-draft".into()]),
        authors: vec![user.id],
        order: vec![(OrderBy::Id, true)],
        limit: ATTACHMENTS,
        offset: u32::try_from(skipped).unwrap_or(u32::MAX),
        ..PostQuery::default()
    };
    let reads = &admin.reads.reads;
    let posts = reads.wait(admin.site.db.posts(&query));
    let found = reads.wait(admin.site.db.count_posts(&query));
    let data = posts.iter().filter_map(|post| {
        let url = attachment_url(reads, post.id)?;
        let group = ["media", "Media", "User&#8217;s media data."];
        let parts = vec![pair("URL", text(url))];
        Some(datum(group, &format!("post-{}", post.id), parts))
    });
    let data = data.collect();
    let done = found.div_ceil(ATTACHMENTS.into()) <= turn.page;
    Exported::new(data, done)
}

/// The page `turn` asks of its eraser. An extension's runs as the
/// administrator of the request, held to its own grants.
fn erased(admin: &Admin, writer: &Writer, turn: &Turn) -> Result<Erased, Stop> {
    if turn.called.callback == b"wp_comments_personal_data_eraser" {
        return erased_comments(admin, writer, turn);
    }
    let (name, index) = (&turn.called.name, turn.index);
    let page = answer_of(ERASERS, turn)
        .ok_or_else(|| Stop::Error(format!("Eraser callback is not valid: {name}.")))?;
    if page.as_array().is_none() {
        let message = format!("Did not receive array from {name} eraser (index {index}).");
        return Err(Stop::Error(message));
    }
    let part = |key: &str, what: &str| {
        let message =
            format!("Expected {what} in response array from {name} eraser (index {index}).");
        page.get_str(key).cloned().ok_or(Stop::Error(message))
    };
    let removed = part("items_removed", "items_removed key")?;
    let retained = part("items_retained", "items_retained key")?;
    let messages = part("messages", "messages key")?;
    let Some(told) = messages.as_array() else {
        return Err(Stop::Error(format!(
            "Expected messages key to reference an array in response array from {name} eraser (index {index})."
        )));
    };
    // The screen prints each as markup.
    let told = told.iter().map(|(key, message)| {
        let message = wp_kses_data(&message.to_php_string());
        (key.clone(), Value::String(message))
    });
    Ok(Erased {
        removed,
        retained,
        messages: Value::Array(told.collect()),
        done: part("done", "done flag")?,
    })
}

/// `wp_comments_personal_data_eraser()`, its writes in an action of its own.
fn erased_comments(admin: &Admin, writer: &Writer, turn: &Turn) -> Result<Erased, Stop> {
    // From the first comment on every page: the ones the page before erased
    // no longer have the address. PHP skips as many again, and so leaves
    // the person's comments past the first page as they are.
    let (rows, last) = comments_of(admin, &turn.email, 0);
    read(admin)?;
    let rows = rows.into_iter().map(|row| row.comment);
    let rows: Vec<_> = rows
        .map(|comment| (comment.id, comment.author_ip))
        .collect();
    let count = rows.len() as u64;
    let changed = written(admin, writer, async |write| {
        privacy::erase_comments(write, &rows).await
    })?;
    Ok(Erased {
        removed: Value::Bool(changed > 0),
        retained: Value::Bool(changed != count),
        messages: list(Vec::new()),
        // A page of nothing but addresses the collation takes for this one
        // would come again.
        done: Value::Bool(last || count == 0),
    })
}

fn erase_page(admin: &Admin, writer: &Writer, asked: &Asked) -> Result<Value, Stop> {
    let turn = turn(admin, asked, ("remove_personal_data", "eraser"))?;
    let page = erased(admin, writer, &turn)?;
    let response = object(vec![
        ("items_removed", page.removed),
        ("items_retained", page.retained),
        ("messages", page.messages),
        ("done", page.done),
    ]);
    let core = |response| process_erasure(admin, writer, &turn, response);
    filtered(ERASURE_PAGE, response, (&turn, None), core)
}

/// `wp_privacy_process_personal_data_erasure_page()`: `response` as it is for
/// one that is not an eraser's page, else the request completed at the last
/// page of the last eraser.
fn process_erasure(
    admin: &Admin,
    writer: &Writer,
    turn: &Turn,
    response: Value,
) -> Result<Value, Stop> {
    let keys = ["items_removed", "items_retained", "messages"];
    let Some(done) = response.get_str("done") else {
        return Ok(response);
    };
    if keys.iter().any(|key| response.get_str(key).is_none()) {
        return Ok(response);
    }
    if turn.last && !done.is_empty() {
        complete_erasure(admin, writer, turn)?;
    }
    Ok(response)
}

/// The request completed, then `wp_privacy_personal_data_erased`: the
/// person told once, as `_wp_privacy_send_erasure_fulfillment_notification()`
/// does.
fn complete_erasure(admin: &Admin, writer: &Writer, turn: &Turn) -> Result<(), Stop> {
    let (id, ctx) = (turn.request, context(admin));
    let told = written(admin, writer, async |write| {
        privacy::completed_request(write, &ctx, id).await?;
        privacy::was_user_notified(write, id).await
    })?;
    do_action("wp_privacy_personal_data_erased", &[&id]);
    if told {
        return Ok(());
    }
    let policy = hyscribe_render::privacy_policy_url(&admin.reads.reads);
    let kind = "wp_privacy_send_erasure_fulfillment_notification";
    let mail = |site: &hyscribe_mail::Site<'_>| {
        hyscribe_mail::erasure_fulfilled(site, &turn.email, &policy)
    };
    if sent(admin, kind, mail) {
        written(admin, writer, async |write| {
            privacy::user_notified(write, id).await
        })?;
    }
    Ok(())
}

/// A ZIP archive of `files`, each a name and its bytes, deflated.
fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let size = |bytes: usize| u32::try_from(bytes).unwrap_or(u32::MAX).to_le_bytes();
    let (mut archive, mut central) = (Vec::new(), Vec::new());
    for (name, bytes) in files {
        let packed = miniz_oxide::deflate::compress_to_vec(bytes, 6);
        // Version 2.0 to read, no flags, deflated, at midnight of 1980-01-01,
        // the checksum and sizes, a name and no extra field.
        let shared = [
            &[20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0][..],
            &crc32fast::hash(bytes).to_le_bytes(),
            &size(packed.len()),
            &size(bytes.len()),
            &[u8::try_from(name.len()).unwrap_or_default(), 0, 0, 0],
        ]
        .concat();
        // Made by version 2.0 on Unix; no comment, on the first disk, the
        // mode of a plain file 0644, and where its data starts.
        central.extend([b"PK\x01\x02\x14\x03", &shared[..]].concat());
        central.extend([0, 0, 0, 0, 0, 0, 0, 0, 0xa4, 0x81]);
        central.extend(size(archive.len()));
        central.extend(name.as_bytes());
        archive.extend([b"PK\x03\x04", &shared[..], name.as_bytes(), &packed].concat());
    }
    let count = u8::try_from(files.len()).unwrap_or_default();
    let end = [
        &b"PK\x05\x06\0\0\0\0"[..],
        &[count, 0, count, 0],
        &size(central.len()),
        &size(archive.len()),
        &[0, 0],
    ];
    [archive, central, end.concat()].concat()
}

#[cfg(test)]
mod tests;
