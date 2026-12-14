import { describe, it, expect } from 'vitest';
import { Measure, Table } from '../../types/bi';
import {
  resolveExportColumn,
  buildExportFromCategorySeries,
  buildExportFromRawRows,
  exportFileName,
} from '../visualExport';

const tables: Table[] = [
  {
    id: 'tv',
    name: 'Vendas',
    originalName: 'Vendas',
    columns: [
      { id: 'c1', name: 'Produto', originalName: 'Produto', dataType: 'text' },
      { id: 'c2', name: 'Data', originalName: 'Data', dataType: 'date' },
      { id: 'c3', name: 'Valor', originalName: 'Valor', dataType: 'currency', format: '#,##0.00' },
      { id: 'c4', name: 'Ativo', originalName: 'Ativo', dataType: 'boolean' },
    ],
    rows: [],
  } as Table,
];

const measures: Measure[] = [
  { id: 'm1', name: 'Faturamento', tableName: 'Vendas', formula: 'SUM(Vendas[Valor])', format: 'currency', formatString: '#,##0.00' },
  { id: 'm2', name: 'Qtd Pedidos', tableName: 'Vendas', formula: 'COUNTROWS(Vendas)', format: 'integer' },
];

describe('visualExport', () => {
  it('resolveExportColumn: medida de moeda vira number com o formatString', () => {
    const col = resolveExportColumn('Σ Faturamento', tables, measures);
    expect(col).toEqual({ name: 'Σ Faturamento', dataType: 'number', numFormat: '#,##0.00' });
  });

  it('resolveExportColumn: medida inteira sem formatString ganha o formato padrão', () => {
    const col = resolveExportColumn('Qtd Pedidos', tables, measures);
    expect(col.dataType).toBe('number');
    expect(col.numFormat).toBe('#,##0');
  });

  it('resolveExportColumn: coluna de data e booleana', () => {
    expect(resolveExportColumn('Vendas.Data', tables, measures).dataType).toBe('date');
    expect(resolveExportColumn('Ativo', tables, measures).dataType).toBe('bool');
  });

  it('resolveExportColumn: coluna de moeda usa o Column.format quando presente', () => {
    expect(resolveExportColumn('Valor', tables, measures)).toEqual({
      name: 'Valor',
      dataType: 'number',
      numFormat: '#,##0.00',
    });
  });

  it('resolveExportColumn: campo desconhecido vira texto sem quebrar', () => {
    expect(resolveExportColumn('CampoInexistente', tables, measures)).toEqual({
      name: 'CampoInexistente',
      dataType: 'text',
    });
  });

  it('buildExportFromCategorySeries: uma linha por categoria, uma coluna por série', () => {
    const table = buildExportFromCategorySeries(
      'Produto',
      ['Caneta', 'Lápis'],
      [{ name: 'Σ Faturamento', data: [100, null] }],
      tables,
      measures
    );
    expect(table.columns.map(c => c.name)).toEqual(['Produto', 'Σ Faturamento']);
    expect(table.rows).toEqual([
      ['Caneta', 100],
      ['Lápis', null],
    ]);
  });

  it('buildExportFromRawRows: mantém a ordem dos campos pedidos', () => {
    const table = buildExportFromRawRows(
      ['Produto', 'Valor'],
      [{ Produto: 'Caneta', Valor: 10 }, { Produto: 'Lápis', Valor: null }],
      tables,
      measures
    );
    expect(table.columns.map(c => c.dataType)).toEqual(['text', 'number']);
    expect(table.rows).toEqual([
      ['Caneta', 10],
      ['Lápis', null],
    ]);
  });

  it('exportFileName: troca espaços/caracteres inválidos e mantém a extensão', () => {
    expect(exportFileName('Vendas por Região', 'csv')).toBe('Vendas_por_Região.csv');
    expect(exportFileName('A/B: teste?', 'xlsx')).toBe('A_B__teste_.xlsx');
    expect(exportFileName('', 'png')).toBe('visual.png');
  });
});
