// Bug #2 (docs/V012.md): o dedupe de colunas do front-end (removido de
// `ensureQuery` em `useBiStore.ts`) comparava contra o esquema FINAL da
// tabela e sufixava colunas que nunca colidiram de verdade — reproduz a
// consulta real de `dCalendario.tmdl` (linhas 51-56) como ficou salva no
// IndexedDB do Luis, com "Semestre.1" e "Mês/Ano.1".
import { describe, it, expect } from 'vitest';
import { undoFalseColumnDedupeSuffix, migrateDedupedColumnSuffixes } from '../migrations/dedupeColumns';
import { EtlQuery, EtlStep } from '../../types/etl';

function dCalendarioQueryAsSavedWithBug(): EtlQuery {
  const steps: EtlStep[] = [
    { id: 's1', name: 'Added Conditional Column', op: 'addConditionalColumn', newColumn: 'Semestre.1', rules: [{ when: { column: 'Mês', op: 'lte', value: 6 }, then: 'S1' }], otherwise: 'S2' },
    { id: 's2', name: 'Changed Type', op: 'changeType', columns: [{ column: 'Semestre.1', type: 'text' }] },
    { id: 's3', name: 'Duplicated Column', op: 'duplicateColumn', column: 'Ano', newColumn: 'Ano - Copy' },
    { id: 's4', name: 'Merged Columns', op: 'mergeColumns', columns: ['First Characters', 'Ano - Copy'], separator: '/', newColumn: 'Mês/Ano.1' },
    { id: 's5', name: 'Capitalized Each Word', op: 'textTransform', columns: ['Mês/Ano.1'], fn: 'proper' },
  ];
  return { name: 'dCalendario', source: { kind: 'listDates', start: '#date(2026,4,1)', count: 275, stepDays: 1 }, steps };
}

describe('undoFalseColumnDedupeSuffix — migração do bug #2 (dedupe de colunas)', () => {
  it('desfaz sufixos .1 sem colisão real de etapa, e propaga a renomeação', () => {
    const fixed = undoFalseColumnDedupeSuffix(dCalendarioQueryAsSavedWithBug());
    const byId = (id: string) => fixed.steps.find(s => s.id === id)!;

    expect((byId('s1') as any).newColumn).toBe('Semestre');
    expect((byId('s2') as any).columns).toEqual([{ column: 'Semestre', type: 'text' }]);
    expect((byId('s4') as any).newColumn).toBe('Mês/Ano');
    expect((byId('s5') as any).columns).toEqual(['Mês/Ano']);
    // Nome sem relação (Ano - Copy) não é tocado.
    expect((byId('s3') as any).newColumn).toBe('Ano - Copy');
  });

  it('é idempotente (rodar duas vezes não muda nada na segunda)', () => {
    const once = undoFalseColumnDedupeSuffix(dCalendarioQueryAsSavedWithBug());
    const twice = undoFalseColumnDedupeSuffix(once);
    expect(twice).toEqual(once);
  });

  it('não mexe em nada quando não há sufixo nenhum (no-op, mesma referência)', () => {
    const clean: EtlQuery = {
      name: 'dCalendario',
      source: { kind: 'listDates' },
      steps: [{ id: 's1', name: 'Added Conditional Column', op: 'addConditionalColumn', newColumn: 'Semestre', rules: [], otherwise: 'S2' }],
    };
    expect(undoFalseColumnDedupeSuffix(clean)).toBe(clean);
  });

  it('não mexe quando há colisão REAL de nome de etapa (não dá para saber com segurança)', () => {
    const q: EtlQuery = {
      name: 't',
      source: { kind: 'inline', columns: ['A', 'B'], rows: [] },
      steps: [
        { id: 's1', name: 'Mesclado Adicionado', op: 'addCustomColumn', newColumn: 'Mesclado', expression: 'each 1' },
        { id: 's2', name: 'Mesclado Adicionado', op: 'addCustomColumn', newColumn: 'Mesclado.1', expression: 'each 2' },
      ],
    };
    const fixed = undoFalseColumnDedupeSuffix(q);
    expect(fixed).toBe(q); // etapas com nome repetido: colisão pode ser real, não mexe.
  });

  it('migrateDedupedColumnSuffixes aplica a todas as tabelas do mapa appliedSteps', () => {
    const map = { tbl_dCalendario: dCalendarioQueryAsSavedWithBug() };
    const migrated = migrateDedupedColumnSuffixes(map);
    expect((migrated.tbl_dCalendario.steps.find(s => s.id === 's1') as any).newColumn).toBe('Semestre');
  });
});
