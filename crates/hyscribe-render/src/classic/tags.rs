// SPDX-License-Identifier: AGPL-3.0-or-later

//! The template tags of the global post and of the page beyond the loop:
//! titles, links, content, excerpts, thumbnails, tags, site information,
//! archive and search titles, pagination and the escaping functions a
//! template calls on what the host answers. A filter whose arguments
//! include a post object crosses to no extension yet.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::hooks::{apply_filters, do_action, has_filter};
use hyscribe_model::{Post, Term, User};
use hyscribe_phpser::{Key, Value, is_empty_string, json_encode};

use super::archives::described;
use super::inline_script::inline_script_tag;
use super::menus::page_args;
use super::navigation::paginate_links_tag;
use super::text::text_tag;
use super::{Classic, Scope, Unserved, session};
use crate::attachment::{ImageOptions, Size, attachment_image};
use crate::core_blocks::comment_list::{self, ListArgs};
use crate::core_blocks::{Context, Look, Thread, open_comment_form, tag_avatar};
use crate::discussion::{comments_number, comments_open};
use crate::formatting::{CORE_SHORTCODE_TAGS, convert_chars, repeats, wptexturize};
use crate::global::{Global, publishing};
use crate::media::Loading;
use crate::permalinks::{Permalinks, author_posts_url, feed_link, permalink, term_link};
use crate::post::the_title;
use crate::site::{Archive, Request, Site};
use crate::template::Renderer;
use crate::title::archive_title;

/// `get_attachment_template()` finds a file in the theme for the attachment
/// page asked: the template loader then takes `prepend_attachment()` off
/// `the_content`.
fn has_attachment_template(scope: &Scope<'_>) -> bool {
    let request = scope.request;
    if !request.attachment {
        return false;
    }
    let Some(post) = scope.site.post(request.queried_object_id) else {
        return (scope.has_template)("attachment.php");
    };
    let (kind, subtype) = post
        .mime_type
        .split_once('/')
        .unwrap_or((&post.mime_type, ""));
    let mut files = Vec::new();
    if !subtype.is_empty() {
        files.push(format!("{kind}-{subtype}.php"));
        files.push(format!("{subtype}.php"));
    }
    files.extend([format!("{kind}.php"), "attachment.php".to_string()]);
    files.iter().any(|file| (scope.has_template)(file))
}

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
        let mut renderer = Renderer::new(scope.theme.theme(), scope.site, scope.request);
        renderer.context.post_id = Some(post.id);
        renderer.context.loading = self.loop_loading();
        self.carry(&mut renderer);
        if let Some(global) = scope.global {
            renderer.style_as(global);
        }
        renderer.attachment_template = has_attachment_template(scope);
        renderer
    }

    /// Hands `renderer` the page's state that [`Classic::kept`] keeps.
    pub(super) fn carry(&self, renderer: &mut Renderer<'_>) {
        renderer.autop_restored = self.autop_restored;
        renderer.unique_id = self.unique_id;
        renderer.gallery_instances = self.gallery_instances;
        renderer.nav_printed = self.printed.clone();
        renderer.elements_id = self.elements_id;
        renderer.duotone = self.duotone.clone();
        renderer.context.cookie_checks = std::sync::Arc::clone(&self.cookie_checks);
    }

    /// `get_avatar( $id_or_email, $size, $default, $alt, $args )` of a user
    /// by ID, an address or an address's hash; `false` where PHP gives none.
    /// The `$args` of a query string, which PHP cannot take, are not served.
    fn avatar(&self, scope: &Scope<'_>, args: &[Value]) -> Result<Value, Unserved> {
        // A post, a comment or a user is an object, which no theme has here.
        let named = |value: &&Value| !matches!(value, Value::Array(_) | Value::Object { .. });
        let first = args.first().filter(named).ok_or(Unserved)?;
        let size = args.get(1).map_or(96, Value::to_int);
        let default = args.get(2).cloned().unwrap_or(Value::String(Vec::new()));
        let alt = args.get(3).map(Value::to_php_string).unwrap_or_default();
        let given = match args.get(4) {
            None => Vec::new(),
            Some(Value::Array(given)) => given.clone(),
            Some(given) if given.is_empty() => Vec::new(),
            Some(_) => return Err(Unserved),
        };
        let renderer = match self.post(scope.request) {
            Some(post) => self.renderer(scope, post),
            None => {
                let mut renderer = Renderer::new(scope.theme.theme(), scope.site, scope.request);
                renderer.context.loading = self.loop_loading();
                renderer
            }
        };
        let avatar = tag_avatar(&renderer.context, first, (size, default, &alt), given);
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
        self.gallery_instances = renderer.gallery_instances;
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
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<bool, Unserved> {
        let (site, request) = (scope.site, scope.request);
        if name == "post_type_supports" {
            return match args {
                [post_type, feature] => Ok(post_type_supports(
                    site,
                    &post_type.to_php_string(),
                    &feature.to_php_string(),
                )),
                _ => Err(Unserved),
            };
        }
        if let Some(answer) = self.post_conditional(scope, name, args)? {
            return Ok(answer);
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
            "has_tag" => !site.post_terms(post.id, "post_tag").is_empty(),
            "has_category" => !site.post_terms(post.id, "category").is_empty(),
            "comments_open" => comments_open(site, request.now, post),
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
        // The tags of the comment a list's callback is printing.
        if let Some(current) = comment_list::printing(name) {
            let printed = self.of_listed(scope, &|context| {
                comment_list::print(context, &current, (name, args)).map(Value::String)
            });
            return printed.map(|value| value.to_php_string());
        }
        Ok(match (name, args.len()) {
            ("bloginfo", 1) => get_bloginfo(site, &Value::String(first), true)?,
            ("esc_url", 1) => esc_url(&first),
            ("esc_attr", 1) => esc_attr(&first).into_bytes(),
            ("esc_html", 1) => esc_html(&first).into_bytes(),
            ("wp_kses_post", 1) => {
                let host = crate::link::host(&site.option("siteurl").unwrap_or_default());
                crate::kses::wp_kses_post(&first, &host)
            }
            // The allowed list as an array, which the port hands over as JSON.
            ("wp_kses", 2) => {
                let allowed = args.get(1).filter(|allowed| allowed.as_array().is_some());
                let host = crate::link::host(&site.option("siteurl").unwrap_or_default());
                let kept = |allowed: Vec<u8>| crate::kses::wp_kses_json(&first, &allowed, &host);
                return allowed.and_then(json_encode).map(kept).ok_or(Unserved);
            }
            ("the_title", 0..=3) => {
                let title = the_title(self.needs_post(request)?);
                if title.is_empty() {
                    return Ok(Vec::new());
                }
                let title = [
                    text(0).unwrap_or_default(),
                    title,
                    text(1).unwrap_or_default(),
                ]
                .concat();
                // With a false `$display` the title is only returned.
                if args.get(2).is_some_and(Value::is_empty) {
                    Vec::new()
                } else {
                    title
                }
            }
            ("the_permalink", 0) => esc_url(&permalink(site, self.needs_post(request)?)),
            ("post_class", 0 | 1) => {
                let post = self.needs_post(request)?;
                let classes = self.classes(scope, post, args.first());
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
            ("wp_link_pages", 0..=1) => {
                let (html, echo) = self.link_pages(scope, args.first())?;
                if echo { html } else { Vec::new() }
            }
            ("the_tags", 0..=3) => {
                let post = self.needs_post(request)?;
                let before = label(args, b"Tags: ");
                let separator = text(1).unwrap_or_else(|| b", ".to_vec());
                let after = text(2).unwrap_or_default();
                // `the_tags()` names no post, so the filter sees the `0`
                // `get_the_tag_list()` was called with.
                tag_list(site, Some(post), [before, separator, after], &Value::Int(0))?
                    .to_php_string()
            }
            ("the_category", 0..=3) => {
                let post = self.named_post(scope, args.get(2))?;
                let parents = text(1).unwrap_or_default();
                category_list(site, post.as_ref(), (&first, &parents))?
            }
            ("edit_post_link", 0..=5) => self.edit_post_link(scope, args)?,
            ("the_posts_pagination", 0 | 1) => self.posts_pagination(scope, args.first())?,
            ("the_post_navigation", 0 | 1) => self.post_navigation(scope, args.first())?,
            ("the_post_thumbnail", 0..=2) => {
                let default = Value::String(b"post-thumbnail".to_vec());
                let size = args.first().cloned().unwrap_or(default);
                let attr = args.get(1).cloned().unwrap_or(Value::String(Vec::new()));
                let post = self.needs_post(request)?;
                self.post_thumbnail(scope, post, size, &attr)?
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
                let (list, echo) = self.list_comments(scope, args.first())?;
                list.filter(|_| echo).unwrap_or_default()
            }
            ("the_comments_navigation", 0 | 1) => self.comments_navigation(scope, args.first())?,
            ("the_comments_pagination", 0 | 1) => self.comments_pagination(scope, args.first())?,
            ("previous_comments_link", 0 | 1) => self
                .previous_comments_link(scope, args, None)
                .unwrap_or_default()
                .into_bytes(),
            ("next_comments_link", 0..=2) => self
                .next_comments_link(scope, args, None)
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
                let (link, display) = session::loginout(scope.site, args);
                if display { link } else { Vec::new() }
            }
            ("wp_register", 0..=3) => {
                let (link, display) = session::register_link(scope.site, args);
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
                between(title, (text(0), text(1)))
            }
            ("the_archive_description", 0..=2) => {
                between(self.archive_description(scope), (text(0), text(1)))
            }
            ("previous_posts_link", 0 | 1) => {
                self.posts_link(scope, args, false).unwrap_or_default()
            }
            ("next_posts_link", 0..=2) => self.posts_link(scope, args, true).unwrap_or_default(),
            // With a false `$display` the title is only returned.
            ("single_post_title" | "single_term_title", 2)
                if args.get(1).is_some_and(Value::is_empty) =>
            {
                Vec::new()
            }
            ("single_post_title", 0..=2) => self.single_post_title(scope, args).to_php_string(),
            ("single_term_title", 0..=2) => self.single_term_title(scope, args).to_php_string(),
            ("the_author_meta", 1 | 2) => {
                let given = args.get(1).unwrap_or(&Value::Bool(false));
                let value = self.author_meta(site, request, &first, given)?;
                let hook = format!("the_author_{}", String::from_utf8_lossy(&first));
                apply_filters(&hook, value, &[given]).to_php_string()
            }
            ("the_author_posts_link", 0) => self.author_posts_link(scope),
            ("comments_number", 0..=3) => self.comments_number(scope, args)?,
            ("the_privacy_policy_link", 0..=2) => self.privacy_policy_link(scope, args),
            // A tag that answers a value prints it, as `echo` would.
            _ => {
                if let Some(printed) = self.header_print(scope, name, args) {
                    return printed;
                }
                if let Some(printed) = self.print_post_tag(scope, name, args)? {
                    return Ok(printed);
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
        if let Some(current) = comment_list::answering(name, args) {
            return self.of_listed(scope, &|context| {
                comment_list::get(context, &current, (name, args))
            });
        }
        Ok(match (name, args) {
            ("get_bloginfo", [show]) => string(get_bloginfo(site, show, false)?),
            ("get_bloginfo", [show, filter]) => {
                let display = filter.to_php_string() == b"display";
                string(get_bloginfo(site, show, display)?)
            }
            ("home_url", []) => string(home_url(site, b"")),
            ("home_url", [Value::String(path)]) => string(home_url(site, path)),
            ("get_the_ID" | "the_ID", []) => self
                .post(request)
                .map_or(Value::Bool(false), |post| Value::Int(post.id as i64)),
            ("comments_template", []) => self.comments_template(scope)?,
            ("get_avatar", [_, ..]) if args.len() <= 5 => self.avatar(scope, args)?,
            ("get_the_archive_title", []) => string(self.archive_title(scope)),
            ("get_the_archive_description", []) => string(self.archive_description(scope)),
            ("get_search_form", [] | [_]) => self.search_form(scope, args.first())?.0,
            ("get_edit_post_link", []) => self.edit_link(scope)?.map_or(Value::Null, string),
            ("get_post_type", []) => string(self.needs_post(request)?.post_type.clone().into()),
            ("get_search_query", [] | [_]) => {
                let query = apply_filters("get_search_query", request.search_query.clone(), &[]);
                match args.first() {
                    Some(escaped) if escaped.is_empty() => string(query),
                    _ => string(esc_attr(&query).into_bytes()),
                }
            }
            ("get_comments_number", []) => {
                let post = self.needs_post(request)?;
                comments_number(post)
            }
            // `$wp_query->max_num_pages`.
            ("max_num_pages", []) => Value::Int(request.max_pages as i64),
            // In English.
            ("wp_get_list_item_separator", []) => string(b", ".to_vec()),
            ("get_the_tag_list", _) if args.len() <= 4 => {
                let post = self.named_post(scope, args.get(3))?;
                let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
                let given = args.get(3).unwrap_or(&Value::Int(0));
                tag_list(site, post.as_ref(), [text(0), text(1), text(2)], given)?
            }
            ("get_the_category_list", _) if args.len() <= 3 => {
                let post = self.named_post(scope, args.get(2))?;
                let text = |at: usize| args.get(at).map(Value::to_php_string).unwrap_or_default();
                string(category_list(site, post.as_ref(), (&text(0), &text(1)))?)
            }
            // With a false `$display` these printing tags only answer.
            ("the_title", [before, after, display]) if display.is_empty() => {
                let title = the_title(self.needs_post(request)?);
                if title.is_empty() {
                    Value::Null
                } else {
                    string([before.to_php_string(), title, after.to_php_string()].concat())
                }
            }
            ("the_modified_date", [_, _, _, display]) if display.is_empty() => {
                string(self.modified_date(scope, args))
            }
            ("get_the_author", []) => {
                let user = self.author(site, request);
                let name = user.map(|user| user.display_name).unwrap_or_default();
                string(apply_filters("the_author", name, &[]))
            }
            ("get_the_author_meta", [field] | [field, _]) => {
                let given = args.get(1).unwrap_or(&Value::Bool(false));
                self.author_meta(site, request, &field.to_php_string(), given)?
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
            ("wp_list_comments", [] | [_]) => {
                let listed = self.list_comments(scope, args.first());
                return listed
                    .map(|(list, echo)| list.filter(|_| !echo).map_or(Value::Null, string));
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
            ("wp_login_url", [] | [_] | [_, _]) => string(session::login_url(scope.site, args)),
            ("wp_registration_url", []) => string(session::registration_url(scope.site)),
            ("wp_logout_url", [] | [_]) => string(session::logout_url(scope.site, args)?),
            ("wp_loginout", [] | [_] | [_, _]) => {
                let (link, display) = session::loginout(scope.site, args);
                if display { Value::Null } else { string(link) }
            }
            ("wp_register", [] | [_] | [_, _] | [_, _, _]) => {
                let (link, display) = session::register_link(scope.site, args);
                if display { Value::Null } else { string(link) }
            }
            ("get_comment_pages_count", []) => Value::Int(self.comment_pages_count()),
            ("get_previous_comments_link", [] | [_] | [_, _]) => self
                .previous_comments_link(scope, args, args.get(1))
                .map_or(Value::Null, |link| string(link.into_bytes())),
            ("get_next_comments_link", [] | [_] | [_, _] | [_, _, _]) => self
                .next_comments_link(scope, args, args.get(2))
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
            // `WP_Query::get_posts()` always sets it. No other query var is ported.
            ("get_query_var", [Value::String(var)] | [Value::String(var), _])
                if var == b"order" =>
            {
                let given = |name| request.vars.get_str(name).filter(|v| **v != Value::Null);
                let random = given("orderby").is_some_and(|by| by.as_bytes() == Some(b"rand"));
                let order: &[u8] = match given("order") {
                    _ if random => b"",
                    Some(order) if order.to_php_string().eq_ignore_ascii_case(b"asc") => b"ASC",
                    _ => b"DESC",
                };
                string(order.to_vec())
            }
            ("make_clickable", [Value::String(text)]) => string(crate::clickable::make_clickable(
                text,
                &site.home_url(),
                false,
            )),
            ("found_posts", []) => Value::Int(request.found_posts as i64),
            ("get_year_link" | "get_month_link" | "get_day_link", _) => {
                self.date_link(scope, name, args)?
            }
            ("get_pagenum_link", [_] | [_, _]) => self.pagenum_link(scope, args),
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
                return match self.post_tag(scope, name, args) {
                    Err(Unserved) => match self.header_get(scope, name, args) {
                        Some(answer) => answer,
                        None => text_tag(name, args).unwrap_or(Err(Unserved)),
                    },
                    answered => answered,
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
        self.comments = Some(self.thread(scope, post));
        Ok(Value::String(b"comments.php".to_vec()))
    }

    /// The comments of `post`, none until this visitor gives its password.
    fn thread(&self, scope: &Scope<'_>, post: &Post) -> Thread {
        let context = self.renderer(scope, post).context;
        match context.password_required(post) {
            true => Thread::empty(),
            false => Thread::of(&context, post),
        }
    }

    /// `comments_template()` for a plugin, which prints a file of its own:
    /// sets up the comments of a post shown on its own; false elsewhere.
    pub fn set_up_comments(&mut self, scope: &Scope<'_>) -> bool {
        let request = scope.request;
        let post = self.post(request).filter(|_| request.singular);
        self.comments = post.map(|post| self.thread(scope, post));
        self.comments.is_some()
    }

    /// The type of the post `given` names, or of the global one; none for
    /// no such post, or one this visitor may not see.
    pub fn type_of(&self, scope: &Scope<'_>, given: Option<&Value>) -> Option<String> {
        let post = self.named_post(scope, given).ok().flatten();
        post.map(|post| post.post_type)
    }

    /// `wp_list_comments( $args )`: the list, none for no comments, and
    /// whether it is printed (the `echo` argument) rather than returned.
    fn list_comments(
        &mut self,
        scope: &Scope<'_>,
        given: Option<&Value>,
    ) -> Result<(Option<Vec<u8>>, bool), Unserved> {
        let html5 = (scope.supports)("html5/comment-list");
        let list = ListArgs::of(&page_args(given)?, html5)?;
        let echo = list.on("echo");
        // Comments are only set up over a global post; without them PHP
        // looks a page of its own up, which is not ported.
        let (Some(thread), Some(post)) = (&self.comments, self.post(scope.request)) else {
            let own = list.on("page") || list.on("per_page");
            return if own { Err(Unserved) } else { Ok((None, echo)) };
        };
        let (html, page) = thread.list(&self.renderer(scope, post).context, &list);
        let _ = self.comments.as_mut().map(|thread| thread.turn_to(page));
        Ok((html.map(String::into_bytes), echo))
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
        // The Customizer answers the filter with an empty string.
        if scope.site.customize_preview() {
            return Ok(Some(Vec::new()));
        }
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
        let Some(url) = self.edit_link(scope)?.filter(|url| !url.is_empty()) else {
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

    /// `get_the_author_meta( $field, $user_id )` of `$authordata`, or of the
    /// author of one of the page's posts: a user's columns and the meta the
    /// host reads; other meta, an address and a password are not served.
    fn author_meta(
        &self,
        site: &dyn Site,
        request: &Request,
        field: &[u8],
        given: &Value,
    ) -> Result<Value, Unserved> {
        let field = match field {
            b"login" | b"pass" | b"nicename" | b"email" | b"url" | b"registered"
            | b"activation_key" | b"status" => [b"user_", field].concat(),
            _ => field.to_vec(),
        };
        let mut user = self.author(site, request);
        if let Value::Int(id @ 1..) = given {
            let id = id.unsigned_abs();
            if user.as_ref().is_none_or(|user| user.id != id) {
                let shown = request.posts.iter().any(|post| post.author == id);
                user = Some(site.user(id).filter(|_| shown).ok_or(Unserved)?);
            }
        } else if !given.is_empty() {
            return Err(Unserved);
        }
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
        Ok(apply_filters(&hook, value, &[&id, given]))
    }

    /// What `tag` answers over the global post, for the comment a list's
    /// callback is printing.
    fn of_listed(
        &self,
        scope: &Scope<'_>,
        tag: &dyn Fn(&Context<'_>) -> Result<Value, Unserved>,
    ) -> Result<Value, Unserved> {
        let post = self.needs_post(scope.request)?;
        tag(&self.renderer(scope, post).context)
    }

    /// `get_the_archive_description()`: an author's is `$authordata`'s, as is;
    /// a term's goes through the display filters.
    fn archive_description(&self, scope: &Scope<'_>) -> Vec<u8> {
        let (site, request) = (scope.site, scope.request);
        let description = match &request.archive {
            Some(Archive::Author(_, queried)) => self
                .authordata(site, request, queried)
                .map_or_else(Vec::new, |user| user.description),
            Some(Archive::PostType(name, _)) => registered(site, name.as_bytes())
                .map_or_else(Vec::new, |own| described(&own.description)),
            _ => self.queried_term_description(request),
        };
        apply_filters("get_the_archive_description", description, &[])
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
        let posted = request.posts.first().map_or("", |post| post.date.as_str());
        let post = Post::default();
        let zone = self.renderer(scope, &post).context.zone();
        archive_title(archive, posted, zone, true)
    }

    /// `get_the_post_thumbnail( $post, $size, $attr )`:
    /// `attr` an array or an empty string; a `width`, `height` or
    /// `decoding` in it is not ported.
    pub(super) fn post_thumbnail(
        &self,
        scope: &Scope<'_>,
        post: &Post,
        size: Value,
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
        let id = post.id as i64;
        let thumbnail = self.thumbnail_id(scope, post);
        let size = apply_filters("post_thumbnail_size", size, &[&id]);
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
            let mut name = String::new();
            let sides = image_size(&size, &mut name)?;
            let image = attachment_image(scope.site, &loading, thumbnail, sides, &attrs, &options);
            do_action("end_fetch_post_thumbnail_html", &args);
            image
        };
        let args: [&dyn std::any::Any; 4] = [&id, &(thumbnail as i64), &size, attr];
        Ok(apply_filters("post_thumbnail_html", html, &args))
    }
}

/// The `$size` of an image: a name, which `name` holds, or an array of a
/// width and a height.
pub(super) fn image_size<'a>(size: &Value, name: &'a mut String) -> Result<Size<'a>, Unserved> {
    match size {
        Value::Array(sides) => match &sides[..] {
            [(Key::Int(0), width), (Key::Int(1), height)] => Ok(Size::from_sides(width, height)),
            _ => Err(Unserved),
        },
        Value::Object { .. } => Err(Unserved),
        text => {
            *name = String::from_utf8_lossy(&text.to_php_string()).into_owned();
            Ok(Size::Named(name))
        }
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

/// `text` between what comes before and after it; nothing for an `empty()`
/// one.
fn between(text: Vec<u8>, (before, after): (Option<Vec<u8>>, Option<Vec<u8>>)) -> Vec<u8> {
    if text.is_empty() || text == b"0" {
        return Vec::new();
    }
    [before.unwrap_or_default(), text, after.unwrap_or_default()].concat()
}

/// `post_type_supports()` of core's post types and an extension's.
fn post_type_supports(site: &dyn Site, post_type: &[u8], feature: &[u8]) -> bool {
    let features: &[u8] = match post_type {
        b"post" => {
            b"title editor author thumbnail excerpt trackbacks custom-fields comments revisions post-formats autosave"
        }
        b"page" => {
            b"title editor author thumbnail page-attributes custom-fields comments revisions autosave"
        }
        b"attachment" => b"title author comments",
        b"revision" => b"author",
        b"nav_menu_item" | b"oembed_cache" | b"user_request" => b"title editor autosave",
        b"custom_css" => b"title revisions",
        b"customize_changeset" => b"title author",
        b"wp_block" => b"title excerpt editor revisions custom-fields author autosave",
        b"wp_template" | b"wp_template_part" => {
            b"title slug excerpt editor revisions author autosave"
        }
        b"wp_global_styles" => b"title editor revisions",
        b"wp_navigation" => b"title editor revisions autosave",
        b"wp_font_family" | b"wp_font_face" => b"title",
        _ => {
            let own = registered(site, post_type);
            return own.is_some_and(|own| own.supports.iter().any(|name| name == feature));
        }
    };
    features.split(|&b| b == b' ').any(|name| name == feature)
}

/// The post type an extension registered as `name`.
fn registered<'a>(site: &'a dyn Site, name: &[u8]) -> Option<&'a crate::types::PostType> {
    let mut types = site.post_types().iter();
    types.find(|own| own.name.as_bytes() == name)
}

/// `the_tags` receives false for a post with no tags and the original post argument.
fn tag_list(
    site: &dyn Site,
    post: Option<&Post>,
    [before, separator, after]: [Vec<u8>; 3],
    given: &Value,
) -> Result<Value, Unserved> {
    let terms = post.map_or_else(Vec::new, |post| site.post_terms(post.id, "post_tag"));
    let list = if terms.is_empty() {
        Value::Bool(false)
    } else {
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
        if !repeats(links.len(), separator.len()) {
            return Err(Unserved);
        }
        Value::String([&before[..], &links.join(separator.as_slice()), &after].concat())
    };
    if has_filter("the_tags") {
        Ok(apply_filters(
            "the_tags",
            list,
            &[&before, &separator, &after, given],
        ))
    } else {
        Ok(list)
    }
}

/// `get_the_category_list( $separator, $parents, $post_id )` of `post`,
/// which a page that did not read it leaves none: its categories linked;
/// `$parents`, which links their parents too, is not ported, nor is a
/// separator past the bound.
fn category_list(
    site: &dyn Site,
    post: Option<&Post>,
    (separator, parents): (&[u8], &[u8]),
) -> Result<Vec<u8>, Unserved> {
    if !parents.is_empty() {
        return Err(Unserved);
    }
    let filtered = |list| {
        if has_filter("the_category") {
            apply_filters(
                "the_category",
                list,
                &[&separator.to_vec(), &parents.to_vec()],
            )
        } else {
            list
        }
    };
    // A post the page did not read has no type, so nothing in a category.
    let Some(post) = post else {
        return Ok(filtered(Vec::new()));
    };
    // Of core's post types, only posts have categories.
    let own = registered(site, post.post_type.as_bytes());
    let has = own.is_some_and(|own| own.taxonomies.iter().any(|name| name == b"category"));
    if post.post_type != "post" && !has {
        return Ok(filtered(Vec::new()));
    }
    let categories = site.post_terms(post.id, "category");
    if categories.is_empty() {
        let none = b"Uncategorized".to_vec();
        return Ok(filtered(none));
    }
    if !repeats(categories.len(), separator.len()) {
        return Err(Unserved);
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
    Ok(filtered(list))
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
