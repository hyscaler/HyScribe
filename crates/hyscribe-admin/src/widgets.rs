// SPDX-License-Identifier: AGPL-3.0-or-later

//! The classic Widgets screen, `widgets.php`, and its form without
//! JavaScript: core's widgets and those the extensions registered with a
//! form in the active theme's sidebars, as a theme
//! without the block widgets editor shows them. The caller stores what
//! `retrieve_widgets()` changes before the screen prints ([`to_retrieve`]).
//! A site whose widgets `WP_Widget::get_settings()` would store is not
//! ported, nor a widget form that sniffs its text with `DOMDocument`.

use hyscribe_kses::{esc_attr, esc_html, esc_textarea, esc_url, strip_tags};
use hyscribe_model::hooks::{self, apply_filters, do_action};
use hyscribe_phpser::{Key, Maybe, Value, absint, add_query_arg, maybe_unserialize, strnatcasecmp};
use hyscribe_render::classic::Sidebar;
use hyscribe_render::{core_widgets, media_schema, registered_widgets, widget_settings};

use crate::admin_bar::Browser;
use crate::list_table::{checked, fill, wp_nonce_field};
use crate::media::{MEDIA_SCRIPTS, MEDIA_STYLES, enqueue_media};
use crate::menu::Screen;
use crate::page::{
    Extras, HelpTab, Page, Request, admin_page_with, query_strings, user_setting, wp_admin_notice,
};
use crate::posts::{Answer, PostsSite};
use crate::text;

mod customize;
pub use customize::{Customized, Form, Shelf, customized, form_in_customizer, registered};

const INACTIVE: &[u8] = b"wp_inactive_widgets";
/// What `wp_enqueue_media()` and `wp_enqueue_editor()` enqueue once the
/// head is printed.
pub(crate) const LATE_SCRIPTS: [&str; 7] = [
    "mce-view",
    "image-edit",
    "quicktags",
    "wplink",
    "jquery-ui-autocomplete",
    "thickbox",
    "media-upload",
];
const FORMS: [(&str, &str); 13] = [
    ("archives", include_str!("widgets/forms/archives.html")),
    ("block", include_str!("widgets/forms/block.html")),
    ("calendar", include_str!("widgets/forms/calendar.html")),
    ("categories", include_str!("widgets/forms/categories.html")),
    (
        "custom_html",
        include_str!("widgets/forms/custom_html.html"),
    ),
    ("meta", include_str!("widgets/forms/meta.html")),
    ("nav_menu", include_str!("widgets/forms/nav_menu.html")),
    ("pages", include_str!("widgets/forms/pages.html")),
    (
        "recent-comments",
        include_str!("widgets/forms/recent-comments.html"),
    ),
    (
        "recent-posts",
        include_str!("widgets/forms/recent-posts.html"),
    ),
    ("rss", include_str!("widgets/forms/rss.html")),
    ("search", include_str!("widgets/forms/search.html")),
    ("tag_cloud", include_str!("widgets/forms/tag_cloud.html")),
];
const TEXT: &str = include_str!("widgets/forms/text.html");
const TEXT_LEGACY: &str = include_str!("widgets/forms/text-legacy.html");
const TEMPLATES: &str = include_str!("widgets/templates.html");
const CUSTOM_HTML_POINTER: &str = include_str!("widgets/custom-html-pointer.html");
const PASTE_HTML_POINTER: &str = include_str!("widgets/paste-html-pointer.html");
const CODE_EDITOR: &str = include_str!("widgets/code-editor.json");
const CUSTOM_HTML: &str = include_str!("widgets/custom-html.js");
const MEDIA_AFTER: [(&str, &str); 4] = [
    ("media-audio-widget", include_str!("widgets/media-audio.js")),
    ("media-image-widget", include_str!("widgets/media-image.js")),
    (
        "media-gallery-widget",
        include_str!("widgets/media-gallery.js"),
    ),
    ("media-video-widget", include_str!("widgets/media-video.js")),
];
const HELP_OVERVIEW: &str = include_str!("widgets/help-overview.html");
const HELP_REMOVING: &str = include_str!("widgets/help-removing.html");
const HELP_MISSING: &str = include_str!("widgets/help-missing.html");
const HELP_CUSTOM_HTML: &str = include_str!("widgets/help-custom-html.html");
const HELP_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/appearance-widgets-screen-classic-editor/\">Documentation on Widgets</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";
const NOT_WIDGET_AWARE: &str = "The theme you are currently using is not widget-aware, meaning that it has no sidebars that you are able to change. For information on making your theme widget-aware, please <a href=\"https://developer.wordpress.org/themes/functionality/widgets/\">follow these instructions</a>.";

/// What the Widgets screen asks of the site.
pub trait WidgetsSite: PostsSite {
    /// `$wp_registered_sidebars` of the active theme, in order.
    fn sidebars(&self) -> Vec<Sidebar>;
    /// `current_theme_supports( $feature )` of the active theme.
    fn supports(&self, feature: &str) -> bool;
    /// `$sidebars_widgets` as `retrieve_widgets()` stored it for this view.
    fn retrieved(&self) -> Option<Vec<(Key, Value)>>;
}

/// `wp_use_widgets_block_editor()`: the theme's `widgets-block-editor`
/// support, as the `use_widgets_block_editor` filter leaves it.
pub fn block_editor(site: &dyn WidgetsSite) -> bool {
    let supported = Value::Bool(site.supports("widgets-block-editor"));
    truthy(&apply_filters("use_widgets_block_editor", supported, &[]))
}

/// Whether `widgets.php` is the classic screen: a theme with sidebars that
/// takes the block widgets editor off.
pub fn classic_screen(site: &dyn WidgetsSite) -> bool {
    site.supports("widgets") && !block_editor(site)
}

/// A widget class: name, description as printed and control size.
struct Kind {
    name: String,
    description: String,
    size: (&'static str, &'static str),
}

/// `base`, name, description and whether the control is wide, of each class.
const KINDS: [(&str, &str, &str, bool); 18] = [
    (
        "pages",
        "Pages",
        "A list of your site&#8217;s Pages.",
        false,
    ),
    (
        "calendar",
        "Calendar",
        "A calendar of your site’s posts.",
        false,
    ),
    (
        "archives",
        "Archives",
        "A monthly archive of your site&#8217;s Posts.",
        false,
    ),
    ("media_audio", "Audio", "Displays an audio player.", false),
    ("media_image", "Image", "Displays an image.", false),
    (
        "media_gallery",
        "Gallery",
        "Displays an image gallery.",
        false,
    ),
    (
        "media_video",
        "Video",
        "Displays a video from the media library or from YouTube, Vimeo, or another provider.",
        false,
    ),
    (
        "meta",
        "Meta",
        "Login, RSS, &amp; WordPress.org links.",
        false,
    ),
    ("search", "Search", "A search form for your site.", false),
    ("text", "Text", "Arbitrary text.", true),
    (
        "categories",
        "Categories",
        "A list or dropdown of categories.",
        false,
    ),
    (
        "recent-posts",
        "Recent Posts",
        "Your site&#8217;s most recent Posts.",
        false,
    ),
    (
        "recent-comments",
        "Recent Comments",
        "Your site&#8217;s most recent comments.",
        false,
    ),
    ("rss", "RSS", "Entries from any RSS or Atom feed.", true),
    (
        "tag_cloud",
        "Tag Cloud",
        "A cloud of your most used tags.",
        false,
    ),
    (
        "nav_menu",
        "Navigation Menu",
        "Add a navigation menu to your sidebar.",
        false,
    ),
    ("custom_html", "Custom HTML", "Arbitrary HTML code.", true),
    ("block", "Block", "A widget containing a block.", true),
];

impl Kind {
    /// The class of `base`, core's or an extension's.
    fn of(base: &str) -> Option<Kind> {
        if let Some(&(base, name, description, wide)) = KINDS.iter().find(|kind| kind.0 == base) {
            // The RSS widget's control is less tall.
            let size = match (wide, base) {
                (false, _) => ("250", "200"),
                (true, "rss") => ("400", "200"),
                (true, _) => ("400", "350"),
            };
            return Some(Kind {
                name: name.into(),
                description: description.into(),
                size,
            });
        }
        let own = hooks::widget_type(base)?;
        // `wp_widget_control()` prints the title for no description.
        let title = esc_html(&strip_tags(own.name.as_bytes()));
        let description = esc_html(own.description.as_bytes());
        Some(Kind {
            description: match description.is_empty() {
                true => title,
                false => description,
            },
            name: own.name,
            size: ("250", "200"),
        })
    }
}

/// A widget instance the screen lists, of a core class or of one an
/// extension registered with a form.
struct Listed {
    /// `{id_base}-{number}`.
    id: Vec<u8>,
    base: String,
    number: Vec<u8>,
    /// None for a class's template.
    instance: Option<Value>,
}

/// `$wp_registered_widgets`, the extensions' after core's; `None` as for
/// [`registered_widgets`].
fn all_widgets(option: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<Listed>> {
    let mut all = Vec::new();
    for widget in registered_widgets(option)? {
        all.push(Listed {
            id: widget.id,
            base: widget.base.into(),
            number: widget.number,
            instance: widget.instance,
        });
    }
    let forms = hooks::widget_forms().into_iter().map(|own| own.id_base);
    for base in forms.filter(|base| core_widgets().all(|core| core != base)) {
        // A widget never saved has no option yet, which PHP would store.
        let stored = option(&format!("widget_{base}")).is_some();
        let settings = match stored {
            true => widget_settings(option, &base)?,
            false => Vec::new(),
        };
        let numbered = settings
            .into_iter()
            .filter_map(|(key, instance)| match key {
                Key::Int(number) => Some((number, Some(instance))),
                Key::String(_) => None,
            });
        let mut numbered: Vec<(i64, Option<Value>)> = numbered.collect();
        if numbered.is_empty() {
            numbered.push((1, None));
        }
        all.extend(numbered.into_iter().map(|(number, instance)| Listed {
            id: format!("{base}-{number}").into_bytes(),
            base: base.clone(),
            number: number.to_string().into_bytes(),
            instance,
        }));
    }
    Some(all)
}

/// The class and number of each widget registered over the options `option`
/// reads, and whether it only stands for a class without an instance; `None`
/// as for [`registered_widgets`].
pub fn registered_ids(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<Vec<((String, String), bool)>> {
    let all = all_widgets(option)?.into_iter();
    let ids = all.map(|widget| {
        (
            (widget.base, text(&widget.number)),
            widget.instance.is_none(),
        )
    });
    Some(ids.collect())
}

/// A sidebar as the screen lists it.
struct Area {
    id: Key,
    name: Vec<u8>,
    class: Vec<u8>,
    description: Vec<u8>,
}

/// The site's widgets once `widgets-form.php` registered its own sidebars
/// and ran `retrieve_widgets()`.
struct Widgets {
    registered: Vec<Listed>,
    areas: Vec<Area>,
    /// `wp_get_sidebars_widgets()`: what the sidebars list, as stored.
    stored: Vec<(Key, Value)>,
    /// `$sidebars_widgets` after `retrieve_widgets()`: registered widgets only.
    retrieved: Vec<(Key, Value)>,
}

/// `wp_get_sidebars_widgets()` in the admin; `None` for a value that is
/// not an array of lists.
fn sidebars_widgets(stored: Option<Vec<u8>>) -> Option<Vec<(Key, Value)>> {
    let stored = match stored.as_deref().map(maybe_unserialize) {
        None => Vec::new(),
        Some(Maybe::Value(Value::Array(stored))) => stored,
        Some(_) => return None,
    };
    let version = Key::String(b"array_version".to_vec());
    let lists = stored
        .iter()
        .all(|(key, list)| *key == version || matches!(list, Value::Array(_)));
    lists.then(|| {
        stored
            .into_iter()
            .filter(|(key, _)| *key != version)
            .collect()
    })
}

impl Widgets {
    /// The widgets of `site`; `None` where the screen would store them and
    /// has not.
    fn of(site: &dyn WidgetsSite) -> Option<Widgets> {
        let option = |name: &str| site.option(name);
        let registered = all_widgets(&option)?;
        let stored = sidebars_widgets(option("sidebars_widgets"))?;
        let mut areas: Vec<Area> = site.sidebars().into_iter().map(area).collect();
        let mut current = stored.clone();
        if current.is_empty() {
            let empty = |area: &Area| (area.id.clone(), Value::Array(Vec::new()));
            current = areas.iter().map(empty).collect();
        }
        let inactive = Key::String(INACTIVE.to_vec());
        let mut orphans = Vec::new();
        current.retain(|(id, widgets)| {
            if *id == inactive || areas.iter().any(|area| area.id == *id) {
                return true;
            }
            if !widgets.is_empty() {
                orphans.push(Area {
                    id: id.clone(),
                    name: b"Inactive Sidebar (not used)".to_vec(),
                    class: b"inactive-sidebar orphan-sidebar".to_vec(),
                    description: b"This sidebar is no longer available and does not show anywhere on your site. Remove each of the widgets below to fully remove this inactive sidebar.".to_vec(),
                });
            }
            !widgets.is_empty()
        });
        areas.extend(orphans);
        areas.push(Area {
            id: inactive,
            name: b"Inactive Widgets".to_vec(),
            class: b"inactive-sidebar".to_vec(),
            description:
                b"Drag widgets here to remove them from the sidebar but keep their settings."
                    .to_vec(),
        });
        if let Some(retrieved) = site.retrieved() {
            return Some(Widgets {
                registered,
                areas,
                stored: retrieved.clone(),
                retrieved,
            });
        }
        // A theme switched back to has its widgets of then mapped and stored.
        let mods = format!("theme_mods_{}", site.stylesheet());
        let mods = site.option(&mods);
        if let Some(Maybe::Value(mods)) = mods.as_deref().map(maybe_unserialize)
            && matches!(mods.get_str("sidebars_widgets"), Some(Value::Array(_)))
        {
            return None;
        }
        // `retrieve_widgets()` stores nothing only for sidebars as registered.
        let sorted = |keys: Vec<Vec<u8>>| {
            let mut keys = keys;
            keys.sort();
            keys
        };
        let listed = sorted(current.iter().map(|(id, _)| id.to_php_string()).collect());
        if listed != sorted(areas.iter().map(|area| area.id.to_php_string()).collect()) {
            return None;
        }
        let known = |id: &Value| {
            registered
                .iter()
                .any(|widget| id.to_php_string() == widget.id)
        };
        let retrieved = current
            .into_iter()
            .map(|(sidebar, list)| {
                let list = list.as_array().unwrap_or_default();
                let kept = list.iter().filter(|(_, id)| known(id)).cloned();
                (sidebar, Value::Array(kept.collect()))
            })
            .collect();
        Some(Widgets {
            registered,
            areas,
            stored,
            retrieved,
        })
    }

    fn widget(&self, id: &[u8]) -> Option<&Listed> {
        self.registered.iter().find(|widget| widget.id == id)
    }
}

/// A theme's sidebar as `register_sidebar()` keeps it.
fn area(sidebar: Sidebar) -> Area {
    let description = sidebar
        .args
        .iter()
        .find(|(key, _)| *key == Key::String(b"description".to_vec()));
    let description = description.map(|(_, text)| text.to_php_string());
    Area {
        id: Key::String(sidebar.id),
        name: sidebar.name,
        class: sidebar.class,
        description: description.unwrap_or_default(),
    }
}

/// A list's entries as text, keyed as stored.
fn listed(list: Option<&Value>) -> Vec<(Key, Vec<u8>)> {
    let entries = list.and_then(Value::as_array).unwrap_or_default();
    entries
        .iter()
        .map(|(key, id)| (key.clone(), id.to_php_string()))
        .collect()
}

/// `$sidebars_widgets[ $sidebar ]`.
fn list<'a>(sidebars: &'a [(Key, Value)], sidebar: &Key) -> Option<&'a Value> {
    sidebars
        .iter()
        .find(|(id, _)| id == sidebar)
        .map(|(_, list)| list)
}

/// The Widgets screen for `query`: `None` for what is not ported.
pub fn widgets(site: &dyn WidgetsSite, query: &str, request: &Request) -> Option<Answer> {
    if !site.can("edit_theme_options") {
        // The menu turns the user away where it lists the screen.
        return Some(match classic_screen(site) {
            true => Answer::from_page(None),
            false => Answer::Denied(
                "<h1>You need a higher level of permission.</h1><p>Sorry, you are not allowed to edit theme options on this site.</p>",
            ),
        });
    }
    if !site.supports("widgets") {
        return Some(Answer::Died(NOT_WIDGET_AWARE));
    }
    let args = ported(site, query)?;
    do_action("sidebar_admin_setup", &[]);
    let widgets = Widgets::of(site)?;
    let mut counter = 0;
    let content = match arg(&args, "editwidget").filter(|id| !id.is_empty()) {
        Some(id) => edit_form(site, &widgets, id, &args, request)?,
        None => screen(site, &widgets, &args, request, &mut counter)?,
    };
    let page = page(site, request, &content, accessible(site, &args));
    Some(Answer::from_page(page))
}

/// The arguments `query` asks the classic screen with; `None` for the block
/// widgets editor and what is not ported.
fn ported(site: &dyn WidgetsSite, query: &str) -> Option<Vec<(String, String)>> {
    let args = query_strings(query)?;
    let known = [
        "message",
        "error",
        "editwidget",
        "addnew",
        "base",
        "num",
        "sidebar",
        "key",
        "widgets-access",
        "_wpnonce",
    ];
    if block_editor(site) || args.iter().any(|(name, _)| !known.contains(&name.as_str())) {
        return None;
    }
    let highlighting = site.user_option("syntax_highlighting");
    (highlighting.as_deref() != Some(b"false")).then_some(args)
}

/// Whether the screen is in accessibility mode: as its link asks, which the
/// checks let through with its nonce, else as the user's setting keeps it.
fn accessible(site: &dyn WidgetsSite, args: &[(String, String)]) -> bool {
    let kept = || user_setting(site, site.settings_cookie().as_deref(), "widgets_access");
    match arg(args, "widgets-access") {
        Some(asked) => asked == "on",
        None => kept().as_deref() == Some("on"),
    }
}

/// Whether the screen for `query` stores what `retrieve_widgets()` changes
/// before it prints.
pub fn to_retrieve(site: &dyn WidgetsSite, query: &str) -> bool {
    site.can("edit_theme_options")
        && site.supports("widgets")
        && ported(site, query).is_some()
        && Widgets::of(site).is_none()
}

/// The form of a widget of the class `base` numbered `number`, `None` for
/// the class's template, as `save-widget` answers it after a save.
pub fn saved_form(
    site: &dyn WidgetsSite,
    base: &str,
    instance: Option<(&str, &Value)>,
    browser: &Browser,
) -> Option<String> {
    let rich = crate::editor::form::rich_editing(site, browser);
    let template = Value::Array(Vec::new());
    let (number, instance) = instance.unwrap_or(("__i__", &template));
    form(site, base, number, instance, rich)
}

/// The scripts the widget classes enqueue for their forms, past the media
/// library's.
pub(crate) const FORM_SCRIPTS: [&str; 10] = [
    "media-audio-widget",
    "media-image-widget",
    "media-gallery-widget",
    "media-video-widget",
    "text-widgets",
    "code-editor",
    "htmlhint",
    "csslint",
    "htmlhint-kses",
    "custom-html-widgets",
];
/// The stylesheets they enqueue once the head is printed.
pub(crate) const FORM_STYLES: [&str; 3] = ["editor-buttons", "wp-codemirror", "code-editor"];

/// What the widgets' forms add to a page beside their scripts.
pub(crate) struct Needs {
    /// The inline scripts after some of them.
    pub(crate) after: Vec<(&'static str, String)>,
    /// The editors' and the classes' templates, printed after the scripts.
    pub(crate) footer: String,
}

pub(crate) fn needs(site: &dyn PostsSite, browser: &Browser) -> Needs {
    let upload = crate::admin_bar::BarSite::admin_url(site, "upload.php");
    let site_url = crate::assets::Urls::site_url(site);
    let settings = CODE_EDITOR.replace("%site_url%", &site_url);
    let mut after: Vec<(&'static str, String)> = MEDIA_AFTER
        .iter()
        .map(|(handle, script)| (*handle, script.replace("%upload%", &upload)))
        .collect();
    after.push((
        "text-widgets",
        "wp.textWidgets.idBases.push( \"text\" );\nwp.textWidgets.init();".into(),
    ));
    after.push((
        "code-editor",
        format!("jQuery.extend( wp.codeEditor.defaultSettings, {settings} );"),
    ));
    after.push((
        "custom-html-widgets",
        fill(CUSTOM_HTML, &[("settings", settings)]),
    ));
    let dismissed = site
        .user_option("dismissed_wp_pointers")
        .unwrap_or_default();
    let dismissed: Vec<&[u8]> = dismissed.split(|byte| *byte == b',').collect();
    let pointer = |name: &[u8], block: &str| match dismissed.contains(&name) {
        true => String::new(),
        false => block.to_string(),
    };
    let templates = fill(
        TEMPLATES,
        &[
            ("upload", upload.clone()),
            (
                "custom_html_pointer",
                pointer(b"text_widget_custom_html", CUSTOM_HTML_POINTER),
            ),
            (
                "paste_html_pointer",
                pointer(b"text_widget_paste_html", PASTE_HTML_POINTER),
            ),
        ],
    );
    let rich = crate::editor::form::rich_editing(site, browser);
    let editor = crate::editor::page::default_editor(rich).replace("%site_url%", &site_url);
    let footer = format!("{editor}{}{templates}", crate::wp_editor::link_dialog(site));
    Needs { after, footer }
}

/// The widgets' form controls and the scripts their classes enqueue.
fn page(
    site: &dyn WidgetsSite,
    request: &Request,
    content: &str,
    accessible: bool,
) -> Option<String> {
    let profile = crate::admin_bar::BarSite::admin_url(site, "profile.php");
    let custom_html = HELP_CUSTOM_HTML.replace("%profile%", &profile);
    let help = [
        HelpTab {
            id: "overview",
            title: "Overview",
            content: HELP_OVERVIEW,
        },
        HelpTab {
            id: "removing-reusing",
            title: "Removing and Reusing",
            content: HELP_REMOVING,
        },
        HelpTab {
            id: "missing-widgets",
            title: "Missing Widgets",
            content: HELP_MISSING,
        },
        HelpTab {
            id: "custom_html_widget",
            title: "Custom HTML Widget",
            content: &custom_html,
        },
    ];
    let (media_templates, media_data) = enqueue_media(site, request.browser, None);
    let needs = needs(site, request.browser);
    let mut scripts = Vec::new();
    if !accessible {
        scripts.push("admin-widgets");
        if request.browser.is_mobile() {
            scripts.push("jquery-touch-punch");
        }
    }
    scripts.extend(&MEDIA_SCRIPTS[..2]);
    scripts.extend(FORM_SCRIPTS);
    let mut styles = MEDIA_STYLES.to_vec();
    styles.extend(FORM_STYLES);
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
        sidebar: HELP_SIDEBAR,
        screen_options: "",
        styles: &[],
        scripts: &scripts,
        late_scripts: &LATE_SCRIPTS,
        script_data: &media_data,
        script_after: &needs.after,
        late_styles: &styles,
        admin_head: "",
        admin_footer: &media_templates,
        footer_scripts: &needs.footer,
        content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    // `wp_widgets_access_body_class()`.
    let extras = Extras {
        body_class: if accessible { " widgets_access " } else { "" },
        ..Extras::default()
    };
    admin_page_with(site, &page, request.browser, &extras)
}

/// The main screen: the widgets to add, then each sidebar's.
fn screen(
    site: &dyn WidgetsSite,
    widgets: &Widgets,
    args: &[(String, String)],
    request: &Request,
    counter: &mut usize,
) -> Option<String> {
    let nonce = site.nonce("widgets-access");
    let preview = crate::page::live_preview(site, request, "panel%5D=widgets");
    let mut out = format!(
        "\n<div class=\"wrap\">\n<h1 class=\"wp-heading-inline\">\nWidgets</h1>\n\n{preview}<div class=\"widget-access-link\">\n\t<a id=\"access-on\" href=\"widgets.php?widgets-access=on&_wpnonce={nonce}\">Enable accessibility mode</a><a id=\"access-off\" href=\"widgets.php?widgets-access=off&_wpnonce={nonce}\">Disable accessibility mode</a>\n</div>\n\n<hr class=\"wp-header-end\">\n\n"
    );
    let notice = |name: &str, messages: &[&str], class: &str| {
        let at = arg(args, name)
            .filter(|at| is_index(at))
            .and_then(|at| at.parse::<usize>().ok());
        let message = at.and_then(|at| messages.get(at));
        message.map_or(String::new(), |message| {
            wp_admin_notice(
                message,
                "message",
                &format!("is-dismissible {class}"),
                true,
                "",
            )
        })
    };
    out.push_str(&notice("message", &["Changes saved."], "updated"));
    out.push_str(&notice(
        "error",
        &[
            "Error while saving.",
            "Error in displaying the widget settings form.",
        ],
        "error",
    ));
    out.push_str("\n<div class=\"widget-liquid-left\">\n<div id=\"widgets-left\">\n\t<div id=\"available-widgets\" class=\"widgets-holder-wrap\">\n\t\t<div class=\"sidebar-name\">\n\t\t\t<button type=\"button\" class=\"handlediv hide-if-no-js\" aria-expanded=\"true\">\n\t\t\t\t<span class=\"screen-reader-text\">\n\t\t\t\t\tAvailable Widgets\t\t\t\t</span>\n\t\t\t\t<span class=\"toggle-indicator\" aria-hidden=\"true\"></span>\n\t\t\t</button>\n\t\t\t<h2>Available Widgets <span id=\"removing-widget\">Deactivate <span></span></span></h2>\n\t\t</div>\n\t\t<div class=\"widget-holder\">\n\t\t\t<div class=\"sidebar-description\">\n\t\t\t\t<p class=\"description\">To activate a widget drag it to a sidebar or click on it. To deactivate a widget and delete its settings, drag it back.</p>\n\t\t\t</div>\n\t\t\t<div id=\"widget-list\">\n\t\t\t\t");
    let rich = crate::editor::form::rich_editing(site, request.browser);
    let controls = Controls {
        site,
        widgets,
        uri: request.uri,
        rich,
        wrap: WRAP,
    };
    for (_, control) in controls.available(counter) {
        out.push_str(&control);
    }
    out.push_str("\t\t\t</div>\n\t\t\t<br class='clear' />\n\t\t</div>\n\t\t<br class=\"clear\" />\n\t</div>\n\n");
    let left = |area: &&Area| {
        let orphan = area.id.to_php_string().starts_with(b"orphaned_widgets");
        orphan || hyscribe_kses::str_contains(&area.class, b"inactive-sidebar")
    };
    let inactive = Key::String(INACTIVE.to_vec());
    for area in widgets.areas.iter().filter(left) {
        // Their class names `inactive-sidebar`, so it is never empty.
        let wrap = [b"widgets-holder-wrap ", area.class.as_slice()].concat();
        out.push_str(&format!(
            "\t\t<div class=\"{}\">\n\t\t\t<div class=\"widget-holder inactive\">\n\t\t\t\t{}\n\t\t\t\t",
            esc_attr(&wrap),
            controls.sidebar(area, counter)?
        ));
        let is_inactive = area.id == inactive;
        if is_inactive {
            let empty = list(&widgets.stored, &inactive).is_none_or(Value::is_empty);
            let disabled = if empty { " disabled=\"\"" } else { "" };
            out.push_str(&format!(
                "\t\t\t\t<div class=\"remove-inactive-widgets\">\n\t\t\t\t\t<form method=\"post\">\n\t\t\t\t\t\t<p>\n\t\t\t\t\t\t\t<input type=\"submit\" name=\"removeinactivewidgets\" id=\"inactive-widgets-control-remove\" class=\"button delete\" value=\"Clear Inactive Widgets\"{disabled}  />\t\t\t\t\t\t\t<span class=\"spinner\"></span>\n\t\t\t\t\t\t</p>\n\t\t\t\t\t\t{}\t\t\t\t\t</form>\n\t\t\t\t</div>\n\t\t\t\t",
                wp_nonce_field(site, "remove-inactive-widgets", "_wpnonce_remove_inactive_widgets", request.uri)
            ));
        }
        out.push_str("\t\t\t</div>\n\t\t\t");
        if is_inactive {
            out.push_str("\t\t\t<p class=\"description\">This will clear all items from the inactive widgets list. You will not be able to restore any customizations.</p>\n\t\t\t");
        }
        out.push_str("\t\t</div>\n\t\t");
    }
    let theme: Vec<&Area> = widgets.areas.iter().filter(|area| !left(area)).collect();
    let split = if theme.len() > 1 {
        theme.len().div_ceil(2)
    } else {
        0
    };
    let single = if split == 0 { " single-sidebar" } else { "" };
    out.push_str(&format!("</div>\n</div>\n<div class=\"widget-liquid-right\">\n<div id=\"widgets-right\" class=\"wp-clearfix{single}\">\n<div class=\"sidebars-column-1\">\n"));
    for (index, area) in theme.iter().enumerate() {
        let mut wrap = b"widgets-holder-wrap".to_vec();
        if !area.class.is_empty() {
            wrap.extend([b" sidebar-", area.class.as_slice()].concat());
        }
        if index > 0 {
            wrap.extend(b" closed");
        }
        if split > 0 && index == split {
            out.push_str("\t\t</div><div class=\"sidebars-column-2\">\n\t\t");
        }
        out.push_str(&format!(
            "\t<div class=\"{}\">\n\t\t{}\t</div>\n\t",
            esc_attr(&wrap),
            controls.sidebar(area, counter)?
        ));
    }
    out.push_str(&format!(
        "</div>\n</div>\n</div>\n<form method=\"post\">\n<input type=\"hidden\" id=\"_wpnonce_widgets\" name=\"_wpnonce_widgets\" value=\"{}\" /></form>\n<br class=\"clear\" />\n</div>\n\n<div class=\"widgets-chooser\">\n\t<ul class=\"widgets-chooser-sidebars\"></ul>\n\t<div class=\"widgets-chooser-actions\">\n\t\t<button class=\"button widgets-chooser-cancel\">Cancel</button>\n\t\t<button class=\"button button-primary widgets-chooser-add\">Add Widget</button>\n\t</div>\n</div>\n\n",
        site.nonce("save-sidebar-widgets")
    ));
    Some(out)
}

/// Whether `isset( $messages[ $at ] )` reads `at` as an integer key.
fn is_index(at: &str) -> bool {
    at == "0"
        || (!at.starts_with('0') && !at.is_empty() && at.bytes().all(|byte| byte.is_ascii_digit()))
}

/// The form controls of the screen's widgets.
struct Controls<'a> {
    site: &'a dyn WidgetsSite,
    widgets: &'a Widgets,
    uri: &'a str,
    /// `user_can_richedit()`.
    rich: bool,
    /// What `wp_widget_control()` prints before the form and its content,
    /// and after each.
    wrap: [&'static str; 4],
}

/// The markup around a widget's form on the screen.
const WRAP: [&str; 4] = [
    "<form method=\"post\">",
    "\t<div class=\"widget-content\">",
    "\t</div>",
    "</form>",
];

/// How a widget's control is shown.
enum Shown<'a> {
    /// In the widgets to add, numbered for the next instance.
    Template(String),
    /// In `sidebar`, at `key` of its list.
    Placed(&'a Key, Key),
    /// In a control of the Customizer, which names no sidebar.
    Customized,
}

impl Controls<'_> {
    /// `wp_list_widgets()`: one widget of each class, by name; a class's
    /// template has no instance, so its form is always printed.
    fn available(&self, counter: &mut usize) -> Vec<(&Listed, String)> {
        let name = |widget: &Listed| Kind::of(&widget.base).map(|kind| kind.name);
        let named = self.widgets.registered.iter();
        let named = named.map(|widget| (name(widget).unwrap_or_default(), widget));
        let mut sorted: Vec<(String, &Listed)> = named.collect();
        sorted.sort_by(|(a, _), (b, _)| strnatcasecmp(a.as_bytes(), b.as_bytes()));
        let mut done: Vec<&str> = Vec::new();
        let mut out = Vec::new();
        for (_, widget) in sorted {
            if done.contains(&widget.base.as_str()) {
                continue;
            }
            done.push(&widget.base);
            let shown = Shown::Template(self.next_number(&widget.base));
            let control = self.control(widget, &shown, counter);
            out.push((widget, control.unwrap_or_default()));
        }
        out
    }

    /// `next_widget_id_number( $id_base )`, which matches the end of an ID:
    /// a class whose base ends with another's counts for both.
    fn next_number(&self, base: &str) -> String {
        let digits = |number: &[u8]| number.iter().all(u8::is_ascii_digit);
        let numbers = self.widgets.registered.iter();
        let numbers =
            numbers.filter(|widget| widget.base.ends_with(base) && digits(&widget.number));
        let numbers = numbers.map(|widget| Value::String(widget.number.clone()).to_int());
        (numbers.fold(1, i64::max) + 1).to_string()
    }

    /// `wp_list_widget_controls( $sidebar, $name )`.
    fn sidebar(&self, area: &Area, counter: &mut usize) -> Option<String> {
        let name = esc_html(&area.name);
        let mut out = format!(
            "<div id=\"{}\" class=\"widgets-sortables\">",
            esc_attr(&area.id.to_php_string())
        );
        if !area.name.is_empty() {
            let add_to = esc_attr(&[b"Add to: ", area.name.as_slice()].concat());
            out.push_str(&format!("\t\t<div class=\"sidebar-name\" data-add-to=\"{add_to}\">\n\t\t\t<button type=\"button\" class=\"handlediv hide-if-no-js\" aria-expanded=\"true\">\n\t\t\t\t<span class=\"screen-reader-text\">{name}</span>\n\t\t\t\t<span class=\"toggle-indicator\" aria-hidden=\"true\"></span>\n\t\t\t</button>\n\t\t\t<h2>{name} <span class=\"spinner\"></span></h2>\n\t\t</div>\n\t\t"));
        }
        let description = hyscribe_render::kses::wp_kses_data(&area.description);
        if !description.is_empty() {
            out.push_str(&format!("\t\t<div class=\"sidebar-description\">\n\t\t\t<p class=\"description\">{}</p>\n\t\t</div>\n\t\t", text(&description)));
        }
        // `dynamic_sidebar()` reads the sidebars as stored again.
        let entries = listed(list(&self.widgets.stored, &area.id));
        for (key, id) in &entries {
            let Some(widget) = self.widgets.widget(id) else {
                continue;
            };
            let first = entries.iter().find(|(_, known)| known == id);
            let key = first.map_or(key, |(first, _)| first);
            out.push_str(&self.control(widget, &Shown::Placed(&area.id, key.clone()), counter)?);
        }
        out.push_str("</div>");
        Some(out)
    }

    /// `wp_widget_control()` of `widget`, the `counter`th.
    fn control(&self, widget: &Listed, shown: &Shown, counter: &mut usize) -> Option<String> {
        *counter += 1;
        let kind = Kind::of(&widget.base)?;
        let (id, query, multi, add) = match shown {
            Shown::Template(next) => (
                format!("{}-__i__", widget.base),
                vec![
                    ("editwidget", text(&widget.id)),
                    ("addnew", "1".into()),
                    ("num", next.clone()),
                    ("base", widget.base.clone()),
                ],
                next.as_str(),
                "multi",
            ),
            Shown::Placed(sidebar, key) => (
                text(&widget.id),
                vec![
                    ("editwidget", text(&widget.id)),
                    ("sidebar", text(&sidebar.to_php_string())),
                    ("key", text(&key.to_php_string())),
                ],
                "",
                "",
            ),
            Shown::Customized => (
                text(&widget.id),
                vec![("editwidget", text(&widget.id)), ("key", "-1".into())],
                "",
                "",
            ),
        };
        let [before, before_content, after_content, after] = self.wrap;
        let (number, instance) = form_of(widget, matches!(shown, Shown::Template(_)));
        let mut form = form(self.site, &widget.base, &number, &instance, self.rich)?;
        if self.wrap == customize::WRAP {
            form = form_in_customizer(self.site, &widget.base, &instance, form);
        }
        let args: Vec<(&[u8], Option<&[u8]>)> = query
            .iter()
            .map(|(name, value)| (name.as_bytes(), Some(value.as_bytes())))
            .collect();
        let href = text(&esc_url(&add_query_arg(&args, self.uri.as_bytes())));
        let title = esc_html(&strip_tags(kind.name.as_bytes()));
        let (width, height) = kind.size;
        let widget_number = instance_number(widget);
        Some(format!(
            "<div id='widget-{counter}_{id}' class='widget'>\t<div class=\"widget-top\">\n\t<div class=\"widget-title-action\">\n\t\t<button type=\"button\" class=\"widget-action hide-if-no-js\" aria-expanded=\"false\">\n\t\t\t<span class=\"screen-reader-text edit\">\n\t\t\t\tEdit widget: {title}\t\t\t</span>\n\t\t\t<span class=\"screen-reader-text add\">\n\t\t\t\tAdd widget: {title}\t\t\t</span>\n\t\t\t<span class=\"toggle-indicator\" aria-hidden=\"true\"></span>\n\t\t</button>\n\t\t<a class=\"widget-control-edit hide-if-js\" href=\"{href}\">\n\t\t\t<span class=\"edit\">Edit</span>\n\t\t\t<span class=\"add\">Add</span>\n\t\t\t<span class=\"screen-reader-text\">{title}</span>\n\t\t</a>\n\t</div>\n\t<div class=\"widget-title\"><h3>{title}<span class=\"in-widget-title\"></span></h3></div>\n\t</div>\n\n\t<div class=\"widget-inside\">\n\t{before}{before_content}\t{form}{after_content}\t<input type=\"hidden\" name=\"widget-id\" class=\"widget-id\" value=\"{id}\" />\n\t<input type=\"hidden\" name=\"id_base\" class=\"id_base\" value=\"{base}\" />\n\t<input type=\"hidden\" name=\"widget-width\" class=\"widget-width\" value=\"{width}\" />\n\t<input type=\"hidden\" name=\"widget-height\" class=\"widget-height\" value=\"{height}\" />\n\t<input type=\"hidden\" name=\"widget_number\" class=\"widget_number\" value=\"{widget_number}\" />\n\t<input type=\"hidden\" name=\"multi_number\" class=\"multi_number\" value=\"{multi}\" />\n\t<input type=\"hidden\" name=\"add_new\" class=\"add_new\" value=\"{add}\" />\n\n\t<div class=\"widget-control-actions\">\n\t\t<div class=\"alignleft\">\n\t\t\t<button type=\"button\" class=\"button-link button-link-delete widget-control-remove\">Delete</button>\n\t\t\t<span class=\"widget-control-close-wrapper\">\n\t\t\t\t| <button type=\"button\" class=\"button-link widget-control-close\">Done</button>\n\t\t\t</span>\n\t\t</div>\n\t\t<div class=\"alignright\">\n\t\t\t<input type=\"submit\" name=\"savewidget\" id=\"widget-{id}-savewidget\" class=\"button button-primary widget-control-save right\" value=\"Save\"  />\t\t\t<span class=\"spinner\"></span>\n\t\t</div>\n\t</div>\n\t{after}\t</div>\n\n\t<div class=\"widget-description\">\n\t{}\n\t</div>\n\t</div>",
            kind.description,
            base = widget.base,
        ))
    }
}

/// The no-JavaScript form of the widget `asked`, `editwidget`.
fn edit_form(
    site: &dyn WidgetsSite,
    widgets: &Widgets,
    asked: &str,
    args: &[(String, String)],
    request: &Request,
) -> Option<String> {
    let addnew = arg(args, "addnew").is_some();
    let mut widget_id = asked.to_string();
    let mut copied = None;
    // A new instance of the class `base`, from its first control.
    if let (true, Some(base), Some(num)) = (addnew, arg(args, "base"), arg(args, "num"))
        && let Some(widget) = widgets.registered.iter().find(|widget| widget.base == base)
    {
        let num = Value::String(num.into()).to_int();
        widget_id = format!("{base}-{num}");
        copied = Some((widget, num.to_string()));
    }
    let (widget, multi, template) = match copied {
        Some((widget, num)) => (widget, num, true),
        None => {
            let widget = widgets.widget(asked.as_bytes())?;
            (widget, instance_number(widget), false)
        }
    };
    let (number, instance) = form_of(widget, template);
    let kind = Kind::of(&widget.base)?;
    let sidebar = match (addnew, widgets.areas.first()) {
        (true, Some(first)) => first.id.clone(),
        _ => Key::String(
            arg(args, "sidebar")
                .unwrap_or("wp_inactive_widgets")
                .as_bytes()
                .to_vec(),
        ),
    };
    let key = arg(args, "key").map_or(0, |key| Value::String(key.into()).to_int());
    let width = kind.size.0.parse::<u32>().unwrap_or_default().max(350);
    let rich = crate::editor::form::rich_editing(site, request.browser);
    let form = form(site, &widget.base, &number, &instance, rich)?;
    let mut rows = String::new();
    for area in &widgets.areas {
        let id = area.id.to_php_string();
        let checked = if area.id == sidebar {
            " checked='checked'"
        } else {
            ""
        };
        rows.push_str(&format!(
            "\t\t<tr><td><label><input type='radio' name='sidebar' value='{}'{checked} /> {}</label></td><td>",
            esc_attr(&id),
            text(&area.name)
        ));
        if area.id == Key::String(INACTIVE.to_vec()) || id.starts_with(b"orphaned_widgets") {
            rows.push_str("&nbsp;");
        } else {
            let entries = listed(list(&widgets.retrieved, &area.id));
            let listed = entries
                .iter()
                .any(|(_, known)| *known == widget_id.as_bytes());
            let count = entries.len() + usize::from(addnew || !listed);
            rows.push_str(&format!(
                "\t\t<select name='{}_position'>\n\t\t<option value=''>&mdash; Select &mdash;</option>\n",
                text(&id)
            ));
            let mut selected = "";
            for at in 1..=count {
                if listed {
                    selected = if i64::try_from(at).ok() == Some(key + 1) {
                        " selected='selected'"
                    } else {
                        ""
                    };
                }
                rows.push_str(&format!(
                    "\t\t<option value='{at}'{selected}> {at} </option>\n"
                ));
            }
            rows.push_str("\t\t</select>\n");
        }
        rows.push_str("</td></tr>\n");
    }
    let actions = if addnew {
        "\t\t\t\t<a href=\"widgets.php\" class=\"button-link widget-control-close\">Cancel</a>\n\t\t\t"
    } else {
        "\t\t\t\t<input type=\"submit\" name=\"removewidget\" id=\"removewidget\" class=\"button-link button-link-delete widget-control-remove\" value=\"Delete\" />\n\t\t\t\t<span class=\"widget-control-close-wrapper\">\n\t\t\t\t\t| <a href=\"widgets.php\" class=\"button-link widget-control-close\">Cancel</a>\n\t\t\t\t</span>\n\t\t\t"
    };
    let nonce = wp_nonce_field(
        site,
        &format!("save-delete-widget-{widget_id}"),
        "_wpnonce",
        request.uri,
    );
    Some(format!(
        "\t<div class=\"wrap\">\n\t<h1>Widgets</h1>\n\t<div class=\"editwidget\" style=\"width:{width}px\">\n\t<h2>\n\tWidget {}\t</h2>\n\n\t<form action=\"widgets.php\" method=\"post\">\n\t<div class=\"widget-inside\">\n\t{form}\t</div>\n\n\t<p class=\"describe\">Select both the sidebar for this widget and the position of the widget in that sidebar.</p>\n\t<div class=\"widget-position\">\n\t<table class=\"widefat\"><thead><tr><th>Sidebar</th><th>Position</th></tr></thead><tbody>\n\t{rows}\t</tbody></table>\n\t</div>\n\n\t<div class=\"widget-control-actions\">\n\t\t<div class=\"left-actions\">\n\t\t\t{actions}\t\t</div>\n\t\t<div class=\"right-actions\">\n\t\t\t<input type=\"submit\" name=\"savewidget\" id=\"savewidget\" class=\"button button-primary alignright\" value=\"Save Widget\"  />\t\t\t<input type=\"hidden\" name=\"widget-id\" class=\"widget-id\" value=\"{}\" />\n\t\t\t<input type=\"hidden\" name=\"id_base\" class=\"id_base\" value=\"{}\" />\n\t\t\t<input type=\"hidden\" name=\"multi_number\" class=\"multi_number\" value=\"{}\" />\n\t\t\t{nonce}\t\t</div>\n\t</div>\n\n\t</form>\n\t</div>\n\t</div>\n\t",
        esc_html(&strip_tags(kind.name.as_bytes())),
        esc_attr(widget_id.as_bytes()),
        widget.base,
        esc_attr(multi.as_bytes()),
    ))
}

/// The number `wp_widget_control()` gives `widget`: its own, or -1 for a
/// class's control without settings.
fn instance_number(widget: &Listed) -> String {
    match widget.instance {
        Some(_) => text(&widget.number),
        None => "-1".into(),
    }
}

/// The number and instance the form of `widget` is printed with: the
/// template's, `__i__` and none, for a `template` or a widget without
/// settings.
fn form_of(widget: &Listed, template: bool) -> (String, Value) {
    match (template, &widget.instance) {
        (false, Some(instance)) => (text(&widget.number), instance.clone()),
        _ => ("__i__".into(), Value::Array(Vec::new())),
    }
}

/// `$_GET[ $name ]`.
fn arg<'a>(args: &'a [(String, String)], name: &str) -> Option<&'a str> {
    args.iter()
        .find(|(known, _)| known == name)
        .map(|(_, value)| value.as_str())
}

/// A value PHP reads as `true`.
fn truthy(value: &Value) -> bool {
    !value.is_empty()
}

/// `$instance[ $name ]`, where it is set.
fn field<'a>(instance: &'a Value, name: &str) -> Option<&'a Value> {
    instance
        .get_str(name)
        .filter(|value| !matches!(value, Value::Null))
}

/// `$instance[ $name ]` as text, empty when not set.
fn value(instance: &Value, name: &str) -> Vec<u8> {
    field(instance, name)
        .map(Value::to_php_string)
        .unwrap_or_default()
}

/// `checked( $instance[ $name ] )`: set and `'1'` as a string.
fn is_on(instance: &Value, name: &str) -> bool {
    field(instance, name).is_some_and(|value| value.to_php_string() == b"1")
}

/// The form `WP_Widget::form()` of the class `base` prints for the widget
/// numbered `number` with `instance`, the text widget's for TinyMCE when
/// `rich`; `None` where it is not ported.
fn form(
    site: &dyn WidgetsSite,
    base: &str,
    number: &str,
    instance: &Value,
    rich: bool,
) -> Option<String> {
    let Value::Array(_) = instance else {
        return None;
    };
    if !core_widgets().any(|core| core == base) {
        let printed = hooks::widget_form(base, number, instance);
        return Some(text(&printed.unwrap_or_default()));
    }
    if base.starts_with("media_") {
        return Some(media_form(base, number, instance));
    }
    let attr = |name: &str| esc_attr(&value(instance, name));
    let on = |name: &str| checked(is_on(instance, name)).to_string();
    let mut values = vec![
        ("field", format!("widget-{base}-{number}")),
        ("name", format!("widget-{base}[{number}]")),
        ("number", esc_attr(number.as_bytes())),
        ("title", attr("title")),
    ];
    let template = match base {
        "archives" => {
            values.extend([("dropdown", on("dropdown")), ("count", on("count"))]);
            "archives"
        }
        "categories" => {
            let set = |name| checked(field(instance, name).is_some_and(truthy)).to_string();
            values.extend(["dropdown", "count", "hierarchical"].map(|name| (name, set(name))));
            "categories"
        }
        "custom_html" | "block" => {
            values.push(("content", text(&esc_textarea(&value(instance, "content")))));
            base
        }
        "nav_menu" => {
            values.extend(nav_menu(site, instance));
            "nav_menu"
        }
        "pages" => {
            let sortby =
                field(instance, "sortby").map_or(b"post_title".to_vec(), Value::to_php_string);
            for order in ["post_title", "menu_order", "ID"] {
                values.push((
                    order,
                    checked_as(sortby == order.as_bytes(), " selected='selected'"),
                ));
            }
            values.push(("exclude", attr("exclude")));
            "pages"
        }
        "recent-comments" | "recent-posts" => {
            let shown = field(instance, "number").map_or(5, absint);
            values.push(("number_shown", shown.to_string()));
            let shown_date = field(instance, "show_date").is_some_and(truthy);
            values.push(("show_date", checked(shown_date).to_string()));
            base
        }
        "rss" => {
            values.extend(rss(instance));
            "rss"
        }
        "tag_cloud" => {
            values.extend(tag_cloud(instance));
            "tag_cloud"
        }
        "text" => return text_form(instance, values, rich),
        _ => base,
    };
    let template = FORMS
        .iter()
        .find(|(name, _)| *name == template)
        .map_or("", |(_, form)| form);
    Some(fill(template, &values))
}

/// `$text` when `on`, else nothing.
fn checked_as(on: bool, text: &str) -> String {
    if on { text.into() } else { String::new() }
}

/// `WP_Widget_Media::form()`: the instance's schema properties as hidden
/// inputs, arrays joined by commas.
fn media_form(base: &str, number: &str, instance: &Value) -> String {
    let mut out = String::new();
    for (name, default) in media_schema(base) {
        let value = match field(instance, name) {
            None => default.as_bytes().to_vec(),
            Some(Value::Array(items)) => {
                let items: Vec<Vec<u8>> =
                    items.iter().map(|(_, item)| item.to_php_string()).collect();
                items.join(&b","[..])
            }
            Some(value) => value.to_php_string(),
        };
        out.push_str(&format!(
            "\t\t\t<input\n\t\t\t\ttype=\"hidden\"\n\t\t\t\tdata-property=\"{name}\"\n\t\t\t\tclass=\"media-widget-instance-property\"\n\t\t\t\tname=\"widget-{base}[{number}][{name}]\"\n\t\t\t\tid=\"widget-{base}-{number}-{name}\"\n\t\t\t\tvalue=\"{}\"\n\t\t\t/>\n\t\t\t",
            esc_attr(&value)
        ));
    }
    out
}

/// The nav menu widget's menus, from `wp_get_nav_menus()`.
fn nav_menu(site: &dyn WidgetsSite, instance: &Value) -> Vec<(&'static str, String)> {
    let menus = site.terms("nav_menu");
    let chosen = value(instance, "nav_menu");
    let mut options = String::new();
    for menu in &menus {
        let id = menu.id.to_string();
        let selected = checked_as(chosen == id.as_bytes(), " selected='selected'");
        options.push_str(&format!(
            "\t\t\t\t\t\t\t\t\t\t\t<option value=\"{id}\" {selected}>\n\t\t\t\t\t\t\t{}\t\t\t\t\t\t</option>\n",
            esc_html(&menu.name)
        ));
    }
    let hidden = " style=\"display:none\" ".to_string();
    let (no_menus, shown) = if menus.is_empty() {
        (String::new(), hidden)
    } else {
        (hidden, String::new())
    };
    let nav_menus = crate::admin_bar::BarSite::admin_url(site, "nav-menus.php");
    vec![
        ("no_menus", no_menus),
        ("menus", shown),
        ("nav_menus", esc_attr(nav_menus.as_bytes())),
        ("options", options),
    ]
}

/// `wp_widget_rss_form()`'s values.
fn rss(instance: &Value) -> Vec<(&'static str, String)> {
    let empty = instance.is_empty();
    let items = field(instance, "items").map_or(0, Value::to_int);
    let items = if (1..=20).contains(&items) && !empty {
        items
    } else {
        10
    };
    let mut options = String::new();
    for at in 1..=20 {
        let selected = checked_as(at == items, " selected='selected'");
        options.push_str(&format!("<option value='{at}' {selected}>{at}</option>"));
    }
    let flag = |name: &str| {
        let on = !empty && field(instance, name).map_or(1, Value::to_int) != 0;
        checked(on).to_string()
    };
    let error = field(instance, "error").filter(|error| !error.is_empty());
    let error = error.map_or(String::new(), |error| {
        format!(
            "<p class=\"widget-error\"><strong>RSS Error:</strong> {}</p>",
            esc_html(&error.to_php_string())
        )
    });
    vec![
        ("error", error),
        ("url", text(&esc_url(&value(instance, "url")))),
        ("options", options),
        ("show_summary", flag("show_summary")),
        ("show_author", flag("show_author")),
        ("show_date", flag("show_date")),
    ]
}

/// The taxonomies `get_taxonomies( array( 'show_tagcloud' => true ) )`
/// lists, with their names.
const TAG_CLOUD: [(&str, &str); 3] = [
    ("category", "Categories"),
    ("post_tag", "Tags"),
    ("link_category", "Link Categories"),
];

/// The tag cloud widget's taxonomies and count.
fn tag_cloud(instance: &Value) -> Vec<(&'static str, String)> {
    let chosen = value(instance, "taxonomy");
    let current = TAG_CLOUD
        .iter()
        .find(|(name, _)| name.as_bytes() == chosen)
        .map_or("post_tag", |(name, _)| name);
    let mut options = String::new();
    for (name, label) in TAG_CLOUD {
        let selected = checked_as(name == current, " selected='selected'");
        options.push_str(&format!(
            "\t\t\t\t\t\t\t\t\t\t\t<option value=\"{name}\" {selected}>\n\t\t\t\t\t\t\t{label}\t\t\t\t\t\t</option>\n"
        ));
    }
    let count = field(instance, "count").is_some_and(truthy);
    vec![("options", options), ("count", checked(count).into())]
}

/// `WP_Widget_Text::form()`, its legacy form where
/// `is_legacy_instance()` answers without sniffing the text.
fn text_form(instance: &Value, mut values: Vec<(&str, String)>, rich: bool) -> Option<String> {
    let text_value = value(instance, "text");
    let legacy = match field(instance, "visual") {
        Some(visual) => !truthy(visual),
        None if value(instance, "filter") == b"content"
            || !field(instance, "text").is_some_and(truthy) =>
        {
            false
        }
        None => {
            let filtered = field(instance, "filter").is_some_and(truthy);
            let trimmed = String::from_utf8_lossy(&text_value);
            let breaks = trimmed
                .trim_matches(['\n', ' ', '\t', '\r', '\0', '\u{b}'])
                .contains('\n');
            if (filtered || !breaks) && !hyscribe_kses::str_contains(&text_value, b"<!--") {
                return None;
            }
            true
        }
    };
    if legacy {
        let notice = match field(instance, "visual") {
            None => {
                "This widget may contain code that may work better in the &#8220;Custom HTML&#8221; widget. How about trying that widget instead?"
            }
            Some(_) => {
                "This widget may have contained code that may work better in the &#8220;Custom HTML&#8221; widget. If you have not yet, how about trying that widget instead?"
            }
        };
        values.extend([
            (
                "notice",
                format!(
                    "<div class=\"notice notice-info notice-alt inline\"><p>{notice}</p></div>"
                ),
            ),
            ("text", text(&esc_textarea(&text_value))),
            (
                "filter",
                checked(field(instance, "filter").is_some_and(truthy)).into(),
            ),
        ]);
        return Some(fill(TEXT_LEGACY, &values));
    }
    // `format_for_editor()` where the editor is TinyMCE.
    let shown = if rich {
        format_for_editor(&text_value)
    } else {
        text_value
    };
    values.push(("text", textarea_closed(&shown)));
    Some(fill(TEXT, &values))
}

/// `htmlspecialchars( $text, ENT_NOQUOTES )`, empty for text that is not
/// UTF-8.
fn format_for_editor(text: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(text).unwrap_or_default();
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .into_bytes()
}

/// `preg_replace( '#</textarea#i', '&lt;/textarea', $text )`.
fn textarea_closed(shown: &[u8]) -> String {
    let mut out = Vec::new();
    let mut rest = shown;
    while let Some(found) = rest
        .windows(10)
        .position(|part| part.eq_ignore_ascii_case(b"</textarea"))
    {
        let (before, after) = rest.split_at(found);
        out.extend(before);
        out.extend(b"&lt;/textarea");
        rest = after.get(10..).unwrap_or_default();
    }
    out.extend(rest);
    text(&out)
}

#[cfg(test)]
pub(crate) mod tests;
