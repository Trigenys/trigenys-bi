import json
import sys
from pathlib import Path
from decimal import Decimal
root = Path(sys.argv[1])
def read(name):
    return json.loads((root / (name + ".json")).read_text())
assert read("health") == {"status": "ok"}
assert any(x["name"] == "TrigenysSynthetic" for x in read("models"))
assert any(x["name"] == "Sales" for x in read("tables"))
assert read("valid")["valid"] is True
result = read("query")
assert len(result) == 1
rows = result[0]["rows"]
assert len(rows) == 1 and len(rows[0]) == 2, rows
assert [Decimal(str(x)) for x in rows[0]] == [Decimal(4000), Decimal(3)], rows
print("dax-rs REST synthetic result: total=4000; rows=3; discovery and validation PASS")
blank = read("blank")
assert len(blank) == 1 and len(blank[0]["columns"]) == 2
assert blank[0]["rows"] == [[None, "0"]], blank
table = read("rows")
assert len(table) == 1 and len(table[0]["columns"]) == 2
assert table[0]["rows"] == [["1","1500"],["2","2500"],["3",None]], table
print("REST rectangular row-major results and BLANK preservation PASS")
