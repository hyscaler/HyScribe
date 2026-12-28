// SPDX-License-Identifier: AGPL-3.0-or-later

//! The hooks of a user's screens and checks as the test extension uses them
//! in its `user-hooks` states, against PHP's
//! (`reference/user-hooks/golden.sh`): `login_message`, `personal_options`,
//! `wp_meta`, `removable_query_args`, `clear_auth_cookie`, `user_has_cap`.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::header;
use hyscribe_config::{Database, LoginLimits};

use super::duplicates::logged_in;
use super::headers::{active_with, hooks};
use super::*;
use crate::Site;
use crate::admin::tests::{SAVES, nonce_of, page_of};

const GOLDEN: &str = include_str!("../../../../../tests/golden/user-hooks.tsv");

/// The site over the oracle's users and content, and each user's cookies.
async fn opened(
    dir: &Path,
) -> (
    Arc<Site>,
    BTreeMap<&'static str, String>,
    tempfile::TempDir,
    Database,
) {
    // The `on:` states add their callback as a filter.
    let manifest = MANIFEST.replacen("filters = [", "filters = [\"clear_auth_cookie\", ", 1);
    let (site, _, plugins, config) = active_with(dir, false, &manifest).await;
    for sql in [
        include_str!("../../../../../../../reference/rest/users.sql"),
        include_str!("../../../../../../../reference/user-hooks/content.sql"),
    ] {
        raw_sql(&config, sql).await;
    }
    hyscribe_db::cache::flush(&config);
    let limits = LoginLimits {
        address: 1000,
        account: 1000,
        ..LoginLimits::default()
    };
    let site = Arc::try_unwrap(site).ok().unwrap();
    let site = Arc::new(site.with_login_limits(limits));
    let mut jars = BTreeMap::from([("-", String::new())]);
    for who in ["administrator", "editor", "author", "subscriber"] {
        let login = if who == "administrator" { "admin" } else { who };
        jars.insert(who, logged_in(&site, login).await);
    }
    (site, jars, plugins, config)
}

/// `ext_hooks` set to `state`, and nothing recorded yet.
async fn state(config: &Database, state: &str) {
    raw_sql(
        config,
        "DELETE FROM wp_options WHERE option_name = 'ext_ran'",
    )
    .await;
    hyscribe_db::cache::flush(config);
    hooks(config, state).await;
}

/// The hooks the extension's actions recorded, in order.
async fn ran(config: &Database) -> String {
    let sql = "SELECT option_value FROM wp_options WHERE option_name = 'ext_ran'";
    let mut rows = rows_of(config, sql).await;
    rows.pop()
        .and_then(|mut row| row.remove(0))
        .unwrap_or_default()
}

/// A page of PHP's with hs-admin's addresses, and the login logo's words.
fn ours(php: &str) -> String {
    php.replace("/wp-admin/", "/hs-admin/")
        .replace("/hs-admin/index.php", "/hs-admin/index")
        .replace("/hs-admin/edit.php", "/hs-admin/edit")
        .replace("/hs-admin/upload.php", "/hs-admin/upload")
        .replace("/hs-admin/profile.php", "/hs-admin/profile")
        .replace("/hs-admin/user-edit.php", "/hs-admin/user-edit")
        .replace("/wp-login.php", "/hs-login")
        .replace(
            "<a href=\"https://wordpress.org/\">Powered by WordPress</a>",
            "<a href=\"http://127.0.0.1:8081/\">HyScribe</a>",
        )
}

/// A profile of PHP's without the language field, which the oracle has for
/// who may install languages and HyScribe for nobody.
fn without_language(php: &str) -> String {
    let start = "\t\t\t\t\t<tr class=\"user-language-wrap\">";
    let Some((before, rest)) = php.split_once(start) else {
        return php.to_string();
    };
    let after = rest.split_once("</tr>\n\t\t\t\t\t").unwrap().1;
    format!("{before}{after}")
}

/// Every page of `pages.list` from its start to its end.
#[tokio::test(flavor = "multi_thread")]
async fn a_user_s_screens_fire_their_hooks_as_in_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, jars, _plugins, config) = opened(dir.path()).await;
    let mut differ = Vec::new();
    let mut seen = 0;
    let mut on = "";
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let &["page", name, hooks, who, path, start, end, php] = &fields[..] else {
            continue;
        };
        if hooks != on {
            state(&config, hooks).await;
            on = hooks;
        }
        let page = page_of(live(&site, &ours(path), &jars[who]).await).await;
        let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
        // The front end links `wp-login.php`, which HyScribe redirects.
        let php = if path.starts_with("/?") {
            php
        } else {
            without_language(&ours(&php))
        };
        let shown = page.split_once(start).map_or(String::new(), |(_, rest)| {
            let text = rest.split_once(end).map_or(rest, |(text, _)| text);
            format!("{start}{text}")
        });
        if shown != php {
            differ.push(format!("{name}\n  php:  {php:?}\n  ours: {shown:?}"));
        }
        seen += 1;
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert_eq!(seen, 23);
    // An argument no callback names is none the list knows, one or two.
    state(&config, "off").await;
    for query in ["ext_note=2", "ext_note=2&ext_more=3"] {
        let uri = format!("/hs-admin/edit?{query}");
        let answer = live(&site, &uri, &jars["administrator"]).await;
        assert_eq!(answer.status(), 501, "{query}");
    }
}

/// What each user may, as the extension asks while it is running: its answer
/// gives and takes its own capabilities, and the rest it answered, core's
/// `manage_options`, `read` and `administrator`, stays as it was.
#[tokio::test(flavor = "multi_thread")]
async fn user_has_cap_gives_its_own_capabilities_as_in_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, jars, _plugins, config) = opened(dir.path()).await;
    let asked = "ext_lent,ext_open,ext_cap,edit_posts,manage_options";
    let may = async |who: &str, id: &str, caps: &str| {
        let form = format!("action=ext_may&id={id}&caps={caps}");
        page_of(posted(&site, "/hs-admin/admin-ajax", &jars[who], form).await).await
    };
    let mut seen = 0;
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let &["may", on, who, id, php] = &fields[..] else {
            continue;
        };
        state(&config, on).await;
        assert_eq!(may(who, id, asked).await, php, "{on} {who} {id}");
        seen += 1;
    }
    assert_eq!(seen, 16);
    state(&config, "user-hooks").await;
    let kept = r#"{"read":true,"administrator":false,"edit_users":false}"#;
    let caps = "read,administrator,edit_users";
    assert_eq!(may("subscriber", "7", caps).await, kept);
}

/// `clear_auth_cookie` before a screen that asks to log in again and before
/// `wp_logout`; a callback that traps or never ends keeps nobody logged in.
#[tokio::test(flavor = "multi_thread")]
async fn clear_auth_cookie_fires_as_in_php() {
    let _saves = SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, jars, _plugins, config) = opened(dir.path()).await;
    let cleared = |answer: &axum::response::Response| {
        let cookies = answer.headers().get_all(header::SET_COOKIE).iter();
        let cookies = cookies.filter(|c| c.to_str().unwrap().contains("Max-Age=0"));
        cookies.count()
    };
    let logout = async |jar: &str, id: u64| {
        let nonce = nonce_of(&site, jar, id, "log-out").await;
        live(
            &site,
            &format!("/hs-login?action=logout&_wpnonce={nonce}"),
            jar,
        )
        .await
    };
    let mut seen = 0;
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let &["ran", case, php] = &fields[..] else {
            continue;
        };
        state(&config, "user-hooks").await;
        let answer = match case {
            "reauth" => live(&site, "/hs-login?reauth=1", &jars["administrator"]).await,
            "login" => live(&site, "/hs-login", "").await,
            _ => logout(&jars["administrator"], 1).await,
        };
        assert_eq!(cleared(&answer) > 0, case != "login", "{case}");
        assert_eq!(ran(&config).await, php, "{case}");
        seen += 1;
    }
    assert_eq!(seen, 3);
    for (callback, who, id) in [("trap", "editor", 701), ("spin", "author", 702)] {
        state(&config, &format!("on:{callback}:clear_auth_cookie")).await;
        let answer = logout(&jars[who], id).await;
        assert_eq!(answer.status(), 302, "{who}");
        assert!(cleared(&answer) > 0, "{who}");
        let again = live(&site, "/hs-admin/profile", &jars[who]).await;
        assert_eq!(again.status(), 302, "{who} is logged out");
    }
}
