#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// v0.13 Frente C: decide ANTES de tocar em qualquer coisa do Tauri se é
// para abrir a GUI ou rodar um subcomando headless (ver
// `src-tauri/src/cli/mod.rs` para a decisão "mesmo binário" e o porquê, e
// `docs/CLI.md` para o uso). `vetrobi_lib::cli::dispatch` não importa
// `tauri`/`webkit`/`gtk` nenhum — por isso `refresh`/`export`/`query`
// funcionam sem `DISPLAY`/`WAYLAND_DISPLAY`.
fn main() {
    // No Windows, o binário é `windows_subsystem = "windows"` em release
    // (sem console) para a GUI não abrir um terminal atrás de si. Isso
    // também silencia os subcomandos de CLI quando o .exe é chamado de um
    // `cmd.exe`/PowerShell já existente — por isso, antes de decidir o que
    // fazer, tentamos nos religar ao console do processo pai. Sem efeito
    // em debug (console já existe) nem fora do Windows.
    #[cfg(windows)]
    attach_parent_console();

    let args: Vec<String> = std::env::args().skip(1).collect();
    match vetrobi_lib::cli::dispatch(&args) {
        vetrobi_lib::cli::CliAction::RunGui => vetrobi_lib::run(),
        vetrobi_lib::cli::CliAction::Exit(code) => std::process::exit(code),
    }
}

/// Risco conhecido (ver relatório da Frente C): não foi possível testar
/// isto em uma máquina Windows real a partir deste ambiente. `AttachConsole`
/// com `ATTACH_PARENT_PROCESS` (-1) é a forma padrão de recuperar
/// stdout/stderr de um binário GUI (`windows_subsystem = "windows"`)
/// quando ele é invocado de um console já existente — sem isto, `vetrobi
/// --version`/`refresh`/`export`/`query` no Windows em release não
/// imprimiriam nada visível (o processo ainda funciona e retorna o código
/// de saída certo, só a saída de texto se perde).
#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFFFFFF; // (DWORD)-1
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
