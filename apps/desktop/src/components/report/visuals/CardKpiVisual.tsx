import React from 'react';
import type { Measure, Visual } from '../../../types/bi';
import { formatCurrency, formatNumber, formatPercent, formatValue } from '../../../lib/formatter';
import { activeFormats, cellStyleFromFormat, getFieldFormat } from '../conditionalFormat/apply';
import { formatCompactDisplay } from './chartOptions/shared';

export interface CardKpiVisualProps {
  visual: Visual;
  summaryValue: number | undefined;
  measures: Measure[];
  isCurrencyField: (fieldName: string) => boolean;
  currSymbol: string;
  totalLabelText: string;
}

/**
 * v0.12 Rodada 3, Frente F: visual `card`/`kpi`, extraído de
 * `VisualCard.tsx` sem mudança de comportamento (mesma heurística de
 * moeda/percentual pelo título/nome do campo, mesma formatação condicional).
 */
export const CardKpiVisual: React.FC<CardKpiVisualProps> = ({ visual, summaryValue, measures, isCurrencyField, currSymbol, totalLabelText }) => {
  const isValBlank = summaryValue === null || summaryValue === undefined || isNaN(summaryValue);
  const showZero = Boolean(visual.formatConfig?.showBlankAsZero);
  const val = isValBlank ? 0 : (summaryValue ?? 0);
  const yField = visual.dataConfig.yAxisFields?.[0] || '';
  const targetMeasure = measures.find(m => m.name.toLowerCase() === yField.toLowerCase());
  const isPct = visual.title.includes('%') || yField.toLowerCase().includes('pct') || yField.toLowerCase().includes('percent') || targetMeasure?.format === 'percentage';
  const isCurr = isCurrencyField(yField) || targetMeasure?.format === 'currency' ||
    visual.title.toLowerCase().includes('r$') ||
    visual.title.toLowerCase().includes('$') ||
    visual.title.toLowerCase().includes('€') ||
    visual.title.toLowerCase().includes('faturamento') ||
    visual.title.toLowerCase().includes('lucro') ||
    visual.title.toLowerCase().includes('custo') ||
    visual.title.toLowerCase().includes('revenue') ||
    visual.title.toLowerCase().includes('profit') ||
    visual.title.toLowerCase().includes('cost') ||
    visual.title.toLowerCase().includes('precio');

  let displayText = '';
  if (!isValBlank || showZero) {
    if (visual.formatConfig.displayUnits === 'auto' && !isPct) {
      displayText = formatCompactDisplay(val, isCurr, currSymbol);
    } else if (targetMeasure?.formatString) {
      displayText = formatValue(val, targetMeasure.formatString, { showBlankAsZero: showZero, isLegacyColumn: false });
    } else if (isPct) {
      displayText = formatPercent(val);
    } else if (isCurr) {
      displayText = formatCurrency(val);
    } else {
      displayText = formatNumber(val);
    }
  }

  const signColorClass = visual.formatConfig.colorBySign && !isValBlank
    ? val > 0
      ? 'text-emerald-600 dark:text-emerald-400'
      : val < 0
      ? 'text-rose-600 dark:text-rose-400'
      : 'text-slate-800 dark:text-slate-100'
    : 'text-slate-800 dark:text-slate-100';

  const cardCondFormat = isValBlank ? {} : getFieldFormat(activeFormats(visual), yField, val, [val]);

  return (
    <div className="flex flex-col items-center justify-center h-full text-center p-2">
      <span
        className={`text-3xl font-extrabold tracking-tight ${cardCondFormat.color ? '' : signColorClass}`}
        style={cellStyleFromFormat(cardCondFormat)}
      >
        {displayText}
      </span>
      <span className="text-xs font-medium text-slate-500 dark:text-slate-400 mt-1">
        {visual.dataConfig.tableId} • {visual.dataConfig.yAxisFields?.[0] || totalLabelText} ({visual.dataConfig.aggregation || 'SUM'})
      </span>
    </div>
  );
};
