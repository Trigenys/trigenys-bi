import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { analyzeImpact } from '../../.impact-test-runtime/src/impact/engine.mjs';
const config = JSON.parse(readFileSync(new URL('../appfactory-impact.json', import.meta.url), 'utf8'));
const full = ['frontend','rust','windows','windows-package','sql-analytical'];
const cases = [
  ['SQL engine', ['apps/desktop/src-tauri/src/engine/typed_sql.rs'], ['rust','windows','sql-analytical']],
  ['DAX engine', ['apps/desktop/src-tauri/src/dax/mod.rs'], ['rust','windows']],
  ['SQL corpus', ['integrations/sql/qualify-tpch.py'], ['rust','sql-analytical']],
  ['SQL workflow', ['.github/workflows/sql-tpch.yml'], ['rust']],
  ['Frontend component', ['apps/desktop/src/components/data/DataView.tsx'], ['frontend','windows']],
  ['DAX fixtures', ['apps/desktop/tests/dax-corpus/example.json'], ['frontend','rust','windows']],
  ['Native dependency', ['apps/desktop/src-tauri/Cargo.lock'], full],
  ['Frontend dependency', ['apps/desktop/pnpm-lock.yaml'], full],
  ['Tauri config', ['apps/desktop/src-tauri/tauri.conf.json'], full],
  ['Native entrypoint', ['apps/desktop/src-tauri/src/main.rs'], full],
  ['Installer icon', ['apps/desktop/src-tauri/icons/icon.ico'], full],
  ['Packaging', ['apps/desktop/packaging/aur/PKGBUILD'], full],
  ['Control policy', ['.github/appfactory-impact.json'], full],
  ['Unknown path', ['unknown/critical.file'], full],
  ['Empty or manual range', [], full],
  ['Mixed changes', ['integrations/sql/qualify-tpch.py','apps/desktop/src-tauri/Cargo.toml'], full],
  ['Docs only', ['docs/architecture/example.md'], []],
];
for (const [name, paths, gates] of cases) {
  test(name, () => {
    assert.deepEqual([...analyzeImpact(config, paths).gates].sort(), [...gates].sort());
  });
}
