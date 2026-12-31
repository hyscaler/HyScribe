// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post routes' goldens, `posts.tsv` and `posts-ttd.tsv`, replayed for
//! a visitor and each role over the dumps' posts, and what the goldens
//! cannot show.

use std::sync::OnceLock;

use hyscribe_auth::caps::{CapPost, CapabilityData, User};
use hyscribe_phpser::parse_str;
use hyscribe_render::theme::twentytwentyfive;
use hyscribe_testkit::{RestCase, rest_cases, rest_headers};

use super::{SITE, role, serve_with, sha256_hex, site};
use crate::*;
use hyscribe_model::{OrderBy, Post, PostQuery, StatusFilter};

/// The oracle with one user of `role`, over a fixture, without the
/// capabilities `deny` names.
pub(super) struct Oracle {
    pub(super) role: &'static str,
    pub(super) fixture: site::Fixture,
    pub(super) deny: &'static [&'static str],
}

impl CapabilityData for Oracle {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.fixture.option(name)
    }
    fn user_meta(&self, _: u64, key: &str) -> Option<Vec<u8>> {
        let role = self.role;
        (key == "wp_capabilities")
            .then(|| format!("a:1:{{s:{}:\"{role}\";b:1;}}", role.len()).into_bytes())
    }
    fn user_exists(&self, _: u64) -> bool {
        true
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        self.fixture.post(id).map(|post| CapPost {
            id: post.id,
            author: post.author,
            status: post.status,
            post_type: post.post_type,
            parent: post.parent,
        })
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        self.fixture.post_meta(id, key)
    }
    fn comment_post(&self, _: u64) -> Option<u64> {
        None
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        let mut taxonomies = ["category", "post_tag"].into_iter();
        let found = taxonomies.find(|taxonomy| self.fixture.term(id, taxonomy).is_some());
        found.map(String::from)
    }
    /// HyScribe's `DISALLOW_UNFILTERED_HTML`, unless `deny` names it.
    fn constant(&self, name: &str) -> bool {
        name == "DISALLOW_UNFILTERED_HTML" && !self.deny.contains(&name)
    }
}

impl Site for Oracle {
    fn packaged_themes(&self) -> Vec<crate::PackagedTheme> {
        Vec::new()
    }
    fn nav_menus(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Uploads that hold no files, unless `deny` says there is no uploads
    /// folder (`no_uploads`) or that every image is 1000 by 600 (`small_originals`).
    fn image_size(&self, _: &str) -> Option<Option<(u32, u32)>> {
        match () {
            () if self.deny.contains(&"no_uploads") => None,
            () if self.deny.contains(&"small_originals") => Some(Some((1000, 600))),
            () => Some(None),
        }
    }
    /// The files `reference/rest/filesize-golden.sh` makes, and no others,
    /// unless `deny` says there is no uploads folder (`no_uploads`).
    fn file_size(&self, file: &str) -> Option<u64> {
        if self.deny.contains(&"no_uploads") {
            return None;
        }
        match file {
            "2026/07/size-there.png" | "2026/07/size-zero.png" => Some(2048),
            "2026/07/size-empty.png" => Some(0),
            "2026/07/size-text.png" => Some(1536),
            "2026/07/size-scaled.png" => Some(3072),
            "2026/07/size-scaled-scaled.png" => Some(100),
            "2026/07/size-orphan-scaled.png" => Some(700),
            "2026/07/size-junk.png" => Some(1000),
            _ => None,
        }
    }
    fn wp_hash(&self, _: &[u8]) -> Option<String> {
        None
    }
    fn embed_secret(&self) -> String {
        String::new()
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        self.fixture.option(name)
    }
    fn rest_url(&self, path: &str) -> String {
        if self.fixture.pretty {
            format!("{SITE}/wp-json{path}")
        } else {
            format!("{SITE}/index.php?rest_route={path}")
        }
    }
    fn verify_nonce(&self, nonce: &[u8], _: &str) -> bool {
        nonce == b"%nonce%"
    }
    fn create_nonce(&self) -> String {
        "%nonce%".into()
    }
    fn nonce(&self, _: &str) -> String {
        "%preview_nonce%".into()
    }
    fn can(&self, user: u64, cap: &str, args: &[Value]) -> bool {
        let denied = |cap: &str| self.deny.contains(&cap);
        user != 0 && !denied(cap) && User::load(self, "wp_", user).has_cap(self, cap, args)
    }
    fn terms(&self, _: &TermQuery) -> Vec<Term> {
        Vec::new()
    }
    fn count_terms(&self, _: &TermQuery) -> u64 {
        0
    }
    fn term_link(&self, _: &str, _: &Term) -> String {
        String::new()
    }
    fn table_prefix(&self) -> String {
        "wp_".into()
    }
    fn comments(&self, _: &hyscribe_model::CommentQuery) -> Vec<hyscribe_model::CommentRow> {
        Vec::new()
    }
    fn count_comments(&self, _: &hyscribe_model::CommentQuery) -> u64 {
        0
    }
    fn comment_link(&self, _: &hyscribe_model::Comment) -> String {
        String::new()
    }
    fn users(&self, _: &hyscribe_model::UserQuery) -> Vec<hyscribe_model::User> {
        Vec::new()
    }
    fn count_users(&self, _: &hyscribe_model::UserQuery) -> u64 {
        0
    }
    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        CapabilityData::user_meta(self, id, key)
    }
    fn user_registered(&self, _: u64) -> String {
        String::new()
    }
    fn allcaps(&self, _: u64) -> Vec<(Key, Value)> {
        Vec::new()
    }
    fn author_link(&self, _: &hyscribe_model::User) -> String {
        String::new()
    }
    fn has_posts(&self, _: u64, _: &[(String, bool)]) -> bool {
        false
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        let query = PostQuery {
            post_types: vec![post_type.into()],
            limit: u32::MAX,
            ..PostQuery::default()
        };
        self.fixture.query(&query)
    }
    fn revisions(&self, post: u64) -> Vec<u64> {
        let query = PostQuery {
            post_types: vec!["revision".into()],
            statuses: vec![StatusFilter {
                status: "inherit".into(),
                author: None,
                post_type: None,
            }],
            parents: vec![post],
            order: vec![(OrderBy::Date, false), (OrderBy::Id, false)],
            limit: u32::MAX,
            ..PostQuery::default()
        };
        self.fixture
            .query(&query)
            .iter()
            .map(|revision| revision.id)
            .collect()
    }
    fn public_users(&self) -> bool {
        true
    }
    fn reads(&self) -> &dyn Reads {
        &self.fixture
    }
    fn theme(&self) -> &Theme {
        static THEME: OnceLock<Theme> = OnceLock::new();
        THEME.get_or_init(twentytwentyfive)
    }
}

/// `case` served by HyScribe's API, over the Theme Test Data fixture when
/// `ttd`, with `reference/rest/media.sql` when `media`.
pub(super) fn serve_case(case: &RestCase, ttd: bool, media: bool) -> Served {
    let oracle = Oracle {
        role: role(&case.who).0,
        fixture: site::Fixture {
            ttd,
            pretty: case.flag("pretty"),
            extra: false,
            state: media.then(|| site::with_media(ttd)),
        },
        deny: &[],
    };
    serve_with(&oracle, case)
}

/// Every case of `golden` over a fixture, bodies whole or, for the Theme
/// Test Data fixture, by their sha256, but those `unported`, answered 501:
/// `(who, target)`.
pub(super) fn replay(
    golden: &str,
    (ttd, media): (bool, bool),
    count: usize,
    unported: &[(&str, &str)],
) {
    let cases = rest_cases(golden);
    assert_eq!(cases.len(), count);
    for case in &cases {
        let served = serve_case(case, ttd, media);
        let what = format!("{} {} {}", case.who, case.method, case.target);
        if unported.contains(&(case.who.as_str(), case.target.as_str())) {
            assert_eq!(served.status, 501, "{what}");
            continue;
        }
        assert_eq!(served.status, case.status, "{what}");
        // A deliberate difference: a low role is shown less than PHP shows
        // it (`RestCase::kept_private`), so only the status is PHP's.
        if case.kept_private() {
            continue;
        }
        let mut php = case.headers.clone();
        php.sort();
        assert_eq!(rest_headers(&served.headers), php, "{what}");
        let body = if ttd {
            sha256_hex(&served.body)
        } else {
            served.body
        };
        assert_eq!(
            String::from_utf8_lossy(&body),
            String::from_utf8_lossy(&case.body),
            "{what}"
        );
    }
}

/// The post routes over the default install, for every role, and the
/// statuses: `reference/rest/posts.tsv`, which `hyscribe-http` replays over
/// the database too.
#[test]
fn posts_match_php() {
    replay(
        include_str!("../../tests/golden/posts.tsv"),
        (false, false),
        6 * 105,
        &[],
    );
}

/// The links and dates of posts a user may read but a visitor may not,
/// over `reference/rest/post-links.sql`: a private post keeps its pretty
/// link for those who may read it, and a stored zero date reads as PHP's
/// date handling makes it.
#[test]
fn private_post_links_and_zero_dates_match_php() {
    let content = post_links();
    let golden = include_str!("../../tests/golden/post-links.tsv");
    assert_eq!(rest_cases(golden).len(), 6 * 15);
    let (failures, not_served) = super::mismatches(&[(content, golden, false)], true, &|_| false);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(not_served, 0);
}

/// The default install with `reference/rest/post-links.sql`.
fn post_links() -> &'static super::Content {
    static CONTENT: OnceLock<super::Content> = OnceLock::new();
    CONTENT.get_or_init(|| {
        super::content::default_install_with(include_str!(
            "../../../../reference/rest/post-links.sql"
        ))
    })
}

/// The IDs of a collection's answer to `who` and its total.
fn ids_and_total(who: &str, target: &str) -> (Vec<i64>, String) {
    ids_and_total_over(post_links(), who, target)
}

/// [`ids_and_total`] over `content`.
fn ids_and_total_over(
    content: &'static super::Content,
    who: &str,
    target: &str,
) -> (Vec<i64>, String) {
    let served = super::get(content, who, target);
    let total = served
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("x-wp-total"));
    let total = total.map(|(_, value)| value.clone()).unwrap_or_default();
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    let items = data.as_array().unwrap_or_default().to_vec();
    let ids = items
        .iter()
        .map(|(_, item)| item.get_str("id").unwrap().to_int());
    (ids.collect(), total)
}

/// A deliberate difference (docs/COMPATIBILITY.md): a collection in a
/// status that is not public lists and counts only the user's own posts
/// unless they may edit others' posts, or for `private` read others'
/// private posts; an editor is answered as PHP answers.
#[test]
fn hidden_statuses_list_and_count_only_what_the_user_may_see() {
    let posts = "/?rest_route=/wp/v2/posts&status=";
    let cases: [(&str, &str, &[i64]); 6] = [
        ("author", "private", &[9304]),
        ("editor", "private", &[9304, 9301]),
        ("author", "pending", &[]),
        ("editor", "pending", &[9305]),
        ("contributor", "draft", &[]),
        ("editor", "draft", &[9302]),
    ];
    for (who, status, expected) in cases {
        let (ids, total) = ids_and_total(who, &format!("{posts}{status}"));
        assert_eq!(
            (ids.as_slice(), total),
            (expected, expected.len().to_string()),
            "{who}"
        );
    }
    // A published post is listed for everyone, whoever wrote it.
    let (ids, _) = ids_and_total("author", "/?rest_route=/wp/v2/posts&status=publish");
    assert!(ids.contains(&1));
}

/// Each status that is not public has its own capability, and an
/// attachment's `inherit` is public where a post's is not.
#[test]
fn own_posts_alone_follow_the_status_and_its_capability() {
    use crate::posts::{Kind, own_only};
    assert!(!own_only(Kind::Post, "publish", (false, false)));
    assert!(own_only(Kind::Post, "private", (true, false)));
    assert!(!own_only(Kind::Post, "private", (false, true)));
    assert!(own_only(Kind::Post, "draft", (false, true)));
    assert!(!own_only(Kind::Post, "draft", (true, false)));
    assert!(own_only(Kind::Post, "inherit", (false, true)));
    assert!(!own_only(Kind::Attachment, "inherit", (false, false)));
}

/// A deliberate difference (docs/COMPATIBILITY.md): a logged in user's
/// search finds a password protected post only when they wrote it or may
/// edit others' posts of its type, on the posts route and the search
/// route alike; an editor's finds it as PHP's does, a visitor's never.
#[test]
fn searches_find_protected_posts_for_their_editors() {
    // Two protected posts, the administrator's and the author's; queries
    // read the posts of the state, not those of `Content`.
    let row = |id: u64, author: u64| {
        format!(
            "({id},{author},'2026-11-07 10:00:00','2026-11-07 10:00:00','Words.','Locked {id}','',\
             'publish','open','open','secret','locked-{id}','','','2026-11-07 10:00:00',\
             '2026-11-07 10:00:00','',0,'http://wp.test/?p={id}',0,'post','',0)"
        )
    };
    let state = format!(
        "INSERT INTO `wp_posts` VALUES {},{};\n",
        row(9401, 1),
        row(9402, 702)
    );
    let locked: &'static super::Content =
        Box::leak(Box::new(super::content::default_install_with(&state)));
    for route in [
        "/wp/v2/posts",
        "/wp/v2/search",
        "/wp/v2/search&subtype=post",
    ] {
        let target = format!("/?rest_route={route}&search=Locked");
        let cases: [(&str, &[i64]); 5] = [
            ("visitor", &[]),
            ("subscriber", &[]),
            ("author", &[9402]),
            ("editor", &[9401, 9402]),
            ("administrator", &[9401, 9402]),
        ];
        for (who, found) in cases {
            let (mut ids, total) = ids_and_total_over(locked, who, &target);
            ids.sort_unstable();
            assert_eq!(
                (ids.as_slice(), total),
                (found, found.len().to_string()),
                "{route} {who}"
            );
        }
    }
}

/// A deliberate difference (docs/COMPATIBILITY.md): a post the user may
/// not read is refused as such whatever password is sent; who may read it
/// is told a wrong password is wrong, as in PHP.
#[test]
fn readability_is_decided_before_the_password() {
    let target = "/?rest_route=/wp/v2/posts/9305&password=x";
    let refused = super::get(post_links(), "visitor", target);
    assert_eq!(refused.status, 401);
    assert!(
        String::from_utf8(refused.body)
            .unwrap()
            .contains("\"rest_forbidden\"")
    );
    let wrong = super::get(post_links(), "administrator", target);
    assert_eq!(wrong.status, 403);
    let body = String::from_utf8(wrong.body).unwrap();
    assert!(body.contains("rest_post_incorrect_password"));
}

/// `absint( ( $page - 1 ) * $per_page )` as PHP 8 computes it, for the
/// products that fit an integer and for those that become floats and wrap.
#[test]
fn page_offsets_follow_php_integer_overflow() {
    let cases = [
        (1, 100, 0),
        (3, 10, 20),
        (92_233_720_368_547_758, 100, 9_223_372_036_854_775_700),
        (92_233_720_368_547_759, 100, 9_223_372_036_854_775_800),
        (9_223_372_036_854_775_807, 1, 9_223_372_036_854_775_806),
        // WordPress 7.2's `absint()` caps what overflowed.
        (9_223_372_036_854_775_807, 100, i64::MAX as u64),
        (9_223_372_036_854_775_807, 2, i64::MAX as u64),
        (4_294_967_297, 4_294_967_296, i64::MAX as u64),
        (3_037_000_501, 3_037_000_500, i64::MAX as u64),
    ];
    for (page, per_page, offset) in cases {
        assert_eq!(
            crate::request::page_offset(page, per_page),
            offset,
            "{page} {per_page}"
        );
    }
}

#[test]
fn page_offsets_cast_as_php_wraps_them() {
    let cases = [
        (1, 100, 0),
        (3, 10, 20),
        (92_233_720_368_547_759, 100, 9_223_372_036_854_775_800),
        (9_223_372_036_854_775_807, 1, 9_223_372_036_854_775_806),
        (9_223_372_036_854_775_807, 100, 0),
        (4_294_967_297, 4_294_967_296, 0),
        (3_037_000_501, 3_037_000_500, -9_223_372_036_709_302_272),
    ];
    for (page, per_page, offset) in cases {
        assert_eq!(
            crate::request::page_offset_cast(page, per_page),
            offset,
            "{page} {per_page}"
        );
    }
}

/// The post routes over the Theme Test Data fixture:
/// `reference/rest/posts-ttd.tsv`. `hyscribe-http` replays over the
/// database what this fixture cannot show: the players and galleries of
/// post 555, and post 51, whose blocks show a logged in user more.
#[test]
fn theme_test_data_posts_match_php() {
    let (post_555, post_51) = (
        "\t2f3f726573745f726f7574653d2f77702f76322f706f7374732f353535",
        "\t2f3f726573745f726f7574653d2f77702f76322f706f7374732f3531\t",
    );
    let golden: String = include_str!("../../tests/golden/posts-ttd.tsv")
        .split_inclusive('\n')
        .filter(|line| !line.contains(post_555))
        .filter(|line| line.starts_with("visitor\t") || !line.contains(post_51))
        .collect();
    replay(&golden, (true, false), 6 * 40 - 5, &[]);
}

/// Writes answer 501 once allowed without a writer (`serve()`), and those
/// not ported when given arguments, as do arguments of keywords not ported:
/// `(who, method, target)`.
#[test]
fn writes_and_unported_arguments_answer_501() {
    let requests = [
        ("administrator", "POST", "/?rest_route=/wp/v2/posts"),
        ("administrator", "PUT", "/?rest_route=/wp/v2/posts/1"),
        (
            "visitor",
            "DELETE",
            "/?rest_route=/wp/v2/menu-items/1&force=1",
        ),
        (
            "visitor",
            "GET",
            "/?rest_route=/wp/v2/posts&categories[terms]=1&categories[include_children]=1",
        ),
        (
            "visitor",
            "GET",
            "/?rest_route=/wp/v2/posts&categories[terms]=1&categories[operator]=AND",
        ),
        (
            "visitor",
            "GET",
            "/?rest_route=/wp/v2/posts&categories=1&tags=2&tax_relation=OR",
        ),
        (
            "editor",
            "GET",
            "/?rest_route=/wp/v2/posts&after=2026-01-01T00:00:00",
        ),
    ];
    for (who, method, target) in requests {
        let case = RestCase {
            who: who.into(),
            method: method.into(),
            target: target.into(),
            flags: String::new(),
            status: 501,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        assert_eq!(
            serve_case(&case, false, false).status,
            501,
            "{who} {method} {target}"
        );
    }
}

/// A post with revisions links its history with their count and its
/// newest, as `prepare_links()` adds them.
#[test]
fn revisions_are_linked() {
    let oracle = Oracle {
        role: "",
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: true,
            state: None,
        },
        deny: &[],
    };
    let get = [(
        Key::String(b"_fields".to_vec()),
        Value::String(b"_links".to_vec()),
    )];
    let request = Request {
        method: "GET",
        route: b"/wp/v2/posts/1",
        uri: b"/",
        get: &get,
        post: &[],
        cookie_user: 0,
        origin: None,
        nonce: None,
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
    let body = String::from_utf8(serve(&oracle, &request).body).unwrap();
    let base =
        "http:\\/\\/127.0.0.1:8081\\/index.php?rest_route=\\/wp\\/v2\\/posts\\/1\\/revisions";
    assert!(
        body.contains(&format!(
            "\"version-history\":[{{\"count\":1,\"href\":\"{base}\"}}]"
        )),
        "{body}"
    );
    assert!(
        body.contains(&format!(
            "\"predecessor-version\":[{{\"id\":99,\"href\":\"{base}\\/99\"}}]"
        )),
        "{body}"
    );
}

/// `request` of `who` over the default install, with the extra posts, and
/// the capabilities `deny` names left out.
fn served(who: &'static str, target: &str, ttd: bool, deny: &'static [&'static str]) -> Served {
    let pretty = target.ends_with("#pretty");
    let target = target.trim_end_matches("#pretty");
    let (route, query) = target.split_once('&').unwrap_or((target, ""));
    let get = parse_str(query.as_bytes())
        .as_array()
        .unwrap_or_default()
        .to_vec();
    let (_, user) = role(who);
    let oracle = Oracle {
        role: who,
        fixture: site::Fixture {
            ttd,
            pretty,
            extra: !ttd,
            state: None,
        },
        deny,
    };
    let request = Request {
        method: "GET",
        route: route.as_bytes(),
        uri: b"/",
        get: &get,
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
    serve(&oracle, &request)
}

fn allow(served: &Served) -> &str {
    let allow = served.headers.iter().find(|(name, _)| name == "Allow");
    allow.map_or("", |(_, value)| value.as_str())
}

/// The write permission checks behind `Allow` and `targetHints`, for an
/// administrator who may not edit others' posts nor assign terms: another
/// author, a sticky change or a term rules updates out.
#[test]
fn update_checks_rule_out_writes() {
    const DENY: &[&str] = &["edit_others_posts", "assign_term"];
    for query in ["&author=2", "&sticky=1", "&categories=1"] {
        let served = served(
            "administrator",
            &format!("/wp/v2/posts/1{query}"),
            false,
            DENY,
        );
        assert_eq!(allow(&served), "GET, DELETE", "{query}");
    }
    let served = served("administrator", "/wp/v2/posts/1&categories=1", false, &[]);
    assert_eq!(allow(&served), "GET, POST, PUT, PATCH, DELETE");
}

/// `sticky=1` keeps the sticky posts of `include`.
#[test]
fn sticky_posts_within_include() {
    let served = served(
        "visitor",
        "/wp/v2/posts&sticky=1&include=1241,1&_fields=id",
        true,
        &[],
    );
    assert_eq!(String::from_utf8(served.body).unwrap(), "[{\"id\":1241}]");
}

/// A draft's unset GMT dates come from its local ones; a post without an
/// author links none; a featured image shows as its parent's status, or
/// published without one, to those who may read it.
#[test]
fn drafts_show_their_gmt_dates() {
    let target = "/wp/v2/posts/98&context=edit&_fields=date_gmt,modified_gmt,_links";
    let body = String::from_utf8(served("administrator", target, false, &[]).body).unwrap();
    let dates = "{\"date_gmt\":\"2026-11-02T08:00:00\",\"modified_gmt\":\"2026-11-02T08:00:00\"";
    assert!(body.starts_with(dates), "{body}");
    assert!(!body.contains("\"author\":"), "{body}");
    let media = |id: u64| {
        let href =
            format!("http:\\/\\/127.0.0.1:8081\\/index.php?rest_route=\\/wp\\/v2\\/media\\/{id}");
        format!("\"wp:featuredmedia\":[{{\"embeddable\":true,\"href\":\"{href}\"}}]")
    };
    assert!(body.contains(&media(97)), "{body}");
    let other = served("editor", "/wp/v2/posts/96&_fields=_links", false, &[]);
    let body = String::from_utf8(other.body).unwrap();
    assert!(body.contains(&media(95)), "{body}");
    let private = served("editor", "/wp/v2/posts/92&_fields=_links", false, &[]);
    assert!(body_of(private).contains(&media(93)));
}

/// Actions a user's capabilities rule out are not linked.
#[test]
fn actions_follow_capabilities() {
    const DENY: &[&str] = &[
        "publish_posts",
        "unfiltered_html",
        "edit_others_posts",
        "edit_categories",
        "assign_categories",
        "assign_post_tags",
        "delete_post",
    ];
    let target = "/wp/v2/posts/1&context=edit&_fields=_links";
    let body = String::from_utf8(served("administrator", target, false, DENY).body).unwrap();
    assert!(
        body.contains("\"wp:term\"") && !body.contains("action-"),
        "{body}"
    );
}

/// Embedding a link answers; an error has no links to embed.
#[test]
fn embedding_links() {
    let target = "/wp/v2/posts/98&_embed=author";
    assert_eq!(served("administrator", target, false, &[]).status, 200);
    let missing = served("visitor", "/wp/v2/posts/999", false, &[]);
    let embedded = served("visitor", "/wp/v2/posts/999&_embed", false, &[]);
    assert_eq!(
        (embedded.status, embedded.body),
        (missing.status, missing.body)
    );
}

/// A status asked for twice counts once, and one of the sample
/// permalink's fields comes alone.
#[test]
fn statuses_and_fields_once() {
    let twice = served(
        "editor",
        "/wp/v2/pages&status=draft,Draft&_fields=id",
        false,
        &[],
    );
    let once = served("editor", "/wp/v2/pages&status=draft&_fields=id", false, &[]);
    assert_eq!(twice.body, once.body);
    let target = "/wp/v2/posts/1&context=edit&_fields=generated_slug";
    let slug = served("administrator", target, false, &[]);
    assert_eq!(
        String::from_utf8(slug.body).unwrap(),
        "{\"generated_slug\":\"hello-world\"}"
    );
}

fn body(served: Served) -> String {
    String::from_utf8(served.body).unwrap()
}

/// What only some data shows: sticky posts stay out of a list limited to
/// some posts, `_fields` asks for status fields by name, `private` is a
/// status for those who read private pages without editing them, and a
/// draft's sample permalink is a published post's.
#[test]
fn edges_of_the_lists() {
    let target = "/wp/v2/posts&ignore_sticky=0&include=1&_fields=id";
    assert_eq!(body(served("visitor", target, true, &[])), "[{\"id\":1}]");
    let statuses = body(served(
        "visitor",
        "/wp/v2/statuses/publish&_fields=name.x,slug",
        false,
        &[],
    ));
    assert!(
        statuses.contains("\"slug\"") && !statuses.contains("\"name\""),
        "{statuses}"
    );
    const NO_EDIT: &[&str] = &["edit_pages"];
    let private = served("editor", "/wp/v2/pages&status=private", false, NO_EDIT);
    assert_eq!(private.status, 200);
    assert_eq!(
        served("editor", "/wp/v2/pages&status=draft", false, NO_EDIT).status,
        400
    );
    let target = "/wp/v2/posts/98&context=edit&_fields=permalink_template#pretty";
    let template = body(served("administrator", target, false, &[]));
    assert_eq!(
        template,
        "{\"permalink_template\":\"http:\\/\\/127.0.0.1:8081\\/%postname%\\/\"}"
    );
}

/// A post's own excerpt shows without rendering its content, which an
/// embed of the site's own page leaves not ported.
#[test]
fn excerpts_need_no_content() {
    let embed = served(
        "visitor",
        "/wp/v2/posts/94&context=embed&_fields=excerpt",
        false,
        &[],
    );
    assert_eq!(embed.status, 200);
    assert_eq!(served("visitor", "/wp/v2/posts/94", false, &[]).status, 501);
}

/// One such post leaves a list it is in not ported, and so does its
/// revision the list of revisions.
#[test]
fn a_list_with_an_own_embed_is_not_ported() {
    for target in ["/wp/v2/posts&include=94", "/wp/v2/posts/94/revisions"] {
        let status = served("administrator", target, false, &[]).status;
        assert_eq!(status, 501, "{target}");
        let excerpts = format!("{target}&_fields=excerpt");
        let status = served("administrator", &excerpts, false, &[]).status;
        assert_eq!(status, 200, "{excerpts}");
    }
}

fn body_of(served: Served) -> String {
    String::from_utf8(served.body).unwrap()
}

/// The categories' create action asks for `edit_categories`, the tags'
/// for `assign_post_tags`; without `DISALLOW_UNFILTERED_HTML`, unfiltered
/// HTML is an action of administrators.
#[test]
fn term_actions_ask_their_capabilities() {
    let target = "/wp/v2/posts/1&context=edit&_fields=_links";
    let allowed = served(
        "administrator",
        target,
        false,
        &["DISALLOW_UNFILTERED_HTML"],
    );
    assert!(body_of(allowed).contains("action-unfiltered-html"));
    let target = "/wp/v2/posts/1&context=edit&_fields=_links";
    let links = body(served("administrator", target, false, &["edit_categories"]));
    assert!(!links.contains("action-create-categories") && links.contains("action-create-tags"));
}

/// A site reads its users through `reads()` unless it says otherwise:
/// `/users/me` finds the fixture's administrator.
#[test]
fn users_are_read_through_the_site_reads() {
    let served = served(
        "administrator",
        "/wp/v2/users/me&_fields=id,slug",
        false,
        &[],
    );
    assert_eq!(
        String::from_utf8_lossy(&served.body),
        r#"{"id":1,"slug":"admin"}"#
    );
}

/// The sample slug of a post whose title makes a number is the suffix
/// `wp_unique_post_slug()` gave the saved post so the link reads no date
/// archive, unless the post already answers to the number itself. A page's
/// slug goes through no such check, and the link keeps its token.
#[test]
fn numeric_sample_slugs_keep_their_suffix() {
    let oracle = Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: false,
            pretty: true,
            extra: false,
            state: None,
        },
        deny: &[],
    };
    let context = Context {
        catalog: Default::default(),
        site: &oracle,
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
    };
    let post = |title: &str, name: &str, post_type: &str| Post {
        id: 1169,
        title: title.as_bytes().to_vec(),
        name: name.as_bytes().to_vec(),
        status: "publish".into(),
        post_type: post_type.into(),
        ..Post::default()
    };
    let slug = |post: &Post| crate::posts::prepare::sample_permalink(&context, post).1;
    // The stored name is another one, so the number would read as a year
    // in the first position of `/%postname%/` and gets its suffix back.
    assert_eq!(slug(&post("1169", "1169-2", "post")), b"1169-2");
    // The post already answers to the number, so nothing changes.
    assert_eq!(slug(&post("1169", "1169", "post")), b"1169");
    // A page's number only reads as a page number, which the check of
    // a date archive leaves out.
    assert_eq!(slug(&post("1169", "1169-2", "page")), b"1169");
    // A page's link keeps its token, under the ancestors' path it has.
    let page = crate::posts::prepare::sample_permalink(&context, &post("About", "about", "page")).0;
    assert_eq!(page, b"http://127.0.0.1:8081/%pagename%/");
    let link = crate::posts::prepare::sample_permalink(&context, &post("1169", "1169-2", "post")).0;
    assert_eq!(link, b"http://127.0.0.1:8081/%postname%/");
}
