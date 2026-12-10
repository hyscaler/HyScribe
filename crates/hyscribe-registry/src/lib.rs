// SPDX-License-Identifier: AGPL-3.0-or-later

//! The hosted registry as HyScribe reads it (ADR 0024): the key list the
//! compiled-in root keys sign, the index an online key of that list
//! signs, their verified copies kept in `hyscribe/registry/`, the version
//! documents, and installs by name. Only `remote` reaches the network, and
//! only the registry's host; nothing here reaches the database.

pub mod browser;
pub mod index;
pub mod install;
mod json;
pub mod kept;
pub mod keys;
pub mod local;
pub mod remote;
pub mod revoke;
pub mod versions;

/// The root keys, as minisign prints them (ADR 0024); tests pass their own,
/// never configuration. One root signs the key list alone; with more, two
/// of them must. The one root is the project key `DC51D52E2C325EEB`.
pub const ROOTS: [&str; 1] = ["RWTrXjIsLtVR3IjvT4CDGQdkw7q3rJP8pnyHMwEDjJUhWQgsuqjLY5v3"];

#[cfg(test)]
mod tests;
