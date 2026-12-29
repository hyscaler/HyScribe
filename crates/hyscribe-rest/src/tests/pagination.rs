// SPDX-License-Identifier: AGPL-3.0-or-later

//! The collections' pagination as PHP answers it, `pagination.tsv`: the
//! totals an `_envelope` holds (numbers, but strings for comments) and the
//! `Link` header of an offset past the largest integer, over the default
//! install with `reference/rest/pagination.sql`. Also the posts and pages of
//! some dates, `post-dates.tsv`, over `reference/rest/post-dates.sql`.

fn answers_as_php(content: &'static super::Content, golden: &str) {
    let goldens = [(content, golden, false)];
    let (failures, not_served) = super::mismatches(&goldens, true, &|_| false);
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(not_served, 0);
}

#[test]
fn pagination_answers_as_php() {
    let golden = include_str!("../../tests/golden/pagination.tsv");
    answers_as_php(super::content::default_install_paged(), golden);
}

#[test]
fn posts_of_some_dates_are_listed_as_php() {
    let state = include_str!("../../../../reference/rest/post-dates.sql");
    let content = Box::leak(Box::new(super::content::default_install_with(state)));
    let golden = include_str!("../../tests/golden/post-dates.tsv");
    answers_as_php(content, golden);
}
