// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::hooks::recorded;

use super::*;

fn text(s: &str) -> Value {
    Value::String(s.as_bytes().to_vec())
}

fn front(tagline: &str) -> DocumentTitle {
    DocumentTitle {
        title: "Site \"One\"".into(),
        page: Some("Page 2".into()),
        context: Context::Tagline(tagline.into()),
    }
}

fn single() -> DocumentTitle {
    DocumentTitle {
        title: "0".into(),
        page: None,
        context: Context::Site("Wordpress & Co".into()),
    }
}

/// Without extensions, the parts that are not empty, joined by dashes and
/// escaped by core's `document_title` filters.
#[test]
fn the_title_joins_its_parts() {
    assert_eq!(
        front("Just & so").get(),
        b"Site &#8220;One&#8221; &#8211; Page 2 &#8211; Just &#038; so"
    );
    assert_eq!(front("").get(), b"Site &#8220;One&#8221; &#8211; Page 2");
    assert_eq!(single().get(), b"Wordpress &#038; Co");
}

/// The filters in PHP's order, each handed what PHP hands it.
#[test]
fn the_filters_run_in_order() {
    let (title, fired) = recorded(&[], || single().get());
    assert_eq!(title, b"Wordpress &#038; Co");
    let parts = Value::Array(vec![part("title", "0"), part("site", "Wordpress & Co")]);
    let expected = [
        ("pre_get_document_title".to_string(), text(""), Vec::new()),
        ("document_title_separator".into(), text("-"), Vec::new()),
        ("document_title_parts".into(), parts, Vec::new()),
        ("document_title".into(), text("Wordpress & Co"), Vec::new()),
    ];
    assert_eq!(fired, expected);
}

/// A title answered before is printed as it is; `0` is no title.
#[test]
fn a_title_answered_first_is_the_title() {
    let raw = [("pre_get_document_title", text("Raw & <b>"))];
    let (title, fired) = recorded(&raw, || single().get());
    assert_eq!((title, fired.len()), (b"Raw & <b>".to_vec(), 1));
    let zero = [("pre_get_document_title", text("0"))];
    assert_eq!(recorded(&zero, || single().get()).0, b"Wordpress &#038; Co");
}

/// The separator and the parts answered: empty parts dropped, the rest as
/// PHP casts them; the title answered before core's filters, escaped.
#[test]
fn answered_parts_are_joined_and_escaped() {
    let parts = Value::Array(vec![
        part("title", "A <i>"),
        (Key::Int(0), Value::Int(7)),
        (Key::Int(1), Value::Bool(true)),
        part("none", "0"),
        (Key::Int(2), Value::Array(Vec::new())),
        (Key::Int(3), Value::Array(vec![part("x", "y")])),
    ]);
    let answers = [
        ("document_title_separator", text("|")),
        ("document_title_parts", parts),
    ];
    let (title, _) = recorded(&answers, || single().get());
    assert_eq!(title, b"A &lt;i&gt; | 7 | 1 | Array");
    // Parts that are not an array are not taken.
    let answers = [("document_title_parts", text("not parts"))];
    assert_eq!(
        recorded(&answers, || single().get()).0,
        b"Wordpress &#038; Co"
    );
    let answers = [("document_title", text("Wordpress \"x\""))];
    let (title, _) = recorded(&answers, || single().get());
    assert_eq!(title, b"Wordpress &#8220;x&#8221;");
}
