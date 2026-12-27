// SPDX-License-Identifier: AGPL-3.0-or-later

//! The archive, term, author and link tags of `classic/archives.rs`, over
//! the answers PHP recorded for them (`theme-tags-*.tsv`): the page links of
//! each address, the date links, the titles and descriptions of a term, the
//! author and privacy policy links and the comments number.

use super::*;
use crate::site::{Archive, Taxonomy};

use super::super::archives::is_nav_menu;

const HOME: &[u8] = b"http://127.0.0.1:8081";

/// What `run` makes of `request` over `site`, with the global post set up.
fn view<R>(
    site: &Fixture,
    request: &Request,
    run: impl FnOnce(&mut Classic, &Scope<'_>) -> R,
) -> R {
    let theme = crate::theme::load("twentytwentyfive", None);
    let scope = Scope {
        theme: &theme,
        site,
        request,
        supports: &|_| false,
        menus: &[],
        sidebars: &[],
        theme_json: false,
        global: None,
        has_template: &|_| false,
        custom_background: &|| Ok(false),
        header: &|| None,
        mods: &|_, default| Ok(default),
        default_headers: &[],
    };
    let mut page = classic();
    if !request.posts.is_empty() {
        page.the_post();
    }
    run(&mut page, &scope)
}

pub(super) fn site() -> Fixture {
    Fixture {
        home: HOME,
        ..Fixture::default()
    }
}

/// The value of a tag, `None` for PHP's null.
fn got(site: &Fixture, request: &Request, name: &str, args: &[Value]) -> Option<String> {
    match view(site, request, |page, scope| page.get(scope, name, args)) {
        Ok(Value::Null) => None,
        Ok(value) => Some(String::from_utf8(value.to_php_string()).unwrap()),
        Err(Unserved) => Some("unserved".into()),
    }
}

/// The links of the page after and before, over the addresses of the
/// recorded pages: `get_next_posts_link()` and `get_previous_posts_link()`.
#[test]
fn the_page_links_follow_the_address_and_the_page() {
    let link =
        |href: &str, label: &str| format!("<a href=\"http://127.0.0.1:8081{href}\" >{label}</a>");
    let next = "Next Page &raquo;";
    let more = "More <b>posts</b>";
    let previous = "&laquo; Previous Page";
    let max = |at: i64| vec![text(more), Value::Int(at)];
    let (plain, pretty) = (false, true);
    let n = "get_next_posts_link";
    let p = "get_previous_posts_link";
    // (pretty, address, page asked, pages, tag, arguments, answer)
    type Row = (
        bool,
        &'static str,
        u64,
        u64,
        &'static str,
        Vec<Value>,
        Option<String>,
    );
    let rows: Vec<Row> = vec![
        (
            plain,
            "/?author=750",
            0,
            3,
            n,
            vec![],
            Some(link("/?author=750&#038;paged=2", next)),
        ),
        (
            plain,
            "/?author=750&paged=2",
            2,
            3,
            n,
            vec![],
            Some(link("/?author=750&#038;paged=3", next)),
        ),
        (plain, "/?author=750&paged=2", 2, 2, n, vec![], None),
        (
            plain,
            "/?author=750",
            1,
            2,
            n,
            vec![],
            Some(link("/?author=750&#038;paged=2", next)),
        ),
        (
            plain,
            "/?author=750",
            0,
            3,
            n,
            vec![Value::Null],
            Some(link("/?author=750&#038;paged=2", next)),
        ),
        (
            plain,
            "/?preview=true",
            0,
            0,
            n,
            max(2),
            Some(link("/?preview=true&#038;paged=2", more)),
        ),
        (plain, "/?author=750&paged=2", 2, 0, n, max(2), None),
        (
            plain,
            "/?author=750&paged=2",
            2,
            0,
            n,
            max(3),
            Some(link("/?author=750&#038;paged=3", more)),
        ),
        (
            plain,
            "/?page_id=2&cpage=1",
            0,
            0,
            n,
            max(2),
            Some(link("/?page_id=2&#038;cpage=1&#038;paged=2", more)),
        ),
        (
            plain,
            "/?m=2026&cat=1&paged=1",
            1,
            0,
            n,
            max(2),
            Some(link("/?m=2026&#038;cat=1&#038;paged=2", more)),
        ),
        (pretty, "/", 0, 0, n, max(2), Some(link("/page/2/", more))),
        (
            pretty,
            "/author/quiet/",
            0,
            0,
            n,
            max(2),
            Some(link("/author/quiet/page/2/", more)),
        ),
        (
            pretty,
            "/?s=hello",
            0,
            0,
            n,
            max(2),
            Some(link("/page/2/?s=hello", more)),
        ),
        (
            plain,
            "/?paged=02",
            2,
            0,
            p,
            vec![],
            Some(link("/", previous)),
        ),
        (
            plain,
            "/?s=hello&paged=2",
            2,
            0,
            p,
            vec![],
            Some(link("/?s=hello", previous)),
        ),
        (
            plain,
            "/?paged=2&s=",
            2,
            0,
            p,
            vec![],
            Some(link("/?s", previous)),
        ),
        (
            plain,
            "/?m=202610&paged=2",
            2,
            0,
            p,
            vec![],
            Some(link("/?m=202610", previous)),
        ),
        (
            plain,
            "/?author=750&paged=2",
            2,
            0,
            p,
            vec![text("Back & forth")],
            Some(link("/?author=750", "Back &#038; forth")),
        ),
        (
            plain,
            "/?author=750&paged=2",
            2,
            0,
            p,
            vec![Value::Null],
            Some(link("/?author=750", previous)),
        ),
        (
            pretty,
            "/author/jane-doe/page/3/",
            3,
            0,
            p,
            vec![],
            Some(link("/author/jane-doe/page/2/", previous)),
        ),
        (plain, "/?author=750", 0, 0, p, vec![], None),
        (plain, "/?author=750", 1, 0, p, vec![], None),
    ];
    for (pretty, uri, paged, pages, name, args, shown) in rows {
        let mut fixture = site();
        if pretty {
            fixture
                .options
                .insert("permalink_structure", b"/%postname%/");
        }
        let request = Request {
            uri: uri.into(),
            paged,
            max_pages: pages,
            ..Request::default()
        };
        assert_eq!(
            got(&fixture, &request, name, &args),
            shown,
            "{pretty} {uri} {name}"
        );
    }
    // A post shown on its own has no page after or before.
    let single = Request {
        uri: "/?p=1".into(),
        posts: vec![post(1, "post")],
        singular: true,
        paged: 2,
        max_pages: 5,
        ..Request::default()
    };
    assert_eq!(got(&site(), &single, n, &max(5)), None);
    assert_eq!(got(&site(), &single, p, &[]), None);
}

/// The printing tags give what the `get_` ones do, with their own labels.
#[test]
fn the_printed_page_links_are_the_links_or_nothing() {
    let shown = |uri: &str, paged: u64, name: &str, label: &str| {
        let request = Request {
            uri: uri.into(),
            paged,
            max_pages: 3,
            ..Request::default()
        };
        let printed = view(&site(), &request, |page, scope| {
            page.print(scope, (name, &[text(label)]))
        });
        String::from_utf8(printed.unwrap()).unwrap()
    };
    let arrow = "Next <span class=\"meta-nav\">&rarr;</span>";
    let back = "<span class=\"meta-nav\">&larr;</span> Previous";
    assert_eq!(
        shown("/?author=750", 0, "next_posts_link", arrow),
        format!("<a href=\"http://127.0.0.1:8081/?author=750&#038;paged=2\" >{arrow}</a>")
    );
    assert_eq!(
        shown("/?author=750&paged=2", 2, "previous_posts_link", back),
        format!("<a href=\"http://127.0.0.1:8081/?author=750\" >{back}</a>")
    );
    assert_eq!(shown("/?author=750", 0, "previous_posts_link", back), "");
    assert_eq!(shown("/?author=750", 3, "next_posts_link", arrow), "");
}

/// The year, month and day links, with their filters.
#[test]
fn the_date_links_are_the_archives_and_run_their_filters() {
    let request = Request::default();
    let links = [
        ("get_year_link", vec![Value::Int(2026)], "/?m=2026"),
        (
            "get_month_link",
            vec![Value::Int(2026), Value::Int(3)],
            "/?m=202603",
        ),
        (
            "get_day_link",
            vec![Value::Int(2026), Value::Int(11), Value::Int(2)],
            "/?m=20261102",
        ),
    ];
    for (name, args, href) in links {
        let shown = format!("http://127.0.0.1:8081{href}");
        assert_eq!(got(&site(), &request, name, &args), Some(shown), "{name}");
        // The filter of the link is run with the numbers asked for.
        let hook = name.replace("get_", "");
        let answer = [(hook.as_str(), text("filtered"))];
        let (filtered, fired) =
            hyscribe_testkit::hooks::recorded(&answer, || got(&site(), &request, name, &args));
        assert_eq!(filtered, Some("filtered".into()), "{name}");
        let own: Vec<_> = fired.iter().filter(|call| call.0 == hook).collect();
        assert_eq!(own.len(), 1, "{name}");
        assert_eq!(own[0].2, args, "{name}");
    }
    // Missing, zero or extra numbers are not served.
    for (name, args) in [
        ("get_year_link", vec![]),
        ("get_year_link", vec![Value::Int(0)]),
        ("get_month_link", vec![Value::Int(2026)]),
        ("get_month_link", vec![Value::Int(2026), Value::Int(0)]),
        ("get_day_link", vec![Value::Int(2026), Value::Int(1)]),
        (
            "get_day_link",
            vec![Value::Int(2026), Value::Int(1), Value::Int(-1)],
        ),
    ] {
        assert_eq!(
            got(&site(), &request, name, &args),
            Some("unserved".into()),
            "{name}"
        );
    }
}

/// A category archive's title and description, and what another page has.
#[test]
fn a_term_archive_names_and_describes_its_term() {
    let note = "A \"quoted\" <b>note</b> & more.\n\nSecond <script>x</script> paragraph.";
    let described = "<p>A &#8220;quoted&#8221; <b>note</b> &#038; more.</p>\n<p>Second <script>x</script> paragraph.</p>\n";
    let term = |name: &str| Term {
        id: 1,
        name: name.into(),
        slug: name.to_lowercase().into(),
        description: note.into(),
        ..Term::default()
    };
    let title = |request: &Request| {
        let args = [text("Term: "), Value::Bool(false)];
        got(&site(), request, "single_term_title", &args)
    };
    let archive = |archive: Archive| Request {
        archive: Some(archive),
        ..Request::default()
    };
    let category = archive(Archive::Term(
        Taxonomy::Category,
        Some(term("Uncategorized")),
    ));
    assert_eq!(title(&category), Some("Term: Uncategorized".into()));
    assert_eq!(
        got(&site(), &category, "term_description", &[]),
        Some(described.into())
    );
    let printed = view(&site(), &category, |page, scope| {
        page.print(scope, ("the_archive_description", &[]))
    });
    assert_eq!(printed, Ok(described.as_bytes().to_vec()));
    // A name goes through the title filters of a category, a tag and a
    // format, but a taxonomy of an extension's is as it is.
    let fish = term("Fish & \"Chips\"");
    let cases = [
        (
            Archive::Term(Taxonomy::Category, Some(fish.clone())),
            "Fish &#038; &#8220;Chips&#8221;",
        ),
        (
            Archive::Term(Taxonomy::Tag, Some(fish.clone())),
            "Fish &#038; &#8220;Chips&#8221;",
        ),
        (
            Archive::Term(Taxonomy::Format, Some(fish.clone())),
            "Fish & \"Chips\"",
        ),
        (
            Archive::Custom("genre".into(), b"Genre".to_vec(), Some(fish.clone())),
            "Fish & \"Chips\"",
        ),
    ];
    for (kind, shown) in cases {
        let request = archive(kind);
        let args = [Value::Null, Value::Bool(false)];
        assert_eq!(
            got(&site(), &request, "single_term_title", &args),
            Some(shown.into())
        );
    }
    // An empty name, no term and another page have no title and no text.
    let nameless = archive(Archive::Term(Taxonomy::Category, Some(term(""))));
    assert_eq!(title(&nameless), None);
    let missing = archive(Archive::Term(Taxonomy::Category, None));
    assert_eq!(title(&missing), None);
    assert_eq!(
        got(&site(), &missing, "term_description", &[]),
        Some(String::new())
    );
    let month = archive(Archive::Month);
    assert_eq!(title(&month), None);
    assert_eq!(
        got(&site(), &month, "term_description", &[]),
        Some(String::new())
    );
    // A term asked for by its ID: a category, a tag, one of an extension's.
    let mut fixture = site();
    fixture.terms.push(("category", term("Uncategorized")));
    for (id, shown) in [(1, described), (0, ""), (-1, ""), (2, "")] {
        let args = [Value::Int(id)];
        assert_eq!(
            got(&fixture, &Request::default(), "term_description", &args),
            Some(shown.into()),
            "{id}"
        );
    }
}

/// The page for posts is named by `single_post_title()`, as a post is.
#[test]
fn the_page_for_posts_has_a_title() {
    let mut fixture = site();
    fixture.posts.push(Post {
        title: b"Sample Page".to_vec(),
        ..post(2, "page")
    });
    let args = [text("Title: "), Value::Bool(false)];
    let on = |request: Request| got(&fixture, &request, "single_post_title", &args);
    let blog = Request {
        home: true,
        queried_object_id: 2,
        ..Request::default()
    };
    assert_eq!(on(blog), Some("Title: Sample Page".into()));
    let front = Request {
        home: true,
        ..Request::default()
    };
    assert_eq!(on(front), None);
    let elsewhere = Request {
        queried_object_id: 2,
        ..Request::default()
    };
    assert_eq!(on(elsewhere), None);
    let own = Request {
        posts: vec![Post {
            title: b"Hello world!".to_vec(),
            ..post(1, "post")
        }],
        singular: true,
        ..Request::default()
    };
    assert_eq!(on(own), Some("Title: Hello world!".into()));
}

/// The menus `is_nav_menu()` finds by ID, name or slug.
#[test]
fn a_menu_is_found_by_its_id_slug_or_name() {
    let menu = |id: u64, name: &str| {
        let term = Term {
            id,
            name: name.into(),
            slug: name.to_lowercase().into(),
            ..Term::default()
        };
        ("nav_menu", term)
    };
    let mut fixture = site();
    fixture.terms = vec![menu(961, "Header"), menu(962, "Footer")];
    let asked = |menu: &str| is_nav_menu(&fixture, &text(menu));
    for found in ["961", "962", "Header", "header", "footer", "Footer"] {
        assert!(asked(found), "{found}");
    }
    for lost in ["nope", "", "1", "0", "abc"] {
        assert!(!asked(lost), "{lost}");
    }
    assert!(is_nav_menu(&fixture, &Value::Int(961)));
    assert!(!is_nav_menu(&fixture, &Value::Int(963)));
}

/// The author's link, the comments number and the privacy policy link.
#[test]
fn the_author_comment_and_privacy_tags_answer_as_php_does() {
    let mut fixture = site();
    fixture.users.push(hyscribe_model::User {
        id: 1,
        display_name: b"admin".to_vec(),
        nicename: b"admin".to_vec(),
        ..hyscribe_model::User::default()
    });
    let counted = |id: u64, count: i64| Post {
        author: 1,
        comment_count: count,
        ..post(id, "post")
    };
    let on = |post: Post| Request {
        posts: vec![post],
        singular: true,
        ..Request::default()
    };
    let tag = |request: &Request, name: &str, args: &[Value]| got(&fixture, request, name, args);
    let one = on(counted(1, 1));
    let link = "<a href=\"http://127.0.0.1:8081/?author=1\" rel=\"author\">admin</a>";
    assert_eq!(
        tag(&one, "get_the_author_posts_link", &[]),
        Some(link.into())
    );
    let printed = view(&fixture, &one, |page, scope| {
        page.print(scope, ("the_author_posts_link", &[]))
    });
    assert_eq!(printed, Ok(link.as_bytes().to_vec()));
    assert_eq!(
        tag(&Request::default(), "get_the_author_posts_link", &[]),
        Some(String::new())
    );
    let words = [text("none"), text("one"), text("% many")];
    let numbers = [
        (1, "1 Comment", "one"),
        (0, "No Comments", "none"),
        (2, "2 Comments", "2 many"),
        (1234, "1,234 Comments", "1,234 many"),
    ];
    for (count, plain, worded) in numbers {
        let request = on(counted(5, count));
        assert_eq!(
            tag(&request, "get_comments_number_text", &[]),
            Some(plain.into()),
            "{count}"
        );
        assert_eq!(
            tag(&request, "get_comments_number_text", &words),
            Some(worded.into()),
            "{count}"
        );
        let printed = view(&fixture, &request, |page, scope| {
            page.print(scope, ("comments_number", &[]))
        });
        assert_eq!(printed, Ok(plain.as_bytes().to_vec()), "{count}");
        let printed = view(&fixture, &request, |page, scope| {
            page.print(scope, ("comments_number", &words))
        });
        assert_eq!(printed, Ok(worded.as_bytes().to_vec()), "{count}");
    }
    // The privacy policy page: a link only for a published one with a title.
    let page = |status: &str, title: &str| Post {
        status: status.into(),
        title: title.into(),
        ..post(2, "page")
    };
    let link = "<a class=\"privacy-policy-link\" href=\"http://127.0.0.1:8081/?page_id=2\" rel=\"privacy-policy\">Sample Page</a>";
    let cases = [
        (Some(page("publish", "Sample Page")), link),
        (Some(page("draft", "Sample Page")), ""),
        (Some(page("publish", "")), ""),
        (None, ""),
    ];
    for (privacy, shown) in cases {
        let mut fixture = site();
        fixture.options.insert("wp_page_for_privacy_policy", b"2");
        fixture.posts.extend(privacy);
        let request = Request::default();
        assert_eq!(
            got(&fixture, &request, "get_the_privacy_policy_link", &[]),
            Some(shown.into())
        );
        let printed = view(&fixture, &request, |page, scope| {
            page.print(scope, ("the_privacy_policy_link", &[]))
        });
        assert_eq!(printed, Ok(shown.as_bytes().to_vec()));
    }
    let mut bare = site();
    bare.posts.push(page("publish", "Sample Page"));
    assert_eq!(
        got(
            &bare,
            &Request::default(),
            "get_the_privacy_policy_link",
            &[]
        ),
        Some(String::new())
    );
}

/// `single_post_title()` of the front page's latest posts is null: only a
/// page for posts has a title, whatever the site answers for no ID.
#[test]
fn the_latest_posts_have_no_title_of_their_own() {
    let titled = |id| Post {
        title: format!("Post {id}").into(),
        ..post(id, "page")
    };
    let mut fixture = site();
    fixture.posts = vec![titled(0), titled(7)];
    let home = |queried_object_id| Request {
        home: true,
        queried_object_id,
        ..Request::default()
    };
    let quiet = [text(""), Value::Bool(false)];
    let title = |id| got(&fixture, &home(id), "single_post_title", &quiet);
    assert_eq!(title(0), None);
    assert_eq!(title(7), Some("Post 7".into()));
}
