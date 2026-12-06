//! FNOX-SJ-ARRW-2 court: a real in-process DuckDB query crosses into avec-arrow
//! and back; row count, every cell and the null bitmap must match the source.

use frozen_duckdb::arrow::array::{Array, Int32Array, StringArray};
use frozen_duckdb::arrow::record_batch::RecordBatch;
use frozen_duckdb::duckdb::arrow_avec::{export_batch, import_utf8, AvecColumn};
use frozen_duckdb::Connection;

#[test]
fn duckdb_batch_crosses_c_abi_into_avec_arrow() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE t(i INTEGER, s VARCHAR, n INTEGER);
         INSERT INTO t VALUES (1, 'alpha', 10), (2, '', NULL), (3, NULL, 30), (NULL, 'delta', NULL);",
    )
    .unwrap();
    let mut stmt = conn.prepare("SELECT i, s, n FROM t ORDER BY rowid").unwrap();
    let batches: Vec<RecordBatch> = stmt.query_arrow([]).unwrap().collect();
    assert!(!batches.is_empty());

    let mut total = 0;
    for batch in &batches {
        let avec = export_batch(batch).expect("export");
        assert_eq!(avec.rows, batch.num_rows());
        total += avec.rows;
        assert_eq!(avec.columns.len(), 3);

        for (idx, col) in avec.columns.iter().enumerate() {
            match col {
                AvecColumn::Int32(c) => {
                    let src = batch
                        .column(idx)
                        .as_any()
                        .downcast_ref::<Int32Array>()
                        .unwrap();
                    assert_eq!(c.len(), src.len());
                    assert_eq!(c.null_count() as usize, src.null_count());
                    let back = c.import().expect("import");
                    let want: Vec<Option<i32>> = (0..src.len())
                        .map(|r| (!src.is_null(r)).then(|| src.value(r)))
                        .collect();
                    assert_eq!(back, want, "column {idx}");
                }
                AvecColumn::Utf8(v) => {
                    let src = batch
                        .column(idx)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(v.len(), src.len());
                    assert!(v.offsets_monotonic());
                    let want: Vec<Option<String>> = (0..src.len())
                        .map(|r| (!src.is_null(r)).then(|| src.value(r).to_string()))
                        .collect();
                    assert_eq!(import_utf8(v), want, "column {idx}");
                }
            }
        }
    }
    assert_eq!(total, 4);
}
