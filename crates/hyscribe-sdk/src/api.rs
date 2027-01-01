// SPDX-License-Identifier: Apache-2.0 OR MIT

//! WordPress's functions over the SDK's interfaces: in a component, the
//! host's; built natively, the test host's (`crate::test`), so a port's own
//! code is tested without wasm.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Value;
use crate::sys::types::{Value as Wire, ValueKind};

pub use crate::sys::types::{ObjectKind, SdkError};

impl Value {
    #[doc(hidden)]
    pub fn __from_wit((kind, int, float, text): Wire) -> Value {
        match kind {
            ValueKind::Null => Value::Null,
            ValueKind::Boolean => Value::Bool(int != 0),
            ValueKind::Int => Value::Int(int),
            ValueKind::Float => Value::Float(float),
            ValueKind::Text => Value::Text(text),
            ValueKind::Json => Value::Json(text),
        }
    }

    #[doc(hidden)]
    pub fn __to_wit(&self) -> Wire {
        match self {
            Value::Null => (ValueKind::Null, 0, 0.0, String::new()),
            Value::Bool(b) => (ValueKind::Boolean, i64::from(*b), 0.0, String::new()),
            Value::Int(n) => (ValueKind::Int, *n, 0.0, String::new()),
            Value::Float(f) => (ValueKind::Float, 0, *f, String::new()),
            Value::Text(text) => (ValueKind::Text, 0, 0.0, text.clone()),
            Value::Json(json) => (ValueKind::Json, 0, 0.0, json.clone()),
        }
    }
}

fn to_wit(values: &[Value]) -> Vec<Wire> {
    values.iter().map(Value::__to_wit).collect()
}

/// `add_action()`, `add_filter()`, `apply_filters()`, `do_action()`.
pub mod hooks {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::{SdkError, to_wit};
    use crate::sys::hooks::{self as wit, HookKind, Link};
    use crate::{Plugin, Value};

    /// `add_filter( $hook, $callback, $priority, $accepted_args )`, in `init`.
    pub fn on_filter(
        hook: &str,
        callback: impl Into<u32>,
        priority: i32,
        accepted_args: u32,
    ) -> Result<(), SdkError> {
        wit::add(
            hook,
            HookKind::Filter,
            callback.into(),
            priority,
            accepted_args,
        )
    }

    /// `add_action( $hook, $callback, $priority, $accepted_args )`, in `init`.
    /// On an action that prints (`wp_head`, `wp_footer`, `wp_body_open`),
    /// the host prints the string a callback answers where it runs (0.3).
    pub fn on_action(
        hook: &str,
        callback: impl Into<u32>,
        priority: i32,
        accepted_args: u32,
    ) -> Result<(), SdkError> {
        wit::add(
            hook,
            HookKind::Action,
            callback.into(),
            priority,
            accepted_args,
        )
    }

    /// `remove_filter( $hook, $callback, $priority )` of its own callback.
    pub fn remove(hook: &str, callback: impl Into<u32>, priority: i32) -> bool {
        wit::remove(hook, callback.into(), priority)
    }

    /// Runs `hook`'s chain: the plugin's own callbacks here, every other
    /// run by the host, in WordPress's order.
    fn run<P: Plugin>(hook: &str, mut args: Vec<Value>, filter: bool) -> Vec<Value> {
        let Ok((token, links)) = wit::chain(hook) else {
            return args;
        };
        for link in links {
            let answer = match link {
                Link::Mine(callback) => P::invoke(callback, args.clone()).ok(),
                Link::Others(step) => wit::run_step(token, step, &to_wit(&args))
                    .ok()
                    .map(Value::__from_wit),
            };
            if let (Some(answer), true, Some(first)) = (answer, filter, args.first_mut()) {
                *first = answer;
            }
        }
        args
    }

    /// `apply_filters( $hook, $value, ...$args )`.
    pub fn filter<P: Plugin>(hook: &str, value: Value, args: &[Value]) -> Value {
        let mut all = Vec::with_capacity(args.len() + 1);
        all.push(value);
        all.extend_from_slice(args);
        run::<P>(hook, all, true).swap_remove(0)
    }

    /// `do_action( $hook, ...$args )`.
    pub fn fire<P: Plugin>(hook: &str, args: &[Value]) {
        run::<P>(hook, args.to_vec(), false);
    }

    /// `ob_start(); do_action( $hook, ...$args ); return ob_get_clean();`
    /// (SDK 0.10): the strings the callbacks answer, the plugin's own and
    /// another extension's, in the order they run, for the place that fires
    /// the action. It is printed as it is, so escape nothing twice.
    pub fn print<P: Plugin>(hook: &str, args: &[Value]) -> String {
        let (token, links) = wit::chain(hook).unwrap_or_default();
        let said = links.into_iter().filter_map(|link| match link {
            Link::Mine(callback) => P::invoke(callback, args.to_vec()).ok(),
            Link::Others(step) => wit::print_step(token, step, &to_wit(args))
                .ok()
                .map(Value::__from_wit),
        });
        said.filter_map(|said| match said {
            Value::Text(text) => Some(text),
            _ => None,
        })
        .collect()
    }

    /// `has_filter( $hook )`: whether a callback is on the hook, the
    /// plugin's own or another extension's, as [`filter`] would run them
    /// (core's are not counted); false where the chain is refused, as in
    /// `init` or for a sensitive hook the manifest does not name.
    pub fn has_filter(hook: &str) -> bool {
        wit::chain(hook).is_ok_and(|(_, links)| !links.is_empty())
    }

    /// `has_action( $hook )`, as [`has_filter`]: Action Scheduler fails an
    /// action with no callback rather than completing it.
    pub fn has_action(hook: &str) -> bool {
        has_filter(hook)
    }

    /// `current_filter()`.
    pub fn current() -> Option<String> {
        wit::current()
    }

    /// `did_action( $hook )`.
    pub fn did_action(hook: &str) -> u32 {
        wit::did_action(hook)
    }

    /// `remove_filter( $hook, $function, $priority )` of a callback core
    /// adds: `wpautop` at 10 on `the_content`, among the few the host lists
    /// (`SdkError::Invalid` for another). False when it is not there.
    pub fn remove_core(hook: &str, function: &str, priority: i32) -> Result<bool, SdkError> {
        wit::remove_core(hook, function, priority)
    }

    /// `add_filter( $hook, $function, $priority )` of a callback core added
    /// and `remove_core` took off. False when it is there already.
    pub fn restore_core(hook: &str, function: &str, priority: i32) -> Result<bool, SdkError> {
        wit::restore_core(hook, function, priority)
    }
}

/// `get_option()` and friends, for the option names the manifest grants.
pub mod options {
    use super::SdkError;
    use crate::Value;
    use crate::sys::options as wit;

    /// `get_option( $name )`: none when it does not exist. Also served in
    /// `init`, where the host loads the extension again once an option it
    /// read there changes.
    pub fn get(name: &str) -> Result<Option<Value>, SdkError> {
        wit::get(name).map(|value| value.map(Value::__from_wit))
    }

    /// `update_option( $name, $value, $autoload )`.
    pub fn set(name: &str, value: &Value, autoload: Option<bool>) -> Result<bool, SdkError> {
        wit::update(name, &value.__to_wit(), autoload)
    }

    /// `add_option( $name, $value, '', $autoload )`.
    pub fn add(name: &str, value: &Value, autoload: Option<bool>) -> Result<bool, SdkError> {
        wit::add(name, &value.__to_wit(), autoload)
    }

    /// `delete_option( $name )`.
    pub fn delete(name: &str) -> Result<bool, SdkError> {
        wit::delete(name)
    }
}

/// `get_metadata()` and friends, for the meta keys the manifest grants.
pub mod meta {
    use alloc::vec::Vec;

    use super::{ObjectKind, SdkError};
    use crate::Value;
    use crate::sys::meta as wit;

    /// `get_metadata( $kind, $id, $key )`: every value.
    pub fn get(kind: ObjectKind, id: u64, key: &str) -> Result<Vec<Value>, SdkError> {
        wit::get(kind, id, key).map(|values| values.into_iter().map(Value::__from_wit).collect())
    }

    /// `add_metadata()`: the new row's id, none when `unique` found one.
    pub fn add(
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: &Value,
        unique: bool,
    ) -> Result<Option<u64>, SdkError> {
        wit::add(kind, id, key, &value.__to_wit(), unique)
    }

    /// `update_metadata()`, optionally only where it held `previous`.
    pub fn update(
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: &Value,
        previous: Option<&Value>,
    ) -> Result<bool, SdkError> {
        let previous = previous.map(Value::__to_wit);
        wit::update(kind, id, key, &value.__to_wit(), previous.as_ref())
    }

    /// `delete_metadata()`, optionally only where it holds `value`.
    pub fn delete(
        kind: ObjectKind,
        id: u64,
        key: &str,
        value: Option<&Value>,
    ) -> Result<bool, SdkError> {
        let value = value.map(Value::__to_wit);
        wit::delete(kind, id, key, value.as_ref())
    }

    /// `register_meta( $kind, $key, $args )`, in `init`, its arguments as JSON.
    pub fn register(
        kind: ObjectKind,
        subtype: &str,
        key: &str,
        args: &str,
    ) -> Result<(), SdkError> {
        wit::register(kind, subtype, key, args)
    }
}

/// `register_post_type()`, `register_taxonomy()`, `register_post_status()` and
/// the post type features of `add_post_type_support()`, in `init`.
pub mod content {
    use alloc::string::String;

    use super::SdkError;
    use crate::sys::content as wit;

    /// `register_post_type( $name, $args )`, its arguments as JSON.
    pub fn register_post_type(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register_post_type(name, args)
    }

    /// `register_taxonomy( $name, $object_types, $args )`.
    pub fn register_taxonomy(
        name: &str,
        object_types: &[String],
        args: &str,
    ) -> Result<(), SdkError> {
        wit::register_taxonomy(name, object_types, args)
    }

    /// `register_post_status( $name, $args )` of a status the manifest names
    /// under `[post_statuses] registers`, its arguments as JSON: `label`,
    /// `label_count`, `public`, `exclude_from_search`,
    /// `show_in_admin_all_list` and `show_in_admin_status_list`.
    pub fn register_post_status(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register_post_status(name, args)
    }

    /// `add_post_type_support( $post_type, $feature )` (SDK 0.10) of a type
    /// this extension registered before, in `init`: its own types, never
    /// core's. `editor` is added only where `autosave` is supported, as it
    /// implies it; a type registered again keeps the features it had and
    /// gains its new arguments' own.
    pub fn add_post_type_support(post_type: &str, feature: &str) -> Result<(), SdkError> {
        wit::add_post_type_support(post_type, feature)
    }

    /// `remove_post_type_support( $post_type, $feature )` (SDK 0.10), on the
    /// same terms; `autosave` is removed only where `editor` is not
    /// supported.
    pub fn remove_post_type_support(post_type: &str, feature: &str) -> Result<(), SdkError> {
        wit::remove_post_type_support(post_type, feature)
    }
}

/// `WP_Query` and `get_post()`.
pub mod query {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::query as wit;
    pub use crate::sys::query::{Found, Post};

    /// `new WP_Query( $args )`, its query variables built one by one.
    #[derive(Clone, Debug, Default)]
    pub struct Query {
        vars: Vec<(String, String)>,
    }

    impl Query {
        /// No variables yet: the latest posts.
        pub fn new() -> Query {
            Query::default()
        }

        /// Sets a query variable to a JSON value.
        pub fn var(mut self, name: &str, json: &str) -> Query {
            self.vars.push((name.into(), json.into()));
            self
        }

        /// Runs the query: its post types must be public or granted.
        pub fn posts(&self) -> Result<Found, SdkError> {
            let entries: Vec<(&str, &str)> = self
                .vars
                .iter()
                .map(|(name, json)| (name.as_str(), json.as_str()))
                .collect();
            wit::posts(&crate::json::object(&entries))
        }
    }

    /// `get_post( $id )`.
    pub fn get_post(id: u64) -> Result<Option<Post>, SdkError> {
        wit::get_post(id)
    }
}

/// `register_rest_route()`, in `init`, and the answers of its callbacks
/// (SDK 0.5): the host serves the route as WordPress serves a plugin's.
pub mod rest {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::json;
    use crate::sys::rest::{self as wit, Route as WitRoute};

    /// `register_rest_route( $namespace, $route, $args )`, `$route` a
    /// regex as WordPress's: each callback gets the request as JSON, its
    /// `method`, `route`, `params` (as `get_params()` gives them, checked
    /// and sanitized), `content_type` and `body`. `permission` runs first,
    /// and `callback` only when it answered `true`; anything else refuses,
    /// an [`error`] as itself. `args` is each argument's schema by name,
    /// as JSON; its `validate_callback` and `sanitize_callback` are the
    /// extension's callbacks by number, given the value, the request and
    /// the name, as WordPress gives them.
    pub fn route(
        namespace: &str,
        path: &str,
        methods: &[&str],
        callback: impl Into<u32>,
        permission: impl Into<u32>,
        args: &str,
    ) -> Result<(), SdkError> {
        register_route(
            namespace,
            path,
            methods,
            (callback.into(), permission.into()),
            (args, false),
        )
    }

    /// [`route`] with `'allow_batch' => array( 'v1' => true )`: the route
    /// `/batch/v1` serves, each of its requests checked by the route's own
    /// permission callback, as for any other request. The request a
    /// callback gets then has `headers` too, a request's own as the batch
    /// gave it, those the manifest's `[headers] read` names, lower case.
    pub fn batch_route(
        namespace: &str,
        path: &str,
        methods: &[&str],
        callback: impl Into<u32>,
        permission: impl Into<u32>,
        args: &str,
    ) -> Result<(), SdkError> {
        register_route(
            namespace,
            path,
            methods,
            (callback.into(), permission.into()),
            (args, true),
        )
    }

    fn register_route(
        namespace: &str,
        path: &str,
        methods: &[&str],
        (callback, permission): (u32, u32),
        (args, allow_batch): (&str, bool),
    ) -> Result<(), SdkError> {
        wit::register(&WitRoute {
            namespace: namespace.into(),
            path: path.into(),
            methods: methods.iter().map(|method| String::from(*method)).collect(),
            callback,
            permission,
            args: args.into(),
            allow_batch,
        })
    }

    /// A route as `register_rest_route()` takes it with its options (SDK
    /// 0.9): [`route`]'s arguments, the route's `schema`, the JSON object
    /// `get_public_item_schema()` answers (shown to `OPTIONS` and an index
    /// asked with `context=help`; empty for none), and `$override`.
    pub struct Route<'a> {
        /// `$route_namespace`.
        pub namespace: &'a str,
        /// `$route`.
        pub path: &'a str,
        /// `methods`.
        pub methods: &'a [&'a str],
        /// `callback`.
        pub callback: u32,
        /// `permission_callback`.
        pub permission: u32,
        /// `args`, as JSON.
        pub args: &'a str,
        /// The route option `schema`, as JSON, or empty.
        pub schema: &'a str,
        /// `$override`: replaces the endpoints the extension registered
        /// on the route before, which are otherwise added to.
        pub replace: bool,
    }

    /// `register_rest_route()` of `route` with its schema and `$override`.
    pub fn register(route: &Route) -> Result<(), SdkError> {
        let wit_route = WitRoute {
            namespace: route.namespace.into(),
            path: route.path.into(),
            methods: route
                .methods
                .iter()
                .map(|method| String::from(*method))
                .collect(),
            callback: route.callback,
            permission: route.permission,
            args: route.args.into(),
            allow_batch: false,
        };
        crate::sys::rest_routes::register(&wit_route, route.schema, route.replace)
    }

    /// [`response`] with links, as `add_links()` takes them (SDK 0.9):
    /// `links` a JSON object of each relation's link, or list of links,
    /// each an object of its `href` and attributes such as `embeddable`.
    /// A `self` link is given the methods its route allows, as WordPress
    /// gives them.
    pub fn linked(status: u16, headers: &[(&str, &str)], data: &str, links: &str) -> Value {
        envelope(status, headers, &[("data", data), ("links", links)])
    }

    /// `new WP_REST_Response( $data, $status, $headers )`, `data` as JSON:
    /// a callback's answer. A callback may answer any value instead, sent
    /// as data with 200. The host drops the headers an extension may not
    /// set (ADR 0022).
    pub fn response(status: u16, headers: &[(&str, &str)], data: &str) -> Value {
        envelope(status, headers, &[("data", data)])
    }

    /// A response's status, headers and `rest`, each JSON.
    fn envelope(status: u16, headers: &[(&str, &str)], rest: &[(&str, &str)]) -> Value {
        let headers: Vec<(&str, String)> = headers
            .iter()
            .map(|(name, value)| (*name, json::string(value)))
            .collect();
        let headers: Vec<(&str, &str)> = headers
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let (status, headers) = (format!("{status}"), json::object(&headers));
        let mut fields = Vec::from([("status", status.as_str()), ("headers", headers.as_str())]);
        fields.extend_from_slice(rest);
        Value::Json(json::object(&fields))
    }

    /// `new WP_Error( $code, $message, array( 'status' => $status ) )`: an
    /// answer of a callback, a permission callback or an argument's.
    pub fn error(code: &str, message: &str, status: u16) -> Value {
        let data = json::object(&[("status", &format!("{status}"))]);
        let (code, message) = (json::string(code), json::string(message));
        Value::Json(json::object(&[
            ("code", &code),
            ("message", &message),
            ("data", &data),
        ]))
    }
}

/// `add_shortcode()` and `remove_shortcode()`.
pub mod shortcodes {
    use super::SdkError;
    use crate::sys::shortcodes as wit;

    /// `add_shortcode( $tag, $callback )`, in `init`: the callback gets the
    /// attributes as JSON, the content and the tag.
    pub fn register(tag: &str, callback: impl Into<u32>) -> Result<(), SdkError> {
        wit::add(tag, callback.into())
    }

    /// `remove_shortcode( $tag )` of its own shortcode.
    pub fn remove(tag: &str) -> bool {
        wit::remove(tag)
    }
}

/// `register_block_type()` from the package's `block.json`.
pub mod blocks {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::sys::blocks as wit;

    /// `do_blocks( $text )` (SDK 0.10) anywhere in a request, for
    /// `[capabilities] render_blocks`: as a visitor sees it, with no global
    /// post, and without the stylesheets its blocks would add to the page.
    pub fn do_blocks(text: &str) -> Result<Vec<u8>, SdkError> {
        wit::do_blocks(text.as_bytes())
    }

    /// A piece of what a block prints ([`compose`]).
    #[derive(Clone, Debug, PartialEq)]
    pub enum Piece {
        /// Markup as it is.
        Html(Vec<u8>),
        /// The block's inner blocks with this context alone ([`inner`]).
        Inner(Vec<(String, Value)>),
        /// `do_blocks()` of this text.
        Blocks(String),
    }

    /// `register_block_type( $path, array( 'render_callback' => ... ) )`, in `init`.
    pub fn register(path: &str, render: Option<u32>) -> Result<(), SdkError> {
        wit::register(path, render)
    }

    /// [`register`] with `skip_inner_blocks` (SDK 0.10): the callback's
    /// `$content` is empty, for a block that composes its inner blocks.
    pub fn register_skipping_inner(path: &str, render: u32) -> Result<(), SdkError> {
        wit::register_skipping_inner(path, render)
    }

    /// Has `pieces` printed for the block whose render callback is running
    /// (SDK 0.10, `[capabilities] render_blocks`), once the callback is
    /// done and before what it answers. Calls add up, to 1024 pieces and
    /// 8 MiB a callback; the pieces before one refused stay.
    pub fn compose(pieces: &[Piece]) -> Result<(), SdkError> {
        pieces.iter().try_for_each(|piece| match piece {
            Piece::Html(html) => wit::compose_html(html),
            Piece::Blocks(text) => wit::compose_blocks(text),
            Piece::Inner(context) => {
                let entry = |(name, value): &(String, Value)| (name.clone(), value.__to_wit());
                let context: Vec<_> = context.iter().map(entry).collect();
                wit::compose_inner(&context)
            }
        })
    }

    /// `( new WP_Block( $block->parsed_block, $context ) )->render( array(
    /// 'dynamic' => false ) )`: the block's inner blocks with `context` as
    /// their only context. The post of `postId` is the global one while they
    /// render; nothing is printed for one the reader may not see.
    pub fn inner(context: &[(&str, Value)]) -> Piece {
        let entry = |(name, value): &(&str, Value)| (String::from(*name), value.clone());
        Piece::Inner(context.iter().map(entry).collect())
    }

    /// `get_block_wrapper_attributes( $extra_attributes )` in a render
    /// callback (SDK 0.10), `extra` a JSON object of attributes: those of the
    /// block's supports, escaped. Outside one, `extra` alone.
    pub fn get_block_wrapper_attributes(extra: &str) -> Result<String, SdkError> {
        let extra = Value::Json(extra.into());
        let given = crate::context::get("get_block_wrapper_attributes", &[extra]);
        crate::format::text(given)
    }
}

/// `wp_register_script()`, `wp_enqueue_style()` and friends.
///
/// From SDK 0.10 a script of the extension's own on an hs-admin screen
/// needs `[admin] scripts`: without it `register` of a script,
/// `add_inline` of a script, `set_script_translations`, `localize` and
/// `register_module` answer `SdkError::Denied` there, and its answer to
/// `script_loader_tag` or `wp_inline_script_attributes` there is not taken,
/// as the `admin` module says. Its styles need no key, and the front end is not concerned.
pub mod assets {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::assets as wit;
    pub use crate::sys::assets::{Asset, AssetKind};

    /// `wp_register_script()` or `wp_register_style()`, its `src` a file of
    /// the package's `public/`.
    pub fn register(asset: &Asset) -> Result<(), SdkError> {
        wit::register(asset)
    }

    /// `wp_enqueue_script( $handle )` or `wp_enqueue_style( $handle )`.
    pub fn enqueue(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        wit::enqueue(kind, handle)
    }

    /// `wp_add_inline_script()` or `wp_add_inline_style()`.
    pub fn add_inline(
        kind: AssetKind,
        handle: &str,
        data: &str,
        before: bool,
    ) -> Result<(), SdkError> {
        wit::add_inline(kind, handle, data, before)
    }

    /// `wp_script_add_data( $handle, $key, $value )` or
    /// `wp_style_add_data()` (SDK 0.6): a script's `strategy` (`defer` or
    /// `async`) or `fetchpriority`, a style's `rtl`, `suffix` or `conditional`
    /// (which prints nothing and drops what it needs).
    pub fn add_data(
        kind: AssetKind,
        handle: &str,
        key: &str,
        value: &str,
    ) -> Result<bool, SdkError> {
        wit::add_data(kind, handle, key, value)
    }

    /// `wp_set_script_translations( $handle, $domain, $path )` (SDK 0.6).
    pub fn set_script_translations(
        handle: &str,
        domain: &str,
        path: Option<&str>,
    ) -> Result<bool, SdkError> {
        wit::set_script_translations(handle, domain, path)
    }

    /// `wp_localize_script( $handle, $object_name, $l10n )` (SDK 0.8), `l10n`
    /// a JSON object: false for a script not registered.
    pub fn localize(handle: &str, object_name: &str, l10n: &str) -> Result<bool, SdkError> {
        wit::localize(handle, object_name, l10n)
    }

    /// `wp_dequeue_script( $handle )` or `wp_dequeue_style()` (SDK 0.8).
    pub fn dequeue(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        wit::dequeue(kind, handle)
    }

    /// `wp_deregister_script( $handle )` or `wp_deregister_style()` (SDK
    /// 0.8) of a handle an extension registered.
    pub fn deregister(kind: AssetKind, handle: &str) -> Result<(), SdkError> {
        wit::deregister(kind, handle)
    }

    /// `wp_script_is( $handle, $status )` or `wp_style_is()` (SDK 0.8):
    /// `registered`, `enqueued`, `to_do` or `done`; since 0.10 on hs-admin's
    /// screens too.
    pub fn is(kind: AssetKind, handle: &str, status: &str) -> Result<bool, SdkError> {
        wit::is(kind, handle, status)
    }

    /// `wp_register_script_module()`'s arguments (SDK 0.9).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ScriptModule {
        /// `$id`, not under `@wordpress/`.
        pub id: String,
        /// `$src`, a file of the package's `public/`, empty for none.
        pub src: String,
        /// `$deps`: each module's id and whether it is a dynamic import.
        pub deps: Vec<(String, bool)>,
        /// `$version`: none for WordPress's, empty for none.
        pub version: Option<String>,
        /// `in_footer`, which only a block theme's head tells apart.
        pub in_footer: bool,
        /// `fetchpriority`: `auto`, `low` or `high`.
        pub fetchpriority: String,
    }

    /// `wp_register_script_module()` (SDK 0.9): a module already registered,
    /// core's included, stays as it is.
    pub fn register_module(module: &ScriptModule) -> Result<(), SdkError> {
        let version = module.version.as_deref();
        let (id, src) = (&module.id, &module.src);
        wit::register_module(
            id,
            src,
            &module.deps,
            version,
            module.in_footer,
            &module.fetchpriority,
        )
    }

    /// `wp_enqueue_script_module( $id )` (SDK 0.9): a module an extension or
    /// core registered. A script's `module_dependencies` go through
    /// [`add_data`], their JSON list as its value.
    pub fn enqueue_module(id: &str) -> Result<(), SdkError> {
        wit::enqueue_module(id)
    }
}

/// The block patterns a plugin registers and takes out in a callback of
/// `init` (SDK 0.10), shown in the editors' inserter and where a template or
/// a text names one.
pub mod block_patterns {
    use super::SdkError;
    use crate::sys::block_patterns as wit;

    /// `register_block_pattern( $pattern_name, $pattern_properties )`, as
    /// JSON, its markup in `content`. A name of the theme's or of another
    /// extension's is refused; core's is replaced.
    pub fn register(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register(name, args)
    }

    /// `unregister_block_pattern( $pattern_name )` of its own or core's:
    /// false for none of the name.
    pub fn unregister(name: &str) -> Result<bool, SdkError> {
        wit::unregister(name)
    }

    /// `register_block_pattern_category( $category_name, $category_properties )`,
    /// as JSON.
    pub fn register_category(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register_category(name, args)
    }

    /// `unregister_block_pattern_category( $category_name )`: false for none
    /// of the name.
    pub fn unregister_category(name: &str) -> Result<bool, SdkError> {
        wit::unregister_category(name)
    }
}

/// `wp_interactivity_state()`, `wp_interactivity_config()` and
/// `wp_interactivity_data_wp_context()` (SDK 0.9).
pub mod interactivity {
    use alloc::string::String;

    use super::SdkError;
    use crate::format::esc_attr;
    use crate::sys::interactivity as wit;

    /// `wp_interactivity_state( $store_namespace, $state )` while a page
    /// renders: `data`, a JSON object or list, is merged into the store's
    /// state as `array_replace_recursive()` merges it, and the answer is the
    /// state as JSON; without `data` it is the state as it is. The store is
    /// named for the extension or for the plugin it replaces; another, and
    /// every `core` store, is refused. `{}` stays an object, and `[]` is a list. A
    /// derived state PHP gives as a closure is [`derive`]'s.
    pub fn state(namespace: &str, data: Option<&str>) -> Result<String, SdkError> {
        wit::state(namespace, data)
    }

    /// `wp_interactivity_config( $store_namespace, $config )`, the same way.
    pub fn config(namespace: &str, data: Option<&str>) -> Result<String, SdkError> {
        wit::config(namespace, data)
    }

    /// Derived state (SDK 0.10), as a PHP plugin puts a closure at `path`
    /// (keys joined by dots) of the store's state: `callback`, a filter, is
    /// run at each element whose directives name the path. It is handed, as
    /// JSON, the element's context of the store
    /// (`wp_interactivity_get_context()`), the element with its `attributes`
    /// (`wp_interactivity_get_element()`), and every store's context.
    pub fn derive(namespace: &str, path: &str, callback: impl Into<u32>) -> Result<(), SdkError> {
        wit::derive(namespace, path, callback.into())
    }

    /// `wp_interactivity_data_wp_context( $context, $store_namespace )`:
    /// the `data-wp-context` attribute of `context`, JSON, in single quotes
    /// with `<`, `>`, `&`, `'` and `"` of its strings escaped as PHP's
    /// `JSON_HEX_*` flags escape them, and the namespace first, escaped, when
    /// there is one. An empty object, list or text is `{}`.
    pub fn data_wp_context(context: &str, namespace: &str) -> String {
        let mut out = String::from("data-wp-context='");
        if !namespace.is_empty() {
            out.push_str(&esc_attr(namespace));
            out.push_str("::");
        }
        let json = context.trim();
        if matches!(json, "" | "{}" | "[]" | "null" | "false" | "0" | "\"\"") {
            out.push_str("{}");
        } else {
            out.push_str(&hex_escaped(json));
        }
        out.push('\'');
        out
    }

    /// `json` with the characters PHP's `JSON_HEX_TAG`, `JSON_HEX_AMP`,
    /// `JSON_HEX_APOS` and `JSON_HEX_QUOT` escape inside its strings escaped
    /// the same way.
    fn hex_escaped(json: &str) -> String {
        let mut out = String::with_capacity(json.len());
        let (mut quoted, mut escaped) = (false, false);
        for c in json.chars() {
            if !quoted {
                quoted = c == '"';
                out.push(c);
            } else if escaped {
                escaped = false;
                if c == '"' {
                    out.push_str("u0022");
                } else {
                    out.push(c);
                }
            } else {
                match c {
                    '\\' => {
                        escaped = true;
                        out.push(c);
                    }
                    '"' => {
                        quoted = false;
                        out.push(c);
                    }
                    '<' => out.push_str("\\u003C"),
                    '>' => out.push_str("\\u003E"),
                    '&' => out.push_str("\\u0026"),
                    '\'' => out.push_str("\\u0027"),
                    _ => out.push(c),
                }
            }
        }
        out
    }
}

/// `wp_schedule_event()` and friends, for hooks the manifest declares.
pub mod cron {
    use super::{SdkError, to_wit};
    use crate::Value;
    use crate::sys::cron as wit;

    /// `wp_schedule_event( $timestamp, $recurrence, $hook, $args )`, or
    /// `wp_schedule_single_event()` without a recurrence.
    pub fn schedule(
        timestamp: i64,
        recurrence: Option<&str>,
        hook: &str,
        args: &[Value],
    ) -> Result<(), SdkError> {
        wit::schedule(timestamp, recurrence, hook, &to_wit(args))
    }

    /// `wp_clear_scheduled_hook( $hook, $args )`: the events removed.
    pub fn unschedule(hook: &str, args: &[Value]) -> Result<u32, SdkError> {
        wit::unschedule(hook, &to_wit(args))
    }

    /// `wp_next_scheduled( $hook, $args )`.
    pub fn next(hook: &str, args: &[Value]) -> Option<i64> {
        wit::next(hook, &to_wit(args))
    }

    /// `wp_get_schedules()` (SDK 0.9): WordPress's recurrences and those the
    /// manifest's `[hooks] schedules` adds and the site approved, each a name
    /// and its interval in seconds.
    pub fn schedules() -> alloc::vec::Vec<(alloc::string::String, u32)> {
        wit::schedules()
    }
}

/// `wp_mail()`, when the manifest grants mail.
pub mod mail {
    use super::SdkError;
    use crate::sys::mail as wit;
    pub use crate::sys::mail::Message;

    /// `wp_mail( $to, $subject, $message, $headers, $attachments )`.
    pub fn send(message: &Message) -> Result<bool, SdkError> {
        wit::send(message)
    }
}

/// The current user, `current_user_can()` and nonces.
pub mod auth {
    use alloc::string::String;

    use super::to_wit;
    use crate::Value;
    use crate::sys::auth as wit;

    /// `get_current_user_id()`.
    pub fn current_user() -> u64 {
        wit::current_user()
    }

    /// `current_user_can( $capability, ...$args )`.
    pub fn can(capability: &str, args: &[Value]) -> bool {
        wit::user_can(capability, &to_wit(args))
    }

    /// `wp_create_nonce( $action )`.
    pub fn create_nonce(action: &str) -> String {
        wit::create_nonce(action)
    }

    /// `wp_verify_nonce( $nonce, $action )`: 1, 2, or 0 when it fails.
    pub fn verify_nonce(nonce: &str, action: &str) -> u8 {
        wit::verify_nonce(nonce, action)
    }

    /// A `nonce_user_logged_out` filter (SDK 0.9, in a request): a
    /// visitor's nonces of the actions the manifest's `[capabilities]
    /// guest_nonces` begins are made and checked for `subject`, their
    /// session, in place of user 0, as WooCommerce answers its customer's
    /// ID. One to 64 letters, digits, `_` and `-`, not digits alone.
    pub fn set_guest_nonce_subject(subject: &str) -> Result<(), crate::SdkError> {
        wit::set_guest_nonce_subject(subject)
    }

    /// A `map_meta_cap` filter (SDK 0.8, in `init`): `capability`, the
    /// plugin's own, asks for the core capabilities `caps` wherever checked.
    pub fn map_meta_cap(capability: &str, caps: &[&str]) -> Result<(), crate::SdkError> {
        let caps: alloc::vec::Vec<String> = caps.iter().map(|cap| String::from(*cap)).collect();
        wit::map_meta_cap(capability, &caps)
    }
}

/// `__()`, `_x()`, `_n()` and `_nx()` in the extension's text domain.
pub mod i18n {
    use alloc::string::String;

    use crate::sys::i18n as wit;

    /// `__( $text )`.
    pub fn translate(text: &str) -> String {
        wit::translate(text, None)
    }

    /// `_x( $text, $context )`.
    pub fn translate_with_context(text: &str, context: &str) -> String {
        wit::translate(text, Some(context))
    }

    /// `_n( $single, $plural, $number )`.
    pub fn plural(single: &str, plural: &str, number: u64) -> String {
        wit::translate_plural(single, plural, number, None)
    }

    /// `_nx( $single, $plural, $number, $context )`.
    pub fn plural_with_context(single: &str, plural: &str, number: u64, context: &str) -> String {
        wit::translate_plural(single, plural, number, Some(context))
    }
}

/// `get_transient()` and friends, and their site forms, for the transient
/// names the manifest grants (SDK 0.2).
pub mod transients {
    use super::SdkError;
    use crate::Value;
    use crate::sys::transients as wit;

    /// `get_transient( $name )`: none when missing or expired.
    pub fn get(name: &str) -> Result<Option<Value>, SdkError> {
        wit::get(name, false).map(|value| value.map(Value::__from_wit))
    }

    /// `set_transient( $name, $value, $expiration )`, 0 for no expiry.
    pub fn set(name: &str, value: &Value, expiration: i64) -> Result<bool, SdkError> {
        wit::set(name, &value.__to_wit(), expiration, false)
    }

    /// `delete_transient( $name )`.
    pub fn delete(name: &str) -> Result<bool, SdkError> {
        wit::delete(name, false)
    }

    /// `get_site_transient( $name )`.
    pub fn get_site(name: &str) -> Result<Option<Value>, SdkError> {
        wit::get(name, true).map(|value| value.map(Value::__from_wit))
    }

    /// `set_site_transient( $name, $value, $expiration )`.
    pub fn set_site(name: &str, value: &Value, expiration: i64) -> Result<bool, SdkError> {
        wit::set(name, &value.__to_wit(), expiration, true)
    }

    /// `delete_site_transient( $name )`.
    pub fn delete_site(name: &str) -> Result<bool, SdkError> {
        wit::delete(name, true)
    }
}

/// `get_role()`, `add_role()`, `remove_role()`, a role's `add_cap()` and
/// `remove_cap()`, and `get_editable_roles()`, for the roles and
/// capabilities the manifest grants (SDK 0.2, 0.8 and 0.9).
pub mod roles {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::roles as wit;

    /// `get_role( $role )->capabilities`: none for no such role.
    pub fn get(role: &str) -> Result<Option<Vec<(String, bool)>>, SdkError> {
        wit::get(role)
    }

    /// `add_role( $role, $display_name, $capabilities )`: false when the
    /// role exists.
    pub fn add(role: &str, display_name: &str, caps: &[(&str, bool)]) -> Result<bool, SdkError> {
        let caps: Vec<(String, bool)> = caps
            .iter()
            .map(|(cap, grant)| (String::from(*cap), *grant))
            .collect();
        wit::add(role, display_name, &caps)
    }

    /// `remove_role( $role )`: false for no such role.
    pub fn remove(role: &str) -> Result<bool, SdkError> {
        wit::remove(role)
    }

    /// `get_role( $role )->add_cap( $cap, $grant )`: false for no such role.
    pub fn add_cap(role: &str, cap: &str, grant: bool) -> Result<bool, SdkError> {
        wit::add_cap(role, cap, grant)
    }

    /// `get_role( $role )->remove_cap( $cap )`: false for no such role.
    pub fn remove_cap(role: &str, cap: &str) -> Result<bool, SdkError> {
        wit::remove_cap(role, cap)
    }

    /// `add_role( $role, $display_name, get_role( $from )->capabilities )`
    /// (SDK 0.8): false when the role exists or `from` does not.
    pub fn add_from(role: &str, display_name: &str, from: &str) -> Result<bool, SdkError> {
        wit::add_from(role, display_name, from)
    }

    /// Each capability of its own role `role` that `from` holds too set to
    /// `from`'s value (SDK 0.8), as Yoast SEO brings its roles in line.
    pub fn sync(role: &str, from: &str) -> Result<bool, SdkError> {
        wit::sync(role, from)
    }

    /// `get_editable_roles()` (SDK 0.9): each role's slug and display name,
    /// translated as `translate_user_role()` does, in the site's order,
    /// without capabilities. Needs `[roles] editable` and a current user
    /// who may `edit_users`, `promote_users` or `manage_options`.
    pub fn editable() -> Result<Vec<(String, String)>, SdkError> {
        wit::editable()
    }
}

/// `wp_safe_remote_request()` to the hosts the manifest grants (SDK 0.2).
pub mod http {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::http as wit;

    /// An answer: its status, its headers (names in lower case) and its body.
    pub type Response = (u16, Vec<(String, Vec<u8>)>, Vec<u8>);

    /// `wp_safe_remote_request( $url, array( 'method' => $method, 'headers'
    /// => $headers, 'body' => $body, 'timeout' => $timeout ) )`.
    pub fn send(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
        timeout: u32,
    ) -> Result<Response, SdkError> {
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(name, value)| (String::from(*name), String::from(*value)))
            .collect();
        wit::send(method, url, &headers, body, timeout)
    }

    /// Whether `url`'s host is one a request may go to (SDK 0.9): named in
    /// the manifest's `[http] hosts`, or approved by the site's owner for a
    /// manifest that sets `[http] dynamic`.
    pub fn host_approved(url: &str) -> bool {
        wit::host_approved(url)
    }

    /// The host of `url` when it awaits the site's owner (SDK 0.9): the
    /// manifest sets `[http] dynamic` and the host is not approved yet. The
    /// owner approves it on the plugin's permissions screen.
    pub fn host_pending(url: &str) -> Option<String> {
        wit::host_pending(url)
    }
}

/// The request being served as PHP's superglobals hold it, read only, as
/// a plugin reads a form on `parse_request` or in a REST route.
pub mod superglobals {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::superglobals as wit;

    /// `wp_unslash( $_SERVER[ $name ] )` for the client's address, user agent
    /// and referer, the request's method (`REQUEST_METHOD`) and the site's own
    /// host and `HTTPS`, behind `[request] client`,
    /// and for `REQUEST_URI`, which needs no permission.
    pub fn server(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        wit::server(name)
    }

    /// `wp_unslash( $_POST )` as JSON. As [`files`], [`get`] and [`request`],
    /// it fails for a form that is not UTF-8 or larger than the extension's
    /// limits leave room for: a check that reads it refuses such a form.
    pub fn post() -> Result<String, SdkError> {
        wit::post()
    }

    /// `$_FILES` as JSON: each file's `name`, `full_path`, `type`,
    /// `tmp_name`, `error` and `size` under its field's name.
    pub fn files() -> Result<String, SdkError> {
        wit::files()
    }

    /// `file_get_contents( $tmp_name )` of a file of [`files`] that arrived;
    /// none for any other name, as `is_uploaded_file()` refuses it, and for
    /// a file larger than the extension's limits leave room for.
    pub fn uploaded(tmp_name: &str) -> Option<Vec<u8>> {
        wit::uploaded(tmp_name)
    }

    /// `wp_unslash( $_GET )` as JSON (SDK 0.8).
    pub fn get() -> Result<String, SdkError> {
        wit::get()
    }

    /// `wp_unslash( $_REQUEST )` as JSON (SDK 0.8): `$_GET` and `$_POST` as
    /// `array_merge()` joins them.
    pub fn request() -> Result<String, SdkError> {
        wit::request()
    }

    /// `$_COOKIE[ $name ]` (SDK 0.8) of a cookie the manifest's `[request]
    /// cookies` names, never one of WordPress's own: none when it is not set.
    pub fn cookie(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        wit::cookie(name)
    }
}

/// The cookies and headers sent with the request's answer, and the request
/// headers of a REST request (SDK 0.9).
pub mod headers {
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::headers as wit;

    /// `setcookie( $name, $value, $expires )` of a cookie the manifest's
    /// `[request] set_cookies` names, `expires` 0 for the browser's
    /// session. The host decides its path, `Secure`, `SameSite` and, by
    /// `script_cookies`, `HttpOnly`.
    pub fn set_cookie(name: &str, value: &[u8], expires: i64) -> Result<(), SdkError> {
        wit::set_cookie(name, value, expires)
    }

    /// `setcookie( $name, '' )`, which clears the cookie.
    pub fn clear_cookie(name: &str) -> Result<(), SdkError> {
        wit::set_cookie(name, b"", 0)
    }

    /// `$_SERVER['HTTP_*']` of a request header `[headers] read` names, in
    /// a REST request: `WP_REST_Request::get_header( $name )`. `Range` under
    /// `[headers] range` (SDK 0.10) is read in any request.
    pub fn get_header(name: &str) -> Result<Option<Vec<u8>>, SdkError> {
        wit::request(name)
    }

    /// `header( "$name: $value" )` of a header `[headers] send` names. A
    /// `Referrer-Policy` (SDK 0.10) is `no-referrer`, `same-origin`,
    /// `strict-origin` or `strict-origin-when-cross-origin`.
    pub fn header(name: &str, value: &str) -> Result<(), SdkError> {
        wit::send(name, value)
    }

    /// `nocache_headers()`.
    pub fn nocache_headers() -> Result<(), SdkError> {
        wit::nocache()
    }
}

/// The loop and the template tags a classic theme's templates call (SDK
/// 0.3, ADR 0023), by WordPress's names.
#[cfg(any(feature = "theme", not(target_arch = "wasm32")))]
pub mod template {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::{SdkError, to_wit};
    use crate::Value;
    use crate::sys::template::{self as wit, PartKind};

    /// `have_posts()`.
    pub fn have_posts() -> bool {
        wit::have_posts()
    }

    /// `the_post()`.
    pub fn the_post() {
        wit::the_post();
    }

    /// `rewind_posts()`.
    pub fn rewind_posts() {
        wit::rewind_posts();
    }

    /// `wp_reset_postdata()`.
    pub fn wp_reset_postdata() {
        wit::reset_postdata();
    }

    /// `in_the_loop()`.
    pub fn in_the_loop() -> bool {
        wit::in_the_loop()
    }

    /// A conditional tag by name: `is( "is_singular", &[] )` is `is_singular()`.
    pub fn is(name: &str, args: &[Value]) -> Result<bool, SdkError> {
        wit::conditional(name, &to_wit(args))
    }

    /// A template tag that prints, by name: the bytes PHP prints.
    pub fn print(name: &str, args: &[Value]) -> Result<Vec<u8>, SdkError> {
        wit::print(name, &to_wit(args))
    }

    /// A template tag that answers a value, by name.
    pub fn get(name: &str, args: &[Value]) -> Result<Value, SdkError> {
        wit::get(name, &to_wit(args)).map(Value::__from_wit)
    }

    /// `get_search_form( $args )` (0.6): the host's form, or the theme's own
    /// `searchform.php` rendered by `searchform` through `get_search_form`.
    pub fn get_search_form<P: crate::Plugin>(
        args: &[Value],
        searchform: impl FnOnce(&Value) -> Result<Vec<u8>, String>,
    ) -> Result<Vec<u8>, String> {
        let answer = get("get_search_form", args).map_err(|err| alloc::format!("{err:?}"))?;
        let Value::Json(_) = answer else {
            return Ok(answer.text().unwrap_or_default().into());
        };
        let form = searchform(&answer)?;
        let text = Value::Text(String::from_utf8_lossy(&form).into_owned());
        match crate::hooks::filter::<P>("get_search_form", text, &[answer]) {
            Value::Text(filtered) => Ok(filtered.into_bytes()),
            _ => Ok(form),
        }
    }

    /// `get_header( $name, $args )`: the file to render, if any.
    pub fn get_header(name: Option<&str>, args: &[Value]) -> Option<String> {
        wit::part(PartKind::Header, "header", name, &to_wit(args))
    }

    /// `get_footer( $name, $args )`.
    pub fn get_footer(name: Option<&str>, args: &[Value]) -> Option<String> {
        wit::part(PartKind::Footer, "footer", name, &to_wit(args))
    }

    /// `get_sidebar( $name, $args )`.
    pub fn get_sidebar(name: Option<&str>, args: &[Value]) -> Option<String> {
        wit::part(PartKind::Sidebar, "sidebar", name, &to_wit(args))
    }

    /// `get_template_part( $slug, $name, $args )`.
    pub fn get_template_part(slug: &str, name: Option<&str>, args: &[Value]) -> Option<String> {
        wit::part(PartKind::TemplatePart, slug, name, &to_wit(args))
    }
}

/// What a classic theme's `functions.php` sets up, and its theme mods (SDK
/// 0.3, ADR 0023).
#[cfg(any(feature = "theme", not(target_arch = "wasm32")))]
pub mod theme {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::{SdkError, to_wit};
    use crate::Value;
    use crate::sys::theme_setup as wit;
    pub use crate::sys::theme_setup::TemplateFile;

    /// The template files the theme has, in `init`.
    pub fn templates(files: &[TemplateFile]) -> Result<(), SdkError> {
        wit::templates(files)
    }

    /// `add_theme_support( $feature, ...$args )`.
    pub fn add_support(feature: &str, args: &[Value]) -> Result<(), SdkError> {
        wit::add_support(feature, &to_wit(args))
    }

    /// `remove_theme_support( $feature )`.
    pub fn remove_support(feature: &str) -> bool {
        wit::remove_support(feature)
    }

    /// `register_nav_menus( $locations )`: each location and its description.
    pub fn register_nav_menus(locations: &[(&str, &str)]) -> Result<(), SdkError> {
        let locations: Vec<(String, String)> = locations
            .iter()
            .map(|(location, description)| (String::from(*location), String::from(*description)))
            .collect();
        wit::register_nav_menus(&locations)
    }

    /// `register_sidebar( $args )`, its arguments as JSON: its id.
    pub fn register_sidebar(args: &str) -> Result<String, SdkError> {
        wit::register_sidebar(args)
    }

    /// `add_image_size( $name, $width, $height, $crop )`.
    pub fn add_image_size(
        name: &str,
        width: u32,
        height: u32,
        crop: &Value,
    ) -> Result<(), SdkError> {
        wit::add_image_size(name, width, height, &crop.__to_wit())
    }

    /// `set_post_thumbnail_size( $width, $height, $crop )`.
    pub fn set_post_thumbnail_size(width: u32, height: u32, crop: &Value) -> Result<(), SdkError> {
        wit::set_post_thumbnail_size(width, height, &crop.__to_wit())
    }

    /// `add_editor_style( $stylesheets )`, files of the package's `public/`.
    pub fn add_editor_style(files: &[&str]) -> Result<(), SdkError> {
        let files: Vec<String> = files.iter().map(|file| String::from(*file)).collect();
        wit::add_editor_style(&files)
    }

    /// `$content_width = $width`.
    pub fn set_content_width(width: u32) -> Result<(), SdkError> {
        wit::set_content_width(width)
    }

    /// `register_block_style( $block_name, $style_properties )`, as JSON.
    pub fn register_block_style(block: &str, args: &str) -> Result<(), SdkError> {
        wit::register_block_style(block, args)
    }

    /// `register_block_pattern( $pattern_name, $pattern_properties )`, as JSON,
    /// on `init`: the markup in `content`, not a `filePath`.
    pub fn register_block_pattern(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register_block_pattern(name, args)
    }

    /// `register_block_pattern_category( $category_name, $category_properties )`,
    /// as JSON.
    pub fn register_block_pattern_category(name: &str, args: &str) -> Result<(), SdkError> {
        wit::register_block_pattern_category(name, args)
    }

    /// `get_theme_mod( $name, $default )`.
    pub fn get_mod(name: &str, default: Option<&Value>) -> Result<Option<Value>, SdkError> {
        let default = default.map(Value::__to_wit);
        let value = wit::get_mod(name, default.as_ref());
        value.map(|value| value.map(Value::__from_wit))
    }

    /// `set_theme_mod( $name, $value )`.
    pub fn set_mod(name: &str, value: &Value) -> Result<bool, SdkError> {
        wit::set_mod(name, &value.__to_wit())
    }

    /// `remove_theme_mod( $name )`.
    pub fn remove_mod(name: &str) -> Result<bool, SdkError> {
        wit::remove_mod(name)
    }
}

/// `customize_register`'s `$wp_customize` (SDK 0.3, ADR 0023).
#[cfg(any(feature = "theme", not(target_arch = "wasm32")))]
pub mod customize {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::customize as wit;
    pub use crate::sys::customize::CustomizeKind;

    /// `$wp_customize->add_panel()` and the others: its id, its arguments
    /// as JSON and its callbacks (`sanitize_callback` and the rest) by number.
    pub fn add(
        kind: CustomizeKind,
        id: &str,
        args: &str,
        callbacks: &[(&str, u32)],
    ) -> Result<(), SdkError> {
        let callbacks: Vec<(String, u32)> = callbacks
            .iter()
            .map(|(role, callback)| (String::from(*role), *callback))
            .collect();
        wit::add(kind, id, args, &callbacks)
    }

    /// `$wp_customize->remove_panel()` and the others.
    pub fn remove(kind: CustomizeKind, id: &str) -> bool {
        wit::remove(kind, id)
    }

    /// `$wp_customize->register_section_type()` or `register_control_type()`
    /// of a type of the theme's own, with its JavaScript template
    /// (`render_template()` or `content_template()`), empty for none
    /// (SDK 0.10). The template runs as script in the Customizer's controls,
    /// so it needs `[admin] scripts`.
    pub fn register_type(kind: CustomizeKind, name: &str, template: &str) -> Result<(), SdkError> {
        wit::register_type(kind, name, &[String::from(template)])
    }

    /// `$wp_customize->register_panel_type()`, with its `content_template()`
    /// and its `render_template()` (SDK 0.10), which need `[admin] scripts`.
    pub fn register_panel_type(name: &str, content: &str, frame: &str) -> Result<(), SdkError> {
        let templates = [String::from(content), String::from(frame)];
        wit::register_type(CustomizeKind::Panel, name, &templates)
    }

    /// Registers a type whose class extends one of core's without templates
    /// of its own: a panel or section like `default`, a control like
    /// `color`, `media`, `upload`, `image` or `cropped_image` (SDK 0.10).
    pub fn register_type_like(kind: CustomizeKind, name: &str, core: &str) -> Result<(), SdkError> {
        wit::register_type_like(kind, name, core)
    }

    /// Presents a panel, section, setting or control that is there otherwise,
    /// core's or the theme's (SDK 0.10), as PHP sets a property of it:
    /// `$wp_customize->get_setting( 'blogname' )->transport = 'postMessage'`
    /// is `change(CustomizeKind::Setting, "blogname",
    /// r#"{"transport":"postMessage"}"#)`.
    pub fn change(kind: CustomizeKind, id: &str, args: &str) -> Result<(), SdkError> {
        wit::change(kind, id, args)
    }
}

/// Admin pages and the settings API (SDK 0.4), registered in `init`: the
/// host puts each page in hs-admin's menu where PHP puts it, checks its
/// capability and prints what its callback answers. The page's own
/// output is the extension's to escape; the markup the host answers
/// (`settings_fields()`, `do_settings_sections()`'s) prints as it is.
///
/// From SDK 0.10 what an extension prints on an hs-admin screen without
/// `[admin] scripts` passes the admin's kses list, the post list with the
/// fields of a form and its own styles: its pages, meta boxes, dashboard
/// widgets, settings sections and fields, Help panel, toolbar items, the
/// titles of each, its widgets' forms, what its callbacks of a printing
/// action print and the markup it answers the admin's markup filters (its
/// lists, footer, avatars, the editor's settings, the media library's data,
/// the privacy tools), also as a step of another extension's chain. Its
/// answer to a filter whose value is a script or names one
/// (`script_loader_tag`, `mce_external_plugins`,
/// `wp_inline_script_attributes`) is not taken there, and
/// `block_editor_settings_all` and the avatar data filters keep the
/// `__unstableResolvedAssets` and `extra_attr` they were handed. In
/// `admin-ajax.php`, whose answers go into the open screen, the same holds,
/// but for what it answers its own `wp_ajax_*` action. With the item it
/// prints as it is.
pub mod admin {
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::admin as wit;
    use crate::{Plugin, Value};

    pub use crate::sys::admin::{Page, Piece};
    pub use crate::sys::current_screen::Screen;

    /// `submit_button()`: its button with its defaults.
    pub const SUBMIT_BUTTON: &str = "<p class=\"submit\"><input type=\"submit\" name=\"submit\" id=\"submit\" class=\"button button-primary\" value=\"Save Changes\"  /></p>";

    /// `add_menu_page( $page_title, $menu_title, $capability, $menu_slug,
    /// $callback, $icon_url, $position )`, `icon` a `dashicons-*` class or
    /// empty.
    pub fn add_menu_page(
        page_title: &str,
        menu_title: &str,
        capability: &str,
        menu_slug: &str,
        callback: impl Into<u32>,
        icon: &str,
        position: Option<i32>,
    ) -> Result<(), SdkError> {
        let titles = (page_title, menu_title);
        add(
            None,
            titles,
            capability,
            menu_slug,
            callback.into(),
            icon,
            position,
        )
    }

    /// `add_submenu_page( $parent_slug, $page_title, $menu_title,
    /// $capability, $menu_slug, $callback, $position )`. The parent may be
    /// another active plugin's top level slug, even if it loads later.
    /// The host omits a missing parent's pages and duplicate slugs.
    /// The child keeps its own capability and callback.
    pub fn add_submenu_page(
        parent_slug: &str,
        page_title: &str,
        menu_title: &str,
        capability: &str,
        menu_slug: &str,
        callback: impl Into<u32>,
        position: Option<i32>,
    ) -> Result<(), SdkError> {
        let titles = (page_title, menu_title);
        let parent = Some(parent_slug);
        add(
            parent,
            titles,
            capability,
            menu_slug,
            callback.into(),
            "",
            position,
        )
    }

    /// [`add_menu_page`] at a position that may be a fraction (SDK 0.10), as
    /// `58.5`, which PHP takes for a menu between 58 and 59.
    pub fn add_menu_page_at(
        (page_title, menu_title): (&str, &str),
        capability: &str,
        menu_slug: &str,
        callback: impl Into<u32>,
        icon: &str,
        position: f64,
    ) -> Result<(), SdkError> {
        let page = Page {
            parent: None,
            page_title: page_title.into(),
            menu_title: menu_title.into(),
            capability: capability.into(),
            slug: menu_slug.into(),
            callback: callback.into(),
            icon: icon.into(),
            position: None,
        };
        wit::add_page_at(&page, position)
    }

    /// `remove_submenu_page( $menu_slug, $submenu_slug )` (SDK 0.10) in
    /// `init`: the entry leaves the menu, and whoever could open its page
    /// still can. An entry of WordPress's needs `[admin] hidden_items`.
    pub fn remove_submenu_page(menu_slug: &str, submenu_slug: &str) -> Result<(), SdkError> {
        wit::remove_submenu_page(menu_slug, submenu_slug)
    }

    fn add(
        parent: Option<&str>,
        (page_title, menu_title): (&str, &str),
        capability: &str,
        slug: &str,
        callback: u32,
        icon: &str,
        position: Option<i32>,
    ) -> Result<(), SdkError> {
        wit::add_page(&Page {
            parent: parent.map(String::from),
            page_title: page_title.into(),
            menu_title: menu_title.into(),
            capability: capability.into(),
            slug: slug.into(),
            callback,
            icon: icon.into(),
            position,
        })
    }

    /// WordPress's pages under a core menu, each `add_submenu_page()` of
    /// that menu's file.
    macro_rules! under {
        ($($name:ident => $parent:literal),* $(,)?) => {
            $(
                #[doc = concat!("`", stringify!($name), "()`: a page under `", $parent, "`.")]
                pub fn $name(
                    page_title: &str,
                    menu_title: &str,
                    capability: &str,
                    menu_slug: &str,
                    callback: impl Into<u32>,
                ) -> Result<(), SdkError> {
                    let titles = (page_title, menu_title);
                    add(Some($parent), titles, capability, menu_slug, callback.into(), "", None)
                }
            )*
        };
    }

    under! {
        add_dashboard_page => "index.php",
        add_posts_page => "edit.php",
        add_media_page => "upload.php",
        add_links_page => "link-manager.php",
        add_pages_page => "edit.php?post_type=page",
        add_comments_page => "edit-comments.php",
        add_theme_page => "themes.php",
        add_plugins_page => "plugins.php",
        add_management_page => "tools.php",
        add_options_page => "options-general.php",
    }

    /// `register_setting( $option_group, $option_name, $args )` for an
    /// option the manifest grants: `args` as JSON (`type`, `label`,
    /// `description`), `sanitize` its `sanitize_callback`, a filter on
    /// `sanitize_option_{$option_name}` with one argument.
    pub fn register_setting(
        option_group: &str,
        option_name: &str,
        args: &str,
        sanitize: Option<u32>,
    ) -> Result<(), SdkError> {
        wit::register_setting(option_group, option_name, args, sanitize)
    }

    /// `add_settings_section( $id, $title, $callback, $page )`: the
    /// callback gets the section's `id` and `title` as JSON.
    pub fn add_settings_section(
        id: &str,
        title: &str,
        callback: Option<u32>,
        page: &str,
    ) -> Result<(), SdkError> {
        wit::add_section(id, title, callback, page)
    }

    /// `add_settings_field( $id, $title, $callback, $page, $section, $args )`:
    /// `args` as JSON, which the callback gets.
    pub fn add_settings_field(
        id: &str,
        title: &str,
        callback: impl Into<u32>,
        page: &str,
        section: &str,
        args: &str,
    ) -> Result<(), SdkError> {
        wit::add_field(id, title, callback.into(), page, section, args)
    }

    /// `wp_add_dashboard_widget( $widget_id, $widget_name, $callback, null,
    /// null, $context, $priority )` (SDK 0.9), registered in `init`: a widget
    /// on the Dashboard of the users who hold `capability`, `widget_id` one
    /// of the manifest's `[admin] dashboard_widgets`. `context` is `normal`,
    /// `side`, `column3` or `column4` and `priority` `high`, `core`,
    /// `default` or `low`, either empty for core's default. The callback
    /// answers the markup the widget prints.
    pub fn add_dashboard_widget(
        widget_id: &str,
        widget_name: &str,
        callback: impl Into<u32>,
        capability: &str,
        (context, priority): (&str, &str),
    ) -> Result<(), SdkError> {
        wit::add_dashboard_widget(
            widget_id,
            widget_name,
            callback.into(),
            capability,
            context,
            priority,
        )
    }

    /// `add_meta_box( $id, $title, $callback, $screen, $context, $priority )`
    /// (SDK 0.10): a box in the editor of each post type in `screens`, each
    /// one of the manifest's `[admin] meta_boxes`. Added in `init`, or in the
    /// callback of `add_meta_boxes`, `add_meta_boxes_{$post_type}`,
    /// `do_meta_boxes` or `dbx_post_advanced`, which the host fires as the
    /// editor's page is made. `context` is `normal`,
    /// `side` or `advanced` and `priority` `high`, `core`, `default` or `low`,
    /// each empty for core's default. The callback gets the post's ID and
    /// the box's ID and answers the markup the box prints, fields included,
    /// which the editor posts back to the extension's `save_post` callbacks.
    pub fn add_meta_box(
        id: &str,
        title: &str,
        callback: impl Into<u32>,
        screens: &[String],
        (context, priority): (&str, &str),
    ) -> Result<(), SdkError> {
        wit::add_meta_box(id, title, callback.into(), screens, context, priority)
    }

    /// `remove_meta_box( $id, $screen, $context )` (SDK 0.10) of a box the
    /// extension added.
    pub fn remove_meta_box(id: &str, screens: &[String], context: &str) -> Result<(), SdkError> {
        wit::remove_meta_box(id, screens, context)
    }

    /// `get_current_screen()` (SDK 0.10): `id`, `base`, `action` (`add` on a
    /// screen that adds), `post_type`, `taxonomy` and `is_block_editor`, text
    /// empty where the screen has none. None before `load-{$pagenow}`, as on
    /// `admin_init`, and outside hs-admin's screens.
    pub fn get_current_screen() -> Option<Screen> {
        crate::sys::current_screen::get()
    }

    /// `$screen->add_help_tab( array( 'id' => $id, 'title' => $title,
    /// 'content' => $content, 'priority' => $priority ) )` (SDK 0.10), in the
    /// `load-{$page_hook}` action of one of the extension's own pages: `title`
    /// is text and `content` markup. PHP's default priority is 10.
    pub fn add_help_tab(
        id: &str,
        title: &str,
        content: &str,
        priority: i32,
    ) -> Result<(), SdkError> {
        wit::add_help_tab(id, title, content, priority)
    }

    /// `$screen->set_help_sidebar( $content )` (SDK 0.10), in the same action.
    pub fn set_help_sidebar(content: &str) -> Result<(), SdkError> {
        wit::set_help_sidebar(content)
    }

    /// `$wp_admin_bar->add_node( array( 'id' => $id, 'parent' => $parent,
    /// 'title' => $title, 'href' => $href ) )` as an `admin_bar_menu` callback
    /// of `priority` adds it (SDK 0.9), registered in `init`: an item for
    /// the users who hold `capability` (empty for any) on `screens`, `front`,
    /// `admin` or `both`, `id` one of the manifest's `[admin] bar_nodes`.
    pub fn add_admin_bar_node(
        (id, parent): (&str, &str),
        (title, href): (&str, &str),
        capability: &str,
        (screens, priority): (&str, i32),
    ) -> Result<(), SdkError> {
        wit::add_bar_node(id, parent, title, href, capability, screens, priority)
    }

    /// The `meta` `class` of an item [`add_admin_bar_node`] added (SDK 0.10),
    /// in `init`.
    pub fn set_admin_bar_node_class(id: &str, class: &str) -> Result<(), SdkError> {
        wit::set_bar_node_class(id, class)
    }

    /// `settings_fields( $option_group )`: the hidden fields its form sends.
    pub fn settings_fields(option_group: &str) -> Result<Vec<u8>, SdkError> {
        wit::settings_fields(option_group)
    }

    /// `wp_die( $message, $title, array( 'response' => $status ) )` in a
    /// `load-{$page_hook}` action of one of its pages (SDK 0.8) or on
    /// `admin_init`: core's error page, `message` markup, `title` core's
    /// when empty, and in an Ajax request `message` alone. In the
    /// `pre_comment_on_post` action (SDK 0.10) it refuses the comment, with a
    /// status from 400 to 599, `title` and the back link being core's.
    pub fn wp_die(message: &str, title: &str, status: u16) -> Result<(), SdkError> {
        wit::wp_die(message, title, status)
    }

    /// `add_settings_error( $setting, $code, $message, $type )` (SDK 0.9):
    /// `setting` an option the manifest grants or a settings group it
    /// registered, `kind` `error`, `success`, `warning` or `info`.
    pub fn add_settings_error(
        setting: &str,
        code: &str,
        message: &str,
        kind: &str,
    ) -> Result<(), SdkError> {
        wit::add_settings_error(setting, code, message, kind)
    }

    /// `get_settings_errors( $setting )` (SDK 0.9) of this request, the
    /// setting, code, message and type of each. Pass `""` for all entries,
    /// including the notice on return from saving this plugin's group.
    pub fn get_settings_errors(setting: &str) -> Vec<(String, String, String, String)> {
        wit::get_settings_errors(setting)
    }

    /// `settings_errors( $setting )` (SDK 0.9): the notices core prints for
    /// what `get_settings_errors` gives. Only pages under `options-general.php`
    /// print the saved notices automatically. Elsewhere print the bytes
    /// from `settings_errors("")` where the notices belong.
    pub fn settings_errors(setting: &str) -> Vec<u8> {
        wit::settings_errors(setting)
    }

    /// `wp_enqueue_media( array( 'post' => $post ) )` (SDK 0.9) in an
    /// `admin_enqueue_scripts` or `load-{$page_hook}` callback on one of its
    /// pages, or in what prints a part of that page: the media modal for
    /// the page's own scripts, once a request.
    /// A post the user may not edit is left out of its settings.
    pub fn enqueue_media(post: Option<u64>) -> Result<(), SdkError> {
        wit::enqueue_media(post)
    }

    /// `wp_safe_redirect( $location, $status )` and `exit` in a
    /// page's `load-{$page_hook}`, `wp_ajax_*` or `wp_ajax_nopriv_*` action.
    /// Ajax retains its own headers. A target outside the site and its
    /// approved redirect hosts falls back to `admin_url()`. On `admin_init`
    /// only the site itself is allowed. The Plugins, Themes and Permissions
    /// screens ignore that action's redirect for users who manage them.
    pub fn wp_safe_redirect(location: &str, status: u16) -> Result<(), SdkError> {
        crate::sys::rewrite::redirect(location, status, "WordPress")
    }

    /// `do_settings_sections( $page )`: the host's markup, the plugin's
    /// own section and field callbacks run here and what they answer
    /// printed where PHP calls them.
    pub fn do_settings_sections<P: Plugin>(page: &str) -> Vec<u8> {
        let mut printed = Vec::new();
        for piece in wit::sections(page) {
            match piece {
                Piece::Markup(markup) => printed.extend(markup),
                Piece::Call((callback, arg)) => {
                    if let Ok(Value::Text(text)) = P::invoke(callback, vec![Value::Json(arg)]) {
                        printed.extend(text.into_bytes());
                    }
                }
            }
        }
        printed
    }
}

/// The image sizes a plugin adds in `init`.
pub mod image_sizes {
    use super::SdkError;
    use crate::Value;
    use crate::sys::image_sizes as wit;

    /// `add_image_size( $name, $width, $height, $crop )`, a name the
    /// manifest's `[capabilities] image_sizes` lists; `crop` is a boolean or
    /// the list of two positions.
    pub fn add(name: &str, width: u32, height: u32, crop: &Value) -> Result<(), SdkError> {
        wit::add(name, width, height, &crop.__to_wit())
    }
}

/// The block templates a plugin registers in `init` (0.9), which a block
/// theme serves where its template hierarchy names their slug and neither
/// the theme nor the site's saved templates have it.
pub mod block_templates {
    use super::SdkError;
    use crate::sys::block_templates as wit;
    pub use crate::sys::block_templates::{PartArgs, TemplateArgs};

    /// `register_block_template( $template_name, $args )`: the name is
    /// `namespace//slug`, the namespace the extension's id or the folder of
    /// the plugin it stands in for, the slug one the manifest's
    /// `[capabilities] block_templates` lists.
    pub fn register(name: &str, args: &TemplateArgs) -> Result<(), SdkError> {
        wit::register(name, args)
    }

    /// `unregister_block_template( $template_name )`.
    pub fn unregister(name: &str) -> Result<(), SdkError> {
        wit::unregister(name)
    }

    /// A template part of `namespace//slug`, which a `core/template-part`
    /// block of the theme `namespace/namespace` and that slug shows, after
    /// the site's saved part of it. WordPress has no call for it: a store
    /// plugin adds its parts through the `get_block_templates` and
    /// `pre_get_block_file_template` filters. The manifest lists the slug
    /// under `[capabilities] block_template_parts`.
    pub fn register_part(name: &str, args: &PartArgs) -> Result<(), SdkError> {
        wit::register_part(name, args)
    }
}

/// Front end URLs the WordPress way: rewrite rules and query
/// vars added in `init`, the request answered from a callback on
/// `parse_request` or `template_redirect`.
pub mod rewrite {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::rewrite as wit;

    /// `add_rewrite_rule( $regex, $query, $after )`, `top` for `'top'`:
    /// `$query` is `index.php?` and query vars, `$matches[n]` a group.
    pub fn add_rule(regex: &str, query: &str, top: bool) -> Result<(), SdkError> {
        wit::add_rule(regex, query, top)
    }

    /// `$wp->add_query_var( $name )`, what a `query_vars` filter adds.
    pub fn add_query_var(name: &str) -> Result<(), SdkError> {
        wit::add_query_var(name)
    }

    /// `EP_NONE`: no place.
    pub const EP_NONE: u32 = 0;
    /// `EP_PERMALINK`: a post's permalink.
    pub const EP_PERMALINK: u32 = 1;
    /// `EP_ATTACHMENT`: an attachment's link.
    pub const EP_ATTACHMENT: u32 = 2;
    /// `EP_DATE`: date archives.
    pub const EP_DATE: u32 = 4;
    /// `EP_YEAR`: year archives.
    pub const EP_YEAR: u32 = 8;
    /// `EP_MONTH`: month archives.
    pub const EP_MONTH: u32 = 16;
    /// `EP_DAY`: day archives.
    pub const EP_DAY: u32 = 32;
    /// `EP_ROOT`: the site's root.
    pub const EP_ROOT: u32 = 64;
    /// `EP_COMMENTS`: the comments feed.
    pub const EP_COMMENTS: u32 = 128;
    /// `EP_SEARCH`: searches.
    pub const EP_SEARCH: u32 = 256;
    /// `EP_CATEGORIES`: category archives.
    pub const EP_CATEGORIES: u32 = 512;
    /// `EP_TAGS`: tag archives.
    pub const EP_TAGS: u32 = 1024;
    /// `EP_AUTHORS`: author archives.
    pub const EP_AUTHORS: u32 = 2048;
    /// `EP_PAGES`: pages.
    pub const EP_PAGES: u32 = 4096;
    /// `EP_ALL_ARCHIVES`: every archive, the date, year, month, day,
    /// category, tag and author bits.
    pub const EP_ALL_ARCHIVES: u32 = 3644;
    /// `EP_ALL`: every place, the 13 bits.
    pub const EP_ALL: u32 = 8191;

    /// `add_rewrite_endpoint( $name, $places, $query_var )` (SDK 0.9):
    /// `places` the `EP_*` bits, `query_var` `None` for `false` and the
    /// name for PHP's default.
    pub fn add_endpoint(name: &str, places: u32, query_var: Option<&str>) -> Result<(), SdkError> {
        wit::add_endpoint(name, places, query_var)
    }

    /// `add_rewrite_tag( $tag, $regex, $query )` (SDK 0.9): an empty
    /// `query` adds the tag's name as a query var.
    pub fn add_tag(tag: &str, regex: &str, query: &str) -> Result<(), SdkError> {
        wit::add_tag(tag, regex, query)
    }

    /// `get_query_var( $name )`: none when it is not set.
    pub fn query_var(name: &str) -> Option<String> {
        wit::query_var(name)
    }

    /// `respond`'s status for no `status_header()` call (SDK 0.9): the
    /// page's own, 404 on a page `handle_404()` found missing and 200
    /// otherwise, as PHP's `exit` leaves it. A deliberate 200 stays 200.
    pub const PAGE_STATUS: u16 = 0;

    /// `status_header( $status )`, each `header()`, the body echoed and
    /// `exit`: the request's answer, sent once the callback returns. A
    /// status of [`PAGE_STATUS`] sets none (SDK 0.9; earlier SDKs refuse it).
    pub fn respond(status: u16, headers: &[(&str, &str)], body: &[u8]) -> Result<(), SdkError> {
        let headers: Vec<(String, String)> = headers
            .iter()
            .map(|(name, value)| (String::from(*name), String::from(*value)))
            .collect();
        wit::respond(status, &headers, body)
    }

    /// HyScribe's own answer to a request it does not handle: the `501`
    /// page "Not handled by HyScribe", as the host draws it, never cached.
    /// It is sent as [`respond`] sends an answer (on `parse_request`,
    /// `template_redirect` or an Ajax action) and ends the request, for a
    /// page or a script alike, where the host's own `501` is left as it is
    /// for a script or an answer with a type.
    pub fn not_handled() -> Result<(), SdkError> {
        let page = match crate::context::get("not_handled_page", &[])? {
            crate::Value::Text(page) => page,
            other => return Err(SdkError::Failed(alloc::format!("{other:?} is no page"))),
        };
        respond(
            501,
            &[
                ("Content-Type", "text/html; charset=UTF-8"),
                ("Expires", "Wed, 11 Jan 1984 05:00:00 GMT"),
                (
                    "Cache-Control",
                    "no-cache, must-revalidate, max-age=0, no-store, private",
                ),
            ],
            page.as_bytes(),
        )
    }

    /// `wp_safe_redirect( $location, $status, $x_redirect_by )` and `exit`,
    /// on `parse_request` and `template_redirect`, and (SDK 0.9) on
    /// `wp_loaded` and `wp`, where a form handler redirects, in an Ajax
    /// action and on `admin_init`, there to the own site only.
    pub fn redirect(location: &str, status: u16, x_redirect_by: &str) -> Result<(), SdkError> {
        wit::redirect(location, status, x_redirect_by)
    }

    /// Whether [`redirect`] sends a visitor off the site to `url` (SDK
    /// 0.10): `https://` with a host of the manifest's `[http]
    /// redirect_hosts`, or one the site's owner approved for a manifest
    /// that sets `redirect_dynamic`. False for the site's own URLs, which
    /// need no approval.
    pub fn redirect_approved(url: &str) -> bool {
        wit::redirect_approved(url)
    }

    /// `$wp_query->set_404()` and `status_header( 404 )`, on
    /// `template_redirect`: the 404 page is sent.
    pub fn set_404() -> Result<(), SdkError> {
        wit::set_not_found()
    }
}

/// A file of the uploads folder sent as the request's answer (SDK 0.9), and
/// the files an extension keeps in a folder of its own: its exports, the
/// CSV an import reads in pieces and its logs.
pub mod files {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::files as wit;

    /// The file `path` of the uploads folder, below a folder the manifest's
    /// `[capabilities] serve_folders` names, sent as WooCommerce's download
    /// handler sends it: saved as `filename`, typed `content_type` or by its
    /// extension, shown in the browser when `inline`. The host streams it,
    /// answers a `Range` request and ends the request, on `parse_request`
    /// and `template_redirect`, and in the `load-{$page_hook}` action of one
    /// of the extension's admin pages once a nonce passed in the request,
    /// where it is always saved, never shown.
    pub fn serve(
        path: &str,
        filename: &str,
        content_type: Option<&str>,
        inline: bool,
    ) -> Result<(), SdkError> {
        wit::serve(path, filename, content_type, inline)
    }

    /// The files of a folder the manifest's `[uploads] folders` names, or of
    /// a sub folder of it (`folder/sub`), each with its size and
    /// modification time, by name. A kept file is `folder/name` or
    /// `folder/sub/name`.
    pub fn list(folder: &str) -> Result<Vec<(String, u64, u64)>, SdkError> {
        wit::list(folder)
    }

    /// Up to `limit` bytes (at most 1 MiB) of the file `path`, kept in such
    /// a folder, from `offset`; none past its end.
    pub fn read(path: &str, offset: u64, limit: u32) -> Result<Vec<u8>, SdkError> {
        wit::read(path, offset, limit)
    }

    /// `bytes` (at most 4 MiB) added to the file `path`, made where
    /// missing, or the file started over with `restart`: its size after.
    pub fn append(path: &str, bytes: &[u8], restart: bool) -> Result<u64, SdkError> {
        wit::append(path, bytes, restart)
    }

    /// `move_uploaded_file()` of a file of `$_FILES` that arrived in this
    /// admin page request, kept as `path` where none is: its size.
    pub fn keep_upload(tmp_name: &str, path: &str) -> Result<u64, SdkError> {
        wit::keep_upload(tmp_name, path)
    }

    /// Deletes the kept file `path`: whether one was deleted.
    pub fn remove(path: &str) -> Result<bool, SdkError> {
        wit::remove(path)
    }
}

/// What an extension reads of the page a request renders (SDK 0.6), as a
/// theme's templates read it: the conditional tags and the values that
/// name the request, by WordPress's names. They answer on a front end page
/// view, on `template_redirect` before it, in a REST request and in Ajax, as
/// PHP's main query answers there; elsewhere the host answers `SdkError::Failed`.
pub mod context {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::{SdkError, to_wit};
    use crate::Value;
    use crate::sys::context as wit;

    /// A conditional tag by name: `is( "is_404", &[] )` is `is_404()`.
    pub fn is(name: &str, args: &[Value]) -> Result<bool, SdkError> {
        wit::conditional(name, &to_wit(args))
    }

    /// A value or function by name, with its arguments.
    pub fn get(name: &str, args: &[Value]) -> Result<Value, SdkError> {
        wit::get(name, &to_wit(args)).map(Value::__from_wit)
    }

    /// The conditional tags that take no argument here.
    macro_rules! conditionals {
        ($($name:ident),* $(,)?) => {
            $(
                #[doc = concat!("`", stringify!($name), "()`.")]
                pub fn $name() -> Result<bool, SdkError> {
                    is(stringify!($name), &[])
                }
            )*
        };
    }

    conditionals! {
        is_front_page, is_home, is_single, is_page, is_archive, is_category, is_tag,
        is_author, is_search, is_404, is_paged, is_rtl, in_the_loop, is_feed, is_comment_feed, is_ssl,
        is_attachment, is_date, is_day, is_month, is_year, is_time, is_embed, is_preview,
        is_privacy_policy, is_tax, is_page_template, is_admin, is_blog_admin, is_network_admin,
        is_multisite, wp_doing_ajax, wp_doing_cron, is_user_logged_in, is_admin_bar_showing,
        is_robots, is_favicon, is_trackback,
    }

    /// `current_theme_supports( $feature, ...$args )`.
    pub fn current_theme_supports(feature: &str, args: &[&str]) -> Result<bool, SdkError> {
        let args: Vec<Value> = [feature]
            .iter()
            .chain(args)
            .map(|arg| Value::from(*arg))
            .collect();
        is("current_theme_supports", &args)
    }

    /// `is_singular( $post_types )`: of any type when `post_types` is empty.
    pub fn is_singular(post_types: &[&str]) -> Result<bool, SdkError> {
        let listed: Vec<String> = post_types.iter().map(|t| crate::json::string(t)).collect();
        let args = match listed.is_empty() {
            true => Vec::new(),
            false => Vec::from([Value::Json(alloc::format!("[{}]", listed.join(",")))]),
        };
        is("is_singular", &args)
    }

    /// The text `name` answers.
    fn text(name: &str, args: &[Value]) -> Result<String, SdkError> {
        crate::format::text(get(name, args))
    }

    /// `post_password_required( $post )` (SDK 0.10): whether the visitor has
    /// yet to enter the password of `post`, or of the global post.
    pub fn post_password_required(post: Option<u64>) -> Result<bool, SdkError> {
        let id = |id| Value::Int(i64::try_from(id).unwrap_or(i64::MAX));
        let args: Vec<Value> = post.map(id).into_iter().collect();
        is("post_password_required", &args)
    }

    /// `safecss_filter_attr( $css )` (SDK 0.10).
    pub fn safecss_filter_attr(css: &str) -> Result<String, SdkError> {
        text("safecss_filter_attr", &[Value::from(css)])
    }

    /// `wp_get_typography_font_size_value( $preset, $settings )` (SDK 0.10),
    /// both JSON: `Value::Null` for a preset without a size.
    pub fn wp_get_typography_font_size_value(
        preset: &str,
        settings: Option<&str>,
    ) -> Result<Value, SdkError> {
        let args: Vec<Value> = [Some(preset), settings]
            .into_iter()
            .flatten()
            .map(|json| Value::Json(json.into()))
            .collect();
        get("wp_get_typography_font_size_value", &args)
    }

    /// `get_queried_object_id()`.
    pub fn get_queried_object_id() -> Result<u64, SdkError> {
        let id = get("get_queried_object_id", &[])?;
        Ok(id.int().and_then(|id| u64::try_from(id).ok()).unwrap_or(0))
    }

    /// `get_queried_object()`'s identifying fields as JSON: `ID` and
    /// `post_type` of a post, `term_id` and `taxonomy` of a term, `ID` of
    /// a user; `Value::Null` for none.
    pub fn get_queried_object() -> Result<Value, SdkError> {
        get("get_queried_object", &[])
    }

    /// `$content_width` as the active theme set it with
    /// `theme::set_content_width`: none
    /// where it set none.
    pub fn content_width() -> Result<Option<u32>, SdkError> {
        let width = get("content_width", &[]);
        width.map(|width| width.int().and_then(|width| u32::try_from(width).ok()))
    }

    /// `get_registered_nav_menus()`: the theme's menu locations and their
    /// descriptions, as a JSON object.
    pub fn get_registered_nav_menus() -> Result<Value, SdkError> {
        get("get_registered_nav_menus", &[])
    }

    /// `get_the_ID()`: none for `false`, with no post.
    pub fn get_the_id() -> Result<Option<u64>, SdkError> {
        let id = get("get_the_ID", &[])?;
        Ok(id.int().and_then(|id| u64::try_from(id).ok()))
    }

    /// `wp_unslash( $_SERVER['REQUEST_URI'] )`: the path and query as
    /// requested.
    pub fn request_uri() -> Result<String, SdkError> {
        text("REQUEST_URI", &[])
    }

    /// `home_url( $path )`.
    pub fn home_url(path: &str) -> Result<String, SdkError> {
        text("home_url", &[Value::from(path)])
    }

    /// `get_rest_url( null, $path )`.
    pub fn get_rest_url(path: &str) -> Result<String, SdkError> {
        text("get_rest_url", &[Value::Null, Value::from(path)])
    }

    /// `get_locale()`.
    pub fn get_locale() -> Result<String, SdkError> {
        text("get_locale", &[])
    }

    /// `determine_locale()`.
    pub fn determine_locale() -> Result<String, SdkError> {
        text("determine_locale", &[])
    }

    /// `switch_to_locale( $locale )`: false for the locale in use and for a
    /// language that is not installed.
    pub fn switch_to_locale(locale: &str) -> Result<bool, SdkError> {
        Ok(get("switch_to_locale", &[Value::from(locale)])? == Value::Bool(true))
    }

    /// `restore_previous_locale()`: the locale gone back to, none for
    /// `false`, when no locale was switched to.
    pub fn restore_previous_locale() -> Result<Option<String>, SdkError> {
        match get("restore_previous_locale", &[])? {
            Value::Text(locale) => Ok(Some(locale)),
            _ => Ok(None),
        }
    }
}

/// `wp_insert_post()` of the extension's own post types (SDK 0.6), and their
/// updates, trash and deletes.
pub mod posts {
    use super::SdkError;
    use crate::sys::post_writes as writes;
    use crate::sys::posts as wit;

    /// `wp_insert_post( $postarr )` of a new post of a type the plugin
    /// registered and its manifest grants, `$postarr` as JSON and slashed,
    /// as PHP takes it: the post's ID. Also one of a type named in
    /// `[capabilities] other_posts`, as far as the person using the plugin
    /// could create it.
    pub fn insert(postarr: &str) -> Result<u64, SdkError> {
        wit::insert(postarr)
    }

    /// `wp_update_post( $postarr )` of a post of a type the plugin
    /// registered, `$postarr` as JSON and slashed with its `ID`: the post's
    /// ID, 0 for no such post. This and the calls below also take a post of
    /// a type named in `[capabilities] change_posts` (SDK 0.10) for the
    /// person using the plugin; one they may not edit answers as no post.
    pub fn update(postarr: &str) -> Result<u64, SdkError> {
        writes::update(postarr)
    }

    /// `wp_trash_post( $id )`: false for no such post or one in the trash.
    pub fn trash(id: u64) -> Result<bool, SdkError> {
        writes::trash(id)
    }

    /// `wp_untrash_post( $id )`, to a draft: false for a post not in the trash.
    pub fn untrash(id: u64) -> Result<bool, SdkError> {
        writes::untrash(id)
    }

    /// `wp_delete_post( $id, $force_delete )`.
    pub fn delete(id: u64, force: bool) -> Result<bool, SdkError> {
        writes::delete(id, force)
    }
}

/// `get_user_option()` and `update_user_option()` of the current user, for
/// option names the manifest grants.
pub mod user_options {
    use super::SdkError;
    use crate::Value;
    use crate::sys::user_options as wit;

    /// `get_user_option( $option )`: the site's own, else the global one;
    /// none where PHP answers `false`.
    pub fn get(name: &str) -> Result<Option<Value>, SdkError> {
        wit::get(name).map(|value| value.map(Value::__from_wit))
    }

    /// `update_user_option( get_current_user_id(), $option, $value, $global )`.
    pub fn update(name: &str, value: &Value, global: bool) -> Result<bool, SdkError> {
        wit::update(name, &value.__to_wit(), global)
    }
}

/// The date functions in the site's time zone and locale; `current_time()`
/// is in [`clock`].
pub mod dates {
    use alloc::string::String;

    use super::SdkError;
    use crate::Value;
    use crate::sys::dates as wit;

    /// `wp_date( $format, $timestamp )`, now when none.
    pub fn wp_date(format: &str, timestamp: Option<i64>) -> Result<String, SdkError> {
        wit::wp_date(format, timestamp)
    }

    /// `date_i18n( $format, $timestamp_with_offset, $gmt )`: a number for `U`.
    pub fn date_i18n(format: &str, timestamp: Option<i64>, gmt: bool) -> Result<Value, SdkError> {
        wit::date_i18n(format, timestamp, gmt).map(Value::__from_wit)
    }

    /// `get_date_from_gmt( $date_string, $format )`.
    pub fn get_date_from_gmt(date: &str, format: &str) -> Result<String, SdkError> {
        wit::date_from_gmt(date, format)
    }

    /// `get_gmt_from_date( $date_string, $format )`.
    pub fn get_gmt_from_date(date: &str, format: &str) -> Result<String, SdkError> {
        wit::gmt_from_date(date, format)
    }

    /// `mysql2date( $format, $date, $translate )`: none for `false`, a
    /// number for `G` and `U`.
    pub fn mysql2date(
        format: &str,
        date: &str,
        translate: bool,
    ) -> Result<Option<Value>, SdkError> {
        wit::mysql2date(format, date, translate).map(|date| date.map(Value::__from_wit))
    }
}

/// `time()` and `current_time()` (SDK 0.6).
pub mod clock {
    use super::SdkError;
    use crate::Value;
    use crate::sys::clock as wit;

    /// `time()`.
    pub fn time() -> Result<i64, SdkError> {
        wit::time()
    }

    /// `current_time( $type, $gmt )`: `mysql`, `timestamp`, `U` or a
    /// `date()` format.
    pub fn current_time(kind: &str, gmt: bool) -> Result<Value, SdkError> {
        wit::current_time(kind, gmt).map(Value::__from_wit)
    }
}

/// A post's content through the `the_content` filters.
pub mod post_content {
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::post_content as wit;

    /// `apply_filters( 'the_content', $post->post_content )` with post `id`
    /// the global post, as a visitor sees it: core's callbacks and other
    /// plugins', never the caller's own. None for no post; `Denied` for a
    /// post of a type the manifest does not grant or one a visitor does not
    /// see; `Invalid` while another call renders.
    pub fn the_content(id: u64) -> Result<Option<Vec<u8>>, SdkError> {
        wit::the_content(id)
    }
}

/// Attachments as a visitor sees them: of a published post, or none.
pub mod attachments {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::json;
    use crate::sys::attachments as wit;

    /// `wp_get_attachment_image_src()`'s answer: the URL, the width and
    /// height, and whether a stored size stands in for the original.
    pub type ImageSrc = (String, u32, u32, bool);

    /// An image's `$size`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Size<'a> {
        /// A registered size's name, such as `thumbnail` or `large`.
        Named(&'a str),
        /// A width and a height, the best stored size for them.
        Sides(u32, u32),
    }

    impl Size<'_> {
        fn wire(self) -> crate::sys::types::Value {
            match self {
                Size::Named(name) => Value::Text(name.into()),
                Size::Sides(width, height) => Value::Json(format!("[{width},{height}]")),
            }
            .__to_wit()
        }
    }

    /// `attachment_url_to_postid( $url )`: 0 for none.
    pub fn url_to_postid(url: &str) -> Result<u64, SdkError> {
        wit::url_to_postid(url)
    }

    /// `wp_get_attachment_url( $id )`: none where PHP answers `false`.
    pub fn url(id: u64) -> Result<Option<String>, SdkError> {
        wit::url(id)
    }

    /// `wp_get_attachment_image_src( $id, $size )`: none for `false`.
    pub fn image_src(id: u64, size: Size<'_>) -> Result<Option<ImageSrc>, SdkError> {
        wit::image_src(id, &size.wire())
    }

    /// `wp_get_attachment_metadata( $id )` as JSON: none for `false`.
    pub fn metadata(id: u64) -> Result<Option<String>, SdkError> {
        wit::metadata(id)
    }

    /// `get_post_thumbnail_id( $post )`: 0 for none.
    pub fn thumbnail_id(post: u64) -> Result<u64, SdkError> {
        wit::thumbnail_id(post)
    }

    /// `wp_get_attachment_image( $id, $size, false, $attr )`: `attr` the
    /// attributes it adds or overrides, but `width`, `height` and
    /// `decoding`; empty for no image.
    pub fn image(id: u64, size: Size<'_>, attr: &[(&str, &str)]) -> Result<String, SdkError> {
        let values: Vec<String> = attr.iter().map(|(_, value)| json::string(value)).collect();
        let entries: Vec<(&str, &str)> = attr
            .iter()
            .zip(&values)
            .map(|((name, _), value)| (*name, value.as_str()))
            .collect();
        wit::image(id, &size.wire(), &json::object(&entries))
    }
}

/// The active classic theme's widget areas.
pub mod widgets {
    use alloc::format;
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::sys::widgets as wit;

    /// `dynamic_sidebar( $index )` on the page being rendered, a sidebar's
    /// ID or name, or its number: what PHP prints, empty for none.
    pub fn dynamic_sidebar(index: &Value) -> Result<Vec<u8>, SdkError> {
        wit::dynamic_sidebar(&index.__to_wit())
    }

    /// `$wp_registered_sidebars` as JSON: each sidebar by its ID, with its
    /// name, ID, class and wrappers; `[]` for none.
    pub fn registered_sidebars() -> Result<String, SdkError> {
        wit::registered_sidebars()
    }

    /// `register_widget( $class )` of a `WP_Widget` subclass, in `init`: its
    /// `id_base` (one of the manifest's `[widgets] registers`), name,
    /// `classname` and description, and the callback that prints
    /// `widget( $args, $instance )`. It is handed `$args` (`before_widget`
    /// with the widget's ID and class filled in, `after_widget`,
    /// `before_title`, `after_title`, `widget_id` and `widget_name`) and the
    /// stored instance as arrays, and answers the text the widget prints.
    pub fn register(
        id_base: &str,
        name: &str,
        class_name: &str,
        description: &str,
        render: impl Into<u32>,
    ) -> Result<(), SdkError> {
        wit::register(id_base, name, class_name, description, render.into())
    }

    /// The `form( $instance )` and `update( $new_instance, $old_instance )`
    /// of a widget [`register`]ed before, in `init`, for the Widgets screen.
    /// `form` is handed the instance's number as text (`__i__` for a widget
    /// to add) and the instance as an array, and answers the text the form
    /// prints; `update` the instance sent and the one stored, and answers
    /// the instance to keep, or `false` to keep the old one.
    pub fn register_form(
        id_base: &str,
        form: impl Into<u32>,
        update: impl Into<u32>,
    ) -> Result<(), SdkError> {
        wit::register_form(id_base, form.into(), update.into())
    }

    /// `$widget->get_field_id( $field_name )` of the instance `number`.
    pub fn field_id(id_base: &str, number: &str, field: &str) -> String {
        let field = field.replace("[]", "").replace('[', "-").replace(']', "");
        let field = field.trim_matches('-');
        format!("widget-{id_base}-{number}-{field}")
    }

    /// `$widget->get_field_name( $field_name )` of the instance `number`.
    pub fn field_name(id_base: &str, number: &str, field: &str) -> String {
        match field.split_once('[') {
            None => format!("widget-{id_base}[{number}][{field}]"),
            Some((name, rest)) => format!("widget-{id_base}[{number}][{name}][{rest}"),
        }
    }
}

/// A plugin's own page templates.
pub mod plugin_templates {
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::plugin_templates as wit;
    pub use crate::sys::plugin_templates::ThemePartKind;

    /// A template file of the package, which `template_include` may name
    /// for a request of the extension's own post types and taxonomies (the
    /// manifest's `[templates] own`), in `init`, and the callback that
    /// prints it.
    pub fn add(file: &str, render: impl Into<u32>) -> Result<(), SdkError> {
        wit::add(file, render.into())
    }

    /// `get_header( $name )` and `get_footer( $name )` as the active theme
    /// prints them, from a plugin's template (`[templates] theme_part`).
    pub fn theme_part(kind: ThemePartKind, name: Option<&str>) -> Result<Vec<u8>, SdkError> {
        wit::theme_part(kind, name)
    }

    /// `get_sidebar( $name )` as the active theme prints it (`[templates]
    /// theme_part`, SDK 0.10).
    pub fn get_sidebar(name: Option<&str>) -> Result<Vec<u8>, SdkError> {
        wit::get_sidebar(name)
    }
}

/// Random values from the host's CSPRNG and the machine's clock, served in
/// `init` too: a plugin never seeds randomness of its own.
pub mod random {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::random as wit;

    /// `random_bytes( $length )`: at most 65536 bytes.
    pub fn random_bytes(length: u32) -> Result<Vec<u8>, SdkError> {
        wit::random_bytes(length)
    }

    /// `wp_rand( $min, $max )`; `wp_rand()` is `wp_rand( 0, 4294967295 )`.
    pub fn wp_rand(min: i64, max: i64) -> Result<i64, SdkError> {
        wit::wp_rand(min, max)
    }

    /// `wp_generate_password( $length, $special_chars, $extra_special_chars )`,
    /// through other plugins' `random_password` callbacks: at most 65536.
    pub fn wp_generate_password(
        length: u32,
        special_chars: bool,
        extra_special_chars: bool,
    ) -> Result<String, SdkError> {
        wit::wp_generate_password(length, special_chars, extra_special_chars)
    }

    /// `wp_generate_uuid4()`.
    pub fn wp_generate_uuid4() -> Result<String, SdkError> {
        wit::wp_generate_uuid4()
    }

    /// `microtime( true )`: whole seconds and microseconds since the epoch,
    /// the machine's clock now, where `clock::time` is the request's.
    pub fn microtime() -> (i64, u32) {
        wit::microtime()
    }

    /// `hrtime( true )`: a monotonic clock's nanoseconds, in whole microseconds.
    pub fn hrtime() -> u64 {
        wit::hrtime()
    }
}

/// Files placed in the uploads folder, as `[uploads]` grants them.
pub mod uploads {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::sys::uploads as wit;

    /// `copy( <package>/public/<source>, <uploads>/<target> )` where no file
    /// is at the target yet: whether it was written.
    pub fn copy_file(source: &str, target: &str) -> Result<bool, SdkError> {
        wit::copy_file(source, target)
    }

    /// `wp_insert_attachment( $attachment, <uploads>/<file> )`, `$attachment`
    /// as JSON: its ID.
    pub fn insert_attachment(attachment: &str, file: &str) -> Result<u64, SdkError> {
        wit::insert_attachment(attachment, file)
    }

    /// `wp_update_attachment_metadata( $id, wp_generate_attachment_metadata(
    /// $id, <uploads>/<file> ) )`: the metadata.
    pub fn generate_attachment_metadata(id: u64, file: &str) -> Result<Value, SdkError> {
        wit::generate_attachment_metadata(id, file).map(Value::__from_wit)
    }

    /// `wp_mkdir_p( <uploads>/<folder> )` with its `index.html` and its
    /// `.htaccess` of `htaccess`, `deny from all` or `Options -Indexes`.
    pub fn protect_folder(folder: &str, htaccess: &str) -> Result<(), SdkError> {
        wit::protect_folder(folder, htaccess)
    }

    /// `wp_handle_upload()` of the file of this request that arrived as
    /// `tmp_name` (SDK 0.9), kept in `folder` of the uploads folder, one of
    /// `[uploads] folders` or below it, or the media library's year and
    /// month folder when empty: PHP's array as JSON (`file` within the
    /// uploads folder, `url`, `type`), or its `error` message. A file kept is
    /// moved, so a second call finds none. For the users or visitors `[uploads] handle` names. It is `wp_handle_upload()` with
    /// `test_form` off and checks no nonce: the extension verifies its own
    /// form's nonce before it calls, as the caller of PHP's function does. The
    /// `upload_mimes`, `wp_check_filetype_and_ext` and `wp_handle_upload`
    /// filters of other plugins apply (SDK 0.10), and a call needs the site to
    /// be writable.
    pub fn handle_upload(tmp_name: &str, folder: &str) -> Result<Result<String, String>, SdkError> {
        wit::handle_upload(tmp_name, folder)
    }

    /// `wp_handle_sideload()` of `bytes` as the file `name` (SDK 0.10, `[uploads]
    /// sideload`), kept in `folder`, one of `[uploads] folders` or below it,
    /// never empty: PHP's array as JSON (`file` within the uploads folder,
    /// `url`, `type`), or its `error` message. The bytes are kept as an
    /// upload is kept: `wp_handle_sideload_prefilter`, `UPLOAD_MAX_SIZE`, the
    /// real type against the name, no type that runs, a sanitized name made
    /// unique. It counts against the 10 files and 16 MiB a request keeps.
    pub fn sideload(
        folder: &str,
        name: &str,
        bytes: &[u8],
    ) -> Result<Result<String, String>, SdkError> {
        wit::sideload(folder, name, bytes)
    }

    /// `bytes` written as `path` (SDK 0.10, `[uploads] write`), a file right
    /// inside one of `[uploads] folders` of a type the manifest names (`css`,
    /// `js`, `json`, `txt`, `csv` or `map`), replacing the file there, for
    /// the web to read: whether it was written (a file with the same bytes
    /// is left alone). At most 4 MiB a file, 256 files and 32 MiB in all, and
    /// 16 MiB of a request. The files stay when the extension is deleted
    /// unless its `uninstall` deletes them with [`delete_file`].
    pub fn put_file(path: &str, bytes: &[u8]) -> Result<bool, SdkError> {
        wit::put_file(path, bytes)
    }

    /// The file `path` deleted (SDK 0.10): whether a plain file was there.
    pub fn delete_file(path: &str) -> Result<bool, SdkError> {
        wit::delete_file(path)
    }

    /// At most `limit` bytes from `offset` of the file being uploaded, in a
    /// callback of `wp_handle_upload` alone (SDK 0.10, `[uploads] contents`),
    /// as PHP reads its `file`: empty past the end. At most 1 MiB a call and
    /// 64 MiB of a request; the file itself stays the host's.
    pub fn read_handled(offset: u64, limit: u32) -> Result<Vec<u8>, SdkError> {
        wit::read_handled(offset, limit)
    }

    /// `media_handle_upload()` of that file attached to the post `post_id`,
    /// 0 for none (SDK 0.9): the attachment's ID, or the `WP_Error`'s message.
    /// The same applies as for `handle_upload`: verify the form's nonce
    /// first. The ID is answered whatever became of the sizes and metadata,
    /// and an extension's own `wp_handle_upload_prefilter` is not run for its
    /// own call. It is refused inside a transaction or an action, and in
    /// `wp_loaded` and `parse_request` on the front end, where the signed in
    /// user is not known yet.
    pub fn media_handle_upload(
        tmp_name: &str,
        post_id: u64,
    ) -> Result<Result<u64, String>, SdkError> {
        wit::media_handle_upload(tmp_name, post_id)
    }
}

/// `wp_get_image_editor()`, behind the manifest's `[capabilities] images`:
/// the host edits the picture and saves the result as a new file or a new
/// attachment.
///
/// ```no_run
/// # use hyscribe_sdk::{SdkError, images::Editor};
/// # fn run() -> Result<(), SdkError> {
/// let mut editor = Editor::of_attachment(12);
/// editor.resize(400, 300, &true.into()).rotate(90.0);
/// let id = editor.save_attachment(r#"{"post_title":"Turned"}"#, None)?;
/// # Ok(())
/// # }
/// ```
pub mod images {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::Value;
    use crate::sys::images as wit;
    use crate::sys::images::ImageCall;

    /// An editor of one picture: the calls made on it run in order, on the
    /// host, when it saves. The first that fails is the save's answer.
    #[derive(Clone, Debug)]
    pub struct Editor {
        source: Value,
        steps: Vec<(ImageCall, Vec<Value>)>,
    }

    impl Editor {
        /// `wp_get_image_editor( get_attached_file( $id ) )`.
        pub fn of_attachment(id: u64) -> Editor {
            Editor::new(Value::Int(id.cast_signed()))
        }

        /// `wp_get_image_editor( <uploads>/<file> )` of a file the
        /// manifest's `[uploads]` grants.
        pub fn of_file(file: &str) -> Editor {
            Editor::new(file.into())
        }

        fn new(source: Value) -> Editor {
            Editor {
                source,
                steps: Vec::new(),
            }
        }

        fn step(&mut self, call: ImageCall, args: Vec<Value>) -> &mut Editor {
            self.steps.push((call, args));
            self
        }

        /// `resize( $max_w, $max_h, $crop )`, 0 for `null`: `crop` is a
        /// boolean or the list of two positions.
        pub fn resize(&mut self, max_w: u32, max_h: u32, crop: &Value) -> &mut Editor {
            let sides = [max_w, max_h].map(|side| Value::Int(side.into()));
            let args = sides.into_iter().chain([crop.clone()]);
            self.step(ImageCall::Resize, args.collect())
        }

        /// `crop( $src_x, $src_y, $src_w, $src_h, $dst_w, $dst_h )`: `from`
        /// and `size` of the picture, scaled `to` a size, 0 for `null`.
        pub fn crop(&mut self, from: (i32, i32), size: (i32, i32), to: (u32, u32)) -> &mut Editor {
            let source = [from.0, from.1, size.0, size.1].map(i64::from);
            let args = source.into_iter().chain([to.0.into(), to.1.into()]);
            self.step(ImageCall::Crop, args.map(Value::Int).collect())
        }

        /// `rotate( $angle )`, degrees counter-clockwise.
        pub fn rotate(&mut self, angle: f64) -> &mut Editor {
            self.step(ImageCall::Rotate, [Value::Float(angle)].into())
        }

        /// `flip( $horz, $vert )`: upside down, and left to right.
        pub fn flip(&mut self, horz: bool, vert: bool) -> &mut Editor {
            let args = [horz, vert].map(Value::Bool);
            self.step(ImageCall::Flip, args.into())
        }

        /// `set_quality( $quality )`; a `resize` after it without a crop
        /// sets the default again, as in PHP.
        pub fn set_quality(&mut self, quality: i32) -> &mut Editor {
            let args = [Value::Int(quality.into())];
            self.step(ImageCall::SetQuality, args.into())
        }

        /// `maybe_exif_rotate()`.
        pub fn maybe_exif_rotate(&mut self) -> &mut Editor {
            self.step(ImageCall::MaybeExifRotate, Vec::new())
        }

        /// The steps as they cross.
        fn asked(&self) -> Vec<wit::ImageStep> {
            let args = |args: &[Value]| args.iter().map(Value::__to_wit).collect();
            let steps = self.steps.iter();
            steps.map(|(call, given)| (*call, args(given))).collect()
        }

        /// `save( <uploads>/<file> )` of a file the manifest's `[uploads]`
        /// grants, where none is yet: its array as JSON, or the code of
        /// PHP's `WP_Error`.
        pub fn save(&self, file: &str) -> Result<Result<String, String>, SdkError> {
            wit::save(&self.source.__to_wit(), &self.asked(), file)
        }

        /// The result saved in the uploads folder of the month and inserted
        /// as an attachment of `$attachment`, JSON of `post_title`,
        /// `post_content`, `post_excerpt` and `post_status`, with its sizes:
        /// its ID, or the code of PHP's `WP_Error`. The file is named `name`,
        /// or after the picture with its new size, and made unique.
        pub fn save_attachment(
            &self,
            attachment: &str,
            name: Option<&str>,
        ) -> Result<Result<u64, String>, SdkError> {
            wit::save_attachment(&self.source.__to_wit(), &self.asked(), attachment, name)
        }
    }
}

/// The `wp-config.php` constants the manifest's `[constants] read` names.
pub mod constants {
    use super::SdkError;
    use crate::Value;
    use crate::sys::constants as wit;

    /// `defined( $name ) ? constant( $name ) : null`: `true` and `false` as
    /// booleans, an integer as a number, else text; none when not defined.
    pub fn get(name: &str) -> Result<Option<Value>, SdkError> {
        wit::get(name).map(|value| value.map(Value::__from_wit))
    }
}

/// `wp_insert_comment()` and `wp_new_comment()` of a comment of a type the
/// manifest's `[comments] types` names (SDK 0.9), on a post that is there,
/// where a post insert is served. Each writes and fires `wp_insert_comment`
/// as PHP does, and `wp_new_comment()` `comment_post`.
pub mod comments {
    use alloc::string::String;

    use super::SdkError;
    use crate::Value;
    use crate::sys::comments as wit;

    /// `$clauses['where'] .= " AND {column} {compare} {value}"` (SDK 0.10) on
    /// `comments_clauses` and `comment_feed_where`: only comments that meet
    /// it are listed and counted. `column` is one of the comments' own, or
    /// `post_type`, `post_status`, `post_author`, `post_parent`, `post_date`
    /// or `post_date_gmt` of the post commented on; `compare` as
    /// [`super::main_query::add_where`] takes it.
    pub fn add_where(column: &str, compare: &str, value: &Value) -> Result<(), SdkError> {
        wit::add_where(column, compare, &value.__to_wit())
    }

    /// `wp_insert_comment( $commentdata )`, `$commentdata` as JSON and
    /// slashed, as PHP takes it (`comment_post_ID`, `comment_author`,
    /// `comment_author_email`, `comment_author_url`, `comment_author_IP`,
    /// `comment_agent`, `comment_content`, `comment_type`, `comment_parent`,
    /// `user_id`, `comment_karma`, `comment_date`, `comment_date_gmt` and
    /// `comment_approved`): the comment's ID.
    pub fn insert(commentdata: &str) -> Result<u64, SdkError> {
        wit::insert(commentdata)
    }

    /// `wp_new_comment( $commentdata, true )`, the same data but for
    /// `comment_approved`, which it decides: the comment's ID, or the code
    /// of PHP's `WP_Error` (`comment_duplicate`, `comment_flood`), or
    /// `comment_save_error` for its false.
    pub fn new(commentdata: &str) -> Result<Result<u64, String>, SdkError> {
        wit::new(commentdata)
    }

    /// `wp_set_comment_status( $id, $status )` (SDK 0.10, `[comments]
    /// status`), `status` being `hold`, `approve`, `spam` or `trash`:
    /// whether the status changed. Only for a signed in user who may edit
    /// that comment, never a visitor or the cron.
    pub fn set_status(id: u64, status: &str) -> Result<bool, SdkError> {
        wit::set_status(id, status)
    }

    /// `wp_delete_comment( $id, $force )` (SDK 0.10, `[comments] delete`) of a
    /// comment of its own types the signed in user may edit; false for none.
    pub fn delete(id: u64, force: bool) -> Result<bool, SdkError> {
        wit::delete(id, force)
    }

    /// `wp_spam_comment( $id )` (SDK 0.10, `[comments] status`) of a comment
    /// of a type `[comments] types` names that the signed in user may edit,
    /// its status kept for [`unspam`]: whether it changed, false for none.
    pub fn spam(id: u64) -> Result<bool, SdkError> {
        wit::spam(id)
    }

    /// `wp_unspam_comment( $id )`, as [`spam`]: the status kept is put back,
    /// held without one.
    pub fn unspam(id: u64) -> Result<bool, SdkError> {
        wit::unspam(id)
    }

    /// `wp_trash_comment( $id )`, as [`spam`]; on a site without a trash it
    /// deletes, and needs what [`delete`] needs too.
    pub fn trash(id: u64) -> Result<bool, SdkError> {
        wit::trash(id)
    }

    /// `wp_untrash_comment( $id )`, as [`unspam`].
    pub fn untrash(id: u64) -> Result<bool, SdkError> {
        wit::untrash(id)
    }
}

/// `wp_insert_term()`, `wp_update_term()`, `wp_delete_term()` and
/// `wp_set_object_terms()` of the taxonomies the plugin registered and its
/// manifest's `[taxonomies] write` grants, where a post insert is served.
/// Each answers PHP's `WP_Error` as its code and the ID of the term it
/// names (`term_exists`), else 0.
pub mod terms {
    use alloc::string::String;
    use alloc::vec::Vec;

    use super::SdkError;
    use crate::sys::terms as wit;

    /// PHP's `WP_Error`: its code, and the ID of the term it names, else 0.
    pub type TermError = (String, u64);

    /// `wp_insert_term( $term, $taxonomy, $args )`, the term slashed and
    /// `args` JSON of `slug`, `description` and `parent`: its `term_id` and
    /// `term_taxonomy_id`.
    pub fn insert(
        taxonomy: &str,
        term: &str,
        args: &str,
    ) -> Result<Result<(u64, u64), TermError>, SdkError> {
        wit::insert(taxonomy, term, args)
    }

    /// `wp_update_term( $term_id, $taxonomy, $args )`, `args` JSON of
    /// `name`, `slug`, `description` and `parent`, slashed.
    pub fn update(
        taxonomy: &str,
        term_id: u64,
        args: &str,
    ) -> Result<Result<(u64, u64), TermError>, SdkError> {
        wit::update(taxonomy, term_id, args)
    }

    /// `wp_delete_term( $term_id, $taxonomy )`: false for no such term.
    pub fn delete(taxonomy: &str, term_id: u64) -> Result<bool, SdkError> {
        wit::delete(taxonomy, term_id)
    }

    /// `wp_set_object_terms( $object_id, $terms, $taxonomy, $append )` of a
    /// post of a type the plugin registered, `terms` JSON of an ID, a text
    /// or a list of them: the term taxonomy IDs.
    pub fn set_object_terms(
        object_id: u64,
        terms: &str,
        taxonomy: &str,
        append: bool,
    ) -> Result<Result<Vec<u64>, TermError>, SdkError> {
        wit::set_object_terms(object_id, terms, taxonomy, append)
    }

    /// `_update_post_term_count( $terms, $taxonomy )`, in the callback the
    /// taxonomy's `update_count_callback` names: an action the plugin adds
    /// on a hook of that name, which is handed the term taxonomy IDs and
    /// the taxonomy. Denied anywhere else, and for a term it was not given.
    pub fn count_posts(taxonomy: &str, term_taxonomy_ids: &[u64]) -> Result<(), SdkError> {
        wit::count_posts(taxonomy, term_taxonomy_ids)
    }

    /// Sets the `count` of the term taxonomy `term_taxonomy_id`, in the same
    /// callback, as one does with `$wpdb->update()` of `term_taxonomy`.
    pub fn set_count(taxonomy: &str, term_taxonomy_id: u64, count: u64) -> Result<(), SdkError> {
        wit::set_count(taxonomy, term_taxonomy_id, count)
    }
}

/// The main query as `pre_get_posts` and the clause filters see it (SDK
/// 0.9, ADR 0033): `WP_Query`'s methods on it, and typed clauses in place
/// of `posts_join`'s, `posts_where`'s and `posts_orderby`'s SQL text.
pub mod main_query {
    use alloc::string::String;

    use super::SdkError;
    use crate::Value;
    use crate::sys::main_query as wit;

    /// `$query->get( $name )`: '' for a var not set.
    pub fn get(name: &str) -> Result<Value, SdkError> {
        wit::get(name).map(Value::__from_wit)
    }

    /// `$query->set( $name, $value )`, on `pre_get_posts`. On a list screen
    /// of the extension's own post type, `s` set to `""` takes the search out
    /// of the query, to be answered with `post__in` (SDK 0.10).
    pub fn set(name: &str, value: &Value) -> Result<(), SdkError> {
        wit::set(name, &value.__to_wit())
    }

    /// `$query->is_home()` and the others, by name: `is("is_search")`.
    pub fn is(name: &str) -> Result<bool, SdkError> {
        wit::is(name)
    }

    /// `JOIN` (`LEFT JOIN` when `left`) of `table`, without the prefix,
    /// whose column `on` holds post IDs, as `alias` reading `columns`, on
    /// `posts_join` or `posts_clauses`.
    pub fn add_join(
        table: &str,
        alias: &str,
        on: &str,
        columns: &[&str],
        left: bool,
    ) -> Result<(), SdkError> {
        let columns: alloc::vec::Vec<String> = columns.iter().map(|c| String::from(*c)).collect();
        wit::add_join(table, alias, on, &columns, left)
    }

    /// `AND {column} {compare} {value}`, on `posts_where` or `posts_clauses`.
    pub fn add_where(column: &str, compare: &str, value: &Value) -> Result<(), SdkError> {
        wit::add_where(column, compare, &value.__to_wit())
    }

    /// `AND ID IN ( SELECT ... )`, on `posts_where` or `posts_clauses` (SDK
    /// 0.10): the posts with a row of `table`, without the prefix, whose
    /// column `on` holds post IDs, that meets every condition (a column, a
    /// comparison and a value as [`add_where`] takes them), and the parents
    /// of such published posts of the extension's own type `child`.
    pub fn add_where_children(
        table: &str,
        on: &str,
        conditions: &[(&str, &str, &Value)],
        child: &str,
    ) -> Result<(), SdkError> {
        let conditions = conditions.iter().map(|(column, compare, value)| {
            (
                String::from(*column),
                String::from(*compare),
                value.__to_wit(),
            )
        });
        let conditions: alloc::vec::Vec<_> = conditions.collect();
        wit::add_where_children(table, on, &conditions, child)
    }

    /// `ORDER BY` in place of core's, on `posts_orderby` or
    /// `posts_clauses`: each column ascending when its flag is set.
    pub fn set_orderby(columns: &[(&str, bool)]) -> Result<(), SdkError> {
        let columns: alloc::vec::Vec<(String, bool)> = columns
            .iter()
            .map(|(column, ascending)| (String::from(*column), *ascending))
            .collect();
        wit::set_orderby(&columns)
    }
}

/// Personal data (SDK 0.10): the exporters and erasers of the Export and
/// Erase Personal Data screens, and the privacy policy guide.
pub mod privacy {
    use alloc::format;
    use alloc::string::String;

    use super::SdkError;
    use crate::Value;
    use crate::json::{object, string};
    use crate::sys::privacy as wit;

    /// `wp_add_privacy_policy_content( $plugin_name, $policy_text )`, on
    /// `admin_init`: a section of the privacy policy guide, `policy_text`
    /// markup held to a post's.
    pub fn add_policy_content(plugin_name: &str, policy_text: &str) -> Result<(), SdkError> {
        wit::add_policy_content(plugin_name, policy_text)
    }

    /// `$exporters[ $key ]` added to the value of the filter
    /// `wp_privacy_personal_data_exporters`: `callback` names a filter of the
    /// extension's own, whose callback is given the address, then the page,
    /// and answers `{"data": [...], "done": true}`.
    pub fn with_exporter(exporters: Value, key: &str, name: &str, callback: &str) -> Value {
        with(exporters, key, ("exporter_friendly_name", name), callback)
    }

    /// `$erasers[ $key ]` added to the value of the filter
    /// `wp_privacy_personal_data_erasers`, as [`with_exporter`]: it answers
    /// `items_removed`, `items_retained`, `messages` and `done`.
    pub fn with_eraser(erasers: Value, key: &str, name: &str, callback: &str) -> Value {
        with(erasers, key, ("eraser_friendly_name", name), callback)
    }

    fn with(list: Value, key: &str, (label, name): (&str, &str), callback: &str) -> Value {
        let list = match &list {
            Value::Json(list) => list.trim(),
            _ => "",
        };
        let held = list
            .strip_prefix('{')
            .and_then(|list| list.strip_suffix('}'));
        let held = held.map(str::trim).filter(|held| !held.is_empty());
        let (name, callback) = (string(name), string(callback));
        let entry = object(&[(label, name.as_str()), ("callback", callback.as_str())]);
        let entry = format!("{}:{entry}", string(key));
        let entries: String = match held {
            Some(held) => format!("{held},{entry}"),
            None => entry,
        };
        Value::Json(format!("{{{entries}}}"))
    }
}

/// `$wpdb` (SDK 0.7, ADR 0025): the extension's own tables, named under
/// the manifest's `[database] own` without the prefix, and the tables it
/// reads or writes, by `$wpdb`'s names.
pub mod db;
