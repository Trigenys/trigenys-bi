import { StateCreator } from 'zustand';
import {
  Page,
  Visual,
  VisualType,
  VisualDataConfig,
  Filter,
  Bookmark,
  DashboardTile,
  Goal,
  ActiveDrillthrough,
  CanvasSizeConfig,
} from '../../types/bi';
import {
  buildSlicerFilterValue,
  findSyncSiblings,
  pageInSyncScope,
  resolveSlicerField,
  slicerFilterId,
} from '../../components/report/slicer/slicerFilter';
import { captureBookmark, applyBookmark as applyBookmarkPure } from '../../components/report/bookmarks/capture';
import {
  createBookmarkEntry,
  renameBookmarkEntry,
  deleteBookmarkEntry,
  duplicateBookmarkEntry,
  reorderBookmarkEntry,
  setBookmarkGroup,
  ungroupBookmarkEntries,
  updateBookmarkSettings as updateBookmarkSettingsPure,
} from '../bookmarks';
import { getEffectiveCanvasSize } from '../../lib/canvasPresets';
import { initialGoals, initialPages } from '../helpers/sampleVisuals';
import { defaultPageId } from '../helpers/constants';
import { pushPagesHistory as pushPagesHistoryImpl } from './historySlice';
import { BiState, ReportSlice } from '../types';

export const createReportSlice: StateCreator<BiState, [], [], ReportSlice> = (set, get) => {
  const pushPagesHistory = (nextPages: Page[], extra: Partial<BiState> = {}) =>
    pushPagesHistoryImpl(set, get, nextPages, extra);

  return {
  pages: initialPages,
  activePageId: defaultPageId,
  selectedVisualId: null,
  selectedVisualIds: [],
  visualClipboard: null,
  canvasZoom: 100,
  isPresentationMode: false,
  layoutMode: 'desktop',
  setActivePageId: (id) => set({ activePageId: id, selectedVisualId: null, selectedVisualIds: [] }),

  addPage: (name) => {
    const newPageId = 'page_' + Math.random().toString(36).substr(2, 6);
    const newPage: Page = {
      id: newPageId,
      name: name || `Página ${get().pages.length + 1}`,
      order: get().pages.length + 1,
      visuals: [],
    };
    pushPagesHistory([...get().pages, newPage], {
      activePageId: newPageId,
      selectedVisualId: null,
      selectedVisualIds: [],
    });
  },

  renamePage: (id, newName) => {
    pushPagesHistory(get().pages.map(p => (p.id === id ? { ...p, name: newName } : p)));
  },

  duplicatePage: (id) => {
    const pageToDup = get().pages.find(p => p.id === id);
    if (!pageToDup) return;
    const newId = 'page_' + Math.random().toString(36).substr(2, 6);
    const duplicated: Page = {
      ...pageToDup,
      id: newId,
      name: `${pageToDup.name} (Cópia)`,
      order: get().pages.length + 1,
      visuals: pageToDup.visuals.map(v => ({
        ...v,
        id: 'vis_' + Math.random().toString(36).substr(2, 6),
      })),
    };
    pushPagesHistory([...get().pages, duplicated], {
      activePageId: newId,
      selectedVisualId: null,
      selectedVisualIds: [],
    });
  },

  deletePage: (id) => {
    if (get().pages.length <= 1) return;
    const remaining = get().pages.filter(p => p.id !== id);
    pushPagesHistory(remaining, {
      activePageId: remaining[0].id,
      selectedVisualId: null,
      selectedVisualIds: [],
    });
  },

  setPageCanvasSize: (pageId, canvasSize, applyToAllPages = false) => {
    const sanitizedWidth = Math.max(200, Math.min(4000, Math.round(canvasSize.width)));
    const sanitizedHeight = Math.max(150, Math.min(4000, Math.round(canvasSize.height)));
    const safeConfig: CanvasSizeConfig = {
      ...canvasSize,
      width: sanitizedWidth,
      height: sanitizedHeight,
    };

    pushPagesHistory(
      get().pages.map(p => {
        if (applyToAllPages || p.id === pageId) {
          return { ...p, canvasSize: safeConfig };
        }
        return p;
      })
    );
  },

  setPageTooltipConfig: (pageId, tooltipPage) => {
    pushPagesHistory(
      get().pages.map(p => (p.id === pageId ? { ...p, tooltipPage } : p))
    );
  },

  setSelectedVisualId: (id) => set({ selectedVisualId: id, selectedVisualIds: id ? [id] : [] }),
  setSelectedVisualIds: (ids) => {
    const unique = Array.from(new Set(ids));
    set({
      selectedVisualIds: unique,
      selectedVisualId: unique[unique.length - 1] || null,
    });
  },
  toggleVisualSelection: (id) => {
    const curr = get().selectedVisualIds;
    const exists = curr.includes(id);
    const next = exists ? curr.filter(x => x !== id) : [...curr, id];
    set({
      selectedVisualIds: next,
      selectedVisualId: next[next.length - 1] || null,
    });
  },
  setCanvasZoom: (zoom) => set({ canvasZoom: Math.max(30, Math.min(200, zoom)) }),
  setIsPresentationMode: (val) => set({ isPresentationMode: val }),
  setLayoutMode: (mode) => set({ layoutMode: mode }),

  addVisual: (type, tableId) => {
    const activePage = get().pages.find(p => p.id === get().activePageId);
    if (!activePage) return;

    const targetTable = tableId || get().tables[0]?.id || 'f_Vendas';
    const tbl = get().tables.find(t => t.id === targetTable);
    const numCol = tbl?.columns.find(c => c.dataType === 'number' || c.dataType === 'currency')?.name || 'ValorTotal';
    const catCol = tbl?.columns.find(c => c.dataType === 'text')?.name || 'Categoria';

    const newVisual: Visual = {
      id: 'vis_' + Math.random().toString(36).substr(2, 6),
      type,
      title: `Novo Visual (${type})`,
      x: 40 + (activePage.visuals.length % 3) * 40,
      y: 40 + (activePage.visuals.length % 3) * 40,
      w: type === 'card' || type === 'kpi' ? 260 : 480,
      h: type === 'card' || type === 'kpi' ? 120 : 280,
      dataConfig: {
        tableId: targetTable,
        xAxisField: catCol,
        yAxisFields: [numCol],
        aggregation: 'SUM',
        drillMode: 'drill', // v0.10 Frente G: habilita a hierarquia de data automática
      },
      formatConfig: {
        showTitle: true,
        backgroundColor: '#ffffff',
        borderColor: '#e2e8f0',
        borderRadius: 8,
        showDataLabels: true,
      },
    };

    pushPagesHistory(
      get().pages.map(p =>
        p.id === get().activePageId ? { ...p, visuals: [...p.visuals, newVisual] } : p
      ),
      {
        selectedVisualId: newVisual.id,
        selectedVisualIds: [newVisual.id],
      }
    );
  },

  updateVisual: (id, partial) => {
    pushPagesHistory(
      get().pages.map(p => ({
        ...p,
        visuals: p.visuals.map(v => (v.id === id ? { ...v, ...partial } : v)),
      }))
    );
  },

  deleteVisual: (id) => {
    const nextSelected = get().selectedVisualIds.filter(x => x !== id);
    pushPagesHistory(
      get().pages.map(p => ({
        ...p,
        visuals: p.visuals.filter(v => v.id !== id),
      })),
      {
        selectedVisualId: nextSelected[nextSelected.length - 1] || null,
        selectedVisualIds: nextSelected,
      }
    );
  },

  moveVisualsDelta: (ids, dx, dy) => {
    if (!ids.length || (dx === 0 && dy === 0)) return;
    const activePageId = get().activePageId;
    const activePage = get().pages.find(p => p.id === activePageId);
    if (!activePage) return;
    const { width: canvasWidth, height: canvasHeight } = getEffectiveCanvasSize(activePage);
    const idSet = new Set(ids);
    let changed = false;

    const nextPages = get().pages.map(p => {
      if (p.id !== activePageId) return p;
      return {
        ...p,
        visuals: p.visuals.map(v => {
          if (!idSet.has(v.id)) return v;
          const nx = Math.max(0, Math.min(Math.max(0, canvasWidth - v.w), Math.round(v.x + dx)));
          const ny = Math.max(0, Math.min(Math.max(0, canvasHeight - v.h), Math.round(v.y + dy)));
          if (nx !== v.x || ny !== v.y) changed = true;
          return { ...v, x: nx, y: ny };
        }),
      };
    });

    if (changed) {
      pushPagesHistory(nextPages);
    }
  },

  deleteSelectedVisuals: () => {
    const ids = get().selectedVisualIds;
    if (!ids.length) return;
    const activePageId = get().activePageId;
    const idSet = new Set(ids);
    pushPagesHistory(
      get().pages.map(p =>
        p.id === activePageId ? { ...p, visuals: p.visuals.filter(v => !idSet.has(v.id)) } : p
      ),
      {
        selectedVisualId: null,
        selectedVisualIds: [],
      }
    );
  },

  // v0.11 (atalhos de teclado): Ctrl+C/Ctrl+V/Ctrl+D no canvas do relatório.
  copySelectedVisuals: () => {
    const ids = get().selectedVisualIds;
    if (!ids.length) return;
    const activePage = get().pages.find(p => p.id === get().activePageId);
    if (!activePage) return;
    const idSet = new Set(ids);
    const visuals = activePage.visuals.filter(v => idSet.has(v.id));
    if (!visuals.length) return;
    set({ visualClipboard: visuals.map(v => ({ ...v })) });
  },

  pasteVisuals: () => {
    const clip = get().visualClipboard;
    if (!clip || !clip.length) return;
    const activePageId = get().activePageId;
    const activePage = get().pages.find(p => p.id === activePageId);
    if (!activePage) return;
    const { width: canvasWidth, height: canvasHeight } = getEffectiveCanvasSize(activePage);
    const offset = 24;
    const newVisuals = clip.map(v => ({
      ...v,
      id: 'vis_' + Math.random().toString(36).substr(2, 6),
      x: Math.max(0, Math.min(Math.max(0, canvasWidth - v.w), Math.round(v.x + offset))),
      y: Math.max(0, Math.min(Math.max(0, canvasHeight - v.h), Math.round(v.y + offset))),
    }));

    pushPagesHistory(
      get().pages.map(p =>
        p.id === activePageId ? { ...p, visuals: [...p.visuals, ...newVisuals] } : p
      ),
      {
        selectedVisualId: newVisuals[newVisuals.length - 1].id,
        selectedVisualIds: newVisuals.map(v => v.id),
      }
    );
  },

  duplicateSelectedVisuals: () => {
    const ids = get().selectedVisualIds;
    if (!ids.length) return;
    const activePageId = get().activePageId;
    const activePage = get().pages.find(p => p.id === activePageId);
    if (!activePage) return;
    const { width: canvasWidth, height: canvasHeight } = getEffectiveCanvasSize(activePage);
    const idSet = new Set(ids);
    const selected = activePage.visuals.filter(v => idSet.has(v.id));
    if (!selected.length) return;
    const offset = 24;
    const newVisuals = selected.map(v => ({
      ...v,
      id: 'vis_' + Math.random().toString(36).substr(2, 6),
      x: Math.max(0, Math.min(Math.max(0, canvasWidth - v.w), Math.round(v.x + offset))),
      y: Math.max(0, Math.min(Math.max(0, canvasHeight - v.h), Math.round(v.y + offset))),
    }));

    pushPagesHistory(
      get().pages.map(p =>
        p.id === activePageId ? { ...p, visuals: [...p.visuals, ...newVisuals] } : p
      ),
      {
        selectedVisualId: newVisuals[newVisuals.length - 1].id,
        selectedVisualIds: newVisuals.map(v => v.id),
      }
    );
  },

  selectAllVisualsOnPage: () => {
    const activePage = get().pages.find(p => p.id === get().activePageId);
    if (!activePage) return;
    const ids = activePage.visuals.filter(v => !v.formatConfig?.hidden).map(v => v.id);
    set({
      selectedVisualIds: ids,
      selectedVisualId: ids[ids.length - 1] || null,
    });
  },

  alignSelectedVisuals: (mode) => {
    const ids = get().selectedVisualIds;
    if (ids.length < 2) return;
    const activePageId = get().activePageId;
    const activePage = get().pages.find(p => p.id === activePageId);
    if (!activePage) return;
    const idSet = new Set(ids);
    const selected = activePage.visuals.filter(v => idSet.has(v.id));
    if (selected.length < 2) return;

    const minX = Math.min(...selected.map(v => v.x));
    const maxR = Math.max(...selected.map(v => v.x + v.w));
    const midCenterX = (minX + maxR) / 2;
    const minY = Math.min(...selected.map(v => v.y));
    const maxB = Math.max(...selected.map(v => v.y + v.h));
    const midCenterY = (minY + maxB) / 2;

    const nextPos = new Map<string, { x: number; y: number }>();

    if (mode === 'distribute-h' && selected.length >= 3) {
      const sorted = [...selected].sort((a, b) => a.x - b.x);
      const totalWidth = sorted.reduce((acc, v) => acc + v.w, 0);
      const span = sorted[sorted.length - 1].x + sorted[sorted.length - 1].w - sorted[0].x;
      const gap = (span - totalWidth) / (sorted.length - 1);
      let cursor = sorted[0].x;
      for (const v of sorted) {
        nextPos.set(v.id, { x: Math.round(cursor), y: v.y });
        cursor += v.w + gap;
      }
    } else if (mode === 'distribute-v' && selected.length >= 3) {
      const sorted = [...selected].sort((a, b) => a.y - b.y);
      const totalHeight = sorted.reduce((acc, v) => acc + v.h, 0);
      const span = sorted[sorted.length - 1].y + sorted[sorted.length - 1].h - sorted[0].y;
      const gap = (span - totalHeight) / (sorted.length - 1);
      let cursor = sorted[0].y;
      for (const v of sorted) {
        nextPos.set(v.id, { x: v.x, y: Math.round(cursor) });
        cursor += v.h + gap;
      }
    } else {
      for (const v of selected) {
        let x = v.x;
        let y = v.y;
        if (mode === 'left') x = minX;
        else if (mode === 'center') x = Math.round(midCenterX - v.w / 2);
        else if (mode === 'right') x = maxR - v.w;
        else if (mode === 'top') y = minY;
        else if (mode === 'middle') y = Math.round(midCenterY - v.h / 2);
        else if (mode === 'bottom') y = maxB - v.h;
        nextPos.set(v.id, { x: Math.max(0, x), y: Math.max(0, y) });
      }
    }

    const nextPages = get().pages.map(p =>
      p.id === activePageId
        ? {
            ...p,
            visuals: p.visuals.map(v => {
              const pos = nextPos.get(v.id);
              return pos ? { ...v, x: pos.x, y: pos.y } : v;
            }),
          }
        : p
    );
    pushPagesHistory(nextPages);
  },

  filters: [],

  addFilter: (filter) => {
    set({ filters: [...get().filters.filter(f => f.id !== filter.id), filter] });
  },

  removeFilter: (id) => {
    set({ filters: get().filters.filter(f => f.id !== id) });
  },

  clearFilters: () => {
    set({ filters: [] });
  },

  setCrossFilter: (tableId, column, value) => {
    let resolvedTableId = tableId;
    let cleanColumn = column;

    // Handle table prefix if present, e.g. "d_Clientes.Segmento"
    if (column.includes('.')) {
      const [prefixT, col] = column.split('.', 2);
      const matchT = get().tables.find(
        t => t.id === prefixT || t.name === prefixT || t.id.toLowerCase() === prefixT.toLowerCase() || t.name.toLowerCase() === prefixT.toLowerCase()
      );
      if (matchT) {
        resolvedTableId = matchT.id;
        cleanColumn = col;
      }
    } else {
      const targetTable = get().tables.find(t => t.id === tableId || t.name === tableId);
      if (targetTable && !targetTable.columns.some(c => c.name.toLowerCase() === column.toLowerCase())) {
        for (const t of get().tables) {
          if (t.columns.some(c => c.name.toLowerCase() === column.toLowerCase())) {
            resolvedTableId = t.id;
            cleanColumn = t.columns.find(c => c.name.toLowerCase() === column.toLowerCase())!.name;
            break;
          }
        }
      }
    }

    const targetTable = get().tables.find(t => t.id === resolvedTableId || t.name === resolvedTableId);
    const matchedTableId = targetTable ? targetTable.id : resolvedTableId;
    const matchedTableName = targetTable ? targetTable.name : resolvedTableId;

    const existing = get().filters.find(
      f => (f.tableId === matchedTableId || f.tableId === matchedTableName) &&
           f.column === cleanColumn &&
           f.level === 'visual'
    );

    // If value is empty, null, undefined or 'TODOS', or if clicked again on same value -> toggle off
    // v0.12 (membro em branco): `value === null` é um filtro VÁLIDO (o
    // sentinela BLANK — ver `blankMember.ts`/`dax/mod.rs::blank_member_visible`),
    // nunca "sem valor"; só `undefined`/`''`/'TODOS' limpam o filtro.
    if (value === undefined || value === '' || value === 'TODOS' || (existing && existing.value === value)) {
      if (existing) {
        set({ filters: get().filters.filter(f => f.id !== existing.id) });
      }
    } else {
      const newFilter: Filter = {
        id: 'cross_' + matchedTableId + '_' + cleanColumn,
        level: 'visual',
        tableId: matchedTableId,
        column: cleanColumn,
        operator: 'equals',
        value,
      };
      set({
        filters: [
          ...get().filters.filter(
            f => f.id !== newFilter.id &&
                 !( (f.tableId === matchedTableId || f.tableId === matchedTableName) && f.column === cleanColumn && f.level === 'visual' )
          ),
          newFilter,
        ],
      });
    }
  },

  setDrillCrossFilter: (specs) => {
    if (specs.length === 0) return;
    const tables = get().tables;
    const resolveField = (field: string): { tableId: string; column: string } => {
      if (field.includes('.')) {
        const [prefixT, col] = field.split('.', 2);
        const matchT = tables.find(
          t => t.id === prefixT || t.name === prefixT || t.id.toLowerCase() === prefixT.toLowerCase() || t.name.toLowerCase() === prefixT.toLowerCase()
        );
        if (matchT) return { tableId: matchT.id, column: col };
      }
      for (const t of tables) {
        const col = t.columns.find(c => c.name.toLowerCase() === field.toLowerCase());
        if (col) return { tableId: t.id, column: col.name };
      }
      return { tableId: field, column: field };
    };
    const resolved = specs.map(s => ({ ...resolveField(s.field), datePart: s.datePart, value: s.value, label: s.label }));
    const ids = resolved.map(r => `drillcross_${r.tableId}_${r.column}_${r.datePart ?? 'v'}`);
    const current = get().filters;
    const sameActive =
      ids.length > 0 &&
      ids.every((id, i) => {
        const existing = current.find(f => f.id === id);
        return existing && existing.value === resolved[i].value;
      });
    const withoutThese = current.filter(f => !ids.includes(f.id));
    if (sameActive) {
      set({ filters: withoutThese });
      return;
    }
    const newFilters: Filter[] = resolved.map((r, i) => ({
      id: ids[i],
      level: 'visual',
      tableId: r.tableId,
      column: r.column,
      operator: 'equals',
      value: r.value,
      datePart: r.datePart,
      label: r.label,
    }));
    set({ filters: [...withoutThese, ...newFilters] });
  },

  setSlicerSelection: (visualId, selection) => {
    const state = get();
    let triggerVisual: Visual | null = null;
    for (const p of state.pages) {
      const v = p.visuals.find(x => x.id === visualId);
      if (v) {
        triggerVisual = v;
        break;
      }
    }
    if (!triggerVisual) return;

    const targets = [{ visual: triggerVisual, selectionOverride: selection }];
    const syncGroup = triggerVisual.dataConfig.slicerConfig?.syncGroup;
    const syncPages = triggerVisual.dataConfig.slicerConfig?.syncPages;
    if (syncGroup) {
      for (const sib of findSyncSiblings(state.pages, syncGroup, triggerVisual.id)) {
        if (pageInSyncScope(syncPages, sib.pageId)) {
          targets.push({ visual: sib.visual, selectionOverride: selection });
        }
      }
    }

    const updatedById = new Map<string, Visual>();
    for (const { visual, selectionOverride } of targets) {
      const nextSlicerConfig = { ...visual.dataConfig.slicerConfig, ...selectionOverride } as NonNullable<
        VisualDataConfig['slicerConfig']
      >;
      updatedById.set(visual.id, {
        ...visual,
        dataConfig: { ...visual.dataConfig, slicerConfig: nextSlicerConfig },
      });
    }

    const nextPages = state.pages.map(p => ({
      ...p,
      visuals: p.visuals.map(v => updatedById.get(v.id) || v),
    }));

    let nextFilters = state.filters;
    for (const visual of updatedById.values()) {
      const fId = slicerFilterId(visual.id);
      const { tableId, column } = resolveSlicerField(visual, state.tables);
      const resolved = buildSlicerFilterValue(visual.dataConfig.slicerConfig!);
      nextFilters = nextFilters.filter(f => f.id !== fId);
      if (resolved) {
        nextFilters = [
          ...nextFilters,
          { id: fId, level: 'visual', visualId: visual.id, tableId, column, operator: resolved.operator, value: resolved.value },
        ];
      }
    }

    pushPagesHistory(nextPages, { filters: nextFilters });
  },

  recalculateRelativeDateFilters: () => {
    const state = get();
    const today = new Date();
    let nextFilters = state.filters;
    for (const page of state.pages) {
      for (const visual of page.visuals) {
        const slicerConfig = visual.dataConfig.slicerConfig;
        if (!slicerConfig?.relative) continue;
        const fId = slicerFilterId(visual.id);
        const resolved = buildSlicerFilterValue(slicerConfig, today);
        nextFilters = nextFilters.filter(f => f.id !== fId);
        if (resolved) {
          const { tableId, column } = resolveSlicerField(visual, state.tables);
          nextFilters = [
            ...nextFilters,
            { id: fId, level: 'visual', visualId: visual.id, tableId, column, operator: resolved.operator, value: resolved.value },
          ];
        }
      }
    }
    if (nextFilters !== state.filters) set({ filters: nextFilters });
  },

  // Drill-through State & Actions
  activeDrillthrough: null,

  executeDrillthrough: (targetPageId, field, value, sourceVisualTitle) => {
    const state = get();
    const sourcePage = state.pages.find(p => p.id === state.activePageId) || state.pages[0];
    const sourceVisual = sourceVisualTitle || 'Visual';
    const filterId = `drill_filter_${Date.now()}`;

    // Identify table for this field (default to f_Vendas or first matching table)
    let tableId = 'f_Vendas';
    for (const t of state.tables) {
      if (t.columns.some(c => c.name.toLowerCase() === field.toLowerCase())) {
        tableId = t.id;
        break;
      }
    }

    const drillFilter: Filter = {
      id: filterId,
      level: 'page',
      tableId,
      column: field,
      operator: 'equals',
      value,
    };

    set({
      activePageId: targetPageId,
      selectedVisualId: null,
      filters: [...state.filters.filter(f => !f.id.startsWith('drill_filter_')), drillFilter],
      activeDrillthrough: {
        sourcePageId: sourcePage.id,
        sourcePageName: sourcePage.name,
        sourceVisualTitle: sourceVisual,
        field,
        value,
        filterId,
      },
    });
  },

  clearDrillthrough: (returnToSource = false) => {
    const state = get();
    const currentDrill = state.activeDrillthrough;
    const newFilters = currentDrill
      ? state.filters.filter(f => f.id !== currentDrill.filterId)
      : state.filters;

    const targetPageId = returnToSource && currentDrill ? currentDrill.sourcePageId : state.activePageId;

    set({
      activePageId: targetPageId,
      filters: newFilters,
      activeDrillthrough: null,
    });
  },

  // Bookmarks
  bookmarks: [
    {
      id: 'bm_padrao',
      name: 'Visão Geral Sem Filtros',
      activePageId: defaultPageId,
      filters: [],
      order: 0,
      capture: { data: true, display: true, currentPage: true },
      scope: 'all',
    },
  ],

  addBookmark: (name, opts) => {
    const state = get();
    const activePage = state.pages.find(p => p.id === state.activePageId);
    const selected = state.selectedVisualIds;
    const scope: Bookmark['scope'] = opts?.scope ?? (selected.length > 0 ? [...selected] : 'all');
    const captured = captureBookmark({
      activePageId: state.activePageId,
      filters: state.filters,
      visuals: activePage?.visuals ?? [],
      capture: opts?.capture,
      scope,
    });
    const entry = createBookmarkEntry(name, captured, state.bookmarks);
    set({ bookmarks: [...state.bookmarks, entry] });
  },

  refreshBookmark: (id) => {
    const state = get();
    const existing = state.bookmarks.find(b => b.id === id);
    if (!existing) return;
    const activePage = state.pages.find(p => p.id === state.activePageId);
    const captured = captureBookmark({
      activePageId: state.activePageId,
      filters: state.filters,
      visuals: activePage?.visuals ?? [],
      capture: existing.capture,
      scope: existing.scope,
    });
    set({ bookmarks: state.bookmarks.map(b => (b.id === id ? { ...b, ...captured } : b)) });
  },

  applyBookmark: (id) => {
    const state = get();
    const bm = state.bookmarks.find(b => b.id === id);
    if (!bm) return;
    const patch = applyBookmarkPure(bm, { pages: state.pages, filters: state.filters, activePageId: state.activePageId });
    // Single Undo entry: pages (visibility/drill/sort/slicer selections) and
    // filters/activePageId land in ONE set() call via pushPagesHistory's `extra`.
    pushPagesHistory(patch.pages ?? state.pages, {
      ...(patch.filters !== undefined ? { filters: patch.filters } : {}),
      ...(patch.activePageId !== undefined ? { activePageId: patch.activePageId } : {}),
    });
  },

  deleteBookmark: (id) => {
    set({ bookmarks: deleteBookmarkEntry(get().bookmarks, id) });
  },

  renameBookmark: (id, name) => {
    set({ bookmarks: renameBookmarkEntry(get().bookmarks, id, name) });
  },

  duplicateBookmark: (id) => {
    set({ bookmarks: duplicateBookmarkEntry(get().bookmarks, id) });
  },

  reorderBookmark: (id, overId) => {
    set({ bookmarks: reorderBookmarkEntry(get().bookmarks, id, overId) });
  },

  groupBookmarks: (ids, groupId) => {
    set({ bookmarks: setBookmarkGroup(get().bookmarks, ids, groupId) });
  },

  ungroupBookmarks: (ids) => {
    set({ bookmarks: ungroupBookmarkEntries(get().bookmarks, ids) });
  },

  updateBookmarkSettings: (id, patch) => {
    set({ bookmarks: updateBookmarkSettingsPure(get().bookmarks, id, patch) });
  },

  // Dashboard & Goals
  dashboardTiles: [
    {
      id: 'tile_1',
      visualId: 'vis_kpi_fat',
      pageId: defaultPageId,
      title: 'Faturamento Total da Empresa',
      x: 0,
      y: 0,
      w: 4,
      h: 2,
      alertThreshold: 500000,
      alertCondition: 'above',
    },
    {
      id: 'tile_2',
      visualId: 'vis_kpi_lucro',
      pageId: defaultPageId,
      title: 'Margem Bruta Geral',
      x: 4,
      y: 0,
      w: 4,
      h: 2,
    },
    {
      id: 'tile_3',
      visualId: 'vis_col_categoria',
      pageId: defaultPageId,
      title: 'Faturamento por Categoria',
      x: 0,
      y: 2,
      w: 8,
      h: 4,
    },
  ],
  goals: initialGoals,

  pinVisualToDashboard: (visualId, pageId, title) => {
    const existing = get().dashboardTiles.find(t => t.visualId === visualId);
    if (existing) return;
    const newTile: DashboardTile = {
      id: 'tile_' + Math.random().toString(36).substr(2, 6),
      visualId,
      pageId,
      title: title || 'Métrica Fixada',
      x: (get().dashboardTiles.length * 4) % 12,
      y: Math.floor(get().dashboardTiles.length / 3) * 3,
      w: 4,
      h: 3,
    };
    set({ dashboardTiles: [...get().dashboardTiles, newTile] });
  },

  removeDashboardTile: (tileId) => {
    set({ dashboardTiles: get().dashboardTiles.filter(t => t.id !== tileId) });
  },

  addGoal: (goal) => {
    set({ goals: [...get().goals, goal] });
  },

  updateGoal: (id, partial) => {
    set({
      goals: get().goals.map(g => (g.id === id ? { ...g, ...partial } : g)),
    });
  },
  };
};
