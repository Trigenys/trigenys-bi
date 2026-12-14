import React from 'react';
import { ArrowLeft, ArrowRight, Target } from 'lucide-react';
import type { Visual } from '../../../types/bi';
import type { NativeTableQueryResult } from '../../../bridge/tauriBridge';
import { formatCurrency, formatNumber } from '../../../lib/formatter';
import { activeFormats, getFieldFormat, resolverFromRows } from '../conditionalFormat/apply';
import { FormattedCell } from '../conditionalFormat/FormattedCell';

export interface TableVisualProps {
  visual: Visual;
  nativeTableResult: NativeTableQueryResult | null;
  tableOffset: number;
  setTableOffset: (offset: number) => void;
  nativeTablePageSize: number;
  isCurrencyField: (field: string) => boolean;
  setCrossFilter: (tableId: string, column: string, value: unknown) => void;
  onDrillPopoverRequest: (field: string, value: unknown) => void;
  onCellMouseEnter: (e: React.MouseEvent, categoryValue: unknown, legendValue?: unknown, field?: string) => void;
  onCellMouseLeave: () => void;
  sortColumnHintText: string;
  blankText: string;
  loadingText: string;
  ariaSortFor: (field: string) => 'ascending' | 'descending' | 'none';
  renderSortArrow: (field: string) => React.ReactNode;
  onHeaderSortClick: (field: string) => void;
}

/**
 * v0.12 Rodada 3, Frente F: visual `table` — caminho nativo (paginado, com
 * total/min-max calculados pelo motor sobre TODAS as linhas) e o
 * "Carregando…" enquanto a primeira resposta não chega. Extraído de
 * `VisualCard.tsx` sem mudança de comportamento.
 */
export const TableVisual: React.FC<TableVisualProps> = ({
  visual, nativeTableResult, tableOffset, setTableOffset, nativeTablePageSize, isCurrencyField,
  setCrossFilter, onDrillPopoverRequest, onCellMouseEnter, onCellMouseLeave, sortColumnHintText, blankText,
  loadingText, ariaSortFor, renderSortArrow, onHeaderSortClick,
}) => {
  if (!nativeTableResult) {
    // v0.12 Rodada 2 Frente D2: sem `nativeTableResult` só significa
    // "a consulta nativa ainda não respondeu" (o app é só desktop — não
    // existe mais o fallback que agregava `table.rows` no navegador).
    return (
      <div className="w-full h-full flex items-center justify-center text-slate-400 dark:text-slate-500 text-xs">
        {loadingText}
      </div>
    );
  }

  const cols = nativeTableResult.columns;
  const nativeRows = nativeTableResult.rows.map(r => Object.fromEntries(cols.map((c, i) => [c, r.values[i]])));
  const minMax = nativeTableResult.columnMinMax || {};
  const tableFormats = activeFormats(visual);
  const totalRowVals = nativeTableResult.totalRow?.values;
  const pageStart = tableOffset;
  const pageEnd = Math.min(tableOffset + nativeRows.length, nativeTableResult.totalRowCount);

  return (
    <div className="w-full h-full flex flex-col">
      <div className="flex-1 overflow-auto text-xs">
        <table className="min-w-full divide-y divide-slate-200 dark:divide-slate-700 text-left">
          <thead className="bg-slate-50 dark:bg-slate-800 sticky top-0">
            <tr>
              {cols.map(col => (
                <th
                  key={col}
                  aria-sort={ariaSortFor(col)}
                  onClick={() => onHeaderSortClick(col)}
                  title={sortColumnHintText}
                  className="group/th px-2 py-1 font-semibold text-slate-700 dark:text-slate-200 bg-slate-100 dark:bg-slate-800 cursor-pointer hover:text-amber-700 dark:hover:text-amber-400 select-none"
                >
                  <span className="inline-flex items-center gap-1">
                    {col}
                    {renderSortArrow(col)}
                  </span>
                </th>
              ))}
              <th className="px-1.5 py-1 font-semibold text-slate-700 dark:text-slate-200 bg-slate-100 dark:bg-slate-800 w-12 text-center">Drill</th>
            </tr>
          </thead>
          <tbody className="divide-y divide-slate-100 dark:divide-slate-800 bg-white dark:bg-slate-900">
            {nativeRows.map((row, i) => {
              const firstCol = cols[0] || 'Categoria';
              const firstVal = row[firstCol];
              return (
                <tr key={i} className="hover:bg-amber-50/50 dark:hover:bg-slate-800/60 group/row">
                  {cols.map(col => {
                    const colVal = row[col];
                    // Gradient/data-bar domain over the FULL result (engine
                    // min/max), not just this page — [min, max] is enough
                    // since computeFormatForValue only takes Math.min/max.
                    const mm = minMax[col];
                    const colVisible = mm ? [mm[0], mm[1]] : [];
                    const cellFormat = getFieldFormat(tableFormats, col, colVal, colVisible, resolverFromRows(nativeRows, row));
                    return (
                      <FormattedCell
                        key={col}
                        format={cellFormat}
                        onClick={() => {
                          if (colVal !== undefined && colVal !== null) {
                            setCrossFilter(visual.dataConfig.tableId, col, colVal);
                            onDrillPopoverRequest(col, colVal);
                          }
                        }}
                        onMouseEnter={(e) => onCellMouseEnter(e, colVal, undefined, col)}
                        onMouseLeave={onCellMouseLeave}
                        className="px-2 py-1 text-slate-600 dark:text-slate-300 truncate max-w-[120px] cursor-pointer hover:text-amber-800 dark:hover:text-amber-400 hover:font-semibold"
                        title={`Filtrar ou detalhar por ${col}: ${colVal}`}
                      >
                        {typeof colVal === 'number' && isCurrencyField(col) ? formatCurrency(colVal) : colVal === null || colVal === undefined ? blankText : String(colVal)}
                      </FormattedCell>
                    );
                  })}
                  <td className="px-1 py-0.5 text-center">
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        const primaryCol = visual.dataConfig.xAxisField || firstCol;
                        const primaryVal = row[primaryCol] !== undefined ? row[primaryCol] : firstVal;
                        onDrillPopoverRequest(primaryCol, primaryVal);
                      }}
                      className="p-1 text-slate-400 hover:text-amber-700 dark:hover:text-amber-400 hover:bg-amber-100 dark:hover:bg-slate-800 rounded transition-colors"
                      title="Fazer Drill-Through nesta linha"
                    >
                      <Target className="w-3 h-3" />
                    </button>
                  </td>
                </tr>
              );
            })}
          </tbody>
          {totalRowVals && (
            <tfoot className="bg-slate-100 dark:bg-slate-800 font-bold sticky bottom-0">
              <tr>
                {cols.map((col, i) => {
                  const v = totalRowVals[i];
                  return (
                    <td
                      key={col}
                      className="px-2 py-1 text-slate-900 dark:text-amber-300 border-t-2 border-slate-300 dark:border-slate-700 whitespace-nowrap"
                    >
                      {i === 0 && typeof v !== 'number' ? 'Total Geral' : typeof v === 'number' ? (isCurrencyField(col) ? formatCurrency(v) : formatNumber(v)) : ''}
                    </td>
                  );
                })}
                <td className="border-t-2 border-slate-300 dark:border-slate-700" />
              </tr>
            </tfoot>
          )}
        </table>
      </div>
      {/* v0.11 Rodada 2, Frente E: offset/limit pagination — never loads every row at once. */}
      <div className="flex items-center justify-between px-2 py-1 text-[11px] text-slate-500 dark:text-slate-400 border-t border-slate-100 dark:border-slate-800">
        <span>
          {nativeTableResult.totalRowCount === 0
            ? 'Sem linhas'
            : `${pageStart + 1}–${pageEnd} de ${nativeTableResult.totalRowCount.toLocaleString('pt-BR')} linhas`}
        </span>
        <div className="flex items-center gap-1">
          <button
            disabled={tableOffset === 0}
            onClick={() => setTableOffset(Math.max(0, tableOffset - nativeTablePageSize))}
            className="px-1.5 py-0.5 rounded hover:bg-slate-200/60 dark:hover:bg-slate-700/60 disabled:opacity-30 disabled:cursor-not-allowed"
            title="Página anterior"
          >
            <ArrowLeft className="w-3 h-3" />
          </button>
          <button
            disabled={pageEnd >= nativeTableResult.totalRowCount}
            onClick={() => setTableOffset(tableOffset + nativeTablePageSize)}
            className="px-1.5 py-0.5 rounded hover:bg-slate-200/60 dark:hover:bg-slate-700/60 disabled:opacity-30 disabled:cursor-not-allowed"
            title="Próxima página"
          >
            <ArrowRight className="w-3 h-3" />
          </button>
        </div>
      </div>
    </div>
  );
};
