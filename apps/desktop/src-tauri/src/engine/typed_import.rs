//! Bounded, create-only import of versioned positional SQL results.
//! Reuse duckdb-rs native Decimal and parameter binding, not JSON row maps.
use super::{DuckDbStore,TypedSqlColumn,TypedSqlResult};
use super::duckdb_store::{quote_ident,bump_table_version};
use duckdb::{params_from_iter,types::{Decimal,Value,TimeUnit}};
use serde::{Serialize,Deserialize};
use std::collections::HashSet;

#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct TypedImportReceipt{
    pub table_name:String,
    pub row_count:usize,
    pub column_count:usize,
}
#[derive(Clone,Copy)]
enum Kind{
    Bool,I8,I16,I32,I64,U8,U16,U32,U64,F32,F64,
    Decimal(u8,u8),Text,Blob,Date,TimestampMicro,TimestampNano,
}
impl Kind{
    fn from_column(c:&TypedSqlColumn)->Result<Self,String>{
        use Kind::*;
        let k=match(c.arrow_type.as_str(),c.encoding.as_str()){
            ("Boolean","boolean-text")=>Bool,
            ("Int8","integer-text")=>I8,("Int16","integer-text")=>I16,
            ("Int32","integer-text")=>I32,("Int64","integer-text")=>I64,
            ("UInt8","integer-text")=>U8,("UInt16","integer-text")=>U16,
            ("UInt32","integer-text")=>U32,("UInt64","integer-text")=>U64,
            ("Float32","float-text")=>F32,("Float64","float-text")=>F64,
            ("Utf8"|"LargeUtf8"|"Utf8View","utf8")=>Text,
            ("Binary"|"LargeBinary"|"BinaryView","hex")=>Blob,
            ("Date32","epoch-days")=>Date,
            ("Timestamp(Microsecond, None)","epoch-microseconds")=>TimestampMicro,
            ("Timestamp(Nanosecond, None)","epoch-nanoseconds")=>TimestampNano,
            (t,"decimal-text")=>{
                let pair=["Decimal32(","Decimal64(","Decimal128(","Decimal256("].iter()
                    .find_map(|p|t.strip_prefix(*p)).and_then(|s|s.strip_suffix(')'))
                    .and_then(|s|s.split_once(',')).ok_or("Unsupported decimal descriptor")?;
                let p=pair.0.trim().parse::<u8>().map_err(|_|"Invalid precision")?;
                let s=pair.1.trim().parse::<u8>().map_err(|_|"Invalid scale")?;
                duckdb::types::Decimal::new(p,s,0).map_err(|_|"Invalid decimal schema")?;
                Decimal(p,s)
            },
            _=>return Err("Unsupported typed import column".into())
        };
        Ok(k)
    }
    fn sql(self)->String{
        use Kind::*;
        match self{
            Bool=>"BOOLEAN",I8=>"TINYINT",I16=>"SMALLINT",I32=>"INTEGER",I64=>"BIGINT",
            U8=>"UTINYINT",U16=>"USMALLINT",U32=>"UINTEGER",U64=>"UBIGINT",
            F32=>"FLOAT",F64=>"DOUBLE",Text=>"VARCHAR",Blob=>"BLOB",Date=>"DATE",
            TimestampMicro=>"TIMESTAMP",TimestampNano=>"TIMESTAMP_NS",
            Decimal(p,s)=>return format!("DECIMAL({p},{s})"),
        }.into()
    }
    fn parameter(self)->&'static str{
        // duckdb-rs binds timestamps in microseconds. Preserve ns via native
        // make_timestamp_ns(BIGINT) rather than the lossy timestamp binder.
        if matches!(self,Kind::TimestampNano){"make_timestamp_ns(?)"}else{"?"}
    }
    fn value(self,cell:Option<&str>)->Result<Value,String>{
        use Kind::*;
        let Some(s)=cell else{return Ok(Value::Null);};
        macro_rules! number{($t:ty,$v:ident)=>{Value::$v(s.parse::<$t>().map_err(|_|"Invalid typed numeric value")?)};}
        Ok(match self{
            Bool=>match s{"true"=>Value::Boolean(true),"false"=>Value::Boolean(false),_=>return Err("Invalid boolean".into())},
            I8=>number!(i8,TinyInt),I16=>number!(i16,SmallInt),I32=>number!(i32,Int),I64=>number!(i64,BigInt),
            U8=>number!(u8,UTinyInt),U16=>number!(u16,USmallInt),U32=>number!(u32,UInt),U64=>number!(u64,UBigInt),
            F32=>{let v=s.parse::<f32>().map_err(|_|"Invalid float")?;if !v.is_finite(){return Err("Nonfinite float".into());}Value::Float(v)},
            F64=>{let v=s.parse::<f64>().map_err(|_|"Invalid float")?;if !v.is_finite(){return Err("Nonfinite float".into());}Value::Double(v)},
            Decimal(p,scale)=>Value::Decimal(parse_decimal(s,p,scale)?),
            Text=>Value::Text(s.to_owned()),
            Blob=>{
                if s.len()%2!=0||!s.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid hex".into());}
                Value::Blob((0..s.len()).step_by(2).map(|i|u8::from_str_radix(&s[i..i+2],16).map_err(|_|"Invalid hex")).collect::<Result<Vec<_>,_>>()?)
            },
            Date=>number!(i32,Date32),
            TimestampMicro=>Value::Timestamp(TimeUnit::Microsecond,s.parse::<i64>().map_err(|_|"Invalid timestamp")?),
            TimestampNano=>number!(i64,BigInt),
        })
    }
}
fn parse_decimal(s:&str,p:u8,scale:u8)->Result<Decimal,String>{
    let (neg,s)=match s.strip_prefix('-'){Some(v)=>(true,v),None=>(false,s)};
    let (whole,frac)=s.split_once('.').unwrap_or((s,""));
    if whole.is_empty()||!whole.bytes().all(|b|b.is_ascii_digit())||!frac.bytes().all(|b|b.is_ascii_digit())
        ||frac.len()>usize::from(scale)||s.ends_with('.') {return Err("Invalid exact decimal".into());}
    let mut digits=whole.trim_start_matches('0').to_owned();
    digits.push_str(frac);
    digits.extend(std::iter::repeat('0').take(usize::from(scale)-frac.len()));
    let significant=digits.trim_start_matches('0');
    if significant.len()>usize::from(p){return Err("Decimal precision exceeded".into());}
    let magnitude=if significant.is_empty(){0}else{significant.parse::<i128>().map_err(|_|"Decimal overflow")?};
    Decimal::new(p,scale,if neg{-magnitude}else{magnitude}).map_err(|_|"Invalid exact decimal".into())
}
fn valid_name(s:&str)->bool{
    !s.trim().is_empty()&&s.len()<=512&&!s.chars().any(char::is_control)
}
impl DuckDbStore{
    /// Create a new table in the local catalog. No implicit replace, no
    /// arbitrary SQL, no partial write, and no legacy numeric JSON payload.
    /// Caller must provide a complete, authorized result, not a truncated preview.
    pub fn import_typed_result(&self,target:&str,result:&TypedSqlResult)->Result<TypedImportReceipt,String>{
        if !valid_name(target)||result.version!=1||result.row_count!=result.rows.len()
            ||result.row_count>100_000||result.columns.is_empty()||result.columns.len()>256
            ||result.row_count.saturating_mul(result.columns.len())>1_000_000{
            return Err("Invalid typed import shape or budget".into());
        }
        let mut names=HashSet::new();
        let mut kinds=Vec::new();
        let mut defs=Vec::new();
        for c in &result.columns{
            if !valid_name(&c.name)||!names.insert(c.name.to_ascii_lowercase()){
                return Err("Invalid or duplicate destination column".into());
            }
            let k=Kind::from_column(c)?;
            defs.push(format!("{} {}",quote_ident(&c.name),k.sql()));
            kinds.push(k);
        }
        let mut bytes=0usize;
        for row in &result.rows{
            if row.len()!=kinds.len(){return Err("Typed import row width mismatch".into());}
            for cell in row.iter().flatten(){
                bytes=bytes.checked_add(cell.len()).ok_or("Import byte overflow")?;
                if bytes>16*1024*1024{return Err("Import byte budget exceeded".into());}
            }
        }
        let mut conn=self.connection().lock().map_err(|_|"DuckDB lock poisoned")?;
        let tx=conn.transaction().map_err(|_|"Could not begin import transaction")?;
        let table=format!("memory.main.{}",quote_ident(target));
        tx.execute(&format!("CREATE TABLE {table} ({})",defs.join(", ")),[])
            .map_err(|_|"Destination table already exists or could not be created")?;
        {
            let placeholders=kinds.iter().map(|k|k.parameter()).collect::<Vec<_>>().join(", ");
            let mut stmt=tx.prepare(&format!("INSERT INTO {table} VALUES ({placeholders})"))
                .map_err(|_|"Could not prepare typed import")?;
            for row in &result.rows{
                let values=kinds.iter().zip(row).map(|(k,c)|k.value(c.as_deref())).collect::<Result<Vec<_>,_>>()?;
                stmt.execute(params_from_iter(values.iter())).map_err(|_|"Typed row insertion failed")?;
            }
        }
        tx.commit().map_err(|_|"Could not commit typed import")?;
        bump_table_version(target);
        Ok(TypedImportReceipt{table_name:target.into(),row_count:result.row_count,column_count:kinds.len()})
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_roundtrip_financial_temporal_null_and_binary(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let source=db.query_sql_typed("SELECT 9007199254740993::BIGINT AS n, '1234567890123456789012345678901234.5678'::DECIMAL(38,4) AS amount, DATE '1969-12-31' AS day, TIMESTAMP_NS '1970-01-01 00:00:00.123456789' AS ts, from_hex('00ff41') AS blob, NULL::VARCHAR AS missing, ''::VARCHAR AS empty_text").unwrap();
        let receipt=db.import_typed_result("exact import",&source).unwrap();
        assert_eq!(receipt.row_count,1);
        let got=db.preview_table_typed("exact import",1).unwrap();
        assert_eq!(got,source);
        assert!(db.import_typed_result("exact import",&source).is_err());
        assert_eq!(db.preview_table_typed("exact import",1).unwrap(),source);
    }
    #[test]
    fn invalid_second_row_rolls_back_table_and_does_not_bump_version(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let mut r=db.query_sql_typed("SELECT 1::DECIMAL(4,2) AS x UNION ALL SELECT 2::DECIMAL(4,2)").unwrap();
        r.rows[1][0]=Some("2.001".into());
        let target="typed_rollback_59b";
        let before=super::super::duckdb_store::get_table_version(target);
        assert!(db.import_typed_result(target,&r).is_err());
        assert!(db.preview_table_typed(target,1).is_err());
        assert_eq!(super::super::duckdb_store::get_table_version(target),before);
        r.rows[1][0]=Some("2.00".into());
        assert_eq!(db.import_typed_result(target,&r).unwrap().row_count,2);
    }
    #[test]
    fn empty_schema_preserved_and_duplicate_or_unsupported_rejected(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let r=db.query_sql_typed("SELECT 1::BIGINT AS x WHERE false").unwrap();
        assert_eq!(db.import_typed_result("empty_typed",&r).unwrap().row_count,0);
        assert_eq!(db.preview_table_typed("empty_typed",1).unwrap(),r);
        let duplicate=db.query_sql_typed("SELECT 1 AS x, 2 AS X").unwrap();
        assert!(db.import_typed_result("dup",&duplicate).is_err());
        let mut wrong=r;wrong.columns[0].arrow_type="Int64); DROP TABLE empty_typed; --".into();
        assert!(db.import_typed_result("bad",&wrong).is_err());
        assert!(db.preview_table_typed("empty_typed",1).is_ok());
    }
}
