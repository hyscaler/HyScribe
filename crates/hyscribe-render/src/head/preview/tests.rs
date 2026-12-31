// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::fixture::DefaultInstall;
use crate::head::classic::Link;
use crate::head::title::Context;
use crate::theme::tests::package;
use crate::theme::twentytwentyfive;

/// The fixture with stylesheets an extension enqueued.
struct Styled(DefaultInstall);

fn link(handle: &str) -> Link {
    Link {
        handle: handle.into(),
        href: format!("http://127.0.0.1:8081/{handle}.css"),
        version: None,
        media: "all".into(),
        after: Vec::new(),
        css: None,
    }
}

impl Site for Styled {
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
    fn wp_hash(&self, _: &[u8]) -> Option<String> {
        Some("signed".into())
    }
    fn extension_styles(&self) -> Vec<Link> {
        vec![link("ext-queued")]
    }
    fn extension_styles_of(&self, handle: &str) -> Vec<Link> {
        let own = handle == "acme-theme";
        own.then(|| link(handle)).into_iter().collect()
    }
    fn extension_block_styles(&self) -> Vec<Link> {
        vec![link("ext-assets")]
    }
}

/// What `look` makes of the preview under Twenty Twenty-Five or a classic
/// theme with block styles.
fn under<T>(classic: bool, look: impl FnOnce(&WidgetPreview) -> T) -> T {
    let theme = match classic {
        true => package(false, &[("wp-block-styles", "true")], &[]),
        false => twentytwentyfive(),
    };
    let install = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let request = Request::default();
    let title = DocumentTitle {
        title: String::new(),
        page: None,
        context: Context::Site("Site".into()),
    };
    look(&WidgetPreview {
        theme: &theme,
        classic: classic.then(|| theme.global_styles()),
        site: &Styled(install),
        request: &request,
        title: &title,
        supports: &|feature| feature == "wp-block-styles",
        active: ("twentytwentyfive", "twentytwentyfive"),
        background: (false, b""),
    })
}

/// The preview of a block widget holding `markup`, in its head and its body.
fn previewed(markup: &str, classic: bool) -> (String, String) {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    let instance = format!("a:1:{{s:7:\"content\";s:{}:\"{markup}\";}}", markup.len());
    let encoded = hyscribe_phpser::base64_encode(instance.as_bytes());
    let instance = Value::Array(vec![
        (key("encoded"), text(&encoded)),
        (key("hash"), text("signed")),
    ]);
    let page = under(classic, |preview| preview.page(b"block", Some(&instance)));
    let page = String::from_utf8(page).unwrap();
    let (head, body) = page.split_once("</head>").unwrap();
    (head.into(), body.into())
}

/// Where each of `handles`' style prints in `html`.
fn places(html: &str, handles: &[&str]) -> Vec<Option<usize>> {
    let place = |handle: &&str| {
        let sheet = |kind: &str| html.find(&format!("id=\"{handle}{kind}-css\""));
        let sheet = sheet("").or_else(|| sheet("-inline"));
        sheet.or_else(|| html.find(&format!("id='{handle}-css'")))
    };
    handles.iter().map(place).collect()
}

/// A variation's style and a block's custom CSS print late in the order the
/// blocks added them, and nothing the head has prints again.
#[test]
fn late_styles_print_in_the_order_they_were_added() {
    let varied = r#"<!-- wp:group {"className":"is-style-section-1"} --><div class="wp-block-group is-style-section-1"></div><!-- /wp:group -->"#;
    let custom = r#"<!-- wp:group {"style":{"css":"color:red"}} --><div class="wp-block-group"></div><!-- /wp:group -->"#;
    let handles = ["block-style-variation-styles", "wp-block-custom-css"];
    let order = |markup: &str| {
        let (head, body) = previewed(markup, false);
        assert_eq!(places(&head, &handles), [None, None]);
        let found = places(&head, &["wp-block-group", "ext-assets", "ext-queued"]);
        assert!(found.iter().all(Option::is_some), "{found:?} {head}");
        let again = places(&body, &["wp-block-group", "ext-assets", "ext-queued"]);
        assert_eq!(again, [None, None, None]);
        let places = places(&body, &handles);
        places[0].unwrap() < places[1].unwrap()
    };
    assert!(order(&[varied, custom].concat()));
    assert!(!order(&[custom, varied].concat()));
}

/// Core's `-theme` stylesheets are those of `wp-block-library-theme` in a
/// preview, which only a classic theme prints, as it does the layout rules
/// and, without a `theme.json`, a group's inner container.
#[test]
fn a_classic_theme_s_preview_has_the_library_s_theme_styles() {
    let group = r#"<!-- wp:group {"layout":{"type":"flex","flexWrap":"nowrap"}} --><div class="wp-block-group"></div><!-- /wp:group -->"#;
    let library = "wp-block-library-theme";
    let (head, body) = previewed(group, true);
    assert!(places(&head, &[library])[0].is_some());
    assert_eq!(places(&body, &["wp-block-group-theme"]), [None]);
    assert!(places(&body, &["core-block-supports"])[0].is_some());
    let (head, body) = previewed(group, false);
    assert_eq!(places(&head, &[library]), [None]);
    assert_eq!(places(&body, &["core-block-supports"]), [None]);
    let plain = r#"<!-- wp:group --><div class="wp-block-group"></div><!-- /wp:group -->"#;
    let contained = |classic: bool| {
        let (_, body) = previewed(plain, classic);
        body.contains("wp-block-group__inner-container")
    };
    assert!(contained(true) && !contained(false));
}

/// Only core's own `-theme` stylesheets wait to be asked for: an extension's
/// block may name one so.
#[test]
fn an_extension_s_theme_style_is_printed_late() {
    let handles = under(false, |preview| {
        let mut renderer = Renderer::new(preview.theme, preview.site, preview.request);
        let used = ["acme-theme", "wp-block-group-theme"];
        renderer.assets.styles.extend(used.map(String::from));
        let late = preview.late_styles(&renderer, &[], "");
        late.into_iter()
            .map(|style| style.handle)
            .collect::<Vec<_>>()
    });
    assert!(handles.iter().any(|handle| handle == "acme-theme"));
    assert!(
        !handles
            .iter()
            .any(|handle| handle == "wp-block-group-theme")
    );
}

/// The REST widget iframe calls wp_head (class-wp-rest-widget-types-controller.php:640).
#[test]
fn the_widget_preview_prints_the_site_icon() {
    for classic in [true, false] {
        let url = Value::String(b"/icon".to_vec());
        let (head, _) = hyscribe_testkit::hooks::recorded(&[("get_site_icon_url", url)], || {
            previewed("", classic)
        });
        assert_eq!(head.0.matches("href=\"/icon\"").count(), 3);
        assert!(
            head.0
                .contains("<meta name=\"msapplication-TileImage\" content=\"/icon\" />\n")
        );
    }
}
