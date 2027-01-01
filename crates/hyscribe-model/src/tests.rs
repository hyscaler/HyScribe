// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn a_group_lists_its_clauses_in_depth() {
    let group = |clauses| Group {
        any: false,
        clauses,
    };
    let inner = group(vec![Clause::One(2), Clause::Group(group(Vec::new()))]);
    let outer = group(vec![Clause::One(1), Clause::Group(inner), Clause::One(3)]);
    assert_eq!(outer.first_order(), [&1, &2, &3]);
}

/// A visitor's search finds no protected post, so they have no list; a
/// user's finds their own and those of the types whose others' posts they
/// may edit.
#[test]
fn a_user_s_search_finds_the_protected_posts_they_may_edit() {
    assert_eq!(Viewer::default().protected(), None);
    let user = Viewer {
        user: 7,
        edit_others: vec!["page".into()],
        ..Viewer::default()
    };
    let expected = ProtectedPosts {
        author: 7,
        types: vec!["page".into()],
    };
    assert_eq!(user.protected(), Some(expected));
}
