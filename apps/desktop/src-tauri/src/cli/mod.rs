//! v0.13 Frente C: CLI headless no MESMO binário do app GUI (ver
//! `docs/CLI.md` para a decisão "um binário só" vs. `vetrobi-cli` separado
//! e o porquê).
//!
//! `main.rs` chama [`dispatch`] com `argv[1..]` ANTES de qualquer coisa do
//! Tauri ser inicializada: se o resultado for [`CliAction::Exit`], o
//! processo termina sem nunca abrir uma janela e sem precisar de
//! `DISPLAY`/`WAYLAND_DISPLAY` (webkit, gtk e o resto do Tauri só são
//! tocados dentro de `vetrobi_lib::run()`, chamado só no caso
//! [`CliAction::RunGui`]).
//!
//! Subcomandos: `refresh`, `export`, `query`, `--version`/`-V`,
//! `--help`/`-h`. Qualquer outro primeiro argumento (por exemplo um
//! caminho de `.pbip`/`.pbix`/`.insight` vindo de duplo clique ou de
//! `vetrobi arquivo.pbip`) cai em [`CliAction::RunGui`] — a GUI decide o
//! que fazer com ele via `get_startup_file` (ver `lib.rs`).

mod export;
mod query;
mod refresh;
pub mod startup;

use clap::Parser;
use std::path::PathBuf;

pub use export::ExportFormat;
pub use startup::{get_startup_file, notify_second_instance};

/// O que `main()` deve fazer depois de `dispatch`.
pub enum CliAction {
    /// Nenhum subcommand reconhecido (sem argumentos, ou um caminho de
    /// arquivo): segue para `vetrobi_lib::run()` normalmente.
    RunGui,
    /// Subcommand headless já executado; termina o processo com este
    /// código (0 = sucesso, Rust convention: != 0 = erro).
    Exit(i32),
}

const BIN_NAME: &str = "trigenys-bi";

pub fn dispatch(args: &[String]) -> CliAction {
    let Some(first) = args.first() else {
        return CliAction::RunGui;
    };

    match first.as_str() {
        "--version" | "-V" => {
            println!("{BIN_NAME} {}", env!("CARGO_PKG_VERSION"));
            CliAction::Exit(0)
        }
        "--help" | "-h" => {
            print_help();
            CliAction::Exit(0)
        }
        "refresh" => CliAction::Exit(run_refresh(&args[1..])),
        "export" => CliAction::Exit(run_export(&args[1..])),
        "query" => CliAction::Exit(run_query(&args[1..])),
        // Qualquer outra coisa (caminho de .pbip/.pbix/.insight vindo de
        // duplo clique, argumento desconhecido, nada) segue para a GUI —
        // ela mesma decide (e avisa, se for um argumento inválido que não
        // é nenhum dos dois).
        _ => CliAction::RunGui,
    }
}

fn print_help() {
    println!(
        "{BIN_NAME} {} — Power BI Desktop alternativo, nativo (Rust + DuckDB).\n\n\
USO:\n  \
  {BIN_NAME}                                   abre a GUI (tela de boas-vindas)\n  \
  {BIN_NAME} <projeto.pbip|.pbix|.insight>      abre o projeto na GUI (2a instância: traz a janela já aberta para frente)\n  \
  {BIN_NAME} refresh <projeto.pbip>             recarrega as fontes e reaplica o Power Query, sem abrir janela\n  \
  {BIN_NAME} export <projeto> --table T --format csv|xlsx|parquet|json -o arquivo\n  \
  {BIN_NAME} query <projeto> --dax \"EVALUATE …\" [--format csv|json]\n  \
  {BIN_NAME} --version, -V                     mostra a versão e sai\n  \
  {BIN_NAME} --help, -h                         mostra esta ajuda e sai\n\n\
Nenhum subcomando acima abre janela nem precisa de DISPLAY/WAYLAND_DISPLAY.\n\
Ver docs/CLI.md para exemplos completos (en/pt-BR também no README).",
        env!("CARGO_PKG_VERSION")
    );
}

// ---------------------------------------------------------------------
// refresh
// ---------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(name = "trigenys-bi refresh", version, about = "Recarrega as fontes e reaplica o Power Query de um projeto .pbip, sem abrir janela.")]
struct RefreshArgs {
    /// Caminho do .pbip (ou da pasta do projeto).
    project: PathBuf,
}

fn run_refresh(args: &[String]) -> i32 {
    let parsed = match RefreshArgs::try_parse_from(arg_iter("trigenys-bi-refresh", args)) {
        Ok(p) => p,
        Err(e) => {
            print_clap_error(&e);
            return 2;
        }
    };
    match refresh::run(&parsed.project) {
        Ok(summary) => {
            refresh::print_summary(&summary);
            // Avisos (ex.: colunas truncadas) não tornam o refresh um erro —
            // já aparecem em stderr via `print_summary`; o código de saída
            // continua 0 (êxito) em qualquer caso de sucesso do carregamento.
            0
        }
        Err(e) => {
            eprintln!("erro: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------
// export
// ---------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(name = "trigenys-bi export", version, about = "Exporta uma tabela do projeto para CSV, XLSX ou Parquet, sem abrir janela.")]
struct ExportArgs {
    /// Caminho do .pbip (ou da pasta do projeto).
    project: PathBuf,
    /// Nome da tabela a exportar (como aparece no modelo).
    #[arg(long)]
    table: String,
    /// Formato de saída.
    #[arg(long, value_enum)]
    format: ExportFormat,
    /// Arquivo de destino.
    #[arg(short = 'o', long)]
    output: PathBuf,
}

fn run_export(args: &[String]) -> i32 {
    let parsed = match ExportArgs::try_parse_from(arg_iter("trigenys-bi-export", args)) {
        Ok(p) => p,
        Err(e) => {
            print_clap_error(&e);
            return 2;
        }
    };
    match export::run(&parsed.project, &parsed.table, parsed.format, &parsed.output) {
        Ok(rows) => {
            println!(
                "Exportadas {rows} linha(s) de '{}' para '{}' ({:?}).",
                parsed.table,
                parsed.output.display(),
                parsed.format
            );
            0
        }
        Err(e) => {
            eprintln!("erro: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------
// query
// ---------------------------------------------------------------------

#[derive(Parser, Debug)]
#[command(name = "trigenys-bi query", version, about = "Executa uma consulta DAX Query View contra o projeto, sem abrir janela.")]
struct QueryArgs {
    /// Caminho do .pbip (ou da pasta do projeto).
    project: PathBuf,
    /// Consulta DAX (ex.: "EVALUATE SUMMARIZECOLUMNS(...)").
    #[arg(long)]
    dax: String,
    /// Formato de saída.
    #[arg(long, value_enum, default_value = "csv")]
    format: query::QueryFormat,
    /// Limite de linhas por conjunto de resultado (padrão: 1.000.000).
    #[arg(long)]
    row_limit: Option<usize>,
}

fn run_query(args: &[String]) -> i32 {
    let parsed = match QueryArgs::try_parse_from(arg_iter("trigenys-bi-query", args)) {
        Ok(p) => p,
        Err(e) => {
            print_clap_error(&e);
            return 2;
        }
    };
    match query::run(&parsed.project, &parsed.dax, parsed.format, parsed.row_limit) {
        Ok(output) => {
            println!("{output}");
            0
        }
        Err(e) => {
            eprintln!("erro: {e}");
            1
        }
    }
}

// ---------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------

/// clap's `Parser::try_parse_from` espera o "nome do programa" como
/// primeiro item do iterador — nós já consumimos o subcomando em
/// `dispatch`, então colamos um nome sintético de volta na frente.
fn arg_iter<'a>(prog: &'a str, args: &'a [String]) -> impl Iterator<Item = &'a str> {
    std::iter::once(prog).chain(args.iter().map(String::as_str))
}

fn print_clap_error(e: &clap::Error) {
    // clap já formata a mensagem de uso/erro de forma legível.
    eprint!("{e}");
}

#[cfg(test)]
mod tests;
