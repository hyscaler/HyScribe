// SPDX-License-Identifier: AGPL-3.0-or-later

//! The markup `WP_Customize_Control::render_content()` prints for core's
//! control types, tab for tab as PHP's templates leave it.

use hyscribe_kses::{esc_attr, esc_html, esc_textarea};

/// One level of a template's indentation.
fn tabs(count: usize) -> String {
    "\t".repeat(count)
}

fn attr(text: &str) -> String {
    esc_attr(text.as_bytes())
}

fn html(text: &str) -> String {
    esc_html(text.as_bytes())
}

/// A control's `input_attrs`, as `input_attrs()` prints them.
#[derive(Default)]
pub(super) struct Attrs {
    /// Each name with its value as text.
    pub(super) list: Vec<(String, String)>,
    /// `isset( $this->input_attrs['value'] )`.
    pub(super) value_set: bool,
}

impl Attrs {
    /// `input_attrs()`: `name="value" ` for each.
    fn print(&self) -> String {
        self.list
            .iter()
            .map(|(name, value)| format!("{name}=\"{}\" ", attr(value)))
            .collect()
    }
}

/// What every control's template reads.
pub(super) struct Field<'a> {
    pub(super) id: &'a str,
    /// `$this->type`.
    pub(super) kind: &'a str,
    pub(super) label: &'a str,
    /// Markup, as given.
    pub(super) description: &'a str,
    /// `(string) $this->value()`.
    pub(super) value: &'a str,
    /// The id of its `default` setting, which its input is linked to, none
    /// where it has none.
    pub(super) link: Option<&'a str>,
    pub(super) attrs: &'a Attrs,
}

impl Field<'_> {
    fn open(&self) -> String {
        format!(
            "<li id=\"customize-control-{}\" class=\"customize-control customize-control-{}\">",
            attr(&self.id.replace('[', "-").replace(']', "")),
            attr(self.kind)
        )
    }

    fn input_id(&self) -> String {
        attr(&format!("_customize-input-{}", self.id))
    }

    fn describedby(&self) -> String {
        if self.description.is_empty() {
            String::new()
        } else {
            format!(
                " aria-describedby=\"_customize-description-{}\" ",
                attr(self.id)
            )
        }
    }

    fn description_span(&self) -> String {
        format!(
            "<span id=\"_customize-description-{}\" class=\"description customize-control-description\">{}</span>\n",
            attr(self.id),
            self.description
        )
    }

    fn link(&self) -> String {
        match self.link {
            Some(id) => format!("data-customize-setting-link=\"{}\"", attr(id)),
            None => "data-customize-setting-key-link=\"default\"".to_string(),
        }
    }

    /// The label and description that begin most templates, the label a
    /// `<label>` or a `<span>` title.
    fn heading(&self, label_tag: bool) -> String {
        let mut out = tabs(4);
        if !self.label.is_empty() {
            let title = if label_tag {
                format!(
                    "<label for=\"{}\" class=\"customize-control-title\">{}</label>",
                    self.input_id(),
                    html(self.label)
                )
            } else {
                format!(
                    "<span class=\"customize-control-title\">{}</span>",
                    html(self.label)
                )
            };
            out.push_str(&format!("{}{title}\n{}", tabs(5), tabs(4)));
        }
        out.push_str(&tabs(4));
        if !self.description.is_empty() {
            out.push_str(&format!(
                "{}{}{}",
                tabs(5),
                self.description_span(),
                tabs(4)
            ));
        }
        out
    }
}

/// A control with no server markup: its template draws it.
pub(super) fn empty(field: &Field) -> String {
    printed(field, "")
}

/// A control whose own `render_content()` printed `inside`.
pub(super) fn printed(field: &Field, inside: &str) -> String {
    format!("{}{inside}</li>", field.open())
}

/// The default case: an `<input>` of the control's type.
pub(super) fn input(field: &Field) -> String {
    let value = if field.attrs.value_set {
        String::new()
    } else {
        format!("{}value=\"{}\"\n{}", tabs(6), attr(field.value), tabs(5))
    };
    format!(
        "{}{}{}<input\n{}id=\"{}\"\n{}type=\"{}\"\n{}{}{}{}{}{}{}{}{}/>\n{}</li>",
        field.open(),
        field.heading(true),
        tabs(4),
        tabs(5),
        field.input_id(),
        tabs(5),
        attr(field.kind),
        tabs(5),
        field.describedby(),
        tabs(5),
        field.attrs.print(),
        tabs(5),
        value,
        tabs(5),
        field.link(),
        tabs(5),
        tabs(4),
    )
}

/// A `<textarea>` of five rows.
pub(super) fn textarea(field: &Field) -> String {
    let mut attrs = Attrs {
        list: field.attrs.list.clone(),
        value_set: false,
    };
    if !attrs.list.iter().any(|(name, _)| name == "rows") {
        attrs.list.push(("rows".into(), "5".into()));
    }
    format!(
        "{}{}{}<textarea\n{}id=\"{}\"\n{}{}{}{}{}{}{}>{}</textarea>\n{}</li>",
        field.open(),
        field.heading(true),
        tabs(4),
        tabs(5),
        field.input_id(),
        tabs(5),
        field.describedby(),
        tabs(5),
        attrs.print(),
        tabs(5),
        field.link(),
        tabs(4),
        String::from_utf8_lossy(&esc_textarea(field.value.as_bytes())),
        tabs(4),
    )
}

pub(super) fn checkbox(field: &Field) -> String {
    let checked = if field.value == "1" {
        " checked='checked'"
    } else {
        ""
    };
    let described = if field.description.is_empty() {
        String::new()
    } else {
        format!("{}{}{}", tabs(6), field.description_span(), tabs(5))
    };
    format!(
        "{open}{t4}<span class=\"customize-inside-control-row\">\n{t5}<input\n{t6}id=\"{input}\"\n{t6}{by}{t6}type=\"checkbox\"\n{t6}value=\"{value}\"\n{t6}{link}{t6}{checked}{t5}/>\n{t5}<label for=\"{input}\">{label}</label>\n{t5}{described}{t4}</span>\n{t4}</li>",
        open = field.open(),
        t4 = tabs(4),
        t5 = tabs(5),
        t6 = tabs(6),
        input = field.input_id(),
        by = field.describedby(),
        value = attr(field.value),
        link = field.link(),
        label = html(field.label),
    )
}

pub(super) fn radio(field: &Field, choices: &[(&str, &str)]) -> String {
    let mut out = format!("{}{}\n{}", field.open(), field.heading(false), tabs(4));
    for (value, label) in choices {
        let id = format!("{}-radio-{}", field.input_id(), attr(value));
        let checked = if field.value == *value {
            " checked='checked'"
        } else {
            ""
        };
        out.push_str(&format!(
            "{t5}<span class=\"customize-inside-control-row\">\n{t6}<input\n{t7}id=\"{id}\"\n{t7}type=\"radio\"\n{t7}{described}{t7}value=\"{value}\"\n{t7}name=\"_customize-radio-{name}\"\n{t7}{link}{t7}{checked}{t7}/>\n{t6}<label for=\"{id}\">{label}</label>\n{t5}</span>\n{t4}",
            t4 = tabs(4),
            t5 = tabs(5),
            t6 = tabs(6),
            t7 = tabs(7),
            described = field.describedby(),
            value = attr(value),
            name = attr(field.id),
            link = field.link(),
            label = html(label),
        ));
    }
    out.push_str(&format!("{}</li>", tabs(4)));
    out
}

pub(super) fn select(field: &Field, choices: &[(&str, &str)]) -> String {
    let mut out = format!(
        "{}{}\n{}<select id=\"{}\" {} {}>\n{}",
        field.open(),
        field.heading(true),
        tabs(4),
        field.input_id(),
        field.describedby(),
        field.link(),
        tabs(5),
    );
    for (value, label) in choices {
        let selected = if field.value == *value {
            " selected='selected'"
        } else {
            ""
        };
        out.push_str(&format!(
            "<option value=\"{}\"{selected}>{}</option>",
            attr(value),
            html(label)
        ));
    }
    out.push_str(&format!("{}</select>\n{}</li>", tabs(4), tabs(4)));
    out
}

/// A `wp_dropdown_pages()` control: `dropdown` is the `<select>` it
/// printed, or empty where there is no page.
pub(super) fn dropdown_pages(field: &Field, dropdown: &str, allow_addition: bool) -> String {
    let name = format!("_customize-dropdown-pages-{}", attr(field.id));
    let mut select = if dropdown.is_empty() {
        format!(
            "<select id=\"{name}\" name=\"{name}\"><option value=\"0\">&mdash; Select &mdash;</option></select>"
        )
    } else {
        dropdown.to_string()
    };
    select = select.replacen(
        "<select",
        &format!(
            "<select {} id=\"{}\" {}",
            field.link(),
            field.input_id(),
            field.describedby()
        ),
        1,
    );
    let mut out = format!(
        "{}{}\n{}{select}",
        field.open(),
        field.heading(true),
        tabs(4)
    );
    if allow_addition {
        out.push_str(&format!(
            "{}{}<button type=\"button\" class=\"button-link add-new-toggle\">\n{}+ Add Page{}</button>\n{}<div class=\"new-content-item-wrapper\">\n{}<label for=\"create-input-{id}\">New page title</label>\n{}<div class=\"new-content-item\">\n{}<input type=\"text\" id=\"create-input-{id}\" class=\"create-item-input form-required\">\n{}<button type=\"button\" class=\"button add-content\">Add</button>\n{}</div>\n{}<span id=\"create-input-{id}-error\" class=\"create-item-error error-message\" style=\"display: none;\">Please enter a page title</span>\n\n{}</div>\n{}",
            tabs(4),
            tabs(5),
            tabs(6),
            tabs(5),
            tabs(5),
            tabs(6),
            tabs(6),
            tabs(7),
            tabs(7),
            tabs(6),
            tabs(6),
            tabs(5),
            tabs(4),
            id = attr(field.id),
        ));
    } else {
        // The template's two skipped lines leave their indentation.
        out.push_str(&tabs(4));
    }
    out.push_str(&format!("{}</li>", tabs(4)));
    out
}

/// The header image control, which prints its own `render_content()`:
/// `intro` is the sentence it opens with, `video` whether the theme
/// supports a header video, `upload` whether the user may upload.
pub(super) fn header(field: &Field, intro: &str, video: bool, upload: bool) -> String {
    let title = if video {
        format!(
            "<span class=\"customize-control-title\">{}</span>",
            field.label
        )
    } else {
        String::new()
    };
    let buttons = if upload {
        "\t\t\t\t<button type=\"button\" style=\"display:none\"  class=\"button remove\" aria-label=\"Hide header image\">Hide image</button>\n\t\t\t\t<button type=\"button\" class=\"button new \" id=\"header_image-button\" aria-label=\"Add Header Image\">Add Image</button>\n\t\t\t\t"
    } else {
        ""
    };
    format!(
        "{}\t\t<div class=\"customize-control-content\">\n\t\t\t{title}\t\t\t<div class=\"customize-control-notifications-container\"></div>\n\t\t\t<p class=\"customizer-section-intro customize-control-description\">\n\t\t\t\t{intro}\t\t\t</p>\n\t\t\t<div class=\"current\">\n\t\t\t\t<label for=\"header_image-button\">\n\t\t\t\t\t<span class=\"customize-control-title\">\n\t\t\t\t\t\tCurrent header\t\t\t\t\t</span>\n\t\t\t\t</label>\n\t\t\t\t<div class=\"container\">\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t\t<div class=\"actions\">\n\t\t\t\t{buttons}\t\t\t</div>\n\t\t\t<div class=\"choices\">\n\t\t\t\t<span class=\"customize-control-title header-previously-uploaded\">\n\t\t\t\t\tPreviously uploaded\t\t\t\t</span>\n\t\t\t\t<div class=\"uploaded\">\n\t\t\t\t\t<div class=\"list\">\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t\t<span class=\"customize-control-title header-default\">\n\t\t\t\t\tSuggested\t\t\t\t</span>\n\t\t\t\t<div class=\"default\">\n\t\t\t\t\t<div class=\"list\">\n\t\t\t\t\t</div>\n\t\t\t\t</div>\n\t\t\t</div>\n\t\t</div>\n\t\t</li>",
        field.open()
    )
}
