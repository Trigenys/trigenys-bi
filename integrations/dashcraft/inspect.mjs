import { execFileSync } from 'node:child_process';
import { realpathSync, statSync } from 'node:fs';
import { isAbsolute } from 'node:path';

export const DASHCRAFT_REVISION = '31343b2f366d665f43a0658191df960ab87eee75';

// Development-only boundary. No UI, shell, refresh, writes, AI or remote source.
// Use an explicitly provisioned binary and an authorized local project.
export function inspectProject(binary, project, execute = execFileSync) {
  if (!isAbsolute(binary) || !isAbsolute(project)) throw new Error('Absolute paths required');
  const executable = realpathSync(binary);
  const input = realpathSync(project);
  if (!statSync(executable).isFile() || !statSync(input).isFile()) throw new Error('Expected local files');
  if (!/\.(pbix|pbip|pbit)$/i.test(input)) throw new Error('Unsupported input format');
  // Pass only a fixed argument vector, never a shell or user-provided CLI flags.
  // Exit 2 means error diagnostics; fail closed rather than treating partial output as success.
  const raw = execute(executable, ['inspect', input, '--json', '--no-expressions'], {
    encoding: 'utf8', timeout: 60_000, maxBuffer: 8 * 1024 * 1024,
    windowsHide: true, shell: false,
    env: { PATH: process.env.PATH || '', ...(process.platform === 'win32' ? { SystemRoot: process.env.SystemRoot || '' } : {}) },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  const doc = JSON.parse(raw);
  if (doc.schemaVersion !== 1 || !doc.counts || !Array.isArray(doc.reports) ||
      !Number.isSafeInteger(doc.counts.tables) || doc.counts.tables < 0 ||
      !Number.isSafeInteger(doc.counts.errors) || doc.counts.errors !== 0) {
    throw new Error('Unexpected or incomplete DashCraft inspection result');
  }
  return {
    revision: DASHCRAFT_REVISION,
    tables: doc.counts.tables,
    reports: doc.reports.length,
    measures: doc.counts.measures,
    warnings: doc.counts.warnings,
  };
}
