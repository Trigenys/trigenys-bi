pub mod cli;
pub mod connectors;
mod sqlserver_ipc;
pub mod dax;
pub mod engine;
pub mod etl;
pub mod migrate_legacy;
pub mod pbi;
pub mod project_store;
// Preserve inherited updater as test-only reference; no upstream trust in production binary.
#[cfg(test)]
mod updater;
// v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação de dados de
// visual (CSV/XLSX), PNG de visual e PDF do relatório.
pub mod export;

// Coverage-only test modules for v0.10 round 1 (see docs/TEST_COVERAGE.md).
// These live outside src/dax/**, src/pbi/** and updater.rs (other fronts'
// territory) and test only through the crate's pub/pub(crate) API.
#[cfg(test)]
mod tests_cov_dax;
#[cfg(test)]
mod tests_cov_pbi;
#[cfg(test)]
mod tests_cov_updater;

use connectors::{
    CredentialStore, ConnectionManager, ConnectorConfig, DbConnectionInfo, DbSchemaInfo,
    DbTableInfo, NativeKeyringStore, PreviewResult,
};
use connectors::manager::ImportSource;
use dax::{build_filter_context, DaxModel, DaxModelSyncPayload, NativeFilterInput};
use engine::{DuckDbStore, EngineInfo, ImportedTablePayload, SqlQueryResult, TableSummary};
use pbi::pbip_writer::ExportPbipPayload;
use pbi::PbiProjectSummary;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::State;

pub struct AppState {
    pub db: DuckDbStore,
    pub dax_model: Mutex<DaxModel>,
    /// Conexões de banco de dados ativas (ATTACH), ver `connectors::manager`.
    pub connections: ConnectionManager,
    /// Credenciais (senhas de conexão + chave de IA), nunca enviadas ao
    /// frontend; ver `connectors::keyring_store`.
    pub credentials: Box<dyn CredentialStore>,
    // Preview-only single session; no orphan persistent OS credentials.
    sqlserver_credentials: connectors::InMemoryCredentialStore,
    etl_batch_phase: std::sync::atomic::AtomicU8,
    etl_batch_interrupt: Mutex<Option<std::sync::Arc<duckdb::InterruptHandle>>>,
    sqlserver_epoch: std::sync::atomic::AtomicU64,
    sqlserver_busy: std::sync::atomic::AtomicBool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeDaxEvalResult {
    pub value: JsonValue,
    pub display: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshPbipResult {
    pub loaded_tables: Vec<ImportedTablePayload>,
    pub warnings: Vec<String>,
}

#[tauri::command]
fn get_engine_info(state: State<'_, AppState>) -> Result<EngineInfo, String> {
    state.db.get_engine_info()
}

#[tauri::command]
fn import_csv_native(
    state: State<'_, AppState>,
    path: String,
    table_name: Option<String>,
) -> Result<ImportedTablePayload, String> {
    state.db.import_csv(&PathBuf::from(path), table_name.as_deref())
}

#[tauri::command]
fn import_parquet_native(
    state: State<'_, AppState>,
    path: String,
    table_name: Option<String>,
) -> Result<ImportedTablePayload, String> {
    state.db.import_parquet(&PathBuf::from(path), table_name.as_deref())
}

#[tauri::command]
fn import_json_native(
    state: State<'_, AppState>,
    path: String,
    table_name: Option<String>,
) -> Result<ImportedTablePayload, String> {
    state.db.import_json_file(&PathBuf::from(path), table_name.as_deref())
}

#[tauri::command]
fn import_xlsx_native(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<ImportedTablePayload>, String> {
    state.db.import_xlsx(&PathBuf::from(path))
}

#[tauri::command]
fn import_xlsx_sheet_native(
    state: State<'_, AppState>,
    path: String,
    sheet_name: Option<String>,
    table_name: Option<String>,
) -> Result<ImportedTablePayload, String> {
    state.db.import_xlsx_sheet(
        &PathBuf::from(path),
        sheet_name.as_deref(),
        table_name.as_deref(),
    )
}

#[tauri::command]
fn refresh_table_native(
    state: State<'_, AppState>,
    request: pbi::m_loader::RefreshTableRequest,
) -> Result<ImportedTablePayload, String> {
    pbi::m_loader::refresh_single_table(&request, &state.db)
}

#[tauri::command]
fn refresh_pbip_tables(
    state: State<'_, AppState>,
    path: String,
    selected_report: Option<String>,
) -> Result<RefreshPbipResult, String> {
    let guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    engine::sql_route::require_raw_preview(!guard.active_roles.is_empty())?;
    let summary = pbi::pbip::open_pbip_report(&PathBuf::from(path), Some(&state.db), selected_report.as_deref())?;
    state.sqlserver_epoch.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    Ok(RefreshPbipResult {
        loaded_tables: summary.loaded_tables,
        warnings: summary.warnings,
    })
}

#[tauri::command]
fn query_duckdb(state: State<'_, AppState>, sql: String) -> Result<SqlQueryResult, String> {
    // Hold the existing semantic role state throughout the raw read; a
    // concurrent role switch cannot race the decision. Same lock order as
    // query_visual_native (DAX state before DuckDB).
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    state.db.query_sql(&sql)
}

#[tauri::command]
fn list_duckdb_tables(state: State<'_, AppState>) -> Result<Vec<TableSummary>, String> {
    state.db.list_tables()
}

#[tauri::command]
fn get_table_preview(
    state: State<'_, AppState>,
    table_name: String,
    limit: Option<usize>,
) -> Result<SqlQueryResult, String> {
    // Hold the existing semantic role state throughout the raw read; a
    // concurrent role switch cannot race the decision. Same lock order as
    // query_visual_native (DAX state before DuckDB).
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    state.db.get_table_preview(&table_name, limit.unwrap_or(500))
}

#[tauri::command]
fn get_table_preview_typed(state:State<'_,AppState>,table_name:String,limit:Option<usize>)->Result<engine::TypedSqlResult,String>{
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    state.db.preview_table_typed(&table_name,limit.unwrap_or(500))
}

/// Full local base table export; no renderer row payload and no raw SQL.
#[tauri::command]
fn export_native_table(
    state: State<'_, AppState>, table_name: String, format: export::NativeTableExportFormat, path: String,
) -> Result<usize, String> {
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    export::export_native_table(&state.db, &table_name, format, &PathBuf::from(path))
}

#[tauri::command]
fn parse_dashcraft_inspection(raw: String) -> Result<pbi::dashcraft::DashcraftInspection, String> {
    pbi::dashcraft::parse_inspection(&raw)
}

/// Metadata preview only: do not materialize M sources or mutate the active
/// DuckDB/DAX model. The user must explicitly request the existing import.
#[tauri::command]
fn inspect_power_bi_project(path: String, selected_report: Option<String>) -> Result<PbiProjectSummary, String> {
    let path = PathBuf::from(path);
    match path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("pbix") => pbi::pbix::open_pbix_file(&path),
        Some("pbip") => pbi::pbip::open_pbip_report(&path, None, selected_report.as_deref()),
        _ => Err("Expected a .pbip or .pbix file".to_string()),
    }
}

#[tauri::command]
fn list_pbip_reports(path: String) -> Result<Vec<String>, String> {
    pbi::pbip::list_pbip_reports(&PathBuf::from(path))
}

#[tauri::command]
fn open_pbip_project(
    state: State<'_, AppState>,
    path: String,
    selected_report: Option<String>,
) -> Result<PbiProjectSummary, String> {
    let mut guard=state.dax_model.lock().map_err(|_|"Model lock failed")?;
    engine::sql_route::require_raw_preview(!guard.active_roles.is_empty())?;
    let mut summary=pbi::pbip::open_pbip_report(&PathBuf::from(path),Some(&state.db),selected_report.as_deref())?;
    let mut next=DaxModel::new();
    let mut payload=pbip_model_payload(&summary);
    let mut full=HashMap::new();
    {
        let conn=state.db.connection().lock().map_err(|_|"DuckDB lock failed")?;
        for t in &mut payload.tables{
            let Some(name)=t.duckdb_table.clone() else{continue;};
            match dax::duckdb_load::load_table_from_duckdb(&conn,&name,&t.column_types){
                Ok(data)=>{full.insert(name.to_lowercase(),(engine::duckdb_store::get_table_version(&name),data));}
                Err(e)=>{
                    // A preview is not a full native model. Do not report
                    // a successful calculation from capped rows.
                    summary.warnings.push(format!("Tabela '{}' indisponível no modelo nativo: {e}",t.name));
                    t.duckdb_table=None;t.rows.clear();
                }
            }
        }
    }
    next.sync_from_payload_with_duckdb(payload,full);
    next.set_relationship_security(pbi::relationship_security_inputs(&summary.relationships));
    next.roles=summary.roles.iter().map(|r|dax::DaxRoleInput{
        name:r.name.clone(),model_permission:r.model_permission.clone(),
        table_permissions:r.table_permissions.iter().map(|p|dax::DaxRoleTablePermission{table:p.table.clone(),filter_expression:p.filter_expression.clone()}).collect(),
    }).collect();
    for (name,error) in &next.calculated_errors{
        summary.warnings.push(format!("DAX '{}': {}",name,error));
    }
    *guard=next;
    state.sqlserver_credentials.clear()?;
    state.sqlserver_epoch.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    Ok(summary)
}

/// The same native semantic input shape is used for physical and metadata
/// dimensions. No preview row cap is used as the semantic data source.
fn pbip_model_payload(summary:&PbiProjectSummary)->DaxModelSyncPayload{
    DaxModelSyncPayload{
        tables:summary.tables.iter().map(|t|{
            let loaded=summary.loaded_tables.iter().find(|p|p.table_name.eq_ignore_ascii_case(&t.name));
            let columns:Vec<String>=if let Some(p)=loaded{p.columns.iter().map(|c|c.name.clone()).collect()}else{t.columns.iter().map(|c|c.name.clone()).collect()};
            let column_types=columns.iter().map(|name|t.columns.iter().find(|c|c.name.eq_ignore_ascii_case(name)).map(|c|c.data_type.clone())).collect();
            let calculation_group=t.calculation_group.as_ref().map(|cg|dax::DaxCalcGroupInput{
                precedence:cg.precedence,items:cg.items.iter().map(|i|dax::DaxCalcItemInput{name:i.name.clone(),expression:i.expression.clone(),ordinal:i.ordinal,format_string_expression:i.format_string_expression.clone()}).collect(),
            });
            let rows=if let Some(cg)=&t.calculation_group{
                cg.items.iter().map(|i|{
                    let mut row=serde_json::Map::new();
                    if let Some(name)=columns.first(){row.insert(name.clone(),serde_json::json!(i.name));}
                    for name in columns.iter().skip(1).filter(|n|n.eq_ignore_ascii_case("ordinal")){
                        row.insert(name.clone(),serde_json::json!(i.ordinal));
                    }
                    row
                }).collect()
            }else{Vec::new()};
            dax::DaxTableInput{
                name:t.name.clone(),columns,column_types,rows,duckdb_table:loaded.map(|p|p.table_name.clone()),
                sort_by_columns:t.columns.iter().filter_map(|c|c.sort_by_column.as_ref().map(|v|(c.name.clone(),v.clone()))).collect(),
                column_format_strings:t.columns.iter().filter_map(|c|c.format_string.as_ref().map(|v|(c.name.clone(),v.clone()))).collect(),
                is_calculated:t.is_calculated&&loaded.is_none()&&t.calculation_group.is_none(),
                expression:if t.partitions.len()==1{t.partitions.first().filter(|p|p.source_type.eq_ignore_ascii_case("calculated")).map(|p|p.expression.clone())}else{None},
                calculated_columns:t.columns.iter().filter(|c|c.is_calculated).filter_map(|c|c.expression.as_ref().map(|e|(c.name.clone(),e.clone()))).collect(),
                calculation_group,
            }
        }).collect(),
        relationships:summary.relationships.iter().map(|r|dax::DaxRelationshipInput{
            from_table:r.from_table.clone(),from_column:r.from_column.clone(),to_table:r.to_table.clone(),to_column:r.to_column.clone(),
            cardinality:r.cardinality.clone(),cross_filter_direction:r.cross_filter_direction.clone(),is_active:r.is_active,
        }).collect(),
        measures:summary.tables.iter().flat_map(|t|t.measures.iter()).map(|m|dax::DaxMeasureInput{
            name:m.name.clone(),table_name:m.table_name.clone(),formula:m.expression.clone(),format_string:m.format_string.clone(),
        }).collect(),
        functions:summary.functions.iter().map(|f|dax::DaxUdfInput{name:f.name.clone(),params:f.params.clone(),body:f.body.clone()}).collect(),
    }
}

#[tauri::command]
fn open_pbix_file(path: String) -> Result<PbiProjectSummary, String> {
    pbi::pbix::open_pbix_file(&PathBuf::from(path))
}

#[tauri::command]
fn save_pbip_project(target_dir: String, payload: ExportPbipPayload) -> Result<String, String> {
    pbi::pbip_writer::save_pbip_project(&PathBuf::from(target_dir), &payload)
}

/// Grava texto arbitrário num caminho absoluto escolhido pelo diálogo de
/// salvar do Tauri (plugin dialog). Usado pela exportação `.insight`: o
/// frontend monta o JSON e pede o caminho via `save()` do plugin-dialog;
/// este comando só escreve, sem silenciar erros (ver bug #1 do v0.12-D:
/// o `<a download>` antigo falhava sem aviso dentro do webview Tauri).
#[tauri::command]
fn save_text_file(path: String, content: String) -> Result<String, String> {
    let target = PathBuf::from(&path);
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Falha ao preparar o diretório de destino: {e}"))?;
        }
    }
    std::fs::write(&target, content)
        .map_err(|e| format!("Falha ao gravar o arquivo em {}: {e}", target.display()))?;
    Ok(path)
}

#[tauri::command]
fn sync_model_to_rust(
    state: State<'_, AppState>,
    payload: DaxModelSyncPayload,
    relationship_security: Option<Vec<dax::RelationshipSecurityInput>>,
) -> Result<usize, String> {
    let count = payload.tables.len();

    // Step 1: lock only the DB connection, load (or decide to reuse) every
    // duckdb_table-backed table, then release the lock before ever touching
    // dax_model. Never hold both locks at once, and never acquire them in
    // the reverse order anywhere else (see docs/RUST_ENGINE_2.md §3 step 2).
    let freshly_loaded: HashMap<String, (u64, dax::DaxTableData)>;
    {
        let conn_guard = state
            .db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        freshly_loaded = dax::duckdb_load::load_changed_tables(&conn_guard, &payload.tables);
        drop(conn_guard);
    }

    // Step 2: now lock dax_model (db lock is already released).
    let mut guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    guard.sync_from_payload_with_duckdb(payload, freshly_loaded);
    guard.set_relationship_security(relationship_security.unwrap_or_default());
        state.sqlserver_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(count)
}

/// v0.12 Frente A2 (RLS): loads role definitions (from TMDL
/// `definition/roles/*.tmdl` via `open_pbip_project`, or the UI's own role
/// editor in `GovernanceView.tsx`). Independent from `sync_model_to_rust` so
/// switching "view as role" never requires resyncing the whole model.
#[tauri::command]
fn set_rls_roles(state: State<'_, AppState>, roles: Vec<dax::DaxRoleInput>) -> Result<(), String> {
    let mut guard = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    guard.roles = roles;
    // A deleted/unknown active role remains denied until an explicit
    // role-selection command changes it. Never silently become admin.
        state.sqlserver_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// v0.12 Frente A2 (RLS): "visualizar como papel". Empty = Admin geral
/// (sem restrição). Vários papéis simultâneos unem (OR) as linhas visíveis
/// por tabela — ver `dax::build_rls_row_masks`.
#[tauri::command]
fn set_active_roles(state: State<'_, AppState>, roles: Vec<String>) -> Result<(), String> {
    let mut guard = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    guard.active_roles = roles;
    state.sqlserver_credentials.clear()?;
        state.sqlserver_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// v0.12 Frente A2 (RLS): usuário simulado para `USERPRINCIPALNAME()`/
/// `USERNAME()` dentro de uma `tablePermission`. Vazio por padrão.
#[tauri::command]
fn set_simulated_user(state: State<'_, AppState>, user: String) -> Result<(), String> {
    let mut guard = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    guard.simulated_user = user;
        state.sqlserver_epoch.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

#[tauri::command]
fn evaluate_dax_native(
    state: State<'_, AppState>,
    expression: String,
    filters: Option<Vec<NativeFilterInput>>,
) -> Result<NativeDaxEvalResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    let ctx = build_filter_context(&filters.unwrap_or_default(), &guard);
    let val = guard.evaluate_dax(&expression, &ctx)?;
    Ok(NativeDaxEvalResult {
        display: val.as_display_string(),
        value: val.to_json(),
    })
}

#[tauri::command]
fn evaluate_dax_batch_native(
    state: State<'_, AppState>,
    items: Vec<(String, String, Vec<NativeFilterInput>)>,
) -> Result<HashMap<String, JsonValue>, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    let mut out = HashMap::with_capacity(items.len());
    for (key, expr, flist) in items {
        let ctx = build_filter_context(&flist, &guard);
        let val = guard.evaluate_dax(&expr, &ctx).unwrap_or(dax::DaxValue::Blank);
        out.insert(key, val.to_json());
    }
    Ok(out)
}

#[tauri::command]
fn query_visual_native(
    state: State<'_, AppState>,
    request: dax::query_planner::NativeVisualQueryRequest,
) -> Result<dax::query_planner::NativeVisualQueryResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    // v0.11 Frente A: tenta o pushdown para o DuckDB antes do motor DAX (ver
    // dax::pushdown); cai no caminho de sempre em qualquer rejeição/erro.
    let conn = state.db.connection().lock().map_err(|_| "Lock DuckDB corrompido".to_string())?;
    dax::query_planner::execute_visual_query_with_conn(&guard, &request, Some(&conn))
}

/// v0.11 Rodada 2, Frente E: native "table" visual query over ALL rows of
/// the model (no 5.000-row preview cap), with server-side sort/Top N and
/// offset/limit pagination so a 10M-row table never crosses IPC at once.
#[tauri::command]
fn query_table_native(
    state: State<'_, AppState>,
    request: dax::query_planner::NativeTableQueryRequest,
) -> Result<dax::query_planner::NativeTableQueryResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    dax::query_planner::execute_table_query(&guard, &request)
}

/// v0.11 Rodada 2, Frente E: native "scatter" visual query, with
/// deterministic Power-BI-style point sampling (default ~3.500 points).
#[tauri::command]
fn query_scatter_native(
    state: State<'_, AppState>,
    request: dax::query_planner::NativeScatterQueryRequest,
) -> Result<dax::query_planner::NativeScatterQueryResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    dax::query_planner::execute_scatter_query(&guard, &request)
}

#[tauri::command]
fn dax_query_execute(
    state: State<'_, AppState>,
    query: String,
    opts: Option<dax::query_view::DaxQueryOptions>,
) -> Result<dax::query_view::DaxQueryExecuteResult, String> {
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    Ok(dax::query_view::execute_query(&guard, &query, &opts.unwrap_or_default()))
}

#[tauri::command]
fn dax_validate(
    state: State<'_, AppState>,
    expression: String,
    context: String,
    table: Option<String>,
) -> Result<dax::query_view::ValidationResult, String> {
    let ctx = dax::query_view::ValidateContext::parse(&context)
        .ok_or_else(|| format!("Contexto de validação desconhecido: '{}'.", context))?;
    let guard = state
        .dax_model
        .lock()
        .map_err(|_| "Lock DaxModel corrompido".to_string())?;
    Ok(dax::query_view::validate_expression(&guard, &expression, ctx, table.as_deref()))
}

// ---------------------------------------------------------------------
// Conectores nativos de banco de dados (v0.8.0) — ver connectors::manager
// ---------------------------------------------------------------------

#[tauri::command]
fn db_connect(
    state: State<'_, AppState>,
    config: ConnectorConfig,
    persist_credential_key: Option<String>,
) -> Result<DbConnectionInfo, String> {
    let password = config.extract_password();
    let info = state.connections.connect(&state.db, config)?;
    if let (Some(key), Some(pw)) = (persist_credential_key, password) {
        if !pw.is_empty() {
            state.credentials.set(&key, &pw)?;
        }
    }
    Ok(info)
}

#[tauri::command]
fn db_list_schemas(
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<DbSchemaInfo>, String> {
    state.connections.list_schemas(&state.db, &connection_id)
}

#[tauri::command]
fn db_list_tables(
    state: State<'_, AppState>,
    connection_id: String,
    schema: Option<String>,
) -> Result<Vec<DbTableInfo>, String> {
    state
        .connections
        .list_tables(&state.db, &connection_id, schema.as_deref())
}

#[tauri::command]
fn db_preview_table(
    state: State<'_, AppState>,
    connection_id: String,
    schema: String,
    table: String,
    limit: Option<usize>,
) -> Result<PreviewResult, String> {
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    state.connections.preview_table(
        &state.db,
        &connection_id,
        &schema,
        &table,
        limit.unwrap_or(500),
    )
}

#[tauri::command]
fn db_query_preview(
    state: State<'_, AppState>,
    connection_id: String,
    sql: String,
    limit: Option<usize>,
) -> Result<PreviewResult, String> {
    // Hold the existing semantic role state throughout the raw read; a
    // concurrent role switch cannot race the decision. Same lock order as
    // query_visual_native (DAX state before DuckDB).
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    state
        .connections
        .query_preview(&state.db, &connection_id, &sql, limit.unwrap_or(500))
}

#[tauri::command]
fn db_query_preview_typed(state:State<'_,AppState>,connection_id:String,sql:String,limit:Option<usize>,params:Option<Vec<engine::typed_sql::PreviewParameter>>)->Result<engine::TypedSqlResult,String>{
    let roles=state.dax_model.lock().map_err(|_|"Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    let values=engine::typed_sql::bind_preview_parameters(&params.unwrap_or_default())?;
    state.connections.query_preview_bound(&state.db,&connection_id,&sql,limit.unwrap_or(500),&values)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(tag = "mode")]
enum DbImportSourcePayload {
    Table { schema: String, table: String },
    Sql { sql: String, #[serde(default)] params: Vec<engine::typed_sql::PreviewParameter> },
}

impl DbImportSourcePayload {
    fn into_bound(self) -> Result<(ImportSource, Vec<duckdb::types::Value>), String> {
        match self {
            Self::Table { schema, table } => Ok((ImportSource::Table { schema, table }, Vec::new())),
            Self::Sql { sql, params } => Ok((ImportSource::Sql(sql), engine::typed_sql::bind_preview_parameters(&params)?)),
        }
    }
}

#[tauri::command]
fn db_import_table(
    state: State<'_, AppState>,
    connection_id: String,
    source: DbImportSourcePayload,
    target_table_name: String,
) -> Result<ImportedTablePayload, String> {
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    let (source, params) = source.into_bound()?;
    state
        .connections
        .import_table_bound(&state.db, &connection_id, source, &target_table_name, &params)
}

#[tauri::command]
fn db_disconnect(state: State<'_, AppState>, connection_id: String) -> Result<(), String> {
    state.connections.disconnect(&state.db, &connection_id)
}

/// Usado pelo botão "Atualizar Dados" para tabelas de origem `db`:
/// reconecta efemeramente usando a senha guardada no keyring (identificada
/// por `credential_key`, nunca pelo `connection_id` de sessão, que não é
/// estável entre execuções do app), reimporta e desconecta em seguida.
#[tauri::command]
fn db_refresh_import(
    state: State<'_, AppState>,
    config: ConnectorConfig,
    credential_key: Option<String>,
    source: DbImportSourcePayload,
    target_table_name: String,
) -> Result<ImportedTablePayload, String> {
    let roles = state.dax_model.lock().map_err(|_| "Lock DaxModel corrompido".to_string())?;
    engine::sql_route::require_raw_preview(!roles.active_roles.is_empty())?;
    let password = match &credential_key {
        Some(key) => state.credentials.get(key)?,
        None => None,
    };
    let (source, params) = source.into_bound()?;
    let full_config = config.with_password(password);
    let info = state.connections.connect(&state.db, full_config)?;
    let result = state.connections.import_table_bound(
        &state.db,
        &info.connection_id,
        source,
        &target_table_name,
        &params,
    );
    let _ = state.connections.disconnect(&state.db, &info.connection_id);
    result
}

// ---------------------------------------------------------------------
// Credenciais seguras (chaveiro Linux Secret Service) — v0.8.0
// ---------------------------------------------------------------------

#[tauri::command]
fn credentials_set(state: State<'_, AppState>, key: String, secret: String) -> Result<(), String> {
    state.credentials.set(&key, &secret)
}

#[tauri::command]
fn credentials_get_exists(state: State<'_, AppState>, key: String) -> Result<bool, String> {
    state.credentials.exists(&key)
}

#[tauri::command]
fn credentials_delete(state: State<'_, AppState>, key: String) -> Result<(), String> {
    state.credentials.delete(&key)
}

/// Usado exclusivamente pela migração da chave Gemini (`aiConfig.ts`):
/// lê o valor salvo no chaveiro para reconstituir a sessão de IA em
/// memória do frontend sem jamais persistir a chave fora do keyring.
#[tauri::command]
fn credentials_get(state: State<'_, AppState>, key: String) -> Result<Option<String>, String> {
    state.credentials.get(&key)
}

// ---------------------------------------------------------------------
// Cache colunar de projeto (v0.11 Frente B) — ver project_store::.
// ---------------------------------------------------------------------

/// Diretório-base para o cache de sessão interna (sem arquivo .insight
/// salvo em disco): `<app_data_dir>/projects/<hash(project_key)>/`.
/// Usa `dirs::data_dir()` diretamente (mesmo padrão de
/// `migrate_legacy_app_dirs`), sem depender do `AppHandle`.
fn app_cache_base_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("TrigenysBI")
}

#[tauri::command]
fn project_cache_save(
    state: State<'_, AppState>,
    project_key: String,
    tables: Vec<project_store::TableCacheMeta>,
    dir: Option<String>,
) -> Result<project_store::SaveOutcome, String> {
    let base = app_cache_base_dir();
    let cache_dir = project_store::resolve_cache_dir(&project_key, &base, dir.as_deref())?;
    let conn = state.db.connection().lock().map_err(|_| "Lock DuckDB corrompido".to_string())?;
    project_store::save_project_cache(&conn, &cache_dir, &tables, env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
fn project_cache_load(
    state: State<'_, AppState>,
    project_key: String,
    tables: Vec<project_store::TableCacheMeta>,
    dir: Option<String>,
) -> Result<project_store::LoadOutcome, String> {
    let base = app_cache_base_dir();
    let cache_dir = project_store::resolve_cache_dir(&project_key, &base, dir.as_deref())?;
    let conn = state.db.connection().lock().map_err(|_| "Lock DuckDB corrompido".to_string())?;
    project_store::load_project_cache(&conn, &cache_dir, &tables)
}

#[tauri::command]
fn project_cache_info(
    project_key: String,
    tables: Vec<project_store::TableCacheMeta>,
    dir: Option<String>,
) -> Result<project_store::CacheInfo, String> {
    let base = app_cache_base_dir();
    let cache_dir = project_store::resolve_cache_dir(&project_key, &base, dir.as_deref())?;
    Ok(project_store::cache_info(&cache_dir, &tables))
}

#[tauri::command]
fn project_cache_invalidate(
    project_key: String,
    dir: Option<String>,
) -> Result<(), String> {
    let base = app_cache_base_dir();
    let cache_dir = project_store::resolve_cache_dir(&project_key, &base, dir.as_deref())?;
    project_store::invalidate_cache(&cache_dir)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Trigenys BI must not migrate or access another product's local profile.
    let db = DuckDbStore::new_in_memory().expect("Falha ao inicializar DuckDB nativo");

    tauri::Builder::default()
        // Frente C (v0.13): precisa ser o PRIMEIRO plugin registrado (doc do
        // plugin). Segunda instância manda o arquivo (.pbip/.pbix/.insight)
        // para esta via o evento `vetrobi://open-file` — ver `get_startup_file`
        // (fim deste arquivo) e `src/App.tsx`.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            cli::notify_second_instance(app, &argv);
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState {
            db,
            dax_model: Mutex::new(DaxModel::new()),
            connections: ConnectionManager::new(),
            credentials: Box::new(NativeKeyringStore::new()),
            sqlserver_credentials: connectors::InMemoryCredentialStore::new(),
            etl_batch_phase: std::sync::atomic::AtomicU8::new(0),
            etl_batch_interrupt: Mutex::new(None),
            sqlserver_epoch: std::sync::atomic::AtomicU64::new(0),
            sqlserver_busy: std::sync::atomic::AtomicBool::new(false),
        })
        .invoke_handler(tauri::generate_handler![
            get_engine_info,
            import_csv_native,
            import_parquet_native,
            import_json_native,
            import_xlsx_native,
            import_xlsx_sheet_native,
            refresh_table_native,
            refresh_pbip_tables,
            query_duckdb,
            list_duckdb_tables,
            get_table_preview,
            get_table_preview_typed,
            export_native_table,
            parse_dashcraft_inspection,
            list_pbip_reports,
            inspect_power_bi_project,
            open_pbip_project,
            open_pbix_file,
            save_pbip_project,
            save_text_file,
            sync_model_to_rust,
            set_rls_roles,
            set_active_roles,
            set_simulated_user,
            evaluate_dax_native,
            evaluate_dax_batch_native,
            query_visual_native,
            dax_query_execute,
            dax_validate,
            query_table_native,
            query_scatter_native,
            sqlserver_ipc::sqlserver_create_profile,
            sqlserver_ipc::sqlserver_forget_profile,
            sqlserver_ipc::sqlserver_list_tables,
            sqlserver_ipc::sqlserver_preview_table,
            sqlserver_ipc::sqlserver_import_table,
            db_connect,
            db_list_schemas,
            db_list_tables,
            db_preview_table,
            db_query_preview,
            db_query_preview_typed,
            db_import_table,
            db_disconnect,
            db_refresh_import,
            credentials_set,
            credentials_get_exists,
            credentials_delete,
            credentials_get,
            etl::commands::etl_load_raw,
            etl::commands::etl_preview,
            etl::commands::etl_apply,
            etl::commands::etl_refresh_batch,
            etl::commands::etl_cancel_batch,
            etl::commands::etl_to_m,
            etl::commands::etl_from_m,
            etl::commands::etl_step_m,
            project_cache_save,
            project_cache_load,
            project_cache_info,
            project_cache_invalidate,
            dax::uniqueness::column_uniqueness,
            validate_udf_definition,
            cli::startup::get_startup_file,
            export_visual_csv,
            export_visual_xlsx,
            save_binary_file,
            export_report_pdf,
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao executar VetroBI");
}

/// v0.13 Frente B: validates a UDF library entry (name + raw params text +
/// raw body text) against the real Rust parser
/// (`dax::udf::parse_udf_definition`), WITHOUT touching `AppState` — called
/// by `UdfLibraryModal.tsx` on save, so the UI can show "aceito pelo
/// motor" / the exact parse error (recursion itself can only be detected
/// at call time, not here; the signature/body syntax, parameter grammar
/// and native-name collision are all caught here).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UdfValidationResult {
    pub ok: bool,
    pub error: Option<String>,
    /// Rebuilt signature text (e.g. `(x: SCALAR VAL, t: TABLE)`), present
    /// only when `ok`. Used by the UI/autocomplete as the canonical display
    /// form once the engine has normalized defaults (bare `x` -> `ANYVAL VAL`).
    pub signature: Option<String>,
}

#[tauri::command]
fn validate_udf_definition(name: String, params: String, body: String) -> UdfValidationResult {
    match dax::udf::parse_udf_definition(&name, &params, &body) {
        Ok(def) => UdfValidationResult { ok: true, error: None, signature: Some(def.signature()) },
        Err(e) => UdfValidationResult { ok: false, error: Some(e), signature: None },
    }
}

// ---------------------------------------------------------------------
// v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação de visual
// (CSV/XLSX dos dados agregados e filtrados, já computados no frontend —
// ver `export/mod.rs`) e PDF do relatório. Wrappers finos sobre
// `export::*`, acrescentados aqui no FIM do arquivo (regra da rodada).
// ---------------------------------------------------------------------

/// CSV dos dados AGREGADOS que o visual mostra (menu "..." -> "Exportar
/// dados"), respeitando todos os filtros já aplicados pelo frontend na
/// consulta que gerou `rows`/`columns`.
#[tauri::command]
fn export_visual_csv(
    columns: Vec<export::ExportColumn>,
    rows: Vec<Vec<JsonValue>>,
    path: String,
) -> Result<usize, String> {
    export::export_visual_csv(&columns, &rows, &PathBuf::from(path))
}

/// Excel (.xlsx) dos dados AGREGADOS que o visual mostra, com os tipos
/// certos (número/data/texto) e o formato de número da medida.
#[tauri::command]
fn export_visual_xlsx(
    columns: Vec<export::ExportColumn>,
    rows: Vec<Vec<JsonValue>>,
    path: String,
) -> Result<usize, String> {
    export::export_visual_xlsx(&columns, &rows, &PathBuf::from(path))
}

/// Grava bytes arbitrários (PNG de um visual) no caminho escolhido pelo
/// diálogo nativo de salvar — par binário de `save_text_file`.
#[tauri::command]
fn save_binary_file(path: String, bytes: Vec<u8>) -> Result<String, String> {
    export::save_binary(&PathBuf::from(&path), &bytes)?;
    Ok(path)
}

/// PDF multipágina do relatório (uma página do relatório por folha), a
/// partir de PNGs já renderizados em 2x pelo frontend — ver
/// `export::export_report_pdf` para a justificativa da abordagem.
#[tauri::command]
fn export_report_pdf(
    pages: Vec<export::PdfPageInput>,
    path: String,
    page_size: export::PdfPageSize,
) -> Result<usize, String> {
    export::export_report_pdf(&pages, &PathBuf::from(path), page_size)
}
