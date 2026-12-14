import React from 'react';
import type { Measure, Visual } from '../../../types/bi';
import { formatCurrency, formatNumber, formatPercent, formatValue } from '../../../lib/formatter';
import { activeFormats, getFieldFormat } from '../conditionalFormat/apply';
import { formatCompactDisplay } from './chartOptions/shared';

export interface MultiCardVisualProps {
  visual: Visual;
  categories: string[];
  series: { name: string; data: (number | null)[] }[];
  measures: Measure[];
  isCurrencyField: (fieldName: string) => boolean;
  currSymbol: string;
}

/**
 * v0.12 Rodada 3, Frente F: visual `multi-card`, extraído de
 * `VisualCard.tsx` sem mudança de comportamento.
 */
export const MultiCardVisual: React.FC<MultiCardVisualProps> = ({ visual, categories, series, measures, isCurrencyField, currSymbol }) => {
  const cols = visual.formatConfig.cardColumns && visual.formatConfig.cardColumns > 0
    ? visual.formatConfig.cardColumns
    : Math.min(Math.max(1, categories.length), 3);

  return (
    <div
      className="w-full h-full overflow-auto grid gap-2 p-2 items-center"
      style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}
    >
      {categories.map((label, idx) => {
        const rawVal = Number(series[0]?.data[idx] ?? 0) || 0;
        const multiCardFormat = getFieldFormat(activeFormats(visual), label, rawVal, [rawVal]);
        const targetMeasure = measures.find(m => m.name.toLowerCase() === label.toLowerCase());
        const isPct = targetMeasure?.format === 'percentage' || label.includes('%');
        const isCurr = targetMeasure?.format === 'currency' || isCurrencyField(label);
        let formatted: string;
        if (visual.formatConfig.displayUnits === 'auto' && !isPct) {
          formatted = formatCompactDisplay(rawVal, isCurr, currSymbol);
        } else if (targetMeasure?.formatString) {
          formatted = formatValue(rawVal, targetMeasure.formatString, {
            showBlankAsZero: Boolean(visual.formatConfig?.showBlankAsZero),
            isLegacyColumn: false,
          });
        } else if (isPct) {
          formatted = formatPercent(rawVal);
        } else if (isCurr) {
          formatted = formatCurrency(rawVal);
        } else {
          formatted = formatNumber(rawVal);
        }
        const signColorClass = visual.formatConfig.colorBySign
          ? rawVal > 0
            ? 'text-emerald-600 dark:text-emerald-400'
            : rawVal < 0
            ? 'text-rose-600 dark:text-rose-400'
            : 'text-slate-900 dark:text-slate-100'
          : 'text-slate-900 dark:text-slate-100';
        return (
          <div
            key={label}
            className="p-2.5 rounded-lg border border-slate-200 dark:border-slate-700 bg-slate-50/70 dark:bg-slate-800/50 flex flex-col justify-center min-w-0"
            style={multiCardFormat.background ? { backgroundColor: multiCardFormat.background } : undefined}
          >
            <span className="text-[11px] font-semibold text-slate-500 dark:text-slate-400 truncate" title={label}>
              {label}
            </span>
            <span
              className={`text-lg font-extrabold mt-0.5 truncate ${multiCardFormat.color ? '' : signColorClass}`}
              style={multiCardFormat.color ? { color: multiCardFormat.color } : undefined}
            >
              {formatted}
            </span>
          </div>
        );
      })}
    </div>
  );
};
