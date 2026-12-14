/**
 * v0.12 Rodada 2 Frente D (passo final): cópia test-only do mecanismo de
 * filtro cruzado (FilterContext + propagação por relacionamento) que antes
 * vivia em `src/engine/model/filterContext.ts`. NÃO É MOTOR DE PRODUÇÃO — o
 * app desktop usa só o Rust (`query_visual_native`/`query_table_native`).
 * Isto existe apenas para `nativeBridgeStub.ts` simular, em `jsdom`, o mesmo
 * agrupamento/filtro cruzado que o Rust faz, sem reviver `src/engine`.
 */
import { Filter, Relationship } from '../../../../types/bi';
import type { ModelAccess } from '../../../../lib/model/modelAccess';
import { DaxError } from '../../../../lib/errors';
import { parseNumber, parseDate } from '../../../../lib/valueParser';
import { datePartValue } from '../../../../lib/drill';

export const DAX_BLANK: null = null;
export function isBlank(val: unknown): boolean {
  return val === null || val === undefined || (typeof val === 'number' && Number.isNaN(val));
}

export interface ColumnFilter {
  tableId: string;
  column: string;
  allowedValues?: Set<unknown>;
  predicate?: (val: unknown) => boolean;
  operator?: string;
  rawValues?: unknown;
  value?: unknown;
  isKeepFilters?: boolean;
  isRls?: boolean;
  isPermanent?: boolean;
}

export interface RelationshipOverride {
  relationshipId?: string;
  fromTable?: string;
  fromColumn?: string;
  toTable?: string;
  toColumn?: string;
  crossFilterDirection?: 'single' | 'both' | 'none';
  isActive?: boolean;
}

interface PathStep {
  relationship: Relationship;
  fromTableId: string;
  fromColumn: string;
  toTableId: string;
  toColumn: string;
}

class RelationshipGraph {
  private relationships: Relationship[] = [];
  private model: ModelAccess;

  constructor(model: ModelAccess) {
    this.model = model;
    this.relationships = model.getRelationships ? model.getRelationships() : [];
  }

  public getEffectiveRelationships(overrides: RelationshipOverride[] = []): Relationship[] {
    const rels = this.relationships.map(r => ({ ...r }));
    overrides.forEach(ov => {
      const matched = rels.find(r => {
        if (ov.relationshipId && r.id === ov.relationshipId) return true;
        if (ov.fromTable && ov.toTable && ov.fromColumn && ov.toColumn) {
          const m1 =
            r.fromTable.toLowerCase() === ov.fromTable.toLowerCase() &&
            r.fromColumn.toLowerCase() === ov.fromColumn.toLowerCase() &&
            r.toTable.toLowerCase() === ov.toTable.toLowerCase() &&
            r.toColumn.toLowerCase() === ov.toColumn.toLowerCase();
          const m2 =
            r.fromTable.toLowerCase() === ov.toTable.toLowerCase() &&
            r.fromColumn.toLowerCase() === ov.toColumn.toLowerCase() &&
            r.toTable.toLowerCase() === ov.fromTable.toLowerCase() &&
            r.toColumn.toLowerCase() === ov.fromColumn.toLowerCase();
          return m1 || m2;
        }
        return false;
      });
      if (matched) {
        if (ov.isActive !== undefined) {
          if (ov.isActive) {
            rels.forEach(other => {
              if (
                other !== matched &&
                ((other.fromTable === matched.fromTable && other.toTable === matched.toTable) ||
                  (other.fromTable === matched.toTable && other.toTable === matched.fromTable))
              ) {
                other.isActive = false;
              }
            });
          }
          matched.isActive = ov.isActive;
        }
        if (ov.crossFilterDirection !== undefined) {
          if (ov.crossFilterDirection === 'none') matched.isActive = false;
          else matched.crossFilterDirection = ov.crossFilterDirection;
        }
      }
    });
    return rels;
  }

  public findActivePath(sourceTableId: string, targetTableId: string, overrides: RelationshipOverride[] = []): PathStep[] | null {
    const sId = this.normalizeTableId(sourceTableId);
    const tId = this.normalizeTableId(targetTableId);
    if (sId === tId) return [];

    const effectiveRels = this.getEffectiveRelationships(overrides).filter(r => r.isActive);
    const queue: { tableId: string; path: PathStep[] }[] = [{ tableId: sId, path: [] }];
    const visited = new Set<string>([sId]);
    const allPaths: PathStep[][] = [];

    while (queue.length > 0) {
      const current = queue.shift()!;
      if (current.tableId === tId) {
        allPaths.push(current.path);
        continue;
      }
      for (const rel of effectiveRels) {
        const fromNorm = this.normalizeTableId(rel.fromTable);
        const toNorm = this.normalizeTableId(rel.toTable);
        let nextTableId: string | null = null;
        let fromCol = '';
        let toCol = '';
        if (current.tableId === toNorm) {
          nextTableId = fromNorm;
          fromCol = rel.toColumn;
          toCol = rel.fromColumn;
        } else if (current.tableId === fromNorm) {
          if (rel.crossFilterDirection === 'both' || rel.cardinality === '1:1') {
            nextTableId = toNorm;
            fromCol = rel.fromColumn;
            toCol = rel.toColumn;
          }
        }
        if (nextTableId && !visited.has(nextTableId)) {
          visited.add(nextTableId);
          queue.push({
            tableId: nextTableId,
            path: [...current.path, { relationship: rel, fromTableId: current.tableId, fromColumn: fromCol, toTableId: nextTableId, toColumn: toCol }],
          });
        }
      }
    }

    if (allPaths.length === 0) return null;
    if (allPaths.length > 1) {
      const minLen = Math.min(...allPaths.map(p => p.length));
      const candidates = allPaths.filter(p => p.length === minLen);
      if (candidates.length > 1) {
        throw new DaxError('Semantic', `Caminho de relacionamento ambíguo entre "${sourceTableId}" e "${targetTableId}".`);
      }
      return candidates[0];
    }
    return allPaths[0];
  }

  private normalizeTableId(idOrName: string): string {
    const table = this.model.getTable(idOrName);
    return table ? table.id : idOrName;
  }
}

export class FilterContext {
  private columnFilters: Map<string, ColumnFilter> = new Map();
  private relationshipOverrides: RelationshipOverride[] = [];

  private static makeKey(tableId: string, column: string): string {
    return `${tableId.trim().toLowerCase()}::${column.trim().toLowerCase()}`;
  }

  public setColumnFilter(tableId: string, column: string, filter: ColumnFilter, isKeepFilters = false): void {
    const key = FilterContext.makeKey(tableId, column);
    const existing = this.columnFilters.get(key);
    const shouldIntersect = isKeepFilters || (existing && (existing.isRls || existing.isPermanent));

    if (shouldIntersect && existing) {
      const isRls = Boolean(existing.isRls || filter.isRls);
      const isPermanent = Boolean(existing.isPermanent || filter.isPermanent);
      if (existing.allowedValues && filter.allowedValues) {
        const intersected = new Set<unknown>();
        filter.allowedValues.forEach(val => {
          if (existing.allowedValues!.has(val)) intersected.add(val);
        });
        this.columnFilters.set(key, { ...filter, allowedValues: intersected, predicate: undefined, isKeepFilters: true, isRls, isPermanent });
        return;
      }
      // 2. Existing has predicate and filter has allowedValues
      if (existing.predicate && filter.allowedValues) {
        const intersected = new Set<unknown>();
        filter.allowedValues.forEach(val => {
          if (existing.predicate!(val)) intersected.add(val);
        });
        this.columnFilters.set(key, { ...filter, allowedValues: intersected, predicate: undefined, isKeepFilters: true, isRls, isPermanent });
        return;
      }
      // 3. Existing has allowedValues and filter has predicate
      if (existing.allowedValues && filter.predicate) {
        const intersected = new Set<unknown>();
        existing.allowedValues.forEach(val => {
          if (filter.predicate!(val)) intersected.add(val);
        });
        this.columnFilters.set(key, { ...existing, allowedValues: intersected, predicate: undefined, isKeepFilters: true, isRls, isPermanent });
        return;
      }
      // 4. Both have predicates
      if (existing.predicate && filter.predicate) {
        const p1 = existing.predicate;
        const p2 = filter.predicate;
        this.columnFilters.set(key, { ...filter, predicate: val => p1(val) && p2(val), isKeepFilters: true, isRls, isPermanent });
        return;
      }
      this.columnFilters.set(key, { ...filter, isKeepFilters: true, isRls, isPermanent });
      return;
    }

    this.columnFilters.set(key, { ...filter, isKeepFilters });
  }

  public clone(): FilterContext {
    const copy = new FilterContext();
    this.columnFilters.forEach((filter, key) => {
      copy.columnFilters.set(key, { ...filter, allowedValues: filter.allowedValues ? new Set(filter.allowedValues) : undefined });
    });
    copy.relationshipOverrides = this.relationshipOverrides.map(o => ({ ...o }));
    return copy;
  }

  public getVisibleRowIndices(targetTableId: string, model?: ModelAccess | null): number[] {
    if (!model) return [];
    const table = model.getTable(targetTableId);
    if (!table || !table.rows || table.rows.length === 0) return [];

    const rowCount = table.rows.length;
    let visibleIndices: number[] = [];
    for (let i = 0; i < rowCount; i++) visibleIndices.push(i);

    const targetTablePrefix = `${table.id.toLowerCase()}::`;
    const targetNamePrefix = `${table.name.toLowerCase()}::`;

    for (const [key, filter] of this.columnFilters.entries()) {
      if (key.startsWith(targetTablePrefix) || key.startsWith(targetNamePrefix)) {
        visibleIndices = visibleIndices.filter(idx => this.matchesColumnFilter(table.rows[idx][filter.column], filter));
        if (visibleIndices.length === 0) return [];
      }
    }

    const graph = new RelationshipGraph(model);
    const sourceTableIds = new Set<string>();
    for (const filter of this.columnFilters.values()) {
      const normSource = model.getTable(filter.tableId)?.id || filter.tableId;
      if (normSource !== table.id) sourceTableIds.add(normSource);
    }

    for (const sourceId of sourceTableIds) {
      const sourceTable = model.getTable(sourceId);
      if (!sourceTable) continue;
      const path = graph.findActivePath(sourceId, table.id, this.relationshipOverrides);
      if (!path || path.length === 0) continue;

      const sourceFilters = Array.from(this.columnFilters.values()).filter(f => (model.getTable(f.tableId)?.id || f.tableId) === sourceId);
      let currentKeys = new Set<string>();
      sourceTable.rows.forEach(r => {
        const matchesAll = sourceFilters.every(f => this.matchesColumnFilter(r[f.column], f));
        if (matchesAll) {
          const k = String(r[path[0].fromColumn] ?? '').trim();
          if (k) currentKeys.add(k);
        }
      });

      for (let stepIdx = 0; stepIdx < path.length; stepIdx++) {
        const step = path[stepIdx];
        const stepTargetTable = model.getTable(step.toTableId);
        if (!stepTargetTable) break;

        if (stepIdx === path.length - 1) {
          visibleIndices = visibleIndices.filter(idx => currentKeys.has(String(table.rows[idx][step.toColumn] ?? '').trim()));
        } else {
          const nextStep = path[stepIdx + 1];
          const nextKeys = new Set<string>();
          stepTargetTable.rows.forEach(r => {
            const incomingKey = String(r[step.toColumn] ?? '').trim();
            if (currentKeys.has(incomingKey)) {
              const outgoingKey = String(r[nextStep.fromColumn] ?? '').trim();
              if (outgoingKey) nextKeys.add(outgoingKey);
            }
          });
          currentKeys = nextKeys;
        }
        if (visibleIndices.length === 0) return [];
      }
    }

    return visibleIndices;
  }

  public getFilteredRows(targetTableId: string, model?: ModelAccess | null): Record<string, unknown>[] {
    if (!model) return [];
    const table = model.getTable(targetTableId);
    if (!table) return [];
    const indices = this.getVisibleRowIndices(targetTableId, model);
    return indices.map(i => table.rows[i]);
  }

  private matchesColumnFilter(val: unknown, filter: ColumnFilter): boolean {
    if (filter.predicate) return filter.predicate(val);
    if (filter.allowedValues) {
      if (val === null || val === undefined || val === '') {
        return filter.allowedValues.has(DAX_BLANK) || filter.allowedValues.has(null) || filter.allowedValues.has('');
      }
      return filter.allowedValues.has(val) || filter.allowedValues.has(String(val));
    }
    return true;
  }
}

export function filterContextFromUIFilters(uiFilters: Filter[], model: ModelAccess, currentVisualId?: string): FilterContext {
  const ctx = new FilterContext();
  if (!uiFilters || uiFilters.length === 0) return ctx;

  for (const f of uiFilters) {
    if (f.value === undefined || f.value === null || f.value === '' || f.value === 'TODOS') continue;
    if (f.level === 'visual' && f.visualId && currentVisualId && f.visualId !== currentVisualId) continue;

    const table = model.getTable(f.tableId);
    const tableId = table ? table.id : f.tableId;

    if (f.datePart) {
      const part = f.datePart;
      const want = Number(f.value);
      ctx.setColumnFilter(tableId, f.column, { tableId, column: f.column, predicate: v => datePartValue(v, part) === want, operator: 'equals', rawValues: f.value }, true);
      continue;
    }

    const predicate = buildFilterPredicate(f.operator, f.value);
    let allowedValues: Set<unknown> | undefined = undefined;
    if (f.operator === 'equals') allowedValues = new Set([f.value]);
    else if (f.operator === 'in') allowedValues = new Set(Array.isArray(f.value) ? f.value : [f.value]);

    ctx.setColumnFilter(tableId, f.column, { tableId, column: f.column, predicate, allowedValues, operator: f.operator, rawValues: f.value }, true);
  }

  return ctx;
}

export function buildFilterPredicate(operator: Filter['operator'], filterValue: unknown): (val: unknown) => boolean {
  switch (operator) {
    case 'in': {
      const allowedArr = Array.isArray(filterValue) ? filterValue : [filterValue];
      const stringSet = new Set(allowedArr.map(v => String(v).toLowerCase()));
      const allowsBlank = allowedArr.some(v => v === null || v === '' || isBlank(v));
      return (val: unknown) => {
        if (isBlank(val) || val === null || val === undefined || val === '') return allowsBlank;
        return stringSet.has(String(val).toLowerCase());
      };
    }
    case 'notIn': {
      const disallowedArr = Array.isArray(filterValue) ? filterValue : [filterValue];
      const stringSet = new Set(disallowedArr.map(v => String(v).toLowerCase()));
      const disallowsBlank = disallowedArr.some(v => v === null || v === '' || isBlank(v));
      return (val: unknown) => {
        if (isBlank(val) || val === null || val === undefined || val === '') return !disallowsBlank;
        return !stringSet.has(String(val).toLowerCase());
      };
    }
    case 'equals': {
      const filterStr = String(filterValue).toLowerCase();
      const filterNum = parseNumber(filterValue);
      const filterDt = parseDate(filterValue);
      return (val: unknown) => {
        if (isBlank(val) || val === null || val === undefined || val === '') return filterValue === '' || filterValue === null || isBlank(filterValue);
        if (filterNum.value !== null) {
          const valNum = parseNumber(val);
          if (valNum.value !== null) return valNum.value === filterNum.value;
        }
        if (filterDt && filterDt.date) {
          const valDt = parseDate(val);
          if (valDt && valDt.date) return valDt.date.getTime() === filterDt.date.getTime();
        }
        return String(val).toLowerCase() === filterStr;
      };
    }
    case 'notEquals': {
      const filterStr = String(filterValue).toLowerCase();
      const filterNum = parseNumber(filterValue);
      return (val: unknown) => {
        if (isBlank(val) || val === null || val === undefined || val === '') return filterValue !== '' && filterValue !== null && !isBlank(filterValue);
        if (filterNum.value !== null) {
          const valNum = parseNumber(val);
          if (valNum.value !== null) return valNum.value !== filterNum.value;
        }
        return String(val).toLowerCase() !== filterStr;
      };
    }
    case 'contains': {
      const search = String(filterValue).toLowerCase();
      return (val: unknown) => {
        if (val === null || val === undefined || isBlank(val)) return false;
        return String(val).toLowerCase().includes(search);
      };
    }
    case 'greaterThan':
    case 'greaterThanOrEqual':
    case 'lessThan':
    case 'lessThanOrEqual': {
      const numFilter = Number(filterValue);
      const isNum = !isNaN(numFilter);
      const dtFilter = parseDate(filterValue);
      return (val: unknown) => {
        if (val === null || val === undefined || isBlank(val)) return false;
        if (isNum) {
          const n = Number(val);
          if (!isNaN(n)) {
            if (operator === 'greaterThan') return n > numFilter;
            if (operator === 'greaterThanOrEqual') return n >= numFilter;
            if (operator === 'lessThan') return n < numFilter;
            if (operator === 'lessThanOrEqual') return n <= numFilter;
          }
        }
        if (dtFilter && dtFilter.date) {
          const dtVal = parseDate(val);
          if (dtVal && dtVal.date) {
            const t1 = dtVal.date.getTime();
            const t2 = dtFilter.date.getTime();
            if (operator === 'greaterThan') return t1 > t2;
            if (operator === 'greaterThanOrEqual') return t1 >= t2;
            if (operator === 'lessThan') return t1 < t2;
            if (operator === 'lessThanOrEqual') return t1 <= t2;
          }
        }
        const s1 = String(val);
        const s2 = String(filterValue);
        if (operator === 'greaterThan') return s1 > s2;
        if (operator === 'greaterThanOrEqual') return s1 >= s2;
        if (operator === 'lessThan') return s1 < s2;
        if (operator === 'lessThanOrEqual') return s1 <= s2;
        return true;
      };
    }
    case 'between': {
      if (!Array.isArray(filterValue) || filterValue.length < 2) return () => true;
      const [minV, maxV] = filterValue;
      const numMin = Number(minV);
      const numMax = Number(maxV);
      const isNum = !isNaN(numMin) && !isNaN(numMax);
      return (val: unknown) => {
        if (val === null || val === undefined || isBlank(val)) return false;
        if (isNum) {
          const n = Number(val);
          if (!isNaN(n)) return n >= numMin && n <= numMax;
        }
        return String(val) >= String(minV) && String(val) <= String(maxV);
      };
    }
    default:
      return () => true;
  }
}

/**
 * Avaliador mínimo de medida para os 3 formatos usados pelos testes de UI
 * (não é um parser DAX): `SUM(T[C])`, `DISTINCTCOUNT(T[C])`,
 * `SUMX(FILTER(T, T[C] op N), T[C])`.
 */
export function evalSimpleMeasureFormula(formula: string, model: ModelAccess, ctx: FilterContext): number | null {
  const trimmed = formula.trim();

  let m = /^(\w+)\(\s*(\w+)\[([^\]]+)\]\s*\)$/i.exec(trimmed);
  if (m) {
    const [, fn, tableName, col] = m;
    const table = model.getTable(tableName);
    if (!table) return null;
    const rows = ctx.getFilteredRows(table.id, model);
    return aggregateSimple(rows.map(r => r[col]), fn.toUpperCase());
  }

  m = /^SUMX\(\s*FILTER\(\s*(\w+)\s*,\s*\1\[([^\]]+)\]\s*(>=|<=|>|<|=)\s*(-?\d+(?:\.\d+)?)\s*\)\s*,\s*\1\[([^\]]+)\]\s*\)$/i.exec(trimmed);
  if (m) {
    const [, tableName, filterCol, op, numStr, sumCol] = m;
    const table = model.getTable(tableName);
    if (!table) return null;
    const rows = ctx.getFilteredRows(table.id, model);
    const n = Number(numStr);
    const filtered = rows.filter(r => {
      const v = Number(r[filterCol]);
      if (!Number.isFinite(v)) return false;
      if (op === '>=') return v >= n;
      if (op === '<=') return v <= n;
      if (op === '>') return v > n;
      if (op === '<') return v < n;
      return v === n;
    });
    return aggregateSimple(filtered.map(r => r[sumCol]), 'SUM');
  }

  throw new Error(`[testFilterContext] fórmula não suportada pelo stub de teste: ${formula}`);
}

function aggregateSimple(values: unknown[], agg: string): number | null {
  const present = values.filter(v => !isBlank(v) && v !== '' && v !== undefined);
  if (agg === 'DISTINCTCOUNT') {
    return new Set(present.map(v => String(v).toLowerCase())).size || null;
  }
  if (agg === 'COUNT') return present.length || null;
  const nums = present.map(v => Number(v)).filter(n => Number.isFinite(n));
  if (!nums.length) return null;
  if (agg === 'AVERAGE' || agg === 'AVG') return nums.reduce((a, b) => a + b, 0) / nums.length;
  if (agg === 'MIN') return Math.min(...nums);
  if (agg === 'MAX') return Math.max(...nums);
  return nums.reduce((a, b) => a + b, 0);
}
