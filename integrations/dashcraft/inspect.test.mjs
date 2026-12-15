import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtempSync, writeFileSync, rmSync, realpathSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inspectProject, DASHCRAFT_REVISION } from './inspect.mjs';

test('fixed read-only argv; output is bounded and validated', () => {
  const dir = mkdtempSync(join(tmpdir(), 'trigenys-dashcraft-'));
  try {
    const binary = join(dir, 'dashcraft');
    const project = join(dir, 'demo with spaces.pbip');
    writeFileSync(binary, 'mock'); writeFileSync(project, '{}');
    const result = inspectProject(binary, project, (exe, args, opts) => {
      assert.equal(exe, realpathSync(binary));
      assert.deepEqual(args, ['inspect', realpathSync(project), '--json', '--no-expressions']);
      assert.equal(opts.shell, false); assert.equal(opts.timeout, 60_000);
      assert.equal(opts.maxBuffer, 8 * 1024 * 1024);
      return JSON.stringify({ schemaVersion: 1, counts: { tables: 2, measures: 3, errors: 0, warnings: 0 }, reports: [{}] });
    });
    assert.deepEqual(result, { revision: DASHCRAFT_REVISION, tables: 2, reports: 1, measures: 3, warnings: 0 });
    assert.throws(() => inspectProject(binary, project, () => '{"schemaVersion":2}'), /Unexpected/);
    assert.throws(() => inspectProject(binary, project, () => JSON.stringify({schemaVersion:1,counts:{tables:2,errors:1},reports:[]})), /Unexpected/);
    assert.throws(() => inspectProject(binary, project, () => { throw new Error('exit 2'); }), /exit 2/);
    assert.throws(() => inspectProject('dashcraft', project), /Absolute/);
  } finally { rmSync(dir, {recursive:true,force:true}); }
});
