import { StateCreator } from 'zustand';
import { Page } from '../../types/bi';
import { BiState, HistorySlice } from '../types';

/** Histórico de desfazer/refazer do canvas (páginas/visuais) — v0.9. */
const MAX_CANVAS_HISTORY = 50;

function clonePagesSnapshot(pages: Page[]): Page[] {
  return pages.map(p => ({
    ...p,
    canvasSize: p.canvasSize ? { ...p.canvasSize } : undefined,
    visuals: p.visuals.map(v => ({
      ...v,
      dataConfig: {
        ...v.dataConfig,
        yAxisFields: v.dataConfig.yAxisFields ? [...v.dataConfig.yAxisFields] : undefined,
        tooltipFields: v.dataConfig.tooltipFields ? [...v.dataConfig.tooltipFields] : undefined,
        drillFields: v.dataConfig.drillFields ? [...v.dataConfig.drillFields] : undefined,
        visualCalculations: v.dataConfig.visualCalculations
          ? v.dataConfig.visualCalculations.map(c => ({ ...c }))
          : undefined,
        slicerConfig: v.dataConfig.slicerConfig
          ? {
              ...v.dataConfig.slicerConfig,
              selectedValues: v.dataConfig.slicerConfig.selectedValues
                ? [...v.dataConfig.slicerConfig.selectedValues]
                : undefined,
              dateRange: v.dataConfig.slicerConfig.dateRange
                ? { ...v.dataConfig.slicerConfig.dateRange }
                : undefined,
            }
          : undefined,
      },
      formatConfig: {
        ...v.formatConfig,
        colorPalette: v.formatConfig.colorPalette ? [...v.formatConfig.colorPalette] : undefined,
        conditionalFormatting: v.formatConfig.conditionalFormatting
          ? {
              ...v.formatConfig.conditionalFormatting,
              rules: v.formatConfig.conditionalFormatting.rules.map(r => ({ ...r })),
            }
          : undefined,
      },
      visualCalculations: v.visualCalculations ? v.visualCalculations.map(c => ({ ...c })) : undefined,
    })),
  }));
}

/** Usado pelo reportSlice (páginas/visuais/filtros/indicadores): empilha um snapshot
 *  das páginas atuais no histórico de undo antes de aplicar `nextPages`, com `extra`
 *  indo no mesmo `set()` (uma única entrada de histórico por operação). */
export function pushPagesHistory(
  set: Parameters<StateCreator<BiState, [], []>>[0],
  get: Parameters<StateCreator<BiState, [], []>>[1],
  nextPages: Page[],
  extra: Partial<BiState> = {}
) {
  const past = [...get().historyPast, clonePagesSnapshot(get().pages)].slice(-MAX_CANVAS_HISTORY);
  set({
    pages: nextPages,
    historyPast: past,
    historyFuture: [],
    canUndo: past.length > 0,
    canRedo: false,
    ...extra,
  });
}

export const createHistorySlice: StateCreator<BiState, [], [], HistorySlice> = (set, get) => ({
  historyPast: [],
  historyFuture: [],
  canUndo: false,
  canRedo: false,

  undo: () => {
    const { historyPast, historyFuture, pages, activePageId } = get();
    if (historyPast.length === 0) return;
    const previous = clonePagesSnapshot(historyPast[historyPast.length - 1]);
    const nextPast = historyPast.slice(0, -1);
    const nextFuture = [clonePagesSnapshot(pages), ...historyFuture].slice(0, MAX_CANVAS_HISTORY);
    const nextActivePage = previous.find(p => p.id === activePageId) || previous[0];
    set({
      pages: previous,
      activePageId: nextActivePage ? nextActivePage.id : activePageId,
      selectedVisualId: null,
      selectedVisualIds: [],
      historyPast: nextPast,
      historyFuture: nextFuture,
      canUndo: nextPast.length > 0,
      canRedo: nextFuture.length > 0,
    });
  },

  redo: () => {
    const { historyPast, historyFuture, pages, activePageId } = get();
    if (historyFuture.length === 0) return;
    const next = clonePagesSnapshot(historyFuture[0]);
    const nextFuture = historyFuture.slice(1);
    const nextPast = [...historyPast, clonePagesSnapshot(pages)].slice(-MAX_CANVAS_HISTORY);
    const nextActivePage = next.find(p => p.id === activePageId) || next[0];
    set({
      pages: next,
      activePageId: nextActivePage ? nextActivePage.id : activePageId,
      selectedVisualId: null,
      selectedVisualIds: [],
      historyPast: nextPast,
      historyFuture: nextFuture,
      canUndo: nextPast.length > 0,
      canRedo: nextFuture.length > 0,
    });
  },
});
