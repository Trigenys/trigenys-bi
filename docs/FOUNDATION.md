# Foundation — Trigenys BI

## Decision boundaries
- VetroBI is the selected desktop application base; its exact upstream tree is imported under apps/desktop. Qualification is pending. See ADR-001 and UPSTREAM_BASELINE.md.
- Reuse-first: VetroBI is vendored; DashCraft, MetricCraft and dax-rs are candidates, not integrated dependencies. Record upstream commit, SPDX license, dependency obligations, compatibility and benchmarks before adoption.
- Public repository: synthetic datasets only, no client identity, credentials or billing exports. Product licensing decision pending.
- No billable infrastructure provisioned. No release until product and installer qualification.

## Shared engineering
- [AppFactory](https://github.com/Trigenys/appfactory) provisions the desktop scaffold.
- [Project Automation](https://github.com/EagleFox31/appfactory-project-automation) manages project synchronization and impact classification. Merge-driven issue writing is a separate explicit opt-in requiring reviewed maintainer policy.
- [FinOps](https://github.com/Trigenys/appfactory/blob/3f1a50dfa338b3715324b5af16901177840160e5/docs/ci-finops.md) is the authoritative offline analyzer. Run the existing tool outside this public repository against private comparable exports; report normalized compute, gross and net separately, never invent savings. No copied billing scripts or new scheduled runners.
- CI uses pinned shared impact analysis, safe fallback and cancellation of obsolete runs; documentation changes avoid unnecessary builds. Compare equivalent work and successful gate completion before claiming savings.
- Release workflow reuses pinned Tauri packaging and Release Please; manual review gate until MVP readiness. No release tag or installer claimed.
- README uses AppFactory's managed presentation and read-only quality contract.

## Acceptance
Inventory and license audit; reproducible DAX/M test corpus; architecture ADR; UX requirements; real CI evidence; project and issue sync readback; FinOps baseline outside GitHub; release readiness and install/uninstall qualification.
