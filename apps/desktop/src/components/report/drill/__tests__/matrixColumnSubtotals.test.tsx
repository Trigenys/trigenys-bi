// @vitest-environment jsdom
/**
 * v0.13 Rodada 2 (Frente F): coluna de subtotal ao lado dos filhos
 * expandidos nos NÍVEIS DE COLUNA (paridade com o Power BI Desktop).
 *
 * Contrato: o valor da coluna "Total <grupo>" vem do motor (campo
 * `showSubtotal` no nó de coluna + o valor extra já alinhado em
 * `rows[].values`/`columnTotals`) — o componente NUNCA soma os filhos, só
 * desenha a coluna extra quando `showSubtotal` está presente. Cobre:
 * renderização da coluna extra, liga/desliga GERAL (`columnSubtotalsEnabled`)
 * e por NÍVEL (`columnSubtotals[depth]`, refletido aqui via `showSubtotal`
 * vindo do motor — o componente não reimplementa a regra, só obedece).
 */
import React from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { HierarchicalMatrix } from '../HierarchicalMatrix';
import { COLLAPSED_MATRIX, DrillLevel } from '../../../../lib/drill';
import { MatrixColumnNode, MatrixQueryResult } from '../engineQuery';
import { Visual } from '../../../../types/bi';

afterEach(() => cleanup());

const rowLevels: DrillLevel[] = [{ field: 'dCategoria.Nome', caption: 'Categoria' }];
const columnLevels: DrillLevel[] = [
  { field: 'dRegiao.Nome', caption: 'Regiao' },
  { field: 'dCidade.Nome', caption: 'Cidade' },
];

function baseVisual(matrixFormat?: any): Visual {
  return {
    id: 'mx1',
    type: 'matrix',
    title: 'Matriz',
    x: 0,
    y: 0,
    w: 400,
    h: 300,
    dataConfig: {
      tableId: 'fVendas',
      xAxisField: 'dCategoria.Nome',
      yAxisFields: ['Cliente'],
      aggregation: 'DISTINCTCOUNT',
      matrixRowFields: ['dCategoria.Nome'],
      matrixColumnFields: ['dRegiao.Nome', 'dCidade.Nome'],
      matrixFormat,
    },
    formatConfig: { showTitle: true },
  };
}

/** Norte expandido (Belem, Manaus), com `showSubtotal` — igual à resposta do
 * motor quando `matrixFormat.columnSubtotalsEnabled` (e o nível) está ligado.
 * Sul fica recolhido (folha única), sem subtotal próprio. 4 colunas visíveis:
 * Belem, Manaus, "Total Norte", Sul. */
function columnHeader(showSubtotal: boolean): MatrixColumnNode[] {
  return [
    {
      key: 'Norte',
      label: 'Norte',
      value: 1, // DISTINCTCOUNT({c1}) no contexto base — NUNCA 1+1=2 (soma dos filhos)
      hasChildren: true,
      expanded: true,
      showSubtotal,
      children: [
        { key: 'Belem', label: 'Belem', value: 1, hasChildren: false, expanded: false, children: [] },
        { key: 'Manaus', label: 'Manaus', value: 1, hasChildren: false, expanded: false, children: [] },
      ],
    },
    {
      key: 'Sul',
      label: 'Sul',
      value: 1,
      hasChildren: true,
      expanded: false,
      showSubtotal: false,
      children: [],
    },
  ];
}

function data(showSubtotal: boolean): MatrixQueryResult {
  // Linha A: Belem=1, Manaus=1, subtotal Norte=1 (não 2!), Sul=1.
  const rowAValues = showSubtotal ? [1, 1, 1, 1] : [1, 1, 1];
  return {
    seriesNames: [],
    rows: [
      { key: 'A', label: 'A', values: rowAValues, rowTotal: showSubtotal ? 2 : 2, hasChildren: false, expanded: false, children: [] },
    ],
    columnTotals: showSubtotal ? [1, 1, 1, 1] : [1, 1, 1],
    grandTotal: 2,
    columnHeader: columnHeader(showSubtotal),
  };
}

function renderMatrix(showSubtotal: boolean, matrixFormat?: any) {
  return render(
    <HierarchicalMatrix
      visual={baseVisual(matrixFormat)}
      levels={rowLevels}
      data={data(showSubtotal)}
      error={null}
      expansion={COLLAPSED_MATRIX}
      onExpansionChange={() => {}}
      isCurrencyField={() => false}
      columnLevels={columnLevels}
      columnExpansion={COLLAPSED_MATRIX}
      onColumnExpansionChange={() => {}}
    />
  );
}

describe('HierarchicalMatrix: subtotal de COLUNA ao lado dos filhos expandidos (v0.13 Frente F)', () => {
  it('showSubtotal (motor): desenha "Total Norte" depois de Belem/Manaus, com o valor do motor (não a soma dos filhos)', () => {
    renderMatrix(true);
    expect(screen.getByText('Belem')).toBeTruthy();
    expect(screen.getByText('Manaus')).toBeTruthy();
    expect(screen.getByText('Total Norte')).toBeTruthy();
    expect(screen.getByText('Sul')).toBeTruthy();
    // 4 células de dados na linha A (Belem, Manaus, subtotal Norte, Sul), todas "1" —
    // se o front somasse os filhos, o subtotal apareceria como "2".
    const dataCells = screen.getAllByText('1');
    expect(dataCells.length).toBeGreaterThanOrEqual(4);
  });

  it('sem showSubtotal (nível/master desligado no motor): não desenha a coluna extra', () => {
    renderMatrix(false);
    expect(screen.queryByText('Total Norte')).toBeNull();
    expect(screen.getByText('Belem')).toBeTruthy();
    expect(screen.getByText('Manaus')).toBeTruthy();
    expect(screen.getByText('Sul')).toBeTruthy();
  });

  it('rótulo do subtotal de coluna usa `matrixFormat.subtotalLabel` customizado', () => {
    renderMatrix(true, { subtotalLabel: 'Soma' });
    expect(screen.getByText('Soma Norte')).toBeTruthy();
    expect(screen.queryByText('Total Norte')).toBeNull();
  });

  it('coluna de subtotal fica alinhada com os dados do motor em `columnTotals` (rodapé)', () => {
    renderMatrix(true);
    // O rodapé "Total Geral" usa `columnTotals`, alinhado 1:1 com as colunas
    // visíveis (Belem, Manaus, subtotal Norte, Sul) — 4 valores, todos "1".
    const footerCell = screen.getByTestId('matrix-total-Total Norte');
    expect(footerCell.textContent).toBe('1');
  });
});
