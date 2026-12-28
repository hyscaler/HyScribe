// SPDX-License-Identifier: AGPL-3.0-or-later

//! The admin menu: `wp-admin/menu.php`, `wp-admin/includes/menu.php` and
//! `_wp_menu_output()`, for a single site with a block theme and the
//! extensions' admin pages (SDK 0.4). Links drop `.php`, as hs-admin's
//! screens do (ADR 0008).

use std::cmp::Ordering;

use hyscribe_kses::{esc_attr, esc_html, esc_url, sanitize_html_class};
use hyscribe_model::hooks::{apply_filters, apply_filters_among_untyped};

use crate::icons::{admin_icon_name_for_dashicon, is_valid_icon_name, wp_get_icon};
use crate::own_taxonomies::TaxonomyScreen;
use crate::own_types::OwnType;
use crate::text;
use hyscribe_phpser::{Value, add_query_arg, float_to_string, md5, strnatcasecmp};
use hyscribe_render::formatting::{sanitize_title, wptexturize};
use hyscribe_render::number_format;

/// What the menu asks of the user and the site.
pub trait MenuUser {
    /// `current_user_can( $cap )`.
    fn can(&self, cap: &str) -> bool;
    /// `wp_count_comments()->moderated`.
    fn moderated_comments(&self) -> u64;
    /// `get_transient( $name )`, as stored.
    fn transient(&self, name: &str) -> Option<Vec<u8>>;
    /// The active extensions' admin pages, in the order added.
    fn plugin_pages(&self) -> Vec<PluginPage>;
    /// The entries the active extensions take out with
    /// `remove_submenu_page()`, each with its menu.
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Whether the active theme has the classic Widgets screen, which
    /// [`crate::widgets::classic_screen`] answers.
    fn classic_widgets(&self) -> bool {
        false
    }
    /// The post types and taxonomies the active extensions registered.
    fn own_types(&self) -> Vec<OwnType>;
    /// The taxonomies the active extensions registered, with the screens
    /// of their terms.
    fn own_taxonomies(&self) -> Vec<TaxonomyScreen>;
    /// Whether the active theme has the Menus screen, which
    /// [`crate::nav_menus::supported`] answers.
    fn classic_menus(&self) -> bool {
        false
    }
    /// The Site Editor's file for the classic theme that runs, as
    /// [`crate::site_editor::classic_file`] names it.
    fn classic_editor(&self) -> Option<&'static str> {
        None
    }
    /// `current_theme_supports( $feature )`, of the features the Customizer
    /// has a control for.
    fn theme_supports(&self, _feature: &str) -> bool {
        false
    }
    /// `has_action( 'customize_register' )`, which brings the Customizer's
    /// links to a block theme's site.
    fn customizes(&self) -> bool {
        false
    }
}

/// An extension's admin page (SDK 0.4), as `add_menu_page()` or
/// `add_submenu_page()` added it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginPage {
    /// The parent's file or slug; none for a top level page.
    pub parent: Option<String>,
    /// `$page_title`, markup.
    pub page_title: String,
    /// `$menu_title`, markup.
    pub menu_title: String,
    /// `$capability`.
    pub capability: String,
    /// `$menu_slug`.
    pub slug: String,
    /// A top level page's icon: a `dashicons-*` class, or empty.
    pub icon: String,
    /// `$position`.
    pub position: Option<f64>,
}

/// The Site Health count: the critical issues of the last cached check,
/// printed as PHP prints them but escaped, which PHP leaves out.
fn site_health_count(user: &dyn MenuUser) -> String {
    if !user.can("view_site_health_checks") {
        return String::new();
    }
    let result = user
        .transient("health-check-site-status-result")
        .unwrap_or_default();
    let critical = match hyscribe_phpser::json_decode(&result) {
        Some(issues) if issues.as_array().is_some_and(|issues| !issues.is_empty()) => {
            issues.get_str("critical").cloned().unwrap_or(Value::Null)
        }
        _ => Value::Int(0),
    };
    let class = esc_attr(&critical.to_php_string());
    // `number_format()` rounds half away from zero.
    let number = number_format(critical.to_float().round() as i128);
    format!(
        "<span class=\"menu-counter site-health-counter count-{class}\"><span class=\"count\">{number}</span></span>"
    )
}

/// The admin screen the menu is shown on, as the screen's file sets it up.
pub struct Screen<'a> {
    /// `$pagenow`, the screen's file: `edit.php`.
    pub pagenow: &'a str,
    /// `$typenow`, the post type it lists or edits.
    pub typenow: &'a str,
    /// `$taxnow`, the taxonomy it lists or edits, empty for none.
    pub taxonomy: &'a str,
    /// `$parent_file`, if the screen sets one. PHP checks access before the
    /// screen's file runs, so the check starts without it.
    pub parent_file: Option<&'a str>,
    /// `$submenu_file`, if the screen sets one.
    pub submenu_file: Option<&'a str>,
    /// `$plugin_page`: the `page` an extension's admin page is asked by.
    pub plugin_page: Option<&'a str>,
}

/// A `$menu` entry: title, capability, slug, classes, ID and icon.
struct Item {
    title: String,
    cap: String,
    slug: String,
    classes: String,
    id: String,
    icon: String,
}

/// A `$submenu` entry: title, capability, slug and classes.
#[derive(Clone)]
struct Sub {
    title: String,
    cap: String,
    slug: String,
    classes: &'static str,
}

fn item(title: &str, cap: &str, slug: &str, classes: &str, id: &str, icon: &str) -> Item {
    Item {
        title: title.into(),
        cap: cap.into(),
        slug: slug.into(),
        classes: classes.into(),
        id: id.into(),
        icon: icon.into(),
    }
}

fn separator(slug: &str) -> Item {
    item("", "read", slug, "wp-menu-separator", "", "")
}

fn sub(title: &str, cap: &str, slug: &str) -> Sub {
    Sub {
        title: title.into(),
        cap: cap.into(),
        slug: slug.into(),
        classes: "",
    }
}

/// An entry that leads to the Customizer.
fn customizer(title: &str, cap: &str, slug: &str) -> Sub {
    Sub {
        classes: "hide-if-no-customize",
        ..sub(title, cap, slug)
    }
}

/// `$submenu`: parents in the order they were first added.
#[derive(Default)]
struct Submenu(Vec<(String, Vec<Sub>)>);

impl Submenu {
    fn add(&mut self, parent: &str, entry: Sub) {
        self.put(parent, None, entry);
    }

    /// Adds `entry` under `parent`, at `at` among its entries or last.
    fn put(&mut self, parent: &str, at: Option<usize>, entry: Sub) {
        match self.0.iter_mut().find(|(p, _)| p == parent) {
            Some((_, entries)) => entries.insert(at.unwrap_or(entries.len()), entry),
            None => self.0.push((parent.into(), vec![entry])),
        }
    }

    fn get(&self, parent: &str) -> &[Sub] {
        self.0
            .iter()
            .find(|(p, _)| p == parent)
            .map_or(&[], |(_, entries)| entries)
    }

    fn take(&mut self, parent: &str) -> Vec<Sub> {
        self.0
            .iter()
            .position(|(p, _)| p == parent)
            .map(|at| self.0.remove(at).1)
            .unwrap_or_default()
    }
}

/// What the menu is built into, with what the user was denied, the hook
/// names of the menus (`$admin_page_hooks`), the parents that moved
/// (`$_wp_real_parent_file`) and the extensions' pages: those registered
/// (`$_registered_pages`) and those with a callback for the user.
#[derive(Default)]
struct Menu {
    items: Vec<(f64, Item)>,
    submenu: Submenu,
    menu_nopriv: Vec<String>,
    submenu_nopriv: Vec<(String, String)>,
    /// The entries `remove_submenu_page()` took out, each with its menu: who
    /// may open one stays as it was, where PHP refuses a plugin's page.
    hidden: Vec<(String, Sub)>,
    page_hooks: Vec<(String, String)>,
    real_parents: Vec<(String, String)>,
    registered: Vec<String>,
    actions: Vec<String>,
    /// The screen's parent, which a page asked under `admin.php` takes.
    parent: String,
    /// `$_parent_pages`: each page added and its parent, none at the top.
    parent_pages: Vec<(String, Option<String>)>,
}

impl Menu {
    fn submenu_denied(&self, parent: &str, page: &str) -> bool {
        self.submenu_nopriv
            .iter()
            .any(|(p, s)| p == parent && s == page)
    }

    fn page_hook(&self, slug: &str) -> Option<&str> {
        let found = self.page_hooks.iter().find(|(menu, _)| menu == slug);
        found.map(|(_, hook)| hook.as_str())
    }

    /// `$_wp_real_parent_file[ $parent ] ?? $parent`.
    fn real_parent<'a>(&'a self, parent: &'a str) -> &'a str {
        let found = self.real_parents.iter().find(|(old, _)| old == parent);
        found.map_or(parent, |(_, new)| new.as_str())
    }

    /// `get_plugin_page_hookname( $plugin_page, $parent_page )`: under no
    /// parent or `admin.php`, the screen's parent's type.
    fn hookname(&self, plugin_page: &str, parent_page: &str) -> String {
        let parent = match parent_page {
            "" | "admin.php" => &self.parent,
            parent => self.real_parent(parent),
        };
        let page_type = match self.page_hook(plugin_page) {
            Some(_) => "toplevel",
            None => self.page_hook(parent).unwrap_or("admin"),
        };
        format!("{page_type}_page_{}", plugin_page.replace(".php", ""))
    }

    /// `get_plugin_page_hook()`: the hook name, when a page's callback is on it.
    fn plugin_hook(&self, plugin_page: &str, parent_page: &str) -> Option<String> {
        let hook = self.hookname(plugin_page, parent_page);
        self.actions.contains(&hook).then_some(hook)
    }
}

/// `$admin_page_hooks` of the core menus: a menu's file, or the post type
/// it lists, as `sanitize_title()` makes it, under its older names.
fn core_page_hooks(items: &[(f64, Item)]) -> Vec<(String, String)> {
    let compat = [
        ("index", "dashboard"),
        ("edit", "posts"),
        ("post", "posts"),
        ("upload", "media"),
        ("link-manager", "links"),
        ("edit-pages", "pages"),
        ("page", "pages"),
        ("edit-comments", "comments"),
        ("options-general", "settings"),
        ("themes", "appearance"),
    ];
    let mut hooks = Vec::new();
    for (_, item) in items {
        let (file, query) = item.slug.split_once('?').unwrap_or((&item.slug, ""));
        let name = query.strip_prefix("post_type=").unwrap_or(file);
        let name = name.strip_suffix(".php").unwrap_or(name);
        let name = String::from_utf8_lossy(&sanitize_title(name.as_bytes())).into_owned();
        let found = compat.iter().find(|(old, _)| *old == name);
        hooks.push((
            item.slug.clone(),
            found.map_or(name, |(_, new)| new.to_string()),
        ));
    }
    hooks
}

/// `add_menu_page()` and `add_submenu_page()` of the extensions' pages, run
/// where `admin_menu` fires.
fn add_plugin_pages(menu: &mut Menu, user: &dyn MenuUser) {
    for page in user.plugin_pages() {
        match page.parent.as_deref() {
            None => add_menu_page(menu, user, page),
            Some(parent) => {
                let parent = menu.real_parent(parent).to_string();
                add_submenu_page(menu, user, &parent, page);
            }
        }
    }
}

fn add_menu_page(menu: &mut Menu, user: &dyn MenuUser, page: PluginPage) {
    let title = sanitize_title(page.menu_title.as_bytes());
    let title = String::from_utf8_lossy(&title).into_owned();
    menu.page_hooks.push((page.slug.clone(), title));
    let hookname = menu.hookname(&page.slug, "");
    if user.can(&page.capability) {
        menu.actions.push(hookname.clone());
    }
    let (icon, icon_class) = match page.icon.as_str() {
        "" => ("dashicons-admin-generic", "menu-icon-generic "),
        icon => (icon, ""),
    };
    let classes = format!("menu-top {icon_class}{hookname}");
    let new = item(
        &page.menu_title,
        &page.capability,
        &page.slug,
        &classes,
        &hookname,
        icon,
    );
    let integers = menu
        .items
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| key.fract() == 0.0);
    // `$menu[] = ...`: past the largest integer key.
    let next = integers.max_by(f64::total_cmp).map_or(0.0, |max| max + 1.0);
    let key = match page.position {
        None => next,
        Some(position) if menu.items.iter().any(|(key, _)| *key == position) => {
            // `base_convert( substr( md5( $menu_slug . $menu_title ), -4 ), 16, 10 ) * 0.00001`.
            let hash = md5(format!("{}{}", page.slug, page.menu_title).as_bytes());
            let tail = hash.get(hash.len().saturating_sub(4)..).unwrap_or_default();
            let tail = u16::from_str_radix(tail, 16).unwrap_or_default();
            position + f64::from(tail) * 0.00001
        }
        Some(position) => position,
    };
    menu.items.push((key, new));
    menu.registered.push(hookname);
    menu.parent_pages.push((page.slug, None));
}

fn add_submenu_page(menu: &mut Menu, user: &dyn MenuUser, parent: &str, page: PluginPage) {
    if !user.can(&page.capability) {
        menu.submenu_nopriv.push((parent.into(), page.slug));
        return;
    }
    if menu.submenu.get(parent).is_empty() && page.slug != parent {
        let found = menu.items.iter().find(|(_, item)| item.slug == parent);
        if let Some((_, top)) = found.filter(|(_, top)| user.can(&top.cap)) {
            let first = sub(&top.title, &top.cap, &top.slug);
            menu.submenu.add(parent, first);
        }
    }
    let new = sub(&page.menu_title, &page.capability, &page.slug);
    let count = menu.submenu.get(parent).len();
    let position = page.position.map(|position| position.max(0.0) as usize);
    // A position past the last entry adds it last, as PHP appends it.
    menu.submenu
        .put(parent, position.map(|at| at.min(count)), new);
    let hookname = menu.hookname(&page.slug, parent);
    menu.actions.push(hookname.clone());
    menu.registered.push(hookname);
    menu.parent_pages.push((page.slug, Some(parent.into())));
}

/// The active theme as the Appearance menu shows it.
#[derive(Clone, Copy)]
pub enum Look {
    /// The bundled block theme.
    Block,
    /// A classic theme, or a missing one: whether its parent is the bundled
    /// theme, whose `theme.json` it has.
    Classic(bool),
}

/// `$current_theme_actions` of the Themes screen: the title and file of each
/// item of the Appearance menu with no button of its own there.
pub(crate) fn theme_actions(user: &dyn MenuUser, look: Look) -> Vec<(String, String)> {
    let mut menu = Registry::default();
    menu.appearance(user, look, "");
    let own = |file: &str| {
        ["themes.php", "site-editor.php"].contains(&file) || file.starts_with("customize.php")
    };
    let items = menu.submenu.get("themes.php").iter();
    items
        .filter(|item| !own(&item.slug) && user.can(&item.cap))
        .map(|item| (item.title.clone(), item.slug.clone()))
        .collect()
}

/// The menus `wp-admin/menu.php` registers, in its order.
#[derive(Default)]
struct Registry {
    items: Vec<(i32, Item)>,
    submenu: Submenu,
}

impl Registry {
    /// The Dashboard menu: Home, and Updates under the first update capability the user has.
    fn dashboard(&mut self, user: &dyn MenuUser) {
        self.items.push((
            2,
            item(
                "Dashboard",
                "read",
                "index.php",
                "menu-top menu-top-first menu-icon-dashboard",
                "menu-dashboard",
                "dashicons-dashboard",
            ),
        ));
        self.submenu
            .add("index.php", sub("Home", "read", "index.php"));
        // Nobody here may update anything, so nothing is counted.
        let updates = ["update_core", "update_plugins", "update_themes"]
            .into_iter()
            .find(|cap| user.can(cap))
            .unwrap_or("update_languages");
        let count =
            "<span class=\"update-plugins count-0\"><span class=\"update-count\">0</span></span>";
        self.submenu.add(
            "index.php",
            sub(&format!("Updates {count}"), updates, "update-core.php"),
        );
    }

    fn media(&mut self) {
        self.items.push((
            10,
            item(
                "Media",
                "upload_files",
                "upload.php",
                "menu-top menu-icon-media",
                "menu-media",
                "dashicons-admin-media",
            ),
        ));
        self.submenu
            .add("upload.php", sub("Library", "upload_files", "upload.php"));
        self.submenu.add(
            "upload.php",
            sub("Add Media File", "upload_files", "media-new.php"),
        );
    }

    fn links(&mut self) {
        self.items.push((
            15,
            item(
                "Links",
                "manage_links",
                "link-manager.php",
                "menu-top menu-icon-links",
                "menu-links",
                "dashicons-admin-links",
            ),
        ));
        self.submenu.add(
            "link-manager.php",
            sub("All Links", "manage_links", "link-manager.php"),
        );
        self.submenu.add(
            "link-manager.php",
            sub("Add Link", "manage_links", "link-add.php"),
        );
        self.submenu.add(
            "link-manager.php",
            sub(
                "Link Categories",
                "manage_categories",
                "edit-tags.php?taxonomy=link_category",
            ),
        );
    }

    /// The Comments menu, with the count awaiting moderation, for a user who may edit posts.
    fn comments(&mut self, user: &dyn MenuUser) {
        if user.can("edit_posts") {
            let moderated = user.moderated_comments();
            let number = number_format(moderated);
            let text = if moderated == 1 {
                "Comment"
            } else {
                "Comments"
            };
            let title = format!(
                "Comments <span class=\"awaiting-mod count-{moderated}\"><span class=\"pending-count\" aria-hidden=\"true\">{number}</span><span class=\"comments-in-moderation-text screen-reader-text\">{number} {text} in moderation</span></span>"
            );
            self.items.push((
                25,
                item(
                    &title,
                    "edit_posts",
                    "edit-comments.php",
                    "menu-top menu-icon-comments",
                    "menu-comments",
                    "dashicons-admin-comments",
                ),
            ));
        }
        self.submenu.add(
            "edit-comments.php",
            sub("All Comments", "edit_posts", "edit-comments.php"),
        );
    }

    /// The built in post types' menus, at their own positions.
    fn post_types(&mut self, user: &dyn MenuUser) {
        let taxonomies = user.own_taxonomies();
        self.items.push((
            5,
            item(
                "Posts",
                "edit_posts",
                "edit.php",
                "menu-top menu-icon-post open-if-no-js",
                "menu-posts",
                "dashicons-admin-post",
            ),
        ));
        self.submenu
            .add("edit.php", sub("All Posts", "edit_posts", "edit.php"));
        self.submenu
            .add("edit.php", sub("Add Post", "edit_posts", "post-new.php"));
        self.submenu.add(
            "edit.php",
            sub(
                "Categories",
                "manage_categories",
                "edit-tags.php?taxonomy=category",
            ),
        );
        self.submenu.add(
            "edit.php",
            sub(
                "Tags",
                "manage_post_tags",
                "edit-tags.php?taxonomy=post_tag",
            ),
        );
        self.own_taxonomy_items(&taxonomies, "post", "edit.php");
        self.items.push((
            20,
            item(
                "Pages",
                "edit_pages",
                "edit.php?post_type=page",
                "menu-top menu-icon-page",
                "menu-pages",
                "dashicons-admin-page",
            ),
        ));
        self.submenu.add(
            "edit.php?post_type=page",
            sub("All Pages", "edit_pages", "edit.php?post_type=page"),
        );
        self.submenu.add(
            "edit.php?post_type=page",
            sub("Add Page", "edit_pages", "post-new.php?post_type=page"),
        );
        self.own_taxonomy_items(&taxonomies, "page", "edit.php?post_type=page");
    }

    /// The menus of the extensions' post types with a menu of their own,
    /// at their positions, else after Comments, as `wp-admin/menu.php`
    /// adds them, with the submenus of their taxonomies.
    fn own_post_types(&mut self, user: &dyn MenuUser) {
        let taxonomies = user.own_taxonomies();
        let mut last = 25;
        for kind in user.own_types() {
            if !kind.own_menu {
                continue;
            }
            let mut position = kind.menu_position.unwrap_or_else(|| {
                last += 1;
                last
            });
            while self
                .items
                .iter()
                .any(|(key, _)| i64::from(*key) == position)
                || [59, 60, 65, 70, 75, 80, 85, 99].contains(&position)
            {
                position += 1;
            }
            let icon = match kind.menu_icon.as_deref() {
                Some(icon)
                    if icon.starts_with("data:image/svg+xml;base64,")
                        || icon.starts_with("dashicons-") =>
                {
                    icon.to_string()
                }
                Some(icon) => text(&esc_url(icon.as_bytes())),
                None => "dashicons-admin-post".into(),
            };
            let class = text(&sanitize_html_class(kind.name.as_bytes(), b""));
            let file = format!("edit.php?post_type={}", kind.name);
            let edit = kind.cap("edit_posts");
            self.items.push((
                i32::try_from(position).unwrap_or(i32::MAX),
                item(
                    &esc_attr(kind.labels.menu_name.as_bytes()),
                    &edit,
                    &file,
                    &format!("menu-top menu-icon-{class}"),
                    &format!("menu-posts-{class}"),
                    &icon,
                ),
            ));
            self.submenu.add(
                &file,
                sub(&esc_html(kind.labels.all_items.as_bytes()), &edit, &file),
            );
            self.submenu.add(
                &file,
                sub(
                    &esc_html(kind.labels.add_new_item.as_bytes()),
                    &kind.cap("create_posts"),
                    &format!("post-new.php?post_type={}", kind.name),
                ),
            );
            self.own_taxonomy_items(&taxonomies, &kind.name, &file);
        }
    }

    /// The items of the taxonomies of `post_type` under its menu `file`.
    fn own_taxonomy_items(&mut self, taxonomies: &[TaxonomyScreen], post_type: &str, file: &str) {
        for (title, cap, slug) in taxonomies
            .iter()
            .filter_map(|taxonomy| taxonomy.menu_item(post_type))
        {
            self.submenu.add(file, sub(&title, &cap, &slug));
        }
    }

    /// The Appearance menu of the active theme's `look`, its links to the
    /// Customizer returning to `back`, a URL-encoded path.
    fn appearance(&mut self, user: &dyn MenuUser, look: Look, back: &str) {
        let appearance = if user.can("switch_themes") {
            "switch_themes"
        } else {
            "edit_theme_options"
        };
        self.items.push((
            60,
            item(
                "Appearance",
                appearance,
                "themes.php",
                "menu-top menu-icon-appearance",
                "menu-appearance",
                "dashicons-admin-appearance",
            ),
        ));
        self.submenu
            .add("themes.php", sub("Themes ", appearance, "themes.php"));
        let block = matches!(look, Look::Block);
        let editor = match (block, user.classic_editor()) {
            (true, _) => Some(("Editor", "site-editor.php")),
            (_, Some("site-editor.php")) => Some(("Design", "site-editor.php")),
            (_, patterns) => patterns.map(|file| ("Patterns", file)),
        };
        if let Some((title, file)) = editor {
            self.submenu
                .add("themes.php", sub(title, "edit_theme_options", file));
        }
        let url = |focus: &str| {
            let url = format!("customize.php?return={back}{focus}");
            String::from_utf8_lossy(&esc_url(url.as_bytes())).into_owned()
        };
        // `wp_widgets_add_menu()` and `add_theme_page()`, which adds the custom
        // header and background, sort the menu: Customize before Fonts.
        let customize =
            (!block || user.customizes()).then(|| customizer("Customize", "customize", &url("")));
        let added = ["custom-header", "custom-background"];
        let sorted = user.theme_supports("widgets")
            || user.can("edit_theme_options") && added.iter().any(|name| user.theme_supports(name));
        if let Some(entry) = customize.clone().filter(|_| sorted) {
            self.submenu.add("themes.php", entry);
        }
        if user.classic_widgets() {
            self.submenu.add(
                "themes.php",
                sub("Widgets", "edit_theme_options", "widgets.php"),
            );
        }
        self.submenu.add(
            "themes.php",
            sub("Fonts", "edit_theme_options", "font-library.php"),
        );
        if let Some(entry) = customize.filter(|_| !sorted) {
            self.submenu.add("themes.php", entry);
        }
        if user.classic_menus() {
            self.submenu.add(
                "themes.php",
                sub("Menus", "edit_theme_options", "nav-menus.php"),
            );
        }
        for (title, feature, control) in [
            ("Header", "custom-header", "header_image"),
            ("Background", "custom-background", "background_image"),
        ] {
            if user.can("customize") && user.theme_supports(feature) {
                let url = url(&format!("&autofocus%5Bcontrol%5D={control}"));
                self.submenu
                    .add("themes.php", customizer(title, appearance, &url));
            }
        }
    }

    fn plugins(&mut self) {
        self.items.push((
            65,
            item(
                "Plugins ",
                "activate_plugins",
                "plugins.php",
                "menu-top menu-icon-plugins",
                "menu-plugins",
                "dashicons-admin-plugins",
            ),
        ));
        self.submenu.add(
            "plugins.php",
            sub("Installed Plugins", "activate_plugins", "plugins.php"),
        );
        self.submenu.add(
            "plugins.php",
            sub("Add Plugin", "install_plugins", "plugin-install.php"),
        );
    }

    /// The Users menu, or Profile for a user who may not list users.
    fn users(&mut self, user: &dyn MenuUser) {
        if user.can("list_users") {
            self.items.push((
                70,
                item(
                    "Users",
                    "list_users",
                    "users.php",
                    "menu-top menu-icon-users",
                    "menu-users",
                    "dashicons-admin-users",
                ),
            ));
            self.submenu
                .add("users.php", sub("All Users", "list_users", "users.php"));
            if user.can("create_users") {
                self.submenu
                    .add("users.php", sub("Add User", "create_users", "user-new.php"));
            }
            self.submenu
                .add("users.php", sub("Profile", "read", "profile.php"));
        } else {
            self.items.push((
                70,
                item(
                    "Profile",
                    "read",
                    "profile.php",
                    "menu-top menu-icon-users",
                    "menu-users",
                    "dashicons-admin-users",
                ),
            ));
            self.submenu
                .add("profile.php", sub("Profile", "read", "profile.php"));
            if user.can("create_users") {
                self.submenu.add(
                    "profile.php",
                    sub("Add User", "create_users", "user-new.php"),
                );
            }
        }
    }

    fn tools(&mut self, user: &dyn MenuUser) {
        self.items.push((
            75,
            item(
                "Tools",
                "edit_posts",
                "tools.php",
                "menu-top menu-icon-tools",
                "menu-tools",
                "dashicons-admin-tools",
            ),
        ));
        self.submenu.add(
            "tools.php",
            sub("Available Tools", "edit_posts", "tools.php"),
        );
        self.submenu
            .add("tools.php", sub("Import", "import", "import.php"));
        self.submenu
            .add("tools.php", sub("Export", "export", "export.php"));
        let health = format!("Site Health {}", site_health_count(user));
        self.submenu.add(
            "tools.php",
            sub(&health, "view_site_health_checks", "site-health.php"),
        );
        self.submenu.add(
            "tools.php",
            sub(
                "Export Personal Data",
                "export_others_personal_data",
                "export-personal-data.php",
            ),
        );
        self.submenu.add(
            "tools.php",
            sub(
                "Erase Personal Data",
                "erase_others_personal_data",
                "erase-personal-data.php",
            ),
        );
    }

    fn settings(&mut self) {
        self.items.push((
            80,
            item(
                "Settings",
                "manage_options",
                "options-general.php",
                "menu-top menu-icon-settings",
                "menu-settings",
                "dashicons-admin-settings",
            ),
        ));
        for (title, slug) in [
            ("General", "options-general.php"),
            ("Connectors", "options-connectors.php"),
            ("Writing", "options-writing.php"),
            ("Reading", "options-reading.php"),
            ("Discussion", "options-discussion.php"),
            ("Media", "options-media.php"),
            ("Permalinks", "options-permalink.php"),
        ] {
            self.submenu
                .add("options-general.php", sub(title, "manage_options", slug));
        }
        self.submenu.add(
            "options-general.php",
            sub("Privacy", "manage_privacy_options", "options-privacy.php"),
        );
    }
}

/// `wp-admin/menu.php` for the active theme's `look`, on the screen at
/// `back`, a URL-encoded path.
fn build(user: &dyn MenuUser, look: Look, back: &str) -> Menu {
    let mut registry = Registry::default();
    registry.dashboard(user);
    registry.items.push((4, separator("separator1")));
    registry.media();
    registry.links();
    registry.comments(user);
    registry.post_types(user);
    registry.own_post_types(user);
    registry.items.push((59, separator("separator2")));
    registry.appearance(user, look, back);
    registry.plugins();
    registry.users(user);
    registry.tools(user);
    registry.settings();
    registry.items.push((99, separator("separator-last")));
    let Registry { items, submenu } = registry;
    let items: Vec<(f64, Item)> = items
        .into_iter()
        .map(|(key, item)| (key as f64, item))
        .collect();
    Menu {
        page_hooks: core_page_hooks(&items),
        items,
        submenu,
        menu_nopriv: Vec::new(),
        submenu_nopriv: Vec::new(),
        hidden: Vec::new(),
        real_parents: Vec::new(),
        registered: Vec::new(),
        actions: Vec::new(),
        parent: String::new(),
        parent_pages: Vec::new(),
    }
}

/// `wp-admin/includes/menu.php`: what the user may not reach is taken out.
fn prune(menu: &mut Menu, user: &dyn MenuUser) {
    for (parent, entries) in &mut menu.submenu.0 {
        entries.retain(|entry| {
            let allowed = user.can(&entry.cap);
            if !allowed {
                menu.submenu_nopriv
                    .push((parent.clone(), entry.slug.clone()));
            }
            allowed
        });
    }
    menu.submenu.0.retain(|(_, entries)| !entries.is_empty());
    // A menu whose first submenu item is another file takes its place. PHP
    // also copies what was denied under it, which matters to no core page.
    let mut moves = Vec::new();
    for (_, item) in &mut menu.items {
        let first = menu.submenu.get(&item.slug).first().map(|s| s.slug.clone());
        if let Some(first) = first.filter(|first| *first != item.slug) {
            moves.push((std::mem::replace(&mut item.slug, first.clone()), first));
        }
    }
    for (old, first) in moves {
        for entry in menu.submenu.take(&old) {
            menu.submenu.add(&first, entry);
        }
        menu.real_parents.push((old, first));
    }
    add_plugin_pages(menu, user);
    for (parent, slug) in user.hidden_items() {
        let mut menus = menu.submenu.0.iter_mut();
        let entries = menus.find(|(menu, _)| *menu == parent);
        let found = entries.and_then(|(_, entries)| {
            let at = entries.iter().position(|entry| entry.slug == slug)?;
            Some(entries.remove(at))
        });
        menu.hidden.extend(found.map(|entry| (parent, entry)));
    }
    // The `admin_menu` hooks add the file editors, which nobody here may use.
    for slug in ["theme-editor.php", "plugin-editor.php"] {
        menu.submenu_nopriv.push(("tools.php".into(), slug.into()));
    }
    let mut kept = Vec::new();
    for (key, entry) in std::mem::take(&mut menu.items) {
        if !user.can(&entry.cap) {
            menu.menu_nopriv.push(entry.slug.clone());
        }
        let subs = menu.submenu.get(&entry.slug);
        if subs.len() == 1 && subs.first().is_some_and(|s| s.slug == entry.slug) {
            menu.submenu.take(&entry.slug);
        }
        if menu.submenu.get(&entry.slug).is_empty() && menu.menu_nopriv.contains(&entry.slug) {
            continue;
        }
        kept.push((key, entry));
    }
    // `uksort( $menu, 'strnatcasecmp' )`, in which 58.5 comes before 58.10.
    kept.sort_by(|(a, _), (b, _)| {
        let key = |at: &f64| float_to_string(*at).into_bytes();
        strnatcasecmp(&key(a), &key(b))
    });
    custom_order(&mut kept);
    // No separator after another, and none last.
    let mut tidy: Vec<(f64, Item)> = Vec::new();
    for (key, entry) in kept {
        let separator = entry.classes.contains("wp-menu-separator");
        let after_separator = tidy
            .last()
            .is_some_and(|(_, last)| last.classes.contains("wp-menu-separator"));
        if !(separator && after_separator) {
            tidy.push((key, entry));
        }
    }
    tidy.pop_if(|(_, last)| last.classes == "wp-menu-separator");
    menu.items = tidy;
}

/// The `custom_menu_order` and `menu_order` filters: the slugs as the menu
/// has them, passed on, and the items sorted by what comes back, those it
/// names first in its order, the others after in theirs. `usort()` numbers
/// the items from 0 again, so the first is the key 0 `add_menu_classes()`
/// looks for.
fn custom_order(items: &mut [(f64, Item)]) {
    let on = apply_filters_among_untyped("custom_menu_order", Value::Bool(false), Vec::new());
    if on.is_empty() {
        return;
    }
    let default: Vec<String> = items.iter().map(|(_, item)| item.slug.clone()).collect();
    let order = apply_filters("menu_order", default.clone(), &[]);
    // `array_flip()`: a slug named twice has its last place.
    let place = |list: &[String], slug: &str| list.iter().rposition(|name| name == slug);
    items.sort_by(|(_, a), (_, b)| {
        let (custom_a, custom_b) = (place(&order, &a.slug), place(&order, &b.slug));
        match (custom_a, custom_b) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => place(&default, &a.slug).cmp(&place(&default, &b.slug)),
        }
    });
    for (key, (at, _)) in items.iter_mut().enumerate() {
        *at = key as f64;
    }
}

/// `get_admin_page_parent()`: the parent file of the screen, which it also
/// sets as `$parent_file`.
fn admin_page_parent(menu: &Menu, screen: &Screen, parent_file: &mut String) -> String {
    if let Some(plugin_page) = screen.plugin_page {
        let top = menu.items.iter().any(|(_, item)| item.slug == plugin_page);
        if screen.pagenow == "admin.php"
            && (top || menu.menu_nopriv.iter().any(|m| m == plugin_page))
        {
            *parent_file = plugin_page.to_string();
            return menu.real_parent(plugin_page).to_string();
        }
        if menu.submenu_denied(screen.pagenow, plugin_page) {
            *parent_file = screen.pagenow.to_string();
            return menu.real_parent(screen.pagenow).to_string();
        }
    }
    let shown = menu.submenu.0.iter();
    let shown =
        shown.flat_map(|(parent, entries)| entries.iter().map(move |entry| (parent, entry)));
    let hidden = menu.hidden.iter().map(|(parent, entry)| (parent, entry));
    for (parent, entry) in shown.chain(hidden) {
        let typed = !screen.typenow.is_empty()
            && format!("{}?post_type={}", screen.pagenow, screen.typenow) == entry.slug;
        let plain = screen.typenow.is_empty()
            && screen.pagenow == entry.slug
            && (parent_file.is_empty() || !parent_file.contains('?'));
        let plugin = screen.plugin_page == Some(entry.slug.as_str());
        if typed || plain || plugin {
            *parent_file = parent.to_string();
            return parent.to_string();
        }
    }
    String::new()
}

/// `user_can_access_admin_page()`.
fn can_access(menu: &Menu, user: &dyn MenuUser, screen: &Screen, parent_file: &mut String) -> bool {
    let parent = admin_page_parent(menu, screen, parent_file);
    let page = screen.pagenow;
    let asked = screen.plugin_page.unwrap_or(page);
    if menu.submenu_denied(&parent, asked) {
        return false;
    }
    let registered = |plugin_page| {
        menu.registered
            .contains(&menu.hookname(plugin_page, &parent))
    };
    if screen
        .plugin_page
        .is_some_and(|plugin_page| !registered(plugin_page))
    {
        return false;
    }
    if parent.is_empty() {
        let denied = |name: &str| {
            menu.menu_nopriv.iter().any(|m| m == name)
                || menu.submenu_nopriv.iter().any(|(_, s)| s == name)
        };
        return !(denied(page) || screen.plugin_page.is_some_and(denied));
    }
    if screen.plugin_page == Some(parent.as_str()) && menu.menu_nopriv.contains(&parent) {
        return false;
    }
    let reached = |e: &&Sub| screen.plugin_page == Some(e.slug.as_str()) || e.slug == page;
    let hidden = menu.hidden.iter().filter(|(menu, _)| *menu == parent);
    let entries = menu.submenu.get(&parent).iter();
    let mut entries = entries.chain(hidden.map(|(_, entry)| entry));
    if let Some(entry) = entries.find(reached) {
        return user.can(&entry.cap);
    }
    menu.items
        .iter()
        .find(|(_, item)| item.slug == parent)
        .is_none_or(|(_, item)| user.can(&item.cap))
}

/// `add_menu_classes()`: the first and last of each group.
fn menu_classes(items: &mut [(f64, Item)]) {
    let count = items.len();
    let mut added = Vec::new();
    let (mut first_item, mut last) = (false, None);
    for (i, (key, item)) in items.iter().enumerate() {
        // The item at key 0 is the dashboard: first, and nothing more.
        if *key == 0.0 {
            added.push((i, "menu-top-first"));
            last = Some(i);
            continue;
        }
        if let (true, Some(last)) = (item.slug.starts_with("separator"), last) {
            first_item = true;
            added.push((last, "menu-top-last"));
            continue;
        }
        if first_item {
            first_item = false;
            added.push((i, "menu-top-first"));
        }
        if i + 1 == count {
            added.push((i, "menu-top-last"));
        }
        last = Some(i);
    }
    for (i, (_, item)) in items.iter_mut().enumerate() {
        for (_, class) in added.iter().filter(|(at, _)| *at == i) {
            add_class(&mut item.classes, class);
        }
    }
}

/// `add_cssclass()` on an item, which always has classes.
fn add_class(classes: &mut String, class: &str) {
    classes.push(' ');
    classes.push_str(class);
}

/// hs-admin's name for a `wp-admin` file, with its query: without `.php`
/// (ADR 0008).
pub fn link(file: &str) -> String {
    match file.split_once('?') {
        Some((path, query)) => format!("{}?{query}", path.strip_suffix(".php").unwrap_or(path)),
        None => file.strip_suffix(".php").unwrap_or(file).to_string(),
    }
}

/// What comes before an hs-admin screen's name in a link: the folder plain,
/// JSON-escaped or URL-encoded, or the attribute of a relative link.
const BEFORE_SCREEN: [&str; 7] = [
    "/hs-admin/",
    "\\/hs-admin\\/",
    "%2Fhs-admin%2F",
    "href=\"",
    "href='",
    "action=\"",
    "action='",
];

/// `html` with its links to hs-admin's screens as [`link`] makes them,
/// literal markup copied from `wp-admin` included: `edit.php?x` is `edit?x`.
pub fn clean_links(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find(['/', '\\', '%', 'h', 'a']) {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let Some(marker) = BEFORE_SCREEN.iter().find(|m| tail.starts_with(*m)) else {
            // The character found is ASCII.
            let (found, tail) = tail.split_at(1);
            out.push_str(found);
            rest = tail;
            continue;
        };
        let (marker, tail) = tail.split_at(marker.len());
        out.push_str(marker);
        let end = tail
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
            .unwrap_or(tail.len());
        let (name, tail) = tail.split_at(end);
        out.push_str(name);
        let after = tail.strip_prefix(".php").filter(|after| {
            !name.is_empty()
                && !after.starts_with(|c: char| c.is_ascii_alphanumeric() || "-_./".contains(c))
        });
        rest = after.unwrap_or(tail);
    }
    out.push_str(rest);
    out
}

/// `wp_enqueue_command_palette_assets()`'s menu commands: label, hs-admin
/// URL and name of each menu item the user may reach and its submenu; an
/// extension's page by `menu_page_url()`, `admin_url` making its URL, and
/// the Customizer returning to `back`, a URL-encoded path.
pub fn commands(
    user: &dyn MenuUser,
    look: Look,
    back: &str,
    admin_url: &dyn Fn(&str) -> String,
) -> Vec<(String, String, String)> {
    let mut menu = build(user, look, back);
    prune(&mut menu, user);
    // Every slug the menu holds without `.php` is an extension's page.
    let url = |slug: &str| {
        if slug.contains(".php") {
            return link(slug);
        }
        let found = menu.parent_pages.iter().find(|(page, _)| page == slug);
        let top = |parent: &str| menu.parent_pages.iter().any(|(page, _)| page == parent);
        let parent = found.and_then(|(_, parent)| parent.as_deref().filter(|parent| !top(parent)));
        let path = match parent {
            Some(parent) => {
                let page = [(&b"page"[..], Some(slug.as_bytes()))];
                String::from_utf8_lossy(&add_query_arg(&page, parent.as_bytes())).into_owned()
            }
            None => format!("admin.php?page={slug}"),
        };
        admin_url(&link(&path))
    };
    let mut out = Vec::new();
    for (_, item) in &menu.items {
        if item.title.is_empty() || !user.can(&item.cap) {
            continue;
        }
        let label = root_text(&item.title);
        out.push((label.clone(), url(&item.slug), item.slug.clone()));
        // Pruning left only titled entries the user may reach.
        for entry in menu.submenu.get(&item.slug) {
            out.push((
                format!("{label} > {}", root_text(&entry.title)),
                url(&entry.slug),
                format!("{}-{}", item.slug, entry.slug),
            ));
        }
    }
    out
}

/// The text of a menu title outside its tags, trimmed; core's titles hold
/// no void tags or character references.
fn root_text(title: &str) -> String {
    let mut text = String::new();
    let mut depth = 0usize;
    let mut rest = title;
    while let Some((before, tag)) = rest.split_once('<') {
        if depth == 0 {
            text.push_str(before);
        }
        let (name, after) = tag.split_once('>').unwrap_or((tag, ""));
        if name.starts_with('/') {
            depth = depth.saturating_sub(1);
        } else {
            depth += 1;
        }
        rest = after;
    }
    if depth == 0 {
        text.push_str(rest);
    }
    text.trim().to_string()
}

/// `esc_url()` of a relative `wp-admin` URL, `file.php?query`, then its
/// hs-admin link: `esc_url()` keeps a relative URL only in the PHP form.
pub fn esc_link(php_url: &str) -> String {
    link(&String::from_utf8_lossy(&hyscribe_kses::esc_url(
        php_url.as_bytes(),
    )))
}

/// The admin menu, `#adminmenumain`, on `screen` for `user` and the active
/// theme's `look`, the Customizer returning to `back`, a URL-encoded path;
/// `None` when `user_can_access_admin_page()` turns them away.
pub fn admin_menu(user: &dyn MenuUser, screen: &Screen, look: Look, back: &str) -> Option<String> {
    let mut menu = build(user, look, back);
    prune(&mut menu, user);
    // `user_can_access_admin_page()` runs from `admin.php`, before the
    // screen sets its parent file; one it leaves unset keeps what was found.
    let mut found = String::new();
    menu.parent = admin_page_parent(&menu, screen, &mut found);
    found.clear();
    if !can_access(&menu, user, screen, &mut found) {
        return None;
    }
    let mut parent_file = screen.parent_file.map_or(found, String::from);
    menu_classes(&mut menu.items);
    // `menu-header.php` asks for the parent once more.
    admin_page_parent(&menu, screen, &mut parent_file);
    let mut out = String::from(
        "<div id=\"adminmenumain\" role=\"navigation\" aria-label=\"Main menu\">\n<a href=\"#wpbody-content\" class=\"screen-reader-shortcut\">Skip to main content</a>\n<a href=\"#wp-toolbar\" class=\"screen-reader-shortcut\">Skip to toolbar</a>\n<div id=\"adminmenuback\"></div>\n<div id=\"adminmenuwrap\">\n<ul id=\"adminmenu\">\n\n",
    );
    output(&menu, user, screen, &parent_file, &mut out);
    out.push_str("</ul>\n</div>\n</div>\n");
    Some(out)
}

/// `admin.php`'s `$page_hook` for the extension's page `plugin_page` asked
/// under `pagenow`: `get_plugin_page_hook()` under it, then under the page
/// itself; none when no callback is on either for `user`.
pub fn plugin_page_hook(user: &dyn MenuUser, pagenow: &str, plugin_page: &str) -> Option<String> {
    let mut menu = build(user, Look::Block, "");
    prune(&mut menu, user);
    let screen = Screen {
        pagenow,
        typenow: "",
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: Some(plugin_page),
    };
    menu.parent = admin_page_parent(&menu, &screen, &mut String::new());
    let hook = menu.plugin_hook(plugin_page, pagenow);
    hook.or_else(|| menu.plugin_hook(plugin_page, plugin_page))
}

/// `wp_admin_page_exists()`: whether the extension's page `screen` asks for
/// is registered where `get_admin_page_parent()` finds the screen, or is one
/// the user lacks the capability for; `admin.php` answers 404 for another.
pub fn admin_page_exists(user: &dyn MenuUser, screen: &Screen) -> bool {
    let mut menu = build(user, Look::Block, "");
    prune(&mut menu, user);
    let Some(plugin_page) = screen.plugin_page else {
        return true;
    };
    let parent = admin_page_parent(&menu, screen, &mut String::new());
    menu.parent = parent.clone();
    let hook = menu.hookname(plugin_page, &parent);
    menu.registered.contains(&hook)
        || menu.menu_nopriv.iter().any(|slug| slug == plugin_page)
        || menu
            .submenu_nopriv
            .iter()
            .any(|(_, slug)| slug == plugin_page)
}

/// `file_exists( $menu_file )` in `wp-admin`: a core screen's file, which an
/// extension's own top level page named like a file is not.
fn core_file(menu: &Menu, file: &str) -> bool {
    let own = menu
        .parent_pages
        .iter()
        .any(|(page, parent)| parent.is_none() && page == file);
    file.ends_with(".php") && !own
}

/// `_wp_menu_output()`.
fn output(menu: &Menu, user: &dyn MenuUser, screen: &Screen, parent_file: &str, out: &mut String) {
    let self_file = screen.pagenow;
    let mut first = true;
    for (_, item) in &menu.items {
        let mut class = Vec::new();
        let mut aria = String::new();
        if first {
            class.push("wp-first-item".to_string());
            first = false;
        }
        let subs = menu.submenu.get(&item.slug);
        if !subs.is_empty() {
            class.push("wp-has-submenu".into());
        }
        let current = (!parent_file.is_empty() && item.slug == parent_file)
            || (screen.typenow.is_empty() && self_file == item.slug);
        if current {
            if subs.is_empty() {
                class.push("current".into());
                aria.push_str("aria-current=\"page\"");
            } else {
                class.push("wp-has-current-submenu wp-menu-open".into());
            }
        } else {
            class.push("wp-not-current-submenu".into());
            if !subs.is_empty() {
                aria.push_str("data-ariahaspopup");
            }
        }
        class.push(esc_attr(item.classes.as_bytes()));
        let class = format!(" class=\"{}\"", class.join(" "));
        let id = if item.id.is_empty() {
            String::new()
        } else {
            format!(" id=\"{}\"", item.id)
        };
        let separator = class.contains("wp-menu-separator");
        let hidden = if separator {
            " aria-hidden=\"true\""
        } else {
            ""
        };
        let (image_class, image_style, image) = menu_image(&item.icon);
        let title = String::from_utf8_lossy(&wptexturize(item.title.as_bytes(), &[])).into_owned();
        out.push_str(&format!("\n\t<li{class}{id}{hidden}>"));
        let anchor = |href: &str, name: &str| {
            format!(
                "\n\t<a href='{}'{class} {aria}><div class='wp-menu-image{image_class}'{image_style} aria-hidden='true'>{image}</div><div class='wp-menu-name'>{name}</div></a>",
                link(href)
            )
        };
        if separator {
            out.push_str("<div class=\"separator\"></div>");
        } else if let Some(first_sub) = subs.first() {
            if menu.plugin_hook(&first_sub.slug, &item.slug).is_some() {
                let href = format!("admin.php?page={}", first_sub.slug);
                out.push_str(anchor(&href, &title).trim_start_matches("\n\t"));
            } else {
                out.push_str(&anchor(&first_sub.slug, &title));
            }
        } else if menu.plugin_hook(&item.slug, "admin.php").is_some() {
            out.push_str(&anchor(
                &format!("admin.php?page={}", item.slug),
                &item.title,
            ));
        } else {
            // Pruning left only items without a submenu that the user may reach.
            out.push_str(&anchor(&item.slug, &item.title));
        }
        if !subs.is_empty() {
            out.push_str(&format!("\n\t<ul class='wp-submenu wp-submenu-wrap'><li class='wp-submenu-head' aria-hidden='true'>{}</li>", item.title));
            let mut first_sub = true;
            for entry in subs.iter().filter(|e| user.can(&e.cap)) {
                let mut class = Vec::new();
                let mut aria = "";
                if first_sub {
                    class.push("wp-first-item");
                    first_sub = false;
                }
                let (menu_file, _) = item.slug.split_once('?').unwrap_or((&item.slug, ""));
                let current = match (screen.submenu_file, screen.plugin_page) {
                    (Some(file), _) => file == entry.slug,
                    (None, None) => self_file == entry.slug,
                    // `$self_type`: the file with the type, under a post type's menu.
                    (None, Some(plugin_page)) => {
                        let typed = !screen.typenow.is_empty()
                            && item.slug == format!("{self_file}?post_type={}", screen.typenow);
                        plugin_page == entry.slug
                            && (typed || item.slug == self_file || !core_file(menu, menu_file))
                    }
                };
                if current {
                    class.push("current");
                    aria = " aria-current=\"page\"";
                }
                if !entry.classes.is_empty() {
                    class.push(entry.classes);
                }
                let class = if class.is_empty() {
                    String::new()
                } else {
                    format!(" class=\"{}\"", class.join(" "))
                };
                let title =
                    String::from_utf8_lossy(&wptexturize(entry.title.as_bytes(), &[])).into_owned();
                let href = match menu.plugin_hook(&entry.slug, &item.slug) {
                    Some(_) => {
                        let file = if core_file(menu, menu_file) {
                            item.slug.as_str()
                        } else {
                            "admin.php"
                        };
                        let page = [(&b"page"[..], Some(entry.slug.as_bytes()))];
                        let url = add_query_arg(&page, file.as_bytes());
                        String::from_utf8_lossy(&esc_url(&url)).into_owned()
                    }
                    None => entry.slug.clone(),
                };
                out.push_str(&format!(
                    "<li{class}><a href='{}'{class}{aria}>{title}</a></li>",
                    link(&href)
                ));
            }
            out.push_str("</ul>");
        }
        out.push_str("</li>");
    }
    out.push_str(&format!(
        "<li id=\"collapse-menu\" class=\"hide-if-no-js\"><button type=\"button\" id=\"collapse-button\" aria-label=\"Collapse Main Menu\" aria-expanded=\"true\"><span class=\"collapse-button-icon\" aria-hidden=\"true\">{}</span><span class=\"collapse-button-label\">Collapse Menu</span></button></li>",
        wp_get_icon("core-admin/chevron-left", 24, "", "")
    ));
}

/// The class, style attribute and content of `div.wp-menu-image`: `none`
/// and `div` leave it empty for a stylesheet's icon; a `data:image/svg+xml`
/// icon is its background; a namespaced icon name, or a Dashicon with a
/// replacement in the admin icons, an inline SVG; any other Dashicon its
/// font's class.
fn menu_image(icon: &str) -> (String, String, String) {
    let plain = || (" dashicons-before".to_string(), String::new());
    if icon.is_empty() {
        let (class, style) = plain();
        return (class, style, String::new());
    }
    let name = admin_icon_name_for_dashicon(icon).unwrap_or(icon);
    let br = "<br />".to_string();
    if matches!(icon, "none" | "div") {
        let (class, style) = plain();
        (class, style, br)
    } else if icon.starts_with("data:image/svg+xml;base64,") {
        let style = format!(
            " style=\"background-image:url('{}')\"",
            esc_attr(icon.as_bytes())
        );
        (" svg".to_string(), style, br)
    } else if is_valid_icon_name(name) {
        let svg = wp_get_icon(name, 24, "", "");
        if svg.is_empty() {
            let (class, style) = plain();
            (class, style, br)
        } else {
            (" dashicons-before svg-icon".to_string(), String::new(), svg)
        }
    } else if icon.starts_with("dashicons-") {
        let class = text(&sanitize_html_class(icon.as_bytes(), b""));
        (format!(" dashicons-before {class}"), String::new(), br)
    } else {
        let (class, style) = plain();
        let url = String::from_utf8_lossy(&esc_url(icon.as_bytes())).into_owned();
        (class, style, format!("<img src=\"{url}\" alt=\"\" />"))
    }
}

#[cfg(test)]
mod tests;
