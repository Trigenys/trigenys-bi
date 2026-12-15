"""Stage the candidate into the real desktop crate, never commit generated changes."""
from pathlib import Path
import shutil
import argparse
import hashlib
import re
parser=argparse.ArgumentParser()
parser.add_argument('--qualified-lock',type=Path,required=True)
args=parser.parse_args()
raw=args.qualified_lock.read_bytes()
assert hashlib.sha256(raw).hexdigest() == 'a0752740d853ecad070a8eb2d5d849bb75d1d30edb27d610fcdbf8557277e222', 'unexpected desktop lock'
lock=raw.decode('utf-8')
pattern=r'(\[\[package\]\]\nname = "duckdb"\n[\s\S]*?)(?=\n\[\[package\]\])'
match=re.search(pattern,lock)
assert match and ' "num-integer",' in match[0] and ' "num",' not in match[0]
lock=lock[:match.start()]+match[0].replace(' "num-integer",',' "num",\n "num-integer",')+lock[match.end():]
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
manifest.write_text(text.replace("[dependencies]\n",deps+'tempfile = "3"\n',1))
(app/"Cargo.lock").write_text(lock)
module=app/"src/connectors/mod.rs"
assert "pub mod sqlserver_native;" not in module.read_text()
with module.open("a") as f:f.write("\npub mod sqlserver_native;\n")
shutil.copyfile(root/"integrations/sql/sqlserver-desktop.rs",app/"src/connectors/sqlserver_native.rs")

shutil.copyfile(root/'integrations/sql/sqlserver-arrow.rs',app/'src/connectors/sqlserver_arrow.rs')
with module.open('a') as f:f.write('\nmod sqlserver_arrow;\n')
