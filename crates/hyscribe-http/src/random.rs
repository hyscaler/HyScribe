// SPDX-License-Identifier: AGPL-3.0-or-later

//! Random content redirects (`WP::handle_random()` and `query.php`'s
//! `wp_random_content_*()`): a request for the home page or an archive that
//! carries the `random` query var, such as `/random/` or
//! `/random/category/news/`, is sent to a randomly chosen published post of
//! it, or is a 404 when there is none; a search with `random` is sent to the
//! search without it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::IntoResponse;
use hyscribe_db::{Db, DbError};
use hyscribe_model::{OrderBy, Post, PostQuery};
use hyscribe_phpser::{
    Key, Value, add_query_values, is_empty_string, lookup, parse_str, urlencode,
};

use crate::{
    Outcome, Site, author_alone, home_path, login, main_query, not_found, page_by_path, page_path,
    random_enabled, redirect, redirect_by, rewrite,
};

/// The most post IDs a lookup tries at once.
const SAMPLE: u64 = 50;

/// How many times a lookup of other IDs is made before every eligible post
/// is read.
const ATTEMPTS: usize = 3;

/// What `handle_random()` makes of a request: `None` when it is not one
/// for random content and goes on as any other.
pub(crate) async fn request(
    site: &Arc<Site>,
    original: &Uri,
    query: &HashMap<String, String>,
    read: bool,
) -> Result<Option<Outcome>, DbError> {
    // `$_GET['random']`, which may be an array: any value is a request for
    // random content.
    let get = parse_str(original.query().unwrap_or_default().as_bytes());
    let in_get = |name: &str| {
        get.as_array()
            .is_some_and(|args| lookup(args, name).is_some())
    };
    if !(query.contains_key("random") || in_get("random")) || !random_enabled() {
        return Ok(None);
    }
    // PHP's `empty()`.
    let set = |name: &str| {
        query
            .get(name)
            .is_some_and(|value| !is_empty_string(value.as_bytes()))
    };
    // Requests that are not for posts ignore `random`.
    if ["robots", "favicon", "sitemap", "feed", "tb"]
        .iter()
        .any(|name| set(name))
    {
        return Ok(None);
    }
    if query.contains_key("s") {
        return search(site, original, read).await;
    }
    if !read || !is_home_or_archive(site, query, set).await? {
        return Ok(None);
    }
    // Author archives are served only where `AUTHOR_ARCHIVES` allows them,
    // and with no query var of another kind.
    let authors = query.contains_key("author") || query.contains_key("author_name");
    if authors && (!site.author_archives || query.keys().any(|name| !author_alone(name))) {
        return Ok(Some(Outcome::Page(Box::new(not_found(site, false)))));
    }
    let registered = site
        .running
        .as_ref()
        .map(|running| running.request.post_types());
    let types = post_types(registered.unwrap_or_default(), query, &get);
    if types.is_empty() {
        return Ok(unrandomable(site, original).await);
    }
    let (found, _) = main_query(site, query, false).await?;
    let post = select(site, found, &types).await;
    Ok(Some(match post {
        Some(post) => redirect_to(site, &post).await,
        // An empty archive has no post to go to.
        None => Outcome::Page(Box::new(not_found(site, false))),
    }))
}

/// `wp_get_random_content_post_types()`: the post type asked for, if it is
/// one `WP::parse_request()` leaves (only the publicly queryable ones stay),
/// else `post`, and only where it is randomable: the posts of core, no
/// pages or attachments, and an extension's type by its `randomable`
/// argument, which is by default `publicly_queryable` with a `has_archive`.
pub(crate) fn post_types(
    registered: Vec<(String, Value)>,
    query: &HashMap<String, String>,
    get: &Value,
) -> Vec<String> {
    let core = [
        ("post", true, true),
        ("page", false, false),
        ("attachment", true, false),
    ];
    let mut kinds: Vec<(String, bool, bool)> = core
        .iter()
        .map(|&(name, queryable, randomable)| (name.to_string(), queryable, randomable))
        .collect();
    for (name, args) in registered {
        let (queryable, randomable) = kind_of(&args);
        kinds.push((name, queryable, randomable));
    }
    // A list of types is cut down to those that stay, a string is dropped
    // when it does not.
    let mut asked: Vec<String> = match get.as_array().and_then(|args| lookup(args, "post_type")) {
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(|(_, name)| name.as_bytes())
            .map(|name| String::from_utf8_lossy(name).into_owned())
            .collect(),
        _ => query.get("post_type").cloned().into_iter().collect(),
    };
    asked.retain(|name| {
        kinds
            .iter()
            .any(|(kind, queryable, _)| *queryable && kind == name)
    });
    if asked.is_empty() {
        asked.push("post".into());
    }
    kinds
        .into_iter()
        .filter(|(name, _, randomable)| *randomable && asked.contains(name))
        .map(|(name, _, _)| name)
        .collect()
}

/// Whether a post type registered with `args` is publicly queryable and
/// randomable, as `WP_Post_Type::set_props()` decides: `publicly_queryable`
/// is by default `public`, and `randomable` is by default `publicly_queryable`
/// with a `has_archive`.
pub(crate) fn kind_of(args: &Value) -> (bool, bool) {
    let entries = args.as_array().unwrap_or_default();
    let given = |key| lookup(entries, key).filter(|value| **value != Value::Null);
    let truthy = |value: &Value| !value.is_empty();
    let public = given("public").is_some_and(truthy);
    let queryable = given("publicly_queryable").map_or(public, truthy);
    let randomable = given("randomable").map_or(
        queryable && given("has_archive").is_some_and(truthy),
        truthy,
    );
    (queryable, randomable)
}

/// The randomable post types an extension registered, each with the slug of
/// its rule under the random base (`WP_Rewrite::random_rewrite_rules()`):
/// `has_archive` when it is a string, else the rewrite slug, which is the
/// type's name unless given; none for a type with `rewrite` off.
pub(crate) fn rule_types(registered: Vec<(String, Value)>) -> Vec<(String, String)> {
    let mut types = Vec::new();
    for (name, args) in registered {
        if !kind_of(&args).1 {
            continue;
        }
        let entries = args.as_array().unwrap_or_default();
        let text = |value: Option<&Value>| match value {
            Some(Value::String(text)) => Some(String::from_utf8_lossy(text).into_owned()),
            _ => None,
        };
        let rewrite = lookup(entries, "rewrite");
        let slug = match rewrite {
            Some(Value::Bool(false)) => continue,
            Some(Value::Array(given)) => text(lookup(given, "slug")),
            _ => None,
        };
        let slug = text(lookup(entries, "has_archive"))
            .or(slug)
            .unwrap_or_else(|| name.clone());
        types.push((name, slug));
    }
    types
}

/// A request for random content of post types that cannot be: a 404 when
/// a rewrite rule asked for it, as `/random/` does, else the archive as it
/// would be without `random`.
async fn unrandomable(site: &Arc<Site>, original: &Uri) -> Option<Outcome> {
    let parsed = matched(site, original).await;
    let asked = parsed.vars.iter().any(|(name, _)| name == "random");
    asked.then(|| Outcome::Page(Box::new(not_found(site, false))))
}

/// The rule the path of `original` matches, as `WP::parse_request()` finds
/// it: none where the pages it looks up cannot be read, which the request's
/// own reads then fail on.
async fn matched(site: &Arc<Site>, original: &Uri) -> rewrite::Parsed {
    let home = home_path(&site.home);
    let parsed = rewrite::parse_request(site, &site.rewriter, home, original.path()).await;
    parsed.unwrap_or_default()
}

/// `WP_Query::$is_random`'s condition on the kind of request: the blog
/// home or an archive, none of a post, page, attachment or the 404 page.
async fn is_home_or_archive(
    site: &Site,
    query: &HashMap<String, String>,
    set: impl Fn(&str) -> bool,
) -> Result<bool, DbError> {
    let singular = [
        "p",
        "name",
        "attachment",
        "attachment_id",
        "subpost",
        "subpost_id",
    ];
    if singular.iter().any(|name| set(name)) || crate::asks_404(query) {
        return Ok(false);
    }
    // A page is singular, but the page for posts is the blog.
    let Some(posts_page) = site.posts_page() else {
        return Ok(!set("page_id") && !set("pagename"));
    };
    let by_id = query.get("page_id").map_or(0, |id| crate::absint(id));
    if set("page_id") && by_id != posts_page {
        return Ok(false);
    }
    if set("pagename") {
        let parts = page_path(&query["pagename"]);
        let pages = site.db.named_pages(&parts).await?;
        return Ok(page_by_path(&parts, &pages).is_some_and(|page| page.id == posts_page));
    }
    Ok(true)
}

/// The post of the archive `query` makes that a random content request goes
/// to: published, with no password, among those of random post IDs. As
/// `$wpdb` answers a read that fails with no rows, a failing read finds no
/// post, and `MAX(ID)` is 0.
async fn select(site: &Site, query: PostQuery, types: &[String]) -> Option<Post> {
    let max = site.db.max_post_id().await.unwrap_or_default();
    choose(
        &site.db,
        &site.random_pools,
        (query, types),
        max,
        Instant::now(),
    )
    .await
}

/// How long a pool of post IDs is used before another is looked up.
const POOL_FRESH: Duration = Duration::from_secs(600);

/// How long a pool is kept, for a request that finds the lookup of another
/// under way.
const POOL_KEPT: Duration = Duration::from_secs(3600);

/// How long one request holds the lookup of a pool.
const POOL_LOCK: Duration = Duration::from_secs(60);

/// The most post IDs a pool holds.
const POOL: u32 = 1000;

/// The most pools kept, one per archive asked for.
const POOLS: usize = 1000;

/// The most lookups of pools held at once, as many as the pools kept.
const LOCKS: usize = POOLS;

/// A pool of post IDs of an archive, as `wp_random_content_posts_pre_query()`
/// keeps it in its object cache group.
#[derive(Clone, Debug)]
struct Pool {
    ids: Vec<u64>,
    expires: Instant,
    stored: Instant,
}

/// The pools of the archives asked for and the locks of their lookups.
#[derive(Clone, Debug, Default)]
pub(crate) struct Pools {
    pools: Arc<Mutex<HashMap<String, Pool>>>,
    locks: Arc<Mutex<HashMap<String, Instant>>>,
}

impl Pools {
    fn get(&self, key: &str, now: Instant) -> Option<Pool> {
        let pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);
        pools
            .get(key)
            .filter(|pool| now < pool.stored + POOL_KEPT)
            .cloned()
    }

    pub(crate) fn set(&self, key: String, ids: Vec<u64>, (now, fresh): (Instant, Duration)) {
        let mut pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);
        pools.retain(|_, pool| now < pool.stored + POOL_KEPT);
        if pools.len() >= POOLS {
            pools.clear();
        }
        let expires = now + fresh;
        pools.insert(
            key,
            Pool {
                ids,
                expires,
                stored: now,
            },
        );
    }

    /// `wp_cache_add()` of the lock: whether it is this request's.
    pub(crate) fn lock(&self, key: &str, now: Instant) -> bool {
        self.lock_within(key, now, LOCKS)
    }

    /// [`Pools::lock`] with at most `most` locks held at once: past them a
    /// lookup goes on without one, and the locks held and the pools kept
    /// stay as they are.
    pub(crate) fn lock_within(&self, key: &str, now: Instant, most: usize) -> bool {
        let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
        locks.retain(|_, taken| now < *taken + POOL_LOCK);
        // `wp_cache_add()` leaves a lock that is held as it was.
        if locks.contains_key(key) || locks.len() >= most {
            return false;
        }
        locks.insert(key.to_string(), now);
        true
    }

    /// The archives with a pool, for the tests.
    #[cfg(test)]
    pub(crate) fn keys(&self) -> Vec<String> {
        let pools = self.pools.lock().unwrap_or_else(PoisonError::into_inner);
        pools.keys().cloned().collect()
    }

    /// The post IDs of a pool and whether it is fresh at `now`, for the
    /// tests.
    #[cfg(test)]
    pub(crate) fn unlock_for_tests(&self, key: &str) {
        self.unlock(key);
    }

    #[cfg(test)]
    pub(crate) fn pool(&self, key: &str, now: Instant) -> Option<(Vec<u64>, bool)> {
        self.get(key, now)
            .map(|pool| (pool.ids, pool.expires > now))
    }

    fn unlock(&self, key: &str) {
        let mut locks = self.locks.lock().unwrap_or_else(PoisonError::into_inner);
        locks.remove(key);
    }
}

/// `$select_post` of the query: one of `ids` at random that is a published
/// post with no password, of a type a random request goes to.
async fn select_post(db: &Db, ids: &[u64], types: &[String]) -> Option<Post> {
    let mut ids = ids.to_vec();
    // `shuffle()`.
    for at in (1..ids.len()).rev() {
        let last = i64::try_from(at).unwrap_or_default();
        ids.swap(at, usize::try_from(draw(0, last)).unwrap_or_default());
    }
    for id in ids {
        if let Some(post) = db.post(id).await.ok().flatten()
            && post.status == "publish"
            && post.password.is_empty()
            && types.contains(&post.post_type)
        {
            return Some(post);
        }
    }
    None
}

/// `wp_rand()`, which PHP leaves to `mt_rand()` when the kernel's random
/// source fails: here the lower bound.
fn draw(min: i64, max: i64) -> i64 {
    hyscribe_auth::wp_rand(min, max).unwrap_or(min)
}

/// [`select`] over post IDs up to `max`, at the time `now`.
pub(crate) async fn choose(
    db: &Db,
    pools: &Pools,
    (mut query, types): (PostQuery, &[String]),
    max: u64,
    now: Instant,
) -> Option<Post> {
    query.post_types = types.to_vec();
    query.statuses = Vec::new();
    query.has_password = Some(false);
    query.logged_in = false;
    query.sticky = Vec::new();
    query.order = Vec::new();
    query.offset = 0;
    let key = format!("{query:?}");
    // The pool of an earlier request, once it is more than 10 minutes old.
    let mut stale = None;
    if let Some(pool) = pools.get(&key, now) {
        if pool.expires > now {
            // The archive had no eligible posts when the pool was selected.
            if pool.ids.is_empty() {
                return None;
            }
            if let Some(post) = select_post(db, &pool.ids, types).await {
                return Some(post);
            }
        } else {
            stale = Some(pool.ids);
        }
    }
    for _ in 0..ATTEMPTS {
        let ids = sample_ids(max);
        let found = db.posts(&sampled(&query, ids)).await.unwrap_or_default();
        if let Some(post) = pick(found) {
            return Some(post);
        }
    }
    let locked = pools.lock(&key, now);
    if !locked && let Some(stale) = stale {
        if let Some(post) = select_post(db, &stale, types).await {
            return Some(post);
        }
        if stale.is_empty() {
            return None;
        }
    }
    // Eligible posts are sparse among the IDs: a pool of them all.
    query.has_password = None;
    query.order = vec![(OrderBy::Random, false)];
    query.limit = POOL;
    let read = db.posts(&query).await;
    // A pool a failing read left is not kept, as it would be for ten minutes.
    let fresh = POOL_FRESH * u32::from(read.is_ok());
    let pool: Vec<u64> = read
        .unwrap_or_default()
        .iter()
        .map(|post| post.id)
        .collect();
    let post = select_post(db, &pool, types).await;
    pools.set(key.clone(), kept(pool, post.is_some()), (now, fresh));
    if locked {
        pools.unlock(&key);
    }
    post
}

/// The query for one sample of `ids`, among the IDs the archive already
/// limits to, as `post__in` does.
pub(crate) fn sampled(query: &PostQuery, ids: Vec<u64>) -> PostQuery {
    let wanted = match &query.include {
        Some(limit) => ids.into_iter().filter(|id| limit.contains(id)).collect(),
        None => ids,
    };
    PostQuery {
        include: Some(wanted),
        limit: u32::try_from(SAMPLE).unwrap_or(50),
        ..query.clone()
    }
}

/// The IDs a pool keeps: a pool short of the most it holds that has no
/// eligible post is kept empty, as the archive having none.
pub(crate) fn kept(pool: Vec<u64>, found: bool) -> Vec<u64> {
    if !found && pool.len() < usize::try_from(POOL).unwrap_or(1000) {
        Vec::new()
    } else {
        pool
    }
}

/// `wp_get_random_content_sample_ids()`: every post ID up to `max` when
/// there are no more than 50, else 50 distinct IDs from 1 to `max`.
pub(crate) fn sample_ids(max: u64) -> Vec<u64> {
    if max <= SAMPLE {
        return (1..=max.max(1)).collect();
    }
    let mut ids = Vec::new();
    let top = i64::try_from(max).unwrap_or(i64::MAX);
    // Draws met again are made anew, a thousand at most: with 51 IDs and
    // 50 to find, 180 are needed on average.
    for _ in 0..1000 {
        if ids.len() >= usize::try_from(SAMPLE).unwrap_or(50) {
            break;
        }
        let id = u64::try_from(draw(1, top)).unwrap_or(1);
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// One of `posts`, at random.
pub(crate) fn pick(mut posts: Vec<Post>) -> Option<Post> {
    let last = i64::try_from(posts.len().checked_sub(1)?).unwrap_or(0);
    Some(posts.swap_remove(usize::try_from(draw(0, last)).unwrap_or(0)))
}

/// `wp_random_content_redirect()`: `get_permalink()` of the post, sent with
/// `nocache_headers()` and `X-Robots-Tag: noindex, follow`, as a 302.
async fn redirect_to(site: &Arc<Site>, post: &Post) -> Outcome {
    let location = site.permalink(post).await;
    let location = redirect::wp_sanitize_redirect(location.as_bytes());
    let mut response = StatusCode::FOUND.into_response();
    let headers = response.headers_mut();
    // Every value is ASCII text, so none is the empty stand-in.
    let value = |text: &str| HeaderValue::from_str(text).unwrap_or(HeaderValue::from_static(""));
    for (name, text) in login::nocache() {
        headers.insert(name, value(&text));
    }
    headers.insert("x-robots-tag", HeaderValue::from_static("noindex, follow"));
    let to = HeaderValue::from_bytes(&location).unwrap_or(HeaderValue::from_static("/"));
    headers.insert(header::LOCATION, to);
    let (name, text) = redirect_by();
    headers.insert(name, value(&text));
    Outcome::Answered(response)
}

/// `WP::redirect_random_search()`: the search without `random`, as a 301,
/// when that is somewhere else than the request.
async fn search(site: &Arc<Site>, original: &Uri, read: bool) -> Result<Option<Outcome>, DbError> {
    if !read {
        return Ok(None);
    }
    let links = site.permalinks();
    let parsed = matched(site, original).await;
    let mut requested = String::new();
    // `$this->request` is only set where there are rewrite rules.
    let request = if site.rewriter.is_empty() {
        ""
    } else {
        &parsed.request
    };
    if !request.is_empty() {
        // Bytes a redirect cannot carry are encoded, not decoded first.
        let mut path = String::new();
        for byte in request.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~+%/".contains(&byte) {
                path.push(char::from(byte));
            } else {
                path.push_str(&format!("%{byte:02X}"));
            }
        }
        requested = links.trailing(&path);
        // PATHINFO permalinks are prefixed by the index file, which the
        // request leaves out.
        requested = format!("{}{requested}", links.root());
    }
    let get = parse_str(original.query().unwrap_or_default().as_bytes());
    let mut args = get.as_array().map(<[_]>::to_vec).unwrap_or_default();
    let mut path = requested.clone();
    if parsed.vars.iter().any(|(name, _)| name == "random") {
        // The path asks for random content, so it cannot be kept: what it
        // was rewritten to takes its place, the request's own query vars
        // first (`array_merge( $_GET, $this->query_vars )`).
        path = String::new();
        for (name, value) in &parsed.vars {
            let key = Key::from_php_string(name.clone().into_bytes());
            if rewrite::PUBLIC_QUERY_VARS.contains(&name.as_str())
                && !args.iter().any(|(seen, _)| *seen == key)
            {
                args.push((key, Value::String(value.clone())));
            }
        }
    }
    args.retain(|(name, _)| *name != Key::from_php_string(b"random".to_vec()));
    let home = |path: &str| format!("{}/{path}", site.home);
    let location = add_query_values(&encoded(&args), home(&path).as_bytes());
    let given = add_query_values(
        &encoded(get.as_array().unwrap_or_default()),
        home(&requested).as_bytes(),
    );
    // Nothing to remove: the request would be sent to itself.
    if given == location {
        return Ok(None);
    }
    // A place off the site is none to send to.
    let sent = redirect::wp_safe_redirect(site, &location, "");
    let sendable = !sent.is_empty();
    let response = (
        StatusCode::MOVED_PERMANENTLY,
        [(header::LOCATION, sent), redirect_by()],
    );
    Ok(sendable.then_some(Outcome::Answered(response.into_response())))
}

/// `urlencode_query_args()`: the names and values URL-encoded, the arrays
/// through. A parsed query holds only text and arrays.
fn encoded(args: &[(Key, Value)]) -> Vec<(Key, Value)> {
    args.iter()
        .map(|(name, value)| {
            let key = Key::from_php_string(urlencode(&name.to_php_string()));
            let value = match value {
                Value::Array(items) => Value::Array(encoded(items)),
                other => Value::String(urlencode(&other.to_php_string())),
            };
            (key, value)
        })
        .collect()
}
