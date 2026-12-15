# TPC-H typed result qualification (SF 0.01)

Uses the 22 unmodified DuckDB upstream TPC-H queries and their matching pipe-delimited answer files at pinned commit 8d78114e90a53823803660bf821f6073ac87da8c. The upstream Python DuckDB 2.0.1 package and signed tpch extension generate an isolated synthetic database. The application Rust adapter opens that fixture read-only and disables external access before querying. Each query is executed by DuckDbStore::query_sql_typed rather than the Python reference engine. Strict row counts, column names, order and exact integer/decimal numerical equality; explicit 1e-9 absolute/relative tolerance only for float, epoch-day to ISO date conversion. No silently skipped queries. CI pending; package and extension availability are external prerequisites. No TPC certified performance claim, no customer data, no production query endpoint. TPC-DS, complex Arrow types and application UI migration remain separate gates.

## TPC-DS extension

The same runner now covers the 99 untouched query/answer pairs under extension/tpcds/dsdgen at the identical pinned DuckDB commit. DSDGen creates 24 synthetic tables at SF0.01. CI runs independent matrix jobs (fail-fast disabled) with separate databases and evidence artifacts. The expected denominators remain 22 TPC-H and 99 TPC-DS; a missing file, database generation failure, adapter error or mismatching cell fails the respective gate. The original filenames of the shared runner and workflow are retained for continuity. The comparator treats the upstream NULL sentinel as null for actual null cells; literal text NULL ambiguity in upstream fixtures is a limitation. Decimal comparison is numeric equality, not textual scale equality. This is correctness qualification, not a performance benchmark or a certified TPC result. Both jobs pending CI.


CI trigger correction: the new standalone workflow did not produce observable runs. The analytical matrix is now part of the already registered SQL upstream corpus qualification workflow; the existing translation job is retained. The standalone duplicate is removed. Main synchronized to adopt the merged AppFactory FinOps policy. The two benchmark jobs must actually appear and pass before merge.


Second trigger correction: no specialized run appeared even after moving jobs into the SQL upstream workflow. The analytical job now lives in the proven CI workflow and uses the existing AppFactory Impact plus shared terminal verifier. Both suites share one Rust build and one runner, but have separate fixture databases and logs; the job fails if either suite fails. New gate sql-analytical covers typed/native engine changes, benchmark inputs and conservative packaging/control/full fallback. All existing gates remain. CI verdict explicitly requires its success when selected. The standalone and alternate analytical workflow changes are removed. Actual 121-comparison qualification is still pending.


Provider run 49547321814 failed before allocating any jobs; detailed validation annotation was not accessible. The analytical steps now reuse the existing Linux Rust job and its checkout/toolchain/cache, preserve the verdict identity, and assert selected comparisons actually succeeded. Main synchronized with the qualified DataFusion NULL fix. Actual benchmarks remain pending.


Third trigger correction: run 49548570323 again failed before job allocation in main CI. Instead of changing the AppFactory consumer contract further without provider validation details, restore main CI/Impact unchanged and extend the already proven native upstream workflow with analytical steps and matching path triggers. This keeps FinOps intact and reuses the same cache and runner as DuckDB/DataFusion/Babelfish qualification. The existing specialized workflow's result must be green before merging; no claim that its gate is branch-required. The shared workflow must be reconciled with #43/#54 before merge. No benchmark results yet.


Root cause of prior job-less workflow failures reproduced locally with PyYAML: `run: python3 -m pip install --only-binary=:all: duckdb==2.0.1` contains colon-space in an unquoted YAML scalar, raising ScannerError (mapping values are not allowed here). Changed to a literal block scalar; preserved all qualified Microsoft and Polyglot gates from main. Await actual TPC result evidence. No AppFactory central changes.


Run 49555774658 reached fixture installation, but the package index did not offer duckdb==2.0.1. Pin available stable Python wheel 1.5.6 solely for generating synthetic fixture databases; report both Python and native runtime versions. Query execution remains in the actual desktop adapter, against the unchanged source-pinned upstream SQL and expected answers. This is intentionally a cross-version fixture qualification, not an assertion of generator parity. The gate must still pass all comparisons; no oracle or tolerance changes. Main synchronized with #55.


Run 49556935934 failed before TPC execution at PostgreSQL oracle initialization: pg_isready on the Unix socket returned ready during temporary init server shutdown. Require actual successful SELECT 1 over localhost TCP before querying the unchanged oracle; container still has no published port. Preserve previously validated gates. Reconciled #57; TPC evidence still pending.


Run 49559001449 proved actual version mismatch (Python v1.5.6 vs native v2.0.1), TPC-H 15/22 and TPC-DS 32/99. Replace fixture generator with official DuckDB CLI v2.0.1 release asset duckdb-cli-linux-amd64.tar.gz verified SHA256 b676268be4d39e4e41a904442c9796c9914e645cc085c7505f048f2c992b5eca; require both runtimes report exact version. Python now stdlib only. Interpret a blank one-column upstream CSV record as empty NULL sentinel (q17), retaining original values and strict column labels; CSV cannot distinguish empty string and NULL in all cases. Preserve #56 and #58 qualified workflow. Re-run all 121; no changed expected answers, thresholds or claimed parity.


Run 49563008970 with the SHA256-pinned official CLI v2.0.1 reached TPC-H 21/22 and TPC-DS 90/99; the remaining ten cases stopped at header comparison before checking values. Introduce an exact per-query/per-column mapping for the observed legacy CSV header versus native names (q18; DS 08,13,38,54,79,85,87,91,96). All values, order, row counts, query text and tolerance are unchanged. Any new/changed header difference fails; report exact-header and reviewed-header-difference passes separately. This is result-value qualification against legacy fixture headers, not a claim of strict metadata parity. Full comparison of the ten cases remains pending.
