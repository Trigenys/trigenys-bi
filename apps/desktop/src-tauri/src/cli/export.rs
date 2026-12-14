//! `vetrobi export <projeto> --table T --format csv|xlsx|parquet -o arquivo`
//! — exporta os dados já carregados de uma tabela do projeto (via o mesmo
//! `open_pbip_project` usado por `refresh`/pela GUI), sem abrir janela.
//!
//! CSV e Parquet usam `COPY ... TO` nativo do DuckDB (streaming, sem passar
//! pelo heap do processo). XLSX não tem equivalente no DuckDB embutido, por
//! isso lê as linhas via `query_sql` e escreve com `rust_xlsxwriter` — ver
//! `Cargo.toml` para a justificativa da dependência nova.

use crate::engine::DuckDbStore;
use crate::pbi::pbip::open_pbip_project;
use clap::ValueEnum;
use rust_xlsxwriter::Workbook;
use serde_json::Value as JsonValue;
use std::path::Path;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ExportFormat {
    Csv,
    Xlsx,
    Parquet,
}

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

    match format {
        ExportFormat::Csv => export_via_copy(&db, duckdb_table, output, "FORMAT CSV, HEADER"),
        ExportFormat::Parquet => export_via_copy(&db, duckdb_table, output, "FORMAT PARQUET"),
        ExportFormat::Xlsx => export_xlsx(&db, duckdb_table, output),
    }
}

fn export_via_copy(db: &DuckDbStore, duckdb_table: &str, output: &Path, options: &str) -> Result<usize, String> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("falha ao criar '{}': {e}", parent.display()))?;
        }
    }
    let count = row_count(db, duckdb_table)?;
    let sql = format!(
        "COPY (SELECT * FROM \"{}\") TO '{}' ({})",
        duckdb_table.replace('"', "\"\""),
        output.display().to_string().replace('\'', "''"),
        options
    );
    db.query_sql(&sql)?;
    Ok(count)
}

fn row_count(db: &DuckDbStore, duckdb_table: &str) -> Result<usize, String> {
    let res = db.query_sql(&format!(
        "SELECT count(*) AS n FROM \"{}\"",
        duckdb_table.replace('"', "\"\"")
    ))?;
    Ok(res.rows.first().and_then(|r| r.get("n")).and_then(|v| v.as_u64()).unwrap_or(0) as usize)
}

fn export_xlsx(db: &DuckDbStore, duckdb_table: &str, output: &Path) -> Result<usize, String> {
    if let Some(parent) = output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| format!("falha ao criar '{}': {e}", parent.display()))?;
        }
    }
    let data = db.query_sql(&format!("SELECT * FROM \"{}\"", duckdb_table.replace('"', "\"\"")))?;

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    for (col_idx, col_name) in data.columns.iter().enumerate() {
        sheet
            .write_string(0, col_idx as u16, col_name)
            .map_err(|e| format!("falha ao escrever cabeçalho xlsx: {e}"))?;
    }
    for (row_idx, row) in data.rows.iter().enumerate() {
        for (col_idx, col_name) in data.columns.iter().enumerate() {
            let cell_row = (row_idx + 1) as u32;
            let cell_col = col_idx as u16;
            match row.get(col_name) {
                Some(JsonValue::Number(n)) => {
                    let v = n.as_f64().unwrap_or(0.0);
                    sheet
                        .write_number(cell_row, cell_col, v)
                        .map_err(|e| format!("falha ao escrever célula xlsx: {e}"))?;
                }
                Some(JsonValue::Bool(b)) => {
                    sheet
                        .write_boolean(cell_row, cell_col, *b)
                        .map_err(|e| format!("falha ao escrever célula xlsx: {e}"))?;
                }
                Some(JsonValue::Null) | None => {}
                Some(other) => {
                    let text = match other {
                        JsonValue::String(s) => s.clone(),
                        _ => other.to_string(),
                    };
                    sheet
                        .write_string(cell_row, cell_col, &text)
                        .map_err(|e| format!("falha ao escrever célula xlsx: {e}"))?;
                }
            }
        }
    }
    workbook
        .save(output)
        .map_err(|e| format!("falha ao gravar '{}': {e}", output.display()))?;
    Ok(data.rows.len())
}
