// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::{BROWSER, Role, SITE, request};

fn plugin(name: &str, file: &str, author: &str) -> Plugin {
    Plugin {
        name: name.into(),
        file: file.into(),
        author: author.into(),
        ..Plugin::default()
    }
}

/// The page for `plugins`, its referer and error.
fn page(plugins: &[(&Plugin, bool)], referer: Option<&str>, error: Option<&str>) -> String {
    let admin = Role("x30on:administrator");
    let path = "/hs-admin/plugins?action=delete-selected&checked%5B0%5D=a%2Fa.php";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let confirm = Confirm {
        plugins,
        referer,
        error,
    };
    match confirmation(&admin, &request, &confirm) {
        Answer::Page(html) => html,
        _ => panic!("not a page"),
    }
}

/// One plugin, or more, with or without data of their own to delete, as
/// `plugins.php` words it.
#[test]
fn the_confirmation_names_what_goes() {
    let (alpha, beta) = (
        plugin("Alpha", "alpha/alpha.php", "Ann"),
        plugin("Beta <em>x</em>", "beta.php", "Bob <script>"),
    );
    let one = page(&[(&alpha, false)], None, None);
    for part in [
        "<h1>Delete Plugin</h1>",
        "<p>You are about to remove the following plugin:</p>",
        "<li><strong>Alpha</strong> by <em>Ann</em></li>",
        "<p>Are you sure you want to delete these files?</p>",
        "value=\"Yes, delete these files\"",
        "<input type=\"hidden\" name=\"checked[]\" value=\"alpha/alpha.php\" />",
        "<input type=\"hidden\" name=\"verify-delete\" value=\"1\" />",
        "<input type=\"hidden\" name=\"action\" value=\"delete-selected\" />",
        "<input type=\"hidden\" id=\"_wpnonce\" name=\"_wpnonce\" value=\"",
        "<form method=\"post\" action=\"\" style=\"display:inline;\">",
        "name=\"pwd\" id=\"pass\" class=\"regular-text\" autocomplete=\"current-password\"",
        "<title>Plugins &lsaquo;",
    ] {
        assert!(one.contains(part), "{part}\n{one}");
    }
    assert!(!one.contains("notice-error") && !one.contains("delete its data"));
    let many = page(
        &[(&alpha, true), (&beta, false)],
        Some("/hs-admin/plugins?plugin_status=inactive"),
        Some("Plugin could not be deleted due to an error: no"),
    );
    for part in [
        "<h1>Delete Plugins</h1>",
        "<p>You are about to remove the following plugins:</p>",
        "<li><strong>Alpha</strong> by <em>Ann</em> (will also <strong>delete its data</strong>)</li>",
        "<li><strong>Beta <em>x</em></strong> by <em>Bob </em></li>",
        "<p>Are you sure you want to delete these files and data?</p>",
        "value=\"Yes, delete these files and data\"",
        "<input type=\"hidden\" name=\"checked[]\" value=\"beta.php\" />",
        "<form method=\"post\" action=\"/hs-admin/plugins?plugin_status=inactive\" style=\"display:inline;\">",
        "<div class=\"notice error\">Plugin could not be deleted due to an error: no</div><h1>Delete Plugins</h1>",
    ] {
        assert!(many.contains(part), "{part}\n{many}");
    }
}

/// A theme's confirmation names it, escaped, takes the password and goes
/// back to the Themes screen; a wrong password is told above the question.
#[test]
fn the_theme_confirmation_names_the_theme() {
    let admin = Role("x30on:administrator");
    let path = "/hs-admin/themes?action=delete&stylesheet=t&_wpnonce=n";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let page = |error| {
        let theme = ThemeConfirm {
            name: "Tee <i>",
            slug: "t",
            error,
        };
        match theme_confirmation(&admin, &request, &theme) {
            Answer::Page(html) => html,
            _ => panic!("not a page"),
        }
    };
    let plain = page(None);
    for part in [
        "<title>Themes &lsaquo;",
        "<h1>Delete Theme</h1>",
        "<li><strong>Tee &lt;i&gt;</strong></li>",
        "name=\"_wpnonce\" value=\"%nonce:delete-theme_t%\"",
        "name=\"pwd\" id=\"pass\"",
        "value=\"Yes, delete these files\"",
        "value=\"No, return me to the theme list\"",
        "<form method=\"get\" action=\"http://127.0.0.1:8081/hs-admin/themes\"",
    ] {
        assert!(plain.contains(part), "{part}\n{plain}");
    }
    assert!(!plain.contains("notice error"));
    let wrong = page(Some("The password is not yours."));
    assert!(
        wrong.contains(
            "<div class=\"notice error\">The password is not yours.</div><h1>Delete Theme</h1>"
        ),
        "{wrong}"
    );
}
