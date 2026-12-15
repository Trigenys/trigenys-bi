# Enterprise server evaluation — dax-rs

Pinned upstream: https://github.com/daxrs/dax-rs/tree/da4f473494a55bf6af20ee0e47c54ff6e75e502e, v0.2.3, AGPL-3.0-or-later. Reuse its existing REST and XMLA server; no second BI frontend or new DAX engine. The workflow checks out upstream and compiles the existing binary with locked Cargo dependencies. No redistribution or deployment; the image stays on the ephemeral runner. Legal review of AGPL obligations, dependency notices and any combined product boundary is required before distribution or network service.

The first smoke uses an original tiny TMSL/Parquet model (three rows, expected 4,000 units of currency total). It tests discovery, REST query validation and actual query results. The runtime container is non-root, without network, read-only except temporary files and synthetic output, with bounded resources. The upstream config binds 0.0.0.0 even for localhost hostname; do not expose its port on a host. REST includes mutation endpoints; authentication, TLS, per-model authorization, tenant isolation, RLS/OLS, query limits and XMLA client compatibility are not qualified. No real data. No production service. The test does not imply full TMSL or XMLA interoperability.

Build uses tagged base images and a pinned DuckDB Python version; base-image digest and full dependency audit remain open. No credentials or paid infrastructure. Qualification pending.

## Local upstream correction (candidate)

Issue #22 reproduced an upstream REST response transposition: `dax_provider.rs::value_to_query_result` creates row-major data, but `server/models/mod.rs::evaluate_dax` transposes it. The small AGPL patch is applied only to the exact pinned checkout before compilation; original license is retained here. The original smoke remains unchanged and new rectangular multi-row/multi-column and BLANK regression gates were added. No client-side workaround or weakening. Patch not sent upstream; if the modified server is ever distributed or made available over a network, corresponding-source and AGPL obligations must be reviewed and met. No production service or image publication. Qualification pending.
