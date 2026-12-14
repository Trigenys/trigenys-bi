/**
 * v0.12 Rodada 3, Frente F: peças compartilhadas pelos construtores puros de
 * opções do ECharts (`cartesian.ts`, `pie.ts`, `other.ts`) — movidas de
 * dentro do `useMemo` de `VisualCard.tsx` SEM mudança de comportamento.
 * Tudo aqui é puro: recebe os valores já resolvidos (tema, moeda, tradução)
 * em vez de ler store/contexto diretamente.
 */
import { formatCurrency, formatNumber } from '../../../../lib/formatter';

/** Paleta de cores do tema (claro/escuro) para eixos, grades e tooltip. */
export interface ChartThemeColors {
  axisColor: string;
  axisBorderColor: string;
  splitLineBorderColor: string;
  tooltipTitleColor: string;
  tooltipValueColor: string;
}

export function themeColorsFor(isDarkMode: boolean): ChartThemeColors {
  return {
    axisColor: isDarkMode ? '#94a3b8' : '#64748b',
    axisBorderColor: isDarkMode ? '#334155' : '#cbd5e1',
    splitLineBorderColor: isDarkMode ? '#1e293b' : '#f1f5f9',
    tooltipTitleColor: isDarkMode ? '#f8fafc' : '#1e293b',
    tooltipValueColor: isDarkMode ? '#cbd5e1' : '#475569',
  };
}

export function baseTooltipFor(isDarkMode: boolean, theme: ChartThemeColors) {
  return {
    backgroundColor: isDarkMode ? '#0f172a' : '#ffffff',
    borderColor: isDarkMode ? '#334155' : '#e2e8f0',
    borderWidth: 1,
    textStyle: { color: theme.tooltipTitleColor, fontSize: 12 },
    transitionDuration: 0,
    confine: true,
    extraCssText: 'pointer-events: none;',
  };
}

export const baseGrid = {
  top: 30,
  left: 50,
  right: 25,
  bottom: 35,
  containLabel: true,
};

export const DEFAULT_PALETTE = [
  '#f59e0b', '#3b82f6', '#10b981', '#8b5cf6', '#ec4899', '#06b6d4', '#64748b',
];

/** Rótulo de EXIBIÇÃO do eixo/categoria — decide "em branco" pela chave
 * tipada (`categoryKeys`) quando disponível, senão cai no texto. */
export function makeAxisCategoryLabel(
  categoryKeysForAxis: unknown[][] | undefined,
  blankText: string,
  labelForKey: (val: string, key: unknown, blankText: string) => string,
  displayCategoryLabel: (val: string, blankText: string) => string
) {
  return (val: string, idx?: number) => {
    const key = idx !== undefined ? categoryKeysForAxis?.[idx]?.[0] : undefined;
    return key !== undefined ? labelForKey(val, key, blankText) : displayCategoryLabel(val, blankText);
  };
}

/** Mesma heurística de `VisualCard.formatCompactDisplay` (abreviação pt-BR
 * Mil/Mi/Bi) usada pelos cartões, pizza/rosca e cascata. */
export function formatCompactDisplay(val: number, isCurr: boolean, currSymbol: string): string {
  const abs = Math.abs(val);
  const sign = val < 0 ? '-' : '';
  let scaled = abs;
  let suffix = '';
  if (abs >= 1_000_000_000) {
    scaled = abs / 1_000_000_000;
    suffix = ' Bi';
  } else if (abs >= 1_000_000) {
    scaled = abs / 1_000_000;
    suffix = ' Mi';
  } else if (abs >= 1_000) {
    scaled = abs / 1_000;
    suffix = ' Mil';
  } else {
    return isCurr ? formatCurrency(val) : formatNumber(val);
  }
  const numStr = scaled.toLocaleString('pt-BR', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
  return isCurr ? `${sign}${currSymbol} ${numStr}${suffix}` : `${sign}${numStr}${suffix}`;
}

export function yAxisValueFormatter(isYCurrency: boolean, currSymbol: string) {
  return (v: number) =>
    isYCurrency
      ? v >= 1000
        ? `${currSymbol} ${(v / 1000).toFixed(0)}k`
        : `${currSymbol} ${v}`
      : v >= 1000
      ? `${(v / 1000).toFixed(0)}k`
      : v;
}
