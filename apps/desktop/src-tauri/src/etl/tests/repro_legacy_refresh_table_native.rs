//! Repro variant for the REALISTIC trigger: Luis clicks "Atualizar" (aba
//! Início) WITHOUT ever having opened the Power Query editor for the
//! fact tables. In that case `appliedSteps[tableId]` is still empty
//! (`ensureQuery` is only called lazily when the editor opens), so
//! `hasEtlQuery` is false and `refreshAllData` takes the OTHER branch:
//! `refreshTableNative` (`refresh_single_table` in Rust), not
//! `refreshEtlTable`/`etl_apply_impl` (already proven fast in
//! `repro_edit_source_grows.rs`). Times that exact path across the
//! "antes"/"depois" xlsx swap.

use crate::pbi::m_loader::{refresh_single_table, RefreshTableRequest};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn scratch_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join(".hermes/cache/scratch/refresh-repro");
    p.join("Rhino Bip.pbip").exists().then_some(p)
}

fn m_script_of(dir: &Path, table: &str) -> String {
    std::fs::read_to_string(dir.join(format!("Rhino Bip.SemanticModel/definition/tables/{table}.tmdl")))
        .unwrap()
        .lines()
        .skip_while(|l| !l.trim_start().starts_with("let"))
        .take_while(|l| !l.trim_start().starts_with("annotation"))
        .map(|l| l.trim_start())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn refresh_table_native_legacy_path_stays_fast_after_external_edit() {
    let Some(dir) = scratch_dir() else {
        eprintln!("scratch /refresh-repro ausente — pulando");
        return;
    };
    // Cópia PRIVADA deste teste (ver mesmo comentário em
    // repro_edit_source_grows.rs / repro_pbip_reopen_grows.rs): evita
    // corrida com os outros testes que também mutam o xlsx do scratch.
    let work_dir = dir.join("_tmp_repro_legacy_refresh_table_native");
    std::fs::create_dir_all(&work_dir).unwrap();
    let xlsx_path = work_dir.join("Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let bkp_path = dir.join("bkp_Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let after_bytes = std::fs::read(dir.join("Fluxo de Caixa Tab. Fato - Rhino.xlsx")).unwrap();

    for (label, bytes) in [
        ("antes (bkp)", std::fs::read(&bkp_path).unwrap()),
        ("depois (editado)", after_bytes),
    ] {
        std::fs::write(&xlsx_path, &bytes).unwrap();
        let db = crate::engine::DuckDbStore::new_in_memory().unwrap();
        for (table, sheet) in [("fAberturas", "Aberturas do Mês"), ("fLançamentos", "Fato")] {
            let m_script = m_script_of(&dir, table);
            let req: RefreshTableRequest = serde_json::from_value(serde_json::json!({
                "tableName": table,
                "sourceType": "xlsx",
                "filePath": xlsx_path.to_string_lossy(),
                "sheetName": sheet,
                "mScript": m_script,
                "pbipRoot": dir.to_string_lossy(),
            }))
            .unwrap();
            let t0 = Instant::now();
            let payload = refresh_single_table(&req, &db).expect("refresh_single_table");
            let elapsed = t0.elapsed();
            eprintln!("[{label}] refresh_single_table({table}) -> {} linhas em {elapsed:?}", payload.total_rows);
            assert!(elapsed.as_secs() < 30, "[{label}] {table}: refresh_single_table levou {elapsed:?}");
        }
    }
}
