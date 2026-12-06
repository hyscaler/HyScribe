// SPDX-License-Identifier: AGPL-3.0-or-later

use super::*;
use crate::tests::fixture;

/// A record answers as the row it was made from, and weighs its bytes.
#[tokio::test]
async fn a_record_keeps_the_rows_values_and_types() {
    let db = fixture().await;
    let sql =
        "SELECT 'ab' AS word, NULL AS nothing, CAST(7 AS UNSIGNED) AS n FROM wp_posts LIMIT 2";
    let rows = sqlx::query(sql).fetch_all(&db.pool).await.unwrap();
    let records = Record::all(&rows);
    assert_eq!(records.len(), 2);
    use sqlx::Row as _;
    for index in ["word", "nothing", "n"] {
        let value = rows[0]
            .try_get_unchecked::<Option<&[u8]>, _>(index)
            .unwrap();
        assert_eq!(records[0].cell(index).unwrap().1, value);
        assert_eq!(Record::of(&rows[0]).cell(index).unwrap().1, value);
    }
    assert_eq!(records[1].cell(0usize).unwrap().1, Some(&b"ab"[..]));
    assert_eq!(
        records[1].cell(1usize).unwrap(),
        (records[0].cell("nothing").unwrap())
    );
    assert!(records[0].cell(3usize).is_err());
    let missing = records[0].cell("absent").unwrap_err().to_string();
    assert!(missing.contains("\"absent\""), "{missing}");
    let columns: usize = ["word", "nothing", "n"]
        .iter()
        .map(|n| n.len())
        .sum::<usize>()
        + records[0].columns.iter().map(|c| c.ty.len()).sum::<usize>();
    let bytes: usize = (0..3usize)
        .map(|i| records[0].cell(i).unwrap().1.map_or(0, <[u8]>::len))
        .sum();
    assert_eq!(bytes, 2 + records[0].cell("n").unwrap().1.unwrap().len());
    let weight = 3 * COLUMN + columns + 2 * (3 * VALUE + bytes + ROW);
    assert_eq!(Record::weight(&records), weight);
    assert_eq!(Record::weight(&[]), 0);
    assert!(Record::all(&[]).is_empty());
    let mut columns = crate::Columns::new(&records[0]);
    assert_eq!(columns.bytes("word"), b"ab");
    assert!(columns.bytes("nothing").is_empty());
    assert!(
        columns
            .finish(())
            .unwrap_err()
            .to_string()
            .contains("\"nothing\"")
    );
    let null = null("x").to_string();
    assert!(null.contains("\"x\""), "{null}");
}
