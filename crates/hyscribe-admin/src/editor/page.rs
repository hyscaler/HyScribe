// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block editor's page, `edit-form-blocks.php` with the admin around
//! it: its REST preload paths, and the page once their answers are known.

use hyscribe_kses::esc_html;
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value, add_query_arg, is_empty_string};
use hyscribe_render::global::with_post;
use hyscribe_render::head::json_hex_tag;
use hyscribe_render::link::item_route;
use hyscribe_render::post::admin_title;
use hyscribe_render::theme::Theme;

use super::form::{self, Editing};
use super::settings;
use crate::admin_bar::{About, BarSite, BarView};
use crate::assets::{Assets, Urls};
use crate::menu::Screen;
use crate::own_types::OwnType;
use crate::page::{Extras, Page, Request, admin_page_with};
use crate::posts::PostsSite;

/// The fields of the REST index the editor's site entity reads, in its order.
pub(crate) const INDEX_FIELDS: &str = "description,generate_animated_image_subsizes,gmt_offset,home,image_max_bit_depth,image_sizes,image_size_threshold,image_strip_meta,name,site_icon,site_icon_url,site_logo,timezone_string,url,page_for_posts,page_on_front,show_on_front";

/// `rest_get_route_for_post_type_items()` of the post types the page names:
/// empty for one of `own` without REST items.
fn items_route(post_type: &str, own: &[OwnType]) -> String {
    let hidden = |own: &OwnType| own.name == post_type && !own.show_in_rest;
    if own.iter().any(hidden) {
        return String::new();
    }
    let route = match post_type {
        "attachment" => "/wp/v2/media",
        "page" => "/wp/v2/pages",
        "wp_block" => "/wp/v2/blocks",
        "wp_template" => "/wp/v2/templates",
        kind => own
            .iter()
            .find(|own| own.name == kind)
            .map_or("/wp/v2/posts", |own| own.items_route.as_str()),
    };
    hyscribe_render::link::items_route(false, post_type, route.to_string())
}

/// `edit-form-blocks.php`'s `$preload_paths` for `post`: each method and
/// path. `styles` is the theme's global styles post, `edit_theme` whether
/// the user may edit the theme's options, `own` the extensions' post types.
pub fn preload_paths(
    post: &Post,
    own: &[OwnType],
    styles: u64,
    edit_theme: bool,
    stylesheet: &str,
) -> Vec<(&'static str, String)> {
    let kind = &post.post_type;
    let items_route = |kind: &str| items_route(kind, own);
    let route = item_route(&items_route(kind), post.id);
    let mut lookup = if kind == "page" {
        "page".to_string()
    } else {
        format!("single-{kind}")
    };
    if !post.name.is_empty() {
        lookup = format!("{lookup}-{}", String::from_utf8_lossy(&post.name));
    }
    // `block_editor_rest_api_preload()` starts every path at the root.
    let rooted = |path: String| match path.starts_with('/') {
        true => path,
        false => format!("/{path}"),
    };
    let context = if edit_theme { "edit" } else { "view" };
    let get = |path: String| ("GET", rooted(path));
    let options = |path: &str| ("OPTIONS", rooted(path.to_string()));
    vec![
        get("/wp/v2/types?context=view".into()),
        get("/wp/v2/taxonomies?context=view".into()),
        get(format!("{route}?context=edit")),
        get(format!("/wp/v2/types/{kind}?context=edit")),
        get("/wp/v2/users/me".into()),
        options(&items_route("attachment")),
        options(&items_route("page")),
        options(&items_route("wp_block")),
        options(&items_route("wp_template")),
        get(format!("{route}/autosaves?context=edit")),
        get("/wp/v2/settings".into()),
        options("/wp/v2/settings"),
        get(format!(
            "/wp/v2/global-styles/themes/{stylesheet}?context=view"
        )),
        get(format!(
            "/wp/v2/global-styles/themes/{stylesheet}/variations?context=view"
        )),
        get("/wp/v2/themes?context=edit&status=active".into()),
        options(&format!("/wp/v2/global-styles/{styles}")),
        get(format!("/wp/v2/global-styles/{styles}?context={context}")),
        get("/wp/v2/block-patterns/categories".into()),
        get(format!("/?_fields={INDEX_FIELDS}")),
        get(format!("/wp/v2/templates/lookup?slug={lookup}")),
        get("/wp/v2/templates/lookup?slug=front-page".into()),
        get("/wp/v2/taxonomies?context=edit".into()),
        options(&items_route(kind)),
        // `useViewConfig` asks for the form of the post type only.
        get(format!(
            "/wp/v2/view-config?kind=postType&name={kind}&_fields=form"
        )),
        // `_wp_preload_entity_actions()` and `_wp_preload_entity_fields()`.
        get(format!("/wp/v2/entity-actions?kind=postType&name={kind}")),
        get(format!("/wp/v2/entity-fields?kind=postType&name={kind}")),
    ]
}

/// The answer to one preloaded request: `None` where it is not ported,
/// else a 200 answer's data and headers, if it is one.
pub type Answered = Option<Option<(Value, Value)>>;

/// `rest_preload_api_request()`'s memo of what `answered` gives each of
/// `paths`, a 200 answer's data and headers; `None` where one is not
/// ported.
pub fn preloaded(
    paths: &[(&'static str, String)],
    answered: &dyn Fn(&str, &str) -> Answered,
) -> Option<Value> {
    let mut memo: Vec<(Key, Value)> = Vec::new();
    let mut options: Vec<(Key, Value)> = Vec::new();
    for (method, path) in paths {
        let Some((body, headers)) = answered(method, path)? else {
            continue;
        };
        let entry = Value::Array(vec![
            (Key::String(b"body".to_vec()), body),
            (Key::String(b"headers".to_vec()), headers),
        ]);
        let key = Key::String(path.clone().into_bytes());
        let list = if *method == "OPTIONS" {
            if options.is_empty() {
                // The `OPTIONS` entry keeps the place of its first path.
                memo.push((Key::String(b"OPTIONS".to_vec()), Value::Null));
            }
            &mut options
        } else {
            &mut memo
        };
        match list.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = entry,
            None => list.push((key, entry)),
        }
    }
    let at = memo
        .iter_mut()
        .find(|(k, _)| k.to_php_string() == b"OPTIONS");
    if let Some((_, value)) = at {
        *value = Value::Array(options);
    }
    Some(Value::Array(memo))
}

/// `enqueue_editor_block_styles_assets()`'s script: the block styles the
/// theme registers, its own and its style partials', unless an extension is
/// the theme (`replaced`), then `added`, those of the extensions.
pub fn block_styles_script(
    theme: &Theme,
    (replaced, added): (bool, Vec<(String, Value)>),
) -> String {
    let own = ["block_styles", "partial_styles"]
        .into_iter()
        .filter(|_| !replaced)
        .flat_map(|name| theme.registered(name))
        .map(|(_, entry)| {
            let block = entry
                .get(&Key::Int(0))
                .map(Value::to_php_string)
                .unwrap_or_default();
            let style = entry.get(&Key::Int(1)).cloned().unwrap_or_default();
            (block, style)
        });
    let added = added
        .into_iter()
        .map(|(block, style)| (block.into_bytes(), style));
    let lines: String = own
        .chain(added)
        .map(|(block, style)| {
            let field = |name: &str| style.get_str(name).cloned().unwrap_or_default();
            let mut shown = vec![
                (Key::String(b"name".to_vec()), field("name")),
                (Key::String(b"label".to_vec()), field("label")),
            ];
            let default = style
                .get_str("is_default")
                .filter(|set| **set != Value::Null);
            shown.extend(default.map(|set| (Key::String(b"isDefault".to_vec()), set.clone())));
            let json = json_hex_tag(&Value::Array(shown));
            format!(
                "\twp.blocks.registerBlockStyle( '{}', {} );\n",
                String::from_utf8_lossy(&block),
                String::from_utf8_lossy(&json)
            )
        })
        .collect();
    format!("( function() {{\n{lines}}} )();")
}

/// What both editors' pages add to `assets`: the global stylesheet's
/// variables, the theme's block styles, and `preloads`, the memo
/// [`preloaded`] gives.
pub(crate) fn editor_assets(site: &dyn PostsSite, assets: &mut Assets, preloads: &Value) {
    // `enqueue_block_assets`' own styles of the theme, queued after the session check's.
    for (handle, src, ver) in site.active_theme().editor_styles().iter().rev() {
        assets.register_style(handle, src, ver);
        assets.enqueue_style_after("wp-auth-check", handle);
    }
    block_editor_data(site, assets);
    let preload = format!(
        "wp.apiFetch.use( wp.apiFetch.createPreloadingMiddleware( {} ) );",
        String::from_utf8_lossy(&json_hex_tag(preloads))
    );
    assets.add_inline_script("wp-api-fetch", "after", &preload);
}

/// What every block editor adds to registered assets: the global
/// stylesheet's variables and the theme's block styles.
pub(crate) fn block_editor_data(site: &dyn PostsSite, assets: &mut Assets) {
    let variables = site
        .active_theme()
        .global_styles()
        .stylesheet_of("variables");
    assets.set_style_data(
        "global-styles-css-custom-properties",
        "after",
        Value::Array(vec![(Key::Int(0), crate::page::text(&variables))]),
    );
    // Added again as the editor's canvas collects its assets.
    let css = super::assets::block_style_css(site.active_theme());
    let css = css.iter().map(|(_, css)| css.clone());
    let css = css
        .clone()
        .chain(css)
        .zip(0..)
        .map(|(css, i)| (Key::Int(i), css));
    let css: Vec<(Key, Value)> = css.collect();
    if !css.is_empty() {
        assets.set_style_data("wp-block-library", "after", Value::Array(css));
    }
    let script = block_styles_script(site.active_theme(), site.extension_block_styles());
    assets.add_inline_script("wp-block-styles", "after", &script);
}

/// `wp_tinymce_inline_scripts()`'s settings for the classic block.
const TINYMCE: &str = "window.wpEditorL10n = {\n\t\ttinymce: {\n\t\t\tbaseURL: \"%site_url%/wp-includes/js/tinymce\",\n\t\t\tsuffix: \".min\",\n\t\t\tsettings: {plugins:\"charmap,colorpicker,hr,lists,media,paste,tabfocus,textcolor,fullscreen,wordpress,wpautoresize,wpeditimage,wpemoji,wpgallery,wplink,wpdialogs,wptextpattern,wpview\",toolbar1:\"formatselect,bold,italic,bullist,numlist,blockquote,alignleft,aligncenter,alignright,link,unlink,wp_more,spellchecker,wp_add_media,wp_adv\",toolbar2:\"strikethrough,hr,forecolor,pastetext,removeformat,charmap,outdent,indent,undo,redo,wp_help\",toolbar3:\"\",toolbar4:\"\",external_plugins:[],classic_block_editor:true},\n\t\t}\n\t}";

/// `_WP_Editors::print_default_editor_scripts()`, without and with rich
/// editing, which loads TinyMCE.
const DEFAULT_EDITOR: &str = include_str!("default-editor.html");

/// [`DEFAULT_EDITOR`] with rich editing.
const RICH_EDITOR: &str = include_str!("rich-editor.html");

/// The default editor's scripts, with TinyMCE when `rich`.
pub(crate) fn default_editor(rich: bool) -> &'static str {
    if rich { RICH_EDITOR } else { DEFAULT_EDITOR }
}

/// The block editor's page of `editing`, with `preloads`, the memo
/// [`preloaded`] gives; `None` for a user the menu turns away. The post is
/// PHP's global `$post` while it is made, as `post.php` sets it.
pub fn editor_page(
    site: &dyn PostsSite,
    editing: &Editing,
    preloads: &Value,
    request: &Request,
) -> Option<String> {
    with_post(editing.post.id, || {
        page_of(site, editing, preloads, request)
    })
}

fn page_of(
    site: &dyn PostsSite,
    editing: &Editing,
    preloads: &Value,
    request: &Request,
) -> Option<String> {
    let post = editing.post;
    let custom = form::custom_settings(site, editing);
    let settings = settings::get_block_editor_settings(site, custom, settings::Editor::Post(post));
    let kind = form::kind_of(site, post);
    let labels = kind.labels();
    let edits = form::initial_edits(&kind, post);
    let placed = super::boxes::place(site, post);
    let after = form::scripts_after(site, (&settings, &edits), post, &placed);
    let featured =
        kind.supports("thumbnail") && site.active_theme().thumbnails_for(&post.post_type);
    let featured = featured.then_some(Value::Int(-1));
    let (templates, media) =
        crate::media::enqueue_media(site, request.browser, Some((post.id, featured)));
    // `wp_heartbeat_set_suspension()`: the editors keep the heartbeat.
    let heartbeat = format!(
        "var heartbeatSettings = {{\"nonce\":\"{}\",\"suspension\":\"disable\"}};",
        site.nonce("heartbeat-nonce")
    );
    let mut script_data = crate::media::labelled(media, &labels).to_vec();
    script_data.push(("heartbeat", heartbeat));
    let new = post.status == "auto-draft";
    let mut title = form::heading(&labels, post);
    // `admin-header.php` names the post edited.
    let shown = admin_title(post);
    if !new && !is_empty_string(&shown) {
        let shown = hyscribe_kses::strip_tags(&shown);
        title = format!("{title} &#8220;{}&#8221;", String::from_utf8_lossy(&shown));
    }
    let meta_boxes = crate::page::text(&format!(
        "var _wpMetaBoxUrl = {};",
        String::from_utf8_lossy(&json_hex_tag(&crate::page::text(&format!(
            "{}?post={}&action=edit&meta-box-loader=1&meta-box-loader-nonce={}",
            BarSite::admin_url(site, "post.php"),
            post.id,
            site.nonce("meta-box-loader")
        ))))
    ));
    let site_url = Urls::site_url(site);
    let more = |assets: &mut Assets| {
        editor_assets(site, assets, preloads);
        assets.add_inline_script(
            "wp-block-library",
            "before",
            &TINYMCE.replace("%site_url%", &site_url),
        );
        assets.add_inline_script(
            "wp-editor",
            "before",
            &String::from_utf8_lossy(&meta_boxes.to_php_string()),
        );
        for (handle, script) in &after {
            assets.add_inline_script(handle, "after", script);
        }
        if request.browser.isolated {
            let script = crate::media::upload_pipeline_script(site, true);
            assets.add_inline_script("media-upload-pipeline", "before", &script);
        }
    };
    let modules = ["@wordpress/latex-to-mathml/loader".to_string()];
    let rich = form::rich_editing(site, request.browser);
    let editor = default_editor(rich).replace("%site_url%", &site_url);
    let footer = format!("{editor}{}", crate::wp_editor::link_dialog(site));
    let scripts = crate::media::with_frame_upload(request.browser, &form::SCRIPTS);
    let extras = Extras {
        body_class: " is-fullscreen-mode",
        block_editor: true,
        modules: &modules,
        own_modules: &[],
        enqueued: None,
        assets: Some(&more),
        footer: Some(&footer),
        late: None,
        callback: None,
        grid: false,
    };
    // `edit-form-blocks.php` leaves PHP with a line break, and the footer
    // starts with the one that ends the markup.
    let body = form::body(site, editing, &placed);
    let content = format!("\n{}", body.strip_suffix('\n').unwrap_or(&body));
    // `wp_admin_bar_edit_menu()`: a draft's preview, else the post.
    let link = site.permalink(post);
    let (link, about) = match post.status.as_str() {
        "draft" => {
            let preview = add_query_arg(&[(b"preview", Some(b"true"))], link.as_bytes());
            let preview = String::from_utf8_lossy(&preview).into_owned();
            (preview, About::Preview(post.id))
        }
        _ => (link, About::View),
    };
    let label = esc_html(labels.view_item.as_bytes());
    let viewed = !new && kind.in_admin_bar() && site.can_post("read_post", post);
    let view = viewed.then_some(BarView {
        title: &label,
        href: &link,
        about,
    });
    let (parent, add) = (kind.file("edit.php"), kind.file("post-new.php"));
    let page = Page {
        screen: Screen {
            pagenow: if new { "post-new.php" } else { "post.php" },
            typenow: &post.post_type,
            taxonomy: "",
            parent_file: Some(&parent),
            submenu_file: Some(if new { &add } else { &parent }),
            plugin_page: None,
        },
        id: &post.post_type,
        title: &title,
        help: &[],
        sidebar: "",
        screen_options: "",
        styles: &form::STYLES,
        scripts: &scripts,
        late_scripts: &[],
        script_data: &script_data,
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: &templates,
        footer_scripts: "",
        content: &content,
        canonical: request.canonical,
        origin: request.origin,
        view,
    };
    admin_page_with(site, &page, request.browser, &extras)
}
