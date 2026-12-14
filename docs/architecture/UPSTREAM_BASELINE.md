# VetroBI baseline import

- Upstream: https://github.com/ludoviciphilip/VetroBI
- Version: 0.13.0
- Commit: 2d3b5c2a87d342806b151a11f88e54f0039245ad
- Source tree: 1d6e45b0246455284b8fb4dc8ae7fd8e8bd8207d
- Import commit: b5f2666e64693f6719b6a6a31d527af21a0edb2b
- 649 tracked files copied verbatim; original upstream license and notices retained at apps/desktop/LICENSE.md.
- Exact-tree identity checked before push, then read back through GitHub. Snapshot is not a full upstream history; upstream commit remains linked. No source was executed during import. Upstream nested workflows do not run in this repository.
- Root AppFactory scaffold is retained temporarily as provenance; active product development and CI move to apps/desktop. No product release until retirement/rebrand and review.

## Qualification gates (pending)
- Preserve pnpm and Cargo lockfiles; frontend typecheck, build and Vitest.
- Linux native unit and DAX corpus, live synthetic PostgreSQL/MariaDB connector tests, binary check.
- Windows native unit and DAX corpus, MSI build (CI only, never publish baseline).
- Upstream license 0BSD is permissive; dependency notices and source/fixture provenance review remains open.
- Inspect and replace or disable upstream update endpoints, embedded public signing key, OS identity, WiX upgrade GUID, file associations and external AI/network integration before distributing the branded product.
- Shared release workflow currently assumes npm; publication explicitly disabled until pnpm-compatible shared integration and branded installer qualification.
- No production data, no billable infra, no new secrets. CI reuses shared AppFactory impact classifier, uses existing upstream test commands, restores Rust cache and saves on main only.
- Baseline is not a claim of tested BI parity or a usable branded installer.

## Verification
```bash
git rev-parse b5f2666e64693f6719b6a6a31d527af21a0edb2b:apps/desktop
# expected 1d6e45b0246455284b8fb4dc8ae7fd8e8bd8207d
```

See [ADR-001](ADR-001-reuse-first-assembly.md).
