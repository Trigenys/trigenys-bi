//! Bounded streaming import with the upstream duckdb-rs Arrow Appender.
//! Internal API: caller provides a complete, authorized RecordBatch stream.
use super::{DuckDbStore,TypedImportReceipt};
use super::duckdb_store::{quote_ident,bump_table_version};
use duckdb::arrow::{array::{Array,ArrayRef,StringArray,Time64NanosecondArray},datatypes::{DataType,Field,Schema,SchemaRef,TimeUnit},record_batch::RecordBatch};
use std::sync::Arc;
use std::collections::HashSet;

#[derive(Clone,Copy,Debug)]
pub struct ArrowImportBudget{
    pub max_rows:usize,
    pub max_batch_rows:usize,
    pub max_batch_bytes:usize,
    pub max_total_bytes:usize,
    pub max_batches:usize,
}
impl Default for ArrowImportBudget{
    fn default()->Self{
        Self{max_rows:1_000_000,max_batch_rows:65_536,max_batch_bytes:64*1024*1024,max_total_bytes:1024*1024*1024,max_batches:4096}
    }
}
fn sql_type(t:&DataType)->Result<String,String>{
    use DataType::*;
    Ok(match t{
        Boolean=>"BOOLEAN",Int8=>"TINYINT",Int16=>"SMALLINT",Int32=>"INTEGER",Int64=>"BIGINT",
        UInt8=>"UTINYINT",UInt16=>"USMALLINT",UInt32=>"UINTEGER",UInt64=>"UBIGINT",
        Float32=>"FLOAT",Float64=>"DOUBLE",
        Utf8|LargeUtf8=>"VARCHAR",Binary|LargeBinary=>"BLOB",Date32=>"DATE",
        Time64(TimeUnit::Nanosecond)=>"TIME_NS",
        Timestamp(TimeUnit::Second,None)=>"TIMESTAMP_S",
        Timestamp(TimeUnit::Millisecond,None)=>"TIMESTAMP_MS",
        Timestamp(TimeUnit::Microsecond,None)=>"TIMESTAMP",
        Timestamp(TimeUnit::Nanosecond,None)=>"TIMESTAMP_NS",
        Decimal32(p,s)|Decimal64(p,s)|Decimal128(p,s)=>{
            if *p==0||*p>38||*s<0||(*s as u8)>*p{return Err("Unsupported decimal precision or scale".into());}
            return Ok(format!("DECIMAL({p},{s})"));
        },
        _=>return Err("Unsupported Arrow import type".into()),
    }.into())
}
// duckdb-rs v1.20001.0 Arrow appender converts Time64(ns) through
// microseconds. Carry the exact ISO clock as UTF8 to the native TIME_NS
// cast in DuckDB instead; the physical destination remains TIME_NS.
fn exact_clock_batch(b:RecordBatch)->Result<RecordBatch,String>{
    if !b.schema().fields().iter().any(|f|matches!(f.data_type(),DataType::Time64(TimeUnit::Nanosecond))){return Ok(b);}
    let mut fields=Vec::new();let mut arrays:Vec<ArrayRef>=Vec::new();
    for (f,a) in b.schema().fields().iter().zip(b.columns()){
        if matches!(f.data_type(),DataType::Time64(TimeUnit::Nanosecond)){
            let a=a.as_any().downcast_ref::<Time64NanosecondArray>().ok_or("Invalid nanosecond clock array")?;
            let mut values=Vec::with_capacity(a.len());
            for i in 0..a.len(){
                if a.is_null(i){values.push(None);continue;}
                let n=a.value(i);
                if !(0..86_400_000_000_000).contains(&n){return Err("Nanosecond clock out of range".into());}
                let seconds=n/1_000_000_000;
                values.push(Some(format!("{:02}:{:02}:{:02}.{:09}",seconds/3600,seconds/60%60,seconds%60,n%1_000_000_000)));
            }
            fields.push(Field::new(f.name(),DataType::Utf8,f.is_nullable()));
            arrays.push(Arc::new(StringArray::from(values)));
        }else{fields.push(f.as_ref().clone());arrays.push(a.clone());}
    }
    RecordBatch::try_new(Arc::new(Schema::new(fields)),arrays).map_err(|e|e.to_string())
}
fn valid_name(s:&str)->bool{!s.trim().is_empty()&&s.len()<=512&&!s.chars().any(char::is_control)}
impl DuckDbStore{
    /// Consumes at most one source batch at a time; rollback includes table
    /// creation and every previously flushed batch. expected_rows is the
    /// complete source snapshot count, not the size of a preview.
    /// No async/network wait while holding this lock: use a local staged
    /// reader or a bounded producer on another thread, never the same DB.
    pub fn import_arrow_batches<I>(&self,target:&str,schema:SchemaRef,expected_rows:usize,batches:I,budget:ArrowImportBudget)->Result<TypedImportReceipt,String>
    where I:IntoIterator<Item=Result<RecordBatch,String>>{
        self.import_arrow_batches_with(target,schema,expected_rows,batches,budget,|_,receipt|Ok(receipt))
    }

    /// The caller can validate the result payload before the transaction commits.
    pub(crate) fn import_arrow_batches_with<I,T,F>(&self,target:&str,schema:SchemaRef,expected_rows:usize,batches:I,budget:ArrowImportBudget,finish:F)->Result<T,String>
    where I:IntoIterator<Item=Result<RecordBatch,String>>,F:FnOnce(&duckdb::Connection,TypedImportReceipt)->Result<T,String>{
        self.import_arrow_batches_impl(target,schema,expected_rows,batches,budget,true,finish)
    }

    pub(crate) fn import_private_arrow_batches<I>(&self,target:&str,schema:SchemaRef,expected_rows:usize,batches:I,budget:ArrowImportBudget)->Result<TypedImportReceipt,String>
    where I:IntoIterator<Item=Result<RecordBatch,String>>{
        self.import_arrow_batches_impl(target,schema,expected_rows,batches,budget,false,|_,receipt|Ok(receipt))
    }

    fn import_arrow_batches_impl<I,T,F>(&self,target:&str,schema:SchemaRef,expected_rows:usize,batches:I,budget:ArrowImportBudget,publish_version:bool,finish:F)->Result<T,String>
    where I:IntoIterator<Item=Result<RecordBatch,String>>,F:FnOnce(&duckdb::Connection,TypedImportReceipt)->Result<T,String>{
        let defaults=ArrowImportBudget::default();
        if !valid_name(target)||schema.fields().is_empty()||schema.fields().len()>256||
            expected_rows>budget.max_rows||budget.max_rows>defaults.max_rows||
            budget.max_batch_rows==0||budget.max_batch_rows>defaults.max_batch_rows||
            budget.max_batch_bytes==0||budget.max_batch_bytes>defaults.max_batch_bytes||
            budget.max_total_bytes==0||budget.max_total_bytes>defaults.max_total_bytes||
            budget.max_batches==0||budget.max_batches>defaults.max_batches||
            !schema.metadata().is_empty(){
            return Err("Invalid Arrow import schema or budget".into());
        }
        let mut names=HashSet::new();
        let mut defs=Vec::new();
        for f in schema.fields(){
            if !valid_name(f.name())||!names.insert(f.name().to_ascii_lowercase())||!f.metadata().is_empty(){
                return Err("Invalid or duplicate Arrow field".into());
            }
            defs.push(format!("{} {}{}",quote_ident(f.name()),sql_type(f.data_type())?,if f.is_nullable(){""}else{" NOT NULL"}));
        }
        let mut conn=self.connection().lock().map_err(|_|"DuckDB lock poisoned")?;
        let tx=conn.transaction().map_err(|_|"Could not begin Arrow import")?;
        let table=format!("memory.main.{}",quote_ident(target));
        tx.execute(&format!("CREATE TABLE {table} ({})",defs.join(", ")),[])
            .map_err(|_|"Destination table already exists or could not be created")?;
        let mut rows=0usize;let mut total_bytes=0usize;let mut count=0usize;
        {
            let mut app=tx.appender_to_catalog_and_db(target,"memory","main").map_err(|_|"Could not open Arrow appender")?;
            for batch in batches{
                let b=batch?;
                count=count.checked_add(1).ok_or("Batch count overflow")?;
                let size=b.get_array_memory_size();
                total_bytes=total_bytes.checked_add(size).ok_or("Arrow byte count overflow")?;
                rows=rows.checked_add(b.num_rows()).ok_or("Arrow row count overflow")?;
                if count>budget.max_batches||b.num_rows()>budget.max_batch_rows||size>budget.max_batch_bytes||
                    total_bytes>budget.max_total_bytes||rows>expected_rows||b.schema().as_ref()!=schema.as_ref(){
                    return Err("Arrow batch schema or budget mismatch".into());
                }
                let b=exact_clock_batch(b)?;
                if b.get_array_memory_size()>budget.max_batch_bytes{return Err("Exact clock transport batch budget exceeded".into());}
                app.append_record_batch(b).map_err(|_|"Arrow append failed")?;
                // Upstream explicitly warns that Drop discards flush errors.
                app.flush().map_err(|_|"Arrow appender flush failed")?;
            }
            app.flush().map_err(|_|"Arrow final flush failed")?;
        }
        if rows!=expected_rows{return Err("Incomplete Arrow snapshot".into());}
        let stored:usize=tx.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0))
            .map_err(|_|"Could not verify imported row count")?;
        if stored!=rows{return Err("Stored Arrow row count mismatch".into());}
        let result=finish(&tx,TypedImportReceipt{table_name:target.into(),row_count:rows,column_count:schema.fields().len()})?;
        tx.commit().map_err(|_|"Could not commit Arrow import")?;
        if publish_version {bump_table_version(target);}
        Ok(result)
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use duckdb::arrow::{array::{ArrayRef,Int64Array,Decimal128Array,TimestampNanosecondArray,StringArray},datatypes::{Field,Schema}};
    use std::sync::Arc;
    fn fixture()->(SchemaRef,RecordBatch){
        let s=Arc::new(Schema::new(vec![Field::new("id",DataType::Int64,false),
            Field::new("amount",DataType::Decimal128(38,4),true),
            Field::new("ts",DataType::Timestamp(TimeUnit::Nanosecond,None),true),
            Field::new("note",DataType::Utf8,true)]));
        let b=RecordBatch::try_new(s.clone(),vec![
            Arc::new(Int64Array::from(vec![9007199254740993i64,2])) as ArrayRef,
            Arc::new(Decimal128Array::from(vec![Some(12345678901234567890123456789012345678i128),None]).with_precision_and_scale(38,4).unwrap()),
            Arc::new(TimestampNanosecondArray::from(vec![Some(123456789),None])),
            Arc::new(StringArray::from(vec![Some(""),None])),
        ]).unwrap();
        (s,b)
    }
    #[test]
    fn exact_arrow_batches_and_empty_snapshot(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let (s,b)=fixture();
        let batches=(0..4).map(|_|Ok(b.clone()));
        let r=db.import_arrow_batches("arrow_exact",s.clone(),8,batches,ArrowImportBudget::default()).unwrap();
        assert_eq!(r.row_count,8);
        let got=db.query_sql_typed("SELECT * FROM arrow_exact WHERE id=9007199254740993").unwrap();
        assert_eq!(got.row_count,4);
        assert_eq!(got.rows[0],vec![Some("9007199254740993".into()),Some("1234567890123456789012345678901234.5678".into()),Some("123456789".into()),Some("".into())]);
        assert_eq!(db.import_arrow_batches("arrow_empty",s,0,std::iter::empty(),ArrowImportBudget::default()).unwrap().row_count,0);
    }
    #[test]
    fn late_source_failure_and_incomplete_snapshot_rollback(){
        let db=DuckDbStore::new_in_memory().unwrap();let (s,b)=fixture();
        let target="arrow_rollback";
        let before=super::super::duckdb_store::get_table_version(target);
        assert!(db.import_arrow_batches(target,s.clone(),4,vec![Ok(b.clone()),Err("source failed".into())],ArrowImportBudget::default()).is_err());
        assert!(db.preview_table_typed(target,1).is_err());
        assert_eq!(super::super::duckdb_store::get_table_version(target),before);
        assert!(db.import_arrow_batches(target,s.clone(),4,vec![Ok(b.clone())],ArrowImportBudget::default()).is_err());
        assert!(db.import_arrow_batches(target,s.clone(),2,vec![Ok(b.clone())],ArrowImportBudget{max_batch_rows:1,..Default::default()}).is_err());
        assert!(db.import_arrow_batches(target,s.clone(),2,vec![Ok(b.clone())],ArrowImportBudget::default()).is_ok());
        assert!(db.import_arrow_batches(target,s,2,vec![Ok(b)],ArrowImportBudget::default()).is_err());
    }
    #[test]
    fn payload_validation_is_inside_arrow_transaction(){
        let db=DuckDbStore::new_in_memory().unwrap();let(s,b)=fixture();
        let target="arrow_payload_rollback";
        let result=db.import_arrow_batches_with(target,s.clone(),2,[Ok(b.clone())],ArrowImportBudget::default(),|_,_|Err::<(),String>("injected payload failure".into()));
        assert!(result.is_err());
        assert!(db.preview_table_typed(target,1).is_err());
        let payload=db.import_arrow_batches_with(target,s,2,[Ok(b)],ArrowImportBudget::default(),|conn,receipt|{
            assert_eq!(receipt.row_count,2);
            crate::engine::duckdb_store::build_table_payload_unversioned(conn,target,"fixture")
        }).unwrap();
        assert_eq!(payload.total_rows,2);
    }
    #[test]
    fn multiple_native_vectors_and_batches(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let s=Arc::new(Schema::new(vec![Field::new("id",DataType::Int64,false)]));
        let batches=(0..16).map(|i|{
            let start=i*8192;
            RecordBatch::try_new(s.clone(),vec![Arc::new(Int64Array::from((start..start+8192).map(|v|v as i64).collect::<Vec<_>>()))]).map_err(|e|e.to_string())
        });
        let r=db.import_arrow_batches("arrow_large",s.clone(),131072,batches,ArrowImportBudget::default()).unwrap();
        assert_eq!(r.row_count,131072);
        let got=db.query_sql_typed("SELECT COUNT(*) AS n, SUM(id) AS total FROM arrow_large").unwrap();
        assert_eq!(got.rows[0][0].as_deref(),Some("131072"));
        assert_eq!(got.rows[0][1].as_deref(),Some("8589869056"));
    }
}
