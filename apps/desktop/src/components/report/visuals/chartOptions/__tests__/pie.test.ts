/**
 * v0.12 Rodada 3, Frente F: testes NOVOS do construtor puro de pizza/rosca
 * (`buildPieDonutOption`), extraído de `VisualCard.tsx`.
 */
import { describe, expect, it } from 'vitest';
import { NO_DATA_PLACEHOLDER } from '../../../blankMember';
import { themeColorsFor, baseTooltipFor } from '../shared';
import { buildPieDonutOption } from '../pie';
import type { Visual } from '../../../../../types/bi';

function makeVisual(type: 'pie' | 'donut', overrides: Partial<Visual['formatConfig']> = {}): Visual {
  return {
    id: 'v1',
    type,
    title: 'Vendas por Categoria',
    x: 0, y: 0, w: 300, h: 200,
    dataConfig: { tableId: 'Fato', xAxisField: 'Categoria', yAxisFields: ['Vendas'], aggregation: 'SUM' },
    formatConfig: { showTitle: true, ...overrides },
  };
}

const theme = themeColorsFor(false);
const baseTooltip = baseTooltipFor(false, theme);
const translations = {
  blankText: '(Em branco)',
  uncategorizedText: 'Sem categoria',
  noDataToDisplayText: 'Sem dados para exibir',
  valueLabelText: 'Valor',
};

describe('buildPieDonutOption', () => {
  it('monta uma fatia por categoria, com magnitude absoluta mas valor bruto preservado', () => {
    const option = buildPieDonutOption({
      visual: makeVisual('pie'),
      categories: ['A', 'B'],
      series: [{ name: 'Vendas', data: [-10, 20] }],
      colors: ['#f59e0b', '#3b82f6'],
      isYCurrency: false,
      currSymbol: 'R$',
      isDarkMode: false,
      theme,
      baseTooltip,
      ...translations,
      isCurrencyField: () => false,
    });
    const data = (option as any).series[0].data;
    expect(data).toEqual([
      { name: 'A', value: 10, rawValue: -10 },
      { name: 'B', value: 20, rawValue: 20 },
    ]);
  });

  it('sem nenhuma categoria (visual vazio), usa o placeholder interno de "sem dados"', () => {
    const option = buildPieDonutOption({
      visual: makeVisual('pie'),
      categories: [],
      series: [{ name: 'Vendas', data: [] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      isDarkMode: false,
      theme,
      baseTooltip,
      ...translations,
      isCurrencyField: () => false,
    });
    const data = (option as any).series[0].data;
    expect(data).toEqual([{ name: NO_DATA_PLACEHOLDER, value: 0, rawValue: 0 }]);
    const tooltipHtml = (option as any).tooltip.formatter({ name: NO_DATA_PLACEHOLDER, value: 0, data: { rawValue: 0 } });
    expect(tooltipHtml).toContain(translations.noDataToDisplayText);
  });

  it('rosca (donut) com dados mostra o total no título central; pizza nunca mostra', () => {
    const paramsBase = {
      categories: ['A', 'B'],
      series: [{ name: 'Vendas', data: [10, 20] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      isDarkMode: false,
      theme,
      baseTooltip,
      ...translations,
      isCurrencyField: () => false,
    };
    const donutOption = buildPieDonutOption({ visual: makeVisual('donut'), ...paramsBase });
    expect((donutOption as any).title?.text).toBe('30');

    const pieOption = buildPieDonutOption({ visual: makeVisual('pie'), ...paramsBase });
    expect((pieOption as any).title).toBeUndefined();
  });

  it('legenda e rótulos trocam o rótulo "Sem dados" pela tradução ativa de membro em branco', () => {
    const option = buildPieDonutOption({
      visual: makeVisual('pie'),
      categories: ['Sem dados', 'B'],
      series: [{ name: 'Vendas', data: [10, 20] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      isDarkMode: false,
      theme,
      baseTooltip,
      ...translations,
      isCurrencyField: () => false,
    });
    expect((option as any).legend.formatter('Sem dados')).toBe(translations.blankText);
    expect((option as any).legend.formatter('B')).toBe('B');
  });
});
