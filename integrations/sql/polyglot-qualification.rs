//! Compiled only inside the pinned upstream Polyglot test workspace.
use polyglot_sql::{transpile_with_by_name, TranspileOptions};
use serde_json::{Value,json};
use std::{env,fs};
#[test]
fn trigenys_translate_known_fixtures() {
    let source=env::var("TRIGENYS_SQL_CORPUS").unwrap();
    let dest=env::var("TRIGENYS_SQL_TRANSLATIONS").unwrap();
    let fixture:Value=serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
    let mut results=Vec::new();
    for c in fixture["cases"].as_array().unwrap() {
        let dialect=c["dialect"].as_str().unwrap();
        if dialect=="duckdb" {continue;}
        let sql=c["sql"].as_str().unwrap();
        let outcome=transpile_with_by_name(sql,dialect,"duckdb",&TranspileOptions::strict());
        let (translated,error)=match outcome {
            Ok(v) if v.len()==1=>(Some(v[0].clone()),None),
            Ok(v)=>(None,Some(format!("Expected one statement, got {}",v.len()))),
            Err(e)=>(None,Some(e.to_string())),
        };
        println!("SQL TRANSLATE {dialect}/{}: {:?}",c["id"],error);
        results.push(json!({"dialect":dialect,"id":c["id"],"source":sql,"translated":translated,"error":error}));
    }
    assert_eq!(results.len(),9);
    fs::write(dest,serde_json::to_vec_pretty(&results).unwrap()).unwrap();
}
