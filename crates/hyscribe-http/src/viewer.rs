// SPDX-License-Identifier: AGPL-3.0-or-later

//! The logged in user of a front end request, and what `WP_Query` shows
//! them: unpublished posts on their own (`get_posts()`'s check of a
//! singular query's post), previews, and the private posts lists add.
//! Without a valid cookie a request is a visitor's.

use std::sync::Arc;

use axum::http::{HeaderMap, HeaderValue, header};
use hyscribe_admin::assets::Urls;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_auth::caps::{User as Capabilities, post_status_flags};
use hyscribe_db::DbError;
use hyscribe_model::{Post, PostQuery};
use hyscribe_phpser::Value;
use hyscribe_render::site::LoggedIn;
use tokio::runtime::Handle;

use crate::login::{LoginReads, cookies};
use crate::{Site, now};

/// Core's post types the front end lists, whose private posts a user may
/// read; those of the request's extensions are listed as well.
const LISTED: [&str; 3] = ["post", "page", "attachment"];

/// The statuses registered `protected`: a user who may edit such a post
/// previews it.
const PROTECTED: [&str; 3] = ["draft", "pending", "future"];

/// A logged in user and their capabilities.
#[derive(Clone)]
pub(crate) struct Viewer {
    /// What the render and the queries see of them.
    pub(crate) seen: hyscribe_model::Viewer,
    caps: Capabilities,
    /// Their session token, which their nonces take.
    pub(crate) token: Vec<u8>,
    /// `is_admin_bar_showing()` on a page: their "Show Toolbar when viewing
    /// site", through the `show_admin_bar` filter.
    pub(crate) toolbar: bool,
    /// The request's `User-Agent` and `Sec-CH-UA-Mobile`, which the toolbar
    /// reads.
    pub(crate) browser: (Vec<u8>, Option<Vec<u8>>),
}

/// `wp_get_current_user()` on the front end, `None` for a visitor or a
/// cookie that does not verify.
pub(crate) async fn current(
    site: &Arc<Site>,
    headers: &HeaderMap,
    post: bool,
) -> Option<Arc<Viewer>> {
    let values = headers.get_all(header::COOKIE).iter();
    let jar = cookies(values.map(HeaderValue::as_bytes));
    if jar.is_empty() {
        return None;
    }
    let header = |name| {
        headers
            .get(name)
            .map(|v: &HeaderValue| v.as_bytes().to_vec())
    };
    let browser = (
        header(header::USER_AGENT.as_str()).unwrap_or_default(),
        header("sec-ch-ua-mobile"),
    );
    let user = move |reads: &LoginReads<'_>| reads.current_user(&jar, post);
    load(site, user, browser).await
}

/// The user `id` as the front end sees them.
#[cfg(test)]
pub(crate) async fn of_user(site: &Arc<Site>, id: u64) -> Option<Arc<Viewer>> {
    load(site, move |_| Some((id, Vec::new())), (Vec::new(), None)).await
}

/// The user `user` finds and their session token, with their
/// capabilities; `None` when it finds none or a read fails, which is
/// logged.
async fn load(
    site: &Arc<Site>,
    user: impl FnOnce(&LoginReads<'_>) -> Option<(u64, Vec<u8>)> + Send + 'static,
    browser: (Vec<u8>, Option<Vec<u8>>),
) -> Option<Arc<Viewer>> {
    let site = Arc::clone(site);
    let (now, handle) = (now(), Handle::current());
    let found = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
        let reads = LoginReads::new(&site, handle, now);
        let viewer = user(&reads).map(|(id, token)| {
            let mut viewer = Viewer::read(&reads, id, token);
            // _get_admin_bar_pref(): shown unless the user turned it off.
            let pref = reads.user_option(id, "show_admin_bar_front");
            let shown = pref.is_none_or(|pref| pref == b"true");
            let toolbar = hyscribe_model::hooks::apply_filters("show_admin_bar", shown, &[]);
            // A switched person's way back is on it.
            let toolbar = toolbar || reads.switched_at(id, &viewer.token).is_some();
            (viewer.toolbar, viewer.browser) = (toolbar, browser);
            Arc::new(viewer)
        });
        // A read that failed leaves the request a visitor's, as PHP's failed
        // query finds no user; the error is logged.
        match reads.reads.finish() {
            Ok(()) => viewer,
            Err(error) => {
                eprintln!("database error reading the logged in user: {error}");
                None
            }
        }
    }))
    .await;
    found.ok().flatten()
}

impl Viewer {
    /// The user `id` of `reads`, whose session token is `token`, without a
    /// toolbar, as the REST API and the admin render for them.
    pub(crate) fn read(reads: &LoginReads<'_>, id: u64, token: Vec<u8>) -> Viewer {
        let caps = Capabilities::load(reads, reads.site.db.prefix(), id);
        let own = hyscribe_model::hooks::post_types();
        let kinds: Vec<String> = LISTED
            .map(String::from)
            .into_iter()
            .chain(own.into_iter().map(|(name, _)| name))
            .collect();
        let granted = |cap: &str| -> Vec<String> {
            kinds
                .iter()
                .filter(|kind| {
                    let cap = caps.type_cap(kind, cap);
                    caps.has_cap(reads, &cap.unwrap_or_default(), &[])
                })
                .cloned()
                .collect()
        };
        Viewer {
            seen: hyscribe_model::Viewer {
                user: id,
                read: caps.has_cap(reads, "read", &[]),
                read_private: granted("read_private_posts"),
                edit_others: granted("edit_others_posts"),
                ..hyscribe_model::Viewer::default()
            },
            caps,
            token,
            toolbar: false,
            browser: (Vec::new(), None),
        }
    }

    /// `current_user_can( $cap, $id )` on a blocking thread, false when a
    /// read fails.
    pub(crate) fn can_now(&self, site: &Site, handle: Handle, cap: &str, id: u64) -> bool {
        let reads = LoginReads::new(site, handle, now());
        let id = Value::Int(i64::try_from(id).unwrap_or(i64::MAX));
        let can = self.caps.has_cap(&reads, cap, &[id]);
        can && reads.reads.finish().is_ok()
    }

    /// What `comment_form()` shows them, by their `name`, on a page whose
    /// global post is `post_id`, now; the error of a read that failed.
    pub(crate) fn logged_in(
        &self,
        site: &Site,
        handle: Handle,
        name: Vec<u8>,
        post_id: u64,
    ) -> Result<LoggedIn, DbError> {
        let mut reads = LoginReads::new(site, handle, now());
        reads.act_as(self.seen.user, self.token.clone());
        let nonce = |action: &str| LoginSite::nonce(&reads, action);
        let unfiltered = self.caps.has_cap(&reads, "unfiltered_html", &[]);
        let unfiltered = unfiltered.then(|| nonce(&format!("unfiltered-html-comment_{post_id}")));
        let logged_in = LoggedIn {
            name,
            profile: Urls::admin_url(&reads, "profile.php").into_bytes(),
            login: LoginSite::login_url(&reads, "").into_bytes(),
            logout_nonce: nonce("log-out"),
            admin: Urls::admin_url(&reads, "").into_bytes(),
            read: self.caps.has_cap(&reads, "read", &[]),
            unfiltered_html: unfiltered,
        };
        reads.reads.finish().map(|()| logged_in)
    }

    /// [`Viewer::can_now`] from the runtime.
    async fn can(self: &Arc<Self>, site: &Arc<Site>, cap: &'static str, id: u64) -> bool {
        let (site, viewer, handle) = (Arc::clone(site), Arc::clone(self), Handle::current());
        let checked = tokio::task::spawn_blocking(hyscribe_model::hooks::carry(move || {
            viewer.can_now(&site, handle, cap, id)
        }))
        .await;
        checked.unwrap_or(false)
    }
}

/// What `get_posts()` makes of the one post a singular query found.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Seen {
    /// Left out: the query finds nothing.
    Hidden,
    Shown,
    /// Shown as `is_preview()`.
    Preview,
}

/// `get_posts()`'s check of a singular query's `post`: a public status
/// passes; a visitor sees nothing else; a protected one (a draft, pending
/// or scheduled post) is previewed by who may edit it, a private one shown
/// to who may read it, another registered one never, and an unregistered
/// one shown to who may edit it. A status an extension registered is
/// shown to nobody, whatever it says of itself.
pub(crate) async fn seen(site: &Arc<Site>, viewer: Option<&Arc<Viewer>>, post: &Post) -> Seen {
    let extended = site
        .running
        .as_ref()
        .is_some_and(|running| running.request.post_status_registered(&post.status));
    if extended {
        return Seen::Hidden;
    }
    let flags = post_status_flags(&post.status);
    if flags.is_some_and(|(public, _)| public) {
        return Seen::Shown;
    }
    let Some(viewer) = viewer else {
        return Seen::Hidden;
    };
    let can = |cap| viewer.can(site, cap, post.id);
    let (cap, granted) = match flags {
        _ if PROTECTED.contains(&post.status.as_str()) => ("edit_post", Seen::Preview),
        Some((_, true)) => ("read_post", Seen::Shown),
        Some(_) => return Seen::Hidden,
        None => ("edit_post", Seen::Shown),
    };
    if can(cap).await {
        granted
    } else {
        Seen::Hidden
    }
}

/// Whether `redirect_canonical()` keeps a redirect to a post of `id` and
/// resolved `status`: a private one the user may read is kept.
pub(crate) async fn private_readable(
    site: &Arc<Site>,
    viewer: Option<&Arc<Viewer>>,
    id: u64,
    status: &str,
) -> bool {
    let private = post_status_flags(status).is_some_and(|(_, private)| private);
    match viewer {
        Some(viewer) if private => viewer.can(site, "read_post", id).await,
        _ => false,
    }
}

/// `post` as the main query gives it: when previewed, a draft's or pending
/// post's date is now, and `_set_preview()` (the preview nonce verified)
/// puts the title, content and excerpt of its latest autosave in for a
/// user who may edit it (a failed read shows the post as saved).
pub(crate) async fn previewed(
    site: &Arc<Site>,
    viewer: Option<&Arc<Viewer>>,
    (mut post, seen): (Post, Seen),
    (preview, nonce): (bool, bool),
) -> Post {
    if seen == Seen::Preview && post.status != "future" {
        post.date = hyscribe_render::date::format_unix("Y-m-d H:i:s", now(), site.zone());
    }
    let Some(viewer) = viewer.filter(|_| nonce && (preview || seen == Seen::Preview)) else {
        return post;
    };
    if !viewer.can(site, "edit_post", post.id).await {
        return post;
    }
    let autosave = PostQuery {
        post_types: vec!["revision".into()],
        statuses: vec![hyscribe_model::StatusFilter {
            status: "inherit".into(),
            ..hyscribe_model::StatusFilter::default()
        }],
        parents: vec![post.id],
        names: vec![format!("{}-autosave-v1", post.id)],
        limit: 1,
        ..PostQuery::default()
    };
    let found = site.db.posts(&autosave).await.unwrap_or_default();
    if let Some(autosave) = found.into_iter().next() {
        post.title = autosave.title;
        post.content = autosave.content;
        post.excerpt = autosave.excerpt;
    }
    post
}

/// `query`, a list's, as `WP_Query` makes it for the user: their readable
/// private posts in, and a search's password protected posts they may edit.
pub(crate) fn listing(mut query: PostQuery, viewer: Option<&Arc<Viewer>>) -> PostQuery {
    if let Some(viewer) = viewer {
        query.statuses = viewer.seen.statuses(&query.post_types);
        query.logged_in = true;
        query.protected = viewer.seen.protected();
    }
    query
}

#[cfg(test)]
mod tests;
