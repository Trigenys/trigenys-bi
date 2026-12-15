"""Original synthetic data; no customer records, no upstream code copied."""
import json
from pathlib import Path
import sys
import duckdb

root = Path(sys.argv[1]).resolve()
models, datasets = root / "models", root / "datasets"
models.mkdir(parents=True, exist_ok=False)
datasets.mkdir(parents=True, exist_ok=False)
con = duckdb.connect(":memory:")
con.execute("CREATE TABLE Sales (Id BIGINT, Amount BIGINT)")
con.execute("INSERT INTO Sales VALUES (1, 1500), (2, 2500), (3, NULL)")
con.execute("COPY Sales TO '" + str(datasets / "sales.parquet").replace("'", "''") + "' (FORMAT PARQUET)")
con.close()
model = {"name":"TrigenysSynthetic","culture":"en-US","tables":[{"name":"Sales","dataSource":"sales.parquet","columns":[{"name":"Id","dataType":"int64"},{"name":"Amount","dataType":"int64"}],"measures":[{"name":"Total Sales","expression":"SUM(Sales[Amount])"}]}],"relationships":[]}
(models / "synthetic.json").write_text(json.dumps(model), encoding="utf-8")
