// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post comments form block with `comment_form()`: a visitor's fields
//! filled from the commenter cookies, or a logged in user's greeting.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::{Comment, Post};
use hyscribe_phpser::{is_empty_string, remove_query_arg, urlencode};

use super::{Block, Context, align_link_classes, comment_author, comments_open, wp_login_url};
use crate::site::LoggedIn;
use crate::template::replace;

const REQUIRED: &str = " <span class=\"required\">*</span>";

/// `wp_required_field_message()`, after a space.
const REQUIRED_TEXT: &str = " <span class=\"required-field-message\">Required fields are marked <span class=\"required\">*</span></span>";

/// How a comment form looks: the reply title and its wrapper, and the
/// submit field's classes, which a block theme's filters change.
pub(crate) struct Look<'a> {
    pub(crate) title: &'a str,
    pub(crate) title_before: &'a str,
    pub(crate) title_after: &'a str,
    pub(crate) submit_field: &'a str,
    pub(crate) submit_class: &'a str,
}

/// `comment_form()`'s default reply title wrapper.
pub(crate) const TITLE: (&str, &str) = (
    "<h3 id=\"reply-title\" class=\"comment-reply-title\">",
    "</h3>",
);

/// `comment_form()`'s default reply title.
pub(crate) const REPLY: &str = "Leave a Reply";

/// The block's form.
const BLOCK: Look<'static> = Look {
    title: REPLY,
    title_before: TITLE.0,
    title_after: TITLE.1,
    submit_field: "form-submit wp-block-button",
    submit_class: "wp-block-button__link wp-element-button",
};

/// `render_block_core_post_comments_form()`.
pub(super) fn post_comments_form(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let Some(post_id) = context.post_id else {
        return Vec::new();
    };
    let post = context.site.post(post_id);
    // post_password_required(): the password cookie is not read.
    if post.as_ref().is_some_and(|post| !post.password.is_empty()) {
        return Vec::new();
    }
    let classes = align_link_classes(block, vec![b"comment-respond".to_vec()]);
    let wrapper = block.wrapper(context, &classes);
    let Some(post) = post.filter(|post| comments_open(context, post)) else {
        return Vec::new();
    };
    replace(
        &comment_form(context, &post, &BLOCK),
        b"class=\"comment-respond\"",
        wrapper.as_bytes(),
    )
}

/// `comment_form()` of the legacy comments template: the form of a post
/// that takes comments, whose submit button also has the class `submit`.
pub(super) fn legacy_comment_form(context: &Context<'_>, post: &Post) -> Vec<u8> {
    let look = Look {
        submit_class: "submit wp-block-button__link wp-element-button",
        ..BLOCK
    };
    open_comment_form(context, post, &look)
}

/// `comment_form()` of a post that takes comments, nothing otherwise.
pub(crate) fn open_comment_form(context: &Context<'_>, post: &Post, look: &Look<'_>) -> Vec<u8> {
    if comments_open(context, post) {
        comment_form(context, post, look)
    } else {
        Vec::new()
    }
}

/// `comment_form( $args, $post )` in HTML5, as `look` has it.
fn comment_form(context: &Context<'_>, post: &Post, look: &Look<'_>) -> Vec<u8> {
    let truthy = |name| {
        context
            .site
            .option(name)
            .is_some_and(|v| !is_empty_string(&v))
    };
    let reply = reply_to(context, post);
    let mut form = String::from("\t<div id=\"respond\" class=\"comment-respond\">\n\t\t");
    form.push_str(look.title_before);
    // comment_form_title()
    match &reply {
        Some(comment) => form.push_str(&format!(
            "Leave a Reply to <a href=\"#comment-{}\">{}</a>",
            comment.id,
            String::from_utf8_lossy(&comment_author(context, comment))
        )),
        None => form.push_str(look.title),
    }
    if truthy("thread_comments") {
        // get_cancel_comment_reply_link()
        let link = remove_query_arg(
            &[b"replytocom", b"unapproved", b"moderation-hash"],
            &context.request.uri,
        );
        // It reads the global post, not the form's.
        let global = context.global_post();
        let style = if global.is_some_and(|post| reply_to(context, &post).is_some()) {
            ""
        } else {
            " style=\"display:none;\""
        };
        form.push_str(&format!(
            " <small><a rel=\"nofollow\" id=\"cancel-comment-reply-link\" href=\"{}#respond\"{style}>Cancel reply</a></small>",
            String::from_utf8_lossy(&esc_url(&link))
        ));
    }
    form.push_str(look.title_after);
    // wp_comment_form_unfiltered_html_nonce() reads the global post.
    let global = context.global_post().map_or(0, |post| post.id);
    let user = context.site.logged_in(global);
    if user.is_none() && truthy("comment_registration") {
        let login = wp_login_url(context, &context.permalink(post));
        form.push_str(&format!(
            "<p class=\"must-log-in\">You must be <a href=\"{}\">logged in</a> to post a comment.</p>",
            String::from_utf8_lossy(&login)
        ));
    } else {
        let visitor = Visitor {
            required: truthy("require_name_email"),
            cookies: truthy("show_comments_cookies_opt_in"),
        };
        let who = user.as_ref().ok_or(visitor);
        form.push_str(&fields(context, post, reply.as_ref(), who, look));
    }
    form.push_str("\t</div><!-- #respond -->\n\t");
    form.into_bytes()
}

/// What a visitor's form asks: whether the name and email are required,
/// and whether it offers to save them in cookies.
struct Visitor {
    required: bool,
    cookies: bool,
}

/// The `<form>`, with the notes or the logged in user's greeting, the
/// fields, the submit field and what the `comment_form` action prints.
fn fields(
    context: &Context<'_>,
    post: &Post,
    reply: Option<&Comment>,
    who: Result<&LoggedIn, Visitor>,
    look: &Look<'_>,
) -> String {
    let action = esc_url(&context.site_url(b"/wp-comments-post.php"));
    let mut form = format!(
        "<form action=\"{}\" method=\"post\" id=\"commentform\" class=\"comment-form\">",
        String::from_utf8_lossy(&action)
    );
    match &who {
        Ok(user) => form.push_str(&logged_in_as(context, post, user)),
        Err(_) => form.push_str(&format!("<p class=\"comment-notes\"><span id=\"email-notes\">Your email address will not be published.</span>{REQUIRED_TEXT}</p>")),
    }
    form.push_str(&format!(
        "<p class=\"comment-form-comment\"><label for=\"comment\">Comment{REQUIRED}</label> <textarea id=\"comment\" name=\"comment\" cols=\"45\" rows=\"8\" maxlength=\"65525\" required></textarea></p>"
    ));
    if let Err(visitor) = &who {
        form.push_str(&visitor_fields(context, visitor));
    }
    // The submit field, with get_comment_id_fields().
    form.push_str(&format!(
        "<p class=\"{}\"><input name=\"submit\" type=\"submit\" id=\"submit\" class=\"{}\" value=\"Post Comment\" /> <input type='hidden' name='comment_post_ID' value='{}' id='comment_post_ID' />\n<input type='hidden' name='comment_parent' id='comment_parent' value='{}' />\n</p>",
        look.submit_field,
        look.submit_class,
        post.id,
        reply.map_or(0, |comment| comment.id)
    ));
    // wp_comment_form_unfiltered_html_nonce()
    if let Some(nonce) = who.ok().and_then(|user| user.unfiltered_html.as_ref()) {
        form.push_str(&format!("<input type=\"hidden\" id=\"_wp_unfiltered_html_comment_disabled\" name=\"_wp_unfiltered_html_comment_disabled\" value=\"{nonce}\" /><script>\n(function(){{if(window===window.parent){{document.getElementById('_wp_unfiltered_html_comment_disabled').name='_wp_unfiltered_html_comment';}}}})();\n//# sourceURL=wp_comment_form_unfiltered_html_nonce\n</script>\n"));
    }
    form.push_str("</form>");
    form
}

/// The `logged_in_as` argument: the user's name and the links to their
/// profile and to log out, back to the post.
fn logged_in_as(context: &Context<'_>, post: &Post, user: &LoggedIn) -> String {
    // wp_logout_url(), as wp_nonce_url() escapes it.
    let redirect = urlencode(&context.permalink(post));
    format!(
        "<p class=\"logged-in-as\">Logged in as {}. <a href=\"{}\">Edit your profile</a>. <a href=\"{}?action=logout&amp;redirect_to={}&amp;_wpnonce={}\">Log out?</a>{REQUIRED_TEXT}</p>",
        String::from_utf8_lossy(&user.name),
        String::from_utf8_lossy(&user.profile),
        String::from_utf8_lossy(&user.login),
        String::from_utf8_lossy(&redirect),
        user.logout_nonce
    )
}

/// The author, email and URL fields, and the cookies consent.
fn visitor_fields(context: &Context<'_>, visitor: &Visitor) -> String {
    let (indicator, attribute) = if visitor.required {
        (REQUIRED, " required")
    } else {
        ("", "")
    };
    let commenter = &context.request.commenter;
    let (author, email) = (esc_attr(&commenter.author), esc_attr(&commenter.email));
    let url = esc_attr(&commenter.url);
    let checked = if is_empty_string(&commenter.email) {
        ""
    } else {
        " checked"
    };
    let mut form = String::new();
    form.push_str(&format!(
        "<p class=\"comment-form-author\"><label for=\"author\">Name{indicator}</label> <input id=\"author\" name=\"author\" type=\"text\" value=\"{author}\" size=\"30\" maxlength=\"245\" autocomplete=\"name\"{attribute} /></p>\n"
    ));
    form.push_str(&format!(
        "<p class=\"comment-form-email\"><label for=\"email\">Email{indicator}</label> <input id=\"email\" name=\"email\" type=\"email\" value=\"{email}\" size=\"30\" maxlength=\"100\" aria-describedby=\"email-notes\" autocomplete=\"email\"{attribute} /></p>\n"
    ));
    form.push_str(&format!("<p class=\"comment-form-url\"><label for=\"url\">Website</label> <input id=\"url\" name=\"url\" type=\"url\" value=\"{url}\" size=\"30\" maxlength=\"200\" autocomplete=\"url\" /></p>\n"));
    if visitor.cookies {
        form.push_str(&format!("<p class=\"comment-form-cookies-consent\"><input id=\"wp-comment-cookies-consent\" name=\"wp-comment-cookies-consent\" type=\"checkbox\" value=\"yes\"{checked} /> <label for=\"wp-comment-cookies-consent\">Save my name, email, and website in this browser for the next time I comment.</label></p>\n"));
    }
    form
}

/// `_get_comment_reply_id()`: the approved comment on `post`, notes
/// included, that `$_GET['replytocom']` names.
fn reply_to(context: &Context<'_>, post: &Post) -> Option<Comment> {
    let id = context
        .request
        .get
        .get_str("replytocom")
        .filter(|id| id.is_numeric())?
        .to_int();
    context
        .site
        .comment(u64::try_from(id).ok()?)
        .filter(|comment| comment.post_id == post.id)
}

#[cfg(test)]
mod tests;
