// SPDX-License-Identifier: AGPL-3.0-or-later

use std::cell::RefCell;

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value};
use hyscribe_testkit::unhex;

use crate::embed::{Handler, cache_key, embed_defaults, handler};
use crate::fixture::DefaultInstall;
use crate::outbound::{EmbedHosts, Get, Hooks, NOT_ALLOWED, Redirects, Response, Size, testing};
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The default install fetching from the test site, with post 1's meta
/// kept in memory as written, and post 1's content given.
pub(crate) struct Embeds {
    pub(crate) install: DefaultInstall,
    pub(crate) meta: RefCell<Vec<(u64, String, Vec<u8>)>>,
    pub(crate) content: Option<Vec<u8>>,
    pub(crate) fetches: bool,
    pub(crate) hooks: Box<dyn Hooks>,
    pub(crate) asked: RefCell<Vec<Vec<u8>>>,
    pub(crate) limits: RefCell<Vec<Option<usize>>>,
    pub(crate) allowed: EmbedHosts,
    /// Whether every fetch is stopped by a redirect off the list.
    pub(crate) away: bool,
    pub(crate) redirects: RefCell<Vec<Redirects>>,
    /// Whether the site keeps embeds a block fetched, in `cache`.
    pub(crate) cached: bool,
    /// A revision's ID and its parent's.
    pub(crate) revision: Option<(u64, u64)>,
    pub(crate) cache: crate::embed::OembedCache,
    /// Whether the request's time is up.
    pub(crate) late: bool,
    /// The theme's `$content_width`.
    pub(crate) content_width: i64,
}

impl Embeds {
    pub(crate) fn new() -> Embeds {
        Embeds {
            install: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            meta: RefCell::new(Vec::new()),
            content: None,
            fetches: true,
            hooks: Box::new(()),
            asked: RefCell::new(Vec::new()),
            limits: RefCell::new(Vec::new()),
            away: false,
            redirects: RefCell::new(Vec::new()),
            cached: false,
            revision: None,
            cache: Default::default(),
            late: false,
            content_width: 0,
            allowed: EmbedHosts {
                providers: true,
                hosts: vec![
                    b"pages.test".to_vec(),
                    b"nowhere.example".to_vec(),
                    b".mp3".to_vec(),
                ],
            },
        }
    }

    /// The meta as "key=value" lines, in the order written.
    fn rows(&self) -> String {
        self.meta
            .borrow()
            .iter()
            .map(|(_, key, value)| format!("{key}={}\n", String::from_utf8_lossy(value)))
            .collect()
    }
}

impl Site for Embeds {
    fn out_of_time(&self) -> bool {
        self.late
    }

    fn content_width(&self) -> i64 {
        self.content_width
    }

    fn oembed_cache(&self) -> Option<&crate::embed::OembedCache> {
        self.cached.then_some(&self.cache)
    }

    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.install.option(name)
    }

    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        if let Some((_, parent)) = self.revision.filter(|(revision, _)| *revision == id) {
            return Some(Post {
                id,
                parent,
                post_type: "revision".into(),
                ..Post::default()
            });
        }
        let mut post = self.install.post(id)?;
        if let Some(content) = self.content.clone().filter(|_| id == 1) {
            post.content = content;
        }
        Some(post)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.install.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        let meta = self.meta.borrow();
        let found = meta.iter().find(|(id, k, _)| *id == post_id && k == key);
        match found {
            Some((_, _, value)) => Some(value.clone()),
            None if key.starts_with("_oembed") => None,
            None => self.install.post_meta(post_id, key),
        }
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.install.query(query)
    }

    fn remote_get(&self, url: &[u8], args: &Get) -> Option<Result<Response, Vec<u8>>> {
        self.asked.borrow_mut().push(url.to_vec());
        self.limits.borrow_mut().push(args.limit);
        self.redirects.borrow_mut().push(args.redirects.clone());
        if self.away {
            return Some(Err(NOT_ALLOWED.to_vec()));
        }
        assert!(
            args.user_agent
                .starts_with(b"WordPress/7.2; http://127.0.0.1:8081")
        );
        self.fetches.then(|| testing::get(url, args.limit))
    }

    fn update_post_meta(&self, post_id: u64, key: &str, value: &[u8]) {
        let mut meta = self.meta.borrow_mut();
        match meta
            .iter_mut()
            .find(|(id, k, _)| *id == post_id && k == key)
        {
            Some((_, _, old)) => *old = value.to_vec(),
            None => meta.push((post_id, key.to_string(), value.to_vec())),
        }
    }

    fn hooks(&self) -> &dyn Hooks {
        self.hooks.as_ref()
    }

    fn embed_hosts(&self) -> &EmbedHosts {
        &self.allowed
    }
}

/// The golden script's plugin: the YouTube provider pointed at the test site.
#[derive(Debug)]
struct TestSite;

impl Hooks for TestSite {
    fn oembed_fetch_url(&self, provider: Vec<u8>, url: &[u8], args: Size) -> Vec<u8> {
        assert_eq!((args.width, args.height), (500, 750));
        assert!(url.starts_with(b"https://youtu.be/"));
        let text = String::from_utf8_lossy(&provider).into_owned();
        match text.strip_prefix("https://www.youtube.com/oembed?") {
            Some(query) => {
                format!("http://pages.test:8080/oembed/trusted.json?{query}").into_bytes()
            }
            None => provider,
        }
    }
}

/// `html` with the secret `wp_filter_oembed_result()` drew masked.
pub(crate) fn masked(html: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(html).into_owned();
    for marker in ["secret=", "data-secret=\"", "data-secret='"] {
        let mut at = 0;
        while let Some(found) = text.get(at..).and_then(|rest| rest.find(marker)) {
            let start = at + found + marker.len();
            let end = start + 10;
            if text
                .get(start..end)
                .is_some_and(|s| s.bytes().all(|b| b.is_ascii_alphanumeric()))
            {
                text.replace_range(start..end, "%secret%");
            }
            at = start;
        }
    }
    text
}

/// Every case of `reference/oembed/golden.sh`: the HTML, the meta written
/// (times as `%now%`) and whether `wp-embed` was enqueued.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/oembed.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let [name, content, html, meta, enqueued] = cells.as_slice() else {
            panic!("{line}");
        };
        let (content, html, meta) = (unhex(content), unhex(html), unhex(meta));
        let mut site = Embeds::new();
        let cached = name.starts_with("cached") || *name == "expired";
        if cached {
            for row in String::from_utf8_lossy(&meta).lines() {
                let (key, value) = row.split_once('=').unwrap();
                site.update_post_meta(1, key, value.as_bytes());
            }
        }
        if *name == "trusted" {
            site.hooks = Box::new(TestSite);
        }
        let request = Request {
            post: Some(1),
            now: 1_800_000_000,
            ..Request::default()
        };
        let content_mode = name.starts_with("content");
        if content_mode {
            site.content = Some(content.clone());
        }
        let mut renderer = Renderer::new(&theme, &site, &request);
        let ours = if content_mode {
            let post = site.post(1).unwrap();
            renderer.the_content(&post)
        } else {
            renderer.autoembed(&content)
        };
        let queued = renderer.assets.scripts.iter().any(|s| s == "wp-embed");
        let rows = site.rows().replace("=1800000000\n", "=%now%\n");
        let ours = (masked(&ours), masked(rows.as_bytes()), queued);
        let php = (
            String::from_utf8_lossy(&html).into_owned(),
            String::from_utf8_lossy(&meta).into_owned(),
            *enqueued == "1",
        );
        if ours != php {
            failures.push(format!("{name}\n  php:  {php:?}\n  ours: {ours:?}"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(golden.lines().count(), 35);
}

/// While fetches are off, an uncached URL stays and nothing is written,
/// where a cached one still shows.
#[test]
fn fetches_off_leave_urls() {
    let theme = twentytwentyfive();
    let mut site = Embeds::new();
    site.fetches = false;
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    // A page to discover, and a provider's URL, asked of nobody.
    for url in [
        &b"http://pages.test:8080/oembed/rich.html"[..],
        b"https://www.youtube.com/watch?v=x",
    ] {
        let ours = Renderer::new(&theme, &site, &request).autoembed(url);
        assert_eq!(ours, url);
    }
    assert!(site.meta.borrow().is_empty());
    assert_eq!(site.asked.borrow().len(), 2);
}

/// A host outside the list makes no request and writes no cache row; a
/// provider needs the providers on or its host listed.
#[test]
fn hosts_outside_the_list_are_not_fetched() {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let page = &b"http://pages.test:8080/oembed/rich.html"[..];
    let provider = &b"https://www.youtube.com/watch?v=x"[..];
    let cases = [
        // (providers, hosts, url, fetches)
        (true, &[][..], page, false),
        (true, &["Elsewhere.test"][..], page, false),
        (false, &["pages.test"][..], page, true),
        (true, &["pages.test"][..], page, true),
        (false, &[][..], provider, false),
        (false, &["other.test"][..], provider, false),
        (true, &[][..], provider, true),
        (false, &["www.youtube.com"][..], provider, true),
    ];
    for (providers, hosts, url, fetches) in cases {
        let mut site = Embeds::new();
        site.fetches = false;
        site.allowed = EmbedHosts {
            providers,
            hosts: hosts
                .iter()
                .map(|h| h.to_ascii_lowercase().into_bytes())
                .collect(),
        };
        let ours = Renderer::new(&theme, &site, &request).autoembed(url);
        assert_eq!(ours, url);
        let asked = site.asked.borrow().len();
        assert_eq!(asked > 0, fetches, "{providers} {hosts:?} {url:?}");
        assert!(site.meta.borrow().is_empty());
    }
}

/// A fetch stopped by a redirect off the list leaves the URL as it is and
/// writes no cache row, not even the failure's; the hosts redirects
/// may reach are the listed ones and, when allowed, the providers'.
#[test]
fn redirects_off_the_list_leave_urls_uncached() {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    for url in [
        &b"http://pages.test:8080/oembed/rich.html"[..],
        b"https://www.youtube.com/watch?v=x",
    ] {
        let mut site = Embeds::new();
        site.away = true;
        let ours = Renderer::new(&theme, &site, &request).autoembed(url);
        assert_eq!(ours, url);
        assert!(site.meta.borrow().is_empty());
        let seen = site.redirects.borrow();
        let Some(Redirects::Hosts(hosts)) = seen.first() else {
            panic!("embeds restrict redirects to hosts");
        };
        assert!(hosts.contains(&b"pages.test".to_vec()));
        assert!(hosts.contains(&b"www.youtube.com".to_vec()));
    }
    let mut site = Embeds::new();
    site.away = true;
    site.allowed.providers = false;
    Renderer::new(&theme, &site, &request).autoembed(b"http://pages.test:8080/x");
    let seen = site.redirects.borrow();
    assert_eq!(
        seen.first(),
        Some(&Redirects::Hosts(vec![
            b"pages.test".to_vec(),
            b"nowhere.example".to_vec(),
            b".mp3".to_vec(),
        ]))
    );
}

/// WordPress's endpoint for posts of X answers with a redirect to the host
/// the service moved to: that host is allowed for that endpoint, whatever
/// the list holds, and for no other.
#[test]
fn the_moved_endpoint_of_x_is_followed() {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let moved = b"publish.x.com".to_vec();
    for (url, listed, followed) in [
        ("https://twitter.com/WordPress/status/1", None, true),
        (
            "https://twitter.com/WordPress/status/1",
            Some("twitter.com"),
            true,
        ),
        ("https://www.youtube.com/watch?v=x", None, false),
    ] {
        let mut site = Embeds::new();
        site.fetches = false;
        if let Some(host) = listed {
            site.allowed = EmbedHosts {
                providers: false,
                hosts: vec![host.into()],
            };
        }
        Renderer::new(&theme, &site, &request).autoembed(url.as_bytes());
        let seen = site.redirects.borrow();
        let Some(Redirects::Hosts(hosts)) = seen.first() else {
            panic!("embeds restrict redirects to hosts");
        };
        assert_eq!(hosts.contains(&moved), followed, "{url} {listed:?}");
    }
}

/// A site that keeps embeds in memory asks once for a URL whose redirect
/// left the allowed hosts, for each size, on later views too; nothing is
/// written, and a fetch that was off is asked again.
#[test]
fn redirects_off_the_list_are_asked_for_once() {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let url = &b"http://pages.test:8080/oembed/rich.html"[..];
    let mut site = Embeds::new();
    site.cached = true;
    site.fetches = false;
    let view = |site: &Embeds, content: &[u8]| {
        let mut renderer = Renderer::new(&theme, site, &request);
        let out = renderer.embeds(content);
        (out, site.asked.borrow().len())
    };
    assert_eq!(view(&site, url), (url.to_vec(), 1));
    assert_eq!(view(&site, url), (url.to_vec(), 2));
    site.away = true;
    assert_eq!(view(&site, url), (url.to_vec(), 3));
    assert_eq!(view(&site, url), (url.to_vec(), 3));
    let sized = [&b"[embed width=\"300\"]"[..], url, b"[/embed]"].concat();
    assert_eq!(view(&site, &sized).1, 4);
    assert_eq!(view(&site, &sized).1, 4);
    assert!(site.meta.borrow().is_empty());
}

/// The setting's default is the providers; a site that names none allows
/// nothing.
#[test]
fn defaults_allow_the_providers_or_nothing() {
    let default = EmbedHosts::default();
    assert!(default.providers && default.hosts.is_empty());
    let site = DefaultInstall {
        home: b"http://127.0.0.1:8081".to_vec(),
    };
    let nowhere = EmbedHosts {
        providers: false,
        hosts: Vec::new(),
    };
    assert_eq!(*site.embed_hosts(), nowhere);
}

/// What is not ported fetches nothing: no post and the site's own host.
#[test]
fn unported_embeds_fetch_nothing() {
    let theme = twentytwentyfive();
    let site = Embeds::new();
    for (url, post) in [
        (&b"http://pages.test:8080/oembed/rich.html"[..], None),
        (b"http://127.0.0.1:8081/?p=1", Some(1)),
    ] {
        let request = Request {
            post,
            ..Request::default()
        };
        let ours = Renderer::new(&theme, &site, &request).autoembed(url);
        assert_eq!(ours, url);
    }
    assert!(site.asked.borrow().is_empty());
    assert!(site.meta.borrow().is_empty());
}

/// What autoembed's patterns leave alone, and the YouTube handler's IDs.
#[test]
fn leaves_urls_that_are_not_alone() {
    let theme = twentytwentyfive();
    let site = Embeds::new();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let link = "http://pages.test:8080/oembed/link.html";
    for content in [
        format!("{link} here"),
        "x http://a.test/ <p".to_string(),
        "x http://a.test/ <p class".to_string(),
        format!("<p>{link}"),
    ] {
        let ours = Renderer::new(&theme, &site, &request).autoembed(content.as_bytes());
        assert_eq!(ours, content.as_bytes());
    }
    assert_eq!(
        super::youtube_id(b"http://www.youtube.com/v/ID/x"),
        Some(&b"ID"[..])
    );
    assert_eq!(
        super::youtube_id(b"xhttp://wwwXyoutube.com/EMBED/a"),
        Some(&b"a"[..])
    );
    assert_eq!(super::youtube_id(b"https://youtube.com/embed/"), None);
    assert_eq!(super::youtube_id(b"http://www.youtube.com/watch"), None);
}

#[test]
fn finds_embedded_quotes_and_media() {
    for (html, quoted) in [
        (&b"<blockquote class=\"wp-embedded-content\">"[..], true),
        (b"<blockquote\twp-embedded-content>", true),
        (b"<blockquotex class=\"wp-embedded-content\">", false),
        (b"<blockquote>wp-embedded-content", false),
        (b"<blockquote class=\"x\">wp-embedded-content", false),
    ] {
        assert_eq!(super::embedded_quote(html), quoted, "{html:?}");
    }
    let theme = twentytwentyfive();
    let site = Embeds::new();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    // A media handler needs a name before its extension.
    for (url, asked) in [(&b"http://a.test/a.mp3"[..], 0), (b"http://.mp3", 1)] {
        Renderer::new(&theme, &site, &request).autoembed(url);
        assert_eq!(site.asked.borrow().len(), asked);
    }
}

/// `content` of the post `post` with its embeds.
fn embedded(site: &Embeds, post: Option<u64>, content: &str) -> String {
    let theme = twentytwentyfive();
    let request = Request {
        post,
        ..Request::default()
    };
    let html = Renderer::new(&theme, site, &request).embeds(content.as_bytes());
    String::from_utf8(html).unwrap()
}

/// `[embed]` gives the embed of its content or `src`, or a link to it; a
/// player for media, sized as asked; `[[embed]]` is escaped.
#[test]
fn the_embed_shortcode_embeds_or_links() {
    let mut site = Embeds::new();
    site.fetches = false;
    for (content, html) in [
        ("[embed][/embed]", ""),
        ("[embed src='' /]", ""),
        ("[[embed]x[/embed]]", "[embed]x[/embed]"),
        (
            "[embed]http://a.test/?a=1&amp;b=2[/embed]",
            "<a href=\"http://a.test/?a=1&#038;b=2\">http://a.test/?a=1&amp;b=2</a>",
        ),
        (
            "[embed]http://a.test/a.mp3[/embed]",
            "[audio src=\"http://a.test/a.mp3\" /]",
        ),
        (
            "[embed width=\"320\" height=\"200\" src=\"http://a.test/v.webm\" /]",
            "[video width=\"320\" height=\"200\"  src=\"http://a.test/v.webm\" /]",
        ),
        (
            "[embed width=\"320\"]http://a.test/v.mp4[/embed]",
            "[video  src=\"http://a.test/v.mp4\" /]",
        ),
        (
            "http://a.test/a.MP3",
            "[audio src=\"http://a.test/a.MP3\" /]",
        ),
    ] {
        assert_eq!(embedded(&site, Some(1), content), html, "{content}");
    }
    assert!(site.meta.borrow().is_empty());
}

/// Unnamed attributes follow the defaults in the cache's name, numbered
/// anew, as `array_merge()` numbers them.
#[test]
fn the_cache_is_named_after_the_url_and_its_attributes() {
    let key = |at| (Key::Int(at), Value::String(b"x".to_vec()));
    let url = b"http://a.test/";
    let (size, name) = super::cache_key(&Embeds::new(), url, &[key(4), key(9)]);
    assert_eq!((size.width, size.height), (500, 750));
    let args = "a:4:{s:5:\"width\";i:500;s:6:\"height\";i:750;i:0;s:1:\"x\";i:1;s:1:\"x\";}";
    let named = hyscribe_phpser::md5(&[url, args.as_bytes()].concat());
    assert_eq!(name, named);
    let wide = [(
        Key::String(b"width".to_vec()),
        Value::String(b"9px".to_vec()),
    )];
    assert_eq!(super::cache_key(&Embeds::new(), url, &wide).0.width, 9);
}

/// The site's own pages are not embedded unless PHP cached the embed, which
/// is told before a request is answered: alone on a line, in a paragraph
/// or in `[embed]`, but not inside text, escaped or as a media file.
#[test]
fn embeds_of_the_site_s_own_pages_are_told() {
    let own = "http://127.0.0.1:8081/?p=1&amp;a=b";
    let mut site = Embeds::new();
    let tells = |site: &Embeds, content: &str| super::embeds_own_site(site, 1, content.as_bytes());
    for (content, told) in [
        (own.to_string(), true),
        (format!("<p>{own}</p>"), true),
        (format!("x\n{own}\ny"), true),
        (format!("[embed]{own}[/embed]"), true),
        (format!("[embed width=\"9\" src=\"{own}\" /]"), true),
        (format!("[[embed]{own}[/embed]]"), false),
        (format!("see {own}"), false),
        (format!("<a title=\"\n{own}\n\">x</a>"), false),
        ("http://127.0.0.1:8081/a.mp3".into(), false),
        ("http://a.test/".into(), false),
        (String::new(), false),
    ] {
        assert_eq!(tells(&site, &content), told, "{content}");
    }
    // A cached embed of one is served, and an empty cache is none.
    let url = b"http://127.0.0.1:8081/?p=1&a=b";
    let key = format!("_oembed_{}", super::cache_key(&site, url, &[]).1);
    site.update_post_meta(1, &key, b"<b>one</b>");
    assert!(!tells(&site, own));
    assert_eq!(embedded(&site, Some(1), own), "<b>one</b>");
    site.update_post_meta(1, &key, b"");
    assert!(tells(&site, own));
    assert_eq!(embedded(&site, Some(1), own), own.replace("&amp;", "&"));
    // A site without a host has no pages of its own.
    site.install.home = Vec::new();
    assert!(!tells(&site, own));
}

/// `update_post_meta()` on a revision writes its parent's meta, whether the
/// embed was found or not.
#[test]
fn a_revision_s_embeds_are_cached_on_its_parent() {
    let mut site = Embeds::new();
    site.revision = Some((99, 7));
    let found = embedded(&site, Some(99), "http://pages.test:8080/oembed/rich.html");
    assert!(!found.starts_with("http"), "{found}");
    embedded(&site, Some(99), "http://nowhere.example/x");
    let meta = site.meta.borrow();
    assert_eq!(meta.len(), 3);
    assert!(meta.iter().all(|(id, _, _)| *id == 7));
}

/// A site that says nothing keeps no embeds.
#[test]
fn a_plain_site_keeps_no_embeds() {
    assert!(DefaultInstall { home: Vec::new() }.oembed_cache().is_none());
}

/// The handlers take an address of the web with a file's ending.
#[test]
fn handlers_take_web_addresses_alone() {
    assert!(matches!(
        handler(b"https://x.test/a.MP3"),
        Some(Handler::Audio)
    ));
    assert!(matches!(
        handler(b"http://x.test/a.mp4"),
        Some(Handler::Video)
    ));
    for url in [
        &b"ftp://x.test/a.mp3"[..],
        b"http://x",
        b"http://.mp3",
        b"http://x.test/a.",
        b"http://x.test/a.txt",
    ] {
        assert!(handler(url).is_none());
    }
}

/// `embed_defaults` is handed core's size and the URL, and its answer sets
/// the size the embed asks for and its cache's name; an answer that is no
/// array, or lacks a side, keeps core's.
#[test]
fn the_embed_defaults_filter_sets_the_size() {
    let int = |n: i64| Value::Int(n);
    let sized = |w, h| {
        Value::Array(vec![
            (Key::String(b"width".to_vec()), int(w)),
            (Key::String(b"height".to_vec()), int(h)),
        ])
    };
    let url = &b"https://a.test/x"[..];
    let site = Embeds::new();
    let plain = cache_key(&site, url, &[]);
    assert_eq!((plain.0.width, plain.0.height), (500, 750));
    let answers = [("embed_defaults", sized(300, 200))];
    let (changed, fired) =
        hyscribe_testkit::hooks::recorded(&answers, || cache_key(&site, url, &[]));
    assert_eq!((changed.0.width, changed.0.height), (300, 200));
    assert_ne!(changed.1, plain.1);
    assert_eq!(fired[0].0, "embed_defaults");
    assert_eq!(fired[0].1, sized(500, 750));
    assert_eq!(fired[0].2, vec![Value::String(url.to_vec())]);
    // A size the shortcode names wins over the filter's.
    let named = [(Key::String(b"width".to_vec()), int(640))];
    let (merged, _) = hyscribe_testkit::hooks::recorded(&answers, || cache_key(&site, url, &named));
    assert_eq!((merged.0.width, merged.0.height), (640, 200));
    for answer in [Value::String(b"x".to_vec()), Value::Array(Vec::new())] {
        let (kept, _) = hyscribe_testkit::hooks::recorded(&[("embed_defaults", answer)], || {
            embed_defaults(&site, url)
        });
        assert_eq!((kept.width, kept.height), (500, 750));
    }
}

/// The patterns find a URL as PCRE does wherever a match before it ended.
#[test]
fn urls_are_found_between_matches() {
    let found = |text: &str, matcher| {
        let mut urls = Vec::new();
        let out = super::each(text.as_bytes(), matcher, &mut |url| {
            urls.push(String::from_utf8(url.to_vec()).unwrap());
            b"[]".to_vec()
        });
        (urls.join(" "), String::from_utf8(out).unwrap())
    };
    let all = |urls: &str, out: &str| (urls.to_string(), out.to_string());
    let line = |text: &str| found(text, super::alone);
    assert_eq!(line("http://a"), all("http://a", "[]"));
    assert_eq!(line(" \t http://a \n x"), all("http://a", " \t [] \n x"));
    assert_eq!(
        line("http://a\nhttps://b\n"),
        all("http://a https://b", "[]\n[]\n")
    );
    assert_eq!(line("x http://a"), all("", "x http://a"));
    assert_eq!(line("x\n \n http://a"), all("http://a", "x\n \n []"));
    assert_eq!(line("http://a http://b"), all("", "http://a http://b"));
    assert_eq!(line("xhttp://a"), all("", "xhttp://a"));
    assert_eq!(line("http://\nhttp://a"), all("http://a", "http://\n[]"));
    let text = |text: &str| found(text, super::paragraph);
    for open in ["<p>", "<P>", "<p >", "<p a> \n", "<b <p a>", "<p <b>"] {
        let content = format!("{open}http://a </P>x");
        let (urls, out) = text(&content);
        assert_eq!(
            (urls.as_str(), out),
            ("http://a", format!("{open}[] </P>x"))
        );
    }
    for none in [
        "<pre>http://a</p>",
        "p>http://a</p>",
        ">http://a</p>",
        "<p>x</p>>http://a</p>",
        "<p>x>http://a</p>",
        "<p http://a</p>",
        "<p>http://a",
        "<p>http://a x</p>",
        "<p>http://</p>",
        "http://a</p>",
    ] {
        assert_eq!(text(none), all("", none));
    }
    let two = "<p>http://a</p><p>http://b</p>";
    assert_eq!(text(two), all("http://a http://b", "<p>[]</p><p>[]</p>"));
}

/// What an author's post can repeat costs linear time to look through.
#[test]
fn hostile_content_is_searched_for_urls_in_linear_time() {
    let many = 300_000;
    for part in [
        " ",
        "\n",
        "<p ",
        "\nhttp://",
        "http://",
        "<p>http://a ",
        "http://a\nx",
    ] {
        let text = part.repeat(many);
        for matcher in [super::alone, super::paragraph] {
            let out = super::each(text.as_bytes(), matcher, &mut |url| url.to_vec());
            assert!(out == text.as_bytes(), "{part:?}");
        }
    }
    assert_eq!(
        super::youtube_id("http://youtube.com/".repeat(many).as_bytes()),
        None
    );
    for part in ["<blockquote ", "x", "<blockquote"] {
        assert!(
            !super::embedded_quote(part.repeat(many).as_bytes()),
            "{part}"
        );
    }
    let quote = "<blockquote <blockquote ><blockquote><blockquote wp-embedded-content";
    assert!(super::embedded_quote(quote.as_bytes()));
    let named: Vec<_> = (0..many)
        .map(|n| (Key::String(format!("a{n}").into_bytes()), Value::Int(1)))
        .collect();
    assert_eq!(cache_key(&Embeds::new(), b"u", &named).0.width, 500);
}

/// A page nobody waits for any more asks no provider and renders no block.
#[test]
fn nothing_is_fetched_or_rendered_past_the_request_s_time() {
    let theme = twentytwentyfive();
    let request = Request {
        post: Some(1),
        ..Request::default()
    };
    let url = b"http://pages.test:8080/oembed/rich.html";
    for late in [false, true] {
        let site = Embeds {
            late,
            ..Embeds::new()
        };
        let mut renderer = Renderer::new(&theme, &site, &request);
        assert_eq!(renderer.autoembed(url) == url, late);
        assert_eq!(site.asked.borrow().is_empty(), late);
        assert_eq!(site.meta.borrow().is_empty(), late);
        let block = b"<!-- wp:paragraph --><p>x</p><!-- /wp:paragraph -->";
        assert_eq!(renderer.render(block).is_empty(), late);
        let image = b"<iframe src=\"https://a.test/\" width=\"600\" height=\"400\"></iframe>";
        let filtered = crate::content_tags::filter(&site, image, false);
        assert_eq!(filtered == image, late);
    }
}

/// A paragraph embeds the URL it holds alone, and needs one.
#[test]
fn a_paragraph_holds_a_whole_url() {
    let found = |text: &str, lead| super::paragraph(text.as_bytes(), 0, lead);
    assert_eq!(found("<p>https://a.test</p>", 3), Some((17, 21)));
    assert_eq!(found("<p>https://</p>", 3), None);
    assert_eq!(found("https://a.test</p>", 0), None);
    // The search goes on at the URL itself, past its paragraph's tag.
    assert_eq!(super::paragraph(b"<p>https://a.test</p>", 3, 3), None);
}

/// `wp_embed_defaults()` takes the theme's `$content_width` for the width and
/// one and a half times it, at most 1000, for the height; 0 is none.
#[test]
fn the_content_width_sets_the_defaults() {
    let sized = |content_width| {
        let site = Embeds {
            content_width,
            ..Embeds::new()
        };
        let size = embed_defaults(&site, b"http://a.test/");
        (size.width, size.height)
    };
    assert_eq!(sized(0), (500, 750));
    assert_eq!(sized(640), (640, 960));
    assert_eq!(sized(641), (641, 962));
    assert_eq!(sized(900), (900, 1000));
    assert_eq!(sized(-5), (-5, -7));
    assert_eq!(sized(-6), (-6, -9));
}
