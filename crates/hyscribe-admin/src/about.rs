// SPDX-License-Identifier: AGPL-3.0-or-later

//! The About screens as WordPress 7.2 prints them: `about.php` and its tabs
//! `credits.php`, `freedoms.php`, `privacy.php` and `contribute.php`. The
//! text is core's, in the English the admin shows, with the product's name
//! the way hs-admin writes it. The Privacy tab is this server's own copy:
//! core's says what WordPress.org may collect, and HyScribe sends it nothing.
//! Credits come from a service this server does not ask, so the page is the
//! one `wp_credits()` leaves when it has none.

use crate::admin_bar::BarSite;
use crate::page::{Page, PageSite, Request, admin_page};

use crate::menu::Screen;

const ABOUT: &str = include_str!("about/about.html");
const CREDITS: &str = include_str!("about/credits.html");
const FREEDOMS: &str = include_str!("about/freedoms.html");
const PRIVACY: &str = include_str!("about/privacy.html");
const CONTRIBUTE: &str = include_str!("about/contribute.html");

/// One of the About screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// `about.php`.
    About,
    /// `credits.php`.
    Credits,
    /// `freedoms.php`.
    Freedoms,
    /// `privacy.php`.
    Privacy,
    /// `contribute.php`.
    Contribute,
}

impl Tab {
    fn file(self) -> &'static str {
        match self {
            Tab::About => "about.php",
            Tab::Credits => "credits.php",
            Tab::Freedoms => "freedoms.php",
            Tab::Privacy => "privacy.php",
            Tab::Contribute => "contribute.php",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Tab::About => "About",
            Tab::Credits => "Credits",
            Tab::Freedoms => "Freedoms",
            Tab::Privacy => "Privacy",
            Tab::Contribute => "Get Involved",
        }
    }

    fn markup(self) -> &'static str {
        match self {
            Tab::About => ABOUT,
            Tab::Credits => CREDITS,
            Tab::Freedoms => FREEDOMS,
            Tab::Privacy => PRIVACY,
            Tab::Contribute => CONTRIBUTE,
        }
    }
}

/// The Freedoms tab's links to the plugins and themes screens, which only
/// a user who may use them gets; the others go to the directories.
fn freedoms_link(site: &dyn PageSite, cap: &str, screen: &str, directory: &str) -> String {
    if site.can(cap) {
        BarSite::admin_url(site, screen)
    } else {
        directory.to_string()
    }
}

/// The page of an About `tab`, for any signed-in user.
pub fn about(site: &dyn PageSite, tab: Tab, request: &Request) -> Option<String> {
    let admin = BarSite::admin_url(site, "");
    let mut content = tab.markup().replace("%admin%", &admin);
    if tab == Tab::Freedoms {
        content = content
            .replace(
                "%plugins%",
                &freedoms_link(
                    site,
                    "activate_plugins",
                    "plugins.php",
                    "https://wordpress.org/plugins/",
                ),
            )
            .replace(
                "%themes%",
                &freedoms_link(
                    site,
                    "switch_themes",
                    "themes.php",
                    "https://wordpress.org/themes/",
                ),
            );
    }
    let page = Page {
        screen: Screen {
            pagenow: tab.file(),
            typenow: "",
            taxonomy: "",
            parent_file: None,
            submenu_file: None,
            plugin_page: None,
        },
        id: tab.file().trim_end_matches(".php"),
        title: tab.title(),
        help: &[],
        sidebar: "",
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
        content: &content,
        canonical: request.canonical,
        origin: request.origin,
        view: None,
    };
    // `about.php` ends with a line break of its own.
    admin_page(site, &page, request.browser)
        .map(|html| if tab == Tab::About { html + "\n" } else { html })
}

#[cfg(test)]
pub(crate) mod tests;
