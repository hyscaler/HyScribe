// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Navigation Menu widget: the classic menu `wp_nav_menu()` prints, in
//! the widget's own wrapper.

use hyscribe_kses::strip_tags;
use hyscribe_model::hooks::{apply_filters_among_untyped_with, apply_filters_among_with};
use hyscribe_phpser::{Key, Value, is_empty_string, php_trim};

use super::{Args, titled, widget_title};
use crate::navigation::{NavMenu, NavMenuArgs, menu_object, wp_nav_menu, wp_term};
use crate::template::Renderer;

/// The list `wp_nav_menu()` is given by a widget that marks its navigation
/// up as HTML5.
const HTML5_WRAP: &str = "<ul id=\"%1$s\" class=\"%2$s\">%3$s</ul>";

impl Renderer<'_> {
    /// Whether `navigation_widgets_format` leaves the format at `html5`,
    /// which a theme that supports `html5` for `navigation-widgets` gets.
    fn html5_navigation(&self) -> bool {
        let supported = self.context.site.html5_supports("navigation-widgets");
        let format = Value::String(if supported { "html5" } else { "xhtml" }.into());
        let format = apply_filters_among_untyped_with(
            "navigation_widgets_format",
            format,
            Vec::new,
            Vec::new(),
        );
        matches!(format, Value::String(format) if format == b"html5")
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
        let title = widget_title(instance, b"");
        let text = |text: &[u8]| Value::String(text.to_vec());
        let key = |name: &str| Key::String(name.as_bytes().to_vec());
        let mut given = vec![
            (key("fallback_cb"), text(b"")),
            (key("menu"), wp_term(&menu)),
        ];
        if self.html5_navigation() {
            let label = php_trim(&strip_tags(&title)).to_vec();
            let label = if is_empty_string(&label) {
                b"Menu".to_vec()
            } else {
                label
            };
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
        let given = apply_filters_among_with(
            "widget_nav_menu_args",
            Value::Array(given),
            || vec![wp_term(&menu), wrappers(), instance.clone()],
            Vec::new(),
        );
        let args_of = NavMenuArgs::parse(&given);
        let echo = args_of
            .array
            .iter()
            .find(|(name, _)| name.to_php_string() == b"echo");
        let echo = echo.is_some_and(|(_, echo)| !echo.is_empty());
        let printed = match wp_nav_menu(site, request, &args_of, &mut self.nav_printed) {
            NavMenu::Printed(markup) => markup,
            NavMenu::False => Vec::new(),
            NavMenu::NotPorted => return None,
        };
        let mut out = args.before_widget.clone();
        out.extend(titled(args, &title));
        if echo {
            out.extend(printed);
        }
        out.extend_from_slice(&args.after_widget);
        Some(out)
    }
}
