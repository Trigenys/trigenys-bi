//! SQL compatibility gate using the actual application DuckDB adapter.
use serde_json::Value;
use vetrobi_lib::engine::DuckDbStore;
fn fixture() -> DuckDbStore {
    let db=DuckDbStore::new_in_memory().unwrap();
    db.connection().lock().unwrap().execute_batch("
      CREATE TABLE customers(id INTEGER);
      INSERT INTO customers VALUES (1),(2),(3),(4);
      CREATE TABLE orders(id INTEGER,customer_id INTEGER,amount INTEGER,status VARCHAR,note VARCHAR);
      INSERT INTO orders VALUES (1,1,10,'completed',NULL),(2,1,20,'pending','ok'),
        (3,2,5,'cancelled',NULL),(4,3,40,'completed','ok');
    ").unwrap();
    db
}
fn corpus()->Value {
    serde_json::from_str(include_str!("../../../../integrations/sql/corpus.json")).unwrap()
}
fn check(db:&DuckDbStore,case:&Value,sql:&str)->bool {
    let result=db.query_sql(sql);
    let actual=result.as_ref().ok().map(|r|serde_json::to_value(&r.rows).unwrap());
    let ok=actual.as_ref()==Some(&case["expected"]);
    println!("SQL CONFORMANCE {}",serde_json::json!({"id":case["id"],"dialect":case["dialect"],"actual":actual,"expected":case["expected"],"pass":ok,"error":result.err()}));
    ok
}
#[test]
fn native_sql_query_families() {
    let db=fixture();
    let data=corpus();
    let cases:Vec<_>=data["cases"].as_array().unwrap().iter().filter(|c|c["dialect"]=="duckdb").collect();
    assert_eq!(cases.len(),42);
    let failures:Vec<_>=cases.iter().filter(|c|!check(&db,c,c["sql"].as_str().unwrap())).map(|c|c["id"].clone()).collect();
    assert!(failures.is_empty(),"Native SQL discrepancies: {failures:?}");
}
#[test]
#[ignore="requires pinned upstream translator output; dedicated CI invokes explicitly"]
fn translated_sql_query_families() {
    let db=fixture();
    let data=corpus();
    let raw=std::fs::read(std::env::var_os("TRIGENYS_SQL_TRANSLATIONS").unwrap()).unwrap();
    let translated:Value=serde_json::from_slice(&raw).unwrap();
    let entries=translated.as_array().unwrap();
    assert_eq!(entries.len(),9);
    let mut failures=Vec::new();
    let mut seen=std::collections::BTreeSet::new();
    for c in data["cases"].as_array().unwrap().iter().filter(|c|c["dialect"]!="duckdb") {
        let id=c["id"].as_str().unwrap();
        let dialect=c["dialect"].as_str().unwrap();
        assert!(seen.insert((dialect,id)));
        let hits:Vec<_>=entries.iter().filter(|e|e["id"]==c["id"]&&e["dialect"]==c["dialect"]).collect();
        assert_eq!(hits.len(),1);
        let entry=hits[0];
        assert_eq!(entry["source"],c["sql"]);
        match entry["translated"].as_str() {
            Some(sql) if entry["error"].is_null() => {
                if dialect=="postgresql" && id=="integer-division" {
                    // Characterize the upstream semantic mismatch, not a passing translation.
                    let result=db.query_sql(sql).unwrap();
                    assert_eq!(serde_json::to_value(&result.rows).unwrap(),serde_json::json!([{"n":2.5}]),"known gap changed; review upstream before changing the route");
                    assert_ne!(serde_json::to_value(&result.rows).unwrap(),c["expected"]);
                    let fallback=std::env::var("TRIGENYS_SQLGLOT_DIVISION").unwrap();
                    assert!(!check(&db,c,&fallback),"SQLGlot unexpectedly fixed the known gap; review before changing route");
                    let native:Value=serde_json::from_str(&std::env::var("TRIGENYS_POSTGRES_NATIVE_RESULT").unwrap()).unwrap();
                    assert_eq!(native,c["expected"],"native PostgreSQL must match original oracle");
                    println!("KNOWN UPSTREAM GAP postgresql/integer-division; both translators fail; native PostgreSQL required and independently verified");
                }else if !check(&db,c,sql) {failures.push(format!("{dialect}/{id}"));}
            },
            _=>{println!("SQL TRANSLATION FAILURE {dialect}/{id}: {}",entry["error"]); failures.push(format!("{dialect}/{id}"));}
        }
    }
    assert_eq!(seen.len(),9);
    assert!(failures.is_empty(),"Translated SQL discrepancies: {failures:?}");
}
