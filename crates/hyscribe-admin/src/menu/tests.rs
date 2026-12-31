// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::Key;
use hyscribe_phpser::remove_query_arg;
use hyscribe_render::site::ClassicBar;
use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::admin_bar::{FrontPage, PageTheme, front_bar};
use crate::tests::{BROWSER, Role, SITE};

/// A recorded screen: its globals, and the capabilities its own file asks
/// for (any of them), before the menu's check.
fn screen(user: &Role, file: &str) -> (Screen<'static>, Vec<&'static str>) {
    let users = if user.can("list_users") {
        "users.php"
    } else {
        "profile.php"
    };
    let edit_users = if user.can("edit_users") {
        "users.php"
    } else {
        "profile.php"
    };
    let screen = |pagenow, typenow, parent_file, submenu_file| Screen {
        pagenow,
        typenow,
        taxonomy: "",
        parent_file: Some(parent_file).filter(|p: &&str| !p.is_empty()),
        submenu_file,
        plugin_page: None,
    };
    match file {
        "" | "index.php" => (screen("index.php", "", "index.php", None), vec![]),
        "edit.php" => (
            screen("edit.php", "post", "edit.php", Some("edit.php")),
            vec!["edit_posts"],
        ),
        "post-new.php" => (
            screen("post-new.php", "post", "edit.php", Some("post-new.php")),
            vec!["edit_posts"],
        ),
        "edit.php?post_type=page" => (
            screen(
                "edit.php",
                "page",
                "edit.php?post_type=page",
                Some("edit.php?post_type=page"),
            ),
            vec!["edit_pages"],
        ),
        "post-new.php?post_type=page" => (
            screen(
                "post-new.php",
                "page",
                "edit.php?post_type=page",
                Some("post-new.php?post_type=page"),
            ),
            vec!["edit_pages"],
        ),
        "edit-tags.php?taxonomy=category" => (
            screen(
                "edit-tags.php",
                "post",
                "edit.php",
                Some("edit-tags.php?taxonomy=category"),
            ),
            vec!["manage_categories"],
        ),
        "edit-tags.php?taxonomy=post_tag" => (
            screen(
                "edit-tags.php",
                "post",
                "edit.php",
                Some("edit-tags.php?taxonomy=post_tag"),
            ),
            vec!["manage_post_tags"],
        ),
        "upload.php" => (
            screen("upload.php", "attachment", "upload.php", None),
            vec!["upload_files"],
        ),
        "media-new.php" => (
            screen("media-new.php", "", "upload.php", None),
            vec!["upload_files"],
        ),
        "edit-comments.php" => (
            screen("edit-comments.php", "", "", None),
            vec!["edit_posts"],
        ),
        "themes.php" => (
            screen("themes.php", "", "themes.php", None),
            vec!["switch_themes", "edit_theme_options"],
        ),
        "site-editor.php" => (
            screen("site-editor.php", "", "themes.php", None),
            vec!["edit_theme_options"],
        ),
        "users.php" => (
            screen("users.php", "", "users.php", None),
            vec!["list_users"],
        ),
        "user-new.php" => (
            screen("user-new.php", "", users, None),
            vec!["create_users"],
        ),
        "profile.php" => (
            screen("profile.php", "", edit_users, Some("profile.php")),
            vec![],
        ),
        "tools.php" => (screen("tools.php", "", "tools.php", None), vec![]),
        "import.php" => (screen("import.php", "", "tools.php", None), vec!["import"]),
        "export.php" => (screen("export.php", "", "tools.php", None), vec!["export"]),
        "site-health.php" => (
            screen("site-health.php", "", "tools.php", None),
            vec!["view_site_health_checks"],
        ),
        "options-privacy.php" => (
            screen("options-privacy.php", "", "options-general.php", None),
            vec!["manage_privacy_options"],
        ),
        "plugins.php" => (
            screen("plugins.php", "", "plugins.php", None),
            vec!["activate_plugins"],
        ),
        "update-core.php" => (
            screen("update-core.php", "", "index.php", None),
            vec![
                "update_core",
                "update_plugins",
                "update_themes",
                "update_languages",
            ],
        ),
        options => {
            let pagenow: &'static str = Box::leak(options.to_string().into_boxed_str());
            (
                screen(pagenow, "", "options-general.php", None),
                vec!["manage_options"],
            )
        }
    }
}

/// PHP's menu under hs-admin's links, which drop `.php`.
fn hs_admin(menu: &str) -> String {
    let mut out = String::new();
    let mut rest = menu;
    while let Some(at) = rest.find("href='") {
        let (head, tail) = rest.split_at(at + 6);
        out.push_str(head);
        let end = tail.find(['\'', '?']).unwrap_or(tail.len());
        let (file, tail) = tail.split_at(end);
        out.push_str(file.strip_suffix(".php").unwrap_or(file));
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// Every case of `reference/admin-menu/golden.sh`.
#[test]
fn the_admin_menu_is_php_s() {
    let golden = include_str!("../../tests/golden/menu.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(f[0].to_string().into_boxed_str());
        let user = Role(role);
        let (screen, caps) = screen(&user, f[1]);
        let allowed = caps.is_empty() || caps.iter().any(|cap| user.can(cap));
        let ours = admin_menu(&user, &screen, Look::Block, "").filter(|_| allowed);
        let php = String::from_utf8(unhex(f[3])).unwrap();
        match (f[2], ours) {
            ("403", None) => {}
            ("200", Some(ours)) if ours == hs_admin(&php) => {}
            (status, ours) => {
                let ours = ours.unwrap_or_default();
                let expected = hs_admin(&php);
                let at = ours
                    .bytes()
                    .zip(expected.bytes())
                    .position(|(a, b)| a != b)
                    .unwrap_or(ours.len().min(expected.len()));
                let near = |t: &str| {
                    t.get(at.saturating_sub(100)..(at + 150).min(t.len()))
                        .unwrap_or_default()
                        .to_string()
                };
                failures.push(format!(
                    "{role} {} {status}\n  php:  {:?}\n  ours: {:?}",
                    f[1],
                    near(&expected),
                    near(&ours)
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} differ:\n{}",
        failures.len(),
        golden.lines().count(),
        failures
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The menu under each classic theme of `reference/package-themes` and Twenty
/// Twenty-One, and the Themes screen's buttons of the active theme.
#[test]
fn the_menu_of_a_classic_theme_is_php_s() {
    let golden = include_str!("../../tests/golden/menu-packages.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let user = Role(Box::leak(format!("{}:{}", f[0], f[1]).into_boxed_str()));
        let (pagenow, query) = f[2].split_once('?').unwrap_or((f[2], ""));
        let screen = screen(&user, pagenow).0;
        // Links to the Customizer come back to the screen without `.php`.
        let path = format!("/hs-admin/{}", link(f[2]));
        let url = format!("{SITE}{path}");
        let canonical = remove_query_arg(&crate::page::REMOVABLE, url.as_bytes());
        let canonical = String::from_utf8(canonical).unwrap();
        let back = crate::page::back(&canonical, SITE);
        let look = crate::page::look(&user);
        let ours = admin_menu(&user, &screen, look, &back).unwrap();
        let php = |at: usize| hs_admin_page(&String::from_utf8(unhex(f[at])).unwrap());
        if ours != php(4) {
            let what = crate::tests::first_difference(&php(4), &ours);
            failures.push(format!("{} {query}: {what}", f[..3].join(" ")));
        }
        if f[5].is_empty() {
            continue;
        }
        let request = crate::tests::request(&canonical, &path, &BROWSER);
        let notice = crate::appearance::Notice::default();
        let crate::posts::Answer::Page(page) = crate::appearance::themes(&user, &request, notice)
        else {
            panic!("{line:.60}");
        };
        let (_, buttons) = page.split_once("<div class=\"active-theme\">").unwrap();
        let (buttons, _) = buttons.split_once("</div>").unwrap();
        let ours = format!("<div class=\"active-theme\">{buttons}");
        if ours != php(5) {
            failures.push(format!("{} buttons:\n{ours}\n{}", f[0], php(5)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 30);
}

/// A user with just these capabilities, these comments in moderation and
/// this cached Site Health result.
struct Caps(&'static [&'static str], u64, Option<&'static str>);

impl MenuUser for Caps {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn own_types(&self) -> Vec<OwnType> {
        Vec::new()
    }
    fn can(&self, cap: &str) -> bool {
        self.0.contains(&cap)
    }
    fn moderated_comments(&self) -> u64 {
        self.1
    }
    fn transient(&self, name: &str) -> Option<Vec<u8>> {
        assert_eq!(name, "health-check-site-status-result");
        self.2.map(|json| json.as_bytes().to_vec())
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        Vec::new()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

fn dashboard() -> Screen<'static> {
    Screen {
        pagenow: "index.php",
        typenow: "",
        taxonomy: "",
        parent_file: Some("index.php"),
        submenu_file: None,
        plugin_page: None,
    }
}

/// A site that names no Site Editor file for its classic theme has no link
/// to it.
#[test]
fn a_classic_theme_may_have_no_site_editor() {
    let user = Caps(&["read", "switch_themes", "edit_theme_options"], 0, None);
    assert_eq!(user.classic_editor(), None);
    let menu = admin_menu(&user, &dashboard(), Look::Classic(false), "").unwrap();
    assert!(menu.contains(">Themes </a>"), "{menu}");
    assert!(!menu.contains("site-editor"), "{menu}");
}

/// The counts are PHP's: one comment, thousands, and the critical issues
/// of the cached Site Health check, or none when it is missing or empty.
#[test]
fn counts_read_as_php_writes_them() {
    let caps: &[&str] = &["read", "edit_posts", "view_site_health_checks"];
    let menu = admin_menu(
        &Caps(caps, 1, Some(r#"{"good":5,"recommended":2,"critical":3}"#)),
        &dashboard(),
        Look::Block,
        "",
    )
    .unwrap();
    assert!(menu.contains("count-1\"><span class=\"pending-count\" aria-hidden=\"true\">1</span><span class=\"comments-in-moderation-text screen-reader-text\">1 Comment in moderation"));
    assert!(menu.contains("Site Health <span class=\"menu-counter site-health-counter count-3\"><span class=\"count\">3</span></span>"));
    let menu = admin_menu(&Caps(caps, 123, None), &dashboard(), Look::Block, "").unwrap();
    assert!(menu.contains("aria-hidden=\"true\">123</span>"));
    for transient in [None, Some("[]"), Some("not json")] {
        let menu = admin_menu(&Caps(caps, 1234, transient), &dashboard(), Look::Block, "").unwrap();
        assert!(menu.contains("aria-hidden=\"true\">1,234</span>"));
        assert!(menu.contains("site-health-counter count-0"));
    }
}

/// The cached critical count prints as PHP prints it, rounded for its
/// number and escaped where PHP leaves it raw.
#[test]
fn odd_site_health_counts() {
    let caps: &[&str] = &["read", "edit_posts", "view_site_health_checks"];
    for (json, class, number) in [
        (r#"{"critical":-3}"#, "-3", "-3"),
        (r#"{"critical":2.7}"#, "2.7", "3"),
        (r#"{"good":1}"#, "", "0"),
        (r#"{"critical":"1\"><b>"}"#, "1&quot;&gt;&lt;b&gt;", "1"),
    ] {
        let menu = admin_menu(&Caps(caps, 0, Some(json)), &dashboard(), Look::Block, "").unwrap();
        let expected =
            format!("site-health-counter count-{class}\"><span class=\"count\">{number}</span>");
        let at = menu.find("site-health-counter").unwrap();
        assert!(
            menu.contains(&expected),
            "{json}: {}",
            menu.get(at..at + 120).unwrap()
        );
    }
}

/// A role that may add users but not list them gets them under Profile,
/// and one that may list them but not add them has no Add User.
#[test]
fn adding_users_without_listing_them() {
    let menu = admin_menu(
        &Caps(&["read", "list_users"], 0, None),
        &dashboard(),
        Look::Block,
        "",
    )
    .unwrap();
    assert!(menu.contains("All Users</a></li><li><a href='profile'>Profile</a></li>"));
    let menu = admin_menu(
        &Caps(&["read", "create_users"], 0, None),
        &dashboard(),
        Look::Block,
        "",
    )
    .unwrap();
    assert!(menu.contains("<li class=\"wp-first-item\"><a href='profile' class=\"wp-first-item\">Profile</a></li><li><a href='user-new'>Add User</a></li>"));
}

/// A page the user may not reach under its parent is turned away, even
/// when the parent also lists it.
#[test]
fn a_denied_page_under_its_parent() {
    let mut menu = build(&Caps(&["read", "edit_posts"], 0, None), Look::Block, "");
    menu.submenu_nopriv
        .push(("tools.php".into(), "tools.php".into()));
    let screen = Screen {
        pagenow: "tools.php",
        typenow: "",
        taxonomy: "",
        parent_file: Some("tools.php"),
        submenu_file: None,
        plugin_page: None,
    };
    let user = Caps(&["read", "edit_posts"], 0, None);
    assert!(!can_access(&menu, &user, &screen, &mut String::new()));
}

fn screen_of(
    pagenow: &'static str,
    typenow: &'static str,
    parent_file: &'static str,
) -> Screen<'static> {
    Screen {
        pagenow,
        typenow,
        taxonomy: "",
        parent_file: Some(parent_file).filter(|p| !p.is_empty()),
        submenu_file: None,
        plugin_page: None,
    }
}

/// `get_admin_page_parent()` finds the parent a screen does not give, by
/// its file or its post type, and leaves one with a query alone.
#[test]
fn the_parent_is_found_as_php_finds_it() {
    let admin = Role("administrator");
    let current = |screen: &Screen| {
        let menu = admin_menu(&admin, screen, Look::Block, "").unwrap();
        let at = menu.find("wp-has-current-submenu").unwrap();
        menu.get(at..)
            .unwrap()
            .split("id=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string()
    };
    assert_eq!(current(&screen_of("media-new.php", "", "")), "menu-media");
    assert_eq!(
        current(&screen_of("media-new.php", "", "index.php")),
        "menu-media"
    );
    assert_eq!(
        current(&screen_of("post-new.php", "page", "")),
        "menu-pages"
    );
    // A parent with a query stays, whatever else the file matches.
    let menu = admin_menu(
        &admin,
        &screen_of("edit.php", "", "edit.php?post_type=page"),
        Look::Block,
        "",
    )
    .unwrap();
    assert!(menu.contains(
        "wp-has-current-submenu wp-menu-open menu-top menu-icon-page\" id=\"menu-pages\""
    ));
}

/// A menu the user may not open, with submenu items they may, becomes
/// the first of them: Tools for someone who may import and export.
#[test]
fn a_menu_moves_to_its_first_item_the_user_may_reach() {
    let user = Caps(&["read", "import", "export"], 0, None);
    let menu = admin_menu(&user, &dashboard(), Look::Block, "").unwrap();
    let tools = menu
        .split("<li")
        .find(|item| item.contains("menu-icon-tools"))
        .unwrap();
    assert!(tools.contains("<a href='import'"), "{tools}");
    let mut parent = String::new();
    let built = {
        let mut menu = build(&user, Look::Block, "");
        prune(&mut menu, &user);
        menu
    };
    assert!(can_access(
        &built,
        &user,
        &screen_of("import.php", "", ""),
        &mut parent
    ));
    assert!(!can_access(
        &built,
        &user,
        &screen_of("theme-editor.php", "", ""),
        &mut String::new()
    ));
}

/// A screen of a post type whose list is in the menu goes by the menu
/// item's capability.
#[test]
fn a_typed_screen_needs_its_menu_item() {
    let user = Caps(&["read"], 0, None);
    let menu = Menu {
        items: vec![
            (1.0, item("Read", "read", "index.php", "x", "", "")),
            (2.0, item("Things", "nope", "x.php", "x", "", "")),
        ],
        submenu: Submenu(vec![(
            "x.php".into(),
            vec![sub("All", "read", "x.php?post_type=thing")],
        )]),
        ..Menu::default()
    };
    assert!(!can_access(
        &menu,
        &user,
        &screen_of("x.php", "thing", ""),
        &mut String::new()
    ));
}

/// Text inside a tag is not the title's, even when the tag never closes.
#[test]
fn root_text_leaves_tags_out() {
    assert_eq!(root_text("A <b>x</b> B "), "A  B");
    assert_eq!(root_text("a <b>c"), "a");
}

/// Links to hs-admin's screens lose `.php` in every form a page prints
/// them; other `.php` names and paths are kept.
#[test]
fn links_name_screens_without_php() {
    for (html, clean) in [
        (
            "<a href=\"/hs-admin/edit.php?post_type=page\">",
            "<a href=\"/hs-admin/edit?post_type=page\">",
        ),
        (
            "<a href='/hs-admin/users.php'>",
            "<a href='/hs-admin/users'>",
        ),
        (
            "/hs-admin/post.php#x /hs-admin/index.php",
            "/hs-admin/post#x /hs-admin/index",
        ),
        (
            "{\"url\":\"http:\\/\\/x\\/hs-admin\\/async-upload.php\"}",
            "{\"url\":\"http:\\/\\/x\\/hs-admin\\/async-upload\"}",
        ),
        (
            "redirect_to=http%3A%2F%2Fx%2Fhs-admin%2Fedit.php%3Fpost_type%3Dpage&amp;a=1",
            "redirect_to=http%3A%2F%2Fx%2Fhs-admin%2Fedit%3Fpost_type%3Dpage&amp;a=1",
        ),
        (
            "<form action=\"options.php\" method=\"post\">",
            "<form action=\"options\" method=\"post\">",
        ),
        ("<form action='comment.php'>", "<form action='comment'>"),
        (
            "<a href=\"edit-tags.php?taxonomy=category\">",
            "<a href=\"edit-tags?taxonomy=category\">",
        ),
        ("<a href='user-edit.php'>", "<a href='user-edit'>"),
        // Not a screen: other folders, longer names, another extension.
        (
            "/hs-admin/css/x.php /hs-admin/.php",
            "/hs-admin/css/x.php /hs-admin/.php",
        ),
        (
            "/hs-admin/a.phpx /hs-admin/a.php_ /hs-admin/a.php-b",
            "/hs-admin/a.phpx /hs-admin/a.php_ /hs-admin/a.php-b",
        ),
        (
            "/hs-admin/a.php.bak /hs-admin/a.php/b",
            "/hs-admin/a.php.bak /hs-admin/a.php/b",
        ),
        (
            "href=\"http://x/wp-comments-post.php\" action=\"/wp-cron.php\"",
            "href=\"http://x/wp-comments-post.php\" action=\"/wp-cron.php\"",
        ),
        (
            "/wp-admin/edit.php hs-admin/edit.php",
            "/wp-admin/edit.php hs-admin/edit.php",
        ),
        ("é/hs-admin/edit.phpé", "é/hs-admin/edité"),
        ("/hs-admin/edit.php", "/hs-admin/edit"),
    ] {
        assert_eq!(clean_links(html), clean, "{html}");
    }
}

/// A user with these capabilities and the active extensions' pages.
struct Paged(&'static [&'static str], Vec<crate::menu::PluginPage>);

/// [`Paged`] with the entries the extensions take out.
struct Hiding(Paged, Vec<(String, String)>);

impl MenuUser for Hiding {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        self.0.own_taxonomies()
    }
    fn own_types(&self) -> Vec<OwnType> {
        self.0.own_types()
    }
    fn can(&self, cap: &str) -> bool {
        self.0.can(cap)
    }
    fn moderated_comments(&self) -> u64 {
        self.0.moderated_comments()
    }
    fn transient(&self, name: &str) -> Option<Vec<u8>> {
        self.0.transient(name)
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        self.0.plugin_pages()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        self.1.clone()
    }
}

impl MenuUser for Paged {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn own_types(&self) -> Vec<OwnType> {
        Vec::new()
    }
    fn can(&self, cap: &str) -> bool {
        self.0.contains(&cap)
    }
    fn moderated_comments(&self) -> u64 {
        0
    }
    fn transient(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        self.1.clone()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

fn plugin(
    parent: Option<&str>,
    cap: &str,
    slug: &str,
    position: Option<f64>,
) -> crate::menu::PluginPage {
    crate::menu::PluginPage {
        parent: parent.map(String::from),
        page_title: slug.into(),
        menu_title: slug.into(),
        capability: cap.into(),
        slug: slug.into(),
        icon: String::new(),
        position,
    }
}

fn asked(pagenow: &'static str, page: &'static str) -> Screen<'static> {
    Screen {
        pagenow,
        typenow: "",
        taxonomy: "",
        parent_file: None,
        submenu_file: None,
        plugin_page: Some(page),
    }
}

#[test]
fn the_parent_title_and_the_child_capability_determine_the_hook() {
    let pages = vec![
        PluginPage {
            menu_title: "My Shop".into(),
            ..plugin(None, "read", "shop", None)
        },
        plugin(Some("shop"), "manage_options", "cart.php", None),
    ];
    let user = Paged(&["read", "manage_options"], pages.clone());
    let screen = asked("admin.php", "cart.php");
    assert!(admin_page_exists(&user, &screen));
    let hook = plugin_page_hook(&user, "admin.php", "cart.php");
    assert_eq!(hook.as_deref(), Some("my-shop_page_cart"));
    let user = Paged(&["read"], pages);
    assert!(admin_page_exists(&user, &screen));
    assert!(admin_menu(&user, &screen, Look::Block, "").is_none());
    assert_eq!(plugin_page_hook(&user, "admin.php", "cart.php"), None);
}

/// Extensions' pages go where `add_menu_page()` and `add_submenu_page()`
/// put them: a taken position moved a little past it, a free one kept,
/// first in a submenu, under a menu that moved; denied ones left out and
/// refused, as `user_can_access_admin_page()` refuses them.
#[test]
fn extension_pages_take_php_s_places() {
    let user = Paged(
        &["read", "import", "export", "manage_options"],
        vec![
            plugin(None, "read", "ext-a", Some(80.0)),
            crate::menu::PluginPage {
                icon: "dashicons-x".into(),
                ..plugin(None, "read", "ext-b", Some(3.0))
            },
            plugin(None, "nope", "ext-locked", None),
            plugin(Some("ext-locked"), "read", "ext-open", None),
            plugin(None, "nope", "ext-hidden", None),
            plugin(Some("options-general.php"), "read", "ext-first", Some(0.0)),
            plugin(Some("options-general.php"), "nope", "ext-denied", None),
            plugin(Some("tools.php"), "read", "ext-tool", None),
            // Taken places, each moved by its slug's and title's hash.
            plugin(None, "read", "ext-g", Some(80.0)),
            plugin(None, "read", "ext-f", Some(3.0)),
            plugin(None, "read", "ext-e", None),
            plugin(None, "read", "ext-h", Some(101.0)),
        ],
    );
    let menu = admin_menu(&user, &dashboard(), Look::Block, "").unwrap();
    let at = |text: &str| menu.find(text).unwrap_or_else(|| panic!("{text}"));
    assert!(at("menu-dashboard") < at("toplevel_page_ext-b"));
    assert!(at("toplevel_page_ext-b") < at("wp-menu-separator"));
    assert!(at("menu-settings") < at("toplevel_page_ext-a"));
    // 80.07212 and 80.25761, 3 and 3.27759, then 100, 101.02914 and 102.
    assert!(at("toplevel_page_ext-g") < at("toplevel_page_ext-a"));
    assert!(at("toplevel_page_ext-b") < at("toplevel_page_ext-f"));
    assert!(at("toplevel_page_ext-a") < at("toplevel_page_ext-locked"));
    assert!(at("toplevel_page_ext-locked") < at("toplevel_page_ext-h"));
    assert!(at("toplevel_page_ext-h") < at("toplevel_page_ext-e"));
    assert!(at("\n\t<a href='admin?page=ext-a'") > 0);
    assert!(!menu.contains("ext-hidden") && !menu.contains("ext-denied"));
    assert!(at("dashicons-before dashicons-x") > at("toplevel_page_ext-b"));
    // Under a menu the user may not open, its first page is not copied.
    assert!(at("admin?page=ext-open") > at("toplevel_page_ext-locked"));
    assert!(!menu.contains("admin?page=ext-locked"));
    assert!(at("<a href='admin?page=ext-first' class=\"wp-has-submenu") > 0);
    assert!(at("<li class=\"wp-first-item\"><a href='options-general?page=ext-first'") > 0);
    assert!(at("<a href='import?page=ext-tool'>ext-tool</a>") > 0);
    let current = admin_menu(
        &user,
        &asked("options-general.php", "ext-first"),
        Look::Block,
        "",
    );
    assert!(current.unwrap().contains(
        "<li class=\"wp-first-item current\"><a href='options-general?page=ext-first' class=\"wp-first-item current\" aria-current=\"page\">"
    ));
    for (pagenow, page) in [
        ("admin.php", "ext-hidden"),
        ("options-general.php", "ext-denied"),
        ("admin.php", "ext-unknown"),
    ] {
        assert!(
            admin_menu(&user, &asked(pagenow, page), Look::Block, "").is_none(),
            "{page}"
        );
    }
    assert!(admin_menu(&user, &asked("admin.php", "ext-b"), Look::Block, "").is_some());
    assert_eq!(
        plugin_page_hook(&user, "options-general.php", "ext-first").as_deref(),
        Some("settings_page_ext-first")
    );
    assert_eq!(plugin_page_hook(&user, "tools.php", "ext-first"), None);
    let commands = commands(&user, Look::Block, "", &|path| format!("/x/{path}"));
    let url = |name: &str| {
        let found = commands.iter().find(|(_, _, named)| named == name);
        found.map(|(_, url, _)| url.as_str())
    };
    assert_eq!(url("ext-b"), Some("/x/admin?page=ext-b"));
    assert_eq!(
        url("options-general.php-ext-first"),
        Some("/x/options-general?page=ext-first")
    );
}

/// `add_submenu_page()` of a menu's own slug, added first, is the submenu's
/// first entry with its own title, and no entry for the menu is added before
/// it; added after another page it is a second entry, as PHP appends it.
#[test]
fn a_submenu_page_of_its_menu_s_slug_is_the_first_entry() {
    let titled = |parent: Option<&str>, title: &str, slug: &str| crate::menu::PluginPage {
        menu_title: title.into(),
        ..plugin(parent, "read", slug, None)
    };
    let menu_of = |pages: Vec<crate::menu::PluginPage>| {
        let user = Paged(&["read"], pages);
        admin_menu(&user, &dashboard(), Look::Block, "").unwrap()
    };
    let menu = menu_of(vec![
        titled(None, "Shop", "ext-shop"),
        titled(Some("ext-shop"), "Orders", "ext-shop"),
        titled(Some("ext-shop"), "Reports", "ext-reports"),
    ]);
    assert!(menu.contains("<li class=\"wp-first-item\"><a href='admin?page=ext-shop' class=\"wp-first-item\">Orders</a></li>"));
    assert!(menu.contains("<a href='admin?page=ext-reports'>Reports</a>"));
    assert!(!menu.contains("class=\"wp-first-item\">Shop</a>"), "{menu}");
    // Another page first: the menu's own entry is there, and this one last.
    let menu = menu_of(vec![
        titled(None, "Shop", "ext-shop"),
        titled(Some("ext-shop"), "Reports", "ext-reports"),
        titled(Some("ext-shop"), "Orders", "ext-shop"),
    ]);
    assert!(menu.contains("class=\"wp-first-item\">Shop</a>"), "{menu}");
    let at = |text: &str| menu.find(text).unwrap_or_else(|| panic!("{text}"));
    assert!(at(">Reports</a>") < at(">Orders</a>"));
}

/// A page whose slug is a file name (`add_menu_page( ..., 'list.php' )`) is
/// no core file: it and the pages under it link through `admin.php`, its hook
/// leaves `.php` out, and the command palette gives the slug, as PHP does.
#[test]
fn a_page_named_like_a_file_is_an_extension_s() {
    let user = Paged(
        &["read", "manage_options"],
        vec![
            plugin(None, "read", "ext-file.php", None),
            plugin(Some("ext-file.php"), "read", "ext-sub.php", None),
        ],
    );
    let menu = admin_menu(&user, &dashboard(), Look::Block, "").unwrap();
    assert!(menu.contains("toplevel_page_ext-file"));
    assert!(menu.contains("<a href='admin?page=ext-file.php' class="));
    assert!(menu.contains("<a href='admin?page=ext-sub.php'>ext-sub.php</a>"));
    assert!(!menu.contains("ext-file?page"));
    let screen = asked("admin.php", "ext-sub.php");
    let current = admin_menu(&user, &screen, Look::Block, "").unwrap();
    assert_eq!(current.matches("aria-current=\"page\"").count(), 1);
    assert!(
        current
            .contains("<a href='admin?page=ext-sub.php' class=\"current\" aria-current=\"page\">")
    );
    assert_eq!(
        plugin_page_hook(&user, "admin.php", "ext-file.php").as_deref(),
        Some("toplevel_page_ext-file")
    );
    assert_eq!(
        plugin_page_hook(&user, "admin.php", "ext-sub.php").as_deref(),
        Some("ext-file-php_page_ext-sub")
    );
    let commands = commands(&user, Look::Block, "", &|path| format!("/x/{path}"));
    let url = |name: &str| {
        let found = commands.iter().find(|(_, _, named)| named == name);
        found.map(|(_, url, _)| url.as_str())
    };
    assert_eq!(url("ext-file.php"), Some("ext-file"));
    assert_eq!(url("ext-file.php-ext-sub.php"), Some("ext-sub"));
}

/// `remove_submenu_page()` leaves the menu without the entry and who may
/// open its page as it was: a page of core's, an extension's own, and one
/// the user may not open. Fractional positions sort as numbers in text do.
#[test]
fn a_hidden_entry_changes_only_the_menu() {
    let pages = || {
        vec![
            plugin(None, "read", "ext-top", Some(58.5)),
            plugin(None, "read", "ext-before", Some(58.25)),
            plugin(Some("ext-top"), "read", "ext-shown", None),
            plugin(Some("ext-top"), "read", "ext-gone", None),
            plugin(Some("ext-top"), "nope", "ext-denied", None),
            plugin(None, "read", "ext-alone", None),
            plugin(Some("ext-alone"), "read", "ext-sub", None),
            plugin(None, "nope", "ext-shut", None),
            plugin(Some("ext-shut"), "read", "ext-stays", None),
            plugin(Some("ext-shut"), "read", "ext-leaves", None),
        ]
    };
    let entries = [
        ("ext-alone", "ext-alone"),
        ("ext-alone", "ext-sub"),
        ("ext-top", "ext-top"),
        ("ext-top", "ext-gone"),
        ("ext-top", "ext-denied"),
        ("ext-top", "ext-none"),
        ("ext-none", "ext-gone"),
        ("ext-shut", "ext-leaves"),
        ("options-general.php", "options-writing.php"),
    ];
    let hidden = entries.map(|(menu, item)| (menu.to_string(), item.to_string()));
    let user = |caps| Hiding(Paged(caps, pages()), hidden.to_vec());
    let admin = user(&["read", "manage_options"]);
    let core = |pagenow: &'static str| Screen {
        plugin_page: None,
        ..asked(pagenow, "")
    };
    let menu = admin_menu(&admin, &dashboard(), Look::Block, "").unwrap();
    let at = |text: &str| menu.find(text).unwrap_or_else(|| panic!("{text}"));
    // As text, 5 comes before 25.
    assert!(at("toplevel_page_ext-top") < at("toplevel_page_ext-before"));
    assert!(menu.contains("<a href='admin?page=ext-shown'"));
    assert!(!menu.contains("page=ext-top'") && !menu.contains("page=ext-gone'"));
    assert!(menu.contains("options-reading") && !menu.contains("options-writing"));
    // A menu without an entry left is a link to its own page.
    let alone = menu.matches("page=ext-alone").count();
    assert!(alone > 0 && !menu.contains("page=ext-sub"), "{alone}");
    let opens =
        |user: &Hiding, screen: &Screen| admin_menu(user, screen, Look::Block, "").is_some();
    let reader = user(&["read"]);
    for (user, writing) in [(&admin, true), (&reader, false)] {
        assert!(opens(user, &asked("admin.php", "ext-gone")));
        // The last one's own capability decides, not its menu's.
        for page in ["ext-top", "ext-alone", "ext-sub", "ext-leaves"] {
            assert!(opens(user, &asked("admin.php", page)), "{page}");
        }
        assert!(!opens(user, &asked("admin.php", "ext-denied")));
        assert_eq!(opens(user, &core("options-writing.php")), writing);
    }
}

#[test]
fn the_menu_image_follows_the_icon() {
    let image = |icon| menu_image(icon);
    assert_eq!(
        image(""),
        (" dashicons-before".into(), String::new(), String::new())
    );
    for icon in ["none", "div"] {
        assert_eq!(
            image(icon),
            (" dashicons-before".into(), String::new(), "<br />".into())
        );
    }
    let (class, style, content) = image("data:image/svg+xml;base64,PHN2Zy8+");
    assert_eq!(class, " svg");
    assert_eq!(
        style,
        " style=\"background-image:url('data:image/svg+xml;base64,PHN2Zy8+')\""
    );
    assert_eq!(content, "<br />");
    // A Dashicon with a replacement, and a namespaced name itself.
    for icon in ["dashicons-dashboard", "core-admin/dashboard"] {
        let (class, style, content) = image(icon);
        assert_eq!(class, " dashicons-before svg-icon");
        assert_eq!(style, "");
        assert!(content.starts_with("<svg aria-hidden=\"true\""), "{icon}");
    }
    // Without a replacement the Dashicons font draws it; an unregistered
    // name leaves the image empty.
    assert_eq!(
        image("dashicons-awards"),
        (
            " dashicons-before dashicons-awards".into(),
            String::new(),
            "<br />".into()
        )
    );
    assert_eq!(
        image("plugin/icon"),
        (" dashicons-before".into(), String::new(), "<br />".into())
    );
    assert_eq!(
        image("http://example.org/a.png"),
        (
            " dashicons-before".into(),
            String::new(),
            "<img src=\"http://example.org/a.png\" alt=\"\" />".into()
        )
    );
}

/// The Customizer's links in the Appearance menu, in its commands and in the
/// toolbar of a page, as `reference/customize-links/golden.sh` has PHP print
/// them for the administrator, an editor and, on the page, a visitor.
#[test]
fn the_customizer_s_links_are_php_s() {
    let part = |page: &str, start: &str, end: &str| {
        let (_, rest) = page.split_once(start).unwrap_or_default();
        let (part, _) = rest.split_once(end).unwrap_or_default();
        part.to_string()
    };
    let golden = include_str!("../../tests/golden/customize-links.tsv");
    let (mut failures, mut shown) = (Vec::new(), 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let php = |at: usize| hs_admin_page(&String::from_utf8(unhex(f[at])).unwrap());
        if f[1] == "visitor" {
            assert_eq!(f[3..], ["", "", ""], "{line}");
            continue;
        }
        let user = Role(Box::leak(format!("ln{}:{}", f[0], f[1]).into_boxed_str()));
        let look = match f[0] {
            "block" | "hooked" | "blockhead" => Look::Block,
            _ => Look::Classic(false),
        };
        let ours = if let Some(path) = f[2].strip_prefix("/wp-admin/tools.php") {
            let url = format!("{SITE}/hs-admin/tools{path}");
            let canonical = remove_query_arg(&crate::page::REMOVABLE, url.as_bytes());
            let back = crate::page::back(&String::from_utf8(canonical).unwrap(), SITE);
            let screen = screen_of("tools.php", "", "tools.php");
            let menu = admin_menu(&user, &screen, look, &back).unwrap();
            let commands: Vec<String> = commands(&user, look, &back, &|path| path.into())
                .into_iter()
                .filter(|(label, _, _)| label.starts_with("Appearance"))
                .map(|(label, url, name)| {
                    use crate::page::{json, object, text};
                    let entry = [("label", label), ("url", url), ("name", name)];
                    let entry = entry.iter().map(|(key, value)| (*key, text(value)));
                    json(&object(entry.collect()))
                })
                .collect();
            let menu = part(&menu, "id=\"menu-appearance\">", "</ul></li>");
            [menu, commands.join(","), String::new()]
        } else {
            let bar = ClassicBar::default();
            let page = FrontPage {
                theme: match look {
                    Look::Block => PageTheme::Block("theme//index"),
                    Look::Classic(_) => PageTheme::Classic(&bar),
                },
                edit: None,
                url: format!("{SITE}{}", f[2]).leak().as_bytes(),
            };
            let bar = clean_links(&front_bar(&user, &BROWSER, &page));
            let node = part(
                &bar,
                "<li role='group' id='wp-admin-bar-customize'",
                "</li>",
            );
            [String::new(), String::new(), node]
        };
        let php = [
            part(&php(3), "id=\"menu-appearance\">", "</ul></li>"),
            php(4),
            part(
                &php(5),
                "<li role='group' id='wp-admin-bar-customize'",
                "</li>",
            ),
        ];
        shown += php.iter().filter(|part| !part.is_empty()).count();
        if ours != php {
            failures.push(format!("{line:.60}\n{ours:#?}\n{php:#?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((golden.lines().count(), shown), (54, 32));
}

#[test]
fn appearance_lists_the_screens_of_a_block_and_a_classic_theme() {
    let titles = |look| {
        let mut menu = Registry::default();
        menu.appearance(&Role("administrator"), look, "");
        let sub = menu.submenu.get("themes.php");
        sub.iter().map(|s| s.title.clone()).collect::<Vec<_>>()
    };
    assert_eq!(titles(Look::Block), ["Themes ", "Editor", "Fonts"]);
    assert_eq!(
        titles(Look::Classic(false)),
        ["Themes ", "Fonts", "Customize"]
    );
    // A user that says nothing of the theme or of `customize_register` has
    // neither the Widgets screen nor links to the Customizer.
    let mut menu = Registry::default();
    let caps = &["switch_themes", "edit_theme_options", "customize"];
    menu.appearance(&Caps(caps, 0, None), Look::Block, "");
    let sub = menu.submenu.get("themes.php");
    let titles: Vec<&str> = sub.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Themes ", "Editor", "Fonts"]);
}

/// A user with these post types of the extensions.
struct Shop(Vec<OwnType>);

impl MenuUser for Shop {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn can(&self, _: &str) -> bool {
        true
    }
    fn own_types(&self) -> Vec<OwnType> {
        self.0.clone()
    }
    fn moderated_comments(&self) -> u64 {
        0
    }
    fn transient(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        Vec::new()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// Each takes the first free place from its position, or after Comments,
/// never a separator's, with its icon; one out of the menu takes none.
#[test]
fn the_extensions_types_take_php_s_places() {
    let kind = |name: &str, args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        OwnType::registered(name, &args, Vec::new())
    };
    let icon = "data:image/svg+xml;base64,PHN2Zy8+";
    let shop = Shop(vec![
        kind("ext_a", r#"{"public":true}"#),
        kind("ext_off", r#"{"public":true,"show_in_menu":false}"#),
        kind("ext_under", r#"{"public":true,"show_in_menu":"tools.php"}"#),
        kind(
            "ext_b",
            r#"{"public":true,"menu_icon":"http://example.org/a.png?a=1&b=2"}"#,
        ),
        kind(
            "ext_c",
            r#"{"public":true,"menu_position":26,"menu_icon":"dashicons-cart"}"#,
        ),
        kind(
            "ext_d",
            &format!(r#"{{"public":true,"menu_position":59,"menu_icon":"{icon}"}}"#),
        ),
        kind(
            "ext_e",
            r#"{"public":true,"menu_position":9223372036854775807}"#,
        ),
    ]);
    let mut menu = Registry::default();
    menu.own_post_types(&shop);
    let placed: Vec<(i32, &str, &str)> = menu
        .items
        .iter()
        .map(|(at, item)| (*at, item.id.as_str(), item.icon.as_str()))
        .collect();
    assert_eq!(
        placed,
        [
            (26, "menu-posts-ext_a", "dashicons-admin-post"),
            (
                27,
                "menu-posts-ext_b",
                "http://example.org/a.png?a=1&#038;b=2"
            ),
            (28, "menu-posts-ext_c", "dashicons-cart"),
            (61, "menu-posts-ext_d", icon),
            (i32::MAX, "menu-posts-ext_e", "dashicons-admin-post"),
        ]
    );
}

/// A user of the shop with a page under the menu of one of its types.
struct Under(Shop, Vec<crate::menu::PluginPage>);

impl MenuUser for Under {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn can(&self, cap: &str) -> bool {
        cap != "ext_denied"
    }
    fn own_types(&self) -> Vec<OwnType> {
        self.0.own_types()
    }
    fn moderated_comments(&self) -> u64 {
        0
    }
    fn transient(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        self.1.clone()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// A page added under `edit.php?post_type=<type>` is a submenu of that type's
/// menu, reached asked under `edit.php` with the type, its hook named for the
/// type; asked under another type, or none, it is refused.
#[test]
fn a_page_under_a_post_type_s_menu_is_reached_with_the_type() {
    let args = hyscribe_phpser::json_decode(br#"{"public":true}"#).unwrap();
    let kinds = vec![
        OwnType::registered("ext_ticket", &args, Vec::new()),
        OwnType::registered("ext_lease", &args, Vec::new()),
    ];
    let under = "edit.php?post_type=ext_ticket";
    let user = Under(
        Shop(kinds),
        vec![
            plugin(Some(under), "read", "ext-reports", None),
            plugin(Some(under), "ext_denied", "ext-denied", None),
        ],
    );
    let screen = |typenow, page| Screen {
        typenow,
        ..asked("edit.php", page)
    };
    // The same slug under another type's menu is not the current page.
    let twin = Under(
        Shop(user.0.own_types()),
        vec![
            plugin(Some(under), "read", "ext-reports", None),
            plugin(
                Some("edit.php?post_type=ext_lease"),
                "read",
                "ext-reports",
                None,
            ),
        ],
    );
    let both = admin_menu(&twin, &screen("ext_ticket", "ext-reports"), Look::Block, "").unwrap();
    assert_eq!(both.matches("aria-current=\"page\"").count(), 1);
    assert!(both.contains("edit?post_type=ext_lease&#038;page=ext-reports'>"));
    let menu = admin_menu(&user, &screen("ext_ticket", "ext-reports"), Look::Block, "").unwrap();
    assert!(!menu.contains("ext-denied"));
    assert!(menu.contains(
        "<li class=\"current\"><a href='edit?post_type=ext_ticket&#038;page=ext-reports' class=\"current\" aria-current=\"page\">"
    ));
    assert!(admin_menu(&user, &screen("ext_ticket", "ext-denied"), Look::Block, "").is_none());
    // PHP refuses these later, where no callback is on the page's hook.
    assert!(admin_menu(&user, &screen("ext_lease", "ext-reports"), Look::Block, "").is_some());
    assert!(admin_menu(&user, &screen("", "ext-reports"), Look::Block, "").is_none());
    // `wp_admin_page_exists()`: under the posts menu it is no page; under the
    // type's, or one the user lacks the capability for, it is.
    assert!(admin_page_exists(
        &user,
        &screen("ext_ticket", "ext-reports")
    ));
    assert!(admin_page_exists(
        &user,
        &screen("ext_ticket", "ext-denied")
    ));
    assert!(admin_page_exists(
        &user,
        &screen("ext_lease", "ext-reports")
    ));
    assert!(!admin_page_exists(&user, &screen("", "ext-reports")));
    // A top-level page the user lacks the capability for is no missing page.
    let top = Under(
        Shop(Vec::new()),
        vec![plugin(None, "ext_denied", "ext-top", Some(80.0))],
    );
    let on_top = |page| Screen {
        pagenow: "admin.php",
        ..asked("admin.php", page)
    };
    assert!(admin_page_exists(&top, &on_top("ext-top")));
    assert!(!admin_page_exists(&top, &on_top("ext-none")));
    assert!(!admin_page_exists(
        &user,
        &screen("ext_ticket", "ext-missing")
    ));
    assert!(admin_page_exists(
        &user,
        &Screen {
            plugin_page: None,
            ..screen("", "")
        }
    ));
    assert_eq!(
        plugin_page_hook(&user, under, "ext-reports").as_deref(),
        Some("ext_ticket_page_ext-reports")
    );
    assert_eq!(plugin_page_hook(&user, "edit.php", "ext-reports"), None);
    assert_eq!(
        plugin_page_hook(&user, "edit.php?post_type=ext_lease", "ext-reports"),
        None
    );
}

/// A user with these post types and taxonomies of the extensions.
struct Taxed(Vec<OwnType>, Vec<crate::own_taxonomies::TaxonomyScreen>);

impl MenuUser for Taxed {
    fn can(&self, _: &str) -> bool {
        true
    }
    fn own_types(&self) -> Vec<OwnType> {
        self.0.clone()
    }
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        self.1.clone()
    }
    fn moderated_comments(&self) -> u64 {
        0
    }
    fn transient(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn plugin_pages(&self) -> Vec<crate::menu::PluginPage> {
        Vec::new()
    }
    fn hidden_items(&self) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// `wp-admin/menu.php` adds an item for each taxonomy that shows in the menu
/// under each post type it is registered for, after the post type's own
/// items: `edit-tags.php?taxonomy=<name>`, with `&amp;post_type=` for any
/// type but posts, behind the taxonomy's `manage_terms` capability.
#[test]
fn a_taxonomy_has_an_item_under_each_post_type_it_is_registered_for() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let taxonomy = |name: &str, types: &[&str], args: &str| {
        let types: Vec<String> = types.iter().map(ToString::to_string).collect();
        crate::own_taxonomies::TaxonomyScreen::registered(name, &types, &json(args))
    };
    let kind = OwnType::registered("ext_a", &json(r#"{"public":true}"#), Vec::new());
    let user = Taxed(
        vec![kind],
        vec![
            taxonomy(
                "ext_brand",
                &["post", "page", "ext_a"],
                r#"{"labels":{"menu_name":"Brands"},"capabilities":{"manage_terms":"manage_brands"}}"#,
            ),
            taxonomy("ext_hidden", &["post"], r#"{"show_in_menu":false}"#),
            taxonomy("ext_other", &["ext_b"], "{}"),
        ],
    );
    let mut menu = Registry::default();
    menu.post_types(&user);
    menu.own_post_types(&user);
    let items = |parent: &str| -> Vec<(String, String, String)> {
        let entries = menu.submenu.get(parent).iter();
        let entries = entries.map(|s| (s.title.clone(), s.cap.clone(), s.slug.clone()));
        entries.collect()
    };
    let brand = |slug: &str| {
        (
            "Brands".to_string(),
            "manage_brands".to_string(),
            slug.to_string(),
        )
    };
    assert_eq!(
        items("edit.php").last(),
        Some(&brand("edit-tags.php?taxonomy=ext_brand"))
    );
    assert_eq!(
        items("edit.php?post_type=page").last(),
        Some(&brand(
            "edit-tags.php?taxonomy=ext_brand&amp;post_type=page"
        ))
    );
    assert_eq!(
        items("edit.php?post_type=ext_a").last(),
        Some(&brand(
            "edit-tags.php?taxonomy=ext_brand&amp;post_type=ext_a"
        ))
    );
    for parent in [
        "edit.php",
        "edit.php?post_type=page",
        "edit.php?post_type=ext_a",
    ] {
        let slugs: Vec<String> = items(parent).into_iter().map(|(_, _, slug)| slug).collect();
        assert!(
            !slugs
                .iter()
                .any(|slug| slug.contains("ext_hidden") || slug.contains("ext_other"))
        );
    }
}

/// The top level items of a menu, by their ids, with their classes.
fn tops(menu: &str) -> Vec<(String, String)> {
    menu.split("<li class=\"")
        .skip(1)
        .filter(|item| item.contains("id=\"menu-") || item.contains("wp-menu-separator"))
        .filter(|item| {
            item.split('"')
                .next()
                .is_some_and(|c| c.contains("menu-top"))
        })
        .map(|item| {
            let classes = item.split('"').next().unwrap().to_string();
            let id = item
                .split("id=\"")
                .nth(1)
                .and_then(|id| id.split('"').next())
                .unwrap_or("")
                .to_string();
            (id, classes)
        })
        .filter(|(id, _)| id.starts_with("menu-"))
        .collect()
}

/// `custom_menu_order` and `menu_order`: nothing changes until the first
/// is true; then the slugs `menu_order` names come first in its order, the
/// rest after in theirs, and `usort()` numbers the items from 0, so the
/// first one gets the classes of key 0 (`menu-top-first`, once more).
#[test]
fn the_menu_follows_menu_order_only_when_asked() {
    let role = Role("administrator");
    let menu = |answers: &[(&str, Value)]| {
        hyscribe_testkit::hooks::recorded(answers, || {
            admin_menu(&role, &dashboard(), Look::Block, "").unwrap()
        })
    };
    let ordering = |fired: &[hyscribe_testkit::hooks::Fired]| {
        fired
            .iter()
            .filter(|(hook, ..)| {
                !["map_meta_cap", "user_has_cap", "sanitize_title"].contains(&hook.as_str())
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    let (plain, fired) = menu(&[]);
    let names: Vec<_> = ordering(&fired)
        .into_iter()
        .map(|(hook, ..)| hook)
        .collect();
    assert_eq!(names, ["custom_menu_order"]);
    let list = |slugs: &[&str]| {
        Value::Array(
            slugs
                .iter()
                .enumerate()
                .map(|(at, slug)| (Key::Int(at as i64), Value::String(slug.as_bytes().to_vec())))
                .collect(),
        )
    };
    // The answer of `menu_order` alone is not read without the first filter.
    let order = list(&["options-general.php", "upload.php"]);
    for first in [Value::Bool(false), Value::Int(0), Value::Null] {
        let answers = [("custom_menu_order", first), ("menu_order", order.clone())];
        assert_eq!(menu(&answers).0, plain);
    }
    let answers = [
        ("custom_menu_order", Value::Bool(true)),
        ("menu_order", order),
    ];
    let (sorted, fired) = menu(&answers);
    let fired = ordering(&fired);
    let names: Vec<_> = fired.iter().map(|(hook, ..)| hook.as_str()).collect();
    assert_eq!(names, ["custom_menu_order", "menu_order"]);
    // `menu_order` gets the slugs in the order the menu has them.
    let Value::Array(given) = &fired[1].1 else {
        panic!("not a list");
    };
    assert_eq!(
        given.first().map(|(_, slug)| slug),
        Some(&Value::String(b"index.php".to_vec()))
    );
    assert_eq!(given.len(), 13);
    let before = tops(&plain);
    let after = tops(&sorted);
    assert_eq!(after.len(), before.len());
    let ids: Vec<_> = after.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(&ids[..2], ["menu-settings", "menu-media"], "{ids:?}");
    // The others keep their order after them.
    let rest: Vec<_> = before
        .iter()
        .map(|(id, _)| id.as_str())
        .filter(|id| !["menu-settings", "menu-media"].contains(id))
        .collect();
    assert_eq!(&ids[2..], &rest[..ids.len() - 2], "{ids:?}");
    assert!(after[0].1.ends_with("menu-top-first"), "{:?}", after[0]);
    // The first item alone, named, stays before those not named.
    let answers = [
        ("custom_menu_order", Value::Bool(true)),
        ("menu_order", list(&["index.php"])),
    ];
    let kept: Vec<_> = tops(&menu(&answers).0).into_iter().map(|t| t.0).collect();
    let as_was: Vec<_> = before.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(kept, as_was);
}
