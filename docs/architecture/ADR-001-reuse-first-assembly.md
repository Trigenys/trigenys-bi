# ADR-001 — Assemble existing BI products, do not rebuild them

Status: proposed for integration qualification; product direction is reuse-first and desktop-first. No upstream code has been imported yet.

## Decision
Adopt VetroBI 0.13.0 as the full application base (React/TypeScript/Tailwind/Zustand frontend, ECharts report canvas, Tauri/Rust backend, DuckDB, DAX, visual Power Query, connectors, model/project store, import/export). Preserve its working end-to-end paths. Keep one frontend, one active project/model state and one authoritative calculation engine per model revision. Do not mix engines invisibly or merge unrelated workspaces wholesale.

## Upstream lock (observed GitHub main commits; candidate inputs, not installed dependencies)
- VetroBI: [2d3b5c2](https://github.com/ludoviciphilip/VetroBI/tree/2d3b5c2a87d342806b151a11f88e54f0039245ad), 0BSD. Primary desktop base. Preserve notices and verify dependency licenses. 
- DashCraft: [31343b2](https://github.com/Jxck-S/dashcraft/tree/31343b2f366d665f43a0658191df960ab87eee75), MIT OR Apache-2.0. Use its existing CLI/JSON-RPC command registry as an isolated migration/inspection/renderer adapter first; its pbi-core, pbi-tmdl, pbi-pbir, pbi-vertipaq, pbi-session, pbi-m, pbi-dax and pbi-render are existing building blocks. Do not assume ABI or model compatibility with VetroBI.
- MetricCraft: [46fd30d](https://github.com/UCSLabs/metriccraft/tree/46fd30d55b11d1ae14d7b817618ec4ea8d7158c5), MIT OR Apache-2.0. Reuse eligible parity/observed cases, CLI and differential tests. No second egui frontend. Check fixture provenance and licensing individually.
- dax-rs: [da4f473](https://github.com/daxrs/dax-rs/tree/da4f473494a55bf6af20ee0e47c54ff6e75e502e), AGPL-3.0-or-later. Optional separately deployed XMLA/REST server for Excel/Power BI live connections and enterprise semantic query experiments, backed by Polars/TMSL/Parquet. Gate distribution and network use on license review and authentication/authorization qualification. Separation is not automatic license compliance. Not required by offline desktop.

## Assembly
```mermaid
flowchart TD
  UI["VetroBI React / ECharts UI — rebrand and simplify"] --> IPC["Existing Tauri bridge and project store"]
  IPC --> V["VetroBI native Rust DAX / ETL / DuckDB — default"]
  IPC --> A["Thin Trigenys migration adapter"]
  A --> D["DashCraft CLI/JSON-RPC — PBIX, VertiPaq, PBIP and render"]
  D --> X["Reviewed staging exchange: metadata + Parquet + diagnostics"]
  X --> V
  V --> P["Explicit versioned publishing snapshot: TMSL + Parquet"]
  P -. optional .-> S["dax-rs service — REST / XMLA"]
  T["MetricCraft parity + original test corpus"] -. CI only .-> V
  T -. differential tests .-> D
  T -. differential tests .-> S
```

Existing VetroBI seams: src/bridge/nativeDax.ts, src/bridge/tauriBridge.ts, src/store/rustSync.ts, src/adapters/dataSourceAdapter.ts, src/adapters/dbConnector.ts, src/types/bi.ts, src/types/etl.ts, src-tauri/src/{dax,etl,engine,pbi,project_store,connectors,export,cli}. Start by reusing existing commands and typed project schema. Canonical working project initially VetroBI's native format; PBIP/TMDL are exchange formats, not proof of full fidelity. Parquet is a data exchange, not a semantic model. Stage imports before committing atomically; preserve original, unsupported features and diagnostics. Explicit engine selection recorded with source revision and data snapshot; no silent fallback or conflicting calculations.

DashCraft: keep its Arrow/DataFusion pipeline together initially, not a replacement of VetroBI's DuckDB internals. Use local subprocess, restricted arguments, timeouts, bounded input/output and no shell interpolation. Inspect only by default; no external source refresh, credential migration, or M code execution without authorization. Validate transfer of relationship/filter directions, DAX expression text, column types, dates, BLANK, roles, calculated objects and visual definitions. If a mapping is unsupported, report it and keep original. Use DashCraft rendering as an optional fidelity preview, not second editor.

## UX and product
Retain VetroBI's ribbon, canvas, model view, Power Query, quick measures and charts. Adapt existing components to French and XAF, preserve advanced controls under progressive disclosure (Essentiel / Analyste / Expert), not paid feature flags. Rebrand product name, package ID, assets and installer; replace/disable upstream auto-update URL and embedded trust key before delivering a Trigenys build. Never reuse upstream signing identity. Disable external AI/network by default, then explicitly integrate approved Trigenys Auth, Notify and Storage only where enterprise needs justify them. No forced cloud deployment for desktop. Enterprise publication is a distinct later module with server-enforced RLS/OLS, identity, authorization, refresh queue, audit and backup; desktop role simulation is not an enterprise security guarantee.

## Delivery sequence (parallel where independent)
1. Import pinned VetroBI source into an isolated integration branch/directory, retaining upstream history/provenance and notices; preserve AppFactory governance. Reuse upstream pnpm/Cargo locks and tests, do not replace them with template npm assumptions. Build unmodified upstream on Windows and Linux; baseline test results and launch. 
2. In parallel prepare rebranding/localization and differential corpus (MetricCraft plus original synthetic tests), and verify DashCraft CLI/JSON-RPC capabilities on a synthetic PBIX/PBIP. Qualify upstream dependencies and licenses. 
3. Deliver rebranded baseline with no new engine rewrite. Change AppFactory impact mapping, CI and release wrapper to actual pnpm/Tauri paths; retain upstream build/test gates, no credentials or deployment. 
4. Add DashCraft import adapter and report fidelity preview; use existing parser/M/DAX/render features as an explicit alternate session only if qualified. No duplicative engine implementation. 
5. Qualify optional dax-rs server with isolated synthetic TMSL/Parquet, policy enforcement, AGPL compliance and XMLA client compatibility. No production service until approved. 
6. Add only missing features demanded by a pilot: refresh scheduling, publishing, permissions, report ergonomics. Prefer existing Trigenys shared services and qualified components over new services.

## Exit gates
- Upstream source, exact commit and dependency licenses inventoried; notices, SBOM, no third-party secrets/branding/update trust leakage.
- Build/test baseline unchanged then branded build parity; single installer smoke and uninstall. 
- Imported synthetic project preserves supported semantics and flags unsupported data/visuals. No silently wrong results; DAX regression and differential cases cover CALCULATE/context, BLANK, time, relationship, RLS where applicable. 
- CI records exact source revisions and tested evidence; use existing AppFactory FinOps comparison on equivalent workloads, no guessed savings.
- No claims of full Power BI Premium parity, verified security, production readiness or completed integration before corresponding evidence.
 
Refs #2, #3, #4, #5.
