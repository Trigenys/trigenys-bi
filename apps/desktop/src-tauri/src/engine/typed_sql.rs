//! Versioned, positional scalar result contract. Uses the Arrow implementation
//! already shipped by duckdb-rs; never round-trips through f64 or a row map.
use super::DuckDbStore;
use duckdb::arrow::{
    array::{Array, Date32Array, Date64Array, Time32SecondArray, Time32MillisecondArray,
        Time64MicrosecondArray, Time64NanosecondArray, TimestampSecondArray,
        TimestampMillisecondArray, TimestampMicrosecondArray, TimestampNanosecondArray},
    datatypes::{DataType, TimeUnit},
    util::display::{ArrayFormatter, FormatOptions},
};
use serde::{Deserialize, Serialize};

const MAX_ROWS: usize = 100_000;
const MAX_CELL_BYTES: usize = 16 * 1024 * 1024;
const MAX_COLUMNS: usize = 256;
const MAX_CELLS: usize = 1_000_000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TypedSqlColumn {
    pub name: String,
    /// Arrow schema descriptor (diagnostic, tied to the contract version).
    pub arrow_type: String,
    pub encoding: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TypedSqlResult {
    pub version: u8,
    pub columns: Vec<TypedSqlColumn>,
    /// Positional scalar strings; None is SQL NULL, Some("") is empty text.
    pub rows: Vec<Vec<Option<String>>>,
    pub row_count: usize,
}

/// Versioned IPC parameter shape: numbers cross JSON as strings, never f64.
#[derive(Debug,Clone,Deserialize)]
#[serde(tag="kind",content="value",rename_all="snake_case",deny_unknown_fields)]
pub(crate) enum PreviewParameter{Null,Text(String),Integer(String),Boolean(bool)}

pub(crate) fn bind_preview_parameters(params:&[PreviewParameter])->Result<Vec<duckdb::types::Value>,String>{
    use duckdb::types::Value;
    if params.len()>256{return Err("SQL parameter count exceeded".into());}
    let mut bytes=0usize;
    params.iter().map(|p|{
        Ok(match p{
            PreviewParameter::Null=>Value::Null,
            PreviewParameter::Boolean(v)=>Value::Boolean(*v),
            PreviewParameter::Integer(s)=>Value::BigInt(s.parse::<i64>().map_err(|_|"Invalid signed 64-bit SQL parameter")?),
            PreviewParameter::Text(s)=>{
                bytes=bytes.checked_add(s.len()).ok_or("SQL parameter size overflow")?;
                if bytes>1024*1024{return Err("SQL parameter byte budget exceeded".into());}
                Value::Text(s.clone())
            }
        })
    }).collect()
}

fn unit_name(unit: &TimeUnit) -> &'static str {
    match unit {
        TimeUnit::Second => "seconds",
        TimeUnit::Millisecond => "milliseconds",
        TimeUnit::Microsecond => "microseconds",
        TimeUnit::Nanosecond => "nanoseconds",
    }
}

fn encoding(t: &DataType) -> Result<String, String> {
    use DataType::*;
    Ok(match t {
        Null => "null".into(),
        Boolean => "boolean-text".into(),
        Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 | UInt64 => "integer-text".into(),
        Decimal32(..) | Decimal64(..) | Decimal128(..) | Decimal256(..) => "decimal-text".into(),
        Float32 | Float64 => "float-text".into(),
        Utf8 | LargeUtf8 | Utf8View => "utf8".into(),
        Binary | LargeBinary | BinaryView | FixedSizeBinary(_) => "hex".into(),
        Date32 => "epoch-days".into(),
        Date64 => "epoch-milliseconds".into(),
        Timestamp(unit, _) => format!("epoch-{}", unit_name(unit)),
        Time32(unit) | Time64(unit) => format!("midnight-{}", unit_name(unit)),
        _ => return Err(format!("Unsupported typed SQL result type: {t:?}")),
    })
}

fn raw_temporal(array: &dyn Array, row: usize) -> Result<Option<String>, String> {
    macro_rules! read {
        ($ty:ty) => {{
            let a = array.as_any().downcast_ref::<$ty>()
                .ok_or_else(|| format!("Arrow temporal array mismatch: {:?}", array.data_type()))?;
            Some(a.value(row).to_string())
        }};
    }
    use DataType::*;
    use TimeUnit::*;
    Ok(match array.data_type() {
        Date32 => read!(Date32Array),
        Date64 => read!(Date64Array),
        Time32(Second) => read!(Time32SecondArray),
        Time32(Millisecond) => read!(Time32MillisecondArray),
        Time64(Microsecond) => read!(Time64MicrosecondArray),
        Time64(Nanosecond) => read!(Time64NanosecondArray),
        Timestamp(Second, _) => read!(TimestampSecondArray),
        Timestamp(Millisecond, _) => read!(TimestampMillisecondArray),
        Timestamp(Microsecond, _) => read!(TimestampMicrosecondArray),
        Timestamp(Nanosecond, _) => read!(TimestampNanosecondArray),
        Time32(_) | Time64(_) => return Err("Invalid Arrow time unit".into()),
        _ => None,
    })
}

impl DuckDbStore {
    /// Internal trusted-query API. This is NOT a SQL authorization boundary,
    /// a Tauri command, or a replacement for the existing JSON contract.
    /// No partial result is returned on budget or conversion failure.
    pub fn query_sql_typed(&self, sql: &str) -> Result<TypedSqlResult, String> {
        self.query_sql_typed_bounded(sql, MAX_ROWS, MAX_CELL_BYTES)
    }

    fn query_sql_typed_bounded(
        &self, sql: &str, max_rows: usize, max_cell_bytes: usize,
    ) -> Result<TypedSqlResult, String> {
        let conn = self.connection().lock().map_err(|_| "DuckDB lock poisoned".to_string())?;
        execute_typed(&conn, sql, max_rows, max_cell_bytes, &[])
    }

    /// Trusted internal parameter binding, never interpolates values into SQL.
    /// No arbitrary SQL authorization or public IPC implied.
    pub fn query_sql_typed_params(&self,sql:&str,params:&[duckdb::types::Value])->Result<TypedSqlResult,String>{
        if params.len()>256{return Err("Typed SQL parameter count exceeded".into());}
        let conn=self.connection().lock().map_err(|_|"DuckDB lock poisoned".to_string())?;
        execute_typed(&conn,sql,MAX_ROWS,MAX_CELL_BYTES,params)
    }

    /// Preview only an existing base table in the local in-memory catalog.
    /// No user-supplied SQL, views, attached catalogs or dynamic expressions.
    pub fn preview_table_typed(&self, table_name:&str, limit:usize)->Result<TypedSqlResult,String>{
        let conn=self.connection().lock().map_err(|_|"DuckDB lock poisoned".to_string())?;
        let exists: i64=conn.query_row(
            "SELECT count(*) FROM information_schema.tables WHERE table_catalog='memory' AND table_schema='main' AND table_type='BASE TABLE' AND table_name=?",
            [table_name],|r|r.get(0)).map_err(|e|e.to_string())?;
        if exists!=1{return Err("Local base table not found".into());}
        let limit=limit.clamp(1,5000);
        let sql=format!("SELECT * FROM memory.main.{} LIMIT {}",super::duckdb_store::quote_ident(table_name),limit);
        execute_typed(&conn,&sql,limit,MAX_CELL_BYTES,&[])
    }
}

pub(crate) fn execute_typed(conn:&duckdb::Connection,sql:&str,max_rows:usize,max_cell_bytes:usize,params:&[duckdb::types::Value])->Result<TypedSqlResult,String>{
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let stream = stmt.stream_arrow(duckdb::params_from_iter(params.iter())).map_err(|e| e.to_string())?;
        let schema = stream.get_schema();
        if schema.fields().len() > MAX_COLUMNS {
            return Err("Typed SQL column budget exceeded".into());
        }
        let columns = schema.fields().iter().map(|field| {
            Ok(TypedSqlColumn {
                name: field.name().clone(),
                arrow_type: format!("{:?}", field.data_type()),
                encoding: encoding(field.data_type())?,
            })
        }).collect::<Result<Vec<_>, String>>()?;
        let options = FormatOptions::new();
        let mut rows = Vec::new();
        let mut cell_bytes = 0usize;
        for batch in stream {
            let batch = batch.map_err(|e| e.to_string())?;
            if batch.schema().as_ref() != schema.as_ref() {
                return Err("Typed SQL batch schema mismatch".into());
            }
            if batch.num_rows() > max_rows.saturating_sub(rows.len()) {
                return Err("Typed SQL row budget exceeded".into());
            }
            if rows.len().saturating_add(batch.num_rows()).saturating_mul(columns.len()) > MAX_CELLS {
                return Err("Typed SQL cell count budget exceeded".into());
            }
            let formatters = batch.columns().iter()
                .map(|a| ArrayFormatter::try_new(a.as_ref(), &options).map_err(|e| e.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            for index in 0..batch.num_rows() {
                let mut row = Vec::with_capacity(columns.len());
                for (array, formatter) in batch.columns().iter().zip(&formatters) {
                    if matches!(array.data_type(), DataType::Null) || array.is_null(index) {
                        row.push(None);
                        continue;
                    }
                    let value = match raw_temporal(array.as_ref(), index)? {
                        Some(value) => value,
                        None => formatter.value(index).try_to_string().map_err(|e| e.to_string())?,
                    };
                    cell_bytes = cell_bytes.checked_add(value.len())
                        .ok_or_else(|| "Typed SQL cell byte budget overflow".to_string())?;
                    if cell_bytes > max_cell_bytes {
                        return Err("Typed SQL cell byte budget exceeded".into());
                    }
                    row.push(Some(value));
                }
                rows.push(row);
            }
        }
        Ok(TypedSqlResult { version: 1, row_count: rows.len(), columns, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_scalars_and_duplicate_column_names_survive_json_roundtrip() {
        let db = DuckDbStore::new_in_memory().unwrap();
        let result = db.query_sql_typed("SELECT
            9007199254740993::BIGINT AS n,
            '12345678901234567890.1234'::DECIMAL(24,4) AS amount,
            from_hex('00ff41') AS bytes,
            TIMESTAMP_NS '1970-01-01 00:00:00.123456789' AS ts,
            NULL::VARCHAR AS duplicate,
            ''::VARCHAR AS duplicate,
            DATE '1969-12-31' AS day").unwrap();
        assert_eq!(result.row_count, 1);
        assert_eq!(result.rows[0], vec![
            Some("9007199254740993".into()),
            Some("12345678901234567890.1234".into()),
            Some("00ff41".into()),
            Some("123456789".into()),
            None, Some("".into()), Some("-1".into()),
        ]);
        assert_eq!(result.columns[4].name, "duplicate");
        assert_eq!(result.columns[5].name, "duplicate");
        assert_eq!(result.columns[1].encoding, "decimal-text");
        assert_eq!(result.columns[2].encoding, "hex");
        assert_eq!(result.columns[3].encoding, "epoch-nanoseconds");
        assert_eq!(result.columns[6].encoding, "epoch-days");
        let json = serde_json::to_string(&result).unwrap();
        assert_eq!(serde_json::from_str::<TypedSqlResult>(&json).unwrap(), result);
    }

    #[test]
    fn typed_preview_only_reads_local_base_tables(){
        let db=DuckDbStore::new_in_memory().unwrap();
        db.connection().lock().unwrap().execute_batch("CREATE TABLE sample AS SELECT 9007199254740993::BIGINT AS n; CREATE VIEW sample_view AS SELECT * FROM sample;").unwrap();
        let r=db.preview_table_typed("sample",1).unwrap();
        assert_eq!(r.rows,vec![vec![Some("9007199254740993".into())]]);
        assert!(db.preview_table_typed("sample_view",1).is_err());
        assert!(db.preview_table_typed("sample; DROP TABLE sample",1).is_err());
        assert!(db.preview_table_typed("memory.main.sample",1).is_err());
        assert_eq!(db.preview_table_typed("sample",0).unwrap().row_count,1);
    }

    #[test]
    fn typed_parameters_preserve_values_without_sql_interpolation(){
        use duckdb::types::Value;
        let db=DuckDbStore::new_in_memory().unwrap();
        let text="x'); DROP TABLE t; --";
        let result=db.query_sql_typed_params("SELECT CAST(? AS VARCHAR) AS s, CAST(? AS BIGINT) AS n, CAST(? AS VARCHAR) AS missing",
            &[Value::Text(text.into()),Value::BigInt(9007199254740993),Value::Null]).unwrap();
        assert_eq!(result.rows[0],vec![Some(text.into()),Some("9007199254740993".into()),None]);
        assert!(db.query_sql_typed_params("SELECT ?", &[]).is_err());
        assert!(db.query_sql_typed_params("SELECT 1",&vec![Value::Null;257]).is_err());
    }
    #[test]
    fn untyped_null_is_not_empty_text() {
        let db = DuckDbStore::new_in_memory().unwrap();
        let r = db.query_sql_typed("SELECT NULL AS n, COALESCE(NULL,NULL) AS c, NULLIF(NULL,NULL) AS x, '' AS e").unwrap();
        assert_eq!(r.rows[0], vec![None,None,None,Some(String::new())]);
    }

    #[test]
    fn empty_results_preserve_schema_and_budget_fails_closed() {
        let db = DuckDbStore::new_in_memory().unwrap();
        let empty = db.query_sql_typed("SELECT NULL::DECIMAL(18,4) AS d WHERE FALSE").unwrap();
        assert_eq!(empty.row_count, 0);
        assert_eq!(empty.columns[0].encoding, "decimal-text");
        assert!(empty.columns[0].arrow_type.contains("18"));
        assert!(db.query_sql_typed_bounded("SELECT i FROM range(3) t(i)", 2, 100).unwrap_err().contains("row budget"));
        assert!(db.query_sql_typed_bounded("SELECT 'abc'", 10, 2).unwrap_err().contains("byte budget"));
        assert!(db.query_sql_typed("SELECT [1,2]").unwrap_err().contains("Unsupported"));
        assert!(db.query_sql_typed("SELECT * FROM nonexistent").is_err());
    }
}
