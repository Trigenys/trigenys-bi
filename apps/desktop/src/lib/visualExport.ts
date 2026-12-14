// v0.13 Rodada 2, Frente D (docs/V013.md §D): monta as colunas/linhas que
// vão para o Rust (`export_visual_csv`/`export_visual_xlsx`) a partir dos
// dados JÁ FILTRADOS E AGREGADOS que o `VisualCard` usa para desenhar o
// visual (categorias+séries da consulta nativa, ou as linhas brutas da
// tabela/matriz). Este arquivo não fala com o Tauri — só decide TIPO e
// FORMATO de cada coluna (número com o formato da medida, data, texto)
// e empilha os valores na ordem das colunas, para o Rust escrever o
// xlsx com `write_number_with_format`/`write_datetime_with_format`.
import { Column, DataType, Measure, Table } from '../types/bi';
import { ExportColumn as BridgeExportColumn } from '../bridge/tauriBridge';

export type ExportCellType = 'number' | 'date' | 'text' | 'bool';

export interface ExportTable {
  columns: BridgeExportColumn[];
  rows: unknown[][];
}

/** Formato de número padrão por `Measure.format`, quando a medida não tem
 * `formatString` explícito — usado também para colunas cruas do tipo
 * `currency`/`percentage`/`number`. */
function defaultNumFormat(kind: Measure['format'] | DataType | undefined): string | undefined {
  switch (kind) {
    case 'currency':
      return '#,##0.00';
    case 'percentage':
      return '0.0%';
    case 'integer':
      return '#,##0';
    case 'number':
      return '#,##0.############';
    default:
      return undefined;
  }
}

/** Resolve o tipo/formato de exportação de um campo "Tabela.Coluna" ou
 * "Σ Medida" a partir do modelo. Um campo não encontrado vira texto (não
 * quebra a exportação, só perde o formato especial). */
export function resolveExportColumn(fieldLabel: string, tables: Table[], measures: Measure[]): BridgeExportColumn {
  const bareName = fieldLabel.replace(/^Σ\s*/, '').trim();
  const measure = measures.find(m => m.name.toLowerCase() === bareName.toLowerCase());
  if (measure) {
    return {
      name: fieldLabel,
      dataType: measure.format === 'percentage' || measure.format === 'currency' || measure.format === 'integer' || measure.format === 'number'
        ? 'number'
        : 'text',
      numFormat: measure.formatString || defaultNumFormat(measure.format),
    };
  }
  let column: Column | undefined;
  if (bareName.includes('.')) {
    const [tableRef, colName] = bareName.split('.', 2);
    const table = tables.find(t => t.id === tableRef || t.name === tableRef);
    column = table?.columns.find(c => c.name.toLowerCase() === colName.toLowerCase());
  } else {
    for (const table of tables) {
      column = table.columns.find(c => c.name.toLowerCase() === bareName.toLowerCase());
      if (column) break;
    }
  }
  if (!column) return { name: fieldLabel, dataType: 'text' };
  switch (column.dataType) {
    case 'number':
    case 'currency':
    case 'percentage':
      return { name: fieldLabel, dataType: 'number', numFormat: column.format || defaultNumFormat(column.dataType) };
    case 'date':
      return { name: fieldLabel, dataType: 'date' };
    case 'boolean':
      return { name: fieldLabel, dataType: 'bool' };
    default:
      return { name: fieldLabel, dataType: 'text' };
  }
}

/** Visuais de categoria+série (barra/linha/pizza/rosca/cascata/funil/
 * cartão múltiplo/segmentação/matriz simples de 1 nível): uma linha por
 * categoria, uma coluna por série — exatamente como o visual mostra. */
export function buildExportFromCategorySeries(
  xFieldLabel: string,
  categories: string[],
  series: { name: string; data: (number | null)[] }[],
  tables: Table[],
  measures: Measure[]
): ExportTable {
  const columns: BridgeExportColumn[] = [
    resolveExportColumn(xFieldLabel || 'Categoria', tables, measures),
    ...series.map(s => resolveExportColumn(s.name, tables, measures)),
  ];
  const rows: unknown[][] = categories.map((cat, i) => [cat, ...series.map(s => s.data[i] ?? null)]);
  return { columns, rows };
}

/** Visual tabela/linhas brutas: uma coluna por campo bruto, na ordem em
 * que aparecem nas linhas (já filtradas pelo chamador). */
export function buildExportFromRawRows(
  fieldOrder: string[],
  rows: Record<string, unknown>[],
  tables: Table[],
  measures: Measure[]
): ExportTable {
  const columns = fieldOrder.map(f => resolveExportColumn(f, tables, measures));
  const dataRows = rows.map(r => fieldOrder.map(f => r[f] ?? null));
  return { columns, rows: dataRows };
}

/** Nome de arquivo seguro a partir do título do visual. */
export function exportFileName(title: string, extension: string): string {
  const safe = (title || 'visual').trim().replace(/[\\/:*?"<>|]+/g, '_').replace(/\s+/g, '_');
  return `${safe || 'visual'}.${extension}`;
}
