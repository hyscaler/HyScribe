// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Interactivity API's server-side directive processing,
//! `WP_Interactivity_API::process_directives()`, which runs on the markup
//! of each root interactive block.
//!
//! The `interactive`, `router-region`, `context`, `bind`, `class`, `style`,
//! `text`, `html` and `each` directives are processed, against the server
//! state ported blocks register (the accordion's `isOpen`, derived from its
//! item's context) and the state extensions seeded. `data-wp-html` renders
//! only the token `wp_interactivity_as_dangerous_html()` returns, which
//! nothing in HyScribe
//! creates, so it always empties its element. `data-wp-router-region` leaves
//! the markup as it is: [`Directed::router_region`] tells the caller, which
//! adds what the first one of a page brings.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use crate::formatting::find;
use hyscribe_html::{Attribute, TagProcessor, is_void};
use hyscribe_kses::esc_html;
use hyscribe_phpser::{Key, Value, is_empty_string, json_decode, json_encode, php_trim};

/// A derived state closure in a store: WordPress prints it as `{}`.
pub fn closure() -> Value {
    Value::Object {
        class: b"Closure".to_vec(),
        properties: Vec::new(),
    }
}

/// Whether a closure is among `entries` or in one of them.
fn derives(entries: &[(Key, Value)]) -> bool {
    let within = |value: &Value| value.as_array().is_some_and(derives);
    entries
        .iter()
        .any(|(_, value)| is_closure(value) || within(value))
}

fn is_closure(value: &Value) -> bool {
    matches!(value, Value::Object { class, .. } if class == b"Closure")
}

/// What a derived state closure is run for.
pub struct Derived<'a> {
    /// The store's namespace.
    pub namespace: &'a [u8],
    /// The closure's place in the store, dotted, without `state.`.
    pub path: &'a [u8],
    /// `wp_interactivity_get_context()` of every namespace, by name.
    pub contexts: &'a Value,
    /// `wp_interactivity_get_element()`: `attributes` by name.
    pub element: &'a Value,
}

/// The stores the directives read, and the closures in them.
pub(crate) trait Stores {
    /// Each store's state, as `wp_interactivity_state()` holds it: shared, as
    /// it is read again after each closure.
    fn state(&self) -> Arc<Vec<(Key, Value)>>;
    /// The answer of a closure of [`Stores::state`]; none where PHP's throws.
    fn derived(&self, asked: &Derived<'_>) -> Option<Value>;
}

/// `wp_interactivity_state( $namespace, $state )` or
/// `wp_interactivity_config()`: `data` merged into the namespace of `store`
/// as `array_replace_recursive()` merges it.
pub fn merge_store(
    store: Vec<(Key, Value)>,
    namespace: &str,
    data: Vec<(Key, Value)>,
) -> Vec<(Key, Value)> {
    let key = Key::from_php_string(namespace.as_bytes().to_vec());
    array_replace_recursive(store, vec![(key, Value::Array(data))])
}

/// The directive processors, in the order WordPress registers them.
#[derive(Clone, Copy)]
enum Directive {
    Interactive,
    RouterRegion,
    Context,
    Bind,
    Class,
    Style,
    Text,
    Html,
    Each,
}

const DIRECTIVES: [(&[u8], Directive); 9] = [
    (b"interactive", Directive::Interactive),
    (b"router-region", Directive::RouterRegion),
    (b"context", Directive::Context),
    (b"bind", Directive::Bind),
    (b"class", Directive::Class),
    (b"style", Directive::Style),
    (b"text", Directive::Text),
    (b"html", Directive::Html),
    (b"each", Directive::Each),
];

/// Elements the tag processor reads as text up to their closer, which it
/// never visits; void elements have none either.
const SPECIAL: [&[u8]; 8] = [
    b"SCRIPT",
    b"IFRAME",
    b"NOEMBED",
    b"NOFRAMES",
    b"STYLE",
    b"TEXTAREA",
    b"TITLE",
    b"XMP",
];

/// One directive attribute, as `get_directive_entries()` reads it.
struct Entry {
    namespace: Option<Vec<u8>>,
    value: Value,
    suffix: Option<Vec<u8>>,
    unique_id: Option<Vec<u8>>,
    attribute_name: Vec<u8>,
}

/// What `process_directives()` made of a block's markup.
pub(crate) struct Directed {
    /// The markup with its directives applied, or as it was when its tags
    /// do not balance.
    pub(crate) html: Vec<u8>,
    /// A `data-wp-router-region` directive was entered, which the first of
    /// a request makes WordPress add the router's state, styles and footer
    /// markup, even when the markup then proves unbalanced.
    pub(crate) router_region: bool,
    /// The closures that answered, as `derivedStateClosures` lists them: a
    /// store's namespace and the path, `state.` first.
    pub(crate) derived: Vec<(Vec<u8>, Vec<u8>)>,
}

/// `process_directives()` over the stores extensions seeded, beside the
/// accordion's.
pub(crate) fn process_directives_with(html: &[u8], stores: &dyn Stores) -> Directed {
    if find(html, 0, b"data-wp-").is_none() {
        return Directed {
            html: html.to_vec(),
            router_region: false,
            derived: Vec::new(),
        };
    }
    let held = stores.state();
    let mut state = Directives {
        stores,
        derives: derives(&held),
        server: RefCell::new(held),
        element: Value::Null,
        derived: RefCell::default(),
        namespaces: Vec::new(),
        contexts: Vec::new(),
        copied: Cell::new(0),
        nested: 0,
        router_region: false,
    };
    let processed = state.run(html);
    Directed {
        html: processed.unwrap_or_else(|| html.to_vec()),
        router_region: state.router_region,
        derived: state.derived.into_inner(),
    }
}

/// The `data-wp-each` templates run inside one another, as each takes stack:
/// deeper ones are left as they are.
const MAX_NESTED: usize = 64;

/// The bytes of context the processor may copy for one root interactive
/// block, as the block parser bounds its own copying. PHP shares arrays and
/// strings until they are written, so a context copied at every nested
/// element costs it little, where here each copy is whole.
const MAX_COPIED_BYTES: usize = 64 << 20;

struct Directives<'a> {
    stores: &'a dyn Stores,
    /// The state extensions seeded, by store namespace, as the last closure
    /// left it.
    server: RefCell<Arc<Vec<(Key, Value)>>>,
    /// The state held a closure, which may ask for the element.
    derives: bool,
    /// The element whose directives are processed, before they change it.
    element: Value,
    /// The closures that answered so far.
    derived: RefCell<Vec<(Vec<u8>, Vec<u8>)>>,
    /// The namespace stack; PHP pushes `false` where there is none.
    namespaces: Vec<Option<Vec<u8>>>,
    contexts: Vec<Value>,
    /// The bytes of context copied so far.
    copied: Cell<usize>,
    /// The `data-wp-each` templates this run is inside.
    nested: usize,
    /// A `data-wp-router-region` directive was entered.
    router_region: bool,
}

impl Directives<'_> {
    /// `_process_directives()`.
    fn run(&mut self, html: &[u8]) -> Option<Vec<u8>> {
        let mut p = TagProcessor::new(html);
        let mut tag_stack: Vec<(Vec<u8>, Vec<Directive>)> = Vec::new();
        while p.next_tag_visiting_closers() {
            if self.copied.get() > MAX_COPIED_BYTES {
                return None;
            }
            let tag = p.get_tag().unwrap_or_default();
            if tag == b"SVG" || tag == b"MATH" {
                skip_to_tag_closer(&mut p, &tag);
                continue;
            }
            let closer = p.is_tag_closer();
            let visits_closer = visits_closer(&tag);
            let directives = if closer {
                match tag_stack.pop() {
                    Some((opener, directives)) if opener == tag => directives,
                    _ => return None,
                }
            } else {
                // Elements `data-wp-each` rendered were processed already.
                if !p
                    .get_attribute_names_with_prefix(b"data-wp-each-child")
                    .unwrap_or_default()
                    .is_empty()
                {
                    next_balanced_tag_closer(&mut p);
                    continue;
                }
                let directives = present_directives(&p);
                if visits_closer {
                    tag_stack.push((tag.clone(), directives.clone()));
                }
                directives
            };
            if !closer && let Some(text) = self.enter(&mut p, &directives) {
                // The content is replaced at once, so the tags in it are
                // never visited; the closer then leaves the tag.
                let after_opener = p.parsed_up_to();
                skip_to_tag_closer(&mut p, &tag);
                let before_closer = p.token_start().filter(|_| p.is_tag_closer())?;
                p.replace_range(after_opener, before_closer, &text);
                tag_stack.pop();
                for directive in directives.iter().rev() {
                    self.exit(*directive);
                }
                continue;
            }
            if !closer
                && directives.iter().any(|d| matches!(d, Directive::Each))
                && !matches!(self.each(&mut p, &mut tag_stack), Each::Unused)
            {
                continue;
            }
            if closer || !visits_closer {
                for directive in directives.iter().rev() {
                    self.exit(*directive);
                }
            }
        }
        tag_stack.is_empty().then(|| p.get_updated_html().to_vec())
    }

    /// Each processor's work on entering a tag; the content a `text` or
    /// `html` directive gives it, if any. A processor that consumes the
    /// content leaves the cursor on the closer, where no other processor
    /// enters.
    fn enter(&mut self, p: &mut TagProcessor, directives: &[Directive]) -> Option<Vec<u8>> {
        if self.derives && !directives.is_empty() {
            self.element = element(p);
            self.count(&self.element);
        }
        for directive in directives {
            let content = match directive {
                Directive::Text => self.text(p),
                Directive::Html => Self::html(p),
                Directive::Interactive => {
                    self.interactive(p);
                    None
                }
                Directive::RouterRegion => {
                    self.router_region = true;
                    None
                }
                Directive::Each => None,
                Directive::Context => {
                    self.context(p);
                    None
                }
                Directive::Bind => {
                    self.bind(p);
                    None
                }
                Directive::Class => {
                    self.class(p);
                    None
                }
                Directive::Style => {
                    self.style(p);
                    None
                }
            };
            if content.is_some() {
                return content;
            }
        }
        None
    }

    /// The exit half of the processors that have one.
    fn exit(&mut self, directive: Directive) {
        match directive {
            Directive::Interactive => {
                self.namespaces.pop();
            }
            Directive::Context => {
                self.contexts.pop();
            }
            _ => {}
        }
    }

    /// `data_wp_interactive_processor()` on entering a tag.
    fn interactive(&mut self, p: &mut TagProcessor) {
        let namespace = match p.get_attribute(b"data-wp-interactive") {
            Some(Attribute::Value(value)) => match json_decode(&value) {
                Some(decoded @ Value::Array(_)) => decoded
                    .get_str("namespace")
                    .filter(|v| **v != Value::Null)
                    .map(Value::to_php_string),
                _ => Some(value),
            },
            _ => None,
        };
        let valid = namespace
            .filter(|ns| !is_empty_string(ns) && ns.first().is_some_and(|&b| is_namespace_byte(b)));
        let pushed = match valid {
            Some(ns) => Some(ns),
            None => self.namespaces.last().cloned().flatten(),
        };
        self.namespaces.push(pushed);
    }

    /// `data_wp_context_processor()` on entering a tag.
    fn context(&mut self, p: &mut TagProcessor) {
        let parent = self
            .contexts
            .last()
            .and_then(Value::as_array)
            .unwrap_or_default();
        let mut context = parent.to_vec();
        self.count_entries(&context);
        for entry in self.entries(p, b"context") {
            let (None, Some(namespace)) = (entry.suffix, entry.namespace) else {
                continue;
            };
            let value = match entry.value {
                Value::Array(entries) => entries,
                _ => Vec::new(),
            };
            let replacement = vec![(Key::from_php_string(namespace), Value::Array(value))];
            context = array_replace_recursive(context, replacement);
        }
        self.contexts.push(Value::Array(context));
    }

    /// Counts a copy of `value` against [`MAX_COPIED_BYTES`].
    fn count(&self, value: &Value) {
        self.copied
            .set(self.copied.get().saturating_add(weight(value)));
    }

    /// Counts a copy of `entries` against [`MAX_COPIED_BYTES`].
    fn count_entries(&self, entries: &[(Key, Value)]) {
        self.copied
            .set(self.copied.get().saturating_add(entries_weight(entries)));
    }

    /// `data_wp_bind_processor()`.
    fn bind(&self, p: &mut TagProcessor) {
        let object = p.get_tag().as_deref() == Some(b"OBJECT");
        for entry in self.entries(p, b"bind") {
            // Binding event handler attributes is not supported (7.2 removes
            // the attribute with the directive, before the checks below).
            if entry.attribute_name.starts_with(b"data-wp-bind--on") {
                p.remove_attribute(&entry.attribute_name);
                continue;
            }
            let Some(suffix) = entry.suffix.as_ref().filter(|_| entry.unique_id.is_none()) else {
                continue;
            };
            if is_empty_string(suffix) {
                continue;
            }
            if object && !is_bindable_object_attribute(suffix) {
                p.remove_attribute(&entry.attribute_name);
                continue;
            }
            let result = match self.evaluate(&entry) {
                Value::Array(_) | Value::Object { .. } => Value::Null,
                number @ (Value::Int(_) | Value::Float(_)) => {
                    json_encode(&number).map_or(Value::Null, Value::String)
                }
                other => other,
            };
            let aria_like = suffix.len() > 5 && suffix.get(4) == Some(&b'-');
            match result {
                Value::Null => {
                    p.remove_attribute(suffix);
                }
                Value::Bool(false) if !aria_like => {
                    p.remove_attribute(suffix);
                }
                Value::Bool(flag) if aria_like => {
                    p.set_attribute(suffix, if flag { b"true" } else { b"false" });
                }
                Value::Bool(_) => {
                    p.set_boolean_attribute(suffix);
                }
                other => {
                    p.set_attribute(suffix, &other.to_php_string());
                }
            }
        }
    }

    /// `data_wp_class_processor()`.
    fn class(&self, p: &mut TagProcessor) {
        for entry in self.entries(p, b"class") {
            let Some(suffix) = entry.suffix.clone().filter(|s| !is_empty_string(s)) else {
                continue;
            };
            let class_name = match &entry.unique_id {
                Some(id) => [&suffix[..], b"---", id].concat(),
                None => suffix,
            };
            if self.evaluate(&entry).is_empty() {
                p.remove_class(&class_name);
            } else {
                p.add_class(&class_name);
            }
        }
    }

    /// `data_wp_style_processor()`.
    fn style(&self, p: &mut TagProcessor) {
        for entry in self.entries(p, b"style") {
            let Some(property) = entry.suffix.clone().filter(|s| !is_empty_string(s)) else {
                continue;
            };
            if entry.unique_id.is_some() {
                continue;
            }
            let value = self.evaluate(&entry);
            let current = match p.get_attribute(b"style") {
                Some(Attribute::Value(style)) => style,
                _ => Vec::new(),
            };
            if value.is_empty() && is_empty_string(&current) {
                continue;
            }
            let merged = merge_style_property(&current, &property, &value);
            if is_empty_string(&merged) {
                p.remove_attribute(b"style");
            } else {
                p.set_attribute(b"style", &merged);
            }
        }
    }

    /// `data_wp_text_processor()`: the first plain entry's string or number,
    /// escaped, or nothing, for a tag whose content it replaces.
    fn text(&self, p: &mut TagProcessor) -> Option<Vec<u8>> {
        let entry = self.entries(p, b"text").into_iter().find(|entry| {
            entry.suffix.is_none() && entry.unique_id.is_none() && !entry.value.is_empty()
        })?;
        let tag = p.get_tag().unwrap_or_default();
        if !visits_closer(&tag) {
            return None;
        }
        // `set_content_between_balanced_tags()` escapes again, to the same.
        Some(match self.evaluate(&entry) {
            text @ (Value::String(_) | Value::Int(_) | Value::Float(_)) => {
                esc_html(&text.to_php_string()).into_bytes()
            }
            _ => Vec::new(),
        })
    }

    /// `data_wp_html_processor()`: the content of a host element is replaced
    /// by the token `data-wp-html` resolves to, and nothing in HyScribe
    /// creates one, so the content is removed. Ignored on an element that
    /// also has a `text`, `each` or `router-region` directive, on a host
    /// that has no content to replace, or without a plain entry.
    fn html(p: &mut TagProcessor) -> Option<Vec<u8>> {
        let mut has_html = false;
        let mut host_entry = false;
        let mut conflicting = false;
        for name in p
            .get_attribute_names_with_prefix(b"data-wp-")
            .unwrap_or_default()
        {
            let Some((prefix, suffix, unique_id)) = parse_directive_name(&name) else {
                continue;
            };
            let mut parts = vec![prefix.clone()];
            if let Some(suffix) = &suffix {
                parts.extend(split_on(suffix, b"--"));
            }
            parts.extend(unique_id.clone());
            if parts
                .iter()
                .any(|part| is_reserved_word(&trim_dashes(part).to_ascii_lowercase()))
            {
                continue;
            }
            if let Some(Attribute::Value(value)) = p.get_attribute(&name)
                && namespaced_value(&value)
                    .is_some_and(|(namespace, _)| is_reserved_word(namespace))
            {
                continue;
            }
            match prefix.as_slice() {
                b"html" => {
                    has_html = true;
                    host_entry |= suffix.is_none() && unique_id.is_none();
                }
                b"text" | b"each" | b"router-region" => conflicting = true,
                _ => {}
            }
        }
        if !has_html || conflicting || !host_entry {
            return None;
        }
        let tag = p.get_tag().unwrap_or_default();
        visits_closer(&tag).then(Vec::new)
    }

    /// `data_wp_each_processor()` on entering a tag: a `template` is
    /// followed by its inner markup rendered for each item of the list.
    fn each(
        &mut self,
        p: &mut TagProcessor,
        tag_stack: &mut Vec<(Vec<u8>, Vec<Directive>)>,
    ) -> Each {
        if p.get_tag().as_deref() != Some(&b"TEMPLATE"[..]) {
            return Each::Unused;
        }
        // There is one `data-wp-each` directive per template.
        let Ok([entry]) = <[Entry; 1]>::try_from(self.entries(p, b"each")) else {
            return Each::Unused;
        };
        if entry.unique_id.is_some() {
            return Each::Unused;
        }
        let item_name = entry
            .suffix
            .as_deref()
            .map_or_else(|| b"item".to_vec(), kebab_to_camel_case);
        let result = self.evaluate(&entry);

        // The content between the template tags, the cursor on the closer.
        let inner = template_content(p);
        let manual = inner.is_some() && {
            let end = b"data-wp-each: template end";
            p.set_bookmark(end);
            p.next_tag(None, None);
            let manual = p.get_attribute(b"data-wp-each-child");
            p.seek(end);
            p.release_bookmark(end);
            match manual {
                None => false,
                Some(Attribute::True) => true,
                Some(Attribute::Value(value)) => !is_zero_or_empty(&value),
            }
        };
        let content = inner.unwrap_or_default();
        let trimmed = php_trim(&content);
        // Neither manual rendering, an empty value, anything but a list,
        // nor a template with text at its top level (the client could not
        // tell it apart) is rendered.
        let list = match &result {
            Value::Array(items) if !items.is_empty() && is_list(items) => Some(items),
            _ => None,
        };
        let (Some(items), false, true, true) = (
            list,
            manual,
            trimmed.first() == Some(&b'<'),
            trimmed.last() == Some(&b'>'),
        ) else {
            tag_stack.pop();
            return Each::Done;
        };

        let child = [
            entry.namespace.as_deref().unwrap_or_default(),
            b"::",
            &entry.value.to_php_string(),
        ]
        .concat();
        let namespace = Key::from_php_string(entry.namespace.clone().unwrap_or_default());
        let mut rendered = Vec::new();
        for (_, item) in items {
            let parent = self
                .contexts
                .last()
                .and_then(Value::as_array)
                .unwrap_or_default();
            self.count_entries(parent);
            let item_context = Value::Array(vec![(
                Key::from_php_string(item_name.clone()),
                item.clone(),
            )]);
            let context =
                array_replace_recursive(parent.to_vec(), vec![(namespace.clone(), item_context)]);
            self.contexts.push(Value::Array(context));
            self.nested += 1;
            let processed = if self.nested > MAX_NESTED {
                None
            } else {
                self.run(&content)
            };
            self.nested -= 1;
            let Some(processed) = processed else {
                // Unbalanced: the template stays on the tag stack, so the
                // whole markup is left as rendered.
                self.contexts.pop();
                return Each::Left;
            };
            // Lists inside lists multiply what is written, not only copied.
            self.copied
                .set(self.copied.get().saturating_add(processed.len()));
            // Each top-level tag says which `data-wp-each` made it.
            let mut tags = TagProcessor::new(&processed);
            while tags.next_tag(None, None) {
                tags.set_attribute(b"data-wp-each-child", &child);
                next_balanced_tag_closer(&mut tags);
            }
            rendered.extend_from_slice(tags.get_updated_html());
            self.contexts.pop();
        }

        // After the template's closer, which the cursor is on.
        p.get_updated_html();
        let after_closer = p.parsed_up_to();
        p.replace_range(after_closer, after_closer, &rendered);
        tag_stack.pop();
        Each::Done
    }

    /// `get_directive_entries()`: the tag's `data-wp-<prefix>` directives,
    /// sorted by suffix and unique ID.
    fn entries(&self, p: &mut TagProcessor, prefix: &[u8]) -> Vec<Entry> {
        let names = p
            .get_attribute_names_with_prefix(&[&b"data-wp-"[..], prefix].concat())
            .unwrap_or_default();
        let default_namespace = self.namespaces.last().cloned().flatten();
        let mut entries: Vec<Entry> = names
            .iter()
            .filter_map(|name| {
                let (parsed_prefix, suffix, unique_id) = parse_directive_name(name)?;
                if parsed_prefix != prefix {
                    return None;
                }
                let (namespace, value) =
                    extract_directive_value(p.get_attribute(name), default_namespace.clone());
                Some(Entry {
                    namespace,
                    value,
                    suffix,
                    unique_id,
                    attribute_name: name.clone(),
                })
            })
            .collect();
        entries.sort_by(|a, b| (&a.suffix, &a.unique_id).cmp(&(&b.suffix, &b.unique_id)));
        entries
    }

    /// `evaluate()`: the value at the entry's path, in the server state or
    /// the context.
    fn evaluate(&self, entry: &Entry) -> Value {
        let Some(namespace) = entry.namespace.as_ref().filter(|ns| !is_empty_string(ns)) else {
            return Value::Null;
        };
        if entry.value.is_empty() {
            return Value::Null;
        }
        let path = entry.value.to_php_string();
        let (negate, path) = match path.strip_prefix(b"!") {
            Some(rest) => (true, rest),
            None => (false, path.as_slice()),
        };
        let segments: Vec<&[u8]> = path.split(|&b| b == b'.').collect();
        let current = match segments.split_first() {
            Some((&b"state", rest)) => match self.state(namespace, rest) {
                Ok(value) => value,
                // PHP's catch answers before the negation.
                Err(Threw) => return Value::Null,
            },
            Some((&b"context", rest)) => {
                let contexts = self.contexts.last();
                let own =
                    contexts.and_then(|held| held.get(&Key::from_php_string(namespace.clone())));
                self.walked(own, rest)
            }
            _ => Value::Null,
        };
        if negate {
            Value::Bool(current.is_empty())
        } else {
            current
        }
    }

    /// The value at `path` of the state of `namespace`, a closure on the way
    /// run and the rest of the path read in its answer.
    fn state(&self, namespace: &[u8], path: &[&[u8]]) -> Result<Value, Threw> {
        let accordion = namespace == b"core/accordion";
        let place = {
            let server = self.server.borrow();
            let key = Key::from_php_string(namespace.to_vec());
            let state = server.iter().find(|(name, _)| *name == key);
            let state = state.map(|(_, state)| state);
            match path.first() {
                Some(&b"isOpen") if accordion => Some(1),
                _ if accordion => None,
                _ => state.and_then(|state| closure_place(state, path)),
            }
            .ok_or_else(|| self.walked(state.filter(|_| !accordion), path))
        };
        let place = match place {
            Ok(place) => place,
            Err(value) => return Ok(value),
        };
        let (to, rest) = path.split_at_checked(place).unwrap_or((path, &[]));
        let path = to.join(&b'.');
        let none = Value::Array(Vec::new());
        let contexts = self.contexts.last().unwrap_or(&none);
        let answer = if accordion {
            // The item's `isOpen` is its context's `openByDefault`.
            let own = contexts.get_str("core/accordion");
            let open = own.and_then(|own| own.get_str("openByDefault"));
            open.cloned().unwrap_or_default()
        } else {
            self.count(contexts);
            self.count(&self.element);
            let asked = Derived {
                namespace,
                path: &path,
                contexts,
                element: &self.element,
            };
            let answer = self.stores.derived(&asked).ok_or(Threw)?;
            self.server.replace(self.stores.state());
            answer
        };
        let known = (namespace.to_vec(), [b"state.", &path[..]].concat());
        let mut derived = self.derived.borrow_mut();
        if !derived.contains(&known) {
            derived.push(known);
        }
        Ok(self.walked(Some(&answer), rest))
    }

    /// The value `path` leads to from `from`, walked in place; only the value
    /// it ends on is copied.
    fn walked(&self, from: Option<&Value>, path: &[&[u8]]) -> Value {
        let empty = Value::Array(Vec::new());
        let mut current = Some(from.unwrap_or(&empty));
        for segment in path {
            let Some(value) = current else {
                break;
            };
            if let Some(length) = length(value).filter(|_| segment == b"length") {
                return Value::Int(i64::try_from(length).unwrap_or(i64::MAX));
            }
            current = value.get(&Key::from_php_string(segment.to_vec()));
        }
        let Some(value) = current else {
            return Value::Null;
        };
        self.count(value);
        value.clone()
    }
}

/// A closure threw, or an extension's did not answer.
struct Threw;

/// How many segments of `path` lead from `state` to the first closure on it.
fn closure_place(state: &Value, path: &[&[u8]]) -> Option<usize> {
    let mut current = state;
    for (at, segment) in path.iter().enumerate() {
        current = current.get(&Key::from_php_string(segment.to_vec()))?;
        if is_closure(current) {
            return Some(at + 1);
        }
    }
    None
}

/// JavaScript's `length` of a list or a string.
fn length(value: &Value) -> Option<usize> {
    match value {
        Value::Array(entries) if is_list(entries) => Some(entries.len()),
        Value::String(text) => Some(text.len()),
        _ => None,
    }
}

/// `$current_element`: the tag's attributes by name, true for one with no
/// value.
fn element(p: &mut TagProcessor) -> Value {
    let names = p.get_attribute_names_with_prefix(b"").unwrap_or_default();
    let attributes = names.into_iter().filter_map(|name| {
        let value = p.get_attribute(&name).map(|value| match value {
            Attribute::True => Value::Bool(true),
            Attribute::Value(value) => Value::String(value),
        });
        value.map(|value| (Key::from_php_string(name), value))
    });
    let attributes = Value::Array(attributes.collect());
    Value::Array(vec![(Key::String(b"attributes".to_vec()), attributes)])
}

/// What `data-wp-each` did with a tag.
enum Each {
    /// Not a template it renders: the tag goes on as any other.
    Unused,
    /// The cursor is on the template's closer, which is off the tag stack.
    Done,
    /// The cursor is on the closer, which stays on the tag stack.
    Left,
}

/// `get_content_between_balanced_template_tags()`: the markup between the
/// template the cursor is on and its closer, which the cursor moves to.
fn template_content(p: &mut TagProcessor) -> Option<Vec<u8>> {
    // Flushes the edits, so that the offsets below are the markup's.
    p.get_updated_html();
    let after_opener = p.parsed_up_to();
    if !next_balanced_tag_closer(p) {
        return None;
    }
    let before_closer = p.token_start().unwrap_or_default();
    Some(
        p.get_updated_html()
            .get(after_opener..before_closer)
            .unwrap_or_default()
            .to_vec(),
    )
}

/// `next_balanced_tag_closer_tag()`: the closer that balances the current
/// tag, which the cursor moves to; `false` where there is none, or the tag
/// has none to visit.
fn next_balanced_tag_closer(p: &mut TagProcessor) -> bool {
    let Some(tag) = p.get_tag().filter(|tag| visits_closer(tag)) else {
        return false;
    };
    let mut depth = 0usize;
    while p.next_tag_visiting_closers() {
        if p.get_tag().as_deref() != Some(&tag) {
            continue;
        }
        if !p.is_tag_closer() {
            depth += 1;
        } else if depth == 0 {
            return true;
        } else {
            depth -= 1;
        }
    }
    false
}

/// `kebab_to_camel_case()`.
fn kebab_to_camel_case(text: &[u8]) -> Vec<u8> {
    let lower = text.to_ascii_lowercase();
    let end = lower.iter().rposition(|&b| b != b'-').map_or(0, |i| i + 1);
    let lower = lower.get(..end).unwrap_or_default();
    let mut out = Vec::with_capacity(lower.len());
    let mut at = 0;
    while let Some(&byte) = lower.get(at) {
        match lower.get(at + 1) {
            Some(next) if byte == b'-' && next.is_ascii_lowercase() => {
                out.push(next.to_ascii_uppercase());
                at += 2;
            }
            _ => {
                out.push(byte);
                at += 1;
            }
        }
    }
    if let Some(first) = out.first_mut() {
        *first = first.to_ascii_lowercase();
    }
    out
}

/// PHP's `empty()` of an attribute's text.
fn is_zero_or_empty(value: &[u8]) -> bool {
    value.is_empty() || value == b"0"
}

/// The registered directives among the tag's attributes, in registration
/// order.
fn present_directives(p: &TagProcessor) -> Vec<Directive> {
    let names = p
        .get_attribute_names_with_prefix(b"data-wp-")
        .unwrap_or_default();
    let prefixes: Vec<Vec<u8>> = names
        .iter()
        .filter_map(|name| parse_directive_name(name).map(|(prefix, _, _)| prefix))
        .collect();
    DIRECTIVES
        .iter()
        .filter(|(name, _)| prefixes.iter().any(|prefix| prefix == name))
        .map(|(_, directive)| *directive)
        .collect()
}

/// `has_and_visits_its_closer_tag()`: neither void nor read as text up to
/// its closer.
fn visits_closer(tag: &[u8]) -> bool {
    !is_void(tag) && !SPECIAL.contains(&tag)
}

/// `skip_to_tag_closer()`: past the closer that balances the current tag.
fn skip_to_tag_closer(p: &mut TagProcessor, tag: &[u8]) {
    let mut depth = 1usize;
    while depth > 0 && p.next_tag_visiting_closers() {
        if p.get_tag().as_deref() != Some(tag) || p.has_self_closing_flag() {
            continue;
        }
        if p.is_tag_closer() {
            depth -= 1;
        } else {
            depth += 1;
        }
    }
}

/// `parse_directive_name()`: prefix, suffix and unique ID of
/// `data-wp-<prefix>--<suffix>---<id>`.
#[allow(clippy::type_complexity)]
fn parse_directive_name(name: &[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>, Option<Vec<u8>>)> {
    let name = name.get(8..).unwrap_or_default();
    // PHP also rejects an empty name and one that starts with `-`, but no
    // directive has either prefix, so they come to the same.
    if !name
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    let Some(at) = find(name, 0, b"--") else {
        return Some((name.to_vec(), None, None));
    };
    let prefix = name.get(..at).unwrap_or_default().to_vec();
    let remaining = name.get(at..).unwrap_or_default();
    let non_empty = |text: &[u8]| (!text.is_empty()).then(|| text.to_vec());
    if remaining.iter().take_while(|&&b| b == b'-').count() == 3 {
        return Some((
            prefix,
            None,
            non_empty(remaining.get(3..).unwrap_or_default()),
        ));
    }
    let suffix = remaining.get(2..).unwrap_or_default();
    if let Some(id_at) = find(suffix, 0, b"---")
        && suffix.get(id_at + 3) != Some(&b'-')
    {
        let id = suffix.get(id_at + 3..).unwrap_or_default();
        return Some((
            prefix,
            non_empty(suffix.get(..id_at).unwrap_or_default()),
            non_empty(id),
        ));
    }
    Some((prefix, non_empty(suffix), None))
}

/// `extract_directive_value()`: the namespace (`ns::value`, or the default)
/// and the value, JSON decoded where it is JSON.
fn extract_directive_value(
    value: Option<Attribute>,
    default_namespace: Option<Vec<u8>>,
) -> (Option<Vec<u8>>, Value) {
    let Some(Attribute::Value(value)) = value else {
        return (default_namespace, Value::Null);
    };
    // An empty namespace before `::` is taken too, unlike PHP's regex; it
    // evaluates to null either way.
    let namespace_len = value.iter().take_while(|&&b| is_namespace_byte(b)).count();
    let explicit = value.get(namespace_len..namespace_len + 2) == Some(b"::")
        && value.get(namespace_len + 2).is_some_and(|&b| b != b'\n');
    let (namespace, value) = if explicit {
        (
            Some(value.get(..namespace_len).unwrap_or_default().to_vec()),
            value.get(namespace_len + 2..).unwrap_or_default().to_vec(),
        )
    } else {
        (default_namespace, value)
    };
    let value = match json_decode(&value) {
        Some(decoded) => decoded,
        _ => Value::String(value),
    };
    (namespace, value)
}

/// `/^([\w\/-]+)::(.+)$/D`: the namespace and the rest of a value that names
/// its namespace.
fn namespaced_value(value: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = value.iter().take_while(|&&b| is_namespace_byte(b)).count();
    let rest = value.get(length + 2..)?;
    (length > 0
        && value.get(length..length + 2) == Some(b"::")
        && !rest.is_empty()
        && !rest.contains(&b'\n'))
    .then(|| (value.get(..length).unwrap_or_default(), rest))
}

/// `is_reserved_word()`: names that would reach an object's prototype.
fn is_reserved_word(name: &[u8]) -> bool {
    matches!(name, b"__proto__" | b"constructor" | b"prototype")
}

/// `trim( $part, '-' )`.
fn trim_dashes(part: &[u8]) -> &[u8] {
    let start = part.iter().take_while(|&&b| b == b'-').count();
    let end = part
        .iter()
        .rposition(|&b| b != b'-')
        .map_or(start, |i| i + 1);
    part.get(start..end.max(start)).unwrap_or_default()
}

/// `explode( $separator, $text )`.
fn split_on(text: &[u8], separator: &[u8]) -> Vec<Vec<u8>> {
    let mut parts = Vec::new();
    let mut from = 0;
    while let Some(at) = find(text, from, separator) {
        parts.push(text.get(from..at).unwrap_or_default().to_vec());
        from = at + separator.len();
    }
    parts.push(text.get(from..).unwrap_or_default().to_vec());
    parts
}

/// `[\w\-_\/]`.
fn is_namespace_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'/')
}

/// `merge_style_property()`, with PHP's `explode( ':' )` that keeps only
/// the text between the first and second colon as the value.
fn merge_style_property(style: &[u8], property: &[u8], value: &Value) -> Vec<u8> {
    let value = (!value.is_empty()).then(|| {
        let text = value.to_php_string();
        let trimmed = php_trim(&text);
        let end = trimmed
            .iter()
            .rposition(|&b| b != b';')
            .map_or(0, |i| i + 1);
        trimmed.get(..end).unwrap_or_default().to_vec()
    });
    let mut out = Vec::new();
    for assignment in style.split(|&b| b == b';') {
        if is_empty_string(php_trim(assignment)) {
            continue;
        }
        let mut parts = assignment.split(|&b| b == b':');
        let name = php_trim(parts.next().unwrap_or_default());
        let assigned = php_trim(parts.next().unwrap_or_default());
        if name != property {
            out.extend_from_slice(name);
            out.push(b':');
            out.extend_from_slice(assigned);
            out.push(b';');
        }
    }
    if let Some(value) = value.filter(|v| !is_empty_string(v)) {
        out.extend_from_slice(property);
        out.push(b':');
        out.extend(value);
        out.push(b';');
    }
    out
}

/// The bytes of the strings in `value`, keys included, what a copy of it
/// copies.
fn weight(value: &Value) -> usize {
    match value {
        Value::String(text) => text.len(),
        Value::Array(entries) => entries_weight(entries),
        _ => 0,
    }
}

/// [`weight`] of an array's entries.
fn entries_weight(entries: &[(Key, Value)]) -> usize {
    entries
        .iter()
        .map(|(key, value)| {
            let key = match key {
                Key::String(text) => text.len(),
                Key::Int(_) => 0,
            };
            key + weight(value)
        })
        .sum()
}

/// `is_bindable_object_attribute()` (WordPress 7.1.4): an attribute a
/// binding may change on an `object`, as none of these change what it loads.
fn is_bindable_object_attribute(name: &[u8]) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with(b"aria-")
        || (name.starts_with(b"data-") && !name.starts_with(b"data-wp-"))
        || [
            &b"class"[..],
            b"dir",
            b"height",
            b"hidden",
            b"id",
            b"lang",
            b"role",
            b"style",
            b"tabindex",
            b"title",
            b"width",
        ]
        .contains(&name.as_slice())
}

/// `array_replace_recursive()`, finding each key through an index.
pub(crate) fn array_replace_recursive(
    mut entries: Vec<(Key, Value)>,
    replacements: Vec<(Key, Value)>,
) -> Vec<(Key, Value)> {
    let mut at: HashMap<Key, usize> = HashMap::new();
    for (i, (key, _)) in entries.iter().enumerate() {
        at.entry(key.clone()).or_insert(i);
    }
    for (key, value) in replacements {
        match (at.get(&key).and_then(|&i| entries.get_mut(i)), value) {
            (Some((_, Value::Array(slot))), Value::Array(inner)) => {
                *slot = array_replace_recursive(std::mem::take(slot), inner);
            }
            (Some((_, slot)), value) => *slot = value,
            (None, value) => {
                at.insert(key.clone(), entries.len());
                entries.push((key, value));
            }
        }
    }
    entries
}

/// The values as a list, keyed from 0.
pub(crate) fn list(values: Vec<Value>) -> Vec<(Key, Value)> {
    (0..).map(Key::Int).zip(values).collect()
}

/// `array_is_list()`.
pub(crate) fn is_list(entries: &[(Key, Value)]) -> bool {
    entries
        .iter()
        .zip(0..)
        .all(|((key, _), i)| *key == Key::Int(i))
}

#[cfg(test)]
mod tests;
