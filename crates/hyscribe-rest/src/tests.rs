// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers in `tests/golden/rest.tsv`, and for the content
//! routes in `content.tsv` and `content-ttd.tsv`, replayed for a visitor
//! and each role, with `%nonce%` as each user's nonce.

use hyscribe_auth::caps::{CapPost, CapabilityData, User as Capabilities};
use hyscribe_phpser::parse_str;
use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use crate::response::paginate;

use super::*;

mod abilities;
mod batch;
pub(crate) mod content;
mod embed;
mod entities;
mod global_post;
mod icons;
mod index;
mod media;
mod meta_rights;
mod oembed;
mod own_types;
mod packages;
mod pagination;
mod people;
mod plugins;
mod posts;
mod previews;
mod search;
pub(crate) mod site;
mod unknown_route;
mod view_config;
mod widgets;
mod writes;

use content::Content;

const SITE: &str = "http://127.0.0.1:8081";

/// The oracle over `content` and its fixture, under plain or pretty
/// permalinks, with the public users endpoint and the Trash on or off, and
/// with or without the salts `wp_hash()` signs with.
pub(crate) struct Oracle {
    embedded_child: bool,
    content: &'static Content,
    fixture: site::Fixture,
    public_users: bool,
    trash: bool,
    /// The cookie's user is another person switched to them.
    switched: bool,
    salts: bool,
    /// The active extensions' routes, if any.
    plugins: Option<&'static dyn Plugins>,
    /// The active extensions' post types and taxonomies, if any.
    registered: Vec<Registered>,
    /// The post meta keys they registered.
    metas: Vec<crate::RegisteredMeta>,
    /// The user meta keys they registered.
    user_metas: Vec<crate::RegisteredMeta>,
    /// Their block styles, and whether those replace the theme's.
    block_styles: (bool, Vec<(String, Value)>),
    /// The theme package it serves, if any.
    package: Option<&'static packages::Served>,
    /// The theme's sidebars, and what `retrieve_widgets()` leaves in them.
    sidebars: Vec<Sidebar>,
    retrieved: Option<Vec<(Key, Value)>>,
    /// How many times the registrations were read.
    registered_reads: std::sync::atomic::AtomicUsize,
}

impl Oracle {
    pub(crate) fn over(content: &'static Content, pretty: bool) -> Oracle {
        Oracle {
            content,
            fixture: content.reads.map_or(
                site::Fixture {
                    ttd: content.ttd,
                    pretty,
                    extra: false,
                    state: None,
                },
                |fixtures| fixtures[usize::from(pretty)],
            ),
            public_users: true,
            trash: true,
            switched: false,
            salts: true,
            plugins: None,
            registered: Vec::new(),
            metas: Vec::new(),
            user_metas: Vec::new(),
            block_styles: Default::default(),
            package: None,
            embedded_child: false,
            sidebars: Vec::new(),
            retrieved: None,
            registered_reads: Default::default(),
        }
    }
}

const ROLES: [(&str, u64); 5] = [
    ("administrator", 1),
    ("editor", 701),
    ("author", 702),
    ("contributor", 703),
    ("subscriber", 704),
];

/// What `run` gives in a request of `site`'s extensions, whose types its
/// capability checks read from the request as the host's do.
fn within<R>(site: &dyn Site, run: impl FnOnce() -> R) -> R {
    let (mut types, mut taxonomies) = (Vec::new(), Vec::new());
    for item in site.registered() {
        match item {
            Registered::PostType { name, args } => types.push((name, args)),
            Registered::Taxonomy {
                name,
                object_types,
                args,
            } => taxonomies.push(hyscribe_model::hooks::RegisteredTaxonomy {
                name,
                object_types,
                args,
            }),
        }
    }
    if types.is_empty() && taxonomies.is_empty() {
        return run();
    }
    hyscribe_model::hooks::scoped(&hyscribe_testkit::hooks::registered(types, taxonomies), run)
}

fn serve(site: &dyn Site, request: &Request) -> Served {
    within(site, || crate::serve(site, request))
}

fn answer(site: &dyn Site, request: &Request) -> Answer {
    within(site, || crate::answer(site, request))
}

fn written(site: &dyn Site, request: &Request, pending: Pending, outcome: Outcome) -> Answer {
    within(site, || crate::written(site, request, pending, outcome))
}

impl CapabilityData for Oracle {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.content.options.get(name).cloned()
    }
    fn user_meta(&self, user: u64, key: &str) -> Option<Vec<u8>> {
        let meta = self.content.usermeta.iter();
        meta.rev()
            .find(|(id, name, _)| *id == user && name == key)
            .map(|(_, _, value)| value.clone())
    }
    fn user_exists(&self, id: u64) -> bool {
        self.content.users.iter().any(|(user, _)| user.id == id)
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        let post = self.content.posts.iter().find(|post| post.id == id)?;
        Some(CapPost {
            id,
            author: post.author,
            status: post.status.clone(),
            post_type: post.post_type.clone(),
            parent: post.parent,
        })
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        Site::post_meta(self, id, key)
    }
    fn comment_post(&self, id: u64) -> Option<u64> {
        let mut comments = self.content.comments.iter();
        let found = comments.find(|row| row.comment.id == id);
        found.map(|row| row.comment.post_id)
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        let terms = self.content.terms.iter();
        terms
            .map(|row| (row.term.id, &row.taxonomy))
            .find(|(term, _)| *term == id)
            .map(|(_, taxonomy)| taxonomy.clone())
    }
    /// HyScribe's constants: no one may post unfiltered HTML.
    fn constant(&self, name: &str) -> bool {
        name == "DISALLOW_UNFILTERED_HTML"
    }
}

impl Site for Oracle {
    fn switched(&self) -> bool {
        self.switched
    }
    fn plugins(&self) -> Option<&dyn Plugins> {
        self.plugins
    }
    fn sidebars(&self) -> Vec<Sidebar> {
        self.sidebars.clone()
    }
    fn retrieve_widgets(&self) -> Option<Vec<(Key, Value)>> {
        self.retrieved.clone()
    }
    /// The block widget's form alone; `hyscribe-http` replays the others.
    fn widget_preview(
        &self,
        _: &hyscribe_render::site::Request,
        (base, instance): (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        let instance = instance.map(|instance| hyscribe_phpser::json_encode(instance).unwrap());
        let shown = [base, b" ", &instance.unwrap_or_default()].concat();
        (base != b"text").then_some(shown)
    }
    fn widget_form(
        &self,
        base: &str,
        (number, instance): (&str, &Value),
        _: &[u8],
    ) -> Option<String> {
        let content = instance.get_str("content").filter(|_| base == "block")?;
        let Value::String(content) = content else {
            return None;
        };
        let content = String::from_utf8(hyscribe_kses::esc_textarea(content)).unwrap();
        let id = format!("widget-block-{number}-content");
        Some(format!(
            "<p>\n\t\t\t<label for=\"{id}\">\n\t\t\t\tBlock HTML:\t\t\t</label>\n\t\t\t<textarea id=\"{id}\" name=\"widget-block[{number}][content]\" rows=\"6\" cols=\"50\" class=\"widefat code\">{content}</textarea>\n\t\t</p>"
        ))
    }
    fn registered(&self) -> Vec<Registered> {
        self.registered_reads
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.registered.clone()
    }
    fn registered_meta(&self) -> Vec<crate::RegisteredMeta> {
        self.metas.clone()
    }
    fn registered_user_meta(&self) -> Vec<crate::RegisteredMeta> {
        self.user_metas.clone()
    }
    fn extension_block_styles(&self) -> (bool, Vec<(String, Value)>) {
        self.block_styles.clone()
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        if self.fixture.pretty && name == "permalink_structure" {
            return Some(b"/%postname%/".to_vec());
        }
        self.content.options.get(name).cloned()
    }
    fn rest_url(&self, path: &str) -> String {
        if self.fixture.pretty {
            format!("{SITE}/wp-json{path}")
        } else {
            format!("{SITE}/index.php?rest_route={path}")
        }
    }
    /// The user's `wp_rest` nonce, and an extension's own nonce of any
    /// other action.
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        match action {
            "wp_rest" => nonce == b"%nonce%",
            _ => nonce == b"%ownnonce%",
        }
    }
    fn create_nonce(&self) -> String {
        "%nonce%".into()
    }
    fn nonce(&self, _: &str) -> String {
        "%preview_nonce%".into()
    }
    fn can(&self, user: u64, cap: &str, args: &[Value]) -> bool {
        // Everyone exists, a visitor too (`WP_User::has_cap()`).
        if user == 0 {
            return cap == "exist";
        }
        Capabilities::load(self, "wp_", user).has_cap(self, cap, args)
    }
    fn terms(&self, query: &TermQuery) -> Vec<Term> {
        self.content.terms(query)
    }
    fn count_terms(&self, query: &TermQuery) -> u64 {
        self.content.count_terms(query)
    }
    fn term_taxonomy_ids(&self, query: &TermQuery) -> Vec<u64> {
        self.content.term_taxonomy_ids(query)
    }
    fn term_link(&self, taxonomy: &str, term: &Term) -> String {
        self.content.term_link(taxonomy, term, self.fixture.pretty)
    }
    fn post(&self, id: u64) -> Option<Post> {
        self.content
            .posts
            .iter()
            .find(|post| post.id == id)
            .cloned()
    }
    fn reads(&self) -> &dyn Reads {
        &self.fixture
    }
    fn public_users(&self) -> bool {
        self.public_users
    }
    fn uses_trash(&self) -> bool {
        self.trash
    }
    fn packaged_themes(&self) -> Vec<crate::PackagedTheme> {
        let mut themes = self
            .package
            .map_or_else(Vec::new, |_| packages::installed());
        if self.embedded_child {
            themes.push(crate::PackagedTheme {
                slug: "local-child".into(),
                style: b"Theme Name: Local\nTemplate: twentytwentyfive".to_vec(),
                screenshot: None,
            });
        }
        themes
    }
    fn nav_menus(&self) -> Vec<(String, String)> {
        self.package
            .map_or_else(Vec::new, |package| package.menus.clone())
    }
    fn theme(&self) -> &Theme {
        if let Some(package) = self.package {
            return &package.theme;
        }
        // The embedded theme the site's stylesheet names, else the default.
        static THEMES: std::sync::OnceLock<Vec<Theme>> = std::sync::OnceLock::new();
        let themes = THEMES.get_or_init(|| {
            hyscribe_render::theme::slugs()
                .map(|slug| hyscribe_render::theme::load(slug, None))
                .collect()
        });
        let stylesheet = self.content.options.get("stylesheet").cloned();
        let stylesheet = String::from_utf8_lossy(&stylesheet.unwrap_or_default()).into_owned();
        let slug = hyscribe_render::theme::resolve(&stylesheet);
        themes.iter().find(|theme| theme.slug() == slug).unwrap()
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        let mut posts: Vec<Post> = self
            .content
            .posts
            .iter()
            .filter(|post| post.post_type == post_type)
            .cloned()
            .collect();
        posts.sort_by(|a, b| b.date.cmp(&a.date));
        posts
    }
    fn post_terms(&self, post: u64, taxonomy: &str) -> Vec<Term> {
        let related = |row: &&content::Row| {
            row.taxonomy == taxonomy
                && self
                    .content
                    .relationships
                    .contains(&(post, row.taxonomy_id))
        };
        let mut terms: Vec<Term> = self
            .content
            .terms
            .iter()
            .filter(related)
            .map(|row| row.term.clone())
            .collect();
        terms.sort_by(|a, b| a.name.cmp(&b.name));
        terms
    }
    fn post_meta(&self, post: u64, key: &str) -> Option<Vec<u8>> {
        let meta = self.content.postmeta.iter();
        let found = meta
            .clone()
            .find(|(id, name, _)| *id == post && name == key);
        found.map(|(_, _, value)| value.clone())
    }
    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
        let mut revisions: Vec<&Post> = self
            .content
            .posts
            .iter()
            .filter(|revision| revision.parent == post && revision.post_type == "revision")
            .collect();
        revisions.sort_by(|a, b| (&b.date, b.id).cmp(&(&a.date, a.id)));
        let count = revisions.len() as u64;
        revisions.first().map(|revision| (revision.id, count))
    }
    fn table_prefix(&self) -> String {
        "wp_".into()
    }
    fn comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.content.comment_query(query)
    }
    fn listed_comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.comments(query)
    }
    fn count_comments(&self, query: &CommentQuery) -> u64 {
        self.content.count_comment_query(query)
    }
    /// `get_comment_link()` of a post, page or attachment: plain, or a post's name
    /// under `/%postname%/`.
    fn comment_link(&self, comment: &Comment) -> String {
        let post = Site::post(self, comment.post_id);
        let own = |post: &Post| {
            site::OWN_TYPES
                .get()
                .iter()
                .any(|kind| kind.name == post.post_type)
        };
        let link = post.map_or(String::new(), |post| {
            if own(&post) {
                let link = hyscribe_render::permalinks::permalink(&self.fixture, &post);
                return String::from_utf8_lossy(&link).into_owned();
            }
            match (self.fixture.pretty, post.post_type.as_str()) {
                (true, _) => format!("{SITE}/{}/", String::from_utf8_lossy(&post.name)),
                (false, "page") => format!("{SITE}/?page_id={}", post.id),
                (false, "attachment") => format!("{SITE}/?attachment_id={}", post.id),
                _ => format!("{SITE}/?p={}", post.id),
            }
        });
        let link = if self.fixture.pretty && link.is_empty() {
            "/".into()
        } else {
            link
        };
        format!("{link}#comment-{}", comment.id)
    }
    fn users(&self, query: &UserQuery) -> Vec<User> {
        self.content.user_query(query)
    }
    fn count_users(&self, query: &UserQuery) -> u64 {
        self.content.count_user_query(query)
    }
    fn user(&self, id: u64) -> Option<User> {
        let users = self.content.users.iter();
        users
            .map(|(user, _)| user)
            .find(|user| user.id == id)
            .cloned()
    }
    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        CapabilityData::user_meta(self, id, key)
    }
    fn user_registered(&self, id: u64) -> String {
        let mut users = self.content.users.iter();
        let found = users.find(|(user, _)| user.id == id);
        found
            .map(|(_, registered)| registered.clone())
            .unwrap_or_default()
    }
    fn allcaps(&self, id: u64) -> Vec<(Key, Value)> {
        Capabilities::load(self, "wp_", id).allcaps().to_vec()
    }
    fn author_link(&self, user: &User) -> String {
        if self.fixture.pretty {
            format!("{SITE}/author/{}/", String::from_utf8_lossy(&user.nicename))
        } else {
            format!("{SITE}/?author={}", user.id)
        }
    }
    fn count_user_posts(&self, author: u64, types: &[(String, bool)]) -> u64 {
        self.content.count_user_posts(author, types)
    }
    /// The salt `reference/rest/widgets.php` gives the oracle.
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        let salt = self.salts.then_some(b"test-salt");
        salt.map(|salt| hyscribe_phpser::hash_hmac_md5(data, salt))
    }
    /// The secret `reference/rest/golden.sh` masks oEmbed answers with.
    fn embed_secret(&self) -> String {
        "0123456789".into()
    }
}

fn cases() -> Vec<RestCase> {
    rest_cases(include_str!("../tests/golden/rest.tsv"))
}

/// The REST route of a request, as the rewrite rules and `$_GET` give it.
fn route(path: &str, get: &[(Key, Value)]) -> Vec<u8> {
    if let Some(route) = lookup(get, "rest_route") {
        return route.to_php_string();
    }
    let pretty = path.strip_prefix("/index.php").unwrap_or(path);
    let route = pretty.strip_prefix("/wp-json").unwrap();
    if route.is_empty() {
        b"/".to_vec()
    } else {
        route.as_bytes().to_vec()
    }
}

/// `case` served by HyScribe's API over the default install.
pub(crate) fn serve_case(case: &RestCase) -> Served {
    serve_over(content::default_install(), case)
}

/// `case` served by HyScribe's API over `content`.
pub(crate) fn serve_over(content: &'static Content, case: &RestCase) -> Served {
    serve_with(&Oracle::over(content, case.flag("pretty")), case)
}

/// `content` as rendering reads it.
pub(crate) fn render_site(content: &'static Content) -> Box<dyn hyscribe_render::site::Site> {
    Box::new(Oracle::over(content, false).fixture)
}

/// The role of `who` and its user, none for a visitor.
pub(super) fn role(who: &str) -> (&'static str, u64) {
    let found = ROLES.iter().find(|(role, _)| *role == who);
    found.copied().unwrap_or(("", 0))
}

/// `case` served by HyScribe's API over `site`.
pub(super) fn serve_with(site: &dyn Site, case: &RestCase) -> Served {
    let (path, query) = case.target.split_once('?').unwrap_or((&case.target, ""));
    let get = match parse_str(query.as_bytes()) {
        Value::Array(get) => get,
        _ => Vec::new(),
    };
    let (_, user) = role(&case.who);
    let flag = |name: &str| case.flag(name);
    let route = route(path, &get);
    // `$_POST`, which PHP reads from a form it is sent.
    let form = match parse_str(&case.sent) {
        Value::Array(form) if flag("form") => form,
        _ => Vec::new(),
    };
    let request = Request {
        method: &case.method,
        route: &route,
        uri: case.target.as_bytes(),
        get: &get,
        post: &form,
        cookie_user: user,
        origin: if flag("origin") {
            Some(b"http://example.test")
        } else if flag("originnull") {
            Some(b"null")
        } else {
            None
        },
        nonce: (user != 0 && !flag("nononce")).then_some(b"%nonce%"),
        own_nonce: if flag("ownnonce") {
            Some(b"%ownnonce%")
        } else {
            flag("badnonce").then_some(b"0000000000")
        },
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        method_override: flag("override").then_some(b"DELETE"),
        content_type: if flag("json") {
            Some(b"application/json")
        } else if flag("jsonld") {
            Some(b"application/ld+json; charset=UTF-8")
        } else if flag("form") {
            Some(b"application/x-www-form-urlencoded")
        } else {
            None
        },
        body: &case.sent,
        host: Some(if flag("localhost") {
            b"localhost:8081"
        } else {
            b"127.0.0.1:8081"
        }),
        now: 0,
        client: None,
    };
    serve(site, &request)
}

/// Requests PHP answers on routes or with arguments not ported.
const UNPORTED: [(&str, &str); 1] = [("GET", "/?rest_route=/wp/v2/types&_method[]=x")];

/// Every recorded request is answered as PHP answers it, for every role,
/// but those not ported, which are answered 501.
#[test]
fn answers_match_php() {
    let cases = cases();
    assert_eq!(cases.len(), 6 * 73);
    let mut unported = 0;
    for case in &cases {
        let served = serve_case(case);
        let what = format!(
            "{} {} {} {}",
            case.who, case.method, case.target, case.flags
        );
        if served.status == 501 {
            assert!(
                UNPORTED.contains(&(case.method.as_str(), case.target.as_str())),
                "{what}"
            );
            assert!(
                !String::from_utf8_lossy(&case.body).contains("rest_no_route"),
                "{what}"
            );
            assert!(served.headers.is_empty() && served.body.is_empty());
            unported += 1;
            continue;
        }
        assert_eq!(served.status, case.status, "{what}");
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        // The index lists the routes served only.
        let index = ["/?rest_route=/", "/?rest_route=0/", "/?rest_route=/wp/v2"]
            .contains(&case.target.as_str());
        if index {
            assert!(listed_like(&case.body, &served.body), "{what}");
        } else {
            assert_eq!(
                String::from_utf8_lossy(&served.body),
                String::from_utf8_lossy(&case.body),
                "{what}"
            );
        }
    }
    assert_eq!(unported, 6 * UNPORTED.len());
}

/// A single page links to no other: `paginate()` sends a `Link` only for a
/// page before or after, as the collections' `$page > 1` and
/// `$page < $max_pages` checks do.
#[test]
fn a_single_page_has_no_links() {
    let mut response = Response::new(Value::Null, 200);
    paginate(&mut response, (1, 1, 1), &[], "http://example.test/x");
    assert_eq!(
        rest_headers(&response.headers),
        ["x-wp-total: 1", "x-wp-totalpages: 1"]
    );
}

/// Requests on the content routes PHP answers with what is not ported, or
/// where it writes.
const CONTENT_UNPORTED: [&str; 1] = ["/?rest_route=/wp/v2/categories/68&_embed=up"];

/// The SHA-256 of `body` in hex, as the Theme Test Data goldens keep it.
pub(crate) fn sha256_hex(body: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(body);
    digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        .into_bytes()
}

/// The answers of `goldens`, each over its content and compared by hash
/// when flagged, that differ from PHP's, with the public users endpoint on
/// or off, and how many are 501 as `unported` expects; a write is answered
/// 501 only where PHP goes on.
fn mismatches(
    goldens: &[(&'static Content, &str, bool)],
    public_users: bool,
    unported: &dyn Fn(&RestCase) -> bool,
) -> (Vec<String>, usize) {
    let mut failures = Vec::new();
    let mut not_served = 0;
    for &(content, golden, hashed) in goldens {
        for case in rest_cases(golden) {
            let oracle = Oracle {
                public_users,
                trash: !case.flag("notrash"),
                ..Oracle::over(content, case.flag("pretty"))
            };
            let served = serve_with(&oracle, &case);
            let what = format!(
                "{} {} {} {} {hashed}",
                case.who, case.method, case.target, case.flags
            );
            let write = case.method != "GET" && case.method != "HEAD";
            // PHP answers 501 too where a type does not support the Trash.
            if served.status == 501 && case.status != 501 {
                if !(write && case.status < 400 || unported(&case)) || !served.body.is_empty() {
                    failures.push(format!("{what}: 501"));
                }
                not_served += 1;
                continue;
            }
            // A deliberate difference: a low role is shown less than PHP
            // shows it, so only the status is PHP's.
            if case.kept_private() {
                if served.status != case.status {
                    failures.push(format!("{what}: {} kept private", served.status));
                }
                continue;
            }
            // PHP stopped once its permission check passed; the callback's
            // own refusal is checked by the golden of its writes.
            let refused = served.status >= 400 && served.status != 401 && served.status != 403;
            if case.body == b"hyscribe-accepted" && refused {
                not_served += 1;
                continue;
            }
            let body = if hashed || case.flag("hash") {
                sha256_hex(&served.body)
            } else {
                served.body.clone()
            };
            let listed = case.flag("listed") && listed_like(&case.body, &served.body);
            let mut php = case.headers.clone();
            php.sort();
            if served.status != case.status
                || rest_headers(&served.headers) != php
                || (body != case.body && !listed)
            {
                failures.push(format!(
                    "{what}\n  php:  {} {php:?}\n       {}\n  ours: {} {:?}\n       {}",
                    case.status,
                    String::from_utf8_lossy(&case.body),
                    served.status,
                    rest_headers(&served.headers),
                    String::from_utf8_lossy(&served.body)
                ));
            }
        }
    }
    (failures, not_served)
}

/// Whether `ours` is the index `php` is, its `routes` but those the router
/// does not serve (`routes::served`), the index lists only what works.
pub(crate) fn listed_like(php: &[u8], ours: &[u8]) -> bool {
    let mut php = hyscribe_phpser::json_decode(php).unwrap_or(Value::Null);
    if let Value::Array(entries) = &mut php {
        for (key, value) in entries.iter_mut() {
            if let (b"routes", Value::Array(routes)) = (key.to_php_string().as_slice(), value) {
                routes.retain(|(route, _)| {
                    routes::served(&String::from_utf8_lossy(&route.to_php_string()))
                });
            }
        }
    }
    php == hyscribe_phpser::json_decode(ours).unwrap_or(Value::Null)
}

/// The content routes answer as PHP does over the default install and, by
/// hash, the Theme Test Data fixture, but those not ported.
#[test]
fn content_answers_match_php() {
    let goldens = [
        (
            content::default_install(),
            include_str!("../tests/golden/content.tsv"),
            false,
        ),
        (
            content::theme_test_data(),
            include_str!("../tests/golden/content-ttd.tsv"),
            true,
        ),
    ];
    let unported = |case: &RestCase| CONTENT_UNPORTED.contains(&case.target.as_str());
    let (failures, _) = mismatches(&goldens, true, &unported);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// Writes are refused as PHP refuses them, and answered 501 where PHP's
/// permission check lets them through (`reference/rest/writes.list`).
#[test]
fn writes_are_checked_as_php_checks_them() {
    // A settings update giving none writes nothing, so it is answered at
    // once, as `reference/rest/settings-writes.list` checks.
    let golden: String = include_str!("../tests/golden/writes.tsv")
        .lines()
        .filter(|line| {
            let case = &rest_cases(line)[0];
            case.target != "/?rest_route=/wp/v2/settings" || case.status >= 400
        })
        .map(|line| format!("{line}\n"))
        .collect();
    let golden = golden.as_str();
    let goldens = [(content::default_install(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &|_| false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let accepted = rest_cases(golden)
        .iter()
        .filter(|case| case.body == b"hyscribe-accepted")
        .count();
    assert_eq!(not_served, accepted);
}

/// With `EMPTY_TRASH_DAYS` at 0, deletes without `force` are refused as PHP
/// refuses them (`reference/rest/trash-off.list`).
#[test]
fn deletes_without_the_trash_are_refused() {
    let golden = include_str!("../tests/golden/trash-off.tsv");
    let goldens = [(content::default_install(), golden, false)];
    let (failures, not_served) = mismatches(&goldens, true, &|_| false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!((rest_cases(golden).len(), not_served), (6 * 7, 0));
}

/// The arguments of every ported route use only keywords `hyscribe_rest`
/// checks.
#[test]
fn arguments_use_ported_keywords() {
    use hyscribe_phpser::json_encode;
    let mut seen = 0;
    for route in routes::regexes() {
        for endpoint in endpoints(route).unwrap_or_default() {
            for arg in endpoint.args {
                let json = String::from_utf8(json_encode(&arg.schema).unwrap()).unwrap();
                for schema in [Some(&arg.schema), arg.schema.get_str("items")]
                    .into_iter()
                    .flatten()
                {
                    let checked = schema::validate_value_from_schema(&Value::Null, schema, "p");
                    assert_ne!(checked, Err(schema::Refusal(None)), "{route} {json}");
                }
                seen += 1;
            }
        }
    }
    assert!(seen > 30);
}

/// The default install with `options` changed.
pub(crate) fn changed(options: &[(&str, &[u8])]) -> &'static Content {
    let default = content::default_install();
    let mut changed = default.options.clone();
    for (name, value) in options {
        changed.insert((*name).into(), value.to_vec());
    }
    Box::leak(Box::new(Content {
        options: changed,
        terms: Vec::new(),
        relationships: Vec::new(),
        posts: Vec::new(),
        usermeta: default.usermeta.clone(),
        postmeta: Vec::new(),
        users: default.users.clone(),
        ..Content::default()
    }))
}

pub(crate) fn get(content: &'static Content, who: &str, target: &str) -> Served {
    let case = RestCase {
        who: who.into(),
        method: "GET".into(),
        target: target.into(),
        flags: String::new(),
        status: 0,
        headers: Vec::new(),
        body: Vec::new(),
        sent: Vec::new(),
    };
    serve_over(content, &case)
}

/// Puts `added` on a collection's arguments, or retitles what is prepared.
struct Keeps {
    hook: &'static str,
    items: std::sync::Mutex<Vec<Value>>,
    requests: std::sync::Mutex<Vec<Value>>,
    given: std::sync::Mutex<Vec<Value>>,
}

impl Keeps {
    fn on(hook: &'static str) -> Keeps {
        Keeps {
            hook,
            items: std::sync::Mutex::default(),
            requests: std::sync::Mutex::default(),
            given: std::sync::Mutex::default(),
        }
    }
}

impl hyscribe_model::hooks::Dispatch for Keeps {
    fn attached(&self, hook: &str) -> bool {
        hook == self.hook
    }
    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value {
        self.items.lock().unwrap().extend(args.first().cloned());
        self.requests.lock().unwrap().extend(args.last().cloned());
        self.given.lock().unwrap().push(value.clone());
        if hook.starts_with("rest_prepare_") {
            return Value::Array(vec![(Key::String(b"slug".to_vec()), text("held"))]);
        }
        let mut given = value.as_array().unwrap().to_vec();
        given.push((Key::String(b"post__in".to_vec()), Value::Int(1)));
        Value::Array(given)
    }
    fn action(&self, _: &str, _: &[Value]) {}
}

/// A site that puts no filtered arguments on its queries refuses the
/// collection, and a template is prepared by its type's own filter.
#[test]
fn filters_of_collections_and_templates_are_kept_to() {
    let asked = |hook, target: &str| {
        let keeps = std::sync::Arc::new(Keeps::on(hook));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = keeps.clone();
        let served = hyscribe_model::hooks::scoped(&dispatch, || {
            get(content::default_install(), "administrator", target)
        });
        let items = keeps.items.lock().unwrap().clone();
        (served, items)
    };
    let (served, _) = asked("rest_post_query", "/?rest_route=/wp/v2/posts");
    assert_eq!(served.status, 403);
    let single = "/?rest_route=/wp/v2/templates/twentytwentyfive//single";
    let (served, items) = asked("rest_prepare_wp_template", single);
    assert_eq!(served.status, 200);
    assert_eq!(served.body, br#"{"slug":"held"}"#);
    let Value::Object { class, properties } = &items[0] else {
        panic!("{items:?}");
    };
    assert_eq!(class, b"WP_Block_Template");
    let given = |name: &str| hyscribe_phpser::lookup(properties, name).cloned();
    assert_eq!(given("id"), Some(text("twentytwentyfive//single")));
    assert_eq!(given("slug"), Some(text("single")));
    assert_eq!(given("theme"), Some(text("twentytwentyfive")));
    assert_eq!(given("type"), Some(text("wp_template")));
    let (served, items) = asked("rest_prepare_wp_template_part", single);
    assert_eq!((served.status, items), (200, Vec::new()));
}

/// `rest_post_query` is handed the clauses `prepare_tax_query()` and the
/// formats make, the terms as they were sent.
#[test]
fn a_filter_is_handed_the_tax_query() {
    let handed = |sent: &str| {
        let keeps = std::sync::Arc::new(Keeps::on("rest_post_query"));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = keeps.clone();
        let target = format!("/?rest_route=/wp/v2/posts{sent}");
        hyscribe_model::hooks::scoped(&dispatch, || {
            get(content::default_install(), "administrator", &target)
        });
        let args = keeps.given.lock().unwrap()[0].clone();
        assert_eq!(args.get_str("post_type"), Some(&text("post")));
        let json = |given| String::from_utf8(hyscribe_phpser::json_encode(given).unwrap());
        args.get_str("tax_query").map(|given| json(given).unwrap())
    };
    assert_eq!(handed(""), None);
    let standard = r#"{"taxonomy":"post_format","field":"slug","operator":"NOT EXISTS"}"#;
    let aside = |terms: &str| {
        format!(r#"{{"taxonomy":"post_format","field":"slug","terms":{terms},"operator":"IN"}}"#)
    };
    let formats = handed("&format=standard").unwrap();
    assert_eq!(formats, format!(r#"{{"relation":"OR","0":{standard}}}"#));
    let formats = handed("&format=aside").unwrap();
    let first = aside(r#"["post-format-aside"]"#);
    assert_eq!(formats, format!(r#"{{"relation":"OR","0":{first}}}"#));
    let formats = handed("&format=standard,aside").unwrap();
    let second = aside(r#"{"1":"post-format-aside"}"#);
    let both = format!(r#"{{"relation":"OR","0":{standard},"1":{second}}}"#);
    assert_eq!(formats, both);
    let clause = |taxonomy: &str, terms: &str, children: bool, operator: &str| {
        format!(
            r#"{{"taxonomy":"{taxonomy}","field":"term_id","terms":{terms},"include_children":{children},"operator":"{operator}"}}"#
        )
    };
    let every = "&categories[terms]=3,2,3&categories[include_children]=1&categories[operator]=AND";
    let category = clause("category", "[3,2,3]", true, "AND");
    assert_eq!(handed(every).unwrap(), format!("[{category}]"));
    let others = "&categories_exclude=4&tags=5&format=standard,aside&tax_relation=OR";
    let (left_out, tag) = (
        clause("category", "[4]", false, "NOT IN"),
        clause("post_tag", "[5]", false, "IN"),
    );
    assert_eq!(
        handed(&format!("{every}{others}")).unwrap(),
        format!(
            r#"{{"relation":"OR","0":{category},"1":{left_out},"2":{tag},"3":{{"relation":"AND","0":{both}}}}}"#
        )
    );
}

#[test]
fn a_collection_filter_can_restore_an_excluded_item_but_must_finish() {
    use crate::response::{int, list};
    use hyscribe_testkit::hooks::{recorded, unrun};

    for (hook, route) in [
        ("rest_user_query", "users"),
        ("rest_category_query", "categories"),
        ("rest_post_query", "posts"),
    ] {
        let target = format!("/?rest_route=/wp/v2/{route}&exclude=1&_fields=id");
        let ask = || get(content::default_install(), "administrator", &target);
        let refused = |served: Served| {
            assert_eq!(served.status, 403, "{hook}");
            let body = hyscribe_phpser::json_decode(&served.body).unwrap();
            assert_eq!(body.get_str("code"), Some(&text("rest_forbidden")));
        };
        for failed in [
            hyscribe_model::hooks::scoped(&unrun(&[hook], None), ask),
            recorded(&[(hook, Value::Null)], ask).0,
        ] {
            assert_eq!((failed.status, failed.body.len()), (500, 0), "{hook}");
        }
        if route == "posts" {
            continue;
        }
        let (before, fired) = recorded(&[], ask);
        assert_eq!(before.status, 200);
        let (_, mut args, _) = fired.into_iter().find(|(name, ..)| name == hook).unwrap();
        assert_eq!(args.get_str("exclude"), Some(&list(vec![int(1)])));
        hyscribe_phpser::wp_array_set(&mut args, &["include"], list(vec![int(1)]));
        let served = recorded(&[(hook, args.clone())], ask).0;
        assert_eq!(served.status, 200, "{hook}");
        assert_eq!(served.body, br#"[{"id":1}]"#, "{hook}");
        hyscribe_phpser::wp_array_set(&mut args, &["include"], text("bad"));
        refused(recorded(&[(hook, args)], ask).0);
    }
}

/// The comments filter is always told an address and a search, and narrows
/// the list by either.
#[test]
fn a_comment_filter_can_ask_for_an_address_or_a_search() {
    use hyscribe_testkit::hooks::recorded;

    let hook = "rest_comment_query";
    let target = "/?rest_route=/wp/v2/comments&_fields=id";
    let ask = || get(content::default_install(), "visitor", target);
    let (before, fired) = recorded(&[], ask);
    let (_, args, _) = fired.into_iter().find(|(name, ..)| name == hook).unwrap();
    let one = br#"[{"id":1}]"#;
    assert_eq!(before.body, one);
    for (name, value, body) in [
        ("author_email", "wapuu@wordpress.example", &one[..]),
        ("author_email", "other@wordpress.example", b"[]"),
        ("search", "Gravatar", one),
        ("search", "not in any comment", b"[]"),
    ] {
        assert_eq!(args.get_str(name), Some(&text("")), "{name}");
        let mut args = args.clone();
        hyscribe_phpser::wp_array_set(&mut args, &[name], text(value));
        let served = recorded(&[(hook, args)], ask).0;
        assert_eq!(
            (served.status, &*served.body),
            (200, body),
            "{name} {value}"
        );
    }
    // One asked for and taken back lists them all again.
    let narrowed = format!("{target}&search=not+in+any+comment");
    let ask = || get(content::default_install(), "visitor", &narrowed);
    let (none, fired) = recorded(&[], ask);
    assert_eq!(none.body, b"[]");
    let (_, mut args, _) = fired.into_iter().find(|(name, ..)| name == hook).unwrap();
    hyscribe_phpser::wp_array_set(&mut args, &["search"], text(""));
    assert_eq!(recorded(&[(hook, args)], ask).0.body, one);
}

#[test]
fn the_post_filter_gets_sticky_ids_and_the_taxonomy_clause() {
    use crate::response::{int, list};

    let site = changed(&[("sticky_posts", b"a:2:{i:0;i:7;i:1;i:9;}")]);
    let given = |query: &str| {
        let keeps = std::sync::Arc::new(Keeps::on("rest_post_query"));
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = keeps.clone();
        let target = format!("/?rest_route=/wp/v2/posts&{query}");
        let served =
            hyscribe_model::hooks::scoped(&dispatch, || get(site, "administrator", &target));
        assert_eq!(served.status, 403, "{query}");
        keeps.given.lock().unwrap()[0].clone()
    };
    let query = "sticky=1&include=9,11&categories=3&search=word&search_semantics=exact";
    let args = given(query);
    assert_eq!(args.get_str("post__in"), Some(&list(vec![int(9)])));
    assert_eq!(args.get_str("ignore_sticky_posts"), None);
    assert_eq!(args.get_str("exact"), Some(&Value::Bool(true)));
    let clause = object([
        ("taxonomy", text("category")),
        ("field", text("term_id")),
        ("terms", list(vec![int(3)])),
        ("include_children", Value::Bool(false)),
        ("operator", text("IN")),
    ]);
    assert_eq!(args.get_str("tax_query"), Some(&list(vec![clause])));
    for (query, ids) in [
        ("sticky=1", vec![int(7), int(9)]),
        ("sticky=1&include=11", vec![int(0)]),
    ] {
        let args = given(query);
        assert_eq!(args.get_str("post__in"), Some(&list(ids)));
        assert_eq!(args.get_str("tax_query"), None);
    }
    let args = given("sticky=0&exclude=11");
    let excluded = list(vec![int(11), int(7), int(9)]);
    assert_eq!(args.get_str("post__not_in"), Some(&excluded));
}

#[test]
fn a_failed_query_stops_the_response_before_pagination() {
    let default = content::default_install();
    let target = "/?rest_route=/wp/v2/posts&per_page=1";
    let get_posts = || get(default, "administrator", target);
    let answers = [("rest_post_query", Value::Null)];
    let (invalid, _) = hyscribe_testkit::hooks::recorded(&answers, get_posts);
    assert_eq!(invalid.status, 500);
    let dispatch = hyscribe_testkit::hooks::unrun(&["rest_comment_query"], None);
    hyscribe_model::hooks::scoped(&dispatch, || {
        let embedded = format!("{target}&_embed=replies");
        let failed = get(default, "administrator", &embedded);
        assert_eq!(failed, invalid);
        // An `_envelope` wraps the embedded collections too, so the same
        // failure still stops the answer.
        let enveloped = get(default, "administrator", &format!("{embedded}&_envelope"));
        assert_eq!(enveloped, invalid);
        let oracle = Oracle::over(default, false);
        let one = |path: &str| preload(&oracle, (1, b"", b"", 0), "GET", path.as_bytes());
        for path in ["/wp/v2/comments", "/wp/v2/posts/1?_embed=replies"] {
            assert_eq!(one(path), Preloaded::Left);
        }
        assert_eq!(one("/wp/v2/posts/999999"), Preloaded::Left);
        let Preloaded::Kept(post, _) = one("/wp/v2/posts/1") else {
            panic!("the post is preloaded");
        };
        assert_eq!(post.get_str("id"), Some(&Value::Int(1)));
        let head = "/?rest_route=/wp/v2/posts/1&_method=HEAD&_embed=replies";
        let response = get(default, "administrator", head);
        assert_eq!(response.status, 200);
        assert!(response.body.is_empty());
    });
}

/// A callback is told the request and the item without what they hold of a
/// person or a secret, which the answer keeps.
#[test]
fn a_filter_is_handed_nothing_personal() {
    let keeps = std::sync::Arc::new(Keeps::on("rest_prepare_user"));
    let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = keeps.clone();
    let target = "/?rest_route=/wp/v2/users/1&context=edit&password=secret&email=a&note=kept";
    let whole = get(content::default_install(), "administrator", target);
    let whole = String::from_utf8(whole.body).unwrap();
    hyscribe_model::hooks::scoped(&dispatch, || {
        get(content::default_install(), "administrator", target)
    });
    let request = keeps.requests.lock().unwrap()[0].clone();
    let Value::Object { class, properties } = &request else {
        panic!("{request:?}");
    };
    assert_eq!(class, b"WP_REST_Request");
    let part = |name: &str| hyscribe_phpser::lookup(properties, name).unwrap();
    assert_eq!(*part("method"), text("GET"));
    assert_eq!(*part("route"), text("/wp/v2/users/1"));
    let params = part("params");
    assert_eq!(params.get_str("note"), Some(&text("kept")));
    assert_eq!(params.get_str("password"), None);
    assert_eq!(params.get_str("email"), None);
    let item = hyscribe_phpser::json_encode(&keeps.given.lock().unwrap()[0]).unwrap();
    let item = String::from_utf8(item).unwrap();
    assert!(item.contains("\"slug\""), "{item}");
    for name in ["email", "username", "registered_date", "capabilities"] {
        let name = format!("\"{name}\":");
        assert!(whole.contains(&name), "{whole}");
        assert!(!item.contains(&name), "{item}");
    }
}

/// A person switched to a user sets neither the user's password nor their
/// address; what the user themselves may, and another user's, goes on.
#[test]
fn a_switched_person_cannot_change_the_user_s_password_or_address() {
    let sent = |switched, id: u64, sent: &str| {
        let site = Oracle {
            switched,
            ..Oracle::over(content::default_install(), false)
        };
        let case = RestCase {
            who: "administrator".into(),
            method: "POST".into(),
            target: format!("/?rest_route=/wp/v2/users/{id}"),
            flags: "form".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: sent.as_bytes().to_vec(),
        };
        serve_with(&site, &case)
    };
    let admin = content::default_install().users.iter();
    let (admin, _) = admin.clone().find(|(user, _)| user.id == 1).unwrap();
    let own = format!(
        "email={}",
        String::from_utf8_lossy(&admin.email).replace('@', "%40")
    );
    for fields in ["password=new", "email=other%40example.test"] {
        let refused = sent(true, 1, fields);
        assert_eq!(refused.status, 403, "{fields}");
        let body = String::from_utf8(refused.body).unwrap();
        assert!(body.contains("\"rest_cannot_edit\"") && body.contains("Switch back first"));
        assert_ne!(sent(false, 1, fields).status, 403, "{fields}");
        assert_ne!(sent(true, 701, fields).status, 403, "{fields}");
    }
    assert_ne!(sent(true, 1, &own).status, 403);
    assert_ne!(sent(true, 1, "first_name=Ann").status, 403);
}

/// Where the category hierarchy is not stored, or is no array, as on the
/// default install, `_get_term_hierarchy()` makes it from the terms: the
/// lists answer as they do over a stored one, and write nothing.
#[test]
fn categories_without_a_stored_hierarchy_are_served() {
    let requests = [
        "/?rest_route=/wp/v2/categories&hide_empty=1",
        "/?rest_route=/wp/v2/categories&parent=39",
    ];
    let not_array = changed(&[("category_children", b"x")]);
    for target in requests {
        for content in [content::default_install(), not_array] {
            assert_eq!(get(content, "visitor", target).status, 200, "{target}");
        }
    }
    // The terms the unstored hierarchy is made of are the default install's.
    let served = get(content::default_install(), "visitor", requests[0]);
    assert!(String::from_utf8_lossy(&served.body).contains("\"slug\":\"uncategorized\""));
    let served = get(content::default_install(), "visitor", requests[1]);
    assert_eq!(served.body, b"[]");
}

/// Settings as `get_option()` reads them, serialized or not, and as their
/// schemas take them in `prepare_value()`: a value a schema does not take
/// is null.
#[test]
fn settings_are_read_as_get_option_reads_them() {
    let content = changed(&[
        ("use_smilies", b"b:0;"),
        ("posts_per_page", b"i:5;"),
        ("default_category", b"a:1:{x}"),
        ("start_of_week", b"a:1:{i:0;i:1;}"),
    ]);
    let served = get(content, "administrator", "/?rest_route=/wp/v2/settings");
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    let field = |name| data.get_str(name).cloned();
    assert_eq!(field("use_smilies"), Some(Value::Bool(false)));
    assert_eq!(field("posts_per_page"), Some(Value::Int(5)));
    assert_eq!(field("default_category"), Some(Value::Null));
    assert_eq!(field("start_of_week"), Some(Value::Null));
}

/// `WP_REST_Request::from_url()`: a URL not the API's, or with a route
/// that is empty or not a string, embeds nothing; a context or page size
/// left empty is set; a route not found embeds its error.
#[test]
fn links_are_served_as_from_url_reads_them() {
    let oracle = Oracle::over(content::default_install(), false);
    let context = Context {
        catalog: Default::default(),
        site: &oracle,
        user: 0,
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
    };
    let served = |href: &str| crate::embed::serve(&context, href.as_bytes()).ok().unwrap();
    let rest = "http://127.0.0.1:8081/index.php?rest_route=";
    for href in [
        "http://example.test/x".to_string(),
        rest.to_string(),
        format!("{rest}/wp/v2/types&rest_route[]=x"),
    ] {
        assert_eq!(served(&href), Value::Array(Vec::new()), "{href}");
    }
    let comments = format!("{rest}/wp/v2/comments");
    assert_eq!(
        served(&format!("{comments}&context=&per_page=")),
        served(&comments)
    );
    let page = served(&format!("{comments}&per_page=1&context=view"));
    assert_eq!(page.as_array().map(<[_]>::len), Some(1));
    let viewed = page.get_path(&["0", "content"]);
    assert!(viewed.is_some(), "{page:?}");
    let missing = served(&format!("{rest}/nope"));
    assert_eq!(missing.get_str("code"), Some(&text("rest_no_route")));
}

/// `rest_parse_embed_param()`: an empty `_embed`, `0`, `1`, `true` or a
/// list of nothing embeds every relation, else those listed.
#[test]
fn embed_relations() {
    for embed in ["", "0", "1", "true", " ,"] {
        assert_eq!(crate::embed::relations(&text(embed)), None, "{embed}");
    }
    let listed = crate::embed::relations(&text("up, author")).unwrap();
    assert_eq!(
        listed,
        [(Key::Int(0), text("up")), (Key::Int(1), text("author"))]
    );
}

/// Categories under a stored hierarchy: with `hide_empty`, an empty term
/// with a term under it that is not empty stays (`get_terms()`), and a
/// parent that is not there gives no `up` link.
#[test]
fn empty_categories_with_posts_under_them_stay() {
    let row = |id, parent, count| content::Row {
        taxonomy: "category".into(),
        term: Term {
            id,
            name: format!("c{id}").into_bytes(),
            slug: format!("c{id}").into_bytes(),
            parent,
            count,
            ..Term::default()
        },
        group: 0,
        taxonomy_id: id,
    };
    let default = content::default_install();
    let mut options = default.options.clone();
    options.insert(
        "category_children".into(),
        b"a:1:{i:1;a:1:{i:0;i:2;}}".to_vec(),
    );
    let content: &'static Content = Box::leak(Box::new(Content {
        options,
        terms: vec![row(1, 0, 0), row(2, 1, 1), row(3, 99, 0)],
        relationships: Vec::new(),
        posts: Vec::new(),
        usermeta: default.usermeta.clone(),
        postmeta: Vec::new(),
        users: default.users.clone(),
        ..Content::default()
    }));
    let ids = |target| {
        let served = get(content, "visitor", target);
        let data = hyscribe_phpser::json_decode(&served.body).unwrap();
        let items = data.as_array().unwrap_or_default().to_vec();
        items
            .iter()
            .map(|(_, item)| {
                (
                    item.get_str("id").unwrap().to_int(),
                    item.get_path(&["_links", "up"]).is_some(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ids("/?rest_route=/wp/v2/categories&hide_empty=1"),
        [(1, false), (2, true)]
    );
    assert_eq!(
        ids("/?rest_route=/wp/v2/categories"),
        [(1, false), (2, true), (3, false)]
    );
    assert_eq!(ids("/?rest_route=/wp/v2/categories&parent=1"), [(2, true)]);
    // A parent the stored hierarchy does not list has no terms.
    let mut options = content.options.clone();
    options.insert(
        "category_children".into(),
        b"a:1:{i:5;a:1:{i:0;i:6;}}".to_vec(),
    );
    let stale: &'static Content = Box::leak(Box::new(Content {
        options,
        terms: vec![row(1, 0, 0), row(2, 1, 1)],
        relationships: Vec::new(),
        posts: Vec::new(),
        usermeta: default.usermeta.clone(),
        postmeta: Vec::new(),
        users: default.users.clone(),
        ..Content::default()
    }));
    let served = get(stale, "visitor", "/?rest_route=/wp/v2/categories&parent=1");
    assert_eq!(served.body, b"[]");
}

/// Only a flat taxonomy's collection registers `offset`, an integer; a
/// taxonomy's fields are kept as `in_array()` finds them in `_fields`, so
/// a field under one leaves it out; `parent=0` asks for no hierarchy.
#[test]
fn arguments_are_registered_as_php_registers_them() {
    let default = content::default_install();
    assert_eq!(
        get(default, "visitor", "/?rest_route=/wp/v2/tags&offset=x").status,
        400
    );
    assert_eq!(
        get(
            default,
            "visitor",
            "/?rest_route=/wp/v2/categories&offset=x"
        )
        .status,
        200
    );
    let target = "/?rest_route=/wp/v2/taxonomies/category&_fields=labels.name,slug&context=edit";
    let body = get(default, "administrator", target).body;
    assert_eq!(body, br#"{"slug":"category"}"#);
    let parent = get(
        default,
        "visitor",
        "/?rest_route=/wp/v2/categories&parent=0",
    );
    assert!(String::from_utf8_lossy(&parent.body).contains("uncategorized"));
}

/// A `self` link has `targetHints` only to a route ported, whose methods the
/// user may use.
#[test]
fn self_links_hint_what_their_route_allows() {
    let oracle = Oracle::over(content::default_install(), false);
    let context = Context {
        catalog: Default::default(),
        site: &oracle,
        user: 0,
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
    };
    for route in [
        "/nope",
        "/wp/v2/plugins",
        "/wp/v2/block-types/core/paragraph",
    ] {
        let mut response = Response::new(Value::Array(Vec::new()), 200);
        self_link(&context, &mut response, route);
        let href = oracle.rest_url(route);
        let link = object([("href", text(href))]);
        let links = object([("self", Value::Array(vec![(Key::Int(0), link)]))]);
        assert_eq!(
            response.into_data(),
            Value::Array(vec![(Key::String(b"_links".to_vec()), links)]),
            "{route}"
        );
    }
}

/// `check_permissions()`: what a key's permissions allow of each method.
#[test]
fn keys_allow_methods_by_their_permissions() {
    let read = "The API key provided does not have read permissions.";
    let write = "The API key provided does not have write permissions.";
    for (permissions, method, denied) in [
        (&b"read"[..], "GET", None),
        (b"read_write", "HEAD", None),
        (b"write", "GET", Some(read)),
        (b"write", "DELETE", None),
        (b"read", "PATCH", Some(write)),
        (b"read_write", "PUT", None),
        (b"", "OPTIONS", None),
        (b"read_write", "PURGE", Some("Unknown request method.")),
    ] {
        assert_eq!(key_denied(permissions, method), denied, "{method}");
    }
}

/// A client's key is the request's user, without a nonce; a refused one
/// leaves a visitor, whatever the cookie.
#[test]
fn a_client_is_the_request_s_user() {
    let key = Client::Key(5, b"read".to_vec());
    let refused = Client::Refused("code", "message".into());
    let get = vec![(Key::String(b"_method".to_vec()), Value::Array(Vec::new()))];
    let site = Oracle::over(content::default_install(), false);
    let mut request = Request {
        method: "GET",
        route: b"/wc/v3",
        uri: b"/",
        get: &[],
        post: &[],
        cookie_user: 3,
        origin: None,
        nonce: Some(b"x"),
        own_nonce: None,
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        method_override: Some(b"put"),
        content_type: None,
        body: b"",
        host: None,
        now: 0,
        client: Some(&key),
    };
    assert_eq!(request.user(&site), 5);
    assert_eq!(served_method(&request).as_deref(), Some("PUT"));
    request.client = Some(&refused);
    assert_eq!(request.user(&site), 0);
    request.get = &get;
    assert_eq!(served_method(&request), None);
}

/// A body PHP's JSON decoder refuses is answered with the decoder's own
/// code and message.
#[test]
fn an_invalid_json_body_names_the_decoders_error() {
    for (code, message) in [
        (1, "Maximum stack depth exceeded"),
        (3, "Control character error, possibly incorrectly encoded"),
        (
            5,
            "Malformed UTF-8 characters, possibly incorrectly encoded",
        ),
        (9, "The decoded property name is invalid"),
        (10, "Single unpaired UTF-16 surrogate in unicode escape"),
    ] {
        let error = invalid_json(JsonError(code));
        let shown = error.data.get_str("json_error_message");
        assert_eq!(shown, Some(&text(message)), "{code}");
        let numbered = error.data.get_str("json_error_code");
        assert_eq!(numbered, Some(&Value::Int(code.into())), "{code}");
    }
}
