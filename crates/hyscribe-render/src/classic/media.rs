// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags about a post's attachments and its trackback address:
//! `get_trackback_url()`, `wp_attachment_is_image()`, the links to the
//! images next to an attachment and `get_post_gallery()`. A post named is
//! served as [`Classic::named_post`] says, and an attachment next to
//! another only where a viewer sees it. The gallery of a post that asks the
//! visitor for its password is `false`, whereas PHP gives it away.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::apply_filters;
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter};
use hyscribe_phpser::{Key, Value};

use super::posts::visible;
use super::{Classic, Scope, Unserved};
use crate::attachment::{Size, attachment_is_image, attachment_url};
use crate::permalinks::{Permalinks, permalink};
use crate::post::{the_title, wp_post};

impl Classic {
    /// The tags of this module, none for another name or arguments.
    pub(super) fn media_tag(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, Unserved> {
        let site = scope.site;
        let one = |at: usize| args.get(at);
        Ok(Some(match (name, args.len()) {
            ("get_trackback_url", 0) => {
                let post = self.needs_post(scope.request)?;
                let links = Permalinks::of(site);
                let url = if links.pretty() {
                    let link = String::from_utf8_lossy(&permalink(site, post)).into_owned();
                    links.under(&link, "trackback").into_bytes()
                } else {
                    let base = site.option("siteurl").unwrap_or_default();
                    [
                        &base[..],
                        b"/wp-trackback.php?p=",
                        post.id.to_string().as_bytes(),
                    ]
                    .concat()
                };
                Value::String(apply_filters("trackback_url", url, &[]))
            }
            ("wp_attachment_is_image", 0..=1) => {
                let post = self.named_post(scope, one(0))?;
                Value::Bool(post.is_some_and(|post| attachment_is_image(site, &post)))
            }
            ("get_previous_image_link" | "previous_image_link", 0..=2) => {
                self.image_link(scope, true, args)?
            }
            ("get_next_image_link" | "next_image_link", 0..=2) => {
                self.image_link(scope, false, args)?
            }
            ("get_post_gallery", 0..=2) => self.post_gallery(scope, args)?,
            _ => return Ok(None),
        }))
    }

    /// `get_adjacent_image_link( $prev, $size, $text )` of the global
    /// post: the link to the image before or after it among the images of
    /// its parent, by `menu_order` and ID, as a viewer sees them.
    fn image_link(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let site = scope.site;
        let size = match args.first() {
            None => Value::String(b"thumbnail".to_vec()),
            Some(Value::Array(_) | Value::Object { .. }) => return Err(Unserved),
            Some(size) => size.clone(),
        };
        let text = args.get(1).cloned().unwrap_or(Value::Bool(false));
        let post = self.needs_post(scope.request)?;
        let query = PostQuery {
            post_types: vec!["attachment".into()],
            statuses: vec![StatusFilter {
                status: "inherit".into(),
                author: None,
                post_type: None,
            }],
            mime_types: vec!["image/%".into()],
            parents: vec![post.parent],
            order: vec![(OrderBy::MenuOrder, true), (OrderBy::Id, true)],
            limit: u32::MAX,
            ..PostQuery::default()
        };
        let found = site.query(&query);
        let images: Vec<&Post> = found.iter().filter(|image| visible(site, image)).collect();
        let at = images.iter().position(|image| image.id == post.id);
        // PHP's loop leaves `$k` at the last image where the post is not one.
        let at = at.or_else(|| images.len().checked_sub(1));
        let next = at.and_then(|at| {
            if previous {
                at.checked_sub(1)
            } else {
                Some(at + 1)
            }
        });
        let mut output = Vec::new();
        let mut id = 0;
        if let Some(image) = next.and_then(|at| images.get(at)) {
            id = image.id;
            output = self.attachment_page_link(scope, (post, image), &size, &text);
        }
        let hook = if previous {
            "previous_image_link"
        } else {
            "next_image_link"
        };
        Ok(Value::String(apply_filters(
            hook,
            output,
            &[&(id as i64), &size, &text],
        )))
    }

    /// `wp_get_attachment_link( $image, $size, true, false, $text, $attr )`
    /// with the image's title as its `alt`, on the page of `post`.
    fn attachment_page_link(
        &self,
        scope: &Scope<'_>,
        (post, image): (&Post, &Post),
        size: &Value,
        text: &Value,
    ) -> Vec<u8> {
        if attachment_url(scope.site, image.id).is_none() {
            return b"Missing Attachment".to_vec();
        }
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let named = String::from_utf8_lossy(&size.to_php_string()).into_owned();
        let sized = (!size.is_empty() && named != "none").then_some(Size::Named(&named));
        let title = the_title(image);
        let given = (!text.is_empty()).then(|| text.to_php_string());
        let renderer = self.renderer(scope, post);
        let linked = renderer.attachment_link_text(image, given, sized, &[("alt", title.clone())]);
        let id = image.id as i64;
        let href = Value::String(renderer.context.permalink(image));
        let attributes = apply_filters(
            "wp_get_attachment_link_attributes",
            Value::Array(vec![(key("href"), href)]),
            &[&id],
        );
        let mut link = b"<a".to_vec();
        for (name, value) in attributes.as_array().unwrap_or_default() {
            let (name, value) = (name.to_php_string(), value.to_php_string());
            let value = match &name[..] {
                b"href" => esc_url(&value),
                _ => esc_attr(&value).into_bytes(),
            };
            link.extend([b" ", esc_attr(&name).as_bytes(), b"='", &value, b"'"].concat());
        }
        link.extend([b">", &linked[..], b"</a>"].concat());
        let attr = Value::Array(vec![(key("alt"), Value::String(title))]);
        apply_filters(
            "wp_get_attachment_link",
            link,
            &[&id, size, &true, &false, text, &attr],
        )
    }

    /// `get_post_gallery( $post, $html )`: the first gallery of the post's
    /// content, a shortcode's before a block's, or `false`; its markup, or
    /// its attributes and images. Filtered by `get_post_gallery` with the
    /// post's ID and every gallery found.
    fn post_gallery(&mut self, scope: &Scope<'_>, args: &[Value]) -> Result<Value, Unserved> {
        let html = args.get(1).is_none_or(|html| !html.is_empty());
        let Some(post) = self.named_post(scope, args.first())? else {
            return Ok(Value::Bool(false));
        };
        let mut renderer = self.renderer(scope, &post);
        let galleries = if renderer.context.password_required(&post) {
            None
        } else {
            renderer.post_galleries(&post, html)
        };
        self.kept(&renderer);
        let all = galleries.map_or(Value::Array(Vec::new()), |galleries| {
            let galleries = galleries.into_iter().enumerate();
            let all = galleries.map(|(at, gallery)| (Key::Int(at as i64), gallery));
            let all = Value::Array(all.collect());
            apply_filters("get_post_galleries", all, &[&wp_post(&post)])
        });
        let first = all.as_array().and_then(<[_]>::first);
        let first = first.map_or(Value::Bool(false), |(_, gallery)| gallery.clone());
        Ok(apply_filters(
            "get_post_gallery",
            first,
            &[&Value::Int(post.id as i64), &all],
        ))
    }
}
