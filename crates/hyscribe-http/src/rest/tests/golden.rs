// SPDX-License-Identifier: AGPL-3.0-or-later

//! The PHP oracle's answers to the post routes (`reference/rest/posts.tsv`
//! and `posts-ttd.tsv`), replayed over the fixture databases for a visitor
//! and each role, as `reference/rest/users.sql` gives the users their
//! roles; `%nonce%` is each user's nonce.

use hyscribe_auth::caps::CapPost;
use hyscribe_db::Db;
use hyscribe_testkit::{RestCase, rest_cases, rest_headers};
use sha2::{Digest, Sha256};

use super::super::*;
use crate::tests::fixture_config;

/// A user of `role`, or the fixture's own user for the administrator.
struct AsRole<'a> {
    rest: Rest<'a>,
    role: &'static str,
}

const ROLES: [(&str, u64); 5] = [
    ("administrator", 1),
    ("editor", 701),
    ("author", 702),
    ("contributor", 703),
    ("subscriber", 704),
];

impl CapabilityData for AsRole<'_> {
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        CapabilityData::option(&self.rest.reads, name)
    }
    fn user_meta(&self, user_id: u64, key: &str) -> Option<Vec<u8>> {
        let role = self.role;
        match key {
            "wp_capabilities" if user_id > 1 => {
                Some(format!("a:1:{{s:{}:\"{role}\";b:1;}}", role.len()).into_bytes())
            }
            _ => CapabilityData::user_meta(&self.rest.reads, user_id, key),
        }
    }
    fn user_exists(&self, user_id: u64) -> bool {
        user_id > 1 || CapabilityData::user_exists(&self.rest.reads, user_id)
    }
    fn post(&self, id: u64) -> Option<CapPost> {
        CapabilityData::post(&self.rest.reads, id)
    }
    fn post_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        CapabilityData::post_meta(&self.rest.reads, id, key)
    }
    fn comment_post(&self, id: u64) -> Option<u64> {
        CapabilityData::comment_post(&self.rest.reads, id)
    }
    fn term_taxonomy(&self, id: u64) -> Option<String> {
        CapabilityData::term_taxonomy(&self.rest.reads, id)
    }
    fn constant(&self, name: &str) -> bool {
        CapabilityData::constant(&self.rest.reads, name)
    }
}

impl hyscribe_rest::Site for AsRole<'_> {
    fn switched(&self) -> bool {
        false
    }
    fn terms(&self, query: &TermQuery) -> Vec<Term> {
        self.rest.terms(query)
    }
    fn count_terms(&self, query: &TermQuery) -> u64 {
        self.rest.count_terms(query)
    }
    fn term_taxonomy_ids(&self, query: &TermQuery) -> Vec<u64> {
        self.rest.term_taxonomy_ids(query)
    }
    fn term_link(&self, taxonomy: &str, term: &Term) -> String {
        self.rest.term_link(taxonomy, term)
    }
    fn table_prefix(&self) -> String {
        self.rest.table_prefix()
    }
    fn comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        hyscribe_rest::Site::comments(&self.rest, query)
    }
    fn listed_comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.rest.listed_comments(query)
    }
    fn count_comments(&self, query: &CommentQuery) -> u64 {
        self.rest.count_comments(query)
    }
    fn comment_link(&self, comment: &Comment) -> String {
        self.rest.comment_link(comment)
    }
    fn users(&self, query: &UserQuery) -> Vec<User> {
        self.rest.users(query)
    }
    fn count_users(&self, query: &UserQuery) -> u64 {
        self.rest.count_users(query)
    }
    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        CapabilityData::user_meta(self, id, key)
    }
    fn user_meta_all(&self, id: u64, key: &str) -> Vec<Option<Vec<u8>>> {
        self.rest.user_meta_all(id, key)
    }
    fn user_registered(&self, id: u64) -> String {
        self.rest.user_registered(id)
    }
    fn allcaps(&self, id: u64) -> Vec<(Key, Value)> {
        self.rest.allcaps(id)
    }
    fn author_link(&self, user: &User) -> String {
        self.rest.author_link(user)
    }
    fn count_user_posts(&self, author: u64, types: &[(String, bool)]) -> u64 {
        self.rest.count_user_posts(author, types)
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.rest.wp_hash(data)
    }
    fn embed_secret(&self) -> String {
        self.rest.embed_secret()
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        self.rest.posts_of_type(post_type)
    }
    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
        self.rest.latest_revision(post)
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        hyscribe_rest::Site::option(&self.rest, name)
    }
    fn rest_url(&self, path: &str) -> String {
        self.rest.rest_url(path)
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
        user != 0 && Capabilities::load(self, "wp_", user).has_cap(self, cap, args)
    }
    fn public_users(&self) -> bool {
        self.rest.public_users()
    }
    fn reads(&self) -> &dyn RenderSite {
        self.rest.reads()
    }
    fn theme(&self) -> &hyscribe_render::theme::Theme {
        self.rest.theme()
    }
    fn packaged_themes(&self) -> Vec<hyscribe_rest::PackagedTheme> {
        self.rest.packaged_themes()
    }
    fn nav_menus(&self) -> Vec<(String, String)> {
        self.rest.nav_menus()
    }
    fn widget_form(&self, base: &str, shown: (&str, &Value), agent: &[u8]) -> Option<String> {
        self.rest.widget_form(base, shown, agent)
    }
    fn widget_preview(
        &self,
        request: &hyscribe_render::site::Request,
        widget: (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        self.rest.widget_preview(request, widget)
    }
    fn sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        self.rest.sidebars()
    }
    fn retrieve_widgets(&self) -> Option<Vec<(Key, Value)>> {
        self.rest.retrieve_widgets()
    }
}

/// The site of the fixture `database`, as the oracle sees it, under
/// `/%postname%/` permalinks when `pretty`.
async fn site(database: &str, pretty: bool) -> Site {
    let mut config = fixture_config();
    config.name = database.into();
    let db = Db::connect(&config)
        .await
        .expect(hyscribe_testkit::NO_FIXTURE_DATABASE);
    let home = Some("http://127.0.0.1:8081".to_string());
    let mut site = Site::load(db, home.clone(), home).await.unwrap();
    if pretty {
        Arc::make_mut(&mut site.options)
            .insert("permalink_structure".into(), b"/%postname%/".to_vec());
        site.build_rewriter();
    }
    site
}

/// `case` served by HyScribe's API over `site`.
pub(super) fn serve_case(site: &Site, handle: &Handle, case: &RestCase) -> hyscribe_rest::Served {
    serve_case_by((site, None), handle, case)
}

/// [`serve_case`] with the routes of the extensions running, if any.
pub(super) fn serve_case_by(
    (site, plugins): (&Site, Option<Routes<'_>>),
    handle: &Handle,
    case: &RestCase,
) -> hyscribe_rest::Served {
    let (path, query) = case.target.split_once('?').unwrap_or((&case.target, ""));
    let get = parse_str(query.as_bytes())
        .as_array()
        .unwrap_or_default()
        .to_vec();
    let route = match hyscribe_phpser::lookup(&get, "rest_route") {
        Some(route) => route.to_php_string(),
        None => path.strip_prefix("/wp-json").unwrap().as_bytes().to_vec(),
    };
    let (role, user) = ROLES
        .iter()
        .find(|(role, _)| *role == case.who)
        .copied()
        .unwrap_or(("", 0));
    let mut rest = Rest::new(
        LoginReads::new(site, handle.clone(), now()),
        site,
        user,
        plugins,
    );
    rest.reads.render_as(user);
    let as_role = AsRole { rest, role };
    let request = hyscribe_rest::Request {
        method: &case.method,
        route: &route,
        uri: case.target.as_bytes(),
        get: &get,
        post: &[],
        cookie_user: user,
        origin: case.flag("origin").then_some(b"http://example.test"),
        nonce: (user != 0).then_some(b"%nonce%"),
        own_nonce: None,
        remote_addr: b"",
        postpass: None,
        user_agent: None,
        method_override: None,
        content_type: case.flag("json").then_some(b"application/json"),
        body: &case.sent,
        host: case.flag("localhost").then_some(b"localhost:8081"),
        now: now(),
        client: None,
    };
    hyscribe_rest::answer(&as_role, &request)
        .served()
        .unwrap_or_else(hyscribe_rest::Served::not_ported)
}

/// Every case of `golden` over `database`, its bodies compared whole or by
/// their sha256 when `hashed`, but those `unported` or flagged `refused`, answered 501; an index
/// flagged `listed` has the routes HyScribe serves only.
async fn replay(
    database: &str,
    golden: &'static str,
    hashed: bool,
    count: usize,
    unported: &'static [(&'static str, &'static str)],
) {
    let plain = site(database, false).await;
    let pretty = site(database, true).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        let cases = rest_cases(golden);
        assert_eq!(cases.len(), count);
        for case in &cases {
            let site = if case.flag("pretty") { &pretty } else { &plain };
            let served = serve_case(site, &handle, case);
            let what = format!("{} {} {}", case.who, case.method, case.target);
            if case.flag("refused")
                || unported.iter().any(|(who, target)| {
                    *target == case.target
                        && (*who == "*" || *who == "user" && case.who != "visitor")
                })
            {
                assert_eq!(served.status, 501, "{what}");
                assert!(served.headers.is_empty() && served.body.is_empty());
                continue;
            }
            assert_eq!(served.status, case.status, "{what}");
            // A deliberate difference: a low role is shown less than PHP
            // shows it (`RestCase::kept_private`), so only the status is PHP's.
            if case.kept_private() {
                continue;
            }
            let mut php = case.headers.clone();
            php.sort();
            assert_eq!(rest_headers(&served.headers), php, "{what}");
            let body = if hashed {
                let digest = Sha256::digest(&served.body);
                digest
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<String>()
                    .into_bytes()
            } else {
                served.body
            };
            let ours = String::from_utf8_lossy(&body);
            let [credit, own] = super::CREDIT;
            let php = String::from_utf8_lossy(&case.body).replace(credit, own);
            let listed = case.flag("listed") && super::listed_like(&php, &ours);
            assert!(ours == php || listed, "{what}\nours {ours}\nPHP {php}");
        }
    })
    .await
    .unwrap();
}

/// Requests HyScribe answers 501 that PHP would answer, not recorded as
/// PHP writes on them or they are writes: `(who, method, target)`.
async fn unported(database: &str, requests: &'static [(&str, &str, &str)]) {
    let site = site(database, false).await;
    let handle = Handle::current();
    tokio::task::spawn_blocking(move || {
        for (who, method, target) in requests {
            let case = RestCase {
                who: (*who).into(),
                method: (*method).into(),
                target: (*target).into(),
                flags: String::new(),
                status: 501,
                headers: Vec::new(),
                body: Vec::new(),
                sent: Vec::new(),
            };
            let served = serve_case(&site, &handle, &case);
            assert_eq!(served.status, 501, "{who} {method} {target}");
        }
    })
    .await
    .unwrap();
}

/// The index over the site's options and theme, as PHP gives it
/// (`reference/rest/index.list`), but for the routes not served.
#[tokio::test]
async fn index_matches_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/index.tsv");
    replay("wordpress", golden, false, 6 * 44, &[]).await;
}

/// Writes answer 501, as do arguments not ported (`meta` on terms).
#[tokio::test]
async fn posts_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/posts.tsv");
    replay("wordpress", golden, false, 6 * 105, &[]).await;
    unported(
        "wordpress",
        &[
            ("administrator", "POST", "/?rest_route=/wp/v2/posts"),
            ("administrator", "PUT", "/?rest_route=/wp/v2/posts/1"),
            ("visitor", "POST", "/?rest_route=/wp/v2/categories&meta=x"),
        ],
    )
    .await;
}

/// Over the Theme Test Data fixture. Post 51's blocks show a logged in user
/// more: `rendered_theme_test_data_matches_php` reads it as each user.
#[tokio::test]
async fn theme_test_data_posts_match_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/posts-ttd.tsv");
    let post_51 = "\t2f3f726573745f726f7574653d2f77702f76322f706f7374732f3531\t";
    let golden: String = golden
        .split_inclusive('\n')
        .filter(|line| line.starts_with("visitor\t") || !line.contains(post_51))
        .collect();
    replay("wordpress_ttd", golden.leak(), true, 6 * 42 - 5, &[]).await;
}

/// The block renderer (MVP 4.4), but the blocks whose rendering here is
/// not PHP's, flagged `refused`.
#[tokio::test]
async fn block_renderer_matches_php() {
    let golden = include_str!("../../../../hyscribe-rest/tests/golden/renderer.tsv");
    replay("wordpress", golden, false, 6 * 47, &[]).await;
}

/// `after`, `before`, `modified_after` and `modified_before` on posts and
/// pages over the live database (`reference/rest/post-dates.sql`): named
/// zone, fixed offset, dates with offsets, both columns, strict bounds,
/// search, paging, `X-WP-Total`, `Link`, visitor vs editor, and invalid
/// dates.
#[tokio::test(flavor = "multi_thread")]
async fn post_dates_filter_over_the_database() {
    async fn ask(site: &Arc<Site>, target: &str, auth: Option<(&str, &str)>) -> Response {
        let mut builder = axum::http::Request::builder()
            .method("GET")
            .uri(target)
            .header(header::HOST, "127.0.0.1:8081");
        if let Some((cookie, nonce)) = auth {
            builder = builder.header(header::COOKIE, cookie);
            builder = builder.header("x-wp-nonce", nonce);
        }
        super::send(site, builder, "").await
    }
    async fn ids(site: &Arc<Site>, route: &str, auth: Option<(&str, &str)>) -> Vec<i64> {
        let target = format!("/?rest_route=/wp/v2/{route}&_fields=id");
        let response = ask(site, &target, auth).await;
        let status = response.status().as_u16();
        let text = super::body(response).await;
        assert_eq!(status, 200, "{text}");
        let data = hyscribe_phpser::json_decode(text.as_bytes()).unwrap();
        data.as_array()
            .unwrap()
            .iter()
            .map(|(_, item)| item.get_str("id").unwrap().to_int())
            .collect()
    }

    let _saves = crate::admin::tests::SAVES.lock().await;
    let state = include_str!("../../../../../reference/rest/post-dates.sql");
    super::writes::fresh_with(state).await;
    let dir = tempfile::tempdir().unwrap();
    let site = super::writes::saves_site(dir.path()).await;
    let (cookie, nonce) = super::log_in_as(&site, "editor", 701).await;

    // Named time zone `Asia/Kolkata`: each argument alone, strict bounds, both columns.
    let q = "posts&after=2026-11-02T10:00:00";
    assert_eq!(ids(&site, q, None).await, [9403]);
    let q = "posts&before=2026-11-02T10:00:00";
    assert_eq!(ids(&site, q, None).await, [9401, 1]);
    let q = "posts&modified_after=2026-11-04T16:00:00";
    assert_eq!(ids(&site, q, None).await, [9401]);
    let q = "posts&modified_before=2026-11-04T16:00:00";
    assert_eq!(ids(&site, q, None).await, [9402, 1]);
    let q = "posts&after=2026-11-02T00:00:00&modified_after=2026-11-04T00:00:00";
    assert_eq!(ids(&site, q, None).await, [9403]);

    // Dates with their own offsets under `Asia/Kolkata`.
    let q = "posts&after=2026-11-02T04:30:00Z";
    assert_eq!(ids(&site, q, None).await, [9403]);
    let q = "posts&after=2026-11-02T04:29:59Z";
    assert_eq!(ids(&site, q, None).await, [9403, 9402]);
    let q = "posts&before=2026-11-02T06:30:00%2B02:00";
    assert_eq!(ids(&site, q, None).await, [9401, 1]);

    // Pages.
    let q = "pages&after=2026-11-01T00:00:00";
    assert_eq!(ids(&site, q, None).await, [9405]);
    let q = "pages&modified_before=2026-11-05T00:00:00";
    assert_eq!(ids(&site, q, None).await, [2]);

    // Search, paging, `X-WP-Total` and `Link`.
    let paged = "/?rest_route=/wp/v2/posts&search=Autumn&after=2026-10-31T00:00:00&\
        per_page=1&page=2&_fields=id";
    let response = ask(&site, paged, None).await;
    assert_eq!(response.status(), StatusCode::OK);
    let header = |name| response.headers().get(name).unwrap().to_str().unwrap();
    assert_eq!(header("x-wp-total"), "3");
    assert_eq!(header("x-wp-totalpages"), "3");
    let link = header("link");
    assert!(
        link.contains("rel=\"prev\"") && link.contains("rel=\"next\""),
        "{link}"
    );
    let text = super::body(response).await;
    assert_eq!(text, r#"[{"id":9402}]"#);

    // Visitor vs editor on drafts and `context=edit`.
    let drafts = "posts&after=2026-11-02T10:00:00&status=draft,publish";
    let drafts_uri = format!("/?rest_route=/wp/v2/{drafts}&_fields=id");
    let refused = ask(&site, &drafts_uri, None).await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    let editor = Some((cookie.as_str(), nonce.as_str()));
    assert_eq!(ids(&site, drafts, editor).await, [9403, 9404]);

    let edit = "posts&after=2026-11-02T10:00:00&context=edit";
    let edit_uri = format!("/?rest_route=/wp/v2/{edit}&_fields=id");
    let denied = ask(&site, &edit_uri, None).await;
    assert_eq!(denied.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(ids(&site, edit, editor).await, [9403]);

    // Invalid date answers 400 with PHP's code and message.
    let bad_uri = "/?rest_route=/wp/v2/posts&modified_after=bad";
    let bad = ask(&site, bad_uri, None).await;
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
    let text = super::body(bad).await;
    assert!(
        text.contains("\"code\":\"rest_invalid_param\"")
            && text.contains("\"code\":\"rest_invalid_date\"")
            && text.contains("\"Invalid date.\""),
        "{text}"
    );

    // Fixed `gmt_offset` (-4) with no `timezone_string`.
    let mut offset_site = Arc::into_inner(site).unwrap();
    let options = Arc::make_mut(&mut offset_site.options);
    options.insert("timezone_string".into(), Vec::new());
    options.insert("gmt_offset".into(), b"-4".to_vec());
    let offset_site = Arc::new(offset_site);
    let q = "posts&after=2026-11-02T14:00:00Z";
    assert_eq!(ids(&offset_site, q, None).await, [9403]);
    let q = "posts&after=2026-11-02T13:59:59Z";
    assert_eq!(ids(&offset_site, q, None).await, [9403, 9402]);
}
