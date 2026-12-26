// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_editor()` of the post's content: its markup and the scripts that
//! start TinyMCE and Quicktags.

use hyscribe_kses::{esc_attr, esc_textarea, sanitize_html_class};
use hyscribe_model::hooks;

use super::Editor;
use crate::assets::Urls;
use crate::comments::{editor_css, editor_footer};
use crate::editor::form::rich_editing;
use crate::editor::page::default_editor;
use crate::list_table::fill;
use crate::page::user_setting;
use crate::text;

/// TinyMCE's settings for the content.
const MCE: &str = include_str!("mce.html");
const PLUGINS: &str = "charmap,colorpicker,hr,lists,media,paste,tabfocus,textcolor,fullscreen,wordpress,wpautoresize,wpeditimage,wpemoji,wpgallery,wplink,wpdialogs,wptextpattern,wpview";
/// Where TinyMCE's scripts go in the footer, after its settings.
const AFTER_SETTINGS: &str = "</script>\n\t\t";
/// What the settings name before the editors' own.
const NO_EDITORS: &str = "\t\t\t\t\t\tmceInit: {},\n\t\t\tqtInit: {";
const NO_PLUGINS: &str = "ref: {plugins:\"\",theme:\"modern\",language:\"\"}";
const MEDIA_BUTTON: &str = "<div id=\"wp-content-media-buttons\" class=\"wp-media-buttons\"><button type=\"button\" id=\"insert-media-button\" class=\"button insert-media add_media\" data-editor=\"content\" aria-haspopup=\"dialog\" aria-controls=\"wp-media-modal\"><span class=\"wp-media-buttons-icon\" aria-hidden=\"true\"></span> Add Media</button></div>\n";

/// How the content is edited.
pub(super) struct Content {
    /// Whether the user gets the visual editor.
    pub(super) rich: bool,
    /// Whether the user may add media.
    pub(super) media: bool,
    /// Whether the editor may grow and hide all else.
    pub(super) dfw: bool,
    /// Whether the user has it grow.
    pub(super) expands: bool,
    /// Whether the visual editor is the one shown first.
    visual: bool,
}

impl Content {
    /// The editor of the content; none for a type without one.
    pub(super) fn of(editor: &Editor) -> Option<Content> {
        let (site, browser) = (editor.site, editor.request.browser);
        if !editor.kind.supports("editor") {
            return None;
        }
        let cookie = site.settings_cookie();
        let setting = |name| user_setting(site, cookie.as_deref(), name);
        let rich = rich_editing(site, browser);
        let dfw = !browser.is_mobile()
            && hooks::apply_filters_truthy(
                "wp_editor_expand",
                true,
                &[&crate::page::text(&editor.kind.name)],
            );
        let kept = setting("editor_expand").is_none_or(|expand| expand == "on");
        Some(Content {
            rich,
            media: site.can("upload_files"),
            dfw,
            expands: dfw && kept,
            visual: rich && setting("editor").is_none_or(|shown| shown != "html"),
        })
    }

    /// `wp_editor( $post->post_content, 'content' )`.
    pub(super) fn markup(&self, editor: &Editor) -> String {
        let (mode, dfw) = (
            if self.visual { "tmce" } else { "html" },
            if self.dfw { " has-dfw" } else { "" },
        );
        let pressed = |shown: bool| if shown { " aria-pressed=\"true\"" } else { "" };
        let buttons = if self.rich {
            format!(
                "<button type=\"button\" id=\"content-tmce\"{} class=\"wp-switch-editor switch-tmce\" data-wp-editor-id=\"content\">Visual</button>\n<button type=\"button\" id=\"content-html\"{} class=\"wp-switch-editor switch-html\" data-wp-editor-id=\"content\">Code</button>\n",
                pressed(self.visual),
                pressed(!self.visual)
            )
        } else {
            String::new()
        };
        let tools = if self.media || self.rich {
            format!(
                "<div id=\"wp-content-editor-tools\" class=\"wp-editor-tools hide-if-no-js\">{}<div class=\"wp-editor-tabs\">{buttons}</div>\n</div>\n",
                if self.media { MEDIA_BUTTON } else { "" }
            )
        } else {
            String::new()
        };
        let content = &editor.post.content;
        let (content, complete) = if self.rich {
            (format_for_editor(content), " autocomplete=\"off\"")
        } else {
            (text(&esc_textarea(content)), "")
        };
        format!(
            "<div id=\"wp-content-wrap\" class=\"wp-core-ui wp-editor-wrap {mode}-active{dfw}\">{}{tools}<div id=\"wp-content-editor-container\" class=\"wp-editor-container\"><div id=\"ed_toolbar\" class=\"quicktags-toolbar hide-if-no-js\"></div><textarea class=\"wp-editor-area\" style=\"height: 300px\"{complete} cols=\"40\" name=\"content\" id=\"content\">{content}</textarea></div>\n</div>\n\n",
            editor_css(editor.site)
        )
    }

    /// The settings TinyMCE edits the content with.
    fn settings(&self, editor: &Editor) -> String {
        let (site, post) = (editor.site, editor.post);
        let site_url = Urls::site_url(site);
        let version = crate::page::VERSION.trim();
        let mut sheets = vec![
            format!("{site_url}/wp-includes/css/dashicons.min.css?ver={version}"),
            format!(
                "{site_url}/wp-includes/js/tinymce/skins/wordpress/wp-content.css?ver={version}"
            ),
        ];
        let theme = site.active_theme();
        let files = theme.editor_style_files();
        sheets.extend(files.iter().map(|file| theme.file_uri(&site_url, file)));
        let own = site.extension_editor_styles();
        sheets.extend(own.into_iter().map(|(_, address)| address));
        let template = site.meta(post, "_wp_page_template").unwrap_or_default();
        let template = if hyscribe_phpser::is_empty_string(&template) {
            "default".to_string()
        } else {
            text(&sanitize_html_class(
                text(&template).replace('.', "-").as_bytes(),
                b"",
            ))
        };
        let plugins = if self.media {
            PLUGINS.to_string()
        } else {
            format!("{PLUGINS},image")
        };
        fill(
            MCE,
            &[
                ("content_css", sheets.join(",")),
                ("plugins", plugins),
                ("dfw", if self.dfw { ",dfw" } else { "" }.into()),
                (
                    "help",
                    if editor.request.browser.is_mobile() {
                        ""
                    } else {
                        ",wp_help"
                    }
                    .into(),
                ),
                (
                    "body_class",
                    format!(
                        "content post-type-{} post-status-{} page-template-{template} locale-en-us",
                        esc_attr(post.post_type.as_bytes()),
                        esc_attr(post.status.as_bytes())
                    ),
                ),
                ("expand", self.expands.to_string()),
            ],
        )
    }
}

/// `format_for_editor()`: `htmlspecialchars()` but for quotes, entities too.
fn format_for_editor(content: &[u8]) -> String {
    let content = std::str::from_utf8(content).unwrap_or_default();
    content
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `_WP_Editors::editor_js()` and the link dialog of the `content`'s editor
/// and the comments' reply form; nothing for a type with neither.
pub(super) fn footer(editor: &Editor, content: Option<&Content>) -> String {
    let site = editor.site;
    let comments = editor.kind.supports("comments");
    if content.is_none() && !comments {
        return String::new();
    }
    let footer = editor_footer(site);
    let Some(content) = content else {
        return footer;
    };
    let (dfw, sep) = (
        if content.dfw { ",dfw" } else { "" },
        if comments { "," } else { "" },
    );
    let settings = if content.rich {
        content.settings(editor)
    } else {
        String::new()
    };
    let editors = format!(
        "\t\t\tdragDropUpload: true,\t\t\tmceInit: {{{settings}}},\n\t\t\tqtInit: {{'content':{{id:\"content\",buttons:\"strong,em,link,block,del,ins,img,ul,ol,li,code,more,close{dfw}\"}}{sep}"
    );
    let mut footer = footer.replacen(NO_EDITORS, &editors, 1);
    if !comments {
        // The reply form's Quicktags, there are none.
        let (before, form) = footer.split_once("'replycontent':{").unwrap_or_default();
        let (_, after) = form.split_once('}').unwrap_or_default();
        footer = format!("{before}{after}");
    }
    if !content.rich {
        return footer;
    }
    let plugins = if content.media {
        PLUGINS.to_string()
    } else {
        format!("{PLUGINS},image")
    };
    let named = format!("ref: {{plugins:\"{plugins}\",theme:\"modern\",language:\"en\"}}");
    let footer = footer.replacen(NO_PLUGINS, &named, 1);
    let loader = default_editor(true).replace("%site_url%", &Urls::site_url(site));
    let loader = loader
        .find("<script id=\"wp-tinymce-root-js\"")
        .and_then(|at| loader.get(at..))
        .unwrap_or_default();
    let loader = loader.strip_suffix("\t\t").unwrap_or(loader);
    footer.replacen(AFTER_SETTINGS, &format!("{AFTER_SETTINGS}{loader}"), 1)
}
