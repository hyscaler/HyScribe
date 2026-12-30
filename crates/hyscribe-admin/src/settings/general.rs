// SPDX-License-Identifier: AGPL-3.0-or-later

//! `options-general.php`, with the media library `wp_enqueue_media()`
//! brings for the Site Icon.

use hyscribe_kses::{esc_attr, esc_html, esc_url};
use hyscribe_phpser::{Value, is_empty_string, parse_str, wp_basename};
use hyscribe_render::date::{DAYS, Zone, format_unix, site_zone};
use hyscribe_render::formatting::{convert_chars, wptexturize};

use super::{
    Form, SettingsSite, checks, form_option, gmt_offset, option, settings_fields, settings_page,
    text, url, zone,
};
use crate::admin_bar::BarSite;
use crate::list_table::{checked, fill};
use crate::media::{MEDIA_SCRIPTS, MEDIA_STYLES, enqueue_media, site_icon_url};
use crate::page::{HelpTab, Request, json, text as value_text, wp_admin_notice};
use crate::posts::Answer;
use crate::users::{dropdown_roles, role_names};

const CONTENT: &str = include_str!("general.html");
const ICON_ROW: &str = include_str!("general-icon.html");
const HEAD: &str = include_str!("general-head.html");
const ZONES: &str = include_str!("zones.html");
const HELP: [HelpTab; 1] = [HelpTab {
    id: "overview",
    title: "Overview",
    content: "<p>The fields on this screen determine some of the basics of your site setup.</p><p>Most themes show the site title at the top of every page, in the title bar of the browser, and as the identifying name for syndicated feeds. Many themes also show the tagline.</p><p>Two terms you will want to know are the HyScribe URL and the site URL. The HyScribe URL is where the core HyScribe installation files are, and the site URL is the address a visitor uses in the browser to go to your site.</p><p>Though the terms refer to two different concepts, in practice, they can be the same address or different. For example, you can have the core HyScribe installation files in the root directory (<code>https://example.com</code>), in which case the two URLs would be the same. Or the <a href=\"https://developer.wordpress.org/advanced-administration/server/wordpress-in-directory/\">HyScribe files can be in a subdirectory</a> (<code>https://example.com/wordpress</code>). In that case, the HyScribe URL and the site URL would be different.</p><p>Both HyScribe URL and site URL can start with either <code>http://</code> or <code>https://</code>. A URL starting with <code>https://</code> requires an SSL certificate, so be sure that you have one before changing to <code>https://</code>. With <code>https://</code>, a padlock will appear next to the address in the browser address bar. Both <code>https://</code> and the padlock signal that your site meets some basic security requirements, which can build trust with your visitors and with search engines.</p><p>If you want site visitors to be able to register themselves, check the membership box. If you want the site administrator to register every new user, leave the box unchecked. In either case, you can set a default user role for all new users.</p><p>You can set the language, and HyScribe will automatically download and install the translation files (available if your filesystem is writable).</p><p>UTC means Coordinated Universal Time.</p><p>You must click the Save Changes button at the bottom of the screen for new settings to take effect.</p>",
}];

/// The success notice of a confirmed change of the admin email, which the
/// confirmation link's redirect asks for with `admin_email_updated`.
fn updated(request: &Request) -> String {
    let query = request.uri.split_once('?').map_or("", |(_, query)| query);
    if parse_str(query.as_bytes())
        .get_str("admin_email_updated")
        .is_none()
    {
        return String::new();
    }
    wp_admin_notice(
        "<strong>Administration email updated.</strong>",
        "message",
        "notice-success is-dismissible",
        true,
        "",
    )
}

/// The notices of a pending change of the admin email, with a link to
/// cancel it: the one under the heading and the one under the field; none
/// without a change, or with one to the current address.
fn pending(site: &dyn SettingsSite) -> (String, String) {
    let new = option(site, "new_admin_email");
    if is_empty_string(new.as_bytes()) || new == option(site, "admin_email") {
        return (String::new(), String::new());
    }
    let cancel = BarSite::admin_url(site, "options.php?dismiss=new_admin_email");
    let cancel = format!(
        " <a href=\"{}\">Cancel request</a>",
        url(&format!(
            "{cancel}&_wpnonce={}",
            site.nonce("dismiss-1-new_admin_email")
        ))
    );
    let email = esc_html(new.as_bytes());
    (
        wp_admin_notice(
            &format!(
                "The administration email address has not been updated yet. Please check the inbox at <code>{email}</code> for a confirmation email.{cancel}"
            ),
            "",
            "notice-info",
            true,
            "",
        ),
        wp_admin_notice(
            &format!(
                "There is a pending change of the administration email to <code>{email}</code>.{cancel}"
            ),
            "",
            "notice-info inline",
            true,
            "",
        ),
    )
}

/// The default role's options: the roles last first, without the
/// administrator and the editor unless one of them is chosen.
fn roles(site: &dyn SettingsSite) -> String {
    let chosen = option(site, "default_role");
    let mut roles = role_names(&site.user_roles().unwrap_or_default());
    roles.retain(|(role, _)| {
        !["administrator", "editor"].contains(&role.as_str()) || *role == chosen
    });
    dropdown_roles(&roles, &chosen)
}

/// `wp_timezone_choice( $zone )`: a valid name the list leaves out first,
/// and `zone` chosen.
pub(super) fn zone_choice(zone: &str) -> String {
    let option = format!(
        "<option value=\"{}\" dir=\"auto\">",
        esc_attr(zone.as_bytes())
    );
    let listed = ZONES.contains(&option);
    let deprecated = match site_zone(zone.as_bytes(), b"") {
        Zone::Named(named) if !listed && named.name == zone => format!(
            "<option selected=\"selected\" value=\"{}\" dir=\"auto\">{}</option>\n",
            esc_attr(zone.as_bytes()),
            esc_html(zone.as_bytes())
        ),
        _ => String::new(),
    };
    let chosen = option.replacen("<option ", "<option selected=\"selected\" ", 1);
    deprecated + &ZONES.replacen(&option, &chosen, 1)
}

/// Whether a named zone is in daylight saving time now, and when that
/// changes next, as the Timezone setting tells.
pub(super) fn zone_info(site: &dyn SettingsSite, name: &str) -> String {
    let Zone::Named(named) = site_zone(name.as_bytes(), b"") else {
        return String::new();
    };
    let now = site.clock().1;
    let state = if named.tz.period(now).0.dst {
        "daylight saving time"
    } else {
        "standard time"
    };
    let next = if named.name != name {
        String::new()
    } else {
        match named.tz.next_transition(now) {
            Some((at, kind)) => format!(
                " {} time begins on: <code>{}</code>.",
                if kind.dst {
                    "Daylight saving"
                } else {
                    "Standard"
                },
                format_unix("F j, Y g:i a", at, zone(site))
            ),
            None => "This timezone does not observe daylight saving time.".into(),
        }
    };
    format!(
        "<p class=\"timezone-info\">\n<span>\n\tThis timezone is currently in {state}.\t<br />\n\t{next}\t</span>\n</p>\n"
    )
}

/// The Timezone setting's choice, its times now and the zone's state.
fn timezone(site: &dyn SettingsSite) -> [(&'static str, String); 4] {
    let offset = gmt_offset(site);
    let stored = option(site, "timezone_string");
    let named = if stored.contains("Etc/GMT") {
        String::new()
    } else {
        stored.clone()
    };
    let (choice, info) = if is_empty_string(named.as_bytes()) {
        let hours = text(&offset.to_php_string());
        let choice = if offset.to_int() == 0 {
            "UTC+0".into()
        } else if hours.starts_with('-') {
            format!("UTC{hours}")
        } else {
            format!("UTC+{hours}")
        };
        (choice, String::new())
    } else {
        let info = zone_info(site, &named);
        (named, info)
    };
    let now = site.clock().1;
    let local = if !is_empty_string(stored.as_bytes()) || !offset.is_empty() {
        format!(
            "\t<span id=\"local-time\">\n\tLocal time is <code>{}</code>.\t</span>\n",
            format_unix("Y-m-d H:i:s", now, zone(site))
        )
    } else {
        String::new()
    };
    [
        ("zones", zone_choice(&choice)),
        ("utc", format_unix("Y-m-d H:i:s", now, Zone::Utc)),
        ("local", local),
        ("zone_info", info),
    ]
}

/// The radio buttons of the date or time format, `formats` first, with a
/// custom format and a preview of the chosen one.
fn formats(site: &dyn SettingsSite, kind: &str, formats: &[&str]) -> String {
    let current = option(site, &format!("{kind}_format"));
    let (now, zone) = (site.clock().1, zone(site));
    let mut out: String = formats
        .iter()
        .map(|format| {
            format!(
                "\t<label><input type='radio' name='{kind}_format' value='{}'{} /> <span class=\"date-time-text format-i18n\">{}</span><code>{}</code></label><br />\n",
                esc_attr(format.as_bytes()),
                checked(current == *format),
                format_unix(format, now, zone),
                esc_html(format.as_bytes())
            )
        })
        .collect();
    out.push_str(&format!(
        "<label><input type=\"radio\" name=\"{kind}_format\" id=\"{kind}_format_custom_radio\" value=\"\\c\\u\\s\\t\\o\\m\"{}/> <span class=\"date-time-text date-time-custom-text\">Custom:<span class=\"screen-reader-text\"> enter a custom {kind} format in the following field</span></span></label><label for=\"{kind}_format_custom\" class=\"screen-reader-text\">Custom {kind} format:</label><input type=\"text\" name=\"{kind}_format_custom\" id=\"{kind}_format_custom\" value=\"{}\" class=\"small-text\" /><br /><p><strong>Preview:</strong> <span class=\"example\">{}</span><span class='spinner'></span>\n</p>",
        checked(!formats.contains(&current.as_str())),
        esc_attr(current.as_bytes()),
        format_unix(&current, now, zone)
    ));
    out
}

/// The Week Starts On options.
fn weekdays(site: &dyn SettingsSite) -> String {
    let start = Value::String(option(site, "start_of_week").into_bytes()).to_int();
    DAYS.iter()
        .enumerate()
        .map(|(i, day)| {
            let selected = if start == i as i64 {
                "selected=\"selected\""
            } else {
                ""
            };
            format!("\n\t<option value='{i}' {selected}>{day}</option>")
        })
        .collect()
}

/// The Site Icon row's values: `has_site_icon()` sets the wrapper's and
/// the buttons' classes, and `$site_icon_id`, which stays set for an icon
/// whose URL is not found, the alternative texts.
fn site_icon(site: &dyn SettingsSite) -> Vec<(&'static str, String)> {
    let id = Value::String(option(site, "site_icon").into_bytes()).to_int();
    let icon = site_icon_url(site, 512);
    let (wrapper, button, on_change) = if icon.is_some() {
        (
            " has-site-icon",
            "button",
            "upload-button button-hero button",
        )
    } else {
        (" hidden", "upload-button button-hero button", "button")
    };
    let (mut app, mut browser) = (String::new(), String::new());
    if id != 0 {
        let name =
            String::from_utf8_lossy(&wp_basename(icon.as_deref().unwrap_or_default())).into_owned();
        let alt = u64::try_from(id)
            .ok()
            .and_then(|id| site.post(id))
            .and_then(|post| site.meta(&post, "_wp_attachment_image_alt"))
            .filter(|alt| !is_empty_string(alt));
        (app, browser) = match alt {
            Some(alt) => {
                let alt = String::from_utf8_lossy(&alt);
                (
                    format!("App icon preview: Current image: {alt}"),
                    format!("Browser icon preview: Current image: {alt}"),
                )
            }
            None => (
                format!(
                    "App icon preview: The current image has no alternative text. The file name is: {name}"
                ),
                format!(
                    "Browser icon preview: The current image has no alternative text. The file name is: {name}"
                ),
            ),
        };
    }
    let remove = if icon.is_some() {
        "class=\"button button-secondary reset remove-site-icon\""
    } else {
        "class=\"button button-secondary reset remove-site-icon hidden\""
    };
    let url = String::from_utf8_lossy(&esc_url(icon.as_deref().unwrap_or_default())).into_owned();
    vec![
        ("icon_url", url),
        ("wrapper", esc_attr(wrapper.as_bytes())),
        ("button", esc_attr(button.as_bytes())),
        ("button_on_change", esc_attr(on_change.as_bytes())),
        ("state", if icon.is_some() { "1" } else { "" }.into()),
        (
            "button_text",
            if icon.is_some() {
                "Change Site Icon"
            } else {
                "Choose a Site Icon"
            }
            .into(),
        ),
        ("remove_class", remove.into()),
        ("app_alt", esc_attr(app.as_bytes())),
        ("browser_alt", esc_attr(browser.as_bytes())),
    ]
}

/// `options-general.php`.
pub fn general(site: &dyn SettingsSite, request: &Request) -> Answer {
    let pending = pending(site);
    let name = option(site, "blogname");
    let title = esc_html(&convert_chars(&wptexturize(name.as_bytes(), &[])));
    let disabled = |constant: &str| {
        if site.defined(constant) {
            (" disabled='disabled'".to_string(), " disabled".to_string())
        } else {
            (String::new(), String::new())
        }
    };
    let (siteurl_disabled, siteurl_class) = disabled("WP_SITEURL");
    let (home_disabled, home_class) = disabled("WP_HOME");
    let home_description = if site.defined("WP_HOME") {
        String::new()
    } else {
        "<p class=\"description\" id=\"home-description\">\n\t\tEnter the same address here unless you <a href=\"https://developer.wordpress.org/advanced-administration/server/wordpress-in-directory/\">want your site home page to be different from your HyScribe installation directory</a>.</p>\n".into()
    };
    let mut values = vec![
        ("fields", settings_fields(site, "general", request.uri)),
        ("blogname", form_option(site, "blogname")),
        ("blogdescription", form_option(site, "blogdescription")),
        ("title", title),
        ("site_icon", form_option(site, "site_icon")),
        ("siteurl", form_option(site, "siteurl")),
        ("siteurl_disabled", siteurl_disabled),
        ("siteurl_class", siteurl_class),
        ("home", form_option(site, "home")),
        ("home_disabled", home_disabled),
        ("home_class", home_class),
        ("home_description", home_description),
        ("admin_email", form_option(site, "admin_email")),
        ("pending_top", format!("{}{}", updated(request), pending.0)),
        ("pending", pending.1),
        ("register", checks(site, "users_can_register", "1").into()),
        ("roles", roles(site)),
        (
            "date_formats",
            formats(
                site,
                "date",
                &["F j, Y", "Y-m-d", "m/d/Y", "d/m/Y", "d.m.Y"],
            ),
        ),
        (
            "time_formats",
            formats(site, "time", &["g:i a", "g:i A", "H:i"]),
        ),
        ("weekdays", weekdays(site)),
    ];
    values.extend(timezone(site));
    // The Site Icon row, its media scripts and templates are for those who
    // may upload files.
    let icon = site.can("upload_files");
    let row = if icon {
        values.extend(site_icon(site));
        fill(ICON_ROW, &values)
    } else {
        String::new()
    };
    values.push(("icon_row", row));
    let content = fill(CONTENT, &values);
    let home = BarSite::home_url(site);
    let head = HEAD.replace(
        "%home%",
        &json(&value_text(home.strip_suffix('/').unwrap_or(&home))),
    );
    let (templates, script_data) = if icon {
        let (templates, data) = enqueue_media(site, request.browser, None);
        (templates, data.to_vec())
    } else {
        (String::new(), Vec::new())
    };
    let (late_scripts, late_styles): (&[&str], &[&str]) = if icon {
        (
            &[
                MEDIA_SCRIPTS[0],
                MEDIA_SCRIPTS[1],
                MEDIA_SCRIPTS[2],
                MEDIA_SCRIPTS[3],
                "site-icon",
            ],
            &MEDIA_STYLES,
        )
    } else {
        (&[], &[])
    };
    let form = Form {
        file: "options-general.php",
        title: "General Settings",
        help: &HELP,
        content: &content,
        admin_head: &head,
        late_scripts,
        late_styles,
        script_data: &script_data,
        admin_footer: &templates,
        ..Form::default()
    };
    settings_page(site, &form, request)
}
