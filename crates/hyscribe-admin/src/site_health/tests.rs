// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// Which rows or lines of a section to compare, by label or name.
type Keep<'a> = &'a dyn Fn(&str) -> bool;

const ACCORDION: &str = "<div id=\"health-check-debug\" class=\"health-check-accordion\">\n\n";
const ACCORDION_END: &str = "\t\t\t</div>\n</div>\n\n<div class=\"clear\">";

/// The golden of `reference/site-health/golden.sh` for `role`.
fn golden(role: &str) -> String {
    let golden = include_str!("../../tests/golden/site-health.tsv");
    let row = golden
        .lines()
        .find(|line| line.starts_with(&format!("site-health.php?tab=debug\t{role}\t")))
        .unwrap();
    String::from_utf8(unhex(row.rsplit('\t').next().unwrap())).unwrap()
}

/// The golden of the Status tab for `role`.
fn status_golden(role: &str) -> String {
    let golden = include_str!("../../tests/golden/site-health.tsv");
    let row = golden
        .lines()
        .find(|line| line.starts_with(&format!("site-health.php\t{role}\t")))
        .unwrap();
    String::from_utf8(unhex(row.rsplit('\t').next().unwrap())).unwrap()
}

/// The Info tab of `role`'s site.
fn ours(role: &'static str) -> Option<String> {
    let canonical = format!("{SITE}/hs-admin/site-health?tab=debug");
    let path = "/hs-admin/site-health?tab=debug";
    info(&Role(role), &request(&canonical, path, &BROWSER))
}

/// `page` split into its frame, its copied text (unescaped) and its
/// accordion's sections by ID, in order.
fn parts(page: &str) -> (String, String, Vec<(String, String)>) {
    let (head, rest) = page.split_once("data-clipboard-text=\"").unwrap();
    let (clipboard, rest) = rest.split_once("\">").unwrap();
    let (middle, rest) = rest.split_once(ACCORDION).unwrap();
    let (sections, tail) = rest.split_once(ACCORDION_END).unwrap();
    let frame = format!("{head}data-clipboard-text=\"\">{middle}{ACCORDION}{ACCORDION_END}{tail}");
    let marker = "\t\t\t\t\t<h3 class=\"health-check-accordion-heading\">";
    let sections = sections
        .split(marker)
        .skip(1)
        .map(|section| {
            let id = section
                .split_once("id=\"health-check-section-")
                .and_then(|(_, rest)| rest.split_once('"'))
                .unwrap()
                .0;
            (id.to_string(), format!("{marker}{section}"))
        })
        .collect();
    let clipboard = clipboard
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&");
    (frame, clipboard, sections)
}

/// A section's markup with only the rows whose labels `keep` accepts.
fn rows(section: &str, keep: impl Fn(&str) -> bool) -> String {
    let (head, rest) = section.split_once("<tr>").unwrap();
    let (rows, tail) = rest.rsplit_once("</tr>").unwrap();
    let kept: String = format!("<tr>{rows}</tr>")
        .split_inclusive("</tr>")
        .filter(|row| {
            keep(
                row.split_once("\">")
                    .unwrap()
                    .1
                    .split_once("</th>")
                    .unwrap()
                    .0,
            )
        })
        .collect();
    format!("{head}{kept}{tail}")
}

/// The copied text's section `id`, with only the lines `keep` accepts.
fn copied(clipboard: &str, id: &str, keep: impl Fn(&str) -> bool) -> String {
    let start = format!("### {id} ###\n\n");
    let section = clipboard.split_once(&start).unwrap().1;
    let section = section.split_once("\n\n").unwrap().0;
    section
        .lines()
        .filter(|line| keep(line.split_once(':').unwrap().0))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The page around the sections, and every section and field HyScribe
/// keeps, byte for byte; the theme's folder (built into the binary) and
/// PHP's settings are left out.
#[test]
fn the_info_tab_is_php_s() {
    info_tab_is_php_s("administrator");
}

/// The same with another embedded theme active: its name, version, author
/// and theme features are its own.
#[test]
fn the_info_tab_of_another_theme_is_php_s() {
    info_tab_is_php_s("tt4:administrator");
    info_tab_is_php_s("tt3:administrator");
    info_tab_is_php_s("ip7:administrator");
}

/// The same with a theme package active, whose fields are its headers', and
/// with a child, embedded or a package, whose parent has its own section.
#[test]
fn the_info_tab_of_a_theme_package_is_php_s() {
    info_tab_is_php_s("e5pkplain:administrator");
    info_tab_is_php_s("e5pkjson:administrator");
    info_tab_is_php_s("e5pkchild:administrator");
    info_tab_is_php_s("kid5:administrator");
}

fn info_tab_is_php_s(role: &'static str) {
    let packaged = role.starts_with("e5pk");
    let child = ["e5pkchild:administrator", "kid5:administrator"].contains(&role);
    let php = hs_admin_page(&golden(role.strip_prefix("e5").unwrap_or(role)));
    let page = ours(role).unwrap();
    let (php_frame, php_copied, php_sections) = parts(&php);
    let (frame, clipboard, sections) = parts(&page);
    assert!(
        frame == php_frame,
        "{}",
        first_difference(&php_frame, &frame)
    );
    let ids: Vec<&str> = sections.iter().map(|(id, _)| id.as_str()).collect();
    let own = |id: &&str| child || *id != "wp-parent-theme";
    let expected = [
        "wp-core",
        "wp-active-theme",
        "wp-parent-theme",
        "wp-themes-inactive",
        "wp-media",
        "hyscribe",
        "wp-database",
    ];
    let expected: Vec<&str> = expected.into_iter().filter(own).collect();
    assert_eq!(ids, expected);
    let php_ids: Vec<&str> = php_sections.iter().map(|(id, _)| id.as_str()).collect();
    let expected = [
        "wp-core",
        "wp-paths-sizes",
        "wp-active-theme",
        "wp-parent-theme",
        "wp-media",
        "wp-server",
        "wp-database",
        "wp-constants",
        "wp-filesystem",
    ];
    let expected: Vec<&str> = expected.into_iter().filter(own).collect();
    assert_eq!(php_ids, expected);
    let section = |sections: &[(String, String)], id: &str| {
        sections.iter().find(|(s, _)| s == id).unwrap().1.clone()
    };
    let media = |label: &str| label == "Max effective file size";
    let theme = |label: &str| packaged || label != "Theme directory location";
    let database = |label: &str| {
        ![
            "Database Extension",
            "Client version",
            "Database host",
            "Max allowed packet size",
            "Max connections number",
        ]
        .contains(&label)
    };
    let kept: [(&str, Keep); 5] = [
        ("wp-core", &|_| true),
        ("wp-active-theme", &theme),
        ("wp-parent-theme", &theme),
        ("wp-media", &media),
        ("wp-database", &database),
    ];
    for (id, keep) in kept.into_iter().filter(|(id, _)| own(id)) {
        let php = rows(&section(&php_sections, id), keep);
        let ours = rows(&section(&sections, id), keep);
        assert!(ours == php, "{id}{}", first_difference(&php, &ours));
    }
    let path = |name: &str| packaged || name != "theme_path";
    let lines: [(&str, Keep); 5] = [
        ("wp-core", &|_| true),
        ("wp-active-theme", &path),
        ("wp-parent-theme", &path),
        ("wp-media", &|name| name == "max_effective_size"),
        ("wp-database", &|name| name == "server_version"),
    ];
    for (id, keep) in lines.into_iter().filter(|(id, _)| own(id)) {
        assert_eq!(
            copied(&clipboard, id, keep),
            copied(&php_copied, id, keep),
            "{id}"
        );
    }
    assert!(clipboard.starts_with("`\n### wp-core ###\n\nversion: 7.2\n"));
    assert!(clipboard.ends_with("server_version: 11.8.10-MariaDB-ubu2404\n\n`"));
    // The database driver is HyScribe's own.
    assert!(
        section(&sections, "wp-database")
            .contains("<tr><th scope=\"row\">Database Extension</th><td>sqlx-mysql</td></tr>")
    );
    assert!(!clipboard.contains("private") && !clipboard.contains("wordpress\n"));
}

#[test]
fn inactive_themes_follow_the_stylesheet_paths() {
    let (_, clipboard, sections) = parts(&ours("x36:administrator").unwrap());
    let themes = &sections
        .iter()
        .find(|(id, _)| id == "wp-themes-inactive")
        .unwrap()
        .1;
    assert!(themes.contains("Inactive Themes\t\t\t\t\t\t(7)\t\t\t\t\t</span>"));
    assert!(themes.contains(concat!(
        "<tr><th scope=\"row\">HyScribe Classic Fixture Child (hyscribe-classic-fixture-child)</th><td>Version 1.0 by HyScaler</td></tr>",
        "<tr><th scope=\"row\">HyScribe &lt;em&gt;Classic&lt;/em&gt; Fixture (hyscribe-classic-fixture)</th><td>Version 1.0 by HyScaler QA</td></tr>",
        "<tr><th scope=\"row\">HyScribe Fixture Child (hyscribe-fixture-child)</th><td>Version 1.0 by HyScaler</td></tr>"
    )));
    assert_eq!(
        copied(&clipboard, "wp-themes-inactive (7)", |_| true),
        concat!(
            "HyScribe Classic Fixture Child: version: 1.0, author: HyScaler\n",
            "HyScribe Classic Fixture: version: 1.0, author: HyScaler QA\n",
            "HyScribe Fixture Child: version: 1.0, author: HyScaler\n",
            "Ipsum: version: 1.0, author: the WordPress team\n",
            "Twenty Twenty-Four: version: 1.7, author: the WordPress team\n",
            "Twenty Twenty-Three: version: 1.8, author: the WordPress team\n",
            "Twenty Twenty-Two: version: 2.2, author: the WordPress team"
        )
    );
}

/// The lists of `reference/site-health/golden.sh`'s `lists` variants: the
/// embedded themes and four packages, and a plugin active or not. WordPress's
/// image does not come with Twenty Twenty-Two.
#[test]
fn the_lists_of_themes_and_plugins_are_php_s() {
    let packages = ["hs-widgets", "hs-plain", "hs-json", "hs-json-child"];
    let installed = packages.map(|slug| InstalledTheme {
        slug: slug.into(),
        style: crate::tests::packages::theme(slug).style_css().into(),
        screenshot: None,
        package: Plugin::default(),
    });
    let theme = hyscribe_render::theme::load("twentytwentyfive", None);
    for (role, active) in [
        (
            "lists:administrator",
            vec!["hyscribe-test/hyscribe-test.php".to_string()],
        ),
        ("listsoff:administrator", Vec::new()),
    ] {
        let php_page = golden(role);
        let (_, _, php_sections) = parts(&php_page);
        let plugins = vec![crate::plugins::tests::installed()];
        let (enabled, disabled) = plugin_sections(plugins, &active);
        let mut themes = listed_themes(&installed);
        themes.retain(|theme| theme.slug != "twentytwentytwo");
        let lists = [inactive_themes(&theme, themes), enabled, disabled];
        for list in &lists {
            let list = std::slice::from_ref(list);
            let php = php_sections.iter().find(|(id, _)| id == list[0].id);
            let php = php.map(|(_, section)| section.as_str()).unwrap_or_default();
            assert_eq!(accordion(list), php, "{role}");
            let copied = format(list);
            let copied = copied.trim_start_matches("`\n").trim_end_matches('`');
            let copied = esc_attr(copied.as_bytes());
            assert!(php_page.contains(&copied), "{role}: {copied}");
        }
    }
}

#[test]
fn neither_a_child_nor_its_parent_is_inactive() {
    let (_, clipboard, _) = parts(&ours("kid5:administrator").unwrap());
    let other = copied(&clipboard, "wp-themes-inactive (4)", |_| true);
    assert!(!other.contains("Child") && !other.contains("Twenty Twenty-Five"));
    let (_, clipboard, _) = parts(&ours("e5pkchild:administrator").unwrap());
    let all = copied(&clipboard, "wp-themes-inactive (6)", |_| true);
    assert!(all.starts_with("HyScribe Fixture Child: version: 1.0, author: HyScaler\n"));
    assert!(all.contains("Twenty Twenty-Five: version: 1.6, author: the WordPress team\n"));
    assert!(all.ends_with(other.split_once('\n').unwrap().1));
}

#[test]
fn a_theme_list_can_have_one_or_no_other_theme() {
    let child = hyscribe_render::theme::load("hyscribe-fixture-child", None);
    let mut themes = listed_themes(&[]);
    themes.retain(|t| t.slug == child.slug() || t.slug == child.template_slug());
    let empty = [inactive_themes(&child, themes)];
    assert_eq!(format(&empty), "`\n`");
    assert!(accordion(&empty).is_empty());

    let installed = [InstalledTheme {
        slug: "blank".into(),
        style: b"Theme Name: Blank\nAuthor URI: https://example.org/".to_vec(),
        screenshot: None,
        package: Plugin::default(),
    }];
    let mut themes = listed_themes(&installed);
    themes.retain(|t| t.slug == "blank");
    let one = [inactive_themes(&child, themes)];
    assert_eq!(
        format(&one),
        "`\n### wp-themes-inactive (1) ###\n\nBlank: undefined\n\n`"
    );
    assert!(accordion(&one).contains(
        "<th scope=\"row\">Blank (blank)</th><td>No version or author information is available.</td>"
    ));
}

#[test]
fn plugins_on_the_info_tab_follow_active_plugins() {
    let page = ours("administrator").unwrap();
    assert!(!page.contains("wp-plugins-active") && !page.contains("wp-plugins-inactive"));
    for (role, listed, absent) in [
        ("x13missing:administrator", "active", "inactive"),
        ("x13recent:administrator", "inactive", "active"),
    ] {
        let page = ours(role).unwrap();
        let (_, clipboard, sections) = parts(&page);
        let id = format!("wp-plugins-{listed}");
        assert!(!page.contains(&format!("wp-plugins-{absent}")));
        assert_eq!(
            copied(&clipboard, &format!("{id} (1)"), |_| true),
            "HyScribe Test: version: 0.1.0, author: HyScribe"
        );
        let plugins = &sections.iter().find(|(key, _)| *key == id).unwrap().1;
        let row = "<th scope=\"row\">HyScribe Test</th><td>Version 0.1.0 by HyScribe</td>";
        assert!(plugins.contains(row));
        assert!(!clipboard.contains("database_user:"));
    }
}

#[test]
fn plugin_fields_keep_php_s_order_keys_and_missing_headers() {
    let plugin = |file: &str, name: &str, version: &str, author: &str, update| Plugin {
        file: file.into(),
        name: name.into(),
        version: version.into(),
        author: author.into(),
        update,
        ..Plugin::default()
    };
    let revoked = Update::Revoked("private".into());
    let installed = vec![
        plugin("ten", "Item 10", "0", "Lee", None),
        plugin("old", "<em>Same</em>", "old", "", None),
        plugin("bare", "Bare", "", "0", Some(revoked)),
        plugin("two", "item 2", "2", "", Some(Update::Offer("3".into()))),
        plugin("new", "Same", "1", "A", None),
        plugin("tags", "<b>Tags</b> & More", "<1>", "\"B\"", None),
    ];
    let (active, inactive) = plugin_sections(installed, &["ten".into(), "two".into()]);
    let sections = [active, inactive];
    assert_eq!(
        format(&sections),
        concat!(
            "`\n### wp-plugins-active (2) ###\n\n",
            "item 2: author: (undefined), version: 2 (latest version: 3)\n",
            "Item 10: author: Lee, version: (undefined)\n\n",
            "### wp-plugins-inactive (3) ###\n\n",
            "Tags & More: version: <1>, author: \"B\"\n",
            "Same: version: 1, author: A\n",
            "Bare: author: (undefined), version: (undefined)\n\n`"
        )
    );
    let html = accordion(&sections);
    for text in [
        "Active Plugins\t\t\t\t\t\t(2)\t\t\t\t\t</span>",
        "Inactive Plugins\t\t\t\t\t\t(3)\t\t\t\t\t</span>",
        "item 2</th><td>Version 2 (Latest version: 3)</td>",
        "Item 10</th><td>By Lee</td>",
        "&lt;b&gt;Tags&lt;/b&gt; &amp; More</th><td>Version &lt;1&gt; by &quot;B&quot;</td>",
        "Same</th><td>Version 1 by A</td>",
        "Bare</th><td>No version or author information is available.</td>",
    ] {
        assert!(html.contains(text), "{text}");
    }
    assert!(!html.contains("private") && !html.contains("old"));
}

#[test]
fn only_the_visible_count_groups_thousands() {
    let mut section = Section::counted("wp-plugins-active", "Active Plugins");
    section.fields = (0..1000)
        .map(|n| Field::new(n.to_string(), "Plugin", "Version 1"))
        .collect();
    let sections = [section];
    assert!(accordion(&sections).contains("Active Plugins\t\t\t\t\t\t(1,000)\t\t\t\t\t</span>"));
    assert!(format(&sections).starts_with("`\n### wp-plugins-active (1000) ###\n\n"));
}

/// PHP refuses who may not view the checks; so does HyScribe.
#[test]
fn others_are_refused() {
    assert!(golden("editor").starts_with("403\t"));
    assert_eq!(ours("editor"), None);
}

/// HyScribe's own section in primary mode over HTTPS, and the site's
/// fields under other settings.
#[test]
fn the_hyscribe_section_is_its_own() {
    let page = ours("o35:administrator").unwrap();
    let (_, clipboard, sections) = parts(&page);
    let target = format!("{}-{SYSTEM}", std::env::consts::ARCH);
    let version = env!("CARGO_PKG_VERSION");
    assert_eq!(
        copied(&clipboard, "hyscribe", |_| true),
        format!(
            "version: {version}\nmode: primary\nbinary: /srv/hyscribe/hyscribe\nbuild_target: {target}\nupload_max_size: 2097152\nlogin_limit_address: 3\nlogin_limit_account: 20\nlogin_limit_window: 60\nregistration_limit_address: -1\npage_cache: on\npage_cache_ttl: 600\npage_cache_max_size: 268435456\npage_cache_held: 3 12345\nobject_cache: on\nobject_cache_size: 67108864\nobject_cache_ttl: 60\nobject_cache_use: 12 3072 40 12"
        )
    );
    let hyscribe = &sections.iter().find(|(id, _)| id == "hyscribe").unwrap().1;
    assert!(hyscribe.contains("\t\t\t\t<p>HyScribe serves this site in place of PHP and a web server. The limits below are set in its <code>.env</code> file.</p>\t\t\t\t<table"));
    assert!(hyscribe.contains(&format!("<tr><th scope=\"row\">HyScribe version</th><td>{version}</td></tr><tr><th scope=\"row\">Mode</th><td>Primary</td></tr><tr><th scope=\"row\">Binary location</th><td>/srv/hyscribe/hyscribe</td></tr><tr><th scope=\"row\">Build target</th><td>{target}</td></tr><tr><th scope=\"row\">Maximum upload file size (UPLOAD_MAX_SIZE)</th><td>2 MB</td></tr><tr><th scope=\"row\">Failed logins allowed per address (LOGIN_LIMIT_ADDRESS)</th><td>3</td></tr><tr><th scope=\"row\">Failed logins allowed per account (LOGIN_LIMIT_ACCOUNT)</th><td>20</td></tr><tr><th scope=\"row\">Login limit window (LOGIN_LIMIT_WINDOW)</th><td>60 seconds</td></tr><tr><th scope=\"row\">New accounts allowed per address in an hour (REGISTRATION_LIMIT_ADDRESS)</th><td>No limit</td></tr><tr><th scope=\"row\">Page cache (PAGE_CACHE)</th><td>On</td></tr><tr><th scope=\"row\">Page cache time to live (PAGE_CACHE_TTL)</th><td>600 seconds</td></tr><tr><th scope=\"row\">Page cache size limit (PAGE_CACHE_MAX_SIZE)</th><td>256 MB</td></tr><tr><th scope=\"row\">Cached pages</th><td>3 (12 KB)</td></tr><tr><th scope=\"row\">Object cache (OBJECT_CACHE)</th><td>On</td></tr><tr><th scope=\"row\">Object cache size (OBJECT_CACHE_SIZE)</th><td>64 MB</td></tr><tr><th scope=\"row\">Object cache time to live (OBJECT_CACHE_TTL)</th><td>60 seconds</td></tr><tr><th scope=\"row\">Object cache use</th><td>12 answers in 3 KB, 40 reads answered, 12 read from the database</td></tr>")));
    assert_eq!(
        copied(&clipboard, "wp-core", |_| true),
        "version: 7.2\nsite_language: de_DE\nuser_language: de_DE\ntimezone: +01:00\npermalink: /%postname%/\nhttps_status: true\nmultisite: false\nuser_registration: 1\nblog_public: 0\ndefault_comment_status: closed\nenvironment_type: production\nuser_count: -1"
    );
    let core = &sections[0].1;
    assert!(core.contains("<tr><th scope=\"row\">Permalink structure</th><td>/%postname%/</td></tr><tr><th scope=\"row\">Is this site using HTTPS?</th><td>Yes</td></tr><tr><th scope=\"row\">Is this a multisite?</th><td>No</td></tr><tr><th scope=\"row\">Can anyone register on this site?</th><td>Yes</td></tr><tr><th scope=\"row\">Is this site discouraging search engines?</th><td>Yes</td></tr><tr><th scope=\"row\">Default comment status</th><td>Closed</td></tr>"));
    let shadow = ours("administrator").unwrap();
    assert!(shadow.contains("<tr><th scope=\"row\">Mode</th><td>Shadow (read only)</td></tr>"));
    assert!(shadow.contains("<tr><th scope=\"row\">Page cache (PAGE_CACHE)</th><td>Off</td></tr>"));
    assert!(shadow.contains("mode: shadow\n"));
    assert!(shadow.contains("object_cache: off\n"));
    assert!(
        shadow.contains("<td>0 answers in 0 B, 0 reads answered, 0 read from the database</td>")
    );
    let zoned = ours("o35zone:administrator").unwrap();
    assert!(zoned.contains("timezone: Europe/Berlin\n"));
    assert!(zoned.contains("user_language: fr_FR\n"));
}

/// `wp_timezone_string()` of an offset: whole hours and minutes, signed.
#[test]
fn offsets_are_php_s() {
    let zone = |offset: &str| {
        let offset = Value::String(offset.as_bytes().to_vec()).to_float();
        offset_string(offset)
    };
    for (offset, text) in [
        ("0", "+00:00"),
        ("", "+00:00"),
        ("5.5", "+05:30"),
        ("5.75", "+05:45"),
        ("-0.5", "-00:30"),
        ("-3.75", "-03:45"),
        ("12", "+12:00"),
        ("-11", "-11:00"),
    ] {
        assert_eq!(zone(offset), text, "{offset}");
    }
}

/// `format()` and the accordion: booleans, empty values and private
/// fields as `WP_Debug_Data` prints them.
#[test]
fn sections_print_as_php_s() {
    let sections = [
        Section::new("empty", "Empty", Vec::new()),
        Section::new(
            "listed",
            "A & B",
            vec![
                Field::new("a", "<A>", "x & y"),
                Field::new("b", "B", "Yes").debug(Debug::Bool(true)),
                Field::new("c", "C", "No").debug(Debug::Bool(false)),
                Field::new("d", "D", "").debug(Debug::Text(String::new())),
                Field::new("e", "E", "0"),
                Field::new("f", "F", "secret").private(),
            ],
        ),
        Section::counted("wp-dropins", "Drop-ins"),
    ];
    assert_eq!(
        format(&sections),
        "`\n### listed ###\n\na: x & y\nb: true\nc: false\nd: undefined\ne: 0\n\n`"
    );
    let html = accordion(&sections);
    assert!(!html.contains("health-check-section-empty"));
    assert!(html.contains("\t\t\t\t\t\tA &amp; B\t\t\t\t\t\t\t\t\t\t\t</span>"));
    assert!(html.contains("<tr><th scope=\"row\">&lt;A&gt;</th><td>x &amp; y</td></tr>"));
    assert!(html.contains("<tr><th scope=\"row\">F</th><td>secret</td></tr>"));
}

/// The Status tab's page without the results its script receives: PHP's
/// own checks, and the tests it leaves to the browser.
fn without_results(page: &str) -> String {
    let (head, rest) = page.split_once("\"direct\":").unwrap();
    let (_, tail) = rest.split_once(",\"issues\":").unwrap();
    format!("{head}\"direct\":[],\"issues\":{tail}")
}

/// The Status tab's frame, text, tabs and script data are PHP's byte for
/// byte; only the results differ, as HyScribe runs its own checks.
#[test]
fn the_status_tab_is_php_s() {
    status_tab_is_php_s("administrator");
    status_tab_is_php_s("tt4:administrator");
    status_tab_is_php_s("tt3:administrator");
    status_tab_is_php_s("ip7:administrator");
}

fn status_tab_is_php_s(role: &'static str) {
    let php = hs_admin_page(&status_golden(role));
    let canonical = format!("{SITE}/hs-admin/site-health");
    let request = request(&canonical, "/hs-admin/site-health", &BROWSER);
    let page = status(&Role(role), &request).unwrap();
    let (php, page) = (without_results(&php), without_results(&page));
    assert!(page == php, "{}", first_difference(&php, &page));
    assert!(page.contains("<title>Site Health - Status &lsaquo;"));
    assert!(page.contains("class=\"health-check-tab active\">Status</a>"));
}

/// The results the script receives: HyScribe's six checks, as its `direct`
/// list, and none left to run later.
#[test]
fn the_status_tab_sends_hyscribe_s_checks() {
    let canonical = format!("{SITE}/hs-admin/site-health");
    let request = request(&canonical, "/hs-admin/site-health", &BROWSER);
    let page = status(&Role("t34bad:administrator"), &request).unwrap();
    let (_, rest) = page.split_once("\"direct\":").unwrap();
    let (direct, rest) = rest.split_once(",\"async\":").unwrap();
    assert_eq!(rest.split_once(",\"issues\":").unwrap().0, "[]");
    for test in [
        "hyscribe_version",
        "sql_server",
        "https_status",
        "hyscribe_env_permissions",
        "available_updates_disk_space",
        "hyscribe_service",
    ] {
        let name = format!("\"test\":\"{test}\"");
        assert_eq!(direct.matches(&name).count(), 1, "{test}");
    }
    assert!(direct.starts_with("[{\"label\":\"Your version of HyScribe"));
    assert!(direct.contains("\"status\":\"critical\""));
    // The Info tab sends none.
    let info = ours("administrator").unwrap();
    assert!(info.contains("\"direct\":[],\"async\":[]"));
}

/// Who may not view the checks is refused as PHP refuses.
#[test]
fn the_status_tab_refuses_others() {
    assert!(status_golden("editor").starts_with("403\t"));
    let canonical = format!("{SITE}/hs-admin/site-health");
    let request = request(&canonical, "/hs-admin/site-health", &BROWSER);
    assert_eq!(status(&Role("editor"), &request), None);
}
