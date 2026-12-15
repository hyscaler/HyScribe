// SPDX-License-Identifier: AGPL-3.0-or-later

//! The reader, the comparison, and the whole port against PHP's `dbDelta()`
//! over the same calls (`reference/db/delta-golden.sh`), in `wordpress_saves`.

use super::*;
use crate::write::tests::ONE_AT_A_TIME;
use hyscribe_config::{Database, Mode};

const CASES: &str = include_str!("../../../../reference/db/delta-cases.txt");
/// PHP's over MariaDB, then over MySQL.
const GOLDENS: [&str; 2] = [
    include_str!("../../tests/golden/delta.tsv"),
    include_str!("../../tests/golden/delta-mysql.tsv"),
];

fn own(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// `sql` read with the prefix `wp_` and the own tables `t` and `u`.
fn read_t(sql: &str) -> Result<Vec<Create>, String> {
    read(sql, "wp_", &own(&["t", "u"]))
}

fn refused(sql: &str) -> String {
    read_t(sql).unwrap_err()
}

/// One table's statement with `lines` between its parentheses.
fn table(lines: &str) -> String {
    format!("CREATE TABLE wp_t (\n{lines}\n) DEFAULT CHARSET=utf8mb4")
}

fn field(name: &str, kind: &str, default: Option<&str>) -> Field {
    Field {
        name: name.into(),
        kind: kind.into(),
        default: default.map(Into::into),
    }
}

fn index_row(key: &str, column: &str, non_unique: &str, index_type: &str) -> IndexRow {
    IndexRow {
        key: key.into(),
        column: column.into(),
        non_unique: non_unique.into(),
        index_type: index_type.into(),
    }
}

/// What `dbDelta()` does with `sql` over a table described as `described`.
fn planned(sql: &str, described: Described, widthless: bool) -> (Vec<String>, Vec<String>) {
    plan(&read_t(sql).unwrap(), &[Some(described)], widthless)
}

#[test]
fn a_table_is_made_as_written_with_innodb() {
    let sql = "\n CREATE TABLE `wp_t` (\n  id bigint(20) unsigned NOT NULL auto_increment,\n  \
               `Name` VARCHAR(191) default '' COLLATE utf8mb4_bin,\n  \
               at datetime NULL DEFAULT CURRENT_TIMESTAMP() ON UPDATE current_timestamp,\n  \
               n decimal(10,2) DEFAULT -1.5 NOT NULL,\n  e enum('a','b c') CHARACTER SET utf8mb4,\n  \
               u int UNIQUE KEY,\n v int UNIQUE,\n w int PRIMARY KEY,\n x char CHARSET latin1,\n y year NULL,\n  \
               PRIMARY KEY  (id),\n  UNIQUE INDEX n (`Name`(10), at),\n  FULLTEXT KEY f (e)\n) \
               DEFAULT CHARACTER SET = utf8mb4 COLLATE utf8mb4_unicode_520_ci ENGINE = InnoDB\n";
    let creates = read_t(sql).unwrap();
    let (made, answer) = plan(&creates, &[None], false);
    assert_eq!(answer, ["Created table `wp_t`"]);
    assert_eq!(creates.first().unwrap().table(), "wp_t");
    assert_eq!(
        made,
        [
            "CREATE TABLE `wp_t` (\n`id` bigint(20) UNSIGNED NOT NULL AUTO_INCREMENT,\n\
          `Name` varchar(191) DEFAULT '' COLLATE utf8mb4_bin,\n\
          `at` datetime NULL DEFAULT CURRENT_TIMESTAMP() ON UPDATE CURRENT_TIMESTAMP,\n\
          `n` decimal(10,2) DEFAULT -1.5 NOT NULL,\n\
          `e` enum('a','b c') CHARACTER SET utf8mb4,\n\
          `u` int UNIQUE KEY,\n`v` int UNIQUE,\n`w` int PRIMARY KEY,\n\
          `x` char CHARACTER SET latin1,\n`y` year NULL,\n\
          PRIMARY KEY (`id`),\nUNIQUE KEY `n` (`Name`(10),`at`),\nFULLTEXT KEY `f` (`e`)\n) \
          ENGINE=InnoDB DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci"
        ]
    );
}

/// An empty line makes nothing in a new table.
#[test]
fn an_empty_line_in_a_new_table() {
    let made = plan(&read_t(&table("a int,\n\n b int")).unwrap(), &[None], false).0;
    assert_eq!(
        made,
        ["CREATE TABLE `wp_t` (\n`a` int,\n`b` int\n) ENGINE=InnoDB DEFAULT CHARACTER SET utf8mb4"]
    );
}

#[test]
fn every_type_is_read() {
    let types = [
        "tinyint",
        "smallint(5)",
        "mediumint",
        "integer",
        "float",
        "double(8,2)",
        "numeric(4)",
        "tinytext",
        "mediumtext",
        "longtext",
        "text",
        "tinyblob",
        "blob",
        "mediumblob",
        "longblob",
        "date",
        "time",
        "timestamp",
        "json",
        "set('x')",
    ];
    for kind in types {
        let sql = table(&format!("c {kind} NOT NULL"));
        let made = plan(&read_t(&sql).unwrap(), &[None], false).0;
        assert!(
            made.first()
                .unwrap()
                .contains(&format!("`c` {kind} NOT NULL")),
            "{kind}"
        );
    }
}

#[test]
fn unsigned_follows_numbers_only() {
    assert!(read_t(&table("c float unsigned")).is_ok());
    assert!(read_t(&table("c decimal(4,1) UNSIGNED")).is_ok());
    assert!(refused(&table("c varchar(4) unsigned")).contains("attribute"));
    assert!(refused(&table("c int zerofill")).contains("attribute"));
}

#[test]
fn what_the_reader_refuses() {
    let cases = [
        (
            "INSERT INTO wp_t VALUES (1)",
            "CREATE TABLE statements only",
        ),
        ("create table wp_t (a int)", "CREATE TABLE statements only"),
        ("CREATE TABLE wp_t", "names its table"),
        ("CREATE TABLE IF EXISTS wp_t (a int)", "IF NOT EXISTS"),
        ("CREATE TABLE IF NOT EXISTS wp_t", "names its table"),
        ("CREATE TABLE wp_t(a int) x", "letters, digits"),
        ("CREATE TABLE `wp_t (a int)", "letters, digits"),
        ("CREATE TABLE `` (a int)", "letters, digits"),
        ("CREATE TABLE wp.t (a int)", "letters, digits"),
        ("CREATE TABLE wp_users (a int)", "[database] own"),
        ("CREATE TABLE xp_t (a int)", "[database] own"),
        ("CREATE TABLE wp_t x (a int)", "follow its name"),
        ("CREATE TABLE wp_t (a int", "not closed"),
        ("CREATE TABLE wp_t )a int(", "follow its name"),
    ];
    for (sql, why) in cases {
        let refusal = refused(&format!("{sql};"));
        assert!(refusal.contains(why), "{sql}: {refusal}");
    }
}

#[test]
fn what_a_line_refuses() {
    let cases = [
        (
            "a int,\n b text\n c",
            "a type, charset or collation is missing",
        ),
        ("a int -- x", "not a number"),
        ("a int # x", "'#' is not read"),
        ("a int /* x */", "'/' is not read"),
        ("a varchar(1) DEFAULT 'it\\'s'", "printable ASCII"),
        ("a varchar(1) DEFAULT 'é'", "printable ASCII"),
        ("a varchar(1) DEFAULT 'x", "' is not closed"),
        ("`a int", "` is not closed"),
        ("`a b` int", "not a name"),
        ("`` int", "not a name"),
        ("int", "a type, charset or collation is missing"),
        ("a 1.2.3", "not a number"),
        ("a int(-1)", "a length is missing"),
        ("a int(1.5)", "a length is missing"),
        ("a int(1", "not closed"),
        ("a decimal(4,)", "a length is missing"),
        ("a int(1,2)", "not closed"),
        ("a varchar", "takes a length"),
        ("a enum", "takes its values"),
        ("a enum(1)", "takes literals"),
        ("a enum('x' 'y')", "not closed"),
        ("a bit(1)", "not a column type"),
        ("a int NOT", "NULL is missing"),
        ("a int ON CURRENT_TIMESTAMP", "UPDATE is missing"),
        ("a timestamp DEFAULT NOW()", "CURRENT_TIMESTAMP is missing"),
        ("a timestamp DEFAULT CURRENT_TIMESTAMP(6)", "no precision"),
        ("a int PRIMARY", "KEY is missing"),
        ("a int CHARACTER utf8", "SET is missing"),
        ("a int COLLATE 'x'", "charset or collation is missing"),
        ("a int GENERATED ALWAYS AS (1)", "attribute"),
        ("a int COMMENT 'x'", "attribute"),
        ("a int REFERENCES wp_users (ID)", "attribute"),
        ("a int CHECK (a > 0)", "'>' is not read"),
        ("a\tint", "followed by a space"),
        ("`a`int", "followed by a space"),
        (&format!("{} int", "a".repeat(65)), "not a name"),
        ("PRIMARY (a)", "KEY is missing"),
        ("PRIMARY KEY a (b)", "follow a space"),
        ("PRIMARY KEY(a)", "follow a space"),
        ("KEY (a)", "has a name"),
        ("KEY a(b)", "follow a space"),
        ("KEY a (b", "not closed"),
        ("KEY a ()", "names its columns"),
        ("KEY a (b(1)", "not closed"),
        ("KEY a (b(x))", "a length is missing"),
        ("KEY a (b(1", "a prefix length is not closed"),
        ("a varchar(x)", "a length is missing"),
        (
            "a timestamp ON UPDATE NOW()",
            "CURRENT_TIMESTAMP is missing",
        ),
        ("a int CHARACTER SET 'x'", "charset or collation is missing"),
        ("a int CHARSET 'x'", "charset or collation is missing"),
        ("KEY a (b) USING BTREE", "ends with its columns"),
        ("UNIQUE a (b)", "KEY or INDEX"),
        ("FULLTEXT a (b)", "KEY or INDEX"),
        ("SPATIAL KEY a (b)", "dbDelta does not take"),
        ("`key` int", "dbDelta does not take"),
        ("index int", "follow a space"),
        (
            "CONSTRAINT f FOREIGN KEY (a) REFERENCES wp_posts (ID)",
            "type",
        ),
        ("a int)) ENGINE=MyISAM ((", "attribute"),
    ];
    for (lines, why) in cases {
        let refusal = refused(&table(lines));
        assert!(refusal.contains(why), "{lines}: {refusal}");
    }
}

#[test]
fn what_the_options_refuse() {
    let cases = [
        (") ENGINE=MyISAM", "InnoDB"),
        (") ENGINE=", "InnoDB"),
        (") TEMPORARY", "table option"),
        (") DEFAULT ENGINE=InnoDB", "table option"),
        (") CHARACTER utf8mb4", "SET is missing"),
        (") DATA DIRECTORY='/tmp'", "table option"),
        (") PARTITION BY HASH(a)", "a column has a name"),
        (") COMMENT='x'", "table option"),
        (") #", "'#' is not read"),
        (") COLLATE 'x'", "charset or collation is missing"),
    ];
    for (footer, why) in cases {
        let sql = format!("CREATE TABLE wp_t (\na int\n{footer}");
        let refusal = refused(&sql);
        assert!(refusal.contains(why), "{footer}: {refusal}");
    }
    let given =
        read_t("CREATE TABLE wp_t (\na int\n) CHARSET latin1 DEFAULT COLLATE=latin1_bin").unwrap();
    let made = plan(&given, &[None], false).0;
    assert!(
        made.first()
            .unwrap()
            .ends_with(") ENGINE=InnoDB CHARACTER SET latin1 DEFAULT COLLATE latin1_bin")
    );
}

#[test]
fn calls_split_at_semicolons_and_keep_the_last_of_a_table() {
    let sql = "CREATE TABLE wp_t (\na int\n);\n \n;CREATE TABLE wp_u (\nb int\n);CREATE TABLE `wp_t` (\nc int\n)";
    let creates = read_t(sql).unwrap();
    let (made, answer) = plan(&creates, &[None, None], false);
    assert_eq!(answer, ["Created table `wp_t`", "Created table wp_u"]);
    assert!(made.first().unwrap().contains("`c` int"));
    assert!(made.get(1).unwrap().contains("`b` int"));
    assert_eq!(read_t(" \n;\t").unwrap(), []);
    let too_long = format!("{};", " ".repeat(MAX_BYTES));
    assert!(read_t(&too_long).unwrap_err().contains("at most"));
    assert!(read_t(&" ".repeat(MAX_BYTES)).is_ok());
}

#[test]
fn if_not_exists_is_kept_under_if() {
    let sql =
        "CREATE TABLE IF NOT EXISTS wp_t (\na int\n);CREATE TABLE IF NOT EXISTS wp_u (\nb int\n)";
    let creates = read_t(sql).unwrap();
    assert_eq!(creates.len(), 1);
    let (made, answer) = plan(&creates, &[None], false);
    assert_eq!(answer, ["Created table IF"]);
    assert!(
        made.first()
            .unwrap()
            .starts_with("CREATE TABLE IF NOT EXISTS `wp_u` (")
    );
}

#[test]
fn own_names() {
    assert!(own_name("cf7_log"));
    assert!(own_name(&"a".repeat(MAX_NAME)));
    assert!(!own_name(&"a".repeat(MAX_NAME + 1)));
    assert!(!own_name(""));
    assert!(!own_name("Log"));
    assert!(!own_name("a-b"));
    assert!(!own_name("a`b"));
}

#[test]
fn types_compare_as_php_compares_them() {
    assert_eq!(without_width("bigint(20) unsigned"), "bigint unsigned");
    assert_eq!(without_width("decimal(10,2)"), "decimal(10,2)");
    assert_eq!(without_width("a(1)b(2)c"), "a(1)bc");
    assert_eq!(without_width("int()"), "int");
    assert_eq!(without_width("(1)"), "(1)");
    assert_eq!(without_width("x(1"), "x(1");
    assert_eq!(base(" int unsigned"), "int");
    assert_eq!(base(""), "");
    assert!(!changes("int(11)", "int(11)", false));
    assert!(!changes("int(11)", "int", false));
    assert!(changes("int(11)", "int(10)", false));
    assert!(!changes("int(11)", "int", true));
    assert!(changes("int(11)", "bigint", true));
    assert!(changes("varchar(1)", "varchar(2)", true));
    assert!(changes("tinyint(1)", "int", true));
    // WordPress 7.2: the width a server stores for a bare integer type.
    for (stored, written) in [
        ("tinyint(4)", "tinyint"),
        ("tinyint(3) unsigned", "tinyint unsigned"),
        ("smallint(6)", "smallint"),
        ("smallint(5) unsigned", "smallint unsigned"),
        ("mediumint(9)", "mediumint"),
        ("mediumint(8) unsigned", "mediumint unsigned"),
        ("int(11)", "int"),
        ("int(10) unsigned", "int unsigned"),
        ("bigint(20)", "bigint"),
        ("bigint(20) unsigned", "bigint unsigned"),
        ("int(11)", "integer"),
        ("int(10) unsigned", "integer unsigned"),
    ] {
        assert!(!changes(stored, written, false), "{stored} {written}");
    }
    assert!(changes("int(10)", "int", false));
    assert!(changes("int(11)", "int unsigned", false));
    assert!(changes("bigint(20)", "int", false));
    assert!(changes("int(11)", "int(10)", false));
    assert!(changes("int(11)", "integer(10)", false));
    assert!(changes("int", "bigint", false));
    assert!(changes("integer", "int", false));
    assert!(!changes("integerx", "integerx", false));
    assert!(!changes("integer_x", "integer_x", false));
    assert!(!changes("integer1", "integer1", false));
    assert!(!changes("int(11)", "integer", true));
    assert!(!changes("LONGTEXT", "text", false));
    assert!(changes("TEXT", "text", false));
    assert!(changes("decimal(4)", "decimal", true));
    assert!(changes("text", "longtext", false));
    assert!(changes("text", "text ", false));
    assert!(!changes("longblob", "blob", false));
    assert!(changes("tinyblob", "blob", false));
    assert!(changes("text", "blob", false));
}

#[test]
fn the_written_type_and_default() {
    assert_eq!(
        written_type("`a` INT(11) UNSIGNED NOT NULL"),
        "INT(11) UNSIGNED"
    );
    assert_eq!(written_type("a  int"), "");
    assert_eq!(written_type("a int unsignedx"), "int unsigned");
    assert_eq!(written_type("a int unsigne"), "int");
    assert_eq!(written_type("a decimal(10, 2)"), "decimal(10,");
    assert_eq!(written_default("a int Default '' x"), Some(""));
    assert_eq!(
        written_default("a int DEFAULT 'b' NULL DEFAULT 'c'"),
        Some("b")
    );
    assert_eq!(written_default("a int\tDEFAULT 'b'"), None);
    assert_eq!(written_default("a int DEFAULT 0"), None);
    assert_eq!(written_default("a enum('x DEFAULT ','y')"), Some(","));
}

#[test]
fn servers_that_leave_out_display_widths() {
    assert!(widthless("8.0.17"));
    assert!(widthless("8.4.3-commercial"));
    assert!(widthless("9.0"));
    assert!(!widthless("8.0.16"));
    assert!(!widthless("5.7.44-log"));
    assert!(!widthless("11.4.2-MariaDB-ubu2404"));
    assert!(!widthless(""));
}

#[test]
fn an_existing_table_is_changed_as_php_changes_it() {
    let sql = table(
        "id bigint(20) unsigned NOT NULL,\n  Name varchar(20) NOT NULL DEFAULT 'x',\n\n  \
         body text,\n  big longtext,\n  extra int DEFAULT '3',\n  extra int DEFAULT '4',\n  \
         PRIMARY KEY  (id),\n  KEY Name (Name(10)),\n  UNIQUE KEY u (body(5)),\n  \
         FULLTEXT KEY f (body),\n  KEY f2 (big),\n  KEY f2 (big),",
    );
    let described = Described {
        fields: vec![
            field("id", "bigint(20) unsigned", None),
            field("NAME", "varchar(10)", Some("y")),
            field("body", "longtext", None),
            field("big", "text", Some("z")),
            field("gone", "int(11)", None),
        ],
        indexes: vec![
            index_row("PRIMARY", "id", "0", "BTREE"),
            index_row("NAME", "Name", "1", "BTREE"),
            index_row("u", "body", "0", "BTREE"),
            index_row("f", "body", "1", "FULLTEXT"),
            index_row("s", "big", "1", "SPATIAL"),
            index_row("m", "id", "1", "BTREE"),
            index_row("m", "big", "1", "BTREE"),
        ],
    };
    let (statements, answer) = planned(&sql, described, false);
    assert_eq!(
        statements,
        [
            "ALTER TABLE `wp_t` CHANGE COLUMN `name` `Name` varchar(20) NOT NULL DEFAULT 'x'",
            "ALTER TABLE `wp_t` ALTER COLUMN `name` SET DEFAULT 'x'",
            "ALTER TABLE `wp_t` CHANGE COLUMN `big` `big` longtext",
            "ALTER TABLE `wp_t` ADD COLUMN `extra` int DEFAULT '4'",
            "ALTER TABLE `wp_t` ADD KEY `f2` (`big`)",
            "ALTER TABLE `wp_t` ADD KEY `f2` (`big`)",
        ]
    );
    assert_eq!(
        answer,
        [
            "Changed default value of wp_t.NAME from y to x",
            "Changed type of wp_t.big from text to longtext",
            "Added column wp_t.extra",
            "Added index wp_t  `` (``)",
            "Added index wp_t KEY `f2` (`big`)",
            "Added index wp_t KEY `f2` (`big`)",
        ]
    );
}

#[test]
fn display_widths_alone_change_nothing_on_newer_mysql() {
    let sql = table("a int NOT NULL,\nb int unsigned");
    let described = Described {
        fields: vec![field("a", "int", None), field("b", "int(9) unsigned", None)],
        indexes: Vec::new(),
    };
    let (statements, answer) = planned(&sql, described.clone(), true);
    assert_eq!((statements.len(), answer.len()), (0, 0));
    let (_, answer) = planned(&sql, described, false);
    assert_eq!(
        answer,
        ["Changed type of wp_t.b from int(9) unsigned to int unsigned"]
    );
}

#[test]
fn a_new_table_is_made_before_any_change() {
    let sql = "CREATE TABLE wp_t (\na int\n);CREATE TABLE wp_u (\nb int\n)";
    let creates = read_t(sql).unwrap();
    let described = Described {
        fields: vec![field("a", "bigint", None)],
        indexes: Vec::new(),
    };
    let (statements, answer) = plan(&creates, &[Some(described), None], false);
    assert!(
        statements
            .first()
            .unwrap()
            .starts_with("CREATE TABLE `wp_u`")
    );
    assert_eq!(
        statements.get(1).unwrap(),
        "ALTER TABLE `wp_t` CHANGE COLUMN `a` `a` int"
    );
    assert_eq!(
        answer,
        [
            "Created table wp_u",
            "Changed type of wp_t.a from bigint to int"
        ]
    );
}

/// The calls of the golden's cases, each with its case and step.
fn calls() -> Vec<(String, String, String)> {
    let mut calls: Vec<(String, String, String)> = Vec::new();
    for line in CASES.lines() {
        if let Some(head) = line.strip_prefix("@ ") {
            let (case, step) = head.split_once(' ').unwrap();
            calls.push((case.into(), step.into(), String::new()));
        } else if let Some((_, _, sql)) = calls.last_mut() {
            sql.push_str(line);
            sql.push('\n');
        }
    }
    calls
}

async fn show_create(writer: &Writer, table: &str) -> String {
    let sql = format!("SHOW CREATE TABLE `{table}`");
    let row = sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .fetch_one(&writer.pool)
        .await
        .unwrap();
    String::from_utf8(row.try_get_unchecked::<Vec<u8>, _>(1).unwrap()).unwrap()
}

/// Every call of the golden leaves the answer and the tables PHP's left.
#[tokio::test]
async fn the_port_does_what_php_does() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let names = own(&[
        "hsd_actions",
        "hsd_sessions",
        "hsd_order_stats",
        "hsd_redirection_items",
        "hsd_events",
        "hsd_log",
        "hsd_log_meta",
        "hsd_widths",
        "ext_log",
    ]);
    for name in &names {
        writer.drop_own(name).await.unwrap();
    }
    let mut golden = GOLDENS[usize::from(hyscribe_testkit::mysql())].lines();
    for (case, step, sql) in calls() {
        let sql = sql
            .trim_end_matches('\n')
            .replace("{prefix}", "wp_")
            .replace("{charset_collate}", &writer.charset_collate());
        let creates = read(&sql, "wp_", &names).unwrap();
        let mut tables: Vec<&str> = Vec::new();
        for create in &creates {
            if !tables.contains(&create.table()) {
                tables.push(create.table());
            }
        }
        let done = writer.delta(&creates).await.unwrap();
        let mut shown = Vec::new();
        for table in &tables {
            shown.push(show_create(&writer, table).await);
        }
        let row = golden.next().unwrap();
        let fields: Vec<&str> = row.split('\t').collect();
        let php = |at: usize| {
            String::from_utf8(hyscribe_testkit::unhex(fields.get(at).unwrap())).unwrap()
        };
        assert_eq!(fields.get(..2).unwrap(), [case.as_str(), step.as_str()]);
        assert_eq!(done.done.join("\n"), php(2), "{case} {step}");
        assert_eq!(shown.join("\n;\n"), php(3), "{case} {step}");
        // MySQL refuses a text column in a key without a length; PHP goes on.
        let refused = done.failed.concat().contains("BLOB/TEXT column 'args'");
        assert!(
            done.failed.is_empty() | (refused & hyscribe_testkit::mysql()),
            "{case} {step}: {:?}",
            done.failed
        );
    }
    assert_eq!(golden.next(), None);
    for name in &names {
        writer.drop_own(name).await.unwrap();
    }
}

#[tokio::test]
async fn statements_that_fail_are_told_and_the_rest_run() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let names = own(&["hsd_bad", "hsd_good"]);
    let sql =
        "CREATE TABLE wp_hsd_bad (\na int\n) CHARSET nosuch;CREATE TABLE wp_hsd_good (\nb int\n)";
    let creates = read(sql, "wp_", &names).unwrap();
    let done = writer.delta(&creates).await.unwrap();
    assert_eq!(
        done.done,
        ["Created table wp_hsd_bad", "Created table wp_hsd_good"]
    );
    assert_eq!(done.failed.len(), 1);
    assert!(
        show_create(&writer, "wp_hsd_good")
            .await
            .contains("`b` int")
    );
    writer.truncate_own("hsd_good").await.unwrap();
    assert!(writer.truncate_own("hsd_bad").await.is_err());
    writer.drop_own("hsd_good").await.unwrap();
    writer.drop_own("hsd_good").await.unwrap();
    assert!(
        writer
            .drop_own("../x")
            .await
            .unwrap_err()
            .to_string()
            .contains("own table")
    );
    assert!(writer.truncate_own("X").await.is_err());
    writer.pool.close().await;
    assert!(writer.drop_own("hsd_good").await.is_err());
}

#[test]
fn the_charset_and_collation_as_wpdb_gives_them() {
    let collate = charset_collate;
    let mb4 = "DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_520_ci";
    assert_eq!(collate("utf8mb4"), mb4);
    assert_eq!(collate("utf8"), mb4);
    assert_eq!(collate("latin1"), "DEFAULT CHARACTER SET latin1");
    assert_eq!(collate(""), "");
}

/// `SHOW CREATE TABLE wp_comments` as PHP leaves it before, after a plugin
/// adds the test extension's declared indexes, after it adds them again and
/// after they are dropped, over the fixture's engine.
const CORE_INDEX: [&str; 2] = [
    include_str!("../../tests/golden/core-index.tsv"),
    include_str!("../../tests/golden/core-index-mysql.tsv"),
];

/// Adding the declared indexes to `wp_comments`, again, and dropping them
/// leave the table as PHP's `ALTER TABLE` leaves it; names a declaration
/// does not take are refused before any statement.
#[tokio::test]
async fn core_indexes_are_added_and_dropped_as_php() {
    let _one = ONE_AT_A_TIME.lock().await;
    let db = Database {
        name: "wordpress_saves".into(),
        ..hyscribe_testkit::fixture_database()
    };
    let writer = Writer::open(&db, Mode::Primary).await.unwrap().unwrap();
    let golden = CORE_INDEX[usize::from(hyscribe_testkit::mysql())];
    let php = |step: &str| {
        let row = golden
            .lines()
            .find(|line| line.starts_with(&format!("{step}\t")));
        String::from_utf8(hyscribe_testkit::unhex(
            row.unwrap().split('\t').nth(1).unwrap(),
        ))
        .unwrap()
    };
    let indexes = [
        ("ext_idx_comment_type", &["comment_type"][..]),
        (
            "ext_idx_approved_type",
            &["comment_approved", "comment_type", "comment_post_ID"],
        ),
    ];
    let columns = |of: &[&str]| of.iter().map(|c| c.to_string()).collect::<Vec<String>>();
    let all = async |add: bool| {
        let mut changed = Vec::new();
        for (name, of) in indexes {
            let of = columns(of);
            let of = add.then_some(of.as_slice());
            changed.push(writer.core_index(("comments", name), of).await.unwrap());
        }
        changed
    };
    assert_eq!(all(false).await, [false, false]);
    assert_eq!(show_create(&writer, "wp_comments").await, php("before"));
    assert_eq!(all(true).await, [true, true]);
    assert_eq!(show_create(&writer, "wp_comments").await, php("added"));
    assert_eq!(all(true).await, [false, false]);
    assert_eq!(show_create(&writer, "wp_comments").await, php("again"));
    assert_eq!(all(false).await, [true, true]);
    assert_eq!(show_create(&writer, "wp_comments").await, php("dropped"));
    let refused = async |(table, name): (&str, &str), of: Option<&[String]>| {
        writer
            .core_index((table, name), of)
            .await
            .unwrap_err()
            .to_string()
    };
    let type_column = columns(&["comment_type"]);
    assert!(
        refused(("comments", "Ext_idx"), None)
            .await
            .contains("declared index")
    );
    assert!(
        refused(("comments", ""), None)
            .await
            .contains("declared index")
    );
    let longest = "x".repeat(64);
    assert!(
        !writer
            .core_index(("comments", &longest), None)
            .await
            .unwrap()
    );
    let long = "x".repeat(65);
    assert!(
        refused(("comments", &long), None)
            .await
            .contains("declared index")
    );
    for bad in [&[][..], &["comment-type".to_string()][..]] {
        let named = refused(("comments", "ext_idx"), Some(bad)).await;
        assert!(named.contains("declared index"), "{named}");
    }
    let table = refused(("../x", "ext_idx"), Some(type_column.as_slice())).await;
    assert!(table.contains("own table"), "{table}");
    writer.pool.close().await;
    assert!(
        writer
            .core_index(("comments", "ext_idx"), None)
            .await
            .is_err()
    );
}
