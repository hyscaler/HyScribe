// SPDX-License-Identifier: AGPL-3.0-or-later

//! What a classic theme's tags refuse on a page as it is served, arguments
//! not ported and texts past what a page may hold, and what they answer for
//! arguments the recorded pages do not give.

use super::*;

/// What the pages need beside the recorded content: a second category and
/// tag on the first post, which has more comments than are kept, and posts
/// of two months.
const MORE: &str = "UPDATE wp_posts SET comment_count = 1000000 WHERE ID = 1;
    UPDATE wp_posts SET post_date = '2026-01-19 10:00:00', post_date_gmt = '2026-01-19 10:00:00'
        WHERE ID = 965;
    INSERT INTO wp_terms (term_id, name, slug) VALUES (980, 'Two', 'two'), (981, 'More', 'more');
    INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, count)
        VALUES (980, 980, 'category', '', 1), (981, 981, 'post_tag', '', 1);
    INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) VALUES (1, 980), (1, 981);
    UPDATE wp_options SET option_value = CONCAT('a:1:{i:2;a:1:{s:7:\"content\";s:65536:\"',
        REPEAT('a', 65536), '\";}}') WHERE option_name = 'widget_block';";

const OPTIONS: &str = "template=hello-elementor&stylesheet=hello-elementor\
    &page_comments=1&comments_per_page=1&posts_per_page=1";

async fn content() -> Database {
    let recorded = [
        include_str!("../../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../../reference/comment-callback/content.sql"),
        MORE,
    ];
    content_db(&recorded.join("\n")).await
}

/// What `calls` answer on the page `path` of `site`, featured images
/// supported.
async fn answers(
    site: &Arc<Site>,
    path: &str,
    calls: Vec<ThemeCall>,
) -> Vec<Result<Value, String>> {
    let (request, ..) = page_of(site, path).await.unwrap();
    let site = site.clone();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let thumbnails = ThemeCall::AddSupport("post-thumbnails".into(), Vec::new());
        for call in hello_setup().calls.iter().chain([&thumbnails]) {
            theme.answer(call).unwrap();
        }
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        let answers = calls.iter().map(|call| theme.answer(call)).collect();
        assert!(theme.end(Ok(Vec::new())).is_ok());
        answers
    })
    .await
    .unwrap()
}

/// Asserts that each of `calls` is not served on `path`, after `setup`.
async fn refused(site: &Arc<Site>, path: &str, setup: Vec<ThemeCall>, calls: Vec<ThemeCall>) {
    let named = |call: &ThemeCall| format!("{call:?}").chars().take(90).collect::<String>();
    let names: Vec<String> = calls.iter().map(named).collect();
    let skipped = setup.len();
    let all = setup.into_iter().chain(calls).collect();
    let answers = answers(site, path, all).await;
    let answers = names.iter().zip(&answers[skipped..]);
    let served = answers.filter(|(_, answer)| **answer != Err(UNSERVED.to_string()));
    let served: Vec<&String> = served.map(|(name, _)| name).collect();
    assert!(served.is_empty(), "{served:#?}");
}

fn got(name: &str, args: &[Value]) -> ThemeCall {
    ThemeCall::Get(name.into(), args.to_vec())
}

fn printed(name: &str, args: &[Value]) -> ThemeCall {
    ThemeCall::Print(name.into(), args.to_vec())
}

fn asked(name: &str, args: &[Value]) -> ThemeCall {
    ThemeCall::Conditional(name.into(), args.to_vec())
}

/// The loop's first post set up, with its comments.
fn in_the_loop() -> Vec<ThemeCall> {
    vec![ThemeCall::ThePost, print("comments_template", &[])]
}

/// More terms to leave out than a link takes.
fn many_terms() -> Value {
    let terms = (0..101).map(|at| (Key::Int(at), Value::Int(at + 1)));
    Value::Array(terms.collect())
}

/// Links of a page's list longer, and more, than a page may hold.
fn endless_links() -> [Value; 2] {
    let long = array(&[("base", text("%_%")), ("format", text(&"x".repeat(70_000)))]);
    let many = array(&[
        ("total", Value::Int(1 << 40)),
        ("show_all", Value::Bool(true)),
    ]);
    [long, many]
}

#[tokio::test(flavor = "multi_thread")]
async fn arguments_not_ported_and_endless_texts_are_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content().await;
    let site = site_on(&db, OPTIONS).await;
    let (bad, null) = (Value::Int(1), Value::Null);
    let odd = array(&[("x", Value::Int(1))]);
    let long = text(&"x".repeat(5 << 20));
    let counts = [null.clone(), null.clone(), text(&"%".repeat(1 << 20))];
    let excluding = [text(""), text(""), Value::Bool(false), many_terms()];
    let mut calls = vec![
        got("get_categories", &[array(&[("type", text("link"))])]),
        got("get_categories", &[array(&[("fields", text("count"))])]),
        got("get_categories", std::slice::from_ref(&odd)),
        got("wp_logout_url", &[]),
        got("wp_logout_url", &[text("/")]),
        got("get_avatar", &[]),
        got("get_comments_number_text", &counts),
        got("get_year_link", &[Value::Int(0)]),
        got(
            "get_the_author_meta",
            &[text("display_name"), Value::Int(99)],
        ),
        got("get_the_post_thumbnail", &[null.clone(), odd.clone()]),
        got("get_the_post_thumbnail", std::slice::from_ref(&odd)),
        got("get_permalink", std::slice::from_ref(&odd)),
        got("get_the_tag_list", &[text(""), long.clone()]),
        got("get_the_category_list", &[text(""), text("multiple")]),
        got("get_the_category_list", std::slice::from_ref(&long)),
        got(
            "wp_get_archives",
            &[array(&[("before", long.clone()), ("echo", Value::Int(0))])],
        ),
        printed("the_tags", &[text(""), long]),
        printed("comments_popup_link", &counts),
        printed("wp_list_comments", std::slice::from_ref(&bad)),
        printed("previous_post_link", &excluding),
        printed(
            "the_post_navigation",
            &[array(&[("excluded_terms", many_terms())])],
        ),
        asked("comments_open", &[Value::Int(5)]),
        asked("has_header_image", std::slice::from_ref(&bad)),
        asked("is_nav_menu", &[]),
    ];
    for name in [
        "paginate_links",
        "paginate_comments_links",
        "wp_list_pages",
        "wp_get_archives",
        "wp_page_menu",
        "get_the_comments_navigation",
        "get_the_comments_pagination",
    ] {
        calls.push(got(name, std::slice::from_ref(&bad)));
    }
    for name in [
        "the_comments_pagination",
        "paginate_comments_links",
        "wp_get_archives",
    ] {
        calls.push(printed(name, std::slice::from_ref(&bad)));
    }
    let [first, second] = endless_links();
    calls.push(got("paginate_comments_links", std::slice::from_ref(&first)));
    calls.push(got(
        "paginate_comments_links",
        std::slice::from_ref(&second),
    ));
    refused(&site, "/?p=1", in_the_loop(), calls).await;
    let pages = [first, second].map(|args| printed("the_posts_pagination", &[args]));
    refused(&site, "/", Vec::new(), pages.to_vec()).await;
    // The post before has its link made, the one after has too long a text.
    let dates = array(&[("next_text", text(&"%date".repeat(1_300_000)))]);
    let next = vec![printed("the_post_navigation", &[dates])];
    refused(&site, "/?p=964", vec![ThemeCall::ThePost], next).await;
    // A page without a post has none for the tags of the global one.
    let missing = vec![
        print("the_post_thumbnail", &[]),
        print("comments_popup_link", &[]),
        print("comments_number", &[]),
        asked("has_tag", &[]),
    ];
    refused(&site, "/?p=3", Vec::new(), missing).await;
}

/// A sidebar whose widgets come to more than a page may hold is refused.
#[tokio::test(flavor = "multi_thread")]
async fn an_endless_sidebar_is_refused() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content().await;
    let site = site_on(&db, OPTIONS).await;
    let widgets = (0..200).map(|at| (Key::Int(at), text("block-2")));
    let widgets = array(&[("long", Value::Array(widgets.collect()))]);
    let mut site = Arc::unwrap_or_clone(site);
    Arc::make_mut(&mut site.options)
        .insert("sidebars_widgets".into(), hyscribe_phpser::encode(&widgets));
    let site = Arc::new(site);
    let sidebar = ThemeCall::Sidebar(array(&[("id", text("long"))]));
    let shown = vec![print("dynamic_sidebar", &["long"])];
    refused(&site, "/?p=1", vec![sidebar], shown).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_tags_take_the_arguments_no_recorded_page_gives() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content().await;
    let site = site_on(&db, OPTIONS).await;
    let quiet = |more: &[(&str, Value)]| {
        let echo = [("echo", Value::Bool(false))];
        array(&[&echo[..], more].concat())
    };
    let no = Value::Bool(false);
    let one = async |path: &str, setup: Vec<ThemeCall>, call: ThemeCall| {
        let calls = setup.into_iter().chain([call]).collect();
        answers(&site, path, calls).await.pop().unwrap().unwrap()
    };
    let on_post = async |call: ThemeCall| one("/?p=1", in_the_loop(), call).await;
    // What prints as `echo` says answers nothing, and nothing prints without.
    for name in [
        "wp_list_pages",
        "wp_get_archives",
        "wp_page_menu",
        "wp_loginout",
        "wp_register",
        "paginate_comments_links",
    ] {
        assert_eq!(on_post(got(name, &[])).await, Value::Null, "{name}");
    }
    for call in [
        printed("wp_get_archives", &[quiet(&[])]),
        printed("wp_loginout", &[text(""), no.clone()]),
        printed("wp_register", &[text(""), text(""), no.clone()]),
    ] {
        let name = format!("{call:?}");
        assert_eq!(on_post(call).await, text(""), "{name}");
    }
    // The comments' links are made once `comments_template()` ran, on a post.
    let loop_only = || vec![ThemeCall::ThePost];
    let next = one("/?p=1", loop_only(), got("get_next_comments_link", &[]));
    assert_eq!(next.await, Value::Null);
    let pages = one(
        "/?p=1",
        loop_only(),
        got("get_the_comments_pagination", &[]),
    );
    assert_eq!(pages.await, text(""));
    for name in ["get_previous_comments_link", "get_next_comments_link"] {
        let link = one("/?cat=1", Vec::new(), got(name, &[])).await;
        assert_eq!(link, Value::Null, "{name}");
    }
    let shown = |value: Value| String::from_utf8(value.to_php_string()).unwrap();
    for (name, class) in [
        ("get_the_comments_navigation", "comment-navigation"),
        ("get_the_comments_pagination", "comments-pagination"),
    ] {
        let links = shown(on_post(got(name, &[])).await);
        assert!(links.contains(class), "{name}: {links}");
    }
    let count = on_post(got("get_comments_number_text", &[])).await;
    assert_eq!(count, text("1,000,000 Comments"));
    let avatar = shown(one("/?p=3", Vec::new(), got("get_avatar", &[text("1")])).await);
    assert!(avatar.contains("avatar-96"), "{avatar}");
    let email = got("is_email", &[text("a@b.test"), no.clone()]);
    assert_eq!(on_post(email).await, text("a@b.test"));
    let about = got("term_description", &[Value::Int(1), text("category")]);
    assert!(shown(on_post(about).await).starts_with("<p>A &#8220;quoted&#8221;"));
    // The policy page of a new site is a draft.
    for given in [&[text("<p>")][..], &[text("<p>"), text("</p>")]] {
        let link = on_post(got("get_the_privacy_policy_link", given)).await;
        assert_eq!(link, text(""));
    }
    let roots = got("get_categories", &[array(&[("parent", Value::Int(0))])]);
    assert_eq!(on_post(roots).await.as_array().unwrap().len(), 2);
    let spaced = async |spacing: &str| {
        let args = array(&[("item_spacing", text(spacing))]);
        on_post(printed("wp_list_pages", &[args])).await
    };
    assert_eq!(spaced("x").await, spaced("preserve").await);
    let ascending = quiet(&[("order", text("ASC"))]);
    let archives = shown(on_post(got("wp_get_archives", &[ascending])).await);
    let at = |month: &str| archives.find(month).unwrap();
    assert!(at("January 2026") < at("October 2026"), "{archives}");
    // A negative number of pages around the current one is two.
    let around = async |pairs: &[(&str, Value)]| {
        let call = printed("the_posts_pagination", &[array(pairs)]);
        one("/", Vec::new(), call).await
    };
    let two = around(&[("mid_size", Value::Int(2))]).await;
    assert_ne!(two, text(""));
    assert_eq!(around(&[("mid_size", Value::Int(-1))]).await, two);
    assert_eq!(around(&[("total", Value::Int(1))]).await, text(""));
}

/// A site that shows no avatars answers `false`.
#[tokio::test(flavor = "multi_thread")]
async fn no_avatar_is_shown_where_avatars_are_off() {
    let options = format!("{OPTIONS}&show_avatars=0");
    let site = site_on(&hyscribe_testkit::fixture_database(), &options).await;
    let avatar = vec![got("get_avatar", &[text("1")])];
    let avatar = answers(&site, "/?p=1", avatar).await;
    assert_eq!(avatar, [Ok(Value::Bool(false))]);
}

/// The printing tags of a post's title, date and categories with a false
/// `$display`, another post or an argument not ported, and the links between
/// a post's pages of comments with every argument given.
#[tokio::test(flavor = "multi_thread")]
async fn titles_categories_and_comment_links_follow_their_last_arguments() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content().await;
    let site = site_on(&db, OPTIONS).await;
    let no = Value::Bool(false);
    let titled = [text("<b>"), text("</b>"), no.clone()];
    let missing = [text(", "), text(""), Value::Int(99_999)];
    let calls = vec![
        ThemeCall::ThePost,
        got("the_title", &titled),
        printed("the_title", &titled),
        got("the_modified_date", &[text("Y"), text("<"), text(">"), no]),
        printed("the_category", &missing),
        got("get_the_category_list", &missing),
        got(
            "get_previous_comments_link",
            &[text("Older"), Value::Int(3)],
        ),
        got(
            "get_next_comments_link",
            &[text("Newer"), Value::Int(5), Value::Int(2)],
        ),
    ];
    let served = answers(&site, "/?p=1", calls).await;
    let served: Vec<Value> = served.into_iter().skip(1).map(Result::unwrap).collect();
    let [title, shown, modified, category, list, older, newer] = &served[..] else {
        panic!("{served:?}");
    };
    assert_eq!(title, &text("<b>Hello world!</b>"));
    assert_eq!(shown, &text(""));
    assert_eq!(modified, &text("<2026>"));
    assert_eq!((category, list), (&text(""), &text("")));
    let link = |value: &Value| String::from_utf8(value.to_php_string()).unwrap();
    assert!(link(older).contains("cpage=2"), "{older:?}");
    assert!(link(older).contains("Older"), "{older:?}");
    assert!(link(newer).contains("cpage=3"), "{newer:?}");
    // Once the comments are listed, and on the first and the last page.
    let mut calls = in_the_loop();
    calls.extend([(5, 2), (5, 0), (5, 5)].map(|(max, page)| {
        let args = [text("Newer"), Value::Int(max), Value::Int(page)];
        got("get_next_comments_link", &args)
    }));
    let listed = answers(&site, "/?p=1", calls).await.split_off(2);
    let [third, second, past] = &listed[..] else {
        panic!("{listed:?}");
    };
    assert_eq!(third.as_ref(), Ok(newer));
    assert!(link(second.as_ref().unwrap()).contains("cpage=2"));
    assert_eq!(past, &Ok(Value::Null));
    // A post without a title answers nothing.
    let untitled = vec![ThemeCall::ThePost, got("the_title", &titled)];
    let untitled = answers(&site, "/?p=964", untitled).await.pop();
    assert_eq!(untitled, Some(Ok(Value::Null)));
    let odd = array(&[("x", Value::Int(1))]);
    let refusing = vec![
        printed("the_category", &[text(""), text(""), odd.clone()]),
        printed("the_category", &[text(""), text("multiple")]),
        got("get_the_category_list", &[text(""), text(""), odd]),
    ];
    refused(&site, "/?p=1", vec![ThemeCall::ThePost], refusing).await;
    // A page of no post has no title to answer.
    let nowhere = vec![got("the_title", &titled), printed("the_title", &titled)];
    refused(&site, "/?p=3", Vec::new(), nowhere).await;
}
