//! Candidate native SQL Server adapter, compiled in the pinned Microsoft workspace.
//! Not wired to the application or authorized to run untrusted SQL.
use mssql_rs::{BatchItem, Client, Config, ExecuteOptions};
use mssql_tds::datatypes::column_values::ColumnValues;
use std::time::Duration;

#[derive(Debug,PartialEq,Eq)]
struct NativeResult {
    columns: Vec<String>,
    rows: Vec<Vec<Option<String>>>,
}

fn scalar(value:&ColumnValues)->Result<Option<String>,String>{
    use ColumnValues::*;
    Ok(Some(match value {
        Null=>return Ok(None),
        TinyInt(v)=>v.to_string(),SmallInt(v)=>v.to_string(),
        Int(v)=>v.to_string(),BigInt(v)=>v.to_string(),
        Real(v) if v.is_finite()=>v.to_string(),
        Float(v) if v.is_finite()=>v.to_string(),
        Decimal(v)|Numeric(v)=>v.to_string(),
        Bit(v)=>v.to_string(),
        String(v)=>v.to_utf8_string(),
        Bytes(v)=>v.iter().map(|b|format!("{b:02x}")).collect(),
        Uuid(v)=>v.to_string(),
        _=>return Err("Unsupported native SQL Server scalar".into()),
    }))
}

// The caller must be trusted and select an explicitly granted endpoint.
// New connection per operation: any failure/timeout retires the connection.
async fn read(config:&Config,sql:&str,max_rows:usize,max_bytes:usize)->Result<NativeResult,String>{
    tokio::time::timeout(Duration::from_secs(20),async {
        let mut client=Client::connect(config).await.map_err(|_|"SQL Server connection failed")?;
        let mut batch=client.simple_query_batch(sql,ExecuteOptions::new().timeout_secs(15));
        let mut columns=None;
        let mut rows=Vec::new();
        let mut bytes=0usize;
        let mut ended=false;
        while let Some(item)=batch.next_item().await.map_err(|_|"SQL Server query failed")?{
            match item {
                BatchItem::ResultSetStart(meta)=>{
                    if columns.is_some(){return Err("Multiple result sets denied".into());}
                    let names:Vec<_>=meta.columns().iter().map(|c|c.name().to_owned()).collect();
                    if names.len()>256{return Err("Column budget exceeded".into());}
                    columns=Some(names);
                },
                BatchItem::Row(row)=>{
                    let names=columns.as_ref().ok_or("Missing row metadata")?;
                    if ended||row.len()!=names.len()||rows.len()>=max_rows{return Err("Row budget or schema mismatch".into());}
                    let mut cells=Vec::new();
                    for i in 0..row.len(){
                        let cell=scalar(row.raw_value(i).ok_or("Missing cell")?)?;
                        bytes=bytes.checked_add(cell.as_ref().map_or(0,|s|s.len())).ok_or("Byte budget overflow")?;
                        if bytes>max_bytes{return Err("Byte budget exceeded".into());}
                        cells.push(cell);
                    }
                    rows.push(cells);
                },
                BatchItem::ResultSetEnd{..}=>{ended=true;},
                BatchItem::NoRows{..}=>return Err("Non-row statement denied".into()),
                _=>return Err("Unsupported batch event".into()),
            }
        }
        if !ended{return Err("Incomplete result set".into());}
        Ok(NativeResult{columns:columns.ok_or("Missing result set")?,rows})
    }).await.map_err(|_|"SQL Server operation timed out".to_string())?
}

#[cfg(test)]
mod tests{
    use super::*;
    use mssql_rs::{AuthMethod,EncryptionLevel};
    use mssql_mock_tds::{MockTdsServer,ColumnDefinition,ColumnValue,QueryResponse,Row,SqlDataType};
    use mssql_tds::datatypes::decoder::DecimalParts;
    use tokio::sync::oneshot;

    #[test]
    fn exact_decimal_38_digits_and_null(){
        let d=DecimalParts::new(false,38,4,12345678901234567890123456789012345678);
        assert_eq!(scalar(&ColumnValues::Decimal(d)).unwrap().unwrap(),"-1234567890123456789012345678901234.5678");
        assert_eq!(scalar(&ColumnValues::Null).unwrap(),None);
        assert_eq!(scalar(&ColumnValues::BigInt(9007199254740993)).unwrap(),Some("9007199254740993".into()));
    }

    #[tokio::test]
    #[ignore="requires explicit isolated SQL Server container"]
    async fn live_sqlserver_exact_results(){
        assert_eq!(std::env::var("TRIGENYS_LIVE_SQLSERVER").as_deref(),Ok("1"));
        let password=std::env::var("SQL_PASSWORD").expect("ephemeral SQL Server password");
        let mut config=Config::new();
        // Self-signed server certificate permitted ONLY in isolated CI.
        // Never reuse this configuration for a user connection.
        config.host("127.0.0.1").port(1433).database("master")
            .authentication(AuthMethod::sql_server("sa",password)).trust_cert()
            .connect_retry_count(0);
        let r=read(&config,"SELECT CAST(9007199254740993 AS bigint) AS id, CAST(NULL AS bigint) AS id, CAST('1234567890123456789012345678901234.5678' AS decimal(38,4)) AS amount, CAST(N'' AS nvarchar(10)) AS empty_text",10,4096).await.unwrap();
        assert_eq!(r.columns,vec!["id","id","amount","empty_text"]);
        assert_eq!(r.rows,vec![vec![Some("9007199254740993".into()),None,Some("1234567890123456789012345678901234.5678".into()),Some(String::new())]]);
        let empty=read(&config,"SELECT CAST(1 AS int) AS n WHERE 1=0",10,4096).await.unwrap();
        assert_eq!(empty.columns,vec!["n"]);assert!(empty.rows.is_empty());
        assert!(read(&config,"SELECT 1 AS n UNION ALL SELECT 2",1,4096).await.is_err());
        let ver=read(&config,"SELECT CAST(SERVERPROPERTY('ProductVersion') AS nvarchar(64)) AS version",1,1024).await.unwrap();
        println!("SQLSERVER LIVE: version={:?}; exact decimal, bigint, NULL, duplicate labels, empty metadata, cap PASS",ver.rows);
    }

    #[tokio::test]
    async fn positional_results_over_real_mock_tds_wire(){
        let server=MockTdsServer::new("127.0.0.1:0").await.unwrap();
        let addr=server.local_addr();
        let sql="SELECT id, id FROM fixture";
        let empty="SELECT id FROM fixture WHERE 1=0";
        {
            let registry=server.query_registry();
            let mut registry=registry.lock().await;
            registry.register(sql,QueryResponse::new(vec![ColumnDefinition::new("id",SqlDataType::BigInt),ColumnDefinition::new("id",SqlDataType::BigInt)],vec![Row::new(vec![ColumnValue::BigInt(9007199254740993),ColumnValue::Null])]));
            registry.register(empty,QueryResponse::new(vec![ColumnDefinition::new("id",SqlDataType::BigInt)],vec![]));
        }
        let (tx,rx)=oneshot::channel();
        let task=tokio::spawn(server.run_with_shutdown(rx));
        let mut config=Config::new();
        // Cleartext only for this synthetic loopback mock; not a production config.
        config.host("127.0.0.1").port(addr.port()).authentication(AuthMethod::sql_server("mock","test-only")).encryption(EncryptionLevel::Off);
        let got=read(&config,sql,10,1024).await;
        let empty_result=read(&config,empty,10,1024).await;
        let bounded=read(&config,sql,0,1024).await;
        let bytes=read(&config,sql,10,1).await;
        tx.send(()).unwrap();task.await.unwrap().unwrap();
        assert_eq!(got.unwrap(),NativeResult{columns:vec!["id".into(),"id".into()],rows:vec![vec![Some("9007199254740993".into()),None]]});
        assert_eq!(empty_result.unwrap(),NativeResult{columns:vec!["id".into()],rows:vec![]});
        assert!(bounded.is_err());
        assert!(bytes.is_err());
        println!("SQLSERVER native TDS mock: positional bigint/null, empty schema, row and byte caps PASS");
    }
}
