import { StateCreator } from 'zustand';
import { ActiveView } from '../../types/bi';
import { dedupeActiveRelationships } from '../../lib/relationshipRules';
import { getSampleDatasets, generateCalendarTable } from '../../data/sampleDatasets';
import { saveProjectToStorage, loadProjectFromStorage, ProjectState, ensureProjectId, buildTableCacheMetas } from '../../lib/storage';
import { migrateProjectState } from '../../lib/migrations';
import { isTauriRuntime, projectCacheSave, projectCacheLoad, queryDuckDbNative } from '../../bridge/tauriBridge';
import { SupportedLocale, SupportedCurrency, setGlobalLocale, setGlobalCurrency } from '../../lib/formatter';
import { loadRecentProjects, saveRecentProjects, sameRecentSource } from '../helpers/recentProjects';
import { initialVisuals } from '../helpers/sampleVisuals';
import { defaultPageId } from '../helpers/constants';
import { pushModelToRustAsync } from '../rustSync';
import { UdfManager } from '../../lib/model/udfManager';
import { PRESET_THEMES } from './uiSlice';
import { BiState, ProjectSlice } from '../types';

const savedLang = (typeof localStorage !== 'undefined' ? localStorage.getItem('insighthub_language') : null) as SupportedLocale | null;
const initialLanguage: SupportedLocale = savedLang && (savedLang === 'pt-BR' || savedLang === 'en-US' || savedLang === 'es-ES' || savedLang === 'fr-FR') ? savedLang : 'pt-BR';

const savedCurr = (typeof localStorage !== 'undefined' ? localStorage.getItem('insighthub_currency') : null) as SupportedCurrency | null;
const initialCurrency: SupportedCurrency = savedCurr && (savedCurr === 'BRL' || savedCurr === 'USD' || savedCurr === 'EUR' || savedCurr === 'XAF') ? savedCurr : 'BRL';

setGlobalLocale(initialLanguage);
setGlobalCurrency(initialCurrency);

export const createProjectSlice: StateCreator<BiState, [], [], ProjectSlice> = (set, get) => ({
  language: initialLanguage,
  currency: initialCurrency,
  setLanguage: (lang: SupportedLocale) => {
    setGlobalLocale(lang);
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('insighthub_language', lang);
    }
    set({ language: lang });
  },
  setCurrency: (currency: SupportedCurrency) => {
    setGlobalCurrency(currency);
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem('insighthub_currency', currency);
    }
    set({ currency });
  },

  activeView: 'report',
  setActiveView: (view) => set({ activeView: view }),

  projectName: 'Relatório Executivo Geral - InsightHub',
  setProjectName: (name) => set({ projectName: name }),
  lastSavedAt: null,
  dataVersion: 0,
  lastSavedDataVersion: 0,
  hasUnsavedChanges: () => get().dataVersion !== get().lastSavedDataVersion,
  pendingExternalOpenPath: null,
  setPendingExternalOpenPath: (path) => set({ pendingExternalOpenPath: path }),
  sourcePbipPath: null,
  sourcePbipReport: null,
  isRefreshingData: false,
  refreshStatus: null,
  setRefreshStatus: (refreshStatus) => set({ refreshStatus }),
  replaceTargetTableId: null,
  setReplaceTargetTableId: (replaceTargetTableId) => set({ replaceTargetTableId }),
  openReplaceTableModal: (tableId) =>
    set({
      replaceTargetTableId: tableId,
      selectedVisualId: null,
      dataSourceModalOpen: true,
    }),

  showWelcomeScreen: true,
  setShowWelcomeScreen: (showWelcomeScreen) => set({ showWelcomeScreen }),
  recentProjects: loadRecentProjects(),
  addRecentProject: (entry) => {
    const next = [entry, ...get().recentProjects.filter(r => !sameRecentSource(r, entry))].slice(0, 8);
    saveRecentProjects(next);
    set({ recentProjects: next });
  },
  removeRecentProject: (id) => {
    const next = get().recentProjects.filter(r => r.id !== id);
    saveRecentProjects(next);
    set({ recentProjects: next });
  },

  // State actions
  newProject: (name?: string) => {
    const blankPageId = 'page_' + Math.random().toString(36).substr(2, 6);
    const blankState = {
      projectName: name || 'Novo Projeto em Branco',
      sourcePbipPath: null,
      sourcePbipReport: null,
      refreshStatus: null,
      dataVersion: get().dataVersion + 1,
      tables: [],
      relationships: [],
      measures: [],
      pages: [
        {
          id: blankPageId,
          name: 'Página 1',
          order: 1,
          visuals: [],
        },
      ],
      activePageId: blankPageId,
      selectedVisualId: null,
      selectedVisualIds: [],
      historyPast: [],
      historyFuture: [],
      canUndo: false,
      canRedo: false,
      activeView: 'report' as ActiveView,
      visualClipboard: null,
      filters: [],
      bookmarks: [],
      dashboardTiles: [],
      goals: [],
      appliedSteps: {},
      appliedQuerySnapshot: {},
      performanceMetrics: [],
      lastSavedAt: null,
    };
    set(blankState);
    pushModelToRustAsync([], [], []);
    try {
      localStorage.removeItem('insighthub_project_backup');
    } catch {}
  },

  executeDuckDbQuery: async (sql: string) => {
    const res = await queryDuckDbNative(sql);
    return res.rows;
  },

  // Lifecycle & Persistence
  loadInitialSampleData: () => {
    const sample = getSampleDatasets();
    const shouldRestoreVisuals = get().pages.every(p => p.visuals.length === 0);
    set(s => ({
      projectName: shouldRestoreVisuals ? 'VetroBI Demo — Varejo Brasil' : s.projectName,
      tables: sample.tables,
      relationships: sample.relationships,
      measures: sample.measures,
      pages: shouldRestoreVisuals
        ? [{ id: defaultPageId, name: 'Visão Executiva', order: 1, visuals: initialVisuals }]
        : s.pages,
      activePageId: shouldRestoreVisuals ? defaultPageId : s.activePageId,
      sourcePbipPath: null,
      sourcePbipReport: null,
      dataVersion: s.dataVersion + 1,
    }));
    pushModelToRustAsync(sample.tables, sample.relationships, sample.measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  generateCalendar: (startDate = '2025-01-01', endDate = '2026-12-31') => {
    const cal = generateCalendarTable(startDate, endDate);
    const existingIdx = get().tables.findIndex(t => t.id === 'd_Calendario');
    if (existingIdx >= 0) {
      get().updateTable('d_Calendario', cal);
    } else {
      get().addTable(cal);
    }
  },

  getProjectState: () => {
    let projectId = get().projectId;
    if (!projectId) {
      projectId = ensureProjectId({ projectId: undefined } as unknown as ProjectState).projectId;
      set({ projectId });
    }
    return {
      version: '1.0.0',
      projectId,
      projectName: get().projectName,
      sourcePbipPath: get().sourcePbipPath,
      sourcePbipReport: get().sourcePbipReport,
      tables: get().tables,
      relationships: get().relationships,
      measures: get().measures,
      pages: get().pages,
      activePageId: get().activePageId,
      filters: get().filters,
      bookmarks: get().bookmarks,
      dashboardTiles: get().dashboardTiles,
      goals: get().goals,
      rlsRoles: get().rlsRoles,
      whatIfParameters: get().whatIfParameters,
      calculationGroups: get().calculationGroups,
      userDefinedFunctions: get().userDefinedFunctions,
      daxQueries: get().daxQueries,
      theme: get().theme,
      activeThemeId: get().activeThemeId,
      customThemes: get().customThemes,
      gridSize: get().gridSize,
      showGrid: get().showGrid,
      snapToGrid: get().snapToGrid,
      language: get().language,
      currency: get().currency,
      appliedSteps: get().appliedSteps,
      appliedQuerySnapshot: get().appliedQuerySnapshot,
      updatedAt: new Date().toISOString(),
    };
  },

  saveProject: async () => {
    const state = get().getProjectState();
    const res = await saveProjectToStorage(state);
    if (res.success) {
      set(s => ({ lastSavedAt: `Salvo às ${res.timestamp}`, lastSavedDataVersion: s.dataVersion }));
      // Cache colunar nativo (melhor esforço, não bloqueia o save da
      // sessão): grava as tabelas do DuckDB nativo ao lado dos
      // metadados, para a próxima abertura não precisar reler as
      // fontes (ver docs/V011.md §B e src-tauri/src/project_store).
      if (isTauriRuntime() && state.projectId) {
        const metas = buildTableCacheMetas(state.tables || []);
        if (metas.length > 0) {
          try {
            await projectCacheSave(state.projectId, metas);
          } catch (err) {
            console.warn('Falha ao salvar o cache colunar do projeto (não bloqueante):', err);
          }
        }
      }
    } else {
      console.error('Falha ao salvar projeto:', res.error);
      set({ lastSavedAt: 'Falha ao salvar' });
    }
  },

  loadProject: async () => {
    const state = await loadProjectFromStorage();
    if (!state) return false;
    get().loadStateFromProject(state);
    return true;
  },

  loadStateFromProject: (rawState: ProjectState) => {
    const state = migrateProjectState(rawState);
    const allThemes = [...PRESET_THEMES, ...(state.customThemes || [])];
    const matchedTheme = allThemes.find(t => t.id === state.activeThemeId) || PRESET_THEMES[0];

    if (state.language) {
      setGlobalLocale(state.language as SupportedLocale);
    }
    if (state.currency) {
      setGlobalCurrency(state.currency as SupportedCurrency);
    }

    const udfs = state.userDefinedFunctions || [];
    // v0.13 Frente B: keeps the global `UdfManager` store (read by
    // `pushModelToRustAsync`/autocomplete) in sync with whatever project
    // just loaded, so its UDFs reach the Rust engine on the next sync.
    UdfManager.setFunctions(udfs);

    const daxQueries = (state.daxQueries && state.daxQueries.length > 0) ? state.daxQueries : get().daxQueries;

    // Bug #3b (v0.12-D): projeto salvo pode ter vindo com mais de um
    // relacionamento ATIVO no mesmo par de tabelas (versões antigas do
    // app deixavam criar). O motor Rust já usa só o primeiro; aqui a
    // UI corrige o estado e avisa — nunca falha em silêncio.
    const { relationships: fixedRelationships, deactivatedIds } = dedupeActiveRelationships(
      state.relationships || [],
      state.tables || []
    );

    set(s => ({
      language: (state.language as SupportedLocale) || get().language,
      currency: (state.currency as SupportedCurrency) || get().currency,
      projectName: state.projectName || 'Projeto InsightHub',
      projectId: state.projectId || s.projectId,
      sourcePbipPath: state.sourcePbipPath ?? null,
      sourcePbipReport: state.sourcePbipReport ?? null,
      refreshStatus: deactivatedIds.length > 0
        ? {
            type: 'warning' as const,
            message: `${deactivatedIds.length} relacionamento(s) ativo(s) duplicado(s) no mesmo par de tabelas foram desativados automaticamente ao abrir o projeto (o Power BI só permite um ativo por par).`,
            timestamp: new Date().toLocaleTimeString('pt-BR'),
          }
        : null,
      dataVersion: s.dataVersion + 1,
      lastSavedDataVersion: s.dataVersion + 1,
      tables: state.tables || [],
      relationships: fixedRelationships,
      measures: state.measures || [],
      pages: state.pages || [],
      activePageId: state.activePageId || state.pages?.[0]?.id || defaultPageId,
      selectedVisualId: null,
      selectedVisualIds: [],
      visualClipboard: null,
      historyPast: [],
      historyFuture: [],
      canUndo: false,
      canRedo: false,
      filters: state.filters || [],
      bookmarks: state.bookmarks || [],
      dashboardTiles: state.dashboardTiles || [],
      goals: state.goals || [],
      rlsRoles: state.rlsRoles || [],
      whatIfParameters: state.whatIfParameters || [],
      calculationGroups: state.calculationGroups || [],
      userDefinedFunctions: udfs,
      daxQueries,
      activeDaxQueryTabId: daxQueries[0]?.id || 'query_1',
      theme: state.theme || 'powerbi-light',
      activeThemeId: state.activeThemeId || matchedTheme.id,
      customThemes: state.customThemes || [],
      activePalette: matchedTheme.palette,
      gridSize: state.gridSize || 20,
      showGrid: state.showGrid !== undefined ? state.showGrid : true,
      snapToGrid: state.snapToGrid !== undefined ? state.snapToGrid : true,
      appliedSteps: state.appliedSteps || {},
      appliedQuerySnapshot: state.appliedQuerySnapshot || {},
      lastSavedAt: new Date().toLocaleTimeString('pt-BR'),
    }));
    get().recalculateRelativeDateFilters();
    pushModelToRustAsync(state.tables || [], state.relationships || [], state.measures || [], () =>
      set(s => ({ dataVersion: s.dataVersion + 1, lastSavedDataVersion: s.dataVersion + 1 }))
    );
    // DuckDB é em memória: ao reabrir, tabelas maiores que a amostra
    // (5.000 linhas) só existem como prévia. Se houver um cache colunar
    // nativo válido (ver docs/V011.md §B), carrega dele direto — sem
    // reler as fontes. Senão, cai no comportamento atual: recarrega as
    // fontes em segundo plano (`refreshAllData`).
    void (async () => {
      if (!isTauriRuntime()) return;
      const truncated = (state.tables || []).some(t => t.rowsTruncated);
      const metas = buildTableCacheMetas(state.tables || []);
      if (!state.projectId || metas.length === 0) {
        if (truncated) void get().refreshAllData();
        return;
      }
      try {
        const outcome = await projectCacheLoad(state.projectId, metas);
        if (outcome.loaded) {
          set(s => ({
            tables: s.tables.map(t => {
              const cached = outcome.tables.find(ot => ot.tableName === t.duckdbTable);
              if (!cached) return t;
              return { ...t, rowsTruncated: false, totalRows: cached.totalRows };
            }),
            dataVersion: s.dataVersion + 1,
            lastSavedDataVersion: s.dataVersion + 1,
            refreshStatus: {
              type: 'success',
              message: `Dados carregados do cache local (${outcome.totalRows.toLocaleString('pt-BR')} linhas).`,
              timestamp: new Date().toLocaleTimeString('pt-BR'),
            },
          }));
          return;
        }
        if (truncated) void get().refreshAllData();
      } catch (err) {
        console.warn('Falha ao consultar o cache colunar do projeto (lendo as fontes):', err);
        if (truncated) void get().refreshAllData();
      }
    })();
  },
});
