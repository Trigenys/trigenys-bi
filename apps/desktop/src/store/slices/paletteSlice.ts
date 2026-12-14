/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

import { StateCreator } from 'zustand';
import { BiState, PaletteSlice } from '../types';

const RECENTS_KEY = 'vetrobi.commandPalette.recentIds';
const RECENTS_MAX = 8;

function loadRecents(): string[] {
  if (typeof localStorage === 'undefined') return [];
  try {
    const raw = localStorage.getItem(RECENTS_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed.filter(x => typeof x === 'string') : [];
  } catch {
    return [];
  }
}

function saveRecents(ids: string[]): void {
  if (typeof localStorage === 'undefined') return;
  try {
    localStorage.setItem(RECENTS_KEY, JSON.stringify(ids.slice(0, RECENTS_MAX)));
  } catch {
    // localStorage indisponível/cheio — item recente é só conveniência.
  }
}

/**
 * v0.13 Rodada 2 (Frente E): estado da Paleta de Comandos (Ctrl+K /
 * Ctrl+Shift+P) e dos "pedidos de navegação" que ela dispara para views
 * com estado local (DataView, PowerQueryView, ReportView) — o padrão já
 * usado por `pendingExternalOpenPath` em `projectSlice.ts`: a paleta seta o
 * pedido, a view consome num `useEffect` e limpa o campo.
 */
export const createPaletteSlice: StateCreator<BiState, [], [], PaletteSlice> = (set, get) => ({
  commandPaletteOpen: false,
  setCommandPaletteOpen: (open) => set({ commandPaletteOpen: open }),

  recentCommandIds: loadRecents(),
  addRecentCommandId: (id) => {
    const existing = get().recentCommandIds.filter(x => x !== id);
    const next = [id, ...existing].slice(0, RECENTS_MAX);
    saveRecents(next);
    set({ recentCommandIds: next });
  },

  pendingDataViewTableId: null,
  setPendingDataViewTableId: (id) => set({ pendingDataViewTableId: id }),

  pendingQueryEditorTableId: null,
  setPendingQueryEditorTableId: (id) => set({ pendingQueryEditorTableId: id }),

  pendingScrollToVisualId: null,
  setPendingScrollToVisualId: (id) => set({ pendingScrollToVisualId: id }),
});
