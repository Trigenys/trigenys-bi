// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, cleanup, within } from '@testing-library/react';

import { useBiStore } from '../../../../store/useBiStore';
import { globalDataEngine } from '../../../../lib/model/__tests__/testModelAccess';
import { VisualCard } from '../../VisualCard';
import { Table, Visual } from '../../../../types/bi';

/**
 * v0.12 blank-protocol: ponta a ponta (VisualCard -> SlicerBody) para o caso
 * central desta frente — uma categoria REAL chamada "Sem dados" (mesmo
 * texto do sentinela do motor) e uma linha literalmente BLANK (o membro em
 * branco) na mesma coluna. Antes do protocolo tipado, as duas colidiam no
 * mesmo rótulo e eram indistinguíveis; com `categoryKeys` (`null` só para o
 * membro em branco), o segmentador mostra as DUAS como itens distintos e
 * filtra cada um corretamente (a string real vs. `null`).
 */
vi.mock('../../../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../../../bridge/tauriBridge');
  const { nativeBridgeOverrides } = await import('../../drill/__tests__/nativeBridgeStub');
  const { globalDataEngine: engine } = await import('../../../../lib/model/__tests__/testModelAccess');
  return { ...actual, ...nativeBridgeOverrides(engine) };
});

const table: Table = {
  id: 'tv',
  name: 'Vendas',
  originalName: 'Vendas',
  columns: [
    { id: 'c1', name: 'Canal', originalName: 'Canal', dataType: 'text' },
    { id: 'c2', name: 'Valor', originalName: 'Valor', dataType: 'number' },
  ],
  rows: [
    { Canal: 'Online', Valor: 10 },
    // Categoria REAL cujo texto é o sentinela do motor.
    { Canal: 'Sem dados', Valor: 20 },
    // Linha literalmente em branco (o membro em branco de verdade).
    { Canal: null, Valor: 500 },
  ],
} as Table;

function seed(visual: Visual) {
  const st = useBiStore.getState();
  st.newProject('Slicer blank-protocol');
  st.setTables([table]);
  globalDataEngine.setSchema([table], [], []);
  const pageId = useBiStore.getState().activePageId;
  useBiStore.setState(s => ({
    pages: [{ ...s.pages[0], id: pageId, visuals: [visual] }],
    filters: [],
  }));
}

const LiveCard: React.FC<{ id: string }> = ({ id }) => {
  const v = useBiStore(s => s.pages.flatMap(p => p.visuals).find(x => x.id === id))!;
  return <VisualCard visual={v} isSelected={false} onSelect={() => {}} />;
};

const getVisual = (id: string) => useBiStore.getState().pages.flatMap(p => p.visuals).find(v => v.id === id)!;

afterEach(() => cleanup());

describe('SlicerBody: categoria real "Sem dados" distinta do membro em branco', () => {
  const baseVisual: Visual = {
    id: 'v1',
    type: 'slicer',
    title: 'Segmentador',
    x: 0,
    y: 0,
    w: 260,
    h: 150,
    dataConfig: { tableId: 'tv', xAxisField: 'Canal', slicerConfig: { mode: 'list' } },
    formatConfig: { showTitle: true },
  };

  it('lista mostra "Sem dados" (real) e "(Em branco)" como DOIS itens', () => {
    seed(baseVisual);
    render(<LiveCard id="v1" />);
    const items = screen.getAllByRole('listitem').map(li => li.textContent);
    expect(items.sort()).toEqual(['(Em branco)', 'Online', 'Sem dados'].sort());
  });

  it('selecionar "Sem dados" (real) filtra pela string, nunca por null', () => {
    seed(baseVisual);
    render(<LiveCard id="v1" />);
    fireEvent.click(screen.getByRole('checkbox', { name: 'Sem dados' }));
    expect(getVisual('v1').dataConfig.slicerConfig?.selectedValues).toEqual(['Sem dados']);
    const filter = useBiStore.getState().filters.find(f => f.visualId === 'v1')!;
    expect(filter.value).toBe('Sem dados');
  });

  it('selecionar "(Em branco)" guarda o token interno (nunca a string "Sem dados"); o limite com o Rust o troca por null', async () => {
    seed(baseVisual);
    render(<LiveCard id="v1" />);
    fireEvent.click(screen.getByRole('checkbox', { name: '(Em branco)' }));
    const filter = useBiStore.getState().filters.find(f => f.visualId === 'v1')!;
    expect(filter.value).not.toBe('Sem dados');
    const { normalizeNativeFilterValues } = await import('../../blankMember');
    expect(normalizeNativeFilterValues([filter.value])).toEqual([null]);
  });

  it('modo dropdown: as duas opções aparecem com rótulos distintos', () => {
    seed({ ...baseVisual, dataConfig: { ...baseVisual.dataConfig, slicerConfig: { mode: 'dropdown' } } });
    render(<LiveCard id="v1" />);
    const options = within(screen.getByRole('combobox')).getAllByRole('option').map(o => o.textContent);
    expect(options.sort()).toEqual(['(Em branco)', '(Todos os Registros)', 'Online', 'Sem dados'].sort());
  });
});
