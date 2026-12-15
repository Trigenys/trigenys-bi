//! Shared native table export for the CLI and desktop.
use crate::engine::DuckDbStore;
use crate::pbi::pbip::open_pbip_project;
use crate::export::export_native_table;
pub use crate::export::NativeTableExportFormat as ExportFormat;
use std::path::Path;


/// Carrega o projeto e exporta `table` para `output` no `format` pedido.
/// Devolve o número de linhas exportadas.
pub fn run(project: &Path, table: &str, format: ExportFormat, output: &Path) -> Result<usize, String> {
    if !project.exists() {
        return Err(format!("projeto '{}' não encontrado.", project.display()));
    }
    let db = DuckDbStore::new_in_memory()?;
    let summary = open_pbip_project(project, Some(&db))?;

    let loaded = summary
        .loaded_tables
        .iter()
        .find(|t| t.table_name.eq_ignore_ascii_case(table))
        .ok_or_else(|| {
            let names: Vec<&str> = summary.loaded_tables.iter().map(|t| t.table_name.as_str()).collect();
            format!("tabela '{table}' não encontrada ou sem dados carregados. Tabelas disponíveis: {names:?}")
        })?;
    let duckdb_table = &loaded.table_name;

    export_native_table(&db, duckdb_table, format, output)
}
