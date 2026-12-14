import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { inspectProject } from './inspect.mjs';
const [binary, project] = process.argv.slice(2);
assert.ok(binary && project, 'Usage: node smoke.mjs <binary> <synthetic.pbip>');
const result = inspectProject(resolve(binary), resolve(project));
assert.ok(result.tables >= 1 && result.reports >= 1, 'Expected a populated synthetic model');
console.log(JSON.stringify(result, null, 2));
