// SPDX-License-Identifier: AGPL-3.0-or-later

//! The media collection's upload, `create_item()` of `/wp/v2/media`: the
//! file sent as the body with its `Content-Type` and `Content-Disposition`
//! (`upload_from_data()`), or as a multipart form's `file`
//! (`upload_from_file()`), then the attachment, its sizes and metadata,
//! and the answer the attachments controller prepares. A `Content-MD5`
//! answers 501, and so does an image type no editor here is known to take
//! and a `url` to sideload.

use std::sync::Arc;

use axum::body::Bytes;
use axum::http::{HeaderMap, HeaderName, HeaderValue};
use axum::response::Response;
use hyscribe_phpser::is_empty_string;
use hyscribe_rest::{Edit, Outcome, Pending, Request, Upload, Write};
use hyscribe_write::Error;
use tokio::runtime::Handle;

use super::sent;
use super::writes::{Asker, context, finished, read_only};
use crate::Site;
use crate::uploads::attach::upload_time;
use crate::uploads::{Refused, Sent, Who};

/// The image types the permission check lets through: those the oracle's
/// editor takes, and SVG, which no editor resizes.
const IMAGE_TYPES: [&str; 9] = [
    "image/jpeg",
    "image/png",
    "image/gif",
    "image/webp",
    "image/avif",
    "image/heic",
    "image/heif",
    "image/bmp",
    "image/svg+xml",
];

/// A refusal as the controller gives it, 400.
fn invalid(code: &'static str, message: &str) -> Option<Outcome> {
    Some(Outcome::Failed(code, message.into(), 400))
}

/// The upload's file and whether it is a form's, or the refusal of what it
/// was sent with, `None` for what is not ported.
pub(super) fn file(
    headers: &HeaderMap,
    body: &Bytes,
    files: &[(Vec<u8>, Sent)],
    max: u64,
) -> Result<(Sent, bool), Option<Outcome>> {
    let header = |name: &str| headers.get(name).map(HeaderValue::as_bytes);
    if header("content-md5").is_some() {
        return Err(None);
    }
    if !files.is_empty() {
        let found = files.iter().find(|(field, _)| field == b"file");
        let (_, sent) = found.ok_or(None)?;
        let kind = String::from_utf8_lossy(&sent.kind).into_owned();
        if kind.starts_with("image/") && !IMAGE_TYPES.contains(&kind.as_str()) {
            return Err(None);
        }
        return Ok((sent.clone(), true));
    }
    if body.is_empty() {
        return Err(invalid("rest_upload_no_data", "No data supplied."));
    }
    let Some(kind) = header("content-type").filter(|kind| !is_empty_string(kind)) else {
        return Err(invalid(
            "rest_upload_no_content_type",
            "No Content-Type supplied.",
        ));
    };
    let disposition = header("content-disposition").filter(|value| !is_empty_string(value));
    let Some(disposition) = disposition else {
        return Err(invalid(
            "rest_upload_no_content_disposition",
            "No Content-Disposition supplied.",
        ));
    };
    let Some(name) = crate::multipart::disposition_filename(disposition) else {
        return Err(invalid(
            "rest_upload_invalid_disposition",
            "Invalid Content-Disposition supplied. Content-Disposition needs to be formatted as `attachment; filename=\"image.png\"` or similar.",
        ));
    };
    Ok((Sent::new(name, kind.to_vec(), body.clone(), max), false))
}

/// The answer to the upload `pending` plans, `upload` its fields, of a
/// request with `headers`, `body` and `files`, refused without a writer.
pub(super) fn answer(
    site: &Arc<Site>,
    request: &Request,
    (mut pending, upload): (Pending, &Upload),
    asker: Asker,
    (headers, body, files): (&HeaderMap, &Bytes, &[(Vec<u8>, Sent)]),
    unfiltered_upload: bool,
) -> Response {
    let Some(writer) = &site.writer else {
        return sent(read_only());
    };
    let Some(uploads) = &site.uploads else {
        return sent(hyscribe_rest::Served::not_ported());
    };
    let now = asker.2;
    if upload.url {
        let outcome = unported_source(upload, headers, files);
        return attached(site, writer, request, pending, outcome, asker);
    }
    let uploaded = file(headers, body, files, uploads.max_size()).map(|(sent, form)| {
        let who = Who {
            unfiltered_html: pending.plan.unfiltered_html,
            unfiltered_upload,
        };
        // A database that fails here fails the insert after it.
        let parent =
            (upload.post != 0).then(|| Handle::current().block_on(site.db.post(upload.post)));
        let parent = parent.and_then(Result::ok).flatten();
        let time = upload_time(site, parent, now);
        let prepared = uploads.rest_upload(site, (sent, form), upload, (&time, who));
        let code = match form {
            true => "rest_upload_unknown_error",
            false => "rest_upload_sideload_error",
        };
        let prepared = match prepared {
            Err(Refused::Message(message)) => return Ok(Outcome::Failed(code, message, 500)),
            prepared => prepared?,
        };
        // The file stays, as PHP leaves it.
        if let Some(refused) = &upload.refused {
            return Ok(refused.clone());
        }
        let ctx = context(site, &pending.plan, now);
        let mut kept = upload.clone();
        kept.save.meta_error.clone_from(&prepared.given.error);
        pending.plan.write = Write::Upload(Box::new(kept));
        uploads
            .completed(site, writer, &ctx, &prepared)
            .map(Outcome::Written)
    });
    let outcome = match uploaded {
        Ok(Ok(outcome)) | Err(Some(outcome)) => Ok(outcome),
        Ok(Err(refused)) => match stopped(site, refused, "an upload") {
            Ok(outcome) => outcome,
            Err(page) => return *page,
        },
        Err(None) => Err(Error::Unported("an upload")),
    };
    attached(site, writer, request, pending, outcome, asker)
}

/// A `url` given with an uploaded file is refused as PHP refuses it; a `url`
/// alone is not ported and fetches nothing.
fn unported_source(
    upload: &Upload,
    headers: &HeaderMap,
    files: &[(Vec<u8>, Sent)],
) -> Result<Outcome, Error> {
    let disposition = headers
        .get("content-disposition")
        .map(HeaderValue::as_bytes)
        .and_then(crate::multipart::disposition_filename);
    if upload.url && (!files.is_empty() || disposition.is_some()) {
        let message = "The url parameter cannot be combined with an uploaded file.";
        return Ok(Outcome::Failed("rest_invalid_param", message.into(), 400));
    }
    Err(Error::Unported("a sideload"))
}

/// The outcome of a write that stopped for `refused`: the text `wpdb`
/// refused, what is not ported (`what`), or the error page of a database
/// that failed.
pub(super) fn stopped(
    site: &Site,
    refused: Refused,
    what: &'static str,
) -> Result<Result<Outcome, Error>, Box<Response>> {
    match refused {
        Refused::Invalid(last_error) => Ok(Ok(Outcome::InvalidText(last_error))),
        Refused::Failed(err) => Err(Box::new(crate::html(crate::database_error(site, &err)))),
        _ => Ok(Err(Error::Unported(what))),
    }
}

/// The answer to the edit `pending` plans, `edit` its fields, refused
/// without a writer: the image edited and written, then the attachment
/// made of it.
pub(super) fn edit_answer(
    site: &Arc<Site>,
    request: &Request,
    (pending, edit): (Pending, &Edit),
    asker: Asker,
) -> Response {
    let Some(writer) = &site.writer else {
        return sent(read_only());
    };
    let Some(uploads) = &site.uploads else {
        return sent(hyscribe_rest::Served::not_ported());
    };
    let now = asker.2;
    let who = Who {
        unfiltered_html: pending.plan.unfiltered_html,
        unfiltered_upload: false,
    };
    let time = upload_time(site, None, now);
    let ctx = context(site, &pending.plan, now);
    let done = uploads.edited(site, edit, (&time, who));
    let done =
        done.and_then(|prepared| uploads.completed_edit(site, writer, &ctx, (&prepared, edit)));
    let outcome = match done {
        Ok(id) => Ok(Outcome::Written(id)),
        Err(Refused::Error(code, message, status)) => {
            Ok(Outcome::Failed(code, message.into(), status))
        }
        Err(refused) => match stopped(site, refused, "an image edit") {
            Ok(outcome) => outcome,
            Err(page) => return *page,
        },
    };
    attached(site, writer, request, pending, outcome, asker)
}

/// The answer to a write that came to `outcome`, its new attachment named
/// in `X-WP-Upload-Attachment-ID` so a client can resume its sizes.
fn attached(
    site: &Arc<Site>,
    writer: &hyscribe_db::Writer,
    request: &Request,
    pending: Pending,
    outcome: Result<Outcome, Error>,
    asker: Asker,
) -> Response {
    let id = match &outcome {
        Ok(Outcome::Written(id)) => Some(*id),
        _ => None,
    };
    let mut answer = finished(site, writer, request, pending, outcome, asker);
    if let Some(id) = id.filter(|_| answer.status().is_success()) {
        let name = HeaderName::from_static(crate::uploads::ATTACHMENT_ID);
        answer.headers_mut().insert(name, HeaderValue::from(id));
    }
    answer
}
