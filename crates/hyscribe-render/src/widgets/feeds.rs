// SPDX-License-Identifier: AGPL-3.0-or-later

//! The RSS and Navigation Menu widgets: the feed `fetch_feed()` caches
//! and the classic menu `wp_nav_menu()` prints, each in the widget's own
//! wrapper.

use hyscribe_kses::{esc_attr, esc_html, esc_url, strip_tags, wp_strip_all_tags};
use hyscribe_model::hooks::{
    apply_filters_among_untyped_with, apply_filters_among_with, apply_filters_truthy,
};
use hyscribe_phpser::{Key, Value, is_empty_string, php_trim};

use super::{Args, checked, filtered_title, titled, widget_title};
use crate::date::{self, Zone};
use crate::excerpt::wp_trim_words;
use crate::formatting::{html_entity_decode_quotes, untrailingslashit};
use crate::navigation::{NavMenu, NavMenuArgs, menu_object, wp_nav_menu, wp_term};
use crate::pages::wp_page_menu;
use crate::rss::simplepie::Feed;
use crate::rss::{fetch_feed, from_http};
use crate::template::Renderer;

/// The `sprintf()` of `WP_Widget_RSS::widget()`'s icon link, up to its
/// `%1$s`, its `%2$s` and its `%3$s`, and the rest after its `%4$s`.
const ICON_LINK: [&str; 4] = [
    "<a class=\"rsswidget rss-widget-feed\" href=\"",
    "\"><img class=\"rss-widget-icon\" style=\"border:0\" width=\"14\" height=\"14\" src=\"",
    "\" alt=\"",
    " /></a> ",
];

/// What `wp_nav_menu()` is given by a widget that marks its navigation up
/// as HTML5: a `nav` container named by the widget's title.
const HTML5_WRAP: &str = "<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>";

/// The name of a widget's navigation: its title without tags, else `unnamed`.
fn navigation_label(title: &[u8], unnamed: &str) -> Vec<u8> {
    let label = php_trim(&strip_tags(title)).to_vec();
    if is_empty_string(&label) {
        return unnamed.into();
    }
    label
}

impl Renderer<'_> {
    /// Whether `navigation_widgets_format` leaves the format at `html5`,
    /// which a theme that supports `html5` for `navigation-widgets` gets.
    pub(super) fn html5_navigation(&self) -> bool {
        let supported = self.html5("navigation-widgets");
        let format = Value::String(if supported { "html5" } else { "xhtml" }.into());
        let format = apply_filters_among_untyped_with(
            "navigation_widgets_format",
            format,
            Vec::new,
            Vec::new(),
        );
        matches!(format, Value::String(format) if format == b"html5")
    }

    /// A widget's `list`, in a `nav` named by its title, or `unnamed`, in
    /// the HTML5 format.
    pub(super) fn navigation_list(
        &self,
        (title, unnamed): (&[u8], &str),
        list: Vec<u8>,
    ) -> Vec<u8> {
        Self::wrap_navigation(self.html5_navigation(), (title, unnamed), list)
    }

    pub(super) fn wrap_navigation(
        html5: bool,
        (title, unnamed): (&[u8], &str),
        list: Vec<u8>,
    ) -> Vec<u8> {
        if !html5 {
            return list;
        }
        let label = navigation_label(title, unnamed);
        [
            &b"<nav aria-label=\""[..],
            esc_attr(&label).as_bytes(),
            b"\">",
            &list,
            b"</nav>",
        ]
        .concat()
    }

    /// `WP_Widget_RSS::widget()`: the feed's title and icon link, then
    /// `wp_widget_rss_output()`'s list of its items; nothing for an
    /// instance with an error, no `http` address or the site's own, and,
    /// to a visitor, no list for a feed that cannot be read.
    pub(super) fn rss_widget(&self, args: &Args, instance: &Value) -> Vec<u8> {
        let context = &self.context;
        let site = context.site;
        let text = |name: &str| {
            let value = instance.get_str(name);
            value.map(Value::to_php_string).unwrap_or_default()
        };
        let url = from_http(&text("url"));
        if checked(instance, "error") || is_empty_string(&url) {
            return Vec::new();
        }
        let trimmed = untrailingslashit(&url);
        let own = [site.option("siteurl").unwrap_or_default(), site.home_url()];
        if own.iter().any(|own| own.as_slice() == trimmed) {
            return Vec::new();
        }
        let feed = fetch_feed(site, &url, context.request.now);
        let (mut title, mut description, mut link) = (text("title"), Vec::new(), Vec::new());
        if let Ok(data) = &feed {
            let feed = Feed { data };
            let about = html_entity_decode_quotes(&feed.description().unwrap_or_default());
            description = esc_attr(&strip_tags(&about)).into_bytes();
            if is_empty_string(&title) {
                title = strip_tags(&feed.title().unwrap_or_default());
            }
            link = from_http(&strip_tags(&feed.link().unwrap_or_default()));
        }
        if is_empty_string(&title) {
            let known = !is_empty_string(&description);
            title = if known {
                description
            } else {
                b"Unknown Feed".to_vec()
            };
        }
        let mut title = filtered_title(title, instance, "rss");
        if !is_empty_string(&title) {
            title = self.rss_title(&title, (&url, &link), instance);
        }
        let mut out = args.before_widget.clone();
        out.extend(titled(args, &title));
        out.extend(self.navigation_list((&title, "RSS Feed"), self.rss_output(&feed, instance)));
        out.extend_from_slice(&args.after_widget);
        out
    }

    /// The widget's title with its feed icon, through `rss_widget_feed_link`,
    /// and the link to the feed's site.
    fn rss_title(&self, title: &[u8], (url, link): (&[u8], &[u8]), instance: &Value) -> Vec<u8> {
        let icon = self.context.site_url(b"/wp-includes/images/rss.png");
        let alt = [b"RSS feed: ", &wp_strip_all_tags(title, false)[..]].concat();
        let lazy = apply_filters_truthy(
            "wp_lazy_loading_enabled",
            true,
            &[&"img", &"rss_widget_feed_icon"],
        );
        let icon_link = [
            ICON_LINK[0].as_bytes(),
            &esc_url(&strip_tags(url)),
            ICON_LINK[1].as_bytes(),
            &esc_url(&icon),
            ICON_LINK[2].as_bytes(),
            esc_attr(&alt).as_bytes(),
            if lazy {
                &b"\" loading=\"lazy\""[..]
            } else {
                b"\""
            },
            ICON_LINK[3].as_bytes(),
        ]
        .concat();
        let linked = apply_filters_among_untyped_with(
            "rss_widget_feed_link",
            Value::String(icon_link),
            || vec![instance.clone()],
            Vec::new(),
        );
        [
            &linked.to_php_string()[..],
            b"<a class=\"rsswidget rss-widget-title\" href=\"",
            &esc_url(link),
            b"\">",
            esc_html(title).as_bytes(),
            b"</a>",
        ]
        .concat()
    }

    /// `wp_widget_rss_output()` of a fetched feed: the error to those who
    /// manage options, else up to `items` of its items as a list.
    fn rss_output(&self, feed: &Result<Value, Vec<u8>>, instance: &Value) -> Vec<u8> {
        let site = self.context.site;
        let data = match feed {
            Ok(data) => data,
            Err(message) if site.is_admin() || site.can_manage_options() => {
                return [
                    &b"<p><strong>RSS Error:</strong> "[..],
                    esc_html(message).as_bytes(),
                    b"</p>",
                ]
                .concat();
            }
            Err(_) => return Vec::new(),
        };
        let flag = |name: &str| {
            instance
                .get_str(name)
                .is_some_and(|flag| flag.to_int() != 0)
        };
        let items = instance.get_str("items").map_or(0, Value::to_int);
        let items = if (1..=20).contains(&items) { items } else { 10 };
        let feed = Feed { data };
        let all = feed.items();
        if all.is_empty() {
            return b"<ul><li>An error has occurred, which probably means the feed is down. Try again later.</li></ul>".to_vec();
        }
        let option = |name: &str| site.option(name).unwrap_or_default();
        let zone = self.context.zone();
        let format = String::from_utf8_lossy(&option("date_format")).into_owned();
        let mut out = b"<ul>".to_vec();
        for item in all.iter().take(usize::try_from(items).unwrap_or_default()) {
            let link = esc_url(&strip_tags(&from_http(&item.link().unwrap_or_default())));
            let title = item.title().unwrap_or_default();
            let title = esc_html(php_trim(&strip_tags(&title)));
            let title = if is_empty_string(title.as_bytes()) {
                "Untitled".to_string()
            } else {
                title
            };
            let mut summary = String::new();
            if flag("show_summary") {
                let about = html_entity_decode_quotes(&item.description().unwrap_or_default());
                let about = esc_attr(&wp_trim_words(&about, 55, b" [&hellip;]"));
                let about = match about.strip_suffix("[...]") {
                    Some(cut) => format!("{cut}[&hellip;]"),
                    None => about,
                };
                summary = format!(
                    "<div class=\"rssSummary\">{}</div>",
                    esc_html(about.as_bytes())
                );
            }
            let mut date = String::new();
            if let (true, Some(stamp)) = (flag("show_date"), item.date()) {
                // `date_i18n()` reads the stamp as the site's own time.
                let local = date::format_unix("Y-m-d H:i:s", stamp, Zone::Utc);
                let shown = date::format_unix(&format, date::stored_unix(&local, zone), zone);
                date = format!(" <span class=\"rss-date\">{shown}</span>");
            }
            let mut author = String::new();
            if let (true, Some(person)) = (flag("show_author"), item.author()) {
                let name = person.name.unwrap_or_default();
                author = format!(" <cite>{}</cite>", esc_html(&strip_tags(&name)));
            }
            let entry = match link.is_empty() {
                true => format!("<li>{title}{date}{summary}{author}</li>"),
                false => format!(
                    "<li><a class='rsswidget' href='{}'>{title}</a>{date}{summary}{author}</li>",
                    String::from_utf8_lossy(&link)
                ),
            };
            out.extend(entry.into_bytes());
        }
        out.extend_from_slice(b"</ul>");
        out
    }

    /// `WP_Nav_Menu_Widget::widget()`: the menu of the instance as
    /// `wp_nav_menu()` prints it, through `widget_nav_menu_args`, under the
    /// widget's title; nothing for a menu that is gone. `None` for a menu
    /// `wp_nav_menu()` does not port.
    pub(super) fn nav_menu_widget(
        &mut self,
        number: &[u8],
        args: &Args,
        instance: &Value,
    ) -> Option<Vec<u8>> {
        let (site, request) = (self.context.site, self.context.request);
        let named = instance.get_str("nav_menu");
        let found = named.filter(|menu| !menu.is_empty());
        let menus = site.taxonomy_terms("nav_menu");
        let Some(menu) = found.and_then(|found| menu_object(&menus, found)) else {
            return Some(Vec::new());
        };
        let title = widget_title(instance, b"", "nav_menu");
        let text = |text: &[u8]| Value::String(text.to_vec());
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut given = vec![
            (key("fallback_cb"), text(b"")),
            (key("menu"), wp_term("nav_menu", &menu)),
        ];
        if self.html5_navigation() {
            let label = navigation_label(&title, "Menu");
            given.extend([
                (key("container"), text(b"nav")),
                (key("container_aria_label"), text(&label)),
                (key("items_wrap"), text(HTML5_WRAP.as_bytes())),
            ]);
        }
        let wrappers = || {
            Value::Array(vec![
                (key("before_widget"), text(&args.before_widget)),
                (key("after_widget"), text(&args.after_widget)),
                (key("before_title"), text(&args.before_title)),
                (key("after_title"), text(&args.after_title)),
                (
                    key("widget_id"),
                    text(&[&b"nav_menu-"[..], number].concat()),
                ),
                (key("widget_name"), text(b"Navigation Menu")),
            ])
        };
        let core = Value::Array(given.clone());
        let answered = apply_filters_among_with(
            "widget_nav_menu_args",
            Value::Array(given),
            || vec![wp_term("nav_menu", &menu), wrappers(), instance.clone()],
            Vec::new(),
        );
        // An answer `wp_nav_menu()` does not port leaves core's own arguments.
        let mut run = |given: &Value| {
            let args_of = NavMenuArgs::parse(site, given);
            let echo = args_of
                .array
                .iter()
                .find(|(name, _)| name.to_php_string() == b"echo");
            let echo = echo.is_some_and(|(_, echo)| !echo.is_empty());
            let printed = match wp_nav_menu(site, request, &args_of, &mut self.nav_printed) {
                NavMenu::Printed(markup) => markup,
                NavMenu::False => Vec::new(),
                NavMenu::PageMenu(array) => wp_page_menu(&self.context, &array)?,
                NavMenu::NotPorted => return None,
            };
            Some((printed, echo))
        };
        let (printed, echo) = run(&answered).or_else(|| run(&core))?;
        let mut out = args.before_widget.clone();
        out.extend(titled(args, &title));
        if echo {
            out.extend(printed);
        }
        out.extend_from_slice(&args.after_widget);
        Some(out)
    }
}
