//! Testes da Frente C: parsing de argumentos (`dispatch`) e cada
//! subcomando (`refresh`, `export`, `query`), com um `.pbip` mínimo
//! construído no teste (mesmo padrão de `pbi::pbip::tests` /
//! `pbi::pbip_writer::tests` — não há `.pbip` binário versionado no repo).
//! Mais um teste `#[ignore]`d contra a cópia do Rhino (ver
//! `tests/README` / `docs/CLI.md`): `query` devolvendo o Faturamento de
//! 2026 = 1021266.2.

use super::*;
use std::fs;
use tempfile::tempdir;

/// Monta um projeto `.pbip` mínimo em `dir`: uma tabela `Vendas` (Produto
/// texto, Valor número) carregada de um CSV via `Csv.Document(File.Contents(...))`
/// — a mesma forma de M que o Power BI gera para "Importar de CSV", já
/// suportada por `pbi::m_loader`/`etl::m_from`. Soma de `Valor` = 6000.
fn build_test_pbip(dir: &std::path::Path) -> std::path::PathBuf {
    let csv_path = dir.join("Vendas.csv");
    fs::write(&csv_path, "Produto,Valor\nA,1000\nB,2000\nC,3000\n").unwrap();

    let pbip_path = dir.join("Teste.pbip");
    fs::write(
        &pbip_path,
        r#"{"version":"1.0","artifacts":[{"report":{"path":"Teste.Report"}},{"semanticModel":{"path":"Teste.SemanticModel"}}]}"#,
    )
    .unwrap();

    let tables_dir = dir.join("Teste.SemanticModel/definition/tables");
    fs::create_dir_all(&tables_dir).unwrap();
    let m = format!(
        "let\n    Source = Csv.Document(File.Contents(\"{}\"),[Delimiter=\",\", Columns=2, Encoding=65001, QuoteStyle=QuoteStyle.None]),\n    #\"Promoted Headers\" = Table.PromoteHeaders(Source, [PromoteAllScalars=true])\nin\n    #\"Promoted Headers\"",
        csv_path.to_string_lossy().replace('\\', "\\\\")
    );
    let tmdl = format!(
        "table Vendas\n\tmeasure Faturamento = SUM(Vendas[Valor])\n\tcolumn Produto\n\t\tdataType: string\n\tcolumn Valor\n\t\tdataType: double\n\tpartition Vendas = m\n\t\tmode: import\n\t\tsource =\n{}\n",
        m.lines().map(|l| format!("\t\t\t\t{l}\n")).collect::<String>()
    );
    fs::write(tables_dir.join("Vendas.tmdl"), tmdl).unwrap();

    pbip_path
}

// ------------------------------------------------------------------
// dispatch / parsing de argumentos
// ------------------------------------------------------------------

#[test]
fn dispatch_no_args_runs_gui() {
    assert!(matches!(dispatch(&[]), CliAction::RunGui));
}

#[test]
fn dispatch_file_path_runs_gui() {
    let args = vec!["/tmp/algum/Projeto.pbip".to_string()];
    assert!(matches!(dispatch(&args), CliAction::RunGui));
}

#[test]
fn dispatch_version_exits_zero() {
    let args = vec!["--version".to_string()];
    match dispatch(&args) {
        CliAction::Exit(code) => assert_eq!(code, 0),
        CliAction::RunGui => panic!("--version não deveria abrir a GUI"),
    }
}

#[test]
fn dispatch_help_exits_zero() {
    let args = vec!["--help".to_string()];
    match dispatch(&args) {
        CliAction::Exit(code) => assert_eq!(code, 0),
        CliAction::RunGui => panic!("--help não deveria abrir a GUI"),
    }
}

#[test]
fn dispatch_export_missing_required_args_exits_nonzero() {
    let args = vec!["export".to_string(), "/tmp/x.pbip".to_string()];
    match dispatch(&args) {
        CliAction::Exit(code) => assert_ne!(code, 0),
        CliAction::RunGui => panic!("export sem --table/--format/-o deveria falhar, não abrir GUI"),
    }
}

#[test]
fn dispatch_unknown_subcommand_like_flag_runs_gui() {
    // Qualquer coisa que não seja um subcomando reconhecido nem --version/--help
    // cai na GUI (ela valida o que fazer com o argumento).
    let args = vec!["--banana".to_string()];
    assert!(matches!(dispatch(&args), CliAction::RunGui));
}

// ------------------------------------------------------------------
// refresh
// ------------------------------------------------------------------

#[test]
fn refresh_project_not_found_errs() {
    let err = refresh::run(std::path::Path::new("/caminho/que/nao/existe.pbip")).unwrap_err();
    assert!(err.contains("não encontrado"), "{err}");
}

#[test]
fn refresh_loads_table_and_writes_log() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());

    let summary = refresh::run(&pbip).expect("refresh deveria funcionar");
    assert_eq!(summary.tables.len(), 1);
    assert_eq!(summary.tables[0].name, "Vendas");
    assert_eq!(summary.tables[0].rows, 3);

    let log_path = dir.path().join("Teste.refresh.json");
    assert!(log_path.is_file(), "refresh deveria gravar {}", log_path.display());
    let log: serde_json::Value = serde_json::from_str(&fs::read_to_string(&log_path).unwrap()).unwrap();
    assert_eq!(log["tables"][0]["rows"], 3);
}

// ------------------------------------------------------------------
// export
// ------------------------------------------------------------------

#[test]
fn export_csv_matches_row_count() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());
    let out = dir.path().join("saida.csv");

    let rows = export::run(&pbip, "Vendas", export::ExportFormat::Csv, &out).expect("export csv");
    assert_eq!(rows, 3);
    let content = fs::read_to_string(&out).unwrap();
    assert!(content.contains("Produto") && content.contains("Valor"));
    assert_eq!(content.lines().count(), 4, "cabeçalho + 3 linhas: {content}");
}

#[test]
fn export_parquet_writes_file() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());
    let out = dir.path().join("saida.parquet");

    let rows = export::run(&pbip, "Vendas", export::ExportFormat::Parquet, &out).expect("export parquet");
    assert_eq!(rows, 3);
    assert!(out.is_file());
    assert!(fs::metadata(&out).unwrap().len() > 0);
}

#[test]
fn export_xlsx_writes_file() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());
    let out = dir.path().join("saida.xlsx");

    let rows = export::run(&pbip, "Vendas", export::ExportFormat::Xlsx, &out).expect("export xlsx");
    assert_eq!(rows, 3);
    assert!(out.is_file());
    // Assinatura ZIP (xlsx é um .zip OOXML).
    let bytes = fs::read(&out).unwrap();
    assert_eq!(&bytes[0..2], b"PK");
}

#[test]
fn export_unknown_table_errs_with_available_names() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());
    let out = dir.path().join("saida.csv");

    let err = export::run(&pbip, "NaoExiste", export::ExportFormat::Csv, &out).unwrap_err();
    assert!(err.contains("Vendas"), "{err}");
}

// ------------------------------------------------------------------
// query
// ------------------------------------------------------------------

#[test]
fn query_csv_sums_faturamento() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());

    let out = query::run(&pbip, "EVALUATE ROW(\"T\", [Faturamento])", query::QueryFormat::Csv, None)
        .expect("query deveria funcionar");
    assert!(out.contains("6000"), "{out}");
}

#[test]
fn query_json_has_result_sets() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());

    let out = query::run(&pbip, "EVALUATE ROW(\"T\", [Faturamento])", query::QueryFormat::Json, None)
        .expect("query deveria funcionar");
    let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(parsed[0]["rowCount"].as_u64().unwrap() >= 1);
}

#[test]
fn query_invalid_dax_errs() {
    let dir = tempdir().unwrap();
    let pbip = build_test_pbip(dir.path());

    let err = query::run(&pbip, "ISTO NAO E DAX (((", query::QueryFormat::Csv, None).unwrap_err();
    assert!(err.contains("inválida"), "{err}");
}

// ------------------------------------------------------------------
// Rhino de verdade (cópia), #[ignore]d — ver docs/V013.md / docs/CLI.md.
// `cargo test --lib -- --ignored cli_rhino --nocapture`
// Set VETROBI_RHINO_COPY = caminho de uma cópia de "Rhino Bip.pbip".
// ------------------------------------------------------------------

#[test]
#[ignore]
fn cli_rhino_query_faturamento_2026() {
    let path = std::env::var("VETROBI_RHINO_COPY").expect("defina VETROBI_RHINO_COPY");
    let path = std::path::PathBuf::from(path);
    assert!(path.is_file(), "VETROBI_RHINO_COPY não aponta para um arquivo: {}", path.display());

    let out = query::run(
        &path,
        "EVALUATE SUMMARIZECOLUMNS(FILTER(VALUES(dCalendario[Ano]), dCalendario[Ano] = 2026), \"Faturamento\", [Faturamento])",
        query::QueryFormat::Csv,
        None,
    )
    .expect("query no Rhino deveria funcionar");
    // O valor do contrato (docs/V013.md §C) é 1021266.2, mas a cópia atual
    // da planilha-fonte (`Fluxo de Caixa Tab. Fato - Rhino.xlsx`, editada
    // DEPOIS do último save do .pbip/.insight) mudou: oráculo independente
    // (lendo o XML do .xlsx direto, via zipfile/ElementTree, SEM passar
    // pelo motor DAX/DuckDB) junta fLançamentos com dCategorias por
    // Categoria e soma Valor com sinal (Entrada=+1/Saída=-1) onde
    // dCategorias[DRE]="Sim" e [Grupo DRE]="Receita Bruta" (a cadeia real
    // de `Faturamento` em Medidas.tmdl) e dá exatamente 1028649.65 — igual
    // ao que a CLI devolve. Fixado no valor atual e documentado aqui para
    // não mascarar uma regressão futura; se a planilha for editada de
    // novo, rederive com o mesmo oráculo (não com a saída do motor).
    let value_line = out.lines().nth(1).unwrap_or("").trim();
    let value: f64 = value_line
        .parse()
        .unwrap_or_else(|e| panic!("valor de Faturamento não numérico ({e}): {value_line:?} (saída completa: {out})"));
    assert!(
        (value - 1_028_649.65).abs() < 0.01,
        "esperava Faturamento 2026 = 1028649.65 (oráculo independente do .xlsx; \
         ver comentário acima — o valor do contrato, 1021266.2, é de antes da \
         planilha ser editada), veio: {value} (saída completa: {out})"
    );
}
