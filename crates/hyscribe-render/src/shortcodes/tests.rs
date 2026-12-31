// SPDX-License-Identifier: AGPL-3.0-or-later

use std::cmp::Ordering;
use std::time::{Duration, Instant};

use hyscribe_model::{OrderBy, Post, PostQuery};
use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::unhex;
use sha2::{Digest, Sha256};

use super::*;
use crate::fixture::ThemeTestData;
use crate::formatting::contains;
use crate::head::{head_scripts, mediaelement_scripts};
use crate::outbound::Hooks;
use crate::shortcode::Shortcode;
use crate::site::{Request, Site};
use crate::theme::twentytwentyfive;

const GOLDEN: &str = include_str!("../../tests/golden/shortcodes.tsv");

/// The Theme Test Data answering the attachment queries of galleries and
/// players, with filters a plugin attaches.
struct Library<'a> {
    data: ThemeTestData,
    hooks: &'a dyn Hooks,
    admin: bool,
}

fn library(hooks: &dyn Hooks) -> Library<'_> {
    Library {
        data: ThemeTestData {
            home: b"http://127.0.0.1:8081".to_vec(),
        },
        hooks,
        admin: false,
    }
}

impl Site for Library<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.data.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        self.data.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.data.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        self.data.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.data.post_meta(id, key)
    }
    fn hooks(&self) -> &dyn Hooks {
        self.hooks
    }
    fn is_admin(&self) -> bool {
        self.admin
    }
    /// The attachments asked for, among those of the fixture, in the
    /// orders the golden uses; MariaDB's ties are broken by ID.
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        assert_eq!(query.post_types, ["attachment"]);
        assert!(
            query
                .statuses
                .iter()
                .any(|status| status.status == "inherit")
        );
        assert!(!query.order.is_empty());
        let prefix = query.mime_types[0].trim_end_matches('%').to_string();
        let mut found: Vec<Post> = self
            .data
            .posts()
            .into_iter()
            .filter(|post| post.post_type == "attachment" && post.status == "inherit")
            .filter(|post| post.mime_type.starts_with(&prefix))
            .filter(|post| query.parents.is_empty() || query.parents.contains(&post.parent))
            .filter(|post| {
                query
                    .include
                    .as_ref()
                    .is_none_or(|ids| ids.contains(&post.id))
            })
            .filter(|post| !query.exclude.contains(&post.id))
            .collect();
        found.sort_by(|a, b| {
            let mut order = Ordering::Equal;
            for &(by, ascending) in &query.order {
                let by = match by {
                    OrderBy::MenuOrder => a.menu_order.cmp(&b.menu_order),
                    OrderBy::Id => a.id.cmp(&b.id),
                    OrderBy::Title => a.title.cmp(&b.title),
                    OrderBy::Date => a.date.cmp(&b.date),
                    OrderBy::Included => {
                        let include = query.include.as_ref().unwrap();
                        let at = |post: &Post| include.iter().position(|id| *id == post.id);
                        at(a).cmp(&at(b))
                    }
                    other => panic!("no {other:?} order in the golden"),
                };
                order = order.then(if ascending { by } else { by.reverse() });
            }
            order.then(a.id.cmp(&b.id))
        });
        found.truncate(query.limit as usize);
        found
    }
}

/// The 64 hex digits of the SHA-256 of `data`.
fn sha256(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Every case of `reference/shortcodes/golden.sh` through the content
/// filters, in order, as the counters of galleries, players and unique IDs
/// run through the whole list; and the scripts the players enqueued.
#[test]
fn shortcodes_match_php() {
    let theme = twentytwentyfive();
    let site = library(&());
    let (page, feed) = (
        Request::default(),
        Request {
            feed: true,
            ..Request::default()
        },
    );
    let mut renderer = Renderer::new(&theme, &site, &page);
    let mut feeding = false;
    let (mut failures, mut cases) = (Vec::new(), 0);
    for line in GOLDEN.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if !matches!(fields[0], "0" | "1") {
            continue;
        }
        if fields[0] == "1" && !feeding {
            // `is_feed()` turns true: the counters go on.
            let mut next = Renderer::new(&theme, &site, &feed);
            next.gallery_instances = renderer.gallery_instances;
            next.audio_instances = renderer.audio_instances.clone();
            next.video_instances = renderer.video_instances;
            next.prefixed_ids = renderer.prefixed_ids.clone();
            next.assets = renderer.assets;
            // The count of images in the content goes on too.
            next.context.loading = renderer.context.loading.clone();
            renderer = next;
            feeding = true;
        }
        let id: u64 = fields[1].parse().unwrap();
        renderer.context.post_id = (id != 0).then_some(id);
        let content = unhex(fields[2]);
        let ours = renderer.the_content_filters(&content);
        cases += 1;
        if sha256(&ours) != fields[3] {
            failures.push(format!("{id} {}", String::from_utf8_lossy(&content)));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let assets = GOLDEN
        .lines()
        .find_map(|l| l.strip_prefix("assets\t"))
        .unwrap();
    let scripts = &renderer.assets.scripts;
    let printed = [
        head_scripts("http://127.0.0.1:8081", scripts),
        mediaelement_scripts("http://127.0.0.1:8081", scripts),
    ]
    .concat();
    assert_eq!(sha256(&printed), assets);
    assert_eq!(cases, 119);
}

/// A plugin that changes everything it may, with `library` for the players'.
#[derive(Debug)]
struct Plugin {
    library: &'static str,
}

impl Hooks for Plugin {
    fn pre_do_shortcode_tag(
        &self,
        tag: &[u8],
        _: &[(Key, Value)],
        _: &Shortcode<'_>,
    ) -> Option<Vec<u8>> {
        (tag == b"embed").then(|| b"pre".to_vec())
    }
    fn do_shortcode_tag(
        &self,
        output: Vec<u8>,
        tag: &[u8],
        _: &[(Key, Value)],
        _: &Shortcode<'_>,
    ) -> Vec<u8> {
        if tag == b"wp_caption" {
            return b"after".to_vec();
        }
        output
    }
    fn shortcode_atts(
        &self,
        shortcode: &str,
        mut out: Vec<(String, Value)>,
        _: &[(&str, Value)],
        _: &[(Key, Value)],
    ) -> Vec<(String, Value)> {
        if shortcode == "caption" {
            for (name, value) in &mut out {
                if name == "align" {
                    *value = Value::String(b"alignplugin".to_vec());
                }
            }
        }
        out
    }
    fn img_caption_shortcode(&self, attr: &[(Key, Value)], _: &[u8]) -> Vec<u8> {
        match given(attr, "id") {
            Some(_) => b"<figure>plugin</figure>".to_vec(),
            None => Vec::new(),
        }
    }
    fn img_caption_shortcode_width(&self, width: i64, _: &[(String, Value)], _: &[u8]) -> i64 {
        if width == 77 { 0 } else { width }
    }
    fn post_gallery(&self, attr: &[(Key, Value)], _: u64) -> Vec<u8> {
        match given(attr, "columns") {
            Some(columns) if columns.to_int() == 9 => b"<div>plugin gallery</div>".to_vec(),
            _ => Vec::new(),
        }
    }
    fn post_playlist(&self, attr: &[(Key, Value)], instance: u64) -> Vec<u8> {
        let own = given(attr, "style").is_some_and(|style| style.to_php_string() == b"own");
        if own {
            format!("playlist {instance}").into_bytes()
        } else {
            Vec::new()
        }
    }
    fn use_default_gallery_style(&self, _: bool) -> bool {
        true
    }
    fn gallery_style(&self, html: Vec<u8>) -> Vec<u8> {
        [&b"<!--styled-->"[..], &html].concat()
    }
    fn media_shortcode_override(
        &self,
        kind: &str,
        attr: &[(Key, Value)],
        _: &[u8],
        _: u64,
    ) -> Value {
        Value::String(match given(attr, "override") {
            Some(_) => format!("override {kind}").into_bytes(),
            None => Vec::new(),
        })
    }
    fn media_extensions(&self, kind: &str, mut extensions: Vec<String>) -> Vec<String> {
        extensions.push(format!("x{kind}"));
        extensions
    }
    fn media_shortcode_library(&self, _: &str, _: String) -> String {
        self.library.into()
    }
    fn media_shortcode_class(&self, _: &str, class: Vec<u8>, _: &[(String, Value)]) -> Vec<u8> {
        [&class[..], b" plugin"].concat()
    }
    fn wp_mediaelement_fallback(&self, output: Vec<u8>, _: &[u8]) -> Vec<u8> {
        [&output[..], b"fallback"].concat()
    }
    fn media_shortcode(
        &self,
        kind: &str,
        html: Vec<u8>,
        _: &[(String, Value)],
        attachment: Option<&Post>,
        post_id: u64,
        library: &str,
    ) -> Vec<u8> {
        let attached = attachment.map_or(0, |post| post.id);
        let tail = format!("<!--{kind} {post_id} {attached} {library}-->");
        [&html[..], tail.as_bytes()].concat()
    }
}

/// What the content filters make of `content` for post `id`, with `hooks`
/// attached.
fn filtered(hooks: &dyn Hooks, id: u64, content: &str) -> String {
    let theme = twentytwentyfive();
    let site = library(hooks);
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    renderer.context.post_id = Some(id);
    let out = renderer.the_content_filters(content.as_bytes());
    String::from_utf8(out).unwrap().trim().to_string()
}

#[test]
fn caption_and_gallery_hooks_change_what_they_may() {
    let plugin = Plugin { library: "plain" };
    let out = |content| filtered(&plugin, 555, content);
    // `pre_do_shortcode_tag` replaces a shortcode, `do_shortcode_tag` its output.
    // `[embed]` runs before the paragraphs are made.
    assert_eq!(out("[embed]x[/embed]"), "<p>pre</p>");
    assert_eq!(
        out("[wp_caption width=\"1\" caption=\"c\"]y[/wp_caption]"),
        "after"
    );
    // `img_caption_shortcode` replaces the caption; `shortcode_atts_caption`
    // and `img_caption_shortcode_width` change its parts.
    assert_eq!(
        out("[caption id=\"i\" width=\"5\" caption=\"c\"]x[/caption]"),
        "<figure>plugin</figure>"
    );
    let caption = out("[caption width=\"5\" caption=\"c\"]<img src=\"i.png\" />[/caption]");
    assert!(
        caption.starts_with("<figure style=\"width: 5px\" class=\"wp-caption alignplugin\"><img "),
        "{caption}"
    );
    assert!(caption.ends_with("<figcaption class=\"wp-caption-text\">c</figcaption></figure>"));
    assert!(out("[caption width=\"77\" caption=\"c\"]x[/caption]").starts_with("<figure class="));
    // `post_gallery` replaces the gallery; `use_default_gallery_style` and
    // `gallery_style` change its opening.
    assert_eq!(out("[gallery columns=9]"), "<div>plugin gallery</div>");
    let gallery = out("[gallery ids=\"754\" columns=3]");
    assert!(
        gallery.starts_with("<!--styled-->\n\t\t<style>\n\t\t\t#gallery-"),
        "{gallery}"
    );
    assert!(gallery.contains("width: 33%;"), "{gallery}");
    assert!(out("[gallery ids=\"754\" columns=0]").contains("width: 100%;"));
}

#[test]
fn player_hooks_change_what_they_may() {
    let plain = Plugin { library: "plain" };
    let out = |hooks, id, content| filtered(hooks, id, content);
    // The override, the extensions, the library, the class and the final filter.
    assert_eq!(out(&plain, 555, "[audio override=1]"), "override audio");
    assert_eq!(out(&plain, 555, "[video override=1]"), "override video");
    let audio = out(&plain, 587, "[audio]");
    assert!(
        audio.contains("class=\"wp-audio-shortcode plugin\""),
        "{audio}"
    );
    assert!(audio.ends_with("<!--audio 587 821 plain-->"), "{audio}");
    assert!(!audio.contains("fallback"));
    let video = out(&plain, 555, "[video xvideo=\"http://x.test/a.xvideo\"]");
    assert!(
        video.contains("<source type=\"\" src=\"http://x.test/a.xvideo?_=1\" />"),
        "{video}"
    );
    assert!(video.ends_with("<!--video 555 0 plain-->"), "{video}");
    // MediaElement's fallback, as a filter changes it.
    let media = Plugin {
        library: "mediaelement",
    };
    let audio = out(&media, 587, "[audio]");
    assert!(audio.contains("</a>fallback</audio>"), "{audio}");
}

#[test]
fn shortcodes_too_deep_stay_as_written() {
    let site = library(&());
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &site, &request);
    let text = b"[caption width=1 caption=c]x[/caption]";
    assert!(renderer.do_shortcode(text).starts_with(b"<figure "));
    renderer.shortcode_depth = crate::shortcode::MAX_DEPTH;
    assert_eq!(renderer.do_shortcode(text), text);
}

/// No shortcode runs once those before it made too much or took too long.
#[test]
fn shortcodes_stop_at_their_bounds() {
    let site = library(&());
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut rendering = crate::rest::Rendering::new(&theme, &site, &request);
    let mut expand = |content: &[u8], room, time: Duration| {
        let until = Instant::now() + time;
        rendering.do_shortcode(content, ShortcodeBounds { room, until })
    };
    let one = b"[caption width=1 caption=c]x[/caption]";
    let minute = Duration::from_mins(1);
    let made = expand(one, 1 << 20, minute).unwrap();
    assert!(made.starts_with(b"<figure "));
    assert_eq!(expand(one, made.len() + 1, minute), Ok(made.clone()));
    let large = Err("the shortcodes made too much");
    assert_eq!(expand(one, made.len(), minute), large);
    assert_eq!(expand(&one.repeat(3), made.len() + 1, minute), large);
    let late = Err("the shortcodes ran past the call's time");
    assert_eq!(expand(one, 1 << 20, Duration::ZERO), late);
    let until = Instant::now() + minute;
    let bounds = ShortcodeBounds { room: 99, until };
    let block = b"<!-- wp:html --><b>x</b><!-- /wp:html -->";
    assert_eq!(rendering.do_blocks(block, bounds), Ok(b"<b>x</b>".to_vec()));

    // The second stays as written.
    let mut renderer = Renderer::new(&theme, &site, &request);
    renderer.shortcode_bounds = Some(ShortcodeBounds {
        room: made.len(),
        until: Instant::now() + minute,
    });
    assert_eq!(
        renderer.do_shortcode(&one.repeat(2)),
        [&made[..], one].concat()
    );
}

/// A site with a post and attachments of every kind that have no file.
struct Bare;

impl Site for Bare {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        (name == "siteurl").then(|| b"http://s.test".to_vec())
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://s.test".to_vec()
    }
    fn post(&self, id: u64) -> Option<Post> {
        Some(Post {
            id,
            post_type: if id == 1 { "post" } else { "attachment" }.into(),
            ..Post::default()
        })
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<hyscribe_model::Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, _: &PostQuery) -> Vec<Post> {
        self.post(2).into_iter().collect()
    }
}

#[test]
fn only_an_empty_string_leaves_the_player_in_place() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let site = library(&());
    for kind in ["audio", "video"] {
        let hook = format!("wp_{kind}_shortcode_override");
        let tag = format!("[{kind} src=\"a.txt\"]inside[/{kind}]");
        let render = || Renderer::new(&theme, &site, &request).do_shortcode(tag.as_bytes());
        let normal = render();
        assert!(normal.starts_with(b"<a "));
        for (value, expected) in [
            (Value::String(Vec::new()), normal),
            (Value::Bool(false), Vec::new()),
            (Value::Null, Vec::new()),
            (Value::Int(0), b"0".to_vec()),
            (Value::String(b"0".to_vec()), b"0".to_vec()),
        ] {
            let (html, fired) = hyscribe_testkit::hooks::recorded(&[(&hook, value)], render);
            assert_eq!(html, expected);
            let (_, initial, args) = fired.iter().find(|item| item.0 == hook).unwrap();
            assert_eq!(initial, &Value::String(Vec::new()));
            let src = (
                Key::String(b"src".to_vec()),
                Value::String(b"a.txt".to_vec()),
            );
            assert_eq!(args[0], Value::Array(vec![src]));
            assert_eq!(args[1], Value::String(b"inside".to_vec()));
            assert_eq!(args[2], Value::Int(1));
        }
    }
}

#[test]
fn hook_defaults_leave_shortcodes_alone() {
    let hooks = ();
    assert!(hooks.img_caption_shortcode(&[], b"x").is_empty());
    assert!(hooks.post_gallery(&[], 1).is_empty());
    assert!(hooks.post_playlist(&[], 1).is_empty());
    assert!(hooks.use_default_gallery_style(true));
    assert!(!hooks.use_default_gallery_style(false));
    assert_eq!(
        hooks.media_shortcode_override("audio", &[], b"x", 1),
        Value::String(Vec::new())
    );
}

#[test]
fn autop_runs_after_the_shortcode_pass_once_blocks_restored_it() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let plugin = Plugin { library: "plain" };
    let site = library(&plugin);
    let text = b"[audio override=1]";
    let mut fresh = Renderer::new(&theme, &site, &request);
    fresh.context.post_id = Some(555);
    let early = fresh.the_content_filters(text);
    let mut after = Renderer::new(&theme, &site, &request);
    after.context.post_id = Some(555);
    after.the_content_filters(b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->");
    let late = after.the_content_filters(text);
    assert_eq!(early.trim_ascii(), b"override audio");
    assert_eq!(late.trim_ascii(), b"<p>override audio</p>");
}

#[test]
fn an_attachment_without_a_file_makes_no_player() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &Bare, &request);
    renderer.context.post_id = Some(1);
    for tag in ["audio", "video"] {
        let out = renderer.the_content_filters(format!("[{tag}]").as_bytes());
        assert_eq!(out.trim_ascii(), b"");
    }
}

/// `[embed]` runs before the blocks, so one a block writes gives nothing;
/// escaped, a shortcode loses a bracket on each side.
#[test]
fn embeds_run_first_and_escaped_shortcodes_stay() {
    assert_eq!(filtered(&(), 555, "[[playlist]]"), "<p>[playlist]</p>");
    let theme = twentytwentyfive();
    let request = Request::default();
    let site = library(&());
    let mut renderer = Renderer::new(&theme, &site, &request);
    let late = renderer.do_shortcode(b"a[embed]http://x.test/y[/embed]b");
    assert_eq!(late, b"ab");
}

/// In the admin a video is no wider than the default, its height in
/// proportion; on a page it keeps its size.
#[test]
fn the_admin_shrinks_wide_videos() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut site = library(&());
    for (admin, size, shown) in [
        (false, (1280, 720), (1280, 720)),
        (true, (1280, 720), (640, 360)),
        (true, (320, 200), (320, 200)),
    ] {
        site.admin = admin;
        let mut renderer = Renderer::new(&theme, &site, &request);
        let (width, height) = size;
        let text = format!("[video src=\"http://x.test/a.mp4\" width={width} height={height}]");
        let out = String::from_utf8(renderer.do_shortcode(text.as_bytes())).unwrap();
        let sized = format!("width=\"{}\" height=\"{}\"", shown.0, shown.1);
        assert!(out.contains(&sized), "{admin} {size:?} {out}");
    }
    // As wide as the default, it is not scaled, so its height is cut to a
    // whole number and not rounded.
    let mut renderer = Renderer::new(&theme, &site, &request);
    let text = b"[video src=\"http://x.test/a.mp4\" width=\"640\" height=\"360.7\"]";
    let out = String::from_utf8(renderer.do_shortcode(text)).unwrap();
    assert!(out.contains("width=\"640\" height=\"360\""), "{out}");
    assert!(!Bare.is_admin());
    assert!(!Bare.html5_supports("comment-list"));
}

/// A post with one image, which the viewer can read when `readable`.
struct Album {
    post: Post,
    readable: bool,
}

impl Site for Album {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        Bare.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        Bare.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        match id {
            1 => Some(self.post.clone()),
            _ => Bare.post(id),
        }
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        Bare.post_terms(id, taxonomy)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        Bare.post_meta(id, key)
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        Bare.query(query)
    }
    fn can_read_post(&self, _: u64) -> bool {
        self.readable
    }
}

/// A gallery of another post's images needs a post the viewer may see,
/// public or not, whose password is not asked for.
#[test]
fn galleries_of_posts_out_of_sight_are_empty() {
    let theme = twentytwentyfive();
    let request = Request::default();
    for (kind, status, password, readable, shown) in [
        ("post", "publish", "", false, true),
        ("post", "draft", "", false, false),
        ("post", "draft", "", true, true),
        ("nav_menu_item", "publish", "", false, false),
        ("post", "publish", "secret", false, false),
        ("post", "publish", "secret", true, false),
    ] {
        let post = Post {
            id: 1,
            post_type: kind.into(),
            status: status.into(),
            password: password.into(),
            ..Post::default()
        };
        let site = Album { post, readable };
        let mut renderer = Renderer::new(&theme, &site, &request);
        let out = renderer.do_shortcode(b"[gallery id=\"1\"]");
        assert_eq!(!out.is_empty(), shown, "{kind} {status} {readable}");
    }
}

/// What the playlist makes of `attr` in post `id`, in a feed or not.
fn playlist(id: Option<u64>, attr: &str, feed: bool) -> String {
    let theme = twentytwentyfive();
    let request = Request {
        feed,
        ..Request::default()
    };
    let site = library(&());
    let mut renderer = Renderer::new(&theme, &site, &request);
    renderer.context.post_id = id;
    let out = renderer.do_shortcode(format!("[playlist{attr}]").as_bytes());
    String::from_utf8(out).unwrap()
}

/// The playlist's links in a feed, its filter, and nothing without
/// attachments or for a post that is none; the goldens hold the rest.
#[test]
fn playlists_have_links_in_a_feed_and_a_filter() {
    let feed = playlist(Some(587), " ids=\"821\"", true);
    assert!(feed.starts_with("\n<a href="), "{feed}");
    assert!(feed.ends_with("</a>\n"), "{feed}");
    let page = playlist(Some(587), " ids=\"821\" images=\"0\" style=\"dark\"", false);
    assert!(
        page.contains("wp-audio-playlist wp-playlist-dark"),
        "{page}"
    );
    assert!(page.contains("\"images\":false"), "{page}");
    assert!(!page.contains("\"thumb\""), "{page}");
    for attr in [
        " id=\"-1\"",
        " id=\"999999\"",
        " ids=\"1\"",
        " type=\"video\" id=\"1\"",
    ] {
        assert_eq!(playlist(Some(587), attr, false), "", "{attr}");
    }
    let hooks = Plugin { library: "plain" };
    assert_eq!(
        filtered(&hooks, 555, "[playlist style=\"own\"]"),
        "playlist 1"
    );
}

/// An attachment without a file or metadata is still a track.
#[test]
fn a_track_without_a_file_has_none() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &Bare, &request);
    renderer.context.post_id = Some(1);
    let out = renderer.do_shortcode(b"[playlist type=\"video\" ids=\"2\"]");
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("height=\"360\""), "{out}");
    assert!(!out.contains("dimensions"), "{out}");
}

/// Videos with the metadata given, whose featured image is a post, for a
/// user who may read every post.
struct Reel(&'static [u8]);

impl Site for Reel {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        Bare.option(name)
    }
    fn home_url(&self) -> Vec<u8> {
        Bare.home_url()
    }
    fn post(&self, id: u64) -> Option<Post> {
        Bare.post(id)
    }
    fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
        Bare.post_terms(id, taxonomy)
    }
    fn post_meta(&self, _: u64, key: &str) -> Option<Vec<u8>> {
        match key {
            "_wp_attachment_metadata" => Some(self.0.to_vec()),
            "_thumbnail_id" => Some(b"1".to_vec()),
            _ => None,
        }
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        Bare.query(query)
    }
    fn can_read_post(&self, _: u64) -> bool {
        true
    }
}

/// A video is scaled to the width of the player, one without a stored size
/// is the default one, and a featured image that is no attachment leaves the
/// track without pictures. The order asked for stays beside `ids`, and the
/// post's own videos are listed without them.
#[test]
fn a_track_has_the_size_stored_or_the_default() {
    let theme = twentytwentyfive();
    let request = Request::default();
    for (meta, attr, original, height) in [
        (
            &b"a:1:{s:8:\"filesize\";i:9;}"[..],
            " ids=\"2\" orderby=\"ID\"",
            (640, 360),
            360,
        ),
        (
            b"a:2:{s:5:\"width\";i:320;s:6:\"height\";i:200;}",
            "",
            (320, 200),
            400,
        ),
    ] {
        let site = Reel(meta);
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(1);
        let text = format!("[playlist type=\"video\"{attr}]");
        let out = String::from_utf8(renderer.do_shortcode(text.as_bytes())).unwrap();
        let (width, tall) = original;
        let sides = format!(
            "\"dimensions\":{{\"original\":{{\"width\":{width},\"height\":{tall}}},\
             \"resized\":{{\"width\":640,\"height\":{height}}}}}"
        );
        assert!(out.contains(&sides), "{out}");
        assert!(!out.contains("\"thumb\""), "{out}");
    }
}

/// `wp_playlist_shortcode()` sizes the player and resized video tracks from
/// `$content_width - 22` when `$content_width` is set.
#[test]
fn playlists_follow_the_themes_content_width() {
    struct SizedReel(&'static [u8], i64);
    impl Site for SizedReel {
        fn option(&self, name: &str) -> Option<Vec<u8>> {
            Reel(self.0).option(name)
        }
        fn home_url(&self) -> Vec<u8> {
            Reel(self.0).home_url()
        }
        fn post(&self, id: u64) -> Option<Post> {
            Reel(self.0).post(id)
        }
        fn post_terms(&self, id: u64, taxonomy: &str) -> Vec<hyscribe_model::Term> {
            Reel(self.0).post_terms(id, taxonomy)
        }
        fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
            Reel(self.0).post_meta(id, key)
        }
        fn query(&self, query: &PostQuery) -> Vec<Post> {
            Reel(self.0).query(query)
        }
        fn can_read_post(&self, id: u64) -> bool {
            Reel(self.0).can_read_post(id)
        }
        fn content_width(&self) -> i64 {
            self.1
        }
    }
    let theme = twentytwentyfive();
    let request = Request::default();
    let render = |meta: &'static [u8], width: i64, shortcode: &str| {
        let site = SizedReel(meta, width);
        let mut renderer = Renderer::new(&theme, &site, &request);
        renderer.context.post_id = Some(1);
        String::from_utf8(renderer.do_shortcode(shortcode.as_bytes())).unwrap()
    };
    // Audio playlist takes `content_width - 22`.
    let audio = render(b"", 500, "[playlist ids=\"2\"]");
    assert!(audio.contains("width=\"478\""), "{audio}");
    assert!(!audio.contains("height="), "{audio}");
    // Video without dimensions scales default 640x360 to width 478 -> height 269.
    let no_dims = render(
        b"a:1:{s:8:\"filesize\";i:9;}",
        500,
        "[playlist type=\"video\" ids=\"2\"]",
    );
    assert!(no_dims.contains("width=\"478\""), "{no_dims}");
    assert!(no_dims.contains("height=\"269\""), "{no_dims}");
    assert!(
        no_dims.contains(
            "\"dimensions\":{\"original\":{\"width\":640,\"height\":360},\"resized\":{\"width\":478,\"height\":269}}"
        ),
        "{no_dims}"
    );
    // Video with 320x200 scales to width 478 -> height round(200 * 478 / 320) = 299.
    let scaled = render(
        b"a:2:{s:5:\"width\";i:320;s:6:\"height\";i:200;}",
        500,
        "[playlist type=\"video\"]",
    );
    assert!(scaled.contains("width=\"478\""), "{scaled}");
    assert!(scaled.contains("height=\"299\""), "{scaled}");
    assert!(
        scaled.contains(
            "\"dimensions\":{\"original\":{\"width\":320,\"height\":200},\"resized\":{\"width\":478,\"height\":299}}"
        ),
        "{scaled}"
    );
}

#[test]
fn an_image_tag_without_its_end_is_no_image() {
    assert_eq!(split_image(b"<a href=x> <img src=x"), None);
    assert_eq!(split_image(b"<img src=x"), None);
}

#[test]
fn an_image_tag_needs_a_character_before_its_end() {
    assert_eq!(split_image(b"<img >x>"), None);
    let found = split_image(b"<img x>cap");
    assert_eq!(found, Some((b"<img x>".to_vec(), b"cap".to_vec())));
}

/// An extension that adds `<b>ext</b>` and the global post it sees to
/// `the_content` at 9 and took off core's callbacks `removed` (function and
/// priority).
struct Builder(Vec<(String, i32)>);

impl hyscribe_model::hooks::Dispatch for Builder {
    fn attached(&self, hook: &str) -> bool {
        hook == "the_content"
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
        let value = core(Some(9), value);
        // Whether `do_blocks()` ran before it: an extension at 9 comes after.
        let rendered = !contains(&value.to_php_string(), b"<!-- wp:");
        let seen = if rendered {
            "<i>rendered</i>"
        } else {
            "<i>raw</i>"
        };
        let post = crate::global::global().unwrap().post.unwrap();
        let added = [
            &value.to_php_string()[..],
            format!("\n\n\"ext\" -- <b>ext</b>{seen}<u>{post}</u>").as_bytes(),
        ]
        .concat();
        core(None, Value::String(added))
    }

    fn core_removed(&self, _: &str, function: &str, priority: i32) -> bool {
        self.0.iter().any(|(f, p)| f == function && *p == priority)
    }
}

/// The content filters over `content` with an extension that took off what
/// `removed` says, `a` being a shortcode of the plugin.
fn built(removed: &[(&str, i32)], content: &str) -> String {
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = std::sync::Arc::new(
        Builder(removed.iter().map(|(f, p)| (f.to_string(), *p)).collect()),
    );
    hyscribe_model::hooks::scoped(&dispatch, || filtered(&(), 555, content))
}

#[test]
fn an_extension_filters_the_content_among_core_s_callbacks() {
    let plain = built(&[], "<p>x</p>");
    assert!(
        plain.contains(
            "<p>x</p>\n<p>&#8220;ext&#8221; &#8212; <b>ext</b><i>rendered</i><u>555</u></p>"
        ),
        "{plain}"
    );
    let off = [("wptexturize", 10), ("wpautop", 10)];
    let raw = built(&off, "<p>x</p>");
    assert_eq!(
        raw,
        "<p>x</p>\n\n\"ext\" -- <b>ext</b><i>rendered</i><u>555</u>"
    );
    // The home URL is not insecure here, so taking its callback off changes nothing.
    let same = built(&[("wp_replace_insecure_home_url", 10)], "x");
    assert_eq!(same, built(&[], "x"));
    // It runs after `do_blocks()` and not before.
    let blocked = built(&[], "<!-- wp:paragraph --><p>Hi</p><!-- /wp:paragraph -->");
    assert!(
        blocked.contains("<i>rendered</i>") && !blocked.contains("wp:paragraph"),
        "{blocked}"
    );
    // Each callback core adds is skipped alone, where its work shows.
    let blocks = "<!-- wp:paragraph --><p>Hi</p><!-- /wp:paragraph -->";
    let image = "<img src=\"http://127.0.0.1:8081/a.png\" width=\"10\" height=\"10\">";
    for (function, priority, content) in [
        ("wptexturize", 10, "'a' \"b\""),
        ("wpautop", 10, "a\n\nb"),
        ("shortcode_unautop", 10, "<p>[gallery]</p>"),
        ("capital_p_dangit", 11, "Wordpress"),
        ("do_shortcode", 11, "[caption]x[/caption]"),
        ("wp_filter_content_tags", 12, image),
        ("convert_smilies", 20, ":-)"),
        ("do_blocks", 9, blocks),
    ] {
        let removed = [(function, priority)];
        assert_ne!(built(&removed, content), built(&[], content), "{function}");
    }
}

/// An extension's shortcodes: `ext` answering what it is handed and the
/// global post and loop it sees, `gallery` in core's place, `mute` not
/// answering.
struct Extension;

impl hyscribe_model::hooks::Dispatch for Extension {
    fn attached(&self, _: &str) -> bool {
        false
    }

    fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
        value
    }

    fn action(&self, _: &str, _: &[Value]) {}

    fn shortcode_tags(&self) -> Vec<String> {
        ["ext", "gallery", "mute"].map(String::from).to_vec()
    }

    fn shortcode(&self, tag: &str, attr: Value, content: Value) -> Option<Value> {
        let count = attr.as_array().map_or(0, |attr| attr.len());
        let content = String::from_utf8_lossy(&content.to_php_string()).into_owned();
        let global = crate::global::global().unwrap();
        let (post, looped) = (global.post.unwrap(), global.in_the_loop);
        let answer = format!("({count}|{content}|{post}|{looped})").into_bytes();
        match tag {
            "ext" => Some(Value::String(answer)),
            "gallery" => Some(Value::Int(7)),
            _ => None,
        }
    }
}

#[test]
fn extensions_answer_the_tags_they_added() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let mut renderer = Renderer::new(&theme, &Bare, &request);
    renderer.context.post_id = Some(1);
    renderer.context.loading.in_the_loop = true;
    let text = b"[ext a=\"1\" b='2']in[/ext] [ext /] [gallery][audio] [mute x] [[ext]]";
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        std::sync::Arc::new(Extension);
    let out = hyscribe_model::hooks::scoped(&dispatch, || renderer.the_content_filters(text));
    assert_eq!(
        String::from_utf8(out).unwrap().trim(),
        "<p>(2|in|1|true) (0||1|true) 7 [mute x] [ext]</p>"
    );
    // Without the extension its tags stay as written.
    let out = renderer.the_content_filters(b"[ext] [mute]");
    assert_eq!(out.trim_ascii(), b"<p>[ext] [mute]</p>");
}

#[test]
fn gallery_images_have_the_shortcode_context_before_the_content_pass() {
    let (extension, calls) = crate::recorder::Recorder::answering(&[crate::media::POST], "");
    hyscribe_model::hooks::scoped(&extension, || {
        filtered(
            &Plugin { library: "plain" },
            555,
            r#"[gallery ids="754" link="none"]"#,
        )
    });
    let calls = calls.lock().unwrap();
    let contexts: Vec<_> = calls
        .iter()
        .map(|(_, args)| args[3].as_bytes().unwrap())
        .collect();
    assert_eq!(contexts, [b"do_shortcode".as_slice(), b"the_content"]);
    assert_eq!(calls[0].1[0], Value::Array(vec![]));
}
