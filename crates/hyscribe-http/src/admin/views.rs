// SPDX-License-Identifier: AGPL-3.0-or-later

//! A page view's writes in primary mode: the user settings synced with
//! their cookie and a list's `?mode=`, the welcome panel's
//! `?welcome=`, the Quick Draft form's auto-draft, the Settings
//! saves' notices, deleted once a screen shows them, and the Permalinks
//! screen's rewrite rules, and the sidebars the Widgets screen maps after a
//! theme or plugin changed them. They are kept with the page, and
//! `?mode=`'s with the redirect past a list's last page.

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::admin_bar::Browser;
use hyscribe_admin::classic::spent_autosave;
use hyscribe_admin::dashboard::DashboardSite;
use hyscribe_admin::editor::page::preload_paths;
use hyscribe_admin::editor::{Opens, Target, target};
use hyscribe_admin::media::AttachmentArgs;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::posts::{PostsSite, lock_holder};
use hyscribe_admin::site_editor;
use hyscribe_admin::tools::RequestsArgs;
use hyscribe_admin::widgets::{classic_screen, to_retrieve};
use hyscribe_db::{DbError, Write, Writer};
use hyscribe_model::Post;
use hyscribe_phpser::{Key, Value};
use hyscribe_write::Error;
use hyscribe_write::cron::{
    admin_events_scheduled, schedule_admin_events, wp_privacy_personal_data_cleanup_requests,
};
use hyscribe_write::options::settings_errors_shown;
use hyscribe_write::posts::{
    Context, Edited, PostType, block_editor_view, default_registered_post,
    get_default_post_to_edit, site_editor_view, wp_delete_post,
};
use tokio::runtime::Handle;

use super::saves::dashboard::{context, quick_press_draft, welcome};
use super::saves::options::flush_rewrite_rules;
use super::saves::screen::{Found, Synced, save_settings, sync, update_user_option};
use super::saves::{Acting, update_post_meta};
use super::{Admin, Preloads, failed, with_cookies};
use crate::Site;
use crate::login::{Names, cookie, is_ssl, php_cookie};

/// What a page view writes.
pub(super) struct View {
    synced: Synced,
    /// `?welcome=`'s state of the welcome panel.
    welcome: Option<bool>,
    /// Whether the Quick Draft form needs a new auto-draft.
    draft: bool,
    /// Whether a Settings screen shows what a save left (`settings-updated`).
    settings: bool,
    /// Whether the view is the Permalinks screen's, which refreshes the rules.
    rules: bool,
    reset_front: bool,
    /// The plugin files installed, where the view is the Plugins screen's,
    /// which keeps the plugins recently active and deactivates the active
    /// ones no plugin stands in for.
    plugins: Option<Vec<String>>,
    /// The block editor's post, for a page whose preloads are all answered.
    editor: Option<Target>,
    /// Whether the view is the site editor's page, its preloads answered.
    site_editor: bool,
    /// The type of the new post the classic editor opens on.
    new_classic: Option<String>,
    /// Whether the theme has post formats, one of which a new post may take.
    formats: bool,
    /// The attachment or the classic editor's post whose edit screen takes
    /// the user's edit lock.
    lock: Option<u64>,
    /// The autosave the classic editor deletes, as it is the same as its
    /// post.
    spent: Option<u64>,
    /// The changeset the Customizer opens, which takes the lock before the
    /// screen answers, whatever it answers.
    changeset: Option<u64>,
    /// The mode the view of the media library asks for, kept as the user's.
    library: Option<&'static str>,
    /// Whether the view is the Widgets screen's, whose sidebars
    /// `retrieve_widgets()` stores.
    widgets: bool,
}

/// The Settings screens, whose `options-head.php` shows a save's notices.
const SETTINGS: [&str; 7] = [
    "/hs-admin/options-general",
    "/hs-admin/options-writing",
    "/hs-admin/options-reading",
    "/hs-admin/options-discussion",
    "/hs-admin/options-media",
    "/hs-admin/options-permalink",
    "/hs-admin/options-privacy",
];

/// What the view of `path` with `query` (`get` parsed) on `host` writes, and what the page
/// reads after: the settings, the welcome panel's state.
pub(super) fn plan(
    admin: &mut Admin,
    cookies: &[(Vec<u8>, Vec<u8>)],
    (path, query, host): (&str, &str, &str),
    (get, browser): (&Value, &Browser),
    now: i64,
) -> View {
    let id = admin.user.id;
    // Both are saved as text, which `get_user_option()` gives as it is.
    let option = |name| admin.reads.user_option(id, name).map(Value::String);
    let found = Found {
        cookie: cookie(cookies, &format!("wp-settings-{id}")),
        time: cookie(cookies, &format!("wp-settings-time-{id}")),
        stored: option("user-settings"),
        saved: option("user-settings-time"),
    };
    // The lists read the settings before the header syncs them.
    let list = matches!(path, "/hs-admin/edit" | "/hs-admin/edit-comments");
    // `edit.php` sends its own form back to the list before the list reads
    // the mode.
    let sent_back = path == "/hs-admin/edit"
        && get
            .get_str("_wp_http_referer")
            .is_some_and(|referer| !referer.is_empty());
    let mode = get
        .get_str("mode")
        .filter(|mode| list && !sent_back && !mode.is_empty())
        .map(|mode| match &mode.to_php_string()[..] {
            b"excerpt" => ("posts_list_mode", "excerpt"),
            _ => ("posts_list_mode", "list"),
        });
    // Past the check of its nonce; a refused user or theme sets nothing.
    let access = get
        .get_str("widgets-access")
        .filter(|_| path == "/hs-admin/widgets" && sets_access(admin))
        .map(|access| match &access.to_php_string()[..] {
            b"on" => ("widgets_access", "on"),
            _ => ("widgets_access", "off"),
        });
    let synced = sync(&found, mode.or(access), now);
    let read = synced
        .set
        .as_ref()
        .or(synced.cookie.as_ref().filter(|_| !list));
    if let Some(read) = read {
        admin.settings = Some(String::from_utf8_lossy(read).into_owned());
    }
    let dashboard = matches!(path, "/hs-admin/" | "/hs-admin/index");
    let welcome = get
        .get_str("welcome")
        .filter(|_| dashboard && admin.can("edit_theme_options"));
    let welcome = welcome.map(|shown| !shown.is_empty());
    admin.welcome = welcome.map(|shown| i64::from(shown).to_string().into_bytes());
    let updated = get
        .get_str("settings-updated")
        .is_some_and(|updated| !updated.is_empty());
    let screen = match path {
        "/hs-admin/post-new" => Some("post-new.php"),
        "/hs-admin/post" => Some("post.php"),
        _ => None,
    };
    let (mut editor, mut new_classic) = (None, None);
    let (mut lock, mut spent) = (None, None);
    match screen.and_then(|screen| target(&*admin, screen, query)) {
        Some(Opens::Blocks(target)) => editor = Some(target),
        Some(Opens::Classic(Target::New(kind))) => new_classic = Some(kind),
        Some(Opens::Classic(Target::Edit(post))) => {
            lock = lock_holder(admin, &post).is_none().then_some(post.id);
            spent = spent_autosave(admin, &post, browser);
            admin.classic = Some(*post);
        }
        None => {}
    }
    let preloads = |paths: &[_]| {
        crate::rest::preloads(
            admin.reads,
            (admin.user.id, host, browser.user_agent),
            paths,
        )
    };
    View {
        synced,
        welcome,
        draft: dashboard && needs_draft(admin),
        settings: updated && SETTINGS.contains(&path),
        rules: path == "/hs-admin/options-permalink",
        reset_front: path == "/hs-admin/options-reading"
            && admin.can("manage_options")
            && hyscribe_admin::settings::reset_front(admin),
        plugins: (path == "/hs-admin/plugins").then(|| {
            let (installed, _) = admin.site.installed_plugins(admin.reads.now);
            installed.into_iter().map(|plugin| plugin.file).collect()
        }),
        editor: editor.filter(|target| answered_before(admin, target, &preloads)),
        site_editor: path == "/hs-admin/site-editor" && site_editor_before(admin, query, &preloads),
        new_classic,
        formats: has_formats(admin),
        lock: lock.or_else(|| {
            let edits = path == "/hs-admin/post";
            edits.then(|| free_attachment(admin, query)).flatten()
        }),
        spent,
        changeset: (path == "/hs-admin/customize")
            .then(|| super::customize::lock_target(admin, get))
            .flatten(),
        library: get
            .get_str("mode")
            .filter(|_| path == "/hs-admin/upload" && admin.can("upload_files"))
            .and_then(|mode| match mode.as_bytes()? {
                b"grid" => Some("grid"),
                b"list" => Some("list"),
                _ => None,
            }),
        widgets: path == "/hs-admin/widgets" && to_retrieve(&*admin, query),
    }
}

/// Whether the Widgets screen reaches its accessibility mode's setting.
fn sets_access(admin: &Admin) -> bool {
    admin.can("edit_theme_options") && classic_screen(admin)
}

/// The attachment `post.php?action=edit` names that the user may edit and
/// no one else is editing: its view takes the lock (`wp_set_post_lock()`).
pub(super) fn free_attachment(admin: &Admin, query: &str) -> Option<u64> {
    let args = AttachmentArgs::parse(query, None)?;
    let id = u64::try_from(Value::String(args.post.into_bytes()).to_int()).ok()?;
    let post = PostsSite::post(admin, id)?;
    let can = PostsSite::can_post(admin, "edit_post", &post);
    let free = lock_holder(admin, &post).is_none();
    takes_lock(&post, can, free).then_some(id)
}

/// Whether the edit screen of `post` takes the user's lock: an attachment
/// outside the Trash, which the user may edit and no one else holds.
fn takes_lock(post: &Post, can: bool, free: bool) -> bool {
    post.post_type == "attachment" && post.status != "trash" && can && free
}

/// Whether `paths` but those naming the theme's global styles post, which
/// an editor's view may write first, are all answered by `preloads`.
fn unwritten_answered(mut paths: Vec<(&'static str, String)>, preloads: &Preloads) -> bool {
    // The active theme's route links the global styles post.
    let named = ["/wp/v2/global-styles/0", "/wp/v2/themes?"];
    paths.retain(|(_, path)| !named.iter().any(|name| path.contains(name)));
    preloads(&paths).is_some()
}

/// Whether `query` asks for the site editor's page, past its redirects and
/// refusals, with a post that is ported and every preload its view does
/// not write answered: only then does the view write.
fn site_editor_before(admin: &Admin, query: &str, preloads: &Preloads) -> bool {
    if !admin.can("edit_theme_options")
        || admin.site.theme_fallback()
        || site_editor::site_editor(query, "").is_some()
    {
        return false;
    }
    let Some(post) = site_editor::context_post(admin, query) else {
        return false;
    };
    let stylesheet = admin.site.option("stylesheet");
    let paths = site_editor::preload_paths(post.as_ref(), 0, &stylesheet, query);
    unwritten_answered(paths, preloads)
}

/// Whether the block editor's preloads that do not name the theme's global
/// styles post are all answered: only then does the view write. A new
/// post's routes, of ID 0 until the view writes it, answer as a missing
/// post's. `preloads` answers the paths.
fn answered_before(admin: &Admin, target: &Target, preloads: &Preloads) -> bool {
    let post = match target {
        Target::Edit(post) => (**post).clone(),
        Target::New(post_type) => {
            let mut post = Post::default();
            post.post_type.clone_from(post_type);
            post
        }
    };
    let stylesheet = admin.site.editor_stylesheet();
    let edit_theme = admin.can("edit_theme_options");
    let paths = preload_paths(&post, &admin.own_types(), 0, edit_theme, &stylesheet);
    unwritten_answered(paths, preloads)
}

/// `current_theme_supports( 'post-formats' )`.
fn has_formats(admin: &Admin) -> bool {
    !admin.post_formats().is_empty()
}

/// Whether the Quick Draft form needs a new auto-draft: the user may
/// write posts and has none to reuse.
fn needs_draft(admin: &Admin) -> bool {
    admin.can("edit_posts") && admin.quick_draft().is_none()
}

/// The view of the Quick Draft form alone, as `post.php` prints it after a
/// save: no admin header, so no settings synced.
pub(super) fn quick_press(admin: &Admin) -> View {
    View {
        synced: Synced::default(),
        welcome: None,
        draft: needs_draft(admin),
        settings: false,
        rules: false,
        reset_front: false,
        plugins: None,
        editor: None,
        site_editor: false,
        new_classic: None,
        formats: has_formats(admin),
        lock: None,
        spent: None,
        changeset: None,
        library: None,
        widgets: false,
    }
}

/// The view's writes in `write`, once begun, as PHP makes them: the
/// settings, and with the page the rewrite rules, the welcome panel's
/// state, the auto-draft and the notices a save left, once shown.
pub(super) async fn written<'w>(
    write: Result<Write<'w>, DbError>,
    ctx: &Context,
    view: &View,
    page: bool,
) -> Result<(Write<'w>, Option<u64>), Error> {
    let mut write = write?;
    // `options-permalink.php` flushes before its header syncs the settings.
    if view.rules && page {
        flush_rewrite_rules(&mut write).await?;
    }
    // `upload.php` keeps the mode before it answers, also with a redirect.
    if let Some(mode) = view.library {
        let mode = Value::String(mode.into());
        update_user_option(&mut write, ctx.user, "media_library_mode", &mode).await?;
    }
    // `prepare_items()` runs before the header.
    if view.plugins.is_some() && page {
        super::saves::plugins::keep_recent(&mut write, ctx.now).await?;
    }
    // `post.php` takes the lock before its screen's header syncs the settings.
    if let Some(id) = view.lock.filter(|_| page) {
        let lock = Value::String(format!("{}:{}", ctx.now, ctx.user).into_bytes());
        update_post_meta(&mut write, id, "_edit_lock", lock).await?;
    }
    if let Some(id) = view.spent.filter(|_| page) {
        wp_delete_post(&mut write, ctx, id, true).await?;
    }
    // `customize.php` sets the lock as its manager establishes the changeset.
    if let Some(id) = view.changeset {
        hyscribe_write::posts::changeset::set_lock(&mut write, ctx, id).await?;
    }
    save_settings(&mut write, ctx.user, &view.synced, (ctx.now, page)).await?;
    // `plugins.php` validates once its header is printed.
    if let Some(present) = view.plugins.as_deref().filter(|_| page) {
        super::saves::plugins::validate_active(&mut write, present).await?;
    }
    if let Some(shown) = view.welcome.filter(|_| page) {
        welcome(&mut write, ctx.user, shown).await?;
    }
    let draft = if view.draft && page {
        Some(quick_press_draft(&mut write, ctx, view.formats).await?)
    } else {
        None
    };
    if view.settings && page {
        settings_errors_shown(&mut write, ctx.now).await?;
    }
    if view.reset_front && page {
        let posts = Value::String(b"posts".to_vec());
        hyscribe_write::options::update_option(&mut write, "show_on_front", &posts, None).await?;
    }
    Ok((write, draft))
}

/// What `wp-admin/admin.php` and `init` schedule once a user is logged in,
/// in an action of its own before the screen: the cron events HyScribe runs
/// (ADR 0017). As in PHP, where a failed `update_option()` goes on, a
/// database error is only printed, and a `cron` option older than version 2,
/// which PHP upgrades, is left as it is. No action is begun when the
/// request's autoloaded `cron` option holds every event (ADR 0026).
pub(super) fn scheduled(site: &Site, writer: &Writer, now: i64) {
    let cron = site.options.get("cron").map_or(&[][..], Vec::as_slice);
    if admin_events_scheduled(cron) {
        return;
    }
    let done = Handle::current().block_on(async { schedule(writer.begin().await, now).await });
    if let Err(err) = done {
        eprintln!("cron events not scheduled: {err:?}");
    }
}

/// [`scheduled`] in the action `write`, once begun.
async fn schedule(write: Result<Write<'_>, DbError>, now: i64) -> Result<(), Error> {
    let mut write = write?;
    match schedule_admin_events(&mut write, now).await {
        Ok(()) => write.commit().await.map_err(Error::from),
        Err(Error::Unported(_)) => Ok(()),
        Err(err) => Err(err),
    }
}

/// The type `kind` of a new post, where an extension registered it.
fn new_type(site: &Site, kind: &str) -> Result<Option<PostType>, Error> {
    let own = crate::rest::writes::own_types(site).into_iter();
    let mut own = own.filter(|(name, _)| name == kind);
    own.next().map(|(_, own)| own).transpose()
}

/// The block editor's first view of `target`, written from `write` and
/// committed: the post's ID and the global styles post's. `own` is a new
/// post's type where an extension registered it, and `formats` whether the
/// theme has post formats.
async fn editor_written(
    write: Result<Write<'_>, DbError>,
    ctx: &Context,
    target: &Target,
    theme: Option<(&str, &str)>,
    (own, formats): (Option<&PostType>, bool),
    held: bool,
) -> Result<(u64, u64), Error> {
    let mut write = write?;
    let edited = match target {
        Target::New(post_type) => own.map_or(Edited::New(post_type, formats), Edited::NewOf),
        Target::Edit(post) if held => Edited::Held(post.id),
        Target::Edit(post) => Edited::Existing(post.id),
    };
    let ids = block_editor_view(&mut write, ctx, edited, theme).await?;
    write.commit().await.map(|()| ids).map_err(Error::from)
}

/// The auto-draft the classic editor opens for a new post of the type `own`,
/// or of core's `kind`, which the theme `formats` or not, written from
/// `write` and committed: its ID.
async fn auto_draft_written(
    write: Result<Write<'_>, DbError>,
    ctx: &Context,
    own: Result<Option<PostType>, Error>,
    kind: (&str, bool),
) -> Result<u64, Error> {
    let own = own?;
    let mut write = write?;
    let id = match own {
        Some(own) => default_registered_post(&mut write, ctx, &own).await?,
        None => get_default_post_to_edit(&mut write, ctx, kind).await?,
    };
    write.commit().await.map(|()| id).map_err(Error::from)
}

/// The site editor's view, written from `write` and committed: the theme's
/// global styles post's ID.
async fn site_editor_written(
    write: Result<Write<'_>, DbError>,
    ctx: &Context,
    theme: (&str, &str),
) -> Result<u64, Error> {
    let mut write = write?;
    let styles = site_editor_view(&mut write, ctx, theme).await?;
    write.commit().await.map(|()| styles).map_err(Error::from)
}

/// The Widgets screen's `retrieve_widgets()`, written from `write` and
/// committed: the sidebars it leaves.
async fn widgets_retrieved(
    write: Result<Write<'_>, DbError>,
    site: &dyn Acting,
) -> Result<Vec<(Key, Value)>, Error> {
    let mut write = write?;
    let sidebars = super::saves::widgets::retrieve(&mut write, site).await?;
    write.commit().await.map(|()| sidebars).map_err(Error::from)
}

/// One time for the view's writes and its page, as PHP's `post.php` prints
/// the lock `wp_set_post_lock()` stored.
fn view_context(admin: &Admin) -> Context {
    Context {
        unfiltered_html: admin.can("unfiltered_html"),
        now: admin.reads.now,
        ..context(
            admin.user.id,
            &admin.site.home,
            &admin.site.option("siteurl"),
            admin.site.constants,
        )
    }
}

/// Whether the view of `path` with `query` is a list of the Export or Erase
/// Personal Data screens, past their capability checks, whose page marks the
/// pending requests of a day failed before it lists them.
pub(super) fn cleans_requests(admin: &Admin, path: &str, query: &str) -> bool {
    let allowed = match path {
        "/hs-admin/export-personal-data" => admin.can("export_others_personal_data"),
        "/hs-admin/erase-personal-data" => {
            admin.can("erase_others_personal_data") && admin.can("delete_users")
        }
        _ => false,
    };
    allowed && RequestsArgs::parse(query).is_some()
}

/// `_wp_personal_data_cleanup_requests()`, committed, as the screens run it
/// before their list.
pub(super) fn requests_cleaned(admin: &Admin, writer: &Writer) -> Result<(), Error> {
    let ctx = view_context(admin);
    Handle::current().block_on(async { cleaned(writer.begin().await, &ctx).await })
}

/// [`requests_cleaned`] in the action `write`, once begun.
async fn cleaned(write: Result<Write<'_>, DbError>, ctx: &Context) -> Result<(), Error> {
    let mut write = write?;
    wp_privacy_personal_data_cleanup_requests(&mut write, ctx).await?;
    write.commit().await.map_err(Error::from)
}

/// The page `render` answers with the view's writes: the dashboard's
/// first, as the page shows its auto-draft, the others' after it.
pub(super) fn viewed(
    admin: &mut Admin,
    writer: &Writer,
    mut view: View,
    render: &dyn Fn(&Admin) -> Response,
) -> Response {
    let handle = Handle::current();
    let ctx = view_context(admin);
    // The editors' views write before their pages read what they wrote.
    let theme = (
        admin.site.option("stylesheet"),
        hyscribe_admin::page::PageSite::active_theme(admin).name(),
    );
    let theme = (theme.0.as_str(), theme.1.as_str());
    // A site served with the fallback theme gets no global styles post or
    // theme mods for it.
    let fallback = admin.site.theme_fallback();
    if let Some(target) = &view.editor {
        let theme = (!fallback).then_some(theme);
        let own = match target {
            Target::New(kind) => new_type(admin.site, kind),
            Target::Edit(_) => Ok(None),
        };
        let own = match own {
            Ok(own) => own,
            Err(err) => return failed(admin, err),
        };
        let own = own.as_ref();
        let held = match target {
            Target::New(_) => false,
            Target::Edit(post) => lock_holder(admin, post).is_some(),
        };
        let viewed = handle.block_on(async {
            editor_written(
                writer.begin().await,
                &ctx,
                target,
                theme,
                (own, view.formats),
                held,
            )
            .await
        });
        match viewed {
            Ok((id, styles)) => {
                admin.edited = Some((id, styles, format!("{}:{}", ctx.now, ctx.user)));
            }
            Err(err) => return failed(admin, err),
        }
    }
    if let Some(kind) = &view.new_classic {
        let own = new_type(admin.site, kind);
        let kind = (kind.as_str(), view.formats);
        let viewed = handle
            .block_on(async { auto_draft_written(writer.begin().await, &ctx, own, kind).await });
        match viewed {
            Ok(id) => admin.classic = admin.full_post(id),
            Err(err) => return failed(admin, err),
        }
    }
    if view.site_editor {
        let viewed =
            handle.block_on(async { site_editor_written(writer.begin().await, &ctx, theme).await });
        match viewed {
            Ok(styles) => admin.styles = Some(styles),
            Err(err) => return failed(admin, err),
        }
    }
    if view.widgets {
        let viewed =
            handle.block_on(async { widgets_retrieved(writer.begin().await, &*admin).await });
        match viewed {
            Ok(sidebars) => admin.widgets = Some(sidebars),
            Err(err) => return failed(admin, err),
        }
    }
    let first = view
        .draft
        .then(|| handle.block_on(async { written(writer.begin().await, &ctx, &view, true).await }));
    let drafted = match first.transpose() {
        Ok(drafted) => drafted,
        Err(err) => return failed(admin, err),
    };
    admin.draft = drafted.as_ref().and_then(|(_, id)| *id);
    let response = render(admin);
    if let Some(running) = &admin.site.running {
        view.settings |= running.request.read_returned_errors();
    }
    let page = response.status() == StatusCode::OK;
    // The Customizer's lock is kept with the refusal PHP answers after it.
    let kept = page
        || response.status() == StatusCode::FOUND
            && (view.synced.set.is_some() || view.library.is_some())
        || view.changeset.is_some() && response.status() == StatusCode::FORBIDDEN;
    // Only a page, or `?mode=`'s redirect, is kept.
    let after = view.synced.set.is_some()
        || view.synced.newer.is_some()
        || view.welcome.is_some()
        || view.settings
        || view.reset_front
        || view.rules
        || view.plugins.is_some()
        || view.lock.is_some()
        || view.spent.is_some()
        || view.changeset.is_some()
        || view.library.is_some();
    let saved = match drafted {
        // The Quick Draft form is shown to all who may write posts.
        Some((write, _)) => handle.block_on(write.commit()).map_err(Error::from),
        None if kept && after => handle.block_on(async {
            let (write, _) = written(writer.begin().await, &ctx, &view, page).await?;
            write.commit().await.map_err(Error::from)
        }),
        _ => Ok(()),
    };
    if let Err(err) = saved {
        return failed(admin, err);
    }
    if let Some(settings) = view.synced.cookie.as_ref().filter(|_| page) {
        let names = Names::new(admin.site);
        let year = (ctx.now + 31_536_000, ctx.now);
        // PHP sends an empty value as a deletion.
        let (value, expires): (&[u8], _) = match settings.is_empty() {
            true => (b"deleted", (1, ctx.now)),
            false => (settings, year),
        };
        let id = admin.user.id;
        let secure = is_ssl(admin.site);
        let path = names.site_path();
        let time = ctx.now.to_string();
        let cookies = vec![
            php_cookie(&format!("wp-settings-{id}"), value, expires, path, secure),
            php_cookie(
                &format!("wp-settings-time-{id}"),
                time.as_bytes(),
                year,
                path,
                secure,
            ),
        ];
        return with_cookies(response, cookies);
    }
    response
}

#[cfg(test)]
mod tests;
