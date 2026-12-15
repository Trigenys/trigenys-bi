// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { render, screen, cleanup } from '@testing-library/react';

import { useBiStore } from '../../../store/useBiStore';
import { DataView } from '../DataView';
import { Table } from '../../../types/bi';

// Mesmo problema do Power Query (docs/V012.md — Frente C): a grade da Visão
// de Dados também não pode espremer colunas quando há muitas.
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

afterEach(() => {cleanup();useBiStore.setState({activeRole:null});});
function seed() {
  const st = useBiStore.getState();
  st.newProject('DataView Overflow Test');
  st.setTables([wideTable]);
}

describe('<DataView /> grid horizontal overflow with many columns', () => {
  beforeEach(() => {
    seed();
  });

  it('wraps the grid in a horizontally scrollable area that is not shrunk to fit', () => {
    render(<DataView />);
    const table = screen.getByRole('table');
    const scrollArea = table.parentElement!;
    expect(scrollArea.className).toMatch(/overflow-auto/);
    expect(table.className).toMatch(/w-max/);
  });

  it('gives every column a minimum width so content/header never gets squeezed', () => {
    render(<DataView />);
    const headerRow = screen.getByRole('table').querySelectorAll('thead th');
    // primeira coluna é o índice de linha ("#"); as demais são as colunas da tabela
    const dataHeaders = Array.from(headerRow).slice(1);
    expect(dataHeaders.length).toBe(manyColumns.length);
    dataHeaders.forEach(th => {
      expect((th as HTMLElement).className).toMatch(/min-w-\[140px\]/);
    });
  });
});

 describe('raw DataView role guard',()=>{it('does not render cached table rows while viewing as a role',()=>{seed();useBiStore.setState({activeRole:'test-role'});render(<DataView/>);expect(screen.getByRole('status')).toBeTruthy();expect(screen.queryByRole('table')).toBeNull();});});
