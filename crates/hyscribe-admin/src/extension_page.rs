// SPDX-License-Identifier: AGPL-3.0-or-later

//! An extension's admin page (SDK 0.4): `admin.php` asked with `page`,
//! under the menu file PHP links it from, its body what the page's
//! callback printed where `do_action( $page_hook )` runs.

use hyscribe_kses::esc_attr;

use crate::list_table::wp_nonce_field;
use crate::menu::Screen;
use crate::page::{Extras, HelpTab, Page, PageSite, Request, admin_page_with};

/// The page asked as `page` under `pagenow`, with the post type `typenow` of
/// the menu it is under if any, whose hook is `hook`: `title`
/// its page title, `head` what the admin header prints before the page
/// (`options-head.php`'s notices under Settings), `callback` runs its
/// callback after the header and answers what it printed, or the message of
/// its fatal error, which ends the page there, `help` the Help panel's tabs and sidebar its
/// `load-{$page_hook}` callbacks set (SDK 0.10); `None` when
/// `user_can_access_admin_page()` turns the user away.
pub fn extension_page(
    site: &dyn PageSite,
    (pagenow, typenow, page, hook): (&str, &str, &str, &str),
    (title, head, callback): (&str, &str, &dyn Fn() -> Result<Vec<u8>, String>),
    (help, sidebar): (&[HelpTab], &str),
    request: &Request,
) -> Option<String> {
    let run = || match callback() {
        Ok(printed) => (String::from_utf8_lossy(&printed).into_owned(), false),
        Err(message) => (crate::die::rest_of_page(&message), true),
    };
    let extras = Extras {
        callback: Some(&run),
        ..Extras::default()
    };
    let page = Page {
        screen: Screen {
            pagenow,
            typenow,
            taxonomy: "",
            parent_file: None,
            submenu_file: None,
            plugin_page: Some(page),
        },
        id: hook,
        title,
        help,
        sidebar,
        screen_options: "",
        styles: &[],
        scripts: &[],
        late_scripts: &[],
        script_data: &[],
        script_after: &[],
        late_styles: &[],
        admin_head: "",
        admin_footer: "",
        footer_scripts: "",
        content: head,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    admin_page_with(site, &page, request.browser, &extras)
}

/// `settings_fields( $group )` on the page `request_uri` asked for.
pub fn settings_fields(site: &dyn PageSite, group: &str, request_uri: &str) -> String {
    format!(
        "<input type='hidden' name='option_page' value='{}' /><input type=\"hidden\" name=\"action\" value=\"update\" />{}",
        esc_attr(group.as_bytes()),
        wp_nonce_field(site, &format!("{group}-options"), "_wpnonce", request_uri)
    )
}

#[cfg(test)]
mod tests;
