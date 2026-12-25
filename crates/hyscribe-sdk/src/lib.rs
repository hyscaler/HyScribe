// SPDX-License-Identifier: Apache-2.0 OR MIT

//! HyScribe's extension SDK 0.10 (ADR 0022): a WordPress plugin or classic
//! theme (ADR 0023) ported to Rust and built as a WebAssembly component
//! for `wasm32-wasip2`. The SDK's version is the one a package's manifest
//! names in `sdk = "0.10"`, not the crate's own release number.
//!
//! WordPress's functions keep their names and argument order
//! (docs/EXTENSIONS.md): [`hooks::on_filter`] is `add_filter()`,
//! [`hooks::filter`] is `apply_filters()`, [`options::get`] is
//! `get_option()`, and so on. Every call is checked by the host against the
//! extension's manifest; nothing is granted unless the manifest names it.
//!
//! A plugin implements [`Plugin`], numbers its callbacks with
//! [`callbacks!`] and exports itself with [`plugin!`]:
//!
//! ```
//! #![cfg_attr(target_arch = "wasm32", no_std)]
//! extern crate alloc;
//! use alloc::{format, string::String, vec::Vec};
//! use hyscribe_sdk::{Plugin, Value, hooks};
//!
//! hyscribe_sdk::callbacks! {
//!     enum Callback {
//!         Content => content,
//!     }
//! }
//!
//! fn content(args: Vec<Value>) -> Result<Value, String> {
//!     let html = args.first().and_then(Value::text).unwrap_or_default();
//!     Ok(format!("{html}<!-- seen -->").into())
//! }
//!
//! struct Mine;
//! impl Plugin for Mine {
//!     fn init() -> Result<(), String> {
//!         hooks::on_filter("the_content", Callback::Content, 10, 1).map_err(|e| format!("{e:?}"))
//!     }
//!     fn activate() -> Result<(), String> { Ok(()) }
//!     fn deactivate() -> Result<(), String> { Ok(()) }
//!     fn invoke(callback: u32, args: Vec<Value>) -> Result<Value, String> {
//!         Callback::invoke(callback, args)
//!     }
//! }
//!
//! #[cfg(target_arch = "wasm32")]
//! hyscribe_sdk::plugin!(Mine);
//! # fn main() {}
//! ```
//!
//! `examples/hyscribe-events` is a whole plugin, explained step by step in
//! docs/extensions/rust/first-plugin.md; docs/extensions/permissions.md
//! lists the permission each call needs.
//!
//! A classic theme takes the SDK with its `theme` feature, implements
//! [`Theme`] beside [`Plugin`] and exports itself with `theme!`; its
//! templates call the loop and the template tags of `template`.

#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

pub mod ajax;
mod api;
pub mod format;
pub mod json;
#[cfg(any(feature = "theme", not(target_arch = "wasm32")))]
pub mod page;
pub mod reads;
pub mod site;
pub mod urls;
pub mod users;
mod value;
pub mod wp;

pub use api::*;
pub use value::Value;

#[doc(hidden)]
pub use alloc::string::String as __String;
#[doc(hidden)]
pub use alloc::vec::Vec as __Vec;

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(target_arch = "wasm32")]
pub use guest::*;

/// The SDK's interfaces: the host's bindings in a component.
#[cfg(target_arch = "wasm32")]
use guest::bindings::hyscribe::sdk as sys;

/// The SDK's interfaces natively: the test host's.
#[cfg(not(target_arch = "wasm32"))]
mod sys;

#[cfg(not(target_arch = "wasm32"))]
pub mod test;

/// What the host calls in a plugin (`guest`).
pub trait Plugin {
    /// Runs once when the package is loaded: adds hooks, registers post
    /// types, routes, shortcodes and blocks. Never per request.
    fn init() -> Result<(), __String>;

    /// `register_activation_hook()`.
    fn activate() -> Result<(), __String>;

    /// `register_deactivation_hook()`.
    fn deactivate() -> Result<(), __String>;

    /// Runs once when a new version of the active plugin first loads, with
    /// the version that ran before (SDK 0.7): where a PHP plugin compares its
    /// schema version and runs `dbDelta()`. Nothing by default.
    fn upgrade(_previous: &str) -> Result<(), __String> {
        Ok(())
    }

    /// `register_uninstall_hook()` or `uninstall.php` (SDK 0.7), before
    /// `hyscribe plugin delete` removes the plugin. Nothing by default.
    fn uninstall() -> Result<(), __String> {
        Ok(())
    }

    /// Runs callback `callback` with its arguments.
    fn invoke(callback: u32, args: __Vec<Value>) -> Result<Value, __String>;
}

/// What the host calls in a classic theme beside [`Plugin`] (`theme-guest`).
pub trait Theme: Plugin {
    /// Renders a template file the theme listed, as PHP includes it: the
    /// bytes it prints.
    fn render(file: &str) -> Result<__Vec<u8>, __String>;
}

/// Numbers a plugin's callbacks at compile time, so a fresh instance runs
/// any of them without running `init` again: an enum whose variants name
/// the functions, each `fn(Vec<Value>) -> Result<Value, String>`, and its
/// `invoke( $number, $args )`.
#[macro_export]
macro_rules! callbacks {
    ($vis:vis enum $name:ident { $($variant:ident => $call:path),* $(,)? }) => {
        /// The plugin's callbacks, by number.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u32)]
        $vis enum $name {
            $(
                #[allow(missing_docs)]
                $variant,
            )*
        }

        impl $name {
            /// Runs callback `number` with `args`.
            $vis fn invoke(
                number: u32,
                args: $crate::__Vec<$crate::Value>,
            ) -> ::core::result::Result<$crate::Value, $crate::__String> {
                $(
                    if number == $name::$variant as u32 {
                        return $call(args);
                    }
                )*
                Err("no such callback".into())
            }
        }

        impl ::core::convert::From<$name> for u32 {
            fn from(callback: $name) -> u32 {
                callback as u32
            }
        }
    };
}
