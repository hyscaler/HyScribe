// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's reads of attachments (SDK 0.8), as a visitor sees them,
//! from the code that builds HyScribe's own images: an attachment of a
//! published post, or of none, and a published post's thumbnail.

use hyscribe_ext::{AttachmentCall, Unread};
use hyscribe_kses::{parse_url, str_replace};
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value};
use hyscribe_render::attachment::{
    Size, attachment_image_tag, attachment_url, image_src, metadata, post_status,
    post_thumbnail_id, upload_baseurl,
};
use hyscribe_render::global::global;
use hyscribe_render::site::Site as _;

use crate::Site;
use crate::reads::Reads;

/// Post `id` as a visitor sees it: none for no post, hidden when it is not
/// published (an attachment by its parent's status).
fn shown(reads: &Reads<'_>, post: Option<Post>) -> Result<Option<Post>, Unread> {
    match post {
        Some(post) if post_status(reads, &post) != "publish" => Err(Unread::Hidden(format!(
            "a visitor does not see post {}",
            post.id
        ))),
        post => Ok(post),
    }
}

/// The attachment `id` as a visitor sees it, none for no attachment.
fn attachment(reads: &Reads<'_>, id: u64) -> Result<Option<Post>, Unread> {
    let post = reads.post(id).filter(|post| post.post_type == "attachment");
    shown(reads, post)
}

/// `attachment_url_to_postid( $url )`: the attachment whose file is at the
/// URL under the uploads' base URL, a match of the same case first.
fn url_to_postid((site, reads): (&Site, &Reads<'_>), url: &str) -> u64 {
    let base = upload_baseurl(&|name| reads.option(name).unwrap_or_default());
    let scheme = |url: &[u8]| parse_url(url).and_then(|parts| parts.scheme);
    let mut path = url.as_bytes().to_vec();
    // `str_replace()` of the scheme, as PHP forces the protocols to match.
    if let (Some(given), Some(own)) = (scheme(&path), scheme(&base))
        && given != own
    {
        path = str_replace(&path, &given, &own);
    }
    let prefix = [&base[..], b"/"].concat();
    if let Some(rest) = path.strip_prefix(&prefix[..]) {
        path = rest.to_vec();
    }
    let found = reads.wait(site.db.attached_files(&path));
    let exact = found.iter().find(|(_, file)| *file == path);
    let id = exact.or(found.first()).map_or(0, |(id, _)| *id);
    match attachment(reads, id) {
        Ok(Some(_)) => id,
        _ => 0,
    }
}

/// `$size`: a name, or `$size[0]` and `$size[1]`.
fn sized<T>(size: &Value, run: impl FnOnce(Size<'_>) -> T) -> T {
    match size {
        Value::String(name) => run(Size::Named(&String::from_utf8_lossy(name))),
        sides => {
            let side = |n| sides.get(&Key::Int(n)).cloned().unwrap_or(Value::Null);
            run(Size::from_sides(&side(0), &side(1)))
        }
    }
}

/// An `attachments` call over the request's site, as PHP answers it.
pub(super) fn answer(
    (site, reads): (&Site, &Reads<'_>),
    call: &AttachmentCall,
) -> Result<Value, Unread> {
    let no = Value::Bool(false);
    Ok(match call {
        AttachmentCall::UrlToPostid(url) => {
            let id = url_to_postid((site, reads), url);
            Value::Int(i64::try_from(id).unwrap_or_default())
        }
        AttachmentCall::Url(id) => match attachment(reads, *id)? {
            Some(_) => attachment_url(reads, *id).map_or(no, Value::String),
            None => no,
        },
        AttachmentCall::ImageSrc(id, size) => match attachment(reads, *id)? {
            Some(_) => {
                let src = sized(size, |size| image_src(reads, *id, size));
                src.map_or(no, |(url, width, height, intermediate)| {
                    let list = [
                        Value::String(url),
                        Value::Int(width),
                        Value::Int(height),
                        Value::Bool(intermediate),
                    ];
                    let keyed = (0..).map(Key::Int).zip(list);
                    Value::Array(keyed.collect())
                })
            }
            None => no,
        },
        AttachmentCall::Metadata(id) => match attachment(reads, *id)? {
            Some(_) => metadata(reads, *id)
                .filter(|found| !found.is_empty())
                .unwrap_or(no),
            None => no,
        },
        AttachmentCall::ThumbnailId(post) => {
            shown(reads, reads.post(*post))?;
            let id = post_thumbnail_id(reads, Some(*post));
            Value::Int(i64::try_from(id).unwrap_or_default())
        }
        AttachmentCall::Image(id, size, attr) => match attachment(reads, *id)? {
            Some(_) => {
                let attr: Vec<(&str, Vec<u8>)> = attr
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.clone()))
                    .collect();
                let in_the_content = global().is_some_and(|global| global.in_the_content);
                let image = sized(size, |size| {
                    attachment_image_tag(reads, *id, size, &attr, in_the_content)
                });
                Value::String(image)
            }
            None => Value::String(Vec::new()),
        },
    })
}
