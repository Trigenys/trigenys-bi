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


/// First financial gate: native formulas from the converted TMDL, full
/// Parquet tables through the existing DuckDB/DAX loader, independently
/// pinned Python-generated oracle. Not a complete model or GUI filter test.
#[test]
#[ignore = "requires actual synthetic DashCraft stage"]
fn acme_native_financial_measures() {
    use std::collections::HashMap;
    use vetrobi_lib::dax::{
        build_filter_context, duckdb_load::load_table_from_duckdb,
        DaxMeasureInput, DaxModel, DaxModelSyncPayload, DaxRelationshipInput,
        DaxTableInput, DaxValue, NativeFilterInput,
    };
    use vetrobi_lib::pbi::pbip::open_pbip_report;
    let dir = PathBuf::from(std::env::var_os("TRIGENYS_DASHCRAFT_STAGE").unwrap());
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["upstream"],"31343b2f366d665f43a0658191df960ab87eee75");
    let project = dir.join("conversion/project");
    let pbips: Vec<_> = fs::read_dir(&project).unwrap().filter_map(Result::ok)
        .map(|e| e.path()).filter(|p| p.extension().and_then(|e| e.to_str())==Some("pbip")).collect();
    assert_eq!(pbips.len(),1);
    let summary = open_pbip_report(&pbips[0],None,Some("Acme Outfitters - Stores.Report")).unwrap();
    let db = DuckDbStore::new_in_memory().unwrap();
    let mut tables = Vec::new();
    let mut loaded = HashMap::new();
    for (name,file,rows,hash) in [
        ("Orders","orders.parquet",3900,&manifest["table"]["sha256"]),
        ("Stores","stores.parquet",15,&manifest["dimensions"]["Stores"]["sha256"]),
        ("Products","products.parquet",120,&manifest["dimensions"]["Products"]["sha256"]),
    ] {
        let path = dir.join(file);
        assert_eq!(format!("{:x}",Sha256::digest(fs::read(&path).unwrap())),hash.as_str().unwrap());
        let safe = format!("acme_{}", name.to_lowercase());
        let p = db.import_parquet(&path,Some(&safe)).unwrap();
        assert_eq!(p.total_rows,rows);
        assert!(!p.truncated);
        let data = load_table_from_duckdb(&db.connection().lock().unwrap(),&safe,&[]).unwrap();
        assert_eq!(data.rows.len(),rows as usize);
        let meta = summary.tables.iter().find(|t|t.name==name).unwrap();
        // Only Line Cost is needed by these measures; other calculated
        // columns depend on not-yet-loaded dimensions and are not qualified here.
        let calculated_columns = meta.columns.iter().filter(|c|name=="Orders" && c.name=="Line Cost")
            .map(|c| (c.name.clone(),c.expression.clone().expect("native calculated column expression")))
            .collect();
        tables.push(DaxTableInput {
            name:name.into(), columns:data.columns.clone(), duckdb_table:Some(safe.clone()),
            calculated_columns, ..Default::default()
        });
        loaded.insert(safe,(1u64,data));
    }
    let names = ["Orders","Stores","Products"];
    let relationships: Vec<_> = summary.relationships.iter()
        .filter(|r|names.contains(&r.from_table.as_str())&&names.contains(&r.to_table.as_str()))
        .map(|r|DaxRelationshipInput {
            from_table:r.from_table.clone(),from_column:r.from_column.clone(),
            to_table:r.to_table.clone(),to_column:r.to_column.clone(),
            cardinality:r.cardinality.clone(),cross_filter_direction:r.cross_filter_direction.clone(),is_active:r.is_active
        }).collect();
    assert_eq!(relationships.len(),2);
    assert!(relationships.iter().all(|r|r.is_active));
    let measure_names = [
        "Total Sales","Total Cost","Gross Margin","Margin %","Sales (Scaled)","Completed Sales",
        "Sales All Stores","Store Share","Order Count","Units Sold","Active Customers",
        "Avg Order Value","Revenue per Unit","Unknown Product Orders"
    ];
    let measures: Vec<_> = summary.tables.iter().filter(|t|t.name=="Orders")
        .flat_map(|t|t.measures.iter()).filter(|m|measure_names.contains(&m.name.as_str()))
        .map(|m|DaxMeasureInput{name:m.name.clone(),table_name:m.table_name.clone(),formula:m.expression.clone(),format_string:m.format_string.clone()})
        .collect();
    assert_eq!(measures.len(),measure_names.len());
    let mut model=DaxModel::new();
    model.sync_from_payload_with_duckdb(DaxModelSyncPayload{tables,relationships,measures,functions:vec![]},loaded);
    for (name, count) in [("Orders",3900),("Stores",15),("Products",120)] {
        assert_eq!(model.get_table(name).unwrap().rows.len(),count);
    }
    assert!(model.get_table("Orders").unwrap().get_col_idx("Line Cost").is_some());
    assert!(model.calculated_errors.is_empty(),"{:?}",model.calculated_errors);
    for name in names {
        assert_eq!(model.get_table(name).unwrap().name,name);
    }
    // Exact independent expected.json values from pinned upstream generator
    // (plain Python over generated rows). No expected value comes from DAX.
    let contexts = [
        ("unfiltered",vec![],[894300.5,489883.85,404416.65,0.4522156143,894300.5,811667.1,894300.5,1.0,3900.0,6415.0,395.0,229.3078205128,139.4077162899,4.0]),
        ("overview",vec![NativeFilterInput{table_id:"Orders".into(),column:"Status".into(),values:vec![serde_json::json!("Completed"),serde_json::json!("Pending")],operator:None}],[829629.0,454847.39,374781.61,0.4517460335,829629.0,811667.1,829629.0,1.0,3629.0,5961.0,395.0,228.610912097,139.1761449421,4.0]),
        ("stores",vec![NativeFilterInput{table_id:"Stores".into(),column:"Channel".into(),values:vec![serde_json::json!("Retail"),serde_json::json!("Outlet")],operator:None}],[609500.1,335194.49,274305.61,0.4500501477,609500.1,550256.15,894300.5,0.6815383643,2681.0,4396.0,390.0,227.3405818724,138.6487943585,2.0]),
        ("online-sales-only",vec![NativeFilterInput{table_id:"Stores".into(),column:"Channel".into(),values:vec![serde_json::json!("Online")],operator:None}],[284800.4,154689.36,130111.04,0.4568499202,284800.4,261410.95,894300.5,0.3184616357,1219.0,2019.0,347.0,233.6344544709,141.0601287766,2.0]),
    ];
    let mut failures=Vec::new();
    let mut passed=0;
    for (context,filters,expected) in contexts {
        let ctx=build_filter_context(&filters,&model);
        for (name,expected) in measure_names.iter().zip(expected) {
            let result=model.evaluate_dax(&format!("[{name}]"),&ctx);
            let actual=result.as_ref().ok().and_then(|v|match v {
                DaxValue::Integer(_) | DaxValue::Decimal(_) | DaxValue::Currency(_) => v.as_f64(),
                _ => None,
            });
            let tolerance=match *name {"Margin %"|"Store Share"=>1e-8,"Avg Order Value"|"Revenue per Unit"=>1e-7,"Order Count"|"Units Sold"|"Active Customers"|"Unknown Product Orders"=>0.0,_=>0.005};
            let pass=actual.is_some_and(|a|a.is_finite()&&(a-expected).abs()<=tolerance);
            println!("ACME DAX {}",serde_json::json!({"context":context,"measure":name,"expected":expected,"actual":actual,"pass":pass,"error":result.err()}));
            if pass {passed+=1;} else {failures.push(format!("{context}/{name}"));}
        }
    }
    println!("ACME native DAX: {passed}/56; failures={failures:?}");
    assert!(failures.is_empty(),"Financial parity failures: {failures:?}");
}


/// Full synthetic model gate: no substitute formulas or synthetic result
/// rows for M partitions. Calculated tables/columns and roles come from
/// parsed TMDL and are evaluated by the existing native engine.
#[test]
#[ignore = "requires full synthetic DashCraft stage"]
fn acme_full_native_model_parity() {
    use std::collections::HashMap;
    use vetrobi_lib::dax::{
        build_filter_context,duckdb_load::load_table_from_duckdb,
        DaxMeasureInput,DaxModel,DaxModelSyncPayload,DaxRelationshipInput,DaxTableInput,
        DaxCalcGroupInput,DaxCalcItemInput,DaxRoleInput,DaxRoleTablePermission,DaxUdfInput,
        DaxValue,NativeFilterInput,
    };
    use vetrobi_lib::pbi::pbip::open_pbip_report;
    let dir=PathBuf::from(std::env::var_os("TRIGENYS_DASHCRAFT_STAGE").unwrap());
    let manifest:Value=serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["upstream"],"31343b2f366d665f43a0658191df960ab87eee75");
    let oracle_bytes=fs::read(dir.join("expected.json")).unwrap();
    assert_eq!(format!("{:x}",Sha256::digest(&oracle_bytes)),manifest["oracleSha256"].as_str().unwrap());
    let oracle:Value=serde_json::from_slice(&oracle_bytes).unwrap();
    assert_eq!(oracle["seed"],20251231);
    let pbips:Vec<_>=fs::read_dir(dir.join("conversion/project")).unwrap().filter_map(Result::ok)
        .map(|e|e.path()).filter(|p|p.extension().and_then(|e|e.to_str())==Some("pbip")).collect();
    assert_eq!(pbips.len(),1);
    let summary=open_pbip_report(&pbips[0],None,Some("Acme Outfitters - Stores.Report")).unwrap();
    assert_eq!(summary.tables.len(),11);
    assert_eq!(summary.relationships.len(),8);
    assert_eq!(summary.roles.len(),2);
    let db=DuckDbStore::new_in_memory().unwrap();
    let mut loaded=HashMap::new();
    let mut tables=Vec::new();
    let mut physical=0;
    for t in &summary.tables {
        let mut input=DaxTableInput {
            name:t.name.clone(),columns:t.columns.iter().map(|c|c.name.clone()).collect(),
            column_types:t.columns.iter().map(|c|Some(c.data_type.clone())).collect(),
            column_format_strings:t.columns.iter().filter_map(|c|c.format_string.clone().map(|f|(c.name.clone(),f))).collect(),
            sort_by_columns:t.columns.iter().filter_map(|c|c.sort_by_column.clone().map(|s|(c.name.clone(),s))).collect(),
            calculated_columns:t.columns.iter().filter(|c|c.is_calculated).map(|c|(c.name.clone(),c.expression.clone().expect("calculated expression"))).collect(),
            is_calculated:t.is_calculated,..Default::default()
        };
        if let Some(cg)=&t.calculation_group {
            assert_eq!(cg.items.len(),4);
            input.calculation_group=Some(DaxCalcGroupInput{precedence:cg.precedence,items:cg.items.iter().map(|i|DaxCalcItemInput{name:i.name.clone(),expression:i.expression.clone(),ordinal:i.ordinal,format_string_expression:i.format_string_expression.clone()}).collect()});
            // Calculation group rows are metadata, not imported M data.
            input.rows=cg.items.iter().map(|i|serde_json::json!({"Time Calculation":i.name,"Ordinal":i.ordinal}).as_object().unwrap().clone()).collect();
        } else if t.is_calculated {
            input.expression=Some(t.partitions.iter().find(|p|p.source_type.eq_ignore_ascii_case("calculated")).expect("calculated partition").expression.clone());
        } else {
            let (file,hash)=match t.name.as_str(){
                "Orders"=>("orders.parquet",&manifest["table"]["sha256"]),
                "Stores"=>("stores.parquet",&manifest["dimensions"]["Stores"]["sha256"]),
                "Products"=>("products.parquet",&manifest["dimensions"]["Products"]["sha256"]),
                name=>(manifest["otherTables"][name]["file"].as_str().expect("staged M partition"),&manifest["otherTables"][name]["sha256"]),
            };
            let path=dir.join(file);
            assert_eq!(format!("{:x}",Sha256::digest(fs::read(&path).unwrap())),hash.as_str().unwrap());
            let safe=format!("acme_full_{physical}");
            physical+=1;
            let p=db.import_parquet(&path,Some(&safe)).unwrap();
            let expected=oracle["rowCounts"][&t.name].as_u64().unwrap() as usize;
            assert_eq!(p.total_rows as usize,expected,"{}",t.name);
            assert!(!p.truncated);
            // Align declared types to the actual physical column order.
            let types:Vec<_>=p.columns.iter().map(|c|t.columns.iter().find(|m|m.name==c.name).map(|m|m.data_type.clone())).collect();
            let data=load_table_from_duckdb(&db.connection().lock().unwrap(),&safe,&types).unwrap();
            assert_eq!(data.rows.len(),expected);
            input.columns=data.columns.clone();
            input.column_types=types;
            input.duckdb_table=Some(safe.clone());
            loaded.insert(safe,(1u64,data));
        }
        tables.push(input);
    }
    assert_eq!(physical,8);
    let relationships=summary.relationships.iter().map(|r|DaxRelationshipInput{from_table:r.from_table.clone(),from_column:r.from_column.clone(),to_table:r.to_table.clone(),to_column:r.to_column.clone(),cardinality:r.cardinality.clone(),cross_filter_direction:r.cross_filter_direction.clone(),is_active:r.is_active}).collect();
    let measures:Vec<_>=summary.tables.iter().flat_map(|t|t.measures.iter()).map(|m|DaxMeasureInput{name:m.name.clone(),table_name:m.table_name.clone(),formula:m.expression.clone(),format_string:m.format_string.clone()}).collect();
    assert_eq!(measures.len(),33);
    let functions=summary.functions.iter().map(|f|DaxUdfInput{name:f.name.clone(),params:f.params.clone(),body:f.body.clone()}).collect();
    let mut model=DaxModel::new();
    model.sync_from_payload_with_duckdb(DaxModelSyncPayload{tables,relationships,measures,functions},loaded);
    model.set_relationship_security(vetrobi_lib::pbi::relationship_security_inputs(&summary.relationships));
    model.roles=summary.roles.iter().map(|r|DaxRoleInput{name:r.name.clone(),model_permission:r.model_permission.clone(),table_permissions:r.table_permissions.iter().map(|p|DaxRoleTablePermission{table:p.table.clone(),filter_expression:p.filter_expression.clone()}).collect()}).collect();
    let mut failures=Vec::new();
    for (name,count) in oracle["rowCounts"].as_object().unwrap(){
        let actual=model.get_table(name).map(|t|t.rows.len());
        let expected=count.as_u64().unwrap() as usize;
        if actual!=Some(expected){failures.push(format!("row-count/{name}: {actual:?} != {expected}"));}
    }
    if !model.calculated_errors.is_empty(){failures.push(format!("calculated-errors: {:?}",model.calculated_errors));}
    let filter=|table:&str,column:&str,values:Vec<Value>|NativeFilterInput{table_id:table.into(),column:column.into(),values,operator:None};
    let overview=vec![filter("Orders","Status",vec![serde_json::json!("Completed"),serde_json::json!("Pending")])];
    let stores=vec![filter("Stores","Channel",vec![serde_json::json!("Retail"),serde_json::json!("Outlet")])];
    let online=vec![filter("Stores","Channel",vec![serde_json::json!("Online")]),filter("Web Sessions","Device",vec![serde_json::json!("Mobile")])];
    let cases=[
        ("unfiltered",vec![],&oracle["measures"]["unfiltered"]),
        ("overview",overview.clone(),&oracle["measures"]["byReport"]["Acme Outfitters - Overview"]["values"]),
        ("stores",stores,&oracle["measures"]["byReport"]["Acme Outfitters - Stores"]["values"]),
        ("online",online,&oracle["measures"]["byReport"]["Acme Outfitters - Online"]["values"]),
    ];
    let mut passed=0usize;
    let mut total=0usize;
    let mut compare=|m:&DaxModel,context:&str,filters:&[NativeFilterInput],name:&str,expected:&Value|{
        total+=1;
        let ctx=build_filter_context(filters,m);
        let result=m.evaluate_dax(&format!("[{name}]"),&ctx);
        let actual=result.as_ref().ok().map(|v|v.to_json());
        let ok=match (&result,expected) {
            (Ok(DaxValue::Blank),Value::Null)=>true,
            (Ok(DaxValue::DateTime(v)),Value::String(s))=>vetrobi_lib::dax::functions::parse_iso_to_serial(s).is_some_and(|e|(v-e).abs()<1e-8),
            (Ok(DaxValue::Integer(_) | DaxValue::Decimal(_) | DaxValue::Currency(_)),Value::Number(n))=>{
                let expected=n.as_f64().unwrap();
                let tolerance=if name.contains('%')||name=="Return Rate"||name=="Conversion Rate"||name=="Store Share"{1e-8}else if name.contains("Avg")||name=="Revenue per Unit"{1e-7}else{0.005};
                result.as_ref().unwrap().as_f64().is_some_and(|a|a.is_finite()&&(a-expected).abs()<=tolerance)
            },
            (Ok(DaxValue::Text(a)),Value::String(b))=>a==b,
            _=>false,
        };
        println!("ACME FULL DAX {}",serde_json::json!({"context":context,"measure":name,"expected":expected,"actual":actual,"pass":ok,"error":result.err()}));
        if ok{passed+=1;}else{failures.push(format!("{context}/{name}"));}
    };
    for (context,filters,values) in cases {
        assert_eq!(values.as_object().unwrap().len(),33);
        for (name,expected) in values.as_object().unwrap(){compare(&model,context,&filters,name,&expected["value"]);}
    }
    // Real calculation group expressions, one month, original report context.
    for (item,expected) in oracle["calculationGroup"]["items"].as_object().unwrap(){
        let mut filters=overview.clone();
        filters.push(filter("Date","Year Month",vec![serde_json::json!("2025-06")]));
        filters.push(filter("Time Calc","Time Calculation",vec![serde_json::json!(item)]));
        compare(&model,&format!("calc-group/{item}"),&filters,"Total Sales",&expected["value"]);
    }
    // Existing native RLS model and evaluator, including no-match and role union.
    let mut visible_checks = 0usize;
    let mut visible_failures = Vec::new();
    for (i,case) in oracle["rls"].as_array().unwrap().iter().enumerate(){
        let mut secured=model.clone();
        secured.active_roles=case["roles"].as_array().unwrap().iter().map(|r|r.as_str().unwrap().to_string()).collect();
        secured.simulated_user=case["userName"].as_str().unwrap_or("").into();
        let ctx=build_filter_context(&[],&secured);
        let visible=case["visibleRows"].as_object().expect("independent RLS row oracle");
        assert_eq!(visible.len(),11);
        for (name,count) in visible {
            visible_checks+=1;
            let expected=count.as_u64().unwrap() as usize;
            let actual=secured.get_visible_row_indices(name,&ctx).len();
            let ok=actual==expected;
            println!("ACME RLS ROWS {}",serde_json::json!({"case":i,"table":name,"actual":actual,"expected":expected,"pass":ok}));
            if !ok { visible_failures.push(format!("rls/{i}/{name}: {actual} != {expected}")); }
        }
        for (name,expected) in case["measures"].as_object().unwrap(){
            compare(&secured,&format!("rls/{i}"),&[],name,&expected["value"]);
        }
    }
    drop(compare);
    assert_eq!(visible_checks,44);
    println!("ACME RLS rows: {}/44",visible_checks-visible_failures.len());
    failures.extend(visible_failures);
    // Calculated-table membership must match identities, not just row count.
    if let Some(never)=model.get_table("Products Never Sold") {
        if let Some(col)=never.get_col_idx("Product ID") {
            let actual_ids:std::collections::BTreeSet<_>=never.rows.iter()
                .map(|r|r[col].as_display_string()).collect();
            let expected_ids:std::collections::BTreeSet<_>=oracle["calculatedTables"]["Products Never Sold"]["productIds"]
                .as_array().unwrap().iter().map(|x|x.as_str().unwrap().to_string()).collect();
            if actual_ids!=expected_ids { failures.push(format!("calculated-table/product IDs: {actual_ids:?} != {expected_ids:?}")); }
        } else { failures.push("calculated-table/Product ID missing".into()); }
    } else { failures.push("calculated-table/Products Never Sold missing".into()); }
    if let Some(dates)=model.get_table("Date") {
        if let Some(col)=dates.get_col_idx("Date") {
            let actual_dates:Vec<_>=dates.rows.iter().filter_map(|r|r[col].as_date_serial()).collect();
            let expected_min=vetrobi_lib::dax::functions::parse_iso_to_serial(oracle["calculatedTables"]["Date"]["from"].as_str().unwrap()).unwrap();
            let expected_max=vetrobi_lib::dax::functions::parse_iso_to_serial(oracle["calculatedTables"]["Date"]["to"].as_str().unwrap()).unwrap();
            if actual_dates.len()!=731 || actual_dates.iter().copied().fold(f64::INFINITY,f64::min)!=expected_min
                || actual_dates.iter().copied().fold(f64::NEG_INFINITY,f64::max)!=expected_max {
                failures.push("calculated-table/calendar bounds".into());
            }
        } else { failures.push("calculated-table/Date column missing".into()); }
    } else { failures.push("calculated-table/Date missing".into()); }
    assert_eq!(total,156);
    println!("ACME full semantic model: {passed}/{total}; failures={failures:?}");
    assert!(failures.is_empty(),"Full semantic parity failures: {failures:?}");
}
