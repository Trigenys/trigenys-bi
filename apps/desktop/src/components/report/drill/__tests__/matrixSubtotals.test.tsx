// @vitest-environment jsdom
/**
 * v0.12 Rodada 4 (Frente H): subtotal/total liga-desliga por nível na matriz.
 * Cobre: master switch (liga/desliga geral), per-level (desliga só um nível),
 * posição do subtotal (topo/rodapé) e os totais gerais independentes
 * (coluna "Total" à direita / linha "Total geral" no rodapé) — nenhum deles
 * muda o VALOR de nenhuma folha, só o que aparece desenhado.
 */
import React from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { HierarchicalMatrix } from '../HierarchicalMatrix';
import { COLLAPSED_MATRIX, DrillLevel } from '../../../../lib/drill';
import { MatrixQueryResult } from '../engineQuery';
import { Visual } from '../../../../types/bi';

afterEach(() => cleanup());

const levels: DrillLevel[] = [
  { field: 'dCategoria.Nome', caption: 'Categoria' },
  { field: 'dRegiao.Nome', caption: 'Regiao' },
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
      yAxisFields: ['Valor'],
      matrixRowFields: ['dCategoria.Nome', 'dRegiao.Nome'],
      matrixFormat,
    },
    formatConfig: { showTitle: true },
  };
}

/** A (subtotal, expandido) -> Norte (folha), Sul (folha); B igual. */
function data(): MatrixQueryResult {
  return {
    seriesNames: ['Valor'],
    rows: [
      {
        key: 'A',
        label: 'A',
        values: [15],
        rowTotal: null,
        hasChildren: true,
        expanded: true,
        children: [
          { key: 'Norte', label: 'Norte', values: [10], rowTotal: null, hasChildren: false, expanded: false, children: [] },
          { key: 'Sul', label: 'Sul', values: [5], rowTotal: null, hasChildren: false, expanded: false, children: [] },
        ],
      },
      {
        key: 'B',
        label: 'B',
        values: [150],
        rowTotal: null,
        hasChildren: true,
        expanded: true,
        children: [
          { key: 'Norte', label: 'Norte', values: [100], rowTotal: null, hasChildren: false, expanded: false, children: [] },
          { key: 'Sul', label: 'Sul', values: [50], rowTotal: null, hasChildren: false, expanded: false, children: [] },
        ],
      },
    ],
    columnTotals: [165],
    grandTotal: 165,
  };
}

function renderMatrix(matrixFormat?: any) {
  return render(
    <HierarchicalMatrix
      visual={baseVisual(matrixFormat)}
      levels={levels}
      data={data()}
      error={null}
      expansion={COLLAPSED_MATRIX}
      onExpansionChange={() => {}}
      isCurrencyField={() => false}
    />
  );
}

describe('HierarchicalMatrix: subtotal/total liga-desliga por nível (v0.12 Frente H)', () => {
  it('padrão (sem matrixFormat): subtotal de nível 0 aparece, folhas e total geral aparecem', () => {
    renderMatrix(undefined);
    const rows = screen.getAllByRole('row');
    // cabeçalho + A(subtotal) + Norte + Sul + B(subtotal) + Norte + Sul + rodapé
    expect(rows.length).toBe(8);
    expect(screen.getByText('A')).toBeTruthy();
    expect(screen.getAllByText('Norte').length).toBe(2);
    expect(screen.getByText('Total Geral')).toBeTruthy();
  });

  it('rowSubtotalsEnabled: false esconde TODO subtotal de linha, mas mantém as folhas com o MESMO valor', () => {
    renderMatrix({ rowSubtotalsEnabled: false });
    const rows = screen.getAllByRole('row');
    // cabeçalho + 4 folhas + rodapé = 6 (sem as 2 linhas de subtotal A/B)
    expect(rows.length).toBe(6);
    expect(screen.getAllByText('Norte').length).toBe(2);
    expect(screen.getByText('100')).toBeTruthy(); // folha B/Norte intacta
  });

  it('rowSubtotals por nível: desligar só o nível 0 esconde A/B mas mantém o resto', () => {
    renderMatrix({ rowSubtotals: [false] });
    const rows = screen.getAllByRole('row');
    expect(rows.length).toBe(6);
  });

  it('totalPosition "first": subtotal aparece ANTES dos filhos (comportamento padrão de antes desta frente)', () => {
    renderMatrix({ totalPosition: 'first' });
    const rowCells = screen.getAllByRole('row').map(r => r.textContent || '');
    const idxA = rowCells.findIndex(t => t.includes('A') && !t.includes('Norte') && !t.includes('Sul'));
    const idxANorte = rowCells.findIndex((t, i) => i > idxA && t.includes('Norte'));
    expect(idxA).toBeGreaterThan(-1);
    expect(idxANorte).toBeGreaterThan(idxA);
  });

  it('rowTotals: false esconde a coluna "Total" à direita, sem mudar nenhum valor de célula', () => {
    renderMatrix({ rowTotals: false });
    expect(screen.queryByTestId('matrix-total-Valor')).toBeTruthy(); // total de COLUNA (rodapé) continua
    expect(screen.getByText('100')).toBeTruthy();
  });

  it('columnTotals: false esconde a linha "Total Geral" no rodapé', () => {
    renderMatrix({ columnTotals: false });
    expect(screen.queryByText('Total Geral')).toBeNull();
    expect(screen.getByText('100')).toBeTruthy(); // folhas continuam normais
  });

  it('subtotalLabel customizado substitui o texto do cabeçalho "Total"', () => {
    // A coluna "Total" só aparece com 2+ séries (sem pivô de colunas) — ver `showTotalCol`.
    const twoSeries: MatrixQueryResult = {
      ...data(),
      seriesNames: ['Valor', 'Valor2'],
      rows: data().rows.map(r => ({ ...r, values: [...r.values, r.values[0]], children: r.children.map(c => ({ ...c, values: [...c.values, c.values[0]] })) })),
      columnTotals: [165, 165],
    };
    render(
      <HierarchicalMatrix
        visual={baseVisual({ subtotalLabel: 'Soma' })}
        levels={levels}
        data={twoSeries}
        error={null}
        expansion={COLLAPSED_MATRIX}
        onExpansionChange={() => {}}
        isCurrencyField={() => false}
      />
    );
    expect(screen.getByText('Soma')).toBeTruthy();
  });
});
