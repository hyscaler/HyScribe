// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Plugins screen's actions on one installed extension (MVP 11.3):
//! `plugins.php?action=activate` and `deactivate`, writing `active_plugins`
//! and `recently_activated` as PHP writes them, so a site switched back to
//! PHP WordPress finds the plugins the extensions stand in for active.
//! Activating runs the extension's `activate` export with the permissions
//! decided for it, after the permissions screen while any is undecided
//! (ADR 0032); deactivating runs its `deactivate` export and keeps the
//! decisions, each where PHP fires the plugin's hooks.

use hyscribe_admin::actions::Asked;
use hyscribe_admin::posts::Answer;
use hyscribe_db::Write;
use hyscribe_ext::decisions::State;
use hyscribe_ext::installed::{self, Installed};
use hyscribe_ext::{Fault, Report, Runtime};
use hyscribe_kses::sanitize_key;
use hyscribe_model::hooks::do_action;
use hyscribe_phpser::{Key, Value, php_trim, urlencode};
use hyscribe_write::Error;
use hyscribe_write::options::{Autoload, get_option, update_option};

use super::{Acting, Saving, Stop, text};
use crate::extensions::{Acted, Posting, Run, files, log};

/// Why an activation stops when the extension's folder does not take it.
const UNWRITTEN: &str = "the extension's folder could not be written";

/// Why an activation stopped when the extension's database account could
/// not be made (ADR 0025).
const NO_ACCOUNT: &str = "Plugin could not be activated: its database account could not be made.";

/// Why an activation stops when one of the extension's own tables would be
/// another installation's in the same database (ADR 0025).
const ANOTHER_SITE: &str = "Plugin could not be activated: one of its own database tables would be a WordPress table of another site in this database.";

/// `get_pagenum()`'s page, `$status` and `$s` as `plugins.php` puts them
/// in its redirects.
fn listed(asked: &Asked) -> String {
    let field = |name| asked.request(name).map(Value::to_php_string);
    let status =
        field("plugin_status").map_or_else(|| "all".into(), |status| sanitize_key(&status));
    let page = field("paged").map_or(1, |page| Value::String(page).to_int().unsigned_abs().max(1));
    let s = text(&urlencode(&field("s").unwrap_or_default()));
    format!("plugin_status={status}&paged={page}&s={s}")
}

/// Who the extensions an action runs write posts as: the user acting.
fn posting(asked: &Asked, site: &dyn Acting) -> Posting {
    Posting {
        user: asked.user,
        is_admin: true,
        home: asked.home.into(),
        admin: site.admin_url(""),
        constants: site.constants(),
        secret: site.secret_key(),
        shown: site.shown(),
        uploads: site.uploads(),
        sessions: site.sessions(),
        is_admin: true,
    }
}

/// The installed extension that stands in for plugin `file`, if any.
fn found<'s>(site: &'s dyn Acting, file: &str) -> Option<(&'s Runtime, Installed)> {
    let runtime = site.extensions()?;
    installed::find(runtime.plugins(), file).map(|found| (runtime, found))
}

/// `validate_plugin()` over the installed extensions: `wp_die()` of its
/// error for a path that climbs, or a plugin no extension stands in for.
fn validated<'s>(file: &str, site: &'s dyn Acting) -> Result<(&'s Runtime, Installed), Stop> {
    if hyscribe_admin::plugins::invalid_path(file) {
        return Err(Stop::Died(Answer::Died("Invalid plugin path.")));
    }
    found(site, file).ok_or(Stop::Died(Answer::Died("Plugin file does not exist.")))
}

/// `get_option( 'active_plugins', array() )`, which PHP walks as an array.
async fn active(write: &mut Write<'_>) -> Result<Vec<(Key, Value)>, Stop> {
    let stored = write.option_value("active_plugins").await?;
    hyscribe_admin::plugins::option_array(stored.as_deref())
        .ok_or(Error::Unported("an active_plugins that is not an array").into())
}

/// `(array) get_option( 'recently_activated' )`.
async fn recent(write: &mut Write<'_>) -> Result<Vec<(Key, Value)>, Stop> {
    Ok(match get_option(write, "recently_activated").await? {
        Value::Array(recent) => recent,
        value => vec![(Key::Int(0), value)],
    })
}

fn named(file: &str) -> Value {
    Value::String(file.as_bytes().to_vec())
}

/// The redirect `plugins.php` sends once done, `done` naming the action.
fn redirect(site: &dyn Acting, asked: &Asked, done: &str) -> Answer {
    Answer::Redirect(site.admin_url(&format!("plugins.php?{done}=true&{}", listed(asked))))
}

/// `activate_plugin()`'s hooks for `extension` before it is listed active:
/// `activate_plugin`, then its `activate` export where `activate_{$plugin}`
/// fires, with the extensions active in `current` before it, their database
/// calls in the action. It fails, staying inactive, when it does not load
/// or its export fails, as a fatal error leaves a plugin in PHP, or with
/// the reason its export gave for refusing, as a plugin's `wp_die()`.
async fn activation(
    write: &mut Write<'_>,
    (runtime, extension): (&Runtime, &Installed),
    (current, posting): (&[(Key, Value)], Posting),
    file: &str,
) -> Result<Acted, Refusal> {
    let active = files(current);
    let made = Acted::new(
        write,
        |live| runtime.activating(&active, extension, live),
        posting,
    );
    let made = made.await;
    let slug = extension.manifest.id.clone();
    let loaded = |fault: &Fault| {
        let (extension, hook, fault) = (slug.clone(), "load".into(), fault.clone());
        let report = Report {
            extension,
            hook,
            callback: None,
            fault,
        };
        log(&[report], &mut std::io::stderr());
    };
    let mut acted = made
        .inspect_err(loaded)
        .map_err(|fault| Refusal::Failed(describe(&fault)))?;
    let file = file.to_string();
    let run: Run = Box::new(move |request| {
        do_action("activate_plugin", &[&file, &false]);
        request.index(&slug).map(|at| request.activate(at))
    });
    // An extension missing from the request's set has no activation to run.
    let activated = acted.run(write, run).await.unwrap_or(Err(Fault::Disabled));
    match activated {
        Ok(()) => Ok(acted),
        Err(fault) => {
            log(&acted.reports(), &mut std::io::stderr());
            Err(match fault {
                Fault::Guest(why) => Refusal::Died(why),
                fault => Refusal::Failed(describe(&fault)),
            })
        }
    }
}

/// How an activation ended without the plugin active.
enum Refusal {
    /// The extension's `activate` export refused with this reason, as a
    /// plugin's `wp_die()`.
    Died(String),
    /// A fatal error in PHP's terms: why, for the notice the redirect leads to.
    Failed(String),
}

/// The longest reason a notice carries.
const REASON_LIMIT: usize = 300;

/// A fault in words for the Plugins screen.
fn describe(fault: &Fault) -> String {
    let (kind, detail) = match fault {
        Fault::Refused(why) => ("it was not loaded", why.as_str()),
        Fault::Trap(why) => ("it trapped", why.as_str()),
        Fault::Timeout => return "it ran past its time limit".into(),
        Fault::Stalled => return "it was kept waiting past its wall time limit".into(),
        Fault::Memory => return "it asked for more memory than its limit".into(),
        Fault::Guest(why) => ("it answered an error", why.as_str()),
        Fault::Value(why) => ("a value of its could not cross to the host", why.as_str()),
        Fault::Disabled => return "it was disabled after too many faults".into(),
        Fault::Revoked(why) => ("it was revoked", why.as_str()),
        Fault::Unrecorded(why) => ("its fault record could not be written", why.as_str()),
    };
    let detail: String = detail.chars().take(REASON_LIMIT).collect();
    format!("{kind}: {detail}")
}

/// `activate_plugin()`'s first redirect, which no later one replaced when
/// the activation ended in a fatal error or `wp_die()`, with `reason` when
/// the extension's fault is known, vouched for by a nonce of its own.
fn error_url(site: &dyn Acting, file: &str, reason: Option<&str>) -> String {
    let nonce = site.create_nonce(&format!("plugin-activation-error_{file}"));
    let plugin = text(&urlencode(file.as_bytes()));
    let why = reason.map_or_else(String::new, |reason| {
        let nonce = site.create_nonce(&hyscribe_admin::plugins::reason_action(file, reason));
        let reason = text(&urlencode(reason.as_bytes()));
        format!("&reason={reason}&_reason_nonce={nonce}")
    });
    site.admin_url(&format!(
        "plugins.php?error=true&plugin={plugin}&_error_nonce={nonce}{why}"
    ))
}

/// `activate_plugin()` of `$_REQUEST['plugin']`, then the plugin taken off
/// `recently_activated`. An extension with a permission undecided, whose
/// decisions do not read, or that does not run with those decided, is sent
/// to its permissions screen instead (ADR 0032). Activating again enables
/// an extension its faults disabled. The redirects PHP sends to the
/// importers and Press This are not ported.
pub(super) fn activate<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        if asked
            .get
            .iter()
            .any(|(key, _)| key.to_php_string() == b"from")
        {
            return Err(Error::Unported("an activation from an importer").into());
        }
        let given = asked.plugin();
        let file = text(php_trim(given.as_bytes()));
        let (runtime, extension) = validated(&file, site)?;
        let (states, unread) = hyscribe_ext::decisions::states(&extension);
        let pending = unread.is_some() || states.values().any(|state| *state == State::Pending);
        let granted = hyscribe_ext::decisions::effective(&extension);
        let Some((grants, _)) = granted.ok().flatten().filter(|_| !pending) else {
            let plugin = text(&urlencode(file.as_bytes()));
            let to = format!("plugin-permissions.php?plugin={plugin}&activate=1");
            return Ok(Answer::Redirect(site.admin_url(&to)));
        };
        let own: Vec<String> = grants.database.own.iter().cloned().collect();
        // A failed read fails the action's next statement.
        if matches!(write.other_installation(&own).await, Ok(Some(_))) {
            return Err(Stop::Died(Answer::Died(ANOTHER_SITE)));
        }
        let cleared = hyscribe_ext::faults::clear(&extension.folder);
        cleared.map_err(|_| Error::Refused(UNWRITTEN))?;
        let mut current = active(write).await?;
        let mut marked = Ok(());
        if !current.iter().any(|(_, entry)| *entry == named(&file)) {
            let found = (runtime, &extension);
            let posting = posting(asked, site);
            let mut acted = match activation(write, found, (&current, posting), &file).await {
                Ok(acted) => acted,
                Err(Refusal::Failed(why)) => {
                    return Ok(Answer::Redirect(error_url(site, &file, Some(&why))));
                }
                // `wp_die( esc_html( $why ) )`, the redirect already sent.
                // A statement of its that failed fails the action first.
                Err(Refusal::Died(why)) => {
                    write.failure()?;
                    let why = hyscribe_kses::esc_html(why.as_bytes());
                    let to = error_url(site, &file, None);
                    return Err(Stop::Died(Answer::DiedRedirecting(to, why)));
                }
            };
            let mut files: Vec<Value> = current.into_iter().map(|(_, entry)| entry).collect();
            files.push(named(&file));
            files.sort_by_key(Value::to_php_string);
            current = (0..).map(Key::Int).zip(files).collect();
            update_option(write, "active_plugins", &Value::Array(current), None).await?;
            let file = file.clone();
            let run: Run = Box::new(move |_| {
                do_action("activated_plugin", &[&file, &false]);
                None
            });
            acted.run(write, run).await;
            log(&acted.reports(), &mut std::io::stderr());
            // Its `activate` made its schema: this version needs no upgrade.
            marked = installed::mark_upgraded(&extension.folder, &extension.manifest.version);
        }
        let mut recent = recent(write).await?;
        recent.retain(|(key, _)| key.to_php_string() != given.as_bytes());
        let autoload = Some(Autoload::Off);
        update_option(write, "recently_activated", &Value::Array(recent), autoload).await?;
        if let Some(accounts) = site.accounts() {
            let (id, tables) = (&extension.manifest.id, &grants.database);
            if crate::extensions::account(accounts, id, tables)
                .await
                .is_err()
            {
                return Err(Stop::Died(Answer::Died(NO_ACCOUNT)));
            }
            site.account_made(id);
        }
        // The decisions written again, unchanged, are a new version of
        // it: a running site loads it anew, so one its faults disabled runs.
        let none = Default::default();
        let again = hyscribe_ext::decisions::Asked {
            approve: &none,
            refuse: &none,
            seen: None,
            user: 0,
            at: hyscribe_ext::decisions::now(),
        };
        let id = &extension.manifest.id;
        let written = hyscribe_ext::decisions::decide(runtime.plugins(), id, again);
        marked
            .map_err(drop)
            .and(written.map_err(drop))
            .map_err(|()| Error::Refused(UNWRITTEN))?;
        Ok(redirect(site, asked, "activate"))
    })
}

/// `deactivate_plugins()`'s hooks for `file` while it is still listed
/// active: `deactivate_plugin`, the `deactivate` export of the extension
/// standing in for it where `deactivate_{$plugin}` fires, then
/// `deactivated_plugin`, with the extensions active in `current`, their
/// database calls in the action. A failing export is logged, and the plugin
/// is deactivated all the same.
async fn deactivation(
    write: &mut Write<'_>,
    (asked, site): (&Asked<'_>, &dyn Acting),
    current: &[(Key, Value)],
    file: &str,
) {
    let Some(runtime) = site.extensions() else {
        return;
    };
    let active = files(current);
    let made = Acted::new(
        write,
        |live| {
            let (request, reports) = runtime.request(&active, None, live);
            log(&reports, &mut std::io::stderr());
            request.ok_or(())
        },
        posting(asked, site),
    );
    let Ok(mut acted) = made.await else {
        return;
    };
    let slug = found(site, file).map(|(_, found)| found.manifest.id);
    let file = file.to_string();
    let run: Run = Box::new(move |request| {
        do_action("deactivate_plugin", &[&file, &false]);
        let at = slug.and_then(|slug| request.index(&slug));
        let _ = at.map(|at| request.deactivate(at));
        do_action("deactivated_plugin", &[&file, &false]);
        None
    });
    acted.run(write, run).await;
    log(&acted.reports(), &mut std::io::stderr());
}

/// `deactivate_plugins()` of `$_REQUEST['plugin']`, then the plugin put
/// first in `recently_activated` at the time of the request, and an
/// installed extension's database account dropped; its decided permissions
/// stay for its next activation.
pub(super) fn deactivate<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'a>,
    site: &'a dyn Acting,
) -> Saving<'a> {
    Box::pin(async move {
        let file = asked.plugin();
        let mut current = active(write).await?;
        let at = current.iter().position(|(_, entry)| *entry == named(&file));
        if let Some(at) = at {
            deactivation(write, (asked, site), &current, &file).await;
            current.remove(at);
            update_option(write, "active_plugins", &Value::Array(current), None).await?;
        }
        let mut recent = recent(write).await?;
        recent.retain(|(key, _)| key.to_php_string() != file.as_bytes());
        recent.insert(
            0,
            (
                Key::String(file.clone().into_bytes()),
                Value::Int(asked.now),
            ),
        );
        update_option(
            write,
            "recently_activated",
            &Value::Array(recent),
            Some(Autoload::Off),
        )
        .await?;
        if let Some((_, found)) = found(site, &file) {
            // One left behind is dropped at the next start.
            if let Some(accounts) = site.accounts() {
                let _ = accounts.remove(&found.manifest.id).await;
            }
        }
        Ok(redirect(site, asked, "deactivate"))
    })
}

/// `plugin_basename( trim( $plugin ) )` as `deactivate_plugins()` looks the
/// entry up: backslashes as slashes, runs of slashes as one, a drive letter
/// capitalised, no slash at either end. An entry stored in another form is
/// never found, so PHP leaves it listed.
fn basename(file: &[u8]) -> Vec<u8> {
    let mut path: Vec<u8> = Vec::new();
    for &byte in php_trim(file) {
        let byte = if byte == b'\\' { b'/' } else { byte };
        if byte != b'/' || path.last() != Some(&b'/') {
            path.push(byte);
        }
    }
    if path.get(1) == Some(&b':')
        && let Some(first) = path.first_mut()
    {
        first.make_ascii_uppercase();
    }
    let mut kept: Vec<u8> = path.into_iter().skip_while(|&byte| byte == b'/').collect();
    while kept.last() == Some(&b'/') {
        kept.pop();
    }
    kept
}

/// What a view of the Plugins screen writes after its header, as
/// `validate_active_plugins()` does: each active plugin that `present` does
/// not hold, or whose path climbs out of its folder, is deactivated
/// silently, with no hook and no `recently_activated`, the others keeping
/// their keys. Nothing is written where all are valid, or where
/// `active_plugins` is not a list of file names, which the screen does not
/// answer.
pub(in crate::admin) async fn validate_active(
    write: &mut Write<'_>,
    present: &[String],
) -> Result<(), Error> {
    let stored = write.option_value("active_plugins").await?;
    let Some(listed) = hyscribe_admin::plugins::option_array(stored.as_deref()) else {
        return Ok(());
    };
    let names: Option<Vec<&[u8]>> = listed
        .iter()
        .map(|(_, plugin)| match plugin {
            Value::String(bytes) if !bytes.is_empty() => Some(bytes.as_slice()),
            _ => None,
        })
        .collect();
    let Some(names) = names else {
        return Ok(());
    };
    let gone = |file: &[u8]| {
        let name = String::from_utf8_lossy(file).into_owned();
        let valid = !hyscribe_admin::plugins::invalid_path(&name) && present.contains(&name);
        !valid && basename(file) == file
    };
    let kept: Vec<(Key, Value)> = listed
        .iter()
        .zip(&names)
        .filter(|(_, file)| !gone(file))
        .map(|(entry, _)| entry.clone())
        .collect();
    if kept.len() != listed.len() {
        update_option(write, "active_plugins", &Value::Array(kept), None).await?;
    }
    Ok(())
}

/// What a view of the Plugins screen writes, as `prepare_items()` does:
/// `recently_activated` with the plugins of the last week alone. One the
/// screen does not read is left as it is.
pub(in crate::admin) async fn keep_recent(write: &mut Write<'_>, now: i64) -> Result<(), Error> {
    let stored = write.option_value("recently_activated").await?;
    let kept = hyscribe_admin::plugins::recently_activated(stored.as_deref(), now);
    if let Some(kept) = kept {
        let autoload = Some(Autoload::Off);
        update_option(write, "recently_activated", &Value::Array(kept), autoload).await?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
