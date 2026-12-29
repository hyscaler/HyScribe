// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's page, `customize.php` (ADR 0037): its head, the frame
//! the panes are drawn into, the static JavaScript templates and the
//! footer's scripts. What depends on the site's registrations (the panels,
//! sections and controls, and the scripts they enqueue) comes in as
//! [`Frame`].

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::hooks::do_action;
use hyscribe_phpser::{Key, Value};
use hyscribe_render::head::{admin_script_modules, emoji_detection_script};

use crate::admin_bar::Browser;
use crate::assets::{Assets, Urls, site_icon_tags};
use crate::editor::assets::editor_dependencies;
use crate::list_table::fill;
use crate::media::{MEDIA_SCRIPTS, MEDIA_STYLES, enqueue_media_titled};
use crate::menu::Look;
use crate::nav_menus::customize::Templates as MenuTemplates;
use crate::page::{EMOJI_STYLES, back, block_assets, editors_data, look, scheme, text};
use crate::posts::PostsSite;
use crate::widgets::blocks::customize_widgets;
use crate::widgets::{FORM_SCRIPTS, FORM_STYLES, LATE_SCRIPTS, needs};

/// Where the Text widget's pointer finds the Custom HTML widget, on the
/// Widgets screen and in the Customizer.
const ON_SCREEN: &str = "by scanning the list of available widgets on this screen.";
const IN_PANEL: &str = "by pressing the &#8220;<a class=\"add-widget\" href=\"#\">Add a Widget</a>&#8221; button and searching for &#8220;HTML&#8221;.";

/// The static templates of the panels, sections and controls, and of the
/// theme details, as PHP prints them (`reference/customize/templates.py`).
const TEMPLATES: &str = include_str!("customize/templates.html");

/// Where the menus' templates begin in [`TEMPLATES`].
const MENU_TEMPLATES: &str = "\t\t<script type=\"text/html\" id=\"tmpl-available-menu-item\">";

/// How many controls `render_control_templates()` makes up to the date
/// control, whose template prints its number.
const TEMPLATE_CONTROLS: i64 = 11;

/// The header image control's two templates, from the page of a theme with
/// a custom header.
const HEADER_TEMPLATES: &str = include_str!("customize/header-templates.html");

/// What has JavaScript templates of its type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Templated {
    /// A panel: its content's and its own.
    Panel,
    /// A section.
    Section,
    /// A control.
    Control,
}

/// Core's types of controls whose templates a class that extends theirs
/// inherits as they stand.
const EXTENDED: [&str; 5] = ["color", "media", "upload", "image", "cropped_image"];

/// The ids of the elements that hold the templates of the type `name`.
fn template_ids(kind: Templated, name: &str) -> Vec<String> {
    match kind {
        Templated::Panel => vec![
            format!("tmpl-customize-panel-{name}-content"),
            format!("tmpl-customize-panel-{name}"),
        ],
        Templated::Section => vec![format!("tmpl-customize-section-{name}")],
        Templated::Control => vec![format!("tmpl-customize-control-{name}-content")],
    }
}

/// The `<script>` elements of the type `name`, `inner` what stands in each.
fn elements(kind: Templated, name: &str, inner: &[String]) -> String {
    let ids = template_ids(kind, name);
    let scripts = ids.iter().zip(inner).map(|(id, inner)| {
        format!("\t\t<script type=\"text/html\" id=\"{id}\">{inner}</script>\n")
    });
    let scripts: String = scripts.collect();
    format!("{scripts}\t\t")
}

/// What stands in the elements of core's type `name`, none where it is not
/// one a theme's type may be like.
pub fn core_template(kind: Templated, name: &str) -> Option<Vec<String>> {
    let known = match kind {
        Templated::Control => EXTENDED.contains(&name),
        Templated::Panel | Templated::Section => name == "default",
    };
    let inside = |id: &String| {
        let after = TEMPLATES.split_once(&format!("id=\"{id}\">"));
        let inner = after.and_then(|(_, after)| after.split_once("</script>"));
        inner.map(|(inner, _)| inner.to_string())
    };
    let ids = template_ids(kind, name);
    known.then(|| ids.iter().filter_map(inside).collect())
}

/// `print_template()` of a type with templates of its own.
pub fn own_template(kind: Templated, name: &str, templates: &[String]) -> String {
    let inner = templates.iter();
    let inner: Vec<String> = inner.map(|own| format!("\n\t\t\t{own}\t\t")).collect();
    elements(kind, name, &inner)
}

/// `print_template()` of a type that has the templates of core's type `core`.
pub fn template_like(kind: Templated, name: &str, core: &str) -> String {
    elements(kind, name, &core_template(kind, core).unwrap_or_default())
}

/// The texts of `nav-menu`, which the panel's script extends.
const MENU_L10N: &str = include_str!("customize/nav-menu-l10n.json");

/// What a control or panel adds to the page's styles and scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Enqueue {
    /// `wp_enqueue_script( $handle )`.
    Script(&'static str),
    /// `wp_enqueue_media()`.
    Media,
    /// `wp_enqueue_code_editor()` for Additional CSS.
    CodeEditor,
    /// `wp_localize_script( $handle, $name, $data )`, `data` as JSON.
    Localize(&'static str, &'static str, String),
}

/// The code editor's settings for CSS, `wp_enqueue_code_editor()`'s answer
/// for `text/css` as the Additional CSS control prints them.
const CSS_EDITOR: &str = include_str!("customize/css-editor.json");

/// [`CSS_EDITOR`] for the site at `site_url`, as JSON.
pub fn css_editor_settings(site_url: &str) -> String {
    CSS_EDITOR.replace("%site_url%", site_url)
}

/// What the page shows of the site's registrations and the request.
pub struct Frame<'a> {
    /// `$wp_customize->get_return_url()`.
    pub return_url: &'a str,
    /// `get_bloginfo( 'name', 'display' )`, as markup.
    pub blogname: &'a str,
    /// `get_option( 'blogname' )`, which the site icon's preview prints.
    pub site_title: &'a str,
    /// `wp_is_block_theme()`.
    pub block_theme: bool,
    /// `wp_use_widgets_block_editor()`.
    pub embed_responsive: bool,
    /// `$wp_customize->is_ios()`.
    pub ios: bool,
    /// `$wp_customize->is_theme_active()`.
    pub theme_active: bool,
    /// `$wp_customize->get_document_title_template()`, unescaped.
    pub title_template: &'a str,
    /// The controls' enqueues, in the order their `enqueue()` runs.
    pub enqueues: &'a [Enqueue],
    /// The Widgets panel: its scripts' data, as JSON, and the markup of the
    /// widgets to add.
    pub widgets: Option<(&'a str, &'a str)>,
    /// The Menus panel: its script's data, as JSON, and what its templates
    /// are filled with.
    pub menus: (&'a str, &'a MenuTemplates),
    /// The templates of a theme's own types of panels, sections and controls.
    pub own_templates: [String; 3],
    /// The number of the last control made.
    pub controls: i64,
    /// Whether a control printed the header image templates.
    pub header_templates: bool,
    /// The page's canonical address and its origin.
    pub address: (&'a str, &'a str),
    /// `customize_pane_settings()`'s script, whole.
    pub pane: &'a str,
}

/// What `WP_Customize_Widgets::enqueue_scripts()` enqueues for the block
/// editor of the sidebars, `admin_enqueue_scripts` of the Widgets screen among it.
fn block_editor(
    site: &dyn PostsSite,
    browser: &Browser,
    (canonical, origin): (&str, &str),
    assets: &mut Assets,
) {
    let look = look(site);
    let theme_json = !matches!(look, Look::Classic(false));
    editor_dependencies(assets, site.active_theme(), theme_json);
    assets.enqueue_style("wp-block-library");
    block_assets(assets, site);
    assets.enqueue_style("wp-commands");
    do_action("admin_enqueue_scripts", &[&"widgets.php".to_string()]);
    assets.enqueue_style("wp-emoji-styles");
    let emoji = Value::Array(vec![(Key::Int(0), text(EMOJI_STYLES))]);
    assets.set_style_data("wp-emoji-styles", "after", emoji);
    assets.enqueue_script("wp-commands");
    assets.enqueue_script("wp-core-commands");
    let back = back(canonical, origin);
    editors_data(assets, site, (look, &back), (origin, browser));
    customize_widgets(site, assets);
}

/// The page, from the doctype to `</html>`.
pub fn page(site: &dyn PostsSite, browser: &Browser, frame: &Frame) -> String {
    let urls: &dyn Urls = site;
    let mut assets = Assets::new();
    let color = site.admin_color().unwrap_or_default();
    let scheme = scheme(&color);
    if scheme.stylesheet {
        let url = urls.admin_url(&format!("css/colors/{}/colors.min.css", scheme.name));
        assets.set_color_scheme(Some(url));
    }
    let secure = if urls.site_url().starts_with("https://") {
        "1"
    } else {
        ""
    };
    let settings = crate::page::object(vec![
        ("url", text(&crate::assets::cookie_path(&urls.site_url()))),
        ("uid", text(&site.user_id().to_string())),
        ("time", text("%time%")),
        ("secure", text(secure)),
    ]);
    assets.set_script_data(
        "utils",
        "data",
        text(&format!(
            "var userSettings = {};",
            crate::page::json(&settings)
        )),
    );
    assets.enqueue_script("heartbeat");
    assets.enqueue_script("customize-controls");
    assets.enqueue_style("customize-controls");
    let heartbeat = format!(
        "var heartbeatSettings = {{\"nonce\":\"{}\",\"screenId\":\"customize\"}};",
        site.nonce("heartbeat-nonce")
    );
    assets.set_script_data("heartbeat", "data", text(&heartbeat));
    let mut media = String::new();
    let block_widgets = frame.widgets.is_some() && frame.embed_responsive;
    // A plugin's callbacks were added before the manager's own.
    do_action("customize_controls_enqueue_scripts", &[]);
    if block_widgets {
        assets.enqueue_style("customize-widgets");
        assets.enqueue_script("customize-widgets");
        block_editor(site, browser, frame.address, &mut assets);
    } else if frame.widgets.is_some() {
        // `WP_Customize_Widgets::enqueue_scripts()` fires it for the panel.
        do_action("admin_enqueue_scripts", &[&"widgets.php".to_string()]);
    }
    site.extension_assets(&mut assets, true);
    site.extension_assets(&mut assets, false);
    let mut enqueues = frame.enqueues.to_vec();
    if let Some((data, _)) = frame.widgets {
        assets.enqueue_style("customize-widgets");
        assets.enqueue_script("customize-widgets");
        let data = format!("var _wpCustomizeWidgetsSettings = {data};");
        assets.set_script_data("customize-widgets", "data", text(&data));
        enqueues.push(Enqueue::Media);
        enqueues.extend(FORM_SCRIPTS.map(Enqueue::Script));
    }
    assets.enqueue_style("customize-nav-menus");
    assets.enqueue_script("customize-nav-menus");
    let (data, menus) = frame.menus;
    let data = format!("var _wpCustomizeNavMenusSettings = {data};");
    assets.set_script_data("customize-nav-menus", "data", text(&data));
    assets.localize_script("nav-menu", "menus", MENU_L10N);
    for step in &enqueues {
        match step {
            Enqueue::Script(handle) => assets.enqueue_script(handle),
            Enqueue::Localize(handle, name, json) => {
                assets.localize_script(handle, name, json);
            }
            Enqueue::CodeEditor => {
                assets.enqueue_script("code-editor");
                assets.enqueue_style("code-editor");
                let settings = css_editor_settings(&urls.site_url());
                let after = format!("jQuery.extend( wp.codeEditor.defaultSettings, {settings} );");
                assets.add_inline_script("code-editor", "after", &after);
            }
            Enqueue::Media => {
                let (templates, data) = enqueue_media_titled(site, browser, None, frame.site_title);
                for (handle, script) in &data {
                    assets.set_script_data(handle, "data", text(script));
                }
                for script in MEDIA_SCRIPTS {
                    assets.enqueue_script(script);
                }
                for style in MEDIA_STYLES {
                    assets.enqueue_style(style);
                }
                media = templates;
            }
        }
    }
    let forms = frame.widgets.map(|_| needs(site, browser));
    for (handle, script) in forms.iter().flat_map(|forms| &forms.after) {
        assets.add_inline_script(handle, "after", script);
    }
    let mut out = String::new();
    let title = frame.title_template.replace("%s", "Loading&hellip;");
    out.push_str(&format!(
        "<!DOCTYPE html>\n<html class=\"\"\n\tlang=\"en-US\">\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html; charset=UTF-8\" />\n\t<title>{}</title>\n\n<script>\nvar ajaxurl = {},\n\tpagenow = 'customize';\n</script>\n\n",
        esc_html(title.as_bytes()),
        crate::page::json(&text(crate::assets::cookie_path(&urls.admin_url("admin-ajax.php")).trim_end_matches('/'))),
    ));
    let mut bytes = out.into_bytes();
    bytes.extend(assets.print_admin_styles(urls));
    let icons = site_icon_tags(&|size| site.site_icon(size));
    if icons.is_empty() {
        bytes.extend(b"<link rel=\"icon\" href=\"/favicon.ico\" sizes=\"32x32\" />\n");
    } else {
        bytes.extend(icons.into_bytes());
    }
    bytes.extend(assets.print_head_scripts(urls));
    bytes.extend(
        b"<meta name=\"viewport\" content=\"width=device-width,initial-scale=1.0\"></head>\n",
    );
    let mut class = String::from("wp-core-ui wp-customizer js");
    if browser.is_mobile() {
        class.push_str(" mobile");
    }
    if frame.ios {
        class.push_str(" ios");
    }
    class.push_str(&format!(" locale-en-us admin-color-{}", scheme.name));
    if frame.embed_responsive {
        class.push_str(" wp-embed-responsive");
    }
    let mut out = format!(
        "<body class=\"{}\">\n<div class=\"wp-full-overlay expanded\">\n\t<form id=\"customize-controls\" class=\"wrap wp-full-overlay-sidebar\">\n\t\t<div id=\"customize-header-actions\" class=\"wp-full-overlay-header\">\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t",
        esc_attr(class.as_bytes())
    );
    let save = if frame.theme_active {
        "Publish"
    } else {
        "Activate &amp; Publish"
    };
    out.push_str(&format!(
        "<div id=\"customize-save-button-wrapper\" class=\"customize-save-button-wrapper\" >\n\t\t\t\t\t<input type=\"submit\" name=\"save\" id=\"save\" class=\"button button-primary button-compact save\" value=\"{save}\"  />\t\t\t\t\t<button id=\"publish-settings\" class=\"publish-settings button-primary button-compact button dashicons dashicons-admin-generic\" aria-label=\"Publish Settings\" aria-expanded=\"false\" disabled></button>\n\t\t\t\t</div>\n\t\t\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t<button type=\"button\" class=\"customize-controls-preview-toggle\">\n\t\t\t\t<span class=\"controls\">Customize</span>\n\t\t\t\t<span class=\"preview\">Preview</span>\n\t\t\t</button>\n\t\t\t<a class=\"customize-controls-close\" href=\"{}\">\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t\tClose the Customizer and go back to the previous page\t\t\t\t</span>\n\t\t\t</a>\n\t\t</div>\n\n",
        String::from_utf8_lossy(&esc_url(frame.return_url.as_bytes()))
    ));
    out.push_str(&format!(
        "\t\t<div id=\"customize-sidebar-outer-content\">\n\t\t\t<div id=\"customize-outer-theme-controls\">\n\t\t\t\t<ul class=\"customize-outer-pane-parent\"></ul>\n\t\t\t</div>\n\t\t</div>\n\n\t\t<div id=\"widgets-right\" class=\"wp-clearfix\"><!-- For Widget Customizer, many widgets try to look for instances under div#widgets-right, so we have to add that ID to a container div in the Customizer for compat -->\n\t\t\t<div id=\"customize-notifications-area\" class=\"customize-control-notifications-container\">\n\t\t\t\t<ul></ul>\n\t\t\t</div>\n\t\t\t<div class=\"wp-full-overlay-sidebar-content\" tabindex=\"-1\">\n\t\t\t\t<div id=\"customize-info\" class=\"accordion-section customize-info\" data-block-theme=\"{}\">\n\t\t\t\t\t<div class=\"accordion-section-title\">\n\t\t\t\t\t\t<h2 class=\"preview-notice\">\n\t\t\t\t\t\tYou are customizing <strong class=\"panel-title site-title\">{}</strong>\t\t\t\t\t\t</h2>\n\t\t\t\t\t\t<button type=\"button\" class=\"customize-help-toggle dashicons dashicons-editor-help\" aria-expanded=\"false\"><span class=\"screen-reader-text\">\n\t\t\t\t\t\t\tHelp\t\t\t\t\t\t</span></button>\n\t\t\t\t\t</div>\n\t\t\t\t\t<div class=\"customize-panel-description\">\n\t\t\t\t\t\t<p>\n\t\t\t\t\t\t\tThe Customizer allows you to preview changes to your site before publishing them. You can navigate to different pages on your site within the preview. Edit shortcuts are shown for some editable elements. The Customizer is intended for use with non-block themes.\t\t\t\t\t\t</p>\n\t\t\t\t\t\t<p>\n\t\t\t\t\t\t\t<a href=\"https://wordpress.org/documentation/article/customizer/\">Documentation on Customizer</a>\t\t\t\t\t\t</p>\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\n\t\t\t\t<div id=\"customize-theme-controls\">\n\t\t\t\t\t<ul class=\"customize-pane-parent\"></ul>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t</div>\n\n\t\t<div id=\"customize-footer-actions\" class=\"wp-full-overlay-footer\">\n\t\t\t<button type=\"button\" class=\"collapse-sidebar button\" aria-expanded=\"true\" aria-label=\"Hide Controls\">\n\t\t\t\t<span class=\"collapse-sidebar-arrow\" aria-hidden=\"true\"></span>\n\t\t\t\t<span class=\"collapse-sidebar-label\">Hide Controls</span>\n\t\t\t</button>\n\t\t\t\t\t\t\t\t\t<div class=\"devices-wrapper\" role=\"group\" aria-label=\"Responsive Views\">\n\t\t\t\t<div class=\"devices\">\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<button type=\"button\" class=\"preview-desktop active\" aria-pressed=\"true\" data-device=\"desktop\">\n\t\t\t\t\t\t\t<span class=\"devices__preview-label\">Desktop</span>\n\t\t\t\t\t\t</button>\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<button type=\"button\" class=\"preview-tablet\" aria-pressed=\"false\" data-device=\"tablet\">\n\t\t\t\t\t\t\t<span class=\"devices__preview-label\">Tablet</span>\n\t\t\t\t\t\t</button>\n\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<button type=\"button\" class=\"preview-mobile\" aria-pressed=\"false\" data-device=\"mobile\">\n\t\t\t\t\t\t\t<span class=\"devices__preview-label\">Mobile</span>\n\t\t\t\t\t\t</button>\n\t\t\t\t\t\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t\t\t</div>\n\t</form>\n\t<div id=\"customize-preview\" class=\"wp-full-overlay-main\"></div>\n",
        u8::from(frame.block_theme),
        frame.blogname
    ));
    bytes.extend(out.into_bytes());
    let [own_panels, own_sections, own_controls] = frame.own_templates.clone();
    let templates = fill(
        TEMPLATES,
        &[
            ("title", crate::page::esc_js(frame.site_title)),
            ("menu_columns", menus.columns.clone()),
            ("menu_nonce", menus.nonce.clone()),
            ("menu_locations", menus.locations.clone()),
            ("menu_items", menus.items.clone()),
            ("own_panels", own_panels),
            ("own_sections", own_sections),
            ("own_controls", own_controls),
            (
                "last_control",
                (frame.controls + TEMPLATE_CONTROLS).to_string(),
            ),
        ],
    );
    // The widgets' callback prints the footer scripts before the menus'.
    let menus_at = templates.find(MENU_TEMPLATES).unwrap_or_default();
    let (controls, menu_templates) = templates.split_at(menus_at);
    bytes.extend(controls.as_bytes());
    if frame.widgets.is_none() {
        bytes.extend(menu_templates.as_bytes());
        bytes.extend(b"\t");
    }
    if block_widgets {
        let modules = ["@wordpress/latex-to-mathml/loader".to_string()];
        let imports = assets.module_dependencies();
        let (own, queued) = site.extension_modules();
        let queue = [&modules[..], &queued].concat();
        bytes.extend(admin_script_modules(&urls.site_url(), &imports, &queue, &own).0);
    }
    if frame.widgets.is_some() {
        for script in LATE_SCRIPTS {
            assets.enqueue_script(script);
        }
        for style in FORM_STYLES {
            assets.enqueue_style(style);
        }
        bytes.extend(assets.print_admin_styles(urls));
    }
    bytes.extend(assets.print_footer_scripts(urls));
    if block_widgets {
        bytes.extend(emoji_detection_script(&urls.site_url()));
    }
    if let (Some(forms), Some((_, widget_templates))) = (&forms, frame.widgets) {
        bytes.extend(forms.footer.replace(ON_SCREEN, IN_PANEL).as_bytes());
        bytes.extend(widget_templates.as_bytes());
        bytes.extend(b"\t\t");
        bytes.extend(menu_templates.as_bytes());
        bytes.extend(b"\t");
    }
    bytes.extend(media.into_bytes());
    if frame.header_templates {
        bytes.extend(HEADER_TEMPLATES.as_bytes());
    }
    bytes.extend(frame.pane.as_bytes());
    bytes.extend(b"</div>\n</body>\n</html>\n");
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests;
