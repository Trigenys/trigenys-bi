//! Test-only process adapter for the pinned upstream SQLLogicTest runner.
//! Never packaged with the application or exposed as a Tauri command.
//! Only the reviewed, pinned synthetic corpus is allowed to drive it.
use std::io::{self,BufRead,Write};
use serde_json::Value;
use duckdb::arrow::datatypes::DataType;
use vetrobi_lib::engine::DuckDbStore;

fn hex(s:&str)->String {s.as_bytes().iter().map(|b|format!("{b:02x}")).collect()}
fn cell(v:&Value)->String {match v {
    Value::Null=>"NULL".into(),
    Value::String(s) if s.is_empty()=>"(empty)".into(),
    Value::String(s)=>s.clone(),
    _=>v.to_string(),
}}
// SQLLogicTest has only three standard families. Do not infer types from
// JSON values (NULL and empty results have no useful value-based type).
fn family(t: &DataType) -> char {
    match t {
        DataType::Int8 | DataType::Int16 | DataType::Int32 | DataType::Int64 |
        DataType::UInt8 | DataType::UInt16 | DataType::UInt32 | DataType::UInt64 => 'I',
        DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View => 'T',
        DataType::Float32 | DataType::Float64 => 'R',
        _ => '?',
    }
}
// Fixture-only typed CTAS compatibility: preserve the declared schema and
// values, without modifying an upstream result query or expected output.
fn typed_fixture_setup(sql:&str)->Option<String>{
    let upper=sql.to_ascii_uppercase();
    let pos=upper.find(" AS VALUES").or_else(||upper.find(") AS VALUES").map(|i|i+1))?;
    let create=sql[..pos].trim();
    let name=create.strip_prefix("CREATE TABLE ").or_else(||create.strip_prefix("create table "))?.split(|c:char|c=='('||c.is_whitespace()).next()?;
    if !matches!(name,"conditionless_left"|"conditionless_right"|"foo"|"t1"|"test"){return None;}
    if !create.ends_with(')'){return None;}
    Some(format!("BEGIN; {create}; INSERT INTO {name} {}; COMMIT;",sql[pos+4..].trim().trim_end_matches(';')))
}
fn main()->Result<(),Box<dyn std::error::Error>> {
    let db=DuckDbStore::new_in_memory().map_err(io::Error::other)?;
    {
        let c=db.connection().lock().unwrap();
        c.execute_batch("SET autoinstall_known_extensions=false; SET autoload_known_extensions=false; SET enable_external_access=false; SET memory_limit='512MB'; SET threads=2; SET lock_configuration=true;")?;
    }
    let typed=std::env::var("TRIGENYS_TYPED_CORPUS").as_deref()==Ok("1");
    let stdin=io::stdin();let mut out=io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines(){
        let sql:String=serde_json::from_str(&line?)?;
        let command=sql.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        let result=if matches!(command.as_str(),"CREATE"|"INSERT"|"DROP") {
            // Reviewed fixture setup, in-memory only. Not a user-query policy.
            let c=db.connection().lock().unwrap();
            if let Some(setup)=if typed {typed_fixture_setup(&sql)} else {None} {
                eprintln!("DATAFUSION FIXTURE SETUP: typed CTAS -> CREATE + INSERT");
                match c.execute_batch(&setup) {
                    Ok(())=>Ok("S\t0\n".into()),
                    Err(err)=>{let _=c.execute_batch("ROLLBACK");Err(err.to_string())}
                }
            }else{c.execute(&sql,[]).map(|n|format!("S\t{n}\n")).map_err(|e|e.to_string())}
        }else if matches!(command.as_str(),"SELECT"|"WITH"|"PIVOT"|"UNPIVOT"|"VALUES") {
            if typed {
                db.query_sql_typed(&sql).map(|r|{
                    let families:String=r.columns.iter().map(|c| match c.encoding.as_str() {
                        "integer-text"=>'I',"float-text"|"decimal-text"=>'R',"utf8"=>'T',_=>'?'
                    }).collect();
                    let mut lines=format!("R\t{}\t{}\t{}\n",r.columns.len(),r.rows.len(),families);
                    for row in r.rows {
                        let cells:Vec<_>=row.into_iter().map(|v|hex(&match v {
                            None=>"NULL".into(),Some(s) if s.is_empty()=>"(empty)".into(),Some(s)=>s
                        })).collect();
                        lines.push_str(&cells.join("\t"));lines.push('\n');
                    }
                    lines
                })
            } else { db.query_sql_with_types(&sql).and_then(|(r,types)|{
                if r.columns.iter().collect::<std::collections::BTreeSet<_>>().len()!=r.columns.len(){
                    return Err("Duplicate result column names: app row map cannot preserve them".into());
                }
                let families:String=types.iter().map(family).collect();
                let mut lines=format!("R\t{}\t{}\t{}\n",r.columns.len(),r.rows.len(),families);
                for row in r.rows {
                    let cells:Result<Vec<_>,String>=r.columns.iter().map(|c|row.get(c).map(|v|hex(&cell(v))).ok_or_else(||format!("Missing result column {c}"))).collect();
                    lines.push_str(&cells?.join("\t"));lines.push('\n');
                }
                Ok(lines)
            }) }
        }else{Err(format!("Unsupported fixture command: {command}"))};
        match result {Ok(s)=>out.write_all(s.as_bytes())?,Err(e)=>writeln!(out,"E\t{}",hex(&e))?}
        out.flush()?;
    }
    Ok(())
}
