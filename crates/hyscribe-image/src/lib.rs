// SPDX-License-Identifier: AGPL-3.0-or-later

//! Images (ADR 0015): the header and metadata readers WordPress uses on an
//! upload, and the sizes `wp_create_image_subsizes()` makes of it, pure and
//! synchronous. Bytes go in; the files' bytes and the metadata come out.
#![forbid(unsafe_code)]

mod bmp;
pub mod classic;
pub mod codec;
pub mod edit;
pub mod editor;
pub mod fileinfo;
pub mod getid3;
pub mod header;
pub mod history;
pub mod hooks;
pub mod iptc;
pub mod meta;
pub mod modifiers;
pub mod pixels;
pub mod pool;
pub mod steps;
pub mod subsizes;
pub mod upload;

#[cfg(test)]
mod tests;
