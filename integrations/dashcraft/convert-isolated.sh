#!/usr/bin/env bash
# Synthetic CI only. No host paths other than fixed binary, fixture and fresh output.
set -euo pipefail
binary="$(realpath "$1")"
fixture="$(realpath "$2")"
stage="$(realpath "$3")"
test -f "$binary"
test -f "$fixture/AcmeOutfitters.pbip"
test -d "$stage"
out="$stage/conversion"
mkdir "$out"
name="trigenys-dashcraft-convert-$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
cleanup() { docker rm -f "$name" >/dev/null 2>&1 || true; }
trap cleanup EXIT
# Ubuntu 24.04 matches the explicitly pinned ubuntu-24.04 build runner. CI-only boundary.
docker pull ubuntu:24.04
timeout --kill-after=10s 180s docker run --rm --name "$name" \
  --network none --read-only --cap-drop ALL --security-opt no-new-privileges \
  --memory 2g --cpus 2 --pids-limit 128 --ulimit fsize=67108864:67108864 \
  --tmpfs /tmp:rw,noexec,nosuid,size=64m --user "$(id -u):$(id -g)" \
  --mount "type=bind,source=$binary,target=/opt/dashcraft,readonly" \
  --mount "type=bind,source=$fixture,target=/input,readonly" \
  --mount "type=bind,source=$out,target=/output" \
  --env HOME=/tmp --workdir /tmp ubuntu:24.04 /bin/sh -eu -c '
    /opt/dashcraft inspect /input/AcmeOutfitters.pbip --json --no-expressions > /output/before.json
    /opt/dashcraft convert /input/AcmeOutfitters.pbip --to pbip --out /output/project
    set -- /output/project/*.pbip
    test "$#" -eq 1
    test -f "$1"
    /opt/dashcraft inspect "$1" --json --no-expressions > /output/after.json
  '
python3 - "$out" <<'PY'
import json, sys
from pathlib import Path
root = Path(sys.argv[1])
files = list(root.rglob("*"))
assert len(files) <= 2000, "Too many output paths"
assert all(not p.is_symlink() and (p.is_dir() or p.is_file()) for p in files)
assert sum(p.stat().st_size for p in files if p.is_file()) <= 64 * 1024 * 1024
before, after = [json.loads((root / (n+".json")).read_text()) for n in ("before","after")]
assert before["schemaVersion"] == after["schemaVersion"] == 1
keys = ["tables","columns","measures","relationships","reports","pages","visuals"]
for key in keys:
    assert before["counts"][key] == after["counts"][key], key
assert after["counts"]["errors"] == 0
assert after["counts"]["tables"] == 11 and after["counts"]["measures"] == 33 and after["counts"]["reports"] == 3
assert len(list((root/"project").glob("*.pbip"))) == 1
print("DashCraft isolated semantic roundtrip:", {k:after["counts"][k] for k in keys})
PY
