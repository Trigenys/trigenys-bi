//! v0.13 Frente C: ponte entre o argv do processo e a GUI — abertura por
//! duplo clique/`vetrobi arquivo.pbip` e single-instance (ver
//! `docs/V013.md` §C e `docs/CLI.md`).
//!
//! Dois caminhos:
//! - **Primeiro lançamento** com um arquivo no argv: [`get_startup_file`]
//!   (comando Tauri) devolve esse caminho; o frontend chama no `App.tsx`
//!   logo ao montar.
//! - **Segunda instância** (app já aberto, usuário dá duplo clique de
//!   novo): o plugin `tauri-plugin-single-instance` chama
//!   [`notify_second_instance`] no processo já rodando, que emite o
//!   evento `vetrobi://open-file` e traz a janela para frente. O frontend
//!   escuta esse evento (mesmo handler que trata o `get_startup_file`).

use std::path::Path;
use std::sync::OnceLock;
use tauri::{AppHandle, Emitter, Manager};

static STARTUP_FILE: OnceLock<Option<String>> = OnceLock::new();

/// Nome do evento emitido tanto no `.setup()` de uma segunda instância
/// quanto (potencialmente, no futuro) por outros gatilhos de abertura de
/// arquivo. O frontend (`src/App.tsx`) escuta exatamente este nome.
pub const OPEN_FILE_EVENT: &str = "vetrobi://open-file";

fn is_project_file(arg: &str) -> bool {
    let lower = arg.to_lowercase();
    (lower.ends_with(".pbip") || lower.ends_with(".pbix") || lower.ends_with(".insight"))
        && Path::new(arg).exists()
}

fn find_project_arg(args: &[String]) -> Option<String> {
    args.iter().find(|a| is_project_file(a)).cloned()
}

/// Comando Tauri: devolve o caminho do projeto passado como argumento no
/// lançamento ATUAL do processo (duplo clique, ou `vetrobi arquivo.pbip`),
/// uma única vez por processo — calculado de `std::env::args()` na
/// primeira chamada e cacheado (não depende de `main.rs` empurrar nada;
/// `run()` já roda no mesmo processo que recebeu o argv original).
#[tauri::command]
pub fn get_startup_file() -> Option<String> {
    STARTUP_FILE
        .get_or_init(|| {
            let args: Vec<String> = std::env::args().skip(1).collect();
            find_project_arg(&args)
        })
        .clone()
}

/// Chamado pelo `tauri-plugin-single-instance` no processo que já está
/// rodando, com o argv da nova tentativa de lançamento. Manda o arquivo
/// (se houver um) para o frontend e traz a janela para frente — nunca
/// abre uma segunda janela.
pub fn notify_second_instance(app: &AppHandle, argv: &[String]) {
    if let Some(path) = find_project_arg(argv) {
        let _ = app.emit(OPEN_FILE_EVENT, path);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_project_arg_ignores_flags_and_missing_files() {
        let args = vec!["--foo".to_string(), "/caminho/que/nao/existe.pbip".to_string()];
        assert_eq!(find_project_arg(&args), None);
    }

    #[test]
    fn find_project_arg_finds_existing_pbip() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Projeto.pbip");
        std::fs::write(&file, "{}").unwrap();
        let args = vec!["--algumaflag".to_string(), file.to_string_lossy().to_string()];
        assert_eq!(find_project_arg(&args), Some(file.to_string_lossy().to_string()));
    }

    #[test]
    fn find_project_arg_accepts_insight_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Projeto.INSIGHT");
        std::fs::write(&file, "{}").unwrap();
        let args = vec![file.to_string_lossy().to_string()];
        assert_eq!(find_project_arg(&args), Some(file.to_string_lossy().to_string()));
    }
}
