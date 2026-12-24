// SPDX-License-Identifier: AGPL-3.0-or-later

//! The template tags that take a post, `$post` of core's signatures: the
//! global post when none is given, or a post named by its ID. A post named
//! is served as a visitor sees it: of a type that is public, published (an
//! attachment by its parent's status) or one the viewer may read. Any other
//! answers as no post, so a theme never learns more of a draft, a private
//! post or a type of no page than PHP's own page shows the viewer.
//! The filters whose arguments include a post object cross to no extension
//! yet.

use hyscribe_kses::esc_attr;
use hyscribe_model::Post;
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, decode};

use super::{Classic, Scope, Unserved};
use crate::attachment::{Size, image_src, post_status, post_thumbnail_id};
use crate::core_blocks::adjacent_post_link;
use crate::permalinks::permalink;
use crate::post::{post_class, the_title};
use crate::site::Site;

/// The date tags, which differ in the stamp and the default format.
#[derive(Clone, Copy)]
enum Stamp {
    Date,
    Time,
    ModifiedDate,
    ModifiedTime,
}

impl Stamp {
    fn of(name: &str) -> Option<Stamp> {
        Some(match name {
            "get_the_date" => Stamp::Date,
            "get_the_time" => Stamp::Time,
            "get_the_modified_date" => Stamp::ModifiedDate,
            "get_the_modified_time" => Stamp::ModifiedTime,
            _ => return None,
        })
    }

    fn modified(self) -> bool {
        matches!(self, Stamp::ModifiedDate | Stamp::ModifiedTime)
    }

    /// The option holding the format an empty one takes.
    fn option(self) -> &'static str {
        match self {
            Stamp::Date | Stamp::ModifiedDate => "date_format",
            Stamp::Time | Stamp::ModifiedTime => "time_format",
        }
    }

    /// The filter of the tag's answer.
    fn hook(self) -> &'static str {
        match self {
            Stamp::Date => "get_the_date",
            Stamp::Time => "get_the_time",
            Stamp::ModifiedDate => "get_the_modified_date",
            Stamp::ModifiedTime => "get_the_modified_time",
        }
    }
}

/// Whether a viewer sees `post` as a post of its own: of a post type that
/// is public, published (an attachment by its parent's status) or one the
/// viewer may read.
fn visible(site: &dyn Site, post: &Post) -> bool {
    let kind = post.post_type.as_str();
    let public = ["post", "page", "attachment"].contains(&kind)
        || site.post_types().iter().any(|t| t.name == kind && t.public);
    public && (post_status(site, post) == "publish" || site.can_read_post(post.id))
}

/// A list as PHP's array of its items.
fn list(items: impl IntoIterator<Item = Vec<u8>>) -> Value {
    let items = items.into_iter().enumerate();
    Value::Array(
        items
            .map(|(at, item)| (Key::Int(at as i64), Value::String(item)))
            .collect(),
    )
}

impl Classic {
    /// `get_post( $post )`: the global post for none given, else the post
    /// of that ID if a viewer sees it, none for any other.
    fn named_post(&self, scope: &Scope<'_>, arg: Option<&Value>) -> Result<Option<Post>, Unserved> {
        let global = self.post(scope.request);
        let id = match arg {
            Some(Value::Array(_) | Value::Object { .. }) => return Err(Unserved),
            Some(given) if !given.is_empty() => given.to_int(),
            _ => {
                return self
                    .needs_post(scope.request)
                    .map(|post| Some(post.clone()));
            }
        };
        if let Some(own) = global.filter(|own| own.id as i64 == id) {
            return Ok(Some(own.clone()));
        }
        let post = u64::try_from(id).ok().and_then(|id| scope.site.post(id));
        Ok(post.filter(|post| visible(scope.site, post)))
    }

    /// `get_post_thumbnail_id( $post )`: the global post's own, and of any
    /// other the attachment only if a viewer sees it.
    pub(super) fn thumbnail_id(&self, scope: &Scope<'_>, post: &Post) -> u64 {
        let id = post_thumbnail_id(scope.site, Some(post.id));
        let own = self
            .post(scope.request)
            .is_some_and(|own| own.id == post.id);
        let shown = scope.site.post(id).is_none_or(|a| visible(scope.site, &a));
        if own || shown { id } else { 0 }
    }

    /// The conditional tags that take a post.
    pub(super) fn post_conditional(
        &self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Option<bool>, Unserved> {
        if args.len() > 1
            || ![
                "has_post_thumbnail",
                "pings_open",
                "has_excerpt",
                "is_sticky",
            ]
            .contains(&name)
        {
            return Ok(None);
        }
        let site = scope.site;
        let Some(post) = self.named_post(scope, args.first())? else {
            return Ok(Some(apply_filters(name, false, &[&0i64])));
        };
        let id = post.id as i64;
        Ok(Some(match name {
            "has_post_thumbnail" => {
                let has = self.thumbnail_id(scope, &post) != 0;
                apply_filters("has_post_thumbnail", has, &[&id])
            }
            "pings_open" => apply_filters("pings_open", post.ping_status == "open", &[&id]),
            "has_excerpt" => !hyscribe_phpser::is_empty_string(&post.excerpt),
            _ => {
                let stored = site.option("sticky_posts").and_then(|s| decode(&s).ok());
                let ids = stored
                    .as_ref()
                    .and_then(Value::as_array)
                    .unwrap_or_default();
                let sticky = ids.iter().any(|(_, v)| v.to_int() == id);
                apply_filters("is_sticky", sticky, &[&id])
            }
        }))
    }

    /// The tags that answer a value of a post.
    pub(super) fn post_tag(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let site = scope.site;
        let string = Value::String;
        if let Some(stamp) = Stamp::of(name).filter(|_| args.len() <= 2) {
            // No post at all has no date.
            let post = match self.post(scope.request) {
                None if args.len() < 2 => None,
                _ => self.named_post(scope, args.get(1))?,
            };
            return match post {
                Some(post) => self.stamp(scope, &post, stamp, args.first()),
                None => Ok(Value::Bool(false)),
            };
        }
        let one = |at: usize| args.get(at);
        Ok(match (name, args.len()) {
            ("get_the_title", 0..=1) => {
                let post = self.named_post(scope, one(0))?.unwrap_or_default();
                string(the_title(&post))
            }
            // `$leavename` is not ported.
            ("get_permalink" | "get_the_permalink", 0..=1) => {
                match self.named_post(scope, one(0))? {
                    Some(post) => string(permalink(site, &post)),
                    None => Value::Bool(false),
                }
            }
            ("get_post_thumbnail_id", 0..=1) => match self.named_post(scope, one(0))? {
                Some(post) => Value::Int(self.thumbnail_id(scope, &post) as i64),
                None => Value::Int(0),
            },
            ("get_the_post_thumbnail", 0..=3) => {
                let size = one(1).map_or(b"post-thumbnail".to_vec(), Value::to_php_string);
                let attr = one(2).cloned().unwrap_or(Value::String(Vec::new()));
                let post = self.named_post(scope, one(0))?;
                let size = String::from_utf8_lossy(&size);
                match post {
                    Some(post) => string(self.post_thumbnail(scope, &post, &size, &attr)?),
                    None => string(Vec::new()),
                }
            }
            ("get_the_post_thumbnail_url", 0..=2) => {
                let size = one(1).map_or(b"post-thumbnail".to_vec(), Value::to_php_string);
                let size = String::from_utf8_lossy(&size);
                let post = self.named_post(scope, one(0))?;
                let id = post.map_or(0, |post| self.thumbnail_id(scope, &post));
                match image_src(site, id, Size::Named(&size)) {
                    Some((url, ..)) => string(url),
                    None => Value::Bool(false),
                }
            }
            ("get_the_post_thumbnail_caption", 0..=1) => {
                let post = self.named_post(scope, one(0))?;
                let id = post.map_or(0, |post| self.thumbnail_id(scope, &post));
                let caption = site.post(id).filter(|post| post.post_type == "attachment");
                string(caption.map(|post| post.excerpt).unwrap_or_default())
            }
            ("get_post_class", 0..=2) => {
                let post = self.named_post(scope, one(1))?;
                match post {
                    Some(post) => list(
                        self.classes(scope, &post, one(0))
                            .split(|&b| b == b' ')
                            .filter(|c| !c.is_empty())
                            .map(<[u8]>::to_vec),
                    ),
                    None => list(
                        given_classes(one(0))
                            .into_iter()
                            .map(|c| esc_attr(&c).into_bytes()),
                    ),
                }
            }
            ("get_post_mime_type", 0..=1) => match self.named_post(scope, one(0))? {
                Some(post) => string(post.mime_type.into_bytes()),
                None => Value::Bool(false),
            },
            ("get_post_format", 0..=1) => {
                let post = self.named_post(scope, one(0))?;
                let formats = post.filter(|post| post.post_type == "post");
                let terms = formats.map(|post| site.post_terms(post.id, "post_format"));
                match terms.as_deref().and_then(<[_]>::first) {
                    Some(term) => string(
                        term.slug
                            .strip_prefix(b"post-format-")
                            .unwrap_or(&term.slug)
                            .to_vec(),
                    ),
                    None => Value::Bool(false),
                }
            }
            ("get_page_template_slug", 0..=1) => match self.named_post(scope, one(0))? {
                Some(post) => {
                    string(crate::post::page_template_slug(site, post.id).unwrap_or_default())
                }
                None => Value::Bool(false),
            },
            ("get_previous_post_link", 0..=5) => string(self.adjacent_link(scope, true, args)?),
            ("get_next_post_link", 0..=5) => string(self.adjacent_link(scope, false, args)?),
            _ => return Err(Unserved),
        })
    }

    /// The tags that print what they answer, with the text a filter sees.
    pub(super) fn print_post_tag(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Option<Vec<u8>>, Unserved> {
        let format = args.first().map(Value::to_php_string).unwrap_or_default();
        Ok(Some(match (name, args.len()) {
            ("the_time" | "the_modified_time", 0..=1) => {
                let tag = name.replace("the_", "get_the_");
                let time = self.get(scope, &tag, args)?.to_php_string();
                apply_filters(name, time, &[&format])
            }
            ("the_modified_date", 0..=3) => {
                let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
                let date = self.get(
                    scope,
                    "get_the_modified_date",
                    args.get(..1).unwrap_or_default(),
                )?;
                let date = [text(1), date.to_php_string(), text(2)].concat();
                apply_filters(name, date, &[&format, &text(1), &text(2)])
            }
            ("previous_post_link", 0..=5) => self.adjacent_link(scope, true, args)?,
            ("next_post_link", 0..=5) => self.adjacent_link(scope, false, args)?,
            _ => return Ok(None),
        }))
    }

    /// `get_adjacent_post_link( $format, $link, $in_same_term, $excluded_terms,
    /// $taxonomy, $previous )` of the global post; `excluded_terms` is not
    /// ported.
    fn adjacent_link(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        args: &[Value],
    ) -> Result<Vec<u8>, Unserved> {
        if args.get(3).is_some_and(|excluded| !excluded.is_empty()) {
            return Err(Unserved);
        }
        let text =
            |at: usize, default: &[u8]| args.get(at).map_or(default.to_vec(), Value::to_php_string);
        let format = if previous {
            &b"&laquo; %link"[..]
        } else {
            b"%link &raquo;"
        };
        let (format, link) = (text(0, format), text(1, b"%title"));
        let taxonomy = text(4, b"category");
        let same = args.get(2).is_some_and(|same| !same.is_empty());
        let post = self.post(scope.request).cloned().unwrap_or_default();
        let context = &self.renderer(scope, &post).context;
        let taxonomy = same.then_some(&taxonomy[..]);
        Ok(adjacent_post_link(
            context, &format, &link, previous, taxonomy,
        ))
    }

    /// `get_the_date( $format, $post )` and its kin: `get_post_time()` in the
    /// site's zone, an `empty()` format the option's; a Unix time (`U` or
    /// `G`) is not ported.
    fn stamp(
        &self,
        scope: &Scope<'_>,
        post: &Post,
        stamp: Stamp,
        format: Option<&Value>,
    ) -> Result<Value, Unserved> {
        let given = format.map(Value::to_php_string).unwrap_or_default();
        let format = match format.filter(|format| !format.is_empty()) {
            Some(_) => given.clone(),
            None => scope.site.option(stamp.option()).unwrap_or_default(),
        };
        let stored = if stamp.modified() {
            &post.modified
        } else {
            &post.date
        };
        if stored.is_empty() || stored == "0000-00-00 00:00:00" {
            return Ok(Value::Bool(false));
        }
        let zone = self.renderer(scope, post).context.zone();
        let format = String::from_utf8_lossy(&format).into_owned();
        // A Unix time is the stamp plus the zone's offset, an integer.
        let formatted = if matches!(format.as_str(), "U" | "G") {
            let at = |code| crate::date::format(code, stored, zone).parse::<i64>();
            let unix = at("U").unwrap_or_default() + at("Z").unwrap_or_default();
            unix.to_string().into_bytes()
        } else {
            crate::date::format(&format, stored, zone).into_bytes()
        };
        let hook = if stamp.modified() {
            "get_post_modified_time"
        } else {
            "get_post_time"
        };
        let args: [&dyn std::any::Any; 2] = [&format, &false];
        let time = Value::String(apply_filters(hook, formatted, &args));
        let args: [&dyn std::any::Any; 2] = [&given, &(post.id as i64)];
        Ok(apply_filters(stamp.hook(), time, &args))
    }

    /// `get_post_class( $class, $post )` joined by spaces, as the theme's
    /// support for thumbnails decides the `has-post-thumbnail` class.
    pub(super) fn classes(&self, scope: &Scope<'_>, post: &Post, first: Option<&Value>) -> Vec<u8> {
        let given = given_classes(first).join(&b' ');
        let given = String::from_utf8_lossy(&given);
        let classes = post_class(scope.site, Some(scope.request), &given, post);
        // Only a theme that supports thumbnails marks a post with one.
        let marked = given.split_whitespace().any(|c| c == "has-post-thumbnail");
        if (scope.supports)("post-thumbnails") || marked {
            return classes;
        }
        let kept = classes
            .split(|&b| b == b' ')
            .filter(|c| *c != b"has-post-thumbnail");
        kept.collect::<Vec<_>>().join(&b' ')
    }
}

/// The classes `post_class()` is given: an array's values or one string's.
fn given_classes(first: Option<&Value>) -> Vec<Vec<u8>> {
    match first {
        Some(Value::Array(classes)) => classes.iter().map(|(_, c)| c.to_php_string()).collect(),
        Some(class) => class
            .to_php_string()
            .split(u8::is_ascii_whitespace)
            .filter(|c| !c.is_empty())
            .map(<[u8]>::to_vec)
            .collect(),
        None => Vec::new(),
    }
}
