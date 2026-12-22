// SPDX-License-Identifier: AGPL-3.0-or-later

//! The permissions screen of an installed plugin (ADR 0032): its page, and
//! its save, which records the decisions in the plugin's folder. Approving
//! a permission takes the user's password, checked as a login checks it.

use std::collections::BTreeSet;
use std::net::IpAddr;

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::Request;
use hyscribe_admin::plugin_permissions::{
    Permission, Permissions, Said, Standing, nonce_action, plugin_permissions, url,
};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_admin::users::UsersSite;
use hyscribe_ext::decisions::{self, Decision, State};
use hyscribe_ext::installed::{self, Installed};
use hyscribe_ext::items;
use hyscribe_phpser::{Value, urlencode};

use super::install::password_matches;
use super::{Admin, died, refused, served};

/// PHP's refusal of the Plugins screen to one who may not activate plugins.
const NOT_ALLOWED: &str = "Sorry, you are not allowed to manage plugins for this site.";

/// `activate_plugin()`'s refusal of a file no plugin stands in for.
const MISSING: &str = "Plugin file does not exist.";

/// Why a save that approves is refused without the user's password.
const NOT_YOURS: &str = "the password is not yours";

/// The screen, or its save when `post`, of the plugin `$_GET['plugin']`
/// names; `client` is the request's, whose password checks the login
/// limits count.
pub(super) fn permissions(
    admin: &Admin,
    asked: &Asked,
    post: bool,
    request: &Request,
    client: Option<IpAddr>,
) -> Response {
    let get = |name| {
        asked
            .get
            .iter()
            .find(|(key, _)| key.to_php_string() == name)
    };
    let given = |name| get(name).map(|(_, value)| value.to_php_string());
    let file =
        String::from_utf8_lossy(&given(b"plugin".as_slice()).unwrap_or_default()).into_owned();
    let activate = given(b"activate".as_slice()).is_some_and(|value| value == b"1");
    let updated = get(b"updated".as_slice()).is_some();
    if !admin.can("activate_plugins") {
        return died(admin, StatusCode::FORBIDDEN, NOT_ALLOWED);
    }
    let runtime = admin.site.extensions.as_deref();
    let Some((runtime, found)) =
        runtime.and_then(|runtime| Some((runtime, installed::find(runtime.plugins(), &file)?)))
    else {
        return died(admin, StatusCode::INTERNAL_SERVER_ERROR, MISSING);
    };
    if !post {
        let said = if updated { Said::Saved } else { Said::Nothing };
        let shown = plugin_permissions(admin, request, &listed(admin, &found, activate), said);
        return served(admin, shown);
    }
    if let Err(refusal) = actions::referer(admin, asked, &nonce_action(&file)) {
        return refused(admin.reads.public(), refusal);
    }
    let posted = |name| {
        asked
            .post(name)
            .map(Value::to_php_string)
            .unwrap_or_default()
    };
    let all = items::of(&found.manifest);
    let mut checked: BTreeSet<String> = match asked.post("approve") {
        Some(Value::Array(entries)) => entries
            .iter()
            .map(|(_, value)| String::from_utf8_lossy(&value.to_php_string()).into_owned())
            .filter(|item| items::allows(&found.manifest, item))
            .collect(),
        _ => BTreeSet::new(),
    };
    // The hosts the owner typed are approved with the form's other items.
    let typed = String::from_utf8_lossy(&posted("new_hosts")).into_owned();
    let named = match new_hosts(&found, &typed) {
        Ok(named) => named,
        Err(why) => {
            let page = listed(admin, &found, activate);
            let shown = plugin_permissions(admin, request, &page, Said::Refused(&why));
            return served(admin, shown);
        }
    };
    checked.extend(named);
    let approve = &checked | &items::mandatory(&found.manifest);
    let hosts = decisions::named_hosts(&found);
    let mut refuse = &all - &approve;
    refuse.extend(
        hosts
            .keys()
            .filter(|item| !approve.contains(*item))
            .cloned(),
    );
    let (states, _) = decisions::states(&found);
    let approved = |item: &String| {
        states.get(item) == Some(&State::Approved)
            || hosts
                .get(item)
                .is_some_and(|decided| decided.decision == Decision::Approve)
    };
    let newly = approve.iter().any(|item| !approved(item));
    let sha256 = String::from_utf8_lossy(&posted("package")).into_owned();
    let decided = if newly && !password_matches(admin, &posted("pwd"), client) {
        Err(NOT_YOURS.to_string())
    } else {
        let deciding = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: Some(&sha256),
            user: admin.user.id,
            at: u64::try_from(admin.reads.now).unwrap_or_default(),
        };
        decisions::decide(runtime.plugins(), &found.manifest.id, deciding)
    };
    let answer = match decided {
        Err(why) => {
            let found = installed::find(runtime.plugins(), &file).unwrap_or(found);
            let page = listed(admin, &found, activate);
            plugin_permissions(admin, request, &page, Said::Refused(&why))
        }
        Ok(_) => {
            let id = &found.manifest.id;
            eprintln!("{}", logged(id, admin.user.id, (&approve, &refuse)));
            remake_account(admin, &found, &file);
            Answer::Redirect(if activate {
                let nonce = hyscribe_admin::page::PageSite::nonce(
                    admin,
                    &format!("activate-plugin_{file}"),
                );
                let plugin = String::from_utf8_lossy(&urlencode(file.as_bytes())).into_owned();
                BarSite::admin_url(
                    admin,
                    &format!("plugins.php?action=activate&plugin={plugin}&_wpnonce={nonce}"),
                )
            } else {
                url(admin, &file, false) + "&updated=1"
            })
        }
    };
    served(admin, answer)
}

/// The most hosts the owner names for one plugin.
const MAX_NAMED_HOSTS: usize = 64;

/// The items for the hosts typed in `typed`, one on each line or separated
/// by spaces or commas: none when the plugin does not ask to have hosts
/// named, a refusal for one that is not a host name or too many.
fn new_hosts(found: &Installed, typed: &str) -> Result<BTreeSet<String>, String> {
    let words = typed
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|word| !word.is_empty());
    let mut items = BTreeSet::new();
    for word in words {
        let host = word.to_ascii_lowercase();
        let item = format!("http.hosts:{host}");
        if !found.manifest.grants.dynamic_hosts {
            return Err(format!(
                "{} names no hosts of its own to approve: it does not ask for them",
                found.manifest.name
            ));
        }
        if items::host_item(&item).is_none() {
            return Err(format!(
                "{word} is not a host name: letters, digits and - in labels joined by dots"
            ));
        }
        items.insert(item);
    }
    let known = decisions::named_hosts(found);
    if items.len() + known.len() > MAX_NAMED_HOSTS {
        return Err(format!("no more than {MAX_NAMED_HOSTS} hosts may be named"));
    }
    Ok(items)
}

/// The log line of a save: the plugin `id`, the user and what was approved
/// and refused.
fn logged(
    id: &str,
    user: u64,
    (approve, refuse): (&BTreeSet<String>, &BTreeSet<String>),
) -> String {
    let joined = |items: &BTreeSet<String>| match items.is_empty() {
        true => "none".to_string(),
        false => items.iter().cloned().collect::<Vec<_>>().join(", "),
    };
    format!(
        "plugin {id}: permissions decided by user {user}: approved {}; refused {}",
        joined(approve),
        joined(refuse)
    )
}

/// An active plugin's database account made again for the tables now
/// approved (ADR 0025); a failure is logged, and the next start tries again.
fn remake_account(admin: &Admin, found: &Installed, file: &str) {
    let Some(accounts) = admin.site.accounts.as_deref() else {
        return;
    };
    let stored = <Admin as PostsSite>::option(admin, "active_plugins");
    let listed = hyscribe_admin::plugins::option_array(stored.as_deref()).unwrap_or_default();
    if !crate::extensions::files(&listed)
        .iter()
        .any(|active| active == file)
    {
        return;
    }
    let granted = decisions::effective(found).ok().flatten();
    let tables = granted
        .map(|(grants, _)| grants.database)
        .unwrap_or_default();
    let id = &found.manifest.id;
    let made = admin
        .reads
        .reads
        .block_on(crate::extensions::account(accounts, id, &tables));
    if let Err(why) = made {
        eprintln!("extension {id}: no database account: {why}");
    }
}

/// The screen's view of `found`: each item with where it stands.
fn listed(admin: &Admin, found: &Installed, activate: bool) -> Permissions {
    let manifest = &found.manifest;
    let (states, unread) = decisions::states(found);
    let mandatory = items::mandatory(manifest);
    let roles =
        UsersSite::user_roles(admin).and_then(|stored| hyscribe_phpser::unserialize(&stored));
    // Whether the site's role holds a capability, for a copy of it.
    let holds = |role: &str, cap: &str| {
        let caps = roles.as_ref().and_then(|roles| roles.get_str(role));
        let caps = caps.and_then(|role| role.get_str("capabilities"));
        let held = caps.and_then(|caps| caps.get_str(cap));
        held.is_some_and(|grant| !grant.is_empty())
    };
    let mut shown: Vec<Permission> = states
        .iter()
        .map(|(item, state)| {
            let (heading, words) = items::described(manifest, item).unwrap_or_default();
            Permission {
                item: item.clone(),
                heading,
                words,
                required: mandatory.contains(item),
                standing: match state {
                    State::Approved => Standing::Approved,
                    State::Refused => Standing::Refused,
                    State::Pending => Standing::Pending,
                },
                cautious: items::cautious(item, &holds),
            }
        })
        .collect();
    // The hosts the owner named, which the manifest does not list.
    for (item, decided) in decisions::named_hosts(found) {
        shown.push(Permission {
            words: item.trim_start_matches("http.hosts:").to_owned(),
            item,
            heading: "Sends requests to",
            required: false,
            standing: match decided.decision {
                Decision::Approve => Standing::Approved,
                Decision::Refuse => Standing::Refused,
            },
            cautious: true,
        });
    }
    let order = |heading: &str| {
        items::HEADINGS
            .iter()
            .position(|(_, named)| *named == heading)
    };
    shown.sort_by_key(|permission| order(permission.heading));
    let stopped = match decisions::effective(found) {
        Err(why) => Some(why),
        Ok(None) => None,
        Ok(Some(_)) => unread.map(|why| format!("{why}: every permission counts as refused")),
    };
    Permissions {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        file: manifest.replaces.clone().unwrap_or_default(),
        sha256: decisions::manifest_sha256(found).unwrap_or_default(),
        items: shown,
        stopped,
        activate,
        names_hosts: manifest.grants.dynamic_hosts,
    }
}

#[cfg(test)]
mod tests;
