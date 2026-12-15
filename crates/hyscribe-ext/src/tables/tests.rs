// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).into()).collect()
}

fn own(names: &[&str]) -> Tables {
    Tables {
        own: set(names),
        ..Tables::default()
    }
}

fn read(names: &[&str]) -> Tables {
    Tables {
        read: set(names),
        ..Tables::default()
    }
}

fn write(names: &[&str]) -> Tables {
    Tables {
        write: set(names),
        ..Tables::default()
    }
}

#[test]
fn names_a_grant_takes() {
    let long = "a".repeat(MAX_NAME);
    assert_eq!(own(&["cf7_log", "a1", &long]).check(), Ok(()));
    for name in [
        "",
        "*",
        "Log",
        "a-b",
        "wp.posts",
        "a b",
        &format!("{long}a"),
    ] {
        for (list, tables) in [
            ("own", own(&[name])),
            ("read", read(&[name])),
            ("write", write(&[name])),
        ] {
            let refused = tables.check().unwrap_err();
            assert!(
                refused.starts_with(&format!("[database] {list} {name} is not a table")),
                "{refused}"
            );
        }
    }
}

#[test]
fn what_the_lists_refuse() {
    let cases = [
        (
            own(&["hyscribe_state"]),
            "hyscribe_state is HyScribe's own: no extension reads or writes it",
        ),
        (
            read(&["hyscribe_x"]),
            "hyscribe_x is HyScribe's own: no extension reads or writes it",
        ),
        (
            write(&["hyscribe_"]),
            "hyscribe_ is HyScribe's own: no extension reads or writes it",
        ),
        (
            own(&["posts"]),
            "posts is WordPress's: [database] own names the extension's own",
        ),
        (
            own(&["usermeta"]),
            "usermeta is WordPress's: [database] own names the extension's own",
        ),
        (own(&["2_posts"]), "2_posts names a network site's tables"),
        (own(&["12_log"]), "12_log names a network site's tables"),
        (
            read(&["2_options"]),
            "2_options names a network site's tables",
        ),
        (write(&["2_users"]), "2_users names a network site's tables"),
        (
            read(&["sitemeta"]),
            "sitemeta is a network's table: no extension reads or writes it",
        ),
        (
            write(&["blogs"]),
            "blogs is a network's table: no extension reads or writes it",
        ),
        (
            write(&["users"]),
            "users is WordPress's: the [users] and meta interfaces write it",
        ),
        (
            write(&["usermeta"]),
            "usermeta is WordPress's: the [users] and meta interfaces write it",
        ),
    ];
    for (tables, why) in cases {
        assert_eq!(tables.check(), Err(why.to_string()));
    }
    let twice = Tables {
        own: set(&["log"]),
        write: set(&["log"]),
        ..Tables::default()
    };
    assert_eq!(
        twice.check(),
        Err("log is in two lists of [database]".into())
    );
    let twice = Tables {
        read: set(&["log"]),
        write: set(&["log"]),
        ..Tables::default()
    };
    assert_eq!(
        twice.check(),
        Err("log is in two lists of [database]".into())
    );
}

#[test]
fn what_the_lists_take() {
    let tables = Tables {
        own: set(&["log", "x2_log", "_log", "2log"]),
        read: set(&[
            "posts",
            "comments",
            "terms",
            "term_taxonomy",
            "term_relationships",
            "woo_orders",
            "users",
            "usermeta",
        ]),
        write: set(&["other_log", "links", "options", "postmeta"]),
        personal: true,
        ..Tables::default()
    };
    assert_eq!(tables.check(), Ok(()));
    assert!(!tables.is_empty());
    assert!(Tables::default().is_empty());
    assert!(
        !Tables {
            personal: true,
            ..Tables::default()
        }
        .is_empty()
    );
    assert!(!read(&["posts"]).is_empty());
    assert!(!write(&["x"]).is_empty());
}

#[test]
fn own_tables_and_their_clashes() {
    let mine = own(&["log", "meta"]);
    assert_eq!(mine.owns("log"), Ok(()));
    assert_eq!(
        mine.owns("posts"),
        Err("posts is not in the manifest's [database] own".into())
    );
    let other = own(&["meta", "x"]);
    assert_eq!(mine.clashes(&other).collect::<Vec<_>>(), ["meta"]);
    assert_eq!(mine.clashes(&read(&["log"])).count(), 0);
}

#[test]
fn how_the_screen_lists_them() {
    let tables = Tables {
        own: set(&["log"]),
        read: set(&[
            "comments",
            "links",
            "terms",
            "term_taxonomy",
            "term_relationships",
            "usermeta",
            "zz",
        ]),
        write: set(&["w"]),
        ..Tables::default()
    };
    let listed = tables.listed();
    assert_eq!(
        listed[0],
        ("Database tables it creates", vec!["log".to_string()])
    );
    assert_eq!(
        listed[1].1,
        [
            "comments: every comment, held and spam ones included",
            "links: the link manager's links",
            "term_relationships: which terms each post has",
            "term_taxonomy: which taxonomy each term is of",
            "terms: every category, tag and other term",
            "usermeta: users' meta under the keys [meta] names, of the users the site shows",
            "zz",
        ]
    );
    assert_eq!(
        listed[2],
        ("Database tables it writes", vec!["w".to_string()])
    );
    assert_eq!(
        listed[3],
        ("Personal data in the database", Vec::<String>::new())
    );
    assert_eq!(
        listed[4],
        (
            "Indexes it adds to WordPress's tables",
            Vec::<String>::new()
        )
    );
}

fn indexes(declared: &[&str]) -> Tables {
    Tables {
        core_indexes: set(declared),
        ..Tables::default()
    }
}

/// A declared index of a WordPress table: its table, name and columns.
#[test]
fn core_indexes_are_read_from_their_declaration() {
    let declared = [
        "comments.shop_idx_comment_type (comment_type)",
        "comments.shop_idx_comment_date_type(comment_date_gmt, comment_type,comment_approved ,  comment_post_ID)",
    ];
    let tables = indexes(&declared);
    assert_eq!(tables.check(), Ok(()));
    assert_eq!(
        tables.core_index("comments", "shop_idx_comment_date_type"),
        Ok(CoreIndex {
            table: "comments".into(),
            name: "shop_idx_comment_date_type".into(),
            columns: [
                "comment_date_gmt",
                "comment_type",
                "comment_approved",
                "comment_post_ID"
            ]
            .map(String::from)
            .into(),
        })
    );
    let read = tables
        .core_index("comments", "shop_idx_comment_type")
        .unwrap();
    assert_eq!(read.columns, ["comment_type"]);
    for (table, name) in [("posts", "shop_idx_comment_type"), ("comments", "shop_idx")] {
        assert_eq!(
            tables.core_index(table, name),
            Err(format!(
                "index {name} on {table} is not in the manifest's [database] core_indexes"
            ))
        );
    }
    let sixteen = vec!["a"; 16].join(",");
    assert_eq!(
        indexes(&[&format!("posts.p_{} ({sixteen})", "x".repeat(60))]).check(),
        Ok(())
    );
}

/// Anything but a new index of 1 to 16 named columns on a site's own
/// WordPress table is refused, before anything loads.
#[test]
fn what_core_indexes_refuse() {
    let shape = "is not table.name (column, ...)";
    let named = "is not named with lower case letters, digits and _";
    let core = "names one of WordPress's own indexes";
    let columns = "does not list 1 to 16 columns by name";
    let seventeen = vec!["a"; 17].join(",");
    let long = "x".repeat(65);
    let cases = [
        ("comments shop (comment_type)", shape),
        ("comments.shop comment_type", shape),
        ("comments.shop (comment_type", shape),
        ("comments.shop (comment_type) x", shape),
        (
            "shop_orders.shop (status)",
            "is not on a WordPress table of the site",
        ),
        (
            "blogs.shop (domain)",
            "is not on a WordPress table of the site",
        ),
        (
            "2_comments.shop (comment_type)",
            "is not on a WordPress table of the site",
        ),
        ("comments.Shop (comment_type)", named),
        ("comments.shop-idx (comment_type)", named),
        ("comments. (comment_type)", named),
        (&format!("comments.{long} (comment_type)"), named),
        ("comments.primary (comment_type)", core),
        ("comments.comment_post_id (comment_type)", core),
        ("posts.type_status_date (post_type)", core),
        ("users.user_email (user_email)", core),
        ("comments.shop ()", columns),
        ("comments.shop (comment_type,)", columns),
        ("comments.shop (comment_type(10))", columns),
        ("comments.shop (`comment_type`)", columns),
        (&format!("comments.shop (a{long})"), columns),
        (&format!("comments.shop ({seventeen})"), columns),
    ];
    for (declared, why) in cases {
        assert_eq!(
            indexes(&[declared]).check(),
            Err(format!("[database] core_indexes {declared:?} {why}"))
        );
    }
    assert_eq!(
        indexes(&[
            "comments.shop (comment_type)",
            "comments.shop (comment_date_gmt)"
        ])
        .check(),
        Err("[database] core_indexes declares shop on comments twice".into())
    );
    assert_eq!(
        indexes(&["comments.shop (comment_type)", "posts.shop (post_type)"]).check(),
        Ok(())
    );
}
