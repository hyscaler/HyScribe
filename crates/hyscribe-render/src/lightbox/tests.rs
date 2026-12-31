// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, encode};
use hyscribe_testkit::unhex;

use crate::fixture::DefaultInstall;
use crate::head::footer::footer_actions;
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive_with;

/// The default install with the attachments of `lightbox-golden.php`: 9001
/// with dimensions and sizes, 9002 with only its file.
struct Attached {
    install: DefaultInstall,
    supports: bool,
}

impl Attached {
    fn new() -> Attached {
        Attached {
            install: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            supports: false,
        }
    }
}

fn text(value: &str) -> Value {
    Value::String(value.as_bytes().to_vec())
}

fn array(entries: Vec<(&str, Value)>) -> Value {
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| (Key::String(key.as_bytes().to_vec()), value))
            .collect(),
    )
}

/// `_wp_attachment_metadata` of 9001.
fn photo_metadata() -> Vec<u8> {
    let size = |file: &str, width: i64, height: i64| {
        array(vec![
            ("file", text(file)),
            ("width", Value::Int(width)),
            ("height", Value::Int(height)),
            ("mime-type", text("image/jpeg")),
        ])
    };
    let meta = array(vec![
        ("width", Value::Int(1200)),
        ("height", Value::Int(800)),
        ("file", text("2024/05/photo.jpg")),
        ("filesize", Value::Int(123_456)),
        (
            "sizes",
            array(vec![
                ("thumbnail", size("photo-150x150.jpg", 150, 150)),
                ("medium", size("photo-300x200.jpg", 300, 200)),
                ("large", size("photo-1024x683.jpg", 1024, 683)),
            ]),
        ),
        ("image_meta", Value::Array(Vec::new())),
    ]);
    encode(&meta)
}

impl Site for Attached {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        // WP_SITEURL of the oracle.
        match name {
            "siteurl" => Some(self.install.home.clone()),
            _ => self.install.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        let file = match id {
            9001 => "photo.jpg",
            9002 | 9004 | 9005 => "plain.jpg",
            _ => return self.install.post(id),
        };
        Some(Post {
            id,
            status: "inherit".into(),
            post_type: "attachment".into(),
            mime_type: "image/jpeg".into(),
            guid: format!("http://127.0.0.1:8081/wp-content/uploads/2024/05/{file}").into_bytes(),
            ..Post::default()
        })
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.install.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        match (post_id, key) {
            (9001, "_wp_attached_file") => Some(b"2024/05/photo.jpg".to_vec()),
            (9002 | 9004 | 9005, "_wp_attached_file") => Some(b"2024/05/plain.jpg".to_vec()),
            // Only a width: no size to ask for.
            (9004, "_wp_attachment_metadata") => {
                Some(encode(&array(vec![("width", Value::Int(1200))])))
            }
            (9005, "_wp_attachment_metadata") => Some(encode(&array(vec![
                ("width", Value::Null),
                ("height", Value::Null),
            ]))),
            (9001, "_wp_attachment_metadata") => Some(photo_metadata()),
            (9001 | 9002 | 9004 | 9005, _) => None,
            _ => self.install.post_meta(post_id, key),
        }
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.install.query(query)
    }

    fn theme_supports(&self, feature: &str) -> bool {
        self.supports && feature == "disable-layout-styles"
    }
}

/// The user's global styles each case's mode adds, as the golden script's
/// `wp_theme_json_data_user` filter does.
fn user_styles(mode: &str) -> String {
    let settings = match mode {
        "top" => r#""lightbox":{"enabled":true}"#,
        "block" => r#""blocks":{"core/image":{"lightbox":{"enabled":true}}}"#,
        "both" => {
            r#""lightbox":{"enabled":true},"blocks":{"core/image":{"lightbox":{"enabled":true}}}"#
        }
        "blockoff" => {
            r#""lightbox":{"enabled":true},"blocks":{"core/image":{"lightbox":{"enabled":false}}}"#
        }
        _ => "",
    };
    format!(r#"{{"version":3,"isGlobalStylesUserThemeJSON":true,"settings":{{{settings}}}}}"#)
}

#[test]
fn null_dimensions_use_the_lightbox_default() {
    let theme = twentytwentyfive_with(user_styles("block").as_bytes(), &[]);
    let site = Attached::new();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    renderer.render(
        br#"<!-- wp:image {"id":9005} --><figure><img src="x"></figure><!-- /wp:image -->"#,
    );
    let state = Value::Array(renderer.assets.state.clone());
    let metadata = state.get_path(&["core/image", "metadata"]).unwrap();
    let images = metadata.as_array().unwrap();
    assert_eq!(images.len(), 1);
    for side in ["targetWidth", "targetHeight"] {
        assert_eq!(images[0].1.get_str(side), Some(&text("none")));
    }
}

#[test]
fn zero_dimensions_are_kept_but_request_the_large_srcset() {
    let theme = twentytwentyfive_with(user_styles("block").as_bytes(), &[]);
    let site = Attached::new();
    let request = Request::default();
    let html = br#"<!-- wp:image {"id":9005} --><figure><img src="x"></figure><!-- /wp:image -->"#;
    for (width, height) in [(0, 800), (1200, 0)] {
        let (width, height) = (Value::Int(width), Value::Int(height));
        let meta = array(vec![("width", width.clone()), ("height", height.clone())]);
        let mut renderer = Renderer::new(&theme, &site, &request);
        let filters = [("wp_get_attachment_metadata", meta)];
        let (_, fired) = hyscribe_testkit::hooks::recorded(&filters, || renderer.render(html));
        let hook = "wp_get_attachment_image_src";
        let (_, _, args) = fired.iter().find(|item| item.0 == hook).unwrap();
        assert_eq!(args, &[Value::Int(9005), text("large"), Value::Bool(false)]);
        let state = Value::Array(renderer.assets.state.clone());
        let metadata = state.get_path(&["core/image", "metadata"]).unwrap();
        let image = &metadata.as_array().unwrap()[0].1;
        assert_eq!(image.get_str("targetWidth"), Some(&width));
        assert_eq!(image.get_str("targetHeight"), Some(&height));
    }
}

/// The ids `uniqid()` gave, numbered in the order they first appear in
/// `texts`, as the golden script numbers them.
pub(crate) fn mask(texts: &[&[u8]]) -> Vec<Vec<u8>> {
    let mut ids: Vec<Vec<u8>> = Vec::new();
    let hex = |b: &u8| b.is_ascii_digit() || (b'a'..=b'f').contains(b);
    texts
        .iter()
        .map(|text| {
            let mut out = Vec::new();
            let mut at = 0;
            while at < text.len() {
                let run = text.get(at..).unwrap_or_default();
                let before = at > 0 && text.get(at - 1).is_some_and(hex);
                let length = run.iter().take_while(|b| hex(b)).count();
                if !before && length == 13 {
                    let found = run.get(..13).unwrap_or_default().to_vec();
                    let number = ids.iter().position(|id| *id == found).unwrap_or_else(|| {
                        ids.push(found);
                        ids.len() - 1
                    });
                    out.extend(format!("%id{}%", number + 1).into_bytes());
                    at += 13;
                } else {
                    // A longer or shorter run of hex digits stays as it is.
                    let kept = length.max(1);
                    out.extend_from_slice(run.get(..kept).unwrap_or_default());
                    at += kept;
                }
            }
            out
        })
        .collect()
}

/// Where `php` and `ours` first differ, with the text around it.
fn first_difference(php: &[u8], ours: &[u8]) -> String {
    let at = php.iter().zip(ours).take_while(|(a, b)| a == b).count();
    let around = |text: &[u8]| {
        let from = at.saturating_sub(60);
        String::from_utf8_lossy(
            text.get(from..(at + 100).min(text.len()))
                .unwrap_or_default(),
        )
        .into_owned()
    };
    if php == ours {
        return "same".to_owned();
    }
    format!(
        "at {at}\n    php:  {}\n    ours: {}",
        around(php),
        around(ours)
    )
}

/// Every case of `reference/image/golden.sh`'s lightbox: the block and what
/// the footer prints of it.
#[test]
fn matches_php() {
    let golden = include_str!("../../tests/golden/image-lightbox.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, mode, markup, html, footer] = fields.as_slice() else {
            panic!("{line}");
        };
        let (markup, html, footer) = (unhex(markup), unhex(html), unhex(footer));
        let theme = twentytwentyfive_with(user_styles(mode).as_bytes(), &[]);
        let site = Attached::new();
        let request = Request::default();
        let mut renderer = Renderer::new(&theme, &site, &request);
        let ours = renderer.render(&markup);
        let printed = footer_actions(&site, "http://127.0.0.1:8081", &renderer.assets, false);
        let masked = mask(&[&ours, &printed]);
        if masked[0] != html || masked[1] != footer {
            failures.push(format!(
                "{name}\n  html: {}\n  footer: {}",
                first_difference(&html, &masked[0]),
                first_difference(&footer, &masked[1]),
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures[..failures.len().min(12)].join("\n")
    );
    assert_eq!(golden.lines().count(), 55);
}

/// An extension that took `block_core_image_render_lightbox` off
/// `render_block_core/image` at 15 leaves the image without its lightbox, and
/// the other image filters' priorities are not that one.
struct NoLightbox(i32);

impl hyscribe_model::hooks::Dispatch for NoLightbox {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn core_removed(&self, hook: &str, function: &str, priority: i32) -> bool {
        hook == "render_block_core/image"
            && function == "block_core_image_render_lightbox"
            && priority == self.0
    }
}

#[test]
fn a_lightbox_taken_off_the_image_filter_is_not_added() {
    let theme = twentytwentyfive_with(user_styles("block").as_bytes(), &[]);
    let site = Attached::new();
    let request = Request::default();
    let markup = br#"<!-- wp:image {"id":9001} --><figure class="wp-block-image"><img src="x" alt="a"/></figure><!-- /wp:image -->"#;
    let render = |priority: i32| {
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(NoLightbox(priority));
        hyscribe_model::hooks::scoped(&dispatch, || {
            let mut renderer = Renderer::new(&theme, &site, &request);
            String::from_utf8(renderer.render(markup)).unwrap()
        })
    };
    // Taken off at 15, where core adds it: no lightbox markup.
    assert!(!render(15).contains("wp-lightbox-container"));
    // A callback at another priority is none of core's.
    assert!(render(14).contains("wp-lightbox-container"));
}

/// `{$name}` is replaced once, and a `{$` that names nothing stays.
#[test]
fn fill_replaces_names_once() {
    let values = [("a", "1"), ("b", "{$a}")];
    assert_eq!(super::fill("{$a}-{$b}-{$a}", &values), b"1-{$a}-1");
    assert_eq!(super::fill("x{$c}y{$ {$a", &values), b"x{$c}y{$ {$a");
    assert_eq!(super::fill("no names", &values), b"no names");
}

/// The overlay's close button and scrim take the theme's text and
/// background colours when it has a `theme.json`, else black on white.
#[test]
fn the_overlay_follows_the_theme_colours() {
    let styled = twentytwentyfive_with(
        br##"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"color":{"text":"#123","background":"#abc\"x"}}}"##,
        &[],
    );
    let own = String::from_utf8(super::overlay(&styled, true)).unwrap();
    assert!(own.contains("fill:#123"));
    assert!(own.contains("background-color: #abc&quot;x"));
    let without = String::from_utf8(super::overlay(&styled, false)).unwrap();
    assert!(without.contains("fill:#000"));
    assert!(without.contains("background-color: #fff"));
    let plain = twentytwentyfive_with(
        br#"{"version":3,"isGlobalStylesUserThemeJSON":true,"styles":{"color":{"text":""}}}"#,
        &[],
    );
    let fallback = String::from_utf8(super::overlay(&plain, true)).unwrap();
    assert!(fallback.contains("fill:#000"));
}

/// Ids are 13 hex digits, and never the same twice in a run: they rise
/// even for calls in one microsecond.
#[test]
fn uniqid_is_unique() {
    let ids: Vec<Vec<u8>> = (0..5000).map(|_| super::uniqid()).collect();
    assert!(
        ids.iter()
            .all(|id| id.len() == 13 && id.iter().all(u8::is_ascii_hexdigit))
    );
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
}

/// An image whose metadata names a width but no height is sized as one
/// with no metadata.
#[test]
fn a_width_without_a_height_is_no_size() {
    let render = |id: u32| {
        let markup = format!(
            "<!-- wp:image {{\"id\":{id}}} --><figure class=\"wp-block-image\"><img src=\"http://127.0.0.1:8081/wp-content/uploads/2024/05/plain.jpg\" alt=\"\" class=\"wp-image-{id}\"/></figure><!-- /wp:image -->"
        );
        let theme = twentytwentyfive_with(user_styles("top").as_bytes(), &[]);
        let site = Attached::new();
        let request = Request::default();
        let mut renderer = Renderer::new(&theme, &site, &request);
        let html = renderer.render(markup.as_bytes());
        let printed = footer_actions(&site, "http://127.0.0.1:8081", &renderer.assets, false);
        let masked = mask(&[&html, &printed]);
        String::from_utf8(masked.concat())
            .unwrap()
            .replace("9004", "9002")
    };
    assert_eq!(render(9004), render(9002));
}

/// The gallery labels only the figures whose key is in the state, and a
/// key PHP calls empty (`""`, `"0"`) names none.
#[test]
fn a_gallery_labels_its_keyed_figures() {
    let theme = twentytwentyfive_with(user_styles("top").as_bytes(), &[]);
    let site = Attached::new();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let entry = |alt: &str| array(vec![("galleryId", text("g1")), ("alt", text(alt))]);
    let metadata = Value::Array(vec![
        (Key::String(b"k1".to_vec()), entry("one")),
        (Key::String(b"0".to_vec()), entry("zero")),
        (Key::String(Vec::new()), entry("none")),
        (Key::String(b"k2".to_vec()), entry("")),
    ]);
    renderer
        .assets
        .interactivity_state("core/image", super::named(vec![("metadata", metadata)]));
    let html = b"<figure><figure data-wp-key=\"k1\"></figure><figure data-wp-key=\"0\"></figure><figure data-wp-key=\"\"></figure><figure data-wp-key=\"gone\"></figure><figure data-wp-key=\"k2\"></figure><figure></figure></figure>".to_vec();
    let out = String::from_utf8(renderer.gallery_lightbox(html, b"g1")).unwrap();
    assert!(out.contains("data-wp-interactive=\"core/gallery\""));
    let state = super::lookup(&renderer.assets.state, "core/image").unwrap();
    let labels = |key: &str| {
        let meta = state.get_str("metadata").and_then(|m| m.get_str(key));
        meta.and_then(|m| m.get_str("customAriaLabel")).cloned()
    };
    assert_eq!(labels("k1"), Some(text("Enlarged image 1 of 4: one")));
    assert_eq!(labels("k2"), Some(text("Enlarged image 2 of 4")));
    assert_eq!(labels("0"), None);
    assert_eq!(labels(""), None);
    // No image of this gallery, no change.
    let other = b"<figure></figure>".to_vec();
    assert_eq!(renderer.gallery_lightbox(other.clone(), b"g2"), other);
}
