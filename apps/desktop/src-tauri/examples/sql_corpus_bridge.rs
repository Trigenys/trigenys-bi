//! Test-only process adapter for the pinned upstream SQLLogicTest runner.
//! Never packaged with the application or exposed as a Tauri command.
//! Only the reviewed, pinned synthetic corpus is allowed to drive it.
use std::io::{self,BufRead,Write};
use serde_json::Value;
use vetrobi_lib::engine::DuckDbStore;

fn hex(s:&str)->String {s.as_bytes().iter().map(|b|format!("{b:02x}")).collect()}
fn cell(v:&Value)->String {match v {
    Value::Null=>"NULL".into(),
    Value::String(s) if s.is_empty()=>"(empty)".into(),
    Value::String(s)=>s.clone(),
    _=>v.to_string(),
}}
fn main()->Result<(),Box<dyn std::error::Error>> {
    let db=DuckDbStore::new_in_memory().map_err(io::Error::other)?;
    {
        let c=db.connection().lock().unwrap();
        c.execute_batch("SET autoinstall_known_extensions=false; SET autoload_known_extensions=false; SET enable_external_access=false; SET memory_limit='512MB'; SET threads=2; SET lock_configuration=true;")?;
    }
    let stdin=io::stdin();let mut out=io::BufWriter::new(io::stdout().lock());
    for line in stdin.lock().lines(){
        let sql:String=serde_json::from_str(&line?)?;
        let command=sql.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        let result=if matches!(command.as_str(),"CREATE"|"INSERT"|"DROP") {
            // Reviewed fixture setup, in-memory only. Not a user-query policy.
            db.connection().lock().unwrap().execute(&sql,[]).map(|n|format!("S\t{n}\n")).map_err(|e|e.to_string())
        }else if matches!(command.as_str(),"SELECT"|"WITH"|"PIVOT"|"UNPIVOT"|"VALUES") {
            db.query_sql(&sql).and_then(|r|{
                if r.columns.iter().collect::<std::collections::BTreeSet<_>>().len()!=r.columns.len(){
                    return Err("Duplicate result column names: app row map cannot preserve them".into());
                }
                let mut lines=format!("R\t{}\t{}\n",r.columns.len(),r.rows.len());
                for row in r.rows {
                    let cells:Result<Vec<_>,String>=r.columns.iter().map(|c|row.get(c).map(|v|hex(&cell(v))).ok_or_else(||format!("Missing result column {c}"))).collect();
                    lines.push_str(&cells?.join("\t"));lines.push('\n');
                }
                Ok(lines)
            })
        }else{Err(format!("Unsupported fixture command: {command}"))};
        match result {Ok(s)=>out.write_all(s.as_bytes())?,Err(e)=>writeln!(out,"E\t{}",hex(&e))?}
        out.flush()?;
    }
    Ok(())
}
