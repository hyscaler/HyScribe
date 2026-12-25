// SPDX-License-Identifier: AGPL-3.0-or-later

//! Installing plugins and updating plugins and themes from hs-admin with
//! `EXTENSION_BROWSER_INSTALL` (ADR 0024's amendments from 2026-12-09 on);
//! without the switch none of this answers.

use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::http::{StatusCode, Uri};
use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::appearance::{HEADER_BYTES, file_data};
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::Request;
use hyscribe_admin::plugin_install::{
    Args, Asking, Came, Card, Compared, NO_KEYS, Replacing, Said, Waiting, plugin_install,
    search_install_plugins, update as page,
};
use hyscribe_admin::plugins::option_array;
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_ext::hyx::Hyx;
use hyscribe_ext::installed::{Installed, read_at_most};
use hyscribe_ext::manifest::{Kind, Manifest};
use hyscribe_ext::origin::Signer;
use hyscribe_ext::signature::MAX_BYTES;
use hyscribe_phpser::{Key, Value, add_query_arg, addslashes, lookup, parse_str};
use hyscribe_registry::browser::{self, Source, Staged};
use hyscribe_registry::install::Site as Home;
use hyscribe_registry::kept;
use hyscribe_registry::remote::Remote;
use tokio::runtime::Handle;

use super::{Admin, JSON, ajax_text, died, not_ported, refused, served};
use crate::uploads::Sent;
use crate::{BrowserInstall, Site};
use hyscribe_model::UserField;

/// Why the registry is not listed: it is off, or outbound requests are not allowed.
const UNREACHED: &str = "Installing from the plugin registry needs HTTP_OUTBOUND=on in the site&#8217;s settings, and EXTENSION_REGISTRY not set to off. You can still upload a signed plugin package.";

/// `wp_die()`'s message to a user who may not install plugins.
const NOT_ALLOWED: &str = "Sorry, you are not allowed to install plugins on this site.";

/// `wp_die()`'s message to a user who may not update plugins.
const NOT_ALLOWED_TO_UPDATE: &str = "Sorry, you are not allowed to update plugins for this site.";

/// `wp_die()`'s message to a user who may not upload themes.
const NO_THEMES: &str = "Sorry, you are not allowed to install themes on this site.";

/// `wp_die()`'s message to a user who may not update themes.
const NO_THEME_UPDATES: &str = "Sorry, you are not allowed to update themes for this site.";

/// The capability to replace an installed extension of `kind`.
fn updates(kind: Kind) -> &'static str {
    match kind {
        Kind::Plugin => "update_extensions",
        Kind::Theme => "update_extension_themes",
    }
}

/// Whether `uri` uploads a package, which the site then reads as a form
/// with files.
pub(crate) fn takes_package(site: &Site, uri: &Uri) -> bool {
    site.browser_install.is_some()
        && uri.path() == "/hs-admin/update"
        && matches!(
            action(uri.query().unwrap_or_default()).as_deref(),
            Some("upload-plugin" | "upload-theme")
        )
}

/// `$_GET['action']` of `query`.
fn action(query: &str) -> Option<String> {
    let parsed = parse_str(query.as_bytes());
    let action = parsed.get_str("action").map(Value::to_php_string)?;
    Some(String::from_utf8_lossy(&action).into_owned())
}

/// Add Plugins, none (so `501`) while the switch is off.
pub(super) fn screen(admin: &Admin, query: &str, request: &Request) -> Option<Answer> {
    let install = admin.site.browser_install.as_deref()?;
    let args = Args::parse(query)?;
    let cards = cards(admin, install);
    let listing = cards.as_deref().map_err(String::as_str);
    plugin_install(admin, request, &args, listing)
}

/// `wp_ajax_search_install_plugins()` past its checks: the live search of
/// Add Plugins over the kept index, as the server-side search lists it.
/// `origin` and `base` are the site's and the admin's, as the request names
/// them; 501 without the switch and for what the search does not read.
pub(super) fn live_search(admin: &Admin, asked: &Asked, (origin, base): (&str, &str)) -> Response {
    let Some(install) = admin.site.browser_install.as_deref() else {
        return not_ported();
    };
    let Some((args, pairs)) = live_args(asked) else {
        return not_ported();
    };
    let pairs: Vec<(&[u8], Option<&[u8]>)> = pairs
        .iter()
        .map(|(key, value)| (key.as_slice(), Some(value.as_slice())))
        .collect();
    let uri = add_query_arg(&pairs, format!("{base}plugin-install").as_bytes());
    let uri = String::from_utf8_lossy(&uri);
    let body = search_install_plugins(admin, (origin, &uri), &args, || cards(admin, install));
    body.map_or_else(not_ported, |body| ajax_text(StatusCode::OK, JSON, body))
}

/// Names and values as `$_POST` holds them, slashed.
type Slashed = Vec<(Vec<u8>, Vec<u8>)>;

/// The search of an Ajax request and the arguments its list pages with,
/// slashed as `$_POST` holds them and in its order; none for a request not
/// from Add Plugins' search box or with another argument.
fn live_args(asked: &Asked) -> Option<(Args, Slashed)> {
    if !asked.get.is_empty() {
        return None;
    }
    let mut args = Args::default();
    let mut pairs = Vec::new();
    let mut from_screen = false;
    for (key, value) in asked.post {
        let (Key::String(key), Value::String(value)) = (key, value) else {
            return None;
        };
        let text = String::from_utf8(value.clone()).ok();
        match (key.as_slice(), text) {
            (b"action" | b"_ajax_nonce", _) => continue,
            (b"pagenow", Some(page)) if page == "plugin-install" => from_screen = true,
            (b"tab", Some(tab)) => args.tab = tab,
            (b"s", Some(term)) => args.term = term,
            (b"type", Some(by)) => args.by = Some(by),
            (b"paged", Some(paged)) => args.paged = Some(paged),
            _ => return None,
        }
        pairs.push((addslashes(key), addslashes(value)));
    }
    (from_screen && args.tab == "search").then_some((args, pairs))
}

/// The kept index's plugins, each with whether it is installed and
/// active, or why the registry cannot be used.
fn cards(admin: &Admin, install: &BrowserInstall) -> Result<Vec<Card>, String> {
    let registry = admin.site.registry.as_deref();
    let Some((folder, roots)) = registry.filter(|(_, roots)| !roots.is_empty()) else {
        return Err(NO_KEYS.into());
    };
    let (Some(base), Some(client)) = (&install.registry, admin.site.fetch.as_deref()) else {
        return Err(UNREACHED.into());
    };
    let now = u64::try_from(admin.reads.now).unwrap_or_default();
    let index = match kept::shown(folder, roots, now) {
        Ok(Some(index)) => index,
        // Nothing kept yet: fetched now, as the update check would, so
        // the tab is not empty for want of it.
        Ok(None) => {
            let fetched = Remote::new(client, base)
                .and_then(|remote| Handle::current().block_on(remote.refresh(folder, roots, now)));
            match fetched {
                Ok((_, index)) => index,
                Err(e) => {
                    return Err(format!(
                        "The plugin registry&#8217;s index could not be fetched: {e}. You can still upload a signed plugin package."
                    ));
                }
            }
        }
        Err(e) => {
            return Err(format!(
                "The plugin registry&#8217;s kept index cannot be used: {e}. You can still upload a signed plugin package."
            ));
        }
    };
    let (installed, _) = admin.site.installed_plugins(admin.reads.now);
    let stored = PostsSite::option(admin, "active_plugins");
    let active: Vec<Value> = option_array(stored.as_deref())
        .unwrap_or_default()
        .into_iter()
        .map(|(_, file)| file)
        .collect();
    let listed = browser::listed(&index).into_iter();
    let cards = listed.map(|(id, sdk, version)| {
        let found = installed.iter().find(|plugin| plugin.id == id);
        Card {
            id: id.into(),
            version: version.into(),
            sdk: sdk.into(),
            installed: found.map(|plugin| {
                let file = Value::String(plugin.file.clone().into_bytes());
                (plugin.file.clone(), active.contains(&file))
            }),
        }
    });
    Ok(cards.collect())
}

/// `update.php`'s installs, refused as PHP refuses them, and the request's
/// client, whose password checks the login limits count.
pub(super) fn update(
    admin: &Admin,
    install: &BrowserInstall,
    (asked, post, files): (&Asked, bool, &[(Vec<u8>, Sent)]),
    request: &Request,
    client: Option<IpAddr>,
) -> Response {
    let action = lookup(asked.get, "action").map(Value::to_php_string);
    let action = action.unwrap_or_default();
    let roots = admin.site.registry.as_deref();
    let home = Home {
        home: &install.home,
        roots: roots.map_or(&[][..], |(_, roots)| roots),
        now: u64::try_from(admin.reads.now).unwrap_or_default(),
    };
    // Where an upload's registry signature is checked, the key list is
    // fetched again first when the site reaches the registry.
    let reached = match (&install.registry, admin.site.fetch.as_deref()) {
        (Some(base), Some(client)) => Remote::new(client, base).ok(),
        _ => None,
    };
    let doing = Doing {
        install,
        home,
        reached,
        request,
        client,
    };
    match (action.as_slice(), post) {
        (b"upload-plugin", true) => return doing.upload(admin, (asked, files), Kind::Plugin),
        (b"upload-theme", true) => return doing.upload(admin, (asked, files), Kind::Theme),
        (b"overwrite-plugin", true) => return doing.overwrite(admin, asked, Kind::Plugin),
        (b"overwrite-theme", true) => return doing.overwrite(admin, asked, Kind::Theme),
        (b"upload-plugin-cancel-overwrite", false) => {
            return doing.cancel(admin, asked, Kind::Plugin);
        }
        (b"upload-theme-cancel-overwrite", false) => {
            return doing.cancel(admin, asked, Kind::Theme);
        }
        (b"upgrade-theme", false) => {
            let gate = (updates(Kind::Theme), "upgrade-theme", NO_THEME_UPDATES);
            if let Some(refusal) = unchecked(admin, asked, gate) {
                return refusal;
            }
            let form = page(admin, request, (Came::UpdateTheme, ""), &Said::Choose);
            return served(admin, form);
        }
        _ => {}
    }
    let Doing { home, reached, .. } = doing;
    let (cap, nonce) = match (action.as_slice(), post) {
        (b"install-plugin", false) => {
            let plugin = asked.request("plugin").map(Value::to_php_string);
            let plugin = String::from_utf8_lossy(&plugin.unwrap_or_default()).into_owned();
            ("install_plugins", format!("install-plugin_{plugin}"))
        }
        (b"install-confirm", true) => ("install_plugins", "install-confirm".into()),
        (b"install-cancel", false) => ("install_plugins", "install-cancel".into()),
        (b"upgrade-plugin", _) => {
            let plugin = asked.request("plugin").map(Value::to_php_string);
            let plugin = String::from_utf8_lossy(&plugin.unwrap_or_default()).into_owned();
            ("update_extensions", format!("upgrade-plugin_{plugin}"))
        }
        _ => return not_ported(),
    };
    let said = match cap {
        "update_extensions" => NOT_ALLOWED_TO_UPDATE,
        _ => NOT_ALLOWED,
    };
    if let Some(refusal) = unchecked(admin, asked, (cap, &nonce, said)) {
        return refusal;
    }
    let user = admin.user.id;
    let answer = match action.as_slice() {
        b"install-plugin" => {
            let plugin = asked
                .request("plugin")
                .map(Value::to_php_string)
                .unwrap_or_default();
            let plugin = String::from_utf8_lossy(&plugin).into_owned();
            let staged = match (&install.registry, admin.site.fetch.as_deref(), home.roots) {
                (_, _, []) => Err(NO_KEYS.into()),
                (Some(base), Some(client), _) => Remote::new(client, base).and_then(|remote| {
                    Handle::current()
                        .block_on(browser::stage_registry(&remote, &home, user, &plugin))
                }),
                _ => Err(UNREACHED.into()),
            };
            shown_staged(admin, request, Came::Registry, &plugin, staged)
        }
        b"install-confirm" => {
            let password = asked
                .post("pwd")
                .map(Value::to_php_string)
                .unwrap_or_default();
            let sha256 = asked
                .post("package")
                .map(Value::to_php_string)
                .unwrap_or_default();
            let sha256 = String::from_utf8_lossy(&sha256).into_owned();
            let done = match password_matches(admin, &password, client) {
                true => Handle::current().block_on(browser::install_staged(
                    reached.as_ref(),
                    &home,
                    &install.trusted,
                    user,
                    &sha256,
                )),
                false => {
                    browser::discard(&install.home, user);
                    Err("the password is not yours: choose the plugin or upload it again".into())
                }
            };
            match done {
                Ok(manifest) => {
                    // A plugin's manifest always names its file.
                    let file = manifest.replaces.clone().unwrap_or_default();
                    let heading = format!("{} {}", manifest.id, manifest.version);
                    page(
                        admin,
                        request,
                        (Came::Registry, &heading),
                        &Said::Installed(&file),
                    )
                }
                Err(why) => page(admin, request, (Came::Registry, ""), &Said::Stopped(&why)),
            }
        }
        b"upgrade-plugin" => upgrade(
            admin,
            (&home, reached.as_ref()),
            (asked, post),
            request,
            client,
        ),
        _ => {
            browser::discard(&install.home, user);
            Answer::Redirect(admin.admin_url("plugin-install.php"))
        }
    };
    served(admin, answer)
}

/// PHP's refusal without the capability `cap` (`said`), then without the
/// nonce of `action`.
fn unchecked(
    admin: &Admin,
    asked: &Asked,
    (cap, action, said): (&str, &str, &str),
) -> Option<Response> {
    if !admin.can(cap) {
        return Some(died(admin, StatusCode::INTERNAL_SERVER_ERROR, said));
    }
    let refusal = actions::referer(admin, asked, action).err()?;
    Some(refused(admin.reads.public(), refusal))
}

/// What the uploads and replacements of a request work with.
struct Doing<'a> {
    install: &'a BrowserInstall,
    home: Home<'a>,
    reached: Option<Remote<'a>>,
    request: &'a Request<'a>,
    client: Option<IpAddr>,
}

impl Doing<'_> {
    /// `update.php?action=upload-plugin` and `upload-theme`: the package
    /// verified and staged, then the page that asks for the password.
    fn upload(
        &self,
        admin: &Admin,
        (asked, files): (&Asked, &[(Vec<u8>, Sent)]),
        kind: Kind,
    ) -> Response {
        let (gate, fields) = match kind {
            Kind::Plugin => (
                ("upload_plugins", "plugin-upload", NOT_ALLOWED),
                ("pluginzip", "pluginsig"),
            ),
            Kind::Theme => (
                (updates(kind), "theme-upload", NO_THEMES),
                ("themezip", "themesig"),
            ),
        };
        if let Some(refusal) = unchecked(admin, asked, gate) {
            return refusal;
        }
        let stop = |why: &str| died(admin, StatusCode::INTERNAL_SERVER_ERROR, why);
        let file = |field: &str| files.iter().find(|(name, _)| name == field.as_bytes());
        let Some((_, package)) = file(fields.0).filter(|(_, sent)| !sent.name.is_empty()) else {
            return stop("Please select a file");
        };
        let name = String::from_utf8_lossy(&package.name).into_owned();
        if !name.to_lowercase().ends_with(".hyx") {
            return stop("Only .hyx packages may be uploaded.");
        }
        if let Some(error) = &package.error {
            return stop(error);
        }
        // Shown only: the package is kept under a name of HyScribe's.
        let shown = name.rsplit(['/', '\\']).next().unwrap_or_default();
        let came = match kind {
            Kind::Plugin => Came::Upload(shown),
            Kind::Theme => Came::UploadTheme(shown),
        };
        let signature = file(fields.1).map(|(_, sent)| sent);
        let signature = signature.filter(|sent| sent.error.is_none() && !sent.bytes.is_empty());
        let user = admin.user.id;
        let staged = match signature {
            Some(sent) if sent.bytes.len() as u64 <= MAX_BYTES => {
                Handle::current().block_on(browser::stage_upload(
                    self.reached.as_ref(),
                    &self.home,
                    &self.install.trusted,
                    user,
                    (&package.bytes, &sent.bytes),
                    (kind, &same_parent),
                ))
            }
            _ => {
                browser::discard(&self.install.home, user);
                Err(
                    "no signature was uploaded with the package: choose its .hyx.minisig file too"
                        .into(),
                )
            }
        };
        served(admin, shown_staged(admin, self.request, came, "", staged))
    }

    /// `overwrite-plugin` and `overwrite-theme`, where PHP's link replaces at
    /// once: the staged upload replaces the installed extension.
    fn overwrite(&self, admin: &Admin, asked: &Asked, kind: Kind) -> Response {
        let (nonce, said, came) = match kind {
            Kind::Plugin => ("overwrite-plugin", NOT_ALLOWED_TO_UPDATE, Came::Update),
            Kind::Theme => ("overwrite-theme", NO_THEME_UPDATES, Came::UpdateTheme),
        };
        if let Some(refusal) = unchecked(admin, asked, (updates(kind), nonce, said)) {
            return refusal;
        }
        let tell = |heading: &str, said: &Said| {
            served(admin, page(admin, self.request, (came, heading), said))
        };
        let field = |name| {
            asked
                .post(name)
                .map(Value::to_php_string)
                .unwrap_or_default()
        };
        let user = admin.user.id;
        if !password_matches(admin, &field("pwd"), self.client) {
            browser::discard(&self.install.home, user);
            let why = "the password is not yours: nothing was updated, upload the package again";
            return tell("", &Said::Stopped(why));
        }
        let sha256 = String::from_utf8_lossy(&field("package")).into_owned();
        let before = granted(admin.site);
        let done = Handle::current().block_on(browser::replace_staged(
            self.reached.as_ref(),
            &self.home,
            &self.install.trusted,
            (user, &sha256),
            (kind, &same_parent),
        ));
        let manifest = match done {
            Ok(manifest) => manifest,
            Err(why) => return tell("", &Said::Stopped(&why)),
        };
        let heading = format!("{} {}", manifest.id, manifest.version);
        match settled(admin.site, &before, &manifest.id) {
            Ok(()) if kind == Kind::Theme => tell(
                &heading,
                &Said::Updated(
                    "Updating the theme&#8230;\nRemoving the old version of the theme&#8230;",
                ),
            ),
            Ok(()) => tell(
                &heading,
                &Said::Updated("Updating the plugin&#8230;\nRemoving the current plugin&#8230;"),
            ),
            Err(why) => {
                let why = format!("{heading} is installed.\n{why}");
                tell(&heading, &Said::Stopped(&why))
            }
        }
    }

    /// `upload-plugin-cancel-overwrite` and `upload-theme-cancel-overwrite`:
    /// what waits removed, then the screen the upload came from.
    fn cancel(&self, admin: &Admin, asked: &Asked, kind: Kind) -> Response {
        let (gate, back) = match kind {
            Kind::Plugin => (
                (
                    "upload_plugins",
                    "plugin-upload-cancel-overwrite",
                    NOT_ALLOWED,
                ),
                "plugin-install.php",
            ),
            Kind::Theme => (
                (updates(kind), "theme-upload-cancel-overwrite", NO_THEMES),
                "themes.php",
            ),
        };
        if let Some(refusal) = unchecked(admin, asked, gate) {
            return refusal;
        }
        browser::discard(&self.install.home, admin.user.id);
        served(admin, Answer::Redirect(admin.admin_url(back)))
    }
}

/// Refuses a theme whose package names another parent than the installed one:
/// the option `template` keeps the parent it was activated with.
fn same_parent(old: &Installed, new: &Hyx) -> Result<(), String> {
    let parent = |style: &[u8]| file_data(style, "Template");
    let theirs = new.file(STYLE).unwrap_or_default();
    if old.manifest.kind == Kind::Theme && parent(&style_of(old)) != parent(theirs) {
        return Err(format!(
            "{} {} has another parent theme, so it is installed only on the server",
            new.manifest.id, new.manifest.version
        ));
    }
    Ok(())
}

/// The file of a theme's headers.
const STYLE: &str = "public/style.css";

/// The headers of the installed theme `old`, empty for a plugin.
fn style_of(old: &Installed) -> Vec<u8> {
    read_at_most(&old.folder.join(STYLE), HEADER_BYTES as u64).unwrap_or_default()
}

/// The name, version and author of an extension: a theme's headers name it,
/// its manifest a plugin. The version is always the manifest's, which counts.
fn compared(manifest: &Manifest, style: &[u8]) -> Compared {
    let header = |name| String::from_utf8_lossy(&file_data(style, name)).into_owned();
    let (name, author) = match manifest.kind {
        Kind::Plugin => (manifest.name.clone(), manifest.author.clone()),
        Kind::Theme => (header("Theme Name"), header("Author")),
    };
    [name, manifest.version.clone(), author]
}

/// The tables the extensions run with, read before an update.
fn granted(site: &Site) -> BTreeMap<String, Option<hyscribe_ext::Tables>> {
    let runtime = site.extensions.as_deref();
    let granted = runtime.map(|runtime| hyscribe_ext::installed::granted_tables(runtime.plugins()));
    granted.unwrap_or_default()
}

/// What follows an update of `id`: the kept pages dropped, as the new files
/// may print others, and the database accounts settled, or why not.
fn settled(
    site: &Site,
    before: &BTreeMap<String, Option<hyscribe_ext::Tables>>,
    id: &str,
) -> Result<(), String> {
    if let Some(cache) = &site.page_cache {
        cache.purge();
    }
    let failed = Handle::current().block_on(settle_accounts(site, before));
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{}\nRun hyscribe plugin update {id} on the server to settle them.",
        failed.join("\n")
    ))
}

/// `update.php?action=upgrade-plugin`: the registry's newer version of an
/// extension, asked for with the password on a GET and made, by the same
/// code as `hyscribe plugin update <id>`, on the POST that gives it. That
/// code refuses an older version, a plugin installed from a local file and
/// an update whose new required permissions would stop a running plugin,
/// and leaves other new permissions pending (ADR 0032).
fn upgrade(
    admin: &Admin,
    (home, reached): (&Home, Option<&Remote>),
    (asked, post): (&Asked, bool),
    request: &Request,
    client: Option<IpAddr>,
) -> Answer {
    let stop = |why: &str, heading: &str| {
        page(admin, request, (Came::Update, heading), &Said::Stopped(why))
    };
    let file = asked.request("plugin").map(Value::to_php_string);
    let file = String::from_utf8_lossy(&file.unwrap_or_default()).into_owned();
    let runtime = admin.site.extensions.as_deref();
    let found = runtime.and_then(|runtime| hyscribe_ext::installed::find(runtime.plugins(), &file));
    let Some(found) = found else {
        return stop("it is not an installed extension", "");
    };
    let manifest = &found.manifest;
    let heading = format!("{} {}", manifest.name, manifest.version);
    let Some((folder, roots)) = admin
        .site
        .registry
        .as_deref()
        .filter(|(_, r)| !r.is_empty())
    else {
        return stop(NO_KEYS, &heading);
    };
    let kept = kept::shown(folder, roots, home.now);
    let Ok(Some(index)) = kept else {
        return stop(
            "the plugin registry's kept index cannot be used, so no update is offered",
            &heading,
        );
    };
    let Some((_, offered)) = hyscribe_registry::install::offer(&found, &index) else {
        return stop(
            "the registry offers no other version of it: a plugin installed from a local file is replaced on the server",
            &heading,
        );
    };
    if !post {
        let asking = Asking {
            name: manifest.name.clone(),
            versions: (manifest.version.clone(), offered.clone()),
            file,
        };
        return page(
            admin,
            request,
            (Came::Update, &heading),
            &Said::Asking(&asking),
        );
    }
    let password = asked.post("pwd").map(Value::to_php_string);
    if !password_matches(admin, &password.unwrap_or_default(), client) {
        return stop("the password is not yours: nothing was updated", &heading);
    }
    let Some(remote) = reached else {
        return stop(UNREACHED, &heading);
    };
    let ids = [manifest.id.clone()];
    let before = granted(admin.site);
    let which = hyscribe_registry::install::Update::Ids(&ids);
    let allow = hyscribe_registry::install::Allow::default();
    let done = Handle::current().block_on(hyscribe_registry::install::update(
        remote, home, which, allow,
    ));
    match done {
        Ok((text, false)) => match settled(admin.site, &before, &manifest.id) {
            Ok(()) => page(
                admin,
                request,
                (Came::Update, &heading),
                &Said::Updated(&text),
            ),
            Err(why) => stop(&format!("{text}\n{why}"), &heading),
        },
        Ok((text, true)) => stop(&text, &heading),
        Err(why) => stop(&why, &heading),
    }
}

/// Settles the extensions' database accounts after an update, as the
/// command's `settle_accounts` does (ADR 0025): an account whose tables
/// changed, or whose extension does not run, is made again for what is
/// approved and active now, or dropped. Answers a line for each that
/// failed; where the site makes no accounts there is nothing to settle.
async fn settle_accounts(
    site: &crate::Site,
    before: &BTreeMap<String, Option<hyscribe_ext::Tables>>,
) -> Vec<String> {
    let (Some(accounts), Some(runtime)) = (site.accounts.as_deref(), site.extensions.as_deref())
    else {
        return Vec::new();
    };
    let after = hyscribe_ext::installed::granted_tables(runtime.plugins());
    let stale = hyscribe_ext::installed::stale_accounts(before, after);
    // Unreadable, no plugin counts as active, so every account is dropped.
    let active = super::delete::active_now(site).await.unwrap_or_default();
    let mut failed = Vec::new();
    for id in stale {
        let installed = hyscribe_ext::installed::list(runtime.plugins());
        let found = installed.into_iter().find(|found| found.manifest.id == id);
        let on = found.as_ref().is_some_and(|found| {
            let replaces = found.manifest.replaces.as_ref();
            replaces.is_some_and(|file| active.contains(file))
        });
        let granted = found
            .filter(|_| on)
            .map(|found| hyscribe_ext::decisions::effective(&found));
        let granted = granted.and_then(|granted| granted.ok().flatten());
        let tables = granted
            .map(|(grants, _)| grants.database)
            .unwrap_or_default();
        if let Err(why) = crate::extensions::account(accounts, &id, &tables).await {
            failed.push(format!(
                "{id}: its database account could not be settled: {why}"
            ));
        }
    }
    failed
}

/// The page of a package staged, or of why it was not.
fn shown_staged(
    admin: &Admin,
    request: &Request,
    came: Came,
    named: &str,
    staged: Result<Staged, String>,
) -> Answer {
    match staged {
        Ok(staged) => {
            let heading = format!("{} {}", staged.manifest.id, staged.manifest.version);
            let from = match staged.from {
                Source::Upload => "uploaded",
                Source::Registry => "from the plugin registry",
            };
            let signer = match staged.signer {
                Signer::Trusted => format!("signed by key {}, which this site trusts", staged.key),
                Signer::Registry | Signer::Signed => {
                    format!("signed by the plugin registry&#8217;s key {}", staged.key)
                }
            };
            let waiting = Waiting {
                name: heading.clone(),
                signed: format!("is {from}, {signer}"),
                asks: staged.asks,
                sha256: staged.sha256,
            };
            if let Some(old) = &staged.over {
                let versions = (
                    compared(&old.manifest, &style_of(old)),
                    compared(&staged.manifest, &staged.style),
                );
                let replacing = Replacing { waiting, versions };
                return page(
                    admin,
                    request,
                    (came, &heading),
                    &Said::Replacing(&replacing),
                );
            }
            page(admin, request, (came, &heading), &Said::Waiting(&waiting))
        }
        Err(why) => page(admin, request, (came, named), &Said::Stopped(&why)),
    }
}

/// Whether `password` is the user's, checked as a login checks it: on the
/// client's turn, within the login limits, a wrong one counted as a failure.
pub(super) fn password_matches(admin: &Admin, password: &[u8], client: Option<IpAddr>) -> bool {
    let (user, now, limiter) = (&admin.user, admin.reads.now, &admin.site.limiter);
    if password.is_empty() || !limiter.allows(client, user.id, now) {
        return false;
    }
    let Some(_turn) = limiter.turn(client) else {
        return false;
    };
    let Some(_check) = limiter.checks.start() else {
        return false;
    };
    let found = admin.site.db.credentials(UserField::Login, &user.login);
    let credentials = admin.reads.reads.wait(found);
    let hash = credentials
        .filter(|found| found.id == user.id)
        .map(|found| found.pass);
    let matched = hash.is_some_and(|hash| hyscribe_auth::check_password(password, &hash));
    limiter.record(client, &[(user.id, matched)], now);
    matched
}

#[cfg(test)]
mod tests;
