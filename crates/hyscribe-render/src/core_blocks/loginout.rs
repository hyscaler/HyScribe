// SPDX-License-Identifier: AGPL-3.0-or-later

//! The login/out block, `render_block_core_loginout()`: `wp_loginout()`'s
//! link to log in or out, or `wp_login_form()` for a visitor. All point at
//! `wp-login.php`, which HyScribe redirects to `/hs-login`.

use hyscribe_kses::esc_url;
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Key, Value, add_query_arg, urlencode};

use super::{Block, Context};
use crate::permalinks::home_path;

/// `render_block_core_loginout()`.
pub(super) fn loginout(context: &Context<'_>, block: &Block<'_>) -> Vec<u8> {
    let set = |name| block.attribute(name).is_some_and(|v| !v.is_empty());
    let current = current_url(context);
    let login = context.site_url(b"/wp-login.php");
    let user = context.site.logged_in(context.post_id.unwrap_or_default());
    let (class, contents) = if let Some(user) = user {
        // wp_logout_url(), as wp_nonce_url() and esc_url() escape it.
        let redirect = urlencode(&current);
        let redirect = match set("redirectToCurrent") {
            true => [b"&redirect_to=", &redirect[..]].concat(),
            false => Vec::new(),
        };
        let nonce = format!("&_wpnonce={}", user.logout_nonce);
        let url = [
            &user.login,
            &b"?action=logout"[..],
            &redirect,
            nonce.as_bytes(),
        ]
        .concat();
        let href = String::from_utf8_lossy(&esc_url(&url)).into_owned();
        ("logged-in", format!("<a href=\"{href}\">Log out</a>"))
    } else if set("displayLoginAsForm") {
        ("logged-out has-login-form", login_form(&login, &current))
    } else {
        let redirect = if set("redirectToCurrent") {
            add_query_arg(
                &[(&b"redirect_to"[..], Some(&urlencode(&current)[..]))],
                &login,
            )
        } else {
            login
        };
        let href = String::from_utf8_lossy(&esc_url(&redirect)).into_owned();
        ("logged-out", format!("<a href=\"{href}\">Log in</a>"))
    };
    format!(
        "<div {}>{contents}</div>",
        block.wrapper(context, class.as_bytes())
    )
    .into_bytes()
}

/// The arguments `wp_login_form( array( 'echo' => false ) )` hands the
/// filters of its parts: its defaults and the current URL as the redirect.
fn login_args(redirect: &[u8]) -> Value {
    let text = |value: &str| Value::String(value.as_bytes().to_vec());
    let entries = [
        ("echo", Value::Bool(false)),
        ("redirect", Value::String(redirect.to_vec())),
        ("form_id", text("loginform")),
        ("label_username", text("Username or Email Address")),
        ("label_password", text("Password")),
        ("label_remember", text("Remember Me")),
        ("label_log_in", text("Log In")),
        ("id_username", text("user_login")),
        ("id_password", text("user_pass")),
        ("id_remember", text("rememberme")),
        ("id_submit", text("wp-submit")),
        ("remember", Value::Bool(true)),
        ("value_username", text("")),
        ("value_remember", Value::Bool(false)),
        ("required_username", Value::Bool(false)),
        ("required_password", Value::Bool(false)),
    ];
    let entries = entries
        .into_iter()
        .map(|(name, value)| (Key::String(name.into()), value))
        .collect();
    Value::Array(entries)
}

/// `apply_filters( $hook, '', $args )` of a part of the login form: what an
/// extension's callbacks answer, printed as it is.
fn part(hook: &str, args: &Value) -> String {
    let content = apply_filters(hook, Vec::<u8>::new(), &[args]);
    String::from_utf8_lossy(&content).into_owned()
}

/// `wp_login_form()` with its defaults, the submit button given the block
/// theme's button classes.
fn login_form(login: &[u8], redirect: &[u8]) -> String {
    let action = String::from_utf8_lossy(&esc_url(login)).into_owned();
    let args = login_args(redirect);
    let (top, middle, bottom) = (
        part("login_form_top", &args),
        part("login_form_middle", &args),
        part("login_form_bottom", &args),
    );
    let redirect = String::from_utf8_lossy(&esc_url(redirect)).into_owned();
    format!(
        "<form name=\"loginform\" id=\"loginform\" action=\"{action}\" method=\"post\">{top}\
         <p class=\"login-username\">\n\t\t\t\t<label for=\"user_login\">Username or Email Address</label>\n\t\t\t\t\
         <input type=\"text\" name=\"log\" id=\"user_login\" autocomplete=\"username\" class=\"input\" value=\"\" size=\"20\" />\n\t\t\t</p>\
         <p class=\"login-password\">\n\t\t\t\t<label for=\"user_pass\">Password</label>\n\t\t\t\t\
         <input type=\"password\" name=\"pwd\" id=\"user_pass\" autocomplete=\"current-password\" spellcheck=\"false\" class=\"input\" value=\"\" size=\"20\" />\n\t\t\t</p>{middle}\
         <p class=\"login-remember\"><label><input name=\"rememberme\" type=\"checkbox\" id=\"rememberme\" value=\"forever\" /> Remember Me</label></p>\
         <p class=\"login-submit\">\n\t\t\t\t\
         <input type=\"submit\" name=\"wp-submit\" id=\"wp-submit\" class=\"button button-primary wp-block-button__link wp-element-button\" value=\"Log In\" />\n\t\t\t\t\
         <input type=\"hidden\" name=\"redirect_to\" value=\"{redirect}\" />\n\t\t\t</p>{bottom}</form>"
    )
}

/// `( is_ssl() ? 'https://' : 'http://' ) . $_SERVER['HTTP_HOST'] .
/// $_SERVER['REQUEST_URI']`, with the scheme and host of the home URL in
/// place of the `Host` header, which the client controls.
fn current_url(context: &Context<'_>) -> Vec<u8> {
    let home = String::from_utf8_lossy(&context.site.home_url()).into_owned();
    let origin = home.strip_suffix(home_path(&home)).unwrap_or(&home);
    [origin.as_bytes(), &context.request.uri].concat()
}

#[cfg(test)]
mod tests;
