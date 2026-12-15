//! One export implementation for CLI and desktop; native COPY for bulk
//! formats, the existing Arrow formatter and rust_xlsxwriter for Excel.
use crate::engine::{DuckDbStore,duckdb_store::quote_ident};
use duckdb::arrow::{array::Array,datatypes::DataType,util::display::{ArrayFormatter,FormatOptions}};
use serde::{Deserialize,Serialize};
use std::path::Path;
use clap::ValueEnum;

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize,Deserialize,ValueEnum)]
#[serde(rename_all="lowercase")]
pub enum NativeTableExportFormat{Csv,Json,Parquet,Xlsx}
impl NativeTableExportFormat{
    fn extension(self)->&'static str{match self{Self::Csv=>"csv",Self::Json=>"json",Self::Parquet=>"parquet",Self::Xlsx=>"xlsx"}}
    fn copy_options(self)->Option<&'static str>{match self{Self::Csv=>Some("FORMAT CSV, HEADER"),Self::Json=>Some("FORMAT JSON, ARRAY true"),Self::Parquet=>Some("FORMAT PARQUET"),Self::Xlsx=>None}}
}
fn sql_string(s:&str)->String{format!("'{}'",s.replace('\'',"''"))}

/// Export an existing local base table only; the destination must be a new
/// file. Stage in its parent directory and publish only after success.
pub fn export_native_table(db:&DuckDbStore,table_name:&str,format:NativeTableExportFormat,output:&Path)->Result<usize,String>{
    if output.extension().and_then(|v|v.to_str()).map(|s|s.to_ascii_lowercase()).as_deref()!=Some(format.extension()){
        return Err("File extension does not match export format".into());
    }
    let filename=output.file_name().ok_or("Missing destination filename")?;
    let parent=output.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let parent=parent.canonicalize().map_err(|_|"Destination directory does not exist")?;
    let dest=parent.join(filename);
    if dest.symlink_metadata().is_ok(){return Err("Destination already exists; choose a new file".into());}
    let conn=db.connection().lock().map_err(|_|"DuckDB lock poisoned")?;
    let exists:i64=conn.query_row("SELECT count(*) FROM information_schema.tables WHERE table_catalog='memory' AND table_schema='main' AND table_type='BASE TABLE' AND table_name=?",[table_name],|r|r.get(0)).map_err(|e|e.to_string())?;
    if exists!=1{return Err("Local base table not found".into());}
    let table=format!("memory.main.{}",quote_ident(table_name));
    let count:i64=conn.query_row(&format!("SELECT count(*) FROM {table}"),[],|r|r.get(0)).map_err(|e|e.to_string())?;
    let count=usize::try_from(count).map_err(|_|"Invalid row count")?;
    let staged=tempfile::Builder::new().prefix(".trigenys-export-").suffix(&format!(".{}",format.extension())).tempfile_in(&parent).map_err(|_|"Could not create temporary export")?.into_temp_path();
    if let Some(options)=format.copy_options(){
        let path=staged.to_str().ok_or("Non-UTF8 export path")?;
        let sql=format!("COPY (SELECT * FROM {table}) TO {} ({options})",sql_string(path));
        let written:i64=conn.query_row(&sql,[],|r|r.get(0)).map_err(|e|e.to_string())?;
        if usize::try_from(written).ok()!=Some(count){return Err("Export row count mismatch".into());}
    }else{
        export_xlsx(&conn,&table,count,&staged)?;
    }
    // Never silently overwrite existing output; the temporary file is cleaned
    // up on any failure, including a concurrent destination creation.
    staged.persist_noclobber(&dest).map_err(|_|"Could not publish export; destination may exist")?;
    Ok(count)
}

fn export_xlsx(conn:&duckdb::Connection,table:&str,count:usize,output:&Path)->Result<(),String>{
    use rust_xlsxwriter::{Workbook,Format};
    const MAX_ROWS:usize=1_048_575;
    const MAX_CELLS:usize=1_000_000;
    const MAX_BYTES:usize=64*1024*1024;
    if count>MAX_ROWS{return Err("Excel row limit exceeded; use Parquet".into());}
    let mut stmt=conn.prepare(&format!("SELECT * FROM {table}")).map_err(|e|e.to_string())?;
    let stream=stmt.stream_arrow([]).map_err(|e|e.to_string())?;
    let schema=stream.get_schema();
    if schema.fields().len()>256||count.saturating_mul(schema.fields().len())>MAX_CELLS{return Err("Excel cell budget exceeded; use Parquet".into());}
    let mut workbook=Workbook::new();
    let sheet=workbook.add_worksheet();
    let header=Format::new().set_bold();
    for (i,f) in schema.fields().iter().enumerate(){sheet.write_string_with_format(0,i as u16,f.name(),&header).map_err(|e|e.to_string())?;}
    let options=FormatOptions::new();
    let mut row=0usize;let mut bytes=0usize;
    for batch in stream{
        let batch=batch.map_err(|e|e.to_string())?;
        if batch.schema().as_ref()!=schema.as_ref()||batch.num_rows()>count.saturating_sub(row){return Err("Excel source schema or count changed".into());}
        let formatters=batch.columns().iter().map(|a|ArrayFormatter::try_new(a.as_ref(),&options).map_err(|e|e.to_string())).collect::<Result<Vec<_>,_>>()?;
        for i in 0..batch.num_rows(){
            row+=1;
            for (j,(a,f)) in batch.columns().iter().zip(&formatters).enumerate(){
                if matches!(a.data_type(),DataType::Null)||a.is_null(i){continue;}
                let s=f.value(i).try_to_string().map_err(|e|e.to_string())?;
                bytes=bytes.checked_add(s.len()).ok_or("Excel byte overflow")?;
                if bytes>MAX_BYTES{return Err("Excel byte budget exceeded; use Parquet".into());}
                // Excel numeric cells round long decimals and IDs; explicit
                // string cells preserve exact text and do not execute formulas.
                sheet.write_string(row as u32,j as u16,&s).map_err(|e|e.to_string())?;
            }
        }
    }
    if row!=count{return Err("Excel export row count mismatch".into());}
    workbook.save(output).map_err(|e|e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn full_native_formats_preserve_exact_values_and_exceed_preview_limit(){
        let db=DuckDbStore::new_in_memory().unwrap();
        db.connection().lock().unwrap().execute_batch("CREATE TABLE fact AS SELECT i::BIGINT AS id, '1234567890123456789012345678901234.5678'::DECIMAL(38,4) AS amount FROM range(6001) r(i)").unwrap();
        let dir=tempfile::tempdir().unwrap();
        for f in [NativeTableExportFormat::Csv,NativeTableExportFormat::Json,NativeTableExportFormat::Parquet]{
            let path=dir.path().join(format!("fact.{}",f.extension()));
            assert_eq!(export_native_table(&db,"fact",f,&path).unwrap(),6001);
            if f!=NativeTableExportFormat::Parquet{
                let s=std::fs::read_to_string(&path).unwrap();
                assert!(s.contains("1234567890123456789012345678901234.5678"));
            }else{
                let result=db.query_sql_typed(&format!("SELECT count(*) AS n, min(amount) AS amount FROM read_parquet({})",sql_string(path.to_str().unwrap()))).unwrap();
                assert_eq!(result.rows[0],vec![Some("6001".into()),Some("1234567890123456789012345678901234.5678".into())]);
            }
            assert!(export_native_table(&db,"fact",f,&path).is_err());
        }
    }
    #[test]
    fn xlsx_exact_text_and_formula_literal(){
        use calamine::{open_workbook_auto,Reader,Data};
        let db=DuckDbStore::new_in_memory().unwrap();
        db.connection().lock().unwrap().execute_batch("CREATE TABLE fact AS SELECT 9007199254740993::BIGINT AS id, '1234567890123456789012345678901234.5678'::DECIMAL(38,4) AS amount, '=1+2'::VARCHAR AS note").unwrap();
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("exact.xlsx");
        assert_eq!(export_native_table(&db,"fact",NativeTableExportFormat::Xlsx,&path).unwrap(),1);
        let mut workbook=open_workbook_auto(&path).unwrap();
        let range=workbook.worksheet_range_at(0).unwrap().unwrap();
        assert_eq!(range.get((1,0)),Some(&Data::String("9007199254740993".into())));
        assert_eq!(range.get((1,1)),Some(&Data::String("1234567890123456789012345678901234.5678".into())));
        assert_eq!(range.get((1,2)),Some(&Data::String("=1+2".into())));
    }
    #[test]
    fn refuses_views_injection_and_wrong_extension_without_creating_file(){
        let db=DuckDbStore::new_in_memory().unwrap();
        db.connection().lock().unwrap().execute_batch("CREATE TABLE fact AS SELECT 1 AS n; CREATE VIEW v AS SELECT * FROM fact").unwrap();
        let dir=tempfile::tempdir().unwrap();let path=dir.path().join("out.csv");
        for name in ["v","fact; DROP TABLE fact","missing"]{assert!(export_native_table(&db,name,NativeTableExportFormat::Csv,&path).is_err());assert!(!path.exists());}
        assert!(export_native_table(&db,"fact",NativeTableExportFormat::Parquet,&path).is_err());
        assert_eq!(export_native_table(&db,"fact",NativeTableExportFormat::Csv,&path).unwrap(),1);
    }
}
