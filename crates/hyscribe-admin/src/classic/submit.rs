// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Publish box, `post_submit_meta_box()`.

use hyscribe_kses::{esc_attr, esc_textarea, esc_url};
use hyscribe_phpser::{add_query_arg, is_empty_string, rawurlencode};
use hyscribe_render::date::{self, Zone, stored_unix};
use hyscribe_render::number_format;

use super::Editor;
use crate::admin_bar::BarSite;
use crate::list_table::fill;
use crate::page::wp_admin_notice;
use crate::posts::{is_sticky, shown, touch_time};
use crate::text;

const SUBMIT: &str = include_str!("submit.html");

/// The date of a draft never given one.
const UNDATED: &str = "0000-00-00 00:00:00";

/// The buttons under the date's fields.
const DATE_BUTTONS: &str = "\n<p>\n<a href=\"#edit_timestamp\" class=\"save-timestamp hide-if-no-js button\">OK</a>\n<a href=\"#edit_timestamp\" class=\"cancel-timestamp hide-if-no-js button-cancel\">Cancel</a>\n</p>\n\t";

/// The Publish box; `revisions` is how many the post has and the ID of the
/// latest, where its Revisions box shows.
pub(super) fn submit_box(editor: &Editor, revisions: Option<(usize, u64)>) -> String {
    let (site, post) = (editor.site, editor.post);
    let status = post.status.as_str();
    let (zone, now) = site.clock();
    let scheduled = stored_unix(&post.date_gmt, Zone::Utc) > now;
    let unpublished = !["publish", "future", "private"].contains(&status);
    let of_posts = editor.kind.name == "post";
    let sticky = of_posts && is_sticky(site, post);
    let kept = |name: &str| match name {
        "sticky_post" => of_posts,
        "sticks" => of_posts && site.can("edit_others_posts"),
        "draft_button" => !["publish", "future", "pending"].contains(&status),
        "pending_button" => status == "pending" && editor.publishes,
        "viewable" => editor.kind.viewable(),
        "status_choice" => ["publish", "private"].contains(&status) || editor.publishes,
        "publish" | "private" | "future" => status == name,
        "can_publish" | "may_publish" => editor.publishes,
        "submits" | "submit_review" => !editor.publishes,
        "revisions" => revisions.is_some(),
        "can_delete" => site.can_post("delete_post", post),
        "schedules" => scheduled,
        _ => unpublished,
    };
    let private = status == "private";
    // A private post's password is not shown.
    let password = if private { &[][..] } else { &post.password };
    let (visibility, visibility_text) = if private {
        ("private", "Private")
    } else if !is_empty_string(password) {
        ("password", "Password protected")
    } else if sticky {
        ("public", "Public, Sticky")
    } else {
        ("public", "Public")
    };
    let date = |format: &str| date::format(format, &post.date, Zone::Utc);
    let stamp = match status {
        "future" => "Scheduled for: ",
        "publish" | "private" => "Published on: ",
        _ if post.date_gmt == UNDATED => "",
        _ if scheduled => "Schedule for: ",
        _ => "Publish on: ",
    };
    let stamp = if stamp.is_empty() {
        "Publish <b>immediately</b>".to_string()
    } else {
        format!("{stamp}<b>{}</b>", super::at(&date))
    };
    let undated =
        ["draft", "pending"].contains(&status) && [UNDATED, ""].contains(&&*post.date_gmt);
    let fields = touch_time((!undated).then_some(post.date.as_str()), zone, now, false);
    let checked = |choice: &str| {
        let checked = if visibility == choice {
            " checked='checked'"
        } else {
            ""
        };
        checked.to_string()
    };
    let selected = |chosen: bool| {
        let selected = if chosen { " selected='selected'" } else { "" };
        selected.to_string()
    };
    let (action, delete_text) = if site.uses_trash() {
        ("trash", "Move to Trash")
    } else {
        ("delete", "Delete permanently")
    };
    let id = post.id;
    let delete_link = BarSite::admin_url(
        site,
        &format!(
            "post.php?post={id}&amp;action={action}&amp;_wpnonce={}",
            site.nonce(&format!("{action}-post_{id}"))
        ),
    );
    let (count, latest) = revisions.unwrap_or_default();
    let latest = BarSite::admin_url(site, &format!("revision.php?revision={latest}"));
    let hook = |name| editor.printed(name);
    fill(
        &shown(SUBMIT, &kept),
        &[
            (
                "hidden",
                if private {
                    "style=\"display:none\"".into()
                } else {
                    String::new()
                },
            ),
            ("preview", text(&esc_url(editor.preview.as_bytes()))),
            ("id", id.to_string()),
            (
                "preview_text",
                if status == "publish" {
                    "Preview Changes".into()
                } else {
                    "Preview".into()
                },
            ),
            ("minor_actions", hook("post_submitbox_minor_actions")),
            ("status_text", status_text(status).into()),
            (
                "shown_status",
                match status {
                    "auto-draft" => "draft".into(),
                    status => esc_attr(status.as_bytes()),
                },
            ),
            ("pending_selected", selected(status == "pending")),
            (
                "draft_selected",
                selected(["draft", "auto-draft"].contains(&status)),
            ),
            ("visibility_text", visibility_text.into()),
            ("password", esc_attr(&esc_textarea(password))),
            ("visibility", visibility.into()),
            ("public_checked", checked("public")),
            ("password_checked", checked("password")),
            ("private_checked", checked("private")),
            (
                "revisions",
                number_format(u64::try_from(count).unwrap_or_default()),
            ),
            ("revision_link", text(&esc_url(latest.as_bytes()))),
            ("stamp", stamp),
            ("touch_time", fields + DATE_BUTTONS),
            (
                "sticky",
                if sticky { " checked='checked'" } else { "" }.into(),
            ),
            ("changeset", changeset_notice(editor)),
            ("misc_actions", hook("post_submitbox_misc_actions")),
            ("start", hook("post_submitbox_start")),
            ("delete_link", delete_link),
            ("delete_text", delete_text.into()),
        ],
    )
}

/// The notice of a draft the Customizer publishes with its changes.
fn changeset_notice(editor: &Editor) -> String {
    let uuid = editor.site.meta(editor.post, "_customize_changeset_uuid");
    let uuid = uuid.filter(|uuid| editor.post.status == "draft" && !is_empty_string(uuid));
    let Some(uuid) = uuid else {
        return String::new();
    };
    let customizer = BarSite::admin_url(editor.site, "customize.php");
    let uuid = rawurlencode(&uuid);
    let args: [(&[u8], Option<&[u8]>); 1] = [(b"changeset_uuid", Some(&uuid))];
    let link = esc_url(&add_query_arg(&args, customizer.as_bytes()));
    let message = format!(
        "This draft comes from your <a href=\"{}\">unpublished customization changes</a>. You can edit, but there is no need to publish now. It will be published automatically with those changes.",
        text(&link)
    );
    wp_admin_notice(&message, "", "notice-info notice-alt inline", true, "")
}

/// How the box names `status`: nothing for one it does not know.
fn status_text(status: &str) -> &'static str {
    match status {
        "private" => "Privately Published",
        "publish" => "Published",
        "future" => "Scheduled",
        "pending" => "Pending Review",
        "draft" | "auto-draft" => "Draft",
        _ => "",
    }
}
