"""Stage the candidate into the real desktop crate, never commit generated changes."""
from pathlib import Path
import shutil
root=Path(__file__).resolve().parents[2]
app=root/"apps/desktop/src-tauri"
manifest=app/"Cargo.toml"
text=manifest.read_text()
pin="597d2932c8fdabd8bac153feadd012d6180d2bf9"
deps=f'[dependencies]\nmssql-rs = {{ git = "https://github.com/microsoft/mssql-rs", rev = "{pin}" }}\nmssql-tds = {{ git = "https://github.com/microsoft/mssql-rs", rev = "{pin}" }}\ntokio = {{ version = "1", features = ["macros", "rt-multi-thread", "time"] }}\n'
assert text.count("[dependencies]\n")==1
assert "mssql-rs =" not in text
manifest.write_text(text.replace("[dependencies]\n",deps,1))
module=app/"src/connectors/mod.rs"
assert "pub mod sqlserver_native;" not in module.read_text()
with module.open("a") as f:f.write("\npub mod sqlserver_native;\n")
shutil.copyfile(root/"integrations/sql/sqlserver-desktop.rs",app/"src/connectors/sqlserver_native.rs")
