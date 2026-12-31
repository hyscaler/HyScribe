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
        indexes: set(&[]),
        alter: true,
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

/// `alter` is of the own tables: one at least, and the screen says what it
/// does.
#[test]
fn altering_needs_an_own_table() {
    let altering = |tables: Tables| Tables {
        alter: true,
        ..tables
    };
    let none = altering(read(&["log"])).check().unwrap_err();
    assert!(none.starts_with("[database] alter"), "{none}");
    assert_eq!(altering(own(&["log"])).check(), Ok(()));
    let listed = altering(own(&["log"])).listed()[5].clone();
    assert_eq!(listed.0, "Changes to its database tables");
    assert_eq!(listed.1, [ALTER]);
    assert!(own(&["log"]).listed()[5].1.is_empty());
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
        personal: false,
        alter: false,
        indexes: set(&[]),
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
    // A core table written warns that its markup goes unfiltered.
    let writing = Tables {
        write: set(&["comments", "links", "posts", "w"]),
        ..Tables::default()
    };
    assert_eq!(
        writing.listed()[2].1,
        [
            "comments: changes any comment's text and status, held and spam ones included, without the filtering of a comment's markup",
            "links",
            "posts: changes any post's content, title and status, drafts and private posts included, without the filtering of a post's markup",
            "w",
        ]
    );
}

fn indexes(names: &[&str]) -> Tables {
    Tables {
        indexes: set(names),
        ..Tables::default()
    }
}

#[test]
fn declared_indexes() {
    let tables = indexes(&[
        "comments.shop_a(comment_type)",
        "posts.shop_a(post_type,ID)",
    ]);
    assert_eq!(tables.check(), Ok(()));
    assert!(!tables.is_empty());
    let index = tables.index("posts.shop_a").unwrap();
    assert_eq!((index.table(), index.name()), ("posts", "shop_a"));
    for other in ["posts.shop_b", "shop_a", "terms.shop_a"] {
        let why = format!("{other} is not in the manifest's [database] indexes");
        assert_eq!(tables.index(other), Err(why));
    }
    assert_eq!(
        tables.listed()[4],
        (
            "Indexes it adds to WordPress's tables",
            vec![
                "comments.shop_a(comment_type)".to_string(),
                "posts.shop_a(post_type,ID)".to_string()
            ]
        )
    );
    for refused in ["log.a(b)", "comments.meta_key(comment_type)", "comments.a"] {
        let why = indexes(&[refused]).check().unwrap_err();
        let start = format!("[database] indexes {refused} is not table.name(column,column)");
        assert!(why.starts_with(&start), "{why}");
    }
    let twice = indexes(&["comments.a(comment_type)", "comments.a(user_id)"]);
    assert_eq!(
        twice.check(),
        Err("[database] indexes names comments.a(user_id) twice".into())
    );
    let many = |count: usize| {
        let names: Vec<String> = (0..count).map(|n| format!("posts.i{n}(ID)")).collect();
        indexes(&names.iter().map(String::as_str).collect::<Vec<_>>()).check()
    };
    assert_eq!(many(MAX_INDEXES), Ok(()));
    assert_eq!(
        many(MAX_INDEXES + 1),
        Err("[database] indexes takes at most 8".into())
    );
}
