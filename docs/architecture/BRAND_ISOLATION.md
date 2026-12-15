# Trigenys BI brand and runtime isolation (increment 1)

Stacked on PR #8, not a released application.

- Trigenys product/window identity, independent Tauri identifier and WiX upgrade GUID.
- Reuse existing React welcome/ribbon; local Trigenys SVG and favicon. Existing reports, DAX, ETL and model remain unchanged.
- Disable legacy PrismBI migration at startup, isolate native project cache and keyring (no legacy read/delete fallback).
- Remove upstream update IPC registration and auto-check on startup; bridge rejects update requests; update modal is not mounted and its welcome/ribbon buttons are removed. Upstream updater implementation and tests retained for reference, not reachable via registered commands.
- Remove inherited file associations and Linux package replacement metadata until branded OS integration is reviewed.
- Pending: upstream trust URLs/key and unused implementation or move to reference, replace native installer icons, check every remaining storage namespace and CLI identity, external AI/network policy, localization FR/XAF, tests and MSI co-install/uninstall proof. No installable release until complete.
