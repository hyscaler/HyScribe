// SPDX-License-Identifier: AGPL-3.0-or-later

//! The dashboard's writes: the Quick Draft form's auto-draft and
//! its save (`post.php`'s `post-quickdraft-save`), and the welcome panel's
//! state (`?welcome=` and `update-welcome-panel`), the Status tab's counts
//! (`health-check-site-status-result`), and the Events and News widget's
//! two feed requests, which HyScribe answers without fetching anything
//! (`dashboard-widgets` and `get-community-events`).

use hyscribe_admin::actions::{Asked, quickdraft_field};
use hyscribe_admin::posts::Answer;
use hyscribe_config::Constants;
use hyscribe_db::Write;
use hyscribe_phpser::{Value, lookup, stripslashes};
use hyscribe_write::Error;
use hyscribe_write::options::set_transient;
use hyscribe_write::posts::{Context, get_default_post_to_edit, wp_update_post};

use super::posts::update_post_meta;
use super::screen::{update_user_meta, update_user_option};
use super::{Acting, Ajax, Saving, id_of, text};

/// The posts' context of `user` on the site at `home`, now, its uploads
/// on the host of `site`, a URL under `siteurl` (`wp_upload_dir()`). The
/// capability to publish plays no part in what is written with it, and its
/// fields are filtered unless the caller says the user has `unfiltered_html`.
pub(in crate::admin) fn context(
    user: u64,
    home: &str,
    site: &str,
    constants: Constants,
) -> Context {
    Context {
        user,
        can_publish: false,
        home: home.as_bytes().to_vec(),
        upload_host: hyscribe_render::link::host(site.as_bytes()),
        unfiltered_html: false,
        is_admin: true,
        constants,
        now: crate::now(),
    }
}

/// `wp_dashboard_quick_press()`'s auto-draft for a user with none to
/// reuse, for a theme that `formats` posts or not: written, and kept in
/// their `dashboard_quick_press_last_post_id`.
pub(in crate::admin) async fn quick_press_draft(
    write: &mut Write<'_>,
    ctx: &Context,
    formats: bool,
) -> Result<u64, Error> {
    let id = get_default_post_to_edit(write, ctx, ("post", formats)).await?;
    let option = "dashboard_quick_press_last_post_id";
    update_user_option(write, ctx.user, option, &Value::Int(id.cast_signed())).await?;
    Ok(id)
}

/// The screen options' `?welcome=`: whether the welcome panel shows.
pub(in crate::admin) async fn welcome(
    write: &mut Write<'_>,
    user: u64,
    shown: bool,
) -> Result<(), Error> {
    let shown = Value::Int(i64::from(shown));
    Ok(update_user_meta(write, user, "show_welcome_panel", &shown).await?)
}

/// `str_replace( array( "\r\n", "\r", "\n" ), '<br />', $text )`.
fn breaks(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut bytes = text.iter().peekable();
    while let Some(&byte) = bytes.next() {
        match byte {
            b'\r' => {
                bytes.next_if_eq(&&b'\n');
                out.extend_from_slice(b"<br />");
            }
            b'\n' => out.extend_from_slice(b"<br />"),
            byte => out.push(byte),
        }
    }
    out
}

/// An option's value as text, empty when unset.
async fn option_text(write: &mut Write<'_>, name: &str) -> Result<String, Error> {
    Ok(text(&write.option_value(name).await?.unwrap_or_default()))
}

/// `post-quickdraft-save` once checked: `edit_post()` of the form's
/// auto-draft, its content wrapped in a paragraph block. The form that
/// follows is a page view of its own.
pub(super) fn quickdraft_save<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let id = id_of(lookup(asked.post, "post_ID"));
        let post = write.post(id).await?;
        // The form only ever names an auto-draft.
        if post.as_ref().is_none_or(|post| post.status != "auto-draft") {
            return Err(
                Error::Unported("a Quick Draft of a post that is not an auto-draft").into(),
            );
        }
        // The route answers a form with an array before it saves.
        let trimmed = quickdraft_field(asked, "content").unwrap_or_default();
        let marked = trimmed.windows(21).any(|w| w == b"<!-- wp:paragraph -->");
        let kind = post.map_or_else(String::new, |post| post.post_type);
        let blocks = hyscribe_admin::editor::use_block_editor_for_post_type(&kind);
        let content = if Value::String(trimmed.clone()).is_empty() || marked || !blocks {
            lookup(asked.post, "content").map(Value::to_php_string)
        } else {
            let wrapped = [
                &b"<!-- wp:paragraph -->"[..],
                &breaks(&trimmed),
                b"<!-- /wp:paragraph -->",
            ];
            Some(stripslashes(&wrapped.concat()))
        };
        let title = lookup(asked.post, "post_title").map(Value::to_php_string);
        let comments = option_text(write, "default_comment_status").await?;
        let pings = option_text(write, "default_ping_status").await?;
        let user = Value::Int(asked.user.cast_signed());
        update_post_meta(write, id, "_edit_last", user).await?;
        let ctx = Context {
            unfiltered_html: super::posts::unfiltered_html(write, asked.user, site.constants())
                .await?,
            ..context(
                asked.user,
                asked.home,
                &site.admin_url(""),
                site.constants(),
            )
        };
        wp_update_post(write, &ctx, id, &|args| {
            args.author = Some(asked.user);
            args.status = "draft".into();
            args.comment_status.clone_from(&comments);
            args.ping_status.clone_from(&pings);
            args.title = title.clone().unwrap_or_else(|| args.title.clone());
            args.content = content.clone().unwrap_or_else(|| args.content.clone());
        })
        .await?;
        // `wp_set_post_lock()`.
        let lock = Value::String(format!("{}:{}", ctx.now, asked.user).into_bytes());
        update_post_meta(write, id, "_edit_lock", lock).await?;
        Ok(Answer::Page(String::new()))
    })
}

/// `wp_ajax_update_welcome_panel()`.
pub(super) fn update_welcome_panel<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let visible = lookup(asked.post, "visible").is_some_and(|v| !v.is_empty());
        welcome(write, asked.user, visible).await?;
        Ok(Ajax::Text("1".into()))
    })
}

/// `wp_ajax_health_check_site_status_result()` once checked: the counts the
/// Status tab sent, kept as the transient the dashboard's widget reads.
pub(super) fn site_status_result<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let counts = lookup(asked.post, "counts").cloned().unwrap_or(Value::Null);
        // `wp_json_encode()` repairs a string that is not UTF-8, which is not ported.
        let json = hyscribe_phpser::json_encode(&counts)
            .ok_or(Error::Unported("counts that are not valid UTF-8"))?;
        let name = "health-check-site-status-result";
        set_transient(write, name, &Value::String(json), 0).await?;
        Ok(Ajax::Json("{\"success\":true}".into()))
    })
}

/// The feeds of `wp_dashboard_primary()`: the news and the planet.
const FEEDS: [&str; 2] = [
    "https://wordpress.org/news/feed/",
    "https://planet.wordpress.org/feed/",
];

/// `WP_Http::request()`'s error for a `url` `WP_HTTP_BLOCK_EXTERNAL` keeps
/// it from, as HyScribe asks wordpress.org for nothing.
fn blocked(url: &str) -> String {
    format!("User has blocked requests through HTTP to the URL: {url}.")
}

/// `wp_ajax_dashboard_widgets()`'s `dashboard_primary` as PHP prints it
/// when both feeds are blocked; another widget prints nothing. PHP keeps
/// the markup in the `dash_v2_` transient; nothing is stored here.
pub(super) fn primary_widget<'a>(
    _: &'a mut Write<'_>,
    asked: &'a Asked<'_>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let primary = asked
            .get("widget")
            .is_some_and(|widget| widget.as_bytes() == Some(b"dashboard_primary".as_slice()));
        let feeds = FEEDS.iter().filter(|_| primary).map(|feed| {
            let error = blocked(feed);
            format!(
                "<div class=\"rss-widget\"><p><strong>RSS Error:</strong> WP HTTP Error: {error}</p></div>"
            )
        });
        Ok(Ajax::Text(feeds.collect()))
    })
}

/// `wp_ajax_get_community_events()` past its nonce, as PHP answers when
/// api.wordpress.org is blocked; PHP stores nothing then either.
pub(super) fn community_events<'a>(
    _: &'a mut Write<'_>,
    _: &'a Asked<'_>,
    _: &'a dyn Acting,
) -> Saving<'a, Ajax> {
    Box::pin(async move {
        let error = blocked("https://api.wordpress.org/events/1.0/").replace('/', "\\/");
        let answer = format!("{{\"success\":false,\"data\":{{\"error\":\"{error}\"}}}}");
        Ok(Ajax::Json(answer))
    })
}

#[cfg(test)]
mod tests;
