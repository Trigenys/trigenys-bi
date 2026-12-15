# SQL editor bound parameters

Reuse duckdb-rs prepared parameter binding and native single-statement parser, typed Arrow output and existing role guard. Positional $1, $2 parameters: exact signed i64 text, text, boolean, NULL. 256 parameters and 1 MiB text budget; no SQL interpolation. Preview only; parameterized imports and persistence explicitly disabled pending qualification of refresh and credential handling. Fixed Parquet preview rejects parameters. Combined CI required.
