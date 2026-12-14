import { describe, it, expect } from 'vitest';

describe('undoFalseColumnDedupeSuffix — dados incompletos', () => {
  it('não lança com etapas sem name (projetos antigos/fixtures)', async () => {
    const { undoFalseColumnDedupeSuffix } = await import('../dedupeColumns');
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const q: any = { id: 'q', name: 'Q', source: { kind: 'file', path: 'x.xlsx' }, steps: [{ id: 's1', op: 'promoteHeaders' }, { id: 's2', op: 'addCustomColumn', newColumn: 'A.1', expression: '1' }] };
    expect(() => undoFalseColumnDedupeSuffix(q)).not.toThrow();
  });
});
