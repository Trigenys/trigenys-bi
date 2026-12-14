// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';

// A tela de relatório usa ECharts (precisa de canvas real) e ResizeObserver —
// não é o que este teste cobre (a barra de alterações pendentes), então mocka os dois.
vi.mock('echarts-for-react', () => ({ default: () => <div data-testid="echarts" /> }));
(global as any).ResizeObserver =
  (global as any).ResizeObserver ||
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  };

// v0.12 Rodada 2 (passo final): etlApply agora exige o Tauri de verdade
// (saiu o motor ETL de fallback do navegador) — mocka igual aos demais
// testes de store (`applyAllDirtyQueries.test.ts`), simulando o filtro
// `Categoria == 'A'` que o teste aplica.
vi.mock('../../../services/etl/etlClient', async importOriginal => {
  const actual = await importOriginal<typeof import('../../../services/etl/etlClient')>();
  return {
    ...actual,
    etlApply: async () => ({
      tableName: 'Vendas',
      columns: [{ name: 'Categoria', originalName: 'Categoria', dataType: 'text' }],
      rows: [{ Categoria: 'A' }],
      totalRows: 1,
      truncated: false,
    }),
  };
});

import { useBiStore } from '../../../store/useBiStore';
import { ReportView } from '../ReportView';
import { Table } from '../../../types/bi';

const table: Table = {
  id: 't1',
  name: 'Vendas',
  originalName: 'Vendas',
  columns: [{ id: 'c1', name: 'Categoria', originalName: 'Categoria', dataType: 'text' }],
  rows: [{ Categoria: 'A' }],
} as Table;

function seed() {
  const st = useBiStore.getState();
  st.newProject('Pending Bar Test');
  st.setTables([table]);
  useBiStore.setState({ appliedSteps: {}, appliedQuerySnapshot: {} });
}

describe('<ReportView /> pending Power Query changes bar', () => {
  beforeEach(() => {
    seed();
  });

  it('is hidden when there are no dirty queries', () => {
    render(<ReportView />);
    expect(screen.queryByTestId('pending-query-changes-bar')).toBeNull();
  });

  it('shows "Há alterações pendentes…" with an Apply button once a query is dirty', () => {
    useBiStore.getState().addQueryStep('t1', { id: 's1', name: 'Filtrado', op: 'filterRows', condition: { column: 'Categoria', op: 'eq', value: 'A' } });
    render(<ReportView />);
    expect(screen.getByTestId('pending-query-changes-bar')).toBeTruthy();
    expect(screen.getByText(/Há alterações pendentes nas suas consultas/)).toBeTruthy();
    expect(screen.getByTestId('apply-pending-changes-btn')).toBeTruthy();
  });

  it('clicking "Aplicar alterações" applies the dirty query and the bar disappears', async () => {
    useBiStore.getState().addQueryStep('t1', { id: 's1', name: 'Filtrado', op: 'filterRows', condition: { column: 'Categoria', op: 'eq', value: 'A' } });
    render(<ReportView />);
    fireEvent.click(screen.getByTestId('apply-pending-changes-btn'));
    await waitFor(() => expect(screen.queryByTestId('pending-query-changes-bar')).toBeNull());
    expect(useBiStore.getState().isQueryDirty('t1')).toBe(false);
  });

  it('shows a visible error and keeps the bar when applying fails (never swallows the error)', async () => {
    useBiStore.getState().addQueryStep('t1', { id: 's1', name: 'Filtrado', op: 'filterRows', condition: { column: 'Categoria', op: 'eq', value: 'A' } });
    // Simula applyAllDirtyQueries resolvendo com um erro (etl_apply falhou numa
    // etapa): o handler do ReportView não pode mais engolir esse retorno.
    const spy = vi
      .spyOn(useBiStore.getState(), 'applyAllDirtyQueries')
      .mockResolvedValue({ applied: [], errors: { tableId: 't1', name: 'Vendas', stepIndex: 0, message: 'Coluna inválida' } });
    render(<ReportView />);
    fireEvent.click(screen.getByTestId('apply-pending-changes-btn'));
    await waitFor(() => expect(screen.getByTestId('apply-pending-changes-error')).toBeTruthy());
    expect(screen.getByTestId('apply-pending-changes-error').textContent).toMatch(/Vendas.*Coluna inválida/s);
    // O aviso continua visível: a consulta ainda está suja.
    expect(screen.getByTestId('pending-query-changes-bar')).toBeTruthy();
    spy.mockRestore();
  });
});
