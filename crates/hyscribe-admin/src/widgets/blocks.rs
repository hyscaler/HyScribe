// SPDX-License-Identifier: AGPL-3.0-or-later

//! `widgets-form-blocks.php`: the Widgets screen as the block editor of the
//! active theme's sidebars, which reads and saves them over the REST API.

use hyscribe_model::hooks::{apply_filters, do_action};
use hyscribe_phpser::{Key, Value};

use super::{FORM_SCRIPTS, FORM_STYLES, HELP_CUSTOM_HTML, LATE_SCRIPTS, WidgetsSite, needs};
use crate::admin_bar::BarSite;
use crate::assets::Assets;
use crate::editor::form::block_scripts;
use crate::editor::page::{block_editor_data, editor_assets};
use crate::editor::settings::{Editor, Settings, block_categories_for, get_block_editor_settings};
use crate::list_table::NONCE;
use crate::media::{MEDIA_SCRIPTS, MEDIA_STYLES, enqueue_media};
use crate::menu::Screen;
use crate::page::{Extras, HelpTab, Page, Request, admin_page_with, json, text, wp_admin_notice};
use crate::posts::{Answer, PostsSite};

/// The widgets the legacy widget block does not offer, each of which has a
/// block of its own.
const HIDDEN: [&str; 16] = [
    "pages",
    "calendar",
    "archives",
    "media_audio",
    "media_image",
    "media_gallery",
    "media_video",
    "search",
    "text",
    "categories",
    "recent-posts",
    "recent-comments",
    "rss",
    "tag_cloud",
    "custom_html",
    "block",
];

/// `$preload_paths`: each method and path.
pub fn preload_paths() -> Vec<(&'static str, String)> {
    let paths = [
        ("OPTIONS", "/wp/v2/media"),
        ("GET", "/wp/v2/widget-types?context=edit&per_page=-1"),
        ("GET", "/wp/v2/sidebars?context=edit&per_page=-1"),
        (
            "GET",
            "/wp/v2/widgets?context=edit&per_page=-1&_embed=about",
        ),
    ];
    paths.map(|(method, path)| (method, path.into())).into()
}

/// `get_legacy_widget_block_editor_settings()`.
fn legacy_settings() -> Settings {
    let hidden = (0..).map(Key::Int).zip(HIDDEN.map(text));
    let hidden = Value::Array(hidden.collect());
    let hidden = apply_filters("widget_types_to_hide_from_legacy_widget_block", hidden, &[]);
    let mut custom = Settings::default();
    custom.set("widgetTypesToHideFromLegacyWidgetBlock", hidden);
    custom
}

/// The editor's settings.
fn settings(site: &dyn WidgetsSite) -> Value {
    let mut custom = legacy_settings();
    // `get_block_editor_settings()` sets the styles again, in this place.
    custom.set("styles", Value::Null);
    get_block_editor_settings(site, custom, Editor::Widgets)
}

/// Puts the block editor of the sidebars in the Customizer, as
/// `WP_Customize_Widgets::enqueue_scripts()` does after `admin_enqueue_scripts`.
pub(crate) fn customize_widgets(site: &dyn PostsSite, assets: &mut Assets) {
    let settings = get_block_editor_settings(site, legacy_settings(), Editor::CustomizeWidgets);
    let editor = format!(
        "wp.domReady( function() {{\n\t\t\t\t\t   wp.customizeWidgets.initialize( \"widgets-customizer\", {} );\n\t\t\t\t\t}} );",
        json(&settings)
    );
    assets.add_inline_script("wp-customize-widgets", "after", &editor);
    // `get_block_categories( $block_editor_context )`, asked again here.
    let given = block_categories_for(Editor::CustomizeWidgets);
    let [categories, definitions, bindings] = block_scripts(site, &given).into_owned();
    for script in [&definitions, &bindings, &categories] {
        assets.add_inline_script("wp-blocks", "after", script);
    }
    block_editor_data(site, assets);
    for script in [
        "wp-customize-widgets",
        "wp-block-styles",
        "wp-block-directory",
        "wp-format-library",
    ] {
        assets.enqueue_script(script);
    }
    for style in [
        "wp-customize-widgets",
        "wp-block-directory",
        "wp-format-library",
        "global-styles-css-custom-properties",
    ] {
        assets.enqueue_style(style);
    }
    do_action("enqueue_block_editor_assets", &[]);
    site.enqueue_block_types();
}

/// The editor's place, and its message where JavaScript is off.
fn content(site: &dyn WidgetsSite) -> String {
    let install = BarSite::admin_url(
        site,
        &format!("update.php?action=install-plugin&plugin=classic-widgets&_wpnonce={NONCE}"),
    );
    let message = format!(
        "The block widgets require JavaScript. Please enable JavaScript in your browser settings, or install the <a href=\"{}\">Classic Widgets plugin</a>.",
        crate::text(&hyscribe_kses::esc_url(install.as_bytes()))
    );
    let hook = "block_widgets_no_javascript_message";
    let message = apply_filters(hook, text(&message), &[&false]);
    let message = crate::text(&message.to_php_string());
    let nonce = site.nonce("install-plugin_classic-widgets");
    let notice = wp_admin_notice(&message, "", "notice-error hide-if-js", true, &nonce);
    format!(
        "\n<div id=\"widgets-editor\" class=\"blocks-widgets-container\">\n\t\t<div class=\"wrap hide-if-js widgets-editor-no-js\">\n\t\t<h1 class=\"wp-heading-inline\">Widgets</h1>\n\t\t{notice}\t</div>\n</div>\n\n"
    )
}

/// The block widgets editor, where [`super::blocks_screen`] says the user is
/// past the screen's refusals, with `preloads`, the memo `preloaded()` gives
/// of [`preload_paths`].
pub fn block_widgets(site: &dyn WidgetsSite, preloads: &Value, request: &Request) -> Answer {
    let editor = format!(
        "wp.domReady( function() {{\n\t\t\twp.editWidgets.initialize( \"widgets-editor\", {} );\n\t\t}} );",
        json(&settings(site))
    );
    let given = block_categories_for(Editor::Widgets);
    let [categories, definitions, bindings] = block_scripts(site, &given).into_owned();
    let more = |assets: &mut Assets| {
        editor_assets(site, assets, preloads);
        for script in [&definitions, &bindings, &categories] {
            assets.add_inline_script("wp-blocks", "after", script);
        }
        assets.add_inline_script("wp-edit-widgets", "after", &editor);
    };
    do_action("sidebar_admin_setup", &[]);
    let profile = BarSite::admin_url(site, "profile.php");
    let help = [HelpTab {
        id: "custom_html_widget",
        title: "Custom HTML Widget",
        content: &HELP_CUSTOM_HTML.replace("%profile%", &profile),
    }];
    let (media_templates, media_data) = enqueue_media(site, request.browser, None);
    let needs = needs(site, request.browser);
    let mut scripts = vec![
        "wp-edit-widgets",
        "admin-widgets",
        "wp-block-styles",
        "wp-format-library",
    ];
    scripts.extend(&MEDIA_SCRIPTS[..2]);
    scripts.extend(FORM_SCRIPTS);
    let mut late_styles = MEDIA_STYLES.to_vec();
    late_styles.extend(FORM_STYLES);
    let modules = ["@wordpress/latex-to-mathml/loader".to_string()];
    let extras = Extras {
        block_editor: true,
        modules: &modules,
        assets: Some(&more),
        ..Extras::default()
    };
    let page = Page {
        screen: Screen {
            pagenow: "widgets.php",
            typenow: "",
            taxonomy: "",
            parent_file: Some("themes.php"),
            submenu_file: None,
            plugin_page: None,
        },
        id: "widgets",
        title: "Widgets",
        help: &help,
        sidebar: "",
        screen_options: "",
        styles: &[
            "wp-edit-widgets",
            "wp-format-library",
            "global-styles-css-custom-properties",
        ],
        scripts: &scripts,
        late_scripts: &LATE_SCRIPTS,
        script_data: &media_data,
        script_after: &needs.after,
        late_styles: &late_styles,
        admin_head: "",
        admin_footer: &media_templates,
        footer_scripts: &needs.footer,
        content: &content(site),
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    Answer::from_page(admin_page_with(site, &page, request.browser, &extras))
}

#[cfg(test)]
mod tests;
