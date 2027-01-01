// SPDX-License-Identifier: AGPL-3.0-or-later

//! The posts controller's writes (MVP 4.3) where the goldens of
//! `reference/rest/post-writes.list` and `site-writes.list` cannot reach:
//! the plans the checks give, the request bodies read, and the answers once
//! written, over the default install with the extra posts, a site changed
//! where a case needs it.

use hyscribe_model::{Comment, CommentQuery, CommentRow, Term, TermQuery, User, UserQuery};
use hyscribe_phpser::{Key, Value, lookup, parse_str};
use hyscribe_render::site::Site as Reads;
use hyscribe_render::theme::Theme;

use super::posts::Oracle;
use super::{answer, site, written};
use crate::request::{content_type, is_json_media_type};
use crate::*;

/// The default install with the extra posts, as `role` sees it.
fn oracle(role: &'static str, deny: &'static [&'static str]) -> Oracle {
    Oracle {
        role,
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: true,
            state: None,
        },
        deny,
    }
}

/// The oracle's site with `options`, post meta, posts and the Trash
/// changed.
struct Changed {
    oracle: Oracle,
    options: Vec<(&'static str, &'static [u8])>,
    meta: Vec<(u64, &'static str, &'static [u8])>,
    usermeta: Vec<(u64, &'static str, &'static [u8])>,
    posts: Vec<Post>,
    trash: bool,
    media_trash: bool,
    /// Comments added to the fixture's.
    comments: Vec<CommentRow>,
}

/// Whether `row` is one `query` selects, by the columns the tests use.
fn selects(query: &CommentQuery, row: &CommentRow) -> bool {
    let comment = &row.comment;
    let kind = String::from_utf8_lossy(&comment.comment_type).into_owned();
    let listed = |ids: &[u64], id: u64| ids.is_empty() || ids.contains(&id);
    listed(&query.include, comment.id)
        && listed(&query.parents, comment.parent)
        && listed(&query.posts, comment.post_id)
        && listed(&query.authors, comment.user_id)
        && query
            .approved
            .as_ref()
            .is_none_or(|a| a.contains(&row.approved))
        && (query.types.is_empty() || query.types.contains(&kind))
        && !query.excluded_types.contains(&kind)
}

impl Site for Changed {
    fn switched(&self) -> bool {
        false
    }
    fn packaged_themes(&self) -> Vec<crate::PackagedTheme> {
        self.oracle.packaged_themes()
    }
    fn nav_menus(&self) -> Vec<(String, String)> {
        self.oracle.nav_menus()
    }
    fn sidebars(&self) -> Vec<hyscribe_render::classic::Sidebar> {
        self.oracle.sidebars()
    }
    fn retrieve_widgets(&self) -> Option<Vec<(Key, Value)>> {
        self.oracle.retrieve_widgets()
    }
    fn widget_preview(
        &self,
        request: &hyscribe_render::site::Request,
        widget: (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        self.oracle.widget_preview(request, widget)
    }
    fn widget_form(&self, base: &str, shown: (&str, &Value), agent: &[u8]) -> Option<String> {
        self.oracle.widget_form(base, shown, agent)
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        self.oracle.wp_hash(data)
    }
    fn embed_secret(&self) -> String {
        self.oracle.embed_secret()
    }
    fn option(&self, name: &str) -> Option<Vec<u8>> {
        let changed = self.options.iter().find(|(known, _)| *known == name);
        changed.map_or_else(
            || self.oracle.option(name),
            |(_, value)| Some(value.to_vec()),
        )
    }
    fn rest_url(&self, path: &str) -> String {
        self.oracle.rest_url(path)
    }
    fn verify_nonce(&self, nonce: &[u8], action: &str) -> bool {
        self.oracle.verify_nonce(nonce, action)
    }
    fn create_nonce(&self) -> String {
        self.oracle.create_nonce()
    }
    fn nonce(&self, action: &str) -> String {
        self.oracle.nonce(action)
    }
    fn can(&self, user: u64, cap: &str, args: &[Value]) -> bool {
        // `edit_comment` is `edit_post` of the comment's post.
        let added = match (cap, args) {
            ("edit_comment", [Value::Int(id)]) => self
                .comments
                .iter()
                .find(|row| i64::try_from(row.comment.id) == Ok(*id)),
            _ => None,
        };
        if let Some(row) = added {
            let post = Value::Int(i64::try_from(row.comment.post_id).unwrap_or_default());
            return self.oracle.can(user, "edit_post", &[post]);
        }
        self.oracle.can(user, cap, args)
    }
    fn terms(&self, query: &TermQuery) -> Vec<Term> {
        self.oracle.terms(query)
    }
    fn count_terms(&self, query: &TermQuery) -> u64 {
        self.oracle.count_terms(query)
    }
    fn term_taxonomy_ids(&self, query: &TermQuery) -> Vec<u64> {
        self.oracle.term_taxonomy_ids(query)
    }
    fn term_link(&self, taxonomy: &str, term: &Term) -> String {
        self.oracle.term_link(taxonomy, term)
    }
    fn post(&self, id: u64) -> Option<Post> {
        let changed = self.posts.iter().find(|post| post.id == id).cloned();
        changed.or_else(|| self.oracle.post(id))
    }
    fn table_prefix(&self) -> String {
        self.oracle.table_prefix()
    }
    fn comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        let added = self.comments.iter().filter(|row| selects(query, row));
        let mut rows = self.oracle.comments(query);
        rows.extend(added.cloned());
        rows
    }
    fn listed_comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.comments(query)
    }
    fn count_comments(&self, query: &CommentQuery) -> u64 {
        self.comments(query).len() as u64
    }
    fn comment_link(&self, comment: &Comment) -> String {
        self.oracle.comment_link(comment)
    }
    /// The fixture's user, and a subscriber (704) beside the administrator.
    fn user(&self, id: u64) -> Option<User> {
        let other = (id == 704).then(|| self.oracle.user(1)).flatten();
        self.oracle
            .user(id)
            .or_else(|| other.map(|user| User { id, ..user }))
    }
    fn users(&self, query: &UserQuery) -> Vec<User> {
        self.oracle.users(query)
    }
    fn count_users(&self, query: &UserQuery) -> u64 {
        self.oracle.count_users(query)
    }
    fn user_meta(&self, id: u64, key: &str) -> Option<Vec<u8>> {
        let changed = self
            .usermeta
            .iter()
            .find(|(user, name, _)| *user == id && *name == key);
        changed.map_or_else(
            || self.oracle.user_meta(id, key),
            |(_, _, value)| Some(value.to_vec()),
        )
    }
    fn user_registered(&self, id: u64) -> String {
        self.oracle.user_registered(id)
    }
    fn allcaps(&self, id: u64) -> Vec<(Key, Value)> {
        self.oracle.allcaps(id)
    }
    fn author_link(&self, user: &User) -> String {
        self.oracle.author_link(user)
    }
    fn count_user_posts(&self, author: u64, types: &[(String, bool)]) -> u64 {
        self.oracle.count_user_posts(author, types)
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        self.oracle.posts_of_type(post_type)
    }
    fn post_meta(&self, post: u64, key: &str) -> Option<Vec<u8>> {
        let changed = self
            .meta
            .iter()
            .find(|(id, name, _)| *id == post && *name == key);
        changed.map_or_else(
            || self.oracle.post_meta(post, key),
            |(_, _, value)| Some(value.to_vec()),
        )
    }
    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
        self.oracle.latest_revision(post)
    }
    fn public_users(&self) -> bool {
        self.oracle.public_users()
    }
    fn uses_trash(&self) -> bool {
        self.trash
    }
    fn uses_media_trash(&self) -> bool {
        self.media_trash
    }
    fn reads(&self) -> &dyn Reads {
        self.oracle.reads()
    }
    fn theme(&self) -> &Theme {
        self.oracle.theme()
    }
}

/// The administrator's site with `options` and `posts` changed.
fn changed(options: Vec<(&'static str, &'static [u8])>, posts: Vec<Post>) -> Changed {
    Changed {
        oracle: oracle("administrator", &[]),
        options,
        meta: Vec::new(),
        usermeta: Vec::new(),
        posts,
        trash: true,
        media_trash: false,
        comments: Vec::new(),
    }
}

/// `get_theme_mods()` without `theme_mods_{$stylesheet}` reads the mods
/// stored under the deprecated `mods_{$current_theme}`.
#[test]
fn theme_mods_fall_back_to_the_deprecated_option() {
    let options: Vec<(&str, &[u8])> = vec![
        ("current_theme", b"Old Name"),
        ("mods_Old Name", b"a:1:{s:1:\"a\";i:1;}"),
    ];
    let site = changed(options, Vec::new());
    let mods = site.theme_mods("hyscribe-none");
    assert_eq!(mods.get_str("a"), Some(&Value::Int(1)));
}

/// A request of `user` for `target` with `body` of the content type `kind`.
pub(super) struct Asked {
    method: &'static str,
    route: Vec<u8>,
    get: Vec<(Key, Value)>,
    body: Vec<u8>,
    kind: Option<&'static [u8]>,
    post: Vec<(Key, Value)>,
    user: u64,
    postpass: Option<&'static [u8]>,
}

impl Asked {
    pub(super) fn new(who: &str, method: &'static str, target: &str, body: &str) -> Asked {
        let (route, query) = target.split_once('&').unwrap_or((target, ""));
        let get = parse_str(query.as_bytes()).as_array().unwrap().to_vec();
        Asked {
            method,
            route: route.as_bytes().to_vec(),
            get,
            body: body.as_bytes().to_vec(),
            kind: Some(b"application/json"),
            post: Vec::new(),
            user: super::role(who).1,
            postpass: None,
        }
    }

    fn request(&self) -> Request<'_> {
        Request {
            method: self.method,
            route: &self.route,
            uri: b"/",
            get: &self.get,
            post: &self.post,
            cookie_user: self.user,
            origin: None,
            nonce: (self.user != 0).then_some(b"%nonce%"),
            own_nonce: None,
            remote_addr: b"",
            postpass: self.postpass,
            user_agent: None,
            method_override: None,
            content_type: self.kind,
            body: &self.body,
            host: None,
            now: 0,
            client: None,
        }
    }
}

/// What `asked` comes to on `site`: its answer, or its plan and the answer
/// once written as `outcome` says.
pub(super) fn on(site: &dyn Site, asked: &Asked, outcome: Outcome) -> (Option<Plan>, Served) {
    let request = asked.request();
    match answer(site, &request) {
        Answer::Served(served) | Answer::Fatal(served) => (None, served),
        Answer::Write(pending) => {
            let plan = pending.plan.clone();
            let served = written(site, &request, *pending, outcome).served();
            (Some(plan), served.unwrap())
        }
    }
}

/// The plan of `who`'s `method target` with the JSON `body`.
fn plan(who: &'static str, method: &'static str, target: &str, body: &str) -> Save {
    let (plan, _) = on(
        &oracle(who, &[]),
        &Asked::new(who, method, target, body),
        Outcome::Written(1),
    );
    match plan.map(|plan| plan.write) {
        Some(Write::Save(save)) => *save,
        other => panic!("{other:?}"),
    }
}

/// The answer to `who`'s `method target` with the JSON `body`, written as
/// `outcome` says where it plans a write.
fn answered(who: &'static str, method: &'static str, target: &str, body: &str) -> Served {
    on(
        &oracle(who, &[]),
        &Asked::new(who, method, target, body),
        Outcome::Written(1),
    )
    .1
}

fn text_of(served: &Served) -> String {
    String::from_utf8_lossy(&served.body).into_owned()
}

/// A create gives `wp_insert_post()` the fields given, sanitized, and what
/// to do after: a new post is unstuck unless asked, its terms set, its
/// featured image and template cleared; its answer is a 201 with its
/// `Location`.
#[test]
fn a_create_plans_its_fields() {
    let body = r#"{"title":"T","content":"C","excerpt":{"raw":"E"},"status":"draft","slug":"A Slug","author":1,"comment_status":"closed","ping_status":"open","categories":[1,-3],"tags":[],"featured_media":0,"template":"","date":"2026-01-02T03:04:05"}"#;
    let save = plan("administrator", "POST", "/wp/v2/posts", body);
    let some = |text: &str| Some(text.as_bytes().to_vec());
    assert_eq!(
        save,
        Save {
            post_type: "post".into(),
            title: some("T"),
            content: some("C"),
            excerpt: some("E"),
            status: Some("draft".into()),
            // The extra posts' site is two hours east of UTC.
            date: Some(("2026-01-02 03:04:05".into(), "2026-01-02 01:04:05".into())),
            edit_date: true,
            slug: some("a-slug"),
            unique_slug: Some(0),
            author: Some(1),
            comment_status: Some("closed".into()),
            ping_status: Some("open".into()),
            sticky: Some(false),
            thumbnail: Some(0),
            template: Some(Vec::new()),
            categories: Some(vec![1]),
            tags: Some(Vec::new()),
            ..Save::default()
        }
    );
    let served = answered("administrator", "POST", "/wp/v2/posts", body);
    assert_eq!(served.status, 201);
    let location = served.headers.iter().find(|(name, _)| name == "Location");
    let posts = "http://127.0.0.1:8081/index.php?rest_route=/wp/v2/posts/1";
    assert_eq!(location.map(|(_, value)| value.as_str()), Some(posts));
}

/// Each term is set once and only terms that exist, which leaves the rows
/// `wp_set_object_terms()` leaves, so a long list costs the write nothing.
#[test]
fn terms_are_set_once_each() {
    let body = r#"{"title":"T","categories":[1,1,999,1],"tags":[999,999]}"#;
    let save = plan("administrator", "POST", "/wp/v2/posts", body);
    assert_eq!(
        (save.categories, save.tags),
        (Some(vec![1]), Some(Vec::new()))
    );
}

/// The dates as `rest_get_date_with_gmt()` reads them: with a zone of
/// their own, or the site's, and a null resetting both.
#[test]
fn dates_are_read_with_their_zones() {
    for (body, date) in [
        (
            r#"{"date":"2026-01-02T03:04:05Z"}"#,
            ("2026-01-02 05:04:05", "2026-01-02 03:04:05"),
        ),
        (
            r#"{"date":"2026-01-02T03:04:05+01:00"}"#,
            ("2026-01-02 04:04:05", "2026-01-02 02:04:05"),
        ),
        (
            r#"{"date":"2026-01-02T03:04:05-05"}"#,
            ("2026-01-02 10:04:05", "2026-01-02 08:04:05"),
        ),
        (
            r#"{"date_gmt":"2026-01-02T03:04:05"}"#,
            ("2026-01-02 05:04:05", "2026-01-02 03:04:05"),
        ),
        (
            r#"{"date":"2026-01-02T03:04:05","date_gmt":null}"#,
            ("", ""),
        ),
    ] {
        let save = plan("administrator", "POST", "/wp/v2/posts/1", body);
        let date = Some((date.0.to_string(), date.1.to_string()));
        assert_eq!(save.date, date, "{body}");
    }
    // The post's own date changes nothing.
    let post = oracle("", &[]).post(1).unwrap();
    let local = post.date.replace(' ', "T");
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        &format!(r#"{{"date":"{local}"}}"#),
    );
    assert_eq!((save.date, save.edit_date), (None, false));
    let gmt = post.date_gmt.replace(' ', "T");
    let body = format!(r#"{{"date_gmt":"{gmt}"}}"#);
    let save = plan("administrator", "POST", "/wp/v2/posts/1", &body);
    assert_eq!((save.date, save.edit_date), (None, false));
}

/// `title`, `content` and `excerpt` are strings or arrays' `raw`, an empty
/// title's not taken, and a `raw` that is not a string not ported.
#[test]
fn texts_are_strings_or_raw() {
    let body = r#"{"title":{"raw":""},"content":{"raw":null},"excerpt":5,"slug":"0"}"#;
    let save = plan("administrator", "POST", "/wp/v2/posts/1", body);
    assert_eq!((save.title, save.content, save.excerpt), (None, None, None));
    assert_eq!(save.unique_slug, None);
    let body = r#"{"title":{"raw":"R"},"content":{"raw":""}}"#;
    let save = plan("administrator", "POST", "/wp/v2/posts/1", body);
    let texts = (save.title.as_deref(), save.content.as_deref());
    assert_eq!(texts, (Some(&b"R"[..]), Some(&b""[..])));
    let served = answered(
        "administrator",
        "POST",
        "/wp/v2/posts",
        r#"{"content":{"raw":5}}"#,
    );
    assert_eq!(served.status, 501);
}

/// Publishing and private posts need `publish_posts`; the post's own status
/// is valid whatever the schema says, and changes nothing.
#[test]
fn statuses_need_their_capabilities() {
    let refused = answered(
        "contributor",
        "POST",
        "/wp/v2/posts",
        r#"{"title":"x","status":"private"}"#,
    );
    assert!(
        text_of(&refused).contains("create private posts"),
        "{}",
        text_of(&refused)
    );
    let save = plan(
        "editor",
        "POST",
        "/wp/v2/posts",
        r#"{"title":"x","status":"future"}"#,
    );
    assert_eq!(save.status.as_deref(), Some("future"));
    let body = r#"{"title":"x","status":"publish"}"#;
    let refused = answered("contributor", "POST", "/wp/v2/posts", body);
    assert!(
        text_of(&refused).contains("publish posts"),
        "{}",
        text_of(&refused)
    );
    // A draft is given no unique slug without one asked for.
    let save = plan(
        "author",
        "POST",
        "/wp/v2/posts",
        r#"{"title":"x","status":"draft"}"#,
    );
    assert_eq!(save.unique_slug, None);
    // An author may publish a new post, `publish_posts`, as no post yet.
    let asked = Asked::new("author", "POST", "/wp/v2/posts", r#"{"title":"x"}"#);
    let (planned, _) = on(&oracle("author", &[]), &asked, Outcome::Written(1));
    assert!(planned.is_some_and(|planned| planned.can_publish));
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"status":"publish"}"#,
    );
    assert_eq!(save.status, None);
    // A draft's own status, not one a client may ask for, passes too.
    let draft = Post {
        status: "auto-draft".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![draft]);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"status":"auto-draft"}"#,
    );
    let (plan, _) = on(&site, &asked, Outcome::Written(1));
    assert!(plan.is_some());
}

/// Another author must exist, and an ID below 1 never does.
#[test]
fn authors_are_checked() {
    let save = plan(
        "editor",
        "POST",
        "/wp/v2/posts",
        r#"{"title":"x","author":1}"#,
    );
    assert_eq!(save.author, Some(1));
    for author in ["999", "-1"] {
        let body = format!(r#"{{"title":"x","author":{author}}}"#);
        let served = answered("administrator", "POST", "/wp/v2/posts", &body);
        assert!(text_of(&served).contains("rest_invalid_author"), "{author}");
    }
}

/// A sticky post takes no password, nor a protected post stickiness, unless
/// a post password cookie was sent, which is not ported.
#[test]
fn sticky_posts_have_no_password() {
    let sticky = changed(vec![("sticky_posts", b"a:1:{i:0;i:1;}")], Vec::new());
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"password":"pw"}"#,
    );
    let (_, served) = on(&sticky, &asked, Outcome::Written(1));
    assert!(text_of(&served).contains("A sticky post can not be password protected."));
    // No password, or a new post, is no matter: not even with 0 among the
    // sticky posts.
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"password":""}"#,
    );
    assert!(on(&sticky, &asked, Outcome::Written(1)).0.is_some());
    let zero = changed(vec![("sticky_posts", b"a:1:{i:0;i:0;}")], Vec::new());
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts",
        r#"{"password":"pw"}"#,
    );
    assert!(on(&zero, &asked, Outcome::Written(1)).0.is_some());
    let protected = Post {
        password: b"pw".to_vec(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![protected]);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"sticky":true}"#,
    );
    let served = on(&site, &asked, Outcome::Written(1)).1;
    assert_eq!(served.status, 400);
    assert!(text_of(&served).contains("A password protected post can not be set to sticky."));
    let with_cookie = Asked {
        postpass: Some(b"$P$BFzroBKJgtcSLIksDUxRimUUJiGnld0"),
        ..Asked::new(
            "administrator",
            "POST",
            "/wp/v2/posts/1",
            r#"{"sticky":true}"#,
        )
    };
    // A cookie that opens the post leaves it unprotected for the check.
    assert_eq!(on(&site, &with_cookie, Outcome::Written(1)).1.status, 200);
    let wrong = Asked {
        postpass: Some(b"$P$BFzroBKJgtcSLIksDUxRimUUJiGnld1"),
        ..Asked::new(
            "administrator",
            "POST",
            "/wp/v2/posts/1",
            r#"{"sticky":true}"#,
        )
    };
    assert_eq!(on(&site, &wrong, Outcome::Written(1)).1.status, 400);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"title":"x"}"#,
    );
    assert!(on(&site, &asked, Outcome::Written(1)).0.is_some());
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"password":"","sticky":true}"#,
    );
    assert_eq!(save.sticky, Some(true));
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"password":"","sticky":false}"#,
    );
    assert_eq!(
        (save.password, save.sticky),
        (Some(Vec::new()), Some(false))
    );
}

/// The host calls no `auth_callback` by name: only one that answers yes to
/// everyone, or none, leaves a registered meta writable.
#[test]
fn an_auth_callback_that_cannot_be_asked_refuses_the_meta() {
    let written = |given: &str| {
        let args = format!(r#"{{"type":"string","single":true,"show_in_rest":true{given}}}"#);
        let site = super::Oracle {
            metas: vec![RegisteredMeta {
                subtype: String::new(),
                key: "ext_note".into(),
                args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
            }],
            ..super::Oracle::over(super::content::default_install(), false)
        };
        let body = r#"{"meta":{"ext_note":"x"}}"#;
        let asked = Asked::new("administrator", "POST", "/wp/v2/posts/1", body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
            panic!("not planned: {given}");
        };
        (save.registered_meta.len(), served.status)
    };
    for open in [
        "",
        r#","auth_callback":null"#,
        r#","auth_callback":"""#,
        r#","auth_callback":"__return_true""#,
    ] {
        assert_eq!(written(open), (1, 200), "{open}");
    }
    for closed in [
        r#","auth_callback":"__return_false""#,
        r#","auth_callback":"ext_may_edit""#,
        r#","auth_callback":["Ext","may_edit"]"#,
    ] {
        assert_eq!(written(closed), (0, 403), "{closed}");
    }
}

/// The meta of an extension's post is asked for once it is written, as
/// `map_meta_cap()` maps `edit_post`: a published one takes the published
/// capability, and only another's private one takes the private.
#[test]
fn a_meta_is_written_as_the_new_status_and_author_allow() {
    let written = |caps: &[&str], body: &str| {
        let ticket = super::own_types::post_type(
            "ext_ticket",
            r#"{"public":true,"show_in_rest":true,"rest_base":"tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":["title","author","custom-fields"]}"#,
        );
        let caps = [&["edit_tickets", "publish_tickets"], caps].concat();
        let site = super::own_types::posts_site(vec![ticket], &caps, false);
        let asked = Asked::new("administrator", "POST", "/wp/v2/tickets", body);
        let (plan, served) = on(&site, &asked, Outcome::Written(9801));
        let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
            panic!("not planned: {body} {}", text_of(&served));
        };
        (save.registered_meta.len(), served.status)
    };
    let published = r#"{"title":"x","status":"publish","meta":{"ext_priority":"n"}}"#;
    assert_eq!(written(&[], published), (0, 403));
    assert_eq!(written(&["edit_published_tickets"], published), (1, 201));
    let private = r#"{"title":"x","status":"private","meta":{"ext_priority":"n"}}"#;
    assert_eq!(written(&[], private), (1, 201));
    let other = r#"{"title":"x","status":"private","author":702,"meta":{"ext_priority":"n"}}"#;
    let others = "edit_others_tickets";
    assert_eq!(written(&[others], other), (0, 403));
    assert_eq!(written(&[others, "edit_private_tickets"], other), (1, 201));
}

/// `footnotes` is written for a type with the editor, custom fields and
/// revisions, and dropped for one without all three and for attachments.
#[test]
fn footnotes_are_written_for_the_types_that_have_them() {
    let notes = r#"{"title":"x","meta":{"footnotes":"[]"}}"#;
    let written = |supports: &str| {
        let args = format!(
            r#"{{"public":true,"show_in_rest":true,"rest_base":"tickets","capability_type":["ticket","tickets"],"map_meta_cap":true,"supports":{supports}}}"#
        );
        let ticket = super::own_types::post_type("ext_ticket", &args);
        let site = super::own_types::posts_site(vec![ticket], &["edit_tickets"], false);
        let asked = Asked::new("administrator", "POST", "/wp/v2/tickets", notes);
        let (plan, served) = on(&site, &asked, Outcome::Written(9801));
        let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
            panic!("not planned: {supports} {}", text_of(&served));
        };
        save.meta.len()
    };
    let all = r#"["title","editor","custom-fields","revisions"]"#;
    assert_eq!(written(all), 1);
    assert_eq!(written(r#"["title","editor","custom-fields"]"#), 0);
    let plan = media_plan("administrator", "POST", "/wp/v2/media/9131", notes);
    let Write::Save(save) = plan.write else {
        panic!("{:?}", plan.write)
    };
    assert_eq!(save.meta, Vec::new());
    // Whatever it is, as no schema has a type for it.
    let odd = r#"{"meta":{"footnotes":5}}"#;
    media_plan("administrator", "POST", "/wp/v2/media/9131", odd);
}

/// A list whose empty value is taken off before another one answers PHP's
/// error, once what it could is written.
#[test]
fn a_list_php_stops_writing_answers_its_error() {
    let args = r#"{"type":"string","single":false,"show_in_rest":true}"#;
    let rows = "INSERT INTO `wp_postmeta` VALUES (901,1,'ext_note',''),(902,1,'ext_note','a');";
    let content = Box::leak(Box::new(super::content::default_install_with(rows)));
    let site = super::Oracle {
        metas: vec![RegisteredMeta {
            subtype: String::new(),
            key: "ext_note".into(),
            args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
        }],
        ..super::Oracle::over(content, false)
    };
    for (given, status) in [("a", 200), ("b", 500)] {
        let body = format!(r#"{{"meta":{{"ext_note":["{given}"]}}}}"#);
        let asked = Asked::new("administrator", "POST", "/wp/v2/posts/1", &body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        assert!(plan.is_some());
        assert_eq!(served.status, status, "{given}");
        let error = text_of(&served).contains("rest_meta_database_error");
        assert_eq!(error, status == 500, "{given}");
    }
}

/// An autosave given a meta that revisions keep, which PHP compares with the
/// post's, is not ported; one given any other meta is planned.
#[test]
fn an_autosave_of_a_revisioned_meta_is_not_ported() {
    let status = |revisions: &str, given: &str| {
        let ty = r#"{"public":true,"show_in_rest":true,"rest_base":"tickets","map_meta_cap":true,"supports":["title","editor","custom-fields"]}"#;
        let args = format!(r#"{{"type":"string","single":true,"show_in_rest":true{revisions}}}"#);
        let mut content = super::content::default_install_with("");
        let ticket = content.posts.iter_mut().find(|post| post.id == 1).unwrap();
        ticket.post_type = "ext_ticket".into();
        let site = super::Oracle {
            registered: vec![Registered::PostType {
                name: "ext_ticket".into(),
                args: hyscribe_phpser::json_decode(ty.as_bytes()).unwrap(),
            }],
            metas: vec![RegisteredMeta {
                subtype: "ext_ticket".into(),
                key: "ext_note".into(),
                args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
            }],
            ..super::Oracle::over(Box::leak(Box::new(content)), false)
        };
        let route = "/wp/v2/tickets/1/autosaves";
        let asked = Asked::new("administrator", "POST", route, given);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        (plan.is_some(), served.status)
    };
    let given = r#"{"title":"x","meta":{"ext_note":"n"}}"#;
    let other = r#"{"title":"x","meta":{"ext_other":"n"}}"#;
    let kept = r#","revisions_enabled":true"#;
    assert_eq!(status(kept, given), (false, 501));
    assert_eq!(status(kept, other), (true, 200));
    assert_eq!(status(r#","revisions_enabled":false"#, given), (true, 200));
    assert_eq!(status("", given), (true, 200));
}

/// An autosave of a core post given a template or any meta is not ported; an
/// empty template, which PHP leaves as it is, is planned.
#[test]
fn an_autosave_of_a_template_or_a_core_meta_is_not_ported() {
    let status = |given: &str| {
        let route = "/wp/v2/posts/1/autosaves";
        answered("administrator", "POST", route, given).status
    };
    assert_eq!(status(r#"{"title":"x"}"#), 200);
    assert_eq!(status(r#"{"title":"x","template":""}"#), 200);
    assert_eq!(status(r#"{"title":"x","template":"wide"}"#), 501);
    assert_eq!(status(r#"{"title":"x","meta":{"ext_other":"n"}}"#), 501);
}

/// The `footnotes` of a post's `meta` are kept as
/// `_wp_filter_post_meta_footnotes()` leaves them, whole for a user who may
/// post unfiltered HTML; `null` deletes them; a value PHP refuses once the
/// post is written is not ported.
#[test]
fn footnotes_are_planned() {
    let meta = |footnotes: &str| format!(r#"{{"meta":{{"footnotes":{footnotes}}}}}"#);
    let notes = r#""[{\"content\":\"A <b>note</b><script>x()</script>\",\"id\":\"AB 12!\"},{\"content\":\"\",\"id\":\"e\"},\"text\",{\"id\":\"no-content\"},{\"content\":\"kept\",\"id\":7}]""#;
    let save = plan("administrator", "POST", "/wp/v2/posts/1", &meta(notes));
    let kept = r#"[{"id":"ab12","content":"A <b>note<\/b>"},{"id":"7","content":"kept"}]"#;
    assert_eq!(save.meta, vec![("footnotes", text_value(kept))]);
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/pages/2",
        &meta(r#""nope""#),
    );
    assert_eq!(save.meta, vec![("footnotes", text_value(""))]);
    let save = plan("administrator", "POST", "/wp/v2/posts/1", &meta("null"));
    assert_eq!(save.meta, vec![("footnotes", Value::Null)]);
    let other = r#"{"meta":{"other":"x"}}"#;
    assert_eq!(
        plan("administrator", "POST", "/wp/v2/posts/1", other).meta,
        [] as [(&str, hyscribe_phpser::Value); 0]
    );
    let unfiltered = oracle("administrator", &["DISALLOW_UNFILTERED_HTML"]);
    let asked = Asked::new("administrator", "POST", "/wp/v2/posts/1", &meta(notes));
    let (plan, _) = on(&unfiltered, &asked, Outcome::Written(1));
    let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    let raw = r#"[{"content":"A <b>note</b><script>x()</script>","id":"AB 12!"},{"content":"","id":"e"},"text",{"id":"no-content"},{"content":"kept","id":7}]"#;
    assert_eq!(save.meta, vec![("footnotes", text_value(raw))]);
    for refused in [
        "5",
        "true",
        r#"["x"]"#,
        r#""[{\"content\":[\"x\"],\"id\":\"a\"}]""#,
    ] {
        let served = answered("administrator", "POST", "/wp/v2/posts/1", &meta(refused));
        assert_eq!(served.status, 501, "{refused}");
    }
}

/// A page's parent must exist; none is 0.
#[test]
fn parents_are_checked() {
    let save = plan(
        "administrator",
        "POST",
        "/wp/v2/pages",
        r#"{"title":"x","parent":2,"menu_order":4}"#,
    );
    assert_eq!((save.parent, save.menu_order), (Some(2), Some(4)));
    let save = plan(
        "administrator",
        "PUT",
        "/wp/v2/pages/2",
        r#"{"parent":0,"slug":"x","status":"draft"}"#,
    );
    assert_eq!((save.parent, save.unique_slug), (Some(0), Some(0)));
    for parent in ["999", "-2"] {
        let body = format!(r#"{{"title":"x","parent":{parent}}}"#);
        let served = answered("administrator", "POST", "/wp/v2/pages", &body);
        assert!(
            text_of(&served).contains("Invalid post parent ID."),
            "{parent}"
        );
    }
}

/// A post that is not an image `wp_get_attachment_image()` shows, an
/// attachment without a file included, or none clears the featured image;
/// an ID with no post leaves it.
#[test]
fn featured_images_are_cleared() {
    let featured = |media: &str| {
        let body = format!(r#"{{"featured_media":{media}}}"#);
        plan("administrator", "POST", "/wp/v2/posts/1", &body).thumbnail
    };
    for media in ["0", "2", "-2", "97"] {
        assert_eq!(featured(media), Some(0), "{media}");
    }
    assert_eq!(featured("12345"), None);
    // An image of the Theme Test Data, with its file, is kept.
    let ttd = Oracle {
        role: "administrator",
        fixture: site::Fixture {
            ttd: true,
            pretty: false,
            extra: false,
            state: None,
        },
        deny: &[],
    };
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts",
        r#"{"featured_media":611}"#,
    );
    let plan = on(&ttd, &asked, Outcome::Written(1))
        .0
        .map(|plan| plan.write);
    assert!(matches!(plan, Some(Write::Save(save)) if save.thumbnail == Some(611)));
}

/// A post format is set as its term's slug, `standard` as none, and a page
/// has none to set.
#[test]
fn formats_are_terms() {
    let format = |route: &str, format: &str| {
        let body = format!(r#"{{"format":"{format}"}}"#);
        plan("administrator", "POST", route, &body).format
    };
    let aside = Some(b"post-format-aside".to_vec());
    assert_eq!(format("/wp/v2/posts/1", "aside"), aside);
    assert_eq!(format("/wp/v2/posts/1", "standard"), Some(Vec::new()));
    assert_eq!(format("/wp/v2/pages/2", "aside"), None);
}

/// `check_template()`: none, the post's own or the theme's custom
/// templates for its type pass; a list is not ported.
#[test]
fn templates_are_checked() {
    let template = |route: &str, template: &str| {
        let body = format!(r#"{{"template":{template}}}"#);
        answered("administrator", "POST", route, &body)
    };
    for (route, value) in [
        ("/wp/v2/pages/2", r#""page-no-title""#),
        ("/wp/v2/pages", r#""page-no-title""#),
        ("/wp/v2/posts/1", r#""0""#),
        ("/wp/v2/posts/1", "[]"),
    ] {
        let status = template(route, value).status;
        assert!(matches!(status, 200 | 201), "{route} {value}");
    }
    // A post's own type, whatever the route's, and a type without them.
    let none = r#""template is not one of .""#;
    for route in ["/wp/v2/posts/1", "/wp/v2/pages/1", "/wp/v2/navigation"] {
        let refused = template(route, r#""page-no-title""#);
        assert!(text_of(&refused).contains(none), "{route}");
    }
    let refused = template("/wp/v2/pages/2", r#""bogus""#);
    assert!(text_of(&refused).contains(r#""template is not one of page-no-title.""#));
    assert_eq!(template("/wp/v2/posts/1", r#"["x"]"#).status, 501);
    // The post's own template passes, though the theme has none such.
    let own = |stored: &'static [u8], template: &str| {
        let site = Changed {
            meta: vec![(2, "_wp_page_template", stored)],
            ..changed(Vec::new(), Vec::new())
        };
        let body = format!(r#"{{"template":"{template}"}}"#);
        let asked = Asked::new("administrator", "POST", "/wp/v2/pages/2", &body);
        on(&site, &asked, Outcome::Written(2)).1.status
    };
    assert_eq!(own(b"retired", "retired"), 200);
    assert_eq!(own(b"default", "default"), 400);
}

/// A template whose content names a pattern that is not the theme's answers
/// 501 before it is saved, as one that names none is planned.
#[test]
fn templates_naming_foreign_patterns_are_not_ported() {
    let save = |content: &str| {
        let body = format!(
            r#"{{"slug":"hello","theme":"twentytwentyfive","title":"Hello","content":"{content}"}}"#
        );
        let site = oracle("administrator", &[]);
        let asked = Asked::new("administrator", "POST", "/wp/v2/templates", &body);
        on(&site, &asked, Outcome::Written(1))
    };
    let (plan, served) = save(r#"<!-- wp:pattern {\"slug\":\"core/nope\"} /-->"#);
    assert!(plan.is_none());
    assert_eq!(served.status, 501);
    let (plan, _) = save("Plain");
    assert!(plan.is_some());
}

/// Saving a theme's file template as the site's own is planned.
#[test]
fn theme_templates_are_saved() {
    let site = oracle("administrator", &[]);
    let body = r#"{"content":"Plain"}"#;
    let target = "/wp/v2/templates/twentytwentyfive//single";
    let asked = Asked::new("administrator", "POST", target, body);
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert!(plan.is_some(), "{served:?}");
}

/// An extension's template is saved as the site's own as a theme file's is,
/// with the origin `plugin`, the fields it had and the active theme's term.
/// Reverting it deletes the saved post, which needs a saved post and
/// something to fall back to, its extension's template or a theme file.
#[test]
fn extension_templates_are_saved_and_reverted() {
    use hyscribe_model::block_templates::RegisteredTemplate;
    let registered = |slug: &str| RegisteredTemplate {
        plugin: "shop".into(),
        slug: slug.into(),
        title: b"Product".to_vec(),
        description: b"Product described".to_vec(),
        content: b"Plain".to_vec(),
        post_types: vec!["product".into()],
        author: b"Shop".to_vec(),
    };
    site::REGISTERED.set(vec![registered("single-product"), registered("both")]);
    let target = |slug: &str| format!("/wp/v2/templates/twentytwentyfive//{slug}");
    let save = plan("administrator", "POST", &target("single-product"), "{}");
    assert_eq!(save.post_type, "wp_template");
    assert_eq!(save.slug, Some(b"single-product".to_vec()));
    assert_eq!(save.title, Some(b"Product".to_vec()));
    assert_eq!(save.excerpt, Some(b"Product described".to_vec()));
    assert_eq!(save.content, Some(b"Plain".to_vec()));
    assert_eq!(save.tax_input, [("wp_theme", b"twentytwentyfive".to_vec())]);
    let origin = Value::String(b"plugin".to_vec());
    assert_eq!(save.meta_input, [("origin", origin)]);
    let revert = r#"{"source":"theme"}"#;
    let asked = |slug: &str| Asked::new("administrator", "POST", &target(slug), revert);
    // Nothing saved to delete: PHP deletes nothing and answers the template,
    // whatever the outcome of the write of post 0 says.
    let (unsaved, served) = on(
        &oracle("administrator", &[]),
        &asked("single-product"),
        Outcome::Refused("rest_cannot_delete"),
    );
    assert!(matches!(
        unsaved.map(|plan| plan.write),
        Some(Write::Delete(0))
    ));
    assert_eq!(served.status, 200);
    assert!(String::from_utf8_lossy(&served.body).contains(r#""source":"plugin""#));
    // Nothing saved, and nothing to fall back to.
    let (none, served) = on(
        &oracle("administrator", &[]),
        &Asked::new("administrator", "POST", &target("nowhere"), revert),
        Outcome::Written(1),
    );
    assert!(none.is_none());
    assert_eq!(served.status, 404);
    let saved = |slug: &str, id: u64| {
        format!(
            "INSERT INTO `wp_terms` VALUES (761,'twentytwentyfive','twentytwentyfive',0);\n\
             INSERT INTO `wp_term_taxonomy` VALUES (761,761,'wp_theme','',0,1);\n\
             INSERT INTO `wp_posts` VALUES ({id},1,'2026-11-10 10:00:00','2026-11-10 10:00:00','x','Saved','','publish','closed','closed','','{slug}','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0);\n\
             INSERT INTO `wp_term_relationships` VALUES ({id},761,0);\n\
             INSERT INTO `wp_postmeta` VALUES (761,{id},'origin','plugin');\n"
        )
    };
    let over = |slug: &str, id: u64| Oracle {
        role: "administrator",
        fixture: super::content::default_install_with(&saved(slug, id))
            .reads
            .unwrap()[0],
        deny: &[],
    };
    // Saved over its extension's template, which shows again after.
    let (plan, _) = on(
        &over("single-product", 762),
        &asked("single-product"),
        Outcome::Written(762),
    );
    assert!(matches!(
        plan.map(|plan| plan.write),
        Some(Write::Delete(762))
    ));
    // Saved, but its extension and its theme file are gone.
    let (plan, served) = on(&over("gone", 763), &asked("gone"), Outcome::Written(763));
    assert!(plan.is_none());
    assert_eq!(served.status, 501);
    site::REGISTERED.set(Vec::new());
}

/// A template the theme's custom templates cannot be listed past answers
/// 501 before the other checks.
#[test]
fn templates_not_listed_are_not_ported() {
    let content = super::content::default_install_with(concat!(
        "INSERT INTO `wp_terms` VALUES (761,'twentytwentyfive','twentytwentyfive',0);\n",
        "INSERT INTO `wp_term_taxonomy` VALUES (761,761,'wp_theme','',0,1);\n",
        "INSERT INTO `wp_posts` VALUES (762,1,'2026-11-10 10:00:00','2026-11-10 10:00:00','x','','','publish','closed','closed','','single-book','','','2026-11-10 10:00:00','2026-11-10 10:00:00','',0,'',0,'wp_template','',0);\n",
        "INSERT INTO `wp_term_relationships` VALUES (762,761,0);\n",
    ));
    let site = Oracle {
        role: "administrator",
        fixture: content.reads.unwrap()[0],
        deny: &[],
    };
    let body = r#"{"template":"bogus","status":"bogus"}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/pages/2", body);
    assert_eq!(on(&site, &asked, Outcome::Written(2)).1.status, 501);
}

/// Navigation menus and synced patterns save the fields their schemas
/// have and leave the others; an update's content is wrapped in the type's
/// own block for the block hooks, and the other types' writes are not
/// ported.
#[test]
fn navigation_and_patterns_save_their_fields() {
    let ignored = r#""excerpt":"Short","author":1,"featured_media":2,"comment_status":"open""#;
    let navigation = plan(
        "administrator",
        "POST",
        "/wp/v2/navigation",
        &format!(r#"{{"title":"Footer",{ignored}}}"#),
    );
    let footer = Save {
        post_type: "wp_navigation".into(),
        title: Some(b"Footer".to_vec()),
        ..Save::default()
    };
    assert_eq!(navigation, footer);
    let pattern = plan(
        "administrator",
        "POST",
        "/wp/v2/blocks",
        &format!(r#"{{"title":"Footer",{ignored}}}"#),
    );
    let excerpted = Save {
        post_type: "wp_block".into(),
        excerpt: Some(b"Short".to_vec()),
        // Synced patterns support an author since 7.2.
        author: Some(1),
        ..footer
    };
    assert_eq!(pattern, excerpted);
    // A stray closer ends the wrapper early, which serializes it under its
    // own name.
    for (post_type, base, wrapper) in [
        ("wp_navigation", "navigation", "navigation"),
        ("wp_block", "blocks", "block"),
    ] {
        let body = r#"{"content":"a<!-- /wp:x -->b<!-- wp:c /-->"}"#;
        let post = Post {
            post_type: post_type.into(),
            ..oracle("", &[]).post(1).unwrap()
        };
        let site = changed(Vec::new(), vec![post]);
        let asked = Asked::new("administrator", "POST", &format!("/wp/v2/{base}/1"), body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
            panic!("{post_type} {}", text_of(&served));
        };
        let closed = format!("a<!-- /wp:{wrapper} -->b<!-- wp:c /-->");
        assert_eq!(save.content, Some(closed.into_bytes()), "{post_type}");
    }
    // A pattern's categories, but term 1, a category, and its sync status;
    // its footnotes are planned as well.
    let body =
        r#"{"title":"x","wp_pattern_category":[1],"meta":{"wp_pattern_sync_status":"partial"}}"#;
    let save = plan("administrator", "POST", "/wp/v2/blocks", body);
    assert_eq!(save.pattern_categories, Some(Vec::new()));
    assert_eq!(
        save.meta,
        vec![("wp_pattern_sync_status", text_value("partial"))]
    );
    // `check_meta_is_array()`'s false, with no details.
    let string = r#"{"title":"x","meta":"nope"}"#;
    let refused = answered("administrator", "POST", "/wp/v2/blocks", string);
    assert_eq!(refused.status, 400);
    assert!(text_of(&refused).contains(r#""params":{"meta":"Invalid parameter."},"details":[]"#));
    let status = r#"{"title":"x","meta":{"wp_pattern_sync_status":"bogus"}}"#;
    let served = answered("administrator", "POST", "/wp/v2/blocks", status);
    assert_eq!(served.status, 501);
    // An autosave is planned for the types written, a revision's delete
    // never: its permission check refuses everyone first.
    let revisions = "/wp/v2/posts/(?P<parent>[\\d]+)/revisions/(?P<id>[\\d]+)";
    assert!(crate::revisions::writing(revisions, 1).is_none());
    let autosaves = |base: &str| format!("/wp/v2/{base}/(?P<id>[\\d]+)/autosaves");
    assert!(crate::revisions::writing(&autosaves("posts"), 1).is_some());
    assert!(crate::revisions::writing(&autosaves("menu-items"), 1).is_none());
    // A navigation menu has no meta, as PHP's description of its writes
    // says; the other types written do.
    let descriptions = include_bytes!("../../../../wordpress/wp-includes/rest-descriptions.json");
    let descriptions = hyscribe_phpser::json_decode(descriptions).unwrap();
    for (kind, base) in [
        (crate::posts::Kind::Post, "posts"),
        (crate::posts::Kind::Page, "pages"),
        (crate::posts::Kind::Block, "blocks"),
        (crate::posts::Kind::Navigation, "navigation"),
    ] {
        let endpoints = descriptions.get_path(&[&format!("/wp/v2/{base}"), "endpoints"]);
        let endpoints = endpoints.and_then(Value::as_array).unwrap();
        let (_, post) = endpoints.get(1).unwrap();
        let php = post.get_path(&["args", "meta"]).is_some();
        let ours = crate::posts::args::save(kind)
            .iter()
            .any(|arg| arg.name == "meta");
        assert_eq!(ours, php, "{base}");
    }
    // A menu item's delete is for a menu item only, and a format is checked
    // against its schema.
    let target = "/wp/v2/menu-items/1&force=1";
    let served = answered("administrator", "DELETE", target, "");
    assert_eq!(served.status, 404, "{target}");
    assert!(text_of(&served).contains("rest_post_invalid_id"));
    let format = answered("administrator", "POST", "/wp/v2/posts", r#"{"format":"x"}"#);
    assert!(text_of(&format).contains("rest_invalid_param"));
}

/// Content whose answer is not ported is not written, nor `meta`, or content
/// with ignored hooked blocks; the address of a page of the site itself,
/// which the answer shows as its link, is written.
#[test]
fn unported_writes_are_not_planned() {
    let own = "http://127.0.0.1:8081/?p=1";
    let body = format!(r#"{{"title":"x","content":"{own}"}}"#);
    let write = |body: &str| answered("administrator", "POST", "/wp/v2/posts", body).status;
    assert_ne!(write(&body), 501);
    let post = Post {
        content: own.into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![post]);
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/posts/1", "");
    assert_ne!(on(&site, &asked, Outcome::Written(1)).1.status, 501);
    // kses drops the unknown tag, which leaves the URL alone on its line.
    let hidden = r#"{"title":"x","content":"http://127.0.0.1:8081/<x>?p=1"}"#;
    assert_ne!(write(hidden), 501);
    let unfiltered = oracle("administrator", &["DISALLOW_UNFILTERED_HTML"]);
    let asked = Asked::new("administrator", "POST", "/wp/v2/posts", hidden);
    let (plan, _) = on(&unfiltered, &asked, Outcome::Written(1));
    assert!(plan.is_some_and(|plan| plan.unfiltered_html));
    let meta = r#"{"meta":null}"#;
    assert_eq!(
        answered("administrator", "POST", "/wp/v2/posts/1", meta).status,
        200
    );
    let mut site = changed(Vec::new(), Vec::new());
    site.meta
        .push((1, "_wp_ignored_hooked_blocks", b"[\"core/x\"]"));
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"content":"x"}"#,
    );
    // The meta is written again, slashed as `meta_input` takes it.
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert_eq!(served.status, 200);
    let debug = format!("{:?}", plan.unwrap().write);
    assert!(debug.contains("_wp_ignored_hooked_blocks"), "{debug}");
}

/// A delete with `force` answers with the post as it was, prepared before;
/// without, it trashes a post not yet trashed whose answer is ported.
#[test]
fn deletes_trash_unless_forced() {
    let (plan, served) = on(
        &oracle("administrator", &[]),
        &Asked::new(
            "administrator",
            "DELETE",
            "/wp/v2/posts/1&force=1&context=view",
            "",
        ),
        Outcome::Written(1),
    );
    assert_eq!(plan.map(|plan| plan.write), Some(Write::Delete(1)));
    let body = text_of(&served);
    assert!(
        body.starts_with(r#"{"deleted":true,"previous":{"id":1,"#),
        "{body}"
    );
    assert!(body.contains(r#""raw":"Hello world!""#) && !body.contains("_links"));
    let served = answered("administrator", "DELETE", "/wp/v2/posts/1", "");
    assert_eq!(served.status, 200);
    let trashed = Post {
        status: "trash".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![trashed]);
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/posts/1", "");
    assert!(text_of(&on(&site, &asked, Outcome::Written(1)).1).contains("rest_already_trashed"));
    // The extra post 94 holds the address of another of the site's pages.
    let embeds = Asked::new("administrator", "DELETE", "/wp/v2/posts/94", "");
    let (_, trashed) = on(&oracle("administrator", &[]), &embeds, Outcome::Written(94));
    assert_ne!(trashed.status, 501);
}

/// A trashed post's sample permalink is plain under pretty permalinks, as
/// `get_sample_permalink()` fakes only drafts as published (found by the
/// switch-back suite, its `rest-trash` case).
#[test]
fn trashed_posts_have_plain_templates() {
    let trashed = Post {
        status: "trash".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let target = "/wp/v2/posts/1&context=edit&_fields=permalink_template";
    let asked = Asked::new("administrator", "GET", target, "");
    let template = |posts| {
        let plain = oracle("administrator", &[]);
        let fixture = site::Fixture {
            pretty: true,
            ..plain.fixture
        };
        let site = Changed {
            oracle: Oracle { fixture, ..plain },
            ..changed(Vec::new(), posts)
        };
        text_of(&on(&site, &asked, Outcome::Written(1)).1)
    };
    assert_eq!(
        template(Vec::new()),
        r#"{"permalink_template":"http:\/\/127.0.0.1:8081\/%postname%\/"}"#
    );
    assert_eq!(
        template(vec![trashed]),
        r#"{"permalink_template":"http:\/\/127.0.0.1:8081\/?p=1"}"#
    );
}

/// With `EMPTY_TRASH_DAYS` at 0, a delete is planned only when forced, of
/// a trashed post too (`reference/rest/trash-off.list` has the refusals).
#[test]
fn deletes_without_the_trash_are_forced() {
    let trashed = Post {
        status: "trash".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let off = Changed {
        trash: false,
        ..changed(Vec::new(), vec![trashed])
    };
    for (target, write, status) in [
        ("/wp/v2/posts/1", None, 501),
        ("/wp/v2/posts/1&force=1", Some(Write::Delete(1)), 200),
    ] {
        let asked = Asked::new("administrator", "DELETE", target, "");
        let (plan, served) = on(&off, &asked, Outcome::Written(1));
        assert_eq!(plan.map(|plan| plan.write), write, "{target}");
        assert_eq!(served.status, status, "{target}");
    }
}

/// What PHP refuses without writing is answered with its error.
#[test]
fn refusals_are_php_s() {
    for (code, status) in [("empty_content", 400), ("rest_cannot_delete", 500)] {
        let asked = Asked::new(
            "administrator",
            "POST",
            "/wp/v2/posts/1",
            r#"{"title":"x"}"#,
        );
        let (_, served) = on(
            &oracle("administrator", &[]),
            &asked,
            Outcome::Refused(code),
        );
        assert_eq!(served.status, status, "{code}");
        assert!(text_of(&served).contains(code), "{code}");
    }
}

/// An `id` in the body overrides the route's, and one below 1 names no
/// post, not the post of its absolute value.
#[test]
fn a_negative_id_is_no_post() {
    let site = oracle("administrator", &[]);
    for id in ["-1", "0"] {
        let body = format!(r#"{{"id":{id},"title":"x"}}"#);
        let asked = Asked::new("administrator", "PUT", "/wp/v2/posts/1", &body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        assert!(plan.is_none(), "{id}");
        assert!(text_of(&served).contains("rest_post_invalid_id"), "{id}");
    }
}

/// Text `wpdb` refuses is answered as PHP answers it, an insert's error or
/// an update's with wpdb's own as additional data
/// (`reference/rest/invalid-input.list`).
#[test]
fn invalid_text_is_php_s_database_error() {
    let site = oracle("administrator", &[]);
    for (target, code, message) in [
        ("/wp/v2/posts", "db_insert_error", "insert post into"),
        ("/wp/v2/posts/1", "db_update_error", "update post in"),
    ] {
        let asked = Asked::new("administrator", "POST", target, r#"{"title":"x"}"#);
        let outcome = Outcome::InvalidText("wpdb's".into());
        let (_, served) = on(&site, &asked, outcome);
        assert_eq!(served.status, 500, "{target}");
        let expected = format!(
            r#"{{"code":"{code}","message":"Could not {message} the database.","data":{{"status":500}},"additional_data":["wpdb's"]}}"#
        );
        assert_eq!(text_of(&served), expected, "{target}");
    }
}

/// The body read as `get_parameter_order()` reads it: JSON for a JSON type,
/// a form for a method other than POST, a multipart form not at all; JSON
/// PHP refuses is answered `rest_invalid_json` before any check.
#[test]
fn bodies_are_read_as_php_reads_them() {
    let status = |method: &'static str, kind: Option<&'static [u8]>, body: &str| {
        let mut asked = Asked::new("administrator", method, "/wp/v2/posts/1", body);
        asked.kind = kind;
        on(&oracle("administrator", &[]), &asked, Outcome::Written(1))
    };
    let form = Some(&b"application/x-www-form-urlencoded"[..]);
    for (method, kind) in [("PUT", None), ("PATCH", form), ("PUT", Some(&b"text"[..]))] {
        let (plan, _) = status(method, kind, "title=Form");
        let title = plan.and_then(|plan| match plan.write {
            Write::Save(save) => save.title,
            _ => None,
        });
        assert_eq!(title.as_deref(), Some(&b"Form"[..]), "{method}");
    }
    // A form for POST is `$_POST`, which the server reads.
    let (plan, _) = status("POST", form, "title=Form");
    assert!(plan.is_some_and(|plan| plan.write
        == Write::Save(Box::new(Save {
            id: 1,
            post_type: "post".into(),
            ..Save::default()
        }))));
    for body in ["", "5", "0", "null"] {
        assert!(
            status("POST", Some(b"application/json"), body).0.is_some(),
            "{body}"
        );
    }
    let invalid = status("POST", Some(b"application/json"), "[1}").1;
    assert_eq!(invalid.status, 400);
    let error = r#"{"code":"rest_invalid_json","message":"Invalid JSON body passed.","data":{"status":400,"json_error_code":2,"json_error_message":"State mismatch (invalid or malformed JSON)"}}"#;
    assert_eq!(String::from_utf8_lossy(&invalid.body), error);
    // Before any check, on a write not ported too.
    let mut asked = Asked::new("", "PUT", "/wp/v2/categories/1", "{");
    asked.kind = Some(b"application/json");
    let refused = on(&oracle("", &[]), &asked, Outcome::Written(1)).1;
    assert_eq!(refused.status, 400);
    let multipart = Some(&b"multipart/form-data; boundary=x"[..]);
    assert_eq!(status("POST", multipart, "--x--").1.status, 501);
    // Before any check: a visitor's would otherwise be refused 401.
    let mut asked = Asked::new("", "POST", "/wp/v2/posts", "--x--");
    asked.kind = multipart;
    assert_eq!(
        on(&oracle("", &[]), &asked, Outcome::Written(1)).1.status,
        501
    );
    // An empty multipart form gives `$_POST` nothing.
    assert!(status("POST", multipart, "").0.is_some());
    // `$_POST` of a request PHP reads as a GET is not among its parameters.
    let mut asked = Asked::new("", "POST", "/wp/v2/posts/1&_method=GET", "");
    asked.post = vec![(Key::String(b"context".to_vec()), text_value("edit"))];
    asked.kind = form;
    assert_eq!(
        on(&oracle("", &[]), &asked, Outcome::Written(1)).1.status,
        200
    );
    // A body "0" is empty: a write not ported is checked without arguments,
    // not refused as given some.
    let mut asked = Asked::new("", "PUT", "/wp/v2/menus/1", "0");
    asked.kind = None;
    assert_ne!(
        on(&oracle("", &[]), &asked, Outcome::Written(1)).1.status,
        501
    );
    // A write not ported is not answered with a body either.
    let mut asked = Asked::new("administrator", "POST", "/wp/v2/menus", r#"{"name":"x"}"#);
    asked.kind = Some(b"application/json");
    assert_eq!(
        on(&oracle("administrator", &[]), &asked, Outcome::Written(1))
            .1
            .status,
        501
    );
}

/// `get_content_type()`, and `wp_is_json_media_type()` as PHP answers it.
#[test]
fn json_types_are_php_s() {
    assert_eq!(content_type(None), None);
    assert_eq!(content_type(Some(b"0")), None);
    assert_eq!(content_type(Some(b"text")), None);
    assert_eq!(
        content_type(Some(b" Text/Plain ; x")).as_deref(),
        Some(&b"text/plain"[..])
    );
    assert_eq!(content_type(Some(b";a/b")).as_deref(), Some(&b";a/b"[..]));
    // `reference/json-media/golden.sh`: WordPress 7.1.5's answers.
    let golden = include_str!("../../tests/golden/json-media.tsv");
    for row in golden.lines() {
        let (media, json) = row.split_once('\t').unwrap();
        let media = hyscribe_testkit::unhex(media);
        let php = json == "1";
        assert_eq!(is_json_media_type(&media), php, "{media:?}");
    }
    assert_eq!(golden.lines().count(), 62);
}

fn text_value(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

/// The answer once written is in the `edit` context, which the request
/// need not give.
#[test]
fn answers_are_in_the_edit_context() {
    let served = answered(
        "administrator",
        "POST",
        "/wp/v2/posts/1",
        r#"{"title":"x"}"#,
    );
    assert!(
        text_of(&served).contains(r#""raw":"#),
        "{}",
        text_of(&served)
    );
}

/// Each type's own arguments are checked by their schemas: a post's
/// `sticky` and terms, a page's `parent` and `menu_order`, and `force`.
#[test]
fn each_type_checks_its_own_arguments() {
    for (target, body, param) in [
        ("/wp/v2/pages", r#"{"title":"x","parent":"abc"}"#, "parent"),
        (
            "/wp/v2/pages",
            r#"{"title":"x","menu_order":"abc"}"#,
            "menu_order",
        ),
        (
            "/wp/v2/posts",
            r#"{"title":"x","sticky":"maybe"}"#,
            "sticky",
        ),
        (
            "/wp/v2/posts",
            r#"{"title":"x","categories":"abc"}"#,
            "categories",
        ),
        ("/wp/v2/posts", r#"{"title":"x","tags":["abc"]}"#, "tags"),
    ] {
        let served = answered("administrator", "POST", target, body);
        let text = text_of(&served);
        assert!(
            text.contains(&format!("Invalid parameter(s): {param}")),
            "{text}"
        );
    }
    let served = answered("administrator", "DELETE", "/wp/v2/posts/1&force=maybe", "");
    assert!(text_of(&served).contains("Invalid parameter(s): force"));
}

/// The `edit` context's raw content has its blocks serialized again, a
/// template part named after the theme, where it has blocks.
#[test]
fn raw_content_gets_its_block_hooks() {
    let raw = |content: &str| {
        let post = Post {
            content: content.as_bytes().to_vec(),
            ..oracle("", &[]).post(1).unwrap()
        };
        let site = changed(Vec::new(), vec![post]);
        let target = "/wp/v2/posts/1&context=edit&_fields=content.raw,content.block_version";
        let asked = Asked::new("administrator", "GET", target, "");
        text_of(&on(&site, &asked, Outcome::Written(1)).1)
    };
    let hooked = raw(r#"<!-- wp:core/template-part {"slug":"footer"} /-->"#);
    let theme = r#"{\"slug\":\"footer\",\"theme\":\"twentytwentyfive\"}"#;
    assert!(hooked.contains(theme), "{hooked}");
    assert!(hooked.contains(r#""block_version":1"#), "{hooked}");
    // A block PHP's `has_blocks()` misses stays in its freeform block, as
    // PHP leaves it (`apply_block_hooks_to_content_from_post_object()`).
    let missed = raw(r#"<!--  wp:core/template-part {"slug":"footer"} /-->"#);
    let freeform =
        format!(r#"<!-- wp:freeform --><!-- wp:template-part {theme} \/--><!-- \/wp:freeform -->"#);
    assert!(missed.contains(&freeform), "{missed}");
    assert!(missed.contains(r#""block_version":0"#), "{missed}");
    let classic = raw("<p>Classic</p>");
    assert!(
        classic.contains(r#""raw":"<p>Classic<\/p>","block_version":0"#),
        "{classic}"
    );
}

/// Categories and tags are created and edited by their routes' second
/// endpoint, and deleted by a single one's third, as WordPress registers them.
#[test]
fn the_writes_of_core_s_terms_are_planned() {
    for base in ["categories", "tags"] {
        let route = format!("/wp/v2/{base}");
        let single = format!("{route}/(?P<id>[\\d]+)");
        let planned = |regex: &str| {
            [0, 1, 2].map(|index| crate::terms::write::writing(regex, index).is_some())
        };
        assert_eq!(planned(&route), [false, true, false], "{base}");
        assert_eq!(planned(&single), [false, true, true], "{base}");
    }
}

/// Only posts, pages, patterns and menus go through the block hooks in the
/// `edit` context (`rest_block_hooks_post_types`): an extension's post keeps
/// its raw content and its `meta`.
#[test]
fn the_raw_content_of_an_extension_s_post_is_left_alone() {
    let raw = r#"<!-- wp:core/template-part {"slug":"footer"} /-->"#;
    let mut content = super::content::default_install_with("");
    let ticket = content.posts.iter_mut().find(|post| post.id == 1).unwrap();
    ticket.post_type = "ext_ticket".into();
    ticket.content = raw.into();
    let ignored = b"[\"core/x\"]".to_vec();
    let ignored = (1, "_wp_ignored_hooked_blocks".into(), ignored);
    content.postmeta.push(ignored);
    let ticket = super::own_types::post_type(
        "ext_ticket",
        r#"{"public":true,"show_in_rest":true,"rest_base":"tickets","map_meta_cap":true,"supports":["title","editor","custom-fields"]}"#,
    );
    let site = super::Oracle {
        registered: vec![ticket],
        ..super::Oracle::over(Box::leak(Box::new(content)), false)
    };
    let target = "/wp/v2/tickets/1&context=edit&_fields=content.raw,meta";
    let asked = Asked::new("administrator", "GET", target, "");
    let served = on(&site, &asked, Outcome::Written(1)).1;
    let body = hyscribe_phpser::json_decode(&served.body).unwrap();
    assert_eq!(body.get_path(&["content", "raw"]), Some(&text(raw)));
    assert_eq!(body.get_str("meta"), Some(&Value::Array(Vec::new())));
}

/// The `edit` context renders the content again, as
/// `insert_hooked_blocks_into_rest_response()` does: a block's unique ID
/// is the second one there, the first in the `view` context.
#[test]
fn the_edit_context_renders_twice() {
    let post = Post {
        content: br#"<!-- wp:archives {"displayAsDropdown":true} /-->"#.to_vec(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![post]);
    for (context, id) in [
        ("edit", "wp-block-archives-2"),
        ("view", "wp-block-archives-1"),
    ] {
        let target = format!("/wp/v2/posts/1&context={context}&_fields=content");
        let asked = Asked::new("administrator", "GET", &target, "");
        let body = text_of(&on(&site, &asked, Outcome::Written(1)).1);
        assert!(body.contains(id), "{context}: {body}");
    }
}

/// The checks the goldens make over HTTP, in this crate's tests too: terms
/// the user may not assign, a sticky post with a password, an ID on a
/// create, a `raw` not a string, a pending post's slug, and a forced
/// delete whose answer is not ported.
#[test]
fn checks_refuse_as_php_refuses() {
    let terms = oracle("administrator", &["assign_term"]);
    let body = r#"{"title":"x","categories":[1]}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/posts", body);
    let served = on(&terms, &asked, Outcome::Written(1)).1;
    assert!(text_of(&served).contains("rest_cannot_assign_term"));
    let both = r#"{"title":"x","password":"pw","sticky":true}"#;
    let served = answered("administrator", "POST", "/wp/v2/posts", both);
    assert!(text_of(&served).contains("A post can not be sticky and have a password."));
    let served = answered(
        "administrator",
        "POST",
        "/wp/v2/posts",
        r#"{"title":"x","id":0}"#,
    );
    assert_eq!(served.status, 404);
    for body in [
        r#"{"title":{"raw":5}}"#,
        r#"{"title":"x","excerpt":{"raw":5}}"#,
    ] {
        let served = answered("administrator", "POST", "/wp/v2/posts", body);
        assert_eq!(served.status, 501, "{body}");
    }
    let body = r#"{"title":"x","status":"pending","slug":"p"}"#;
    let save = plan("administrator", "POST", "/wp/v2/posts", body);
    assert_eq!(save.unique_slug, Some(0));
    let served = answered("administrator", "DELETE", "/wp/v2/posts/94&force=1", "");
    assert_ne!(served.status, 501);
}

/// A menu item has no Trash: a delete without `force` answers 501 with the
/// controller's code and message, a forced one is planned and answers the
/// item as it was, in the `view` context.
#[test]
fn a_menu_item_is_deleted_only_forced() {
    let item = Post {
        post_type: "nav_menu_item".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = changed(Vec::new(), vec![item]);
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/menu-items/1", "");
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert_eq!((plan, served.status), (None, 501));
    let text = text_of(&served);
    assert!(text.contains("rest_trash_not_supported"), "{text}");
    assert!(
        text.contains("Menu items do not support trashing."),
        "{text}"
    );
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/menu-items/1&force=1", "");
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert!(matches!(
        plan.map(|plan| plan.write),
        Some(Write::Delete(1))
    ));
    let text = text_of(&served);
    assert_eq!(served.status, 200, "{text}");
    assert!(
        text.starts_with(r#"{"deleted":true,"previous":{"#),
        "{text}"
    );
    assert!(!text.contains(r#""raw""#), "{text}");
    // The context is the request's own, and `force` is a boolean: the text
    // `false` is not a force.
    let asked = Asked::new(
        "administrator",
        "DELETE",
        "/wp/v2/menu-items/1&force=1&context=edit",
        "",
    );
    let text = text_of(&on(&site, &asked, Outcome::Written(1)).1);
    assert!(text.contains(r#""raw""#), "{text}");
    let asked = Asked::new(
        "administrator",
        "DELETE",
        "/wp/v2/menu-items/1&force=false",
        "",
    );
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert_eq!((plan, served.status), (None, 501));
}

/// The menu item `id` of the stored fields a test names.
fn menu_item(id: u64, title: &[u8], status: &str, order: i64) -> Post {
    Post {
        id,
        post_type: "nav_menu_item".into(),
        title: title.to_vec(),
        status: status.into(),
        menu_order: order,
        content: Vec::new(),
        excerpt: Vec::new(),
        ..oracle("", &[]).post(1).unwrap()
    }
}

/// What a menu item write of `who` is planned as, or its answer.
fn menu_plan(who: &'static str, method: &'static str, target: &str, body: &str) -> MenuSave {
    let site = oracle(who, &[]);
    let (plan, served) = on(
        &site,
        &Asked::new(who, method, target, body),
        Outcome::Written(1),
    );
    match plan.map(|plan| plan.write) {
        Some(Write::MenuItem(save)) => *save,
        other => panic!("{other:?} {}", text_of(&served)),
    }
}

/// A create gives `wp_update_nav_menu_item()` the defaults of the schema and
/// what the request names, the texts as sanitized, answers 201 with the
/// item's `Location`, and the answer is in the `edit` context.
#[test]
fn a_menu_item_create_plans_its_fields() {
    let body = r#"{"title":"Home","url":"http://example.org/","menus":3,"attr_title":"<b>T</b>","classes":["a","b"],"xfn":["friend"],"status":"pending","menu_order":4,"target":"_blank"}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    let expected = MenuSave {
        menu: 3,
        kind: b"custom".to_vec(),
        title: b"Home".to_vec(),
        url: b"http://example.org/".to_vec(),
        attr_title: b"T".to_vec(),
        classes: b"a b".to_vec(),
        xfn: b"friend".to_vec(),
        position: 4,
        target: b"_blank".to_vec(),
        publish: false,
        ..MenuSave::default()
    };
    assert_eq!(save, expected);
    // The item as written is post 1 of the fixture, which the permission
    // checks of the oracle know.
    let site = changed(Vec::new(), vec![menu_item(1, b"Home", "draft", 4)]);
    let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", body);
    let (_, served) = on(&site, &asked, Outcome::Written(1));
    let text = text_of(&served);
    assert_eq!(served.status, 201, "{text}");
    assert!(
        text.contains(r#""title":{"raw":"Home","rendered":"Home"}"#),
        "{text}"
    );
    let location = served.headers.iter().find(|(name, _)| name == "Location");
    assert!(location.is_some_and(|(_, url)| url.ends_with("/wp/v2/menu-items/1")));
    // A title given as an object is its raw text; the defaults are those of
    // a custom link in the first position.
    let body = r#"{"title":{"raw":"Raw"},"url":"/x"}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    assert_eq!(
        (save.title, save.position, save.publish),
        (b"Raw".to_vec(), 1, true)
    );
}

/// The checks of `prepare_item_for_database()`: each refusal is its code and
/// 400, several together name the others in `additional_errors`, and nothing
/// is written.
#[test]
fn a_menu_item_create_is_checked() {
    let refused = |body: &str| {
        let site = oracle("administrator", &[]);
        let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        // Nothing is planned for a write that is refused.
        assert!(plan.is_none(), "{body}");
        assert_eq!(served.status, 400, "{body}");
        text_of(&served)
    };
    let text = refused(r#"{}"#);
    assert!(text.contains("rest_title_required"), "{text}");
    assert!(
        text.contains("The title is required when using a custom menu item type."),
        "{text}"
    );
    assert!(text.contains("additional_errors"), "{text}");
    assert!(text.contains("rest_url_required"), "{text}");
    let text = refused(r#"{"type":"post_type_archive","object":"nothing"}"#);
    assert!(text.contains("rest_post_invalid_type"), "{text}");
    let text = refused(r#"{"type":"post_type","object_id":987654}"#);
    assert!(text.contains("rest_post_invalid_id"), "{text}");
    let text = refused(r#"{"type":"taxonomy","object_id":987654}"#);
    assert!(text.contains("rest_term_invalid_id"), "{text}");
    // `get_term( 0 )` is an error too.
    let text = refused(r#"{"type":"taxonomy"}"#);
    assert!(text.contains("rest_term_invalid_id"), "{text}");
    let text = refused(r#"{"title":"x","url":"javascript:"}"#);
    assert!(text.contains("rest_invalid_param"), "{text}");
    assert!(text.contains("Invalid URL."), "{text}");
    // An object that exists gives its type to an item that names none.
    let save = menu_plan(
        "administrator",
        "POST",
        "/wp/v2/menu-items",
        r#"{"type":"post_type","object_id":1}"#,
    );
    assert_eq!((save.object, save.object_id), (b"post".to_vec(), 1));
    // So does the one taxonomy that has the term (the default category).
    let body = r#"{"type":"taxonomy","object_id":1}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    assert_eq!((save.object, save.object_id), (b"category".to_vec(), 1));
    // An object that is named is kept, as is an archive of a type that is
    // registered.
    let body = r#"{"type":"post_type","object_id":1,"object":"page"}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    assert_eq!(save.object, b"page".to_vec());
    let body = r#"{"type":"post_type_archive","object":"post"}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    let archive = (b"post_type_archive".to_vec(), b"post".to_vec());
    assert_eq!((save.kind, save.object), archive);
}

/// A registered meta of menu items, written or refused, is not ported.
#[test]
fn a_menu_item_with_a_registered_meta_is_not_ported() {
    let status = |args: &str, given: &str| {
        let site = super::Oracle {
            metas: vec![RegisteredMeta {
                subtype: "nav_menu_item".into(),
                key: "ext_note".into(),
                args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
            }],
            ..super::Oracle::over(super::content::default_install(), false)
        };
        let body = format!(r#"{{"title":"x","url":"/x","meta":{{"ext_note":{given}}}}}"#);
        let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", &body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        (plan.is_some(), served.status)
    };
    let text = r#"{"type":"string","single":true,"show_in_rest":true}"#;
    let number = r#"{"type":"integer","single":true,"show_in_rest":true}"#;
    // A value to write, and one the schema refuses.
    assert_eq!(status(text, r#""a""#), (false, 501));
    assert_eq!(status(number, r#""a""#), (false, 501));
    // A meta that is not given leaves the item to be planned.
    let body = r#"{"title":"x","url":"/x"}"#;
    let save = menu_plan("administrator", "POST", "/wp/v2/menu-items", body);
    assert_eq!(save.title, b"x".to_vec());
}

/// A menu item wpdb refuses is the error of an insert or of an update.
#[test]
fn a_menu_item_wpdb_refuses_is_the_posts_error() {
    let site = changed(Vec::new(), vec![menu_item(1, b"Old", "publish", 3)]);
    let refused = |target: &str| {
        let body = r#"{"title":"x","url":"/x"}"#;
        let asked = Asked::new("administrator", "POST", target, body);
        let (plan, served) = on(&site, &asked, Outcome::InvalidText("wpdb's".into()));
        assert!(plan.is_some(), "{target}");
        (served.status, text_of(&served))
    };
    let (status, text) = refused("/wp/v2/menu-items");
    assert_eq!(status, 500, "{text}");
    assert!(text.contains("db_insert_error"), "{text}");
    let message = "Could not insert post into the database.";
    assert!(text.contains(message), "{text}");
    let (status, text) = refused("/wp/v2/menu-items/1");
    assert_eq!(status, 500, "{text}");
    assert!(text.contains("db_update_error"), "{text}");
    let message = "Could not update post in the database.";
    assert!(text.contains(message), "{text}");
}

/// A write whose menu is refused by `wp_update_nav_menu_item()` answers its
/// error with 400.
#[test]
fn a_menu_item_write_answers_the_errors_of_the_menu() {
    let body = r#"{"title":"x","url":"/x","menus":999}"#;
    let site = oracle("administrator", &[]);
    let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", body);
    let failed = Outcome::Failed("invalid_menu_id", "Invalid menu ID.".into(), 400);
    let (plan, served) = on(&site, &asked, failed);
    assert!(plan.is_some());
    let text = text_of(&served);
    assert_eq!(served.status, 400, "{text}");
    assert!(text.contains("invalid_menu_id"), "{text}");
}

/// An update starts from the item as stored and changes only what it is
/// given; an item that is none is 404.
#[test]
fn a_menu_item_update_keeps_what_it_is_not_given() {
    // Post 1 of the fixture stands for the item: the oracle's checks know it.
    let mut site = changed(Vec::new(), vec![menu_item(1, b"Old", "publish", 3)]);
    site.meta = vec![
        (1, "_menu_item_type", b"custom"),
        (1, "_menu_item_object", b"custom"),
        (1, "_menu_item_object_id", b"700"),
        (1, "_menu_item_url", b"http://example.org/old"),
        (1, "_menu_item_menu_item_parent", b"5"),
        (1, "_menu_item_target", b"_blank"),
    ];
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/menu-items/1",
        r#"{"title":"New"}"#,
    );
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    assert_eq!(served.status, 200, "{}", text_of(&served));
    let Some(Write::MenuItem(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    let expected = MenuSave {
        id: 1,
        object_id: 700,
        object: b"custom".to_vec(),
        parent: 5,
        position: 3,
        kind: b"custom".to_vec(),
        title: b"New".to_vec(),
        url: b"http://example.org/old".to_vec(),
        target: b"_blank".to_vec(),
        publish: true,
        ..MenuSave::default()
    };
    assert_eq!(*save, expected);
    let missing = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/menu-items/701",
        r#"{"title":"x"}"#,
    );
    let (plan, served) = on(&site, &missing, Outcome::Written(701));
    assert_eq!((plan, served.status), (None, 404));
    // The first item's position is 1; classes stored as no array are
    // `(array)` cast; a raw title that is empty keeps the stored one.
    let mut site = changed(Vec::new(), vec![menu_item(1, b"Old", "publish", 0)]);
    site.meta = vec![
        (1, "_menu_item_type", b"custom"),
        (1, "_menu_item_url", b"http://example.org/old"),
        (1, "_menu_item_classes", b"plain"),
    ];
    let untitled = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/menu-items/1",
        r#"{"title":{"raw":""}}"#,
    );
    let (plan, served) = on(&site, &untitled, Outcome::Written(1));
    assert_eq!(served.status, 200, "{}", text_of(&served));
    let Some(Write::MenuItem(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    let kept = (save.position, save.classes, save.title);
    assert_eq!(kept, (1, b"plain".to_vec(), b"Old".to_vec()));
}

/// A `rest_pre_insert_nav_menu_item` callback that does not run to its end
/// refuses the write before it is planned.
#[test]
fn a_menu_item_whose_pre_insert_filter_fails_is_refused() {
    let hook = "rest_pre_insert_nav_menu_item";
    let broken: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        hyscribe_testkit::hooks::unrun(&[hook], None);
    let site = oracle("administrator", &[]);
    let body = r#"{"title":"x","url":"/x"}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", body);
    let (plan, served) =
        hyscribe_model::hooks::scoped(&broken, || on(&site, &asked, Outcome::Written(1)));
    assert!(plan.is_none());
    assert_eq!(served.status, 403, "{}", text_of(&served));
}

/// Who may write: not a visitor, nor one without `edit_theme_options`, nor
/// one who may not read the post an item would link to, which WordPress
/// leaves unchecked; an update that does not change the link is not asked.
#[test]
fn a_menu_item_write_needs_its_permissions() {
    let body = r#"{"title":"x","type":"post_type","object_id":98}"#;
    let who = |role, deny: &'static [&'static str]| {
        let site = oracle(role, deny);
        let asked = Asked::new(role, "POST", "/wp/v2/menu-items", body);
        on(&site, &asked, Outcome::Written(701)).1
    };
    assert_eq!(who("visitor", &[]).status, 401);
    assert_eq!(who("subscriber", &[]).status, 403);
    let refused = who("administrator", &["read_post"]);
    let text = text_of(&refused);
    assert_eq!(refused.status, 403, "{text}");
    assert!(text.contains("rest_cannot_read_object"), "{text}");
    assert!(
        text.contains("Sorry, you are not allowed to link to this item."),
        "{text}"
    );
    assert_eq!(who("administrator", &[]).status, 201);
    // A published post is linked by anyone who may write menus.
    let body = r#"{"title":"x","type":"post_type","object_id":1}"#;
    let site = oracle("administrator", &["read_post"]);
    let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items", body);
    assert_eq!(on(&site, &asked, Outcome::Written(701)).1.status, 201);
    // An update that leaves the link alone is not asked.
    let mut site = changed(Vec::new(), vec![menu_item(1, b"Old", "publish", 3)]);
    site.oracle = oracle("administrator", &["read_post"]);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/menu-items/1",
        r#"{"title":"New"}"#,
    );
    assert_eq!(on(&site, &asked, Outcome::Written(1)).1.status, 200);
    // An item that links to a post the user may not read keeps the link only
    // while the update leaves it alone; a change of the object or of the type
    // asks again.
    site.meta = vec![
        (1, "_menu_item_type", b"post_type"),
        (1, "_menu_item_object", b"post"),
        (1, "_menu_item_object_id", b"98"),
    ];
    let update = |body: &str| {
        let asked = Asked::new("administrator", "POST", "/wp/v2/menu-items/1", body);
        let served = on(&site, &asked, Outcome::Written(1)).1;
        (served.status, text_of(&served))
    };
    assert_eq!(update(r#"{"title":"New"}"#).0, 200);
    assert_eq!(update(r#"{"object_id":1}"#).0, 200);
    for body in [r#"{"object_id":98}"#, r#"{"type":"post_type"}"#] {
        let (status, text) = update(body);
        assert_eq!(status, 403, "{body} {text}");
        assert!(text.contains("rest_cannot_read_object"), "{text}");
    }
}

/// An upload to the media collection plans its fields, refuses a parent
/// that is a revision or an attachment and answers 501 for a file by its
/// URL and for a text it cannot read; once written it answers the
/// attachment with `201`, or the upload's refusal.
#[test]
fn uploads_plan_their_fields() {
    let body = r#"{"title":"T","caption":{"raw":"C"},"description":"D","alt_text":"A","post":1}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/media&_fields=id", body);
    let site = oracle("administrator", &[]);
    // The extra posts' attachment 95, written; its answer only its ID.
    let (plan, served) = on(&site, &asked, Outcome::Written(95));
    let some = |text: &str| Some(text.as_bytes().to_vec());
    let upload = Upload {
        title: some("T"),
        caption: some("C"),
        description: some("D"),
        alt_text: some("A"),
        post: 1,
        ..Upload::default()
    };
    let plan = plan.unwrap();
    assert_eq!(plan.write, Write::Upload(Box::new(upload)));
    assert!(!plan.unfiltered_html);
    assert_eq!(served.status, 201, "{}", text_of(&served));
    let location = served.headers.iter().find(|(name, _)| name == "Location");
    assert!(location.is_some_and(|(_, url)| url.ends_with("/wp/v2/media/95")));
    // Without a file it has no size.
    let sized = Asked::new("administrator", "POST", "/wp/v2/media&_fields=filesize", "");
    let served = on(&site, &sized, Outcome::Written(95)).1;
    assert_eq!(text_of(&served), r#"{"filesize":null}"#);
    let refused = Outcome::Failed("rest_upload_no_data", "No data supplied.".into(), 400);
    let (_, served) = on(&site, &asked, refused);
    assert_eq!(served.status, 400);
    assert!(text_of(&served).contains(r#""code":"rest_upload_no_data""#));
    // An attachment wpdb refuses is the attachments controller's 400.
    let invalid = Outcome::InvalidText("wpdb's".into());
    let (_, served) = on(&site, &asked, invalid);
    assert_eq!(served.status, 400);
    let expected = r#"{"code":"db_insert_error","message":"Could not insert attachment into the database.","data":{"status":400},"additional_data":["wpdb's"]}"#;
    assert_eq!(text_of(&served), expected);
    // A negative parent is no post, not the post of its absolute value:
    // `current_user_can( 'edit_post', -1 )` is false for everyone.
    let served = answered("administrator", "POST", "/wp/v2/media", r#"{"post":-1}"#);
    assert_eq!(served.status, 403, "{served:?}");
    assert!(text_of(&served).contains("rest_cannot_edit"));
    // The draft's image 97 and post 1's revision 99 are no parents.
    for parent in [97, 99] {
        let body = format!(r#"{{"post":{parent}}}"#);
        let served = answered("administrator", "POST", "/wp/v2/media", &body);
        assert_eq!(served.status, 400, "{parent}");
        assert!(
            text_of(&served).contains("Invalid parent type."),
            "{parent}"
        );
    }
    for body in [
        r#"{"title":{"raw":5}}"#,
        r#"{"caption":{"raw":5}}"#,
        r#"{"description":{"raw":5}}"#,
    ] {
        let served = answered("administrator", "POST", "/wp/v2/media", body);
        assert_eq!(served.status, 501, "{body}");
    }
}

/// The plan of an upload of `body` by the administrator of the default install
/// with `registered` and `metas`, and the answer's status.
fn upload_plan(
    (registered, metas): (Vec<Registered>, Vec<RegisteredMeta>),
    body: &str,
) -> (Option<Upload>, u16) {
    let site = super::Oracle {
        registered,
        metas,
        ..super::Oracle::over(super::content::default_install(), false)
    };
    let asked = Asked::new("administrator", "POST", "/wp/v2/media", body);
    let (plan, served) = on(&site, &asked, Outcome::Failed("kept", String::new(), 418));
    let upload = plan.map(|plan| match plan.write {
        Write::Upload(upload) => *upload,
        other => panic!("{other:?}"),
    });
    (upload, served.status)
}

/// An upload plans the fields `prepare_item_for_database()` takes and the
/// meta registered for attachments, and what PHP refuses once the file is
/// written is kept for then.
#[test]
fn an_upload_plans_its_fields() {
    let meta = |key: &str| RegisteredMeta {
        subtype: "attachment".into(),
        key: key.into(),
        args: hyscribe_phpser::json_decode(
            br#"{"type":"string","single":true,"show_in_rest":true}"#,
        )
        .unwrap(),
    };
    let metas = || vec![meta("ext_priority"), meta("_ext_secret")];
    let planned = |body: &str| upload_plan((Vec::new(), metas()), body);
    let body = r#"{"date":"2026-01-02T03:04:05","slug":"A Slug","status":"private","author":1,"comment_status":"closed","ping_status":"open","featured_media":-5,"meta":{"ext_priority":"high","footnotes":"[]"},"password":"x","menu_order":4}"#;
    let (upload, status) = planned(body);
    assert_eq!(status, 418);
    let date = "2026-01-02 03:04:05";
    let expected = Upload {
        save: Save {
            status: Some("private".into()),
            date: Some((date.into(), date.into())),
            edit_date: true,
            slug: Some(b"a-slug".to_vec()),
            author: Some(1),
            comment_status: Some("closed".into()),
            ping_status: Some("open".into()),
            registered_meta: vec![(
                "ext_priority".into(),
                MetaWrite::Set(Value::String(b"high".to_vec())),
            )],
            ..Save::default()
        },
        featured_media: Some((5, false)),
        ..Upload::default()
    };
    assert_eq!(upload, Some(expected));
    let upload = planned(r#"{"author":999}"#).0.unwrap();
    let message = "Invalid author ID.".into();
    let refused = Outcome::Failed("rest_invalid_author", message, 400);
    assert_eq!(upload.refused, Some(refused));
    // A meta key that is protected answers once the attachment is kept.
    let upload = planned(r#"{"meta":{"_ext_secret":"s"}}"#).0.unwrap();
    assert_eq!(upload.save.meta_error.map(|error| error.status), Some(403));
}

/// An upload's meta is asked for of the attachment as `wp_insert_post()` keeps
/// it, private or else inheriting its status; a refused one is the answer once
/// the attachment is written.
#[test]
fn an_upload_s_meta_follows_the_status_it_keeps() {
    let written = |caps: &[&str], body: &str| {
        let own = include_str!("../../../../reference/rest/own-posts.sql");
        let mut content = super::content::default_install_with(own);
        let caps = caps.iter().copied().map(|cap| (cap, Value::Bool(true)));
        let caps = Value::Array(
            caps.map(|(cap, on)| (Key::String(cap.into()), on))
                .collect(),
        );
        let caps = hyscribe_phpser::encode(&caps);
        let is_caps = |user: u64, name: &str| user == 1 && name == "wp_capabilities";
        let rows = &mut content.usermeta;
        rows.retain(|(user, name, _)| !is_caps(*user, name));
        rows.push((1, "wp_capabilities".into(), caps));
        let site = super::Oracle {
            metas: vec![RegisteredMeta {
                subtype: "attachment".into(),
                key: "ext_note".into(),
                args: hyscribe_phpser::json_decode(
                    br#"{"type":"string","single":true,"show_in_rest":true}"#,
                )
                .unwrap(),
            }],
            ..super::Oracle::over(Box::leak(Box::new(content)), false)
        };
        let asked = Asked::new("administrator", "POST", "/wp/v2/media", body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        let Some(Write::Upload(upload)) = plan.map(|plan| plan.write) else {
            panic!("not planned: {body} {}", text_of(&served));
        };
        let refused = upload.refused.map(|refused| match refused {
            Outcome::Failed(code, _, status) => (code, status),
            other => panic!("{other:?}"),
        });
        (upload.save.registered_meta.len(), served.status, refused)
    };
    let editing = ["author", "edit_others_posts"];
    let private = r#"{"status":"private","author":702,"meta":{"ext_note":"n"}}"#;
    assert_eq!(written(&editing, private), (0, 403, None));
    let inherits = r#"{"status":"publish","author":702,"meta":{"ext_note":"n"}}"#;
    assert_eq!(written(&editing, inherits).0, 1);
    let publishing = ["contributor", "upload_files", "publish_posts"];
    let own = r#"{"status":"publish","meta":{"ext_note":"n"}}"#;
    assert_eq!(written(&publishing, own).0, 1);
    // A status the user may not give is PHP's refusal once the file is kept.
    let refused = written(&["contributor", "upload_files"], own).2;
    assert_eq!(refused, Some(("rest_cannot_publish", 403)));
}

/// The terms of a taxonomy an extension registers for attachments are refused
/// before the upload is stored, and only where given.
#[test]
fn an_upload_with_an_extension_s_terms_is_not_ported() {
    let genre = || {
        vec![Registered::Taxonomy {
            name: "ext_genre".into(),
            object_types: vec!["attachment".into()],
            args: hyscribe_phpser::json_decode(
                br#"{"public":true,"show_in_rest":true,"rest_base":"genres"}"#,
            )
            .unwrap(),
        }]
    };
    let (upload, status) = upload_plan((genre(), Vec::new()), r#"{"genres":[1]}"#);
    assert_eq!((upload, status), (None, 501));
    let (upload, _) = upload_plan((genre(), Vec::new()), r#"{"title":"T"}"#);
    assert!(upload.is_some());
}

/// `handle_featured_media()` of a new attachment: audio and video take an
/// image that has a thumbnail, 0 takes none, and other files are refused.
#[test]
fn an_upload_s_featured_image_follows_its_type() {
    let featured = |given, mime| {
        let upload = Upload {
            featured_media: given,
            ..Upload::default()
        };
        let code = |refused: Response| refused.data.get_str("code").unwrap().to_php_string();
        upload
            .featured(mime)
            .map_err(|refused| String::from_utf8(code(refused)).unwrap())
    };
    let no_support = Err("rest_no_featured_media".to_owned());
    assert_eq!(featured(None, "image/jpeg"), Ok(None));
    assert_eq!(featured(Some((0, false)), "image/jpeg"), no_support);
    assert_eq!(featured(Some((5, true)), "image/jpeg"), no_support);
    for mime in ["audio/wav", "video/mp4"] {
        assert_eq!(featured(Some((0, false)), mime), Ok(None));
        assert_eq!(featured(Some((5, true)), mime), Ok(Some(5)));
        let invalid = Err("rest_invalid_featured_media".to_owned());
        assert_eq!(featured(Some((5, false)), mime), invalid);
    }
}

/// A role given twice is added once, as `add_role()` skips a role the user
/// has.
#[test]
fn roles_are_added_once_each() {
    let roles = r#"{"roles":["administrator","administrator"]}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/users/1", roles);
    let (plan, _) = on(&oracle("administrator", &[]), &asked, Outcome::Written(1));
    let Some(Write::User(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    assert_eq!(save.roles, Some(vec![b"administrator".to_vec()]));
}

/// A role the site does not have is refused, and so is one without
/// `edit_users` for oneself.
#[test]
fn an_unknown_role_and_the_loss_of_one_s_own_are_refused() {
    for (role, status, why) in [
        ("nobody", 400, "The role nobody does not exist."),
        ("subscriber", 403, "not allowed to give users that role"),
    ] {
        let body = format!(r#"{{"roles":["{role}"]}}"#);
        let asked = Asked::new("administrator", "POST", "/wp/v2/users/1", &body);
        let (plan, served) = on(&oracle("administrator", &[]), &asked, Outcome::Written(1));
        assert!(plan.is_none(), "{role}");
        assert_eq!(served.status, status, "{role}");
        let text = text_of(&served);
        assert!(text.contains("rest_user_invalid_role"), "{text}");
        assert!(text.contains(why), "{text}");
    }
}

/// Updating a user with only `id` and `roles` asks only `promote_user`; any
/// other parameter (or empty `roles`) still asks `edit_user`.
#[test]
fn role_only_user_update_needs_only_promote_user() {
    let promote_only = oracle("administrator", &["edit_user"]);
    let roles = r#"{"roles":["administrator"]}"#;
    for target in [
        "/wp/v2/users/1",
        "/wp/v2/users/1&rest_route=/wp/v2/users/1",
        "/wp/v2/users/me",
    ] {
        let asked = Asked::new("administrator", "PUT", target, roles);
        let (plan, served) = on(&promote_only, &asked, Outcome::Written(1));
        assert!(plan.is_some(), "{target}: {}", text_of(&served));
    }
    for (target, body) in [
        (
            "/wp/v2/users/1",
            r#"{"roles":["administrator"],"name":"Ada"}"#,
        ),
        ("/wp/v2/users/1", r#"{"roles":["administrator"],"extra":1}"#),
        ("/wp/v2/users/1", r#"{"roles":[]}"#),
    ] {
        let asked = Asked::new("administrator", "PUT", target, body);
        let (plan, served) = on(&promote_only, &asked, Outcome::Written(1));
        assert!(plan.is_none(), "{target} {body}");
        assert_eq!(served.status, 403);
        assert!(text_of(&served).contains("rest_cannot_edit\""));
    }
    let pretty = Oracle {
        fixture: site::Fixture {
            pretty: true,
            ..promote_only.fixture
        },
        ..promote_only
    };
    let asked = Asked::new(
        "administrator",
        "PUT",
        "/wp/v2/users/1&rest_route=/wp/v2/users/1",
        roles,
    );
    let (plan, served) = on(&pretty, &asked, Outcome::Written(1));
    assert!(plan.is_none());
    assert_eq!(served.status, 403);
    assert!(text_of(&served).contains("rest_cannot_edit\""));
    let edit_only = oracle("administrator", &["promote_user"]);
    let asked = Asked::new("administrator", "PUT", "/wp/v2/users/1", roles);
    let (plan, served) = on(&edit_only, &asked, Outcome::Written(1));
    assert!(plan.is_none());
    assert_eq!(served.status, 403);
    assert!(text_of(&served).contains("rest_cannot_edit_roles\""));
}

/// A plugin's `editable_roles` filter limits the roles a user is given: a role
/// it drops, an answer that is no array and a callback that did not run to its
/// end each refuse with 403, and one it keeps is planned.
#[test]
fn the_editable_roles_filter_limits_the_roles_given() {
    let asked = |role: &str| {
        let body = format!(r#"{{"roles":["{role}"]}}"#);
        Asked::new("administrator", "POST", "/wp/v2/users/1", &body)
    };
    let given = |role: &str| {
        on(
            &oracle("administrator", &[]),
            &asked(role),
            Outcome::Written(1),
        )
    };
    let role = |name: &str| {
        let name = Value::String(name.as_bytes().to_vec());
        let entry = Value::Array(vec![(Key::String(b"name".to_vec()), name.clone())]);
        (
            Key::String(name.as_bytes().map(<[u8]>::to_vec).unwrap_or_default()),
            entry,
        )
    };
    assert!(given("administrator").0.is_some());
    let kept = Value::Array(vec![role("editor")]);
    let (editor, fired) =
        hyscribe_testkit::hooks::recorded(&[("editable_roles", kept.clone())], || {
            given("administrator")
        });
    assert!(editor.0.is_none());
    assert_eq!(editor.1.status, 403);
    assert!(
        String::from_utf8_lossy(&editor.1.body).contains("not allowed to give users that role")
    );
    assert!(fired.iter().any(|(hook, _, _)| hook == "editable_roles"));
    let both = Value::Array(vec![role("editor"), role("administrator")]);
    let (listed, _) =
        hyscribe_testkit::hooks::recorded(&[("editable_roles", both)], || given("administrator"));
    assert!(listed.0.is_some());
    let none = Value::String(b"all".to_vec());
    let (refused, _) =
        hyscribe_testkit::hooks::recorded(&[("editable_roles", none)], || given("administrator"));
    assert_eq!(refused.1.status, 403);
    let failing = hyscribe_testkit::hooks::unrun(&["editable_roles"], None);
    let failed = hyscribe_model::hooks::scoped(&failing, || given("administrator"));
    assert_eq!(failed.1.status, 403);
}

/// `reference/rest/media.sql`'s attachments, as `role` sees the site.
fn media(role: &'static str) -> Oracle {
    Oracle {
        role,
        fixture: site::Fixture {
            ttd: false,
            pretty: false,
            extra: false,
            state: Some(site::with_media(false)),
        },
        deny: &[],
    }
}

/// The plan of `who`'s `method target` with the JSON `body` over the media.
fn media_plan(who: &'static str, method: &'static str, target: &str, body: &str) -> Plan {
    let asked = Asked::new(who, method, target, body);
    on(&media(who), &asked, Outcome::Written(9131))
        .0
        .expect("a plan")
}

/// An attachment's update gives `wp_insert_post()` its description and
/// caption as its content and excerpt, its `post` as the parent and its
/// alt text, and leaves out what its schema does not have.
#[test]
fn a_media_update_plans_its_fields() {
    let body = r#"{"title":"T","caption":"C","description":{"raw":"D"},"alt_text":"<b>A</b> alt","post":2,"slug":"s","password":"x","content":"c","excerpt":"e","comment_status":"closed"}"#;
    let plan = media_plan("administrator", "POST", "/wp/v2/media/9131", body);
    let Write::Save(save) = plan.write else {
        panic!("{:?}", plan.write)
    };
    assert_eq!(
        (save.id, save.post_type.as_str(), save.parent),
        (9131, "attachment", Some(2))
    );
    assert_eq!(
        (save.title, save.content, save.excerpt),
        (
            Some(b"T".to_vec()),
            Some(b"D".to_vec()),
            Some(b"C".to_vec())
        )
    );
    assert_eq!(
        (save.alt_text, save.slug, save.password),
        (Some(b"A alt".to_vec()), Some(b"s".to_vec()), None)
    );
    assert_eq!(save.comment_status.as_deref(), Some("closed"));
    // A caption that is a string, no description, and no parent.
    let plan = media_plan(
        "administrator",
        "PATCH",
        "/wp/v2/media/9131",
        r#"{"caption":"C"}"#,
    );
    let Write::Save(save) = plan.write else {
        panic!("{:?}", plan.write)
    };
    assert_eq!(
        (save.excerpt, save.content, save.parent, save.alt_text),
        (Some(b"C".to_vec()), None, None, None)
    );
}

#[test]
fn what_a_media_update_does_not_port_is_refused_before_it_writes() {
    let who = "administrator";
    let sent = |body: &str| {
        let asked = Asked::new(who, "POST", "/wp/v2/media/9131", body);
        on(&media(who), &asked, Outcome::Written(9131))
    };
    // `featured_media` is validated and left alone, and a negative parent,
    // even the negative of an attachment ID, is none.
    for (body, parent) in [
        (r#"{"featured_media":1}"#, None),
        (r#"{"featured_media":1,"title":"T"}"#, None),
        (r#"{"post":-5}"#, Some(0)),
        (r#"{"post":-9132}"#, Some(0)),
    ] {
        let (plan, _) = sent(body);
        let Some(Write::Save(save)) = plan.map(|plan| plan.write) else {
            panic!("{body}");
        };
        assert_eq!((save.parent, save.thumbnail), (parent, None), "{body}");
    }
    // A description or caption whose `raw` is no text.
    for body in [r#"{"description":{"raw":5}}"#, r#"{"caption":{"raw":[]}}"#] {
        let (plan, served) = sent(body);
        assert!(plan.is_none() && served.status == 501, "{body}");
    }
    // A parent that is an attachment.
    let (plan, served) = sent(r#"{"post":9132}"#);
    assert!(plan.is_none() && served.status == 400, "{served:?}");
    assert!(text_of(&served).contains("Invalid parent type."));
    // An attachment with no file size is answered with the size of its file.
    let asked = Asked::new(who, "POST", "/wp/v2/media/9152", r#"{"title":"T"}"#);
    let (plan, served) = on(&media(who), &asked, Outcome::Written(9152));
    assert!(plan.is_some() && served.status == 200, "{served:?}");
}

/// A media delete is forced, or refused as `MEDIA_TRASH` is off; with it on,
/// it moves the attachment to the trash, once.
#[test]
fn media_deletes_are_forced() {
    let plan = media_plan(
        "administrator",
        "DELETE",
        "/wp/v2/media/9131&force=true",
        "",
    );
    assert_eq!(plan.write, Write::DeleteAttachment(9131));
    let (plan, served) = on(
        &media("administrator"),
        &Asked::new("administrator", "DELETE", "/wp/v2/media/9131", ""),
        Outcome::Written(9131),
    );
    assert!(plan.is_none() && served.status == 501);
    assert!(text_of(&served).contains("rest_trash_not_supported"));
    let mut site = changed(Vec::new(), Vec::new());
    site.media_trash = true;
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/media/95", "");
    let (plan, _) = on(&site, &asked, Outcome::Written(95));
    assert_eq!(plan.map(|plan| plan.write), Some(Write::Trash(95)));
    // A deleted attachment's answer is its own, as it was.
    let asked = Asked::new("administrator", "DELETE", "/wp/v2/media/9131&force=1", "");
    let (_, served) = on(&media("administrator"), &asked, Outcome::Written(9131));
    assert!(text_of(&served).starts_with(r#"{"deleted":true,"previous":{"id":9131,"#));
}

/// A themes read plans the global styles post of the bundled theme where
/// the site has none and its links are wanted, and plans no write else.
#[test]
fn themes_reads_plan_the_global_styles_post() {
    let who = "administrator";
    let planned = |target: &str| {
        let asked = Asked::new(who, "GET", target, "");
        on(&oracle(who, &[]), &asked, Outcome::Written(1)).0
    };
    let creates = Write::StylesPost(Some("twentytwentyfive".into()));
    for target in [
        "/wp/v2/themes",
        "/wp/v2/themes&status[]=active",
        "/wp/v2/themes&status[]=active&status[]=inactive",
        "/wp/v2/themes&status[]=active&context=edit",
        "/wp/v2/themes/twentytwentyfive",
        "/wp/v2/themes/twentytwentyfive&_fields=_links",
    ] {
        assert_eq!(
            planned(target).map(|plan| plan.write),
            Some(creates.clone()),
            "{target}"
        );
    }
    // No links, another status, another theme: nothing to write.
    for target in [
        "/wp/v2/themes&status[]=active&_fields=stylesheet",
        "/wp/v2/themes&status[]=inactive",
        "/wp/v2/themes&_fields=stylesheet",
        "/wp/v2/themes/twentytwentyfour",
        "/wp/v2/themes/twentytwentyfive&_fields=stylesheet",
    ] {
        assert!(planned(target).is_none(), "{target}");
    }
}

/// The preferences `body` (JSON) is saved as, with what `stored` holds, and
/// the answer once written: `update_value()`'s plan and error.
fn preferences(
    stored: Option<&'static [u8]>,
    target: (&'static str, &str),
    body: &str,
) -> (Option<Preferences>, Served) {
    let site = Changed {
        usermeta: stored
            .map(|value| (1, "wp_persisted_preferences", value))
            .into_iter()
            .collect(),
        ..changed(Vec::new(), Vec::new())
    };
    let asked = Asked::new("administrator", target.0, target.1, body);
    let (plan, served) = on(&site, &asked, Outcome::Written(1));
    let Some(Write::User(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    assert_eq!(save.meta_error.is_some(), served.status >= 400, "{body}");
    (save.preferences, served)
}

/// The persisted preferences of the `meta` are written as
/// `update_value()` writes them: the new value, nothing for what the row
/// holds already, a delete for `null`.
#[test]
fn preferences_are_planned_as_update_value_writes_them() {
    let me = ("POST", "/wp/v2/users/me");
    let key = || "wp_persisted_preferences".to_string();
    let json = |text: &str| hyscribe_phpser::json_decode(text.as_bytes());
    let given = |value: &str| format!(r#"{{"meta":{{"persisted_preferences":{value}}}}}"#);
    let stored: &[u8] = br#"a:1:{s:1:"a";i:1;}"#;
    let set = |value| Some(Preferences { key: key(), value });
    assert_eq!(
        preferences(None, me, &given(r#"{"a":1}"#)).0,
        set(json(r#"{"a":1}"#))
    );
    assert_eq!(preferences(Some(stored), me, &given(r#"{"a":1}"#)).0, None);
    // An array is the same only in its order and types.
    for other in [r#"{"a":"1"}"#, r#"{"b":2,"a":1}"#, "[]"] {
        let planned = preferences(Some(stored), me, &given(other)).0;
        assert_eq!(planned, set(json(other)), "{other}");
    }
    for body in ["{}", r#"{"meta":{"other":1}}"#, r#"{"meta":{}}"#] {
        assert_eq!(preferences(Some(stored), me, body).0, None, "{body}");
    }
    // The administrator's user 1, by `me` and by its ID.
    let by_id = ("POST", "/wp/v2/users/1");
    assert_eq!(preferences(None, by_id, &given("null")).0, None);
    assert_eq!(preferences(Some(stored), me, &given("null")).0, set(None));
    assert_eq!(
        preferences(Some(stored), by_id, &given("null")).0,
        set(None)
    );
}

/// What PHP answers where `update_value()` refuses a value, once the user
/// is written: `add_data()` keeps the validation's data as additional.
#[test]
fn refused_preferences_are_answered_as_php_answers_them() {
    let me = ("POST", "/wp/v2/users/me");
    let given = |value: &str| format!(r#"{{"meta":{{"persisted_preferences":{value}}}}}"#);
    let answer = |stored, value: &str| {
        let (write, served) = preferences(stored, me, &given(value));
        assert_eq!(write, None, "{value}");
        (
            served.status,
            String::from_utf8_lossy(&served.body).into_owned(),
        )
    };
    let type_error = |param: &str, ty: &str| {
        format!(
            r#"{{"code":"rest_invalid_type","message":"{param} is not of type {ty}.","data":{{"status":400}},"additional_data":[{{"param":"{param}"}}]}}"#
        )
    };
    assert_eq!(
        answer(None, r#""x""#),
        (400, type_error("meta.persisted_preferences", "object"))
    );
    assert_eq!(
        answer(None, r#"{"_modified":5}"#),
        (
            400,
            type_error("meta.persisted_preferences[_modified]", "string")
        )
    );
    let date = r#"{"code":"rest_invalid_date","message":"Invalid date.","data":{"status":400}}"#;
    assert_eq!(answer(None, r#"{"_modified":"nope"}"#), (400, date.into()));
    // A stored value the schema refuses cannot be reset.
    let invalid = r#"{"code":"rest_invalid_stored_value","message":"The persisted_preferences property has an invalid stored value, and cannot be updated to null.","data":{"status":500}}"#;
    assert_eq!(answer(Some(b"s:1:\"x\";"), "null"), (500, invalid.into()));
}

/// A new user's `meta` is written as an update's, over no stored value.
#[test]
fn a_new_user_s_preferences_are_planned() {
    let body = r#"{"username":"prefs","email":"prefs@example.test","password":"pw","meta":{"persisted_preferences":{"a":1}}}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/users", body);
    let (plan, served) = on(&oracle("administrator", &[]), &asked, Outcome::Written(9));
    let Some(Write::User(save)) = plan.map(|plan| plan.write) else {
        panic!("not planned");
    };
    let value = hyscribe_phpser::json_decode(br#"{"a":1}"#);
    let expected = Preferences {
        key: "wp_persisted_preferences".into(),
        value,
    };
    assert_eq!((save.id, save.preferences), (0, Some(expected)));
    assert_eq!(served.status, 201);
}

/// A write that names a key an extension registered for users is answered
/// 501 before anything is written, as is any write PHP does that is not
/// ported; the preferences and keys not registered or not shown in REST are
/// planned as before.
#[test]
fn a_registered_user_meta_is_not_written() {
    let meta = |key: &str, args: &str| RegisteredMeta {
        subtype: String::new(),
        key: key.into(),
        args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap(),
    };
    let site = super::Oracle {
        user_metas: vec![
            meta(
                "ext_nick",
                r#"{"type":"string","single":true,"show_in_rest":true}"#,
            ),
            meta("ext_quiet", r#"{"type":"string","single":true}"#),
        ],
        ..super::Oracle::over(super::content::default_install(), false)
    };
    let planned = |method: &'static str, target: &str, body: &str| {
        let asked = Asked::new("administrator", method, target, body);
        let (plan, served) = on(&site, &asked, Outcome::Written(1));
        (plan.is_some(), served.status)
    };
    let new = r#"{"username":"nick","email":"nick@example.test","password":"pw","meta":"#;
    assert_eq!(
        planned("PUT", "/wp/v2/users/1", r#"{"meta":{"ext_nick":"Ada"}}"#),
        (false, 501)
    );
    assert_eq!(
        planned(
            "POST",
            "/wp/v2/users",
            &format!(r#"{new}{{"ext_nick":"Ada"}}}}"#)
        ),
        (false, 501)
    );
    assert_eq!(
        planned("PUT", "/wp/v2/users/1", r#"{"meta":{"ext_quiet":"Ada"}}"#),
        (true, 200)
    );
    let preferences = r#"{"meta":{"persisted_preferences":{"a":1}}}"#;
    assert_eq!(planned("PUT", "/wp/v2/users/1", preferences), (true, 200));
}

/// A comment of `kind` the tests add: on post 2 unless said, as the user
/// `user`, approved `approved`.
fn added(id: u64, kind: &str, parent: u64, user: u64, approved: &str) -> CommentRow {
    CommentRow {
        comment: Comment {
            id,
            post_id: 2,
            comment_type: kind.into(),
            parent,
            user_id: user,
            content: if kind == "reaction" {
                b"2764".to_vec()
            } else {
                b"A note".to_vec()
            },
            ..Comment::default()
        },
        approved: approved.into(),
        ..CommentRow::default()
    }
}

/// A site with an open note (5001) and a resolved one (5002) on page 2,
/// a reaction to the open note by the administrator (5003), and one by
/// another user (5004).
fn noted() -> Changed {
    let me = super::role("administrator").1;
    Changed {
        comments: vec![
            added(5001, "note", 0, me, "0"),
            added(5002, "note", 0, me, "1"),
            added(5003, "reaction", 5001, me, "1"),
            added(5004, "reaction", 5001, me + 1, "1"),
            added(5005, "note", 5001, me, "0"),
        ],
        ..changed(Vec::new(), Vec::new())
    }
}

/// What `who`'s `method target` with `body` comes to on `site`.
fn comes_to(
    site: &Changed,
    who: &str,
    method: &'static str,
    target: &str,
    body: &str,
) -> (Option<Write>, u16, String) {
    let asked = Asked::new(who, method, target, body);
    let (plan, served) = on(site, &asked, Outcome::Written(5100));
    (plan.map(|plan| plan.write), served.status, text_of(&served))
}

/// A duplicate or flood message an extension filtered answers with it,
/// under the status PHP gives each: 409 and 400.
#[test]
fn a_filtered_duplicate_or_flood_message_is_the_answer() {
    let site = noted();
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/comments",
        r#"{"post":1,"content":"x"}"#,
    );
    for (code, status) in [("comment_duplicate", 409), ("comment_flood", 400)] {
        let outcome = Outcome::Failed(code, "Slow <b>down</b>".into(), status);
        let (plan, served) = on(&site, &asked, outcome);
        assert!(plan.is_some());
        assert_eq!(served.status, status);
        let body = text_of(&served);
        assert!(
            body.contains(code) && body.contains("Slow <b>down<\\/b>"),
            "{body}"
        );
    }
}

/// A comment is refused as `create_item()` refuses it, in PHP's order, and
/// planned for an editor, who moderates without managing options.
#[test]
fn comments_are_created_as_php_creates_them() {
    let site = noted();
    let long = "a".repeat(300);
    let admin = "administrator";
    let id = super::role(admin).1;
    let create = |who: &str, body: &str| comes_to(&site, who, "POST", "/wp/v2/comments", body);
    let refused = |body: &str, status: u16, code: &str| {
        let (_, got, text) = create(admin, body);
        assert_eq!(got, status, "{body}: {text}");
        assert!(text.contains(code), "{body}: {text}");
    };
    refused(
        r#"{"id":5001,"post":1,"content":"x"}"#,
        400,
        "rest_comment_exists",
    );
    refused(
        r#"{"type":"bogus","post":1,"content":"x"}"#,
        400,
        "rest_invalid_comment_type",
    );
    refused(
        r#"{"post":99999,"content":"x"}"#,
        403,
        "rest_comment_invalid_post_id",
    );
    refused(
        r#"{"post":1,"content":""}"#,
        400,
        "rest_comment_content_invalid",
    );
    refused(
        r#"{"post":1,"content":"x","meta":{"_wp_note_status":null}}"#,
        501,
        "",
    );
    let nameless = format!(r#"{{"post":1,"content":"x","author":{id},"author_name":""}}"#);
    refused(&nameless, 400, "rest_comment_author_data_required");
    let named =
        format!(r#"{{"post":1,"content":"x","author_name":"{long}","author_email":"a@b.test"}}"#);
    refused(&named, 400, "comment_author_column_length");
    // A date and an agent given are kept, and empty ones are not.
    let dated =
        r#"{"post":1,"content":"x","date":"2026-11-01T10:00:00","author_user_agent":"Bot/1"}"#;
    let blank = r#"{"post":1,"content":"x","author_user_agent":""}"#;
    let saved = |body: &str| match create(admin, body).0 {
        Some(Write::Comment(save)) => (save.date.is_some(), save.agent),
        other => panic!("{other:?}"),
    };
    assert_eq!(saved(dated), (true, Some(b"Bot/1".to_vec())));
    assert_eq!(saved(blank), (false, None));
    refused(
        r#"{"post":1,"content":"x","author":0}"#,
        400,
        "rest_comment_author_invalid",
    );
    let note = r#"{"type":"note","post":1,"content":"x"}"#;
    let (plan, status, text) = create(admin, note);
    assert!(plan.is_some() && status == 201, "{text}");
    let moderator = Changed {
        oracle: oracle("editor", &["manage_options"]),
        ..noted()
    };
    let asked = Asked::new(
        "editor",
        "POST",
        "/wp/v2/comments",
        r#"{"post":1,"content":"x","author_name":"E","author_email":"e@b.test"}"#,
    );
    let (plan, served) = on(&moderator, &asked, Outcome::Written(5100));
    assert!(
        plan.is_some() && served.status == 201,
        "{}",
        text_of(&served)
    );
    let (plan, status, text) = create(
        "editor",
        r#"{"post":1,"content":"x","author_name":"E","author_email":"e@b.test"}"#,
    );
    assert!(plan.is_some() && status == 201, "{text}");
}

/// What a request came to, and the hooks it fired.
type Heard = (
    (Option<Write>, u16, String),
    Vec<hyscribe_testkit::hooks::Fired>,
);

/// The names of a PHP array's keys, `comment_agent` left out: whether the
/// test request carries a user agent is not what it checks.
fn check_keys(check: &Value) -> Vec<String> {
    let entries = check.as_array().unwrap_or_default();
    let names = entries.iter().map(|(key, _)| key.to_php_string());
    let names = names.map(|name| String::from_utf8_lossy(&name).into_owned());
    names.filter(|name| name != "comment_agent").collect()
}

/// The value of `name` in a PHP array.
fn check_field(check: &Value, name: &str) -> Option<Value> {
    lookup(check.as_array().unwrap_or_default(), name).cloned()
}

fn string(text: &str) -> Option<Value> {
    Some(Value::String(text.as_bytes().to_vec()))
}

/// `allow_empty_comment` is asked where PHP asks it, on a create and an
/// update, with PHP's `$check`; its `true` lets empty content through, and
/// a callback that answers otherwise or does not run to its end does not.
#[test]
fn an_extension_may_allow_an_empty_comment() {
    let site = noted();
    let hook = "allow_empty_comment";
    let ask = |method: &'static str, target: &str, body: &str, answer: Value| -> Heard {
        let (got, fired) = hyscribe_testkit::hooks::recorded(&[(hook, answer)], || {
            comes_to(&site, "administrator", method, target, body)
        });
        (
            got,
            fired
                .into_iter()
                .filter(|(name, ..)| name == hook)
                .collect(),
        )
    };
    let post = "/wp/v2/comments";
    let note = "/wp/v2/comments/5001";
    let create = r#"{"post":1,"content":""}"#;
    // Without an extension on the hook, empty content is refused.
    for (method, target, body) in [("POST", post, create), ("PUT", note, r#"{"content":""}"#)] {
        let (plan, status, text) = comes_to(&site, "administrator", method, target, body);
        assert!(plan.is_none() && status == 400, "{method}: {status} {text}");
        assert!(text.contains("rest_comment_content_invalid"), "{text}");
    }
    // A create asks the hook with the comment as prepared, and its defaults.
    let ((plan, status, text), asked) = ask("POST", post, create, Value::Bool(true));
    assert!(plan.is_some() && status == 201, "{status} {text}");
    let [(_, value, args)] = asked.as_slice() else {
        panic!("{asked:?}");
    };
    assert_eq!(*value, Value::Bool(false));
    let [check] = args.as_slice() else {
        panic!("{args:?}");
    };
    let expected = [
        "comment_content",
        "comment_post_ID",
        "comment_parent",
        "comment_type",
        "comment_author",
        "comment_author_url",
        "user_id",
    ];
    assert_eq!(check_keys(check), expected);
    assert_eq!(check_field(check, "comment_content"), string(""));
    assert_eq!(check_field(check, "comment_post_ID"), Some(Value::Int(1)));
    assert_eq!(check_field(check, "comment_parent"), Some(Value::Int(0)));
    assert_eq!(check_field(check, "comment_type"), string("comment"));
    assert_eq!(check_field(check, "comment_author"), Some(Value::Null));
    assert_eq!(check_field(check, "user_id"), Some(Value::Int(0)));
    // Content the request does not give is set empty after the type.
    let bare = r#"{"post":1}"#;
    let ((plan, status, text), asked) = ask("POST", post, bare, Value::Bool(true));
    assert!(plan.is_some() && status == 201, "{status} {text}");
    let check = &asked[0].2[0];
    let expected = [
        "comment_post_ID",
        "comment_parent",
        "comment_type",
        "comment_content",
        "comment_author",
        "comment_author_url",
        "user_id",
    ];
    assert_eq!(check_keys(check), expected);
    assert_eq!(check_field(check, "comment_content"), string(""));
    // Anything but `true`, or a callback that did not run, refuses it.
    for answer in [Value::Bool(false), Value::Int(1)] {
        let ((plan, status, text), asked) = ask("POST", post, create, answer);
        assert!(plan.is_none() && status == 400, "{status} {text}");
        assert!(text.contains("rest_comment_content_invalid"), "{text}");
        assert_eq!(asked.len(), 1);
    }
    let broken: std::sync::Arc<dyn hyscribe_model::hooks::Dispatch> =
        hyscribe_testkit::hooks::unrun(&[hook], Some(Value::Bool(true)));
    let (plan, status, text) = hyscribe_model::hooks::scoped(&broken, || {
        comes_to(&site, "administrator", "POST", post, create)
    });
    assert!(plan.is_none() && status == 400, "{status} {text}");
    // The author, dates, agent and note status the request gave come with
    // it, in PHP's order, but never the email or IP address; a note that
    // resolves is allowed without the extension's word.
    let me = super::role("administrator").1;
    let full = format!(
        r#"{{"type":"note","post":1,"content":"","author":{me},"author_name":"E","author_email":"e@b.test","author_url":"http://x.test","date":"2026-11-01T10:00:00","author_user_agent":"Bot/1","meta":{{"_wp_note_status":"resolved"}}}}"#
    );
    let ((plan, status, text), asked) = ask("POST", post, &full, Value::Bool(false));
    assert!(plan.is_some() && status == 201, "{status} {text}");
    let check = &asked[0].2[0];
    let expected = [
        "comment_content",
        "comment_post_ID",
        "comment_parent",
        "user_id",
        "comment_author",
        "comment_author_url",
        "comment_date",
        "comment_date_gmt",
        "comment_type",
        "meta",
    ];
    assert_eq!(check_keys(check), expected);
    let user = Value::Int(i64::try_from(me).unwrap_or_default());
    assert_eq!(check_field(check, "user_id"), Some(user));
    assert_eq!(check_field(check, "comment_author"), string("E"));
    assert_eq!(check_field(check, "comment_agent"), string("Bot/1"));
    assert_eq!(check_field(check, "comment_type"), string("note"));
    let meta = check_field(check, "meta").unwrap_or_default();
    assert_eq!(check_field(&meta, "_wp_note_status"), string("resolved"));
    // Only a note resolves, and only with a status that does.
    for body in [
        r#"{"type":"note","post":1,"content":""}"#,
        r#"{"post":1,"content":"","meta":{"_wp_note_status":"resolved"}}"#,
    ] {
        let ((plan, status, text), _) = ask("POST", post, body, Value::Bool(false));
        assert!(plan.is_none() && status == 400, "{status} {text}");
        assert!(text.contains("rest_comment_content_invalid"), "{text}");
    }
    // Content that is not empty is asked about too.
    let (_, asked) = ask(
        "POST",
        post,
        r#"{"post":1,"content":"x"}"#,
        Value::Bool(false),
    );
    assert_eq!(asked.len(), 1);
    // A reaction's content is its key, and its user is pinned after.
    let react = r#"{"type":"reaction","post":2,"parent":5001,"content":"1f604"}"#;
    let (_, asked) = ask("POST", post, react, Value::Bool(false));
    let check = &asked[0].2[0];
    assert_eq!(check_field(check, "comment_content"), string("1f604"));
    assert_eq!(check_field(check, "user_id"), Some(Value::Int(0)));
    let react = r#"{"type":"reaction","post":2,"parent":5001}"#;
    let ((plan, status, _), asked) = ask("POST", post, react, Value::Bool(false));
    assert!(plan.is_none() && status == 400 && asked.is_empty());
    // An update asks it with the fields it prepared and the defaults.
    let put = r#"{"content":""}"#;
    let ((plan, status, text), asked) = ask("PUT", note, put, Value::Bool(true));
    assert!(plan.is_some() && status == 200, "{status} {text}");
    let expected = [
        "comment_content",
        "comment_post_ID",
        "comment_author",
        "comment_author_url",
        "comment_parent",
        "user_id",
    ];
    assert_eq!(check_keys(&asked[0].2[0]), expected);
    let ((plan, status, text), asked) = ask("PUT", note, put, Value::Bool(false));
    assert!(plan.is_none() && status == 400, "{status} {text}");
    assert!(text.contains("rest_comment_content_invalid"), "{text}");
    assert_eq!(asked.len(), 1);
    // An update that gives no content asks nothing.
    let moved = "/wp/v2/comments/5002";
    let ((plan, status, text), asked) = ask("PUT", moved, r#"{"post":1}"#, Value::Bool(false));
    assert!(plan.is_some() && status == 200, "{status} {text}");
    assert!(asked.is_empty(), "{asked:?}");
}

/// A note moves to another post unless it has replies, and its author is
/// reassigned only to a user there is.
#[test]
fn notes_are_moved_and_reassigned_as_php_does() {
    let site = noted();
    let put = |target: &str, body: &str| comes_to(&site, "administrator", "PUT", target, body);
    let (plan, status, text) = put("/wp/v2/comments/5002", r#"{"post":1}"#);
    assert!(plan.is_some() && status == 200, "{status} {text}");
    let (plan, status, text) = put("/wp/v2/comments/5001", r#"{"post":1}"#);
    assert!(plan.is_none() && status == 400, "{status} {text}");
    assert!(text.contains("rest_comment_has_children"), "{text}");
    let (plan, status, text) = put("/wp/v2/comments/5002", r#"{"author":99999}"#);
    assert!(plan.is_none() && status == 403, "{status} {text}");
    assert!(text.contains("rest_comment_invalid_author"), "{text}");
}

/// A reaction is a note's (7.2): checked in PHP's order, then stored as
/// the emoji's key, approved, for the current user alone.
#[test]
fn reactions_are_checked_and_pinned() {
    let site = noted();
    let create = |body: &str| comes_to(&site, "administrator", "POST", "/wp/v2/comments", body);
    let refused = |body: &str, status: u16, code: &str| {
        let (plan, got, text) = create(body);
        assert!(plan.is_none(), "{body}");
        assert_eq!(got, status, "{body}");
        assert!(text.contains(code), "{body}: {text}");
    };
    refused(
        r#"{"type":"reaction","post":2,"content":"1f44d"}"#,
        400,
        "rest_comment_invalid_parent",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":9999,"content":"1f44d"}"#,
        400,
        "rest_comment_invalid_parent",
    );
    refused(
        r#"{"type":"reaction","post":1,"parent":5001,"content":"1f44d"}"#,
        400,
        "same post",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":5002,"content":"1f44d"}"#,
        400,
        "resolved note",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":5001,"content":"nope"}"#,
        400,
        "rest_comment_invalid_reaction",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":5001,"content":"1f44d","status":"hold"}"#,
        400,
        "rest_comment_invalid_status",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":5001,"content":"2764"}"#,
        409,
        "rest_comment_duplicate_reaction",
    );
    refused(
        r#"{"type":"reaction","post":2,"parent":5001,"content":"1f44d","author":704}"#,
        403,
        "on behalf of another user",
    );
    let trashed = Changed {
        comments: vec![added(5001, "note", 0, 1, "trash")],
        ..changed(Vec::new(), Vec::new())
    };
    let (plan, status, text) = comes_to(
        &trashed,
        "administrator",
        "POST",
        "/wp/v2/comments",
        r#"{"type":"reaction","post":2,"parent":5001,"content":"1f44d"}"#,
    );
    assert_eq!((plan, status), (None, 400));
    assert!(text.contains("trashed or spam note"), "{text}");
    // The key is stored, tags stripped, whichever way the content is given.
    for body in [
        r#"{"type":"reaction","post":2,"parent":5001,"content":"<b>1f44d</b>"}"#,
        r#"{"type":"reaction","post":2,"parent":5001,"content":{"raw":" 1f44d "},"status":"approved"}"#,
    ] {
        let (plan, status, _) = create(body);
        let Some(Write::Comment(save)) = plan else {
            panic!("{body}")
        };
        assert_eq!(status, 201, "{body}");
        assert_eq!(save.content.as_deref(), Some(&b"1f44d"[..]));
        assert!(save.reaction && !save.note);
        assert_eq!(
            (save.status, save.user_id),
            (None, Some(super::role("administrator").1))
        );
    }
}

/// A reaction with no content, or content that is neither text nor has a
/// `raw`, is no emoji of the curated ones.
#[test]
fn a_reaction_without_text_is_no_emoji() {
    let site = noted();
    for body in [
        r#"{"type":"reaction","post":2,"parent":5001}"#,
        r#"{"type":"reaction","post":2,"parent":5001,"content":{"rendered":"1f44d"}}"#,
        r#"{"type":"reaction","post":2,"parent":5001,"content":5}"#,
    ] {
        let (plan, status, text) =
            comes_to(&site, "administrator", "POST", "/wp/v2/comments", body);
        assert_eq!((plan, status), (None, 400), "{body}: {text}");
        assert!(
            text.contains("rest_comment_invalid_reaction"),
            "{body}: {text}"
        );
    }
}

/// A reaction to a reply is judged by the thread's first note: open, it is
/// taken; resolved, it is refused; a reply whose first note is gone is the
/// first of its own thread.
#[test]
fn a_reaction_to_a_reply_follows_its_thread() {
    let me = super::role("administrator").1;
    let site = Changed {
        comments: vec![
            added(5001, "note", 0, me, "0"),
            added(5002, "note", 0, me, "1"),
            added(5005, "note", 5001, me, "0"),
            added(5008, "note", 5002, me, "0"),
            added(5009, "note", 9999, me, "0"),
        ],
        ..changed(Vec::new(), Vec::new())
    };
    let react = |parent: u64| {
        let body = format!(r#"{{"type":"reaction","post":2,"parent":{parent},"content":"1f44d"}}"#);
        comes_to(&site, "administrator", "POST", "/wp/v2/comments", &body)
    };
    for open in [5005, 5009] {
        assert!(
            matches!(react(open), (Some(Write::Comment(_)), 201, _)),
            "{open}"
        );
    }
    let (plan, status, text) = react(5008);
    assert_eq!((plan, status), (None, 400));
    assert!(text.contains("resolved note"), "{text}");
}

/// A note's summary counts the reactions with a key of the curated emoji,
/// leaves out the others and names the current user's latest.
#[test]
fn a_summary_counts_the_curated_emoji_only() {
    let me = super::role("administrator").1;
    let reaction = |id: u64, user: u64, key: &[u8]| {
        let mut row = added(id, "reaction", 5001, user, "1");
        row.comment.content = key.to_vec();
        row
    };
    let site = Changed {
        comments: vec![
            added(5001, "note", 0, me, "0"),
            reaction(5003, me, b"2764"),
            reaction(5004, me + 1, b"2764"),
            reaction(5006, me, b"not-an-emoji"),
            reaction(5007, me, b"2764"),
        ],
        ..changed(Vec::new(), Vec::new())
    };
    let (_, status, text) = comes_to(
        &site,
        "administrator",
        "GET",
        "/wp/v2/comments/5001&context=edit",
        "",
    );
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#""reaction_summary":{"2764":{"count":3,"current_user_reaction":5007}}"#),
        "{text}"
    );
}

/// A note's reply is a note on the note's post (7.2).
#[test]
fn note_replies_need_a_note_on_the_same_post() {
    let site = noted();
    let reply = |parent: u64, post: u64| {
        let body = format!(r#"{{"type":"note","post":{post},"parent":{parent},"content":"R"}}"#);
        comes_to(&site, "administrator", "POST", "/wp/v2/comments", &body)
    };
    assert!(matches!(reply(5001, 2), (Some(Write::Comment(_)), 201, _)));
    for (parent, post) in [(5003, 2), (5001, 1), (9999, 2)] {
        let (plan, status, text) = reply(parent, post);
        assert_eq!((plan, status), (None, 400), "{parent} {post}");
        assert!(text.contains("A note reply must be attached to a note on the same post."));
    }
}

/// A reaction is not edited, and only its author removes it, unless the
/// thread is resolved (7.2); a note with replies or reactions stays on its
/// post, and its new parent is a note.
#[test]
fn reactions_are_immutable_and_removed_by_their_author() {
    let site = noted();
    let on_comment = |method, id: u64, body: &str| {
        comes_to(
            &site,
            "administrator",
            method,
            &format!("/wp/v2/comments/{id}"),
            body,
        )
    };
    let (plan, status, text) = on_comment("POST", 5003, r#"{"content":"x"}"#);
    assert_eq!((plan, status), (None, 403));
    assert!(text.contains("rest_comment_update_not_allowed"));
    let (plan, status, _) = on_comment("DELETE", 5003, "");
    assert!(
        matches!(plan, Some(Write::TrashComment(5003))) && status == 200,
        "{plan:?} {status}"
    );
    let (plan, status, text) = on_comment("DELETE", 5004, "");
    assert_eq!((plan, status), (None, 403));
    assert!(text.contains("only remove your own reactions"));
    let frozen = Changed {
        comments: vec![
            added(5002, "note", 0, 1, "1"),
            added(5006, "reaction", 5002, super::role("administrator").1, "1"),
        ],
        ..changed(Vec::new(), Vec::new())
    };
    let (plan, status, text) = comes_to(
        &frozen,
        "administrator",
        "DELETE",
        "/wp/v2/comments/5006",
        "",
    );
    assert_eq!((plan, status), (None, 403));
    assert!(text.contains("cannot be removed from a resolved note"));
    // A note with reactions cannot move to another post, nor take a parent
    // that is no note.
    for (body, code) in [
        (r#"{"post":1}"#, "rest_comment_has_children"),
        (r#"{"parent":5003}"#, "rest_comment_invalid_parent"),
    ] {
        let (plan, status, text) = on_comment("POST", 5001, body);
        assert_eq!((plan, status), (None, 400), "{body}");
        assert!(text.contains(code), "{body}: {text}");
    }
    // A note with none moves, and takes a note of its new post as parent.
    let (plan, status, _) = on_comment("POST", 5005, r#"{"parent":5001}"#);
    assert!(plan.is_some() && status == 200);
}

/// A note lists its reactions' counts by emoji, each with the current
/// user's own reaction, and its link to children leaves reactions out.
#[test]
fn notes_summarize_their_reactions() {
    let site = noted();
    let (_, status, text) = comes_to(
        &site,
        "administrator",
        "GET",
        "/wp/v2/comments/5001&context=edit",
        "",
    );
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#""reaction_summary":{"2764":{"count":2,"current_user_reaction":5003}}"#),
        "{text}"
    );
    let (_, _, text) = comes_to(
        &site,
        "administrator",
        "GET",
        "/wp/v2/comments/5003&context=edit",
        "",
    );
    assert!(!text.contains("reaction_summary"), "{text}");
    assert!(text.contains("wp:action-trash"), "{text}");
    let (_, _, text) = comes_to(&site, "administrator", "GET", "/wp/v2/comments/5003", "");
    assert!(!text.contains("wp:action-trash"));
}

/// The privacy page is set only by a user who manages privacy (7.2).
#[test]
fn the_privacy_page_is_set_by_those_who_manage_privacy() {
    let plan = |deny: &'static [&'static str]| {
        let site = Changed {
            oracle: oracle("administrator", deny),
            ..changed(Vec::new(), Vec::new())
        };
        let body = r#"{"page_for_privacy_policy":2,"title":"T"}"#;
        let asked = Asked::new("administrator", "POST", "/wp/v2/settings", body);
        let (plan, _) = on(&site, &asked, Outcome::Written(1));
        let Some(Write::Settings(save)) = plan.map(|plan| plan.write) else {
            panic!()
        };
        save.options
            .into_iter()
            .map(|setting| setting.option)
            .collect::<Vec<_>>()
    };
    assert!(plan(&[]).contains(&"wp_page_for_privacy_policy".to_string()));
    assert_eq!(plan(&["manage_privacy_options"]), ["blogname"]);
}

/// A setting reset to null is refused where its stored value is invalid,
/// and the answer to a write holds the values the write cached.
#[test]
fn settings_reset_to_null_and_cached_answers() {
    let body = r#"{"posts_per_page":null}"#;
    let asked = Asked::new("administrator", "POST", "/wp/v2/settings", body);
    let broken = changed(vec![("posts_per_page", b"many")], Vec::new());
    let (_, served) = on(&broken, &asked, Outcome::Written(1));
    assert_eq!(served.status, 500);
    assert!(
        String::from_utf8_lossy(&served.body).contains("rest_invalid_stored_value"),
        "{}",
        String::from_utf8_lossy(&served.body)
    );
    let fine = changed(Vec::new(), Vec::new());
    let (_, served) = on(&fine, &asked, Outcome::Written(1));
    assert_eq!(served.status, 200);
    let cached = Outcome::Cached(vec![(
        "blogname".to_string(),
        Value::String(b"Cached".to_vec()),
    )]);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/settings",
        r#"{"title":"x"}"#,
    );
    let (_, served) = on(&fine, &asked, cached);
    assert!(String::from_utf8_lossy(&served.body).contains(r#""title":"Cached""#));
}

/// The page actions of the edit context (7.2): the trash for a user who
/// may delete, the front page ones for a published page that neither is.
#[test]
fn posts_link_their_trash_and_front_page_actions() {
    let links = |changed: Changed, who, target: &str| {
        let (_, status, text) = comes_to(&changed, who, "GET", target, "");
        assert_eq!(status, 200, "{text}");
        text
    };
    let site = changed(Vec::new(), Vec::new());
    let page = links(site, "administrator", "/wp/v2/pages/2&context=edit");
    for rel in [
        "action-trash",
        "action-set-homepage",
        "action-set-posts-page",
    ] {
        assert!(page.contains(&format!("wp:{rel}")), "{rel}");
    }
    let post = links(
        changed(Vec::new(), Vec::new()),
        "administrator",
        "/wp/v2/posts/1&context=edit",
    );
    assert!(post.contains("wp:action-trash") && !post.contains("set-homepage"));
    let front = changed(vec![("page_on_front", b"2")], Vec::new());
    let page = links(front, "administrator", "/wp/v2/pages/2&context=edit");
    assert!(page.contains("wp:action-trash") && !page.contains("set-homepage"));
    let no_trash = Changed {
        trash: false,
        ..changed(Vec::new(), Vec::new())
    };
    let page = links(no_trash, "administrator", "/wp/v2/pages/2&context=edit");
    assert!(!page.contains("wp:action-trash") && page.contains("set-homepage"));
    let as_editor = Changed {
        oracle: oracle("editor", &[]),
        ..changed(Vec::new(), Vec::new())
    };
    let editor = links(as_editor, "editor", "/wp/v2/pages/2&context=edit");
    assert!(editor.contains("wp:action-trash") && !editor.contains("set-homepage"));
}

/// An attachment's `edit_root` and its `edit-root` link (7.2), in the edit
/// context alone: the stored root, 0 for none, itself or a negative one, the
/// link only to a root that is there.
#[test]
fn attachments_name_their_edit_root() {
    let get = |root: Option<&'static [u8]>, target: &str| {
        let meta = root.map_or_else(Vec::new, |root| {
            vec![(9131, "_wp_attachment_edit_root_id", root)]
        });
        let site = Changed {
            oracle: media("administrator"),
            meta,
            ..changed(Vec::new(), Vec::new())
        };
        let (_, status, text) = comes_to(&site, "administrator", "GET", target, "");
        assert_eq!(status, 200, "{text}");
        text
    };
    let edit = "/wp/v2/media/9131&context=edit";
    let rooted = get(Some(b"9149"), edit);
    assert!(rooted.contains(r#""edit_root":9149"#), "{rooted}");
    assert!(
        rooted.contains("wp:edit-root") && rooted.contains(r"media\/9149"),
        "{rooted}"
    );
    // A trashed root is read by those who may read it.
    let trashed = get(Some(b"9136"), edit);
    assert!(trashed.contains(r#""edit_root":9136"#) && trashed.contains(r"media\/9136"));
    // None, itself and a negative one are no chain; a missing root has no link.
    for none in [None, Some(&b"9131"[..]), Some(&b"-4"[..]), Some(&b"x"[..])] {
        let body = get(none, edit);
        assert!(
            body.contains(r#""edit_root":0"#) && !body.contains("edit-root"),
            "{body}"
        );
    }
    let missing = get(Some(b"99999"), edit);
    assert!(missing.contains(r#""edit_root":99999"#) && !missing.contains("edit-root"));
    // A root of a type with no REST route links to the API's root.
    let odd = Post {
        id: 9150,
        post_type: "unrouted".into(),
        ..oracle("", &[]).post(1).unwrap()
    };
    let site = Changed {
        oracle: media("administrator"),
        meta: vec![(9131, "_wp_attachment_edit_root_id", b"9150")],
        ..changed(Vec::new(), vec![odd])
    };
    let (_, status, text) = comes_to(&site, "administrator", "GET", edit, "");
    assert_eq!(status, 200, "{text}");
    assert!(text.contains("wp:edit-root"), "{text}");
    // Only an editor's view has it.
    let view = get(Some(b"9149"), "/wp/v2/media/9131");
    assert!(!view.contains("edit_root") && !view.contains("edit-root"));
    // A private root a reader of the post may not read has no link.
    let site = Changed {
        oracle: media("contributor"),
        meta: vec![(9133, "_wp_attachment_edit_root_id", b"9135")],
        ..changed(Vec::new(), Vec::new())
    };
    let (_, status, text) = comes_to(
        &site,
        "contributor",
        "GET",
        "/wp/v2/media/9133&context=edit",
        "",
    );
    assert_eq!(status, 200, "{text}");
    assert!(
        text.contains(r#""edit_root":9135"#) && !text.contains("edit-root"),
        "{text}"
    );
}

/// A media upload that names a `url` plans only what the answer needs to
/// refuse it (7.2); `generate_sub_sizes` and `convert_format` off plan as any
/// upload, as the block editor sends them.
#[test]
fn an_upload_naming_a_url_is_planned_to_be_refused() {
    let site = changed(Vec::new(), Vec::new());
    let planned = |body: &str| {
        let (plan, _, text) = comes_to(&site, "administrator", "POST", "/wp/v2/media", body);
        let Some(Write::Upload(upload)) = plan else {
            panic!("{body}: {text}");
        };
        *upload
    };
    let url = planned(r#"{"url":"http://example.test/a.png"}"#);
    assert_eq!(
        url,
        Upload {
            url: true,
            ..Upload::default()
        }
    );
    for body in [
        r#"{"url":"","title":"T"}"#,
        r#"{"generate_sub_sizes":false,"convert_format":false,"title":"T"}"#,
        r#"{"title":"T"}"#,
    ] {
        let upload = planned(body);
        assert!(!upload.url, "{body}");
        assert_eq!(upload.title, Some(b"T".to_vec()), "{body}");
    }
}

/// The methods CORS advertises (7.2): the response's own that are method
/// tokens, once each, else the default list.
#[test]
fn cors_methods_are_the_responses_or_the_default() {
    let default = "OPTIONS, GET, POST, PUT, PATCH, DELETE";
    let own = |value: &str| {
        vec![(
            "access-control-allow-methods".to_string(),
            value.to_string(),
        )]
    };
    assert_eq!(cors_methods(&[]), default);
    assert_eq!(cors_methods(&own("")), default);
    assert_eq!(
        cors_methods(&own("GET, PURGE,GET bad:method")),
        "GET, PURGE"
    );
    assert_eq!(cors_methods(&own("bad:method")), default);
}

/// The site of `reference/rest/media.sql` as the administrator sees it,
/// with `meta` and `posts` changed.
fn media_changed(meta: Vec<(u64, &'static str, &'static [u8])>, posts: Vec<Post>) -> Changed {
    Changed {
        oracle: media("administrator"),
        meta,
        posts,
        ..changed(Vec::new(), Vec::new())
    }
}

/// The administrator's edit of attachment `id` with `body`, whose `src` is
/// the file of 9131 unless it has one: its plan, status and answer.
fn edit_of(site: &Changed, id: u64, body: &str) -> (Option<Edit>, u16, String) {
    let src = r#""src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset.jpg""#;
    let body = match body.contains(r#""src""#) {
        true => format!("{{{body}}}"),
        false if body.is_empty() => format!("{{{src}}}"),
        false => format!("{{{src},{body}}}"),
    };
    let target = format!("/wp/v2/media/{id}/edit");
    let (plan, status, text) = comes_to(site, "administrator", "POST", &target, &body);
    let edit = plan.map(|write| match write {
        Write::Edit(edit) => *edit,
        other => panic!("{other:?}"),
    });
    (edit, status, text)
}

/// An edit's modifiers are planned in the order they are given, with the
/// fields it sets and what it reads of the attachment it is made from; the
/// older fields are not read beside them.
#[test]
fn an_edit_plans_its_modifiers_in_order() {
    let site = media_changed(Vec::new(), Vec::new());
    let body = r#""modifiers":[{"type":"crop","args":{"left":10,"top":20,"width":50.5,"height":40}},{"type":"flip","args":{"flip":{"horizontal":true,"vertical":false}}},{"type":"rotate","args":{"angle":-90}},{"type":"flip","args":{"flip":{"horizontal":false,"vertical":true}}}],"title":"T","caption":{"raw":"C"},"description":"D","alt_text":"A","post":2,"rotation":90,"x":1,"y":2,"width":3,"height":4,"flip":{"horizontal":true}"#;
    let (edit, status, text) = edit_of(&site, 9131, body);
    let edit = edit.unwrap_or_else(|| panic!("{status} {text}"));
    let flip = |horizontal, vertical| Modifier::Flip {
        horizontal,
        vertical,
    };
    let crop = Modifier::Crop {
        left: 10.0,
        top: 20.0,
        width: 50.5,
        height: 40.0,
    };
    let turn = Modifier::Rotate { angle: -90.0 };
    assert_eq!(
        edit.modifiers,
        [crop, flip(true, false), turn, flip(false, true)]
    );
    let some = |text: &str| Some(text.as_bytes().to_vec());
    assert_eq!(
        (&edit.title, &edit.caption, &edit.description),
        (&some("T"), &some("C"), &some("D"))
    );
    assert_eq!((&edit.alt_text, edit.post), (&some("A"), Some(2)));
    // What the edit reads of the attachment: its file, post, alt text,
    // metadata and edit root.
    assert_eq!(
        (edit.id, edit.file.as_str(), edit.root),
        (9131, "2026/10/sunset.jpg", 0)
    );
    assert_eq!((edit.original.id, edit.alt), (9131, b"The sun".to_vec()));
    assert_eq!(
        edit.meta.get_str("file").map(Value::to_php_string),
        Some(b"2026/10/sunset.jpg".to_vec())
    );
    // Only the modifiers, and none of the fields: nothing is set.
    let modifiers = r#""modifiers":[{"type":"rotate","args":{"angle":90}}]"#;
    let (edit, _, _) = edit_of(&site, 9131, modifiers);
    let edit = edit.unwrap();
    assert_eq!(edit.modifiers, [Modifier::Rotate { angle: 90.0 }]);
    assert_eq!(
        (
            edit.title,
            edit.caption,
            edit.description,
            edit.alt_text,
            edit.post
        ),
        (None, None, None, None, None)
    );
    // A chain of edits names the root of the attachment edited.
    let rooted = media_changed(
        vec![(9131, "_wp_attachment_edit_root_id", b"9133")],
        Vec::new(),
    );
    let (edit, _, _) = edit_of(&rooted, 9131, modifiers);
    assert_eq!(edit.unwrap().root, 9133);
    // A negative `post` keeps its sign, as `(int) $request['post']` does in PHP.
    let (edit, status, text) = edit_of(&site, 9131, &format!(r#"{modifiers},"post":-5"#));
    let edit = edit.unwrap_or_else(|| panic!("{status} {text}"));
    assert_eq!(edit.post, Some(-5));
}

/// An unknown or missing modifier `type` is ignored, as PHP's `switch`
/// ignores it, rather than falling into a zeroed crop.
#[test]
fn unknown_edit_modifiers_are_ignored() {
    use crate::posts::write::new_modifiers;
    let raw = concat!(
        r#"[{"type":"blur","args":{}},"#,
        r#"{"args":{}},"#,
        r#"{"type":"rotate","args":{"angle":90}},"#,
        r#"{"type":"crop","args":{"left":1,"top":2,"width":3,"height":4}}]"#,
    );
    let given = hyscribe_phpser::json_decode(raw.as_bytes()).unwrap();
    assert_eq!(
        new_modifiers(&given),
        [
            Modifier::Rotate { angle: 90.0 },
            Modifier::Crop {
                left: 1.0,
                top: 2.0,
                width: 3.0,
                height: 4.0,
            },
        ]
    );
}

/// The older fields give modifiers in PHP's order, `flip` first and `rotation`
/// next; the `flip` is not validated and its flags are cast as `(bool)`,
/// so a string `"false"` is on and an empty one is off, and a flip whose
/// flags are null or missing is none.
#[test]
fn an_edit_plans_its_older_fields() {
    let site = media_changed(Vec::new(), Vec::new());
    let flip = |horizontal, vertical| {
        vec![Modifier::Flip {
            horizontal,
            vertical,
        }]
    };
    let crop = Modifier::Crop {
        left: 10.0,
        top: 20.0,
        width: 50.0,
        height: 40.0,
    };
    let turn = Modifier::Rotate { angle: 90.0 };
    let plans = |body: &str| edit_of(&site, 9131, body).0.map(|edit| edit.modifiers);
    let all = r#""x":10,"y":20,"width":50,"height":40,"rotation":90,"flip":{"vertical":true}"#;
    let mut expected = flip(false, true);
    expected.extend([turn.clone(), crop.clone()]);
    assert_eq!(plans(all), Some(expected));
    assert_eq!(plans(r#""rotation":90"#), Some(vec![turn]));
    assert_eq!(
        plans(r#""x":10,"y":20,"width":50,"height":40"#),
        Some(vec![crop])
    );
    // A crop of three of its four fields is none.
    for fields in [
        r#""y":20,"width":50,"height":40"#,
        r#""x":10,"width":50,"height":40"#,
        r#""x":10,"y":20,"height":40"#,
        r#""x":10,"y":20,"width":50"#,
    ] {
        assert_eq!(plans(fields), None, "{fields}");
    }
    for (flags, expected) in [
        (r#"{"horizontal":true}"#, flip(true, false)),
        (r#"{"vertical":1}"#, flip(false, true)),
        (r#"{"horizontal":"false"}"#, flip(true, false)),
        (r#"{"horizontal":"0","vertical":""}"#, flip(false, false)),
        (r#"{"horizontal":[],"vertical":0.0}"#, flip(false, false)),
        (r#"{"horizontal":false,"vertical":"no"}"#, flip(false, true)),
        (r#"{"horizontal":null,"vertical":"x"}"#, flip(false, true)),
    ] {
        let body = format!(r#""flip":{flags}"#);
        assert_eq!(plans(&body), Some(expected), "{flags}");
    }
    // Neither flag set, a flip that is not a map, or no flip: no modifier.
    for flip in [
        r#"{"horizontal":null}"#,
        r#"{"other":true}"#,
        r#""horizontal""#,
        "[]",
        "5",
    ] {
        let (edit, status, text) = edit_of(&site, 9131, &format!(r#""flip":{flip}"#));
        assert!(edit.is_none() && status == 400, "{flip}: {text}");
        assert!(text.contains("rest_image_not_edited"), "{flip}: {text}");
    }
    let (_, status, text) = edit_of(&site, 9131, "");
    assert_eq!(status, 400);
    assert!(text.contains("The image was not edited."), "{text}");
}

/// An edit is refused as `edit_media_item()` refuses it: a file that is not
/// the attachment's, one that is no image, a type the editor does not take,
/// and a modifier the schema does not know.
#[test]
fn an_edit_is_refused_as_php_refuses_it() {
    let site = media_changed(Vec::new(), Vec::new());
    let turn = r#""modifiers":[{"type":"rotate","args":{"angle":90}}]"#;
    let refused = |site: &Changed, id: u64, body: &str, status: u16, code: &str| {
        let (edit, got, text) = edit_of(site, id, body);
        assert!(edit.is_none() && got == status, "{body}: {got} {text}");
        assert!(text.contains(code), "{body}: {text}");
    };
    let elsewhere = format!(r#""src":"http://127.0.0.1:8081/wp-content/uploads/none.jpg",{turn}"#);
    refused(&site, 9131, &elsewhere, 404, "rest_unknown_attachment");
    // A PDF is no image, and a post no attachment.
    refused(&site, 9132, turn, 404, "rest_unknown_attachment");
    refused(&site, 1, turn, 404, "rest_post_invalid_id");
    refused(&site, 99999, turn, 404, "rest_post_invalid_id");
    // The sizes' and the original image's files are the attachment's too.
    let size = r#""src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset-300x200.jpg","#;
    let (edit, status, text) = edit_of(&site, 9131, &format!("{size}{turn}"));
    assert!(edit.is_some(), "{status} {text}");
    // A file with no name, and an attachment with no metadata.
    let nameless = media_changed(vec![(9131, "_wp_attached_file", b"")], Vec::new());
    refused(&nameless, 9131, turn, 404, "rest_unknown_attachment");
    let post = site.post(9131).unwrap();
    // 9148 has a file and no metadata.
    refused(&site, 9148, turn, 404, "rest_unknown_attachment");
    // An image the editor does not take.
    let bmp = Post {
        mime_type: "image/bmp".into(),
        ..post
    };
    let other = media_changed(Vec::new(), vec![bmp]);
    refused(&other, 9131, turn, 400, "rest_cannot_edit_file_type");
    // The schema refuses what is not one of the three kinds, and no modifiers.
    let blur = r#""modifiers":[{"type":"blur","args":{}}]"#;
    refused(&site, 9131, blur, 400, "rest_invalid_param");
    refused(&site, 9131, r#""modifiers":[]"#, 400, "rest_invalid_param");
    refused(&site, 9131, r#""rotation":360"#, 400, "rest_invalid_param");
    refused(
        &site,
        9131,
        r#""x":101,"y":0,"width":1,"height":1"#,
        400,
        "rest_invalid_param",
    );
    // A scaled image's edit starts from its original, which the metadata names.
    let scaled = r#""src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/big-scaled.jpg","#;
    let (edit, status, text) = edit_of(&site, 9139, &format!("{scaled}{turn}"));
    assert!(edit.is_some(), "{status} {text}");
    assert_eq!(edit.unwrap().file, "2026/10/big.jpg");
}

/// The serialized metadata of an image: its file, the original it was
/// scaled from, and the files of its sizes.
fn image_meta(file: &str, original: Option<&str>, sizes: &[(&str, &str)]) -> &'static [u8] {
    let text = |text: &str| format!("s:{}:\"{text}\";", text.len());
    let mut body = text("file") + &text(file);
    let mut count = 1;
    if let Some(original) = original {
        body += &(text("original_image") + &text(original));
        count += 1;
    }
    if !sizes.is_empty() {
        let size = |(name, file): &(&str, &str)| {
            format!("{}a:1:{{{}{}}}", text(name), text("file"), text(file))
        };
        let inner: String = sizes.iter().map(size).collect();
        body += &format!("{}a:{}:{{{inner}}}", text("sizes"), sizes.len());
        count += 1;
    }
    let serialized = format!("a:{count}:{{{body}}}");
    Box::leak(serialized.into_bytes().into_boxed_slice())
}

/// The file an edit starts from is found in the metadata as PHP finds it:
/// by the original image, or a size in the file's own folder or with none,
/// and not by a file name too short to be one; an original outside the
/// uploads is not ported.
#[test]
fn an_edit_finds_its_file_in_the_metadata() {
    use crate::posts::write::src_matches;
    let matches = |meta: &'static [u8], src: &str| {
        let meta = hyscribe_phpser::unserialize(meta).unwrap();
        src_matches(src.as_bytes(), &meta)
    };
    let scaled = image_meta("2026/10/x-scaled.jpg", Some("x.jpg"), &[]);
    assert!(matches(scaled, "http://a.test/2026/10/x.jpg"));
    assert!(!matches(scaled, "http://a.test/2026/11/x.jpg"));
    let flat = image_meta("plain.jpg", None, &[("thumbnail", "plain-150x150.jpg")]);
    assert!(matches(flat, "http://a.test/plain-150x150.jpg?v=1"));
    assert!(!matches(flat, "http://a.test/other.jpg"));
    let short = image_meta("a.jp", None, &[]);
    assert!(!matches(short, "http://a.test/a.jp"));
    let turn = r#""modifiers":[{"type":"rotate","args":{"angle":90}}]"#;
    let on =
        |path: &str| format!(r#""src":"http://127.0.0.1:8081/wp-content/uploads/{path}",{turn}"#);
    // An original that leaves the uploads folder is not ported.
    let outside = media_changed(
        vec![(9139, "_wp_attached_file", b"/x/big-scaled.jpg")],
        Vec::new(),
    );
    let (edit, status, _) = edit_of(&outside, 9139, &on("2026/10/big-scaled.jpg"));
    assert!(edit.is_none() && status == 501);
}

/// A title, caption or description of an edit that is not text is not
/// ported, and the request's own context answers it.
#[test]
fn an_edit_stops_at_text_it_cannot_read() {
    let site = media_changed(Vec::new(), Vec::new());
    for body in [
        r#""rotation":90,"title":{"raw":5}"#,
        r#""rotation":90,"title":"x","caption":{"raw":5}"#,
        r#""rotation":90,"title":"x","caption":"y","description":{"raw":5}"#,
    ] {
        let (edit, status, text) = edit_of(&site, 9131, body);
        assert!(edit.is_none() && status == 501, "{body}: {status} {text}");
    }
    let src = r#""src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset.jpg""#;
    let body = format!(r#"{{{src},"rotation":90}}"#);
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/media/9131/edit&context=edit",
        &body,
    );
    let (plan, served) = on(&media("administrator"), &asked, Outcome::Written(9133));
    assert!(plan.is_some());
    assert!(
        text_of(&served).contains(r#""raw""#),
        "{}",
        text_of(&served)
    );
    // Without one it answers in `view`, which holds no `raw`.
    let asked = Asked::new("administrator", "POST", "/wp/v2/media/9131/edit", &body);
    let (plan, served) = on(&media("administrator"), &asked, Outcome::Written(9133));
    assert!(plan.is_some());
    assert!(
        !text_of(&served).contains(r#""raw""#),
        "{}",
        text_of(&served)
    );
}

/// An edit of more modifiers than the image pool is asked to work is
/// refused as a `maxItems` is, before its file is read.
#[test]
fn an_edit_with_too_many_modifiers_is_refused() {
    let site = media_changed(Vec::new(), Vec::new());
    let flips = |count: usize| {
        let flip = r#"{"type":"flip","args":{"flip":{"horizontal":true,"vertical":false}}}"#;
        format!(r#""modifiers":[{}]"#, vec![flip; count].join(","))
    };
    let max = hyscribe_image::modifiers::MAX_MODIFIERS;
    let (edit, status, text) = edit_of(&site, 9131, &flips(max));
    assert!(edit.is_some(), "{status} {text}");
    let (edit, status, text) = edit_of(&site, 9131, &flips(max + 1));
    assert!(edit.is_none() && status == 400, "{status} {text}");
    assert!(text.contains("rest_invalid_param"), "{text}");
    assert!(text.contains("rest_too_many_items"), "{text}");
    assert!(
        text.contains("modifiers must contain at most 32 items."),
        "{text}"
    );
}

/// Who may edit: those who may upload.
#[test]
fn an_edit_asks_for_upload_rights() {
    let turn = r#"{"src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset.jpg","modifiers":[{"type":"rotate","args":{"angle":90}}]}"#;
    let ask = |who: &'static str| {
        let site = Changed {
            oracle: media(who),
            ..changed(Vec::new(), Vec::new())
        };
        let (plan, status, text) = comes_to(&site, who, "POST", "/wp/v2/media/9131/edit", turn);
        (plan.is_some(), status, text)
    };
    let (planned, _, _) = ask("administrator");
    assert!(planned);
    // A contributor may not upload, a visitor is not asked.
    let (planned, status, text) = ask("contributor");
    assert!(!planned && status == 403, "{text}");
    assert!(text.contains("rest_cannot_edit_image"), "{text}");
    let (planned, status, text) = ask("");
    assert!(!planned && status == 401, "{text}");
    assert!(text.contains("rest_cannot_edit_image"), "{text}");
}

/// An edit answers `201` with the new attachment's `Location`, in the
/// request's own context, or the insert's refusal as the attachments
/// controller gives it.
#[test]
fn an_edit_answers_with_the_new_attachment() {
    let src = r#""src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset.jpg""#;
    let body = format!(r#"{{{src},"modifiers":[{{"type":"rotate","args":{{"angle":90}}}}]}}"#);
    let asked = Asked::new("administrator", "POST", "/wp/v2/media/9131/edit", &body);
    let site = media("administrator");
    let (plan, served) = on(&site, &asked, Outcome::Written(9133));
    assert!(plan.is_some());
    assert_eq!(served.status, 201, "{}", text_of(&served));
    let location = served.headers.iter().find(|(name, _)| name == "Location");
    assert!(location.is_some_and(|(_, url)| url.ends_with("/wp/v2/media/9133")));
    // The view context: no raw fields.
    assert!(
        !text_of(&served).contains(r#""raw""#),
        "{}",
        text_of(&served)
    );
    let invalid = Outcome::InvalidText("wpdb's".into());
    let (_, served) = on(&site, &asked, invalid);
    assert_eq!(served.status, 400);
    assert!(text_of(&served).contains("Could not insert attachment into the database."));
    let failed = Outcome::Failed("image_save_error", "Image Editor Save Failed".into(), 500);
    let (_, served) = on(&site, &asked, failed);
    assert_eq!(served.status, 500);
    assert!(text_of(&served).contains("image_save_error"));
}

/// A username `illegal_user_logins` lists is refused as
/// `check_username()` refuses it, in any case; the filter is asked with an
/// empty list, and a username it does not list is planned.
#[test]
fn a_listed_username_is_refused() {
    let body =
        |name: &str| format!(r#"{{"username":"{name}","email":"b@example.test","password":"pw"}}"#);
    let list = Value::Array(vec![(Key::Int(0), Value::String(b"blocked".to_vec()))]);
    let run = |name: &str| {
        let asked = Asked::new("administrator", "POST", "/wp/v2/users", &body(name));
        on(&oracle("administrator", &[]), &asked, Outcome::Written(9))
    };
    let answers = [("illegal_user_logins", list)];
    let ((plan, served), fired) = hyscribe_testkit::hooks::recorded(&answers, || run("Blocked"));
    let text = String::from_utf8_lossy(&served.body).into_owned();
    assert!(plan.is_none() && served.status == 400, "{text}");
    assert!(
        text.contains("Sorry, that username is not allowed."),
        "{text}"
    );
    assert!(text.contains("username"), "{text}");
    let asked = fired
        .iter()
        .find(|(hook, ..)| hook == "illegal_user_logins");
    assert_eq!(asked.map(|asked| &asked.1), Some(&Value::Array(vec![])));
    let ((plan, served), _) = hyscribe_testkit::hooks::recorded(&answers, || run("allowed"));
    assert!(plan.is_some() && served.status == 201);
}

/// A write `wp_insert_user()` refuses for a listed login answers its
/// `invalid_username` as PHP's error reads.
#[test]
fn a_login_refused_at_the_write_reads_as_php_s() {
    let asked = Asked::new(
        "administrator",
        "POST",
        "/wp/v2/users",
        r#"{"username":"fine","email":"b@example.test","password":"pw"}"#,
    );
    let outcome = Outcome::Refused("invalid_username");
    let (_, served) = on(&oracle("administrator", &[]), &asked, outcome);
    let text = String::from_utf8_lossy(&served.body).into_owned();
    assert!(text.contains(r#""code":"invalid_username""#), "{text}");
    assert!(
        text.contains("Sorry, that username is not allowed."),
        "{text}"
    );
}

/// A username with characters `validate_username()` refuses, an empty one
/// and `0` are refused with the message PHP gives, before any list of
/// illegal logins is asked.
#[test]
fn an_invalid_username_is_refused() {
    let message = "This username is invalid because it uses illegal characters. Please enter a valid username.";
    for name in ["bad<name>", "0", ""] {
        let body = format!(r#"{{"username":"{name}","email":"b@example.test","password":"pw"}}"#);
        let asked = Asked::new("administrator", "POST", "/wp/v2/users", &body);
        let (answer, fired) = hyscribe_testkit::hooks::recorded(&[], || {
            on(&oracle("administrator", &[]), &asked, Outcome::Written(9))
        });
        let (plan, served) = answer;
        let text = String::from_utf8_lossy(&served.body).into_owned();
        assert!(plan.is_none() && served.status == 400, "{name}: {text}");
        assert!(text.contains(message), "{name}: {text}");
        assert!(
            text.contains("rest_user_invalid_username"),
            "{name}: {text}"
        );
        assert!(
            fired.iter().all(|(hook, ..)| hook != "illegal_user_logins"),
            "{name}"
        );
    }
}

/// A hook that answers or refuses a request in PHP refuses every one of them
/// while an extension is on it, as the host gives it no request: reads,
/// writes and batches, and nothing is planned.
#[test]
fn a_request_no_check_can_run_over_is_refused() {
    let site = oracle("administrator", &[]);
    let batch = r#"{"requests":[{"path":"/wp/v2/posts","body":{"title":"x"}}]}"#;
    let requests = [
        ("GET", "/wp/v2/posts", ""),
        ("POST", "/wp/v2/posts", r#"{"title":"x"}"#),
        ("POST", "/batch/v1", batch),
    ];
    for (method, target, body) in requests {
        let asked = Asked::new("administrator", method, target, body);
        let sent = |hook: &str| {
            let checks = hyscribe_testkit::hooks::unrun(&[hook], None);
            hyscribe_model::hooks::scoped(&checks, || on(&site, &asked, Outcome::Written(1)))
        };
        for hook in [
            "rest_authentication_errors",
            "rest_endpoints",
            "rest_pre_dispatch",
            "rest_request_before_callbacks",
            "rest_dispatch_request",
        ] {
            let (plan, served) = sent(hook);
            assert!(plan.is_none(), "{hook} {target}");
            assert_eq!(served.status, 403, "{hook} {target}");
            assert!(text_of(&served).contains(r#""code":"rest_forbidden""#));
        }
        assert_ne!(sent("rest_post_dispatch").1.status, 403, "{target}");
    }
}

/// A save whose `rest_pre_insert_{$name}` cannot run is refused and plans
/// nothing.
#[test]
fn a_save_that_was_not_checked_plans_nothing() {
    let template = "/wp/v2/templates/twentytwentyfive//single";
    let user = r#"{"username":"new","email":"new@example.test","password":"x"}"#;
    let refused = |site: &dyn Site, hook: &str, target: &str, body: &str| {
        let sent = |hook: &str| {
            let asked = Asked::new("administrator", "POST", target, body);
            let checks = hyscribe_testkit::hooks::unrun(&[hook], None);
            hyscribe_model::hooks::scoped(&checks, || on(site, &asked, Outcome::Written(1)))
        };
        let (plan, served) = sent(hook);
        assert!(plan.is_none(), "{hook} {target}");
        assert_eq!(served.status, 403, "{hook} {target}: {}", text_of(&served));
        assert!(text_of(&served).contains(r#""code":"rest_forbidden""#));
        assert!(sent("rest_pre_insert_other").0.is_some(), "{hook} {target}");
    };
    let site = oracle("administrator", &[]);
    for (name, target, body) in [
        ("post", "/wp/v2/posts", r#"{"title":"x"}"#),
        ("page", "/wp/v2/pages", r#"{"title":"x"}"#),
        ("attachment", "/wp/v2/media", r#"{"title":"x"}"#),
        ("category", "/wp/v2/categories", r#"{"name":"New"}"#),
        ("post_tag", "/wp/v2/tags", r#"{"name":"New"}"#),
        ("user", "/wp/v2/users", user),
        ("wp_template", template, r#"{"content":"Plain"}"#),
    ] {
        refused(&site, &format!("rest_pre_insert_{name}"), target, body);
    }
    let me = format!("/wp/v2/users/{}", super::role("administrator").1);
    refused(
        &site,
        "rest_pre_insert_user",
        &me,
        r#"{"first_name":"New"}"#,
    );
    let turn = r#"{"src":"http://127.0.0.1:8081/wp-content/uploads/2026/10/sunset.jpg","modifiers":[{"type":"rotate","args":{"angle":90}}]}"#;
    let edited = "/wp/v2/media/9131/edit";
    let media = media("administrator");
    refused(&media, "rest_pre_insert_attachment", edited, turn);
    let noted = noted();
    let comment = r#"{"post":1,"content":"New"}"#;
    for hook in ["rest_pre_insert_comment", "rest_preprocess_comment"] {
        refused(&noted, hook, "/wp/v2/comments", comment);
    }
    let changed = "/wp/v2/comments/5001";
    refused(
        &noted,
        "rest_preprocess_comment",
        changed,
        r#"{"content":"Changed"}"#,
    );
}

/// A media update and an edit attach a file to a post the user may edit, or
/// leave it where it is; a missing post is refused as one that is not theirs.
#[test]
fn a_file_moves_to_a_post_the_user_may_edit() {
    // The author's image 9135, under the administrator's post.
    let stored = media("administrator").post(9135).unwrap();
    let site = |role| Changed {
        oracle: media(role),
        posts: vec![Post {
            parent: 1,
            ..stored.clone()
        }],
        ..changed(Vec::new(), Vec::new())
    };
    let sent = |who, to: &str, post: i64| {
        let src = "http://127.0.0.1:8081/wp-content/uploads/2026/10/private.png";
        let turn = r#"[{"type":"rotate","args":{"angle":90}}]"#;
        let body = format!(r#"{{"src":"{src}","modifiers":{turn},"post":{post}}}"#);
        let target = format!("/wp/v2/media/9135{to}");
        comes_to(&site(who), who, "POST", &target, &body)
    };
    for to in ["", "/edit"] {
        // Another's page, draft and revision, and a post there is not.
        for post in [2, 9102, 9111, 99_998] {
            let (plan, status, text) = sent("author", to, post);
            assert!(plan.is_none() && status == 403, "{to} {post}: {text}");
            assert!(text.contains(r#""code":"rest_cannot_edit""#), "{text}");
        }
        for (who, posts) in [("author", [0, 1, 9101]), ("editor", [2, 9101, 9102])] {
            for post in posts {
                let (plan, status, text) = sent(who, to, post);
                assert!(plan.is_some(), "{who} {to} {post}: {status} {text}");
            }
        }
    }
}

/// A page goes under one the user may read, or stays where it is; another
/// is answered as a missing one.
#[test]
fn a_page_moves_under_one_the_user_may_read() {
    let page = media("administrator").post(2).unwrap();
    let sent = |who, stored, parent: u64| {
        let site = Changed {
            oracle: media(who),
            posts: vec![Post {
                parent: stored,
                ..page.clone()
            }],
            ..changed(Vec::new(), Vec::new())
        };
        let body = format!(r#"{{"parent":{parent}}}"#);
        comes_to(&site, who, "POST", "/wp/v2/pages/2", &body)
    };
    // Page 3, the privacy policy's draft, is the administrator's alone.
    let missing = sent("editor", 0, 99_998);
    assert_eq!((missing.0.is_none(), missing.1), (true, 400));
    assert_eq!(sent("editor", 0, 3), missing);
    assert!(sent("editor", 3, 3).0.is_some());
    assert!(sent("editor", 0, 9102).0.is_some());
    assert!(sent("administrator", 0, 3).0.is_some());
}
