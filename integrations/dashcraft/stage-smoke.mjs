import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, statSync, rmSync, realpathSync, mkdirSync, copyFileSync, constants, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';
import { createHash } from 'node:crypto';
import { inspectProject, DASHCRAFT_REVISION } from './inspect.mjs';

const [binary, fixture, stageOutput] = process.argv.slice(2);
assert.ok(binary && fixture, 'Usage: node stage-smoke.mjs <pinned dashcraft binary> <synthetic Acme fixture dir>');
const executable = realpathSync(resolve(binary));
const root = realpathSync(resolve(fixture));
const project = join(root, 'AcmeOutfitters.pbip');
const blobMap = join(root, 'blob-map.json');
const expected = JSON.parse(readFileSync(join(root, 'expected.json'), 'utf8'));
const temp = mkdtempSync(join(tmpdir(), 'trigenys-stage-'));
const run = args => execFileSync(executable, args, {
  encoding: 'utf8', timeout: 120_000, maxBuffer: 8 * 1024 * 1024,
  shell: false, windowsHide: true, cwd: root,
  env: { PATH: process.env.PATH || '', ...(process.platform === 'win32' ? { SystemRoot: process.env.SystemRoot || '' } : {}) },
  stdio: ['ignore', 'pipe', 'pipe'],
});
try {
  const inspected = inspectProject(executable, project);
  const modelPath = join(temp, 'model.json');
  const dataPath = join(temp, 'orders.parquet');
  const storesPath = join(temp, 'stores.parquet');
  const productsPath = join(temp, 'products.parquet');
  // Existing DashCraft operations. Only the known synthetic fixture is used here.
  // Never run these refresh/export commands on a customer project automatically.
  run(['export', project, '--model', '--format', 'json', '--out', modelPath]);
  assert.ok(statSync(modelPath).size <= 8 * 1024 * 1024);
  const model = JSON.parse(readFileSync(modelPath, 'utf8'));
  assert.equal(model.schemaVersion, 1);
  run(['export', project, '--table', 'Orders', '--format', 'parquet',
       '--out', dataPath, '--source', 'm', '--blob-map', blobMap]);
  assert.ok(statSync(dataPath).size <= 64 * 1024 * 1024);
  const parquet = readFileSync(dataPath);
  assert.ok(parquet.length > 12);
  assert.equal(parquet.subarray(0,4).toString('ascii'), 'PAR1');
  assert.equal(parquet.subarray(-4).toString('ascii'), 'PAR1');
  const footerSize = parquet.readUInt32LE(parquet.length - 8);
  assert.ok(footerSize > 0 && footerSize <= parquet.length - 12);
  for (const [table, path] of [['Stores', storesPath], ['Products', productsPath]]) {
    run(['export', project, '--table', table, '--format', 'parquet',
         '--out', path, '--source', 'm', '--blob-map', blobMap]);
    const data = readFileSync(path);
    assert.ok(data.length > 12 && data.length <= 64 * 1024 * 1024);
    assert.equal(data.subarray(0,4).toString('ascii'), 'PAR1');
    assert.equal(data.subarray(-4).toString('ascii'), 'PAR1');
  }
  // Stage all other M partitions, using only the pinned synthetic blob map.
  const remaining = [['Customers','customers'],['Returns','returns'],['Targets','targets'],['Web Sessions','web_sessions'],['Last Refreshed','last_refreshed']];
  for (const [table, slug] of remaining) {
    const path = join(temp, slug + '.parquet');
    run(['export', project, '--table', table, '--format', 'parquet',
         '--out', path, '--source', 'm', '--blob-map', blobMap]);
    const data = readFileSync(path);
    assert.ok(data.length > 12 && data.length <= 64 * 1024 * 1024);
    assert.equal(data.subarray(0,4).toString('ascii'), 'PAR1');
    assert.equal(data.subarray(-4).toString('ascii'), 'PAR1');
  }
  const sha256 = path => createHash('sha256').update(readFileSync(path)).digest('hex');
  const manifest = {
    schemaVersion: 1, upstream: DASHCRAFT_REVISION,
    source: 'synthetic-acme', inspected,
    metadata: { schemaVersion: model.schemaVersion, sha256: sha256(modelPath) },
    table: { name: 'Orders', expectedRows: expected.rowCounts.Orders,
      bytes: parquet.length, sha256: sha256(dataPath) },
    dimensions: {
      Stores: {sha256:sha256(storesPath), expectedRows:expected.rowCounts.Stores},
      Products: {sha256:sha256(productsPath), expectedRows:expected.rowCounts.Products}
    },
    otherTables: Object.fromEntries(remaining.map(([name,slug]) => [name,{file:slug+'.parquet',sha256:sha256(join(temp,slug+'.parquet')),expectedRows:expected.rowCounts[name]}])),
    oracleSha256: sha256(join(root,'expected.json')),
    expected: { rows: expected.rowCounts.Orders, units: expected.measures.unfiltered['Units Sold'].value, sales: expected.measures.unfiltered['Total Sales'].value },
    status: 'staged-container-check-only',
    pending: ['independent Parquet decoding and row-count verification', 'semantic mapping', 'VetroBI project commit']
  };
  if (stageOutput) {
    const dest = resolve(stageOutput);
    mkdirSync(dest, { recursive: false });
    copyFileSync(modelPath, join(dest, 'model.json'), constants.COPYFILE_EXCL);
    copyFileSync(dataPath, join(dest, 'orders.parquet'), constants.COPYFILE_EXCL);
    copyFileSync(storesPath, join(dest, 'stores.parquet'), constants.COPYFILE_EXCL);
    copyFileSync(productsPath, join(dest, 'products.parquet'), constants.COPYFILE_EXCL);
    for (const [,slug] of remaining) copyFileSync(join(temp,slug+'.parquet'),join(dest,slug+'.parquet'),constants.COPYFILE_EXCL);
    copyFileSync(join(root,'expected.json'),join(dest,'expected.json'),constants.COPYFILE_EXCL);
    writeFileSync(join(dest, 'manifest.json'), JSON.stringify(manifest, null, 2), { flag: 'wx' });
  }
  console.log(JSON.stringify(manifest, null, 2));
} finally { rmSync(temp, { recursive: true, force: true }); }
