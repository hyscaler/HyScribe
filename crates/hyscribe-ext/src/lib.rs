// SPDX-License-Identifier: AGPL-3.0-or-later

//! The extension host (ADR 0022): WebAssembly components of the SDK's
//! `plugin` and `theme` worlds (ADR 0023) under wasmtime, behind their
//! manifest's grants.
//!
//! - One [`Host`] per process: the engine, the SDK's host functions and the
//!   epoch ticker
//! - One [`Extension`] per package: compiled once into an `InstancePre`,
//!   its `init` run once to register its hooks, routes, shortcodes and blocks
//! - One [`Request`] per request: a fresh instance per extension, made the
//!   first time a hook reaches it, each call bounded by the time it may run,
//!   the extension's budget for the request, a wall time ceiling on both
//!   and its memory limit
//!
//! Every host call checks its grant before it touches anything. A callback
//! that traps or overruns keeps the value as it was and ends the extension's
//! part of the request; three such faults within ten minutes disable it,
//! recorded in its folder's `faults.txt`.

pub mod asset_file;
mod block_assets;
mod boxes;
mod calls;
pub use calls::CurrentScreen;
mod clock;
pub mod decisions;
mod depth;
pub use depth::THREAD_STACK;
mod extension;
pub mod faults;
mod grants;
mod hierarchy;
mod host;
pub mod hyx;
mod images;
pub mod installed;
pub mod items;
mod limits;
mod long_calls;
mod main_query;

pub mod lists;
pub mod manifest;
pub mod origin;
mod random;
pub use random::wp_rand_text;
mod request;
mod resolved;
mod runtime;
pub mod signature;
mod site;
mod supports;
mod tables;
mod told;
pub mod upgrades;
mod value;

pub use extension::{
    AdminPage, BarNode, Block, DashboardWidget, Endpoint, Extension, Extensions, HelpTab, Hook,
    MAX_META_BOXES, MetaBox, MetaKey, Package, PageTemplate, Rewritten, Route, Rule, Setting, Tag,
    Taxonomy, TemplateFile, Widget,
};
pub use grants::{
    Grants, MAX_PENDING_EVENTS, MAX_PUBLIC_BYTES, MAX_PUBLIC_FILE, MAX_PUBLIC_FILES, PUBLIC_TYPES,
    ROLE_CEILING, host_pattern, kept_name, kept_place, kept_sub, portable, relative, reserved,
};
/// Whether `args` of a post type or taxonomy hold only slugs a registration
/// takes (the fuzz target's way to the check).
#[doc(hidden)]
pub fn slugs_valid(args: &hyscribe_phpser::Value) -> bool {
    calls::slugs_checked(args).is_ok()
}
pub use hierarchy::locate;
pub use host::{Host, TICK};
/// The SQL checker whose statements [`Site::statement`] runs (ADR 0025).
pub use hyscribe_sqlcheck as sql;
pub use limits::{DEFAULT, Limits};
pub use long_calls::{call_deadline, within_deadline};
pub use main_query::Changed;
pub use manifest::Manifest;
pub use request::{
    Answer, Cookie, Credited, Header, Included, Queried, Report, Request, Sending, strict_referrer,
};
pub use runtime::{Active, CronHooks, Runtime, Upgrade};
pub use site::{
    Asset, AssetCall, AssetKind, AttachmentCall, Begun, Caps, Column, ContextCall, CustomizeKind,
    DateCall, Found, ImageEdit, ImageSource, ImageTarget, Incoming, Index, Kept, KeptCall,
    MAX_EXPANDED, MAX_QUERY_LIST, Mark, Message, NewPost, NotDone, ObjectKind, Opened, Outgoing,
    OwnStatus, OwnTaxonomy, OwnType, Part, Post, Removal, SavedPost, ScriptModule, SignedOn, Site,
    Store, Stored, Superglobals, TermCall, Termed, ThemeCall, TypeTemplates, Unedited, Unkept,
    Unmade, Unread, UploadAsk, Uploaders,
};
pub use tables::Tables;

/// What went wrong in an extension.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Not loaded: its manifest, its component or its `init` was refused.
    Refused(String),
    /// A trap other than the two below. Counted.
    Trap(String),
    /// A call ran past its budget or the extension's for the request. Counted.
    Timeout,
    /// A call the machine kept waiting reached its wall time ceiling with
    /// time of its own left: stopped for the request, not counted.
    Stalled,
    /// The instance asked for more memory than its limit. Counted.
    Memory,
    /// The callback answered an error; the instance carries on.
    Guest(String),
    /// A value that cannot cross: the callback was not called, or its
    /// answer was not taken.
    Value(String),
    /// Disabled after too many faults, or its fault record does not read.
    Disabled,
    /// Revoked by the registry, or its `origin.txt` does not read: the reason.
    Revoked(String),
    /// The fault record could not be written; the count holds in memory.
    Unrecorded(String),
}

#[cfg(test)]
extern crate self as hyscribe_ext;

#[cfg(test)]
mod tests;
