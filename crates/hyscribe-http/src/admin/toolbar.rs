// SPDX-License-Identifier: AGPL-3.0-or-later

//! The toolbar of a front end page, for a logged in user who shows it
//! (`wp_admin_bar_render()` on `wp_body_open`, or on `wp_footer` for a
//! classic theme's template that never calls it).

use hyscribe_admin::admin_bar::{Browser, FrontPage, PageTheme, front_bar};
use hyscribe_admin::assets::Urls;
use hyscribe_admin::posts::PostsSite;
use hyscribe_db::DbError;
use hyscribe_render::site::{Archive, ClassicBar, Request, Taxonomy};
use tokio::runtime::Handle;

use super::Admin;
use crate::login::LoginReads;
use crate::viewer::Viewer;
use crate::{Site, now};

/// The toolbar for `viewer` on the page of `request`, rendered from the
/// block template `template` (`theme//slug`).
pub(crate) fn toolbar(
    site: &Site,
    viewer: &Viewer,
    request: &Request,
    template: &str,
) -> Result<String, DbError> {
    on_page(site, viewer, request, PageTheme::Block(template))
}

/// The toolbar for `viewer` on the page of `request` that a classic theme
/// with `theme` renders.
pub(crate) fn classic(
    site: &Site,
    viewer: &Viewer,
    request: &Request,
    theme: &ClassicBar,
) -> Result<String, DbError> {
    // `$_SERVER['HTTP_HOST']` is the home URL's, as the extensions see it.
    let scheme = if crate::login::is_ssl(site) {
        "https"
    } else {
        "http"
    };
    let host = hyscribe_render::link::host(site.home.as_bytes());
    let address = format!(
        "{scheme}://{}{}",
        String::from_utf8_lossy(&host),
        String::from_utf8_lossy(&request.uri)
    );
    on_page(site, viewer, request, PageTheme::Classic(theme, &address))
}

fn on_page(
    site: &Site,
    viewer: &Viewer,
    request: &Request,
    theme: PageTheme<'_>,
) -> Result<String, DbError> {
    let mut reads = LoginReads::new(site, Handle::current(), now());
    reads.act_as(viewer.seen.user, viewer.token.clone());
    let user = reads.reads.wait(site.db.user(viewer.seen.user));
    let admin = Admin::reading(&reads, site, user.unwrap_or_default());
    let edit = edit_item(&admin, request);
    let page = FrontPage {
        theme,
        edit: edit.as_ref().map(|(title, href)| (*title, href.clone())),
    };
    let (user_agent, mobile_hint) = &viewer.browser;
    let browser = Browser {
        user_agent,
        mobile_hint: mobile_hint.as_deref(),
    };
    let bar = front_bar(&admin, &browser, &page);
    drop(admin);
    reads.reads.finish().map(|()| bar)
}

/// `wp_admin_bar_edit_menu()` on the front end: the edit screen of the
/// queried post, category, tag or author, for a user who may edit it.
fn edit_item(admin: &Admin, request: &Request) -> Option<(&'static str, String)> {
    match &request.archive {
        Some(Archive::Term(taxonomy, Some(term))) => {
            let (title, taxonomy) = match taxonomy {
                Taxonomy::Category => ("Edit Category", "category"),
                Taxonomy::Tag => ("Edit Tag", "post_tag"),
                // Post formats have no screen of their own.
                Taxonomy::Format => return None,
            };
            let path = format!(
                "term.php?taxonomy={taxonomy}&tag_ID={}&post_type=post",
                term.id
            );
            admin
                .can_for("edit_term", term.id)
                .then(|| (title, Urls::admin_url(admin, &path)))
        }
        Some(Archive::Author(_, Some(user))) => {
            let path = if user.id == admin.user.id {
                "profile.php".to_owned()
            } else {
                format!("user-edit.php?user_id={}", user.id)
            };
            admin
                .can_for("edit_user", user.id)
                .then(|| ("Edit User", Urls::admin_url(admin, &path)))
        }
        Some(_) => None,
        // A singular page's post, or the page for posts.
        None => {
            let post = if request.singular {
                request.posts.first().cloned()
            } else {
                let id = request.queried_object_id;
                (id != 0).then(|| admin.full_post(id)).flatten()
            }?;
            // The front end shows posts of these three types only.
            let title = match post.post_type.as_str() {
                "page" => "Edit Page",
                "attachment" => "Edit Media",
                _ => "Edit Post",
            };
            let path = format!("post.php?post={}&action=edit", post.id);
            admin
                .can_for("edit_post", post.id)
                .then(|| (title, Urls::admin_url(admin, &path)))
        }
    }
}
