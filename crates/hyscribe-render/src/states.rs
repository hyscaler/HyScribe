// SPDX-License-Identifier: AGPL-3.0-or-later

//! The block states support: `wp_render_block_states_support()`, which
//! turns the pseudo-class and viewport states of a block's `style`
//! attribute (`:hover`, `@mobile`, their elements) into rules for a class of
//! its own.

use hyscribe_html::TagProcessor;
use hyscribe_phpser::{Key, Value, php_trim};
use hyscribe_theme_json::{
    GlobalStyles, block_pseudo_selectors, css_selector, element_pseudo_selectors, elements,
    kebab_case, state_text_clip_escape, state_text_fill_reset,
};

use crate::dimensions::explicit;
use crate::layout::{Rule, has_support, string, unique_id};
use crate::registry::BlockType;
use crate::style::parse_block_styles;

fn key(name: &str) -> Key {
    Key::String(name.as_bytes().to_vec())
}

fn assoc<'k>(entries: impl IntoIterator<Item = (&'k str, Value)>) -> Value {
    Value::Array(entries.into_iter().map(|(k, v)| (key(k), v)).collect())
}

/// `array_replace_recursive( $target, $source )`.
fn replace_recursive(target: Vec<(Key, Value)>, source: &[(Key, Value)]) -> Vec<(Key, Value)> {
    let mut merged = target;
    for (name, value) in source {
        match merged.iter_mut().find(|(k, _)| k == name) {
            Some((_, Value::Array(existing))) if matches!(value, Value::Array(_)) => {
                let inner = value.as_array().unwrap_or_default();
                *existing = replace_recursive(std::mem::take(existing), inner);
            }
            Some(entry) => entry.1 = value.clone(),
            None => merged.push((name.clone(), value.clone())),
        }
    }
    merged
}

/// `wp_merge_state_style_objects()`: nested arrays merge, anything else of
/// the source wins; what is not an array counts as none.
fn merge_objects(target: Option<&Value>, source: Option<&Value>) -> Value {
    let mut merged = target
        .and_then(Value::as_array)
        .unwrap_or_default()
        .to_vec();
    for (name, value) in source.and_then(Value::as_array).unwrap_or_default() {
        let existing = merged.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        let new = match (value, existing) {
            (Value::Array(_), Some(Value::Array(_))) => merge_objects(existing, Some(value)),
            _ => value.clone(),
        };
        set_key(&mut merged, name, new);
    }
    Value::Array(merged)
}

/// `$array[ $key ] = $value`: an existing key keeps its place.
fn set_key(entries: &mut Vec<(Key, Value)>, name: &Key, value: Value) {
    match entries.iter_mut().find(|(k, _)| k == name) {
        Some(entry) => entry.1 = value,
        None => entries.push((name.clone(), value)),
    }
}

/// `$style` without the given keys.
fn without(style: &Value, keys: &[&str]) -> Value {
    Value::Array(
        style
            .as_array()
            .unwrap_or_default()
            .iter()
            .filter(|(k, _)| !keys.iter().any(|name| *k == key(name)))
            .cloned()
            .collect(),
    )
}

/// `wp_normalize_state_preset_vars()`: `var:preset|color|slug` as its CSS
/// variable.
fn normalize_vars(value: &Value) -> Value {
    match value {
        Value::Array(entries) => Value::Array(
            entries
                .iter()
                .map(|(k, v)| (k.clone(), normalize_vars(v)))
                .collect(),
        ),
        Value::String(text) if text.starts_with(b"var:preset|") => {
            let text = String::from_utf8_lossy(text.get(4..).unwrap_or_default()).into_owned();
            let mut parts: Vec<String> = text.split('|').map(str::to_owned).collect();
            if let [_, _, slug] = parts.as_mut_slice() {
                *slug = kebab_case(slug);
            }
            string(format!("var(--wp--{})", parts.join("--")))
        }
        other => other.clone(),
    }
}

/// `wp_get_state_style_with_fallback_dimension_styles()`: an explicit
/// aspect ratio unsets the heights, a height unsets the aspect ratio.
fn with_fallback_dimensions(style: &Value) -> Value {
    let dimensions = match style.get_str("dimensions") {
        Some(dimensions @ Value::Array(entries)) if !entries.is_empty() => dimensions,
        _ => return style.clone(),
    };
    let replacement = if explicit(dimensions.get_str("aspectRatio")) {
        vec![("minHeight", string("unset")), ("height", string("unset"))]
    } else {
        let filled = |name: &str| match dimensions.get_str(name) {
            Some(Value::String(text)) => !php_trim(text).is_empty(),
            Some(value @ (Value::Int(_) | Value::Float(_))) => !value.to_php_string().is_empty(),
            _ => false,
        };
        if filled("minHeight") || filled("height") {
            vec![("aspectRatio", string("unset"))]
        } else {
            return style.clone();
        }
    };
    let mut merged = style.as_array().unwrap_or_default().to_vec();
    let own = assoc(replacement);
    let current = merged
        .iter()
        .find(|(k, _)| *k == key("dimensions"))
        .map(|(_, v)| v.as_array().unwrap_or_default().to_vec())
        .unwrap_or_default();
    let updated = replace_recursive(current, own.as_array().unwrap_or_default());
    set_key(&mut merged, &key("dimensions"), Value::Array(updated));
    Value::Array(merged)
}

/// A rule of a state: `state` is `:hover` and the like, empty for none.
struct StateRule {
    state: String,
    selector: Option<String>,
    declarations: Vec<(String, Value)>,
    group: Option<String>,
}

/// `wp_add_block_state_style_rule()`.
fn add_rule(
    rules: &mut Vec<StateRule>,
    state: &str,
    selector: Option<&str>,
    style: &Value,
    group: Option<&str>,
    base: Option<&Value>,
) {
    if !matches!(style, Value::Array(entries) if !entries.is_empty()) {
        return;
    }
    let style = with_fallback_dimensions(style);
    let compiled = without(&style, &["layout"]);
    let mut declarations = parse_block_styles(&normalize_vars(&compiled), false).declarations;
    // The style parser emits neither `text-align` nor, for a state that
    // paints no background of its own, `background-image`, so these never
    // replace a declaration.
    let mut put = |name: &str, value: Value| declarations.push((name.to_owned(), value));
    if let Some(Value::String(align)) = style.get_path(&["typography", "textAlign"])
        && !php_trim(align).is_empty()
    {
        put("text-align", Value::String(align.clone()));
    }
    if let Some(base) = base {
        let base_clip = match base.get_path(&["background", "backgroundClip"]) {
            Some(Value::String(clip)) => String::from_utf8_lossy(clip).into_owned(),
            _ => String::new(),
        };
        if state_text_clip_escape(&style, &base_clip) {
            put("background-image", string("unset"));
        }
        if state_text_fill_reset(&style) {
            put("-webkit-text-fill-color", string("currentColor"));
        }
    }
    if declarations.is_empty() {
        return;
    }
    rules.push(StateRule {
        state: state.to_owned(),
        selector: selector.map(str::to_owned),
        declarations,
        group: group.map(str::to_owned),
    });
}

/// A style and the selector its feature has, if any.
type Group = (Option<String>, Vec<(Key, Value)>);

/// `wp_get_state_style_groups()`: the style split by the selector each
/// feature has in the block's `selectors`.
fn style_groups(state_style: &Value, selectors: &Value) -> Vec<(Option<String>, Value)> {
    let mut groups: Vec<Group> = Vec::new();
    let mut add = |selector: Option<String>, style: Vec<(Key, Value)>| {
        let same = |known: &Option<String>| {
            known.clone().unwrap_or_default() == selector.clone().unwrap_or_default()
        };
        match groups.iter_mut().find(|(known, _)| same(known)) {
            Some((_, existing)) => *existing = replace_recursive(std::mem::take(existing), &style),
            None => groups.push((selector, style)),
        }
    };
    let text = |value: Option<&Value>| match value {
        Some(Value::String(text)) => Some(String::from_utf8_lossy(text).into_owned()),
        _ => None,
    };
    let root = text(selectors.get_str("root"));
    for (feature, styles) in state_style.as_array().unwrap_or_default() {
        let Key::String(name) = feature else {
            continue;
        };
        let name = String::from_utf8_lossy(name).into_owned();
        let feature_selectors = selectors.get_str(&name).filter(|v| **v != Value::Null);
        match (feature_selectors, styles) {
            (Some(Value::String(selector)), _) => add(
                Some(String::from_utf8_lossy(selector).into_owned()),
                vec![(feature.clone(), styles.clone())],
            ),
            (Some(feature_selectors @ Value::Array(_)), Value::Array(own)) => {
                let mut remaining = own.clone();
                for (sub, sub_selector) in feature_selectors.as_array().unwrap_or_default() {
                    let (Key::String(sub_name), Value::String(sub_selector)) = (sub, sub_selector)
                    else {
                        continue;
                    };
                    if sub_name == b"root" || !own.iter().any(|(k, _)| k == sub) {
                        continue;
                    }
                    let value = own.iter().find(|(k, _)| k == sub).map(|(_, v)| v.clone());
                    add(
                        Some(String::from_utf8_lossy(sub_selector).into_owned()),
                        vec![(
                            feature.clone(),
                            Value::Array(vec![(sub.clone(), value.unwrap_or_default())]),
                        )],
                    );
                    remaining.retain(|(k, _)| k != sub);
                }
                if !remaining.is_empty() {
                    let selector = text(feature_selectors.get_str("root")).or_else(|| root.clone());
                    add(selector, vec![(feature.clone(), Value::Array(remaining))]);
                }
            }
            _ => add(root.clone(), vec![(feature.clone(), styles.clone())]),
        }
    }
    groups
        .into_iter()
        .map(|(selector, style)| (selector, Value::Array(style)))
        .collect()
}

/// `wp_split_selector_list()`: a selector list at the commas outside
/// parentheses.
fn split_selectors(selector: &str) -> Vec<String> {
    if !selector.contains(',') {
        return vec![selector.to_owned()];
    }
    let mut selectors = Vec::new();
    let mut current = String::new();
    let mut depth = 0;
    for char in selector.chars() {
        match char {
            '(' => depth += 1,
            ')' if depth > 0 => depth -= 1,
            ',' if depth == 0 => {
                selectors.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(char);
    }
    selectors.push(current);
    selectors
}

/// `wp_get_block_state_element_selectors()`: the selector of each element
/// inside the block.
fn element_selectors(root: &str) -> Vec<(String, String)> {
    if root.trim().is_empty() {
        return Vec::new();
    }
    let blocks = split_selectors(root);
    let mut found = Vec::new();
    for (name, element) in elements() {
        let mut selectors: Vec<String> = Vec::new();
        for block in &blocks {
            let block = block.trim();
            if block.is_empty() {
                continue;
            }
            if block == *element {
                selectors = vec![(*element).to_owned()];
                break;
            }
            let prefix = format!("{block} ");
            if !element.contains(',') {
                selectors.push(format!("{prefix}{element}"));
                continue;
            }
            let prepended: Vec<String> = split_selectors(element)
                .iter()
                .map(|selector| format!("{prefix}{selector}"))
                .collect();
            selectors.push(prepended.join(","));
        }
        if !selectors.is_empty() {
            found.push(((*name).to_owned(), selectors.join(",")));
        }
    }
    found
}

/// `wp_get_state_selector_ancestor()`: the leading ancestor of a block
/// selector that belongs to another block, with the combinator after it.
fn selector_ancestor(selector: &str, block_name: &str) -> String {
    let bytes = selector.as_bytes();
    let class_len = bytes.strip_prefix(b".wp-block-").map_or(0, |rest| {
        rest.iter()
            .take_while(|b| b.is_ascii_alphanumeric() || **b == b'-' || **b == b'_')
            .count()
    });
    if block_name.is_empty() || class_len == 0 {
        return String::new();
    }
    let class = selector
        .get(1..".wp-block-".len() + class_len)
        .unwrap_or_default();
    if class == default_classname(block_name) {
        return String::new();
    }
    let combinators = b" \t\n\r\x0c>+~";
    let (mut ancestor, mut next, mut depth, mut at) = (0, Vec::new(), 0, 0);
    while let Some(&byte) = bytes.get(at) {
        if byte == b'(' || byte == b'[' {
            depth += 1;
        } else if (byte == b')' || byte == b']') && depth > 0 {
            depth -= 1;
        } else if depth == 0 && combinators.contains(&byte) {
            if ancestor > 0 {
                break;
            }
            let run = bytes
                .iter()
                .skip(at)
                .take_while(|b| combinators.contains(b))
                .count();
            ancestor = at + run;
            at = ancestor;
            continue;
        } else if depth == 0 && ancestor > 0 {
            next.push(byte);
        }
        at += 1;
    }
    let next = String::from_utf8_lossy(&next);
    if next.is_empty() || next.contains(".wp-block-") {
        return String::new();
    }
    selector.get(..ancestor).unwrap_or_default().to_owned()
}

/// `wp_get_block_default_classname()`.
fn default_classname(block_name: &str) -> String {
    let name = block_name.replace('/', "-");
    format!("wp-block-{}", name.strip_prefix("core-").unwrap_or(&name))
}

/// `wp_build_state_selector()`.
fn state_selector(
    base: &str,
    block_selector: Option<&str>,
    state: &str,
    block_name: &str,
) -> String {
    let Some(block_selector) = block_selector.filter(|s| !s.trim().is_empty()) else {
        return format!("{base}{state}");
    };
    let mut scoped = Vec::new();
    for selector in split_selectors(block_selector) {
        let selector = selector.trim();
        if selector.is_empty() {
            continue;
        }
        let ancestor = selector_ancestor(selector, block_name);
        let selector = selector.get(ancestor.len()..).unwrap_or_default();
        let lead = leading_compound(selector);
        scoped.push(match lead {
            Some(len) => format!(
                "{ancestor}{base}{}{state}",
                selector.get(len..).unwrap_or_default()
            ),
            None => format!("{ancestor}{base}{state}"),
        });
    }
    if scoped.is_empty() {
        format!("{base}{state}")
    } else {
        scoped.join(", ")
    }
}

/// The length of what `/^([.#]?[-_a-zA-Z0-9]+|\[[^\]]+\])/` matches.
fn leading_compound(selector: &str) -> Option<usize> {
    let bytes = selector.as_bytes();
    let word = |b: &u8| b.is_ascii_alphanumeric() || *b == b'-' || *b == b'_';
    let start = usize::from(matches!(bytes.first(), Some(b'.' | b'#')));
    let run = bytes.iter().skip(start).take_while(|b| word(b)).count();
    if run > 0 {
        return Some(start + run);
    }
    if bytes.first() == Some(&b'[') {
        let close = bytes.iter().position(|b| *b == b']')?;
        return (close > 1).then_some(close + 1);
    }
    None
}

/// The block being rendered, as the state rules need it.
struct Scope<'a> {
    block_type: &'a BlockType,
    selectors: &'a Value,
    root_selector: &'a str,
}

/// `wp_get_block_state_style_rules()`.
fn state_rules(
    states: &[(&str, &Value)],
    scope: &Scope<'_>,
    group: Option<&str>,
    base: Option<&Value>,
) -> Vec<StateRule> {
    let base = base.filter(|_| has_support(scope.block_type, &["background", "backgroundClip"]));
    let selectors = match scope.selectors {
        selectors @ Value::Array(_) => selectors,
        _ => &Value::Array(Vec::new()),
    };
    let mut rules = Vec::new();
    for (state, style) in states {
        for (selector, group_style) in style_groups(style, selectors) {
            add_rule(
                &mut rules,
                state,
                selector.as_deref(),
                &group_style,
                group,
                base,
            );
        }
    }
    rules
}

fn nonempty_array(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| matches!(v, Value::Array(entries) if !entries.is_empty()))
}

/// `wp_render_block_states_support()`: the block's content with the class
/// of its state rules, and the rules for the block supports store.
pub(crate) fn render(
    html: Vec<u8>,
    attributes: &Value,
    block_name: &str,
    block_type: &BlockType,
    global: &GlobalStyles,
) -> (Vec<u8>, Vec<Rule>) {
    let Some(style) = nonempty_array(attributes.get_str("style")) else {
        return (html, Vec::new());
    };
    if html.is_empty() {
        return (html, Vec::new());
    }
    let own;
    let (root_selector, selectors) = match global.block_selectors(block_name) {
        Some(known) => known,
        None => {
            own = css_selector(block_name, &block_type.selectors, &block_type.supports);
            (own.as_str(), &block_type.selectors)
        }
    };
    let scope = Scope {
        block_type,
        selectors,
        root_selector,
    };
    let pseudos = block_pseudo_selectors(block_name);
    let mut nested: Vec<&str> = vec!["elements"];
    nested.extend(pseudos);
    let default_root = without(style, &nested);
    let queries = global.viewport_media_queries();
    let mut rules = Vec::new();
    for pseudo in pseudos {
        if let Some(own) = nonempty_array(style.get_str(pseudo)) {
            rules.extend(state_rules(
                &[(pseudo, own)],
                &scope,
                None,
                Some(&default_root),
            ));
        }
    }
    for (breakpoint, media_query) in &queries {
        let Some(state) = nonempty_array(style.get_str(breakpoint)) else {
            continue;
        };
        let root_state = without(state, &nested);
        let has_root = matches!(&root_state, Value::Array(entries) if !entries.is_empty());
        if has_root {
            rules.extend(state_rules(
                &[("", &root_state)],
                &scope,
                Some(media_query),
                Some(&default_root),
            ));
        }
        if let Some(Value::Array(own_elements)) = nonempty_array(state.get_str("elements")) {
            let element_selectors = element_selectors(scope.root_selector);
            for (name, element_style) in own_elements {
                let Key::String(name) = name else { continue };
                let name = String::from_utf8_lossy(name).into_owned();
                let Some(element_style) = nonempty_array(Some(element_style)) else {
                    continue;
                };
                let Some((_, selector)) = element_selectors.iter().find(|(n, _)| *n == name) else {
                    continue;
                };
                let pseudo_states = element_pseudo_selectors(&name);
                let root_element = without(element_style, pseudo_states);
                add_rule(
                    &mut rules,
                    "",
                    Some(selector),
                    &root_element,
                    Some(media_query),
                    None,
                );
                for pseudo in pseudo_states {
                    if let Some(own) = nonempty_array(element_style.get_str(pseudo)) {
                        add_rule(
                            &mut rules,
                            pseudo,
                            Some(selector),
                            own,
                            Some(media_query),
                            None,
                        );
                    }
                }
            }
        }
        for pseudo in pseudos {
            if let Some(own) = nonempty_array(state.get_str(pseudo)) {
                let base = merge_objects(Some(&default_root), Some(&root_state));
                rules.extend(state_rules(
                    &[(pseudo, own)],
                    &scope,
                    Some(media_query),
                    Some(&base),
                ));
            }
        }
    }
    if rules.is_empty() {
        return (html, Vec::new());
    }
    let class = unique_class(block_name, &rules);
    let store = store_rules(&rules, &class, block_name);
    let mut tags = TagProcessor::new(&html);
    if tags.next_tag(None, None) {
        tags.add_class(class.as_bytes());
    }
    (tags.get_updated_html().to_vec(), store)
}

/// `wp_get_block_state_unique_class()`.
fn unique_class(block_name: &str, rules: &[StateRule]) -> String {
    let rules = rules.iter().map(|rule| {
        let mut entries = vec![
            ("state", string(rule.state.as_str())),
            (
                "selector",
                rule.selector.as_deref().map_or(Value::Null, string),
            ),
            (
                "declarations",
                Value::Array(
                    rule.declarations
                        .iter()
                        .map(|(p, v)| (key(p), v.clone()))
                        .collect(),
                ),
            ),
        ];
        if let Some(group) = &rule.group {
            entries.push(("rules_group", string(group.as_str())));
        }
        assoc(entries)
    });
    let data = assoc([
        ("blockName", string(block_name)),
        (
            "rules",
            Value::Array(
                rules
                    .enumerate()
                    .map(|(i, rule)| (Key::Int(i as i64), rule))
                    .collect(),
            ),
        ),
    ]);
    unique_id(&data, "wp-states-")
}

/// The rules the style engine stores: each declaration `!important`, and
/// the border styles the declarations lack as a plain rule after it.
fn store_rules(rules: &[StateRule], class: &str, block_name: &str) -> Vec<Rule> {
    let mut store = Vec::new();
    for rule in rules {
        let selector = state_selector(
            &format!(".{class}"),
            rule.selector.as_deref(),
            &rule.state,
            block_name,
        );
        let important = with_background_reset(&rule.declarations)
            .into_iter()
            .filter_map(|(property, value)| {
                let text = value.to_php_string();
                (!php_trim(&text).is_empty()).then(|| {
                    let text = String::from_utf8_lossy(&text).into_owned();
                    (property, string(format!("{text} !important")))
                })
            })
            .collect();
        store.push(Rule {
            selector: selector.clone(),
            declarations: important,
            group: rule.group.clone(),
        });
        let fallback: Vec<(String, Value)> = border_fallbacks(&rule.declarations)
            .into_iter()
            .filter(|(property, _)| !rule.declarations.iter().any(|(p, _)| p == property))
            .collect();
        if !fallback.is_empty() {
            store.push(Rule {
                selector,
                declarations: fallback,
                group: rule.group.clone(),
            });
        }
    }
    store
}

/// `wp_get_state_declarations_with_background_resets()`.
fn with_background_reset(declarations: &[(String, Value)]) -> Vec<(String, Value)> {
    let has = |name: &str| {
        declarations
            .iter()
            .any(|(p, v)| p == name && !v.to_php_string().is_empty())
    };
    let mut out = declarations.to_vec();
    if has("background-color") && !has("background") && !has("background-image") {
        // A background image of any value would have made `has` true.
        out.push(("background-image".to_owned(), string("unset")));
    }
    out
}

/// `wp_get_state_declarations_with_fallback_border_styles()`: the border
/// style a color or width needs to show, as the declarations that get added.
fn border_fallbacks(declarations: &[(String, Value)]) -> Vec<(String, Value)> {
    let has = |name: &str| {
        declarations
            .iter()
            .any(|(p, v)| p == name && !v.to_php_string().is_empty())
    };
    let mut added = Vec::new();
    let style = has("border-style");
    if !style && (has("border-color") || has("border-width")) {
        added.push(("border-style".to_owned(), string("solid")));
    }
    for side in ["top", "right", "bottom", "left"] {
        let side_style = has(&format!("border-{side}-style"));
        if !style
            && !side_style
            && (has(&format!("border-{side}-color")) || has(&format!("border-{side}-width")))
        {
            added.push((format!("border-{side}-style"), string("solid")));
        }
    }
    added
}

#[cfg(test)]
mod tests;
