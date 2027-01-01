// SPDX-License-Identifier: AGPL-3.0-or-later

//! The template tags of the global post and of the page beyond the loop:
//! titles, links, content, excerpts, thumbnails, tags, site information,
//! archive and search titles, pagination and the escaping functions a
//! template calls on what the host answers. A filter whose arguments
//! include a post object crosses to no extension yet.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_model::{Post, Term, User};
use hyscribe_phpser::{Key, Value, is_empty_string, remove_query_arg};

use super::inline_script::inline_script_tag;
use super::navigation::navigation_markup;
use super::{Classic, Scope, Unserved};
use crate::attachment::{ImageOptions, post_thumbnail_id, wp_get_attachment_image};
use crate::content::wp_link_pages;
use crate::core_blocks::cookie_required;
use crate::core_blocks::{Look, Style, Thread, comments_open_at, open_comment_form};
use crate::excerpt::EXCERPT_LENGTH;
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_chars, encode_ampersands, wptexturize};
use crate::media::Loading;
use crate::permalinks::{Permalinks, author_posts_url, feed_link, permalink, term_link};
use crate::post::{post_class_asking, the_title};
use crate::query_pagination::{home_path, is_single, link, pagenum_link};
use crate::site::{Archive, Request, Site};
use crate::template::Renderer;
use crate::title::archive_title;

/// The post types whose edit screen is `post.php`.
const EDITED: [&str; 3] = ["post", "page", "attachment"];

impl Classic {
    /// The global post.
    pub(super) fn post<'r>(&self, request: &'r Request) -> Option<&'r Post> {
        request.posts.get(self.global)
    }

    /// The global post, for a tag that needs one: PHP's answer without
    /// one is not ported.
    pub(super) fn needs_post<'r>(&self, request: &'r Request) -> Result<&'r Post, Unserved> {
        self.post(request).ok_or(Unserved)
    }

    /// `$authordata`: the global post's author once `setup_postdata()` has
    /// run, else `queried`, the author archive's user.
    fn authordata(
        &self,
        site: &dyn Site,
        request: &Request,
        queried: &Option<User>,
    ) -> Option<User> {
        match self.post(request).filter(|_| self.set_up) {
            Some(post) => site.user(post.author),
            None => queried.clone(),
        }
    }

    /// The page's image counts, in the main loop while it runs.
    fn loop_loading(&self) -> Loading {
        let mut loading = self.loading.clone();
        loading.in_the_loop = self.in_the_loop;
        loading
    }

    /// A renderer of `post` as the global post, counting on from the
    /// page's tags so far.
    pub(super) fn renderer<'a>(&self, scope: &Scope<'a>, post: &Post) -> Renderer<'a> {
        let mut renderer = Renderer::new(scope.theme, scope.site, scope.request);
        renderer.context.post_id = Some(post.id);
        renderer.context.loading = self.loop_loading();
        self.carry(&mut renderer);
        renderer
    }

    /// Hands `renderer` the page's state that [`Classic::kept`] keeps.
    pub(super) fn carry(&self, renderer: &mut Renderer<'_>) {
        renderer.autop_restored = self.autop_restored;
        renderer.unique_id = self.unique_id;
        renderer.nav_printed = self.printed.clone();
        renderer.elements_id = self.elements_id;
        renderer.duotone = self.duotone.clone();
        renderer.context.cookie_checks = std::sync::Arc::clone(&self.cookie_checks);
    }

    /// Keeps what `renderer` changed of the page's state.
    pub(super) fn kept(&mut self, renderer: &Renderer<'_>) {
        self.autop_restored = renderer.autop_restored;
        self.unique_id = renderer.unique_id;
        self.printed = renderer.nav_printed.clone();
        self.elements_id = renderer.elements_id;
        self.duotone = renderer.duotone.clone();
        self.block_rules.extend_from_slice(&renderer.assets.rules);
        // Only the core blocks' own: the loaded block theme's `-theme`
        // handles and its blocks' stylesheets are not a classic theme's.
        let core = crate::theme::core_style_handles();
        for handle in &renderer.assets.styles {
            if core.contains(handle) && !self.block_styles.contains(handle) {
                self.block_styles.push(handle.clone());
            }
        }
    }

    /// The conditional tags of the global post.
    pub(super) fn is_post(
        &self,
        site: &dyn Site,
        request: &Request,
        name: &str,
        args: &[Value],
    ) -> Result<bool, Unserved> {
        if name == "post_type_supports" {
            return match args {
                [post_type, feature] => Ok(post_type_supports(
                    &post_type.to_php_string(),
                    &feature.to_php_string(),
                )),
                _ => Err(Unserved),
            };
        }
        // The global post's only: a post given is not ported.
        if !args.iter().all(Value::is_empty) {
            return Err(Unserved);
        }
        if name == "have_comments" {
            return Ok(self.comments.as_ref().is_some_and(Thread::have_comments));
        }
        let post = self.needs_post(request)?;
        Ok(match name {
            "has_post_thumbnail" => {
                let has = post_thumbnail_id(site, Some(post.id)) != 0;
                apply_filters("has_post_thumbnail", has, &[&(post.id as i64)])
            }
            "has_tag" => !site.post_terms(post.id, "post_tag").is_empty(),
            "has_category" => !site.post_terms(post.id, "category").is_empty(),
            "pings_open" => {
                let open = post.ping_status == "open";
                apply_filters("pings_open", open, &[&(post.id as i64)])
            }
            "comments_open" => {
                let option = |name: &str| site.option(name).unwrap_or_default();
                let close = (
                    &*option("close_comments_for_old_posts"),
                    &*option("close_comments_days_old"),
                );
                let at = (&*post.comment_status, &*post.post_type, &*post.date_gmt);
                let open = comments_open_at(close, at, request.now);
                apply_filters("comments_open", open, &[&(post.id as i64)])
            }
            _ => return Err(Unserved),
        })
    }

    /// The tags that print, beyond the page's own.
    pub(super) fn print_tag(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Vec<u8>, Unserved> {
        let (site, request) = (scope.site, scope.request);
        let text = |at: usize| args.get(at).map(Value::to_php_string);
        let first = text(0).unwrap_or_default();
        Ok(match (name, args.len()) {
            ("bloginfo", 1) => get_bloginfo(site, &Value::String(first), true)?,
            ("esc_url", 1) => esc_url(&first),
            ("esc_attr", 1) => esc_attr(&first).into_bytes(),
            ("esc_html", 1) => esc_html(&first).into_bytes(),
            ("wp_kses_post", 1) => {
                let host = crate::link::host(&site.option("siteurl").unwrap_or_default());
                crate::kses::wp_kses_post(&first, &host)
            }
            ("the_title", 0..=2) => {
                let title = the_title(self.needs_post(request)?);
                if title.is_empty() {
                    return Ok(Vec::new());
                }
                [
                    text(0).unwrap_or_default(),
                    title,
                    text(1).unwrap_or_default(),
                ]
                .concat()
            }
            ("the_permalink", 0) => esc_url(&permalink(site, self.needs_post(request)?)),
            ("post_class", 0 | 1) => {
                let post = self.needs_post(request)?;
                let given = match args.first() {
                    Some(Value::Array(classes)) => {
                        let classes = classes.iter().map(|(_, class)| class.to_php_string());
                        classes.collect::<Vec<_>>().join(&b' ')
                    }
                    Some(class) => class.to_php_string(),
                    None => Vec::new(),
                };
                let given = String::from_utf8_lossy(&given);
                // The password checked within the request's cap.
                let required = cookie_required(&self.cookie_checks, request, &post.password);
                let mut classes = post_class_asking(site, Some(request), &given, post, required);
                // Only a theme that supports thumbnails marks a post with one.
                let marked = given.split_whitespace().any(|c| c == "has-post-thumbnail");
                if !(scope.supports)("post-thumbnails") && !marked {
                    let kept = classes
                        .split(|&b| b == b' ')
                        .filter(|c| *c != b"has-post-thumbnail");
                    classes = kept.collect::<Vec<_>>().join(&b' ');
                }
                [&b"class=\""[..], esc_attr(&classes).as_bytes(), b"\""].concat()
            }
            ("the_content", 0) => {
                let post = self.needs_post(request)?;
                let mut renderer = self.renderer(scope, post);
                let content = renderer.the_content(post);
                self.kept(&renderer);
                content
            }
            ("the_excerpt", 0) => {
                let post = self.needs_post(request)?;
                let mut renderer = self.renderer(scope, post);
                let excerpt = renderer.the_excerpt_filtered(post, EXCERPT_LENGTH);
                self.kept(&renderer);
                excerpt
            }
            ("wp_link_pages", 0) => {
                let post = self.needs_post(request)?;
                wp_link_pages(&self.renderer(scope, post), post)
            }
            ("the_tags", 0..=3) => {
                let post = self.needs_post(request)?;
                let before = label(args, b"Tags: ");
                let separator = text(1).unwrap_or_else(|| b", ".to_vec());
                let after = text(2).unwrap_or_default();
                tag_list(site, post, (&before, &separator, &after)).unwrap_or_default()
            }
            ("edit_post_link", 0..=5) => self.edit_post_link(scope, args)?,
            ("the_posts_pagination", 0 | 1) => self.posts_pagination(scope, args.first())?,
            ("the_post_navigation", 0 | 1) => self.post_navigation(scope, args.first())?,
            ("the_post_thumbnail", 0..=2) => {
                let size = args
                    .first()
                    .map_or(b"post-thumbnail".to_vec(), Value::to_php_string);
                let attr = args.get(1).cloned().unwrap_or(Value::String(Vec::new()));
                self.post_thumbnail(scope, &String::from_utf8_lossy(&size), &attr)?
            }
            ("comments_template", 0) => {
                self.comments_template(scope)?;
                Vec::new()
            }
            ("get_search_form", 0 | 1) => match self.search_form(scope, args.first())? {
                (Value::String(form), true) => form,
                (Value::String(_), false) => Vec::new(),
                // The theme renders its `searchform.php` through `get`.
                _ => return Err(Unserved),
            },
            ("wp_print_inline_script_tag", 1 | 2) => inline_script_tag(&first, args.get(1))?,
            ("wp_list_comments", 0 | 1) => {
                let mut style = Style {
                    avatar: 32,
                    ol: false,
                };
                for (key, value) in args.first().and_then(Value::as_array).unwrap_or_default() {
                    match (key_name(key), value) {
                        (b"style", Value::String(kind)) if kind == b"ol" || kind == b"ul" => {
                            style.ol = kind == b"ol";
                        }
                        (b"avatar_size", size) => style.avatar = size.to_int(),
                        (b"short_ping", _) => {}
                        _ => return Err(Unserved),
                    }
                }
                // Comments are only set up over a global post.
                let (Some(thread), Some(post)) = (&self.comments, self.post(request)) else {
                    return Ok(Vec::new());
                };
                thread
                    .list(&self.renderer(scope, post).context, &style)
                    .into_bytes()
            }
            ("the_comments_navigation", 0) => {
                let thread = self.comments.as_ref().filter(|t| t.pages() > 1);
                let (Some(thread), Some(post)) = (thread, self.post(request)) else {
                    return Ok(Vec::new());
                };
                let context = &self.renderer(scope, post).context;
                let mut links = String::new();
                if let Some(older) = thread.older(context, "Older comments") {
                    links.push_str(&format!("<div class=\"nav-previous\">{older}</div>"));
                }
                if let Some(newer) = thread.newer(context, "Newer comments") {
                    links.push_str(&format!("<div class=\"nav-next\">{newer}</div>"));
                }
                let labels = (&b"Comments navigation"[..], &b"Comments"[..]);
                navigation_markup(links.as_bytes(), b"comment-navigation", labels.0, labels.1)?
            }
            ("comment_form", 0 | 1) => {
                let mut explicit = Vec::new();
                for (key, value) in args.first().and_then(Value::as_array).unwrap_or_default() {
                    let value = String::from_utf8_lossy(&value.to_php_string()).into_owned();
                    let name = match key_name(key) {
                        b"title_reply" => "title_reply",
                        b"title_reply_before" => "title_reply_before",
                        b"title_reply_after" => "title_reply_after",
                        _ => return Err(Unserved),
                    };
                    explicit.push((name, value));
                }
                let look = Look {
                    args: explicit,
                    block: None,
                };
                let post = self.needs_post(request)?;
                open_comment_form(&self.renderer(scope, post).context, Some(post), &look)
            }
            ("the_archive_title", 0..=2) => {
                let title = self.archive_title(scope);
                [
                    text(0).unwrap_or_default(),
                    title,
                    text(1).unwrap_or_default(),
                ]
                .concat()
            }
            ("the_archive_description", 0..=2) => {
                // Of a term, only one without a description is ported; an
                // author's is `$authordata`'s, as is.
                match &request.archive {
                    Some(Archive::Term(_, Some(term))) if !term.description.is_empty() => {
                        return Err(Unserved);
                    }
                    Some(Archive::Author(_, queried)) => {
                        let user = self.authordata(site, request, queried);
                        match user.filter(|user| !user.description.is_empty()) {
                            Some(user) => [
                                text(0).unwrap_or_default(),
                                user.description,
                                text(1).unwrap_or_default(),
                            ]
                            .concat(),
                            None => Vec::new(),
                        }
                    }
                    _ => Vec::new(),
                }
            }
            ("previous_posts_link", 0 | 1) => {
                let paged = paged(request);
                if is_single(request) || paged <= 1 {
                    return Ok(Vec::new());
                }
                let label = label(args, b"&laquo; Previous Page");
                let href = pagenum(site, request, paged - 1)?;
                let attributes = apply_filters("previous_posts_link_attributes", Vec::new(), &[]);
                link(&href, &attributes, &encode_ampersands(&label, false))
            }
            ("next_posts_link", 0..=2) => {
                let max = args.get(1).map_or(0, Value::to_int);
                let max = if max == 0 {
                    request.max_pages as i64
                } else {
                    max
                };
                let next = paged(request).max(1) + 1;
                if is_single(request) || next as i64 > max {
                    return Ok(Vec::new());
                }
                let label = label(args, b"Next Page &raquo;");
                let href = pagenum(site, request, next)?;
                let attributes = apply_filters("next_posts_link_attributes", Vec::new(), &[]);
                link(&href, &attributes, &encode_ampersands(&label, false))
            }
            // A tag that answers a value prints it, as `echo` would.
            _ => {
                return self
                    .get(scope, name, args)
                    .map(|value| value.to_php_string());
            }
        })
    }

    /// The tags that answer a value, beyond the page's own.
    pub(super) fn get_tag(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let (site, request) = (scope.site, scope.request);
        let string = Value::String;
        Ok(match (name, args) {
            ("get_bloginfo", [show]) => string(get_bloginfo(site, show, false)?),
            ("get_bloginfo", [show, filter]) => {
                let display = filter.to_php_string() == b"display";
                string(get_bloginfo(site, show, display)?)
            }
            ("home_url", []) => string(home_url(site, b"")),
            ("home_url", [Value::String(path)]) => string(home_url(site, path)),
            ("get_the_ID", []) => self
                .post(request)
                .map_or(Value::Bool(false), |post| Value::Int(post.id as i64)),
            ("get_the_title", []) => string(the_title(self.needs_post(request)?)),
            ("comments_template", []) => self.comments_template(scope)?,
            ("get_search_form", [] | [_]) => self.search_form(scope, args.first())?.0,
            ("get_edit_post_link", []) => self.edit_link(scope)?.map_or(Value::Null, string),
            ("get_permalink", []) => string(permalink(site, self.needs_post(request)?)),
            ("get_post_type", []) => string(self.needs_post(request)?.post_type.clone().into()),
            ("get_the_post_thumbnail", [] | [Value::Null] | [Value::Null, _]) => {
                let size = args
                    .get(1)
                    .map_or(b"post-thumbnail".to_vec(), Value::to_php_string);
                let attr = Value::String(Vec::new());
                string(self.post_thumbnail(scope, &String::from_utf8_lossy(&size), &attr)?)
            }
            ("get_search_query", [] | [_]) => {
                let query = apply_filters("get_search_query", request.search_query.clone(), &[]);
                match args.first() {
                    Some(escaped) if escaped.is_empty() => string(query),
                    _ => string(esc_attr(&query).into_bytes()),
                }
            }
            ("get_comments_number", []) => {
                let post = self.needs_post(request)?;
                let count = post.comment_count.to_string().into_bytes();
                string(apply_filters(
                    "get_comments_number",
                    count,
                    &[&(post.id as i64)],
                ))
            }
            // `$wp_query->max_num_pages`.
            ("max_num_pages", []) => Value::Int(request.max_pages as i64),
            // In English.
            ("wp_get_list_item_separator", []) => string(b", ".to_vec()),
            ("get_the_tag_list", _) if args.len() <= 3 => {
                let post = self.needs_post(request)?;
                let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
                let list = tag_list(site, post, (&text(0), &text(1), &text(2)));
                list.map_or(Value::Bool(false), string)
            }
            ("get_the_category_list", _) if args.len() <= 2 => {
                let post = self.needs_post(request)?;
                let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
                string(category_list(site, post, (&text(0), &text(1)))?)
            }
            ("get_the_date", [] | [_]) => match self.post(request) {
                Some(post) => self.the_date(scope, post, args.first())?,
                None => Value::Bool(false),
            },
            ("get_the_author", []) => {
                let user = self.author(site, request);
                let name = user.map(|user| user.display_name).unwrap_or_default();
                string(apply_filters("the_author", name, &[]))
            }
            ("get_the_author_meta", [field] | [field, Value::Bool(false)]) => {
                self.author_meta(site, request, &field.to_php_string())?
            }
            ("get_author_posts_url", [id] | [id, Value::String(_)]) => {
                let nicename = args.get(1).map(Value::to_php_string).unwrap_or_default();
                if !nicename.is_empty() {
                    return Err(Unserved);
                }
                let id = id.to_int();
                let user = u64::try_from(id).ok().and_then(|id| site.user(id));
                let nicename = user.map(|user| user.nicename).unwrap_or_default();
                let link = author_posts_url(site, id);
                let args: [&dyn std::any::Any; 2] = [&id, &nicename];
                string(apply_filters("author_link", link, &args))
            }
            _ => return Err(Unserved),
        })
    }

    /// `comments_template()` on a post shown on its own: the theme's
    /// `comments.php`. Core's compat template and passwords are not ported.
    fn comments_template(&mut self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let request = scope.request;
        let Some(post) = self.post(request).filter(|_| request.singular) else {
            return Ok(Value::Null);
        };
        if !(scope.has_template)("comments.php") || !post.password.is_empty() {
            return Err(Unserved);
        }
        let thread = Thread::of(&self.renderer(scope, post).context, post);
        self.comments = Some(thread);
        Ok(Value::String(b"comments.php".to_vec()))
    }

    /// `get_edit_post_link()` of the global post, none for a user who may
    /// not edit it; another post type's is not ported.
    fn edit_link(&self, scope: &Scope<'_>) -> Result<Option<Vec<u8>>, Unserved> {
        let post = self.needs_post(scope.request)?;
        if !EDITED.contains(&post.post_type.as_str()) {
            return Err(Unserved);
        }
        let Some(link) = scope.site.edit_post_link(post.id) else {
            return Ok(None);
        };
        let args: [&dyn std::any::Any; 2] = [&(post.id as i64), &"display".to_string()];
        Ok(Some(apply_filters("get_edit_post_link", link, &args)))
    }

    /// `edit_post_link( $text, $before, $after, $post, $css_class )` of the
    /// global post.
    fn edit_post_link(&self, scope: &Scope<'_>, args: &[Value]) -> Result<Vec<u8>, Unserved> {
        let id = self.needs_post(scope.request)?.id as i64;
        // `$post` names the global post, or none.
        if args
            .get(3)
            .is_some_and(|post| ![0, id].contains(&post.to_int()))
        {
            return Err(Unserved);
        }
        let Some(url) = self.edit_link(scope)? else {
            return Ok(Vec::new());
        };
        let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
        let label = match args.first() {
            None | Some(Value::Null) => b"Edit This".to_vec(),
            Some(label) => label.to_php_string(),
        };
        let class = args
            .get(4)
            .map_or(b"post-edit-link".to_vec(), Value::to_php_string);
        let link = [
            &b"<a class=\""[..],
            esc_attr(&class).as_bytes(),
            b"\" href=\"",
            &esc_url(&url),
            b"\">",
            &label,
            b"</a>",
        ]
        .concat();
        let filters: [&dyn std::any::Any; 2] = [&id, &label];
        let link = apply_filters("edit_post_link", link, &filters);
        Ok([text(1), link, text(2)].concat())
    }

    /// `$authordata` as the template tags read it: the queried author's on
    /// their archive until a post is set up.
    fn author(&self, site: &dyn Site, request: &Request) -> Option<User> {
        let queried = match &request.archive {
            Some(Archive::Author(_, queried)) => queried.clone(),
            _ => None,
        };
        self.authordata(site, request, &queried)
    }

    /// `get_the_author_meta( $field )` of `$authordata`: a user's columns
    /// and the meta the host reads; other meta is not ported.
    fn author_meta(
        &self,
        site: &dyn Site,
        request: &Request,
        field: &[u8],
    ) -> Result<Value, Unserved> {
        let field = match field {
            b"login" | b"pass" | b"nicename" | b"email" | b"url" | b"registered"
            | b"activation_key" | b"status" => [b"user_", field].concat(),
            _ => field.to_vec(),
        };
        let user = self.author(site, request);
        let id = user.as_ref().map_or(0, |user| user.id as i64);
        let value = match (&user, &field[..]) {
            (None, _) => Value::String(Vec::new()),
            (Some(user), b"ID") => Value::Int(user.id as i64),
            (Some(user), b"display_name") => Value::String(user.display_name.clone()),
            (Some(user), b"user_nicename") => Value::String(user.nicename.clone()),
            (Some(user), b"user_login") => Value::String(user.login.clone()),
            (Some(user), b"user_url") => Value::String(user.url.clone()),
            (Some(user), b"first_name") => Value::String(user.first_name.clone()),
            (Some(user), b"last_name") => Value::String(user.last_name.clone()),
            (Some(user), b"description") => Value::String(user.description.clone()),
            _ => return Err(Unserved),
        };
        let hook = format!("get_the_author_{}", String::from_utf8_lossy(&field));
        let args: [&dyn std::any::Any; 2] = [&id, &false];
        Ok(apply_filters(&hook, value, &args))
    }

    /// `get_the_date( $format )` of `post`: `get_post_time()` in the site's
    /// zone, the `date_format` option for an `empty()` format; a Unix time
    /// (`U` or `G`) is not ported.
    fn the_date(
        &self,
        scope: &Scope<'_>,
        post: &Post,
        format: Option<&Value>,
    ) -> Result<Value, Unserved> {
        let given = format.map(Value::to_php_string).unwrap_or_default();
        let format = match format.filter(|format| !format.is_empty()) {
            Some(_) => given.clone(),
            None => scope.site.option("date_format").unwrap_or_default(),
        };
        if format == b"U" || format == b"G" {
            return Err(Unserved);
        }
        let stored = post.date.as_str();
        if stored.is_empty() || stored == "0000-00-00 00:00:00" {
            return Ok(Value::Bool(false));
        }
        let zone = self.renderer(scope, post).context.zone();
        let format = String::from_utf8_lossy(&format).into_owned();
        let formatted = crate::date::format(&format, stored, zone).into_bytes();
        let args: [&dyn std::any::Any; 2] = [&format, &false];
        let time = Value::String(apply_filters("get_post_time", formatted, &args));
        let args: [&dyn std::any::Any; 2] = [&given, &(post.id as i64)];
        Ok(apply_filters("get_the_date", time, &args))
    }

    /// `get_the_archive_title()`: `Archives` outside an archive.
    fn archive_title(&self, scope: &Scope<'_>) -> Vec<u8> {
        let request = scope.request;
        let Some(archive) = &request.archive else {
            return b"Archives".to_vec();
        };
        let site = scope.site;
        let author;
        let archive = match archive {
            Archive::Author(id, queried) => {
                author = Archive::Author(*id, self.authordata(site, request, queried));
                &author
            }
            _ => archive,
        };
        let date_format = site.option("date_format").unwrap_or_default();
        let posted = request.posts.first().map_or("", |post| post.date.as_str());
        let post = Post::default();
        let zone = self.renderer(scope, &post).context.zone();
        archive_title(archive, posted, zone, &date_format, true)
    }

    /// `get_the_post_thumbnail( null, $size, $attr )` of the global post:
    /// `attr` an array or an empty string; a `width`, `height` or
    /// `decoding` in it is not ported.
    fn post_thumbnail(
        &self,
        scope: &Scope<'_>,
        size: &str,
        attr: &Value,
    ) -> Result<Vec<u8>, Unserved> {
        let given = match attr {
            Value::Array(given) => given.clone(),
            _ if attr.is_empty() => Vec::new(),
            _ => return Err(Unserved),
        };
        let mut attrs = Vec::new();
        for (key, value) in &given {
            let name = String::from_utf8_lossy(key_name(key)).into_owned();
            if ["", "width", "height", "decoding"].contains(&name.as_str()) {
                return Err(Unserved);
            }
            attrs.push((name, value.to_php_string()));
        }
        let attrs: Vec<(&str, Vec<u8>)> = attrs
            .iter()
            .map(|(name, value)| (name.as_str(), value.clone()))
            .collect();
        let post = self.needs_post(scope.request)?;
        let id = post.id as i64;
        let thumbnail = post_thumbnail_id(scope.site, Some(post.id));
        let size = apply_filters("post_thumbnail_size", size.to_string(), &[&id]);
        let html = if thumbnail == 0 {
            Vec::new()
        } else {
            let args: [&dyn std::any::Any; 3] = [&id, &(thumbnail as i64), &size];
            do_action("begin_fetch_post_thumbnail_html", &args);
            let loading = self.loop_loading();
            let options = ImageOptions {
                post_thumbnail: true,
                ..ImageOptions::default()
            };
            let image =
                wp_get_attachment_image(scope.site, &loading, thumbnail, &size, &attrs, &options);
            do_action("end_fetch_post_thumbnail_html", &args);
            image
        };
        let args: [&dyn std::any::Any; 4] = [&id, &(thumbnail as i64), &size, attr];
        Ok(apply_filters("post_thumbnail_html", html, &args))
    }
}

/// `get_pagenum_link( $page )`, escaped: with pretty permalinks the
/// request's path without its page, then `page/<n>`; pretty permalinks
/// under `index.php` are not ported.
pub(super) fn pagenum(site: &dyn Site, request: &Request, page: u64) -> Result<Vec<u8>, Unserved> {
    let home = site.home_url();
    let structure = site.option("permalink_structure").unwrap_or_default();
    if structure.is_empty() {
        return Ok(esc_url(&pagenum_link(request, &home, page)));
    }
    if structure.starts_with(b"/index.php") {
        return Err(Unserved);
    }
    let uri = remove_query_arg(&[b"paged"], &request.uri);
    let root = home_path(&home);
    let homed = uri
        .get(..root.len())
        .filter(|start| start.eq_ignore_ascii_case(&root));
    let uri = homed.and_then(|_| uri.get(root.len()..)).unwrap_or(&uri);
    let at = uri.iter().position(|&b| b == b'?').unwrap_or(uri.len());
    let (path, query) = uri.split_at(at);
    let path = without_page(trim(path, b'/', true));
    let path = match path
        .get(..9)
        .filter(|start| start.eq_ignore_ascii_case(b"index.php"))
    {
        Some(_) => path.get(9..).unwrap_or_default(),
        None => path,
    };
    let path = trim(trim(path, b'/', true), b'/', false);
    let page = if page > 1 {
        format!("page/{page}").into_bytes()
    } else {
        Vec::new()
    };
    // `array_filter()` of the parts.
    let parts = [trim(&home, b'/', false), path, &page];
    let parts: Vec<&[u8]> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    let mut url = parts.join(&b'/');
    // user_trailingslashit()
    if structure.ends_with(b"/") {
        url.push(b'/');
    }
    url.extend_from_slice(query);
    Ok(esc_url(&url))
}

/// `path` without `page/<n>` and a slash at its end.
pub(super) fn without_page(path: &[u8]) -> &[u8] {
    let trimmed = path.strip_suffix(b"/").unwrap_or(path);
    let digits = trimmed
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_digit())
        .count();
    let before = trimmed.get(..trimmed.len() - digits).unwrap_or_default();
    match before.strip_suffix(b"page/") {
        Some(rest) if digits > 0 => rest,
        _ => path,
    }
}

/// `text` without `byte`s at its start, or at its end when `start` is false.
fn trim(text: &[u8], byte: u8, start: bool) -> &[u8] {
    if start {
        let at = text.iter().position(|&b| b != byte).unwrap_or(text.len());
        text.get(at..).unwrap_or_default()
    } else {
        let at = text.iter().rposition(|&b| b != byte).map_or(0, |at| at + 1);
        text.get(..at).unwrap_or_default()
    }
}

/// The global `$paged`: the query var, which a page not found keeps.
pub(super) fn paged(request: &Request) -> u64 {
    let var = request.vars.get_str("paged").map_or(0, Value::to_int);
    request.paged.max(var.unsigned_abs())
}

/// The first argument, a link's label or text before a list: the one
/// given, or `default` for none or `null`.
fn label(args: &[Value], default: &[u8]) -> Vec<u8> {
    match args.first() {
        None | Some(Value::Null) => default.to_vec(),
        Some(label) => label.to_php_string(),
    }
}

/// An argument array's key, as a string.
pub(super) fn key_name(key: &Key) -> &[u8] {
    match key {
        Key::String(name) => name,
        Key::Int(_) => b"",
    }
}

/// `post_type_supports()` of core's post types.
fn post_type_supports(post_type: &[u8], feature: &[u8]) -> bool {
    let features: &[&[u8]] = match post_type {
        b"post" => &[
            b"title",
            b"editor",
            b"author",
            b"thumbnail",
            b"excerpt",
            b"trackbacks",
            b"custom-fields",
            b"comments",
            b"revisions",
            b"post-formats",
        ],
        b"page" => &[
            b"title",
            b"editor",
            b"author",
            b"thumbnail",
            b"page-attributes",
            b"custom-fields",
            b"comments",
            b"revisions",
        ],
        b"attachment" => &[b"title", b"author", b"comments"],
        _ => &[],
    };
    features.contains(&feature)
}

/// `get_the_tag_list( $before, $sep, $after )` of `post`: its tags
/// linked, none without any.
fn tag_list(
    site: &dyn Site,
    post: &Post,
    (before, separator, after): (&[u8], &[u8], &[u8]),
) -> Option<Vec<u8>> {
    let terms = site.post_terms(post.id, "post_tag");
    if terms.is_empty() {
        return None;
    }
    let links: Vec<Vec<u8>> = terms
        .iter()
        .map(|term| {
            let href = esc_url(&term_link(site, "post_tag", term));
            [
                &b"<a href=\""[..],
                &href,
                b"\" rel=\"tag\">",
                &term.name,
                b"</a>",
            ]
            .concat()
        })
        .collect();
    let links = apply_filters("term_links-post_tag", links, &[]);
    let list = [before, &links.join(separator)[..], after].concat();
    let args: [&dyn std::any::Any; 4] = [
        &before.to_vec(),
        &separator.to_vec(),
        &after.to_vec(),
        &(post.id as i64),
    ];
    Some(apply_filters("the_tags", list, &args))
}

/// `get_the_category_list( $separator, $parents )` of `post`, its
/// categories linked; `$parents`, which links their parents too, is not
/// ported.
fn category_list(
    site: &dyn Site,
    post: &Post,
    (separator, parents): (&[u8], &[u8]),
) -> Result<Vec<u8>, Unserved> {
    if !parents.is_empty() {
        return Err(Unserved);
    }
    let args: [&dyn std::any::Any; 2] = [&separator.to_vec(), &parents.to_vec()];
    // Of core's post types, only posts have categories.
    if post.post_type != "post" {
        return Ok(apply_filters("the_category", Vec::new(), &args));
    }
    let categories = site.post_terms(post.id, "category");
    if categories.is_empty() {
        let none = b"Uncategorized".to_vec();
        return Ok(apply_filters("the_category", none, &args));
    }
    let rel: &[u8] = if Permalinks::of(site).pretty() {
        b"rel=\"category tag\""
    } else {
        b"rel=\"category\""
    };
    let link = |term: &Term| {
        let href = esc_url(&term_link(site, "category", term));
        let parts: [&[u8]; 7] = [b"<a href=\"", &href, b"\" ", rel, b">", &term.name, b"</a>"];
        parts.concat()
    };
    let list = if separator.is_empty() {
        let items = categories
            .iter()
            .map(|term| [&b"\n\t<li>"[..], &link(term), b"</li>"].concat());
        let items = items.collect::<Vec<_>>().concat();
        [&b"<ul class=\"post-categories\">"[..], &items, b"</ul>"].concat()
    } else {
        let links: Vec<Vec<u8>> = categories.iter().map(link).collect();
        links.join(separator)
    };
    Ok(apply_filters("the_category", list, &args))
}

/// `get_bloginfo( $show, $filter )`, `display` running the `bloginfo` or
/// `bloginfo_url` filters; the theme's and other files' URLs, the admin
/// email and the version are not served.
pub fn get_bloginfo(site: &dyn Site, show: &Value, display: bool) -> Result<Vec<u8>, Unserved> {
    let show = String::from_utf8_lossy(&show.to_php_string()).into_owned();
    let option = |name| site.option(name).unwrap_or_default();
    let output = match show.as_str() {
        "home" | "siteurl" | "url" => home_url(site, b""),
        "wpurl" => option("siteurl"),
        "description" => option("blogdescription"),
        "rdf_url" | "rss_url" | "rss2_url" | "atom_url" => {
            feed_link(site, show.trim_end_matches("_url"))
        }
        "comments_atom_url" | "comments_rss2_url" => feed_link(site, show.trim_end_matches("_url")),
        "pingback_url" => [&option("siteurl")[..], b"/xmlrpc.php"].concat(),
        "charset" => {
            let charset = option("blog_charset");
            if charset.is_empty() {
                b"UTF-8".to_vec()
            } else {
                charset
            }
        }
        "html_type" => option("html_type"),
        "language" => b"en-US".to_vec(),
        "text_direction" => b"ltr".to_vec(),
        "stylesheet_url"
        | "stylesheet_directory"
        | "template_directory"
        | "template_url"
        | "admin_email"
        | "version" => return Err(Unserved),
        _ => option("blogname"),
    };
    if !display {
        return Ok(output);
    }
    let shown = Value::String(show.clone().into_bytes());
    if ["url", "directory", "home"]
        .iter()
        .any(|part| show.contains(part))
    {
        return Ok(apply_filters("bloginfo_url", output, &[&shown]));
    }
    let output = esc_html(&convert_chars(&wptexturize(&output, &CORE_SHORTCODE_TAGS)));
    Ok(apply_filters("bloginfo", output.into_bytes(), &[&shown]))
}

/// `home_url( $path )`: a `path` that is `empty()` adds nothing.
pub(super) fn home_url(site: &dyn Site, path: &[u8]) -> Vec<u8> {
    let mut url = site.home_url();
    if !is_empty_string(path) {
        url.push(b'/');
        let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
        url.extend_from_slice(path.get(start..).unwrap_or_default());
    }
    let args: [&dyn std::any::Any; 3] = [&path.to_vec(), &Value::Null, &Value::Null];
    apply_filters("home_url", url, &args)
}
