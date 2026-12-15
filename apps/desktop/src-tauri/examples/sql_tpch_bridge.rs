//! CI-only TPC-H runner, never exposed as an application command.
use std::{io::{self, BufRead, Write}, path::PathBuf};
use vetrobi_lib::engine::DuckDbStore;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("missing fixture database")?).canonicalize()?;
    let path = path.to_str().ok_or("non-UTF8 fixture path")?;
    let db = DuckDbStore::new_in_memory().map_err(io::Error::other)?;
    {
        let c = db.connection().lock().unwrap();
        let version: String = c.query_row("SELECT version()", [], |r| r.get(0))?;
        eprintln!("Native adapter DuckDB: {version}");
        c.execute_batch("SET autoinstall_known_extensions=false; SET autoload_known_extensions=false; SET memory_limit='512MB'; SET threads=2;")?;
        c.execute_batch(&format!("ATTACH '{}' AS fixture (READ_ONLY); USE fixture;", path.replace('\'', "''")))?;
        c.execute_batch("SET enable_external_access=false; SET lock_configuration=true;")?;
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let sql: String = serde_json::from_str(&line?)?;
        let result = db.query_sql_typed(&sql).map_err(io::Error::other)?;
        serde_json::to_writer(&mut out, &result)?;
        writeln!(out)?;
        out.flush()?;
    }
    Ok(())
}
