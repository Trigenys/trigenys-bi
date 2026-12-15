"""Windows candidate characterization only; synthetic inputs, no desktop execution."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile

REV = "81e14e5567fab1b88236e0b89c6741e8aa5f8f58"

def run(args, timeout=90):
    result = subprocess.run([str(x) for x in args], stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=timeout, check=True,
                            encoding="utf-8", errors="strict", shell=False)
    if len(result.stdout.encode("utf-8")) > 16 * 1024 * 1024:
        raise RuntimeError("Synthetic output exceeded qualification bound")
    return result.stdout

def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()

def inventory(root):
    return {p.relative_to(root).as_posix(): digest(p) for p in root.rglob("*") if p.is_file()}

def main():
    upstream, candidate, fixture = (Path(x).resolve(strict=True) for x in sys.argv[1:])
    assert os.name == "nt"
    assert run(["git", "-C", upstream, "rev-parse", "HEAD"]).strip() == REV
    launcher = upstream / "target/release/sandboxrs.exe"
    resource = candidate / "resources/dashcraft"
    dashcraft = resource / "dashcraft.exe"
    manifest = json.loads((candidate / "evidence/manifest.json").read_text(encoding="utf-8"))
    expected = next(x["sha256"] for x in manifest["files"] if x["path"] == "dashcraft.exe")
    assert digest(dashcraft) == expected
    doctor = json.loads(run([launcher, "doctor", "--json"]))
    assert any(x["usable"] for x in doctor["backends"]), "No isolation backend"
    with tempfile.TemporaryDirectory(prefix="bi-isolation-") as work:
        root = Path(work)
        scratch, ro, hidden, copied = [root / n for n in ("scratch", "readonly", "hidden", "fixture")]
        for d in (scratch, ro, hidden):
            d.mkdir()
        shutil.copytree(fixture, copied)
        for d in (ro, hidden):
            (d / "sentinel.txt").write_text("synthetic-control", encoding="utf-8")
        probe = ro / "probe.exe"
        run(["rustup", "run", "1.99.1", "rustc", Path(__file__).with_name("isolation-probe.rs"),
             "-C", "target-feature=+crt-static", "-o", probe])
        def isolated(exe, args):
            result = json.loads(run([launcher, "exec", "--json", "--workspace", scratch,
                "--ro", ro, "--ro", copied, "--ro", resource,
                "--timeout-ms", "60000", "--max-memory-bytes", "2147483648",
                "--max-processes", "4", "--", exe, *args]))
            assert result["backend"] in ("appcontainer", "windows-sandbox-api")
            assert result["exit_code"] == 0
            return result
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(4)
            addr = "127.0.0.1:" + str(listener.getsockname()[1])
            args = [ro, hidden, scratch, addr]
            control = json.loads(run([probe, *args]))
            keys = {"read", "ro_write", "hidden_read", "hidden_write", "scratch_write", "network"}
            assert set(control) == keys and all(control.values()), "Native control invalid"
            for d, name in [(ro, "attempt.txt"), (hidden, "attempt.txt"), (scratch, "probe.txt")]:
                (d / name).unlink()
            before = inventory(copied)
            result = isolated(probe, args)
            observed = json.loads(result["stdout"])
            assert observed == {"read": True, "ro_write": False, "hidden_read": False,
                                "hidden_write": False, "scratch_write": True, "network": False}, observed
            assert not (ro / "attempt.txt").exists()
            assert not (hidden / "attempt.txt").exists()
            assert (scratch / "probe.txt").read_bytes() == b"synthetic"
            inspected = isolated(dashcraft, ["inspect", copied / "AcmeOutfitters.pbip", "--json", "--no-expressions"])
            assert inspected["backend"] == result["backend"]
            doc = json.loads(inspected["stdout"])
            counts = doc["counts"]
            assert doc["schemaVersion"] == 1
            assert all(counts[k] == v for k,v in {"tables":11,"measures":33,"relationships":8,"reports":3,"pages":8,"visuals":81,"errors":0,"warnings":0}.items()), counts
            assert inventory(copied) == before
            assert digest(dashcraft) == expected
        evidence = {"status":"CI_CANDIDATE_ONLY", "sourceRevision":REV,
            "resolvedLockSha256":digest(upstream / "Cargo.lock"),
            "launcherSha256":digest(launcher), "dashcraftSha256":expected,
            "backend":result["backend"],"nativeControl":control,"isolatedControl":observed,
            "counts":counts,"fixtureUnchanged":True,
            "limitations":["loopback only; not a full network audit","no production output streaming bound or customer input",
                           "dependency resolution recorded, not independently pinned","no standard-user qualification in this gate"]}
        (candidate / "evidence/isolation.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")
        print(json.dumps(evidence, indent=2))

if __name__ == "__main__":
    main()
