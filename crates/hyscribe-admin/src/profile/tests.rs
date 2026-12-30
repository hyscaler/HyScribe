// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{addslashes, parse_str};
use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::admin_bar::Browser;
use crate::page::REMOVABLE;
use crate::tests::{BROWSER, Role, SITE, first_difference, fragments, request_at};

const CHROME: &[u8] = b"Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/137.0.0.0 Safari/537.36";
const CHROME136: &[u8] = b"Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/136.0.0.0 Safari/537.36";

/// Every page of `reference/profile/golden.sh`.
#[test]
fn pages_are_php_s() {
    let golden = include_str!("../../tests/golden/profile.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let variant = match f[0] {
            "default" | "noavatars" => f[0].to_string(),
            other => format!("p{other}"),
        };
        let role: &'static str = Box::leak(format!("{variant}:{}", f[1]).into_boxed_str());
        let path = "/hs-admin/profile";
        // The `localhost` variants ask for the site by that name; the
        // `chrome` ones as Chromium 137 and 136 do.
        let site = if f[0].starts_with("localhost") {
            "http://localhost:8081".to_string()
        } else {
            Role(role).site()
        };
        let canonical = format!("{site}{path}");
        let agent: &[u8] = match f[0] {
            variant if variant.ends_with("chrome136") => CHROME136,
            variant if variant.ends_with("chrome") => CHROME,
            _ => BROWSER.user_agent,
        };
        let browser = Browser {
            user_agent: agent,
            ..BROWSER
        };
        let request = request_at(&site, &canonical, path, &browser);
        let ours = profile(&Role(role), &EditArgs::default(), &request).unwrap();
        let recorded = String::from_utf8(unhex(f[2])).unwrap();
        let Answer::Page(ours) = ours else {
            panic!("{role}: no page");
        };
        let php = hs_admin_page(&recorded);
        if ours != php {
            failures.push(format!("{role}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Every page of `reference/user-edit/golden.sh`: a refusal is its status
/// and `wp_die()`'s page.
#[test]
fn edit_and_add_pages_are_php_s() {
    let golden = include_str!("../../tests/golden/user-edit.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(format!("{}:{}", f[0], f[2]).into_boxed_str());
        // The request under hs-admin's URLs, slashed as `wp_magic_quotes()`
        // does.
        let path = hs_admin_page(&format!("/wp-admin/{}", f[1]));
        let path = String::from_utf8(addslashes(path.as_bytes())).unwrap();
        let site = Role(role).site();
        let canonical = remove_query_arg(&REMOVABLE, format!("{site}{path}").as_bytes());
        let canonical = String::from_utf8(canonical).unwrap();
        let request = request_at(&site, &canonical, &path, &BROWSER);
        let query = hs_admin_page(f[1].split_once('?').map_or("", |(_, query)| query));
        let mut args = EditArgs::default();
        let mut update = None;
        for (key, value) in parse_str(query.as_bytes()).as_array().unwrap() {
            let value = Some(String::from_utf8(value.to_php_string()).unwrap());
            match key.to_php_string().as_slice() {
                b"user_id" => args.user_id = value,
                b"update" => update = value,
                _ => args.referer = value,
            }
        }
        let ours = if f[1].starts_with("user-new.php") {
            let user_id = args.user_id.as_deref();
            crate::user_new::user_new(&Role(role), (update.as_deref(), user_id), &request, None)
        } else if f[1].starts_with("profile.php") {
            profile(&Role(role), &args, &request).unwrap()
        } else {
            user_edit(&Role(role), &args, &request).unwrap()
        };
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        let die = |status: u16, message: &str| {
            let page = crate::die::page(true, "HyScribe &rsaquo; Error", message);
            format!("{status}\t{}", String::from_utf8(page).unwrap())
        };
        let (php, ours) = match ours {
            Answer::Page(page) => (hs_admin_page(&recorded), page),
            Answer::Again(_) | Answer::PrivacySaved(_) => {
                unreachable!("no golden row here is a refused save")
            }
            Answer::Forbidden(_) => unreachable!("only the Customizer refuses so"),
            Answer::Denied(message) => (recorded, die(403, message)),
            Answer::Died(message) | Answer::Missing(message) | Answer::Conflict(message) => {
                (recorded, die(500, message))
            }
            Answer::Redirect(to) | Answer::DiedRedirecting(to, _) => (recorded, to),
        };
        if ours != php {
            failures.push(format!(
                "{role} {}: {}",
                f[1],
                first_difference(&php, &ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A display name with markup, escaped as WordPress 7.1.4 escapes it, by the
/// fragments of `reference/user-edit/golden.sh`'s `user-edit-escape.tsv`.
#[test]
fn display_names_are_escaped_as_php_escapes_them() {
    let golden = include_str!("../../tests/golden/user-edit-escape.tsv");
    let f: Vec<&str> = golden.trim_end().split('\t').collect();
    assert_eq!(
        f[..3],
        ["u3x22", "user-edit.php?user_id=601", "administrator"]
    );
    let role = Role("u3x22:administrator");
    let path = "/hs-admin/user-edit?user_id=601";
    let (site, canonical) = (role.site(), format!("{SITE}{path}"));
    let request = request_at(&site, &canonical, path, &BROWSER);
    let args = EditArgs {
        user_id: Some("601".into()),
        ..EditArgs::default()
    };
    let Answer::Page(page) = user_edit(&role, &args, &request).unwrap() else {
        panic!("no page");
    };
    let ours = fragments(
        &page,
        &[
            ("<select name=\"display_name\"", "</select>"),
            ("<tr class=\"user-sessions-wrap", "</tr>"),
        ],
    );
    assert!(ours.contains("Log Ed &lt;b&gt;Itor&lt;/b&gt; &amp; &quot;co&quot; out"));
    let php = hs_admin_page(&String::from_utf8(unhex(f[3])).unwrap());
    assert!(ours == php, "{}", first_difference(&php, &ours));
}

/// A pending change shows unless it is to the current address, an address
/// missing or of another type shown as PHP casts it.
#[test]
fn pending_changes_show_as_php_s() {
    let site = Role("administrator");
    let current = b"admin@default-install.test";
    let notice = |stored: &[u8]| pending_email(&site, stored, current);
    assert!(
        notice(b"").is_empty() && notice(b"a:0:{}").is_empty() && notice(b"s:1:\"x\";").is_empty()
    );
    assert_eq!(
        notice(b"a:1:{s:8:\"newemail\";s:26:\"admin@default-install.test\";}"),
        ""
    );
    assert!(notice(b"a:1:{s:4:\"hash\";s:1:\"x\";}").contains("<code></code>"));
    assert!(notice(b"a:1:{s:8:\"newemail\";i:5;}").contains("<code>5</code>"));
}

/// The toolbar shows on the site when unset or `true` only.
#[test]
fn the_toolbar_preference_is_php_s() {
    assert!(admin_bar_pref(None) && admin_bar_pref(Some(b"true")));
    assert!(
        !admin_bar_pref(Some(b""))
            && !admin_bar_pref(Some(b"1"))
            && !admin_bar_pref(Some(b"false"))
    );
}

/// Both orders of the names are offered only with a first and a last name.
#[test]
fn display_names_need_both_names_for_both_orders() {
    let user = User {
        login: b"ann".to_vec(),
        display_name: b"ann".to_vec(),
        first_name: b"Ann".to_vec(),
        ..User::default()
    };
    let options = display_options(&user, "ann");
    assert!(options.contains(">Ann</option>") && !options.contains("Ann </option>"));
    assert_eq!(options.matches("<option").count(), 2);
    let last_only = User {
        first_name: Vec::new(),
        last_name: b"Lee".to_vec(),
        ..user
    };
    let options = display_options(&last_only, "ann");
    assert!(options.contains(">Lee</option>") && !options.contains(">Ann</option>"));
}

/// A display name none of the choices gives comes first, chosen.
#[test]
fn another_display_name_comes_first() {
    let user = User {
        login: b"ann".to_vec(),
        display_name: b"The Ann".to_vec(),
        ..User::default()
    };
    let options = display_options(&user, "ann");
    assert!(
        options
            .trim_start()
            .starts_with("<option  selected='selected'>The Ann</option>")
    );
}

/// Capabilities that do not unserialize to an array list none.
#[test]
fn unreadable_capabilities_list_none() {
    assert_eq!(additional_caps(b"", &[]), "");
    assert_eq!(additional_caps(b"s:1:\"x\";", &[]), "");
}

/// Passwords PHP would write back, or warn of, are not ported; the others
/// are read as stored.
#[test]
fn application_passwords_are_read_as_php_s() {
    let items = |stored: &[u8]| apps::items(Some(stored.to_vec()));
    assert!(apps::items(None).unwrap().is_empty());
    assert!(items(b"s:3:\"abc\";").unwrap().is_empty());
    assert!(items(b"a:0:{}").unwrap().is_empty());
    let one =
        |entries: &[&str]| format!("a:1:{{i:0;a:{}:{{{}}}}}", entries.len(), entries.concat());
    let (name, uuid) = ("s:4:\"name\";s:1:\"n\";", "s:4:\"uuid\";s:1:\"u\";");
    let (created, used) = ("s:7:\"created\";i:5;", "s:9:\"last_used\";N;");
    let (ip, no_ip) = ("s:7:\"last_ip\";s:1:\"x\";", "s:7:\"last_ip\";N;");
    for stored in [
        one(&[name, uuid, created, used, ip]),
        one(&[name, uuid, created, used, no_ip]),
    ] {
        assert_eq!(items(stored.as_bytes()).unwrap().len(), 1);
    }
    for stored in [
        // No uuid: PHP makes one and writes the passwords back.
        one(&[name, created, used, ip]),
        // No name, a name that is no string, a time or an address of
        // another type, an item that is no array.
        one(&[uuid, created, used, ip]),
        one(&["s:4:\"name\";i:1;", uuid, created, used, ip]),
        one(&[name, uuid, "s:7:\"created\";s:1:\"5\";", used, ip]),
        one(&[name, uuid, created, "s:9:\"last_used\";d:1;", ip]),
        one(&[name, uuid, created, used, "s:7:\"last_ip\";i:5;"]),
        // No creation time, no address.
        one(&[name, uuid, used, ip]),
        one(&[name, uuid, created, used]),
        "a:1:{i:0;s:1:\"x\";}".to_string(),
    ] {
        assert!(items(stored.as_bytes()).is_none(), "{stored}");
    }
}

/// Over HTTPS a profile with passwords PHP would repair is not ported, over
/// HTTP the list is not read.
#[test]
fn a_profile_with_passwords_to_repair_is_not_ported() {
    let path = "/hs-admin/profile";
    let site = Role("psslnouuid:administrator").site();
    let canonical = format!("{site}{path}");
    let request = request_at(&site, &canonical, path, &BROWSER);
    let ours = profile(
        &Role("psslnouuid:administrator"),
        &EditArgs::default(),
        &request,
    );
    assert_eq!(ours, None);
    let args = EditArgs {
        user_id: Some("1".into()),
        ..EditArgs::default()
    };
    let ours = user_edit(&Role("psslnouuid:administrator"), &args, &request);
    assert_eq!(ours, None);
    let site = SITE;
    let canonical = format!("{site}{path}");
    let request = request_at(site, &canonical, path, &BROWSER);
    let plain = Role("pnouuid:administrator");
    assert!(profile(&plain, &EditArgs::default(), &request).is_some());
}

/// A form shown again after a refused save needs the profile to be
/// showable: not over HTTPS with passwords PHP would repair.
#[test]
fn the_form_of_passwords_to_repair_is_not_shown_again() {
    assert!(!form_renders(&Role("psslnouuid:administrator"), 1));
    assert!(form_renders(&Role("pnouuid:administrator"), 1));
    assert!(form_renders(&Role("psslnouuid:administrator"), 2));
}

/// Edit User's toolbar offers View User only while author archives are on.
#[test]
fn view_user_needs_author_archives() {
    let page = |role: &'static str| {
        let site = Role(role).site();
        let path = "/hs-admin/user-edit?user_id=601";
        let canonical = format!("{site}{path}");
        let request = request_at(&site, &canonical, path, &BROWSER);
        let args = EditArgs {
            user_id: Some("601".into()),
            ..EditArgs::default()
        };
        let Some(Answer::Page(page)) = user_edit(&Role(role), &args, &request) else {
            panic!("no page");
        };
        page
    };
    assert!(page("u3:administrator").contains("View User"));
    assert!(!page("u3noarchives:administrator").contains("View User"));
}

/// `personal_options` prints a row at the end of the Personal Options table,
/// told the user as its ID.
#[test]
fn personal_options_print_in_their_table() {
    let role = Role("u3:administrator");
    let site = role.site();
    let path = "/hs-admin/user-edit?user_id=601";
    let canonical = format!("{site}{path}");
    let request = request_at(&site, &canonical, path, &BROWSER);
    let args = EditArgs {
        user_id: Some("601".into()),
        ..EditArgs::default()
    };
    let row = "<tr><td>Ext</td></tr>";
    let page = |prints: &[(&str, &str)]| {
        let run = || user_edit(&role, &args, &request);
        let (answer, fired) = hyscribe_testkit::hooks::recorded_printing(&[], prints, run);
        let Some(Answer::Page(page)) = answer else {
            panic!("no page");
        };
        (page, fired)
    };
    let (plain, _) = page(&[]);
    let (shown, fired) = page(&[("personal_options", row)]);
    assert_eq!(shown.replacen(row, "", 1), plain);
    let (_, after) = shown.split_once(row).unwrap();
    assert!(after.starts_with("\n\t\t\t\t</table>\n\t\t\t\t\n\t\t\t\t<h2>Name</h2>"));
    let told: Vec<_> = fired.iter().filter(|f| f.0 == "personal_options").collect();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].2, [Value::Int(601)]);
}

/// `show_user_profile` and `edit_user_profile` print where `user-edit.php`
/// fires them, after the application passwords and before the additional
/// capabilities; the page is otherwise the recorded one. One's own profile
/// is `show_user_profile` from either screen.
#[test]
fn the_profile_hooks_print_after_the_application_passwords() {
    let role = Role("u3:administrator");
    let site = role.site();
    let page = |path: &str, user: &str, own: bool, prints: &[(&str, &str)]| {
        let canonical = format!("{site}{path}");
        let request = request_at(&site, &canonical, path, &BROWSER);
        let args = EditArgs {
            user_id: Some(user.into()),
            ..EditArgs::default()
        };
        let (answer, fired) = hyscribe_testkit::hooks::recorded_printing(&[], prints, || {
            if own {
                profile(&role, &args, &request)
            } else {
                user_edit(&role, &args, &request)
            }
        });
        let Some(Answer::Page(page)) = answer else {
            panic!("no page");
        };
        (page, fired)
    };
    for (path, user, own, hook, id) in [
        ("/hs-admin/profile", "1", true, "show_user_profile", 1),
        (
            "/hs-admin/user-edit?user_id=1",
            "1",
            false,
            "show_user_profile",
            1,
        ),
        (
            "/hs-admin/user-edit?user_id=601",
            "601",
            false,
            "edit_user_profile",
            601,
        ),
    ] {
        let (plain, quiet) = page(path, user, own, &[]);
        let (shown, fired) = page(path, user, own, &[(hook, "<h2>Ext</h2>")]);
        assert_eq!(shown.replacen("<h2>Ext</h2>", "", 1), plain, "{hook}");
        let (before, after) = shown.split_once("<h2>Ext</h2>").unwrap();
        assert!(before.contains("</table>"), "{hook}");
        assert!(after.contains("name=\"action\" value=\"update\""), "{hook}");
        assert!(before.ends_with("\n\t\t\t\t\t"), "{hook}");
        assert!(after.starts_with("\n\t\t\t\t\t\n\t\t\t\t"), "{hook}");
        let args = |fired: &[hyscribe_testkit::hooks::Fired]| {
            fired
                .iter()
                .find(|(name, ..)| name == hook)
                .map(|(_, _, args)| args.clone())
        };
        assert_eq!(args(&fired), Some(vec![Value::Int(id)]), "{hook}");
        assert_eq!(args(&quiet), Some(vec![Value::Int(id)]), "{hook}");
        let other = if hook == "show_user_profile" {
            "edit_user_profile"
        } else {
            "show_user_profile"
        };
        assert!(fired.iter().all(|(name, ..)| name != other), "{other}");
    }
}

/// The `wp_http_referer` a form carries, a `wp-admin` path of the posted
/// referer named as hs-admin names its screens (ADR 0008): the file loses its
/// `.php` unless the name is empty or the `.php` is followed by more of a
/// name, a dot or a slash.
#[test]
fn a_posted_wp_admin_referer_names_the_hs_admin_screen() {
    let role = Role("u3x22:administrator");
    let path = "/hs-admin/user-edit?user_id=601";
    let (site, canonical) = (role.site(), format!("{SITE}{path}"));
    let request = request_at(&site, &canonical, path, &BROWSER);
    for referer in [
        "/wp-admin/users.php",
        "/wp-admin/users.php?role=editor",
        "/wp-admin/user-edit.php?x=1",
        "/wp-admin/my_page.php#top",
        "/wp-admin/users",
        "/wp-admin/users?role=editor",
        "/wp-admin/.php",
        "/wp-admin/users.phpx",
        "/wp-admin/users.php.bak",
        "/wp-admin/users.php/extra",
        "/wp-admin/users.php-1",
        "/wp-admin/users.php_1",
        "/wp-admin/users.php9",
        "/other/users.php",
    ] {
        let args = EditArgs {
            user_id: Some("601".into()),
            referer: Some(referer.into()),
            ..EditArgs::default()
        };
        let Answer::Page(page) = user_edit(&role, &args, &request).unwrap() else {
            panic!("{referer}: no page");
        };
        let field = "name=\"wp_http_referer\" value=\"";
        let (_, after) = page.split_once(field).expect(referer);
        let shown = after.split_once('"').unwrap().0;
        assert_eq!(shown, hs_admin_page(referer), "{referer}");
    }
}

/// `user-new.php` prints the errors of a refused save in a notice of
/// paragraphs, as PHP printed them for the same save
/// (`reference/user-form-errors/golden.sh`'s `new-several`).
#[test]
fn a_refused_add_user_shows_its_errors() {
    let golden = include_str!("../../tests/golden/user-form-errors.tsv");
    let row = golden
        .lines()
        .map(|line| line.split('\t').collect::<Vec<&str>>())
        .find(|f| f[0] == "new-several")
        .unwrap();
    let recorded = String::from_utf8(unhex(row[5])).unwrap();
    let marks = [(
        "<div class=\"notice error\">",
        "<div id=\"ajax-response\"></div>",
    )];
    let php = fragments(&recorded, &marks);
    let notice = php.split_once("<div class=\"notice error\">").unwrap().1;
    let notice = notice.split_once("</div>").unwrap().0;
    let messages: Vec<String> = notice
        .split("</p>\n")
        .filter_map(|part| part.strip_prefix("<p>"))
        .map(str::to_string)
        .collect();
    assert_eq!(messages.len(), 4);
    let role = Role("refused:administrator");
    let path = "/hs-admin/user-new";
    let (site, canonical) = (role.site(), format!("{SITE}{path}"));
    let request = request_at(&site, &canonical, path, &BROWSER);
    let post = parse_str(row[2].replace('+', " ").as_bytes());
    let refused = Some((messages.as_slice(), post.as_array().unwrap()));
    let Answer::Page(page) = crate::user_new::user_new(&role, (None, None), &request, refused)
    else {
        panic!("no page");
    };
    assert_eq!(fragments(&page, &marks), php);
}

/// A refused save shows the fields only when the create button sent them;
/// a role left empty is the default one, and the notification box follows
/// what was posted.
#[test]
fn a_refused_add_user_keeps_what_the_button_sent() {
    let role = Role("administrator");
    let path = "/hs-admin/user-new";
    let (site, canonical) = (role.site(), format!("{SITE}{path}"));
    let request = request_at(&site, &canonical, path, &BROWSER);
    let messages = ["Wrong.".to_string()];
    let shown = |body: &str| {
        let post = parse_str(body.as_bytes());
        let refused = Some((&messages[..], post.as_array().unwrap()));
        let Answer::Page(page) = crate::user_new::user_new(&role, (None, None), &request, refused)
        else {
            panic!("no page");
        };
        page
    };
    let notifies = |page: &str| {
        let (_, after) = page.split_once("name=\"send_user_notification\"").unwrap();
        after
            .split_once("/>")
            .unwrap()
            .0
            .contains("checked='checked'")
    };
    let other = shown("user_login=bob&role=editor");
    assert!(other.contains("<p>Wrong.</p>"), "{other}");
    assert!(!other.contains("value=\"bob\""), "{other}");
    assert!(notifies(&other), "{other}");
    let kept = shown("createuser=Add&user_login=bob&role=");
    assert!(kept.contains("value=\"bob\""), "{kept}");
    assert!(!notifies(&kept), "{kept}");
}

/// A refused save is shown again for the user and referer it posted, with
/// its messages in one notice; one that posted no referer has none.
#[test]
fn a_refused_edit_is_shown_for_what_it_posted() {
    let role = Role("u3x22:administrator");
    let path = "/hs-admin/user-edit";
    let (site, canonical) = (role.site(), format!("{SITE}{path}"));
    let request = request_at(&site, &canonical, path, &BROWSER);
    let shown = |refusal: Refusal, user_id: Option<&str>| {
        let args = EditArgs {
            user_id: user_id.map(Into::into),
            refusal: Some(refusal),
            ..EditArgs::default()
        };
        let Answer::Page(page) = user_edit(&role, &args, &request).unwrap() else {
            panic!("no page");
        };
        page
    };
    let refusal = |user_id: Option<&str>, referer: Option<&str>| Refusal {
        user_id: user_id.map(Into::into),
        referer: referer.map(Into::into),
        messages: vec!["First.".into(), "Second.".into()],
    };
    let page = shown(refusal(Some("601"), Some("/wp-admin/users.php")), None);
    assert!(page.contains("<p>First.</p>\n<p>Second.</p>"), "{page}");
    assert!(
        page.contains("name=\"user_id\" id=\"user_id\" value=\"601\""),
        "{page}"
    );
    assert!(
        page.contains("name=\"wp_http_referer\" value=\"/hs-admin/users\""),
        "{page}"
    );
    let page = shown(refusal(Some("601"), None), Some("1"));
    assert!(
        page.contains("name=\"user_id\" id=\"user_id\" value=\"601\""),
        "{page}"
    );
    assert!(!page.contains("name=\"wp_http_referer\""), "{page}");
}

fn page_of_601(role: &'static str) -> String {
    let site = Role(role).site();
    let path = "/hs-admin/user-edit?user_id=601";
    let canonical = format!("{site}{path}");
    let request = request_at(&site, &canonical, path, &BROWSER);
    let args = EditArgs {
        user_id: Some("601".into()),
        ..EditArgs::default()
    };
    let Some(Answer::Page(page)) = user_edit(&Role(role), &args, &request) else {
        panic!("no page");
    };
    page
}

/// Edit User offers the switch beside Add User to who may make it.
#[test]
fn edit_user_offers_a_switch() {
    let link = "\t\t<a href=\"https://to.test/?a&amp;user_id=601\" class=\"page-title-action\">Switch To</a>\n";
    let offered = page_of_601("u3switching:administrator");
    assert!(offered.contains(link), "{offered}");
    let plain = page_of_601("u3:administrator");
    assert_eq!(offered.replacen(link, "", 1), plain);
}

/// The profile of the user a person acts as shows no way to that user's
/// password, address, sessions or application passwords; another user's
/// form keeps them, and every screen says who acts as whom.
#[test]
fn a_switched_person_s_profile_keeps_the_user_s_secrets_closed() {
    let page = |role: &'static str| {
        let site = Role(role).site();
        let path = "/hs-admin/profile";
        let canonical = format!("{site}{path}");
        let request = request_at(&site, &canonical, path, &BROWSER);
        let answer = profile(&Role(role), &EditArgs::default(), &request);
        let Some(Answer::Page(page)) = answer else {
            panic!("no page");
        };
        page
    };
    let secrets = [
        "id=\"password\"",
        "name=\"pass1\"",
        "name=\"pass2\"",
        "user-sessions-wrap",
        "application-passwords-section",
    ];
    let (open, closed) = (
        page("psessions1:administrator"),
        page("u3switched:administrator"),
    );
    for secret in secrets {
        assert!(open.contains(secret), "{secret}");
        assert!(!closed.contains(secret), "{secret}");
    }
    let fixed = "class=\"regular-text ltr\" readonly=\"readonly\" />";
    assert!(closed.contains(fixed) && !open.contains(fixed));
    let notice = "<div class=\"notice notice-warning\" id=\"user-switching\"><p>You are acting as admin. <a href=\"https://back.test/?a&amp;b\">Switch back to Bo &amp; &lt;i&gt;Co&lt;/i&gt; (bo)</a></p></div>\n";
    assert!(closed.contains(notice), "{closed}");
    assert!(!open.contains("user-switching"));
    let other = page_of_601("u3switched:administrator");
    assert!(other.contains(notice) && other.contains("name=\"pass1\""));
    assert!(other.contains("user-sessions-wrap") && !other.contains(fixed));
}
