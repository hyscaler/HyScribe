// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::TermFilter;
use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::menu::MenuUser;
use crate::tests::{Role, first_difference};

mod own;

#[test]
fn a_lock_compares_text_and_uses_the_filtered_window() {
    let post = hello();
    let holder = |role| lock_holder(&Role(role), &post).map(|user| user.id);
    assert_eq!(holder("a8locktext:administrator"), Some(2));
    assert_eq!(holder("a8lockold:administrator"), None);
    assert_eq!(holder("a8lockempty:administrator"), None);
    let window = "wp_check_post_lock_window";
    let (user, fired) = hyscribe_testkit::hooks::recorded(&[(window, Value::Int(151))], || {
        holder("a8lockold:administrator")
    });
    assert_eq!(user, Some(2));
    assert_eq!(fired, [(window.into(), Value::Int(150), vec![])]);
}

/// `get_theme_mods()` without `theme_mods_{$stylesheet}` reads the mods
/// stored under the deprecated `mods_{$current_theme}`.
#[test]
fn theme_mods_fall_back_to_the_deprecated_option() {
    let mods = Role("oldmods:administrator").theme_mods();
    assert_eq!(mods.get_str("custom_logo"), Some(&Value::Int(5)));
}

#[test]
fn post_states_go_through_the_filter_with_php_s_keys() {
    let site = Role("administrator");
    let post = Post {
        id: 3,
        status: "draft".into(),
        post_type: "page".into(),
        password: b"secret".to_vec(),
        ..Post::default()
    };
    let original = ["Password protected", "Draft", "Privacy Policy Page"];
    assert_eq!(post_states(&site, &post, ""), original);
    let list = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(key, label)| ((*key).to_owned(), (*label).to_owned()))
            .collect();
        php_array(&pairs)
    };
    let hook = "display_post_states";
    let answer = list(&[("draft", "<em>Draft</em>"), ("mine", "Mine")]);
    let (html, fired) =
        hyscribe_testkit::hooks::recorded(&[(hook, answer)], || post_states_html(&site, &post, ""));
    let spans =
        "<span class='post-state'><em>Draft</em>, </span><span class='post-state'>Mine</span>";
    assert_eq!(html, format!(" &mdash; {spans}"));
    let (_, initial, args) = fired.iter().find(|item| item.0 == hook).unwrap();
    let keys = ["protected", "draft", "page_for_privacy_policy"];
    let given: Vec<(&str, &str)> = keys.into_iter().zip(original).collect();
    assert_eq!(initial, &list(&given));
    assert_eq!(args, &[hook_post(&post)]);
    let states = |label: &str, count: usize| {
        let labels = vec![Value::String(label.as_bytes().to_vec()); count];
        Value::Array((0..).map(Key::Int).zip(labels).collect())
    };
    let mixed = Value::Array(vec![
        (Key::Int(0), Value::Array(Vec::new())),
        (Key::Int(1), Value::Int(7)),
    ]);
    for (answer, expected) in [
        (
            states(&"s".repeat(1024), 64),
            Some(vec!["s".repeat(1024); 64]),
        ),
        (states("s", 65), None),
        (states(&"s".repeat(1025), 1), None),
        (Value::Null, Some(Vec::new())),
        (Value::String(b"x".to_vec()), None),
        (mixed, Some(vec!["7".to_owned()])),
    ] {
        let (got, _) =
            hyscribe_testkit::hooks::recorded(&[(hook, answer)], || post_states(&site, &post, ""));
        let fallback = || original.map(String::from).to_vec();
        assert_eq!(got, expected.unwrap_or_else(fallback));
    }
}

/// The PHP oracle's posts list for `role`, under hs-admin's URLs.
fn golden(role: &str) -> String {
    crate::tests::page_golden(role, "edit.php")
}

/// The fixture's post 1.
pub(crate) fn hello() -> Post {
    Post {
        id: 1,
        author: 1,
        date: "2026-10-27 08:08:15".into(),
        date_gmt: "2026-10-27 08:08:15".into(),
        title: b"Hello world!".to_vec(),
        status: "publish".into(),
        name: b"hello-world".to_vec(),
        post_type: "post".into(),
        comment_count: 1,
        comment_status: "open".into(),
        ping_status: "open".into(),
        content: b"<!-- wp:paragraph -->\n<p>Welcome to WordPress. This is your first post. Edit or delete it, then start writing!</p>\n<!-- /wp:paragraph -->".to_vec(),
        ..Post::default()
    }
}

#[test]
fn rows_are_php_s() {
    for role in ["administrator", "editor", "author", "contributor"] {
        let page = golden(role);
        let open = "<tbody id=\"the-list\"\n\t\t\t\t>\n\t\t";
        let start = page.find(open).unwrap() + open.len();
        let rest = page.get(start..).unwrap();
        let php = rest.get(..rest.find("\t</tbody>").unwrap()).unwrap();
        let columns = columns(&POST, "", false);
        let ours = row(
            &Role(role),
            (&POST, &hello()),
            (&columns, &[]),
            "",
            false,
            Level::Flat(0),
        );
        assert!(ours == php, "{role}: {}", first_difference(php, &ours));
        // Quick Edit's answer is the same row.
        assert_eq!(saved_row(&Role(role), &hello(), &POST, "", false), ours);
    }
    // A page is as deep as its parents, a missing one counted.
    let page = Post {
        post_type: "page".into(),
        parent: 999,
        ..hello()
    };
    let columns = columns(&PAGE, "", false);
    let deep = row(
        &Role("administrator"),
        (&PAGE, &page),
        (&columns, &[]),
        "",
        false,
        Level::Flat(1),
    );
    assert_eq!(
        saved_row(&Role("administrator"), &page, &PAGE, "", false),
        deep
    );
}

/// A class a `post_class` callback adds cannot leave the row's attribute.
#[test]
fn a_row_escapes_the_classes_a_filter_gives() {
    let post = Post {
        status: "x\" onmouseover=\"y".into(),
        ..hello()
    };
    let columns = columns(&POST, "", false);
    let row = row(
        &Role("administrator"),
        (&POST, &post),
        (&columns, &[]),
        "",
        false,
        Level::Flat(0),
    );
    assert!(row.contains("status-x&quot; onmouseover=&quot;y"), "{row}");
    assert!(!row.contains("onmouseover=\"y"));
}

#[test]
fn quick_edit_filters_the_taxonomies_in_registration_order() {
    let hook = "quick_edit_show_taxonomy";
    let form = |value| {
        hyscribe_testkit::hooks::recorded(&[(hook, value)], || {
            inline_edit(
                &Role("administrator"),
                &POST,
                &hello(),
                (&columns(&POST, "", false), 7),
                "",
                false,
            )
        })
    };
    let (hidden, fired) = form(Value::Int(0));
    assert!(!hidden.contains("tax_input[post_tag]"));
    assert!(!hidden.contains("post_category[]"));
    let calls: Vec<_> = fired
        .into_iter()
        .filter(|(name, ..)| name == hook)
        .collect();
    let expected = [
        ("category", true),
        ("post_tag", true),
        ("post_format", false),
    ];
    assert_eq!(calls.len(), expected.len());
    for ((_, value, args), (name, shown)) in calls.into_iter().zip(expected) {
        assert_eq!(value, Value::Bool(shown));
        assert_eq!(
            args,
            [Value::String(name.into()), Value::String(b"post".to_vec())]
        );
    }
    let (shown, _) = form(Value::Int(1));
    assert!(shown.contains("tax_input[post_format]"));
    assert!(shown.contains("tax_input[post_tag]"));
    assert!(shown.contains("post_category[]"));
}

#[test]
fn quick_edit_asks_about_the_formats_of_posts_alone() {
    let hook = "quick_edit_show_taxonomy";
    let (_, fired) = hyscribe_testkit::hooks::recorded(&[(hook, Value::Int(1))], || {
        inline_edit(
            &Role("administrator"),
            &PAGE,
            &hello(),
            (&columns(&PAGE, "", false), 7),
            "",
            false,
        )
    });
    assert!(fired.iter().all(|(name, ..)| name != hook));
}

#[test]
fn inline_editors_are_php_s() {
    for role in ["administrator", "editor", "author", "contributor"] {
        let page = golden(role);
        let start = page.find("\t\t<form method=\"get\">").unwrap();
        let rest = page.get(start..).unwrap();
        let php = rest
            .get(..rest.find("\t\t</form>\n").unwrap() + 10)
            .unwrap();
        let ours = inline_edit(
            &Role(role),
            &POST,
            &hello(),
            (&columns(&POST, "", false), 7),
            "",
            false,
        );
        assert!(ours == php, "{role}: {}", first_difference(php, &ours));
    }
}

#[test]
fn the_list_is_php_s() {
    for role in ["administrator", "editor", "author", "contributor"] {
        let page = golden(role);
        let start = page.find("<div class=\"wrap\">").unwrap();
        let rest = page.get(start..).unwrap();
        let php = rest
            .get(
                ..rest
                    .find("\n<div class=\"clear\"></div></div><!-- wpbody-content -->")
                    .unwrap(),
            )
            .unwrap();
        let listing = Listing {
            posts: vec![hello()],
            total: 1,
            counts: vec![("publish".into(), 1)],
            own: 1,
            sticky: 0,
            own_only: !Role(role).can("edit_others_posts"),
            user: 1,
            filter: String::new(),
            base: true,
            page: 1,
            pages: 1,
            orderby: None,
            order: None,
            mode: "list".into(),
            ..Listing::default()
        };
        let url = format!("{}/hs-admin/edit", crate::tests::SITE);
        let ours = list_content(
            &Role(role),
            &listing,
            (&columns(&POST, "", false), &[]),
            (&url, crate::tests::SITE),
            "/hs-admin/edit",
        );
        assert!(ours == php, "{role}: {}", first_difference(php, &ours));
    }
}

#[test]
fn the_page_is_php_s() {
    for role in ["administrator", "editor", "author", "contributor"] {
        let php = golden(role);
        let ours = page(edit(
            &Role(role),
            &ListArgs {
                base: true,
                ..ListArgs::default()
            },
            &format!("{}/hs-admin/edit", crate::tests::SITE),
            crate::tests::SITE,
            "/hs-admin/edit",
            &crate::admin_bar::Browser {
                user_agent: b"Mozilla/5.0 (X11; Linux x86_64)",
                mobile_hint: None,
                isolated: false,
            },
        ));
        assert!(ours == php, "{role}: {}", first_difference(&php, &ours));
    }
}

/// Every page of `reference/posts-list/golden.sh`.
#[test]
fn variants_are_php_s() {
    let golden = include_str!("../../tests/golden/posts-list.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let (variant, query) = f[0].split_once('?').unwrap_or((f[0], ""));
        let variant = if variant == "content" {
            "posts"
        } else {
            variant
        };
        let arg = |name: &str| {
            query
                .split('&')
                .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
                .map(String::from)
        };
        // The filters `main_query()` makes of the request.
        let category = |terms: Vec<u64>| TermFilter {
            taxonomy: "category".into(),
            terms,
            exclude: false,
        };
        let (terms, cat) = match query {
            "cat=301" => (vec![category(vec![301, 302])], "301"),
            "cat=0" | "cat=00" => (Vec::new(), "0"),
            "category_name=local" => (vec![category(vec![302])], "302"),
            "tag=php" | "post_format=aside" => {
                let (taxonomy, id) = if query == "tag=php" {
                    ("post_tag", 304)
                } else {
                    ("post_format", 305)
                };
                let filter = TermFilter {
                    taxonomy: taxonomy.into(),
                    terms: vec![id],
                    exclude: false,
                };
                (vec![filter], "")
            }
            _ => (Vec::new(), ""),
        };
        let m = arg("m").unwrap_or_default();
        // The search as `main_query()` reads it.
        let search =
            arg("s").map(|s| String::from_utf8(hyscribe_phpser::urldecode(s.as_bytes())).unwrap());
        let sentence = search.clone().unwrap_or_default();
        let filters = PostQuery {
            search: match &search {
                Some(s) if arg("sentence").is_some() => vec![s.clone()],
                Some(s) => hyscribe_render::search_terms(s),
                None => Vec::new(),
            },
            exact: arg("exact").is_some(),
            search_count: match &search {
                Some(_) if arg("sentence").is_some() => 1,
                Some(s) => hyscribe_render::search_count(s),
                None => 1,
            },
            sentence,
            terms,
            year: m.get(..4).and_then(|y| y.parse().ok()),
            month: m.get(4..6).and_then(|m| m.parse().ok()),
            ..PostQuery::default()
        };
        let flag = |name| arg(name).is_some_and(|v| v == "1");
        // `is_base_request()`: no argument but `paged`, or only the post type
        // or a view mode.
        let named: Vec<&str> = query
            .split('&')
            .filter(|pair| !pair.is_empty() && !pair.starts_with("paged="))
            .collect();
        let alone = |pair: &str| pair.starts_with("post_type=") || pair.starts_with("mode=");
        let args = ListArgs {
            post_type: arg("post_type")
                .and_then(|name| PostType::named(name.as_bytes(), Vec::new()))
                .unwrap_or_default(),
            status: arg("post_status").unwrap_or_default(),
            orderby: arg("orderby").map(|o| o.replace('+', " ")),
            order: arg("order"),
            paged: arg("paged"),
            search,
            mode: arg("mode"),
            settings: (variant == "excerpt").then(|| "posts_list_mode=excerpt".to_string()),
            author: arg("author"),
            all_posts: arg("all_posts"),
            show_sticky: flag("show_sticky"),
            m,
            post_format: arg("post_format").unwrap_or_default(),
            cat: cat.into(),
            filters,
            base: named.is_empty() || named.len() == 1 && alone(named[0]),
            ..ListArgs::default()
        };
        let role: &'static str = Box::leak(format!("{variant}:{}", f[1]).into_boxed_str());
        let recorded = String::from_utf8(unhex(f[2])).unwrap();
        // The request's path and query, slashed as `wp_magic_quotes()` does.
        let path = if query.is_empty() {
            "/hs-admin/edit".to_string()
        } else {
            let path = format!("/hs-admin/edit?{query}");
            String::from_utf8(hyscribe_phpser::addslashes(path.as_bytes())).unwrap()
        };
        // The canonical URL, rebuilt as `remove_query_arg()` rebuilds it,
        // on the host `h9host` asks with.
        let host = if variant == "h9host" {
            "http://admin.test:8081"
        } else {
            crate::tests::SITE
        };
        let url = format!("{host}{path}");
        let canonical = hyscribe_phpser::remove_query_arg(&[b"message"], url.as_bytes());
        let ours = edit(
            &Role(role),
            &args,
            &String::from_utf8(canonical).unwrap(),
            host,
            &path,
            &crate::admin_bar::Browser {
                user_agent: b"Mozilla/5.0 (X11; Linux x86_64)",
                mobile_hint: None,
                isolated: false,
            },
        );
        let (php, ours) = match recorded.strip_prefix("302\t") {
            Some(to) => (hs_admin_page(to), redirect(ours)),
            None => (hs_admin_page(&recorded), page(ours)),
        };
        if ours != php {
            failures.push(format!("{role}?{query}: {}", first_difference(&php, &ours)));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The page of an answer, empty for any other.
fn page(answer: Option<Answer>) -> String {
    match answer {
        Some(Answer::Page(page)) => page,
        _ => String::new(),
    }
}

/// Where an answer redirects, empty for any other.
fn redirect(answer: Option<Answer>) -> String {
    match answer {
        Some(Answer::Redirect(to)) => to,
        _ => String::new(),
    }
}

/// A user who may not edit posts is refused.
#[test]
fn subscribers_may_not_list_posts() {
    let page = edit(
        &Role("subscriber"),
        &ListArgs::default(),
        &format!("{}/hs-admin/edit", crate::tests::SITE),
        crate::tests::SITE,
        "/hs-admin/edit",
        &crate::admin_bar::Browser {
            user_agent: b"Mozilla/5.0 (X11; Linux x86_64)",
            mobile_hint: None,
            isolated: false,
        },
    );
    assert!(matches!(page, Some(Answer::Denied(_))));
}

/// `touch_time()` of a draft never dated shows the time now.
#[test]
fn undated_drafts_take_the_time_now() {
    let draft = Post {
        status: "draft".into(),
        date: "2026-01-02 03:04:05".into(),
        date_gmt: "0000-00-00 00:00:00".into(),
        ..Post::default()
    };
    let fields = post_touch_time(&draft, Zone::Utc, 1_794_500_000);
    for field in [
        "value=\"11\" data-text=\"Nov\"  selected='selected'",
        "name=\"jj\" value=\"12\"",
        "name=\"aa\" value=\"2026\"",
        "name=\"hh\" value=\"16\"",
        "name=\"mn\" value=\"13\"",
        "name=\"ss\" value=\"20\"",
    ] {
        assert!(fields.contains(field), "{field}: {fields}");
    }
    let empty = Post {
        date_gmt: String::new(),
        ..draft
    };
    assert_eq!(post_touch_time(&empty, Zone::Utc, 1_794_500_000), fields);
}

/// Moving to the Trash is offered only to those who may delete posts.
#[test]
fn the_trash_needs_delete_posts() {
    let listing = Listing {
        posts: vec![hello()],
        total: 1,
        counts: Vec::new(),
        own: 0,
        sticky: 0,
        own_only: false,
        user: 1,
        filter: String::new(),
        base: true,
        page: 1,
        pages: 1,
        orderby: None,
        order: None,
        mode: "list".into(),
        ..Listing::default()
    };
    let nav = |role| {
        let site = Role(role);
        tablenav(
            &site,
            &listing,
            "bottom",
            &Nav::new(&site, &listing),
            String::new(),
        )
    };
    assert!(nav("contributor").contains("value=\"trash\""));
    assert!(!nav("nobody").contains("value=\"trash\""));
}

/// A post scheduled for this very second is not missed yet.
#[test]
fn a_post_due_now_is_scheduled() {
    let post = Post {
        status: "future".into(),
        date: "2026-11-12 16:13:20".into(),
        ..Post::default()
    };
    assert_eq!(
        column_date(&Role("administrator"), &post),
        "Scheduled<br />2026/11/12 at 4:13 pm"
    );
}

/// A dated draft keeps its date in Quick Edit.
#[test]
fn dated_drafts_keep_their_date() {
    let draft = Post {
        status: "draft".into(),
        date: "2026-01-02 03:04:05".into(),
        date_gmt: "2026-01-02 03:04:05".into(),
        ..Post::default()
    };
    assert!(post_touch_time(&draft, Zone::Utc, 1_794_500_000).contains("name=\"jj\" value=\"02\""));
}

/// A user without posts gets no Mine link.
#[test]
fn no_posts_no_mine_link() {
    let listing = Listing {
        posts: Vec::new(),
        total: 1,
        counts: vec![("publish".into(), 1)],
        own: 0,
        sticky: 0,
        own_only: false,
        user: 1,
        filter: String::new(),
        base: true,
        page: 1,
        pages: 1,
        orderby: None,
        order: None,
        mode: "list".into(),
        ..Listing::default()
    };
    assert!(
        status_views(&listing)
            .iter()
            .all(|view| view.class != "mine")
    );
}

/// Only private posts are limited to the user's own.
#[test]
fn only_private_posts_are_the_user_s_own() {
    let statuses = all_statuses(&Role("author"), &POST);
    let limited: Vec<&str> = statuses
        .iter()
        .filter(|filter| filter.author == Some(1))
        .map(|filter| filter.status.as_str())
        .collect();
    assert_eq!(limited, ["private"]);
}

/// An untitled post's excerpt stays hidden behind its password.
#[test]
fn protected_posts_show_no_excerpt() {
    let protected = Post {
        password: b"secret".to_vec(),
        excerpt: b"Hidden words".to_vec(),
        ..hello()
    };
    let untitled = Post {
        title: Vec::new(),
        ..protected.clone()
    };
    assert_eq!(
        no_title_excerpt(&Role("administrator"), &untitled, false),
        ""
    );
    let open = Post {
        password: Vec::new(),
        ..untitled
    };
    assert_eq!(
        no_title_excerpt(&Role("administrator"), &open, false),
        "Hidden words"
    );
    // The extended view shows the excerpt under the title instead.
    assert_eq!(no_title_excerpt(&Role("administrator"), &open, true), "");
}

/// `WP_Query`'s `author`: cleaned, sorted, and leaving out wins.
#[test]
fn authors_are_read_as_wp_query_reads_them() {
    assert_eq!(author_ids("abc"), None);
    assert_eq!(author_ids(""), None);
    assert_eq!(author_ids("00"), None);
    assert_eq!(author_ids("3, 1x,3"), Some(vec![1, 3]));
    assert_eq!(author_lists(&[1, 3]), (vec![1, 3], Vec::new()));
    assert_eq!(author_lists(&[0, 1]), (Vec::new(), vec![0]));
    assert_eq!(author_lists(&[-2, 1]), (Vec::new(), vec![2]));
}

/// The All view is current only for a request with no filter.
#[test]
fn the_status_is_read_as_php_reads_it() {
    let listing = Listing {
        posts: Vec::new(),
        total: 0,
        counts: Vec::new(),
        own: 0,
        sticky: 0,
        own_only: false,
        user: 1,
        filter: String::new(),
        base: false,
        page: 1,
        pages: 1,
        orderby: None,
        order: None,
        mode: "list".into(),
        ..Listing::default()
    };
    assert!(!status_views(&listing)[0].current);
}

/// The test site's relevance follows `parse_search_order()`'s ranks.
#[test]
fn the_test_site_ranks_searches() {
    use super::content::rank;
    let post = |title: &str, excerpt: &str, content: &str| Post {
        title: title.as_bytes().to_vec(),
        excerpt: excerpt.as_bytes().to_vec(),
        content: content.as_bytes().to_vec(),
        ..Post::default()
    };
    let query = |search: &[&str], sentence: &str| PostQuery {
        search: search.iter().map(|term| (*term).to_string()).collect(),
        sentence: sentence.into(),
        search_count: search.len(),
        ..PostQuery::default()
    };
    let two = query(&["red", "fox"], "red fox");
    let cases = [
        (post("A red fox", "", ""), 1),
        (post("Fox, red", "", ""), 2),
        (post("Red", "", ""), 3),
        (post("", "A red fox", ""), 4),
        (post("", "", "A red fox"), 5),
        (post("", "", ""), 6),
    ];
    for (post, rank_of) in cases {
        assert_eq!(rank(&post, &two), rank_of);
    }
    let left_out = query(&["red", "-fox"], "red -fox");
    assert_eq!(rank(&post("", "red -fox", ""), &left_out), 6);
    let one = query(&["red"], "red");
    assert_eq!(
        (
            rank(&post("Red", "", ""), &one),
            rank(&post("", "", ""), &one)
        ),
        (0, 1)
    );
}

/// A search is ranked first unless another order is asked; `relevance`
/// and `0` ask for none.
#[test]
fn searches_rank_unless_ordered_otherwise() {
    let query = PostQuery {
        search: vec!["red".into()],
        ..PostQuery::default()
    };
    let first = |orderby: Option<&str>| {
        let args = ListArgs {
            orderby: orderby.map(String::from),
            ..ListArgs::default()
        };
        let (orderby, tree) = list_orderby(&POST, &args);
        sort(&args, &query, &orderby, tree)
            .first()
            .map(|(column, _)| *column)
    };
    for orderby in [None, Some("0"), Some("relevance")] {
        assert_eq!(first(orderby), Some(OrderBy::Relevance), "{orderby:?}");
    }
    assert_eq!(first(Some("title")), Some(OrderBy::Title));
}

/// `get_search_query()` of a search over 1600 bytes is empty.
#[test]
fn long_searches_show_empty() {
    let listing = Listing {
        posts: vec![hello()],
        total: 1,
        pages: 1,
        page: 1,
        search: Some("x".repeat(1601)),
        mode: "list".into(),
        ..Listing::default()
    };
    let url = format!("{}/hs-admin/edit", crate::tests::SITE);
    let page = list_content(
        &Role("administrator"),
        &listing,
        (&columns(&POST, "", false), &[]),
        (&url, crate::tests::SITE),
        "/hs-admin/edit",
    );
    assert!(page.contains("Search results for: <strong></strong>"));
}

/// `get_user_setting()`: the cookie when sent, cleaned and needing an `=`
/// after its first character; else the stored option.
#[test]
fn user_settings_are_read_as_php_reads_them() {
    let stored = Role("settings:administrator");
    let mode = |cookie| user_setting(&stored, cookie, "posts_list_mode");
    assert_eq!(mode(None).as_deref(), Some("excerpt"));
    assert_eq!(mode(Some("posts_list_mode=list")).as_deref(), Some("list"));
    assert_eq!(mode(Some("=x&posts_list_mode=list")), None);
    assert_eq!(mode(Some("posts_list_mode")), None);
    assert_eq!(
        mode(Some("posts_list_mode=ex cerpt!")).as_deref(),
        Some("excerpt")
    );
    assert_eq!(
        user_setting(&Role("administrator"), None, "posts_list_mode"),
        None
    );
}

/// With no published pages of the type there is no parent menu.
#[test]
fn no_published_pages_leave_no_parent_menu() {
    assert_eq!(
        page_options(&published(&Role("empty:administrator"), &POST), ""),
        ""
    );
    assert_eq!(parent_dropdown("", false), "");
    // An untitled one is named by its ID.
    let options = page_options(&published(&Role("posts:administrator"), &POST), "");
    assert!(options.contains("value=\"308\">#308 (no title)</option>"));
    // By order, then title.
    let at = |id: &str| options.find(&format!("value=\"{id}\"")).unwrap();
    assert!(at("308") < at("311") && at("311") < at("1"));
}

/// A page that is its own parent is a top one; orphans are paged too.
#[test]
fn trees_take_self_parents_to_the_top_and_page_orphans() {
    let page = |id, parent| Post {
        id,
        parent,
        post_type: "page".into(),
        ..Post::default()
    };
    let rows = |per_page| -> Vec<(u64, u64, usize)> {
        let pages = vec![page(1, 1), page(2, 99), page(3, 99)];
        tree_rows(&Role("administrator"), pages, 1, per_page, false)
            .iter()
            .map(|(post, level)| (post.id, post.parent, *level))
            .collect()
    };
    assert_eq!(rows(2), [(1, 0, 0), (2, 99, 0)]);
    assert_eq!(rows(3), [(1, 0, 0), (2, 99, 0), (3, 99, 0)]);
    // A subtree's parent that cannot be read is left out.
    let pages = vec![page(10, 0), page(11, 10)];
    let rows = tree_rows(&Role("administrator"), pages, 2, 1, false);
    assert_eq!(
        rows.iter()
            .map(|(post, level)| (post.id, *level))
            .collect::<Vec<_>>(),
        [(11, 1)]
    );
}

/// Values are not read for placeholders, and a lone `%` is kept.
#[test]
fn templates_fill_in_one_pass() {
    let values = [("a", "%b%".to_string()), ("b", "B".to_string())];
    assert_eq!(fill("1% %a% %b% %c %a b", &values), "1% %b% B %c %a b");
}

/// Ancestors stop at the top, at one missing, and where they loop, back to
/// the post or not.
#[test]
fn ancestors_stop_where_php_s_do() {
    let page = |id, parent| Post {
        id,
        parent,
        ..Post::default()
    };
    let pages = [
        page(1, 0),
        page(2, 1),
        page(3, 2),
        page(5, 6),
        page(6, 5),
        page(7, 8),
        page(8, 7),
    ];
    let lookup = |id| pages.iter().find(|page| page.id == id).cloned();
    assert_eq!(ancestors(&lookup, &page(3, 2)), [2, 1]);
    assert_eq!(ancestors(&lookup, &page(4, 9)), [9]);
    assert_eq!(ancestors(&lookup, &page(5, 6)), [6]);
    assert_eq!(ancestors(&lookup, &page(4, 7)), [7, 8]);
    assert_eq!(ancestors(&lookup, &page(1, 1)), Vec::<u64>::new());
}

/// Without months to filter by, the Pages list has no Filter button.
#[test]
fn nothing_to_filter_shows_no_filter_button() {
    let args = ListArgs {
        post_type: PAGE,
        status: "trash".into(),
        ..ListArgs::default()
    };
    let page = page(edit(
        &Role("administrator"),
        &args,
        &format!("{}/hs-admin/edit", crate::tests::SITE),
        crate::tests::SITE,
        "/hs-admin/edit",
        &crate::admin_bar::Browser {
            user_agent: b"Mozilla/5.0 (X11; Linux x86_64)",
            mobile_hint: None,
            isolated: false,
        },
    ));
    assert!(page.contains("No pages found in Trash."));
    assert!(!page.contains("post-query-submit"));
}

/// A preview link takes the site URL's scheme, as `set_url_scheme()` gives
/// it the admin's (the other way round in the `h9home` golden).
#[test]
fn previews_take_the_admin_s_scheme() {
    let draft = Post {
        id: 301,
        status: "draft".into(),
        post_type: "post".into(),
        ..Post::default()
    };
    let site = Role("h9ssl:administrator");
    let link = preview_link(&site, &draft, &site.permalink(&draft), &[]);
    assert_eq!(link, b"https://127.0.0.1:8081/?p=301&preview=true");
}

/// A list's own form sent back goes to the list without its nonce and
/// referer, and an author is refused the pages list as the screen refuses.
#[test]
fn a_form_sent_back_is_redirected() {
    let browser = crate::admin_bar::Browser {
        user_agent: b"Mozilla/5.0 (X11; Linux x86_64)",
        mobile_hint: None,
        isolated: false,
    };
    let uri = "/hs-admin/edit?s=a\\'b&_wpnonce=n&_wp_http_referer=%2Fhs-admin%2Fedit&action=-1";
    let args = ListArgs {
        sent_back: true,
        ..ListArgs::default()
    };
    let to = redirect(edit(
        &Role("editor"),
        &args,
        &format!("{}{uri}", crate::tests::SITE),
        crate::tests::SITE,
        uri,
        &browser,
    ));
    assert_eq!(to, "/hs-admin/edit?s=a%27b&action=-1");
    let pages = ListArgs {
        post_type: PostType::named(b"page", Vec::new()).unwrap(),
        sent_back: true,
        ..ListArgs::default()
    };
    let answer = edit(
        &Role("author"),
        &pages,
        &format!("{}{uri}", crate::tests::SITE),
        crate::tests::SITE,
        uri,
        &browser,
    );
    let Some(Answer::Denied(message)) = answer else {
        panic!("{answer:?}");
    };
    assert!(message.contains("not allowed to edit posts in this post type"));
}

/// A core type's list has core's taxonomies, then those the extensions
/// registered for it alone.
#[test]
fn a_type_has_the_taxonomies_registered_for_it() {
    let own = |name: &str, kind: &str| hyscribe_model::hooks::RegisteredTaxonomy {
        name: name.into(),
        object_types: vec![kind.into()],
        args: hyscribe_phpser::Value::Array(Vec::new()),
    };
    let taxonomies = vec![own("ext_topic", "post"), own("ext_shelf", "page")];
    let hooks = hyscribe_testkit::hooks::registered(Vec::new(), taxonomies);
    let names = |kind: &PostType| -> Vec<String> {
        let taxonomies = hyscribe_model::hooks::scoped(&hooks, || kind.taxonomies());
        taxonomies.into_iter().map(|own| own.name).collect()
    };
    assert_eq!(names(&POST), ["category", "post_tag", "ext_topic"]);
    assert_eq!(names(&PAGE), ["ext_shelf"]);
}

/// The list names a post's parent to those who may read it only, where PHP
/// names it to all.
#[test]
fn an_unreadable_parent_is_not_named() {
    // Post 302 is another user's, pending review.
    let child = Post {
        id: 77,
        parent: 302,
        ..hello()
    };
    let columns = columns(&POST, "", false);
    let shown = |role, level| {
        let kinds = (&columns[..], &[][..]);
        row(&Role(role), (&POST, &child), kinds, "", false, level)
    };
    for level in [Level::Tree(0), Level::Flat(0)] {
        let hidden = shown("posts:author", level);
        assert!(hidden.contains("Child of (Private post)"), "{hidden}");
        assert!(!hidden.contains("Pending review"), "{hidden}");
        let named = shown("posts:editor", level);
        assert!(named.contains("Child of Pending review"), "{named}");
    }
    let parents = shown("posts:author", Level::Tree(0));
    assert!(
        parents.contains("| Parent Page: (Private post)"),
        "{parents}"
    );
}
