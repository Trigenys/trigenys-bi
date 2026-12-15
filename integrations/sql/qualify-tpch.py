"""Compare the actual Trigenys typed adapter to unchanged DuckDB TPC-H / TPC-DS answers."""
import argparse
import csv
import datetime
from decimal import Decimal
import json
from pathlib import Path
import math
import subprocess
import io

def equal(actual, expected, encoding):
    if actual is None:
        return expected in ("NULL", "")
    if encoding in ("decimal-text", "integer-text"):
        return Decimal(actual) == Decimal(expected)
    if encoding == "float-text":
        return math.isclose(float(actual), float(expected), rel_tol=1e-9, abs_tol=1e-9)
    if encoding == "epoch-days":
        return (datetime.date(1970, 1, 1) + datetime.timedelta(days=int(actual))).isoformat() == expected
    return actual == expected

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--benchmark", choices=("tpch", "tpcds"), default="tpch")
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--bridge", type=Path, required=True)
    parser.add_argument("--database", type=Path, required=True)
    args = parser.parse_args()
    if args.database.exists():
        raise RuntimeError("fresh synthetic database required")
    extension, generator, count, prefix = {
        "tpch": ("tpch", "dbgen", 22, "q"),
        "tpcds": ("tpcds", "dsdgen", 99, ""),
    }[args.benchmark]
    label = {"tpch": "TPC-H", "tpcds": "TPC-DS"}[args.benchmark]
    expected_tables = {"tpch": 8, "tpcds": 24}[args.benchmark]
    def cli(sql, csv_mode=False):
        command = [str(args.cli), "-batch", "-bail"]
        if csv_mode:
            command += ["-csv", "-header"]
        else:
            command += ["-list", "-noheader"]
        run = subprocess.run(command + [str(args.database), "-c", sql], text=True,
                             capture_output=True, timeout=180, check=True)
        return run.stdout
    version = cli("SELECT version()").strip()
    if version != "v2.0.1":
        raise RuntimeError(f"Incorrect fixture generator version: {version}")
    print("Fixture DuckDB:", version, flush=True)
    cli(f"INSTALL {extension}; LOAD {extension}; CALL {generator}(sf=0.01)")
    tables = cli("SELECT table_name FROM information_schema.tables WHERE table_schema = 'main' AND table_type = 'BASE TABLE' ORDER BY table_name").splitlines()
    if len(tables) != expected_tables:
        raise AssertionError(f"Expected {expected_tables} tables, got {len(tables)}")
    for table in tables:
        identifier = '"' + table.replace('"', '""') + '"'
        print(table, cli(f"SELECT count(*) FROM {identifier}").strip(), flush=True)
    failures = []
    for i in range(1, count + 1):
        name = f"{prefix}{i:02}"
        try:
            sql = (args.root / "queries" / f"{name}.sql").read_text()
            with (args.root / "answers" / "sf0.01" / f"{name}.csv").open(newline="", encoding="utf-8") as f:
                records = list(csv.reader(f, delimiter="|", quoting=csv.QUOTE_NONE))
            expected_header, *expected = records
            # A blank one-column CSV line is the upstream NULL sentinel (q17).
            if len(expected_header) == 1:
                expected = [r if r else [''] for r in expected]
            run = subprocess.run([str(args.bridge), str(args.database)], input=json.dumps(sql)+"\n",
                                 text=True, capture_output=True, timeout=90, check=False)
            if run.returncode:
                raise RuntimeError(f"bridge exit={run.returncode}: {run.stderr[-4000:]}")
            if "Native adapter DuckDB: v2.0.1" not in run.stderr:
                raise AssertionError("Native runtime version mismatch")
            if i == 1:
                print(run.stderr, flush=True)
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
            print(f"{label} {name}: PASS rows={len(rows)}", flush=True)
        except Exception as exc:
            failures.append(name)
            print(f"{label} {name}: FAIL {exc}", flush=True)
    print(f"{label} typed result qualification: {count-len(failures)}/{count}", flush=True)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))

if __name__ == "__main__":
    main()
