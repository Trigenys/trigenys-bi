import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';

export interface NativeEngineInfo {
  engine: string;
  version: string;
  tableCount: number;
}

export interface NativeColumnSchema {
  name: string;
  originalName: string;
  dataType: 'text' | 'number' | 'date' | 'boolean' | 'currency' | 'percentage';
  duckdbType: string;
}

export interface NativeImportedTable {
  tableName: string;
  originalName: string;
  columns: NativeColumnSchema[];
  rows: Record<string, any>[];
  totalRows: number;
  truncated: boolean;
  sourcePath?: string | null;
  sheetName?: string | null;
}

export interface RefreshTableNativeRequest {
  tableName: string;
  sourceType: string;
  filePath?: string;
  sheetName?: string;
  mScript?: string;
  pbipRoot?: string;
}

export interface RefreshPbipResult {
  loadedTables: NativeImportedTable[];
  warnings: string[];
}

/** Version 1 positional result. Keep exact numerics as strings and NULL distinct. */
export interface TypedSqlResult {
  version: 1;
  columns: { name: string; arrowType: string; encoding: string }[];
  rows: (string | null)[][];
  rowCount: number;
}

export function validateTypedSqlResult(value: unknown): TypedSqlResult {
  if (!value || typeof value !== 'object') throw new Error('Invalid typed SQL result');
  const r = value as TypedSqlResult;
  if (r.version !== 1 || !Array.isArray(r.columns) || !Array.isArray(r.rows)
    || r.rowCount !== r.rows.length || r.rowCount > 5000 || r.columns.length > 256
    || r.rows.length * r.columns.length > 1000000
    || !r.columns.every(c => c && typeof c.name === 'string' && typeof c.arrowType === 'string' && typeof c.encoding === 'string')
    || !r.rows.every(row => Array.isArray(row) && row.length === r.columns.length && row.every(v => v === null || typeof v === 'string'))) {
    throw new Error('Invalid typed SQL result contract');
  }
  return r;
}

export async function getTypedTablePreview(tableName: string, limit = 500): Promise<TypedSqlResult> {
  return validateTypedSqlResult(await invoke<unknown>('get_table_preview_typed', { tableName, limit }));
}

export type NativeTableExportFormat = 'csv' | 'json' | 'parquet' | 'xlsx';

/** Export the full local table, not the current preview or search filter. */
export async function exportNativeTable(tableName: string, format: NativeTableExportFormat): Promise<number | null> {
  if (!isTauriRuntime()) throw new Error('Native export requires desktop');
  const safeName = tableName.replace(/[<>:"/\\|?*\x00-\x1f]/g, '_') || 'table';
  const path = await saveDialog({
    title: 'Exportar tabela completa',
    defaultPath: `${safeName}.${format}`,
    filters: [{name: format.toUpperCase(), extensions: [format]}],
  });
  if (typeof path !== 'string') return null;
  return invoke<number>('export_native_table', {tableName, format, path});
}

export interface NativeSqlQueryResult {
  columns: string[];
  rows: Record<string, any>[];
  rowCount: number;
}

export interface PbiColumnMeta {
  name: string;
  dataType: string;
  formatString?: string | null;
  sortByColumn?: string | null;
  isHidden: boolean;
  isCalculated: boolean;
  expression?: string | null;
}

export interface PbiMeasureMeta {
  name: string;
  tableName: string;
  expression: string;
  formatString?: string | null;
  displayFolder?: string | null;
  description?: string | null;
}

export interface PbiPartitionMeta {
  name: string;
  mode: string;
  sourceType: string;
  expression: string;
}

export interface PbiTableMeta {
  name: string;
  columns: PbiColumnMeta[];
  measures: PbiMeasureMeta[];
  partitions: PbiPartitionMeta[];
  isCalculated: boolean;
  isHidden: boolean;
  /** v0.12 Frente A2: TMDL `calculationGroup` block, when this table is a
   * calculation group dimension (standard Power BI TMDL). */
  calculationGroup?: {
    precedence: number;
    items: {
      name: string;
      expression: string;
      ordinal?: number;
      formatStringExpression?: string | null;
    }[];
  } | null;
}

export interface PbiRelationshipMeta {
  fromTable: string;
  fromColumn: string;
  toTable: string;
  toColumn: string;
  cardinality: string;
  crossFilterDirection: string;
    securityFilterDirection?: 'single' | 'both' | 'none' | null;
  isActive: boolean;
}

export interface PbiFilterMeta {
  table: string;
  column: string;
  values: string[];
}

export interface PbiCondFormatRuleMeta {
  operator: string;
  value: number;
  value2?: number | null;
  color: string;
}

export interface PbiCondFormatStopMeta {
  kind: string;
  value?: number | null;
  color: string;
}

/** v0.10 Frente B: formatação condicional lida do PBIR (ver src-tauri/src/pbi/pbip.rs). */
export interface PbiConditionalFormatMeta {
  target: string;
  applyTo: string;
  mode: string;
  rules?: PbiCondFormatRuleMeta[];
  gradientMin?: PbiCondFormatStopMeta | null;
  gradientMid?: PbiCondFormatStopMeta | null;
  gradientMax?: PbiCondFormatStopMeta | null;
  dataBarPositive?: string | null;
  dataBarNegative?: string | null;
  /** v0.10 Frente H: conjunto de ícones ('arrows' | 'traffic' | 'flags') quando target === 'icon'. */
  iconSet?: string | null;
}

export interface PbiVisualMeta {
  id: string;
  visualType: string;
  originalVisualType: string;
  title: string;
  x: number;
  y: number;
  w: number;
  h: number;
  tableHint?: string | null;
  categoryField?: string | null;
  legendField?: string | null;
  valueFields: string[];
  /** v0.10 Frente G: projeções extras de Category/Rows (hierarquia). */
  drillFields?: string[];
  /** v0.11 Rodada 2 (Frente I): projeções extras de Columns/Series/Legend
   * (níveis extras das COLUNAS da matriz, depois de `legendField`). */
  legendDrillFields?: string[];
  columnCount?: number | null;
  slicerMode?: string | null;
  actionType?: string | null;
  actionTarget?: string | null;
  textContent?: string | null;
  filters?: PbiFilterMeta[];
  /** From PBIR query.sortDefinition (first sort entry). */
  sortField?: string | null;
  sortOrder?: 'asc' | 'desc' | null;
  /** v0.10 Frente B. */
  conditionalFormats?: PbiConditionalFormatMeta[];
  /** v0.10 Frente H (round-trip do segmentador). */
  slicerBetweenStart?: string | null;
  slicerBetweenEnd?: string | null;
  slicerRelativeAnchor?: string | null;
  slicerRelativeCount?: number | null;
  slicerRelativeUnit?: string | null;
  slicerRelativeIncludeToday?: boolean | null;
  slicerShowSearch?: boolean | null;
  /** v0.10 Frente H (round-trip de VisualFormatConfig.backgroundColor/borderColor). */
  backgroundColor?: string | null;
  borderColor?: string | null;
  // --- v0.12 Rodada 4 (Frente H): subtotal/total liga-desliga por nível ---
  matrixRowSubtotalsEnabled?: boolean | null;
  matrixColumnSubtotalsEnabled?: boolean | null;
  matrixRowSubtotalsPerLevel?: boolean[];
  matrixColumnSubtotalsPerLevel?: boolean[];
  matrixRowSubtotalsPosition?: string | null;
  matrixSubtotalLabel?: string | null;
  matrixRowTotals?: boolean | null;
  matrixColumnTotals?: boolean | null;
}

export interface PbiPageMeta {
  id: string;
  name: string;
  width: number;
  height: number;
  visuals: PbiVisualMeta[];
  isHidden?: boolean;
  isTooltip?: boolean;
  filters?: PbiFilterMeta[];
}

export interface PbiPowerQueryScript {
  name: string;
  script: string;
}

export interface PbiRoleMeta {
  name: string;
  modelPermission?: string;
  tablePermissions: { table: string; filterExpression: string }[];
}

/** v0.13 Frente B: `definition/functions.tmdl` (UDF library), round-trip. */
export interface PbiFunctionMeta {
  name: string;
  params: string;
  body: string;
}

export interface PbiProjectSummary {
  reportFilters?: (PbiFilterMeta & { operator: 'in' | 'notIn' })[];
  sourceType: 'pbip' | 'pbix';
  projectName: string;
  rootPath: string;
  tables: PbiTableMeta[];
  relationships: PbiRelationshipMeta[];
  pages: PbiPageMeta[];
  activePageId?: string | null;
  powerQueryScripts: PbiPowerQueryScript[];
  loadedTables?: NativeImportedTable[];
  warnings: string[];
  /** v0.12 Frente A2 (RLS): `definition/roles/*.tmdl` (standard TMDL). */
  roles?: PbiRoleMeta[];
  /** v0.13 Frente B: `definition/functions.tmdl` (UDF library). */
  functions?: PbiFunctionMeta[];
}

export interface ExportPbipFilter {
  table: string;
  column: string;
  values: string[];
}

export interface ExportPbipPayload {
  activePageId?: string | null;
  reportFilters?: { table: string; column: string; operator: 'in' | 'notIn'; values: string[] }[];
  projectName: string;
  tables: {
    name: string;
    isHidden?: boolean;
    mScript?: string | null;
    columns: {
      name: string;
      dataType: string;
      formatString?: string | null;
      sortByColumn?: string | null;
      isHidden?: boolean;
      isCalculated?: boolean;
      expression?: string | null;
    }[];
    /** v0.12 Frente A2: grupo de cálculo (round-trip com o .pbip real). */
    calculationGroup?: {
      precedence: number;
      items: { name: string; expression: string; ordinal?: number; formatStringExpression?: string }[];
    } | null;
  }[];
  relationships: {
    fromTable: string;
    fromColumn: string;
    toTable: string;
    toColumn: string;
    /** Bug #2 (v0.12-D): precisa ir junto, senão o TMDL exportado sempre
     * vira "N:1" (muitos-para-um) mesmo quando o relacionamento real é
     * "1:N"/"1:1"/"N:N" — ver `pbip_writer.rs::save_pbip_project`. */
    cardinality?: string;
    crossFilterDirection: string;
    securityFilterDirection?: 'single' | 'both' | 'none' | null;
    isActive: boolean;
  }[];
  measures: {
    name: string;
    tableName: string;
    formula: string;
    formatString?: string | null;
    displayFolder?: string | null;
    description?: string | null;
  }[];
  pages: {
    id: string;
    name: string;
    width: number;
    height: number;
    isHidden?: boolean;
    isTooltip?: boolean;
    filters?: ExportPbipFilter[];
    visuals: {
      id: string;
      visualType: string;
      title: string;
      x: number;
      y: number;
      w: number;
      h: number;
      tableId: string;
      xAxisField?: string | null;
      legendField?: string | null;
      yAxisFields: string[];
      cardColumns?: number | null;
      slicerMode?: string | null;
      textContent?: string | null;
      actionType?: string | null;
      actionTarget?: string | null;
      showTitle?: boolean | null;
      backgroundColor?: string | null;
      borderColor?: string | null;
      filters?: ExportPbipFilter[];
      /** Written as PBIR query.sortDefinition. */
      sortField?: string | null;
      sortOrder?: 'asc' | 'desc' | null;
      /** v0.10 Frente H: formatação condicional, gravada em objects.values do visual.json. */
      condFormats?: ExportPbipCondFormat[];
      /** v0.10 Frente H (round-trip do segmentador). */
      slicerBetweenStart?: string | null;
      slicerBetweenEnd?: string | null;
      slicerRelativeAnchor?: string | null;
      slicerRelativeCount?: number | null;
      slicerRelativeUnit?: string | null;
      slicerRelativeIncludeToday?: boolean | null;
      slicerShowSearch?: boolean | null;
      /** v0.10 Rodada 2 (seams H↔G): hierarquia de drill do gráfico (níveis
       * abaixo de xAxisField), exportada como projeções extras em Category. */
      drillFields?: string[];
      /** v0.10 Rodada 2 (seams H↔G): campos das linhas da matriz hierárquica
       * (N níveis). O 1º espelha xAxisField e não é duplicado na exportação. */
      matrixRowFields?: string[];
      /** v0.11 Rodada 2 (Frente I): campos das COLUNAS da matriz hierárquica
       * (N níveis). O 1º espelha legendField e não é duplicado na exportação. */
      matrixColumnFields?: string[];
      // --- v0.12 Rodada 4 (Frente H): subtotal/total liga-desliga por nível ---
      matrixRowSubtotalsEnabled?: boolean | null;
      matrixColumnSubtotalsEnabled?: boolean | null;
      matrixRowSubtotalsPerLevel?: boolean[];
      matrixColumnSubtotalsPerLevel?: boolean[];
      matrixRowSubtotalsPosition?: string | null;
      matrixSubtotalLabel?: string | null;
      matrixRowTotals?: boolean | null;
      matrixColumnTotals?: boolean | null;
    }[];
  }[];
  themeName?: string | null;
  themePalette?: string[] | null;
  /** v0.10 Frente H: indicadores (bookmarks), gravados em definition/bookmarks/*.bookmark.json. */
  bookmarks?: ExportPbipBookmark[];
  /** v0.12 Frente A2 (RLS): papéis, gravados em definition/roles/*.tmdl. */
  roles?: { name: string; modelPermission?: string; tablePermissions: { table: string; filterExpression: string }[] }[];
  /** v0.13 Frente B: UDF library, gravada em definition/functions.tmdl. */
  functions?: { name: string; params: string; body: string }[];
}

/** Achatado de `ConditionalFormat` (src/types/bi.ts) para o que o PBIR
 * consegue representar — ver `ExportCondFormatPayload` em pbip_writer.rs. */
export interface ExportPbipCondFormat {
  id: string;
  target: string;
  applyTo: string;
  mode: string;
  applyToTotals?: boolean | null;
  rules?: { operator: string; value: number; value2?: number | null; color: string }[];
  gradientMin?: { kind: string; value?: number | null; color: string } | null;
  gradientMid?: { kind: string; value?: number | null; color: string } | null;
  gradientMax?: { kind: string; value?: number | null; color: string } | null;
  dataBarPositive?: string | null;
  dataBarNegative?: string | null;
  iconSet?: string | null;
}

/** Espelha só a interface `Bookmark` do contrato V010.md (bloco E); não
 * depende do código da Frente E (`feat/v0.10-bookmarks`). */
export interface ExportPbipBookmark {
  id: string;
  name: string;
  activePageId: string;
  filters?: ExportPbipFilter[];
  order?: number | null;
  groupId?: string | null;
  captureData?: boolean | null;
  captureDisplay?: boolean | null;
  captureCurrentPage?: boolean | null;
  scope?: string[];
  visualState?: unknown;
  slicerSelections?: unknown;
}

export interface DaxModelSyncPayload {
  tables: {
    name: string;
    columns: string[];
    rows: Record<string, any>[];
    columnTypes?: (string | null)[];
    sortByColumns?: Record<string, string>;
    /** True for a calculated table ("Nova tabela" / TMDL `calculated`
     * partition). `columns`/`rows` are ignored by the Rust side when set;
     * see `expression`. */
    isCalculated?: boolean;
    /** DAX table expression for a calculated table (CALENDAR, ADDCOLUMNS,
     * SUMMARIZE, UNION, FILTER, DISTINCT, DATATABLE, ...). */
    expression?: string;
    /** Calculated columns on this table: column name -> DAX row expression
     * (RELATED/RELATEDTABLE/EARLIER in scope). Works for both calculated
     * and regular (imported) tables -- this is "Nova coluna". */
    calculatedColumns?: Record<string, string>;
    /** v0.11 Rodada 2 Frente F (bugfix): column name -> the model's TMDL
     * `formatString` (e.g. `{ Ano: "0" }`), so the DAX Query View's grid
     * keeps the model's own number format (no thousand separator on a
     * year) instead of the UI's generic grouped `formatNumber`. Built by
     * `pushModelToRustAsync` from `Column.format` -- see
     * `dax::DaxTableInput::column_format_strings` / `qexec.rs` on the Rust
     * side. */
    columnFormatStrings?: Record<string, string>;
    /** v0.12 Frente A2: TMDL `calculationGroup` block (grupo de cálculo),
     * when this table is a calculation group dimension. See
     * `dax::DaxCalcGroupInput` on the Rust side. */
    calculationGroup?: {
      precedence: number;
      items: {
        name: string;
        expression: string;
        ordinal?: number;
        formatStringExpression?: string;
      }[];
    };
  }[];
  relationships: {
    fromTable: string;
    fromColumn: string;
    toTable: string;
    toColumn: string;
    /** Bug #3c (v0.12-D): sem isto, o motor sempre assumia `toTable`
     * como o lado "1", então um relacionamento real "1:N" (`fromTable` é
     * o lado 1) propagava filtro ao contrário — ver
     * `DaxModel::compute_relationship_cardinality_sides` no Rust. */
    cardinality?: string;
    crossFilterDirection: string;
    securityFilterDirection?: 'single' | 'both' | 'none' | null;
    isActive: boolean;
  }[];
  measures: {
    name: string;
    tableName: string;
    formula: string;
    /** v0.11 Rodada 2 Frente F (bugfix): the measure's TMDL `formatString`
     * when imported from a `.pbip`, or a pattern derived from `Measure.format`
     * (currency/number/percentage/integer) otherwise. Lets a `DEFINE
     * MEASURE` built on top of this one in the DAX Query View inherit its
     * format (see `dax::DaxMeasureInput::format_string`). */
    formatString?: string;
  }[];
  /** v0.13 Frente B: UDF library, see `dax::DaxUdfInput` /
   * `UdfManager.toSyncPayload`. `params` is the raw per-parameter text
   * joined with `, `, parsed by `dax::udf::parse_param_list`. */
  functions?: { name: string; params: string; body: string }[];
}

export function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    Boolean((window as any).__TAURI_INTERNALS__ || (window as any).__TAURI__)
  );
}

// ---------------------------------------------------------------------
// Cache colunar de projeto (v0.11 Frente B) — ver src-tauri/src/project_store.
// ---------------------------------------------------------------------

export interface NativeTableCacheMeta {
  name: string;
  columnsSignature: string;
  sourceSignature: string;
  rowCount: number;
}

export interface NativeProjectCacheManifest {
  formatVersion: number;
  format: string;
  appVersion: string;
  createdAt: string;
}

export interface NativeProjectCacheSaveOutcome {
  manifest: NativeProjectCacheManifest;
  totalRows: number;
  elapsedMs: number;
  bytesOnDisk: number;
}

export interface NativeProjectCacheLoadOutcome {
  loaded: boolean;
  reason?: string | null;
  tables: NativeImportedTable[];
  totalRows: number;
  elapsedMs: number;
}

export interface NativeProjectCacheInfo {
  exists: boolean;
  valid: boolean;
  reason?: string | null;
  formatVersion?: number | null;
  totalRows: number;
  tableCount: number;
}

/** Grava o cache colunar do projeto (tabelas já carregadas no DuckDB nativo). */
export async function projectCacheSave(
  projectKey: string,
  tables: NativeTableCacheMeta[],
  dir?: string | null
): Promise<NativeProjectCacheSaveOutcome> {
  return await invoke<NativeProjectCacheSaveOutcome>('project_cache_save', {
    projectKey,
    tables,
    dir: dir ?? null,
  });
}

/** Carrega as tabelas do cache no DuckDB nativo, se válido (ver `tables`). */
export async function projectCacheLoad(
  projectKey: string,
  tables: NativeTableCacheMeta[],
  dir?: string | null
): Promise<NativeProjectCacheLoadOutcome> {
  return await invoke<NativeProjectCacheLoadOutcome>('project_cache_load', {
    projectKey,
    tables,
    dir: dir ?? null,
  });
}

/** Só inspeciona o cache (existe? válido?) sem carregar nada no DuckDB. */
export async function projectCacheInfo(
  projectKey: string,
  tables: NativeTableCacheMeta[],
  dir?: string | null
): Promise<NativeProjectCacheInfo> {
  return await invoke<NativeProjectCacheInfo>('project_cache_info', {
    projectKey,
    tables,
    dir: dir ?? null,
  });
}

/** Remove o cache colunar do projeto (ex.: ao descartar ou forçar rebuild). */
export async function projectCacheInvalidate(
  projectKey: string,
  dir?: string | null
): Promise<void> {
  await invoke<void>('project_cache_invalidate', { projectKey, dir: dir ?? null });
}

export async function getNativeEngineInfo(): Promise<NativeEngineInfo> {
  return await invoke<NativeEngineInfo>('get_engine_info');
}

export async function importCsvNative(
  path: string,
  tableName?: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('import_csv_native', {
    path,
    tableName: tableName ?? null,
  });
}

export async function importParquetNative(
  path: string,
  tableName?: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('import_parquet_native', {
    path,
    tableName: tableName ?? null,
  });
}

export async function importJsonNative(
  path: string,
  tableName?: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('import_json_native', {
    path,
    tableName: tableName ?? null,
  });
}

export async function importXlsxNative(path: string): Promise<NativeImportedTable[]> {
  return await invoke<NativeImportedTable[]>('import_xlsx_native', { path });
}

export async function importXlsxSheetNative(
  path: string,
  sheetName?: string,
  tableName?: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('import_xlsx_sheet_native', {
    path,
    sheetName: sheetName ?? null,
    tableName: tableName ?? null,
  });
}

export async function refreshTableNative(
  request: RefreshTableNativeRequest
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('refresh_table_native', { request });
}

export async function refreshPbipTables(path: string, selectedReport?: string | null): Promise<RefreshPbipResult> {
  return await invoke<RefreshPbipResult>('refresh_pbip_tables', { path, selectedReport: selectedReport ?? null });
}

export async function queryDuckDbNative(sql: string): Promise<NativeSqlQueryResult> {
  return await invoke<NativeSqlQueryResult>('query_duckdb', { sql });
}

export interface DashcraftInspection {
  format: string;
  localModel: boolean;
  extraModels: number;
  counts: Record<'tables'|'columns'|'measures'|'relationships'|'reports'|'pages'|'visuals'|'errors'|'warnings', number>;
}

export async function parseDashcraftInspection(raw: string): Promise<DashcraftInspection> {
  return invoke<DashcraftInspection>('parse_dashcraft_inspection', { raw });
}

export async function listPbipReports(path: string): Promise<string[]> {
  return invoke<string[]>('list_pbip_reports', { path });
}

export async function inspectPowerBiProject(path: string, selectedReport?: string): Promise<PbiProjectSummary> {
  return await invoke<PbiProjectSummary>('inspect_power_bi_project', { path, selectedReport: selectedReport ?? null });
}

export async function openPbipProject(path: string, selectedReport?: string): Promise<PbiProjectSummary> {
  return await invoke<PbiProjectSummary>('open_pbip_project', { path, selectedReport: selectedReport ?? null });
}

export async function openPbixFile(path: string): Promise<PbiProjectSummary> {
  return await invoke<PbiProjectSummary>('open_pbix_file', { path });
}

export async function pickDataFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    multiple: false,
    title: 'Abrir arquivo de dados (CSV / Excel / Parquet / JSON)',
    filters: [
      {
        name: 'Arquivos de Dados',
        extensions: ['csv', 'tsv', 'xlsx', 'xls', 'parquet', 'json', 'ndjson'],
      },
    ],
  });
  return typeof selected === 'string' ? selected : null;
}

export async function savePbipProject(
  targetDir: string,
  payload: ExportPbipPayload
): Promise<string> {
  return await invoke<string>('save_pbip_project', { targetDir, payload });
}

export async function syncModelToRust(payload: DaxModelSyncPayload): Promise<number> {
  const relationshipSecurity=payload.relationships.map(r=>({
    fromTable:r.fromTable,fromColumn:r.fromColumn,toTable:r.toTable,toColumn:r.toColumn,direction:r.securityFilterDirection??'single'
  }));
  return await invoke<number>('sync_model_to_rust', { payload, relationshipSecurity });
}

/** v0.12 Frente A2 (RLS): role definitions (TMDL `definition/roles/*.tmdl`
 * or the UI's own editor, `GovernanceView.tsx`). Independent from
 * `syncModelToRust` so switching "view as role" never resyncs the model. */
export interface NativeRlsRole {
  name: string;
  modelPermission?: string;
  tablePermissions: { table: string; filterExpression: string }[];
}

export async function setRlsRoles(roles: NativeRlsRole[]): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('set_rls_roles', { roles });
}

/** v0.12 Frente A2 (RLS): "visualizar como papel". `[]` = Admin geral. */
export async function setActiveRoles(roles: string[]): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('set_active_roles', { roles });
}

/** v0.12 Frente A2 (RLS): `USERPRINCIPALNAME()`/`USERNAME()` simulados. */
export async function setSimulatedUser(user: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>('set_simulated_user', { user });
}

/** v0.11 Frente C: "Nova tabela" (guia Modelagem). Builds a calculated-table
 * entry on top of `currentPayload` and re-syncs the whole model (there's no
 * dedicated Tauri command -- `sync_model_to_rust` already materializes
 * calculated tables from `isCalculated`/`expression`, in dependency order,
 * with cycle detection; see `dax::calculated` on the Rust side). Any
 * materialization error for `name` lands in the model's `calculatedErrors`
 * and should be surfaced inline by the formula editor (not thrown here).
 */
export async function createCalculatedTable(
  currentPayload: DaxModelSyncPayload,
  name: string,
  expression: string
): Promise<number> {
  const tables = currentPayload.tables.filter((t) => t.name.toLowerCase() !== name.toLowerCase());
  tables.push({ name, columns: [], rows: [], isCalculated: true, expression });
  return await syncModelToRust({ ...currentPayload, tables });
}

/** v0.11 Frente C: "Nova coluna" (guia Modelagem / painel Dados). Adds or
 * replaces a calculated column's DAX expression on `tableName` and re-syncs.
 * Works on both calculated and regular (imported) tables; RELATED,
 * RELATEDTABLE and EARLIER are evaluated through the normal row-context
 * stack on the Rust side.
 */
export async function addCalculatedColumn(
  currentPayload: DaxModelSyncPayload,
  tableName: string,
  columnName: string,
  expression: string
): Promise<number> {
  const tables = currentPayload.tables.map((t) => {
    if (t.name.toLowerCase() !== tableName.toLowerCase()) return t;
    const columns = t.columns.includes(columnName) ? t.columns : [...t.columns, columnName];
    return {
      ...t,
      columns,
      calculatedColumns: { ...(t.calculatedColumns ?? {}), [columnName]: expression },
    };
  });
  return await syncModelToRust({ ...currentPayload, tables });
}

export async function evaluateDaxNative(
  expression: string,
  filters?: { tableId: string; column: string; values: any[] }[]
): Promise<{ value: any; display: string }> {
  return await invoke<{ value: any; display: string }>('evaluate_dax_native', {
    expression,
    filters: filters ?? null,
  });
}

// ---------------------------------------------------------------------
// v0.11 Frente F: DAX Query View (DEFINE/EVALUATE/ORDER BY) e validação de
// expressões DAX no Rust (`dax_query_execute`/`dax_validate` em
// src-tauri/src/dax/query_view/**). Sem fallback TS aqui: fora do Tauri
// (modo navegador) os chamadores usam `DaxEngine`/`DaxQueryExecutor`
// diretamente — ver `src/engine/nativeDax.ts`.
// ---------------------------------------------------------------------

export interface NativeDaxQueryColumn {
  name: string;
  daxType: 'text' | 'integer' | 'decimal' | 'currency' | 'date' | 'boolean';
  /** v0.11 Rodada 2 Frente F: model TMDL `formatString` for this column,
   * when it traces back to a plain `Table[Column]` group-by (not a measure
   * or extension column). See `dax::query_view::qexec::DaxQueryColumn`. */
  formatString?: string;
}

export interface NativeDaxQueryResultSet {
  columns: NativeDaxQueryColumn[];
  rows: any[][];
  displayRows: string[][];
  rowCount: number;
  truncated: boolean;
}

export interface NativeDaxQueryError {
  message: string;
  line: number;
  column: number;
}

export interface NativeDaxQueryExecuteResult {
  resultSets: NativeDaxQueryResultSet[];
  elapsedMs: number;
  error: NativeDaxQueryError | null;
}

export async function daxQueryExecuteNative(
  query: string,
  rowLimit?: number
): Promise<NativeDaxQueryExecuteResult> {
  return await invoke<NativeDaxQueryExecuteResult>('dax_query_execute', {
    query,
    opts: rowLimit != null ? { rowLimit } : null,
  });
}

export type NativeDaxValidateContext = 'measure' | 'calculatedColumn' | 'calculatedTable' | 'visualCalc';

export interface NativeDaxDiagnostic {
  severity: 'error' | 'warning';
  message: string;
  line: number;
  column: number;
  length: number;
}

export interface NativeDaxValidationResult {
  ok: boolean;
  diagnostics: NativeDaxDiagnostic[];
  resultType: string | null;
  sampleValue: any;
}

export async function daxValidateNative(
  expression: string,
  context: NativeDaxValidateContext,
  table?: string
): Promise<NativeDaxValidationResult> {
  return await invoke<NativeDaxValidationResult>('dax_validate', {
    expression,
    context,
    table: table ?? null,
  });
}

export interface NativeVisualQueryRequest {
  visualId: string;
  visualType: string;
  tableId: string;
  xAxisField?: string;
  legendField?: string;
  yAxisFields: string[];
  aggregation?: string;
  filters: { tableId: string; column: string; values: any[]; operator?: string }[];
  /** v0.10 Frente G: agrupamento do eixo por níveis (drill/expandir/hierarquia de data). */
  categoryLevels?: { field: string; datePart?: string | null }[];
  /** v0.10 Frente G: caminho de drill (entra no build_filter_context do Rust). */
  drillFilters?: { field: string; datePart?: string | null; value: unknown }[];
  /** v0.10 Frente G: linhas da matriz (N níveis) e estado de expansão. */
  matrixRows?: { field: string; datePart?: string | null }[];
  matrixExpandDepth?: number;
  matrixExpanded?: unknown[][];
  matrixCollapsed?: unknown[][];
  /** v0.11 Frente I: colunas da matriz (N níveis) e estado de expansão. */
  matrixColumns?: { field: string; datePart?: string | null }[];
  matrixColumnExpandDepth?: number;
  matrixColumnExpanded?: unknown[][];
  matrixColumnCollapsed?: unknown[][];
  /** v0.13 Rodada 2, Frente F: subtotal de coluna liga/desliga por nível
   * (`matrixFormat.columnSubtotals`) e geral (`columnSubtotalsEnabled`). */
  matrixColumnSubtotals?: boolean[];
  matrixColumnSubtotalsEnabled?: boolean;
  /** v0.11 Rodada 2, Frente E: Cálculos Visuais avaliados no Rust sobre a
   * grade (categories/series) deste request — ver
   * `src-tauri/src/dax/visual_calcs/formula.rs`. Com isso, visuais com
   * Cálculos Visuais também usam o caminho nativo (não ficam mais de fora
   * de `supportsNativeRustQuery` em `VisualCard.tsx`). */
  visualCalculations?: { name: string; formula: string }[];
}

export interface NativeMatrixNodeDto {
  key: unknown;
  label: string;
  values: (number | null)[];
  rowTotal?: number | null;
  hasChildren: boolean;
  expanded: boolean;
  children: NativeMatrixNodeDto[];
}

export interface NativeMatrixColumnNodeDto {
  key: unknown;
  label: string;
  hasChildren: boolean;
  expanded: boolean;
  value: number | null;
  /** v0.13 Rodada 2, Frente F: motor sinaliza quando este grupo expandido
   * deve mostrar uma coluna extra "Total <grupo>" depois dos filhos. */
  showSubtotal?: boolean;
  children: NativeMatrixColumnNodeDto[];
}

export interface NativeVisualSeries {
  name: string;
  data: (number | null)[];
}

export interface NativeVisualQueryResult {
  categories: string[];
  series: NativeVisualSeries[];
  summaryValue?: number | null;
  queryTimeMs: number;
  /**
   * v0.11 Frente A: qual motor respondeu esta consulta. `'duckdb'` = SQL
   * pushdown (agregação/join/filtro traduzidos e executados no DuckDB,
   * sem carregar as linhas no modelo DAX); `'rust-native'` = motor DAX em
   * Rust (caminho de sempre; usado sempre que o pushdown não cobre a
   * consulta ou falha). Mostrado pelo Performance Analyzer.
   */
  engine: 'duckdb' | 'rust-native' | string;
  /** v0.10 Frente G: chave de cada nível por categoria (alinhado com `categories`). */
  categoryKeys?: unknown[][];
  /** v0.12 (blank-protocol): chave TIPADA de cada série de legenda (alinhado
   * com `series`); `null` identifica o membro em branco. Vazio quando o
   * visual não usa `legendField` (série por campo de valor). */
  legendKeys?: unknown[];
  matrix?: {
    rows: NativeMatrixNodeDto[];
    columnTotals: (number | null)[];
    grandTotal?: number | null;
    /** v0.11 Frente I: árvore de colunas (presente só com `matrixColumns`). */
    columnHeader?: NativeMatrixColumnNodeDto[] | null;
  } | null;
}

export async function queryVisualNative(
  request: NativeVisualQueryRequest
): Promise<NativeVisualQueryResult> {
  return await invoke<NativeVisualQueryResult>('query_visual_native', { request });
}

// ===========================================================================
// v0.11 Rodada 2, Frente E: table / scatter native queries (Tauri only). Used
// by VisualCard.tsx instead of aggregating `table.rows` (a 5.000-row preview)
// in JS — see docs/V011.md Rodada 2, Frente E. There is NO TS equivalent of
// pagination/Top N/engine-computed total here: the browser-only fallback
// (no Tauri runtime, e.g. the demo web app) keeps using
// `globalDataEngine.queryVisualData` off the preview rows exactly as before.
// ===========================================================================

export interface NativeTableQueryRequest {
  tableId: string;
  groupFields?: string[];
  rawFields?: string[];
  valueFields?: string[];
  aggregation?: string;
  filters?: { tableId: string; column: string; values: unknown[]; operator?: string }[];
  sortField?: string;
  /** v0.11 Rodada 2, Frente E: sort by a DIFFERENT column's values (Power BI's
   * "Classificar por coluna"); must also be present among groupFields/rawFields. */
  sortByColumn?: string;
  sortOrder?: 'asc' | 'desc';
  topN?: number;
  offset?: number;
  limit?: number;
}

export interface NativeTableQueryResult {
  columns: string[];
  rows: { values: unknown[] }[];
  totalRowCount: number;
  totalRow?: { values: unknown[] } | null;
  /** v0.11 Rodada 2, Frente E: min/max over the FULL result (not just the
   * returned page) per numeric column — feeds conditional-formatting
   * gradients without the client ever seeing every row. */
  columnMinMax?: Record<string, [number, number]>;
  queryTimeMs: number;
  engine: string;
}

/** v0.11 Rodada 2, Frente E: native "table" query over ALL rows (no 5.000-row
 * preview cap), with the total row computed by the engine and server-side
 * sort/Top N/pagination. Only call when `isTauriRuntime()`. */
export async function queryTableNative(
  request: NativeTableQueryRequest
): Promise<NativeTableQueryResult> {
  return await invoke<NativeTableQueryResult>('query_table_native', { request });
}

export interface NativeScatterQueryRequest {
  tableId: string;
  detailField: string;
  xField: string;
  yField: string;
  sizeField?: string;
  legendField?: string;
  aggregation?: string;
  filters?: { tableId: string; column: string; values: unknown[]; operator?: string }[];
  maxPoints?: number;
}

export interface NativeScatterPointDto {
  label: string;
  x: number | null;
  y: number | null;
  size: number | null;
  legend: string | null;
}

export interface NativeScatterQueryResult {
  points: NativeScatterPointDto[];
  totalPoints: number;
  sampled: boolean;
  queryTimeMs: number;
  engine: string;
}

/** v0.11 Rodada 2, Frente E: native "scatter" query with deterministic
 * Power-BI-style point sampling (default ~3.500 points). Only call when
 * `isTauriRuntime()`. */
export async function queryScatterNative(
  request: NativeScatterQueryRequest
): Promise<NativeScatterQueryResult> {
  return await invoke<NativeScatterQueryResult>('query_scatter_native', { request });
}

export async function pickFolderDialog(title = 'Selecionar pasta de destino'): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    directory: true,
    multiple: false,
    title,
  });
  return typeof selected === 'string' ? selected : null;
}

/** Diálogo de "Salvar como" nativo do Tauri para a exportação `.insight`
 * (ver bug #1 do v0.12-D: o antigo `<a download>` falhava em silêncio
 * dentro do webview). Retorna `null` se o usuário cancelar. */
export async function pickSaveInsightDialog(defaultFileName: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await saveDialog({
    title: 'Exportar projeto VetroBI (.insight)',
    defaultPath: defaultFileName,
    filters: [{ name: 'Projeto VetroBI', extensions: ['insight'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

/** Grava texto bruto num caminho absoluto via comando Rust `save_text_file`.
 * Propaga qualquer erro (não silencia) para o chamador mostrar na UI. */
export async function saveTextFile(path: string, content: string): Promise<string> {
  return await invoke<string>('save_text_file', { path, content });
}

export async function pickPowerBiFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await openDialog({
    multiple: false,
    title: 'Abrir projeto Power BI (.pbip ou .pbix)',
    filters: [
      {
        name: 'Projetos Power BI',
        extensions: ['pbip', 'pbix'],
      },
    ],
  });
  return typeof selected === 'string' ? selected : null;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string;
  updateAvailable: boolean;
  releaseUrl: string;
  releaseNotes: string;
  publishedAt: string;
  assetName: string;
  downloadUrl: string;
  assetSize: number;
  expectedSha256?: string | null;
  /** SHA256SUMS.txt com assinatura Ed25519 válida da chave oficial. */
  signatureVerified?: boolean;
  /** O backend guardou um pacote verificado pronto para instalar. */
  canInstall?: boolean;
  installKind?: 'appImage' | 'deb' | 'rpm' | 'managed' | 'unknown' | 'msiInstalled' | 'portable';
  installBlockedReason?: string | null;
  isAppimage: boolean;
  appimagePath?: string | null;
}

export interface UpdateInstallResult {
  installed: boolean;
  needsRestart: boolean;
  savedPath?: string | null;
  message: string;
}

export async function checkForUpdatesNative(currentVersion: string): Promise<UpdateCheckResult> {
  void currentVersion;
  throw new Error('Trigenys BI updates are disabled pending release qualification.');
}

/**
 * Instala o pacote que o backend verificou no último `checkForUpdatesNative`.
 * Por segurança o frontend não escolhe URL nem hash.
 */
export async function downloadAndInstallUpdateNative(): Promise<UpdateInstallResult> {
  throw new Error('Trigenys BI updates are disabled pending release qualification.');
}

// ---------------------------------------------------------------------
// Conectores nativos de banco de dados (v0.8.0)
// ---------------------------------------------------------------------

export type DbConnectorConfig =
  | { kind: 'sqlite'; path: string }
  | { kind: 'duckdb_file'; path: string }
  | {
      kind: 'postgres';
      host: string;
      port: number;
      database: string;
      user: string;
      password?: string | null;
      schema?: string | null;
      sslMode?: string | null;
    }
  | {
      kind: 'mysql';
      host: string;
      port: number;
      database: string;
      user: string;
      password?: string | null;
    }
  | { kind: 'parquet_glob'; url: string; hivePartitioning?: boolean };

export interface DbConnectionInfo {
  connectionId: string;
  kind: DbConnectorConfig['kind'];
  config: DbConnectorConfig;
}

export interface DbSchemaInfo {
  name: string;
}

export interface DbTableInfo {
  schema: string;
  name: string;
}

export interface DbPreviewResult {
  columns: string[];
  rows: Record<string, any>[];
  rowCount: number;
}

import type { DbImportSource, SqlPreviewParameter } from '../types/bi';
export type { DbImportSource, SqlPreviewParameter } from '../types/bi';

export async function dbConnect(
  config: DbConnectorConfig,
  persistCredentialKey?: string
): Promise<DbConnectionInfo> {
  return await invoke<DbConnectionInfo>('db_connect', {
    config,
    persistCredentialKey: persistCredentialKey ?? null,
  });
}

export async function dbListSchemas(connectionId: string): Promise<DbSchemaInfo[]> {
  return await invoke<DbSchemaInfo[]>('db_list_schemas', { connectionId });
}

export async function dbListTables(connectionId: string, schema?: string): Promise<DbTableInfo[]> {
  return await invoke<DbTableInfo[]>('db_list_tables', { connectionId, schema: schema ?? null });
}

export async function dbPreviewTable(
  connectionId: string,
  schema: string,
  table: string,
  limit?: number
): Promise<DbPreviewResult> {
  return await invoke<DbPreviewResult>('db_preview_table', {
    connectionId,
    schema,
    table,
    limit: limit ?? null,
  });
}

export async function dbQueryPreview(
  connectionId: string,
  sql: string,
  limit?: number
): Promise<DbPreviewResult> {
  return await invoke<DbPreviewResult>('db_query_preview', { connectionId, sql, limit: limit ?? null });
}

export async function dbQueryPreviewTyped(connectionId:string,sql:string,limit?:number,params:SqlPreviewParameter[]=[]):Promise<TypedSqlResult>{
  return validateTypedSqlResult(await invoke<unknown>('db_query_preview_typed',{connectionId,sql,limit:limit??null,params}));
}

export async function dbImportTable(
  connectionId: string,
  source: DbImportSource,
  targetTableName: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('db_import_table', {
    connectionId,
    source: source.mode === 'table'
      ? { mode: 'table', schema: source.schema, table: source.table }
      : { mode: 'sql', sql: source.sql, params: source.params ?? [] },
    targetTableName,
  });
}

export async function dbDisconnect(connectionId: string): Promise<void> {
  await invoke<void>('db_disconnect', { connectionId });
}

/**
 * Usado pelo "Atualizar Dados": reconecta com a senha guardada no
 * keyring (identificada por `credentialKey`, nunca enviada antes pelo
 * frontend) e reimporta a tabela/consulta.
 */
export async function dbRefreshImport(
  config: DbConnectorConfig,
  credentialKey: string | undefined,
  source: DbImportSource,
  targetTableName: string
): Promise<NativeImportedTable> {
  return await invoke<NativeImportedTable>('db_refresh_import', {
    config,
    credentialKey: credentialKey ?? null,
    source: source.mode === 'table'
      ? { mode: 'table', schema: source.schema, table: source.table }
      : { mode: 'sql', sql: source.sql, params: source.params ?? [] },
    targetTableName,
  });
}

// ---------------------------------------------------------------------
// Credenciais seguras (chaveiro Linux Secret Service) — v0.8.0
// ---------------------------------------------------------------------

export async function credentialsSet(key: string, secret: string): Promise<void> {
  await invoke<void>('credentials_set', { key, secret });
}

export async function credentialsGetExists(key: string): Promise<boolean> {
  return await invoke<boolean>('credentials_get_exists', { key });
}

export async function credentialsGet(key: string): Promise<string | null> {
  return await invoke<string | null>('credentials_get', { key });
}

export async function credentialsDelete(key: string): Promise<void> {
  await invoke<void>('credentials_delete', { key });
}

// ---------------------------------------------------------------------
// ETL v0.9 (Power Query no Rust/DuckDB): contrato em docs/ETL_V09.md.
// Tipos espelham src-tauri/src/etl/model.rs (serde tag "op", camelCase).
// ---------------------------------------------------------------------

export type NativeEtlType = 'text' | 'integer' | 'decimal' | 'currency' | 'date' | 'datetime' | 'boolean';
export type NativeEtlScalar = string | number | boolean | null;

export type NativeEtlCond =
  | {
      column: string;
      op: 'eq' | 'neq' | 'gt' | 'gte' | 'lt' | 'lte' | 'contains' | 'notContains' | 'startsWith' | 'endsWith';
      value: NativeEtlScalar;
    }
  | { column: string; op: 'isNull' | 'isNotNull' | 'isBlank' | 'isNotBlank' }
  | { column: string; op: 'in' | 'notIn'; values: NativeEtlScalar[] }
  | { and: NativeEtlCond[] }
  | { or: NativeEtlCond[] }
  | { not: NativeEtlCond };

export type NativeEtlAggOp = 'sum' | 'avg' | 'min' | 'max' | 'count' | 'countDistinct' | 'countRows' | 'median';
export interface NativeEtlAgg {
  name: string;
  op: NativeEtlAggOp;
  column?: string;
}
export type NativeEtlValueOrColumn = NativeEtlScalar | { column: string };

export type NativeEtlStep = { id: string; name: string } & (
  | { op: 'promoteHeaders' }
  | { op: 'changeType'; columns: { column: string; type: NativeEtlType }[]; culture?: string }
  | { op: 'renameColumns'; renames: [string, string][] }
  | { op: 'removeColumns'; columns: string[] }
  | { op: 'selectColumns'; columns: string[] }
  | { op: 'duplicateColumn'; column: string; newColumn: string }
  | { op: 'filterRows'; condition: NativeEtlCond }
  | { op: 'selectWhile'; condition: NativeEtlCond; fromEnd: boolean; remove: boolean }
  | { op: 'removeBlankRows' }
  | { op: 'removeRowsWithErrors'; columns?: string[] }
  | { op: 'keepTopRows' | 'removeTopRows' | 'keepBottomRows' | 'removeBottomRows'; count: number }
  | { op: 'removeDuplicates'; columns?: string[] }
  | { op: 'sort'; by: { column: string; descending: boolean }[] }
  | {
      op: 'replaceValues';
      columns: string[];
      find: NativeEtlScalar;
      replace: NativeEtlScalar;
      matchEntireCell: boolean;
    }
  | { op: 'fillDown' | 'fillUp'; columns: string[] }
  | {
      op: 'splitColumn';
      column: string;
      mode: 'delimiterEach' | 'delimiterLeftmost' | 'delimiterRightmost' | 'positions' | 'fixedLength';
      delimiter?: string;
      positions?: number[];
      length?: number;
      into: string[];
    }
  | { op: 'mergeColumns'; columns: string[]; separator: string; newColumn: string }
  | { op: 'textTransform'; columns: string[]; fn: 'upper' | 'lower' | 'proper' | 'trim' | 'clean' }
  | { op: 'unpivotOtherColumns'; keep: string[]; attributeColumn: string; valueColumn: string }
  | { op: 'unpivotColumns'; columns: string[]; attributeColumn: string; valueColumn: string }
  | { op: 'pivot'; column: string; valuesColumn: string; aggregation: NativeEtlAggOp }
  | { op: 'groupBy'; keys: string[]; aggregations: NativeEtlAgg[] }
  | {
      op: 'addConditionalColumn';
      newColumn: string;
      rules: { when: NativeEtlCond; then: NativeEtlValueOrColumn }[];
      otherwise: NativeEtlValueOrColumn;
      type?: NativeEtlType;
    }
  | { op: 'addCustomColumn'; newColumn: string; expression: string; type?: NativeEtlType }
  | { op: 'addIndexColumn'; newColumn: string; start: number; step: number }
  | {
      op: 'mergeQueries';
      rightQuery: string;
      leftKeys: string[];
      rightKeys: string[];
      joinKind: 'leftOuter' | 'inner' | 'rightOuter' | 'fullOuter' | 'leftAnti' | 'rightAnti';
      expand: { column: string; as: string }[];
    }
  | { op: 'appendQueries'; queries: string[] }
  | { op: 'opaqueM'; m: string }
  // ---- Rodada 2 (docs/ETL_V09.md §"Rodada 2") ----
  | { op: 'transformColumns'; columns: string[]; expression: string; type?: NativeEtlType }
  | { op: 'reorderColumns'; columns: string[] }
  | { op: 'demoteHeaders' }
  | { op: 'transpose' }
  | { op: 'reverseRows' }
  | { op: 'keepRange'; offset: number; count: number }
  | { op: 'removeRange'; offset: number; count: number }
  | { op: 'removeAlternateRows'; offset: number; remove: number; keep: number }
  | { op: 'keepDuplicates'; columns?: string[] }
  | { op: 'replaceErrors'; replacements: { column: string; value: NativeEtlScalar }[] }
  | { op: 'keepRowsWithErrors'; columns?: string[] }
);

export interface NativeEtlSource {
  kind: 'excel' | 'csv' | 'parquet' | 'json' | 'db' | 'table' | 'inline' | 'listDates' | 'opaqueM';
  path?: string;
  sheet?: string;
  table?: string;
  m?: string;
  columns?: string[];
  rows?: NativeEtlScalar[][];
  start?: string;
  count?: number;
  stepDays?: number;
  function?: string;
}

export interface NativeEtlQuery {
  name: string;
  source: NativeEtlSource;
  steps: NativeEtlStep[];
}

export interface NativeEtlColumn {
  name: string;
  type: NativeEtlType;
}

export interface NativeEtlRawLoadResult {
  rawTable: string;
  columns: NativeEtlColumn[];
  rowCount: number;
  sourcePath?: string;
}

export interface NativeEtlPreviewResult {
  columns: NativeEtlColumn[];
  rows: Record<string, any>[];
  rowCount: number;
  warnings: string[];
  failedStep?: { index: number; message: string };
}

export interface NativeEtlFromMResult {
  query: NativeEtlQuery;
  warnings: string[];
}

/** (Re)carrega a fonte bruta em `raw__<query>`. */
export async function etlLoadRaw(
  query: string,
  source: NativeEtlSource,
  pbipRoot?: string
): Promise<NativeEtlRawLoadResult> {
  return await invoke<NativeEtlRawLoadResult>('etl_load_raw', { query, source, pbipRoot: pbipRoot ?? null });
}

/** Preview até o passo `uptoStep` (inclusivo; negativo = só a fonte; omitido = todos). */
export async function etlPreview(
  query: NativeEtlQuery,
  uptoStep?: number,
  limit?: number
): Promise<NativeEtlPreviewResult> {
  return await invoke<NativeEtlPreviewResult>('etl_preview', {
    query,
    uptoStep: uptoStep ?? null,
    limit: limit ?? null,
  });
}

/** "Fechar e Aplicar": materializa a consulta em `targetTable`. */
/** `null`: the query yields no columns (measures host table). */
export async function etlApply(query: NativeEtlQuery, targetTable: string): Promise<NativeImportedTable | null> {
  return await invoke<NativeImportedTable | null>('etl_apply', { query, targetTable });
}

/** Script M completo (`let … in`) da consulta. */
export async function etlToM(query: NativeEtlQuery): Promise<string> {
  return await invoke<string>('etl_to_m', { query });
}

/** Converte um script M em consulta (passos não suportados viram `opaqueM` + aviso). */
export async function etlFromM(name: string, m: string): Promise<NativeEtlFromMResult> {
  return await invoke<NativeEtlFromMResult>('etl_from_m', { name, m });
}

/** Expressão da barra de fórmulas de uma única etapa (`"= Table.AddColumn(...)"`). */
export async function etlStepM(query: NativeEtlQuery, index: number): Promise<string> {
  return await invoke<string>('etl_step_m', { query, index });
}

// ---------------------------------------------------------------------
// v0.13 Frente A: editor de relacionamentos — unicidade vinda do motor.
// ---------------------------------------------------------------------

/** Resultado de `column_uniqueness` (ver
 * `dax::uniqueness::ColumnUniquenessResult` no Rust) — a mesma unicidade
 * normalizada (`ValueKey`) que o motor usa para propagar filtros, não o
 * `Set` cru do frontend sobre o preview de 5.000 linhas. */
export interface ColumnUniquenessResult {
  total: number;
  distinct: number;
  blanks: number;
  isUnique: boolean;
  sampleDuplicates: string[];
}

/** Unicidade de `table[column]` vinda do motor Rust (tabela inteira, via
 * DuckDB quando a tabela usa `duckdbTable`). Usada pelo editor de
 * relacionamentos para sugerir e validar a cardinalidade — ver
 * `src/lib/relationshipRules.ts` (`suggestCardinalityFromStats`,
 * `checkRelationshipCardinalityFromStats`). Lança se a tabela/coluna não
 * existir no modelo já sincronizado no Rust (ex.: fora do runtime Tauri,
 * ou sync ainda em andamento) — quem chama decide o fallback local. */
export async function columnUniqueness(table: string, column: string): Promise<ColumnUniquenessResult> {
  return await invoke<ColumnUniquenessResult>('column_uniqueness', { table, column });
}

/** v0.13 Frente B: result of `validate_udf_definition` (Rust). `ok=false`
 * -> `error` holds the exact Rust parse error (bad signature/body/name
 * collision); `ok=true` -> `signature` holds the engine-normalized
 * signature text. See `UdfLibraryModal.tsx`. */
export interface NativeUdfValidationResult {
  ok: boolean;
  error?: string | null;
  signature?: string | null;
}

/** Validates a UDF library entry (name + raw params text + raw body)
 * against the real Rust parser, without touching the synced model —
 * `UdfLibraryModal.tsx` calls this on save so the library can show
 * whether the engine actually accepts the UDF before it goes to sync. */
export async function validateUdfDefinition(
  name: string,
  params: string,
  body: string
): Promise<NativeUdfValidationResult> {
  return await invoke<NativeUdfValidationResult>('validate_udf_definition', { name, params, body });
}

// ---------------------------------------------------------------------
// v0.13 Frente C: associação de arquivos + CLI (ver docs/V013.md §C,
// docs/CLI.md). Wrappers acrescentados aqui no FIM do arquivo, como
// pedido pelas regras duras da rodada.
// ---------------------------------------------------------------------

/** Nome do evento Tauri emitido quando uma 2a instância recebe um arquivo
 * (.pbip/.pbix/.insight) — ver `src-tauri/src/cli/startup.rs`. */
export const OPEN_FILE_EVENT = 'vetrobi://open-file';

/**
 * Caminho do projeto passado como argumento no lançamento ATUAL do
 * processo (duplo clique no Linux/Windows, ou `vetrobi arquivo.pbip`).
 * `null` se o app foi aberto sem nenhum arquivo. Chame uma vez, ao montar
 * `App.tsx`.
 */
export async function getStartupFile(): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return await invoke<string | null>('get_startup_file');
}

/**
 * Escuta o arquivo que uma 2a instância do app manda para esta (o plugin
 * `single-instance` já trouxe a janela para frente antes de emitir).
 * Devolve a função de `unlisten` (chame no cleanup do `useEffect`).
 */
export async function listenOpenFile(handler: (path: string) => void): Promise<UnlistenFn> {
  return await listen<string>(OPEN_FILE_EVENT, event => handler(event.payload));
}

// ---------------------------------------------------------------------
// v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação de visual
// (CSV/XLSX dos dados agregados, PNG) e PDF do relatório. Wrappers
// acrescentados aqui no FIM do arquivo, como pedido pela rodada.
// ---------------------------------------------------------------------

/** Tipo/formato de uma coluna exportada — espelha `export::ExportColumn`
 * no Rust (`src-tauri/src/export/mod.rs`). Decide a escrita no xlsx
 * (número com formato, data, texto, booleano). */
export interface ExportColumn {
  name: string;
  dataType: 'number' | 'date' | 'text' | 'bool';
  numFormat?: string;
}

/** Diálogo nativo de "Salvar como" para os dados de um visual (CSV ou
 * Excel). Retorna `null` se o usuário cancelar. */
export async function pickSaveVisualDataDialog(
  defaultFileName: string,
  format: 'csv' | 'xlsx'
): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await saveDialog({
    title: format === 'csv' ? 'Exportar dados do visual (CSV)' : 'Exportar dados do visual (Excel)',
    defaultPath: defaultFileName,
    filters: [
      format === 'csv'
        ? { name: 'CSV', extensions: ['csv'] }
        : { name: 'Excel', extensions: ['xlsx'] },
    ],
  });
  return typeof selected === 'string' ? selected : null;
}

/** Diálogo nativo de "Salvar como" para o PNG de um visual. */
export async function pickSaveVisualPngDialog(defaultFileName: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await saveDialog({
    title: 'Salvar visual como PNG',
    defaultPath: defaultFileName,
    filters: [{ name: 'Imagem PNG', extensions: ['png'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

/** Diálogo nativo de "Salvar como" para o PDF do relatório. */
export async function pickSaveReportPdfDialog(defaultFileName: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  const selected = await saveDialog({
    title: 'Exportar relatório em PDF',
    defaultPath: defaultFileName,
    filters: [{ name: 'PDF', extensions: ['pdf'] }],
  });
  return typeof selected === 'string' ? selected : null;
}

/** CSV dos dados AGREGADOS que o visual mostra (`export_visual_csv`
 * no Rust) — `columns`/`rows` já respeitam todos os filtros (página,
 * relatório, segmentadores, filtro cruzado e drill), pois vêm da mesma
 * consulta que desenha o visual. Devolve o número de linhas gravadas. */
export async function exportVisualCsv(columns: ExportColumn[], rows: unknown[][], path: string): Promise<number> {
  return await invoke<number>('export_visual_csv', { columns, rows, path });
}

/** Excel (.xlsx) dos dados AGREGADOS que o visual mostra
 * (`export_visual_xlsx` no Rust), com os tipos certos e o formato de
 * número da medida. Devolve o número de linhas gravadas. */
export async function exportVisualXlsx(columns: ExportColumn[], rows: unknown[][], path: string): Promise<number> {
  return await invoke<number>('export_visual_xlsx', { columns, rows, path });
}

/** Grava bytes arbitrários (PNG de um visual) no caminho escolhido pelo
 * diálogo nativo — par binário de `saveTextFile` (ver regra dura: nada
 * de `<a download>`/Blob URL dentro do webview do Tauri). `bytes` é um
 * `Uint8Array` (ex.: de `canvas.toBlob`/`html-to-image` convertido). */
export async function saveBinaryFile(path: string, bytes: Uint8Array): Promise<string> {
  return await invoke<string>('save_binary_file', { path, bytes: Array.from(bytes) });
}

/** Tamanho de página do PDF do relatório — espelha `export::PdfPageSize`
 * no Rust. */
export type PdfPageSize = 'widescreen' | 'a4-landscape';

/** Uma página do PDF do relatório: o PNG (2x) já renderizado no
 * frontend para essa página. */
export interface PdfPageInput {
  pngBytes: number[];
}

/** Monta o PDF multipágina do relatório (uma página por folha) a partir
 * dos PNGs já renderizados — `export_report_pdf` no Rust. Devolve o
 * número de páginas gravadas. */
export async function exportReportPdf(pages: PdfPageInput[], path: string, pageSize: PdfPageSize): Promise<number> {
  return await invoke<number>('export_report_pdf', { pages, path, pageSize });
}

// ---------------------------------------------------------------------
// v0.13 Rodada 2 (Frente E): Paleta de Comandos + Múltiplas Janelas.
// Wrappers acrescentados aqui no FIM do arquivo, como pedido pelas regras
// duras da rodada.
// ---------------------------------------------------------------------

let newWindowCounter = 0;

/**
 * Abre uma NOVA janela do app (label única, ex.: `project-3`), cada uma
 * com seu próprio contexto JS e portanto seu próprio Zustand store — cada
 * janela tem o seu projeto. ATENÇÃO (ver docs/V013.md §E "Múltiplas
 * janelas — plano"): o motor Rust (`AppState.dax_model`/`db`) ainda é
 * GLOBAL no processo, então duas janelas hoje leem/escrevem o MESMO
 * modelo DAX/DuckDB no backend — o isolamento por janela é um plano
 * documentado, não implementado nesta rodada (risco grande demais para
 * fazer com segurança no tempo desta frente). No-op fora do Tauri.
 */
export async function openNewAppWindow(): Promise<void> {
  if (!isTauriRuntime()) return;
  const { WebviewWindow } = await import('@tauri-apps/api/webviewWindow');
  newWindowCounter += 1;
  const label = `window-${Date.now().toString(36)}-${newWindowCounter}`;
  const win = new WebviewWindow(label, {
    url: '/',
    title: 'VetroBI',
    width: 1280,
    height: 800,
  });
  await new Promise<void>((resolve, reject) => {
    void win.once('tauri://created', () => resolve());
    void win.once('tauri://error', (e) => reject(new Error(String(e.payload))));
  });
}


/** SQL Server password is write-only. Profile is endpoint-bound metadata. */
export interface SqlServerProfile {
  id: string;
  host: string;
  port: number;
  database: string;
  user: string;
}
export async function createSqlServerProfile(host:string,port:number,database:string,user:string,password:string):Promise<SqlServerProfile>{
  const profile = await invoke<SqlServerProfile>('sqlserver_create_profile',{host,port,database,user,password});
  return profile;
}
export async function forgetSqlServerProfile(profile:SqlServerProfile):Promise<void>{
  return invoke<void>('sqlserver_forget_profile',{profile});
}
export async function listSqlServerTables(profile:SqlServerProfile):Promise<unknown>{
  return invoke<unknown>('sqlserver_list_tables',{profile});
}
export async function previewSqlServerTable(profile:SqlServerProfile,schema:string,table:string,limit=500):Promise<TypedSqlResult>{
  return validateTypedSqlResult(await invoke<unknown>('sqlserver_preview_table',{profile,schema,table,limit}));
}

export async function importSqlServerTable(profile:SqlServerProfile,schema:string,table:string):Promise<NativeImportedTable>{
  return invoke<NativeImportedTable>('sqlserver_import_table',{profile,schema,table});
}
