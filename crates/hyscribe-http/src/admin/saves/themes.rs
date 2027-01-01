// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Themes screen's activation (`themes.php?action=activate`), and what
//! the next load does once a theme was switched (`check_theme_switched()`).

use std::path::Path;

use hyscribe_admin::actions::Asked;
use hyscribe_admin::appearance::{HEADER_BYTES, file_data};
use hyscribe_admin::posts::Answer;
use hyscribe_db::Write;
use hyscribe_ext::decisions::{self, State};
use hyscribe_ext::installed::{self, Installed};
use hyscribe_ext::manifest::Kind;
use hyscribe_phpser::{Key, Value, lookup};
use hyscribe_render::kses::wp_kses_plugin_data;
use hyscribe_render::theme;
use hyscribe_write::Error;
use hyscribe_write::options::get_option;
use hyscribe_write::themes::{
    Registered, after_switch_theme, switch_theme, theme_switch_done, with_classic_sidebars,
};

use super::options::flush_rewrite_rules;
use super::{Acting, Saving, Stop, read, text};
use crate::Site;

/// What `wp_die()` says of a theme the site does not have.
const MISSING: &str = "<h1>An error occurred.</h1><p>The requested theme does not exist.</p>";

/// `admin.php`'s refusal of a user the screen does not let switch themes.
const NOT_ALLOWED: &str = "Sorry, you are not allowed to access this page.";

/// Why a theme's approval was not written.
const UNAPPROVED: &str = "the theme's approval could not be written";

/// A theme the site has, as a switch reads it.
struct Known {
    slug: String,
    /// `get( 'Name' )`.
    name: String,
    /// `get_template()` once it is active.
    template: String,
    /// Its package, for a theme installed in `hyscribe/themes/`.
    installed: Option<Installed>,
}

/// The theme `stylesheet` names: an embedded one, or one installed in
/// `themes` whose parent is installed too.
fn known(themes: Option<&Path>, stylesheet: &[u8]) -> Option<Known> {
    if let Some(slug) = theme::slugs().find(|slug| slug.as_bytes() == stylesheet) {
        let entry = theme::screen_entry(slug).unwrap_or_default();
        let name = entry.get_str("name").map(Value::to_php_string);
        return Some(Known {
            slug: slug.into(),
            name: text(&name.unwrap_or_default()),
            template: theme::template_of(slug).unwrap_or(slug).into(),
            installed: None,
        });
    }
    let themes = themes?;
    let slug = String::from_utf8_lossy(stylesheet);
    let slug = slug.as_ref();
    let style = installed::read_at_most(
        &themes.join(slug).join("public/style.css"),
        HEADER_BYTES as u64,
    );
    let style = style.unwrap_or_default();
    let template = text(&file_data(&style, "Template"));
    let template = if template.is_empty() {
        slug.to_string()
    } else {
        template
    };
    let found = installed::theme(themes, slug, &template)?;
    Some(Known {
        slug: slug.into(),
        name: text(&wp_kses_plugin_data(
            &file_data(&style, "Theme Name"),
            false,
        )),
        template,
        installed: Some(found),
    })
}

/// `wp_get_theme( $stylesheet )` of a theme the site has no folder for, or
/// whose `style.css` it cannot read: its name is its stylesheet, as
/// `WP_Theme` gives a theme it did not find or whose stylesheet is missing
/// or not readable, with those errors. `switch_theme()` reads no more of
/// the theme it leaves than its stylesheet and name. None for an empty or
/// odd stylesheet, or one whose `style.css` reads though `known()` could
/// not take it, whose name PHP would take from its header.
fn gone(themes: Option<&Path>, stylesheet: &[u8]) -> Option<Known> {
    let slug = std::str::from_utf8(stylesheet).ok()?;
    let plain = !slug.is_empty() && !slug.starts_with('.') && !slug.contains(['/', '\\']);
    let style = |themes: &Path| themes.join(slug).join("public/style.css");
    let readable = |themes: &Path| installed::read_at_most(&style(themes), 0).is_ok();
    if !plain || themes.is_some_and(readable) {
        return None;
    }
    Some(Known {
        slug: slug.into(),
        name: slug.into(),
        template: slug.into(),
        installed: None,
    })
}

/// The follow up of a switch to an embedded theme: it registers no menus or
/// sidebars of its own, and is a block theme.
const EMBEDDED: Registered<'static> = Registered {
    menus: &[],
    sidebars: &[],
    block_theme: true,
};

/// `wp_is_block_theme()` of the request's active theme `old`: an embedded
/// one, or a package that gave no classic templates.
fn block_theme(site: &dyn Acting, old: &Known) -> bool {
    match old.installed {
        None => theme::slugs().any(|slug| slug == old.slug),
        Some(_) => {
            let running = site.running();
            running.is_some_and(|running| !running.theme.is_classic())
        }
    }
}

/// `$wp_registered_sidebars` of the request's active theme `old`, as a block
/// theme keeps them in `wp_classic_sidebars`: for a block theme the ones it
/// keeps itself, then those registered.
async fn registered_sidebars(
    write: &mut Write<'_>,
    site: &dyn Acting,
    old: &Known,
) -> Result<Value, Error> {
    let registered = site.registered_sidebars().into_iter().map(|sidebar| {
        let id = Key::from_php_string(sidebar.id);
        (id, Value::Array(sidebar.args))
    });
    let mut sidebars: Vec<(Key, Value)> = registered.collect();
    if block_theme(site, old) {
        let names = (old.slug.as_str(), old.name.as_str());
        sidebars = with_classic_sidebars(write, names, sidebars).await?;
    }
    Ok(Value::Array(sidebars))
}

/// `switch_theme()` of the theme `stylesheet` names, for a user who may
/// switch themes and passed the nonce, then the Themes screen. An installed
/// theme with nothing decided is approved whole as it is switched to, as
/// the screen says, by the hash of the manifest it showed; one shown with
/// another manifest, one with a permission undecided, whose decisions do
/// not read, or that does not run with those decided, is sent to its
/// permissions screen instead (ADR 0032). Its faults are forgotten.
pub(super) fn activate<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        // The checks before refuse such a user already.
        if !read(|| site.current_user_can("switch_themes", &[])) {
            return Err(Stop::Died(Answer::Denied(NOT_ALLOWED)));
        }
        let themes = site.extensions().map(hyscribe_ext::Runtime::themes);
        let wanted = lookup(asked.get, "stylesheet").map(Value::to_php_string);
        let Some(new) = known(themes, &wanted.unwrap_or_default()) else {
            return Err(Stop::Died(Answer::Denied(MISSING)));
        };
        let permissions = || {
            let to = format!("theme-permissions.php?theme={}&activate=1", new.slug);
            Ok(Answer::Redirect(site.admin_url(&to)))
        };
        let decided = new
            .installed
            .as_ref()
            .map(|theme| (theme, decisions::effective(theme)));
        if let Some((theme, granted @ (Err(_) | Ok(Some(_))))) = &decided {
            let (states, unread) = decisions::states(theme);
            if unread.is_some()
                || granted.is_err()
                || states.values().any(|state| *state == State::Pending)
            {
                return permissions();
            }
        }
        let old = get_option(write, "stylesheet").await?.to_php_string();
        let Some(old) = known(themes, &old).or_else(|| gone(themes, &old)) else {
            return Err(Error::Unported("a switch from a theme the site cannot read").into());
        };
        // A block theme keeps the sidebars registered when it replaces the active theme.
        let classic = if new.installed.is_none() {
            Some(registered_sidebars(write, site, &old).await?)
        } else {
            None
        };
        let names = (
            (new.slug.as_str(), new.name.as_str()),
            (old.slug.as_str(), old.name.as_str()),
        );
        // The approval is for the manifest the screen showed: another one,
        // installed since, is shown before it is approved.
        let shown = lookup(asked.get, "package").map(Value::to_php_string);
        if let Some((theme, Ok(None))) = &decided {
            let same = shown.is_some_and(|shown| shown == theme.sha256.as_bytes());
            let approved =
                same && installed::approve(theme).map_err(|_| Error::Refused(UNAPPROVED))?;
            if !approved {
                return permissions();
            }
        }
        switch_theme(write, names.0, &new.template, names.1, classic).await?;
        if let Some(((theme, granted), themes)) = decided.zip(themes) {
            let cleared = hyscribe_ext::faults::clear(&theme.folder).map_err(drop);
            let approved = cleared.and_then(|()| match granted {
                Ok(None) => Ok(()),
                // Written again, unchanged, they make a running site load
                // it anew.
                _ => {
                    let none = Default::default();
                    let again = decisions::Asked {
                        approve: &none,
                        refuse: &none,
                        seen: None,
                        user: 0,
                        at: decisions::now(),
                    };
                    let pages = Default::default();
                    decisions::decide_pages((themes, Kind::Theme), &new.slug, again, &pages)
                        .map(drop)
                        .map_err(drop)
                }
            });
            approved.map_err(|()| Error::Refused(UNAPPROVED))?;
        }
        let to = site.admin_url("themes.php?activated=true");
        Ok(Answer::Redirect(to))
    })
}

/// The site once `check_theme_switched()` ran, which every request runs on
/// `init`: after a switch to an embedded theme the menus and widgets of the
/// theme left are carried over and the rewrite rules flushed. A site
/// without a writer, or on an installed theme, which [`set_up`] follows
/// up once its setup registered its menus and sidebars, is as it was.
///
/// A site with extensions leaves it to [`set_up`], which runs inside the
/// request's hooks, so the extensions hear `after_switch_theme`.
pub(crate) async fn checked(site: Site) -> Site {
    if site.extensions.is_some() {
        return site;
    }
    followed_up(site).await
}

/// [`checked`] of a site whose extensions are not running a request: the
/// follow up of a switch to an embedded theme, made without them.
pub(crate) async fn followed_up(site: Site) -> Site {
    let themes = site
        .extensions
        .as_deref()
        .map(hyscribe_ext::Runtime::themes);
    let stylesheet = site.options.get("stylesheet").cloned().unwrap_or_default();
    match known(themes, &stylesheet) {
        Some(theme) if theme.installed.is_none() => {
            let ran = run(&site, &theme, EMBEDDED).await;
            match ran {
                true => site.reloaded().await.unwrap_or(site),
                false => site,
            }
        }
        _ => site,
    }
}

/// `check_theme_switched()` of a site with extensions, once the theme's
/// setup registered `registered`: the site reloaded when it wrote.
pub(crate) async fn set_up(site: &Site, registered: Registered<'_>) -> Option<Site> {
    let themes = site
        .extensions
        .as_deref()
        .map(hyscribe_ext::Runtime::themes);
    let stylesheet = site.options.get("stylesheet").cloned().unwrap_or_default();
    let theme = known(themes, &stylesheet)?;
    let registered = if theme.installed.is_some() {
        registered
    } else {
        EMBEDDED
    };
    if !run(site, &theme, registered).await {
        return None;
    }
    site.reloaded().await.ok()
}

/// The follow up of a switch to `theme` in its own action, when one is due:
/// whether it was committed.
async fn run(site: &Site, theme: &Known, registered: Registered<'_>) -> bool {
    let switched = site.options.get("theme_switched");
    let Some(writer) = site
        .writer
        .as_ref()
        .filter(|_| switched.is_some_and(|value| is_set(value)))
    else {
        return false;
    };
    let Ok(mut write) = writer.begin().await else {
        return false;
    };
    let names = (theme.slug.as_str(), theme.name.as_str());
    // The theme left, when the site still has it.
    let themes = site
        .extensions
        .as_deref()
        .map(hyscribe_ext::Runtime::themes);
    let old = known(themes, switched.map_or(&[][..], |value| value.as_slice()));
    let old = old.map(|old| old.name);
    let followed = follow_up(&mut write, names, registered, old.as_deref()).await;
    followed.is_ok() && write.commit().await.is_ok()
}

/// `check_theme_switched()` in one action: the menus and widgets carried
/// over, the rewrite rules flushed, the switch done.
async fn follow_up(
    write: &mut Write<'_>,
    (slug, name): (&str, &str),
    registered: Registered<'_>,
    old_name: Option<&str>,
) -> Result<(), Error> {
    if after_switch_theme(write, slug, name, registered, old_name).await? {
        flush_rewrite_rules(write).await?;
        theme_switch_done(write).await?;
    }
    Ok(())
}

/// Whether an option's stored value is set: not empty, and not `0`.
fn is_set(value: &[u8]) -> bool {
    !value.is_empty() && value != b"0"
}

#[cfg(test)]
pub(super) mod tests;
