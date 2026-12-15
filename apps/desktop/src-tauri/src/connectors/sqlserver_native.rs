//! Native SQL Server adapter using the canonical desktop dependency graph.
use crate::engine::{TypedSqlColumn,TypedSqlResult};
use super::sqlserver_profile::PreparedSqlServer;
use mssql_rs::{AuthMethod,BatchItem,Client,Column,ColumnType,Config,EncryptionLevel,ExecuteOptions};
use mssql_tds::datatypes::column_values::ColumnValues;
use std::time::Duration;

pub(super) fn config(p:&PreparedSqlServer)->Config{
    let mut c=Config::new();
    c.host(p.profile.host.clone()).port(p.profile.port)
        .database(p.profile.database.clone())
        .authentication(AuthMethod::sql_server(p.profile.user.clone(),p.password()))
        .encryption(EncryptionLevel::On).connect_timeout(5)
        .login_timeout(Some(10)).connect_retry_count(0);
    c
}

fn column(c:&Column)->Result<TypedSqlColumn,String>{
    use ColumnType::*;
    let (arrow,encoding)=match c.column_type(){
        Null=>("Null".into(),"null"),
        Bit=>("Boolean".into(),"boolean-text"),
        Int1=>("UInt8".into(),"integer-text"),
        Int2=>("Int16".into(),"integer-text"),
        Int4=>("Int32".into(),"integer-text"),
        Int8=>("Int64".into(),"integer-text"),
        Float4=>("Float32".into(),"float-text"),
        Float8=>("Float64".into(),"float-text"),
        Decimaln|Numericn=>{
            let p=c.precision().ok_or("Missing decimal precision")?;
            let s=c.scale().ok_or("Missing decimal scale")?;
            if p==0||p>38||s>p{return Err("Invalid decimal metadata".into());}
            (format!("Decimal128({p}, {s})"),"decimal-text")
        },
        Money=>("Decimal128(19, 4)".into(),"decimal-text"),
        Money4=>("Decimal128(10, 4)".into(),"decimal-text"),
        Date=>("Date32".into(),"epoch-days"),
        Time=>("Time64(Nanosecond)".into(),"midnight-nanoseconds"),
        Datetime2=>if temporal_scale(c)?<=6 {("Timestamp(Microsecond, None)".into(),"epoch-microseconds")} else {("Timestamp(Nanosecond, None)".into(),"epoch-nanoseconds")},
        Datetime4=>("Timestamp(Microsecond, None)".into(),"epoch-microseconds"),
        NVarchar|Varchar|NChar|Char|NText|Text|Guid=>("Utf8".into(),"utf8"),
        Binary|VarBinary|BigVarBin|Image=>("Binary".into(),"hex"),
        _=>return Err("Unsupported SQL Server column type".into()),
    };
    Ok(TypedSqlColumn{name:c.name().to_owned(),arrow_type:arrow,encoding:encoding.into()})
}
pub(super) fn temporal_scale(c:&Column)->Result<u8,String>{
    c.scale().filter(|s|*s<=7).ok_or("Missing or invalid SQL Server temporal scale".into())
}
pub(super) fn money_scaled(v:&ColumnValues)->Option<i128>{
    match v{
        ColumnValues::Money(x)=>Some(i128::from((i64::from(x.msb_part)<<32)|i64::from(x.lsb_part as u32))),
        ColumnValues::SmallMoney(x)=>Some(i128::from(x.int_val)),
        _=>None,
    }
}
fn money_text(n:i128)->String{
    let a=n.abs();format!("{}{}.{:04}",if n<0{"-"}else{""},a/10000,a%10000)
}
pub(super) fn time_nanos(v:&mssql_tds::datatypes::column_values::SqlTime)->Result<i64,String>{
    if v.scale>7||v.time_nanoseconds>=864_000_000_000{return Err("Invalid TDS time".into());}
    i64::try_from(v.time_nanoseconds*100).map_err(|_|"TDS time overflow".into())
}
pub(super) fn datetime2_epoch(v:&mssql_tds::datatypes::column_values::SqlDateTime2,nanos:bool)->Result<i64,String>{
    if v.days>3_652_058{return Err("Invalid TDS date".into());}
    let t=i128::from(time_nanos(&v.time)?);
    let total=(i128::from(v.days)-719162)*86_400_000_000_000+t;
    if !nanos&&total%1000!=0{return Err("Timestamp would lose fractional precision".into());}
    i64::try_from(if nanos{total}else{total/1000}).map_err(|_|"Timestamp outside exact Arrow range".into())
}
pub(super) fn small_datetime_epoch(v:&mssql_tds::datatypes::column_values::SqlSmallDateTime)->Result<i64,String>{
    if v.time>=1440{return Err("Invalid smalldatetime".into());}
    Ok((i64::from(v.days)-25567)*86_400_000_000+i64::from(v.time)*60_000_000)
}
fn scalar(v:&ColumnValues,encoding:&str)->Result<Option<String>,String>{
    use ColumnValues::*;
    let value=match(v,encoding){
        (Null,_)=>return Ok(None),
        (TinyInt(x),"integer-text")=>x.to_string(),
        (SmallInt(x),"integer-text")=>x.to_string(),
        (Int(x),"integer-text")=>x.to_string(),
        (BigInt(x),"integer-text")=>x.to_string(),
        (Real(x),"float-text") if x.is_finite()=>x.to_string(),
        (Float(x),"float-text") if x.is_finite()=>x.to_string(),
        (Decimal(x)|Numeric(x),"decimal-text")=>x.to_string(),
        (Bit(x),"boolean-text")=>x.to_string(),
        (Date(x),"epoch-days")=>(i64::from(x.get_days())-719162).to_string(),
        (Money(_)|SmallMoney(_),"decimal-text")=>money_text(money_scaled(v).ok_or("Invalid money")?),
        (Time(x),"midnight-nanoseconds")=>time_nanos(x)?.to_string(),
        (DateTime2(x),"epoch-microseconds")=>datetime2_epoch(x,false)?.to_string(),
        (DateTime2(x),"epoch-nanoseconds")=>datetime2_epoch(x,true)?.to_string(),
        (SmallDateTime(x),"epoch-microseconds")=>small_datetime_epoch(x)?.to_string(),
        (String(x),"utf8")=>x.to_utf8_string(),
        (Uuid(x),"utf8")=>x.to_string(),
        (Bytes(x),"hex")=>x.iter().map(|b|format!("{b:02x}")).collect(),
        _=>return Err("SQL Server value/schema mismatch".into()),
    };
    Ok(Some(value))
}

async fn read(c:&Config,sql:&str,limit:usize)->Result<TypedSqlResult,String>{
    tokio::time::timeout(Duration::from_secs(25),async {
        let mut client=Client::connect(c).await.map_err(|_|"SQL Server connection failed")?;
        let mut batch=client.simple_query_batch(sql,ExecuteOptions::new().timeout_secs(15));
        let mut columns:Option<Vec<TypedSqlColumn>>=None;
        let mut rows=Vec::new();
        let mut bytes=0usize;
        let mut ended=false;
        while let Some(item)=batch.next_item().await.map_err(|_|"SQL Server query failed")?{
            match item{
                BatchItem::ResultSetStart(meta)=>{
                    if columns.is_some()||meta.columns().len()>256{return Err("Unexpected result schema".into());}
                    columns=Some(meta.columns().iter().map(column).collect::<Result<Vec<_>,_>>()?);
                },
                BatchItem::Row(row)=>{
                    let cols=columns.as_ref().ok_or("Missing schema")?;
                    if ended||row.len()!=cols.len()||rows.len()>=limit||rows.len().saturating_add(1).saturating_mul(cols.len())>1_000_000{return Err("SQL Server result budget exceeded".into());}
                    let mut cells=Vec::with_capacity(cols.len());
                    for (i,col) in cols.iter().enumerate(){
                        let cell=scalar(row.raw_value(i).ok_or("Missing cell")?,&col.encoding)?;
                        bytes=bytes.checked_add(cell.as_ref().map_or(0,|s|s.len())).ok_or("Result byte overflow")?;
                        if bytes>16*1024*1024{return Err("SQL Server result byte budget exceeded".into());}
                        cells.push(cell);
                    }
                    rows.push(cells);
                },
                BatchItem::ResultSetEnd{..}=>{if ended{return Err("Unexpected result end".into());}ended=true;},
                _=>return Err("Unexpected SQL Server batch event".into()),
            }
        }
        if !ended{return Err("Incomplete SQL Server result".into());}
        Ok(TypedSqlResult{version:1,columns:columns.ok_or("Missing schema")?,row_count:rows.len(),rows})
    }).await.map_err(|_|"SQL Server timeout".to_string())?
}
const CATALOG:&str="SELECT CAST(s.name AS nvarchar(128)) AS schema_name, CAST(t.name AS nvarchar(128)) AS table_name FROM sys.tables t INNER JOIN sys.schemas s ON s.schema_id=t.schema_id ORDER BY s.name,t.name";
pub(super) fn ident(s:&str)->String{format!("[{}]",s.replace(']',"]]"))}
pub(super) async fn tables(c:&Config)->Result<Vec<(String,String)>,String>{
    read(c,CATALOG,10000).await?.rows.into_iter().map(|row|{
        match row.as_slice(){
            [Some(s),Some(t)]=>Ok((s.clone(),t.clone())),
            _=>Err("Invalid SQL Server catalog result".into())
        }
    }).collect()
}
async fn preview(c:&Config,schema:&str,table:&str,limit:usize)->Result<TypedSqlResult,String>{
    if !tables(c).await?.iter().any(|(s,t)|s==schema&&t==table){return Err("SQL Server base table not found".into());}
    let n=limit.clamp(1,5000);
    read(c,&format!("SELECT TOP ({n}) * FROM {}.{}",ident(schema),ident(table)),n).await
}
// Fixed catalog and validated identifier operations only. No raw SQL IPC.
pub async fn list_tables(p:&PreparedSqlServer)->Result<Vec<(String,String)>,String>{tables(&config(p)).await}
pub async fn preview_table(p:&PreparedSqlServer,schema:&str,table:&str,limit:usize)->Result<TypedSqlResult,String>{preview(&config(p),schema,table,limit).await}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::connectors::{ConnectionManager,InMemoryCredentialStore,sqlserver_profile::SqlServerProfile};
    #[test]
    fn identifiers_are_quoted(){assert_eq!(ident("a]b"),"[a]]b]");}
    #[test]
    fn exact_money_and_temporal_values(){
        use mssql_tds::datatypes::column_values::{SqlMoney,SqlSmallMoney,SqlTime,SqlDateTime2,SqlSmallDateTime};
        assert_eq!(scalar(&ColumnValues::Money(SqlMoney::from((-1,i32::MAX))),"decimal-text").unwrap().as_deref(),Some("922337203685477.5807"));
        assert_eq!(scalar(&ColumnValues::SmallMoney(SqlSmallMoney::from(i32::MIN)),"decimal-text").unwrap().as_deref(),Some("-214748.3648"));
        let time=SqlTime{time_nanoseconds:1234567,scale:7};
        assert_eq!(time_nanos(&time).unwrap(),123456700);
        let date=SqlDateTime2{days:719162,time};
        assert_eq!(datetime2_epoch(&date,true).unwrap(),123456700);
        assert!(datetime2_epoch(&date,false).is_err());
        assert_eq!(small_datetime_epoch(&SqlSmallDateTime{days:25567,time:1}).unwrap(),60_000_000);
    }
    #[tokio::test]
    #[ignore="requires isolated live SQL Server and fixture login"]
    async fn staged_desktop_native_catalog_and_preview(){
        assert_eq!(std::env::var("TRIGENYS_LIVE_SQLSERVER").as_deref(),Ok("1"));
        let p=SqlServerProfile::new("127.0.0.1".into(),1433,"tempdb".into(),"trigenys_reader".into()).unwrap();
        let store=InMemoryCredentialStore::new();
        p.remember(&store,&std::env::var("TRIGENYS_READER_PASSWORD").unwrap()).unwrap();
        let manager=ConnectionManager::new();
        assert!(manager.prepare_sqlserver(&p,&store,true).is_err());
        let prepared=manager.prepare_sqlserver(&p,&store,false).unwrap();
        // Default TLS must reject the isolated server's untrusted certificate.
        assert!(list_tables(&prepared).await.is_err());
        // Test-only trust exception; production adapter never calls trust_cert.
        let mut c=config(&prepared);c.trust_cert();
        let found=tables(&c).await.unwrap();
        assert!(found.contains(&("dbo".into(),"trigenys_fixture".into())));
        let result=preview(&c,"dbo","trigenys_fixture",1).await.unwrap();
        assert_eq!(result.rows,vec![vec![Some("9007199254740993".into()),Some("1234567890123456789012345678901234.5678".into()),None,Some(String::new())]]);
        assert_eq!(result.columns[1].encoding,"decimal-text");
        assert_eq!(result.columns[1].arrow_type,"Decimal128(38, 4)");
        assert!(preview(&c,"dbo","trigenys_fixture; DROP TABLE trigenys_fixture",1).await.is_err());
        assert!(read(&c,"UPDATE dbo.trigenys_fixture SET id=1",1).await.is_err());
        assert_eq!(preview(&c,"dbo","trigenys_fixture",1).await.unwrap(),result);
        println!("DESKTOP SQLSERVER: keyring profile, role denial, TLS rejection, catalog, exact typed preview, read-only identity PASS");
    }
}
