# SQL Compatibility Engine: reuse-first first gate

Issue #42. Do not fork another SQL engine. Keep existing DuckDB and DAX, and evaluate Polyglot at pinned revision a19aa6b1d36814edbb601439e1275d0683edda8a (MIT, upstream workspace 0.14.7). Existing app Rust DuckDB crate 1.20001.0. Use the existing Rust API with TranspileOptions::strict() in CI only, not a global parser override, not an automatic community extension download. No product dependency or Python runtime introduced.

23 deterministic queries: 14 native query families plus 9 translations from T-SQL, PostgreSQL, MySQL, Oracle, BigQuery and Snowflake. Expected row sets calculated independently from a fixed four-order fixture. Run through actual DuckDbStore::query_sql, fail on missing/extra translation or result. No baseline regeneration. Keep original dialect explicit. A translator success does not imply semantic equivalence, and this corpus is not proof of support for an entire dialect.

Candidate repos: duckdb-polyglot (MIT) 8a040226ad800113fe6716f5190c36af03a3cc7e; hugr-lab/mssql-extension (MIT, experimental) 0ab1b738fd7cc5ad29b8f6e14611000065379a2f; apache/datafusion-sqlparser-rs (Apache-2.0) 14d9c1a6d5d299bf1d5f4fee2e882c7f49216a13; SQLGlot (MIT) 913052e57fff56c66d23f3b6c7b6aedaa2aa0eeb; sqllogictest-rs (Apache-2.0) ebab8dae6d6655e86a4793c70246df6fbaa80ecb. Directly reuse native drivers/extensions only after testing exact version, ABI, security, licensing and Windows install. Native source-server dialect parity and independent differential corpus remain pending.

Runtime acceptance requires single-statement AST policy (not regex or keyword prefix), explicit catalog and external access boundaries, no arbitrary side-effecting functions, prepared parameter mapping, bounded result/timeout/cancellation, read-only source permissions, connection isolation, persisted original SQL and dialect and real connector UI integration. This first gate uses only trusted synthetic SQL, no customer queries. No new infrastructure or distribution.


Observed first qualification: 14/14 native cases, 8/9 translated cases; PostgreSQL integer division produced 2.5 instead of 2. The exact upstream failure remains asserted separately. The pinned SQLGlot translator is now tried for that specific fixture, with the original expected result unchanged; its fallback must pass before this gate can succeed. No automatic production fallback or general division compatibility claim. Existing registered native corpus workflow is reused; stale standalone workflow removed. Main synchronized. CI pending.


Second CI: SQLGlot also returned 2.5, so automatic translation is not accepted. The qualification now asserts both original failures and independently executes the unchanged source statement in isolated native PostgreSQL 16. The known gap is classified native-required, not translated-pass; no production automatic routing added. Container has no published port, uses test-only trust auth, and is destroyed on exit. Pending CI.


CI 49551331970 passed with native PostgreSQL oracle and explicit translator discrepancy. Reconciled with merged Microsoft driver workflow; combined qualification pending.
