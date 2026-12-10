// SPDX-License-Identifier: AGPL-3.0-or-later

//! The suggested privacy policy texts cached in the policy page's meta, as
//! `WP_Privacy_Policy_Content` keeps them: the Privacy Policy Guide's view
//! caches core's text (`get_suggested_policy_text()`), and each admin
//! screen after keeps whether the texts changed since (`text_change_check()`
//! on `admin_init`). Core's text is the only one HyScribe adds, as no
//! plugin adds one.

use hyscribe_admin::posts::PostsSite;
use hyscribe_admin::settings_more::policy_text;
use hyscribe_db::{DbError, Write};
use hyscribe_phpser::{Key, Maybe, Value, maybe_unserialize};
use hyscribe_write::Error;
use hyscribe_write::options::{Autoload, Meta, add_metadata, update_option};

use super::{Admin, only_argument};

/// The policy page's meta key of the cached texts.
const CACHE: &str = "_wp_suggested_privacy_policy_content";
/// The option `text_change_check()` keeps its state in.
const CHANGED: &str = "_wp_suggested_policy_text_has_changed";
/// `__( 'WordPress' )`, the name core's text is added under.
const CORE: &[u8] = b"WordPress";

/// What a view writes of the cache.
#[derive(Default)]
pub(super) struct Policy {
    /// `text_change_check()`'s state, when the option keeps another.
    pub(super) changed: Option<&'static str>,
    /// The policy page whose empty cache the guide fills with core's text,
    /// and that text.
    pub(super) cache: Option<(u64, Vec<u8>)>,
}

impl Policy {
    /// What the view writes: `admin_init`'s check on every screen, and the
    /// cache on the guide's (`guide`).
    pub(super) fn plan(admin: &Admin, guide: bool) -> Policy {
        Policy {
            changed: text_change_check(admin),
            cache: guide
                .then(|| cached(admin))
                .flatten()
                .flatten()
                .map(|id| (id, core_text(admin))),
        }
    }

    /// Whether the view writes at all.
    pub(super) fn writes(&self) -> bool {
        self.changed.is_some() || self.cache.is_some()
    }

    /// The writes, in PHP's order: `admin_init` before the guide's.
    pub(super) async fn write(&self, write: &mut Write<'_>, now: i64) -> Result<(), Error> {
        if let Some(state) = self.changed {
            let state = Value::String(state.as_bytes().to_vec());
            update_option(write, CHANGED, &state, Some(Autoload::Off)).await?;
        }
        if let Some((id, text)) = &self.cache {
            add_core_text(write, *id, text, now).await?;
        }
        Ok(())
    }
}

/// `(int) get_option( 'wp_page_for_privacy_policy' )`.
fn page_id(admin: &Admin) -> i64 {
    PostsSite::option(admin, "wp_page_for_privacy_policy")
        .map_or(0, |id| Value::String(id).to_int())
}

/// The policy page, when one is set. A negative id names no post, so
/// `current_user_can( 'edit_post' )` refuses it.
fn page(admin: &Admin) -> Option<u64> {
    u64::try_from(page_id(admin)).ok().filter(|id| *id != 0)
}

/// Core's text with the site's address.
fn core_text(admin: &Admin) -> Vec<u8> {
    policy_text(admin).into_bytes()
}

/// Whether the query asks `options-privacy.php` for the guide: `tab` as its
/// only argument, `policyguide`.
pub(super) fn is_guide(query: &str) -> bool {
    only_argument(query, "tab").flatten().as_deref() == Some("policyguide")
}

/// A cached entry's name and text, if it is an array, and whether it was
/// removed or updated.
struct Entry {
    name: Option<Vec<u8>>,
    text: Option<Vec<u8>>,
    removed: bool,
    updated: bool,
}

fn entry(raw: &[u8]) -> Option<Entry> {
    let Maybe::Value(value @ Value::Array(_)) = maybe_unserialize(raw) else {
        return None;
    };
    let field = |name| value.get_str(name).map(Value::to_php_string);
    // `! empty( $data[ $name ] )`.
    let flag = |name| value.get_str(name).is_some_and(|flag| !flag.is_empty());
    Some(Entry {
        name: field("plugin_name"),
        text: field("policy_text"),
        removed: flag("removed"),
        updated: flag("updated"),
    })
}

/// Whether `entry` is core's text as HyScribe caches it.
fn is_core(entry: &Entry, text: &[u8]) -> bool {
    entry.name.as_deref() == Some(CORE) && entry.text.as_deref() == Some(text)
}

/// The policy page's cached entries, as stored.
fn entries(admin: &Admin, id: u64) -> Vec<Vec<u8>> {
    admin
        .reads
        .reads
        .wait(admin.site.db.post_meta_all(id, CACHE))
}

/// `text_change_check()`: once the policy page caches texts, the state to
/// keep when the user may edit that page and the option keeps another.
fn text_change_check(admin: &Admin) -> Option<&'static str> {
    let id = page(admin)?;
    if !admin.can_for("edit_post", id) {
        return None;
    }
    let old = entries(admin, id);
    if old.is_empty() {
        return None;
    }
    let text = core_text(admin);
    let kept: Vec<Entry> = old
        .iter()
        .filter_map(|raw| entry(raw))
        .filter(|entry| !entry.removed)
        .collect();
    let same = matches!(&kept[..], [only] if is_core(only, &text));
    let state = if same { "not-changed" } else { "changed" };
    let cached = PostsSite::option(admin, CHANGED);
    (cached.as_deref() != Some(state.as_bytes())).then_some(state)
}

/// The guide's view of the cache: `None` when it holds what HyScribe does
/// not keep or show as PHP would (other texts, another version's, a removed
/// one, an updated one, whose badge PHP prints), or when the page id is
/// negative (PHP's meta functions take its `absint()`), else the policy page
/// whose empty cache the view fills.
pub(super) fn cached(admin: &Admin) -> Option<Option<u64>> {
    let id = page_id(admin);
    if id == 0 {
        return Some(None);
    }
    let id = u64::try_from(id).ok()?;
    let old = entries(admin, id);
    let text = core_text(admin);
    match &old[..] {
        [] => Some(Some(id)),
        [raw] => entry(raw)
            .filter(|entry| is_core(entry, &text) && !entry.removed && !entry.updated)
            .map(|_| None),
        _ => None,
    }
}

/// `add_post_meta()` of core's text, added `now`, as
/// `get_suggested_policy_text()` caches it.
async fn add_core_text(
    write: &mut Write<'_>,
    id: u64,
    text: &[u8],
    now: i64,
) -> Result<(), DbError> {
    let field = |name: &str, value| (Key::String(name.as_bytes().to_vec()), value);
    let data = Value::Array(vec![
        field("plugin_name", Value::String(CORE.to_vec())),
        field("policy_text", Value::String(text.to_vec())),
        field("added", Value::Int(now)),
    ]);
    add_metadata(write, Meta::Post, id, CACHE, &data, false).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
