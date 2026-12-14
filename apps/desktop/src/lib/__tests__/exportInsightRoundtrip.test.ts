import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { ProjectState } from '../storage';
import { createMockDataset } from './fixtures/mockDataset';

// Bug #1 (v0.12-D): o `<a download>` com Blob/URL falha em silêncio dentro
// do webview do Tauri. A correção usa o diálogo nativo de "Salvar como"
// (plugin-dialog) + o comando Rust `save_text_file`. Este teste simula o
// runtime Tauri e verifica que:
// 1. O diálogo é chamado e o caminho escolhido é usado para gravar;
// 2. O conteúdo gravado é um round-trip sem perdas de tabelas, tipos,
//    medidas, relacionamentos, consultas do Power Query e páginas;
// 3. Uma falha do comando Rust propaga (nunca silenciosa).

const mockPickSaveInsightDialog = vi.fn();
const mockSaveTextFile = vi.fn();
let tauriRuntime = true;

vi.mock('../../bridge/tauriBridge', () => ({
  isTauriRuntime: () => tauriRuntime,
  pickSaveInsightDialog: (...args: any[]) => mockPickSaveInsightDialog(...args),
  saveTextFile: (...args: any[]) => mockSaveTextFile(...args),
}));

describe('exportProjectToFile — round-trip .insight (bug #1)', () => {
  beforeEach(() => {
    tauriRuntime = true;
    mockPickSaveInsightDialog.mockReset();
    mockSaveTextFile.mockReset();
  });

  function buildState(): ProjectState {
    const { tables, relationships, measures } = createMockDataset();
    return {
      version: '1',
      projectName: 'Projeto Teste',
      tables,
      relationships,
      measures,
      pages: [
        {
          id: 'page1',
          name: 'Página 1',
          visuals: [],
          canvasSize: { width: 1280, height: 720 },
        } as any,
      ],
      activePageId: 'page1',
      filters: [],
      bookmarks: [],
      dashboardTiles: [],
      goals: [],
      rlsRoles: [],
      whatIfParameters: [],
      theme: 'light',
      appliedSteps: {
        d_Produtos: {
          source: { kind: 'inline' },
          steps: [{ id: 'step1', type: 'renameColumn' } as any],
        } as any,
      },
      updatedAt: new Date().toISOString(),
    };
  }

  it('abre o diálogo nativo e grava via save_text_file, preservando tudo', async () => {
    const { exportProjectToFile } = await import('../storage');
    const state = buildState();
    mockPickSaveInsightDialog.mockResolvedValue('/tmp/Projeto_Teste.insight');
    mockSaveTextFile.mockResolvedValue('/tmp/Projeto_Teste.insight');

    const result = await exportProjectToFile(state, 'Projeto_Teste.insight');

    expect(result.saved).toBe(true);
    expect(result.path).toBe('/tmp/Projeto_Teste.insight');
    expect(mockPickSaveInsightDialog).toHaveBeenCalledWith('Projeto_Teste.insight');
    expect(mockSaveTextFile).toHaveBeenCalledTimes(1);

    const [writtenPath, writtenContent] = mockSaveTextFile.mock.calls[0];
    expect(writtenPath).toBe('/tmp/Projeto_Teste.insight');

    const roundTripped = JSON.parse(writtenContent);
    expect(roundTripped.tables.map((t: any) => t.name).sort()).toEqual(
      state.tables.map(t => t.name).sort()
    );
    for (const table of state.tables) {
      const rt = roundTripped.tables.find((t: any) => t.id === table.id);
      expect(rt.columns.map((c: any) => c.dataType)).toEqual(table.columns.map(c => c.dataType));
    }
    expect(roundTripped.relationships).toEqual(state.relationships);
    expect(roundTripped.measures.map((m: any) => ({ id: m.id, name: m.name, formula: m.formula }))).toEqual(
      state.measures.map(m => ({ id: m.id, name: m.name, formula: m.formula }))
    );
    expect(roundTripped.pages.map((p: any) => p.id)).toEqual(state.pages.map(p => p.id));
    expect(roundTripped.appliedSteps.d_Produtos.steps).toHaveLength(1);
  });

  it('não grava nada se o usuário cancelar o diálogo', async () => {
    const { exportProjectToFile } = await import('../storage');
    mockPickSaveInsightDialog.mockResolvedValue(null);

    const result = await exportProjectToFile(buildState(), 'x.insight');

    expect(result.saved).toBe(false);
    expect(mockSaveTextFile).not.toHaveBeenCalled();
  });

  it('propaga o erro do comando Rust (nunca falha em silêncio)', async () => {
    const { exportProjectToFile } = await import('../storage');
    mockPickSaveInsightDialog.mockResolvedValue('/root/sem-permissao.insight');
    mockSaveTextFile.mockRejectedValue(new Error('Permissão negada'));

    await expect(exportProjectToFile(buildState(), 'x.insight')).rejects.toThrow('Permissão negada');
  });
});
