// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::Post;
use hyscribe_phpser::remove_query_arg;
use hyscribe_testkit::{hs_admin_page, unhex};

use super::*;
use crate::posts::Answer;
use crate::tests::{Role, SITE, first_difference};

/// `wp_removable_query_args()` that the goldens' queries use.
const REMOVABLE: [&[u8]; 6] = [
    b"deleted",
    b"error",
    b"ids",
    b"message",
    b"trashed",
    b"untrashed",
];

/// `page` from its screen meta to the end of its content, the part that is
/// the screen's own.
pub(super) fn own(page: &str) -> &str {
    let start = page.find("<div id=\"screen-meta\"").unwrap_or(0);
    let end = page.find("<!-- wpbody-content -->").unwrap_or(page.len());
    page.get(start..end).unwrap_or_default()
}

/// `page` without its rows, for an order whose ties the database breaks.
fn rowless(page: &str) -> String {
    let start = page.find("<tbody id=\"the-list\"").unwrap_or(0);
    let end = page.find("\t</tbody>").unwrap_or(start);
    let (head, tail) = (page.get(..start), page.get(end..));
    format!("{}{}", head.unwrap_or_default(), tail.unwrap_or_default())
}

/// `page` with each nonce placeholder as `%nonce%`, as the hashed goldens
/// hold them.
pub(super) fn nonces(page: &str) -> String {
    let mut out = String::new();
    let mut rest = page;
    while let Some(at) = rest.find("%nonce:") {
        out.push_str(rest.get(..at).unwrap_or_default());
        out.push_str("%nonce%");
        let tail = rest.get(at + 7..).unwrap_or_default();
        rest = tail
            .get(tail.find('%').map_or(0, |end| end + 1)..)
            .unwrap_or_default();
    }
    out.push_str(rest);
    out
}

pub(crate) fn sha256(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What a screen answers for a golden row: the page, a redirect as
/// `302\t` and its location, or `403` for a refusal.
fn answer(role: &'static str, screen: &str, variant: &str) -> String {
    let (file, query) = screen.split_once('?').unwrap_or((screen, ""));
    let file = file.trim_end_matches(".php");
    let uri = if query.is_empty() {
        format!("/hs-admin/{file}")
    } else {
        format!("/hs-admin/{file}?{query}")
    };
    let canonical = String::from_utf8(remove_query_arg(
        &REMOVABLE,
        format!("{SITE}{uri}").as_bytes(),
    ))
    .unwrap();
    let browser = Browser {
        user_agent: agent(variant),
        mobile_hint: None,
        isolated: false,
    };
    let request = crate::tests::request(&canonical, &uri, &browser);
    let site = Role(role);
    let answer = if file == "upload" {
        upload(&site, &LibraryArgs::parse(query).unwrap(), &request).unwrap()
    } else {
        let settings = (variant == "m4uploader").then(|| "uploader=1".to_string());
        media_new(&site, &NewArgs::parse(query, settings).unwrap(), &request)
    };
    match answer {
        Answer::Page(page) => page,
        Answer::Redirect(to) => format!("302\t{to}"),
        _ => "403".into(),
    }
}

/// The browser of a variant of `reference/media/golden.sh`.
fn agent(variant: &str) -> &'static [u8] {
    match variant {
        "m4ios5" => b"Mozilla/5.0 (iPhone; CPU iPhone OS 5_1 like Mac OS X) Mobile",
        "m4ios7" => b"Mozilla/5.0 (iPhone; CPU iPhone OS 7_0 like Mac OS X) Mobile",
        _ => b"curl",
    }
}

/// Compares the screens with a golden file's rows: whole pages, or over
/// the Theme Test Data, which the test site's frame does not hold, the
/// hashes of the screens' own parts. Returns the failures and the pages
/// compared.
fn compare(golden: &str, ttd: bool) -> (Vec<String>, usize) {
    let (mut failures, mut pages) = (Vec::new(), 0);
    for line in golden.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let variant = match (ttd, f[0]) {
            (false, "default") => String::new(),
            (false, variant) => variant.to_string(),
            (true, "default") => "m4ttd".into(),
            (true, variant) => variant.replacen("m4", "m4ttd", 1),
        };
        let role: &'static str = if variant.is_empty() {
            Box::leak(f[2].to_string().into_boxed_str())
        } else {
            Box::leak(format!("{variant}:{}", f[2]).into_boxed_str())
        };
        let ours = answer(role, f[1], f[0]);
        // The search for jpg finds images that tie on their dates.
        let tied = ["orderby=author", "orderby=parent", "s=jpg"]
            .iter()
            .any(|tie| f[1].contains(tie));
        // The fixture's pages are kept as hashes of their own parts.
        if let [_, _, _, own_hash, _] = f[..] {
            let ours = nonces(&ours);
            let ours = if tied { rowless(&ours) } else { ours };
            pages += 1;
            if sha256(own(&ours)) != own_hash {
                failures.push(format!("{role} {}: not PHP's", f[1]));
            }
            continue;
        }
        let recorded = String::from_utf8(unhex(f[3])).unwrap();
        if recorded.starts_with("403\t") {
            assert_eq!(ours, "403", "{role} {}", f[1]);
            continue;
        }
        let php = hs_admin_page(&recorded);
        pages += 1;
        if ours != php {
            failures.push(format!(
                "{role} {}: {}",
                f[1],
                first_difference(&php, &ours)
            ));
        }
    }
    (failures, pages)
}

/// Every page of `reference/media/golden.sh` over the default install.
#[test]
fn pages_are_php_s() {
    let (failures, pages) = compare(include_str!("../../tests/golden/media.tsv"), false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 40);
}

/// Every page of `reference/media/golden.sh` over the Theme Test Data.
#[test]
fn theme_test_data_pages_are_php_s() {
    let (failures, pages) = compare(include_str!("../../tests/golden/media-ttd.tsv"), true);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(pages, 63);
}
/// Uploads need iOS 6 or later on an Apple device.
#[test]
fn uploads_follow_the_device() {
    let can = |agent: &'static [u8]| {
        can_upload(&Browser {
            user_agent: agent,
            mobile_hint: None,
            isolated: false,
        })
    };
    assert!(can(b"iPhone; CPU iPhone OS 6_0 like Mac OS X Mobile"));
    assert!(can(b"iPod; CPU OS 12 like Mac OS X Mobile"));
    assert!(!can(b"iPhone; CPU iPhone OS 5_1 like Mac OS X Mobile"));
    assert!(!can(b"iPhone; Mobile"));
    assert!(!can(b"iPhone; CPU OS 9_0 Mobile"));
    assert!(can(b"Macintosh; iPhone OS 5_1 like Mac OS X"));
}

/// `UPLOAD_MAX_SIZE`'s default, 64 MB, where PHP prints `wp_max_upload_size()`:
/// Add New Media's uploader, plupload's settings and the media
/// templates.
#[test]
fn uploads_are_limited_to_the_configured_size() {
    for role in ["administrator", "o31:administrator"] {
        let (size, bytes) = match role {
            "administrator" => ("2 MB", "2097152b"),
            _ => ("64 MB", "67108864b"),
        };
        let line = format!("Maximum upload file size: {size}.");
        let new = answer(role, "media-new.php", "");
        assert!(new.contains(&format!("\t{line}</p>")), "{role}");
        assert!(
            new.contains(&format!("\"max_file_size\":\"{bytes}\"")),
            "{role}"
        );
        let library = answer(role, "upload.php", "");
        assert!(
            library.contains(&format!("\t\t\t\t{line}\t\t\t\t</p>")),
            "{role}"
        );
        assert!(
            library.contains(&format!("\"max_file_size\":\"{bytes}\"")),
            "{role}"
        );
    }
}

/// The pipeline script PHP printed for `screen` as the administrator, from
/// `reference/isolation/golden.sh`.
fn php_pipeline(screen: &str) -> String {
    let golden = include_str!("../../../hyscribe-http/tests/golden/isolation-scripts.tsv");
    let row = golden
        .lines()
        .find(|row| row.starts_with(&format!("{screen}\tadministrator\t")))
        .unwrap();
    let html = String::from_utf8(unhex(row.rsplit('\t').next().unwrap())).unwrap();
    let (_, tail) = html
        .split_once("<script id=\"media-upload-pipeline-js-before\">\n\n")
        .unwrap();
    tail.split_once("\n//# sourceURL=").unwrap().0.to_string()
}

fn isolated_browser(isolated: bool) -> Browser<'static> {
    Browser {
        user_agent: b"curl",
        mobile_hint: None,
        isolated,
    }
}

/// The upload pipeline's settings script is PHP's, and the browser that is
/// isolated gets it, and the frame's upload script, with the screens.
#[test]
fn isolated_screens_load_the_upload_pipeline() {
    let site = Role("administrator");
    assert_eq!(
        upload_pipeline_script(&site, false),
        php_pipeline("media-new.php")
    );
    assert!(upload_pipeline_script(&site, true).ends_with("\"isBlockEditor\":true} );"));
    let page = |path: &str, isolated| {
        let canonical = format!("{SITE}{path}");
        let browser = isolated_browser(isolated);
        let request = crate::tests::request(&canonical, path, &browser);
        let args = path.split_once('?').map_or("", |(_, query)| query);
        let answer = if path.starts_with("/hs-admin/upload") {
            upload(&site, &LibraryArgs::parse(args).unwrap(), &request).unwrap()
        } else {
            media_new(&site, &NewArgs::parse(args, None).unwrap(), &request)
        };
        let Answer::Page(page) = answer else {
            panic!("{path}")
        };
        page
    };
    for path in ["/hs-admin/media-new", "/hs-admin/upload?mode=grid"] {
        let on = page(path, true);
        let off = page(path, false);
        assert!(on.contains("media-upload-pipeline-js-before"), "{path}");
        assert!(on.contains("_wpMediaUploadPipelineSettings"), "{path}");
        assert!(!off.contains("_wpMediaUploadPipelineSettings"), "{path}");
    }
    assert!(page("/hs-admin/upload?mode=grid", true).contains("media-frame-upload-js"));
    assert!(page("/hs-admin/media-new", true).contains("media-new-upload-js"));
    assert!(!page("/hs-admin/media-new", false).contains("media-new-upload-js"));
    let frame =
        |isolated| with_frame_upload(&isolated_browser(isolated), &["a", "media-editor", "b"]);
    assert_eq!(
        frame(true),
        ["a", "media-editor", "media-frame-upload", "b"]
    );
    assert_eq!(frame(false), ["a", "media-editor", "b"]);
    assert_eq!(
        with_frame_upload(&isolated_browser(true), &["a", "b"]),
        ["a", "b"]
    );
}

/// Only a crop centred on both axes is `true`.
#[test]
fn crops_are_true_only_when_centred_both_ways() {
    let at = |x: &str, y: &str| crop_value(Crop::At(x.into(), y.into()));
    assert!(matches!(crop_value(Crop::No), Value::Bool(false)));
    assert!(matches!(at("center", "center"), Value::Bool(true)));
    for (x, y) in [("left", "top"), ("center", "top"), ("left", "center")] {
        let Value::Array(pair) = at(x, y) else {
            panic!("{x} {y}")
        };
        assert_eq!(pair.len(), 2);
    }
}

/// A crop of other than two positions is shown as registered.
#[test]
fn a_crop_list_is_shown_as_given() {
    let list = hyscribe_phpser::Value::Array(vec![(
        hyscribe_phpser::Key::Int(0),
        hyscribe_phpser::Value::String(b"right".to_vec()),
    )]);
    assert_eq!(
        crop_value(hyscribe_image::subsizes::Crop::Other(list.clone())),
        list
    );
}

#[test]
fn shortcode_tags_stay_inside_the_media_script() {
    use std::sync::Arc;

    use hyscribe_model::hooks::{Dispatch, scoped};

    struct Tags;

    impl Dispatch for Tags {
        fn attached(&self, _: &str) -> bool {
            false
        }

        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }

        fn action(&self, _: &str, _: &[Value]) {}

        fn shortcode_tags(&self) -> Vec<String> {
            [
                "a\"b",
                "</script>",
                "x\\y",
                "gallery",
                "123",
                "0123",
                "-5",
                "-0",
                "0",
                "+1",
                "9223372036854775808",
                "123",
                "a/b",
                "",
            ]
            .map(String::from)
            .to_vec()
        }
    }

    let dispatch: Arc<dyn Dispatch> = Arc::new(Tags);
    assert_eq!(
        scoped(&dispatch, mce_view_data),
        r#"var mceViewL10n = {"shortcodes":["wp_caption","caption","gallery","playlist","audio","video","embed","a\"b","\u003C/script\u003E","x\\y",123,"0123",-5,"-0",0,"+1","9223372036854775808","a/b",""]};"#
    );
    let counted = scoped(&dispatch, super::word_count_data);
    let start = r#"var wordCountL10n = {"type":"words","shortcodes":["wp_caption","caption","#;
    assert!(counted.starts_with(start), "{counted}");
    assert!(counted.ends_with(r#","a/b",""]};"#), "{counted}");
}

/// The grid leaves `error` out of its address whatever a plugin's
/// `removable_query_args` answered, where another screen has no address.
#[test]
fn the_grid_keeps_its_canonical_address() {
    let none = [("removable_query_args", Value::Array(Vec::new()))];
    let canonical = |screen: &'static str| {
        let run = || answer("administrator", screen, "");
        let (page, _) = hyscribe_testkit::hooks::recorded(&none, run);
        let (_, link) = page.split_once("rel=\"canonical\" href=\"")?;
        Some(link.split_once('"')?.0.to_string())
    };
    let grid = "upload.php?mode=grid&error=1&message=4";
    let shown = format!("{SITE}/hs-admin/upload?mode=grid");
    assert_eq!(canonical(grid), Some(shown));
    assert_eq!(canonical("media-new.php"), None);
}

/// The link that detaches a file names its post to those who may read it
/// only, where PHP's names it to all.
#[test]
fn the_detach_link_names_no_unreadable_post() {
    let post = |id, author, status: &str, post_type: &str| Post {
        id,
        author,
        status: status.into(),
        post_type: post_type.into(),
        title: b"Secret".to_vec(),
        ..Post::default()
    };
    let shown = |role, parent: &Post| {
        let file = Post {
            parent: parent.id,
            ..post(9, 1, "inherit", "attachment")
        };
        library::column_parent(&Role(role), &file, Some(parent))
    };
    for parent in [
        post(8, 2, "draft", "post"),
        post(8, 2, "private", "post"),
        post(8, 2, "request-pending", "user_request"),
    ] {
        let hidden = shown("author", &parent);
        assert!(hidden.starts_with("(Private post)<br />"), "{hidden}");
        let label = "aria-label=\"Detach from &#8220;(Private post)&#8221;\"";
        assert!(hidden.contains(label), "{hidden}");
        assert!(!hidden.contains("Secret"), "{hidden}");
        let named = shown("administrator", &parent);
        assert!(
            named.contains("aria-label=\"Detach from &#8220;Secret&#8221;\""),
            "{named}"
        );
    }
    let own = shown("author", &post(8, 1, "draft", "post"));
    assert!(own.contains("Detach from &#8220;Secret&#8221;"), "{own}");
    let request = post(8, 2, "request-pending", "user_request");
    assert!(!shown("editor", &request).contains("Secret"));
}
