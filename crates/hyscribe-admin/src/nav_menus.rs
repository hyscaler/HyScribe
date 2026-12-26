// SPDX-License-Identifier: AGPL-3.0-or-later

//! Appearance > Menus, `nav-menus.php`: the menu being edited, the boxes
//! its items are added from and the locations of the theme's menus, with
//! what `admin-ajax.php` prints of them. Extensions' post types and
//! taxonomies have no box.

use hyscribe_kses::{esc_attr, esc_html, esc_textarea, esc_url, strip_tags};
use hyscribe_model::hooks::{do_action_printing, has_action};
use hyscribe_model::{OrderBy, Post, PostQuery, Term, TermFilter, TermOrder, TermQuery};
use hyscribe_phpser::{
    Key, Maybe, Value, absint, add_query_arg, addslashes, is_empty_string, json_decode,
    json_encode, lookup, maybe_unserialize, remove_query_arg, stripslashes, wp_array_set,
};
use hyscribe_render::formatting::{CORE_SHORTCODE_TAGS, wptexturize};
use hyscribe_render::kses::wp_kses_data;
use hyscribe_render::post::{POST_FORMATS, admin_title};
use hyscribe_render::site::{NavMenuItem, PreviewedItem};
use hyscribe_render::{
    nav_menu_item_fields, post_type_label, search_count, search_terms, taxonomy_label,
    wp_trim_words,
};

use crate::actions::Asked;
use crate::admin_bar::{BarSite, html_excerpt};
use crate::dashboard::{Widget, box_options, listed, postbox_labels};
use crate::list_table::{checked, column_label, fill, selected, wp_nonce_field};
use crate::menu::Screen;
use crate::page::{Extras, HelpTab, Page, Request, admin_notice, admin_page_with, text as value};
use crate::posts::{Answer, PostsSite, hidden_columns, post_states, post_states_html};
use crate::terms::TermsSite;
use crate::text;
use crate::widgets::WidgetsSite;

mod checklist;
pub mod customize;
mod walk;

use checklist::{Boxes, boxes};
pub use checklist::{metabox, quick_search};
use walk::{Step, walk};

const SCREEN: &str = include_str!("nav_menus/screen.html");
const LOCATIONS: &str = include_str!("nav_menus/locations.html");
const LOCATION_ROW: &str = include_str!("nav_menus/location-row.html");
const LOCATION_OPTION: &str = include_str!("nav_menus/location-option.html");
const EDIT: &str = include_str!("nav_menus/edit.html");
const CHOICE: &str = include_str!("nav_menus/menu-choice.html");
const PLACE: &str = include_str!("nav_menus/theme-location.html");
const ITEM: &str = include_str!("nav_menus/item.html");
const DATA: &str = include_str!("nav_menus/data.json");
const OVERVIEW: &str = include_str!("nav_menus/help-overview.html");
/// The help tabs after the overview.
const HELP: [(&str, &str, &str); 2] = [
    (
        "menu-management",
        "Menu Management",
        include_str!("nav_menus/help-menu-management.html"),
    ),
    (
        "editing-menus",
        "Editing Menus",
        include_str!("nav_menus/help-editing-menus.html"),
    ),
];
const HELP_LOCATIONS: &str = include_str!("nav_menus/help-locations-overview.html");
const HELP_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/appearance-menus-screen/\">Documentation on Menus</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";
const FILE: &str = "nav-menus.php";
/// The columns `wp_nav_menu_manage_columns()` lets the user show.
const COLUMNS: [(&str, &str); 5] = [
    ("link-target", "Link Target"),
    ("title-attribute", "Title Attribute"),
    ("css-classes", "CSS Classes"),
    ("xfn", "Link Relationship (XFN)"),
    ("description", "Description"),
];
/// The columns hidden for a user who never chose, in the order stored.
const HIDDEN_COLUMNS: [&str; 5] = [
    "link-target",
    "css-classes",
    "xfn",
    "description",
    "title-attribute",
];

/// What the Menus screen asks of the site.
pub trait MenusSite: WidgetsSite + TermsSite {
    /// `get_registered_nav_menus()`: each location with its description.
    fn registered_menus(&self) -> Vec<(String, String)>;
    /// `terms` as the Customizer's preview changes the menus.
    fn previewed_menus(&self, terms: Vec<Term>) -> Vec<Term> {
        terms
    }
    /// The items the Customizer's preview changes.
    fn previewed_items(&self) -> &[PreviewedItem] {
        &[]
    }
    /// The value the Customizer's preview gives the setting `id` of a menu or
    /// an item, none for one it leaves.
    fn previewed_setting(&self, _id: &str) -> Option<Value> {
        None
    }
}

/// Whether the Appearance menu lists the screen: a theme with menus or
/// sidebars.
pub fn supported(site: &dyn WidgetsSite) -> bool {
    site.supports("menus") || site.supports("widgets")
}

/// The refusal of a site without menus or of a user who may not edit them.
pub fn refused(site: &dyn MenusSite) -> Option<Answer> {
    match (supported(site), site.can("edit_theme_options")) {
        (true, true) => None,
        (true, false) => Some(Answer::from_page(None)),
        (false, _) => Some(Answer::Died(
            "Your theme does not support navigation menus or widgets.",
        )),
    }
}

/// An escaped URL or a filtered text as a string.
fn html(escaped: Vec<u8>) -> String {
    text(&escaped)
}

/// `template` with each `%?name%` to `%/name%` part of `parts` kept or left
/// out, before its values are filled in.
fn sections(template: &str, parts: &[(&str, bool)]) -> String {
    let mut out = template.to_string();
    for (name, shown) in parts {
        let (open, close) = (format!("%?{name}%"), format!("%/{name}%"));
        while let Some((before, rest)) = out.split_once(&open) {
            let (part, after) = rest.split_once(&close).unwrap_or((rest, ""));
            let part = if *shown { part } else { "" };
            out = format!("{before}{part}{after}");
        }
    }
    out
}

/// `esc_url( add_query_arg( $args, admin_url( 'nav-menus.php' ) ) )`.
fn screen_url(site: &dyn MenusSite, args: &[(&str, &[u8])]) -> String {
    html(esc_url(&raw_url(site, args)))
}

fn raw_url(site: &dyn MenusSite, args: &[(&str, &[u8])]) -> Vec<u8> {
    let args: Vec<_> = args
        .iter()
        .map(|(name, value)| (name.as_bytes(), Some(*value)))
        .collect();
    add_query_arg(&args, BarSite::admin_url(site, FILE).as_bytes())
}

/// `wp_nonce_url( add_query_arg( $args, admin_url( 'nav-menus.php' ) ), $action )`.
fn action_url(site: &dyn MenusSite, args: &[(&str, &[u8])], action: &str) -> String {
    let nonce = site.nonce(action);
    let args = [args, &[("_wpnonce", nonce.as_bytes())]].concat();
    esc_html(&raw_url(site, &args))
}

/// `wp_get_nav_menus()`: by name.
fn menus(site: &dyn MenusSite) -> Vec<Term> {
    site.previewed_menus(site.list_terms(&TermQuery {
        taxonomy: "nav_menu".into(),
        order: Some((TermOrder::Name, false)),
        ..TermQuery::default()
    }))
}

/// `wp_get_nav_menu_object( $menu )` among `menus`: by ID, slug or name.
fn menu(menus: &[Term], id: i64) -> Option<&Term> {
    let name = id.to_string();
    let named = |text: &[u8]| id != 0 && text == name.as_bytes();
    menus
        .iter()
        .find(|menu| menu.id.cast_signed() == id)
        .or_else(|| menus.iter().find(|menu| named(&menu.slug)))
        .or_else(|| menus.iter().find(|menu| named(&menu.name)))
}

/// `get_nav_menu_locations()`: the menu at each location.
fn locations(site: &dyn MenusSite) -> Vec<(Key, Value)> {
    let mods = PostsSite::option(site, &format!("theme_mods_{}", site.stylesheet()));
    let mods = mods.as_deref().map(maybe_unserialize);
    let Some(Maybe::Value(mods)) = mods else {
        return Vec::new();
    };
    let locations = mods.get_str("nav_menu_locations");
    locations
        .and_then(Value::as_array)
        .unwrap_or_default()
        .to_vec()
}

/// What an action left for the screen after it.
#[derive(Clone, Debug, Default)]
pub struct Done {
    /// `$nav_menu_selected_id`.
    pub selected: i64,
    /// `$nav_menu_selected_title`, empty when the action set none.
    pub title: Vec<u8>,
    /// What it says.
    pub messages: Vec<Message>,
}

/// A notice of the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// `wp_get_admin_notice()` of what was done, HTML.
    Updated(String),
    /// Of what was refused, HTML.
    Error(String),
    /// Of an item that was not saved, which cannot be dismissed.
    ItemError(String),
}

impl Message {
    fn html(&self) -> String {
        let (message, classes) = match self {
            Message::Updated(message) => (message, "is-dismissible updated"),
            Message::Error(message) => (message, "is-dismissible error"),
            Message::ItemError(message) => (message, "error"),
        };
        admin_notice(message, "message", classes, true)
    }
}

/// The screen for a request, once its action ran.
pub struct View {
    menus: Vec<Term>,
    registered: Vec<(String, String)>,
    locations: Vec<(Key, Value)>,
    /// `$nav_menu_selected_id`.
    selected: i64,
    title: Vec<u8>,
    messages: Vec<Message>,
    /// `$add_new_screen`.
    adding: bool,
    /// `$locations_screen`.
    managing: bool,
    /// `$one_theme_location_no_menus`.
    first: bool,
    /// `nav_menu_recently_edited`, when the view keeps it.
    recently: Option<i64>,
}

/// What the request shows: a redirect, or the screen.
pub enum Shown {
    /// `wp_redirect()` to this URL.
    Redirect(String),
    /// The screen's view.
    View(Box<View>),
}

/// Whether the site has a published page.
fn published_page(site: &dyn MenusSite) -> bool {
    // A status is counted only for pages that have it.
    let counts = site.status_counts("page", None);
    counts.iter().any(|(status, _)| status == "publish")
}

/// The view of the request `asked`, after its action left `done`.
pub fn view(site: &dyn MenusSite, asked: &Asked, done: Done) -> Shown {
    let menus = menus(site);
    let registered = site.registered_menus();
    let get = |name: &str| asked.get(name).and_then(Value::as_bytes);
    let action = get("action").unwrap_or_default();
    let named = asked.get("menu");
    let adding = named.is_some_and(|menu| menu.to_int() == 0);
    let first = registered.len() == 1 && !adding && menus.is_empty() && published_page(site);
    if menus.is_empty() && !adding && !first {
        let to = raw_url(site, &[("action", b"edit"), ("menu", b"0")]);
        return Shown::Redirect(text(&to));
    }
    let mut selected = done.selected;
    let option = site.user_option("nav_menu_recently_edited");
    let mut recently = absint(&Value::String(option.unwrap_or_default())).cast_signed();
    if recently == 0 && menu(&menus, selected).is_some() {
        recently = selected;
    }
    if selected == 0 && named.is_none() && menu(&menus, recently).is_some() {
        selected = recently;
    }
    let newest = menus.first().map_or(0, |menu| menu.id.cast_signed());
    if !adding && (first || action == b"delete" || selected == 0) {
        selected = newest;
    }
    let current = menu(&menus, selected);
    let title = match current {
        Some(menu) if is_empty_string(&done.title) => menu.name.clone(),
        _ => done.title,
    };
    let recently = (selected != recently && current.is_some()).then_some(selected);
    Shown::View(Box::new(View {
        locations: locations(site),
        managing: action == b"locations",
        messages: done.messages,
        menus,
        registered,
        selected,
        title,
        adding,
        first,
        recently,
    }))
}

impl View {
    /// The user's meta the view keeps, `recently` when the menu edited
    /// changed and the first view's hidden boxes and columns.
    pub fn user_meta(&self, site: &dyn MenusSite) -> Vec<(&'static str, Value)> {
        let list = |ids: &mut dyn Iterator<Item = &str>| {
            let ids = ids.map(|id| Value::String(id.as_bytes().to_vec()));
            Value::Array((0..).map(Key::Int).zip(ids).collect())
        };
        let mut meta = Vec::new();
        if let Some(recently) = self.recently {
            meta.push(("nav_menu_recently_edited", Value::Int(recently)));
        }
        if site.user_option("managenav-menuscolumnshidden").is_none() {
            let columns = list(&mut HIDDEN_COLUMNS.into_iter());
            meta.push(("managenav-menuscolumnshidden", columns));
        }
        if site.user_option("metaboxhidden_nav-menus").is_none() {
            let hidden = hidden_boxes(site);
            let hidden = list(&mut hidden.iter().map(String::as_str));
            meta.push(("metaboxhidden_nav-menus", hidden));
        }
        meta
    }

    /// `$menu_locations[ $location ]`.
    fn at(&self, location: &str) -> Option<&Value> {
        lookup(&self.locations, location)
    }

    /// `wp_nav_menu_disabled_check()`.
    fn off(&self) -> &'static str {
        if self.selected == 0 && !self.first {
            " disabled='disabled'"
        } else {
            ""
        }
    }

    /// The screen's page.
    pub fn page(&self, site: &dyn MenusSite, asked: &Asked, request: &Request) -> Answer {
        let edited = menu(&self.menus, self.selected);
        let items = edited.map(|menu| menu_items(site, menu, true));
        // The other tab's body is named for the menu's depth too.
        let (markup, depth) = match &items {
            Some(items) => to_edit(site, items, asked.get("edit-menu-item")),
            None => (String::new(), 0),
        };
        let tab = match self.managing {
            true => self.manage(site, request),
            false => {
                let markup = items.map(|items| (markup, items.is_empty()));
                self.edit(site, asked, request, markup)
            }
        };
        let current = |shown: bool| match shown {
            true => (" nav-tab-active", " aria-current=\"page\""),
            false => ("", ""),
        };
        let (edit, locations) = (current(!self.managing), current(self.managing));
        let mut messages = self.messages.clone();
        if !site.supports("menus") {
            let widgets = BarSite::admin_url(site, "widgets.php");
            messages.push(Message::Updated(format!("Your theme does not natively support menus, but you can use them in sidebars by adding a &#8220;Navigation Menu&#8221; widget on the <a href=\"{widgets}\">Widgets</a> screen.")));
        }
        let messages = messages.iter().map(|message| message.html() + "\n");
        let manage = !self.registered.is_empty() && !self.menus.is_empty();
        let focus = match self.managing {
            true => "section%5D=menu_locations",
            false => "panel%5D=nav_menus",
        };
        let content = fill(
            &sections(SCREEN, &[("manage", manage)]),
            &[
                ("preview", crate::page::live_preview(site, request, focus)),
                ("screen", screen_url(site, &[])),
                ("edit_class", edit.0.into()),
                ("edit_current", edit.1.into()),
                ("locations_class", locations.0.into()),
                ("locations_current", locations.1.into()),
                ("messages", messages.collect()),
                ("tab", tab),
            ],
        );
        Answer::from_page(self.framed(site, request, &content, depth))
    }

    /// The admin's frame around the screen's `content`.
    fn framed(
        &self,
        site: &dyn MenusSite,
        request: &Request,
        content: &str,
        depth: usize,
    ) -> Option<String> {
        let widgets = BarSite::admin_url(site, "widgets.php");
        let overview = OVERVIEW.replace("%widgets%", &widgets);
        let tab = |id, title, content| HelpTab { id, title, content };
        let help = match self.managing {
            true => vec![tab("locations-overview", "Overview", HELP_LOCATIONS)],
            false => {
                let more = HELP.map(|(id, title, content)| tab(id, title, content));
                let first = tab("overview", "Overview", &overview);
                std::iter::once(first).chain(more).collect()
            }
        };
        let options = match self.managing {
            true => String::new(),
            false => screen_options(site),
        };
        let one = if self.first { "1" } else { "" };
        let data = [("menus", DATA.replace("%one%", one))];
        let data = data.map(|(name, data)| ("nav-menu", format!("var {name} = {data};")));
        let mut scripts = vec!["nav-menu"];
        if request.browser.is_mobile() {
            scripts.push("jquery-touch-punch");
        }
        let page = Page {
            screen: Screen {
                pagenow: FILE,
                typenow: "",
                taxonomy: "",
                parent_file: Some("themes.php"),
                submenu_file: None,
                plugin_page: None,
            },
            id: "nav-menus",
            title: "Menus",
            help: &help,
            sidebar: HELP_SIDEBAR,
            screen_options: &options,
            styles: &[],
            scripts: &scripts,
            late_scripts: if self.managing { &[] } else { &["accordion"] },
            script_data: &data,
            script_after: &[],
            late_styles: &[],
            admin_head: "",
            admin_footer: "",
            footer_scripts: "",
            content,
            canonical: request.canonical,
            origin: request.origin,
            view: None,
        };
        let extras = Extras {
            body_class: &format!("menu-max-depth-{depth}"),
            ..Extras::default()
        };
        admin_page_with(site, &page, request.browser, &extras)
    }

    /// The Manage Locations tab.
    fn manage(&self, site: &dyn MenusSite, request: &Request) -> String {
        let supported = match self.registered.len() {
            1 => "Your theme supports one menu. Select which menu you would like to use.".into(),
            count => format!(
                "Your theme supports {count} menus. Select which menu appears in each location."
            ),
        };
        let rows = self.registered.iter().map(|(location, name)| {
            let at = self.at(location);
            let options = self.menus.iter().map(|menu| {
                let chosen = at == Some(&Value::Int(menu.id.cast_signed()));
                let orig = if chosen { "data-orig=\"true\"" } else { "" };
                fill(
                    LOCATION_OPTION,
                    &[
                        ("orig", orig.into()),
                        ("selected", selected(chosen).into()),
                        ("menu", menu.id.to_string()),
                        ("title", html_excerpt(&text(&menu.name), 40, "&hellip;")),
                    ],
                )
            });
            let assigned = at.filter(|menu| **menu != Value::Int(0));
            let menu = assigned.map(Value::to_php_string).unwrap_or_default();
            let edit = [("action", &b"edit"[..]), ("menu", &menu[..])];
            let new = [
                ("action", &b"edit"[..]),
                ("menu", b"0"),
                ("use-location", location.as_bytes()),
            ];
            fill(
                &sections(LOCATION_ROW, &[("assigned", assigned.is_some())]),
                &[
                    ("slug", esc_attr(location.as_bytes())),
                    ("name", html(wp_kses_data(name.as_bytes()))),
                    ("options", options.collect()),
                    ("edit", screen_url(site, &edit)),
                    ("new", screen_url(site, &new)),
                ],
            )
        });
        fill(
            LOCATIONS,
            &[
                ("supported", supported),
                ("screen", screen_url(site, &[])),
                ("rows", rows.collect()),
                (
                    "nonce",
                    wp_nonce_field(site, "save-menu-locations", "_wpnonce", request.uri),
                ),
                ("selected_id", self.selected.to_string()),
            ],
        )
    }

    /// The names of the locations `menu` is at, up to three, as the list of
    /// menus shows them.
    fn at_locations(&self, menu: &Term) -> String {
        let id = Value::Int(menu.id.cast_signed());
        let at = self.locations.iter().filter(|(_, menu)| *menu == id);
        let names: Vec<String> = at
            .filter_map(|(location, _)| {
                let location = text(&location.to_php_string());
                let mut registered = self.registered.iter();
                let (_, name) = registered.find(|(known, _)| *known == location)?;
                Some(html(wp_kses_data(name.as_bytes())))
            })
            .collect();
        let more = if names.len() > 3 { " &hellip;" } else { "" };
        match names.get(..3).unwrap_or(&names) {
            [] => String::new(),
            names => format!(" ({}{more})", names.join(", ")),
        }
    }

    /// The Edit Menus tab, `items` the menu's as it edits them and whether it
    /// has none.
    fn edit(
        &self,
        site: &dyn MenusSite,
        asked: &Asked,
        request: &Request,
        items: Option<(String, bool)>,
    ) -> String {
        let count = self.menus.len();
        let hidden = "style=\"display: none;\"";
        let style = |hide: bool| if hide { hidden } else { "" }.to_string();
        let use_location = asked.get("use-location").map(Value::to_php_string);
        let choices = self.menus.iter().map(|menu| {
            let title = html_excerpt(&text(&menu.name), 40, "&hellip;");
            let title = esc_html(title.as_bytes()) + &self.at_locations(menu);
            let chosen = selected(menu.id.cast_signed() == self.selected);
            fill(
                CHOICE,
                &[
                    ("menu", menu.id.to_string()),
                    ("selected", chosen.into()),
                    ("title", title),
                ],
            )
        });
        let save = |place: &str| {
            let label = if self.selected == 0 {
                "Create Menu"
            } else {
                "Save Menu"
            };
            format!(
                "<input type=\"submit\" name=\"save_menu\" id=\"save_menu_{place}\" class=\"button button-primary button-large menu-save\" value=\"{label}\"  />"
            )
        };
        let save_nonces = format!(
            "<input type=\"hidden\" id=\"closedpostboxesnonce\" name=\"closedpostboxesnonce\" value=\"{}\" /><input type=\"hidden\" id=\"meta-box-order-nonce\" name=\"meta-box-order-nonce\" value=\"{}\" />{}",
            site.nonce("closedpostboxes"),
            site.nonce("meta-box-order"),
            wp_nonce_field(
                site,
                "update-nav_menu",
                "update-nav-menu-nonce",
                request.uri
            )
        );
        let starter = if self.first {
            "Edit your default menu by adding or removing items. Drag the items into the order you prefer. Click Create Menu to save your changes."
        } else {
            "Drag the items into the order you prefer. Click the arrow on the right of the item to reveal additional configuration options."
        };
        let name = if self.first {
            b"Menu 1"
        } else {
            &self.title[..]
        };
        let selected_id = self.selected.to_string();
        let delete = action_url(
            site,
            &[("action", b"delete"), ("menu", selected_id.as_bytes())],
            &format!("delete-nav_menu-{selected_id}"),
        );
        let out = sections(
            EDIT,
            &[
                ("first", count == 0),
                ("single", count == 1),
                ("several", count > 1),
                ("adding", self.adding),
                ("arranging", !self.adding),
                ("zero", self.first),
                ("no_items", items.is_none()),
                ("use", use_location.is_some()),
                ("menus", site.supports("menus")),
                ("any", count > 0),
            ],
        );
        let shown = Boxes {
            asked,
            uri: request.uri,
            selected: Some(self.selected),
            off: self.off(),
        };
        let described = match self.adding {
            true => " aria-describedby=\"menu-name-desc\"",
            false => "",
        };
        let column = if self.adding {
            " metabox-holder-disabled"
        } else {
            ""
        };
        fill(
            &out,
            &[
                ("screen", screen_url(site, &[])),
                (
                    "new",
                    screen_url(site, &[("action", b"edit"), ("menu", b"0")]),
                ),
                ("choices", choices.collect()),
                ("column_class", column.into()),
                (
                    "add_nonce",
                    wp_nonce_field(
                        site,
                        "add-menu_item",
                        "menu-settings-column-nonce",
                        request.uri,
                    ),
                ),
                ("boxes", accordion(site, &boxes(site, &shown))),
                ("save_nonces", save_nonces),
                ("menu_name", esc_attr(name)),
                ("described", described.into()),
                ("save_header", save("header")),
                ("save_footer", save("footer")),
                (
                    "hide",
                    style(items.as_ref().is_some_and(|(_, empty)| *empty)),
                ),
                ("starter", starter.into()),
                ("items", items.map(|(markup, _)| markup).unwrap_or_default()),
                (
                    "use_location",
                    esc_attr(&addslashes(&use_location.unwrap_or_default())),
                ),
                ("no_menus", style(self.first)),
                ("auto_add", checked(auto_adds(site, self.selected)).into()),
                ("places", self.places()),
                ("delete", html(esc_url(delete.as_bytes()))),
                ("selected_id", selected_id),
            ],
        )
    }

    /// The boxes that put the menu at each location of the theme.
    fn places(&self) -> String {
        let places = self.registered.iter().map(|(location, name)| {
            let at = self.at(location).filter(|menu| !menu.is_empty());
            let here = at == Some(&Value::Int(self.selected));
            let other = at.filter(|_| !here).map(|other| {
                let other = menu(&self.menus, other.to_int());
                other.map_or("an unknown menu".into(), |menu| esc_html(&menu.name))
            });
            fill(
                &sections(PLACE, &[("taken", other.is_some())]),
                &[
                    ("checked", checked(here).into()),
                    ("slug", esc_attr(location.as_bytes())),
                    ("selected_id", self.selected.to_string()),
                    ("name", esc_html(name.as_bytes())),
                    ("other", other.unwrap_or_default()),
                ],
            )
        });
        places.collect()
    }
}

/// Whether new pages are added to the menu `id`.
fn auto_adds(site: &dyn MenusSite, id: i64) -> bool {
    let options = PostsSite::option(site, "nav_menu_options").unwrap_or_default();
    let Maybe::Value(options) = maybe_unserialize(&options) else {
        return false;
    };
    let menus = options.get_str("auto_add").and_then(Value::as_array);
    menus.is_some_and(|menus| menus.iter().any(|(_, menu)| *menu == Value::Int(id)))
}

/// Core's boxes in the order the screen shows them: ID and title.
fn box_ids(site: &dyn MenusSite) -> Vec<(&'static str, &'static str)> {
    let mut ids = vec![
        ("add-post-type-page", "Pages"),
        ("add-post-type-post", "Posts"),
        ("add-custom-links", "Custom Links"),
        ("add-category", "Categories"),
        ("add-post_tag", "Tags"),
    ];
    if site.supports("post-formats") {
        ids.push(("add-post_format", "Formats"));
    }
    ids
}

/// `wp_initial_nav_menu_meta_boxes()`'s hidden boxes, until the user chooses.
fn hidden_boxes(site: &dyn MenusSite) -> Vec<String> {
    let ids = box_ids(site).into_iter().map(|(id, _)| id.to_string());
    ids.skip(4).collect()
}

/// `get_hidden_meta_boxes()` of the screen.
fn hidden(site: &dyn MenusSite) -> Vec<String> {
    match site.user_option("metaboxhidden_nav-menus") {
        Some(_) => listed(site, "metaboxhidden_nav-menus"),
        None => hidden_boxes(site),
    }
}

/// The boxes to show and hide, and the items' advanced fields.
fn screen_options(site: &dyn MenusSite) -> String {
    let boxes = box_ids(site).into_iter().map(|(id, title)| Widget {
        id: id.into(),
        title: title.into(),
        context: "side".into(),
        inside: String::new(),
    });
    let boxes: Vec<Widget> = boxes.collect();
    let labels = postbox_labels(boxes.iter().map(Widget::label), &hidden(site));
    let hidden = match site.user_option("managenav-menuscolumnshidden") {
        Some(_) => hidden_columns(site, "nav-menus"),
        None => HIDDEN_COLUMNS.map(String::from).to_vec(),
    };
    let columns = COLUMNS.map(|(key, label)| column_label(key, label, &hidden));
    let columns = format!(
        "\t\t<fieldset class=\"metabox-prefs\">\n\t\t<legend>Show advanced menu properties</legend>\n\t\t{}\t\t</fieldset>\n\t\t",
        columns.concat()
    );
    box_options(site, &labels, &columns)
}

/// `do_accordion_sections()`: the first box shown is open.
fn accordion(site: &dyn MenusSite, insides: &[(&'static str, String)]) -> String {
    const BOX: &str = include_str!("nav_menus/box.html");
    let hidden = hidden(site);
    let is_hidden = |id: &str| hidden.iter().any(|hidden| hidden == id);
    let open = insides.iter().position(|(id, _)| !is_hidden(id));
    let titles = box_ids(site);
    let boxes = insides.iter().zip(titles).enumerate();
    let boxes = boxes.map(|(at, ((id, inside), (_, title)))| {
        let open = open == Some(at);
        fill(
            BOX,
            &[
                ("id", (*id).into()),
                (
                    "hidden",
                    if is_hidden(id) { "hide-if-js" } else { "" }.into(),
                ),
                ("open", if open { "open" } else { "" }.into()),
                ("expanded", open.to_string()),
                ("title", title.into()),
                ("inside", inside.clone()),
            ],
        )
    });
    format!(
        "\t<div id=\"side-sortables\" class=\"accordion-container\">\n\t\t<ul class=\"outer-border\">\n\t{}\t\t</ul><!-- .outer-border -->\n\t</div><!-- .accordion-container -->\n\t",
        boxes.collect::<String>()
    )
}

/// A post, a term or a menu's item, as `wp_setup_nav_menu_item()` sets it
/// up for a walker.
#[derive(Clone, Debug, Default)]
struct Item {
    id: u64,
    /// The walker's keys: the item's and its parent's.
    node: (Vec<u8>, Vec<u8>),
    /// `menu_item_parent`.
    parent: Vec<u8>,
    object_id: Vec<u8>,
    object: Vec<u8>,
    kind: Vec<u8>,
    type_label: Vec<u8>,
    title: Vec<u8>,
    /// `label`, which only an item just added has.
    label: Vec<u8>,
    /// What a list to add from shows: the filtered title, then the page's states.
    listed: Vec<u8>,
    states: String,
    url: Vec<u8>,
    target: Vec<u8>,
    excerpt: Vec<u8>,
    attr_title: Vec<u8>,
    description: Vec<u8>,
    classes: Vec<Vec<u8>>,
    xfn: Vec<u8>,
    order: i64,
    invalid: bool,
    draft: bool,
    /// Whether it has a title of its own.
    titled: bool,
    /// Whether it is a menu's item, whose list box is named for its object.
    own: bool,
    /// `front_or_home`.
    front: bool,
    /// `$original_title` of what it links to.
    original: Option<Vec<u8>>,
}

/// `wp_get_nav_menu_items( $menu )` of the published items or of `any`
/// status, with the preview's changes.
fn menu_items(site: &dyn MenusSite, menu: &Term, any: bool) -> Vec<Item> {
    let query = PostQuery {
        post_types: vec!["nav_menu_item".into()],
        statuses_out: any.then(|| vec!["trash".into(), "auto-draft".into()]),
        terms: vec![TermFilter {
            taxonomy: "nav_menu".into(),
            terms: vec![menu.id],
            exclude: false,
        }],
        order: vec![(OrderBy::MenuOrder, true), (OrderBy::Id, true)],
        limit: u32::MAX,
        ..PostQuery::default()
    };
    let (posts, _) = site.list_posts(&query);
    let mut items: Vec<Item> = posts.iter().map(|post| menu_item(site, post)).collect();
    let number = |items: &mut [Item]| {
        for (item, order) in items.iter_mut().zip(1..) {
            item.order = order;
        }
    };
    number(&mut items);
    let previewed = site.previewed_items();
    if previewed.is_empty() {
        return items;
    }
    for change in previewed {
        let at = items.iter().position(|item| item.id == change.post.id);
        let item = (change.menu == Some(menu.id)).then(|| {
            let meta = |key: &str| {
                let mut meta = change.meta.iter();
                let found = meta.find(|(known, _)| *known == key);
                found.map(|(_, value)| value.clone()).unwrap_or_default()
            };
            item_of(site, &change.post, &meta)
        });
        match (at, item) {
            (Some(at), Some(item)) => {
                items.splice(at..=at, [item]);
            }
            (Some(at), None) => {
                items.remove(at);
            }
            (None, item) => items.extend(item),
        }
    }
    items.sort_by_key(|item| item.order);
    number(&mut items);
    items
}

/// `#%d (no title)`.
fn untitled(id: i64) -> Vec<u8> {
    format!("#{id} (no title)").into_bytes()
}

/// `wp_setup_nav_menu_item()` of a menu's item in the admin.
fn menu_item(site: &dyn MenusSite, post: &Post) -> Item {
    item_of(site, post, &|key| site.meta(post, key).unwrap_or_default())
}

/// `wp_setup_nav_menu_item()` of `post` with the `stored` meta.
fn item_of(site: &dyn MenusSite, post: &Post, stored: &dyn Fn(&str) -> Vec<u8>) -> Item {
    let meta = |key: &str| stored(&format!("_menu_item_{key}"));
    let (kind, object, object_id) = (meta("type"), meta("object"), meta("object_id"));
    let id = Value::String(object_id.clone()).to_int();
    let name = text(&object);
    let formatted = |text: &[u8]| strip_tags(&wptexturize(text, &CORE_SHORTCODE_TAGS));
    let classes = meta("classes");
    let classes = match maybe_unserialize(&classes) {
        Maybe::Value(Value::Array(list)) => list
            .iter()
            .map(|(_, class)| class.to_php_string())
            .collect(),
        Maybe::Value(value) => vec![value.to_php_string()],
        Maybe::Plain(_) | Maybe::Invalid(_) => vec![classes],
    };
    let mut item = Item {
        id: post.id,
        parent: meta("menu_item_parent"),
        target: meta("target"),
        excerpt: post.excerpt.clone(),
        attr_title: formatted(&post.excerpt),
        description: formatted(&wp_trim_words(&post.content, 200, b"&hellip;")),
        classes,
        xfn: meta("xfn"),
        order: post.menu_order,
        draft: post.status == "draft",
        own: true,
        titled: !post.title.is_empty(),
        listed: admin_title(post),
        ..Item::default()
    };
    item.node = (post.id.to_string().into_bytes(), item.parent.clone());
    let found = |registered: Option<Option<Vec<u8>>>, title: Option<Vec<u8>>| {
        let invalid = registered.is_none() || title.is_none();
        let label = registered.map_or_else(|| object.clone(), Option::unwrap_or_default);
        (label, invalid, title.unwrap_or_default())
    };
    let original = match kind.as_slice() {
        b"post_type" => {
            let linked = u64::try_from(id).ok().and_then(|id| site.post(id));
            let title = linked.as_ref().map(admin_title);
            item.original.clone_from(&title);
            let label = post_type_label(&name, "singular_name");
            let (label, invalid, title) = found(label, title);
            let trashed = linked.as_ref().is_some_and(|post| post.status == "trash");
            (item.type_label, item.invalid) = (label, invalid || trashed);
            if let Some(linked) = &linked {
                item.url = site.permalink(linked).into_bytes();
                let states = post_states(site, linked, "");
                if !states.is_empty() && post_type_label(&name, "name").is_some() {
                    item.type_label = states.join(", ").into_bytes();
                }
            }
            title
        }
        b"taxonomy" => {
            let term = u64::try_from(id).ok().and_then(|id| term(site, id, &name));
            item.original = term.as_ref().map(|term| term.name.clone());
            let label = match name.as_str() {
                "post_format" => Some(Some(b"Format".to_vec())),
                name => taxonomy_label(name, "singular_name"),
            };
            let (label, invalid, title) = found(label, item.original.clone());
            (item.type_label, item.invalid) = (label, invalid);
            if let Some(term) = &term {
                item.url = site.term_link(term, &name).into_bytes();
            }
            title
        }
        b"post_type_archive" => {
            let label = post_type_label(&name, "archives");
            item.invalid = label.is_none();
            item.original = label.map(Option::unwrap_or_default);
            item.type_label = b"Post Type Archive".to_vec();
            item.url = archive_url(site, &name);
            item.original.clone().unwrap_or_default()
        }
        _ => {
            item.type_label = b"Custom Link".to_vec();
            item.url = meta("url");
            Vec::new()
        }
    };
    item.title = match &post.title[..] {
        // PHP titles no archive of a type that is not registered.
        _ if &kind[..] == b"post_type_archive" && item.invalid => Vec::new(),
        [] if original.is_empty() && matches!(&kind[..], b"post_type" | b"taxonomy") => {
            untitled(id)
        }
        [] => original,
        title => title.to_vec(),
    };
    (item.kind, item.object, item.object_id) = (kind, object, object_id);
    item
}

/// `get_post_type_archive_link()`: the posts page or the home page for
/// `post`; no other core type has an archive.
fn archive_url(site: &dyn MenusSite, name: &str) -> Vec<u8> {
    if name != "post" {
        return Vec::new();
    }
    let option = |name| Value::String(PostsSite::option(site, name).unwrap_or_default());
    let posts = option("page_for_posts").to_int();
    if option("show_on_front").as_bytes() != Some(b"page") || posts == 0 {
        let home = BarSite::home_url(site);
        return home.trim_end_matches('/').as_bytes().to_vec();
    }
    let page = u64::try_from(posts).ok().and_then(|id| site.post(id));
    page.map(|page| site.permalink(&page).into_bytes())
        .unwrap_or_default()
}

/// `get_terms()`, a post format's term named as the format is.
fn terms(site: &dyn MenusSite, query: &TermQuery) -> Vec<Term> {
    let mut terms = site.list_terms(query);
    if query.taxonomy == "post_format" {
        for term in &mut terms {
            let slug = text(&term.slug).replace("post-format-", "");
            let format = POST_FORMATS.iter().find(|(known, _)| *known == slug);
            term.name = format.map_or("", |(_, name)| name).into();
        }
    }
    terms
}

/// `get_term( $id, $taxonomy )`.
fn term(site: &dyn MenusSite, id: u64, taxonomy: &str) -> Option<Term> {
    let query = TermQuery {
        taxonomy: taxonomy.into(),
        include: vec![id],
        ..TermQuery::default()
    };
    terms(site, &query).into_iter().find(|term| term.id == id)
}

/// `wp_get_nav_menu_to_edit()` of a menu's items, and their depth.
fn to_edit(site: &dyn MenusSite, items: &[Item], open: Option<&Value>) -> (String, usize) {
    let instructions = |class: &str| {
        format!(
            "<div id=\"menu-instructions\" class=\"post-body-plain{class}\"><p>Add menu items from the column on the left.</p></div>"
        )
    };
    if items.is_empty() {
        let empty = " <ul class=\"menu\" id=\"menu-to-edit\"> </ul>";
        return (instructions("") + empty, 0);
    }
    let mut out = instructions(" menu-instructions-inactive");
    if items.iter().any(|item| item.draft) {
        let pending = "Click Save Menu to make pending menu items public.";
        out.push_str(&admin_notice(
            pending,
            "",
            "notice-info notice-alt inline",
            true,
        ));
    }
    if items.iter().any(|item| item.invalid) {
        let invalid = "There are some invalid menu items. Please check or delete them.";
        out.push_str(&admin_notice(
            invalid,
            "",
            "notice-error notice-alt inline",
            true,
        ));
    }
    let (items, depth) = edit_items(site, items, open);
    out.push_str(&format!(
        "<ul class=\"menu\" id=\"menu-to-edit\"> {items} </ul> "
    ));
    (out, depth)
}

/// `Walker_Nav_Menu_Edit`'s walk of `items`, the one `open` names shown
/// open without JavaScript, and how deep it went.
fn edit_items(site: &dyn MenusSite, items: &[Item], open: Option<&Value>) -> (String, usize) {
    let (mut out, mut deepest) = (String::new(), 0);
    let open = open.and_then(Value::as_bytes);
    for step in walk(items) {
        match step {
            Step::Start(item, depth) => {
                deepest = deepest.max(depth);
                let open = open == Some(item.id.to_string().as_bytes());
                out.push_str(&edit_item(site, item, depth, open));
            }
            Step::End => out.push_str("</li>\n"),
            Step::Open(_) | Step::Close(_) => {}
        }
    }
    (out, deepest)
}

/// What `wp_nav_menu_item_custom_fields` prints in an item's settings: its
/// ID as text, the item, its depth, the walker's arguments but the walker,
/// which PHP code alone can use, and 0. The fields are the form's, so they
/// are sent and saved with its nonce.
fn custom_fields(site: &dyn MenusSite, item: &Item, depth: usize) -> String {
    const HOOK: &str = "wp_nav_menu_item_custom_fields";
    if !has_action(HOOK) {
        return String::new();
    }
    let mut post = site.post(item.id).unwrap_or_default();
    post.menu_order = item.order;
    let set_up = NavMenuItem {
        db_id: item.id,
        menu_item_parent: item.parent.clone(),
        kind: item.kind.clone(),
        object: item.object.clone(),
        object_id: item.object_id.clone(),
        title: item.title.clone(),
        url: Some(item.url.clone()),
        target: item.target.clone(),
        attr_title: item.attr_title.clone(),
        description: item.description.clone(),
        classes: item.classes.clone(),
        xfn: item.xfn.clone(),
        type_label: item.type_label.clone(),
        post,
        ..NavMenuItem::default()
    };
    let mut properties = nav_menu_item_fields(&set_up);
    if item.invalid {
        properties.push((Key::String(b"_invalid".to_vec()), Value::Bool(true)));
    }
    if !item.label.is_empty() {
        let label = Value::String(item.label.clone());
        properties.push((Key::String(b"label".to_vec()), label));
    }
    let object = |class: &str, properties| Value::Object {
        class: class.into(),
        properties,
    };
    let args: [&dyn std::any::Any; 5] = [
        &item.id.to_string().into_bytes(),
        &object("WP_Post", properties),
        &Value::Int(i64::try_from(depth).unwrap_or(i64::MAX)),
        &object("stdClass", Vec::new()),
        &Value::Int(0),
    ];
    text(&do_action_printing(HOOK, &args, Vec::new()))
}

/// `Walker_Nav_Menu_Edit::start_el()`.
fn edit_item(site: &dyn MenusSite, item: &Item, depth: usize, open: bool) -> String {
    let id = item.id.to_string();
    let state = if open { "active" } else { "inactive" };
    let mut classes = format!(
        "menu-item menu-item-depth-{depth} menu-item-{} menu-item-edit-{state}",
        esc_attr(&item.object)
    );
    let mut title = item.title.clone();
    if item.invalid {
        classes.push_str(" menu-item-invalid");
        title.extend(b" (Invalid)");
    } else if item.draft {
        classes.push_str(" pending");
        title.extend(b" (Pending)");
    }
    if !item.label.is_empty() {
        title.clone_from(&item.label);
    }
    let link = |action: &str| {
        let args = [("action", action.as_bytes()), ("menu-item", id.as_bytes())];
        action_url(site, &args, "move-menu_item")
    };
    let edit = if open {
        BarSite::admin_url(site, FILE)
    } else {
        format!(
            "{}#menu-item-settings-{id}",
            text(&raw_url(site, &[("edit-menu-item", id.as_bytes())]))
        )
    };
    let remove = action_url(
        site,
        &[
            ("action", b"delete-menu-item"),
            ("menu-item", id.as_bytes()),
        ],
        &format!("delete-menu_item_{id}"),
    );
    let now = site.clock().1.to_string();
    let cancel = [
        ("edit-menu-item", id.as_bytes()),
        ("cancel", now.as_bytes()),
    ];
    let custom = item.kind == b"custom";
    let sub = if depth == 0 {
        "style=\"display: none;\""
    } else {
        ""
    };
    fill(
        &sections(
            ITEM,
            &[
                ("custom", custom),
                ("original", !custom && item.original.is_some()),
            ],
        ),
        &[
            ("classes", classes),
            ("title", esc_html(&title)),
            ("sub", sub.into()),
            ("type_label", esc_html(&item.type_label)),
            ("up", link("move-up-menu-item")),
            ("down", link("move-down-menu-item")),
            ("edit", html(esc_url(edit.as_bytes()))),
            ("url", html(esc_url(&item.url))),
            ("label", html(esc_textarea(&item.title))),
            ("attr_title", html(esc_textarea(&item.excerpt))),
            ("target", checked(item.target == b"_blank").into()),
            (
                "item_classes",
                html(esc_textarea(&item.classes.join(&b' '))),
            ),
            ("xfn", html(esc_textarea(&item.xfn))),
            ("description", html(esc_textarea(&item.description))),
            ("fields", custom_fields(site, item, depth)),
            (
                "original_title",
                esc_html(item.original.as_deref().unwrap_or_default()),
            ),
            ("remove", remove),
            ("cancel", screen_url(site, &cancel)),
            ("object_id", esc_attr(&item.object_id)),
            ("object", esc_attr(&item.object)),
            ("parent", esc_attr(&item.parent)),
            ("position", item.order.to_string()),
            ("type", esc_attr(&item.kind)),
            ("id", id),
        ],
    )
}

/// What `wp_ajax_add_menu_item()` prints of the items `ids` it saved.
pub fn added_items(site: &dyn MenusSite, ids: &[u64]) -> String {
    let posts = ids.iter().filter_map(|&id| site.post(id));
    let items: Vec<Item> = posts
        .map(|post| {
            let mut item = menu_item(site, &post);
            if is_empty_string(&item.title) {
                item.title = b"Menu Item".to_vec();
            }
            item.label.clone_from(&item.title);
            item
        })
        .collect();
    edit_items(site, &items, None).0
}

#[cfg(test)]
pub(crate) mod tests;
