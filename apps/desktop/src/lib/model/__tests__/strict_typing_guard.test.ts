import { describe, it, expect } from 'vitest';
import fs from 'fs';
import path from 'path';

/**
 * v0.12 Rodada 2 (passo final): o guard original olhava
 * `src/engine/shared`/`src/engine/model` (motor TS, removido). `shared/*`
 * já tinha virado `src/lib/*` direto na Rodada 1 (frente D1) — não dá para
 * continuar varrendo ele sozinho sem reavaliar arquivo por arquivo (muita
 * coisa em `src/lib` usa `any` de propósito). O sucessor natural do antigo
 * `engine/model` (acesso ao modelo, sem avaliação DAX) é `src/lib/model`:
 * é o que este guard varre agora.
 */
function findSourceFiles(dir: string, fileList: string[] = []): string[] {
  if (!fs.existsSync(dir)) return fileList;
  for (const f of fs.readdirSync(dir)) {
    const full = path.join(dir, f);
    if (fs.statSync(full).isDirectory()) {
      if (!full.includes('__tests__')) {
        findSourceFiles(full, fileList);
      }
    } else if (full.endsWith('.ts') && !full.endsWith('.d.ts')) {
      fileList.push(full);
    }
  }
  return fileList;
}

describe('Strict Typing Guard for src/lib/model', () => {
  it('enforces 0 explicit any occurrences in src/lib/model', () => {
    const root = path.resolve(__dirname, '..');
    const targetDirs = [root];

    const violations: { file: string; line: number; text: string }[] = [];

    for (const dir of targetDirs) {
      const files = findSourceFiles(dir);
      for (const file of files) {
        const content = fs.readFileSync(file, 'utf-8');
        const lines = content.split('\n');

        lines.forEach((line, idx) => {
          const trimmed = line.trim();
          if (trimmed.startsWith('*') || trimmed.startsWith('//') || trimmed.startsWith('/*')) {
            return;
          }
          if (/\bany\b/.test(line)) {
            violations.push({
              file: path.relative(path.resolve(root, '..', '..'), file),
              line: idx + 1,
              text: trimmed,
            });
          }
        });
      }
    }

    if (violations.length > 0) {
      const formatted = violations.map(v => `${v.file}:${v.line} -> ${v.text}`).join('\n');
      expect.fail(`Regressão de tipagem estrita! Encontrado(s) ${violations.length} uso(s) de 'any' em src/lib/model:\n${formatted}`);
    }

    expect(violations.length).toBe(0);
  });
});
