// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress's default block template types and template part areas.

use hyscribe_model::hooks;
use hyscribe_phpser::{Key, Value};

use crate::post::POST_FORMATS;
use crate::theme::Theme;

/// `get_default_block_template_types()` but the post formats': each slug,
/// title and description.
pub const DEFAULT_TYPES: [(&str, &str, &str); 16] = [
    (
        "index",
        "Index",
        "Used as a fallback template for all pages when a more specific template is not defined.",
    ),
    (
        "home",
        "Blog Home",
        "Displays the latest posts as either the site homepage or as the \"Posts page\" as defined under reading settings. If it exists, the Front Page template overrides this template when posts are shown on the homepage.",
    ),
    (
        "front-page",
        "Front Page",
        "Displays your site's homepage, whether it is set to display latest posts or a static page. The Front Page template takes precedence over all templates.",
    ),
    (
        "singular",
        "Single Entries",
        "Displays any single entry, such as a post or a page. This template will serve as a fallback when a more specific template (e.g. Single Post, Page, or Attachment) cannot be found.",
    ),
    (
        "single",
        "Single Posts",
        "Displays a single post on your website unless a custom template has been applied to that post or a dedicated template exists.",
    ),
    (
        "page",
        "Pages",
        "Displays a static page unless a custom template has been applied to that page or a dedicated template exists.",
    ),
    (
        "archive",
        "All Archives",
        "Displays any archive, including posts by a single author, category, tag, taxonomy, custom post type, and date. This template will serve as a fallback when more specific templates (e.g. Category or Tag) cannot be found.",
    ),
    (
        "author",
        "Author Archives",
        "Displays a single author's post archive. This template will serve as a fallback when a more specific template (e.g. Author: Admin) cannot be found.",
    ),
    (
        "category",
        "Category Archives",
        "Displays a post category archive. This template will serve as a fallback when a more specific template (e.g. Category: Recipes) cannot be found.",
    ),
    (
        "taxonomy",
        "Taxonomy",
        "Displays a custom taxonomy archive. Like categories and tags, taxonomies have terms which you use to classify things. For example: a taxonomy named \"Art\" can have multiple terms, such as \"Modern\" and \"18th Century.\" This template will serve as a fallback when a more specific template (e.g. Taxonomy: Art) cannot be found.",
    ),
    (
        "date",
        "Date Archives",
        "Displays a post archive when a specific date is visited (e.g., example.com/2023/).",
    ),
    (
        "tag",
        "Tag Archives",
        "Displays a post tag archive. This template will serve as a fallback when a more specific template (e.g. Tag: Pizza) cannot be found.",
    ),
    (
        "attachment",
        "Attachment Pages",
        "Displays when a visitor views the dedicated page that exists for any media attachment.",
    ),
    (
        "search",
        "Search Results",
        "Displays when a visitor performs a search on your website.",
    ),
    (
        "privacy-policy",
        "Privacy Policy",
        "Displays your site's Privacy Policy page.",
    ),
    (
        "404",
        "Page: 404",
        "Displays when a visitor views a non-existent page, such as a dead link or a mistyped URL.",
    ),
];

/// The slugs of `get_default_block_template_types()`, in its order.
pub(crate) fn default_slugs() -> impl Iterator<Item = String> {
    let formats = POST_FORMATS.iter();
    let formats = formats.map(|(slug, _)| format!("taxonomy-post_format-post-format-{slug}"));
    DEFAULT_TYPES
        .iter()
        .map(|(slug, _, _)| slug.to_string())
        .chain(formats)
}

/// `get_default_block_template_types()`'s title and description of `slug`.
pub fn default_type(slug: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let found = DEFAULT_TYPES
        .iter()
        .find(|(name, _, _)| name.as_bytes() == slug)
        .map(|(_, title, description)| {
            (title.as_bytes().to_vec(), description.as_bytes().to_vec())
        });
    found.or_else(|| {
        let format = slug.strip_prefix(b"taxonomy-post_format-post-format-")?;
        let (_, name) = POST_FORMATS
            .iter()
            .find(|(format_slug, _)| format_slug.as_bytes() == format)?;
        Some((
            format!("Post Format: {name}").into_bytes(),
            format!("Displays the {name} post format archive.").into_bytes(),
        ))
    })
}

/// [`default_type`] with the theme's `default_template_types` filter: the
/// types it adds or retitles come first.
pub fn theme_default_type(theme: &Theme, slug: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let filtered = theme
        .default_template_types()
        .into_iter()
        .find(|(name, _, _)| name == slug)
        .map(|(_, title, description)| (title, description));
    filtered.or_else(|| default_type(slug))
}

/// The filter over the template part areas.
const AREAS_FILTER: &str = "default_wp_template_part_areas";

/// Whether an extension or the theme may change the template part areas.
pub(crate) fn areas_filtered() -> bool {
    hooks::has_filter(AREAS_FILTER)
}

/// `get_allowed_block_template_part_areas()`: core's areas through the
/// filter, each as the editor is given it. An answer that is no list leaves
/// core's, where PHP ends in a fatal error.
pub fn part_areas() -> Value {
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let areas = PART_AREAS.iter().zip(0..).map(|(area, at)| {
        let fields = [
            ("area", area.area),
            ("label", area.label),
            ("description", area.description),
            ("icon", area.icon),
            ("area_tag", area.tag),
        ];
        let fields = fields.map(|(name, value)| (Key::String(name.into()), text(value)));
        (Key::Int(at), Value::Array(fields.to_vec()))
    });
    let core = Value::Array(areas.collect());
    if !areas_filtered() {
        return core;
    }
    match hooks::apply_filters_among_untyped(AREAS_FILTER, core.clone(), Vec::new()) {
        areas @ Value::Array(_) => areas,
        _ => core,
    }
}

/// An area of [`part_areas`] that has a name.
pub struct PartArea {
    /// The `area` value a template part stores, such as `header`.
    pub area: Vec<u8>,
    /// Its other fields, as [`part_areas`] gives them.
    fields: Value,
}

impl PartArea {
    /// The field `name` as text, empty when the area has none.
    pub fn text(&self, name: &str) -> Vec<u8> {
        self.fields
            .get_str(name)
            .map(Value::to_php_string)
            .unwrap_or_default()
    }
}

/// The areas of [`part_areas`], those without a name left out.
pub fn named_areas() -> Vec<PartArea> {
    let areas = part_areas();
    let areas = areas.as_array().unwrap_or_default().iter();
    let named = areas.filter_map(|(_, fields)| {
        let area = fields.get_str("area")?.as_bytes()?.to_vec();
        let fields = fields.clone();
        Some(PartArea { area, fields })
    });
    named.collect()
}

/// `_filter_block_template_part_area( $area )`: `uncategorized` for an area
/// that is not allowed.
pub fn allowed_area(area: &[u8]) -> Vec<u8> {
    let allowed = named_areas().iter().any(|known| known.area == area);
    if allowed { area } else { b"uncategorized" }.to_vec()
}

/// A template part area of core's.
struct Area {
    area: &'static str,
    label: &'static str,
    description: &'static str,
    icon: &'static str,
    tag: &'static str,
}

/// Core's areas, before the filter.
const PART_AREAS: [Area; 4] = [
    Area {
        area: "uncategorized",
        label: "General",
        description: "General templates often perform a specific role like displaying post content, and are not tied to any particular area.",
        icon: "layout",
        tag: "div",
    },
    Area {
        area: "header",
        label: "Header",
        description: "The Header template defines a page area that typically contains a title, logo, and main navigation.",
        icon: "header",
        tag: "header",
    },
    Area {
        area: "footer",
        label: "Footer",
        description: "The Footer template defines a page area that typically contains site credits, social links, or any other combination of blocks.",
        icon: "footer",
        tag: "footer",
    },
    Area {
        area: "navigation-overlay",
        label: "Navigation Overlay",
        description: "The Navigation Overlay template defines an overlay area that typically contains navigation links and can be toggled open and closed.",
        icon: "navigation-overlay",
        tag: "div",
    },
];

#[cfg(test)]
mod tests;
