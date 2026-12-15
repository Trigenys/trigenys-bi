# Alpha 0.1.0-alpha.1 readiness

Product metadata uses a consistent prerelease version across package.json, Cargo.toml, Cargo.lock, Tauri config and app version UI. WiX explicit numeric version 0.1.0.1; independent package and CLI identity. Internal vetrobi_lib name intentionally retained for compatibility with existing Rust tests and modules. Original upstream author attribution, source provenance and 0BSD notice retained. Inherited updater implementation is compiled only in unit tests; its old IPC commands and state removed. No update trust from VetroBI in the production binary. Existing application and model schema remain unchanged.

Shared AppFactory release workflow now supports pnpm, but distribution remains disabled. Before making a downloadable MSI available: inventory dependency notices and bundled resources; verify license obligations and vulnerabilities; confirm isolated installation/uninstall and executable identity; smoke launch on Windows; review external AI/data source connections and remaining inherited storage paths; explicitly approve public Alpha scope and unsigned installer status. A CI build is not distribution approval. DashCraft enhanced desktop migration and Enterprise are not included in this Alpha scope.

Refs #4 #5, AppFactory Project Automation PR #201. No published release, no new infrastructure.
