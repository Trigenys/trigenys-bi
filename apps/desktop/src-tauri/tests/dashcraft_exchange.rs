//! Cross-engine migration qualification: actual DashCraft synthetic output,
//! decoded through the existing VetroBI DuckDbStore (not a second importer).
use std::{fs, path::PathBuf};
use serde_json::Value;
use sha2::{Digest, Sha256};
use vetrobi_lib::engine::DuckDbStore;

#[test]
#[ignore = "requires synthetic DashCraft stage; dedicated CI invokes explicitly"]
fn synthetic_dashcraft_orders_ingestion() {
    let dir = PathBuf::from(std::env::var_os("TRIGENYS_DASHCRAFT_STAGE")
        .expect("synthetic stage directory required"));
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["schemaVersion"], 1);
    assert_eq!(manifest["source"], "synthetic-acme");
    assert_eq!(manifest["upstream"], "31343b2f366d665f43a0658191df960ab87eee75");
    let path = dir.join("orders.parquet");
    let metadata = dir.join("model.json");
    for (file, hash) in [(&path, &manifest["table"]["sha256"]), (&metadata, &manifest["metadata"]["sha256"])] {
        let digest = format!("{:x}", Sha256::digest(fs::read(file).unwrap()));
        assert_eq!(hash.as_str().unwrap(), digest);
    }
    let model: Value = serde_json::from_slice(&fs::read(metadata).unwrap()).unwrap();
    assert_eq!(model["schemaVersion"], 1);
    // Independent expected values pinned from the upstream synthetic oracle;
    // do not derive expected totals from the exported Parquet.
    assert_eq!(manifest["expected"]["rows"], 3900);
    assert_eq!(manifest["expected"]["units"], 6415);
    assert_eq!(manifest["expected"]["sales"], 894300.5);
    let db = DuckDbStore::new_in_memory().unwrap();
    let payload = db.import_parquet(&path, Some("orders_stage")).unwrap();
    assert_eq!(payload.total_rows, 3900);
    assert_eq!(payload.rows.len(), 3900);
    assert!(!payload.truncated);
    let col = |name: &str| payload.columns.iter().find(|c| c.name == name).expect("required column");
    assert_eq!(col("Order ID").data_type, "text");
    assert_eq!(col("Quantity").data_type, "number");
    assert_eq!(col("Line Amount").data_type, "number");
    assert_eq!(col("Ship Date").data_type, "date");
    let conn = db.connection().lock().unwrap();
    let (rows, ids, units, sales, missing_ship, missing_discount): (i64, i64, i64, f64, i64, i64) = conn.query_row(
        r#"SELECT COUNT(*), COUNT(DISTINCT "Order ID"), CAST(SUM("Quantity") AS BIGINT), CAST(SUM("Line Amount") AS DOUBLE), COUNT(*) - COUNT("Ship Date"), COUNT(*) - COUNT("Discount") FROM orders_stage"#,
        [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
    ).unwrap();
    assert_eq!(rows, 3900);
    assert_eq!(ids, 3900);
    assert_eq!(units, 6415);
    assert!((sales - 894300.5).abs() < 0.005);
    assert!(missing_ship > 0 && missing_ship < rows);
    assert_eq!(missing_discount, 0);
    println!("DashCraft → VetroBI DuckDB: {rows} rows; {ids} unique IDs; {units} units; sales={sales:.2}; null ship dates={missing_ship}; null discounts={missing_discount}");
}

#[test]
#[ignore = "requires actual synthetic DashCraft inspection JSON"]
fn actual_dashcraft_inspection_adapter() {
    let dir = PathBuf::from(std::env::var_os("TRIGENYS_DASHCRAFT_STAGE").unwrap());
    let raw = fs::read_to_string(dir.join("inspection.json")).unwrap();
    let result = vetrobi_lib::pbi::dashcraft::parse_inspection(&raw).unwrap();
    assert_eq!(result.counts.tables,11);
    assert_eq!(result.counts.measures,33);
    assert_eq!(result.counts.reports,3);
    assert_eq!(result.counts.errors,0);
    assert_eq!(result.counts.warnings,0);
    assert!(result.local_model);
    println!("Actual DashCraft inspection JSON decoded by desktop adapter: 11 tables, 33 measures, 3 reports.");
}
