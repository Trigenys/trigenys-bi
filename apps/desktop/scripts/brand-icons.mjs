import { execFileSync } from 'node:child_process';
import { readFileSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const source = resolve(root, 'public/trigenys-bi.svg');
const output = resolve(root, 'src-tauri/icons');
const cli = resolve(root, 'node_modules/@tauri-apps/cli/tauri.js');
// Use the installed, lockfile-pinned Tauri icon generator, never download a
// separate converter or interpolate a shell command.
execFileSync(process.execPath, [cli, 'icon', source, '--output', output], {
  cwd: root, stdio: 'inherit', timeout: 120_000
});
const conf = JSON.parse(readFileSync(resolve(root, 'src-tauri/tauri.conf.json'), 'utf8'));
const report = {};
for (const name of conf.bundle.icon) {
  const path = resolve(root, 'src-tauri', name);
  assert.ok(statSync(path).size > 16, 'Missing generated icon: ' + name);
  const bytes = readFileSync(path);
  if (name.endsWith('.png')) {
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    assert.equal(bytes.readUInt32BE(16), bytes.readUInt32BE(20));
  } else if (name.endsWith('.ico')) {
    assert.equal(bytes.subarray(0, 4).toString('hex'), '00000100');
    assert.ok(bytes.readUInt16LE(4) > 0);
  } else if (name.endsWith('.icns')) {
    assert.equal(bytes.subarray(0, 4).toString('ascii'), 'icns');
  }
  report[name] = createHash('sha256').update(bytes).digest('hex');
}
console.log('Native Trigenys BI icon hashes:', JSON.stringify(report, null, 2));
