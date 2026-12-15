#!/bin/sh
set -eu
cd /tmp
dax-rs --hostname localhost --port 3000 --models-root /fixture/models --datasets-root /fixture/datasets > /tmp/server.log 2>&1 &
pid=$!
cleanup() { kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; cat /tmp/server.log; }
trap cleanup EXIT
i=0
until wget -q -T 2 -O /out/health.json http://127.0.0.1:3000/health; do
  kill -0 "$pid"
  i=$((i + 1))
  test "$i" -lt 60
  sleep 1
done
wget -q -T 15 -O /out/models.json http://127.0.0.1:3000/models
wget -q -T 15 -O /out/tables.json http://127.0.0.1:3000/models/TrigenysSynthetic/tables
wget -q -T 15 -O /out/valid.json --header='Content-Type: text/plain' --post-data='EVALUATE ROW("Total", [Total Sales])' http://127.0.0.1:3000/models/TrigenysSynthetic/dax/validate
wget -q -T 15 -O /out/query.json --header='Content-Type: text/plain' --post-data='EVALUATE ROW("Total", [Total Sales], "Rows", COUNTROWS(Sales))' http://127.0.0.1:3000/models/TrigenysSynthetic/dax/evaluate
wget -q -T 15 -O /out/blank.json --header='Content-Type: text/plain' --post-data='EVALUATE ROW("Blank", BLANK(), "Zero", 0)' http://127.0.0.1:3000/models/TrigenysSynthetic/dax/evaluate
wget -q -T 15 -O /out/rows.json --header='Content-Type: text/plain' --post-data='EVALUATE Sales ORDER BY Sales[Id]' http://127.0.0.1:3000/models/TrigenysSynthetic/dax/evaluate
