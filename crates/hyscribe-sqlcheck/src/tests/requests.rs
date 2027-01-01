// SPDX-License-Identifier: AGPL-3.0-or-later

//! The privacy requests' rows of the posts table, which no grant reaches.

use super::common::{not_allowed, run};

/// The printed text and values of `sql`, which must pass.
fn printed(sql: &str) -> (String, Vec<String>) {
    let (_, printed, values) = run(sql, false).unwrap();
    (printed, values)
}

const MADE: &str = "a post type other than a literal of letters, digits, _ and - or user_request";

const REPLACED: &str = "REPLACE or ON DUPLICATE KEY UPDATE into the posts table by ID";

/// A row of every column of the posts, its type `kind`.
fn row(kind: &str) -> String {
    let mut values = vec!["0"; 23];
    values[20] = kind;
    values.join(", ")
}

#[test]
fn every_read_of_the_posts_leaves_the_requests_out() {
    for (sql, expected, values) in [
        (
            "SELECT ID FROM wp_posts",
            "SELECT `ID` FROM `wp_posts` WHERE (NOT (`wp_posts`.`post_type` <=> ?))",
            vec!["user_request"],
        ),
        // A table a LEFT JOIN pads takes it in its own ON.
        (
            "SELECT l.a FROM wp_log l LEFT JOIN wp_posts p ON p.ID = l.a",
            "SELECT `l`.`a` FROM `wp_log` AS `l` LEFT JOIN `wp_posts` AS `p` \
             ON ((`p`.`ID` = `l`.`a`) AND (NOT (`p`.`post_type` <=> ?)))",
            vec!["user_request"],
        ),
        // A RIGHT JOIN pads every relation before it: the lowest one that
        // pads the posts takes it.
        (
            "SELECT 1 FROM wp_log l RIGHT JOIN wp_posts p ON 1 RIGHT JOIN wp_shared s ON 1",
            "SELECT 1 FROM `wp_log` AS `l` RIGHT JOIN `wp_posts` AS `p` ON 1 \
             RIGHT JOIN `wp_shared` AS `s` ON (1 AND (NOT (`p`.`post_type` <=> ?)))",
            vec!["user_request"],
        ),
        (
            "SELECT 1 FROM wp_posts a JOIN wp_posts b ON a.ID = b.post_parent",
            "SELECT 1 FROM `wp_posts` AS `a` JOIN `wp_posts` AS `b` \
             ON (`a`.`ID` = `b`.`post_parent`) \
             WHERE ((NOT (`a`.`post_type` <=> ?)) AND (NOT (`b`.`post_type` <=> ?)))",
            vec!["user_request", "user_request"],
        ),
        (
            "SELECT x.ID FROM (SELECT ID FROM wp_posts) AS x",
            "SELECT `x`.`ID` FROM (SELECT `ID` FROM `wp_posts` \
             WHERE (NOT (`wp_posts`.`post_type` <=> ?))) AS `x`",
            vec!["user_request"],
        ),
        (
            "UPDATE wp_posts SET post_title = 'x' WHERE ID = 1",
            "UPDATE `wp_posts` SET `post_title` = ? \
             WHERE ((`ID` = 1) AND (NOT (`wp_posts`.`post_type` <=> ?)))",
            vec!["x", "user_request"],
        ),
        (
            "DELETE FROM wp_posts WHERE ID = 1",
            "DELETE FROM `wp_posts` WHERE ((`ID` = 1) AND (NOT (`wp_posts`.`post_type` <=> ?)))",
            vec!["user_request"],
        ),
        // A post copied keeps a type its read left out of the requests.
        (
            "INSERT INTO wp_posts (post_title, post_type) SELECT post_title, post_type FROM wp_posts",
            "INSERT INTO `wp_posts` (`post_title`, `post_type`) SELECT `post_title`, `post_type` \
             FROM `wp_posts` WHERE (NOT (`wp_posts`.`post_type` <=> ?))",
            vec!["user_request"],
        ),
    ] {
        let values: Vec<String> = values.into_iter().map(String::from).collect();
        assert_eq!(printed(sql), (expected.to_owned(), values), "{sql}");
    }
    let (locked, _) = printed("SELECT ID FROM wp_posts WHERE ID = 1 FOR UPDATE");
    assert!(
        locked.contains("WHERE ((`ID` = 1) AND (NOT (`wp_posts`.`post_type` <=> ?)))"),
        "{locked}"
    );
    let (inner, _) = printed("SELECT ID FROM wp_log WHERE a IN (SELECT ID FROM wp_posts)");
    assert!(
        inner.contains("(NOT (`wp_posts`.`post_type` <=> ?))"),
        "{inner}"
    );
    // An outer join without ON has nowhere to keep them out.
    for sql in [
        "SELECT 1 FROM wp_log LEFT JOIN wp_posts USING (ID)",
        "UPDATE wp_log l LEFT JOIN wp_posts p USING (ID) SET l.a = 1",
        "DELETE l FROM wp_log l LEFT JOIN wp_posts p USING (ID)",
        "DELETE FROM l USING wp_log l LEFT JOIN wp_posts p USING (ID)",
    ] {
        assert_eq!(
            run(sql, false),
            Err(not_allowed("an outer join over the posts table without ON")),
            "{sql}"
        );
    }
}

#[test]
fn no_write_gives_a_post_the_requests_type() {
    let made = not_allowed(MADE);
    let rows = format!("INSERT INTO wp_posts VALUES ({})", row("'user_request'"));
    for sql in [
        "UPDATE wp_posts SET post_type = 'user_request' WHERE ID = 1",
        "UPDATE wp_posts SET POST_TYPE = 'USER_REQUEST'",
        "UPDATE wp_posts SET post_type = 'user request'",
        "UPDATE wp_posts SET post_type = post_status",
        "UPDATE wp_log l JOIN wp_posts p ON 1 SET p.post_type = l.a",
        "INSERT INTO wp_posts SET post_title = 'a', post_type = 'user_request'",
        "INSERT INTO wp_posts (post_title, post_type) VALUES ('a', 'page'), ('b', 'user_request')",
        rows.as_str(),
        "INSERT INTO wp_posts VALUES (1)",
        "INSERT INTO wp_posts (post_title, post_type) SELECT l.a, l.post_type FROM wp_log l",
        "INSERT INTO wp_posts (post_title, post_type) SELECT post_title, post_type FROM wp_posts JOIN wp_log ON 1",
        "INSERT INTO wp_posts (post_title, post_type) SELECT p.post_title, p.post_title FROM wp_posts p",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', post_type",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', CONCAT('user_', 'request')",
        "INSERT INTO wp_posts (post_title, post_type) SELECT * FROM wp_log",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', x.y.post_type FROM wp_posts",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', 'page' UNION SELECT 'b', 'page'",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', 'user_request' AS t",
    ] {
        assert_eq!(run(sql, false), Err(made.clone()), "{sql}");
    }
    let replaced = not_allowed(REPLACED);
    let all = format!("REPLACE INTO wp_posts VALUES ({})", row("'post'"));
    for sql in [
        "REPLACE INTO wp_posts (ID, post_title) VALUES (5, 'a')",
        "REPLACE INTO wp_posts SET id = 5",
        all.as_str(),
        "INSERT INTO wp_posts (ID) VALUES (5) ON DUPLICATE KEY UPDATE post_title = 'x'",
    ] {
        assert_eq!(run(sql, false), Err(replaced.clone()), "{sql}");
    }
    let rows = format!("INSERT INTO wp_posts VALUES ({})", row("'post'"));
    for sql in [
        "UPDATE wp_posts SET post_type = 'shop_order' WHERE ID = 1",
        "UPDATE wp_posts SET post_type = 'wp-block'",
        "UPDATE wp_log l JOIN wp_posts p ON 1 SET l.post_type = 'user_request'",
        "INSERT INTO wp_posts SET ID = 5, post_type = 'page'",
        "INSERT INTO wp_posts (post_title) VALUES ('a')",
        "INSERT INTO wp_posts (post_title) SELECT 'a' UNION SELECT 'b'",
        "INSERT INTO wp_posts (post_title, post_type) VALUES ('a', 'page'), ('b', 'post')",
        rows.as_str(),
        "INSERT INTO wp_posts (post_title, post_type) SELECT p.post_title, p.post_type FROM wp_posts p JOIN wp_log l ON 1",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a', 'page'",
        "INSERT INTO wp_posts (post_title, post_type) SELECT 'a' AS t, 'page' AS u",
        "REPLACE INTO wp_posts (post_title) VALUES ('a')",
        "REPLACE INTO wp_posts SET post_title = 'a'",
        "INSERT INTO wp_posts (post_title) VALUES ('a') ON DUPLICATE KEY UPDATE post_title = 'b'",
        "INSERT INTO wp_log (post_type) VALUES ('user_request')",
    ] {
        let result = run(sql, false);
        assert!(result.is_ok(), "{sql}: {result:?}");
    }
}
