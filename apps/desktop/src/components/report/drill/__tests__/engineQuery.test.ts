import { describe, it, expect } from 'vitest';
import { Filter, Visual } from '../../../../types/bi';
import { DrillLevel } from '../../../../lib/drill';

// v0.12 Rodada 2 Frente D2: o fallback TS (`queryLevelsTs`/`queryMatrixTs`,
// testado aqui antes com fixtures próprias) saiu de `engineQuery.ts` — o app
// é só desktop, o único caminho é o nativo (Rust). O que resta deste arquivo
// testa só a conversão requisição/resposta do caminho nativo, que continua.

const visual = (over: Partial<Visual['dataConfig']>, type: Visual['type'] = 'column'): Visual => ({
  id: 'v1',
  type,
  title: 'V',
  x: 0,
  y: 0,
  w: 400,
  h: 300,
  dataConfig: { tableId: 'fv', ...over },
  formatConfig: { showTitle: true },
});

const plain = (field: string): DrillLevel => ({ field, caption: field });
const datePart = (part: DrillLevel['datePart']): DrillLevel => ({ field: 'Data', datePart: part, caption: String(part) });

describe('conversões do caminho nativo (contrato com query_planner.rs)', () => {
  it('requisição: níveis e filtros de drill com datePart explícito (null para campo simples)', async () => {
    const { toNativeLevels, toNativeDrillFilters, baseNativeRequest } = await import('../engineQuery');
    expect(toNativeLevels([plain('Regiao'), datePart('year')])).toEqual([
      { field: 'Regiao', datePart: null },
      { field: 'Data', datePart: 'year' },
    ]);
    expect(toNativeDrillFilters([{ field: 'Data', datePart: 'year', value: 2024 }, { field: 'Regiao', value: 'Sul' }])).toEqual([
      { field: 'Data', datePart: 'year', value: 2024 },
      { field: 'Regiao', datePart: null, value: 'Sul' },
    ]);
    const f: Filter = { id: 'f', level: 'report', tableId: 'fv', column: 'Cliente', operator: 'in', value: ['c1'] };
    expect(baseNativeRequest(visual({ xAxisField: 'Regiao', yAxisFields: ['Clientes'] }), [f]).filters).toEqual([
      { tableId: 'fv', column: 'Cliente', operator: 'in', values: ['c1'] },
    ]);
  });

  it('bug fix v0.11 Rodada 2: filtro "between" preserva o operador em vez de virar IN com só as duas pontas', async () => {
    // Regressão: toNativeFilters/baseNativeRequest espalhavam f.value direto em
    // `values` sem levar f.operator, então um filtro `between` (segmentador
    // "Entre" / data relativa, que guarda `value: [from, to]`) virava uma lista
    // IN com só os dois extremos — perdendo tudo no meio do intervalo. Isso
    // vale tanto para o drill quanto para a matriz (ambos passam por
    // `baseNativeRequest`/`toNativeFilters`).
    const { toNativeFilters, baseNativeRequest } = await import('../engineQuery');
    const between: Filter = {
      id: 'f2',
      level: 'report',
      tableId: 'fv',
      column: 'Data',
      operator: 'between',
      value: ['2024-01-01', '2024-12-31'],
    };
    expect(toNativeFilters([between])).toEqual([
      { tableId: 'fv', column: 'Data', operator: 'between', values: ['2024-01-01', '2024-12-31'] },
    ]);
    expect(baseNativeRequest(visual({ xAxisField: 'Regiao', yAxisFields: ['Clientes'] }), [between]).filters).toEqual([
      { tableId: 'fv', column: 'Data', operator: 'between', values: ['2024-01-01', '2024-12-31'] },
    ]);
  });

  it('resposta: rótulos refeitos a partir das chaves (partes de data em PT-BR)', async () => {
    const { levelsFromNative, matrixFromNative } = await import('../engineQuery');
    const lv = levelsFromNative(
      { categories: ['2024 1'], categoryKeys: [[2024, 1]], series: [{ name: 'Total', data: [12] }], queryTimeMs: 1, engine: 'rust-native' },
      [datePart('year'), datePart('quarter')]
    );
    expect(lv.categories).toEqual(['2024 Trim 1']);
    const mx = matrixFromNative(
      {
        categories: ['2024'],
        series: [{ name: 'Total', data: [16] }],
        queryTimeMs: 1,
        engine: 'rust-native',
        matrix: {
          rows: [
            {
              key: 2024,
              label: '2024',
              values: [16],
              rowTotal: null,
              hasChildren: true,
              expanded: true,
              children: [{ key: 3, label: '3', values: [16], rowTotal: null, hasChildren: false, expanded: false, children: [] }],
            },
          ],
          columnTotals: [26],
          grandTotal: null,
        },
      },
      [datePart('year'), datePart('month')]
    );
    expect(mx.rows[0].label).toBe('2024');
    expect(mx.rows[0].children[0].label).toBe('março');
    expect(mx.columnTotals).toEqual([26]);
    expect(mx.seriesNames).toEqual(['Total']);
  });
});
