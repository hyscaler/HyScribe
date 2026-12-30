// SPDX-License-Identifier: AGPL-3.0-or-later

//! The admin's styles and scripts as `WP_Styles` and `WP_Scripts` print
//! them: dependencies first, every handle as its own tag (WordPress 7.2
//! no longer concatenates).

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use hyscribe_kses::{esc_attr, esc_url, esc_url_protocols, esc_url_raw};
use hyscribe_model::hooks::{apply_filters, apply_filters_among, has_filter};
use hyscribe_phpser::{Key, Value, json_decode, json_localize, rawurlencode};
use hyscribe_render::formatting::html_entity_decode_quotes;
use hyscribe_render::head::tag;

/// The script `wp_prefetch_admin_assets()` prints after the links, for
/// browsers without `rel=prefetch`.
const PREFETCH_FALLBACK: &str = include_str!("prefetch.js");

/// What a request registers, with placeholders for its URLs and nonces.
const REGISTRY: &[u8] = include_bytes!("../../../wordpress/wp-includes/registry.json");

/// `$wp_version`, the default version, with its newline.
const VERSION: &str = include_str!("../../../wordpress/VERSION");

/// The site a page is printed for.
pub trait Urls {
    /// `site_url()`, the base of every relative source.
    fn site_url(&self) -> String;
    /// `admin_url( $path )`.
    fn admin_url(&self, path: &str) -> String;
    /// The registry's placeholders filled in for this request.
    fn fill(&self, text: &str) -> String;
}

/// `preg_replace( '|https?://[^/]+|i', '', $url . '/' )`: a URL's path, for
/// `COOKIEPATH` and `SITECOOKIEPATH`.
pub fn cookie_path(url: &str) -> String {
    let url = format!("{url}/");
    let lower = url.to_ascii_lowercase();
    let scheme = ["http://", "https://"]
        .into_iter()
        .find(|scheme| lower.starts_with(scheme));
    match scheme {
        Some(scheme) => {
            let rest = url.get(scheme.len()..).unwrap_or_default();
            rest.find('/').map_or(String::new(), |at| {
                rest.get(at..).unwrap_or_default().into()
            })
        }
        None => url,
    }
}

/// `text` with each `placeholder` and the admin file after it as hs-admin
/// links them: `base`, then the file without `.php`.
pub fn admin_links(text: &str, placeholder: &str, base: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once(placeholder) {
        out.push_str(before);
        out.push_str(base);
        let end = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
            .unwrap_or(after.len());
        let (file, tail) = after.split_at(end);
        out.push_str(file.strip_suffix(".php").unwrap_or(file));
        rest = tail;
    }
    out.push_str(rest);
    out
}

/// A registered style or script.
#[derive(Clone)]
struct Item {
    /// A path or URL; `None` for an alias.
    src: Option<String>,
    /// A `src` of `true`, the admin color scheme's stylesheet.
    color_scheme: bool,
    deps: Vec<String>,
    ver: String,
    /// A style's `$media`, `all` for the ones WordPress registers.
    media: String,
    /// Registered with `in_footer`, so it prints with the footer scripts, not in the head.
    footer: bool,
    extra: Value,
    textdomain: bool,
}

/// The `$media` of a style registered without one.
const ALL: &str = "all";

fn registry() -> &'static HashMap<(bool, String), Arc<Item>> {
    static ITEMS: OnceLock<HashMap<(bool, String), Arc<Item>>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let data = json_decode(REGISTRY).unwrap_or(Value::Null);
        let text = |value: &Value| String::from_utf8_lossy(&value.to_php_string()).into_owned();
        let mut items = HashMap::new();
        for (scripts, kind) in [(false, "styles"), (true, "scripts")] {
            let entries = data
                .get_str(kind)
                .and_then(Value::as_array)
                .unwrap_or_default();
            for (handle, item) in entries {
                let field = |name| item.get_str(name).cloned().unwrap_or(Value::Null);
                let deps = field("deps")
                    .as_array()
                    .unwrap_or_default()
                    .iter()
                    .map(|(_, d)| text(d))
                    .collect();
                let item = Item {
                    src: Some(field("src"))
                        .filter(|src| !src.is_empty())
                        .map(|src| text(&src)),
                    color_scheme: field("src") == Value::Bool(true),
                    deps,
                    ver: text(&field("ver")),
                    media: ALL.into(),
                    footer: field("args") == Value::Int(1),
                    extra: field("extra"),
                    textdomain: !field("textdomain").is_empty(),
                };
                items.insert(
                    (
                        scripts,
                        String::from_utf8_lossy(&handle.to_php_string()).into_owned(),
                    ),
                    Arc::new(item),
                );
            }
        }
        items
    })
}

/// A registration of one request, an empty `src` an alias.
fn made(src: &str, deps: &[String], ver: &str) -> Arc<Item> {
    Arc::new(Item {
        src: Some(src.to_string()).filter(|src| !src.is_empty()),
        color_scheme: false,
        deps: deps.to_vec(),
        ver: ver.to_string(),
        media: ALL.into(),
        footer: false,
        extra: Value::Null,
        textdomain: false,
    })
}

/// `WP_Scripts::is_delayed_strategy()`.
fn delayed(strategy: &str) -> bool {
    matches!(strategy, "defer" | "async")
}

/// The fetch priorities, lowest first.
const PRIORITIES: [&str; 3] = ["low", "auto", "high"];

/// `apply_filters( 'script_loader_tag', $tag, $handle, $src )` of the
/// extensions, which are handed the tag with the translations and the inline
/// scripts around it, the handle and the source URL.
fn script_loader_tag(tag: Vec<u8>, handle: &str, src: &[u8]) -> Vec<u8> {
    if !has_filter("script_loader_tag") {
        return tag;
    }
    let args: [&dyn std::any::Any; 2] = [
        &handle.to_string(),
        &String::from_utf8_lossy(src).into_owned(),
    ];
    apply_filters("script_loader_tag", tag, &args)
}

/// `trim( preg_replace( "#<{$name}[^>]*>(.*)</{$name}>#is", '$1', $data ) )`,
/// which `wp_add_inline_script()` and `wp_add_inline_style()` run on code
/// given with its tags.
pub fn without_tags(data: &str, name: &str) -> String {
    let lower = data.to_ascii_lowercase();
    let closer = format!("</{name}>");
    let Some(close) = lower.rfind(&closer) else {
        return data.to_string();
    };
    let tag = |open: usize| Some((open, lower.get(open..close)?.find('>')? + open));
    let opener = format!("<{name}");
    let opens = lower.match_indices(&opener).map(|(at, _)| at);
    let bytes = data.as_bytes();
    let stripped = match opens.filter_map(tag).next() {
        Some((open, gt)) => [
            bytes.get(..open).unwrap_or_default(),
            bytes.get(gt + 1..close).unwrap_or_default(),
            bytes.get(close + closer.len()..).unwrap_or_default(),
        ]
        .concat(),
        None => bytes.to_vec(),
    };
    String::from_utf8_lossy(hyscribe_phpser::php_trim(&stripped)).into_owned()
}

/// `wp_get_inline_script_tag()`'s trim of its text.
fn trim(text: &str) -> &str {
    text.trim_matches(['\n', '\r', ' '])
}

/// `wp_get_inline_script_tag( $javascript )`: a script tag with no attributes.
pub(crate) fn inline_script(js: &str) -> String {
    let text = format!("\n{}\n", trim(js));
    String::from_utf8_lossy(&tag(b"script", &[], Some(text.as_bytes()))).into_owned()
}

/// A registered script's `extra` data under `key`, as text.
pub(crate) fn registered_script_data(handle: &str, key: &str) -> String {
    registry()
        .get(&(true, handle.to_string()))
        .and_then(|item| item.extra.get_str(key))
        .map(|data| String::from_utf8_lossy(&data.to_php_string()).into_owned())
        .unwrap_or_default()
}

/// The registered scripts that need each script, as `get_dependents()`
/// finds them among the registered ones.
fn script_dependents() -> &'static HashMap<String, Vec<String>> {
    static DEPENDENTS: OnceLock<HashMap<String, Vec<String>>> = OnceLock::new();
    DEPENDENTS.get_or_init(|| {
        let mut dependents: HashMap<String, Vec<String>> = HashMap::new();
        for ((scripts, handle), item) in registry() {
            for dep in item.deps.iter().filter(|_| *scripts) {
                dependents
                    .entry(dep.clone())
                    .or_default()
                    .push(handle.clone());
            }
        }
        dependents
    })
}

/// A style registered with no source for its inline styles, or, in the
/// `footer`, `wp-block-styles`, whose `wp-blocks` the editor prints before.
fn alias(footer: bool) -> Arc<Item> {
    Arc::new(Item {
        src: None,
        color_scheme: false,
        deps: Vec::new(),
        ver: String::new(),
        media: ALL.into(),
        footer,
        extra: Value::Null,
        textdomain: false,
    })
}

/// The most dependencies one script may bring one after another.
const MAX_DEPTH: usize = 512;

/// The queue and printing state of `WP_Styles` or `WP_Scripts`.
#[derive(Clone, Default)]
struct Dependencies {
    scripts: bool,
    /// Whether a script's tag goes through the `script_loader_tag` filter of
    /// the extensions: the front end's and hs-admin's pages, never the login
    /// screens', which no extension marks up.
    filtered: bool,
    /// `extra` values this request sets, by handle and key.
    extra: HashMap<(String, String), Value>,
    /// The admin color scheme's stylesheet, `wp_style_loader_src()`'s.
    color_scheme: Option<String>,
    queue: Vec<String>,
    /// The styles and scripts this request registers.
    added: HashMap<String, Arc<Item>>,
    to_do: Vec<(String, Arc<Item>)>,
    done: Vec<String>,
    groups: HashMap<String, i64>,
    /// What a request adds to the needs of a registered handle, by handle.
    needs: HashMap<String, Vec<String>>,
}

/// A page's styles and scripts.
#[derive(Clone)]
pub struct Assets {
    styles: Dependencies,
    scripts: Dependencies,
}

impl Default for Assets {
    fn default() -> Assets {
        Assets::new()
    }
}

impl Assets {
    /// No styles or scripts yet.
    pub fn new() -> Assets {
        Assets {
            styles: Dependencies::default(),
            scripts: Dependencies {
                scripts: true,
                ..Dependencies::default()
            },
        }
    }

    /// Has each script's tag go through the `script_loader_tag` filter of the
    /// extensions as `WP_Scripts::do_item()` does.
    pub fn filter_tags(&mut self) {
        self.scripts.filtered = true;
    }

    /// `wp_enqueue_style()` of a registered handle.
    pub fn enqueue_style(&mut self, handle: &str) {
        self.styles.queue.push(handle.to_string());
    }

    /// What `wp_default_styles()` adds to the styles `handle` needs for the
    /// active theme.
    pub fn style_needs(&mut self, handle: &str, dep: &str) {
        self.styles
            .needs
            .entry(handle.to_string())
            .or_default()
            .push(dep.to_string());
    }

    /// `wp_register_style( $handle, $src, array(), $ver )` of a file of the
    /// theme, `$src` a path under the site's address.
    pub fn register_style(&mut self, handle: &str, src: &str, ver: &str) {
        let item = made(src, &[], ver);
        self.styles.added.insert(handle.to_string(), item);
    }

    /// `wp_register_style( $handle, $src, $deps, $ver, $media )` of an
    /// extension: none for a handle registered already, as in PHP, or one
    /// that would need itself.
    pub fn register_own_style(
        &mut self,
        (handle, src): (&str, &str),
        (deps, ver): (&[String], &str),
        media: &str,
    ) {
        if self.styles.registered(handle).is_none() && !self.styles.needs(deps, handle) {
            let item = Arc::new(Item {
                media: if media.is_empty() { ALL } else { media }.into(),
                ..(*made(src, deps, ver)).clone()
            });
            self.styles.added.insert(handle.to_string(), item);
        }
    }

    /// `wp_register_style( $handle, false, $deps, $ver )`: a style that is
    /// only the group of the styles `deps`.
    pub fn register_style_group(&mut self, handle: &str, deps: &[String], ver: &str) {
        self.styles
            .added
            .insert(handle.to_string(), made("", deps, ver));
    }

    /// `wp_register_script( $handle, $src, $deps, $ver )` of a theme's or
    /// extension's script, an empty `src` an alias: none for a handle
    /// registered already, as in PHP, or one that [`Assets::needs_itself`].
    pub fn register_script(&mut self, handle: &str, src: &str, deps: &[String], ver: &str) {
        if self.scripts.item(handle).is_none() && !self.needs_itself(handle, deps) {
            let item = made(src, deps, ver);
            self.scripts.added.insert(handle.to_string(), item);
        }
    }

    /// `wp_register_script( $handle, '', $deps, $ver, true )`: a script of no
    /// file, printed in the footer, for the code added to it.
    pub fn register_footer_script(&mut self, handle: &str, deps: &[String], ver: &str) {
        let item = Arc::new(Item {
            footer: true,
            ..(*made("", deps, ver)).clone()
        });
        self.scripts.added.insert(handle.to_string(), item);
    }

    /// Whether the script `handle` would need itself through `deps`, where
    /// PHP would recurse until it runs out of memory.
    pub fn needs_itself(&self, handle: &str, deps: &[String]) -> bool {
        self.scripts.needs(deps, handle)
    }

    /// `WP_Scripts::add_data()` of a `strategy` or `fetchpriority`, as PHP
    /// checks them, or of any other key; false for an unregistered handle.
    pub fn add_script_data(&mut self, handle: &str, key: &str, value: &str) -> bool {
        let Some(item) = self.scripts.item(handle) else {
            return false;
        };
        let value = match key {
            "strategy" if !value.is_empty() && !delayed(value) => return false,
            "strategy" if item.src.is_none() && delayed(value) => return false,
            "fetchpriority" if value.is_empty() => "auto",
            _ => value,
        };
        let refused =
            key == "fetchpriority" && (!PRIORITIES.contains(&value) || item.src.is_none());
        if refused {
            return false;
        }
        self.set_script_data(handle, key, Value::String(value.as_bytes().to_vec()));
        true
    }

    /// `WP_Scripts::set_translations()` on an English site: the script needs
    /// `wp-i18n` and loads no file. `None` for a script core registers.
    pub fn set_script_translations(&mut self, handle: &str) -> Option<bool> {
        let Some(item) = self.scripts.added.get(handle).cloned() else {
            return self.scripts.item(handle).is_none().then_some(false);
        };
        if !item.deps.iter().any(|dep| dep == "wp-i18n") {
            let deps = [&item.deps[..], &["wp-i18n".to_string()]].concat();
            let src = item.src.as_deref().unwrap_or_default();
            self.scripts
                .added
                .insert(handle.to_string(), made(src, &deps, &item.ver));
        }
        Some(true)
    }

    /// The scripts `handles` and what they need, printed already by the
    /// page's own printer.
    pub fn scripts_done(&mut self, handles: &[String]) {
        self.scripts.all_deps(handles, 0, None);
        let printed = std::mem::take(&mut self.scripts.to_do);
        self.scripts
            .done
            .extend(printed.into_iter().map(|(handle, _)| handle));
    }

    /// `wp_enqueue_style()` of a registered handle, queued right after
    /// `after` if that is queued, else last.
    pub fn enqueue_style_after(&mut self, after: &str, handle: &str) {
        let queue = &mut self.styles.queue;
        let at = queue.iter().position(|queued| queued == after);
        queue.insert(at.map_or(queue.len(), |at| at + 1), handle.to_string());
    }

    /// A style taken as printed already, as `$wp_styles->done` lists it.
    pub fn style_done(&mut self, handle: &str) {
        self.styles.done.push(handle.to_string());
    }

    /// `wp_add_inline_script( $handle, $script, $position )`, after what is
    /// registered and added before; nothing for no code or no such handle.
    pub fn add_inline_script(&mut self, handle: &str, position: &str, script: &str) {
        let script = &without_tags(script, "script");
        if matches!(script.as_str(), "" | "0") || self.scripts.item(handle).is_none() {
            return;
        }
        let mut list = self
            .scripts
            .data(handle, position)
            .and_then(Value::as_array)
            .unwrap_or_default()
            .to_vec();
        list.push((
            Key::Int(list.len() as i64),
            Value::String(script.as_bytes().to_vec()),
        ));
        self.set_script_data(handle, position, Value::Array(list));
    }

    /// `_wp_add_entity_modules_to_editor_script()`'s addition to the
    /// `module_dependencies` of `handle`: each of `modules` as a dynamic
    /// import, unless it is declared already.
    pub fn add_module_dependencies(&mut self, handle: &str, modules: &[String]) {
        let mut list = self
            .scripts
            .data(handle, "module_dependencies")
            .and_then(Value::as_array)
            .unwrap_or_default()
            .to_vec();
        let declared = |list: &[(Key, Value)], id: &str| {
            list.iter().any(|(_, module)| {
                module.get_str("id").unwrap_or(module).to_php_string() == id.as_bytes()
            })
        };
        let before = list.len();
        for id in modules {
            if !declared(&list, id) {
                let entry = [("id", id.as_str()), ("import", "dynamic")]
                    .map(|(key, value)| (Key::String(key.into()), Value::String(value.into())));
                list.push((Key::Int(list.len() as i64), Value::Array(entry.to_vec())));
            }
        }
        if list.len() > before {
            self.set_script_data(handle, "module_dependencies", Value::Array(list));
        }
    }

    /// `WP_Scripts::add_data()` of `module_dependencies` (WordPress 7.0): the
    /// entries that are an id or an array with an `id` text kept, as PHP
    /// sanitizes them; false for a value that is no array and for an
    /// unregistered handle.
    pub fn set_module_dependencies(&mut self, handle: &str, value: &Value) -> bool {
        let Some(entries) = value.as_array() else {
            return false;
        };
        if self.scripts.item(handle).is_none() {
            return false;
        }
        let kept: Vec<(Key, Value)> = entries
            .iter()
            .filter(|(_, module)| match module {
                Value::String(_) => true,
                module => matches!(module.get_str("id"), Some(Value::String(_))),
            })
            .enumerate()
            .map(|(at, (_, module))| (Key::Int(at as i64), module.clone()))
            .collect();
        self.set_script_data(handle, "module_dependencies", Value::Array(kept));
        true
    }

    /// `wp_enqueue_script()` of a registered handle.
    pub fn enqueue_script(&mut self, handle: &str) {
        self.scripts.queue.push(handle.to_string());
    }

    /// `add_data()` on a style, over what was registered; an unregistered
    /// handle becomes an alias, as `wp_register_style( $handle, false )`.
    pub fn set_style_data(&mut self, handle: &str, key: &str, value: Value) {
        self.styles
            .extra
            .insert((handle.to_string(), key.to_string()), value);
    }

    /// `add_data()` on a registered script, over what was registered: this
    /// request's inline scripts and localized data.
    pub fn set_script_data(&mut self, handle: &str, key: &str, value: Value) {
        self.scripts
            .extra
            .insert((handle.to_string(), key.to_string()), value);
    }

    /// The user `wp-data`'s persistence keeps its preferences for, as
    /// `wp_default_packages_inline_scripts()` reads `get_current_user_id()`:
    /// the registry's is a visitor's, 0.
    pub fn set_current_user(&mut self, user: u64) {
        let list = self
            .scripts
            .data("wp-data", "after")
            .and_then(Value::as_array);
        let list = list.unwrap_or_default();
        let own = format!("var userId = {user};").into_bytes();
        let list = list.iter().map(|(key, script)| {
            let script = script.to_php_string();
            let from = b"var userId = 0;";
            let at = script.windows(from.len()).position(|window| window == from);
            let script = at.map_or(script.clone(), |at| {
                let (head, tail) = (script.get(..at), script.get(at + from.len()..));
                [head.unwrap_or_default(), &own, tail.unwrap_or_default()].concat()
            });
            (key.clone(), Value::String(script))
        });
        let list = Value::Array(list.collect());
        self.set_script_data("wp-data", "after", list);
    }

    /// `wp_localize_script( $handle, $object_name, $l10n )` of a JSON object
    /// or array: its top-level scalars decoded as `html_entity_decode()` does,
    /// the script's data gaining `var $object_name = …;`; false for an
    /// unregistered handle.
    pub fn localize_script(&mut self, handle: &str, name: &str, l10n: &str) -> bool {
        let handle = if handle == "jquery" {
            "jquery-core"
        } else {
            handle
        };
        if self.scripts.item(handle).is_none() {
            return false;
        }
        let json = json_localize(l10n.as_bytes(), html_entity_decode_quotes).unwrap_or_default();
        let mut script = format!("var {name} = ").into_bytes();
        script.extend(json);
        script.push(b';');
        let data = self.scripts.data(handle, "data").map(Value::to_php_string);
        if let Some(data) = data.filter(|data| !data.is_empty()) {
            script = [data, b"\n".to_vec(), script].concat();
        }
        self.set_script_data(handle, "data", Value::String(script));
        true
    }

    /// `wp_dequeue_script( $handle )`, or the style's.
    pub fn dequeue(&mut self, script: bool, handle: &str) {
        self.of(script).queue.retain(|queued| queued != handle);
    }

    /// `wp_deregister_script( $handle )`, or the style's, of a handle this
    /// request registered; false for one of core's, which stays.
    pub fn deregister(&mut self, script: bool, handle: &str) -> bool {
        let of = self.of(script);
        if of.added.remove(handle).is_some() {
            return true;
        }
        of.registered(handle).is_none()
    }

    /// `wp_script_is( $handle, $status )`, or the style's: `registered`,
    /// `enqueued` (`queue`), `to_do` or `done` (`printed`).
    pub fn is(&self, script: bool, handle: &str, status: &str) -> Option<bool> {
        let of = if script { &self.scripts } else { &self.styles };
        Some(match status {
            "registered" => of.item(handle).is_some(),
            "enqueued" | "queue" => {
                of.queue.iter().any(|queued| queued == handle) || of.needs(&of.queue, handle)
            }
            "to_do" => of.to_do.iter().any(|(queued, _)| queued == handle),
            "done" | "printed" => of.done.iter().any(|done| done == handle),
            _ => return None,
        })
    }

    fn of(&mut self, script: bool) -> &mut Dependencies {
        if script {
            &mut self.scripts
        } else {
            &mut self.styles
        }
    }

    /// The URL of the admin color scheme's stylesheet, `None` for a scheme
    /// without one.
    pub fn set_color_scheme(&mut self, url: Option<String>) {
        self.styles.color_scheme = url;
    }

    /// The script modules the queued and printed scripts import, in the
    /// order `WP_Script_Modules::get_import_map()` finds them.
    pub fn module_dependencies(&self) -> Vec<String> {
        let scripts = &self.scripts;
        let mut handles: Vec<String> = scripts
            .queue
            .iter()
            .chain(scripts.to_do.iter().map(|(handle, _)| handle))
            .chain(&scripts.done)
            .cloned()
            .collect();
        let mut processed: Vec<String> = Vec::new();
        let mut found = Vec::new();
        while let Some(handle) = handles.pop() {
            let Some(item) = scripts
                .item(&handle)
                .filter(|_| !processed.contains(&handle))
            else {
                continue;
            };
            processed.push(handle.clone());
            let modules = scripts.data(&handle, "module_dependencies");
            for (_, module) in modules.and_then(Value::as_array).unwrap_or_default() {
                let id = module.get_str("id").unwrap_or(module);
                found.push(String::from_utf8_lossy(&id.to_php_string()).into_owned());
            }
            handles.extend(item.deps.iter().filter(|d| !processed.contains(d)).cloned());
        }
        found
    }

    /// `$src` of each script in the queue that has one, then of each style.
    pub fn queued_sources(&self) -> Vec<String> {
        let kinds = [&self.scripts, &self.styles].into_iter();
        let items = kinds.flat_map(|kind| kind.queue.iter().filter_map(|h| kind.item(h)));
        items.filter_map(|item| item.src.clone()).collect()
    }

    /// `print_admin_styles()`, and `print_late_styles()` after it.
    pub fn print_admin_styles(&mut self, urls: &dyn Urls) -> Vec<u8> {
        let mut out = Vec::new();
        self.styles.do_items(urls, None, &mut out);
        out
    }

    /// What `printed`, a copy of these scripts that printed, has done:
    /// the scripts and the groups. What was registered, enqueued or
    /// localized here since the copy was made stays.
    pub fn adopt_printed(&mut self, printed: &Assets) {
        let known = &mut self.scripts;
        for handle in &printed.scripts.done {
            if !known.done.contains(handle) {
                known.done.push(handle.clone());
            }
        }
        for (handle, group) in &printed.scripts.groups {
            known.groups.insert(handle.clone(), *group);
        }
    }

    /// `print_head_scripts()`.
    pub fn print_head_scripts(&mut self, urls: &dyn Urls) -> Vec<u8> {
        self.print_scripts(urls, 0)
    }

    /// `print_footer_scripts()`.
    pub fn print_footer_scripts(&mut self, urls: &dyn Urls) -> Vec<u8> {
        self.print_scripts(urls, 1)
    }

    /// `wp_prefetch_admin_assets()`'s links and script: a `prefetch` link for
    /// each handle the `roots` of scripts and of styles need that this page
    /// has not printed or queued, then the `wp_prefetch_admin_assets` filter
    /// over the list. `next_screen` is the screen they are for.
    pub fn prefetch(
        &self,
        urls: &dyn Urls,
        (scripts, styles): (&[&str], &[&str]),
        next_screen: &str,
    ) -> Vec<u8> {
        if scripts.is_empty() && styles.is_empty() {
            return Vec::new();
        }
        let mut resources = Vec::new();
        for (dependencies, roots, kind) in [
            (&self.scripts, scripts, "script"),
            (&self.styles, styles, "style"),
        ] {
            if roots.is_empty() {
                continue;
            }
            let roots: Vec<String> = roots.iter().map(ToString::to_string).collect();
            // What this page has printed, or queued with what it needs.
            let mut on_page: HashSet<String> = dependencies
                .expand(&dependencies.queue)
                .into_iter()
                .map(|(handle, _)| handle)
                .collect();
            on_page.extend(dependencies.done.iter().cloned());
            for (handle, item) in dependencies.expand(&roots) {
                // An alias prints nothing, nor does a handle the page has or a
                // conditional one.
                let Some(src) = &item.src else {
                    continue;
                };
                if on_page.contains(&handle) || dependencies.data(&handle, "conditional").is_some()
                {
                    continue;
                }
                let href = dependencies.versioned(urls, &item, src, esc_url);
                resources.push((String::from_utf8_lossy(&href).into_owned(), kind));
            }
        }
        let list = resources
            .into_iter()
            .map(|(href, kind)| {
                let fields = vec![
                    (
                        Key::String(b"href".to_vec()),
                        Value::String(href.into_bytes()),
                    ),
                    (
                        Key::String(b"as".to_vec()),
                        Value::String(kind.as_bytes().to_vec()),
                    ),
                ];
                Value::Array(fields)
            })
            .enumerate()
            .map(|(at, resource)| (Key::Int(at as i64), resource))
            .collect();
        let next = next_screen.to_string();
        let filtered = apply_filters_among(
            "wp_prefetch_admin_assets",
            Value::Array(list),
            &[&next],
            Vec::new(),
        );
        let mut printed: Vec<Vec<u8>> = Vec::new();
        let mut out = String::new();
        for (_, resource) in filtered.as_array().unwrap_or_default() {
            let (Some(href), Some(kind)) = (
                resource.get_str("href").and_then(Value::as_bytes),
                resource.get_str("as").and_then(Value::as_bytes),
            ) else {
                continue;
            };
            let href = esc_url_protocols(href, &["http", "https"]);
            if href.is_empty() || kind.is_empty() || printed.contains(&href) {
                continue;
            }
            out.push_str(&format!(
                "<link rel='prefetch' href='{}' as='{}' />\n",
                String::from_utf8_lossy(&href),
                esc_attr(kind)
            ));
            printed.push(href);
        }
        if printed.is_empty() {
            return Vec::new();
        }
        out.push_str(&inline_script(PREFETCH_FALLBACK.trim_end()));
        out.into_bytes()
    }

    fn print_scripts(&mut self, urls: &dyn Urls, group: i64) -> Vec<u8> {
        let mut out = Vec::new();
        self.scripts.do_items(urls, Some(group), &mut out);
        out
    }
}

impl Dependencies {
    /// `handles` and what they need, roots first, each once; a handle that
    /// is not registered is dropped with what it needs.
    fn expand(&self, handles: &[String]) -> Vec<(String, Arc<Item>)> {
        let mut next: std::collections::VecDeque<String> = handles.iter().cloned().collect();
        let mut found: Vec<(String, Arc<Item>)> = Vec::new();
        while let Some(handle) = next.pop_front() {
            if found.iter().any(|(seen, _)| *seen == handle) {
                continue;
            }
            let Some(item) = self.item(&handle) else {
                continue;
            };
            next.extend(item.deps.iter().cloned());
            found.push((handle, item));
        }
        found
    }

    /// What core or this request registered as `handle`.
    fn registered(&self, handle: &str) -> Option<&Arc<Item>> {
        registry()
            .get(&(self.scripts, handle.to_string()))
            .or_else(|| self.added.get(handle))
    }

    fn item(&self, handle: &str) -> Option<Arc<Item>> {
        let item = self.registered(handle).cloned().map(|item| {
            let Some(needs) = self.needs.get(handle) else {
                return item;
            };
            let mut item = (*item).clone();
            item.deps.extend(needs.iter().cloned());
            Arc::new(item)
        });
        item.or_else(|| {
            let added = !self.scripts && self.extra.keys().any(|(h, _)| h == handle);
            let block_styles = self.scripts && handle == "wp-block-styles";
            (added || block_styles).then(|| alias(block_styles))
        })
    }

    /// `get_data( $handle, $key )`.
    fn data(&self, handle: &str, key: &str) -> Option<&Value> {
        match self.extra.get(&(handle.to_string(), key.to_string())) {
            Some(value) => Some(value),
            None => self.registered(handle)?.extra.get_str(key),
        }
    }

    /// `set_group()`: a script's group from its registration, never later
    /// than its dependent's; true when it moves.
    fn set_group(&mut self, handle: &str, group: Option<i64>) -> bool {
        let calculated = if self.scripts {
            if self.item(handle).is_some_and(|item| item.footer) {
                1
            } else {
                self.data(handle, "group").map_or(0, Value::to_int)
            }
        } else {
            0
        };
        let group = group.map_or(calculated, |group| calculated.min(group));
        if self.groups.get(handle).is_some_and(|known| *known <= group) {
            return false;
        }
        self.groups.insert(handle.to_string(), group);
        true
    }

    /// `all_deps()`: the handles and their dependencies in order; false when
    /// one is left out, not registered, needing one that is not, or more than
    /// [`MAX_DEPTH`] deep, which keeps a long chain from overflowing the stack.
    fn all_deps(&mut self, handles: &[String], depth: usize, group: Option<i64>) -> bool {
        let recursion = depth > 0;
        for handle in handles {
            let handle = handle.split('?').next().unwrap_or_default().to_string();
            let queued = self.to_do.iter().any(|(h, _)| *h == handle);
            if self.done.contains(&handle) {
                continue;
            }
            let moved = self.set_group(&handle, if recursion { group } else { None });
            if queued && !moved {
                continue;
            }
            let new_group = self.groups.get(&handle).copied();
            let item = self.item(&handle);
            let kept = item.filter(|item| {
                let missing = item.deps.iter().any(|dep| self.item(dep).is_none());
                !missing && depth < MAX_DEPTH && self.all_deps(&item.deps, depth + 1, new_group)
            });
            match kept {
                None if recursion => return false,
                Some(item) if !queued => self.to_do.push((handle, item)),
                _ => {}
            }
        }
        true
    }

    /// Whether `deps` or what they need, as registered, include `handle`.
    fn needs(&self, deps: &[String], handle: &str) -> bool {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut next = deps.to_vec();
        while let Some(dep) = next.pop() {
            if dep == handle {
                return true;
            }
            if !seen.contains(&dep)
                && let Some(item) = self.item(&dep)
            {
                next.extend(item.deps.iter().cloned());
            }
            seen.insert(dep);
        }
        false
    }

    /// `do_items( false, $group )`.
    fn do_items(&mut self, urls: &dyn Urls, group: Option<i64>, out: &mut Vec<u8>) {
        let queue = self.queue.clone();
        self.all_deps(&queue, 0, None);
        // The queue and the registered items stay as they are while printing.
        let enqueued = self.enqueued();
        for (handle, item) in std::mem::take(&mut self.to_do) {
            let done = if self.scripts {
                self.do_script(urls, &handle, &item, (group, &enqueued), out)
            } else {
                self.do_style(urls, &handle, &item, out)
            };
            if done {
                self.done.push(handle);
            }
        }
    }

    /// The version a tag carries, WordPress's for an empty one.
    fn version(item: &Item) -> &str {
        match item.ver.as_str() {
            "" | "0" => VERSION.trim(),
            ver => ver,
        }
    }

    /// `$src` with its `ver` argument, escaped by `escape`.
    fn versioned(
        &self,
        urls: &dyn Urls,
        item: &Item,
        src: &str,
        escape: fn(&[u8]) -> Vec<u8>,
    ) -> Vec<u8> {
        let src = self.href(urls, src);
        let separator = if src.contains('?') { '&' } else { '?' };
        let ver = rawurlencode(Self::version(item).as_bytes());
        escape(format!("{src}{separator}ver={}", String::from_utf8_lossy(&ver)).as_bytes())
    }

    /// `$this->base_url . $src`, unless the source is a URL already.
    fn href(&self, urls: &dyn Urls, src: &str) -> String {
        let src = urls.fill(src);
        if src.starts_with("http://") || src.starts_with("https://") || src.starts_with("//") {
            return src;
        }
        match src.strip_prefix("/wp-admin/") {
            Some(admin) => urls.admin_url(admin),
            None => format!("{}{src}", urls.site_url()),
        }
    }

    /// `WP_Styles::do_item()`.
    fn do_style(&mut self, urls: &dyn Urls, handle: &str, item: &Item, out: &mut Vec<u8>) -> bool {
        if self.data(handle, "conditional").is_some() {
            return false;
        }
        if item.color_scheme {
            if let Some(url) = self.color_scheme.clone() {
                let href = self.versioned(urls, item, &url, esc_url);
                let link = format!(
                    "<link rel='stylesheet' id='{handle}-css' href='{}' media='all' />\n",
                    String::from_utf8_lossy(&href)
                );
                out.extend_from_slice(link.as_bytes());
            }
            return true;
        }
        let Some(src) = &item.src else {
            self.inline_style_tag(urls, handle, out);
            return true;
        };
        let href = self.versioned(urls, item, src, esc_url);
        let link = format!(
            "<link rel='stylesheet' id='{}-css' href='{}' media='{}' />\n",
            esc_attr(handle.as_bytes()),
            String::from_utf8_lossy(&href),
            esc_attr(item.media.as_bytes())
        );
        out.extend_from_slice(link.as_bytes());
        self.inline_style_tag(urls, handle, out);
        true
    }

    /// The `<style>` of `handle`'s inline styles, if it has any.
    fn inline_style_tag(&mut self, urls: &dyn Urls, handle: &str, out: &mut Vec<u8>) {
        if let Some(css) = self.inline_style(urls, handle) {
            let id = format!("{handle}-inline-css");
            let text = format!("\n{css}\n");
            let style = tag(
                b"style",
                &[(b"id", Some(id.as_bytes()))],
                Some(text.as_bytes()),
            );
            out.extend(style);
        }
    }

    /// `print_inline_style( $handle, false )`: the `after` styles, with their
    /// source URL when they print on their own.
    fn inline_style(&self, urls: &dyn Urls, handle: &str) -> Option<String> {
        let after = self.data(handle, "after")?.as_array().unwrap_or_default();
        let mut lines: Vec<String> = after
            .iter()
            .map(|(_, css)| urls.fill(&String::from_utf8_lossy(&css.to_php_string())))
            .collect();
        let source = rawurlencode(format!("{handle}-inline-css").as_bytes());
        lines.push(format!(
            "/*# sourceURL={} */",
            String::from_utf8_lossy(&source)
        ));
        Some(lines.join("\n"))
    }

    /// `get_inline_script_tag( $handle, $position )`.
    fn inline_script_tag(&self, urls: &dyn Urls, handle: &str, position: &str) -> Vec<u8> {
        let lines = self
            .data(handle, position)
            .and_then(Value::as_array)
            .unwrap_or_default();
        let mut parts: Vec<String> = lines
            .iter()
            .filter(|(_, line)| !line.is_empty())
            .map(|(_, line)| urls.fill(&String::from_utf8_lossy(&line.to_php_string())))
            .collect();
        if parts.is_empty() {
            return Vec::new();
        }
        parts.push(format!(
            "//# sourceURL={}",
            String::from_utf8_lossy(&rawurlencode(format!("{handle}-js-{position}").as_bytes()))
        ));
        let js = parts.join("\n");
        let id = format!("{handle}-js-{position}");
        let text = format!("\n{}\n", trim(&js));
        tag(
            b"script",
            &[(b"id", Some(id.as_bytes()))],
            Some(text.as_bytes()),
        )
    }

    /// `print_extra_script()`'s localized data.
    fn extra_script(&self, urls: &dyn Urls, handle: &str) -> Option<String> {
        let data = self.data(handle, "data").filter(|data| !data.is_empty())?;
        Some(urls.fill(&String::from_utf8_lossy(&data.to_php_string())))
    }

    /// A registered `extra` value as text, empty when there is none.
    fn text(&self, handle: &str, key: &str) -> String {
        self.data(handle, key)
            .map(|value| String::from_utf8_lossy(&value.to_php_string()).into_owned())
            .unwrap_or_default()
    }

    /// `WP_Scripts::do_item()`. In English only hs-admin's own wording gives
    /// scripts translations.
    fn do_script(
        &mut self,
        urls: &dyn Urls,
        handle: &str,
        item: &Item,
        (group, enqueued): (Option<i64>, &HashSet<String>),
        out: &mut Vec<u8>,
    ) -> bool {
        let own_group = self.groups.get(handle).copied().unwrap_or(0);
        // The head leaves the footer's scripts for later.
        if group == Some(0) && own_group > 0 {
            return false;
        }
        if self.data(handle, "conditional").is_some() {
            return false;
        }
        let strategy = self.eligible_strategy(handle, enqueued);
        let intended = Some(self.text(handle, "strategy")).filter(|s| delayed(s));
        let intended = intended.unwrap_or_default();
        // A delayed script of the head that has to block moves to the
        // footer, unless a dependent stays in the head.
        let blocks = !intended.is_empty() && strategy.is_empty();
        if group == Some(0) && blocks && self.dependents_in_footer(handle) {
            return false;
        }
        let before = self.inline_script_tag(urls, handle, "before");
        let after = self.inline_script_tag(urls, handle, "after");
        if let Some(extra) = self.extra_script(urls, handle) {
            let id = format!("{handle}-js-extra");
            let source = rawurlencode(id.as_bytes());
            let extra = format!(
                "{extra}\n//# sourceURL={}",
                String::from_utf8_lossy(&source)
            );
            let text = format!("\n{}\n", trim(&extra));
            let script = tag(
                b"script",
                &[(b"id", Some(id.as_bytes()))],
                Some(text.as_bytes()),
            );
            out.extend(script);
        }
        // An alias prints its inline scripts alone.
        let Some(src) = &item.src else {
            out.extend([&before[..], &after[..]].concat());
            return true;
        };
        let src = self.versioned(urls, item, src, esc_url_raw);
        let id = format!("{handle}-js");
        let mut attributes: Vec<(&[u8], Option<&[u8]>)> =
            vec![(b"src", Some(&src)), (b"id", Some(id.as_bytes()))];
        if !strategy.is_empty() {
            attributes.push((strategy.as_bytes(), None));
        }
        if !intended.is_empty() {
            attributes.push((b"data-wp-strategy", Some(intended.as_bytes())));
        }
        let own = self.text(handle, "fetchpriority");
        let original = PRIORITIES.iter().position(|p| *p == own).unwrap_or(1);
        let actual = self.fetchpriority(handle, &mut HashMap::new(), enqueued);
        let actual = actual.unwrap_or(original);
        let name = |at: usize| PRIORITIES.get(at).map(|p| p.as_bytes());
        if actual != 1 {
            attributes.push((b"fetchpriority", name(actual)));
        }
        if actual != original {
            attributes.push((b"data-wp-fetchpriority", name(original)));
        }
        let script = tag(b"script", &attributes, None);
        let translations = if item.textdomain {
            translations_tag(handle)
        } else {
            Vec::new()
        };
        let markup = [translations, before, script, after].concat();
        out.extend(if self.filtered {
            script_loader_tag(markup, handle, &src)
        } else {
            markup
        });
        true
    }

    /// `get_dependents()`: the registered scripts that need `handle`.
    fn dependents(&self, handle: &str) -> Vec<String> {
        let registered = script_dependents().get(handle).into_iter().flatten();
        let added = self.added.iter();
        let added = added.filter(|(_, item)| item.deps.iter().any(|dep| dep == handle));
        let mut found: Vec<String> = registered
            .cloned()
            .chain(added.map(|(h, _)| h.clone()))
            .collect();
        found.sort();
        found
    }

    /// The handles `query( $handle, 'enqueued' )` is true for: queued, or
    /// what a queued one needs.
    fn enqueued(&self) -> HashSet<String> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut next = self.queue.clone();
        while let Some(queued) = next.pop() {
            if !seen.contains(&queued)
                && let Some(item) = self.item(&queued)
            {
                next.extend(item.deps.iter().cloned());
            }
            seen.insert(queued);
        }
        seen
    }

    /// `are_all_dependents_in_footer()`.
    fn dependents_in_footer(&self, handle: &str) -> bool {
        let dependents = self.dependents(handle);
        dependents
            .iter()
            .all(|dep| self.groups.get(dep) != Some(&0))
    }

    /// `get_eligible_loading_strategy()`.
    fn eligible_strategy(&self, handle: &str, enqueued: &HashSet<String>) -> &'static str {
        let intended = self.text(handle, "strategy");
        if intended.is_empty() {
            return "";
        }
        let initial = (intended == "defer").then(|| vec!["defer"]);
        let eligible = self.eligible(handle, initial, &mut HashMap::new(), enqueued);
        if eligible.is_empty() {
            ""
        } else if eligible.contains(&"async") {
            "async"
        } else {
            "defer"
        }
    }

    /// `filter_eligible_strategies()`: what `handle` and its queued
    /// dependents allow of `eligible`, all delayed strategies for none.
    fn eligible(
        &self,
        handle: &str,
        eligible: Option<Vec<&'static str>>,
        stored: &mut HashMap<String, Vec<&'static str>>,
        enqueued: &HashSet<String>,
    ) -> Vec<&'static str> {
        if let Some(found) = stored.get(handle) {
            return found.clone();
        }
        let mut eligible = eligible.unwrap_or_else(|| vec!["defer", "async"]);
        let Some(item) = self.item(handle).filter(|_| enqueued.contains(handle)) else {
            return eligible;
        };
        let intended = self.text(handle, "strategy");
        let after = self
            .data(handle, "after")
            .is_some_and(|after| !after.is_empty());
        if item.src.is_some() && intended.is_empty() || after {
            return Vec::new();
        }
        if intended == "defer" {
            eligible = vec!["defer"];
        }
        for dependent in self.dependents(handle) {
            if eligible.is_empty() {
                return eligible;
            }
            eligible = self.eligible(&dependent, Some(eligible), stored, enqueued);
        }
        stored.insert(handle.to_string(), eligible.clone());
        eligible
    }

    /// `get_highest_fetchpriority_with_dependents()`, as an index into
    /// [`PRIORITIES`]; `None` for a script not `enqueued`.
    fn fetchpriority(
        &self,
        handle: &str,
        stored: &mut HashMap<String, usize>,
        enqueued: &HashSet<String>,
    ) -> Option<usize> {
        if let Some(found) = stored.get(handle) {
            return Some(*found);
        }
        if !enqueued.contains(handle) {
            return None;
        }
        let own = self.text(handle, "fetchpriority");
        let mut highest = PRIORITIES.iter().position(|p| *p == own).unwrap_or(1);
        for dependent in self.dependents(handle) {
            if highest == 2 {
                break;
            }
            let found = self.fetchpriority(&dependent, stored, enqueued);
            highest = highest.max(found.unwrap_or_default());
        }
        stored.insert(handle.to_string(), highest);
        Some(highest)
    }
}

/// The call that gives `wp.i18n` the `default` domain's locale data `json`,
/// as `print_translations()` prints it.
pub(crate) fn locale_data_call(json: &str) -> String {
    format!(
        "( function( domain, translations ) {{\n\tvar localeData = translations.locale_data[ domain ] || translations.locale_data.messages;\n\tlocaleData[\"\"].domain = domain;\n\twp.i18n.setLocaleData( localeData, domain );\n}} )( \"default\", {json} );"
    )
}

/// `print_translations()`'s tag of a script's locale data, if it has any.
fn translations_tag(handle: &str) -> Vec<u8> {
    let Some(json) = crate::look::script_translations(handle) else {
        return Vec::new();
    };
    let id = format!("{handle}-js-translations");
    let source = String::from_utf8_lossy(&rawurlencode(id.as_bytes())).into_owned();
    let text = format!("\n{}\n//# sourceURL={source}\n", locale_data_call(&json));
    tag(
        b"script",
        &[(b"id", Some(id.as_bytes()))],
        Some(text.as_bytes()),
    )
}

#[cfg(test)]
mod tests;

/// `wp_site_icon()`: the tags of the site icon `icon` gives at a size, if
/// it has one at 512.
pub(crate) fn site_icon_tags(icon: &dyn Fn(i64) -> Option<Vec<u8>>) -> String {
    if icon(512).is_none() {
        return String::new();
    }
    let tags = [
        (32, "<link rel=\"icon\" href=\"%s\" sizes=\"32x32\" />"),
        (192, "<link rel=\"icon\" href=\"%s\" sizes=\"192x192\" />"),
        (180, "<link rel=\"apple-touch-icon\" href=\"%s\" />"),
        (
            270,
            "<meta name=\"msapplication-TileImage\" content=\"%s\" />",
        ),
    ];
    let mut out = String::new();
    // An icon with a full image has every smaller size.
    for (size, tag) in tags {
        let url = esc_url(&icon(size).unwrap_or_default());
        out.push_str(&tag.replace("%s", &String::from_utf8_lossy(&url)));
        out.push('\n');
    }
    out
}
