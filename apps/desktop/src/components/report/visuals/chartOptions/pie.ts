/**
 * v0.12 Rodada 3, Frente F: opções puras do ECharts para pizza/rosca —
 * movidas do `case 'pie'/'donut'` dentro do `useMemo` de `VisualCard.tsx`.
 * Mesmo comportamento, só parametrizado.
 */
import { formatCurrency, formatNumber, formatPercent, formatValue } from '../../../../lib/formatter';
import { NO_DATA_PLACEHOLDER, displayCategoryLabel } from '../../blankMember';
import type { Visual } from '../../../../types/bi';
import { formatCompactDisplay, type ChartThemeColors } from './shared';

export interface PieMeasureLike {
  format?: string;
  formatString?: string;
}

export interface PieBuildParams {
  visual: Visual;
  categories: string[];
  series: { name: string; data: (number | null)[] }[];
  colors: string[];
  isYCurrency: boolean;
  currSymbol: string;
  isDarkMode: boolean;
  theme: ChartThemeColors;
  baseTooltip: Record<string, unknown>;
  blankText: string;
  uncategorizedText: string;
  noDataToDisplayText: string;
  valueLabelText: string;
  isCurrencyField: (field: string) => boolean;
  /** `measures.find(...)` já resolvida para o campo Y (ou undefined). */
  activeMeasure?: PieMeasureLike;
}

/** `pie`/`donut`. */
export function buildPieDonutOption(p: PieBuildParams): Record<string, unknown> {
  const {
    visual, categories, series, colors, isYCurrency, currSymbol, isDarkMode, theme, baseTooltip,
    blankText, uncategorizedText, noDataToDisplayText, valueLabelText, isCurrencyField, activeMeasure,
  } = p;

  const rawPieData = categories.map((cat, i) => {
    const rawVal = series[0]?.data[i] ?? 0;
    const numVal = typeof rawVal === 'number' && !isNaN(rawVal) ? rawVal : Number(rawVal) || 0;
    return {
      name: cat || uncategorizedText,
      value: Math.abs(numVal),
      rawValue: numVal,
    };
  });

  const hasNonZero = rawPieData.some(d => d.value > 0);
  const nonZeroSlices = hasNonZero ? rawPieData.filter(d => d.value > 0) : rawPieData;
  const pieData = nonZeroSlices.length > 0 ? nonZeroSlices : [{ name: NO_DATA_PLACEHOLDER, value: 0, rawValue: 0 }];

  const yFieldName = visual.dataConfig.yAxisFields?.[0] || '';

  const formatVal = (val: number): string => {
    if (visual.formatConfig.displayUnits === 'auto') {
      const isCurr = activeMeasure?.format === 'currency' || isYCurrency || isCurrencyField(yFieldName);
      return formatCompactDisplay(val, isCurr, currSymbol);
    }
    if (activeMeasure) {
      if (activeMeasure.formatString) {
        return formatValue(val, activeMeasure.formatString);
      }
      if (activeMeasure.format === 'currency') return formatCurrency(val);
      if (activeMeasure.format === 'percentage') return formatPercent(val);
      if (activeMeasure.format === 'integer') return formatNumber(Math.round(val));
      if (activeMeasure.format === 'number') return formatNumber(val);
    }
    if (isYCurrency || isCurrencyField(yFieldName)) {
      return formatCurrency(val);
    }
    return formatNumber(val);
  };

  const donutTotal = hasNonZero ? nonZeroSlices.reduce((acc, item) => acc + item.rawValue, 0) : 0;

  return {
    animation: true,
    animationDuration: 0,
    animationDurationUpdate: 0,
    stateAnimation: { duration: 0 },
    color: colors,
    ...(visual.type === 'donut' && hasNonZero
      ? {
          title: {
            text: formatVal(donutTotal),
            left: 'center',
            top: (visual.formatConfig.showLegend ?? true) ? '40%' : '46%',
            textStyle: { fontSize: 15, fontWeight: 'bold', color: theme.tooltipTitleColor },
          },
        }
      : {}),
    tooltip: {
      ...baseTooltip,
      trigger: 'item',
      formatter: (d: any) => {
        if (d.name === NO_DATA_PLACEHOLDER) {
          return `<div style="font-weight:600;color:${theme.axisColor};padding:2px 4px;">${noDataToDisplayText}</div>`;
        }
        const displayName = displayCategoryLabel(d.name, blankText);
        const actualVal = d.data?.rawValue !== undefined ? d.data.rawValue : d.value;
        const valStr = formatVal(actualVal);
        const percentStr = typeof d.percent === 'number' ? `${d.percent.toFixed(1)}%` : '';
        return `<div style="font-weight:600;color:${theme.tooltipTitleColor};margin-bottom:2px;">${displayName}</div>
                <div style="font-size:12px;color:${theme.tooltipValueColor};">${valueLabelText}: <b style="color:${theme.tooltipTitleColor};">${valStr}</b> ${percentStr ? `(${percentStr})` : ''}</div>`;
      },
    },
    legend: {
      show: visual.formatConfig.showLegend ?? true,
      type: 'scroll',
      bottom: 4,
      left: 'center',
      itemWidth: 10,
      itemHeight: 10,
      textStyle: { fontSize: 11, color: theme.axisColor },
      pageIconSize: 10,
      pageTextStyle: { fontSize: 10, color: theme.axisColor },
      formatter: (name: string) => displayCategoryLabel(name, blankText),
    },
    series: [
      {
        name: visual.title || (visual.type === 'donut' ? 'Gráfico de Rosca' : 'Gráfico de Pizza'),
        type: 'pie',
        radius: visual.type === 'donut' ? ['45%', '72%'] : '68%',
        center: ['50%', (visual.formatConfig.showLegend ?? true) ? '44%' : '50%'],
        avoidLabelOverlap: true,
        itemStyle: {
          borderRadius: visual.type === 'donut' ? 4 : 2,
          borderColor: isDarkMode ? '#1e293b' : '#ffffff',
          borderWidth: 2,
        },
        label: {
          show: visual.formatConfig.showDataLabels ?? true,
          formatter: (d: any) => {
            if (d.name === NO_DATA_PLACEHOLDER) return '';
            const displayName = displayCategoryLabel(d.name, blankText);
            const actualVal = d.data?.rawValue !== undefined ? d.data.rawValue : d.value;
            const percentStr = typeof d.percent === 'number' ? `${d.percent.toFixed(1)}%` : '';
            const compactVal = formatCompactDisplay(actualVal, isYCurrency || isCurrencyField(yFieldName) || activeMeasure?.format === 'currency', currSymbol);
            return percentStr ? `${displayName}: ${compactVal} (${percentStr})` : `${displayName}: ${compactVal}`;
          },
          fontSize: 10,
          color: theme.axisColor,
        },
        labelLine: {
          show: visual.formatConfig.showDataLabels ?? true,
          length: 8,
          length2: 8,
        },
        data: pieData,
      },
    ],
  };
}
