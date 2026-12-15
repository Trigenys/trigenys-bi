"""CI-only staging of pinned DashCraft CLI; no publication or installer change."""
import hashlib
import importlib.util
import json
from pathlib import Path
import shutil
import subprocess
import sys

REVISION = "31343b2f366d665f43a0658191df960ab87eee75"
TARGET = "x86_64-pc-windows-msvc"
root = Path(sys.argv[1]).resolve(strict=True)
stage = Path(sys.argv[2]).resolve()
assert subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip() == REVISION
stage.mkdir(parents=True, exist_ok=False)
resource = stage / "resources" / "dashcraft"
resource.mkdir(parents=True)
evidence = stage / "evidence"
evidence.mkdir()
binary = root / "target" / TARGET / "release" / "dashcraft.exe"
assert binary.is_file() and binary.stat().st_size > 0
with binary.open("rb") as f:
    assert f.read(2) == b"MZ", "Expected Windows PE executable"
    f.seek(60)
    offset = int.from_bytes(f.read(4), "little")
    assert offset < binary.stat().st_size - 6
    f.seek(offset)
    assert f.read(4) == b"PE\0\0"
    assert int.from_bytes(f.read(2), "little") == 0x8664, "Expected x64"
shutil.copyfile(binary, resource / "dashcraft.exe")
for name in ["LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "THIRD_PARTY_NOTICES.md"]:
    shutil.copyfile(root / name, resource / name)
# Reuse upstream license-inventory functions, scoped to only this CLI/target.
# Do not install or compile the unrelated DashCraft frontend.
spec = importlib.util.spec_from_file_location("dashcraft_license_inventory", root / "scripts" / "license-inventory.py")
assert spec and spec.loader
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)
mod.ROOT_CRATES = ["dashcraft-cli"]
mod.TARGETS = [TARGET]
packages = mod.rust_packages()
assert packages
mod.write_texts(resource / "THIRD_PARTY_LICENSES.txt", mod.rust_texts(packages))
entries = [{"name": p["name"], "version": p["version"], "license": mod.normalize_license(p["license"]),
            "noticeFound": bool(mod.license_files(Path(p["manifest_path"]).parent))}
           for p in packages]
entries.sort(key=lambda x: (x["name"], x["version"]))
(evidence / "dependencies.json").write_text(json.dumps(entries, indent=2), encoding="utf-8")
def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()
manifest = {"schemaVersion": 1, "sourceRevision": REVISION, "target": TARGET,
            "status": "CI_CANDIDATE_NOT_APPROVED",
            "files": [{"path": p.name, "bytes": p.stat().st_size, "sha256": digest(p)}
                      for p in sorted(resource.iterdir())],
            "dependencyCount": len(entries),
            "withoutNotice": sum(not p["noticeFound"] for p in entries),
            "unknownLicense": sum(p["license"] == "UNKNOWN" for p in entries)}
(evidence / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
print(json.dumps(manifest, indent=2))
