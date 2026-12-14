/**
 * v0.10 Frente G: consultas de drill e matriz N níveis.
 *
 * v0.12 Rodada 2 Frente D2: o app é só desktop — o caminho nativo
 * (`query_visual_native`, src-tauri/src/dax/query_planner.rs) é o único que
 * existe agora. Este módulo monta a requisição e converte a resposta; o
 * fallback TS (`queryLevelsTs`/`queryMatrixTs` sobre `FilterContext`) saiu
 * inteiro — não tinha mais nenhum consumidor fora de testes do próprio motor
 * TS (ver o relatório da frente D2).
 */
import { Filter, Visual } from '../../../types/bi';
import { normalizeNativeFilterValues } from '../blankMember';
import {
  DrillFilterSpec,
  DrillLevel,
  concatLevelLabels,
  levelValueLabel,
} from '../../../lib/drill';
import type { NativeVisualQueryRequest, NativeVisualQueryResult, NativeMatrixNodeDto } from '../../../bridge/tauriBridge';

export interface LevelQueryResult {
  categories: string[];
  /** Valor de cada nível agrupado, alinhado com `categories`. */
  categoryKeys: unknown[][];
  series: { name: string; data: (number | null)[] }[];
}

export interface MatrixNode {
  key: unknown;
  label: string;
  values: (number | null)[];
  rowTotal: number | null;
  hasChildren: boolean;
  expanded: boolean;
  children: MatrixNode[];
}

export interface MatrixQueryResult {
  seriesNames: string[];
  rows: MatrixNode[];
  columnTotals: (number | null)[];
  grandTotal: number | null;
  /** v0.11 Rodada 2 (Frente I): árvore de colunas quando a matriz tem N níveis
   * nas colunas (`matrixColumnFields`). `rows[].values`/`columnTotals` ficam
   * alinhados com a ordem DFS das colunas VISÍVEIS desta árvore (folha ou
   * subtotal recolhido), nunca com `seriesNames` (que fica vazio aqui). */
  columnHeader?: MatrixColumnNode[];
}

export interface MatrixColumnNode {
  key: unknown;
  label: string;
  value: number | null;
  hasChildren: boolean;
  expanded: boolean;
  /** v0.13 Rodada 2, Frente F: grupo expandido com subtotal de coluna ligado
   * para este nível — ver `HierarchicalMatrix`'s `flattenVisibleColumns`. */
  showSubtotal?: boolean;
  children: MatrixColumnNode[];
}

// ---------------------------------------------------------------------------
// Montagem da requisição nativa e conversão da resposta
// ---------------------------------------------------------------------------

export function toNativeLevels(levels: DrillLevel[]) {
  return levels.map(l => ({ field: l.field, datePart: l.datePart ?? null }));
}

export function toNativeDrillFilters(filters: DrillFilterSpec[]) {
  return filters.map(f => ({ field: f.field, datePart: f.datePart ?? null, value: f.value ?? null }));
}

/** Mesma conversão de filtros do relatório usada pelo VisualCard para o caminho nativo.
 *
 * v0.11 Rodada 2, Frente H/E (bug fix): preserva `f.operator` em vez de
 * espalhar `f.value` direto em `values` — um filtro `between` (segmentador
 * "Entre" / janelas de data relativa) guarda seu intervalo como
 * `value: [from, to]`, e sem o operador isso virava uma lista IN com só as
 * duas pontas (match apenas em `from` e `to`, nunca no meio). O Rust
 * (`NativeFilterInput.operator`, `FilterContext::range_filters`) usa o
 * operador para aplicar um range real — ver o mesmo fix em `VisualCard.tsx`.
 */
export function toNativeFilters(filters: Filter[]): NativeVisualQueryRequest['filters'] {
  return filters
    .map(f => ({
      tableId: f.tableId,
      column: f.column,
      operator: f.operator,
      // v0.12 (membro em branco): um segmentador que selecionou "Sem dados"
      // (sentinela do motor para o membro em branco, ver `blankMember.ts`)
      // ainda guarda a STRING em `selectedValues` (a lista HTML só aceita
      // strings) — troca de volta para `null` aqui, no limite com o Rust,
      // para que o filtro vire `ValueKey::Blank` de fato (inclui os órfãos
      // do fato), não um filtro de texto que nunca bate com nada.
      values: normalizeNativeFilterValues(Array.isArray(f.value) ? f.value : f.value !== undefined && f.value !== '' ? [f.value] : []),
    }))
    .filter(f => f.values.length > 0);
}

export function baseNativeRequest(visual: Visual, filters: Filter[]): NativeVisualQueryRequest {
  return {
    visualId: visual.id,
    visualType: visual.type,
    tableId: visual.dataConfig.tableId,
    xAxisField: visual.dataConfig.xAxisField,
    legendField: visual.dataConfig.legendField,
    yAxisFields: visual.dataConfig.yAxisFields || [],
    aggregation: visual.dataConfig.aggregation,
    filters: toNativeFilters(filters),
  };
}

export function levelsFromNative(res: NativeVisualQueryResult, levels: DrillLevel[]): LevelQueryResult {
  const keys = res.categoryKeys || [];
  return {
    categories: res.categories.map((c, i) => (keys[i] ? concatLevelLabels(levels, keys[i]) : c)),
    categoryKeys: keys,
    series: res.series,
  };
}

export function matrixFromNative(res: NativeVisualQueryResult, levels: DrillLevel[]): MatrixQueryResult {
  const conv = (n: NativeMatrixNodeDto, depth: number): MatrixNode => ({
    key: n.key,
    label: levelValueLabel(levels[depth] ?? levels[levels.length - 1], n.key),
    values: n.values,
    rowTotal: n.rowTotal ?? null,
    hasChildren: n.hasChildren,
    expanded: n.expanded,
    children: (n.children || []).map(c => conv(c, depth + 1)),
  });
  return {
    seriesNames: res.series.map(s => s.name),
    rows: (res.matrix?.rows || []).map(n => conv(n, 0)),
    columnTotals: res.matrix?.columnTotals || [],
    grandTotal: res.matrix?.grandTotal ?? null,
    columnHeader: undefined,
  };
}

/** v0.11 Rodada 2 (Frente I): mesma conversão de `matrixFromNative`, mas
 * recebendo também os níveis de COLUNA para rotular `matrix.columnHeader`. */
export function matrixFromNativeWithColumns(res: NativeVisualQueryResult, rowLevels: DrillLevel[], columnLevels: DrillLevel[]): MatrixQueryResult {
  const base = matrixFromNative(res, rowLevels);
  const header = res.matrix?.columnHeader;
  if (!header) return base;
  const convCol = (n: NonNullable<typeof header>[number], depth: number): MatrixColumnNode => ({
    key: n.key,
    label: levelValueLabel(columnLevels[depth] ?? columnLevels[columnLevels.length - 1], n.key),
    value: n.value,
    hasChildren: n.hasChildren,
    expanded: n.expanded,
    showSubtotal: n.showSubtotal,
    children: (n.children || []).map(c => convCol(c, depth + 1)),
  });
  return { ...base, columnHeader: header.map(n => convCol(n, 0)), seriesNames: [] };
}
