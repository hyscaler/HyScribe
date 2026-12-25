// SPDX-License-Identifier: AGPL-3.0-or-later

//! The post comments form block with `comment_form()`: a visitor's fields
//! filled from the commenter cookies, or a logged in user's greeting.

use hyscribe_kses::{esc_attr, esc_url};
use hyscribe_model::hooks::{
    Core, CoreFilter, apply_filters, apply_filters_among_with, do_action_printing,
};
use hyscribe_model::{Comment, Post};
use hyscribe_phpser::{Key, Value, is_empty_string, remove_query_arg, urlencode};

use super::{Block, Context, align_link_classes, comment_author, comments_open, wp_login_url};
use crate::formatting::{expand, within};
use crate::site::LoggedIn;

const REQUIRED: &str = " <span class=\"required\">*</span>";

/// `wp_required_field_message()`, after a space.
const REQUIRED_TEXT: &str = " <span class=\"required-field-message\">Required fields are marked <span class=\"required\">*</span></span>";

/// How `comment_form()` is called: the `$args` the caller passes, and the
/// `submit_button` and `submit_field` a block theme's callback on
/// `comment_form_defaults` sets.
pub(crate) struct Look {
    pub(crate) args: Vec<(String, Value)>,
    pub(crate) block: Option<(&'static str, &'static str)>,
}

const BUTTON: &str = "<input name=\"%1$s\" type=\"submit\" id=\"%2$s\" class=\"wp-block-button__link wp-element-button\" value=\"%4$s\" />";
const LEGACY_BUTTON: &str = "<input name=\"%1$s\" type=\"submit\" id=\"%2$s\" class=\"%3$s wp-block-button__link wp-element-button\" value=\"%4$s\" />";
const BLOCK_FIELD: &str = "<p class=\"form-submit wp-block-button\">%1$s %2$s</p>";

/// The post comments form block's call.
fn block() -> Look {
    Look {
        args: Vec::new(),
        block: Some((BUTTON, BLOCK_FIELD)),
    }
}

/// `render_block_core_post_comments_form()`.
pub(super) fn post_comments_form(context: &Context<'_>, block_: &Block<'_>) -> Vec<u8> {
    let Some(post_id) = context.post_id else {
        return Vec::new();
    };
    let post = context.site.post(post_id);
    // post_password_required(): the password cookie is not read.
    if post
        .as_ref()
        .is_some_and(|post| context.password_required(post))
    {
        return Vec::new();
    }
    let classes = align_link_classes(block_, vec![b"comment-respond".to_vec()]);
    let wrapper = block_.wrapper(context, &classes);
    let form = open_comment_form(context, post.as_ref(), &block());
    // An extension's texts in the form may name the class as well.
    expand(&form, b"class=\"comment-respond\"", wrapper.as_bytes()).unwrap_or(form)
}

/// `comment_form()` of the legacy comments template.
pub(super) fn legacy_comment_form(context: &Context<'_>, post: &Post) -> Vec<u8> {
    let look = Look {
        args: Vec::new(),
        block: Some((LEGACY_BUTTON, BLOCK_FIELD)),
    };
    open_comment_form(context, Some(post), &look)
}

/// `comment_form()`: the form of a post that takes comments, what
/// `comment_form_comments_closed` prints otherwise.
pub(crate) fn open_comment_form(
    context: &Context<'_>,
    post: Option<&Post>,
    look: &Look,
) -> Vec<u8> {
    match post.filter(|post| comments_open(context, post)) {
        Some(post) => comment_form(context, post, look),
        None => do_action_printing("comment_form_comments_closed", &[], Vec::new()),
    }
}

/// A string as a hook's value.
fn text(text: impl AsRef<[u8]>) -> Value {
    Value::String(text.as_ref().to_vec())
}

/// An array of named values.
fn named(entries: Vec<(&str, Value)>) -> Vec<(Key, Value)> {
    let key = |name: &str| Key::String(name.as_bytes().to_vec());
    entries
        .into_iter()
        .map(|(name, value)| (key(name), value))
        .collect()
}

/// `$array[ $name ] = $value`.
fn put(entries: &mut Vec<(Key, Value)>, name: &str, value: Value) {
    let key = Key::String(name.as_bytes().to_vec());
    match entries.iter_mut().find(|(known, _)| *known == key) {
        Some((_, slot)) => *slot = value,
        None => entries.push((key, value)),
    }
}

/// The string `$args[ $name ]` holds.
fn arg(args: &[(Key, Value)], name: &str) -> String {
    let key = Key::String(name.as_bytes().to_vec());
    let found = args.iter().find(|(known, _)| *known == key);
    found.map_or_else(String::new, |(_, value)| {
        String::from_utf8_lossy(&value.to_php_string()).into_owned()
    })
}

/// `sprintf()` of `%s`, `%N$s` and `%%`; `template` as it is where it repeats
/// the values past what may be printed.
fn sprintf(template: &str, values: &[&str]) -> String {
    let given = template.len() + values.iter().map(|value| value.len()).sum::<usize>();
    let mut out = String::new();
    let mut next = 0;
    let mut chars = template.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(d) = chars.next_if(|d| d.is_ascii_digit() || *d == '$') {
            spec.push(d);
        }
        let position = spec.strip_suffix('$').and_then(|n| n.parse::<usize>().ok());
        match (chars.peek(), position) {
            (Some('s'), position) if spec.is_empty() || position.is_some() => {
                chars.next();
                let at = position.unwrap_or_else(|| {
                    next += 1;
                    next
                });
                let value = values.get(at.wrapping_sub(1)).copied().unwrap_or_default();
                if !within(out.len() + value.len(), given) {
                    return template.to_string();
                }
                out.push_str(value);
            }
            (Some('%'), _) if spec.is_empty() => {
                chars.next();
                out.push('%');
            }
            _ => {
                out.push('%');
                out.push_str(&spec);
            }
        }
    }
    out
}

/// `comment_form( $args, $post )` in HTML5, as `look` calls it.
fn comment_form(context: &Context<'_>, post: &Post, look: &Look) -> Vec<u8> {
    let truthy = |name| {
        context
            .site
            .option(name)
            .is_some_and(|v| !is_empty_string(&v))
    };
    let reply = reply_to(context, post);
    // wp_comment_form_unfiltered_html_nonce() reads the global post.
    let global = context.global_post().map_or(0, |post| post.id);
    let user = context.site.logged_in(global);
    let identity = user.as_ref().map_or_else(String::new, |user| {
        String::from_utf8_lossy(&user.name).into_owned()
    });
    let commenter = &context.request.commenter;
    let commenter_value = Value::Array(named(vec![
        ("comment_author", text(&commenter.author)),
        ("comment_author_email", text(&commenter.email)),
        ("comment_author_url", text(&commenter.url)),
    ]));
    let visitor = Visitor {
        required: truthy("require_name_email"),
        cookies: truthy("show_comments_cookies_opt_in"),
    };
    let original = visitor_fields(context, &visitor);
    let fields = apply_filters(
        "comment_form_default_fields",
        Value::Array(named(original.iter().map(|(n, f)| (*n, text(f))).collect())),
        &[],
    );
    let fields = fields.as_array().map(<[_]>::to_vec).unwrap_or_default();
    let defaults = defaults(context, post, (&fields, user.as_ref()));
    let mut args = parsed_args(&defaults, look);
    // Fields the caller gives still carry the cookies consent.
    let given_fields = look.args.iter().any(|(name, _)| name == "fields");
    let cookies = original.iter().find(|(name, _)| *name == "cookies");
    if let (true, Some((_, consent))) = (given_fields, cookies) {
        let mut fields = args_fields(&args);
        if !fields
            .iter()
            .any(|(key, _)| *key == Key::String(b"cookies".to_vec()))
        {
            fields.push((Key::String(b"cookies".to_vec()), text(consent)));
            put(&mut args, "fields", Value::Array(fields));
        }
    }
    // `aria-describedby` goes where the notes it names are gone.
    if !arg(&args, "comment_notes_before").contains("id=\"email-notes\"") {
        let mut fields = args_fields(&args);
        if let Some(email) = fields
            .iter_mut()
            .find(|(k, _)| *k == Key::String(b"email".to_vec()))
        {
            let plain = String::from_utf8_lossy(&email.1.to_php_string())
                .replace(" aria-describedby=\"email-notes\"", "");
            email.1 = text(plain);
            put(&mut args, "fields", Value::Array(fields));
        }
    }
    let mut form = do_action_printing("comment_form_before", &[], Vec::new());
    let class = esc_attr(arg(&args, "class_container").as_bytes());
    form.extend(format!("\t<div id=\"respond\" class=\"{class}\">\n\t\t").into_bytes());
    let mut html = arg(&args, "title_reply_before");
    html.push_str(&reply_title(context, &args, reply.as_ref()));
    if truthy("thread_comments") {
        html.push_str(&arg(&args, "cancel_reply_before"));
        html.push_str(&cancel_link(context, &arg(&args, "cancel_reply_link")));
        html.push_str(&arg(&args, "cancel_reply_after"));
    }
    html.push_str(&arg(&args, "title_reply_after"));
    form.extend(html.into_bytes());
    if user.is_none() && truthy("comment_registration") {
        form.extend(arg(&args, "must_log_in").into_bytes());
        form.extend(do_action_printing(
            "comment_form_must_log_in_after",
            &[],
            Vec::new(),
        ));
    } else {
        let inside = form_inside(
            (post, reply.as_ref()),
            &args,
            (&commenter_value, &identity, user.as_ref(), &original),
        );
        form.extend(inside);
    }
    form.extend(b"\t</div><!-- #respond -->\n\t");
    form.extend(do_action_printing("comment_form_after", &[], Vec::new()));
    form
}

fn args_fields(args: &[(Key, Value)]) -> Vec<(Key, Value)> {
    let key = Key::String(b"fields".to_vec());
    let found = args.iter().find(|(known, _)| *known == key);
    found
        .and_then(|(_, value)| value.as_array())
        .map(<[_]>::to_vec)
        .unwrap_or_default()
}

/// `array_merge( $defaults, wp_parse_args( $args, apply_filters(
/// 'comment_form_defaults', $defaults ) ) )`.
fn parsed_args(defaults: &[(Key, Value)], look: &Look) -> Vec<(Key, Value)> {
    let mut core: Vec<CoreFilter<'_>> = Vec::new();
    if let Some((button, field)) = look.block {
        core.push((
            10,
            Box::new(move |value: Value| {
                // The host keeps the filtered value an array.
                let mut entries = value.as_array().map(<[_]>::to_vec).unwrap_or_default();
                put(&mut entries, "submit_button", text(button));
                put(&mut entries, "submit_field", text(field));
                Value::Array(entries)
            }),
        ));
    }
    let filtered = apply_filters_among_with(
        "comment_form_defaults",
        Value::Array(defaults.to_vec()),
        Vec::new,
        core,
    );
    let mut args = defaults.to_vec();
    for (key, value) in filtered.as_array().unwrap_or_default() {
        match args.iter_mut().find(|(known, _)| known == key) {
            Some((_, slot)) => *slot = value.clone(),
            None => args.push((key.clone(), value.clone())),
        }
    }
    put(&mut args, "format", text("html5"));
    for (name, value) in &look.args {
        put(&mut args, name, value.clone());
    }
    args
}

/// `comment_form()`'s default arguments.
fn defaults(
    context: &Context<'_>,
    post: &Post,
    (fields, user): (&[(Key, Value)], Option<&LoggedIn>),
) -> Vec<(Key, Value)> {
    let required = " <span class=\"required\">*</span>";
    let logged_in_as = user.map_or_else(String::new, |user| logged_in_as(context, post, user));
    let login = wp_login_url(context, &context.permalink(post));
    named(vec![
        ("fields", Value::Array(fields.to_vec())),
        (
            "comment_field",
            text(format!(
                "<p class=\"comment-form-comment\"><label for=\"comment\">Comment{required}</label> <textarea id=\"comment\" name=\"comment\" cols=\"45\" rows=\"8\" maxlength=\"65525\" required></textarea></p>"
            )),
        ),
        (
            "must_log_in",
            text(format!(
                "<p class=\"must-log-in\">You must be <a href=\"{}\">logged in</a> to post a comment.</p>",
                String::from_utf8_lossy(&login)
            )),
        ),
        ("logged_in_as", text(logged_in_as)),
        (
            "comment_notes_before",
            text(format!(
                "<p class=\"comment-notes\"><span id=\"email-notes\">Your email address will not be published.</span>{REQUIRED_TEXT}</p>"
            )),
        ),
        ("comment_notes_after", text("")),
        ("action", text(context.site_url(b"/wp-comments-post.php"))),
        ("novalidate", Value::Bool(false)),
        ("id_form", text("commentform")),
        ("id_submit", text("submit")),
        ("class_container", text("comment-respond")),
        ("class_form", text("comment-form")),
        ("class_submit", text("submit")),
        ("name_submit", text("submit")),
        ("title_reply", text("Leave a Reply")),
        ("title_reply_to", text("Leave a Reply to %s")),
        (
            "title_reply_before",
            text("<h3 id=\"reply-title\" class=\"comment-reply-title\">"),
        ),
        ("title_reply_after", text("</h3>")),
        ("cancel_reply_before", text(" <small>")),
        ("cancel_reply_after", text("</small>")),
        ("cancel_reply_link", text("Cancel reply")),
        ("label_submit", text("Post Comment")),
        (
            "submit_button",
            text(
                "<input name=\"%1$s\" type=\"submit\" id=\"%2$s\" class=\"%3$s\" value=\"%4$s\" />",
            ),
        ),
        (
            "submit_field",
            text("<p class=\"form-submit\">%1$s %2$s</p>"),
        ),
        ("format", text("xhtml")),
    ])
}

/// `comment_form_title()`.
fn reply_title(context: &Context<'_>, args: &[(Key, Value)], reply: Option<&Comment>) -> String {
    match reply {
        Some(comment) => {
            let author = format!(
                "<a href=\"#comment-{}\">{}</a>",
                comment.id,
                String::from_utf8_lossy(&comment_author(context, comment))
            );
            sprintf(&arg(args, "title_reply_to"), &[&author])
        }
        None => arg(args, "title_reply"),
    }
}

/// `get_cancel_comment_reply_link()`.
fn cancel_link(context: &Context<'_>, label: &str) -> String {
    let label = if label.is_empty() {
        "Click here to cancel reply."
    } else {
        label
    };
    let link = remove_query_arg(
        &[b"replytocom", b"unapproved", b"moderation-hash"],
        &context.request.uri,
    );
    // It reads the global post, not the form's: the loop's current post
    // while a loop runs (a classic theme's or a query block's), else the
    // main query's.
    let looped = crate::global::global()
        .filter(|global| global.in_the_loop)
        .and_then(|global| global.post);
    let global = looped
        .and_then(|id| context.site.post(id))
        .or_else(|| context.global_post());
    let style = if global.is_some_and(|post| reply_to(context, &post).is_some()) {
        ""
    } else {
        " style=\"display:none;\""
    };
    let url = format!("{}#respond", String::from_utf8_lossy(&esc_url(&link)));
    let html = format!(
        "<a rel=\"nofollow\" id=\"cancel-comment-reply-link\" href=\"{url}\"{style}>{label}</a>"
    );
    apply_filters(
        "cancel_comment_reply_link",
        html,
        &[&url, &label.to_string()],
    )
}

/// What a visitor's form asks: whether the name and email are required,
/// and whether it offers to save them in cookies.
struct Visitor {
    required: bool,
    cookies: bool,
}

/// The `<form>`: what `comment_form_top` prints, the greeting or notes, the
/// fields, the submit field and what the `comment_form` action prints.
fn form_inside(
    (post, reply): (&Post, Option<&Comment>),
    args: &[(Key, Value)],
    (commenter, identity, user, original): (
        &Value,
        &String,
        Option<&LoggedIn>,
        &[(&'static str, String)],
    ),
) -> Vec<u8> {
    let novalidate = args
        .iter()
        .find(|(key, _)| *key == Key::String(b"novalidate".to_vec()))
        .is_some_and(|(_, value)| !value.is_empty());
    let attr = |name: &str| esc_attr(arg(args, name).as_bytes());
    let action = esc_url(arg(args, "action").as_bytes());
    let mut form = format!(
        "<form action=\"{}\" method=\"post\" id=\"{}\" class=\"{}\"{}>",
        String::from_utf8_lossy(&action),
        attr("id_form"),
        attr("class_form"),
        if novalidate { " novalidate" } else { "" }
    )
    .into_bytes();
    form.extend(do_action_printing("comment_form_top", &[], Vec::new()));
    if user.is_some() {
        let logged = apply_filters(
            "comment_form_logged_in",
            arg(args, "logged_in_as"),
            &[commenter, identity],
        );
        form.extend(logged.into_bytes());
        form.extend(do_action_printing(
            "comment_form_logged_in_after",
            &[commenter, identity],
            Vec::new(),
        ));
    } else {
        form.extend(arg(args, "comment_notes_before").into_bytes());
    }
    let mut comment_fields = named(vec![("comment", text(arg(args, "comment_field")))]);
    for (key, value) in args_fields(args) {
        if !comment_fields.iter().any(|(known, _)| *known == key) {
            comment_fields.push((key, value));
        }
    }
    let comment_fields = apply_filters("comment_form_fields", Value::Array(comment_fields), &[]);
    let comment_fields = comment_fields.as_array().unwrap_or_default();
    let names: Vec<String> = comment_fields
        .iter()
        .map(|(key, _)| String::from_utf8_lossy(&key.to_php_string()).into_owned())
        .filter(|name| name != "comment")
        .collect();
    for (key, field) in comment_fields {
        let name = String::from_utf8_lossy(&key.to_php_string()).into_owned();
        let field = String::from_utf8_lossy(&field.to_php_string()).into_owned();
        if name == "comment" {
            form.extend(apply_filters("comment_form_field_comment", field, &[]).into_bytes());
            form.extend(arg(args, "comment_notes_after").into_bytes());
        } else if user.is_none() || !original.iter().any(|(known, _)| *known == name) {
            if names.first() == Some(&name) {
                form.extend(do_action_printing(
                    "comment_form_before_fields",
                    &[],
                    Vec::new(),
                ));
            }
            let filtered = apply_filters(&format!("comment_form_field_{name}"), field, &[]);
            form.extend(format!("{filtered}\n").into_bytes());
            if names.last() == Some(&name) {
                form.extend(do_action_printing(
                    "comment_form_after_fields",
                    &[],
                    Vec::new(),
                ));
            }
        }
    }
    let button = sprintf(
        &arg(args, "submit_button"),
        &[
            &attr("name_submit"),
            &attr("id_submit"),
            &attr("class_submit"),
            &attr("label_submit"),
        ],
    );
    let all = Value::Array(args.to_vec());
    let button = apply_filters("comment_form_submit_button", button, &[&all]);
    let reply_id = reply.map_or(0, |comment| comment.id);
    let ids = format!(
        "<input type='hidden' name='comment_post_ID' value='{}' id='comment_post_ID' />\n<input type='hidden' name='comment_parent' id='comment_parent' value='{reply_id}' />\n",
        post.id
    );
    let ids = apply_filters(
        "comment_id_fields",
        ids,
        &[&(post.id as i64), &(reply_id as i64)],
    );
    let field = sprintf(&arg(args, "submit_field"), &[&button, &ids]);
    form.extend(apply_filters("comment_form_submit_field", field, &[&all]).into_bytes());
    // wp_comment_form_unfiltered_html_nonce()
    let nonce = user.and_then(|user| user.unfiltered_html.clone());
    let core = nonce.map(|nonce| {
        Core::at(10, move || format!("<input type=\"hidden\" id=\"_wp_unfiltered_html_comment_disabled\" name=\"_wp_unfiltered_html_comment_disabled\" value=\"{nonce}\" /><script>\n(function(){{if(window===window.parent){{document.getElementById('_wp_unfiltered_html_comment_disabled').name='_wp_unfiltered_html_comment';}}}})();\n//# sourceURL=wp_comment_form_unfiltered_html_nonce\n</script>\n").into_bytes())
    });
    form.extend(do_action_printing(
        "comment_form",
        &[&(post.id as i64)],
        core.into_iter().collect(),
    ));
    form.extend(b"</form>");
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

/// The author, email and URL fields, and the cookies consent, by name.
fn visitor_fields(context: &Context<'_>, visitor: &Visitor) -> Vec<(&'static str, String)> {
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
    let mut fields = vec![
        (
            "author",
            format!(
                "<p class=\"comment-form-author\"><label for=\"author\">Name{indicator}</label> <input id=\"author\" name=\"author\" type=\"text\" value=\"{author}\" size=\"30\" maxlength=\"245\" autocomplete=\"name\"{attribute} /></p>"
            ),
        ),
        (
            "email",
            format!(
                "<p class=\"comment-form-email\"><label for=\"email\">Email{indicator}</label> <input id=\"email\" name=\"email\" type=\"email\" value=\"{email}\" size=\"30\" maxlength=\"100\" aria-describedby=\"email-notes\" autocomplete=\"email\"{attribute} /></p>"
            ),
        ),
        (
            "url",
            format!(
                "<p class=\"comment-form-url\"><label for=\"url\">Website</label> <input id=\"url\" name=\"url\" type=\"url\" value=\"{url}\" size=\"30\" maxlength=\"200\" autocomplete=\"url\" /></p>"
            ),
        ),
    ];
    if visitor.cookies {
        fields.push(("cookies", format!("<p class=\"comment-form-cookies-consent\"><input id=\"wp-comment-cookies-consent\" name=\"wp-comment-cookies-consent\" type=\"checkbox\" value=\"yes\"{checked} /> <label for=\"wp-comment-cookies-consent\">Save my name, email, and website in this browser for the next time I comment.</label></p>")));
    }
    fields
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
