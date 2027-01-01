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
    fn switched(&self) -> bool {
        false
    }
    fn packaged_themes(&self) -> Vec<crate::PackagedTheme> {
        Vec::new()
    }
    fn nav_menus(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        Vec::new()
    }
    fn retrieve_widgets(&self) -> Option<Vec<(Key, Value)>> {
        None
    }
    fn widget_preview(
        &self,
        _: &hyscribe_render::site::Request,
        _: (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        None
    }
    fn widget_form(&self, _: &str, _: (&str, &Value), _: &[u8]) -> Option<String> {
        None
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
    /// The files `reference/rest/filesize-golden.sh` makes, the two of the
    /// media fixture that are there, and no others, unless `deny` says there
    /// is no uploads folder (`no_uploads`).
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
            "2026/10/big.jpg" => Some(825_000),
            "2026/10/big-scaled.jpg" => Some(390_000),
            _ => None,
        }
    }
    fn uploads_basedir(&self) -> Option<Vec<u8>> {
        (!self.deny.contains(&"no_uploads")).then(|| b"/uploads".to_vec())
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
    /// The terms a query names by `include` that the fixture's posts have in
    /// its taxonomy; no other query is answered.
    fn terms(&self, query: &TermQuery) -> Vec<Term> {
        let named = query.include.iter();
        named
            .filter_map(|id| self.fixture.term(*id, &query.taxonomy))
            .collect()
    }
    fn count_terms(&self, _: &TermQuery) -> u64 {
        0
    }
    fn term_taxonomy_ids(&self, _: &TermQuery) -> Vec<u64> {
        Vec::new()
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
    fn listed_comments(
        &self,
        query: &hyscribe_model::CommentQuery,
    ) -> Vec<hyscribe_model::CommentRow> {
        self.comments(query)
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
    fn count_user_posts(&self, _: u64, _: &[(String, bool)]) -> u64 {
        0
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        let query = PostQuery {
            post_types: vec![post_type.into()],
            limit: u32::MAX,
            ..PostQuery::default()
        };
        self.fixture.query(&query)
    }
    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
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
        let revisions = self.fixture.query(&query);
        let count = revisions.len() as u64;
        revisions.first().map(|revision| (revision.id, count))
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
        ("visitor", "POST", "/?rest_route=/wp/v2/categories&meta=x"),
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

/// A post's own excerpt shows without rendering its content, and so does a
/// post holding the address of the site's own page, as the front end does.
#[test]
fn excerpts_need_no_content() {
    let embed = served(
        "visitor",
        "/wp/v2/posts/94&context=embed&_fields=excerpt",
        false,
        &[],
    );
    assert_eq!(embed.status, 200);
    assert_eq!(served("visitor", "/wp/v2/posts/94", false, &[]).status, 200);
}

#[test]
fn rendered_guids_take_the_filter_and_raw_guids_keep_the_row() {
    use hyscribe_testkit::hooks::recorded;

    for (id, path) in [(1, "posts/1"), (9111, "posts/1/revisions/9111")] {
        let ask = |fields: &str| {
            let case = RestCase {
                who: "administrator".into(),
                method: "GET".into(),
                target: format!("/?rest_route=/wp/v2/{path}&context=edit&_fields={fields}"),
                flags: String::new(),
                status: 0,
                headers: Vec::new(),
                body: Vec::new(),
                sent: Vec::new(),
            };
            let answer = Value::String(b"changed&guid".to_vec());
            let (served, fired) = recorded(&[("get_the_guid", answer)], || {
                serve_case(&case, false, true)
            });
            assert_eq!(served.status, 200);
            let body = hyscribe_phpser::json_decode(&served.body).unwrap();
            let calls: Vec<_> = fired
                .into_iter()
                .filter(|(hook, ..)| hook == "get_the_guid")
                .collect();
            (body, calls)
        };
        let (body, calls) = ask("guid");
        let guid = body.get_str("guid").unwrap();
        let raw = guid.get_str("raw").unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(&calls[0].1, raw);
        assert_eq!(calls[0].2, [Value::Int(id)]);
        assert_eq!(
            guid.get_str("rendered").unwrap().as_bytes().unwrap(),
            b"changed&guid"
        );
        assert_ne!(guid.get_str("rendered"), Some(raw));
        let (only, calls) = ask("guid.raw");
        assert_eq!(only.get_path(&["guid", "raw"]), Some(raw));
        assert_eq!(calls.len(), usize::from(id == 1));
        assert!(ask("id").1.is_empty());
    }
}

/// The filters of a post's revisions and of its preview's address: revisions
/// turned off are none, and an autosave's link is the callback's.
#[test]
fn the_revisions_filters_run() {
    use hyscribe_testkit::hooks::recorded;
    let ask = |answers: &[(&str, Value)], target: &str| {
        let case = RestCase {
            who: "administrator".into(),
            method: "GET".into(),
            target: format!("/?rest_route={target}"),
            flags: String::new(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        let (served, _) = recorded(answers, || serve_case(&case, false, true));
        assert_eq!(served.status, 200, "{target}");
        body_of(served)
    };
    let off = [("wp_revisions_to_keep", Value::Int(0))];
    let history = "/wp/v2/posts/1&_fields=_links";
    assert!(!ask(&[], history).contains("\"count\":0"));
    assert!(ask(&[], history).contains("predecessor-version"));
    let none = ask(&off, history);
    assert!(
        none.contains("\"version-history\":[{\"count\":0,"),
        "{none}"
    );
    assert!(!none.contains("predecessor-version"), "{none}");
    let revisions = "/wp/v2/posts/1/revisions&_fields=id";
    assert_ne!(ask(&[], revisions), "[]");
    assert_eq!(ask(&off, revisions), "[]");
    let post = hyscribe_model::Post {
        password: b"secret".to_vec(),
        ..Default::default()
    };
    let handed = crate::posts::without_password(&post);
    let Value::Object { properties, .. } = handed else {
        panic!("{handed:?}");
    };
    let password = hyscribe_phpser::lookup(&properties, "post_password");
    assert_eq!(password, Some(&Value::String(Vec::new())));
    let link = [("preview_post_link", Value::String(b"/own".to_vec()))];
    let autosaves = "/wp/v2/posts/1/autosaves&context=edit&_fields=preview_link";
    let shown = ask(&link, autosaves);
    assert!(shown.contains("\"preview_link\":\"\\/own\""), "{shown}");
}

/// Such a post is in a list, and so is its revision in the list of
/// revisions, with the address as its link.
#[test]
fn a_list_with_an_own_address_is_served() {
    for target in ["/wp/v2/posts&include=94", "/wp/v2/posts/94/revisions"] {
        let status = served("administrator", target, false, &[]).status;
        assert_eq!(status, 200, "{target}");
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

/// A user who may post unfiltered HTML has the content as it comes and the
/// title trimmed; any other has both filtered.
#[test]
fn unfiltered_html_is_stored_as_it_comes() {
    let oracle = Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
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
        endpoint_nonce: None,
    };
    let stored = |unfiltered| {
        crate::posts::write::as_stored(
            &context,
            unfiltered,
            b"<p onclick=\"x()\">a</p>".to_vec(),
            b" T ",
        )
    };
    assert_eq!(
        stored(true),
        (b"<p onclick=\"x()\">a</p>".to_vec(), b"T".to_vec())
    );
    assert_eq!(stored(false), (b"<p>a</p>".to_vec(), b"T".to_vec()));
}

/// The sample slug of a post whose title makes a number is the suffix
/// `wp_unique_post_slug()` gave the saved post so the link reads no date
/// archive, unless the post already answers to the number itself. A page's
/// number always gets it, and the link keeps its token.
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
        endpoint_nonce: None,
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
    // A page's number would read as a page of its parent, with the
    // pagination base too, whatever the page answers to.
    assert_eq!(slug(&post("1169", "1169", "page")), b"1169-2");
    assert_eq!(slug(&post("page12", "other", "page")), b"page12-2");
    assert_eq!(slug(&post("page", "other", "page")), b"page");
    assert_eq!(slug(&post("page12", "other", "post")), b"page12");
    // A page's link keeps its token, under the ancestors' path it has.
    let page = crate::posts::prepare::sample_permalink(&context, &post("About", "about", "page")).0;
    assert_eq!(page, b"http://127.0.0.1:8081/%pagename%/");
    let link = crate::posts::prepare::sample_permalink(&context, &post("1169", "1169-2", "post")).0;
    assert_eq!(link, b"http://127.0.0.1:8081/%postname%/");
}

/// The IDs in a collection's JSON answer, asserting HTTP 200.
fn listed_ids(served: &Served) -> Vec<i64> {
    let body = String::from_utf8_lossy(&served.body);
    assert_eq!(served.status, 200, "{body}");
    let data = hyscribe_phpser::json_decode(&served.body).unwrap();
    data.as_array()
        .unwrap()
        .iter()
        .map(|(_, item)| item.get_str("id").unwrap().to_int())
        .collect()
}

/// The value of header `name` (ASCII case insensitive) on `served`.
fn header_value<'a>(served: &'a Served, name: &str) -> Option<&'a str> {
    served
        .headers
        .iter()
        .find(|(header, _)| header.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// `after`, `before`, `modified_after` and `modified_before` on posts and
/// pages over `reference/rest/post-dates.sql` (named zone `Asia/Kolkata`):
/// each alone with strict bounds, two and four together, both columns,
/// dates with offsets of their own, search, paging, `X-WP-Total` and
/// `Link`, as a visitor and an editor, and invalid dates returning 400.
#[test]
fn post_date_arguments_filter_collections() {
    use crate::response::text;
    static CONTENT: OnceLock<super::Content> = OnceLock::new();
    let content = CONTENT.get_or_init(|| {
        super::content::default_install_with(include_str!(
            "../../../../reference/rest/post-dates.sql"
        ))
    });
    let ask = |who: &str, target: &str| super::get(content, who, target);
    let get = |who: &str, route: &str| {
        let target = format!("/?rest_route=/wp/v2/{route}&_fields=id");
        listed_ids(&ask(who, &target))
    };
    let posts = |query: &str| get("visitor", &format!("posts&{query}"));
    let pages = |query: &str| get("visitor", &format!("pages&{query}"));

    // Each argument alone, with strict comparison on `post_date` and `post_modified`.
    assert_eq!(posts("after=2026-11-02T10:00:00"), [9403]);
    assert_eq!(posts("after=2026-11-02T09:59:59"), [9403, 9402]);
    assert_eq!(posts("before=2026-11-02T10:00:00"), [9401, 1]);
    assert_eq!(posts("before=2026-11-02T10:00:01"), [9402, 9401, 1]);
    assert_eq!(posts("modified_after=2026-11-04T16:00:00"), [9401]);
    let mod_after = "modified_after=2026-11-04T15:59:59";
    assert_eq!(posts(mod_after), [9403, 9401]);
    let mod_before = "modified_before=2026-11-04T16:00:00";
    assert_eq!(posts(mod_before), [9402, 1]);
    let mod_before_next = "modified_before=2026-11-04T16:00:01";
    assert_eq!(posts(mod_before_next), [9403, 9402, 1]);

    // Two together on each column, both columns together, and all four.
    let range = "after=2026-11-01T00:00:00&before=2026-11-03T00:00:00";
    assert_eq!(posts(range), [9402, 9401]);
    let mod_range = "modified_after=2026-11-02T00:00:00&modified_before=2026-11-05T00:00:00";
    assert_eq!(posts(mod_range), [9403, 9402]);
    let both = "after=2026-11-02T00:00:00&modified_after=2026-11-04T00:00:00";
    assert_eq!(posts(both), [9403]);
    let all = "after=2026-10-31T00:00:00&before=2026-11-04T00:00:00&\
        modified_after=2026-11-02T00:00:00&modified_before=2026-11-05T00:00:00";
    assert_eq!(posts(all), [9403, 9402]);

    // Dates with their own offsets (`Z`, `+02:00`, `-04:00`, short `+02`,
    // fractional seconds, space separator, lowercase `t`) under `Asia/Kolkata`.
    assert_eq!(posts("after=2026-11-02T04:30:00Z"), [9403]);
    assert_eq!(posts("after=2026-11-02T04:29:59Z"), [9403, 9402]);
    let plus2 = "before=2026-11-02T06:30:00%2B02:00";
    assert_eq!(posts(plus2), [9401, 1]);
    let plus2_next = "before=2026-11-02T06:30:01%2B02:00";
    assert_eq!(posts(plus2_next), [9402, 9401, 1]);
    let minus4 = "after=2026-11-02T00:30:00-04:00";
    assert_eq!(posts(minus4), [9403]);
    let frac = "after=2026-11-02t06:30:00.5%2B02";
    assert_eq!(posts(frac), [9403]);
    let space = "after=2026-11-02%2009:59:59";
    assert_eq!(posts(space), [9403, 9402]);

    // Pages on both columns.
    assert_eq!(pages("after=2026-11-01T00:00:00"), [9405]);
    assert_eq!(pages("before=2026-11-01T00:00:00"), [2]);
    assert_eq!(pages("modified_after=2026-11-05T00:00:00"), [9405]);
    assert_eq!(pages("modified_before=2026-11-05T00:00:00"), [2]);

    // Visitor vs editor: drafts and `context=edit`.
    let drafts =
        "/?rest_route=/wp/v2/posts&after=2026-11-02T10:00:00&status=draft,publish&_fields=id";
    let refused = ask("visitor", drafts);
    assert_eq!(refused.status, 400);
    let refused_json = hyscribe_phpser::json_decode(&refused.body).unwrap();
    let status_code = refused_json.get_path(&["data", "details", "status", "code"]);
    assert_eq!(status_code, Some(&text("rest_forbidden_status")));
    let editor_drafts = ask("editor", drafts);
    assert_eq!(listed_ids(&editor_drafts), [9403, 9404]);
    assert_eq!(header_value(&editor_drafts, "X-WP-Total"), Some("2"));

    let edit_only = "/?rest_route=/wp/v2/posts&after=2026-11-02T10:00:00&context=edit&_fields=id";
    assert_eq!(ask("visitor", edit_only).status, 401);
    assert_eq!(listed_ids(&ask("editor", edit_only)), [9403]);

    let edit_window = "/?rest_route=/wp/v2/posts&after=2026-11-02T10:00:00&\
        before=2026-11-03T00:00:00&status=draft,publish&context=edit&_fields=id";
    assert_eq!(ask("visitor", edit_window).status, 400);
    assert_eq!(listed_ids(&ask("editor", edit_window)), [9404]);

    // Search, paging, `X-WP-Total`, `X-WP-TotalPages`, `Link`, empty and out-of-range pages.
    let searched = "/?rest_route=/wp/v2/posts&search=Autumn&after=2026-10-31T00:00:00&\
        per_page=1&_fields=id";
    let page1 = ask("visitor", &format!("{searched}&page=1"));
    assert_eq!(listed_ids(&page1), [9403]);
    assert_eq!(header_value(&page1, "X-WP-Total"), Some("3"));
    assert_eq!(header_value(&page1, "X-WP-TotalPages"), Some("3"));
    let link1 = header_value(&page1, "Link").unwrap();
    assert!(
        link1.contains("rel=\"next\"") && !link1.contains("rel=\"prev\""),
        "{link1}"
    );
    assert!(
        link1.contains("page=2") && link1.contains("after=2026-10-31T00%3A00%3A00"),
        "{link1}"
    );

    let page2 = ask("visitor", &format!("{searched}&page=2"));
    assert_eq!(listed_ids(&page2), [9402]);
    assert_eq!(header_value(&page2, "X-WP-Total"), Some("3"));
    assert_eq!(header_value(&page2, "X-WP-TotalPages"), Some("3"));
    let link2 = header_value(&page2, "Link").unwrap();
    assert!(
        link2.contains("rel=\"prev\"") && link2.contains("rel=\"next\""),
        "{link2}"
    );
    assert!(link2.contains("page=1"), "{link2}");
    assert!(link2.contains("page=3"), "{link2}");

    let past = ask("visitor", &format!("{searched}&page=4"));
    assert_eq!(past.status, 400);
    let past_body = String::from_utf8_lossy(&past.body);
    assert!(past_body.contains("rest_post_invalid_page_number"));

    let empty = ask(
        "visitor",
        "/?rest_route=/wp/v2/posts&after=2026-12-01T00:00:00&_fields=id",
    );
    assert!(listed_ids(&empty).is_empty());
    assert_eq!(header_value(&empty, "X-WP-Total"), Some("0"));
    assert_eq!(header_value(&empty, "X-WP-TotalPages"), Some("0"));
    let empty_link = header_value(&empty, "Link").unwrap();
    assert!(
        !empty_link.contains("rel=\"prev\"") && !empty_link.contains("rel=\"next\""),
        "{empty_link}"
    );

    // Pretty permalinks preserve the URL-encoded date parameter in `Link`.
    let pretty_target =
        "/wp-json/wp/v2/posts?after=2026-10-31T00:00:00%2B05:30&per_page=1&page=2&_fields=id";
    let pretty = super::serve_over(
        content,
        &RestCase {
            who: "visitor".into(),
            method: "GET".into(),
            target: pretty_target.into(),
            flags: "pretty".into(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        },
    );
    assert_eq!(listed_ids(&pretty), [9402]);
    let pretty_link = header_value(&pretty, "Link").unwrap();
    assert!(
        pretty_link.contains("after=2026-10-31T00%3A00%3A00%2B05%3A30"),
        "{pretty_link}"
    );

    // Invalid dates answer 400 with PHP's code and message.
    for (param, value) in [
        ("after", "bad"),
        ("before", "2026-13-01T00:00:00"),
        ("modified_after", "2026-11-01"),
        ("modified_before", "2026-11-01T00:00:00-0130"),
    ] {
        let target = format!("/?rest_route=/wp/v2/posts&{param}={value}");
        let served = ask("visitor", &target);
        assert_eq!(served.status, 400, "{param}={value}");
        let json = hyscribe_phpser::json_decode(&served.body).unwrap();
        assert_eq!(json.get_str("code"), Some(&text("rest_invalid_param")));
        let msg = format!("Invalid parameter(s): {param}");
        assert_eq!(json.get_str("message"), Some(&text(msg)));
        let param_msg = json.get_path(&["data", "params", param]);
        assert_eq!(param_msg, Some(&text("Invalid date.")));
        let detail_code = json.get_path(&["data", "details", param, "code"]);
        assert_eq!(detail_code, Some(&text("rest_invalid_date")));
        let detail_msg = json.get_path(&["data", "details", param, "message"]);
        assert_eq!(detail_msg, Some(&text("Invalid date.")));
    }
    let bad_type = "/?rest_route=/wp/v2/posts&after[]=2026-11-01T00:00:00";
    let array_param = ask("visitor", bad_type);
    assert_eq!(array_param.status, 400);
    let json = hyscribe_phpser::json_decode(&array_param.body).unwrap();
    let code = json.get_path(&["data", "details", "after", "code"]);
    assert_eq!(code, Some(&text("rest_invalid_type")));
}

/// Named time zones with daylight saving transitions (`America/New_York`),
/// fixed numeric offsets (`gmt_offset`), and registered custom post types
/// (`Kind::Own`) filter by date in the site's time zone.
#[test]
fn post_date_arguments_handle_dst_offsets_and_own_types() {
    // Named zone with DST: 2026-10-31 is EDT (-04:00), 2026-11-02 is EST (-05:00).
    let ny_sql = "\
INSERT INTO `wp_options` VALUES (9942,'timezone_string','America/New_York','on');\n\
INSERT INTO `wp_posts` VALUES \
(9421,1,'2026-10-31 12:00:00','2026-10-31 16:00:00','Oct.','Oct post','','publish','open','open','','oct-post','','','2026-10-31 12:00:00','2026-10-31 16:00:00','',0,'http://127.0.0.1:8081/?p=9421',0,'post','',0),\
(9422,1,'2026-11-02 12:00:00','2026-11-02 17:00:00','Nov.','Nov post','','publish','open','open','','nov-post','','','2026-11-02 12:00:00','2026-11-02 17:00:00','',0,'http://127.0.0.1:8081/?p=9422',0,'post','',0);\n";
    let ny = super::content::default_install_with(ny_sql);
    let ny: &'static super::Content = Box::leak(Box::new(ny));
    let ny_ids = |query: &str| {
        let target = format!("/?rest_route=/wp/v2/posts&{query}&_fields=id");
        listed_ids(&super::get(ny, "visitor", &target))
    };
    assert_eq!(ny_ids("after=2026-10-31T16:00:00Z"), [9422]);
    assert_eq!(ny_ids("after=2026-10-31T15:59:59Z"), [9422, 9421]);
    assert!(ny_ids("after=2026-11-02T17:00:00Z").is_empty());
    assert_eq!(ny_ids("after=2026-11-02T16:59:59Z"), [9422]);

    // Fixed `gmt_offset` (-4) with empty `timezone_string`, plus a registered type.
    let offset_sql = "\
INSERT INTO `wp_options` VALUES (9943,'gmt_offset','-4','on');\n\
INSERT INTO `wp_posts` VALUES \
(9431,1,'2026-11-01 10:00:00','2026-11-01 14:00:00','Book one.','Book one','','publish','open','open','','book-one','','','2026-11-05 14:00:00','2026-11-05 18:00:00','',0,'http://127.0.0.1:8081/?p=9431',0,'ext_book','',0),\
(9432,1,'2026-11-03 10:00:00','2026-11-03 14:00:00','Book two.','Book two','','publish','open','open','','book-two','','','2026-11-03 12:00:00','2026-11-03 16:00:00','',0,'http://127.0.0.1:8081/?p=9432',0,'ext_book','',0);\n";
    let offset = super::content::default_install_with(offset_sql);
    let offset: &'static super::Content = Box::leak(Box::new(offset));
    let book = super::own_types::post_type(
        "ext_book",
        r#"{"public":true,"show_in_rest":true,"rest_base":"books"}"#,
    );
    let site = super::Oracle {
        registered: vec![book],
        ..super::Oracle::over(offset, false)
    };
    let ask_book = |target: &str| {
        serve_with(
            &site,
            &RestCase {
                who: "visitor".into(),
                method: "GET".into(),
                target: target.into(),
                flags: String::new(),
                status: 0,
                headers: Vec::new(),
                body: Vec::new(),
                sent: Vec::new(),
            },
        )
    };
    let books = |query: &str| {
        let target = format!("/?rest_route=/wp/v2/books&{query}&_fields=id");
        listed_ids(&ask_book(&target))
    };
    // 2026-11-01 10:00:00 at -04:00 is 14:00:00Z.
    assert_eq!(books("after=2026-11-01T14:00:00Z"), [9432]);
    assert_eq!(books("after=2026-11-01T13:59:59Z"), [9432, 9431]);
    assert_eq!(books("modified_after=2026-11-04T00:00:00"), [9431]);
    assert_eq!(books("modified_before=2026-11-04T00:00:00"), [9432]);
    let bad = ask_book("/?rest_route=/wp/v2/books&after=bad");
    assert_eq!(bad.status, 400);
}

/// `rest_{$post_type}_query` receives `date_query` built in PHP's order:
/// `before`, `modified_before`, `after`, `modified_after`, with
/// `column => post_modified` for the modified arguments, and empty when
/// no date argument is sent.
#[test]
fn rest_post_query_receives_date_query_args() {
    struct Capture {
        hook: &'static str,
        args: std::sync::Mutex<Vec<Value>>,
    }
    impl hyscribe_model::hooks::Dispatch for Capture {
        fn attached(&self, hook: &str) -> bool {
            hook == self.hook
        }
        fn filter(&self, _: &str, value: Value, _: &[Value]) -> Value {
            self.args.lock().unwrap().push(value.clone());
            value
        }
        fn action(&self, _: &str, _: &[Value]) {}
    }
    let state = include_str!("../../../../reference/rest/post-dates.sql");
    let content = super::content::default_install_with(state);
    let content: &'static super::Content = Box::leak(Box::new(content));
    let capture = |hook: &'static str, target: &str| {
        let cap = std::sync::Arc::new(Capture {
            hook,
            args: std::sync::Mutex::default(),
        });
        let dispatch: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> = cap.clone();
        let served =
            hyscribe_model::hooks::scoped(&dispatch, || super::get(content, "visitor", target));
        let seen = cap.args.lock().unwrap().clone();
        (served, seen)
    };

    // Without date arguments, `date_query` is empty.
    let target = "/?rest_route=/wp/v2/posts&_fields=id";
    let (served, seen) = capture("rest_post_query", target);
    assert_eq!(served.status, 200);
    let empty = Value::Array(Vec::new());
    assert_eq!(seen[0].get_str("date_query"), Some(&empty));

    // With all four arguments, order is `before`, `modified_before`, `after`, `modified_after`.
    let all = "/?rest_route=/wp/v2/posts\
        &after=2026-10-31T00:00:00\
        &modified_after=2026-11-02T00:00:00\
        &before=2026-11-04T00:00:00\
        &modified_before=2026-11-05T00:00:00\
        &_fields=id";
    let (served, seen) = capture("rest_post_query", all);
    assert_eq!(listed_ids(&served), [9403, 9402]);
    let expected = br#"[
        {"before":"2026-11-04T00:00:00","column":"post_date"},
        {"before":"2026-11-05T00:00:00","column":"post_modified"},
        {"after":"2026-10-31T00:00:00","column":"post_date"},
        {"after":"2026-11-02T00:00:00","column":"post_modified"}
    ]"#;
    let expected = hyscribe_phpser::json_decode(expected).unwrap();
    assert_eq!(seen[0].get_str("date_query"), Some(&expected));

    // `rest_page_query` receives the same shape on pages.
    let page_target = "/?rest_route=/wp/v2/pages&modified_after=2026-11-05T00:00:00&_fields=id";
    let (served, seen) = capture("rest_page_query", page_target);
    assert_eq!(listed_ids(&served), [9405]);
    let expected_page = br#"[{"after":"2026-11-05T00:00:00","column":"post_modified"}]"#;
    let expected_page = hyscribe_phpser::json_decode(expected_page).unwrap();
    assert_eq!(seen[0].get_str("date_query"), Some(&expected_page));
}

/// Without date parameters, `PostQuery.dates` stays `None`.
#[test]
fn empty_date_clauses_leave_query_dates_none() {
    let oracle = super::Oracle::over(super::content::default_install(), false);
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
    let params = crate::request::Params::default();
    assert!(crate::posts::date_clauses(&context, &params).is_none());
}

/// A revision's delete answers as PHP checks it: the parent's 404, the right
/// to delete the parent, the revision's 404, the right to view it, then the
/// refusal; and an offset of 0 wins over the page of a list of revisions.
#[test]
fn deleting_a_revision_checks_its_parts_in_order() {
    let ask = |who: &'static str, deny: &'static [&'static str], method: &str, target: &str| {
        let case = RestCase {
            who: who.into(),
            method: method.into(),
            target: format!("/?rest_route={target}"),
            flags: String::new(),
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
            sent: Vec::new(),
        };
        let oracle = Oracle {
            role: who,
            fixture: site::Fixture {
                ttd: false,
                pretty: false,
                extra: false,
                state: Some(site::with_media(false)),
            },
            deny,
        };
        let served = serve_with(&oracle, &case);
        (served.status, body_of(served))
    };
    let delete = |who, deny, target: &str| ask(who, deny, "DELETE", target);
    let code = |answer: (u16, String), code: &str, status: u16| {
        assert_eq!(answer.0, status, "{}", answer.1);
        assert!(answer.1.contains(code), "{}", answer.1);
    };
    let revision = "/wp/v2/posts/1/revisions/9111";
    code(
        delete("administrator", &[], "/wp/v2/posts/0/revisions/9111"),
        "rest_post_invalid_parent",
        404,
    );
    code(
        delete("administrator", &[], "/wp/v2/posts/1/revisions/99999"),
        "rest_post_invalid_id",
        404,
    );
    let answer = delete("contributor", &[], revision);
    assert!(
        answer.1.contains("delete revisions of this post"),
        "{}",
        answer.1
    );
    code(answer, "rest_cannot_delete", 403);
    let answer = delete("editor", &["edit_post"], revision);
    assert!(
        answer.1.contains("view revisions of this post"),
        "{}",
        answer.1
    );
    code(answer, "rest_cannot_read", 403);
    let answer = delete("administrator", &[], revision);
    assert!(answer.1.contains("delete this revision"), "{}", answer.1);
    code(answer, "rest_cannot_delete", 403);

    let ids = |query: &str| {
        let target = format!("/wp/v2/posts/1/revisions&_fields=id&per_page=1{query}");
        let (status, body) = ask("administrator", &[], "GET", &target);
        assert_eq!(status, 200, "{body}");
        body
    };
    assert_ne!(ids("&page=2"), ids("&page=1"));
    assert_eq!(ids("&offset=0&page=2"), ids("&page=1"));
}
