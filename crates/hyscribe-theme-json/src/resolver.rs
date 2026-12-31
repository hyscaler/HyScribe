// SPDX-License-Identifier: AGPL-3.0-or-later

//! `WP_Theme_JSON_Resolver`: the core, blocks, theme and user layers, each
//! a `WP_Theme_JSON`, merged in that order.

use hyscribe_phpser::{Key, Value, json_decode};

use crate::blocks::Blocks;
use crate::kebab::kebab_case;
use crate::php::{self, string};
use crate::schema::latest;
use crate::theme_json::{self, Origin};
use crate::{BlockType, Sources};

/// A decoded JSON file, or an empty array where PHP gets anything else.
fn decode(json: &[u8]) -> Value {
    json_decode(json)
        .filter(|v| matches!(v, Value::Array(_)))
        .unwrap_or_else(php::array)
}

/// `get_core_data()`.
pub(crate) fn core_data(core: &[u8], blocks: &Blocks) -> Value {
    theme_json::new(decode(core), Origin::Default, blocks)
}

/// `remove_json_comments()`: `//` keys go, at every level.
fn remove_comments(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .filter(|(k, _)| php::key_str(k) != "//")
                .map(|(k, v)| (k.clone(), remove_comments(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `get_block_data()`: the styles blocks declare in `supports`.
pub(crate) fn block_data(types: &[BlockType], blocks: &Blocks) -> Value {
    let mut config = latest();
    for block in types {
        let supports = php::get(&block.metadata, &["supports"]).unwrap_or(&Value::Null);
        let path = ["styles", "blocks", block.name.as_str()];
        if let Some(style) =
            php::get(supports, &["__experimentalStyle"]).filter(|s| php::isset(Some(s)))
        {
            php::set(&mut config, &path, remove_comments(style));
        }
        let default_gap = php::get(supports, &["spacing", "blockGap", "__experimentalDefault"]);
        let gap = [
            "styles",
            "blocks",
            block.name.as_str(),
            "spacing",
            "blockGap",
        ];
        if php::isset(default_gap) && !php::isset(php::get(&config, &gap)) {
            php::set(&mut config, &gap, Value::Null);
        }
    }
    theme_json::new(config, Origin::Blocks, blocks)
}

/// The block style variation partials of a theme (`get_style_variations(
/// 'block' )`), as raw data, in path order.
fn partials(files: &[(String, Vec<u8>)], blocks: &Blocks) -> Vec<Value> {
    let mut files: Vec<&(String, Vec<u8>)> = files.iter().collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));
    files
        .into_iter()
        .filter_map(|(path, json)| {
            let decoded = json_decode(json).filter(|d| php::isset(php::get(d, &["blockTypes"])))?;
            let mut variation = theme_json::new(decoded, Origin::Theme, blocks);
            if php::empty(php::get(&variation, &["title"])) {
                let file = path.rsplit('/').next().unwrap_or_default();
                php::set(
                    &mut variation,
                    &["title"],
                    string(file.strip_suffix(".json").unwrap_or(file)),
                );
            }
            Some(variation)
        })
        .collect()
}

/// A partial's variation name: its slug, else its title in kebab case.
fn variation_name(variation: &Value) -> String {
    match php::get(variation, &["slug"]).filter(|s| php::isset(Some(s))) {
        Some(slug) => php::php_string(slug),
        None => kebab_case(&php::php_string(
            php::get(variation, &["title"]).unwrap_or(&Value::Null),
        )),
    }
}

/// The partials that apply, with their block types.
fn applicable(variations: &[Value]) -> impl Iterator<Item = (String, &Value, Vec<String>)> {
    variations.iter().filter_map(|variation| {
        let styles = php::get(variation, &["styles"]).filter(|s| !php::empty(Some(s)))?;
        let types = php::get(variation, &["blockTypes"]).filter(|t| !php::empty(Some(t)))?;
        let types = php::entries(types)
            .iter()
            .map(|(_, t)| php::php_string(t))
            .collect();
        Some((variation_name(variation), styles, types))
    })
}

/// `inject_variations_from_block_style_variation_files()`.
fn inject(mut data: Value, variations: &[Value]) -> Value {
    for (name, styles, types) in applicable(variations) {
        let mut styles = styles.clone();
        for block in types {
            for path in [
                &["styles", "variations", &name][..],
                &["styles", "blocks", &block, "variations", &name],
            ] {
                if let Some(over) = php::get(&data, path).filter(|v| !php::empty(Some(v))) {
                    php::replace_recursive(&mut styles, over);
                }
            }
            php::set(
                &mut data,
                &["styles", "blocks", &block, "variations", &name],
                styles.clone(),
            );
        }
    }
    data
}

/// The features `get_theme_support()` is asked for a classic theme's
/// settings (`get_classic_theme_supports_block_editor_settings()` and
/// `get_theme_data()`) and its stylesheet.
pub const THEME_SUPPORTS: [&str; 18] = [
    "disable-layout-styles",
    "disable-custom-colors",
    "disable-custom-font-sizes",
    "disable-custom-gradients",
    "custom-line-height",
    "custom-spacing",
    "custom-units",
    "editor-color-palette",
    "editor-font-sizes",
    "editor-gradient-presets",
    "editor-spacing-sizes",
    "default-color-palette",
    "default-gradient-presets",
    "default-font-sizes",
    "default-spacing-sizes",
    "link-color",
    "border",
    "appearance-tools",
];

/// `get_theme_support( $feature )`: false for a feature not supported, true
/// for one added without arguments, else the list of its arguments.
pub type ThemeSupport<'a> = &'a dyn Fn(&str) -> Value;

/// `get_from_editor_settings( get_classic_theme_supports_block_editor_settings() )`,
/// with what `get_theme_data()` adds to it for a theme without a `theme.json`.
fn theme_supports(has_theme_json: bool, support: ThemeSupport<'_>) -> Value {
    let mut config = latest();
    let mut put = |path: &[&str], value: Value| {
        let full: Vec<&str> = std::iter::once("settings")
            .chain(path.iter().copied())
            .collect();
        php::set(&mut config, &full, value);
    };
    let not = |feature: &str| Value::Bool(php::empty(Some(&support(feature))));
    // `current( (array) get_theme_support( $feature ) )`, where false or
    // null is no preset.
    let first = |feature: &str| {
        let first = match support(feature) {
            Value::Array(entries) => entries.into_iter().next().map(|(_, first)| first),
            other => Some(other),
        };
        first.filter(|first| !matches!(first, Value::Null | Value::Bool(false)))
    };
    put(&["color", "custom"], not("disable-custom-colors"));
    put(
        &["color", "customGradient"],
        not("disable-custom-gradients"),
    );
    put(
        &["typography", "customFontSize"],
        not("disable-custom-font-sizes"),
    );
    put(&["typography", "lineHeight"], support("custom-line-height"));
    let units = match support("custom-units") {
        Value::Bool(true) => list(&["px", "em", "rem", "vh", "vw", "%"]),
        units => units,
    };
    put(&["spacing", "units"], units);
    let palette = first("editor-color-palette");
    let gradients = first("editor-gradient-presets");
    let font_sizes = first("editor-font-sizes").map(with_px);
    let spacing_sizes = first("editor-spacing-sizes");
    let presets = [
        (
            &["color", "palette"],
            &palette,
            "default-color-palette",
            "defaultPalette",
        ),
        (
            &["color", "gradients"],
            &gradients,
            "default-gradient-presets",
            "defaultGradients",
        ),
    ];
    for (path, value, _, _) in &presets {
        if let Some(value) = value {
            put(*path, value.clone());
        }
    }
    if let Some(sizes) = &font_sizes {
        put(&["typography", "fontSizes"], sizes.clone());
    }
    put(&["spacing", "padding"], support("custom-spacing"));
    if let Some(sizes) = &spacing_sizes {
        put(&["spacing", "spacingSizes"], sizes.clone());
    }
    if has_theme_json {
        return config;
    }
    // Presets of the theme's own turn off the defaults unless it asks for them.
    let default = |given: &Option<Value>, feature: &str| {
        Value::Bool(given.is_none() || support(feature) != Value::Bool(false))
    };
    for (_, value, feature, key) in &presets {
        put(&["color", key], default(value, feature));
    }
    put(
        &["typography", "defaultFontSizes"],
        default(&font_sizes, "default-font-sizes"),
    );
    put(
        &["spacing", "defaultSpacingSizes"],
        default(&spacing_sizes, "default-spacing-sizes"),
    );
    put(&["shadow", "defaultPresets"], Value::Bool(false));
    if support("link-color") != Value::Bool(false) {
        put(&["color", "link"], Value::Bool(true));
    }
    if support("border") != Value::Bool(false) {
        for side in ["color", "radius", "style", "width"] {
            put(&["border", side], Value::Bool(true));
        }
    }
    if support("appearance-tools") != Value::Bool(false) {
        put(&["appearanceTools"], Value::Bool(true));
    }
    config
}

/// A list of strings.
fn list(items: &[&str]) -> Value {
    let entries = items.iter().enumerate();
    Value::Array(
        entries
            .map(|(at, item)| (Key::Int(at as i64), string(item)))
            .collect(),
    )
}

/// `get_from_editor_settings()`'s font sizes: a numeric `size` in pixels.
fn with_px(mut sizes: Value) -> Value {
    if let Value::Array(entries) = &mut sizes {
        for (_, size) in entries {
            let numeric = php::get(size, &["size"]).filter(|size| size.is_numeric());
            if let Some(px) = numeric.map(|size| format!("{}px", php::php_string(size))) {
                php::set(size, &["size"], string(&px));
            }
        }
    }
    sizes
}

/// `get_theme_data()`. Registers the theme's partial variations in
/// `blocks` first, as PHP does.
pub(crate) fn theme_data(
    sources: &Sources<'_>,
    (support, block_theme): (ThemeSupport<'_>, bool),
    blocks: &mut Blocks,
) -> Value {
    let variations = partials(sources.theme_styles, blocks);
    let styles: Vec<(String, String)> = applicable(&variations)
        .flat_map(|(name, _, types)| types.into_iter().map(move |t| (t, name.clone())))
        .collect();
    blocks.register_styles(&styles);
    let data = sources.theme.map_or_else(latest, decode);
    let mut theme = theme_json::new(inject(data, &variations), Origin::Theme, blocks);
    // A block theme's `get_theme_data()` runs the filter for the templates'
    // information and again for the template parts' areas, each over the
    // theme's own data; a classic theme's page asks it once.
    // The parent's own data is not in what it is handed: a second argument,
    // where a PHP plugin reads the parent's file.
    let parent = || sources.parent_theme.map(decode).into_iter().collect();
    let hook = "wp_theme_json_data_theme";
    let first = filtered_with(theme.clone(), hook, Origin::Theme, blocks, parent);
    if block_theme {
        filtered_with(theme, hook, Origin::Theme, blocks, parent);
    }
    theme = first;
    // A child theme's `theme.json` is merged into its parent's.
    if let Some(parent) = sources.parent_theme {
        let mut merged = theme_json::new(decode(parent), Origin::Theme, blocks);
        theme_json::merge(&mut merged, &theme);
        theme = merged;
    }
    let mut with_supports = theme_json::new(
        theme_supports(sources.theme.is_some(), support),
        Origin::Theme,
        blocks,
    );
    theme_json::merge(&mut with_supports, &theme);
    with_supports
}

/// `get_user_data()`: the `wp_global_styles` post, when it is a user
/// theme.json.
pub(crate) fn user_data(content: Option<&[u8]>, blocks: &Blocks) -> Value {
    let decoded = content.and_then(json_decode);
    let config = match decoded {
        Some(mut data) if !php::empty(php::get(&data, &["isGlobalStylesUserThemeJSON"])) => {
            php::unset(&mut data, &["isGlobalStylesUserThemeJSON"]);
            data
        }
        _ => php::array(),
    };
    let user = theme_json::new(config, Origin::Custom, blocks);
    filtered(user, "wp_theme_json_data_user", Origin::Custom, blocks)
}

/// `apply_filters( $hook, new WP_Theme_JSON_Data( $data, $origin ) )`: the
/// extensions' callbacks are handed the data as an array, what
/// `get_data()` gives, and answer the data to use, which becomes a
/// `WP_Theme_JSON` of the same origin, as `update_with()` makes one. An
/// answer that is not an array leaves the data as it was.
fn filtered(data: Value, hook: &str, origin: Origin, blocks: &Blocks) -> Value {
    filtered_with(data, hook, origin, blocks, Vec::new)
}

/// [`filtered`] with further arguments for the callbacks.
fn filtered_with(
    data: Value,
    hook: &str,
    origin: Origin,
    blocks: &Blocks,
    args: impl FnOnce() -> Vec<Value>,
) -> Value {
    if !hyscribe_model::hooks::has_filter(hook) {
        return data;
    }
    let answer = hyscribe_model::hooks::apply_filters_taking_any(hook, data.clone(), args);
    match answer {
        Value::Array(_) => theme_json::new(answer, origin, blocks),
        _ => data,
    }
}

/// `get_merged_data()`, and the block metadata it ends with.
pub(crate) fn merged(
    sources: &Sources<'_>,
    (support, block_theme): (ThemeSupport<'_>, bool),
) -> (Value, Blocks) {
    let mut blocks = Blocks::new(sources.blocks, sources.block_styles);
    let mut result = theme_json::new(latest(), Origin::Theme, &blocks);
    theme_json::merge(&mut result, &core_data(sources.core, &blocks));
    theme_json::merge(&mut result, &block_data(sources.blocks, &blocks));
    let theme = theme_data(sources, (support, block_theme), &mut blocks);
    theme_json::merge(&mut result, &theme);
    theme_json::merge(&mut result, &user_data(sources.user, &blocks));
    (result, blocks)
}

#[cfg(test)]
mod tests;
