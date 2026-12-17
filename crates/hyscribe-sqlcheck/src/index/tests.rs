// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

#[test]
fn an_index_reads_as_its_parts() {
    let index = CoreIndex::read("comments.shop_2(comment_approved,comment_post_ID)").unwrap();
    assert_eq!(index.table(), "comments");
    assert_eq!(index.name(), "shop_2");
    assert_eq!(index.columns(), ["comment_approved", "comment_post_ID"]);
    let long = "n".repeat(MAX_NAME);
    let most = ["a", "b", "c", "d", "e", "f", "g", "h"].join(",");
    for taken in [
        format!("usermeta.{long}({long})"),
        format!("options.x({most})"),
    ] {
        assert!(CoreIndex::read(&taken).is_some(), "{taken}");
    }
}

#[test]
fn nothing_but_a_plain_index_is_read() {
    let long = "n".repeat(MAX_NAME + 1);
    for refused in [
        "",
        "comments",
        "comments.x",
        "comments.x(a",
        "x(a)",
        "comments.(a)",
        "comments.x()",
        "comments.x(a,)",
        "comments.x(a, b)",
        "comments.x(a,A)",
        "comments.x(a(10))",
        "comments.x(a DESC)",
        "comments.x(a)(b)",
        "comments.x(a), DROP COLUMN b, ADD INDEX y(b)",
        "comments.x`(a)",
        "comments.x(`a`)",
        "comments.x y(a)",
        "comments.X(a)",
        "comments.x)",
        "comments.x(a,b,c,d,e,f,g,h,i)",
        "wp_comments.x(a)",
        "Comments.x(a)",
        "log.x(a)",
        "blogs.x(a)",
        "hyscribe_state.x(a)",
        "db.comments.x(a)",
        &format!("comments.{long}(a)"),
        &format!("comments.x({long})"),
        "comments.x(é)",
    ] {
        assert_eq!(CoreIndex::read(refused), None, "{refused}");
    }
}

/// Every index of the schema an install writes is core's.
#[test]
fn no_index_of_wordpress_s_is_taken() {
    let schema = include_str!("../../../hyscribe-write/src/install/schema.sql");
    let keys = schema.lines().filter(|line| line.contains("KEY `"));
    let names: Vec<&str> = keys.filter_map(|line| line.split('`').nth(1)).collect();
    assert!(names.len() > 25, "{names:?}");
    for name in names.iter().chain(&["PRIMARY"]) {
        for name in [name.to_string(), name.to_ascii_lowercase()] {
            let declared = format!("comments.{name}(comment_type)");
            assert_eq!(CoreIndex::read(&declared), None, "{declared}");
        }
    }
}

#[test]
fn an_index_is_on_its_columns_in_order() {
    let index = CoreIndex::read("comments.x(comment_type,user_id)").unwrap();
    let on = |columns: &[&str]| {
        let columns: Vec<String> = columns.iter().map(|name| (*name).into()).collect();
        index.is_on(&columns)
    };
    assert!(on(&["comment_type", "user_id"]));
    assert!(on(&["Comment_Type", "USER_ID"]));
    assert!(!on(&["user_id", "comment_type"]));
    assert!(!on(&["comment_type", "comment_ID"]));
    assert!(!on(&["comment_type"]));
    assert!(!on(&["comment_type", "user_id", "comment_ID"]));
    assert!(!on(&[]));
}
