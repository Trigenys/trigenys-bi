# Consolidated qualification candidate — 2026-12-15

Canonical integration branch, not a release. Based on main fb2be5102dee32a85322d874cc64d6c4a4ef606b (merged #66). Exact source heads:
- #40: `7c55d17f0f17f0e369bb0618bcec6018c0d040e5`
- #41: `f1b3bcf7c696d993ceb7a5a038c5ef00547b567a`
- #63: `745a44804e88a37ce896f7bc08a6a195fed5b436`
- #64: `7dc4fd2b36f371098266ced71df094b4641d62ae`
- #67: `ce06efb4e2d2d39a709b5f21f5d33bd051ec6d8c`
- #68: `f412e84610d0eb62fee29e9b4436ac25a4e23bd1`
#67 contains #65, #64 contains #62, #63 supersedes staging-only #59. Preserve historical PR and CI evidence, do not independently merge overlapping candidates. Only shared changed file was tauriBridge.ts; verified #64 append-only relative to #63 and appended it to #40. No source changes from #66 overwritten. All gates on the combined head are mandatory; old green runs are evidence, not combined-head approval.

RAIDER: adopt existing AppFactory impact/verdict workflows, pinned DashCraft CLI for migration and independent synthetic fixtures, DuckDB for transactions. Adapt typed DAX scope and relationship semantics; evaluate DashCraft pbi-engine via the existing isolated CLI first, because its Arrow 59.2/DataFusion 55.2 differs from native Arrow 60.2. No second in-process runtime or license expansion without qualification. MetricCraft remains an independent comparison candidate. Exact binary cache keyed on pinned source, toolchain, OS/arch/build flags; restore only exact key, save only on trusted main push after smoke; no PR saves, no cross-platform fallback. Existing native/sidecar smoke and hashes remain required; no cache savings claimed until measured. No distribution or release approval.

Exit gates: general CI (Linux/Windows MSI/frontend); DashCraft compatibility (full Acme 156 + 44 and calculated table); sidecar Windows; SQL native corpus/TLS; role-safe behavior and ETL rollback. Remaining implementation: full relationship semantics and distinct security graph, multitable ETL transaction including raw staging, UI wiring and native IPC live qualification, complete M/DAX parity. Consolidate fixes on this candidate rather than creating duplicate PRs.