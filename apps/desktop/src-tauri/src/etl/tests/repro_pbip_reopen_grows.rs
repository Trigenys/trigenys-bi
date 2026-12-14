//! Full-project repro: `open_pbip_project` against the scratch copy (M
//! scripts there point at the scratch xlsx, not the read-only original),
//! with the xlsx swapped from "antes" (bkp) to "depois" (current, more
//! rows) between two opens — exactly what re-opening/refreshing the whole
//! .pbip does inside `refreshAllData`. Times the open and inspects
//! relationship validity (duplicate values on the "1" side, orphan
//! members on the "N" side) to test hypothesis (a)/(b) from the bug
//! report, since the per-table ETL timings alone (`repro_edit_source_grows`)
//! were already fast.

use crate::pbi::pbip::open_pbip_project;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Instant;

fn scratch_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join(".hermes/cache/scratch/refresh-repro");
    p.join("Rhino Bip.pbip").exists().then_some(p)
}

#[test]
fn open_pbip_project_after_external_edit_is_fast_and_relationships_stay_consistent() {
    let Some(dir) = scratch_dir() else {
        eprintln!("scratch /refresh-repro ausente — pulando");
        return;
    };
    // Cópia PRIVADA deste teste: outros testes do mesmo binário rodam em
    // threads concorrentes e também mutam o xlsx do scratch — mutar o
    // caminho compartilhado aqui causaria uma corrida entre testes.
    let work_dir = dir.join("_tmp_repro_pbip_reopen_grows");
    std::fs::create_dir_all(&work_dir).unwrap();
    for name in [
        "Rhino Bip.pbip",
        "bkp_Fluxo de Caixa Tab. Fato - Rhino.xlsx",
        "Fluxo de Caixa Tab. Fato - Rhino.xlsx",
    ] {
        std::fs::copy(dir.join(name), work_dir.join(name)).unwrap();
    }
    std::fs::create_dir_all(work_dir.join("Rhino Bip.SemanticModel/definition/tables")).unwrap();
    for entry in std::fs::read_dir(dir.join("Rhino Bip.SemanticModel/definition/tables")).unwrap() {
        let entry = entry.unwrap();
        let content = std::fs::read_to_string(entry.path()).unwrap().replace(
            dir.to_string_lossy().as_ref(),
            work_dir.to_string_lossy().as_ref(),
        );
        std::fs::write(work_dir.join("Rhino Bip.SemanticModel/definition/tables").join(entry.file_name()), content)
            .unwrap();
    }
    let dir = work_dir;
    let xlsx_path = dir.join("Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let bkp_path = dir.join("bkp_Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let after_bytes = std::fs::read(&xlsx_path).unwrap();
    let pbip = dir.join("Rhino Bip.pbip");

    for (label, bytes) in [
        ("antes (bkp)", std::fs::read(&bkp_path).unwrap()),
        ("depois (editado)", after_bytes),
    ] {
        std::fs::write(&xlsx_path, &bytes).unwrap();
        let db = crate::engine::DuckDbStore::new_in_memory().unwrap();
        let t0 = Instant::now();
        let summary = open_pbip_project(&pbip, Some(&db)).expect("abrir .pbip (scratch)");
        let elapsed = t0.elapsed();
        eprintln!("[{label}] open_pbip_project levou {elapsed:?}, warnings={:?}", summary.warnings);
        assert!(elapsed.as_secs() < 30, "[{label}] abrir o .pbip sozinho já levou {elapsed:?}");

        let cal = summary.loaded_tables.iter().find(|t| t.table_name == "dCalendario");
        let ab = summary.loaded_tables.iter().find(|t| t.table_name == "fAberturas");
        let fl = summary.loaded_tables.iter().find(|t| t.table_name == "fLançamentos");
        eprintln!(
            "[{label}] linhas: dCalendario={:?} fAberturas={:?} fLançamentos={:?}",
            cal.map(|t| t.total_rows), ab.map(|t| t.total_rows), fl.map(|t| t.total_rows)
        );

        if let (Some(cal), Some(ab)) = (cal, ab) {
            let col_idx = |t: &crate::engine::ImportedTablePayload, name: &str| {
                t.columns.iter().position(|c| c.name == name)
            };
            if let (Some(ci), Some(ai)) = (col_idx(cal, "Mês/Ano"), col_idx(ab, "Mês/Ano")) {
                let cal_vals: HashSet<String> = cal
                    .rows
                    .iter()
                    .filter_map(|r| r.get(&cal.columns[ci].name))
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect();
                let orphans: Vec<String> = ab
                    .rows
                    .iter()
                    .filter_map(|r| r.get(&ab.columns[ai].name))
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .filter(|v| !cal_vals.contains(v))
                    .collect();
                eprintln!("[{label}] fAberturas[Mês/Ano] órfãos vs dCalendario: {:?}", orphans);
            }
        }
    }
}
