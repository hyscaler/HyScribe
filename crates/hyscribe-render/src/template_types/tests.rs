// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn named(slug: &str) -> Option<(String, String)> {
    let (title, description) = default_type(slug.as_bytes())?;
    Some((
        String::from_utf8(title).unwrap(),
        String::from_utf8(description).unwrap(),
    ))
}

/// A default type's and a post format's title and description, as
/// `reference/site-editor/page-golden.sh` recorded PHP's; none for others.
#[test]
fn default_types_are_php_s() {
    let page = (
        "Pages".to_string(),
        "Displays a static page unless a custom template has been applied to that page or a dedicated template exists.".to_string(),
    );
    assert_eq!(named("page"), Some(page));
    let aside = (
        "Post Format: Aside".to_string(),
        "Displays the Aside post format archive.".to_string(),
    );
    assert_eq!(named("taxonomy-post_format-post-format-aside"), Some(aside));
    for slug in [
        "nope",
        "taxonomy-post_format-post-format-nope",
        "post-format-aside",
    ] {
        assert_eq!(named(slug), None, "{slug}");
    }
}

fn areas_after(answer: &str) -> Vec<(Vec<u8>, Vec<u8>)> {
    let answer = hyscribe_phpser::json_decode(answer.as_bytes()).unwrap();
    let answers = [(AREAS_FILTER, answer)];
    let (areas, _) = hyscribe_testkit::hooks::recorded(&answers, named_areas);
    let areas = areas.into_iter();
    areas
        .map(|known| {
            let tag = known.text("area_tag");
            (known.area, tag)
        })
        .collect()
}

/// Core's areas, those the filter answers in their place, and core's again
/// for an answer that is no list; an entry without a name is no area.
#[test]
fn the_filter_decides_the_areas() {
    let core = named_areas();
    let names: Vec<&[u8]> = core.iter().map(|known| &known.area[..]).collect();
    let known: [&[u8]; 4] = [
        b"uncategorized",
        b"header",
        b"footer",
        b"navigation-overlay",
    ];
    assert_eq!(names, known);
    assert_eq!(areas_after("\"none\"").len(), 4);
    let answer = r#"[{"area":"side","area_tag":"aside"},{"label":"x"},{"area":7},{"area":"bare"}]"#;
    let own = [
        (b"side".to_vec(), b"aside".to_vec()),
        (b"bare".to_vec(), Vec::new()),
    ];
    assert_eq!(areas_after(answer), own);
    let answer = hyscribe_phpser::json_decode(answer.as_bytes()).unwrap();
    let ask = || [allowed_area(b"side"), allowed_area(b"header")];
    let (allowed, _) = hyscribe_testkit::hooks::recorded(&[(AREAS_FILTER, answer)], ask);
    assert_eq!(allowed, [b"side".to_vec(), b"uncategorized".to_vec()]);
    assert_eq!(allowed_area(b"header"), b"header");
}
