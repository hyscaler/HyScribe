// SPDX-License-Identifier: AGPL-3.0-or-later

//! The Menus screen's `nav-menu-data` field spreads any JSON into `$_POST`
//! without panicking and within its bounds.

#![no_main]

use hyscribe_phpser::{Key, MAX_FIELDS, Value, nav_menu_data_sets, wp_expand_nav_menu_post_data};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let post = vec![
        (Key::String(b"a".to_vec()), Value::String(b"1".to_vec())),
        (
            Key::String(b"nav-menu-data".to_vec()),
            Value::String(data.to_vec()),
        ),
    ];
    let form = wp_expand_nav_menu_post_data(&post);
    assert!(form.len() <= post.len() + MAX_FIELDS);
    let _ = nav_menu_data_sets(&post, "menu-locations");
});
