import React from 'react';
import { ChevronDown, ChevronRight, Filter } from 'lucide-react';
import type { Measure, Visual } from '../../../types/bi';
import { formatCurrency, formatNumber, formatPercent, formatValue } from '../../../lib/formatter';
import {
  activeFormats,
  getFieldFormat,
  resolverFromSeries,
  styleForTotalCell,
} from '../conditionalFormat/apply';
import { FormattedCell } from '../conditionalFormat/FormattedCell';
import type { NativeVisualQueryResult } from '../../../bridge/tauriBridge';

type Series = { name: string; data: (number | null)[] };

export interface LegacyMatrixVisualProps {
  visual: Visual;
  categories: string[];
  series: Series[];
  measures: Measure[];
  isCurrencyField: (field: string) => boolean;
  setCrossFilter: (tableId: string, column: string, value: unknown) => void;
  onCellMouseEnter: (e: React.MouseEvent, categoryValue: unknown, legendValue?: unknown, field?: string) => void;
  onCellMouseLeave: () => void;
  expandedMatrixRows: Record<string, boolean>;
  setExpandedMatrixRows: React.Dispatch<React.SetStateAction<Record<string, boolean>>>;
  expandedMatrixChildRows: Record<string, NativeVisualQueryResult | null>;
  sortColumnHintText: string;
  ariaSortFor: (field: string) => 'ascending' | 'descending' | 'none';
  renderSortArrow: (field: string) => React.ReactNode;
  onHeaderSortClick: (field: string) => void;
}

/**
 * v0.12 Rodada 3, Frente F: visual `matrix` "antigo" (1 nível de linha com
 * `drillFields` legado, sem `matrixFields` N-níveis — a matriz N-níveis já é
 * `HierarchicalMatrix`, chamada por `drill.renderMatrix`). Extraído de
 * `VisualCard.tsx` sem mudança de comportamento.
 */
export const LegacyMatrixVisual: React.FC<LegacyMatrixVisualProps> = ({
  visual, categories, series, measures, isCurrencyField, setCrossFilter, onCellMouseEnter, onCellMouseLeave,
  expandedMatrixRows, setExpandedMatrixRows, expandedMatrixChildRows, sortColumnHintText, ariaSortFor, renderSortArrow, onHeaderSortClick,
}) => {
  const onlyNums = (arr: (number | null | undefined)[]): number[] =>
    arr.filter((v): v is number => v !== null && v !== undefined && Number.isFinite(v));
  const sumNullable = (vals: (number | null | undefined)[]): number | null => {
    const nums = onlyNums(vals);
    return nums.length === 0 ? null : nums.reduce((a, b) => a + b, 0);
  };
  const colTotals = series.map(s => sumNullable(s.data));
  const colTotalsNums = onlyNums(colTotals);
  const rowTotals = categories.map((_, rIdx) => sumNullable(series.map(s => s.data[rIdx])));
  const rowTotalsNums = onlyNums(rowTotals);
  const grandTotal = sumNullable(rowTotals);
  const primaryY = visual.dataConfig.yAxisFields?.[0] || '';
  const useCurr = isCurrencyField(primaryY);
  const childHierarchyField = visual.dataConfig.drillFields?.[0];
  const matrixRowField = visual.dataConfig.xAxisField;
  const fmtCell = (val: number | null | undefined, colName?: string) => {
    if (val === null || val === undefined || Number.isNaN(val)) return '';
    if (colName) {
      const m = measures.find(ms => ms.name.toLowerCase() === colName.toLowerCase());
      if (m?.formatString) return formatValue(val, m.formatString);
      if (m?.format === 'percentage' || colName.includes('%')) return formatPercent(val);
      if (m?.format === 'currency' || isCurrencyField(colName)) return formatCurrency(val);
    }
    return useCurr ? formatCurrency(val) : formatNumber(val);
  };

  const getChildRows = (parentCat: string) => {
    if (!childHierarchyField) return null;
    const res = expandedMatrixChildRows[parentCat];
    if (!res) return null;
    return { categories: res.categories, series: res.series };
  };

  return (
    <div className="w-full h-full overflow-auto text-xs">
      <table className="min-w-full border-separate border-spacing-0 text-left">
        <thead className="bg-slate-100 dark:bg-slate-800">
          <tr>
            <th
              aria-sort={matrixRowField ? ariaSortFor(matrixRowField) : 'none'}
              onClick={() => {
                if (matrixRowField) onHeaderSortClick(matrixRowField);
              }}
              title={sortColumnHintText}
              className="group/th sticky top-0 z-10 bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 font-bold text-slate-800 dark:text-slate-100 border-b border-r border-slate-200 dark:border-slate-700 cursor-pointer hover:text-amber-600 select-none"
            >
              <span className="inline-flex items-center gap-1">
                {visual.dataConfig.xAxisField || 'Linhas'}
                {matrixRowField && renderSortArrow(matrixRowField)}
              </span>
            </th>
            {series.map(s => (
              <th
                key={s.name}
                aria-sort={ariaSortFor(s.name)}
                onClick={() => onHeaderSortClick(s.name)}
                title={sortColumnHintText}
                className="group/th sticky top-0 z-10 bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 font-semibold text-right text-slate-700 dark:text-slate-200 border-b border-slate-200 dark:border-slate-700 cursor-pointer hover:text-amber-600 select-none"
              >
                <span className="inline-flex items-center justify-end gap-1 w-full">
                  {visual.dataConfig.legendField && (
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        setCrossFilter(visual.dataConfig.tableId, visual.dataConfig.legendField!, s.name);
                      }}
                      className="p-0.5 rounded text-slate-400 hover:text-amber-600 hover:bg-slate-200 dark:hover:bg-slate-700"
                      title={`Filtrar por ${s.name}`}
                    >
                      <Filter className="w-2.5 h-2.5" />
                    </button>
                  )}
                  {renderSortArrow(s.name)}
                  {s.name}
                </span>
              </th>
            ))}
            {series.length > 1 && (
              <th className="sticky top-0 z-10 px-2.5 py-1.5 font-bold text-right text-slate-900 dark:text-amber-300 border-b border-l border-slate-200 dark:border-slate-700 bg-slate-200 dark:bg-slate-800">
                Total
              </th>
            )}
          </tr>
        </thead>
        <tbody className="divide-y divide-slate-100 dark:divide-slate-800 bg-white dark:bg-slate-900">
          {categories.map((cat, rIdx) => {
            const isExpanded = Boolean(childHierarchyField && expandedMatrixRows[cat]);
            const childData = isExpanded ? getChildRows(cat) : null;
            return (
              <React.Fragment key={cat}>
                <tr className="hover:bg-amber-50/50 dark:hover:bg-slate-800/60">
                  <td
                    onClick={() => {
                      if (visual.dataConfig.xAxisField) {
                        setCrossFilter(visual.dataConfig.tableId, visual.dataConfig.xAxisField, cat);
                      }
                    }}
                    onMouseEnter={(e) => onCellMouseEnter(e, cat)}
                    onMouseLeave={onCellMouseLeave}
                    className="px-2.5 py-1 font-semibold text-slate-700 dark:text-slate-200 border-r border-slate-200 dark:border-slate-800 cursor-pointer hover:text-amber-600 whitespace-nowrap"
                  >
                    <div className="flex items-center gap-1">
                      {childHierarchyField && (
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation();
                            setExpandedMatrixRows(prev => ({ ...prev, [cat]: !prev[cat] }));
                          }}
                          className="p-0.5 rounded hover:bg-slate-200 dark:hover:bg-slate-700 text-slate-500 cursor-pointer"
                          title={isExpanded ? 'Recolher nível' : 'Expandir sub-nível'}
                        >
                          {isExpanded ? <ChevronDown className="w-3 h-3" /> : <ChevronRight className="w-3 h-3" />}
                        </button>
                      )}
                      <span>{cat}</span>
                    </div>
                  </td>
                  {series.map(s => {
                    const rawCell = s.data[rIdx];
                    if (rawCell === null || rawCell === undefined || Number.isNaN(rawCell)) {
                      return (
                        <td
                          key={s.name}
                          onMouseEnter={(e) => onCellMouseEnter(e, cat, visual.dataConfig.legendField ? s.name : undefined)}
                          onMouseLeave={onCellMouseLeave}
                          className="px-2.5 py-1 text-right font-mono text-slate-600 dark:text-slate-300 whitespace-nowrap"
                        />
                      );
                    }
                    const cellVal = Number(rawCell);
                    const cellFormat = getFieldFormat(activeFormats(visual), s.name, cellVal, onlyNums(s.data), resolverFromSeries(series, rIdx));
                    return (
                      <FormattedCell
                        key={s.name}
                        format={cellFormat}
                        onMouseEnter={(e) => onCellMouseEnter(e, cat, visual.dataConfig.legendField ? s.name : undefined)}
                        onMouseLeave={onCellMouseLeave}
                        className="px-2.5 py-1 text-right font-mono text-slate-600 dark:text-slate-300 whitespace-nowrap"
                      >
                        {fmtCell(cellVal, s.name)}
                      </FormattedCell>
                    );
                  })}
                  {series.length > 1 && (
                    <td
                      className="px-2.5 py-1 text-right font-mono font-bold text-slate-900 dark:text-slate-100 border-l border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-800/40 whitespace-nowrap"
                      style={rowTotals[rIdx] !== null ? styleForTotalCell(activeFormats(visual), primaryY, rowTotals[rIdx]!, rowTotalsNums) : undefined}
                    >
                      {fmtCell(rowTotals[rIdx])}
                    </td>
                  )}
                </tr>
                {isExpanded && childData && (() => {
                  const childRowTotals = childData.categories.map((_, ci) =>
                    sumNullable(childData.series.map(cs => cs.data[ci]))
                  );
                  const childRowTotalsNums = onlyNums(childRowTotals);
                  return childData.categories.map((childCat, cIdx) => {
                    const childRowTotal = childRowTotals[cIdx];
                    return (
                    <tr key={`${cat}::${childCat}`} className="bg-slate-50/70 dark:bg-slate-800/30">
                      <td className="pl-7 pr-2.5 py-1 text-[11px] text-slate-600 dark:text-slate-300 border-r border-slate-200 dark:border-slate-800 whitespace-nowrap">
                        {childCat}
                      </td>
                      {series.map((s, sIdx) => {
                        const cs = childData.series.find(x => x.name === s.name) || childData.series[sIdx];
                        return (
                          <td
                            key={s.name}
                            className="px-2.5 py-1 text-right font-mono text-[11px] text-slate-500 dark:text-slate-400 whitespace-nowrap"
                          >
                            {fmtCell(cs?.data[cIdx] ?? null, s.name)}
                          </td>
                        );
                      })}
                      {series.length > 1 && (
                        <td
                          className="px-2.5 py-1 text-right font-mono text-[11px] font-semibold text-slate-700 dark:text-slate-200 border-l border-slate-200 dark:border-slate-800 whitespace-nowrap"
                          style={childRowTotal !== null ? styleForTotalCell(activeFormats(visual), primaryY, childRowTotal, childRowTotalsNums) : undefined}
                        >
                          {fmtCell(childRowTotal)}
                        </td>
                      )}
                    </tr>
                    );
                  });
                })()}
              </React.Fragment>
            );
          })}
        </tbody>
        <tfoot className="bg-slate-100 dark:bg-slate-800 font-bold">
          <tr>
            <td className="bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-slate-900 dark:text-amber-300 border-t-2 border-r border-slate-300 dark:border-slate-700">
              Total Geral
            </td>
            {colTotals.map((tot, cIdx) => (
              <td
                key={series[cIdx]?.name || cIdx}
                className="bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-right font-mono text-slate-900 dark:text-amber-300 border-t-2 border-slate-300 dark:border-slate-700 whitespace-nowrap"
                style={tot !== null ? styleForTotalCell(activeFormats(visual), series[cIdx]?.name || '', tot, colTotalsNums) : undefined}
              >
                {fmtCell(tot, series[cIdx]?.name)}
              </td>
            ))}
            {series.length > 1 && (
              <td
                className="bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-right font-mono text-slate-950 dark:text-amber-400 border-t-2 border-l border-slate-300 dark:border-slate-700 whitespace-nowrap"
                style={grandTotal !== null ? styleForTotalCell(activeFormats(visual), primaryY, grandTotal, [grandTotal]) : undefined}
              >
                {fmtCell(grandTotal)}
              </td>
            )}
          </tr>
        </tfoot>
      </table>
    </div>
  );
};
