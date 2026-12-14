/**
 * v0.12 Rodada 3, Frente F: testes NOVOS do construtor puro de colunas
 * (`buildColumnBarOption`), extraído de `VisualCard.tsx`. Cobre o rótulo do
 * eixo de categoria com membro em branco (chave tipada `null`) e com uma
 * categoria REAL cujo texto é o sentinela do motor ("Sem dados") — os dois
 * nunca podem se confundir (ver `blankMember.ts`).
 */
import { describe, expect, it } from 'vitest';
import { labelForKey, displayCategoryLabel } from '../../../blankMember';
import { makeAxisCategoryLabel, themeColorsFor, baseTooltipFor } from '../shared';
import { buildColumnBarOption } from '../cartesian';
import type { Visual } from '../../../../../types/bi';

function makeVisual(type: Visual['type'], overrides: Partial<Visual['formatConfig']> = {}): Visual {
  return {
    id: 'v1',
    type,
    title: 'Vendas por Canal',
    x: 0, y: 0, w: 300, h: 200,
    dataConfig: { tableId: 'Fato', xAxisField: 'Canal', yAxisFields: ['Vendas'], aggregation: 'SUM' },
    formatConfig: { showTitle: true, ...overrides },
  };
}

const theme = themeColorsFor(false);
const baseTooltip = baseTooltipFor(false, theme);

describe('buildColumnBarOption', () => {
  it('rotula o membro em branco (chave null) como "(Em branco)", nunca pelo texto', () => {
    const visual = makeVisual('column');
    // categoryKeys[0] = null (membro em branco, FK sem correspondência);
    // categoryKeys[1] = 'Loja A' (categoria real).
    const categoryKeys = [[null], ['Loja A']];
    const axisCategoryLabel = makeAxisCategoryLabel(categoryKeys, '(Em branco)', labelForKey, displayCategoryLabel);

    const option = buildColumnBarOption({
      visual,
      categories: ['Sem dados', 'Loja A'],
      series: [{ name: 'Vendas', data: [10, 20] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      theme,
      baseTooltip,
      axisCategoryLabel,
      isCurrencyField: () => false,
    });

    const xAxis = (option as any).xAxis;
    expect(xAxis.axisLabel.formatter('Sem dados', 0)).toBe('(Em branco)');
    expect(xAxis.axisLabel.formatter('Loja A', 1)).toBe('Loja A');
  });

  it('uma categoria REAL de texto "Sem dados" (chave = ela mesma) NUNCA é tratada como em branco', () => {
    const visual = makeVisual('column');
    // categoryKeys[0] = 'Sem dados' — categoria real, não o sentinela (key !== null).
    const categoryKeys = [['Sem dados']];
    const axisCategoryLabel = makeAxisCategoryLabel(categoryKeys, '(Em branco)', labelForKey, displayCategoryLabel);

    const option = buildColumnBarOption({
      visual,
      categories: ['Sem dados'],
      series: [{ name: 'Vendas', data: [5] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      theme,
      baseTooltip,
      axisCategoryLabel,
      isCurrencyField: () => false,
    });

    const xAxis = (option as any).xAxis;
    expect(xAxis.axisLabel.formatter('Sem dados', 0)).toBe('Sem dados');
  });

  it('empilha a série só quando stacked-column, e mantém as barras verticais normais sem empilhar', () => {
    const series = [{ name: 'A', data: [1, 2] }, { name: 'B', data: [3, 4] }];
    const commonParams = {
      categories: ['Cat1', 'Cat2'],
      series,
      colors: ['#f59e0b', '#3b82f6'],
      isYCurrency: false,
      currSymbol: 'R$',
      theme,
      baseTooltip,
      axisCategoryLabel: (v: string) => v,
      isCurrencyField: () => false,
    };

    const stacked = buildColumnBarOption({ visual: makeVisual('stacked-column'), ...commonParams });
    expect((stacked as any).series.every((s: any) => s.stack === 'total')).toBe(true);

    const plain = buildColumnBarOption({ visual: makeVisual('column'), ...commonParams });
    expect((plain as any).series.every((s: any) => s.stack === undefined)).toBe(true);
  });

  it('bar/stacked-bar usa eixo de categoria invertido no Y (ranking Power BI: 1º no topo)', () => {
    const option = buildColumnBarOption({
      visual: makeVisual('bar'),
      categories: ['A', 'B'],
      series: [{ name: 'Vendas', data: [10, 20] }],
      colors: ['#f59e0b'],
      isYCurrency: false,
      currSymbol: 'R$',
      theme,
      baseTooltip,
      axisCategoryLabel: (v: string) => v,
      isCurrencyField: () => false,
    });
    expect((option as any).yAxis.type).toBe('category');
    expect((option as any).yAxis.inverse).toBe(true);
  });
});
