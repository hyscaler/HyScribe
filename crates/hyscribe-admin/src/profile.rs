// SPDX-License-Identifier: AGPL-3.0-or-later

//! `profile.php` and `user-edit.php`: a user's profile, the current
//! user's with `IS_PROFILE_PAGE`.

use hyscribe_kses::{esc_attr, esc_html, esc_url, esc_url_raw, parse_url};
use hyscribe_model::User;
use hyscribe_model::hooks::do_action_printing;
use hyscribe_phpser::{
    Key, Maybe, Value, absint, is_empty_string, maybe_unserialize, remove_query_arg,
};
use hyscribe_render::user_avatar;

use crate::admin_bar::{BarSite, BarView};
use crate::assets::Urls;
use crate::list_table::{checked, fill, selected, wp_nonce_field};
use crate::menu::Screen;
use crate::page::{HelpTab, Page, Request, SCHEMES, admin_page, scheme, wp_admin_notice};
use crate::posts::Answer;
use crate::text;
use crate::users::{UsersSite, dropdown_roles, role_names};

/// `wp_get_referer()` of a request to `uri` that sent the `Referer`
/// `sent`: the page the browser came from, if not this one and on the site.
pub fn wp_get_referer(site: &dyn ProfileSite, sent: Option<&str>, uri: &str) -> Option<String> {
    let sent = sent?;
    let home = BarSite::home_url(site);
    let here = format!("{}{uri}", home.strip_suffix('/').unwrap_or(&home));
    if sent == uri || sent == here {
        return None;
    }
    let valid = site.validate_redirect(sent.as_bytes(), "");
    (!valid.is_empty()).then(|| String::from_utf8_lossy(&valid).into_owned())
}

/// What the profile asks of the site beyond the users list's.
pub trait ProfileSite: UsersSite {
    /// `get_userdata( $id )` with the user's name meta; `None` for none.
    fn profile_user(&self, id: u64) -> Option<User>;
    /// `get_user_option( $name, $id )`, as stored.
    fn user_option_of(&self, id: u64, name: &str) -> Option<Vec<u8>>;
    /// `user_can( $id, $cap )`.
    fn user_can(&self, id: u64, cap: &str) -> bool;
    /// How many of a user's sessions are unexpired.
    fn sessions(&self, id: u64) -> usize;
    /// `wp_generate_password( 24 )`, the password the form offers.
    fn generated_password(&self) -> String;
    /// `wp_validate_redirect( $location, $fallback )` of an absolute
    /// `location`.
    fn validate_redirect(&self, location: &[u8], fallback: &str) -> Vec<u8>;
    /// A user's `_application_passwords` meta, as stored.
    fn application_passwords(&self, id: u64) -> Option<Vec<u8>>;
}

mod apps;

const PAGE: &str = include_str!("profile/page.html");

/// The rows of the password and its repetition.
const PASSWORDS: &str = include_str!("profile/password.html");

const HELP_OVERVIEW: &str = "<p>Your profile contains information about you (your &#8220;account&#8221;) as well as some personal options related to using HyScribe.</p><p>You can change your password, turn on keyboard shortcuts, change the color scheme of your HyScribe administration screens, and turn off the WYSIWYG (Visual) editor, among other things. You can hide the Toolbar (formerly called the Admin Bar) from the front end of your site, however it cannot be disabled on the admin screens.</p><p>You can select the language you wish to use while using the HyScribe administration screen without affecting the language site visitors see.</p><p>Your username cannot be changed, but you can use other fields to enter your real name or a nickname, and change which name to display on your posts.</p><p>You can log out of other devices, such as your phone or a public computer, by clicking the Log Out Everywhere Else button.</p><p>Required fields are indicated; the rest are optional. Profile information will only be displayed if your theme is set up to do so.</p><p>Remember to click the Update Profile button when you are finished.</p>";

const HELP_SIDEBAR: &str = "<p><strong>For more information:</strong></p><p><a href=\"https://wordpress.org/documentation/article/users-your-profile-screen/\">Documentation on User Profiles</a></p><p><a href=\"https://wordpress.org/support/forums/\">Support forums</a></p>";

/// `admin_color_scheme_picker()` without `modern`, so by name (ADR 0008),
/// the scheme shown for the stored `current` chosen.
fn color_picker(site: &dyn ProfileSite, current: &[u8]) -> String {
    let current = scheme(current).name;
    let mut out = format!(
        "<input type=\"hidden\" id=\"color-nonce\" name=\"color-nonce\" value=\"{}\" />",
        site.nonce("save-color-scheme")
    );
    for (i, scheme) in SCHEMES.iter().enumerate() {
        let name = scheme.name;
        let chosen = name == current;
        let url = if scheme.stylesheet {
            BarSite::admin_url(site, &format!("css/colors/{name}/colors.min.css"))
        } else {
            String::new()
        };
        let [base, focus, current] = scheme.icons;
        let icons = format!(
            "{{\"icons\":{{\"base\":\"{base}\",\"focus\":\"{focus}\",\"current\":\"{current}\"}}}}"
        );
        let shades: String = scheme
            .palette
            .iter()
            .enumerate()
            .map(|(i, color)| {
                format!(
                    "\t\t\t\t\t\t\t\t\t{}<div class=\"color-palette-shade\" style=\"background-color: {color}\">&nbsp;</div>\n",
                    if i > 0 { "\t" } else { "" }
                )
            })
            .collect();
        out.push_str(&format!(
            "{}\t\t\t<div class=\"color-option {}\">\n\t\t\t\t<input name=\"admin_color\" id=\"admin_color_{name}\" type=\"radio\" value=\"{name}\" {} />\n\t\t\t\t<input type=\"hidden\" class=\"css_url\" value=\"{}\" />\n\t\t\t\t<input type=\"hidden\" class=\"icon_colors\" value=\"{}\" />\n\t\t\t\t<input type=\"hidden\" class=\"menu_icon_styles\" value=\"\" />\n\t\t\t\t<label for=\"admin_color_{name}\">{}</label>\n\t\t\t\t<div class=\"color-palette\">\n{shades}\t\t\t\t\t\t\t\t\t</div>\n\t\t\t</div>\n",
            if i > 0 { "\t\t\t" } else { "" },
            if chosen { "selected" } else { "" },
            checked(chosen),
            text(&esc_url(url.as_bytes())),
            esc_attr(icons.as_bytes()),
            esc_html(scheme.label.as_bytes())
        ));
    }
    out
}

/// A personal option's check box row, opened after `open` and its lines
/// indented by `inner` more, `id` its field, checked when `on`.
fn option_row(
    class: &str,
    heading: &str,
    (open, inner): (usize, &str),
    id: &str,
    on: bool,
    label: &str,
) -> String {
    format!(
        "{}<tr class=\"{class}\">\n{inner}\t\t\t\t\t\t<th scope=\"row\">{heading}</th>\n{inner}\t\t\t\t\t\t<td>\n{inner}\t\t\t\t\t\t\t<label for=\"{id}\"><input name=\"{id}\" type=\"checkbox\" id=\"{id}\" value=\"false\" {} />\n{inner}\t\t\t\t\t\t\t\t{label}{inner}\t\t\t\t\t\t\t</label>\n{inner}\t\t\t\t\t\t</td>\n{inner}\t\t\t\t\t</tr>\n",
        "\t".repeat(open),
        checked(on)
    )
}

/// `sanitize_user_field()` in the edit context: `esc_attr()`.
fn edit(value: &[u8]) -> String {
    esc_attr(value)
}

/// The display name choices: the nickname, login, names and both orders,
/// with the current one first when it is none of them, each once.
fn display_options(user: &User, nickname: &str) -> String {
    let (first, last) = (edit(&user.first_name), edit(&user.last_name));
    let mut names = vec![nickname.to_string(), edit(&user.login)];
    let given = |name: &str| !is_empty_string(name.as_bytes());
    match (given(&first), given(&last)) {
        (true, true) => names.extend([
            first.clone(),
            last.clone(),
            format!("{first} {last}"),
            format!("{last} {first}"),
        ]),
        (true, false) => names.push(first),
        (false, true) => names.push(last),
        (false, false) => {}
    }
    let display = edit(&user.display_name);
    if !names.contains(&display) {
        names.insert(0, display.clone());
    }
    let mut unique: Vec<String> = Vec::new();
    for name in names {
        let name = text(hyscribe_phpser::php_trim(name.as_bytes()));
        if !unique.contains(&name) {
            unique.push(name);
        }
    }
    unique
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let tabs = if i == 0 { 20 } else { 17 };
            let selected = selected(*name == display);
            format!("{}<option {selected}>{name}</option>\n", "\t".repeat(tabs))
        })
        .collect()
}

/// The capabilities granted besides roles, those denied marked, as the
/// Additional Capabilities section lists them; empty when there are none.
fn additional_caps(capabilities: &[u8], roles: &[String]) -> String {
    let caps = match maybe_unserialize(capabilities) {
        Maybe::Value(Value::Array(caps)) => caps,
        _ => Vec::new(),
    };
    let own: Vec<String> = caps
        .iter()
        .filter_map(|(key, granted): &(Key, Value)| {
            let name = text(&key.to_php_string());
            if roles.contains(&name) {
                return None;
            }
            Some(if granted.is_empty() {
                format!("Denied: {name}")
            } else {
                name
            })
        })
        .collect();
    if own.is_empty() {
        return String::new();
    }
    format!(
        "\t\t\t\t\t<h2>Additional Capabilities</h2>\n\n\t\t\t\t\t<table class=\"form-table\" role=\"presentation\">\n\t\t\t\t\t\t<tr class=\"user-capabilities-wrap\">\n\t\t\t\t\t\t\t<th scope=\"row\">Capabilities</th>\n\t\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t\t{}\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t</tr>\n\t\t\t\t\t</table>\n\t\t\t\t",
        own.join(", ")
    )
}

/// The pending email change `stored` as `_new_email`: its new address and
/// the escaped link that cancels it.
fn pending_change(site: &dyn ProfileSite, stored: &[u8]) -> Option<(Value, String)> {
    let new = match maybe_unserialize(stored) {
        Maybe::Value(new @ Value::Array(_)) if !new.is_empty() => new,
        _ => return None,
    };
    let me = site.user_id();
    let url = BarSite::admin_url(site, &format!("profile.php?dismiss={me}_new_email"));
    let url = format!(
        "{url}&_wpnonce={}",
        site.nonce(&format!("dismiss-{me}_new_email"))
    );
    Some((new, text(&esc_url(url.as_bytes()))))
}

/// `new_user_email_admin_notice()`, which the profile prints under its
/// heading while a change of the user's email is pending.
fn new_email_notice(site: &dyn ProfileSite, stored: &[u8]) -> String {
    let Some((new, url)) = pending_change(site, stored) else {
        return String::new();
    };
    let email = new.get_str("newemail").map(Value::to_php_string);
    wp_admin_notice(
        &format!(
            "Your email address has not been updated yet. Please check your inbox at <code>{}</code> for a confirmation email. <a href=\"{url}\">Cancel request</a>",
            esc_html(&email.unwrap_or_default()),
        ),
        "",
        "notice-info",
        true,
        "",
    )
}

/// The notice of a pending email change `stored` as `_new_email`, with a
/// link to cancel it; none for no change or one to the `current` address.
fn pending_email(site: &dyn ProfileSite, stored: &[u8], current: &[u8]) -> String {
    let Some((new, url)) = pending_change(site, stored) else {
        return String::new();
    };
    let email = new.get_str("newemail").map(Value::to_php_string);
    if email.as_deref() == Some(current) {
        return String::new();
    }
    wp_admin_notice(
        &format!(
            "There is a pending change of your email to <code>{}</code>. <a href=\"{url}\">Cancel request</a>",
            esc_html(&email.unwrap_or_default()),
        ),
        "",
        "notice-info inline",
        true,
        "",
    )
}

/// `_get_admin_bar_pref()`: on when `stored` is unset or `true`.
fn admin_bar_pref(stored: Option<&[u8]>) -> bool {
    stored.is_none_or(|pref| pref == b"true")
}

/// What `user-edit.php` is asked, as requested.
#[derive(Default)]
pub struct EditArgs {
    /// `user_id`.
    pub user_id: Option<String>,
    /// `wp_http_referer`.
    pub referer: Option<String>,
    /// `updated` is set: the profile was saved.
    pub updated: bool,
    /// `error`, the save's failure, if given.
    pub error: Option<String>,
    /// A save of the form that was refused, shown again with its errors.
    pub refusal: Option<Refusal>,
}

/// A refused save of the form: what `$_REQUEST` held of the user and the
/// referer, where `$_GET` did not, and the messages `edit_user()` gave.
pub struct Refusal {
    /// `$_REQUEST['user_id']`.
    pub user_id: Option<String>,
    /// `$_REQUEST['wp_http_referer']`.
    pub referer: Option<String>,
    /// `$errors->get_error_messages()`, in HTML.
    pub messages: Vec<String>,
}

/// What the form is asked: its cleaned `wp_http_referer`, `(int)
/// $_GET['user_id']` if given, which the user-profile script carries, if
/// it is `profile.php`, and `IS_PROFILE_PAGE`.
struct Edit {
    referer: Vec<u8>,
    script_id: Option<i64>,
    profile_page: bool,
    profile: bool,
}

/// The notices of a save of `user`'s profile, `referer` the cleaned
/// `wp_http_referer` of the request `uri`.
fn notices(site: &dyn ProfileSite, args: &EditArgs, edit: &Edit, uri: &str) -> String {
    let (referer, profile) = (edit.referer.as_slice(), edit.profile);
    let mut out = String::new();
    if args.updated {
        let mut message = if profile {
            "<p><strong>Profile updated.</strong></p>".to_string()
        } else {
            "<p><strong>User updated.</strong></p>".to_string()
        };
        // Not back to Add User, `user-new.php` in PHP's form or hs-admin's.
        let add_user = |referer: &str| {
            referer.contains("user-new.php")
                || referer
                    .split("/hs-admin/user-new")
                    .skip(1)
                    .any(|rest| rest.is_empty() || rest.starts_with('?') || rest.starts_with('#'))
        };
        let users = |referer: &&[u8]| !referer.is_empty() && !add_user(&text(referer)) && !profile;
        if let Some(referer) = Some(referer).filter(users) {
            let mut location = esc_url_raw(referer);
            // `wp_validate_redirect()` puts a relative path in the folder of
            // the request.
            let test = location.split(|&b| b == b'?').next().unwrap_or_default();
            let relative = parse_url(test).is_some_and(|parts| {
                parts.scheme.is_none()
                    && parts.host.is_none()
                    && parts
                        .path
                        .is_some_and(|path| path.first().is_some_and(|b| *b != b'/'))
            });
            if relative {
                let path = uri.split(['?', '#']).next().unwrap_or_default();
                let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
                let dir = format!("/{}", format!("{dir}/").trim_start_matches('/'));
                location = [dir.as_bytes(), &location].concat();
            }
            let fallback = BarSite::admin_url(site, "users.php");
            let link = esc_url(&site.validate_redirect(&location, &fallback));
            message.push_str(&format!(
                "<p><a href=\"{}\">&larr; Go to Users</a></p>",
                text(&link)
            ));
        }
        out.push_str(&wp_admin_notice(
            &message,
            "message",
            "is-dismissible updated",
            false,
            "",
        ));
    }
    if let Some(error) = &args.error {
        let message = if error == "new-email" {
            "Error while saving the new email address. Please try again."
        } else {
            ""
        };
        out.push_str(&wp_admin_notice(message, "", "notice-error", true, ""));
    }
    if let Some(refusal) = &args.refusal {
        let message = refusal.messages.join("</p>\n<p>");
        out.push_str(&wp_admin_notice(&message, "", "error", true, ""));
    }
    out
}

/// Whether the profile form of user `id` can be shown: not when stored
/// application passwords of an HTTPS site are ones PHP would repair or warn of.
pub fn form_renders(site: &dyn ProfileSite, id: u64) -> bool {
    let https = Urls::site_url(site).starts_with("https://");
    apps::section(site, id, https).is_some()
}

/// `profile.php`: the current user's profile, or the user `args` name's.
pub fn profile(site: &dyn ProfileSite, args: &EditArgs, request: &Request) -> Option<Answer> {
    user_form(site, args, request, true)
}

/// `user-edit.php`: a user's profile, the current user's as on
/// `profile.php`.
pub fn user_edit(site: &dyn ProfileSite, args: &EditArgs, request: &Request) -> Option<Answer> {
    user_form(site, args, request, false)
}

/// `user-edit.php` included by `profile.php` if `profile_page`; `wp_die()`
/// for no such user or one they may not edit.
fn user_form(
    site: &dyn ProfileSite,
    args: &EditArgs,
    request: &Request,
    profile_page: bool,
) -> Option<Answer> {
    let given = |arg: &Option<String>| {
        arg.as_deref()
            .map(|text| Value::String(text.as_bytes().to_vec()))
            .filter(|value| !value.is_empty())
    };
    let me = site.user_id();
    // `$_REQUEST`, which a refused save's POST fills.
    let requested = args
        .refusal
        .as_ref()
        .map_or((&args.user_id, &args.referer), |refusal| {
            (&refusal.user_id, &refusal.referer)
        });
    let asked = given(requested.0).map_or(0, |id| absint(&id));
    let profile = profile_page || asked == me;
    // The current user's own profile is not looked up first.
    let own = asked == 0 && profile;
    let id = if own { me } else { asked };
    let user = site.profile_user(id);
    if user.is_none() && !own {
        return Some(Answer::Died("Invalid user ID."));
    }
    let user = user.unwrap_or_default();
    if !site.can_for("edit_user", id) {
        return Some(Answer::Died(
            "Sorry, you are not allowed to edit this user.",
        ));
    }
    // `sanitize_url()`, then without the arguments of an update, then under
    // hs-admin's folder: a posted `wp-admin` path names the very screen the
    // form is shown on, and the page's links lose its `.php` (ADR 0008).
    let referer = given(requested.1).map_or_else(Vec::new, |referer| {
        let referer = esc_url_raw(&referer.to_php_string());
        let referer = remove_query_arg(&[b"update", b"delete_count", b"user_id"], &referer);
        match referer.strip_prefix(b"/wp-admin/".as_slice()) {
            Some(file) => [b"/hs-admin/".as_slice(), file].concat(),
            None => referer,
        }
    });
    let script_id = args
        .user_id
        .as_deref()
        .map(|id| Value::String(id.as_bytes().to_vec()).to_int());
    let edit = Edit {
        referer,
        script_id,
        profile_page,
        profile,
    };
    let notices = notices(site, args, &edit, request.uri);
    form(site, &user, &edit, request, notices)
}

/// The user-profile script's data for `(int) $_GET['user_id']`.
pub(crate) fn profile_script(site: &dyn ProfileSite, id: i64) -> (&'static str, String) {
    (
        "user-profile",
        format!(
            "var userProfileL10n = {{\"user_id\":\"{id}\",\"nonce\":\"{}\"}};",
            site.nonce(&format!("reset-password-for-{id}"))
        ),
    )
}

/// The rows of the Account Management table after the password's: the
/// reset link and sessions of another user, or the profile's sessions.
fn account_rows(site: &dyn ProfileSite, user: &User, profile: bool) -> (String, String) {
    let sessions = site.sessions(user.id);
    if !profile {
        let name = edit(&user.display_name);
        let reset = format!(
            "\t\t\t\t\t\t\t\t<tr class=\"user-generate-reset-link-wrap hide-if-no-js\">\n\t\t\t\t\t\t\t\t\t<th>Password Reset</th>\n\t\t\t\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t\t\t\t<div class=\"generate-reset-link\">\n\t\t\t\t\t\t\t\t\t\t\t<button type=\"button\" class=\"button button-secondary\" id=\"generate-reset-link\" aria-describedby=\"generate-reset-link-description\">\n\t\t\t\t\t\t\t\t\t\t\t\tSend Reset Link\t\t\t\t\t\t\t\t\t\t\t</button>\n\t\t\t\t\t\t\t\t\t\t</div>\n\t\t\t\t\t\t\t\t\t\t<p class=\"description\" id=\"generate-reset-link-description\">\n\t\t\t\t\t\t\t\t\t\t\tSend {} a link to reset their password. This will not change their password, nor will it force a change.\t\t\t\t\t\t\t\t\t\t</p>\n\t\t\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t\t\t</tr>\n\t\t\t\t\t\t\t",
            esc_html(name.as_bytes())
        );
        let sessions = if sessions == 0 {
            String::new()
        } else {
            format!(
                "\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<tr class=\"user-sessions-wrap hide-if-no-js\">\n\t\t\t\t\t\t\t\t\t<th>Sessions</th>\n\t\t\t\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t\t\t\t<p><button type=\"button\" class=\"button\" id=\"destroy-sessions\" aria-describedby=\"sessions-description\">Log Out Everywhere</button></p>\n\t\t\t\t\t\t\t\t\t\t<p class=\"description\" id=\"sessions-description\">\n\t\t\t\t\t\t\t\t\t\t\tLog {name} out of all locations.\t\t\t\t\t\t\t\t\t\t</p>\n\t\t\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t\t\t</tr>\n"
            )
        };
        return (reset, sessions);
    }
    let sessions = match sessions {
        0 => String::new(),
        1 => "\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<tr class=\"user-sessions-wrap hide-if-no-js\">\n\t\t\t\t\t\t\t\t\t<th>Sessions</th>\n\t\t\t\t\t\t\t\t\t<td aria-live=\"assertive\">\n\t\t\t\t\t\t\t\t\t\t<div class=\"destroy-sessions\"><button type=\"button\" disabled class=\"button\" aria-describedby=\"sessions-description\">Log Out Everywhere Else</button></div>\n\t\t\t\t\t\t\t\t\t\t<p class=\"description\" id=\"sessions-description\">\n\t\t\t\t\t\t\t\t\t\t\tYou are only logged in at this location.\t\t\t\t\t\t\t\t\t\t</p>\n\t\t\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t\t\t</tr>\n".into(),
        _ => "\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t<tr class=\"user-sessions-wrap hide-if-no-js\">\n\t\t\t\t\t\t\t\t\t<th>Sessions</th>\n\t\t\t\t\t\t\t\t\t<td aria-live=\"assertive\">\n\t\t\t\t\t\t\t\t\t\t<div class=\"destroy-sessions\"><button type=\"button\" class=\"button\" id=\"destroy-sessions\" aria-describedby=\"sessions-description\">Log Out Everywhere Else</button></div>\n\t\t\t\t\t\t\t\t\t\t<p class=\"description\" id=\"sessions-description\">\n\t\t\t\t\t\t\t\t\t\t\tDid you lose your phone or leave your account logged in at a public computer? You can log out everywhere else, and stay logged in here.\t\t\t\t\t\t\t\t\t\t</p>\n\t\t\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t\t\t</tr>\n".into(),
    };
    (String::new(), sessions)
}

/// The Role row of another user's form: the editable roles with the
/// user's first chosen, or no role.
fn role_row(roles: &[(String, String)], user_roles: &[String]) -> String {
    let role = user_roles.first().map_or("", String::as_str);
    let none = if role.is_empty() {
        " selected=\"selected\""
    } else {
        ""
    };
    format!(
        "\t\t\t\t\t\t<tr class=\"user-role-wrap\">\n\t\t\t\t\t\t\t<th><label for=\"role\">Role</label></th>\n\t\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t\t<select name=\"role\" id=\"role\">\n\t\t\t\t\t\t\t\t\t{}<option value=\"\"{none}>&mdash; No role for this site &mdash;</option>\t\t\t\t\t\t\t</select>\n\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t</tr>\n\t\t\t\t\t",
        dropdown_roles(roles, role)
    )
}

/// What tells the profile from another user's form: the heading, Add User
/// and "Switch To" links, role row and email field.
fn heading(
    site: &dyn ProfileSite,
    user: &User,
    roles: (&[(String, String)], &[String]),
    (profile, closed): (bool, bool),
) -> [String; 4] {
    let email = edit(&user.email);
    let field = if closed {
        format!(
            "<input type=\"email\" name=\"email\" id=\"email\" aria-describedby=\"email-description\" value=\"{email}\" class=\"regular-text ltr\" readonly=\"readonly\" />\n\t\t\t\t\t\t\t\t<p class=\"description\" id=\"email-description\">You are acting as this user: their email address, password and sessions are closed to you.</p>"
        )
    } else if user.id == site.user_id() {
        format!(
            "<input type=\"email\" name=\"email\" id=\"email\" aria-describedby=\"email-description\" value=\"{email}\" autocomplete=\"email\" class=\"regular-text ltr\" />\n\t\t\t\t\t\t\t\t<p class=\"description\" id=\"email-description\">\n\t\t\t\t\t\t\t\t\tIf you change this, an email will be sent at your new address to confirm it. <strong>The new address will not become active until confirmed.</strong>\t\t\t\t\t\t\t\t</p>"
        )
    } else {
        format!(
            "<input type=\"email\" name=\"email\" id=\"email\" value=\"{email}\" class=\"regular-text ltr\" />"
        )
    };
    if profile {
        return ["Profile".into(), String::new(), String::new(), field];
    }
    let add = if site.can("create_users") {
        "\t\t\t\t\t\t\t\t\t<a href=\"user-new\" class=\"page-title-action\">Add User</a>\n\t\t\t\t\t\t\t"
    } else {
        "\t\t\t\t\t\t\t"
    };
    let switch = site.switch_url(user.id).map_or(String::new(), |url| {
        format!("\t\t<a href=\"{url}\" class=\"page-title-action\">Switch To</a>\n")
    });
    let role = if site.can_for("promote_user", user.id) {
        role_row(roles.0, roles.1)
    } else {
        String::new()
    };
    [
        format!("Edit User {}", edit(&user.display_name)),
        format!("{add}{switch}"),
        role,
        field,
    ]
}

/// The Personal Options rows the form shows: the visual editor, syntax
/// highlighting, keyboard shortcuts and infinite scrolling.
fn personal_options(site: &dyn ProfileSite, id: u64, profile: bool) -> [String; 4] {
    let is = |name: &str, value: &[u8]| site.user_option_of(id, name).unwrap_or_default() == value;
    let personal = !profile || site.can("edit_posts") || site.can("edit_pages");
    let rich = if personal && is("rich_editing", b"false") {
        option_row(
            "user-rich-editing-wrap",
            "Visual Editor",
            (6, "\t"),
            "rich_editing",
            true,
            "Disable the visual editor when writing",
        ) + "\t\t\t\t\t"
    } else {
        String::new()
    };
    let syntax = if ["edit_theme_options", "edit_plugins", "edit_themes"]
        .iter()
        .any(|cap| site.user_can(id, cap))
    {
        option_row(
            "user-syntax-highlighting-wrap",
            "Syntax Highlighting",
            (10, ""),
            "syntax_highlighting",
            is("syntax_highlighting", b"false"),
            "Disable syntax highlighting when editing code",
        )
    } else {
        String::new()
    };
    let shortcuts = if personal {
        format!(
            "\t\t\t\t\t\t\t\t\t\t<tr class=\"user-comment-shortcuts-wrap\">\n\t\t\t\t\t\t<th scope=\"row\">Keyboard Shortcuts</th>\n\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t<label for=\"comment_shortcuts\">\n\t\t\t\t\t\t\t\t<input type=\"checkbox\" name=\"comment_shortcuts\" id=\"comment_shortcuts\" value=\"true\" {} />\n\t\t\t\t\t\t\t\tEnable keyboard shortcuts for comment moderation.\t\t\t\t\t\t\t</label>\n\t\t\t\t\t\t\t<a href=\"https://wordpress.org/documentation/article/keyboard-shortcuts-classic-editor/#keyboard-shortcuts-for-comments\">Documentation on Keyboard Shortcuts</a>\t\t\t\t\t\t</td>\n\t\t\t\t\t</tr>\n",
            checked(is("comment_shortcuts", b"true"))
        )
    } else {
        String::new()
    };
    let scrolling = if site.user_can(id, "upload_files") {
        option_row(
            "user-infinite-scrolling-wrap",
            "Infinite Scrolling",
            (10, ""),
            "infinite_scrolling",
            is("infinite_scrolling", b"false"),
            "Disable infinite scrolling in the Media Library grid view",
        )
    } else {
        String::new()
    };
    [rich, syntax, shortcuts, scrolling]
}

/// The user's roles, as `WP_User` names them: the keys of their
/// `capabilities` that are roles.
fn roles_of(capabilities: &[u8], roles: &[String]) -> Vec<String> {
    match maybe_unserialize(capabilities) {
        Maybe::Value(Value::Array(caps)) => caps
            .iter()
            .map(|(key, _)| text(&key.to_php_string()))
            .filter(|key| roles.contains(key))
            .collect(),
        _ => Vec::new(),
    }
}

/// The user's profile picture row, which points to Gravatar on the user's
/// own profile; none without an avatar.
fn profile_picture(site: &dyn ProfileSite, user: &User, profile: bool) -> String {
    let avatar = text(&user_avatar(&|name| site.option(name), user, 96));
    let gravatar = if profile {
        "\t\t\t\t\t\t\t\t\t<a href=\"https://gravatar.com/\">You can change your profile picture on Gravatar</a>.\t\t\t\t\t\t\t\t"
    } else {
        "\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t\t"
    };
    if avatar.is_empty() {
        return String::new();
    }
    format!(
        "\t\t\t\t\t\t\t\t\t\t\t<tr class=\"user-profile-picture\">\n\t\t\t\t\t\t\t<th>Profile Picture</th>\n\t\t\t\t\t\t\t<td>\n\t\t\t\t\t\t\t\t{avatar}\t\t\t\t\t\t\t\t<p class=\"description\">\n{gravatar}</p>\n\t\t\t\t\t\t\t</td>\n\t\t\t\t\t\t</tr>\n"
    )
}

/// The admin page of the profile form of user `id` around `content`; `https`
/// sites get the application passwords' scripts.
fn profile_page(
    site: &dyn ProfileSite,
    shown: &Edit,
    id: u64,
    request: &Request<'_>,
    title: &str,
    content: &str,
    https: bool,
) -> Option<String> {
    let help = [HelpTab {
        id: "overview",
        title: "Overview",
        content: HELP_OVERVIEW,
    }];
    let edit_users = site.can("edit_users");
    let users = |on: bool| if on { "users.php" } else { "profile.php" };
    let mut script_data: Vec<(&str, String)> = shown
        .script_id
        .map(|id| profile_script(site, id))
        .into_iter()
        .collect();
    if https {
        script_data.push(("wp-api-request", apps::api_settings(site)));
    }
    let scripts: &[&str] = if https {
        &["user-profile", "application-passwords"]
    } else {
        &["user-profile"]
    };
    let author = site.author_url(id);
    let page = Page {
        screen: Screen {
            pagenow: if shown.profile_page {
                "profile.php"
            } else {
                "user-edit.php"
            },
            typenow: "",
            taxonomy: "",
            parent_file: Some(users(edit_users)),
            submenu_file: Some(users(edit_users && !shown.profile)),
            plugin_page: None,
        },
        id: if shown.profile_page {
            "profile"
        } else {
            "user-edit"
        },
        title,
        help: &help,
        sidebar: HELP_SIDEBAR,
        screen_options: "",
        styles: &[],
        scripts,
        late_scripts: &[],
        script_data: script_data.as_slice(),
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content,
        canonical: request.canonical,
        origin: request.origin,
        view: author
            .as_deref()
            .filter(|_| !shown.profile_page)
            .map(|url| BarView::view("View User", url)),
    };
    admin_page(site, &page, request.browser)
}

/// The profile form of `user` as `shown`, after the `notices` of a save.
fn form(
    site: &dyn ProfileSite,
    user: &User,
    shown: &Edit,
    request: &Request,
    notices: String,
) -> Option<Answer> {
    let me = site.user_id();
    let id = user.id;
    let profile = shown.profile;
    let option = |name: &str| site.user_option_of(id, name).unwrap_or_default();
    let [rich, syntax, shortcuts, scrolling] = personal_options(site, id, profile);
    let nickname = edit(&option("nickname"));
    // `is_role()`: the roles WordPress names.
    let roles = role_names(&site.user_roles().unwrap_or_default());
    let keys: Vec<String> = roles.iter().map(|(key, _)| key.clone()).collect();
    // One's own secrets, where another person acts as one (ADR 0042).
    let closed = id == me && site.switch_back().is_some();
    let capabilities = option("capabilities");
    let user_roles = roles_of(&capabilities, &keys);
    let [title, add, role, email] = heading(site, user, (&roles, &user_roles), (profile, closed));
    let (reset, mut sessions) = account_rows(site, user, profile);
    let auto = |name: &str| {
        if profile {
            format!(" autocomplete=\"{name}\"")
        } else {
            String::new()
        }
    };
    let either = |mine: &str, other: &str| if profile { mine } else { other }.to_string();
    let wp_referer = if shown.referer.is_empty() {
        String::new()
    } else {
        format!(
            "\t\t\t\t\t\t\t\t\t<input type=\"hidden\" name=\"wp_http_referer\" value=\"{}\" />\n",
            text(&esc_url(&shown.referer))
        )
    };
    let title = esc_html(title.as_bytes());
    // HTTPS offers application passwords; stored ones PHP would repair
    // are not ported.
    let https = Urls::site_url(site).starts_with("https://");
    let (mut apps, mut templates) = apps::section(site, id, https)?;
    let mut passwords = fill(
        PASSWORDS,
        &[
            ("password", esc_attr(site.generated_password().as_bytes())),
            (
                "pass2",
                either(
                    "Type your new password again.",
                    "Type the new password again.",
                ),
            ),
        ],
    );
    if closed {
        for part in [&mut sessions, &mut apps, &mut templates, &mut passwords] {
            part.clear();
        }
    }
    let content = fill(
        PAGE,
        &[
            ("notices", notices),
            ("heading", title.clone()),
            (
                "new_email",
                if profile {
                    new_email_notice(site, &option("_new_email"))
                } else {
                    String::new()
                },
            ),
            ("add", add),
            (
                "action",
                text(&esc_url(
                    BarSite::admin_url(site, &either("profile.php", "user-edit.php")).as_bytes(),
                )),
            ),
            (
                "nonce",
                wp_nonce_field(site, &format!("update-user_{id}"), "_wpnonce", request.uri),
            ),
            ("wp_referer", wp_referer),
            ("me", me.to_string()),
            ("rich", rich),
            ("syntax", syntax),
            ("colors", color_picker(site, &option("admin_color"))),
            ("shortcuts", shortcuts),
            (
                "front",
                checked(admin_bar_pref(
                    site.user_option_of(id, "show_admin_bar_front").as_deref(),
                ))
                .into(),
            ),
            ("scrolling", scrolling),
            ("login", edit(&user.login)),
            ("role", role),
            ("first", edit(&user.first_name)),
            ("given", auto("given-name")),
            ("last", edit(&user.last_name)),
            ("family", auto("family-name")),
            ("nickname", nickname.clone()),
            ("nick_auto", auto("nickname")),
            ("display", display_options(user, &nickname)),
            ("email_field", email),
            (
                "pending",
                if id == me {
                    pending_email(site, &option("_new_email"), &user.email)
                } else {
                    String::new()
                },
            ),
            ("url", edit(&esc_url(edit(&user.url).as_bytes()))),
            ("about", either("About Yourself", "About the user")),
            ("description", esc_html(&user.description)),
            ("picture", profile_picture(site, user, profile)),
            ("passwords", passwords),
            ("reset", reset),
            ("sessions", sessions),
            ("caps", additional_caps(&capabilities, &keys)),
            ("apps", apps),
            (
                "personal",
                String::from_utf8_lossy(&do_action_printing(
                    "personal_options",
                    &[&id],
                    Vec::new(),
                ))
                .into_owned(),
            ),
            (
                "user_hooks",
                // `show_user_profile` or `edit_user_profile`: the user as its
                // ID, as no `WP_User` crosses to an extension yet.
                String::from_utf8_lossy(&do_action_printing(
                    if profile {
                        "show_user_profile"
                    } else {
                        "edit_user_profile"
                    },
                    &[&id],
                    Vec::new(),
                ))
                .into_owned(),
            ),
            ("templates", templates),
            ("user_id", id.to_string()),
            ("submit", either("Update Profile", "Update User")),
        ],
    );
    Some(Answer::from_page(profile_page(
        site, shown, id, request, &title, &content, https,
    )))
}

#[cfg(test)]
mod tests;
