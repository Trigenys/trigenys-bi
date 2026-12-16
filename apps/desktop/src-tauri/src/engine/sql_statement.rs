//! Single statement gate using DuckDB's bundled SQL parser/JSON extension.
//! This is statement-shape validation, not a catalog/function authorization sandbox.
use duckdb::Connection;
use serde_json::Value;

pub(crate) fn parse_single_select(conn:&Connection,sql:&str)->Result<(String,Value),String>{
    if sql.trim().is_empty()||sql.len()>128*1024{return Err("Invalid SQL statement length".into());}
    let ast:String=conn.query_row("SELECT CAST(json_serialize_sql(CAST(? AS VARCHAR)) AS VARCHAR)",[sql],|r|r.get(0))
        .map_err(|_|"SQL parser unavailable or statement invalid")?;
    if ast.len()>4*1024*1024{return Err("SQL AST budget exceeded".into());}
    let parsed:Value=serde_json::from_str(&ast).map_err(|_|"Invalid SQL AST")?;
    if parsed.get("error").and_then(Value::as_bool)!=Some(false)||parsed.get("statements").and_then(Value::as_array).map(Vec::len)!=Some(1){
        return Err("Exactly one SELECT statement is required".into());
    }
    Ok((ast,parsed))
}
pub(crate) fn single_select(conn:&Connection,sql:&str)->Result<String,String>{
    let (ast,_)=parse_single_select(conn,sql)?;
    render_select(conn,&ast)
}
pub(crate) fn render_select(conn:&Connection,ast:&str)->Result<String,String>{
    // Render the verified AST, not the original text, before embedding in
    // a preview subquery or CTAS. A trailing comment/semicolon cannot escape.
    let canonical:String=conn.query_row("SELECT json_deserialize_sql(CAST(? AS JSON))",[ast],|r|r.get(0))
        .map_err(|_|"Could not render validated SQL")?;
    Ok(canonical)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn native_parser_rejects_multiple_and_mutating_statements(){
        let c=Connection::open_in_memory().unwrap();
        for sql in ["", "SELECT 1; SELECT 2", "CREATE TABLE x(i INT)", "DROP TABLE x", "COPY (SELECT 1) TO 'x.csv'", "SELECT 1) AS x; SELECT 2 --"]{
            assert!(single_select(&c,sql).is_err(),"{sql}");
        }
        for sql in ["SELECT ';' AS x; -- comment", "WITH t AS (SELECT 1 AS x) SELECT x FROM t", "SELECT 1 UNION ALL SELECT 2"]{
            let canonical=single_select(&c,sql).unwrap();
            let query=format!("SELECT count(*) FROM ({canonical}) AS checked");
            assert!(c.query_row(&query,[],|r|r.get::<_,i64>(0)).unwrap()>0);
        }
    }
}
