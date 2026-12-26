// SPDX-License-Identifier: AGPL-3.0-or-later

use std::cell::RefCell;

use hyscribe_model::{Post, PostQuery, Term};
use hyscribe_phpser::{Key, Value, decode, encode};
use hyscribe_testkit::unhex;

use crate::fixture::DefaultInstall;
use crate::outbound::{Fetches, Get, Hooks, NOT_ALLOWED, Redirects, Response, testing};
use crate::site::{Request, Site};
use crate::template::Renderer;
use crate::theme::twentytwentyfive;

/// The test clock.
const NOW: i64 = 1_800_000_000;

/// The default install with its options in memory, written as
/// `set_site_transient()` and `delete_site_transient()` write them, and
/// fetching from the test site, the one allowed host.
pub(crate) struct Feeds {
    install: DefaultInstall,
    pub(crate) options: RefCell<Vec<(String, Vec<u8>)>>,
    pub(crate) hosts: Vec<Vec<u8>>,
    pub(crate) fetches: bool,
    /// The error every fetch fails with, if any.
    pub(crate) error: Option<&'static [u8]>,
    /// What every fetch answers instead of the test site, if anything.
    pub(crate) body: Option<Vec<u8>>,
    pub(crate) hooks: Box<dyn Hooks>,
    /// Whether the viewer manages options, and the theme supports HTML5
    /// navigation widgets.
    pub(crate) manager: bool,
    pub(crate) html5: bool,
    /// How many fetches it was asked for.
    pub(crate) asked: std::cell::Cell<usize>,
    pub(crate) fetched: Fetches,
}

impl Feeds {
    pub(crate) fn new() -> Feeds {
        Feeds {
            install: DefaultInstall {
                home: b"http://127.0.0.1:8081".to_vec(),
            },
            options: RefCell::new(Vec::new()),
            hosts: vec![b"pages.test".to_vec()],
            fetches: true,
            error: None,
            body: None,
            hooks: Box::new(()),
            manager: false,
            html5: false,
            asked: std::cell::Cell::new(0),
            fetched: Fetches::default(),
        }
    }

    fn set(&self, name: &str, value: &[u8]) {
        let mut options = self.options.borrow_mut();
        match options.iter_mut().find(|(n, _)| n == name) {
            Some((_, old)) => *old = value.to_vec(),
            None => options.push((name.to_string(), value.to_vec())),
        }
    }

    fn delete(&self, name: &str) {
        self.options.borrow_mut().retain(|(n, _)| n != name);
    }
}

impl Site for Feeds {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let options = self.options.borrow();
        match options.iter().find(|(n, _)| n == name) {
            Some((_, value)) => Some(value.clone()),
            None => self.install.option(name),
        }
    }

    fn home_url(&self) -> Vec<u8> {
        self.install.home_url()
    }

    fn post(&self, id: u64) -> Option<Post> {
        self.install.post(id)
    }

    fn post_terms(&self, post_id: u64, taxonomy: &str) -> Vec<Term> {
        self.install.post_terms(post_id, taxonomy)
    }

    fn post_meta(&self, post_id: u64, key: &str) -> Option<Vec<u8>> {
        self.install.post_meta(post_id, key)
    }

    fn query(&self, query: &PostQuery) -> Vec<Post> {
        self.install.query(query)
    }

    fn fetches(&self) -> Option<&Fetches> {
        Some(&self.fetched)
    }

    fn remote_get(&self, url: &[u8], args: &Get) -> Option<Result<Response, Vec<u8>>> {
        self.asked.set(self.asked.get() + 1);
        assert_eq!(args.timeout, 10);
        assert_eq!(args.redirects, Redirects::Feeds);
        if let Some(error) = self.error {
            return Some(Err(error.to_vec()));
        }
        if let Some(body) = &self.body {
            return Some(Ok(Response {
                status: 200,
                headers: vec![("content-type".into(), b"application/rss+xml".to_vec())],
                body: body.clone(),
            }));
        }
        self.fetches.then(|| testing::get(url, args.limit))
    }

    fn feed_allowed(&self, host: &[u8]) -> bool {
        self.hosts.iter().any(|allowed| allowed == host)
    }

    fn set_site_transient(&self, name: &str, value: &[u8], expiration: i64) {
        let (option, timeout) = (
            format!("_site_transient_{name}"),
            format!("_site_transient_timeout_{name}"),
        );
        let expires = (NOW + expiration).to_string();
        self.set(&timeout, expires.as_bytes());
        // As `hyscribe-write` stores it: an integer as its digits.
        match decode(value) {
            Ok(Value::Int(int)) => self.set(&option, int.to_string().as_bytes()),
            _ => self.set(&option, value),
        }
    }

    fn delete_site_transient(&self, name: &str) {
        self.delete(&format!("_site_transient_{name}"));
        self.delete(&format!("_site_transient_timeout_{name}"));
    }

    fn hooks(&self) -> &dyn Hooks {
        self.hooks.as_ref()
    }

    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        Some(hyscribe_phpser::hash_hmac_md5(data, b"test-salt"))
    }

    fn can_manage_options(&self) -> bool {
        self.manager
    }

    fn html5_supports(&self, kind: &str) -> bool {
        self.html5 && kind == "navigation-widgets"
    }
}

/// A cached feed with its times and headers as the golden script masks
/// them, or the times put back for `NOW` when `seed`.
fn mask(value: &[u8], seed: bool) -> Vec<u8> {
    let text = String::from_utf8_lossy(value);
    if let Ok(time) = text.parse::<i64>() {
        return match ((time - NOW).abs() < 50_000, seed) {
            (true, false) => b"%t%".to_vec(),
            _ => value.to_vec(),
        };
    }
    if text == "%t%" && seed {
        return (NOW + 43_200).to_string().into_bytes();
    }
    let Ok(Value::Array(entries)) = decode(value) else {
        return value.to_vec();
    };
    let entries = entries
        .into_iter()
        .map(|(key, value)| {
            let name = key.to_php_string();
            let value = match (name.as_slice(), &value) {
                (b"headers", _) => Value::Array(Vec::new()),
                (b"cache_expiration_time" | b"__cache_expiration_time", Value::Int(t))
                    if *t > 1 && !seed =>
                {
                    Value::Int(0)
                }
                (b"cache_expiration_time" | b"__cache_expiration_time", Value::Int(0)) if seed => {
                    Value::Int(NOW + 43_200)
                }
                _ => value,
            };
            (key, value)
        })
        .collect::<Vec<(Key, Value)>>();
    encode(&Value::Array(entries))
}

/// "name=value" lines, masked.
fn rows(options: &[(String, Vec<u8>)]) -> String {
    options
        .iter()
        .map(|(name, value)| format!("{name}={}\n", String::from_utf8_lossy(&mask(value, false))))
        .collect()
}

/// Every case of `reference/rss/golden.sh`: the block and the cache.
#[test]
fn matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/rss.tsv");
    let mut failures = Vec::new();
    for line in golden.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let [name, markup, html, after, before] = cells.as_slice() else {
            panic!("{line}");
        };
        let site = Feeds::new();
        // The rows a case starts from, its times put back for the clock.
        let setup = String::from_utf8_lossy(&unhex(before)).into_owned();
        for row in setup.lines() {
            let (option, value) = row.split_once('=').unwrap();
            site.set(option, &mask(&unhex(value), true));
        }
        let request = Request {
            now: NOW,
            ..Request::default()
        };
        let ours = Renderer::new(&theme, &site, &request).render(&unhex(markup));
        let after = String::from_utf8_lossy(&unhex(after)).into_owned();
        let php: String = after
            .lines()
            .map(|row| {
                let (option, value) = row.split_once('=').unwrap();
                format!(
                    "{option}={}\n",
                    String::from_utf8_lossy(&mask(&unhex(value), false))
                )
            })
            .collect();
        let ours = (
            String::from_utf8_lossy(&ours).into_owned(),
            rows(&site.options.borrow()),
        );
        let php = (String::from_utf8_lossy(&unhex(html)).into_owned(), php);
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
    assert_eq!(golden.lines().count(), 23);
}

/// The callbacks of `reference/rss-widget/golden.php`'s flags, as an
/// extension attaches them.
struct Flagged(Vec<String>);

impl hyscribe_model::hooks::Dispatch for Flagged {
    fn attached(&self, hook: &str) -> bool {
        match hook {
            "rss_widget_feed_link" => ["mark", "bare"].iter().any(|flag| self.has(flag)),
            "navigation_widgets_format" => self.has("xhtml"),
            "wp_lazy_loading_enabled" => self.has("lazy-off"),
            _ => false,
        }
    }

    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        match (hook, value) {
            ("rss_widget_feed_link", _) if self.has("bare") => Value::String(Vec::new()),
            ("rss_widget_feed_link", Value::String(link)) => {
                let Some(Value::Array(instance)) = args.first() else {
                    panic!("the instance comes second");
                };
                let mark = format!("<!--feed-link:{}-->", instance.len());
                Value::String([&link[..], mark.as_bytes()].concat())
            }
            ("navigation_widgets_format", _) => Value::String(b"xhtml".to_vec()),
            (_, _) => Value::Bool(false),
        }
    }

    fn action(&self, _: &str, _: &[Value]) {}
}

impl Flagged {
    fn has(&self, flag: &str) -> bool {
        self.0.iter().any(|set| set == flag)
    }
}

/// Every case of `reference/rss-widget/golden.sh`: the widget in a legacy
/// widget block, over the same cache and fetches as the RSS block.
#[test]
fn widget_matches_php() {
    let theme = twentytwentyfive();
    let golden = include_str!("../../tests/golden/rss-widget.tsv");
    let mut site = Feeds::new();
    site.set("siteurl", b"http://127.0.0.1:8081");
    let mut failures = Vec::new();
    let mut cases = 0;
    for line in golden.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        let [kind, name, rest @ ..] = cells.as_slice() else {
            panic!("{line}");
        };
        if *kind == "option" {
            site.set(name, &unhex(rest[0]));
            continue;
        }
        let [role, flags, markup, html] = rest else {
            panic!("{line}");
        };
        let flags: Vec<String> = flags.split(',').map(str::to_string).collect();
        let keep = flags.iter().any(|flag| flag == "keep");
        if !keep {
            site.options
                .borrow_mut()
                .retain(|(name, _)| !name.starts_with("_site_transient"));
        }
        // A cached feed must not be fetched again.
        site.fetches = !keep;
        site.manager = *role == "admin";
        site.html5 = flags.iter().any(|flag| flag == "html5");
        let request = Request {
            now: NOW,
            ..Request::default()
        };
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
            std::sync::Arc::new(Flagged(flags));
        let ours = hyscribe_model::hooks::scoped(&dispatch, || {
            Renderer::new(&theme, &site, &request).render(&unhex(markup))
        });
        let (ours, php) = (
            String::from_utf8_lossy(&ours).into_owned(),
            String::from_utf8_lossy(&unhex(html)).into_owned(),
        );
        if ours != php {
            failures.push(format!("{name}\n  php:  {php:?}\n  ours: {ours:?}"));
        }
        cases += 1;
    }
    assert!(
        failures.is_empty(),
        "{} differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(cases, 46);
}

/// A site with nothing but what every site must give.
struct Bare;

impl Site for Bare {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn home_url(&self) -> Vec<u8> {
        Vec::new()
    }

    fn post(&self, _: u64) -> Option<Post> {
        None
    }

    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }

    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }

    fn query(&self, _: &PostQuery) -> Vec<Post> {
        Vec::new()
    }
}

/// Sites fetch, write and filter nothing unless they say so.
#[test]
fn sites_fetch_and_write_nothing_by_default() {
    let site = Bare;
    assert!(
        site.remote_get(b"http://a.test/", &Get::new(&site))
            .is_none()
    );
    assert!(!site.feed_allowed(b"a.test"));
    site.update_post_meta(1, "k", b"v");
    site.set_site_transient("t", b"v", 1);
    site.delete_site_transient("t");
    let hooks = site.hooks();
    let size = crate::outbound::Size {
        width: 1,
        height: 2,
    };
    assert_eq!(hooks.oembed_fetch_url(b"p".to_vec(), b"u", size), b"p");
    assert_eq!(hooks.oembed_result(None, b"u", size), None);
    assert_eq!(hooks.embed_oembed_html(b"h".to_vec(), b"u", size, 1), b"h");
    assert_eq!(hooks.wp_feed_cache_transient_lifetime(5, b"u"), 5);
}

/// A transient as `get_site_transient()` reads it: a plain value as is,
/// one that does not unserialize as nothing.
#[test]
fn reads_plain_and_broken_transients() {
    let site = Feeds::new();
    site.set("_site_transient_plain", b"text");
    site.set("_site_transient_broken", b"a:1:{x}");
    let read = |name| crate::outbound::get_site_transient(&site, name, NOW);
    assert_eq!(read("plain"), Some(Value::String(b"text".to_vec())));
    assert_eq!(read("broken"), None);
}

/// The feed's host must be allowed, fetches on, and the fetch made; a
/// feed that is not UTF-8 reads as ISO-8859-1, SimplePie's last try.
#[test]
fn unreachable_feeds_render_as_php_renders_them() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let block = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/rss2.xml"} /-->"#;
    let unreachable = "<strong>RSS Error:</strong> WP HTTP Error: A valid URL was not provided.";
    let mut off = Feeds::new();
    off.fetches = false;
    let mut elsewhere = Feeds::new();
    elsewhere.hosts = vec![b"other.test".to_vec()];
    for site in [off, elsewhere] {
        let html = Renderer::new(&theme, &site, &request).render(block);
        assert!(String::from_utf8_lossy(&html).contains(unreachable));
        assert!(site.options.borrow().is_empty());
    }
    // A redirect off the list ends as an unreachable feed, nothing cached.
    let mut away = Feeds::new();
    away.error = Some(NOT_ALLOWED);
    let html = Renderer::new(&theme, &away, &request).render(block);
    assert!(String::from_utf8_lossy(&html).contains(unreachable));
    assert!(away.options.borrow().is_empty());
    // Any other failure keeps its own words.
    let mut slow = Feeds::new();
    slow.error = Some(b"cURL error 28: Operation timed out");
    let html = Renderer::new(&theme, &slow, &request).render(block);
    let html = String::from_utf8_lossy(&html);
    assert!(html.contains("WP HTTP Error: cURL error 28: Operation timed out"));
    let mut refused = Feeds::new();
    refused.hosts = vec![b"nowhere.test".to_vec()];
    let block = br#"<!-- wp:rss {"feedURL":"http://nowhere.test/feed"} /-->"#;
    let html = Renderer::new(&theme, &refused, &request).render(block);
    assert!(String::from_utf8_lossy(&html).contains(unreachable));
    let latin = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/latin.xml"} /-->"#;
    let html = Renderer::new(&theme, &Feeds::new(), &request).render(latin);
    assert!(String::from_utf8_lossy(&html).contains("Caf\u{e9}"));
}

/// A feed that failed, however it did, is asked for once in a page, and each
/// of its blocks says the same.
#[test]
fn a_failed_feed_is_asked_for_once() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let block = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/"} /-->"#;
    let other = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/other/"} /-->"#;
    let mut slow = Feeds::new();
    slow.error = Some(b"cURL error 28: Operation timed out");
    let mut broken = Feeds::new();
    broken.body = Some(b"<rss><channel>".to_vec());
    for (site, says) in [(slow, "cURL error 28"), (broken, "is invalid XML")] {
        let mut page = Renderer::new(&theme, &site, &request);
        let first = page.render(block);
        assert!(String::from_utf8_lossy(&first).contains(says));
        assert_eq!(page.render(block), first);
        assert_eq!(site.asked.get(), 1, "{says}");
        page.render(other);
        assert_eq!(site.asked.get(), 2, "{says}");
    }
}

#[test]
fn sniffs_feeds_as_the_locator_does() {
    for (kind, body, feed) in [
        (&b"application/atom+xml; charset=utf-8"[..], &b""[..], true),
        (b"text/xml", b"", true),
        (b"image/svg+xml", b"<rss", false),
        (
            b"text/html",
            b"\xEF\xBB\xBF <!-- c --> <!DOCTYPE x> <?xml ?>\n<rdf:RDF",
            true,
        ),
        (b"text/html", b"<feed", true),
        (b"text/html", b"<html><rss>", false),
        (b"text/html", b"text", false),
        (b"text/html", b"<!-- open", false),
        (b"text/html", b"<!x", false),
        (b"text/html", b"<?x", false),
        (b"", b" ", false),
    ] {
        assert_eq!(super::is_feed(kind, body), feed, "{kind:?} {body:?}");
    }
}

/// The site's offset shifts the dates shown, as `date_i18n()` does.
#[test]
fn shows_dates_in_the_site_offset() {
    let theme = twentytwentyfive();
    let site = Feeds::new();
    site.set("gmt_offset", b"2");
    let block = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/rss2.xml","displayDate":true,"itemsToShow":3} /-->"#;
    let html = Renderer::new(&theme, &site, &Request::default()).render(block);
    let html = String::from_utf8_lossy(&html);
    assert!(
        html.contains("<time datetime=\"2026-11-03T12:20:30+02:00\""),
        "{html}"
    );
}

/// A cache written by the feed locator is not read; the times written
/// are the clock's, a lifetime ahead; a timeout at the clock still holds.
#[test]
fn keeps_feed_caches_as_simplepie_does() {
    let theme = twentytwentyfive();
    let site = Feeds::new();
    let request = Request {
        now: NOW,
        ..Request::default()
    };
    let rss2 = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/rss2.xml"} /-->"#;
    Renderer::new(&theme, &site, &request).render(rss2);
    let name = hyscribe_phpser::md5(b"http://pages.test:8080/feed/rss2.xml");
    let stored = site
        .option(&format!("_site_transient_feed_{name}"))
        .unwrap();
    let Ok(Value::Array(mut entries)) = decode(&stored) else {
        panic!("not cached");
    };
    let time =
        |key: &str| super::simplepie::at(&Value::Array(entries.clone()), key.as_bytes()).cloned();
    assert_eq!(
        time("cache_expiration_time"),
        Some(Value::Int(NOW + 43_200))
    );
    assert_eq!(
        time("__cache_expiration_time"),
        Some(Value::Int(NOW + 43_200))
    );
    entries.push((Key::String(b"url".to_vec()), Value::String(b"x".to_vec())));
    let gone = hyscribe_phpser::md5(b"http://pages.test:8080/feed/gone");
    site.set(
        &format!("_site_transient_feed_{gone}"),
        &encode(&Value::Array(entries)),
    );
    let block = br#"<!-- wp:rss {"feedURL":"http://pages.test:8080/feed/gone"} /-->"#;
    let html = Renderer::new(&theme, &site, &request).render(block);
    assert!(String::from_utf8_lossy(&html).contains("unsupported status code"));
    site.set("_site_transient_timeout_held", NOW.to_string().as_bytes());
    site.set("_site_transient_held", b"kept");
    let held = crate::outbound::get_site_transient(&site, "held", NOW);
    assert_eq!(held, Some(Value::String(b"kept".to_vec())));
}

/// The link an RSS widget keeps of a feed is PHP's
/// (`reference/widgets/update-golden.php`); a feed with no web link or none
/// fetched has no link, a host not allowed the error PHP gives.
#[test]
fn a_feed_s_link_is_php_s() {
    let golden = include_str!("../../../hyscribe-rest/tests/golden/widget-update.tsv");
    let cases = include_str!("../../../../reference/widgets/update.list");
    let feed = |link: &str| {
        let body = format!(
            "<?xml version=\"1.0\"?><rss version=\"2.0\"><channel><title>Feed</title><link>{link}</link><item><title>One</title></item></channel></rss>"
        );
        let mut site = Feeds::new();
        site.body = Some(body.into_bytes());
        super::feed_link(&site, b"http://pages.test/feed", NOW)
    };
    let mut compared = 0;
    for (number, case) in (1..).zip(cases.lines()) {
        let Some(link) = case.strip_prefix("link\t") else {
            continue;
        };
        compared += 1;
        let php = golden
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{number}\t")));
        assert_eq!(feed(link), Ok(unhex(php.unwrap())), "{link}");
    }
    assert_eq!(compared, 3);
    assert_eq!(feed("mailto:x@pages.test"), Ok(Vec::new()));
    let site = Feeds::new();
    assert_eq!(super::feed_link(&site, b"", NOW), Ok(Vec::new()));
    let refused = super::feed_link(&site, b"http://other.test/", NOW);
    assert_eq!(refused, Err(super::UNREACHABLE.to_vec()));
}

/// A visitor manages no options and no embedded theme has html5 support of
/// a kind, as a site that answers nothing has it.
#[test]
fn a_plain_site_manages_nothing_and_supports_no_html5_kind() {
    let site = DefaultInstall { home: Vec::new() };
    assert!(!site.can_manage_options());
    assert!(!site.html5_supports("navigation-widgets"));
}

#[test]
fn the_link_text_starts_at_its_first_http() {
    assert_eq!(super::from_http(b"a HTTP://x"), b"HTTP://x");
    assert_eq!(super::from_http(b"ab0"), b"0");
    assert_eq!(super::from_http(b"ab1"), b"");
    assert_eq!(super::from_http(b""), b"");
}

#[test]
fn a_rendering_expands_the_shortcodes_of_core() {
    let theme = twentytwentyfive();
    let site = DefaultInstall { home: Vec::new() };
    let request = Request::default();
    let mut rendering = crate::rest::Rendering::new(&theme, &site, &request);
    assert_eq!(
        rendering.do_shortcode(
            b"a [[caption]] b [none]",
            crate::rest::ShortcodeBounds {
                room: 1 << 20,
                until: std::time::Instant::now() + std::time::Duration::from_mins(1),
            }
        ),
        Ok(b"a [caption] b [none]".to_vec())
    );
}

/// A feed without a title is named by its description, and one without
/// either as unknown.
#[test]
fn a_feed_without_a_title_is_named_by_its_description() {
    let theme = twentytwentyfive();
    let request = Request::default();
    let named = |channel: &str| {
        let mut site = Feeds::new();
        site.set("siteurl", b"http://127.0.0.1:8081");
        site.body = Some(
            format!("<?xml version=\"1.0\"?><rss version=\"2.0\"><channel>{channel}<item><title>One</title></item></channel></rss>")
                .into_bytes(),
        );
        let stored = "a:2:{i:2;a:1:{s:3:\"url\";s:22:\"http://pages.test/feed\";}s:12:\"_multiwidget\";i:1;}";
        site.set("widget_rss", stored.as_bytes());
        let args = crate::widgets::Args {
            before_title: b"<h2>".to_vec(),
            after_title: b"</h2>".to_vec(),
            ..Default::default()
        };
        let mut renderer = Renderer::new(&theme, &site, &request);
        match renderer.sidebar_widget(b"rss-2", &args) {
            crate::widgets::Placed::Shown(html) => String::from_utf8(html).unwrap(),
            _ => panic!("not shown"),
        }
    };
    let described = named("<description>All the news</description>");
    assert!(described.contains(">All the news</a></h2>"), "{described}");
    let unknown = named("");
    assert!(unknown.contains("Unknown Feed"), "{unknown}");
}
