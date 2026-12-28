// SPDX-License-Identifier: AGPL-3.0-or-later

//! `wp_footer()` for a block theme: the script modules left for the footer,
//! the footer scripts, and the emoji detection script.

use hyscribe_kses::esc_url_raw;
use hyscribe_model::hooks::{Core, apply_filters, do_action_printing, has_filter};
use hyscribe_phpser::{Key, Value};

use super::{
    A11Y, Assets, Modules, ROUTER_MARKUP, WP_VERSION, inline_script, json_hex_tag, page_modules,
    script_source, tag,
};
use crate::interactivity::array_replace_recursive;
use crate::site::Site;

const EMOJI_LOADER: &str =
    include_str!("../../../../wordpress/wp-includes/js/wp-emoji-loader.min.js");

/// `comment-reply`, the one classic script blocks enqueue, as
/// `wp_default_scripts()` registers it: async, at low priority.
const COMMENT_REPLY: &str = "/wp-includes/js/comment-reply.min.js";

/// What `wp_footer()` prints after the template.
pub fn wp_footer(site: &dyn Site, assets: &Assets) -> Vec<u8> {
    let siteurl = siteurl(site);
    let core = vec![
        Core::late(0, || playlist_templates(assets)),
        Core::at(10, || speculation_rules(site, &siteurl)),
        Core::at(10, || assets.footer.clone()),
        Core::late(10, || block_markup(site, &siteurl, assets, false)),
        Core::at(20, || {
            wp_print_footer_scripts(|| footer_scripts(site, assets))
        }),
        Core::late(20, || a11y_container(site, &siteurl, assets)),
    ];
    do_action_printing("wp_footer", &[], core)
}

/// `wp_underscore_playlist_templates()`, which `wp_playlist_scripts()` adds
/// at priority 0.
const PLAYLIST_TEMPLATES: &str = include_str!("playlist-templates.html");

/// The templates of the playlist's script, for a page with a playlist.
fn playlist_templates(assets: &Assets) -> Vec<u8> {
    let playlist = assets.scripts.iter().any(|handle| handle == "wp-playlist");
    let templates = if playlist { PLAYLIST_TEMPLATES } else { "" };
    templates.as_bytes().to_vec()
}

/// The live regions of `print_a11y_script_module_html()`.
pub const A11Y_REGIONS: &str = r#"<div style="position:absolute;margin:-1px;padding:0;height:1px;width:1px;overflow:hidden;clip-path:inset(50%);border:0;word-wrap:normal !important;"><p id="a11y-speak-intro-text" class="a11y-speak-intro-text" hidden>Notifications</p><div id="a11y-speak-assertive" class="a11y-speak-region" aria-live="assertive" aria-relevant="additions text" aria-atomic="true"></div><div id="a11y-speak-polite" class="a11y-speak-region" aria-live="polite" aria-relevant="additions text" aria-atomic="true"></div></div>"#;

/// `print_a11y_script_module_html()`, at priority 20 after the footer
/// scripts: the live regions the `@wordpress/a11y` module speaks into, for
/// a page that loads it.
pub(super) fn a11y_container(site: &dyn Site, siteurl: &str, assets: &Assets) -> Vec<u8> {
    let (registry, queue, imports) = page_modules(site, siteurl, &assets.modules);
    let modules = Modules {
        registry: &registry,
        queue: &queue,
        imports: &imports,
    };
    let available = modules.loadable_ids().iter().any(|id| id == A11Y);
    if !available {
        return Vec::new();
    }
    A11Y_REGIONS.as_bytes().to_vec()
}

pub(crate) fn siteurl(site: &dyn Site) -> String {
    String::from_utf8_lossy(&site.option("siteurl").unwrap_or_default()).into_owned()
}

/// What `wp_footer()`'s callbacks at priority 10 print: the speculation
/// rules, the blocks' footer markup and the script modules, a classic
/// theme's with the import map and every module, which its head cannot know.
pub(crate) fn footer_actions(
    site: &dyn Site,
    siteurl: &str,
    assets: &Assets,
    classic: bool,
) -> Vec<u8> {
    let mut out = speculation_rules(site, siteurl);
    out.extend_from_slice(&assets.footer);
    out.extend(block_markup(site, siteurl, assets, classic));
    out
}

/// The callbacks added after plugins load, at priority 10.
fn block_markup(site: &dyn Site, siteurl: &str, assets: &Assets, classic: bool) -> Vec<u8> {
    let (registry, queue, imports) = page_modules(site, siteurl, &assets.modules);
    let modules = Modules {
        registry: &registry,
        queue: &queue,
        imports: &imports,
    };
    let mut out = if classic {
        modules.all()
    } else {
        modules.footer()
    };
    let seeded = site.extension_interactivity();
    let config = array_replace_recursive(assets.config.clone(), seeded.config.to_vec());
    let state = array_replace_recursive(assets.state.clone(), seeded.state.to_vec());
    out.extend(modules.data(&config, &state, &assets.derived));
    let overlay = assets.overlay.as_deref().unwrap_or_default();
    if assets.overlay_first {
        out.extend_from_slice(overlay);
    }
    if assets.router_region {
        out.extend_from_slice(ROUTER_MARKUP.as_bytes());
    }
    if !assets.overlay_first {
        out.extend_from_slice(overlay);
    }
    out
}

/// `wp_print_footer_scripts()`, which `wp_footer()` runs at priority 20: the
/// action of that name, on which core's `_wp_footer_scripts()` (`core`)
/// prints at priority 10 and the extensions' callbacks print among it.
pub(crate) fn wp_print_footer_scripts<'a>(core: impl FnOnce() -> Vec<u8> + 'a) -> Vec<u8> {
    do_action_printing("wp_print_footer_scripts", &[], vec![Core::at(10, core)])
}

/// `_wp_footer_scripts()`, at priority 10 of `wp_print_footer_scripts`: the
/// scripts in the order they were enqueued, the extensions' after the
/// blocks', then the emoji detection script.
pub(crate) fn footer_scripts(site: &dyn Site, assets: &Assets) -> Vec<u8> {
    let siteurl = siteurl(site);
    let mut out = Vec::new();
    let at = |handles: &[&str]| {
        let wanted = |h: &String| handles.contains(&h.as_str());
        assets.scripts.iter().position(wanted)
    };
    let reply = at(&["comment-reply"]).map(|at| (at, comment_reply(&siteurl)));
    let media = at(&MEDIA_SCRIPTS).map(|at| (at, mediaelement_scripts(&siteurl, &assets.scripts)));
    let mut printed: Vec<(usize, Vec<u8>)> = reply.into_iter().chain(media).collect();
    printed.sort_by_key(|(at, _)| *at);
    if site.viewer().toolbar {
        out.extend(toolbar_scripts(&siteurl));
    }
    out.extend(printed.into_iter().flat_map(|(_, script)| script));
    out.extend(site.extension_scripts(true, &assets.scripts));
    out.extend(emoji_detection_script(&siteurl));
    out
}

/// `admin-bar`, enqueued as the toolbar is set up, before any block's
/// script, after `hoverintent-js`, which it depends on.
fn toolbar_scripts(siteurl: &str) -> Vec<u8> {
    let version = WP_VERSION.trim();
    [
        ("hoverintent-js-js", "hoverintent-js.min.js", "2.2.1"),
        ("admin-bar-js", "admin-bar.min.js", version),
    ]
    .into_iter()
    .flat_map(|(id, file, version)| {
        let url = format!("{siteurl}/wp-includes/js/{file}?ver={version}");
        let src = esc_url_raw(url.as_bytes());
        tag(
            b"script",
            &[(b"id", Some(id.as_bytes())), (b"src", Some(&src))],
            None,
        )
    })
    .collect()
}

/// The `comment-reply` script's tag.
fn comment_reply(siteurl: &str) -> Vec<u8> {
    let src = esc_url_raw(format!("{siteurl}{COMMENT_REPLY}?ver={}", WP_VERSION.trim()).as_bytes());
    tag(
        b"script",
        &[
            (b"src", Some(&src)),
            (b"id", Some(b"comment-reply-js")),
            (b"async", None),
            (b"data-wp-strategy", Some(b"async")),
            (b"fetchpriority", Some(b"low")),
        ],
        None,
    )
}

/// The scripts the players enqueue, each built on MediaElement.
const MEDIA_SCRIPTS: [&str; 3] = ["wp-mediaelement", "mediaelement-vimeo", "wp-playlist"];

/// MediaElement's `mejsL10n` for locale `en_US`, as `wp_default_scripts()`
/// builds it.
const MEJS_L10N: &str = include_str!("mejs-l10n.js");

/// What MediaElement's scripts depend on and `wp_print_head_scripts()`
/// prints: jQuery, which a script enqueued while the template rendered, as
/// a block theme's are, finds the head still to print.
pub(crate) fn head_scripts(siteurl: &str, scripts: &[String]) -> Vec<u8> {
    if !scripts.iter().any(|h| MEDIA_SCRIPTS.contains(&h.as_str())) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (id, path, version) in [
        ("jquery-core", "jquery.min.js", "3.7.1"),
        ("jquery-migrate", "jquery-migrate.min.js", "3.6.0"),
    ] {
        let url = format!("{siteurl}/wp-includes/js/jquery/{path}?ver={version}");
        let src = esc_url_raw(url.as_bytes());
        let id = format!("{id}-js");
        out.extend(tag(
            b"script",
            &[(b"id", Some(id.as_bytes())), (b"src", Some(&src))],
            None,
        ));
    }
    out
}

/// The MediaElement scripts `wp_audio_shortcode()`, `wp_video_shortcode()`
/// and `wp_playlist_shortcode()` enqueue, in the order they were enqueued, after what they depend on.
pub(crate) fn mediaelement_scripts(siteurl: &str, scripts: &[String]) -> Vec<u8> {
    let js = |id: &str, path: &str, version: &str| {
        let url = format!("{siteurl}/wp-includes/js/{path}?ver={version}");
        let src = esc_url_raw(url.as_bytes());
        let id = format!("{id}-js");
        tag(
            b"script",
            &[(b"id", Some(id.as_bytes())), (b"src", Some(&src))],
            None,
        )
    };
    let script =
        |id: &str, path: &str, version: &str| js(id, &format!("mediaelement/{path}"), version);
    let inline = |id: &str, data: &str| {
        let text = inline_script(format!("{data}\n//# sourceURL={id}").as_bytes());
        tag(b"script", &[(b"id", Some(id.as_bytes()))], Some(&text))
    };
    let version = WP_VERSION.trim();
    let mut out = Vec::new();
    let mut loaded = false;
    for handle in scripts {
        let own = match handle.as_str() {
            "wp-mediaelement" => script("wp-mediaelement", "wp-mediaelement.min.js", version),
            "mediaelement-vimeo" => {
                script("mediaelement-vimeo", "renderers/vimeo.min.js", "4.2.17")
            }
            "wp-playlist" => {
                out.extend(js("underscore", "underscore.min.js", "1.13.8"));
                let ajax = format!("{}/hs-admin/admin-ajax.php", relative(siteurl));
                let settings =
                    format!("var _wpUtilSettings = {{\"ajax\":{{\"url\":\"{ajax}\"}}}};");
                out.extend(inline("wp-util-js-extra", &settings));
                out.extend(js("wp-util", "wp-util.min.js", version));
                out.extend(js("backbone", "backbone.min.js", "1.6.1"));
                script("wp-playlist", "wp-playlist.min.js", version)
            }
            _ => continue,
        };
        if !loaded {
            loaded = true;
            out.extend(inline("mediaelement-core-js-before", MEJS_L10N));
            out.extend(script(
                "mediaelement-core",
                "mediaelement-and-player.min.js",
                "4.2.17",
            ));
            out.extend(script(
                "mediaelement-migrate",
                "mediaelement-migrate.min.js",
                version,
            ));
            let path = relative(siteurl);
            let settings = format!(
                "var _wpmejsSettings = {{\"pluginPath\":\"{path}/wp-includes/js/mediaelement/\",\"classPrefix\":\"mejs-\",\"stretching\":\"responsive\",\"audioShortcodeLibrary\":\"mediaelement\",\"videoShortcodeLibrary\":\"mediaelement\"}};"
            );
            out.extend(inline("mediaelement-js-extra", &settings));
        }
        out.extend(own);
    }
    out
}

/// The path of `siteurl`, without a slash at its end.
fn relative(siteurl: &str) -> String {
    let path = hyscribe_kses::wp_parse_url(siteurl.as_bytes()).and_then(|parts| parts.path);
    let path = path.unwrap_or_default();
    String::from_utf8_lossy(&path)
        .trim_end_matches('/')
        .to_owned()
}

/// `wp_print_speculation_rules()`: conservative prefetching of the site's
/// own pages, which WordPress turns on only under pretty permalinks and
/// for a visitor.
fn speculation_rules(site: &dyn Site, siteurl: &str) -> Vec<u8> {
    if !crate::permalinks::Permalinks::of(site).pretty() || site.viewer().user != 0 {
        return Vec::new();
    }
    let path = |url: &str| escape_pattern(crate::permalinks::home_path(url));
    let home = path(&String::from_utf8_lossy(&site.home_url()));
    let base = path(siteurl);
    let option =
        |name| String::from_utf8_lossy(&site.option(name).unwrap_or_default()).into_owned();
    let themes = |name| {
        format!(
            "{base}/wp-content/themes/{}/*",
            escape_pattern(&option(name))
        )
    };
    let mut excluded = vec![
        format!("{base}/wp-*.php"),
        format!("{base}/wp-admin/*"),
        format!("{base}/wp-content/uploads/*"),
        format!("{base}/wp-content/*"),
        format!("{base}/wp-content/plugins/*"),
        // WordPress names its `template` context after the stylesheet's
        // directory and its `stylesheet` context after the template's.
        themes("stylesheet"),
        themes("template"),
    ];
    // `array_unique()`: a theme that is not a child theme once.
    excluded.dedup();
    excluded.push(format!("{home}/*\\?(.+)"));
    let excluded: Vec<String> = excluded.iter().map(|p| json_string(p)).collect();
    format!(
        "<script type=\"speculationrules\">\n{{\"prefetch\":[{{\"source\":\"document\",\"where\":{{\"and\":[{{\"href_matches\":{}}},{{\"not\":{{\"href_matches\":[{}]}}}},{{\"not\":{{\"selector_matches\":\"a[rel~=\\\"nofollow\\\"]\"}}}},{{\"not\":{{\"selector_matches\":\".no-prefetch, .no-prefetch a\"}}}}]}},\"eagerness\":\"conservative\"}}]}}\n</script>\n",
        json_string(&format!("{home}/*")),
        excluded.join(",")
    )
    .into_bytes()
}

/// `WP_URL_Pattern_Prefixer::escape_pattern_string()`.
fn escape_pattern(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            "+*?:{}()\\"
                .contains(c)
                .then_some('\\')
                .into_iter()
                .chain([c])
        })
        .collect()
}

/// A JSON string as `wp_json_encode()` gives it with `JSON_HEX_TAG` and
/// unescaped slashes.
fn json_string(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('<', "\\u003C")
        .replace('>', "\\u003E");
    format!("\"{escaped}\"")
}

/// `apply_filters( 'emoji_svg_url', ... )` of core's URL of the SVG emoji.
fn svg_url() -> String {
    let url = "https://s.w.org/images/core/emoji/17.0.2/svg/".to_string();
    if !has_filter("emoji_svg_url") {
        return url;
    }
    apply_filters("emoji_svg_url", url, &[])
}

/// `_print_emoji_detection_script()`, its `svgUrl` through the
/// `emoji_svg_url` filter of the extensions.
pub fn emoji_detection_script(siteurl: &str) -> Vec<u8> {
    let text = |s: &str| Value::String(s.as_bytes().to_vec());
    let entry = |k: &str, v: Value| (Key::String(k.as_bytes().to_vec()), v);
    let concatemoji = format!(
        "{siteurl}/wp-includes/js/wp-emoji-release.min.js?ver={}",
        WP_VERSION.trim()
    );
    let settings = Value::Array(vec![
        entry(
            "baseUrl",
            text("https://s.w.org/images/core/emoji/17.0.2/72x72/"),
        ),
        entry("ext", text(".png")),
        entry("svgUrl", text(&svg_url())),
        entry("svgExt", text(".svg")),
        entry(
            "source",
            Value::Array(vec![entry("concatemoji", text(&concatemoji))]),
        ),
    ]);
    let loader = script_source(siteurl, "wp-emoji-loader", EMOJI_LOADER);
    let mut out = tag(
        b"script",
        &[
            (b"id", Some(b"wp-emoji-settings")),
            (b"type", Some(b"application/json")),
        ],
        Some(&inline_script(&json_hex_tag(&settings))),
    );
    out.extend(tag(
        b"script",
        &[(b"type", Some(b"module"))],
        Some(&inline_script(&loader)),
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A child theme, and paths with characters URL patterns reserve.
    struct Child;

    impl Site for Child {
        fn option(&self, name: &str) -> Option<Vec<u8>> {
            let value: &[u8] = match name {
                "permalink_structure" => b"/%postname%/",
                "template" => b"parent",
                "stylesheet" => b"child(1)",
                _ => return None,
            };
            Some(value.to_vec())
        }

        fn home_url(&self) -> Vec<u8> {
            b"http://example.test/a+b<c>".to_vec()
        }

        fn post(&self, _id: u64) -> Option<hyscribe_model::Post> {
            None
        }

        fn post_terms(&self, _post_id: u64, _taxonomy: &str) -> Vec<hyscribe_model::Term> {
            Vec::new()
        }

        fn post_meta(&self, _post_id: u64, _key: &str) -> Option<Vec<u8>> {
            None
        }

        fn query(&self, _query: &hyscribe_model::PostQuery) -> Vec<hyscribe_model::Post> {
            Vec::new()
        }
    }

    /// A page with a playlist has its templates and the scripts it needs,
    /// under the path of the site; other pages have neither.
    #[test]
    fn playlists_bring_their_templates_and_scripts() {
        let mut assets = Assets::default();
        assets.enqueue_script("wp-mediaelement");
        assert!(playlist_templates(&assets).is_empty());
        let others = mediaelement_scripts("http://example.test/wp/", &assets.scripts);
        let others = String::from_utf8(others).unwrap();
        assert!(!others.contains("underscore"), "{others}");
        let path = r#""pluginPath":"/wp/wp-includes/js/mediaelement/""#;
        assert!(others.contains(path), "{others}");
        assets.enqueue_script("wp-playlist");
        assert_eq!(playlist_templates(&assets), PLAYLIST_TEMPLATES.as_bytes());
        let scripts = mediaelement_scripts("http://example.test/wp/", &assets.scripts);
        let scripts = String::from_utf8(scripts).unwrap();
        assert!(scripts.contains("/wp-playlist.min.js"), "{scripts}");
        let ajax = r#"{"ajax":{"url":"/wp/hs-admin/admin-ajax.php"}}"#;
        assert!(scripts.contains(ajax), "{scripts}");
    }

    struct Plugin;

    impl hyscribe_model::hooks::Dispatch for Plugin {
        fn attached(&self, hook: &str) -> bool {
            hook == "wp_footer"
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
            assert!(core(Some(9)).is_empty());
            let mut out = core(Some(10));
            out.extend_from_slice(b"[plugin]");
            out.extend(core(None));
            out
        }
    }

    #[test]
    fn duotone_prints_before_plugins_at_ten_and_the_overlay_after() {
        use hyscribe_model::hooks::{Dispatch, scoped};
        use std::sync::Arc;

        let plugin: Arc<dyn Dispatch> = Arc::new(Plugin);
        let assets = Assets {
            footer: b"<svg/>".to_vec(),
            overlay: Some(b"[overlay]".to_vec()),
            ..Assets::default()
        };
        assert_eq!(plugin.filter("x", Value::Int(1), &[]), Value::Int(1));
        plugin.action("x", &[]);
        let actual = scoped(&plugin, || wp_footer(&Child, &assets));
        let mut expected = speculation_rules(&Child, &siteurl(&Child));
        expected.extend_from_slice(b"<svg/>[plugin][overlay]");
        expected.extend(footer_scripts(&Child, &assets));
        assert_eq!(actual, expected);
    }

    /// Callbacks on `wp_print_footer_scripts` at 9 and 11 print around core's
    /// scripts, which come at 10.
    struct Scripts;

    impl hyscribe_model::hooks::Dispatch for Scripts {
        fn attached(&self, hook: &str) -> bool {
            hook == "wp_print_footer_scripts"
        }

        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            value
        }

        fn action(&self, _: &str, _: &[Value]) {}

        fn printing(
            &self,
            hook: &str,
            args: &[Value],
            core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
        ) -> Vec<u8> {
            assert_eq!((hook, args), ("wp_print_footer_scripts", &[][..]));
            let mut out = core(Some(9));
            out.extend_from_slice(b"[nine]");
            out.extend(core(Some(11)));
            out.extend_from_slice(b"[eleven]");
            out.extend(core(None));
            out
        }
    }

    #[test]
    fn footer_scripts_print_among_the_extensions_callbacks() {
        use hyscribe_model::hooks::{Dispatch, scoped};
        use std::sync::Arc;

        let plugin: Arc<dyn Dispatch> = Arc::new(Scripts);
        assert_eq!(plugin.filter("x", Value::Int(1), &[]), Value::Int(1));
        plugin.action("x", &[]);
        let assets = Assets::default();
        let actual = scoped(&plugin, || wp_footer(&Child, &assets));
        let plain = wp_footer(&Child, &assets);
        let scripts = footer_scripts(&Child, &assets);
        let at = |text: &[u8], part: &[u8]| text.windows(part.len()).position(|w| w == part);
        let scripts_at = at(&plain, &scripts).unwrap();
        let mut expected = plain[..scripts_at].to_vec();
        expected.extend_from_slice(b"[nine]");
        expected.extend(&scripts);
        expected.extend_from_slice(b"[eleven]");
        expected.extend(&plain[scripts_at + scripts.len()..]);
        assert_eq!(actual, expected);
    }

    #[test]
    fn the_emoji_svg_url_filter_changes_the_detection_script_s_url() {
        use crate::recorder::Recorder;
        use hyscribe_model::hooks::scoped;

        let plain = String::from_utf8(emoji_detection_script("http://x.test")).unwrap();
        let (extension, calls) = Recorder::answering(&["emoji_svg_url"], "#ext");
        let marked = scoped(&extension, || emoji_detection_script("http://x.test"));
        let marked = String::from_utf8(marked).unwrap();
        assert!(plain.contains("emoji/17.0.2/svg/\""), "{plain}");
        assert!(marked.contains("emoji/17.0.2/svg/#ext\""), "{marked}");
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "emoji_svg_url");
        assert_eq!(calls[0].1.len(), 1);
    }

    #[test]
    fn speculation_rules_of_a_child_theme() {
        let rules = String::from_utf8(speculation_rules(&Child, "http://example.test/wp")).unwrap();
        assert!(
            rules.contains(r#"{"href_matches":"/a\\+b\u003Cc\u003E/*"}"#),
            "{rules}"
        );
        assert!(rules.contains(
            r#""/wp/wp-content/themes/child\\(1\\)/*","/wp/wp-content/themes/parent/*","/a\\+b\u003Cc\u003E/*\\?(.+)"]"#
        ), "{rules}");
        assert_eq!(json_string("a\"b"), r#""a\"b""#);
        // The rest of the test site is empty.
        assert!(Child.post(1).is_none() && Child.post_meta(1, "k").is_none());
        assert!(Child.post_terms(1, "category").is_empty() && Child.term(1, "category").is_none());
        assert_eq!(
            Child.query(&hyscribe_model::PostQuery::default()),
            [] as [hyscribe_model::Post; 0]
        );
    }
}
