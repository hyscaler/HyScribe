// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;
use crate::menu::link;
use crate::tests::{Role, first_difference};

impl BarSite for Role {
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
}

impl MenuUser for Fake {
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
}

impl BarSite for Fake {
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
}

fn fake() -> Fake {
    Fake {
        read: true,
        every: false,
        blogname: "Site",
        names: ("Ann", "ann"),
        moderated: 1,
        avatar: false,
    }
}

/// The user's login shows when it is not their name, one comment is one,
/// and without an avatar the account item has no avatar class.
#[test]
fn names_counts_and_avatars() {
    let bar = admin_bar(&fake(), &agent(b""), None);
    assert!(bar.contains("<span class='display-name'>Ann</span><span class='username'>ann</span>"));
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

fn agent(user_agent: &[u8]) -> Browser<'_> {
    Browser {
        user_agent,
        mobile_hint: None,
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
        title.split("</a>").next().unwrap().to_string()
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
    };
    let bar = front_bar(&fake(), &agent(b""), &page);
    assert!(bar.contains("id='wp-admin-bar-dashboard'"));
    assert!(!bar.contains("site-editor") && !bar.contains("wp-admin-bar-themes"));
    assert!(bar.contains("<span class='display-name edit-profile'>"));
    assert!(bar.starts_with("\t\t<div id=\"wpadminbar\""));
    assert!(bar.ends_with("</form></div></li></ul>\t\t\t</div>\n\t\t</div>\n\n\t\t"));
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
    assert!(bar.contains("<li role='group' id='wp-admin-bar-my-account' class=\"menupop\"><div class=\"ab-item ab-empty-item\" tabindex=\"0\" role=\"menuitem\" aria-expanded=\"false\">Howdy,"));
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
    };
    let bar = front_bar(&admin, &agent(b""), &page);
    for item in ["themes", "plugins"] {
        assert!(bar.contains(&format!("id='wp-admin-bar-{item}'")), "{item}");
    }
    assert!(bar.contains(
        "site-editor?postType=wp_template&#038;postId=theme//single&#038;canvas=edit'>Edit Site</a>"
    ));
    assert!(bar.contains("id='wp-admin-bar-edit'><a class='ab-item' role=\"menuitem\" href='https://www.example.test/hs-admin/post?post=1&#038;action=edit'>Edit Post</a>"));
}

/// A classic theme's toolbar: the Customizer on the page's address, the
/// appearance items the theme supports, a skip link when the template did
/// not open its body with `wp_body_open()`, and none of it for a user who
/// may not edit the theme's options.
#[test]
fn classic_front_bars() {
    let admin = Fake {
        every: true,
        ..fake()
    };
    let bar = |site: &Fake, theme: ClassicBar| {
        let address = "http://x.test/a b?c=1&d=2";
        let page = FrontPage {
            theme: PageTheme::Classic(&theme, address),
            edit: None,
        };
        front_bar(site, &agent(b""), &page)
    };
    let nothing = ClassicBar::default();
    let bare = bar(&admin, nothing);
    assert!(bare.starts_with("<script>\n\t\t(function() {\n"));
    assert!(bare.contains(
        "//# sourceURL=wp_customize_support_script\n</script>\n\t\t<div id=\"wpadminbar\""
    ));
    assert!(bare.contains(
        "id='wp-admin-bar-customize' class=\"hide-if-no-customize\"><a class='ab-item' role=\"menuitem\" href='https://www.example.test/hs-admin/customize?url=http%3A%2F%2Fx.test%2Fa+b%3Fc%3D1%26d%3D2'>Customize</a>"
    ));
    assert!(bare.contains("id='wp-admin-bar-themes'"));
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
            ..nothing
        },
    );
    assert!(!opened.contains("Skip to toolbar"));
    // Widgets bring Menus along, and each feature its own item.
    let widgets = bar(
        &admin,
        ClassicBar {
            widgets: true,
            ..nothing
        },
    );
    assert!(
        widgets.contains("id='wp-admin-bar-widgets'")
            && widgets.contains("id='wp-admin-bar-menus'")
    );
    assert!(!widgets.contains("id='wp-admin-bar-background'"));
    let menus = bar(
        &admin,
        ClassicBar {
            menus: true,
            ..nothing
        },
    );
    assert!(
        menus.contains("id='wp-admin-bar-menus'") && !menus.contains("id='wp-admin-bar-widgets'")
    );
    let styled = bar(
        &admin,
        ClassicBar {
            background: true,
            header: true,
            ..nothing
        },
    );
    for (item, page) in [
        ("background", "custom-background"),
        ("header", "custom-header"),
    ] {
        let html = format!(
            "id='wp-admin-bar-{item}' class=\"hide-if-customize\"><a class='ab-item' role=\"menuitem\" href='https://www.example.test/hs-admin/themes?page={page}'>"
        );
        assert!(styled.contains(&html), "{item}");
    }
    assert!(!styled.contains("id='wp-admin-bar-menus'"));
    // A user who may edit posts only has no Customizer, script or appearance.
    let editor = bar(
        &fake(),
        ClassicBar {
            widgets: true,
            ..nothing
        },
    );
    assert!(editor.starts_with("\t\t<div id=\"wpadminbar\""));
    for gone in ["customize", "wp-admin-bar-widgets", "wp-admin-bar-themes"] {
        assert!(!editor.contains(gone), "{gone}");
    }
}
