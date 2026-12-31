// SPDX-License-Identifier: AGPL-3.0-or-later

//! The REST API answers any route, query, method, headers and body without
//! panicking: route matching, the JSON and form bodies, `_fields`,
//! `_jsonp`, `_envelope`, the arguments' schemas, the routes, a batch's
//! nested requests, the writes' plans and answers and an extension's routes
//! (their regex, arguments and answers) all take input from
//! the request, and
//! the site's one template, template part and global styles post, its one
//! comment and its one user have the input's content.

#![no_main]

use std::sync::OnceLock;

use hyscribe_model::hooks::Unrun;
use hyscribe_model::{Comment, CommentQuery, CommentRow, Post, PostQuery, Term, TermQuery, User, UserQuery};
use hyscribe_phpser::{Key, Value, parse_str};
use hyscribe_render::theme::{Theme, twentytwentyfive};
use hyscribe_rest::{Answer, Outcome, Request, Site, answer, written};
use libfuzzer_sys::fuzz_target;

/// A site whose posts have the fuzzed content.
struct Fuzzed<'a> {
    content: &'a [u8],
}

/// An extension's routes (ADR 0022): one of a fuzzed regex and arguments
/// beside a fixed one, each callback answering the fuzzed content as JSON.
impl hyscribe_rest::Plugins for Fuzzed<'_> {
    fn routes(&self) -> Vec<hyscribe_rest::PluginRoute> {
        let text = String::from_utf8_lossy(self.content);
        let (route, args) = text.split_once('\n').unwrap_or((&text, "{}"));
        let made = |route: String, args: &str| hyscribe_rest::PluginRoute {
            place: (0, 0),
            namespace: "ext/v1".into(),
            route,
            methods: vec!["GET".into(), "POST".into()],
            permission: 1,
            callback: 2,
            allow_batch: true,
            args: hyscribe_phpser::json_decode(args.as_bytes()).unwrap_or_default(),
            headers: vec!["Nonce".into()],
            nonce: Some("ext_store".into()),
            schema: Some(r#"{"title":"x"}"#.into()),
        };
        let fixed = r#"{"a":{"type":"integer","required":true},"b":{"validate_callback":3,"sanitize_callback":4}}"#;
        vec![made(format!("/ext/v1/{route}"), args), made("/ext/v1/x".into(), fixed)]
    }
    fn call(&self, _: &hyscribe_rest::PluginRoute, callback: u32, _: &[Value], _: u64, _: Option<bool>) -> Result<Option<Value>, Unrun> {
        let answer = hyscribe_phpser::json_decode(self.content);
        match callback {
            _ if self.content.len() % 7 == 6 => Err(Unrun),
            1 => Ok(Some(Value::Bool(self.content.len() % 3 != 0))),
            _ => Ok(answer),
        }
    }
    fn cors(&self, _: &str, core: &[&str]) -> Vec<String> {
        core.iter().map(|name| name.to_string()).collect()
    }
}

impl Site for Fuzzed<'_> {
    fn switched(&self) -> bool {
        self.content.len().is_multiple_of(3)
    }
    fn packaged_themes(&self) -> Vec<hyscribe_rest::PackagedTheme> {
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
    fn widget_form(&self, _: &str, _: (&str, &Value), _: &[u8]) -> Option<String> {
        self.content.len().is_multiple_of(2).then(|| String::from_utf8_lossy(self.content).into())
    }
    fn widget_preview(
        &self,
        _: &hyscribe_render::site::Request,
        (base, instance): (&[u8], Option<&Value>),
    ) -> Option<Vec<u8>> {
        let instance = instance.map(Value::to_php_string).unwrap_or_default();
        self.content.len().is_multiple_of(2).then(|| [base, &instance].concat())
    }
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        Some(b"UTF-8".to_vec())
    }
    fn rest_url(&self, path: &str) -> String {
        format!("http://example.test/index.php?rest_route={path}")
    }
    fn verify_nonce(&self, nonce: &[u8], _: &str) -> bool {
        nonce == b"n"
    }
    fn create_nonce(&self) -> String {
        "n".into()
    }
    fn nonce(&self, action: &str) -> String {
        action.into()
    }
    fn can(&self, user: u64, cap: &str, args: &[Value]) -> bool {
        user % 2 == 1 && (cap.len() + args.len()) % 2 == 0
    }
    fn terms(&self, _: &TermQuery) -> Vec<Term> {
        Vec::new()
    }
    fn count_terms(&self, _: &TermQuery) -> u64 {
        0
    }
    fn term_taxonomy_ids(&self, _: &TermQuery) -> Vec<u64> {
        Vec::new()
    }
    fn term_link(&self, taxonomy: &str, _: &Term) -> String {
        format!("http://example.test/?taxonomy={taxonomy}")
    }
    fn post(&self, id: u64) -> Option<Post> {
        let post_type = ["wp_template", "wp_template_part", "wp_global_styles"];
        let post_type = post_type.get(usize::try_from(id).ok()?.checked_sub(1)?)?;
        Some(Post {
            id,
            author: id % 2,
            content: self.content.to_vec(),
            title: self.content.to_vec(),
            name: self.content.to_vec(),
            status: "publish".into(),
            date: "2026-11-14 10:00:00".into(),
            modified: "2026-11-14 10:00:00".into(),
            post_type: (*post_type).into(),
            ..Post::default()
        })
    }
    fn posts_of_type(&self, post_type: &str) -> Vec<Post> {
        (1..4)
            .filter_map(|id| self.post(id))
            .filter(|post| post.post_type == post_type)
            .collect()
    }
    fn post_terms(&self, post: u64, _: &str) -> Vec<Term> {
        let name = if post == 2 { self.content } else { b"UTF-8" };
        vec![Term {
            name: name.to_vec(),
            ..Term::default()
        }]
    }
    fn post_meta(&self, post: u64, _: &str) -> Option<Vec<u8>> {
        (post == 1).then(|| self.content.to_vec())
    }
    fn latest_revision(&self, post: u64) -> Option<(u64, u64)> {
        post.checked_sub(1).map(|newest| (newest, post))
    }
    fn user(&self, id: u64) -> Option<User> {
        (id == 1).then(|| User {
            id,
            display_name: self.content.to_vec(),
            nicename: self.content.to_vec(),
            ..User::default()
        })
    }
    fn table_prefix(&self) -> String {
        "wp_".into()
    }
    fn comments(&self, _: &CommentQuery) -> Vec<CommentRow> {
        vec![CommentRow {
            comment: Comment {
                id: 1,
                post_id: 1,
                author: self.content.to_vec(),
                content: self.content.to_vec(),
                date: "2026-11-14 10:00:00".into(),
                date_gmt: "2026-11-14 10:00:00".into(),
                ..Comment::default()
            },
            approved: "1".into(),
            ..CommentRow::default()
        }]
    }
    fn listed_comments(&self, query: &CommentQuery) -> Vec<CommentRow> {
        self.comments(query)
    }
    fn count_comments(&self, _: &CommentQuery) -> u64 {
        1
    }
    fn comment_link(&self, comment: &Comment) -> String {
        format!("http://example.test/#comment-{}", comment.id)
    }
    fn users(&self, _: &UserQuery) -> Vec<User> {
        self.user(1).into_iter().collect()
    }
    fn count_users(&self, _: &UserQuery) -> u64 {
        1
    }
    fn user_meta(&self, id: u64, _: &str) -> Option<Vec<u8>> {
        (id == 1).then(|| self.content.to_vec())
    }
    fn user_registered(&self, _: u64) -> String {
        "2026-11-14 10:00:00".into()
    }
    fn allcaps(&self, id: u64) -> Vec<(Key, Value)> {
        vec![(
            Key::from_php_string(b"read".to_vec()),
            Value::Bool(id % 2 == 1),
        )]
    }
    fn author_link(&self, user: &User) -> String {
        format!("http://example.test/?author={}", user.id)
    }
    fn count_user_posts(&self, author: u64, _: &[(String, bool)]) -> u64 {
        u64::from(author == 1)
    }
    fn public_users(&self) -> bool {
        self.content.len() % 2 == 0
    }
    fn wp_hash(&self, data: &[u8]) -> Option<String> {
        (data.len() % 2 == 0).then(|| hyscribe_phpser::md5(data))
    }
    fn embed_secret(&self) -> String {
        "0123456789".into()
    }
    fn plugins(&self) -> Option<&dyn hyscribe_rest::Plugins> {
        Some(self)
    }
    fn reads(&self) -> &dyn hyscribe_render::site::Site {
        self
    }
    fn theme(&self) -> &Theme {
        static THEME: OnceLock<Theme> = OnceLock::new();
        THEME.get_or_init(twentytwentyfive)
    }
}

/// The post routes' reads: one published post, 4, with the fuzzed content.
impl hyscribe_render::site::Site for Fuzzed<'_> {
    fn option(&self, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn home_url(&self) -> Vec<u8> {
        b"http://example.test".to_vec()
    }
    fn post(&self, id: u64) -> Option<Post> {
        (id == 4).then(|| Post {
            id,
            author: 1,
            content: self.content.to_vec(),
            status: "publish".into(),
            post_type: "post".into(),
            ..Post::default()
        })
    }
    fn post_terms(&self, _: u64, _: &str) -> Vec<Term> {
        Vec::new()
    }
    fn post_meta(&self, _: u64, _: &str) -> Option<Vec<u8>> {
        None
    }
    fn query(&self, query: &PostQuery) -> Vec<Post> {
        let found = query.post_types.iter().any(|t| t == "post") && query.offset == 0;
        found.then(|| hyscribe_render::site::Site::post(self, 4)).flatten().into_iter().collect()
    }
}

fuzz_target!(|data: &[u8]| {
    let mut parts = data.split(|&b| b == 0);
    let mut next = || parts.next().unwrap_or_default();
    let (verb, route, query, header, content) = (next(), next(), next(), next(), next());
    let body = next();
    let methods = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"];
    let method = methods[usize::from(verb.first().copied().unwrap_or(0)) % methods.len()];
    let types: [Option<&[u8]>; 5] = [
        None,
        Some(b"application/json"),
        Some(b"application/x-www-form-urlencoded"),
        Some(b"multipart/form-data; boundary=x"),
        Some(b"text/plain"),
    ];
    let content_type = types[usize::from(verb.get(1).copied().unwrap_or(0)) % types.len()];
    let post = match parse_str(body) {
        Value::Array(post) if method == "POST" && content_type == types[2] => post,
        _ => Vec::new(),
    };
    let get = match parse_str(query) {
        Value::Array(get) => get,
        _ => Vec::new(),
    };
    let key = hyscribe_rest::Client::Key(1, b"read".to_vec());
    let request = Request {
        method,
        route,
        uri: query,
        get: &get,
        post: &post,
        cookie_user: u64::from(header.first().copied().unwrap_or(0) % 3),
        origin: header.get(1..).filter(|origin| !origin.is_empty()),
        nonce: header.get(..1),
        own_nonce: header.get(1..2),
        remote_addr: header.get(1..).unwrap_or_default(),
        postpass: header.first().is_some_and(|b| b % 2 == 1).then_some(header),
        user_agent: Some(header),
        method_override: None,
        content_type,
        body,
        host: header.get(1..),
        now: i64::from(header.first().copied().unwrap_or(0)) << 24,
        client: header.first().filter(|b| **b % 4 == 0).map(|_| &key),
    };
    let site = Fuzzed { content };
    // Each write made, a batch's one after the other, the item written is
    // the fuzzed one, or refused.
    let outcomes = [
        Outcome::Written(4),
        Outcome::Refused("rest_cannot_delete"),
        Outcome::Exists(1),
        Outcome::Duplicate(content.to_vec()),
        Outcome::Cached(vec![("blogname".into(), Value::String(content.to_vec()))]),
    ];
    let at = usize::from(verb.get(2).copied().unwrap_or(0)) % outcomes.len();
    let mut answered = answer(&site, &request);
    let served = loop {
        match answered {
            Answer::Served(served) | Answer::Fatal(served) => break served,
            Answer::Write(pending) => {
                answered = written(&site, &request, *pending, outcomes[at].clone());
            }
        }
    };
    assert!((200..600).contains(&served.status));
});
