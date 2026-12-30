// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::check;

#[test]
fn matches_wp_theme_json() {
    check("media_queries", |a| {
        Value::Array(
            media_queries(Some(&a[0]))
                .iter()
                .map(|(k, v)| (php::key(k), string(v)))
                .collect(),
        )
    });
    check("viewport", |a| sanitize(&a[0]));
    assert_eq!(media_queries(None), media_queries(Some(&Value::Null)));
}

/// `@desktop` starts past the tablet breakpoint, or the mobile one when
/// there is no tablet.
#[test]
fn desktop_starts_past_the_widest_breakpoint() {
    let desktop = |settings: Option<&Value>| {
        media_queries_with_desktop(settings)
            .into_iter()
            .last()
            .unwrap()
    };
    let default = media_queries_with_desktop(None);
    assert_eq!(default[..2], media_queries(None));
    assert_eq!(
        desktop(None),
        ("@desktop".to_owned(), "@media (width > 782px)".to_owned())
    );
    let custom = hyscribe_phpser::json_decode(br#"{"mobile":"600px","tablet":"900px"}"#).unwrap();
    assert_eq!(desktop(Some(&custom)).1, "@media (width > 900px)");
    // A tablet narrower than the mobile one is dropped.
    let only_mobile =
        hyscribe_phpser::json_decode(br#"{"mobile":"600px","tablet":"500px"}"#).unwrap();
    assert_eq!(desktop(Some(&only_mobile)).1, "@media (width > 600px)");
}
