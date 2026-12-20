// SPDX-License-Identifier: AGPL-3.0-or-later

//! The arguments of a registered post type and taxonomy, JSON of any shape,
//! never panic the front end's reading of them, and the rewrite rules made
//! of those whose slugs a registration accepts are all regexes the rewrite
//! engine can parse.

#![no_main]

use hyscribe_phpser::{Pattern, json_decode};
use hyscribe_render::rewrite_rules::{Registered, Settings, rules};
use hyscribe_render::types::{PostType, Taxonomy};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some(args) = json_decode(data) else {
        return;
    };
    let kind = PostType::registered("ext_t", &args);
    let taxonomy = Taxonomy::registered("ext_x", &["ext_t".to_string()], &args);
    if !hyscribe_ext::slugs_valid(&args) {
        return;
    }
    let registered = [Registered::PostType(kind), Registered::Taxonomy(taxonomy)];
    for structure in ["/%postname%/", "/blog/%postname%/"] {
        let made = rules(&Settings {
            structure,
            registered: &registered,
            ..Settings::default()
        });
        for (regex, _) in made {
            assert!(Pattern::new(&regex).is_some(), "{regex}");
        }
    }
});
