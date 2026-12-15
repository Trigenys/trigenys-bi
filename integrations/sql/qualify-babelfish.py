"""Execute reviewed original Babelfish T-SQL batches through SQLGlot and Trigenys."""
import argparse
import os
from pathlib import Path
import re
import subprocess
import json
from sqlglot import transpile
from sqlglot.errors import ErrorLevel

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--bridge", type=Path, required=True)
    args = parser.parse_args()
    name = "babel_select_distinct_top"
    source = (args.root / "input" / (name+".sql")).read_text()
    expected = (args.root / "expected" / (name+".out")).read_text()
    assert "~~ERROR" not in expected
    batches = [s.strip() for s in re.split(r"(?im)^\s*GO\s*$", source) if s.strip()]
    blocks = re.findall(r"(?ms)^~~START~~\s*\n(.*?)^~~END~~", expected)
    assert len(batches) == 9 and len(blocks) == 6, "upstream inventory drift"
    answers = []
    for block in blocks:
        types, *rows = block.strip("\n").splitlines()
        assert types in ("int", "varchar")
        answers.append((types, [r.split("#!#") for r in rows]))
    translated = []
    kinds = []
    for batch in batches:
        # Strip only whole-line SQL comments, not expressions or result data.
        batch = "\n".join(l for l in batch.splitlines() if not l.lstrip().startswith("--"))
        sqls = transpile(batch, read="tsql", write="duckdb", error_level=ErrorLevel.RAISE,
                         unsupported_level=ErrorLevel.RAISE)
        assert len(sqls) == 1 and sqls[0], "unexpected translation cardinality"
        kind = sqls[0].split()[0].upper()
        assert kind in ("SELECT","CREATE","INSERT","DROP"), kind
        translated.append(sqls[0])
        kinds.append(kind)
    assert kinds.count("SELECT") == 6
    env = dict(os.environ, TRIGENYS_TYPED_CORPUS="0")
    run = subprocess.run([str(args.bridge)], input="".join(json.dumps(s)+"\n" for s in translated),
                         text=True, capture_output=True, timeout=90, env=env, check=True)
    lines = iter(run.stdout.splitlines())
    passed = 0
    for index, (kind, sql) in enumerate(zip(kinds, translated), 1):
        header = next(lines).split("\t")
        if header[0] == "E":
            raise AssertionError(f"batch {index}: {bytes.fromhex(header[1]).decode()} ({sql})")
        if kind != "SELECT":
            assert header[0] == "S", header
            continue
        assert header[0] == "R" and len(header) == 4, header
        _, cols, rows, families = header
        typ, wanted = answers[passed]
        assert int(cols) == 1 and families == {"int":"I","varchar":"T"}[typ], header
        actual = [[bytes.fromhex(v).decode() for v in next(lines).split("\t")] for _ in range(int(rows))]
        assert actual == wanted, f"batch {index}: {actual!r} != {wanted!r}"
        passed += 1
        print(f"BABELFISH {name} batch={index} PASS rows={len(actual)}", flush=True)
    assert next(lines, None) is None, "unexpected trailing output"
    assert passed == 6
    print("BABELFISH qualification: 6/6 result comparisons, 9/9 batches", flush=True)

if __name__ == "__main__":
    main()
