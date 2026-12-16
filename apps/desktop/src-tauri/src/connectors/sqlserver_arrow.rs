//! Stage complete, bounded native SQL Server results in anonymous Arrow IPC,
//! then reuse the existing atomic DuckDB Arrow appender. No network under DB lock.
use super::{sqlserver_native::{config,ident,tables,money_scaled,temporal_scale,datetime2_epoch,small_datetime_epoch,time_nanos},sqlserver_profile::PreparedSqlServer};
use crate::engine::{DuckDbStore,TypedImportReceipt,arrow_import::ArrowImportBudget};
use duckdb::arrow::{array::*,datatypes::{DataType,Field,Schema,SchemaRef,TimeUnit},record_batch::RecordBatch};
use arrow_ipc::{writer::FileWriter,reader::FileReader};
use mssql_rs::{BatchItem,Client,Column,ColumnType,Config,ExecuteOptions};
use mssql_tds::datatypes::column_values::ColumnValues;
use std::{fs::File,io::{Seek,SeekFrom},sync::Arc,time::Duration};

const MAX_ROWS:usize=1_000_000;
const BATCH_ROWS:usize=8192;
const MAX_BATCH_BYTES:usize=64*1024*1024;
const MAX_TOTAL_BYTES:usize=1024*1024*1024;
fn field(c:&Column)->Result<Field,String>{
    use ColumnType::*;
    let t=match c.column_type(){
        Bit=>DataType::Boolean,Int1=>DataType::UInt8,Int2=>DataType::Int16,Int4=>DataType::Int32,Int8=>DataType::Int64,
        Float4=>DataType::Float32,Float8=>DataType::Float64,Date=>DataType::Date32,
        Money=>DataType::Decimal128(19,4),Money4=>DataType::Decimal128(10,4),
        Datetime2=>DataType::Timestamp(if temporal_scale(c)?<=6{TimeUnit::Microsecond}else{TimeUnit::Nanosecond},None),
        Datetime4=>DataType::Timestamp(TimeUnit::Microsecond,None),
        Time=>DataType::Time64(TimeUnit::Nanosecond),
        Decimaln|Numericn=>{
            let p=c.precision().ok_or("Missing precision")?;let s=c.scale().ok_or("Missing scale")?;
            if p==0||p>38||s>p{return Err("Invalid decimal metadata".into());}
            DataType::Decimal128(p,s as i8)
        },
        NVarchar|Varchar|NChar|Char|NText|Text|Guid=>DataType::Utf8,
        Binary|VarBinary|BigVarBin|Image=>DataType::Binary,
        _=>return Err("Unsupported native Arrow column".into())
    };
    Ok(Field::new(c.name(),t,c.nullable()))
}
fn to_batch(schema:SchemaRef,rows:&[Vec<ColumnValues>])->Result<RecordBatch,String>{
    use ColumnValues::*;
    let mut arrays:Vec<ArrayRef>=Vec::new();
    for (i,f) in schema.fields().iter().enumerate(){
        macro_rules! primitive{($array:ident,$variant:ident)=>{
            Arc::new($array::from(rows.iter().map(|r|match &r[i]{Null=>Ok(None),$variant(v)=>Ok(Some(*v)),_=>Err("Native Arrow value mismatch")}).collect::<Result<Vec<_>,_>>()?)) as ArrayRef
        };}
        let array:ArrayRef=match f.data_type(){
            DataType::Boolean=>primitive!(BooleanArray,Bit),
            DataType::UInt8=>primitive!(UInt8Array,TinyInt),DataType::Int16=>primitive!(Int16Array,SmallInt),
            DataType::Int32=>primitive!(Int32Array,Int),DataType::Int64=>primitive!(Int64Array,BigInt),
            DataType::Float32=>primitive!(Float32Array,Real),DataType::Float64=>primitive!(Float64Array,Float),
            DataType::Decimal128(p,s)=>{
                let values=rows.iter().map(|r|match &r[i]{
                    Null=>Ok(None),
                    Decimal(d)|Numeric(d) if d.scale==*s as u8 && d.precision==*p=>{
                        let m=i128::try_from(d.magnitude()).map_err(|_|"Decimal magnitude overflow")?;
                        Ok(Some(if d.is_positive{m}else{-m}))
                    },
                    v @ (Money(_)|SmallMoney(_)) if *s==4=>money_scaled(v).map(Some).ok_or("Native money mismatch"),
                    _=>Err("Native decimal metadata mismatch")
                }).collect::<Result<Vec<_>,_>>()?;
                Arc::new(Decimal128Array::from(values).with_precision_and_scale(*p,*s).map_err(|e|e.to_string())?)
            },
            DataType::Timestamp(TimeUnit::Microsecond,None)=>{
                Arc::new(TimestampMicrosecondArray::from(rows.iter().map(|r|match &r[i]{
                    Null=>Ok(None),DateTime2(d)=>datetime2_epoch(d,false).map(Some),
                    SmallDateTime(d)=>small_datetime_epoch(d).map(Some),_=>Err("Native timestamp mismatch".into())
                }).collect::<Result<Vec<_>,std::string::String>>()?))
            },
            DataType::Timestamp(TimeUnit::Nanosecond,None)=>{
                Arc::new(TimestampNanosecondArray::from(rows.iter().map(|r|match &r[i]{
                    Null=>Ok(None),DateTime2(d)=>datetime2_epoch(d,true).map(Some),_=>Err("Native timestamp mismatch".into())
                }).collect::<Result<Vec<_>,std::string::String>>()?))
            },
            DataType::Time64(TimeUnit::Nanosecond)=>{
                Arc::new(Time64NanosecondArray::from(rows.iter().map(|r|match &r[i]{
                    Null=>Ok(None),Time(t)=>time_nanos(t).map(Some),_=>Err("Native time mismatch".into())
                }).collect::<Result<Vec<_>,std::string::String>>()?))
            },
            DataType::Date32=>{
                Arc::new(Date32Array::from(rows.iter().map(|r|match &r[i]{
                    Null=>Ok(None),Date(d)=>i32::try_from(i64::from(d.get_days())-719162).map(Some).map_err(|_|"Date overflow"),
                    _=>Err("Native date mismatch")
                }).collect::<Result<Vec<_>,_>>()?))
            },
            DataType::Utf8=>{
                let mut b=StringBuilder::new();
                for r in rows{match &r[i]{Null=>b.append_null(),String(v)=>b.append_value(v.to_utf8_string()),Uuid(v)=>b.append_value(v.to_string()),_=>return Err("Native text mismatch".into())}}
                Arc::new(b.finish())
            },
            DataType::Binary=>{
                let mut b=BinaryBuilder::new();
                for r in rows{match &r[i]{Null=>b.append_null(),Bytes(v)=>b.append_value(v),_=>return Err("Native binary mismatch".into())}}
                Arc::new(b.finish())
            },
            _=>return Err("Unsupported native Arrow array".into())
        };
        arrays.push(array);
    }
    let b=RecordBatch::try_new(schema,arrays).map_err(|e|e.to_string())?;
    if b.get_array_memory_size()>MAX_BATCH_BYTES{return Err("Arrow batch budget exceeded".into());}
    Ok(b)
}
pub(crate) struct Staged{file:File,schema:SchemaRef,rows:usize}
async fn stage(c:&Config,schema:&str,table:&str,max_rows:usize)->Result<Staged,String>{
    if max_rows==0||max_rows>MAX_ROWS{return Err("Invalid source row budget".into());}
    if !tables(c).await?.iter().any(|(s,t)|s==schema&&t==table){return Err("SQL Server base table not found".into());}
    // One locked statement; TOP cap+1 detects overflow instead of silently importing a preview.
    let sql=format!("SELECT TOP ({}) * FROM {}.{} WITH (HOLDLOCK)",max_rows+1,ident(schema),ident(table));
    tokio::time::timeout(Duration::from_secs(120),async {
        let mut client=Client::connect(c).await.map_err(|_|"SQL Server connection failed")?;
        let mut stream=client.simple_query_batch(&sql,ExecuteOptions::new().timeout_secs(100));
        let mut schema:Option<SchemaRef>=None;
        let mut writer:Option<FileWriter<File>>=None;
        let mut rows=Vec::new();let mut count=0usize;let mut pending=0usize;let mut total=0usize;let mut ended=false;
        while let Some(item)=stream.next_item().await.map_err(|_|"SQL Server stream failed")?{
            match item{
                BatchItem::ResultSetStart(meta)=>{
                    if schema.is_some()||meta.columns().is_empty()||meta.columns().len()>256{return Err("Unexpected source schema".into());}
                    let s=Arc::new(Schema::new(meta.columns().iter().map(field).collect::<Result<Vec<_>,_>>()?));
                    writer=Some(FileWriter::try_new(tempfile::tempfile().map_err(|_|"Could not create private staging file")?,s.as_ref()).map_err(|e|e.to_string())?);
                    schema=Some(s);
                },
                BatchItem::Row(row)=>{
                    let s=schema.as_ref().ok_or("Missing source schema")?;
                    if ended||row.len()!=s.fields().len()||count>=max_rows{return Err("Source row budget or schema mismatch".into());}
                    let values=(0..row.len()).map(|i|row.raw_value(i).cloned().ok_or("Missing source cell")).collect::<Result<Vec<_>,_>>()?;
                    for v in &values{
                        let size=match v{ColumnValues::String(x)=>x.to_utf8_string().len(),ColumnValues::Bytes(x)=>x.len(),_=>32};
                        pending=pending.checked_add(size).ok_or("Source byte overflow")?;
                    }
                    if pending>MAX_BATCH_BYTES/2{return Err("Source batch budget exceeded".into());}
                    rows.push(values);count+=1;
                    if rows.len()==BATCH_ROWS{
                        let b=to_batch(s.clone(),&rows)?;
                        total=total.checked_add(b.get_array_memory_size()).ok_or("Arrow byte overflow")?;
                        if total>MAX_TOTAL_BYTES{return Err("Source Arrow budget exceeded".into());}
                        writer.as_mut().ok_or("Missing writer")?.write(&b).map_err(|e|e.to_string())?;
                        rows.clear();pending=0;
                    }
                },
                BatchItem::ResultSetEnd{..}=>{if ended||schema.is_none(){return Err("Unexpected source result end".into());}ended=true;},
                _=>return Err("Unexpected source batch event".into())
            }
        }
        if !ended{return Err("Incomplete native stream".into());}
        let schema=schema.ok_or("Missing schema")?;
        let mut writer=writer.ok_or("Missing writer")?;
        if !rows.is_empty(){
            let b=to_batch(schema.clone(),&rows)?;
            total=total.checked_add(b.get_array_memory_size()).ok_or("Arrow byte overflow")?;
            if total>MAX_TOTAL_BYTES{return Err("Source Arrow budget exceeded".into());}
            writer.write(&b).map_err(|e|e.to_string())?;
        }
        writer.finish().map_err(|e|e.to_string())?;
        let mut file=writer.into_inner().map_err(|e|e.to_string())?;
        if file.metadata().map_err(|_|"Staging metadata failed")?.len()>MAX_TOTAL_BYTES as u64{return Err("Staging file budget exceeded".into());}
        file.seek(SeekFrom::Start(0)).map_err(|_|"Staging seek failed")?;
        Ok(Staged{file,schema,rows:count})
    }).await.map_err(|_|"SQL Server snapshot timeout".to_string())?
}
pub(crate) async fn stage_table(p:&PreparedSqlServer,schema:&str,table:&str)->Result<Staged,String>{
    stage(&config(p),schema,table,MAX_ROWS).await
}
pub(crate) fn materialize_payload(db:&DuckDbStore,target:&str,label:&str,s:Staged)->Result<crate::engine::ImportedTablePayload,String>{
    let reader=FileReader::try_new(s.file,None).map_err(|e|e.to_string())?;
    db.import_arrow_batches_with(target,s.schema,s.rows,reader.map(|b|b.map_err(|e|e.to_string())),ArrowImportBudget::default(),|conn,receipt|{
        let payload=crate::engine::duckdb_store::build_table_payload_unversioned(conn,target,label)?;
        if payload.total_rows!=receipt.row_count||payload.columns.len()!=receipt.column_count{return Err("Imported payload mismatch".into());}
        Ok(payload)
    })
}
fn materialize(db:&DuckDbStore,target:&str,s:Staged)->Result<TypedImportReceipt,String>{
    let reader=FileReader::try_new(s.file,None).map_err(|e|e.to_string())?;
    db.import_arrow_batches(target,s.schema,s.rows,reader.map(|b|b.map_err(|e|e.to_string())),ArrowImportBudget::default())
}
pub(super) async fn import_table(db:&DuckDbStore,p:&PreparedSqlServer,schema:&str,table:&str,target:&str)->Result<TypedImportReceipt,String>{
    let staged=stage(&config(p),schema,table,MAX_ROWS).await?;
    materialize(db,target,staged)
}

#[cfg(test)]
mod tests{
    use super::*;
    use crate::connectors::{ConnectionManager,InMemoryCredentialStore,sqlserver_profile::SqlServerProfile};
    #[test]
    fn exact_tds_money_and_time_arrow_roundtrip_offline(){
        use mssql_tds::datatypes::column_values::{SqlMoney,SqlSmallMoney,SqlTime,SqlDateTime2,SqlSmallDateTime};
        let schema=Arc::new(Schema::new(vec![
            Field::new("money",DataType::Decimal128(19,4),true),
            Field::new("small",DataType::Decimal128(10,4),true),
            Field::new("clock",DataType::Time64(TimeUnit::Nanosecond),true),
            Field::new("ts",DataType::Timestamp(TimeUnit::Nanosecond,None),true),
            Field::new("minute",DataType::Timestamp(TimeUnit::Microsecond,None),true)
        ]));
        let clock=SqlTime{time_nanoseconds:1234567,scale:7};
        let data=vec![vec![ColumnValues::Money(SqlMoney::from((-1,i32::MAX))),
            ColumnValues::SmallMoney(SqlSmallMoney::from(i32::MIN)),ColumnValues::Time(clock.clone()),
            ColumnValues::DateTime2(SqlDateTime2{days:719162,time:clock}),
            ColumnValues::SmallDateTime(SqlSmallDateTime{days:25567,time:1})],vec![ColumnValues::Null;5]];
        let batch=to_batch(schema.clone(),&data).unwrap();
        let db=DuckDbStore::new_in_memory().unwrap();
        db.import_arrow_batches("exact_tds",schema,2,[Ok(batch)],ArrowImportBudget::default()).unwrap();
        let r=db.query_sql_typed("SELECT * FROM exact_tds ORDER BY money DESC NULLS LAST").unwrap();
        assert_eq!(r.rows,vec![vec![Some("922337203685477.5807".into()),Some("-214748.3648".into()),Some("123456700".into()),Some("123456700".into()),Some("60000000".into())],vec![None;5]]);
    }
    #[tokio::test]
    #[ignore="requires isolated SQL Server with trusted test CA"]
    async fn live_native_arrow_end_to_end(){
        assert_eq!(std::env::var("TRIGENYS_LIVE_SQLSERVER").as_deref(),Ok("1"));
        let p=SqlServerProfile::new("127.0.0.1".into(),1433,"tempdb".into(),"trigenys_reader".into()).unwrap();
        let store=InMemoryCredentialStore::new();
        p.remember(&store,&std::env::var("TRIGENYS_READER_PASSWORD").unwrap()).unwrap();
        let manager=ConnectionManager::new();
        let prepared=manager.prepare_sqlserver(&p,&store,false).unwrap();
        let mut wrong=config(&prepared);wrong.host_name_in_certificate("wrong-name.invalid");
        assert!(tables(&wrong).await.is_err());
        let db=DuckDbStore::new_in_memory().unwrap();
        let r=import_table(&db,&prepared,"dbo","trigenys_arrow_fixture","remote_fact").await.unwrap();
        assert_eq!(r.row_count,131072);
        let got=db.query_sql_typed("SELECT count(*) AS n, sum(id) AS checksum FROM remote_fact").unwrap();
        assert_eq!(got.rows[0][0].as_deref(),Some("131072"));
        assert_eq!(got.rows[0][1].as_deref(),Some("8589869056"));
        let sample=db.query_sql_typed("SELECT amount, day, note FROM remote_fact WHERE id=0").unwrap();
        assert_eq!(sample.rows[0],vec![Some("1234567890123456789012345678901234.5678".into()),Some("-1".into()),None]);
        assert!(stage(&config(&prepared),"dbo","trigenys_arrow_fixture",10).await.is_err());
        assert!(db.preview_table_typed("rejected",1).is_err());
        println!("SQLSERVER ARROW LIVE: trusted CA, wrong hostname rejection, 131072 rows, checksum, exact decimal/date/null and cap PASS");
    }
}
