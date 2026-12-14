//! `vetrobi query <projeto> --dax "EVALUATE …" --format csv|json` — roda
//! uma consulta DAX Query View contra o projeto, sem abrir janela.
//!
//! Monta o `DaxModel` exatamente como a GUI faz ao abrir um `.pbip`
//! (`open_pbip_project` → `load_table_from_duckdb` por tabela carregada →
//! `DaxModel::sync_from_payload_with_duckdb`) — o mesmo caminho que
//! `src-tauri/src/dax/query_view/tests_real_rhino.rs` (Frente B) usa para
//! testar contra o Rhino de verdade; replicado aqui (não importado de lá,
//! que é módulo de teste) só chamando API pública de `dax`/`pbi`, sem
//! tocar nos arquivos dessas frentes.

use crate::dax::duckdb_load::load_table_from_duckdb;
use crate::dax::query_view::{execute_query, DaxQueryOptions};
use crate::dax::{DaxMeasureInput, DaxModel, DaxModelSyncPayload, DaxRelationshipInput, DaxTableInput};
use crate::engine::DuckDbStore;
use crate::pbi::pbip::open_pbip_project;
use clap::ValueEnum;
use std::collections::HashMap;
use std::path::Path;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum QueryFormat {
    Csv,
    Json,
}

const DEFAULT_ROW_LIMIT: usize = 1_000_000;

/// Abre `project`, monta o `DaxModel` com os dados carregados e devolve o
/// par `(model, db)` — `db` precisa continuar vivo enquanto `model` for
/// usado (as colunas pushdown apontam para as tabelas DuckDB nele).
pub fn load_model_from_pbip(project: &Path) -> Result<(DaxModel, DuckDbStore), String> {
    if !project.exists() {
        return Err(format!("projeto '{}' não encontrado.", project.display()));
    }
    let db = DuckDbStore::new_in_memory()?;
    let summary = open_pbip_project(project, Some(&db))?;

    let mut tables = Vec::new();
    let mut measures = Vec::new();
    for t in &summary.tables {
        for meas in &t.measures {
            measures.push(DaxMeasureInput {
                name: meas.name.clone(),
                table_name: t.name.clone(),
                formula: meas.expression.clone(),
                format_string: meas.format_string.clone(),
            });
        }
    }

    let mut freshly = HashMap::new();
    for lt in &summary.loaded_tables {
        let col_types: Vec<Option<String>> = lt.columns.iter().map(|c| Some(c.data_type.clone())).collect();
        let duckdb_name = lt.table_name.clone();
        let data = {
            let conn = db
                .connection()
                .lock()
                .map_err(|_| "lock do DuckDB corrompido".to_string())?;
            load_table_from_duckdb(&conn, &duckdb_name, &col_types)
                .map_err(|e| format!("falha ao carregar '{duckdb_name}' do DuckDB: {e}"))?
        };
        freshly.insert(duckdb_name.to_lowercase(), (1u64, data));

        let column_format_strings: HashMap<String, String> = summary
            .tables
            .iter()
            .find(|tm| tm.name.eq_ignore_ascii_case(&lt.table_name))
            .map(|tm| {
                tm.columns
                    .iter()
                    .filter_map(|c| c.format_string.as_ref().map(|fs| (c.name.clone(), fs.clone())))
                    .collect()
            })
            .unwrap_or_default();

        tables.push(DaxTableInput {
            calculation_group: None,
            name: lt.table_name.clone(),
            columns: vec![],
            rows: vec![],
            column_types: col_types,
            duckdb_table: Some(duckdb_name),
            column_format_strings,
            ..Default::default()
        });
    }

    let relationships: Vec<DaxRelationshipInput> = summary
        .relationships
        .iter()
        .map(|r| DaxRelationshipInput {
            from_table: r.from_table.clone(),
            from_column: r.from_column.clone(),
            to_table: r.to_table.clone(),
            to_column: r.to_column.clone(),
            cross_filter_direction: r.cross_filter_direction.clone(),
            is_active: r.is_active,
            cardinality: r.cardinality.clone(),
        })
        .collect();

    let mut model = DaxModel::new();
    model.sync_from_payload_with_duckdb(DaxModelSyncPayload {
        tables,
        relationships,
        measures,
        // UDF library from `functions.tmdl`, same as `open_pbip_project` in
        // lib.rs, so `vetrobi query` can call the model's UDFs.
        functions: summary
            .functions
            .iter()
            .map(|f| crate::dax::DaxUdfInput { name: f.name.clone(), params: f.params.clone(), body: f.body.clone() })
            .collect(),
    }, freshly);
    Ok((model, db))
}

pub fn run(project: &Path, dax: &str, format: QueryFormat, row_limit: Option<usize>) -> Result<String, String> {
    let (model, _db) = load_model_from_pbip(project)?;
    let opts = DaxQueryOptions { row_limit: Some(row_limit.unwrap_or(DEFAULT_ROW_LIMIT)) };
    let result = execute_query(&model, dax, &opts);

    if let Some(err) = &result.error {
        return Err(format!("consulta DAX inválida (linha {}, coluna {}): {}", err.line, err.column, err.message));
    }

    match format {
        QueryFormat::Csv => Ok(format_csv(&result)),
        QueryFormat::Json => format_json(&result),
    }
}

fn format_csv(result: &crate::dax::query_view::DaxQueryExecuteResult) -> String {
    let Some(rs) = result.result_sets.first() else {
        return String::new();
    };
    let mut out = String::new();
    let header: Vec<String> = rs.columns.iter().map(|c| csv_escape(&c.name)).collect();
    out.push_str(&header.join(","));
    out.push('\n');
    for row in &rs.display_rows {
        let line: Vec<String> = row.iter().map(|v| csv_escape(v)).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

fn csv_escape(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn format_json(result: &crate::dax::query_view::DaxQueryExecuteResult) -> Result<String, String> {
    serde_json::to_string_pretty(&result.result_sets).map_err(|e| format!("falha ao serializar JSON: {e}"))
}
