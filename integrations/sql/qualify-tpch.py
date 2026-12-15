"""Compare the actual Trigenys typed adapter to unchanged DuckDB TPC-H answers."""
import argparse
import csv
import datetime
from decimal import Decimal
import json
from pathlib import Path
import math
import subprocess
import duckdb

def equal(actual, expected, encoding):
    if actual is None:
        return expected == "NULL"
    if encoding in ("decimal-text", "integer-text"):
        return Decimal(actual) == Decimal(expected)
    if encoding == "float-text":
        return math.isclose(float(actual), float(expected), rel_tol=1e-9, abs_tol=1e-9)
    if encoding == "epoch-days":
        return (datetime.date(1970, 1, 1) + datetime.timedelta(days=int(actual))).isoformat() == expected
    return actual == expected

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--bridge", type=Path, required=True)
    parser.add_argument("--database", type=Path, required=True)
    args = parser.parse_args()
    if args.database.exists():
        raise RuntimeError("fresh synthetic database required")
    with duckdb.connect(str(args.database)) as con:
        con.execute("INSTALL tpch; LOAD tpch; CALL dbgen(sf=0.01)")
        print("Fixture DuckDB:", con.execute("SELECT version()").fetchone()[0], flush=True)
        for table in ("customer","lineitem","nation","orders","part","partsupp","region","supplier"):
            print(table, con.execute(f"SELECT count(*) FROM {table}").fetchone()[0], flush=True)
    failures = []
    for i in range(1, 23):
        name = f"q{i:02}"
        try:
            sql = (args.root / "queries" / f"{name}.sql").read_text()
            with (args.root / "answers" / "sf0.01" / f"{name}.csv").open(newline="", encoding="utf-8") as f:
                records = list(csv.reader(f, delimiter="|", quoting=csv.QUOTE_NONE))
            expected_header, *expected = records
            run = subprocess.run([str(args.bridge), str(args.database)], input=json.dumps(sql)+"\n",
                                 text=True, capture_output=True, timeout=90, check=True)
            data = json.loads(run.stdout)
            cols = data["columns"]
            rows = data["rows"]
            if data["version"] != 1 or len(cols) != len(expected_header):
                raise AssertionError("contract version or column count mismatch")
            if [c["name"] for c in cols] != expected_header:
                raise AssertionError(f"column labels mismatch: {[c['name'] for c in cols]} vs {expected_header}")
            if len(rows) != len(expected) or data["rowCount"] != len(expected):
                raise AssertionError(f"row count mismatch: {len(rows)} vs {len(expected)}")
            for j, (row, want) in enumerate(zip(rows, expected)):
                if len(row) != len(cols) or len(want) != len(cols):
                    raise AssertionError(f"row {j}: column count mismatch")
                for k, (value, exp, col) in enumerate(zip(row, want, cols)):
                    if not equal(value, exp, col["encoding"]):
                        raise AssertionError(f"row {j} col {k}: {value!r} != {exp!r} ({col['encoding']})")
            print(f"TPC-H {name}: PASS rows={len(rows)}", flush=True)
        except Exception as exc:
            failures.append(name)
            print(f"TPC-H {name}: FAIL {exc}", flush=True)
    print(f"TPC-H typed result qualification: {22-len(failures)}/22", flush=True)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))

if __name__ == "__main__":
    main()
