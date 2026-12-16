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
    use vetrobi_lib::pbi::pbip::{list_pbip_reports, open_pbip_project, open_pbip_report};
    let reports = list_pbip_reports(&pbips[0]).unwrap();
    let expected_reports = ["Acme Outfitters - Online.Report", "Acme Outfitters - Overview.Report", "Acme Outfitters - Stores.Report"];
    assert_eq!(reports.iter().map(String::as_str).collect::<BTreeSet<_>>(), expected_reports.into_iter().collect());
    assert!(open_pbip_project(&pbips[0], None).is_err(), "Ambiguous project must not silently select a report");
    let summary = open_pbip_report(&pbips[0], None, Some("Acme Outfitters - Stores.Report")).unwrap();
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
    assert!(missing_tables.is_empty() && missing_measures.is_empty(), "Model objects lost");
    assert_eq!(expected_tables, actual_tables);
    assert_eq!(expected_measures, actual_measures);
    assert_eq!(summary.relationships.len(), 8);
    let report = serde_json::json!({
        "expectedTables":expected_tables.len(),"nativeTables":actual_tables.len(),
        "expectedMeasures":expected_measures.len(),"nativeMeasures":actual_measures.len(),
        "missingTables":missing_tables,"missingMeasures":missing_measures,
        "dashcraftReports":raw["counts"]["reports"],"dashcraftPages":raw["counts"]["pages"],
        "nativePages":summary.pages.len(),"nativeRelationships":summary.relationships.len(),
        "nativeWarnings":summary.warnings,"status":"characterization-only"
    });
    println!("Native converted PBIP characterization: {}", report);
    // Each report must retain the exact page identity and all supported visuals.
    // Background rectangles now have a dedicated native representation; unsupported shapes remain inventoried.
    // This is metadata coverage, not pixel or expression fidelity.
    let oracle = [
        ("Acme Outfitters - Online.Report", vec![("95c48410a9ac03ae2a38","Customer Detail",7usize),("a60af4d6244c3a6206a5","Online Overview",14)]),
        ("Acme Outfitters - Overview.Report", vec![("59126dbf5023ae95f4dc","Product Detail",13),("de11804d145ce7e78111","Time Intelligence",12),("ef796b39c816a4afa4f1","Executive Summary",14)]),
        ("Acme Outfitters - Stores.Report", vec![("50c645140e8e10eea677","Store Detail",6),("58db5b3f75d059fec1fb","Store Tooltip",1),("ef3ce6b6fadf22960137","Store Performance",14)]),
    ];
    let (mut source_total, mut native_total, mut skipped_total) = (0,0,0);
    let expected_rectangles: BTreeSet<_> = [
        "1f11f6d134656218a0c1","a7c66460647c2f31f219","59abfff274b9da052748",
        "73a4b46ae84c53908089","923adeb43119cf2eccfc","e75a27703fdb37682083","9b2792b8239b52dc5cbc"
    ].into_iter().map(str::to_owned).collect();
    let mut observed_rectangles = BTreeSet::new();
    let mut observed_arrow = false;
    for (name, pages) in oracle {
        let native = open_pbip_report(&pbips[0],None,Some(name)).unwrap();
        assert_eq!(native.pages.len(),pages.len(), "{name}: page count");
        // Independent pinned Acme pages.json, not the importer output or directory order.
        let expected_order: &[&str] = match name {
            "Acme Outfitters - Online.Report" => &["a60af4d6244c3a6206a5","95c48410a9ac03ae2a38"],
            "Acme Outfitters - Overview.Report" => &["ef796b39c816a4afa4f1","59126dbf5023ae95f4dc","de11804d145ce7e78111"],
            "Acme Outfitters - Stores.Report" => &["ef3ce6b6fadf22960137","50c645140e8e10eea677","58db5b3f75d059fec1fb"],
            _ => panic!("Unexpected report"),
        };
        assert_eq!(native.pages.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), expected_order);
        assert_eq!(native.active_page_id.as_deref(), expected_order.first().copied());
        for p in &native.pages {
            assert_eq!(p.is_hidden, matches!(p.id.as_str(), "50c645140e8e10eea677" | "58db5b3f75d059fec1fb"));
            assert_eq!(p.is_tooltip, p.id == "58db5b3f75d059fec1fb");
        }
        assert!(native.loaded_tables.is_empty());
        assert_eq!(native.tables.iter().map(|t|t.name.clone()).collect::<BTreeSet<_>>(),expected_tables);
        assert_eq!(native.relationships.len(),8);
        let mut actual_filters: Vec<_> = native.report_filters.iter()
            .map(|f| (f.table.as_str(),f.column.as_str(),f.operator.as_str(),f.values.iter().map(String::as_str).collect::<Vec<_>>())).collect();
        actual_filters.sort();
        let mut expected_filters = match name {
            "Acme Outfitters - Overview.Report" => vec![("Orders","Status","notIn",vec!["Cancelled"])],
            "Acme Outfitters - Stores.Report" => vec![("Stores","Channel","in",vec!["Retail","Outlet"])],
            "Acme Outfitters - Online.Report" => vec![("Stores","Channel","in",vec!["Online"]),("Web Sessions","Device","in",vec!["Mobile"])],
            _=>panic!("Unexpected report"),
        };
        expected_filters.sort();
        assert_eq!(actual_filters,expected_filters,"{name}: exact report filter predicates");
        assert!(!native.warnings.iter().any(|w|w.starts_with("PBIR: report filter")),"{name}: unexpected filter omission");
        println!("ACME report filters {name}: {:?}",actual_filters);
        let mut report_visuals = 0;
        let mut expected_omission_warnings = BTreeSet::new();
        for (page_id, page_name, count) in pages {
            let page = native.pages.iter().find(|p| p.id==page_id).expect("Original page ID preserved");
            assert_eq!(page.name,page_name);
            let dir = project.join(name).join("definition/pages").join(page_id).join("visuals");
            let mut source_ids = BTreeSet::new();
            let mut supported_ids = BTreeSet::new();
            let mut skipped = Vec::new();
            for entry in fs::read_dir(dir).unwrap() {
                let file = entry.unwrap().path().join("visual.json");
                if !file.is_file() { continue; }
                let visual: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
                let id = visual["name"].as_str().expect("Stable visual ID").to_owned();
                assert!(source_ids.insert(id.clone()),"Duplicate source visual");
                let kind = visual.pointer("/visual/visualType").and_then(Value::as_str);
                match kind.map(str::to_ascii_lowercase).as_deref() {
                    None => skipped.push((id,"no visual object/type".to_string())),
                    Some("shape") if expected_rectangles.contains(&id) => {
                        let rect = page.visuals.iter().find(|v| v.id == id).expect("Background rectangle preserved");
                        assert_eq!(rect.visual_type,"rectangle");
                        assert_eq!((rect.x,rect.y,rect.w,rect.h),(0.0,0.0,1280.0,64.0));
                        assert_eq!(rect.background_color.as_deref(),Some("#1F3A2E"));
                        assert!(observed_rectangles.insert(id.clone()));
                        supported_ids.insert(id);
                    },
                    Some("basicshape") if id == "6ee78332f30e000101aa" => {
                        let arrow = page.visuals.iter().find(|v| v.id == id).expect("Acme arrow preserved");
                        assert_eq!(arrow.visual_type,"arrow");
                        assert_eq!((arrow.x,arrow.y,arrow.w,arrow.h),(24.0,392.0,200.0,24.0));
                        assert_eq!(arrow.background_color.as_deref(),Some("#D9C9A3"));
                        assert_eq!(arrow.border_color.as_deref(),Some("#2F6B4F"));
                        assert!(!observed_arrow);
                        observed_arrow = true;
                        supported_ids.insert(id);
                    },
                    Some("shape"|"image"|"basicshape") => skipped.push((id,kind.unwrap().to_string())),
                    _ => { supported_ids.insert(id); }
                }
            }
            assert_eq!(source_ids.len(), count, "{name}/{page_name}: source fixture changed");
            let actual: BTreeSet<_> = page.visuals.iter().map(|v|v.id.clone()).collect();
            assert_eq!(actual.len(),page.visuals.len(),"Duplicate native visual ID");
            assert_eq!(actual,supported_ids,"{name}/{page_name}: supported visual identity mismatch");
            source_total += count;
            native_total += actual.len();
            skipped_total += skipped.len();
            if !skipped.is_empty() {
                // The pinned Acme fixture excludes only shape/basicShape records.
                assert!(skipped.iter().all(|(_, kind)| matches!(kind.to_ascii_lowercase().as_str(), "shape" | "basicshape")));
                expected_omission_warnings.insert(format!("PBIR: page {page_id}: {} omitted visual record(s) (shape); not imported.", skipped.len()));
            }
            report_visuals += actual.len();
            println!("ACME page {}: {}",page_name,serde_json::json!({"source":count,"native":actual.len(),"excluded":skipped}));
        }
        let actual_omission_warnings: BTreeSet<_> = native.warnings.iter().filter(|w| w.starts_with("PBIR: page ") && w.contains("omitted visual record(s)")).cloned().collect();
        assert_eq!(actual_omission_warnings, expected_omission_warnings, "{name}: omission warnings");
        println!("ACME report {}: {} native visuals",name,report_visuals);
    }
    assert_eq!(observed_rectangles, expected_rectangles);
    assert_eq!(source_total,81);
    assert!(observed_arrow);
    assert_eq!(native_total,81);
    assert_eq!(skipped_total,0);
    assert_eq!(source_total,native_total+skipped_total);
    println!("ACME all reports: 3 reports, 8 pages; {native_total}/81 native visuals, {skipped_total} explicitly excluded");
}
