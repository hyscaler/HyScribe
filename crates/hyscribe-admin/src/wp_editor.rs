// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_editor()`: an editor's markup with the filters of its settings, and
//! the settings and scripts `_WP_Editors::editor_js()` prints in the footer.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{self, Core, CoreFilter};
use hyscribe_phpser::{Key, Value, array_merge};

use crate::dashboard::DashboardSite;
use crate::list_table::fill;
use crate::text;

pub mod settings;

/// The buttons of an editor whose settings name none.
const TAGS: &str = "strong,em,link,block,del,ins,img,ul,ol,li,code,more,close";
/// The buttons of the editors of comments and descriptions.
const FEW_TAGS: &str = "strong,em,link,block,del,ins,img,ul,ol,li,code,close";
const FOOTER: &str = include_str!("wp_editor/footer.html");
const LINK_DIALOG: &str = include_str!("wp_editor/link-dialog.html");

/// Text as a value.
pub(crate) fn string(text: impl Into<String>) -> Value {
    Value::String(text.into().into_bytes())
}

/// An array's entry.
pub(crate) fn entry(name: &str, value: Value) -> (Key, Value) {
    (Key::from_php_string(name.into()), value)
}

/// `apply_filters( $hook, $value, $editor_id )`, an answer of another type
/// than the value not taken.
pub(crate) fn filtered(hook: &str, value: Value, id: &str) -> Value {
    hooks::apply_filters_among_with(hook, value, || vec![string(id)], Vec::new())
}

/// What the page gives an editor.
#[derive(Default)]
pub(crate) struct Given {
    /// `$editor_id`.
    pub(crate) id: &'static str,
    /// `$settings`.
    pub(crate) set: Vec<(Key, Value)>,
    /// Whether it may be a visual one.
    pub(crate) rich: bool,
    /// Whether its media buttons work: the user uploads and the page has
    /// the library.
    pub(crate) media: bool,
    /// Whether it is that of the post a screen edits.
    pub(crate) post: bool,
    /// The height the user gave it, 0 for none.
    pub(crate) size: i64,
    /// Whether its text has blocks.
    pub(crate) blocks: bool,
}

/// An editor of a page, its settings read.
pub(crate) struct WpEditor {
    pub(crate) id: &'static str,
    set: Value,
    /// `$this_tinymce`.
    pub(crate) rich: bool,
    /// `$this_quicktags`.
    pub(crate) tags: bool,
    /// Whether it has the media buttons.
    pub(crate) media: bool,
    post: bool,
}

impl WpEditor {
    /// `_WP_Editors::parse_settings( $id, $settings )`.
    pub(crate) fn new(given: Given) -> WpEditor {
        let id = given.id;
        let own = filtered("wp_editor_settings", Value::Array(given.set), id);
        let flag = Value::Bool;
        let defaults = vec![
            entry("wpautop", flag(!given.blocks)),
            entry("media_buttons", flag(true)),
            entry("textarea_name", string(id)),
            entry("textarea_rows", Value::Int(20)),
            entry("tabfocus_elements", string(":prev,:next")),
            entry("tinymce", flag(true)),
            entry("quicktags", flag(true)),
        ];
        let own = own.as_array().unwrap_or_default().to_vec();
        let mut set = Value::Array(array_merge(defaults, own));
        let on = |name: &str| set.get_str(name).is_some_and(|value| !value.is_empty());
        let (rich, tags) = (given.rich && on("tinymce"), on("quicktags"));
        let media = given.media && on("media_buttons");
        let grows = set.get_path(&["tinymce", "wp_autoresize_on"]);
        let grows = grows.is_some_and(|grows| !grows.is_empty());
        if on("editor_height") {
            let height = set.get_str("editor_height").map_or(0, Value::to_int);
            let resized = given.post && !grows && given.size != 0;
            let height = if resized { given.size } else { height };
            let height = Value::Int(height.clamp(50, 5000));
            hyscribe_phpser::wp_array_set(&mut set, &["editor_height"], height);
        }
        WpEditor {
            id,
            set,
            rich,
            tags,
            media,
            post: given.post,
        }
    }

    /// The setting `name`, if it is not empty.
    pub(crate) fn setting(&self, name: &str) -> Option<&Value> {
        self.set.get_str(name).filter(|value| !value.is_empty())
    }

    /// The setting `name` as text, empty for none.
    pub(crate) fn told(&self, name: &str) -> String {
        let value = self.set.get_str(name);
        value.map_or(String::new(), |value| text(&value.to_php_string()))
    }

    /// `_WP_Editors::editor( $content, $id, $settings )`, with the editors'
    /// styles `css` in the page's first; `shown` is `wp_default_editor()`.
    pub(crate) fn markup(
        &self,
        (css, first): (&str, bool),
        content: Vec<u8>,
        shown: impl FnOnce() -> Vec<u8>,
    ) -> String {
        let id = self.id;
        let shown = match (self.rich, self.tags, self.setting("default_editor")) {
            (false, ..) => b"html".to_vec(),
            (true, false, _) => b"tinymce".to_vec(),
            (true, true, Some(shown)) => shown.to_php_string(),
            (true, true, None) => shown(),
        };
        let code = shown == b"html";
        let pressed = |shown: bool| if shown { " aria-pressed=\"true\"" } else { "" };
        let tabs = if self.rich && self.tags {
            format!(
                "<button type=\"button\" id=\"{id}-tmce\"{} class=\"wp-switch-editor switch-tmce\" data-wp-editor-id=\"{id}\">Visual</button>\n<button type=\"button\" id=\"{id}-html\"{} class=\"wp-switch-editor switch-html\" data-wp-editor-id=\"{id}\">Code</button>\n",
                pressed(!code),
                pressed(code)
            )
        } else {
            String::new()
        };
        let buttons = if self.media {
            format!(
                "<div id=\"wp-{id}-media-buttons\" class=\"wp-media-buttons\">{}</div>\n",
                media_buttons(id, first)
            )
        } else {
            String::new()
        };
        let tools = if self.media || !tabs.is_empty() {
            format!(
                "<div id=\"wp-{id}-editor-tools\" class=\"wp-editor-tools hide-if-no-js\">{buttons}<div class=\"wp-editor-tabs\">{tabs}</div>\n</div>\n"
            )
        } else {
            String::new()
        };
        let own_css = self
            .setting("editor_css")
            .map_or(String::new(), |css| text(&css.to_php_string()) + "\n");
        let container = filtered_markup(self.container());
        let shown: &[u8] = if code { b"html" } else { b"tinymce" };
        let content = editor_content(content, shown, self.rich);
        format!(
            "<div id=\"wp-{id}-wrap\" class=\"wp-core-ui wp-editor-wrap {}-active{}\">{css}{own_css}{tools}{}\n</div>\n\n",
            if code { "html" } else { "tmce" },
            if self.setting("_content_editor_dfw").is_some() {
                " has-dfw"
            } else {
                ""
            },
            printf(&container, &content)
        )
    }

    /// The format of the textarea and the toolbar above it.
    fn container(&self) -> String {
        let id = self.id;
        let toolbar = if self.post {
            "ed_toolbar".into()
        } else {
            format!("qt_{id}_toolbar")
        };
        let toolbar = if self.tags {
            format!("<div id=\"{toolbar}\" class=\"quicktags-toolbar hide-if-no-js\"></div>")
        } else {
            String::new()
        };
        let number = |name: &str| self.setting(name).map(Value::to_int);
        let height = match number("editor_height") {
            Some(height) => format!(" style=\"height: {height}px\""),
            None => format!(" rows=\"{}\"", number("textarea_rows").unwrap_or_default()),
        };
        let tabindex = number("tabindex");
        let tabindex = tabindex.map_or(String::new(), |at| format!(" tabindex=\"{at}\""));
        format!(
            "<div id=\"wp-{id}-editor-container\" class=\"wp-editor-container\">{toolbar}<textarea class=\"{}\"{height}{tabindex}{} cols=\"40\" name=\"{}\" id=\"{id}\">%s</textarea></div>",
            format!(
                "{} wp-editor-area",
                esc_attr(self.told("editor_class").as_bytes())
            )
            .trim(),
            if self.rich {
                " autocomplete=\"off\""
            } else {
                ""
            },
            esc_attr(self.told("textarea_name").as_bytes())
        )
    }

    /// The settings Quicktags starts the editor with; `None` without it.
    fn quicktags(&self) -> Option<Value> {
        let own = self.set.get_str("quicktags").filter(|_| self.tags)?;
        let own = own.as_array().unwrap_or_default().to_vec();
        let init = array_merge(
            vec![entry("id", string(self.id)), entry("buttons", string(""))],
            own,
        );
        let mut init = Value::Array(init);
        let buttons = init
            .get_str("buttons")
            .filter(|buttons| !buttons.is_empty());
        let mut buttons = buttons.map_or(TAGS.into(), |buttons| text(&buttons.to_php_string()));
        if self.setting("_content_editor_dfw").is_some() {
            buttons.push_str(",dfw");
        }
        hyscribe_phpser::wp_array_set(&mut init, &["buttons"], string(buttons));
        Some(filtered("quicktags_settings", init, self.id))
    }
}

/// `do_action( 'media_buttons', $editor_id )`, core's own button the page's
/// `first` or a later one.
fn media_buttons(id: &str, first: bool) -> String {
    let button = || {
        format!(
            "<button type=\"button\"{} class=\"button insert-media add_media\" data-editor=\"{id}\" aria-haspopup=\"dialog\" aria-controls=\"wp-media-modal\"><span class=\"wp-media-buttons-icon\" aria-hidden=\"true\"></span> Add Media</button>",
            if first { " id=\"insert-media-button\"" } else { "" }
        )
        .into_bytes()
    };
    let core = vec![Core::at(10, button)];
    text(&hooks::do_action_printing(
        "media_buttons",
        &[&string(id)],
        core,
    ))
}

/// `apply_filters( 'the_editor', $output )`.
fn filtered_markup(markup: String) -> String {
    let markup = hooks::apply_filters("the_editor", string(markup), &[]);
    text(&markup.to_php_string())
}

/// `apply_filters( 'the_editor_content', $content, $default_editor )`, with
/// `format_for_editor()` for a visual editor, closing no textarea. PHP adds
/// that at priority 10 after the callbacks already there.
fn editor_content(content: Vec<u8>, shown: &[u8], rich: bool) -> String {
    let core: Vec<CoreFilter> = if rich {
        vec![(11, Box::new(format_for_editor))]
    } else {
        Vec::new()
    };
    let shown = || vec![Value::String(shown.to_vec())];
    let content = Value::String(content);
    let content = hooks::apply_filters_among_with("the_editor_content", content, shown, core);
    let content = text(&content.to_php_string());
    let mut kept = String::new();
    let mut from = 0;
    // Lowercasing ASCII keeps every offset.
    for (at, tag) in content.to_ascii_lowercase().match_indices("</textarea") {
        kept.push_str(content.get(from..at).unwrap_or_default());
        kept.push_str("&lt;/textarea");
        from = at + tag.len();
    }
    kept + content.get(from..).unwrap_or_default()
}

/// `format_for_editor()`: `htmlspecialchars()` but for quotes, entities too,
/// and nothing of text that is no UTF-8.
fn format_for_editor(content: Value) -> Value {
    let content = content.to_php_string();
    let content = std::str::from_utf8(&content).unwrap_or_default();
    let content = content.replace('&', "&amp;").replace('<', "&lt;");
    string(content.replace('>', "&gt;"))
}

/// `printf( $format, $content )`.
fn printf(format: &str, content: &str) -> String {
    let mut parts = format.split("%%");
    let first = parts.next().unwrap_or_default().replace("%s", content);
    parts.fold(first, |out, part| out + "%" + &part.replace("%s", content))
}

/// The editor of a comment or a description, never a visual one: `id` with
/// `more` settings.
pub(crate) fn plain(id: &'static str, more: Vec<(Key, Value)>, media: bool) -> WpEditor {
    let mut set = vec![
        entry("media_buttons", Value::Bool(false)),
        entry("tinymce", Value::Bool(false)),
        entry(
            "quicktags",
            Value::Array(vec![entry("buttons", string(FEW_TAGS))]),
        ),
    ];
    set.extend(more);
    WpEditor::new(Given {
        id,
        set,
        media,
        ..Given::default()
    })
}

/// The editor of `wp_comment_reply()`.
pub(crate) fn reply(media: bool) -> WpEditor {
    plain("replycontent", Vec::new(), media)
}

/// The visual editor of a page as its footer starts it.
#[derive(Default)]
pub(crate) struct Visual {
    /// `$mce_settings` of the editor, printed.
    pub(crate) settings: String,
    /// The plugins of TinyMCE's own it loads.
    pub(crate) plugins: Vec<String>,
    /// The scripts of TinyMCE.
    pub(crate) loader: String,
}

/// The editors' styles, which `wp_editor()` prints with the page's first.
pub(crate) fn editor_css(site: &dyn DashboardSite) -> String {
    let url = format!(
        "{}/wp-includes/css/editor.min.css?ver={}",
        site.site_url(),
        crate::dashboard::VERSION.trim()
    );
    format!(
        "<link rel='stylesheet' id='editor-buttons-css' href='{}' media='all' />\n",
        text(&esc_url(url.as_bytes()))
    )
}

/// What a page's footer prints for its editors.
pub(crate) struct Footer {
    /// `_WP_Editors::editor_js()`, with the link dialog where it is used.
    pub(crate) html: String,
    /// Whether Quicktags loads.
    pub(crate) tags: bool,
    /// Whether the scripts of the link dialog load.
    pub(crate) links: bool,
}

/// `_WP_Editors::editor_js()` of a page's `editors`, the first of them the
/// `visual` one if there is one; nothing for a page without editors.
pub(crate) fn footer(
    site: &dyn DashboardSite,
    editors: &[&WpEditor],
    visual: Option<Visual>,
) -> Footer {
    if editors.is_empty() {
        return Footer {
            html: String::new(),
            tags: false,
            links: false,
        };
    }
    let mut buttons = Vec::new();
    let tags = editors.iter().filter_map(|editor| {
        let init = editor.quicktags()?;
        let named = init.get_str("buttons").map(Value::to_php_string);
        buttons.extend(named.map(|named| text(&named)));
        let core = Value::Array(Vec::new());
        Some(format!("'{}':{}", editor.id, settings::print(&init, &core)))
    });
    let tags = tags.collect::<Vec<_>>().join(",");
    let (language, mce) = match &visual {
        Some(visual) => ("en", format!("'content':{}", visual.settings)),
        None => ("", String::new()),
    };
    let visual = visual.unwrap_or_default();
    let mut names = buttons.iter().flat_map(|named| named.split(','));
    let links = visual.plugins.iter().any(|name| name == "wplink") || names.any(|b| b == "link");
    let drops = editors
        .iter()
        .any(|editor| editor.setting("drag_drop_upload").is_some());
    let dialog = if links {
        format!("\t\t{}", link_dialog(site))
    } else {
        String::new()
    };
    let html = fill(
        FOOTER,
        &[
            ("site_url", site.site_url()),
            (
                "drop",
                if drops { "dragDropUpload: true," } else { "" }.into(),
            ),
            ("mce", format!("{{{mce}}}")),
            ("tags", format!("{{{tags}}}")),
            ("plugins", visual.plugins.join(",")),
            ("language", language.into()),
            ("loader", visual.loader),
            ("dialog", dialog),
        ],
    );
    Footer {
        html,
        tags: !tags.is_empty(),
        links,
    }
}

/// `_WP_Editors::wp_link_dialog()`, which the block editor prints too.
pub(crate) fn link_dialog(site: &dyn crate::page::PageSite) -> String {
    LINK_DIALOG.replace("%nonce%", &site.nonce("internal-linking"))
}

#[cfg(test)]
mod tests;
