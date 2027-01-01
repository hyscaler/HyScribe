// SPDX-License-Identifier: AGPL-3.0-or-later

//! The template tags a classic theme's templates call (ADR 0023) for the
//! page being rendered, by WordPress's name: the main loop, the conditional
//! tags, and the tags that print or answer a value. `loop_start`,
//! `loop_end` and `loop_no_results` pass the query object and cross to no
//! extension yet.

use std::cell::OnceCell;

use hyscribe_model::hooks::{Core, apply_filters, do_action_printing};
use hyscribe_model::{Post, Term, User};
use hyscribe_phpser::{Key, Value, is_empty_string, rawurlencode};
use hyscribe_theme_json::GlobalStyles;

use crate::attachment::ImageOptions;
use crate::core_blocks::{custom_logo, logo};
use crate::duotone::Duotone;
use crate::layout::{Rule, stylesheet};
use crate::link::rest_url;
use crate::media::Loading;
use crate::navigation::{NavMenu, NavMenuArgs, Printed, has_location, wp_nav_menu};
use crate::pages::wp_page_menu;
use crate::permalinks::Permalinks;
use crate::post::{body_classes, page_template_slug};
use crate::rest::Rendering;
use crate::site::{Archive, ClassicBar, Request, Site, Taxonomy};
use crate::template::Renderer;
use crate::theme::Theme;

mod archives;
mod comment_tags;
mod header;
mod inline_script;
mod media;
mod menus;
mod mods;
mod navigation;
mod posts;
mod search_form;
mod session;
mod sidebars;
mod tags;
mod terms;
mod text;

pub use mods::Mods;
pub(crate) use mods::unserialized;
pub use posts::split_term_ids;
pub(crate) use posts::visible;
pub(crate) use search_form::markup as search_form;
pub(crate) use session::{loginout, register_link};
pub use sidebars::Sidebar;
pub use tags::get_bloginfo;
pub use text::{TEXT_TAGS, text_tag};

/// A tag this host does not serve, or arguments it does not port.
#[derive(Debug, PartialEq, Eq)]
pub struct Unserved;

/// The theme the template tags render with, which a host may build once a
/// tag asks.
pub trait ThemeSource {
    /// The theme.
    fn theme(&self) -> &Theme;
}

impl ThemeSource for Theme {
    fn theme(&self) -> &Theme {
        self
    }
}

/// What the template tags read: the block theme whose context posts take,
/// the site, the page's request, `current_theme_supports()` and what the
/// classic theme registered.
pub struct Scope<'a> {
    /// The block theme loaded.
    pub theme: &'a dyn ThemeSource,
    /// The site's reads.
    pub site: &'a dyn Site,
    /// The page's request.
    pub request: &'a Request,
    /// `current_theme_supports()`.
    pub supports: &'a dyn Fn(&str) -> bool,
    /// The menu locations `register_nav_menus()` registered.
    pub menus: &'a [String],
    /// The sidebars `register_sidebar()` registered, in order.
    pub sidebars: &'a [Sidebar],
    /// The classic theme's global styles, once the page has them; else the
    /// theme's own.
    pub global: Option<&'a GlobalStyles>,
    /// Whether `locate_template( $file )` finds the theme's file.
    pub has_template: &'a dyn Fn(&str) -> bool,
    /// Whether the theme supports a custom background that is not its
    /// default, which `body_class()` shows; not served without the mods.
    pub custom_background: &'a dyn Fn() -> Result<bool, Unserved>,
    /// `get_theme_support( 'custom-header' )`'s first array, merged with the
    /// defaults core adds; none when the theme has no custom header.
    pub header: &'a dyn Fn() -> Option<Vec<(Key, Value)>>,
    /// `$_wp_default_headers`: what `register_default_headers()` registered.
    pub default_headers: &'a [(Key, Value)],
    /// `get_theme_mod( $name, $default )`.
    pub mods: &'a dyn Fn(&str, Value) -> Result<Value, Unserved>,
}

/// A classic theme's page: the main loop's place and what the page has
/// printed so far, which the template tags read.
#[derive(Clone)]
pub struct Classic {
    /// `get_template()` and `get_stylesheet()`.
    theme: (String, String),
    /// `$wp_query->current_post`, `None` for -1.
    current: Option<usize>,
    /// The global `$post`: the main query's post at this place.
    global: usize,
    /// Whether `setup_postdata()` has run, which makes `$authordata` the
    /// global post's author rather than the queried one.
    set_up: bool,
    in_the_loop: bool,
    loading: Loading,
    printed: Printed,
    /// Whether `_restore_wpautop_hook()` has put `wpautop()` back last.
    autop_restored: bool,
    /// The comments `comments_template()` set up.
    comments: Option<crate::core_blocks::Thread>,
    /// The last number `wp_unique_id()` gave out, in the page's blocks too.
    unique_id: u64,
    /// The galleries the page has made, numbered `gallery-N` as PHP's
    /// static counter does.
    gallery_instances: u64,
    /// Whether the template has called `wp_body_open()`.
    body_opened: bool,
    /// The core blocks' styles the content enqueued, in order.
    block_styles: Vec<String>,
    /// The rules the content's blocks added to the block supports store.
    block_rules: Vec<Rule>,
    /// The last number an elements class took.
    elements_id: u64,
    duotone: Duotone,
    /// The random header image picked, which stays for the request.
    random_header: OnceCell<Vec<(Key, Value)>>,
    /// The settings of each header video printed, for its script.
    header_videos: Vec<Value>,
    /// The checks of the request's `wp-postpass_` cookie, which every tag
    /// and renderer of the page shares.
    cookie_checks: crate::core_blocks::CookieChecks,
}

/// What the block supports of a classic page's content leave for its footer.
#[derive(Debug, Default)]
pub struct BlockSupports {
    /// The CSS of `core-block-supports`.
    pub(crate) rules: String,
    /// The CSS of `core-block-supports-duotone`: the presets, the filters.
    pub(crate) duotone: Vec<String>,
    /// The duotone filters' SVGs.
    pub(crate) svgs: Vec<u8>,
}

impl Classic {
    /// The page of the theme `template` and `stylesheet`, before its loop.
    pub fn new((template, stylesheet): (&str, &str)) -> Classic {
        Classic {
            theme: (template.into(), stylesheet.into()),
            current: None,
            global: 0,
            set_up: false,
            in_the_loop: false,
            loading: Loading::default(),
            printed: Printed::default(),
            autop_restored: false,
            comments: None,
            unique_id: 0,
            gallery_instances: 0,
            body_opened: false,
            block_styles: Vec::new(),
            block_rules: Vec::new(),
            elements_id: 0,
            duotone: Duotone::default(),
            random_header: OnceCell::new(),
            header_videos: Vec::new(),
            cookie_checks: Default::default(),
        }
    }

    /// The core blocks' styles the posts' content enqueued, which the
    /// footer prints late.
    pub fn block_styles(&self) -> &[String] {
        &self.block_styles
    }

    /// What the block supports of the content so far leave for the footer.
    pub fn block_supports(&self) -> BlockSupports {
        let duotone = [
            self.duotone.global_styles(),
            stylesheet(&self.duotone.rules()),
        ];
        BlockSupports {
            rules: stylesheet(&self.block_rules),
            duotone: duotone.into_iter().filter(|css| !css.is_empty()).collect(),
            svgs: self.duotone.footer(),
        }
    }

    /// `rendering` counts on from the page's tags so far, under `global`, the
    /// classic theme's global styles.
    pub fn resume<'a>(&self, rendering: &mut Rendering<'a>, global: &'a GlobalStyles) {
        self.carry(&mut rendering.renderer);
        rendering.renderer.style_as(global);
    }

    /// Keeps what `rendering` changed of the page's state.
    pub fn keep(&mut self, rendering: &Rendering<'_>) {
        self.kept(&rendering.renderer);
    }

    /// The settings of the header videos printed since last asked, each of
    /// which enqueues `wp-custom-header` and becomes data of that script.
    pub fn take_header_videos(&mut self) -> Vec<Value> {
        std::mem::take(&mut self.header_videos)
    }

    /// `did_action( 'wp_body_open' )` is not zero.
    pub fn body_opened(&self) -> bool {
        self.body_opened
    }

    /// `have_posts()`: past the last post the loop ends and rewinds.
    pub fn have_posts(&mut self, request: &Request) -> bool {
        let next = self.current.map_or(0, |current| current + 1);
        if next < request.posts.len() {
            return true;
        }
        self.current = None;
        self.in_the_loop = false;
        false
    }

    /// `the_post()`: the next post of the main query.
    pub fn the_post(&mut self) {
        self.in_the_loop = true;
        let current = self.current.map_or(0, |current| current + 1);
        self.current = Some(current);
        self.global = current;
        self.set_up = true;
    }

    /// `setup_postdata()` of the request's first post, `in_the_loop` as the
    /// rendering that has it as its global post says.
    pub fn set_up_post(&mut self, in_the_loop: bool) {
        self.set_up = true;
        self.in_the_loop = in_the_loop;
    }

    /// `wp_reset_postdata()`: the global post is the main query's again,
    /// set up when there is one.
    pub fn reset_postdata(&mut self, request: &Request) {
        self.global = 0;
        self.set_up |= !request.posts.is_empty();
    }

    /// `rewind_posts()`.
    pub fn rewind_posts(&mut self) {
        self.current = None;
    }

    /// `in_the_loop()`.
    pub fn in_the_loop(&self) -> bool {
        self.in_the_loop
    }

    /// The conditional tag `name` with its arguments.
    pub fn is(&self, scope: &Scope<'_>, name: &str, args: &[Value]) -> Result<bool, Unserved> {
        let (site, request) = (scope.site, scope.request);
        let queried = request.posts.first().filter(|_| request.singular);
        let kind = queried.map(|post| post.post_type.as_bytes());
        let as_page = kind == Some(b"page") || request.attachment_page;
        let date = Dates::of(request);
        let given = args.first();
        let answer = match name {
            "is_user_logged_in" => site.logged_in(0).is_some(),
            "is_home" => request.home,
            "is_front_page" => request.front_page,
            // A singular query that found no post is singular still, with no
            // post type for the arguments to name.
            "is_singular" => match kind {
                Some(kind) => named(args.first(), kind),
                None => request.singular && args.first().is_none_or(Value::is_empty),
            },
            "is_single" => match queried.filter(|_| !as_page) {
                Some(post) => names_post(site, post, given, false),
                None => queried.is_none() && missing(request, false, given),
            },
            "is_page" => match queried.filter(|_| as_page) {
                Some(post) => names_post(site, post, given, true),
                None => queried.is_none() && missing(request, true, given),
            },
            "is_attachment" => request.attachment,
            "is_archive" => request.archive.is_some(),
            "is_category" => names_archive_term(request, Taxonomy::Category, given),
            "is_tag" => names_archive_term(request, Taxonomy::Tag, given),
            "is_tax" => match &request.archive {
                Some(Archive::Custom(taxonomy, _, term)) => {
                    named(given, taxonomy.as_bytes()) && names_term(term.as_ref(), args.get(1))
                }
                Some(Archive::Term(Taxonomy::Format, term)) => {
                    named(given, b"post_format") && names_term(term.as_ref(), args.get(1))
                }
                _ => false,
            },
            "is_post_type_archive" => match &request.archive {
                Some(Archive::PostType(kind, _)) => named(args.first(), kind.as_bytes()),
                _ => false,
            },
            "is_date" => request.date,
            "is_year" => date.year,
            "is_month" => date.month,
            "is_day" => date.day,
            "is_time" => date.time,
            "is_search" => request.search.is_some(),
            "is_404" => request.not_found,
            "is_paged" => paged(request),
            "is_preview" => request.preview,
            "is_feed" => request.feed,
            "is_comment_feed" => comment_feed(request),
            "is_embed" => request.embed,
            "is_robots" => request.robots,
            "is_favicon" => request.favicon,
            "is_trackback" => request.trackback,
            "is_privacy_policy" => {
                let option = site.option("wp_page_for_privacy_policy");
                let id = Value::String(option.unwrap_or_default()).to_int();
                id != 0 && u64::try_from(id).ok() == Some(request.queried_object_id)
            }
            "is_page_template" => kind.is_some() && page_template(site, request, args.first()),
            "in_the_loop" => self.in_the_loop,
            "has_custom_logo" => logo(site, &self.theme.1).is_some(),
            "is_multi_author" => is_multi_author(site, request.now),
            "has_header_image"
            | "has_header_video"
            | "has_custom_header"
            | "is_header_video_active" => match self.header_get(scope, name, args) {
                Some(Ok(Value::Bool(answer))) => answer,
                _ => return Err(Unserved),
            },
            "is_author" => match &request.archive {
                Some(Archive::Author(_, user)) => names_author(site, user.as_ref(), given),
                _ => false,
            },
            // The front end, in English.
            "is_rtl" => false,
            "is_customize_preview" => site.customize_preview(),
            "wp_is_json_request" if args.is_empty() => request.agent.json,
            "$is_IE" if args.is_empty() => request.agent.ie,
            "has_nav_menu" => match args {
                [location] => {
                    let location = location.to_php_string();
                    let registered = scope.menus.iter().any(|menu| menu.as_bytes() == location);
                    let has = registered && has_location(site, &location);
                    apply_filters("has_nav_menu", has, &[&location])
                }
                _ => return Err(Unserved),
            },
            "is_nav_menu" => match args {
                [menu] => archives::is_nav_menu(site, menu),
                _ => return Err(Unserved),
            },
            "is_active_sidebar" => match args {
                [index] => sidebars::is_active_sidebar((site, scope.sidebars), index),
                _ => return Err(Unserved),
            },
            _ => return self.is_post(scope, name, args),
        };
        Ok(answer)
    }

    /// What the template tag `name` prints.
    pub fn print(
        &mut self,
        scope: &Scope<'_>,
        (name, args): (&str, &[Value]),
    ) -> Result<Vec<u8>, Unserved> {
        let (site, request) = (scope.site, scope.request);
        let supports = scope.supports;
        let theme = (self.theme.0.as_str(), self.theme.1.as_str());
        Ok(match name {
            "language_attributes" => language_attributes(site, args.first()),
            "body_class" => {
                let background = (scope.custom_background)()?;
                let embeds = supports("responsive-embeds");
                let given = given_classes(args.first());
                let classes = body_classes(site, request, theme, (embeds, background), &given);
                [&b"class=\""[..], &classes, b"\""].concat()
            }
            "wp_body_open" => {
                self.body_opened = true;
                // `wp_admin_bar_render()`, at priority 0.
                let bar = ClassicBar::of(supports, true);
                let toolbar = Core::at(0, || site.toolbar(request, &bar).into_bytes());
                do_action_printing("wp_body_open", &[], vec![toolbar])
            }
            // Its `loading` is given, so where it prints does not count.
            "the_custom_logo" => {
                let options = ImageOptions::default();
                let unlink = supports("custom-logo/unlink-homepage-logo");
                custom_logo((site, request), (theme.1, unlink), &self.loading, &options)
            }
            "wp_strip_all_tags" => match args {
                [text] => hyscribe_kses::wp_strip_all_tags(&text.to_php_string(), false),
                _ => return Err(Unserved),
            },
            "dynamic_sidebar" => match args {
                [index] => self.dynamic_sidebar(scope, index)?,
                _ => return Err(Unserved),
            },
            _ => return self.print_tag(scope, name, args),
        })
    }

    /// What the template tag `name` answers.
    pub fn get(
        &mut self,
        scope: &Scope<'_>,
        name: &str,
        args: &[Value],
    ) -> Result<Value, Unserved> {
        let (site, request) = (scope.site, scope.request);
        match name {
            // With `echo` false, whatever the arguments say.
            "wp_nav_menu" => {
                let args = NavMenuArgs::parse(site, args.first().unwrap_or(&Value::Null));
                match wp_nav_menu(site, request, &args, &mut self.printed) {
                    NavMenu::Printed(markup) => Ok(Value::String(markup)),
                    NavMenu::False => Ok(Value::Bool(false)),
                    NavMenu::PageMenu(array) => {
                        let context = Renderer::new(scope.theme.theme(), site, request).context;
                        wp_page_menu(&context, &array)
                            .map(Value::String)
                            .ok_or(Unserved)
                    }
                    NavMenu::NotPorted => Err(Unserved),
                }
            }
            "get_queried_object_id" if args.is_empty() => {
                Ok(Value::Int(request.queried_object_id as i64))
            }
            "wp_unique_id" if args.len() < 2 => {
                self.unique_id += 1;
                let prefix = args.first().map(Value::to_php_string).unwrap_or_default();
                Ok(Value::String(
                    [prefix, self.unique_id.to_string().into()].concat(),
                ))
            }
            // `the_custom_logo()` with the markup returned.
            "get_custom_logo" if args.is_empty() => {
                let options = ImageOptions::default();
                let unlink = (scope.supports)("custom-logo/unlink-homepage-logo");
                let theme = (site, request);
                let logo = custom_logo(
                    theme,
                    (self.theme.1.as_str(), unlink),
                    &self.loading,
                    &options,
                );
                Ok(Value::String(logo))
            }
            "get_template_directory_uri" if args.is_empty() => {
                Ok(Value::String(template_directory_uri(site, &self.theme.0)))
            }
            _ => request_value(site, request, (name, args))
                .unwrap_or_else(|| self.get_tag(scope, name, args)),
        }
    }
}

/// The values of the request an extension's `context` reads (SDK 0.6)
/// beside the template tags, none for another name or arguments.
fn request_value(
    site: &dyn Site,
    request: &Request,
    (name, args): (&str, &[Value]),
) -> Option<Result<Value, Unserved>> {
    Some(match (name, args) {
        ("get_queried_object", []) => queried_object(request),
        ("REQUEST_URI", []) => Ok(Value::String(request.uri.clone())),
        // `get_rest_url( null, $path )`, its path given a leading slash.
        ("get_rest_url", [] | [Value::Null] | [Value::Null, _]) => {
            let path = args.get(1).map(Value::to_php_string).unwrap_or_default();
            let start = path.iter().position(|&b| b != b'/').unwrap_or(path.len());
            let route = [&b"/"[..], path.get(start..).unwrap_or_default()].concat();
            let links = Permalinks::of(site);
            let route = String::from_utf8_lossy(&route);
            Ok(Value::String(rest_url(&site.home_url(), &links, &route)))
        }
        // English only: another `WPLANG` is not ported.
        ("get_locale", []) => match site.option("WPLANG") {
            Some(locale) if !is_empty_string(&locale) => Err(Unserved),
            _ => Ok(Value::String(b"en_US".to_vec())),
        },
        _ => return None,
    })
}

/// `is_paged()`, which `set_404()` clears.
fn paged(request: &Request) -> bool {
    request.is_paged() && !request.not_found
}

/// `get_queried_object()`'s identifying fields: a post shown on its own,
/// a term's or an author's archive, none elsewhere. A page for posts is not
/// ported.
fn queried_object(request: &Request) -> Result<Value, Unserved> {
    let field = |key: &str, value: Value| (Key::String(key.as_bytes().to_vec()), value);
    let id = |id: u64| Value::Int(id as i64);
    let fields = match (&request.archive, request.posts.first()) {
        _ if request.home && request.queried_object_id != 0 => return Err(Unserved),
        (_, Some(post)) if request.singular => vec![
            field("ID", id(post.id)),
            field(
                "post_type",
                Value::String(post.post_type.clone().into_bytes()),
            ),
        ],
        (Some(Archive::Term(taxonomy, Some(term))), _) => vec![
            field("term_id", id(term.id)),
            field("taxonomy", Value::String(taxonomy.name().into())),
        ],
        (Some(Archive::Custom(taxonomy, _, Some(term))), _) => vec![
            field("term_id", id(term.id)),
            field("taxonomy", Value::String(taxonomy.clone().into_bytes())),
        ],
        // The post type object, by its name.
        (Some(Archive::PostType(kind, object)), _) => vec![
            field("name", Value::String(kind.clone().into_bytes())),
            field("label", Value::String(object.label.clone())),
            field("has_archive", Value::String(object.has_archive.clone())),
            field("hierarchical", Value::Bool(object.hierarchical)),
            field("public", Value::Bool(object.public)),
        ],
        (Some(Archive::Author(_, Some(user))), _) => vec![field("ID", id(user.id))],
        _ => return Ok(Value::Null),
    };
    Ok(Value::Array(fields))
}

/// `get_template_directory_uri()` of `template`: under the themes folder
/// of `content_url()`, the `siteurl` option's `wp-content`, through the
/// filters of each, as on a request whose scheme the option names.
fn template_directory_uri(site: &dyn Site, template: &str) -> Vec<u8> {
    let siteurl = site.option("siteurl").unwrap_or_default();
    let path = b"/themes".to_vec();
    let content = [&siteurl[..], b"/wp-content/themes"].concat();
    let root = apply_filters("content_url", content, &[&path]);
    let template = String::from_utf8_lossy(&rawurlencode(template.as_bytes())).replace("%2F", "/");
    let args: [&dyn std::any::Any; 2] = [&siteurl, &template];
    let root = apply_filters("theme_root_uri", root, &args);
    let uri = [&root[..], b"/", template.as_bytes()].concat();
    let args: [&dyn std::any::Any; 2] = [&template, &root];
    apply_filters("template_directory_uri", uri, &args)
}

/// Whether `kind` is among the post types `is_singular( $post_types )`
/// names: any when it names none.
fn named(post_types: Option<&Value>, kind: &[u8]) -> bool {
    let types = match post_types {
        Some(Value::Array(types)) => types.iter().map(|(_, t)| t.to_php_string()).collect(),
        Some(one) if !one.is_empty() => vec![one.to_php_string()],
        _ => return true,
    };
    types.is_empty() || types.iter().any(|t| t == kind)
}

/// `(array) $arg`, each value as `strval()` gives it; no caller passes null,
/// as an empty argument names nothing.
fn strings(arg: &Value) -> Vec<Vec<u8>> {
    match arg {
        Value::Array(values) => values.iter().map(|(_, v)| v.to_php_string()).collect(),
        one => vec![one.to_php_string()],
    }
}

/// The `$css_class` of `get_body_class()` and `get_post_class()`: an array's
/// values, or a text split at its blanks, where a leading one leaves an
/// empty class as in PHP.
fn given_classes(given: Option<&Value>) -> Vec<Vec<u8>> {
    match given.filter(|given| !given.is_empty()) {
        None => Vec::new(),
        Some(classes @ Value::Array(_)) => strings(classes),
        Some(text) => {
            let text = text.to_php_string();
            let words = text.split(|b| b.is_ascii_whitespace() || *b == b'\x0b');
            let words: Vec<&[u8]> = words.collect();
            let ends = [0, words.len() - 1];
            let kept = words.iter().enumerate();
            let kept = kept.filter(|(at, word)| !word.is_empty() || ends.contains(at));
            kept.map(|(_, word)| word.to_vec()).collect()
        }
    }
}

/// Whether `is_author( $author )` names the archive's `user`: nothing named,
/// or its ID, nickname or nicename.
fn names_author(site: &dyn Site, user: Option<&User>, arg: Option<&Value>) -> bool {
    let Some(arg) = arg.filter(|arg| !arg.is_empty()) else {
        return true;
    };
    let named = strings(arg);
    user.is_some_and(|user| {
        named.contains(&user.id.to_string().into_bytes())
            || named.contains(&user.nicename)
            || named.contains(&site.nickname(user.id))
    })
}

/// Whether `is_single( $post )` or `is_page( $page )` names the queried
/// `post`: nothing named, or its ID, title or name. A path, a value with a
/// slash after its first byte, names it when `get_page_by_path()` finds it
/// there: among the pages for `is_page()`, among the posts of its own type
/// for `is_single()`.
fn names_post(site: &dyn Site, post: &Post, arg: Option<&Value>, page: bool) -> bool {
    let Some(arg) = arg.filter(|arg| !arg.is_empty()) else {
        return true;
    };
    let wanted = strings(arg);
    let id = post.id.to_string().into_bytes();
    if wanted
        .iter()
        .any(|w| *w == id || *w == post.title || *w == post.name)
    {
        return true;
    }
    let kind = if page {
        "page"
    } else {
        post.post_type.as_str()
    };
    wanted
        .iter()
        .filter(|w| w.iter().skip(1).any(|&b| b == b'/'))
        .any(|path| {
            let path = String::from_utf8_lossy(path);
            site.page_id_by_path(&path, kind) == Some(post.id)
        })
}

/// Whether the queried `term` is among those `arg` names, by `term_id`,
/// `name` or `slug`, as `is_tax()` and `is_category()` match them: any term
/// when it names none, none when no term is queried.
fn names_term(term: Option<&Term>, arg: Option<&Value>) -> bool {
    let Some(arg) = arg.filter(|arg| !arg.is_empty()) else {
        return true;
    };
    let wanted = strings(arg);
    term.is_some_and(|term| {
        let id = term.id.to_string().into_bytes();
        [&id, &term.name, &term.slug]
            .into_iter()
            .any(|own| wanted.contains(own))
    })
}

/// `is_category( $category )` or `is_tag( $tag )`.
fn names_archive_term(request: &Request, taxonomy: Taxonomy, arg: Option<&Value>) -> bool {
    match &request.archive {
        Some(Archive::Term(kind, term)) if *kind == taxonomy => names_term(term.as_ref(), arg),
        _ => false,
    }
}

/// `is_page_template( $template )` of the queried post shown on its own.
fn page_template(site: &dyn Site, request: &Request, template: Option<&Value>) -> bool {
    let slug = page_template_slug(site, request.queried_object_id);
    let default = |slug: &Option<Vec<u8>>, name: &[u8]| name == b"default" && slug.is_none();
    match template {
        Some(Value::Array(names)) => names.iter().any(|(_, name)| {
            let name = name.to_php_string();
            default(&slug, &name) || slug.as_deref() == Some(&name[..])
        }),
        Some(name) if !name.is_empty() => {
            let name = name.to_php_string();
            default(&slug, &name) || slug.as_deref() == Some(&name[..])
        }
        _ => slug.is_some(),
    }
}

/// Which date archive `WP_Query::parse_query()` makes of the query vars.
#[derive(Default)]
struct Dates {
    year: bool,
    month: bool,
    day: bool,
    time: bool,
}

impl Dates {
    fn of(request: &Request) -> Dates {
        let mut dates = Dates::default();
        if !request.date {
            return dates;
        }
        let var = |name| request.vars.get_str(name).map_or(0, Value::to_int);
        dates.time = var("hour") != 0 || var("minute") != 0 || var("second") != 0;
        let mut dated = dates.time;
        for (name, flag) in [
            ("day", &mut dates.day),
            ("monthnum", &mut dates.month),
            ("year", &mut dates.year),
        ] {
            if var(name) != 0 && !dated {
                *flag = true;
                dated = true;
            }
        }
        let m = request.vars.get_str("m").map(Value::to_php_string);
        let digits = m.map_or(0, |m| m.iter().filter(|b| b.is_ascii_digit()).count());
        match digits {
            0 => {}
            10.. => dates.time = true,
            8..=9 => dates.day = true,
            6..=7 => dates.month = true,
            _ => dates.year = true,
        }
        dates
    }
}

/// `get_language_attributes( $doctype )` in English, as `language_attributes()`
/// prints it.
fn language_attributes(site: &dyn Site, doctype: Option<&Value>) -> Vec<u8> {
    let doctype = doctype.map_or(b"html".to_vec(), Value::to_php_string);
    let html_type = site.option("html_type");
    let text_html = html_type.as_deref() == Some(b"text/html");
    let mut attributes: Vec<&[u8]> = Vec::new();
    if text_html || doctype == b"html" {
        attributes.push(b"lang=\"en-US\"");
    }
    let other = html_type.is_some_and(|t| !is_empty_string(&t) && t != b"text/html");
    if other || doctype == b"xhtml" {
        attributes.push(b"xml:lang=\"en-US\"");
    }
    let output = attributes.join(&b' ');
    apply_filters("language_attributes", output, &[&doctype])
}

/// `is_multi_author()`: the transient PHP keeps (`_transient_is_multi_author`,
/// unless it has expired), else the read PHP makes. PHP stores that answer in
/// the transient; here it is read again on each page that asks.
fn is_multi_author(site: &dyn Site, now: i64) -> bool {
    let expired = site
        .option("_transient_timeout_is_multi_author")
        .is_some_and(|timeout| Value::String(timeout).to_int() < now);
    let stored = site
        .option("_transient_is_multi_author")
        .filter(|_| !expired);
    let multi = match stored {
        Some(stored) => !is_empty_string(&stored),
        None => site.multi_author(),
    };
    apply_filters("is_multi_author", multi, &[])
}

/// `is_page()`, or `is_single()`, of a singular request that found no post,
/// which names none.
fn missing(request: &Request, page: bool, given: Option<&Value>) -> bool {
    let asks = |name: &str| request.vars.get_str(name).is_some_and(|v| !v.is_empty());
    let as_page = asks("page_id") || asks("pagename");
    request.singular && as_page == page && given.is_none_or(Value::is_empty)
}

/// `is_comment_feed()`: a feed asked for its comments, or a singular one not
/// asked for its posts.
fn comment_feed(request: &Request) -> bool {
    let var = |name: &str| request.vars.get_str(name).filter(|v| !v.is_empty());
    let named = var("feed")
        .is_some_and(|feed| crate::formatting::contains(&feed.to_php_string(), b"comments-"));
    let asked = named || var("withcomments").is_some();
    let of_post = request.singular && var("withoutcomments").is_none();
    request.feed && !request.not_found && (asked || of_post)
}

#[cfg(test)]
mod tests;
