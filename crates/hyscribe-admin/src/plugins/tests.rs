// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::appearance::tests::{check, rows};
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

const GOLDEN: &str = include_str!("../../tests/golden/plugins.tsv");

/// PHP's message for a site without plugins.
const NONE_AVAILABLE: &str = "No plugins are currently available.";

/// Where PHP names its plugins folder, HyScribe names its own.
fn folder(php: &str) -> String {
    let path = "<code>/var/www/html/wp-content/plugins</code>";
    assert!(php.contains(path));
    php.replace(path, &format!("<code>{PLUGIN_DIR}</code>"))
}

/// The plugin the test extension stands in for, as its manifest has it.
pub(crate) fn installed() -> Plugin {
    Plugin {
        sha256: String::new(),
        id: "hyscribe-test".into(),
        file: "hyscribe-test/hyscribe-test.php".into(),
        name: "HyScribe Test".into(),
        description: "Drives every call of the extension SDK for HyScribe's tests.".into(),
        version: "0.1.0".into(),
        author: "HyScribe".into(),
        author_uri: "https://hyscribe.com/".into(),
        plugin_uri: "https://hyscribe.com/plugins/hyscribe-test/".into(),
        grants: vec![("Options", vec!["ext".into()])],
        sensitive: vec!["map_meta_cap".into()],
        limits: None,
        approved: true,
        decided: false,
        pending: 0,
        refused: 0,
        disabled: false,
        visitor_faults: None,
        failed_upgrade: None,
        origin: Origin::Unremarked,
        update: None,
    }
}

/// `page` without HyScribe's own part of its rows.
fn without_grants(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some((before, after)) = rest.split_once("<div class=\"hyscribe-grants ") {
        out.push_str(before);
        rest = after.split_once("</div>").map_or("", |(_, tail)| tail);
    }
    out + rest
}

/// PHP's page with its notices of plugins whose files are gone, which it
/// deactivated, as HyScribe's one notice that it does not run them.
fn unported(php: &str) -> String {
    let open = "<div class=\"notice error\" id=\"message\"><p>The plugin <code>";
    let gone =
        "</code> has been deactivated due to an error: Plugin file does not exist.</p></div>";
    let Some((before, _)) = php.split_once(gone) else {
        return php.to_string();
    };
    let before = before.rsplit_once(open).unwrap().0;
    let mut rest = php.strip_prefix(before).unwrap();
    let mut files = Vec::new();
    while let Some((file, after)) = rest.strip_prefix(open).and_then(|at| at.split_once(gone)) {
        files.push(format!("<code>{file}</code>"));
        rest = after;
    }
    let said = "HyScribe does not run these active plugins, as no installed extension stands in for them. They stay active for WordPress:";
    let files = files.join(", ");
    format!("{before}<div class=\"notice notice-warning\"><p>{said} {files}</p></div>{rest}")
}

/// With no plugin installed, the plugin folder of the PHP oracle's image
/// and the empty list's pointer to `hyscribe plugin install` are the places
/// the page differs.
#[test]
fn plugins_are_php_s() {
    let mut failures = Vec::new();
    let rows = rows("plugins.php");
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    for (role, php) in &rows {
        // PHP's empty list message, once, which hs-admin follows with where
        // extensions come from.
        let php = php.as_deref().map(|php| {
            assert_eq!(php.matches(NONE_AVAILABLE).count(), 1);
            unported(&folder(php)).replace(NONE_AVAILABLE, NONE_INSTALLED)
        });
        let ours = plugins(role, &request, (&[], false), &Args::default()).unwrap();
        failures.extend(check(role, ours, php.as_ref()));
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(rows.len(), 13);
}

/// The reason the x24revoked variant gives.
const REASON: &str = "a <b>bad</b> build";

/// PHP's page of an x24 variant (ADR 0024) as HyScribe shows it: the
/// plugin's row with `update`, as PHP's has only for those who may update;
/// the details link opening the plugin's site in a new tab instead of
/// ThickBox; and for a revocation, its sentence instead of the offer.
fn with_update(variant: &str, php: String) -> String {
    let row = [
        "<tr class=\"active\" data-slug",
        "<tr class=\"inactive\" data-slug",
    ];
    let found = row.iter().find(|row| php.contains(*row)).unwrap();
    let php = php.replacen(found, &found.replace("\" data", " update\" data"), 1);
    let thickbox = "?TB_iframe=true&#038;width=600&#038;height=800\" class=\"thickbox open-plugin-details-modal\"";
    assert!(php.contains(thickbox), "{variant}");
    let php = php.replacen(
        thickbox,
        "\" target=\"_blank\" rel=\"noopener noreferrer\"",
        1,
    );
    if variant != "x24revoked" {
        return php;
    }
    let (before, offer) = php
        .split_once("There is a new version of HyScribe Test")
        .unwrap();
    let after = offer.split_once("details</a>.").unwrap().1;
    format!(
        "{before}The registry revoked version 0.1.0 of HyScribe Test: <em>a &lt;b&gt;bad&lt;/b&gt; build</em>.{after}"
    )
}

/// With the test extension installed, each recorded view is PHP's but for
/// HyScribe's own part of the rows; the x24 variants with its update rows.
#[test]
fn installed_plugins_are_listed_as_php_lists_them() {
    let mut failures = Vec::new();
    let mut count = 0;
    for line in GOLDEN.lines() {
        let [variant, query, role, page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        // The test extension's footer, which only the extension writes.
        if variant == "x13hooks" {
            continue;
        }
        count += 1;
        let php = String::from_utf8(unhex(page)).unwrap();
        let php = unported(&folder(&hs_admin_page(&php)));
        let update = match variant {
            "x24revoked" => Some(Update::Revoked(REASON.into())),
            _ if variant.starts_with("x24") => Some(Update::Offer("0.2.0".into())),
            _ => None,
        };
        let php = if update.is_some() {
            with_update(variant, php)
        } else {
            php
        };
        let site = Role(Box::leak(format!("{variant}:{role}").into_boxed_str()));
        let uri = format!("/hs-admin/plugins{query}");
        let canonical = format!(
            "{SITE}{}",
            text(&remove_query_arg(&TEMPORARY, uri.as_bytes()))
        );
        let request = request(&canonical, &uri, &BROWSER);
        let args = Args::parse(query.trim_start_matches('?')).unwrap();
        let plugin = Plugin {
            approved: variant != "x13inactive",
            update,
            ..installed()
        };
        let Some(Answer::Page(ours)) = plugins(&site, &request, (&[plugin], false), &args) else {
            panic!("{variant} {query}");
        };
        // Every row shown links its permissions in HyScribe's part of it.
        let listed = ours.contains(" data-plugin=\"");
        assert_eq!(
            ours.contains("hyscribe-grants"),
            listed,
            "{variant} {query}"
        );
        let ours = without_grants(&ours);
        if ours != php {
            failures.push(format!(
                "{variant} {query}: {}",
                first_difference(&php, &ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(count, 18);
}

/// An activation error's notice gives the reason its redirect carried
/// only where the nonce vouches for that reason, escaped.
#[test]
fn an_activation_error_gives_a_vouched_reason() {
    let notice = |query: &str| {
        let args = Args::parse(query).unwrap();
        let args = args.vouched(|nonce, action| nonce == format!("%nonce:{action}%").as_bytes());
        let uri = format!("/hs-admin/plugins?{query}");
        let canonical = format!("{SITE}{uri}");
        let request = request(&canonical, &uri, &BROWSER);
        let Some(Answer::Page(page)) = plugins(
            &Role("x:administrator"),
            &request,
            (&[installed()], false),
            &args,
        ) else {
            panic!("{query}");
        };
        let (_, notice) = page.split_once("id=\"message\"").unwrap();
        notice.split_once("</div>").unwrap().0.to_string()
    };
    let vouched = "error=true&plugin=a%2Fb.php&_error_nonce=x&reason=it%20%3Cb%3Eran%20out&_reason_nonce=%25nonce%3Aplugin-activation-reason_a%2Fb.php_it%20%3Cb%3Eran%20out%25";
    let said = notice(vouched);
    assert!(
        said.contains("fatal error</strong>. Reason: it &lt;b&gt;ran out"),
        "{said}"
    );
    let forged = vouched.replace("%3Cb%3Eran%20out&", "%3Cb%3Eran%20in&");
    assert!(!notice(&forged).contains("Reason"));
    assert!(!notice("error=true&plugin=a%2Fb.php&_error_nonce=x").contains("Reason"));
    assert!(!notice("activate=true&plugin=a&reason=r&_reason_nonce=n").contains("Reason"));
    assert_eq!(
        reason_action("a/b.php", "why"),
        "plugin-activation-reason_a/b.php_why"
    );
}

#[test]
fn args_are_those_the_port_takes() {
    let parsed = |query| Args::parse(query);
    assert_eq!(
        parsed("plugin_status=Active&paged=1&s="),
        Some(Args {
            status: "active".into(),
            notice: None,
            failure: None
        })
    );
    let notice = |query| parsed(query).unwrap().notice.map(|(notice, _)| notice);
    assert_eq!(notice("deactivate=true"), Some("Plugin deactivated."));
    assert_eq!(notice("deactivate=1&activate=1"), Some("Plugin activated."));
    assert_eq!(
        notice("activate=1&error=1&plugin=x&_error_nonce=y"),
        Some(FATAL)
    );
    assert_eq!(notice(""), None);
    // A deletion's redirect: the plugin was active, or how many went.
    assert_eq!(notice("error=true&main=true"), Some(NOT_WHILE_ACTIVE));
    assert_eq!(notice("error=true"), Some(FATAL));
    assert_eq!(notice("deleted=1"), Some(DELETED));
    assert_eq!(notice("deleted=2"), Some(DELETED_MANY));
    assert_eq!(notice("deleted=1&activate=1"), Some(DELETED));
    for query in [
        "paged=2",
        "s=x",
        "orderby=name",
        "error=resuming",
        "charsout=3",
        "a[]=1",
    ] {
        assert_eq!(parsed(query), None, "{query}");
    }
}

/// `is_plugin_active()` casts the option to an array and looks for the file
/// among its strings, strictly: an empty or other entry hides none.
#[test]
fn plugins_listed_active_are_the_option_s_strings() {
    let listed = |stored: &[u8]| plugins_listed_active(Some(stored.to_vec()));
    assert_eq!(plugins_listed_active(None), Vec::<String>::new());
    assert_eq!(
        listed(b"a:4:{i:0;s:0:\"\";i:1;i:5;i:2;s:7:\"a/a.php\";i:3;a:0:{}}"),
        ["", "a/a.php"]
    );
    assert_eq!(listed(b"s:7:\"b/b.php\";"), ["b/b.php"]);
    assert_eq!(listed(b"c/c.php"), ["c/c.php"]);
    assert_eq!(listed(b"i:3;"), Vec::<String>::new());
    assert_eq!(listed(b"a:1:{i:0;s:9:\"broken\";}"), Vec::<String>::new());
}

/// Where PHP would write the option back, or find a file, the screen is not
/// ported; an option never set names no plugin.
#[test]
fn unusual_active_plugins_are_not_ported() {
    assert_eq!(active_plugins(None), Some(vec![]));
    assert_eq!(active_plugins(Some(b"a:0:{}".to_vec())), Some(vec![]));
    for stored in [
        &b""[..],
        b"s:3:\"abc\";",
        b"a:1:{i:0;i:5;}",
        b"a:1:{i:0;s:0:\"\";}",
    ] {
        assert_eq!(active_plugins(Some(stored.to_vec())), None);
    }
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    let site = Role("o36bad:administrator");
    assert_eq!(
        plugins(&site, &request, (&[], false), &Args::default()),
        None
    );
    let editor = Role("o36bad:editor");
    let refused = plugins(&editor, &request, (&[], false), &Args::default());
    assert!(matches!(refused, Some(Answer::Denied(_))));
    let site = Role("x13badrecent:administrator");
    assert_eq!(
        plugins(&site, &request, (&[], false), &Args::default()),
        None
    );
    // One who may not activate gets no Activate link, nor the screen.
    let editor = Role("x13inactive:editor");
    let refused = plugins(&editor, &request, (&[installed()], false), &Args::default());
    assert!(matches!(refused, Some(Answer::Denied(_))));
}

/// Paths that climb or name a drive are invalid paths, others missing
/// files, as `validate_file()` tells them.
#[test]
fn plugin_paths_are_validated_as_php_s() {
    for file in [
        "../",
        "../a.php",
        "a/../../b.php",
        "a/../b.php",
        "c:/a.php",
        "a\\..\\b.php",
    ] {
        assert!(invalid_path(file), "{file}");
    }
    for file in ["a.php", "a/b.php", "a/b..php", "x../", "..", "a/.."] {
        assert!(!invalid_path(file), "{file}");
    }
}

#[test]
fn recently_activated_keeps_a_week() {
    let now = 2_000_000_000;
    let stored =
        b"a:4:{s:1:\"a\";i:2000000000;s:1:\"b\";i:1999395200;s:1:\"c\";i:1999395199;i:0;b:0;}";
    let kept = recently_activated(Some(stored), now).unwrap();
    let files: Vec<Vec<u8>> = kept.iter().map(|(key, _)| key.to_php_string()).collect();
    assert_eq!(files, [b"a".to_vec(), b"b".to_vec()]);
    assert_eq!(recently_activated(None, now), Some(vec![]));
    assert_eq!(recently_activated(Some(b"s:1:\"x\";"), now), None);
}

/// HyScribe's own part of a row: where its permissions stand, with the
/// link to its permissions screen, and why HyScribe stopped one.
#[test]
fn permissions_are_told_and_linked() {
    let link = |label: &str| {
        format!(
            "<a href=\"plugin-permissions.php?plugin=hyscribe-test%2Fhyscribe-test.php\">{label}</a>"
        )
    };
    let plain = |said: &str| {
        format!("<div class=\"hyscribe-grants plugin-permissions\"><p>{said}</p></div>")
    };
    let warned = |said: &str| {
        format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p>{said}</p></div>"
        )
    };
    let plugin = installed();
    assert_eq!(grants(&plugin, true), plain(&link("Permissions")));
    assert_eq!(grants(&plugin, false), plain(&link("Permissions")));
    let with = |pending, refused, approved| Plugin {
        pending,
        refused,
        approved,
        ..installed()
    };
    assert_eq!(
        grants(&with(0, 1, true), true),
        plain(&format!(
            "Runs with 1 permission refused. {}",
            link("Permissions")
        ))
    );
    assert_eq!(
        grants(&with(0, 3, true), true),
        plain(&format!(
            "Runs with 3 permissions refused. {}",
            link("Permissions")
        ))
    );
    assert_eq!(
        grants(&with(1, 0, true), true),
        warned(&format!(
            "<strong>1 permission is not decided yet, and withheld until decided.</strong> {}",
            link("Decide its permissions")
        ))
    );
    assert_eq!(
        grants(&with(2, 0, false), true),
        warned(&format!(
            "<strong>This plugin does not run until its permissions are decided.</strong> {}",
            link("Decide its permissions")
        ))
    );
    assert_eq!(
        grants(&with(2, 0, false), false),
        warned(&format!(
            "2 permissions are not decided yet: activating it asks you to decide. {}",
            link("Review its permissions")
        ))
    );
    let stopped = grants(
        &Plugin {
            disabled: true,
            ..installed()
        },
        true,
    );
    assert_eq!(
        stopped,
        warned(
            "<strong>HyScribe stopped running this plugin after repeated faults.</strong> Deactivate and activate it again to run it."
        ) + &plain(&link("Permissions"))
    );
}

/// Its faults in visitors' requests are counted on its row and in the
/// theme's notice, the hook escaped, and it is not said to have stopped.
#[test]
fn faults_of_visitors_requests_are_told() {
    let faulted = |count| Plugin {
        visitor_faults: Some(VisitorFaults {
            count,
            at: 1_795_161_600,
            kind: "memory",
            hook: "a<b".into(),
        }),
        ..installed()
    };
    let told = |word: &str, requests: &str| {
        format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p>This {word} failed in {requests} from people who may not manage plugins, and did nothing more in each. It still runs. The last was at 2026-11-20 08:00 UTC: memory in <code>a&lt;b</code>.</p></div>"
        )
    };
    let permissions = grants(&installed(), true);
    let row = grants(&faulted(1), true);
    assert_eq!(row, told("plugin", "1 request") + &permissions);
    let row = grants(&faulted(12), true);
    assert_eq!(row, told("plugin", "12 requests") + &permissions);
    let notice = theme_grants("T", &faulted(2), None, None);
    assert_eq!(notice, told("theme", "2 requests"));
}

/// Why its upgrade failed and when it is tried again is told on its row,
/// its words escaped.
#[test]
fn a_failed_upgrade_is_told() {
    let failed = |times| Plugin {
        failed_upgrade: Some(FailedUpgrade {
            times,
            at: 1_795_161_600,
            due: 1_795_161_900,
            reason: "it answered an error: <b>no</b>.".into(),
        }),
        ..installed()
    };
    let told = |times: &str| {
        format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p><strong>Its upgrade to version 0.1.0 failed {times}, the last at 2026-11-20 08:00 UTC.</strong> Reason: it answered an error: &lt;b&gt;no&lt;/b&gt;. A request after 2026-11-20 08:05 UTC tries it again.</p></div>"
        )
    };
    let permissions = grants(&installed(), true);
    assert_eq!(grants(&failed(1), true), told("once") + &permissions);
    assert_eq!(grants(&failed(3), true), told("3 times") + &permissions);
}

/// Where an unsigned or operator-signed package came from is said even on
/// an active, approved plugin's row (ADR 0024).
#[test]
fn origins_are_told() {
    let told = |origin| {
        grants(
            &Plugin {
                origin,
                ..installed()
            },
            true,
        )
    };
    assert_eq!(
        told(Origin::Unsigned),
        "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p>Unsigned package, installed from a local file by the server&#8217;s operator.</p></div><div class=\"hyscribe-grants plugin-permissions\"><p><a href=\"plugin-permissions.php?plugin=hyscribe-test%2Fhyscribe-test.php\">Permissions</a></p></div>"
    );
    assert!(told(Origin::Trusted).starts_with(
        "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p>Signed by a key this site trusts.</p></div>"
    ));
}

/// A kept registry index out of date gives a notice of HyScribe's own.
#[test]
fn a_stale_index_is_told() {
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    let site = Role("x13inactive:administrator");
    let page = |stale| match plugins(&site, &request, (&[installed()], stale), &Args::default()) {
        Some(Answer::Page(page)) => page,
        _ => panic!("no page"),
    };
    let notice = format!("<div class=\"notice notice-warning\"><p>{STALE}</p></div>");
    assert!(page(true).contains(&notice));
    assert!(!page(false).contains(STALE));
}

/// Two plugins of one name get row ids that stay apart, and a plugin
/// without a description, author or links shows none.
#[test]
fn rows_of_bare_plugins() {
    let bare = Plugin {
        file: "bare/bare.php".into(),
        name: "Bare".into(),
        version: String::new(),
        ..Plugin::default()
    };
    let twin = Plugin {
        file: "twin/twin.php".into(),
        ..bare.clone()
    };
    let triplet = Plugin {
        file: "triplet/triplet.php".into(),
        ..bare.clone()
    };
    let site = Role("x13inactive:administrator");
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    let Some(Answer::Page(page)) = plugins(
        &site,
        &request,
        (&[bare, twin, triplet], false),
        &Args::default(),
    ) else {
        panic!("no page");
    };
    assert!(page.contains("id=\"activate-bare\"") && page.contains("id=\"activate-bare-2\""));
    assert!(page.contains("id=\"activate-bare-3\""));
    assert!(page.contains("<div class='plugin-description'><p>&nbsp;</p></div>"));
    assert!(page.contains("<div class='inactive second plugin-version-author-uri'></div>"));
    let author = Plugin {
        author_uri: String::new(),
        ..installed()
    };
    let Some(Answer::Page(page)) = plugins(&site, &request, (&[author], false), &Args::default())
    else {
        panic!("no page");
    };
    assert!(page.contains("Version 0.1.0 | By HyScribe | "));
}

/// Records the plugin row filters' values and arguments, and answers the
/// value it was given.
#[derive(Default)]
struct Watching(std::sync::Mutex<Vec<(String, Value, Vec<Value>)>>);

impl hyscribe_model::hooks::Dispatch for Watching {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("plugin_")
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        let mut seen = self.0.lock().unwrap_or_else(|e| e.into_inner());
        seen.push((hook.into(), value.clone(), args.to_vec()));
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// A row's filters are given the plugin's file, its headers as
/// `$plugin_data` and the list's status; the row meta is a list, the row
/// actions are keyed by their action.
#[test]
fn row_filters_are_given_the_plugin_s_data() {
    let site = Role("x13inactive:administrator");
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    let watching = std::sync::Arc::new(Watching::default());
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = watching.clone();
    let page = hyscribe_model::hooks::scoped(&dispatch, || {
        plugins(&site, &request, (&[installed()], false), &Args::default())
    });
    assert!(matches!(page, Some(Answer::Page(_))));
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let data = Value::Array(
        [
            ("Name", "HyScribe Test"),
            ("PluginURI", "https://hyscribe.com/plugins/hyscribe-test/"),
            ("Version", "0.1.0"),
            (
                "Description",
                "Drives every call of the extension SDK for HyScribe's tests.",
            ),
            ("Author", "HyScribe"),
            ("AuthorURI", "https://hyscribe.com/"),
        ]
        .map(|(key, value)| (Key::String(key.into()), text(value)))
        .to_vec(),
    );
    let seen = watching.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let hooks: Vec<&str> = seen.iter().map(|(hook, _, _)| hook.as_str()).collect();
    assert_eq!(
        hooks,
        [
            "plugin_action_links",
            "plugin_action_links_hyscribe-test/hyscribe-test.php",
            "plugin_row_meta"
        ]
    );
    for (_, _, args) in &seen {
        assert_eq!(args[0], text("hyscribe-test/hyscribe-test.php"));
        assert_eq!(args[1], data);
        assert_eq!(args[2], text("all"));
    }
    let Value::Array(actions) = &seen[0].1 else {
        panic!("not a list");
    };
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].0, Key::String(b"activate".to_vec()));
    let Value::Array(meta) = &seen[2].1 else {
        panic!("not a list");
    };
    let keys: Vec<&Key> = meta.iter().map(|(key, _)| key).collect();
    assert_eq!(keys, [&Key::Int(0), &Key::Int(1), &Key::Int(2)]);
}

/// A filter that hides the list's description column.
struct Hiding;

impl hyscribe_model::hooks::Dispatch for Hiding {
    fn attached(&self, hook: &str) -> bool {
        hook == "hidden_columns"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        let column = Value::String(b"description".to_vec());
        Value::Array(vec![(Key::Int(0), column)])
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// HyScribe's own part of a row stays in sight while its column is hidden.
#[test]
fn permissions_stay_in_sight_without_their_column() {
    let site = Role("x13inactive:administrator");
    let canonical = format!("{SITE}/hs-admin/plugins");
    let request = request(&canonical, "/hs-admin/plugins", &BROWSER);
    let plugin = installed();
    let own = grants(&plugin, false);
    let hiding: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Hiding);
    let page = hyscribe_model::hooks::scoped(&hiding, || {
        plugins(&site, &request, (&[plugin], false), &Args::default())
    });
    let Some(Answer::Page(page)) = page else {
        panic!("no page");
    };
    let (title, column) = page
        .split_once("<td class='column-description desc hidden'>")
        .unwrap();
    let own = own.replace("plugin-permissions.php", "plugin-permissions");
    assert!(title.ends_with(&format!("{own}</th>")), "{title}");
    assert!(!column.contains(&own));
}

/// A theme stopped after its faults is told so, and a user who may not
/// switch themes is offered no link to activate it again.
#[test]
fn a_stopped_theme_says_why() {
    let package = Plugin {
        approved: true,
        disabled: true,
        ..Plugin::default()
    };
    assert_eq!(
        theme_grants("<em>T</em>", &package, None, None),
        "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\"><p><strong>HyScribe stopped running the theme <em>T</em> after repeated faults, and serves the site with Twenty Twenty-Five.</strong> Activate it again to run it.</p></div>"
    );
}

/// A theme with permissions decided says of the others what a plugin's row
/// says, with the link to its screen for who may follow it, and is offered
/// to activate again only once it was stopped.
#[test]
fn a_decided_theme_says_what_is_undecided() {
    let theme = |pending, refused, approved| Plugin {
        decided: true,
        pending,
        refused,
        approved,
        ..installed()
    };
    let shown = |package: &Plugin| theme_grants("T", package, Some("again"), Some("screen"));
    let warned = |said: &str| {
        format!(
            "<div class=\"hyscribe-grants notice notice-warning notice-alt inline\">{said}</div>"
        )
    };
    let settled = |said: &str| {
        format!("<div class=\"hyscribe-grants theme-permissions\"><p>{said}</p></div>")
    };
    let screen = "<a href=\"screen\">Permissions</a>";
    assert_eq!(
        shown(&theme(1, 0, true)),
        warned(
            "<p><strong>1 permission is not decided yet, and withheld until decided.</strong> <a href=\"screen\">Decide its permissions</a></p>"
        )
    );
    assert_eq!(
        shown(&theme(1, 0, false)),
        warned(
            "<p><strong>This theme does not run until its permissions are decided.</strong> <a href=\"screen\">Decide its permissions</a></p>"
        )
    );
    assert_eq!(shown(&theme(0, 0, true)), settled(screen));
    assert_eq!(
        shown(&theme(0, 1, true)),
        settled(&format!("Runs with 1 permission refused. {screen}"))
    );
    assert_eq!(
        theme_grants("T", &theme(0, 2, true), None, None),
        settled("Runs with 2 permissions refused. ")
    );
    let stopped = shown(&Plugin {
        disabled: true,
        ..theme(0, 0, true)
    });
    assert!(
        stopped.contains("<a class=\"button\" href=\"again\">Activate T again</a>"),
        "{stopped}"
    );
    assert!(stopped.ends_with(&settled(screen)), "{stopped}");
    assert_eq!(
        theme_pending("T", &theme(2, 0, true), "screen"),
        warned(
            "<p><strong>The theme T:</strong></p><p>2 permissions are not decided yet: activating it asks you to decide. <a href=\"screen\">Review its permissions</a></p>"
        )
    );
}

/// An installed theme waiting for approval lists what it asks for: its
/// grants, or nothing beyond its code, its sensitive hooks and its limits.
#[test]
fn a_pending_theme_lists_what_it_asks_for() {
    let bare = Plugin {
        grants: Vec::new(),
        sensitive: Vec::new(),
        ..installed()
    };
    let shown = theme_pending("Ipsum", &bare, "u");
    assert!(
        shown.contains("<p>Nothing beyond its own code.</p>"),
        "{shown}"
    );
    assert!(!shown.contains("Security sensitive hooks"), "{shown}");
    let more = Plugin {
        limits: Some((100, 250, 16)),
        ..installed()
    };
    let shown = theme_pending("Ipsum", &more, "u");
    assert!(
        shown.contains("<strong>Security sensitive hooks:</strong> <code>map_meta_cap</code>."),
        "{shown}"
    );
    assert!(
        shown
            .contains("<p>Limits: up to 100 ms a call, 250 ms a request and 16 MiB of memory.</p>"),
        "{shown}"
    );
}

/// Where the site lets its administrators update extensions, an offered
/// version is updated from the row, with the update's own nonce; where it
/// does not, the row names the command.
#[test]
fn an_offered_update_is_made_from_the_row_where_it_may_be() {
    let row = |role: &'static str| {
        let uri = "/hs-admin/plugins";
        let canonical = format!("{SITE}{uri}");
        let request = request(&canonical, uri, &BROWSER);
        let plugin = Plugin {
            update: Some(Update::Offer("0.2.0".into())),
            ..installed()
        };
        let args = Args::parse("").unwrap();
        let Some(Answer::Page(page)) = plugins(&Role(role), &request, (&[plugin], false), &args)
        else {
            panic!("{role}");
        };
        page
    };
    let on = row("x30on:administrator");
    let link = "<a href=\"update?action=upgrade-plugin&amp;plugin=hyscribe-test%2Fhyscribe-test.php&amp;_wpnonce=";
    let tail = on.split_once(link).expect(&on).1;
    assert!(
        tail.contains(
            "\" class=\"update-link\" aria-label=\"Update HyScribe Test now\">update now</a>.</p>"
        ),
        "{tail}"
    );
    assert!(!on.contains("hyscribe plugin update"));
    // Where it may update it may delete: the row's link carries the bulk nonce.
    let delete = "<a href=\"plugins?action=delete-selected&amp;checked";
    let after = on.split_once(delete).expect(&on).1;
    let end = "plugin_status=all&amp;paged=1&amp;s&amp;_wpnonce=%nonce:bulk-plugins%\"";
    assert!(after.contains(end), "{after}");
    assert!(
        after.contains("hyscribe-test%2Fhyscribe-test.php"),
        "{after}"
    );
    let off = row("administrator");
    assert!(!off.contains("update-link"));
    assert!(off.contains(
        "Install it on the server with <code>hyscribe plugin update hyscribe-test</code>."
    ));
    // The nonce is the update's own, of this plugin's file.
    let nonce = tail.split('"').next().unwrap();
    assert_eq!(
        nonce,
        "%nonce:upgrade-plugin_hyscribe-test/hyscribe-test.php%"
    );
}
