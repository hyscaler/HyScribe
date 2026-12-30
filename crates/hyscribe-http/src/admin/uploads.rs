// SPDX-License-Identifier: AGPL-3.0-or-later

//! hs-admin's uploads: `async-upload.php`, which the media modal's
//! uploader (`upload-attachment`) and Add New Media's Plupload (`short`)
//! post to, and `media-new.php`'s browser uploader form, with their nonce
//! and capability checks and answers as PHP gives them. What else
//! they take (a `fetch` of a media item, Plupload's long answer,
//! `post_data`) answers 501.

use axum::http::{StatusCode, header};
use axum::response::Response;
use hyscribe_admin::actions::{ActionSite, Asked};
use hyscribe_admin::assets::Urls;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_admin::media::{Item, media_item};
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::posts::PostsSite;
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Value, absint, json_encode, json_encode_localized, wp_basename};
use hyscribe_render::attachment::{Size, attachment_url, icon_name, image_src};
use hyscribe_write::posts::Context;

use super::{Admin, died, not_ported, object, redirect, refused, screen_headers, text};
use crate::login::{nocache, response};
use crate::uploads::attach::upload_time;
use crate::uploads::{Refused, Sent, Who};

/// What `async-upload.php` prints after a failed upload's notice, up to the
/// arguments of its function call.
const FAILED_UPLOAD: &str = include_str!("failed-upload.js");

/// The screens that take an upload.
pub(super) const SCREENS: [&str; 2] = ["async-upload", "media-new"];

/// `async-upload.php`'s content type, which its errors keep.
const PLAIN: &str = "text/plain; charset=UTF-8";

/// A text answer as `async-upload.php` sends it.
fn plain(status: StatusCode, body: Vec<u8>, id: Option<u64>) -> Response {
    let mut headers = nocache();
    headers.extend(id.map(|id| {
        let name = header::HeaderName::from_static(crate::uploads::ATTACHMENT_ID);
        (name, id.to_string())
    }));
    headers.push((header::CONTENT_TYPE, PLAIN.into()));
    response(status, headers, body)
}

/// `upload-attachment`'s refusal: `{"success":false,"data":{...}}`.
fn failed(message: &str, file: &[u8]) -> Response {
    let data = object(vec![
        ("message", text(message)),
        ("filename", text(esc_html(file))),
    ]);
    let json = object(vec![("success", Value::Bool(false)), ("data", data)]);
    plain(StatusCode::OK, json_encode(&json).unwrap_or_default(), None)
}

/// The upload of the field `async-upload`, if one was sent.
fn sent(files: &[(Vec<u8>, Sent)]) -> Option<Sent> {
    let found = files.iter().find(|(field, _)| field == b"async-upload");
    found.map(|(_, sent)| sent.clone())
}

/// `uniqid()`: the time in seconds and microseconds, in hexadecimal.
fn uniqid() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:08x}{:05x}", now.as_secs(), now.subsec_micros())
}

/// The answer to an upload on `screen` once its user is logged in.
pub(super) fn upload(
    admin: &Admin,
    screen: &str,
    asked: &Asked,
    files: &[(Vec<u8>, Sent)],
) -> Response {
    let ajax = asked.request("action").and_then(Value::as_bytes) == Some(b"upload-attachment");
    match screen {
        "async-upload" if ajax => upload_attachment(admin, asked, files),
        "async-upload" => async_upload(admin, asked, files),
        _ => media_new(admin, asked, files),
    }
}

/// `wp_ajax_upload_attachment()`.
fn upload_attachment(admin: &Admin, asked: &Asked, files: &[(Vec<u8>, Sent)]) -> Response {
    let nonce = asked
        .request("_ajax_nonce")
        .or_else(|| asked.request("_wpnonce"));
    let verified =
        nonce.is_some_and(|nonce| admin.verify_nonce(&nonce.to_php_string(), "media-form"));
    if !verified {
        return plain(StatusCode::FORBIDDEN, b"-1".to_vec(), None);
    }
    // PHP reads `$_FILES['async-upload']['name']` as it finds it, null for none.
    let sent = sent(files);
    let filename = sent
        .as_ref()
        .map_or_else(Vec::new, |sent| sent.name.clone());
    if !admin.can("upload_files") {
        return failed("Sorry, you are not allowed to upload files.", &filename);
    }
    let post_id = asked.request("post_id").map(Value::to_int);
    if post_id.is_some_and(|id| !admin.current_user_can("edit_post", &[Value::Int(id)])) {
        return failed(
            "Sorry, you are not allowed to attach files to this post.",
            &filename,
        );
    }
    if asked
        .request("post_data")
        .is_some_and(|data| !data.is_empty())
    {
        return not_ported();
    }
    // `_wp_handle_upload()` finds no file to test.
    let Some(sent) = sent else {
        return failed("Specified file failed upload test.", &filename);
    };
    let name = sent.name.clone();
    let post_id = post_id.map_or(0, i64::unsigned_abs);
    match media_handle_upload(admin, sent, post_id) {
        Ok(id) => {
            let post = admin.full_post(id).unwrap_or_default();
            let data = super::media::prepared_for_js(admin, &post, &super::media::SIZES);
            let json = object(vec![("success", Value::Bool(true)), ("data", data)]);
            plain(
                StatusCode::OK,
                json_encode(&json).unwrap_or_default(),
                Some(id),
            )
        }
        Err(Refused::Message(message)) => failed(&message, &name),
        Err(refused) => answered(admin, refused),
    }
}

/// The answer to what stops an upload but its own error message: 501, or
/// the error page of a write or file that failed.
fn answered(admin: &Admin, refused: Refused) -> Response {
    match refused {
        Refused::Failed(err) => crate::html(crate::database_error(admin.site, &err)),
        _ => not_ported(),
    }
}

/// The post an upload is attached to: `post_id`, if the user may edit it.
fn parent(admin: &Admin, asked: &Asked) -> u64 {
    let id = asked.request("post_id").map_or(0, absint);
    let usable = id != 0 && admin.full_post(id).is_some() && admin.can_for("edit_post", id);
    if usable { id } else { 0 }
}

/// `$_REQUEST['fetch'] == 3`, as PHP's `switch` compares it: a number or a
/// numeric string equal to 3.
fn is_three(fetch: &Value) -> bool {
    fetch.is_numeric() && (fetch.to_float() - 3.0).abs() == 0.0
}

/// `async-upload.php`'s fetch of the attachment `id`: the item the uploader
/// shows for `fetch=3`; the old uploader's forms are not ported.
fn fetch_item(admin: &Admin, id: i64, fetch: &Value) -> Response {
    let post = u64::try_from(id).ok().and_then(|id| admin.full_post(id));
    let Some(post) = post.filter(|post| post.post_type == "attachment") else {
        return died(
            admin,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Invalid post type.",
        );
    };
    if !is_three(fetch) {
        return not_ported();
    }
    let reads = &admin.reads.reads;
    let icon = || {
        let file = PostsSite::meta(admin, &post, "_wp_attached_file").unwrap_or_default();
        let name = icon_name(&file, &post.mime_type);
        format!("{}/wp-includes/images/media/{name}.svg", admin.site_url()).into_bytes()
    };
    let thumbnail = match image_src(reads, post.id, Size::Named("thumbnail")) {
        Some((src, ..)) => src,
        None => icon(),
    };
    let file = PostsSite::meta(admin, &post, "_wp_attached_file").unwrap_or_default();
    let url = attachment_url(reads, post.id).unwrap_or_default();
    let edit = admin.can_for("edit_post", post.id).then(|| {
        admin
            .admin_url(&format!("post.php?post={}&amp;action=edit", post.id))
            .into_bytes()
    });
    let item = Item {
        thumbnail: Some(&thumbnail),
        title: &post.title,
        file: &wp_basename(&file),
        edit: edit.as_deref(),
        url: &url,
    };
    let body = media_item(&item).into_bytes();
    plain(StatusCode::OK, body, None)
}

/// `async-upload.php` without `upload-attachment`: Plupload's short answer.
fn async_upload(admin: &Admin, asked: &Asked, files: &[(Vec<u8>, Sent)]) -> Response {
    if !admin.can("upload_files") {
        return died(
            admin,
            StatusCode::INTERNAL_SERVER_ERROR,
            "Sorry, you are not allowed to upload files.",
        );
    }
    let id = asked.request("attachment_id").map_or(0, Value::to_int);
    let fetch = asked.request("fetch").filter(|fetch| !fetch.is_empty());
    if let (true, Some(fetch)) = (id != 0, fetch) {
        return fetch_item(admin, id, fetch);
    }
    let short = asked
        .request("short")
        .is_some_and(|short| !short.is_empty());
    if let Err(refusal) = hyscribe_admin::actions::referer(admin, asked, "media-form") {
        return refused(admin.reads.public(), refusal);
    }
    // The long answer is not ported.
    if !short {
        return not_ported();
    }
    let post_id = parent(admin, asked);
    let Some(sent) = sent(files) else {
        return not_ported();
    };
    let name = sent.name.clone();
    match media_handle_upload(admin, sent, post_id) {
        Ok(id) => plain(StatusCode::OK, id.to_string().into_bytes(), Some(id)),
        Err(Refused::Message(message)) => {
            let (button, description) = (
                format!("dismiss-{}", uniqid()),
                format!("error-description-{}", uniqid()),
            );
            let file = esc_html(&name);
            let notice = format!(
                "<div class=\"notice error-div error\" id=\"{description}\"><button aria-describedby=\"{description}\" class=\"dismiss button-link\" id=\"{button}\" type=\"button\">Dismiss</button> <strong>&#8220;{file}&#8221; has failed to upload.</strong><br>{}</div>",
                esc_html(message.as_bytes())
            );
            let speak = [&name[..], b" has failed to upload."].concat();
            let args = object(vec![
                ("speakMessage", text(speak)),
                (
                    "buttonSelector",
                    Value::String(format!("button#{button}").into_bytes()),
                ),
            ]);
            let args = json_encode_localized(&args).unwrap_or_default();
            let script = format!(
                "<script>\n{FAILED_UPLOAD}{} )\n</script>\n",
                String::from_utf8_lossy(&args)
            );
            plain(StatusCode::OK, (notice + &script).into_bytes(), None)
        }
        Err(refused) => answered(admin, refused),
    }
}

/// `media-new.php`'s form post: the browser uploader's upload, then the
/// media library.
fn media_new(admin: &Admin, asked: &Asked, files: &[(Vec<u8>, Sent)]) -> Response {
    // `admin.php` refuses the screen first.
    if !admin.can("upload_files") {
        return died(
            admin,
            StatusCode::FORBIDDEN,
            "Sorry, you are not allowed to access this page.",
        );
    }
    let post_id = parent(admin, asked);
    if asked.post.is_empty() {
        return not_ported();
    }
    let library = || redirect(screen_headers(), admin.admin_url("upload.php").as_bytes());
    if asked.post("html-upload").is_none() || files.is_empty() {
        return library();
    }
    if let Err(refusal) = hyscribe_admin::actions::referer(admin, asked, "media-form") {
        return refused(admin.reads.public(), refusal);
    }
    let Some(sent) = sent(files) else {
        return not_ported();
    };
    match media_handle_upload(admin, sent, post_id) {
        Ok(id) => {
            let mut answer = library();
            let name = header::HeaderName::from_static(crate::uploads::ATTACHMENT_ID);
            answer.headers_mut().insert(name, id.into());
            answer
        }
        Err(Refused::Message(message)) => died(admin, StatusCode::INTERNAL_SERVER_ERROR, &message),
        Err(refused) => answered(admin, refused),
    }
}

/// The posts' context of `admin`'s writes.
fn context(admin: &Admin, unfiltered_html: bool) -> Context {
    Context {
        user: admin.user.id,
        can_publish: false,
        home: admin.site.home.as_bytes().to_vec(),
        upload_host: hyscribe_render::link::host(admin.site.raw_option("siteurl")),
        unfiltered_html,
        is_admin: true,
        constants: admin.site.constants,
        now: admin.reads.now,
    }
}

/// `media_handle_upload( 'async-upload', $post_id )` of `sent`: the
/// attachment's ID, refused without a writer or uploads folder.
fn media_handle_upload(admin: &Admin, sent: Sent, post_id: u64) -> Result<u64, Refused> {
    let (Some(writer), Some(uploads)) = (&admin.site.writer, &admin.site.uploads) else {
        return Err(Refused::Unported);
    };
    let who = Who {
        unfiltered_html: admin.can("unfiltered_html"),
        unfiltered_upload: admin.can("unfiltered_upload"),
    };
    let parent = (post_id != 0).then(|| admin.full_post(post_id)).flatten();
    let time = upload_time(admin.site, parent, admin.reads.now);
    let prepared = uploads.media_handle_upload(admin.site, sent, post_id, (&time, who))?;
    let ctx = context(admin, who.unfiltered_html);
    uploads.completed(admin.site, writer, &ctx, &prepared)
}
