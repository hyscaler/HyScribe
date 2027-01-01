// SPDX-License-Identifier: AGPL-3.0-or-later

//! The personal data forms run before the list expires old requests.
//! The table's actions run afterwards, even on a Retry submission.

use hyscribe_admin::actions::Asked;
use hyscribe_admin::tools::RequestsArgs;
use hyscribe_db::{Write, Writer};
use hyscribe_mail::{Mail, Mailer};
use hyscribe_phpser::{Value, absint, is_empty_string};
use hyscribe_render::formatting::{is_email, sanitize_text_field, sanitize_user};
use hyscribe_write::Error;
use hyscribe_write::caps::Caps;
use hyscribe_write::cron::wp_privacy_personal_data_cleanup_requests;
use hyscribe_write::posts::{Context, wp_delete_post};
use hyscribe_write::privacy::{completed_request, create_user_request, generate_user_request_key};

use super::{Acting, Mailed, Saving, act, posts, read};
use crate::mail::{MailSite, Queued};

const WHO: &str = "username_or_email_for_privacy_request";
const RETRY: &str = "privacy_action_email_retry";
const BULK: &str = "bulk_action";
const KIND: &str = "wp_send_user_request";

/// Retry and bulk resend need separate delivery counts, in form order.
#[derive(Default)]
struct Outcome {
    notices: Vec<(String, String, String, String)>,
    retry: Option<Mail>,
    resend: Vec<Mail>,
    selected: usize,
}

impl Mailed for Outcome {
    fn mailed(self, _: usize, _: usize) -> Self {
        self
    }
}

impl Outcome {
    fn notice(&mut self, code: &str, success: bool, message: &str) {
        let kind = if success { "success" } else { "error" };
        self.notices
            .push((code.into(), code.into(), message.into(), kind.into()));
    }

    fn counted(&mut self, count: usize, success: bool, what: &str, result: &str) {
        let plural = if count == 1 { "" } else { "s" };
        self.notice(BULK, success, &format!("{count} {what}{plural} {result}."));
    }

    /// Only the committed keys may leave the site.
    async fn delivered(mut self, mailer: &Mailer) -> Self {
        if let Some(mail) = self.retry.take() {
            let sent = mailer.wp_mail(mail, KIND, true).await;
            let message = if sent {
                "Confirmation request sent again successfully."
            } else {
                "Unable to send personal data export confirmation email."
            };
            self.notice(RETRY, sent, message);
            self.notices.rotate_right(1);
        }
        let mut sent = 0;
        for mail in std::mem::take(&mut self.resend) {
            sent += usize::from(mailer.wp_mail(mail, KIND, true).await);
        }
        if sent < self.selected {
            self.counted(
                self.selected - sent,
                false,
                "confirmation request",
                "failed to resend",
            );
        }
        if sent != 0 {
            self.counted(sent, true, "confirmation request", "re-sent successfully");
        }
        self
    }
}

pub(in crate::admin) async fn save(
    writer: &Writer,
    asked: &Asked<'_>,
    site: &dyn Acting,
) -> Result<RequestsArgs, Error> {
    let outcome = act(writer.begin().await, handle, asked, site).await?;
    let outcome = outcome.delivered(&site.outbox().mailer).await;
    Ok(RequestsArgs::after_action(asked, &outcome.notices))
}

fn handle<'a>(
    write: &'a mut Write<'_>,
    asked: &'a Asked<'_>,
    site: &'a dyn Acting,
) -> Saving<'a, Outcome> {
    Box::pin(async move {
        let caps = Caps::load(write, asked.user, None, site.constants()).await?;
        let ctx = read(|| posts::context(asked, site, (&caps, "user_request")));
        let mut result = Outcome::default();
        if let Some(retry) = asked.post(RETRY) {
            let first = retry.as_array().and_then(|rows| rows.first());
            let id = first.map_or(0, |(key, _)| absint(&Value::String(key.to_php_string())));
            result.retry = confirmation(write, &ctx, id).await?;
            if result.retry.is_none() {
                result.notice(RETRY, false, "Invalid personal data request.");
            }
        } else if asked.adds_request() {
            add(write, &ctx, asked, site, &mut result).await?;
        }
        wp_privacy_personal_data_cleanup_requests(write, &ctx).await?;
        let ids = asked.request_ids();
        if !ids.is_empty() {
            let action = asked.current_action(false);
            bulk(
                write,
                &ctx,
                action.as_ref().and_then(Value::as_bytes),
                ids,
                &mut result,
            )
            .await?;
        }
        Ok(result)
    })
}

/// `_wp_personal_data_handle_actions()` keeps the first errors even when
/// `wp_create_user_request()` has another of its own.
async fn add(
    write: &mut Write<'_>,
    ctx: &Context,
    asked: &Asked<'_>,
    site: &dyn Acting,
    result: &mut Outcome,
) -> Result<(), Error> {
    let field = |name| {
        sanitize_text_field(
            asked
                .post(name)
                .and_then(Value::as_bytes)
                .unwrap_or_default(),
        )
    };
    let action = field("type_of_action");
    let input = field(WHO);
    for invalid in [
        asked.post("type_of_action").is_none() || asked.post(WHO).is_none(),
        !matches!(
            action.as_slice(),
            b"export_personal_data" | b"remove_personal_data"
        ),
    ] {
        if invalid {
            result.notice("action_type", false, "Invalid personal data action.");
        }
    }
    let email = if is_email(&input) {
        input
    } else {
        let user = if !is_empty_string(&input)
            && let Some(id) = write.user_id_by_login(&sanitize_user(&input)).await?
        {
            write.user(id).await?
        } else {
            None
        };
        let Some((_, user)) = user else {
            result.notice(
                WHO,
                false,
                "Unable to add this request. A valid email address or username must be supplied.",
            );
            return Ok(());
        };
        if is_empty_string(&user.email) {
            return Ok(());
        }
        user.email
    };
    let pending = asked.post("send_confirmation_email").is_some();
    let created = create_user_request(write, ctx, &email, &action, pending).await;
    added(write, ctx, site, result, created, pending).await
}

async fn added(
    write: &mut Write<'_>,
    ctx: &Context,
    site: &dyn Acting,
    result: &mut Outcome,
    created: Result<u64, Error>,
    pending: bool,
) -> Result<(), Error> {
    match created {
        Err(Error::Refused(message)) => result.notice(WHO, false, message),
        Err(err) => return Err(err),
        Ok(0) => result.notice(WHO, false, "Unable to initiate confirmation request."),
        Ok(id) if pending => {
            // The request was just added, so it is there to be mailed.
            let mail = confirmation(write, ctx, id).await?;
            let queue = |mail| site.outbox().queue(Queued::Background(KIND, mail));
            mail.into_iter().for_each(queue);
            result.notice(WHO, true, "Confirmation request initiated successfully.");
        }
        Ok(_) => result.notice(WHO, true, "Request added successfully."),
    }
    Ok(())
}

/// `wp_send_user_request()` reads the stored address, including for a new request.
async fn confirmation(
    write: &mut Write<'_>,
    ctx: &Context,
    id: u64,
) -> Result<Option<Mail>, Error> {
    let Some(request) = write
        .post_for_update(id)
        .await?
        .filter(|post| post.post_type == "user_request")
    else {
        return Ok(None);
    };
    let key = generate_user_request_key(write, ctx, id).await?;
    let site = MailSite::read(write, &String::from_utf8_lossy(&ctx.home)).await?;
    Ok(Some(hyscribe_mail::user_request_named(
        &site.site(),
        &request.title,
        &request.name,
        id,
        key.as_bytes(),
    )))
}

/// `WP_Privacy_Requests_Table::process_bulk_action()`. A table nonce
/// must never authorize deleting a post of another type.
async fn bulk(
    write: &mut Write<'_>,
    ctx: &Context,
    action: Option<&[u8]>,
    ids: Vec<u64>,
    result: &mut Outcome,
) -> Result<(), Error> {
    let delete = match action {
        Some(b"resend") => {
            result.selected = ids.len();
            for id in ids {
                if let Some(mail) = confirmation(write, ctx, id).await? {
                    result.resend.push(mail);
                }
            }
            return Ok(());
        }
        Some(b"delete") => true,
        Some(b"complete") => false,
        _ => return Ok(()),
    };
    let total = ids.len();
    let mut count = 0;
    for id in ids {
        if write
            .post_for_update(id)
            .await?
            .is_none_or(|post| post.post_type != "user_request")
        {
            continue;
        }
        if delete {
            count += usize::from(wp_delete_post(write, ctx, id, true).await?);
        } else {
            completed_request(write, ctx, id).await?;
            count += 1;
        }
    }
    if delete {
        if count < total {
            result.counted(total - count, false, "request", "failed to delete");
        }
        if count != 0 {
            result.counted(count, true, "request", "deleted successfully");
        }
    } else {
        result.counted(count, true, "request", "marked as complete");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
