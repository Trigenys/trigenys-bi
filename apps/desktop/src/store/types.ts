import {
  ActiveView,
  Table,
  Column,
  TableSourceConfig,
  Relationship,
  Measure,
  Page,
  Visual,
  VisualType,
  VisualDataConfig,
  Filter,
  Bookmark,
  DashboardTile,
  Goal,
  RlsRole,
  WhatIfParameter,
  PerformanceMetric,
  BiTheme,
  ActiveDrillthrough,
  CalculationGroup,
  UserDefinedFunction,
  DaxQueryTab,
  CanvasSizeConfig,
} from '../types/bi';
import { EtlQuery, EtlStep } from '../types/etl';
import { ProjectState } from '../lib/storage';
import { UpdateCheckResult } from '../bridge/tauriBridge';
import { SupportedLocale, SupportedCurrency } from '../lib/formatter';
import { ThemeMode } from '../services/themeService';
import { RecentProjectEntry } from './helpers/recentProjects';

export type { RecentProjectEntry };

export interface ApplyAllQueriesResult {
  applied: { tableId: string; name: string; rowCount: number; truncated: boolean; measuresOnly?: boolean }[];
  errors: { tableId: string; name: string; stepIndex?: number; message: string } | null;
}

export interface ModelSlice {
  tables: Table[];
  relationships: Relationship[];
  measures: Measure[];
  setTables: (tables: Table[]) => void;
  addTable: (table: Table) => void;
  addTables: (tables: Table[]) => void;
  /**
   * `opts.skipSync` (v0.12.1, bugfix do laço no "Atualizar"): pula o
   * `pushModelToRustAsync` embutido. Usado só por quem vai chamá-lo UMA
   * vez no fim de um lote (`refreshAllData`/`refreshTable`/
   * `changeTableSource`) — ver docs/V012.md "Laço no Atualizar". Sem
   * isso, cada tabela do lote disparava seu próprio `sync_model_to_rust`
   * (sem `await`) que corria em paralelo com o sync final explícito: N
   * chamadas concorrentes reconstruindo o mesmo DuckDB/modelo Rust, cada
   * uma mais lenta que a anterior conforme os dados cresciam — não era
   * travamento no sentido estrito, mas uma amplificação que nunca
   * terminava num tempo razoável.
   */
  updateTable: (id: string, partial: Partial<Table>, opts?: { skipSync?: boolean }) => void;
  deleteTable: (id: string) => void;
  duplicateTable: (id: string) => Table | undefined;
  renameTable: (tableId: string, newName: string) => { ok: boolean; error?: string };
  replaceTableData: (
    targetTableId: string,
    newColumns: Column[],
    newRows: Record<string, any>[],
    newSourceConfig?: TableSourceConfig,
    meta?: { duckdbTable?: string; rowsTruncated?: boolean; totalRows?: number },
    opts?: { skipSync?: boolean }
  ) => boolean;
  refreshTable: (tableId: string) => Promise<{ ok: boolean; message: string }>;
  refreshAllData: () => Promise<{ refreshedTables: string[]; warnings: string[]; error?: string }>;

  addRelationship: (rel: Relationship) => void;
  deleteRelationship: (id: string) => void;
  /** v0.12.1: edita um relacionamento já existente (cardinalidade, direção
   * do filtro cruzado, colunas) pelo mesmo caminho que `addRelationship`
   * — mesma checagem de conflito de par ativo, mesmo `pushModelToRustAsync`
   * (uma única chamada, nunca um laço). Retorna `{ok:false}` sem aplicar
   * nada quando a cardinalidade escolhida contradiz os dados (ver
   * `checkRelationshipCardinality`), a menos que `force` seja `true`
   * (usuário confirmou mesmo assim — o relacionamento fica salvo como
   * inválido, com aviso na Visão de Modelo, nunca invertido em silêncio). */
  updateRelationship: (
    id: string,
    partial: Partial<Pick<Relationship, 'fromTable' | 'fromColumn' | 'toTable' | 'toColumn' | 'cardinality' | 'crossFilterDirection' | 'isActive'>>,
    opts?: { force?: boolean }
  ) => { ok: boolean; message?: string; suggested?: Relationship['cardinality'] };
  /** v0.12-D (bug #3b): ativa um relacionamento e desativa qualquer
   * outro já ativo no mesmo par de tabelas (regra do Power BI). */
  activateRelationship: (id: string) => void;

  addMeasure: (measure: Measure) => void;
  updateMeasure: (id: string, partial: Partial<Measure>) => void;
  deleteMeasure: (id: string) => void;
  editingMeasureId: string | null;
  setEditingMeasureId: (id: string | null) => void;
  openCustomMeasureModal: (measureId?: string) => void;

  // Pages & Visuals
  rlsRoles: RlsRole[];
  activeRole: string | null;
  setActiveRole: (roleId: string | null) => void;
  syncRlsRolesToRust: () => void;
  addRlsRole: (role: RlsRole) => void;
  updateRlsRole: (id: string, partial: Partial<RlsRole>) => void;
  deleteRlsRole: (id: string) => void;
  calculationGroups: CalculationGroup[];
  setCalculationGroups: (groups: CalculationGroup[]) => void;
  activeUser: {
    username: string;
    userPrincipalName: string;
    userObjectId: string;
    userCulture: string;
    customData: string;
  };
  setActiveUser: (user: {
    username: string;
    userPrincipalName: string;
    userObjectId: string;
    userCulture: string;
    customData: string;
  }) => void;
  whatIfParameters: WhatIfParameter[];
  updateWhatIfValue: (id: string, value: number) => void;
  addWhatIfParameter: (param: WhatIfParameter) => void;

  // User Defined Functions (UDF)
  userDefinedFunctions: UserDefinedFunction[];
  setUserDefinedFunctions: (udfs: UserDefinedFunction[]) => void;
  addUserDefinedFunction: (udf: UserDefinedFunction) => void;
  updateUserDefinedFunction: (id: string, partial: Partial<UserDefinedFunction>) => void;
  deleteUserDefinedFunction: (id: string) => void;
}

export interface ReportSlice {
  pages: Page[];
  activePageId: string;
  selectedVisualId: string | null;
  selectedVisualIds: string[];
  canvasZoom: number;
  isPresentationMode: boolean;
  layoutMode: 'desktop' | 'mobile';
  setActivePageId: (id: string) => void;
  addPage: (name?: string) => void;
  renamePage: (id: string, newName: string) => void;
  duplicatePage: (id: string) => void;
  deletePage: (id: string) => void;
  setPageCanvasSize: (pageId: string, canvasSize: CanvasSizeConfig, applyToAllPages?: boolean) => void;
  /** v0.10 Rodada 2 (frente F): liga/desliga a página como dica de ferramenta e seus campos. */
  setPageTooltipConfig: (pageId: string, tooltipPage: NonNullable<Page['tooltipPage']>) => void;
  setSelectedVisualId: (id: string | null) => void;
  setSelectedVisualIds: (ids: string[]) => void;
  toggleVisualSelection: (id: string) => void;
  setCanvasZoom: (zoom: number) => void;
  setIsPresentationMode: (val: boolean) => void;
  setLayoutMode: (mode: 'desktop' | 'mobile') => void;

  addVisual: (type: VisualType, tableId?: string) => void;
  updateVisual: (id: string, partial: Partial<Visual>) => void;
  deleteVisual: (id: string) => void;
  moveVisualsDelta: (ids: string[], dx: number, dy: number) => void;
  deleteSelectedVisuals: () => void;
  /** v0.11 (atalhos de teclado): clipboard interno de visuais para Ctrl+C/Ctrl+V. */
  visualClipboard: Visual[] | null;
  copySelectedVisuals: () => void;
  pasteVisuals: () => void;
  duplicateSelectedVisuals: () => void;
  selectAllVisualsOnPage: () => void;
  alignSelectedVisuals: (
    mode: 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom' | 'distribute-h' | 'distribute-v'
  ) => void;
  filters: Filter[];
  addFilter: (filter: Filter) => void;
  removeFilter: (id: string) => void;
  clearFilters: () => void;
  setCrossFilter: (tableId: string, column: string, value: any) => void;
  /** v0.11 Frente D: cross-filter a partir de um ponto drillado de data (ano/trimestre/mês/dia)
   *  ou de um caminho concatenado (modo expandido) — um `Filter` por `DrillFilterSpec`, todos com
   *  `level: 'visual'`. Clicar de novo no mesmo ponto (mesmos specs/valores) limpa o filtro. */
  setDrillCrossFilter: (specs: { field: string; datePart?: 'year' | 'quarter' | 'month' | 'day'; value: unknown; label: string }[]) => void;
  /** Sets a slicer visual's selection (list/between/relative), computes its Filter,
   *  and — when the visual has a syncGroup — propagates the same selection to every
   *  other slicer visual sharing that group on the pages allowed by its syncPages. */
  setSlicerSelection: (
    visualId: string,
    selection: Partial<Pick<NonNullable<VisualDataConfig['slicerConfig']>, 'selectedValues' | 'between' | 'relative'>>
  ) => void;
  /** Re-resolves every 'relative-date' slicer's filter against "today" (called on project load). */
  recalculateRelativeDateFilters: () => void;

  // Drill-through
  activeDrillthrough: ActiveDrillthrough | null;
  executeDrillthrough: (targetPageId: string, field: string, value: any, sourceVisualTitle?: string) => void;
  clearDrillthrough: (returnToSource?: boolean) => void;

  // Bookmarks
  bookmarks: Bookmark[];
  /** Captura o estado atual num novo indicador (Power BI "Adicionar"). */
  addBookmark: (name: string, opts?: { capture?: Bookmark['capture']; scope?: Bookmark['scope'] }) => void;
  /** Recaptura o estado atual sobre um indicador existente (Power BI "Atualizar"), mantendo id/nome/ordem/grupo. */
  refreshBookmark: (id: string) => void;
  /** Aplica um indicador: página, filtros, seleções de segmentador e estado dos visuais conforme capture/scope.
   *  Uma única entrada no histórico de Undo (se o histórico existir). */
  applyBookmark: (id: string) => void;
  deleteBookmark: (id: string) => void;
  renameBookmark: (id: string, name: string) => void;
  duplicateBookmark: (id: string) => void;
  /** Arrastar para reordenar: move `id` para a posição de `overId`. */
  reorderBookmark: (id: string, overId: string) => void;
  groupBookmarks: (ids: string[], groupId: string) => void;
  ungroupBookmarks: (ids: string[]) => void;
  updateBookmarkSettings: (id: string, patch: Partial<Pick<Bookmark, 'capture' | 'scope'>>) => void;

  // Dashboards & Goals
  dashboardTiles: DashboardTile[];
  goals: Goal[];
  pinVisualToDashboard: (visualId: string, pageId: string, title?: string) => void;
  removeDashboardTile: (tileId: string) => void;
  addGoal: (goal: Goal) => void;
  updateGoal: (id: string, partial: Partial<Goal>) => void;
}

export interface PowerQuerySlice {
  appliedSteps: Record<string, EtlQuery>;
  /** Snapshot da última EtlQuery efetivamente aplicada por tabela — usado para detectar "consultas sujas". */
  appliedQuerySnapshot: Record<string, EtlQuery>;
  selectedStepByTable: Record<string, string | undefined>;
  getOrInitQuery: (tableId: string) => EtlQuery;
  /** Como getOrInitQuery, mas converte o M de tabelas .pbip em etapas (etl_from_m) e persiste a consulta. */
  ensureQuery: (tableId: string) => Promise<EtlQuery>;
  /** "Atualizar" de uma tabela com consulta ETL: relê a fonte bruta e reaplica as etapas. */
  refreshEtlTable: (tableId: string, opts?: { skipSync?: boolean }) => Promise<void>;
  /**
   * "Alterar Fonte" / "Configurações da fonte de dados": troca só o
   * caminho do arquivo (e a planilha/tabela, se informado) da etapa Fonte
   * de uma consulta existente, preservando TODAS as etapas do usuário —
   * paridade com o Power BI (editar a etapa Fonte ou Configurações da
   * fonte de dados nunca apaga etapas). Reaplica a consulta inteira contra
   * o novo arquivo; se uma etapa usar uma coluna que não existe mais, ela
   * fica com erro (como no Power BI), mas não é removida.
   */
  changeTableSource: (
    tableId: string,
    patch: { filePath: string; sheetName?: string; sourceType?: TableSourceConfig['type'] }
  ) => Promise<{ ok: boolean; message: string }>;
  setQuery: (tableId: string, query: EtlQuery) => void;
  addQueryStep: (tableId: string, step: EtlStep) => void;
  updateQueryStep: (tableId: string, stepId: string, patch: Partial<EtlStep>) => void;
  removeQueryStep: (tableId: string, stepId: string) => void;
  moveQueryStepUp: (tableId: string, stepId: string) => void;
  moveQueryStepDown: (tableId: string, stepId: string) => void;
  renameQueryStep: (tableId: string, stepId: string, name: string) => void;
  selectQueryStep: (tableId: string, stepId: string | undefined) => void;
  closeAndApplyQuery: (tableId: string, opts?: { skipSync?: boolean }) => Promise<{ rowCount: number; truncated: boolean; measuresOnly: boolean }>;
  refreshTableData: (tableId: string) => Promise<void>;
  /** true se as etapas da tabela mudaram desde a última aplicação bem-sucedida. */
  isQueryDirty: (tableId: string) => boolean;
  /** true se QUALQUER tabela com consulta Power Query tem alterações pendentes. */
  hasPendingQueryChanges: () => boolean;
  /**
   * Aplica TODAS as consultas sujas, em ordem de dependência (mergeQueries/appendQueries
   * primeiro), reportando progresso via onProgress. Para no primeiro erro — mantém as
   * tabelas já aplicadas com sucesso e devolve qual consulta/etapa falhou.
   */
  applyAllDirtyQueries: (onProgress?: (info: { name: string; index: number; total: number }) => void) => Promise<ApplyAllQueriesResult>;
}

export interface UiSlice {
  daxQueries: DaxQueryTab[];
  activeDaxQueryTabId: string;
  setDaxQueries: (queries: DaxQueryTab[]) => void;
  setActiveDaxQueryTabId: (id: string) => void;
  addDaxQueryTab: (title?: string, initialQuery?: string) => string;
  closeDaxQueryTab: (id: string) => void;
  updateDaxQueryText: (id: string, query: string) => void;

  // Performance Analyzer
  performanceMetrics: PerformanceMetric[];
  recordPerformanceMetric: (metric: PerformanceMetric) => void;

  // Theme & Appearance (Gerenciador de Temas & Dark Mode)
  theme: string;
  activeThemeId: string;
  customThemes: BiTheme[];
  activePalette: string[];
  themeModalOpen: boolean;
  themeMode: ThemeMode;
  isDarkMode: boolean;
  setThemeModalOpen: (open: boolean) => void;
  setTheme: (theme: string) => void;
  setThemeId: (themeId: string) => void;
  setThemeMode: (mode: ThemeMode) => void;
  toggleThemeMode: () => void;
  addCustomTheme: (theme: BiTheme) => void;
  deleteCustomTheme: (themeId: string) => void;

  // Grid & Canvas Settings
  gridSize: number;
  setGridSize: (size: number) => void;
  showGrid: boolean;
  setShowGrid: (show: boolean) => void;
  snapToGrid: boolean;
  setSnapToGrid: (snap: boolean) => void;

  // Modals
  dataSourceModalOpen: boolean;
  setDataSourceModalOpen: (open: boolean) => void;
  quickMeasureModalOpen: boolean;
  setQuickMeasureModalOpen: (open: boolean) => void;
  customMeasureModalOpen: boolean;
  setCustomMeasureModalOpen: (open: boolean) => void;
  limitationsModalOpen: boolean;
  setLimitationsModalOpen: (open: boolean) => void;
  aiModalOpen: boolean;
  setAiModalOpen: (open: boolean) => void;
  aiSettingsModalOpen: boolean;
  setAiSettingsModalOpen: (open: boolean) => void;
  canvasSizeModalOpen: boolean;
  setCanvasSizeModalOpen: (open: boolean) => void;
  updateModalOpen: boolean;
  setUpdateModalOpen: (open: boolean) => void;
  /** v0.11 (atalhos de teclado): diálogo "Atalhos de teclado" (Ctrl+/ ou ?). */
  shortcutsModalOpen: boolean;
  setShortcutsModalOpen: (open: boolean) => void;
  availableUpdate: UpdateCheckResult | null;
  setAvailableUpdate: (update: UpdateCheckResult | null) => void;
}

export interface HistorySlice {
  historyPast: Page[][];
  historyFuture: Page[][];
  canUndo: boolean;
  canRedo: boolean;

  undo: () => void;
  redo: () => void;
}

export interface ProjectSlice {
  activeView: ActiveView;
  setActiveView: (view: ActiveView) => void;

  // Project Info
  projectName: string;
  setProjectName: (name: string) => void;
  /** Id estável do projeto (v0.11+), usado só como chave do cache
   * colunar nativo (`project_cache_*`). Nunca exibido/editável na UI. */
  projectId?: string;
  lastSavedAt: string | null;
  dataVersion: number;
  /** v0.13 Frente C: `dataVersion` no último save/carregamento bem-sucedido
   * — comparar com `dataVersion` dá "há alterações não salvas?" sem
   * precisar de um flag `isDirty` espalhado por toda ação de edição (ver
   * `hasUnsavedChanges`). */
  lastSavedDataVersion: number;
  hasUnsavedChanges: () => boolean;
  /** v0.13 Frente C: caminho de um .pbip/.pbix/.insight pedido fora da UI
   * (duplo clique, 2a instância do app via single-instance, ou
   * `get_startup_file`) — `App.tsx` abre `PowerBiImportModal` com este
   * `initialPath` quando não for `null`, perguntando antes se houver
   * alterações não salvas (nunca descarta em silêncio). */
  pendingExternalOpenPath: string | null;
  setPendingExternalOpenPath: (path: string | null) => void;
  sourcePbipPath: string | null;
  sourcePbipReport: string | null;
  isRefreshingData: boolean;
  refreshStatus: { type: 'success' | 'warning' | 'error'; message: string; timestamp: string } | null;
  setRefreshStatus: (status: { type: 'success' | 'warning' | 'error'; message: string; timestamp: string } | null) => void;
  replaceTargetTableId: string | null;
  setReplaceTargetTableId: (tableId: string | null) => void;
  openReplaceTableModal: (tableId: string) => void;

  // Schema
  showWelcomeScreen: boolean;
  setShowWelcomeScreen: (show: boolean) => void;
  recentProjects: RecentProjectEntry[];
  addRecentProject: (entry: RecentProjectEntry) => void;
  removeRecentProject: (id: string) => void;

  // Language & Currency (i18n)
  language: SupportedLocale;
  currency: SupportedCurrency;
  setLanguage: (lang: SupportedLocale) => void;
  setCurrency: (currency: SupportedCurrency) => void;

  // State actions
  newProject: (name?: string) => void;
  executeDuckDbQuery: (sql: string) => Promise<any[]>;
  loadInitialSampleData: () => void;
  generateCalendar: (startDate?: string, endDate?: string) => void;
  saveProject: () => Promise<void>;
  loadProject: () => Promise<boolean>;
  getProjectState: () => ProjectState;
  loadStateFromProject: (state: ProjectState) => void;
}

/**
 * v0.13 Rodada 2 (Frente E): estado da Paleta de Comandos (Ctrl+K /
 * Ctrl+Shift+P) — ver `src/store/slices/paletteSlice.ts` e
 * `src/lib/commandPalette.ts`.
 */
export interface PaletteSlice {
  commandPaletteOpen: boolean;
  setCommandPaletteOpen: (open: boolean) => void;
  /** Ids de `CommandItem.id` executados recentemente (persistido em localStorage), mais recente primeiro. */
  recentCommandIds: string[];
  addRecentCommandId: (id: string) => void;
  /** Id de tabela pedido pela paleta para abrir na Visão de Dados — `DataView.tsx` consome e limpa. */
  pendingDataViewTableId: string | null;
  setPendingDataViewTableId: (id: string | null) => void;
  /** Id de tabela (consulta Power Query) pedido pela paleta — `PowerQueryView.tsx` consome e limpa. */
  pendingQueryEditorTableId: string | null;
  setPendingQueryEditorTableId: (id: string | null) => void;
  /** Id de visual pedido pela paleta para selecionar e rolar até ele — `ReportView.tsx` consome e limpa. */
  pendingScrollToVisualId: string | null;
  setPendingScrollToVisualId: (id: string | null) => void;
}

/** Estado completo da store, composto pelos slices em `src/store/slices/**`.
 * `useBiStore` (src/store/useBiStore.ts) continua expondo este MESMO tipo —
 * a divisão em slices é só de organização interna (v0.12 Rodada 3, Frente E). */
export type BiState = ModelSlice & ReportSlice & PowerQuerySlice & UiSlice & HistorySlice & ProjectSlice & PaletteSlice;
