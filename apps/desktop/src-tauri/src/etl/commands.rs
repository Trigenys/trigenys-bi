//! The five Tauri commands of the v0.9 ETL contract plus their testable
//! implementations (which only need a `DuckDbStore`).

use super::m_from::{query_from_m, FromMResult};
use super::m_to::query_to_m;
use super::model::{EtlQuery, EtlSource};
use super::raw::{load_raw, visible_columns, EtlColumn, RawLoadResult};
use super::sql::{clean_err, compile, quote_ident, Compiled, ROW_IDX};
use crate::engine::duckdb_store::{build_table_payload_unversioned, bump_table_version, execute_select_query, DuckDbStore, ImportedTablePayload};
use crate::AppState;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use std::path::{Path, PathBuf};
use tauri::State;

pub const DEFAULT_PREVIEW_LIMIT: usize = 1000;
pub const MAX_PREVIEW_LIMIT: usize = 100_000;

/// Best compiled prefix found so far while searching for the step that
/// first fails at runtime: the compiled chain plus its preview rows/count.
type LastOkPrefix = Option<(Compiled, (Vec<Map<String, JsonValue>>, usize))>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FailedStep {
    pub index: usize,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub columns: Vec<EtlColumn>,
    pub rows: Vec<Map<String, JsonValue>>,
    pub row_count: usize,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_step: Option<FailedStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FromMResponse {
    pub query: EtlQuery,
    pub warnings: Vec<String>,
}

fn lock(db: &DuckDbStore) -> Result<std::sync::MutexGuard<'_, duckdb::Connection>, String> {
    db.connection().lock().map_err(|_| "Lock DuckDB corrompido".to_string())
}

pub fn etl_load_raw_impl(
    db: &DuckDbStore,
    query: &str,
    source: &EtlSource,
    pbip_root: Option<&Path>,
) -> Result<RawLoadResult, String> {
    let conn = lock(db)?;
    load_raw(&conn, query, source, pbip_root)
}

fn select_visible(c: &Compiled) -> String {
    let cols: Vec<String> = c.chain.visible().iter().map(|c| quote_ident(&c.name)).collect();
    if cols.is_empty() {
        // DuckDB cannot select zero columns; the caller treats this as "no columns".
        "1 AS \"__none\"".into()
    } else {
        cols.join(", ")
    }
}

/// Preview select list: like [`select_visible`], but datetimes are shown as
/// `YYYY-MM-DD HH:MM:SS` text instead of raw microseconds.
fn preview_list(c: &Compiled) -> String {
    let cols: Vec<String> = c
        .chain
        .visible()
        .iter()
        .map(|col| {
            let q = quote_ident(&col.name);
            if super::sql::cat_of(&col.ty) == super::sql::Cat::Timestamp {
                format!("strftime({q}, '%Y-%m-%d %H:%M:%S') AS {q}", q = q)
            } else {
                q
            }
        })
        .collect();
    if cols.is_empty() {
        select_visible(c)
    } else {
        cols.join(", ")
    }
}

fn run_preview(conn: &duckdb::Connection, c: &Compiled, limit: usize) -> Result<(Vec<Map<String, JsonValue>>, usize), String> {
    let rows_sql = c.chain.select(&preview_list(c), &format!("ORDER BY {} LIMIT {}", quote_ident(ROW_IDX), limit));
    let mut res = execute_select_query(conn, &rows_sql).map_err(|e| clean_err(&e))?;
    if c.chain.visible().is_empty() {
        for r in &mut res.rows {
            r.clear();
        }
    }
    let count: i64 = conn
        .query_row(&c.chain.select("count(*)", ""), [], |r| r.get(0))
        .map_err(|e| clean_err(&e.to_string()))?;
    Ok((res.rows, count.max(0) as usize))
}

/// `uptoStep`: inclusive step index (negative = only the source). On a
/// failing step the data of the previous step is returned with `failedStep`.
pub fn etl_preview_impl(
    db: &DuckDbStore,
    query: &EtlQuery,
    upto_step: Option<i64>,
    limit: Option<usize>,
) -> Result<PreviewResult, String> {
    let conn = lock(db)?;
    ensure_raw(&conn, query)?;
    let limit = limit.unwrap_or(DEFAULT_PREVIEW_LIMIT).clamp(1, MAX_PREVIEW_LIMIT);
    let upto: Option<usize> = match upto_step {
        Some(u) if u < 0 => None,
        Some(u) => Some(u as usize),
        None => None,
    };
    let mut q = query.clone();
    if matches!(upto_step, Some(u) if u < 0) {
        q.steps.clear();
    }
    let mut compiled = compile(&conn, &q, upto)?;
    let mut failed = compiled.failed.clone();
    let mut data = run_preview(&conn, &compiled, limit);
    // Runtime failure (compiles, but execution errors): find the first prefix that fails.
    if data.is_err() && compiled.applied > 0 {
        let mut last_ok: LastOkPrefix = None;
        for k in 0..compiled.applied {
            let c = compile(&conn, &q, Some(k)).map(|mut c| {
                c.applied = c.applied.min(k + 1);
                c
            })?;
            match run_preview(&conn, &c, limit) {
                Ok(d) => last_ok = Some((c, d)),
                Err(e) => {
                    let name = q.steps.get(k).map(|s| s.name.clone()).unwrap_or_default();
                    failed = Some((k, format!("Etapa '{}': {}", name, e)));
                    break;
                }
            }
        }
        match last_ok {
            Some((c, d)) => {
                compiled = c;
                data = Ok(d);
            }
            None => {
                let mut src_only = q.clone();
                src_only.steps.clear();
                compiled = compile(&conn, &src_only, None)?;
                data = run_preview(&conn, &compiled, limit);
            }
        }
    }
    let (rows, row_count) = data?;
    Ok(PreviewResult {
        columns: visible_columns(&compiled.chain.schema),
        rows,
        row_count,
        warnings: compiled.warnings.clone(),
        failed_step: failed.map(|(index, message)| FailedStep { index, message }),
    })
}

/// Loads `raw__<query>` on demand if it was never loaded (best effort, no pbipRoot).
fn ensure_raw(conn: &duckdb::Connection, q: &EtlQuery) -> Result<(), String> {
    let raw = super::sql::raw_table_name(&q.name);
    if super::sql::describe(conn, &format!("SELECT * FROM {}", quote_ident(&raw))).is_ok() {
        return Ok(());
    }
    load_raw(conn, &q.name, &q.source, None).map(|_| ())
}

/// Materializes the full query into `target_table` (CREATE OR REPLACE).
/// Returns `Ok(None)` when the result has no columns (e.g. a measures host table).
pub fn etl_apply_inner(db: &DuckDbStore, query: &EtlQuery, target_table: &str) -> Result<Option<ImportedTablePayload>, String> {
    etl_apply_with_policy(db, query, target_table, true)
}

/// Refresh of an existing source must not drop its last valid table when
/// a transformed script yields no visible columns.
pub(crate) fn etl_apply_refresh_impl(db: &DuckDbStore, query: &EtlQuery, target_table: &str) -> Result<ImportedTablePayload, String> {
    etl_apply_with_policy(db, query, target_table, false)?
        .ok_or_else(|| "Power Query refresh produced no columns".into())
}

fn etl_apply_with_policy(db: &DuckDbStore, query: &EtlQuery, target_table: &str, allow_empty: bool) -> Result<Option<ImportedTablePayload>, String> {
    // Ler a própria tabela de destino tornaria a consulta cumulativa: cada
    // "Fechar e Aplicar" partiria do resultado anterior.
    if query.referenced_queries().iter().any(|r| r.eq_ignore_ascii_case(target_table)) {
        return Err(format!(
            "A consulta '{}' lê a própria tabela de destino '{}'; use a fonte original ou um snapshot.",
            query.name, target_table
        ));
    }
    let mut conn = lock(db)?;
    ensure_raw(&conn, query)?;
    let compiled = compile(&conn, query, None)?;
    if let Some((i, msg)) = &compiled.failed {
        return Err(format!("Consulta '{}', etapa {}: {}", query.name, i + 1, msg));
    }
    super::sql::check_user_name(target_table).map_err(|e| format!("tabela de destino inválida: {}", e))?;
    if compiled.chain.visible().is_empty() {
        if !allow_empty { return Err("Power Query refresh produced no columns".into()); }
        conn.execute_batch(&format!("DROP TABLE IF EXISTS {}", quote_ident(target_table)))
            .map_err(|e| e.to_string())?;
        return Ok(None);
    }
    let body = compiled
        .chain
        .select(&select_visible(&compiled), &format!("ORDER BY {}", quote_ident(ROW_IDX)));
    let mut payload = replace_target_atomically(&mut conn,target_table,&body, |tx| {
        build_table_payload_unversioned(tx,target_table,&query.name)
    }).map_err(|e|format!("Erro ao aplicar a consulta '{}': {}",query.name,e))?;
    bump_table_version(target_table);
    payload.table_name = target_table.to_string();
    payload.original_name = query.name.clone();
    payload.source_path = query.source.path.clone();
    payload.sheet_name = query.source.sheet.clone();
    Ok(Some(payload))
}

/// Keep replacement and payload validation in one native transaction.
/// DuckDB rolls back on drop, including on early error or unwinding.
fn replace_target_atomically<T>(conn:&mut duckdb::Connection,target:&str,body:&str,
    validate:impl FnOnce(&duckdb::Connection)->Result<T,String>) -> Result<T,String> {
    let tx=conn.transaction().map_err(|e|clean_err(&e.to_string()))?;
    tx.execute_batch(&format!("CREATE OR REPLACE TABLE {} AS {}",quote_ident(target),body))
        .map_err(|e|clean_err(&e.to_string()))?;
    let value=validate(&tx)?;
    tx.commit().map_err(|e|clean_err(&e.to_string()))?;
    Ok(value)
}

#[cfg(test)]
mod atomic_target_tests {
    use super::*;
    #[test]
    fn target_replacement_rolls_back_after_payload_failure() {
        let db=DuckDbStore::new_in_memory().unwrap();
        let mut conn=lock(&db).unwrap();
        conn.execute_batch("CREATE TABLE model_fact AS SELECT 10 AS amount").unwrap();
        let read=|c:&duckdb::Connection|c.query_row("SELECT amount FROM model_fact",[],|row|row.get::<_,i64>(0)).unwrap();
        let result=replace_target_atomically(&mut conn,"model_fact","SELECT 999 AS amount",|tx|{
            assert_eq!(read(tx),999);
            Err::<(),String>("injected payload validation failure".into())
        });
        assert!(result.is_err());
        assert_eq!(read(&conn),10);
        let result=replace_target_atomically(&mut conn,"model_fact","SELECT 42 AS amount",|tx|Ok(read(tx))).unwrap();
        assert_eq!(result,42);
        assert_eq!(read(&conn),42);
    }
}

/// Refresh a bounded group of native ETL queries, including raw staging and
/// destination replacement. The caller must supply only explicitly approved
/// local source queries. No partial cache version is published.
pub fn etl_refresh_batch_impl(db:&DuckDbStore, queries:&[EtlQuery], pbip_root:Option<&Path>)->Result<Vec<ImportedTablePayload>,String>{
    etl_refresh_batch_controlled(db,queries,pbip_root,None,None,None)
}

/// Import-only policy: dependencies outside the batch must have been
/// materialized during this import; a zero-column measure host has no
/// physical result and must never satisfy a dependent query.
pub(crate) fn etl_import_batch_impl(db:&DuckDbStore,queries:&[EtlQuery],pbip_root:&Path,fresh:&std::collections::HashSet<String>)->Result<Vec<ImportedTablePayload>,String>{
    etl_refresh_batch_controlled(db,queries,Some(pbip_root),None,None,Some(fresh))
}

// 0 idle, 1 running, 2 cancel requested, 3 commit has started.
use std::sync::atomic::{AtomicU8,Ordering};
struct BatchPhase<'a>(&'a AtomicU8);
impl<'a> BatchPhase<'a>{
    fn acquire(phase:&'a AtomicU8)->Result<Self,String>{
        phase.compare_exchange(0,1,Ordering::SeqCst,Ordering::SeqCst).map_err(|_|"ETL transaction already running".to_string())?;
        Ok(Self(phase))
    }
}
impl Drop for BatchPhase<'_>{fn drop(&mut self){self.0.store(0,Ordering::SeqCst);}}
fn check_cancel(phase:Option<&AtomicU8>)->Result<(),String>{
    if phase.is_some_and(|p|p.load(Ordering::SeqCst)==2){Err("ETL transaction cancelled; previous data retained".into())}else{Ok(())}
}
fn begin_commit(phase:Option<&AtomicU8>)->Result<(),String>{
    if let Some(p)=phase {p.compare_exchange(1,3,Ordering::SeqCst,Ordering::SeqCst).map_err(|_|"ETL transaction cancelled before commit".to_string())?;}
    Ok(())
}
type InterruptSlot=std::sync::Mutex<Option<std::sync::Arc<duckdb::InterruptHandle>>>;
struct RegisteredInterrupt<'a>(&'a InterruptSlot);
impl<'a> RegisteredInterrupt<'a>{
    fn register(slot:&'a InterruptSlot,handle:std::sync::Arc<duckdb::InterruptHandle>)->Result<Self,String>{
        *slot.lock().map_err(|_|"ETL interrupt lock failed")?=Some(handle);
        Ok(Self(slot))
    }
}
impl Drop for RegisteredInterrupt<'_>{
    fn drop(&mut self){if let Ok(mut slot)=self.0.lock(){*slot=None;}}
}
fn etl_refresh_batch_controlled(db:&DuckDbStore,queries:&[EtlQuery],pbip_root:Option<&Path>,phase:Option<&AtomicU8>,interrupt:Option<&InterruptSlot>,fresh:Option<&std::collections::HashSet<String>>)->Result<Vec<ImportedTablePayload>,String>{
    use super::model::{SourceKind,StepKind};
    use std::collections::{HashMap,HashSet};
    if queries.is_empty() || queries.len()>256 { return Err("Invalid ETL batch size (1..256)".into()); }
    let mut names=HashMap::new();
    for (i,q) in queries.iter().enumerate(){
        let key=q.name.to_ascii_lowercase();
        super::sql::check_user_name(&key)?;
        if key.starts_with("raw__") || key.starts_with("__etl_") || names.insert(key,i).is_some(){
            return Err("Duplicate or reserved ETL batch target".into());
        }
        if matches!(q.source.kind,SourceKind::Db|SourceKind::OpaqueM) || q.steps.iter().any(|s|matches!(s.kind,StepKind::OpaqueM{..})){
            return Err(format!("Unsupported transactional source or step in '{}'",q.name));
        }
    }
    if let Some(fresh)=fresh {
        for q in queries {
            for dep in q.referenced_queries(){
                let key=dep.to_ascii_lowercase();
                if !names.contains_key(&key)&&!fresh.contains(&key){
                    return Err(format!("Missing fresh import dependency '{dep}'"));
                }
            }
        }
    }
    let mut ordered=Vec::with_capacity(queries.len());
    let mut done=HashSet::new();
    while ordered.len()<queries.len(){
        let before=ordered.len();
        for (i,q) in queries.iter().enumerate(){
            if done.contains(&i){continue;}
            if q.referenced_queries().iter().all(|d|names.get(&d.to_ascii_lowercase()).is_none_or(|j|done.contains(j))){
                done.insert(i);ordered.push(i);
            }
        }
        if before==ordered.len(){return Err("Cyclic ETL batch dependencies".into());}
    }
    let mut conn=lock(db)?;
    check_cancel(phase)?;
    let handle=conn.interrupt_handle();
    let tx=conn.transaction().map_err(|e|clean_err(&e.to_string()))?;
    // Registration is declared after the transaction, so it is cleared
    // BEFORE rollback and before any unrelated command can acquire the DB.
    let _registration=interrupt.map(|slot|RegisteredInterrupt::register(slot,handle)).transpose()?;
    check_cancel(phase)?;
    let mut payloads=Vec::with_capacity(queries.len());
    let mut materialized=fresh.cloned().unwrap_or_default();
    for i in ordered {
        check_cancel(phase)?;
        let q=&queries[i];
        if fresh.is_some() && q.referenced_queries().iter().any(|d|!materialized.contains(&d.to_ascii_lowercase())){
            return Err(format!("Query '{}' references a nonmaterialized dependency",q.name));
        }
        let raw=super::raw::load_raw_in_transaction(&tx,&q.name,&q.source,pbip_root)?;
        check_cancel(phase)?;
        let compiled=compile(&tx,q,None)?;
        if let Some((step,error))=&compiled.failed { return Err(format!("Query '{}', step {}: {}",q.name,step+1,error)); }
        if compiled.chain.visible().is_empty(){
            if fresh.is_some(){continue;}
            return Err(format!("Query '{}' produced no columns",q.name));
        }
        let body=compiled.chain.select(&select_visible(&compiled),&format!("ORDER BY {}",quote_ident(ROW_IDX)));
        tx.execute_batch(&format!("CREATE OR REPLACE TABLE {} AS {}",quote_ident(&q.name),body)).map_err(|e|clean_err(&e.to_string()))?;
        let mut payload=build_table_payload_unversioned(&tx,&q.name,&q.name)?;
        payload.source_path=raw.source_path;payload.sheet_name=q.source.sheet.clone();
        materialized.insert(q.name.to_ascii_lowercase());
        payloads.push(payload);
    }
    begin_commit(phase)?;
    tx.commit().map_err(|e|clean_err(&e.to_string()))?;
    for payload in &payloads {bump_table_version(&payload.table_name);}
    Ok(payloads)
}

#[cfg(test)]
mod atomic_batch_tests {
    use super::*;
    use super::super::model::Scalar;
    #[test]
    fn cancel_and_commit_are_mutually_exclusive(){
        let phase=AtomicU8::new(0);
        let guard=BatchPhase::acquire(&phase).unwrap();
        assert!(BatchPhase::acquire(&phase).is_err());
        assert!(phase.compare_exchange(1,2,Ordering::SeqCst,Ordering::SeqCst).is_ok());
        assert!(check_cancel(Some(&phase)).is_err());
        assert!(begin_commit(Some(&phase)).is_err());
        drop(guard);
        let _guard=BatchPhase::acquire(&phase).unwrap();
        begin_commit(Some(&phase)).unwrap();
        assert!(phase.compare_exchange(1,2,Ordering::SeqCst,Ordering::SeqCst).is_err());
    }
    #[test]
    fn interrupt_registration_is_scoped_to_batch_connection(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let slot=InterruptSlot::new(None);
        let conn=lock(&db).unwrap();
        let registration=RegisteredInterrupt::register(&slot,conn.interrupt_handle()).unwrap();
        assert!(slot.lock().unwrap().is_some());
        drop(registration);
        assert!(slot.lock().unwrap().is_none());
        assert_eq!(conn.query_row("SELECT 42",[],|row|row.get::<_,i64>(0)).unwrap(),42);
    }
    #[test]
    fn refresh_batch_rolls_back_raw_and_target_on_late_failure(){
        let db=DuckDbStore::new_in_memory().unwrap();
        let make=|name:&str,n:f64| EtlQuery{name:name.into(),source:EtlSource::inline(vec!["amount".into()],vec![vec![Scalar::Number(n)]]),steps:vec![]};
        let first=make("first",10.0);let second=make("second",20.0);
        etl_refresh_batch_impl(&db,&[first,second],None).unwrap();
        let mut invalid=make("second",99.0);
        invalid.source.rows=Some(vec![vec![]]);
        assert!(etl_refresh_batch_impl(&db,&[make("first",999.0),invalid],None).is_err());
        let conn=lock(&db).unwrap();
        for (table,n) in [("first",10.0),("raw__first",10.0),("second",20.0)]{
            let value:f64=conn.query_row(&format!("SELECT amount FROM {}",quote_ident(table)),[],|r|r.get(0)).unwrap();
            assert_eq!(value,n);
        }
    }
}

pub fn etl_apply_impl(db: &DuckDbStore, query: &EtlQuery, target_table: &str) -> Result<ImportedTablePayload, String> {
    etl_apply_inner(db, query, target_table)?
        .ok_or_else(|| format!("A consulta '{}' não produz nenhuma coluna.", query.name))
}

pub fn etl_to_m_impl(query: &EtlQuery) -> Result<String, String> {
    query_to_m(query)
}

pub fn etl_from_m_impl(name: &str, m: &str) -> Result<FromMResponse, String> {
    let FromMResult { query, warnings } = query_from_m(name, m)?;
    Ok(FromMResponse { query, warnings })
}

/// Only the formula-bar expression of one step (`"= Table.AddColumn(...)"`).
pub fn etl_step_m_impl(query: &EtlQuery, index: usize) -> Result<String, String> {
    super::m_to::step_m_expr(query, index)
}

// ------------------------------------------------------------ Tauri layer

#[tauri::command]
pub fn etl_load_raw(
    state: State<'_, AppState>,
    query: String,
    source: EtlSource,
    pbip_root: Option<String>,
) -> Result<RawLoadResult, String> {
    let root = pbip_root.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    etl_load_raw_impl(&state.db, &query, &source, root.as_deref())
}

#[tauri::command]
pub async fn etl_refresh_batch(app:tauri::AppHandle,queries:Vec<EtlQuery>,pbip_root:Option<String>)->Result<Vec<ImportedTablePayload>,String>{
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state=app.state::<AppState>();
        run_batch_command(state.inner(),queries,pbip_root)
    }).await.map_err(|_|"ETL worker failed".to_string())?
}

fn run_batch_command(state:&AppState,queries:Vec<EtlQuery>,pbip_root:Option<String>)->Result<Vec<ImportedTablePayload>,String>{
    let _phase=BatchPhase::acquire(&state.etl_batch_phase)?;
    // Same lock order as native query paths: model before DuckDB.
    let model=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    crate::engine::sql_route::require_raw_preview(!model.active_roles.is_empty())?;
    let root=pbip_root.filter(|s|!s.trim().is_empty()).map(PathBuf::from);
    let result=etl_refresh_batch_controlled(&state.db,&queries,root.as_deref(),Some(&state.etl_batch_phase),Some(&state.etl_batch_interrupt),None)?;
    state.sqlserver_epoch.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    Ok(result)
}

#[tauri::command]
pub fn etl_cancel_batch(state:State<'_,AppState>)->bool{
    let Ok(slot)=state.etl_batch_interrupt.lock() else{return false;};
    if state.etl_batch_phase.compare_exchange(1,2,Ordering::SeqCst,Ordering::SeqCst).is_err(){return false;}
    if let Some(handle)=slot.as_ref(){handle.interrupt();}
    true
}

#[tauri::command]
pub fn etl_preview(
    state: State<'_, AppState>,
    query: EtlQuery,
    upto_step: Option<i64>,
    limit: Option<usize>,
) -> Result<PreviewResult, String> {
    etl_preview_impl(&state.db, &query, upto_step, limit)
}

#[tauri::command]
/// `None` (JSON null): the query yields no columns, e.g. the measures host table.
pub fn etl_apply(state: State<'_, AppState>, query: EtlQuery, target_table: String) -> Result<Option<ImportedTablePayload>, String> {
    etl_apply_inner(&state.db, &query, &target_table)
}

#[tauri::command]
pub fn etl_to_m(query: EtlQuery) -> Result<String, String> {
    etl_to_m_impl(&query)
}

#[tauri::command]
pub fn etl_from_m(name: String, m: String) -> Result<FromMResponse, String> {
    etl_from_m_impl(&name, &m)
}

#[tauri::command]
pub fn etl_step_m(query: EtlQuery, index: usize) -> Result<String, String> {
    etl_step_m_impl(&query, index)
}
