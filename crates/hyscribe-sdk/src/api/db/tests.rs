// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `$wpdb` against the test host: the statements each call sends, and how
//! the answers are kept and shaped.

use alloc::string::ToString;

use super::*;
use crate::Plugin;
use crate::sys::db::Answer;
use crate::test::Host;

struct Bare;

impl Plugin for Bare {
    fn init() -> Result<(), String> {
        Ok(())
    }
    fn activate() -> Result<(), String> {
        Ok(())
    }
    fn deactivate() -> Result<(), String> {
        Ok(())
    }
    fn invoke(_: u32, _: Vec<Value>) -> Result<Value, String> {
        Ok(Value::Null)
    }
}

fn bytes(text: &str) -> Field {
    Some(text.as_bytes().to_vec())
}

/// A host whose next statements answer `answers`.
fn answering(answers: Vec<Result<Answer, SdkError>>) -> Host<Bare> {
    let host = Host::<Bare>::new();
    host.state(|state| state.answers = answers.into());
    host
}

fn rows(query: &str, columns: &[&str], rows: &[&[Option<&str>]]) -> Result<Answer, SdkError> {
    let field = |field: &Option<&str>| field.map(|text| text.as_bytes().to_vec());
    let columns = columns.iter().map(ToString::to_string).collect();
    let rows = rows
        .iter()
        .map(|row| row.iter().map(field).collect())
        .collect();
    Ok((query.into(), columns, rows, 0, 0, None))
}

fn wrote(query: &str, rows_affected: u64, insert_id: u64) -> Result<Answer, SdkError> {
    Ok((
        query.into(),
        Vec::new(),
        Vec::new(),
        rows_affected,
        insert_id,
        None,
    ))
}

fn failed(query: &str, error: &str) -> Result<Answer, SdkError> {
    Ok((
        query.into(),
        Vec::new(),
        Vec::new(),
        0,
        0,
        Some(error.into()),
    ))
}

/// What the host was sent, each statement's pieces.
fn sent(host: &Host<Bare>) -> Vec<Prepared> {
    host.state(|state| state.statements.iter().cloned().map(Prepared).collect())
}

#[test]
fn prepared_pieces_join_as_plugins_join_them() {
    let host = answering(vec![]);
    let ids = [1, 2].map(|id| prepare("%d", &[Value::Int(id)]));
    let statement = prepare("SELECT * FROM t WHERE a = %s", &["x".into()])
        + " AND id IN ("
        + Prepared::join(", ", ids)
        + ")";
    let mut db = Db::default();
    assert_eq!(db.query(statement.clone()), Some(0));
    assert_eq!(db.query(String::from("SELECT 1")), Some(0));
    let pieces: Vec<(String, Option<Vec<Value>>)> = statement
        .0
        .iter()
        .map(|(query, args)| {
            let args = args
                .clone()
                .map(|args| args.into_iter().map(Value::__from_wit).collect());
            (query.clone(), args)
        })
        .collect();
    let expected = [
        ("SELECT * FROM t WHERE a = %s", Some(vec![Value::from("x")])),
        (" AND id IN (", None),
        ("%d", Some(vec![Value::Int(1)])),
        (", ", None),
        ("%d", Some(vec![Value::Int(2)])),
        (")", None),
    ]
    .map(|(query, args)| (query.to_string(), args));
    assert_eq!(pieces, expected);
    assert_eq!(sent(&host), [statement, Prepared::from("SELECT 1")]);
    assert_eq!(Prepared::join(", ", []), Prepared::default());
}

#[test]
fn query_answers_as_wpdb_by_the_statement_kind() {
    let host = answering(vec![
        rows("SELECT `a` FROM `wp_t`", &["a"], &[&[Some("1")], &[None]]),
        wrote("INSERT INTO `wp_t` (`a`) VALUES (?)", 1, 7),
        wrote("UPDATE `wp_t` SET `a` = ?", 3, 0),
        wrote("TRUNCATE TABLE `wp_t`", 0, 0),
        failed(
            "INSERT INTO `wp_t` (`a`) VALUES (?)",
            "Duplicate entry '1' for key 'PRIMARY'",
        ),
        Err(SdkError::Denied(
            "wp_users is not a table [database] grants".into(),
        )),
    ]);
    let mut db = Db::default();
    assert_eq!(db.query("SELECT a FROM wp_t"), Some(2));
    assert_eq!((db.num_rows, db.rows_affected), (2, 0));
    assert_eq!(db.query("INSERT INTO wp_t (a) VALUES ('1')"), Some(1));
    assert_eq!((db.num_rows, db.rows_affected, db.insert_id), (0, 1, 7));
    assert_eq!(db.query("UPDATE wp_t SET a = '2'"), Some(3));
    assert_eq!((db.rows_affected, db.insert_id), (3, 7));
    assert_eq!(db.query("TRUNCATE TABLE wp_t"), Some(1));
    assert_eq!((db.num_rows, db.rows_affected), (0, 0));
    assert_eq!(db.last_query, "TRUNCATE TABLE `wp_t`");
    assert_eq!(db.query("INSERT INTO wp_t (a) VALUES ('1')"), None);
    assert_eq!(db.last_error, "Duplicate entry '1' for key 'PRIMARY'");
    assert_eq!(db.insert_id, 0);
    assert_eq!(db.last_query, "INSERT INTO `wp_t` (`a`) VALUES (?)");
    assert_eq!(db.query("SELECT user_pass FROM wp_users"), None);
    assert_eq!(db.last_error, "wp_users is not a table [database] grants");
    assert_eq!(db.last_query, "");
    assert_eq!(db.query("SELECT 1"), Some(0));
    assert_eq!(db.last_error, "");
    core::mem::drop(host);
}

#[test]
fn a_failed_update_keeps_the_insert_id() {
    let host = answering(vec![
        wrote("INSERT INTO `wp_t` (`a`) VALUES (?)", 1, 7),
        failed("UPDATE `wp_t` SET `a` = ?", "Deadlock found"),
        Err(SdkError::Invalid("not allowed: the function SLEEP".into())),
        Err(SdkError::Failed("the site is read only".into())),
    ]);
    let mut db = Db::default();
    db.query("INSERT INTO wp_t (a) VALUES ('1')");
    assert_eq!(db.query("UPDATE wp_t SET a = '2'"), None);
    assert_eq!(
        (db.insert_id, db.last_error.as_str()),
        (7, "Deadlock found")
    );
    assert_eq!(db.query("SELECT SLEEP(1)"), None);
    assert_eq!(db.last_error, "not allowed: the function SLEEP");
    assert_eq!(db.query("DELETE FROM wp_t"), None);
    assert_eq!(db.last_error, "the site is read only");
    core::mem::drop(host);
}

const COLUMNS: [&str; 3] = ["id", "name", "id"];

fn three_rows() -> Result<Answer, SdkError> {
    rows(
        "SELECT",
        &COLUMNS,
        &[
            &[Some("1"), Some("a"), Some("10")],
            &[Some("2"), Some(""), Some("10")],
            &[None, None, Some("20")],
        ],
    )
}

#[test]
fn get_results_by_output() {
    let host = answering(vec![three_rows(), three_rows(), three_rows(), three_rows()]);
    let mut db = Db::default();
    let row = |id: &str, name: Option<&str>| {
        Row(vec![
            ("id".into(), bytes(id)),
            ("name".into(), name.and_then(bytes)),
        ])
    };
    let object = Results::Rows(vec![
        row("10", Some("a")),
        row("10", Some("")),
        row("20", None),
    ]);
    assert_eq!(db.get_results("SELECT", Output::Object), object);
    assert_eq!(db.get_results("SELECT", Output::ArrayA), object);
    assert_eq!(
        db.get_results("SELECT", Output::ArrayN),
        Results::Numbered(vec![
            vec![bytes("10"), bytes("a")],
            vec![bytes("10"), bytes("")],
            vec![bytes("20"), None],
        ])
    );
    assert_eq!(
        db.get_results("SELECT", Output::ObjectK),
        Results::Keyed(vec![
            (b"10".to_vec(), row("10", Some("a"))),
            (b"20".to_vec(), row("20", None)),
        ])
    );
    core::mem::drop(host);
    let host = answering(vec![rows("SELECT", &["k"], &[&[None], &[Some("")]])]);
    assert_eq!(
        db.get_results("SELECT", Output::ObjectK),
        Results::Keyed(vec![(Vec::new(), Row(vec![("k".into(), None)]))])
    );
    core::mem::drop(host);
    let host = answering(vec![failed("SELECT", "gone")]);
    assert_eq!(
        db.get_results("SELECT", Output::Object),
        Results::Rows(vec![])
    );
    core::mem::drop(host);
}

#[test]
fn rows_vars_and_columns() {
    let host = answering(vec![three_rows(); 8]);
    let mut db = Db::default();
    let first = db.get_row("SELECT", 0).unwrap_or_default();
    assert_eq!(first.get("name"), Some(&bytes("a")));
    assert_eq!(first.text("id"), Some("10"));
    assert_eq!(first.get("missing"), None);
    assert_eq!(first.text("missing"), None);
    let last = db.get_row("SELECT", 2).unwrap_or_default();
    assert_eq!(last.text("name"), None);
    assert_eq!(db.get_row("SELECT", 3), None);
    assert_eq!(db.get_var("SELECT", 0, 3), None);
    assert_eq!(db.get_var("SELECT", 1, 0), bytes("a"));
    assert_eq!(db.get_var("SELECT", 1, 1), None);
    assert_eq!(db.get_var("SELECT", 2, 0), None);
    assert_eq!(db.get_col("SELECT", 1), [bytes("a"), None, None]);
    core::mem::drop(host);
    let host = answering(vec![rows("SELECT", &["b"], &[&[Some("\u{fffd}")]])]);
    let mut row = db.get_row("SELECT", 0).unwrap_or_default();
    row.0[0].1 = Some(vec![0xff]);
    assert_eq!(row.text("b"), None);
    core::mem::drop(host);
}

#[test]
fn helpers_prepare_the_statements_php_prepares() {
    let host = answering(vec![
        wrote("INSERT INTO `wp_t` (`a`) VALUES (?)", 1, 4),
        wrote("REPLACE INTO `wp_t` (`a`) VALUES (?)", 2, 5),
        wrote("UPDATE `wp_t` SET `a` = ?", 1, 0),
        wrote("DELETE FROM `wp_t` WHERE `a` = ?", 1, 0),
    ]);
    host.state(|state| state.columns.insert("wp_t".into(), t_columns()));
    let mut db = Db::default();
    let data = [
        ("post_id", Value::from("7")),
        ("message", Value::from("hi")),
        ("note", Value::Null),
        ("level", Value::Int(3)),
    ];
    assert_eq!(db.insert("wp_t", &data, &[]), Some(1));
    assert_eq!(db.insert_id, 4);
    assert_eq!(db.replace("wp_t", &data, &["%s", "", "%f"]), Some(2));
    assert_eq!(db.insert_id, 5);
    let set = [("message", Value::Null), ("level", Value::Int(4))];
    let at = [
        ("id", Value::Int(1)),
        ("parent", Value::Null),
        ("ID", Value::Int(2)),
    ];
    assert_eq!(db.update("wp_t", &set, &at, &["%d", "0"], &[]), Some(1));
    assert_eq!(
        db.delete("wp_t", &[("count", Value::Int(1))], &["%f"]),
        Some(1)
    );
    let values = |values: &[Value]| values.to_vec();
    assert_eq!(
        sent(&host),
        [
            prepare(
                "INSERT INTO `wp_t` (`post_id`, `message`, `note`, `level`) VALUES (%d, %s, NULL, %s)",
                &values(&["7".into(), "hi".into(), Value::Int(3)]),
            ),
            prepare(
                "REPLACE INTO `wp_t` (`post_id`, `message`, `note`, `level`) VALUES (%s, %s, NULL, %s)",
                &values(&["7".into(), "hi".into(), Value::Int(3)]),
            ),
            prepare(
                "UPDATE `wp_t` SET `message` = NULL, `level` = %d WHERE `id` = %s AND `parent` IS NULL AND `ID` = %d",
                &values(&[Value::Int(4), Value::Int(1), Value::Int(2)]),
            ),
            prepare(
                "DELETE FROM `wp_t` WHERE `count` = %f",
                &values(&[Value::Int(1)])
            ),
        ]
    );
    core::mem::drop(host);
}

#[test]
fn esc_like_escapes_the_wildcards_and_backslash() {
    assert_eq!(esc_like(r"50%_off\now"), r"50\%\_off\\now");
    assert_eq!(esc_like("plain"), "plain");
}

const UTF8MB4: &str = "utf8mb4_unicode_520_ci";

fn col(name: &str, ty: &str, collation: Option<&str>) -> ColumnMeta {
    (name.into(), ty.into(), collation.map(Into::into))
}

/// The table `wp_t` the helpers' tests write.
fn t_columns() -> Vec<ColumnMeta> {
    vec![
        col("id", "bigint(20) unsigned", None),
        col("post_id", "bigint(20)", None),
        col("message", "varchar(5)", Some(UTF8MB4)),
        col("note", "text", Some(UTF8MB4)),
        col("level", "varchar(10)", Some("utf8mb3_general_ci")),
        col("name", "varchar(5)", Some("latin1_swedish_ci")),
        col("code", "char(3)", Some("ascii_general_ci")),
        col("count", "int(11)", None),
    ]
}

#[test]
fn a_table_s_charset_as_get_table_charset_reads_it() {
    let charset = |collations: &[Option<&str>]| {
        let columns: Vec<ColumnMeta> = collations
            .iter()
            .map(|c| col("c", "varchar(5)", *c))
            .collect();
        table_charset(&columns)
    };
    assert_eq!(charset(&[]), None);
    assert_eq!(charset(&[None, Some("")]), None);
    assert_eq!(
        charset(&[Some(UTF8MB4), Some(UTF8MB4)]),
        Some("utf8mb4".into())
    );
    assert_eq!(charset(&[Some("UTF8MB4_bin")]), Some("utf8mb4".into()));
    assert_eq!(charset(&[Some("utf8mb3_general_ci")]), Some("utf8".into()));
    assert_eq!(charset(&[Some("latin1_swedish_ci")]), Some("latin1".into()));
    let mixed = [Some("utf8_general_ci"), Some("utf8mb3_bin")];
    assert_eq!(charset(&mixed), Some("utf8".into()));
    assert_eq!(
        charset(&[Some("latin1_swedish_ci"), Some(UTF8MB4)]),
        Some("utf8mb4".into())
    );
    assert_eq!(
        charset(&[Some("utf8mb3_bin"), Some(UTF8MB4)]),
        Some("utf8".into())
    );
    let three = [Some("latin1_bin"), Some(UTF8MB4), Some("ascii_bin")];
    assert_eq!(charset(&three), Some("ascii".into()));
    let blob = [col("t", "text", Some(UTF8MB4)), col("b", "LONGBLOB", None)];
    assert_eq!(table_charset(&blob), Some("binary".into()));
}

#[test]
fn a_column_s_charset_and_length_as_php_reads_them() {
    let columns = t_columns();
    assert_eq!(column_charset(&columns, "MESSAGE"), Some("utf8mb4".into()));
    assert_eq!(column_charset(&columns, "level"), Some("utf8mb3".into()));
    assert_eq!(column_charset(&columns, "id"), None);
    assert_eq!(column_charset(&[col("e", "text", Some(""))], "e"), None);
    // A column the table does not have takes the table's charset.
    assert_eq!(column_charset(&columns, "nope"), Some("ascii".into()));
    let length = |ty: &str| column_length(&[col("c", ty, None)], "c");
    assert_eq!(length("char(3)"), Some((false, 3)));
    assert_eq!(length("VARCHAR(20)"), Some((false, 20)));
    assert_eq!(length("char"), Some((false, 0)));
    assert_eq!(length("binary(4)"), Some((true, 4)));
    assert_eq!(length("varbinary(16)"), Some((true, 16)));
    assert_eq!(length("tinyblob"), Some((true, 255)));
    assert_eq!(length("tinytext"), Some((true, 255)));
    assert_eq!(length("blob"), Some((true, 65_535)));
    assert_eq!(length("text"), Some((true, 65_535)));
    assert_eq!(length("mediumblob"), Some((true, 16_777_215)));
    assert_eq!(length("mediumtext"), Some((true, 16_777_215)));
    assert_eq!(length("longblob"), Some((true, 4_294_967_295)));
    assert_eq!(length("longtext"), Some((true, 4_294_967_295)));
    assert_eq!(length("int(11) unsigned"), None);
    assert_eq!(column_length(&columns, "nope"), None);
}

#[test]
fn values_php_would_strip_or_cut() {
    let chars = Some((false, 5));
    let bytes = Some((true, 5));
    assert_eq!(changed("anything at all", None, chars), Some(false));
    assert_eq!(changed("abcde", Some("utf8mb4"), chars), Some(false));
    assert_eq!(changed("abcdef", Some("utf8mb4"), chars), Some(true));
    assert_eq!(changed("abcdef", Some("ascii"), None), Some(false));
    assert_eq!(changed("ééééé", Some("utf8mb4"), chars), Some(false));
    assert_eq!(changed("éééééé", Some("utf8mb4"), chars), Some(true));
    assert_eq!(changed("ééé", Some("utf8mb4"), bytes), Some(true));
    assert_eq!(changed("éé", Some("utf8mb4"), bytes), Some(false));
    assert_eq!(changed("ééé", Some("latin1"), chars), Some(true));
    assert_eq!(changed("éé", Some("latin1"), chars), Some(false));
    assert_eq!(changed("a😀", Some("utf8mb4"), chars), Some(false));
    assert_eq!(changed("a😀", Some("utf8mb3"), chars), Some(true));
    assert_eq!(changed("a😀", Some("utf8"), None), Some(true));
    assert_eq!(changed("aé", Some("utf8"), None), Some(false));
    assert_eq!(changed("é", Some("ascii"), chars), None);
    assert_eq!(changed("é", Some("binary"), None), None);
}

#[test]
fn helpers_answer_false_where_php_s_do() {
    let host = answering(vec![wrote("INSERT INTO `wp_t` (`count`) VALUES (1)", 1, 9)]);
    host.state(|state| state.columns.insert("wp_t".into(), t_columns()));
    let mut db = Db::default();
    let one = |field: &'static str, value: &str| [(field, Value::from(value))];
    assert_eq!(db.insert("wp_t", &one("message", "abcdef"), &[]), None);
    assert_eq!(
        db.last_error,
        "WordPress database error: Processing the value for the following field failed: \
         message. The supplied value may be too long or contains invalid data."
    );
    let two = [
        ("message", Value::from("abcdef")),
        ("code", Value::from("abcd")),
    ];
    assert_eq!(db.replace("wp_t", &two, &[]), None);
    assert_eq!(
        db.last_error,
        "WordPress database error: Processing the values for the following fields failed: \
         message, code. The supplied values may be too long or contain invalid data."
    );
    let fits = one("message", "ab");
    assert_eq!(
        db.update("wp_t", &fits, &one("code", "abcd"), &[], &[]),
        None
    );
    assert!(db.last_error.ends_with(
        "field failed: code. The supplied value may be too long or contains invalid data."
    ));
    assert_eq!(
        db.update("wp_t", &one("code", "abcd"), &fits, &[], &[]),
        None
    );
    assert!(db.last_error.ends_with(
        "field failed: code. The supplied value may be too long or contains invalid data."
    ));
    assert_eq!(db.delete("wp_t", &one("code", "é"), &[]), None);
    assert_eq!(
        db.last_error,
        "code is in the character set ascii, whose conversion the host does not serve"
    );
    // Numbers, and fields written as `%d` or `%f`, are not looked at.
    let numbers = [
        ("count", Value::Int(1)),
        ("message", Value::from("abcdefgh")),
    ];
    assert_eq!(db.insert("wp_t", &numbers, &["%s", "%f"]), Some(1));
    assert_eq!(db.insert("wp_none", &one("count", "1"), &["%d"]), Some(0));
    assert_eq!(db.insert("wp_none", &one("note", "1"), &[]), None);
    assert_eq!(db.last_error, "no table wp_none");
    let sent = sent(&host);
    assert_eq!(sent.len(), 2);
    core::mem::drop(host);
}

/// `table_exists`, `column_exists` and `indexes` ask the host about a
/// table: a column is matched without regard to case, a table that is not
/// there has no column and its indexes fail.
#[test]
fn a_table_s_shape_is_asked_of_the_host() {
    let host = Host::<Bare>::new();
    let index = |name: &str, columns: &[&str], unique| {
        let columns = columns.iter().map(ToString::to_string).collect();
        (name.to_string(), columns, unique)
    };
    let shown = vec![
        index("PRIMARY", &["id"], true),
        index("c", &["a", "b"], false),
    ];
    host.state(|state| {
        state.columns.insert("wp_t".into(), t_columns());
        state.table_indexes.insert("wp_t".into(), shown.clone());
    });
    assert_eq!(table_exists("wp_t"), Ok(true));
    assert_eq!(table_exists("wp_nope"), Ok(false));
    assert_eq!(column_exists("wp_t", "MESSAGE"), Ok(true));
    assert_eq!(column_exists("wp_t", "nope"), Ok(false));
    assert_eq!(column_exists("wp_nope", "id"), Ok(false));
    assert_eq!(indexes("wp_t"), Ok(shown));
    assert_eq!(
        indexes("wp_nope"),
        Err(SdkError::Failed("no table wp_nope".into()))
    );
    core::mem::drop(host);
}
