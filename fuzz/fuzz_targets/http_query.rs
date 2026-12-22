// SPDX-License-Identifier: AGPL-3.0-or-later

//! Query var parsing accepts any request input without panicking.

#![no_main]

use hyscribe_http::query;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let _ = query::absint(&text);
    let dates = [
        "m", "year", "monthnum", "day", "hour", "minute", "second", "w",
    ]
    .map(|name| (name.to_string(), text.to_string()));
    let _ = query::date_query(&dates.into_iter().collect());
    let _ = query::clean_query(&text);
    let vars = [
        "cat",
        "category_name",
        "tag",
        "post_format",
        "taxonomy",
        "term",
    ]
    .map(|name| (name.to_string(), text.to_string()));
    let tax = query::tax_query(&vars.into_iter().collect());
    let _ = tax.lookups();
    let _ = tax.resolve(&[], data);
    let authors = ["author", "author_name"].map(|name| (name.to_string(), text.to_string()));
    let _ = query::authors(&authors.into_iter().collect());
    let _ = hyscribe_render::search_terms(&text);
});
