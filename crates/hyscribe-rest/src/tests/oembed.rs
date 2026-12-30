// SPDX-License-Identifier: AGPL-3.0-or-later

//! The oEmbed provider's goldens, `oembed.tsv`, replayed for a visitor and
//! each role, and what the default install does not show: a page on the
//! front, attachments, thumbnails, a post named `embed`, a cached proxy
//! answer, and how SimpleXML writes text.

use std::sync::OnceLock;

use super::content::default_install_with;
use super::*;
use crate::oembed::{create_xml, normalized, xml_text};

#[test]
fn oembed_matches_php() {
    let golden = include_str!("../../tests/golden/oembed.tsv");
    // What the rewrite rules would match, and `_fields` on the proxy's
    // object, on which PHP fails.
    let unported = |case: &RestCase| {
        let rewritten = case.flag("pretty") && !case.target.contains("%3Fp%3D");
        rewritten || case.target.contains("proxy") && case.target.contains("_fields")
    };
    let goldens = [(content::default_install(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &unported);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!((rest_cases(golden).len(), not_served), (6 * 53, 3 * 6 + 4));
}

/// The oEmbed provider over `oembed-media.sql`, as PHP answers it: a post
/// with a featured image and one with none or one without sizes, attachments
/// of each kind and of posts of each status, and a page named `embed`.
#[test]
fn oembed_over_media_matches_php() {
    let golden = include_str!("../../tests/golden/oembed-media.tsv");
    let content = with(include_str!("../../../../reference/rest/oembed-media.sql"));
    let (failures, not_served) = mismatches(&[(content, golden, false)], true, &|_| false);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 0);
}

/// The default install with `state`'s rows, leaked for the tests.
fn with(state: &str) -> &'static Content {
    Box::leak(Box::new(default_install_with(state)))
}

fn embed(content: &'static Content, url: &str) -> Served {
    get(
        content,
        "visitor",
        &format!("/?rest_route=/oembed/1.0/embed&url={url}"),
    )
}

/// `url_to_postid()` gives a static front page for the home URL, but not
/// one that is not there.
#[test]
fn the_front_page_is_its_page() {
    static FRONT: OnceLock<&Content> = OnceLock::new();
    let front = FRONT.get_or_init(|| {
        with("INSERT INTO `wp_options` VALUES (9921,'show_on_front','page','on'),(9922,'page_on_front','2','on');")
    });
    let served = embed(front, "http://127.0.0.1:8081//");
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(data.get_str("title"), Some(&text("Sample Page")));
    let gone = with(
        "INSERT INTO `wp_options` VALUES (9921,'show_on_front','page','on'),(9922,'page_on_front','999','on');",
    );
    assert_eq!(embed(gone, "http://127.0.0.1:8081/").status, 404);
    assert_eq!(
        embed(content::default_install(), "http://127.0.0.1:8081/").status,
        404
    );
    // Another URL is not the front page's; under pretty permalinks the
    // rewrite rules would read it, and a front page that is not there.
    assert_eq!(embed(front, "http://127.0.0.1:8081/other/").status, 404);
    let pretty = |content, url: &str| {
        let case = RestCase {
            who: "visitor".into(),
            method: "GET".into(),
            target: format!("/wp-json/oembed/1.0/embed?url={url}"),
            flags: "pretty".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        serve_over(content, &case).status
    };
    assert_eq!(pretty(gone, "http://127.0.0.1:8081/"), 501);
}

/// An attachment is embedded with its own image as the thumbnail and a
/// video with its poster's, at the width asked for; a post with a featured
/// image has that image's, one with none or a missing one has none.
#[test]
fn thumbnails_are_the_images_of_the_embed() {
    let site_sql = include_str!("../../../../reference/rest/index-site.sql");
    let video = "INSERT INTO `wp_posts` VALUES (962,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','','clip','','inherit','open','closed','','clip','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://127.0.0.1:8081/wp-content/uploads/2026/11/clip.mp4',0,'attachment','video/mp4',0);\nINSERT INTO `wp_postmeta` VALUES (9941,962,'_wp_attached_file','2026/11/clip.mp4'),(9942,962,'_thumbnail_id','951');";
    let site = with(&format!("{site_sql}\n{video}"));
    let icon = "http://127.0.0.1:8081/wp-content/uploads/2026/11/icon.png";
    let data = |content, url: &str| {
        let served = embed(content, url);
        assert_eq!(served.status, 200, "{url}");
        hyscribe_phpser::json_decode(&served.body).unwrap()
    };
    let thumbnail = |data: &Value| {
        let get = |name| data.get_str(name).cloned();
        (
            get("type"),
            get("thumbnail_url"),
            get("thumbnail_width"),
            get("thumbnail_height"),
        )
    };
    let image = data(site, "%2F%3Fattachment_id%3D951");
    assert_eq!(image.get_str("title"), Some(&text("icon")));
    assert_eq!(
        thumbnail(&image),
        (
            Some(text("rich")),
            Some(text(icon)),
            Some(Value::Int(512)),
            Some(Value::Int(512))
        )
    );
    let clip = data(site, "%2F%3Fattachment_id%3D962");
    assert_eq!(thumbnail(&clip).0, Some(text("video")));
    assert_eq!(thumbnail(&clip).1, Some(text(icon)));
    // A video with no poster, and a file that is no image or video.
    let bare = format!(
        "{site_sql}\n{}",
        video.replace(
            "(9942,962,'_thumbnail_id','951')",
            "(9942,962,'_thumbnail_id','0')"
        )
    );
    let bare = data(with(&bare), "%2F%3Fattachment_id%3D962");
    assert_eq!(thumbnail(&bare), (Some(text("video")), None, None, None));
    let post = |meta: &str| {
        let state = format!(
            "{site_sql}\nINSERT INTO `wp_postmeta` VALUES (9931,1,'_thumbnail_id','{meta}');"
        );
        thumbnail(&data(with(&state), "%2F%3Fp%3D1"))
    };
    assert_eq!(
        post("951"),
        (
            Some(text("rich")),
            Some(text(icon)),
            Some(Value::Int(512)),
            Some(Value::Int(512))
        )
    );
    assert_eq!(post("0"), (Some(text("rich")), None, None, None));
    assert_eq!(post("999"), (Some(text("rich")), None, None, None));
    // The default install has no image, so a thumbnail that is none.
    let none = with("INSERT INTO `wp_postmeta` VALUES (9931,1,'_thumbnail_id','951');");
    assert_eq!(thumbnail(&data(none, "%2F%3Fp%3D1")).1, None);
    // An attachment of a trashed parent is not published, as its parent is.
    let hidden = with(
        "INSERT INTO `wp_posts` VALUES (963,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','','secret','','inherit','open','closed','','secret','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',961,'http://127.0.0.1:8081/wp-content/uploads/2026/11/s.png',0,'attachment','image/png',0),(961,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','','Parent','','private','open','closed','','parent','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://127.0.0.1:8081/?p=961',0,'post','',0);",
    );
    assert_eq!(embed(hidden, "%2F%3Fattachment_id%3D963").status, 404);
}

/// A post's embed URL is the query argument where a page named `embed`
/// below it takes the path, and still `/embed/` for one at the top level.
#[test]
fn a_page_named_embed_below_the_post_takes_its_embed_path() {
    let page = |parent| {
        format!(
            "INSERT INTO `wp_posts` VALUES (961,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','','Embed','','draft','open','closed','','embed','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',{parent},'http://127.0.0.1:8081/?page_id=961',0,'page','',0);"
        )
    };
    let pretty = |content| {
        let case = RestCase {
            who: "visitor".into(),
            method: "GET".into(),
            target: "/wp-json/oembed/1.0/embed?url=%2F%3Fp%3D1".into(),
            flags: "pretty".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        let served = serve_over(content, &case);
        assert_eq!(served.status, 200);
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        String::from_utf8(data.get_str("html").unwrap().to_php_string()).unwrap()
    };
    assert!(pretty(content::default_install()).contains("/embed/#?secret="));
    assert!(pretty(with(&page(0))).contains("/embed/#?secret="));
    assert!(pretty(with(&page(1))).contains("?embed=true#?secret="));
    // A synced pattern is no post, page or attachment, which the path names.
    let pattern = with(
        "INSERT INTO `wp_posts` VALUES (961,1,'2026-11-01 10:00:00','2026-11-01 10:00:00','','Embed','','publish','closed','closed','','embed','','','2026-11-01 10:00:00','2026-11-01 10:00:00','',0,'http://127.0.0.1:8081/?p=961',0,'wp_block','',0);",
    );
    assert!(pretty(pattern).contains("/embed/#?secret="));
}

/// A proxy answer PHP cached for the same arguments is not ported.
#[test]
fn cached_proxy_answers_are_not_served() {
    let target = "/?rest_route=/oembed/1.0/proxy&url=%2F%3Fp%3D1";
    assert_eq!(
        get(content::default_install(), "author", target).status,
        200
    );
    // md5( serialize( array( 'format' => 'json', 'maxwidth' => 600,
    // 'discover' => true, 'url' => '/?p=1' ) ) ).
    let key = hyscribe_phpser::md5(
        br#"a:4:{s:6:"format";s:4:"json";s:8:"maxwidth";i:600;s:8:"discover";b:1;s:3:"url";s:5:"/?p=1";}"#,
    );
    let cached = with(&format!(
        "INSERT INTO `wp_options` VALUES (9941,'_transient_oembed_{key}','x','off');"
    ));
    assert_eq!(get(cached, "author", target).status, 501);
    // A URL that is none of this site's posts, which PHP would fetch, and
    // one the rewrite rules would match.
    let missing = "/?rest_route=/oembed/1.0/proxy&url=%2F%3Fp%3D999";
    assert_eq!(
        get(content::default_install(), "author", missing).status,
        501
    );
    let case = RestCase {
        who: "author".into(),
        method: "GET".into(),
        target: "/wp-json/oembed/1.0/proxy?url=%2Fhello-world%2F".into(),
        flags: "pretty".into(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    assert_eq!(serve_over(content::default_install(), &case).status, 501);
}

/// `url_to_postid()` reads the first of `p`, `page_id` and
/// `attachment_id` given digits.
#[test]
fn the_first_id_with_digits_is_read() {
    let served = embed(content::default_install(), "%2F%3Fp%3D%26page_id%3D2");
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(data.get_str("title"), Some(&text("Sample Page")));
}

/// `set_url_scheme()` and the `www.` `url_to_postid()` adds or takes away
/// to match the home URL.
#[test]
fn urls_take_the_home_url_s_scheme_and_www() {
    let cases: [(&str, &str, &str); 7] = [
        ("//x.test/a?b#c", "https://x.test", "https://x.test/a"),
        // `#^\w+://#` wants a scheme before its `://`.
        ("://x.test/a", "https://x.test", "://x.test/a"),
        ("ab/c", "https://x.test", "ab/c"),
        (
            "http://x.test/a/",
            "https://www.x.test",
            "https://www.x.test/a/",
        ),
        (
            "http://www.x.test/a",
            "http://www.x.test",
            "http://www.x.test/a",
        ),
        ("ftp://www.x.test/a", "http://x.test", "http://x.test/a"),
        (" /a#?p=1", "http://x.test", "/a"),
    ];
    for (url, home, expected) in cases {
        let url = normalized(url.as_bytes(), home.as_bytes());
        assert_eq!(String::from_utf8_lossy(&url), expected, "{home}");
    }
}

/// Text as `addChild()` reads escaped HTML and `asXML()` writes it: XML's
/// own entities and references read, other entities kept, controls, bad
/// references and a lone `&` refused.
#[test]
fn xml_text_is_written_as_simplexml_writes_it() {
    let written = |text: &str| xml_text(text.as_bytes()).map(|xml| String::from_utf8(xml).unwrap());
    assert_eq!(
        written(
            "a&amp;b &lt;c&gt; &quot;q&quot; &apos;&#039;s&#x41;&#X42; &nbsp; é \r\t\n&#60;&#62;"
        ),
        Some("a&amp;b &lt;c&gt; \"q\" ''sAB &nbsp; &#xE9; &#xD;\t\n&lt;&gt;".into())
    );
    for refused in [
        "a & b",
        "&#0;",
        "&#xD800;",
        "&#xZ;",
        "&;",
        "&a-b;",
        "\u{1}",
        "&amp;\u{1}",
    ] {
        assert_eq!(written(refused), None, "{refused:?}");
    }
    assert_eq!(xml_text(b"\xff"), None);
    let data = object([("a", Value::Array(Vec::new())), ("1.5", text("x"))]);
    assert_eq!(
        create_xml(&data).unwrap(),
        b"<?xml version=\"1.0\"?>\n<oembed><a/><oembed>x</oembed></oembed>\n"
    );
    assert_eq!(create_xml(&object([("a", text("\u{1}"))])), None);
    let nested = object([("a", object([("b", text("\u{1}"))]))]);
    assert_eq!(create_xml(&nested), None);
    assert_eq!(create_xml(&Value::Array(Vec::new())), None);
}

/// XML that SimpleXML would not write is not ported: here no data left
/// after `_fields`.
#[test]
fn empty_xml_is_not_served() {
    let url = "%2F%3Fp%3D1&format=xml&_fields=nope";
    assert_eq!(embed(content::default_install(), url).status, 501);
}
