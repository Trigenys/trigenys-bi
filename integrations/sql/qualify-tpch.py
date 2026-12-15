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

# Exact, query-specific legacy CSV header differences observed with v2.0.1.
# No global case folding, expression stripping or expected-value changes.
# Key: (benchmark, query), value: {column index: (CSV label, native label)}.
HEADER_DIFFERENCES = {
    ("tpch", "q18"): {5: ("sum", "sum(l_quantity)")},
    ("tpcds", "08"): {1: ("sum", "sum(ss_net_profit)")},
    ("tpcds", "13"): {3: ("sum", "sum(ss_ext_wholesale_cost)")},
    ("tpcds", "38"): {0: ("count", "count_star()")},
    ("tpcds", "54"): {0: ("segment", "SEGMENT")},
    ("tpcds", "79"): {2: ('main."substring"(s_city, 1, 30)', '"substring"(s_city, 1, 30)')},
    ("tpcds", "85"): {0: ("substring", '"substring"(r_reason_desc, 1, 20)'), 3: ("avg", "avg(wr_fee)")},
    ("tpcds", "87"): {0: ("count", "count_star()")},
    ("tpcds", "91"): {0: ("call_center", "Call_Center"), 1: ("call_center_name", "Call_Center_Name"), 2: ("manager", "Manager"), 3: ("returns_loss", "Returns_Loss")},
    ("tpcds", "96"): {0: ("count", "count_star()")},
}

def compare_headers(benchmark, name, actual, expected):
    differences = {i: (want, got) for i, (want, got) in enumerate(zip(expected, actual)) if want != got}
    allowed = HEADER_DIFFERENCES.get((benchmark, name), {})
    if len(actual) != len(expected) or differences != allowed:
        raise AssertionError(f"unreviewed or changed header differences: {differences!r}, expected {allowed!r}")
    return bool(differences)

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
    strict_passes = 0
    header_mapped_passes = 0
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
            mapped = compare_headers(args.benchmark, name, [c["name"] for c in cols], expected_header)
            if mapped:
                print(f"{label} {name}: REVIEWED HEADER DIFFERENCE {HEADER_DIFFERENCES[(args.benchmark, name)]!r}", flush=True)
            if len(rows) != len(expected) or data["rowCount"] != len(expected):
                raise AssertionError(f"row count mismatch: {len(rows)} vs {len(expected)}")
            for j, (row, want) in enumerate(zip(rows, expected)):
                if len(row) != len(cols) or len(want) != len(cols):
                    raise AssertionError(f"row {j}: column count mismatch")
                for k, (value, exp, col) in enumerate(zip(row, want, cols)):
                    if not equal(value, exp, col["encoding"]):
                        raise AssertionError(f"row {j} col {k}: {value!r} != {exp!r} ({col['encoding']})")
            if mapped:
                header_mapped_passes += 1
            else:
                strict_passes += 1
            print(f"{label} {name}: PASS rows={len(rows)} header={'reviewed-difference' if mapped else 'exact'}", flush=True)
        except Exception as exc:
            failures.append(name)
            print(f"{label} {name}: FAIL {exc}", flush=True)
    print(f"{label} typed result qualification: {count-len(failures)}/{count}; exact-header={strict_passes}; reviewed-header-difference={header_mapped_passes}", flush=True)
    if failures:
        raise SystemExit("Failed: " + ", ".join(failures))

if __name__ == "__main__":
    main()
