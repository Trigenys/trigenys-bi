//! Repro of Luis's "Atualizar" infinite spinner: edit the source xlsx
//! OUTSIDE the app (append rows to Fato/fAberturas) while the project is
//! open, then click "Atualizar" (refreshAllData). Exercises exactly the
//! same backend calls the frontend makes per ETL table
//! (`etlLoadRaw` + `etlApply` == `etl_load_raw_impl` + `etl_apply_impl`,
//! wired through `refreshEtlTable`), against copies of the user's real
//! "before" (bkp_) and "after" (current) xlsx files, timing every step so
//! a hang/blowup shows up as a number instead of "it just doesn't return".
//!
//! Runs only against the scratch copy under
//! `$HOME/.hermes/cache/scratch/refresh-repro` (never the read-only
//! `~/Documents/Power BI/Rhino`); skipped (returns early) if that copy is
//! absent, same convention as `rhino.rs`/`repro_refresh.rs`.

use crate::engine::DuckDbStore;
use crate::etl::commands::{etl_apply_impl, etl_from_m_impl, etl_load_raw_impl};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn scratch_dir() -> Option<PathBuf> {
    let home = std::env::var("HOME").ok()?;
    let p = PathBuf::from(home).join(".hermes/cache/scratch/refresh-repro");
    p.join("Rhino Bip.pbip").exists().then_some(p)
}

fn m_script_of(dir: &Path, table: &str) -> String {
    let tm = std::fs::read_to_string(
        dir.join(format!("Rhino Bip.SemanticModel/definition/tables/{table}.tmdl")),
    )
    .unwrap();
    let start = tm.find("let").unwrap();
    let end = tm.find("annotation PBI_NavigationStepName").unwrap_or(tm.len());
    tm[start..end]
        .lines()
        .map(|l| l.trim_start_matches('\t'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Refreshes one ETL table exactly like the frontend's `refreshEtlTable`:
/// `etlLoadRaw` (re-read source) then `etlApply` (re-run steps), timing
/// each half separately so a stall is attributable to a step.
fn refresh_etl_table_like_frontend(
    db: &DuckDbStore,
    table: &str,
    m_script: &str,
    xlsx_path: &Path,
) -> (usize, std::time::Duration, std::time::Duration) {
    let parsed = etl_from_m_impl(table, m_script).unwrap();
    let mut q = parsed.query;
    q.source.path = Some(xlsx_path.to_string_lossy().to_string());

    let t0 = Instant::now();
    etl_load_raw_impl(db, &q.name, &q.source, None).unwrap();
    let load_raw_elapsed = t0.elapsed();

    let t1 = Instant::now();
    let payload = etl_apply_impl(db, &q, table).unwrap();
    let apply_elapsed = t1.elapsed();

    (payload.total_rows, load_raw_elapsed, apply_elapsed)
}

#[test]
fn refresh_after_external_xlsx_edit_grows_rows_and_completes_fast() {
    let Some(dir) = scratch_dir() else {
        eprintln!("scratch /refresh-repro ausente — pulando (copie os arquivos do Luis primeiro)");
        return;
    };
    let bkp_path = dir.join("bkp_Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let depois_path = dir.join("Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    assert!(bkp_path.exists() && depois_path.exists(), "variantes do xlsx ausentes no scratch");

    // Cópia PRIVADA deste teste (nome só seu, numa pasta própria): outros
    // testes Rust do mesmo binário também leem/escrevem o xlsx do scratch
    // em paralelo (`cargo test` roda testes em threads concorrentes por
    // padrão) — mutar o caminho compartilhado aqui corromperia/pisaria no
    // estado de `repro_pbip_reopen_grows`/`repro_legacy_refresh_table_native`
    // e vice-versa. O conteúdo ainda vem dos arquivos REAIS do Luis.
    let work_dir = dir.join("_tmp_repro_edit_source_grows");
    std::fs::create_dir_all(&work_dir).unwrap();
    let xlsx_path = work_dir.join("Fluxo de Caixa Tab. Fato - Rhino.xlsx");
    let after_bytes = std::fs::read(&depois_path).unwrap();
    let db = DuckDbStore::new_in_memory().unwrap();

    // ---- 1) Estado "antes": projeto aberto com o xlsx BKP (versão anterior).
    std::fs::copy(&bkp_path, &xlsx_path).unwrap();
    let mut before = Vec::new();
    for table in ["dCategorias", "fAberturas", "fLançamentos"] {
        let m = m_script_of(&dir, table);
        let (rows, t_raw, t_apply) = refresh_etl_table_like_frontend(&db, table, &m, &xlsx_path);
        eprintln!("[antes] {table}: {rows} linhas (raw={t_raw:?}, apply={t_apply:?})");
        before.push((table, rows));
    }

    // ---- 2) O Luis edita o xlsx FORA do app (mesmo caminho, mais linhas) —
    //         simulado reescrevendo o MESMO caminho com os bytes "depois".
    std::fs::write(&xlsx_path, &after_bytes).unwrap();

    let mut after = Vec::new();
    let mut max_step = std::time::Duration::ZERO;
    for table in ["dCategorias", "fAberturas", "fLançamentos"] {
        let m = m_script_of(&dir, table);
        let (rows, t_raw, t_apply) = refresh_etl_table_like_frontend(&db, table, &m, &xlsx_path);
        eprintln!("[depois] {table}: {rows} linhas (raw={t_raw:?}, apply={t_apply:?})");
        after.push((table, rows));
        max_step = max_step.max(t_raw).max(t_apply);
    }

    // Nunca deve demorar perto do teto global (nem do novo, de 2 min) só
    // porque o arquivo cresceu algumas centenas de linhas.
    assert!(
        max_step.as_secs() < 30,
        "uma etapa do refresh demorou {max_step:?} — isso sozinho já explicaria o spinner eterno"
    );

    for ((t1, r1), (t2, r2)) in before.iter().zip(after.iter()) {
        assert_eq!(t1, t2);
        eprintln!("{t1}: {r1} -> {r2}");
    }
    // Valores reais lidos pelo motor ETL (planilha menos cabeçalho/linha em
    // branco final): 1 a menos que a contagem "humana" do Excel citada no
    // relatório do Luis (1416/9), mas o crescimento (fLançamentos +282,
    // fAberturas +1) é exatamente o mesmo.
    let fl_before = before.iter().find(|(t, _)| *t == "fLançamentos").unwrap().1;
    let ab_before = before.iter().find(|(t, _)| *t == "fAberturas").unwrap().1;
    let fl_after = after.iter().find(|(t, _)| *t == "fLançamentos").unwrap().1;
    let ab_after = after.iter().find(|(t, _)| *t == "fAberturas").unwrap().1;
    assert_eq!(fl_after, fl_before + 282, "fLançamentos devia crescer 282 linhas, {fl_before} -> {fl_after}");
    assert_eq!(ab_after, ab_before + 1, "fAberturas devia crescer 1 linha, {ab_before} -> {ab_after}");
}
