// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use hyscribe_phpser::remove_query_arg;
use hyscribe_render::date::format_unix;

use super::*;
use crate::admin_bar::Browser;
use crate::page::REMOVABLE;
use crate::tests::{BROWSER, Role, SITE, first_difference, request};

/// The query `reference/settings/golden.sh` asks the `s1referer` page
/// with, slashed as `wp_magic_quotes()` leaves `REQUEST_URI`.
const REFERER_QUERY: &str = "?x=1&y=\\'q\\'";

/// The user agents `reference/settings/golden.sh` sends.
fn agent(variant: &str) -> &'static [u8] {
    match variant {
        "s1android" => b"Mozilla/5.0 (Linux; Android 14) Mobile",
        "s1ios7" => b"Mozilla/5.0 (iPhone; CPU iPhone OS 7_0 like Mac OS X) Mobile",
        "s1ios5" => b"Mozilla/5.0 (iPad; CPU OS 5_1 like Mac OS X) Mobile",
        _ => b"curl",
    }
}

/// Every page of `reference/settings/golden.sh`, the `s1referer` one asked
/// with a query its form's referer field escapes.
#[test]
fn pages_are_php_s() {
    let golden = include_str!("../../tests/golden/settings.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(format!("{}:{}", f[0], f[1]).into_boxed_str());
        // The confirmation link's redirect, on a site with no change pending
        // and with another one.
        let confirmed = f[0] == "s1updated" || f[0] == "s1pending";
        let query = if f[0] == "s1referer" {
            REFERER_QUERY
        } else if confirmed {
            "?admin_email_updated=true"
        } else {
            ""
        };
        let path = format!("/hs-admin/options-{}{query}", f[2]);
        let site = Role(role);
        let browser = Browser {
            user_agent: agent(f[0]),
            mobile_hint: None,
            isolated: false,
        };
        // `wp_admin_canonical_url()` rebuilds the query.
        let canonical = remove_query_arg(&REMOVABLE, format!("{SITE}{path}").as_bytes());
        let canonical = text(&canonical);
        let request = request(&canonical, &path, &browser);
        let screen = match f[2] {
            "general" => Some(general(&site, &request)),
            "writing" => Some(writing(&site, &request)),
            _ => Some(reading(&site, &request)),
        };
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        let (php, ours) = match screen {
            Some(Answer::Page(page)) => (hs_admin_page(&recorded), page),
            Some(Answer::Denied(message)) => {
                let page = crate::die::page(true, "HyScribe &rsaquo; Error", message);
                (
                    recorded,
                    format!("403\t{}", String::from_utf8(page).unwrap()),
                )
            }
            _ => panic!("{role}: no page"),
        };
        if ours != php {
            failures.push(format!(
                "{role} {}: {}",
                f[2],
                first_difference(&php, &ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A static homepage with neither page chosen is saved as the latest posts.
#[test]
fn reading_corrects_the_front_page() {
    let browser = Browser::default();
    let show = |variant: &'static str| {
        let site = Role(variant);
        let path = "/hs-admin/options-reading";
        let Answer::Page(page) = reading(&site, &request(SITE, path, &browser)) else {
            panic!("no page for {variant}");
        };
        (reset_front(&site), page)
    };
    let (reset, page) = show("s1unset:administrator");
    assert!(reset);
    assert_eq!(page, show("administrator").1);
    let (reset, hidden) = show("s1hidden:administrator");
    assert!(reset);
    assert_eq!(show("s1nopages:administrator"), (false, hidden));
    let (reset, fixed) = show("s1static:administrator");
    assert!(!reset);
    assert_ne!(fixed, page);
    let (reset, posts_page) = show("s1posts:administrator");
    assert!(!reset);
    assert_ne!(posts_page, page);
    assert_eq!(show("s1gone:administrator"), show("s1hidden:administrator"));
}

/// The General screen with each Site Icon of `reference/settings/icon-golden.sh`:
/// the classes and alternative texts follow whether an icon is found and
/// `site_icon`, which an icon not found leaves set.
#[test]
fn site_icons_are_php_s() {
    let golden = include_str!("../../tests/golden/settings-icon.tsv");
    let browser = Browser::default();
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(format!("{}:{}", f[0], f[1]).into_boxed_str());
        let path = format!("/hs-admin/options-{}", f[2]);
        let canonical = format!("{SITE}{path}");
        let Answer::Page(ours) = general(&Role(role), &request(&canonical, &path, &browser)) else {
            panic!("{role}: no page");
        };
        let php = hs_admin_page(&String::from_utf8(unhex(f[3])).unwrap());
        if ours != php {
            failures.push(format!("{role}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(golden.lines().count(), 7);
}

/// Without `WP_HOME` and `WP_SITEURL` the addresses can be changed, and
/// the site address is explained.
#[test]
fn addresses_without_constants_can_change() {
    let site = Role("s1undefined:administrator");
    let path = "/hs-admin/options-general";
    let browser = Browser::default();
    let Answer::Page(page) = general(&site, &request(SITE, path, &browser)) else {
        panic!("no page");
    };
    assert!(!page.contains("disabled='disabled'") && !page.contains("code disabled"));
    assert!(page.contains("value=\"http://127.0.0.1:8081\" class=\"regular-text code\" />\n\t<p class=\"description\" id=\"home-description\">\n\t\tEnter the same address here unless you"));
}

/// A zone named in another case, or none PHP knows, tells no transitions,
/// and only a name the list leaves out as spelled shows on its own.
#[test]
fn zones_by_other_names() {
    let site = Role("administrator");
    let info = general::zone_info(&site, "asia/kolkata");
    assert!(info.contains("in standard time.\t<br />\n\t\t</span>"));
    assert_eq!(general::zone_info(&site, "Mars/Base"), "");
    // Sydney's summer time ends on 2027-04-04 at 03:00, 16:00 UTC the day before.
    let sydney = general::zone_info(&site, "Australia/Sydney");
    assert!(sydney.contains("currently in daylight saving time."));
    assert!(sydney.contains(" Standard time begins on: <code>April 3, 2027 4:00 pm</code>."));
    assert!(
        general::zone_choice("Asia/Calcutta")
            .starts_with("<option selected=\"selected\" value=\"Asia/Calcutta\"")
    );
    assert!(general::zone_choice("asia/calcutta").starts_with("<optgroup label=\"Africa\""));
    assert!(!general::zone_choice("asia/calcutta").contains("selected"));
}

/// The Formatting options are for sites installed before database 32453.
#[test]
fn formatting_is_for_old_sites() {
    assert_eq!(writing::formatting(&Role("s1db:administrator")), "");
    assert_ne!(writing::formatting(&Role("s1writing:administrator")), "");
}

/// The `settings_errors` transient the save of an `o5` variant kept, as
/// the write oracle's goldens record them.
pub(crate) fn kept_errors(variant: &str) -> Option<Vec<u8>> {
    let error = |setting: &str, code: &str, message: &str, kind: &str| {
        let field = |name: &str, value: &str| {
            let key = Key::String(name.as_bytes().to_vec());
            (key, Value::String(value.as_bytes().to_vec()))
        };
        Value::Array(vec![
            field("setting", setting),
            field("code", code),
            field("message", message),
            field("type", kind),
        ])
    };
    let saved = |message| error("general", "settings_updated", message, "success");
    let errors = match variant {
        "o5saved" | "o5expired" | "o5now" => vec![saved("Settings saved.")],
        "o5failed" => vec![error(
            "general",
            "settings_updated",
            "Settings save failed.",
            "error",
        )],
        "o5permalink" | "o5random" | "o5randomempty" | "o5randompage" => {
            vec![saved("Permalink structure updated.")]
        }
        "o5email" => vec![
            error(
                "general",
                "settings_updated",
                "The timezone you have entered is not valid. Please select a valid timezone.",
                "error",
            ),
            error(
                "new_admin_email",
                "invalid_new_admin_email",
                "The email address entered did not appear to be a valid email address. Please enter a valid email address.",
                "error",
            ),
        ],
        "o5structure" => vec![error(
            "permalink_structure",
            "invalid_permalink_structure",
            "A structure tag is required when using custom permalinks. <a href=\"https://wordpress.org/documentation/article/customize-permalinks/#choosing-your-permalink-structure\">Learn more</a>",
            "error",
        )],
        "o5kinds" => vec![
            error("a", "one", "Updated.", "updated"),
            error("a", "two", "Told.", "info"),
            error("a", "three", "Other.", "other"),
        ],
        "o5bad" => return Some(b"x".to_vec()),
        _ => return None,
    };
    let list = errors.into_iter().enumerate();
    let list = list.map(|(i, error)| (Key::Int(i as i64), error)).collect();
    Some(hyscribe_phpser::encode(&Value::Array(list)))
}

/// The screens `reference/admin-saves/golden.sh` recorded after each save,
/// with the notices the save kept, which an expired transient no longer shows.
#[test]
fn pages_after_saves_are_php_s() {
    let golden = include_str!("../../tests/golden/admin-saves-after.tsv");
    let mut failures = Vec::new();
    let mut pages = 0;
    for line in golden.lines().filter(|line| line.starts_with("options-")) {
        let [case, "200", page] = line.split('\t').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        pages += 1;
        let (variant, screen, query) = match case {
            "options-adminhash-bad" => ("default", "general", "?updated=false"),
            "options-dismiss" => ("default", "general", "?updated=true"),
            "options-adminhash-good" => (
                "default",
                "general",
                "?updated=true&admin_email_updated=true",
            ),
            "options-general-email" => ("o5email", "general", "?settings-updated=true"),
            "options-privacy" => ("o5failed", "privacy", "?settings-updated=true"),
            // `show_on_front` other than page is saved as posts.
            "options-reading-other" => ("o5saved", "reading", "?settings-updated=true"),
            "options-permalink" => ("o5permalink", "permalink", "?settings-updated=true"),
            "options-permalink-error" => ("o5structure", "permalink", "?settings-updated=true"),
            "options-permalink-random" => ("o5random", "permalink", "?settings-updated=true"),
            "options-permalink-random-empty" => {
                ("o5randomempty", "permalink", "?settings-updated=true")
            }
            "options-permalink-random-page" => {
                ("o5randompage", "permalink", "?settings-updated=true")
            }
            other => (
                "o5saved",
                other.trim_start_matches("options-"),
                "?settings-updated=true",
            ),
        };
        let role: &'static str = Box::leak(format!("{variant}:administrator").into_boxed_str());
        let path = format!("/hs-admin/options-{screen}{query}");
        let canonical = remove_query_arg(&REMOVABLE, format!("{SITE}{path}").as_bytes());
        let canonical = text(&canonical);
        let request = request(&canonical, &path, &BROWSER);
        let site = Role(role);
        let ours = match screen {
            "general" => Some(general(&site, &request)),
            "writing" => Some(writing(&site, &request)),
            "reading" => Some(reading(&site, &request)),
            "discussion" => Some(crate::settings_more::discussion(&site, &request)),
            "media" => Some(crate::settings_more::media(&site, &request)),
            "permalink" => Some(crate::settings_more::permalink(&site, &request)),
            _ => Some(crate::settings_more::privacy(&site, &request)),
        };
        let Some(Answer::Page(ours)) = ours else {
            panic!("{case}: no page");
        };
        let now = 1_794_500_000;
        let php = hs_admin_page(&String::from_utf8(unhex(page)).unwrap())
            .replace("%ymd%", &format_unix("Y/m/d", now, Zone::Utc))
            .replace("%ym%", &format_unix("Y/m", now, Zone::Utc));
        if ours != php {
            failures.push(format!("{case}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 16);
    let site = Role("o5expired:administrator");
    let path = "/hs-admin/options-writing?settings-updated=true";
    let Answer::Page(page) = writing(&site, &request(SITE, path, &BROWSER)) else {
        panic!("no page");
    };
    assert!(!page.contains("settings-error"));
}

/// `settings_errors()` gives `updated` notices the success class and other
/// core types their `notice-` class, and prints nothing of a transient that
/// is not a list.
#[test]
fn kept_notices_by_type() {
    let page = |variant: &'static str| {
        let site = Role(variant);
        let path = "/hs-admin/options-writing?settings-updated=1";
        let Answer::Page(page) = writing(&site, &request(SITE, path, &BROWSER)) else {
            panic!("no page");
        };
        page
    };
    let kinds = page("o5kinds:administrator");
    for notice in [
        "<div class=\"notice notice-success is-dismissible settings-error\" id=\"setting-error-one\">",
        "<div class=\"notice notice-info is-dismissible settings-error\" id=\"setting-error-two\">",
        "<div class=\"notice is-dismissible settings-error other\" id=\"setting-error-three\">",
    ] {
        assert!(kinds.contains(notice), "{notice}");
    }
    assert!(!page("o5bad:administrator").contains("settings-error"));
    // A transient expires only after its timeout.
    assert!(page("o5now:administrator").contains("Settings saved."));
    let site = Role("o5saved:administrator");
    let uri = "/hs-admin/admin?page=shop&settings-updated=true";
    assert_eq!(saved_errors(&site, uri).len(), 1);
    assert!(saved_errors(&site, "/hs-admin/admin?page=shop").is_empty());
}

/// An extension's `add_settings_error()` entries print as `settings_errors()`
/// prints them: each its type's class and the code in its `id`.
#[test]
fn an_extension_s_settings_errors_are_notices() {
    assert_eq!(extension_notices(&[]), "");
    let entry = |code: &str, message: &str, kind: &str| {
        (
            "ext".to_string(),
            code.to_string(),
            message.to_string(),
            kind.to_string(),
        )
    };
    let notices = extension_notices(&[
        entry("ext_saved", "Saved.", "success"),
        entry("ext_odd", "Odd.", "updated"),
        entry("ext_other", "Other.", "custom kind"),
    ]);
    let one = "<div class=\"notice notice-success is-dismissible settings-error\" id=\"setting-error-ext_saved\"><p><strong>Saved.</strong></p></div>";
    let two = "<div class=\"notice notice-success is-dismissible settings-error\" id=\"setting-error-ext_odd\"><p><strong>Odd.</strong></p></div>";
    let three = "<div class=\"notice is-dismissible settings-error custom kind\" id=\"setting-error-ext_other\"><p><strong>Other.</strong></p></div>";
    assert_eq!(notices, format!("{one}{two}{three}"));
}
