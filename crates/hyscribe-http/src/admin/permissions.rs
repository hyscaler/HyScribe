// SPDX-License-Identifier: AGPL-3.0-or-later

//! The permissions screen of an installed plugin or theme (ADR 0032): its
//! page, and its save, which records the decisions in its folder. Approving
//! a permission takes the user's password, checked as a login checks it.

use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::Path;

use axum::http::StatusCode;
use axum::response::Response;
use hyscribe_admin::actions::{self, Asked};
use hyscribe_admin::admin_bar::BarSite;
use hyscribe_admin::login::Site as LoginSite;
use hyscribe_admin::menu::MenuUser;
use hyscribe_admin::page::Request;
use hyscribe_admin::plugin_permissions::{
    Permission, Permissions, Said, Standing, Whose, nonce_action, plugin_permissions, url,
};
use hyscribe_admin::posts::{Answer, PostsSite};
use hyscribe_admin::users::UsersSite;
use hyscribe_ext::decisions::{self, Decision, State};
use hyscribe_ext::installed::{self, Installed};
use hyscribe_ext::items;
use hyscribe_ext::manifest::Kind;
use hyscribe_phpser::{Value, urlencode};

use super::install::password_matches;
use super::{Admin, died, refused, served};

/// PHP's refusal of the Plugins screen to one who may not activate plugins.
const NOT_ALLOWED: &str = "Sorry, you are not allowed to manage plugins for this site.";

/// `activate_plugin()`'s refusal of a file no plugin stands in for.
const MISSING: &str = "Plugin file does not exist.";

/// The refusals of a theme's screen: to one who may not switch themes, and
/// of a theme that is not installed, as PHP words it.
const NOT_THEMES: &str = "Sorry, you are not allowed to switch themes for this site.";
const NO_THEME: &str = "The requested theme does not exist.";

/// Why a save that approves is refused without the user's password.
const NOT_YOURS: &str = "the password is not yours";

/// Why a save is refused when the page an option holds is not the one the
/// form showed.
const PAGE_MOVED: &str =
    "a page's option holds another page than the form showed: look at the permissions again";

/// Why a save is refused when the earlier decisions the form showed no
/// longer read: it would decide anew what it only meant to keep.
const LOST: &str = "the record of earlier decisions no longer reads: look at the permissions again";

/// The installed extension `whose` names, and the folder it is in.
fn found<'a>(admin: &'a Admin, whose: &Whose) -> Option<(&'a Path, Installed)> {
    let runtime = admin.site.extensions.as_deref()?;
    let (folder, found) = match whose {
        Whose::Plugin(file) => (runtime.plugins(), installed::find(runtime.plugins(), file)),
        Whose::Theme(id) => (
            runtime.themes(),
            installed::read(runtime.themes(), id, Kind::Theme),
        ),
    };
    Some((folder, found?))
}

/// The screen, or its save when `post`, of the theme `$_GET['theme']` names
/// when `kind` says so, else of the plugin `$_GET['plugin']` does; `client`
/// is the request's, whose password checks the login limits count.
pub(super) fn permissions(
    admin: &Admin,
    (asked, kind): (&Asked, Kind),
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
    let name = given(kind.word().as_bytes()).unwrap_or_default();
    let name = String::from_utf8_lossy(&name).into_owned();
    let (whose, cap, not_allowed, missing) = match kind {
        Kind::Plugin => (
            Whose::Plugin(name),
            "activate_plugins",
            NOT_ALLOWED,
            MISSING,
        ),
        Kind::Theme => (Whose::Theme(name), "switch_themes", NOT_THEMES, NO_THEME),
    };
    let activate = given(b"activate".as_slice()).is_some_and(|value| value == b"1");
    let updated = get(b"updated".as_slice()).is_some();
    if !admin.can(cap) {
        return died(admin, StatusCode::FORBIDDEN, not_allowed);
    }
    let Some((folder, found)) = found(admin, &whose) else {
        return died(admin, StatusCode::INTERNAL_SERVER_ERROR, missing);
    };
    if !post {
        let said = if updated { Said::Saved } else { Said::Nothing };
        let shown = plugin_permissions(admin, request, &listed(admin, &found, activate), said);
        return served(admin, shown);
    }
    if let Err(refusal) = actions::referer(admin, asked, &nonce_action(&whose)) {
        return refused(admin.reads.public(), refusal);
    }
    let posted = |name| {
        asked
            .post(name)
            .map(Value::to_php_string)
            .unwrap_or_default()
    };
    let (states, unread) = decisions::states(&found);
    let mut checked: BTreeSet<String> = match asked.post("approve") {
        Some(Value::Array(entries)) => entries
            .iter()
            .map(|(_, value)| String::from_utf8_lossy(&value.to_php_string()).into_owned())
            .filter(|item| {
                states.contains_key(item)
                    || (!items::added_hook(item) && items::allows(&found.manifest, item))
            })
            .collect(),
        _ => BTreeSet::new(),
    };
    // The hosts the owner typed are approved with the form's other items.
    let typed = NAMED_IN.map(|(field, key)| {
        let typed = String::from_utf8_lossy(&posted(field)).into_owned();
        (key, typed)
    });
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
    let open = states.keys().filter(|item| !approve.contains(*item));
    let mut refuse: BTreeSet<String> = open.cloned().collect();
    refuse.extend(
        hosts
            .keys()
            .filter(|item| !approve.contains(*item))
            .cloned(),
    );
    let approved = |item: &String| {
        states.get(item) == Some(&State::Approved)
            || hosts
                .get(item)
                .is_some_and(|decided| decided.decision == Decision::Approve)
    };
    let newly = approve.iter().any(|item| !approved(item));
    let sha256 = String::from_utf8_lossy(&posted("package")).into_owned();
    // The page each option holds now: what approving binds. The save is
    // refused when it differs from what the form showed, and an approval
    // whose page changed since is a new one, which asks for the password.
    let current = current_pages(admin, &found.manifest);
    let bound = decisions::bound(&found);
    let shown = shown_pages(asked);
    let pages = || {
        approve
            .iter()
            .filter(|item| item.starts_with(decisions::PAGES))
    };
    let moved = pages().any(|item| shown.get(item) != current.get(item));
    let rebound = pages().any(|item| {
        let option = item.strip_prefix(decisions::PAGES).unwrap_or_default();
        bound.get(option) != current.get(item)
    });
    let newly = newly || rebound;
    let decided = if unread.is_some() && posted("unread") != b"1" {
        Err(LOST.to_string())
    } else if moved {
        Err(PAGE_MOVED.to_string())
    } else if newly && !password_matches(admin, &posted("pwd"), client) {
        Err(NOT_YOURS.to_string())
    } else {
        let deciding = decisions::Asked {
            approve: &approve,
            refuse: &refuse,
            seen: Some(&sha256),
            user: admin.user.id,
            at: u64::try_from(admin.reads.now).unwrap_or_default(),
        };
        decisions::decide_pages((folder, kind), &found.manifest.id, deciding, &current)
    };
    let answer = match decided {
        Err(why) => {
            let found = self::found(admin, &whose).map_or(found, |(_, found)| found);
            let page = listed(admin, &found, activate);
            plugin_permissions(admin, request, &page, Said::Refused(&why))
        }
        Ok(_) => {
            let id = &found.manifest.id;
            let word = kind.word();
            eprintln!("{}", logged((word, id), admin.reads, (&approve, &refuse)));
            if let Whose::Plugin(file) = &whose {
                remake_account(admin, &found, file);
            }
            Answer::Redirect(if activate {
                let (screen, argument, name, action) = match &whose {
                    Whose::Plugin(file) => ("plugins", "plugin", file, "activate-plugin"),
                    Whose::Theme(slug) => ("themes", "stylesheet", slug, "switch-theme"),
                };
                let nonce =
                    hyscribe_admin::page::PageSite::nonce(admin, &format!("{action}_{name}"));
                let name = String::from_utf8_lossy(&urlencode(name.as_bytes())).into_owned();
                BarSite::admin_url(
                    admin,
                    &format!("{screen}.php?action=activate&{argument}={name}&_wpnonce={nonce}"),
                )
            } else {
                url(admin, &whose, false) + "&updated=1"
            })
        }
    };
    served(admin, answer)
}

/// What `manifest` is called: a theme's names only its slug.
fn called(manifest: &hyscribe_ext::Manifest) -> String {
    match manifest.kind {
        Kind::Plugin => manifest.name.clone(),
        Kind::Theme => manifest.id.clone(),
    }
}

/// The most hosts the owner names for one plugin.
const MAX_NAMED_HOSTS: usize = 64;

/// The form's fields that name hosts, with the key of the items they name.
const NAMED_IN: [(&str, &str); 2] = [
    ("new_hosts", "http.hosts"),
    ("new_redirect_hosts", "http.redirect_hosts"),
];

/// The items for the hosts typed for each key of `typed`, one on each line
/// or separated by spaces or commas: a refusal when the plugin does not ask
/// to have such hosts named, for one that is not a host name or too many.
fn new_hosts(found: &Installed, typed: &[(&str, String)]) -> Result<BTreeSet<String>, String> {
    let mut items = BTreeSet::new();
    for (key, typed) in typed {
        let words = typed.split(|c: char| c.is_whitespace() || c == ',');
        for word in words.filter(|word| !word.is_empty()) {
            let item = format!("{key}:{}", word.to_ascii_lowercase());
            if items::owner_host(&found.manifest, &item).is_none() {
                return Err(unnamed(found, key, word));
            }
            items.insert(item);
        }
    }
    let known = decisions::named_hosts(found);
    if items.len() + known.len() > MAX_NAMED_HOSTS {
        return Err(format!("no more than {MAX_NAMED_HOSTS} hosts may be named"));
    }
    Ok(items)
}

/// Why `word` is no host the owner names for `key`.
fn unnamed(found: &Installed, key: &str, word: &str) -> String {
    let grants = &found.manifest.grants;
    let redirects = key == "http.redirect_hosts";
    let asked = if redirects {
        grants.dynamic_redirects
    } else {
        grants.dynamic_hosts
    };
    if !asked {
        return format!(
            "{} names no hosts of its own to approve: it does not ask for them",
            called(&found.manifest)
        );
    }
    let two = if redirects { ", at least two" } else { "" };
    format!("{word} is not a host name: letters, digits and - in labels joined by dots{two}")
}

/// The log line of a save: the plugin or theme `id`, the user and what was
/// approved and refused.
fn logged(
    (word, id): (&str, &str),
    reads: &crate::login::LoginReads,
    (approve, refuse): (&BTreeSet<String>, &BTreeSet<String>),
) -> String {
    let user = reads.actor_for_log();
    let joined = |items: &BTreeSet<String>| match items.is_empty() {
        true => "none".to_string(),
        false => items.iter().cloned().collect::<Vec<_>>().join(", "),
    };
    format!(
        "{word} {id}: permissions decided by user {user}: approved {}; refused {}",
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

/// The page each `[templates] pages` item's option holds now, by item: `0`
/// for none or for a value that is not exactly a page's ID.
fn current_pages(admin: &Admin, manifest: &hyscribe_ext::Manifest) -> BTreeMap<String, u64> {
    let all = items::of(manifest);
    let pages = all.iter().filter_map(|item| {
        let option = item.strip_prefix(decisions::PAGES)?;
        let held = <Admin as PostsSite>::option(admin, option);
        Some((item.clone(), decisions::page_of(held.as_deref())))
    });
    pages.collect()
}

/// The page each page item was shown holding, as the form posts it back.
fn shown_pages(asked: &Asked) -> BTreeMap<String, u64> {
    let Some(Value::Array(entries)) = asked.post("page") else {
        return BTreeMap::new();
    };
    let shown = entries.iter().map(|(item, page)| {
        let item = String::from_utf8_lossy(&item.to_php_string()).into_owned();
        (item, decisions::page_of(Some(&page.to_php_string())))
    });
    shown.collect()
}

/// What a page item says: the page its option holds now, by title, or that
/// none is chosen.
fn page_words(admin: &Admin, option: &str, page: u64) -> String {
    if page == 0 {
        return format!("no page is chosen: the option {option} holds none");
    }
    let found = PostsSite::post(admin, page);
    match found.filter(|post| post.post_type == "page" && post.status == "publish") {
        Some(post) => format!(
            "{} (page {page}), the page the option {option} holds now",
            String::from_utf8_lossy(&post.title)
        ),
        None => format!("the option {option} holds {page}, which is not a published page"),
    }
}

/// The screen's view of `found`: each item with where it stands.
fn listed(admin: &Admin, found: &Installed, activate: bool) -> Permissions {
    let manifest = &found.manifest;
    let whose = match manifest.kind {
        Kind::Plugin => Whose::Plugin(manifest.replaces.clone().unwrap_or_default()),
        Kind::Theme => Whose::Theme(manifest.id.clone()),
    };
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
    let current = current_pages(admin, manifest);
    let bound = decisions::bound(found);
    let mut shown: Vec<Permission> = states
        .iter()
        .map(|(item, state)| {
            let (heading, mut words) = items::described(manifest, item).unwrap_or_default();
            let option = item.strip_prefix(decisions::PAGES);
            let page = current.get(item).copied();
            if let (Some(option), Some(page)) = (option, page) {
                words = page_words(admin, option, page);
            }
            let moved = option.is_some_and(|option| bound.get(option) != page.as_ref());
            Permission {
                item: item.clone(),
                heading,
                words,
                required: mandatory.contains(item),
                standing: match state {
                    State::Approved if moved => Standing::Changed,
                    State::Approved => Standing::Approved,
                    State::Refused => Standing::Refused,
                    State::Pending => Standing::Pending,
                },
                cautious: items::cautious(item, &holds),
                warnings: items::warnings(item),
                page,
            }
        })
        .collect();
    // The hosts the owner named, which the manifest does not list.
    for (item, decided) in decisions::named_hosts(found) {
        shown.push(Permission {
            words: items::owner_host(manifest, &item)
                .unwrap_or_default()
                .to_owned(),
            heading: items::owner_heading(&item),
            item,
            required: false,
            standing: match decided.decision {
                Decision::Approve => Standing::Approved,
                Decision::Refuse => Standing::Refused,
            },
            cautious: true,
            warnings: Vec::new(),
            page: None,
        });
    }
    let order = |heading: &str| {
        items::HEADINGS
            .iter()
            .position(|(_, named)| *named == heading)
    };
    shown.sort_by_key(|permission| order(permission.heading));
    let lost = unread.is_some();
    let stopped = match decisions::effective(found) {
        Err(why) => Some(why),
        Ok(None) => None,
        Ok(Some(_)) => unread.map(|why| format!("{why}: every permission counts as refused")),
    };
    Permissions {
        name: called(manifest),
        version: manifest.version.clone(),
        whose,
        sha256: found.sha256.clone(),
        items: shown,
        stopped,
        activate,
        names_hosts: manifest.grants.dynamic_hosts,
        names_redirects: manifest.grants.dynamic_redirects,
        unread: lost,
        notes: items::admin_scripts_note(manifest)
            .map(str::to_owned)
            .into_iter()
            .collect(),
    }
}

#[cfg(test)]
mod tests;
