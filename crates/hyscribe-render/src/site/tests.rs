// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

/// The queried term of a core taxonomy's archive and of an extension's,
/// with the taxonomy's name; none for the rest.
#[test]
fn the_queried_term_of_each_archive() {
    let term = Term {
        id: 3,
        ..Term::default()
    };
    let category = Archive::Term(Taxonomy::Category, Some(term.clone()));
    let (name, found) = category.queried_term().unwrap();
    assert_eq!((name, found.id), ("category", 3));
    let custom = Archive::Custom("ext_group".into(), b"Group".to_vec(), Some(term));
    let (name, found) = custom.queried_term().unwrap();
    assert_eq!((name, found.id), ("ext_group", 3));
    assert!(Archive::Term(Taxonomy::Tag, None).queried_term().is_none());
    let none = Archive::Custom("ext_group".into(), b"Group".to_vec(), None);
    assert!(none.queried_term().is_none());
    assert!(Archive::Year.queried_term().is_none());
}

/// A site that does not name a page by its path finds none.
#[test]
fn a_site_without_pages_by_path_finds_none() {
    use crate::fixture::NoData;
    assert_eq!(NoData.page_id_by_path("about", "page"), None);
    assert_eq!(NoData.page_id_by_path("", "post"), None);
}
