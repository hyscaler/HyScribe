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

/// A private featured image whose description holds the address of a page
/// of the site is embedded, enveloped or not, and in a list, with that
/// address as its link.
#[test]
fn embedding_a_description_with_an_own_address() {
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
        assert_eq!(get("administrator", route, query), 200, "{route} {query}");
    }
    assert_eq!(get("visitor", "/wp/v2/posts/9101", "_embed"), 200);
}

/// Only the post routes' own regexes are theirs.
#[test]
fn revisions_routes_are_their_own() {
    assert!(crate::revisions::endpoints("/wp/v2/posts/(?P<id>[\\d]+)").is_none());
    assert!(crate::revisions::endpoints("/wp/v2/users").is_none());
}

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
    replay(&golden, (false, true), 6 * 152 - 3, &[]);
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
    assert_eq!(Site::uploads_basedir(&oracle), None);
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

/// Empty metadata counts as no metadata in `missing_image_sizes`, and
/// `image_output_format`, `image_save_progressive` and `image_quality`
/// follow their WordPress filters.
#[test]
fn image_filters_and_empty_metadata_match_php() {
    use std::sync::{Arc, Mutex};

    use hyscribe_model::hooks::{Dispatch, scoped};
    use hyscribe_phpser::Float;
    use hyscribe_testkit::SqlValue;

    use crate::response::{object, text};

    let site = oracle(false);
    // Empty array metadata yields all registered subsizes in `missing_image_sizes`.
    let post = site.post(9139).unwrap();
    let empty = Value::Array(Vec::new());
    let missing = crate::media::missing_sizes(&context(&site), &post, true, Some(&empty)).unwrap();
    let missing_names: Vec<Vec<u8>> = missing
        .as_array()
        .unwrap()
        .iter()
        .map(|(_, v)| v.to_php_string())
        .collect();
    assert_eq!(
        missing_names,
        [
            &b"thumbnail"[..],
            b"medium",
            b"medium_large",
            b"large",
            b"1536x1536",
            b"2048x2048",
        ]
    );

    // `attached_file` prepends `basedir` for relative paths only and passes
    // through `get_attached_file`, collapsing falsy values to `""`.
    let bare = Oracle {
        deny: &["no_uploads"],
        ..oracle(false)
    };
    let check_path = |oracle: &Oracle, file: &[u8], answer: Option<Value>, expected: &[u8]| {
        let answers: Vec<(&str, Value)> = answer
            .into_iter()
            .map(|v| ("get_attached_file", v))
            .collect();
        let (path, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
            crate::media::attached_file(&context(oracle), 9139, file)
        });
        assert_eq!(path, Value::String(expected.to_vec()), "{file:?}");
        assert_eq!(fired[0].0, "get_attached_file");
        assert_eq!(fired[0].2, [Value::Int(9139)]);
    };
    check_path(&site, b"2026/10/a.jpg", None, b"/uploads/2026/10/a.jpg");
    check_path(&bare, b"2026/10/a.jpg", None, b"2026/10/a.jpg");
    check_path(&site, b"", None, b"");
    check_path(&site, b"/abs/a.jpg", None, b"/abs/a.jpg");
    check_path(&site, b"C:\\a.jpg", None, b"C:\\a.jpg");
    check_path(&site, b"C:a.jpg", None, b"/uploads/C:a.jpg");
    check_path(&site, b"2026/10/a.jpg", Some(Value::Bool(false)), b"");
    check_path(
        &site,
        b"2026/10/a.jpg",
        Some(text("/alt/a.jpg")),
        b"/alt/a.jpg",
    );

    // `image_output_format` and `image_save_progressive`.
    let format_with = |answer: Value| {
        let answers = [("image_editor_output_format", answer)];
        hyscribe_testkit::hooks::recorded(&answers, || scaled_field(&site, "image_output_format"))
    };
    let ((status, body), fired) = format_with(object([("image/jpeg", text("image/webp"))]));
    assert_eq!(
        (status, body),
        (200, r#"{"image_output_format":"image\/webp"}"#.into())
    );
    let hook = fired
        .iter()
        .find(|(name, _, _)| name == "image_editor_output_format")
        .unwrap();
    assert_eq!(hook.1, object([("image/jpeg", text("image/jpeg"))]));
    assert_eq!(
        hook.2,
        [text("/uploads/2026/10/big-scaled.jpg"), text("image/jpeg")]
    );
    for unchanged in [
        object([("image/jpeg", text("image/jpeg"))]),
        object([("image/jpeg", Value::Int(5))]),
        Value::Array(Vec::new()),
        Value::Bool(false),
    ] {
        let ((status, body), _) = format_with(unchanged);
        assert_eq!(
            (status, body),
            (200, r#"{"image_output_format":null}"#.into())
        );
    }

    for (answer, expected) in [
        (Value::Bool(true), "true"),
        (Value::Int(1), "true"),
        (Value::Bool(false), "false"),
        (text("0"), "false"),
    ] {
        let answers = [("image_save_progressive", answer)];
        let ((status, body), fired) = hyscribe_testkit::hooks::recorded(&answers, || {
            scaled_field(&site, "image_save_progressive")
        });
        assert_eq!(
            (status, body),
            (200, format!(r#"{{"image_save_progressive":{expected}}}"#))
        );
        let hook = fired
            .iter()
            .find(|(name, _, _)| name == "image_save_progressive")
            .unwrap();
        assert_eq!(hook.1, Value::Bool(false));
        assert_eq!(hook.2, [text("image/jpeg")]);
    }

    // `encode_quality`: defaults, clamping, 0 -> 1, numeric strings/floats,
    // non-numeric fallback, and `jpeg_quality` firing only for JPEG.
    for (mime, editor_ans, jpeg_ans, expected) in [
        ("image/webp", Value::Int(86), Value::Int(50), 86),
        ("image/png", Value::Int(0), Value::Int(50), 1),
        ("image/png", Value::Int(1), Value::Int(50), 1),
        ("image/png", Value::Int(100), Value::Int(50), 100),
        ("image/png", Value::Int(-1), Value::Int(50), 82),
        ("image/png", Value::Int(101), Value::Int(50), 82),
        ("image/png", text("75"), Value::Int(50), 75),
        (
            "image/png",
            Value::Float(Float::from_f64(64.9)),
            Value::Int(50),
            64,
        ),
        ("image/png", text("bad"), Value::Int(50), 82),
        ("image/jpeg", Value::Int(90), Value::Int(77), 77),
    ] {
        let answers = [
            ("wp_editor_set_quality", editor_ans),
            ("jpeg_quality", jpeg_ans),
        ];
        let (quality, fired) = hyscribe_testkit::hooks::recorded(&answers, || {
            crate::media::encode_quality(mime, (800, 600))
        });
        assert_eq!(quality, expected, "{mime}");
        let jpeg_fired = fired.iter().any(|(name, _, _)| name == "jpeg_quality");
        assert_eq!(jpeg_fired, mime == "image/jpeg", "{mime}");
        if jpeg_fired {
            let jpeg = fired
                .iter()
                .find(|(name, _, _)| name == "jpeg_quality")
                .unwrap();
            assert_eq!(jpeg.1, Value::Int(90));
            assert_eq!(jpeg.2, [text("image_resize")]);
        }
    }

    // `image_quality`: per-size divergence, output format conversion (JPEG -> WebP
    // uses default 86 and skips `jpeg_quality`), and unfiltered metadata dimensions.
    struct QualityHooks {
        convert_to_webp: bool,
        sizes_seen: Mutex<Vec<(String, i64, i64)>>,
        jpeg_called: Mutex<bool>,
    }
    impl Dispatch for QualityHooks {
        fn attached(&self, hook: &str) -> bool {
            matches!(
                hook,
                "image_editor_output_format"
                    | "wp_editor_set_quality"
                    | "jpeg_quality"
                    | "wp_get_attachment_metadata"
            )
        }
        fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
            match hook {
                "wp_get_attachment_metadata" => {
                    object([("width", Value::Int(111)), ("height", Value::Int(222))])
                }
                "image_editor_output_format" if self.convert_to_webp => {
                    object([("image/jpeg", text("image/webp"))])
                }
                "wp_editor_set_quality" => {
                    let mime = String::from_utf8_lossy(&args[0].to_php_string()).into_owned();
                    let w = args[1].get_str("width").unwrap().to_int();
                    let h = args[1].get_str("height").unwrap().to_int();
                    self.sizes_seen.lock().unwrap().push((mime, w, h));
                    if w == 150 && h == 150 {
                        Value::Int(70)
                    } else {
                        value
                    }
                }
                "jpeg_quality" => {
                    *self.jpeg_called.lock().unwrap() = true;
                    value
                }
                _ => value,
            }
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }

    let hooks = Arc::new(QualityHooks {
        convert_to_webp: false,
        sizes_seen: Mutex::new(Vec::new()),
        jpeg_called: Mutex::new(false),
    });
    let dispatch: Arc<dyn Dispatch> = hooks.clone();
    let (status, body) = scoped(&dispatch, || scaled_field(&site, "image_quality"));
    assert_eq!(
        (status, body),
        (
            200,
            r#"{"image_quality":{"default":82,"sizes":{"thumbnail":70}}}"#.into()
        )
    );
    // Full dimensions came from unfiltered metadata (2560x1600), not the filter's 111x222.
    assert_eq!(
        hooks.sizes_seen.lock().unwrap()[0],
        ("image/jpeg".into(), 2560, 1600)
    );
    assert!(*hooks.jpeg_called.lock().unwrap());

    let webp_hooks = Arc::new(QualityHooks {
        convert_to_webp: true,
        sizes_seen: Mutex::new(Vec::new()),
        jpeg_called: Mutex::new(false),
    });
    let dispatch: Arc<dyn Dispatch> = webp_hooks.clone();
    let (status, body) = scoped(&dispatch, || scaled_field(&site, "image_quality"));
    assert_eq!(
        (status, body),
        (
            200,
            r#"{"image_quality":{"default":86,"sizes":{"thumbnail":70}}}"#.into()
        )
    );
    assert_eq!(webp_hooks.sizes_seen.lock().unwrap()[0].0, "image/webp");
    assert!(!*webp_hooks.jpeg_called.lock().unwrap());

    // Non-array stored metadata yields 0x0 for full size.
    let bad_meta = {
        let mut rows = site::with_media(false).rows.clone();
        let is = |value: &SqlValue, text: &[u8]| match value {
            SqlValue::Number(number) => number.as_bytes() == text,
            SqlValue::Text(bytes) => bytes == text,
            SqlValue::Null => false,
        };
        for row in rows.iter_mut().filter(|row| row.table == "wp_postmeta") {
            if is(&row.values[1], b"9139") && is(&row.values[2], b"_wp_attachment_metadata") {
                row.values[3] = SqlValue::Text(b"i:1;".to_vec());
            }
        }
        let state = Box::leak(Box::new(hyscribe_testkit::Dump { rows }));
        Oracle {
            role: "administrator",
            fixture: site::Fixture {
                ttd: false,
                pretty: false,
                extra: false,
                state: Some(state),
            },
            deny: &[],
        }
    };
    let bad_hooks = Arc::new(QualityHooks {
        convert_to_webp: false,
        sizes_seen: Mutex::new(Vec::new()),
        jpeg_called: Mutex::new(false),
    });
    let dispatch: Arc<dyn Dispatch> = bad_hooks.clone();
    let (status, _) = scoped(&dispatch, || scaled_field(&bad_meta, "image_quality"));
    assert_eq!(status, 200);
    assert_eq!(
        bad_hooks.sizes_seen.lock().unwrap()[0],
        ("image/jpeg".into(), 0, 0)
    );
}

/// `$output_formats[ $mime ] ?? $mime`: an entry that is there but is no text
/// is the output type, so `jpeg_quality` does not fire for it, and one that is
/// null or missing is the post's own type.
#[test]
fn an_output_entry_that_is_no_text_is_not_the_posts_own_type() {
    use crate::response::object;

    let site = oracle(false);
    let quality = |entry: Value| {
        let answers = [(
            "image_editor_output_format",
            object([("image/jpeg", entry)]),
        )];
        let (served, fired) =
            hyscribe_testkit::hooks::recorded(&answers, || scaled_field(&site, "image_quality"));
        (
            served.1,
            fired.iter().any(|(name, _, _)| name == "jpeg_quality"),
        )
    };
    let body = r#"{"image_quality":{"default":82,"sizes":[]}}"#;
    assert_eq!(quality(Value::Int(5)), (body.into(), false));
    assert_eq!(quality(Value::Null), (body.into(), true));
    // An answer that is no array is no format at all.
    let answers = [("image_editor_output_format", Value::Bool(false))];
    let (served, _) =
        hyscribe_testkit::hooks::recorded(&answers, || scaled_field(&site, "image_quality"));
    assert_eq!(served.1, body);
}

/// A file size the metadata lacks, read from the file as PHP reads it:
/// `reference/rest/filesize.tsv`.
#[test]
fn file_sizes_match_php() {
    let cases = hyscribe_testkit::rest_cases(include_str!("../../tests/golden/filesize.tsv"));
    assert_eq!(cases.len(), 6 * 18);
    for case in &cases {
        let oracle = Oracle {
            role: super::role(&case.who).0,
            fixture: site::Fixture {
                ttd: false,
                pretty: false,
                extra: false,
                state: Some(site::with_sizes()),
            },
            deny: &[],
        };
        let served = super::serve_with(&oracle, case);
        let what = format!("{} {}", case.who, case.target);
        assert_eq!(served.status, case.status, "{what}");
        assert_eq!(
            String::from_utf8_lossy(&served.body),
            String::from_utf8_lossy(&case.body),
            "{what}"
        );
    }
}

/// A file size that cannot be asked for is null, and fails neither the
/// item nor the list holding it: a site that does not read its uploads, or
/// an original image outside the attachment's folder.
#[test]
fn file_sizes_that_cannot_be_asked_for_are_null() {
    let get = |deny: &'static [&'static str], route: &str, query: &str| {
        let oracle = Oracle {
            role: "administrator",
            fixture: site::Fixture {
                ttd: false,
                pretty: false,
                extra: false,
                state: Some(site::with_sizes()),
            },
            deny,
        };
        let query = hyscribe_phpser::parse_str(query.as_bytes());
        let request = crate::Request {
            method: "GET",
            route: route.as_bytes(),
            uri: b"/",
            get: query.as_array().unwrap_or_default(),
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
        let served = crate::serve(&oracle, &request);
        (served.status, String::from_utf8(served.body).unwrap())
    };
    let item = |deny, id: u32| get(deny, &format!("/wp/v2/media/{id}"), "_fields=id,filesize");
    assert_eq!(
        item(&[], 9201),
        (200, r#"{"id":9201,"filesize":2048}"#.into())
    );
    let none = |id: u32| (200, format!(r#"{{"id":{id},"filesize":null}}"#));
    assert_eq!(item(&["no_uploads"], 9201), none(9201));
    assert_eq!(item(&[], 9211), none(9211));
    assert_eq!(
        item(&["no_uploads"], 9207).1,
        r#"{"id":9207,"filesize":4096}"#
    );
    let list = "include=9201,9211,9205&orderby=include&_fields=id,filesize";
    let good =
        r#"[{"id":9201,"filesize":2048},{"id":9211,"filesize":null},{"id":9205,"filesize":3072}]"#;
    assert_eq!(get(&[], "/wp/v2/media", list), (200, good.into()));
    let none =
        r#"[{"id":9201,"filesize":null},{"id":9211,"filesize":null},{"id":9205,"filesize":null}]"#;
    assert_eq!(
        get(&["no_uploads"], "/wp/v2/media", list),
        (200, none.into())
    );
}

/// An attachment whose answer reads a file the site cannot read is refused
/// before anything is written: the update, and the delete past the trash.
#[test]
fn an_attachment_answer_that_is_not_ported_stops_its_write() {
    let site = Oracle {
        deny: &["no_uploads"],
        ..oracle(false)
    };
    let ask = |method: &str, target: &str, sent: &[u8]| {
        let case = hyscribe_testkit::RestCase {
            who: "administrator".into(),
            method: method.into(),
            target: format!("/?rest_route={target}"),
            flags: "form".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: sent.to_vec(),
        };
        let served = super::serve_with(&site, &case);
        (served.status, String::from_utf8(served.body).unwrap())
    };
    let (status, body) = ask("POST", "/wp/v2/media/9139", b"title=Changed");
    assert_eq!(status, 501, "{body}");
    let (status, body) = ask("DELETE", "/wp/v2/media/9139&force=true", b"");
    assert_eq!(status, 501, "{body}");
}

/// A name that is not text names no file to ask the size of, whether it is
/// the attached file's or the original image's.
#[test]
fn file_names_that_are_not_text_have_no_size() {
    let post = |id: u32| {
        format!(
            "({id},1,'2026-06-10 12:00:00','2026-06-10 12:00:00','','Odd {id}','','inherit','open','closed','','odd-{id}','','','2026-06-10 12:00:00','2026-06-10 12:00:00','',0,'http://127.0.0.1:8081/odd-{id}.png',0,'attachment','image/png',0)"
        )
    };
    let mut sql = format!(
        "INSERT INTO `wp_posts` VALUES {},{};\nINSERT INTO `wp_postmeta` VALUES (9391,9301,'_wp_attached_file','2026/07/",
        post(9301),
        post(9302)
    )
    .into_bytes();
    sql.extend(b"\xff.png'),(9392,9302,'_wp_attached_file','2026/07/size-scaled-scaled.png'),");
    sql.extend(b"(9393,9302,'_wp_attachment_metadata','a:1:{s:14:\"original_image\";s:5:\"\xff.png\";}');\n");
    let mut rows = site::with_sizes().rows.clone();
    rows.extend(hyscribe_testkit::Dump::parse(&sql).unwrap().rows);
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
    for id in [9301, 9302] {
        let query = hyscribe_phpser::parse_str(b"_fields=id,filesize");
        let route = format!("/wp/v2/media/{id}");
        let request = crate::Request {
            method: "GET",
            route: route.as_bytes(),
            uri: b"/",
            get: query.as_array().unwrap_or_default(),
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
        let served = crate::serve(&oracle, &request);
        let expected = format!(r#"{{"id":{id},"filesize":null}}"#);
        assert_eq!(String::from_utf8(served.body).unwrap(), expected);
    }
}
