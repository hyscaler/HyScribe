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

/// A site that says nothing of its users, theme, extensions or preview is a
/// visitor's page of a block theme without any of them.
#[test]
fn a_site_answers_as_a_plain_block_theme_page_by_default() {
    use crate::fixture::NoData;
    assert!(!NoData.can_manage_options());
    assert!(!NoData.html5_supports("search-form"));
    assert!(!NoData.multi_author());
    assert!(!NoData.customize_preview());
    assert!(NoData.block_theme());
    assert_eq!(NoData.content_width(), 0);
    assert!(NoData.user_held_comments(1, 1).is_empty());
    assert!(NoData.object_terms(&TermQuery::default()).is_empty());
    assert!(NoData.previewed_items().is_empty());
    assert!(NoData.extension_hosts().is_empty());
    assert!(NoData.extension_styles_of("ext-view").is_empty());
    assert!(NoData.extension_block_styles().is_empty());
    assert_eq!(NoData.loop_query(&Value::Null).found, 0);
    let asked = Derived {
        namespace: b"ext",
        path: b"open",
        contexts: &Value::Null,
        element: &Value::Null,
    };
    assert_eq!(NoData.extension_derived(&asked), None);
}
