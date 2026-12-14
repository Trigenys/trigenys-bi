//! `vetrobi refresh <projeto.pbip>` — recarrega as fontes (CSV/Excel/M) e
//! reaplica as etapas do Power Query pelo mesmo caminho de produção do
//! comando Tauri `refresh_pbip_tables` (`pbi::pbip::open_pbip_project` com
//! um `DuckDbStore` novo), sem abrir janela.
//!
//! Decisão de escopo (ver relatório da Frente C): como o `.pbip` por si só
//! não carrega um `projectId` do VetroBI (esse campo vive só no JSON do
//! projeto salvo pela GUI, não no formato TMDL/PBIR padrão), `refresh` não
//! tenta gravar no cache colunar nativo de `project_store` (que é indexado
//! por `projectId`). Em vez disso grava um log estruturado
//! `<Projeto>.refresh.json` ao lado do `.pbip`, com uma linha por tabela
//! (linhas carregadas, colunas) e os avisos do carregamento — o suficiente
//! para scripts/cron detectarem falha (código de saída != 0) ou
//! regressão de contagem de linhas sem abrir o app.

use crate::engine::DuckDbStore;
use crate::pbi::pbip::open_pbip_project;
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
pub struct RefreshedTable {
    pub name: String,
    pub rows: usize,
    pub columns: usize,
    pub truncated: bool,
}

#[derive(Debug, Serialize)]
pub struct RefreshSummary {
    pub project: PathBuf,
    pub refreshed_at: String,
    pub tables: Vec<RefreshedTable>,
    pub warnings: Vec<String>,
}

pub fn run(project: &Path) -> Result<RefreshSummary, String> {
    if !project.exists() {
        return Err(format!("projeto '{}' não encontrado.", project.display()));
    }
    let db = DuckDbStore::new_in_memory()?;
    let result = open_pbip_project(project, Some(&db))?;

    let tables: Vec<RefreshedTable> = result
        .loaded_tables
        .iter()
        .map(|t| RefreshedTable {
            name: t.table_name.clone(),
            rows: t.total_rows,
            columns: t.columns.len(),
            truncated: t.truncated,
        })
        .collect();

    let summary = RefreshSummary {
        project: project.to_path_buf(),
        refreshed_at: chrono::Utc::now().to_rfc3339(),
        tables,
        warnings: result.warnings,
    };

    write_refresh_log(project, &summary)?;
    Ok(summary)
}

fn write_refresh_log(project: &Path, summary: &RefreshSummary) -> Result<(), String> {
    let log_path = log_path_for(project);
    let json = serde_json::to_string_pretty(summary)
        .map_err(|e| format!("falha ao serializar o log de refresh: {e}"))?;
    std::fs::write(&log_path, json)
        .map_err(|e| format!("falha ao gravar '{}': {e}", log_path.display()))
}

fn log_path_for(project: &Path) -> PathBuf {
    let dir = project.parent().unwrap_or_else(|| Path::new("."));
    let stem = project.file_stem().and_then(|s| s.to_str()).unwrap_or("projeto");
    dir.join(format!("{stem}.refresh.json"))
}

pub fn print_summary(summary: &RefreshSummary) {
    println!(
        "Atualizado '{}' em {} — {} tabela(s):",
        summary.project.display(),
        summary.refreshed_at,
        summary.tables.len()
    );
    for t in &summary.tables {
        println!(
            "  - {}: {} linha(s), {} coluna(s){}",
            t.name,
            t.rows,
            t.columns,
            if t.truncated { " (amostra truncada)" } else { "" }
        );
    }
    for w in &summary.warnings {
        eprintln!("aviso: {w}");
    }
    println!("Log: {}", log_path_for(&summary.project).display());
}
