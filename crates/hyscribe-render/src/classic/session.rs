// SPDX-License-Identifier: AGPL-3.0-or-later

//! The tags of a classic theme that link to logging in and out:
//! `wp_login_url()`, `wp_registration_url()`, `wp_logout_url()`,
//! `wp_loginout()` and `wp_register()`. They point at `wp-login.php` and the
//! admin as the Login/out block does; the logout link carries the viewer's
//! own `log-out` nonce, which the site gives only for a logged in viewer.

use hyscribe_kses::{esc_html, esc_url};
use hyscribe_model::hooks::apply_filters;
use hyscribe_phpser::{Value, add_query_arg, is_empty_string, urlencode};

use super::Unserved;
use crate::site::{LoggedIn, Site};

/// `site_url( 'wp-login.php' )`.
fn login(site: &dyn Site) -> Vec<u8> {
    [
        &site.option("siteurl").unwrap_or_default()[..],
        b"/wp-login.php",
    ]
    .concat()
}

/// `$redirect` as an argument that may be left out: `empty()` is true of
/// none, null, `false`, `0`, `""` and `"0"`.
fn redirect(args: &[Value]) -> Value {
    args.first().cloned().unwrap_or(Value::String(Vec::new()))
}

/// `wp_logout_url( $redirect )` of `user`, HTML-encoded as `wp_nonce_url()`
/// leaves it, with their nonce.
fn logout_link(user: &LoggedIn, args: &[Value]) -> Vec<u8> {
    let redirect = redirect(args);
    let mut url = [&user.login[..], b"?action=logout"].concat();
    if !redirect.is_empty() {
        let encoded = urlencode(&redirect.to_php_string());
        url = add_query_arg(&[(&b"redirect_to"[..], Some(&encoded[..]))], &url);
    }
    let nonce = user.logout_nonce.as_bytes();
    let url = add_query_arg(&[(&b"_wpnonce"[..], Some(nonce))], &url);
    let url = esc_html(&url).into_bytes();
    apply_filters("logout_url", url, &[&redirect])
}

/// `wp_login_url( $redirect, $force_reauth )`.
pub(super) fn login_url(site: &dyn Site, args: &[Value]) -> Vec<u8> {
    let (redirect, reauth) = (
        redirect(args),
        args.get(1).cloned().unwrap_or(Value::Bool(false)),
    );
    let mut url = login(site);
    if !redirect.is_empty() {
        let encoded = urlencode(&redirect.to_php_string());
        url = add_query_arg(&[(&b"redirect_to"[..], Some(&encoded[..]))], &url);
    }
    if !reauth.is_empty() {
        url = add_query_arg(&[(&b"reauth"[..], Some(&b"1"[..]))], &url);
    }
    apply_filters("login_url", url, &[&redirect, &reauth])
}

/// `wp_registration_url()`.
pub(super) fn registration_url(site: &dyn Site) -> Vec<u8> {
    let url = [&login(site)[..], b"?action=register"].concat();
    apply_filters("register_url", url, &[])
}

/// `wp_logout_url( $redirect )`, HTML-encoded as `wp_nonce_url()` leaves
/// it, with the logged in viewer's nonce. A visitor's nonce is not
/// given out.
pub(super) fn logout_url(site: &dyn Site, args: &[Value]) -> Result<Vec<u8>, Unserved> {
    let user = site.logged_in(0).ok_or(Unserved)?;
    Ok(logout_link(&user, args))
}

/// `wp_loginout( $redirect, $display )`: the link, and whether it is
/// printed.
pub(crate) fn loginout(site: &dyn Site, args: &[Value]) -> (Vec<u8>, bool) {
    let display = args.get(1).is_none_or(|display| !display.is_empty());
    let (url, label) = match site.logged_in(0) {
        Some(user) => (logout_link(&user, args), "Log out"),
        None => (login_url(site, args.get(..1).unwrap_or_default()), "Log in"),
    };
    let link = [
        &b"<a href=\""[..],
        &esc_url(&url),
        b"\">",
        label.as_bytes(),
        b"</a>",
    ]
    .concat();
    (apply_filters("loginout", link, &[]), display)
}

/// `wp_register( $before, $after, $display )`: the link, and whether it
/// is printed.
pub(crate) fn register_link(site: &dyn Site, args: &[Value]) -> (Vec<u8>, bool) {
    let text = |at: usize, default: &[u8]| {
        args.get(at)
            .map_or_else(|| default.to_vec(), Value::to_php_string)
    };
    let (before, after) = (text(0, b"<li>"), text(1, b"</li>"));
    let display = args.get(2).is_none_or(|display| !display.is_empty());
    let wrap = |link: &[u8], label: &str| {
        [
            &before[..],
            b"<a href=\"",
            link,
            b"\">",
            label.as_bytes(),
            b"</a>",
            &after,
        ]
        .concat()
    };
    let link = match site.logged_in(0) {
        None => {
            let open = site.option("users_can_register");
            if open.is_some_and(|open| !is_empty_string(&open)) {
                wrap(&esc_url(&registration_url(site)), "Register")
            } else {
                Vec::new()
            }
        }
        Some(user) if user.read => wrap(&user.admin, "Site Admin"),
        Some(_) => Vec::new(),
    };
    (apply_filters("register", link, &[]), display)
}
