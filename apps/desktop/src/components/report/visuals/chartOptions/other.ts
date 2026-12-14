/**
 * v0.12 Rodada 3, Frente F: opções puras do ECharts para
 * treemap/cascata/medidor/funil/dispersão — movidas dos respectivos `case`
 * dentro do `useMemo` de `VisualCard.tsx`. Mesmo comportamento, só
 * parametrizado.
 */
import { formatCurrency, formatNumber } from '../../../../lib/formatter';
import type { Visual } from '../../../../types/bi';
import { formatCompactDisplay, type ChartThemeColors } from './shared';

type Series = { name: string; data: (number | null)[] };

export interface TreemapBuildParams {
  categories: string[];
  series: Series[];
  colors: string[];
  isYCurrency: boolean;
  isDarkMode: boolean;
  baseTooltip: Record<string, unknown>;
}

export function buildTreemapOption(p: TreemapBuildParams): Record<string, unknown> {
  const { categories, series, colors, isYCurrency, isDarkMode, baseTooltip } = p;
  const treeData = categories.map((cat, i) => ({ name: cat, value: series[0]?.data[i] ?? 0 }));
  return {
    animation: false,
    color: colors,
    tooltip: {
      ...baseTooltip,
      formatter: (d: any) => {
        const valStr = isYCurrency ? formatCurrency(d.value) : formatNumber(d.value);
        return `${d.name}: ${valStr}`;
      },
    },
    series: [
      {
        type: 'treemap',
        data: treeData,
        roam: false,
        label: {
          show: true,
          formatter: (d: any) => {
            const valStr = isYCurrency ? formatCurrency(d.value) : d.value;
            return `${d.name}\n${valStr}`;
          },
        },
        itemStyle: { gapWidth: 2, borderColor: isDarkMode ? '#1e293b' : '#fff' },
      },
    ],
  };
}

export interface WaterfallBuildParams {
  visual: Visual;
  categories: string[];
  series: Series[];
  isYCurrency: boolean;
  currSymbol: string;
  theme: ChartThemeColors;
  baseTooltip: Record<string, unknown>;
}

export function buildWaterfallOption(p: WaterfallBuildParams): Record<string, unknown> {
  const { visual, categories, series, isYCurrency, currSymbol, theme, baseTooltip } = p;
  const rawVals = series[0]?.data || [];
  const wfCategories = rawVals.length > 0 ? [...categories, 'Total'] : [...categories];
  const steps: [number, number, number, number, number][] = [];
  let acc = 0;
  rawVals.forEach((rawVal, idx) => {
    const delta = Number(rawVal) || 0;
    const start = acc;
    const end = acc + delta;
    steps.push([idx, start, end, delta, 0]);
    acc = end;
  });
  if (rawVals.length > 0) {
    steps.push([rawVals.length, 0, acc, acc, 1]);
  }

  const fmtWfVal = (v: number) =>
    visual.formatConfig.displayUnits === 'auto'
      ? formatCompactDisplay(v, isYCurrency, currSymbol)
      : isYCurrency
      ? formatCurrency(v)
      : formatNumber(v);

  return {
    animation: false,
    grid: { top: 32, left: 58, right: 24, bottom: 42, containLabel: true },
    tooltip: {
      ...baseTooltip,
      trigger: 'axis',
      axisPointer: { type: 'shadow' },
      formatter: (params: any[]) => {
        const p0 = params?.[0];
        const row = p0?.data as [number, number, number, number, number] | undefined;
        if (!row) return '';
        const [idx, , end, delta, isTotal] = row;
        const label = wfCategories[idx] || '';
        const deltaColor = isTotal === 1 ? '#3b82f6' : delta >= 0 ? '#10b981' : '#ef4444';
        const signPrefix = isTotal === 1 ? '' : delta > 0 ? '+' : '';
        return `<div style="font-weight:600;color:${theme.tooltipTitleColor};margin-bottom:4px;">${label}</div>
          <div style="font-size:12px;color:${theme.tooltipValueColor};">${isTotal === 1 ? 'Total' : 'Variação'}: <b style="color:${deltaColor};">${signPrefix}${fmtWfVal(delta)}</b></div>
          ${isTotal === 0 ? `<div style="font-size:11px;color:${theme.tooltipValueColor};margin-top:2px;">Acumulado: <b style="color:${theme.tooltipTitleColor};">${fmtWfVal(end)}</b></div>` : ''}`;
      },
    },
    xAxis: {
      type: 'category',
      data: wfCategories,
      axisLabel: { rotate: wfCategories.length > 6 ? 25 : 0, fontSize: 10, color: theme.axisColor },
      axisLine: { lineStyle: { color: theme.axisBorderColor } },
    },
    yAxis: {
      type: 'value',
      axisLabel: { fontSize: 10, color: theme.axisColor, formatter: (v: number) => formatCompactDisplay(v, isYCurrency, currSymbol) },
      splitLine: { lineStyle: { type: 'dashed', color: theme.splitLineBorderColor } },
    },
    series: [
      {
        name: visual.title || 'Cascata',
        type: 'custom',
        encode: { x: 0, y: [1, 2] },
        data: steps,
        renderItem: (_params: any, api: any) => {
          const idx = api.value(0) as number;
          const startVal = api.value(1) as number;
          const endVal = api.value(2) as number;
          const deltaVal = api.value(3) as number;
          const isTotal = api.value(4) === 1;

          const topPt = api.coord([idx, Math.max(startVal, endVal)]);
          const botPt = api.coord([idx, Math.min(startVal, endVal)]);
          const bandWidth = api.size([1, 0])[0] * 0.56;
          const barWidth = Math.max(8, Math.min(64, bandWidth));
          const rectHeight = Math.max(2, Math.abs(botPt[1] - topPt[1]));
          const xLeft = topPt[0] - barWidth / 2;
          const fill = isTotal ? '#3b82f6' : deltaVal >= 0 ? '#10b981' : '#ef4444';

          const children: any[] = [
            { type: 'rect', shape: { x: xLeft, y: topPt[1], width: barWidth, height: rectHeight, r: 3 }, style: { fill } },
          ];

          if (!isTotal && idx + 1 < wfCategories.length) {
            const nextPt = api.coord([idx + 1, endVal]);
            children.push({
              type: 'line',
              shape: { x1: topPt[0] + barWidth / 2, y1: nextPt[1], x2: nextPt[0] - barWidth / 2, y2: nextPt[1] },
              style: { stroke: theme.axisBorderColor, lineWidth: 1, lineDash: [3, 3] },
              silent: true,
            });
          }

          if (visual.formatConfig.showDataLabels ?? true) {
            const isDown = !isTotal && deltaVal < 0;
            children.push({
              type: 'text',
              style: {
                text: fmtWfVal(deltaVal),
                x: topPt[0],
                y: isDown ? botPt[1] + 5 : topPt[1] - 5,
                fill: theme.axisColor,
                textAlign: 'center',
                textVerticalAlign: isDown ? 'top' : 'bottom',
                font: '600 10px sans-serif',
              },
              silent: true,
            });
          }

          return { type: 'group', children };
        },
      },
    ],
  };
}

export interface GaugeBuildParams {
  visual: Visual;
  queryResultSummaryValue: number | undefined;
  series: Series[];
  isYCurrency: boolean;
  theme: ChartThemeColors;
  baseTooltip: Record<string, unknown>;
}

export function buildGaugeOption(p: GaugeBuildParams): Record<string, unknown> {
  const { visual, queryResultSummaryValue, series, isYCurrency, theme, baseTooltip } = p;
  const val = Number(queryResultSummaryValue ?? series[0]?.data[0] ?? 0) || 0;
  const target = visual.dataConfig.kpiTarget || Math.max(100, Math.abs(val) * 1.25);
  return {
    animation: false,
    tooltip: { ...baseTooltip, trigger: 'item' },
    series: [
      {
        type: 'gauge',
        min: 0,
        max: target,
        progress: { show: true, width: 12 },
        axisLine: { lineStyle: { width: 12 } },
        axisTick: { show: false },
        splitLine: { length: 8, lineStyle: { width: 2, color: theme.axisColor } },
        axisLabel: { distance: 16, color: theme.axisColor, fontSize: 10 },
        detail: {
          valueAnimation: false,
          fontSize: 16,
          color: theme.tooltipTitleColor,
          formatter: (v: number) => (isYCurrency ? formatCurrency(v) : formatNumber(v)),
        },
        data: [{ value: val, name: visual.title }],
      },
    ],
  };
}

export interface FunnelBuildParams {
  visual: Visual;
  categories: string[];
  series: Series[];
  colors: string[];
  isYCurrency: boolean;
  currSymbol: string;
  theme: ChartThemeColors;
  baseTooltip: Record<string, unknown>;
}

export function buildFunnelOption(p: FunnelBuildParams): Record<string, unknown> {
  const { visual, categories, series, colors, isYCurrency, currSymbol, theme, baseTooltip } = p;
  const funnelData = categories.map((cat, i) => ({
    name: cat,
    value: Math.abs(Number(series[0]?.data[i]) || 0),
    rawValue: Number(series[0]?.data[i]) || 0,
  }));
  const maxVal = Math.max(1, ...funnelData.map(d => d.value));
  const firstVal = funnelData[0]?.value ?? 0;
  const lastVal = funnelData[funnelData.length - 1]?.value ?? 0;
  const showConversion = funnelData.length >= 2 && firstVal > 0;
  const conversionPct = showConversion ? ((lastVal / firstVal) * 100).toFixed(1) : null;
  return {
    animation: false,
    color: colors,
    ...(showConversion
      ? {
          graphic: [
            { type: 'text', left: 'center', top: 6, style: { text: '100%', fill: theme.axisColor, font: '600 10px sans-serif' } },
            { type: 'text', left: 'center', bottom: 4, style: { text: `${conversionPct}%`, fill: theme.axisColor, font: '600 10px sans-serif' } },
          ],
        }
      : {}),
    tooltip: {
      ...baseTooltip,
      trigger: 'item',
      formatter: (d: any) => {
        const raw = d.data?.rawValue ?? d.value;
        const formatted = isYCurrency ? formatCurrency(raw) : formatNumber(raw);
        return `<div style="font-weight:600;color:${theme.tooltipTitleColor}">${d.name}</div>
                <div style="color:${theme.tooltipValueColor}">${formatted}</div>`;
      },
    },
    series: [
      {
        name: visual.title,
        type: 'funnel',
        left: '8%',
        top: 26,
        bottom: 26,
        width: '84%',
        minSize: '22%',
        maxSize: '95%',
        min: 0,
        max: maxVal,
        sort: 'none',
        gap: 3,
        label: {
          show: true,
          position: 'inside',
          fontSize: 11,
          formatter: (d: any) => {
            const raw = d.data?.rawValue ?? d.value;
            const formatted = visual.formatConfig.displayUnits === 'auto'
              ? formatCompactDisplay(raw, isYCurrency, currSymbol)
              : (isYCurrency ? formatCurrency(raw) : formatNumber(raw));
            return `${d.name}: ${formatted}`;
          },
        },
        data: funnelData,
      },
    ],
  };
}

export interface ScatterBuildParams {
  visual: Visual;
  colors: string[];
  theme: ChartThemeColors;
  baseTooltip: Record<string, unknown>;
  /** Pontos já resolvidos (nativo ou raw rows) — resolução de fonte fica em `VisualCard`. */
  scatterData: [number, number][];
}

export function buildScatterOption(p: ScatterBuildParams): Record<string, unknown> {
  const { visual, colors, theme, baseTooltip, scatterData } = p;
  return {
    animation: false,
    grid: { top: 30, left: 50, right: 25, bottom: 35, containLabel: true },
    tooltip: { ...baseTooltip, trigger: 'item' },
    xAxis: {
      type: 'value',
      name: visual.dataConfig.xAxisField,
      nameTextStyle: { color: theme.axisColor },
      axisLabel: { color: theme.axisColor },
      splitLine: { lineStyle: { type: 'dashed', color: theme.splitLineBorderColor } },
    },
    yAxis: {
      type: 'value',
      name: visual.dataConfig.yAxisFields?.[0],
      nameTextStyle: { color: theme.axisColor },
      axisLabel: { color: theme.axisColor },
      splitLine: { lineStyle: { type: 'dashed', color: theme.splitLineBorderColor } },
    },
    series: [{ type: 'scatter', symbolSize: 12, itemStyle: { color: colors[0] }, data: scatterData }],
  };
}
