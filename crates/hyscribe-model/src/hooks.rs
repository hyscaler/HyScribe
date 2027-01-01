// SPDX-License-Identifier: AGPL-3.0-or-later

//! WordPress's hooks under their names and argument order (docs/EXTENSIONS.md).
//! With no dispatcher on the thread they are plain calls, so a filter gives
//! its value back. Within [`scoped`], a hook an extension attached to crosses
//! to the extension runtime (ADR 0022) as PHP values: booleans, integers,
//! floats, strings, PHP values and lists of strings. A hook whose value or
//! arguments are of another type does not cross yet, and its value stays
//! as it was, as does a value whose answer does not read back as its type.
//! What an answer gives goes through the same checks as the value it
//! replaced. The embedder enters the scope for each request: [`within`] for
//! its future, wherever it is polled, and [`carry`] for work it hands to a
//! blocking thread. An action that prints runs core's callbacks among the
//! extensions' by priority, and an extension's callback prints the string
//! it answers there (ADR 0023's 2026-11-23 amendment); a filter core has
//! callbacks on runs them among the extensions' the same way, and keeps a
//! value whose answer is of another type, an array's that is not an array.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use hyscribe_phpser::{Float, Key, Value};

/// What runs the callbacks extensions attached: the runtime's request.
pub trait Dispatch: Send + Sync {
    /// Whether any extension has a callback on `hook`.
    fn attached(&self, hook: &str) -> bool;
    /// `apply_filters( $hook, $value, ...$args )` over the extensions' callbacks.
    fn filter(&self, hook: &str, value: Value, args: &[Value]) -> Value;
    /// `do_action( $hook, ...$args )` over the extensions' callbacks.
    fn action(&self, hook: &str, args: &[Value]);
    /// How many callbacks on `hook` were due in the request so far and did
    /// not run to their end.
    fn unrun(&self, _hook: &str) -> u64 {
        0
    }
    /// Whether a `user_has_cap` callback has a say in a check that asks for
    /// `caps`: only then is it fired.
    fn decides_caps(&self, _caps: &[String]) -> bool {
        self.attached("user_has_cap")
    }
    /// Counts the callbacks on `hook` as not run: what it is fired with does
    /// not cross, or the host does not fire it though it `decides`.
    fn uncrossed(&self, _hook: &str, _decides: bool) {}
    /// `do_action( $hook, ...$args )` of a hook no extension has a callback
    /// on, which `did_action()` still counts.
    fn counted(&self, _hook: &str, _args: &[Value]) {}
    /// The inclusive priority range of a filter split around an asynchronous
    /// core callback. A dispatcher without priorities runs at 10.
    fn filter_between(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        (from, to): (i32, i32),
    ) -> Value {
        if (from..=to).contains(&10) {
            self.filter(hook, value, args)
        } else {
            value
        }
    }
    /// The inclusive priority range of an action split around a core callback.
    /// Dispatchers without priorities run their callbacks at the default 10.
    fn action_between(&self, hook: &str, args: &[Value], (from, to): (i32, i32)) {
        if (from..=to).contains(&10) && self.attached(hook) {
            self.action(hook, args);
        }
    }
    /// [`Dispatch::action`] of an action core has callbacks on: before the
    /// callbacks of each priority, `core( Some( $priority ) )` runs core's
    /// up to it, and `core( None )` the rest after the last.
    fn acting(&self, hook: &str, args: &[Value], core: &mut dyn FnMut(Option<i32>)) {
        self.action(hook, args);
        core(None);
    }
    /// [`Dispatch::action`] of an action that prints: before the callbacks
    /// of each priority, `core( Some( $priority ) )` prints core's up to it,
    /// and `core( None )` the rest after the last; what all print, in order.
    fn printing(
        &self,
        hook: &str,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>) -> Vec<u8>,
    ) -> Vec<u8> {
        self.action(hook, args);
        core(None)
    }
    /// [`Dispatch::filter`] of a filter core has callbacks on: before the
    /// callbacks of each priority, `core( Some( $priority ), $value )` runs
    /// core's up to it, and `core( None, $value )` the rest after the last.
    fn filtering(
        &self,
        hook: &str,
        value: Value,
        args: &[Value],
        core: &mut dyn FnMut(Option<i32>, Value) -> Value,
    ) -> Value {
        core(None, self.filter(hook, value, args))
    }
    /// Whether an extension took core's callback `function` off `hook` at
    /// `priority` (`remove_filter()`) and has not put it back.
    fn core_removed(&self, _hook: &str, _function: &str, _priority: i32) -> bool {
        false
    }
    /// `call_user_func( $taxonomy->update_count_callback, $terms, $taxonomy )`
    /// of `callback`, which the extension that registered `taxonomy` named:
    /// whether it ran.
    fn term_count(&self, _taxonomy: &str, _callback: &str, _tt_ids: &[u64]) -> bool {
        false
    }
    /// The exporter or eraser an entry of the filter `list` names as its
    /// `callback`: the filter of that name of an extension with a callback
    /// on `list` too, called with the address and the page. None when there
    /// is none, `null` when it does not answer.
    fn personal_data(&self, _list: &str, _callback: &str, _args: [Value; 2]) -> Option<Value> {
        None
    }
    /// `wp_add_privacy_policy_content()` of the request so far: each name
    /// and text, in the order added.
    fn policy_content(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The shortcode tags extensions added and still have, in the order added.
    fn shortcode_tags(&self) -> Vec<String> {
        Vec::new()
    }
    /// `call_user_func( $shortcode_tags[ $tag ], $attr, $content, $tag )` of
    /// an extension's tag: its answer, `None` when its callback was not run
    /// or did not answer.
    fn shortcode(&self, _tag: &str, _attr: Value, _content: Value) -> Option<Value> {
        None
    }
    /// The block type an extension registered as `name`, from its
    /// `block.json`: none for any other.
    fn block_type(&self, _name: &str) -> Option<ExtBlock> {
        None
    }
    /// The `block_hooks` of the extensions' blocks, as `get_hooked_blocks()`
    /// groups them: each anchor, relative position and hooked block type,
    /// in the order the blocks were registered.
    fn block_hooks(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }
    /// The names of the block types the extensions registered, in order.
    fn block_names(&self) -> Vec<String> {
        Vec::new()
    }
    /// The handles and module ids an extension's block type enqueues when
    /// it renders, registered by the first ask: none for any other block.
    fn block_assets(&self, _name: &str) -> Option<BlockAssets> {
        None
    }
    /// `( $block->render_callback )( $attributes, $content, $block )` of an
    /// extension's block: its answer, `None` when its callback was not run
    /// or did not answer.
    fn render_block(&self, _name: &str, _args: [Value; 3]) -> Option<Value> {
        None
    }
    /// What the last [`Dispatch::render_block`] asked the renderer to print
    /// before its answer, taken once.
    fn block_pieces(&self) -> Vec<BlockPiece> {
        Vec::new()
    }
    /// The callback `number` of the active theme, which it handed the host by
    /// number (a `wp_list_comments()` callback), run with `args` as a call of
    /// `hook`: its answer, `None` when it was not run or did not answer.
    fn theme_callback(&self, _number: u32, _hook: &str, _args: &[Value]) -> Option<Value> {
        None
    }
    /// What an extension's `wp_die()` in the callbacks just run ended the
    /// request with (SDK 0.8): its message, title and status, taken, none
    /// when none did.
    fn died(&self) -> Option<(String, String, u16)> {
        None
    }
    /// The post types extensions registered, each with its arguments.
    fn post_types(&self) -> Vec<(String, Value)> {
        Vec::new()
    }
    /// The taxonomies extensions registered.
    fn taxonomies(&self) -> Vec<RegisteredTaxonomy> {
        Vec::new()
    }
    /// The rules, post types and taxonomies extensions registered, in the
    /// order registered.
    fn rewritten(&self) -> Vec<RewriteItem> {
        Vec::new()
    }
    /// `get_registered_settings()` of the extensions: each option and the
    /// arguments of its last registration.
    fn settings(&self) -> Vec<(String, Value)> {
        Vec::new()
    }
    /// `current_theme_supports( $feature )` of a classic theme.
    fn theme_supports(&self, _feature: &str) -> bool {
        false
    }
    /// The widget an extension registered with `register_widget()` as
    /// `id_base`, the last registered of a base: none for any other.
    fn widget_type(&self, _id_base: &str) -> Option<ExtWidget> {
        None
    }
    /// `$widget->widget( $args, $instance )` of an extension's widget: the
    /// text it prints, `None` when its callback was not run or did not
    /// answer text.
    fn render_widget(&self, _id_base: &str, _args: [Value; 2]) -> Option<Vec<u8>> {
        None
    }
    /// The widgets the extensions registered with a form, in order.
    fn widget_forms(&self) -> Vec<ExtWidget> {
        Vec::new()
    }
    /// `$widget->form( $instance )` of the instance numbered `number`, the
    /// text it prints; `None` as for [`Dispatch::render_widget`].
    fn widget_form(&self, _id_base: &str, _number: &str, _instance: &Value) -> Option<Vec<u8>> {
        None
    }
    /// `$widget->update( $new_instance, $old_instance )`; `None` when its
    /// callback was not run.
    fn update_widget(&self, _id_base: &str, _instances: [Value; 2]) -> Option<Value> {
        None
    }
}

/// A widget class an extension registered with `register_widget()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtWidget {
    /// `$id_base`.
    pub id_base: String,
    /// `$name`.
    pub name: String,
    /// `$widget_options['classname']`, which `before_widget` takes.
    pub class_name: String,
    /// `$widget_options['description']`.
    pub description: String,
}

/// A block type an extension registered with `register_block_type()`.
#[derive(Clone, Debug, PartialEq)]
pub struct ExtBlock {
    /// `namespace/name`.
    pub name: String,
    /// The `block.json` as decoded, an array.
    pub metadata: Value,
    /// Whether it has a render callback.
    pub dynamic: bool,
    /// `skip_inner_blocks`: its inner blocks are not rendered for the
    /// callback.
    pub skips_inner: bool,
}

/// The anchors and positions of `blockHooks` as
/// `register_block_type_from_metadata()` registers them.
pub fn hook_positions<'a>(
    name: &'a str,
    metadata: &'a Value,
) -> impl Iterator<Item = (&'a str, &'static str)> {
    let hooks = metadata.get_str("blockHooks").and_then(Value::as_array);
    hooks
        .unwrap_or_default()
        .iter()
        .filter_map(move |(key, value)| {
            let Key::String(anchor) = key else {
                return None;
            };
            let anchor = std::str::from_utf8(anchor).ok()?;
            let position = match value.as_bytes()? {
                b"before" => "before",
                b"after" => "after",
                b"firstChild" => "first_child",
                b"lastChild" => "last_child",
                _ => return None,
            };
            (anchor != name).then_some((anchor, position))
        })
}

/// What an extension's render callback has the renderer print for it, once
/// the callback is done.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockPiece {
    /// Markup as it is.
    Html(Vec<u8>),
    /// The block's inner blocks, with these entries as their only context.
    Inner(Vec<(Key, Value)>),
    /// `do_blocks()` of a text.
    Blocks(Vec<u8>),
}

/// The handles of a block type's assets, each list in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockAssets {
    /// `style_handles`, of a page the block is on and of the block editor.
    pub styles: Vec<String>,
    /// `view_style_handles`, of a page alone.
    pub view_styles: Vec<String>,
    /// `editor_style_handles`, of the block editor alone.
    pub editor_styles: Vec<String>,
    /// `script_handles`.
    pub scripts: Vec<String>,
    /// `view_script_handles`.
    pub view_scripts: Vec<String>,
    /// `editor_script_handles`.
    pub editor_scripts: Vec<String>,
    /// `view_script_module_ids`.
    pub modules: Vec<String>,
}

/// A callback core adds to an action that prints, at its priority, before
/// the extensions' or (`late`) after those of the same priority.
pub struct Core<'a> {
    priority: i32,
    late: bool,
    print: Box<dyn FnOnce() -> Vec<u8> + 'a>,
}

impl<'a> Core<'a> {
    /// A callback core adds before the extensions'.
    pub fn at(priority: i32, print: impl FnOnce() -> Vec<u8> + 'a) -> Core<'a> {
        Core {
            priority,
            late: false,
            print: Box::new(print),
        }
    }

    /// A callback core adds after the extensions' (on `after_setup_theme`,
    /// or the template loader).
    pub fn late(priority: i32, print: impl FnOnce() -> Vec<u8> + 'a) -> Core<'a> {
        Core {
            late: true,
            ..Core::at(priority, print)
        }
    }
}

/// A callback core adds to an action before the extensions', at its
/// priority.
pub type CoreAction<'a> = (i32, Box<dyn FnOnce() + 'a>);

/// A callback core adds to a filter before the extensions', at its
/// priority: the value it answers for the value it is handed.
pub type CoreFilter<'a> = (i32, Box<dyn FnOnce(Value) -> Value + 'a>);

thread_local! {
    static DISPATCH: RefCell<Option<Arc<dyn Dispatch>>> = const { RefCell::new(None) };
    static HALTED: Cell<bool> = const { Cell::new(false) };
}

/// Ends the filter a core callback runs in, as PHP's exit does: the
/// extensions' callbacks after it do not run.
pub fn halt() {
    HALTED.with(|halted| halted.set(true));
}

/// Whether a core callback halted the filter being run, which this reads
/// and clears.
pub fn halted() -> bool {
    HALTED.with(|halted| halted.replace(false))
}

/// Puts the previous dispatcher back, also when the scope panics.
struct Restore(Option<Arc<dyn Dispatch>>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        DISPATCH.with(|dispatch| dispatch.replace(previous));
    }
}

/// Runs `run` with `dispatch` answering the hooks fired on this thread.
pub fn scoped<R>(dispatch: &Arc<dyn Dispatch>, run: impl FnOnce() -> R) -> R {
    let previous = DISPATCH.with(|current| current.replace(Some(dispatch.clone())));
    let _restore = Restore(previous);
    run()
}

/// The dispatcher on this thread, if any.
fn current() -> Option<Arc<dyn Dispatch>> {
    DISPATCH.with(|dispatch| dispatch.borrow().clone())
}

/// The dispatcher on this thread, when an extension attached to `hook`.
fn attached(hook: &str) -> Option<Arc<dyn Dispatch>> {
    current().filter(|dispatch| dispatch.attached(hook))
}

/// The post types the extensions of this thread's request registered, each
/// with its arguments, which every capability check reads.
pub fn post_types() -> Vec<(String, Value)> {
    current().map_or_else(Vec::new, |dispatch| dispatch.post_types())
}

/// Whether an extension of this thread's request has a say in a check that
/// asks for `caps`, as [`Dispatch::decides_caps`] says.
pub fn decides_caps(caps: &[String]) -> bool {
    current().is_some_and(|dispatch| dispatch.decides_caps(caps))
}

/// A taxonomy an extension registered.
#[derive(Clone, Debug, PartialEq)]
pub struct RegisteredTaxonomy {
    /// `$taxonomy`.
    pub name: String,
    /// `$object_type`, core's posts and pages among them.
    pub object_types: Vec<String>,
    /// `$args`.
    pub args: Value,
}

/// The taxonomies the extensions of this thread's request registered.
pub fn taxonomies() -> Vec<RegisteredTaxonomy> {
    current().map_or_else(Vec::new, |dispatch| dispatch.taxonomies())
}

/// What an extension registered that makes rewrite rules, in the order
/// `init` registered it.
#[derive(Clone, Debug, PartialEq)]
pub enum RewriteItem {
    /// `add_rewrite_rule()`: the regex, the query, and whether `$after` is `top`.
    Rule(String, String, bool),
    /// `register_post_type()`: its name and arguments.
    PostType(String, Value),
    /// `register_taxonomy()`.
    Taxonomy(RegisteredTaxonomy),
    /// `add_rewrite_endpoint()`: the name, the `EP_*` bits and the query var.
    Endpoint(String, u32, Option<String>),
    /// `add_rewrite_tag()`: the tag, its regex and its query.
    Tag(String, String, String),
}

/// The rules, post types and taxonomies the extensions of this thread's
/// request registered, as `WP_Rewrite` generates its rules from them.
pub fn rewritten() -> Vec<RewriteItem> {
    current().map_or_else(Vec::new, |dispatch| dispatch.rewritten())
}

/// Whether extensions answer the hooks of this thread: a request they serve,
/// not the command line.
pub fn in_scope() -> bool {
    current().is_some()
}

/// The settings the extensions of this thread's request registered.
pub fn settings() -> Vec<(String, Value)> {
    current().map_or_else(Vec::new, |dispatch| dispatch.settings())
}

/// `filter_default_option()`: the default the option `name` was registered
/// with, false where it has none, as `get_option()` answers a missing one.
pub fn option_default(name: &str) -> Value {
    let found = settings().into_iter().find(|(option, _)| option == name);
    let default = found.and_then(|(_, args)| args.get_str("default").cloned());
    default.unwrap_or(Value::Bool(false))
}

/// `current_theme_supports( $feature )` of this thread's request, where a
/// classic theme's own setup answers it: false for a block theme.
pub fn theme_supports(feature: &str) -> bool {
    current().is_some_and(|dispatch| dispatch.theme_supports(feature))
}

/// Runs `run` with `dispatch`, or as plain calls without one.
fn maybe<R>(dispatch: Option<&Arc<dyn Dispatch>>, run: impl FnOnce() -> R) -> R {
    match dispatch {
        Some(dispatch) => scoped(dispatch, run),
        None => run(),
    }
}

/// `run`, to be run on another thread with the dispatcher of this one.
pub fn carry<R>(run: impl FnOnce() -> R + Send) -> impl FnOnce() -> R + Send {
    let dispatch = current();
    move || maybe(dispatch.as_ref(), run)
}

/// [`carry`] of a `run` that is given a value when it is run: for work that
/// waits for an outcome before it fires its hooks.
pub fn carry_with<A, R>(run: impl FnOnce(A) -> R + Send) -> impl FnOnce(A) -> R + Send {
    let dispatch = current();
    move |given| maybe(dispatch.as_ref(), || run(given))
}

/// A future answering the hooks it fires with its dispatcher, set on the
/// thread for each poll only, so tasks sharing a thread keep their own.
pub struct Within<F> {
    dispatch: Option<Arc<dyn Dispatch>>,
    future: Pin<Box<F>>,
}

/// `future` with `dispatch` answering its hooks, or as plain calls.
pub fn within<F: Future>(dispatch: Option<Arc<dyn Dispatch>>, future: F) -> Within<F> {
    Within {
        dispatch,
        future: Box::pin(future),
    }
}

impl<F: Future> Future for Within<F> {
    type Output = F::Output;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let this = self.get_mut();
        maybe(this.dispatch.as_ref(), || this.future.as_mut().poll(cx))
    }
}

fn bytes(text: &[u8]) -> Value {
    Value::String(text.to_vec())
}

fn list<T>(items: &[T], each: impl Fn(&T) -> Value) -> Value {
    let items = items.iter().zip(0..);
    Value::Array(items.map(|(item, n)| (Key::Int(n), each(item))).collect())
}

/// A hook's value or argument as PHP holds it, none for a type that does
/// not cross.
fn to_php(value: &dyn Any) -> Option<Value> {
    if let Some(value) = value.downcast_ref::<Value>() {
        Some(value.clone())
    } else if let Some(b) = value.downcast_ref::<bool>() {
        Some(Value::Bool(*b))
    } else if let Some(n) = value.downcast_ref::<i64>() {
        Some(Value::Int(*n))
    } else if let Some(n) = value.downcast_ref::<i32>() {
        Some(Value::Int(i64::from(*n)))
    } else if let Some(n) = value.downcast_ref::<u64>() {
        i64::try_from(*n).ok().map(Value::Int)
    } else if let Some(n) = value.downcast_ref::<usize>() {
        i64::try_from(*n).ok().map(Value::Int)
    } else if let Some(f) = value.downcast_ref::<f64>() {
        Some(Value::Float(Float::from_f64(*f)))
    } else if let Some(text) = value.downcast_ref::<String>() {
        Some(bytes(text.as_bytes()))
    } else if let Some(text) = value.downcast_ref::<Vec<u8>>() {
        Some(bytes(text))
    } else if let Some(text) = value.downcast_ref::<&'static str>() {
        Some(bytes(text.as_bytes()))
    } else if let Some(texts) = value.downcast_ref::<Vec<String>>() {
        Some(list(texts, |text| bytes(text.as_bytes())))
    } else {
        let texts = value.downcast_ref::<Vec<Vec<u8>>>();
        texts.map(|texts| list(texts, |text| bytes(text)))
    }
}

/// The text of a string, for a string.
fn text(value: &Value) -> Option<&[u8]> {
    match value {
        Value::String(text) => Some(text),
        _ => None,
    }
}

/// An integer, for an integer.
fn int(value: &Value) -> Option<i64> {
    match value {
        Value::Int(n) => Some(*n),
        _ => None,
    }
}

/// The strings of a list of strings.
fn texts(value: &Value) -> Option<Vec<Vec<u8>>> {
    let items = value.as_array()?.iter();
    items
        .map(|(_, item)| text(item).map(<[u8]>::to_vec))
        .collect()
}

fn utf8(text: Vec<u8>) -> Option<String> {
    String::from_utf8(text).ok()
}

fn put<T>(slot: &mut T, new: Option<T>) {
    if let Some(new) = new {
        *slot = new;
    }
}

/// Whether a filter's answer can be read back as the type of `value`;
/// `usize` and `&str` cross as arguments only.
fn readable(value: &dyn Any) -> bool {
    !(value.is::<usize>() || value.is::<&'static str>())
}

/// Takes `answer` as the new `value` where it reads back as its type, and
/// leaves `value` as it was otherwise.
fn read_back(value: &mut dyn Any, answer: Value) {
    if let Some(slot) = value.downcast_mut::<Value>() {
        *slot = answer;
    } else if let Some(slot) = value.downcast_mut::<bool>() {
        let b = match answer {
            Value::Bool(b) => Some(b),
            _ => None,
        };
        put(slot, b);
    } else if let Some(slot) = value.downcast_mut::<i64>() {
        put(slot, int(&answer));
    } else if let Some(slot) = value.downcast_mut::<i32>() {
        put(slot, int(&answer).and_then(|n| i32::try_from(n).ok()));
    } else if let Some(slot) = value.downcast_mut::<u64>() {
        put(slot, int(&answer).and_then(|n| u64::try_from(n).ok()));
    } else if let Some(slot) = value.downcast_mut::<f64>() {
        let f = match answer {
            Value::Float(f) => Some(f.to_f64()),
            Value::Int(n) => Some(n as f64),
            _ => None,
        };
        put(slot, f);
    } else if let Some(slot) = value.downcast_mut::<String>() {
        put(slot, text(&answer).map(<[u8]>::to_vec).and_then(utf8));
    } else if let Some(slot) = value.downcast_mut::<Vec<u8>>() {
        put(slot, text(&answer).map(<[u8]>::to_vec));
    } else if let Some(slot) = value.downcast_mut::<Vec<String>>() {
        let all = texts(&answer).map(|all| all.into_iter().map(utf8).collect());
        put(slot, all.flatten());
    } else {
        // The last type `to_php` and `readable` let through.
        let slot = value.downcast_mut::<Vec<Vec<u8>>>();
        if let (Some(slot), Some(new)) = (slot, texts(&answer)) {
            *slot = new;
        }
    }
}

/// The option named by a save action. On `update_option_{$option}` the
/// first argument is the old value, so use the suffix for named actions.
pub fn saved_option<'a>(hook: &'a str, args: &'a [Value]) -> Option<&'a [u8]> {
    match hook {
        "add_option" | "added_option" | "update_option" | "updated_option" | "delete_option"
        | "deleted_option" => args.first()?.as_bytes(),
        _ => ["add_option_", "update_option_", "delete_option_"]
            .iter()
            .find_map(|prefix| hook.strip_prefix(prefix).map(str::as_bytes)),
    }
}

/// The transient named by an action of its writes: the first argument of
/// `set_transient`, `deleted_transient` and the site ones, else the hook's
/// own suffix.
pub fn saved_transient<'a>(hook: &'a str, args: &'a [Value]) -> Option<&'a [u8]> {
    match hook {
        "set_transient" | "deleted_transient" | "set_site_transient" | "deleted_site_transient" => {
            args.first()?.as_bytes()
        }
        _ => [
            "set_transient_",
            "delete_transient_",
            "set_site_transient_",
            "delete_site_transient_",
        ]
        .iter()
        .find_map(|prefix| hook.strip_prefix(prefix).map(str::as_bytes)),
    }
}

/// `apply_filters( $hook, $value, ...$args )`.
pub fn apply_filters<T: 'static>(hook: &str, mut value: T, args: &[&dyn Any]) -> T {
    let Some(dispatch) = attached(hook) else {
        return value;
    };
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    let php = to_php(&value).filter(|_| readable(&value));
    match (php, given) {
        (Some(php), Some(given)) => read_back(&mut value, dispatch.filter(hook, php, &given)),
        _ => dispatch.uncrossed(hook, false),
    }
    value
}

/// A deciding hook an extension has a callback on that did not run to its
/// end: what it decides is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unrun;

/// What `fire` answers, and whether every callback due on `hook` ran to its
/// end in it. An extension's own error is an answer.
pub fn checked<R>(hook: &str, fire: impl FnOnce() -> R) -> (R, Result<(), Unrun>) {
    let Some(dispatch) = attached(hook) else {
        return (fire(), Ok(()));
    };
    let before = dispatch.unrun(hook);
    let fired = fire();
    let ran = dispatch.unrun(hook) == before;
    (fired, if ran { Ok(()) } else { Err(Unrun) })
}

/// [`checked`] of a deciding hook the host does not fire: no callback on it
/// can run.
pub fn unserved(hook: &str) -> Result<(), Unrun> {
    let fire = || {
        if let Some(dispatch) = attached(hook) {
            dispatch.uncrossed(hook, true);
        }
    };
    checked(hook, fire).1
}

/// `apply_filters( $hook, $value )` of a filter whose core callbacks `core`
/// runs, as [`Dispatch::filtering`] says: the extensions' callbacks among
/// them by priority, after core's of the same priority. Without an
/// extension on the hook, or a value that does not cross, `core` runs alone.
pub fn apply_filters_core(
    hook: &str,
    value: Vec<u8>,
    core: &mut dyn FnMut(Option<i32>, Vec<u8>) -> Vec<u8>,
) -> Vec<u8> {
    apply_filters_core_with(hook, value, Vec::new, core)
}

/// [`apply_filters_core`] with arguments built only for an attached filter.
pub fn apply_filters_core_with(
    hook: &str,
    value: Vec<u8>,
    args: impl FnOnce() -> Vec<Value>,
    core: &mut dyn FnMut(Option<i32>, Vec<u8>) -> Vec<u8>,
) -> Vec<u8> {
    let Some(dispatch) = attached(hook) else {
        return core(None, value);
    };
    // An answer that is not a string leaves the content as it was.
    let mut last = value.clone();
    let mut run = |upto: Option<i32>, php: Value| {
        if let Some(answered) = text(&php) {
            last = answered.to_vec();
        }
        last = core(upto, std::mem::take(&mut last));
        bytes(&last)
    };
    let answer = dispatch.filtering(hook, bytes(&value), &args(), &mut run);
    text(&answer).map(<[u8]>::to_vec).unwrap_or(value)
}

/// Whether an extension took core's callback `function` off `hook` at
/// `priority` with `remove_filter()`.
pub fn core_removed(hook: &str, function: &str, priority: i32) -> bool {
    current().is_some_and(|dispatch| dispatch.core_removed(hook, function, priority))
}

/// The shortcode tags extensions added, as [`Dispatch::shortcode_tags`] says.
pub fn shortcode_tags() -> Vec<String> {
    current()
        .map(|dispatch| dispatch.shortcode_tags())
        .unwrap_or_default()
}

/// What an extension's callback of shortcode `tag` answers, as
/// [`Dispatch::shortcode`] says.
pub fn shortcode(tag: &str, attr: Value, content: Value) -> Option<Value> {
    current().and_then(|dispatch| dispatch.shortcode(tag, attr, content))
}

/// Whether extensions are answering the hooks on this thread.
pub fn has_dispatch() -> bool {
    DISPATCH.with(|dispatch| dispatch.borrow().is_some())
}

/// The block type an extension registered as `name`.
pub fn block_type(name: &str) -> Option<ExtBlock> {
    current().and_then(|dispatch| dispatch.block_type(name))
}

/// The extensions' block types, as [`Dispatch::block_names`] says.
pub fn block_names() -> Vec<String> {
    current().map_or_else(Vec::new, |dispatch| dispatch.block_names())
}

/// What an extension's block type `name` enqueues, as
/// [`Dispatch::block_assets`] says.
pub fn block_assets(name: &str) -> Option<BlockAssets> {
    current().and_then(|dispatch| dispatch.block_assets(name))
}

/// Whether any extension's block hooks name a block: the hooked blocks
/// algorithm has nothing to do on a thread with no dispatcher.
pub fn has_block_hooks() -> bool {
    current().is_some_and(|dispatch| !dispatch.block_hooks().is_empty())
}

/// The hooked blocks the extensions' `block_hooks` name, as
/// [`Dispatch::block_hooks`] says.
pub fn block_hooks() -> Vec<(String, String, String)> {
    current()
        .map(|dispatch| dispatch.block_hooks())
        .unwrap_or_default()
}

/// What an extension's render callback of block `name` answers.
pub fn render_block(name: &str, args: [Value; 3]) -> Option<Value> {
    current().and_then(|dispatch| dispatch.render_block(name, args))
}

/// What the last [`render_block`] asked the renderer to print before its
/// answer, as [`Dispatch::block_pieces`] says.
pub fn block_pieces() -> Vec<BlockPiece> {
    current()
        .map(|dispatch| dispatch.block_pieces())
        .unwrap_or_default()
}

/// What the active theme's callback `number` answers, as
/// [`Dispatch::theme_callback`] says.
pub fn theme_callback(number: u32, hook: &str, args: &[Value]) -> Option<Value> {
    current().and_then(|dispatch| dispatch.theme_callback(number, hook, args))
}

/// The widget an extension registered as `id_base`.
pub fn widget_type(id_base: &str) -> Option<ExtWidget> {
    current().and_then(|dispatch| dispatch.widget_type(id_base))
}

/// What an extension's widget `id_base` prints for `$args` and `$instance`.
pub fn render_widget(id_base: &str, args: [Value; 2]) -> Option<Vec<u8>> {
    current().and_then(|dispatch| dispatch.render_widget(id_base, args))
}

/// The widgets the extensions registered with a form, in order.
pub fn widget_forms() -> Vec<ExtWidget> {
    current().map_or_else(Vec::new, |dispatch| dispatch.widget_forms())
}

/// What the form of an extension's widget prints for an instance.
pub fn widget_form(id_base: &str, number: &str, instance: &Value) -> Option<Vec<u8>> {
    current().and_then(|dispatch| dispatch.widget_form(id_base, number, instance))
}

/// The instance an extension's widget keeps of a new one and the old one.
pub fn update_widget(id_base: &str, instances: [Value; 2]) -> Option<Value> {
    current().and_then(|dispatch| dispatch.update_widget(id_base, instances))
}

/// An extension's `update_count_callback` for `taxonomy` over the term
/// taxonomy IDs `tt_ids`: whether it ran.
pub fn term_count(taxonomy: &str, callback: &str, tt_ids: &[u64]) -> bool {
    current().is_some_and(|dispatch| dispatch.term_count(taxonomy, callback, tt_ids))
}

/// An extension's exporter or eraser `callback` of the filter `list` for an
/// address and a page: none when no extension serves it.
pub fn personal_data(list: &str, callback: &str, args: [Value; 2]) -> Option<Value> {
    current().and_then(|dispatch| dispatch.personal_data(list, callback, args))
}

/// The names and texts the extensions suggest for the privacy policy.
pub fn policy_content() -> Vec<(String, String)> {
    current().map_or_else(Vec::new, |dispatch| dispatch.policy_content())
}

/// The `wp_die()` an extension's callback ended the request with, taken:
/// its message, title and status.
pub fn died() -> Option<(String, String, u16)> {
    current().and_then(|dispatch| dispatch.died())
}

/// `! empty( get_editable_roles()[ $role ] )` over the `all` roles stored:
/// `apply_filters( 'editable_roles', $all_roles )` is run over them, and a
/// callback that did not run to its end, or an answer that is no array,
/// leaves the role not editable.
pub fn editable_role(all: &[(Key, Value)], role: &[u8]) -> Result<bool, Unrun> {
    let key = Key::from_php_string(role.to_vec());
    let listed = |roles: &[(Key, Value)]| roles.iter().any(|(k, v)| *k == key && !v.is_empty());
    if !has_filter("editable_roles") {
        return Ok(listed(all));
    }
    let fire = || apply_filters_taking_any("editable_roles", Value::Array(all.to_vec()), Vec::new);
    let (answer, ran) = checked("editable_roles", fire);
    ran?;
    Ok(matches!(answer, Value::Array(roles) if listed(&roles)))
}

/// `has_filter( $hook )` of the extensions' callbacks.
pub fn has_filter(hook: &str) -> bool {
    attached(hook).is_some()
}

/// `apply_filters( 'get_usernumposts', $count, $userid, $post_type, $public_only )`
/// of `count_user_posts()`: sorts and deduplicates `post_types` as PHP does,
/// passing `count` as a numeric string, and reports whether every callback ran.
pub fn filter_user_num_posts(
    count: u64,
    userid: u64,
    post_types: &[String],
    public_only: bool,
) -> (Value, Result<(), Unrun>) {
    let initial = Value::String(count.to_string().into_bytes());
    if !has_filter("get_usernumposts") {
        return (initial, Ok(()));
    }
    let args = || {
        let mut types: Vec<&str> = post_types.iter().map(String::as_str).collect();
        types.sort_unstable();
        types.dedup();
        let types = list(&types, |ty| bytes(ty.as_bytes()));
        let userid = i64::try_from(userid).unwrap_or(i64::MAX);
        vec![Value::Int(userid), types, Value::Bool(public_only)]
    };
    checked("get_usernumposts", || {
        apply_filters_among_untyped_with("get_usernumposts", initial, args, Vec::new())
    })
}

/// `apply_filters( $hook, $value, ...$args )` where an answer of any type
/// is taken, a `null` among them: a filter that may suppress what it is
/// handed. The arguments are made only when an extension has a callback.
pub fn apply_filters_taking_any(
    hook: &str,
    value: Value,
    args: impl FnOnce() -> Vec<Value>,
) -> Value {
    filters_among(hook, value, || Some(args()), Vec::new(), false)
}

/// `do_action( $hook )` of a hook no extension has a callback on, as the
/// count `did_action()` reads: the arguments are built only when the
/// request has extensions.
pub fn count_unattached(hook: &str, args: impl FnOnce() -> Vec<Value>) {
    if let Some(dispatch) = current().filter(|dispatch| !dispatch.attached(hook)) {
        dispatch.counted(hook, &args());
    }
}

/// `wp_revisions_to_keep( $post )` of a post of `post_type`, a type with
/// revisions where `supported`, its filters run by `apply`: below 0 for all.
pub fn revisions_to_keep(
    post_type: &str,
    supported: bool,
    mut apply: impl FnMut(&str, Value) -> Value,
) -> i64 {
    let kept = Value::Int(if supported { -1 } else { 0 });
    let kept = apply("wp_revisions_to_keep", kept);
    apply(&format!("wp_{post_type}_revisions_to_keep"), kept).to_int()
}

/// `wp_revisions_enabled( $post )`, as [`revisions_to_keep`] answers it for
/// a page or a REST route, with `post` the object its filters are handed.
pub fn revisions_enabled(post_type: &str, supported: bool, post: impl Fn() -> Value) -> bool {
    let apply = |hook: &str, kept| apply_filters_taking_any(hook, kept, || vec![post()]);
    revisions_to_keep(post_type, supported, apply) != 0
}

/// `has_action( $hook )` of the extensions' callbacks.
pub fn has_action(hook: &str) -> bool {
    attached(hook).is_some()
}

/// The actions fired, by name, for tests to read.
#[cfg(feature = "hook-log")]
pub static FIRED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// `do_action( $hook, ...$args )`.
pub fn do_action(hook: &str, args: &[&dyn Any]) {
    #[cfg(feature = "hook-log")]
    FIRED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(hook.to_string());
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    match (attached(hook), given) {
        (Some(dispatch), Some(given)) => dispatch.action(hook, &given),
        (None, Some(given)) => count_unattached(hook, || given),
        (Some(dispatch), None) => dispatch.uncrossed(hook, false),
        (None, None) => {}
    }
}

/// One part of a boolean filter with an asynchronous core callback.
/// A failed callback or a value of another type preserves the decision.
pub fn filter_between(hook: &str, value: bool, args: &[Value], priorities: (i32, i32)) -> bool {
    let Some(dispatch) = attached(hook) else {
        return value;
    };
    let run = || dispatch.filter_between(hook, Value::Bool(value), args, priorities);
    match checked(hook, run) {
        (Value::Bool(answer), Ok(())) => answer,
        _ => value,
    }
}

/// One part of an action with a core callback. The first part counts the
/// action even when only the nested hooks have listeners.
pub fn do_action_between(hook: &str, args: &[Value], priorities: (i32, i32)) {
    if let Some(dispatch) = current() {
        dispatch.action_between(hook, args, priorities);
    }
}

/// `do_action( $hook, ...$args )` of an action that prints, core having
/// added `core` in that order: the extensions' callbacks run among them by
/// priority, after core's of the same priority; what all print, in order.
pub fn do_action_printing(hook: &str, args: &[&dyn Any], mut core: Vec<Core<'_>>) -> Vec<u8> {
    #[cfg(feature = "hook-log")]
    FIRED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(hook.to_string());
    core.sort_by_key(|core| (core.priority, core.late));
    let mut core = core.into_iter().peekable();
    // Before the extensions' callbacks at `upto`: core's below it, and
    // those at it core added first.
    let mut run = |upto: Option<i32>| {
        let mut printed = Vec::new();
        let due = |core: &Core<'_>| {
            upto.is_none_or(|upto| core.priority < upto || core.priority == upto && !core.late)
        };
        while let Some(core) = core.next_if(due) {
            printed.extend((core.print)());
        }
        printed
    };
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    match (attached(hook), given) {
        (Some(dispatch), Some(given)) => dispatch.printing(hook, &given, &mut run),
        (None, Some(given)) => {
            count_unattached(hook, || given);
            run(None)
        }
        _ => run(None),
    }
}

/// `do_action( $hook, ...$args )` over `core` and the extensions' callbacks,
/// core's first at a priority.
pub fn do_action_among(hook: &str, args: &[&dyn Any], mut core: Vec<CoreAction<'_>>) {
    #[cfg(feature = "hook-log")]
    FIRED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(hook.to_string());
    core.sort_by_key(|(priority, _)| *priority);
    let mut core = core.into_iter().peekable();
    let mut run = |upto: Option<i32>| {
        let due = |(at, _): &CoreAction<'_>| upto.is_none_or(|upto| *at <= upto);
        while let Some((_, step)) = core.next_if(due) {
            step();
        }
    };
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    match (attached(hook), given) {
        (Some(dispatch), Some(given)) => dispatch.acting(hook, &given, &mut run),
        (None, Some(given)) => {
            count_unattached(hook, || given);
            run(None)
        }
        _ => run(None),
    }
}

/// `apply_filters( $hook, $value, ...$args )` over `core` and the extensions'
/// callbacks, core's first at a priority; an answer of another type is not taken.
pub fn apply_filters_among(
    hook: &str,
    value: Value,
    args: &[&dyn Any],
    core: Vec<CoreFilter<'_>>,
) -> Value {
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    filters_among(hook, value, || given, core, true)
}

/// [`apply_filters_among`] without arguments for a filter whose caller only
/// asks whether the answer is truthy, as `if ( apply_filters( ... ) )`
/// does: an answer of any type is taken.
pub fn apply_filters_among_untyped(hook: &str, value: Value, core: Vec<CoreFilter<'_>>) -> Value {
    filters_among(hook, value, || Some(Vec::new()), core, false)
}

/// [`apply_filters_among_untyped`] with arguments that are made only when an
/// extension has a callback on `hook`.
pub fn apply_filters_among_untyped_with(
    hook: &str,
    value: Value,
    args: impl FnOnce() -> Vec<Value>,
    core: Vec<CoreFilter<'_>>,
) -> Value {
    filters_among(hook, value, || Some(args()), core, false)
}

/// `(bool) apply_filters( $hook, $value, ...$args )` of a flag: an answer
/// of any type counts by PHP's truth, and one that faults or cannot be read
/// leaves the flag as it was.
pub fn apply_filters_truthy(hook: &str, value: bool, args: &[&dyn Any]) -> bool {
    let given = args
        .iter()
        .map(|arg| to_php(*arg))
        .collect::<Option<Vec<_>>>();
    !filters_among(hook, Value::Bool(value), || given, Vec::new(), false).is_empty()
}

/// [`apply_filters_among`] with arguments that are made only when an
/// extension has a callback on `hook`.
pub fn apply_filters_among_with(
    hook: &str,
    value: Value,
    args: impl FnOnce() -> Vec<Value>,
    core: Vec<CoreFilter<'_>>,
) -> Value {
    filters_among(hook, value, || Some(args()), core, true)
}

fn filters_among(
    hook: &str,
    value: Value,
    args: impl FnOnce() -> Option<Vec<Value>>,
    mut core: Vec<CoreFilter<'_>>,
    typed: bool,
) -> Value {
    core.sort_by_key(|(priority, _)| *priority);
    let mut core = core.into_iter().peekable();
    let mut run = |upto: Option<i32>, mut value: Value| {
        while let Some((_, filter)) = core.next_if(|(at, _)| upto.is_none_or(|upto| *at <= upto)) {
            value = filter(value);
        }
        value
    };
    let Some(dispatch) = attached(hook) else {
        return run(None, value);
    };
    let Some(given) = args() else {
        dispatch.uncrossed(hook, false);
        return run(None, value);
    };
    let mut kept = value.clone();
    let mut step = |upto: Option<i32>, answer: Value| {
        if !typed || std::mem::discriminant(&answer) == std::mem::discriminant(&kept) {
            kept = answer;
        }
        kept = run(upto, std::mem::take(&mut kept));
        kept.clone()
    };
    dispatch.filtering(hook, value, &given, &mut step)
}

#[cfg(test)]
mod tests;
