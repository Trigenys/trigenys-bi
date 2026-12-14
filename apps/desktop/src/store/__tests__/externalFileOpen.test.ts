// v0.13 Frente C: abrir arquivo externo (duplo clique / 2a instância) —
// `hasUnsavedChanges` precisa refletir corretamente o que foi salvo por
// último, e `pendingExternalOpenPath` precisa ser o único estado que
// dispara o modal de import em `App.tsx` (ver src/App.tsx).
import { describe, it, expect, beforeEach, vi } from 'vitest';

vi.mock('../../lib/storage', async importOriginal => {
  const actual = await importOriginal<typeof import('../../lib/storage')>();
  return {
    ...actual,
    saveProjectToStorage: vi.fn(async () => ({ success: true, timestamp: '00:00:00' })),
  };
});

const { useBiStore } = await import('../useBiStore');

describe('v0.13 Frente C: abertura de arquivo externo', () => {
  beforeEach(() => {
    useBiStore.setState({ dataVersion: 0, lastSavedDataVersion: 0, pendingExternalOpenPath: null } as any);
  });

  it('não tem alterações não salvas logo após montar (baseline 0/0)', () => {
    expect(useBiStore.getState().hasUnsavedChanges()).toBe(false);
  });

  it('marca como não salvo depois de uma edição que bump dataVersion', () => {
    useBiStore.setState(s => ({ dataVersion: s.dataVersion + 1 }));
    expect(useBiStore.getState().hasUnsavedChanges()).toBe(true);
  });

  it('volta a "sem alterações" depois de saveProject()', async () => {
    useBiStore.setState(s => ({ dataVersion: s.dataVersion + 1 }));
    expect(useBiStore.getState().hasUnsavedChanges()).toBe(true);

    await useBiStore.getState().saveProject();

    expect(useBiStore.getState().hasUnsavedChanges()).toBe(false);
  });

  it('setPendingExternalOpenPath dirige o estado que App.tsx usa para abrir o modal', () => {
    expect(useBiStore.getState().pendingExternalOpenPath).toBeNull();
    useBiStore.getState().setPendingExternalOpenPath('/tmp/Projeto.pbip');
    expect(useBiStore.getState().pendingExternalOpenPath).toBe('/tmp/Projeto.pbip');
    useBiStore.getState().setPendingExternalOpenPath(null);
    expect(useBiStore.getState().pendingExternalOpenPath).toBeNull();
  });

  it('carregar um projeto (loadStateFromProject) marca a baseline como salva', () => {
    useBiStore.setState(s => ({ dataVersion: s.dataVersion + 5 }));
    expect(useBiStore.getState().hasUnsavedChanges()).toBe(true);

    useBiStore.getState().loadStateFromProject(useBiStore.getState().getProjectState());

    expect(useBiStore.getState().hasUnsavedChanges()).toBe(false);
  });
});
