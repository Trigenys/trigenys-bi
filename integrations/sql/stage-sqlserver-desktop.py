"""Stage the candidate into the real desktop crate, never commit generated changes."""
from pathlib import Path
import shutil
import argparse
import hashlib
import re
parser=argparse.ArgumentParser()
parser.add_argument('--qualified-lock',type=Path,default=Path(__file__).resolve().with_name('sqlserver-qualified-Cargo.lock'))
args=parser.parse_args()
raw=args.qualified_lock.read_bytes()
actual=hashlib.sha256(raw).hexdigest()
assert actual == 'a0752740d853ecad070a8eb2d5d849bb75d1d30edb27d610fcdbf8557277e222', f'unexpected desktop lock: {actual}; CRLF={raw.count(bytes([13,10]))}'
print(f'Qualified source lock SHA256: {actual}')
lock=raw.decode('utf-8')
pattern=r'(\[\[package\]\]\nname = "duckdb"\n[\s\S]*?)(?=\n\[\[package\]\])'
match=re.search(pattern,lock)
assert match and ' "num-integer",' in match[0] and ' "num",' not in match[0]
lock=lock[:match.start()]+match[0].replace(' "num-integer",',' "num",\n "num-integer",')+lock[match.end():]
# Add the two exact registry packages needed for IPC (no global re-resolution).
def add_package(before, block):
    global lock
    marker='[[package]]\nname = "'+before+'"\n'
    assert marker in lock
    lock=lock.replace(marker,block+'\n\n'+marker,1)
add_package("arrow-ord", '''[[package]]
name = "arrow-ipc"
version = "60.2.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "3d6fe9198046b67abf4e3e3ef70de2d705099975bdc2a7d9f0661675a978a083"
dependencies = [
 "arrow-array",
 "arrow-buffer",
 "arrow-data",
 "arrow-schema",
 "arrow-select",
 "flatbuffers",
]''')
add_package("flate2", '''[[package]]
name = "flatbuffers"
version = "25.2.10"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "1045398c1bfd89168b5fd3f1fc11f6e70b34f6f66300c87d44d3de849463abf1"
dependencies = [
 "bitflags 2.13.2",
 "rustc_version",
]''')
app_block=re.search(r'(\[\[package\]\]\nname = "trigenys-bi"\n[\s\S]*?)(?=\n\[\[package\]\])',lock)
assert app_block and ' "calamine",' in app_block[0]
lock=lock[:app_block.start()]+app_block[0].replace(' "calamine",',' "arrow-ipc",\n "calamine",',1)+lock[app_block.end():]
root=Path(__file__).resolve().parents[2]
app=root/"apps/desktop/src-tauri"
manifest=app/"Cargo.toml"
text=manifest.read_text()
pin="597d2932c8fdabd8bac153feadd012d6180d2bf9"
deps=f'[dependencies]\nmssql-rs = {{ git = "https://github.com/microsoft/mssql-rs", rev = "{pin}" }}\nmssql-tds = {{ git = "https://github.com/microsoft/mssql-rs", rev = "{pin}" }}\ntokio = {{ version = "1", features = ["macros", "rt-multi-thread", "time"] }}\n'
assert text.count("[dependencies]\n")==1
assert "mssql-rs =" not in text
assert text.count('tempfile = "3"\n')==1
text=text.replace('tempfile = "3"\n','')
manifest.write_text(text.replace("[dependencies]\n",deps+'tempfile = "3"\narrow-ipc = { version = "=60.2.0", default-features = false }\n',1))
(app/"Cargo.lock").write_bytes(lock.encode("utf-8"))
print(f"Candidate desktop lock SHA256: {hashlib.sha256(lock.encode('utf-8')).hexdigest()}")
module=app/"src/connectors/mod.rs"
assert "pub mod sqlserver_native;" not in module.read_text()
with module.open("a") as f:f.write("\npub mod sqlserver_native;\n")
shutil.copyfile(root/"integrations/sql/sqlserver-desktop.rs",app/"src/connectors/sqlserver_native.rs")

shutil.copyfile(root/'integrations/sql/sqlserver-arrow.rs',app/'src/connectors/sqlserver_arrow.rs')
with module.open('a') as f:f.write('\nmod sqlserver_arrow;\n')
