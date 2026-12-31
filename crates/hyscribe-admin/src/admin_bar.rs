// SPDX-License-Identifier: AGPL-3.0-or-later

//! The admin bar: `WP_Admin_Bar` with the nodes core adds on hs-admin's
//! screens and on the front end, for a single site. Only plugins nest
//! groups in groups or menus three deep, so containers and arrows are left
//! out.

use hyscribe_kses::{esc_attr, esc_html, esc_url, str_contains, wp_strip_all_tags};
use hyscribe_phpser::{add_query_arg, urlencode};
use hyscribe_render::number_format;
use hyscribe_render::site::ClassicBar;

use crate::icons::{is_valid_icon_name, wp_get_icon};
pub use crate::look::{bar_style, install_style};
use crate::menu::MenuUser;

/// The browser a page is for: its `User-Agent` and `Sec-CH-UA-Mobile`
/// headers.
#[derive(Clone, Copy, Default)]
pub struct Browser<'a> {
    /// `User-Agent`.
    pub user_agent: &'a [u8],
    /// `Sec-CH-UA-Mobile`, if sent.
    pub mobile_hint: Option<&'a [u8]>,
    /// The page is answered with the `Document-Isolation-Policy` header
    /// (`wp_is_cross_origin_isolated_request()`).
    pub isolated: bool,
}

impl Browser<'_> {
    /// `wp_is_mobile()`.
    pub fn is_mobile(&self) -> bool {
        match self.mobile_hint {
            Some(hint) => hint == b"?1",
            None => [
                &b"Mobile"[..],
                b"Android",
                b"Silk/",
                b"Kindle",
                b"BlackBerry",
                b"Opera Mini",
                b"Opera Mobi",
            ]
            .iter()
            .any(|name| str_contains(self.user_agent, name)),
        }
    }
}

/// What the admin bar shows of the site and the current user.
pub trait BarSite: MenuUser {
    /// `home_url( '/' )`; without its slash, `get_home_url()`.
    fn home_url(&self) -> String;
    /// `admin_url( $path )`.
    fn admin_url(&self, path: &str) -> String;
    /// `get_bloginfo( 'name' )`, as stored.
    fn blogname(&self) -> String;
    /// `wp_logout_url()`, as `wp_nonce_url()` escapes it.
    fn logout_url(&self) -> String;
    /// The current user's `display_name` and `user_login`.
    fn names(&self) -> (String, String);
    /// The person who switched to the current user, where one did.
    fn switch_back(&self) -> Option<SwitchBack> {
        None
    }
    /// `get_avatar( $user_id, $size )`.
    fn avatar(&self, size: i64) -> String;
    /// `get_post_type_archive_link( $post_type )` of an extension's type.
    fn archive_link(&self, post_type: &str) -> Option<String>;
    /// `get_site_icon_url( $size )`, `None` for no icon.
    fn site_icon(&self, _size: i64) -> Option<Vec<u8>> {
        None
    }
    /// The admin bar items the active extensions add (SDK 0.9) that the
    /// user may see on a front end page (`front`) or an admin screen, in the
    /// order `admin_bar_menu` runs their callbacks: by priority, then as added.
    fn extension_nodes(&self, _front: bool) -> Vec<ExtNode> {
        Vec::new()
    }
}

/// The way back to the person who switched to the current user (ADR 0042).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchBack {
    /// Their display name and login, unescaped.
    pub name: String,
    /// The link back, escaped.
    pub url: String,
}

impl SwitchBack {
    /// What the link says, escaped.
    fn title(&self) -> String {
        format!("Switch back to {}", esc_html(self.name.as_bytes()))
    }

    /// The notice every hs-admin screen shows a switched person, `login` the
    /// user they act as.
    pub(crate) fn notice(&self, login: &str) -> String {
        format!(
            "<div class=\"notice notice-warning\" id=\"user-switching\"><p>You are acting as {}. <a href=\"{}\">{}</a></p></div>\n",
            esc_html(login.as_bytes()),
            self.url,
            self.title()
        )
    }
}

/// An extension's admin bar item, as `add_node()` takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtNode {
    /// `id`.
    pub id: String,
    /// `parent`, empty for the top.
    pub parent: String,
    /// `title`, markup.
    pub title: String,
    /// `href`.
    pub href: String,
    /// The priority of the `admin_bar_menu` callback that adds it.
    pub priority: i32,
    /// `meta['class']`.
    pub class: String,
}

/// A node's `meta`.
#[derive(Default)]
struct Meta {
    class: String,
    menu_title: String,
    onclick: &'static str,
    /// `target`: the window a link opens in.
    target: String,
    html: String,
    /// `tabindex`, given.
    tabindex: Option<i32>,
    /// `icon`: the namespaced name of an icon printed before the title.
    icon: &'static str,
}

/// A node: an item, or a group of them.
struct Node {
    id: String,
    title: String,
    parent: String,
    href: String,
    group: bool,
    meta: Meta,
    children: Vec<usize>,
}

/// `WP_Admin_Bar`'s nodes, in the order they were added.
#[derive(Default)]
struct Bar {
    nodes: Vec<Node>,
}

impl Bar {
    fn add(&mut self, id: &str, parent: &str, title: String, href: String, meta: Meta) {
        self.push(id, parent, (title, href), meta, false);
    }

    fn add_group(&mut self, id: &str, parent: &str, class: &str) {
        let meta = Meta {
            class: class.into(),
            ..Meta::default()
        };
        self.push(id, parent, (String::new(), String::new()), meta, true);
    }

    fn push(
        &mut self,
        id: &str,
        parent: &str,
        (title, href): (String, String),
        meta: Meta,
        group: bool,
    ) {
        self.nodes.push(Node {
            id: id.into(),
            title,
            parent: parent.into(),
            href,
            group,
            meta,
            children: Vec::new(),
        });
    }

    /// The extensions' items whose `admin_bar_menu` callbacks run before
    /// core's step of priority `before` (those of the same priority run
    /// before it, as a plugin adds its callback before `_wp_admin_bar_init()`
    /// runs `add_menus()`), taken off `pending`, which is sorted by priority.
    fn extensions(&mut self, pending: &mut Vec<ExtNode>, before: i32) {
        let due = pending.partition_point(|node| node.priority <= before);
        for node in pending.drain(..due) {
            let meta = Meta {
                class: node.class,
                ..Meta::default()
            };
            self.add(&node.id, &node.parent, node.title, node.href, meta);
        }
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|node| node.id == id)
    }

    /// `_bind()`: the nodes as a tree under `root`, with a `-default` group
    /// between an item and its items; `root`'s place.
    fn bind(&mut self) -> usize {
        let root = self.nodes.len();
        self.add("root", "", String::new(), String::new(), Meta::default());
        let bound: Vec<(usize, String, usize)> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.id != "root")
            .filter_map(|(at, node)| {
                let parent = if node.parent.is_empty() {
                    "root"
                } else {
                    &node.parent
                };
                Some((at, parent.to_string(), self.find(parent)?))
            })
            .collect();
        let id = |nodes: &[Node], at: usize| {
            nodes
                .get(at)
                .map(|node| node.id.clone())
                .unwrap_or_default()
        };
        for (at, parent_id, mut parent) in bound {
            let class = if parent_id == "root" {
                "ab-top-menu"
            } else {
                "ab-submenu"
            };
            let group = self.nodes.get(at).is_some_and(|node| node.group);
            let parent_group = self.nodes.get(parent).is_some_and(|node| node.group);
            if let Some(node) = self.nodes.get_mut(at).filter(|node| node.group) {
                let meta = &mut node.meta;
                meta.class = if meta.class.is_empty() {
                    class.into()
                } else {
                    format!("{} {class}", meta.class)
                };
            }
            if !parent_group && !group {
                let default_id = format!("{}-default", id(&self.nodes, parent));
                parent = if let Some(default) = self.find(&default_id) {
                    default
                } else {
                    let default = self.nodes.len();
                    self.add_group(&default_id, &parent_id, class);
                    self.nodes
                        .get_mut(parent)
                        .into_iter()
                        .for_each(|p| p.children.push(default));
                    default
                };
            }
            let parent_name = id(&self.nodes, parent);
            self.nodes
                .get_mut(at)
                .into_iter()
                .for_each(|node| node.parent = parent_name.clone());
            self.nodes
                .get_mut(parent)
                .into_iter()
                .for_each(|p| p.children.push(at));
        }
        root
    }

    /// A node's children.
    fn children<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = &'a Node> {
        node.children.iter().filter_map(|&at| self.nodes.get(at))
    }

    /// `_render_group()`, which leaves out a group without items.
    fn render_group(&self, node: &Node, menu_title: &str, out: &mut String) {
        if node.children.is_empty() {
            return;
        }
        let class = format!(" class=\"{}\"", esc_attr(node.meta.class.trim().as_bytes()));
        let id = esc_attr(format!("wp-admin-bar-{}", node.id).as_bytes());
        if menu_title.is_empty() {
            out.push_str(&format!("<ul role='menu' id='{id}'{class}>"));
        } else {
            out.push_str(&format!(
                "<ul role='menu' aria-label='{}' id='{id}'{class}>",
                esc_attr(menu_title.as_bytes())
            ));
        }
        for child in self.children(node) {
            self.render_item(child, out);
        }
        out.push_str("</ul>");
    }

    /// `_render_item()`: a link, or without one a `div`.
    fn render_item(&self, node: &Node, out: &mut String) {
        let parent = !node.children.is_empty();
        let mut aria = node
            .meta
            .tabindex
            .map_or_else(String::new, |at| format!(" tabindex=\"{at}\""));
        aria.push_str(" role=\"menuitem\"");
        let mut class = String::new();
        if parent {
            class.push_str("menupop ");
            aria.push_str(" aria-expanded=\"false\"");
        }
        class.push_str(&node.meta.class);
        let class = if class.is_empty() {
            String::new()
        } else {
            format!(" class=\"{}\"", esc_attr(class.trim().as_bytes()))
        };
        let id = esc_attr(format!("wp-admin-bar-{}", node.id).as_bytes());
        let (open, close) = if node.href.is_empty() {
            (
                format!("<div class=\"ab-item ab-empty-item\"{aria}"),
                "</div>",
            )
        } else {
            let href = String::from_utf8_lossy(&esc_url(node.href.as_bytes())).into_owned();
            (format!("<a class='ab-item'{aria} href='{href}'"), "</a>")
        };
        out.push_str(&format!("<li role='group' id='{id}'{class}>{open}"));
        if !node.meta.onclick.is_empty() {
            out.push_str(&format!(" onclick='{}'", node.meta.onclick));
        }
        if !node.meta.target.is_empty() {
            out.push_str(&format!(
                " target='{}'",
                esc_attr(node.meta.target.as_bytes())
            ));
        }
        out.push_str(&format!(
            ">{}{}{close}",
            admin_bar_icon(node.meta.icon),
            node.title
        ));
        if parent {
            out.push_str("<div class=\"ab-sub-wrapper\">");
            for group in self.children(node) {
                self.render_group(group, &node.meta.menu_title, out);
            }
            out.push_str("</div>");
        }
        out.push_str(&node.meta.html);
        out.push_str("</li>");
    }
}

/// `wp_html_excerpt()`: the text without tags, cut to `count` characters
/// and without a broken entity at its end, with `more` when it was cut.
pub(crate) fn html_excerpt(text: &str, count: usize, more: &str) -> String {
    let text = String::from_utf8_lossy(&wp_strip_all_tags(text.as_bytes(), true)).into_owned();
    let mut excerpt: Vec<u8> = text.chars().take(count).collect::<String>().into_bytes();
    // `preg_replace( '/&[^;\s]{0,6}$/', '', $excerpt )`, on bytes: from the
    // first `&` that reaches the end with at most six bytes of neither.
    let entity = excerpt.iter().enumerate().position(|(at, &b)| {
        let tail = excerpt.get(at + 1..).unwrap_or_default();
        b == b'&'
            && tail.len() <= 6
            && !tail
                .iter()
                .any(|c| matches!(c, b';' | b' ' | b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r'))
    });
    if let Some(at) = entity {
        excerpt.truncate(at);
    }
    if excerpt == text.as_bytes() {
        text
    } else {
        format!(
            "{}{more}",
            String::from_utf8_lossy(hyscribe_phpser::php_trim(&excerpt))
        )
    }
}

/// The command palette's script, which labels its shortcut for Apple systems.
const PALETTE_SCRIPT: &str = "<script>\n( \t( applePattern, appleOSLabel ) => {\n\t\tif ( ! ( new RegExp( applePattern, 'i' ) ).test( navigator.userAgent ) ) {\n\t\t\treturn;\n\t\t}\n\t\tconst kbd = document.querySelector( '#wp-admin-bar-command-palette .ab-label kbd' );\n\t\tif ( kbd ) {\n\t\t\tkbd.textContent = appleOSLabel;\n\t\t}\n\t} )( \"Macintosh|Mac OS X|Mac_PowerPC\", \"\\u2318K\" );\n//# sourceURL=wp_admin_bar_command_palette_menu\n</script>\n";

/// `_wp_admin_bar_icon()`: the icon as an inline SVG in the span the bar's
/// styles size, nothing for a name not registered.
fn admin_bar_icon(name: &str) -> String {
    if !is_valid_icon_name(name) {
        return String::new();
    }
    let icon = wp_get_icon(name, 24, "", "");
    if icon.is_empty() {
        return icon;
    }
    format!("<span class=\"ab-icon svg-icon\" aria-hidden=\"true\">{icon}</span>")
}

/// The icon span of HyScribe's own item, which its mark fills.
const ICON: &str = "<span class=\"ab-icon\" aria-hidden=\"true\"></span>";

impl Bar {
    /// `wp_admin_bar_my_account_menu()`, at priority 0: the user's details
    /// and the log out link.
    fn my_account_menu(&mut self, site: &dyn BarSite) {
        let (display_name, login) = site.names();
        self.add_group("user-actions", "my-account", "");
        let display_name = if hyscribe_phpser::is_empty_string(display_name.as_bytes()) {
            login.clone()
        } else {
            display_name
        };
        let mut info = site.avatar(64);
        info.push_str(&format!(
            "<span class='display-name howdy'>Howdy, <span class='user-display-name'>{}</span></span>",
            esc_html(display_name.as_bytes())
        ));
        let hidden = if display_name == login { " hidden" } else { "" };
        info.push_str(&format!(
            "<span class='username'{hidden}>{}</span>",
            esc_html(login.as_bytes())
        ));
        let profile = profile_url(site);
        if !profile.is_empty() {
            info.push_str("<span class='display-name edit-profile'>Edit Profile</span>");
        }
        self.add("user-info", "user-actions", info, profile, Meta::default());
        if let Some(back) = site.switch_back() {
            let title = back.title();
            let meta = Meta::default();
            self.add("switch-back", "user-actions", title, back.url, meta);
        }
        self.add(
            "logout",
            "user-actions",
            "Log Out".into(),
            site.logout_url(),
            Meta::default(),
        );
    }

    /// `wp_admin_bar_site_menu()`: the site's name, with its icon if it has
    /// one, and Visit Site; on the front end the Dashboard, Themes and
    /// Plugins for who may reach them, and a classic theme's widgets,
    /// menus, background and header.
    fn site_menu(&mut self, site: &dyn BarSite, screen: Screen) {
        let front = !matches!(screen, Screen::Admin);
        let mut blogname = site.blogname();
        if hyscribe_phpser::is_empty_string(blogname.as_bytes()) {
            // `get_home_url()`, which has no trailing slash.
            let home = site.home_url();
            let home = home.strip_suffix('/').unwrap_or(&home);
            let bare = home
                .trim_start_matches("https://")
                .trim_start_matches("http://");
            blogname = bare.strip_prefix("www.").unwrap_or(bare).to_string();
        }
        let mut title = html_excerpt(&blogname, 40, "&hellip;");
        let read = site.can("read");
        let links_to_home = !front || !read;
        let mut meta = Meta {
            menu_title: title.clone(),
            icon: if links_to_home {
                "core-admin/home"
            } else {
                "core-admin/dashboard"
            },
            ..Meta::default()
        };
        if site.site_icon(512).is_some() {
            let url = |size| site.site_icon(size).unwrap_or_default();
            let (one, two) = (url(32), url(64));
            let srcset = if two.is_empty() || one == two {
                String::new()
            } else {
                format!(" srcset=\"{} 2x\"", String::from_utf8_lossy(&esc_url(&two)))
            };
            title = format!(
                "<img class=\"site-icon\" src=\"{}\"{srcset} alt=\"\" width=\"20\" height=\"20\" />{title}",
                String::from_utf8_lossy(&esc_url(&one))
            );
            meta.class = "has-site-icon".into();
        }
        let href = if links_to_home {
            site.home_url()
        } else {
            site.admin_url("")
        };
        self.add("site-name", "", title, href, meta);
        if !front {
            let home = site.home_url();
            self.add(
                "view-site",
                "site-name",
                "Visit Site".into(),
                home,
                Meta::default(),
            );
        } else if read {
            let dashboard = site.admin_url("");
            self.add(
                "dashboard",
                "site-name",
                "Dashboard".into(),
                dashboard,
                Meta::default(),
            );
            // wp_admin_bar_appearance_menu(): Themes and Menus. A classic
            // theme's Widgets, Background and Header are left out.
            self.add_group("appearance", "site-name", "");
            if site.can("switch_themes") {
                let themes = site.admin_url("themes.php");
                self.add(
                    "themes",
                    "appearance",
                    "Themes".into(),
                    themes,
                    Meta::default(),
                );
            }
            let menus = match screen {
                Screen::Classic(theme) => theme.menus,
                _ => site.classic_menus(),
            };
            if menus && site.can("edit_theme_options") {
                let menus = site.admin_url("nav-menus.php");
                self.add(
                    "menus",
                    "appearance",
                    "Menus".into(),
                    menus,
                    Meta::default(),
                );
            }
            if site.can("activate_plugins") {
                let plugins = site.admin_url("plugins.php");
                self.add(
                    "plugins",
                    "site-name",
                    "Plugins".into(),
                    plugins,
                    Meta::default(),
                );
            }
        }
    }

    /// `wp_admin_bar_command_palette_menu()`, its shortcut as `browser`'s
    /// system names it.
    fn command_palette_menu(&mut self, browser: &Browser) {
        let agent = browser.user_agent.to_ascii_lowercase();
        let apple = ["macintosh", "mac os x", "mac_powerpc"]
            .iter()
            .any(|name| agent.windows(name.len()).any(|w| w == name.as_bytes()));
        let shortcut = if apple { "⌘K" } else { "Ctrl+K" };
        let palette = format!(
            "<span class=\"ab-label\"><kbd>{shortcut}</kbd><span class=\"screen-reader-text\"> Open command palette</span></span>"
        );
        let meta = Meta {
            icon: "core-admin/search",
            class: "hide-if-no-js".into(),
            onclick: "wp.data.dispatch( &quot;core/commands&quot; ).open(); return false;",
            html: PALETTE_SCRIPT.into(),
            ..Meta::default()
        };
        self.add("command-palette", "", palette, "#".into(), meta);
    }

    /// `wp_admin_bar_comments_menu()`, for a user who may edit posts.
    fn comments_menu(&mut self, site: &dyn BarSite) {
        if site.can("edit_posts") {
            let moderated = site.moderated_comments();
            let number = number_format(moderated);
            let noun = if moderated == 1 {
                "Comment"
            } else {
                "Comments"
            };
            let title = format!(
                "<span class=\"ab-label awaiting-mod pending-count count-{moderated}\" aria-hidden=\"true\">{number}</span><span class=\"screen-reader-text comments-in-moderation-text\">{number} {noun} in moderation</span>"
            );
            self.add(
                "comments",
                "",
                title,
                site.admin_url("edit-comments.php"),
                Meta {
                    icon: "core-admin/comment",
                    ..Meta::default()
                },
            );
        }
    }

    /// `wp_admin_bar_new_content_menu()`: what the user may add.
    fn new_content_menu(&mut self, site: &dyn BarSite) {
        let core = [
            ("post-new.php", "Post", "new-post", "edit_posts"),
            ("media-new.php", "Media", "new-media", "upload_files"),
            ("link-add.php", "Link", "new-link", "manage_links"),
            (
                "post-new.php?post_type=page",
                "Page",
                "new-page",
                "edit_pages",
            ),
        ];
        let action = |(link, title, id, cap): (&str, &str, &str, &str)| {
            site.can(cap)
                .then(|| (link.to_string(), title.to_string(), id.to_string()))
        };
        let mut actions: Vec<(String, String, String)> =
            core.into_iter().filter_map(action).collect();
        for kind in site.own_types() {
            if kind.in_admin_bar && site.can(&kind.cap("create_posts")) {
                // Not the parent node's ID, for a type named `content`.
                let id = match kind.name.as_str() {
                    "content" => "add-new-content".into(),
                    name => format!("new-{name}"),
                };
                actions.push((
                    format!("post-new.php?post_type={}", kind.name),
                    esc_html(kind.labels.name_admin_bar.as_bytes()),
                    id,
                ));
            }
        }
        actions.extend(action(("user-new.php", "User", "new-user", "create_users")));
        if let Some((first, _, _)) = actions.first() {
            let title = "<span class=\"ab-label\">New</span>".to_string();
            let meta = Meta {
                icon: "core-admin/plus",
                menu_title: "New".into(),
                ..Meta::default()
            };
            self.add("new-content", "", title, site.admin_url(first), meta);
            for (link, title, id) in &actions {
                self.add(
                    id,
                    "new-content",
                    title.clone(),
                    site.admin_url(link),
                    Meta::default(),
                );
            }
        }
    }

    /// `wp_admin_bar_my_account_item()`: the greeting and avatar linked to
    /// the profile.
    fn my_account_item(&mut self, site: &dyn BarSite) {
        let (display_name, login) = site.names();
        let display_name = if hyscribe_phpser::is_empty_string(display_name.as_bytes()) {
            login
        } else {
            display_name
        };
        let name = format!(
            "<span class=\"display-name user-display-name\">{}</span>",
            esc_html(display_name.as_bytes())
        );
        let avatar = site.avatar(28);
        let meta = Meta {
            class: if avatar.is_empty() {
                String::new()
            } else {
                "with-avatar".into()
            },
            icon: if avatar.is_empty() {
                "core-admin/people"
            } else {
                ""
            },
            menu_title: String::from_utf8_lossy(&wp_strip_all_tags(display_name.as_bytes(), false))
                .into_owned(),
            ..Meta::default()
        };
        let profile = profile_url(site);
        let meta = Meta {
            tabindex: profile.is_empty().then_some(0),
            ..meta
        };
        self.add(
            "my-account",
            "top-secondary",
            format!("{name}{avatar}"),
            profile,
            meta,
        );
    }

    /// `wp_admin_bar_search_menu()`, on the front end.
    fn search_menu(&mut self, site: &dyn BarSite) {
        let home = String::from_utf8_lossy(&esc_url(site.home_url().as_bytes())).into_owned();
        let icon = admin_bar_icon("core-admin/search");
        let form = format!(
            "<form action=\"{home}\" method=\"get\" id=\"adminbarsearch\">{}<input class=\"adminbar-input\" name=\"s\" id=\"adminbar-search\" type=\"text\" value=\"\" maxlength=\"150\" /><label for=\"adminbar-search\" class=\"screen-reader-text\">Search</label><input type=\"submit\" class=\"adminbar-button\" value=\"Search\" /></form>",
            icon
        );
        let meta = Meta {
            class: "admin-bar-search".into(),
            tabindex: Some(-1),
            ..Meta::default()
        };
        self.add("search", "top-secondary", form, String::new(), meta);
    }

    /// In place of `wp_admin_bar_wp_menu()`'s WordPress logo menu, a
    /// HyScribe item linked to the Dashboard (ADR 0008), with About and Get
    /// Involved for who may read, and the links of `hyscribe-external`.
    fn hyscribe_item(&mut self, site: &dyn BarSite) {
        let mark = format!("{ICON}<span class=\"screen-reader-text\">HyScribe Dashboard</span>");
        let meta = Meta {
            menu_title: "About HyScribe".into(),
            ..Meta::default()
        };
        self.add("hyscribe", "", mark, site.admin_url(""), meta);
        if site.can("read") {
            for (id, title, path) in [
                ("about", "About HyScribe", "about.php"),
                ("contribute", "Get Involved", "contribute.php"),
            ] {
                let href = site.admin_url(path);
                self.add(id, "hyscribe", title.into(), href, Meta::default());
            }
        }
        for (id, title, href) in [
            ("hyscribe-site", "HyScribe.org", "https://hyscribe.org/"),
            (
                "documentation",
                "Documentation",
                "https://docs.hyscribe.com",
            ),
            (
                "feedback",
                "Report an Issue",
                "https://github.com/hyscaler/HyScribe/issues",
            ),
        ] {
            let node = Meta::default();
            self.add(id, "hyscribe-external", title.into(), href.into(), node);
        }
    }

    /// `WP_Admin_Bar::render()`, for `browser`, with a link to skip it when
    /// the page did not open its body with `wp_body_open()`.
    fn render(mut self, browser: &Browser, skip: Skip) -> String {
        let root = self.bind();
        let mobile = if browser.is_mobile() { " mobile" } else { "" };
        let skip_link = match skip {
            Skip::None => "",
            Skip::To => {
                "\t\t\t\t\t\t\t<a class=\"screen-reader-shortcut\" href=\"#wp-toolbar\" tabindex=\"1\">Skip to toolbar</a>\n"
            }
            Skip::Past => {
                "\t\t\t\t\t\t\t<a class=\"screen-reader-shortcut\" href=\"#wp-toolbar-skip-target\">Skip toolbar</a>\n"
            }
        };
        let mut out = format!(
            "<div id=\"wpadminbar\" class=\"nojq nojs{mobile}\">\n{skip_link}\t\t\t\t\t\t<div class=\"quicklinks\" id=\"wp-toolbar\" role=\"navigation\" aria-label=\"Toolbar\">\n\t\t\t\t",
        );
        for group in self
            .nodes
            .get(root)
            .into_iter()
            .flat_map(|root| self.children(root))
        {
            self.render_group(group, "", &mut out);
        }
        out.push_str("\t\t\t</div>\n");
        if matches!(skip, Skip::Past) {
            out.push_str("\t\t\t\t\t\t\t<div id=\"wp-toolbar-skip-target\"></div>\n");
        }
        out.push_str("\t\t\t\t\t</div>\n\n\t\t");
        out
    }
}

/// `get_edit_profile_url()` for who may `read`, else none.
fn profile_url(site: &dyn BarSite) -> String {
    if site.can("read") {
        site.admin_url("profile.php")
    } else {
        String::new()
    }
}

/// `wp_admin_bar_edit_menu()`'s item on an admin screen: the link to what
/// the screen is about.
#[derive(Clone, Copy)]
pub struct BarView<'a> {
    /// Its label.
    pub title: &'a str,
    /// Its link.
    pub href: &'a str,
    /// Which item it is.
    pub about: About,
}

/// Which item of `wp_admin_bar_edit_menu()` a [`BarView`] is.
#[derive(Clone, Copy)]
pub enum About {
    /// `view`: what the screen edits.
    View,
    /// `preview`: the draft of this ID, opened in the window
    /// `wp-preview-<ID>`.
    Preview(u64),
    /// `archive`: the posts a list screen lists.
    Archive,
}

impl<'a> BarView<'a> {
    /// The View item: `title` linking to `href`.
    pub fn view(title: &'a str, href: &'a str) -> Self {
        BarView {
            title,
            href,
            about: About::View,
        }
    }
}

/// The admin bar on an admin screen, for `browser`, with `view`'s item to
/// what the screen is about.
pub fn admin_bar(site: &dyn BarSite, browser: &Browser, view: Option<BarView>) -> String {
    let mut bar = Bar::default();
    let mut pending = site.extension_nodes(false);
    bar.extensions(&mut pending, 0);
    bar.my_account_menu(site);
    // wp_admin_bar_sidebar_toggle().
    let toggle = "<span class=\"screen-reader-text\">Menu</span>".to_string();
    let meta = Meta {
        icon: "core-admin/menu",
        ..Meta::default()
    };
    bar.add("menu-toggle", "", toggle, "#".into(), meta);
    bar.extensions(&mut pending, 10);
    bar.hyscribe_item(site);
    bar.extensions(&mut pending, 30);
    bar.site_menu(site, Screen::Admin);
    bar.extensions(&mut pending, 55);
    bar.command_palette_menu(browser);
    bar.extensions(&mut pending, 60);
    bar.comments_menu(site);
    bar.extensions(&mut pending, 70);
    bar.new_content_menu(site);
    bar.extensions(&mut pending, 80);
    // wp_admin_bar_edit_menu().
    if let Some(view) = view {
        let (id, target) = match view.about {
            About::View => ("view", String::new()),
            About::Preview(post) => ("preview", format!("wp-preview-{post}")),
            About::Archive => ("archive", String::new()),
        };
        let meta = Meta {
            target,
            ..Meta::default()
        };
        bar.add(id, "", view.title.into(), view.href.into(), meta);
    }
    // wp_admin_bar_add_secondary_groups().
    bar.extensions(&mut pending, 200);
    bar.add_group("hyscribe-external", "hyscribe", "ab-sub-secondary");
    bar.add_group("top-secondary", "", "ab-top-secondary");
    bar.extensions(&mut pending, 9991);
    bar.my_account_item(site);
    bar.extensions(&mut pending, i32::MAX);
    bar.render(browser, Skip::None)
}

/// The theme a front end page is rendered from.
pub enum PageTheme<'a> {
    /// A block theme: `$_wp_current_template_id`, the block template the
    /// page was rendered from, as `theme//slug`.
    Block(&'a str),
    /// A classic theme, and whether its template opened the body.
    Classic(&'a ClassicBar),
}

/// Where a toolbar is shown, which decides what its site menu has.
#[derive(Clone, Copy)]
enum Screen<'a> {
    Admin,
    Block,
    Classic(&'a ClassicBar),
}

/// The link `WP_Admin_Bar::render()` adds on the front end: to the toolbar
/// when a theme without `wp_body_open` prints it in the footer, past it
/// when it precedes the content.
#[derive(Clone, Copy)]
enum Skip {
    None,
    To,
    Past,
}

/// What a front end page adds to its toolbar.
pub struct FrontPage<'a> {
    /// The theme the page is rendered from.
    pub theme: PageTheme<'a>,
    /// `wp_admin_bar_edit_menu()`'s item for the queried object, if the
    /// user may edit it: its label and its edit screen's link.
    pub edit: Option<(&'a str, String)>,
    /// The page's URL, which the Customizer opens at.
    pub url: &'a [u8],
}

/// `wp_customize_support_script()`: it prints before the toolbar of a page
/// where the Customizer is offered, on a site where the admin is on the
/// home's host.
const CUSTOMIZE_SCRIPT: &str = "<script>\n\t\t(function() {\n\t\t\tvar request, b = document.body, c = 'className', cs = 'customize-support', rcs = new RegExp('(^|\\\\s+)(no-)?'+cs+'(\\\\s+|$)');\n\n\t\t\t\trequest = true;\n\t\n\t\t\tb[c] = b[c].replace( rcs, ' ' );\n\t\t\t// The customizer requires postMessage and CORS (if the site is cross domain).\n\t\t\tb[c] += ( window.postMessage && request ? ' ' : ' no-' ) + cs;\n\t\t}());\n\t\n//# sourceURL=wp_customize_support_script\n</script>\n";

/// The toolbar of a front end page, for `browser`, as it prints in the
/// page: after its indent, without the line break that ends it, and for a
/// classic theme after the Customizer's script.
pub fn front_bar(site: &dyn BarSite, browser: &Browser, page: &FrontPage) -> String {
    let mut bar = Bar::default();
    let screen = match &page.theme {
        PageTheme::Block(_) => Screen::Block,
        PageTheme::Classic(theme) => Screen::Classic(theme),
    };
    let mut pending = site.extension_nodes(true);
    bar.extensions(&mut pending, 0);
    bar.my_account_menu(site);
    bar.extensions(&mut pending, 10);
    bar.hyscribe_item(site);
    bar.extensions(&mut pending, 30);
    bar.site_menu(site, screen);
    bar.extensions(&mut pending, 40);
    // wp_admin_bar_edit_site_menu().
    if let PageTheme::Block(template) = &page.theme
        && site.can("edit_theme_options")
    {
        let path = format!("site-editor.php?postType=wp_template&postId={template}&canvas=edit");
        let href = site.admin_url(&path);
        let meta = Meta {
            icon: "core-admin/brush",
            ..Meta::default()
        };
        bar.add("site-editor", "", "Edit Site".into(), href, meta);
    }
    // wp_admin_bar_customize_menu().
    let offered = matches!(page.theme, PageTheme::Classic(..)) || site.customizes();
    let script = if offered && site.can("customize") {
        let url = urlencode(page.url);
        let customizer = site.admin_url("customize.php");
        let href = add_query_arg(&[(b"url", Some(&url))], customizer.as_bytes());
        let meta = Meta {
            icon: "core-admin/brush",
            class: "hide-if-no-customize".into(),
            ..Meta::default()
        };
        let href = String::from_utf8_lossy(&href).into_owned();
        bar.add("customize", "", "Customize".into(), href, meta);
        CUSTOMIZE_SCRIPT
    } else {
        ""
    };
    bar.extensions(&mut pending, 60);
    bar.comments_menu(site);
    bar.extensions(&mut pending, 70);
    bar.new_content_menu(site);
    bar.extensions(&mut pending, 80);
    if let Some((title, href)) = &page.edit {
        let meta = Meta {
            icon: "core-admin/pencil",
            ..Meta::default()
        };
        bar.add("edit", "", (*title).into(), href.clone(), meta);
    }
    bar.extensions(&mut pending, 200);
    bar.add_group("hyscribe-external", "hyscribe", "ab-sub-secondary");
    bar.add_group("top-secondary", "", "ab-top-secondary");
    bar.extensions(&mut pending, 9991);
    bar.my_account_item(site);
    bar.extensions(&mut pending, 9999);
    bar.search_menu(site);
    bar.extensions(&mut pending, i32::MAX);
    // `wp_body_open` ran before the toolbar unless a classic theme leaves it out.
    let skip = if matches!(screen, Screen::Classic(theme) if !theme.body_opened) {
        Skip::To
    } else {
        Skip::Past
    };
    let rendered = bar.render(browser, skip);
    format!("{script}\t\t{rendered}")
}

#[cfg(test)]
mod tests;
