// SPDX-License-Identifier: AGPL-3.0-or-later

//! What the checker accepts, how it prints it, and its refusals by kind.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::common::{not_allowed, run, run_checked, scopes};
use crate::{Kind, Prepared, Refused, Value, prepare};

#[track_caller]
fn accepts(sql: &str, kind: Kind, printed: &str, params: &[&str]) {
    let params: Vec<String> = params.iter().map(|p| (*p).to_owned()).collect();
    assert_eq!(
        run(sql, false),
        Ok((kind, printed.to_owned(), params)),
        "{sql}"
    );
}

#[track_caller]
fn refuses(sql: &str, refusal: Refused) {
    assert_eq!(run(sql, false), Err(refusal), "{sql}");
}

#[test]
fn selects_print_with_names_backticked_and_values_bound() {
    use Kind::Select;
    accepts(
        "SELECT a, t.b AS c FROM wp_log t WHERE a = 'x' AND b <> \"y\" OR c IS NULL",
        Select,
        "SELECT `a`, `t`.`b` AS `c` FROM `wp_log` AS `t` WHERE (((`a` = ?) AND (`b` <> ?)) OR (`c` IS NULL))",
        &["x", "y"],
    );
    accepts(
        "select SQL_CALC_FOUND_ROWS DISTINCT l.* FROM wp_posts AS p USE INDEX (type_status_date) INNER JOIN wp_log l ON p.ID = l.post_id LEFT JOIN (SELECT 1 AS x) d ON 1 LEFT OUTER JOIN wp_terms USING (term_id) RIGHT JOIN wp_other o ON o.a = 1 RIGHT OUTER JOIN wp_shared s ON s.a = 1 CROSS JOIN wp_log_meta STRAIGHT_JOIN wp_links k ON k.a = p.b JOIN wp_log l2 WHERE 1 GROUP BY p.ID HAVING COUNT(*) > 1 ORDER BY 2 DESC, p.post_date ASC LIMIT 5, 10",
        Select,
        "SELECT DISTINCT SQL_CALC_FOUND_ROWS `l`.* FROM `wp_posts` AS `p` USE INDEX (`type_status_date`) INNER JOIN `wp_log` AS `l` ON (`p`.`ID` = `l`.`post_id`) LEFT JOIN (SELECT 1 AS `x`) AS `d` ON 1 LEFT OUTER JOIN `wp_terms` USING (`term_id`) RIGHT JOIN `wp_other` AS `o` ON ((`o`.`a` = 1) AND (NOT (`p`.`post_type` <=> ?))) RIGHT OUTER JOIN `wp_shared` AS `s` ON (`s`.`a` = 1) CROSS JOIN `wp_log_meta` STRAIGHT_JOIN `wp_links` AS `k` ON (`k`.`a` = `p`.`b`) JOIN `wp_log` AS `l2` WHERE 1 GROUP BY `p`.`ID` HAVING (COUNT(*) > 1) ORDER BY 2 DESC, `p`.`post_date` ASC LIMIT 5, 10",
        &["user_request"],
    );
    accepts(
        "SELECT a FROM wp_log, wp_posts IGNORE KEY FOR ORDER BY (k1, k2) FORCE INDEX FOR JOIN (k) USE KEY FOR GROUP BY () LIMIT 10 OFFSET 5",
        Select,
        "SELECT `a` FROM `wp_log`, `wp_posts` IGNORE KEY FOR ORDER BY (`k1`, `k2`) FORCE INDEX FOR JOIN (`k`) USE KEY FOR GROUP BY () WHERE (NOT (`wp_posts`.`post_type` <=> ?)) LIMIT 10 OFFSET 5",
        &["user_request"],
    );
    accepts(
        "WITH c AS (SELECT 1), d AS (SELECT * FROM c) SELECT * FROM d UNION ALL SELECT 2 UNION DISTINCT (SELECT 3 LIMIT 1) UNION SELECT 4",
        Select,
        "WITH `c` AS (SELECT 1), `d` AS (SELECT * FROM `c`) SELECT * FROM `d` UNION ALL SELECT 2 UNION DISTINCT (SELECT 3 LIMIT 1) UNION SELECT 4",
        &[],
    );
    accepts("SELECT FOUND_ROWS(); ", Select, "SELECT FOUND_ROWS()", &[]);
    accepts(
        "SELECT `select`, `$x`, 1abc FROM `wp_log`",
        Select,
        "SELECT `select`, `$x`, `1abc` FROM `wp_log`",
        &[],
    );
}

#[test]
fn literals_are_bound_and_numbers_canonical() {
    accepts(
        "SELECT 'it''s', \"q\\\"x\", '50\\%', 'a' 'b', '', 1e3, .5, 1., 007, 1.50e1, 1.5e-3, 0.0, 1E+2, TRUE, FALSE, NULL",
        Kind::Select,
        "SELECT ?, ?, ?, ?, ?, 1e3, 0.5, 1, 7, 1.50e1, 1.5e-3, 0.0, 1e2, TRUE, FALSE, NULL",
        &["it's", "q\"x", "50\\%", "ab", ""],
    );
    accepts("SELECT 1e64", Kind::Select, "SELECT 1e64", &[]);
    refuses("SELECT 1e65", not_allowed("the number 1e65"));
    // Values keep their order in the text, also where the walk meets them
    // in another order (FROM before the select list).
    accepts(
        "SELECT 'a', d.x FROM (SELECT 'b' AS x) d WHERE 'c'",
        Kind::Select,
        "SELECT ?, `d`.`x` FROM (SELECT ? AS `x`) AS `d` WHERE ?",
        &["a", "b", "c"],
    );
}

#[test]
fn expressions_print_parenthesized() {
    let cases = [
        ("a + INTERVAL 1 DAY", "(`a` + INTERVAL 1 DAY)"),
        ("a - INTERVAL '1' MONTH", "(`a` - INTERVAL ? MONTH)"),
        (
            "DATE_ADD(a, INTERVAL 2 MICROSECOND), DATE_SUB(a, INTERVAL 1 SECOND), a + INTERVAL 1 MINUTE, a + INTERVAL 1 HOUR, a + INTERVAL 1 WEEK, a + INTERVAL 1 QUARTER, a + INTERVAL 1 YEAR",
            "DATE_ADD(`a`, INTERVAL 2 MICROSECOND), DATE_SUB(`a`, INTERVAL 1 SECOND), (`a` + INTERVAL 1 MINUTE), (`a` + INTERVAL 1 HOUR), (`a` + INTERVAL 1 WEEK), (`a` + INTERVAL 1 QUARTER), (`a` + INTERVAL 1 YEAR)",
        ),
        (
            "MATCH (a, t.b) AGAINST ('x' IN BOOLEAN MODE)",
            "(MATCH (`a`, `t`.`b`) AGAINST (? IN BOOLEAN MODE))",
        ),
        ("MATCH (a) AGAINST ('x')", "(MATCH (`a`) AGAINST (?))"),
        (
            "MATCH (a) AGAINST ('x' IN NATURAL LANGUAGE MODE)",
            "(MATCH (`a`) AGAINST (? IN NATURAL LANGUAGE MODE))",
        ),
        (
            "MATCH (a) AGAINST ('x' IN NATURAL LANGUAGE MODE WITH QUERY EXPANSION)",
            "(MATCH (`a`) AGAINST (? IN NATURAL LANGUAGE MODE WITH QUERY EXPANSION))",
        ),
        (
            "MATCH (a) AGAINST ('x' WITH QUERY EXPANSION)",
            "(MATCH (`a`) AGAINST (? WITH QUERY EXPANSION))",
        ),
        ("a REGEXP 'x'", "(`a` REGEXP ?)"),
        ("a NOT REGEXP 'x'", "(`a` NOT REGEXP ?)"),
        ("a RLIKE 'x'", "(`a` RLIKE ?)"),
        ("a LIKE 'x' ESCAPE '!'", "(`a` LIKE ? ESCAPE ?)"),
        ("a NOT LIKE 'x'", "(`a` NOT LIKE ?)"),
        ("a COLLATE utf8mb4_bin", "(`a` COLLATE `utf8mb4_bin`)"),
        (
            "a DIV 2, a % 2, a / 2, a * 2",
            "(`a` DIV 2), (`a` % 2), (`a` / 2), (`a` * 2)",
        ),
        (
            "-a, NOT a, - - 1, -(1), 1 - -1",
            "(-`a`), (NOT `a`), (-(-1)), (-1), (1 - (-1))",
        ),
        (
            "a IS NULL, a IS NOT NULL",
            "(`a` IS NULL), (`a` IS NOT NULL)",
        ),
        (
            "a IN (1, 2), a NOT IN (SELECT 1)",
            "(`a` IN (1, 2)), (`a` NOT IN (SELECT 1))",
        ),
        (
            "a BETWEEN 1 AND 2, a NOT BETWEEN 1 AND 2",
            "(`a` BETWEEN 1 AND 2), (`a` NOT BETWEEN 1 AND 2)",
        ),
        (
            "EXISTS (SELECT 1), NOT EXISTS (SELECT 1)",
            "(EXISTS (SELECT 1)), (NOT EXISTS (SELECT 1))",
        ),
        ("(SELECT 1)", "(SELECT 1)"),
        (
            "CASE WHEN a THEN 1 WHEN b THEN 2 ELSE 3 END, CASE a WHEN 1 THEN 2 END",
            "(CASE WHEN `a` THEN 1 WHEN `b` THEN 2 ELSE 3 END), (CASE `a` WHEN 1 THEN 2 END)",
        ),
        (
            "a <=> b, a XOR b, a >= 1, a <= 1, a > 1, a < 1, a != 1, a & 1, a | 2, a ^ 3",
            "(`a` <=> `b`), (`a` XOR `b`), (`a` >= 1), (`a` <= 1), (`a` > 1), (`a` < 1), (`a` <> 1), (`a` & 1), (`a` | 2), (`a` ^ 3)",
        ),
        (
            "CAST(a AS UNSIGNED), CAST(a AS SIGNED), CAST(a AS SIGNED INTEGER), CAST(a AS UNSIGNED INTEGER), CAST(a AS CHAR), CAST(a AS CHAR(5)), CAST(a AS DATE), CAST(a AS DATETIME), CAST(a AS DATETIME(6)), CAST(a AS TIME), CAST(a AS TIME(3)), CAST(a AS DECIMAL), CAST(a AS DECIMAL(5)), CAST(a AS DECIMAL(10,2)), CONVERT(a, UNSIGNED)",
            "CAST(`a` AS UNSIGNED), CAST(`a` AS SIGNED), CAST(`a` AS SIGNED INTEGER), CAST(`a` AS UNSIGNED INTEGER), CAST(`a` AS CHAR), CAST(`a` AS CHAR(5)), CAST(`a` AS DATE), CAST(`a` AS DATETIME), CAST(`a` AS DATETIME(6)), CAST(`a` AS TIME), CAST(`a` AS TIME(3)), CAST(`a` AS DECIMAL), CAST(`a` AS DECIMAL(5)), CAST(`a` AS DECIMAL(10,2)), CONVERT(`a`, UNSIGNED)",
        ),
        (
            "SUBSTRING(a, 1, 2), SUBSTRING(a FROM 1 FOR 2), SUBSTRING(a FROM 2), SUBSTR(a, 2)",
            "SUBSTRING(`a`, 1, 2), SUBSTRING(`a` FROM 1 FOR 2), SUBSTRING(`a` FROM 2), SUBSTRING(`a`, 2)",
        ),
        (
            "TRIM(a), TRIM(BOTH 'x' FROM a), TRIM(LEADING 'w' FROM a), TRIM(TRAILING 'y' FROM a), TRIM('z' FROM a)",
            "TRIM(`a`), TRIM(BOTH ? FROM `a`), TRIM(LEADING ? FROM `a`), TRIM(TRAILING ? FROM `a`), TRIM(? FROM `a`)",
        ),
        ("CEIL(a), FLOOR(a)", "CEIL(`a`), FLOOR(`a`)"),
        (
            "CURRENT_TIMESTAMP, current_timestamp(), now(), Count(*), COUNT(DISTINCT a, b), SUM(DISTINCT a)",
            "CURRENT_TIMESTAMP, CURRENT_TIMESTAMP(), NOW(), COUNT(*), COUNT(DISTINCT `a`, `b`), SUM(DISTINCT `a`)",
        ),
        (
            "GROUP_CONCAT(DISTINCT a ORDER BY b DESC, c)",
            "GROUP_CONCAT(DISTINCT `a` ORDER BY `b` DESC, `c`)",
        ),
        (
            "TIMESTAMPDIFF(day, a, b), TIMESTAMPDIFF(MICROSECOND, a, b)",
            "TIMESTAMPDIFF(DAY, `a`, `b`), TIMESTAMPDIFF(MICROSECOND, `a`, `b`)",
        ),
        (
            "IF(a, 1, 2), IFNULL(a, 0), NULLIF(a, 0), COALESCE(a, b), GREATEST(a, b), LEAST(a, b), FIELD(a, 'x'), FIND_IN_SET(a, b)",
            "IF(`a`, 1, 2), IFNULL(`a`, 0), NULLIF(`a`, 0), COALESCE(`a`, `b`), GREATEST(`a`, `b`), LEAST(`a`, `b`), FIELD(`a`, ?), FIND_IN_SET(`a`, `b`)",
        ),
        (
            "CONCAT(a, b), CONCAT_WS(a, b), LENGTH(a), CHAR_LENGTH(a), LOWER(a), UPPER(a), SUBSTRING_INDEX(a, b, 1), LEFT(a, 1), RIGHT(a, 1), LTRIM(a), RTRIM(a), REPLACE(a, b, c), LOCATE(a, b), INSTR(a, b), LPAD(a, 2, b), RPAD(a, 2, b), REVERSE(a)",
            "CONCAT(`a`, `b`), CONCAT_WS(`a`, `b`), LENGTH(`a`), CHAR_LENGTH(`a`), LOWER(`a`), UPPER(`a`), SUBSTRING_INDEX(`a`, `b`, 1), LEFT(`a`, 1), RIGHT(`a`, 1), LTRIM(`a`), RTRIM(`a`), REPLACE(`a`, `b`, `c`), LOCATE(`a`, `b`), INSTR(`a`, `b`), LPAD(`a`, 2, `b`), RPAD(`a`, 2, `b`), REVERSE(`a`)",
        ),
        (
            "ABS(a), ROUND(a, 2), TRUNCATE(a, 1), MOD(a, 2), RAND(), CURDATE(), UTC_TIMESTAMP(), DATE(a), DATE_FORMAT(a, b), DATEDIFF(a, b), UNIX_TIMESTAMP(a), FROM_UNIXTIME(a)",
            "ABS(`a`), ROUND(`a`, 2), TRUNCATE(`a`, 1), MOD(`a`, 2), RAND(), CURDATE(), UTC_TIMESTAMP(), DATE(`a`), DATE_FORMAT(`a`, `b`), DATEDIFF(`a`, `b`), UNIX_TIMESTAMP(`a`), FROM_UNIXTIME(`a`)",
        ),
        (
            "STR_TO_DATE(a, '%Y-%m-%d %H:%i:%s'), CONVERT_TZ(a, '+00:00', '+05:30'), CONVERT_TZ(a, b, 'Europe/Paris')",
            "STR_TO_DATE(`a`, ?), CONVERT_TZ(`a`, ?, ?), CONVERT_TZ(`a`, `b`, ?)",
        ),
        (
            "YEAR(a), MONTH(a), DAY(a), DAYOFMONTH(a), HOUR(a), MINUTE(a), SECOND(a), WEEK(a), YEARWEEK(a), AVG(a), MIN(a), MAX(a), MD5(a), SHA1(a), SHA2(a, 256), UUID(), JSON_EXTRACT(a, b), JSON_UNQUOTE(a), JSON_CONTAINS(a, b), ROW_COUNT(), LAST_INSERT_ID()",
            "YEAR(`a`), MONTH(`a`), DAY(`a`), DAYOFMONTH(`a`), HOUR(`a`), MINUTE(`a`), SECOND(`a`), WEEK(`a`), YEARWEEK(`a`), AVG(`a`), MIN(`a`), MAX(`a`), MD5(`a`), SHA1(`a`), SHA2(`a`, 256), UUID(), JSON_EXTRACT(`a`, `b`), JSON_UNQUOTE(`a`), JSON_CONTAINS(`a`, `b`), ROW_COUNT(), LAST_INSERT_ID()",
        ),
    ];
    for (expr, printed) in cases {
        let sql = format!("SELECT {expr} FROM wp_log");
        let result = run(&sql, false);
        let Ok((Kind::Select, text, _)) = result else {
            panic!("{sql}: {result:?}");
        };
        assert_eq!(text, format!("SELECT {printed} FROM `wp_log`"), "{sql}");
    }
}

#[test]
fn writes_name_their_targets() {
    accepts(
        "INSERT INTO wp_log (a, b) VALUES (1, 'x'), (2, 'y') ON DUPLICATE KEY UPDATE b = VALUES(b), a = a + 1",
        Kind::Insert,
        "INSERT INTO `wp_log` (`a`, `b`) VALUES (1, ?), (2, ?) ON DUPLICATE KEY UPDATE `b` = VALUES(`b`), `a` = (`a` + 1)",
        &["x", "y"],
    );
    accepts(
        "INSERT wp_log VALUE (1)",
        Kind::Insert,
        "INSERT INTO `wp_log` VALUES (1)",
        &[],
    );
    accepts(
        "INSERT IGNORE INTO wp_shared SET a = 1, b = 'z'",
        Kind::Insert,
        "INSERT IGNORE INTO `wp_shared` SET `a` = 1, `b` = ?",
        &["z"],
    );
    accepts(
        "INSERT INTO wp_log (a) SELECT ID FROM wp_posts WHERE post_status = 'publish'",
        Kind::Insert,
        "INSERT INTO `wp_log` (`a`) SELECT `ID` FROM `wp_posts` WHERE ((`post_status` = ?) AND (NOT (`wp_posts`.`post_type` <=> ?)))",
        &["publish", "user_request"],
    );
    accepts(
        "REPLACE INTO wp_log (a) VALUES (1)",
        Kind::Replace,
        "REPLACE INTO `wp_log` (`a`) VALUES (1)",
        &[],
    );
    accepts(
        "UPDATE wp_log SET a = a + 1 WHERE b = 2 ORDER BY c DESC LIMIT 3",
        Kind::Update,
        "UPDATE `wp_log` SET `a` = (`a` + 1) WHERE (`b` = 2) ORDER BY `c` DESC LIMIT 3",
        &[],
    );
    accepts(
        "UPDATE wp_log l SET l.a = 1",
        Kind::Update,
        "UPDATE `wp_log` AS `l` SET `l`.`a` = 1",
        &[],
    );
    accepts(
        "UPDATE wp_log l JOIN wp_posts p ON l.a = p.ID JOIN wp_shared s ON 1 SET l.b = p.post_title, s.c = 'x'",
        Kind::Update,
        "UPDATE `wp_log` AS `l` JOIN `wp_posts` AS `p` ON (`l`.`a` = `p`.`ID`) JOIN `wp_shared` AS `s` ON 1 SET `l`.`b` = `p`.`post_title`, `s`.`c` = ? WHERE (NOT (`p`.`post_type` <=> ?))",
        &["x", "user_request"],
    );
    accepts(
        "DELETE FROM wp_log WHERE a = 1 ORDER BY b LIMIT 2",
        Kind::Delete,
        "DELETE FROM `wp_log` WHERE (`a` = 1) ORDER BY `b` LIMIT 2",
        &[],
    );
    accepts(
        "DELETE l FROM wp_log l JOIN wp_posts p ON l.a = p.ID WHERE p.post_status = 'trash'",
        Kind::Delete,
        "DELETE `l` FROM `wp_log` AS `l` JOIN `wp_posts` AS `p` ON (`l`.`a` = `p`.`ID`) WHERE ((`p`.`post_status` = ?) AND (NOT (`p`.`post_type` <=> ?)))",
        &["trash", "user_request"],
    );
    accepts(
        "DELETE l, m FROM wp_log l JOIN wp_log_meta m ON l.a = m.a",
        Kind::Delete,
        "DELETE `l`, `m` FROM `wp_log` AS `l` JOIN `wp_log_meta` AS `m` ON (`l`.`a` = `m`.`a`)",
        &[],
    );
    accepts(
        "DELETE FROM wp_log, wp_shared USING wp_log JOIN wp_shared ON 1 JOIN wp_posts ON 1",
        Kind::Delete,
        "DELETE FROM `wp_log`, `wp_shared` USING `wp_log` JOIN `wp_shared` ON 1 JOIN `wp_posts` ON 1 WHERE (NOT (`wp_posts`.`post_type` <=> ?))",
        &["user_request"],
    );
    accepts(
        "TRUNCATE wp_log",
        Kind::Truncate,
        "TRUNCATE TABLE `wp_log`",
        &[],
    );
    accepts(
        "TRUNCATE TABLE wp_log_meta",
        Kind::Truncate,
        "TRUNCATE TABLE `wp_log_meta`",
        &[],
    );
}

#[test]
fn grants_decide_reads_writes_and_truncates() {
    let table = |name: &str| Refused::Table(name.to_owned());
    for read in ["wp_posts", "wp_comments", "wp_other", "wp_shared", "wp_log"] {
        assert!(
            run(&format!("SELECT 1 FROM {read}"), false).is_ok(),
            "{read}"
        );
    }
    for unread in [
        "wp_sitemeta",
        "wp_blogs",
        "wp_2_posts",
        "wp_hyscribe_state",
        "posts",
        "xwp_posts",
        "WP_POSTS",
    ] {
        refuses(&format!("SELECT 1 FROM {unread}"), table(unread));
    }
    // Whole core tables are written where granted, never truncated.
    accepts(
        "INSERT INTO wp_links VALUES (1)",
        Kind::Insert,
        "INSERT INTO `wp_links` VALUES (1)",
        &[],
    );
    refuses("UPDATE wp_comments SET a = 1", table("wp_comments"));
    refuses("DELETE FROM wp_other", table("wp_other"));
    refuses("TRUNCATE wp_posts", table("wp_posts"));
    refuses("TRUNCATE wp_options", table("wp_options"));
    refuses("TRUNCATE wp_shared", table("wp_shared"));
    refuses("TRUNCATE wp_links", table("wp_links"));
    accepts(
        "UPDATE wp_shared SET a = 1",
        Kind::Update,
        "UPDATE `wp_shared` SET `a` = 1",
        &[],
    );
    // The table written, not only the first.
    refuses(
        "UPDATE wp_log l JOIN wp_other o SET o.a = 1",
        table("wp_other"),
    );
    refuses("DELETE o FROM wp_log l JOIN wp_other o", table("wp_other"));
    refuses(
        "DELETE FROM wp_other USING wp_log JOIN wp_other",
        table("wp_other"),
    );
    refuses(
        "UPDATE wp_log l JOIN wp_shared s SET a = 1",
        not_allowed("an unqualified column in a multiple-table UPDATE"),
    );
    let derived = "a write to a derived table, a WITH name or an unknown alias";
    refuses(
        "UPDATE wp_log l JOIN (SELECT 1 AS a) d SET d.a = 1",
        not_allowed(derived),
    );
    refuses(
        "UPDATE wp_log l JOIN wp_shared s SET x.a = 1",
        not_allowed(derived),
    );
    refuses("UPDATE (SELECT 1 AS a) d SET a = 1", not_allowed(derived));
    refuses(
        "DELETE x FROM wp_log l JOIN wp_shared s",
        not_allowed(derived),
    );
    refuses(
        "DELETE FROM d USING wp_log l JOIN (SELECT 1 AS a) d",
        not_allowed(derived),
    );
    refuses(
        "DELETE FROM (SELECT 1 AS a) d",
        not_allowed("a write to a derived table, a WITH name or an unknown alias"),
    );
    refuses(
        "WITH c AS (SELECT 1) DELETE FROM c",
        not_allowed("DELETE FROM c"),
    );
    refuses(
        "DELETE FROM wp_log, wp_shared",
        not_allowed("a DELETE of several tables without naming them"),
    );
    refuses(
        "DELETE FROM wp_log JOIN wp_shared",
        not_allowed("a DELETE of several tables without naming them"),
    );
    refuses(
        "DELETE FROM wp_log AS l USING wp_log l",
        not_allowed("a DELETE target other than a table name"),
    );
}

#[test]
fn personal_columns_hide_without_the_grant() {
    let personal = |name: &str| Refused::Personal(name.to_owned());
    accepts(
        "SELECT * FROM wp_comments",
        Kind::Select,
        "SELECT `wp_comments`.`comment_ID`, `wp_comments`.`comment_post_ID`, `wp_comments`.`comment_author`, `wp_comments`.`comment_author_url`, `wp_comments`.`comment_date`, `wp_comments`.`comment_date_gmt`, `wp_comments`.`comment_content`, `wp_comments`.`comment_karma`, `wp_comments`.`comment_approved`, `wp_comments`.`comment_type`, `wp_comments`.`comment_parent`, `wp_comments`.`user_id` FROM `wp_comments`",
        &[],
    );
    accepts(
        "SELECT c.*, p.ID, p.* FROM wp_comments c JOIN wp_posts p ON c.comment_post_ID = p.ID",
        Kind::Select,
        "SELECT `c`.`comment_ID`, `c`.`comment_post_ID`, `c`.`comment_author`, `c`.`comment_author_url`, `c`.`comment_date`, `c`.`comment_date_gmt`, `c`.`comment_content`, `c`.`comment_karma`, `c`.`comment_approved`, `c`.`comment_type`, `c`.`comment_parent`, `c`.`user_id`, `p`.`ID`, `p`.`ID`, `p`.`post_author`, `p`.`post_date`, `p`.`post_date_gmt`, `p`.`post_content`, `p`.`post_title`, `p`.`post_excerpt`, `p`.`post_status`, `p`.`comment_status`, `p`.`ping_status`, `p`.`post_name`, `p`.`to_ping`, `p`.`pinged`, `p`.`post_modified`, `p`.`post_modified_gmt`, `p`.`post_content_filtered`, `p`.`post_parent`, `p`.`guid`, `p`.`menu_order`, `p`.`post_type`, `p`.`post_mime_type`, `p`.`comment_count` FROM `wp_comments` AS `c` JOIN `wp_posts` AS `p` ON (`c`.`comment_post_ID` = `p`.`ID`) WHERE (NOT (`p`.`post_type` <=> ?))",
        &["user_request"],
    );
    accepts(
        "SELECT * FROM wp_comments, wp_log l",
        Kind::Select,
        "SELECT `wp_comments`.`comment_ID`, `wp_comments`.`comment_post_ID`, `wp_comments`.`comment_author`, `wp_comments`.`comment_author_url`, `wp_comments`.`comment_date`, `wp_comments`.`comment_date_gmt`, `wp_comments`.`comment_content`, `wp_comments`.`comment_karma`, `wp_comments`.`comment_approved`, `wp_comments`.`comment_type`, `wp_comments`.`comment_parent`, `wp_comments`.`user_id`, `l`.* FROM `wp_comments`, `wp_log` AS `l`",
        &[],
    );
    refuses(
        "SELECT * FROM wp_log l JOIN wp_comments USING (comment_ID)",
        personal("*"),
    );
    refuses(
        "SELECT post_password FROM wp_posts",
        personal("post_password"),
    );
    refuses(
        "SELECT ID FROM wp_posts WHERE POST_PASSWORD <> ''",
        personal("POST_PASSWORD"),
    );
    // Each table's own: a commenter's address column read from posts is
    // the server's error, not a leak.
    accepts(
        "SELECT ID FROM wp_posts WHERE comment_author_email = 'x'",
        Kind::Select,
        "SELECT `ID` FROM `wp_posts` WHERE ((`comment_author_email` = ?) AND (NOT (`wp_posts`.`post_type` <=> ?)))",
        &["x", "user_request"],
    );
    refuses(
        "SELECT comment_author_email FROM wp_comments",
        personal("comment_author_email"),
    );
    // A column of that name elsewhere is no one's address.
    accepts(
        "SELECT comment_author_email FROM wp_log",
        Kind::Select,
        "SELECT `comment_author_email` FROM `wp_log`",
        &[],
    );
    accepts(
        "SELECT * FROM wp_log",
        Kind::Select,
        "SELECT * FROM `wp_log`",
        &[],
    );
    // With the grant, the table reads whole.
    let grant = run(
        "SELECT * FROM wp_comments, wp_posts WHERE comment_author_IP = 'x'",
        true,
    );
    assert_eq!(
        grant,
        Ok((
            Kind::Select,
            "SELECT * FROM `wp_comments`, `wp_posts` WHERE ((`comment_author_IP` = ?) AND (NOT (`wp_posts`.`post_type` <=> ?)))".into(),
            vec!["x".into(), "user_request".into()]
        ))
    );
    let grant = run("SELECT c.* FROM wp_comments c", true);
    assert_eq!(
        grant,
        Ok((
            Kind::Select,
            "SELECT `c`.* FROM `wp_comments` AS `c`".into(),
            Vec::new()
        ))
    );
}

#[test]
fn kinds_clauses_and_nodes_outside_the_allowlist_are_refused() {
    let invalid = |sql: &str| {
        let result = run(sql, false);
        assert!(
            matches!(result, Err(Refused::Invalid(_))),
            "{sql}: {result:?}"
        );
    };
    for sql in [
        "",
        ";",
        "SELECT 1; SELECT 2",
        "SELECT a MOD 2",
        "SELECT 'unterminated",
        "SELECT INTERVAL 1 DAY_HOUR",
    ] {
        invalid(sql);
    }
    let cases = [
        ("SHOW TABLES", "SHOW TABLES"),
        ("SELECT a INTO @v FROM wp_log", "INTO"),
        ("SELECT a FROM wp_log INTO OUTFILE '/tmp/x'", "sql"),
        ("WITH RECURSIVE c AS (SELECT 1) SELECT 1", "WITH RECURSIVE"),
        ("SELECT 1 INTERSECT SELECT 2", "SELECT 1 INTERSECT SELECT 2"),
        ("SELECT 1 UNION ALL BY NAME SELECT 2", "ALL BY NAME"),
        (
            "SELECT HIGH_PRIORITY a FROM wp_log",
            "a SELECT modifier other than SQL_CALC_FOUND_ROWS",
        ),
        (
            "SELECT SQL_NO_CACHE a FROM wp_log",
            "a SELECT modifier other than SQL_CALC_FOUND_ROWS",
        ),
        ("SELECT a FROM wp_log PARTITION (p0)", "PARTITION"),
        (
            "SELECT a FROM wp_log GROUP BY a WITH ROLLUP",
            "GROUP BY a WITH ROLLUP",
        ),
        ("SELECT a FROM wp_log NATURAL JOIN wp_shared", "NATURAL"),
        ("SELECT a FROM wp_log OFFSET 1", " OFFSET 1"),
        (
            "SELECT GROUP_CONCAT(a SEPARATOR ',') FROM wp_log",
            "SEPARATOR ','",
        ),
        (
            "SELECT COUNT(ALL a) FROM wp_log",
            "ALL or DISTINCT in this function",
        ),
        (
            "SELECT CONCAT(DISTINCT a) FROM wp_log",
            "ALL or DISTINCT in this function",
        ),
        ("SELECT CONCAT(*) FROM wp_log", "*"),
        ("SELECT COUNT(t.*) FROM wp_log t", "t.*"),
        ("SELECT CONCAT(a ORDER BY a) FROM wp_log", "ORDER BY a"),
        ("SELECT FOUND_ROWS(1)", "an argument to this function"),
        ("SELECT LAST_INSERT_ID(5)", "an argument to this function"),
        (
            "SELECT TIMESTAMPDIFF(FORTNIGHT, a, b) FROM wp_log",
            "this TIMESTAMPDIFF unit",
        ),
        (
            "SELECT TIMESTAMPDIFF('DAY', a, b) FROM wp_log",
            "this TIMESTAMPDIFF unit",
        ),
        ("SELECT UNIX_TIMESTAMP(1e65) FROM wp_log", "the number 1e65"),
        ("SELECT `COUNT`(a) FROM wp_log", "a quoted function name"),
        (
            "SELECT COUNT(*) OVER () FROM wp_log",
            "a window, filter or ODBC function",
        ),
        ("SELECT VALUES(a) FROM wp_log", "the function VALUES"),
        (
            "SELECT CONVERT(a USING utf8) FROM wp_log",
            "CONVERT(a USING utf8)",
        ),
        ("SELECT CAST(a AS BINARY) FROM wp_log", "BINARY"),
        ("SELECT CONVERT(a, BINARY) FROM wp_log", "BINARY"),
        (
            "DELETE l FROM wp_log USING wp_log l",
            "DELETE with both a table list and USING",
        ),
        (
            "DELETE FROM (SELECT 1) AS d USING wp_log",
            "a DELETE target other than a table name",
        ),
        (
            "DELETE FROM wp_log JOIN wp_shared ON 1 USING wp_log",
            "a DELETE target other than a table name",
        ),
        ("SELECT CAST(a AS JSON) FROM wp_log", "JSON"),
        ("SELECT CEIL(a TO DAY) FROM wp_log", "CEIL(a TO DAY)"),
        (
            "SELECT POSITION('a' IN b) FROM wp_log",
            "POSITION('a' IN b)",
        ),
        (
            "SELECT EXTRACT(DAY FROM a) FROM wp_log",
            "EXTRACT(DAY FROM a)",
        ),
        ("SELECT DATE '2020-01-01'", "DATE '2020-01-01'"),
        ("SELECT a IS TRUE FROM wp_log", "a IS TRUE"),
        ("SELECT (1, 2)", "(1, 2)"),
        ("SELECT ~a FROM wp_log", "the token ~"),
        (
            "SELECT a + INTERVAL 1 DECADE FROM wp_log",
            "this INTERVAL unit",
        ),
        ("SELECT a FROM wp_log WHERE a IN ()", "sql"),
        ("SELECT x.y.z FROM wp_log", "a name of more than two parts"),
        (
            "SELECT 1 FROM (SELECT 1)",
            "a derived table without an alias",
        ),
        (
            "SELECT 1 FROM (wp_log JOIN wp_shared)",
            "(wp_log JOIN wp_shared)",
        ),
        ("SELECT 1 FROM wp_log t (a)", "alias columns"),
        (
            "SELECT a FROM wp_log ORDER BY a NULLS FIRST",
            "NULLS FIRST or WITH FILL",
        ),
        ("INSERT INTO wp_log VALUES (1) RETURNING a", "RETURNING"),
        (
            "INSERT LOW_PRIORITY INTO wp_log VALUES (1)",
            "LOW_PRIORITY, DELAYED or HIGH_PRIORITY",
        ),
        (
            "INSERT DELAYED INTO wp_log VALUES (1)",
            "LOW_PRIORITY, DELAYED or HIGH_PRIORITY",
        ),
        (
            "INSERT INTO wp_log VALUES (1) AS new ON DUPLICATE KEY UPDATE a = new.a",
            "an INSERT clause of another dialect",
        ),
        ("INSERT INTO wp_log VALUES ROW(1)", "ROW()"),
        (
            "INSERT INTO wp_log SELECT * FROM (VALUES ROW(1)) v",
            "VALUES ROW(1)",
        ),
        (
            "INSERT INTO wp_log (a, b) VALUES (1, 2) ON DUPLICATE KEY UPDATE (a, b) = (1, 2)",
            "a tuple assignment",
        ),
        (
            "INSERT INTO wp_log.x VALUES (1)",
            "a qualified or computed name",
        ),
        ("UPDATE wp_log SET a = 1 RETURNING a", "RETURNING"),
        ("DELETE FROM wp_log RETURNING a", "RETURNING"),
        (
            "TRUNCATE wp_log, wp_log_meta",
            "TRUNCATE of other than one table",
        ),
        ("TRUNCATE TABLE IF EXISTS wp_log", "a TRUNCATE option"),
        ("SELECT a FROM wp_log WHERE a LIKE ANY ('x')", "LIKE ANY"),
        (
            "SELECT 1 FROM wp_log t1 JOIN LATERAL (SELECT 1) d",
            "LATERAL",
        ),
        (
            "SELECT 1 FROM wp_log t1 FULL OUTER JOIN wp_shared t2 ON 1",
            "this join",
        ),
        (
            "SELECT a FROM wp_log WINDOW w AS (PARTITION BY a)",
            "a SELECT clause of another dialect",
        ),
        ("SELECT a FROM wp_log ORDER BY a LIMIT 1 BY a", "sql"),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(sql, what)| {
            let result = run(sql, false);
            match &result {
                Err(Refused::NotAllowed(message)) if message == what => None,
                Err(Refused::Invalid(_)) if *what == "sql" => None,
                _ => Some(format!("{sql}: {result:?}, expected {what}")),
            }
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn names_follow_the_ascii_rule() {
    let name = || not_allowed("a name other than ASCII letters, digits, _ and $");
    refuses("SELECT `` FROM wp_log", name());
    refuses(&format!("SELECT {} FROM wp_log", "a".repeat(65)), name());
    accepts(
        &format!("SELECT {} FROM wp_log", "a".repeat(64)),
        Kind::Select,
        &format!("SELECT `{}` FROM `wp_log`", "a".repeat(64)),
        &[],
    );
    refuses("SELECT `a b` FROM wp_log", name());
    refuses("SELECT `a-b` FROM wp_log", name());
    refuses("SELECT café FROM wp_log", name());
    refuses("SELECT @a", name());
    refuses("SELECT @@version", name());
    refuses(
        "SELECT 1 FROM wp_log AS wp_posts",
        not_allowed("an alias or WITH name that begins with the table prefix"),
    );
    refuses(
        "SELECT 1 FROM wp_log AS WP_x",
        not_allowed("an alias or WITH name that begins with the table prefix"),
    );
    refuses(
        "WITH wp_log AS (SELECT 1) SELECT * FROM wp_log",
        not_allowed("an alias or WITH name that begins with the table prefix"),
    );
}

#[test]
fn refusals_come_out_of_every_position() {
    let function = not_allowed("the function SLEEP");
    let templates = [
        "WITH c AS (SELECT {e}) SELECT 1",
        "SELECT 1 UNION (SELECT {e})",
        "SELECT {e} UNION SELECT 1",
        "SELECT 1 UNION SELECT {e}",
        "SELECT 1 FROM wp_log GROUP BY {e}",
        "SELECT 1 FROM wp_log GROUP BY a HAVING {e}",
        "SELECT 1 FROM wp_log WHERE {e}",
        "SELECT {e} AS x",
        "SELECT 1 FROM wp_log JOIN wp_shared ON {e}",
        "SELECT 1 FROM (SELECT {e}) AS d",
        "SELECT 1 FROM wp_log ORDER BY {e}",
        "SELECT 1 FROM wp_log LIMIT {e}",
        "SELECT 1 FROM wp_log LIMIT 1 OFFSET {e}",
        "SELECT 1 FROM wp_log LIMIT {e}, 1",
        "SELECT 1 FROM wp_log LIMIT 1, {e}",
        "SELECT {e} + 1",
        "SELECT 1 + {e}",
        "SELECT -{e}",
        "SELECT {e} IS NULL",
        "SELECT {e} IS NOT NULL",
        "SELECT {e} IN (1)",
        "SELECT 1 IN ({e})",
        "SELECT 1 IN (SELECT {e})",
        "SELECT {e} BETWEEN 1 AND 2",
        "SELECT 1 BETWEEN {e} AND 2",
        "SELECT 1 BETWEEN 1 AND {e}",
        "SELECT {e} LIKE 'a'",
        "SELECT 'a' LIKE {e}",
        "SELECT 'a' LIKE 'b' ESCAPE {e}",
        "SELECT {e} REGEXP 'a'",
        "SELECT 'a' REGEXP {e}",
        "SELECT CASE {e} WHEN 1 THEN 2 END",
        "SELECT CASE WHEN {e} THEN 2 END",
        "SELECT CASE WHEN 1 THEN {e} END",
        "SELECT CASE WHEN 1 THEN 2 ELSE {e} END",
        "SELECT EXISTS (SELECT {e})",
        "SELECT (SELECT {e})",
        "SELECT CAST({e} AS SIGNED)",
        "SELECT CONVERT({e}, SIGNED)",
        "SELECT SUBSTRING({e}, 1)",
        "SELECT SUBSTRING('a', {e})",
        "SELECT SUBSTRING('a', 1, {e})",
        "SELECT TRIM({e})",
        "SELECT TRIM({e} FROM 'a')",
        "SELECT CEIL({e})",
        "SELECT FLOOR({e})",
        "SELECT {e} COLLATE utf8mb4_bin",
        "SELECT 'a' + INTERVAL {e} DAY",
        "SELECT CONCAT({e})",
        "SELECT GROUP_CONCAT(a ORDER BY {e}) FROM wp_log",
        "INSERT INTO wp_log VALUES ({e})",
        "INSERT INTO wp_log SET a = {e}",
        "INSERT INTO wp_log SELECT {e}",
        "INSERT INTO wp_log VALUES (1) ON DUPLICATE KEY UPDATE a = {e}",
        "UPDATE wp_log SET a = {e}",
        "UPDATE wp_log SET a = 1 WHERE {e}",
        "UPDATE wp_log SET a = 1 ORDER BY {e}",
        "UPDATE wp_log SET a = 1 LIMIT {e}",
        "DELETE FROM wp_log WHERE {e}",
        "DELETE FROM wp_log ORDER BY {e}",
        "DELETE FROM wp_log LIMIT {e}",
        "DELETE l FROM wp_log l JOIN wp_shared s ON {e}",
        "DELETE FROM wp_log USING wp_log JOIN wp_shared ON {e}",
    ];
    let wrong: Vec<String> = templates
        .iter()
        .filter_map(|template| {
            let sql = template.replace("{e}", "SLEEP(1)");
            let result = run(&sql, false);
            (result != Err(function.clone())).then(|| format!("{sql}: {result:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    // A bad name in each place a name is printed.
    let name = not_allowed("a name other than ASCII letters, digits, _ and $");
    let templates = [
        "SELECT `a b`.* FROM wp_log",
        "SELECT 1 FROM wp_log JOIN wp_shared USING (`a b`)",
        "SELECT 1 FROM `wp_a b`",
        "SELECT 1 FROM wp_log USE INDEX (`a b`)",
        "SELECT `a b`.c FROM wp_log",
        "SELECT t.`a b` FROM wp_log t",
        "SELECT 1 COLLATE `a b`",
        "SELECT MATCH (`a b`) AGAINST ('x') FROM wp_log",
        "SELECT MATCH (t.`a b`) AGAINST ('x') FROM wp_log t",
        "SELECT MATCH (`a b`.c) AGAINST ('x') FROM wp_log t",
        "SELECT 1 AS `a b`",
        "UPDATE wp_log SET `a b` = 1",
        "UPDATE wp_log t SET `a b`.c = 1",
        "UPDATE wp_log t SET t.`a b` = 1",
        "INSERT INTO `wp_c d` VALUES (1)",
        "INSERT INTO wp_log (`a b`) VALUES (1)",
        "DELETE FROM `a b` USING wp_log",
        "DELETE `a b` FROM wp_log",
        "TRUNCATE `wp_c d`",
    ];
    let wrong: Vec<String> = templates
        .iter()
        .filter_map(|sql| {
            let result = run(sql, false);
            (result != Err(name.clone())).then(|| format!("{sql}: {result:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    let qualified = not_allowed("a qualified or computed name");
    for sql in [
        "SELECT x.y.* FROM wp_log",
        "SELECT 1 COLLATE x.y",
        "DELETE x.y FROM wp_log",
        "SELECT 1 FROM wp_log JOIN wp_shared USING (x.y)",
        "INSERT INTO wp_log (x.y) VALUES (1)",
    ] {
        let result = run(sql, false);
        assert!(
            result == Err(qualified.clone()) || matches!(result, Err(Refused::Invalid(_))),
            "{sql}: {result:?}"
        );
    }
    refuses(
        "SELECT MATCH (x.y.z) AGAINST ('a') FROM wp_log",
        not_allowed("a name of more than two parts"),
    );
    refuses(
        "UPDATE wp_log SET x.y.z = 1",
        not_allowed("a name of more than two parts"),
    );
    refuses(
        "SELECT 1 FROM (SELECT 1) AS wp_d",
        not_allowed("an alias or WITH name that begins with the table prefix"),
    );
    refuses(
        "SELECT 1 FROM wp_log LIMIT 1 OFFSET 1 ROWS",
        not_allowed("OFFSET ... ROWS"),
    );
}

/// The statement shapes of WooCommerce 11.3.2's analytics (its report data
/// stores, the HPOS report builder and the customer lookup import) over its
/// own tables and the posts, each accepted with the nodes and functions
/// they use: aggregates, date functions, `CASE`, subqueries, `UNION`,
/// joins across lookup tables and `INSERT ... SELECT`.
#[test]
fn analytics_statements_pass() {
    let statements = [
        "SELECT DATE_FORMAT(date_created, '%Y-%m-%d') AS time_interval, SUM(num_items_sold) AS items_sold, COUNT(DISTINCT customer_id) AS customers, ROUND(SUM(net_total) / COUNT(order_id), 2) AS avg_order_value FROM wp_log WHERE date_created >= '2026-01-01 00:00:00' AND status NOT IN ('wc-trash', 'wc-pending') GROUP BY time_interval ORDER BY time_interval ASC LIMIT 0, 10",
        "SELECT YEARWEEK(date_created, 1) AS wk, MONTH(date_created), QUARTER(date_created), DAYOFYEAR(date_created), MAKEDATE(YEAR(date_created), 1) FROM wp_log GROUP BY YEARWEEK(date_created, 1)",
        "SELECT TIMESTAMPDIFF(DAY, MAX(date_created), NOW()) AS days_since_last_order, DATEDIFF(NOW(), MIN(date_created)) FROM wp_log GROUP BY customer_id",
        "SELECT CASE WHEN SUM(net_total) > 100 THEN 'high' WHEN SUM(net_total) > 10 THEN 'mid' ELSE 'low' END AS tier, CAST(SUM(net_total) AS DECIMAL(7,4)), CAST(customer_id AS SIGNED) FROM wp_log GROUP BY customer_id HAVING COUNT(*) > 1",
        "SELECT t.time_interval, SUM(t.total) FROM (SELECT DATE_FORMAT(date_created, '%Y-%m') AS time_interval, net_total AS total FROM wp_log UNION ALL SELECT DATE_FORMAT(post_date, '%Y-%m'), 0 FROM wp_posts WHERE post_type = 'shop_order') AS t GROUP BY t.time_interval",
        "SELECT p.ID, l.net_total FROM wp_posts AS p INNER JOIN wp_log AS l ON l.order_id = p.ID LEFT JOIN wp_log_meta AS m ON m.order_id = p.ID AND m.meta_key = '_customer_user' WHERE p.post_type = 'shop_order' AND EXISTS (SELECT 1 FROM wp_log AS x WHERE x.order_id = p.ID) AND l.customer_id IN (SELECT customer_id FROM wp_log GROUP BY customer_id HAVING SUM(net_total) > 10)",
        "SELECT SUBSTRING_INDEX(MAX(CONCAT(date_created, '|', status)), '|', -1), GROUP_CONCAT(DISTINCT status ORDER BY status), COALESCE(NULLIF(MAX(net_total), 0), 0), IFNULL(MIN(net_total), 0), AVG(net_total) FROM wp_log GROUP BY customer_id",
        "INSERT INTO wp_log (order_id, customer_id, date_created) SELECT p.ID, 0, p.post_date FROM wp_posts AS p WHERE p.post_type = 'shop_order' AND NOT EXISTS (SELECT 1 FROM wp_log AS l WHERE l.order_id = p.ID) ON DUPLICATE KEY UPDATE date_created = VALUES(date_created)",
        "SELECT DATE_FORMAT(CONVERT_TZ(date_created, '+00:00', 'Europe/Paris'), '%Y-%m-%d') AS d, SUM(net_total) FROM wp_log WHERE date_created BETWEEN STR_TO_DATE('2026-01-01 00:00:00', '%Y-%m-%d %H:%i:%s') AND STR_TO_DATE('2026-12-31 23:59:59', '%Y-%m-%d %H:%i:%s') GROUP BY d",
    ];
    for sql in statements {
        let result = run(sql, false);
        assert!(result.is_ok(), "{sql}: {result:?}");
    }
}

#[test]
fn analytics_statements_keep_the_grants() {
    for sql in [
        "SELECT SUM(net_total) FROM wp_log INNER JOIN wp_term_taxonomy ON 1",
        "SELECT CONVERT_TZ(a, 'x', 'y') FROM information_schema.tables",
        "SELECT DATABASE(), STR_TO_DATE(a, b) FROM wp_log",
    ] {
        let result = run(sql, false);
        assert!(result.is_err(), "{sql}: {result:?}");
    }
}

/// A text literal that MySQL would type by its neighbours is text again, or
/// a date where a function reads one, in the typed text; compared or stored,
/// it is a plain parameter in both. An extension's own calls stay its own.
#[test]
fn a_literal_s_type_is_in_the_typed_text() {
    let typed = |sql: &str| {
        let query = Prepared::raw(sql).unwrap();
        let checked = run_checked(&query, true, &scopes()).unwrap();
        checked.typed().map(|typed| {
            assert_eq!(typed.matches('?').count(), checked.params().len(), "{sql}");
            typed.to_owned()
        })
    };
    let same = [
        "SELECT n FROM wp_log WHERE n = '1' AND n <> '2' AND n < '3' AND n <= '4'",
        "SELECT n FROM wp_log WHERE n > '1' AND n >= '2' AND n <=> ('3')",
        "SELECT n FROM wp_log WHERE n IN ('1', '2') AND (n, m) IN (('1', '2'))",
        "SELECT n FROM wp_log WHERE n BETWEEN '1' AND '2' AND m LIKE 'a' ESCAPE '|'",
        "SELECT n FROM wp_log WHERE m REGEXP 'a'",
        "INSERT INTO wp_log (n) VALUES ('1'), (('2')) ON DUPLICATE KEY UPDATE n = '3'",
        "UPDATE wp_log SET n = '1', m = ('2')",
        "SELECT IF(n, 1, 2) FROM wp_log",
    ];
    for sql in same {
        assert_eq!(typed(sql), None, "{sql}");
    }
    for (expr, printed) in [
        ("IF(n, 'a', 5)", "IF(`n`, CONCAT(?), 5)"),
        ("COALESCE(n, ('a'))", "COALESCE(`n`, CONCAT(?))"),
        ("n + '1'", "(`n` + CONCAT(?))"),
        ("n + '2020-01-01'", "(`n` + CONCAT(?))"),
        ("CONCAT('a')", "CONCAT(CONCAT(?))"),
        ("CONCAT(CONCAT('a'))", "CONCAT(CONCAT(CONCAT(?)))"),
        ("CAST('2020-01-01' AS DATE)", "CAST(CONCAT(?) AS DATE)"),
        ("IF(n = 'a', 1, 'b')", "IF((`n` = ?), 1, CONCAT(?))"),
        (
            "UNIX_TIMESTAMP('2020-02-29')",
            "UNIX_TIMESTAMP(CAST(? AS DATE))",
        ),
        (
            "DATE_ADD('2020-01-01 23:59:59', INTERVAL '1' DAY)",
            "DATE_ADD(CAST(? AS DATETIME), INTERVAL CONCAT(?) DAY)",
        ),
        (
            "'2020-01-01' + INTERVAL 1 DAY",
            "(CAST(? AS DATE) + INTERVAL 1 DAY)",
        ),
        (
            "INTERVAL 1 DAY + '2020-01-01'",
            "(INTERVAL 1 DAY + CAST(? AS DATE))",
        ),
        (
            "CONVERT_TZ('2020-01-01', '+00:00', '2020-01-01')",
            "CONVERT_TZ(CAST(? AS DATE), CONCAT(?), CONCAT(?))",
        ),
        (
            "DATE_SUB('soon', INTERVAL 1 DAY)",
            "DATE_SUB(CONCAT(?), INTERVAL 1 DAY)",
        ),
        ("DATE('2020-01-01')", "DATE(CONCAT(?))"),
        (
            "STR_TO_DATE(m, '%Y')",
            "CAST(STR_TO_DATE(`m`, CONCAT(?)) AS DATE)",
        ),
        (
            "CAST(STR_TO_DATE('1', '%H') AS DATE)",
            "CAST(CAST(STR_TO_DATE(CONCAT(?), CONCAT(?)) AS TIME) AS DATE)",
        ),
        (
            "CAST(STR_TO_DATE('1', m) AS DATE)",
            "CAST(STR_TO_DATE(CONCAT(?), `m`) AS DATE)",
        ),
        (
            "CAST(CONCAT_WS('1', 'a') AS CHAR)",
            "CAST(CONCAT_WS(CONCAT(?), CONCAT(?)) AS CHAR)",
        ),
    ] {
        let sql = format!("SELECT {expr} FROM wp_log");
        let expected = format!("SELECT {printed} FROM `wp_log`");
        assert_eq!(typed(&sql), Some(expected), "{sql}");
    }
}

/// A text longer than MySQL's temporary tables keep of one parameter is
/// bound in parts that the typed text joins again, between characters, and
/// whole in the plain text.
#[test]
fn a_long_literal_is_bound_in_parts() {
    let checked = |values: &[&str]| {
        let args: Vec<Value> = values
            .iter()
            .map(|text| Value::String((*text).into()))
            .collect();
        let query = prepare("SELECT %s, n FROM wp_log WHERE m = %s", &args).unwrap();
        run_checked(&query, true, &scopes()).unwrap()
    };
    let fits = "a".repeat(65_532);
    let kept = checked(&[&fits, "b"]);
    assert!(kept.typed().unwrap().starts_with("SELECT CONCAT(?), "));
    assert_eq!(kept.typed_params(), kept.params());
    let long = format!("a{}", "é".repeat(65_532));
    let split = checked(&[&long, &long]);
    let typed = split.typed().unwrap();
    assert!(typed.starts_with("SELECT CONCAT(?, ?, ?), "), "{typed}");
    assert_eq!(typed.matches('?').count(), 4);
    let sizes: Vec<usize> = split.typed_params().iter().map(String::len).collect();
    assert_eq!(sizes, [65_531, 65_532, 2, long.len()]);
    assert_eq!(split.typed_params().concat(), long.repeat(2));
    assert_eq!(split.params(), [long.clone(), long]);
}

/// A statement that asks what the one before it counted says so, wherever it
/// asks.
#[test]
fn what_asks_of_the_statement_before_is_told() {
    for (sql, counts) in [
        ("SELECT found_rows()", true),
        ("SELECT a FROM wp_log WHERE a = (SELECT ROW_COUNT())", true),
        ("INSERT INTO wp_log (a) VALUES (FOUND_ROWS())", true),
        ("SELECT SQL_CALC_FOUND_ROWS a FROM wp_log", false),
        ("SELECT LAST_INSERT_ID(), COUNT(*) FROM wp_log", false),
        ("SELECT 'FOUND_ROWS()'", false),
    ] {
        let checked = run_checked(&Prepared::raw(sql).unwrap(), false, &scopes()).unwrap();
        assert_eq!(checked.counts(), counts, "{sql}");
    }
}
