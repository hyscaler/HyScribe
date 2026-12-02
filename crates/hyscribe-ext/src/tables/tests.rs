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
            own(&["sitemeta"]),
            "sitemeta is WordPress's: [database] own names the extension's own",
        ),
        (own(&["2_posts"]), "2_posts names a network site's tables"),
        (own(&["12_log"]), "12_log names a network site's tables"),
        (
            write(&["comments"]),
            "comments is WordPress's: writing it is not served yet",
        ),
        (
            read(&["options"]),
            "options is WordPress's: reading it is not served yet",
        ),
        (
            read(&["users"]),
            "users is WordPress's: reading it is not served yet",
        ),
        (
            read(&["usermeta"]),
            "usermeta is WordPress's: reading it is not served yet",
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
            "links",
            "woo_orders",
        ]),
        write: set(&["other_log"]),
        personal: true,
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
            "zz",
        ]),
        write: set(&["w"]),
        personal: false,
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
}
