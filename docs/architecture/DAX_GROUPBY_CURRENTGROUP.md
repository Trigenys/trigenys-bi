# GROUPBY and CURRENTGROUP

Reuse design from DashCraft pinned 31343b2 (crates/pbi-dax/src/eval/functions/tables.rs): group visible source positions and bind a private subset in VarScope. Native VetroBI evaluator remains authoritative; direct grouping columns, supported X aggregators, strict typed keys, no implicit CALCULATE. Related-table grouping, full extension type inference and complete upstream parity are outside this first candidate. CI required.
