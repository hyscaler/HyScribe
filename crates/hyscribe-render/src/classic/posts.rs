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
use hyscribe_model::hooks::{apply_filters, has_filter};
use hyscribe_phpser::{Key, Value, decode};

use super::tags::image_size;
use super::{Classic, Scope, Unserved};
use crate::attachment::{attachment_is_image, image_src, metadata, post_status, post_thumbnail_id};
use crate::content::{get_the_content, password_form, wp_link_pages};
use crate::core_blocks::{adjacent_post, adjacent_post_link, cookie_required, taxonomy_exists};
use crate::discussion::pings_open;
use crate::formatting::{contains, explode};
use crate::permalinks::permalink;
use crate::post::{post_class_asking, the_title, wp_post_fields};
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

    fn missing(self, format: Option<&Value>) -> Value {
        let missing = Value::Bool(false);
        if !self.modified() || !hyscribe_model::hooks::has_filter(self.hook()) {
            return missing;
        }
        let format = format.cloned().unwrap_or_else(|| Value::String(Vec::new()));
        apply_filters(self.hook(), missing, &[&format, &Value::Null])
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
pub(crate) fn visible(site: &dyn Site, post: &Post) -> bool {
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

/// The most term IDs an exclusion names.
const MOST_EXCLUDED: usize = 100;

/// What `get_adjacent_post()` answers.
enum Adjacent {
    /// `null`: no post is the global one, or the taxonomy does not exist.
    Unset,
    /// The empty string: no post is adjacent.
    Missing,
    Found(Box<Post>),
}

/// `explode( ' and ' or ',', $excluded_terms )` of a string, each part as
/// `intval()` reads it: the IDs, none checked.
pub fn split_term_ids(list: &[u8]) -> Vec<i64> {
    let split: &[u8] = if contains(list, b" and ") {
        b" and "
    } else {
        b","
    };
    let parts = explode(list, split);
    parts
        .into_iter()
        .map(|part| Value::String(part.to_vec()).to_int())
        .collect()
}

/// `$excluded_terms` of `get_adjacent_post()` as the term IDs it excludes:
/// an array's values, or a string split at ` and ` or `,`, each as
/// `intval()` reads it, passed through `get_{$adjacent}_post_excluded_terms`.
/// An ID that is none (0 or less) excludes no post, and an answer that
/// names more than [`MOST_EXCLUDED`] or is not a list is not ported.
fn excluded_terms(adjacent: &str, given: Option<&Value>) -> Result<Vec<u64>, Unserved> {
    let given = given.cloned().unwrap_or(Value::String(Vec::new()));
    let given = match given {
        Value::Array(_) => given,
        text if text.is_empty() => text,
        text => {
            let ints = split_term_ids(&text.to_php_string()).into_iter();
            let ints = ints
                .enumerate()
                .map(|(at, id)| (Key::Int(at as i64), Value::Int(id)));
            Value::Array(ints.collect())
        }
    };
    let hook = format!("get_{adjacent}_post_excluded_terms");
    let answer = apply_filters(&hook, given, &[]);
    let items = match &answer {
        Value::Array(items) if items.len() <= MOST_EXCLUDED => items,
        other if other.is_empty() => return Ok(Vec::new()),
        _ => return Err(Unserved),
    };
    let mut ids = Vec::new();
    for (_, item) in items {
        if matches!(item, Value::Array(_) | Value::Object { .. }) {
            return Err(Unserved);
        }
        ids.extend(u64::try_from(item.to_int()).ok().filter(|id| *id > 0));
    }
    Ok(ids)
}

impl Classic {
    /// `get_post( $post )`: the global post for none given, else the post
    /// of that ID if a viewer sees it, none for any other.
    pub(super) fn named_post(
        &self,
        scope: &Scope<'_>,
        arg: Option<&Value>,
    ) -> Result<Option<Post>, Unserved> {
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
        if name == "has_block" {
            return self.has_block(scope, args).map(Some);
        }
        if name == "post_password_required" && args.len() <= 1 {
            return self.password_required(scope, args.first()).map(Some);
        }
        if args.len() > 1
            || ![
                "has_post_thumbnail",
                "pings_open",
                "has_excerpt",
                "is_sticky",
                "wp_attachment_is_image",
            ]
            .contains(&name)
        {
            return Ok(None);
        }
        let site = scope.site;
        let post = self.named_post(scope, args.first())?;
        if name == "wp_attachment_is_image" {
            return Ok(Some(
                post.is_some_and(|post| attachment_is_image(site, &post)),
            ));
        }
        let Some(post) = post else {
            return Ok(Some(apply_filters(name, false, &[&0i64])));
        };
        let id = post.id as i64;
        Ok(Some(match name {
            "has_post_thumbnail" => {
                let has = self.thumbnail_id(scope, &post) != 0;
                apply_filters("has_post_thumbnail", has, &[&id])
            }
            "pings_open" => pings_open(site, scope.request.now, &post),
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

    /// `has_block( $block_name, $post )`: the opening of the block in a text,
    /// or in a post's own.
    fn has_block(&self, scope: &Scope<'_>, args: &[Value]) -> Result<bool, Unserved> {
        let ([Value::String(name)] | [Value::String(name), _]) = args else {
            return Err(Unserved);
        };
        let content = match args.get(1) {
            Some(Value::String(content)) => content.clone(),
            post => self.named_post(scope, post)?.unwrap_or_default().content,
        };
        let name = match contains(name, b"/") {
            true => name.clone(),
            false => [&b"core/"[..], name].concat(),
        };
        let opens = |name: &[u8]| contains(&content, &[b"<!-- wp:", name, b" "].concat());
        Ok(opens(&name) || name.strip_prefix(b"core/").is_some_and(opens))
    }

    /// `post_password_required( $post )`. A post this visitor may not see is
    /// not served, so nothing tells it from a missing one.
    fn password_required(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<bool, Unserved> {
        if given.is_none_or(Value::is_empty) && self.post(scope.request).is_none() {
            return Ok(false);
        }
        let post = self.named_post(scope, given)?.ok_or(Unserved)?;
        Ok(self.asks(scope, &post))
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
                None if args.get(1).is_none_or(Value::is_empty) => None,
                _ => self.named_post(scope, args.get(1))?,
            };
            return match post {
                Some(post) => Ok(self.stamp(scope, &post, stamp, args.first())),
                None => Ok(stamp.missing(args.first())),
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
                let size = one(1).cloned();
                let size = size.unwrap_or(string(b"post-thumbnail".to_vec()));
                let attr = one(2).cloned().unwrap_or(Value::String(Vec::new()));
                match self.named_post(scope, one(0))? {
                    Some(post) => string(self.post_thumbnail(scope, &post, size, &attr)?),
                    None => string(Vec::new()),
                }
            }
            ("get_the_post_thumbnail_url", 0..=2) => {
                let given = one(1)
                    .cloned()
                    .unwrap_or(string(b"post-thumbnail".to_vec()));
                let mut name = String::new();
                let size = image_size(&given, &mut name)?;
                let post = self.named_post(scope, one(0))?;
                let id = post
                    .as_ref()
                    .map_or(0, |post| self.thumbnail_id(scope, post));
                // `wp_get_attachment_image_url()`: the filtered image's URL.
                let image = match image_src(site, id, size) {
                    Some((url, width, height, intermediate)) => Value::Array(
                        [
                            string(url),
                            Value::Int(width),
                            Value::Int(height),
                            Value::Bool(intermediate),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(at, part)| (Key::Int(at as i64), part))
                        .collect(),
                    ),
                    None => Value::Bool(false),
                };
                let image = match id {
                    0 => image,
                    id => apply_filters(
                        "wp_get_attachment_image_src",
                        image,
                        &[&(id as i64), &given, &false],
                    ),
                };
                let url = match &image {
                    Value::Array(parts) => parts.first().map(|(_, url)| url.clone()),
                    _ => None,
                };
                let url = url.unwrap_or(Value::Bool(false));
                // The post is handed as its ID, not as an object.
                let post_id = Value::Int(post.map_or(0, |post| post.id as i64));
                match id {
                    0 => Value::Bool(false),
                    _ => apply_filters("post_thumbnail_url", url, &[&post_id, &given]),
                }
            }
            ("get_the_post_thumbnail_caption", 0..=1) => {
                let post = self.named_post(scope, one(0))?;
                let id = post.map_or(0, |post| self.thumbnail_id(scope, &post));
                let caption = site.post(id).filter(|post| post.post_type == "attachment");
                string(caption.map(|post| post.excerpt).unwrap_or_default())
            }
            ("get_the_password_form", 0..=1) => {
                let post = self.named_post(scope, one(0))?.ok_or(Unserved)?;
                string(password_form(&self.renderer(scope, &post), &post))
            }
            ("wp_get_attachment_caption", 0..=1) => match self.named_post(scope, one(0))? {
                Some(post) if post.post_type == "attachment" => {
                    let id = post.id as i64;
                    string(apply_filters(name, post.excerpt, &[&id]))
                }
                _ => Value::Bool(false),
            },
            ("wp_get_post_parent_id", 0..=1) => match self.named_post(scope, one(0))? {
                Some(post) => Value::Int(post.parent as i64),
                None => Value::Bool(false),
            },
            ("wp_get_attachment_metadata", 0..=1) => {
                let post = self.named_post(scope, one(0))?;
                let stored = post.and_then(|post| metadata(site, post.id));
                match stored {
                    Some(Value::Array(fields)) if !fields.is_empty() => Value::Array(fields),
                    _ => Value::Bool(false),
                }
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
                        super::given_classes(one(0))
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
            ("get_the_content", 0..=3) => {
                let text = match one(0) {
                    None | Some(Value::Null) => None,
                    Some(Value::Array(_) | Value::Object { .. }) => return Err(Unserved),
                    Some(text) => Some(text.to_php_string()),
                };
                let strip = one(1).is_some_and(|strip| !strip.is_empty());
                match self.named_post(scope, one(2))? {
                    Some(post) => {
                        let renderer = self.renderer(scope, &post);
                        string(get_the_content(&renderer, &post, text.as_deref(), strip))
                    }
                    None => string(Vec::new()),
                }
            }
            ("get_post_field", 1..=3) => {
                if one(2).is_some_and(|how| {
                    ![&b"display"[..], b"raw"].contains(&&how.to_php_string()[..])
                }) {
                    return Err(Unserved);
                }
                let field = one(0).map(Value::to_php_string).unwrap_or_default();
                let Some(post) = self.named_post(scope, one(1))? else {
                    return Ok(string(Vec::new()));
                };
                match &field[..] {
                    b"post_author" => string(post.author.to_string().into_bytes()),
                    // A protected post's excerpt is not shown to the visitor.
                    b"post_excerpt" if self.asks(scope, &post) => string(Vec::new()),
                    b"post_excerpt" => string(post.excerpt),
                    _ => return Err(Unserved),
                }
            }
            ("wp_link_pages", 0..=1) => string(self.link_pages(scope, one(0))?.0),
            ("get_adjacent_post", 0..=4) => {
                let previous = one(2).is_none_or(|previous| !previous.is_empty());
                self.adjacent_tag(scope, previous, (one(0), one(1), one(3)))?
            }
            ("get_previous_post", 0..=3) => {
                self.adjacent_tag(scope, true, (one(0), one(1), one(2)))?
            }
            ("get_next_post", 0..=3) => {
                self.adjacent_tag(scope, false, (one(0), one(1), one(2)))?
            }
            ("get_previous_post_link", 0..=5) => string(self.adjacent_link(scope, true, args)?),
            ("get_next_post_link", 0..=5) => string(self.adjacent_link(scope, false, args)?),
            _ => {
                if let Some(terms) = self.terms_tag(scope, name, args)? {
                    return Ok(terms);
                }
                return self.media_tag(scope, name, args)?.ok_or(Unserved);
            }
        })
    }

    /// Both modes of `the_modified_date()` filter the date with its wrappers.
    pub(super) fn modified_date(&self, scope: &Scope<'_>, args: &[Value]) -> Vec<u8> {
        let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
        let (before, after) = (text(1), text(2));
        let date = self.own_stamp(scope, Stamp::ModifiedDate, args.first());
        let date = [&before[..], &date, &after].concat();
        if has_filter("the_modified_date") {
            apply_filters("the_modified_date", date, &[&text(0), &before, &after])
        } else {
            date
        }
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
            ("the_time", 0..=1) => {
                let time = self.own_stamp(scope, Stamp::Time, args.first());
                apply_filters(name, time, &[&format])
            }
            ("the_modified_time", 0..=1) => {
                let time = self.own_stamp(scope, Stamp::ModifiedTime, args.first());
                apply_filters(name, time, &[&format])
            }
            ("the_modified_date", 0..=4) => {
                let date = self.modified_date(scope, args);
                // With a false `$display` the date is only returned.
                if args.get(3).is_some_and(Value::is_empty) {
                    Vec::new()
                } else {
                    date
                }
            }
            ("previous_post_link", 0..=5) => self.adjacent_link(scope, true, args)?,
            ("next_post_link", 0..=5) => self.adjacent_link(scope, false, args)?,
            _ => return Ok(None),
        }))
    }

    /// `get_adjacent_post( $in_same_term, $excluded_terms, $previous,
    /// $taxonomy )` of the global post, `taxonomy` `category` for none.
    fn adjacent(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        (same, excluded, taxonomy): (bool, Option<&Value>, Option<&Value>),
    ) -> Result<Adjacent, Unserved> {
        let Some(post) = self.post(scope.request) else {
            return Ok(Adjacent::Unset);
        };
        let taxonomy = match taxonomy {
            Some(Value::Array(_) | Value::Object { .. }) => return Err(Unserved),
            Some(taxonomy) => taxonomy.to_php_string(),
            None => b"category".to_vec(),
        };
        if !taxonomy_exists(scope.site, &String::from_utf8_lossy(&taxonomy)) {
            return Ok(Adjacent::Unset);
        }
        let hook = if previous { "previous" } else { "next" };
        let excluded = excluded_terms(hook, excluded)?;
        let context = &self.renderer(scope, post).context;
        let taxonomy = same.then_some(&taxonomy[..]);
        let found = adjacent_post(context, post, previous, taxonomy, &excluded);
        Ok(match found.filter(|found| visible(scope.site, found)) {
            Some(found) => Adjacent::Found(Box::new(found)),
            None => Adjacent::Missing,
        })
    }

    /// `get_adjacent_post()` and its kin as a theme is handed the answer:
    /// `null`, the empty string, or the post as [`Classic::shown`] has it.
    fn adjacent_tag(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        (same, excluded, taxonomy): (Option<&Value>, Option<&Value>, Option<&Value>),
    ) -> Result<Value, Unserved> {
        let same = same.is_some_and(|same| !same.is_empty());
        Ok(
            match self.adjacent(scope, previous, (same, excluded, taxonomy))? {
                Adjacent::Unset => Value::Null,
                Adjacent::Missing => Value::String(Vec::new()),
                Adjacent::Found(post) => self.shown(scope, &post),
            },
        )
    }

    /// Whether `post` asks this visitor for its password.
    fn asks(&self, scope: &Scope<'_>, post: &Post) -> bool {
        self.renderer(scope, post).context.password_required(post)
    }

    /// `wp_link_pages( $args )` of the global post: the markup, and whether
    /// it is echoed.
    pub(super) fn link_pages(
        &self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Vec<u8>, bool), Unserved> {
        let post = self.needs_post(scope.request)?;
        let given = given.cloned().unwrap_or(Value::Null);
        wp_link_pages(&self.renderer(scope, post), post, &given)
    }

    /// A post as a theme is handed it, `WP_Post`'s fields as the hooks see
    /// them, but with `post_password` always empty, and `post_content` and
    /// `post_excerpt` empty where the post asks this visitor for its password,
    /// which the field `password_required` says.
    fn shown(&self, scope: &Scope<'_>, post: &Post) -> Value {
        let asks = self.asks(scope, post);
        let mut post = post.clone();
        post.password.clear();
        if asks {
            post.content.clear();
            post.excerpt.clear();
        }
        let mut fields = wp_post_fields(&post);
        fields.push((
            Key::String(b"password_required".to_vec()),
            Value::Bool(asks),
        ));
        Value::Object {
            class: b"WP_Post".to_vec(),
            properties: fields,
        }
    }

    /// `get_adjacent_post_link( $format, $link, $in_same_term,
    /// $excluded_terms, $taxonomy, $previous )` of the global post.
    pub(super) fn adjacent_link(
        &self,
        scope: &Scope<'_>,
        previous: bool,
        args: &[Value],
    ) -> Result<Vec<u8>, Unserved> {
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
        let hook = if previous { "previous" } else { "next" };
        let excluded = excluded_terms(hook, args.get(3))?;
        let post = self.post(scope.request).cloned().unwrap_or_default();
        let context = &self.renderer(scope, &post).context;
        // An attachment's previous link goes to its parent, whatever the taxonomy.
        let known = taxonomy_exists(scope.site, &String::from_utf8_lossy(&taxonomy));
        if !known && !(previous && scope.request.attachment) {
            return Ok(Vec::new());
        }
        let taxonomy = same.then_some(&taxonomy[..]);
        let excluded = (taxonomy, &excluded[..]);
        adjacent_post_link(context, &format, &link, previous, excluded).ok_or(Unserved)
    }

    /// [`stamp`](Self::stamp) of the global post, as text: no post has none.
    fn own_stamp(&self, scope: &Scope<'_>, stamp: Stamp, format: Option<&Value>) -> Vec<u8> {
        let post = self.post(scope.request);
        let stamped = post.map(|post| self.stamp(scope, post, stamp, format));
        stamped
            .unwrap_or_else(|| stamp.missing(format))
            .to_php_string()
    }

    /// `get_the_date( $format, $post )` and its kin: `get_post_time()` in the
    /// site's zone, an `empty()` format the option's; a Unix time (`U` or
    /// `G`) is not ported.
    fn stamp(&self, scope: &Scope<'_>, post: &Post, stamp: Stamp, format: Option<&Value>) -> Value {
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
            return Value::Bool(false);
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
        apply_filters(stamp.hook(), time, &args)
    }

    /// `get_post_class( $class, $post )` joined by spaces, as the theme's
    /// support for thumbnails decides the `has-post-thumbnail` class.
    pub(super) fn classes(&self, scope: &Scope<'_>, post: &Post, first: Option<&Value>) -> Vec<u8> {
        let given = super::given_classes(first).join(&b' ');
        let given = String::from_utf8_lossy(&given);
        // The password checked within the request's cap.
        let cookie = cookie_required(&self.cookie_checks, scope.request, &post.password);
        let required = crate::post::password_required(post, cookie, None);
        let classes = post_class_asking(scope.site, Some(scope.request), &given, post, required);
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
