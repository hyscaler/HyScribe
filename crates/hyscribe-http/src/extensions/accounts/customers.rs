// SPDX-License-Identifier: AGPL-3.0-or-later

//! Another person's account changed or deleted by a shop's staff (SDK 0.10): never one
//! that may do anything but read, whatever the person acting may do.

use std::collections::BTreeSet;
use std::sync::Arc;

use hyscribe_db::{DbError, Meta, Write};
use hyscribe_ext::NotDone;
use hyscribe_phpser::Value;
use hyscribe_write::Read;
use hyscribe_write::caps::Caps;
use hyscribe_write::users::{wp_delete_user, wp_update_user};
use tokio::runtime::Handle;

use super::{Live, Site, user_fields};
use crate::extensions::{Posting, Work, refused};
use crate::mail::{Outbox, queue_changes};

/// What a role of a customer may give: any other makes its user staff.
const LEAST: [&str; 2] = ["read", "level_0"];

/// What a write of a user found: PHP's answer, or why it is refused.
type Refused<T> = Result<T, String>;

/// Whether user `id` is there for `posting`'s user to change with `meta`,
/// which `primitive` gives: refused unless their one role is one of `roles`
/// and gives nothing but [`LEAST`].
async fn customer(
    write: &mut Write<'_>,
    posting: &Posting,
    (meta, primitive): (&str, &str),
    (id, roles): (u64, &BTreeSet<String>),
) -> Result<Refused<bool>, hyscribe_write::Error> {
    let caps = Caps::load(write, posting.user, None, posting.constants).await?;
    let may = i64::try_from(id).is_ok_and(|id| caps.can(meta, &[Value::Int(id)]));
    // A filter of map_meta_cap may take the capability away, never give it.
    if !may || !caps.holds(primitive) {
        return Ok(Err(format!("the person acting needs {primitive}")));
    }
    if write.user(id).await?.is_none() {
        return Ok(Ok(false));
    }
    let why = || format!("user {id} does not hold just one role that is a customer's");
    let Some(role) = sole_role(write, id)
        .await?
        .filter(|role| roles.contains(role))
    else {
        return Ok(Err(why()));
    };
    let held = Read::Action(write).role(&role).await?;
    let least = held.is_some_and(|held| {
        let mut on = held.iter().filter(|(_, on)| *on);
        on.all(|(cap, _)| LEAST.contains(&cap.as_str()))
    });
    Ok(least.then_some(true).ok_or_else(why))
}

/// Why the user `heir` takes nothing of user `id`'s: they are the same, or
/// there is no such user.
async fn no_heir(
    write: &mut Write<'_>,
    id: u64,
    heir: Option<u64>,
) -> Result<Option<String>, DbError> {
    let Some(heir) = heir else {
        return Ok(None);
    };
    let there = heir != id && write.user(heir).await?.is_some();
    Ok((!there).then(|| format!("what user {id} wrote cannot go to user {heir}")))
}

/// The one entry of the user's stored capabilities, if it is on: with a
/// second one, a role or a capability of their own, none.
async fn sole_role(write: &mut Write<'_>, id: u64) -> Result<Option<String>, DbError> {
    let key = format!("{}capabilities", write.prefix());
    let stored = write.meta_value(Meta::User, id, &key).await?;
    let stored = stored.and_then(|stored| hyscribe_phpser::unserialize(&stored));
    let entries = stored
        .as_ref()
        .and_then(Value::as_array)
        .unwrap_or_default();
    let [(role, on)] = entries else {
        return Ok(None);
    };
    let role = String::from_utf8(role.to_php_string()).ok();
    Ok(role.filter(|_| !on.is_empty()))
}

impl Live {
    /// The site and who is acting on user `id`'s account, never on their own.
    fn staff(&self, id: u64) -> Result<(Arc<Site>, Posting), NotDone> {
        let site = self.settled_visit()?.0;
        let user = self.current();
        if user == 0 || user == id {
            return Err(NotDone::Denied(
                "a customer's account is changed by another person, signed in".into(),
            ));
        }
        self.writes_user().map_err(NotDone::Failed)?;
        let posting = Posting::of(&site, user, self.2.admin());
        Ok((site, posting))
    }

    /// `wp_update_user()` of user `id`'s address and password, the notices
    /// sent once it is stored.
    pub(in crate::extensions) fn change_customer(
        &self,
        id: u64,
        fields: &[(String, String)],
        roles: &BTreeSet<String>,
    ) -> Result<Result<u64, String>, NotDone> {
        let (site, posting) = self.staff(id)?;
        let outbox = Outbox::new(Arc::clone(&site.mailer));
        let (data, roles) = (user_fields(id, None, fields), roles.clone());
        let update: Work<Refused<Result<_, String>>, _> = Box::new(move |write| {
            Box::pin(async move {
                let may = ("edit_user", "edit_users");
                match customer(write, &posting, may, (id, &roles)).await? {
                    Err(why) => return Ok(Err(why)),
                    Ok(false) => return Ok(Ok(Err("invalid_user_id".into()))),
                    Ok(true) => {}
                }
                match wp_update_user(write, &data).await {
                    Ok(updated) => {
                        queue_changes(write, &posting.home, &updated, &outbox).await?;
                        Ok(Ok(Ok((outbox, updated.password_changed))))
                    }
                    Err(err) => refused(Err(err)).map(Ok),
                }
            })
        });
        let updated = self.ask(update).map_err(NotDone::Failed)?;
        let updated = updated.map_err(NotDone::Denied)?;
        if let Ok((outbox, password_changed)) = &updated {
            if *password_changed {
                self.end_sessions(id);
            }
            Handle::current().block_on(outbox.send());
        }
        Ok(updated.map(|_| id))
    }

    /// `wp_delete_user()` of user `id`.
    pub(in crate::extensions) fn remove_customer(
        &self,
        id: u64,
        reassign: Option<u64>,
        roles: &BTreeSet<String>,
    ) -> Result<bool, NotDone> {
        let (site, posting) = self.staff(id)?;
        let roles = roles.clone();
        let delete: Work<Refused<Option<_>>, hyscribe_write::Error> = Box::new(move |write| {
            Box::pin(async move {
                let may = ("delete_user", "delete_users");
                match customer(write, &posting, may, (id, &roles)).await? {
                    Err(why) => return Ok(Err(why)),
                    Ok(false) => return Ok(Ok(None)),
                    Ok(true) => {}
                }
                if let Some(why) = no_heir(write, id, reassign).await? {
                    return Ok(Err(why));
                }
                let ctx = posting.context(write, false).await?;
                Ok(Ok(wp_delete_user(write, id, reassign, &ctx).await?))
            })
        });
        let deleted = self.ask(delete).map_err(NotDone::Failed)?;
        let deleted = deleted.map_err(NotDone::Denied)?;
        if let Some(files) = &deleted {
            self.end_sessions(id);
            // Only once the rows are committed.
            if let Some(uploads) = &site.uploads {
                uploads.delete(files);
            }
        }
        Ok(deleted.is_some())
    }

    /// The sessions of user `id` ended; one that cannot be removed names a
    /// password that is gone, so its cookie opens nothing.
    fn end_sessions(&self, id: u64) {
        let _ = self.10.as_ref().map(|sessions| sessions.destroy_all(id));
    }
}

#[cfg(test)]
mod tests;
