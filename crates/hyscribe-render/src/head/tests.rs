// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value, json_decode};
use hyscribe_testkit::unhex;

use super::*;

fn text(value: Option<&Value>) -> String {
    String::from_utf8_lossy(&value.map(Value::to_php_string).unwrap_or_default()).into_owned()
}

/// An extension whose `wp_robots` callback, after core's, empties the directives.
struct Emptied;

impl hyscribe_model::hooks::Dispatch for Emptied {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_robots"
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn filtering(
        &self,
        _: &str,
        value: Value,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        core(None, value);
        Value::Array(Vec::new())
    }
}

/// Every scenario of `reference/head/modules.php`: the import map, the
/// modules printed in the head and the preloads.
#[test]
fn script_modules_match_php() {
    let golden = include_str!("../../tests/golden/script-modules.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let (scenario, php) = line.split_once('\t').unwrap();
        let scenario = json_decode(&unhex(scenario)).unwrap();
        let php = unhex(php);
        let siteurl = text(scenario.get_str("siteurl"));
        let registry: Vec<Module> = scenario
            .get_str("modules")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(_, m)| {
                let src = text(m.get_str("src"));
                Module {
                    id: text(m.get_str("id")),
                    src: if src.is_empty() {
                        src
                    } else {
                        format!("{siteurl}{src}")
                    },
                    version: m.get_str("version").cloned().unwrap_or_default(),
                    dependencies: m
                        .get_str("deps")
                        .and_then(Value::as_array)
                        .unwrap_or_default()
                        .iter()
                        .map(|(_, d)| (text(d.get_str("id")), text(d.get_str("import"))))
                        .collect(),
                    in_footer: m.get_str("in_footer") == Some(&Value::Bool(true)),
                    fetchpriority: text(m.get_str("fetchpriority")),
                }
            })
            .collect();
        let queue: Vec<String> = scenario
            .get_str("queue")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .iter()
            .map(|(_, id)| text(Some(id)))
            .collect();
        let ours = Modules {
            registry: &registry,
            queue: &queue,
            imports: &[],
        }
        .head();
        if ours != php {
            failures.push(format!(
                "{scenario:?}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 400);
}

/// Every case of `reference/head/fonts.php`: font faces from a
/// `fontFamilies` setting, relative CSS links and `<style>` text.
#[test]
fn fonts_and_css_links_match_php() {
    let golden = include_str!("../../tests/golden/fonts-css.tsv");
    let theme_uri =
        |path: &str| format!("http://127.0.0.1:8081/wp-content/themes/twentytwentyfive/{path}");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<Vec<u8>> = line.split('\t').skip(1).map(unhex).collect();
        let (input, ours, php) = if line.starts_with("fonts") {
            let families = json_decode(&fields[0]).unwrap();
            (
                fields[0].clone(),
                font_faces(Some(&families), &theme_uri),
                fields[1].clone(),
            )
        } else if line.starts_with("style") {
            let ours = [&b"<style>"[..], &style_text(&fields[0]), b"</style>"].concat();
            (fields[0].clone(), ours, fields[1].clone())
        } else {
            let css = String::from_utf8(fields[0].clone()).unwrap();
            let url = String::from_utf8(fields[1].clone()).unwrap();
            (
                fields[0].clone(),
                normalize_relative_css_links(&css, &url).into_bytes(),
                fields[2].clone(),
            )
        };
        if ours != php {
            failures.push(format!(
                "{}\n  php:  {}\n  ours: {}",
                String::from_utf8_lossy(&input),
                String::from_utf8_lossy(&php),
                String::from_utf8_lossy(&ours)
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(3)].join("\n")
    );
    assert_eq!(golden.lines().count(), 605);
}

/// The attachment `reference/site-icon/content.sql` adds as the Site Icon.
const ICON: u64 = 951;
const ICON_META: &str = r#"a:6:{s:5:"width";i:512;s:6:"height";i:512;s:4:"file";s:16:"2026/11/icon.png";s:8:"filesize";i:9000;s:5:"sizes";a:6:{s:6:"medium";a:4:{s:4:"file";s:16:"icon-300x300.png";s:5:"width";i:300;s:6:"height";i:300;s:9:"mime-type";s:9:"image/png";}s:9:"thumbnail";a:4:{s:4:"file";s:16:"icon-150x150.png";s:5:"width";i:150;s:6:"height";i:150;s:9:"mime-type";s:9:"image/png";}s:13:"site_icon-270";a:4:{s:4:"file";s:16:"icon-270x270.png";s:5:"width";i:270;s:6:"height";i:270;s:9:"mime-type";s:9:"image/png";}s:13:"site_icon-192";a:4:{s:4:"file";s:16:"icon-192x192.png";s:5:"width";i:192;s:6:"height";i:192;s:9:"mime-type";s:9:"image/png";}s:13:"site_icon-180";a:4:{s:4:"file";s:16:"icon-180x180.png";s:5:"width";i:180;s:6:"height";i:180;s:9:"mime-type";s:9:"image/png";}s:12:"site_icon-32";a:4:{s:4:"file";s:14:"icon-32x32.png";s:5:"width";i:32;s:6:"height";i:32;s:9:"mime-type";s:9:"image/png";}}s:10:"image_meta";a:0:{}}"#;

/// The fixture with some options replaced and post 1's comments and pings
/// closed when `closed` is set.
struct Options {
    base: crate::fixture::DefaultInstall,
    options: Vec<(&'static str, &'static [u8])>,
    closed: bool,
}

impl Site for Options {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match self.options.iter().find(|(n, _)| *n == name) {
            Some((_, value)) => Some(value.to_vec()),
            None => self.base.option(name),
        }
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        if id == ICON {
            return Some(hyscribe_model::Post {
                id,
                post_type: "attachment".into(),
                mime_type: "image/png".into(),
                guid: b"http://127.0.0.1:8081/wp-content/uploads/2026/11/icon.png".to_vec(),
                ..hyscribe_model::Post::default()
            });
        }
        self.base.post(id).map(|post| hyscribe_model::Post {
            comment_status: if self.closed {
                "closed".into()
            } else {
                post.comment_status.clone()
            },
            ping_status: if self.closed {
                "closed".into()
            } else {
                post.ping_status.clone()
            },
            ..post
        })
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.base.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        match (id, key) {
            (ICON, "_wp_attached_file") => Some(b"2026/11/icon.png".to_vec()),
            (ICON, "_wp_attachment_metadata") => Some(ICON_META.as_bytes().to_vec()),
            _ => self.base.post_meta(id, key),
        }
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.base.query(query)
    }
    fn comments(&self, post_id: u64) -> Vec<hyscribe_model::Comment> {
        self.base.comments(post_id)
    }
    fn comment(&self, id: u64) -> Option<hyscribe_model::Comment> {
        self.base.comment(id)
    }
    fn user(&self, id: u64) -> Option<hyscribe_model::User> {
        self.base.user(id)
    }
}

fn head_for(site: &Options, request: &Request) -> String {
    let theme = crate::theme::twentytwentyfive();
    String::from_utf8(wp_head(
        &theme,
        site,
        request,
        &Assets::default(),
        &DocumentTitle::of_site("T"),
    ))
    .unwrap()
}

/// Takes core's `wp_head` callbacks off, as an extension does with
/// `remove_action()`.
struct Removing;

impl hyscribe_model::hooks::Dispatch for Removing {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        let off = [
            ("rel_canonical", 10),
            ("_block_template_render_title_tag", 1),
        ];
        hook == "wp_head" && off.contains(&(function, priority))
    }
}

/// With `rel_canonical` and the title tag taken off, the head has neither,
/// and keeps the shortlink.
#[test]
fn core_s_head_callbacks_taken_off_print_nothing() {
    let site = Options {
        base: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: Vec::new(),
        closed: false,
    };
    let mut single = site.base.request("p=1");
    single.posts = vec![site.post(1).unwrap()];
    let head = head_for(&site, &single);
    assert!(head.contains("<title>T</title>") && head.contains("rel=\"canonical\""));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Removing);
    let head = hyscribe_model::hooks::scoped(&dispatch, || head_for(&site, &single));
    assert!(
        !head.contains("<title>") && !head.contains("rel=\"canonical\""),
        "{head}"
    );
    assert!(head.contains("rel='shortlink'"), "{head}");
    // An embed's `rel_canonical()` is on `embed_head`, which keeps it.
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let request = Request {
        embed: true,
        ..site.base.request("p=1")
    };
    let share = Share {
        secret: "0123456789".into(),
        suffix: "RAND".into(),
    };
    let page =
        hyscribe_model::hooks::scoped(&dispatch, || embed_of(&theme, &site, &request, b"", &share));
    assert!(
        String::from_utf8(page)
            .unwrap()
            .contains("rel=\"canonical\"")
    );
}

/// `wp_robots()`, `rel_canonical()`, `wp_shortlink_wp_head()` and the
/// post comments feed link where PHP prints them as shown.
#[test]
fn head_links_match_php() {
    let site = |options: Vec<(&'static str, &'static [u8])>, closed| Options {
        base: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options,
        closed,
    };
    let search = Request {
        search: Some(b"x".to_vec()),
        get: hyscribe_phpser::parse_str(b"s=x&replytocom=1"),
        ..Request::default()
    };
    let private = site(vec![("blog_public", b"0")], false);
    assert!(
        head_for(&private, &search)
            .contains("<meta name='robots' content='noindex, nofollow' />\n")
    );
    let public = site(vec![("blog_public", b"1")], false);
    assert!(
        head_for(&public, &search).contains(
            "<meta name='robots' content='noindex, follow, max-image-preview:large' />\n"
        )
    );

    // Directives an extension answers that are not an array are not taken.
    let answers = [("wp_robots", Value::Int(1))];
    let (head, _) =
        hyscribe_testkit::hooks::recorded(&answers, || head_for(&private, &Request::default()));
    assert!(
        head.contains("<meta name='robots' content='noindex, nofollow' />\n"),
        "{head}"
    );

    // An extension after core's callbacks that leaves no directive: no tag.
    let emptied: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(Emptied);
    let head = hyscribe_model::hooks::scoped(&emptied, || head_for(&private, &Request::default()));
    assert!(!head.contains("name='robots'"), "{head}");

    let closed = site(Vec::new(), true);
    let mut single = closed.base.request("p=1");
    single.posts = vec![closed.post(1).unwrap()];
    single.page = 2;
    let head = head_for(&closed, &single);
    assert!(
        head.contains(
            "<link rel=\"canonical\" href=\"http://127.0.0.1:8081/?p=1&#038;page=2\" />\n"
        ),
        "{head}"
    );
    let mut private = single.clone();
    private.posts[0].status = "private".into();
    assert!(!head_for(&closed, &private).contains("rel=\"canonical\""));
    // Closed comments still have a feed once there is a comment.
    assert!(
        head.contains(
            "Hello world! Comments Feed\" href=\"http://127.0.0.1:8081/?feed=rss2&#038;p=1\""
        ),
        "{head}"
    );

    // Closed, with no comments: no comments feed.
    let mut page = closed.base.request("page_id=2");
    page.posts = vec![closed.post(2).unwrap()];
    assert!(!head_for(&closed, &page).contains("Sample Page Comments Feed"));
    // A front page shortlink needs show_on_front set to page.
    let posts = site(
        vec![("show_on_front", b"posts"), ("page_on_front", b"2")],
        false,
    );
    let head = head_for(&posts, &posts.base.request("page_id=2"));
    assert!(
        head.contains("<link rel='shortlink' href='http://127.0.0.1:8081/?p=2' />"),
        "{head}"
    );
    let front = site(
        vec![("show_on_front", b"page"), ("page_on_front", b"2")],
        false,
    );
    let page = front.base.request("page_id=2");
    let head = head_for(&front, &page);
    assert!(head.contains("<link rel=\"canonical\" href=\"http://127.0.0.1:8081/\" />\n<link rel='shortlink' href='http://127.0.0.1:8081/' />\n"), "{head}");
}

/// The default install seen from the oracle's address.
fn oracle_site() -> Options {
    Options {
        base: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: vec![("siteurl", b"http://127.0.0.1:8081")],
        closed: false,
    }
}

/// What rendering the template the hierarchy picks for a golden URL the
/// fixture can render enqueued, and its request.
fn rendered(theme: &Theme, site: &Options, path: &str) -> Option<(Request, Assets)> {
    let query = path.strip_prefix("/?").unwrap_or_default();
    let template = match query {
        "" if path == "/" => "home",
        "page_id=2" => "page",
        "p=1" | "p=1&cpage=2" | "p=1&cpage=abc" => "single",
        // The fixture's empty search lists nothing; the HTTP test has it.
        "s=hello" => "search",
        "cat=1" | "m=2026" | "m=202610" | "m=20261027" => "archive",
        "p=999" | "cat=999" => "404",
        _ => return None,
    };
    let request = site.base.request(query);
    let (_, markup) = theme.template(&[template.to_string()]).unwrap();
    let (_, assets) = crate::template::render_template(theme, site, &request, markup);
    Some((request, assets))
}

/// The page heads of `reference/head/golden.sh` the fixture can render,
/// rendered here with the template the hierarchy picks; HyScribe is the
/// generator and the RSD tag is left out.
#[test]
fn page_heads_match_php() {
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let golden = include_str!("../../tests/golden/head.tsv");
    let mut checked = 0;
    for line in golden.lines() {
        let (path, php) = line.split_once('\t').unwrap();
        let path = String::from_utf8(unhex(path)).unwrap();
        let Some((request, assets)) = rendered(&theme, &site, &path) else {
            continue;
        };
        let mut php = String::from_utf8(unhex(php)).unwrap();
        if let Some(start) = php.find("<link rel=\"EditURI\"") {
            let end = start + php.get(start..).unwrap().find("/>\n").unwrap() + 3;
            php.replace_range(start..end, "");
        }
        let php = php.replace(
            "WordPress 7.2",
            &format!("HyScribe {}", env!("CARGO_PKG_VERSION")),
        );
        let title_start = php.find("<title>").unwrap() + 7;
        let title = php
            .get(
                title_start
                    ..title_start + php.get(title_start..).unwrap().find("</title>").unwrap(),
            )
            .unwrap();
        let ours = String::from_utf8(wp_head(
            &theme,
            &site,
            &request,
            &assets,
            &DocumentTitle::of_site(title),
        ))
        .unwrap();
        assert_eq!(ours, php, "{path}");
        checked += 1;
    }
    assert_eq!(checked, 12);
}

/// The footers of `reference/head/golden.sh` the fixture can render.
#[test]
fn page_footers_match_php() {
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let golden = include_str!("../../tests/golden/footer.tsv");
    let mut checked = 0;
    for line in golden.lines() {
        let (path, php) = line.split_once('\t').unwrap();
        let path = String::from_utf8(unhex(path)).unwrap();
        let Some((_, assets)) = rendered(&theme, &site, &path) else {
            continue;
        };
        let ours = String::from_utf8(wp_footer(&site, &assets)).unwrap();
        assert_eq!(ours, String::from_utf8(unhex(php)).unwrap(), "{path}");
        checked += 1;
    }
    assert_eq!(checked, 12);
}

/// The footer scripts print in the order they were enqueued: the player's
/// of a song in the content of an attachment page, which renders before
/// the comments' reply script, and the reply script first where the
/// comments come first.
#[test]
fn footer_scripts_print_in_enqueue_order() {
    let site = oracle_site();
    let ids = |scripts: &[&str]| {
        let assets = Assets {
            scripts: scripts.iter().map(ToString::to_string).collect(),
            ..Assets::default()
        };
        let footer = String::from_utf8(wp_footer(&site, &assets)).unwrap();
        let at = |id: &str| footer.find(&format!("id=\"{id}\"")).unwrap();
        (at("comment-reply-js"), at("wp-mediaelement-js"))
    };
    let (reply, media) = ids(&["wp-mediaelement", "comment-reply"]);
    assert!(media < reply);
    let (reply, media) = ids(&["comment-reply", "wp-mediaelement"]);
    assert!(reply < media);
}

/// `wp_maybe_inline_styles()` inlines up to the limit itself: two halves
/// fit, and one byte more does not.
#[test]
fn inline_budget_is_inclusive() {
    let half: &'static str = Box::leak("a".repeat(INLINE_LIMIT / 2).into_boxed_str());
    let mut queue = vec![
        Style::file("a", "/a.css", half, None),
        Style::file("b", "/b.css", half, None),
    ];
    inline_styles(&mut queue);
    assert!(queue.iter().all(|style| style.src.is_none()));
    let more: &'static str = Box::leak("a".repeat(INLINE_LIMIT / 2 + 1).into_boxed_str());
    let mut queue = vec![
        Style::file("a", "/a.css", half, None),
        Style::file("b", "/b.css", more, None),
    ];
    inline_styles(&mut queue);
    assert_eq!(queue.iter().filter(|style| style.src.is_some()).count(), 1);
}

/// The theme's checkmark list style follows the list block's stylesheet,
/// as PHP prints it on the Theme Test Data's pages with lists.
#[test]
fn block_style_css_follows_its_block_stylesheet() {
    let theme = crate::theme::twentytwentyfive();
    let assets = Assets {
        styles: vec!["wp-block-list".into()],
        ..Assets::default()
    };
    let head = wp_head(
        &theme,
        &oracle_site(),
        &Request::default(),
        &assets,
        &crate::head::DocumentTitle::of_site("T"),
    );
    let php = "<style id=\"wp-block-list-inline-css\">\nol,ul{box-sizing:border-box}:root :where(.wp-block-list.has-background){padding:var(--wp--style--block-background-padding,1.25em 2.375em)}\n\n\t\t\t\tul.is-style-checkmark-list {\n\t\t\t\t\tlist-style-type: \"\\2713\";\n\t\t\t\t}\n\n\t\t\t\tul.is-style-checkmark-list li {\n\t\t\t\t\tpadding-inline-start: 1ch;\n\t\t\t\t}\n/*# sourceURL=wp-block-list-inline-css */\n</style>\n";
    let head = String::from_utf8(head).unwrap();
    assert!(head.contains(php), "{head}");
}

/// A stylesheet left out of the inline budget links from the site's
/// address when registered by its path, as `WP_Styles::_css_href()` does
/// for the block library's common styles on the Theme Test Data's pages.
#[test]
fn stylesheet_paths_link_from_the_site() {
    let link = |src| {
        let style = Style::file("a", src, "", Some("1"));
        String::from_utf8(style.print("http://example.test")).unwrap()
    };
    let html =
        |href| format!("<link rel='stylesheet' id='a-css' href='{href}?ver=1' media='all' />\n");
    assert_eq!(link("/a.css"), html("http://example.test/a.css"));
    for src in [
        "http://cdn.test/a.css",
        "https://cdn.test/a.css",
        "//cdn.test/a.css",
    ] {
        assert_eq!(link(src), html(src));
    }
}

/// PHP's robots tag through its title for `path`, from
/// `reference/loader/golden.sh`.
fn loader_head(path: &str) -> String {
    let golden = include_str!("../../../hyscribe-http/tests/golden/loader.tsv");
    let key: String = path.bytes().map(|b| format!("{b:02x}")).collect();
    let line = golden
        .lines()
        .find(|l| l.starts_with(&format!("{key}\t")))
        .unwrap();
    String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap()
}

fn loader_site() -> Options {
    Options {
        base: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: Vec::new(),
        closed: false,
    }
}

/// `wp_post_preview_js()` names the global post, as PHP prints it for
/// `?preview=true&pagename=sample-page`, and a preview of nothing prints
/// none.
#[test]
fn preview_script_matches_php() {
    let php = loader_head("/?preview=true&pagename=sample-page");
    let script = php
        .get(php.find("<script>").unwrap()..php.find("<title>").unwrap())
        .unwrap();
    let page = hyscribe_model::Post {
        id: 2,
        ..hyscribe_model::Post::default()
    };
    let preview = Request {
        preview: true,
        posts: vec![page],
        ..Request::default()
    };
    assert!(head_for(&loader_site(), &preview).contains(script));
    let nothing = Request {
        preview: true,
        ..Request::default()
    };
    assert!(!head_for(&loader_site(), &nothing).contains("<script>\n\t( function"));
}

/// An unapproved comment's preview link is not indexed; either var alone
/// changes nothing.
#[test]
fn unapproved_comment_robots_match_php() {
    for query in [
        "p=1&unapproved=1&moderation-hash=x",
        "p=1&unapproved=1",
        "p=1&moderation-hash=x",
    ] {
        let php = loader_head(&format!("/?{query}"));
        let robots = php.lines().next().unwrap();
        let request = Request {
            get: hyscribe_phpser::parse_str(query.as_bytes()),
            vars: hyscribe_phpser::parse_str(query.as_bytes()),
            ..Request::default()
        };
        assert!(
            head_for(&loader_site(), &request).contains(robots),
            "{query}"
        );
    }
}

/// Embed pages of `reference/embed/golden.sh`: a post's card, with and
/// without comments, and the 404 one, with the golden's secret and suffix.
#[test]
fn embed_pages_match_php() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/embed.tsv");
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let share = Share {
        secret: "0123456789".into(),
        suffix: "RAND".into(),
    };
    for query in ["p=1", "page_id=2", "p=999"] {
        let path = format!("/?{query}&embed=true");
        let key: String = path.bytes().map(|b| format!("{b:02x}")).collect();
        let line = golden
            .lines()
            .find(|l| l.starts_with(&format!("{key}\t")))
            .unwrap();
        let php = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
        let title = php
            .get(php.find("<title>").unwrap() + 7..php.find("</title>").unwrap())
            .unwrap();
        let request = Request {
            embed: true,
            ..site.base.request(query)
        };
        let ours = embed_of(&theme, &site, &request, title.as_bytes(), &share);
        assert_eq!(String::from_utf8(ours).unwrap(), php, "{path}");
    }
}

/// `print_embed_comments_button()` of an open post without comments links
/// the comment form, in the plural.
#[test]
fn an_embed_without_comments_links_the_form() {
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let mut request = Request {
        embed: true,
        ..site.base.request("p=1")
    };
    request.posts[0].comment_count = 0;
    let share = Share {
        secret: "0123456789".into(),
        suffix: "RAND".into(),
    };
    let page = String::from_utf8(embed_of(&theme, &site, &request, b"", &share)).unwrap();
    assert!(page.contains(
        "<a href=\"http://127.0.0.1:8081/?p=1#respond\" target=\"_top\">\n\t\t\t<span class=\"dashicons dashicons-admin-comments\"></span>\n\t\t\t0 <span class=\"screen-reader-text\">Comments</span>"
    ));
}

/// A closed post with comments still shows their count, linked to them.
#[test]
fn a_closed_embed_with_comments_counts_them() {
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let mut request = Request {
        embed: true,
        ..site.base.request("p=1")
    };
    request.posts[0].comment_count = 2;
    request.posts[0].comment_status = "closed".into();
    let share = Share {
        secret: "0123456789".into(),
        suffix: "RAND".into(),
    };
    let page = String::from_utf8(embed_of(&theme, &site, &request, b"", &share)).unwrap();
    assert!(page.contains("?p=1#comments\" target=\"_top\">"));
    assert!(page.contains("2 <span class=\"screen-reader-text\">Comments</span>"));
}

/// Every case of `reference/script-module-data/golden.sh`: the
/// Interactivity API's state after its blocks render, each case a request.
#[test]
fn script_module_data_matches_php() {
    let theme = crate::theme::twentytwentyfive();
    let request = Request::default();
    let site = crate::fixture::DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let registry = registered_modules("http://127.0.0.1:8081");
    let golden = include_str!("../../tests/golden/script-module-data.tsv");
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let mut renderer = crate::template::Renderer::new(&theme, &site, &request);
        renderer.unique_id = fields[0].parse().unwrap();
        let markup = unhex(fields[1]);
        renderer.render(&markup);
        let modules = Modules {
            registry: &registry,
            queue: &renderer.assets.modules,
            imports: &[],
        };
        assert_eq!(
            String::from_utf8_lossy(&modules.data(
                &renderer.assets.config,
                &renderer.assets.state,
                &renderer.assets.derived
            )),
            String::from_utf8_lossy(&unhex(fields[2])),
            "{}",
            String::from_utf8_lossy(&markup)
        );
    }
    assert_eq!(golden.lines().count(), 7);
}

/// The state prints only on a page that loads the Interactivity API,
/// queued itself or imported.
#[test]
fn script_module_data_needs_the_interactivity_api() {
    let registry = registered_modules("http://s.test");
    let state = [(
        hyscribe_phpser::Key::String(b"ns".to_vec()),
        Value::Array(vec![(hyscribe_phpser::Key::Int(0), Value::Int(1))]),
    )];
    let data = |queue: &[&str]| {
        let queue: Vec<String> = queue.iter().map(|id| (*id).to_string()).collect();
        Modules {
            registry: &registry,
            queue: &queue,
            imports: &[],
        }
        .data(&[], &state, &[])
    };
    assert_eq!(data(&["@wordpress/a11y"]), [] as [u8; 0]);
    assert_ne!(data(&["@wordpress/interactivity"]), [] as [u8; 0]);
}

/// With no state and no configuration there is nothing of core's to print,
/// a page that loads the router too; and a page without the router prints
/// its state alone, with no messages.
#[test]
fn core_module_data_follows_the_state_and_the_router() {
    let registry = registered_modules("http://s.test");
    let state = [(
        hyscribe_phpser::Key::String(b"ns".to_vec()),
        Value::Array(vec![(hyscribe_phpser::Key::Int(0), Value::Int(1))]),
    )];
    let data = |queue: &[&str], state: &[(Key, Value)]| {
        let queue: Vec<String> = queue.iter().map(|id| (*id).to_string()).collect();
        let modules = Modules {
            registry: &registry,
            queue: &queue,
            imports: &[],
        };
        String::from_utf8(modules.data(&[], state, &[])).unwrap()
    };
    let router = ["@wordpress/block-library/query/view"];
    assert_eq!(data(&router, &[]), "");
    assert_eq!(data(&["@wordpress/interactivity"], &[]), "");
    let plain = data(&["@wordpress/interactivity"], &state);
    assert_eq!(plain.matches("<script").count(), 1, "{plain}");
    assert!(!plain.contains("Loading page"), "{plain}");
    assert!(data(&router, &state).contains("Loading page"));
}

/// A page that loads the router (the query block's view imports it) prints
/// its messages after the state, and the `@wordpress/a11y` module it imports
/// brings its live regions into the footer; a page without them prints
/// neither.
#[test]
fn the_router_brings_its_messages_and_the_a11y_regions() {
    let registry = registered_modules("http://s.test");
    let state = [(
        hyscribe_phpser::Key::String(b"core/router".to_vec()),
        Value::Array(vec![(
            hyscribe_phpser::Key::String(b"url".to_vec()),
            Value::String(b"http://s.test/".to_vec()),
        )]),
    )];
    let queue = vec!["@wordpress/block-library/query/view".to_string()];
    let data = Modules {
        registry: &registry,
        queue: &queue,
        imports: &[],
    }
    .data(&[], &state, &[]);
    let data = String::from_utf8(data).unwrap();
    assert!(data.contains(r#"id="wp-script-module-data-@wordpress/interactivity""#));
    assert!(
        data.contains(
            r#"{"i18n":{"loading":"Loading page, please wait.","loaded":"Page Loaded."}}"#
        )
    );
    let plain = vec!["@wordpress/interactivity".to_string()];
    let data = Modules {
        registry: &registry,
        queue: &plain,
        imports: &[],
    }
    .data(&[], &state, &[]);
    assert!(!String::from_utf8(data).unwrap().contains("i18n"));
    let assets = |modules: Vec<String>| Assets {
        modules,
        ..Assets::default()
    };
    let site = oracle_site();
    let regions = footer::a11y_container(&site, "http://s.test", &assets(queue));
    assert!(
        String::from_utf8(regions)
            .unwrap()
            .contains("a11y-speak-polite")
    );
    assert!(footer::a11y_container(&site, "http://s.test", &assets(plain)).is_empty());
}

/// The router's footer markup follows the state data, only on a page with a
/// router region.
#[test]
fn the_router_region_adds_the_loading_bar_to_the_footer() {
    let site = oracle_site();
    let mut assets = Assets::default();
    let plain = String::from_utf8(footer::footer_actions(
        &site,
        "http://s.test",
        &assets,
        false,
    ))
    .unwrap();
    assert!(!plain.contains("wp-interactivity-router-loading-bar"));
    assets.router_region = true;
    let with = String::from_utf8(footer::footer_actions(
        &site,
        "http://s.test",
        &assets,
        false,
    ))
    .unwrap();
    assert!(with.ends_with(ROUTER_MARKUP), "{with}");
    assert!(with.contains("wp-interactivity-router-loading-bar"));
    let regions = |id: &str| {
        let assets = Assets {
            modules: vec![id.to_string()],
            ..Assets::default()
        };
        footer::a11y_container(&site, "http://s.test", &assets)
    };
    assert!(!regions("@wordpress/block-library/query/view").is_empty());
    // A module with imports that do not include the a11y module.
    let registry = registered_modules("http://s.test");
    let without = registry
        .iter()
        .find(|m| {
            let queue = vec![m.id.clone()];
            let deps = Modules {
                registry: &registry,
                queue: &queue,
                imports: &[],
            }
            .dependencies(&queue, false);
            !deps.is_empty() && !deps.iter().any(|d| d == "@wordpress/a11y")
        })
        .expect("a module with other imports only");
    assert!(regions(&without.id).is_empty());
}

/// Classic scripts' imports in the admin: each once, registered ones only.
#[test]
fn the_admin_import_map() {
    let worker = "@wordpress/vips/worker".to_string();
    let (map, a11y) =
        admin_script_modules("http://h", &[worker.clone(), "x".into(), worker], &[], &[]);
    assert!(!a11y);
    let map = String::from_utf8(map).unwrap();
    assert_eq!(map.matches("vips/worker").count(), 2, "{map}");
    assert_eq!(
        admin_script_modules("http://h", &["x".into()], &[], &[]),
        (Vec::new(), false)
    );
}

/// A module classic scripts import and one it imports are listed once.
#[test]
fn the_admin_import_map_follows_imports() {
    let ids = [
        "@wordpress/block-editor/utils/fit-text-frontend".to_string(),
        "@wordpress/interactivity".into(),
    ];
    let one = String::from_utf8(admin_script_modules("http://h", &ids[..1], &[], &[]).0).unwrap();
    let both = String::from_utf8(admin_script_modules("http://h", &ids, &[], &[]).0).unwrap();
    assert_eq!(one, both);
    assert_eq!(
        one.matches("@wordpress/interactivity\"").count(),
        1,
        "{one}"
    );
}

/// An enqueued module prints after the import map, which holds what it
/// imports, as the block editor's footer has the LaTeX loader; one the
/// registry lacks prints nothing.
#[test]
fn the_admin_prints_enqueued_modules() {
    let queue = [
        "@wordpress/latex-to-mathml/loader".to_string(),
        "nope".to_string(),
    ];
    let printed = String::from_utf8(admin_script_modules("http://h", &[], &queue, &[]).0).unwrap();
    let id = "id=\"@wordpress/latex-to-mathml/loader-js-module\"";
    assert_eq!(printed.matches(id).count(), 1, "{printed}");
    assert!(!printed.contains("nope"), "{printed}");
}

/// The admin's font faces: the theme's, then every style variation's, as
/// `reference/admin-page/golden.sh` records them; a missing child's only
/// the variations', as `reference/appearance/golden.sh` does.
#[test]
fn the_admin_font_faces() {
    let theme = crate::theme::twentytwentyfive();
    let faces = String::from_utf8(theme.admin_font_faces("http://h", true)).unwrap();
    let (theme_faces, variations) = faces.split_once("</style>").unwrap();
    let child = theme.admin_font_faces("http://h", false);
    assert_eq!(String::from_utf8(child).unwrap(), variations.trim_start());
    let theme = theme_faces;
    assert_eq!(theme.matches("@font-face").count(), 2);
    assert_eq!(variations.matches("@font-face").count(), 192);
    assert!(variations.trim_end().ends_with(
        "font-style:italic;font-weight:900;font-display:fallback;src:url('http://h/wp-content/themes/twentytwentyfive/assets/fonts/fira-sans/FiraSans-BlackItalic.woff2') format('woff2');}\n</style>"
    ));
}

/// The faces are kept for an address and `with_theme`, up to four sets of
/// them, and the same each time.
#[test]
fn the_admin_font_faces_are_kept() {
    let theme = crate::theme::twentytwentyfive();
    let first = theme.admin_font_faces("http://a", true);
    assert_eq!(theme.admin_font_faces("http://a", true), first);
    assert!(
        theme
            .admin_font_faces("http://b", true)
            .starts_with(b"<style")
    );
    // Another address, and another `with_theme`, each have their own.
    assert_ne!(theme.admin_font_faces("http://b", true), first);
    assert_ne!(theme.admin_font_faces("http://a", false), first);
    assert_eq!(theme.admin_fonts.lock().unwrap().len(), 3);
    for url in ["http://c", "http://d", "http://e"] {
        theme.admin_font_faces(url, true);
    }
    // The fifth set empties the store first: d, then e, are all it holds.
    assert_eq!(theme.admin_fonts.lock().unwrap().len(), 2);
    assert_eq!(theme.admin_font_faces("http://a", true), first);
}

/// An embed's secret is ten letters and digits, `wp_generate_password()`'s
/// alphabet, drawn afresh each time.
#[test]
fn embed_secrets_are_drawn_from_letters_and_digits() {
    let secrets: Vec<String> = (0..200).map(|_| embed_secret()).collect();
    for secret in &secrets {
        assert_eq!(secret.len(), 10, "{secret}");
        assert!(
            secret.bytes().all(|b| b.is_ascii_alphanumeric()),
            "{secret}"
        );
        let first = secret.bytes().next();
        assert!(secret.bytes().any(|b| Some(b) != first), "{secret}");
    }
    let all = secrets.concat();
    let kinds: [fn(&u8) -> bool; 3] = [
        u8::is_ascii_digit,
        u8::is_ascii_lowercase,
        u8::is_ascii_uppercase,
    ];
    for kind in kinds {
        assert!(all.as_bytes().iter().any(kind));
    }
}

#[test]
fn mediaelement_styles_are_linked_as_wordpress_registers_them() {
    let player = block_style("mediaelement", "http://x.test");
    assert_eq!(
        player.src.as_deref(),
        Some("/wp-includes/js/mediaelement/mediaelementplayer-legacy.min.css")
    );
    assert_eq!(player.version.as_deref(), Some("4.2.17"));
    let shortcode = block_style("wp-mediaelement", "http://x.test");
    assert_eq!(
        shortcode.src.as_deref(),
        Some("/wp-includes/js/mediaelement/wp-mediaelement.min.css")
    );
    assert_eq!(shortcode.version, None);
}

/// A block's `-theme` handle, enqueued by themes supporting
/// `wp-block-styles`, is its `theme.min.css`; a block without one prints
/// nothing.
#[test]
fn block_theme_styles_are_linked_as_wordpress_registers_them() {
    let group = block_style("wp-block-group-theme", "http://x.test");
    assert_eq!(
        group.src.as_deref(),
        Some("http://x.test/wp-includes/blocks/group/theme.min.css")
    );
    assert!(group.css.is_some_and(|css| css.contains("has-background")));
    let none = block_style("wp-block-paragraph-theme", "http://x.test");
    assert!(none.src.is_none() && none.css.is_none() && none.after.is_empty());
}

/// The embed code of the oEmbed golden of `?p=1`, at its size and secret.
#[test]
fn embed_code_matches_php() {
    let golden = include_str!("../../../hyscribe-rest/tests/golden/oembed.tsv");
    let body = unhex(golden.lines().next().unwrap().rsplit('\t').next().unwrap());
    let data = json_decode(&body).unwrap();
    let php = data.get_str("html").unwrap().to_php_string();
    let site = oracle_site();
    let post = site.post(1).unwrap();
    let ours = post_embed_html(&site, &post, (600, 338), "0123456789");
    assert_eq!(
        String::from_utf8(ours).unwrap(),
        String::from_utf8(php).unwrap()
    );
}

/// A site with pretty permalinks that keeps the post query it is asked and
/// answers it with `found`.
struct Named {
    base: Options,
    asked: std::cell::RefCell<Vec<hyscribe_model::PostQuery>>,
    found: Vec<hyscribe_model::Post>,
}

impl Site for Named {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.base.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.base.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.base.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.base.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.base.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.asked.borrow_mut().push(query.clone());
        self.found.clone()
    }
}

/// With pretty permalinks the frame's URL ends in `/embed/`, unless
/// `get_page_by_path()` finds a post, page or attachment of any status at
/// that path: one named `embed` whose parents are named as the permalink's
/// path is, up to a top level one.
#[test]
fn pretty_embed_urls_look_for_a_post_named_embed() {
    let named = |found| Named {
        base: Options {
            options: vec![("permalink_structure", b"/%postname%/")],
            ..oracle_site()
        },
        asked: std::cell::RefCell::default(),
        found,
    };
    let src = |site: &Named| {
        let post = site.post(1).unwrap();
        let html = post_embed_html(site, &post, (600, 338), "0123456789");
        String::from_utf8(html).unwrap()
    };
    let site = named(Vec::new());
    let html = src(&site);
    assert!(
        html.contains(" src=\"http://127.0.0.1:8081/hello-world/embed/#?secret=0123456789\" "),
        "{html}"
    );
    let asked = site.asked.take();
    assert_eq!(
        asked,
        [hyscribe_model::PostQuery {
            post_types: ["post", "page", "attachment"].map(String::from).to_vec(),
            statuses: [
                "publish",
                "future",
                "draft",
                "pending",
                "private",
                "trash",
                "auto-draft",
                "inherit"
            ]
            .map(|status| hyscribe_model::StatusFilter {
                status: status.into(),
                author: None,
                post_type: None
            })
            .to_vec(),
            names: vec!["hello-world".into(), "embed".into()],
            limit: 200,
            ..hyscribe_model::PostQuery::default()
        }]
    );
    let row = |id, name: &str, parent| hyscribe_model::Post {
        id,
        name: name.as_bytes().to_vec(),
        parent,
        post_type: "page".into(),
        status: "draft".into(),
        ..hyscribe_model::Post::default()
    };
    // A page named `embed` at the top level is not below the post.
    let top = named(vec![row(61, "embed", 0)]);
    assert!(src(&top).contains("/hello-world/embed/#?secret="));
    // Below the post, it takes the path, and the frame's URL is the query's.
    let below = named(vec![row(61, "embed", 1), row(1, "hello-world", 0)]);
    let html = src(&below);
    assert!(
        html.contains(" src=\"http://127.0.0.1:8081/hello-world/?embed=true#?secret=0123456789\" "),
        "{html}"
    );
    // The parent has to be in the rows, as the post's name makes it.
    let orphan = named(vec![row(61, "embed", 1)]);
    assert!(src(&orphan).contains("/hello-world/embed/#?secret="));
}

/// A logged in user who shows the toolbar, over the fixture.
struct Toolbar(Options);

impl Site for Toolbar {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn viewer(&self) -> hyscribe_model::Viewer {
        hyscribe_model::Viewer {
            user: 1,
            toolbar: true,
            ..hyscribe_model::Viewer::default()
        }
    }
}

/// With the toolbar, `dashicons` and `admin-bar` follow the first inline
/// style, `admin-bar` with only core's CSS when the site adds none, and its
/// scripts print before the blocks' in the footer.
#[test]
fn the_toolbar_s_styles_and_scripts() {
    let site = Toolbar(oracle_site());
    let theme = crate::theme::twentytwentyfive();
    let request = Request::default();
    let assets = Assets::default();
    let head = wp_head(
        &theme,
        &site,
        &request,
        &assets,
        &DocumentTitle::of_site("T"),
    );
    let head = String::from_utf8(head).unwrap();
    let dashicons = head.find("id='dashicons-css'").unwrap();
    let bar = head.find("id='admin-bar-css'").unwrap();
    assert!(head.find("wp-img-auto-sizes-contain").unwrap() < dashicons && dashicons < bar);
    assert!(head.contains(
        "@media print { #wpadminbar { display:none; } }\n/*# sourceURL=admin-bar-inline-css */"
    ));
    let assets = Assets {
        scripts: vec!["comment-reply".into()],
        ..Assets::default()
    };
    let footer = String::from_utf8(wp_footer(&site, &assets)).unwrap();
    let at = |id: &str| footer.find(&format!("id=\"{id}\"")).unwrap();
    assert!(at("hoverintent-js-js") < at("admin-bar-js"));
    assert!(at("admin-bar-js") < at("comment-reply-js"));
}

/// Only `<script` and `</script` ended by a space, `/` or `>` are escaped.
#[test]
fn script_text_escapes_only_whole_tags() {
    assert_eq!(script_text(b"a<script>b"), b"a<\\u0073cript>b");
    assert_eq!(script_text(b"</SCRIPT x"), b"</\\u0053CRIPT x");
    // Named but not ended, ended but not named.
    assert_eq!(script_text(b"<scripts x"), b"<scripts x");
    assert_eq!(script_text(b"<abcdef>"), b"<abcdef>");
    assert_eq!(script_text(b"1 < 2 <"), b"1 < 2 <");
}

/// The lightbox overlay is kept from the first image, and goes ahead of the
/// router's markup only when no router region came first.
#[test]
fn the_overlay_is_added_once() {
    let mut assets = Assets::default();
    assets.add_overlay(|| b"first".to_vec());
    assets.add_overlay(|| unreachable!());
    assert_eq!(assets.overlay.as_deref(), Some(&b"first"[..]));
    assert!(assets.overlay_first);
    let mut after_router = Assets {
        router_region: true,
        ..Assets::default()
    };
    after_router.add_overlay(Vec::new);
    assert!(!after_router.overlay_first);
}

/// The admin prints the screen reader regions for a page that loads the
/// `@wordpress/a11y` module: as an enqueued module, or in its import map
/// because a script's module dependency imports it.
#[test]
fn the_admin_knows_when_the_a11y_module_loads() {
    let a11y = "@wordpress/a11y".to_string();
    assert!(admin_script_modules("http://h", &[], std::slice::from_ref(&a11y), &[]).1);
    assert!(admin_script_modules("http://h", std::slice::from_ref(&a11y), &[], &[]).1);
    let fields = "@wordpress/core-fields/page".to_string();
    let (map, loaded) = admin_script_modules("http://h", &[fields], &[], &[]);
    assert!(loaded, "{}", String::from_utf8_lossy(&map));
    assert!(A11Y_REGIONS.contains("a11y-speak-polite"));
}

/// A screen's own modules join the registry; the one it enqueues prints after
/// the import map with a link to preload each module it imports statically.
#[test]
fn the_admin_registers_a_screen_s_own_modules() {
    let own = [
        PageModule {
            id: "page".into(),
            src: "/build/page.js".into(),
            version: None,
            dependencies: vec![
                ("@wordpress/route".into(), "static".into()),
                ("later".into(), "dynamic".into()),
            ],
            data: Some(Value::Array(vec![(
                Key::String(b"a".to_vec()),
                Value::Bool(true),
            )])),
            fetchpriority: "auto".into(),
        },
        PageModule {
            id: "later".into(),
            src: "/build/later.js".into(),
            version: Some("v1".into()),
            dependencies: Vec::new(),
            data: None,
            fetchpriority: "auto".into(),
        },
    ];
    let (printed, a11y) = admin_script_modules("http://h", &[], &["page".to_string()], &own);
    let printed = String::from_utf8(printed).unwrap();
    assert!(!a11y);
    assert!(
        printed.contains("\"later\":\"http://h/build/later.js?ver=v1\""),
        "{printed}"
    );
    assert!(
        printed.contains("id=\"page-js-module\" src=\"http://h/build/page.js?ver=7.2\""),
        "{printed}"
    );
    assert!(printed.contains("<link rel=\"modulepreload\" href=\"http://h/wp-includes/js/dist/script-modules/route/index.min.js"), "{printed}");
    assert_eq!(
        printed.matches("<link rel=\"modulepreload\"").count(),
        1,
        "{printed}"
    );
    assert!(printed.contains("<script id=\"wp-script-module-data-page\" type=\"application/json\">\n{\"a\":true}\n</script>"), "{printed}");
}

/// A screen's own module with an empty version has no `ver` argument, as
/// `wp_register_script_module()` gives it for `null`; one with none gets
/// WordPress's.
#[test]
fn an_own_module_with_an_empty_version_has_no_ver_argument() {
    let module = |id: &str, version: Option<&str>| PageModule {
        id: id.into(),
        src: format!("/build/{id}.js"),
        version: version.map(Into::into),
        dependencies: Vec::new(),
        data: None,
        fetchpriority: "auto".into(),
    };
    let own = [module("free", Some("")), module("pinned", None)];
    let queue = ["free".to_string(), "pinned".to_string()];
    let (printed, _) = admin_script_modules("http://h", &[], &queue, &own);
    let printed = String::from_utf8(printed).unwrap();
    assert!(
        printed.contains("src=\"http://h/build/free.js\""),
        "{printed}"
    );
    assert!(
        printed.contains("src=\"http://h/build/pinned.js?ver=7.2\""),
        "{printed}"
    );
}

/// The embed card's `post_class( 'wp-embed' )` is escaped after the filter.
#[test]
fn an_embed_card_escapes_a_class_a_callback_adds() {
    struct Breakout;
    impl hyscribe_model::hooks::Dispatch for Breakout {
        fn attached(&self, hook: &str) -> bool {
            hook == "post_class"
        }
        fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
            Value::Array(vec![(
                hyscribe_phpser::Key::Int(0),
                Value::String(b"x\" onmouseover=\"y".to_vec()),
            )])
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let theme = crate::theme::twentytwentyfive();
    let site = oracle_site();
    let share = Share {
        secret: "0123456789".into(),
        suffix: "RAND".into(),
    };
    let request = Request {
        embed: true,
        ..site.base.request("p=1")
    };
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Breakout);
    let page = hyscribe_model::hooks::scoped(&dispatch, || {
        embed_of(&theme, &site, &request, b"t", &share)
    });
    let page = String::from_utf8(page).unwrap();
    assert!(
        page.contains("<div class=\"x&quot; onmouseover=&quot;y\">"),
        "{page}"
    );
}

/// A site whose extensions registered script modules.
struct Modular(
    Options,
    crate::site::ExtensionModules,
    crate::site::Interactivity,
);

impl Site for Modular {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn extension_modules(&self) -> crate::site::ExtensionModules {
        self.1.clone()
    }
    fn extension_interactivity(&self) -> crate::site::Interactivity {
        self.2.clone()
    }
}

/// A site whose extensions have one style a block brings, one of
/// `enqueue_block_assets`, and a record of the calls made for them.
struct Blocky(Options, std::sync::Mutex<Vec<String>>);

fn small_link(handle: &str, css: &str) -> classic::Link {
    classic::Link {
        handle: handle.into(),
        href: format!("http://127.0.0.1:8081/wp-content/plugins/x/{handle}.css"),
        version: Some("1.0".into()),
        media: "all".into(),
        after: Vec::new(),
        css: Some(css.into()),
    }
}

impl Site for Blocky {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn extension_styles_of(&self, handle: &str) -> Vec<classic::Link> {
        match handle {
            "blk-style" => vec![small_link("blk-style", "b{}")],
            _ => Vec::new(),
        }
    }
    fn extension_block_styles(&self) -> Vec<classic::Link> {
        vec![small_link("blk-common", "c{}")]
    }
    fn block_assets_phase(&self, running: bool) {
        self.1.lock().unwrap().push(format!("phase {running}"));
    }
    fn enqueue_extension_assets(&self, styles: &[String], scripts: &[String], modules: &[String]) {
        let call = format!("enqueue {styles:?} {scripts:?} {modules:?}");
        self.1.lock().unwrap().push(call);
    }
}

/// The styles and scripts blocks of extensions bring and what runs on
/// `enqueue_block_assets` join the head: scripts are enqueued before the
/// page's `wp_enqueue_scripts`, the phase is announced around the block
/// assets, which print after the block library's, and small ones inline.
#[test]
fn extension_block_assets_join_the_head() {
    let site = Blocky(oracle_site(), Default::default());
    let theme = crate::theme::twentytwentyfive();
    let request = site.0.base.request("p=1");
    let mut assets = Assets::default();
    assets.enqueue_style("blk-style");
    assets.enqueue_ext_script("blk-script");
    let head = wp_head(
        &theme,
        &site,
        &request,
        &assets,
        &DocumentTitle::of_site("T"),
    );
    let head = String::from_utf8(head).unwrap();
    let at = |needle: &str| {
        head.find(needle)
            .unwrap_or_else(|| panic!("{needle}\n{head}"))
    };
    assert!(at("id=\"blk-style-inline-css\"") < at("id=\"wp-block-library-inline-css\""));
    assert!(at("id=\"wp-block-library-inline-css\"") < at("id=\"blk-common-inline-css\""));
    assert!(at("id=\"blk-common-inline-css\"") < at("id=\"global-styles-inline-css\""));
    assert!(head.contains("b{}") && head.contains("c{}"));
    assert_eq!(
        *site.1.lock().unwrap(),
        [
            "enqueue [] [\"blk-script\"] []".to_string(),
            "phase true".to_string(),
            "phase false".to_string()
        ]
    );
}

fn extension_module(id: &str, src: &str, in_footer: bool) -> crate::site::ScriptModule {
    crate::site::ScriptModule {
        id: id.into(),
        src: src.into(),
        version: Value::Bool(false),
        dependencies: Vec::new(),
        in_footer,
        fetchpriority: "auto".into(),
    }
}

/// An extension's modules join core's: the first registration of an id
/// stays, one with no file has no tag, the classic scripts' imports reach the
/// import map, and a block theme prints its footer modules in the footer
/// while a classic theme's footer prints the map and every module.
#[test]
fn extension_modules_join_the_page_s_script_modules() {
    let mut view = extension_module("ext/view", "/wp-content/plugins/x/view.js", false);
    view.dependencies = vec![("ext/base".into(), "static".into())];
    let again = extension_module("ext/view", "/wp-content/plugins/x/other.js", false);
    let base = extension_module("ext/base", "/wp-content/plugins/x/base.js", false);
    let late = extension_module("ext/late", "/wp-content/plugins/x/late.js", true);
    let alias = extension_module("ext/alias", "", false);
    let core = extension_module("@wordpress/a11y", "/wp-content/plugins/x/a11y.js", false);
    let modules = crate::site::ExtensionModules {
        registered: vec![view, again, base.clone(), late, alias, core],
        queue: [
            "ext/view",
            "ext/late",
            "ext/alias",
            "ext/unknown",
            "ext/view",
        ]
        .map(String::from)
        .to_vec(),
        imports: ["ext/base", "ext/base", "ext/nowhere"]
            .map(String::from)
            .to_vec(),
    };
    let site = Modular(oracle_site(), modules, Default::default());
    let theme = crate::theme::twentytwentyfive();
    let request = site.0.base.request("p=1");
    let head = wp_head(
        &theme,
        &site,
        &request,
        &Assets::default(),
        &DocumentTitle::of_site("T"),
    );
    let head = String::from_utf8(head).unwrap();
    assert!(
        head.contains(
            r#"id="ext/view-js-module" src="http://127.0.0.1:8081/wp-content/plugins/x/view.js?ver=7.2""#
        ),
        "{head}"
    );
    assert!(!head.contains("other.js"));
    assert!(!head.contains("a11y.js"));
    assert!(
        head.contains(r#""ext/base":"http://127.0.0.1:8081/wp-content/plugins/x/base.js?ver=7.2""#)
    );
    assert!(head.contains(r#"id="ext/base-js-modulepreload""#));
    assert!(!head.contains("ext/late"));
    assert!(!head.contains("ext/alias-js-module"));
    assert!(!head.contains("ext/unknown"));
    assert!(!head.contains("ext/nowhere"));
    assert_eq!(head.matches(r#""ext/base":"#).count(), 1);
    let assets = Assets::default();
    let footer = footer::footer_actions(&site, "http://127.0.0.1:8081", &assets, false);
    let footer = String::from_utf8(footer).unwrap();
    assert!(footer.contains(r#"id="ext/late-js-module""#), "{footer}");
    assert!(!footer.contains("ext/view-js-module"));
    assert!(!footer.contains("importmap"));
    let classic = footer::footer_actions(&site, "http://127.0.0.1:8081", &assets, true);
    let classic = String::from_utf8(classic).unwrap();
    for wanted in [
        r#"type="importmap""#,
        r#"id="ext/view-js-module""#,
        r#"id="ext/late-js-module""#,
        r#"id="ext/base-js-modulepreload""#,
    ] {
        assert!(classic.contains(wanted), "{wanted} {classic}");
    }
    assert!(!classic.contains("ext/alias-js-module"));
    // Without extensions the classic footer prints no import map.
    let plain = oracle_site();
    let none = footer::footer_actions(&plain, "http://127.0.0.1:8081", &assets, true);
    assert!(!String::from_utf8(none).unwrap().contains("importmap"));
    // An import an extension's script names is a dependency of the page's
    // import map even when no module is queued.
    let only = Modular(
        oracle_site(),
        crate::site::ExtensionModules {
            registered: vec![base],
            imports: vec!["ext/base".into()],
            ..Default::default()
        },
        Default::default(),
    );
    let map = footer::footer_actions(&only, "http://127.0.0.1:8081", &assets, true);
    assert!(String::from_utf8(map).unwrap().contains(r#""ext/base":"#));
}

/// Filters of `script_module_data_{$id}`, which an extension attaches.
struct ModuleData;

impl hyscribe_model::hooks::Dispatch for ModuleData {
    fn attached(&self, hook: &str) -> bool {
        hook.starts_with("script_module_data_")
    }

    fn filter(&self, hook: &str, value: Value, _: &[Value]) -> Value {
        let add = |value: Value, key: &str, with: Value| match value {
            Value::Array(mut entries) => {
                entries.push((hyscribe_phpser::Key::String(key.as_bytes().to_vec()), with));
                Value::Array(entries)
            }
            other => other,
        };
        match hook {
            "script_module_data_ext/view" => add(value, "who", Value::String(b"all".to_vec())),
            "script_module_data_@wordpress/interactivity" => add(value, "extra", Value::Bool(true)),
            "script_module_data_ext/late" => Value::Null,
            _ => value,
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

/// What extensions seeded the Interactivity API with is the page's state
/// and configuration beside core's, and `script_module_data_{$id}` filters
/// each loadable module's data, the queued modules and the imports, printing
/// what is an array and not empty.
#[test]
fn extension_state_and_module_data_join_the_page_s() {
    let key = |name: &str| hyscribe_phpser::Key::String(name.as_bytes().to_vec());
    let store = |name: &str, field: &str, value: Value| {
        (key(name), Value::Array(vec![(key(field), value)]))
    };
    let mut view = extension_module("ext/view", "/wp-content/plugins/x/view.js", false);
    view.dependencies = vec![
        ("@wordpress/interactivity".into(), "static".into()),
        ("ext/base".into(), "static".into()),
    ];
    let late = extension_module("ext/late", "/wp-content/plugins/x/late.js", true);
    let base = extension_module("ext/base", "/wp-content/plugins/x/base.js", false);
    let modules = crate::site::ExtensionModules {
        registered: vec![view, late, base],
        queue: vec!["ext/view".into(), "ext/late".into()],
        imports: Vec::new(),
    };
    let seeded = crate::site::Interactivity {
        state: vec![store("ext/cart", "count", Value::Int(1))].into(),
        config: vec![store("ext/cart", "url", Value::String(b"/c".to_vec()))].into(),
    };
    let site = Modular(oracle_site(), modules, seeded);
    let assets = Assets {
        state: vec![store("core/x", "open", Value::Bool(true))],
        ..Assets::default()
    };
    let footer = |assets: &Assets| {
        let footer = footer::footer_actions(&site, "http://127.0.0.1:8081", assets, true);
        String::from_utf8(footer).unwrap()
    };
    let plain = footer(&assets);
    assert!(
        plain.contains(r#"{"config":{"ext/cart":{"url":"/c"}},"state":{"core/x":{"open":true},"ext/cart":{"count":1}}}"#),
        "{plain}"
    );
    assert!(!plain.contains("wp-script-module-data-ext/view"), "{plain}");
    let filters: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(ModuleData);
    let filtered = hyscribe_model::hooks::scoped(&filters, || footer(&assets));
    assert!(filtered.contains(r#""extra":true}"#), "{filtered}");
    let own = r#"<script id="wp-script-module-data-ext/view" type="application/json">
{"who":"all"}
</script>"#;
    assert!(filtered.contains(own), "{filtered}");
    // A filter's answer that is not an array prints nothing, nor does a
    // module with no data.
    assert!(!filtered.contains("data-ext/late"), "{filtered}");
    assert!(!filtered.contains("data-ext/base"), "{filtered}");
    // The queue's modules go before the import map's.
    let at = |id: &str| {
        filtered
            .find(&format!("wp-script-module-data-{id}\""))
            .unwrap()
    };
    assert!(
        at("ext/view") < at("@wordpress/interactivity"),
        "{filtered}"
    );
    // A page without the Interactivity API prints no state of extensions'.
    let bare = Modular(
        oracle_site(),
        crate::site::ExtensionModules::default(),
        site.2.clone(),
    );
    let none = footer::footer_actions(&bare, "http://127.0.0.1:8081", &Assets::default(), true);
    assert!(!String::from_utf8(none).unwrap().contains("ext/cart"));
}

/// The a11y regions print when `@wordpress/a11y` is queued directly or
/// imported by a classic script, and a module both queued and imported has
/// its data filtered once.
#[test]
fn a11y_regions_follow_queued_and_imported_modules() {
    let a11y = A11Y.to_string();
    let queued = Modular(
        oracle_site(),
        crate::site::ExtensionModules {
            queue: vec![a11y.clone()],
            ..Default::default()
        },
        Default::default(),
    );
    let imported = Modular(
        oracle_site(),
        crate::site::ExtensionModules {
            imports: vec![a11y.clone()],
            ..Default::default()
        },
        Default::default(),
    );
    let view = extension_module("ext/view", "/wp-content/plugins/x/view.js", false);
    let both = Modular(
        oracle_site(),
        crate::site::ExtensionModules {
            registered: vec![view],
            queue: vec!["ext/view".into(), a11y.clone()],
            imports: vec!["ext/view".into(), a11y],
        },
        Default::default(),
    );
    for site in [&queued, &imported, &both] {
        let regions = footer::a11y_container(site, "http://s.test", &Assets::default());
        assert_eq!(regions, A11Y_REGIONS.as_bytes());
    }
    let filters: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(ModuleData);
    let out = hyscribe_model::hooks::scoped(&filters, || {
        footer::footer_actions(&both, "http://s.test", &Assets::default(), true)
    });
    let out = String::from_utf8(out).unwrap();
    assert_eq!(out.matches("wp-script-module-data-ext/view").count(), 1);
}

/// `wp_resource_hints` is asked once for each relation, with the hosts for
/// `dns-prefetch` and an empty list for the rest; what it answers is cleaned
/// as core cleans it: http and https only, each address once, reduced to its
/// host for `dns-prefetch` and `preconnect`.
#[test]
fn resource_hints_follow_the_filter() {
    let print = |hosts: &[Vec<u8>]| hints::resource_hints(hosts, ("wp_head", 2));
    assert!(print(&[]).is_empty());
    let text = |t: &str| Value::String(t.as_bytes().to_vec());
    let key = |t: &str| hyscribe_phpser::Key::String(t.as_bytes().to_vec());
    let answer = Value::Array(vec![
        (hyscribe_phpser::Key::Int(0), text("https://cdn.test/a.css")),
        (hyscribe_phpser::Key::Int(1), text("https://cdn.test/a.css")),
        (hyscribe_phpser::Key::Int(2), text("ftp://bad.test/x")),
        (
            hyscribe_phpser::Key::Int(3),
            Value::Array(vec![
                (key("href"), text("http://f.test/font.woff2?x=1&y=2")),
                (key("as"), text("font")),
                (key("crossorigin"), text("")),
                (key("onload"), text("alert(1)")),
                (hyscribe_phpser::Key::Int(0), text("a'b")),
            ]),
        ),
        (
            hyscribe_phpser::Key::Int(4),
            Value::Array(vec![(key("as"), text("x"))]),
        ),
        (hyscribe_phpser::Key::Int(5), Value::Null),
        (hyscribe_phpser::Key::Int(6), text("/relative")),
    ]);
    let (html, fired) = hyscribe_testkit::hooks::recorded(&[("wp_resource_hints", answer)], || {
        String::from_utf8(print(&[b"far.test".to_vec()])).unwrap()
    });
    assert_eq!(fired.len(), 4);
    let given = Value::Array(vec![(hyscribe_phpser::Key::Int(0), text("far.test"))]);
    assert_eq!(fired[0].1, given);
    assert_eq!(fired[1].1, Value::Array(Vec::new()));
    assert_eq!(fired[0].2, vec![text("dns-prefetch")]);
    assert_eq!(fired[3].2, vec![text("prerender")]);
    assert_eq!(
        html,
        "<link rel='dns-prefetch' href='//cdn.test' />\n\
         <link href='//f.test' as='font' crossorigin='' a&#039;b rel='dns-prefetch' />\n\
         <link rel='preconnect' href='https://cdn.test' />\n\
         <link href='http://f.test' as='font' crossorigin='' a&#039;b rel='preconnect' />\n\
         <link rel='prefetch' href='https://cdn.test/a.css' />\n\
         <link href='http://f.test/font.woff2?x=1&#038;y=2' as='font' crossorigin='' a&#039;b rel='prefetch' />\n\
         <link rel='prefetch' href='/relative' />\n\
         <link rel='prerender' href='https://cdn.test/a.css' />\n\
         <link href='http://f.test/font.woff2?x=1&#038;y=2' as='font' crossorigin='' a&#039;b rel='prerender' />\n\
         <link rel='prerender' href='/relative' />\n"
    );
}

/// Without a filter the hosts alone are hinted at, for `dns-prefetch`.
#[test]
fn the_hosts_are_hinted_at_without_a_filter() {
    let hosts = [b"far.test".to_vec(), b"cdn.test".to_vec()];
    let html = hints::resource_hints(&hosts, ("wp_head", 2));
    assert_eq!(
        String::from_utf8(html).unwrap(),
        "<link rel='dns-prefetch' href='//far.test' />\n\
         <link rel='dns-prefetch' href='//cdn.test' />\n"
    );
}

/// The first of two entries for one address is kept, unless they only share
/// a host, where the later attributes take the first's place; `rel` is
/// always core's, and a value that is no scalar is left out.
#[test]
fn a_repeated_hint_keeps_one_link() {
    let text = |t: &str| Value::String(t.as_bytes().to_vec());
    let key = |t: &str| hyscribe_phpser::Key::String(t.as_bytes().to_vec());
    let style = |href: &str, kind: &str| {
        Value::Array(vec![
            (key("rel"), text("stylesheet")),
            (key("href"), text(href)),
            (key("type"), text(kind)),
            (key("as"), Value::Array(Vec::new())),
            (key("pr"), Value::Null),
        ])
    };
    let urls = [
        style("https://cdn.test/a.css", "first"),
        text("https://font.test/f.woff2"),
        style("https://cdn.test/a.css", "again"),
        style("https://cdn.test/b.css", "other"),
    ];
    let answer = Value::Array(
        (0..)
            .map(hyscribe_phpser::Key::Int)
            .zip(urls)
            .collect::<Vec<_>>(),
    );
    let (html, _) = hyscribe_testkit::hooks::recorded(&[("wp_resource_hints", answer)], || {
        String::from_utf8(hints::resource_hints(&[], ("wp_head", 2))).unwrap()
    });
    let lines: Vec<&str> = html.lines().collect();
    assert_eq!(
        lines[..7],
        [
            "<link rel='dns-prefetch' href='//cdn.test' type='other' />",
            "<link rel='dns-prefetch' href='//font.test' />",
            "<link rel='preconnect' href='https://cdn.test' type='other' />",
            "<link rel='preconnect' href='https://font.test' />",
            "<link rel='prefetch' href='https://cdn.test/a.css' type='first' />",
            "<link rel='prefetch' href='https://font.test/f.woff2' />",
            "<link rel='prefetch' href='https://cdn.test/b.css' type='other' />",
        ]
    );
}

/// A filter that answers no list hints at nothing, for each relation.
#[test]
fn an_answer_that_is_no_list_hints_at_nothing() {
    let (html, fired) = hyscribe_testkit::hooks::recorded(
        &[(
            "wp_resource_hints",
            Value::String(b"https://cdn.test".to_vec()),
        )],
        || {
            String::from_utf8(hints::resource_hints(
                &[b"cdn.test".to_vec()],
                ("wp_head", 2),
            ))
            .unwrap()
        },
    );
    assert_eq!(html, "");
    // Each relation is still asked.
    assert_eq!(fired.len(), 4);
}

/// Each other site once, in the order first met; the site's own host and
/// addresses without a host are not hinted at.
#[test]
fn unique_hosts_leave_the_site_out() {
    let sources = [
        "https://cdn.test/a.js",
        "http://s.test/wp-includes/b.js",
        "/wp-includes/c.js",
        "//font.test/f.css",
        "http://cdn.test/d.css",
    ];
    let hosts = hints::unique_hosts(sources.into_iter(), b"http://s.test/blog");
    assert_eq!(hosts, [b"cdn.test".to_vec(), b"font.test".to_vec()]);
}

/// A site with one Additional CSS post, and with its home on HTTPS and a
/// migration required when the second field is set.
struct Styled(Vec<u8>, bool);

impl Site for Styled {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "siteurl" if self.1 => Some(b"https://a.test".to_vec()),
            "https_migration_required" if self.1 => Some(b"1".to_vec()),
            _ => None,
        }
    }
    fn home_url(&self) -> Vec<u8> {
        if self.1 {
            b"https://a.test".to_vec()
        } else {
            Vec::new()
        }
    }
    fn post(&self, _: u64) -> Option<hyscribe_model::Post> {
        None
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
    fn custom_css_post(&self, _: &str) -> Vec<u8> {
        self.0.clone()
    }
}

/// The same site answering a Customizer preview.
struct Previewed(Styled);

impl Site for Previewed {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn custom_css_post(&self, stylesheet: &str) -> Vec<u8> {
        self.0.custom_css_post(stylesheet)
    }
    fn customize_preview(&self) -> bool {
        true
    }
}

/// In a Customizer preview the style tag is printed even when it is empty,
/// so the frame has one to fill, and a block theme's Additional CSS sits
/// between the milestone comments the frame finds it by, which the CSS
/// itself never keeps.
#[test]
fn a_preview_prints_the_additional_css_for_the_frame() {
    let css =
        |text: &str| wp_custom_css_cb(&Previewed(Styled(text.as_bytes().to_vec(), false)), "t");
    assert_eq!(css(""), b"<style id=\"wp-custom-css\">\n\n</style>\n");
    assert_eq!(css("0"), b"<style id=\"wp-custom-css\">\n0\n</style>\n");
    assert_eq!(css("p{}"), b"<style id=\"wp-custom-css\">\np{}\n</style>\n");
    assert_eq!(
        milestoned("p{}"),
        "/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/\np{}\n/*END_CUSTOMIZER_CUSTOM_CSS*/"
    );
    assert_eq!(
        milestoned("/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/a/*END_CUSTOMIZER_CUSTOM_CSS*/b"),
        "/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/\nab\n/*END_CUSTOMIZER_CUSTOM_CSS*/"
    );
    assert_eq!(
        milestoned(""),
        "/*BEGIN_CUSTOMIZER_CUSTOM_CSS*/\n\n/*END_CUSTOMIZER_CUSTOM_CSS*/"
    );
}

/// An extension that took `wp_custom_css_cb` off `wp_head`.
struct CssOff;

impl hyscribe_model::hooks::Dispatch for CssOff {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        (hook, function, priority) == ("wp_head", "wp_custom_css_cb", 101)
    }
}

/// `wp_custom_css_cb()` prints the post's content in a `style` tag; nothing
/// for none or `0`, and `</style` escaped as the HTML API sets a style element's text; the home URL of a site that moved to HTTPS is replaced
/// as `wp_get_custom_css()`'s default filter does; nothing where an
/// extension took the callback off.
#[test]
fn the_additional_css_is_printed() {
    let css = |text: &str| wp_custom_css_cb(&Styled(text.as_bytes().to_vec(), false), "t");
    assert_eq!(
        css("p { color: red }"),
        b"<style id=\"wp-custom-css\">\np { color: red }\n</style>\n"
    );
    assert!(css("").is_empty());
    assert!(css("0").is_empty());
    assert_eq!(
        css("a</STYLE >b"),
        b"<style id=\"wp-custom-css\">\na\\3c\\2fSTYLE >b\n</style>\n"
    );
    let moved = Styled(b"a{b:url(http://a.test/x.png)}".to_vec(), true);
    assert_eq!(
        wp_get_custom_css(&moved, "t"),
        b"a{b:url(https://a.test/x.png)}"
    );
    let off: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(CssOff);
    let taken = hyscribe_model::hooks::scoped(&off, || css("p { color: red }"));
    assert!(taken.is_empty());
    // A site with no Additional CSS post prints none.
    let plain = Options {
        base: crate::fixture::DefaultInstall {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        options: Vec::new(),
        closed: false,
    };
    assert!(wp_custom_css_cb(&plain, "t").is_empty());
    let marked = [("wp_get_custom_css", Value::String(b"b{}".to_vec()))];
    let (printed, fired) = hyscribe_testkit::hooks::recorded(&marked, || css(""));
    assert_eq!(printed, b"<style id=\"wp-custom-css\">\nb{}\n</style>\n");
    assert_eq!(fired[0].2, vec![Value::String(b"t".to_vec())]);
}

/// An extension that has a callback on `wp_resource_hints` and takes core's
/// `wp_head` callback off.
struct HintsOff;

impl hyscribe_model::hooks::Dispatch for HintsOff {
    fn attached(&self, hook: &str) -> bool {
        hook == "wp_resource_hints"
    }

    fn filter(&self, _: &str, _: Value, _: &[Value]) -> Value {
        Value::Array(vec![(
            hyscribe_phpser::Key::Int(0),
            Value::String(b"https://cdn.test/".to_vec()),
        )])
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        (hook, function, priority) == ("wp_head", "wp_resource_hints", 2)
    }
}

/// The hints core prints, the hosts' too, go with the callback an extension
/// took off, on its own hook only.
#[test]
fn resource_hints_follow_core_s_callback() {
    let off: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(HintsOff);
    let hosts = [b"far.test".to_vec()];
    let print = |on| hyscribe_model::hooks::scoped(&off, || hints::resource_hints(&hosts, on));
    assert!(print(("wp_head", 2)).is_empty());
    assert!(!print(("admin_print_styles", 1)).is_empty());
}

/// The fixture with an Additional CSS post.
struct Css(Options, Vec<u8>);

impl Site for Css {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.0.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.0.home_url()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        self.0.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.0.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.0.post_meta(id, key)
    }
    fn query(&self, query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        self.0.query(query)
    }
    fn custom_css_post(&self, _: &str) -> Vec<u8> {
        self.1.clone()
    }
}

/// A block theme's `wp_head` asks for the Additional CSS once, on
/// `wp_enqueue_scripts` and not again where the styles are printed, and
/// prints it in its global styles, ahead of the global styles' own custom CSS.
#[test]
fn a_block_theme_asks_for_the_additional_css_once() {
    let site = Css(oracle_site(), b" \n.traced{color:red}\n ".to_vec());
    let theme = crate::theme::twentytwentyfive();
    let request = site.0.base.request("p=1");
    let marked = [(
        "wp_get_custom_css",
        Value::String(b".traced{color:red}".to_vec()),
    )];
    let (head, fired) = hyscribe_testkit::hooks::recorded(&marked, || {
        String::from_utf8(wp_head(
            &theme,
            &site,
            &request,
            &Assets::default(),
            &DocumentTitle::of_site("T"),
        ))
        .unwrap()
    });
    let asked: Vec<_> = fired
        .iter()
        .filter(|call| call.0 == "wp_get_custom_css")
        .collect();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].2,
        vec![Value::String(b"twentytwentyfive".to_vec())]
    );
    assert!(head.contains("\n.traced{color:red}"), "{head}");
    assert!(!head.contains("wp-custom-css"));
}

/// `wp_print_styles( $handles )` prints each stylesheet's tag, in order,
/// with its inline code after it and never inlined as a block style.
#[test]
fn extension_styles_print_as_their_tags() {
    let link = |handle: &str, after: &[&str]| classic::Link {
        handle: handle.into(),
        href: format!("https://cdn.example.com/{handle}.css"),
        version: Some("1.0".into()),
        media: "all".into(),
        after: after.iter().map(|css| (*css).into()).collect(),
        css: Some("a{}".into()),
    };
    let printed = print_extension_styles(&[link("a", &[]), link("b", &["b{}"])]);
    let printed = String::from_utf8(printed).unwrap();
    let tag = |handle: &str| {
        format!(
            "<link rel='stylesheet' id='{handle}-css' href='https://cdn.example.com/{handle}.css?ver=1.0' media='all' />\n"
        )
    };
    assert!(printed.starts_with(&tag("a")), "{printed}");
    assert!(
        printed
            .get(tag("a").len()..)
            .is_some_and(|rest| rest.starts_with(&tag("b"))),
        "{printed}"
    );
    assert!(printed.contains("<style id=\"b-inline-css\">"), "{printed}");
    assert!(!printed.contains("a{}"), "{printed}");
    assert!(print_extension_styles(&[]).is_empty());
    let print = classic::Link {
        media: "print".into(),
        ..link("a", &[])
    };
    let printed = String::from_utf8(print_extension_styles(&[print])).unwrap();
    assert_eq!(printed, tag("a").replace("'all'", "'print'"));
}

/// An extension's stylesheet without an address prints its added code alone,
/// as PHP does (`reference/theme-tags/arguments-golden.php`).
#[test]
fn a_stylesheet_without_an_address_prints_its_code_alone() {
    let golden = include_str!("../../tests/golden/tag-arguments.tsv").lines();
    let lines: Vec<Vec<&str>> = golden
        .map(|line| line.split('\t').collect())
        .filter(|fields: &Vec<&str>| fields[0] == "style without address")
        .collect();
    assert_eq!(lines.len(), 2);
    for fields in lines {
        let decoded = |at: usize| json_decode(fields[at].as_bytes());
        let link = classic::Link {
            href: String::new(),
            after: vec!["b{}".into()],
            css: None,
            ..small_link(&text(decoded(1).as_ref()), "")
        };
        let printed = String::from_utf8(print_extension_styles(&[link])).unwrap();
        assert_eq!(printed, text(decoded(2).as_ref()));
    }
}

/// The embed page under `theme` itself, the active theme.
fn embed_of(
    theme: &Theme,
    site: &dyn Site,
    request: &Request,
    title: &[u8],
    share: &Share,
) -> Vec<u8> {
    let active = (theme.template_slug(), theme.slug());
    embed_page((theme, active), site, request, title, share)
}

/// `derivedStateClosures`: each path once, in the order it answered, under
/// its store.
#[test]
fn derived_states_are_listed_once_under_their_store() {
    let mut assets = Assets::default();
    for (store, path) in [("a", "x"), ("b", "x"), ("a", "y.z"), ("a", "x"), ("b", "w")] {
        assets.derived_state((store.into(), path.into()));
    }
    let listed = hyscribe_phpser::json_encode(&Value::Array(assets.derived)).unwrap();
    assert_eq!(
        String::from_utf8(listed).unwrap(),
        r#"{"a":["x","y.z"],"b":["x","w"]}"#
    );
}

/// general-template.php:3919. A preview needs a link the frame can
/// replace. A missing size affects no other tag.
#[test]
fn the_site_icon_follows_each_size_and_the_preview() {
    let link = "<link rel=\"icon\" href=\"/favicon.ico\" sizes=\"32x32\" />\n";
    let missing = |_: i64| None;
    assert_eq!(site_icon_tags(&missing, false), "");
    assert_eq!(site_icon_tags(&missing, true), link);
    let icon = |size| match size {
        512 => Some(b"/full".to_vec()),
        32 => Some(b"0".to_vec()),
        180 => Some(b"/a?a=1&b=2".to_vec()),
        _ => None,
    };
    let apple = "<link rel=\"apple-touch-icon\" href=\"/a?a=1&#038;b=2\" />\n";
    assert_eq!(site_icon_tags(&icon, false), apple);
    assert_eq!(site_icon_tags(&icon, true), format!("{link}{apple}"));
    let preview = Previewed(Styled(Vec::new(), false));
    let head = wp_head(
        &crate::theme::twentytwentyfive(),
        &preview,
        &Request::default(),
        &Assets::default(),
        &DocumentTitle::of_site("T"),
    );
    assert!(
        String::from_utf8(head)
            .unwrap()
            .ends_with(&format!("{link}</head>"))
    );
}

/// general-template.php:1244, 3952. Even an unset icon goes through the
/// URL filter. The tag filter sees escaped strings without their newlines.
#[test]
fn extensions_can_supply_and_filter_the_site_icon() {
    let url = Value::String(b"/icon".to_vec());
    let extra = Value::Array(vec![
        (Key::Int(0), Value::String(b"0".to_vec())),
        (
            Key::Int(1),
            Value::String(b"<meta name=\"added\">".to_vec()),
        ),
        (Key::Int(2), Value::Bool(false)),
    ]);
    let filters = [("get_site_icon_url", url), ("site_icon_meta_tags", extra)];
    let (html, calls) =
        hyscribe_testkit::hooks::recorded(&filters, || site_icon_tags(&|_| None, false));
    assert_eq!(html, "<meta name=\"added\">\n");
    assert_eq!(calls.len(), 6);
    for (call, size) in calls.iter().zip([512, 32, 192, 180, 270]) {
        assert_eq!(call.0, "get_site_icon_url");
        assert_eq!(call.1, Value::String(Vec::new()));
        assert_eq!(call.2, [Value::Int(size), Value::Int(0)]);
    }
    assert_eq!(calls[5].0, "site_icon_meta_tags");
    assert!(calls[5].2.is_empty());
    let tags = calls[5].1.as_array().unwrap();
    assert_eq!(tags.len(), 4);
    for ((key, tag), (i, expected)) in tags.iter().zip((0..).zip([
        r#"<link rel="icon" href="/icon" sizes="32x32" />"#,
        r#"<link rel="icon" href="/icon" sizes="192x192" />"#,
        r#"<link rel="apple-touch-icon" href="/icon" />"#,
        r#"<meta name="msapplication-TileImage" content="/icon" />"#,
    ])) {
        assert_eq!(key, &Key::Int(i));
        assert_eq!(tag.as_bytes().unwrap(), expected.as_bytes());
    }
    let (none, _) =
        hyscribe_testkit::hooks::recorded(&[("site_icon_meta_tags", Value::Null)], || {
            site_icon_tags(&|_| None, true)
        });
    assert_eq!(none, "");
}

/// functions.php:1788. The grey logo is the filter's input when no
/// attachment was found. An empty answer cancels the redirect.
#[test]
fn the_favicon_filters_the_default_too() {
    let site = oracle_site();
    let (url, calls) =
        hyscribe_testkit::hooks::recorded(&[("get_site_icon_url", Value::Bool(false))], || {
            favicon_url(&site)
        });
    assert_eq!(url, b"");
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "do_faviconico");
    assert_eq!(calls[1].0, "get_site_icon_url");
    assert_eq!(
        text(Some(&calls[1].1)),
        "http://127.0.0.1:8081/wp-includes/images/w-logo-gray-white-bg.png"
    );
    assert_eq!(calls[1].2, [Value::Int(32), Value::Int(0)]);
}

/// An extension on both sides of wp_site_icon, supplying an icon where
/// there is none or removing the callback altogether.
struct IconOff(bool);

impl hooks::Dispatch for IconOff {
    fn attached(&self, hook: &str) -> bool {
        matches!(hook, "wp_head" | "get_site_icon_url")
    }

    fn filter(&self, hook: &str, _: Value, _: &[Value]) -> Value {
        assert_eq!(hook, "get_site_icon_url");
        Value::String(b"/icon".to_vec())
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn printing(
        &self,
        _: &str,
        _: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        let mut head = core(Some(98));
        head.extend(b"<before>");
        head.extend(core(Some(99)));
        head.extend(b"<after>");
        head.extend(core(None));
        head
    }

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        self.0 && (hook, function, priority) == ("wp_head", "wp_site_icon", 99)
    }
}

#[test]
fn the_site_icon_runs_at_99_on_wp_head_only() {
    let site = oracle_site();
    for removed in [false, true] {
        let dispatch: std::sync::Arc<dyn hooks::Dispatch> = std::sync::Arc::new(IconOff(removed));
        let head = hooks::scoped(&dispatch, || head_for(&site, &Request::default()));
        let tags = head
            .split_once("<before>")
            .unwrap()
            .1
            .split_once("<after>")
            .unwrap()
            .0;
        let expected = site_icon_tags(&|_| Some(b"/icon".to_vec()), false);
        assert_eq!(tags, if removed { "" } else { expected.as_str() });
        let theme = crate::theme::twentytwentyfive();
        let request = Request {
            embed: true,
            ..site.base.request("p=1")
        };
        let share = Share {
            secret: "0123456789".into(),
            suffix: "RAND".into(),
        };
        let embed = hooks::scoped(&dispatch, || embed_of(&theme, &site, &request, b"", &share));
        let embed = String::from_utf8(embed).unwrap();
        let head = embed.split_once("</head>").unwrap().0;
        assert!(!head.contains("rel=\"icon\"") && !head.contains("msapplication-TileImage"));
    }
}

/// general-template.php:1217. The full image decides has_site_icon(),
/// then each square uses its own attachment filter and the request scheme.
#[test]
fn a_secure_site_uses_the_full_icon_then_four_squares() {
    let mut site = oracle_site();
    site.base.home = b"https://host".to_vec();
    let logo = b"https://127.0.0.1:8081/wp-includes/images/w-logo-gray-white-bg.png";
    assert_eq!(favicon_url(&site), logo);
    site.options.push(("site_icon", b"9999"));
    let empty = Value::Array(vec![(Key::Int(0), Value::String(b"0".to_vec()))]);
    let (url, _) =
        hyscribe_testkit::hooks::recorded(&[("wp_get_attachment_image_src", empty)], || {
            favicon_url(&site)
        });
    assert_eq!(url, logo);
    let image = Value::Array(vec![(
        Key::Int(0),
        Value::String(b"http://cdn.test/i.png".to_vec()),
    )]);
    let (head, calls) =
        hyscribe_testkit::hooks::recorded(&[("wp_get_attachment_image_src", image)], || {
            head_for(&site, &Request::default())
        });
    assert_eq!(head.matches("https://cdn.test/i.png").count(), 4);
    let sizes: Vec<_> = calls
        .iter()
        .filter(|call| call.0 == "wp_get_attachment_image_src")
        .map(|call| {
            assert_eq!(call.2[0], Value::Int(9999));
            assert_eq!(call.2[2], Value::Bool(false));
            call.2[1].clone()
        })
        .collect();
    let square = |size| {
        Value::Array(vec![
            (Key::Int(0), Value::Int(size)),
            (Key::Int(1), Value::Int(size)),
        ])
    };
    assert_eq!(
        sizes,
        [
            Value::String(b"full".to_vec()),
            square(32),
            square(192),
            square(180),
            square(270)
        ]
    );
}

/// What `reference/site-icon/golden.sh` records of a head with the Site
/// Icon, and of favicon.ico.
#[test]
fn the_site_icon_and_favicon_match_php() {
    let golden = include_str!("../../../hyscribe-http/tests/golden/site-icon-front.tsv");
    let mut checked = 0;
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let mut site = oracle_site();
        site.options
            .push(("site_icon", if f[1] == "951" { b"951" } else { b"0" }));
        match f[0] {
            "block" => {
                let head = head_for(&site, &Request::default());
                let tags: Vec<&str> = head
                    .lines()
                    .filter(|line| {
                        line.starts_with("<link rel=\"icon\"")
                            || line.starts_with("<link rel=\"apple-touch-icon\"")
                            || line.starts_with("<meta name=\"msapplication-TileImage\"")
                    })
                    .collect();
                assert_eq!(tags.join("|"), f[2], "{line}");
            }
            "favicon" => {
                let url = favicon_url(&site);
                let location = if f[1] == "951" {
                    f[3]
                } else {
                    "http://127.0.0.1:8081/wp-includes/images/w-logo-gray-white-bg.png"
                };
                assert_eq!(String::from_utf8(url).unwrap(), location, "{line}");
            }
            _ => continue,
        }
        checked += 1;
    }
    assert_eq!(checked, 6);
}

/// A site whose Site Icon is attachment 951, of no stored file, with the
/// `guid` of its first field and the metadata of its second.
struct Icon(&'static str, &'static [u8]);

impl Site for Icon {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        match name {
            "site_icon" => Some(b"951".to_vec()),
            "siteurl" => Some(b"http://127.0.0.1:8081".to_vec()),
            _ => None,
        }
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://127.0.0.1:8081".to_vec()
    }
    fn post(&self, id: u64) -> Option<hyscribe_model::Post> {
        (id == ICON).then(|| hyscribe_model::Post {
            id,
            post_type: "attachment".into(),
            guid: self.0.as_bytes().to_vec(),
            ..hyscribe_model::Post::default()
        })
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        (id == ICON && key == "_wp_attachment_metadata").then(|| self.1.to_vec())
    }
    fn query(&self, _: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
        Vec::new()
    }
}

/// An icon that cannot be read or has no address leaves the grey logo; one
/// on an HTTPS home is sent over HTTPS, though the uploads are under an
/// HTTP address.
#[test]
fn an_unreadable_icon_is_the_logo_and_an_https_home_sends_the_icon_over_https() {
    let logo = "http://127.0.0.1:8081/wp-includes/images/w-logo-gray-white-bg.png";
    let mut site = oracle_site();
    site.options.push(("site_icon", b"952"));
    assert_eq!(favicon_url(&site), logo.as_bytes());
    // The full size's file is `0`, which PHP counts as empty: so is the address.
    let meta = br#"a:1:{s:5:"sizes";a:1:{s:4:"full";a:1:{s:4:"file";s:1:"0";}}}"#;
    assert_eq!(favicon_url(&Icon("a.png", meta)), logo.as_bytes());
    // The same attachment with a file of its own is the icon.
    let meta = br#"a:1:{s:5:"sizes";a:1:{s:4:"full";a:1:{s:4:"file";s:5:"b.png";}}}"#;
    let icon = favicon_url(&Icon("http://127.0.0.1:8081/a.png", meta));
    assert_eq!(icon, b"http://127.0.0.1:8081/b.png");
    let mut secure = oracle_site();
    secure.base.home = b"https://127.0.0.1:8081".to_vec();
    secure.options.push(("site_icon", b"951"));
    assert_eq!(
        favicon_url(&secure),
        b"https://127.0.0.1:8081/wp-content/uploads/2026/11/icon-32x32.png"
    );
}
