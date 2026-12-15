# DashCraft compatibility adapter — development qualification

Reuse the existing DashCraft CLI and pbi-ops registry; no new PBIX parser. Pinned upstream 31343b2f366d665f43a0658191df960ab87eee75 (MIT OR Apache-2.0; preserve applicable notices). The source is checked out on demand in an isolated CI directory, not copied into the product or distributed.

The first adapter is a development-only read-only inspection using fixed `inspect <project> --json --no-expressions` arguments, local absolute paths, bounded process output and timeout, versioned schema and fail-closed exit/diagnostic handling. It returns counts only. No shell, refresh, writes, AI, external data or customer input in CI. The upstream Acme example is synthetic according to its reference README.

The real binary smoke and mock tests must pass before any integration into Tauri. Production integration will require a packaged, verified binary, native file selection and sandbox/path policy (including PBIP referenced files and symlinks), stronger process confinement and review of diagnostics, semantics and licensing. A child process and timeouts are not a sandbox. Next: explicit staged migration metadata plus Parquet, using upstream commands and synthetic fixtures, no invisible DAX fallback. No product claims until the end-to-end migration qualifies.

This standalone path-scoped qualification avoids compiling VetroBI to test the adapter. AppFactory's main impact classifier still applies independently.

## Staged exchange qualification

The synthetic Acme smoke now exercises existing model JSON and table Parquet export commands with an explicit local blob map, a temporary output directory, no overwrite and bounded output/time. It records hashes and checks the Parquet envelope; the reported expected row count is fixture metadata, not an independently measured row count. The stage is discarded after the CI test. No customer data, no production refresh or UI integration. Next gate: use the existing VetroBI DuckDB importer to independently verify rows/types/nulls and map model metadata before atomic project commit. The staging smoke does not constitute migration parity.
