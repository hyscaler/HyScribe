// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags about a post's attachments and its trackback address:
//! `get_trackback_url()`, `wp_attachment_is_image()`, the links to the
//! images next to an attachment and `get_post_gallery()`. A post named is
//! served as [`Classic::named_post`] says, and an attachment next to
//! another only where a viewer sees it. The gallery of a post that asks the
//! visitor for its password is `false`, whereas PHP gives it away.
//!
//! Not ported: the SQL filters PHP's `get_children()` passes none of,
//! the `wp_get_attachment_link` filters of the links (while one is
//! attached the tag is unserved) and a link text of the adjacent image
//! links.

use hyscribe_model::hooks::{apply_filters, has_filter};
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter};
use hyscribe_phpser::Value;

use super::posts::visible;
use super::{Classic, Scope, Unserved};
use crate::attachment::{Size, attachment_is_image};
use crate::permalinks::{Permalinks, permalink};
use crate::post::the_title;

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
    /// its parent, by `menu_order` and ID, as a viewer sees them. A link
    /// text is not ported.
    fn image_link(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let site = scope.site;
        let size = match args.first() {
            None => b"thumbnail".to_vec(),
            Some(Value::Array(_) | Value::Object { .. }) => return Err(Unserved),
            Some(size) => size.to_php_string(),
        };
        if args.get(1).is_some_and(|text| !text.is_empty())
            || has_filter("wp_get_attachment_link")
            || has_filter("wp_get_attachment_link_attributes")
        {
            return Err(Unserved);
        }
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
            let size = String::from_utf8_lossy(&size).into_owned();
            let sized = (!size.is_empty() && size != "none").then_some(Size::Named(&size));
            let alt = vec![("alt", the_title(image))];
            output = self
                .renderer(scope, post)
                .attachment_link(image, sized, true, &alt);
        }
        let hook = if previous {
            "previous_image_link"
        } else {
            "next_image_link"
        };
        let given = Value::String(
            args.first()
                .map_or_else(|| b"thumbnail".to_vec(), Value::to_php_string),
        );
        let text = Value::Bool(false);
        Ok(Value::String(apply_filters(
            hook,
            output,
            &[&(id as i64), &given, &text],
        )))
    }

    /// `get_post_gallery( $post, true )`: the first gallery of the post's
    /// content, a shortcode's before a block's, or `false`; the markup
    /// only. Filtered by `get_post_gallery` with the post's ID and every
    /// gallery found.
    fn post_gallery(&mut self, scope: &Scope<'_>, args: &[Value]) -> Result<Value, Unserved> {
        if args.get(1).is_some_and(Value::is_empty) && args.len() > 1 {
            return Err(Unserved);
        }
        let Some(post) = self.named_post(scope, args.first())? else {
            return Ok(Value::Bool(false));
        };
        let mut renderer = self.renderer(scope, &post);
        let galleries = if renderer.context.password_required(&post) {
            Vec::new()
        } else {
            renderer.post_galleries(&post)
        };
        self.kept(&renderer);
        let first = galleries
            .first()
            .map_or(Value::Bool(false), |gallery| Value::String(gallery.clone()));
        let all = Value::Array(
            galleries
                .into_iter()
                .enumerate()
                .map(|(at, gallery)| (hyscribe_phpser::Key::Int(at as i64), Value::String(gallery)))
                .collect(),
        );
        Ok(apply_filters(
            "get_post_gallery",
            first,
            &[&Value::Int(post.id as i64), &all],
        ))
    }
}
