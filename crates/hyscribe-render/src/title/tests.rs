// SPDX-License-Identifier: AGPL-3.0-or-later

use hyscribe_testkit::unhex;

use super::*;

/// The query titles of term archives in `terms.tsv` and of a time's
/// archive in `pages.tsv`, from
/// `reference/head/golden.sh`, over the terms of
/// `reference/default-install/terms.sql`.
#[test]
fn term_archive_titles_match_php() {
    let golden = include_str!("../../tests/golden/terms.tsv");
    let term = |id, name: &str, slug: &str| Term {
        id,
        name: name.into(),
        slug: slug.into(),
        ..Term::default()
    };
    let cases = [
        (
            "/?tag=foo",
            Archive::Term(Taxonomy::Tag, Some(term(2, "Foo", "foo"))),
        ),
        (
            "/?post_format=aside",
            Archive::Term(
                Taxonomy::Format,
                Some(term(3, "Aside", "post-format-aside")),
            ),
        ),
        (
            "/?post_format=,post-format-aside",
            Archive::Term(Taxonomy::Format, None),
        ),
    ];
    // A time's archive, from the default install's pages.
    let pages = include_str!("../../tests/golden/pages.tsv");
    let time = ("/?hour=8", Archive::Date);
    for (path, archive) in cases.into_iter().chain([time]) {
        let key = format!("{}\t", hyscribe_phpser::bin2hex(path.as_bytes()));
        let line = golden
            .lines()
            .chain(pages.lines())
            .find(|line| line.starts_with(&key))
            .unwrap();
        let page = String::from_utf8(unhex(line.rsplit('\t').next().unwrap())).unwrap();
        let php = page
            .split("<h1 class=\"wp-block-query-title\">")
            .nth(1)
            .unwrap()
            .split("</h1>")
            .next()
            .unwrap();
        let ours = archive_title(&archive, "", Zone::Utc, true);
        assert_eq!(String::from_utf8_lossy(&ours), php, "{path}");
    }
}

/// A term archive of an extension's taxonomy with no queried term, which
/// the catalog golden records for `?ext_product_cat=shirts,nope`, is titled
/// `Archives`.
#[test]
fn an_archive_of_no_queried_term_is_titled_archives() {
    let archive = Archive::Custom("ext_group".into(), b"Group".to_vec(), None);
    let ours = archive_title(&archive, "", Zone::Utc, true);
    assert_eq!(String::from_utf8_lossy(&ours), "Archives");
}

/// A day's archive is titled in `F j, Y` whatever the site's date format.
#[test]
fn a_day_archive_is_titled_in_its_own_format() {
    let ours = archive_title(&Archive::Day, "2026-03-05 10:00:00", Zone::Utc, true);
    assert_eq!(
        String::from_utf8_lossy(&ours),
        "Day: <span>March 5, 2026</span>"
    );
}

/// `get_the_archive_title_prefix` and `get_the_archive_title` of an
/// extension: the prefix it answers heads the title in a `span`, an empty one
/// leaves the title alone, and the title filter is handed the title as it was
/// and the prefix; without `show_prefix` the extension is handed no prefix.
#[test]
fn an_extension_filters_the_prefix_and_the_title() {
    use hyscribe_phpser::Value;

    let term = Term {
        id: 2,
        name: "Foo".into(),
        slug: "foo".into(),
        ..Term::default()
    };
    let archive = Archive::Term(Taxonomy::Tag, Some(term));
    let titled = |answers: &[(&str, Value)], show_prefix: bool| {
        let (title, fired) = hyscribe_testkit::hooks::recorded(answers, || {
            archive_title(&archive, "", Zone::Utc, show_prefix)
        });
        (String::from_utf8(title).unwrap(), fired)
    };
    let text = |text: &str| Value::String(text.as_bytes().to_vec());
    let (title, fired) = titled(&[("get_the_archive_title_prefix", text("P:"))], true);
    assert_eq!(title, "P: <span>Foo</span>");
    assert_eq!(fired[1].0, "get_the_archive_title");
    assert_eq!(fired[1].2, [text("Foo"), text("P:")]);
    let (title, _) = titled(&[("get_the_archive_title_prefix", text(""))], true);
    assert_eq!(title, "Foo");
    let (title, fired) = titled(&[("get_the_archive_title", text("T"))], true);
    assert_eq!(title, "T");
    assert_eq!(fired[1].2, [text("Foo"), text("Tag:")]);
    let (title, fired) = titled(&[], false);
    assert_eq!(title, "Foo");
    assert_eq!(fired[1].2, [text("Foo"), text("")]);
}
