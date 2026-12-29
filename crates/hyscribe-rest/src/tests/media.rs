// SPDX-License-Identifier: AGPL-3.0-or-later

//! The media, revisions and autosaves routes' goldens, `media.tsv` and
//! `media-ttd.tsv`, replayed for a visitor and each role over the dumps
//! with `reference/rest/media.sql`, and what the goldens cannot show.

use hyscribe_image::subsizes::Crop;
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value};

use super::posts::{Oracle, replay};
use super::site;
use crate::{Context, Site};

/// The administrator over the default install with the media rows.
fn oracle(pretty: bool) -> Oracle {
    Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: false,
            pretty,
            extra: false,
            state: Some(site::with_media(false)),
        },
        deny: &[],
    }
}

fn context(oracle: &Oracle) -> Context<'_> {
    Context {
        catalog: Default::default(),
        site: oracle,
        user: 1,
        head: false,
        uri: b"/",
        parameters: false,
        remote_addr: b"",
        postpass: None,
        postpass_checks: Default::default(),
        user_agent: None,
        host: b"",
        now: 0,
        given: (None, None),
        endpoint_nonce: None,
    }
}

/// `get_post_status()` of attachments: a draft's image is a draft, an
/// image in a trashed post has its status before, one without a parent
/// or whose parent is gone is published, a private one private, and one
/// of another status published.
#[test]
fn attachments_inherit_their_status() {
    let oracle = oracle(false);
    let statuses = [
        (9133, "draft"),
        (9145, "draft"),
        (9146, "publish"),
        (9151, "publish"),
        (9135, "private"),
        (9149, "publish"),
    ];
    for (id, status) in statuses {
        let post = oracle.post(id).unwrap();
        let found = crate::media::post_status(&context(&oracle), &post);
        assert_eq!(found, status, "{id}");
    }
    let pending = Post {
        status: "pending".into(),
        ..oracle.post(9132).unwrap()
    };
    let found = crate::media::post_status(&context(&oracle), &pending);
    assert_eq!(found, "publish");
}

/// A trashed attachment and one that is its own parent keep their plain
/// links under pretty permalinks.
#[test]
fn attachment_links_stay_plain() {
    let oracle = oracle(true);
    let plain = |id| format!("http://127.0.0.1:8081/?attachment_id={id}").into_bytes();
    let trashed = oracle.post(9136).unwrap();
    let link = crate::media::attachment_link(&context(&oracle), &trashed, false);
    assert_eq!(link, plain(9136));
    let own = Post {
        id: 1,
        parent: 1,
        ..oracle.post(9131).unwrap()
    };
    let link = crate::media::attachment_link(&context(&oracle), &own, false);
    assert_eq!(link, plain(1));
}

/// The image sizes the default install registers, from its options.
#[test]
fn image_sizes_are_registered() {
    let oracle = oracle(false);
    let sizes = crate::media::registered_sizes(&context(&oracle));
    let sizes: Vec<_> = sizes
        .iter()
        .map(|size| {
            (
                size.name.as_str(),
                size.width,
                size.height,
                size.crop != Crop::No,
            )
        })
        .collect();
    assert_eq!(
        sizes,
        [
            ("thumbnail", 150, 150, true),
            ("medium", 300, 300, false),
            ("medium_large", 768, 0, false),
            ("large", 1024, 1024, false),
            ("1536x1536", 1536, 1536, false),
            ("2048x2048", 2048, 2048, false),
        ]
    );
}

/// Embedding what is not ported answers 501, enveloped or not, and a list
/// with the post too: a private featured image whose description embeds a
/// page of the site. A visitor, who may not see it, gets the post.
#[test]
fn embedding_what_is_not_ported() {
    let sql = include_str!("../../../../reference/rest/media.sql").replace(
        "(9151,9101,'_thumbnail_id','9140')",
        "(9151,9101,'_thumbnail_id','9157')",
    );
    let sql = sql.replace("<!-- wp:loginout /-->", "http://127.0.0.1:8081/?p=1");
    let mut rows = site::default_install().rows.clone();
    rows.extend(hyscribe_testkit::Dump::parse(sql.as_bytes()).unwrap().rows);
    let state = Box::leak(Box::new(hyscribe_testkit::Dump { rows }));
    let oracle = Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: false,
            state: Some(state),
        },
        deny: &[],
    };
    let get = |who: &str, route: &str, query: &str| {
        let get = hyscribe_phpser::parse_str(query.as_bytes());
        let user = u64::from(who == "administrator");
        let request = crate::Request {
            method: "GET",
            route: route.as_bytes(),
            uri: b"/",
            get: get.as_array().unwrap_or_default(),
            post: &[],
            cookie_user: user,
            origin: None,
            nonce: (user != 0).then_some(b"%nonce%"),
            own_nonce: None,
            remote_addr: b"",
            postpass: None,
            user_agent: None,
            method_override: None,
            content_type: None,
            body: b"",
            host: None,
            now: 0,
            client: None,
        };
        crate::serve(&oracle, &request).status
    };
    let requests = [
        ("/wp/v2/posts/9101", "_embed"),
        ("/wp/v2/posts/9101", "_embed=wp:featuredmedia&_envelope"),
        ("/wp/v2/posts", "author=702&_embed"),
    ];
    for (route, query) in requests {
        assert_eq!(get("administrator", route, query), 501, "{route} {query}");
    }
    assert_eq!(get("visitor", "/wp/v2/posts/9101", "_embed"), 200);
}

/// Only the post routes' own regexes are theirs.
#[test]
fn revisions_routes_are_their_own() {
    assert!(crate::revisions::endpoints("/wp/v2/posts/(?P<id>[\\d]+)").is_none());
    assert!(crate::revisions::endpoints("/wp/v2/users").is_none());
}

/// What only those who may edit them see and is not ported: a file size
/// missing from the metadata.
const UNPORTED: [(&str, &str); 6] = [
    ("administrator", "/?rest_route=/wp/v2/media/9141"),
    (
        "administrator",
        "/?rest_route=/wp/v2/media/9152&_fields=filesize",
    ),
    (
        "administrator",
        "/?rest_route=/wp/v2/media/9153&_fields=filesize",
    ),
    ("editor", "/?rest_route=/wp/v2/media/9141"),
    ("editor", "/?rest_route=/wp/v2/media/9152&_fields=filesize"),
    ("editor", "/?rest_route=/wp/v2/media/9153&_fields=filesize"),
];

/// The routes over the default install: `reference/rest/media.tsv`.
#[test]
fn media_match_php() {
    // A login block describes 9157, which shows those who may read it their
    // own log out link: `rendered.tsv` has the block's answers.
    let media_9157 = "\t2f3f726573745f726f7574653d2f77702f76322f6d656469612f39313537\t";
    let golden: String = include_str!("../../tests/golden/media.tsv")
        .split_inclusive('\n')
        .filter(|line| !line.contains(media_9157) || line.contains("\t40"))
        .collect();
    replay(&golden, (false, true), 6 * 152 - 3, &UNPORTED);
}

/// The media routes over the Theme Test Data fixture:
/// `reference/rest/media-ttd.tsv`.
#[test]
fn theme_test_data_media_match_php() {
    replay(
        include_str!("../../tests/golden/media-ttd.tsv"),
        (true, true),
        6 * 16,
        &[],
    );
}

/// A site that does not say it reads its uploads has no sizes of its files.
#[test]
fn a_site_without_uploads_reads_no_sizes() {
    let oracle = crate::tests::Oracle::over(super::content::default_install(), false);
    assert_eq!(Site::image_size(&oracle, "2026/10/big.jpg"), None);
    assert_eq!(Site::file_size(&oracle, "2026/10/big.jpg"), None);
}

/// The scaled image 9139's `missing_image_sizes` as the administrator
/// gets them over an uploads folder as `deny` names it.
fn missing_of_scaled(deny: &'static [&'static str]) -> (u16, String) {
    let oracle = Oracle {
        deny,
        ..oracle(false)
    };
    scaled_field(&oracle, "missing_image_sizes")
}

fn scaled_field(oracle: &Oracle, field: &str) -> (u16, String) {
    let query = format!("context=edit&_fields={field}");
    let get = hyscribe_phpser::parse_str(query.as_bytes());
    let request = crate::Request {
        method: "GET",
        route: b"/wp/v2/media/9139",
        uri: b"/",
        get: get.as_array().unwrap_or_default(),
        post: &[],
        cookie_user: 1,
        origin: None,
        nonce: Some(b"%nonce%"),
        own_nonce: None,
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        method_override: None,
        content_type: None,
        body: b"",
        host: None,
        now: 0,
        client: None,
    };
    let served = crate::serve(oracle, &request);
    (served.status, String::from_utf8(served.body).unwrap())
}

#[test]
fn a_scaled_image_without_a_stored_size_reports_the_original_file_s_size() {
    use crate::response::{object, text};

    let site = oracle(false);
    let size = || scaled_field(&site, "filesize");
    assert_eq!(size(), (200, r#"{"filesize":400000}"#.into()));
    let filtered = |meta| {
        let answers = [("wp_get_attachment_metadata", meta)];
        hyscribe_testkit::hooks::recorded(&answers, size).0
    };
    let original = object([("original_image", text("big.jpg"))]);
    assert_eq!(filtered(original), (200, r#"{"filesize":825000}"#.into()));
    assert_eq!(
        filtered(Value::Null),
        (200, r#"{"filesize":390000}"#.into())
    );
    let missing = object([("original_image", text("gone.jpg"))]);
    assert_eq!(filtered(missing), (200, r#"{"filesize":null}"#.into()));
}

/// The original image's size, as PHP reads it from the file, is the full
/// size the missing sizes are made of: the scaled copy's metadata says
/// 2560 by 1600, an original of 1000 by 600 leaves out the larger sizes.
/// A site that does not read its uploads answers 501, and so does a name
/// that leaves the attachment's folder.
#[test]
fn missing_sizes_follow_the_original_image() {
    let (status, body) = missing_of_scaled(&[]);
    assert_eq!(status, 200);
    assert!(body.contains("\"large\""), "{body}");
    let (status, body) = missing_of_scaled(&["small_originals"]);
    assert_eq!(status, 200);
    assert!(!body.contains("\"large\""), "{body}");
    assert!(body.contains("\"medium_large\""), "{body}");
    assert_eq!(missing_of_scaled(&["no_uploads"]).0, 501);
    let oracle = Oracle {
        deny: &["small_originals"],
        ..oracle(false)
    };
    let join = crate::media::original_path;
    assert_eq!(
        join("2026/10/a-scaled.jpg", "a.jpg").unwrap(),
        "2026/10/a.jpg"
    );
    assert_eq!(join("a-scaled.jpg", "a.jpg").unwrap(), "a.jpg");
    for (attached, original) in [
        ("2026/10/a-scaled.jpg", "../a.jpg"),
        ("2026/10/a-scaled.jpg", "x/../../a.jpg"),
        ("2026/10/a-scaled.jpg", "/etc/a.jpg"),
        ("/etc/a-scaled.jpg", "a.jpg"),
        ("a-scaled.jpg", "../a.jpg"),
    ] {
        assert_eq!(join(attached, original), None, "{attached} {original}");
    }
    let escaping = Value::Array(vec![(
        Key::String(b"original_image".to_vec()),
        Value::String(b"../big.jpg".to_vec()),
    )]);
    let found = crate::media::original_image_size(&context(&oracle), 9139, &escaping);
    assert!(found.is_err());
    // A name beside the attached file, or none, is read or skipped.
    let beside = Value::Array(vec![(
        Key::String(b"original_image".to_vec()),
        Value::String(b"big.jpg".to_vec()),
    )]);
    let found = crate::media::original_image_size(&context(&oracle), 9139, &beside);
    assert_eq!(found.unwrap(), Some((1000, 600)));
    let none = Value::Array(Vec::new());
    let found = crate::media::original_image_size(&context(&oracle), 9139, &none);
    assert_eq!(found.unwrap(), None);
}

/// The edit route takes its own arguments, then the attachment's fields it
/// names, each once and in PHP's order.
#[test]
fn the_edit_route_takes_its_arguments_in_order() {
    let endpoints = crate::media::endpoints("/wp/v2/media/(?P<id>[\\d]+)/edit").unwrap();
    let names: Vec<_> = endpoints[0].args.iter().map(|arg| arg.name).collect();
    assert_eq!(
        names,
        [
            "src",
            "modifiers",
            "rotation",
            "x",
            "y",
            "width",
            "height",
            "caption",
            "description",
            "title",
            "post",
            "alt_text"
        ]
    );
}

/// An edit starts from the file of an image only: a PDF has a file and no
/// original image, and a post has neither.
#[test]
fn only_an_image_has_an_original_to_edit() {
    let oracle = oracle(false);
    let context = context(&oracle);
    let path = |id| crate::posts::write::original_image_path(&context, id);
    assert_eq!(path(9131), Ok(Some("2026/10/sunset.jpg".to_string())));
    assert_eq!(path(9132), Ok(None));
    assert_eq!(path(1), Ok(None));
}
