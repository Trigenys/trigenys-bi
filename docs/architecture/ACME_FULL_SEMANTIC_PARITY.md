# Full Acme semantic model gate

Extends #38 without replacing its initial qualification. All eight M partitions staged from the pinned synthetic project; two calculated tables and calculation-group rows evaluated/constructed from imported metadata. 11 tables, eight relationships, 33 measures, two roles, all calculated columns, independent expected.json hash and count checks. 132 measure comparisons (33 × four contexts), four calculation-group comparisons, 20 RLS measure comparisons (including zero access and role union). Strict failure diagnostics. No customer data or new dependency.

Limitations: report filter contexts are explicitly supplied, not parsed from PBIR, and RLS compares both measures and all 44 visible row counts (4 contexts × 11 tables), but application-level access enforcement is not qualified. Date formatting is not asserted. Full native parity and graphical/UI qualification remain pending. A Last Refreshed timestamp is volatile; only its row count is tested. Branch prepared on #38; no duplicate PR/CI until current financial gate completes.

Additional checks: exact never-sold product IDs and calendar bounds. Trusted main cache-seeding triggers restricted to changes in the corresponding workflow definition, not normal merges. Existing PR cache write restriction and synthetic-only scope retained. Cache hit and saved runner minutes still need measurement.


2026-12-15: observed 33/44 row visibility, 66 failed measure comparisons out of 156, followed by missing calculated table panic. Diagnostic gate now accumulates missing table/column failures instead of aborting before printing the final count. Oracle, comparisons and failure condition unchanged. Reconciled current main without changes to engine semantics. This is diagnostic only; not a parity fix. Reuse-first design: pinned DashCraft VarValue/VarScope distinguishes scalar/table snapshots. Native typed table bindings require separate qualification, not textual substitution of variables.
