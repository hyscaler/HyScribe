// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Customizer's own state (ADR 0037): core's settings, which the save,
//! the preview and the screen share.
#![cfg_attr(not(test), allow(dead_code))]

pub(crate) mod chain;
pub(crate) mod menus;
pub(crate) mod settings;
pub(crate) mod widgets;
