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
python3 - "$out" "$fixture" <<'PY'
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

# Independently pinned visual-identity and geometry oracle for the eight
# decorative records that the native renderer does not yet support.
expected_rectangles = {
    "1f11f6d134656218a0c1", "a7c66460647c2f31f219",
    "59abfff274b9da052748", "73a4b46ae84c53908089",
    "923adeb43119cf2eccfc", "e75a27703fdb37682083",
    "9b2792b8239b52dc5cbc",
}
arrow_id = "6ee78332f30e000101aa"

def decorations(project):
    result = {}
    for path in project.glob("*.Report/definition/pages/*/visuals/*/visual.json"):
        data = json.loads(path.read_text(encoding="utf-8-sig"))
        visual = data.get("visual", {})
        kind = visual.get("visualType")
        if kind not in ("shape", "basicShape"):
            continue
        identity = data["name"]
        assert identity not in result, "Duplicate decoration identity"
        result[identity] = {
            "location": path.relative_to(project).as_posix(),
            "kind": kind,
            "position": {k:data["position"][k] for k in ("x","y","z","width","height")},
            "objects": visual["objects"],
            "container": visual.get("visualContainerObjects", {}),
        }
    return result

def literal(obj, card, key):
    return obj[card][0]["properties"][key]["expr"]["Literal"]["Value"]

def color(obj, card, key):
    return obj[card][0]["properties"][key]["solid"]["color"]["expr"]["Literal"]["Value"]

source = decorations(Path(sys.argv[2]))
converted = decorations(root / "project")
assert set(source) == expected_rectangles | {arrow_id}
assert converted == source, "Conversion changed decoration geometry, layering or styling"
for identity in expected_rectangles:
    item = source[identity]
    assert item["kind"] == "shape"
    assert item["position"] == {"x":0,"y":0,"z":0,"width":1280,"height":64}
    props = item["objects"]
    assert literal(props,"shape","tileShape") == "'rectangle'"
    assert literal(props,"fill","show") == "true"
    assert color(props,"fill","fillColor") == "'#1F3A2E'"
    assert literal(props,"fill","transparency") == "0D"
    assert literal(props,"outline","show") == "false"
arrow = source[arrow_id]
assert arrow["kind"] == "basicShape"
assert arrow["position"] == {"x":24,"y":392,"z":12000,"width":200,"height":24}
assert literal(arrow["objects"],"general","shapeType") == "'arrow'"
assert color(arrow["objects"],"fill","fillColor") == "'#D9C9A3'"
assert color(arrow["objects"],"line","lineColor") == "'#2F6B4F'"
print("ACME decoration oracle: 7 rectangles, 1 arrow; source vs converted properties match")

PY
