// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_editor()` of the post's content, and the settings TinyMCE edits it
//! with.

use hyscribe_kses::{esc_textarea, sanitize_html_class};
use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, array_merge, is_empty_string, json_encode, wp_array_set};

use super::Editor;
use crate::assets::Urls;
use crate::editor::form::rich_editing;
use crate::editor::page::default_editor;
use crate::page::user_setting;
use crate::posts::post_format;
use crate::text;
use crate::wp_editor::{
    self, Footer, Given, Visual, WpEditor, editor_css, entry, filtered, settings, string,
};

/// TinyMCE's `formats`.
const FORMATS: &str = "{alignleft: [{selector: \"p,h1,h2,h3,h4,h5,h6,td,th,div,ul,ol,li\", styles: {textAlign:\"left\"}},{selector: \"img,table,dl.wp-caption\", classes: \"alignleft\"}],aligncenter: [{selector: \"p,h1,h2,h3,h4,h5,h6,td,th,div,ul,ol,li\", styles: {textAlign:\"center\"}},{selector: \"img,table,dl.wp-caption\", classes: \"aligncenter\"}],alignright: [{selector: \"p,h1,h2,h3,h4,h5,h6,td,th,div,ul,ol,li\", styles: {textAlign:\"right\"}},{selector: \"img,table,dl.wp-caption\", classes: \"alignright\"}],strikethrough: {inline: \"del\"}}";
/// TinyMCE's `wp_shortcut_labels`.
const LABELS: &str = "{\"Heading 1\":\"access1\",\"Heading 2\":\"access2\",\"Heading 3\":\"access3\",\"Heading 4\":\"access4\",\"Heading 5\":\"access5\",\"Heading 6\":\"access6\",\"Paragraph\":\"access7\",\"Blockquote\":\"accessQ\",\"Underline\":\"metaU\",\"Strikethrough\":\"accessD\",\"Bold\":\"metaB\",\"Italic\":\"metaI\",\"Code\":\"accessX\",\"Align center\":\"accessC\",\"Align right\":\"accessR\",\"Align left\":\"accessL\",\"Justify\":\"accessJ\",\"Cut\":\"metaX\",\"Copy\":\"metaC\",\"Paste\":\"metaV\",\"Select all\":\"metaA\",\"Undo\":\"metaZ\",\"Redo\":\"metaY\",\"Bullet list\":\"accessU\",\"Numbered list\":\"accessO\",\"Insert\\/edit image\":\"accessM\",\"Insert\\/edit link\":\"metaK\",\"Remove link\":\"accessS\",\"Toolbar Toggle\":\"accessZ\",\"Insert Read More tag\":\"accessT\",\"Insert Page Break tag\":\"accessP\",\"Distraction-free writing mode\":\"accessW\",\"Add Media\":\"accessM\",\"Keyboard Shortcuts\":\"accessH\"}";
/// TinyMCE's version, as its files are asked for.
const VERSION: &str = "49110-20250317";
const PLUGINS: [&str; 18] = [
    "charmap",
    "colorpicker",
    "hr",
    "lists",
    "media",
    "paste",
    "tabfocus",
    "textcolor",
    "fullscreen",
    "wordpress",
    "wpautoresize",
    "wpeditimage",
    "wpemoji",
    "wpgallery",
    "wplink",
    "wpdialogs",
    "wptextpattern",
    "wpview",
];
/// The plugins of the `teeny` editor.
const TEENY_PLUGINS: [&str; 7] = [
    "colorpicker",
    "lists",
    "fullscreen",
    "image",
    "wordpress",
    "wpeditimage",
    "wplink",
];
const BUTTONS: [&str; 12] = [
    "formatselect",
    "bold",
    "italic",
    "bullist",
    "numlist",
    "blockquote",
    "alignleft",
    "aligncenter",
    "alignright",
    "link",
    "wp_more",
    "spellchecker",
];
const BUTTONS_2: [&str; 10] = [
    "strikethrough",
    "hr",
    "forecolor",
    "pastetext",
    "removeformat",
    "charmap",
    "outdent",
    "indent",
    "undo",
    "redo",
];
/// The buttons of the `teeny` editor.
const TEENY_BUTTONS: [&str; 14] = [
    "bold",
    "italic",
    "underline",
    "blockquote",
    "strikethrough",
    "bullist",
    "numlist",
    "alignleft",
    "aligncenter",
    "alignright",
    "undo",
    "redo",
    "link",
    "fullscreen",
];

/// How the content is edited.
pub(super) struct Content {
    editor: WpEditor,
    /// Whether the editor may grow and hide all else.
    pub(super) dfw: bool,
    /// Whether the user has it grow.
    pub(super) expands: bool,
}

/// `names` as a list.
fn list<'a>(names: impl IntoIterator<Item = &'a str>) -> Value {
    let names = names.into_iter().zip(0..);
    Value::Array(
        names
            .map(|(name, at)| (Key::Int(at), string(name)))
            .collect(),
    )
}

/// The texts of a list a filter answered.
fn names(list: &Value) -> Vec<String> {
    let list = list.as_array().unwrap_or_default().iter();
    list.map(|(_, name)| text(&name.to_php_string())).collect()
}

/// The path of `url` if it is on the site at `site_url`, in either scheme.
fn own_path<'a>(site_url: &str, url: &'a str) -> Option<&'a str> {
    let bare = |url: &'a str| url.split_once("://").map(|(_, rest)| rest);
    let home = site_url.split_once("://").map(|(_, rest)| rest)?;
    let schemed = url.starts_with("http://") || url.starts_with("https://");
    let path = bare(url).filter(|_| schemed)?.strip_prefix(home)?;
    let named = |b: u8| b.is_ascii_alphanumeric() || b"/._-?=&%,".contains(&b);
    let plain = path.bytes().all(named) && !path.contains("..");
    path.starts_with('/').then_some(path).filter(|_| plain)
}

/// The plugins of `given`, as `mce_external_plugins` answers them, whose
/// script an extension of the site at `site_url` serves.
fn external_plugins(site_url: &str, given: &Value, own: &[String]) -> Vec<(Key, Value)> {
    let given = given.as_array().unwrap_or_default().iter();
    given
        .filter(|(name, _)| !own.contains(&text(&name.to_php_string())))
        .filter_map(|(name, url)| {
            let url = text(&url.to_php_string());
            let path = own_path(site_url, &url)?;
            let file = path.split_once('?').map_or(path, |(file, _)| file);
            let served = ["/wp-content/plugins/", "/wp-content/themes/"]
                .iter()
                .any(|at| file.strip_prefix(at).is_some_and(|file| file.contains('/')));
            let script = served && file.ends_with(".js") && !path.contains('%');
            script.then(|| (name.clone(), string(format!("{site_url}{path}"))))
        })
        .collect()
}

/// The stylesheets `named` of the site at `site_url`, and those of `core`.
fn stylesheets(site_url: &str, core: &str, named: &str) -> String {
    let known = |url: &&str| core.split(',').any(|own| own == *url);
    let kept = named
        .split(',')
        .map(str::trim)
        .filter(|url| known(url) || own_path(site_url, url).is_some());
    kept.collect::<Vec<_>>().join(",")
}

/// TinyMCE's settings of every editor of a page.
fn defaults() -> Vec<(Key, Value)> {
    let flag = Value::Bool;
    vec![
        entry("theme", string("modern")),
        entry("skin", string("lightgray")),
        entry("language", string("en")),
        entry("formats", string(FORMATS)),
        entry("relative_urls", flag(false)),
        entry("remove_script_host", flag(false)),
        entry("convert_urls", flag(false)),
        entry("browser_spellcheck", flag(true)),
        entry("fix_list_elements", flag(true)),
        entry("entities", string("38,amp,60,lt,62,gt")),
        entry("entity_encoding", string("raw")),
        entry("keep_styles", flag(false)),
        entry("cache_suffix", string(format!("wp-mce-{VERSION}"))),
        entry("resize", string("vertical")),
        entry("menubar", flag(false)),
        entry("branding", flag(false)),
        entry(
            "preview_styles",
            string("font-family font-size font-weight font-style text-decoration text-transform"),
        ),
        entry("end_container_on_empty_block", flag(true)),
        entry("wpeditimage_html5_captions", flag(true)),
        entry("wp_lang_attr", string("en-US")),
        entry("wp_shortcut_labels", string(LABELS)),
    ]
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
        let dfw = !browser.is_mobile()
            && hooks::apply_filters_truthy(
                "wp_editor_expand",
                true,
                &[&crate::page::text(&editor.kind.name)],
            );
        let expands = dfw && setting("editor_expand").is_none_or(|expand| expand == "on");
        let flag = Value::Bool;
        let tinymce = vec![
            entry("resize", flag(false)),
            entry("wp_autoresize_on", flag(expands)),
            entry("add_unload_trigger", flag(false)),
        ];
        let size = setting("ed_size").map_or(0, |size| string(size).to_int());
        let content = WpEditor::new(Given {
            id: "content",
            set: vec![
                entry("_content_editor_dfw", flag(dfw)),
                entry("drag_drop_upload", flag(true)),
                entry("editor_height", Value::Int(300)),
                entry("tinymce", Value::Array(tinymce)),
            ],
            rich: rich_editing(site, browser),
            media: site.can("upload_files"),
            post: true,
            size,
            blocks: text(&editor.post.content).contains("<!-- wp:"),
        });
        Some(Content {
            editor: content,
            dfw,
            expands,
        })
    }

    /// Whether the user gets the visual editor.
    pub(super) fn rich(&self) -> bool {
        self.editor.rich
    }

    /// Whether the editor has the media buttons.
    pub(super) fn media(&self) -> bool {
        self.editor.media
    }

    /// `wp_editor( $post->post_content, 'content' )`.
    pub(super) fn markup(&self, editor: &Editor) -> String {
        let site = editor.site;
        let content = &editor.post.content;
        // `sanitize_post_field()` for the form: `format_to_edit()`.
        let rich = rich_editing(site, editor.request.browser);
        let content = if rich {
            content.clone()
        } else {
            esc_textarea(content)
        };
        let shown = || {
            let kept = user_setting(site, site.settings_cookie().as_deref(), "editor");
            let named = ["tinymce", "html", "test"];
            let shown = kept.filter(|kept| named.contains(&kept.as_str()));
            let shown = string(shown.unwrap_or_else(|| "tinymce".into()));
            hooks::apply_filters("wp_default_editor", shown, &[]).to_php_string()
        };
        self.editor
            .markup((&editor_css(site), true), content, shown)
    }

    /// The classes TinyMCE gives the content's body.
    fn body_class(&self, editor: &Editor) -> String {
        let (site, post) = (editor.site, editor.post);
        let class = |name: &str| text(&sanitize_html_class(name.as_bytes(), b""));
        let template = site.meta(post, "_wp_page_template").unwrap_or_default();
        let template = if is_empty_string(&template) {
            "default".to_string()
        } else {
            class(&text(&template).replace('.', "-"))
        };
        let format = if editor.kind.supports("post-formats") {
            let format = post_format(site, post);
            let format = format.as_deref().unwrap_or("standard");
            format!(" post-format-{}", class(format))
        } else {
            String::new()
        };
        let own = self.tinymce("body_class");
        let own = own.map_or(String::new(), |own| {
            format!(" {}", text(&own.to_php_string()))
        });
        format!(
            "content post-type-{} post-status-{}{format} page-template-{template} locale-en-us{own}",
            class(&post.post_type),
            class(&post.status)
        )
    }

    /// The setting `name` of `$set['tinymce']`, if it is not empty.
    fn tinymce(&self, name: &str) -> Option<&Value> {
        let set = self.editor.setting("tinymce");
        set.and_then(|set| set.get_str(name).filter(|value| !value.is_empty()))
    }

    /// The rows of buttons.
    fn toolbars(&self, mobile: bool) -> [Value; 4] {
        if self.editor.setting("teeny").is_some() {
            let buttons = filtered("teeny_mce_buttons", list(TEENY_BUTTONS), "content");
            let none = || Value::Array(Vec::new());
            return [buttons, none(), none(), none()];
        }
        let wide: &[&str] = match self.editor.setting("_content_editor_dfw") {
            _ if mobile => &["wp_adv"],
            Some(_) => &["wp_adv", "dfw"],
            None => &["fullscreen", "wp_adv"],
        };
        let help: &[&str] = if mobile { &[] } else { &["wp_help"] };
        let first = list(BUTTONS.iter().chain(wide).copied());
        let second = list(BUTTONS_2.iter().chain(help).copied());
        [
            filtered("mce_buttons", first, "content"),
            filtered("mce_buttons_2", second, "content"),
            filtered("mce_buttons_3", list([]), "content"),
            filtered("mce_buttons_4", list([]), "content"),
        ]
    }

    /// The plugins of TinyMCE's own, and the extensions'.
    fn plugins(&self, site_url: &str) -> (Vec<String>, Vec<(Key, Value)>) {
        if self.editor.setting("teeny").is_some() {
            let plugins = filtered("teeny_mce_plugins", list(TEENY_PLUGINS), "content");
            return (names(&plugins), Vec::new());
        }
        let external = filtered("mce_external_plugins", list([]), "content");
        let image = (!self.editor.media).then_some("image");
        let own = filtered(
            "tiny_mce_plugins",
            list(PLUGINS.into_iter().chain(image)),
            "content",
        );
        let mut plugins: Vec<String> = Vec::new();
        for name in names(&own) {
            if name != "spellchecker" && !plugins.contains(&name) {
                plugins.push(name);
            }
        }
        let external = external_plugins(site_url, &external, &plugins);
        (plugins, external)
    }

    /// `$content_css`: the editor's, the theme's and the extensions'.
    fn content_css(editor: &Editor, site_url: &str) -> (String, String) {
        let site = editor.site;
        let version = crate::page::VERSION.trim();
        let mut sheets = vec![
            format!("{site_url}/wp-includes/css/dashicons.min.css?ver={version}"),
            format!(
                "{site_url}/wp-includes/js/tinymce/skins/wordpress/wp-content.css?ver={version}"
            ),
        ];
        let theme = site.active_theme();
        let files = theme.editor_style_files();
        sheets.extend(files.iter().map(|file| theme.file_uri(site_url, file)));
        let own = site.extension_editor_styles();
        sheets.extend(own.into_iter().map(|(_, address)| address));
        let core = sheets.join(",");
        let named = hooks::apply_filters("mce_css", string(core.as_str()), &[]).to_php_string();
        let named = stylesheets(site_url, &core, &text(&named));
        (core, named)
    }

    /// The visual editor as the footer starts it.
    fn visual(&self, editor: &Editor) -> Visual {
        let site_url = Urls::site_url(editor.site);
        let (plugins, external) = self.plugins(&site_url);
        let mut init = defaults();
        let (core_css, css) = Self::content_css(editor, &site_url);
        if !css.is_empty() {
            init.push(entry("content_css", string(css)));
        }
        init.push(entry("plugins", string(plugins.join(","))));
        if !external.is_empty() {
            let external = json_encode(&Value::Array(external)).unwrap_or_default();
            init.push(entry("external_plugins", Value::String(external)));
        }
        let autop = self.editor.setting("wpautop").is_some();
        let toolbars = self.toolbars(editor.request.browser.is_mobile());
        let toolbars = toolbars.map(|row| string(names(&row).join(",")));
        let [first, second, third, fourth] = toolbars;
        let own = vec![
            entry("selector", string("#content")),
            entry("wpautop", Value::Bool(autop)),
            entry("indent", Value::Bool(!autop)),
            entry("toolbar1", first),
            entry("toolbar2", second),
            entry("toolbar3", third),
            entry("toolbar4", fourth),
            entry(
                "tabfocus_elements",
                string(self.editor.told("tabfocus_elements")),
            ),
            entry("body_class", string(self.body_class(editor))),
        ];
        let set = self.editor.setting("tinymce").and_then(Value::as_array);
        let set = set.unwrap_or_default().iter();
        let set = set.filter(|(name, _)| *name != Key::from_php_string(b"body_class".to_vec()));
        let core = Value::Array(array_merge(init, own));
        let init = core.as_array().unwrap_or_default().to_vec();
        let init = Value::Array(array_merge(init, set.cloned().collect()));
        let hook = if self.editor.setting("teeny").is_some() {
            "teeny_mce_before_init"
        } else {
            "tiny_mce_before_init"
        };
        let mut init = filtered(hook, init, "content");
        let row = |init: &Value, name: &str| {
            let row = init.get_str(name).filter(|row| !row.is_empty());
            row.cloned()
        };
        if let (None, Some(fourth)) = (row(&init, "toolbar3"), row(&init, "toolbar4")) {
            wp_array_set(&mut init, &["toolbar3"], fourth);
            wp_array_set(&mut init, &["toolbar4"], string(""));
        }
        if let Some(css) = init.get_str("content_css").map(Value::to_php_string) {
            let css = stylesheets(&site_url, &core_css, &text(&css));
            wp_array_set(&mut init, &["content_css"], string(css));
        }
        let loader = default_editor(true).replace("%site_url%", &site_url);
        let loader = loader
            .find("<script id=\"wp-tinymce-root-js\"")
            .and_then(|at| loader.get(at..))
            .unwrap_or_default();
        let loader = loader.strip_suffix("\t\t").unwrap_or(loader).to_string();
        Visual {
            settings: settings::print(&init, &core),
            plugins,
            loader,
        }
    }
}

/// `_WP_Editors::editor_js()` of the editor of the content and that of the
/// comments' reply form.
pub(super) fn footer(editor: &Editor, content: Option<&Content>) -> Footer {
    let reply = editor.kind.supports("comments");
    let reply = reply.then(|| wp_editor::reply(content.is_some_and(Content::media)));
    let editors: Vec<&WpEditor> = content
        .map(|c| &c.editor)
        .into_iter()
        .chain(&reply)
        .collect();
    let visual = content.filter(|content| content.rich());
    let visual = visual.map(|content| content.visual(editor));
    wp_editor::footer(editor.site, &editors, visual)
}

#[cfg(test)]
mod tests;
