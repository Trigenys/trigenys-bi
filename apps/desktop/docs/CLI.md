# VetroBI CLI (en / pt-BR)

> v0.13 Frente C — see `docs/V013.md` §C for the contract and
> `src-tauri/src/cli/**` for the implementation.

## One binary, two modes

`vetrobi` (the same binary that opens the GUI) decides **before** touching
Tauri/WebKit/GTK whether a run is a headless CLI call or a normal GUI
launch (`src-tauri/src/main.rs` → `vetrobi_lib::cli::dispatch`):

- No arguments, or a single argument that is **not** one of the
  subcommands/flags below (typically a `.pbip`/`.pbix`/`.insight` path
  from a double-click) → opens the GUI.
- `refresh`, `export`, `query`, `--version`/`-V`, `--help`/`-h` → runs
  headless and exits; **no window is created and no `DISPLAY`/
  `WAYLAND_DISPLAY` is required** (verified by running these subcommands
  with both env vars unset).

A separate `vetrobi-cli` binary was considered and rejected: double-click
file association and `vetrobi arquivo.pbip` **must** go through the GUI
binary anyway (that's what the desktop/MSI file association points at),
so splitting the CLI out would mean either two binaries doing the file
dispatch (duplicated logic) or the GUI binary shelling out to the CLI one
(extra process, extra packaging target, extra thing to go stale between
installers). One binary with a cheap argv check up front costs nothing at
runtime for the GUI path and keeps every installer (AppImage/.deb/.rpm/
flatpak/AUR/MSI) shipping exactly one executable.

## Subcommands

### `vetrobi refresh <project.pbip>`

Reloads every source (CSV/Excel/M) and reapplies the Power Query steps,
through the exact same path as the "Refresh data" button in the GUI
(`pbi::pbip::open_pbip_project`). Prints a per-table summary to stdout and
writes `<Project>.refresh.json` next to the `.pbip` (table row/column
counts + warnings) — useful for cron/CI to detect a silent row-count
regression without opening the app.

Exit code `0` on success (even with non-fatal warnings, printed to
stderr), `1` if the project can't be opened at all.

```bash
vetrobi refresh "Sales.pbip"
```

> **Scope note:** a bare `.pbip` has no VetroBI `projectId` (that only
> exists in the JSON project the GUI saves), so `refresh` does **not**
> write into the native columnar cache (`project_store`, keyed by
> `projectId`) — that cache is a GUI-only concept. The `.refresh.json` log
> is the headless equivalent.

### `vetrobi export <project> --table T --format csv|xlsx|parquet -o file`

Exports an already-loaded table's data. CSV and Parquet stream straight
out of DuckDB (`COPY ... TO`); XLSX is written with `rust_xlsxwriter`
(new dependency — DuckDB has no built-in Excel writer and `calamine`,
already in the tree, is read-only).

```bash
vetrobi export "Sales.pbip" --table Sales --format csv -o sales.csv
vetrobi export "Sales.pbip" --table Sales --format xlsx -o sales.xlsx
vetrobi export "Sales.pbip" --table Sales --format parquet -o sales.parquet
```

Exit code `1` if the table doesn't exist (the error message lists the
tables that do), `2` on bad arguments.

### `vetrobi query <project> --dax "EVALUATE …" [--format csv|json] [--row-limit N]`

Runs a DAX Query View expression against the project — the exact same
engine, loaded the same way as opening the project in the GUI
(`open_pbip_project` → per-table `load_table_from_duckdb` →
`DaxModel::sync_from_payload_with_duckdb`).

```bash
vetrobi query "Sales.pbip" --dax "EVALUATE SUMMARIZECOLUMNS(dCalendar[Year], \"Total\", [Total Sales])"
vetrobi query "Sales.pbip" --dax "EVALUATE ROW(\"T\", [Total Sales])" --format json
```

`--format csv` (default) prints the first result set as CSV; `--format
json` dumps every result set. `--row-limit` defaults to 1,000,000 (the GUI
default is 1,000 — the CLI assumes you want the real numbers, not a UI
preview). Exit code `1` on a DAX parse/eval error (message includes
line/column).

### `vetrobi --version` / `vetrobi --help`

Exit code `0`, print to stdout, no project needed.

## PDF export

`vetrobi export --pdf` is **not available in the CLI**, by design, even
though Rodada 2 (Frente D) landed the GUI's PDF export
(`export_report_pdf`, Rust, via `printpdf`). The PDF is built from PNGs
**rendered by the real report page** (the ECharts instances and the
actual DOM of `#vetrobi-report-canvas`, captured with `getDataURL`/
`html-to-image`) — that rendering only exists once a window with a real
WebKitGTK webview has drawn the page, with the live Zustand store,
filters, theme and DuckDB-backed queries all wired up. There is no
headless/offscreen WebKitGTK render path in this stack (unlike
Chromium's `--headless`, which `wkhtmltopdf`/Puppeteer-style tools rely
on): spinning up a second embedded webview just for CLI PDF export would
mean re-implementing the whole report pipeline (store, filters, the
Rust↔JS bridge) outside Tauri, which is out of scope and fragile. The
CSV/XLSX/Parquet table export above has no such requirement (it reads
straight from DuckDB), which is why only `--pdf` is excluded.

If this changes (e.g. a future headless Tauri render mode), `export
--pdf` should call the same `export::export_report_pdf` Rust function the
GUI uses — only the PNG rendering step would need a non-GUI source.

## Testing

```bash
flock /mnt/jogos/.vetrobi-cargo.lock systemd-run --user --wait --collect --pipe --quiet \
  -p WorkingDirectory="$PWD" -p Nice=19 -p CPUQuota=200% \
  -E CARGO_TARGET_DIR='/mnt/jogos/Power BI on Linux/src-tauri/target' \
  cargo test --lib cli:: -j 2

# Headless proof: no DISPLAY/WAYLAND_DISPLAY, no window.
env -u DISPLAY -u WAYLAND_DISPLAY ./target/debug/vetrobi --version
env -u DISPLAY -u WAYLAND_DISPLAY ./target/debug/vetrobi refresh "Sales.pbip"

# Rhino copy (ignored by default — needs real data, see docs/V013.md):
VETROBI_RHINO_COPY="$HOME/.hermes/cache/scratch/rhino_copy/Rhino Bip.pbip" \
  cargo test --lib -- --ignored cli_rhino --nocapture
```

---

## CLI do VetroBI (pt-BR)

### Um binário só, dois modos

O `vetrobi` (o mesmo binário que abre a GUI) decide, ANTES de tocar em
qualquer coisa do Tauri/WebKit/GTK, se a chamada é um subcomando headless
ou um lançamento normal de GUI (`src-tauri/src/main.rs` →
`vetrobi_lib::cli::dispatch`):

- Sem argumentos, ou um único argumento que NÃO é nenhum dos
  subcomandos/flags abaixo (tipicamente um caminho `.pbip`/`.pbix`/
  `.insight` vindo de duplo clique) → abre a GUI.
- `refresh`, `export`, `query`, `--version`/`-V`, `--help`/`-h` → roda
  headless e termina; **nenhuma janela é criada e não é preciso
  `DISPLAY`/`WAYLAND_DISPLAY`** (verificado rodando estes subcomandos com
  as duas variáveis de ambiente ausentes).

Um binário `vetrobi-cli` separado foi considerado e descartado: a
associação de arquivo por duplo clique e `vetrobi arquivo.pbip`
PRECISAM passar pelo binário da GUI de qualquer forma (é nele que a
associação de arquivo/MSI aponta), então separar a CLI significaria ou
duplicar a lógica de despacho de arquivo nos dois binários, ou o binário
da GUI chamar o da CLI por fora (processo extra, alvo de empacotamento
extra, mais uma coisa para desalinhar entre instaladores). Um binário só
com uma checagem barata do argv no início não custa nada em runtime para
o caminho da GUI e mantém cada instalador (AppImage/.deb/.rpm/flatpak/
AUR/MSI) distribuindo um único executável.

### Subcomandos

#### `vetrobi refresh <projeto.pbip>`

Recarrega todas as fontes (CSV/Excel/M) e reaplica as etapas do Power
Query, pelo mesmo caminho exato do botão "Atualizar dados" da GUI
(`pbi::pbip::open_pbip_project`). Imprime um resumo por tabela no stdout e
grava `<Projeto>.refresh.json` ao lado do `.pbip` (contagem de linhas/
colunas por tabela + avisos) — útil para cron/CI detectar uma regressão
silenciosa de contagem de linhas sem abrir o app.

Código de saída `0` em sucesso (mesmo com avisos não fatais, impressos no
stderr), `1` se o projeto nem abre.

```bash
vetrobi refresh "Vendas.pbip"
```

> **Observação de escopo:** um `.pbip` solto não tem `projectId` do
> VetroBI (isso só existe no JSON do projeto que a GUI salva), então
> `refresh` NÃO grava no cache colunar nativo (`project_store`, indexado
> por `projectId`) — esse cache é um conceito só da GUI. O log
> `.refresh.json` é o equivalente headless.

#### `vetrobi export <projeto> --table T --format csv|xlsx|parquet -o arquivo`

Exporta os dados já carregados de uma tabela. CSV e Parquet saem direto
do DuckDB (`COPY ... TO`); XLSX é escrito com `rust_xlsxwriter`
(dependência nova — o DuckDB não tem escritor de Excel embutido e o
`calamine`, que já está na árvore, só lê).

```bash
vetrobi export "Vendas.pbip" --table Vendas --format csv -o vendas.csv
vetrobi export "Vendas.pbip" --table Vendas --format xlsx -o vendas.xlsx
vetrobi export "Vendas.pbip" --table Vendas --format parquet -o vendas.parquet
```

Código de saída `1` se a tabela não existir (a mensagem lista as tabelas
disponíveis), `2` em argumentos inválidos.

#### `vetrobi query <projeto> --dax "EVALUATE …" [--format csv|json] [--row-limit N]`

Roda uma expressão da DAX Query View contra o projeto — o mesmo motor,
carregado do mesmo jeito que ao abrir o projeto na GUI
(`open_pbip_project` → `load_table_from_duckdb` por tabela →
`DaxModel::sync_from_payload_with_duckdb`).

```bash
vetrobi query "Vendas.pbip" --dax "EVALUATE SUMMARIZECOLUMNS(dCalendario[Ano], \"Total\", [Total de Vendas])"
vetrobi query "Vendas.pbip" --dax "EVALUATE ROW(\"T\", [Total de Vendas])" --format json
```

`--format csv` (padrão) imprime o primeiro conjunto de resultado em CSV;
`--format json` despeja todos. `--row-limit` é 1.000.000 por padrão (o
padrão da GUI é 1.000 — a CLI assume que você quer os números reais, não
uma prévia de UI). Código de saída `1` em erro de parse/avaliação DAX
(mensagem com linha/coluna).

#### `vetrobi --version` / `vetrobi --help`

Código de saída `0`, imprime no stdout, não precisa de projeto.

### Exportação em PDF

`vetrobi export --pdf` **não está disponível na CLI**, de propósito,
mesmo com a Rodada 2 (Frente D) tendo entregado a exportação de PDF na
GUI (`export_report_pdf`, Rust, via `printpdf`). O PDF é montado a
partir de PNGs **renderizados pela página real do relatório** (as
instâncias do ECharts e o DOM real de `#vetrobi-report-canvas`,
capturados com `getDataURL`/`html-to-image`) — essa renderização só
existe depois que uma janela com webview WebKitGTK real desenhou a
página, com a store Zustand viva, filtros, tema e as consultas via
DuckDB já resolvidas. Não existe um caminho de render headless/sem
janela no WebKitGTK nesta pilha (diferente do `--headless` do Chromium,
que ferramentas como `wkhtmltopdf`/Puppeteer usam): abrir uma segunda
webview embutida só para a CLI significaria reimplementar todo o
pipeline do relatório (store, filtros, ponte Rust↔JS) fora do Tauri, o
que está fora do escopo e é frágil. A exportação de tabela em CSV/XLSX/
Parquet acima não tem essa exigência (lê direto do DuckDB), por isso só
o `--pdf` fica de fora.

Se isso mudar (por exemplo, um modo de render headless do Tauri no
futuro), `export --pdf` deveria chamar a mesma função Rust
`export::export_report_pdf` que a GUI usa — só a etapa de renderizar o
PNG precisaria de uma fonte sem GUI.

### Testes

```bash
flock /mnt/jogos/.vetrobi-cargo.lock systemd-run --user --wait --collect --pipe --quiet \
  -p WorkingDirectory="$PWD" -p Nice=19 -p CPUQuota=200% \
  -E CARGO_TARGET_DIR='/mnt/jogos/Power BI on Linux/src-tauri/target' \
  cargo test --lib cli:: -j 2

# Prova de headless: sem DISPLAY/WAYLAND_DISPLAY, sem janela.
env -u DISPLAY -u WAYLAND_DISPLAY ./target/debug/vetrobi --version
env -u DISPLAY -u WAYLAND_DISPLAY ./target/debug/vetrobi refresh "Vendas.pbip"

# Cópia do Rhino (ignorado por padrão — precisa de dados reais, ver docs/V013.md):
VETROBI_RHINO_COPY="$HOME/.hermes/cache/scratch/rhino_copy/Rhino Bip.pbip" \
  cargo test --lib -- --ignored cli_rhino --nocapture
```
