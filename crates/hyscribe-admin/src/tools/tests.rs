// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::appearance::tests::{check, rows};
use crate::page::Request;
use crate::tests::{BROWSER, Role, SITE, first_difference, fragments, request};

/// Every case of `reference/admin-page/golden.sh`.
#[test]
fn the_tools_screen_is_php_s() {
    let golden = include_str!("../../tests/golden/pages.tsv");
    let mut failures = Vec::new();
    for line in golden.lines().filter(|line| line.contains("\ttools.php\t")) {
        let f: Vec<&str> = line.split('\t').collect();
        let role: &'static str = Box::leak(f[0].to_string().into_boxed_str());
        let canonical = format!("{SITE}/hs-admin/tools");
        let ours = tools(
            &Role(role),
            &request(&canonical, "/hs-admin/tools", &BROWSER),
        )
        .unwrap();
        let php = hs_admin_page(&String::from_utf8(unhex(f[2])).unwrap());
        if ours != php {
            failures.push(format!("{role} {}{}", f[1], first_difference(&php, &ours)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn import_and_export_are_php_s() {
    let mut failures = Vec::new();
    for (file, screen) in [
        (
            "import.php",
            (|role, request| import(role, request)) as fn(&Role, &Request) -> Answer,
        ),
        ("export.php", |role, request| export(role, request)),
    ] {
        let path = format!("/hs-admin/{}", file.trim_end_matches(".php"));
        let canonical = format!("{SITE}{path}");
        let rows = rows(file);
        assert_eq!(rows.len(), 5);
        for (role, php) in &rows {
            let ours = screen(role, &request(&canonical, &path, &BROWSER));
            failures.extend(check(role, ours, php.as_ref()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The months with posts of a type, trashed ones too, newest first.
#[test]
fn export_dates_are_every_month_with_posts() {
    assert_eq!(
        date_options(&Role("s1media:administrator"), "attachment"),
        "<option value=\"2025-03\">March 2025</option><option value=\"2024-12\">December 2024</option>"
    );
    // Undated media alone lists no month.
    assert_eq!(
        date_options(&Role("a5zero:administrator"), "attachment"),
        ""
    );
}

/// `wp_dropdown_categories()` with `hide_empty` and flat, by ID.
#[test]
fn export_categories_are_those_with_posts() {
    assert_eq!(
        categories_dropdown(&Role("terms:administrator")),
        "<select  name='cat' id='cat' class='postform'>\n\t<option value='0' selected='selected'>All</option>\n\t<option class=\"level-0\" value=\"1\">Uncategorized</option>\n\t<option class=\"level-0\" value=\"401\">News</option>\n\t<option class=\"level-0\" value=\"403\">City</option>\n\t<option class=\"level-0\" value=\"404\">World</option>\n</select>\n"
    );
}

#[test]
fn personal_data_requests_are_php_s() {
    let (mut failures, mut pages) = (Vec::new(), 0);
    for (file, requests) in [
        ("export-personal-data.php", Requests::Export),
        ("erase-personal-data.php", Requests::Erase),
    ] {
        let path = format!("/hs-admin/{}", file.trim_end_matches(".php"));
        let canonical = format!("{SITE}{path}");
        let rows = rows(file);
        pages += rows.len();
        for (role, php) in &rows {
            let request = request(&canonical, &path, &BROWSER);
            let ours = privacy_requests(role, requests, &RequestsArgs::default(), &request);
            failures.extend(check(role, ours.unwrap(), php.as_ref()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 11);
}

/// Every page of `reference/privacy-requests/golden.sh`.
#[test]
fn listed_requests_are_php_s() {
    let golden = include_str!("../../tests/golden/privacy-requests.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (file, query) = f[1].split_once('?').unwrap_or((f[1], ""));
        let requests = match file {
            "export-personal-data.php" => Requests::Export,
            _ => Requests::Erase,
        };
        let variant = f[0].replace("default", "j9req");
        let role = Role(Box::leak(format!("{variant}:{}", f[2]).into_boxed_str()));
        let path = format!("/hs-admin/{}?{query}", file.trim_end_matches(".php"));
        let path = path.trim_end_matches('?');
        let canonical = format!("{SITE}{path}");
        let args = RequestsArgs::parse(query).unwrap();
        let ours = privacy_requests(&role, requests, &args, &request(&canonical, path, &BROWSER));
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        let php = recorded
            .strip_prefix("403\t")
            .map_or_else(|| Some(hs_admin_page(&recorded)), |_| None);
        failures.extend(
            check(&role, ours.unwrap(), php.as_ref()).map(|failure| format!("{path} {failure}")),
        );
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 34);
}

/// Addresses with markup, escaped as WordPress 7.1.4 escapes them, by the rows
/// of `reference/privacy-requests/golden.sh`'s `privacy-requests-escape.tsv`.
#[test]
fn addresses_are_escaped_as_php_escapes_them() {
    let golden = include_str!("../../tests/golden/privacy-requests-escape.tsv");
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let requests = if f[1].starts_with("export") {
            Requests::Export
        } else {
            Requests::Erase
        };
        let role = Role(Box::leak(format!("{}:{}", f[0], f[2]).into_boxed_str()));
        let path = format!("/hs-admin/{}", f[1].trim_end_matches(".php"));
        let canonical = format!("{SITE}{path}");
        let request = request(&canonical, &path, &BROWSER);
        let Some(Answer::Page(page)) =
            privacy_requests(&role, requests, &RequestsArgs::default(), &request)
        else {
            panic!("{}", f[1]);
        };
        let ours = fragments(&page, &[("<tr id=\"request-", "</tr>")]);
        assert!(
            ours.contains("done&lt;b&gt;&amp;&lt;/b&gt;&quot;&#039;@"),
            "{}",
            f[1]
        );
        let php = hs_admin_page(&String::from_utf8(unhex(f[3])).unwrap());
        assert!(ours == php, "{}: {}", f[1], first_difference(&php, &ours));
    }
    assert_eq!(golden.lines().count(), 2);
}

/// A pending request of any age is listed as it is (the write that marks it
/// failed is the host's, before the view); an action goes through its own checks.
#[test]
fn old_requests_are_listed_and_actions_need_their_checks() {
    let path = "/hs-admin/export-personal-data";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    for variant in ["a5requests", "j9stale", "j9edge"] {
        let role = Role(Box::leak(
            format!("{variant}:administrator").into_boxed_str(),
        ));
        let page = privacy_requests(&role, Requests::Export, &RequestsArgs::default(), &request);
        assert!(matches!(page, Some(Answer::Page(_))), "{variant}");
    }
    assert!(RequestsArgs::parse("action=delete&request_id[]=861").is_none());
    assert!(RequestsArgs::parse("s[]=x").is_none());
}

/// `WP_Query`'s statuses for `filter-status`: the registered ones named,
/// else every one, the Trash and auto-drafts left out by `any` or no filter.
#[test]
fn filters_take_wp_query_s_statuses() {
    let present: Vec<(String, u64)> = ["request-pending", "trash", "auto-draft", "odd"]
        .map(|status| (status.to_string(), 1))
        .to_vec();
    let all = ["request-pending", "trash", "auto-draft", "odd"].map(String::from);
    assert_eq!(requests::statuses("", &present), ["request-pending", "odd"]);
    assert_eq!(
        requests::statuses("0", &present),
        ["request-pending", "odd"]
    );
    assert_eq!(
        requests::statuses("trash,any", &present),
        ["request-pending", "odd"]
    );
    assert_eq!(
        requests::statuses("odd,trash,draft", &present),
        ["draft", "trash"]
    );
    assert_eq!(requests::statuses("odd", &present), all);
}

/// A request in a status not a request's lists no rows, which is not ported.
#[test]
fn other_statuses_are_not_ported() {
    let path = "/hs-admin/export-personal-data?filter-status=trash";
    let canonical = format!("{SITE}{path}");
    let args = RequestsArgs::parse("filter-status=trash").unwrap();
    let page = privacy_requests(
        &Role("j9trash:administrator"),
        Requests::Export,
        &args,
        &request(&canonical, path, &BROWSER),
    );
    assert!(page.is_none());
}

/// `erase-personal-data.php` turns away one who may erase others' data but
/// not delete users, with `wp_die()`'s default status; the export screen
/// asks no more than its menu does.
#[test]
fn erasing_needs_deleting_users() {
    let path = "/hs-admin/erase-personal-data";
    let canonical = format!("{SITE}{path}");
    let request = request(&canonical, path, &BROWSER);
    let role = Role("j9nodelete:administrator");
    let answer = privacy_requests(&role, Requests::Erase, &RequestsArgs::default(), &request);
    assert!(matches!(
        answer,
        Some(Answer::Died(
            "Sorry, you are not allowed to erase personal data on this site."
        ))
    ));
    let answer = privacy_requests(&role, Requests::Export, &RequestsArgs::default(), &request);
    assert!(matches!(answer, Some(Answer::Page(_))));
}

/// `prepare_items()` reads its arguments from `$_REQUEST`, a body's before
/// the query's, and the notices the save left come with them.
#[test]
fn a_list_after_a_save_keeps_its_arguments_and_notices() {
    let fields = |query: &str| match hyscribe_phpser::parse_str(query.as_bytes()) {
        hyscribe_phpser::Value::Array(fields) => fields,
        _ => Vec::new(),
    };
    let get = fields("filter-status=request-pending&orderby=requester&order=desc&s=get&paged=2");
    let post = fields("s=post");
    let asked = crate::actions::Asked {
        get: &get,
        post: &post,
        referer: None,
        uri: b"/wp-admin/",
        home: SITE,
        user: 1,
        now: 0,
        ip: b"",
        agent: b"",
        form: None,
    };
    let notice = (
        "bulk_action".into(),
        "bulk_action".into(),
        "Done.".into(),
        "success".into(),
    );
    let args = RequestsArgs::after_action(&asked, &[notice]);
    assert_eq!(args.filter.as_deref(), Some("request-pending"));
    assert_eq!(args.orderby.as_deref(), Some("requester"));
    assert_eq!(args.order.as_deref(), Some("desc"));
    assert_eq!(args.search.as_deref(), Some("post"));
    assert_eq!(args.paged.as_deref(), Some("2"));
    assert!(args.notices.contains("id=\"setting-error-bulk_action\""));
    assert!(args.notices.contains("<strong>Done.</strong>"));
    let bare = RequestsArgs::after_action(
        &crate::actions::Asked {
            get: &[],
            post: &[],
            ..asked
        },
        &[],
    );
    assert!(bare.filter.is_none() && bare.search.is_none() && bare.paged.is_none());
    assert!(bare.orderby.is_none() && bare.order.is_none() && bare.notices.is_empty());
}
