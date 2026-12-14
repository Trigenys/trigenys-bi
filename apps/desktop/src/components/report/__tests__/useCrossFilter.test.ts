/**
 * v0.12 Rodada 3, Frente F: testes NOVOS do hook `useCrossFilter`, extraído
 * de `VisualCard.tsx` (`onChartClick`). Cobre o clique numa categoria real,
 * o clique no membro em branco (filtra por `null`, pela chave tipada) e o
 * placeholder interno de "sem dados nenhum" (nunca um filtro).
 */
// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { renderHook } from '@testing-library/react';
import { act } from 'react';
import { useCrossFilter } from '../useCrossFilter';
import { NO_DATA_PLACEHOLDER } from '../blankMember';
import type { Visual } from '../../../types/bi';

function makeVisual(): Visual {
  return {
    id: 'v1',
    type: 'column',
    title: 'Vendas por Canal',
    x: 0, y: 0, w: 300, h: 200,
    dataConfig: { tableId: 'Fato', xAxisField: 'Canal', yAxisFields: ['Vendas'], aggregation: 'SUM' },
    formatConfig: { showTitle: true },
  };
}

describe('useCrossFilter', () => {
  it('clique numa categoria real aplica o filtro cruzado pelo rótulo', () => {
    const setCrossFilter = vi.fn();
    const onDrillPopoverRequest = vi.fn();
    const { result } = renderHook(() =>
      useCrossFilter({
        visual: makeVisual(),
        queryResult: { categoryKeys: [['Loja A']] },
        setCrossFilter,
        handleDrillPointClick: () => false,
        onDrillPopoverRequest,
      })
    );

    act(() => result.current.onChartClick({ name: 'Loja A', dataIndex: 0 }));

    expect(setCrossFilter).toHaveBeenCalledWith('Fato', 'Canal', 'Loja A');
    expect(onDrillPopoverRequest).toHaveBeenCalledWith('Canal', 'Loja A');
  });

  it('clique no membro em branco (chave null) filtra por null, nunca pelo texto', () => {
    const setCrossFilter = vi.fn();
    const onDrillPopoverRequest = vi.fn();
    const { result } = renderHook(() =>
      useCrossFilter({
        visual: makeVisual(),
        queryResult: { categoryKeys: [[null]] },
        setCrossFilter,
        handleDrillPointClick: () => false,
        onDrillPopoverRequest,
      })
    );

    act(() => result.current.onChartClick({ name: 'Sem dados', dataIndex: 0 }));

    expect(setCrossFilter).toHaveBeenCalledWith('Fato', 'Canal', null);
  });

  it('categoria REAL "Sem dados" (chave = ela mesma) filtra pela string, não por null', () => {
    const setCrossFilter = vi.fn();
    const { result } = renderHook(() =>
      useCrossFilter({
        visual: makeVisual(),
        queryResult: { categoryKeys: [['Sem dados']] },
        setCrossFilter,
        handleDrillPointClick: () => false,
        onDrillPopoverRequest: vi.fn(),
      })
    );

    act(() => result.current.onChartClick({ name: 'Sem dados', dataIndex: 0 }));

    expect(setCrossFilter).toHaveBeenCalledWith('Fato', 'Canal', 'Sem dados');
  });

  it('placeholder interno de "sem dados nenhum" nunca aplica filtro', () => {
    const setCrossFilter = vi.fn();
    const { result } = renderHook(() =>
      useCrossFilter({
        visual: makeVisual(),
        queryResult: {},
        setCrossFilter,
        handleDrillPointClick: () => false,
        onDrillPopoverRequest: vi.fn(),
      })
    );

    act(() => result.current.onChartClick({ name: NO_DATA_PLACEHOLDER, dataIndex: 0 }));

    expect(setCrossFilter).not.toHaveBeenCalled();
  });

  it('quando o drill já tratou o clique (hierarquia), não aplica filtro cruzado normal', () => {
    const setCrossFilter = vi.fn();
    const { result } = renderHook(() =>
      useCrossFilter({
        visual: makeVisual(),
        queryResult: { categoryKeys: [['Loja A']] },
        setCrossFilter,
        handleDrillPointClick: () => true,
        onDrillPopoverRequest: vi.fn(),
      })
    );

    act(() => result.current.onChartClick({ name: 'Loja A', dataIndex: 0 }));

    expect(setCrossFilter).not.toHaveBeenCalled();
  });
});
