// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/react';

import { useBiStore } from '../../../store/useBiStore';
import { PowerQueryView } from '../PowerQueryView';
import { Table } from '../../../types/bi';

// Power Query parity: com muitas colunas, a grade tem de rolar
// horizontalmente (como no Power BI Desktop), nunca espremer/cortar colunas.
// Ver docs/V012.md — Frente C e o bug relatado por Luis no 0.12.0-teste.1.
const manyColumns = Array.from({ length: 12 }, (_, i) => ({
  id: `c${i}`,
  name: `Coluna${i}`,
  originalName: `Coluna${i}`,
  dataType: 'text' as const,
}));

const wideTable: Table = {
  id: 't_wide',
  name: 'Lancamentos',
  originalName: 'Lancamentos',
  columns: manyColumns,
  rows: [Object.fromEntries(manyColumns.map(c => [c.name, `valor-${c.name}`]))],
} as Table;

function seed() {
  const st = useBiStore.getState();
  st.newProject('Grid Overflow Test');
  st.setTables([wideTable]);
  useBiStore.setState({ appliedSteps: {}, appliedQuerySnapshot: {}, selectedStepByTable: {} });
}

describe('<PowerQueryView /> grid horizontal overflow with many columns', () => {
  beforeEach(() => {
    seed();
  });

  it('wraps the grid in a horizontally scrollable area, independent of the fixed side panes', () => {
    render(<PowerQueryView />);
    const table = screen.getByRole('table');
    const scrollArea = table.parentElement!;
    expect(scrollArea.className).toMatch(/overflow-auto/);
    // A tabela nunca pode ser forçada a caber no container: min-w-full seria
    // só um piso, mas sem w-max (ou equivalente) o table-layout automático
    // comprime as colunas abaixo do conteúdo em vez de rolar.
    expect(table.className).toMatch(/w-max/);
  });

  it('gives every column header and cell a minimum width (~120px, Power Query parity)', () => {
    render(<PowerQueryView />);
    const headers = screen.getAllByTestId(/^col-header-Coluna/);
    expect(headers.length).toBe(manyColumns.length);
    headers.forEach(th => {
      expect(th.className).toMatch(/min-w-\[120px\]/);
    });
  });

  it('keeps the Consultas and Steps side panes fixed (not part of the scrollable grid)', () => {
    render(<PowerQueryView />);
    const consultasPane = screen.getByTestId('consultas-pane');
    expect(consultasPane.className).toMatch(/shrink-0/);
    expect(consultasPane.className).not.toMatch(/overflow-auto/);
  });
});
