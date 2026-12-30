// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_phpser::{addslashes, remove_query_arg, urldecode};
use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::tests::{Role, SITE, first_difference, fragments};

/// Every page of `reference/users-list/golden.sh`; a refusal is `403`.
#[test]
fn pages_are_php_s() {
    let golden = include_str!("../../tests/golden/users-list.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (php, ours) = listed(&f);
        if ours != php {
            failures.push(format!(
                "{}?{}: {}",
                f[1],
                f[0],
                first_difference(&php, &ours)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// PHP's page of a `users-list.tsv` line and ours.
fn listed(f: &[&str]) -> (String, String) {
    let (variant, query) = f[0].split_once('?').unwrap_or((f[0], ""));
    let variant = match variant {
        "paged" => "upaged",
        "hidecols" => "uhidden",
        other => other,
    };
    let role: &'static str = Box::leak(format!("{variant}:{}", f[1]).into_boxed_str());
    let arg = |name: &str| {
        query.split('&').find_map(|pair| {
            let value = pair.strip_prefix(name)?.strip_prefix('=')?;
            Some(String::from_utf8(urldecode(value.as_bytes())).unwrap())
        })
    };
    let args = UserArgs {
        role: arg("role"),
        search: arg("s"),
        orderby: arg("orderby"),
        order: arg("order"),
        paged: arg("paged"),
        clauses: user_order(arg("orderby").as_deref(), arg("order").as_deref(), false).unwrap(),
        ..UserArgs::default()
    };
    // The request's path and query, slashed as `wp_magic_quotes()` does.
    let path = if query.is_empty() {
        "/hs-admin/users".to_string()
    } else {
        format!("/hs-admin/users?{query}")
    };
    let path = String::from_utf8(addslashes(path.as_bytes())).unwrap();
    let ours = users(
        &Role(role),
        &args,
        &crate::tests::request(
            &String::from_utf8(remove_query_arg(
                &[b"message"],
                format!("{SITE}{path}").as_bytes(),
            ))
            .unwrap(),
            &path,
            &crate::tests::BROWSER,
        ),
    );
    let recorded = String::from_utf8(unhex(f[2])).unwrap();
    match ours {
        Answer::Page(page) => (hs_admin_page(&recorded), page),
        Answer::Again(_) | Answer::PrivacySaved(_) => {
            unreachable!("the users list shows no form again")
        }
        Answer::Forbidden(_) => unreachable!("only the Customizer refuses so"),
        Answer::Denied(message)
        | Answer::Died(message)
        | Answer::Missing(message)
        | Answer::Conflict(message) => {
            let page = crate::die::page(true, "HyScribe &rsaquo; Error", message);
            (
                recorded,
                format!("403\t{}", String::from_utf8(page).unwrap()),
            )
        }
        Answer::Redirect(to) | Answer::DiedRedirecting(to, _) => {
            (hs_admin_page(&recorded), format!("302\t{to}"))
        }
    }
}

/// Every confirmation page of a deletion `reference/users-list/golden.sh`
/// records; a redirect is `302`.
#[test]
fn deletions_are_confirmed_as_php_confirms_them() {
    let golden = include_str!("../../tests/golden/users-delete.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (php, ours) = confirmed(&f);
        assert!(ours == php, "{}: {}", f[0], first_difference(&php, &ours));
    }
    let missing = DeleteArgs {
        users: vec![999],
        ..DeleteArgs::default()
    };
    let request = crate::tests::request(SITE, "/hs-admin/users", &crate::tests::BROWSER);
    assert!(delete_users(&Role("users:administrator"), &missing, &request).is_none());
}

#[test]
fn additional_content_gives_each_user_a_choice() {
    let args = DeleteArgs {
        users: vec![1, 604, 605],
        ..DeleteArgs::default()
    };
    let request = crate::tests::request(SITE, "/hs-admin/users", &crate::tests::BROWSER);
    let hook = "users_have_additional_content";
    let (answer, fired) = hyscribe_testkit::hooks::recorded(&[(hook, Value::Bool(true))], || {
        delete_users(&Role("users:administrator"), &args, &request)
    });
    let Some(Answer::Page(page)) = answer else {
        panic!();
    };
    let calls = fired.into_iter().filter(|event| event.0 == hook);
    let expected = [604, 605].map(|id| {
        assert!(page.contains(&format!("name='reassign_user[{id}]'")));
        let ids = Value::Array(vec![(Key::Int(0), Value::Int(id))]);
        (hook.into(), Value::Bool(false), vec![ids])
    });
    assert_eq!(calls.collect::<Vec<_>>(), expected);
}

/// PHP's confirmation page of a `users-delete.tsv` line and ours.
fn confirmed(f: &[&str]) -> (String, String) {
    let (variant, query) = f[0].split_once('?').unwrap();
    // A nonce of letters, which the URLs rebuilt keep as it is.
    let query = query.replace("%nonce%", "BULKNONCE");
    let query = query.replace("%2Fwp-admin%2Fusers.php", "%2Fhs-admin%2Fusers");
    let pairs: Vec<(String, String)> = query
        .split('&')
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap();
            let value = String::from_utf8(urldecode(value.as_bytes())).unwrap();
            (key.to_string(), value)
        })
        .collect();
    let values = |name: &str| -> Vec<String> {
        let named = pairs.iter().filter(|(key, _)| key == name);
        named.map(|(_, value)| value.clone()).collect()
    };
    // `users`, else `user`.
    let mut ids = [values("users[]"), values("users")].concat();
    if ids.is_empty() {
        ids = values("user");
    }
    let args = DeleteArgs {
        users: ids.iter().map(|id| id.parse().unwrap()).collect(),
        error: !values("error").is_empty(),
        referer: values("wp_http_referer").first().cloned(),
    };
    let path = format!("/hs-admin/users?{query}");
    let path = String::from_utf8(addslashes(path.as_bytes())).unwrap();
    // `wp_removable_query_args()` leave the canonical URL.
    let url = remove_query_arg(&[b"message", b"error"], format!("{SITE}{path}").as_bytes());
    let url = String::from_utf8(url).unwrap();
    let request = crate::tests::request(&url, &path, &crate::tests::BROWSER);
    let role: &'static str = Box::leak(format!("{variant}:{}", f[1]).into_boxed_str());
    let ours = match delete_users(&Role(role), &args, &request) {
        Some(Answer::Page(page)) => page.replace("BULKNONCE", "%nonce:bulk-users%"),
        Some(Answer::Redirect(to)) => format!("302\t{to}"),
        _ => panic!("{query}"),
    };
    let php = hs_admin_page(&String::from_utf8(unhex(f[2])).unwrap());
    (php.replacen("302\tusers.php", "302\tusers", 1), ours)
}

/// Logins with markup, escaped as WordPress 7.1.4 escapes them, by the
/// fragments of `reference/users-list/golden.sh`'s `users-escape.tsv`.
#[test]
fn logins_are_escaped_as_php_escapes_them() {
    let golden = include_str!("../../tests/golden/users-escape.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (php, ours) = if f[0].contains("action=delete") {
            confirmed(&f)
        } else {
            listed(&f)
        };
        let wrap = [("<div class=\"wrap\">", "</div><!-- .wrap -->")];
        let ours = fragments(&ours, &wrap);
        assert!(ours.contains("author1&lt;i&gt;&amp;&lt;/i&gt;"), "{}", f[0]);
        assert_eq!(ours, fragments(&php, &wrap), "{}", f[0]);
    }
    assert_eq!(golden.lines().count(), 2);
}

/// One who may list users but not change them sees no links to do so.
#[test]
fn listing_alone_offers_no_changes() {
    let Answer::Page(page) = users(
        &Role("users:list_users"),
        &UserArgs::default(),
        &crate::tests::request(
            &format!("{SITE}/hs-admin/users"),
            "/hs-admin/users",
            &crate::admin_bar::Browser::default(),
        ),
    ) else {
        panic!("no page");
    };
    assert!(!page.contains("id=\"new_role\"") && !page.contains(">Add User</a>"));
    assert!(!page.contains("Send password reset") && !page.contains("user-edit"));
    assert!(page.contains("<strong>editor1</strong><br />"));
}

/// Roles need a name, and a capability among a user's roles is no role.
#[test]
fn roles_are_named() {
    let roles = role_names(
        b"a:3:{s:3:\"one\";a:1:{s:4:\"name\";s:3:\"One\";}s:3:\"two\";a:0:{}s:5:\"three\";a:1:{s:4:\"name\";i:3;}}",
    );
    assert_eq!(roles, [("one".to_string(), "One".to_string())]);
    let list = role_list(b"a:2:{s:3:\"one\";b:1;s:10:\"edit_posts\";b:1;}", &roles);
    assert_eq!(list, [("one".to_string(), "One".to_string())]);
}

/// The role filter's meta clauses are named only when roles are asked for,
/// and their order is not ported.
#[test]
fn role_clause_orders_are_declined() {
    for alias in ["wp_usermeta", "mt1", "mt12"] {
        assert_eq!(user_order(Some(alias), None, true), None, "{alias}");
        assert_eq!(
            user_order(Some(alias), None, false),
            Some(vec![("user_login", false)])
        );
    }
    assert_eq!(
        user_order(Some("mt"), None, true),
        Some(vec![("user_login", false)])
    );
    assert_eq!(
        user_order(Some("mtx"), None, true),
        Some(vec![("user_login", false)])
    );
    assert_eq!(user_order(Some("login,meta_value"), None, false), None);
}

/// A link searches its URL, an address its email, a number login and ID.
#[test]
fn searches_pick_their_columns() {
    assert_eq!(search_columns("https://a"), ["user_url"]);
    assert_eq!(search_columns("http://a"), ["user_url"]);
    assert_eq!(search_columns("a@b"), ["user_email"]);
    assert_eq!(search_columns(" 1.5"), ["user_login", "ID"]);
}

/// A role asked for twice is filtered by once.
#[test]
fn roles_are_asked_for_once() {
    let args = UserArgs {
        role: Some("editor, editor".into()),
        clauses: vec![("user_login", false)],
        ..UserArgs::default()
    };
    let Answer::Page(page) = users(
        &Role("users:administrator"),
        &args,
        &crate::tests::request(
            &format!("{SITE}/hs-admin/users"),
            "/hs-admin/users",
            &crate::admin_bar::Browser::default(),
        ),
    ) else {
        panic!("no page");
    };
    assert!(page.contains("id='user-601'") && !page.contains("id='user-602'"));
}

/// The list's own form sent back goes to the list without its nonce and
/// referer.
#[test]
fn a_form_sent_back_is_redirected() {
    let args = UserArgs {
        sent_back: true,
        ..UserArgs::default()
    };
    let uri = "/hs-admin/users?s=a&_wpnonce=n&_wp_http_referer=%2Fhs-admin%2Fusers";
    let canonical = format!("{SITE}{uri}");
    let request = crate::tests::request(&canonical, uri, &crate::tests::BROWSER);
    assert_eq!(
        users(&Role("administrator"), &args, &request),
        Answer::Redirect("/hs-admin/users?s=a".into())
    );
}

/// While author archives are off, no row offers a View link to one: it
/// would answer 404.
#[test]
fn view_links_need_author_archives() {
    let view = |role: &'static str| {
        let Answer::Page(page) = users(
            &Role(role),
            &UserArgs::default(),
            &crate::tests::request(
                &format!("{SITE}/hs-admin/users"),
                "/hs-admin/users",
                &crate::admin_bar::Browser::default(),
            ),
        ) else {
            panic!("no page");
        };
        page
    };
    let shown = view("administrator");
    assert!(shown.contains(&format!(
        "<a href=\"{SITE}/?author=1\" aria-label=\"View posts by admin\">View</a>"
    )));
    let hidden = view("noarchives:administrator");
    assert!(!hidden.contains(">View</a>") && hidden.contains(">Edit</a>"));
}

/// The users list as `manage_users_columns` and `manage_users_custom_column`
/// leave it: a column an extension adds has its heading from the filter and
/// its cells from the other, and core's keep their cells and sorts.
#[test]
fn extension_columns_are_listed_and_filled() {
    let role = Role("administrator");
    let path = "/hs-admin/users";
    let site = role.site();
    let canonical = format!("{site}{path}");
    let request = crate::tests::request(&canonical, path, &crate::tests::BROWSER);
    let page = |answers: &[(&str, Value)]| {
        let (answer, fired) = hyscribe_testkit::hooks::recorded(answers, || {
            users(&role, &UserArgs::default(), &request)
        });
        let Answer::Page(page) = answer else {
            panic!("no page");
        };
        (page, fired)
    };
    let (plain, fired) = page(&[]);
    // Core's columns go through the filter once each time the screen needs them.
    let listed = fired
        .iter()
        .find(|(hook, ..)| hook == "manage_users_columns");
    let Some((_, Value::Array(columns), _)) = listed else {
        panic!("not filtered: {fired:?}");
    };
    let keys: Vec<Key> = columns.iter().map(|(key, _)| key.clone()).collect();
    let named = ["cb", "username", "name", "email", "role", "posts"];
    let named: Vec<Key> = named
        .iter()
        .map(|key| Key::String(key.as_bytes().to_vec()))
        .collect();
    assert_eq!(keys, named);
    assert!(
        fired
            .iter()
            .all(|(hook, ..)| hook != "manage_users_custom_column")
    );
    // An answer that is not an array leaves the columns as they were.
    let (kept, _) = page(&[("manage_users_columns", Value::Bool(false))]);
    assert_eq!(kept, plain);
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    let key = |text: &str| Key::String(text.as_bytes().to_vec());
    let answered = Value::Array(vec![
        (key("cb"), string("<input type=\"checkbox\" />")),
        (key("username"), string("Username")),
        (key("registered"), string("<em>Registered</em>")),
        (key("role"), string("Capacity")),
        (Key::Int(7), string("Seven")),
        (key("skipped"), Value::Int(1)),
    ]);
    let custom = string("<b>when</b>");
    let (listed, fired) = page(&[
        ("manage_users_columns", answered),
        ("manage_users_custom_column", custom),
    ]);
    assert!(listed.contains("<th scope=\"col\" id='registered' class='manage-column column-registered'  ><em>Registered</em></th>"), "{listed}");
    assert!(listed.contains("Capacity"));
    assert!(!listed.contains("column-email") && !listed.contains("column-skipped"));
    assert!(listed.contains("id='7' class='manage-column column-7'  >Seven</th>"));
    // A cell is what the filter answers, for each user, after the column and user.
    let cell =
        "<td class='registered column-registered' data-colname=\"Registered\"><b>when</b></td>";
    assert!(listed.contains(cell), "{listed}");
    let cells: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "manage_users_custom_column")
        .collect();
    assert!(!cells.is_empty());
    assert_eq!(cells[0].1, string(""));
    assert_eq!(cells[0].2[0], string("registered"));
    assert!(matches!(cells[0].2[1], Value::Int(_)));
    // Core's own cells are not asked of the filter.
    assert!(cells.iter().all(|(_, _, args)| args[0] != string("role")));
    // The primary column falls to the first one after the checkbox.
    let without = Value::Array(vec![
        (key("cb"), string("x")),
        (key("name"), string("Name")),
    ]);
    let (listed, _) = page(&[("manage_users_columns", without)]);
    assert!(
        listed.contains("class='manage-column column-name column-primary'"),
        "{listed}"
    );
}

/// The users list's page as the hooks of `answers` and `prints` leave it,
/// with the hooks fired.
fn hooked(
    args: &UserArgs,
    answers: &[(&str, Value)],
    prints: &[(&str, &str)],
) -> (String, Vec<hyscribe_testkit::hooks::Fired>) {
    let path = "/hs-admin/users";
    let url = format!("{SITE}{path}");
    let request = crate::tests::request(&url, path, &crate::tests::BROWSER);
    let (answer, fired) = hyscribe_testkit::hooks::recorded_printing(answers, prints, || {
        users(&Role("administrator"), args, &request)
    });
    let Answer::Page(page) = answer else {
        panic!("no page");
    };
    (page, fired)
}

fn string(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn keyed(entries: &[(&str, Value)]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()))
            .collect(),
    )
}

/// `restrict_manage_users( $which )` prints inside each navigation's
/// actions, after the change role menu, above and below, also over a list
/// with no users (which has no menu, nor navigation below).
#[test]
fn extensions_add_controls_to_the_navigation() {
    let ext = "<select id=\"ext-filter\"></select>";
    let prints = [("restrict_manage_users", ext)];
    let (page, fired) = hooked(&UserArgs::default(), &[], &prints);
    assert_eq!(page.matches(ext).count(), 2, "{page}");
    assert!(
        page.contains(&format!("value=\"Change\"  />{ext}\t\t</div>")),
        "{page}"
    );
    assert!(
        page.contains(&format!(
            "value=\"Change\"  />{ext}\t\t</div>\n\t\t<div class='tablenav-pages"
        )),
        "{page}"
    );
    let which: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "restrict_manage_users")
        .map(|(_, value, args)| (value.clone(), args.clone()))
        .collect();
    assert_eq!(
        which,
        [
            (Value::Null, vec![string("top")]),
            (Value::Null, vec![string("bottom")])
        ]
    );
    let none = UserArgs {
        search: Some("no-such-user-anywhere".into()),
        ..UserArgs::default()
    };
    let (page, _) = hooked(&none, &[], &prints);
    assert!(page.contains("No users found."), "{page}");
    assert!(!page.contains("id=\"new_role\""), "{page}");
    // An empty list has no navigation below.
    assert_eq!(page.matches(ext).count(), 1, "{page}");
    assert!(
        page.contains(&format!(
            "<div class=\"alignleft actions\">\n\t\t{ext}\t\t</div>"
        )),
        "{page}"
    );
}

/// `user_row_actions( $actions, $user )` passes each row's links with the
/// user's ID, and the row shows what it answers: a link of the extension, a
/// link taken away, the class of each escaped; an answer that is no list
/// leaves the links as core made them.
#[test]
fn extensions_filter_a_row_s_actions() {
    let (plain, _) = hooked(&UserArgs::default(), &[], &[]);
    let (_, fired) = hooked(
        &UserArgs::default(),
        &[("user_row_actions", Value::Null)],
        &[],
    );
    let asked: Vec<_> = fired
        .iter()
        .filter(|(hook, ..)| hook == "user_row_actions")
        .collect();
    assert!(!asked.is_empty(), "not filtered: {fired:?}");
    let Value::Array(links) = &asked[0].1 else {
        panic!("{:?}", asked[0]);
    };
    assert_eq!(links[0].0, Key::String(b"edit".to_vec()));
    assert!(matches!(&links[0].1, Value::String(link) if link.starts_with(b"<a href=")));
    assert!(matches!(asked[0].2[..], [Value::Int(_)]));
    // An answer that is no list leaves the row as it was.
    let (same, _) = hooked(
        &UserArgs::default(),
        &[("user_row_actions", Value::Bool(false))],
        &[],
    );
    assert_eq!(same, plain);
    let answered = keyed(&[
        ("edit", string("<a href=\"/own\">Own edit</a>")),
        ("capabilities", string("<a href=\"/caps\">Capabilities</a>")),
        ("x' onclick='y", string("<i>odd</i>")),
        ("number", Value::Int(1)),
    ]);
    let (page, _) = hooked(&UserArgs::default(), &[("user_row_actions", answered)], &[]);
    let row = "<div class=\"row-actions\"><span class='edit'><a href=\"/own\">Own edit</a> | </span><span class='capabilities'><a href=\"/caps\">Capabilities</a> | </span><span class='x&#039; onclick=&#039;y'><i>odd</i></span></div>";
    assert!(page.contains(row), "{page}");
    assert!(
        !page.contains("submitdelete") && !page.contains("onclick='y"),
        "{page}"
    );
}

/// `views_users( $views )` passes the role links, as markup keyed by their
/// class; the list shows what it answers, and none for an empty answer.
#[test]
fn extensions_filter_the_role_views() {
    let (plain, fired) = hooked(
        &UserArgs::default(),
        &[("views_users", Value::Bool(false))],
        &[],
    );
    let (_, Value::Array(views), args) = fired
        .iter()
        .find(|(hook, ..)| hook == "views_users")
        .expect("not filtered")
        .clone()
    else {
        panic!("no list");
    };
    assert!(args.is_empty());
    assert_eq!(views[0].0, Key::String(b"all".to_vec()));
    let Value::String(all) = &views[0].1 else {
        panic!("no link");
    };
    let all = String::from_utf8_lossy(all);
    assert!(
        all.starts_with("<a href=\"")
            && all.contains("class=\"current\" aria-current=\"page\">All <span class=\"count\">("),
        "{all}"
    );
    assert!(all.ends_with("</a>"), "{all}");
    assert!(plain.contains(&format!("<li class='all'>{all}")), "{plain}");
    let answered = keyed(&[
        ("all", string("<a href=\"/mine\">Mine</a>")),
        ("ext' x='y", string("<a>Ext</a>")),
        ("skipped", Value::Null),
    ]);
    let (page, _) = hooked(&UserArgs::default(), &[("views_users", answered)], &[]);
    assert!(page.contains("<ul class='subsubsub'>\n\t<li class='all'><a href=\"/mine\">Mine</a> |</li>\n\t<li class='ext&#039; x=&#039;y'><a>Ext</a></li>\n</ul>"), "{page}");
    // Without views, the screen reader heading and the list are left out.
    let (page, _) = hooked(
        &UserArgs::default(),
        &[("views_users", Value::Array(vec![]))],
        &[],
    );
    assert!(
        !page.contains("subsubsub") && !page.contains("Filter users list"),
        "{page}"
    );
}

/// "Switch To" ends a row's links, past the extensions' filter, which is
/// never handed its nonce.
#[test]
fn who_may_switch_is_offered_it_after_the_other_links() {
    let page = |role: &'static str| {
        let uri = format!("{SITE}/hs-admin/users");
        let request = crate::tests::request(&uri, "/hs-admin/users", &crate::tests::BROWSER);
        let run = || users(&Role(role), &UserArgs::default(), &request);
        let hooks = [("user_row_actions", Value::Null)];
        let (answer, fired) = hyscribe_testkit::hooks::recorded(&hooks, run);
        let Answer::Page(page) = answer else {
            panic!("no page");
        };
        assert!(!format!("{fired:?}").contains("to.test"));
        page
    };
    let link = " | </span><span class='switch-to'><a href=\"https://to.test/?a&amp;user_id=1\" aria-label=\"Switch to admin\">Switch To</a>";
    let offered = page("u3switching:administrator");
    assert_eq!(offered.replacen(link, "", 1), page("u3:administrator"));
    assert!(offered.contains(link), "{offered}");
}
