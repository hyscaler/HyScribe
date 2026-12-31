// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// `reference/plugin-install/golden.sh`'s answers.
const GOLDEN: &str = include_str!("../../../hyscribe-http/tests/golden/plugin-install.tsv");

/// The update transient PHP kept while recording, naming the image's two
/// plugins.
pub(crate) const KNOWN: &[u8] = br#"O:8:"stdClass":2:{s:12:"last_checked";i:1;s:9:"no_update";a:2:{s:19:"akismet/akismet.php";O:8:"stdClass":2:{s:4:"slug";s:7:"akismet";s:6:"plugin";s:19:"akismet/akismet.php";}s:9:"hello.php";O:8:"stdClass":2:{s:4:"slug";s:11:"hello-dolly";s:6:"plugin";s:9:"hello.php";}}}"#;

/// The recorded page of `request` as `variant` and `role`, as hs-admin
/// prints it, its time masked.
fn golden(variant: &str, request: &str, role: &str) -> String {
    let start = format!("{variant}\t{request}\t{role}\t");
    let row = GOLDEN
        .lines()
        .find(|line| line.starts_with(&start))
        .unwrap();
    let fields: Vec<&str> = row.split('\t').collect();
    let page = String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap();
    hyscribe_testkit::hs_admin_page(&page)
}

/// `page` with `userSettings`' time masked as the recording masks it.
fn timeless(page: &str) -> String {
    let Some((before, after)) = page.split_once("\"time\":\"") else {
        return page.to_string();
    };
    let (_, rest) = after.split_once('"').unwrap();
    format!("{before}\"time\":\"%time%\"{rest}")
}

/// Fails with where `ours` first differs from `php`.
fn same(php: &str, ours: &str, what: &str) {
    let ours = timeless(ours);
    assert!(php == ours, "{what}{}", first_difference(php, &ours));
}

/// PHP's cards without what the index does not hold.
fn cards_cut(page: &str) -> String {
    hyscribe_testkit::plugin_cards_cut(page)
}

/// The registry's two plugins as the recording lists them.
fn recorded() -> [Card; 2] {
    let card = |id: &str, version: &str, installed: Option<(String, bool)>| Card {
        id: id.into(),
        version: version.into(),
        sdk: "0.8".into(),
        installed,
    };
    [
        card("hyscribe-forms", "0.3.0", None),
        card(
            "hyscribe-test",
            "0.1.0",
            Some(("hyscribe-test/hyscribe-test.php".into(), false)),
        ),
    ]
}

/// Add Plugins in each state as PHP's, but for the cards' last part, and
/// the registry's refusal; an editor is refused.
#[test]
fn add_plugins_answers_as_php() {
    let admin = Role("x30on:administrator");
    for query in [
        "",
        "?tab=upload",
        "?tab=search&type=term&s=forms",
        "?tab=search&type=term&s=nothing",
        "?tab=search&type=tag&s=forms",
        "?tab=featured",
    ] {
        let path = format!("/hs-admin/plugin-install{query}");
        let canonical = format!("{SITE}{path}");
        let request = request(&canonical, &path, &BROWSER);
        let args = Args::parse(query.trim_start_matches('?')).unwrap();
        let Some(Answer::Page(ours)) = plugin_install(&admin, &request, &args, Ok(&recorded()))
        else {
            panic!("{query}: not a page");
        };
        let php = golden(
            "x30on",
            &format!("plugin-install.php{query}"),
            "administrator",
        );
        same(&cards_cut(&php), &ours, query);
    }
    let path = "/hs-admin/plugin-install";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let none = plugin_install(
        &Role("x30none:administrator"),
        &request,
        &Args::default(),
        Err(NO_KEYS),
    );
    let Some(Answer::Page(ours)) = none else {
        panic!("not a page");
    };
    same(
        &golden("x30none", "plugin-install.php", "administrator"),
        &ours,
        "none",
    );
}

/// Each card shows HyScribe's mark, never an empty icon, which a browser
/// shows broken.
#[test]
fn a_card_shows_an_icon() {
    let path = "/hs-admin/plugin-install";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let args = Args::default();
    let admin = Role("x30on:administrator");
    let Some(Answer::Page(page)) = plugin_install(&admin, &request, &args, Ok(&recorded())) else {
        panic!("not a page");
    };
    let icon = "<img src=\"http://127.0.0.1:8081/hs-admin/images/hyscribe-mark.svg\" class=\"plugin-icon\" alt=\"\" />";
    assert_eq!(page.matches(icon).count(), 2);
    assert!(!page.contains("src=\"\""));
}

/// The recorded JSON of the live search for `fields` as `variant` and `role`.
fn ajax_golden(variant: &str, fields: &str, role: &str) -> String {
    let nonce = "_ajax_nonce=%nonce:updates% pagenow=plugin-install tab=search";
    let request = format!("POST admin-ajax.php action=search-install-plugins {nonce} {fields}");
    let start = format!("{variant}\t{request}\t{role}\t");
    let row = GOLDEN.lines().find(|line| line.starts_with(&start));
    let fields: Vec<&str> = row.unwrap().split('\t').collect();
    assert_eq!(fields[3], "200");
    String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap()
}

/// The live search answers as PHP's `wp_ajax_search_install_plugins()`, but
/// for the cards' last part: the same count and list for each search, the
/// registry's refusal in the list, and `wp_send_json_error()` for an editor.
#[test]
fn the_live_search_answers_as_php() {
    let uri = "/hs-admin/plugin-install?pagenow=plugin-install&tab=search";
    let origin = "http://127.0.0.1:8081";
    let cards = || Ok(recorded().to_vec());
    for (fields, query, by) in [
        ("s=forms type=term", "&s=forms&type=term", Some("term")),
        ("s=FORMS type=term", "&s=FORMS&type=term", Some("term")),
        (
            "s=hyscribe type=term",
            "&s=hyscribe&type=term",
            Some("term"),
        ),
        ("s=nothing type=term", "&s=nothing&type=term", Some("term")),
        ("s= type=term", "&s&type=term", Some("term")),
        ("s=forms type=tag", "&s=forms&type=tag", Some("tag")),
        (
            "s=forms type=author",
            "&s=forms&type=author",
            Some("author"),
        ),
        ("s=forms", "&s=forms", None),
        ("s=a\\b type=term", "&s=a\\\\b&type=term", Some("term")),
        (
            "s=%68yscribe type=term",
            "&s=%68yscribe&type=term",
            Some("term"),
        ),
        ("s=it's type=term", "&s=it\\'s&type=term", Some("term")),
    ] {
        let args = Args {
            tab: "search".into(),
            term: fields
                .split(' ')
                .next()
                .and_then(|s| s.split_once('='))
                .unwrap()
                .1
                .into(),
            by: by.map(Into::into),
            paged: None,
        };
        let admin = Role("x30on:administrator");
        let ours =
            search_install_plugins(&admin, (origin, &format!("{uri}{query}")), &args, &cards);
        let ours = hyscribe_testkit::live_search(&String::from_utf8(ours.unwrap()).unwrap());
        let php = ajax_golden("x30on", fields, "administrator");
        let php = hyscribe_testkit::live_search(&php);
        assert_eq!(php.0, ours.0, "{fields}");
        let php = cards_cut(&hyscribe_testkit::hs_admin_page(&php.1));
        same(&php, &ours.1, fields);
    }
    let unusable = || Err(NO_KEYS.to_string());
    let args = Args {
        tab: "search".into(),
        term: "forms".into(),
        by: Some("term".into()),
        paged: None,
    };
    let at = (origin, &*format!("{uri}&s=forms&type=term"));
    let admin = Role("x30none:administrator");
    let ours = search_install_plugins(&admin, at, &args, &unusable).unwrap();
    let ours = hyscribe_testkit::live_search(&String::from_utf8(ours).unwrap());
    let php = hyscribe_testkit::live_search(&ajax_golden(
        "x30none",
        "s=forms type=term",
        "administrator",
    ));
    assert_eq!(php.0, ours.0);
    same(&hyscribe_testkit::hs_admin_page(&php.1), &ours.1, "none");
    // An editor's list is never read.
    let never = || -> Result<Vec<Card>, String> { panic!("read") };
    let editor = Role("x30on:editor");
    let ours = search_install_plugins(&editor, at, &args, &never).unwrap();
    let php = ajax_golden("x30on", "s=forms type=term", "editor");
    assert_eq!(String::from_utf8(ours).unwrap(), php);
    // A page past the last has no answer.
    let past = Args {
        paged: Some("2".into()),
        ..args
    };
    let admin = Role("x30on:administrator");
    assert!(search_install_plugins(&admin, at, &past, &cards).is_none());
}

/// The result page of an install is PHP's, named for the package, without
/// the login check `update.php` leaves out.
#[test]
fn the_result_page_answers_as_php() {
    let path = "/hs-admin/update?action=install-confirm";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let said = Said::Installed("hyscribe-test/hyscribe-test.php");
    let came = (Came::Registry, "hyscribe-test 0.1.0");
    let Answer::Page(ours) = update(&Role("x30on:administrator"), &request, came, &said) else {
        panic!("not a page");
    };
    let recorded = "POST update.php?action=upload-plugin _wpnonce=%nonce:plugin-upload% pluginzip=@%work%/hyscribe-forms.zip";
    let php = golden("x30on", recorded, "administrator")
        .replace(
            "update?action=upload-plugin",
            "update?action=install-confirm",
        )
        .replace("Upload Plugin &lsaquo;", "Plugin Installation &lsaquo;")
        .replace(
            "Installing plugin from uploaded file: hyscribe-forms.zip",
            "Installing Plugin: hyscribe-test 0.1.0",
        )
        .replace("hyscribe-forms", "hyscribe-test");
    same(&php, &ours, "installed");
    let stopped = Said::Stopped("why");
    let Answer::Page(ours) = update(
        &Role("x30on:administrator"),
        &request,
        (Came::Upload("a.hyx"), ""),
        &stopped,
    ) else {
        panic!("not a page");
    };
    let shown = "<title>Upload Plugin &lsaquo;";
    let stop = "<h1>Installing plugin from uploaded file: a.hyx</h1><p>why</p>\n<p>Plugin installation failed.</p>";
    assert!(ours.contains(shown) && ours.contains(stop), "{ours}");
    let Answer::Page(ours) = update(
        &Role("x30on:administrator"),
        &request,
        (Came::Registry, ""),
        &stopped,
    ) else {
        panic!("not a page");
    };
    assert!(
        ours.contains("<h1>Plugin Installation</h1><p>why</p>"),
        "{ours}"
    );
}

/// The Plugins screen offers Add Plugin and its help on installing only
/// with the switch, as PHP does for an administrator who may install.
#[test]
fn the_plugins_screen_offers_add_plugin() {
    let path = "/hs-admin/plugins";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let installed = [crate::plugins::tests::installed()];
    let screen = |role| {
        let answer = crate::plugins::plugins(
            &Role(role),
            &request,
            (&installed, false),
            &crate::plugins::Args::default(),
        );
        let Some(Answer::Page(page)) = answer else {
            panic!("not a page");
        };
        page
    };
    let ours = screen("x30on:administrator");
    let (before, after) = ours.split_once("<div class=\"hyscribe-grants ").unwrap();
    let ours = before.to_string() + after.split_once("</div>").unwrap().1;
    // The oracle's administrator may not delete: the bulk action Delete is
    // the one difference, and a Delete link too for an inactive plugin.
    let bulk = "\t<option value=\"delete-selected\">Delete</option>\n";
    assert!(ours.contains(bulk));
    let ours = ours.replace(bulk, "");
    let marker = "</a> | </span><span class='delete'>";
    let (head, rest) = ours.split_once(marker).unwrap();
    let tail = rest.split_once("</span>").unwrap().1;
    let ours = format!("{head}</a></span>{tail}");
    let php = golden("x30on", "plugins.php", "administrator")
        .replace("/var/www/html/wp-content/plugins", "hyscribe/plugins/");
    same(&php, &ours, "plugins");
    let plain = screen("administrator");
    assert!(!plain.contains("Add Plugin</a>") && !plain.contains("plugins-dependencies"));
}

/// A plugin entry of the update transient, with its slug and file if given.
fn entry(slug: Option<&str>, file: Option<&str>) -> String {
    let field = |name: &str, value: Option<&str>| match value {
        Some(value) => format!("s:{}:\"{name}\";s:{}:\"{value}\";", name.len(), value.len()),
        None => String::new(),
    };
    let count = usize::from(slug.is_some()) + usize::from(file.is_some());
    format!(
        "O:8:\"stdClass\":{count}:{{{}{}}}",
        field("slug", slug),
        field("plugin", file)
    )
}

/// The transient with `no_update` and `response` lists.
fn transient(no_update: &[String], response: &[String]) -> Vec<u8> {
    let list = |name: &str, entries: &[String]| {
        let items: String = entries
            .iter()
            .enumerate()
            .map(|(n, e)| format!("i:{n};{e}"))
            .collect();
        format!(
            "s:{}:\"{name}\";a:{}:{{{items}}}",
            name.len(),
            entries.len()
        )
    };
    format!(
        "O:8:\"stdClass\":3:{{s:12:\"last_checked\";i:1;{}{}}}",
        list("no_update", no_update),
        list("response", response)
    )
    .into_bytes()
}

/// Keyed by slug, a response replacing the same slug in place to upgrade;
/// entries without a slug left out, and none when nothing is known.
#[test]
fn the_counts_follow_the_update_transient() {
    let a = entry(Some("a"), Some("a/a.php"));
    let b = entry(Some("b"), Some("b.php"));
    let listed = known_plugins(Some(&transient(
        &[a.clone(), entry(None, Some("x.php")), b.clone()],
        &[],
    )))
    .unwrap();
    let empty = "\"search\":[],\"active\":[],\"inactive\":[],\"recently_activated\":[],\"mustuse\":[],\"dropins\":[]";
    assert_eq!(
        listed,
        format!("\"plugins\":{{\"all\":[\"a/a.php\",\"b.php\"],{empty}}},")
    );
    let newer = entry(Some("a"), Some("a/a.php"));
    let updated =
        known_plugins(Some(&transient(&[a, b], &[newer, entry(Some("c"), None)]))).unwrap();
    let all = "[\"a/a.php\",\"b.php\"]";
    assert_eq!(
        updated,
        format!("\"plugins\":{{\"all\":{all},{empty},\"upgrade\":[\"a/a.php\"]}},")
    );
    assert_eq!(
        known_plugins(Some(&transient(&[entry(None, Some("x.php"))], &[]))),
        None
    );
    for stored in [
        None,
        Some(&b"x"[..]),
        Some(b"b:0;"),
        Some(b"a:1:{s:9:\"no_update\";a:0:{}}"),
        Some(b"O:8:\"stdClass\":1:{s:8:\"response\";i:1;}"),
    ] {
        assert_eq!(known_plugins(stored), None, "{stored:?}");
    }
}

/// With installs allowed, the dashboard loads the install scripts as PHP's
/// does for an administrator.
#[test]
fn the_dashboard_loads_the_install_scripts() {
    let canonical = format!("{SITE}/hs-admin/index");
    let request = request(&canonical, "/hs-admin/index", &BROWSER);
    let golden = include_str!("../../../hyscribe-http/tests/golden/plugin-install.tsv");
    let row = golden
        .lines()
        .find(|line| line.starts_with("x30on\tindex.php\tadministrator\t"));
    let fields: Vec<&str> = row.unwrap().split('\t').collect();
    let php = String::from_utf8(hyscribe_testkit::unhex(fields[4])).unwrap();
    let scripts = |page: &str| {
        let from = page.find("<script id=\"plugin-install-js\"").unwrap();
        let to = page.find("updates.min.js").unwrap();
        page.get(from..to)
            .unwrap()
            .replace("/wp-admin/", "/hs-admin/")
    };
    for (role, installs) in [("x30on:administrator", true), ("administrator", false)] {
        let ours = crate::dashboard::dashboard(&Role(role), &request).unwrap();
        assert_eq!(ours.contains("plugin-install-js"), installs, "{role}");
        if installs {
            assert_eq!(scripts(&ours), scripts(&php));
        }
    }
}

/// A card offers to install a plugin, to activate an installed one, and
/// says an active one is active; only an administrator with the switch
/// sees the screen.
#[test]
fn the_cards_follow_what_is_installed() {
    let canonical = format!("{SITE}/hs-admin/plugin-install");
    let request = request(&canonical, "/hs-admin/plugin-install", &BROWSER);
    let card = |id: &str, installed: Option<(&str, bool)>| Card {
        id: id.into(),
        version: "1.0".into(),
        sdk: "0.8".into(),
        installed: installed.map(|(file, active)| (file.into(), active)),
    };
    let cards = [
        card("a", None),
        card("b", Some(("b/b.php", false))),
        card("c", Some(("c/c.php", true))),
    ];
    let args = Args::default();
    let answer = plugin_install(&Role("x30on:administrator"), &request, &args, Ok(&cards));
    let Some(Answer::Page(page)) = answer else {
        panic!("not a page");
    };
    for button in [
        ">Install Now</a>",
        "data-plugin=\"b/b.php\"",
        "disabled=\"disabled\">Active</button>",
    ] {
        assert_eq!(page.matches(button).count(), 1, "{button}");
    }
    let refused = plugin_install(&Role("administrator"), &request, &args, Ok(&cards));
    assert!(!matches!(refused, Some(Answer::Page(_))));
}

/// The arguments PHP's tabs read, and none for any other or an array.
#[test]
fn the_arguments_are_read_as_php_reads_them() {
    let args = Args {
        tab: "search".into(),
        term: "a".into(),
        by: Some("term".into()),
        paged: Some("2".into()),
    };
    assert_eq!(Args::parse("tab=search&s=a&type=term&paged=2"), Some(args));
    for query in ["tab[]=x", "from=import"] {
        assert_eq!(Args::parse(query), None, "{query}");
    }
}

/// A page holds 36 cards, the next the rest; a page past the last is not
/// answered.
#[test]
fn the_cards_are_paged() {
    let path = "/hs-admin/plugin-install";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let cards: Vec<Card> = (0..37)
        .map(|n| Card {
            id: format!("p{n:02}"),
            version: "1.0".into(),
            sdk: "0.8".into(),
            installed: None,
        })
        .collect();
    let page = |paged: &str| {
        let args = Args {
            paged: Some(paged.into()),
            ..Args::default()
        };
        plugin_install(&Role("x30on:administrator"), &request, &args, Ok(&cards))
    };
    let Some(Answer::Page(first)) = page("1") else {
        panic!("not a page");
    };
    let Some(Answer::Page(second)) = page("2") else {
        panic!("not a page");
    };
    assert_eq!(first.matches("class=\"plugin-card ").count(), 36);
    assert!(first.contains("plugin-card-p35\"") && !first.contains("plugin-card-p36\""));
    assert_eq!(second.matches("class=\"plugin-card ").count(), 1);
    assert!(second.contains("plugin-card-p36\""));
    assert!(page("3").is_none());
}

/// The pages of an update: the offer with its password form, what it did,
/// and why it stopped, each around `update.php`'s header.
#[test]
fn the_update_pages_say_what_is_offered_and_done() {
    let path = "/hs-admin/update?action=upgrade-plugin&plugin=a%2Fa.php";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let page = |heading: &str, said: &Said| {
        let site = Role("x30on:administrator");
        let Answer::Page(page) = update(&site, &request, (Came::Update, heading), said) else {
            panic!("not a page");
        };
        page
    };
    let asking = Asking {
        name: "Alpha <b>".into(),
        versions: ("0.1.0".into(), "0.2.0".into()),
        file: "a/a.php".into(),
    };
    let asked = page("Alpha 0.1.0", &Said::Asking(&asking));
    for part in [
        "<title>Update Plugin &lsaquo;",
        "<h1>Updating Plugin: Alpha 0.1.0</h1>",
        "<p>Alpha &lt;b&gt; 0.1.0 is installed; 0.2.0 is available from the plugin registry.</p>",
        "<form method=\"post\" action=\"http://127.0.0.1:8081/hs-admin/update?action=upgrade-plugin&#038;plugin=a%2Fa.php\">",
        "name=\"_wpnonce\" value=\"%nonce:upgrade-plugin_a/a.php%\"",
        "name=\"pwd\" id=\"pass\"",
        "value=\"Update Now\"",
        "class=\"button\">Cancel</a>",
    ] {
        assert!(asked.contains(part), "{part}\n{asked}");
    }
    let done = page(
        "",
        &Said::Updated("Installed A 0.2.0.\nIt asks for nothing <new>.\n"),
    );
    for part in [
        "<h1>Update Plugin</h1>",
        "<p>Installed A 0.2.0.</p>\n<p>It asks for nothing &lt;new&gt;.</p>\n",
        "<p>Plugin updated successfully.</p>",
        "Go to Plugins page</a>",
    ] {
        assert!(done.contains(part), "{part}\n{done}");
    }
    let stopped = page("Alpha 0.1.0", &Said::Stopped("no <way>"));
    assert!(stopped.contains("<p>no &lt;way&gt;</p>\n<p>Plugin update failed.</p>"));
    assert!(!stopped.contains("Plugin installation failed."));
}

/// A package over an installed plugin or theme gets PHP's comparison, and
/// each page of a theme is under Themes, as PHP's.
#[test]
fn a_package_over_an_installed_one_is_compared_as_php_does() {
    let path = "/hs-admin/update";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let page = |came, heading: &str, said: &Said| {
        let role = Role("x30on:administrator");
        let Answer::Page(page) = update(&role, &request, (came, heading), said) else {
            panic!("not a page");
        };
        page
    };
    let texts = |values: [&str; 3]| values.map(str::to_string);
    let replacing = |old: [&str; 3], new: [&str; 3]| Replacing {
        waiting: Waiting {
            name: "ours 0.4.0".into(),
            signed: "is uploaded, signed by us".into(),
            asks: vec!["Options: <a>".into()],
            sha256: "ab".into(),
        },
        versions: (texts(old), texts(new)),
    };
    let part = |page: &str, from: &str, to: &str| {
        let (_, rest) = page.split_once(from).unwrap();
        format!("{from}{}", rest.split_once(to).unwrap().0)
    };
    // PHP's rows after the author name what a PHP package requires.
    let author = "<tr><td class=\"name-label\">Author</td>";
    let heading = "<h2 class=\"update-from-upload-heading\">";
    for (kind, came, zip, row, parent) in [
        (
            "plugin",
            Came::Upload("forms-0.4.0.zip"),
            "pluginzip=@%work%/forms-0.4.0.zip",
            "Plugin",
            "menu-plugins",
        ),
        (
            "theme",
            Came::UploadTheme("theme-0.2.0.zip"),
            "themezip=@%work%/theme-0.2.0.zip",
            "Theme",
            "menu-appearance",
        ),
    ] {
        let recorded =
            format!("POST update.php?action=upload-{kind} _wpnonce=%nonce:{kind}-upload% {zip}");
        let php = golden("x30over", &recorded, "administrator");
        let table = part(&php, heading, author);
        let cells: Vec<&str> = table.split("<td>").skip(1).collect();
        let cell = |at: usize| cells[at].split("</td>").next().unwrap();
        let over = replacing([cell(0), cell(2), ""], [cell(1), cell(3), "Us <b>"]);
        let ours = page(came, "", &Said::Replacing(&over));
        assert_eq!(part(&ours, heading, author), table);
        assert_eq!(
            part(&ours, "<title>", "</title>"),
            part(&php, "<title>", "</title>")
        );
        assert_eq!(part(&ours, "<h1>", "</h1>"), part(&php, "<h1>", "</h1>"));
        let notice = "<p class=\"update-from-upload-notice\">";
        assert_eq!(part(&ours, notice, "</p>"), part(&php, notice, "</p>"));
        let menu = |page: &str| {
            let (before, _) = page.split_once(&format!("id=\"{parent}\">")).unwrap();
            before.rsplit_once("<li class=\"").unwrap().1.to_string()
        };
        assert!(menu(&ours).contains("wp-menu-open"), "{kind}");
        assert_eq!(menu(&ours), menu(&php));
        for part in [
            "<td>-</td><td class=\"warning\">Us &lt;b&gt;</td></tr></tbody></table>",
            "<li>Options: &lt;a&gt;</li>",
            &format!("update?action=overwrite-{kind}\">"),
            &format!("value=\"%nonce:overwrite-{kind}%\""),
            &format!("_wpnonce=%nonce:{kind}-upload-cancel-overwrite%"),
            "name=\"package\" value=\"ab\"",
        ] {
            assert!(ours.contains(part), "{part}\n{ours}");
        }
        // The same name and author, and another version, is no warning.
        let same = replacing(["A", "1", "Us"], ["A", "2", "Us"]);
        assert!(!page(came, "", &Said::Replacing(&same)).contains("class=\"warning\""));
        let other = replacing(["A", "1", "Us"], ["B", "2", "Us"]);
        assert!(
            page(came, "", &Said::Replacing(&other)).contains("<td class=\"warning\">B</td></tr>")
        );
        let came = match kind {
            "theme" => Came::UpdateTheme,
            _ => Came::Update,
        };
        let done = page(came, "ours 0.4.0", &Said::Updated("a\nb"));
        let link = format!("hs-admin/{kind}s\" target=\"_parent\">Go to {row}s page</a>");
        for part in [
            &format!("<title>Update {row} &lsaquo;"),
            &format!("<h1>Updating {row}: ours 0.4.0</h1><p>a</p>\n<p>b</p>\n"),
            &format!("<p>{row} updated successfully.</p>\n"),
            &link,
        ] {
            assert!(done.contains(part.as_str()), "{part}\n{done}");
        }
    }
    let form = page(Came::UpdateTheme, "", &Said::Choose);
    for part in [
        "<h1>Update Theme</h1><p class=\"install-help\">",
        "update?action=upload-theme\">",
        "value=\"%nonce:theme-upload%\"",
        "name=\"themezip\" accept=\".hyx\"",
        "name=\"themesig\" accept=\".minisig\"",
    ] {
        assert!(form.contains(part), "{part}\n{form}");
    }
    assert!(form.contains("aria-current=\"page\">Themes"), "{form}");
    let waiting = replacing(["", "", ""], ["", "", ""]).waiting;
    let confirm = page(Came::Upload("a.hyx"), "", &Said::Waiting(&waiting));
    for part in [
        "<p>ours 0.4.0 is uploaded, signed by us.</p>",
        "<li>Options: &lt;a&gt;</li>",
        "update?action=install-confirm\">",
        "name=\"pwd\" id=\"pass\"",
    ] {
        assert!(confirm.contains(part), "{part}\n{confirm}");
    }
    let stopped = page(Came::UploadTheme("a.hyx"), "", &Said::Stopped("why"));
    let failed = "<p>why</p>\n<p>Theme update failed.</p>\n<p><a href=\"http://127.0.0.1:8081/hs-admin/themes\">Go to Themes page</a></p>";
    assert!(stopped.contains(failed), "{stopped}");
}
