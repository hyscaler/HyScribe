// SPDX-License-Identifier: AGPL-3.0-or-later

//! `edit-form-blocks.php`: the editor's own settings, its initial edits, its
//! markup with the meta boxes area, and the styles and scripts it enqueues.

use std::borrow::Cow;

use hyscribe_kses::esc_html;
use hyscribe_model::Post;
use hyscribe_model::hooks::{apply_filters, apply_filters_truthy};
use hyscribe_phpser::{Value, is_empty_string};
use hyscribe_render::template_types::part_areas;
use hyscribe_render::theme::Theme;
use hyscribe_render::user_avatar_url;

use super::boxes::{Placed, available_script, sortables};
use super::settings::{Editor, Settings, block_categories_for};
use super::variations::{Variations, own_variations};
use crate::admin_bar::{BarSite, Browser};
use crate::list_table::wp_referer_field;
use crate::own_types::Labels;
use crate::page::{json, object, text};
use crate::posts::{PostType, PostsSite, lock_holder};

/// The post being edited, as the view found it.
pub struct Editing<'a> {
    /// The post, an auto-draft for `post-new.php`.
    pub post: &'a Post,
    /// The edit lock the view set, `time:user`, unless another user holds it.
    pub lock: &'a str,
    /// The browser that asks.
    pub browser: &'a Browser<'a>,
    /// `$_SERVER['REQUEST_URI']`, slashed.
    pub uri: &'a str,
}

/// `user_can_richedit()` in `browser`, for a user whose `rich_editing` is
/// as stored; the browser as `vars.php` tells it.
pub(crate) fn user_can_richedit(rich_editing: Option<Vec<u8>>, browser: &Browser) -> bool {
    if rich_editing.as_deref() != Some(b"true") {
        return false;
    }
    let agent = String::from_utf8_lossy(browser.user_agent);
    let has = |name: &str| agent.contains(name);
    let lower = agent.to_ascii_lowercase();
    if has("Lynx") {
        false
    } else if has("Edg") {
        true
    } else if has("Opera") || has("OPR/") {
        !browser.is_mobile()
    } else if lower.contains("chrome") {
        true
    } else if lower.contains("safari") {
        let webkit = agent.split_once("AppleWebKit/").map_or(0, |(_, rest)| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().unwrap_or(0)
        });
        !browser.is_mobile() || webkit >= 534
    } else if (has("MSIE") || has("Trident")) && has("Win") {
        has("Trident/7.0;")
    } else {
        // Internet Explorer on a Mac, which says it is like Gecko.
        !(has("MSIE") && has("Mac")) && has("Gecko")
    }
}

/// `user_can_richedit()` for the user of `site`.
pub fn rich_editing(site: &dyn PostsSite, browser: &Browser) -> bool {
    let rich = user_can_richedit(site.user_option("rich_editing"), browser);
    apply_filters_truthy("user_can_richedit", rich, &[])
}

/// The settings `edit-form-blocks.php` gives `get_block_editor_settings()`.
pub fn custom_settings(site: &dyn PostsSite, editing: &Editing) -> Settings {
    let post = editing.post;
    let templates = site.page_templates(&post.post_type);
    let templates = if templates.is_empty() {
        Value::Array(Vec::new())
    } else {
        let named = templates
            .iter()
            .map(|(slug, title)| (slug.as_str(), text(title)));
        // PHP hands the script the title as it is, which escapes it.
        let title = Value::String(b"Default template".to_vec());
        let context = Value::String(b"rest-api".to_vec());
        let title = apply_filters("default_page_template_title", title, &[&context]);
        let default_title = String::from_utf8_lossy(&title.to_php_string()).into_owned();
        let all = [("", text(&default_title))].into_iter().chain(named);
        object(all.collect())
    };
    let id = post.id;
    let lock = match lock_holder(site, post) {
        Some(holder) => {
            let mut user = vec![("name", Value::String(holder.display_name.clone()))];
            let shown = site.option("show_avatars").unwrap_or_default();
            if !is_empty_string(&shown) {
                let option = |name: &str| site.option(name);
                let avatar = user_avatar_url(&option, &holder, 128);
                user.push(("avatar", avatar));
            }
            object(vec![
                ("isLocked", Value::Bool(true)),
                ("user", object(user)),
            ])
        }
        None => object(vec![
            ("isLocked", Value::Bool(false)),
            ("activePostLock", text(editing.lock)),
        ]),
    };
    let utils = object(vec![
        ("nonce", text(&site.nonce(&format!("lock-post_{id}")))),
        (
            "unlockNonce",
            text(&site.nonce(&format!("update-post_{id}"))),
        ),
        ("ajaxUrl", text(&BarSite::admin_url(site, "admin-ajax.php"))),
    ]);
    let custom_fields = site.user_option("enable_custom_fields");
    let rich = rich_editing(site, editing.browser);
    let theme = site.active_theme();
    let mut settings = Settings::default();
    for (key, value) in [
        ("availableTemplates", templates),
        (
            "disablePostFormats",
            Value::Bool(theme.post_formats().is_empty()),
        ),
        ("titlePlaceholder", text("Add title")),
        ("bodyPlaceholder", text("Type / to choose a block")),
        ("autosaveInterval", Value::Int(60)),
        ("richEditingEnabled", Value::Bool(rich)),
        ("postLock", lock),
        ("postLockUtils", utils),
        ("supportsLayout", Value::Bool(theme.has_theme_json())),
        (
            "supportsTemplateMode",
            Value::Bool(theme.has_block_templates()),
        ),
        (
            "enableCustomFields",
            Value::Bool(!Value::String(custom_fields.unwrap_or_default()).is_empty()),
        ),
        (
            "__experimentalAdditionalBlockPatterns",
            Value::Array(Vec::new()),
        ),
        (
            "__experimentalAdditionalBlockPatternCategories",
            Value::Array(Vec::new()),
        ),
    ] {
        settings.set(key, value);
    }
    let own = site.own_types();
    let own = own.iter().find(|own| own.name == post.post_type);
    if let Some(own) = own.filter(|own| !own.template.is_empty()) {
        settings.set("template", own.template.clone());
        let lock = Some(&own.template_lock).filter(|lock| !lock.is_empty());
        settings.set(
            "templateLock",
            lock.map_or(Value::Bool(false), Value::clone),
        );
    }
    if theme.is_block_theme() {
        settings.set("defaultTemplatePartAreas", part_areas());
    }
    settings
}

/// The styles the editor's page enqueues before `admin-header.php`; the
/// last, an alias, holds the global stylesheet's variables.
pub const STYLES: [&str; 7] = [
    "media-views",
    "imgareaselect",
    "editor-buttons",
    "wp-edit-post",
    "wp-block-directory",
    "wp-format-library",
    "global-styles-css-custom-properties",
];

/// The scripts the editor's page enqueues before `admin-header.php`.
pub const SCRIPTS: [&str; 15] = [
    "heartbeat",
    "wp-edit-post",
    "media-editor",
    "media-audiovideo",
    "mce-view",
    "image-edit",
    "editor",
    "quicktags",
    "wplink",
    "jquery-ui-autocomplete",
    "thickbox",
    "media-upload",
    "wp-block-styles",
    "wp-block-directory",
    "wp-format-library",
];

/// The editors' inline scripts of `wp-blocks`: the block categories, the
/// server's block definitions and the bindings sources. They are kept with
/// the theme unless an extension's types add to them.
///
/// `categories` are the ones the editor is given: where an extension's
/// `block_categories_all` changed them, the scripts are made for them.
pub(crate) fn block_scripts<'a>(
    site: &'a dyn PostsSite,
    categories: &Value,
) -> Cow<'a, [String; 3]> {
    let theme = site.active_theme();
    let unchanged = *categories == super::blocks::block_categories();
    match own_variations(site) {
        None if unchanged && hyscribe_model::hooks::block_names().is_empty() => {
            Cow::Borrowed(theme.block_scripts(|| built_scripts(theme, None, categories)))
        }
        own => Cow::Owned(built_scripts(theme, own.as_ref(), categories)),
    }
}

fn built_scripts(theme: &Theme, own: Option<&Variations>, categories: &Value) -> [String; 3] {
    [
        format!("wp.blocks.setCategories( {} );", json(categories)),
        format!(
            "wp.blocks.unstable__bootstrapServerSideBlockDefinitions({});",
            json(&super::blocks::server_block_settings(theme, own))
        ),
        format!(
            "for ( const source of {} ) {{ wp.blocks.registerBlockBindingsSource( source ); }}",
            json(&super::blocks::bindings_sources(theme))
        ),
    ]
}

/// The inline scripts the page adds after registered scripts', by handle.
pub fn scripts_after(
    site: &dyn PostsSite,
    (settings, edits): (&Value, &Value),
    post: &Post,
    placed: &[Placed],
) -> Vec<(&'static str, String)> {
    // `get_block_categories( $post )`, asked again for the script.
    let categories = block_categories_for(Editor::Post(post));
    vec![
        ("wp-blocks", block_scripts(site, &categories).join("\n")),
        (
            "heartbeat",
            "jQuery( function() {\n\t\twp.heartbeat.interval( 10 );\n\t} );".into(),
        ),
        (
            "wp-edit-post",
            format!(
                "( function() {{\n\twindow._wpLoadBlockEditor = new Promise( function( resolve ) {{\n\t\twp.domReady( function() {{\n\t\t\tresolve( wp.editPost.initializeEditor( 'editor', \"{}\", {}, {}, {} ) );\n\t\t}} );\n\t}} );\n}} )();",
                post.post_type,
                post.id,
                json(settings),
                json(edits)
            ),
        ),
        // `the_block_editor_meta_boxes()`: the meta boxes of each location,
        // and its nonces' refresh.
        ("wp-edit-post", available_script(placed)),
        ("heartbeat", NONCES.into()),
    ]
}

/// The meta box loader's nonces, refreshed with the heartbeat.
const NONCES: &str = "( function( $ ) {\n\t\tvar check, timeout;\n\n\t\tfunction schedule() {\n\t\t\tcheck = false;\n\t\t\twindow.clearTimeout( timeout );\n\t\t\ttimeout = window.setTimeout( function() { check = true; }, 300000 );\n\t\t}\n\n\t\t$( document ).on( 'heartbeat-send.wp-refresh-nonces', function( e, data ) {\n\t\t\tvar post_id, $authCheck = $( '#wp-auth-check-wrap' );\n\n\t\t\tif ( check || ( $authCheck.length && ! $authCheck.hasClass( 'hidden' ) ) ) {\n\t\t\t\tif ( ( post_id = $( '#post_ID' ).val() ) && $( '#_wpnonce' ).val() ) {\n\t\t\t\t\tdata['wp-refresh-metabox-loader-nonces'] = {\n\t\t\t\t\t\tpost_id: post_id\n\t\t\t\t\t};\n\t\t\t\t}\n\t\t\t}\n\t\t}).on( 'heartbeat-tick.wp-refresh-nonces', function( e, data ) {\n\t\t\tvar nonces = data['wp-refresh-metabox-loader-nonces'];\n\n\t\t\tif ( nonces ) {\n\t\t\t\tif ( nonces.replace ) {\n\t\t\t\t\tif ( nonces.replace.metabox_loader_nonce && window._wpMetaBoxUrl && wp.url ) {\n\t\t\t\t\t\twindow._wpMetaBoxUrl= wp.url.addQueryArgs( window._wpMetaBoxUrl, { 'meta-box-loader-nonce': nonces.replace.metabox_loader_nonce } );\n\t\t\t\t\t}\n\n\t\t\t\t\tif ( nonces.replace._wpnonce ) {\n\t\t\t\t\t\t$( '#_wpnonce' ).val( nonces.replace._wpnonce );\n\t\t\t\t\t}\n\t\t\t\t}\n\t\t\t}\n\t\t}).ready( function() {\n\t\t\tschedule();\n\t\t});\n\t} )( jQuery );";

/// The type of `post`, a post's own where no extension registers it.
pub(crate) fn kind_of(site: &dyn PostsSite, post: &Post) -> PostType {
    PostType::named(post.post_type.as_bytes(), site.own_types()).unwrap_or_default()
}

/// The screen's `$title`: the type's label for a new post or an edited one.
pub(crate) fn heading(labels: &Labels, post: &Post) -> String {
    match post.status.as_str() {
        "auto-draft" => labels.add_new_item.clone(),
        _ => labels.edit_item.clone(),
    }
}

/// The initial edits of an auto-draft: its title, content and excerpt, as far
/// as its type supports them.
pub(crate) fn initial_edits(kind: &PostType, post: &Post) -> Value {
    if post.status != "auto-draft" {
        return Value::Array(Vec::new());
    }
    let edits = [
        ("title", "title", &post.title),
        ("editor", "content", &post.content),
        ("excerpt", "excerpt", &post.excerpt),
    ];
    let edits = edits
        .into_iter()
        .filter(|(feature, ..)| kind.supports(feature));
    let edits = edits.map(|(_, field, value)| (field, Value::String(value.clone())));
    object(edits.collect())
}

/// The page's `block-editor` markup, with the meta boxes area of a post
/// with no meta boxes, for a request without a referer.
pub fn body(site: &dyn PostsSite, editing: &Editing, placed: &[Placed]) -> String {
    let post = editing.post;
    let new = post.status == "auto-draft";
    let title = heading(&kind_of(site, post).labels(), post);
    let title = esc_html(title.as_bytes());
    let id = post.id;
    let referer_field = wp_referer_field(editing.uri);
    let auto_draft = if new {
        "<input type='hidden' id='auto_draft' name='auto_draft' value='1' />"
    } else {
        ""
    };
    let nonce = |action: &str| site.nonce(action);
    // `wp_original_referer_field()`, which a draft has none of.
    let original = match post.status.as_str() {
        "draft" => "",
        _ => "<input type=\"hidden\" name=\"_wp_original_http_referer\" value=\"\" />",
    };
    let location = |name: &str| {
        let boxes = sortables(placed, name);
        format!(
            "\t\t\t<form class=\"metabox-location-{name}\" onsubmit=\"return false;\">\n\t\t\t<div id=\"poststuff\" class=\"sidebar-open\">\n\t\t\t\t<div id=\"postbox-container-2\" class=\"postbox-container\">\n\t\t\t\t\t<div id=\"{name}-sortables\" class=\"meta-box-sortables\">{boxes}</div>\t\t\t\t</div>\n\t\t\t</div>\n\t\t</form>\n"
        )
    };
    format!(
        "<div class=\"block-editor\">\n\t<h1 class=\"screen-reader-text hide-if-no-js\">{title}</h1>\n\t<div id=\"editor\" class=\"block-editor__container hide-if-no-js\"></div>\n\t<div id=\"metaboxes\" class=\"hidden\">\n\t\t\t<form class=\"metabox-base-form\">\n\t<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"{}\" />{referer_field}\t<input type=\"hidden\" id=\"user-id\" name=\"user_ID\" value=\"{}\" />\n\t<input type=\"hidden\" id=\"hiddenaction\" name=\"action\" value=\"editpost\" />\n\t<input type=\"hidden\" id=\"originalaction\" name=\"originalaction\" value=\"editpost\" />\n\t<input type=\"hidden\" id=\"post_type\" name=\"post_type\" value=\"{}\" />\n\t<input type=\"hidden\" id=\"original_post_status\" name=\"original_post_status\" value=\"{}\" />\n\t<input type=\"hidden\" id=\"referredby\" name=\"referredby\" value=\"\" />\n\n\t{original}{auto_draft}<input type='hidden' id='post_ID' name='post_ID' value='{id}' /><input type=\"hidden\" id=\"meta-box-order-nonce\" name=\"meta-box-order-nonce\" value=\"{}\" /><input type=\"hidden\" id=\"closedpostboxesnonce\" name=\"closedpostboxesnonce\" value=\"{}\" /><input type=\"hidden\" id=\"samplepermalinknonce\" name=\"samplepermalinknonce\" value=\"{}\" />\t</form>\n\t<form id=\"toggle-custom-fields-form\" method=\"post\" action=\"{}\">\n\t\t<input type=\"hidden\" id=\"toggle-custom-fields-nonce\" name=\"toggle-custom-fields-nonce\" value=\"{}\" />{referer_field}\t\t<input type=\"hidden\" name=\"action\" value=\"toggle-custom-fields\" />\n\t</form>\n{}{}{}\t\t\t</div>\n\n\t\t<div class=\"wrap hide-if-js block-editor-no-js\">\n\t\t<h1 class=\"wp-heading-inline\">{title}</h1>\n\t\t<div class=\"notice notice-error\"><p>The block editor requires JavaScript. Please enable JavaScript in your browser settings, or install the <a href=\"{}?action=install-plugin&#38;plugin=classic-editor&#38;_wpnonce={}\">Classic Editor plugin</a>.</p></div>\t</div>\n</div>\n\n",
        nonce(&format!("update-post_{id}")),
        site.user_id(),
        post.post_type,
        post.status,
        nonce("meta-box-order"),
        nonce("closedpostboxes"),
        nonce("samplepermalink"),
        BarSite::admin_url(site, "post.php"),
        nonce("toggle-custom-fields"),
        location("side"),
        location("normal"),
        location("advanced"),
        BarSite::admin_url(site, "update.php"),
        nonce("install-plugin_classic-editor"),
    )
}

#[cfg(test)]
mod tests;
