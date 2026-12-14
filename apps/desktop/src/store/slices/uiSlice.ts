import { StateCreator } from 'zustand';
import { BiTheme, DaxQueryTab, PerformanceMetric } from '../../types/bi';
import { UpdateCheckResult } from '../../bridge/tauriBridge';
import { ThemeMode, getStoredThemeMode, applyThemeToDocument, setStoredThemeMode } from '../../services/themeService';
import { BiState, UiSlice } from '../types';

export const PRESET_THEMES: BiTheme[] = [
  {
    id: 'powerbi-classic',
    name: 'Power BI Clássico (Âmbar/Azul)',
    palette: ['#f59e0b', '#3b82f6', '#10b981', '#8b5cf6', '#ec4899', '#06b6d4', '#64748b'],
    backgroundColor: '#ffffff',
    cardBackground: '#ffffff',
    borderColor: '#e2e8f0',
    textColor: '#1e293b',
  },
  {
    id: 'corporate-blue',
    name: 'Executivo Corporativo (Azul/Ciano)',
    palette: ['#1e3a8a', '#2563eb', '#38bdf8', '#0d9488', '#f59e0b', '#64748b', '#475569'],
    backgroundColor: '#f8fafc',
    cardBackground: '#ffffff',
    borderColor: '#cbd5e1',
    textColor: '#0f172a',
  },
  {
    id: 'emerald-growth',
    name: 'Esmeralda & Sustentabilidade (Verde)',
    palette: ['#065f46', '#059669', '#10b981', '#34d399', '#a7f3d0', '#f59e0b', '#0284c7'],
    backgroundColor: '#f0fdf4',
    cardBackground: '#ffffff',
    borderColor: '#bbf7d0',
    textColor: '#064e3b',
  },
  {
    id: 'purple-fintech',
    name: 'Finanças & Tecnologia (Roxo/Violeta)',
    palette: ['#581c87', '#7c3aed', '#a855f7', '#c084fc', '#f43f5e', '#fbbf24', '#06b6d4'],
    backgroundColor: '#faf5ff',
    cardBackground: '#ffffff',
    borderColor: '#e9d5ff',
    textColor: '#3b0764',
  },
  {
    id: 'dark-contrast',
    name: 'Alto Contraste Escuro (Neon)',
    palette: ['#fbbf24', '#38bdf8', '#4ade80', '#f472b6', '#a78bfa', '#f97316', '#34d399'],
    backgroundColor: '#0f172a',
    cardBackground: '#1e293b',
    borderColor: '#334155',
    textColor: '#f8fafc',
  },
  {
    id: 'warm-sunset',
    name: 'Pôr do Sol & Energia (Laranja/Rubi)',
    palette: ['#e11d48', '#ea580c', '#d97706', '#ca8a04', '#65a30d', '#0284c7', '#9333ea'],
    backgroundColor: '#fffbeb',
    cardBackground: '#ffffff',
    borderColor: '#fed7aa',
    textColor: '#7c2d12',
  },
  {
    id: 'ocean-depths',
    name: 'Oceano Profundo (Teal/Turquesa)',
    palette: ['#0f172a', '#1e293b', '#0369a1', '#0ea5e9', '#38bdf8', '#06b6d4', '#14b8a6'],
    backgroundColor: '#f0f9ff',
    cardBackground: '#ffffff',
    borderColor: '#bae6fd',
    textColor: '#0c4a6e',
  },
];

export const createUiSlice: StateCreator<BiState, [], [], UiSlice> = (set, get) => {
  const initialThemeMode = getStoredThemeMode();
  const initialIsDark = applyThemeToDocument(initialThemeMode);

  return {
  daxQueries: [
    {
      id: 'query_1',
      title: 'Consulta 1',
      query: `DEFINE\n  MEASURE f_Vendas[Margem] = [Faturamento Total] - [Custo Total Mercadorias]\n\nEVALUATE\n  SUMMARIZECOLUMNS(\n    'd_Calendario'[Ano],\n    "Faturamento", [Faturamento Total],\n    "Margem", [Margem]\n  )\nORDER BY\n  'd_Calendario'[Ano] ASC`,
    },
  ],
  activeDaxQueryTabId: 'query_1',
  setDaxQueries: (queries) => set({ daxQueries: queries }),
  setActiveDaxQueryTabId: (id) => set({ activeDaxQueryTabId: id }),
  addDaxQueryTab: (title, initialQuery) => {
    const id = 'query_' + Math.random().toString(36).substring(2, 8);
    const newTab: DaxQueryTab = {
      id,
      title: title || `Consulta ${get().daxQueries.length + 1}`,
      query: initialQuery || `EVALUATE\n  SUMMARIZECOLUMNS(\n    'd_Produtos'[Categoria],\n    "Total", [Faturamento Total]\n  )\nORDER BY\n  [Total] DESC`,
    };
    set({ daxQueries: [...get().daxQueries, newTab], activeDaxQueryTabId: id });
    return id;
  },
  closeDaxQueryTab: (id) => {
    if (get().daxQueries.length <= 1) return;
    const remaining = get().daxQueries.filter(q => q.id !== id);
    set({
      daxQueries: remaining,
      activeDaxQueryTabId: get().activeDaxQueryTabId === id ? remaining[0].id : get().activeDaxQueryTabId,
    });
  },
  updateDaxQueryText: (id, query) => {
    set({
      daxQueries: get().daxQueries.map(q => (q.id === id ? { ...q, query, isDirty: true } : q)),
    });
  },

  // Performance Analyzer
  performanceMetrics: [],
  recordPerformanceMetric: (metric) => {
    set({
      performanceMetrics: [metric, ...get().performanceMetrics.slice(0, 19)],
    });
  },

  // Theme & Appearance (Gerenciador de Temas & Dark Mode)
  theme: 'powerbi-light',
  activeThemeId: 'powerbi-classic',
  customThemes: [],
  activePalette: PRESET_THEMES[0].palette,
  themeModalOpen: false,
  themeMode: initialThemeMode,
  isDarkMode: initialIsDark,
  setThemeModalOpen: (open) => set({ themeModalOpen: open }),
  setTheme: (theme) => set({ theme }),
  setThemeId: (themeId) => {
    const all = [...PRESET_THEMES, ...get().customThemes];
    const found = all.find(t => t.id === themeId);
    if (found) {
      set({ activeThemeId: themeId, activePalette: found.palette });
    } else {
      set({ activeThemeId: themeId });
    }
  },
  setThemeMode: (mode: ThemeMode) => {
    setStoredThemeMode(mode);
    const isDark = applyThemeToDocument(mode);
    set({ themeMode: mode, isDarkMode: isDark });
  },
  toggleThemeMode: () => {
    const current = get().themeMode;
    const next: ThemeMode = current === 'dark' ? 'light' : 'dark';
    setStoredThemeMode(next);
    const isDark = applyThemeToDocument(next);
    set({ themeMode: next, isDarkMode: isDark });
  },
  addCustomTheme: (theme) => {
    const updated = [...get().customThemes.filter(t => t.id !== theme.id), theme];
    set({
      customThemes: updated,
      activeThemeId: theme.id,
      activePalette: theme.palette,
    });
  },
  deleteCustomTheme: (themeId) => {
    const updated = get().customThemes.filter(t => t.id !== themeId);
    const nextActive = get().activeThemeId === themeId ? 'powerbi-classic' : get().activeThemeId;
    const all = [...PRESET_THEMES, ...updated];
    const activeObj = all.find(t => t.id === nextActive) || PRESET_THEMES[0];
    set({
      customThemes: updated,
      activeThemeId: activeObj.id,
      activePalette: activeObj.palette,
    });
  },

  // Grid & Canvas Settings
  gridSize: 20,
  setGridSize: (gridSize) => set({ gridSize }),
  showGrid: true,
  setShowGrid: (showGrid) => set({ showGrid }),
  snapToGrid: true,
  setSnapToGrid: (snapToGrid) => set({ snapToGrid }),

  // Modals
  dataSourceModalOpen: false,
  setDataSourceModalOpen: (open) => set({ dataSourceModalOpen: open }),
  quickMeasureModalOpen: false,
  setQuickMeasureModalOpen: (open) => set({ quickMeasureModalOpen: open }),
  customMeasureModalOpen: false,
  setCustomMeasureModalOpen: (open) => set({ customMeasureModalOpen: open }),
  limitationsModalOpen: false,
  setLimitationsModalOpen: (open) => set({ limitationsModalOpen: open }),
  aiModalOpen: false,
  setAiModalOpen: (open) => set({ aiModalOpen: open }),
  aiSettingsModalOpen: false,
  setAiSettingsModalOpen: (open) => set({ aiSettingsModalOpen: open }),
  canvasSizeModalOpen: false,
  setCanvasSizeModalOpen: (open) => set({ canvasSizeModalOpen: open }),
  updateModalOpen: false,
  setUpdateModalOpen: (open) => set({ updateModalOpen: open }),
  shortcutsModalOpen: false,
  setShortcutsModalOpen: (open) => set({ shortcutsModalOpen: open }),
  availableUpdate: null,
  setAvailableUpdate: (availableUpdate) => set({ availableUpdate }),
  };
};
