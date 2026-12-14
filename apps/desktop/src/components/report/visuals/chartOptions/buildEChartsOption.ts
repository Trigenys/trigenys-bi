/**
 * v0.12 Rodada 3, Frente F: dispatcher puro que substitui o
 * `useMemo(() => { switch (visual.type) ... })` de `VisualCard.tsx`.
 * Recebe os valores já resolvidos pelo componente (query, tema, tradução,
 * paleta) e delega para o construtor do tipo certo — SEM mudança de
 * comportamento em relação ao código original.
 */
import { labelForKey, displayCategoryLabel } from '../../blankMember';
import type { Visual } from '../../../../types/bi';
import { baseTooltipFor, makeAxisCategoryLabel, themeColorsFor, DEFAULT_PALETTE } from './shared';
import { buildColumnBarOption, buildLineAreaOption, buildComboOption } from './cartesian';
import { buildPieDonutOption, type PieMeasureLike } from './pie';
import { buildTreemapOption, buildWaterfallOption, buildGaugeOption, buildFunnelOption, buildScatterOption } from './other';

export interface VisualQueryResultLike {
  categories: string[];
  series: { name: string; data: (number | null)[] }[];
  categoryKeys?: unknown[][];
  rawRows: Record<string, unknown>[];
  summaryValue?: number;
}

export interface EChartsOptionTranslations {
  blank: string;
  uncategorized: string;
  noDataToDisplay: string;
  value: string;
}

export interface NativeScatterPoint {
  x?: number | null;
  y?: number | null;
}

export interface BuildEChartsOptionContext {
  visual: Visual;
  queryResult: VisualQueryResultLike;
  /** Resultado da consulta nativa de dispersão (`query_scatter_native`), ou `null`. */
  nativeScatterResult?: { points: NativeScatterPoint[] } | null;
  activePalette?: string[];
  isDarkMode: boolean;
  currSymbol: string;
  t: EChartsOptionTranslations;
  isCurrencyField: (field: string) => boolean;
  /** `measures.find(...)` pelo nome do campo Y (já resolvida pelo chamador, como no código original). */
  activeMeasure?: PieMeasureLike;
}

/** Equivalente a `isCurrencyField(visual.dataConfig.yAxisFields?.[0] || '')`. */
function isYCurrencyFor(ctx: BuildEChartsOptionContext): boolean {
  return ctx.isCurrencyField(ctx.visual.dataConfig.yAxisFields?.[0] || '');
}

export function buildEChartsOption(ctx: BuildEChartsOptionContext): Record<string, unknown> {
  const { visual, queryResult, nativeScatterResult, isDarkMode, currSymbol, t, isCurrencyField } = ctx;
  const { categories, series } = queryResult;
  const colors = visual.formatConfig.colorPalette || ctx.activePalette || DEFAULT_PALETTE;

  const theme = themeColorsFor(isDarkMode);
  const baseTooltip = baseTooltipFor(isDarkMode, theme);
  const axisCategoryLabel = makeAxisCategoryLabel(queryResult.categoryKeys, t.blank, labelForKey, displayCategoryLabel);
  const isYCurrency = isYCurrencyFor(ctx);

  switch (visual.type) {
    case 'column':
    case 'stacked-column':
    case 'bar':
    case 'stacked-bar':
      return buildColumnBarOption({ visual, categories, series, colors, isYCurrency, currSymbol, theme, baseTooltip, axisCategoryLabel, isCurrencyField });

    case 'line':
    case 'area':
      return buildLineAreaOption({ visual, categories, series, colors, isYCurrency, currSymbol, theme, baseTooltip, axisCategoryLabel, isCurrencyField });

    case 'pie':
    case 'donut':
      return buildPieDonutOption({
        visual, categories, series, colors, isYCurrency, currSymbol, isDarkMode, theme, baseTooltip,
        blankText: t.blank, uncategorizedText: t.uncategorized, noDataToDisplayText: t.noDataToDisplay,
        valueLabelText: t.value, isCurrencyField, activeMeasure: ctx.activeMeasure,
      });

    case 'treemap':
      return buildTreemapOption({ categories, series, colors, isYCurrency, isDarkMode, baseTooltip });

    case 'waterfall':
      return buildWaterfallOption({ visual, categories, series, isYCurrency, currSymbol, theme, baseTooltip });

    case 'combo':
      return buildComboOption({ visual, categories, series, colors, isYCurrency, currSymbol, theme, baseTooltip, axisCategoryLabel, isCurrencyField });

    case 'gauge':
      return buildGaugeOption({ visual, queryResultSummaryValue: queryResult.summaryValue, series, isYCurrency, theme, baseTooltip });

    case 'funnel':
      return buildFunnelOption({ visual, categories, series, colors, isYCurrency, currSymbol, theme, baseTooltip });

    case 'scatter': {
      const scatterData: [number, number][] = nativeScatterResult
        ? nativeScatterResult.points.map(pt => [pt.x ?? 0, pt.y ?? 0])
        : queryResult.rawRows.map(r => [
            Number(r[visual.dataConfig.xAxisField || 'KmRodado']) || 0,
            Number(r[visual.dataConfig.yAxisFields?.[0] || 'CustoTotalViagem']) || 0,
          ]);
      return buildScatterOption({ visual, colors, theme, baseTooltip, scatterData });
    }

    default:
      return {};
  }
}
