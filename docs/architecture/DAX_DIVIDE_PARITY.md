# DIVIDE blank numerator parity

Refs #15, #12. The MetricCraft implementation at https://github.com/UCSLabs/metriccraft/blob/46fd30d55b11d1ae14d7b817618ec4ea8d7158c5/crates/model/src/dax/logic.rs preserves a blank numerator even with a zero denominator and an alternate result. DashCraft's scalar implementation checks the denominator first. The pinned observation 0034 supports MetricCraft's behavior. MIT notice already preserved.

Adapt the observed precedence into the existing Rust scalar evaluator. Keep the existing denominator epsilon, numeric coercion and alternate evaluation behavior otherwise unchanged; broader numeric semantics are not in scope. Two previously failing scalar cases are added to the required Rust ratchet on this candidate branch, and a query-level ROW regression verifies all nine projections (blank output tested via ISBLANK). Qualification pending; do not mark #15 closed before full CI passes.

The three CALCULATE divergences remain separate (#14); avoid a broad evaluator replacement.
