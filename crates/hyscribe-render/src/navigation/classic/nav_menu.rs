// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_nav_menu()` with `Walker_Nav_Menu`: a classic menu printed for a
//! theme location or by name, over the items `wp_get_nav_menu_items()` sets
//! up and the classes of the page asked for. Its filters are handed the
//! arguments as an object and each item as its `WP_Post`, a menu term in
//! the arguments as `WP_Term` without `term_group` and `term_taxonomy_id`.
//! `nav_menu_item_args` is handed the arguments of each item and what it
//! answers is what that item is printed with, the next item starting from
//! the menu's again. `fallback_cb` is `false` or `wp_page_menu`, which
//! the caller prints from the arguments; another callback is not ported.

use std::any::Any;

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::Term;
use hyscribe_model::hooks::{
    CoreFilter, apply_filters_among, apply_filters_among_with, has_filter,
};
use hyscribe_phpser::{Key, Value, is_empty_string, php_trim};

use super::{NotPorted, context, located_menu, menu_items, menu_object, menu_objects, refresh};
use crate::formatting::{sprintf, within};
use crate::permalinks::permalink;
use crate::post::{title_filters, wp_post_fields};
use crate::site::{NavMenuItem, Request, Site};

/// `wp_nav_menu( $args )`'s arguments, as `wp_parse_args()` leaves them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavMenuArgs {
    /// `menu`: an ID, slug or name.
    pub menu: Value,
    /// `container`.
    pub container: Vec<u8>,
    /// `container_class`.
    pub container_class: Vec<u8>,
    /// `container_id`.
    pub container_id: Vec<u8>,
    /// `container_aria_label`.
    pub container_aria_label: Vec<u8>,
    /// `menu_class`.
    pub menu_class: Vec<u8>,
    /// `menu_id`.
    pub menu_id: Vec<u8>,
    /// `fallback_cb`: a callback when true, none when false.
    pub fallback: bool,
    /// `fallback_cb` is `wp_page_menu`.
    pub page_menu: bool,
    /// `before`.
    pub before: Vec<u8>,
    /// `after`.
    pub after: Vec<u8>,
    /// `link_before`.
    pub link_before: Vec<u8>,
    /// `link_after`.
    pub link_after: Vec<u8>,
    /// `items_wrap`, a `sprintf()` format.
    pub items_wrap: Vec<u8>,
    /// `item_spacing`: `preserve` or `discard`.
    pub item_spacing: Vec<u8>,
    /// `depth`.
    pub depth: i64,
    /// `theme_location`.
    pub theme_location: Vec<u8>,
    /// All of them as the array `wp_nav_menu_args` gave, which the hooks
    /// are handed as an object.
    pub array: Vec<(Key, Value)>,
}

/// `wp_nav_menu()`'s `$defaults`.
fn defaults() -> Vec<(Key, Value)> {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let defaults = [
        ("menu", text("")),
        ("container", text("div")),
        ("container_class", text("")),
        ("container_id", text("")),
        ("container_aria_label", text("")),
        ("menu_class", text("menu")),
        ("menu_id", text("")),
        ("echo", Value::Bool(true)),
        ("fallback_cb", text("wp_page_menu")),
        ("before", text("")),
        ("after", text("")),
        ("link_before", text("")),
        ("link_after", text("")),
        (
            "items_wrap",
            text("<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>"),
        ),
        ("item_spacing", text("preserve")),
        ("depth", Value::Int(0)),
        ("walker", text("")),
        ("theme_location", text("")),
    ];
    let defaults = defaults.map(|(name, value)| (Key::String(name.into()), value));
    defaults.into()
}

impl Default for NavMenuArgs {
    fn default() -> NavMenuArgs {
        NavMenuArgs::read(defaults())
    }
}

impl NavMenuArgs {
    /// `wp_parse_args( $args, $defaults )`, an unknown `item_spacing` set
    /// back to its default, then `wp_nav_menu_args`.
    pub fn parse(site: &dyn Site, given: &Value) -> NavMenuArgs {
        let mut array = defaults();
        for (key, value) in given.as_array().unwrap_or_default() {
            match array.iter_mut().find(|(known, _)| known == key) {
                Some((_, known)) => *known = value.clone(),
                None => array.push((key.clone(), value.clone())),
            }
        }
        let spacing = Key::String(b"item_spacing".to_vec());
        let known = |value: &Value| matches!(value, Value::String(s) if s == b"preserve" || s == b"discard");
        for (_, value) in array
            .iter_mut()
            .filter(|(key, value)| *key == spacing && !known(value))
        {
            *value = Value::String(b"preserve".to_vec());
        }
        let filtered =
            apply_filters_among("wp_nav_menu_args", Value::Array(array), &[], Vec::new());
        let mut array = filtered.as_array().unwrap_or_default().to_vec();
        if site.previewing().is_some() {
            refresh::export(site, &mut array);
        }
        NavMenuArgs::read(array)
    }

    /// The arguments `array` holds.
    fn read(array: Vec<(Key, Value)>) -> NavMenuArgs {
        let mut args = NavMenuArgs {
            menu: Value::Null,
            container: Vec::new(),
            container_class: Vec::new(),
            container_id: Vec::new(),
            container_aria_label: Vec::new(),
            menu_class: Vec::new(),
            menu_id: Vec::new(),
            fallback: false,
            page_menu: false,
            before: Vec::new(),
            after: Vec::new(),
            link_before: Vec::new(),
            link_after: Vec::new(),
            items_wrap: Vec::new(),
            item_spacing: Vec::new(),
            depth: 0,
            theme_location: Vec::new(),
            array: Vec::new(),
        };
        for (key, value) in &array {
            let bytes = value.to_php_string();
            match &key.to_php_string()[..] {
                b"menu" => args.menu = value.clone(),
                b"container" => args.container = bytes,
                b"container_class" => args.container_class = bytes,
                b"container_id" => args.container_id = bytes,
                b"container_aria_label" => args.container_aria_label = bytes,
                b"menu_class" => args.menu_class = bytes,
                b"menu_id" => args.menu_id = bytes,
                b"fallback_cb" => {
                    args.fallback = !value.is_empty();
                    args.page_menu = bytes == b"wp_page_menu";
                }
                b"before" => args.before = bytes,
                b"after" => args.after = bytes,
                b"link_before" => args.link_before = bytes,
                b"link_after" => args.link_after = bytes,
                b"items_wrap" => args.items_wrap = bytes,
                b"item_spacing" => args.item_spacing = bytes,
                b"depth" => args.depth = value.to_int(),
                b"theme_location" => args.theme_location = bytes,
                _ => {}
            }
        }
        args.array = array;
        args
    }

    /// `(object) $args`, with `menu` the menu found when it was empty.
    fn object(&self, menu: &Term) -> Value {
        let mut properties = self.array.clone();
        for (key, value) in &mut properties {
            if key.to_php_string() == b"menu" && value.is_empty() {
                *value = wp_term("nav_menu", menu);
            }
        }
        Value::Object {
            class: b"stdClass".to_vec(),
            properties,
        }
    }
}

/// A term as `WP_Term`, but `term_group` and `term_taxonomy_id`, not read.
pub(crate) fn wp_term(taxonomy: &str, term: &Term) -> Value {
    Value::Object {
        class: b"WP_Term".to_vec(),
        properties: term_properties(taxonomy, term),
    }
}

/// The properties of [`wp_term`].
pub(crate) fn term_properties(taxonomy: &str, term: &Term) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    [
        ("term_id", Value::Int(term.id.cast_signed())),
        ("name", text(&term.name)),
        ("slug", text(&term.slug)),
        ("taxonomy", text(taxonomy.as_bytes())),
        ("description", text(&term.description)),
        ("parent", Value::Int(term.parent.cast_signed())),
        ("count", Value::Int(term.count.cast_signed())),
        ("filter", text(b"raw")),
    ]
    .map(|(name, value)| (Key::String(name.into()), value))
    .into()
}

/// What `wp_nav_menu()` answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavMenu {
    /// The menu's markup.
    Printed(Vec<u8>),
    /// `false`: no menu, or no items to print.
    False,
    /// No menu to print: `wp_page_menu()` prints the pages from these
    /// arguments, as `(array) $args`.
    PageMenu(Vec<(Key, Value)>),
    /// A fallback, an item or a format that is not ported.
    NotPorted,
}

/// Why `menu()` stops: what is not ported, or the fallback callback.
enum Stop {
    NotPorted,
    PageMenu,
}

impl From<NotPorted> for Stop {
    fn from(_: NotPorted) -> Stop {
        Stop::NotPorted
    }
}

/// What the request printed before, which `wp_nav_menu()`'s static list
/// and `_nav_menu_item_id_use_once()`'s keep from being printed twice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    /// The menus' IDs.
    menus: Vec<Vec<u8>>,
    /// The items whose `id` attribute was printed.
    items: Vec<u64>,
}

/// `wp_nav_menu( $args )` with `echo` false, after what `printed` lists.
pub fn wp_nav_menu(
    site: &dyn Site,
    request: &Request,
    args: &NavMenuArgs,
    printed: &mut Printed,
) -> NavMenu {
    match menu(site, request, args, printed) {
        Ok(Some(markup)) => NavMenu::Printed(markup),
        Ok(None) => NavMenu::False,
        Err(Stop::PageMenu) => NavMenu::PageMenu(args.array.clone()),
        Err(Stop::NotPorted) => NavMenu::NotPorted,
    }
}

fn menu(
    site: &dyn Site,
    request: &Request,
    args: &NavMenuArgs,
    printed: &mut Printed,
) -> Result<Option<Vec<u8>>, Stop> {
    let all = site.taxonomy_terms("nav_menu");
    let location = String::from_utf8_lossy(&args.theme_location);
    let located = !is_empty_string(&args.theme_location);
    let mut menu = menu_object(&all, &args.menu);
    if menu.is_none() && located {
        menu = located_menu(site, &all, &location);
    }
    let mut items = None;
    if menu.is_none() && !located {
        for candidate in nav_menus(site, all) {
            let found = menu_items(site, &candidate)?.unwrap_or_default();
            let has_items = !found.is_empty();
            items = Some(found);
            if has_items {
                menu = Some(candidate);
                break;
            }
        }
    }
    if let (Some(menu), None) = (&menu, &items) {
        items = Some(menu_items(site, menu)?.unwrap_or_default());
    }
    let empty = items.as_ref().is_some_and(Vec::is_empty);
    if (menu.is_none() || (empty && !located)) && args.fallback {
        return Err(if args.page_menu {
            Stop::PageMenu
        } else {
            Stop::NotPorted
        });
    }
    let Some(menu) = menu else {
        return Ok(None);
    };
    let mut items = items.unwrap_or_default();
    let spacing = Spacing::of(args);
    let container = shows_container(args).then(|| container_tag(args, &menu));
    context::apply(site, request, &mut items);
    let object = args.object(&menu);
    let mut walker = Walker {
        args,
        object: &object,
        spacing,
        privacy_policy: privacy_policy_url(site),
        used: std::mem::take(&mut printed.items),
    };
    let items = menu_objects::filtered(sorted(items), &object);
    let walked = walker.walk(items, args.depth);
    printed.items = walker.used;
    if !within(walked.len(), 0) {
        return Err(Stop::NotPorted);
    }
    let wrap_id = wrap_id(args, &menu, &printed.menus).ok_or(Stop::NotPorted)?;
    printed.menus.push(wrap_id.clone());
    let walked = text_filter("wp_nav_menu_items", walked, &object);
    let slugged = format!("wp_nav_menu_{}_items", String::from_utf8_lossy(&menu.slug));
    let walked = text_filter(&slugged, walked, &object);
    if is_empty_string(&walked) {
        return Ok(None);
    }
    let wrap_class = if is_empty_string(&args.menu_class) {
        &[][..]
    } else {
        &args.menu_class
    };
    let wrapped = sprintf(
        &args.items_wrap,
        &[
            esc_attr(&wrap_id).as_bytes(),
            esc_attr(wrap_class).as_bytes(),
            &walked,
        ],
    )
    .ok_or(Stop::NotPorted)?;
    let markup = match container {
        Some(open) => [open, wrapped, [b"</", &args.container[..], b">"].concat()].concat(),
        None => wrapped,
    };
    let markup = text_filter("wp_nav_menu", markup, &object);
    Ok(Some(refresh::marked(markup, &args.array)))
}

/// `apply_filters( $hook, $text, $args )` of the menu's markup.
fn text_filter(hook: &str, text: Vec<u8>, args: &Value) -> Vec<u8> {
    let filtered = apply_filters_among(hook, Value::String(text), &[args], Vec::new());
    filtered.to_php_string()
}

/// Whether `container` is among `wp_nav_menu_container_allowedtags`.
fn shows_container(args: &NavMenuArgs) -> bool {
    if is_empty_string(&args.container) {
        return false;
    }
    let tags = ["div", "nav"].map(|tag| Value::String(tag.as_bytes().to_vec()));
    let tags = Value::Array((0..).zip(tags).map(|(n, tag)| (Key::Int(n), tag)).collect());
    let allowed = apply_filters_among("wp_nav_menu_container_allowedtags", tags, &[], Vec::new());
    let container = Value::String(args.container.clone());
    let allowed = allowed.as_array().unwrap_or_default();
    allowed.iter().any(|(_, tag)| *tag == container)
}

/// `wp_get_nav_menus()`: every menu, by name.
fn nav_menus(site: &dyn Site, mut all: Vec<Term>) -> Vec<Term> {
    all.sort_by_key(|menu| menu.name.to_ascii_lowercase());
    let args = [
        ("taxonomy".to_string(), Value::String(b"nav_menu".to_vec())),
        ("hide_empty".to_string(), Value::Bool(false)),
        ("orderby".to_string(), Value::String(b"name".to_vec())),
    ];
    site.hooks().wp_get_nav_menus(all, &args)
}

/// The container's opening tag.
fn container_tag(args: &NavMenuArgs, menu: &Term) -> Vec<u8> {
    let attr = |name: &str, value: &[u8]| format!(" {name}=\"{}\"", esc_attr(value)).into_bytes();
    let id = match args.container_id.as_slice() {
        b"" | b"0" => Vec::new(),
        id => attr("id", id),
    };
    let class = match args.container_class.as_slice() {
        b"" | b"0" => [b" class=\"menu-", &menu.slug[..], b"-container\""].concat(),
        class => attr("class", class),
    };
    let label = &args.container_aria_label;
    let aria = if args.container == b"nav" && !is_empty_string(label) {
        attr("aria-label", label)
    } else {
        Vec::new()
    };
    [&b"<"[..], &args.container, &id, &class, &aria, b">"].concat()
}

/// The items as `wp_nav_menu()` keys them by their menu order, which
/// `wp_get_nav_menu_items()` counted from 1: an item of its own parent is
/// at the top, and one with children gets `menu-item-has-children`.
fn sorted(mut sorted: Vec<NavMenuItem>) -> Vec<NavMenuItem> {
    for item in &mut sorted {
        if item.menu_item_parent == item.id.cast_signed().to_string().as_bytes() {
            item.menu_item_parent = b"0".to_vec();
        }
    }
    let parents: Vec<Vec<u8>> = sorted
        .iter()
        .map(|item| item.menu_item_parent.clone())
        .filter(|parent| !is_empty_string(parent))
        .collect();
    for item in &mut sorted {
        if parents.contains(&item.id.cast_signed().to_string().into_bytes()) {
            item.classes.push(b"menu-item-has-children".to_vec());
        }
    }
    sorted
}

/// The menu's ID: `menu_id`, else `menu-{slug}` made unique among those
/// printed before by a number at its end; `None` past PHP's integers,
/// where it counts in floats.
fn wrap_id(args: &NavMenuArgs, menu: &Term, printed: &[Vec<u8>]) -> Option<Vec<u8>> {
    if !is_empty_string(&args.menu_id) {
        return Some(args.menu_id.clone());
    }
    let mut id = [b"menu-", &menu.slug[..]].concat();
    while printed.contains(&id) {
        id = match number_at_end(&id) {
            Some((stem, number)) => {
                let next = number.parse::<i64>().ok()?.checked_add(1)?;
                [stem, next.to_string().as_bytes()].concat()
            }
            None => [&id[..], b"-1"].concat(),
        };
    }
    Some(id)
}

/// `#-(\d+)$#`: what comes before the digits, and the digits.
fn number_at_end(id: &[u8]) -> Option<(&[u8], &str)> {
    let digits = id.iter().rev().take_while(|b| b.is_ascii_digit()).count();
    let (stem, number) = id.split_at(id.len() - digits);
    let number = std::str::from_utf8(number).ok().filter(|n| !n.is_empty())?;
    stem.ends_with(b"-").then_some((stem, number))
}

/// `get_privacy_policy_url()`: the published privacy policy page's link.
pub fn privacy_policy_url(site: &dyn Site) -> Vec<u8> {
    let option = site
        .option("wp_page_for_privacy_policy")
        .unwrap_or_default();
    let id = u64::try_from(Value::String(option).to_int()).unwrap_or_default();
    let page = site.post(id).filter(|page| page.status == "publish");
    page.map(|page| permalink(site, &page)).unwrap_or_default()
}

/// The tab and line feed `item_spacing` gives the markup.
#[derive(Clone, Copy)]
struct Spacing {
    tab: &'static [u8],
    line: &'static [u8],
}

impl Spacing {
    fn of(args: &NavMenuArgs) -> Spacing {
        match args.item_spacing.as_slice() {
            b"discard" => Spacing {
                tab: b"",
                line: b"",
            },
            _ => Spacing {
                tab: b"\t",
                line: b"\n",
            },
        }
    }

    fn indent(self, depth: usize) -> Vec<u8> {
        self.tab.repeat(depth)
    }
}

/// `Walker_Nav_Menu` over one menu.
struct Walker<'a> {
    args: &'a NavMenuArgs,
    /// The arguments as its hooks are handed them.
    object: &'a Value,
    spacing: Spacing,
    privacy_policy: Vec<u8>,
    /// The items whose `id` was printed.
    used: Vec<u64>,
}

/// The items under one parent, keyed by `menu_item_parent` as PHP keys an
/// array: in the order the first of each was met.
type Children = Vec<(Vec<u8>, Vec<NavMenuItem>)>;

impl Walker<'_> {
    /// `Walker::walk( $elements, $max_depth )`.
    fn walk(&mut self, items: Vec<NavMenuItem>, max_depth: i64) -> Vec<u8> {
        let mut out = Vec::new();
        if max_depth < -1 || items.is_empty() {
            return out;
        }
        if max_depth == -1 {
            for item in &items {
                self.element(item, &mut Vec::new(), 1, 0, &mut out);
            }
            return out;
        }
        let top_parent = if items
            .iter()
            .any(|item| is_empty_string(&item.menu_item_parent))
        {
            None
        } else {
            crate::pages::walk_root(&items, |item| {
                (
                    item.db_id.to_string().into_bytes(),
                    item.menu_item_parent.clone(),
                )
            })
        };
        let mut top = Vec::new();
        let mut children: Children = Vec::new();
        for item in items {
            let at_top = match &top_parent {
                None => is_empty_string(&item.menu_item_parent),
                Some(parent) => item.menu_item_parent == *parent,
            };
            if at_top {
                top.push(item);
                continue;
            }
            match children
                .iter_mut()
                .find(|(key, _)| *key == item.menu_item_parent)
            {
                Some((_, under)) => under.push(item),
                None => children.push((item.menu_item_parent.clone(), vec![item])),
            }
        }
        for item in &top {
            self.element(item, &mut children, max_depth, 0, &mut out);
        }
        if max_depth == 0 {
            for (_, orphans) in std::mem::take(&mut children) {
                for orphan in &orphans {
                    self.element(orphan, &mut Vec::new(), 1, 0, &mut out);
                }
            }
        }
        out
    }

    /// `Walker::display_element()`; nothing once the menu is past what may be
    /// printed.
    fn element(
        &mut self,
        item: &NavMenuItem,
        children: &mut Children,
        max_depth: i64,
        depth: usize,
        out: &mut Vec<u8>,
    ) {
        if !within(out.len(), 0) {
            return;
        }
        self.start_el(item, depth, out);
        let id = item.db_id.cast_signed().to_string().into_bytes();
        let deeper = (max_depth == 0 || max_depth > i64::try_from(depth).unwrap_or(i64::MAX) + 1)
            && depth < crate::pages::MAX_TREE_DEPTH;
        let at = children.iter().position(|(key, _)| *key == id);
        if let Some(at) = at.filter(|_| deeper) {
            let (_, under) = children.remove(at);
            let indent = self.spacing.indent(depth);
            let line = self.spacing.line;
            let ul = self.start_lvl(depth);
            out.extend([line, &indent, b"<ul", &ul, b">", line].concat());
            for child in &under {
                self.element(child, children, max_depth, depth + 1, out);
            }
            out.extend([&indent[..], b"</ul>", line].concat());
        }
        out.extend([&b"</li>"[..], self.spacing.line].concat());
    }

    /// `Walker_Nav_Menu::start_lvl()`'s attributes.
    fn start_lvl(&self, depth: usize) -> Vec<u8> {
        let depth = Value::Int(i64::try_from(depth).unwrap_or(i64::MAX));
        let args: [&dyn Any; 2] = [self.object, &depth];
        let classes = apply_filters_among(
            "nav_menu_submenu_css_class",
            list(&[b"sub-menu"]),
            &args,
            Vec::new(),
        );
        let atts = attributes(&[("class", Value::String(implode(&classes)))]);
        let atts = apply_filters_among("nav_menu_submenu_attributes", atts, &args, Vec::new());
        build_atts(&atts)
    }

    /// `Walker_Nav_Menu::start_el()`.
    fn start_el(&mut self, item: &NavMenuItem, depth: usize, out: &mut Vec<u8>) {
        let at = Value::Int(i64::try_from(depth).unwrap_or(i64::MAX));
        let own = item_args(self.object, item, &at);
        let args = own.as_ref().map_or(self.args, |(args, _)| args);
        let object = own.as_ref().map_or(self.object, |(_, object)| object);
        // The item, the arguments and the depth, as most of its filters take them.
        let given = || vec![item_object(item), object.clone(), at.clone()];
        let own = format!("menu-item-{}", item.id.cast_signed()).into_bytes();
        let mut classes = Vec::new();
        for (class, n) in item.classes.iter().chain([&own]).zip(0..) {
            classes.push((Key::Int(n), Value::String(class.clone())));
        }
        classes.retain(|(_, class)| !class.is_empty());
        // `wp_nav_menu_remove_menu_item_has_children_class()`: none at the
        // depth printed last, which is every depth for -1.
        let last = i64::try_from(depth).is_ok_and(|depth| depth + 1 >= args.depth);
        let remove = move |classes: Value| {
            let mut all = classes.as_array().unwrap_or_default().to_vec();
            if args.depth != 0 && last {
                all.retain(|(_, class)| class.to_php_string() != b"menu-item-has-children");
            }
            Value::Array(all)
        };
        let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(remove))];
        let classes =
            apply_filters_among_with("nav_menu_css_class", Value::Array(classes), given, core);
        // `_nav_menu_item_id_use_once()`.
        let used = &mut self.used;
        let once = |id: Value| {
            let first = !used.contains(&item.id);
            used.push(item.id);
            if first { id } else { Value::String(Vec::new()) }
        };
        let core: Vec<CoreFilter<'_>> = vec![(10, Box::new(once))];
        let id =
            apply_filters_among_with("nav_menu_item_id", Value::String(own.clone()), given, core);
        let not_empty = |value: Value| {
            if value.is_empty() {
                Value::String(Vec::new())
            } else {
                value
            }
        };
        let li = attributes(&[
            ("id", not_empty(id)),
            ("class", not_empty(Value::String(implode(&classes)))),
        ]);
        let li = apply_filters_among_with("nav_menu_item_attributes", li, given, Vec::new());
        out.extend(self.spacing.indent(depth));
        out.extend([&b"<li"[..], &build_atts(&li), b">"].concat());
        let filtered = title_filters(&item.title, item.id.cast_signed());
        let title = text_with("nav_menu_item_title", filtered.clone(), given);
        let not_empty = |value: &[u8]| (!is_empty_string(value)).then(|| value.to_vec());
        let mut rel = not_empty(&item.xfn).unwrap_or_default();
        let url = item.url.as_deref().and_then(not_empty);
        if url.as_deref() == Some(&self.privacy_policy[..]) {
            rel = match rel.is_empty() {
                true => b"privacy-policy".to_vec(),
                false => [&rel[..], b" privacy-policy"].concat(),
            };
        }
        let lower = |text: &[u8]| php_trim(&text.to_ascii_lowercase()).to_vec();
        let attr_title = lower(&item.attr_title);
        let distinct = [&item.title, &filtered, &title]
            .iter()
            .all(|title| attr_title != lower(title));
        let text = |text: Vec<u8>| Value::String(text);
        let a = attributes(&[
            ("target", text(not_empty(&item.target).unwrap_or_default())),
            ("rel", text(rel)),
            ("href", text(url.unwrap_or_default())),
            (
                "aria-current",
                text(if item.current {
                    b"page".to_vec()
                } else {
                    Vec::new()
                }),
            ),
            (
                "title",
                text(
                    not_empty(&item.attr_title)
                        .filter(|_| distinct)
                        .unwrap_or_default(),
                ),
            ),
        ]);
        let a = apply_filters_among_with("nav_menu_link_attributes", a, given, Vec::new());
        let output = [
            &args.before[..],
            b"<a",
            &build_atts(&a),
            b">",
            &args.link_before,
            &title,
            &args.link_after,
            b"</a>",
            &args.after,
        ]
        .concat();
        let start = || vec![item_object(item), at.clone(), object.clone()];
        out.extend(text_with("walker_nav_menu_start_el", output, start));
    }
}

/// `apply_filters( 'nav_menu_item_args', $args, $menu_item, $depth )`: the
/// arguments an extension answers, read back, and as the later filters are
/// handed them. They cross as the array of their properties, which an
/// extension answers as one. None while no extension has a callback, or when
/// the answer is no array.
pub(super) fn item_args(
    object: &Value,
    item: &NavMenuItem,
    depth: &Value,
) -> Option<(NavMenuArgs, Value)> {
    let (class, properties) = match object {
        Value::Object { class, properties } if has_filter("nav_menu_item_args") => {
            (class, properties)
        }
        _ => return None,
    };
    let given = || vec![item_object(item), depth.clone()];
    let handed = Value::Array(properties.clone());
    let answer = apply_filters_among_with("nav_menu_item_args", handed, given, Vec::new());
    answer.as_array().map(|entries| {
        let object = Value::Object {
            class: class.clone(),
            properties: entries.to_vec(),
        };
        (NavMenuArgs::read(entries.to_vec()), object)
    })
}

/// A string filter of the walker's, with `args`.
fn text_with(hook: &str, text: Vec<u8>, args: impl FnOnce() -> Vec<Value>) -> Vec<u8> {
    apply_filters_among_with(hook, Value::String(text), args, Vec::new()).to_php_string()
}

/// A list of strings, keyed from 0.
fn list(items: &[&[u8]]) -> Value {
    Value::Array(
        (0..)
            .zip(items)
            .map(|(n, item)| (Key::Int(n), Value::String(item.to_vec())))
            .collect(),
    )
}

/// An array of attributes by name.
fn attributes(atts: &[(&str, Value)]) -> Value {
    Value::Array(
        atts.iter()
            .map(|(name, value)| (Key::String(name.as_bytes().to_vec()), value.clone()))
            .collect(),
    )
}

/// `implode( ' ', $classes )`.
fn implode(classes: &Value) -> Vec<u8> {
    let classes = classes.as_array().unwrap_or_default().iter();
    let classes: Vec<Vec<u8>> = classes.map(|(_, class)| class.to_php_string()).collect();
    classes.join(&b' ')
}

/// The item as `wp_setup_nav_menu_item()` leaves it: its post, then the
/// fields the function sets, in order.
pub fn nav_menu_item_fields(item: &NavMenuItem) -> Vec<(Key, Value)> {
    let text = |text: &[u8]| Value::String(text.to_vec());
    let url = item.url.as_deref().map_or(Value::Bool(false), text);
    let mut properties = wp_post_fields(&item.post);
    let mut add = |name: &str, value: Value| properties.push((Key::String(name.into()), value));
    add("db_id", Value::Int(item.db_id.cast_signed()));
    add("menu_item_parent", text(&item.menu_item_parent));
    add("object_id", text(&item.object_id));
    add("object", text(&item.object));
    add("type", text(&item.kind));
    let (label, title) = (text(&item.type_label), text(&item.title));
    let set = match item.kind.as_slice() {
        b"post_type_archive" => [("title", title), ("type_label", label), ("url", url)],
        b"custom" => [("type_label", label), ("title", title), ("url", url)],
        _ => [("type_label", label), ("url", url), ("title", title)],
    };
    for (name, value) in set {
        add(name, value);
    }
    add("target", text(&item.target));
    add("attr_title", text(&item.attr_title));
    add("description", text(&item.description));
    let classes: Vec<&[u8]> = item.classes.iter().map(Vec::as_slice).collect();
    add("classes", list(&classes));
    add("xfn", text(&item.xfn));
    properties
}

/// The item as `Walker_Nav_Menu`'s filters are handed it, with what the
/// request's context set.
pub(super) fn item_object(item: &NavMenuItem) -> Value {
    let mut properties = nav_menu_item_fields(item);
    for (name, value) in [
        ("current", item.current),
        ("current_item_ancestor", item.current_item_ancestor),
        ("current_item_parent", item.current_item_parent),
    ] {
        properties.push((Key::String(name.into()), Value::Bool(value)));
    }
    properties.extend(item.extra.iter().cloned());
    Value::Object {
        class: b"WP_Post".to_vec(),
        properties,
    }
}

/// `Walker_Nav_Menu::build_atts()`: the scalar attributes that are neither
/// false nor empty, `href` through `esc_url()` and the rest `esc_attr()`.
fn build_atts(atts: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, value) in atts.as_array().unwrap_or_default() {
        let scalar = matches!(
            value,
            Value::Bool(true) | Value::Int(_) | Value::Float(_) | Value::String(_)
        );
        let value = value.to_php_string();
        if !scalar || value.is_empty() {
            continue;
        }
        let name = name.to_php_string();
        let value = match &name[..] {
            b"href" => esc_url(&value),
            _ => esc_attr(&value).into_bytes(),
        };
        out.extend([b" ", &name[..], b"=\"", &value, b"\""].concat());
    }
    out
}
