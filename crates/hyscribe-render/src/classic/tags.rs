// SPDX-License-Identifier: AGPL-3.0-or-later

//! The template tags of the global post and of the page beyond the loop:
//! titles, links, content, excerpts, thumbnails, tags, site information,
//! archive and search titles, pagination and the escaping functions a
//! template calls on what the host answers. A filter whose arguments
//! include a post object crosses to no extension yet.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_model::{Post, Term, User};
use hyscribe_phpser::{Key, Value, is_empty_string};

use super::inline_script::inline_script_tag;
use super::navigation::paginate_links_tag;
use super::text::text_tag;
use super::{Classic, Scope, Unserved};
use crate::attachment::{ImageOptions, post_thumbnail_id, wp_get_attachment_image};
use crate::content::wp_link_pages;
use crate::core_blocks::comment_list::{self, Callbacks};
use crate::core_blocks::{
    Look, Style, Thread, comments_open_at, open_comment_form, user_tag_avatar,
};
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_chars, wptexturize};
use crate::global::{Global, publishing};
use crate::media::Loading;
use crate::permalinks::{Permalinks, author_posts_url, feed_link, permalink, term_link};
use crate::post::{post_class, the_title};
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
    pub(super) fn authordata(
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
    pub(super) fn loop_loading(&self) -> Loading {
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
        renderer.autop_restored = self.autop_restored;
        renderer.unique_id = self.unique_id;
        renderer.nav_printed = self.printed.clone();
        renderer.without_theme_json = !scope.theme_json;
        renderer
    }

    /// `get_avatar( $user_id, $size, '', $alt, $args )` of a user by ID,
    /// with the arguments `class` and `extra_attr`; `false` where PHP gives
    /// none. An address, a comment, another default and the other arguments
    /// are not served.
    fn avatar(&self, scope: &Scope<'_>, args: &[Value]) -> Result<Value, Unserved> {
        let Some(first) = args.first() else {
            return Err(Unserved);
        };
        let id = match first {
            Value::Int(id) => id.unsigned_abs(),
            Value::String(id) if !id.is_empty() && id.iter().all(u8::is_ascii_digit) => {
                std::str::from_utf8(id)
                    .ok()
                    .and_then(|id| id.parse().ok())
                    .ok_or(Unserved)?
            }
            _ => return Err(Unserved),
        };
        let size = match args.get(1) {
            None | Some(Value::Null) => 96,
            Some(size) => size.to_int(),
        };
        if !args.get(2).is_none_or(|default| default.is_empty()) {
            return Err(Unserved);
        }
        let alt = args.get(3).map(Value::to_php_string).unwrap_or_default();
        let (mut class, mut extra) = (String::new(), String::new());
        match args.get(4) {
            None | Some(Value::Null) => {}
            Some(Value::Array(given)) => {
                for (key, value) in given {
                    let text = || String::from_utf8_lossy(&value.to_php_string()).into_owned();
                    match (key_name(key), value) {
                        (b"class", Value::Array(_)) => return Err(Unserved),
                        (b"class", _) => class = text(),
                        (b"extra_attr", _) => extra = text(),
                        // `size`, `alt` and `default` are the parameters'.
                        (b"size" | b"alt" | b"default", _) => {}
                        _ => return Err(Unserved),
                    }
                }
            }
            Some(_) => return Err(Unserved),
        }
        // get_avatar() adds these attributes unless the extra ones have them.
        let lower = extra.to_ascii_lowercase();
        if ["loading", "fetchpriority", "decoding"]
            .iter()
            .any(|name| lower.contains(name))
        {
            return Err(Unserved);
        }
        let renderer = match self.post(scope.request) {
            Some(post) => self.renderer(scope, post),
            None => {
                let mut renderer = Renderer::new(scope.theme, scope.site, scope.request);
                renderer.context.loading = self.loop_loading();
                renderer
            }
        };
        let avatar = user_tag_avatar(&renderer.context, id, size, (&alt, &class, &extra));
        Ok(if avatar.is_empty() {
            Value::Bool(false)
        } else {
            Value::String(avatar)
        })
    }

    /// Keeps what `renderer` changed of the page's state.
    pub(super) fn kept(&mut self, renderer: &Renderer<'_>) {
        self.autop_restored = renderer.autop_restored;
        self.unique_id = renderer.unique_id;
        self.printed = renderer.nav_printed.clone();
        // Only the core blocks' own: the loaded block theme's `-theme`
        // handles and its blocks' stylesheets are not a classic theme's.
        let core = crate::theme::core_style_handles();
        for handle in &renderer.assets.styles {
            if core.contains(handle) && !self.block_styles.contains(handle) {
                self.block_styles.push(handle.clone());
            }
        }
        // The extensions' blocks enqueue their own as they render.
        let assets = &renderer.assets;
        let styles: Vec<String> = (assets.styles.iter())
            .filter(|handle| !core.contains(handle))
            .cloned()
            .collect();
        let modules: Vec<String> = (assets.modules.iter())
            .filter(|id| !id.starts_with("@wordpress/"))
            .cloned()
            .collect();
        if !(styles.is_empty() && assets.ext_scripts.is_empty() && modules.is_empty()) {
            let site = renderer.context.site;
            site.enqueue_extension_assets(&styles, &assets.ext_scripts, &modules);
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
                let mut classes = post_class(site, Some(request), &given, post);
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
                let excerpt = renderer.the_excerpt_filtered(post, None);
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
                let given = args.first().and_then(Value::as_array).unwrap_or_default();
                let html5 = (scope.supports)("html5/comment-list");
                let callbacks = Callbacks::of(given, html5)?;
                let called = callbacks.is_some();
                let mut style = Style {
                    avatar: 32,
                    ol: false,
                    short_ping: false,
                    div: false,
                    callbacks,
                };
                for (key, value) in given {
                    match (key_name(key), value) {
                        (b"style", Value::String(kind)) if kind == b"ol" || kind == b"ul" => {
                            style.ol = kind == b"ol";
                        }
                        (b"style", Value::String(kind)) if kind == b"div" => style.div = true,
                        (b"avatar_size", size) => style.avatar = size.to_int(),
                        (b"short_ping", flag) => style.short_ping = !flag.is_empty(),
                        // The callbacks and the theme's own arguments reach its callbacks.
                        _ if called => {}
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
            ("the_comments_navigation", 0 | 1) => self.comments_navigation(scope, args.first())?,
            ("the_comments_pagination", 0 | 1) => self.comments_pagination(scope, args.first())?,
            ("previous_comments_link", 0 | 1) => self
                .previous_comments_link(scope, args)
                .unwrap_or_default()
                .into_bytes(),
            ("next_comments_link", 0..=2) => self
                .next_comments_link(scope, args)
                .unwrap_or_default()
                .into_bytes(),
            ("paginate_comments_links", 0 | 1) => {
                let (links, echo) = self.paginate_comments_links(scope, args.first())?;
                match echo {
                    true => links.to_php_string(),
                    false => Vec::new(),
                }
            }
            ("wp_list_pages", 0 | 1) => {
                let (markup, echo) = self.list_pages(scope, args.first())?;
                if echo { markup } else { Vec::new() }
            }
            ("wp_get_archives", 0 | 1) => {
                let (markup, echo) = self.archives(scope, args.first())?;
                if echo { markup } else { Vec::new() }
            }
            ("wp_page_menu", 0 | 1) => {
                let (markup, echo) = self.page_menu(scope, args.first())?;
                if echo { markup } else { Vec::new() }
            }
            ("wp_loginout", 0..=2) => {
                let (link, display) = self.loginout(scope, args)?;
                if display { link } else { Vec::new() }
            }
            ("wp_register", 0..=3) => {
                let (link, display) = self.register_link(scope, args)?;
                if display { link } else { Vec::new() }
            }
            ("comments_popup_link", 0..=5) => self.comments_popup_link(scope, args)?,
            ("comment_form", 0..=2) => {
                // Another post's form, and the old XHTML one, are not ported.
                let post = self.needs_post(request)?;
                let own = args
                    .get(1)
                    .is_none_or(|id| matches!(id, Value::Null) || id.to_int() == post.id as i64);
                let mut explicit = Vec::new();
                for (key, value) in args.first().and_then(Value::as_array).unwrap_or_default() {
                    let name = String::from_utf8_lossy(key_name(key)).into_owned();
                    if name == "format" && value.to_php_string() != b"html5" {
                        return Err(Unserved);
                    }
                    explicit.push((name, value.clone()));
                }
                if !own
                    || matches!(args.first(), Some(v) if v.as_array().is_none() && !v.is_empty())
                {
                    return Err(Unserved);
                }
                let look = Look {
                    args: explicit,
                    block: None,
                };
                let global = Global {
                    post: Some(post.id),
                    in_the_loop: self.in_the_loop,
                    in_the_content: false,
                };
                let renderer = self.renderer(scope, post);
                publishing(global, || {
                    open_comment_form(&renderer.context, Some(post), &look)
                })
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
                // An author's is `$authordata`'s, as is; a term's goes
                // through the display filters.
                let description = match &request.archive {
                    Some(Archive::Author(_, queried)) => self
                        .authordata(site, request, queried)
                        .map_or_else(Vec::new, |user| user.description),
                    _ => self.queried_term_description(request),
                };
                match description.is_empty() {
                    true => Vec::new(),
                    false => [
                        text(0).unwrap_or_default(),
                        description,
                        text(1).unwrap_or_default(),
                    ]
                    .concat(),
                }
            }
            ("previous_posts_link", 0 | 1) => {
                self.posts_link(scope, args, false).unwrap_or_default()
            }
            ("next_posts_link", 0..=2) => self.posts_link(scope, args, true).unwrap_or_default(),
            ("single_post_title", 0..=2) if args.get(1).is_none_or(|d| !d.is_empty()) => {
                self.single_post_title(scope, args).to_php_string()
            }
            // The tags of the comment a list's callback is printing.
            (name, _) if comment_list::prints(name) => {
                let post = self.post(request).ok_or(Unserved)?;
                comment_list::print(&self.renderer(scope, post).context, name, args)?
            }
            ("single_term_title", 0..=2) if args.get(1).is_none_or(|d| !d.is_empty()) => {
                self.single_term_title(scope, args).to_php_string()
            }
            ("the_author_posts_link", 0) => self.author_posts_link(scope),
            ("comments_number", 0..=3) => self.comments_number(scope, args)?,
            ("the_privacy_policy_link", 0..=2) => self.privacy_policy_link(scope, args),
            // A tag that answers a value prints it, as `echo` would.
            _ => {
                if let Some(printed) = self.header_print(scope, name, args) {
                    return printed;
                }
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
            (name, _) if comment_list::gets(name, args) => {
                let post = self.post(request).ok_or(Unserved)?;
                comment_list::get(&self.renderer(scope, post).context, name, args)?
            }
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
            ("get_avatar", [_, ..]) if args.len() <= 5 => self.avatar(scope, args)?,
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
            ("paginate_links", [] | [_]) => paginate_links_tag(scope, args.first())?,
            ("wp_list_pages", [] | [_]) => {
                let (markup, echo) = self.list_pages(scope, args.first())?;
                if echo { Value::Null } else { string(markup) }
            }
            ("get_categories", [] | [_]) => self.categories(scope, args.first())?,
            ("wp_get_archives", [] | [_]) => {
                let (markup, echo) = self.archives(scope, args.first())?;
                if echo { Value::Null } else { string(markup) }
            }
            ("wp_page_menu", [] | [_]) => {
                let (markup, echo) = self.page_menu(scope, args.first())?;
                if echo { Value::Null } else { string(markup) }
            }
            ("wp_login_url", [] | [_] | [_, _]) => string(self.login_url(scope, args)),
            ("wp_registration_url", []) => string(self.registration_url(scope)),
            ("wp_logout_url", [] | [_]) => string(self.logout_url(scope, args)?),
            ("wp_loginout", [] | [_] | [_, _]) => {
                let (link, display) = self.loginout(scope, args)?;
                if display { Value::Null } else { string(link) }
            }
            ("wp_register", [] | [_] | [_, _] | [_, _, _]) => {
                let (link, display) = self.register_link(scope, args)?;
                if display { Value::Null } else { string(link) }
            }
            ("get_comment_pages_count", []) => Value::Int(self.comment_pages_count()),
            ("get_previous_comments_link", [] | [_]) => self
                .previous_comments_link(scope, args)
                .map_or(Value::Null, |link| string(link.into_bytes())),
            ("get_next_comments_link", [] | [_] | [_, _]) => self
                .next_comments_link(scope, args)
                .map_or(Value::Null, |link| string(link.into_bytes())),
            ("paginate_comments_links", [] | [_]) => {
                let (links, echo) = self.paginate_comments_links(scope, args.first())?;
                match echo {
                    true => Value::Null,
                    false => links,
                }
            }
            ("get_the_comments_navigation", [] | [_]) => {
                string(self.comments_navigation(scope, args.first())?)
            }
            ("get_the_comments_pagination", [] | [_]) => {
                string(self.comments_pagination(scope, args.first())?)
            }
            ("get_comments_number_text", [] | [_] | [_, _] | [_, _, _]) => {
                string(self.comments_number(scope, args)?)
            }
            ("found_posts", []) => Value::Int(request.found_posts as i64),
            ("get_year_link" | "get_month_link" | "get_day_link", _) => {
                self.date_link(scope, name, args)?
            }
            ("get_pagenum_link", [_] | [_, _]) => self.pagenum_link(scope, args)?,
            ("get_previous_posts_link", [] | [_]) => self
                .posts_link(scope, args, false)
                .map_or(Value::Null, string),
            ("get_next_posts_link", [] | [_] | [_, _]) => self
                .posts_link(scope, args, true)
                .map_or(Value::Null, string),
            ("single_post_title", [] | [_] | [_, _])
                if args.get(1).is_some_and(Value::is_empty) =>
            {
                self.single_post_title(scope, args)
            }
            ("single_term_title", [] | [_] | [_, _])
                if args.get(1).is_some_and(Value::is_empty) =>
            {
                self.single_term_title(scope, args)
            }
            ("term_description", [] | [_] | [_, _]) => {
                match args.first().filter(|id| !id.is_empty()) {
                    None => string(self.queried_term_description(request)),
                    Some(id) => string(self.term_description_of(site, id.to_int())),
                }
            }
            ("get_the_author_posts_link", []) => string(self.author_posts_link(scope)),
            ("get_the_privacy_policy_link", [] | [_] | [_, _]) => {
                string(self.privacy_policy_link(scope, args))
            }
            _ => {
                return match self.header_get(scope, name, args) {
                    Some(answer) => answer,
                    None => text_tag(name, args).unwrap_or(Err(Unserved)),
                };
            }
        })
    }

    /// `comments_template()` on a post shown on its own: the theme's
    /// `comments.php`. Core's compat template is not ported. A post whose
    /// password was not given has no comments set up, whatever the theme
    /// checks, so none are ever handed out without it.
    fn comments_template(&mut self, scope: &Scope<'_>) -> Result<Value, Unserved> {
        let request = scope.request;
        let Some(post) = self.post(request).filter(|_| request.singular) else {
            return Ok(Value::Null);
        };
        if !(scope.has_template)("comments.php") {
            return Err(Unserved);
        }
        let context = self.renderer(scope, post).context;
        let thread = match context.password_required(post) {
            true => Thread::empty(),
            false => Thread::of(&context, post),
        };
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
    pub(super) fn author(&self, site: &dyn Site, request: &Request) -> Option<User> {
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
