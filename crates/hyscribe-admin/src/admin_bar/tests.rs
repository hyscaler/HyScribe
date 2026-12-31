// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;
use crate::menu::{clean_links, link};
use crate::tests::{Role, first_difference};

impl BarSite for Role {
    /// Every type of the `own` variants but `ext_none` has an archive.
    fn archive_link(&self, post_type: &str) -> Option<String> {
        (post_type != "ext_none").then(|| format!("{}/?post_type={post_type}", self.home()))
    }
    fn site_icon(&self, size: i64) -> Option<Vec<u8>> {
        crate::media::site_icon_url(self, size)
    }
    fn home_url(&self) -> String {
        format!("{}/", self.home())
    }
    fn admin_url(&self, path: &str) -> String {
        format!("{}/hs-admin/{}", self.site(), link(path))
    }
    fn blogname(&self) -> String {
        String::from_utf8_lossy(&crate::posts::PostsSite::option(self, "blogname").unwrap())
            .into_owned()
    }
    fn logout_url(&self) -> String {
        format!(
            "{}/hs-login?action=logout&amp;_wpnonce=%nonce:log-out%",
            self.site()
        )
    }
    fn names(&self) -> (String, String) {
        if self.variant() == "x22names" {
            return (r#"Ad <b>min</b> & "co""#.into(), "admin<i>&</i>".into());
        }
        ("admin".into(), "admin".into())
    }
    fn switch_back(&self) -> Option<SwitchBack> {
        (self.variant() == "u3switched").then(|| SwitchBack {
            name: "Bo & <i>Co</i> (bo)".into(),
            url: "https://back.test/?a&amp;b".into(),
        })
    }
    fn avatar(&self, size: i64) -> String {
        let user = hyscribe_model::User {
            display_name: b"admin".to_vec(),
            login: b"admin".to_vec(),
            email: b"admin@default-install.test".to_vec(),
            ..hyscribe_model::User::default()
        };
        let avatar = hyscribe_render::user_avatar(
            &|name| crate::posts::PostsSite::option(self, name),
            &user,
            size,
        );
        String::from_utf8(avatar).unwrap()
    }
}

/// PHP's admin bar under hs-admin's URLs.
fn hs_admin(bar: &str) -> String {
    let mut out = String::new();
    let mut rest = bar;
    while let Some(at) = rest.find("/wp-admin/") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        out.push_str("/hs-admin/");
        let tail = tail.get(10..).unwrap();
        let end = tail.find(['\'', '?', '"']).unwrap_or(tail.len());
        let (file, tail) = tail.split_at(end);
        out.push_str(file.strip_suffix(".php").unwrap_or(file));
        rest = tail;
    }
    out.push_str(rest);
    out.replace("/wp-login.php", "/hs-login")
}

/// Every case of `reference/admin-bar/golden.sh`.
#[test]
fn the_admin_bar_is_php_s() {
    let golden = include_str!("../../tests/golden/admin-bar.tsv");
    let mut failures = Vec::new();
    for line in golden.lines().filter(|line| !line.ends_with('\t')) {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(f[0].to_string().into_boxed_str());
        let ours = admin_bar(
            &Role(role),
            &agent(b"Mozilla/5.0 (X11; Linux x86_64)"),
            None,
        );
        let php = hs_admin(&String::from_utf8(unhex(f[2])).unwrap());
        // The recorded slice ends with the page template's own newline.
        let ours = ours + "\n";
        if ours != php {
            failures.push(format!("{role} {}{}", f[1], first_difference(&php, &ours)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// A site and user as a test needs them.
struct Fake {
    read: bool,
    every: bool,
    blogname: &'static str,
    names: (&'static str, &'static str),
    moderated: u64,
    avatar: bool,
    types: Vec<crate::own_types::OwnType>,
    nodes: Vec<ExtNode>,
}

impl MenuUser for Fake {
    fn own_taxonomies(&self) -> Vec<crate::own_taxonomies::TaxonomyScreen> {
        Vec::new()
    }
    fn own_types(&self) -> Vec<crate::own_types::OwnType> {
        self.types.clone()
    }
    fn can(&self, cap: &str) -> bool {
        match cap {
            "read" => self.read,
            cap => self.every || cap == "edit_posts",
        }
    }
    fn moderated_comments(&self) -> u64 {
        self.moderated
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

impl BarSite for Fake {
    fn archive_link(&self, _: &str) -> Option<String> {
        None
    }
    fn home_url(&self) -> String {
        "https://www.example.test/".into()
    }
    fn admin_url(&self, path: &str) -> String {
        format!("https://www.example.test/hs-admin/{}", link(path))
    }
    fn blogname(&self) -> String {
        self.blogname.into()
    }
    fn logout_url(&self) -> String {
        "https://www.example.test/hs-login?action=logout".into()
    }
    fn names(&self) -> (String, String) {
        (self.names.0.into(), self.names.1.into())
    }
    fn avatar(&self, size: i64) -> String {
        if self.avatar {
            format!("<img size='{size}'/>")
        } else {
            String::new()
        }
    }
    fn extension_nodes(&self, _: bool) -> Vec<ExtNode> {
        self.nodes.clone()
    }
}

fn fake() -> Fake {
    Fake {
        read: true,
        every: false,
        blogname: "Site",
        names: ("Ann", "ann"),
        moderated: 1,
        avatar: false,
        types: Vec::new(),
        nodes: Vec::new(),
    }
}

/// The user's login shows when it is not their name, one comment is one,
/// and without an avatar the account item has no avatar class.
#[test]
fn names_counts_and_avatars() {
    let bar = admin_bar(&fake(), &agent(b""), None);
    assert!(bar.contains("<span class='display-name howdy'>Howdy, <span class='user-display-name'>Ann</span></span><span class='username'>ann</span>"));
    assert!(bar.contains("1 Comment in moderation"));
    assert!(bar.contains("<li role='group' id='wp-admin-bar-my-account' class=\"menupop\">"));
    let bar = admin_bar(
        &Fake {
            avatar: true,
            ..fake()
        },
        &agent(b""),
        Some(BarView::view("View Post", "http://x/?p=1")),
    );
    assert!(bar.contains("class=\"menupop with-avatar\""));
    assert!(bar.contains("id='wp-admin-bar-view'><a class='ab-item' role=\"menuitem\" href='http://x/?p=1'>View Post</a>"));
    assert!(bar.contains("<img size='28'/>") && bar.contains("<img size='64'/>"));
}

/// 7.2's account: no greeting in the bar, the login for an empty name
/// (and `0`'s own name), the login hidden when it is the name.
#[test]
fn the_account_without_a_name() {
    let account = |names| admin_bar(&Fake { names, ..fake() }, &agent(b""), None);
    let bar = account(("", "ann"));
    assert!(bar.contains("<span class=\"display-name user-display-name\">ann</span>"));
    assert!(bar.contains(
        "<span class='user-display-name'>ann</span></span><span class='username' hidden>ann</span>"
    ));
    assert!(bar.contains("aria-label='ann'"));
    let bar = account(("0", "ann"));
    assert!(bar.contains("<span class=\"display-name user-display-name\">ann</span>"));
    let bar = account(("<b>Bo</b>", "bo"));
    assert!(bar.contains("aria-label='Bo'"));
}

/// The extensions' post types the user may write, under New: one named
/// `content` apart from its parent, and no label as markup.
#[test]
fn the_new_menu_lists_the_extensions_types() {
    let kind = |name: &str, args: &str| {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        crate::own_types::OwnType::registered(name, &args, Vec::new())
    };
    let site = Fake {
        types: vec![
            kind("content", r#"{"public":true}"#),
            kind(
                "ext_b",
                r#"{"show_ui":true,"labels":{"singular_name":"<i>B</i>"}}"#,
            ),
            kind("ext_off", r#"{"public":true,"show_in_admin_bar":false}"#),
            kind("ext_shop", r#"{"public":true,"capability_type":"shop"}"#),
        ],
        ..fake()
    };
    let bar = admin_bar(&site, &agent(b""), None);
    let place = |id: &str| bar.find(&format!("id='wp-admin-bar-{id}'"));
    assert!(place("add-new-content").unwrap() < place("new-ext_b").unwrap());
    assert!(bar.contains("post-new?post_type=ext_b'>&lt;i&gt;B&lt;/i&gt;</a>"));
    assert_eq!((place("new-ext_off"), place("new-ext_shop")), (None, None));
}

/// The icons 7.2 prints before a node's title.
#[test]
fn nodes_have_their_icons() {
    let bar = admin_bar(&fake(), &agent(b""), None);
    let icon = |id: &str, name: &str| {
        let at = bar.find(&format!("id='wp-admin-bar-{id}'")).unwrap();
        let rest = bar.get(at..).unwrap();
        let svg = crate::icons::wp_get_icon(name, 24, "", "");
        let wrapped = format!("<span class=\"ab-icon svg-icon\" aria-hidden=\"true\">{svg}</span>");
        assert!(rest.contains(&wrapped), "{id}");
    };
    icon("menu-toggle", "core-admin/menu");
    icon("site-name", "core-admin/home");
    icon("command-palette", "core-admin/search");
    icon("comments", "core-admin/comment");
    icon("new-content", "core-admin/plus");
    // The WordPress logo's place keeps HyScribe's own mark.
    assert!(bar.contains("id='wp-admin-bar-hyscribe' class=\"menupop\"><a class='ab-item' role=\"menuitem\" aria-expanded=\"false\" href='https://www.example.test/hs-admin/'><span class=\"ab-icon\" aria-hidden=\"true\"></span>"));
}

/// The HyScribe item's list, up to the site's name that follows it.
fn mark_menu(bar: &str) -> &str {
    let start = bar.find("id='wp-admin-bar-hyscribe'").unwrap();
    let end = bar.find("id='wp-admin-bar-site-name'").unwrap();
    bar.get(start..end).unwrap()
}

fn mark_item(id: &str, title: &str, href: &str) -> String {
    format!(
        "<li role='group' id='wp-admin-bar-{id}'><a class='ab-item' role=\"menuitem\" href='{href}'>{title}</a></li>"
    )
}

/// The mark has a menu as the WordPress logo has: About and Get Involved in
/// its list, the links of `hyscribe-external` in a secondary one after it,
/// on admin screens and on the front end.
#[test]
fn the_mark_has_a_menu() {
    let about = mark_item(
        "about",
        "About HyScribe",
        &format!("https://www.example.test/hs-admin/{}", link("about.php")),
    );
    let contribute = mark_item(
        "contribute",
        "Get Involved",
        &format!(
            "https://www.example.test/hs-admin/{}",
            link("contribute.php")
        ),
    );
    let external = [
        mark_item("hyscribe-site", "HyScribe.org", "https://hyscribe.org/"),
        mark_item(
            "documentation",
            "Documentation",
            "https://docs.hyscribe.com",
        ),
        mark_item(
            "feedback",
            "Report an Issue",
            "https://github.com/hyscaler/HyScribe/issues",
        ),
    ]
    .concat();
    let expected = format!(
        "<div class=\"ab-sub-wrapper\"><ul role='menu' aria-label='About HyScribe' id='wp-admin-bar-hyscribe-default' class=\"ab-submenu\">{about}{contribute}</ul><ul role='menu' aria-label='About HyScribe' id='wp-admin-bar-hyscribe-external' class=\"ab-sub-secondary ab-submenu\">{external}</ul></div></li>"
    );
    let page = FrontPage {
        theme: PageTheme::Block("theme//index"),
        edit: None,
        url: b"https://www.example.test/",
    };
    let bars = [
        admin_bar(&fake(), &agent(b""), None),
        front_bar(&fake(), &agent(b""), &page),
    ];
    for bar in &bars {
        let menu = mark_menu(bar);
        assert!(menu.contains("<span class=\"screen-reader-text\">HyScribe Dashboard</span></a>"));
        assert!(menu.contains(&expected), "{menu}");
    }
}

/// Without `read` the mark keeps its link and its external links, and has
/// no About or Get Involved.
#[test]
fn the_marks_screens_need_read() {
    let site = Fake {
        read: false,
        ..fake()
    };
    let page = FrontPage {
        theme: PageTheme::Block("theme//index"),
        edit: None,
        url: b"https://www.example.test/",
    };
    let bars = [
        admin_bar(&site, &agent(b""), None),
        front_bar(&site, &agent(b""), &page),
    ];
    for bar in &bars {
        let menu = mark_menu(bar);
        assert!(menu.contains("href='https://www.example.test/hs-admin/'>"));
        assert!(!menu.contains("wp-admin-bar-about") && !menu.contains("wp-admin-bar-contribute"));
        assert!(!menu.contains("wp-admin-bar-hyscribe-default"));
        assert!(menu.contains("id='wp-admin-bar-hyscribe-external'"));
        assert!(menu.contains("id='wp-admin-bar-feedback'"));
    }
}

/// An extension's items under `hyscribe` or `hyscribe-external` are in those
/// lists, before core's of the same list when they run before it.
#[test]
fn extensions_add_to_the_marks_menu() {
    let node = |id: &str, parent: &str, priority: i32| ExtNode {
        id: id.into(),
        parent: parent.into(),
        title: format!("T {id}"),
        href: format!("/{id}/"),
        priority,
        class: String::new(),
    };
    let site = Fake {
        nodes: vec![
            node("early", "hyscribe", 0),
            node("late", "hyscribe", 100),
            node("elsewhere", "hyscribe-external", 100),
        ],
        ..fake()
    };
    let page = FrontPage {
        theme: PageTheme::Block("theme//index"),
        edit: None,
        url: b"https://www.example.test/",
    };
    let bars = [
        admin_bar(&site, &agent(b""), None),
        front_bar(&site, &agent(b""), &page),
    ];
    for bar in &bars {
        let menu = mark_menu(bar);
        let at = |id: &str| menu.find(&format!("id='wp-admin-bar-{id}'")).unwrap();
        assert!(at("early") < at("about") && at("about") < at("late"));
        assert!(
            at("late") < at("hyscribe-external") && at("hyscribe-external") < at("hyscribe-site")
        );
        assert!(at("hyscribe-site") < at("feedback") && at("feedback") < at("elsewhere"));
    }
}

fn agent(user_agent: &[u8]) -> Browser<'_> {
    Browser {
        user_agent,
        mobile_hint: None,
        isolated: false,
    }
}

/// A phone's bar has the `mobile` class, by its user agent or its hint.
#[test]
fn phones() {
    let phone = agent(b"Mozilla/5.0 (iPhone) Mobile/15E148");
    assert!(
        admin_bar(&fake(), &phone, None)
            .starts_with("<div id=\"wpadminbar\" class=\"nojq nojs mobile\">")
    );
    for name in [
        "Android",
        "Silk/",
        "Kindle",
        "BlackBerry",
        "Opera Mini",
        "Opera Mobi",
    ] {
        assert!(agent(name.as_bytes()).is_mobile(), "{name}");
    }
    let hinted = |hint| Browser {
        mobile_hint: Some(hint),
        ..phone
    };
    assert!(hinted(b"?1").is_mobile());
    assert!(!hinted(b"?0").is_mobile());
    assert!(!agent(b"Mozilla/5.0 (X11)").is_mobile());
}

/// Apple systems get their own shortcut label.
#[test]
fn the_shortcut_follows_the_system() {
    let bar = admin_bar(
        &fake(),
        &agent(b"Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)"),
        None,
    );
    assert!(bar.contains("<kbd>⌘K</kbd>"));
}

/// `wp_html_excerpt()` of the site name, and the home URL without one.
#[test]
fn site_names_are_cut_as_php_cuts_them() {
    let name = |blogname| {
        let bar = admin_bar(&Fake { blogname, ..fake() }, &agent(b""), None);
        let at = bar.find("id='wp-admin-bar-site-name'").unwrap();
        let title = bar.get(at..).unwrap().split("'>").nth(1).unwrap();
        // The home icon comes first.
        let title = title.split("</a>").next().unwrap();
        title.rsplit_once("</span>").unwrap().1.to_string()
    };
    assert_eq!(name(""), "example.test");
    assert_eq!(name("0"), "example.test");
    assert_eq!(name("<b>Bold</b> site"), "Bold site");
    assert_eq!(
        name("A site with a name longer than forty chars"),
        "A site with a name longer than forty cha&hellip;"
    );
    let cut = format!("{}&amp; tail", "a".repeat(36));
    assert_eq!(
        name(Box::leak(cut.into_boxed_str())),
        format!("{}&hellip;", "a".repeat(36))
    );
    let kept = format!("{} &am; tail", "a".repeat(35));
    assert_eq!(
        name(Box::leak(kept.into_boxed_str())),
        format!("{} &am;&hellip;", "a".repeat(35))
    );

    assert_eq!(html_excerpt("ab &c d", 7, "…"), "ab &c d");
    assert_eq!(html_excerpt("ab &cdefghij", 9, "…"), "ab…");
    assert_eq!(html_excerpt("ab &cdefghij", 11, "…"), "ab &cdefghi…");
    assert_eq!(html_excerpt("ab &cdefghZZ", 10, "…"), "ab…");
    // The first `&` that reaches the end, six bytes, PCRE's spaces and PHP's trim.
    assert_eq!(html_excerpt("x&a&bcdefgh", 5, "…"), "x…");
    assert_eq!(html_excerpt("x&ééééz", 6, "…"), "x&éééé…");
    assert_eq!(html_excerpt("x&a\u{b}bcdefgh", 5, "…"), "x&a\u{b}b…");
    assert_eq!(html_excerpt("x\u{a0} zzzz", 3, "…"), "x\u{a0}…");
}

/// A node under a parent that is not there is left out, as `_bind()`
/// leaves it.
#[test]
fn orphans_are_left_out() {
    let mut bar = Bar::default();
    bar.add(
        "lost",
        "nowhere",
        String::new(),
        String::new(),
        Meta::default(),
    );
    let root = bar.bind();
    assert!(
        bar.nodes
            .get(root)
            .is_some_and(|root| root.children.is_empty())
    );
}

/// On the front end, the site's name leads to the Dashboard and the search
/// form ends the bar; a user who may not `read` has neither the Dashboard
/// nor a profile, the account item then reached by its `tabindex`.
#[test]
fn front_bars() {
    let page = FrontPage {
        theme: PageTheme::Block("theme//index"),
        edit: None,
        url: b"https://www.example.test/",
    };
    let bar = front_bar(&fake(), &agent(b""), &page);
    assert!(bar.contains("id='wp-admin-bar-dashboard'"));
    assert!(!bar.contains("site-editor") && !bar.contains("wp-admin-bar-themes"));
    assert!(bar.contains("<span class='display-name edit-profile'>"));
    assert!(bar.starts_with("\t\t<div id=\"wpadminbar\""));
    assert!(bar.ends_with("</form></div></li></ul>\t\t\t</div>\n\t\t\t\t\t\t\t<div id=\"wp-toolbar-skip-target\"></div>\n\t\t\t\t\t</div>\n\n\t\t"));
    assert!(bar.contains("\">\n\t\t\t\t\t\t\t<a class=\"screen-reader-shortcut\" href=\"#wp-toolbar-skip-target\">Skip toolbar</a>\n\t\t\t\t\t\t<div class=\"quicklinks\""));
    // A block theme offers no Customizer and no skip link.
    assert!(!bar.contains("customize") && !bar.contains("Skip to toolbar"));
    let reader = Fake {
        read: false,
        ..fake()
    };
    let bar = front_bar(&reader, &agent(b""), &page);
    assert!(!bar.contains("wp-admin-bar-dashboard"));
    assert!(!bar.contains("edit-profile"));
    assert!(bar.contains("<li role='group' id='wp-admin-bar-site-name'><a class='ab-item' role=\"menuitem\" href='https://www.example.test/'>"));
    assert!(bar.contains("<li role='group' id='wp-admin-bar-my-account' class=\"menupop\"><div class=\"ab-item ab-empty-item\" tabindex=\"0\" role=\"menuitem\" aria-expanded=\"false\"><span class=\"ab-icon svg-icon\" aria-hidden=\"true\"><svg"));
    assert!(bar.contains("<span class=\"display-name user-display-name\">Ann</span></div>"));
    // Who may do everything also has Themes, Plugins, Edit Site for the
    // page's template, and the edit item given.
    let admin = Fake {
        every: true,
        ..fake()
    };
    let page = FrontPage {
        theme: PageTheme::Block("theme//single"),
        edit: Some((
            "Edit Post",
            "https://www.example.test/hs-admin/post?post=1&action=edit".into(),
        )),
        url: b"https://www.example.test/?p=1",
    };
    let bar = front_bar(&admin, &agent(b""), &page);
    for item in ["themes", "plugins"] {
        assert!(bar.contains(&format!("id='wp-admin-bar-{item}'")), "{item}");
    }
    // Nor Menus, which this theme has none of.
    assert!(!bar.contains("id='wp-admin-bar-menus'"));
    assert!(bar.contains(
        "site-editor?postType=wp_template&#038;postId=theme//single&#038;canvas=edit'><span class=\"ab-icon svg-icon\""
    ));
    assert!(bar.contains("id='wp-admin-bar-edit'><a class='ab-item' role=\"menuitem\" href='https://www.example.test/hs-admin/post?post=1&#038;action=edit'><span class=\"ab-icon svg-icon\""));
    assert!(bar.contains("Edit Post</a>"));
}

/// A classic theme's toolbar: the Customizer's support script, a skip link
/// when the template did not open its body with `wp_body_open()`, and none
/// of the widgets', background's or header's items, whose screens answer
/// 501; the Customizer's item, and Menus for a theme that has them; neither
/// script nor item for a user who may not customize.
#[test]
fn classic_front_bars() {
    let admin = Fake {
        every: true,
        ..fake()
    };
    let bar = |site: &Fake, theme: ClassicBar| {
        let page = FrontPage {
            theme: PageTheme::Classic(&theme),
            edit: None,
            url: b"https://www.example.test/",
        };
        front_bar(site, &agent(b""), &page)
    };
    let bare = bar(&admin, ClassicBar::default());
    assert!(bare.starts_with("<script>\n\t\t(function() {\n"));
    assert!(bare.contains(
        "//# sourceURL=wp_customize_support_script\n</script>\n\t\t<div id=\"wpadminbar\""
    ));
    assert!(bare.contains("id='wp-admin-bar-themes'"));
    let customize = "<li role='group' id='wp-admin-bar-customize' class=\"hide-if-no-customize\"><a class='ab-item' role=\"menuitem\" href='https://www.example.test/hs-admin/customize?url=https%3A%2F%2Fwww.example.test%2F'>";
    assert!(clean_links(&bare).contains(customize), "{bare}");
    for item in ["widgets", "menus", "background", "header", "site-editor"] {
        assert!(
            !bare.contains(&format!("id='wp-admin-bar-{item}'")),
            "{item}"
        );
    }
    // The body was not opened: the skip link leads the bar.
    assert!(bare.contains("\">\n\t\t\t\t\t\t\t<a class=\"screen-reader-shortcut\" href=\"#wp-toolbar\" tabindex=\"1\">Skip to toolbar</a>\n\t\t\t\t\t\t<div class=\"quicklinks\""));
    let opened = bar(
        &admin,
        ClassicBar {
            body_opened: true,
            menus: true,
        },
    );
    assert!(!opened.contains("Skip to toolbar"));
    assert!(opened.contains("id='wp-admin-bar-menus'"));
    let editor = bar(&fake(), ClassicBar::default());
    assert!(editor.starts_with("\t\t<div id=\"wpadminbar\""));
    assert!(!editor.contains("wp-admin-bar-themes"));
    assert!(!editor.contains("wp-admin-bar-customize"));
}

/// A well formed name nothing registered has no icon, and no span for it.
#[test]
fn an_unregistered_icon_has_no_span() {
    assert_eq!(admin_bar_icon("core-admin/nothing"), "");
    assert_eq!(admin_bar_icon("Not valid"), "");
}

/// `meta['class']`: after `menupop` where the item has items, escaped.
#[test]
fn an_extension_item_has_its_class() {
    let node = |id: &str, parent: &str, class: &str| ExtNode {
        id: id.into(),
        parent: parent.into(),
        title: "T".into(),
        href: String::new(),
        priority: 60,
        class: class.into(),
    };
    let site = Fake {
        nodes: vec![
            node("shop", "", " open \"now\" "),
            node("child", "shop", "leaf"),
            node("plain", "", ""),
        ],
        ..fake()
    };
    let bar = admin_bar(&site, &agent(b""), None);
    for item in [
        "id='wp-admin-bar-shop' class=\"menupop  open &quot;now&quot;\">",
        "id='wp-admin-bar-child' class=\"leaf\">",
        "id='wp-admin-bar-plain'>",
    ] {
        assert!(bar.contains(item), "{item}\n{bar}");
    }
}

/// An extension's items go where their `admin_bar_menu` callbacks run among
/// core's, by priority, those of one priority before core's (as plugins add
/// their callbacks before `_wp_admin_bar_init()`), a child under its parent,
/// and one whose parent is missing is not shown.
#[test]
fn extension_items_are_added_by_priority() {
    let node = |id: &str, parent: &str, priority: i32| ExtNode {
        id: id.into(),
        parent: parent.into(),
        title: format!("T {id}"),
        href: format!("/{id}/"),
        priority,
        class: String::new(),
    };
    let site = Fake {
        nodes: vec![
            node("first", "", 0),
            node("account-top", "user-actions", 0),
            node("late", "site-name", 31),
            node("child", "late", 31),
            node("orphan", "nowhere", 31),
            node("middle", "", 60),
            node("end", "", i32::MAX),
        ],
        ..fake()
    };
    let order = |bar: &str, ids: &[&str]| -> Vec<usize> {
        ids.iter()
            .map(|id| bar.find(&format!("id='wp-admin-bar-{id}'")).unwrap())
            .collect()
    };
    let bar = admin_bar(&site, &agent(b""), None);
    let places = order(
        &bar,
        &[
            "my-account",
            "first",
            "menu-toggle",
            "hyscribe",
            "site-name",
            "late",
            "child",
            "middle",
            "comments",
            "new-content",
        ],
    );
    // The account item is in the secondary group, after the rest.
    let mut sorted = places.clone();
    sorted.sort_unstable();
    // Priority 0 runs before core's priority 0 (`menu-toggle` and `user-info`).
    assert_eq!(sorted[0], places[1]);
    assert!(places[1] < places[2] && places[2] < places[3] && places[3] < places[4]);
    assert!(places[4] < places[5] && places[5] < places[6] && places[6] < places[7]);
    // Priority 60 precedes Comments (60), as a callback added before `_wp_admin_bar_init()`.
    assert!(places[7] < places[8] && places[8] < places[9]);
    let account = order(&bar, &["account-top", "user-info"]);
    assert!(account[0] < account[1]);
    assert!(bar.contains("<a class='ab-item' role=\"menuitem\" href='/first/'>T first</a>"));
    assert!(!bar.contains("orphan"));
    // One of the last priority (`i32::MAX`) is the last of the top level items.
    let last = order(&bar, &["new-content", "end"]);
    assert!(last[0] < last[1]);
    let page = FrontPage {
        theme: PageTheme::Block("theme//index"),
        edit: None,
        url: b"https://www.example.test/",
    };
    let bar = front_bar(&site, &agent(b""), &page);
    let places = order(
        &bar,
        &[
            "first",
            "hyscribe",
            "site-name",
            "late",
            "child",
            "middle",
            "comments",
            "end",
            "search",
        ],
    );
    assert!(places[0] < places[1] && places[1] < places[2] && places[2] < places[3]);
    assert!(places[3] < places[4] && places[4] < places[5] && places[5] < places[6]);
    assert!(places[6] < places[7] && places[7] < places[8]);
    let account = order(&bar, &["account-top", "user-info"]);
    assert!(account[0] < account[1]);
}

/// The way back is the item before Log Out, and there for a switched person
/// alone.
#[test]
fn a_switched_person_has_a_way_back_in_the_account_menu() {
    let bar = |role| admin_bar(&Role(role), &agent(b""), None);
    let item = "<li role='group' id='wp-admin-bar-switch-back'><a class='ab-item' role=\"menuitem\" href='https://back.test/?a&#038;b'>Switch back to Bo &amp; &lt;i&gt;Co&lt;/i&gt; (bo)</a></li>";
    let switched = bar("u3switched:administrator");
    let (before, after) = switched.split_once(item).expect(&switched);
    assert!(before.contains("wp-admin-bar-user-info"));
    assert!(after.contains("wp-admin-bar-logout"));
    assert_eq!(format!("{before}{after}"), bar("u3:administrator"));
}
