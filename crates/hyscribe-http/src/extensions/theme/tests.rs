// SPDX-License-Identifier: AGPL-3.0-or-later

use std::collections::HashMap;

use hyscribe_config::Database;
use hyscribe_render::head::hints::resource_hints;
use hyscribe_write::themes::write_theme_mods;
use sqlx::{Connection, Executor};

use super::*;
use crate::tests::classic::{page_as, page_of, site_on};

/// The title of a page with none, on a site with no name.
fn untitled() -> DocumentTitle {
    let context = hyscribe_render::head::Context::Site(String::new());
    DocumentTitle {
        title: String::new(),
        page: None,
        context,
    }
}

/// PHP's answers, `reference/theme-tags/golden.sh`.
const GOLDEN: &str = include_str!("../../../tests/golden/theme-tags-hello-elementor.tsv");

/// PHP's answers for Twenty Twenty-One, `reference/theme-tags/golden.sh`.
const TT1_GOLDEN: &str = include_str!("../../../tests/golden/theme-tags-twentytwentyone.tsv");

/// What a theme registers that the tags of `tags.php` read, and the tags
/// whose answers are the theme's own templates, which are not compared.
struct Setup {
    calls: Vec<ThemeCall>,
    locations: &'static [&'static str],
    sidebars: &'static [&'static str],
    own: &'static [&'static str],
    /// Whether the theme has its own `searchform.php`.
    searchform: bool,
}

/// `add_theme_support( 'html5', $types )`.
fn html5(types: &[&str]) -> ThemeCall {
    let list = types.iter().enumerate();
    let list = list.map(|(at, kind)| (Key::Int(at as i64), text(kind)));
    ThemeCall::AddSupport("html5".into(), vec![Value::Array(list.collect())])
}

/// Hello's menu locations; it registers no sidebar.
fn hello_setup() -> Setup {
    let menus = vec![
        ("menu-1".into(), "Header".into()),
        ("menu-2".into(), "Footer".into()),
    ];
    let html5 = html5(&[
        "search-form",
        "comment-form",
        "comment-list",
        "gallery",
        "caption",
        "script",
        "style",
        "navigation-widgets",
    ]);
    Setup {
        calls: vec![
            ThemeCall::NavMenus(menus),
            html5,
            ThemeCall::ContentWidth(800),
        ],
        locations: &["menu-1", "menu-2"],
        sidebars: &[],
        own: &[],
        searchform: false,
    }
}

/// Twenty Twenty-One's menu locations and footer sidebar; its
/// `comments.php` is its own.
fn tt1_setup() -> Setup {
    let menus = vec![
        ("primary".into(), "Primary menu".into()),
        ("footer".into(), "Secondary menu".into()),
    ];
    let sidebar = array(&[
        ("name", text("Footer")),
        ("id", text("sidebar-1")),
        (
            "description",
            text("Add widgets here to appear in your footer."),
        ),
        (
            "before_widget",
            text("<section id=\"%1$s\" class=\"widget %2$s\">"),
        ),
        ("after_widget", text("</section>")),
        ("before_title", text("<h2 class=\"widget-title\">")),
        ("after_title", text("</h2>")),
    ]);
    let logo = array(&[
        ("height", Value::Int(0)),
        ("flex-width", Value::Bool(true)),
        ("unlink-homepage-logo", Value::Bool(true)),
    ]);
    Setup {
        calls: vec![
            ThemeCall::NavMenus(menus),
            ThemeCall::Sidebar(sidebar),
            ThemeCall::ContentWidth(750),
            ThemeCall::AddSupport("custom-logo".into(), vec![logo]),
            ThemeCall::AddSupport(
                "custom-background".into(),
                vec![array(&[("default-color", text("d1e4dd"))])],
            ),
            html5(&[
                "comment-form",
                "comment-list",
                "gallery",
                "caption",
                "style",
                "script",
                "navigation-widgets",
            ]),
        ],
        locations: &["primary", "footer"],
        sidebars: &["sidebar-1"],
        own: &["comments_template"],
        searchform: true,
    }
}

/// `get_theme_support()` of a theme that adds none of the settings' features.
fn no_supports(_: &str) -> Value {
    Value::Bool(false)
}

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

/// Hello Elementor's PHP files that its templates find by name.
fn hello_files() -> Vec<TemplateFile> {
    let names = [
        "index.php",
        "header.php",
        "footer.php",
        "template-parts/single.php",
        "comments.php",
    ];
    names
        .map(|file| TemplateFile {
            file: file.into(),
            name: None,
            post_types: Vec::new(),
        })
        .to_vec()
}

/// The scratch database with `reference/theme-tags/content.sql` added.
async fn with_content() -> Database {
    content_db(include_str!(
        "../../../../../reference/theme-tags/content.sql"
    ))
    .await
}

/// The scratch database with `content` added.
pub(crate) async fn content_db(content: &str) -> Database {
    let db = Database {
        name: hyscribe_testkit::saves::name().into(),
        ..hyscribe_testkit::fixture_database()
    };
    hyscribe_testkit::writes::load_default_install(&db)
        .await
        .unwrap();
    let ran = hyscribe_testkit::writes::run_sql(&db, content.to_string());
    ran.await.unwrap();
    db
}

/// What `call` answers, as `tags.php` records it.
fn told(theme: &Theme, call: ThemeCall) -> Vec<u8> {
    match theme.answer(&call) {
        Ok(Value::Bool(true)) => b"true".to_vec(),
        Ok(Value::Bool(false)) => b"false".to_vec(),
        Ok(Value::String(printed)) => printed,
        Ok(Value::Int(number)) => number.to_string().into_bytes(),
        other => format!("{other:?}").into_bytes(),
    }
}

fn print(name: &str, args: &[&str]) -> ThemeCall {
    ThemeCall::Print(name.into(), args.iter().map(|arg| text(arg)).collect())
}

fn get(name: &str, args: &[&str]) -> ThemeCall {
    ThemeCall::Get(name.into(), args.iter().map(|arg| text(arg)).collect())
}

fn array(pairs: &[(&str, Value)]) -> Value {
    let pairs = pairs
        .iter()
        .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value.clone()));
    Value::Array(pairs.collect())
}

/// Hello's `comments.php` as its port renders it, from the host's tags.
fn hello_comments(theme: &Theme) -> Vec<u8> {
    let is = |name: &str, args: Vec<Value>| {
        theme.answer(&ThemeCall::Conditional(name.into(), args)) == Ok(Value::Bool(true))
    };
    let post_type = told(theme, get("get_post_type", &[]));
    let supports = is(
        "post_type_supports",
        vec![Value::String(post_type), text("comments")],
    );
    // `comments_template()` sets the comments up, and on a post or page
    // shown on its own the theme renders its `comments.php`.
    assert_eq!(told(theme, print("comments_template", &[])), b"");
    let shown = is("is_singular", Vec::new()) && supports;
    if !shown || !is("have_comments", Vec::new()) && !is("comments_open", Vec::new()) {
        return Vec::new();
    }
    let mut out = b"<section id=\"comments\" class=\"comments-area\">\n\n\t".to_vec();
    if is("have_comments", Vec::new()) {
        let number = String::from_utf8(told(theme, get("get_comments_number", &[]))).unwrap();
        let title = if number == "1" {
            "One Response".to_string()
        } else {
            format!("{number} Responses")
        };
        let navigation = told(theme, print("the_comments_navigation", &[]));
        let args = array(&[
            ("style", text("ol")),
            ("short_ping", Value::Bool(true)),
            ("avatar_size", Value::Int(42)),
        ]);
        let list = told(
            theme,
            ThemeCall::Print("wp_list_comments".into(), vec![args]),
        );
        out.extend(
            format!("\t\t<h2 class=\"title-comments\">\n\t\t\t{title}\t\t</h2>\n\n\t\t").bytes(),
        );
        out.extend(&navigation);
        out.extend(b"\n\t\t<ol class=\"comment-list\">\n\t\t\t");
        out.extend(list);
        out.extend(b"\t\t</ol>\n\n\t\t");
        out.extend(&navigation);
        out.extend(b"\n\t");
    }
    out.extend(b"\n\t");
    out.extend(told(theme, comment_form()));
    out.extend(b"\n</section>\n");
    out
}

/// Hello's `comment_form()`.
fn comment_form() -> ThemeCall {
    let args = array(&[
        (
            "title_reply_before",
            text("<h2 id=\"reply-title\" class=\"comment-reply-title\">"),
        ),
        ("title_reply_after", text("</h2>")),
    ]);
    ThemeCall::Print("comment_form".into(), vec![args])
}

/// The tags `tags.php` records after the first ones, in its order.
fn more_tags(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    macro_rules! put {
        ($name:expr, $call:expr $(,)?) => {
            out.push(($name, told(theme, $call)))
        };
    }
    let shows = [
        "name",
        "description",
        "charset",
        "url",
        "wpurl",
        "html_type",
        "language",
        "rss2_url",
        "atom_url",
        "comments_rss2_url",
        "pingback_url",
        "nope",
    ];
    for show in shows {
        put!(format!("get_bloginfo:{show}"), get("get_bloginfo", &[show]));
        let display = get("get_bloginfo", &[show, "display"]);
        put!(format!("get_bloginfo:{show}:display"), display);
    }
    for show in ["charset", "name"] {
        put!(format!("bloginfo:{show}"), print("bloginfo", &[show]));
    }
    put!("home_url".into(), get("home_url", &[]));
    put!("home_url:/".into(), get("home_url", &["/"]));
    let samples = [
        "#content",
        "http://127.0.0.1:8081/?p=1&a=b",
        "example.test/a b",
        "javascript:alert(1)",
        "a\"b<c>&amp;'d",
        "<p onclick=\"x\">Hi <script>x</script><a href=\"https://w.test/\">w</a></p>",
    ];
    for (at, sample) in samples.iter().enumerate() {
        for name in ["esc_url", "esc_attr", "esc_html", "wp_kses_post"] {
            put!(format!("{name}:{at}"), print(name, &[sample]));
        }
    }
    let title = print(
        "the_archive_title",
        &["<h1 class=\"entry-title\">", "</h1>"],
    );
    put!("the_archive_title".into(), title);
    let description = ["<p class=\"archive-description\">", "</p>"];
    put!(
        "the_archive_description".into(),
        print("the_archive_description", &description),
    );
    put!("get_search_query".into(), get("get_search_query", &[]));
    let raw = ThemeCall::Get("get_search_query".into(), vec![Value::Bool(false)]);
    put!("get_search_query:raw".into(), raw);
    put!("max_num_pages".into(), get("max_num_pages", &[]));
    let previous = "<span class=\"meta-nav\">&larr;</span> Previous";
    put!(
        "previous_posts_link".into(),
        print("previous_posts_link", &[previous]),
    );
    let next = "Next <span class=\"meta-nav\">&rarr;</span>";
    put!("next_posts_link".into(), print("next_posts_link", &[next]));
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let at = |name: &str| format!("post:{id}:{name}");
        let title = print("the_title", &["<h1 class=\"entry-title\">", "</h1>"]);
        put!(at("the_title"), title);
        for name in ["get_the_title", "get_permalink"] {
            put!(at(name), get(name, &[]));
        }
        put!(at("the_permalink"), print("the_permalink", &[]));
        put!(at("post_class"), print("post_class", &["site-main"]));
        put!(at("get_post_type"), get("get_post_type", &[]));
        let post_type = String::from_utf8(told(theme, get("get_post_type", &[]))).unwrap();
        let supports = ThemeCall::Conditional(
            "post_type_supports".into(),
            vec![text(&post_type), text("comments")],
        );
        put!(at("post_type_supports:comments"), supports);
        let thumbnail = ThemeCall::Conditional("has_post_thumbnail".into(), Vec::new());
        put!(at("has_post_thumbnail"), thumbnail);
        let thumbnail = vec![Value::Null, text("large")];
        let thumbnail = ThemeCall::Get("get_the_post_thumbnail".into(), thumbnail);
        put!(at("get_the_post_thumbnail"), thumbnail);
        for name in ["the_excerpt", "the_content", "wp_link_pages"] {
            put!(at(name), print(name, &[]));
        }
        put!(
            at("has_tag"),
            ThemeCall::Conditional("has_tag".into(), Vec::new()),
        );
        let tags = ["<span class=\"tag-links\">Tagged ", ", ", "</span>"];
        put!(at("the_tags"), print("the_tags", &tags));
        let open = ThemeCall::Conditional("comments_open".into(), Vec::new());
        put!(at("comments_open"), open);
        out.push((at("comments_template"), hello_comments(theme)));
        let have = ThemeCall::Conditional("have_comments".into(), Vec::new());
        put!(at("have_comments"), have);
        put!(at("get_comments_number"), get("get_comments_number", &[]));
        let navigation = print("the_comments_navigation", &[]);
        put!(at("the_comments_navigation"), navigation);
        let args = array(&[
            ("style", text("ol")),
            ("short_ping", Value::Bool(true)),
            ("avatar_size", Value::Int(42)),
        ]);
        let list = ThemeCall::Print("wp_list_comments".into(), vec![args]);
        put!(at("wp_list_comments"), list);
        put!(at("comment_form"), comment_form());
    }
}

/// The tags of `reference/theme-tags/tags.php` over the page being
/// rendered, in its order; the loop's IDs are the request's posts it went
/// through.
fn tags(theme: &Theme, request: &Request, setup: &Setup) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let names = [
        "is_home",
        "is_front_page",
        "is_singular",
        "is_single",
        "is_page",
        "is_attachment",
        "is_archive",
        "is_category",
        "is_tag",
        "is_tax",
        "is_author",
        "is_date",
        "is_year",
        "is_month",
        "is_day",
        "is_time",
        "is_search",
        "is_404",
        "is_paged",
        "is_preview",
        "is_feed",
        "is_embed",
        "is_privacy_policy",
        "is_page_template",
        "is_admin",
        "is_rtl",
        "in_the_loop",
    ];
    for name in names {
        let answer = told(theme, ThemeCall::Conditional(name.into(), Vec::new()));
        out.push((name.to_string(), answer));
    }
    for kind in ["page", "post"] {
        let call = ThemeCall::Conditional("is_singular".into(), vec![text(kind)]);
        out.push((format!("is_singular:{kind}"), told(theme, call)));
    }
    let mut ids = Vec::new();
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let looping = theme.answer(&ThemeCall::InTheLoop) == Ok(Value::Bool(true));
        let id = request.posts[ids.len()].id;
        ids.push(format!("{id}{}", if looping { "" } else { "!" }));
    }
    out.push(("loop".into(), ids.join(",").into_bytes()));
    out.push((
        "in_the_loop:after".into(),
        told(theme, ThemeCall::InTheLoop),
    ));
    theme.answer(&ThemeCall::RewindPosts).unwrap();
    out.push((
        "have_posts:rewound".into(),
        told(theme, ThemeCall::HavePosts),
    ));
    theme.answer(&ThemeCall::ResetPostdata).unwrap();
    for name in ["language_attributes", "body_class", "wp_body_open"] {
        let printed = told(theme, ThemeCall::Print(name.into(), Vec::new()));
        out.push((name.into(), printed));
    }
    let logo = ThemeCall::Conditional("has_custom_logo".into(), Vec::new());
    out.push(("has_custom_logo".into(), told(theme, logo)));
    let logo = ThemeCall::Print("the_custom_logo".into(), Vec::new());
    out.push(("the_custom_logo".into(), told(theme, logo.clone())));
    for location in ["menu-1", "menu-2"] {
        let args = [
            ("theme_location", text(location)),
            ("fallback_cb", Value::Bool(false)),
            ("container", Value::Bool(false)),
            ("echo", Value::Bool(false)),
        ];
        let args = args.map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value));
        let call = ThemeCall::Get("wp_nav_menu".into(), vec![Value::Array(args.to_vec())]);
        let menu = match theme.answer(&call) {
            Ok(Value::String(markup)) => [&b"markup:"[..], &markup].concat(),
            other => told_answer(other),
        };
        out.push((format!("wp_nav_menu:{location}"), menu));
    }
    for part in ["header", "footer"] {
        out.push((format!("the_custom_logo:{part}"), told(theme, logo.clone())));
    }
    more_tags(theme, &mut out);
    interface_tags(theme, setup, &mut out);
    out
}

/// The tags `tags.php` records last, with the arguments Twenty
/// Twenty-One's templates give them.
fn interface_tags(theme: &Theme, setup: &Setup, out: &mut Vec<(String, Vec<u8>)>) {
    macro_rules! put {
        ($name:expr, $call:expr $(,)?) => {
            out.push(($name, told(theme, $call)))
        };
    }
    let call = |name: &str, args: Vec<Value>| ThemeCall::Print(name.into(), args);
    let is = |name: &str, args: Vec<Value>| ThemeCall::Conditional(name.into(), args);
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let at = |name: &str| format!("post:{id}:{name}");
        put!(at("get_the_date"), get("get_the_date", &[]));
        put!(
            at("get_the_date:w3c"),
            get("get_the_date", &["Y-m-d\\TH:i:sP"])
        );
        // An empty format is the site's `date_format`.
        for (name, format) in [
            ("empty", text("")),
            ("false", Value::Bool(false)),
            ("null", Value::Null),
        ] {
            let call = ThemeCall::Get("get_the_date".into(), vec![format]);
            put!(at(&format!("get_the_date:{name}")), call);
        }
        put!(at("get_the_author"), get("get_the_author", &[]));
        let fields = [
            "description",
            "ID",
            "display_name",
            "nicename",
            "login",
            "first_name",
            "last_name",
            "url",
        ];
        for field in fields {
            let meta = get("get_the_author_meta", &[field]);
            put!(at(&format!("get_the_author_meta:{field}")), meta);
        }
        let author = theme.answer(&get("get_the_author_meta", &["ID"])).unwrap();
        put!(
            at("get_author_posts_url"),
            call("get_author_posts_url", vec![author])
        );
        let title = String::from_utf8(told(theme, get("get_the_title", &[]))).unwrap();
        let edit = format!("Edit <span class=\"screen-reader-text\">{title}</span>");
        let edit = print(
            "edit_post_link",
            &[edit.as_str(), "<span class=\"edit-link\">", "</span>"],
        );
        put!(at("edit_post_link"), edit);
        put!(at("has_category"), is("has_category", Vec::new()));
        let separator = told(theme, print("wp_get_list_item_separator", &[]));
        let separator = Value::String(separator);
        let categories = call("get_the_category_list", vec![separator.clone()]);
        put!(at("get_the_category_list"), categories);
        let list = get("get_the_category_list", &[]);
        put!(at("get_the_category_list:list"), list);
        let tags = call("get_the_tag_list", vec![text(""), separator]);
        put!(at("get_the_tag_list"), tags);
        put!(
            at("the_post_thumbnail"),
            print("the_post_thumbnail", &["post-thumbnail"])
        );
        let unloaded = vec![
            text("post-thumbnail"),
            array(&[("loading", Value::Bool(false))]),
        ];
        put!(
            at("the_post_thumbnail:unloaded"),
            call("the_post_thumbnail", unloaded)
        );
        put!(at("pings_open"), is("pings_open", Vec::new()));
        let navigation = array(&[
            (
                "next_text",
                text("<p class=\"meta-nav\">Next post</p><p class=\"post-title\">%title</p>"),
            ),
            (
                "prev_text",
                text("<p class=\"meta-nav\">Previous post</p><p class=\"post-title\">%title</p>"),
            ),
        ]);
        put!(
            at("the_post_navigation"),
            call("the_post_navigation", vec![navigation])
        );
        let same = array(&[
            ("in_same_term", Value::Bool(true)),
            ("screen_reader_text", text("Around")),
        ]);
        put!(
            at("the_post_navigation:same"),
            call("the_post_navigation", vec![same])
        );
    }
    post_arg_tags(theme, out);
    for location in setup.locations.iter().chain(&["nope"]) {
        let has = is("has_nav_menu", vec![text(location)]);
        put!(format!("has_nav_menu:{location}"), has);
    }
    for location in setup.locations {
        let args = array(&[
            ("theme_location", text(location)),
            ("fallback_cb", Value::Bool(false)),
        ]);
        put!(
            format!("wp_nav_menu:print:{location}"),
            call("wp_nav_menu", vec![args])
        );
    }
    let primary = array(&[
        ("theme_location", text("primary")),
        ("menu_class", text("menu-wrapper")),
        ("container_class", text("primary-menu-container")),
        (
            "items_wrap",
            text("<ul id=\"primary-menu-list\" class=\"%2$s\">%3$s</ul>"),
        ),
        ("fallback_cb", Value::Bool(false)),
    ]);
    put!(
        "wp_nav_menu:print:primary-menu".into(),
        call("wp_nav_menu", vec![primary])
    );
    let footer = array(&[
        ("theme_location", text("footer")),
        ("items_wrap", text("%3$s")),
        ("container", Value::Bool(false)),
        ("depth", Value::Int(1)),
        ("link_before", text("<span>")),
        ("link_after", text("</span>")),
        ("fallback_cb", Value::Bool(false)),
    ]);
    put!(
        "wp_nav_menu:print:footer-menu".into(),
        call("wp_nav_menu", vec![footer])
    );
    let mut sidebars: Vec<&str> = setup.sidebars.to_vec();
    for index in ["sidebar-1", "sidebar-2", "nope"] {
        if !sidebars.contains(&index) {
            sidebars.push(index);
        }
    }
    for index in &sidebars {
        let active = is("is_active_sidebar", vec![text(index)]);
        put!(format!("is_active_sidebar:{index}"), active);
    }
    let active = is("is_active_sidebar", vec![Value::Int(1)]);
    put!("is_active_sidebar:1".into(), active);
    for index in &sidebars {
        put!(
            format!("dynamic_sidebar:{index}"),
            print("dynamic_sidebar", &[*index])
        );
    }
    let uri = print("get_template_directory_uri", &[]);
    put!("get_template_directory_uri".into(), uri);
    let id = print("wp_unique_id", &["search-form-"]);
    put!("wp_unique_id:search-form-".into(), id);
    put!("wp_unique_id".into(), print("wp_unique_id", &[]));
    put!(
        "the_posts_pagination".into(),
        print("the_posts_pagination", &[])
    );
    let pagination = array(&[
        ("before_page_number", text("Page ")),
        ("mid_size", Value::Int(0)),
        (
            "prev_text",
            text(
                "<span class=\"nav-prev-text\">Newer <span class=\"nav-short\">posts</span></span>",
            ),
        ),
        (
            "next_text",
            text(
                "<span class=\"nav-next-text\">Older <span class=\"nav-short\">posts</span></span>",
            ),
        ),
    ]);
    let pagination = call("the_posts_pagination", vec![pagination]);
    put!("the_posts_pagination:tt1".into(), pagination);
    let all = array(&[
        ("show_all", Value::Bool(true)),
        ("prev_next", Value::Bool(false)),
        ("add_fragment", text("#x")),
        ("aria_current", text("step")),
        ("screen_reader_text", text("Pages")),
        ("type", text("array")),
        ("after_page_number", text(".")),
    ]);
    let all = call("the_posts_pagination", vec![all]);
    put!("the_posts_pagination:all".into(), all);
    let ends = array(&[("end_size", Value::Int(0)), ("mid_size", Value::Int(-1))]);
    let ends = call("the_posts_pagination", vec![ends]);
    put!("the_posts_pagination:ends".into(), ends);
    leftover_tags(theme, setup, out);
}

/// The tags `tags.php` records last: the search form, inline scripts and
/// the comment form with Twenty Twenty-One's arguments.
fn leftover_tags(theme: &Theme, setup: &Setup, out: &mut Vec<(String, Vec<u8>)>) {
    let unprinted = array(&[("echo", Value::Bool(false))]);
    out.push((
        "get_search_form".into(),
        search_form(theme, setup, unprinted),
    ));
    let label = array(&[
        ("echo", Value::Bool(false)),
        ("aria_label", text("Site \"search\"")),
    ]);
    out.push((
        "get_search_form:label".into(),
        search_form(theme, setup, label),
    ));
    let xhtml = [("search_form_format", text("xhtml"))];
    let (form, _) = hyscribe_testkit::hooks::recorded(&xhtml, || {
        let old = array(&[("aria_label", text("Old"))]);
        match setup.searchform {
            true => search_form(theme, setup, old),
            false => told(theme, ThemeCall::Print("get_search_form".into(), vec![old])),
        }
    });
    out.push(("get_search_form:xhtml".into(), form));
    let js = "\n  document.body.className += ' js'; // </script> <Script>\n ";
    let script = print("wp_print_inline_script_tag", &[js]);
    out.push(("wp_print_inline_script_tag".into(), told(theme, script)));
    let attributes = array(&[
        ("id", text("x-js")),
        ("async", Value::Bool(true)),
        ("ID", text("y")),
        ("defer", Value::Bool(false)),
        ("data-q", text("\"q\" & <q>")),
    ]);
    let script = ThemeCall::Print(
        "wp_print_inline_script_tag".into(),
        vec![text("a < b && c"), attributes],
    );
    out.push((
        "wp_print_inline_script_tag:attributes".into(),
        told(theme, script),
    ));
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let args = array(&[
            ("title_reply", text("Leave a comment")),
            (
                "title_reply_before",
                text("<h2 id=\"reply-title\" class=\"comment-reply-title\">"),
            ),
            ("title_reply_after", text("</h2>")),
        ]);
        let form = ThemeCall::Print("comment_form".into(), vec![args]);
        out.push((format!("post:{id}:comment_form:tt1"), told(theme, form)));
    }
    helper_tags(theme, out);
}

/// What `call` answers as PHP's `serialize()` writes it.
fn serialized_answer(theme: &Theme, call: ThemeCall) -> Vec<u8> {
    match theme.answer(&call) {
        Ok(value) => hyscribe_phpser::encode(&value),
        other => format!("{other:?}").into_bytes(),
    }
}

/// The tags `tags.php` records after the comment form: the archive, term,
/// author, link and text tags.
fn helper_tags(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    macro_rules! put {
        ($name:expr, $call:expr $(,)?) => {
            out.push(($name.to_string(), told(theme, $call)))
        };
    }
    macro_rules! ser {
        ($name:expr, $call:expr $(,)?) => {
            out.push(($name.to_string(), serialized_answer(theme, $call)))
        };
    }
    let is = |name: &str, args: Vec<Value>| ThemeCall::Conditional(name.into(), args);
    let call = |name: &str, args: Vec<Value>| ThemeCall::Get(name.into(), args);
    let int = Value::Int;
    let call_print = |name: &str, args: Vec<Value>| ThemeCall::Print(name.into(), args);
    put!("is_customize_preview", is("is_customize_preview", vec![]));
    for menu in ["961", "Header", "header", "footer", "962", "nope", "", "1"] {
        let at = format!("is_nav_menu:{menu}");
        put!(at, is("is_nav_menu", vec![text(menu)]));
    }
    put!("found_posts", get("found_posts", &[]));
    let falsy = Value::Bool(false);
    ser!(
        "single_post_title",
        call("single_post_title", vec![text("Title: "), falsy.clone()])
    );
    put!(
        "single_post_title:print",
        print("single_post_title", &["> "])
    );
    ser!(
        "single_term_title",
        call("single_term_title", vec![text("Term: "), falsy])
    );
    put!("single_term_title:print", print("single_term_title", &[]));
    put!("term_description", get("term_description", &[]));
    for term in [
        int(1),
        int(2),
        int(3),
        int(999),
        int(0),
        int(-1),
        text("1"),
        text("abc"),
    ] {
        let at = format!(
            "term_description:{}",
            String::from_utf8_lossy(&term.to_php_string())
        );
        ser!(at, call("term_description", vec![term]));
    }
    put!("get_year_link", call("get_year_link", vec![int(2026)]));
    put!(
        "get_month_link",
        call("get_month_link", vec![int(2026), int(3)])
    );
    put!(
        "get_day_link",
        call("get_day_link", vec![int(2026), int(11), int(2)])
    );
    for page in [1, 2, 5] {
        let at = format!("get_pagenum_link:{page}");
        put!(at, call("get_pagenum_link", vec![int(page)]));
    }
    for page in [1, 2, 5, 0, -3] {
        let at = format!("get_pagenum_link:{page}:raw");
        put!(
            at,
            call("get_pagenum_link", vec![int(page), Value::Bool(false)])
        );
    }
    put!("get_pagenum_link:0", call("get_pagenum_link", vec![int(0)]));
    ser!(
        "get_previous_posts_link",
        get("get_previous_posts_link", &[])
    );
    ser!(
        "get_previous_posts_link:label",
        get("get_previous_posts_link", &["Back & forth"])
    );
    ser!("get_next_posts_link", get("get_next_posts_link", &[]));
    ser!(
        "get_next_posts_link:max",
        call(
            "get_next_posts_link",
            vec![text("More <b>posts</b>"), int(2)]
        )
    );
    let links = |args: &[(&str, Value)]| call("paginate_links", vec![array(args)]);
    ser!("paginate_links", call("paginate_links", vec![]));
    let list = [
        ("type", text("list")),
        ("prev_text", text("Back")),
        ("next_text", text("On")),
    ];
    ser!("paginate_links:list", links(&list));
    let array_of = [
        ("type", text("array")),
        ("show_all", Value::Bool(true)),
        ("before_page_number", text("#")),
    ];
    ser!("paginate_links:array", links(&array_of));
    let ends = [
        ("end_size", int(0)),
        ("mid_size", int(0)),
        ("prev_next", Value::Bool(false)),
        ("add_fragment", text("#top")),
    ];
    ser!("paginate_links:ends", links(&ends));
    ser!(
        "paginate_links:odd",
        links(&[("type", text("nope")), ("mid_size", int(-3))])
    );
    let privacy = print("the_privacy_policy_link", &["<p>", "</p>"]);
    put!("the_privacy_policy_link", privacy);
    put!(
        "get_the_privacy_policy_link",
        get("get_the_privacy_policy_link", &[])
    );
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let at = |name: &str| format!("post:{id}:{name}");
        put!(
            at("the_author_posts_link"),
            print("the_author_posts_link", &[])
        );
        put!(
            at("get_the_author_posts_link"),
            get("get_the_author_posts_link", &[])
        );
        put!(at("comments_number"), print("comments_number", &[]));
        let words = print("comments_number", &["none", "one", "% many"]);
        put!(at("comments_number:words"), words);
        put!(
            at("get_comment_pages_count"),
            get("get_comment_pages_count", &[])
        );
        ser!(
            at("get_previous_comments_link"),
            get("get_previous_comments_link", &[])
        );
        ser!(
            at("get_previous_comments_link:label"),
            get("get_previous_comments_link", &["Back & forth"])
        );
        ser!(
            at("get_next_comments_link"),
            get("get_next_comments_link", &[])
        );
        ser!(
            at("get_next_comments_link:max"),
            call("get_next_comments_link", vec![text("More"), int(5)])
        );
        put!(
            at("previous_comments_link"),
            print("previous_comments_link", &["&larr; Before"])
        );
        let after = vec![text("After &rarr;"), int(9)];
        put!(
            at("next_comments_link"),
            call_print("next_comments_link", after)
        );
        put!(
            at("paginate_comments_links"),
            print("paginate_comments_links", &[])
        );
        let quiet = [("type", text("array")), ("echo", Value::Bool(false))];
        ser!(
            at("paginate_comments_links:array"),
            call("paginate_comments_links", vec![array(&quiet)])
        );
        let listed = [
            ("type", text("list")),
            ("echo", Value::Bool(false)),
            ("prev_text", text("<")),
            ("next_text", text(">")),
            ("add_fragment", text("")),
        ];
        ser!(
            at("paginate_comments_links:list"),
            call("paginate_comments_links", vec![array(&listed)])
        );
        let own = [
            ("echo", Value::Bool(false)),
            ("total", int(4)),
            ("current", int(2)),
            ("base", text("/c/%#%/")),
            ("format", text("")),
        ];
        ser!(
            at("paginate_comments_links:own"),
            call("paginate_comments_links", vec![array(&own)])
        );
        put!(
            at("the_comments_pagination"),
            print("the_comments_pagination", &[])
        );
        let pages = [
            ("prev_text", text("Old")),
            ("next_text", text("New")),
            ("screen_reader_text", text("Pages")),
            ("type", text("array")),
        ];
        let pages = call_print("the_comments_pagination", vec![array(&pages)]);
        put!(at("the_comments_pagination:args"), pages);
        let discuss = [
            ("prev_text", text("Back")),
            ("next_text", text("Forward")),
            ("screen_reader_text", text("Discussion")),
            ("class", text("discuss")),
        ];
        let discuss = call_print("the_comments_navigation", vec![array(&discuss)]);
        put!(at("the_comments_navigation:args"), discuss);
        put!(at("comments_popup_link"), print("comments_popup_link", &[]));
        let popup = ["none", "one", "% many", "css-class", "off"];
        put!(
            at("comments_popup_link:args"),
            print("comments_popup_link", &popup)
        );
        let classed = vec![
            Value::Bool(false),
            Value::Bool(false),
            Value::Bool(false),
            text("a \"b\""),
        ];
        put!(
            at("comments_popup_link:class"),
            call_print("comments_popup_link", classed)
        );
        type Entries<'a> = Vec<(&'a str, Value)>;
        let pages: Vec<(&str, Entries)> = vec![
            ("default", vec![]),
            ("plain", vec![("title_li", text(""))]),
            ("depth1", vec![("title_li", text("")), ("depth", int(1))]),
            ("flat", vec![("title_li", text("")), ("depth", int(-1))]),
            ("depth2", vec![("title_li", text("")), ("depth", int(2))]),
            (
                "dates",
                vec![
                    ("title_li", text("")),
                    ("show_date", text("modified")),
                    ("date_format", text("Y-m-d")),
                ],
            ),
            (
                "created",
                vec![
                    ("title_li", text("Made")),
                    ("show_date", text("created")),
                    ("date_format", text("j F")),
                ],
            ),
            (
                "exclude",
                vec![("title_li", text("")), ("exclude", text("970, 974 x"))],
            ),
            (
                "sorted",
                vec![("title_li", text("")), ("sort_column", text("post_title"))],
            ),
            (
                "spans",
                vec![
                    ("title_li", text("")),
                    ("link_before", text("<span>")),
                    ("link_after", text("</span>")),
                ],
            ),
            (
                "discard",
                vec![("title_li", text("")), ("item_spacing", text("discard"))],
            ),
            (
                "badspacing",
                vec![("title_li", text("")), ("item_spacing", text("nope"))],
            ),
        ];
        for (name, mut page_args) in pages {
            page_args.push(("echo", Value::Bool(false)));
            ser!(
                at(&format!("wp_list_pages:{name}")),
                call("wp_list_pages", vec![array(&page_args)])
            );
        }
        ser!(
            at("wp_list_pages:string"),
            call("wp_list_pages", vec![text("title_li=&depth=1&echo=0")])
        );
        put!(
            at("wp_list_pages:print"),
            call_print("wp_list_pages", vec![array(&[("title_li", text(""))])])
        );
        put!(
            at("wp_list_pages:print-default"),
            print("wp_list_pages", &[])
        );
        let menus: Vec<(&str, Entries)> = vec![
            ("default", vec![]),
            ("home", vec![("show_home", Value::Bool(true))]),
            (
                "words",
                vec![
                    ("show_home", text("Start")),
                    ("link_before", text("<i>")),
                    ("link_after", text("</i>")),
                ],
            ),
            (
                "classes",
                vec![
                    ("menu_class", text("a \"b\"")),
                    ("menu_id", text("main")),
                    ("container", text("nav")),
                ],
            ),
            (
                "ul",
                vec![
                    ("container", text("ul")),
                    ("before", text("")),
                    ("after", text("")),
                ],
            ),
            (
                "spacing",
                vec![("item_spacing", text("preserve")), ("depth", int(1))],
            ),
            ("nocontain", vec![("container", text(""))]),
            (
                "sorted",
                vec![("sort_column", text("post_title")), ("exclude", text("2"))],
            ),
        ];
        for (name, mut menu_args) in menus {
            menu_args.push(("echo", Value::Bool(false)));
            ser!(
                at(&format!("wp_page_menu:{name}")),
                call("wp_page_menu", vec![array(&menu_args)])
            );
        }
        put!(at("wp_page_menu:print"), print("wp_page_menu", &[]));
        let nowhere = |extra: Vec<(&str, Value)>| {
            let mut args = vec![("theme_location", text("nowhere"))];
            args.extend(extra);
            call_print("wp_nav_menu", vec![array(&args)])
        };
        put!(at("wp_nav_menu:fallback"), nowhere(vec![]));
        let more = vec![
            ("container_class", text("c")),
            ("menu_class", text("m")),
            ("menu_id", text("i")),
            ("link_before", text("<b>")),
            ("depth", int(1)),
        ];
        put!(at("wp_nav_menu:fallback-args"), nowhere(more));
        put!(
            at("wp_nav_menu:fallback-ul"),
            nowhere(vec![("container", text("ul"))])
        );
        let archives: Vec<(&str, Entries)> = vec![
            ("default", vec![]),
            ("yearly", vec![("type", text("yearly"))]),
            ("daily", vec![("type", text("daily"))]),
            ("weekly", vec![("type", text("weekly"))]),
            ("post", vec![("type", text("postbypost"))]),
            ("alpha", vec![("type", text("alpha"))]),
            ("count", vec![("show_post_count", Value::Bool(true))]),
            ("limit", vec![("limit", int(2)), ("type", text("daily"))]),
            (
                "asc",
                vec![("order", text("asc")), ("type", text("yearly"))],
            ),
            (
                "option",
                vec![
                    ("format", text("option")),
                    ("before", text("[")),
                    ("after", text("]")),
                    ("show_post_count", int(1)),
                ],
            ),
            (
                "link",
                vec![("format", text("link")), ("type", text("yearly"))],
            ),
            (
                "custom",
                vec![
                    ("format", text("p")),
                    ("before", text("<p>")),
                    ("after", text("</p>")),
                ],
            ),
            (
                "html",
                vec![
                    ("before", text("<b>")),
                    ("after", text("</b>")),
                    ("show_post_count", int(1)),
                ],
            ),
            ("empty", vec![("type", text(""))]),
            ("unknown", vec![("type", text("nope"))]),
            ("zero", vec![("limit", text("abc"))]),
            (
                "selected",
                vec![
                    ("year", int(2026)),
                    ("monthnum", int(9)),
                    ("type", text("monthly")),
                ],
            ),
            (
                "postlimit",
                vec![
                    ("type", text("alpha")),
                    ("limit", int(1)),
                    ("show_post_count", int(1)),
                ],
            ),
        ];
        for (name, mut archive_args) in archives {
            archive_args.push(("echo", Value::Bool(false)));
            ser!(
                at(&format!("wp_get_archives:{name}")),
                call("wp_get_archives", vec![array(&archive_args)])
            );
        }
        ser!(
            at("wp_get_archives:string"),
            call("wp_get_archives", vec![text("type=yearly&limit=1&echo=0")])
        );
        put!(
            at("wp_get_archives:print"),
            call_print("wp_get_archives", vec![array(&[("type", text("yearly"))])])
        );
        put!(
            at("wp_get_archives:print-default"),
            print("wp_get_archives", &[])
        );
        let cats: Vec<(&str, Entries)> = vec![
            ("default", vec![]),
            ("all", vec![("hide_empty", int(0))]),
            (
                "count",
                vec![
                    ("orderby", text("count")),
                    ("order", text("DESC")),
                    ("hide_empty", int(0)),
                ],
            ),
            ("top", vec![("parent", int(0)), ("hide_empty", int(0))]),
            ("number", vec![("number", int(1)), ("hide_empty", int(0))]),
            ("exclude", vec![("exclude", int(1)), ("hide_empty", int(0))]),
            ("ids", vec![("fields", text("ids")), ("hide_empty", int(0))]),
            (
                "names",
                vec![("fields", text("names")), ("hide_empty", int(0))],
            ),
            (
                "tags",
                vec![("taxonomy", text("post_tag")), ("hide_empty", int(0))],
            ),
            (
                "search",
                vec![("search", text("Unc")), ("hide_empty", int(0))],
            ),
        ];
        for (name, cat_args) in cats {
            ser!(
                at(&format!("get_categories:{name}")),
                call("get_categories", vec![array(&cat_args)])
            );
        }
        ser!(
            at("get_categories:string"),
            call(
                "get_categories",
                vec![text("hide_empty=0&orderby=name&order=DESC")]
            )
        );
        ser!(at("get_categories:none"), call("get_categories", vec![]));
        put!(at("wp_login_url"), call("wp_login_url", vec![]));
        put!(
            at("wp_login_url:redirect"),
            call("wp_login_url", vec![text("http://example.org/a b?x=1&y=2")])
        );
        put!(
            at("wp_login_url:zero"),
            call("wp_login_url", vec![text("0")])
        );
        put!(
            at("wp_login_url:reauth"),
            call("wp_login_url", vec![text("/x/"), Value::Bool(true)])
        );
        put!(
            at("wp_registration_url"),
            call("wp_registration_url", vec![])
        );
        put!(at("wp_loginout"), call_print("wp_loginout", vec![]));
        put!(
            at("wp_loginout:redirect"),
            call_print("wp_loginout", vec![text("/back/?a=1&b=2")])
        );
        put!(
            at("wp_loginout:return"),
            call("wp_loginout", vec![text(""), Value::Bool(false)])
        );
        put!(at("wp_register"), call_print("wp_register", vec![]));
        put!(
            at("wp_register:return"),
            call(
                "wp_register",
                vec![text("<p>"), text("</p>"), Value::Bool(false)]
            )
        );
        put!(at("is_user_logged_in"), is("is_user_logged_in", vec![]));
        let uid = theme
            .answer(&call("get_the_author_meta", vec![text("ID")]))
            .unwrap();
        let int_uid = Value::Int(uid.to_int());
        let own = array(&[
            ("class", text("me you")),
            ("extra_attr", text("data-x='1'")),
        ]);
        let over = array(&[
            ("size", int(12)),
            ("alt", text("b")),
            ("default", text("identicon")),
        ]);
        let avatars = [
            ("id", vec![uid.clone()]),
            ("size", vec![uid.clone(), int(48)]),
            ("zero", vec![uid.clone(), int(0)]),
            ("neg", vec![uid.clone(), int(-20)]),
            (
                "alt",
                vec![uid.clone(), int(48), text(""), text("Alt <b>\"x\"</b>")],
            ),
            ("args", vec![uid.clone(), int(32), text(""), text(""), own]),
            (
                "over",
                vec![uid.clone(), int(40), text(""), text("a"), over],
            ),
            ("int", vec![int_uid.clone()]),
            ("missing", vec![int(99999)]),
            ("none", vec![int(0)]),
            ("neg-id", vec![int(-int_uid.to_int())]),
        ];
        for (name, args) in avatars {
            put!(at(&format!("get_avatar:{name}")), call("get_avatar", args));
        }
        let fields = array(&[
            ("author", text("<p>Name <input name=\"author\" /></p>")),
            ("email", text("<p>Mail <input name=\"email\" /></p>")),
        ]);
        let form = array(&[
            ("title_reply", text("Say <b>more</b>")),
            ("label_submit", text("Send")),
            ("class_submit", text("button big")),
            ("comment_notes_before", text("")),
            ("comment_notes_after", text("<p class=\"after\">After</p>")),
            ("id_form", text("discuss")),
            ("novalidate", Value::Bool(true)),
            (
                "comment_field",
                text("<p><textarea name=\"comment\"></textarea></p>"),
            ),
            ("fields", fields),
            ("must_log_in", text("<p>Log in</p>")),
            ("logged_in_as", text("<p>Hello</p>")),
        ]);
        put!(
            at("comment_form:args"),
            call_print("comment_form", vec![form])
        );
    }
    let texts = [
        "",
        "One two three four five six",
        "<p>Some <b>bold</b>\ttext,\nwith   spaces & more</p>",
        "Ends here",
    ];
    for (at, sample) in texts.iter().enumerate() {
        let trim = |args: Vec<Value>| call("wp_trim_words", [vec![text(sample)], args].concat());
        ser!(format!("wp_trim_words:{at}"), trim(vec![]));
        ser!(format!("wp_trim_words:{at}:3"), trim(vec![int(3)]));
        ser!(
            format!("wp_trim_words:{at}:2:more"),
            trim(vec![int(2), text(" [...]")])
        );
        ser!(format!("wp_trim_words:{at}:0"), trim(vec![int(0)]));
        ser!(format!("wp_trim_words:{at}:-1"), trim(vec![int(-1)]));
    }
    let autop = [
        "One\n\nTwo\nthree",
        "<div>Block</div>text",
        "<pre>a\n\nb</pre>\n\nc",
        "   ",
        "A<br />\n<br />B",
    ];
    for (at, sample) in autop.iter().enumerate() {
        put!(format!("wpautop:{at}"), call("wpautop", vec![text(sample)]));
        let plain = call("wpautop", vec![text(sample), Value::Bool(false)]);
        put!(format!("wpautop:{at}:nobr"), plain);
    }
    let emails = [
        "a@b.co",
        "a@b",
        "x.y+z@sub.example.com",
        "a b@example.com",
        "@example.com",
        "a@-b.com",
        "",
        "ab@c.d",
    ];
    for (at, email) in emails.iter().enumerate() {
        ser!(
            format!("is_email:{at}"),
            call("is_email", vec![text(email)])
        );
    }
    let numbers = [
        int(0),
        int(5),
        int(1234),
        int(1234567),
        int(-9876543),
        text("12"),
        Value::Bool(true),
    ];
    let float = |float: f64| Value::Float(hyscribe_phpser::Float::from_f64(float));
    let numbers = [
        numbers.to_vec(),
        vec![
            float(1234.5),
            float(0.5),
            float(2.5),
            float(1.005),
            float(-1234.567),
            text("1.5"),
            float(999.999),
            float(-0.001),
            float(1.0e20),
            text("1e3"),
            float(7.0),
            float(0.125),
        ],
    ]
    .concat();
    for (at, number) in numbers.into_iter().enumerate() {
        put!(
            format!("number_format_i18n:{at}"),
            call("number_format_i18n", vec![number.clone()])
        );
        put!(
            format!("number_format_i18n:{at}:2"),
            call("number_format_i18n", vec![number, int(2)])
        );
    }
    let contexts = [
        text(""),
        text("post"),
        text("data"),
        text("strip"),
        text("entities"),
        text("user_description"),
        text("pre_term_description"),
        text("pre_user_description"),
        text("nope"),
        Value::Bool(true),
        int(0),
        array(&[
            ("b", Value::Array(Vec::new())),
            ("a", array(&[("href", Value::Bool(true))])),
        ]),
    ];
    // The lists are long: the hash of each, as `serialize()` writes it.
    let hash = |args: Vec<Value>| {
        let answer = serialized_answer(theme, call("wp_kses_allowed_html", args));
        hyscribe_phpser::md5(&answer).into_bytes()
    };
    for (at, context) in contexts.into_iter().enumerate() {
        out.push((format!("wp_kses_allowed_html:{at}"), hash(vec![context])));
    }
    out.push(("wp_kses_allowed_html:none".into(), hash(vec![])));
}

/// `get_search_form( $args )`, a theme's own `searchform.php` rendered as
/// Twenty Twenty-One's with the arguments the host answers.
fn search_form(theme: &Theme, setup: &Setup, args: Value) -> Vec<u8> {
    let answer = theme.answer(&ThemeCall::Get("get_search_form".into(), vec![args]));
    let args = match answer {
        Ok(Value::Array(args)) if setup.searchform => Value::Array(args),
        other => return told_answer_text(other),
    };
    let label = args.get_str("aria_label").filter(|label| !label.is_empty());
    let label = label.map_or(String::new(), |label| {
        let label = told(
            theme,
            ThemeCall::Print("esc_attr".into(), vec![label.clone()]),
        );
        format!("aria-label=\"{}\"", String::from_utf8(label).unwrap())
    });
    let id = String::from_utf8(told(theme, get("wp_unique_id", &["search-form-"]))).unwrap();
    let home = told(theme, get("home_url", &["/"]));
    let action = told(
        theme,
        ThemeCall::Print("esc_url".into(), vec![Value::String(home)]),
    );
    let query = String::from_utf8(told(theme, get("get_search_query", &[]))).unwrap();
    format!(
        "<form role=\"search\" {label} method=\"get\" class=\"search-form\" action=\"{}\">\n\
         \t<label for=\"{id}\">Search&hellip;</label>\n\
         \t<input type=\"search\" id=\"{id}\" class=\"search-field\" value=\"{query}\" name=\"s\" />\n\
         \t<input type=\"submit\" class=\"search-submit\" value=\"Search\" />\n\
         </form>\n",
        String::from_utf8(action).unwrap()
    )
    .into_bytes()
}

fn told_answer_text(answer: Result<Value, String>) -> Vec<u8> {
    match answer {
        Ok(Value::String(text)) => text,
        other => format!("{other:?}").into_bytes(),
    }
}

/// The tags that take a post, as `tags.php` records them last over the
/// loop's posts: the loop's own, post 1, an attachment and a post that is
/// not there.
fn post_arg_tags(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    macro_rules! put {
        ($name:expr, $call:expr $(,)?) => {
            out.push(($name, told(theme, $call)))
        };
    }
    // `var_export()`: a string is quoted, false is `false`.
    let export = |call: ThemeCall| match theme.answer(&call) {
        Ok(Value::String(value)) => [&b"'"[..], &value, b"'"].concat(),
        _ => b"false".to_vec(),
    };
    let joined = |call: ThemeCall| match theme.answer(&call) {
        Ok(Value::Array(classes)) => {
            let classes: Vec<Vec<u8>> = classes.iter().map(|(_, c)| c.to_php_string()).collect();
            classes.join(&b' ')
        }
        other => format!("{other:?}").into_bytes(),
    };
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let at = |name: &str| format!("post:{id}:{name}");
        let is = |name: &str, args: &[&str]| {
            let args = args.iter().map(|arg| text(arg)).collect();
            ThemeCall::Conditional(name.into(), args)
        };
        put!(at("the_ID"), print("the_ID", &[]));
        put!(at("get_the_title:1"), get("get_the_title", &["1"]));
        put!(at("get_the_title:gone"), get("get_the_title", &["99999"]));
        put!(at("get_permalink:1"), get("get_permalink", &["1"]));
        put!(at("get_the_permalink"), get("get_the_permalink", &[]));
        let gone = export(get("get_permalink", &["99999"]));
        out.push((at("get_permalink:gone"), gone));
        put!(at("get_the_time"), get("get_the_time", &[]));
        put!(at("get_the_time:U"), get("get_the_time", &["U"]));
        let modified = get("get_the_modified_time", &["G", "1"]);
        put!(at("get_the_modified_time:G"), modified);
        put!(at("get_the_time:g"), get("get_the_time", &["g:i a"]));
        put!(at("get_the_time:1"), get("get_the_time", &["Y", "1"]));
        put!(at("the_time"), print("the_time", &["H:i"]));
        put!(
            at("get_the_modified_date"),
            get("get_the_modified_date", &[])
        );
        let dated = get("get_the_modified_date", &["Y-m-d", "1"]);
        put!(at("get_the_modified_date:1"), dated);
        put!(
            at("get_the_modified_time"),
            get("get_the_modified_time", &[])
        );
        let shown = print("the_modified_date", &["j M", "<b>", "</b>"]);
        put!(at("the_modified_date"), shown);
        put!(
            at("the_modified_time"),
            print("the_modified_time", &["H:i"])
        );
        put!(at("get_the_date:1"), get("get_the_date", &["F j, Y", "1"]));
        let gone = export(get("get_the_date", &["Y", "99999"]));
        out.push((at("get_the_date:gone"), gone));
        put!(at("has_post_thumbnail:1"), is("has_post_thumbnail", &["1"]));
        put!(at("has_post_thumbnail:2"), is("has_post_thumbnail", &["2"]));
        put!(
            at("get_post_thumbnail_id:1"),
            get("get_post_thumbnail_id", &["1"])
        );
        let large = get("get_the_post_thumbnail", &["1", "large"]);
        put!(at("get_the_post_thumbnail:1"), large);
        let class = array(&[("class", text("a b"))]);
        let attr = vec![text("1"), text("thumbnail"), class];
        let attr = ThemeCall::Get("get_the_post_thumbnail".into(), attr);
        put!(at("get_the_post_thumbnail:attr"), attr);
        let url = export(get("get_the_post_thumbnail_url", &["1", "large"]));
        out.push((at("get_the_post_thumbnail_url:1"), url));
        let own = vec![Value::Null, text("medium")];
        let url = export(ThemeCall::Get("get_the_post_thumbnail_url".into(), own));
        out.push((at("get_the_post_thumbnail_url"), url));
        let caption = get("get_the_post_thumbnail_caption", &["1"]);
        put!(at("get_the_post_thumbnail_caption:1"), caption);
        out.push((at("get_post_class"), joined(get("get_post_class", &[]))));
        let given = joined(get("get_post_class", &["x  y", "1"]));
        out.push((at("get_post_class:given"), given));
        let classes = Value::Array(vec![(Key::Int(0), text("x\"")), (Key::Int(1), text("y"))]);
        let gone = ThemeCall::Get("get_post_class".into(), vec![classes, text("99999")]);
        out.push((at("get_post_class:gone"), joined(gone)));
        put!(at("pings_open:1"), is("pings_open", &["1"]));
        put!(at("has_excerpt"), is("has_excerpt", &[]));
        put!(at("has_excerpt:1"), is("has_excerpt", &["1"]));
        put!(at("is_sticky"), is("is_sticky", &[]));
        put!(at("is_sticky:1"), is("is_sticky", &["1"]));
        let mime = export(get("get_post_mime_type", &[]));
        out.push((at("get_post_mime_type"), mime));
        let mime = export(get("get_post_mime_type", &["961"]));
        out.push((at("get_post_mime_type:961"), mime));
        let format = export(get("get_post_format", &[]));
        out.push((at("get_post_format"), format));
        let slug = export(get("get_page_template_slug", &[]));
        out.push((at("get_page_template_slug"), slug));
        let slug = export(get("get_page_template_slug", &["2"]));
        out.push((at("get_page_template_slug:2"), slug));
        put!(at("previous_post_link"), print("previous_post_link", &[]));
        put!(at("next_post_link"), print("next_post_link", &[]));
        let previous = print(
            "previous_post_link",
            &["<span>%link</span>", "%title (%date)", "1"],
        );
        put!(at("previous_post_link:args"), previous);
        let next = print(
            "next_post_link",
            &["%link", "Next: %title", "1", "", "post_tag"],
        );
        put!(at("next_post_link:args"), next);
        put!(
            at("get_previous_post_link"),
            get("get_previous_post_link", &[])
        );
        put!(at("get_next_post_link"), get("get_next_post_link", &[]));
        adjacent_tags(theme, &at, out);
        data_tags(theme, &at, out);
    }
}

/// `var_export()` of a scalar, which `tags.php`'s `$shape` writes the
/// fields of a post with.
fn export(value: &Value) -> Vec<u8> {
    match value {
        Value::Null => b"NULL".to_vec(),
        Value::Bool(flag) => flag.to_string().into_bytes(),
        Value::Int(number) => number.to_string().into_bytes(),
        Value::String(text) => {
            let text = text.iter().flat_map(|&b| match b {
                b'\'' | b'\\' => vec![b'\\', b],
                b => vec![b],
            });
            [&b"'"[..], &text.collect::<Vec<u8>>(), b"'"].concat()
        }
        other => format!("{other:?}").into_bytes(),
    }
}

/// A post a theme is handed, as `tags.php`'s `$shape` writes it; `null` and
/// the empty string as `var_export()` does.
fn shape(answer: Result<Value, String>) -> Vec<u8> {
    let Ok(Value::Object { properties, .. }) = answer else {
        return answer
            .as_ref()
            .map_or_else(|failed| format!("failed: {failed}").into_bytes(), export);
    };
    let order = [
        "ID",
        "post_author",
        "post_date",
        "post_date_gmt",
        "post_title",
        "post_status",
        "comment_status",
        "ping_status",
        "post_name",
        "post_modified",
        "post_modified_gmt",
        "post_parent",
        "guid",
        "menu_order",
        "post_type",
        "post_mime_type",
        "comment_count",
        "filter",
        "post_password",
        "post_content",
        "post_excerpt",
        "password_required",
    ];
    let lines: Vec<Vec<u8>> = order
        .iter()
        .map(|name| {
            let found = properties.iter().find(|(key, _)| key_is(key, name));
            let value = found.map_or(b"missing".to_vec(), |(_, value)| export(value));
            [name.as_bytes(), b"=", &value].concat()
        })
        .collect();
    // Nothing but the fields `tags.php` records.
    assert_eq!(properties.len(), order.len());
    lines.join(&b'\n')
}

fn key_is(key: &Key, name: &str) -> bool {
    matches!(key, Key::String(own) if own == name.as_bytes())
}

/// The posts next to the loop's post, `get_adjacent_post()` and its kin.
fn adjacent_tags(theme: &Theme, at: &dyn Fn(&str) -> String, out: &mut Vec<(String, Vec<u8>)>) {
    let call = |name: &str, args: Vec<Value>| ThemeCall::Get(name.into(), args);
    let flag = Value::Bool;
    let ids = |ids: &[i64]| {
        let ids = ids.iter().enumerate();
        Value::Array(
            ids.map(|(at, id)| (Key::Int(at as i64), Value::Int(*id)))
                .collect(),
        )
    };
    let empty = || text("");
    let cases = [
        ("get_adjacent_post", call("get_adjacent_post", vec![])),
        (
            "get_adjacent_post:next",
            call("get_adjacent_post", vec![flag(false), empty(), flag(false)]),
        ),
        (
            "get_adjacent_post:same",
            call("get_adjacent_post", vec![flag(true)]),
        ),
        (
            "get_adjacent_post:tag",
            call(
                "get_adjacent_post",
                vec![flag(true), empty(), flag(false), text("post_tag")],
            ),
        ),
        (
            "get_adjacent_post:out",
            call(
                "get_adjacent_post",
                vec![flag(false), text("1"), flag(false)],
            ),
        ),
        (
            "get_adjacent_post:tagout",
            call(
                "get_adjacent_post",
                vec![flag(false), ids(&[963]), flag(true)],
            ),
        ),
        (
            "get_adjacent_post:two",
            call(
                "get_adjacent_post",
                vec![flag(false), text("963,1"), flag(false)],
            ),
        ),
        (
            "get_adjacent_post:and",
            call(
                "get_adjacent_post",
                vec![flag(false), text("1 and 963"), flag(true)],
            ),
        ),
        (
            "get_adjacent_post:sameout",
            call("get_adjacent_post", vec![flag(true), text("1"), flag(true)]),
        ),
        (
            "get_adjacent_post:nope",
            call(
                "get_adjacent_post",
                vec![flag(false), empty(), flag(true), text("nope")],
            ),
        ),
        ("get_previous_post", call("get_previous_post", vec![])),
        (
            "get_previous_post:same",
            call("get_previous_post", vec![flag(true)]),
        ),
        (
            "get_next_post:out",
            call("get_next_post", vec![flag(false), text("963")]),
        ),
        (
            "get_next_post:tag",
            call(
                "get_next_post",
                vec![flag(true), ids(&[1]), text("post_tag")],
            ),
        ),
    ];
    for (name, call) in cases {
        out.push((at(name), shape(theme.answer(&call))));
    }
    let links = [
        (
            "previous_post_link:out",
            print_call(
                "previous_post_link",
                vec![text("%link"), text("%title"), flag(false), text("963")],
            ),
        ),
        (
            "next_post_link:out",
            print_call(
                "next_post_link",
                vec![text("%link"), text("%title"), flag(false), ids(&[1])],
            ),
        ),
        (
            "next_post_link:nope",
            print_call(
                "next_post_link",
                vec![
                    text("%link"),
                    text("%title"),
                    flag(false),
                    empty(),
                    text("nope"),
                ],
            ),
        ),
        (
            "the_post_navigation:out",
            print_call(
                "the_post_navigation",
                vec![array(&[("excluded_terms", text("963"))])],
            ),
        ),
        (
            "the_post_navigation:sameout",
            print_call(
                "the_post_navigation",
                vec![array(&[
                    ("in_same_term", flag(true)),
                    ("excluded_terms", ids(&[1])),
                ])],
            ),
        ),
    ];
    for (name, call) in links {
        out.push((at(name), told(theme, call)));
    }
}

/// A value as `$show()` of `tags.php` writes it: a term as its fields, an
/// array by its keys, the rest as `var_export()`.
fn show(value: &Value) -> Vec<u8> {
    let Value::Array(items) = value else {
        return export(value);
    };
    let field = |name: &str| items.iter().find(|(key, _)| key_is(key, name));
    if field("term_id").is_some() {
        let mut names = vec![
            "term_id",
            "name",
            "slug",
            "taxonomy",
            "description",
            "parent",
            "count",
        ];
        // The old names `get_the_category()` adds.
        if field("cat_ID").is_some() {
            let old = ["cat_ID", "category_count", "category_description"];
            names.extend(old.into_iter().chain([
                "cat_name",
                "category_nicename",
                "category_parent",
            ]));
        }
        let parts: Vec<Vec<u8>> = names
            .iter()
            .map(|name| field(name).map_or_else(Vec::new, |(_, v)| v.to_php_string()))
            .collect();
        return [&b"term("[..], &parts.join(&b'|'), b")"].concat();
    }
    let parts: Vec<Vec<u8>> = items
        .iter()
        .map(|(key, item)| {
            let key = match key {
                Key::Int(number) => Value::Int(*number),
                Key::String(name) => Value::String(name.clone()),
            };
            [export(&key), b"=>".to_vec(), show(item)].concat()
        })
        .collect();
    [&b"["[..], &parts.join(&b','), b"]"].concat()
}

/// The tags that read a post's terms, content, fields, trackback address,
/// attachment type and gallery, in the order `tags.php` records them.
fn data_tags(theme: &Theme, at: &dyn Fn(&str) -> String, out: &mut Vec<(String, Vec<u8>)>) {
    let id = Value::Int(
        String::from_utf8(told(theme, get("get_the_ID", &[])))
            .unwrap()
            .parse()
            .unwrap(),
    );
    let call = |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Get(name.into(), args));
    let int = Value::Int;
    let fields = |fields: &str| array(&[("fields", text(fields))]);
    let shown = |out: &mut Vec<(String, Vec<u8>)>, name: &str, answer: Result<Value, String>| {
        let shown = answer.map_or_else(
            |failed| format!("failed: {failed}").into_bytes(),
            |v| show(&v),
        );
        out.push((at(name), shown));
    };
    let told_as = |out: &mut Vec<(String, Vec<u8>)>, name: &str, call: ThemeCall| {
        out.push((at(name), told(theme, call)));
    };
    shown(out, "get_the_category", call("get_the_category", vec![]));
    shown(
        out,
        "get_the_category:1",
        call("get_the_category", vec![int(1)]),
    );
    shown(
        out,
        "get_the_category:gone",
        call("get_the_category", vec![int(99999)]),
    );
    shown(
        out,
        "get_the_category:private",
        call("get_the_category", vec![int(966)]),
    );
    shown(
        out,
        "wp_get_post_terms",
        call("wp_get_post_terms", vec![id.clone()]),
    );
    let terms = |post: Value, taxonomy: &str, args: Option<Value>| {
        let mut all = vec![post, text(taxonomy)];
        all.extend(args);
        call("wp_get_post_terms", all)
    };
    shown(out, "wp_get_post_terms:1", terms(int(1), "post_tag", None));
    shown(
        out,
        "wp_get_post_terms:category",
        terms(id.clone(), "category", None),
    );
    shown(
        out,
        "wp_get_post_terms:format",
        terms(id.clone(), "post_format", None),
    );
    shown(
        out,
        "wp_get_post_terms:zero",
        terms(int(0), "category", None),
    );
    for name in [
        "all", "ids", "names", "slugs", "id=>name", "id=>slug", "count",
    ] {
        shown(
            out,
            &format!("wp_get_post_terms:{name}"),
            terms(int(1), "post_tag", Some(fields(name))),
        );
        let categories = call("wp_get_post_categories", vec![id.clone(), fields(name)]);
        shown(out, &format!("wp_get_post_categories:{name}"), categories);
    }
    let ordered = array(&[("orderby", text("term_id")), ("order", text("DESC"))]);
    shown(
        out,
        "wp_get_post_terms:order",
        terms(id.clone(), "category", Some(ordered)),
    );
    let slugs = array(&[("orderby", text("slug")), ("order", text("asc"))]);
    shown(
        out,
        "wp_get_post_terms:slug",
        terms(int(1), "post_tag", Some(slugs)),
    );
    shown(
        out,
        "wp_get_post_categories",
        call("wp_get_post_categories", vec![]),
    );
    shown(
        out,
        "wp_get_post_categories:1",
        call("wp_get_post_categories", vec![int(1)]),
    );
    let object = |ids: Value, taxonomy: Value, args: Option<Value>| {
        let mut all = vec![ids, taxonomy];
        all.extend(args);
        call("wp_get_object_terms", all)
    };
    let list = |ids: &[Value]| {
        Value::Array(
            ids.iter()
                .cloned()
                .enumerate()
                .map(|(at, id)| (Key::Int(at as i64), id))
                .collect(),
        )
    };
    shown(
        out,
        "wp_get_object_terms",
        object(id.clone(), text("post_tag"), None),
    );
    let two = object(
        list(&[id.clone(), int(1)]),
        text("category"),
        Some(fields("ids")),
    );
    shown(out, "wp_get_object_terms:two", two);
    let as_text = Value::String(id.to_php_string());
    let by_string = object(as_text, list(&[text("category")]), Some(fields("names")));
    shown(out, "wp_get_object_terms:string", by_string);
    let private = object(
        list(&[int(966), int(1)]),
        text("post_tag"),
        Some(fields("ids")),
    );
    shown(out, "wp_get_object_terms:private", private);
    shown(
        out,
        "wp_get_object_terms:none",
        object(list(&[]), text("post_tag"), None),
    );
    let content = |args: Vec<Value>| ThemeCall::Get("get_the_content".into(), args);
    told_as(out, "get_the_content", content(vec![]));
    told_as(
        out,
        "get_the_content:text",
        content(vec![text("Read <b>more</b>")]),
    );
    told_as(out, "get_the_content:empty", content(vec![text("")]));
    told_as(
        out,
        "get_the_content:strip",
        content(vec![Value::Null, Value::Bool(true)]),
    );
    told_as(
        out,
        "get_the_content:post",
        content(vec![Value::Null, Value::Bool(false), int(1)]),
    );
    told_as(
        out,
        "get_the_content:gone",
        content(vec![Value::Null, Value::Bool(false), int(99999)]),
    );
    told_as(
        out,
        "get_the_content:private",
        content(vec![Value::Null, Value::Bool(false), int(966)]),
    );
    let field = |args: Vec<Value>| ThemeCall::Get("get_post_field".into(), args);
    told_as(
        out,
        "get_post_field:post_author",
        field(vec![text("post_author")]),
    );
    told_as(
        out,
        "get_post_field:post_author:1",
        field(vec![text("post_author"), int(1)]),
    );
    told_as(
        out,
        "get_post_field:post_excerpt",
        field(vec![text("post_excerpt")]),
    );
    told_as(
        out,
        "get_post_field:post_excerpt:protected",
        field(vec![text("post_excerpt"), int(965)]),
    );
    told_as(
        out,
        "get_post_field:post_excerpt:raw",
        field(vec![text("post_excerpt"), int(1), text("raw")]),
    );
    told_as(
        out,
        "get_post_field:post_excerpt:gone",
        field(vec![text("post_excerpt"), int(99999)]),
    );
    let pages = |args: Value| ThemeCall::Get("wp_link_pages".into(), vec![args]);
    let quiet = array(&[("echo", int(0))]);
    told_as(out, "wp_link_pages:get", pages(quiet.clone()));
    let styled = array(&[
        ("echo", int(0)),
        ("before", text("<nav>")),
        ("after", text("</nav>")),
        ("link_before", text("<i>")),
        ("link_after", text("</i>")),
        ("aria_current", text("step")),
        ("separator", text(" | ")),
        ("pagelink", text("Page %")),
    ]);
    told_as(out, "wp_link_pages:args", pages(styled));
    let next = array(&[
        ("echo", int(0)),
        ("next_or_number", text("next")),
        ("nextpagelink", text("On")),
        ("previouspagelink", text("Back")),
    ]);
    told_as(out, "wp_link_pages:next", pages(next));
    told_as(
        out,
        "wp_link_pages:query",
        pages(text("echo=0&before=<b>&after=</b>")),
    );
    told_as(
        out,
        "wp_link_pages:quiet",
        print_call("wp_link_pages", vec![quiet]),
    );
    let shown_args = array(&[("before", text("<nav>")), ("after", text("</nav>"))]);
    told_as(
        out,
        "wp_link_pages:echo",
        print_call("wp_link_pages", vec![shown_args]),
    );
    told_as(out, "get_trackback_url", get("get_trackback_url", &[]));
    let image = |args: Vec<Value>| ThemeCall::Get("wp_attachment_is_image".into(), args);
    told_as(out, "wp_attachment_is_image", image(vec![]));
    told_as(out, "wp_attachment_is_image:1", image(vec![int(1)]));
    told_as(
        out,
        "get_previous_image_link",
        get("get_previous_image_link", &[]),
    );
    told_as(out, "get_next_image_link", get("get_next_image_link", &[]));
    let medium = get("get_previous_image_link", &["medium"]);
    told_as(out, "get_previous_image_link:medium", medium);
    told_as(
        out,
        "get_next_image_link:none",
        get("get_next_image_link", &["none"]),
    );
    told_as(
        out,
        "previous_image_link",
        print("previous_image_link", &[]),
    );
    told_as(
        out,
        "next_image_link",
        print("next_image_link", &["thumbnail"]),
    );
    shown(out, "get_post_gallery", call("get_post_gallery", vec![]));
    shown(
        out,
        "get_post_gallery:1",
        call("get_post_gallery", vec![int(1)]),
    );
    shown(
        out,
        "get_post_gallery:gone",
        call("get_post_gallery", vec![int(99999)]),
    );
    shown(
        out,
        "get_the_post_thumbnail_url",
        call("get_the_post_thumbnail_url", vec![]),
    );
}

fn print_call(name: &str, args: Vec<Value>) -> ThemeCall {
    ThemeCall::Print(name.into(), args)
}

/// The edit links `tags.php` records as a user, for each post.
fn edit_links(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
        let id = String::from_utf8(told(theme, get("get_the_ID", &[]))).unwrap();
        let link = match theme.answer(&get("get_edit_post_link", &[])) {
            Ok(Value::Null) => Vec::new(),
            other => told_answer_text(other),
        };
        out.push((format!("post:{id}:get_edit_post_link"), link));
        let title = String::from_utf8(told(theme, get("get_the_title", &[]))).unwrap();
        let edit = format!("Edit <span class=\"screen-reader-text\">{title}</span>");
        let edit = print(
            "edit_post_link",
            &[edit.as_str(), "<span class=\"edit-link\">", "</span>"],
        );
        out.push((format!("post:{id}:edit_post_link"), told(theme, edit)));
        out.push((
            format!("post:{id}:edit_post_link:default"),
            told(theme, print("edit_post_link", &[])),
        ));
    }
}

/// The tags of the theme's mods and its custom logo, which `tags.php`
/// records last.
fn mod_tags(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    let serialized = |answer: Result<Value, String>| match answer {
        Ok(value) => hyscribe_phpser::encode(&value),
        other => format!("{other:?}").into_bytes(),
    };
    let mods = theme.answer(&get("get_theme_mods", &[]));
    out.push(("get_theme_mods".into(), serialized(mods)));
    let defaults = [
        ("custom_logo", Value::Bool(false)),
        ("background_color", text("D1E4DD")),
        ("display_title_and_tagline", Value::Bool(true)),
        ("nav_menu_locations", Value::Bool(false)),
        ("oracle_null", text("kept")),
        ("oracle_missing", Value::Bool(false)),
        ("oracle_missing", text("%s/a.png")),
        ("oracle_missing", text("%2$s/b%")),
        ("oracle_missing", text("%1$s|%2$s%%")),
        ("oracle_missing", text("50%\n")),
        ("oracle_missing", text("50%")),
    ];
    for (at, (name, default)) in defaults.into_iter().enumerate() {
        let got = theme.answer(&ThemeCall::GetMod(name.into(), Some(default)));
        out.push((format!("get_theme_mod:{at}"), serialized(got)));
    }
    out.push((
        "get_custom_logo".into(),
        told(theme, get("get_custom_logo", &[])),
    ));
}

/// The custom header tags `tags.php` records last: for a theme without a
/// header, then with one, over theme mods the filters answer.
fn header_tags(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let cases: Vec<(&str, Vec<(&str, Value)>)> = vec![
        ("none", vec![]),
        ("default", vec![]),
        (
            "removed",
            vec![
                ("header_image", text("remove-header")),
                ("header_textcolor", text("blank")),
            ],
        ),
        (
            "custom",
            vec![
                (
                    "header_image",
                    text("https://cdn.example.org/a b.jpg?x=1&y=2"),
                ),
                ("header_textcolor", text("ff0000")),
                (
                    "header_image_data",
                    array(&[
                        ("url", text("x")),
                        ("width", text("500")),
                        ("height", text("100.5")),
                        ("description", text("d")),
                    ]),
                ),
            ],
        ),
        (
            "random",
            vec![("header_image", text("random-default-image"))],
        ),
        (
            "scheme",
            vec![("header_image", text("//cdn.example.org/b.png"))],
        ),
        ("bad", vec![("header_image", Value::Int(7))]),
        ("empty", vec![("header_image", text(""))]),
        (
            "video",
            vec![
                ("external_header_video", text("https://example.org/v.mp4")),
                ("header_image", text("")),
            ],
        ),
        (
            "videos",
            vec![
                ("external_header_video", text("http://example.org/v.webm")),
                ("header_video", Value::Int(0)),
            ],
        ),
    ];
    for (case, mods) in cases {
        if case == "default" {
            let support = array(&[
                ("default-image", text("http://example.org/h.jpg")),
                ("width", Value::Int(1000)),
                ("height", Value::Int(250)),
                ("default-text-color", text("336699")),
                ("header-text", Value::Bool(true)),
                ("video", Value::Bool(true)),
            ]);
            let added = ThemeCall::AddSupport("custom-header".into(), vec![support]);
            theme.answer(&added).unwrap();
        }
        let answers: Vec<(String, Value)> = mods
            .into_iter()
            .map(|(name, value)| (format!("theme_mod_{name}"), value))
            .collect();
        let answers: Vec<(&str, Value)> = answers
            .iter()
            .map(|(hook, value)| (hook.as_str(), value.clone()))
            .collect();
        let (tags, _) = hyscribe_testkit::hooks::recorded(&answers, || {
            let at = |name: &str| format!("header:{case}:{name}");
            let is = |name: &str| ThemeCall::Conditional(name.into(), Vec::new());
            let serialized = |call: ThemeCall| serialized_answer(theme, call);
            let mut tags = vec![
                (
                    at("get_header_image"),
                    serialized(get("get_header_image", &[])),
                ),
                (at("has_header_image"), told(theme, is("has_header_image"))),
                (
                    at("get_header_textcolor"),
                    serialized(get("get_header_textcolor", &[])),
                ),
                (
                    at("display_header_text"),
                    told(theme, get("display_header_text", &[])),
                ),
                (at("header_image"), told(theme, print("header_image", &[]))),
                (
                    at("header_textcolor"),
                    told(theme, print("header_textcolor", &[])),
                ),
                (
                    at("get_custom_header"),
                    serialized(get("get_custom_header", &[])),
                ),
                (
                    at("the_header_image_tag"),
                    told(theme, print("the_header_image_tag", &[])),
                ),
                (
                    at("has_custom_header"),
                    told(theme, is("has_custom_header")),
                ),
                (
                    at("is_header_video_active"),
                    told(theme, is("is_header_video_active")),
                ),
                (at("has_header_video"), told(theme, is("has_header_video"))),
                (
                    at("get_header_video_url"),
                    serialized(get("get_header_video_url", &[])),
                ),
                (
                    at("the_header_video_url"),
                    told(theme, print("the_header_video_url", &[])),
                ),
            ];
            let shown = told(theme, is("is_header_video_active")) == b"true"
                && told(theme, is("has_header_video")) == b"true";
            if !shown {
                tags.push((
                    at("the_custom_header_markup"),
                    told(theme, print("the_custom_header_markup", &[])),
                ));
            }
            tags
        });
        out.extend(tags);
    }
}

/// `is_multi_author()`, which `tags.php` records before the header tags.
fn out_multi(theme: &Theme, out: &mut Vec<(String, Vec<u8>)>) {
    let multi = ThemeCall::Conditional("is_multi_author".into(), Vec::new());
    out.push(("is_multi_author".into(), told(theme, multi)));
}

fn told_answer(answer: Result<Value, String>) -> Vec<u8> {
    match answer {
        Ok(Value::Bool(false)) => b"false".to_vec(),
        other => format!("{other:?}").into_bytes(),
    }
}

/// Hello's template tags answer on each page of
/// `reference/pages/default.list` as PHP answers them where its template
/// loader has picked the template, over the default install and with a
/// custom logo and menus, and on the author archives of
/// `reference/theme-tags/authors.list` with author archives on.
#[tokio::test(flavor = "multi_thread")]
async fn hello_s_tags_answer_as_php() {
    tags_answer_as_php(GOLDEN, &hello_setup(), 276).await;
}

/// Twenty Twenty-One's template tags answer as PHP answers them, on the
/// pages and with the content Hello's do.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_s_tags_answer_as_php() {
    tags_answer_as_php(TT1_GOLDEN, &tt1_setup(), 158).await;
}

/// The tags of `golden`'s `count` pages answer as PHP answered them, with
/// the theme set up as `setup` says.
async fn tags_answer_as_php(golden: &str, setup: &Setup, count: usize) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = with_content().await;
    let mut sites: HashMap<String, Arc<Site>> = HashMap::new();
    let (mut failures, mut pages) = (Vec::new(), 0);
    let mut lines = golden.lines().peekable();
    while let Some(line) = lines.next() {
        let fields: Vec<&str> = line.strip_prefix("page\t").unwrap().split('\t').collect();
        let mut expected = Vec::new();
        while let Some(tag) = lines.peek().and_then(|l| l.strip_prefix("tag\t")) {
            let (name, value) = tag.split_once('\t').unwrap();
            lines.next();
            expected.push((name.to_string(), hyscribe_testkit::unhex(value)));
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        if expected.is_empty() {
            continue;
        }
        let site = match sites.get(fields[0]) {
            Some(site) => site.clone(),
            None => {
                let config = if fields[0].starts_with("_tags=content") {
                    content.clone()
                } else if fields[0].starts_with("_tags=pages") {
                    content_db(include_str!(
                        "../../../../../reference/theme-tags/pages.sql"
                    ))
                    .await
                } else if fields[0].starts_with("_tags=paging") {
                    content_db(include_str!(
                        "../../../../../reference/theme-tags/paging.sql"
                    ))
                    .await
                } else if fields[0].starts_with("_tags=media") {
                    content_db(include_str!(
                        "../../../../../reference/theme-tags/media.sql"
                    ))
                    .await
                } else if fields[0].starts_with("_tags=protected") {
                    content_db(include_str!(
                        "../../../../../reference/theme-tags/protected.sql"
                    ))
                    .await
                } else if fields[0].starts_with("_tags=authors") {
                    // The scratch database again, its content's pages done.
                    content_db(include_str!("../../../../../reference/pages/authors.sql")).await
                } else {
                    hyscribe_testkit::fixture_database()
                };
                let site = site_on(&config, fields[0]).await;
                sites.insert(fields[0].into(), site.clone());
                site
            }
        };
        let Some((request, _, _)) = page_of(&site, &path).await else {
            failures.push(format!("{} {path}: no page", fields[0]));
            continue;
        };
        let calls = setup.calls.clone();
        let replay = Setup {
            calls: Vec::new(),
            ..*setup
        };
        let mut viewers = Vec::new();
        for user in [1, 750] {
            viewers.push(crate::viewer::of_user(&site, user).await);
        }
        let image_template = fields[0].contains("template=twentytwentyone");
        let got = tokio::task::spawn_blocking(move || {
            let theme = Theme::default();
            theme.classic();
            let support = ThemeCall::AddSupport("responsive-embeds".into(), Vec::new());
            assert_eq!(theme.answer(&support), Ok(Value::Null));
            assert_eq!(theme.answer(&support), Ok(Value::Null));
            let support = ThemeCall::AddSupport("post-thumbnails".into(), Vec::new());
            assert_eq!(theme.answer(&support), Ok(Value::Null));
            for call in &calls {
                assert!(theme.answer(call).is_ok());
            }
            let mut files = hello_files();
            // Twenty Twenty-One's template for image attachments.
            if image_template {
                files.push(TemplateFile {
                    file: "image.php".into(),
                    name: None,
                    post_types: Vec::new(),
                });
            }
            if replay.searchform {
                files.push(TemplateFile {
                    file: "searchform.php".into(),
                    name: None,
                    post_types: Vec::new(),
                });
            }
            // Neither theme has a `theme.json`.
            let global = hyscribe_render::theme::classic_global_styles((None, None), None, &|f| {
                theme.theme_support(f)
            });
            let head = (&untitled(), Some(Arc::new(global)));
            theme.begin((&site, &request), &files, head);
            let mut got = tags(&theme, &request, &replay);
            // As in PHP's one process, the mods and the logo come after
            // the page's other images used the first image's priority.
            let mut last = Vec::new();
            mod_tags(&theme, &mut last);
            out_multi(&theme, &mut last);
            header_tags(&theme, &mut last);
            assert!(theme.end(Ok(Vec::new())).is_ok());
            // The edit links, as each user.
            for viewer in viewers {
                theme.view_as(viewer);
                theme.begin((&site, &request), &files, (&untitled(), None));
                edit_links(&theme, &mut got);
                assert!(theme.end(Ok(Vec::new())).is_ok());
            }
            got.extend(last);
            got
        })
        .await
        .unwrap();
        for ((name, php), (_, ours)) in expected.iter().zip(&got) {
            let own = setup.own.iter().any(|own| name.ends_with(own));
            // hs-admin's screens (ADR 0008).
            let php = &match name.contains("edit_post_link") {
                true => hyscribe_testkit::hs_admin_page(&String::from_utf8_lossy(php)).into_bytes(),
                false => php.clone(),
            };
            // The comment pages the latest comments block links to after
            // `comments_template()` over paged comments are not ported.
            let paged =
                fields[0].contains("page_comments=1") && name.starts_with("dynamic_sidebar");
            // A draft page a visitor asks for is the queried object PHP
            // counts and titles, though it shows a 404; a template is
            // never handed its title or its count.
            let draft = (path == "/privacy-policy/" || path.contains("page_id=3&preview"))
                && (name == "found_posts" || name.starts_with("single_post_title"));
            // A post whose password was not given has no comments set up,
            // whatever its theme checks, so none are handed out: PHP's
            // theme here lists them, ours must not show their text, and the
            // password form of `the_content` is the block theme's button.
            let guarded = fields[0].starts_with("_tags=protected");
            if guarded {
                assert!(
                    !String::from_utf8_lossy(ours).contains("Kept behind the password."),
                    "{name} hands out a protected post's comment"
                );
            }
            if php != ours && !own && !paged && !draft && !guarded {
                failures.push(format!(
                    "{} {path} {name}:\n  php:  {}\n  ours: {}",
                    fields[0],
                    String::from_utf8_lossy(php),
                    String::from_utf8_lossy(ours)
                ));
            }
        }
        assert_eq!(expected.len(), got.len(), "{path}");
        pages += 1;
    }
    assert_eq!(pages, count);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The calls of `reference/theme-tags/more.list` answer as PHP answered
/// them (`reference/theme-tags/golden.sh more`), over its content and the
/// supports and mods each of its pages sets up; so do the filters it
/// watches, and the scripts the page's footer prints.
#[tokio::test(flavor = "multi_thread")]
async fn tags_with_their_arguments_answer_as_php() {
    let golden = include_str!("../../../tests/golden/theme-tags-more.tsv");
    let cases = include_str!("../../../../../reference/theme-tags/more.list");
    let content = concat!(
        include_str!("../../../../../reference/theme-tags/media.sql"),
        include_str!("../../../../../reference/theme-tags/more.sql")
    );
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    replays((golden, cases), content, options).await;
}

/// The page lists, the archives of a post type and the avatars answer by
/// their arguments as PHP does (`reference/theme-tags/golden.sh lists`).
#[tokio::test(flavor = "multi_thread")]
async fn lists_and_avatars_follow_their_arguments_as_php_s() {
    let golden = include_str!("../../../tests/golden/theme-tags-lists.tsv");
    let cases = include_str!("../../../../../reference/theme-tags/lists.list");
    let content = concat!(
        include_str!("../../../../../reference/pages/authors.sql"),
        include_str!("../../../../../reference/theme-tags/pages.sql")
    );
    // Recorded under a bare theme, whose supports these calls do not read.
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    replays((golden, cases), content, options).await;
}

/// The tags the ports of themes and plugins call by name answer as PHP
/// answered them (`reference/theme-tags/golden.sh ports`), a theme and,
/// those an extension may call, an extension too; the template hierarchy
/// filters are handed the names PHP hands them.
#[tokio::test(flavor = "multi_thread")]
async fn the_ports_tags_answer_as_php() {
    let golden = include_str!("../../../tests/golden/theme-tags-ports.tsv");
    let cases = include_str!("../../../../../reference/theme-tags/ports.list");
    let content = concat!(
        include_str!("../../../../../reference/theme-tags/media.sql"),
        include_str!("../../../../../reference/theme-tags/protected.sql"),
        include_str!("../../../../../reference/theme-tags/ports.sql")
    );
    let options = "template=twentytwentyone&stylesheet=twentytwentyone";
    replays((golden, cases), content, options).await;
}

/// `body_class()` with a theme's own classes and `is_author()` naming an
/// author answer as PHP does (`reference/theme-tags/golden.sh classes`): an
/// ID, a nickname or a nicename names one, never the display name.
#[tokio::test(flavor = "multi_thread")]
async fn body_classes_and_named_authors_answer_as_php_s() {
    let golden = include_str!("../../../tests/golden/theme-tags-classes.tsv");
    let cases = include_str!("../../../../../reference/theme-tags/classes.list");
    let content = include_str!("../../../../../reference/pages/authors.sql");
    let options = "template=hyscribe-classic-fixture&stylesheet=hyscribe-classic-fixture";
    replays((golden, cases), content, options).await;
}

/// `the_author_meta()` and `get_the_author_meta()` answer a theme as PHP
/// answered it (`reference/theme-tags/golden.sh author`), through the
/// filters of the field.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_s_fields_print_as_php_s() {
    let golden = include_str!("../../../tests/golden/theme-tags-author.tsv");
    let cases = include_str!("../../../../../reference/theme-tags/author.list");
    let content = include_str!("../../../../../reference/pages/authors.sql");
    let options = "template=twentytwentyone&stylesheet=twentytwentyone";
    replays((golden, cases), content, options).await;
}

/// The rows of `golden` are what each page of `cases` records over
/// `content` with `options`.
async fn replays((golden, cases): (&str, &str), content: &str, options: &str) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = content_db(content).await;
    let site = site_on(&content, options).await;
    let mut lines = golden.lines();
    let (mut failures, mut compared) = (Vec::new(), 0);
    for case in cases.split("page\t").skip(1) {
        let (path, steps) = case.split_once('\n').unwrap();
        assert!(lines.next().unwrap().starts_with("page\t"));
        let (request, candidates, _) = page_of(&site, path).await.unwrap();
        let (site, steps) = (site.clone(), steps.to_string());
        let got =
            tokio::task::spawn_blocking(move || replayed(&site, (request, candidates), &steps));
        for (name, ours) in got.await.unwrap() {
            let line = lines.next().unwrap();
            let (php, value) = line
                .strip_prefix("tag\t")
                .unwrap()
                .split_once('\t')
                .unwrap();
            let value = String::from_utf8(hyscribe_testkit::unhex(value)).unwrap();
            compared += 1;
            if (php, &value) != (name.as_str(), &ours) {
                failures.push(format!("{path} {php}:\n  php:  {value}\n  ours: {ours}"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let recorded = golden.lines().filter(|line| line.starts_with("tag\t"));
    assert_eq!((lines.next(), compared), (None, recorded.count()));
}

/// What the `steps` of a page of `more.list` record, by name.
fn replayed(
    site: &Arc<Site>,
    (mut request, candidates): (Request, Vec<String>),
    steps: &str,
) -> Vec<(String, String)> {
    // The cookie of the page, which its line sets first.
    if let Some(password) = steps.strip_prefix("postpass\t") {
        let password = password.split('\t').next().unwrap();
        let hash = hyscribe_auth::postpass::hash_post_password(password.as_bytes());
        request.postpass = Some(hash);
    }
    let request = &request;
    let theme = Theme::default();
    theme.classic();
    theme.begin((site, request), &hello_files(), (&untitled(), None));
    if theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
        theme.answer(&ThemeCall::ThePost).unwrap();
    }
    let json = |value: &Value| {
        let json = hyscribe_phpser::json_encode(value).unwrap();
        String::from_utf8(json).unwrap()
    };
    let (mut mods, mut watched, mut got) = (Vec::new(), Vec::new(), Vec::new());
    for step in steps.lines() {
        let fields: Vec<&str> = step.split('\t').collect();
        let given = fields
            .get(2)
            .map(|given| hyscribe_phpser::json_decode(given.as_bytes()).unwrap());
        let name = fields.get(1).copied().unwrap_or_default().to_string();
        let args = || match given.clone() {
            Some(Value::Array(args)) => args.into_iter().map(|(_, arg)| arg).collect(),
            other => panic!("{other:?}"),
        };
        let call = match fields[0] {
            "support" => {
                let call = ThemeCall::AddSupport(name, given.into_iter().collect());
                theme.answer(&call).unwrap();
                continue;
            }
            "mod" => {
                let hook = format!("theme_mod_{name}");
                mods.retain(|(known, _)| *known != hook);
                mods.push((hook, given.unwrap()));
                continue;
            }
            "watch" => {
                watched.push(name);
                continue;
            }
            "postpass" => continue,
            "hierarchy" => {
                // Twenty Twenty-One's templates.
                let files = [
                    "404", "archive", "image", "index", "page", "search", "single",
                ];
                let has = |names: &[String]| names.iter().any(|n| files.contains(&n.as_str()));
                let (_, fired) = hyscribe_testkit::hooks::recorded(&[], || {
                    crate::template_hierarchy(request, candidates.clone(), false, &has)
                });
                let hook = |(hook, files, _): (String, Value, Vec<Value>)| {
                    let hook = Value::String(hook.into_bytes());
                    Value::Array(vec![(Key::Int(0), hook), (Key::Int(1), files)])
                };
                let fired = fired.into_iter().map(hook).enumerate();
                let fired = fired.map(|(at, fired)| (Key::Int(at as i64), fired));
                got.push(("hierarchy".into(), json(&Value::Array(fired.collect()))));
                continue;
            }
            "scripts" => {
                let printed = theme.print_scripts(true, &[]);
                got.push(("scripts".into(), String::from_utf8(printed).unwrap()));
                continue;
            }
            "print" => ThemeCall::Print(name.clone(), args()),
            "echo" => ThemeCall::Print(name.clone(), args()),
            "is" => ThemeCall::Conditional(name.clone(), args()),
            _ if name.starts_with("is_") => ThemeCall::Conditional(name.clone(), args()),
            _ => ThemeCall::Get(name.clone(), args()),
        };
        let answers: Vec<(&str, Value)> = mods
            .iter()
            .map(|(hook, value)| (hook.as_str(), value.clone()))
            .collect();
        // A recorder attaches every hook, and some tags are unserved filtered.
        let (answer, fired) = if answers.is_empty() && watched.is_empty() {
            (theme.answer(&call), Vec::new())
        } else {
            hyscribe_testkit::hooks::recorded(&answers, || theme.answer(&call))
        };
        // An extension's call answers the same.
        let asked = match &call {
            ThemeCall::Conditional(name, args) => {
                ContextCall::Conditional(name.clone(), args.clone())
            }
            _ => ContextCall::Get(name.clone(), args()),
        };
        if name == "post_password_required" || name == "get_the_password_form" {
            assert_eq!(theme.context(&asked, &|_| true), answer, "{name}");
            let hidden = theme.context(&asked, &|_| false);
            assert!(hidden.is_err(), "{name}");
        }
        for (hook, value, args) in fired {
            if watched.contains(&hook) {
                let values = std::iter::once(value).chain(args).enumerate();
                let values = values.map(|(at, value)| (Key::Int(at as i64), value));
                got.push((
                    format!("watch {hook}"),
                    json(&Value::Array(values.collect())),
                ));
            }
        }
        let shown = match (&call, answer) {
            (ThemeCall::Print(..), Ok(Value::String(printed))) => {
                String::from_utf8(printed).unwrap()
            }
            (_, Ok(value)) => format!("[{},\"\"]", json(&value)),
            (_, Err(failed)) => failed,
        };
        got.push((format!("{} {name}", fields[0]), shown));
    }
    assert!(theme.end(Ok(Vec::new())).is_ok());
    got
}

/// PHP's `wp_list_comments()` with a theme's callbacks,
/// `reference/comment-callback/golden.sh`.
const CALLBACK_GOLDEN: &str = include_str!("../../../tests/golden/comment-callback.tsv");

/// The callbacks of `reference/comment-callback/cases.php`: callback 1
/// prints a comment's item and callback 2 its end, from the comment tags
/// and the arguments they are given.
/// A `ThemeCall` that names a tag and its arguments.
type Maker = fn(String, Vec<Value>) -> ThemeCall;

struct CommentPort(Arc<Theme>);

impl CommentPort {
    /// What the tag `name` of `kind` prints or answers, as text.
    fn tag(
        &self,
        kind: fn(String, Vec<Value>) -> ThemeCall,
        name: &str,
        args: &[Value],
    ) -> Option<Vec<u8>> {
        match self.0.answer(&kind(name.into(), args.to_vec())) {
            Ok(value) => Some(value.to_php_string()),
            Err(_) => None,
        }
    }

    fn item(&self, args: &[Value]) -> Option<Vec<u8>> {
        let [comment, given, depth] = args else {
            return None;
        };
        let field = |name: &str| given.get_str(name).cloned().unwrap_or(Value::Null);
        let tag = if field("style").to_php_string() == b"div" {
            "div"
        } else {
            "li"
        };
        let parent = if field("has_children") == Value::Bool(true) {
            "parent"
        } else {
            ""
        };
        let (print, get): (Maker, Maker) = (ThemeCall::Print, ThemeCall::Get);
        let own = [comment.clone()];
        let mut out = format!("<{tag} id=\"comment-").into_bytes();
        out.extend(self.tag(print, "comment_ID", &[])?);
        out.extend(b"\" ");
        out.extend(self.tag(print, "comment_class", &[text(parent), comment.clone()])?);
        out.extend(b">\n");
        out.extend(self.tag(get, "get_avatar", &[comment.clone(), Value::Int(24)])?);
        out.extend(b"\n<b class=\"fn\">");
        out.extend(self.tag(print, "comment_author_link", &[])?);
        out.extend(b"</b>\n<a href=\"");
        let link = self.tag(get, "get_comment_link", &own)?;
        out.extend(self.tag(print, "esc_url", &[Value::String(link)])?);
        out.extend(b"\">");
        out.extend(self.tag(print, "comment_date", &[])?);
        out.push(b' ');
        out.extend(self.tag(print, "comment_time", &[text("H:i")])?);
        out.extend(b"</a>\n");
        let edit = [text("Edit"), text("<span class=\"edit\">"), text("</span>")];
        out.extend(self.tag(print, "edit_comment_link", &edit)?);
        out.push(b'\n');
        let date = [text("Y-m-d")];
        let time = [text("H:i")];
        let words = [
            self.tag(get, "get_comment_type", &[])?,
            self.tag(get, "get_comment_author", &[])?,
            self.tag(get, "get_comment_author_url", &[])?,
            self.tag(get, "get_comment_ID", &[])?,
            self.tag(get, "get_comment_date", &date)?,
            self.tag(get, "get_comment_time", &time)?,
            comment.get_str("comment_approved")?.to_php_string(),
            comment.get_str("user_id")?.to_php_string(),
        ];
        out.extend(words.join(&b' '));
        out.push(b'\n');
        out.extend(self.tag(get, "get_comment_text", &[])?);
        out.extend(b"\n<div class=\"text\">");
        out.extend(self.tag(print, "comment_text", &[])?);
        out.extend(b"</div>\n");
        let mut reply = given.as_array()?.to_vec();
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let max_depth = field("max_depth");
        for (name, value) in [
            ("add_below", text("comment")),
            ("depth", depth.clone()),
            ("max_depth", max_depth),
            ("before", text("<div class=\"reply\">")),
            ("after", text("</div>")),
        ] {
            match reply.iter_mut().find(|(known, _)| *known == key(name)) {
                Some(found) => found.1 = value,
                None => reply.push((key(name), value)),
            }
        }
        out.extend(self.tag(print, "comment_reply_link", &[Value::Array(reply)])?);
        out.push(b'\n');
        out.extend(json(depth, given));
        out.push(b'\n');
        Some(out)
    }

    fn end(&self, args: &[Value]) -> Option<Vec<u8>> {
        let [comment, given, depth] = args else {
            return None;
        };
        let tag = if given.get_str("style")?.to_php_string() == b"div" {
            "div"
        } else {
            "li"
        };
        let mut out = format!("</{tag}><!-- end ").into_bytes();
        out.extend(comment.get_str("comment_ID")?.to_php_string());
        out.extend(b" global ");
        out.extend(self.tag(ThemeCall::Get, "get_comment_ID", &[])?);
        out.extend(b" depth ");
        out.extend(depth.to_php_string());
        let children = given.get_str("has_children")? == &Value::Bool(true);
        out.extend(format!(" {children} -->\n").bytes());
        Some(out)
    }
}

/// `wp_json_encode( array( $depth, $args ) )` without the callbacks.
fn json(depth: &Value, args: &Value) -> Vec<u8> {
    let kept = args.as_array().unwrap_or_default().iter();
    let kept = kept.filter(|(key, _)| {
        !matches!(key, Key::String(name) if name == b"callback" || name == b"end-callback")
    });
    let both = vec![
        (Key::Int(0), depth.clone()),
        (Key::Int(1), Value::Array(kept.cloned().collect())),
    ];
    hyscribe_phpser::json_encode(&Value::Array(both)).unwrap()
}

impl hyscribe_model::hooks::Dispatch for CommentPort {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn theme_callback(&self, number: u32, hook: &str, args: &[Value]) -> Option<Value> {
        assert_eq!(hook, "wp_list_comments");
        let printed = match number {
            1 => self.item(args),
            2 => self.end(args),
            _ => None,
        };
        printed.map(Value::String)
    }
}

/// The callbacks of `reference/comment-callback/arguments.php`: callback 1
/// prints the links and the arguments it is given, callback 2 the end.
struct ArgumentPort(Arc<Theme>);

impl ArgumentPort {
    fn printed(&self, number: u32, args: &[Value]) -> Vec<u8> {
        let get = |name: &str, args: &[Value]| {
            let answer = self.0.answer(&ThemeCall::Get(name.into(), args.to_vec()));
            answer.unwrap().to_php_string()
        };
        let [comment, given, depth] = args else {
            panic!("{args:?}")
        };
        let id = get("get_comment_ID", &[]);
        if number == 2 {
            return [&b"</li>"[..], &id, b" ", &depth.to_php_string(), b"\n"].concat();
        }
        let link = |more: &[Value]| {
            get(
                "get_comment_link",
                &[std::slice::from_ref(comment), more].concat(),
            )
        };
        let own = comment.get_str("comment_ID").unwrap().clone();
        let links = [
            link(&[]),
            link(std::slice::from_ref(given)),
            get("get_comment_link", &[own, Value::Int(3)]),
            link(&[array(&[("per_page", Value::Int(4))])]),
            link(&[array(&[("cpage", Value::Int(7))])]),
        ];
        let links = links.join(&b' ');
        [
            &b"<li>"[..],
            &id,
            b"\n",
            &links,
            b"\n",
            &json(depth, given),
            b"\n",
        ]
        .concat()
    }
}

impl hyscribe_model::hooks::Dispatch for ArgumentPort {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn theme_callback(&self, number: u32, _: &str, args: &[Value]) -> Option<Value> {
        Some(Value::String(self.printed(number, args)))
    }
}

/// `wp_list_comments()` by its arguments prints and answers as PHP does
/// (`reference/comment-callback/golden.sh arguments`), and leaves the
/// comment page the links after it name.
#[tokio::test(flavor = "multi_thread")]
async fn comment_lists_follow_their_arguments_as_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = [
        include_str!("../../../../../reference/rest/users.sql"),
        include_str!("../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../reference/comment-callback/content.sql"),
        include_str!("../../../../../reference/comment-callback/arguments.sql"),
    ];
    let config = content_db(&content.join("\n")).await;
    let golden = include_str!("../../../tests/golden/comment-arguments.tsv");
    let lists = include_str!("../../../../../reference/comment-callback/arguments.list");
    let lists = lists.lines().filter(|line| !line.starts_with('#'));
    let lists: Vec<(String, Value)> = lists
        .map(|line| {
            let (name, args) = line.split_once('\t').unwrap();
            let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
            (name.to_string(), args)
        })
        .collect();
    let (mut failures, mut compared) = (Vec::new(), 0);
    for page in golden.strip_prefix("page\t").unwrap().split("\npage\t") {
        let mut lines = page.lines();
        let fields: Vec<&str> = lines.next().unwrap().split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let site = site_on(&config, fields[0]).await;
        let (request, viewer) = asked_page(&site, (fields[0], &path)).await;
        let lists = lists.clone();
        let got = tokio::task::spawn_blocking(move || {
            let theme = Arc::new(Theme::default());
            theme.classic();
            theme.view_as(viewer);
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            theme.answer(&ThemeCall::ThePost).unwrap();
            let port: Arc<dyn hyscribe_model::hooks::Dispatch> =
                Arc::new(ArgumentPort(theme.clone()));
            let mut got = Vec::new();
            hyscribe_model::hooks::scoped(&port, || {
                for (name, args) in lists {
                    let quiet = args.get_str("echo").is_some_and(Value::is_empty);
                    let mut take = |of: &str, call: ThemeCall| {
                        let value = match theme.answer(&call) {
                            Ok(Value::Null) => return,
                            Ok(value) => value.to_php_string(),
                            Err(refused) => refused.into_bytes(),
                        };
                        got.push((format!("{name}{of}"), value));
                    };
                    theme.answer(&print("comments_template", &[])).unwrap();
                    let list = || ("wp_list_comments".into(), vec![args.clone()]);
                    let (tag, given) = list();
                    take("", ThemeCall::Print(tag, given));
                    if quiet {
                        theme.answer(&print("comments_template", &[])).unwrap();
                        let (tag, given) = list();
                        take(":returned", ThemeCall::Get(tag, given));
                    }
                    let link = |name: &str| match theme.answer(&print(name, &[])) {
                        Ok(link) => link.to_php_string(),
                        Err(refused) => refused.into_bytes(),
                    };
                    let (older, newer) =
                        (link("previous_comments_link"), link("next_comments_link"));
                    got.push((format!("{name}:links"), [older, newer].join(&b' ')));
                }
            });
            assert!(theme.end(Ok(Vec::new())).is_ok());
            got
        });
        let mut got = got.await.unwrap().into_iter();
        for line in lines {
            let (name, php) = line
                .strip_prefix("tag\t")
                .unwrap()
                .split_once('\t')
                .unwrap();
            let (ours_name, ours) = got.next().unwrap();
            assert_eq!(name, ours_name, "{}", fields[0]);
            // hs-admin prints its screens' addresses without `.php`.
            let ours = String::from_utf8(ours).unwrap();
            let ours = ours.replace("/hs-admin/comment?", "/wp-admin/comment.php?");
            let hash = format!("sha256:{}", crate::admin::tests::sha256(&ours));
            let hex: String = ours.bytes().map(|b| format!("{b:02x}")).collect();
            compared += 1;
            if php != if ours.len() > 64 { &hash } else { &hex } {
                failures.push(format!("{} {path} {name}: {ours}", fields[0]));
            }
        }
        assert_eq!(got.next(), None);
    }
    let shown: Vec<&str> = failures.iter().take(5).map(String::as_str).collect();
    assert!(
        shown.is_empty(),
        "{} differ\n{}",
        failures.len(),
        shown.join("\n")
    );
    assert_eq!(
        compared,
        golden.lines().filter(|l| l.starts_with("tag\t")).count()
    );
}

/// The request of `path` on a site of `options`, with the cookies and the
/// user they name.
async fn asked_page(
    site: &Arc<Site>,
    (options, path): (&str, &str),
) -> (Request, Option<Arc<crate::viewer::Viewer>>) {
    let (mut request, ..) = page_of(site, path).await.unwrap();
    let options = hyscribe_phpser::parse_str(options.as_bytes());
    let named = |name: &str| options.get_str(name).map(Value::to_php_string);
    if let Some(cookie) = named("_cookie") {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("cookie", cookie.try_into().unwrap());
        request.commenter = crate::comment_post::commenter(site, &headers);
    }
    let viewer = match named("_login") {
        Some(role) => {
            let user = user_of(&String::from_utf8(role).unwrap());
            Some(crate::viewer::of_user(site, user).await.unwrap())
        }
        None => None,
    };
    (request, viewer)
}

/// `wp_list_comments()` with a theme's callback and end-callback prints as
/// PHP prints it, over nested replies to the depth the thread nests to and
/// past it, a pingback, a held comment of the visitor's own, in `div`, `ol`
/// and `ul` lists, flat, reversed and in pages, and with none.
#[tokio::test(flavor = "multi_thread")]
async fn comment_callbacks_print_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = [
        include_str!("../../../../../reference/rest/users.sql"),
        include_str!("../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../reference/comment-callback/content.sql"),
    ]
    .join("\n");
    let config = content_db(&content).await;
    let setup = hello_setup();
    let mut lines = CALLBACK_GOLDEN.lines().peekable();
    let (mut failures, mut cases) = (Vec::new(), 0);
    while let Some(line) = lines.next() {
        let fields: Vec<&str> = line.strip_prefix("page\t").unwrap().split('\t').collect();
        let mut expected = Vec::new();
        while let Some(tag) = lines.peek().and_then(|l| l.strip_prefix("tag\t")) {
            let (name, value) = tag.split_once('\t').unwrap();
            lines.next();
            expected.push((name.to_string(), hyscribe_testkit::unhex(value)));
        }
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        let site = site_on(&config, fields[0]).await;
        let (request, viewer) = asked_page(&site, (fields[0], &path)).await;
        let calls = setup.calls.clone();
        let got = tokio::task::spawn_blocking(move || {
            let theme = Arc::new(Theme::default());
            theme.classic();
            theme.view_as(viewer);
            for call in &calls {
                theme.answer(call).unwrap();
            }
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            let port: Arc<dyn hyscribe_model::hooks::Dispatch> =
                Arc::new(CommentPort(theme.clone()));
            let lists = || {
                let mut got = Vec::new();
                while theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
                    theme.answer(&ThemeCall::ThePost).unwrap();
                    theme.answer(&print("comments_template", &[])).unwrap();
                    for (name, args) in callback_cases() {
                        let list = ThemeCall::Print("wp_list_comments".into(), vec![args]);
                        got.push((name, told(&theme, list)));
                    }
                }
                got
            };
            let got = hyscribe_model::hooks::scoped(&port, lists);
            assert!(theme.end(Ok(Vec::new())).is_ok());
            got
        })
        .await
        .unwrap();
        assert_eq!(expected.len(), got.len(), "{path}");
        // Only a user who may edit comments is shown their edit links.
        let edits = |value: &[u8]| String::from_utf8_lossy(value).contains("comment-edit-link");
        let may_edit = fields[0].contains("_login=editor");
        let shown = expected.iter().any(|(_, php)| edits(php));
        assert_eq!(
            shown,
            may_edit && !fields[0].contains("subscriber"),
            "{}",
            fields[0]
        );
        for ((name, php), (_, ours)) in expected.iter().zip(&got) {
            // hs-admin prints its screens' addresses without `.php`.
            let php = &String::from_utf8_lossy(php)
                .replace("/wp-admin/comment.php?", "/hs-admin/comment?")
                .into_bytes();
            if php != ours {
                failures.push(format!(
                    "{} {path} {name}:\n{}",
                    fields[0],
                    crate::tests::first_difference(
                        &String::from_utf8_lossy(php),
                        &String::from_utf8_lossy(ours)
                    )
                ));
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 60);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A theme whose callbacks `script` answers, by number and arguments.
struct Scripted<F>(F);

impl<F: Fn(u32, &[Value]) -> Option<Value> + Send + Sync> hyscribe_model::hooks::Dispatch
    for Scripted<F>
{
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn theme_callback(&self, number: u32, _: &str, args: &[Value]) -> Option<Value> {
        (self.0)(number, args)
    }
}

/// The scratch database with the comments of `reference/comment-callback`.
async fn callback_content() -> Database {
    let content = [
        include_str!("../../../../../reference/theme-tags/content.sql"),
        include_str!("../../../../../reference/comment-callback/content.sql"),
    ];
    content_db(&content.join("\n")).await
}

/// `run` over the first post of the page `path`, its comments set up as
/// Hello's template does, with HTML5 comment lists supported or not.
async fn in_comments<R: Send + 'static>(
    config: &Database,
    (path, html5): (&str, bool),
    run: impl FnOnce(&Arc<Theme>) -> R + Send + 'static,
) -> R {
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    let site = site_on(config, options).await;
    let (request, ..) = page_of(&site, path).await.unwrap();
    let calls = hello_setup().calls;
    tokio::task::spawn_blocking(move || {
        let theme = Arc::new(Theme::default());
        theme.classic();
        let kept = calls.iter().filter(|call| {
            html5 || !matches!(call, ThemeCall::AddSupport(name, _) if name == "html5")
        });
        for call in kept {
            theme.answer(call).unwrap();
        }
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        if theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true)) {
            theme.answer(&ThemeCall::ThePost).unwrap();
            theme.answer(&print("comments_template", &[])).unwrap();
        }
        let out = run(&theme);
        assert!(theme.end(Ok(Vec::new())).is_ok());
        out
    })
    .await
    .unwrap()
}

fn list_call(args: Value) -> ThemeCall {
    ThemeCall::Print("wp_list_comments".into(), vec![args])
}

fn scripted<F: Fn(u32, &[Value]) -> Option<Value> + Send + Sync + 'static>(
    script: F,
) -> Arc<dyn hyscribe_model::hooks::Dispatch> {
    Arc::new(Scripted(script))
}

/// A callback that does not run, or answers what is no text, or faults
/// part way, leaves core's markup for the rest of the list, as the list
/// would print without callbacks; the arguments tell the format.
#[tokio::test(flavor = "multi_thread")]
async fn a_comment_callback_that_fails_leaves_core_s_markup() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = callback_content().await;
    let both = || {
        array(&[
            ("style", text("ol")),
            ("callback", Value::Int(1)),
            ("end-callback", Value::Int(2)),
        ])
    };
    let seen = in_comments(&config, ("/?p=1", true), move |theme| {
        let plain = array(&[("style", text("ol"))]);
        let core = told(theme, list_call(plain));
        assert!(core.starts_with(b"\t\t<li id=\"comment-1\""));
        // No dispatcher, one that does not know the call, one whose
        // callback fails or answers no text.
        // The avatars lazy-load once the images before them are counted.
        let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(" loading='lazy'", "");
        let same = |answer: Vec<u8>| assert_eq!(shown(&answer), shown(&core));
        same(told(theme, list_call(both())));
        let ignorant = Arc::new(NoCallbacks);
        let ignorant: Arc<dyn hyscribe_model::hooks::Dispatch> = ignorant;
        let answer = hyscribe_model::hooks::scoped(&ignorant, || told(theme, list_call(both())));
        same(answer);
        for number in [None, Some(Value::Int(7))] {
            let port = scripted(move |_, _| number.clone());
            let answer = hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both())));
            same(answer);
        }
        // The first comment's item printed, the rest core's.
        let first = AtomicUsize::new(0);
        let port = scripted(move |number, _| {
            let count = first.fetch_add(1, Ordering::Relaxed);
            (number == 1 && count == 0).then(|| text("ITEM"))
        });
        let item = hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both())));
        let rest = "ITEM<ol class=\"children\">\n\t\t<li id=\"comment-961\"";
        assert!(String::from_utf8_lossy(&item).starts_with(rest));
        assert!(item.ends_with(b"</li><!-- #comment-## -->\n"));
        // An end callback that fails leaves the closes and the rest core's.
        let ends = Arc::new(AtomicUsize::new(0));
        let counted = ends.clone();
        let port = scripted(move |number, _| {
            if number == 2 {
                counted.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            Some(text("<i>"))
        });
        let item = hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both())));
        assert_eq!(ends.load(Ordering::Relaxed), 1);
        assert!(String::from_utf8_lossy(&item).contains("<article id=\"div-comment-962\""));
        assert!(item.starts_with(b"<i><ol class=\"children\">\n<i>"));
        // The arguments a callback gets, for a theme with no HTML5 lists.
        let args = Arc::new(Mutex::new(Vec::new()));
        let kept = args.clone();
        let port = scripted(move |_, given| {
            kept.lock().unwrap().push(given.to_vec());
            Some(text(""))
        });
        hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both())));
        args.lock().unwrap().clone()
    })
    .await;
    // The comment, the arguments and the depth, a comment's replies counted.
    let first = &seen[0];
    assert_eq!(first[0].get_str("comment_ID"), Some(&Value::Int(1)));
    assert_eq!(first[0].get_str("comment_approved"), Some(&text("1")));
    assert_eq!(
        first[0].get_str("comment_author_url"),
        Some(&text("https://wordpress.org/"))
    );
    assert_eq!(first[0].get_str("comment_type"), Some(&text("comment")));
    assert_eq!(first[1].get_str("format"), Some(&text("html5")));
    assert_eq!(first[1].get_str("has_children"), Some(&Value::Bool(true)));
    assert_eq!(first[2], Value::Int(1));
    // Neither the address, the IP nor the agent crosses.
    let fields = first[0].as_array().unwrap();
    assert_eq!(fields.len(), 11);
    for private in ["comment_author_email", "comment_author_IP", "comment_agent"] {
        assert_eq!(first[0].get_str(private), None);
    }
    let plain = in_comments(&config, ("/?p=1", false), move |theme| {
        let args = std::sync::Arc::new(Mutex::new(None));
        let kept = args.clone();
        let port = scripted(move |_, given| {
            kept.lock().unwrap().get_or_insert(given[1].clone());
            None
        });
        hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both())));
        args.lock().unwrap().clone()
    })
    .await;
    assert_eq!(plain.unwrap().get_str("format"), Some(&text("xhtml")));
}

/// The comment tags serve the comment a list's callback is printing, and
/// nothing outside a list, with another comment or with arguments they do
/// not port; the comment before is the global again after a list inside a
/// callback; a list's own arguments are refused where they are not ported.
#[tokio::test(flavor = "multi_thread")]
async fn the_comment_tags_serve_the_comment_being_listed() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = callback_content().await;
    let answers = in_comments(&config, ("/?p=1", true), |theme| {
        let one = || array(&[("comment_ID", Value::Int(1))]);
        let reply = |pairs: &[(&str, Value)]| array(pairs);
        let comment = Value::Int(1);
        let (null, no) = (Value::Null, Value::Bool(false));
        let who = || vec![comment.clone()];
        let probes: Vec<(&str, ThemeCall)> = vec![
            ("id", print("comment_ID", &[])),
            ("id-given", ThemeCall::Print("comment_ID".into(), who())),
            (
                "id-get-given",
                ThemeCall::Get("get_comment_ID".into(), who()),
            ),
            (
                "author-other",
                ThemeCall::Print("comment_author".into(), vec![Value::Int(999)]),
            ),
            (
                "author-text",
                ThemeCall::Print("comment_author".into(), vec![text("x")]),
            ),
            (
                "author-id",
                ThemeCall::Print("comment_author".into(), who()),
            ),
            (
                "author-array",
                ThemeCall::Print("comment_author".into(), vec![one()]),
            ),
            (
                "author-unnamed",
                ThemeCall::Print("comment_author".into(), vec![reply(&[])]),
            ),
            (
                "author-link-other",
                ThemeCall::Print("comment_author_link".into(), vec![Value::Int(5)]),
            ),
            ("author-url", print("comment_author_url", &[])),
            (
                "author-url-get-other",
                ThemeCall::Get("get_comment_author_url".into(), vec![Value::Int(999)]),
            ),
            ("time", print("comment_time", &[])),
            ("time-two", print("comment_time", &["H", "i"])),
            (
                "date-other",
                ThemeCall::Print("comment_date".into(), vec![text(""), Value::Int(999)]),
            ),
            ("date-get", get("get_comment_date", &[])),
            (
                "time-gmt",
                ThemeCall::Get(
                    "get_comment_time".into(),
                    vec![text("H:i"), Value::Bool(true)],
                ),
            ),
            (
                "class-hidden",
                ThemeCall::Print(
                    "comment_class".into(),
                    vec![text(""), comment.clone(), null.clone(), no.clone()],
                ),
            ),
            (
                "class-list",
                ThemeCall::Print(
                    "comment_class".into(),
                    vec![array(&[("0", text("a")), ("1", text("b c"))])],
                ),
            ),
            (
                "class-post",
                ThemeCall::Print(
                    "comment_class".into(),
                    vec![text("x"), null.clone(), text("post")],
                ),
            ),
            (
                "class-many",
                ThemeCall::Print("comment_class".into(), vec![null.clone(); 5]),
            ),
            ("edit", print("edit_comment_link", &[])),
            (
                "edit-many",
                ThemeCall::Print("edit_comment_link".into(), vec![null.clone(); 4]),
            ),
            ("reply-none", print("comment_reply_link", &[])),
            ("reply-get-none", get("get_comment_reply_link", &[])),
            (
                "reply-text",
                ThemeCall::Get(
                    "get_comment_reply_link".into(),
                    vec![reply(&[
                        ("depth", Value::Int(1)),
                        ("max_depth", Value::Int(5)),
                        ("reply_text", text("Answer")),
                    ])],
                ),
            ),
            (
                "reply-deepest",
                ThemeCall::Get(
                    "get_comment_reply_link".into(),
                    vec![reply(&[
                        ("depth", Value::Int(5)),
                        ("max_depth", Value::Int(5)),
                    ])],
                ),
            ),
            (
                "reply-wrapped",
                ThemeCall::Get(
                    "get_comment_reply_link".into(),
                    vec![
                        reply(&[
                            ("depth", Value::Int(1)),
                            ("max_depth", Value::Int(5)),
                            ("reply_text", text("Reply")),
                            ("respond_id", text("respond")),
                            ("before", text("<p>")),
                            ("after", text("</p>")),
                            ("unknown", text("ignored")),
                        ]),
                        comment.clone(),
                    ],
                ),
            ),
            (
                "reply-post",
                ThemeCall::Get(
                    "get_comment_reply_link".into(),
                    vec![reply(&[]), null.clone(), Value::Int(5)],
                ),
            ),
            (
                "reply-other",
                ThemeCall::Get(
                    "get_comment_reply_link".into(),
                    vec![reply(&[]), Value::Int(999)],
                ),
            ),
            (
                "reply-print-other",
                ThemeCall::Print(
                    "comment_reply_link".into(),
                    vec![reply(&[]), Value::Int(999)],
                ),
            ),
            (
                "avatar-other",
                ThemeCall::Get(
                    "get_avatar".into(),
                    vec![array(&[("comment_ID", Value::Int(999))])],
                ),
            ),
            (
                "avatar-user",
                ThemeCall::Get("get_avatar".into(), vec![Value::Int(1)]),
            ),
            ("avatar", ThemeCall::Get("get_avatar".into(), vec![one()])),
            (
                "avatar-many",
                ThemeCall::Get("get_avatar".into(), vec![one(), Value::Int(24), text("x")]),
            ),
            (
                "text-other",
                ThemeCall::Print("comment_text".into(), vec![Value::Int(2)]),
            ),
            ("raw-text", get("get_comment_text", &[])),
            ("type", get("get_comment_type", &[])),
            ("link", get("get_comment_link", &[])),
            ("author-get", get("get_comment_author", &[])),
            ("other-print", print("get_bloginfo", &["name"])),
            ("other-get", get("get_bloginfo", &["name"])),
            ("author-link-get", get("get_comment_author_link", &[])),
        ];
        let answers = Arc::new(Mutex::new(Vec::new()));
        let nested = Arc::new(AtomicUsize::new(0));
        let (kept, depth) = (answers.clone(), nested.clone());
        let inside = theme.clone();
        let port = scripted(move |number, _| {
            if number != 1 || depth.fetch_add(1, Ordering::Relaxed) > 0 {
                return Some(text("nested"));
            }
            let mut results = Vec::new();
            for (name, call) in &probes {
                results.push(((*name).to_string(), inside.answer(call)));
            }
            // A list inside a callback leaves the comment as it was.
            let before = told(&inside, print("comment_ID", &[]));
            let inner = array(&[("callback", Value::Int(1)), ("style", text("ul"))]);
            results.push(("inner".into(), inside.answer(&list_call(inner))));
            let after = told(&inside, print("comment_ID", &[]));
            results.push(("restored".into(), Ok(Value::Bool(before == after))));
            *kept.lock().unwrap() = results;
            Some(text(""))
        });
        // Outside a list there is no comment.
        let outside = theme.answer(&print("comment_ID", &[]));
        let both = array(&[("callback", Value::Int(1)), ("end-callback", Value::Int(2))]);
        hyscribe_model::hooks::scoped(&port, || told(theme, list_call(both)));
        let after = theme.answer(&print("comment_ID", &[]));
        let results = answers.lock().unwrap().clone();
        (outside, after, results)
    })
    .await;
    let (outside, after, results) = answers;
    let unserved: Result<Value, String> = Err(UNSERVED.into());
    assert_eq!(outside, unserved);
    assert_eq!(after, unserved);
    let by = |name: &str| results.iter().find(|(n, _)| n == name).unwrap().1.clone();
    let printed = |name: &str| match by(name) {
        Ok(Value::String(text)) => String::from_utf8(text).unwrap(),
        other => format!("{other:?}"),
    };
    for refused in [
        "id-given",
        "id-get-given",
        "author-other",
        "author-text",
        "author-unnamed",
        "author-link-other",
        "author-url-get-other",
        "time-two",
        "date-other",
        "time-gmt",
        "class-post",
        "class-many",
        "edit-many",
        "reply-text",
        "reply-post",
        "reply-other",
        "reply-print-other",
        "avatar-other",
        "avatar-many",
        "text-other",
    ] {
        assert_eq!(by(refused), unserved, "{refused}");
    }
    // The tags of the page are served in a callback as they are outside.
    assert!(by("other-print").is_ok() && by("other-get").is_ok());
    // An avatar of a user is the page's own tag's.
    assert!(by("avatar-user").is_ok());
    assert_eq!(printed("id"), "1");
    assert_eq!(printed("author-id"), "A WordPress Commenter");
    assert_eq!(printed("author-array"), "A WordPress Commenter");
    assert_eq!(printed("author-get"), "A WordPress Commenter");
    assert_eq!(printed("author-url"), "https://wordpress.org/");
    assert!(printed("author-link-get").starts_with("<a href=\"https://wordpress.org/\""));
    assert_eq!(printed("time"), "8:08 am");
    assert_eq!(printed("date-get"), "October 27, 2026");
    assert_eq!(printed("class-hidden"), "");
    assert_eq!(
        printed("class-list"),
        "class=\"comment odd alt thread-odd thread-alt depth-1 a b c\""
    );
    assert_eq!(printed("edit"), "");
    assert_eq!(printed("reply-none"), "");
    assert_eq!(by("reply-get-none"), Ok(Value::Null));
    assert_eq!(by("reply-deepest"), Ok(Value::Null));
    let wrapped = printed("reply-wrapped");
    assert!(
        wrapped.starts_with("<p><a rel=\"nofollow\" class=\"comment-reply-link\"")
            && wrapped.ends_with("</p>")
    );
    assert!(printed("avatar").contains("avatar-96"));
    assert_eq!(
        printed("raw-text").lines().next(),
        Some("Hi, this is a comment.")
    );
    assert_eq!(printed("type"), "comment");
    assert_eq!(printed("link"), "http://127.0.0.1:8081/?p=1#comment-1");
    let Ok(Value::String(inner)) = by("inner") else {
        panic!("no inner list");
    };
    assert!(inner.starts_with(b"nested<ul class=\"children\">\n"));
    assert_eq!(by("restored"), Ok(Value::Bool(true)));
}

/// A list's callbacks are numbers the theme gave, and what the list does not
/// port is not served, with callbacks or without.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_s_callbacks_are_numbers_and_its_other_arguments_are_checked() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = callback_content().await;
    in_comments(&config, ("/?p=1", true), |theme| {
        let unserved: Result<Value, String> = Err(UNSERVED.into());
        let refused = |pairs: &[(&str, Value)]| theme.answer(&list_call(array(pairs)));
        let item = ("callback", Value::Int(1));
        assert_eq!(refused(&[("callback", text("theme_callback"))]), unserved);
        assert_eq!(refused(&[("callback", Value::Int(-1))]), unserved);
        assert_eq!(
            refused(&[("callback", Value::Array(vec![(Key::Int(0), text("x"))]))]),
            unserved
        );
        for key in ["walker", "type", "style", "cpage"] {
            let with = [item.clone(), (key, Value::Int(1))];
            assert_eq!(refused(&with), unserved, "{key}");
        }
        assert_eq!(refused(&[("reply_text", text("Answer"))]), unserved);
        let numbered = Value::Array(vec![
            (Key::Int(0), Value::Int(1)),
            (Key::String(b"callback".to_vec()), Value::Int(1)),
        ]);
        assert_eq!(theme.answer(&list_call(numbered)), unserved);
        // Another style prints as a list, and the arguments of the theme's
        // own reach the callbacks, as do reply texts of its own.
        let port = scripted(|_, _| Some(text("<b></b>")));
        let own = [item, ("style", text("table")), ("reply_text", text("x"))];
        let shown = hyscribe_model::hooks::scoped(&port, || refused(&own));
        let Ok(Value::String(shown)) = shown else {
            panic!("not shown");
        };
        assert!(shown.starts_with(b"<b></b>"));
        assert!(refused(&[("own", text("x"))]).is_ok());
    })
    .await;
    // A page with no post has no comment to serve.
    let site = site_on(
        &config,
        "template=hello-elementor&stylesheet=hello-elementor",
    )
    .await;
    let (request, ..) = page_of(&site, "/?p=99999").await.unwrap();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.classic();
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        for call in [print("comment_ID", &[]), get("get_comment_type", &[])] {
            assert_eq!(theme.answer(&call), Err(UNSERVED.into()));
        }
        assert!(theme.end(Ok(Vec::new())).is_ok());
    })
    .await
    .unwrap();
}

/// An end callback is at the depth of its comment, 1 for a top-level one.
#[tokio::test(flavor = "multi_thread")]
async fn an_end_callback_is_at_the_depth_of_its_comment() {
    use std::sync::Mutex;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let config = callback_content().await;
    let depths = in_comments(&config, ("/?p=1", true), |theme| {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let inside = theme.clone();
        let port = scripted(move |number, _| {
            if number == 2 {
                let class = told(&inside, print("comment_class", &[]));
                kept.lock().unwrap().push(String::from_utf8(class).unwrap());
            }
            Some(text(""))
        });
        let ends = array(&[("end-callback", Value::Int(2))]);
        hyscribe_model::hooks::scoped(&port, || told(theme, list_call(ends)));
        seen.lock().unwrap().clone()
    })
    .await;
    let has = |depth: &str| depths.iter().any(|class| class.contains(depth));
    assert!(has("depth-1\"") || has("depth-1 "), "{depths:?}");
    assert!(has("depth-2 ") || has("depth-2\""), "{depths:?}");
    assert!(!has("depth-0"), "{depths:?}");
}

/// A dispatcher with no callbacks of any theme.
struct NoCallbacks;

impl hyscribe_model::hooks::Dispatch for NoCallbacks {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// The lists of `reference/comment-callback/cases.php`, whose callbacks
/// are the port's numbers.
fn callback_cases() -> Vec<(String, Value)> {
    let item = ("callback", Value::Int(1));
    let end = ("end-callback", Value::Int(2));
    let cases = [
        ("callback-ol", vec![("style", text("ol")), item.clone()]),
        (
            "callback-div-end",
            vec![("style", text("div")), item.clone(), end.clone()],
        ),
        (
            "callback-extra",
            vec![
                item,
                end.clone(),
                ("avatar_size", Value::Int(24)),
                ("short_ping", Value::Bool(true)),
                ("theme_own", text("x")),
            ],
        ),
        ("end-only", vec![("style", text("ul")), end]),
        ("div-core", vec![("style", text("div"))]),
        (
            "div-short-ping",
            vec![("style", text("div")), ("short_ping", Value::Bool(true))],
        ),
    ];
    cases
        .into_iter()
        .map(|(name, args)| (format!("1:{name}"), array(&args)))
        .collect()
}

/// The tag `name` that `golden` recorded on the page of `options` and `path`.
fn golden_tag(golden: &str, (options, path): (&str, &str), name: &str) -> String {
    let hex: String = path.bytes().map(|b| format!("{b:02x}")).collect();
    let page = format!("page\t{options}\t{hex}\t");
    let mut lines = golden.lines().skip_while(|line| !line.starts_with(&page));
    let tag = format!("tag\t{name}\t");
    let value = lines.find_map(|line| line.strip_prefix(&tag)).unwrap();
    String::from_utf8(hyscribe_testkit::unhex(value)).unwrap()
}

/// The page `path` of the default install with Hello active.
async fn hello_page(path: &str) -> (Arc<Site>, Request) {
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    let site = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let (request, _, _) = page_of(&site, path).await.unwrap();
    (site, request)
}

/// Inside a write that changed the options the theme's mods are the write's,
/// and none of them is left once it is undone.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_s_mods_are_read_inside_it_and_not_kept() {
    let _turn = crate::admin::saves::tests::turn().await;
    let db = hyscribe_testkit::fixture_database();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let theme = Theme::default();
    let site = site_on(&db, "").await;
    theme.read_from(&site);
    let mods = || serialized_answer(&theme, get("get_theme_mods", &[]));
    let before = mods();
    let mut write = writer.begin().await.unwrap();
    let own = [(Key::String(b"oracle_color".to_vec()), text("red"))];
    let named = ("twentytwentyfive", "Twenty Twenty-Five");
    write_theme_mods(&mut write, named, &own).await.unwrap();
    let wrote = write.wrote();
    let (jobs, mut asked) = tokio::sync::mpsc::channel::<hyscribe_db::Job>(1);
    let handle = Handle::current();
    let inside = std::thread::scope(|threads| {
        let reader = threads.spawn(|| {
            let _runtime = handle.enter();
            let _within = hyscribe_db::Within::action(jobs, wrote);
            mods()
        });
        tokio::task::block_in_place(|| {
            handle.block_on(async {
                while let Some(job) = asked.recv().await {
                    job(&mut write).await;
                }
            });
        });
        reader.join().unwrap()
    });
    drop(write);
    assert_eq!(inside, hyscribe_phpser::encode(&Value::Array(own.to_vec())));
    assert_eq!(mods(), before);
    assert_ne!(inside, before);
}

/// `set_theme_mod()` and `remove_theme_mod()` write PHP's rows (the
/// `theme-mods-*` actions of `reference/writes/actions-sdk.php`), each
/// answering as the SDK says, and a removal of the last mod deletes the
/// mods kept under the theme's name too.
#[tokio::test(flavor = "multi_thread")]
async fn theme_mods_write_php_s_rows() {
    use hyscribe_write::options::{add_option, update_option};
    let _turn = crate::admin::saves::tests::turn().await;
    let db = hyscribe_testkit::fixture_database();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let writer = writer.unwrap().unwrap();
    let site = site_on(&db, "current_theme=Twenty%20Twenty-Five").await;
    let set = |name: &str, value: Value| (ThemeCall::SetMod(name.into(), value), true);
    let remove = |name: &str, removed| (ThemeCall::RemoveMod(name.into()), removed);
    let css = set("custom_css_post_id", Value::Int(-1));
    let list = array(&[("a", Value::Int(1))]);
    let cases = [
        (
            "theme-mods-set",
            Vec::new(),
            vec![
                set("oracle_color", text("red")),
                set("oracle_list", list.clone()),
                set("oracle_color", text("blue")),
                set("7", text("seven")),
                (ThemeCall::SetMod("oracle_list".into(), list), false),
            ],
        ),
        (
            "theme-mods-remove",
            vec![
                set("oracle_a", text("a")),
                set("oracle_b", text("b")),
                set("oracle_null", Value::Null),
            ],
            vec![
                remove("oracle_a", true),
                remove("oracle_none", false),
                remove("oracle_null", false),
            ],
        ),
        (
            "theme-mods-remove-last",
            vec![css, set("oracle_a", text("a"))],
            vec![remove("oracle_a", true), remove("custom_css_post_id", true)],
        ),
    ];
    for (golden, setup, action) in cases {
        let theme = Theme::default();
        theme.read_from(&site);
        let calls = |write: &std::sync::Mutex<hyscribe_db::Write<'_>>,
                     calls: &[(ThemeCall, bool)]| {
            tokio::task::block_in_place(|| {
                for (call, answer) in calls {
                    let written = theme.write_mod(call, &|stylesheet, name, mods| {
                        let mut write = lock(write);
                        let wrote = write_theme_mods(&mut write, (stylesheet, name), mods);
                        Handle::current()
                            .block_on(wrote)
                            .map_err(|e| format!("{e:?}"))
                    });
                    assert_eq!(written, Ok(Value::Bool(*answer)), "{call:?}");
                }
            });
        };
        let last = golden.ends_with("last");
        let setup = async |conn: &mut hyscribe_db::Connection| {
            let mut write = writer.begin_on(conn).await.unwrap();
            if last {
                let name = text("Twenty Twenty-Five");
                update_option(&mut write, "current_theme", &name, None)
                    .await
                    .unwrap();
                let old = text("old");
                add_option(&mut write, "mods_Twenty Twenty-Five", &old, None)
                    .await
                    .unwrap();
            }
            let write = std::sync::Mutex::new(write);
            calls(&write, &setup);
            write.into_inner().unwrap().commit().await.unwrap();
            Ok::<_, String>(())
        };
        let action = async |conn: &mut hyscribe_db::Connection, ()| {
            let write = std::sync::Mutex::new(writer.begin_on(conn).await.unwrap());
            calls(&write, &action);
            write.into_inner().unwrap().commit().await.unwrap();
            Ok(())
        };
        let checked = hyscribe_testkit::writes::check_writes(&db, golden, setup, action).await;
        checked.unwrap();
    }
}

/// The mods a request has read are read again once an action has written
/// them, as the Menus screen's saves write the menus' locations.
#[tokio::test(flavor = "multi_thread")]
async fn mods_are_read_again_after_they_were_forgotten() {
    let kept = |value: i64| {
        let list = format!("a%3A1%3A%7Bs%3A1%3A%22a%22%3Bi%3A{value}%3B%7D");
        format!("current_theme=Hello&theme_mods_t={list}&stylesheet=t")
    };
    let before = site_on(&hyscribe_testkit::fixture_database(), &kept(1)).await;
    let after = site_on(&hyscribe_testkit::fixture_database(), &kept(2)).await;
    let theme = Theme::default();
    let mods = ThemeCall::Get("get_theme_mods".into(), Vec::new());
    tokio::task::block_in_place(|| {
        theme.read_from(&before);
        assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(1))])));
        theme.read_from(&after);
        assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(1))])));
        theme.forget_mods();
        assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(2))])));
    });
}

/// On an admin screen `get_theme_mods()` answers the mods kept under the
/// theme's name before 3.4, as it does on the front end; a site with no
/// writer leaves them where they are.
#[tokio::test(flavor = "multi_thread")]
async fn an_admin_screen_reads_the_mods_kept_under_the_theme_s_name() {
    let legacy = "current_theme=Hello&mods_Hello=a%3A1%3A%7Bs%3A1%3A%22a%22%3Bi%3A1%3B%7D&template=t&stylesheet=t";
    let site = site_on(&hyscribe_testkit::fixture_database(), legacy).await;
    assert!(site.writer.is_none());
    let mods = ThemeCall::Get("get_theme_mods".into(), Vec::new());
    tokio::task::block_in_place(|| {
        for path in ["/hs-admin/themes", "/"] {
            let theme = Theme::at(path);
            assert_eq!(theme.admin(), path != "/");
            theme.read_from(&site);
            let answer = theme.answer(&mods);
            assert_eq!(answer, Ok(array(&[("a", Value::Int(1))])), "{path}");
        }
    });
}

/// The mods are refused outside a request's site, where they cannot be
/// read and where a write has no row to make; a read's database error is
/// the call's, and what is written is what the request reads after.
#[tokio::test(flavor = "multi_thread")]
async fn mods_are_refused_where_they_cannot_be_read() {
    let (site, _) = hello_page("/").await;
    let mut broken = Arc::try_unwrap(site).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let legacy = "current_theme=Hello&mods_Hello=x&template=t&stylesheet=t";
    let legacy = site_on(&hyscribe_testkit::fixture_database(), legacy).await;
    let named =
        "current_theme=Hello&theme_mods_t=a%3A1%3A%7Bs%3A1%3A%22a%22%3Bi%3A1%3B%7D&stylesheet=t";
    let named = site_on(&hyscribe_testkit::fixture_database(), named).await;
    let nameless = "theme_mods_t=a%3A1%3A%7Bs%3A1%3A%22a%22%3Bi%3A1%3B%7D&stylesheet=t";
    let nameless = site_on(&hyscribe_testkit::fixture_database(), nameless).await;
    tokio::task::block_in_place(|| {
        let get = ThemeCall::GetMod("a".into(), None);
        assert_eq!(Theme::default().answer(&get), Err(NO_SITE.into()));
        let theme = Theme::default();
        theme.read_from(&broken);
        let failed = theme.answer(&get).unwrap_err();
        assert!(failed.contains("missing_"), "{failed}");
        // What that read answered is not kept: the mods are read again, and
        // a write builds on them.
        theme.read_from(&named);
        let mods = ThemeCall::Get("get_theme_mods".into(), Vec::new());
        assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(1))])));
        let theme = Theme::default();
        theme.read_from(&broken);
        let set = ThemeCall::SetMod("b".into(), Value::Int(2));
        let unwritten: ModsWriter<'_> = &|_, _, _| panic!("nothing is written");
        let failed = theme.write_mod(&set, unwritten).unwrap_err();
        assert!(failed.contains("missing_"), "{failed}");
        theme.read_from(&named);
        let written = std::sync::Mutex::new(Vec::new());
        let both: ModsWriter<'_> = &|_, _, mods| {
            lock(&written).extend(mods.to_vec());
            Ok(true)
        };
        assert_eq!(theme.write_mod(&set, both), Ok(Value::Bool(true)));
        let kept = array(&[("a", Value::Int(1)), ("b", Value::Int(2))]);
        assert_eq!(Value::Array(lock(&written).clone()), kept);
        let theme = Theme::default();
        theme.read_from(&legacy);
        assert_eq!(theme.answer(&get), Ok(Value::Bool(false)));
        let mods = ThemeCall::Get("get_theme_mods".into(), Vec::new());
        assert_eq!(theme.answer(&mods), Ok(Value::Array(Vec::new())));
        let unwritten: ModsWriter<'_> = &|_, _, _| panic!("nothing is written");
        let last = ThemeCall::RemoveMod("a".into());
        for site in [&named, &nameless] {
            let theme = Theme::default();
            theme.read_from(site);
            assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(1))])));
            let none = ThemeCall::RemoveMod("none".into());
            assert_eq!(theme.write_mod(&none, unwritten), Ok(Value::Bool(false)));
            let logo = ThemeCall::SetMod("custom_logo".into(), Value::Int(1));
            assert_eq!(theme.write_mod(&logo, unwritten), Err(UNSERVED.into()));
            assert_eq!(theme.write_mod(&get, unwritten), Err(UNSERVED.into()));
            let failing: ModsWriter<'_> = &|_, _, _| Err("read only".into());
            let set = ThemeCall::SetMod("b".into(), Value::Int(2));
            assert_eq!(theme.write_mod(&set, failing), Err("read only".into()));
            assert_eq!(theme.answer(&mods), Ok(array(&[("a", Value::Int(1))])));
        }
        // The last mod's removal deletes the mods under the theme's name,
        // which PHP names from its headers without `current_theme`.
        let theme = Theme::default();
        theme.read_from(&nameless);
        assert_eq!(theme.write_mod(&last, unwritten), Err(UNSERVED.into()));
        // A theme that supports a custom logo keeps its last mod.
        let theme = Theme::default();
        theme.read_from(&named);
        let logo = ThemeCall::AddSupport("custom-logo".into(), Vec::new());
        assert_eq!(theme.answer(&logo), Ok(Value::Null));
        assert_eq!(theme.write_mod(&last, unwritten), Err(UNSERVED.into()));
        let theme = Theme::default();
        theme.read_from(&named);
        let seen = std::sync::Mutex::new(Vec::new());
        let kept: ModsWriter<'_> = &|stylesheet, name, mods| {
            lock(&seen).push((stylesheet.to_string(), name.to_string(), mods.len()));
            Ok(true)
        };
        assert_eq!(theme.write_mod(&last, kept), Ok(Value::Bool(true)));
        assert_eq!(*lock(&seen), [("t".into(), "Hello".into(), 0)]);
        assert_eq!(theme.answer(&mods), Ok(Value::Array(Vec::new())));
    });
}

/// `body_class()` shows a custom background the theme changed: the first
/// default color it gave is the one compared. A scalar option gives no mods.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_background_is_a_body_class_of_the_page() {
    let fixture = hyscribe_testkit::fixture_database();
    let stored = "a%3A1%3A%7Bs%3A16%3A%22background_color%22%3Bs%3A6%3A%22d1e4dd%22%3B%7D";
    let tinted = format!("theme_mods_t={stored}&template=t&stylesheet=t");
    let tinted = site_on(&fixture, &tinted).await;
    let legacy = "current_theme=Hello&mods_Hello=x&template=t&stylesheet=t";
    let legacy = site_on(&fixture, legacy).await;
    let (request, _, _) = page_of(&tinted, "/").await.unwrap();
    let body = ThemeCall::Print("body_class".into(), Vec::new());
    let background = |color: &str| {
        let args = vec![array(&[("default-color", text(color))])];
        ThemeCall::AddSupport("custom-background".into(), args)
    };
    let classes = |site: &Arc<Site>, supports: &[&str]| {
        let theme = Theme::default();
        for color in supports {
            assert_eq!(theme.answer(&background(color)), Ok(Value::Null));
        }
        theme.begin((site, &request), &hello_files(), (&untitled(), None));
        theme.answer(&body)
    };
    tokio::task::block_in_place(|| {
        let has = |answer: Result<Value, String>| match answer {
            Ok(Value::String(classes)) => {
                String::from_utf8_lossy(&classes).contains("custom-background")
            }
            other => panic!("{other:?}"),
        };
        // The first color given is the default; a later one is ignored.
        assert!(!has(classes(&tinted, &["d1e4dd", "000000"])));
        assert!(has(classes(&tinted, &["000000", "d1e4dd"])));
        assert!(has(classes(&tinted, &[""])));
        let plain = Theme::default();
        plain.begin((&tinted, &request), &hello_files(), (&untitled(), None));
        assert!(!has(plain.answer(&body)));
        assert!(!has(classes(&legacy, &["d1e4dd"])));
        // Without arguments the default color is none.
        let bare = Theme::default();
        let support = ThemeCall::AddSupport("custom-background".into(), Vec::new());
        assert_eq!(bare.answer(&support), Ok(Value::Null));
        bare.begin((&tinted, &request), &hello_files(), (&untitled(), None));
        assert!(has(bare.answer(&body)));
    });
}

/// `is_tax()` of an extension's taxonomy answers for the taxonomy, and a term
/// named is false while the page names none.
#[tokio::test(flavor = "multi_thread")]
async fn is_tax_with_a_term_of_an_extension_s_taxonomy_is_refused() {
    let (site, mut request) = hello_page("/").await;
    request.archive = Some(hyscribe_render::site::Archive::Custom(
        "ext_cat".into(),
        b"Cat".to_vec(),
        None,
    ));
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        let is_tax =
            |args: Vec<Value>| theme.answer(&ThemeCall::Conditional("is_tax".into(), args));
        assert_eq!(is_tax(vec![text("ext_cat")]), Ok(Value::Bool(true)));
        assert_eq!(is_tax(vec![text("other")]), Ok(Value::Bool(false)));
        assert_eq!(
            is_tax(vec![text("ext_cat"), text("red")]),
            Ok(Value::Bool(false))
        );
        assert!(theme.end(Ok(Vec::new())).is_ok());
    })
    .await
    .unwrap();
}

/// A script module is registered once from the folder of the extension that
/// registered it (the first registration stays), enqueued once on a page and
/// never on a screen of the admin or with no page, and a classic script's
/// `module_dependencies` are kept as PHP sanitizes them.
#[tokio::test(flavor = "multi_thread")]
async fn script_modules_are_registered_and_enqueued_per_page() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let module = |id: &str, src: &str| hyscribe_ext::ScriptModule {
            id: id.into(),
            src: src.into(),
            deps: vec![("b".into(), true)],
            version: None,
            in_footer: false,
            fetchpriority: "auto".into(),
        };
        let theme = Theme::default();
        assert_eq!(theme.enqueue_module("a"), Err(NO_PAGE.into()));
        theme.register_module("x", &module("a", "js/a.js")).unwrap();
        theme
            .register_module("y", &module("a", "other.js"))
            .unwrap();
        theme.register_module("x", &module("none", "")).unwrap();
        let before = theme.modules();
        assert_eq!(before.registered.len(), 2);
        assert_eq!(before.registered[0].src, "/wp-content/plugins/x/js/a.js");
        assert_eq!(before.registered[0].version, Value::Bool(false));
        assert_eq!(
            before.registered[0].dependencies,
            [("b".to_string(), "dynamic".to_string())]
        );
        assert_eq!(before.registered[1].src, "");
        let kinds = [(None, Value::Bool(false)), (Some(""), Value::Null)];
        let text_version = (Some("2.0"), Value::String(b"2.0".to_vec()));
        for (at, (version, shown)) in kinds.into_iter().chain([text_version]).enumerate() {
            let id = format!("v{at}");
            let versioned = hyscribe_ext::ScriptModule {
                version: version.map(Into::into),
                ..module(&id, "v.js")
            };
            theme.register_module("x", &versioned).unwrap();
            let known = theme.modules().registered;
            assert_eq!(known.iter().find(|m| m.id == id).unwrap().version, shown);
        }
        theme.begin((&site, &request), &[], (&untitled(), None));
        theme.enqueue_module("a").unwrap();
        theme.enqueue_module("a").unwrap();
        theme.enqueue_module("unknown").unwrap();
        assert_eq!(theme.modules().queue, ["a", "unknown"]);
        // A script registered with `module_dependencies`, as an extension
        // sends them.
        let script = Asset {
            kind: AssetKind::Script,
            handle: "s".into(),
            src: "s.js".into(),
            deps: Vec::new(),
            version: None,
            placement: String::new(),
        };
        theme.register_asset("x", &script).unwrap();
        let data = |handle: &str, json: &str| {
            theme.add_data(AssetKind::Script, handle, ("module_dependencies", json))
        };
        assert_eq!(data("s", r#"["a",{"id":"b"},7]"#), Ok(true));
        assert_eq!(data("s", r#""a""#), Ok(false));
        assert_eq!(data("nobody", r#"["a"]"#), Ok(false));
        assert_eq!(
            data("s", "{"),
            Err("module_dependencies is a JSON list".into())
        );
        theme.enqueue(AssetKind::Script, "s").unwrap();
        assert_eq!(theme.modules().imports, ["a", "b"]);
        // The admin's screens take modules too, which they print in their
        // footer, and a script's `module_dependencies`, replayed on theirs.
        let admin = Theme::new(true);
        let versioned = hyscribe_ext::ScriptModule {
            version: Some(String::new()),
            fetchpriority: "high".into(),
            ..module("a", "js/a.js")
        };
        admin.register_module("x", &versioned).unwrap();
        admin
            .register_module("y", &module("a", "other.js"))
            .unwrap();
        admin.register_module("x", &module("none", "")).unwrap();
        admin.enqueue_module("a").unwrap();
        admin.enqueue_module("a").unwrap();
        let (own, queue) = admin.admin_modules();
        assert_eq!(queue, ["a"]);
        assert_eq!(own.len(), 2);
        let first = &own[0];
        assert_eq!(first.src, "/wp-content/plugins/x/js/a.js");
        assert_eq!(first.version.as_deref(), Some(""));
        assert_eq!(first.fetchpriority, "high");
        assert_eq!(
            first.dependencies,
            [("b".to_string(), "dynamic".to_string())]
        );
        assert!(own[1].src.is_empty());
        admin.register_asset("x", &script).unwrap();
        admin.enqueue(AssetKind::Script, "s").unwrap();
        let listed =
            |json: &str| admin.add_data(AssetKind::Script, "s", ("module_dependencies", json));
        assert_eq!(listed(r#"["a",{"id":"b"},7]"#), Ok(true));
        assert_eq!(listed("5"), Ok(false));
        assert_eq!(
            listed("{"),
            Err("module_dependencies is a JSON list".into())
        );
        let mut assets = Assets::new();
        admin.admin_assets(&mut assets, false);
        assert_eq!(assets.module_dependencies(), ["a", "b"]);
        // A page seeds no state or configuration where none renders, nor the
        // admin's screens.
        assert_eq!(admin.seed(Store::State, "x", None), Err(UNSERVED.into()));
        // A request registers and enqueues a bounded number.
        let many = Theme::default();
        for at in 0..MODULES {
            many.register_module("x", &module(&format!("m{at}"), ""))
                .unwrap();
        }
        assert!(many.register_module("x", &module("m", "")).is_err());
        many.register_module("x", &module("m0", "")).unwrap();
        many.begin((&site, &request), &[], (&untitled(), None));
        for at in 0..MODULES {
            many.enqueue_module(&format!("m{at}")).unwrap();
        }
        assert!(many.enqueue_module("m").is_err());
        many.enqueue_module("m0").unwrap();
    })
    .await
    .unwrap();
}

/// The Navigation Menu widget in a sidebar prints its menu, in a `nav`
/// named by its title where the theme supports `html5` for
/// `navigation-widgets` and in a plain list where it does not.
#[tokio::test(flavor = "multi_thread")]
async fn the_navigation_menu_widget_follows_the_theme_s_html5_support() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = include_str!("../../../../../reference/theme-tags/content.sql");
    let widgets = "a:1:{s:3:\"nav\";a:1:{i:0;s:10:\"nav_menu-2\";}}";
    let instance = "a:2:{i:2;a:2:{s:5:\"title\";s:4:\"Menu\";s:8:\"nav_menu\";i:961;}s:12:\"_multiwidget\";i:1;}";
    let db = content_db(&format!(
        "{content}
        UPDATE wp_options SET option_value = '{widgets}' WHERE option_name = 'sidebars_widgets';
        UPDATE wp_options SET option_value = '{instance}' WHERE option_name = 'widget_nav_menu';"
    ))
    .await;
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    let site = site_on(&db, options).await;
    let own = array(&[("id", text("nav")), ("name", text("Nav"))]);
    let shown = || {
        vec![
            ThemeCall::Sidebar(own.clone()),
            print("dynamic_sidebar", &["nav"]),
        ]
    };
    let plain = on_page(&site, "/?p=1", (true, true), shown()).await;
    let plain = String::from_utf8_lossy(&plain[1]).into_owned();
    assert!(
        plain.contains("<h2 class=\"widgettitle\">Menu</h2>"),
        "{plain}"
    );
    assert!(plain.contains("<div class=\"menu-"), "{plain}");
    assert!(!plain.contains("<nav "), "{plain}");
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let calls_shown = shown();
    let marked = tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.classic();
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        let mut calls = hello_setup().calls;
        calls.extend(calls_shown);
        let answers: Vec<Vec<u8>> = calls.into_iter().map(|call| told(&theme, call)).collect();
        assert!(theme.end(Ok(Vec::new())).is_ok());
        answers
    })
    .await
    .unwrap();
    let marked = String::from_utf8_lossy(marked.last().unwrap()).into_owned();
    assert!(marked.contains("aria-label=\"Menu\"><ul"), "{marked}");
    assert!(!marked.contains("<div class=\"menu-"), "{marked}");
}

/// `get_theme_support( $feature )` after `calls`, each the JSON arguments of
/// an `add_theme_support( $feature, ...$args )`, as JSON.
fn supported(feature: &str, calls: &[&str]) -> Option<String> {
    let theme = Theme::default();
    for call in calls {
        let args = hyscribe_phpser::json_decode(call.as_bytes()).unwrap();
        let args = args.as_array().unwrap().iter().map(|(_, arg)| arg.clone());
        let call = ThemeCall::AddSupport(feature.into(), args.collect());
        theme.answer(&call).unwrap();
    }
    let value = theme.feature(feature)?;
    let json = hyscribe_phpser::json_encode_unescaped(&value).unwrap();
    Some(String::from_utf8(json).unwrap())
}

/// Each feature's calls merged as `add_theme_support()` merges them.
#[test]
fn a_feature_s_calls_merge_as_core_merges_them() {
    let is = |feature, calls: &[&str], expected: &str| {
        let answer = supported(feature, calls);
        assert_eq!(answer.as_deref(), Some(expected), "{feature} {calls:?}");
    };
    // A header a theme does not support has no arguments to merge.
    assert_eq!(supported("custom-header", &[]), None);
    is("post-thumbnails", &["[]"], "true");
    is(
        "post-thumbnails",
        &[r#"[["post","page"]]"#, r#"[["page","own"]]"#],
        r#"[["post","page","own"]]"#,
    );
    is("post-thumbnails", &[r#"[["post"]]"#, "[]"], "true");
    is("post-thumbnails", &["[]", r#"[["post"]]"#], "true");
    is(
        "post-formats",
        &[r#"[["aside"]]"#, r#"[["standard","link","none"]]"#, "[]"],
        r#"[["link"]]"#,
    );
    assert_eq!(supported("post-formats", &["[]"]), None);
    is(
        "html5",
        &[r#"[["script"]]"#, r#"[["style"]]"#],
        r#"[["script","style"]]"#,
    );
    is(
        "html5",
        &["[]", r#"["script"]"#, r#"[["style"]]"#],
        r#"[["comment-list","comment-form","search-form","style"]]"#,
    );
    is(
        "html5",
        &["[[]]"],
        r#"[["comment-list","comment-form","search-form"]]"#,
    );
    assert_eq!(supported("html5", &[r#"["script"]"#]), None);
    let logo = |width: &str, height: &str, flex: [bool; 2], text: &str, unlink: bool| {
        format!(
            r#"[{{"width":{width},"height":{height},"flex-width":{},"flex-height":{},"header-text":{text},"unlink-homepage-logo":{unlink}}}]"#,
            flex[0], flex[1]
        )
    };
    is(
        "custom-logo",
        &["[]"],
        &logo("null", "null", [true; 2], r#""""#, false),
    );
    is(
        "custom-logo",
        &[
            r#"[{"width":9,"height":8}]"#,
            r#"[{"height":5,"flex-width":true,"header-text":["a"],"unlink-homepage-logo":true,"x":1}]"#,
        ],
        &logo("null", "5", [true, false], r#"["a"]"#, true),
    );
    is(
        "custom-logo",
        &[r#"[{"width":5}]"#],
        &logo("5", "null", [false; 2], r#""""#, false),
    );
    is("custom-spacing", &["[]"], "true");
    // The first value of a background's argument wins, in the defaults' place.
    let background = supported(
        "custom-background",
        &[
            r#"[{"default-color":"fff","own":1}]"#,
            r#"[{"default-color":"000","default-size":"cover"}]"#,
        ],
    );
    let expected = r#"[{"default-image":"","default-preset":"default","default-position-x":"left","default-position-y":"top","default-size":"cover","default-repeat":"repeat","default-attachment":"scroll","default-color":"fff","wp-head-callback":"_custom_background_cb","admin-head-callback":"","admin-preview-callback":"","own":1}]"#;
    assert_eq!(background.as_deref(), Some(expected));
    let header = supported("custom-header", &[r#"[{"height":3}]"#]).unwrap();
    assert!(
        header.starts_with(r#"[{"default-image":"","random-default":false,"width":0,"height":3,"#)
    );
}

/// `$_wp_theme_features`: core's own unless taken off, what the theme adds
/// once each, and `block-templates` for a `theme.json`.
#[test]
fn the_features_are_core_s_and_the_theme_s() {
    let names = |theme: &Theme, json: bool| -> Vec<String> {
        let features = theme.features(json).into_iter();
        features.map(|(name, _)| name).collect()
    };
    let theme = Theme::default();
    let core = names(&theme, false);
    assert_eq!(core, CORE_SUPPORTS);
    let calls = [
        ThemeCall::AddSupport("align-wide".into(), Vec::new()),
        html5(&["script"]),
        ThemeCall::AddSupport("post-formats".into(), Vec::new()),
        ThemeCall::RemoveSupport(CORE_SUPPORTS[0].into()),
        ThemeCall::AddSupport(CORE_SUPPORTS[1].into(), Vec::new()),
    ];
    for call in &calls {
        theme.answer(call).unwrap();
    }
    let mut expected: Vec<&str> = CORE_SUPPORTS[1..].to_vec();
    expected.extend(["align-wide", "html5"]);
    assert_eq!(names(&theme, false), expected);
    expected.push("block-templates");
    assert_eq!(names(&theme, true), expected);
    theme
        .answer(&ThemeCall::AddSupport("block-templates".into(), Vec::new()))
        .unwrap();
    assert_eq!(names(&theme, true), expected);
}

/// A theme's custom header support as `get_theme_support()` gives it once
/// core's just in time pass has run: the first value of an argument wins,
/// the defaults fill the rest, a default image turns off the random header
/// and a header with no size is flexible.
#[test]
fn header_support_merges_as_core_does() {
    let theme = Theme::default();
    assert_eq!(lock(&theme.0).header_support(), None);
    let add = |args: Value| {
        let call = ThemeCall::AddSupport("custom-header".into(), vec![args]);
        theme.answer(&call).unwrap();
    };
    add(array(&[
        ("width", Value::Int(300)),
        ("random-default", Value::Bool(true)),
        ("default-image", text("http://x.test/a.jpg")),
        ("__jit", Value::Bool(true)),
    ]));
    add(array(&[
        ("width", Value::Int(1)),
        ("video", Value::Bool(true)),
    ]));
    let args = lock(&theme.0).header_support().unwrap();
    let get = |name: &str| hyscribe_phpser::lookup(&args, name).cloned();
    assert_eq!(get("width"), Some(Value::Int(300)));
    assert_eq!(get("video"), Some(Value::Bool(true)));
    assert_eq!(get("random-default"), Some(Value::Bool(false)));
    assert_eq!(get("flex-width"), Some(Value::Bool(false)));
    assert_eq!(get("height"), Some(Value::Int(0)));
    assert_eq!(get("flex-height"), Some(Value::Bool(true)));
    assert_eq!(get("header-text"), Some(Value::Bool(true)));
    assert_eq!(get("video-active-callback"), Some(text("is_front_page")));
    assert_eq!(get("__jit"), None);
    // A header with a height and no width is flexible in the width only,
    // and one that says so is left as it is.
    let sized = Theme::default();
    let call = ThemeCall::AddSupport(
        "custom-header".into(),
        vec![array(&[("height", Value::Int(200))])],
    );
    sized.answer(&call).unwrap();
    let args = lock(&sized.0).header_support().unwrap();
    let get = |name: &str| hyscribe_phpser::lookup(&args, name).cloned();
    assert_eq!(get("flex-width"), Some(Value::Bool(true)));
    assert_eq!(get("flex-height"), Some(Value::Bool(false)));
    let flexible = Theme::default();
    let call = ThemeCall::AddSupport(
        "custom-header".into(),
        vec![array(&[
            ("width", Value::Int(5)),
            ("flex-width", Value::Bool(true)),
            ("flex-height", Value::Bool(true)),
        ])],
    );
    flexible.answer(&call).unwrap();
    let args = lock(&flexible.0).header_support().unwrap();
    let get = |name: &str| hyscribe_phpser::lookup(&args, name).cloned();
    assert_eq!(get("flex-width"), Some(Value::Bool(true)));
    assert_eq!(get("height"), Some(Value::Int(0)));
    assert_eq!(get("flex-height"), Some(Value::Bool(true)));
}

/// The archive and category tags refuse what they do not port, and give the
/// filters PHP does the arguments and take their answers.
#[tokio::test(flavor = "multi_thread")]
async fn archive_and_category_tags_refuse_and_filter() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), None));
        let get = |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Get(name.into(), args));
        let unserved = Err(UNSERVED.to_string());
        let quiet = ("echo", Value::Bool(false));
        let of_pages = array(&[("post_type", text("page")), quiet.clone()]);
        let pages = get("wp_get_archives", vec![of_pages]).unwrap();
        let link = String::from_utf8(pages.to_php_string()).unwrap();
        assert!(link.contains("&#038;post_type=page'>October 2026</a>"));
        assert_eq!(get("wp_get_archives", vec![Value::Int(1)]), unserved);
        for bad in [
            vec![("type", text("link"))],
            vec![("fields", text("count"))],
            vec![("nope", Value::Int(1))],
        ] {
            assert_eq!(get("get_categories", vec![array(&bad)]), unserved);
        }
        assert_eq!(get("get_categories", vec![Value::Int(1)]), unserved);
        let ids = |include: Value| {
            let args = array(&[("include", include), ("fields", text("ids"))]);
            get("get_categories", vec![args]).unwrap()
        };
        let one = hyscribe_phpser::json_decode(b"[1]").unwrap();
        assert_eq!(ids(Value::Bool(true)), one);
        assert_eq!(ids(text("1, 2")), one);
        assert_eq!(ids(Value::Int(1)), one);
        assert_eq!(ids(Value::Array(vec![(Key::Int(0), Value::Int(1))])), one);
        assert_eq!(ids(Value::Null), one);
        let answers = [
            (
                "wp_get_archives_args",
                array(&[("type", text("yearly")), quiet.clone()]),
            ),
            ("get_archives_link", text("[link]")),
            ("get_categories_taxonomy", text("post_tag")),
        ];
        let (found, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
            (
                get("wp_get_archives", Vec::new()),
                get(
                    "get_categories",
                    vec![array(&[("hide_empty", Value::Int(0))])],
                ),
            )
        });
        let (archives, tags) = (found.0.unwrap(), found.1.unwrap());
        assert!(matches!(&archives, Value::String(links) if links.starts_with(b"[link]")));
        assert_eq!(tags, Value::Array(Vec::new()));
        let names: Vec<&str> = fired.iter().map(|(name, ..)| name.as_str()).collect();
        assert_eq!(names[0], "wp_get_archives_args");
        assert!(names.contains(&"get_archives_link"));
        let link = fired
            .iter()
            .find(|(name, ..)| name == "get_archives_link")
            .unwrap();
        assert_eq!(link.2.len(), 6);
        assert_eq!(link.2[2], text("html"));
        assert_eq!(link.2[5], Value::Bool(false));
        assert!(names.contains(&"get_categories_taxonomy"));
        // A comment or a user, and arguments in a string, are not taken.
        let at_user = |args: Vec<Value>| get("get_avatar", args);
        let none = || text("");
        assert_eq!(at_user(vec![array(&[("ID", Value::Int(1))])]), unserved);
        for bad in [Value::Int(1), text("class=x")] {
            let args = vec![Value::Int(1), Value::Int(9), none(), none(), bad];
            assert_eq!(at_user(args), unserved);
        }
        let plain = array(&[("size", Value::Int(1)), ("class", text("a"))]);
        let args = vec![Value::Int(1), Value::Null, Value::Null, Value::Null, plain];
        assert!(matches!(
            at_user(args),
            Ok(Value::String(_)) | Ok(Value::Bool(false))
        ));
    })
    .await
    .unwrap();
}

/// The Interactivity API's state and configuration an extension seeds while
/// a page renders are merged as `array_replace_recursive()` merges them and
/// kept for the page, at most 256 KiB of both; before a page and in
/// hs-admin there is nothing to seed.
#[tokio::test(flavor = "multi_thread")]
async fn interactivity_is_seeded_while_a_page_renders() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let json = |json: &str| hyscribe_phpser::json_decode(json.as_bytes()).unwrap();
        assert_eq!(theme.seed(Store::State, "x/a", None), Err(NO_PAGE.into()));
        theme.begin((&site, &request), &[], (&untitled(), None));
        let seed = |store, namespace: &str, data: Option<&str>| {
            theme.seed(store, namespace, data.map(json))
        };
        assert_eq!(seed(Store::State, "x/a", None), Ok(json("[]")));
        assert_eq!(
            seed(Store::State, "x/a", Some(r#"{"n":1,"l":{"a":1}}"#)),
            Ok(json(r#"{"n":1,"l":{"a":1}}"#))
        );
        assert_eq!(
            seed(Store::State, "x/a", Some(r#"{"l":{"b":2},"n":2}"#)),
            Ok(json(r#"{"n":2,"l":{"a":1,"b":2}}"#))
        );
        // Data that is no array leaves the store as it is.
        assert_eq!(
            seed(Store::State, "x/a", Some("5")),
            Ok(json(r#"{"n":2,"l":{"a":1,"b":2}}"#))
        );
        assert_eq!(
            seed(Store::Config, "x/a", Some(r#"{"c":1}"#)),
            Ok(json(r#"{"c":1}"#))
        );
        assert_eq!(seed(Store::State, "x/b", Some("[7]")), Ok(json("[7]")));
        let seeded = theme.seeded();
        assert_eq!(seeded.state.len(), 2);
        assert_eq!(seeded.config.len(), 1);
        // Past the bound a call fails and the store stays as it was.
        let big = |bytes: usize| format!("[\"{}\"]", "a".repeat(bytes));
        let over = seed(Store::State, "x/c", Some(&big(STORE_BYTES)));
        assert!(over.unwrap_err().contains("at most 262144 bytes"));
        assert_eq!(theme.seeded(), seeded);
        // The bound is of state and configuration together.
        assert!(seed(Store::State, "x/c", Some(&big(STORE_BYTES / 2))).is_ok());
        assert!(seed(Store::Config, "x/c", Some(&big(STORE_BYTES / 2))).is_err());
        assert!(seed(Store::Config, "x/c", Some(&big(STORE_BYTES / 4))).is_ok());
    })
    .await
    .unwrap();
}

/// The bound of the seeded state and configuration is met at its edge: a
/// store of exactly [`STORE_BYTES`] with the other one empty (`[]`) is
/// kept, and one byte more is refused.
#[tokio::test(flavor = "multi_thread")]
async fn interactivity_seeds_up_to_the_byte_of_its_bound() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), None));
        let big = |bytes: usize| {
            let json = format!("[\"{}\"]", "a".repeat(bytes));
            hyscribe_phpser::json_decode(json.as_bytes()).unwrap()
        };
        // `{"x\/c":["` (the slash escaped) and `"]}` around the text, `[]` for
        // the other store.
        let room = STORE_BYTES - "{\"x\\/c\":[\"".len() - "\"]}".len() - "[]".len();
        let over = theme.seed(Store::State, "x/c", Some(big(room + 1)));
        assert!(over.is_err());
        assert!(theme.seed(Store::State, "x/c", Some(big(room))).is_ok());
    })
    .await
    .unwrap();
}

/// `get_header()` and the other part functions find `{slug}-{name}.php`,
/// then `{slug}.php`, among the theme's files, as `locate_template()` does.
#[tokio::test(flavor = "multi_thread")]
async fn parts_are_found_as_locate_template_finds_them() {
    let (site, request) = hello_page("/").await;
    let answers = tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let mut files = hello_files();
        files.push(TemplateFile {
            file: "header-wide.php".into(),
            name: None,
            post_types: Vec::new(),
        });
        theme.begin((&site, &request), &files, (&untitled(), None));
        let parts = [
            (Part::Header, "header", None),
            (Part::Header, "header", Some("wide")),
            (Part::Header, "header", Some("x")),
            (Part::Footer, "footer", Some("")),
            (Part::Sidebar, "sidebar", None),
            (Part::TemplatePart, "template-parts/single", Some("x")),
            (Part::TemplatePart, "template-parts/none", None),
        ];
        let (answers, fired) = hyscribe_testkit::hooks::recorded(&[], || {
            parts.map(|(kind, slug, name)| {
                let name = name.map(Into::into);
                theme.answer(&ThemeCall::Part(
                    kind,
                    slug.into(),
                    name,
                    vec![Value::Int(1)],
                ))
            })
        });
        // No menu falls back to `wp_page_menu()`.
        let menu = theme.answer(&ThemeCall::Get("wp_nav_menu".into(), Vec::new()));
        let menu = menu.unwrap();
        assert!(matches!(&menu, Value::String(html) if html.starts_with(b"<div class=\"menu\"><ul>\n<li")));
        let none = theme.answer(&ThemeCall::Conditional("is_none".into(), Vec::new()));
        assert_eq!(none, Err(UNSERVED.into()));
        assert!(theme.end(Ok(Vec::new())).is_ok());
        assert_eq!(theme.answer(&ThemeCall::ThePost), Err(NO_PAGE.into()));
        (answers, fired)
    })
    .await
    .unwrap();
    let (answers, fired) = answers;
    let names: Vec<&str> = fired.iter().map(|(hook, _, _)| hook.as_str()).collect();
    let single = "get_template_part_template-parts/single";
    assert_eq!(
        names,
        [
            "get_header",
            "get_header",
            "get_header",
            "get_footer",
            "get_sidebar",
            single,
            "get_template_part",
            "get_template_part_template-parts/none",
            "get_template_part",
        ]
    );
    let args = Value::Array(vec![(Key::Int(0), Value::Int(1))]);
    assert_eq!(fired[1].2, [text("wide"), args.clone()]);
    // A name of `''` is passed as it is, none is null.
    assert_eq!(fired[3].2, [text(""), args.clone()]);
    assert_eq!(fired[0].2, [Value::Null, args.clone()]);
    let templates = ["template-parts/single-x.php", "template-parts/single.php"];
    let templates = templates
        .iter()
        .enumerate()
        .map(|(at, t)| (Key::Int(at as i64), text(t)));
    let slug = text("template-parts/single");
    assert_eq!(fired[5].2, [slug.clone(), text("x"), args.clone()]);
    assert_eq!(
        fired[6].2,
        [
            slug,
            text("x"),
            Value::Array(templates.collect()),
            args.clone()
        ]
    );
    // Without a name `get_template_part()` has null for its own action and
    // `(string) $name` for the filter of the templates.
    let none = text("template-parts/none");
    let list = |names: &[&str]| {
        Value::Array(
            names
                .iter()
                .enumerate()
                .map(|(at, t)| (Key::Int(at as i64), text(t)))
                .collect(),
        )
    };
    assert_eq!(fired[7].2, [none.clone(), Value::Null, args.clone()]);
    assert_eq!(
        fired[8].2,
        [
            none,
            text(""),
            list(&["template-parts/none.php"]),
            args.clone()
        ]
    );
    let file = |name: &str| Ok(text(name));
    assert_eq!(
        answers,
        [
            file("header.php"),
            file("header-wide.php"),
            file("header.php"),
            file("footer.php"),
            Ok(Value::Null),
            file("template-parts/single.php"),
            Ok(Value::Null),
        ]
    );
}

/// The reads of posts' content, URLs and attachments fail where no site is
/// read, as in the Plugins screen's actions, and with a database error.
#[tokio::test(flavor = "multi_thread")]
async fn content_reads_fail_without_a_site_or_its_database() {
    let theme = Theme::default();
    let no_site = Unread::Failed(NO_SITE.into());
    assert_eq!(theme.the_content(1), Err(no_site.clone()));
    assert_eq!(theme.attachment(&AttachmentCall::Url(1)), Err(no_site));
    assert_eq!(theme.url_to_postid("/"), Err(NO_SITE.into()));
    let (site, _) = hello_page("/").await;
    let mut broken = Arc::try_unwrap(site).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    std::sync::Arc::make_mut(&mut broken.options)
        .insert("permalink_structure".into(), b"/%postname%/".to_vec());
    broken.build_rewriter();
    let broken = Arc::new(broken);
    theme.read_from(&broken);
    let failed = |answer: Result<Value, Unread>| matches!(answer, Err(Unread::Failed(why)) if why.contains("missing_"));
    assert!(failed(theme.the_content(1).map(|_| Value::Null)));
    assert!(failed(theme.attachment(&AttachmentCall::Url(1))));
    let url = theme.url_to_postid("/sample-page/");
    assert!(url.is_err_and(|why| why.contains("missing_")));
}

/// An extension that prints a tag in the footer, and what each call answered.
struct FooterTag(Arc<Theme>, &'static str, Mutex<Vec<Result<Value, String>>>);

impl hyscribe_model::hooks::Dispatch for FooterTag {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_footer"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, hook: &str, _: &[Value]) {
        if hook == "wp_footer" {
            let answer = self.0.answer(&ThemeCall::Print(self.1.into(), Vec::new()));
            lock(&self.2).push(answer);
        }
    }
}

/// A database error an extension's call meets while a widget is previewed
/// fails the request, and the preview's page does not outlive it.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_fails_with_its_first_database_error() {
    let (site, request) = hello_page("/").await;
    let (broken, _) = hello_page("/").await;
    let mut broken = Arc::try_unwrap(broken).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let handle = tokio::runtime::Handle::current();
    let previewed = tokio::task::spawn_blocking(move || {
        let theme = Arc::new(Theme::default());
        let reads = crate::reads::Reads::new(&site, handle);
        let page = (&broken, &request, &reads);
        let logo = Arc::new(FooterTag(
            Arc::clone(&theme),
            "the_custom_logo",
            Mutex::default(),
        ));
        let footer: Arc<dyn hyscribe_model::hooks::Dispatch> = logo.clone();
        let preview = || theme.preview_widget(page, None, (b"search", None));
        let preview = hyscribe_model::hooks::scoped(&footer, preview);
        assert!(preview.is_ok());
        assert!(matches!(&lock(&logo.2)[..], [Err(_)]));
        assert!(lock(&theme.0).page.is_none());
        reads.finish()
    });
    let failed = previewed.await.unwrap().unwrap_err();
    assert!(failed.to_string().contains("missing_"), "{failed}");
}

/// An extension's call in a widget's preview sees who asked for it.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_s_calls_see_who_asked_for_it() {
    let (site, request) = hello_page("/").await;
    let viewer = crate::viewer::of_user(&site, 1).await.unwrap();
    let handle = tokio::runtime::Handle::current();
    let printed = tokio::task::spawn_blocking(move || {
        [None, Some(viewer)].map(|viewer| {
            let theme = Arc::new(Theme::default());
            let mut reads = crate::reads::Reads::new(&site, handle.clone());
            reads.read_page_as(viewer);
            let page = (&site, &request, &reads);
            let link = Arc::new(FooterTag(
                Arc::clone(&theme),
                "wp_loginout",
                Mutex::default(),
            ));
            let footer: Arc<dyn hyscribe_model::hooks::Dispatch> = link.clone();
            let preview = || theme.preview_widget(page, None, (b"search", None));
            hyscribe_model::hooks::scoped(&footer, preview).unwrap();
            let link = lock(&link.2)[0].clone().unwrap();
            String::from_utf8(link.to_php_string()).unwrap()
        })
    });
    let [visitor, administrator] = printed.await.unwrap();
    assert!(visitor.contains("Log in"), "{visitor}");
    assert!(administrator.contains("Log out"), "{administrator}");
}

/// A tag that reads the mods fails with the page where they cannot be read:
/// the body classes and the head of a theme with a custom background, and
/// the header image.
#[tokio::test(flavor = "multi_thread")]
async fn tags_over_mods_that_cannot_be_read_fail() {
    let (site, request) = hello_page("/").await;
    let mut broken = Arc::try_unwrap(site).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    tokio::task::spawn_blocking(move || {
        let support = ThemeCall::AddSupport("custom-background".into(), Vec::new());
        let calls = [
            ThemeCall::Print("body_class".into(), Vec::new()),
            ThemeCall::Get("get_header_image".into(), Vec::new()),
        ];
        for call in calls {
            let theme = Theme::default();
            assert_eq!(theme.answer(&support), Ok(Value::Null));
            theme.begin((&broken, &request), &hello_files(), (&untitled(), None));
            let failed = theme.answer(&call);
            assert!(
                failed.is_err_and(|why| why.contains("missing_")),
                "{call:?}"
            );
        }
        let theme = Theme::default();
        assert_eq!(theme.answer(&support), Ok(Value::Null));
        let global = hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        );
        let page = (&untitled(), Some(Arc::new(global)));
        theme.begin((&broken, &request), &[], page);
        let head = theme.answer(&ThemeCall::Print("wp_head".into(), Vec::new()));
        assert!(head.is_err());
    })
    .await
    .unwrap();
}

/// A tag's database error fails the page, as a theme's fault does, and
/// a tag that is not served says so.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_fails_with_its_first_database_error() {
    let (site, request) = hello_page("/").await;
    let mut broken = Arc::try_unwrap(site).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let (printed, unserved, ended) = tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let global = hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        );
        theme.begin(
            (&broken, &request),
            &[],
            (&untitled(), Some(Arc::new(global))),
        );
        // The head reads `current_theme`, which the site has not loaded: the
        // call fails too, rather than answer what a site without it has.
        let head = theme.answer(&ThemeCall::Print("wp_head".into(), Vec::new()));
        assert!(head.is_err_and(|why| why.contains("missing_")));
        // The logo reads `site_logo`, which the site has not loaded.
        let printed = theme.answer(&ThemeCall::Print("the_custom_logo".into(), Vec::new()));
        let unserved = theme.answer(&ThemeCall::Get("bytes".into(), Vec::new()));
        let ended = theme.end(Ok(Vec::new()));
        // On the request's own page the call fails, and nothing else.
        theme.begin_request((&broken, &request), None);
        let logo = ThemeCall::Conditional("has_custom_logo".into(), Vec::new());
        let read = theme.answer(&logo);
        assert!(read.is_err_and(|why| why.contains("missing_")));
        theme.end_request();
        (printed, unserved, ended)
    })
    .await
    .unwrap();
    assert!(printed.is_err_and(|why| why.contains("missing_")));
    assert_eq!(unserved, Err(UNSERVED.into()));
    let failed = ended.unwrap_err();
    assert!(matches!(failed, Failed::Database(_)), "{failed:?}");
    assert!(failed.to_string().contains("missing_"), "{failed}");
    let fault = Failed::Theme(hyscribe_ext::Fault::Timeout);
    assert_eq!(fault.to_string(), "the theme failed: Timeout");
}

/// The site over `db` with the test theme installed in `dir` and approved,
/// and the plugins folder `dir` has: the site and the theme's folder.
pub(crate) async fn with_test_theme(
    db: &Database,
    dir: &std::path::Path,
) -> (Arc<Site>, std::path::PathBuf) {
    with_theme_manifest(db, dir, TEST_THEME).await
}

const TEST_THEME: &str = include_str!("../../../../hyscribe-ext/guest/theme/hyscribe.ext.toml");

/// [`with_test_theme`] under another `manifest` of the theme's.
async fn with_theme_manifest(
    db: &Database,
    dir: &std::path::Path,
    manifest: &str,
) -> (Arc<Site>, std::path::PathBuf) {
    let (plugins, themes) = (dir.join("plugins"), dir.join("themes"));
    let folder = themes.join("hyscribe-theme");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::write(folder.join(hyscribe_ext::manifest::FILE), manifest).unwrap();
    let component = crate::extensions::tests::guest::theme();
    std::fs::write(folder.join(hyscribe_ext::hyx::COMPONENT), component).unwrap();
    let found = hyscribe_ext::installed::theme(&themes, "hyscribe-theme", "hyscribe-theme");
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let site = site_on(db, "").await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let writer = hyscribe_db::Writer::open(db, hyscribe_config::Mode::Primary).await;
    let site = site.with_writer(writer.unwrap());
    (Arc::new(site.with_extensions(&plugins, &themes)), folder)
}

/// Over `reference/plugins/values.sql`, the theme's front page prints the
/// menus as `reference/plugins/values-golden.sh` recorded them from PHP.
#[tokio::test(flavor = "multi_thread")]
async fn menus_reach_the_extensions_as_php_hands_them() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content_db(include_str!("../../../../../reference/plugins/values.sql")).await;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'values', 'auto')";
    conn.execute(sqlx::raw_sql(active)).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let page = crate::admin::tests::page_of(served(&site, "/").await).await;
    let golden = include_str!("../../../tests/golden/extension-values.tsv");
    let menus = golden
        .lines()
        .find_map(|line| line.strip_prefix("menus\t/\t"))
        .unwrap();
    let menus = String::from_utf8(hyscribe_testkit::unhex(menus)).unwrap();
    assert!(page.ends_with(&format!("{menus}</body>")), "{page}");
}

/// The sizes the site registers are the theme's from its setup, then the
/// plugin's from `init`.
#[tokio::test(flavor = "multi_thread")]
async fn the_theme_s_and_the_plugin_s_image_sizes_are_the_site_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let setup = async { crate::extensions::after_setup_theme(&running.theme) };
    hyscribe_model::hooks::within(Some(crate::extensions::dispatch(&running)), setup).await;
    let sizes: Vec<(String, u32, u32)> = site
        .added_image_sizes()
        .into_iter()
        .map(|size| (size.name, size.width, size.height))
        .collect();
    let size = |name: &str, width, height| (name.to_string(), width, height);
    assert_eq!(
        sizes,
        [
            size("theme_wide", 1000, 0),
            size("ext_wide", 600, 0),
            size("ext_crop", 200, 200),
            size("ext_corner", 100, 100),
        ]
    );
    // A theme with 32 sizes leaves the extension's out, each logged once.
    for n in 1..32 {
        let call = ThemeCall::ImageSize(format!("t{n}"), 1, 1, Value::Bool(false));
        assert_eq!(running.theme.answer(&call), Ok(Value::Null));
    }
    let mut log = Vec::new();
    let full = crate::extensions::merged_image_sizes(&running, &mut log);
    assert_eq!(full.len(), 32);
    assert!(full.iter().all(|size| !size.name.starts_with("ext_")));
    let log = String::from_utf8(log).unwrap();
    let why = "a site adds at most 32 image sizes";
    for name in ["ext_wide", "ext_crop", "ext_corner"] {
        let line = format!("image size {name} of an extension left out: {why}\n");
        assert!(log.contains(&line), "{log}");
    }
    let mut again = Vec::new();
    crate::extensions::merged_image_sizes(&running, &mut again);
    assert!(again.is_empty());
    // The render side asks `current_theme_supports()` of the running theme.
    let added = ThemeCall::AddSupport("custom-spacing".into(), Vec::new());
    assert_eq!(running.theme.answer(&added), Ok(Value::Null));
    let asked = Arc::clone(&site);
    let (yes, no) = tokio::task::spawn_blocking(move || {
        let reads = crate::reads::Reads::new(&asked, tokio::runtime::Handle::current());
        (
            hyscribe_render::site::Site::theme_supports(&reads, "custom-spacing"),
            hyscribe_render::site::Site::theme_supports(&reads, "no-such-feature"),
        )
    })
    .await
    .unwrap();
    assert!(yes && !no);
    // The admin's and the render side's views of the site answer the same sizes.
    let names = |sizes: Vec<hyscribe_model::image_sizes::AddedSize>| -> Vec<String> {
        sizes.into_iter().map(|size| size.name).collect()
    };
    let wanted = names(site.added_image_sizes());
    let seen = Arc::clone(&site);
    let (from_reads, from_admin) = tokio::task::spawn_blocking(move || {
        let reads = crate::reads::Reads::new(&seen, tokio::runtime::Handle::current());
        let login = crate::login::LoginReads::new(&seen, tokio::runtime::Handle::current(), 0);
        let admin = crate::admin::Admin::new(&login, &seen, hyscribe_model::User::default());
        (
            names(hyscribe_render::site::Site::added_image_sizes(&reads)),
            names(hyscribe_admin::posts::PostsSite::added_image_sizes(&admin)),
        )
    })
    .await
    .unwrap();
    assert!(!wanted.is_empty());
    assert_eq!(from_reads, wanted);
    assert_eq!(from_admin, wanted);
    let (named, saved) = tokio::task::spawn_blocking({
        let seen = Arc::clone(&site);
        move || {
            let login = crate::login::LoginReads::new(&seen, tokio::runtime::Handle::current(), 0);
            let admin = crate::admin::Admin::new(&login, &seen, hyscribe_model::User::default());
            (
                crate::admin::saves::Acting::added_image_names(&admin),
                names(crate::admin::saves::Acting::added_image_sizes(&admin)),
            )
        }
    })
    .await
    .unwrap();
    assert_eq!(named, wanted);
    assert_eq!(saved, wanted);
    let none = Site {
        running: None,
        ..Arc::try_unwrap(site).ok().unwrap()
    };
    assert!(none.added_image_sizes().is_empty());
}

/// A plugin's `dynamic_sidebar()` and the registered sidebars are the test
/// theme's as PHP's are Twenty Twenty-One's (`reference/content-reads/golden.sh sidebar`).
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_prints_the_theme_s_widget_area_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'sidebar', 'auto')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let page = crate::admin::tests::page_of(served(&site, "/").await).await;
    let printed = page.split("ext-sidebar-").nth(1).unwrap_or_default();
    let printed = printed.split(['"', ' ']).next().unwrap_or_default();
    let golden = include_str!("../../../tests/golden/extension-sidebar.tsv");
    let php = |name: &str| {
        let line = golden
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name}\t")));
        line.unwrap().to_string()
    };
    assert!(!php("twentytwentyone").is_empty());
    assert_eq!(printed, php("twentytwentyone"));
    // The sidebars the theme registered, as `$wp_registered_sidebars` holds them.
    let sidebars = crate::admin::tests::page_of(served(&site, "/?ext_reads=sidebars").await).await;
    let php = String::from_utf8(hyscribe_testkit::unhex(&php("sidebars"))).unwrap();
    assert_eq!(sidebars, php);
}

/// A plugin's widget class prints in the theme's sidebar and its page
/// template takes the pages of its own post type, around the theme's header
/// and footer, as `reference/plugins/templates-golden.sh` recorded them
/// from PHP: the theme's own markup differs, so the template's mark, the
/// widget's id, name and instance are compared.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_s_widget_and_page_template_print_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('ext_catalog', '1', 'auto'), ('ext_template', 'templates/ext-archive.php', 'auto')";
    let content = include_str!("../../../../../reference/plugins/templates.sql");
    let db = content_db(&format!("{content}\n{active}")).await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let golden = include_str!("../../../tests/golden/extension-templates.tsv");
    let mut seen = 0;
    for line in golden.lines() {
        let (path, marks) = line.split_once('\t').unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(marks)).unwrap();
        let page = crate::admin::tests::page_of(served(&site, path).await).await;
        assert_eq!(kept(&page), kept(&php), "{path}");
        seen += 1;
    }
    assert_eq!(seen, 3);
}

/// The site over the test extension, approved for `bound` as its shop page
/// (none when `None`: every permission approved, the page's among them,
/// for no page), over `reference/plugins/templates.sql` and `state`'s SQL.
async fn page_site(state: &str, bound: Option<u64>) -> (Arc<Site>, tempfile::TempDir) {
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES \
        ('ext_catalog', '1', 'auto'), ('ext_note', 'html5', 'auto'), \
        ('ext_template', 'templates/ext-archive.php', 'auto')";
    let content = include_str!("../../../../../reference/plugins/templates.sql");
    let db = content_db(&format!("{content}\n{active};\n{state}")).await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    if let Some(page) = bound {
        crate::extensions::tests::approve_page(&found.unwrap(), page);
    }
    let (site, _) = with_test_theme(&db, dir.path()).await;
    (site, dir)
}

/// What a state of the golden holds in the database: the option that
/// names the shop page, and the front page for `front`.
fn page_state(state: &str) -> String {
    let option = |value: &str| {
        format!(
            "INSERT INTO wp_options (option_name, option_value, autoload) \
             VALUES ('ext_shop_page', '{value}', 'auto')"
        )
    };
    match state {
        "shop" => option("7502"),
        "none" => "DELETE FROM wp_options WHERE option_name = 'ext_shop_page'".into(),
        "leading" => option("07502"),
        "padded" => option("7502 "),
        "other" => option("7503"),
        "loop" => include_str!("../../../../../reference/plugins/templates-loop.sql").into(),
        "front" => format!(
            "{}; UPDATE wp_options SET option_value = 'page' WHERE option_name = 'show_on_front'; \
             UPDATE wp_options SET option_value = '7502' WHERE option_name = 'page_on_front'",
            option("7502")
        ),
        other => panic!("{other}"),
    }
}

/// The template marks of a page.
fn template_marks(page: &str) -> Vec<String> {
    let marks = kept(page).into_iter();
    marks.filter(|mark| !mark.starts_with("widget ")).collect()
}

/// The page the administrator approved for the option takes the plugin's
/// template while the option holds exactly its ID, and the front page set
/// to it does too, as `reference/plugins/templates-golden.sh` recorded PHP's
/// page template for the option's value; an option holding anything else
/// takes nothing. In the state `loop` the template prints the main query,
/// its paging, a post's comments and their form, and a password form.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_s_template_takes_the_page_the_option_holds_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let golden = include_str!("../../../tests/golden/extension-page-templates.tsv");
    let mut seen = 0;
    let mut site = None;
    let mut at = "";
    for line in golden.lines() {
        let mut fields = line.split('\t');
        let (state, path, marks) = (
            fields.next().unwrap(),
            fields.next().unwrap(),
            fields.next(),
        );
        if state != at {
            at = state;
            site = Some(page_site(&page_state(state), Some(7502)).await);
        }
        let php = String::from_utf8(hyscribe_testkit::unhex(marks.unwrap())).unwrap();
        let (site, _dir) = site.as_ref().unwrap();
        let page = crate::admin::tests::page_of(served(site, path).await).await;
        assert_eq!(
            template_marks(&page),
            template_marks(&php),
            "{state} {path}"
        );
        seen += 1;
    }
    assert_eq!(seen, 11);
}

/// A page's template is taken for the page the administrator approved and
/// no other: not where nothing or another page was approved, not when the
/// extension moved its option to another page, not when the option or the
/// page's permission is refused, as PHP has no such approval to refuse.
#[tokio::test(flavor = "multi_thread")]
async fn a_plugin_s_template_is_taken_only_for_the_approved_page() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let taken = |page: &str| page.contains("class=\"ext-template\"");
    let shop = page_state("shop");
    // The approved page, as the control.
    let (site, _dir) = page_site(&shop, Some(7502)).await;
    let page = crate::admin::tests::page_of(served(&site, "/?page_id=7502").await).await;
    assert!(taken(&page));
    let page = crate::admin::tests::page_of(served(&site, "/?page_id=7503").await).await;
    assert!(!taken(&page));
    // Approved for no page, or for another.
    for bound in [None, Some(7503)] {
        let (site, _dir) = page_site(&shop, bound).await;
        for path in ["/?page_id=7502", "/?page_id=7503"] {
            let page = crate::admin::tests::page_of(served(&site, path).await).await;
            assert!(!taken(&page), "{bound:?} {path}");
        }
    }
    // The extension moved its option to the cart: nothing is taken, though
    // PHP would take the cart.
    let (site, _dir) = page_site(&page_state("other"), Some(7502)).await;
    for path in ["/?page_id=7502", "/?page_id=7503"] {
        let page = crate::admin::tests::page_of(served(&site, path).await).await;
        assert!(!taken(&page), "{path}");
    }
    // The option's or the page's permission refused.
    for refused in [
        "capabilities.options:ext_shop_page",
        "templates.pages:ext_shop_page",
    ] {
        let (site, dir) = page_site(&shop, Some(7502)).await;
        let refuse = std::collections::BTreeSet::from([refused.to_string()]);
        let asked = hyscribe_ext::decisions::Asked {
            approve: &Default::default(),
            refuse: &refuse,
            seen: None,
            user: 1,
            at: 7,
        };
        hyscribe_ext::decisions::decide(&dir.path().join("plugins"), "hyscribe-test", asked)
            .unwrap();
        let page = crate::admin::tests::page_of(served(&site, "/?page_id=7502").await).await;
        assert!(!taken(&page), "{refused}");
    }
}

/// The marks of a page, as the golden keeps them, with the sidebar's own
/// wrappers dropped from the widget's.
fn kept(page: &str) -> Vec<String> {
    let marks = [
        ("<b class=\"ext-widget\">", "</b>"),
        ("<main class=\"ext-template\">", "</main>"),
    ];
    let mut out = Vec::new();
    let mut rest = page;
    loop {
        let next = marks
            .iter()
            .filter_map(|(open, close)| Some((rest.find(open)?, *open, *close)))
            .min();
        let Some((_, open, close)) = next else {
            return out;
        };
        let (_, tail) = rest.split_once(open).unwrap_or_default();
        let (found, after) = tail.split_once(close).unwrap_or_default();
        out.push(match found.rsplit_once("}|") {
            Some((wrappers, instance)) => {
                let id = wrappers.split("\"widget_id\":").nth(1).unwrap_or_default();
                let id = id.split(',').take(2).collect::<Vec<_>>().join(",");
                format!("widget {id} {instance}")
            }
            None => found.to_string(),
        });
        rest = after;
    }
}

/// The front end's answer to `uri`, over the site as the database has it.
async fn served(site: &Arc<Site>, uri: &str) -> axum::response::Response {
    use tower::ServiceExt;
    let request = axum::http::Request::builder()
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081")
        .body(axum::body::Body::empty())
        .unwrap();
    crate::live(site.clone()).oneshot(request).await.unwrap()
}

/// The front end renders the active classic theme's template through its
/// component, which asks the host for the page's tags; a template that
/// fails answers the error page.
#[tokio::test(flavor = "multi_thread")]
async fn the_front_end_renders_the_classic_theme_s_template() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = with_content().await;
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet')";
    conn.execute(active).await.unwrap();
    hyscribe_db::cache::flush(&db);
    // The site's own global styles for the theme, which add nothing.
    let user = "INSERT INTO wp_posts (ID, post_author, post_date, post_date_gmt, post_content, post_title, \
        post_excerpt, post_status, comment_status, ping_status, post_password, post_name, to_ping, pinged, \
        post_modified, post_modified_gmt, post_content_filtered, post_parent, guid, menu_order, post_type, \
        post_mime_type, comment_count) VALUES (9701, 1, '2026-11-01 10:00:00', '2026-11-01 10:00:00', \
        '{\"version\": 3, \"isGlobalStylesUserThemeJSON\": true}', 'Custom Styles', '', 'publish', 'closed', \
        'closed', '', 'wp-global-styles-hyscribe-theme', '', '', '2026-11-01 10:00:00', '2026-11-01 10:00:00', \
        '', 0, '', 0, 'wp_global_styles', '', 0); \
        INSERT INTO wp_terms (term_id, name, slug) VALUES (9701, 'hyscribe-theme', 'hyscribe-theme'); \
        INSERT INTO wp_term_taxonomy (term_taxonomy_id, term_id, taxonomy, description, count) \
        VALUES (9701, 9701, 'wp_theme', '', 1); \
        INSERT INTO wp_term_relationships (object_id, term_taxonomy_id) VALUES (9701, 9701)";
    conn.execute(sqlx::raw_sql(user)).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let dir = tempfile::tempdir().unwrap();
    let (site, folder) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/").unwrap();
    assert_eq!(format!("{running:?}"), "Running");
    let response = served(&site, "/").await;
    assert_eq!(response.status(), 200);
    let page = crate::admin::tests::page_of(response).await;
    let classes = "home blog wp-theme-hyscribe-theme";
    // The sidebar the theme's `widgets_init` registered, with the default
    // install's widgets, as PHP prints Twenty Twenty-One's.
    let options = "_tags=content&template=twentytwentyone&stylesheet=twentytwentyone";
    let at = (options, "/?preview=true");
    let sidebar = golden_tag(TT1_GOLDEN, at, "dynamic_sidebar:sidebar-1");
    assert_eq!(
        page,
        format!("<body class=\"{classes}\">front{sidebar}</body>")
    );
    // A theme that faults answers PHP's critical error page.
    let fatal = GOLDEN_HEAD
        .lines()
        .last()
        .unwrap()
        .split('\t')
        .nth(4)
        .unwrap();
    let fatal = String::from_utf8(hyscribe_testkit::unhex(fatal)).unwrap();
    let response = served(&site, "/?p=1").await;
    assert_eq!(response.status(), 500);
    assert_eq!(crate::admin::tests::page_of(response).await, fatal);
    let public = folder.join("public");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("theme.json"), HELLO_THEME_JSON).unwrap();
    let mods =
        "SELECT option_value FROM wp_options WHERE option_name = 'theme_mods_hyscribe-theme'";
    let named = "INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('current_theme', 'HyScribe Theme', 'auto')";
    for visit in 0..3 {
        // Without `current_theme`, the theme's name is its headers'.
        if visit == 1 {
            conn.execute(named).await.unwrap();
            hyscribe_db::cache::flush(&db);
        }
        let response = served(&site, "/?page_id=2").await;
        assert_eq!(response.status(), 200);
        let page = crate::admin::tests::page_of(response).await;
        let style = "<link rel='stylesheet' id='hyscribe-theme-css' \
            href='http://127.0.0.1:8081/wp-content/themes/hyscribe-theme/style.css?ver=1.0' media='all' />\n";
        let reply = "<script async data-wp-strategy=\"async\" fetchpriority=\"low\" id=\"comment-reply-js\"";
        // The style enqueued in the footer, moved into the head.
        let late = "late.css?ver=7.2' media='all' />\n\n</head>";
        assert!(page.contains(late), "{page}");
        // Not the title tag; feed links from its `after_setup_theme`.
        assert!(!page.contains("<title>") && page.contains("application/rss+xml"));
        for printed in [
            style,
            "<meta name=\"theme\">\n",
            "<style id=\"global-styles-inline-css\">",
            reply,
        ] {
            assert!(page.contains(printed), "{printed} in {page}");
        }
        // The head's write, once, as PHP makes it.
        let written: Vec<String> = sqlx::query_scalar(mods).fetch_all(&mut conn).await.unwrap();
        let kept = "a:1:{s:18:\"custom_css_post_id\";i:-1;}";
        assert_eq!(written, [kept][..visit.min(1)], "{visit}");
    }
    // The site's own styles changed, the global styles are built again.
    let styled = "UPDATE wp_posts SET post_content = '{\"version\": 3, \
        \"isGlobalStylesUserThemeJSON\": true, \"styles\": {\"color\": {\"text\": \"#123456\"}}}' \
        WHERE ID = 9701";
    conn.execute(styled).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let page = crate::admin::tests::page_of(served(&site, "/?page_id=2").await).await;
    assert!(page.contains("#123456"), "{page}");
    // Without a `theme.json`, the classic theme styles.
    std::fs::remove_file(public.join("theme.json")).unwrap();
    let page = crate::admin::tests::page_of(served(&site, "/?page_id=2").await).await;
    assert!(
        page.contains("<style id=\"classic-theme-styles-inline-css\">"),
        "{page}"
    );
    // The theme's own `searchform.php`, rendered with the host's arguments.
    let page = crate::admin::tests::page_of(served(&site, "/?s=HELLO").await).await;
    let args = r#"Json("{\"echo\":true,\"aria_label\":\"\"}")"#;
    assert_eq!(
        page,
        format!("<main><form id=\"search-form-1\" data-args='{args}'></main>")
    );
    // Asked to by a mod, the theme sets and removes mods, which the
    // request's later reads see and the option keeps.
    let asked = "UPDATE wp_options SET option_value = \
        'a:2:{s:18:\"custom_css_post_id\";i:-1;s:12:\"oracle_write\";b:1;}' \
        WHERE option_name = 'theme_mods_hyscribe-theme'";
    conn.execute(asked).await.unwrap();
    hyscribe_db::cache::flush(&db);
    let page = crate::admin::tests::page_of(served(&site, "/").await).await;
    let written = " (Ok(true), Ok(true), Ok(Some(Text(\"red\"))))</body>";
    assert!(page.ends_with(written), "{page}");
    let stored: Vec<String> = sqlx::query_scalar(mods).fetch_all(&mut conn).await.unwrap();
    let red = "a:2:{s:18:\"custom_css_post_id\";i:-1;s:5:\"color\";s:3:\"red\";}";
    assert_eq!(stored, [red]);
}

/// PHP's heads and footers, `reference/classic-head/golden.sh`.
const GOLDEN_HEAD: &str = include_str!("../../../tests/golden/classic-head-hello-elementor.tsv");

/// Hello Elementor 3.5.2's `theme.json`, as its package carries it.
const HELLO_THEME_JSON: &[u8] = include_bytes!("../../../tests/hello-elementor-theme.json");

/// What Hello's port does in the head: its three stylesheets enqueued in
/// `wp_enqueue_scripts`, and its description meta tag printed in `wp_head`
/// through the host's tags, for a post shown on its own with an excerpt.
struct HelloPort(Arc<Theme>);

impl HelloPort {
    fn singular(&self) -> bool {
        told(
            &self.0,
            ThemeCall::Conditional("is_singular".into(), vec![]),
        ) == b"true"
    }
}

impl hyscribe_model::hooks::Dispatch for HelloPort {
    fn attached(&self, hook: &str) -> bool {
        ["wp_enqueue_scripts", "wp_head"].contains(&hook)
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        hook: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut printed = core(Some(10));
        if hook == "wp_enqueue_scripts" {
            for (handle, file) in [
                ("hello-elementor", "reset"),
                ("hello-elementor-theme-style", "theme"),
                ("hello-elementor-header-footer", "header-footer"),
            ] {
                let asset = Asset {
                    kind: AssetKind::Style,
                    handle: handle.into(),
                    src: format!("assets/css/{file}.css"),
                    deps: Vec::new(),
                    version: Some("3.5.2".into()),
                    placement: "all".into(),
                };
                self.0.register_asset("hello-elementor", &asset).unwrap();
                self.0.enqueue(AssetKind::Style, handle).unwrap();
            }
        } else if self.singular() {
            let get = ThemeCall::Get("get_queried_object_id".into(), Vec::new());
            let field = vec![text("post_excerpt"), self.0.answer(&get).unwrap()];
            let excerpt = told(&self.0, ThemeCall::Print("get_post_field".into(), field));
            let strip = ThemeCall::Print("wp_strip_all_tags".into(), vec![Value::String(excerpt)]);
            let excerpt = told(&self.0, strip);
            if !excerpt.is_empty() {
                let content = hyscribe_kses::esc_attr(&excerpt);
                printed.extend(
                    format!("<meta name=\"description\" content=\"{content}\">\n").into_bytes(),
                );
            }
        }
        printed.extend(core(None));
        printed
    }
}

/// The features Hello adds in `after_setup_theme`.
const HELLO_SUPPORTS: [&str; 9] = [
    "post-thumbnails",
    "automatic-feed-links",
    "title-tag",
    "html5",
    "custom-logo",
    "align-wide",
    "responsive-embeds",
    "editor-styles",
    "woocommerce",
];

/// Hello's head and footer, over a template of the two only, print as PHP
/// prints them on each page of `reference/pages/default.list` where its
/// template loader is reached, and with a post that has an excerpt.
#[tokio::test(flavor = "multi_thread")]
async fn hello_s_head_and_footer_print_as_php() {
    let supports = HELLO_SUPPORTS.map(|feature| (feature, ""));
    let port = |theme: Arc<Theme>| -> Arc<dyn hyscribe_model::hooks::Dispatch> {
        Arc::new(HelloPort(theme))
    };
    heads_print_as_php(
        GOLDEN_HEAD,
        (Some(HELLO_THEME_JSON), &supports),
        Some(port),
        68,
    )
    .await;
}

/// Hello's pages of posts of blocks as PHP prints them, which hoists the
/// core block styles their content enqueued into the head
/// (`reference/classic-head/blocks-golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn hello_s_pages_of_blocks_print_as_php() {
    let golden = include_str!("../../../tests/golden/classic-blocks-hello-elementor.tsv");
    let content = include_str!("../../../../../reference/classic-head/blocks.sql");
    let supports = HELLO_SUPPORTS.map(|feature| (feature, ""));
    let port = |theme: Arc<Theme>| -> Arc<dyn hyscribe_model::hooks::Dispatch> {
        Arc::new(HelloPort(theme))
    };
    let own = (Some(HELLO_THEME_JSON), &supports[..]);
    heads_over(golden, content, own, (Some(port), 5)).await;
}

/// PHP's pages and feed of posts whose blocks leave block supports styles,
/// `reference/classic-head/supports-golden.sh`.
const SUPPORTS_GOLDEN: &str =
    include_str!("../../../tests/golden/classic-supports-twentytwentyone.tsv");
const SUPPORTS_SQL: &str = include_str!("../../../../../reference/classic-head/supports.sql");

/// The layout classes of a classic theme's content and the block supports
/// styles its head has are PHP's, whether the template prints the content,
/// filters it itself, prints excerpts or a sidebar of blocks.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_block_supports_print_as_php() {
    let pages = SUPPORTS_GOLDEN.lines().filter(|l| l.starts_with("page\t"));
    let pages: Vec<&str> = pages.collect();
    heads_over(
        &pages.join("\n"),
        SUPPORTS_SQL,
        (None, &TT1_SUPPORTS),
        (None, 12),
    )
    .await;
}

/// The feed of a classic theme's site has its content as PHP's has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_feed_has_its_content_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet');";
    let db = content_db(&format!("{SUPPORTS_SQL}{active}")).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let ours = crate::admin::tests::page_of(served(&site, "/?feed=rss2").await).await;
    let php = SUPPORTS_GOLDEN
        .lines()
        .find_map(|l| l.strip_prefix("feed\t"));
    let php = hyscribe_testkit::unhex(php.unwrap().split('\t').nth(3).unwrap());
    let php = String::from_utf8(php).unwrap();
    let contents = |feed: &str| -> Vec<String> {
        let parts = feed.split("<content:encoded>").skip(1);
        let ends = parts.map(|part| part.split("</content:encoded>").next().unwrap().to_string());
        ends.collect()
    };
    assert_eq!(contents(&php).len(), 5);
    assert_eq!(contents(&ours), contents(&php));
}

/// Core's head and footer for a classic theme without a `theme.json`:
/// Twenty Twenty-One's without its own callbacks, with its supports.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_s_head_and_footer_print_as_php() {
    let golden = include_str!("../../../tests/golden/classic-head-twentytwentyone.tsv");
    heads_print_as_php(golden, (None, &TT1_SUPPORTS), None, 68).await;
}

/// Twenty Twenty-One's custom background, which its head prints as a style
/// element of the mods and its defaults (`reference/classic-head/golden.sh`,
/// each state of `reference/classic-head/background`).
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_s_custom_background_prints_as_php() {
    let golden = include_str!("../../../tests/golden/classic-head-twentytwentyone-background.tsv");
    let states = [
        include_str!("../../../../../reference/classic-head/background/1.sql"),
        include_str!("../../../../../reference/classic-head/background/2.sql"),
        include_str!("../../../../../reference/classic-head/background/3.sql"),
        include_str!("../../../../../reference/classic-head/background/4.sql"),
        include_str!("../../../../../reference/classic-head/background/5.sql"),
        include_str!("../../../../../reference/classic-head/background/6.sql"),
    ];
    let mut supports = TT1_SUPPORTS.to_vec();
    supports.push(("custom-background", r#"{"default-color":"d1e4dd"}"#));
    let mut printed = String::new();
    for (state, sql) in states.iter().enumerate() {
        let own = format!("page\t_head=background{}&", state + 1);
        let only: String = golden
            .lines()
            .filter(|line| line.starts_with(&own))
            .map(|line| format!("{line}\n"))
            .collect();
        heads_over(&only, sql, (None, &supports), (None, 2)).await;
        printed.push_str(&only);
    }
    // PHP printed a style element on both pages of each state.
    let styled = printed.lines().filter(|line| {
        let hex = line.rsplit('\t').next().unwrap();
        let page = String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
        page.contains("<style id=\"custom-background-css\">")
    });
    assert_eq!(styled.count(), 12);
}

/// The head's background style: a theme's own `wp-head-callback` prints none
/// of core's. A pattern the theme's URIs cannot fill leaves the page unserved.
#[tokio::test(flavor = "multi_thread")]
async fn the_head_s_background_style_is_served_as_far_as_ported() {
    let fixture = hyscribe_testkit::fixture_database();
    let stored = "a%3A1%3A%7Bs%3A16%3A%22background_color%22%3Bs%3A6%3A%22ff0000%22%3B%7D";
    let tinted = format!("theme_mods_t={stored}&template=t&stylesheet=t");
    let tinted = site_on(&fixture, &tinted).await;
    let stored = "a%3A1%3A%7Bs%3A16%3A%22background_color%22%3Bs%3A3%3A%22a%3Cb%22%3B%7D";
    let opened = format!("theme_mods_t={stored}&template=t&stylesheet=t");
    let opened = site_on(&fixture, &opened).await;
    let legacy = "current_theme=Hello&mods_Hello=x&template=t&stylesheet=t";
    let legacy = site_on(&fixture, legacy).await;
    let bare = site_on(&fixture, "template=t&stylesheet=t").await;
    let (request, _, _) = page_of(&tinted, "/").await.unwrap();
    let print = ThemeCall::Print("wp_head".into(), Vec::new());
    let head = |site: &Arc<Site>, support: Vec<(&str, Value)>| {
        let theme = Theme::default();
        for (name, value) in support {
            let call =
                ThemeCall::AddSupport("custom-background".into(), vec![array(&[(name, value)])]);
            assert_eq!(theme.answer(&call), Ok(Value::Null));
        }
        let probe = Theme::default();
        let global =
            hyscribe_render::theme::classic_global_styles((None, None), None, &|_: &str| {
                probe.theme_support("")
            });
        theme.begin(
            (site, &request),
            &hello_files(),
            (&untitled(), Some(Arc::new(global))),
        );
        theme.answer(&print)
    };
    let printed = |answer: Result<Value, String>| match answer {
        Ok(Value::String(head)) => String::from_utf8_lossy(&head).contains("custom-background-css"),
        other => panic!("{other:?}"),
    };
    tokio::task::block_in_place(|| {
        let plain = vec![("default-color", text("d1e4dd"))];
        assert!(printed(head(&tinted, plain.clone())));
        let own = vec![("wp-head-callback", text("own_background"))];
        assert!(!printed(head(&tinted, own)));
        let core = vec![("wp-head-callback", text("_custom_background_cb"))];
        assert!(printed(head(&tinted, core)));
        assert!(!printed(head(&legacy, plain.clone())));
        // A color that would open a tag, which the preview refuses as well.
        assert_eq!(head(&opened, plain.clone()), Err(UNSERVED.into()));
        let theme = Theme::default();
        let support = vec![array(&plain)];
        let support = ThemeCall::AddSupport("custom-background".into(), support);
        assert_eq!(theme.answer(&support), Ok(Value::Null));
        let handle = tokio::runtime::Handle::current();
        let reads = crate::reads::Reads::new(&opened, handle);
        let page = (&opened, &request, &reads);
        let preview = theme.preview_widget(page, None, (b"search", None));
        assert_eq!(preview, Err(UNSERVED.into()));
        // The mod is a theme's that supports the background.
        for (support, shown) in [("title-tag", false), ("custom-background", true)] {
            let theme = Theme::default();
            let support = ThemeCall::AddSupport(support.into(), Vec::new());
            assert_eq!(theme.answer(&support), Ok(Value::Null));
            let handle = tokio::runtime::Handle::current();
            let reads = crate::reads::Reads::new(&tinted, handle);
            let page = (&tinted, &request, &reads);
            let preview = theme.preview_widget(page, None, (b"search", None));
            let preview = String::from_utf8(preview.unwrap()).unwrap();
            assert_eq!(preview.contains("custom-background"), shown, "{preview}");
        }
        let pattern = vec![("default-color", text("%3$s"))];
        assert_eq!(head(&bare, pattern.clone()), Err(UNSERVED.into()));
        // The footer has no background to work out.
        let theme = Theme::default();
        let support = ThemeCall::AddSupport("custom-background".into(), vec![array(&pattern)]);
        assert_eq!(theme.answer(&support), Ok(Value::Null));
        let global = Arc::new(hyscribe_render::theme::classic_global_styles(
            (None, None),
            None,
            &|_: &str| Value::Bool(false),
        ));
        theme.begin(
            (&bare, &request),
            &hello_files(),
            (&untitled(), Some(global)),
        );
        let footer = ThemeCall::Print("wp_footer".into(), Vec::new());
        assert!(theme.answer(&footer).is_ok());
    });
}

/// A classic theme's Additional CSS prints in a style tag at the end of the
/// head, as PHP prints it (`reference/custom-css/classic-golden.sh`), over
/// the `custom_css` posts of `reference/pages/custom-css.sql`: found by the
/// theme mod, stale, `-1`, none by the lookup, text that would close the
/// tag, comment openers and quotes, a draft, `0` and whitespace.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_additional_css_prints_as_php() {
    let golden = include_str!("../../../tests/golden/classic-css-twentytwentyone.tsv");
    let content = include_str!("../../../../../reference/pages/custom-css.sql");
    heads_over(golden, content, (None, &TT1_SUPPORTS), (None, 20)).await;
}

/// What the test extension's plugin does in `wp_enqueue_scripts` while its
/// `ext_hooks` is `modules`: script modules registered and enqueued, and a
/// classic script naming some of them.
struct ModulesPort(Arc<Theme>);

impl hyscribe_model::hooks::Dispatch for ModulesPort {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_enqueue_scripts"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        _: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut printed = core(Some(10));
        let theme = &self.0;
        let module = |id: &str, src: &str, deps: &[(&str, bool)], version: Option<&str>| {
            hyscribe_ext::ScriptModule {
                id: id.into(),
                src: src.into(),
                deps: deps
                    .iter()
                    .map(|(dep, lazy)| ((*dep).into(), *lazy))
                    .collect(),
                version: version.map(Into::into),
                in_footer: false,
                fetchpriority: "auto".into(),
            }
        };
        let register = |module: &hyscribe_ext::ScriptModule| {
            theme.register_module("hyscribe-test", module).unwrap();
        };
        register(&module("ext/base", "js/base.js", &[], Some("1.0")));
        register(&module("ext/base", "js/other.js", &[], Some("9.0")));
        let deps = [
            ("ext/base", false),
            ("ext/lazy", true),
            ("@wordpress/interactivity", false),
        ];
        register(&hyscribe_ext::ScriptModule {
            fetchpriority: "high".into(),
            ..module("ext/view", "js/view.js", &deps, Some("2.0"))
        });
        register(&module("ext/lazy", "js/lazy.js", &[], None));
        register(&module("ext/bare", "js/bare.js", &[], Some("")));
        register(&hyscribe_ext::ScriptModule {
            in_footer: true,
            fetchpriority: "low".into(),
            ..module(
                "ext/footer",
                "js/footer.js",
                &[("ext/bare", false)],
                Some("3.0"),
            )
        });
        register(&module(
            "ext/broken",
            "js/broken.js",
            &[("ext/nowhere", false)],
            None,
        ));
        register(&module("ext/alias", "", &[], None));
        let classic = Asset {
            kind: AssetKind::Script,
            handle: "ext-classic".into(),
            src: "js/classic.js".into(),
            deps: Vec::new(),
            version: Some("1.0".into()),
            placement: String::new(),
        };
        theme.register_asset("hyscribe-test", &classic).unwrap();
        let wanted = r#"["ext/lazy",{"id":"ext/bare"},"ext/missing",7]"#;
        let data = ("module_dependencies", wanted);
        theme
            .add_data(AssetKind::Script, "ext-classic", data)
            .unwrap();
        theme.enqueue(AssetKind::Script, "ext-classic").unwrap();
        for id in [
            "ext/view",
            "ext/footer",
            "ext/broken",
            "ext/alias",
            "ext/unknown",
            "@wordpress/a11y",
        ] {
            theme.enqueue_module(id).unwrap();
        }
        printed.extend(core(None));
        printed
    }
}

/// A classic theme's head and footer print the extension's script modules,
/// their import map, preloads and the classic script that names some, as PHP
/// prints them (`reference/classic-head/golden.sh twentytwentyone core
/// modules`): Twenty Twenty-One's core output with the plugin's modules.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_footer_prints_the_extension_s_modules_as_php() {
    let golden = include_str!("../../../tests/golden/classic-head-twentytwentyone-modules.tsv");
    let port = |theme: Arc<Theme>| -> Arc<dyn hyscribe_model::hooks::Dispatch> {
        Arc::new(ModulesPort(theme))
    };
    heads_print_as_php(golden, (None, &TT1_SUPPORTS), Some(port), 5).await;
}

/// The toolbar of a classic theme's pages as each role logged in sees it,
/// `reference/classic-toolbar/golden.sh`: Twenty Twenty-One's core head and
/// footer, with and without a `wp_body_open()` in the template, and with
/// its menus and footer sidebar as its setup registers them.
#[tokio::test(flavor = "multi_thread")]
async fn twenty_twenty_one_s_toolbar_prints_as_php() {
    let golden = include_str!("../../../tests/golden/classic-toolbar-twentytwentyone.tsv");
    // Its custom background, whose arguments the toolbar does not read, and
    // the embeds its body class names.
    let background = ThemeCall::AddSupport("custom-background".into(), vec![array(&[])]);
    let embeds = ThemeCall::AddSupport("responsive-embeds".into(), Vec::new());
    let calls = [tt1_setup().calls, vec![background, embeds]].concat();
    toolbars_print_as_php(golden, (None, &TT1_SUPPORTS), calls, 320).await;
}

/// The same for Hello Elementor, which registers menus and no sidebar.
#[tokio::test(flavor = "multi_thread")]
async fn hello_s_toolbar_prints_as_php() {
    let golden = include_str!("../../../tests/golden/classic-toolbar-hello-elementor.tsv");
    let supports = HELLO_SUPPORTS.map(|feature| (feature, ""));
    let calls = hello_setup().calls;
    toolbars_print_as_php(golden, (Some(HELLO_THEME_JSON), &supports), calls, 160).await;
}

/// The user a golden's role logs in as, in `reference/rest/users.sql`.
fn user_of(role: &str) -> u64 {
    match role {
        "administrator" => 1,
        "editor" => 701,
        "author" => 702,
        "contributor" => 703,
        _ => 704,
    }
}

/// A classic theme's pages as `golden` has PHP print them for each role
/// with the toolbar on: the head, the body's start when the template calls
/// `wp_body_open()`, and the footer. `setup` is what the theme registers.
async fn toolbars_print_as_php(
    golden: &str,
    (json, supports): (Option<&'static [u8]>, &[(&'static str, &'static str)]),
    setup: Vec<ThemeCall>,
    lines: usize,
) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = crate::tests::private_views::database().await;
    crate::tests::private_views::execute(
        &db,
        include_str!("../../../../../reference/admin-bar/front.sql"),
    )
    .await;
    let dir = tempfile::tempdir().unwrap();
    let mut sites: HashMap<String, Arc<Site>> = HashMap::new();
    let mut viewers = HashMap::new();
    let (mut failures, mut pages) = (Vec::new(), 0);
    // PHP's pages, when recorded here, to show where ours differ.
    let kept = format!(
        "../../target/pages/{}",
        golden_name(golden).unwrap_or_default()
    );
    let raw = std::fs::read_to_string(kept).unwrap_or_default();
    for (at, line) in golden.lines().enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let (role, options) = (fields[0], fields[1]);
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[2])).unwrap();
        let site = match sites.get(options) {
            Some(site) => site.clone(),
            None => {
                let site = crate::tests::private_views::site(&db, dir.path(), options).await;
                sites.insert(options.into(), site.clone());
                site
            }
        };
        let viewer = match viewers.get(&(options, role)) {
            Some(viewer) => Option::clone(viewer),
            None => {
                let viewer = crate::viewer::of_user(&site, user_of(role)).await;
                viewers.insert((options, role), viewer.clone());
                viewer
            }
        };
        assert!(viewer.as_ref().is_some_and(|viewer| viewer.toolbar));
        let Some((request, _, title)) = page_as(&site, &path, viewer.as_ref()).await else {
            failures.push(format!("{role} {options} {path}: no page"));
            continue;
        };
        let mut calls: Vec<ThemeCall> = supports
            .iter()
            .map(|(feature, json)| {
                let args = hyscribe_phpser::json_decode(json.as_bytes());
                ThemeCall::AddSupport((*feature).into(), args.into_iter().collect())
            })
            .collect();
        calls.extend(setup.iter().cloned());
        let added = options.split('&').find_map(|o| o.strip_prefix("_support="));
        for feature in added.iter().flat_map(|added| added.split(',')) {
            calls.push(ThemeCall::AddSupport(feature.into(), Vec::new()));
        }
        let body = options.split('&').any(|option| option == "_body=1");
        let ours = tokio::task::spawn_blocking(move || {
            let probe = Theme::default();
            for call in &calls {
                probe.answer(call).unwrap();
            }
            let support = |feature: &str| probe.theme_support(feature);
            let global =
                hyscribe_render::theme::classic_global_styles((json, None), None, &support);
            let theme = Arc::new(Theme::default());
            theme.for_site(&site);
            theme.view_as(viewer);
            for call in &calls {
                theme.answer(call).unwrap();
            }
            theme.begin(
                (&site, &request),
                &hello_files(),
                (&title, Some(Arc::new(global))),
            );
            let tag = |name: &str| told(&theme, ThemeCall::Print(name.into(), Vec::new()));
            let start = if body {
                [
                    &b"<body "[..],
                    &tag("body_class"),
                    b">\n",
                    &tag("wp_body_open"),
                ]
                .concat()
            } else {
                b"<body>\n".to_vec()
            };
            let head = tag("wp_head");
            let page = [
                &b"<head>\n"[..],
                &head,
                b"</head>\n",
                &start,
                &tag("wp_footer"),
                b"</body>\n",
            ];
            let page = theme.end(Ok(page.concat())).unwrap();
            String::from_utf8(page).unwrap()
        })
        .await
        .unwrap();
        let ours = crate::tests::toolbar::as_php(&crate::tests::as_wordpress(ours));
        if fields[3] != "200" && fields[3] != "404"
            || crate::admin::tests::sha256(&ours) != fields[4]
        {
            let php = raw.lines().nth(at).and_then(|l| l.split('\t').nth(4));
            let php = php.map(|hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap());
            let differ = php.map(|php| crate::tests::first_difference(&php, &ours));
            failures.push(format!("{role} {options} {path}: {differ:?}"));
        }
        pages += 1;
    }
    assert_eq!(pages, lines);
    assert!(
        failures.is_empty(),
        "{}",
        failures
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The file `reference/classic-toolbar/golden.sh` keeps PHP's pages in, by
/// the theme of the golden's first line.
fn golden_name(golden: &str) -> Option<String> {
    let options = golden.lines().next()?.split('\t').nth(1)?;
    let slug = options
        .split('&')
        .find_map(|o| o.strip_prefix("template="))?;
    Some(format!("classic-toolbar-{slug}.tsv"))
}

/// The features Twenty Twenty-One adds in `after_setup_theme` that its
/// head reads, with their arguments as JSON.
const TT1_SUPPORTS: [(&str, &str); 11] = [
    ("automatic-feed-links", ""),
    ("title-tag", ""),
    ("post-thumbnails", ""),
    ("wp-block-styles", ""),
    (
        "editor-font-sizes",
        r#"[{"name":"Extra small","shortName":"XS","size":16,"slug":"extra-small"},{"name":"Small","shortName":"S","size":18,"slug":"small"},{"name":"Normal","shortName":"M","size":20,"slug":"normal"},{"name":"Large","shortName":"L","size":24,"slug":"large"},{"name":"Extra large","shortName":"XL","size":40,"slug":"extra-large"},{"name":"Huge","shortName":"XXL","size":96,"slug":"huge"},{"name":"Gigantic","shortName":"XXXL","size":144,"slug":"gigantic"}]"#,
    ),
    (
        "editor-color-palette",
        r##"[{"name":"Black","slug":"black","color":"#000000"},{"name":"Dark gray","slug":"dark-gray","color":"#28303D"},{"name":"Gray","slug":"gray","color":"#39414D"},{"name":"Green","slug":"green","color":"#D1E4DD"},{"name":"Blue","slug":"blue","color":"#D1DFE4"},{"name":"Purple","slug":"purple","color":"#D1D1E4"},{"name":"Red","slug":"red","color":"#E4D1D1"},{"name":"Orange","slug":"orange","color":"#E4DAD1"},{"name":"Yellow","slug":"yellow","color":"#EEEADD"},{"name":"White","slug":"white","color":"#FFFFFF"}]"##,
    ),
    (
        "editor-gradient-presets",
        r##"[{"gradient":"linear-gradient(160deg, #D1D1E4 0%, #EEEADD 100%)","slug":"purple-to-yellow"},{"gradient":"linear-gradient(160deg, #EEEADD 0%, #D1D1E4 100%)","slug":"yellow-to-purple"},{"gradient":"linear-gradient(160deg, #D1E4DD 0%, #EEEADD 100%)","slug":"green-to-yellow"},{"gradient":"linear-gradient(160deg, #EEEADD 0%, #D1E4DD 100%)","slug":"yellow-to-green"},{"gradient":"linear-gradient(160deg, #E4D1D1 0%, #EEEADD 100%)","slug":"red-to-yellow"},{"gradient":"linear-gradient(160deg, #EEEADD 0%, #E4D1D1 100%)","slug":"yellow-to-red"},{"gradient":"linear-gradient(160deg, #D1D1E4 0%, #E4D1D1 100%)","slug":"purple-to-red"},{"gradient":"linear-gradient(160deg, #E4D1D1 0%, #D1D1E4 100%)","slug":"red-to-purple"}]"##,
    ),
    ("custom-line-height", ""),
    ("link-color", ""),
    ("custom-spacing", ""),
    ("custom-units", ""),
];

/// A port standing in for a theme's callbacks over its page.
type Port = fn(Arc<Theme>) -> Arc<dyn hyscribe_model::hooks::Dispatch>;

/// A theme's head and footer print as `golden` has PHP print them on each
/// of its `pages`; `supports` carry their arguments as JSON.
async fn heads_print_as_php(
    golden: &str,
    (json, supports): (Option<&'static [u8]>, &[(&'static str, &'static str)]),
    port: Option<Port>,
    pages_reached: usize,
) {
    let content = include_str!("../../../../../reference/classic-head/content.sql");
    heads_over(golden, content, (json, supports), (port, pages_reached)).await;
}

/// A package's theme that registers no block styles, in the place of the
/// built in one's.
fn bare_package() -> hyscribe_render::theme::Theme {
    use hyscribe_render::theme::{Package, classic_global_styles, packaged};
    let global = classic_global_styles((None, None), None, &|_| Value::Bool(false));
    packaged(Package {
        slug: "bare".into(),
        template: "bare".into(),
        style: String::new(),
        global: Arc::new(global),
        features: Vec::new(),
        formats: Vec::new(),
        templates: Vec::new(),
        variations: Box::new(Default::default),
        parts: Box::new(Default::default),
        registers: Registers::default(),
    })
}

/// The same over the posts `content` adds, a golden's `_blocks=1` pages
/// printing the posts' content between the head and the footer.
async fn heads_over(
    golden: &str,
    content: &str,
    (json, supports): (Option<&'static [u8]>, &[(&'static str, &'static str)]),
    (port, pages_reached): (Option<Port>, usize),
) {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = content_db(content).await;
    let mut calls: Vec<ThemeCall> = supports
        .iter()
        .map(|(feature, json)| {
            let args = hyscribe_phpser::json_decode(json.as_bytes())
                .into_iter()
                .collect();
            ThemeCall::AddSupport((*feature).into(), args)
        })
        .collect();
    // Twenty Twenty-One's footer sidebar.
    let footer = [
        ("name", "Footer"),
        ("id", "sidebar-1"),
        (
            "before_widget",
            r#"<section id="%1$s" class="widget %2$s">"#,
        ),
        ("after_widget", "</section>"),
        ("before_title", r#"<h2 class="widget-title">"#),
        ("after_title", "</h2>"),
    ];
    let footer = footer.map(|(name, value)| (name, text(value)));
    calls.push(ThemeCall::Sidebar(array(&footer)));
    let probe = Theme::default();
    for call in &calls {
        probe.answer(call).unwrap();
    }
    let support = |feature: &str| probe.theme_support(feature);
    let global = Arc::new(hyscribe_render::theme::classic_global_styles(
        (json, None),
        None,
        &support,
    ));
    let mut sites: HashMap<String, Arc<Site>> = HashMap::new();
    let (mut failures, mut pages) = (Vec::new(), 0);
    for line in golden.lines() {
        let fields: Vec<&str> = line.strip_prefix("page\t").unwrap().split('\t').collect();
        let path = String::from_utf8(hyscribe_testkit::unhex(fields[1])).unwrap();
        if !["200", "404"].contains(&fields[2]) || path.contains("author=") {
            continue;
        }
        let site = match sites.get(fields[0]) {
            Some(site) => site.clone(),
            None => {
                let own = [
                    "_head=content",
                    "_blocks=1",
                    "_head=background",
                    "_css=1",
                    "_print=",
                ];
                let config = if own.iter().any(|own| fields[0].starts_with(own)) {
                    content.clone()
                } else {
                    hyscribe_testkit::fixture_database()
                };
                let mut site = site_on(&config, fields[0]).await;
                Arc::get_mut(&mut site).unwrap().theme = Arc::new(bare_package());
                sites.insert(fields[0].into(), site.clone());
                site
            }
        };
        let Some((request, _, title)) = page_of(&site, &path).await else {
            continue;
        };
        let (calls, global) = (calls.clone(), global.clone());
        // What the template prints of each post, `blocks.php` and `print.php`.
        let prints = match fields[0].split('&').next() {
            Some("_blocks=1" | "_print=content") => "the_content",
            Some("_print=excerpt") => "the_excerpt",
            Some("_print=filter") => "filter",
            Some("_print=sidebar") => "sidebar",
            _ => "",
        };
        let ours = tokio::task::spawn_blocking(move || {
            let theme = Arc::new(Theme::default());
            theme.for_site(&site);
            theme.read_from(&site);
            for call in &calls {
                theme.answer(call).unwrap();
            }
            theme.begin((&site, &request), &hello_files(), (&title, Some(global)));
            let page = || {
                let tag = |name: &str| told(&theme, ThemeCall::Print(name.into(), Vec::new()));
                let head = tag("wp_head");
                let mut content = Vec::new();
                if prints == "sidebar" {
                    content = told(&theme, print("dynamic_sidebar", &["sidebar-1"]));
                }
                while ["the_content", "the_excerpt", "filter"].contains(&prints)
                    && theme.answer(&ThemeCall::HavePosts) == Ok(Value::Bool(true))
                {
                    theme.answer(&ThemeCall::ThePost).unwrap();
                    content.extend(match prints {
                        // `apply_filters( 'the_content', get_the_content() )`.
                        "filter" => {
                            let id = told(&theme, get("get_the_ID", &[]));
                            let id = String::from_utf8(id).unwrap().parse().unwrap();
                            theme.the_content(id).unwrap().unwrap()
                        }
                        _ => tag(prints),
                    });
                }
                [
                    &b"<head>\n"[..],
                    &head,
                    b"</head>\n<body>\n",
                    &content,
                    &tag("wp_footer"),
                    b"</body>\n",
                ]
                .concat()
            };
            let page = match port {
                Some(port) => hyscribe_model::hooks::scoped(&port(theme.clone()), page),
                None => page(),
            };
            String::from_utf8(theme.end(Ok(page)).unwrap()).unwrap()
        })
        .await
        .unwrap();
        let php = String::from_utf8(hyscribe_testkit::unhex(fields[3])).unwrap();
        let php = crate::tests::as_hyscribe(php);
        if php != ours {
            failures.push(format!(
                "{} {path}:\n{}",
                fields[0],
                crate::tests::first_difference(&php, &ours)
            ));
        }
        pages += 1;
    }
    assert_eq!(pages, pages_reached);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A style the head printed is done: `wp_print_styles( $handles )` prints
/// it no more, and a style the head did not print is its own.
#[tokio::test(flavor = "multi_thread")]
async fn wp_print_styles_leaves_out_what_the_head_printed() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        for handle in ["a", "b"] {
            let style = Asset {
                kind: AssetKind::Style,
                handle: handle.into(),
                src: format!("{handle}.css"),
                deps: Vec::new(),
                version: None,
                placement: String::new(),
            };
            theme.register_asset("a-plugin", &style).unwrap();
        }
        let global = hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        );
        theme.begin(
            (&site, &request),
            &[],
            (&untitled(), Some(Arc::new(global))),
        );
        theme.enqueue(AssetKind::Style, "a").unwrap();
        let head = ThemeCall::Print("wp_head".into(), Vec::new());
        let Ok(Value::String(printed)) = theme.answer(&head) else {
            panic!("no head");
        };
        assert!(String::from_utf8(printed).unwrap().contains("a.css"));
        let print = |handle: &str| {
            let call = ThemeCall::Print("wp_print_styles".into(), vec![text(handle)]);
            let Ok(Value::String(printed)) = theme.answer(&call) else {
                panic!("not printed");
            };
            String::from_utf8(printed).unwrap()
        };
        assert_eq!(print("a"), "");
        assert!(print("b").contains("b.css"));
    })
    .await
    .unwrap();
}

/// A stylesheet for every medium is registered, and one with no
/// dependencies served, from the folder of the extension that registered
/// it; a handle no one registered prints nothing, as in PHP.
#[tokio::test(flavor = "multi_thread")]
async fn styles_are_served_as_far_as_ported() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let style = |handle: &str| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: "a.css".into(),
            deps: Vec::new(),
            version: None,
            placement: String::new(),
        };
        let head = ThemeCall::Print("wp_head".into(), Vec::new());
        assert_eq!(theme.answer(&head), Err(NO_PAGE.into()));
        let needs = Asset {
            deps: vec!["nobody".into()],
            ..style("d")
        };
        theme.register_asset("x", &needs).unwrap();
        theme.register_asset("a-plugin", &style("a")).unwrap();
        // A handle registered again keeps its first registration.
        let again = Asset {
            src: "b.css".into(),
            ..style("a")
        };
        theme.register_asset("b-plugin", &again).unwrap();
        let kept = lock(&theme.0).assets.clone();
        assert_eq!(kept.iter().filter(|(_, a)| a.handle == "a").count(), 1);
        assert_eq!(
            kept.iter().find(|(_, a)| a.handle == "a").unwrap().0,
            "a-plugin"
        );
        assert!(theme.styles().is_empty());
        theme.begin((&site, &request), &[], (&untitled(), None));
        // Without the theme's `theme.json`, its head is not served.
        assert_eq!(theme.answer(&head), Err(UNSERVED.into()));
        let global = hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        );
        theme.begin(
            (&site, &request),
            &[],
            (&untitled(), Some(Arc::new(global))),
        );
        theme.enqueue(AssetKind::Style, "a").unwrap();
        theme.enqueue(AssetKind::Style, "unknown").unwrap();
        // One that needs what no extension registered is left out, as in PHP.
        assert_eq!(theme.enqueue(AssetKind::Style, "d"), Ok(()));
        let Ok(Value::String(printed)) = theme.answer(&head) else {
            panic!("no head");
        };
        let printed = String::from_utf8(printed).unwrap();
        let href = "href='http://127.0.0.1:8081/wp-content/plugins/a-plugin/a.css?ver=7.2'";
        assert!(printed.contains(href), "{printed}");
        assert!(!printed.contains("unknown") && !printed.contains("d.css"));
        // Core's styles the head enqueued are not the extensions'.
        let handles: Vec<String> = theme.styles().into_iter().map(|link| link.handle).collect();
        assert_eq!(handles, ["a"]);
        // The title tag as the theme supports it, and no feed links.
        assert!(!printed.contains("<title>"));
        let support = ThemeCall::AddSupport("title-tag".into(), Vec::new());
        theme.answer(&support).unwrap();
        let Ok(Value::String(printed)) = theme.answer(&head) else {
            panic!("no head");
        };
        let printed = String::from_utf8(printed).unwrap();
        assert!(printed.contains("<title></title>") && !printed.contains("application/rss+xml"));
        // `wp_head()` takes no arguments, and a page that ended is gone.
        let given = ThemeCall::Print("wp_head".into(), vec![Value::Int(1)]);
        assert_eq!(theme.answer(&given), Err(UNSERVED.into()));
        assert!(theme.end(Ok(Vec::new())).is_ok());
        assert_eq!(theme.end(Ok(b"x".to_vec())).unwrap(), b"x");
    })
    .await
    .unwrap();
}

/// PHP's stylesheets with `wp_add_inline_style()`'s code,
/// `reference/inline-styles/golden.php`.
const INLINE: &str = include_str!("../../../tests/golden/inline-styles.tsv");

/// An extension's style prints the inline code added to it as
/// `wp_print_styles()` prints it, its `<style>` tags taken out, empty code
/// and `0` left out, code added before it was enqueued or after; inline
/// styles no extension registered are not served.
#[tokio::test(flavor = "multi_thread")]
async fn inline_styles_print_as_php_prints_them() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let global = Arc::new(hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        ));
        let mut cases = 0;
        for line in INLINE.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let &[name, codes, php] = fields.as_slice() else {
                panic!("{line}");
            };
            let codes = String::from_utf8(hyscribe_testkit::unhex(codes)).unwrap();
            let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
            let handle = format!("ext-{name}");
            let theme = Theme::default();
            let style = Asset {
                kind: AssetKind::Style,
                handle: handle.clone(),
                src: "a.css".into(),
                deps: Vec::new(),
                version: Some("1.0".into()),
                placement: "all".into(),
            };
            theme.register_asset("hyscribe-test", &style).unwrap();
            let mut codes = codes.split('\u{1f}');
            let first = codes.next().unwrap();
            theme
                .add_inline(AssetKind::Style, &handle, (first, false))
                .unwrap();
            theme.begin((&site, &request), &[], (&untitled(), Some(global.clone())));
            theme.enqueue(AssetKind::Style, &handle).unwrap();
            for code in codes {
                theme
                    .add_inline(AssetKind::Style, &handle, (code, false))
                    .unwrap();
            }
            let head = ThemeCall::Print("wp_head".into(), Vec::new());
            let Ok(Value::String(printed)) = theme.answer(&head) else {
                panic!("no head");
            };
            let printed = String::from_utf8(printed).unwrap();
            assert!(printed.contains(&php), "{name}: {printed}");
            let inline = format!("{handle}-inline-css");
            assert_eq!(printed.contains(&inline), php.contains(&inline), "{name}");
            cases += 1;
        }
        assert_eq!(cases, 11);
        let theme = Theme::default();
        let unserved = Err(UNSERVED.to_string());
        assert_eq!(
            theme.add_inline(AssetKind::Style, "nobody", ("a{}", false)),
            unserved
        );
    })
    .await
    .unwrap();
}

/// `wp_print_styles( $handles )` as PHP prints it, calls one after another,
/// `reference/inline-styles/print-golden.php`.
const PRINT: &str = include_str!("../../../tests/golden/style-print.tsv");

/// A template's `wp_print_styles( $handles )` prints the styles it names and
/// what they need once, where it is called, and the head does not print
/// them again.
#[tokio::test(flavor = "multi_thread")]
async fn wp_print_styles_with_handles_prints_as_php_prints_them() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let mut cases = 0;
        for line in PRINT.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let &[name, registered, calls, php] = fields.as_slice() else {
                panic!("{line}");
            };
            let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
            let theme = Theme::default();
            for item in registered.split(';') {
                let mut parts = item.splitn(3, '=');
                let (handle, deps) = (parts.next().unwrap(), parts.next().unwrap());
                let deps = deps.split(',').filter(|dep| !dep.is_empty());
                let style = Asset {
                    kind: AssetKind::Style,
                    handle: handle.into(),
                    src: parts.next().map_or(format!("{handle}.css"), String::from),
                    deps: deps.map(String::from).collect(),
                    version: Some("1.0".into()),
                    placement: "all".into(),
                };
                if style.src.starts_with("https://") {
                    let remote = theme.register_remote_asset("hyscribe-test", &style, true, false);
                    remote.unwrap();
                } else {
                    theme.register_asset("hyscribe-test", &style).unwrap();
                }
            }
            theme.begin((&site, &request), &[], (&untitled(), None));
            let mut printed = Vec::new();
            for call in calls.split(';') {
                let list: Vec<&str> = call.split(',').collect();
                let arg = match list.as_slice() {
                    [one] => Value::String(one.as_bytes().to_vec()),
                    many => Value::Array(
                        many.iter()
                            .zip(0..)
                            .map(|(handle, i)| {
                                (Key::Int(i), Value::String(handle.as_bytes().to_vec()))
                            })
                            .collect(),
                    ),
                };
                let Ok(Value::String(text)) =
                    theme.answer(&ThemeCall::Print("wp_print_styles".into(), vec![arg]))
                else {
                    panic!("{name}");
                };
                printed.push(String::from_utf8(text).unwrap());
            }
            assert_eq!(printed.join("\u{1f}"), php, "{name}");
            cases += 1;
        }
        assert_eq!(cases, 7);
        // The head leaves a printed style out, and nothing is printed for no
        // handles.
        let theme = Theme::default();
        let style = Asset {
            kind: AssetKind::Style,
            handle: "a".into(),
            src: "a.css".into(),
            deps: Vec::new(),
            version: None,
            placement: "all".into(),
        };
        theme.register_asset("hyscribe-test", &style).unwrap();
        theme.begin((&site, &request), &[], (&untitled(), None));
        theme.enqueue(AssetKind::Style, "a").unwrap();
        let print = ThemeCall::Print("wp_print_styles".into(), vec![text("a")]);
        assert!(matches!(theme.answer(&print), Ok(Value::String(t)) if !t.is_empty()));
        theme.enqueue(AssetKind::Style, "a").unwrap();
        assert!(theme.styles().is_empty());
        let none = ThemeCall::Print("wp_print_styles".into(), Vec::new());
        assert_eq!(theme.answer(&none), Err(UNSERVED.to_string()));
    })
    .await
    .unwrap();
}

/// Styles enqueued while a block theme's template renders are handed to it in
/// order and not to the head; one dequeued, printed already or enqueued by a
/// block that renders nothing is out of the queue until it is enqueued again.
#[tokio::test(flavor = "multi_thread")]
async fn styles_of_a_template_go_to_its_queue() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        for (handle, deps) in [("base", vec![]), ("a", vec!["base"]), ("b", vec![])] {
            let style = Asset {
                kind: AssetKind::Style,
                handle: handle.into(),
                src: format!("{handle}.css"),
                deps: deps.into_iter().map(String::from).collect(),
                version: None,
                placement: "all".into(),
            };
            theme.register_asset("hyscribe-test", &style).unwrap();
        }
        theme.begin((&site, &request), &[], (&untitled(), None));
        let mut reads = crate::reads::Reads::new(&site, tokio::runtime::Handle::current());
        reads.with_theme(&theme);
        let page: &dyn hyscribe_render::site::Site = &reads;
        let enqueue = |handle| theme.enqueue(AssetKind::Style, handle).unwrap();
        let queued = |handle: &str| {
            let is = AssetCall::Is(AssetKind::Style, handle.into(), "enqueued".into());
            theme.asset_call(&is) == Ok(Value::Bool(true))
        };
        enqueue("b");
        assert!(page.rendered_styles().is_empty());
        page.template_phase(true);
        for handle in ["a", "missing", "b"] {
            enqueue(handle);
        }
        assert_eq!(page.rendered_styles(), ["a", "b"]);
        assert!(page.rendered_styles().is_empty());
        let links = |links: Vec<Link>| {
            links
                .into_iter()
                .map(|link| link.handle)
                .collect::<Vec<_>>()
        };
        assert_eq!(links(theme.styles()), ["b"]);
        assert!(queued("a") && queued("base"));
        page.dequeue_rendered(&["a".into()]);
        assert!(!queued("a") && !queued("base") && queued("b"));
        assert!(!page.style_gone("a"));
        enqueue("a");
        page.template_phase(false);
        assert!(page.rendered_styles().is_empty());
        let dequeue = |handle: &str| {
            let gone = AssetCall::Dequeue(AssetKind::Style, handle.into());
            theme.asset_call(&gone).unwrap();
        };
        dequeue("a");
        dequeue("wp-block-heading");
        assert!(page.style_gone("a") && !page.style_gone("b"));
        // Core's own styles are not the extensions' to take out.
        assert!(!page.style_gone("wp-block-heading"));
        enqueue("a");
        assert!(!page.style_gone("a"));
        assert_eq!(links(theme.styles_of("a")), ["base", "a"]);
        let print = ThemeCall::Print("wp_print_styles".into(), vec![text("base")]);
        theme.answer(&print).unwrap();
        assert!(page.style_gone("base") && !page.style_gone("a"));
        assert_eq!(links(theme.styles_of("a")), ["a"]);
    })
    .await
    .unwrap();
}

/// PHP's stylesheets for a medium, and with `rtl` and `suffix` data on a
/// left to right site, `reference/inline-styles/media-golden.php`.
const MEDIA: &str = include_str!("../../../tests/golden/style-media.tsv");

/// An extension's stylesheet prints for the medium it names, and its `rtl`
/// and `suffix` data change nothing on a left to right site, as in PHP.
#[tokio::test(flavor = "multi_thread")]
async fn style_media_and_rtl_print_as_php_prints_them() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let global = Arc::new(hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        ));
        let rows = MEDIA
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>());
        let mut cases = 0;
        for row in rows {
            let &[name, media, rtl, php] = row.as_slice() else {
                panic!("{row:?}");
            };
            let unhex = |hex: &str| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
            let handle = format!("ext-{name}");
            let theme = Theme::default();
            let style = Asset {
                kind: AssetKind::Style,
                handle: handle.clone(),
                src: "a.css".into(),
                deps: Vec::new(),
                version: Some("1.0".into()),
                placement: unhex(media),
            };
            theme.register_asset("hyscribe-test", &style).unwrap();
            if !rtl.is_empty() {
                let rtl = theme.add_data(AssetKind::Style, &handle, ("rtl", rtl));
                let suffix = theme.add_data(AssetKind::Style, &handle, ("suffix", ".min"));
                assert_eq!((rtl, suffix), (Ok(true), Ok(true)));
            }
            theme.begin((&site, &request), &[], (&untitled(), Some(global.clone())));
            theme.enqueue(AssetKind::Style, &handle).unwrap();
            let head = ThemeCall::Print("wp_head".into(), Vec::new());
            let Ok(Value::String(printed)) = theme.answer(&head) else {
                panic!("no head");
            };
            let printed = String::from_utf8(printed).unwrap();
            assert!(printed.contains(&unhex(php)), "{name}: {printed}");
            cases += 1;
        }
        assert_eq!(cases, 4);
        let theme = Theme::default();
        let data = theme.add_data(AssetKind::Style, "nobody", ("rtl", "replace"));
        assert_eq!(data, Ok(false));
        let data = theme.add_data(AssetKind::Style, "nobody", ("alt", "1"));
        assert_eq!(data, Err(UNSERVED.into()));
    })
    .await
    .unwrap();
}

/// A style given the `conditional` data prints nothing and needs nothing,
/// as `WP_Styles::add_data()` and `do_item()` have it since WordPress 6.9;
/// a style that needs it still prints, and a false value only drops what it
/// needs.
#[tokio::test(flavor = "multi_thread")]
async fn a_conditional_style_is_not_printed_and_drops_what_it_needs() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let global = Arc::new(hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        ));
        let theme = Theme::default();
        let style = |handle: &str, deps: &[&str]| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: format!("{handle}.css"),
            deps: deps.iter().map(|dep| dep.to_string()).collect(),
            version: Some("1.0".into()),
            placement: "all".into(),
        };
        for (handle, deps) in [
            ("a", &[][..]),
            ("b", &["a"][..]),
            ("c", &["a"][..]),
            ("d", &["c"][..]),
            ("e", &["a"][..]),
            ("g", &[][..]),
            ("f", &["g"][..]),
        ] {
            theme
                .register_asset("hyscribe-test", &style(handle, deps))
                .unwrap();
        }
        let conditional = |handle: &str, value: &str| {
            theme.add_data(AssetKind::Style, handle, ("conditional", value))
        };
        // The data of a handle nobody registered is refused as a miss.
        assert_eq!(conditional("nobody", "lt IE 9"), Ok(false));
        assert_eq!(conditional("b", "0"), Ok(true));
        assert_eq!(conditional("c", "lt IE 9"), Ok(true));
        assert_eq!(conditional("e", "lt IE 9"), Ok(true));
        // A later false value prints it again, its dependencies still gone.
        assert_eq!(conditional("e", ""), Ok(true));
        theme.begin((&site, &request), &[], (&untitled(), Some(global)));
        for handle in ["b", "c", "d", "e", "f"] {
            theme.enqueue(AssetKind::Style, handle).unwrap();
        }
        let head = ThemeCall::Print("wp_head".into(), Vec::new());
        let Ok(Value::String(printed)) = theme.answer(&head) else {
            panic!("no head");
        };
        let printed = String::from_utf8(printed).unwrap();
        // `b` prints with its dependencies gone, `c` not at all, `d` that
        // needed `c` and `e` that was marked false again.
        assert!(printed.contains("/b.css"), "{printed}");
        assert!(!printed.contains("/a.css"), "{printed}");
        assert!(!printed.contains("/c.css"), "{printed}");
        assert!(printed.contains("/d.css"), "{printed}");
        assert!(printed.contains("/e.css"), "{printed}");
        // A style of another handle keeps what it needs.
        assert!(printed.contains("/g.css"), "{printed}");
        assert!(printed.contains("/f.css"), "{printed}");
    })
    .await
    .unwrap();
}

/// PHP's printing of stylesheets that need others,
/// `reference/inline-styles/deps-golden.php`.
const DEPS: &str = include_str!("../../../tests/golden/style-deps.tsv");

/// A stylesheet brings the ones it needs before it, depth first and once
/// each, in the order `WP_Dependencies::all_deps()` gives, each for its own
/// medium; what no extension registered is not served.
#[tokio::test(flavor = "multi_thread")]
async fn styles_with_dependencies_print_as_php_prints_them() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let global = Arc::new(hyscribe_render::theme::classic_global_styles(
            (Some(HELLO_THEME_JSON), None),
            None,
            &no_supports,
        ));
        let mut cases = 0;
        for row in DEPS
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
        {
            let &[name, registered, queue, php] = row.as_slice() else {
                panic!("{row:?}");
            };
            let theme = Theme::default();
            for item in registered.split(';') {
                let (handle, rest) = item.split_once('=').unwrap();
                let (deps, media) = rest.split_once('@').unwrap_or((rest, ""));
                let style = Asset {
                    kind: AssetKind::Style,
                    handle: handle.into(),
                    src: format!("{handle}.css"),
                    deps: deps
                        .split(',')
                        .filter(|dep| !dep.is_empty())
                        .map(String::from)
                        .collect(),
                    version: Some("1.0".into()),
                    placement: media.into(),
                };
                theme.register_asset("hyscribe-test", &style).unwrap();
            }
            theme.begin((&site, &request), &[], (&untitled(), Some(global.clone())));
            let queued: Vec<_> = queue
                .split(',')
                .map(|handle| theme.enqueue(AssetKind::Style, handle))
                .collect();
            assert!(queued.iter().all(Result::is_ok), "{name}: {queued:?}");
            let head = ThemeCall::Print("wp_head".into(), Vec::new());
            let Ok(Value::String(printed)) = theme.answer(&head) else {
                panic!("no head");
            };
            let printed = String::from_utf8(printed).unwrap();
            let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
            assert!(printed.contains(&php), "{name}: {printed}");
            // Nothing else of the extension's is printed.
            let links = |text: &str| text.matches("id='").count();
            let theirs = printed
                .matches("/wp-content/plugins/hyscribe-test/")
                .count();
            assert_eq!(theirs, links(&php), "{name}: {printed}");
            cases += 1;
        }
        assert_eq!(cases, 14);
        // A style that needs itself, through any, is refused.
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), Some(global.clone())));
        let needs = |handle: &str, dep: &str| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: "a.css".into(),
            deps: vec![dep.into()],
            version: None,
            placement: String::new(),
        };
        theme
            .register_asset("a-plugin", &needs("c1", "c2"))
            .unwrap();
        theme
            .register_asset("a-plugin", &needs("c2", "c1"))
            .unwrap();
        assert_eq!(
            theme.enqueue(AssetKind::Style, "c1"),
            Err("c1 would need itself".into())
        );
        // A chain of many thousands is walked on the heap, not the stack.
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), Some(global.clone())));
        theme
            .register_asset("a-plugin", &needs("l0", "nobody"))
            .unwrap();
        for i in 1..30_000 {
            let style = needs(&format!("l{i}"), &format!("l{}", i - 1));
            theme.register_asset("a-plugin", &style).unwrap();
        }
        assert_eq!(theme.enqueue(AssetKind::Style, "l29999"), Ok(()));
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), Some(global)));
        let mut first = needs("l0", "x");
        first.deps.clear();
        theme.register_asset("a-plugin", &first).unwrap();
        for i in 1..30_000 {
            let style = needs(&format!("l{i}"), &format!("l{}", i - 1));
            theme.register_asset("a-plugin", &style).unwrap();
        }
        assert_eq!(theme.enqueue(AssetKind::Style, "l29999"), Ok(()));
        assert_eq!(theme.styles().len(), 30_000);
    })
    .await
    .unwrap();
}

/// The extensions' scripts print from the theme's or the plugins' folder,
/// after the core scripts the page printed itself, with what is not served.
#[tokio::test(flavor = "multi_thread")]
async fn scripts_are_taken_as_wp_scripts_takes_them() {
    let (site, request) = hello_page("/").await;
    let german = site_on(
        &hyscribe_testkit::fixture_database(),
        "template=hello-elementor&stylesheet=hello-elementor&WPLANG=de_DE",
    )
    .await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.for_site(&site);
        let script = |handle: &str, src: &str, deps: &[&str], placement: &str| Asset {
            kind: AssetKind::Script,
            handle: handle.into(),
            src: src.into(),
            deps: deps.iter().map(|dep| (*dep).into()).collect(),
            version: None,
            placement: placement.into(),
        };
        let registered = [
            ("hello-elementor", script("hello", "a.js", &[], "true")),
            ("a-plugin", script("lib", "lib.js", &["jquery"], "false")),
            ("a-plugin", script("reply", "", &["comment-reply"], "true")),
            ("a-plugin", script("c1", "c.js", &["c2"], "")),
        ];
        for (slug, asset) in &registered {
            assert_eq!(theme.register_asset(slug, asset), Ok(()));
        }
        let cycle = script("c2", "c.js", &["c1"], "");
        let refused = theme.register_asset("a-plugin", &cycle);
        assert_eq!(refused, Err("c2 would need itself".into()));
        assert_eq!(theme.enqueue(AssetKind::Script, "lib"), Ok(()));
        let data = |handle: &str, key: &str, value: &str| {
            theme.add_data(AssetKind::Script, handle, (key, value))
        };
        assert_eq!(data("hello", "strategy", "defer"), Ok(true));
        assert_eq!(data("hello", "strategy", "later"), Ok(false));
        assert_eq!(data("hello", "group", "0"), Err(UNSERVED.into()));
        assert_eq!(theme.set_script_translations("hello"), Ok(true));
        assert_eq!(theme.set_script_translations("nope"), Ok(false));
        assert_eq!(theme.set_script_translations("jquery"), Err(UNSERVED.into()));
        theme.add_inline(AssetKind::Script, "lib", ("var a;", true)).unwrap();
        let style = Asset {
            kind: AssetKind::Style,
            ..script("s", "s.css", &[], "")
        };
        theme.register_asset("a-plugin", &style).unwrap();
        theme.begin_blocks((&site, &request));
        theme.enqueue(AssetKind::Style, "s").unwrap();
        for handle in ["lib", "hello", "reply"] {
            theme.enqueue(AssetKind::Script, handle).unwrap();
        }
        let printed = |footer: bool, by_page: &[String]| {
            String::from_utf8(theme.print_scripts(footer, by_page)).unwrap()
        };
        let head = printed(false, &[]);
        let site = "http://127.0.0.1:8081";
        let lib = format!(
            "<script id=\"lib-js-before\">\nvar a;\n//# sourceURL=lib-js-before\n</script>\n<script id=\"lib-js\" src=\"{site}/wp-content/plugins/a-plugin/lib.js?ver=7.2\"></script>\n"
        );
        assert!(head.starts_with("<script id=\"jquery-core-js\""), "{head}");
        assert!(head.contains("jquery-migrate-js") && head.ends_with(&lib), "{head}");
        let footer = printed(true, &["comment-reply".into()]);
        let hello = format!(
            "<script data-wp-strategy=\"defer\" defer id=\"hello-js\" src=\"{site}/wp-content/themes/hello-elementor/a.js?ver=7.2\"></script>\n"
        );
        assert!(footer.contains("wp-i18n-js") && footer.ends_with(&hello), "{footer}");
        assert!(!footer.contains("comment-reply"), "{footer}");
        assert!(theme.finish().is_ok());
        assert_eq!(printed(true, &[]), "");
        let theme = Theme::default();
        theme.for_site(&german);
        theme.register_asset("a-plugin", &registered[0].1).unwrap();
        assert_eq!(theme.set_script_translations("hello"), Err(UNSERVED.into()));
    })
    .await
    .unwrap();
}

/// Marks each script's tag with whether the script is registered.
struct TagsAsk(Arc<Theme>);

impl hyscribe_model::hooks::Dispatch for TagsAsk {
    fn attached(&self, hook: &str) -> bool {
        hook == "script_loader_tag"
    }

    fn filter(&self, _: &str, value: Value, args: &[Value]) -> Value {
        assert!(!self.0.page_expired());
        let handle = lossy(&args[0].to_php_string());
        let is = AssetCall::Is(AssetKind::Script, handle, "registered".into());
        let mut tag = value.to_php_string();
        tag.extend(format!("<!--{:?}-->", self.0.asset_call(&is)).bytes());
        Value::String(tag)
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// A `script_loader_tag` callback calls the theme's helpers while the
/// scripts print, and what printed is not printed again.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_s_tag_filter_calls_back() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Arc::new(Theme::default());
        theme.for_site(&site);
        let asset = Asset {
            kind: AssetKind::Script,
            handle: "lib".into(),
            src: "lib.js".into(),
            deps: Vec::new(),
            version: None,
            placement: "true".into(),
        };
        theme.register_asset("a-plugin", &asset).unwrap();
        theme.begin_blocks((&site, &request));
        theme.enqueue(AssetKind::Script, "lib").unwrap();
        let asks: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(TagsAsk(theme.clone()));
        let printed = || {
            let tags = hyscribe_model::hooks::scoped(&asks, || theme.print_scripts(true, &[]));
            String::from_utf8(tags).unwrap()
        };
        let tag = printed();
        assert!(tag.contains("a-plugin/lib.js"), "{tag}");
        assert!(tag.ends_with("<!--Ok(Bool(true))-->"), "{tag}");
        assert_eq!(printed(), "");
    })
    .await
    .unwrap();
}

/// Marks the registered scripts' queue when the tag filter runs: a script a
/// callback registers and enqueues for the footer while the head prints.
struct LateScript(Arc<Theme>);

impl hyscribe_model::hooks::Dispatch for LateScript {
    fn attached(&self, hook: &str) -> bool {
        hook == "script_loader_tag"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        let late = Asset {
            kind: AssetKind::Script,
            handle: "late".into(),
            src: "late.js".into(),
            deps: Vec::new(),
            version: None,
            placement: "true".into(),
        };
        self.0.register_asset("a-plugin", &late).ok();
        self.0.enqueue(AssetKind::Script, "late").ok();
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// What a `script_loader_tag` callback registers and enqueues while the
/// scripts print is still queued for the footer afterwards, as it is in PHP.
#[tokio::test(flavor = "multi_thread")]
async fn a_script_registered_while_printing_is_kept() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Arc::new(Theme::default());
        theme.for_site(&site);
        let first = Asset {
            kind: AssetKind::Script,
            handle: "first".into(),
            src: "first.js".into(),
            deps: Vec::new(),
            version: None,
            placement: "true".into(),
        };
        theme.register_asset("a-plugin", &first).unwrap();
        theme.begin_blocks((&site, &request));
        theme.enqueue(AssetKind::Script, "first").unwrap();
        let asks: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(LateScript(theme.clone()));
        let first = hyscribe_model::hooks::scoped(&asks, || theme.print_scripts(true, &[]));
        let first = String::from_utf8(first).unwrap();
        assert!(
            first.contains("first.js") && !first.contains("late.js"),
            "{first}"
        );
        let footer = theme.print_scripts(true, &[]);
        let footer = String::from_utf8(footer).unwrap();
        assert!(
            footer.contains("late.js") && !footer.contains("first.js"),
            "{footer}"
        );
    })
    .await
    .unwrap();
}

/// `add_image_size()` and `set_post_thumbnail_size()` keep each size by
/// name in the order first added, `post-thumbnail` among them; a size
/// past the bounds is refused.
#[test]
fn image_sizes_are_kept_by_name_in_order() {
    let theme = Theme::default();
    let crop = Value::Bool(true);
    let size =
        |name: &str, width, height| ThemeCall::ImageSize(name.into(), width, height, crop.clone());
    let calls = [
        size("wide", 1200, 0),
        ThemeCall::ThumbnailSize(800, 600, crop.clone()),
        size("wide", 900, 0),
        size("thumbnail", 1, 1),
    ];
    for call in calls {
        assert_eq!(theme.answer(&call), Ok(Value::Null));
    }
    let named: Vec<(String, u32, u32)> = theme
        .image_sizes()
        .into_iter()
        .map(|size| (size.name, size.width, size.height))
        .collect();
    assert_eq!(
        named,
        [
            ("wide".into(), 900, 0),
            ("post-thumbnail".into(), 800, 600),
            ("thumbnail".into(), 1, 1)
        ]
    );
    let unbound = theme.answer(&ThemeCall::ThumbnailSize(1568, 9999, crop.clone()));
    assert_eq!(unbound, Ok(Value::Null));
    let huge = theme.answer(&size("huge", 100_000, 1));
    assert_eq!(
        huge,
        Err("an image size's width and height are at most 99999".into())
    );
}

/// Hello's setup calls are taken as PHP takes them: `register_nav_menus()`
/// adds `menus` and `add_editor_style()` adds `editor-style`, once each;
/// `is_admin()` answers outside a page, true for an admin request.
#[test]
fn setup_calls_are_taken_as_php_takes_them() {
    let theme = Theme::default();
    let calls = [
        ThemeCall::NavMenus(vec![("menu-1".into(), "Header".into())]),
        ThemeCall::NavMenus(vec![("menu-2".into(), "Footer".into())]),
        ThemeCall::NavMenus(vec![("menu-1".into(), "Again".into())]),
        ThemeCall::EditorStyle(vec!["assets/css/editor-styles.css".into()]),
        ThemeCall::ContentWidth(800),
    ];
    for call in calls {
        assert_eq!(theme.answer(&call), Ok(Value::Null));
    }
    assert_eq!(lock(&theme.0).supports, ["menus", "editor-style"]);
    let menus = [("menu-1", "Again"), ("menu-2", "Footer")];
    let menus = menus.map(|(location, name)| (location.to_string(), name.to_string()));
    assert_eq!(theme.menus(), menus);
    assert_eq!(theme.registered().0, ["menu-1", "menu-2"]);
    let admin = ThemeCall::Conditional("is_admin".into(), Vec::new());
    assert_eq!(theme.answer(&admin), Ok(Value::Bool(false)));
    assert_eq!(Theme::new(true).answer(&admin), Ok(Value::Bool(true)));
    let given = ThemeCall::Conditional("is_admin".into(), vec![Value::Int(1)]);
    assert_eq!(Theme::new(true).answer(&given), Err(NO_PAGE.into()));
    // `get_theme_support()`: true without arguments, else the last ones.
    let units = |args: Vec<Value>| ThemeCall::AddSupport("custom-units".into(), args);
    assert_eq!(theme.theme_support("custom-units"), Value::Bool(false));
    theme.answer(&units(Vec::new())).unwrap();
    assert_eq!(theme.theme_support("custom-units"), Value::Bool(true));
    theme.answer(&units(vec![text("rem")])).unwrap();
    let rem = Value::Array(vec![(Key::Int(0), text("rem"))]);
    assert_eq!(theme.theme_support("custom-units"), rem);
}

/// The tags Hello's description meta tag reads: the queried post's ID and
/// excerpt, the one field and post served, and `wp_strip_all_tags()`.
#[tokio::test(flavor = "multi_thread")]
async fn the_description_s_tags_answer() {
    let (site, request) = hello_page("/?p=1").await;
    let (home_site, home) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.begin((&site, &request), &[], (&untitled(), None));
        let get = |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Get(name.into(), args));
        let print =
            |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Print(name.into(), args));
        assert_eq!(get("get_queried_object_id", Vec::new()), Ok(Value::Int(1)));
        let unserved = Err(UNSERVED.to_string());
        assert_eq!(get("get_queried_object_id", vec![Value::Int(1)]), unserved);
        let excerpt = Ok(Value::String(request.posts[0].excerpt.clone()));
        let field = |name: &str, id: i64| vec![text(name), Value::Int(id)];
        assert_eq!(print("get_post_field", field("post_excerpt", 1)), excerpt);
        // The excerpt of another post a visitor sees, none for one gone.
        assert_eq!(
            print("get_post_field", field("post_excerpt", 2)),
            Ok(text(""))
        );
        let gone = field("post_excerpt", 99999);
        assert_eq!(print("get_post_field", gone), Ok(text("")));
        assert_eq!(print("get_post_field", field("post_title", 1)), unserved);
        let context = vec![text("post_excerpt"), Value::Int(1), text("edit")];
        assert_eq!(print("get_post_field", context), unserved);
        assert_eq!(print("get_post_field", vec![text("post_excerpt")]), excerpt);
        let stripped = print("wp_strip_all_tags", vec![text(" <b>a</b>\n")]);
        assert_eq!(stripped, Ok(text("a")));
        assert_eq!(print("wp_strip_all_tags", Vec::new()), unserved);
        // On a page that shows no post on its own, a post's field is served
        // by its ID, as a visitor sees the post.
        theme.begin((&home_site, &home), &[], (&untitled(), None));
        let first = home.posts[0].id as i64;
        let excerpt = Ok(Value::String(home.posts[0].excerpt.clone()));
        assert_eq!(
            print("get_post_field", field("post_excerpt", first)),
            excerpt
        );
    })
    .await
    .unwrap();
}

/// The search form, edit links, comments file and inline scripts answer
/// not served where they are not ported.
#[tokio::test(flavor = "multi_thread")]
async fn the_search_form_and_edit_links_refuse_what_is_not_ported() {
    let (site, request) = hello_page("/?p=1").await;
    let (lost_site, lost) = hello_page("/?p=3").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let get = |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Get(name.into(), args));
        let print =
            |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Print(name.into(), args));
        let unserved = Err(UNSERVED.to_string());
        let mut files = hello_files();
        files.retain(|file| file.file != "comments.php");
        files.push(TemplateFile {
            file: "searchform.php".into(),
            name: None,
            post_types: Vec::new(),
        });
        theme.begin((&site, &request), &files, (&untitled(), None));
        assert_eq!(print("get_search_form", Vec::new()), unserved);
        assert_eq!(get("comments_template", Vec::new()), unserved);
        let css = array(&[("type", text("text/css"))]);
        let script = print("wp_print_inline_script_tag", vec![text("1"), css]);
        assert_eq!(script, unserved);
        let args = [("search_form_args", text("x"))];
        let (forms, _) = hyscribe_testkit::hooks::recorded(&args, || {
            (
                print("get_search_form", Vec::new()),
                get("get_search_form", Vec::new()),
            )
        });
        assert_eq!(forms, (unserved.clone(), unserved.clone()));
        assert!(theme.end(Ok(Vec::new())).is_ok());
        // Without the theme's file or a global post.
        theme.begin((&lost_site, &lost), &hello_files(), (&untitled(), None));
        let unprinted = array(&[("echo", Value::Bool(false))]);
        assert_eq!(print("get_search_form", vec![unprinted]), Ok(text("")));
        assert_eq!(get("comments_template", Vec::new()), Ok(Value::Null));
        assert_eq!(print("edit_post_link", Vec::new()), unserved);
        assert_eq!(get("get_edit_post_link", Vec::new()), unserved);
    })
    .await
    .unwrap();
}

/// What `call` answers on the page `path` of `site`, Hello's files listed
/// but for `comments.php` when `comments` is false, `post-thumbnails`
/// supported when `thumbnails`.
async fn on_page(
    site: &Arc<Site>,
    path: &str,
    flags: (bool, bool),
    calls: Vec<ThemeCall>,
) -> Vec<Vec<u8>> {
    let (request, _, _) = page_of(site, path).await.unwrap();
    on_request(site, request, flags, calls).await
}

/// What `calls` answer over `request` of `site`, as [`on_page`].
async fn on_request(
    site: &Arc<Site>,
    request: Request,
    (comments, thumbnails): (bool, bool),
    calls: Vec<ThemeCall>,
) -> Vec<Vec<u8>> {
    let site = site.clone();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        if thumbnails {
            let support = ThemeCall::AddSupport("post-thumbnails".into(), Vec::new());
            theme.answer(&support).unwrap();
        }
        let mut files = hello_files();
        files.retain(|file| comments || file.file != "comments.php");
        theme.begin((&site, &request), &files, (&untitled(), None));
        let answers = calls.into_iter().map(|call| told(&theme, call)).collect();
        assert!(theme.end(Ok(Vec::new())).is_ok());
        answers
    })
    .await
    .unwrap()
}

/// The queried author is `$authordata` before the loop and after
/// `wp_reset_postdata()`; on another page no author is named.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_archive_knows_its_author() {
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    let site = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let named = ThemeCall::Conditional("is_author".into(), vec![text("admin")]);
    // Before the loop, `$authordata` is the queried author.
    let author = vec![get("get_the_author", &[])];
    let answers = on_page(&site, "/?author=1", (true, false), author).await;
    assert_eq!(answers, [b"admin".to_vec()]);
    let answers = on_page(&site, "/?cat=1", (true, false), vec![named]).await;
    assert_eq!(answers, [b"false".to_vec()]);
    // `$authordata` is the queried author's, none for ID 0, until
    // `wp_reset_postdata()` sets the first post up, as after the loop in
    // `pages-authors.tsv`'s `/?author=1,`.
    let title = || print("the_archive_title", &[]);
    let calls = vec![title(), ThemeCall::ResetPostdata, title()];
    let answers = on_page(&site, "/?author=1,", (true, false), calls).await;
    let reset = &b"Ok(Null)"[..];
    assert_eq!(
        answers,
        [
            &b"Author: <span></span>"[..],
            reset,
            b"Author: <span>admin</span>"
        ]
    );
}

/// The page list tags take an array or a query string and refuse a page's
/// meta; with `echo` off the printed tag has nothing to print.
#[tokio::test(flavor = "multi_thread")]
async fn page_list_tags_refuse_what_is_not_ported() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content_db("SELECT 1;").await;
    let site = site_on(&db, "template=hello-elementor&stylesheet=hello-elementor").await;
    let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into())).into_bytes();
    let raw = |name: &str, args: Vec<Value>| ThemeCall::Print(name.into(), args);
    let quiet = array(&[("echo", Value::Bool(false)), ("title_li", text(""))]);
    let answers = on_page(
        &site,
        "/",
        (true, true),
        vec![
            raw("wp_list_pages", vec![Value::Int(3)]),
            raw(
                "wp_list_pages",
                vec![array(&[("meta_key", text("_secret"))])],
            ),
            raw("wp_list_pages", vec![quiet.clone()]),
            raw("wp_page_menu", vec![Value::Bool(true)]),
            raw("wp_page_menu", vec![array(&[("walker", text("x"))])]),
            raw("wp_page_menu", vec![quiet]),
            raw("wp_list_pages", vec![Value::Null]),
            raw(
                "wp_nav_menu",
                vec![array(&[
                    ("theme_location", text("nowhere")),
                    ("fallback_cb", text("my_fallback")),
                ])],
            ),
        ],
    )
    .await;
    assert_eq!(answers[0], unserved);
    assert_eq!(answers[1], unserved);
    assert_eq!(answers[2], b"");
    assert_eq!(answers[3], unserved);
    assert_eq!(answers[4], unserved);
    assert_eq!(answers[5], b"");
    assert!(answers[6].starts_with(b"<li class=\"pagenav\">Pages<ul>"));
    assert_eq!(answers[7], unserved);
}

/// The tags' arguments and the states the pages of `tags.php` do not
/// reach: what is not ported answers not served.
#[tokio::test(flavor = "multi_thread")]
async fn tags_refuse_what_is_not_ported() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content_db(
        "UPDATE wp_term_taxonomy SET description = 'About' WHERE term_taxonomy_id = 1;
        UPDATE wp_posts SET post_password = 'x' WHERE ID = 1;",
    )
    .await;
    let options = "template=hello-elementor&stylesheet=hello-elementor&blog_charset=";
    let site = site_on(&db, options).await;
    let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into())).into_bytes();
    let conditional = |name: &str, args: Vec<Value>| ThemeCall::Conditional(name.into(), args);
    let supports = |post_type: &str| {
        conditional(
            "post_type_supports",
            vec![text(post_type), text("comments")],
        )
    };
    let raw = |name: &str, args: Vec<Value>| ThemeCall::Print(name.into(), args);
    let list = Value::Array(vec![(Key::Int(0), text("x"))]);
    let answers = on_page(
        &site,
        "/?cat=1",
        (true, false),
        vec![
            supports("attachment"),
            supports("thing"),
            conditional("post_type_supports", Vec::new()),
            conditional("has_post_thumbnail", vec![list.clone()]),
            print("the_archive_description", &[]),
            print("post_class", &[]),
            raw(
                "post_class",
                vec![Value::Array(vec![(
                    Key::Int(0),
                    text("has-post-thumbnail"),
                )])],
            ),
            print("the_tags", &[]),
            raw("wp_list_comments", vec![array(&[("style", Value::Int(1))])]),
            raw("wp_list_comments", vec![array(&[("walker", text("x"))])]),
            raw("comment_form", vec![text("x")]),
            raw("next_posts_link", vec![Value::Null, Value::Int(1)]),
            print("the_comments_navigation", &[]),
            print("the_none", &[]),
            get("get_bloginfo", &["charset"]),
            get("get_bloginfo", &["text_direction"]),
            get("get_bloginfo", &["admin_email"]),
            ThemeCall::Get("home_url".into(), vec![Value::Int(1)]),
            ThemeCall::Get("get_the_post_thumbnail".into(), Vec::new()),
            print("comments_template", &[]),
        ],
    )
    .await;
    let expected: [&[u8]; 20] = [
        b"true",
        b"false",
        &unserved,
        &unserved,
        // A category's description, through the display filters.
        b"<p>About</p>\n",
        b"class=\"post-1 post type-post status-publish format-standard post-password-required hentry category-uncategorized\"",
        b"class=\"has-post-thumbnail post-1 post type-post status-publish format-standard post-password-required hentry category-uncategorized\"",
        b"",
        &unserved,
        &unserved,
        &unserved,
        b"",
        b"",
        &unserved,
        b"UTF-8",
        b"ltr",
        &unserved,
        &unserved,
        b"",
        // Away from a post shown on its own, PHP sets no comments up.
        b"",
    ];
    for (at, (ours, wanted)) in answers.iter().zip(expected).enumerate() {
        assert_eq!(
            String::from_utf8_lossy(ours),
            String::from_utf8_lossy(wanted),
            "{at}"
        );
    }
    let answers = on_page(
        &site,
        "/?p=1",
        (false, true),
        vec![
            print("comments_template", &[]),
            raw("the_tags", vec![Value::Null]),
            raw("wp_list_comments", vec![array(&[("style", text("ul"))])]),
            raw("comment_form", Vec::new()),
            raw("comment_form", vec![array(&[("format", text("xhtml"))])]),
            raw(
                "comment_form",
                vec![Value::Array(Vec::new()), Value::Int(2)],
            ),
            raw("comment_form", vec![text("title_reply=x")]),
            raw(
                "comment_form",
                vec![array(&[("format", text("html5"))]), Value::Int(1)],
            ),
        ],
    )
    .await;
    assert_eq!(answers[0], unserved);
    assert_eq!(answers[1], b"");
    assert_eq!(answers[2], b"");
    assert_eq!(answers[4], unserved);
    assert_eq!(answers[5], unserved);
    assert_eq!(answers[6], unserved);
    assert!(answers[7].starts_with(b"\t<div id=\"respond\""));
    let answers = on_page(
        &site,
        "/?p=1",
        (true, true),
        vec![print("comments_template", &[])],
    )
    .await;
    // A password protected post is set up with no comments.
    assert_eq!(answers[0], b"");
    let answers = on_page(
        &site,
        "/?p=3",
        (true, true),
        vec![
            get("get_the_ID", &[]),
            conditional("have_comments", Vec::new()),
        ],
    )
    .await;
    assert_eq!(answers, [b"false".to_vec(), b"false".to_vec()]);
    // Without a global post, or showing what is not served.
    let mut calls: Vec<ThemeCall> = [
        "the_title",
        "the_permalink",
        "post_class",
        "the_content",
        "the_excerpt",
        "wp_link_pages",
        "the_tags",
        "comment_form",
    ]
    .iter()
    .map(|name| print(name, &[]))
    .collect();
    for name in [
        "get_the_title",
        "get_permalink",
        "get_post_type",
        "get_comments_number",
        "get_the_post_thumbnail",
        "get_the_tag_list",
        "get_the_category_list",
    ] {
        calls.push(get(name, &[]));
    }
    calls.push(conditional("has_post_thumbnail", Vec::new()));
    calls.push(print("bloginfo", &["admin_email"]));
    calls.push(get("get_bloginfo", &["version", "display"]));
    let count = calls.len();
    let answers = on_page(&site, "/?p=3", (true, true), calls).await;
    assert_eq!(answers, vec![unserved.clone(); count]);
    // A theme without `comments.php` gets core's compat template, not ported.
    let plain = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let template = vec![print("comments_template", &[])];
    let answers = on_page(&plain, "/?p=1", (false, true), template.clone()).await;
    assert_eq!(answers, [unserved]);
    assert_eq!(
        on_page(&plain, "/?p=1", (true, true), template).await,
        [b""]
    );
    // `wp_reset_postdata()` makes the main query's first post global again.
    let content = site_on(&with_content().await, options).await;
    let id = || get("get_the_ID", &[]);
    let calls = vec![
        ThemeCall::ThePost,
        ThemeCall::ThePost,
        id(),
        ThemeCall::ResetPostdata,
        id(),
    ];
    let answers = on_page(&content, "/", (true, true), calls).await;
    assert_eq!((&answers[2][..], &answers[4][..]), (&b"964"[..], &b"1"[..]));
}

/// Sidebars found by name or ID print their widgets in their own markup,
/// a widget no one registers skipped and one whose instance is `false`
/// printing nothing; widgets and markup not ported, and the other tags'
/// arguments not ported, answer not served.
#[tokio::test(flavor = "multi_thread")]
async fn sidebars_and_meta_follow_their_arguments() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let widgets = "a:6:{s:4:\"wide\";a:3:{i:0;s:7:\"block-2\";i:1;s:6:\"nope-3\";i:2;s:10:\"archives-2\";}\
        s:5:\"empty\";a:1:{i:0;s:6:\"text-2\";}s:3:\"rss\";a:1:{i:0;s:5:\"rss-2\";}\
        s:3:\"bad\";a:1:{i:0;s:7:\"block-2\";}s:4:\"badw\";a:1:{i:0;s:7:\"block-2\";}\
        s:5:\"blank\";a:0:{}}";
    let db = content_db(&format!(
        "UPDATE wp_options SET option_value = '{widgets}' WHERE option_name = 'sidebars_widgets';
        UPDATE wp_options SET option_value = 'a:1:{{i:2;b:0;}}' WHERE option_name = 'widget_text';
        UPDATE wp_options SET option_value = 'a:1:{{i:2;a:0:{{}}}}' WHERE option_name = 'widget_rss';
        UPDATE wp_options SET option_value = 'a:1:{{i:2;a:1:{{s:8:\"dropdown\";i:1;}}}}' WHERE option_name = 'widget_archives';"
    ))
    .await;
    let options = "template=hello-elementor&stylesheet=hello-elementor";
    let site = site_on(&db, options).await;
    let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into())).into_bytes();
    let sidebar = |pairs: &[(&str, &str)]| {
        let pairs: Vec<(&str, Value)> = pairs.iter().map(|(k, v)| (*k, text(v))).collect();
        ThemeCall::Sidebar(array(&pairs))
    };
    let raw = |name: &str, args: Vec<Value>| ThemeCall::Print(name.into(), args);
    let wide = [
        ("name", "Wide Area"),
        ("id", "wide"),
        ("class", "c"),
        ("before_sidebar", "<div id=\"%1$s\" class=\"%2$s\">"),
        ("after_sidebar", "</div>"),
    ];
    let calls = vec![
        ThemeCall::Sidebar(Value::Int(1)),
        sidebar(&[("id", "wide")]),
        sidebar(&[]),
        sidebar(&wide),
        sidebar(&[("id", "empty")]),
        sidebar(&[("id", "rss")]),
        sidebar(&[("id", "bad"), ("before_sidebar", "%3$s")]),
        sidebar(&[("id", "badw"), ("before_widget", "%3$s")]),
        sidebar(&[("id", "blank")]),
        print("dynamic_sidebar", &["Wide Area"]),
        raw("dynamic_sidebar", vec![Value::Int(1)]),
        print("dynamic_sidebar", &["empty"]),
        print("dynamic_sidebar", &["rss"]),
        print("dynamic_sidebar", &["bad"]),
        print("dynamic_sidebar", &["badw"]),
        print("dynamic_sidebar", &["blank"]),
        print("dynamic_sidebar", &[]),
        ThemeCall::ThePost,
        ThemeCall::Conditional("is_active_sidebar".into(), Vec::new()),
        ThemeCall::Conditional("has_nav_menu".into(), Vec::new()),
        get("wp_unique_id", &["a", "b"]),
        get("get_template_directory_uri", &["x"]),
        get("get_the_author_meta", &["nickname"]),
        get("get_the_author_meta", &["user_email"]),
        print("the_author_meta", &["user_pass"]),
        ThemeCall::Print("the_author_meta".into(), vec![text("url"), text("1")]),
        // No page shows user 999's posts.
        ThemeCall::Print("the_author_meta".into(), vec![text("url"), Value::Int(999)]),
        ThemeCall::Get(
            "get_author_posts_url".into(),
            vec![Value::Int(1), text("x")],
        ),
        get("get_the_category_list", &[", ", "single"]),
        raw(
            "the_post_thumbnail",
            vec![text("large"), array(&[("width", Value::Int(1))])],
        ),
        raw(
            "the_post_thumbnail",
            vec![text("large"), Value::Array(vec![(Key::Int(0), text("x"))])],
        ),
        raw("the_post_thumbnail", vec![text("large"), Value::Int(3)]),
        raw("the_post_navigation", vec![array(&[("nope", text("3"))])]),
        raw("the_post_navigation", vec![Value::Int(1)]),
    ];
    let answers = on_page(&site, "/?p=1", (true, true), calls).await;
    let answers: Vec<String> = answers
        .iter()
        .map(|answer| String::from_utf8_lossy(answer).into_owned())
        .collect();
    let unserved = String::from_utf8(unserved).unwrap();
    assert_eq!(
        answers[..9],
        [
            &unserved,
            "wide",
            "sidebar-2",
            "wide",
            "empty",
            "rss",
            "bad",
            "badw",
            "blank"
        ]
    );
    let shown = &answers[9];
    assert!(shown.starts_with("<div id=\"wide\" class=\"c\"><li id=\"block-2\" class=\"widget widget_block widget_search\"><form role=\"search\""), "{shown}");
    assert!(
        shown.contains("</form></li>\n<li id=\"archives-2\" class=\"widget widget_archive\">"),
        "{shown}"
    );
    assert!(shown.contains("archives-dropdown-2") && shown.ends_with("</li>\n</div>"));
    assert_eq!(
        answers[10..17],
        ["", "", "", &unserved, &unserved, "", &unserved]
    );
    assert_eq!(answers[17], "Ok(Null)");
    assert_eq!(answers[18..], vec![unserved.clone(); answers.len() - 18]);
    // A list of the post named by an argument: none of it, as `get_post()`
    // finds nothing of a name that is no ID.
    let calls = vec![
        get("get_the_tag_list", &["", ", ", "", "x"]),
        get("get_the_category_list", &[", ", "", "x"]),
        get("get_the_category_list", &[", ", "", "1"]),
        print("the_category", &[", ", "", "1"]),
    ];
    let answers = on_page(&site, "/?p=1", (true, true), calls).await;
    assert_eq!(answers[0], b"false".to_vec());
    assert_eq!(answers[1], b"".to_vec());
    let listed = String::from_utf8(answers[2].clone()).unwrap();
    assert!(listed.contains("rel=\"category"), "{listed}");
    assert_eq!(answers[3], answers[2]);
    // A label of its own, and no post to navigate from.
    let labelled = array(&[("aria_label", text("Near"))]);
    let calls = vec![raw("the_post_navigation", vec![labelled])];
    assert_eq!(on_page(&site, "/?p=1", (true, true), calls).await, [b""]);
    // Without a global post the date is false and the author's meta empty,
    // the list separator English's; a post's unset date is false too.
    let calls = vec![
        get("get_the_date", &[]),
        ThemeCall::Get(
            "get_the_author_meta".into(),
            vec![text("ID"), Value::Bool(false)],
        ),
        print("wp_get_list_item_separator", &[]),
    ];
    let answers = on_page(&site, "/?p=3", (true, true), calls).await;
    assert_eq!(answers, [b"false".to_vec(), Vec::new(), b", ".to_vec()]);
    let undated = Request {
        posts: vec![hyscribe_model::Post {
            id: 1,
            date: "0000-00-00 00:00:00".into(),
            ..hyscribe_model::Post::default()
        }],
        ..Request::default()
    };
    let calls = vec![get("get_the_date", &[])];
    let answers = on_request(&site, undated, (true, true), calls).await;
    assert_eq!(answers, [b"false".to_vec()]);
    // A pagination of a list type, a base of its own, an argument that is no
    // array, and a navigation template a filter breaks.
    let request = Request {
        uri: b"/?paged=2".to_vec(),
        paged: 2,
        max_pages: 3,
        ..Request::default()
    };
    let calls = vec![
        raw(
            "the_posts_pagination",
            vec![array(&[("type", text("list"))])],
        ),
        raw("the_posts_pagination", vec![array(&[("base", text("x"))])]),
        raw("the_posts_pagination", vec![text("x")]),
    ];
    let answers = on_request(&site, request.clone(), (true, true), calls).await;
    // A type of list, and a base of its own, are served: PHP paginates over
    // the request's own paging whatever the base.
    assert!(answers[0].starts_with(b"\n\t<nav class=\"navigation pagination\""));
    assert!(String::from_utf8_lossy(&answers[1]).contains("href=\"http://x"));
    assert_eq!(answers[2], unserved.clone().into_bytes());
    // `_navigation_markup()` names an empty screen reader text, and labels
    // the navigation with it where the label is empty.
    let calls = vec![
        raw(
            "the_posts_pagination",
            vec![array(&[("screen_reader_text", text(""))])],
        ),
        raw(
            "the_posts_pagination",
            vec![array(&[("aria_label", text(""))])],
        ),
        raw(
            "the_posts_pagination",
            vec![array(&[
                ("screen_reader_text", text("Pages")),
                ("aria_label", text("Nav")),
            ])],
        ),
    ];
    let answers = on_request(&site, request.clone(), (true, true), calls).await;
    let starts = |label: &str, text: &str| {
        format!(
            "\n\t<nav class=\"navigation pagination\" aria-label=\"{label}\">\n\t\t<h2 class=\"screen-reader-text\">{text}</h2>"
        )
    };
    let answers: Vec<String> = answers
        .iter()
        .map(|a| String::from_utf8_lossy(a).into())
        .collect();
    assert!(
        answers[0].starts_with(&starts("Posts pagination", "Posts navigation")),
        "{}",
        answers[0]
    );
    assert!(
        answers[1].starts_with(&starts("Posts pagination", "Posts pagination")),
        "{}",
        answers[1]
    );
    assert!(
        answers[2].starts_with(&starts("Nav", "Pages")),
        "{}",
        answers[2]
    );
    let broken = [("navigation_markup_template", text("%5$s"))];
    let site = site.clone();
    let (answers, _) = tokio::task::spawn_blocking(move || {
        hyscribe_testkit::hooks::recorded(&broken, || {
            let theme = Theme::default();
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            let answer = told(&theme, print("the_posts_pagination", &[]));
            assert!(theme.end(Ok(Vec::new())).is_ok());
            answer
        })
    })
    .await
    .unwrap();
    assert_eq!(answers, unserved.clone().into_bytes());
    // The comments' navigation too, over paged comments.
    let options =
        "template=hello-elementor&stylesheet=hello-elementor&page_comments=1&comments_per_page=1";
    let site = site_on(&with_content().await, options).await;
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let broken = [("navigation_markup_template", text("%5$s"))];
    let (answers, _) = tokio::task::spawn_blocking(move || {
        hyscribe_testkit::hooks::recorded(&broken, || {
            let theme = Theme::default();
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            assert_eq!(told(&theme, print("comments_template", &[])), b"");
            // A location the theme did not register has no menu, though one
            // is assigned to it.
            let menus = vec![("menu-1".into(), "Header".into())];
            assert_eq!(theme.answer(&ThemeCall::NavMenus(menus)), Ok(Value::Null));
            let has =
                |location| ThemeCall::Conditional("has_nav_menu".into(), vec![text(location)]);
            assert_eq!(told(&theme, has("menu-1")), b"true");
            assert_eq!(told(&theme, has("menu-2")), b"false");
            let answer = told(&theme, print("the_comments_navigation", &[]));
            assert!(theme.end(Ok(Vec::new())).is_ok());
            answer
        })
    })
    .await
    .unwrap();
    assert_eq!(answers, unserved.into_bytes());
}

/// The page's tags check who views it: a logged in user who may edit the
/// post has its edit link, a visitor nothing.
#[tokio::test(flavor = "multi_thread")]
async fn tags_check_who_views_the_page() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let db = crate::tests::private_views::database().await;
    let site = crate::tests::private_views::site(&db, dir.path(), "").await;
    let cookie = crate::tests::private_views::logged_in(&site, "admin").await;
    let mut headers = axum::http::HeaderMap::new();
    headers.insert(axum::http::header::COOKIE, cookie.parse().unwrap());
    let viewer = crate::viewer::current(&site, &headers, false).await;
    assert!(viewer.is_some());
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let answers = tokio::task::spawn_blocking(move || {
        [None, viewer].map(|viewer| {
            let theme = Theme::default();
            theme.view_as(viewer);
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            let answer = told(&theme, print("edit_post_link", &[]));
            assert!(theme.end(Ok(Vec::new())).is_ok());
            answer
        })
    })
    .await
    .unwrap();
    let link = "<a class=\"post-edit-link\" \
        href=\"http://127.0.0.1:8081/hs-admin/post?post=1&#038;action=edit\">Edit This</a>";
    assert_eq!(answers, [Vec::new(), link.as_bytes().to_vec()]);
}

/// `get_pagenum_link()` under pretty permalinks keeps the query and drops
/// `index.php`, and under `index.php` permalinks puts it back in the links
/// of later pages; the page numbers of `index.php` permalinks are not
/// ported.
#[tokio::test(flavor = "multi_thread")]
async fn page_links_follow_pretty_permalinks() {
    let config = hyscribe_testkit::fixture_database();
    let previous = || print("previous_posts_link", &["p"]);
    let request = |uri: &str| Request {
        uri: uri.as_bytes().to_vec(),
        paged: 3,
        max_pages: 5,
        ..Request::default()
    };
    let options =
        "template=hello-elementor&stylesheet=hello-elementor&permalink_structure=%2F%25postname%25";
    let site = site_on(&config, options).await;
    let answers = on_request(
        &site,
        request("/index.php/page/3?s=a&paged=3"),
        (true, true),
        vec![previous(), print("next_posts_link", &["n"])],
    )
    .await;
    assert_eq!(
        answers,
        [
            b"<a href=\"http://127.0.0.1:8081/page/2?s=a\" >p</a>".to_vec(),
            b"<a href=\"http://127.0.0.1:8081/page/4?s=a\" >n</a>".to_vec(),
        ]
    );
    let answers = on_request(
        &site,
        request("/category/x/page/3/"),
        (true, true),
        vec![previous()],
    )
    .await;
    let path = "http://127.0.0.1:8081/category/x/page/2";
    assert_eq!(answers, [format!("<a href=\"{path}\" >p</a>").into_bytes()]);
    // Page links without a slash at the end, as the structure has none.
    let calls = vec![print("the_posts_pagination", &[])];
    let answers = on_request(&site, request("/category/x/page/3/"), (true, true), calls).await;
    let link = |n: u64| match n {
        1 => "http://127.0.0.1:8081/category/x".to_string(),
        n => format!("http://127.0.0.1:8081/category/x/page/{n}"),
    };
    let links = [
        format!(
            "<a class=\"prev page-numbers\" href=\"{}\">Previous</a>",
            link(2)
        ),
        format!("<a class=\"page-numbers\" href=\"{}\">1</a>", link(1)),
        format!("<a class=\"page-numbers\" href=\"{}\">2</a>", link(2)),
        "<span aria-current=\"page\" class=\"page-numbers current\">3</span>".to_string(),
        format!("<a class=\"page-numbers\" href=\"{}\">4</a>", link(4)),
        format!("<a class=\"page-numbers\" href=\"{}\">5</a>", link(5)),
        format!(
            "<a class=\"next page-numbers\" href=\"{}\">Next</a>",
            link(4)
        ),
    ];
    let nav = format!(
        "\n\t<nav class=\"navigation pagination\" aria-label=\"Posts pagination\">\n\t\t<h2 class=\"screen-reader-text\">Posts pagination</h2>\n\t\t<div class=\"nav-links\">{}</div>\n\t</nav>",
        links.join("\n")
    );
    assert_eq!(String::from_utf8_lossy(&answers[0]), nav);
    // Without page links for the pages between, but one gap.
    let first = Request {
        uri: b"/category/x/".to_vec(),
        paged: 1,
        max_pages: 5,
        ..Request::default()
    };
    let near = vec![ThemeCall::Print(
        "the_posts_pagination".into(),
        vec![array(&[("mid_size", Value::Int(0))])],
    )];
    let answers = on_request(&site, first, (true, true), near).await;
    let links = [
        "<span aria-current=\"page\" class=\"page-numbers current\">1</span>".to_string(),
        "<span class=\"page-numbers dots\">&hellip;</span>".to_string(),
        format!("<a class=\"page-numbers\" href=\"{}\">5</a>", link(5)),
        format!(
            "<a class=\"next page-numbers\" href=\"{}\">Next</a>",
            link(2)
        ),
    ];
    assert!(String::from_utf8_lossy(&answers[0]).contains(&links.join("\n")));
    // On the last page but one the next link is still printed, and on the
    // last page it is not (`$nextpage <= $max_page`).
    let near = |paged| Request {
        uri: format!("/index.php/page/{paged}").into_bytes(),
        paged,
        max_pages: 5,
        ..Request::default()
    };
    let next = || print("next_posts_link", &["n"]);
    let answers = on_request(&site, near(4), (true, true), vec![next()]).await;
    let href = "http://127.0.0.1:8081/page/5";
    let link = format!("<a href=\"{href}\" >n</a>").into_bytes();
    assert_eq!(answers, [link]);
    let answers = on_request(&site, near(5), (true, true), vec![next()]).await;
    assert_eq!(answers, [Vec::<u8>::new()]);
    let options = "template=hello-elementor&stylesheet=hello-elementor&permalink_structure=%2Findex.php%2F%25postname%25%2F";
    let site = site_on(&config, options).await;
    let next = print("next_posts_link", &["n"]);
    let pages = print("the_posts_pagination", &[]);
    let calls = vec![previous(), next, pages];
    let answers = on_request(&site, request("/"), (true, true), calls).await;
    // The page numbers go through `index.php` past the first page.
    let link = |n: u64| match n {
        1 => "http://127.0.0.1:8081/".to_string(),
        n => format!("http://127.0.0.1:8081/index.php/page/{n}/"),
    };
    let numbers = String::from_utf8_lossy(&answers[2]).into_owned();
    assert!(numbers.contains(&format!(
        "<a class=\"page-numbers\" href=\"{}\">1</a>",
        link(1)
    )));
    assert!(numbers.contains(&format!(
        "<a class=\"page-numbers\" href=\"{}\">5</a>",
        link(5)
    )));
    assert_eq!(
        answers[..2],
        [
            b"<a href=\"http://127.0.0.1:8081/index.php/page/2/\" >p</a>".to_vec(),
            b"<a href=\"http://127.0.0.1:8081/index.php/page/4/\" >n</a>".to_vec(),
        ]
    );
    let pages = String::from_utf8_lossy(&answers[2]);
    assert!(pages.contains("href=\"http://127.0.0.1:8081/\">1</a>"));
    assert!(pages.contains("href=\"http://127.0.0.1:8081/index.php/page/5/\">5</a>"));
}

/// `get_bloginfo( $show, $filter )` runs the display filters only for
/// `'display'`, and `get_search_query( $escaped )` escapes unless its
/// argument is falsy.
#[tokio::test(flavor = "multi_thread")]
async fn filters_and_escaping_follow_their_arguments() {
    let config = hyscribe_testkit::fixture_database();
    let options = "template=hello-elementor&stylesheet=hello-elementor&blogname=A%20%26%20B";
    let site = site_on(&config, options).await;
    let calls = vec![
        get("get_bloginfo", &["name"]),
        get("get_bloginfo", &["name", "display"]),
        get("get_bloginfo", &["name", "raw"]),
    ];
    let answers = on_page(&site, "/?p=1", (true, true), calls).await;
    let (raw, display) = (b"A & B".to_vec(), b"A &#038; B".to_vec());
    assert_eq!(answers, [raw.clone(), display, raw]);
    let request = Request {
        search_query: b"a\"b<c & d".to_vec(),
        ..Request::default()
    };
    let search = |escaped: Option<bool>| {
        let args = escaped.map(Value::Bool).into_iter().collect();
        ThemeCall::Get("get_search_query".into(), args)
    };
    let calls = vec![search(None), search(Some(true)), search(Some(false))];
    let answers = on_request(&site, request, (true, true), calls).await;
    let escaped = b"a&quot;b&lt;c &amp; d".to_vec();
    assert_eq!(answers, [escaped.clone(), escaped, b"a\"b<c & d".to_vec()]);
}

/// An extension's `context` calls (SDK 0.6) over a block theme's page: the
/// loop's tags refused while its template renders, the theme's answers
/// after, and the functions that read the site answering what is ported,
/// a post only of a type the extension may read.
#[tokio::test(flavor = "multi_thread")]
async fn context_calls_answer_over_a_block_theme_s_page() {
    let config = hyscribe_testkit::fixture_database();
    let plain = site_on(&config, "").await;
    let site = site_on(&config, "").await;
    let site = Arc::new(crate::admin::tests::salted(
        Arc::try_unwrap(site).ok().unwrap(),
    ));
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let answers = tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let readable = |post_type: &str| post_type == "post";
        let get = |name: &str, args: Vec<Value>| {
            shown(theme.context(&ContextCall::Get(name.into(), args), &readable))
        };
        let is = |name: &str| {
            shown(theme.context(
                &ContextCall::Conditional(name.into(), Vec::new()),
                &readable,
            ))
        };
        let strip = ContextCall::StripShortcodes(b"[ext]a[gallery]b".to_vec(), vec!["ext".into()]);
        let mut answers = vec![shown(theme.context(&strip, &readable))];
        theme.rendered();
        answers.push(get("get_the_ID", Vec::new()));
        theme.begin_blocks((&site, &request));
        answers.extend([
            is("in_the_loop"),
            get("get_the_ID", Vec::new()),
            is("is_single"),
        ]);
        theme.rendered();
        answers.extend([
            is("in_the_loop"),
            get("get_the_ID", Vec::new()),
            is("is_admin"),
            is("is_feed"),
        ]);
        // A page named, on a page that is a post: false.
        let named = ContextCall::Conditional("is_page".into(), vec![text("about/team")]);
        answers.push(shown(theme.context(&named, &readable)));
        let size = |size: Value| array(&[("size", size)]);
        let calls = [
            ("get_bloginfo", Vec::new()),
            ("get_the_excerpt", vec![Value::Int(1)]),
            ("get_the_excerpt", vec![Value::Int(2)]),
            ("get_the_excerpt", vec![Value::Int(-1)]),
            ("get_the_excerpt", vec![Value::Int(999)]),
            ("wp_hash", vec![text("admin1")]),
            ("wp_hash", vec![text("admin1"), text("auth")]),
            ("wp_hash", vec![text("admin1"), text("nonce")]),
            ("wp_hash", vec![text("admin1"), Value::Int(1)]),
            ("get_avatar_url", vec![Value::Int(1)]),
            ("get_avatar_url", vec![Value::Int(1), size(Value::Int(50))]),
            (
                "get_avatar_url",
                vec![text("Someone@Example.com"), array(&[])],
            ),
            (
                "get_avatar_url",
                vec![Value::Int(1), array(&[("x", Value::Int(1))])],
            ),
            ("get_avatar_url", vec![Value::Int(99)]),
            ("get_avatar_url", vec![Value::Int(-1)]),
            ("get_avatar_url", vec![Value::Null]),
            ("get_avatar_url", vec![Value::Int(1), Value::Int(5)]),
        ];
        answers.extend(calls.map(|(name, args)| get(name, args)));
        answers.push(format!("{:?}", theme.finish()));
        answers.push(get("get_the_ID", Vec::new()));
        // A feed, whose loop moves the global post as a block template's.
        let feed = Request {
            feed: true,
            ..request.clone()
        };
        theme.begin_blocks((&site, &feed));
        answers.extend([is("is_feed"), get("get_the_ID", Vec::new())]);
        // A site without the salts `wp_hash()` signs with.
        theme.begin_blocks((&plain, &request));
        answers.push(get("wp_hash", vec![text("admin1")]));
        answers
    })
    .await
    .unwrap();
    let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into()));
    let in_blocks = format!("{:?}", Err::<Value, String>(IN_BLOCKS.into()));
    let no_page = format!("{:?}", Err::<Value, String>(NO_PAGE.into()));
    let no_site = format!("{:?}", Err::<Value, String>(NO_SITE.into()));
    let avatar = "https://secure.gravatar.com/avatar/3ced7b04cb8af8aad8864056a4efbb62ed3ad5fc5e56a89b8e55928a6cfe9ab5";
    let email = "https://secure.gravatar.com/avatar/72497f475e4f76d0b28f57c73a084ece576d170874eba3ee2609d9afe4b71aab?s=96&d=mm&r=g";
    let hash = "d7e674056907c8ace2f2b8968f92711c";
    let expected = [
        "ab",
        &no_page,
        &in_blocks,
        &in_blocks,
        "true",
        "false",
        "1",
        // `is_admin()` answers anywhere (SDK 0.8); `get_bloginfo()` needs the site.
        "false",
        "false",
        "false",
        &no_site,
        "Welcome to WordPress. This is your first post. Edit or delete it, then start writing!",
        &unserved,
        &unserved,
        &unserved,
        hash,
        hash,
        &unserved,
        &unserved,
        &format!("{avatar}?s=96&d=mm&r=g"),
        &format!("{avatar}?s=50&d=mm&r=g"),
        email,
        &unserved,
        "https://secure.gravatar.com/avatar/?s=96&d=mm&r=g",
        &format!("{avatar}?s=96&d=mm&r=g"),
        &unserved,
        &unserved,
        "Ok(())",
        &no_page,
        "true",
        &in_blocks,
        &unserved,
    ];
    assert_eq!(answers, expected);
}

/// The loop, the post tags and the comments of an extension's template: no
/// page has none, a block template's loop stays its own, a post of a type
/// the extension does not read is refused, and so are callbacks by number
/// and forms of a call the host does not answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_template_s_loop_and_comments_are_bounded() {
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let post = |post_type: &str| post_type == "post";
        let get = |name: &str, args: Vec<Value>| {
            theme.context(&ContextCall::Get(name.into(), args), &post)
        };
        let is =
            |name: &str| theme.context(&ContextCall::Conditional(name.into(), Vec::new()), &post);
        assert_eq!(get("have_posts", Vec::new()), Err(NO_PAGE.into()));
        theme.begin_blocks((&site, &request));
        assert_eq!(get("have_posts", Vec::new()), Err(IN_BLOCKS.into()));
        theme.rendered();
        assert!(theme.finish().is_ok());
        // A REST request's main query is empty, and its page prints nothing.
        theme.begin_rest((&site, &request));
        assert_eq!(get("have_posts", Vec::new()), Ok(Value::Bool(false)));
        assert_eq!(get("rewind_posts", Vec::new()), Ok(Value::Null));
        assert_eq!(get("the_post", Vec::new()), Err(NO_PAGE.into()));
        theme.end_request();
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        let unserved = || Err::<Value, String>(UNSERVED.into());
        assert_eq!(get("have_posts", vec![Value::Int(1)]), unserved());
        assert_eq!(get("have_posts", Vec::new()), Ok(Value::Bool(true)));
        assert!(get("the_post", Vec::new()).is_ok());
        assert!(get("rewind_posts", Vec::new()).is_ok());
        assert_eq!(get("have_posts", Vec::new()), Ok(Value::Bool(true)));
        assert!(get("the_post", Vec::new()).is_ok());
        assert_eq!(get("have_posts", Vec::new()), Ok(Value::Bool(false)));
        assert!(get("rewind_posts", Vec::new()).is_ok());
        assert_eq!(get("have_posts", Vec::new()), Ok(Value::Bool(true)));
        assert!(get("wp_reset_postdata", Vec::new()).is_ok());
        assert_eq!(is("post_password_required"), Ok(Value::Bool(false)));
        // A conditional is no value, and a value no conditional.
        assert_eq!(get("post_password_required", Vec::new()), unserved());
        assert_eq!(is("comment_form"), unserved());
        assert_eq!(
            get("get_the_password_form", vec![Value::Int(999)]),
            unserved()
        );
        assert_eq!(
            get("get_the_password_form", vec![Value::Int(2)]),
            unserved()
        );
        assert_eq!(get("comments_template", vec![text("/a.php")]), unserved());
        assert_eq!(get("comments_template", Vec::new()), Ok(Value::Bool(true)));
        for own in ["callback", "end-callback", "walker"] {
            let args = vec![array(&[(own, Value::Int(1))])];
            assert_eq!(get("wp_list_comments", args), unserved(), "{own}");
        }
        let Ok(Value::String(list)) = get("wp_list_comments", Vec::new()) else {
            panic!("no list");
        };
        assert!(String::from_utf8(list).unwrap().contains("comment-1"));
        // The links come back whether PHP would print or return them.
        let pages = |given: &[(&str, Value)]| {
            let numbers = [("total", Value::Int(4)), ("current", Value::Int(2))];
            let args = [&numbers[..], given].concat();
            get("paginate_comments_links", vec![array(&args)])
        };
        let printed = pages(&[]).unwrap();
        assert!(lossy(printed.as_bytes().unwrap()).contains("page-numbers"));
        assert_eq!(pages(&[("echo", Value::Bool(false))]), Ok(printed));
        let number = vec![Value::Int(1)];
        assert_eq!(get("paginate_comments_links", number), unserved());
        let none = |_: &str| false;
        let form = ContextCall::Get("comment_form".into(), Vec::new());
        assert_eq!(theme.context(&form, &none), unserved());
        assert!(theme.end(Ok(Vec::new())).is_ok());
    })
    .await
    .unwrap();
}

/// The request's own page, before a page renders: its main query answers
/// the conditionals and values, a rendering's global post and loop answer
/// `in_the_loop()` and `get_the_ID()` over it and over a block template,
/// as they would over none, and nothing enqueues on it.
#[tokio::test(flavor = "multi_thread")]
async fn the_request_s_page_answers_before_a_page_renders() {
    use hyscribe_render::global::{Global, publishing};
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let answers = tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let readable = |_: &str| true;
        let ask = |name: &str| {
            let looped = ["in_the_loop", "get_the_ID"].map(|name| {
                let call = match name {
                    "get_the_ID" => ContextCall::Get(name.into(), Vec::new()),
                    _ => ContextCall::Conditional(name.into(), Vec::new()),
                };
                shown(theme.context(&call, &readable))
            });
            format!("{name}: {}", looped.join(" "))
        };
        let global = Global {
            post: Some(7),
            in_the_loop: true,
            in_the_content: false,
        };
        let none = Global::default();
        let mut answers = vec![ask("none"), publishing(global, || ask("none, published"))];
        theme.begin_request((&site, &request), None);
        let single = ContextCall::Conditional("is_single".into(), Vec::new());
        answers.push(shown(theme.context(&single, &readable)));
        answers.push(ask("request"));
        answers.push(publishing(global, || ask("request, published")));
        let enqueued = theme.enqueue(AssetKind::Style, "ext-style");
        answers.push(format!("{enqueued:?}"));
        let printed = ThemeCall::Print("dynamic_sidebar".into(), vec![Value::Int(1)]);
        answers.push(shown(theme.answer(&printed)));
        let part = ThemeCall::Part(Part::Header, "header".into(), None, Vec::new());
        answers.push(shown(theme.answer(&part)));
        theme.end_request();
        answers.push(ask("ended"));
        theme.begin_blocks((&site, &request));
        answers.push(publishing(none, || ask("blocks, published")));
        theme.rendered();
        answers.push(publishing(global, || ask("rendered, published")));
        answers
    })
    .await
    .unwrap();
    let no_page = format!("{:?}", Err::<Value, String>(NO_PAGE.into()));
    let expected = [
        format!("none: {no_page} {no_page}"),
        "none, published: true 7".into(),
        "true".into(),
        "request: false 1".into(),
        "request, published: true 7".into(),
        "Ok(())".into(),
        no_page.clone(),
        no_page.clone(),
        format!("ended: {no_page} {no_page}"),
        "blocks, published: false false".into(),
        "rendered, published: false 1".into(),
    ];
    assert_eq!(answers, expected);
}

/// PHP's answers, `reference/theme-supports/golden.sh`.
const SUPPORTS: &str = include_str!("../../../tests/golden/theme-supports.tsv");

fn supports(theme: &Theme, args: &[&str]) -> Result<Value, String> {
    let args = args.iter().map(|arg| text(arg)).collect();
    let call = ContextCall::Conditional("current_theme_supports".into(), args);
    theme.context(&call, &|_| false)
}

/// `current_theme_supports()` answers as PHP does with each theme active,
/// block or classic. Where core decides by more, it is refused, never wrong.
#[test]
fn theme_supports_are_php_s() {
    let rows = SUPPORTS.lines().map(|line| line.split('\t'));
    let rows: Vec<Vec<&str>> = rows.map(Iterator::collect).collect();
    let (mut answered, mut refused) = (0, Vec::new());
    let themes = [
        "ipsum",
        "twentytwentyfive",
        "twentytwentyfour",
        "twentytwentythree",
        "twentytwentytwo",
        "hyscribe-fixture-child",
        "twentytwentyone",
        "hello-elementor",
    ];
    for slug in themes {
        let of = |kind: &'static str| {
            let rows = rows.iter();
            rows.filter(move |row| row[0] == kind && row[1] == slug)
        };
        let theme = Theme::new(false);
        if hyscribe_render::theme::slugs().any(|embedded| embedded == slug) {
            let embedded = Embedded::of(&hyscribe_render::theme::load(slug, None));
            lock(&theme.0).embedded = Some(embedded);
        } else {
            theme.classic();
            // Core's own are the host's to add; `block-templates` it refuses.
            let own =
                |feature: &str| !CORE_SUPPORTS.contains(&feature) && feature != "block-templates";
            for row in of("added").filter(|row| own(row[2])) {
                let args = match hyscribe_phpser::json_decode(row[3].as_bytes()).unwrap() {
                    Value::Array(args) => args.into_iter().map(|(_, arg)| arg).collect(),
                    _ => Vec::new(),
                };
                let added = ThemeCall::AddSupport(row[2].into(), args);
                assert_eq!(theme.answer(&added), Ok(Value::Null));
            }
        }
        for row in of("supports") {
            let args = [row[2], row[3]];
            let args = if row[3].is_empty() {
                &args[..1]
            } else {
                &args[..]
            };
            match supports(&theme, args) {
                Ok(ours) => {
                    assert_eq!(ours, Value::Bool(row[4] == "1"), "{row:?}");
                    answered += 1;
                }
                Err(why) => {
                    assert_eq!(why, UNSERVED, "{row:?}");
                    refused.push(format!("{slug} {} {}", row[2], row[3]));
                }
            }
        }
    }
    // Refused: `block-templates` under a classic theme, which follows its
    // `theme.json`, and the arguments of a custom background, which has defaults.
    let known = [
        "twentytwentyone block-templates ",
        "hello-elementor block-templates ",
        "twentytwentyone custom-background ",
    ];
    let known = |refused: &String| known.iter().any(|known| refused.starts_with(known));
    assert!(refused.iter().all(known), "{refused:?}");
    assert_eq!((answered, refused.len()), (1772, 32));
}

/// What `current_theme_supports()` answers from a classic theme's setup,
/// argument by argument, and what it refuses.
#[test]
fn theme_supports_follow_the_setup() {
    let theme = Theme::new(false);
    let unserved = Err(UNSERVED.to_string());
    let (yes, no) = (Ok(Value::Bool(true)), Ok(Value::Bool(false)));
    // No theme is known in an action, or of a theme the host does not have.
    assert_eq!(supports(&theme, &["html5"]), unserved);
    theme.classic();
    assert_eq!(supports(&theme, &[]), unserved);
    let call = |args: Vec<Value>| ContextCall::Conditional("current_theme_supports".into(), args);
    let numbered = call(vec![text("html5"), Value::Int(1)]);
    assert_eq!(theme.context(&numbered, &|_| false), unserved);
    assert_eq!(supports(&theme, &["html5"]), no);
    assert_eq!(supports(&theme, &["html5", "script"]), no);
    for core in CORE_SUPPORTS {
        assert_eq!(supports(&theme, &[core]), yes, "{core}");
    }
    assert_eq!(
        CORE_SUPPORTS,
        ["core-block-patterns", "widgets-block-editor"]
    );
    // `block-templates` follows a `theme.json`, which a page's head tells.
    assert_eq!(supports(&theme, &["block-templates"]), unserved);
    let list = |items: &[&str]| {
        let items = items.iter().enumerate();
        let items = items.map(|(at, item)| (Key::Int(at as i64), text(item)));
        vec![Value::Array(items.collect())]
    };
    let add = |feature: &str, args: Vec<Value>| {
        let added = ThemeCall::AddSupport(feature.into(), args);
        assert_eq!(theme.answer(&added), Ok(Value::Null));
    };
    // Without its types `html5` takes core's defaults.
    add("html5", Vec::new());
    assert_eq!(supports(&theme, &["html5"]), yes);
    assert_eq!(supports(&theme, &["html5", "script"]), no);
    assert_eq!(supports(&theme, &["html5", "search-form"]), yes);
    // Thumbnails for some post types, then for all.
    add("post-thumbnails", list(&["page"]));
    assert_eq!(supports(&theme, &["post-thumbnails", "page"]), yes);
    assert_eq!(supports(&theme, &["post-thumbnails", "post"]), no);
    add("post-thumbnails", Vec::new());
    assert_eq!(supports(&theme, &["post-thumbnails", "post"]), yes);
    // The formats listed that WordPress knows.
    add("post-formats", list(&["aside", "bogus"]));
    assert_eq!(supports(&theme, &["post-formats", "aside"]), yes);
    assert_eq!(supports(&theme, &["post-formats", "bogus"]), no);
    assert_eq!(supports(&theme, &["post-formats", "gallery"]), no);
    // A custom logo's arguments that are set; a header's have defaults.
    add(
        "custom-logo",
        vec![array(&[
            ("width", Value::Int(100)),
            ("flex-width", Value::Bool(false)),
        ])],
    );
    assert_eq!(supports(&theme, &["custom-logo", "width"]), yes);
    assert_eq!(supports(&theme, &["custom-logo", "flex-width"]), no);
    assert_eq!(supports(&theme, &["custom-logo"]), yes);
    assert_eq!(supports(&theme, &["custom-header-uploads"]), no);
    add("custom-header", Vec::new());
    add("custom-background", Vec::new());
    assert_eq!(supports(&theme, &["custom-header"]), yes);
    // The header's arguments, over the defaults core adds.
    assert_eq!(supports(&theme, &["custom-header", "uploads"]), yes);
    assert_eq!(supports(&theme, &["custom-header-uploads"]), yes);
    assert_eq!(supports(&theme, &["custom-header", "video"]), no);
    assert_eq!(supports(&theme, &["custom-header", "nope"]), no);
    assert_eq!(
        supports(&theme, &["custom-background", "default-color"]),
        unserved
    );
    // Any other feature's argument is not looked at.
    add("align-wide", Vec::new());
    assert_eq!(supports(&theme, &["align-wide", "x"]), yes);
    assert_eq!(supports(&theme, &["nope", "x"]), no);
    // An embedded theme answers first; its logo's arguments are not exported.
    lock(&theme.0).embedded = Some(Embedded {
        features: vec!["custom-logo".into(), "html5".into()],
        html5: vec!["script".into(), "navigation-widgets".into()],
        formats: Vec::new(),
    });
    assert_eq!(supports(&theme, &["custom-logo"]), yes);
    assert_eq!(supports(&theme, &["custom-logo", "width"]), unserved);
    assert_eq!(supports(&theme, &["html5", "script"]), yes);
    assert_eq!(supports(&theme, &["html5", "navigation-widgets"]), yes);
    assert_eq!(supports(&theme, &["html5", "gallery"]), no);
    assert_eq!(supports(&theme, &["post-formats", "aside"]), no);
    assert_eq!(supports(&theme, &["align-wide"]), no);
}

/// Before a page has its head, `current_theme_supports( 'block-templates' )`
/// follows the `theme.json` of the active package or its parent, as core
/// adds the feature on `setup_theme`.
#[tokio::test(flavor = "multi_thread")]
async fn block_templates_are_known_before_the_head() {
    let config = hyscribe_testkit::fixture_database();
    let themes = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(themes.path().join("parent/public")).unwrap();
    std::fs::create_dir_all(themes.path().join("child/public")).unwrap();
    std::fs::write(themes.path().join("parent/public/theme.json"), "{}").unwrap();
    for (options, expected) in [
        ("template=parent&stylesheet=parent", true),
        ("template=parent&stylesheet=child", true),
        ("template=child&stylesheet=child", false),
    ] {
        let site = site_on(&config, options).await;
        let theme = Theme::new(false);
        theme.for_site(&site);
        theme.in_folders(themes.path(), themes.path());
        theme.classic();
        let answer = supports(&theme, &["block-templates"]);
        assert_eq!(answer, Ok(Value::Bool(expected)), "{options}");
    }
}

/// `wp_hash()` and `get_avatar_url()` need a site and no page, unlike the
/// page's own tags; `is_rtl()` needs neither.
#[tokio::test(flavor = "multi_thread")]
async fn the_site_s_values_need_no_page() {
    let config = hyscribe_testkit::fixture_database();
    let site = site_on(&config, "").await;
    let site = crate::admin::tests::salted(Arc::try_unwrap(site).ok().unwrap());
    let site = Arc::new(site);
    let theme = Theme::new(false);
    let get = |name: &str, args: Vec<Value>| {
        theme.context(&ContextCall::Get(name.into(), args), &|_| true)
    };
    let rtl = ContextCall::Conditional("is_rtl".into(), Vec::new());
    assert_eq!(theme.context(&rtl, &|_| true), Ok(Value::Bool(false)));
    assert_eq!(get("wp_hash", vec![text("a")]), Err(NO_SITE.into()));
    theme.read_from(&site);
    let hash = get("wp_hash", vec![text("admin1")]);
    assert_eq!(hash, Ok(text("d7e674056907c8ace2f2b8968f92711c")));
    let unserved = Err(UNSERVED.to_string());
    let scheme = vec![text("a"), text("nonce")];
    assert_eq!(get("wp_hash", scheme), unserved);
    let avatar = get("get_avatar_url", vec![text("a@b.test")]).unwrap();
    assert!(
        avatar
            .to_php_string()
            .starts_with(b"https://secure.gravatar.com/")
    );
    assert_eq!(
        get("get_the_excerpt", vec![Value::Int(1)]),
        Err(NO_PAGE.into())
    );
    let broken = Arc::new(crate::tests::missing_tables(Default::default()).await);
    theme.read_from(&broken);
    assert!(get("get_avatar_url", vec![Value::Int(1)]).is_err());
}

/// `current_theme_supports( 'block-templates' )` under a classic theme:
/// true when it added the feature or has a `theme.json`, as core's
/// `wp_enable_block_templates()` decides, and false otherwise.
#[tokio::test(flavor = "multi_thread")]
async fn block_templates_follow_a_classic_theme_s_json() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let answer = |json: Option<&'static [u8]>, added: bool| {
            let probe = Theme::default();
            let support = |feature: &str| probe.theme_support(feature);
            let global =
                hyscribe_render::theme::classic_global_styles((json, None), None, &support);
            let theme = Theme::default();
            theme.classic();
            if added {
                let call = ThemeCall::AddSupport("block-templates".into(), Vec::new());
                theme.answer(&call).unwrap();
            }
            theme.begin(
                (&site, &request),
                &[],
                (&untitled(), Some(Arc::new(global))),
            );
            supports(&theme, &["block-templates"])
        };
        let (yes, no) = (Ok(Value::Bool(true)), Ok(Value::Bool(false)));
        assert_eq!(answer(None, false), no);
        assert_eq!(answer(Some(br#"{"version":3}"#), false), yes);
        assert_eq!(answer(None, true), yes);
    })
    .await
    .unwrap();
}

/// `remove_theme_support()` of a classic theme: a feature it added, with
/// what its arguments added, or one core added, until core adds the block
/// widgets editor again on `after_setup_theme`; never one core keeps, nor
/// the header's and background's, nor of an embedded theme.
#[test]
fn a_classic_theme_takes_features_off() {
    let theme = Theme::new(false);
    theme.classic();
    let (yes, no) = (Ok(Value::Bool(true)), Ok(Value::Bool(false)));
    let remove = |feature: &str| theme.answer(&ThemeCall::RemoveSupport(feature.into()));
    let script = Value::Array(vec![(Key::Int(0), text("script"))]);
    let added = ThemeCall::AddSupport("html5".into(), vec![script]);
    assert_eq!(theme.answer(&added), Ok(Value::Null));
    let logo = Value::Array(vec![(Key::String(b"width".to_vec()), Value::Int(100))]);
    let logo_added = ThemeCall::AddSupport("custom-logo".into(), vec![logo.clone()]);
    assert_eq!(theme.answer(&logo_added), Ok(Value::Null));
    assert_eq!(
        theme.answer(&ThemeCall::Sidebar(array(&[]))),
        Ok(text("sidebar-1"))
    );
    assert_eq!(remove("html5"), yes);
    assert_eq!(supports(&theme, &["html5"]), no);
    assert_eq!(supports(&theme, &["html5", "script"]), no);
    assert_eq!(theme.theme_support("html5"), Value::Bool(false));
    // Another feature keeps its arguments.
    assert_eq!(
        theme.theme_support("custom-logo"),
        Value::Array(vec![(Key::Int(0), logo)])
    );
    assert_eq!(remove("html5"), no);
    assert_eq!(remove("widgets"), no);
    assert_eq!(supports(&theme, &["widgets"]), yes);
    for unserved in [
        "custom-header",
        "custom-header-uploads",
        "custom-background",
    ] {
        assert_eq!(remove(unserved), Err(UNSERVED.to_string()), "{unserved}");
    }
    assert_eq!(remove("core-block-patterns"), yes);
    assert_eq!(remove("widgets-block-editor"), yes);
    assert_eq!(remove("widgets-block-editor"), no);
    assert_eq!(supports(&theme, &["widgets-block-editor"]), no);
    assert_eq!(
        theme.theme_support("widgets-block-editor"),
        Value::Bool(false)
    );
    theme.setup_widgets_block_editor();
    assert_eq!(supports(&theme, &["widgets-block-editor"]), yes);
    assert_eq!(
        theme.theme_support("widgets-block-editor"),
        Value::Bool(true)
    );
    assert_eq!(supports(&theme, &["core-block-patterns"]), no);
    lock(&theme.0).embedded = Some(Embedded {
        features: Vec::new(),
        html5: Vec::new(),
        formats: Vec::new(),
    });
    assert_eq!(remove("align-wide"), Err(UNSERVED.to_string()));
}

/// A request reads its features from the site's theme only when that
/// embedded theme is the active one.
#[tokio::test(flavor = "multi_thread")]
async fn the_embedded_theme_answers_when_it_is_active() {
    let config = hyscribe_testkit::fixture_database();
    let site = site_on(&config, "").await;
    let theme = Theme::new(false);
    theme.for_site(&site);
    assert_eq!(
        supports(&theme, &["html5", "script"]),
        Ok(Value::Bool(true))
    );
    let mut other = Arc::try_unwrap(site).ok().unwrap();
    Arc::make_mut(&mut other.options).insert("stylesheet".into(), b"installed-theme".to_vec());
    let theme = Theme::new(false);
    theme.for_site(&other);
    assert_eq!(supports(&theme, &["html5"]), Err(UNSERVED.into()));
}

/// The request keeps the site's stored `posts_per_page`, which a main
/// query's page size is read against.
#[tokio::test(flavor = "multi_thread")]
async fn the_request_keeps_the_stored_page_size() {
    let config = hyscribe_testkit::fixture_database();
    let site = site_on(&config, "").await;
    let mut other = Arc::try_unwrap(site).ok().unwrap();
    Arc::make_mut(&mut other.options).insert("posts_per_page".into(), b"7".to_vec());
    let theme = Theme::new(false);
    assert_eq!(theme.posts_per_page(), Vec::<u8>::new());
    theme.for_site(&other);
    assert_eq!(theme.posts_per_page(), b"7".to_vec());
}

/// The request keeps whether its query asks for the user's locale. A hash
/// is never the theme's to sign.
#[test]
fn the_request_keeps_what_its_query_asks() {
    let theme = Theme::new(false);
    assert!(!theme.user_locale());
    theme.ask_user_locale();
    assert!(theme.user_locale());
    let hash = ContextCall::Hash(b"d".to_vec(), "own".into());
    assert_eq!(theme.context(&hash, &|_| false), Err(UNSERVED.into()));
}

/// An answer as text: a string as it is, a boolean or integer as PHP prints it.
fn shown(answer: Result<Value, String>) -> String {
    match answer {
        Ok(Value::String(text)) => String::from_utf8_lossy(&text).into_owned(),
        Ok(Value::Bool(is)) => is.to_string(),
        Ok(Value::Int(n)) => n.to_string(),
        other => format!("{other:?}"),
    }
}

/// Twenty Twenty-One's `comment_form()` as each role sees it is PHP's
/// (`reference/comment-form/golden.sh`).
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_comment_form_greets_the_user() {
    use crate::tests::comment_form::{as_php, cookies, form_of, form_site, golden, verifies};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = crate::tests::private_views::database().await;
    let dir = tempfile::tempdir().unwrap();
    let lines = golden(true);
    for line in &lines {
        let site = form_site(&db, dir.path(), line.options).await;
        let cookie = cookies(&site, line.role).await;
        let mut headers = axum::http::HeaderMap::new();
        if !cookie.is_empty() {
            headers.insert(axum::http::header::COOKIE, cookie.parse().unwrap());
        }
        let viewer = crate::viewer::current(&site, &headers, false).await;
        assert_eq!(viewer.is_some(), line.role != "visitor");
        let (request, _, _) = page_of(&site, &line.path).await.unwrap();
        let on = Arc::clone(&site);
        let form = tokio::task::spawn_blocking(move || {
            let theme = Theme::default();
            theme.view_as(viewer);
            theme.begin((&on, &request), &[], (&untitled(), None));
            let args = array(&[
                ("title_reply", text("Leave a comment")),
                (
                    "title_reply_before",
                    text("<h2 id=\"reply-title\" class=\"comment-reply-title\">"),
                ),
                ("title_reply_after", text("</h2>")),
            ]);
            let form = told(&theme, ThemeCall::Print("comment_form".into(), vec![args]));
            assert!(theme.end(Ok(Vec::new())).is_ok());
            form
        })
        .await
        .unwrap();
        let (ours, nonces) = as_php(form_of(&String::from_utf8(form).unwrap()));
        for (nonce, action) in &nonces {
            assert!(verifies(&site, &cookie, nonce, action).await, "{action}");
        }
        assert_eq!(ours, line.form, "{} {}", line.role, line.options);
    }
    assert_eq!(lines.len(), 18);
}

/// The extensions' asset calls on an hs-admin screen are kept and replayed
/// on the screen's own queues (SDK 0.8): registrations, enqueues, inline
/// code, script data and the helpers, styles and scripts apart, each once, a
/// style with what it depends on.
#[test]
fn admin_asset_calls_are_replayed_on_the_screen_s_queues() {
    let theme = Theme::new(true);
    let asset = |kind, handle: &str, src: &str, deps: &[&str], placement: &str| Asset {
        kind,
        handle: handle.into(),
        src: src.into(),
        deps: deps.iter().map(|dep| (*dep).into()).collect(),
        version: Some("1.0".into()),
        placement: placement.into(),
    };
    let kept = [
        asset(AssetKind::Style, "needs", "n.css", &["plain"], "all"),
        asset(AssetKind::Style, "plain", "p.css", &[], "all"),
        asset(AssetKind::Script, "foot", "f.js", &["jquery"], "true"),
        asset(AssetKind::Script, "head", "", &[], "false"),
    ];
    for one in &kept {
        theme.register_asset("plug", one).unwrap();
    }
    theme.enqueue(AssetKind::Style, "needs").unwrap();
    theme.enqueue(AssetKind::Script, "foot").unwrap();
    theme.enqueue(AssetKind::Script, "head").unwrap();
    theme
        .add_inline(AssetKind::Script, "foot", ("a();", false))
        .unwrap();
    theme
        .add_inline(AssetKind::Script, "foot", ("b();", true))
        .unwrap();
    theme
        .add_inline(AssetKind::Style, "plain", ("<style>x{}</style>", false))
        .unwrap();
    assert_eq!(
        theme.add_data(AssetKind::Script, "foot", ("strategy", "defer")),
        Ok(true)
    );
    let handle = |kind, name: &str| AssetCall::Dequeue(kind, name.into());
    let localize = AssetCall::Localize("foot".into(), "extData".into(), "[]".into());
    assert_eq!(theme.asset_call(&localize), Ok(Value::Bool(true)));
    assert_eq!(
        theme.asset_call(&handle(AssetKind::Script, "head")),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        theme.add_data(AssetKind::Script, "foot", ("fetchpriority", "low")),
        Ok(true)
    );
    let deregister = AssetCall::Deregister(AssetKind::Script, "head".into());
    assert_eq!(theme.asset_call(&deregister), Ok(Value::Bool(true)));
    let is = |kind, handle: &str, status: &str| {
        let asked = AssetCall::Is(kind, handle.into(), status.into());
        theme.asset_call(&asked).unwrap() == Value::Bool(true)
    };
    // Asked before the screen has taken a call, and of what no screen has.
    assert!(is(AssetKind::Script, "foot", "queue"));
    assert!(!is(AssetKind::Script, "head", "registered"));
    assert!(is(AssetKind::Style, "plain", "enqueued"));
    assert!(!is(AssetKind::Style, "plain", "done"));
    assert!(!is(AssetKind::Script, "common", "enqueued"));
    let mut styles = Assets::new();
    theme.admin_assets(&mut styles, true);
    theme.show_assets(styles.clone());
    assert!(is(AssetKind::Style, "plain", "enqueued"));
    assert!(is(AssetKind::Script, "foot", "enqueued"));
    assert_eq!(styles.is(false, "plain", "registered"), Some(true));
    assert_eq!(styles.is(false, "needs", "enqueued"), Some(true));
    assert_eq!(styles.is(false, "plain", "enqueued"), Some(true));
    // The next replay takes only what was called since.
    let mut later = Assets::new();
    theme.enqueue(AssetKind::Style, "needs").unwrap();
    theme.admin_assets(&mut later, true);
    assert_eq!(later.is(false, "plain", "registered"), Some(false));
    assert_eq!(later.is(false, "needs", "enqueued"), Some(true));
    let mut scripts = Assets::new();
    theme.admin_assets(&mut scripts, false);
    assert_eq!(scripts.is(true, "foot", "registered"), Some(true));
    assert_eq!(scripts.is(true, "foot", "enqueued"), Some(true));
    assert_eq!(scripts.is(true, "head", "enqueued"), Some(false));
}

/// `wp_add_inline_style()` called more than once for a handle on an hs-admin
/// screen keeps every text, in the order added, as `WP_Styles` does; code
/// that is empty or `0` is taken by none, and its `style` tags go.
#[test]
fn admin_inline_styles_of_one_handle_are_all_kept_in_order() {
    struct Plain;
    impl hyscribe_admin::assets::Urls for Plain {
        fn site_url(&self) -> String {
            "http://wp.test".into()
        }
        fn admin_url(&self, path: &str) -> String {
            format!("http://wp.test/hs-admin/{path}")
        }
        fn fill(&self, text: &str) -> String {
            text.into()
        }
    }
    let theme = Theme::new(true);
    let style = Asset {
        kind: AssetKind::Style,
        handle: "plain".into(),
        src: "p.css".into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: "all".into(),
    };
    theme.register_asset("plug", &style).unwrap();
    theme.enqueue(AssetKind::Style, "plain").unwrap();
    for css in ["<style>x{}</style>", "", "0", "y{}", ".z{color:red}"] {
        theme
            .add_inline(AssetKind::Style, "plain", (css, false))
            .unwrap();
    }
    let mut assets = Assets::new();
    theme.admin_assets(&mut assets, true);
    let printed = String::from_utf8(assets.print_admin_styles(&Plain)).unwrap();
    let expected = "<style id=\"plain-inline-css\">\nx{}\ny{}\n.z{color:red}\n/*# sourceURL=plain-inline-css */\n</style>";
    assert!(printed.contains(expected), "{printed}");
}

/// A script's data other than its `module_dependencies` is kept on the
/// admin's screen as `add_data()` keeps it: a deferred script prints
/// `defer`.
#[test]
fn admin_script_data_is_replayed_apart_from_the_module_dependencies() {
    struct Plain;
    impl hyscribe_admin::assets::Urls for Plain {
        fn site_url(&self) -> String {
            "http://wp.test".into()
        }
        fn admin_url(&self, path: &str) -> String {
            format!("http://wp.test/hs-admin/{path}")
        }
        fn fill(&self, text: &str) -> String {
            text.into()
        }
    }
    let theme = Theme::new(true);
    let script = Asset {
        kind: AssetKind::Script,
        handle: "late".into(),
        src: "l.js".into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: "true".into(),
    };
    theme.register_asset("plug", &script).unwrap();
    theme.enqueue(AssetKind::Script, "late").unwrap();
    assert_eq!(
        theme.add_data(AssetKind::Script, "late", ("strategy", "defer")),
        Ok(true)
    );
    let mut assets = Assets::new();
    theme.admin_assets(&mut assets, false);
    let printed = String::from_utf8(assets.print_footer_scripts(&Plain)).unwrap();
    assert!(printed.contains(" defer"), "{printed}");
}

/// The editor's canvas starts with the screen's registered assets and an
/// empty queue, and closing it puts the screen's queue and media back;
/// adding a style's `path` on an admin screen is taken only during
/// `enqueue_block_assets`, inside `public/`, and checks registered styles
/// alone.
#[test]
fn canvas_keeps_registered_assets_and_restores_the_screen_s_queue() {
    let theme = Theme::new(true);
    let make = |kind, handle: &str, src: &str| Asset {
        kind,
        handle: handle.into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some("1".into()),
        placement: String::new(),
    };
    theme
        .register_asset("plug", &make(AssetKind::Style, "kept-style", "a.css"))
        .unwrap();
    theme
        .register_asset("plug", &make(AssetKind::Script, "kept-script", "a.js"))
        .unwrap();
    theme.enqueue(AssetKind::Style, "kept-style").unwrap();
    theme.enqueue_media(Some(7)).unwrap();
    let path = |handle, file| theme.add_data(AssetKind::Style, handle, ("path", file));
    assert!(path("kept-style", "a.css").is_err());
    theme.set_block_assets(true);
    assert!(path("kept-style", "../a.css").is_err());
    assert_eq!(path("kept-style", "a.css"), Ok(true));
    assert_eq!(path("kept-script", "a.css"), Ok(false));
    assert_eq!(path("missing", "a.css"), Ok(false));
    theme.set_block_assets(false);
    assert!(path("kept-style", "a.css").is_err());
    let page = theme.open_canvas();
    assert_eq!(theme.media(), None);
    theme
        .register_asset("plug", &make(AssetKind::Style, "canvas-only", "c.css"))
        .unwrap();
    theme.enqueue(AssetKind::Style, "canvas-only").unwrap();
    theme.enqueue(AssetKind::Script, "kept-script").unwrap();
    let mut canvas_styles = Assets::new();
    theme.admin_assets(&mut canvas_styles, true);
    assert_eq!(
        canvas_styles.is(false, "kept-style", "registered"),
        Some(true)
    );
    assert_eq!(
        canvas_styles.is(false, "kept-style", "enqueued"),
        Some(false)
    );
    assert_eq!(
        canvas_styles.is(false, "canvas-only", "enqueued"),
        Some(true)
    );
    let mut canvas_scripts = Assets::new();
    theme.admin_assets(&mut canvas_scripts, false);
    assert_eq!(
        canvas_scripts.is(true, "kept-script", "enqueued"),
        Some(true)
    );
    theme.close_canvas(page);
    assert_eq!(theme.media(), Some(Some(7)));
    let mut screen_styles = Assets::new();
    theme.admin_assets(&mut screen_styles, true);
    assert_eq!(
        screen_styles.is(false, "kept-style", "enqueued"),
        Some(true)
    );
    assert_eq!(
        screen_styles.is(false, "canvas-only", "registered"),
        Some(false)
    );
    let mut screen_scripts = Assets::new();
    theme.admin_assets(&mut screen_scripts, false);
    assert_eq!(
        screen_scripts.is(true, "kept-script", "registered"),
        Some(true)
    );
    assert_eq!(
        screen_scripts.is(true, "kept-script", "enqueued"),
        Some(false)
    );
}

/// A script of another site is registered where its host is approved for
/// the kind of page asked, printed with the address as given (and `ver`
/// joined as `add_query_arg()` joins it), and refused where it is not.
#[test]
fn a_remote_script_is_registered_only_for_the_page_its_host_is_approved_for() {
    struct Plain;
    impl hyscribe_admin::assets::Urls for Plain {
        fn site_url(&self) -> String {
            "http://wp.test".into()
        }
        fn admin_url(&self, path: &str) -> String {
            format!("http://wp.test/hs-admin/{path}")
        }
        fn fill(&self, text: &str) -> String {
            text.into()
        }
    }
    let script = |handle: &str, src: &str| Asset {
        kind: AssetKind::Script,
        handle: handle.into(),
        src: src.into(),
        deps: Vec::new(),
        version: Some("1.0".into()),
        placement: "true".into(),
    };
    let admin = Theme::new(true);
    let one = script("far", "https://cdn.example.com/a.js?x=1&y=2");
    let refused = Err("its host is not approved for this kind of page".to_string());
    assert_eq!(
        admin.register_remote_asset("plug", &one, true, false),
        refused
    );
    assert_eq!(
        admin.register_remote_asset("plug", &one, true, true),
        Ok(())
    );
    admin.enqueue(AssetKind::Script, "far").unwrap();
    let mut assets = Assets::new();
    admin.admin_assets(&mut assets, false);
    let printed = String::from_utf8(assets.print_footer_scripts(&Plain)).unwrap();
    assert!(
        printed.contains("src=\"https://cdn.example.com/a.js?x=1&#038;y=2&#038;ver=1.0\""),
        "{printed}"
    );
    let front = Theme::default();
    assert_eq!(
        front.register_remote_asset("plug", &one, false, true),
        refused
    );
    assert_eq!(
        front.register_remote_asset("plug", &one, true, false),
        Ok(())
    );
    let is = AssetCall::Is(AssetKind::Script, "far".into(), "registered".into());
    assert_eq!(front.asset_call(&is), Ok(Value::Bool(true)));
    let style = Asset {
        kind: AssetKind::Style,
        ..script("farstyle", "https://cdn.example.com/a.css")
    };
    assert_eq!(
        front.register_remote_asset("plug", &style, true, false),
        Ok(())
    );
    let is = AssetCall::Is(AssetKind::Style, "farstyle".into(), "registered".into());
    assert_eq!(front.asset_call(&is), Ok(Value::Bool(true)));
}

/// `reference/editor-style/golden.sh`.
const EDITOR_STYLE: &str = include_str!("../../../tests/golden/editor-style.tsv");

/// Copies the folder `from` into `to`.
fn copy_folder(from: &std::path::Path, to: &std::path::Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy_folder(&entry.path(), &target),
            false => drop(std::fs::copy(entry.path(), target).unwrap()),
        }
    }
}

/// The stylesheets of `add_editor_style()` reach the block editor as
/// `get_block_editor_theme_styles()` gives them: files of the theme or its
/// parent that exist, in order, with the theme's support `editor-styles`
/// and none from another site.
#[tokio::test(flavor = "multi_thread")]
async fn editor_styles_are_the_theme_s_files_as_php_gives_them() {
    let themes = tempfile::tempdir().unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = source.join("../../reference/editor-style/themes");
    for slug in ["hs-editor", "hs-editor-child"] {
        copy_folder(&source.join(slug), &themes.path().join(slug).join("public"));
    }
    let mut cases = 0;
    for stylesheet in ["hs-editor", "hs-editor-child"] {
        let options = format!("template=hs-editor&stylesheet={stylesheet}");
        let site = site_on(&hyscribe_testkit::fixture_database(), &options).await;
        let folder = themes.path().to_path_buf();
        cases += tokio::task::spawn_blocking(move || {
            let mut cases = 0;
            for line in EDITOR_STYLE.lines() {
                let fields: Vec<&str> = line.split('\t').collect();
                let &[name, sheet, _, supports, styles, php] = fields.as_slice() else {
                    panic!("{line}");
                };
                if sheet != site.option("stylesheet") {
                    continue;
                }
                let theme = Theme::default();
                theme.for_site(&site);
                theme.in_folders(&folder, &folder);
                if supports == "1" {
                    theme.support("editor-styles");
                }
                let files = styles.split(',').filter(|file| !file.is_empty());
                let files: Vec<String> = files.map(String::from).collect();
                theme.answer(&ThemeCall::EditorStyle(files)).unwrap();
                let made: Vec<String> = theme
                    .editor_styles("%site%")
                    .iter()
                    .map(|(css, base)| format!("{}@{base}", hyscribe_phpser::bin2hex(css)))
                    .collect();
                assert_eq!(made.join(";"), php, "{name}");
                cases += 1;
            }
            cases
        })
        .await
        .unwrap();
    }
    assert_eq!(cases, 10);
    assert!(Theme::default().editor_styles("%site%").is_empty());
}

/// The editor styles are bounded in number and together in bytes: the first
/// past the bound ends the list.
#[test]
fn editor_styles_past_the_bounds_are_left_out() {
    let themes = tempfile::tempdir().unwrap();
    let public = themes.path().join("kite/public");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("most.css"), vec![b' '; EDITOR_STYLE_BYTES - 1]).unwrap();
    std::fs::write(public.join("one.css"), "a").unwrap();
    std::fs::write(public.join("none.css"), "").unwrap();
    let sizes = |files: Vec<&str>| -> Vec<usize> {
        let theme = Theme::default();
        lock(&theme.0).themes = ["kite".into(), "kite".into()];
        theme.in_folders(themes.path(), themes.path());
        theme.support("editor-styles");
        let files = files.into_iter().map(String::from).collect();
        theme.answer(&ThemeCall::EditorStyle(files)).unwrap();
        let styles = theme.editor_styles("");
        styles.iter().map(|(css, _)| css.len()).collect()
    };
    let most = EDITOR_STYLE_BYTES - 1;
    assert_eq!(
        sizes(vec!["most.css", "gone.css", "one.css", "none.css"]),
        [most, 1, 0]
    );
    assert_eq!(
        sizes(vec!["most.css", "one.css", "one.css", "none.css"]),
        [most, 1]
    );
    assert_eq!(
        sizes(vec!["none.css"; EDITOR_STYLES + 1]).len(),
        EDITOR_STYLES
    );
}

/// `reference/block-styles/golden.sh`.
const BLOCK_STYLES: &str = include_str!("../../../tests/golden/block-styles.tsv");

/// The answer to a GET of `uri` with `headers`.
async fn asked(site: &Arc<Site>, uri: &str, headers: &[(&str, &str)]) -> String {
    let mut request = axum::http::Request::builder()
        .uri(uri)
        .header(axum::http::header::HOST, "127.0.0.1:8081");
    for &(name, value) in headers {
        request = request.header(name, value);
    }
    let request = request.body(axum::body::Body::empty()).unwrap();
    let answer = tower::ServiceExt::oneshot(crate::live(site.clone()), request);
    crate::admin::tests::page_of(answer.await.unwrap()).await
}

/// The block styles a classic theme registers are in the REST API's block
/// types and in the block editor's script, as PHP gives Twenty Twenty-One's
/// and a few more, without the built in theme's.
#[tokio::test(flavor = "multi_thread")]
async fn block_styles_reach_the_editor_and_the_rest_api_as_php_s() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let calls = BLOCK_STYLES
        .lines()
        .filter_map(|line| line.strip_prefix("call\t"));
    let note = format!("styles\n{}", calls.collect::<Vec<_>>().join("\n"));
    let note = note.replace('\\', "\\\\").replace('\'', "\\'");
    let active = format!(
        "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        INSERT INTO wp_options (option_name, option_value, autoload) \
        VALUES ('ext_note', '{note}', 'auto')"
    );
    let db = content_db(&active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(crate::admin::tests::salted(site).with_sessions(sessions));
    let cookie = crate::tests::private_views::logged_in(&site, "admin").await;
    let nonce = crate::admin::tests::session_nonce(&site, &cookie, "wp_rest").await;
    let headers = [("cookie", cookie.as_str()), ("x-wp-nonce", nonce.as_str())];
    let mut blocks = 0;
    for line in BLOCK_STYLES
        .lines()
        .filter_map(|line| line.strip_prefix("styles\t"))
    {
        let (block, php) = line.split_once('\t').unwrap();
        let uri = format!("/?rest_route=/wp/v2/block-types/{block}&_fields=styles");
        let answer = asked(&site, &uri, &headers).await;
        assert_eq!(answer, format!("{{\"styles\":{php}}}"), "{block}");
        blocks += 1;
    }
    assert_eq!(blocks, 4);
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let site = Arc::new(Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let setup = async { crate::extensions::after_setup_theme(&running.theme) };
    hyscribe_model::hooks::within(Some(crate::extensions::dispatch(&running)), setup).await;
    let ours = tokio::task::spawn_blocking(move || {
        let login = crate::login::LoginReads::new(&site, tokio::runtime::Handle::current(), 0);
        let admin = crate::admin::Admin::new(&login, &site, hyscribe_model::User::default());
        let styles = hyscribe_admin::page::PageSite::extension_block_styles(&admin);
        hyscribe_admin::editor::page::block_styles_script(&site.theme, styles)
    });
    let script = BLOCK_STYLES
        .lines()
        .find_map(|line| line.strip_prefix("script\t"));
    let script = hyscribe_phpser::json_decode(script.unwrap().as_bytes()).unwrap();
    let script = String::from_utf8(script.to_php_string()).unwrap();
    let (script, _) = script.split_once("\n//# sourceURL").unwrap();
    assert_eq!(ours.await.unwrap(), script);
}

/// The patterns and categories a theme package's `init` registers are in
/// the REST API's lists after core's, in the place of core's of that name.
#[tokio::test(flavor = "multi_thread")]
async fn patterns_of_a_theme_s_init_reach_the_rest_api() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_note', \
        'patterns\ncategory\thyscribe\t{\"label\":\"Own\"}\ncategory\ttext\t{\"label\":\"Words\"}\n\
        pattern\thyscribe/a\t{\"title\":\"A\",\"categories\":[\"hyscribe\"],\"content\":\"<p>a</p>\"}', 'auto')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(crate::admin::tests::salted(site).with_sessions(sessions));
    let cookie = crate::tests::private_views::logged_in(&site, "admin").await;
    let nonce = crate::admin::tests::session_nonce(&site, &cookie, "wp_rest").await;
    let headers = [("cookie", cookie.as_str()), ("x-wp-nonce", nonce.as_str())];
    let read = async |route: &str| {
        let uri = format!("/?rest_route=/wp/v2/block-patterns/{route}");
        asked(&site, &uri, &headers).await
    };
    let categories = read("categories&_fields=name,label").await;
    assert!(
        categories.ends_with(",{\"name\":\"hyscribe\",\"label\":\"Own\"}]"),
        "{categories}"
    );
    assert_eq!(categories.matches("{\"name\":\"text\"").count(), 1);
    assert!(categories.contains("{\"name\":\"text\",\"label\":\"Words\"}"));
    let patterns = read("patterns&_fields=name,content,categories").await;
    let own =
        "{\"name\":\"hyscribe\\/a\",\"content\":\"<p>a<\\/p>\",\"categories\":[\"hyscribe\"]}";
    assert!(patterns.contains(own), "{patterns}");
}

/// Tags and blocks a theme's `init` renders between its registrations leave
/// none of the later ones out, and its blocks find the patterns before them.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_registers_after_the_tags_its_init_calls() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let listed = [
        "tags",
        r#"pattern	hyscribe/a	{"title":"A","content":"<p>a</p>"}"#,
        r#"rendered	hyscribe/first	<!-- wp:pattern {"slug":"hyscribe/a"} /-->"#,
        r#"pattern	hyscribe/b	{"title":"B","content":"<p>b</p>"}"#,
        r#"rendered	hyscribe/second	<!-- wp:pattern {"slug":"hyscribe/b"} /-->"#,
        r#"category	hyscribe	{"label":"Own"}"#,
        r#"style	core/button	{"name":"late","label":"Late"}"#,
        "support	align-wide",
    ];
    let active = format!(
        "UPDATE wp_options SET option_value = 'hyscribe-theme' \
         WHERE option_name IN ('template', 'stylesheet'); \
         INSERT INTO wp_options (option_name, option_value, autoload) \
         VALUES ('ext_note', 'patterns\n{}', 'auto')",
        listed.join("\n")
    );
    let db = content_db(&active).await;
    let dir = tempfile::tempdir().unwrap();
    // An instrumented build renders the patterns on `init` in more than 50 ms.
    let manifest = format!("{TEST_THEME}\n[limits]\ncall_ms = 500\nrequest_ms = 2000\n");
    let (site, _) = with_theme_manifest(&db, dir.path(), &manifest).await;
    let site = Arc::try_unwrap(site).ok().unwrap();
    let sessions = hyscribe_auth::sessions::Sessions::new(dir.path());
    let site = Arc::new(crate::admin::tests::salted(site).with_sessions(sessions));
    let cookie = crate::tests::private_views::logged_in(&site, "admin").await;
    let nonce = crate::admin::tests::session_nonce(&site, &cookie, "wp_rest").await;
    let headers = [("cookie", cookie.as_str()), ("x-wp-nonce", nonce.as_str())];
    let read = async |route: &str| {
        let uri = format!("/?rest_route=/wp/v2/{route}");
        asked(&site, &uri, &headers).await
    };
    let patterns = read("block-patterns/patterns&_fields=name,content").await;
    for (name, content) in [("a", "a"), ("first", "a"), ("b", "b"), ("second", "b")] {
        let own = format!("{{\"name\":\"hyscribe\\/{name}\",\"content\":\"<p>{content}<\\/p>\"}}");
        assert!(patterns.contains(&own), "{own} in {patterns}");
    }
    let categories = read("block-patterns/categories&_fields=name,label").await;
    assert!(categories.contains("{\"name\":\"hyscribe\",\"label\":\"Own\"}"));
    let styles = read("block-types/core/button&_fields=styles").await;
    assert!(styles.contains("\"late\""), "{styles}");
    let themes = read("themes&status=active&_fields=theme_supports").await;
    assert!(themes.contains("\"align-wide\":true"), "{themes}");
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    let site = Arc::new(Site {
        running: Some(running.clone()),
        ..site
    });
    running.theme.read_from(&site);
    let setup = async { crate::extensions::after_setup_theme(&running.theme) };
    hyscribe_model::hooks::within(Some(crate::extensions::dispatch(&running)), setup).await;
    assert!(running.packaged.get().is_none(), "kept from the start");
    let html = running.theme.do_blocks(b"<p>x</p>", Duration::from_secs(5));
    assert_eq!(html.ok().unwrap(), b"<p>x</p>");
    assert!(
        running.packaged.get().is_some(),
        "built again for each call"
    );
}

/// What writes the site or the Customizer is asked of the request, and the
/// theme's own state answers none of it.
#[test]
fn a_theme_s_state_answers_no_write() {
    use hyscribe_ext::CustomizeKind::Section;
    let theme = Theme::default();
    let writes = [
        ThemeCall::SetMod("ext".into(), Value::Int(1)),
        ThemeCall::RemoveMod("ext".into()),
        ThemeCall::Customize(Section, "ext".into(), Value::Null, Vec::new()),
        ThemeCall::Uncustomize(Section, "ext".into()),
    ];
    for call in &writes {
        assert_eq!(theme.answer(call), Err(UNSERVED.into()), "{call:?}");
    }
}

/// A block style the registry of PHP refuses, one that carries CSS, a name
/// that is no block type's and one past the bound are errors.
#[test]
fn block_styles_are_held_to_their_bounds() {
    let theme = Theme::default();
    let register = |block: &str, properties: &str| {
        let properties = hyscribe_phpser::json_decode(properties.as_bytes()).unwrap();
        theme.answer(&ThemeCall::BlockStyle(block.into(), properties))
    };
    let refused = |why: &str| Err(why.to_string());
    let name = "a block style's name is a string without spaces";
    for properties in ["{}", "{\"name\":3}", "{\"name\":\"a b\"}"] {
        assert_eq!(register("core/a", properties), refused(name));
    }
    for block in ["a' b", "a\\b", "<b>"] {
        let why = format!("{block} is not a block type's name");
        assert_eq!(register(block, "{\"name\":\"a\"}"), Err(why));
    }
    for key in ["inline_style", "style_handle", "style_data"] {
        let properties = format!("{{\"name\":\"a\",\"{key}\":\"x\"}}");
        let why = format!("a block style's {key} is not served by this host yet");
        assert_eq!(register("core/a", &properties), Err(why));
    }
    assert_eq!(theme.registered_block_styles(), (false, Vec::new()));
    let numbered = |n: usize| format!("{{\"name\":\"s{n}\"}}");
    for n in 0..256 {
        assert_eq!(register("core/a_1-b", &numbered(n)), Ok(Value::Null));
    }
    assert_eq!(
        register("core/b", &numbered(0)),
        refused("a request registers at most 256 block styles")
    );
    // One of a name registered before takes no more room.
    let again = "{\"name\":\"s255\",\"label\":\"Again\"}";
    assert_eq!(register("core/a_1-b", again), Ok(Value::Null));
    let (_, held) = theme.registered_block_styles();
    assert_eq!(held.len(), 256);
    let label = |at: usize| held[at].1.get_str("label").map(Value::to_php_string);
    assert_eq!(label(0), Some(b"s0".to_vec()));
    assert_eq!(label(255), Some(b"Again".to_vec()));
}

/// Under an extension theme a block style's CSS and handle are served, and
/// patterns and their categories are taken as PHP's registries take them.
#[test]
fn an_extension_theme_registers_patterns_and_styles_with_css() {
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let theme = Theme::default();
    let pattern = |name: &str, args: &str| {
        of(
            "t",
            &theme,
            &ThemeCall::BlockPattern(name.into(), json(args)),
        )
    };
    let category = |name: &str, args: &str| {
        of(
            "t",
            &theme,
            &ThemeCall::PatternCategory(name.into(), json(args)),
        )
    };
    let refused = |why: &str| Err(why.to_string());
    let hero = "{\"name\":\"other\",\"title\":\"Hero\",\"content\":\"<p>a</p>\"}";
    lock(&theme.0).classic = true;
    lock(&theme.0).themes = ["t".into(), String::new()];

    let strings = "a pattern's title and content are strings";
    for args in [
        "{}",
        "{\"title\":\"a\"}",
        "{\"content\":\"a\"}",
        "{\"title\":1,\"content\":\"a\"}",
        "{\"title\":\"a\",\"content\":null}",
    ] {
        assert_eq!(pattern("t/a", args), refused(strings), "{args}");
    }
    let file = "{\"title\":\"a\",\"content\":\"a\",\"filePath\":\"/etc/passwd\"}";
    let path = "a pattern's filePath is not read: give its content";
    assert_eq!(pattern("t/a", file), refused(path));
    assert_eq!(pattern("t/hero", hero), Ok(Value::Null));
    assert_eq!(pattern("t/two", hero), Ok(Value::Null));
    let again = "{\"title\":\"Again\",\"content\":\"b\"}";
    assert_eq!(pattern("t/hero", again), Ok(Value::Null));
    assert_eq!(category("t", "{\"label\":\"T\"}"), Ok(Value::Null));
    assert_eq!(
        category("u", "{\"label\":\"U\",\"name\":\"v\"}"),
        Ok(Value::Null)
    );
    assert_eq!(category("w", "[]"), Ok(Value::Null));

    let style = |args: &str| theme.answer(&ThemeCall::BlockStyle("acme/box".into(), json(args)));
    let boxed = "{\"name\":\"boxed\",\"inline_style\":\"a{}\",\"style_handle\":\"h\"}";
    assert_eq!(style(boxed), Ok(Value::Null));
    let data = "a block style's style_data is not served by this host yet";
    assert_eq!(style("{\"name\":\"b\",\"style_data\":{}}"), refused(data));

    let registers = theme.registers();
    let held = |list: &[(String, Value)]| -> Vec<(String, String)> {
        let entry = |(name, value): &(String, Value)| {
            let value = String::from_utf8(hyscribe_phpser::json_encode(value).unwrap());
            (name.clone(), value.unwrap())
        };
        list.iter().map(entry).collect()
    };
    let named = |name: &str, json: &str| (name.to_string(), json.to_string());
    let expected = [
        named(
            "t/hero",
            "{\"title\":\"Again\",\"content\":\"b\",\"name\":\"t\\/hero\"}",
        ),
        named(
            "t/two",
            "{\"name\":\"t\\/two\",\"title\":\"Hero\",\"content\":\"<p>a<\\/p>\"}",
        ),
    ];
    assert_eq!(held(&registers.patterns), expected);
    let expected = [
        named("t", "{\"name\":\"t\",\"label\":\"T\"}"),
        named("u", "{\"name\":\"v\",\"label\":\"U\"}"),
        named("w", "{\"name\":\"w\"}"),
    ];
    assert_eq!(held(&registers.categories), expected);
    let labelled =
        "{\"name\":\"boxed\",\"inline_style\":\"a{}\",\"style_handle\":\"h\",\"label\":\"boxed\"}";
    assert_eq!(held(&registers.block_styles), [named("acme/box", labelled)]);
}

/// The answer to a pattern call of the extension `slug`.
fn of(slug: &str, theme: &Theme, call: &ThemeCall) -> Result<Value, String> {
    theme.pattern_call(slug, call).unwrap()
}

/// A plugin's patterns are its own: the theme's and another plugin's names
/// are refused, core's are replaced and taken out, and a name taken out is
/// free again.
#[test]
fn a_plugin_s_patterns_are_its_own() {
    let theme = Theme::default();
    lock(&theme.0).classic = true;
    lock(&theme.0).themes = ["t".into(), String::new()];
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
    let hero = "{\"title\":\"Hero\",\"content\":\"a\"}";
    let add = |slug: &str, name: &str| {
        of(
            slug,
            &theme,
            &ThemeCall::BlockPattern(name.into(), json(hero)),
        )
    };
    let remove = |slug: &str, name: &str, category: bool| {
        of(
            slug,
            &theme,
            &ThemeCall::UnregisterPattern(name.into(), category),
        )
    };
    let (yes, no) = (Ok(Value::Bool(true)), Ok(Value::Bool(false)));
    let refused = |why: &str| Err(why.to_string());
    assert_eq!(add("t", "t/hero"), Ok(Value::Null));
    assert_eq!(add("a", "a/hero"), Ok(Value::Null));
    let themes = refused("the block pattern t/hero is the theme's");
    assert_eq!(add("a", "t/hero"), themes.clone().map(|()| Value::Null));
    assert_eq!(remove("a", "t/hero", false), themes.map(|()| Value::Null));
    let others = refused("the block pattern a/hero is a's");
    assert_eq!(add("b", "a/hero"), others.clone().map(|()| Value::Null));
    assert_eq!(remove("b", "a/hero", false), others.map(|()| Value::Null));
    assert_eq!(lock(&theme.0).plugin_patterns.patterns.len(), 1);
    assert_eq!(remove("a", "a/hero", false), yes);
    assert_eq!(remove("a", "a/hero", false), no);
    assert_eq!(add("b", "a/hero"), Ok(Value::Null));
    // The theme takes out its own.
    assert_eq!(remove("t", "t/hero", false), yes);
    assert_eq!(remove("t", "t/hero", false), no);
    // Core's once, and back under the plugin's name.
    let standard = "core/query-standard-posts";
    assert_eq!(remove("a", standard, false), yes);
    assert_eq!(remove("a", standard, false), no);
    assert_eq!(add("a", standard), Ok(Value::Null));
    assert_eq!(remove("a", standard, false), yes);
    assert_eq!(remove("a", "text", true), yes);
    assert_eq!(remove("a", "text", true), no);
    assert_eq!(remove("a", "none", true), no);
    let own = ThemeCall::PatternCategory("own".into(), Value::Null);
    assert_eq!(of("a", &theme, &own), Ok(Value::Null));
    assert_eq!(remove("a", "own", true), yes);
    assert!(lock(&theme.0).plugin_patterns.categories.is_empty());
    assert_eq!(theme.pattern_call("a", &ThemeCall::HavePosts), None);
    // Next to the one of the other plugin.
    for n in 1..MOST_PATTERNS {
        assert_eq!(add("a", &format!("a/{n}")), Ok(Value::Null));
    }
    let full = refused("a request registers at most 256 block patterns");
    assert_eq!(add("a", "a/more"), full.map(|()| Value::Null));
}

/// A derived state is one closure at a path of its store, the last given
/// its callback; a page holds and runs a bounded number of them.
#[tokio::test(flavor = "multi_thread")]
async fn derived_states_are_bounded() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let derive = |path: &str, callback: u32| theme.derive(("a", callback), "a", path);
        assert!(derive("x", 1).is_err());
        theme.begin((&site, &request), &[], (&untitled(), None));
        let run = |namespace: &str, path: &str| {
            let none = Value::Null;
            theme.derivation(&Derived {
                namespace: namespace.as_bytes(),
                path: path.as_bytes(),
                contexts: &none,
                element: &none,
            })
        };
        assert_eq!(derive("x.y", 1), Ok(()));
        assert_eq!(derive("x.y", 2), Ok(()));
        assert_eq!(run("a", "x.y"), Some(("a".into(), 2)));
        assert_eq!(run("a", "x"), None);
        assert_eq!(run("b", "x.y"), None);
        // Read after each closure of a page: the same state, not a copy.
        let state = theme.seeded().state;
        assert!(Arc::ptr_eq(&state, &theme.seeded().state));
        let json = hyscribe_phpser::json_encode(&Value::Array(state.to_vec())).unwrap();
        assert_eq!(json, br#"{"a":{"x":{"y":{}}}}"#);
        for n in 1..256 {
            assert_eq!(derive(&format!("n{n}"), 0), Ok(()));
        }
        let full = Err("a page holds at most 256 derived states".to_string());
        assert_eq!(derive("more", 0), full);
        assert_eq!(derive("x.y", 3), Ok(()));
        for _ in 3..10_000 {
            assert!(run("a", "x.y").is_some());
        }
        assert_eq!(run("a", "x.y"), None);
    })
    .await
    .unwrap();
}

/// The patterns, their categories and the block styles of a request are
/// bounded in number, and together in size.
#[test]
fn a_theme_s_registrations_are_bounded() {
    let theme = Theme::default();
    lock(&theme.0).classic = true;
    lock(&theme.0).themes = ["t".into(), String::new()];
    let sized = |size: usize| {
        let content = Value::String(vec![b'a'; size]);
        let mut args = Value::Array(Vec::new());
        wp_array_set(&mut args, &["title"], Value::String(b"a".to_vec()));
        wp_array_set(&mut args, &["content"], content);
        args
    };
    let register =
        |name: String, size: usize| of("t", &theme, &ThemeCall::BlockPattern(name, sized(size)));
    for n in 0..256 {
        assert_eq!(register(format!("t/{n}"), 0), Ok(Value::Null));
        let category = ThemeCall::PatternCategory(format!("{n}"), Value::Null);
        assert_eq!(of("t", &theme, &category), Ok(Value::Null));
    }
    let many = Err("a request registers at most 256 block patterns".to_string());
    assert_eq!(register("t/more".into(), 0), many);
    assert_eq!(register("t/0".into(), 1), Ok(Value::Null));
    let more = ThemeCall::PatternCategory("more".into(), Value::Null);
    let many = Err("a request registers at most 256 pattern categories".to_string());
    assert_eq!(of("t", &theme, &more), many);

    // `{"title":"a","content":"","name":"t\/0"}` around the content.
    let around = 40;
    let left = (4 << 20) - lock(&theme.0).registered_bytes;
    let full = Err("a request registers at most 4 MiB of patterns and block styles".to_string());
    assert_eq!(register("t/0".into(), left - around + 1), full);
    assert_eq!(register("t/0".into(), left - around), Ok(Value::Null));
    assert_eq!(lock(&theme.0).registered_bytes, 4 << 20);
    let style = hyscribe_phpser::json_decode(b"{\"name\":\"a\"}").unwrap();
    assert_eq!(
        theme.answer(&ThemeCall::BlockStyle("a/b".into(), style)),
        full
    );
    assert_eq!(of("t", &theme, &more), full);
    // A plugin's patterns count in the same size.
    let own = ThemeCall::BlockPattern("plug/one".into(), sized(0));
    assert_eq!(of("plug", &theme, &own), full);
}

/// The editors load the stylesheets the registered block styles name, one
/// no extension registered left out.
#[test]
fn the_editors_enqueue_the_block_styles_handles() {
    let theme = Theme::default();
    lock(&theme.0).classic = true;
    let asset = Asset {
        kind: AssetKind::Style,
        handle: "quote".into(),
        src: "q.css".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    theme.register_asset("plug", &asset).unwrap();
    for (block, args) in [
        ("core/a", "{\"name\":\"a\"}"),
        ("core/a", "{\"name\":\"b\",\"style_handle\":\"\"}"),
        ("core/a", "{\"name\":\"c\",\"style_handle\":\"none\"}"),
        ("core/b", "{\"name\":\"d\",\"style_handle\":\"quote\"}"),
    ] {
        let args = hyscribe_phpser::json_decode(args.as_bytes()).unwrap();
        let call = ThemeCall::BlockStyle(block.into(), args);
        assert_eq!(theme.answer(&call), Ok(Value::Null));
    }
    let enqueued = |name: &str| {
        let is = AssetCall::Is(AssetKind::Style, name.into(), "enqueued".into());
        theme.asset_call(&is)
    };
    assert_eq!(enqueued("quote"), Ok(Value::Bool(false)));
    theme.enqueue_block_styles();
    assert_eq!(enqueued("quote"), Ok(Value::Bool(true)));
    assert_eq!(enqueued("none"), Ok(Value::Bool(false)));
}

/// A page's style helpers answer as PHP does: a style of an extension is
/// deregistered once, a handle no one registered is refused, and a
/// `wp_style_is()` status that WordPress has none for is not served; the
/// script helpers refuse core's handles, which stay registered.
#[test]
fn style_and_script_helpers_refuse_what_is_not_registered() {
    let theme = Theme::default();
    let style = Asset {
        kind: AssetKind::Style,
        handle: "plain".into(),
        src: "p.css".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    theme.register_asset("plug", &style).unwrap();
    let registered = |name: &str| AssetCall::Is(AssetKind::Style, name.into(), "registered".into());
    assert_eq!(
        theme.asset_call(&registered("plain")),
        Ok(Value::Bool(true))
    );
    assert_eq!(
        theme.asset_call(&registered("other")),
        Ok(Value::Bool(false))
    );
    let deregister = |kind, name: &str| AssetCall::Deregister(kind, name.into());
    assert_eq!(
        theme.asset_call(&deregister(AssetKind::Style, "plain")),
        Ok(Value::Null)
    );
    assert_eq!(
        theme.asset_call(&deregister(AssetKind::Style, "plain")),
        Err(UNSERVED.into())
    );
    assert_eq!(
        theme.asset_call(&deregister(AssetKind::Script, "never")),
        Ok(Value::Null)
    );
    assert_eq!(
        theme.asset_call(&deregister(AssetKind::Script, "jquery")),
        Err(UNSERVED.into())
    );
    let is = AssetCall::Is(AssetKind::Style, "plain".into(), "to_do".into());
    assert_eq!(theme.asset_call(&is), Err(UNSERVED.into()));
    // With no page rendering, there is no queue to take a style from.
    let dequeue = AssetCall::Dequeue(AssetKind::Style, "plain".into());
    assert_eq!(theme.asset_call(&dequeue), Ok(Value::Null));
}

/// The text helpers of the `context` call read the site's options, so they
/// need a site: none refuses, one answers as PHP's `sanitize_text_field()`.
#[tokio::test(flavor = "multi_thread")]
async fn context_helpers_need_a_site() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let call = ContextCall::Get(
            "sanitize_text_field".into(),
            vec![Value::String(b" <b>a</b>  b ".to_vec())],
        );
        assert_eq!(theme.context(&call, &|_| false), Err(NO_SITE.into()));
        let url = ContextCall::Get(urls::NAMES[0].into(), Vec::new());
        assert_eq!(theme.context(&url, &|_| false), Err(NO_SITE.into()));
        let ssl = ContextCall::Conditional("is_ssl".into(), Vec::new());
        assert_eq!(theme.context(&ssl, &|_| false), Err(NO_SITE.into()));
        let size = |args: &[&str]| {
            let json = |arg: &&str| hyscribe_phpser::json_decode(arg.as_bytes()).unwrap();
            let args = args.iter().map(json).collect();
            let name = "wp_get_typography_font_size_value".into();
            theme.context(&ContextCall::Get(name, args), &|_| false)
        };
        let preset = r#"{"size":"20px"}"#;
        assert_eq!(size(&[preset]), Err(NO_SITE.into()));
        theme.read_from(&site);
        assert_eq!(
            theme.context(&call, &|_| false),
            Ok(Value::String(b"a b".to_vec()))
        );
        // `$settings` of false is `typography.fluid` off.
        assert_eq!(size(&[preset, "false"]), Ok(text("20px")));
        let fluid = size(&[preset, "true"]);
        assert_eq!(fluid, size(&[preset, r#"{"typography":{"fluid":true}}"#]));
        assert_ne!(fluid, Ok(text("20px")));
        assert_eq!(size(&[r#"{"name":"none"}"#]), Ok(Value::Null));
        for refused in [&["1"][..], &[preset, "1"], &[preset, "true", "1"], &[]] {
            assert_eq!(size(refused), Err(UNSERVED.into()), "{refused:?}");
        }
        // On a classic page the page's own global settings.
        for fluid in [false, true] {
            let json =
                format!(r##"{{"version":3,"settings":{{"typography":{{"fluid":{fluid},"fontFamilies":[{{"name":"K","slug":"k","fontFamily":"K, serif","fontFace":[{{"fontFamily":"K","src":["file:./fonts/k.woff2"]}}]}}]}}}}}}"##);
            let global = hyscribe_render::theme::classic_global_styles(
                (Some(json.as_bytes()), None),
                None,
                &|_: &str| Value::Bool(false),
            );
            let head = (&untitled(), Some(Arc::new(global)));
            theme.begin((&site, &request), &hello_files(), head);
            assert_eq!(size(&[preset]) == Ok(text("20px")), !fluid);
            let head = told(&theme, ThemeCall::Print("wp_head".into(), Vec::new()));
            let head = String::from_utf8(head).unwrap();
            assert!(head.contains("/fonts/k.woff2"), "{head}");
        }
    })
    .await
    .unwrap();
}

/// A theme's own file is one inside its package's `public/`, named plainly.
#[test]
fn a_theme_s_own_file_is_in_its_package() {
    let themes = tempfile::tempdir().unwrap();
    let fonts = themes.path().join("shop/public/fonts");
    std::fs::create_dir_all(&fonts).unwrap();
    std::fs::write(fonts.join("a.woff2"), "a").unwrap();
    std::fs::write(themes.path().join("shop/hidden.woff2"), "a").unwrap();
    let own = |slug: &str, path: &str| own_file(themes.path(), slug, path);
    assert!(own("shop", "fonts/a.woff2"));
    for path in [
        "fonts",
        "fonts/b.woff2",
        "../hidden.woff2",
        "fonts//a.woff2",
        "./fonts/a.woff2",
        "",
    ] {
        assert!(!own("shop", path), "{path}");
    }
    assert!(!own("other", "fonts/a.woff2"));
}

/// A child theme's component holds its parent's code: the files the child's
/// package has are linked under the child, the others under its parent.
#[tokio::test(flavor = "multi_thread")]
async fn a_child_theme_links_its_parent_s_files_under_the_parent() {
    let options = "template=hello-elementor&stylesheet=hello-child";
    let site = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let (request, _, _) = page_of(&site, "/").await.unwrap();
    let folder = tempfile::tempdir().unwrap();
    let public = folder.path().join("hello-child/public/css");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("child.css"), "a{}").unwrap();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.for_site(&site);
        theme.in_folders(folder.path(), folder.path());
        theme.begin((&site, &request), &[], (&untitled(), None));
        let style = |handle: &str, src: &str| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: src.into(),
            deps: Vec::new(),
            version: None,
            placement: String::new(),
        };
        for (slug, handle, src) in [
            ("hello-child", "parent", "assets/css/reset.css"),
            ("hello-child", "own", "css/child.css"),
            ("hello-elementor", "its", "assets/css/theme.css"),
            ("a-plugin", "plugin", "css/child.css"),
        ] {
            theme.register_asset(slug, &style(handle, src)).unwrap();
            theme.enqueue(AssetKind::Style, handle).unwrap();
        }
        let hrefs: Vec<String> = theme.styles().into_iter().map(|link| link.href).collect();
        let base = "http://127.0.0.1:8081/wp-content";
        assert_eq!(
            hrefs,
            [
                format!("{base}/themes/hello-elementor/assets/css/reset.css"),
                format!("{base}/themes/hello-child/css/child.css"),
                format!("{base}/themes/hello-elementor/assets/css/theme.css"),
                format!("{base}/plugins/a-plugin/css/child.css"),
            ]
        );
    })
    .await
    .unwrap();
}

/// A style's `path` data makes its contents readable for inlining, within
/// its package's `public/` and the inline limit; the styles of
/// `enqueue_block_assets` are kept apart and `styles_of` resolves one handle.
#[tokio::test(flavor = "multi_thread")]
async fn a_style_s_path_data_gives_its_contents_and_block_styles_are_kept_apart() {
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let (request, _, _) = page_of(&site, "/").await.unwrap();
    let folder = tempfile::tempdir().unwrap();
    let public = folder.path().join("a-plugin/public/css");
    std::fs::create_dir_all(&public).unwrap();
    std::fs::write(public.join("small.css"), "a{}").unwrap();
    std::fs::write(public.join("binary.css"), [0xff, 0xfe]).unwrap();
    let big = vec![b'a'; hyscribe_render::head::INLINE_LIMIT + 1];
    std::fs::write(public.join("big.css"), big).unwrap();
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.for_site(&site);
        theme.in_folders(folder.path(), folder.path());
        theme.begin((&site, &request), &[], (&untitled(), None));
        let style = |handle: &str, src: &str| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: src.into(),
            deps: Vec::new(),
            version: None,
            placement: String::new(),
        };
        let handles = ["small", "binary", "big", "missing", "plain"];
        for handle in handles {
            let src = format!("css/{handle}.css");
            theme
                .register_asset("a-plugin", &style(handle, &src))
                .unwrap();
        }
        let path =
            |handle: &str, file: &str| theme.add_data(AssetKind::Style, handle, ("path", file));
        assert_eq!(path("nobody", "css/small.css"), Ok(false));
        assert!(path("small", "../x.css").is_err());
        for handle in &handles[..4] {
            assert_eq!(path(handle, &format!("css/{handle}.css")), Ok(true));
        }
        theme.set_block_assets(true);
        theme.enqueue(AssetKind::Style, "small").unwrap();
        theme.enqueue(AssetKind::Style, "small").unwrap();
        theme
            .add_inline(AssetKind::Style, "small", ("b{}", false))
            .unwrap();
        theme.set_block_assets(false);
        theme.enqueue(AssetKind::Style, "plain").unwrap();
        let kept = theme.block_styles();
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].css.as_deref(), Some("a{}"));
        assert_eq!(kept[0].after, ["b{}"]);
        let outside: Vec<_> = theme.styles().into_iter().map(|link| link.handle).collect();
        assert_eq!(outside, ["plain"]);
        for handle in &handles[1..] {
            let links = theme.styles_of(handle);
            assert_eq!(links.len(), 1, "{handle}");
            assert_eq!(links[0].css, None, "{handle}");
        }
        theme.enqueue_all((&["big".into()], &["nobody".into()], &["nobody".into()]));
        assert!(theme.styles_of("nobody").is_empty());
        let links = theme.styles_of("small");
        assert_eq!(links[0].css.as_deref(), Some("a{}"));
    })
    .await
    .unwrap();
}

/// A theme's style is read from the themes folder and a plugin's from the
/// plugins folder, and an hs-admin screen takes no `path` data.
#[tokio::test(flavor = "multi_thread")]
async fn a_style_s_path_is_read_from_its_own_folder() {
    let options = "template=hello-elementor&stylesheet=hello-child";
    let site = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let (request, _, _) = page_of(&site, "/").await.unwrap();
    let (plugins, themes) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for (root, text) in [(&plugins, "p{}"), (&themes, "t{}")] {
        for slug in ["a-plugin", "hello-child"] {
            let public = root.path().join(slug).join("public/css");
            std::fs::create_dir_all(&public).unwrap();
            std::fs::write(public.join("x.css"), text).unwrap();
        }
    }
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        theme.for_site(&site);
        theme.in_folders(plugins.path(), themes.path());
        theme.begin((&site, &request), &[], (&untitled(), None));
        for (slug, handle, css) in [("a-plugin", "p", "p{}"), ("hello-child", "t", "t{}")] {
            let asset = Asset {
                kind: AssetKind::Style,
                handle: handle.into(),
                src: "css/x.css".into(),
                deps: Vec::new(),
                version: None,
                placement: String::new(),
            };
            theme.register_asset(slug, &asset).unwrap();
            let data = theme.add_data(AssetKind::Style, handle, ("path", "css/x.css"));
            assert_eq!(data, Ok(true));
            let links = theme.styles_of(handle);
            assert_eq!(links[0].css.as_deref(), Some(css));
        }
        let admin = Theme::new(true);
        let data = admin.add_data(AssetKind::Style, "p", ("path", "css/x.css"));
        assert!(data.is_err());
    })
    .await
    .unwrap();
}

/// A block theme's first page view keeps `custom_css_post_id` -1 among the
/// theme's mods, once, as PHP's head does (`theme-block-page-view`).
#[tokio::test(flavor = "multi_thread")]
async fn a_block_theme_s_first_view_keeps_the_custom_css_lookup() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let db = content_db("DELETE FROM wp_options WHERE option_name = 'theme_mods_twentytwentyfive'")
        .await;
    let site = Arc::try_unwrap(site_on(&db, "").await).ok().unwrap();
    let writer = hyscribe_db::Writer::open(&db, hyscribe_config::Mode::Primary).await;
    let site = Arc::new(site.with_writer(writer.unwrap()));
    let options = sqlx::mysql::MySqlConnectOptions::new()
        .host(&db.host)
        .port(db.port)
        .database(&db.name)
        .username(&db.user)
        .password(db.password.expose());
    let mut conn = sqlx::MySqlConnection::connect_with(&options).await.unwrap();
    let mods =
        "SELECT option_value FROM wp_options WHERE option_name = 'theme_mods_twentytwentyfive'";
    let kept = "a:1:{s:18:\"custom_css_post_id\";i:-1;}";
    for visit in 0..2 {
        assert_eq!(served(&site, "/").await.status(), 200);
        let written: Vec<String> = sqlx::query_scalar(mods).fetch_all(&mut conn).await.unwrap();
        assert_eq!(written, [kept], "{visit}");
    }
}

/// A file's address is under its package's folder, none without a file.
#[test]
fn an_asset_without_a_file_has_no_address() {
    let theme = Theme::default();
    lock(&theme.0).themes = ["child".into(), "child".into()];
    let state = lock(&theme.0);
    assert_eq!(asset_url(&state, "child", ""), "");
    assert_eq!(
        asset_url(&state, "child", "a.js"),
        "/wp-content/themes/child/a.js"
    );
    assert_eq!(
        asset_url(&state, "plug", "a.js"),
        "/wp-content/plugins/plug/a.js"
    );
}

#[test]
fn enqueue_media_keeps_the_first_post_and_enqueues_only_once() {
    for post in [None, Some(7)] {
        let theme = Theme::new(true);
        assert_eq!(theme.enqueue_media(post), Ok(()));
        let count = lock(&theme.0).admin_assets.len();
        assert_eq!(theme.enqueue_media(Some(9)), Ok(()));
        assert_eq!(theme.media(), Some(post));
        assert_eq!(lock(&theme.0).admin_assets.len(), count);
    }
}

/// `customize_register`, fired as PHP's manager fires it, reaches the
/// theme's callback, whose entries are kept as PHP keeps them: in the order
/// added, a replaced setting where it stood and a removed section gone. Its
/// settings answer their defaults and their `sanitize()` and `validate()`
/// run the setting's callback among the extensions' filters of the hook,
/// each at its priority; a callback that fails never lets a value through.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_s_customizer_registrations_are_collected() {
    use hyscribe_ext::CustomizeKind::{Control, Panel, Partial, Section, Setting};
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    let calls = crate::extensions::dispatch(&running);
    let fired = hyscribe_model::hooks::within(Some(calls), async {
        crate::extensions::customize_register();
    });
    fired.await;
    let ids = |kind| -> Vec<String> {
        let entries = running.theme.customize_entries(kind);
        entries.into_iter().map(|entry| entry.id).collect()
    };
    assert_eq!(ids(Panel), ["hyscribe_panel"]);
    assert_eq!(
        ids(Section),
        ["hyscribe_links", "hyscribe_hidden", "hyscribe_shown"]
    );
    assert_eq!(ids(Control), ["hyscribe_text"]);
    assert_eq!(ids(Partial), ["hyscribe_text"]);
    assert_eq!(
        ids(Setting),
        [
            "hyscribe_text",
            "hyscribe_broken",
            "hyscribe_plain",
            "ext_note",
            "hyscribe_gated",
            "hyscribe_denied"
        ]
    );
    let text = running.theme.setting("hyscribe_text").unwrap();
    assert_eq!(text.kind(), "theme_mod");
    assert_eq!(text.default_value(), Value::String(b"hello".to_vec()));
    // `default_role` is WordPress's option, which the theme does not own.
    assert!(running.theme.setting("default_role").is_none());
    let plain = running.theme.setting("hyscribe_plain").unwrap();
    assert_eq!(plain.kind(), "theme_mod");
    assert_eq!(plain.capability(), "edit_theme_options");
    let request = &running.request;
    let string = |text: &str| Value::String(text.as_bytes().to_vec());
    // The filter at 5, the callback at 10, the filter at 20.
    assert_eq!(text.sanitize(request, string("x")), string("x51020"));
    assert_eq!(plain.sanitize(request, string("x")), string("x"));
    let broken = running.theme.setting("hyscribe_broken]").unwrap();
    assert_eq!(broken.sanitize(request, string("x")), Value::Null);
    assert_eq!(
        text.validate(request, &string("fine")),
        Vec::<String>::new()
    );
    assert_eq!(text.validate(request, &string("bad")), ["Too bad."]);
    assert_eq!(text.validate(request, &string("worse")), ["Worse."]);
    assert_eq!(text.validate(request, &Value::Null), ["Invalid value."]);
    assert_eq!(
        plain.validate(request, &string("bad")),
        Vec::<String>::new()
    );
    assert_eq!(broken.validate(request, &string("x")), ["Invalid value."]);
    // An extension the request does not hold has no callback to run.
    assert_eq!(request.callback("none", 0, "hook", &[]), None);
    // `remove_*()` answered for an entry that was not there.
    assert!(!running.theme.customize_remove(Section, "hyscribe_gone"));
}

mod preview;
mod unserved;

/// `current_theme_supports-{$feature}` is handed the arguments asked and what
/// the theme added the feature with, and its answer is the answer; a feature
/// the theme lacks is not asked about, nor is one PHP answers by its
/// arguments.
#[test]
fn the_theme_support_filter_decides_a_supported_feature() {
    let theme = Theme::new(false);
    theme.classic();
    let add = |feature: &str, args: Vec<Value>| {
        let added = ThemeCall::AddSupport(feature.into(), args);
        assert_eq!(theme.answer(&added), Ok(Value::Null));
    };
    add("custom-spacing", Vec::new());
    add("post-thumbnails", Vec::new());
    let off = [("current_theme_supports-custom-spacing", Value::Bool(false))];
    let (answer, fired) = hyscribe_testkit::hooks::recorded(&off, || {
        (
            supports(&theme, &["custom-spacing"]),
            supports(&theme, &["custom-spacing", "x"]),
            supports(&theme, &["editor-styles"]),
            supports(&theme, &["post-thumbnails", "post"]),
        )
    });
    assert_eq!(answer.0, Ok(Value::Bool(false)));
    assert_eq!(answer.2, Ok(Value::Bool(false)));
    assert_eq!(answer.3, Ok(Value::Bool(true)));
    assert_eq!(
        fired
            .iter()
            .filter(|f| f.0.ends_with("custom-spacing"))
            .count(),
        2
    );
    assert_eq!(fired[0].1, Value::Bool(true));
    assert!(theme.current_theme_supports("custom-spacing"));
    let (read, _) = hyscribe_testkit::hooks::recorded(&off, || {
        (
            theme.current_theme_supports("custom-spacing"),
            theme.current_theme_supports("editor-styles"),
        )
    });
    assert_eq!(read, (false, false));
}

/// The title tags print with `$display` true or left out and answer a value
/// with it false, printing nothing, as PHP's do; the other combinations are not served.
#[tokio::test(flavor = "multi_thread")]
async fn title_tags_print_or_answer_by_display() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let site = site_on(
        &hyscribe_testkit::fixture_database(),
        "template=hello-elementor&stylesheet=hello-elementor",
    )
    .await;
    let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into())).into_bytes();
    let calls = |name: &str| {
        let with = |args: Vec<Value>| ThemeCall::Print(name.into(), args);
        let value = |args: Vec<Value>| ThemeCall::Get(name.into(), args);
        let (shown, hidden) = (Value::Bool(true), Value::Bool(false));
        vec![
            with(vec![text("> ")]),
            with(vec![text("> "), shown.clone()]),
            with(vec![text("> "), hidden.clone()]),
            value(vec![text("> ")]),
            value(vec![text("> "), shown]),
            value(vec![text("> "), hidden]),
        ]
    };
    for (path, name, title) in [
        ("/?p=1", "single_post_title", "> Hello world!"),
        ("/?cat=1", "single_term_title", "> Uncategorized"),
    ] {
        let answers = on_page(&site, path, (false, false), calls(name)).await;
        let expected = [title.as_bytes(), title.as_bytes(), b""];
        assert_eq!(answers[..3], expected, "{name}");
        assert_eq!(answers[3], unserved, "{name}");
        assert_eq!(answers[4], unserved, "{name}");
        assert_eq!(answers[5], title.as_bytes(), "{name}");
    }
}

/// The widgets ask the theme for an html5 kind: only one it added.
#[test]
fn html5_kinds_are_the_themes_own() {
    let theme = Theme::new(false);
    assert!(!theme.supports_kind("html5", "navigation-widgets"));
    theme.classic();
    assert!(!theme.supports_kind("html5", "navigation-widgets"));
    theme.answer(&html5(&["navigation-widgets"])).unwrap();
    assert!(theme.supports_kind("html5", "navigation-widgets"));
    assert!(!theme.supports_kind("html5", "script"));
    assert!(!theme.supports_kind("html5", "search-form"));
    // Without a list core adds the three it began with.
    theme
        .answer(&ThemeCall::AddSupport("html5".into(), Vec::new()))
        .unwrap();
    for kind in ["navigation-widgets", "search-form", "comment-list"] {
        assert!(theme.supports_kind("html5", kind), "{kind}");
    }
    assert!(!theme.supports_kind("html5", "script"));
}

/// `is_admin_bar_showing()` answers for the page's viewer: shown to a user
/// who has the toolbar on, never to a visitor, in an embed or an Ajax
/// request, and always on an hs-admin screen.
#[tokio::test(flavor = "multi_thread")]
async fn the_toolbar_shows_to_a_viewer_who_has_it() {
    let (site, request) = hello_page("/").await;
    let viewer = crate::viewer::of_user(&site, 1).await.unwrap();
    assert!(viewer.toolbar);
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let bar = ContextCall::Conditional("is_admin_bar_showing".into(), Vec::new());
        let shown = |theme: &Theme| theme.context(&bar, &|_| false) == Ok(Value::Bool(true));
        assert!(!shown(&theme));
        theme.begin_request((&site, &request), Some(viewer.clone()));
        assert!(shown(&theme));
        theme.end_request();
        theme.begin_request((&site, &request), None);
        assert!(!shown(&theme));
        theme.end_request();
        let embed = Request {
            embed: true,
            ..request.clone()
        };
        theme.begin_request((&site, &embed), Some(viewer.clone()));
        assert!(!shown(&theme));
        theme.end_request();
        theme.begin_request((&site, &request), Some(viewer));
        lock(&theme.0).ajax = true;
        assert!(!shown(&theme));
        let admin = Theme::default();
        lock(&admin.0).admin = true;
        assert!(shown(&admin));
    })
    .await
    .unwrap();
}

/// `wp_doing_ajax()` is true from the start of an `admin-ajax.php` request,
/// as PHP defines `DOING_AJAX` first, and of no other.
#[test]
fn an_ajax_request_is_one_from_its_start() {
    let ajax = ContextCall::Conditional("wp_doing_ajax".into(), Vec::new());
    for (path, doing) in [
        ("/hs-admin/admin-ajax", true),
        ("/wp-admin/admin-ajax.php", true),
        ("/hs-admin/admin-post", false),
        ("/hs-admin/", false),
        ("/admin-ajax", false),
    ] {
        let answer = Theme::at(path).context(&ajax, &|_| false);
        assert_eq!(answer, Ok(Value::Bool(doing)), "{path}");
    }
}

/// `get_registered_nav_menus()` lists the locations the theme registered,
/// with their descriptions, none before.
#[test]
fn the_registered_nav_menus_are_the_themes() {
    let theme = Theme::default();
    let menus = ContextCall::Get("get_registered_nav_menus".into(), Vec::new());
    assert_eq!(
        theme.context(&menus, &|_| false),
        Ok(Value::Array(Vec::new()))
    );
    let locations = vec![("primary".to_string(), "Primary menu".to_string())];
    theme.answer(&ThemeCall::NavMenus(locations)).unwrap();
    let key = Key::String(b"primary".to_vec());
    let listed = Value::Array(vec![(key, Value::String(b"Primary menu".to_vec()))]);
    assert_eq!(theme.context(&menus, &|_| false), Ok(listed));
}

/// `$content_width` is what the theme's setup set, none before, for the theme
/// and for the images the pages limit to it.
#[test]
fn the_content_width_is_the_one_the_theme_set() {
    let theme = Theme::default();
    let width = ContextCall::Get("content_width".into(), Vec::new());
    assert_eq!(theme.context(&width, &|_| false), Ok(Value::Null));
    assert_eq!(theme.content_width(), 0);
    assert_eq!(theme.answer(&ThemeCall::ContentWidth(800)), Ok(Value::Null));
    assert_eq!(theme.context(&width, &|_| false), Ok(Value::Int(800)));
    assert_eq!(theme.content_width(), 800);
}

/// A style enqueued before the page begins, as a plugin does on
/// `template_redirect`, is queued when the page does, once and in order; a
/// style that needs itself is refused at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_style_enqueued_before_the_page_prints_with_it() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let style = |handle: &str, deps: &[&str]| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: "a.css".into(),
            deps: deps.iter().map(|dep| (*dep).into()).collect(),
            version: None,
            placement: String::new(),
        };
        theme.register_asset("plug", &style("base", &[])).unwrap();
        theme
            .register_asset("plug", &style("top", &["base"]))
            .unwrap();
        theme
            .register_asset("plug", &style("loop", &["loop"]))
            .unwrap();
        theme.begin_request((&site, &request), None);
        assert_eq!(theme.enqueue(AssetKind::Style, "top"), Ok(()));
        assert!(theme.enqueue(AssetKind::Style, "loop").is_err());
        assert!(theme.styles().is_empty());
        theme.end_request();
        assert!(theme.styles().is_empty());
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        let handles = |theme: &Theme| -> Vec<String> {
            theme.styles().into_iter().map(|link| link.handle).collect()
        };
        assert_eq!(handles(&theme), ["base", "top"]);
        assert_eq!(theme.enqueue(AssetKind::Style, "top"), Ok(()));
        assert_eq!(handles(&theme), ["base", "top"]);
    })
    .await
    .unwrap();
}

/// The style queue before a page and on one, as WordPress keeps it:
/// `reference/inline-styles/queue-golden.php`.
const QUEUE: &str = include_str!("../../../tests/golden/asset-queue.tsv");

/// A theme that took the calls of a [`QUEUE`] case, a word each: `+` for a
/// registration, `>` for an enqueue, `<` for a dequeue, of a script (`j`) or
/// a style (`s`).
fn queued_as(theme: &Theme, calls: &str) {
    for call in calls.split(' ') {
        let (what, asset) = call.split_once(':').unwrap();
        let kind = match what.ends_with('j') {
            true => AssetKind::Script,
            false => AssetKind::Style,
        };
        let mut parts = asset.splitn(3, '|');
        let handle = parts.next().unwrap();
        match what.chars().next() {
            Some('+') => {
                let deps = parts.next().unwrap().split(',');
                let deps = deps.filter(|dep| !dep.is_empty()).map(String::from);
                let asset = Asset {
                    kind,
                    handle: handle.into(),
                    deps: deps.collect(),
                    src: parts.next().unwrap().into(),
                    version: Some("1.0".into()),
                    placement: String::new(),
                };
                match asset.src.starts_with("https://") {
                    true => theme.register_remote_asset("hyscribe-test", &asset, true, false),
                    false => theme.register_asset("hyscribe-test", &asset),
                }
                .unwrap();
            }
            Some('>') => theme.enqueue(kind, handle).unwrap(),
            _ => {
                let dequeue = AssetCall::Dequeue(kind, handle.into());
                assert_eq!(theme.asset_call(&dequeue), Ok(Value::Null));
            }
        }
    }
}

/// `wp_style_is()` and `wp_dequeue_style()` see a style enqueued before the
/// page as one enqueued on it, what a queued style needs is enqueued, and
/// the other sites of what is queued are hinted.
#[tokio::test(flavor = "multi_thread")]
async fn the_style_queue_answers_before_a_page_as_on_it() {
    let (site, request) = hello_page("/").await;
    tokio::task::spawn_blocking(move || {
        let mut cases = 0;
        for line in QUEUE.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let &[name, calls, enqueued, hints, screen] = fields.as_slice() else {
                panic!("{line}");
            };
            for on_page in [false, true] {
                let theme = Theme::default();
                let begin = || theme.begin((&site, &request), &[], (&untitled(), None));
                if on_page {
                    begin();
                }
                queued_as(&theme, calls);
                if !on_page {
                    begin();
                }
                let printed: Vec<String> = theme.styles().into_iter().map(|l| l.handle).collect();
                for style in enqueued.split(' ') {
                    let (handle, php) = style.split_once('=').unwrap();
                    assert_eq!(
                        printed.iter().any(|link| link == handle),
                        php == "1",
                        "{name} {handle} {on_page}"
                    );
                    for status in ["enqueued", "queue"] {
                        let is = AssetCall::Is(AssetKind::Style, handle.into(), status.into());
                        let is = theme.asset_call(&is);
                        assert_eq!(is, Ok(Value::Bool(php == "1")), "{name} {handle} {on_page}");
                    }
                }
                // The same hints on a page and on an admin screen, whose
                // styles PHP prints after them.
                let hosts = theme.hosts(b"http://127.0.0.1");
                let printed = resource_hints(&hosts, ("wp_head", 2));
                let printed = String::from_utf8(printed).unwrap();
                let php = |hex| String::from_utf8(hyscribe_testkit::unhex(hex)).unwrap();
                assert_eq!(printed, php(hints), "{name} {on_page}");
                assert!(php(screen).starts_with(&printed), "{name}");
                assert_eq!(
                    php(screen).matches("dns-prefetch").count(),
                    printed.matches("dns-prefetch").count(),
                    "{name}"
                );
            }
            cases += 1;
        }
        assert_eq!(cases, 15);
    })
    .await
    .unwrap();
}

/// Tells `asked` of each filter before an extension's dispatch answers it.
struct JsonAsked {
    inner: Arc<dyn hyscribe_model::hooks::Dispatch>,
    asked: Box<dyn Fn(&str) + Send + Sync>,
}

impl hyscribe_model::hooks::Dispatch for JsonAsked {
    fn attached(&self, hook: &str) -> bool {
        self.inner.attached(hook)
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        (self.asked)(hook);
        self.inner.filter(hook, value, args)
    }

    fn action(&self, hook: &str, args: &[Value]) {
        self.inner.action(hook, args);
    }
}

/// With an extension on the theme JSON hooks, a classic theme's global
/// styles ask the theme filter once and the user filter once, as PHP does
/// (`reference/plugins/trace-golden.sh`, its `classic` rows), on every
/// request: the cache of the global styles is not used while the hooks are
/// attached. With none attached the cache serves the second request.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_asks_the_theme_json_hooks_as_php_does() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let golden = include_str!("../../../tests/golden/extension-trace.tsv");
    let php = golden
        .lines()
        .find_map(|line| line.strip_prefix("classic\t/\t"))
        .unwrap();
    let php = String::from_utf8(hyscribe_testkit::unhex(php)).unwrap();
    let php_asked: Vec<&str> = php
        .match_indices("<!--ext-hk:wp_theme_json_data_")
        .filter_map(|(at, _)| php.get(at + 11..)?.split(':').next())
        .collect();
    assert_eq!(
        php_asked,
        ["wp_theme_json_data_theme", "wp_theme_json_data_user"]
    );
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}' \
        WHERE option_name = 'active_plugins'; \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_hooks', 'traced-more', 'auto')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let plugin = crate::extensions::tests::install(&dir.path().join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let running = crate::extensions::request(&site, "/").unwrap();
    let styles = async || {
        let (site, running) = (site.clone(), running.clone());
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let (told, asked) = std::sync::mpsc::channel();
            let seen: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(JsonAsked {
                inner: crate::extensions::dispatch(&running),
                asked: Box::new(move |hook| told.send(hook.to_string()).unwrap()),
            });
            let reads = crate::reads::Reads::new(&site, handle);
            hyscribe_model::hooks::scoped(&seen, || {
                crate::classic_global_styles(&site, &reads, &running)
            });
            asked.try_iter().collect::<Vec<_>>()
        })
        .await
        .unwrap()
    };
    for _ in 0..2 {
        assert_eq!(styles().await, php_asked);
    }
}

/// The site with the test plugin and theme, the plugin's `ext_hooks` set to
/// `state` (none when empty) and `stylesheet` active, and the request the
/// plugin runs.
async fn site_running(
    (stylesheet, state): (&str, &str),
    dir: &std::path::Path,
) -> (Arc<Site>, crate::extensions::Running) {
    let hooks = if state.is_empty() {
        String::new()
    } else {
        format!(
            "; INSERT INTO wp_options (option_name, option_value, autoload) \
            VALUES ('ext_hooks', '{state}', 'auto')"
        )
    };
    let active = format!(
        "UPDATE wp_options SET option_value = '{stylesheet}' \
        WHERE option_name IN ('template', 'stylesheet'); \
        UPDATE wp_options SET option_value = 'a:1:{{i:0;s:31:\"hyscribe-test/hyscribe-test.php\";}}' \
        WHERE option_name = 'active_plugins'{hooks}"
    );
    let db = content_db(&active).await;
    let plugin = crate::extensions::tests::install(&dir.join("plugins"));
    let found =
        hyscribe_ext::installed::find(plugin.parent().unwrap(), crate::extensions::tests::FILE);
    hyscribe_ext::installed::approve(&found.unwrap()).unwrap();
    let (site, _) = with_test_theme(&db, dir).await;
    let running = crate::extensions::request(&site, "/").unwrap();
    (site, running)
}

/// The block theme's global styles are resolved again only where an
/// extension has a callback on the theme JSON hooks and the theme loaded is
/// the active stylesheet's.
#[tokio::test(flavor = "multi_thread")]
async fn global_styles_are_resolved_again_where_the_theme_json_hooks_are_attached() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, running) = site_running(("twentytwentyfive", "traced-more"), dir.path()).await;
    assert!(crate::theme_json_filtered(&running));
    let again = site.resolved_again(&running).await.unwrap();
    assert_eq!(again.slug(), site.theme.slug());
    // Another stylesheet is active than the theme loaded.
    let other = tempfile::tempdir().unwrap();
    let (site, running) = site_running(("hyscribe-theme", "traced-more"), other.path()).await;
    assert!(crate::theme_json_filtered(&running));
    assert_ne!(site.option("stylesheet"), site.theme.slug());
    assert!(site.resolved_again(&running).await.is_none());
    // No callback on either hook.
    let none = tempfile::tempdir().unwrap();
    let (site, running) = site_running(("twentytwentyfive", ""), none.path()).await;
    assert!(!crate::theme_json_filtered(&running));
    assert!(site.resolved_again(&running).await.is_none());
}

/// A classic theme's global styles are built once while no extension has a
/// callback on the theme JSON hooks, and again for each request while one
/// has, the cache then left empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_classic_theme_s_global_styles_are_cached_unless_the_hooks_are_attached() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    for (state, cached) in [("", true), ("traced-more", false)] {
        let dir = tempfile::tempdir().unwrap();
        let (site, running) = site_running(("hyscribe-theme", state), dir.path()).await;
        let (site2, running2) = (site.clone(), running.clone());
        let handle = tokio::runtime::Handle::current();
        let (first, second) = tokio::task::spawn_blocking(move || {
            let reads = crate::reads::Reads::new(&site2, handle);
            let first = crate::classic_global_styles(&site2, &reads, &running2);
            (
                first,
                crate::classic_global_styles(&site2, &reads, &running2),
            )
        })
        .await
        .unwrap();
        assert_eq!(Arc::ptr_eq(&first, &second), cached, "{state}");
        let stored = site.classic_styled.lock().unwrap().is_some();
        assert_eq!(stored, cached, "{state}");
    }
}

/// A callback on the theme JSON hooks runs while no other request waits for
/// the site's cache of the styles, and one that leads back to the active
/// theme does not wait for itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_json_callback_keeps_no_one_waiting() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let dir = tempfile::tempdir().unwrap();
    let (site, running) = site_running(("hyscribe-theme", "traced-more"), dir.path()).await;
    let site = Arc::new(Site {
        running: Some(running.clone()),
        ..site.reloaded().await.unwrap()
    });
    let (sent, done) = std::sync::mpsc::channel();
    let (told, free) = std::sync::mpsc::channel();
    let handle = tokio::runtime::Handle::current();
    // A thread of its own: the runtime would wait for a task that hangs.
    std::thread::spawn(move || {
        let active = move |site: &Site| {
            let reads = crate::reads::Reads::new(site, handle.clone());
            crate::active_theme(site, &reads).slug().to_string()
        };
        let (within, again) = (site.clone(), active.clone());
        let led_back = std::sync::atomic::AtomicBool::new(false);
        let calls: Arc<dyn hyscribe_model::hooks::Dispatch> = Arc::new(JsonAsked {
            inner: crate::extensions::dispatch(&running),
            asked: Box::new(move |_| {
                told.send(within.classic_styled.try_lock().is_ok()).unwrap();
                if !led_back.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    assert_eq!(again(&within), "hyscribe-theme");
                }
            }),
        });
        let slug = hyscribe_model::hooks::scoped(&calls, || active(&site));
        sent.send(slug).unwrap();
    });
    let slug = done.recv_timeout(Duration::from_secs(60));
    assert_eq!(slug.as_deref(), Ok("hyscribe-theme"));
    let free: Vec<bool> = free.try_iter().collect();
    assert!(free.len() >= 2 && free.iter().all(|free| *free), "{free:?}");
}

/// A classic theme's tags stop with the request, which fails the page.
#[tokio::test(flavor = "multi_thread")]
async fn tags_past_the_request_s_time_fail_the_page() {
    for (limit, ends) in [(Duration::from_secs(30), true), (Duration::ZERO, false)] {
        let site = Arc::try_unwrap(crate::tests::oracle_site().await)
            .ok()
            .unwrap();
        let site = Arc::new(site.with_time_limit(limit));
        let request = Request {
            posts: site.db.post(1).await.unwrap().into_iter().collect(),
            ..Request::default()
        };
        let ended = tokio::task::spawn_blocking(move || {
            let theme = Theme::default();
            theme.classic();
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            let _ = theme.answer(&ThemeCall::ThePost);
            let _ = theme.answer(&print("the_content", &[]));
            theme.end(Ok(Vec::new())).is_ok()
        });
        assert_eq!(ended.await.unwrap(), ends, "{limit:?}");
    }
}

/// A page whose time is up fails as one out of time, whatever its theme's
/// `render` came back with: the extension's stop there is no fault of the
/// theme's.
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_stopped_by_its_page_s_time_is_not_at_fault() {
    let stopped = || Err(hyscribe_ext::Fault::Stalled);
    for (limit, over) in [(Duration::from_secs(30), false), (Duration::ZERO, true)] {
        let site = Arc::try_unwrap(crate::tests::oracle_site().await)
            .ok()
            .unwrap();
        let site = Arc::new(site.with_time_limit(limit));
        let theme = Theme::default();
        theme.classic();
        let request = Request::default();
        for rendered in [stopped(), Ok(Vec::new())] {
            let faulted = rendered.is_err() && !over;
            theme.begin((&site, &request), &hello_files(), (&untitled(), None));
            match theme.end(rendered) {
                Err(Failed::Database(failed)) => {
                    assert!(over, "{failed}");
                    assert_eq!(failed.to_string(), DbError::out_of_time().to_string());
                }
                Err(Failed::Theme(fault)) => assert!(faulted, "{fault:?}"),
                Ok(_) => assert!(!over && !faulted),
            }
        }
    }
}

/// A panic between [`Theme::begin_request`] and its end still ends the
/// page: the guard drops it as the task unwinds, so the page and the site
/// it held go with the request instead of staying held by the cycle of
/// the page, the site and the theme's own running extensions.
#[tokio::test(flavor = "multi_thread")]
async fn a_panicking_request_frees_the_site_its_page_held() {
    let (site, request) = hello_page("/").await;
    let weak = Arc::downgrade(&site);
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ended = theme.ended();
            theme.begin_request((&site, &request), None);
            panic!("a call of the page fails the request")
        }));
        assert!(caught.is_err());
        drop(site);
        assert!(weak.upgrade().is_none());
    })
    .await
    .unwrap();
}

/// The editor is given the stylesheets a theme's `add_editor_style()` named,
/// each with its address on the site, and the theme's Additional CSS.
#[tokio::test(flavor = "multi_thread")]
async fn the_editor_is_given_the_theme_s_styles() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let content = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        INSERT INTO wp_posts (post_date, post_date_gmt, post_modified, post_modified_gmt, \
        post_content, post_title, post_excerpt, to_ping, pinged, post_content_filtered, \
        post_status, post_name, post_type) VALUES ('2026-11-02', '2026-11-02', '2026-11-02', \
        '2026-11-02', 'a{b:c}', 'hyscribe-theme', '', '', '', '', 'publish', \
        'hyscribe-theme', 'custom_css')";
    let db = content_db(content).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, folder) = with_test_theme(&db, dir.path()).await;
    std::fs::create_dir_all(folder.join("public")).unwrap();
    std::fs::write(folder.join("public/own.css"), "p{color:red}").unwrap();
    let site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/hs-admin/").unwrap();
    running.theme.support("editor-styles");
    let named = ThemeCall::EditorStyle(vec!["own.css".into()]);
    running.theme.answer(&named).unwrap();
    let site = Site {
        running: Some(running),
        ..site
    };
    let given = tokio::task::spawn_blocking(move || {
        use hyscribe_admin::page::PageSite;
        let login = crate::login::LoginReads::new(&site, tokio::runtime::Handle::current(), 0);
        let admin = crate::admin::Admin::new(&login, &site, hyscribe_model::User::default());
        (admin.extension_editor_styles(), admin.additional_css())
    });
    let (styles, additional) = given.await.unwrap();
    let address = "http://127.0.0.1:8081/wp-content/themes/hyscribe-theme/own.css";
    assert_eq!(styles, [(b"p{color:red}".to_vec(), address.to_string())]);
    assert_eq!(additional, b"a{b:c}");
}

/// A theme registers 100 default headers and no more.
#[test]
fn default_headers_are_bounded() {
    let theme = Theme::default();
    let register = |from: usize, to: usize| {
        let names: Vec<String> = (from..to).map(|n| format!("h{n}")).collect();
        let headers: Vec<(&str, Value)> = names.iter().map(|n| (n.as_str(), text("x"))).collect();
        let call = ThemeCall::Get("register_default_headers".into(), vec![array(&headers)]);
        theme.answer(&call)
    };
    assert_eq!(register(0, 100), Ok(Value::Null));
    let refused = "a theme registers at most 100 default headers".to_string();
    assert_eq!(register(100, 101), Err(refused));
}

/// The widgets of a page ask the running theme for its html5 kinds.
#[tokio::test(flavor = "multi_thread")]
async fn a_page_s_reads_ask_the_running_theme_for_html5() {
    use hyscribe_render::site::Site as RenderSite;
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    let running = crate::extensions::request(&site, "/").unwrap();
    running.theme.classic();
    let added = html5(&["navigation-widgets"]);
    running.theme.answer(&added).unwrap();
    site.running = Some(running);
    let site = Arc::new(site);
    let reads = crate::reads::Reads::new(&site, tokio::runtime::Handle::current());
    assert!(RenderSite::html5_supports(&reads, "navigation-widgets"));
    assert!(!RenderSite::html5_supports(&reads, "script"));
}

/// The default headers are taken as one list, at most
/// [`MOST_DEFAULT_HEADERS`] of them.
#[test]
fn default_headers_are_one_bounded_list() {
    let theme = Theme::default();
    let ask = |name: &str, args: Vec<Value>| theme.answer(&ThemeCall::Get(name.into(), args));
    for name in ["register_default_headers", "unregister_default_headers"] {
        assert_eq!(ask(name, Vec::new()), Err(UNSERVED.into()), "{name}");
    }
    let number = ask("register_default_headers", vec![Value::Int(1)]);
    assert_eq!(number, Err(UNSERVED.into()));
    let headers = |count: usize| {
        let name = |n: usize| Key::String(format!("h{n}").into_bytes());
        Value::Array((0..count).map(|n| (name(n), text("x"))).collect())
    };
    let many = ask(
        "register_default_headers",
        vec![headers(MOST_DEFAULT_HEADERS + 1)],
    );
    assert_eq!(
        many,
        Err("a theme registers at most 100 default headers".into())
    );
    assert!(lock(&theme.0).default_headers.is_empty());
    let most = ask(
        "register_default_headers",
        vec![headers(MOST_DEFAULT_HEADERS)],
    );
    assert!(most.is_ok());
    assert_eq!(lock(&theme.0).default_headers.len(), MOST_DEFAULT_HEADERS);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_header_reads_its_color_from_named_mods() {
    let fixture = hyscribe_testkit::fixture_database();
    let legacy = "current_theme=Hello&mods_Hello=a%3A1%3A%7Bs%3A16%3A%22header_textcolor%22%3Bs%3A6%3A%22abcdef%22%3B%7D&template=t&stylesheet=t";
    let legacy = site_on(&fixture, legacy).await;
    let plain = site_on(&fixture, "template=t&stylesheet=t").await;
    let (request, _, _) = page_of(&plain, "/").await.unwrap();
    tokio::task::block_in_place(|| {
        let color = |site: &Arc<Site>| {
            let theme = Theme::default();
            let args = vec![array(&[("default-text-color", text("123456"))])];
            let support = ThemeCall::AddSupport("custom-header".into(), args);
            theme.answer(&support).unwrap();
            theme.begin((site, &request), &hello_files(), (&untitled(), None));
            theme.answer(&get("get_header_textcolor", &[]))
        };
        assert_eq!(color(&plain), Ok(text("123456")));
        assert_eq!(color(&legacy), Ok(text("abcdef")));
    });
}

/// A tag that reads no query answers where no page renders, as in a theme's
/// `customize_register` callback; one that does is refused there, and so is
/// every tag before the request has its site.
#[tokio::test(flavor = "multi_thread")]
async fn tags_that_read_no_query_answer_without_a_page() {
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let (request, _, _) = page_of(&site, "/").await.unwrap();
    let theme = Theme::new(true);
    let escaped = print("esc_url", &["http://h/?a=1&b=2"]);
    assert_eq!(theme.answer(&escaped), Err(NO_SITE.into()));
    theme.read_from(&site);
    let url = "http://h/?a=1&#038;b=2";
    assert_eq!(theme.answer(&escaped), Ok(text(url)));
    let home = get("home_url", &["/x"]);
    let home_url = text(&format!("{}/x", site.home));
    assert_eq!(theme.answer(&home), Ok(home_url));
    let has = |name: &str| ThemeCall::Conditional(name.into(), Vec::new());
    assert_eq!(theme.answer(&has("is_rtl")), Ok(Value::Bool(false)));
    assert_eq!(theme.answer(&has("is_single")), Err(NO_PAGE.into()));
    assert_eq!(theme.answer(&print("the_title", &[])), Err(NO_PAGE.into()));
    assert_eq!(theme.answer(&ThemeCall::HavePosts), Err(NO_PAGE.into()));
    // On a request whose page has not begun to print, too.
    theme.begin_request((&site, &request), None);
    assert_eq!(theme.answer(&escaped), Ok(text(url)));
    assert_eq!(theme.answer(&print("the_title", &[])), Err(NO_PAGE.into()));
}

/// Styles that need each other print nothing, `wp_print_styles()` needs a
/// page, and a `path` is not read on a site without packages' folders.
#[tokio::test(flavor = "multi_thread")]
async fn styles_without_a_page_or_an_order_print_nothing() {
    let options = "template=hello-elementor&stylesheet=hello-child";
    let site = site_on(&hyscribe_testkit::fixture_database(), options).await;
    let (request, _, _) = page_of(&site, "/").await.unwrap();
    tokio::task::block_in_place(|| {
        let theme = Theme::default();
        let style = |handle: &str, needs: &[&str]| Asset {
            kind: AssetKind::Style,
            handle: handle.into(),
            src: format!("{handle}.css"),
            deps: needs.iter().map(|need| need.to_string()).collect(),
            version: None,
            placement: String::new(),
        };
        for (slug, asset) in [
            ("a-plugin", style("one", &["two"])),
            ("a-plugin", style("two", &["one"])),
            ("a-plugin", style("plugin", &[])),
            ("hello-child", style("theme", &[])),
        ] {
            theme.register_asset(slug, &asset).unwrap();
        }
        let printed = print("wp_print_styles", &["plugin"]);
        assert_eq!(theme.answer(&printed), Err(NO_PAGE.into()));
        assert!(theme.styles_of("plugin").is_empty());
        theme.begin((&site, &request), &[], (&untitled(), None));
        assert!(theme.enqueue(AssetKind::Style, "one").is_err());
        assert!(theme.styles_of("one").is_empty());
        for handle in ["plugin", "theme"] {
            let data = theme.add_data(AssetKind::Style, handle, ("path", "a.css"));
            assert_eq!(data, Ok(true), "{handle}");
            let links = theme.styles_of(handle);
            assert_eq!(links.len(), 1, "{handle}");
            assert_eq!(links[0].css, None, "{handle}");
        }
    });
}

/// The canvas has what a screen registered, and neither what it enqueued
/// nor what it took off the queue.
#[test]
fn a_canvas_leaves_out_what_the_screen_dequeued() {
    let theme = Theme::new(true);
    let asset = Asset {
        kind: AssetKind::Style,
        handle: "kept".into(),
        src: "a.css".into(),
        deps: Vec::new(),
        version: None,
        placement: String::new(),
    };
    theme.register_asset("plug", &asset).unwrap();
    theme.enqueue(AssetKind::Style, "kept").unwrap();
    let dequeue = AssetCall::Dequeue(AssetKind::Style, "kept".into());
    theme.asset_call(&dequeue).unwrap();
    let mut screen = Assets::new();
    theme.admin_assets(&mut screen, true);
    assert_eq!(screen.is(false, "kept", "registered"), Some(true));
    assert_eq!(screen.is(false, "kept", "enqueued"), Some(false));
    let script = Asset {
        kind: AssetKind::Script,
        handle: "app".into(),
        ..asset
    };
    theme.register_asset("plug", &script).unwrap();
    theme.enqueue(AssetKind::Script, "app").unwrap();
    let page = theme.open_canvas();
    theme.enqueue(AssetKind::Style, "kept").unwrap();
    let mut canvas = Assets::new();
    theme.admin_assets(&mut canvas, true);
    assert_eq!(canvas.is(false, "kept", "enqueued"), Some(true));
    theme.close_canvas(page);
    // The screen's own calls are back: its scripts, and no style again.
    let mut footer = Assets::new();
    theme.admin_assets(&mut footer, true);
    theme.admin_assets(&mut footer, false);
    assert_eq!(footer.is(false, "kept", "registered"), Some(false));
    assert_eq!(footer.is(true, "app", "enqueued"), Some(true));
}

/// The template filters of a classic theme's front page are handed the
/// files the theme has.
#[tokio::test(flavor = "multi_thread")]
async fn the_frontpage_filters_see_what_the_classic_theme_has() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet')";
    let db = content_db(active).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let mut site = Arc::try_unwrap(site).ok().unwrap();
    site.running = crate::extensions::request(&site, "/");
    let site = Arc::new(site);
    let (request, candidates, title) = page_of(&site, "/").await.unwrap();
    let (page, fired) = tokio::task::spawn_blocking(move || {
        hyscribe_testkit::hooks::recorded(&[], || {
            crate::render_page(&site, (&candidates, &request, &title), None)
        })
    })
    .await
    .unwrap();
    assert!(page.unwrap().contains(">front"));
    let given = |hook: &str| {
        let mut given = fired.iter().filter(|(fired, _, _)| fired == hook);
        given.next().map(|(_, value, _)| value.clone())
    };
    assert_eq!(given("frontpage_template"), Some(text("front-page.php")));
    let hierarchy = Value::Array(vec![(Key::Int(0), text("front-page.php"))]);
    assert_eq!(given("frontpage_template_hierarchy"), Some(hierarchy));
    // The front page's was found, so no later type is asked for.
    assert_eq!(given("page_template_hierarchy"), None);
}

/// Where no PHP template renders, a tag of the post answers for the post a
/// rendering has as its global one: over a REST request, over a feed or a
/// block template, and with no page at all. A classic page's loop answers
/// for itself, and a post that is gone or cannot be read is not served.
#[tokio::test(flavor = "multi_thread")]
async fn the_post_being_rendered_answers_its_tags() {
    use hyscribe_render::global::{Global, publishing};
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let (request, _, _) = page_of(&site, "/?p=1").await.unwrap();
    let broken = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let mut broken = Arc::try_unwrap(broken).ok().unwrap();
    let mut config = hyscribe_testkit::fixture_database();
    config.prefix = hyscribe_config::Prefix::new("missing_").unwrap();
    broken.db = hyscribe_db::Db::connect(&config).await.unwrap();
    let broken = Arc::new(broken);
    let rendering = |post: u64, looping: bool| Global {
        post: Some(post),
        in_the_loop: looping,
        in_the_content: false,
    };
    tokio::task::spawn_blocking(move || {
        let theme = Theme::default();
        let asked = |global: Option<Global>| {
            let ask = || {
                let calls = [
                    get("get_the_ID", &[]),
                    print("the_title", &[]),
                    get("get_the_author", &[]),
                    ThemeCall::InTheLoop,
                ];
                let told = calls.map(|call| String::from_utf8(told(&theme, call)).unwrap());
                told.join(" | ")
            };
            match global {
                Some(global) => publishing(global, ask),
                None => ask(),
            }
        };
        let no_page = format!("{:?}", Err::<Value, String>(NO_PAGE.into()));
        let unserved = format!("{:?}", Err::<Value, String>(UNSERVED.into()));
        let sample = "2 | Sample Page | admin | true";
        theme.read_from(&site);
        assert_eq!(asked(None), [no_page.as_str(); 4].join(" | "));
        assert_eq!(asked(Some(rendering(2, true))), sample);
        theme.begin_request((&site, &request), None);
        assert_eq!(asked(Some(rendering(2, true))), sample);
        let outside = "2 | Sample Page | admin | false";
        assert_eq!(asked(Some(rendering(2, false))), outside);
        let gone = format!("false | {unserved} |  | true");
        assert_eq!(asked(Some(rendering(999, true))), gone);
        let none = format!("false | {unserved} |  | false");
        assert_eq!(asked(Some(Global::default())), none);
        // A tag of the query is the request's, not the post's.
        let single = ThemeCall::Conditional("is_single".into(), Vec::new());
        let single = publishing(rendering(2, true), || theme.answer(&single));
        assert_eq!(single, Ok(Value::Bool(true)));
        let feed = Request {
            feed: true,
            ..request.clone()
        };
        theme.begin_blocks((&site, &feed));
        assert_eq!(asked(Some(rendering(2, true))), sample);
        assert!(theme.finish().is_ok());
        // A template of the theme has the loop's post, whatever renders in it.
        theme.begin((&site, &request), &hello_files(), (&untitled(), None));
        theme.answer(&ThemeCall::ThePost).unwrap();
        let own = "1 | Hello world! | admin | true";
        assert_eq!(asked(Some(rendering(2, false))), own);
        assert!(theme.end(Ok(Vec::new())).is_ok());
        theme.begin_request((&broken, &request), None);
        let read = publishing(rendering(2, true), || theme.answer(&get("get_the_ID", &[])));
        assert!(read.is_err_and(|why| why.contains("missing_")));
    })
    .await
    .unwrap();
}

/// The helpers that read no page answer where none renders, as on
/// `customize_register`: formatting, the site's links, and a post by its ID.
#[tokio::test(flavor = "multi_thread")]
async fn helpers_answer_without_a_page() {
    let site = site_on(&hyscribe_testkit::fixture_database(), "").await;
    let theme = Theme::new(true);
    theme.read_from(&site);
    let answers = [
        get("wp_trim_words", &["one two three", "2", "."]),
        get("wptexturize", &["\"a\""]),
        ThemeCall::Get("number_format_i18n".into(), vec![Value::Int(1234)]),
        get("make_clickable", &["http://h.test/"]),
        ThemeCall::Get("get_the_title".into(), vec![Value::Int(1)]),
        ThemeCall::Get("get_permalink".into(), vec![Value::Int(2)]),
        ThemeCall::Get("get_author_posts_url".into(), vec![Value::Int(1)]),
        get("wp_login_url", &[]),
        ThemeCall::Conditional(
            "post_type_supports".into(),
            vec![text("page"), text("title")],
        ),
        print("the_privacy_policy_link", &[]),
        print("wp_print_inline_script_tag", &["a();"]),
    ]
    .map(|call| String::from_utf8(told(&theme, call)).unwrap());
    let home = &site.home;
    let expected = [
        "one two.",
        "&#8220;a&#8221;",
        "1,234",
        "<a href=\"http://h.test/\" rel=\"nofollow\">http://h.test/</a>",
        "Hello world!",
        &format!("{home}/?page_id=2"),
        &format!("{home}/?author=1"),
        &format!("{home}/wp-login.php"),
        "true",
        "",
        "<script>\na();\n</script>\n",
    ];
    assert_eq!(answers, expected);
}

/// The excerpts a theme's `excerpt_more` ends are PHP's where no template
/// prints them: in the REST API, the feeds and an embed
/// (`package-excerpts.tsv`).
#[tokio::test(flavor = "multi_thread")]
async fn a_theme_ends_excerpts_outside_its_templates_as_php() {
    let _saves = crate::admin::tests::SAVES.lock().await;
    let active = "UPDATE wp_options SET option_value = 'hyscribe-theme' \
        WHERE option_name IN ('template', 'stylesheet'); \
        INSERT INTO wp_options (option_name, option_value, autoload) VALUES ('ext_note', 'excerpt', 'auto')";
    let content = include_str!("../../../../../reference/package-themes/excerpts.sql");
    let db = content_db(&format!("{content}{active}")).await;
    let dir = tempfile::tempdir().unwrap();
    let (site, _) = with_test_theme(&db, dir.path()).await;
    let golden = include_str!("../../../tests/golden/package-excerpts.tsv");
    let mut rows = 0;
    for line in golden.lines() {
        let (uri, excerpts) = line.split_once('\t').unwrap();
        let excerpts = hyscribe_phpser::json_decode(excerpts.as_bytes()).unwrap();
        let page = crate::admin::tests::page_of(served(&site, uri).await).await;
        let page = match hyscribe_phpser::json_decode(page.as_bytes()) {
            Some(posts) => {
                let posts = posts.as_array().unwrap().iter();
                let shown = posts.map(|(_, post)| {
                    let rendered = post
                        .get_str("excerpt")
                        .and_then(|made| made.get_str("rendered"));
                    lossy(&rendered.unwrap().to_php_string())
                });
                shown.collect()
            }
            None => page,
        };
        for (_, excerpt) in excerpts.as_array().unwrap() {
            let excerpt = lossy(&excerpt.to_php_string());
            assert!(page.contains(&excerpt), "{uri}: {excerpt}\n{page}");
            rows += 1;
        }
    }
    assert_eq!(rows, 9);
    // The embed's body names the theme and has the class it adds for its query.
    let embed = crate::admin::tests::page_of(served(&site, "/?p=901&embed=true").await).await;
    let body = embed.lines().find(|line| line.starts_with("<body"));
    let body = body.unwrap();
    assert!(body.contains(" wp-theme-hyscribe-theme "), "{body}");
    assert!(body.ends_with(" singular\">"), "{body}");
}
