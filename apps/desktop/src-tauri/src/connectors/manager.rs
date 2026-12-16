//! Gerenciador de conexões ativas (ATTACH) sobre a conexão DuckDB
//! compartilhada. Cada `connect()` gera um `connection_id` opaco (UUID)
//! mapeado para um alias de catálogo interno; nomes de schema/tabela
//! usados nas consultas são sempre validados contra o catálogo real do
//! DuckDB (`information_schema`) antes de compor SQL, e identificadores
//! são sempre citados com `quote_ident`.

use std::collections::HashMap;
use std::sync::Mutex;

use duckdb::Connection;
use serde::{Deserialize, Serialize};

use crate::engine::duckdb_store::{execute_select_query, quote_ident, sanitize_identifier};
use crate::engine::{DuckDbStore, SqlQueryResult};

use super::config::{ConnectorConfig, ConnectorKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbConnectionInfo {
    pub connection_id: String,
    pub kind: ConnectorKind,
    /// Configuração sem senha, segura para devolver ao frontend e salvar
    /// como `TableSourceConfig.dbConfig`.
    pub config: ConnectorConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbSchemaInfo {
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DbTableInfo {
    pub schema: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    pub columns: Vec<String>,
    pub rows: Vec<serde_json::Map<String, serde_json::Value>>,
    pub row_count: usize,
}

impl From<SqlQueryResult> for PreviewResult {
    fn from(r: SqlQueryResult) -> Self {
        Self {
            columns: r.columns,
            rows: r.rows,
            row_count: r.row_count,
        }
    }
}

struct ActiveConnection {
    alias: String,
    kind: ConnectorKind,
    #[allow(dead_code)] // exposed for future "reconnect to show saved config" UI
    redacted_config: ConnectorConfig,
    /// Parquet "virtual" connections têm `alias == connection_id` mas não
    /// fazem ATTACH; a config completa (com URL) é reaplicada nas queries.
    full_config_for_parquet: Option<ConnectorConfig>,
}

#[derive(Default)]
pub struct ConnectionManager {
    connections: Mutex<HashMap<String, ActiveConnection>>,
}

impl ConnectionManager {
    pub fn new() -> Self {
        Self {
            connections: Mutex::new(HashMap::new()),
        }
    }

    /// Prepares the native-driver route without attaching it to DuckDB or
    /// opening a socket. Driver integration and TLS qualification are separate.
    pub fn prepare_sqlserver(&self, profile:&super::sqlserver_profile::SqlServerProfile, credentials:&dyn super::CredentialStore, active_roles:bool)->Result<super::sqlserver_profile::PreparedSqlServer,String>{
        use crate::engine::sql_route::{decide,SqlSource,SqlIntent,SqlRoute};
        if decide(SqlSource::SqlServer,SqlIntent::TrustedDesktopPreview,active_roles)!=SqlRoute::NativeSqlServerRequired{
            return Err("Native SQL Server connection denied in current role context".into());
        }
        profile.prepare(credentials)
    }

    pub fn connect(
        &self,
        db: &DuckDbStore,
        config: ConnectorConfig,
    ) -> Result<DbConnectionInfo, String> {
        let connection_id = uuid::Uuid::new_v4().to_string();
        let alias = sanitize_identifier(&format!("conn_{}", connection_id.replace('-', "")));

        let conn_guard = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;

        if let Some(ext) = config.required_extension() {
            install_and_load_extension(&conn_guard, ext)?;
        }

        let is_parquet = matches!(config, ConnectorConfig::ParquetGlob { .. });
        if let Some(attach_sql) = config.build_attach_sql(&alias)? {
            conn_guard
                .execute_batch(&attach_sql)
                .map_err(|e| format!("Falha ao conectar: {}", e))
                .inspect_err(|_| {
                    let _ = conn_guard.execute_batch(&format!(
                        "DROP TEMPORARY SECRET IF EXISTS {}",
                        quote_ident(&super::config::secret_name_for(&alias))
                    ));
                })?;
        }
        drop(conn_guard);

        let redacted = config.redacted();
        let kind = config.kind();
        let mut map = self
            .connections
            .lock()
            .map_err(|_| "Lock de conexões corrompido".to_string())?;
        map.insert(
            connection_id.clone(),
            ActiveConnection {
                alias: alias.clone(),
                kind,
                redacted_config: redacted.clone(),
                full_config_for_parquet: if is_parquet { Some(config) } else { None },
            },
        );

        Ok(DbConnectionInfo {
            connection_id,
            kind,
            config: redacted,
        })
    }

    fn get_alias(&self, connection_id: &str) -> Result<(String, ConnectorKind), String> {
        let map = self
            .connections
            .lock()
            .map_err(|_| "Lock de conexões corrompido".to_string())?;
        let entry = map
            .get(connection_id)
            .ok_or_else(|| format!("Conexão '{}' não encontrada ou já desconectada", connection_id))?;
        Ok((entry.alias.clone(), entry.kind))
    }

    fn get_parquet_config(&self, connection_id: &str) -> Result<ConnectorConfig, String> {
        let map = self
            .connections
            .lock()
            .map_err(|_| "Lock de conexões corrompido".to_string())?;
        let entry = map
            .get(connection_id)
            .ok_or_else(|| format!("Conexão '{}' não encontrada", connection_id))?;
        entry
            .full_config_for_parquet
            .clone()
            .ok_or_else(|| "Conexão não é do tipo Parquet".to_string())
    }

    pub fn list_schemas(
        &self,
        db: &DuckDbStore,
        connection_id: &str,
    ) -> Result<Vec<DbSchemaInfo>, String> {
        let (alias, kind) = self.get_alias(connection_id)?;
        if kind == ConnectorKind::ParquetGlob {
            return Ok(vec![]);
        }
        let conn = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        let mut stmt = conn
            .prepare(
                "SELECT DISTINCT schema_name FROM information_schema.schemata \
                 WHERE catalog_name = ? ORDER BY schema_name",
            )
            .map_err(|e| format!("Erro ao listar schemas: {}", e))?;
        let names: Vec<String> = stmt
            .query_map([&alias], |row| row.get(0))
            .map_err(|e| format!("Erro ao ler schemas: {}", e))?
            .filter_map(Result::ok)
            .collect();
        Ok(names.into_iter().map(|name| DbSchemaInfo { name }).collect())
    }

    pub fn list_tables(
        &self,
        db: &DuckDbStore,
        connection_id: &str,
        schema: Option<&str>,
    ) -> Result<Vec<DbTableInfo>, String> {
        let (alias, kind) = self.get_alias(connection_id)?;
        if kind == ConnectorKind::ParquetGlob {
            return Ok(vec![]);
        }
        let conn = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        let sql = "SELECT table_schema, table_name FROM information_schema.tables \
                    WHERE table_catalog = ? AND (?2 IS NULL OR table_schema = ?2) \
                    ORDER BY table_schema, table_name";
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| format!("Erro ao listar tabelas: {}", e))?;
        let rows: Vec<(String, String)> = stmt
            .query_map(duckdb::params![&alias, schema], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(|e| format!("Erro ao ler tabelas: {}", e))?
            .filter_map(Result::ok)
            .collect();
        Ok(rows
            .into_iter()
            .map(|(schema, name)| DbTableInfo { schema, name })
            .collect())
    }

    /// Pré-visualiza uma tabela do catálogo anexado. `schema` e `table`
    /// são validados contra `list_tables` antes de montar o SQL, evitando
    /// que valores arbitrários entrem na consulta sem checagem — mesmo
    /// citados, só prosseguimos se o par (schema, table) existir de fato.
    pub fn preview_table(
        &self,
        db: &DuckDbStore,
        connection_id: &str,
        schema: &str,
        table: &str,
        limit: usize,
    ) -> Result<PreviewResult, String> {
        let (alias, kind) = self.get_alias(connection_id)?;
        if kind == ConnectorKind::ParquetGlob {
            return Err("preview_table não se aplica a conexões Parquet; use query_preview".to_string());
        }
        let known_tables = self.list_tables(db, connection_id, Some(schema))?;
        if !known_tables.iter().any(|t| t.schema == schema && t.name == table) {
            return Err(format!(
                "Tabela '{}.{}' não encontrada no catálogo da conexão",
                schema, table
            ));
        }
        let sql = format!(
            "SELECT * FROM {}.{}.{} LIMIT {}",
            quote_ident(&alias),
            quote_ident(schema),
            quote_ident(table),
            limit.clamp(1,5000)
        );
        let conn = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        execute_select_query(&conn, &sql).map(Into::into)
    }

    /// Executa SQL arbitrário fornecido deliberadamente pelo usuário no
    /// editor SQL (não dados externos não confiáveis), limitado a leitura
    /// porque as conexões externas são sempre `ATTACH ... READ_ONLY`.
    pub fn query_preview(
        &self,
        db: &DuckDbStore,
        connection_id: &str,
        sql: &str,
        limit: usize,
    ) -> Result<PreviewResult, String> {
        let (_, kind) = self.get_alias(connection_id)?;
        let limit=limit.clamp(1,5000);
        let conn = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        if kind == ConnectorKind::ParquetGlob {
            let cfg = self.get_parquet_config(connection_id)?;
            return execute_select_query(&conn, &cfg.build_parquet_select(Some(limit))?).map(Into::into);
        }
        let (alias, _) = self.get_alias(connection_id)?;
        let sql=crate::engine::sql_statement::single_select(&conn,sql)?;
        let wrapped = format!("SELECT * FROM ({}) AS _vetrobi_preview LIMIT {}", sql, limit);
        with_default_catalog(&conn, &alias, |c| execute_select_query(c, &wrapped)).map(Into::into)
    }

    /// Typed positional result; same trusted editor route and catalog restoration.
    pub fn query_preview_typed(&self,db:&DuckDbStore,connection_id:&str,sql:&str,limit:usize)->Result<crate::engine::TypedSqlResult,String>{
        self.query_preview_bound(db,connection_id,sql,limit,&[])
    }

    pub(crate) fn query_preview_bound(&self,db:&DuckDbStore,connection_id:&str,sql:&str,limit:usize,params:&[duckdb::types::Value])->Result<crate::engine::TypedSqlResult,String>{
        if params.len()>256{return Err("SQL parameter count exceeded".into());}
        let (alias,kind)=self.get_alias(connection_id)?;
        let limit=limit.clamp(1,5000);
        let conn=db.connection().lock().map_err(|_|"DuckDB lock poisoned")?;
        let read=|c:&Connection,s:&str|crate::engine::typed_sql::execute_typed(c,s,limit,16*1024*1024,params);
        if kind==ConnectorKind::ParquetGlob{
            if !params.is_empty(){return Err("Parameters are not supported for the fixed Parquet preview".into());}
            let cfg=self.get_parquet_config(connection_id)?;
            return read(&conn,&cfg.build_parquet_select(Some(limit))?);
        }
        let canonical=crate::engine::sql_statement::single_select(&conn,sql)?;
        let wrapped=format!("SELECT * FROM ({canonical}) AS _vetrobi_preview LIMIT {limit}");
        with_default_catalog(&conn,&alias,|c|read(c,&wrapped))
    }

    /// Importa uma tabela ou consulta SQL do catálogo anexado para uma
    /// tabela nativa do modelo (`CREATE OR REPLACE TABLE ... AS SELECT`),
    /// no mesmo padrão dos importadores de CSV/XLSX existentes.
    pub fn import_table(
        &self,
        db: &DuckDbStore,
        connection_id: &str,
        source: ImportSource,
        target_table_name: &str,
    ) -> Result<crate::engine::ImportedTablePayload, String> {
        self.import_table_bound(db, connection_id, source, target_table_name, &[])
    }

    /// Same transactional import and catalog policy, with native prepared bindings.
    pub(crate) fn import_table_bound(
        &self, db: &DuckDbStore, connection_id: &str, source: ImportSource,
        target_table_name: &str, params: &[duckdb::types::Value],
    ) -> Result<crate::engine::ImportedTablePayload, String> {
        let (alias, kind) = self.get_alias(connection_id)?;
        if params.len() > 256 || (!params.is_empty() && (!matches!(&source, ImportSource::Sql(_)) || kind == ConnectorKind::ParquetGlob)) {
            return Err("SQL parameters require an attached-catalog SQL query and at most 256 values".into());
        }
        let safe_name = sanitize_identifier(target_table_name);

        // SQL do usuário roda com o banco conectado como catálogo padrão
        // (`USE alias`), então não depende do alias efêmero e sobrevive a
        // reconexões no "Atualizar Dados". O destino é qualificado com o
        // catálogo do app para não ser criado na fonte (que é READ_ONLY).
        let run_in_source = matches!(source, ImportSource::Sql(_)) && kind != ConnectorKind::ParquetGlob;
        let mut select_sql = match (&source, kind) {
            (ImportSource::Table { schema, table }, ConnectorKind::ParquetGlob) => {
                let _ = (schema, table);
                return Err("Conexões Parquet não possuem tabelas; use Sql".to_string());
            }
            (ImportSource::Table { schema, table }, _) => {
                let known = self.list_tables(db, connection_id, Some(schema))?;
                if !known.iter().any(|t| &t.schema == schema && &t.name == table) {
                    return Err(format!("Tabela '{}.{}' não encontrada", schema, table));
                }
                format!(
                    "SELECT * FROM {}.{}.{}",
                    quote_ident(&alias),
                    quote_ident(schema),
                    quote_ident(table)
                )
            }
            (ImportSource::Sql(user_sql), ConnectorKind::ParquetGlob) => {
                let _ = user_sql;
                let cfg = self.get_parquet_config(connection_id)?;
                cfg.build_parquet_select(None)?
            }
            (ImportSource::Sql(user_sql), _) => user_sql.clone(),
        };

        let conn = db
            .connection()
            .lock()
            .map_err(|_| "Lock DuckDB corrompido".to_string())?;
        if run_in_source { select_sql=crate::engine::sql_statement::single_select(&conn,&select_sql)?; }
        let app_catalog = current_catalog(&conn)?;
        let create_sql = format!(
            "CREATE OR REPLACE TABLE {}.main.{} AS {}",
            quote_ident(&app_catalog),
            quote_ident(&safe_name),
            select_sql
        );
        let run = |c: &duckdb::Connection| {
            c.execute(&create_sql, duckdb::params_from_iter(params.iter()))
                .map(|_| ())
                .map_err(|e| format!("Erro ao importar dados: {}", e))
        };
        conn.execute_batch("BEGIN TRANSACTION").map_err(|e|e.to_string())?;
        let result=(||{
            if run_in_source {with_default_catalog(&conn,&alias,run)?;} else {run(&conn)?;}
            crate::engine::duckdb_store::build_table_payload_unversioned(&conn,&safe_name,target_table_name)
        })();
        match result {
            Ok(payload)=>{
                if let Err(e)=conn.execute_batch("COMMIT"){let _=conn.execute_batch("ROLLBACK");return Err(e.to_string());}
                crate::engine::duckdb_store::bump_table_version(&safe_name);
                Ok(payload)
            },
            Err(e)=>{let _=conn.execute_batch("ROLLBACK");Err(e)}
        }
    }

    pub fn disconnect(&self, db: &DuckDbStore, connection_id: &str) -> Result<(), String> {
        let (alias, kind) = self.get_alias(connection_id)?;
        if kind != ConnectorKind::ParquetGlob {
            let conn = db
                .connection()
                .lock()
                .map_err(|_| "Lock DuckDB corrompido".to_string())?;
            let _ = conn.execute(&format!("DETACH {}", quote_ident(&alias)), []);
            let _ = conn.execute_batch(&format!(
                "DROP TEMPORARY SECRET IF EXISTS {}",
                quote_ident(&super::config::secret_name_for(&alias))
            ));
        }
        let mut map = self
            .connections
            .lock()
            .map_err(|_| "Lock de conexões corrompido".to_string())?;
        map.remove(connection_id);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub enum ImportSource {
    Table { schema: String, table: String },
    Sql(String),
}

fn current_catalog(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT current_database()", [], |r| r.get(0))
        .map_err(|e| format!("Erro ao ler catálogo atual: {}", e))
}

/// Executa `f` com `alias` como catálogo padrão e sempre restaura o anterior,
/// inclusive em caso de erro (a conexão DuckDB é compartilhada pelo app).
fn with_default_catalog<T>(
    conn: &Connection,
    alias: &str,
    f: impl FnOnce(&Connection) -> Result<T, String>,
) -> Result<T, String> {
    let previous = current_catalog(conn)?;
    conn.execute_batch(&format!("USE {}", quote_ident(alias)))
        .map_err(|e| format!("Erro ao selecionar o banco conectado: {}", e))?;
    let out = f(conn);
    let restored = conn.execute_batch(&format!("USE {}", quote_ident(&previous)));
    match (out, restored) {
        (Ok(v), Ok(())) => Ok(v),
        (Err(e), _) => Err(e),
        (Ok(_), Err(e)) => Err(format!("Erro ao restaurar o catálogo do app: {}", e)),
    }
}

fn install_and_load_extension(conn: &Connection, extension: &str) -> Result<(), String> {
    // INSTALL faz download de extensions.duckdb.org na primeira vez e é
    // idempotente; requer rede. LOAD é necessário mesmo se já instalada.
    conn.execute(&format!("INSTALL {}", extension), [])
        .map_err(|e| {
            format!(
                "Falha ao instalar extensão DuckDB '{}' (requer acesso à rede \
                 extensions.duckdb.org na primeira execução): {}",
                extension, e
            )
        })?;
    conn.execute(&format!("LOAD {}", extension), [])
        .map_err(|e| format!("Falha ao carregar extensão DuckDB '{}': {}", extension, e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DuckDbStore;

    /// Cria um arquivo `.duckdb` em disco (não requer rede/extensão: o tipo
    /// `DuckdbFile` não declara `required_extension`) com uma tabela
    /// `clientes(id, nome)` e duas linhas, para testar `connect`/`list_*`/
    /// `preview_table`/`import_table` sem depender de rede.
    fn make_fixture_duckdb_file() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fixture.duckdb");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE clientes(id INTEGER, nome VARCHAR); \
                 INSERT INTO clientes VALUES (1, 'Ana'), (2, 'Bia');",
            )
            .unwrap();
        }
        (dir, path)
    }

    #[test]
    fn connect_duckdbfile_lists_schema_and_table_and_previews_rows() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let cfg = ConnectorConfig::DuckdbFile {
            path: fixture.to_string_lossy().into_owned(),
        };
        let info = mgr.connect(&app_db, cfg).unwrap();
        assert_eq!(info.kind, ConnectorKind::DuckdbFile);

        let schemas = mgr.list_schemas(&app_db, &info.connection_id).unwrap();
        assert!(schemas.iter().any(|s| s.name == "main"));

        let tables = mgr.list_tables(&app_db, &info.connection_id, Some("main")).unwrap();
        assert!(tables.iter().any(|t| t.schema == "main" && t.name == "clientes"));

        let preview = mgr.preview_table(&app_db, &info.connection_id, "main", "clientes", 10).unwrap();
        assert_eq!(preview.row_count, 2);
        assert!(preview.columns.contains(&"nome".to_string()));

        mgr.disconnect(&app_db, &info.connection_id).unwrap();
        // Depois de desconectar, a conexão não existe mais.
        assert!(mgr.list_schemas(&app_db, &info.connection_id).is_err());
    }

    #[test]
    fn preview_table_rejects_table_not_in_catalog() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let info = mgr
            .connect(
                &app_db,
                ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() },
            )
            .unwrap();
        let err = mgr
            .preview_table(&app_db, &info.connection_id, "main", "nao_existe", 10)
            .unwrap_err();
        assert!(err.contains("não encontrada"));
    }

    #[test]
    fn query_preview_runs_arbitrary_readonly_sql_against_the_attached_catalog() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let info = mgr
            .connect(
                &app_db,
                ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() },
            )
            .unwrap();
        let res = mgr
            .query_preview(&app_db, &info.connection_id, "SELECT COUNT(*) AS n FROM clientes", 10)
            .unwrap();
        assert_eq!(res.row_count, 1);
        assert_eq!(res.rows[0]["n"], serde_json::json!(2));
        let typed=mgr.query_preview_typed(&app_db,&info.connection_id,"SELECT 9007199254740993::BIGINT AS n, NULL::VARCHAR AS missing, '' AS empty FROM clientes",1).unwrap();
        assert_eq!(typed.rows,vec![vec![Some("9007199254740993".into()),None,Some(std::string::String::new())]]);
        assert!(mgr.query_preview_typed(&app_db,&info.connection_id,"SELECT 1; SELECT 2",10).is_err());
        let params=crate::engine::typed_sql::bind_preview_parameters(&[
            crate::engine::typed_sql::PreviewParameter::Integer("9007199254740993".into()),
            crate::engine::typed_sql::PreviewParameter::Text("quote ' and semicolon ;".into()),
            crate::engine::typed_sql::PreviewParameter::Null,
        ]).unwrap();
        let bound=mgr.query_preview_bound(&app_db,&info.connection_id,"SELECT CAST($1 AS BIGINT), CAST($2 AS VARCHAR), CAST($3 AS VARCHAR) FROM clientes",1,&params).unwrap();
        assert_eq!(bound.rows,vec![vec![Some("9007199254740993".into()),Some("quote ' and semicolon ;".into()),None]]);
        assert!(mgr.query_preview_bound(&app_db,&info.connection_id,"SELECT $1; SELECT $2",1,&params).is_err());
    }

    #[test]
    fn import_table_by_schema_and_table_materializes_into_app_catalog() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let info = mgr
            .connect(
                &app_db,
                ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() },
            )
            .unwrap();
        let payload = mgr
            .import_table(
                &app_db,
                &info.connection_id,
                ImportSource::Table { schema: "main".to_string(), table: "clientes".to_string() },
                "Clientes Importados",
            )
            .unwrap();
        assert_eq!(payload.original_name, "Clientes Importados");
        assert_eq!(payload.columns.len(), 2);
    }

    #[test]
    fn import_table_by_sql_runs_in_the_source_catalog_and_restores_it() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let info = mgr
            .connect(
                &app_db,
                ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() },
            )
            .unwrap();
        let payload = mgr
            .import_table(
                &app_db,
                &info.connection_id,
                ImportSource::Sql("SELECT * FROM clientes WHERE id = 1".to_string()),
                "Um Cliente",
            )
            .unwrap();
        assert_eq!(payload.columns.len(), 2);
        // A conexão continua usável depois do USE/restore em with_default_catalog.
        let again = mgr
            .query_preview(&app_db, &info.connection_id, "SELECT 1 AS ok", 1)
            .unwrap();
        assert_eq!(again.rows[0]["ok"], serde_json::json!(1));
    }

    #[test]
    fn bound_import_refresh_and_failed_binding_are_atomic() {
        use duckdb::types::Value;
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let cfg = ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() };
        let info = mgr.connect(&app_db, cfg.clone()).unwrap();
        let query = "SELECT id, CAST($2 AS VARCHAR) AS label, CAST($3 AS BIGINT) AS exact FROM clientes WHERE id = CAST($1 AS INTEGER)";
        let source = || ImportSource::Sql(query.into());
        let params = [Value::BigInt(1), Value::Text("a'; DROP TABLE clientes; --".into()), Value::BigInt(9007199254740993)];
        let name = "bound_import";
        let imported = mgr.import_table_bound(&app_db, &info.connection_id, source(), name, &params).unwrap();
        assert_eq!(imported.total_rows, 1);
        mgr.disconnect(&app_db, &info.connection_id).unwrap();
        let info = mgr.connect(&app_db, cfg).unwrap();
        let next = [Value::BigInt(2), Value::Text("refreshed".into()), Value::BigInt(9007199254740995)];
        mgr.import_table_bound(&app_db, &info.connection_id, source(), name, &next).unwrap();
        assert!(mgr.import_table_bound(&app_db, &info.connection_id, source(), name, &next[..1]).is_err());
        assert!(mgr.import_table_bound(&app_db, &info.connection_id, ImportSource::Sql("SELECT $1; DROP TABLE clientes".into()), name, &next[..1]).is_err());
        let conn = app_db.connection().lock().unwrap();
        let row: (i64, String, i64) = conn.query_row("SELECT id,label,exact FROM bound_import", [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(row,(2,"refreshed".into(),9007199254740995));
    }

    #[test]
    fn import_table_rejects_unknown_table() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let (_guard, fixture) = make_fixture_duckdb_file();
        let mgr = ConnectionManager::new();
        let info = mgr
            .connect(
                &app_db,
                ConnectorConfig::DuckdbFile { path: fixture.to_string_lossy().into_owned() },
            )
            .unwrap();
        let err = mgr
            .import_table(
                &app_db,
                &info.connection_id,
                ImportSource::Table { schema: "main".to_string(), table: "fantasma".to_string() },
                "x",
            )
            .unwrap_err();
        assert!(err.contains("não encontrada"));
    }

    #[test]
    fn operations_on_unknown_connection_id_report_a_clear_error_not_a_panic() {
        let app_db = DuckDbStore::new_in_memory().unwrap();
        let mgr = ConnectionManager::new();
        assert!(mgr.list_schemas(&app_db, "ghost").is_err());
        assert!(mgr.list_tables(&app_db, "ghost", None).is_err());
        assert!(mgr.preview_table(&app_db, "ghost", "main", "t", 10).is_err());
        assert!(mgr.query_preview(&app_db, "ghost", "SELECT 1", 10).is_err());
        assert!(mgr.disconnect(&app_db, "ghost").is_err());
        assert!(mgr
            .import_table(&app_db, "ghost", ImportSource::Sql("SELECT 1".into()), "x")
            .is_err());
    }
}
