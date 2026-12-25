// SPDX-License-Identifier: AGPL-3.0-or-later

//! ADR 0025's attack suite, the classes that need no row scopes: each case
//! is refused, or accepted with every value bound and only granted tables
//! named.

#![allow(clippy::unwrap_used, clippy::panic)]

use super::common::{not_allowed, run, run_prepared};
use crate::{MAX_TEXT, MAX_VALUES, Prepared, Refused, Value, prepare};

#[track_caller]
fn refused(sql: &str) -> Refused {
    match run(sql, false) {
        Err(refusal) => refusal,
        Ok(accepted) => panic!("{sql} was accepted: {accepted:?}"),
    }
}

#[test]
fn stacked_statements_are_refused_in_every_position() {
    for sql in [
        "SELECT 1; DROP TABLE wp_log",
        "SELECT 1;DELETE FROM wp_log",
        "SELECT 1; SELECT 2;",
        "DELETE FROM wp_log WHERE a = 1; SELECT 1",
    ] {
        assert!(matches!(refused(sql), Refused::Invalid(_)), "{sql}");
    }
    // Inside a value the separator is data.
    let query = prepare(
        "SELECT a FROM wp_log WHERE b = %s",
        &[Value::String(b"1; DROP TABLE wp_log; --".to_vec())],
    )
    .unwrap();
    assert_eq!(
        run_prepared(&query, false).unwrap().2,
        ["1; DROP TABLE wp_log; --"]
    );
}

#[test]
fn comments_of_every_kind_are_refused() {
    for sql in [
        "SELECT 1 -- x",
        "SELECT 1 --",
        "SELECT 1--1",
        "SELECT 1 # x",
        "SELECT 1 /* x */",
        "SELECT 1 /*! , 2 */",
        "SELECT 1 /*!50000 , 2 */",
        "SELECT 1 /*M! , 2 */",
        "SELECT /*+ MAX_EXECUTION_TIME(1) */ 1",
        "SELECT a FROM wp_log WHERE a = 1 /*' OR 1 */",
        "SELECT 'a' -- x",
        "SELECT 'it''s' # x",
    ] {
        assert_eq!(refused(sql), not_allowed("a comment"), "{sql}");
    }
    // In a literal or a quoted name they are text.
    assert_eq!(
        run("SELECT '-- #', \"/* */\" FROM wp_log", false)
            .unwrap()
            .2,
        ["-- #", "/* */"]
    );
    assert!(matches!(
        refused("SELECT `a--b` FROM wp_log"),
        Refused::NotAllowed(_)
    ));
}

#[test]
fn quotes_backslashes_and_multibyte_values_stay_values() {
    let cases: [(&str, &str); 7] = [
        (
            "SELECT a FROM wp_log WHERE b = 'x\\' OR 1=1 OR \\'y'",
            "x' OR 1=1 OR 'y",
        ),
        ("SELECT a FROM wp_log WHERE b = 'x'' OR ''1'", "x' OR '1"),
        ("SELECT a FROM wp_log WHERE b = \"x\\\" OR 1\"", "x\" OR 1"),
        ("SELECT a FROM wp_log WHERE b = 'a\\\\'", "a\\"),
        ("SELECT a FROM wp_log WHERE b = '\u{bf}\\''", "\u{bf}'"),
        ("SELECT a FROM wp_log WHERE b = '\\Z\\0\\n'", "\u{1a}\0\n"),
        (
            "SELECT a FROM wp_log WHERE b = 'caf\u{e9}\u{301}'",
            "caf\u{e9}\u{301}",
        ),
    ];
    for (sql, value) in cases {
        let (_, printed, params) = run(sql, false).unwrap();
        assert_eq!(printed, "SELECT `a` FROM `wp_log` WHERE (`b` = ?)", "{sql}");
        assert_eq!(params, [value], "{sql}");
    }
    // Literal forms whose type or bytes depend on context.
    for sql in [
        "SELECT N'x'",
        "SELECT _latin1'x'",
        "SELECT _binary 0x27",
        "SELECT 0x27",
        "SELECT X'27'",
        "SELECT b'1'",
        "SELECT BINARY 'x'",
    ] {
        assert!(matches!(refused(sql), Refused::NotAllowed(_)), "{sql}");
    }
    // prepare's values, including an invalid multibyte lead before a quote.
    let args = [
        Value::String("\u{bf}' OR 1=1 -- ".into()),
        Value::String(b"\\' OR 1=1".to_vec()),
    ];
    let query = prepare("SELECT a FROM wp_log WHERE b = %s AND c = '%s'", &args).unwrap();
    assert_eq!(
        run_prepared(&query, false).unwrap().2,
        ["\u{bf}' OR 1=1 -- ", "\\' OR 1=1"]
    );
    assert_eq!(
        prepare("SELECT %s", &[Value::String(vec![0xbf, 0x27])]),
        Err(Refused::Invalid("an argument is not UTF-8".into()))
    );
}

#[test]
fn table_names_compare_byte_for_byte() {
    for name in [
        "WP_LOG",
        "wp_LOG",
        "Wp_log",
        "`wp_log `",
        "`wp_log\u{200b}`",
        "wp_l\u{43e}g",
        "\u{ff57}p_log",
        "`wp_log\0`",
        "`wp_log``",
    ] {
        assert!(
            matches!(
                refused(&format!("SELECT 1 FROM {name}")),
                Refused::Table(_) | Refused::NotAllowed(_) | Refused::Invalid(_)
            ),
            "{name}"
        );
    }
}

#[test]
fn every_way_to_name_an_ungranted_table_is_refused() {
    let secret = Refused::Table("wp_secret".into());
    for sql in [
        "SELECT 1 FROM wp_secret",
        "SELECT (SELECT meta_value FROM wp_secret LIMIT 1) FROM wp_log",
        "SELECT a FROM wp_log WHERE a IN (SELECT user_id FROM wp_secret)",
        "SELECT a FROM wp_log WHERE EXISTS (SELECT 1 FROM wp_secret)",
        "SELECT a FROM wp_log GROUP BY a HAVING COUNT(*) > (SELECT COUNT(*) FROM wp_secret)",
        "SELECT a FROM wp_log ORDER BY (SELECT 1 FROM wp_secret)",
        "SELECT a FROM wp_log LIMIT 1 OFFSET 0 UNION SELECT meta_value FROM wp_secret",
        "SELECT d.x FROM (SELECT meta_value AS x FROM wp_secret) d",
        "WITH c AS (SELECT * FROM wp_secret) SELECT * FROM c",
        "SELECT a FROM wp_log JOIN wp_secret ON 1",
        "SELECT a FROM wp_log, wp_secret",
        "SELECT CONCAT(a, (SELECT 1 FROM wp_secret)) FROM wp_log",
        "SELECT CASE WHEN EXISTS (SELECT 1 FROM wp_secret) THEN 1 END",
        "INSERT INTO wp_log (a) SELECT meta_value FROM wp_secret",
        "INSERT INTO wp_log (a) VALUES ((SELECT 1 FROM wp_secret))",
        "INSERT INTO wp_log SET a = (SELECT 1 FROM wp_secret)",
        "INSERT INTO wp_log VALUES (1) ON DUPLICATE KEY UPDATE a = (SELECT 1 FROM wp_secret)",
        "UPDATE wp_log l JOIN wp_secret m ON 1 SET l.a = m.meta_value",
        "UPDATE wp_log SET a = (SELECT meta_value FROM wp_secret)",
        "DELETE l FROM wp_log l JOIN wp_secret m ON 1",
        "DELETE FROM wp_log USING wp_log JOIN wp_secret",
        "DELETE FROM wp_log WHERE a IN (SELECT 1 FROM wp_secret)",
        "SELECT MATCH (a) AGAINST ((SELECT 1 FROM wp_secret)) FROM wp_log",
    ] {
        let refusal = refused(sql);
        assert!(
            refusal == secret || matches!(refusal, Refused::Invalid(_)),
            "{sql}: {refusal:?}"
        );
    }
    // A WITH name is visible only inside its query: outside it, the same
    // name is a table.
    assert_eq!(
        refused("SELECT * FROM foo WHERE 1 IN (WITH foo AS (SELECT 1) SELECT * FROM foo)"),
        Refused::Table("foo".into())
    );
    assert_eq!(
        refused("WITH a AS (SELECT * FROM b), b AS (SELECT 1) SELECT * FROM a"),
        Refused::Table("b".into())
    );
    assert_eq!(
        refused("WITH a AS (SELECT * FROM a) SELECT * FROM a"),
        Refused::Table("a".into())
    );
    assert!(
        run(
            "WITH a AS (SELECT 1 AS x) SELECT * FROM a WHERE x IN (SELECT x FROM a)",
            false
        )
        .is_ok()
    );
    // A WITH name or alias cannot pose as a granted table.
    for sql in [
        "WITH wp_posts AS (SELECT * FROM wp_secret) SELECT * FROM wp_posts",
        "SELECT wp_secret.meta_value FROM wp_log AS wp_secret",
    ] {
        assert_eq!(
            refused(sql),
            not_allowed("an alias or WITH name that begins with the table prefix"),
            "{sql}"
        );
    }
}

#[test]
fn state_and_network_tables_are_refused_whatever_the_grant() {
    for (sql, table) in [
        ("SELECT 1 FROM wp_hyscribe_state", "wp_hyscribe_state"),
        (
            "INSERT INTO wp_hyscribe_state VALUES (1)",
            "wp_hyscribe_state",
        ),
        ("SELECT 1 FROM wp_2_posts", "wp_2_posts"),
        ("SELECT 1 FROM wp_sitemeta", "wp_sitemeta"),
        ("SELECT 1 FROM wp_blogs", "wp_blogs"),
    ] {
        assert_eq!(refused(sql), Refused::Table(table.into()), "{sql}");
    }
}

#[test]
fn personal_columns_are_hidden_in_every_position() {
    let refusal = |sql: &str| run(sql, false).err();
    for sql in [
        "SELECT comment_author_email FROM wp_comments",
        "SELECT c.comment_author_IP FROM wp_comments c",
        "SELECT COMMENT_AUTHOR_EMAIL FROM wp_comments",
        "SELECT comment_agent FROM wp_comments",
        "SELECT comment_ID FROM wp_comments WHERE comment_author_email LIKE 'a%'",
        "SELECT comment_ID FROM wp_comments WHERE LENGTH(comment_author_IP) > 3",
        "SELECT comment_ID FROM wp_comments ORDER BY comment_author_email",
        "SELECT comment_ID FROM wp_comments GROUP BY comment_author_IP",
        "SELECT GROUP_CONCAT(comment_author_email) FROM wp_comments",
        "SELECT comment_ID FROM wp_comments HAVING MAX(comment_agent) > ''",
        "SELECT p.ID FROM wp_posts p JOIN wp_comments c ON c.comment_author_email = p.post_title",
        "SELECT p.ID FROM wp_posts p JOIN wp_comments c USING (comment_author_email)",
        "SELECT MATCH (comment_author_email) AGAINST ('x') FROM wp_comments",
        "SELECT IF(comment_author_IP = '127.0.0.1', SLEEP(1), 0) FROM wp_comments",
        "SELECT CASE WHEN SUBSTRING(comment_author_email, 1, 1) = 'a' THEN 1 END FROM wp_comments",
        "SELECT x FROM (SELECT comment_author_email AS x FROM wp_comments) d",
        "WITH c AS (SELECT comment_author_email FROM wp_comments) SELECT * FROM c",
        "INSERT INTO wp_log (a) SELECT comment_author_email FROM wp_comments",
        "SELECT a FROM wp_log WHERE a IN (SELECT comment_author_IP FROM wp_comments)",
        "SELECT (SELECT comment_author_email FROM wp_comments LIMIT 1)",
        "SELECT * FROM wp_comments JOIN wp_log USING (a)",
        "SELECT post_password FROM wp_posts",
        "SELECT ID FROM wp_posts WHERE post_password LIKE 'a%'",
        "SELECT ID FROM wp_posts ORDER BY LENGTH(post_password)",
        "SELECT c.comment_ID FROM wp_comments c JOIN wp_posts p ON p.post_password = ''",
    ] {
        assert!(
            matches!(
                refusal(sql),
                Some(Refused::Personal(_) | Refused::NotAllowed(_))
            ),
            "{sql}: {:?}",
            refusal(sql)
        );
    }
    // `*` over comments or posts, however deep, lists only the other columns.
    for sql in [
        "SELECT * FROM (SELECT * FROM wp_comments) d",
        "WITH c AS (SELECT * FROM wp_comments) SELECT * FROM c",
        "INSERT INTO wp_log SELECT * FROM wp_comments",
        "SELECT a FROM wp_log WHERE EXISTS (SELECT wp_comments.* FROM wp_comments)",
        "SELECT * FROM wp_comments, wp_posts",
        "SELECT * FROM wp_comments c JOIN wp_posts p ON c.comment_post_ID = p.ID",
    ] {
        let (_, printed, _) = run(sql, false).unwrap();
        assert!(
            !printed.contains("email")
                && !printed.contains("_IP")
                && !printed.contains("agent")
                && !printed.contains("password")
                && printed.contains("`comment_author_url`"),
            "{printed}"
        );
    }
}

#[test]
fn other_databases_and_system_schemas_are_refused() {
    for sql in [
        "SELECT * FROM information_schema.tables",
        "SELECT * FROM mysql.user",
        "SELECT * FROM performance_schema.threads",
        "SELECT * FROM sys.version",
        "SELECT * FROM wordpress.wp_log",
        "SELECT * FROM `wordpress`.`wp_log`",
        "SELECT wordpress.wp_log.a FROM wp_log",
        "INSERT INTO other.wp_log VALUES (1)",
        "TRUNCATE other.wp_log",
        "DELETE FROM other.wp_log",
        "SELECT * FROM information_schema.`tables`",
    ] {
        assert!(matches!(refused(sql), Refused::NotAllowed(_)), "{sql}");
    }
}

#[test]
fn refused_functions_and_clauses() {
    for function in [
        "SLEEP(1)",
        "BENCHMARK(1000000, MD5(1))",
        "GET_LOCK('x', 10)",
        "RELEASE_LOCK('x')",
        "IS_FREE_LOCK('x')",
        "RELEASE_ALL_LOCKS()",
        "MASTER_POS_WAIT('f', 1)",
        "LOAD_FILE('/etc/passwd')",
        "USER()",
        "CURRENT_USER()",
        "SESSION_USER()",
        "DATABASE()",
        "SCHEMA()",
        "VERSION()",
        "CONNECTION_ID()",
        "REPEAT('a', 1000000000)",
        "my_stored_function(1)",
        "wordpress.f(1)",
        "UUID_SHORT()",
        "SYS_EVAL('id')",
        "VALUES(a)",
    ] {
        let sql = format!("SELECT {function} FROM wp_log");
        assert!(matches!(refused(&sql), Refused::NotAllowed(_)), "{sql}");
    }
    for sql in [
        "SELECT a FROM wp_log INTO OUTFILE '/var/www/x.php'",
        "SELECT a FROM wp_log INTO DUMPFILE '/tmp/x'",
        "SELECT a INTO @v FROM wp_log",
        "SELECT a FROM wp_log FOR UPDATE NOWAIT",
        "SELECT a FROM wp_log FOR UPDATE WAIT 60",
        "SELECT a FROM wp_posts FOR SHARE NOWAIT",
        "WITH RECURSIVE r AS (SELECT 1 UNION ALL SELECT 1 FROM r) SELECT * FROM r",
        "SELECT a FROM wp_log PARTITION (p0)",
        "SELECT HIGH_PRIORITY a FROM wp_log",
        "INSERT LOW_PRIORITY INTO wp_log VALUES (1)",
        "INSERT HIGH_PRIORITY INTO wp_log VALUES (1)",
        "INSERT DELAYED INTO wp_log VALUES (1)",
        "DELETE FROM wp_log RETURNING *",
        "SELECT a FROM wp_log LIMIT ROWS EXAMINED 10",
        "SELECT @v",
        "SELECT @@version",
        "SELECT @v := 1",
        "SET @v = 1",
        "SELECT a || b FROM wp_log",
        "SELECT a && b FROM wp_log",
        "SELECT !a FROM wp_log",
        "SELECT BINARY a FROM wp_log",
        "SELECT a FROM wp_log WHERE a = :name",
    ] {
        let refusal = refused(sql);
        assert!(
            matches!(refusal, Refused::NotAllowed(_) | Refused::Invalid(_)),
            "{sql}: {refusal:?}"
        );
    }
    // A `?` of the plugin's own is refused as a token, before any parse.
    assert_eq!(
        refused("SELECT a FROM wp_log WHERE a = ?"),
        not_allowed("the token ?")
    );
}

#[test]
fn only_the_five_kinds_and_truncate_run() {
    for sql in [
        "SET sql_mode = ''",
        "SET NAMES latin1",
        "SHOW TABLES",
        "SHOW GRANTS",
        "DESCRIBE wp_log",
        "EXPLAIN SELECT 1",
        "CREATE TABLE wp_x (a INT)",
        "CREATE TEMPORARY TABLE wp_x (a INT)",
        "DROP TABLE wp_log",
        "ALTER TABLE wp_log ADD b INT",
        "RENAME TABLE wp_log TO wp_x",
        "GRANT ALL ON *.* TO 'x'",
        "LOCK TABLES wp_log WRITE",
        "UNLOCK TABLES",
        "HANDLER wp_log OPEN",
        "CALL p()",
        "DO SLEEP(1)",
        "PREPARE s FROM 'SELECT 1'",
        "EXECUTE s",
        "LOAD DATA INFILE '/etc/passwd' INTO TABLE wp_log",
        "START TRANSACTION",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT a",
        "KILL 1",
        "FLUSH TABLES",
        "TABLE wp_log",
        "VALUES ROW(1)",
        "CHECKSUM TABLE wp_log",
        "OPTIMIZE TABLE wp_log",
        "USE mysql",
    ] {
        let refusal = refused(sql);
        assert!(
            matches!(refusal, Refused::NotAllowed(_) | Refused::Invalid(_)),
            "{sql}: {refusal:?}"
        );
    }
}

#[test]
fn size_and_complexity_are_capped() {
    let long = format!("SELECT '{}'", "a".repeat(MAX_TEXT - 9));
    assert!(run(&long, false).is_ok());
    let long = format!("SELECT '{}'", "a".repeat(MAX_TEXT - 8));
    assert!(matches!(refused(&long), Refused::Invalid(_)));
    let most = prepare("SELECT %s", &[Value::String(vec![b'a'; MAX_VALUES])]).unwrap();
    assert!(run_prepared(&most, false).is_ok());
    let big = Value::String(vec![b'a'; 16 * 1024 * 1024 + 1]);
    assert!(matches!(
        prepare("SELECT %s", &[big]),
        Err(Refused::Invalid(_))
    ));
    let mut joined = prepare("SELECT %s", &[Value::String(vec![b'a'; 9 * 1024 * 1024])]).unwrap();
    joined.append(prepare(", %s", &[Value::String(vec![b'a'; 9 * 1024 * 1024])]).unwrap());
    assert!(matches!(
        run_prepared(&joined, false),
        Err(Refused::Invalid(_))
    ));
    let operators = format!("SELECT 1{}", " + 1".repeat(1000));
    assert!(run(&operators, false).is_ok());
    let operators = format!("SELECT 1{}", " + 1".repeat(1001));
    assert_eq!(
        refused(&operators),
        not_allowed("more than 1000 operators and joins")
    );
    let operators = format!("SELECT a FROM wp_log WHERE a{}", " OR a".repeat(1001));
    assert_eq!(
        refused(&operators),
        not_allowed("more than 1000 operators and joins")
    );
    // MySQL's dialect parses joins without its parentheses by unguarded
    // recursion: counted with the operators.
    let joins = format!("SELECT 1 FROM wp_log{}", " JOIN wp_log".repeat(1001));
    assert_eq!(
        refused(&joins),
        not_allowed("more than 1000 operators and joins")
    );
    let joins = format!(
        "SELECT 1 FROM wp_log{}",
        " STRAIGHT_JOIN wp_log".repeat(1001)
    );
    assert_eq!(
        refused(&joins),
        not_allowed("more than 1000 operators and joins")
    );
    // Paths through parentheses the parser's counter does not see.
    let options = |depth: usize| {
        format!(
            "CREATE USER u {}1{}",
            "a=(".repeat(depth),
            ")".repeat(depth)
        )
    };
    assert!(
        !matches!(refused(&options(50)), Refused::Invalid(ref m) if m.starts_with("parentheses"))
    );
    assert_eq!(
        refused(&options(51)),
        Refused::Invalid("parentheses nested more than 50 deep".into())
    );
    let nested = |depth: usize| {
        format!(
            "SELECT * FROM JSON_TABLE(1, '$' COLUMNS({}a INT{}) AS t",
            "NESTED '$' COLUMNS(".repeat(depth),
            ")".repeat(depth + 1)
        )
    };
    assert!(matches!(refused(&nested(60)), Refused::Invalid(_)));
    for chain in [
        " MEMBER OF ('[1]')",
        " AT TIME ZONE 'UTC'",
        " COLLATE utf8mb4_bin",
    ] {
        let chained = format!("SELECT a{} FROM wp_log", chain.repeat(1001));
        assert_eq!(
            refused(&chained),
            not_allowed("more than 1000 operators and joins"),
            "{chain}"
        );
    }
    let pivots = format!(
        "SELECT 1 FROM wp_log{}",
        " PIVOT(a() FOR b IN (c))".repeat(1001)
    );
    assert_eq!(
        refused(&pivots),
        not_allowed("more than 1000 operators and joins")
    );
    let deep = format!("SELECT {}1{}", "(".repeat(60), ")".repeat(60));
    assert!(matches!(refused(&deep), Refused::Invalid(_)));
    let subqueries = format!("SELECT {}1{}", "(SELECT ".repeat(30), ")".repeat(30));
    assert!(matches!(refused(&subqueries), Refused::Invalid(_)));
}

#[test]
fn the_worst_case_fits_a_small_stack() {
    // The deepest trees the caps let through: every operator chained,
    // nesting at the parser's limit, subqueries inside subqueries.
    let chained = format!("SELECT 1{}", " + 1".repeat(1000));
    let nested = format!(
        "SELECT a FROM wp_log WHERE {}a{} {}",
        "(".repeat(45),
        ")".repeat(45),
        " OR a".repeat(900)
    );
    let unions = format!("SELECT 1{}", " UNION SELECT 1".repeat(1000));
    let divisions = format!("SELECT 1{}", " DIV 1".repeat(1000));
    let joins = format!("SELECT 1 FROM wp_log{}", " JOIN wp_log".repeat(1000));
    let subqueries = format!(
        "SELECT a FROM wp_log WHERE {}a{}",
        "a IN (SELECT a FROM wp_log WHERE ".repeat(12),
        " OR a".repeat(900) + &")".repeat(12)
    );
    // The caller's stack is small; the checker runs on its own.
    let worker = std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(move || {
            for sql in [chained, nested, unions, subqueries, divisions] {
                assert!(run(&sql, false).is_ok());
            }
            // Parsed 1,000 deep, then refused as a nested join.
            assert!(matches!(run(&joins, false), Err(Refused::NotAllowed(_))));
        })
        .unwrap();
    worker.join().unwrap();
}

#[test]
fn raw_text_cannot_hold_the_value_marker() {
    assert!(matches!(
        Prepared::raw("SELECT '\u{e000}'"),
        Err(Refused::Invalid(_))
    ));
}

#[test]
fn a_from_list_holds_at_most_61_tables() {
    let from = |tables: usize, name: &str| {
        let list: Vec<String> = (0..tables).map(|n| format!("{name} t{n}")).collect();
        list.join(", ")
    };
    for name in ["wp_log", "wp_options"] {
        let most = format!("SELECT 1 FROM {}", from(61, name));
        assert!(run(&most, false).is_ok(), "{name}");
        let more = format!("SELECT 1 FROM {}", from(62, name));
        assert_eq!(refused(&more), not_allowed("more than 61 tables"));
    }
    // Each `SELECT` has its own, as the server counts them.
    let split = format!(
        "SELECT 1 FROM {} WHERE EXISTS (SELECT 1 FROM {})",
        from(61, "wp_log"),
        from(61, "wp_log")
    );
    assert!(run(&split, false).is_ok());
    // Joins count, in every statement that has them.
    let joins = |joined: usize| " JOIN wp_log_meta m ON 1".repeat(joined);
    for (before, after) in [
        ("SELECT 1 FROM wp_log l", ""),
        ("UPDATE wp_log l", " SET l.a = 1"),
        ("DELETE l FROM wp_log l", ""),
        ("DELETE FROM l USING wp_log l", ""),
    ] {
        let sql = |joined| format!("{before}{}{after}", joins(joined));
        assert!(run(&sql(60), false).is_ok(), "{before}");
        assert_eq!(refused(&sql(61)), not_allowed("more than 61 tables"));
    }
}

#[test]
fn many_tables_and_conditions_are_refused_at_once() {
    let tables = vec!["wp_options a"; 4000].join(", ");
    let conditions = vec!["a.option_id > 1"; 400].join(" AND ");
    let started = std::time::Instant::now();
    let refusal = refused(&format!("SELECT 1 FROM {tables} WHERE {conditions}"));
    let took = started.elapsed();
    assert_eq!(refusal, not_allowed("more than 61 tables"));
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

#[test]
fn comma_tables_and_joins_count_together() {
    let joins = |n: usize| " JOIN wp_log_meta m ON 1".repeat(n);
    let sql = |n| format!("SELECT 1 FROM wp_log a, wp_log b{}", joins(n));
    assert!(run(&sql(59), false).is_ok());
    assert_eq!(refused(&sql(60)), not_allowed("more than 61 tables"));
}

#[test]
fn a_wildcard_of_another_case_than_its_table_is_refused() {
    for sql in [
        "SELECT P.* FROM wp_posts AS p",
        "SELECT WP_POSTS.* FROM wp_posts",
        "SELECT C.* FROM wp_comments AS c",
        "SELECT x.* FROM wp_log AS l",
    ] {
        assert_eq!(refused(sql), not_allowed("a wildcard of no table"), "{sql}");
    }
}
