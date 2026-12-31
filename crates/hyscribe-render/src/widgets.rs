// SPDX-License-Identifier: AGPL-3.0-or-later

//! The legacy widget block and the classic core widgets it renders.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_model::Term;
use hyscribe_model::hooks::{self, apply_filters_among, do_action_printing};
use hyscribe_phpser::{
    Key, Maybe, Value, array_merge, base64_decode, hash_equals, is_empty_string, isset,
    maybe_unserialize, parse_str, unserialize,
};

use crate::autop::wpautop;
use crate::balance::force_balance_tags;
use crate::blocks::{Block, is_pcre_space, parse_blocks};
use crate::categories::{dropdown_select, terms};
use crate::classic::{loginout, register_link, search_form};
use crate::content::replace_insecure_home_url;
use crate::content_tags::filter_content_tags;
use crate::core_blocks::calendar::request_calendar;
use crate::core_blocks::tag_cloud::{TAXONOMIES, wp_tag_cloud};
use crate::core_blocks::{comment_author_link, comment_link, prepared};
use crate::date;
use crate::formatting::{
    CORE_SHORTCODE_TAGS, capital_p_dangit, convert_chars, sprintf, wptexturize,
};
use crate::head::json_hex_tag;
use crate::media::Filter;
use crate::pages::{named, put};
use crate::permalinks;
use crate::post::{listed_title, the_title};
use crate::shortcode::shortcode_unautop;
use crate::shortcodes::Tags;
use crate::site::{Archive, Taxonomy};
use crate::template::{Renderer, replace, site_smilies};

/// The classic widgets' dropdown script up to what a change does.
const SCRIPT_START: &str = "( ( dropdownId ) => {
\tconst dropdown = document.getElementById( dropdownId );
\tfunction onSelectChange() {
\t\tsetTimeout( () => {
\t\t\tif ( 'escape' === dropdown.dataset.lastkey ) {
\t\t\t\treturn;
\t\t\t}
";

/// The rest of the dropdown script, up to its argument.
const SCRIPT_END: &str = "\t\t}, 250 );
\t}
\tfunction onKeyUp( event ) {
\t\tif ( 'Escape' === event.key ) {
\t\t\tdropdown.dataset.lastkey = 'escape';
\t\t} else {
\t\t\tdelete dropdown.dataset.lastkey;
\t\t}
\t}
\tfunction onClick() {
\t\tdelete dropdown.dataset.lastkey;
\t}
\tdropdown.addEventListener( 'keyup', onKeyUp );
\tdropdown.addEventListener( 'click', onClick );
\tdropdown.addEventListener( 'change', onSelectChange );
})( ";

/// A core widget class: its `id_base` and class name.
struct Widget {
    id_base: &'static str,
    classname: &'static str,
}

/// The core widgets `wp_widgets_init()` registers. The links widget needs
/// the link manager, which WordPress has turned off by default since 3.5.
const WIDGETS: [Widget; 18] = [
    Widget {
        id_base: "pages",
        classname: "widget_pages",
    },
    Widget {
        id_base: "calendar",
        classname: "widget_calendar",
    },
    Widget {
        id_base: "archives",
        classname: "widget_archive",
    },
    Widget {
        id_base: "media_audio",
        classname: "widget_media_audio",
    },
    Widget {
        id_base: "media_image",
        classname: "widget_media_image",
    },
    Widget {
        id_base: "media_gallery",
        classname: "widget_media_gallery",
    },
    Widget {
        id_base: "media_video",
        classname: "widget_media_video",
    },
    Widget {
        id_base: "meta",
        classname: "widget_meta",
    },
    Widget {
        id_base: "search",
        classname: "widget_search",
    },
    Widget {
        id_base: "text",
        classname: "widget_text",
    },
    Widget {
        id_base: "categories",
        classname: "widget_categories",
    },
    Widget {
        id_base: "recent-posts",
        classname: "widget_recent_entries",
    },
    Widget {
        id_base: "recent-comments",
        classname: "widget_recent_comments",
    },
    Widget {
        id_base: "rss",
        classname: "widget_rss",
    },
    Widget {
        id_base: "tag_cloud",
        classname: "widget_tag_cloud",
    },
    Widget {
        id_base: "nav_menu",
        classname: "widget_nav_menu",
    },
    Widget {
        id_base: "custom_html",
        classname: "widget_custom_html",
    },
    Widget {
        id_base: "block",
        classname: "widget_block",
    },
];

/// The `id_base` of each core widget, in the order `wp_widgets_init()`
/// registers them.
pub fn core_widgets() -> impl Iterator<Item = &'static str> {
    WIDGETS.iter().map(|widget| widget.id_base)
}

/// A registered widget: its ID, `id_base` and instance number.
pub struct RegisteredWidget {
    /// `{id_base}-{number}`.
    pub id: Vec<u8>,
    /// Its class's `id_base`.
    pub base: String,
    /// The instance number.
    pub number: Vec<u8>,
    /// The stored instance, none for a widget registered without one.
    pub instance: Option<Value>,
}

/// `$wp_registered_widgets` as `WP_Widget::_register()` registers the core
/// widgets, then those the extensions registered with a form, from the
/// options `option` reads: each stored instance, else instance 1; `None`
/// where `get_settings()` would store the settings, missing or in the old
/// form.
pub fn registered_widgets(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Option<Vec<RegisteredWidget>> {
    let mut widgets = Vec::new();
    for base in core_widgets() {
        widgets.extend(instances(base, widget_settings(option, base)?));
    }
    let forms = hooks::widget_forms().into_iter().map(|own| own.id_base);
    for base in forms.filter(|base| core_widgets().all(|core| core != base)) {
        // A widget never saved has no option yet, which PHP would store.
        let settings = match option(&format!("widget_{base}")) {
            Some(_) => widget_settings(option, &base)?,
            None => Vec::new(),
        };
        widgets.extend(instances(&base, settings));
    }
    Some(widgets)
}

/// The widgets of the class `base` its `settings` register.
fn instances(base: &str, settings: Vec<(Key, Value)>) -> Vec<RegisteredWidget> {
    let numbered = settings
        .into_iter()
        .map(|(key, instance)| (key.to_php_string(), Some(instance)))
        .filter(|(number, _)| Value::String(number.clone()).is_numeric());
    let mut numbered: Vec<(Vec<u8>, Option<Value>)> = numbered.collect();
    if numbered.is_empty() {
        numbered.push((b"1".to_vec(), None));
    }
    let widgets = numbered
        .into_iter()
        .map(|(number, instance)| RegisteredWidget {
            id: [base.as_bytes(), b"-", &number].concat(),
            base: base.into(),
            number,
            instance,
        });
    widgets.collect()
}

/// `get_settings()` of the widget `base`, whose numbered entries are its
/// instances; `None` where it would store them, missing or in the old form.
pub fn widget_settings(
    option: &dyn Fn(&str) -> Option<Vec<u8>>,
    base: &str,
) -> Option<Vec<(Key, Value)>> {
    let stored = option(&format!("widget_{base}"))?;
    let settings = match maybe_unserialize(&stored) {
        Maybe::Value(Value::Array(settings)) => settings,
        Maybe::Value(Value::Bool(false)) | Maybe::Invalid(_) => return None,
        _ => Vec::new(),
    };
    let multi = Key::String(b"_multiwidget".to_vec());
    if !settings.is_empty() && !settings.iter().any(|(key, _)| *key == multi) {
        return None;
    }
    Some(settings)
}

/// The markup a widget is wrapped in: a sidebar's, or `the_widget()`'s.
#[derive(Default)]
pub(crate) struct Args {
    pub(crate) before_widget: Vec<u8>,
    pub(crate) after_widget: Vec<u8>,
    pub(crate) before_title: Vec<u8>,
    pub(crate) after_title: Vec<u8>,
}

/// `$args` as the callback of an extension's `widget` takes them, for the
/// widget `id`.
fn own_args(args: &Args, id: &[u8], widget: &hooks::ExtWidget) -> Value {
    display_args(args, Some((id, &widget.name)))
}

fn display_args(args: &Args, widget: Option<(&[u8], &str)>) -> Value {
    let mut given = named(vec![
        ("before_widget", Value::String(args.before_widget.clone())),
        ("after_widget", Value::String(args.after_widget.clone())),
        ("before_title", Value::String(args.before_title.clone())),
        ("after_title", Value::String(args.after_title.clone())),
    ]);
    if let Some((id, name)) = widget {
        put(&mut given, "widget_id", Value::String(id.to_vec()));
        put(&mut given, "widget_name", text_value(name));
    }
    Value::Array(given)
}

/// `$widget_object->id` once `WP_Widget::_register()` registered the class
/// `base`: that of its last stored instance, else of number 1.
fn last_id(site: &dyn crate::site::Site, base: &str) -> Vec<u8> {
    let settings = widget_settings(&|name| site.option(name), base).unwrap_or_default();
    let last = instances(base, settings).pop();
    last.map_or_else(Vec::new, |widget| widget.id)
}

/// What a widget ID in a sidebar prints.
pub(crate) enum Placed {
    /// No widget registers the ID, so `dynamic_sidebar()` skips it.
    Unregistered,
    /// The widget's output.
    Shown(Vec<u8>),
    /// A widget or a `before_widget` this host does not port.
    NotPorted,
}

/// `wp_get_sidebars_widgets()`: each sidebar's widget IDs, without
/// `array_version`, then `sidebars_widgets`.
pub(crate) fn sidebars_widgets(site: &dyn crate::site::Site) -> Vec<(Key, Value)> {
    let stored = option_value(site, "sidebars_widgets");
    let all = stored.as_array().unwrap_or_default().iter().cloned();
    let version = Key::String(b"array_version".to_vec());
    let all = Value::Array(all.filter(|(name, _)| *name != version).collect());
    let filtered = apply_filters_among("sidebars_widgets", all, &[], Vec::new());
    filtered.as_array().unwrap_or_default().to_vec()
}

impl Renderer<'_> {
    /// `render_block_core_legacy_widget()`.
    pub(crate) fn legacy_widget(&mut self, block: &Block) -> Vec<u8> {
        let parsed = block.attrs.as_deref().unwrap_or_default();
        let attributes = prepared("core/legacy-widget", parsed);
        if let Some(id) = attributes.get_str("id").filter(|id| isset(Some(id))) {
            return self.stored_widget(&id.to_php_string());
        }
        let id_base = attributes.get_str("idBase").filter(|id| isset(Some(id)));
        let id_base = id_base.map(Value::to_php_string).unwrap_or_default();
        let own = std::str::from_utf8(&id_base).ok();
        let own = own.and_then(|base| Some((base, hooks::widget_type(base)?)));
        let core = WIDGETS.iter().find(|w| w.id_base.as_bytes() == id_base);
        let classname = match (&own, core) {
            (Some((_, own)), _) => own.class_name.as_str(),
            (None, Some(core)) => core.classname,
            (None, None) => return Vec::new(),
        };
        let encoded = attributes.get_path(&["instance", "encoded"]);
        let hash = attributes.get_path(&["instance", "hash"]);
        let instance = match (encoded, hash) {
            (Some(encoded), Some(hash)) if isset(Some(encoded)) && isset(Some(hash)) => {
                let serialized = base64_decode(&encoded.to_php_string());
                let signed = self.context.site.wp_hash(&serialized);
                let hash = hash.to_php_string();
                if !signed.is_some_and(|signed| hash_equals(signed.as_bytes(), &hash)) {
                    return Vec::new();
                }
                parse_args(unserialize(&serialized).unwrap_or(Value::Bool(false)))
            }
            _ => Value::Array(Vec::new()),
        };
        let args = Args {
            before_widget: format!("<div class=\"widget {classname}\">").into_bytes(),
            after_widget: b"</div>".to_vec(),
            before_title: b"<h2 class=\"widgettitle\">".to_vec(),
            after_title: b"</h2>".to_vec(),
        };
        if let Some((base, own)) = &own {
            let id = last_id(self.context.site, base);
            let args = own_args(&args, &id, own);
            return hooks::render_widget(base, [args, instance]).unwrap_or_default();
        }
        // `the_widget()` numbers its widget -1.
        let shown = core.and_then(|core| self.widget(core, b"-1", &args, &instance));
        shown.unwrap_or_default()
    }

    /// `wp_render_widget()` for a widget stored in a sidebar. A block theme
    /// registers no sidebars, so only the inactive widgets render, bare.
    fn stored_widget(&mut self, id: &[u8]) -> Vec<u8> {
        let site = self.context.site;
        let sidebars = sidebars_widgets(site);
        // `wp_find_widgets_sidebar()`: the first sidebar listing the widget.
        let sidebar = sidebars.iter().find(|(_, ids)| {
            let mut listed = ids.as_array().unwrap_or_default().iter();
            listed.any(|(_, listed)| matches!(listed, Value::String(listed) if listed == id))
        });
        if sidebar.map(|(name, _)| name) != Some(&Key::String(b"wp_inactive_widgets".to_vec())) {
            return Vec::new();
        }
        let found = WIDGETS
            .iter()
            .find_map(|widget| Some((widget, instance(site, widget, id)?)));
        // `display_callback()` skips an instance that is unset or `false`.
        match found {
            Some((widget, instance)) if !matches!(instance, Value::Null | Value::Bool(false)) => {
                let number = id.get(widget.id_base.len() + 1..).unwrap_or_default();
                self.widget(widget, number, &Args::default(), &instance)
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// `display_callback()` of the widget `id` in a sidebar wrapped in
    /// `args`, whose `before_widget` takes the ID and class name.
    pub(crate) fn sidebar_widget(&mut self, id: &[u8], args: &Args) -> Placed {
        let site = self.context.site;
        let split = id.iter().rposition(|&b| b == b'-');
        let base = split.and_then(|at| std::str::from_utf8(id.split_at(at).0).ok());
        // The last registration of a base supplies its callback in PHP, so
        // an extension's registration replaces core's earlier one.
        if base.and_then(hooks::widget_type).is_some() {
            return self.extension_widget(id, args);
        }
        let found = WIDGETS
            .iter()
            .find_map(|widget| Some((widget, instance(site, widget, id)?)));
        let Some((widget, instance)) = found else {
            return self.extension_widget(id, args);
        };
        let id_attr = replace(id, b"\\", b"_");
        let wrapped = sprintf(
            &args.before_widget,
            &[&id_attr, widget.classname.as_bytes()],
        );
        let Some(before_widget) = wrapped else {
            return Placed::NotPorted;
        };
        if matches!(instance, Value::Null | Value::Bool(false)) {
            return Placed::Shown(Vec::new());
        }
        let args = Args {
            before_widget,
            after_widget: args.after_widget.clone(),
            before_title: args.before_title.clone(),
            after_title: args.after_title.clone(),
        };
        let number = id.get(widget.id_base.len() + 1..).unwrap_or_default();
        match self.widget(widget, number, &args, &instance) {
            Some(shown) => Placed::Shown(shown),
            None => Placed::NotPorted,
        }
    }

    /// `display_callback()` of a widget an extension registered with
    /// `register_widget()`, `id` its `{id_base}-{number}`: what its callback
    /// prints for the stored instance. A widget no extension registered, one
    /// with no stored instance and one whose callback did not print text are
    /// skipped, as PHP skips a widget of a plugin that is not active.
    fn extension_widget(&mut self, id: &[u8], args: &Args) -> Placed {
        let split = id.iter().rposition(|&b| b == b'-');
        let base = split.and_then(|at| std::str::from_utf8(id.split_at(at).0).ok());
        let widget = base.and_then(hooks::widget_type);
        let (Some(base), Some(widget)) = (base, widget) else {
            return Placed::Unregistered;
        };
        let Some(instance) = instance_of(self.context.site, base, id) else {
            return Placed::Unregistered;
        };
        let id_attr = replace(id, b"\\", b"_");
        let wrapped = sprintf(
            &args.before_widget,
            &[&id_attr, widget.class_name.as_bytes()],
        );
        let Some(before_widget) = wrapped else {
            return Placed::NotPorted;
        };
        if matches!(instance, Value::Null | Value::Bool(false)) {
            return Placed::Shown(Vec::new());
        }
        let wrapped = Args {
            before_widget,
            after_widget: args.after_widget.clone(),
            before_title: args.before_title.clone(),
            after_title: args.after_title.clone(),
        };
        let wrappers = own_args(&wrapped, id, &widget);
        match hooks::render_widget(base, [wrappers, parse_args(instance)]) {
            Some(printed) => Placed::Shown(printed),
            None => Placed::Unregistered,
        }
    }

    /// The widget's `widget()` output, for the instance `number`; `None` for
    /// one whose output is not ported.
    fn widget(
        &mut self,
        widget: &Widget,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Option<Vec<u8>> {
        match widget.id_base {
            "archives" => self.archives_widget(number, args, instance),
            "categories" => self.categories_widget(number, args, instance),
            "calendar" => Some(self.calendar_widget(args, instance)),
            "recent-posts" => self.recent_posts_widget(args, instance),
            "recent-comments" => self.recent_comments_widget(number, args, instance),
            "tag_cloud" => Some(self.tag_cloud_widget(args, instance)),
            "rss" => Some(self.rss_widget(args, instance)),
            "nav_menu" => self.nav_menu_widget(number, args, instance),
            "pages" => Some(self.pages_widget(args, instance)),
            "search" => Some(self.search_widget(args, instance)),
            "custom_html" => Some(self.custom_html_widget(number, args, instance)),
            "meta" => Some(self.meta_widget(args, instance)),
            "text" => Some(self.text_widget(number, args, instance)),
            "media_image" => Some(self.media_image_widget(number, args, instance)),
            "media_gallery" => Some(self.media_gallery_widget(number, args, instance)),
            "block" => Some(self.block_widget(number, args, instance)),
            // The audio and video players of the media widgets.
            _ => None,
        }
    }

    /// `WP_Widget_Archives::widget()`: the monthly archives as a list, or
    /// as a dropdown that goes to the one picked.
    fn archives_widget(&self, number: &[u8], args: &Args, instance: &Value) -> Option<Vec<u8>> {
        let title = widget_title(instance, b"Archives", "archives");
        let dropdown = checked(instance, "dropdown");
        let html5 = !dropdown && self.html5_navigation();
        let (archive, echo) = self.filtered_archives(
            b"monthly",
            checked(instance, "count"),
            dropdown,
            Some(instance),
        );
        // Without `echo` the list is returned and nothing prints it.
        let links = if echo {
            self.archive_links_with(&archive)?
        } else {
            Vec::new()
        };
        let body = if dropdown {
            let id = Value::String([b"archives-dropdown-", number].concat());
            let label = match archive.kind.as_slice() {
                b"yearly" => "Year",
                b"monthly" => "Month",
                b"daily" => "Day",
                b"weekly" => "Week",
                _ => "Post",
            };
            let attr = esc_attr(&id.to_php_string()).into_bytes();
            [
                &b"\t\t<label class=\"screen-reader-text\" for=\""[..],
                &attr,
                b"\">",
                &title,
                b"</label>\n\t\t<select id=\"",
                &attr,
                b"\" name=\"archive-dropdown\">\n\t\t\t\n\t\t\t<option value=\"\">Select ",
                label.as_bytes(),
                b"</option>\n\t\t\t",
                &links,
                b"\n\t\t</select>\n\n\t\t\t",
                &dropdown_script(
                    "\t\t\tif ( dropdown.value ) {\n\t\t\t\tdocument.location.href = dropdown.value;\n\t\t\t}\n",
                    &id,
                    "WP_Widget_Archives",
                ),
            ]
            .concat()
        } else {
            let list = [
                b"\n\t\t\t<ul>\n\t\t\t\t",
                &links[..],
                b"\t\t\t</ul>\n\n\t\t\t",
            ];
            Self::wrap_navigation(html5, (&title, "Archives"), list.concat())
        };
        Some(
            [
                &args.before_widget[..],
                &titled(args, &title),
                &body,
                &args.after_widget,
            ]
            .concat(),
        )
    }

    /// `WP_Widget_Categories::widget()`: the categories by name as a list,
    /// or as a dropdown that submits the one picked. The first dropdown of
    /// a request is `cat`, after the query var it sets.
    fn categories_widget(
        &mut self,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Option<Vec<u8>> {
        let site = self.context.site;
        let title = widget_title(instance, b"Categories", "categories");
        let dropdown = checked(instance, "dropdown");
        let html5 = !dropdown && self.html5_navigation();
        let id = dropdown.then(|| {
            Value::String(
                if std::mem::replace(&mut self.categories_dropdown_used, true) {
                    [b"categories-dropdown-", number].concat()
                } else {
                    b"cat".to_vec()
                },
            )
        });
        let filtered = queries::categories(instance, id.as_ref());
        let flag = |name, default| filtered.get_str(name).map_or(default, |v| !v.is_empty());
        let count = flag("show_count", checked(instance, "count"));
        let hierarchical = flag("hierarchical", checked(instance, "hierarchical"));
        let listing = terms(
            site,
            "category",
            hierarchical,
            flag("hide_empty", true),
            false,
            count,
        );
        let body = if let Some(id) = id {
            // `is_category() ? get_query_var( 'cat' ) : 0`: a category
            // archive always has its term, whose ID `cat` then holds.
            let selected = match &self.context.request.archive {
                Some(Archive::Term(Taxonomy::Category, Some(term))) => {
                    term.id.to_string().into_bytes()
                }
                _ => b"0".to_vec(),
            };
            let term_id = |term: &Term| term.id.to_string().into_bytes();
            let selected = filtered
                .get_str("selected")
                .map_or(selected, Value::to_php_string);
            let id_text = id.to_php_string();
            let select_id = filtered.get_str("id").unwrap_or(&id).to_php_string();
            let name = filtered
                .get_str("name")
                .map_or_else(|| "cat".into(), |v| esc_attr(&v.to_php_string()));
            let none = filtered.get_str("show_option_none").map_or_else(
                || "Select Category".into(),
                |v| esc_html(&v.to_php_string()),
            );
            let select = dropdown_select(
                &String::from_utf8_lossy(&select_id),
                &name,
                &none,
                &listing,
                count,
                &term_id,
                &selected,
            );
            [
                &b"<form action=\""[..],
                &esc_url(&site.home_url()),
                b"\" method=\"get\"><label class=\"screen-reader-text\" for=\"",
                esc_attr(&id_text).as_bytes(),
                b"\">",
                &title,
                b"</label>",
                &select,
                b"\n</form>",
                &dropdown_script(
                    "\t\t\tif ( dropdown.value && parseInt( dropdown.value ) > 0 && dropdown instanceof HTMLSelectElement ) {\n\t\t\t\tdropdown.parentElement.submit();\n\t\t\t}\n",
                    &id,
                    "WP_Widget_Categories",
                ),
            ]
            .concat()
        } else {
            let args = || match &filtered {
                Value::Null => queries::category_args(instance, None),
                args => args.clone(),
            };
            let items = self.category_list("category", "No categories", &listing, count, &args);
            let list = [
                &b"\n\t\t\t<ul>\n\t\t\t\t"[..],
                &items,
                b"\t\t\t</ul>\n\n\t\t\t",
            ];
            Self::wrap_navigation(html5, (&title, "Categories"), list.concat())
        };
        Some(
            [
                &args.before_widget[..],
                &titled(args, &title),
                &body,
                &args.after_widget,
            ]
            .concat(),
        )
    }

    /// `WP_Widget_Calendar::widget()`: the request's month in a wrapper
    /// that only the first calendar widget of a request names.
    fn calendar_widget(&mut self, args: &Args, instance: &Value) -> Vec<u8> {
        let title = widget_title(instance, b"", "calendar");
        let wrap = if std::mem::replace(&mut self.calendar_widget_shown, true) {
            &b"<div class=\"calendar_wrap\">"[..]
        } else {
            b"<div id=\"calendar_wrap\" class=\"calendar_wrap\">"
        };
        [
            &args.before_widget[..],
            &titled(args, &title),
            wrap,
            request_calendar(&self.context).as_bytes(),
            b"</div>",
            &args.after_widget,
        ]
        .concat()
    }

    /// `WP_Widget_Recent_Posts::widget()`: the newest published posts,
    /// sticky or not, five unless the instance asks for another number;
    /// nothing at all without one.
    fn recent_posts_widget(&self, args: &Args, instance: &Value) -> Option<Vec<u8>> {
        let title = widget_title(instance, b"Recent Posts", "recent-posts");
        let context = &self.context;
        let site = context.site;
        let posts = queries::posts(site, instance);
        if posts.is_empty() {
            return Some(Vec::new());
        }
        let date_format =
            String::from_utf8_lossy(&site.option("date_format").unwrap_or_default()).into_owned();
        let mut items = Vec::new();
        for post in &posts {
            let title = listed_title(post);
            let current = if context.request.queried_object_id == post.id {
                &b" aria-current=\"page\""[..]
            } else {
                b""
            };
            items.extend_from_slice(b"\t\t\t\t\t\t\t\t\t\t\t<li>\n\t\t\t\t\t<a href=\"");
            items.extend_from_slice(&esc_url(&permalinks::permalink(site, post)));
            items.extend_from_slice(b"\"");
            items.extend_from_slice(current);
            items.extend_from_slice(b">");
            items.extend_from_slice(&title);
            items.extend_from_slice(b"</a>\n");
            if checked(instance, "show_date") {
                let shown = date::format(&date_format, &post.date, context.zone());
                items.extend(
                    format!("\t\t\t\t\t\t\t\t\t\t\t<span class=\"post-date\">{shown}</span>\n")
                        .into_bytes(),
                );
            }
            items.extend_from_slice(b"\t\t\t\t\t\t\t\t\t</li>\n");
        }
        let list = [&b"\n\t\t<ul>\n"[..], &items, b"\t\t\t\t\t</ul>\n\n\t\t"];
        Some(
            [
                &b"\n\t\t"[..],
                &args.before_widget,
                b"\n\t\t",
                &titled(args, &title),
                &self.navigation_list((&title, "Recent Posts"), list.concat()),
                &args.after_widget,
            ]
            .concat(),
        )
    }

    /// `WP_Widget_Recent_Comments::widget()`: the newest approved comments
    /// on published posts, five unless `number` asks otherwise, the first
    /// list of a request as `#recentcomments`.
    fn recent_comments_widget(
        &mut self,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Option<Vec<u8>> {
        let title = widget_title(instance, b"Recent Comments", "recent-comments");
        let comments = self
            .context
            .site
            .recent_comments(queries::comments(instance));
        let id = if std::mem::replace(&mut self.recent_comments_shown, true) {
            [&b"recentcomments-"[..], number].concat()
        } else {
            b"recentcomments".to_vec()
        };
        let context = &self.context;
        let mut items = Vec::new();
        for comment in comments {
            let title = context
                .site
                .post(comment.post_id)
                .map(|post| the_title(&post))
                .unwrap_or_default();
            items.extend_from_slice(
                b"<li class=\"recentcomments\"><span class=\"comment-author-link\">",
            );
            items.extend(comment_author_link(context, &comment));
            items.extend_from_slice(b"</span> on <a href=\"");
            items.extend(esc_url(&comment_link(context, &comment)));
            items.extend_from_slice(b"\">");
            items.extend(title);
            items.extend_from_slice(b"</a></li>");
        }
        let id = esc_attr(&id);
        let list = [&b"<ul id=\""[..], id.as_bytes(), b"\">", &items, b"</ul>"];
        Some(
            [
                &args.before_widget[..],
                &titled(args, &title),
                &self.navigation_list((&title, "Recent Comments"), list.concat()),
                &args.after_widget,
            ]
            .concat(),
        )
    }

    /// `WP_Widget_Tag_Cloud::widget()`: the cloud of the instance's
    /// taxonomy when it is registered, else of tags, titled with the
    /// taxonomy's label by default; nothing without terms.
    fn tag_cloud_widget(&self, args: &Args, instance: &Value) -> Vec<u8> {
        let chosen = instance
            .get_str("taxonomy")
            .filter(|taxonomy| !taxonomy.is_empty())
            .map(Value::to_php_string);
        let (taxonomy, label) = TAXONOMIES
            .into_iter()
            .find(|(name, _)| chosen.as_deref() == Some(name.as_bytes()))
            .unwrap_or(("post_tag", "Tags"));
        let (mut taxonomy, mut smallest, mut largest) = (taxonomy, b"8".to_vec(), b"22".to_vec());
        let (mut number, mut show_count) = (45, checked(instance, "count"));
        if hooks::has_filter("widget_tag_cloud_args") {
            let key = |name: &str| Key::String(name.as_bytes().to_vec());
            let given = Value::Array(vec![
                (key("taxonomy"), Value::String(taxonomy.as_bytes().to_vec())),
                (key("echo"), Value::Bool(false)),
                (key("show_count"), Value::Bool(show_count)),
            ]);
            let answer = hooks::apply_filters("widget_tag_cloud_args", given, &[instance]);
            // `wp_tag_cloud()` reads these of its arguments; the others it
            // accepts are not.
            if let Value::Array(entries) = &answer {
                let named = |name| {
                    entries
                        .iter()
                        .find(|(k, _)| *k == key(name))
                        .map(|(_, v)| v)
                };
                if let Some(chosen) = named("taxonomy").map(Value::to_php_string) {
                    taxonomy = TAXONOMIES
                        .into_iter()
                        .map(|(name, _)| name)
                        .find(|name| name.as_bytes() == chosen)
                        .unwrap_or("");
                }
                show_count = named("show_count").is_some_and(|value| !value.is_empty());
                if let Some(value) = named("smallest") {
                    smallest = value.to_php_string();
                }
                if let Some(value) = named("largest") {
                    largest = value.to_php_string();
                }
                if let Some(value) = named("number") {
                    number = hyscribe_phpser::absint(value);
                }
            }
        }
        let cloud = wp_tag_cloud(
            &self.context,
            taxonomy,
            &smallest,
            &largest,
            number,
            show_count,
        );
        if cloud.is_empty() {
            return Vec::new();
        }
        let title = widget_title(instance, label.as_bytes(), "tag_cloud");
        let list = [&b"<div class=\"tagcloud\">"[..], &cloud, b"</div>\n"];
        [
            &args.before_widget[..],
            &titled(args, &title),
            &self.navigation_list((&title, label), list.concat()),
            &args.after_widget,
        ]
        .concat()
    }

    /// `WP_Widget_Pages::widget()`: the published pages, by menu order and
    /// title unless the instance sorts otherwise, less those it excludes;
    /// nothing without pages.
    fn pages_widget(&self, args: &Args, instance: &Value) -> Vec<u8> {
        let title = widget_title(instance, b"Pages", "pages");
        let (list, echo) = self.widget_pages(instance);
        // `wp_list_pages()` with `echo` prints the list before the widget does.
        let mut out = if echo { list.clone() } else { Vec::new() };
        if list.is_empty() {
            return out;
        }
        let list = [
            &b"\n\t\t\t<ul>\n\t\t\t\t"[..],
            &list,
            b"\t\t\t</ul>\n\n\t\t\t",
        ];
        out.extend(
            [
                &args.before_widget[..],
                &titled(args, &title),
                &self.navigation_list((&title, "Pages"), list.concat()),
                &args.after_widget,
            ]
            .concat(),
        );
        out
    }

    /// `current_theme_supports( 'html5', $kind )`.
    fn html5(&self, kind: &str) -> bool {
        let mut own = self.context.theme.registered("html5").iter();
        self.context.site.html5_supports(kind)
            || own.any(|(_, own)| own.to_php_string() == kind.as_bytes())
    }

    /// `WP_Widget_Search::widget()`.
    fn search_widget(&mut self, args: &Args, instance: &Value) -> Vec<u8> {
        let title = widget_title(instance, b"", "search");
        let home = [&self.context.site.home_url()[..], b"/"].concat();
        let html5 = self.html5("search-form");
        let form = search_form(html5, "", &home, &self.context.request.search_query);
        [
            &args.before_widget[..],
            &titled(args, &title),
            form.as_bytes(),
            &args.after_widget,
        ]
        .concat()
    }
}

/// An option as `get_option()` unserializes it, `null` when unset.
fn option_value(site: &dyn crate::site::Site, name: &str) -> Value {
    let stored = site.option(name).unwrap_or_default();
    match maybe_unserialize(&stored) {
        Maybe::Value(value) => value,
        _ => Value::Null,
    }
}

/// The wrapper class `WP_Widget_Block` gives content whose first block is
/// each of these; any other has `widget_block` alone.
const BLOCK_WIDGET_CLASSES: [(&str, &str); 14] = [
    ("core/paragraph", "widget_block widget_text"),
    ("core/calendar", "widget_block widget_calendar"),
    ("core/search", "widget_block widget_search"),
    ("core/html", "widget_block widget_custom_html"),
    ("core/archives", "widget_block widget_archive"),
    ("core/latest-posts", "widget_block widget_recent_entries"),
    (
        "core/latest-comments",
        "widget_block widget_recent_comments",
    ),
    ("core/tag-cloud", "widget_block widget_tag_cloud"),
    ("core/categories", "widget_block widget_categories"),
    ("core/audio", "widget_block widget_media_audio"),
    ("core/video", "widget_block widget_media_video"),
    ("core/image", "widget_block widget_media_image"),
    ("core/gallery", "widget_block widget_media_gallery"),
    ("core/rss", "widget_block widget_rss"),
];

/// `WP_Widget_Block::get_dynamic_classname()`: by the content's first
/// block, which is no block when the content starts with anything else.
fn block_widget_class(content: &[u8]) -> String {
    let blocks = parse_blocks(content);
    let first = blocks.first().and_then(|block| block.name.as_deref());
    let class = BLOCK_WIDGET_CLASSES
        .iter()
        .find(|(name, _)| first == Some(*name))
        .map_or("widget_block", |(_, class)| class);
    if !hooks::has_filter("widget_block_dynamic_classname") {
        return class.into();
    }
    let name = first.map_or(Value::Null, text_value);
    // PHP prints the answer as it is; an extension's answer is escaped here.
    esc_attr(&hooks::apply_filters(
        "widget_block_dynamic_classname",
        class.as_bytes().to_vec(),
        &[&name],
    ))
}

/// A PHP string of `text`.
fn text_value(text: &str) -> Value {
    Value::String(text.into())
}

/// The `$widget` argument of a widget filter: its `id_base` and `number`.
fn widget_object(base: &str, number: &[u8]) -> Value {
    Value::Array(named(vec![
        ("id_base", text_value(base)),
        (
            "number",
            Value::Int(Value::String(number.to_vec()).to_int()),
        ),
    ]))
}

fn with_defaults(defaults: Vec<(&str, Value)>, instance: &Value) -> Value {
    Value::Array(array_merge(
        named(defaults),
        instance.as_array().unwrap_or_default().to_vec(),
    ))
}

/// `apply_filters( $hook, $value, ...)` over core's callbacks at `priorities`,
/// run by `stage` before an extension's at the same priority; nothing
/// is built for `args` while no extension is on the hook.
fn widget_filter(
    hook: &str,
    value: Vec<u8>,
    args: impl FnOnce() -> Vec<Value>,
    priorities: &[i32],
    mut stage: impl FnMut(i32, Vec<u8>) -> Vec<u8>,
) -> Vec<u8> {
    let mut remaining = priorities.iter().copied().peekable();
    hooks::apply_filters_core_with(hook, value, args, &mut |upto, mut text| {
        while let Some(priority) = remaining.next_if(|p| upto.is_none_or(|end| *p <= end)) {
            text = stage(priority, text);
        }
        text
    })
}

impl Renderer<'_> {
    /// `WP_Widget_Block::widget()`: the instance through `wp_parse_args()`,
    /// its content through the `widget_block_content` filters (`WP_Embed` at
    /// 8, `do_blocks()` at 9, `do_shortcode()` at 11 and
    /// `wp_filter_content_tags()` at 12), in the wrapper with the class of
    /// its first block. A `content` that is an array, which `parse_blocks()`
    /// refuses with a `TypeError`, renders as `Array`.
    fn block_widget(&mut self, number: &[u8], args: &Args, instance: &Value) -> Vec<u8> {
        let instance = parse_args(instance.clone());
        let content = instance
            .get_str("content")
            .map(Value::to_php_string)
            .unwrap_or_default();
        let class = block_widget_class(&content);
        let outer = std::mem::replace(&mut self.context.loading.in_widget_block_content, true);
        let html = widget_filter(
            "widget_block_content",
            content,
            || {
                vec![
                    with_defaults(vec![("content", text_value(""))], &instance),
                    widget_object("block", number),
                ]
            },
            &[8, 9, 11, 12],
            |priority, text| match priority {
                8 => self.embeds(&text),
                9 => self.render_top_level(&text),
                11 => self.do_shortcode(&text),
                _ => filter_content_tags(
                    self.context.site,
                    &self.context.loading,
                    &text,
                    Filter::WidgetBlock,
                ),
            },
        );
        self.context.loading.in_widget_block_content = outer;
        [
            &replace(&args.before_widget, b"widget_block", class.as_bytes())[..],
            &html,
            &args.after_widget,
        ]
        .concat()
    }

    /// The `widget_text_content` filters: `the_content`'s without
    /// `do_blocks()` and `prepend_attachment()`, `wpautop()` and
    /// `shortcode_unautop()` at 10, `do_shortcode()` at 11, and
    /// `wp_filter_content_tags()` in their own context, after `WP_Embed`'s
    /// `[embed]` and autoembed at 8.
    fn widget_text_content(&mut self, text: Vec<u8>, args: impl FnOnce() -> Vec<Value>) -> Vec<u8> {
        let site = self.context.site;
        let outer = std::mem::replace(&mut self.context.loading.in_widget_text_content, true);
        let filtered = widget_filter(
            "widget_text_content",
            text,
            args,
            &[8, 10, 11, 12, 20],
            |priority, text| match priority {
                8 => self.embeds(&text),
                10 => {
                    let registered = Tags::now();
                    let tags = registered.all();
                    let text = wpautop(&wptexturize(&text, &tags), true);
                    replace_insecure_home_url(site, &shortcode_unautop(&text, &tags))
                }
                11 => self.do_shortcode(&capital_p_dangit(&text)),
                12 => filter_content_tags(site, &self.context.loading, &text, Filter::WidgetText),
                _ => site_smilies(site, &text),
            },
        );
        self.context.loading.in_widget_text_content = outer;
        filtered
    }

    /// The `widget_text` filters: `balanceTags()` at 10.
    fn widget_text(&self, text: Vec<u8>, args: impl FnOnce() -> Vec<Value>) -> Vec<u8> {
        widget_filter("widget_text", text, args, &[10], |_, text| {
            self.balance_tags(&text)
        })
    }

    /// `WP_Widget_Custom_HTML::widget()`: the title through `widget_title`,
    /// the content through `widget_text` as a simulated Text widget's
    /// instance and then `widget_custom_html_content`, handed the instance
    /// as `array_merge()` of the widget's defaults and its settings, and the
    /// widget as an array of its `id_base` and `number` (`-1` for a widget no
    /// instance is saved for).
    fn custom_html_widget(&mut self, number: &[u8], args: &Args, instance: &Value) -> Vec<u8> {
        let merged = || {
            with_defaults(
                vec![("title", text_value("")), ("content", text_value(""))],
                instance,
            )
        };
        let title = instance
            .get_str("title")
            .map(Value::to_php_string)
            .unwrap_or_default();
        let content = instance
            .get_str("content")
            .map(Value::to_php_string)
            .unwrap_or_default();
        let mut global = self.global();
        global.post = self
            .context
            .request
            .singular
            .then_some(self.context.request.queried_object_id);
        // The Text widget's guard: an archive's `[gallery]` lists no unattached media.
        let archive = std::mem::replace(
            &mut self.in_archive_text_widget,
            !self.context.request.singular,
        );
        let (title, content) = crate::global::publishing(global, || {
            let title = title_filter(title, || vec![merged(), text_value("custom_html")]);
            let widget = || widget_object("custom_html", number);
            let content = self.widget_text(content, || {
                let mut simulated = merged().as_array().unwrap_or_default().to_vec();
                simulated.retain(|(key, _)| *key != Key::String(b"content".to_vec()));
                let text = instance
                    .get_str("content")
                    .filter(|v| **v != Value::Null)
                    .cloned()
                    .unwrap_or_else(|| text_value(""));
                put(&mut simulated, "text", text);
                put(&mut simulated, "filter", Value::Bool(false));
                put(&mut simulated, "visual", Value::Bool(false));
                vec![Value::Array(simulated), widget()]
            });
            let content = hooks::apply_filters_among_with(
                "widget_custom_html_content",
                Value::String(content),
                || vec![merged(), widget()],
                Vec::new(),
            );
            (title, content.to_php_string())
        });
        self.in_archive_text_widget = archive;
        [
            &with_text_class(&args.before_widget)[..],
            &titled(args, &title),
            b"<div class=\"textwidget custom-html-widget\">",
            &content,
            b"</div>",
            &args.after_widget,
        ]
        .concat()
    }

    /// `WP_Widget_Meta::widget()`.
    fn meta_widget(&self, args: &Args, instance: &Value) -> Vec<u8> {
        let site = self.context.site;
        let title = widget_title(instance, b"Meta", "meta");
        let html5 = self.html5_navigation();
        let (register, _) = register_link(site, &[]);
        let (login, _) = loginout(site, &[]);
        let feed = |name| esc_url(&permalinks::feed_link(site, name));
        let powered = hooks::apply_filters(
            "widget_meta_poweredby",
            br#"<li><a href="https://wordpress.org/">WordPress.org</a></li>"#.to_vec(),
            &[instance],
        );
        let wp_meta = do_action_printing("wp_meta", &[], Vec::new());
        let list = [
            &b"\n\t\t<ul>\n\t\t\t"[..],
            &register,
            b"\t\t\t<li>",
            &login,
            b"</li>\n\t\t\t<li><a href=\"",
            &feed("rss2"),
            b"\">Entries feed</a></li>\n\t\t\t<li><a href=\"",
            &feed("comments_rss2"),
            b"\">Comments feed</a></li>\n\n\t\t\t",
            &powered,
            &wp_meta,
            b"\n\t\t</ul>\n\n\t\t",
        ];
        [
            &args.before_widget[..],
            &titled(args, &title),
            &Self::wrap_navigation(html5, (&title, "Meta"), list.concat()),
            &args.after_widget,
        ]
        .concat()
    }

    /// `WP_Widget_Text::widget()`: a visual widget's text gets the
    /// `widget_text_content` filters, a legacy one `wpautop()` when it asks
    /// for it, then `shortcode_unautop()` and `do_shortcode()`, with the
    /// global post the queried object on a singular page and none elsewhere.
    fn text_widget(&mut self, number: &[u8], args: &Args, instance: &Value) -> Vec<u8> {
        let title = widget_title(instance, b"", "text");
        let filter = checked(instance, "filter");
        let visual = checked(instance, "visual") && filter
            || matches!(instance.get_str("filter"), Some(Value::String(s)) if s == b"content");
        let given = || {
            let settings = if visual {
                // A visual widget has the array its flags were read from.
                let mut entries = instance.as_array().unwrap_or_default().to_vec();
                put(&mut entries, "filter", Value::Bool(true));
                put(&mut entries, "visual", Value::Bool(true));
                Value::Array(entries)
            } else {
                instance.clone()
            };
            vec![settings, widget_object("text", number)]
        };
        let text = instance.get_str("text").filter(|text| !text.is_empty());
        let text = text.map(Value::to_php_string).unwrap_or_default();
        let request = self.context.request;
        let queried = request.singular.then_some(request.queried_object_id);
        let outer = std::mem::replace(&mut self.context.post_id, queried);
        let archive = std::mem::replace(&mut self.in_archive_text_widget, !request.singular);
        let text = crate::global::publishing(self.global(), || {
            let text = self.widget_text(text, given);
            if visual {
                return self.widget_text_content(text, given);
            }
            let text = if filter {
                shortcode_unautop(&wpautop(&text, true), &Tags::now().all())
            } else {
                text
            };
            self.do_shortcode(&text)
        });
        self.in_archive_text_widget = archive;
        self.context.post_id = outer;
        [
            &args.before_widget[..],
            &titled(args, &title),
            b"\t\t\t<div class=\"textwidget\">",
            &fit_videos(&text),
            b"</div>\n\t\t",
            &args.after_widget,
        ]
        .concat()
    }

    /// `balanceTags()`: balanced only with the `use_balanceTags` option.
    fn balance_tags(&self, text: &[u8]) -> Vec<u8> {
        let option = self
            .context
            .site
            .option("use_balanceTags")
            .unwrap_or_default();
        if Value::String(option).to_int() == 1 {
            force_balance_tags(text)
        } else {
            text.to_vec()
        }
    }
}

/// The custom HTML widget's `widget_text` class, after each ` class="`.
fn with_text_class(before_widget: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, &byte) in before_widget.iter().enumerate() {
        out.push(byte);
        let head = before_widget.get(..=i).unwrap_or_default();
        let opened = matches!(
            head.get(head.len().saturating_sub(8)..),
            Some([space, b'c', b'l', b'a', b's', b's', b'=', b'"' | b'\''])
                if is_pcre_space(*space)
        );
        if opened {
            out.extend_from_slice(b"widget_text ");
        }
    }
    out
}

/// `inject_video_max_width_style()` on each `video`, `iframe`, `object`
/// or `embed` tag: no `width` or `height` attribute, and `100%` widths.
fn fit_videos(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = text
        .get(at..)
        .and_then(|rest| rest.iter().position(|&b| b == b'<'))
    {
        let start = at + start;
        let tag = text.get(start..).unwrap_or_default();
        let named = [&b"video"[..], b"iframe", b"object", b"embed"]
            .iter()
            .find_map(|name| {
                let after = tag.get(1..=name.len())?;
                (after.eq_ignore_ascii_case(name)
                    && tag.get(name.len() + 1).is_some_and(|b| is_pcre_space(*b)))
                .then_some(name.len())
            });
        let end = named.and_then(|_| tag.iter().position(|&b| b == b'>'));
        let Some(end) = end else {
            out.extend_from_slice(text.get(at..=start).unwrap_or_default());
            at = start + 1;
            continue;
        };
        out.extend_from_slice(text.get(at..start).unwrap_or_default());
        let fitted = without_attribute(tag.get(..=end).unwrap_or_default(), b"height");
        out.extend(full_width(&without_attribute(&fitted, b"width")));
        at = start + end + 1;
    }
    out.extend_from_slice(text.get(at..).unwrap_or_default());
    out
}

/// `preg_replace( '/\sNAME="\d+"/', '', $tag )`.
fn without_attribute(tag: &[u8], name: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(rest) = tag.get(at..).filter(|rest| !rest.is_empty()) {
        let value = rest
            .get(1..)
            .filter(|_| rest.first().is_some_and(|b| is_pcre_space(*b)))
            .and_then(|r| r.strip_prefix(name))
            .and_then(|r| r.strip_prefix(b"=\""));
        let digits = value.map_or(0, |v| v.iter().take_while(|b| b.is_ascii_digit()).count());
        if let Some(value) = value.filter(|v| digits > 0 && v.get(digits) == Some(&b'"')) {
            at = tag.len() - value.len() + digits + 1;
            continue;
        }
        out.extend(rest.first());
        at += 1;
    }
    out
}

/// `preg_replace( '/(?<=width:)\s*\d+px(?=;?)/', '100%', $tag )`.
fn full_width(tag: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(rest) = tag.get(at..).filter(|rest| !rest.is_empty()) {
        if out.ends_with(b"width:") {
            let space = rest.iter().take_while(|b| is_pcre_space(**b)).count();
            let digits = rest
                .get(space..)
                .unwrap_or_default()
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if digits > 0 && rest.get(space + digits..space + digits + 2) == Some(b"px") {
                out.extend_from_slice(b"100%");
                at += space + digits + 2;
                continue;
            }
        }
        out.extend(rest.first());
        at += 1;
    }
    out
}

/// The stored instance `id` names, from `get_settings()`, if it is registered.
fn instance(site: &dyn crate::site::Site, widget: &Widget, id: &[u8]) -> Option<Value> {
    instance_of(site, widget.id_base, id)
}

/// The stored instance of the widget `id` of class `id_base`.
fn instance_of(site: &dyn crate::site::Site, id_base: &str, id: &[u8]) -> Option<Value> {
    let settings = option_value(site, &format!("widget_{id_base}"));
    let numbered = |key: &Key| match key {
        Key::Int(_) => true,
        Key::String(number) => Value::String(number.clone()).is_numeric(),
    };
    settings
        .as_array()
        .unwrap_or_default()
        .iter()
        .find(|(key, _)| {
            numbered(key) && [id_base.as_bytes(), b"-", &key.to_php_string()].concat() == id
        })
        .map(|(_, instance)| instance.clone())
}

/// `wp_parse_args()` of an unserialized instance.
fn parse_args(instance: Value) -> Value {
    match instance {
        Value::Array(_) => instance,
        Value::Object { properties, .. } => Value::Array(properties),
        other => parse_str(&other.to_php_string()),
    }
}

/// The `title` instance setting, or the widget's `default` when it is
/// `empty()`, through the `widget_title` filters.
fn widget_title(instance: &Value, default: &[u8], base: &str) -> Vec<u8> {
    let title = instance.get_str("title").filter(|title| !title.is_empty());
    filtered_title(
        title.map_or_else(|| default.to_vec(), Value::to_php_string),
        instance,
        base,
    )
}

fn filtered_title(title: Vec<u8>, instance: &Value, base: &str) -> Vec<u8> {
    title_filter(title, || vec![instance.clone(), text_value(base)])
}

/// `apply_filters( 'widget_title', $title, ... )` as core's callbacks leave it.
fn title_filter(title: Vec<u8>, args: impl FnOnce() -> Vec<Value>) -> Vec<u8> {
    widget_filter("widget_title", title, args, &[10], |_, title| {
        esc_html(&convert_chars(&wptexturize(&title, &CORE_SHORTCODE_TAGS))).into_bytes()
    })
}

/// A classic widget's inline dropdown script, as `wp_print_inline_script_tag()`
/// prints it: `change` is what picking an option does, `id` the select's,
/// and the source URL names `class`'s `widget()`.
fn dropdown_script(change: &str, id: &Value, class: &str) -> Vec<u8> {
    [
        b"<script>\n",
        SCRIPT_START.as_bytes(),
        change.as_bytes(),
        SCRIPT_END.as_bytes(),
        &json_hex_tag(id),
        format!(" );\n\n//# sourceURL={class}%3A%3Awidget\n</script>\n").as_bytes(),
    ]
    .concat()
}

/// `! empty( $instance[ $name ] )`.
fn checked(instance: &Value, name: &str) -> bool {
    instance
        .get_str(name)
        .is_some_and(|value| !value.is_empty())
}

/// How many entries a recent posts or comments widget lists: its `number`
/// through `absint()`, five for none.
fn listed(instance: &Value) -> u64 {
    match instance
        .get_str("number")
        .filter(|number| !number.is_empty())
        .map_or(0, hyscribe_phpser::absint)
    {
        0 => 5,
        n => n,
    }
}

/// The title in the sidebar's title markup, if there is one.
fn titled(args: &Args, title: &[u8]) -> Vec<u8> {
    if is_empty_string(title) {
        return Vec::new();
    }
    [&args.before_title[..], title, &args.after_title].concat()
}

mod feeds;
pub(crate) mod media;
mod queries;
pub use media::{IMAGE_SIZES, media_schema};

#[cfg(test)]
mod tests;
