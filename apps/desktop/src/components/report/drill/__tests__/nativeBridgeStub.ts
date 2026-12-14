/**
 * v0.12 Rodada 2 Frente D2: mock de teste para a bridge Tauri (NÃO É MOTOR DE
 * PRODUÇÃO). O app desktop só tem o caminho nativo (Rust) agora — o fallback
 * TS que existia em `engineQuery.ts` (`queryLevelsTs`/`queryMatrixTs`) saiu de
 * lá, mas o `jsdom` dos testes não tem um Tauri real para responder
 * `query_visual_native`/`query_table_native`. Este arquivo reimplementa (só
 * para teste) o mesmo agrupamento que o Rust faz, sobre o `globalDataEngine`
 * (`ModelAccess`) que os testes já semeiam com `setSchema`, e devolve as
 * respostas no formato nativo (`NativeVisualQueryResult`) — os componentes de
 * produção (`VisualCard`/`useVisualDrill`) não sabem a diferença.
 *
 * Uso: `vi.mock('.../bridge/tauriBridge', async () => { const actual = await
 * vi.importActual(...); const { nativeBridgeOverrides } = await
 * import('./nativeBridgeStub'); return { ...actual, ...nativeBridgeOverrides }; });`
 */
import type { ModelAccess } from '../../../../lib/model/modelAccess';
import type { Filter, Table, Visual } from '../../../../types/bi';
import { FilterContext, filterContextFromUIFilters, isBlank, evalSimpleMeasureFormula } from './testFilterContext';
import { parseNumber } from '../../../../lib/valueParser';
import { buildSortByLookup, sortPermutation } from '../../../../lib/visualSort';
import type {
  NativeVisualQueryRequest,
  NativeVisualQueryResult,
  NativeMatrixNodeDto,
  NativeTableQueryRequest,
  NativeTableQueryResult,
} from '../../../../bridge/tauriBridge';

interface DrillLevelLike {
  field: string;
  datePart?: string | null;
}
interface DrillFilterLike {
  field: string;
  datePart?: string | null;
  value: unknown;
}

interface ResolvedColumn {
  table: Table;
  col: string;
}

function resolveColumn(model: ModelAccess, base: Table, raw: string): ResolvedColumn {
  const clean = raw.trim();
  if (clean.includes('.')) {
    const [t, c] = clean.split('.', 2);
    const found = model.getTable(t);
    if (found) return { table: found, col: found.columns.find(x => x.name.toLowerCase() === c.toLowerCase())?.name ?? c };
  }
  const own = base.columns.find(c => c.name.toLowerCase() === clean.toLowerCase());
  if (own) return { table: base, col: own.name };
  for (const t of model.getTables()) {
    const c = t.columns.find(x => x.name.toLowerCase() === clean.toLowerCase());
    if (c) return { table: t, col: c.name };
  }
  return { table: base, col: clean };
}

const blankValue = (v: unknown) => v === null || v === undefined || v === '' || isBlank(v);

function datePartValue(raw: unknown, part: 'year' | 'quarter' | 'month' | 'day'): number | null {
  if (blankValue(raw)) return null;
  const d = raw instanceof Date ? raw : new Date(String(raw));
  if (Number.isNaN(d.getTime())) return null;
  if (part === 'year') return d.getUTCFullYear();
  if (part === 'quarter') return Math.floor(d.getUTCMonth() / 3) + 1;
  if (part === 'month') return d.getUTCMonth() + 1;
  return d.getUTCDate();
}

function applyLevelFilter(ctx: FilterContext, rc: ResolvedColumn, level: DrillLevelLike, value: unknown) {
  if (level.datePart) {
    const part = level.datePart as 'year' | 'quarter' | 'month' | 'day';
    const want = value === null || value === undefined ? null : Number(value);
    ctx.setColumnFilter(
      rc.table.id,
      rc.col,
      { tableId: rc.table.id, column: rc.col, predicate: (v: unknown) => datePartValue(v, part) === want },
      true
    );
    return;
  }
  ctx.setColumnFilter(
    rc.table.id,
    rc.col,
    {
      tableId: rc.table.id,
      column: rc.col,
      ...(blankValue(value) ? { predicate: (v: unknown) => blankValue(v) } : { allowedValues: new Set([value]) }),
    },
    true
  );
}

function baseContext(model: ModelAccess, visual: Visual, base: Table, filters: Filter[], drill: DrillFilterLike[]) {
  const ctx = filterContextFromUIFilters(filters, model, visual.id);
  for (const df of drill) applyLevelFilter(ctx, resolveColumn(model, base, df.field), df, df.value);
  return ctx;
}

function compareKeys(a: unknown, b: unknown): number {
  if (blankValue(a)) return blankValue(b) ? 0 : -1;
  if (blankValue(b)) return 1;
  if (typeof a === 'number' && typeof b === 'number') return a - b;
  return String(a).localeCompare(String(b), 'pt-BR', { sensitivity: 'base', numeric: true });
}

function distinctKeys(model: ModelAccess, ctx: FilterContext, rc: ResolvedColumn, level: DrillLevelLike): unknown[] {
  const seen = new Map<string, unknown>();
  for (const r of ctx.getFilteredRows(rc.table.id, model)) {
    const raw = r[rc.col];
    const key = level.datePart ? datePartValue(raw, level.datePart as 'year' | 'quarter' | 'month' | 'day') : blankValue(raw) ? null : raw;
    const id = typeof key === 'string' ? `s:${key.toLowerCase()}` : `v:${String(key)}`;
    if (!seen.has(id)) seen.set(id, key);
  }
  const values = Array.from(seen.values());
  if (!level.datePart) {
    const meta = rc.table.columns.find(c => c.name.toLowerCase() === rc.col.toLowerCase());
    if (meta?.sortByColumn) {
      const lookup = buildSortByLookup(rc.table.rows, rc.col, meta.sortByColumn);
      if (lookup.size > 0) {
        const perm = sortPermutation(values, k => {
          const s = blankValue(k) ? '' : String(k);
          return lookup.has(s) ? lookup.get(s) : k;
        }, 'asc');
        return perm.map(i => values[i]);
      }
    }
  }
  return values.sort(compareKeys);
}

function aggregate(values: unknown[], agg: string): number | null {
  const present = values.filter(v => !blankValue(v));
  switch (agg) {
    case 'COUNT':
      return present.length || null;
    case 'DISTINCTCOUNT':
      return new Set(present.map(v => String(v).toLowerCase())).size || null;
    default: {
      const nums = present.map(v => parseNumber(v).value).filter((n): n is number => typeof n === 'number' && Number.isFinite(n));
      if (!nums.length) return null;
      if (agg === 'AVG' || agg === 'AVERAGE') return nums.reduce((a, b) => a + b, 0) / nums.length;
      if (agg === 'MIN') return Math.min(...nums);
      if (agg === 'MAX') return Math.max(...nums);
      if (agg === 'NONE') return nums[0];
      return nums.reduce((a, b) => a + b, 0);
    }
  }
}

function evalField(model: ModelAccess, ctx: FilterContext, base: Table, field: string, aggOpt?: string): number | null {
  const clean = field.replace(/^Σ\s*/, '').trim();
  const m = model.getMeasure ? model.getMeasure(clean) : undefined;
  if (m) {
    const v = evalSimpleMeasureFormula(m.formula, model, ctx);
    if (blankValue(v)) return null;
    const n = typeof v === 'number' ? v : Number(v);
    return Number.isFinite(n) ? n : null;
  }
  const rc = resolveColumn(model, base, clean);
  const agg = !aggOpt || aggOpt === 'NONE' ? 'SUM' : aggOpt;
  return aggregate(
    ctx.getFilteredRows(rc.table.id, model).map(r => r[rc.col]),
    agg
  );
}

interface SeriesEval {
  names: string[];
  values(ctx: FilterContext): (number | null)[];
  rowTotal(ctx: FilterContext): number | null;
}

function seriesEval(model: ModelAccess, visual: Visual, base: Table, ctx: FilterContext): SeriesEval {
  const dc = visual.dataConfig;
  const fields = (dc.yAxisFields || []).map(f => f.replace(/^Σ\s*/, '').trim());
  const agg = dc.aggregation;
  if (dc.legendField) {
    const rc = resolveColumn(model, base, dc.legendField);
    const legendLevel: DrillLevelLike = { field: dc.legendField };
    const keys = distinctKeys(model, ctx, rc, legendLevel).filter(k => !blankValue(k));
    const primary = fields[0];
    return {
      names: keys.map(k => String(k)),
      values: c =>
        keys.map(k => {
          if (!primary) return null;
          const lc = c.clone();
          applyLevelFilter(lc, rc, legendLevel, k);
          return evalField(model, lc, base, primary, agg);
        }),
      rowTotal: c => (primary ? evalField(model, c, base, primary, agg) : null),
    };
  }
  return {
    names: fields,
    values: c => fields.map(f => evalField(model, c, base, f, agg)),
    rowTotal: () => null,
  };
}

interface LevelQueryResult {
  categories: string[];
  categoryKeys: unknown[][];
  series: { name: string; data: (number | null)[] }[];
}

const MAX_LEVEL_CATEGORIES = 10_000;
const MAX_MATRIX_NODES = 50_000;

function queryLevels(
  model: ModelAccess,
  visual: Visual,
  filters: Filter[],
  levels: DrillLevelLike[],
  drillFilters: DrillFilterLike[]
): LevelQueryResult {
  const base = model.getTable(visual.dataConfig.tableId);
  if (!base || levels.length === 0) return { categories: [], categoryKeys: [], series: [] };
  const ctx = baseContext(model, visual, base, filters, drillFilters);
  const series = seriesEval(model, visual, base, ctx);
  const cols = levels.map(l => resolveColumn(model, base, l.field));
  const out: LevelQueryResult = { categories: [], categoryKeys: [], series: series.names.map(name => ({ name, data: [] })) };
  let count = 0;

  const walk = (c: FilterContext, depth: number, keys: unknown[]) => {
    for (const k of distinctKeys(model, c, cols[depth], levels[depth])) {
      if (count >= MAX_LEVEL_CATEGORIES) return;
      const cc = c.clone();
      applyLevelFilter(cc, cols[depth], levels[depth], k);
      const path = [...keys, k];
      if (depth + 1 < levels.length) {
        walk(cc, depth + 1, path);
        continue;
      }
      const vals = series.values(cc);
      if (vals.length > 0 && vals.every(v => v === null)) continue;
      count++;
      out.categories.push(path.map(String).join(' '));
      out.categoryKeys.push(path);
      vals.forEach((v, i) => out.series[i].data.push(v));
    }
  };
  walk(ctx, 0, []);
  return out;
}

interface ColumnFilterStep {
  rc: ResolvedColumn;
  level: DrillLevelLike;
  key: unknown;
}
interface ColumnLeaf {
  steps: ColumnFilterStep[];
}

interface ExpansionCheck {
  depth: number;
  expanded: Set<string>;
  collapsed: Set<string>;
}

/** Mesma fórmula de `lib/drill.ts::isMatrixPathExpanded` (depth + overrides individuais). */
function isExpandedPath(exp: ExpansionCheck, path: unknown[]): boolean {
  const id = JSON.stringify(path);
  if (exp.collapsed.has(id)) return false;
  if (exp.expanded.has(id)) return true;
  return path.length - 1 < exp.depth;
}

function buildColumnTree(
  model: ModelAccess,
  base: Table,
  ctx: FilterContext,
  levels: DrillLevelLike[],
  expansion: ExpansionCheck,
  primaryField: string,
  agg: string | undefined,
  depth: number,
  path: unknown[],
  steps: ColumnFilterStep[],
  leavesOut: ColumnLeaf[]
): NonNullable<NonNullable<NativeVisualQueryResult['matrix']>['columnHeader']> {
  const rc = resolveColumn(model, base, levels[depth].field);
  const keys = distinctKeys(model, ctx, rc, levels[depth]);
  const out: NonNullable<NonNullable<NativeVisualQueryResult['matrix']>['columnHeader']> = [];
  for (const k of keys) {
    path.push(k);
    steps.push({ rc, level: levels[depth], key: k });
    const nc = ctx.clone();
    for (const s of steps) applyLevelFilter(nc, s.rc, s.level, s.key);
    const value = primaryField ? evalField(model, nc, base, primaryField, agg) : null;
    const hasChildren = depth + 1 < levels.length;
    const isExpanded = hasChildren && isExpandedPath(expansion, path);
    const children = isExpanded
      ? buildColumnTree(model, base, nc, levels, expansion, primaryField, agg, depth + 1, path, steps, leavesOut)
      : (leavesOut.push({ steps: steps.slice() }), []);
    steps.pop();
    path.pop();
    out.push({ key: k as any, label: String(k), value, hasChildren, expanded: isExpanded, children });
  }
  return out;
}

function rowValuesForLeaves(model: ModelAccess, base: Table, rowCtx: FilterContext, leaves: ColumnLeaf[], primaryField: string, agg?: string): (number | null)[] {
  return leaves.map(leaf => {
    if (!primaryField) return null;
    const c = rowCtx.clone();
    for (const s of leaf.steps) applyLevelFilter(c, s.rc, s.level, s.key);
    return evalField(model, c, base, primaryField, agg);
  });
}

function flattenVisibleColumnValues(nodes: NonNullable<NonNullable<NativeVisualQueryResult['matrix']>['columnHeader']>): (number | null)[] {
  const out: (number | null)[] = [];
  const walk = (ns: typeof nodes) => {
    for (const n of ns) {
      if (n.expanded) walk(n.children || []);
      else out.push(n.value);
    }
  };
  walk(nodes);
  return out;
}

function queryMatrix(
  model: ModelAccess,
  visual: Visual,
  filters: Filter[],
  levels: DrillLevelLike[],
  rowExpansion: ExpansionCheck,
  drillFilters: DrillFilterLike[],
  columnLevels: DrillLevelLike[],
  columnExpansion: ExpansionCheck
): NonNullable<NativeVisualQueryResult['matrix']> & { seriesNames: string[] } {
  const base = model.getTable(visual.dataConfig.tableId);
  if (!base || levels.length === 0) return { rows: [], columnTotals: [], grandTotal: null, seriesNames: [] };
  const ctx = baseContext(model, visual, base, filters, drillFilters);
  const hasColumnLevels = columnLevels.length > 0;
  const series = seriesEval(model, visual, base, ctx);
  const cols = levels.map(l => resolveColumn(model, base, l.field));
  let budget = MAX_MATRIX_NODES;

  const primaryField = (visual.dataConfig.yAxisFields || [])[0]?.replace(/^Σ\s*/, '').trim() ?? '';
  const agg = visual.dataConfig.aggregation;
  const columnLeaves: ColumnLeaf[] = [];
  const columnHeader = hasColumnLevels
    ? buildColumnTree(model, base, ctx, columnLevels, columnExpansion, primaryField, agg, 0, [], [], columnLeaves)
    : undefined;

  const build = (c: FilterContext, depth: number, path: unknown[]): NativeMatrixNodeDto[] => {
    const nodes: NativeMatrixNodeDto[] = [];
    for (const k of distinctKeys(model, c, cols[depth], levels[depth])) {
      if (budget <= 0) break;
      const nc = c.clone();
      applyLevelFilter(nc, cols[depth], levels[depth], k);
      const vals = hasColumnLevels ? rowValuesForLeaves(model, base, nc, columnLeaves, primaryField, agg) : series.values(nc);
      const rowTotal = series.rowTotal(nc);
      if (vals.every(v => v === null) && rowTotal === null) continue;
      budget--;
      const p = [...path, k];
      const hasChildren = depth + 1 < levels.length;
      const isExpanded = hasChildren && isExpandedPath(rowExpansion, p);
      nodes.push({
        key: k as any,
        label: String(k),
        values: vals,
        rowTotal,
        hasChildren,
        expanded: isExpanded,
        children: isExpanded ? build(nc, depth + 1, p) : [],
      });
    }
    return nodes;
  };

  const rows = build(ctx, 0, []);
  const columnTotals = hasColumnLevels ? flattenVisibleColumnValues(columnHeader!) : series.values(ctx);
  return {
    seriesNames: hasColumnLevels ? [] : series.names,
    rows,
    columnTotals,
    grandTotal: series.rowTotal(ctx),
    columnHeader,
  };
}

function filtersFromNative(req: { filters?: { tableId: string; column: string; values: unknown[]; operator?: string }[] }): Filter[] {
  return (req.filters || []).map((f, i) => ({
    id: `__mock_f${i}`,
    level: 'report',
    tableId: f.tableId,
    column: f.column,
    operator: (f.operator as Filter['operator']) || 'in',
    value: f.values.length === 1 ? f.values[0] : f.values,
  }));
}

/** Monta um `Visual` mínimo a partir da requisição nativa (suficiente para `seriesEval`/`resolveColumn`). */
function visualFromNative(req: NativeVisualQueryRequest): Visual {
  return {
    id: req.visualId,
    type: req.visualType as Visual['type'],
    title: '',
    x: 0,
    y: 0,
    w: 0,
    h: 0,
    dataConfig: {
      tableId: req.tableId,
      xAxisField: req.xAxisField,
      legendField: req.legendField,
      yAxisFields: req.yAxisFields,
      aggregation: req.aggregation as any,
    },
    formatConfig: {},
  } as Visual;
}

/**
 * v0.12 Rodada 2 Frente D2: "promise" síncrona — `.then`/`.catch` chamam o
 * callback NA HORA (sem passar por uma volta de microtask real). O
 * `VisualCard`/`useVisualDrill` fazem `queryVisualNative(...).then(...).catch(...)`
 * dentro de um `useEffect`; como o `render()` do testing-library já embrulha
 * o efeito num `act()`, resolver sincronamente aqui faz o DOM já sair
 * atualizado de `render()`/`fireEvent`, sem precisar reescrever os testes
 * para `await`/`waitFor` em cada interação.
 */
interface SyncThenable<T> {
  then<R>(onFulfilled?: (v: T) => R): SyncThenable<R>;
  catch(onRejected?: (e: unknown) => unknown): SyncThenable<unknown>;
}

function syncThenable<T>(compute: () => T): SyncThenable<T> {
  try {
    const value = compute();
    return {
      then<R>(onFulfilled?: (v: T) => R) {
        return onFulfilled ? syncThenable(() => onFulfilled(value)) : syncThenable(() => value as unknown as R);
      },
      catch() {
        return this;
      },
    };
  } catch (err) {
    return {
      then() {
        return this as unknown as SyncThenable<never>;
      },
      catch<R>(onRejected?: (e: unknown) => R) {
        return onRejected ? syncThenable(() => onRejected(err)) : syncThenable(() => undefined as unknown as R);
      },
    };
  }
}

function computeQueryVisualNative(model: ModelAccess, req: NativeVisualQueryRequest): NativeVisualQueryResult {
  const visual = visualFromNative(req);
  const filters = filtersFromNative(req);

  if (req.matrixRows && req.matrixRows.length > 0) {
    const rowExpansion: ExpansionCheck = {
      depth: req.matrixExpandDepth || 0,
      expanded: new Set((req.matrixExpanded || []).map(p => JSON.stringify(p))),
      collapsed: new Set((req.matrixCollapsed || []).map(p => JSON.stringify(p))),
    };
    const columnLevels = req.matrixColumns || [];
    const columnExpansion: ExpansionCheck = {
      depth: req.matrixColumnExpandDepth || 0,
      expanded: new Set((req.matrixColumnExpanded || []).map(p => JSON.stringify(p))),
      collapsed: new Set((req.matrixColumnCollapsed || []).map(p => JSON.stringify(p))),
    };
    const m = queryMatrix(
      model,
      visual,
      filters,
      req.matrixRows,
      rowExpansion,
      req.drillFilters || [],
      columnLevels,
      columnExpansion
    );
    return {
      categories: [],
      series: m.seriesNames.map(name => ({ name, data: [] })),
      queryTimeMs: 0,
      engine: 'rust-native',
      matrix: { rows: m.rows, columnTotals: m.columnTotals, grandTotal: m.grandTotal, columnHeader: m.columnHeader },
    };
  }

  if (req.categoryLevels && req.categoryLevels.length > 0) {
    const lv = queryLevels(model, visual, filters, req.categoryLevels, req.drillFilters || []);
    return {
      categories: lv.categories,
      categoryKeys: lv.categoryKeys,
      series: lv.series,
      queryTimeMs: 0,
      engine: 'rust-native',
    };
  }

  // Caminho simples (sem hierarquia): mesmo agrupamento de 1 nível pelo xAxisField.
  // v0.12 Rodada 2 Frente D2: mesmo caso especial do Rust (query_planner.rs §3)
  // — um segmentador exclui o próprio filtro de coluna (mesma tabela+coluna do
  // seu `xAxisField`), senão selecionar um item escondia os outros da lista.
  const slicerFilters =
    req.visualType === 'slicer'
      ? filters.filter(f => !(f.tableId === req.tableId && f.column.toLowerCase() === (req.xAxisField || '').toLowerCase()))
      : filters;
  const level: DrillLevelLike = { field: req.xAxisField || '' };
  const lv = req.xAxisField
    ? queryLevels(model, visual, slicerFilters, [level], [])
    : { categories: [], categoryKeys: [], series: [] };
  const grand = (() => {
    const base = model.getTable(req.tableId);
    if (!base) return null;
    const ctx = filterContextFromUIFilters(slicerFilters, model, req.visualId);
    const se = seriesEval(model, visual, base, ctx);
    return se.names.length ? se.values(ctx)[0] ?? null : null;
  })();
  return {
    categories: lv.categories,
    categoryKeys: lv.categoryKeys,
    series: lv.series,
    summaryValue: grand,
    queryTimeMs: 0,
    engine: 'rust-native',
  };
}

export function makeQueryVisualNative(model: ModelAccess) {
  return (req: NativeVisualQueryRequest) => syncThenable(() => computeQueryVisualNative(model, req));
}

function computeQueryTableNative(model: ModelAccess, req: NativeTableQueryRequest): NativeTableQueryResult {
  const table = model.getTable(req.tableId);
  const fields = req.rawFields && req.rawFields.length > 0 ? req.rawFields : table?.columns.map(c => c.name) ?? [];
  if (!table) {
    return { columns: fields, rows: [], totalRowCount: 0, queryTimeMs: 0, engine: 'rust-native' };
  }
  const uiFilters = filtersFromNative(req);
  const ctx = filterContextFromUIFilters(uiFilters, model, req.tableId);
  let rows = ctx.getFilteredRows(table.id, model);

  const sortField = req.sortByColumn || req.sortField;
  if (sortField) {
    const dir = req.sortOrder === 'desc' ? -1 : 1;
    rows = [...rows].sort((a, b) => compareKeys(a[sortField], b[sortField]) * dir);
  }
  if (req.topN && req.topN > 0) rows = rows.slice(0, req.topN);

  const totalRowCount = rows.length;
  const offset = req.offset || 0;
  const limit = req.limit ?? totalRowCount;
  const page = rows.slice(offset, offset + limit);

  const columnMinMax: Record<string, [number, number]> = {};
  for (const f of fields) {
    const nums = rows.map(r => Number(r[f])).filter(n => Number.isFinite(n));
    if (nums.length) columnMinMax[f] = [Math.min(...nums), Math.max(...nums)];
  }

  return {
    columns: fields,
    rows: page.map(r => ({ values: fields.map(f => r[f] ?? null) })),
    totalRowCount,
    columnMinMax,
    queryTimeMs: 0,
    engine: 'rust-native',
  };
}

export function makeQueryTableNative(model: ModelAccess) {
  return (req: NativeTableQueryRequest) => syncThenable(() => computeQueryTableNative(model, req));
}

export function nativeBridgeOverrides(model: ModelAccess) {
  return {
    isTauriRuntime: () => true,
    queryVisualNative: makeQueryVisualNative(model),
    queryTableNative: makeQueryTableNative(model),
  };
}
