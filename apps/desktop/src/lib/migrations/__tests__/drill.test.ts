import { describe, expect, it } from 'vitest';
import { migrateDrillConfigs } from '../drill';
import { migrateProjectState } from '../../migrations';
import { resolveMatrixRowLevels } from '../../drill';
import type { Page, Visual } from '../../../types/bi';

const vis = (over: Partial<Visual>): Visual => ({
  id: 'v',
  type: 'matrix',
  title: 'M',
  x: 0,
  y: 0,
  w: 300,
  h: 200,
  dataConfig: { tableId: 't' },
  formatConfig: { showTitle: true },
  ...over,
});
const page = (visuals: Visual[]): Page => ({ id: 'p', name: 'P', order: 0, visuals });

describe('migrateDrillConfigs', () => {
  it('matriz antiga de 2 níveis (xAxisField + drillFields[0]) vira matrixRowFields com os mesmos 2 níveis', () => {
    const old = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', drillFields: ['Produto'], yAxisFields: ['Valor'] } });
    const [p] = migrateDrillConfigs([page([old])]);
    const dc = p.visuals[0].dataConfig;
    expect(dc.matrixRowFields).toEqual(['Categoria', 'Produto']);
    // campos antigos preservados (exportação/outros leitores continuam funcionando)
    expect(dc.xAxisField).toBe('Categoria');
    expect(dc.drillFields).toEqual(['Produto']);
    expect(dc.yAxisFields).toEqual(['Valor']);
    // a matriz antiga só usava drillFields[0]: a migrada também tem exatamente 2 níveis
    const three = vis({ dataConfig: { tableId: 't', xAxisField: 'A', drillFields: ['B', 'C'] } });
    expect(migrateDrillConfigs([page([three])])[0].visuals[0].dataConfig.matrixRowFields).toEqual(['A', 'B']);
  });

  it('idempotente e não toca no que não precisa', () => {
    const flat = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria' } });
    const already = vis({ dataConfig: { tableId: 't', xAxisField: 'A', matrixRowFields: ['A', 'B', 'C'], drillFields: ['B'] } });
    const chart = vis({ type: 'column', dataConfig: { tableId: 't', xAxisField: 'Data', drillFields: ['X'] } });
    const pages = [page([flat, already, chart])];
    const out = migrateDrillConfigs(pages);
    // v0.12 Rodada 4 (Frente H): `flat` É uma matriz sem `matrixFormat` — ganha
    // o padrão explícito "tudo ligado" (`migrateMatrixSubtotals`), então deixa
    // de ser a MESMA referência (mesmo não tendo mudado nada de linhas/colunas).
    expect(out[0].visuals[0]).not.toBe(flat);
    expect(out[0].visuals[0].dataConfig.matrixFormat).toEqual({
      rowSubtotalsEnabled: true,
      columnSubtotalsEnabled: true,
      rowTotals: true,
      columnTotals: true,
    });
    // `already` também é matriz sem `matrixFormat`: mesmo motivo, não é mais a mesma referência.
    expect(out[0].visuals[1]).not.toBe(already);
    expect(out[0].visuals[1].dataConfig.matrixRowFields).toEqual(['A', 'B', 'C']);
    expect(out[0].visuals[2]).toBe(chart);
    expect(migrateDrillConfigs(migrateDrillConfigs(pages))).toEqual(out);
  });

  it('não liga a hierarquia de data automática em visuais antigos (não grava drillMode)', () => {
    const chart = vis({ type: 'line', dataConfig: { tableId: 't', xAxisField: 'Data' } });
    const out = migrateDrillConfigs([page([chart])]);
    expect(out[0].visuals[0].dataConfig.drillMode).toBeUndefined();
  });

  it('entrada inválida não quebra', () => {
    expect(migrateDrillConfigs(undefined as unknown as Page[])).toBeUndefined();
    expect(migrateDrillConfigs([{ id: 'p', name: 'P', order: 0 } as unknown as Page])).toHaveLength(1);
  });

  it('migrateProjectState aplica a migração: a matriz antiga abre com os mesmos 2 níveis', () => {
    const state = migrateProjectState({
      tables: [{ id: 't', name: 'T', columns: [{ name: 'Categoria', dataType: 'text' }, { name: 'Produto', dataType: 'text' }], rows: [] }],
      pages: [page([vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', drillFields: ['Produto'] } })])],
    });
    const dc = state.pages[0].visuals[0].dataConfig;
    expect(dc.matrixRowFields).toEqual(['Categoria', 'Produto']);
    expect(resolveMatrixRowLevels(dc, () => 'text').map(l => l.field)).toEqual(['Categoria', 'Produto']);
  });

  it('v0.11 Rodada 2 (Frente I): a legenda antiga vira o 1º nível de matrixColumnFields', () => {
    const withLegend = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', legendField: 'Regiao', yAxisFields: ['Valor'] } });
    const [p] = migrateDrillConfigs([page([withLegend])]);
    const dc = p.visuals[0].dataConfig;
    expect(dc.matrixColumnFields).toEqual(['Regiao']);
    // legendField preservado (exportação/outros leitores continuam funcionando)
    expect(dc.legendField).toBe('Regiao');
  });

  it('migração de colunas é idempotente e não roda sem legenda nem sobrescreve matrixColumnFields já definido', () => {
    const noLegend = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria' } });
    const already = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', legendField: 'Regiao', matrixColumnFields: ['Regiao', 'Cidade'] } });
    const explicitlyEmpty = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', legendField: 'Regiao', matrixColumnFields: [] } });
    const pages = [page([noLegend, already, explicitlyEmpty])];
    const out = migrateDrillConfigs(pages);
    // v0.12 Rodada 4 (Frente H): as três são matrizes sem `matrixFormat` —
    // nenhuma fica com a MESMA referência (ganham o padrão "tudo ligado"),
    // mas nenhuma delas tem `matrixColumnFields` tocado (continua o mesmo teste de antes).
    expect(out[0].visuals[0]).not.toBe(noLegend);
    expect(out[0].visuals[0].dataConfig.matrixColumnFields).toBeUndefined();
    expect(out[0].visuals[1]).not.toBe(already);
    expect(out[0].visuals[1].dataConfig.matrixColumnFields).toEqual(['Regiao', 'Cidade']); // já tinha: não sobrescreve
    expect(out[0].visuals[2]).not.toBe(explicitlyEmpty);
    expect(out[0].visuals[2].dataConfig.matrixColumnFields).toEqual([]); // [] já é "definido": idempotente
    expect(migrateDrillConfigs(migrateDrillConfigs(pages))).toEqual(out);
  });
});

describe('migrateMatrixSubtotals (v0.12 Rodada 4, Frente H)', () => {
  it('matriz antiga (sem matrixFormat) ganha o padrão explícito "tudo ligado"', () => {
    const old = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria' } });
    const [p] = migrateDrillConfigs([page([old])]);
    expect(p.visuals[0].dataConfig.matrixFormat).toEqual({
      rowSubtotalsEnabled: true,
      columnSubtotalsEnabled: true,
      rowTotals: true,
      columnTotals: true,
    });
  });

  it('idempotente: não sobrescreve matrixFormat já definido (mesmo parcial/custom)', () => {
    const custom = vis({ dataConfig: { tableId: 't', xAxisField: 'Categoria', matrixFormat: { rowSubtotalsEnabled: false } } });
    const [p] = migrateDrillConfigs([page([custom])]);
    expect(p.visuals[0]).toBe(custom);
    expect(p.visuals[0].dataConfig.matrixFormat).toEqual({ rowSubtotalsEnabled: false });
  });

  it('não roda em visuais que não são matriz', () => {
    const chart = vis({ type: 'column', dataConfig: { tableId: 't', xAxisField: 'Categoria' } });
    const [p] = migrateDrillConfigs([page([chart])]);
    expect(p.visuals[0]).toBe(chart);
    expect(p.visuals[0].dataConfig.matrixFormat).toBeUndefined();
  });
});
