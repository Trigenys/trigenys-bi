//! Disposable analytical catalog; caller supplies authorized snapshots. Not exposed to IPC.
use super::{DuckDbStore,TypedSqlResult,arrow_import::ArrowImportBudget,duckdb_store::NativeArrowResult,sql_statement::{parse_single_select,render_select}};
use serde_json::Value;
use std::{collections::HashSet,sync::{mpsc,atomic::{AtomicBool,Ordering}},time::Duration};

const MAX_ROWS:usize=100_000;
const MAX_BYTES:usize=32*1024*1024;
fn allowed_function(name:&str)->bool{
    matches!(name.to_ascii_lowercase().as_str(),
        "+"|"-"|"*"|"/"|"%"|"//"|"abs"|"round"|"floor"|"ceil"|"ceiling"|"count"|"count_star"|"sum"|"avg"|"min"|"max"|"median"|
        "stddev_pop"|"stddev_samp"|"variance"|"var_pop"|"var_samp"|"lower"|"upper"|"length"|"char_length"|"substring"|"substr"|
        "trim"|"ltrim"|"rtrim"|"replace"|"concat"|"concat_ws"|"date_part"|"date_diff"|"date_trunc"|"year"|"month"|"day"|
        "row_number"|"rank"|"dense_rank"|"lag"|"lead"|"first_value"|"last_value"|"coalesce"|"nullif")
}
fn unqualified(obj:&serde_json::Map<String,Value>,field:&str)->bool{
    obj.get(field).is_none_or(|v|v.as_str()==Some("")||v.is_null())
}
fn inspect_ast(ast:&Value,approved:&HashSet<String>)->Result<(),String>{
    let mut stack=vec![(ast,0usize,std::sync::Arc::new(HashSet::<String>::new()))];let mut nodes=0usize;
    while let Some((v,depth,mut scope))=stack.pop(){
        nodes+=1;
        if depth>64||nodes>20_000{return Err("SQL policy AST budget exceeded".into());}
        match v{
            Value::Object(o)=>{
                let kind=o.get("type").and_then(Value::as_str).unwrap_or("");
                let class=o.get("class").and_then(Value::as_str).unwrap_or("");
                // The native serializer records CTE definitions on their query node.
                // Keep names scoped to descendants, never grant access to another catalog.
                if let Some(map)=o.get("cte_map"){
                    let entries=map.get("map").and_then(Value::as_array).ok_or("Unknown CTE map representation")?;
                    if entries.len()>16{return Err("CTE count budget exceeded".into());}
                    if !entries.is_empty(){
                        let mut local=scope.as_ref().clone();
                        let mut declared=HashSet::new();
                        for entry in entries{
                            let name=entry.get("key").and_then(Value::as_str).ok_or("Invalid CTE name")?.to_ascii_lowercase();
                            if name.is_empty()||name.len()>128||approved.contains(&name)||!declared.insert(name.clone())||entry.get("value").is_none(){
                                return Err("Duplicate, shadowing or invalid CTE name".into());
                            }
                            local.insert(name);
                        }
                        scope=std::sync::Arc::new(local);
                    }
                }
                if kind=="BASE_TABLE"{
                    let name=o.get("table_name").and_then(Value::as_str).ok_or("Missing table name")?.to_ascii_lowercase();
                    let physical=approved.contains(&name)&&o.get("schema_name").is_none_or(|x|x.as_str()==Some("")||x.as_str()==Some("main")||x.is_null());
                    let cte=scope.contains(&name)&&unqualified(o,"schema_name");
                    if !(physical||cte)||!unqualified(o,"catalog_name"){
                        return Err("SQL table is outside the approved snapshot catalog".into());
                    }
                }
                if matches!(kind,"TABLE_FUNCTION"|"TABLE_FUNCTION_REF"|"PIVOT"|"PIVOT_REF"|"SHOW_REF"|"RECURSIVE_CTE_NODE"|"CTE_NODE"|"CTE_REF"|"DELIM_GET"|"COLUMN_DATA"|"INVALID"){
                    return Err("SQL table construct is not allowed in isolated execution".into());
                }
                if let Some(f)=o.get("function_name"){
                    let name=f.as_str().ok_or("Invalid SQL function name")?;
                    if !allowed_function(name)||!unqualified(o,"schema")||!unqualified(o,"catalog"){
                        return Err("SQL function not allowed in isolated execution".into());
                    }
                }else if matches!(class,"FUNCTION"|"WINDOW")||kind=="FUNCTION"{
                    return Err("Unrecognized SQL function representation".into());
                }
                for child in o.values(){stack.push((child,depth+1,scope.clone()));}
            }
            Value::Array(a)=>for child in a{stack.push((child,depth+1,scope.clone()));},
            _=>{}
        }
    }
    Ok(())
}
pub(crate) struct ApprovedSnapshot{pub name:String,pub data:NativeArrowResult}
pub(crate) fn query_approved_snapshots(snapshots:Vec<ApprovedSnapshot>,sql:&str,params:&[duckdb::types::Value],timeout:Duration)->Result<TypedSqlResult,String>{
    if snapshots.len()>16||timeout.is_zero()||timeout>Duration::from_secs(30)||params.len()>256{return Err("Invalid isolated query limits".into());}
    let mut approved=HashSet::new();let mut total_rows=0usize;let mut total_bytes=0usize;
    for s in &snapshots{
        let name=s.name.to_ascii_lowercase();
        if name.is_empty()||name.len()>128||!name.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'_')||
            !approved.insert(name)||s.data.schema.fields().len()>256{return Err("Invalid approved snapshot name or schema".into());}
        total_rows=total_rows.checked_add(s.data.row_count).ok_or("Snapshot row overflow")?;
        for b in &s.data.batches{total_bytes=total_bytes.checked_add(b.get_array_memory_size()).ok_or("Snapshot byte overflow")?;}
        if total_rows>MAX_ROWS||total_bytes>MAX_BYTES{return Err("Isolated snapshot budget exceeded".into());}
    }
    let db=DuckDbStore::new_in_memory()?;
    {
        let c=db.connection().lock().map_err(|_|"Isolated DB lock poisoned")?;
        c.execute_batch("SET threads=2; SET memory_limit='128MB'; SET temp_directory=''; SET enable_external_access=false; SET autoload_known_extensions=false; SET autoinstall_known_extensions=false; SET lock_configuration=true")
            .map_err(|_|"Could not lock isolated SQL configuration")?;
    }
    let budget=ArrowImportBudget{max_rows:MAX_ROWS,max_total_bytes:MAX_BYTES,..Default::default()};
    for s in snapshots{db.import_private_arrow_batches(&s.name,s.data.schema,s.data.row_count,s.data.batches.into_iter().map(Ok),budget)?;}
    let (canonical,interrupt)={
        let c=db.connection().lock().map_err(|_|"Isolated DB lock poisoned")?;
        let (raw,ast)=parse_single_select(&c,sql)?;inspect_ast(&ast,&approved)?;
        (render_select(&c,&raw)?,c.interrupt_handle())
    };
    let expired=AtomicBool::new(false);
    let result=std::thread::scope(|scope|{
        let (done,wait)=mpsc::channel::<()>();let expired_ref=&expired;
        scope.spawn(move||{if matches!(wait.recv_timeout(timeout),Err(mpsc::RecvTimeoutError::Timeout)){
            expired_ref.store(true,Ordering::Release);interrupt.interrupt();
        }});
        let result=db.query_sql_typed_params(&canonical,params);let _=done.send(());result
    });
    if expired.load(Ordering::Acquire){return Err("Isolated SQL query deadline exceeded".into());}
    result
}
#[cfg(test)]
mod tests{
    use super::*;
    fn snapshot()->ApprovedSnapshot{
        let source=DuckDbStore::new_in_memory().unwrap();
        ApprovedSnapshot{name:"approved_fact".into(),data:source.query_sql_arrow("SELECT 1::BIGINT AS id, 42::INTEGER AS amount").unwrap()}
    }
    #[test]
    fn isolated_approved_data_and_denied_external_functions(){
        let run=|sql:&str|query_approved_snapshots(vec![snapshot()],sql,&[],Duration::from_secs(5));
        assert_eq!(run("SELECT SUM(amount)::BIGINT AS total FROM approved_fact").unwrap().rows[0][0].as_deref(),Some("42"));
        for sql in ["SELECT * FROM other_table","SELECT * FROM memory.main.approved_fact","SELECT * FROM read_csv_auto('private.csv')","SELECT * FROM duckdb_secrets()","SELECT current_setting('home_directory')","SELECT setseed(0.1)","SELECT * FROM query('SELECT 1')","SELECT 1; SELECT 2","COPY approved_fact TO 'private.csv'"]{
            assert!(run(sql).is_err(),"{sql}");
        }
    }
    #[test]
    fn private_snapshot_does_not_publish_application_version(){
        let before=super::super::duckdb_store::get_table_version("approved_fact");
        let p=query_approved_snapshots(vec![snapshot()],"SELECT id FROM approved_fact",&[],Duration::from_secs(5)).unwrap();
        assert_eq!(p.row_count,1);
        assert_eq!(super::super::duckdb_store::get_table_version("approved_fact"),before);
    }
}

#[cfg(test)]
mod cte_tests{
    use super::*;
    fn run(sql:&str)->Result<TypedSqlResult,String>{
        let source=DuckDbStore::new_in_memory()?;
        let data=source.query_sql_arrow("SELECT 1::BIGINT AS id, 42::INTEGER AS amount")?;
        query_approved_snapshots(vec![ApprovedSnapshot{name:"approved_fact".into(),data}],sql,&[],Duration::from_secs(5))
    }
    #[test]
    fn bounded_nonrecursive_ctes_and_denied_hidden_access(){
        let r=run("WITH a AS (SELECT amount FROM approved_fact), b AS (SELECT amount + 1 AS v FROM a) SELECT SUM(v)::BIGINT FROM b").unwrap();
        assert_eq!(r.rows[0][0].as_deref(),Some("43"));
        for sql in [
            "WITH a AS (SELECT * FROM other_table) SELECT * FROM a",
            "WITH a AS (SELECT * FROM read_csv_auto('private.csv')) SELECT * FROM a",
            "WITH a AS (SELECT * FROM duckdb_secrets()) SELECT * FROM a",
            "WITH a AS (SELECT amount FROM approved_fact) SELECT * FROM main.a",
            "WITH approved_fact AS (SELECT 1) SELECT * FROM approved_fact",
            "WITH RECURSIVE a(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM a) SELECT * FROM a",
        ]{assert!(run(sql).is_err(),"{sql}");}
    }
}
