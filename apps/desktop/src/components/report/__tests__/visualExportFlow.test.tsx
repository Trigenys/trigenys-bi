// @vitest-environment jsdom
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';

vi.mock('echarts-for-react', () => ({ default: () => <div data-testid="echarts" /> }));

// v0.13 Rodada 2, Frente D: mock da bridge para os fluxos de exportação —
// as consultas (`queryVisualNative`/`queryTableNative`) usam o mesmo stub
// do `visualSortUi.test.tsx` (sobre `globalDataEngine`); os comandos de
// exportação em si (diálogo nativo + gravação) são espiões próprios, já
// que o jsdom não tem um Tauri real para responder. `vi.hoisted` evita o
// erro de "accessed before initialization" do `vi.mock` (hoisted ao topo).
const { exportVisualCsv, exportVisualXlsx, saveBinaryFile, pickSaveVisualDataDialog, pickSaveVisualPngDialog } = vi.hoisted(() => ({
  exportVisualCsv: vi.fn().mockResolvedValue(2),
  exportVisualXlsx: vi.fn().mockResolvedValue(2),
  saveBinaryFile: vi.fn().mockResolvedValue('/tmp/out.png'),
  pickSaveVisualDataDialog: vi.fn().mockResolvedValue('/tmp/out.csv'),
  pickSaveVisualPngDialog: vi.fn().mockResolvedValue('/tmp/out.png'),
}));

vi.mock('../../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../../bridge/tauriBridge');
  const { nativeBridgeOverrides } = await import('../drill/__tests__/nativeBridgeStub');
  const { globalDataEngine: engine } = await import('../../../lib/model/__tests__/testModelAccess');
  return {
    ...actual,
    ...nativeBridgeOverrides(engine),
    exportVisualCsv,
    exportVisualXlsx,
    saveBinaryFile,
    pickSaveVisualDataDialog,
    pickSaveVisualPngDialog,
  };
});

import { useBiStore } from '../../../store/useBiStore';
import { globalDataEngine } from '../../../lib/model/__tests__/testModelAccess';
import { VisualCard } from '../VisualCard';
import { Table, Visual } from '../../../types/bi';

const table: Table = {
  id: 'tv',
  name: 'Vendas',
  originalName: 'Vendas',
  columns: [
    { id: 'c1', name: 'Produto', originalName: 'Produto', dataType: 'text' },
    { id: 'c2', name: 'Valor', originalName: 'Valor', dataType: 'number' },
  ],
  rows: [
    { Produto: 'Caneta', Valor: 10 },
    { Produto: 'Abacaxi', Valor: 300 },
  ],
} as Table;

function seed(visual: Visual) {
  const st = useBiStore.getState();
  st.newProject('Export flow');
  st.setTables([table]);
  globalDataEngine.setSchema([table], [], []);
  const pageId = useBiStore.getState().activePageId;
  useBiStore.setState(s => ({
    pages: s.pages.map(p => (p.id === pageId ? { ...p, visuals: [visual] } : p)),
    filters: [],
  }));
}

const baseVisual = (over: Partial<Visual>): Visual => ({
  id: 'v1',
  type: 'column',
  title: 'Vendas por Produto',
  x: 0,
  y: 0,
  w: 400,
  h: 300,
  dataConfig: { tableId: 'tv', xAxisField: 'Produto', yAxisFields: ['Valor'], aggregation: 'SUM' },
  formatConfig: { showTitle: true },
  ...over,
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

describe('VisualCard — exportar dados do visual (v0.13 Rodada 2, Frente D)', () => {
  it('Exportar CSV: abre o diálogo nativo e grava as colunas/linhas agregadas que o visual mostra', async () => {
    const visual = baseVisual({});
    seed(visual);
    render(<VisualCard visual={visual} isSelected={false} onSelect={() => {}} />);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Exportar CSV/ }));

    await Promise.resolve();
    await Promise.resolve();

    expect(pickSaveVisualDataDialog).toHaveBeenCalledWith('Vendas_por_Produto.csv', 'csv');
    expect(exportVisualCsv).toHaveBeenCalledTimes(1);
    const [columns, rows, path] = exportVisualCsv.mock.calls[0];
    expect(path).toBe('/tmp/out.csv');
    expect(columns.map((c: any) => c.name)).toEqual(['Produto', 'Valor']);
    expect(rows).toEqual(
      expect.arrayContaining([
        ['Abacaxi', 300],
        ['Caneta', 10],
      ])
    );
  });

  it('Exportar Excel: usa o mesmo caminho de dados, mas chama exportVisualXlsx', async () => {
    const visual = baseVisual({});
    seed(visual);
    render(<VisualCard visual={visual} isSelected={false} onSelect={() => {}} />);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Exportar Excel/ }));
    await Promise.resolve();
    await Promise.resolve();

    expect(pickSaveVisualDataDialog).toHaveBeenCalledWith('Vendas_por_Produto.xlsx', 'xlsx');
    expect(exportVisualXlsx).toHaveBeenCalledTimes(1);
  });

  it('cancelar o diálogo não chama o comando de gravação', async () => {
    pickSaveVisualDataDialog.mockResolvedValueOnce(null);
    const visual = baseVisual({});
    seed(visual);
    render(<VisualCard visual={visual} isSelected={false} onSelect={() => {}} />);

    fireEvent.click(screen.getByRole('button', { name: 'Mais opções' }));
    fireEvent.click(screen.getByRole('menuitem', { name: /Exportar CSV/ }));
    await Promise.resolve();
    await Promise.resolve();

    expect(exportVisualCsv).not.toHaveBeenCalled();
  });
});
