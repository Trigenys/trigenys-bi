//! Inspect actual isolated DashCraft output with existing VetroBI reader.
use std::{collections::BTreeSet, fs, path::PathBuf};
use serde_json::Value;

#[test]
#[ignore = "requires actual synthetic conversion; dedicated CI invokes explicitly"]
fn synthetic_converted_pbip_metadata() {
    let dir = PathBuf::from(std::env::var_os("TRIGENYS_DASHCRAFT_STAGE").unwrap()).join("conversion");
    let raw: Value = serde_json::from_slice(&fs::read(dir.join("after.json")).unwrap()).unwrap();
    let project = dir.join("project");
    let pbips: Vec<_> = fs::read_dir(&project).unwrap().filter_map(Result::ok)
        .map(|e| e.path()).filter(|p| p.extension().and_then(|e| e.to_str()) == Some("pbip")).collect();
    assert_eq!(pbips.len(),1);
    let summary = vetrobi_lib::pbi::pbip::open_pbip_project(&pbips[0], None).unwrap();
    assert!(summary.loaded_tables.is_empty(), "Metadata-only gate must not materialize data");
    let expected_tables: BTreeSet<String> = raw["model"]["tables"].as_array().unwrap().iter()
        .map(|x| x["name"].as_str().unwrap().to_string()).collect();
    let actual_tables: BTreeSet<String> = summary.tables.iter().map(|t| t.name.clone()).collect();
    let expected_measures: BTreeSet<(String,String)> = raw["model"]["tables"].as_array().unwrap().iter()
        .flat_map(|t| t["measures"].as_array().unwrap().iter().map(move |m|
            (t["name"].as_str().unwrap().to_string(),m["name"].as_str().unwrap().to_string()))).collect();
    let actual_measures: BTreeSet<(String,String)> = summary.tables.iter()
        .flat_map(|t| t.measures.iter().map(move |m|(t.name.clone(),m.name.clone()))).collect();
    let orders = summary.tables.iter().find(|t|t.name=="Orders").expect("Orders preserved");
    assert!(orders.columns.iter().any(|c|c.name=="Quantity"));
    assert!(orders.columns.iter().any(|c|c.name=="Line Amount"));
    assert!(actual_measures.iter().any(|(_,m)|m=="Total Sales"),"Required measure absent");
    let missing_tables: Vec<_> = expected_tables.difference(&actual_tables).collect();
    let missing_measures: Vec<_> = expected_measures.difference(&actual_measures).collect();
    let report = serde_json::json!({
        "expectedTables":expected_tables.len(),"nativeTables":actual_tables.len(),
        "expectedMeasures":expected_measures.len(),"nativeMeasures":actual_measures.len(),
        "missingTables":missing_tables,"missingMeasures":missing_measures,
        "dashcraftReports":raw["counts"]["reports"],"dashcraftPages":raw["counts"]["pages"],
        "nativePages":summary.pages.len(),"nativeRelationships":summary.relationships.len(),
        "nativeWarnings":summary.warnings,"status":"characterization-only"
    });
    println!("Native converted PBIP characterization: {}", report);
    // Full fidelity is not a gate yet: existing reader selects one report.
}
