import React, { useState } from 'react';
import { createPortal } from 'react-dom';
import {
  FileCode2,
  Table as TableIcon,
  GitBranch,
  Sigma,
  LayoutGrid,
  AlertTriangle,
  CheckCircle2,
  Upload,
  Layers,
} from 'lucide-react';
import {
  PbiProjectSummary,
  isTauriRuntime,
  inspectPowerBiProject,
  listPbipReports,
  openPbipProject,
  openPbixFile,
  pickPowerBiFile,
} from '../../bridge/tauriBridge';
import { useShallow } from 'zustand/react/shallow';
import { useBiStore } from '../../store/useBiStore';
import { Filter, Measure, Page, Relationship, Table, Visual, VisualType } from '../../types/bi';
import { CURRENT_ENGINE_VERSION } from '../../lib/migrations';
import { drillConfigFromPbiMeta } from '../report/drill/pbiImport';
import { resolveImportedActivePage } from '../report/tooltipPage/navigation';
import { useTranslation } from '../../i18n';
import { DashcraftDiagnostics } from './DashcraftDiagnostics';
import { formatPbipOmissionWarning } from './pbipOmissionWarning';
import { conditionalFormatsFromPbiMeta } from '../../lib/conditionalFormat';

interface PowerBiImportModalProps {
  isOpen: boolean;
  onClose: () => void;
  initialPath?: string | null;
  initialReport?: string | null;
  onLoaded?: () => void;
}

export const PowerBiImportModal: React.FC<PowerBiImportModalProps> = ({
  isOpen,
  onClose,
  initialPath,
  initialReport,
  onLoaded,
}) => {
  const { loadStateFromProject, setActiveView, projectName, addRecentProject, setShowWelcomeScreen } = useBiStore(
    useShallow(s => ({
      loadStateFromProject: s.loadStateFromProject,
      setActiveView: s.setActiveView,
      projectName: s.projectName,
      addRecentProject: s.addRecentProject,
      setShowWelcomeScreen: s.setShowWelcomeScreen,
    }))
  );
  const { language } = useTranslation();
  const reportCopy = {
    'fr-FR': { label: 'Rapport à importer', choose: 'Sélectionnez un rapport', note: 'Un seul rapport sera importé. Les autres restent dans le projet source.' },
    'en-US': { label: 'Report to import', choose: 'Select a report', note: 'Only one report will be imported. The others remain in the source project.' },
    'pt-BR': { label: 'Relatório a importar', choose: 'Selecione um relatório', note: 'Apenas um relatório será importado. Os demais permanecem no projeto original.' },
    'es-ES': { label: 'Informe a importar', choose: 'Seleccione un informe', note: 'Solo se importará un informe. Los demás permanecen en el proyecto original.' },
  }[language];
  const [reportOptions, setReportOptions] = useState<string[]>([]);
  const [selectedReport, setSelectedReport] = useState<string | undefined>();
  const [summary, setSummary] = useState<PbiProjectSummary | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [manualPath, setManualPath] = useState('');
  const [inspectedPath, setInspectedPath] = useState<string | null>(null);
  const [confirmed, setConfirmed] = useState(false);
  const [activeTab, setActiveTab] = useState<'overview' | 'measures' | 'pages' | 'm'>('overview');

  React.useEffect(() => {
    if (isOpen && initialPath && initialPath.trim()) {
      setManualPath(initialPath);
      void inspectPath(initialPath, initialReport || undefined);
    }
  }, [isOpen, initialPath, initialReport]);

  if (!isOpen) return null;

  const inspectPath = async (path: string, report?: string) => {
    setLoading(true);
    setError(null);
    setSummary(null);
    setInspectedPath(null);
    setConfirmed(false);
    try {
      setSelectedReport(undefined);
      const options = path.toLowerCase().endsWith('.pbip') ? await listPbipReports(path) : [];
      setReportOptions(options);
      if (options.length > 1 && (!report || !options.includes(report))) return;
      const choice = report || options[0];
      const res = await inspectPowerBiProject(path, choice);
      setSelectedReport(choice);
      setSummary(res);
      setInspectedPath(path);
      setActiveTab('overview');
    } catch (err: any) {
      setError(err?.message || String(err));
    } finally {
      setLoading(false);
    }
  };

  const handlePickNative = async () => {
    if (!isTauriRuntime()) {
      setError('Opening .pbip/.pbix files requires the Trigenys BI desktop application.');
      return;
    }
    const picked = await pickPowerBiFile();
    if (picked) {
      setManualPath(picked);
      await inspectPath(picked);
    }
  };

  const handleApplyToModel = async () => {
    if (!summary || !inspectedPath || inspectedPath !== manualPath.trim() || !confirmed || loading) return;
    const path = inspectedPath;
    setLoading(true);
    setError(null);
    try {
      const imported = path.toLowerCase().endsWith('.pbix')
        ? await openPbixFile(path)
        : await openPbipProject(path, selectedReport);
      applyImportedModel(imported, path);
    } catch (err: any) {
      setError(err?.message || String(err));
      setConfirmed(false);
    } finally {
      setLoading(false);
    }
  };

  const applyImportedModel = (summary: PbiProjectSummary, path: string) => {

    const loadedMap = new Map(
      (summary.loadedTables || []).map(lt => [lt.tableName.toLowerCase(), lt])
    );

    const mappedTables: Table[] = summary.tables.map((t, idx) => {
      const loaded = loadedMap.get(t.name.toLowerCase());
      // Calculation groups are metadata dimensions, not remote M data.
      const rows = t.calculationGroup && t.columns.length ? t.calculationGroup.items.map(item => ({
        [t.columns[0].name]: item.name,
        ...Object.fromEntries(t.columns.slice(1).filter(c=>c.name.toLowerCase()==='ordinal').map(c=>[c.name,item.ordinal??0])),
      })) : loaded?.rows || [];
      const colNamesFromLoaded = new Map(
        (loaded?.columns || []).map(lc => [lc.name.toLowerCase(), lc])
      );

      const cols = t.columns.map((c, cIdx) => ({
        id: `${t.name}_col_${cIdx}`,
        name: c.name,
        originalName: c.name,
        dataType: ((c.dataType as any) || colNamesFromLoaded.get(c.name.toLowerCase())?.dataType || 'text'),
        format: c.formatString || undefined,
        sortByColumn: c.sortByColumn || undefined,
        isHidden: c.isHidden,
        isCalculated: c.isCalculated,
        expression: c.expression || undefined,
      }));

      // Include any extra columns discovered during Excel/CSV load
      for (const lc of loaded?.columns || []) {
        if (!cols.some(c => c.name.toLowerCase() === lc.name.toLowerCase())) {
          cols.push({
            id: `${t.name}_col_${cols.length}`,
            name: lc.name,
            originalName: lc.originalName,
            dataType: (lc.dataType as any) || 'text',
            format: undefined,
            sortByColumn: undefined,
            isHidden: false,
            isCalculated: false,
            expression: undefined,
          });
        }
      }

      const mPartition = t.partitions.find(p => p.sourceType.toLowerCase() === 'm') || t.partitions[0];
      const sourcePathLower = (loaded?.sourcePath || '').toLowerCase();
      const sourceConfig = loaded?.sourcePath
        ? {
            type: (sourcePathLower.endsWith('.csv') || sourcePathLower.endsWith('.tsv')
              ? 'csv'
              : sourcePathLower.endsWith('.parquet')
              ? 'parquet'
              : sourcePathLower.endsWith('.json') || sourcePathLower.endsWith('.ndjson')
              ? 'json'
              : 'xlsx') as 'xlsx' | 'csv' | 'parquet' | 'json',
            filePath: loaded.sourcePath,
            sheetName: loaded.sheetName || undefined,
            mScript: mPartition?.expression || undefined,
            pbipRoot: summary.rootPath,
            lastRefreshedAt: new Date().toISOString(),
          }
        : mPartition?.sourceType
        ? {
            type: 'pbip' as const,
            mScript: mPartition.expression || undefined,
            pbipRoot: summary.rootPath,
            lastRefreshedAt: new Date().toISOString(),
          }
        : undefined;

      return {
        id: t.name,
        name: t.name,
        originalName: t.name,
        sourceConfig,
        isCalculated: t.isCalculated && !t.calculationGroup,
        expression: t.isCalculated && t.partitions.length===1 ? t.partitions.find(p=>p.sourceType.toLowerCase()==='calculated')?.expression : undefined,
        isHidden: t.isHidden,
        x: 80 + (idx % 3) * 280,
        y: 80 + Math.floor(idx / 3) * 240,
        columns: cols,
        rows,
        duckdbTable: loaded?.tableName,
        rowsTruncated: loaded?.truncated,
        totalRows: loaded?.totalRows,
        // v0.12 Frente A2: grupo de cálculo real do .pbip (TMDL padrão do
        // Power BI -- ver docs/TS_ONLY_INVENTORY.md §1, corrigido: isto
        // NÃO é algo exclusivo do projeto do Luis).
        calculationGroup: t.calculationGroup
          ? {
              precedence: t.calculationGroup.precedence,
              items: t.calculationGroup.items.map((it: { name: string; expression: string; ordinal?: number; formatStringExpression?: string | null }) => ({
                name: it.name,
                expression: it.expression,
                ordinal: it.ordinal,
                formatStringExpression: it.formatStringExpression || undefined,
              })),
            }
          : undefined,
      };
    });

    const mappedMeasures: Measure[] = summary.tables.flatMap(t =>
      t.measures.map((m, mIdx) => {
        const fs = m.formatString || '';
        const format: Measure['format'] = fs.includes('%')
          ? 'percentage'
          : fs.includes('$') || fs.includes('€') || fs.includes('R$')
          ? 'currency'
          : 'number';
        return {
          id: `pbi_m_${t.name}_${mIdx}`,
          name: m.name,
          tableName: t.name,
          tableId: t.name,
          formula: m.expression,
          format,
          formatString: m.formatString || undefined,
          displayFolder: m.displayFolder || undefined,
          description: m.description || undefined,
        };
      })
    );

    const mappedRelationships: Relationship[] = summary.relationships.map((r, idx) => ({
      id: `pbi_rel_${idx}`,
      fromTable: r.fromTable,
      fromColumn: r.fromColumn,
      toTable: r.toTable,
      toColumn: r.toColumn,
      cardinality: (r.cardinality as Relationship['cardinality']) || 'N:1',
      crossFilterDirection: r.crossFilterDirection === 'both' ? 'both' : 'single',
      securityFilterDirection: r.securityFilterDirection ?? 'single',
      isActive: r.isActive,
    }));

    const mappedPages: Page[] =
      summary.pages.length > 0
        ? summary.pages.map((p, pIdx) => ({
            id: p.id || `pbi_page_${pIdx + 1}`,
            name: p.name || `Página ${pIdx + 1}`,
            order: pIdx,
            isHidden: p.isHidden ?? false,
            tooltipPage: p.isTooltip ? { enabled: true } : undefined,
            canvasSize: {
              preset: 'custom',
              width: Math.round(p.width || 1280),
              height: Math.round(p.height || 720),
            },
            visuals: p.visuals.map((v, vIdx): Visual => {
              const vType = (v.visualType as VisualType) || 'column';
              const rectangle = vType === 'rectangle';
              const arrow = vType === 'arrow';
              const decoration = rectangle || arrow;
              const minW = decoration ? 1 : vType === 'action-button' ? 40 : 120;
              const minH = decoration ? 1 : vType === 'action-button' ? 32 : 70;
              return {
                id: v.id || `pbi_vis_${pIdx}_${vIdx}`,
                type: vType,
                title: v.title || `Visual ${vIdx + 1}`,
                x: Math.round(v.x),
                y: Math.round(v.y),
                w: Math.max(minW, Math.round(v.w)),
                h: Math.max(minH, Math.round(v.h)),
                ...(decoration ? { zIndex: rectangle ? 0 : 12 } : {}),
                dataConfig: {
                  tableId: decoration ? '' : v.tableHint || mappedTables[0]?.name || '',
                  xAxisField: v.categoryField || undefined,
                  legendField: v.legendField || undefined,
                  yAxisFields: v.valueFields.length > 0 ? v.valueFields : undefined,
                  ...drillConfigFromPbiMeta(v, vType),
                  aggregation: 'SUM',
                  ...(v.sortField && vType !== 'slicer' ? { sortField: v.sortField } : {}),
                  ...(v.sortOrder ? { sortOrder: v.sortOrder } : {}),
                  ...(vType === 'slicer'
                    ? {
                        slicerConfig: {
                          mode: v.slicerMode === 'tiles' ? 'tiles' : (v.slicerBetweenStart != null && v.slicerBetweenEnd != null) ? 'between' : v.slicerRelativeAnchor ? 'relative-date' : 'dropdown',
                          selectedValues: [],
                          ...(v.slicerBetweenStart != null && v.slicerBetweenEnd != null
                            ? { between: { start: v.slicerBetweenStart, end: v.slicerBetweenEnd } }
                            : {}),
                          ...(v.slicerRelativeAnchor && v.slicerRelativeCount != null && v.slicerRelativeUnit
                            ? {
                                relative: {
                                  anchor: v.slicerRelativeAnchor as 'last' | 'this' | 'next',
                                  count: v.slicerRelativeCount,
                                  unit: v.slicerRelativeUnit as 'days' | 'weeks' | 'months' | 'quarters' | 'years',
                                  includeToday: v.slicerRelativeIncludeToday ?? undefined,
                                },
                              }
                            : {}),
                          ...(v.slicerShowSearch != null ? { showSearch: v.slicerShowSearch } : {}),
                        },
                      }
                    : {}),
                },
                formatConfig: {
                  showTitle: !decoration && vType !== 'action-button' && vType !== 'textbox',
                  title: v.title,
                  showDataLabels: vType === 'pie' || vType === 'donut' || vType === 'funnel',
                  showLegend: true,
                  backgroundColor: v.backgroundColor || '#ffffff',
                  borderColor: rectangle ? undefined : v.borderColor || (arrow ? undefined : '#e2e8f0'),
                  borderRadius: decoration ? 0 : 8,
                  cardColumns: v.columnCount || undefined,
                  displayUnits: 'none',
                  colorBySign: true,
                  textContent: v.textContent || undefined,
                  actionType:
                    v.actionType === 'page-navigation' || v.actionType === 'back'
                      ? v.actionType
                      : undefined,
                  actionTargetPageId: v.actionTarget || undefined,
                  conditionalFormats: conditionalFormatsFromPbiMeta(v.conditionalFormats, v.id || `pbi_vis_${pIdx}_${vIdx}`),
                },
              };
            }),
          }))
        : [
            {
              id: 'page_1',
              name: 'Página 1',
              order: 0,
              visuals: [],
            },
          ];

    const importedFilters: Filter[] = [
      ...(summary.reportFilters || []).map((f, i): Filter => ({
        id: `pbi_report_flt_${i}`, level: 'report', tableId: f.table,
        column: f.column, operator: f.operator, value: f.values,
      })),
      ...summary.pages.flatMap((p,pIdx) => [
        ...(p.filters || []).map((f,fIdx): Filter => ({
          id: `pbi_flt_${pIdx}_${fIdx}`, level:'page', visualId:mappedPages[pIdx].id,
          tableId:f.table,column:f.column,operator:'in',value:f.values,
        })),
        ...p.visuals.flatMap((v,vIdx) => (v.filters || []).map((f,fIdx): Filter => ({
          id:`pbi_visual_flt_${pIdx}_${vIdx}_${fIdx}`,level:'visual',
          visualId:mappedPages[pIdx].visuals[vIdx].id,tableId:f.table,column:f.column,
          operator:'in',value:f.values,
        }))),
      ]),
    ];

    loadStateFromProject({
      version: String(CURRENT_ENGINE_VERSION),
      projectName: summary.projectName || projectName,
      sourcePbipPath: path || summary.rootPath || null,
      sourcePbipReport: summary.sourceType === 'pbip' ? selectedReport || null : null,
      tables: mappedTables,
      relationships: mappedRelationships,
      measures: mappedMeasures,
      pages: mappedPages,
      activePageId: resolveImportedActivePage(mappedPages, summary.activePageId),
      filters: importedFilters,
      bookmarks: [],
      dashboardTiles: [],
      goals: [],
      rlsRoles: (summary.roles || []).map((r, rIdx) => ({
        id: `pbi_role_${rIdx}_${r.name}`,
        name: r.name,
        rules: r.tablePermissions.map(p => ({ tableId: p.table, filterExpression: p.filterExpression })),
      })),
      whatIfParameters: [],
      calculationGroups: [],
      // v0.13 Frente B: UDF library round-trip, `definition/functions.tmdl`.
      // `params` comes back joined with `, ` from the raw TMDL text; split
      // it the same way the library UI does (top-level commas — a default
      // expression's internal commas aren't expected here since this is
      // a straight re-import, not hand-typed text).
      userDefinedFunctions: (summary.functions || []).map((f, fIdx) => ({
        id: `pbi_udf_${fIdx}_${f.name}`,
        name: f.name,
        parameters: f.params.split(',').map(p => p.trim()).filter(p => p.length > 0),
        body: f.body,
      })),
      theme: 'powerbi-light',
      updatedAt: new Date().toISOString(),
    });

    addRecentProject({
      id: JSON.stringify([summary.sourceType, path || summary.rootPath, selectedReport || null]),
      name: selectedReport ? `${summary.projectName} — ${selectedReport.replace(/\.Report$/i, '')}` : summary.projectName || projectName || 'Projeto Power BI',
      report: summary.sourceType === 'pbip' ? selectedReport : undefined,
      type: summary.sourceType === 'pbix' ? 'pbix' : 'pbip',
      path: path || summary.rootPath || undefined,
      openedAt: new Date().toISOString(),
    });
    if(summary.warnings.length){
      useBiStore.setState({refreshStatus:{type:'warning',message:summary.warnings.join(' · '),timestamp:new Date().toLocaleTimeString('pt-BR')}});
    }
    setShowWelcomeScreen(false);
    setActiveView('report');
    onLoaded?.();
    onClose();
  };

  const totalMeasures = summary?.tables.reduce((acc, t) => acc + t.measures.length, 0) || 0;
  const totalVisuals = summary?.pages.reduce((acc, p) => acc + p.visuals.length, 0) || 0;

  return createPortal(
    <div className="fixed inset-0 bg-black/60 z-[10000] flex items-center justify-center p-4">
      <div className="bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-800 rounded-2xl shadow-2xl max-w-4xl w-full p-6 text-xs flex flex-col max-h-[88vh] overflow-hidden">
        <div className="flex items-center justify-between pb-3 border-b border-slate-200 dark:border-slate-800">
          <div className="flex items-center gap-2.5">
            <div className="p-2 rounded-xl bg-amber-500 text-slate-950 font-bold">
              <FileCode2 className="w-4 h-4" />
            </div>
            <div>
              <h3 className="font-bold text-slate-900 dark:text-slate-100 text-sm">
                Abrir Projeto Power BI (.pbip / .pbix)
              </h3>
              <p className="text-[11px] text-slate-500 dark:text-slate-400">
                Preview model metadata, then explicitly import using the existing native engine.
              </p>
            </div>
          </div>
          <button
            onClick={onClose}
            disabled={loading}
            className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200 text-sm font-bold p-1 cursor-pointer"
          >
            ✕
          </button>
        </div>

        {/* File Picker Bar */}
        <div className="flex items-center gap-2 py-3 border-b border-slate-100 dark:border-slate-800">
          <button
            type="button"
            onClick={handlePickNative}
            disabled={loading}
            className="px-4 py-2 rounded-lg bg-amber-500 hover:bg-amber-400 text-slate-950 font-bold flex items-center gap-1.5 shadow-xs cursor-pointer shrink-0"
          >
            <Upload className="w-3.5 h-3.5" />
            <span>{loading ? 'Lendo...' : 'Selecionar .pbip ou .pbix'}</span>
          </button>
          <input
            type="text"
            value={manualPath}
            disabled={loading}
            onChange={(e) => {
              setManualPath(e.target.value);
              setReportOptions([]);
              setSelectedReport(undefined);
              setSummary(null);
              setInspectedPath(null);
              setConfirmed(false);
              setError(null);
            }}
            placeholder="/caminho/para/projeto.pbip ou relatorio.pbix"
            className="flex-1 bg-slate-50 dark:bg-slate-800 border border-slate-300 dark:border-slate-700 rounded-lg px-3 py-2 text-xs font-mono text-slate-800 dark:text-slate-100"
          />
          <button
            type="button"
            onClick={() => manualPath.trim() && inspectPath(manualPath.trim())}
            disabled={loading || !manualPath.trim()}
            className="px-3 py-2 rounded-lg bg-slate-800 hover:bg-slate-700 disabled:opacity-50 text-white font-semibold cursor-pointer"
          >
            Inspecionar
          </button>
        </div>

        {reportOptions.length > 1 && (
          <section className="mt-3 p-3 border rounded-lg space-y-2 border-slate-300 dark:border-slate-700">
            <label className="block font-semibold">{reportCopy.label}
              <select value={selectedReport || ''} disabled={loading} onChange={e => { if (e.target.value) void inspectPath(manualPath.trim(), e.target.value); }} className="block w-full mt-1 p-2 rounded border bg-white dark:bg-slate-800">
                <option value="">{reportCopy.choose}</option>
                {reportOptions.map(r => <option key={r} value={r}>{r}</option>)}
              </select>
            </label>
            <p>{reportCopy.note}</p>
          </section>
        )}

        {error && (
          <div className="mt-3 p-3 rounded-lg bg-red-50 dark:bg-red-950/50 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 font-medium">
            {error}
          </div>
        )}

        {/* Parsed Summary Content */}
        <div className="flex-1 overflow-y-auto mt-3 space-y-4">
          {!summary ? (
            <div className="py-12 text-center text-slate-400 dark:text-slate-500 space-y-2">
              <Layers className="w-10 h-10 mx-auto text-slate-300 dark:text-slate-700" />
              <p className="font-semibold text-slate-600 dark:text-slate-300">
                Selecione um arquivo .pbip (recomendado) ou .pbix
              </p>
              <p className="text-[11px] max-w-md mx-auto">
                Projects <strong>.pbip</strong> (TMDL + PBIR) can preserve model and report metadata. Import fidelity depends on supported features and accessible data sources. Review the preview before importing.
              </p>
            </div>
          ) : (
            <>
              {/* Stats cards */}
              <div className="grid grid-cols-4 gap-2">
                <div className="p-2.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700">
                  <div className="text-[10px] text-slate-500 uppercase font-semibold">Tabelas</div>
                  <div className="text-lg font-extrabold text-slate-900 dark:text-white flex items-center gap-1.5">
                    <TableIcon className="w-4 h-4 text-amber-500" />
                    {summary.tables.length}
                  </div>
                </div>
                <div className="p-2.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700">
                  <div className="text-[10px] text-slate-500 uppercase font-semibold">Relacionamentos</div>
                  <div className="text-lg font-extrabold text-slate-900 dark:text-white flex items-center gap-1.5">
                    <GitBranch className="w-4 h-4 text-blue-500" />
                    {summary.relationships.length}
                  </div>
                </div>
                <div className="p-2.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700">
                  <div className="text-[10px] text-slate-500 uppercase font-semibold">Medidas DAX</div>
                  <div className="text-lg font-extrabold text-slate-900 dark:text-white flex items-center gap-1.5">
                    <Sigma className="w-4 h-4 text-purple-500" />
                    {totalMeasures}
                  </div>
                </div>
                <div className="p-2.5 rounded-xl bg-slate-50 dark:bg-slate-800/70 border border-slate-200 dark:border-slate-700">
                  <div className="text-[10px] text-slate-500 uppercase font-semibold">Páginas / Visuais</div>
                  <div className="text-lg font-extrabold text-slate-900 dark:text-white flex items-center gap-1.5">
                    <LayoutGrid className="w-4 h-4 text-emerald-500" />
                    {summary.pages.length} / {totalVisuals}
                  </div>
                </div>
              </div>

              {summary.warnings.length > 0 && (
                <div className="p-3 rounded-xl bg-amber-50 dark:bg-amber-950/40 border border-amber-200 dark:border-amber-800 text-amber-900 dark:text-amber-200 space-y-1">
                  {summary.warnings.map((w, idx) => (
                    <div key={idx} className="flex items-start gap-2 text-[11px]">
                      <AlertTriangle className="w-3.5 h-3.5 text-amber-600 shrink-0 mt-0.5" />
                      <span>{formatPbipOmissionWarning(w, language, summary.pages)}</span>
                    </div>
                  ))}
                </div>
              )}

              <div className="p-3 rounded-xl border border-slate-300 dark:border-slate-700 space-y-2" role="status">
                <p className="font-bold">Migration preview — metadata only</p>
                <p>Data, calculations and visual fidelity have not been verified. DashCraft enhanced migration is not yet available in the desktop application.</p>
                <label className="flex items-start gap-2">
                  <input type="checkbox" checked={confirmed} disabled={loading} onChange={e => setConfirmed(e.target.checked)} />
                  <span>I understand that importing replaces the current project and may read the sources referenced by this file. I will verify the imported results before using them.</span>
                </label>
              </div>

              <DashcraftDiagnostics key={inspectedPath || ''} summary={summary} disabled={loading}/>
              {/* Sub-tabs */}
              <div className="flex gap-1.5 border-b border-slate-200 dark:border-slate-800 pb-2">
                {[
                  { id: 'overview', label: `Tabelas & Relações (${summary.tables.length})` },
                  { id: 'measures', label: `Medidas DAX (${totalMeasures})` },
                  { id: 'pages', label: `Páginas & Visuais (${summary.pages.length})` },
                  { id: 'm', label: `Power Query M (${summary.powerQueryScripts.length})` },
                ].map(tab => (
                  <button
                    key={tab.id}
                    type="button"
                    onClick={() => setActiveTab(tab.id as any)}
                    className={`px-3 py-1 rounded-lg font-semibold cursor-pointer ${
                      activeTab === tab.id
                        ? 'bg-slate-900 dark:bg-amber-500 text-white dark:text-slate-950'
                        : 'bg-slate-100 dark:bg-slate-800 text-slate-600 dark:text-slate-300'
                    }`}
                  >
                    {tab.label}
                  </button>
                ))}
              </div>

              {activeTab === 'overview' && (
                <div className="space-y-3">
                  {summary.tables.map(t => (
                    <div
                      key={t.name}
                      className="p-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/60 dark:bg-slate-800/40"
                    >
                      <div className="font-bold text-slate-900 dark:text-slate-100 flex items-center justify-between">
                        <span>{t.name}</span>
                        <span className="text-[10px] text-slate-500">
                          {t.columns.length} colunas • {t.measures.length} medidas
                          {(() => {
                            const lt = summary.loadedTables?.find(x => x.tableName.toLowerCase() === t.name.toLowerCase());
                            return lt ? ` • ${lt.totalRows.toLocaleString('pt-BR')} linhas no modelo` : '';
                          })()}
                        </span>
                      </div>
                      <div className="flex flex-wrap gap-1.5 mt-2">
                        {t.columns.map(c => (
                          <span
                            key={c.name}
                            className="px-2 py-0.5 rounded bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-[10px] font-mono"
                          >
                            {c.name} <span className="text-slate-400">({c.dataType})</span>
                          </span>
                        ))}
                      </div>
                    </div>
                  ))}
                  {summary.relationships.length > 0 && (
                    <div className="p-3 rounded-xl border border-slate-200 dark:border-slate-800">
                      <div className="font-bold mb-2">Relacionamentos</div>
                      <div className="space-y-1 font-mono text-[11px]">
                        {summary.relationships.map((r, i) => (
                          <div key={i} className="text-slate-700 dark:text-slate-300">
                            {r.fromTable}[{r.fromColumn}] → {r.toTable}[{r.toColumn}] ({r.cardinality}, {r.crossFilterDirection})
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {activeTab === 'measures' && (
                <div className="space-y-2">
                  {summary.tables.flatMap(t => t.measures).map((m, idx) => (
                    <div
                      key={idx}
                      className="p-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-800/40"
                    >
                      <div className="flex items-center justify-between font-bold text-slate-900 dark:text-slate-100">
                        <span>{m.name}</span>
                        <span className="text-[10px] text-slate-400">{m.tableName}</span>
                      </div>
                      <pre className="mt-1.5 p-2 rounded bg-slate-900 text-amber-300 font-mono text-[11px] overflow-x-auto">
                        {m.expression}
                      </pre>
                    </div>
                  ))}
                </div>
              )}

              {activeTab === 'pages' && (
                <div className="space-y-2">
                  {summary.pages.map(p => (
                    <div
                      key={p.id}
                      className="p-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-800/40"
                    >
                      <div className="font-bold text-slate-900 dark:text-slate-100 mb-1.5">
                        {p.name} ({Math.round(p.width)}x{Math.round(p.height)}) — {p.visuals.length} visuais
                      </div>
                      <div className="grid grid-cols-2 gap-1.5">
                        {p.visuals.map(v => (
                          <div
                            key={v.id}
                            className="p-2 rounded bg-white dark:bg-slate-900 border border-slate-200 dark:border-slate-700 text-[11px]"
                          >
                            <div className="font-semibold truncate">{v.title}</div>
                            <div className="text-[10px] text-slate-500">
                              {v.originalVisualType} → <strong className="text-amber-600">{v.visualType}</strong>
                            </div>
                          </div>
                        ))}
                      </div>
                    </div>
                  ))}
                </div>
              )}

              {activeTab === 'm' && (
                <div className="space-y-2">
                  {summary.powerQueryScripts.map((pq, idx) => (
                    <div key={idx} className="p-3 rounded-xl border border-slate-200 dark:border-slate-800">
                      <div className="font-bold mb-1">{pq.name}</div>
                      <pre className="p-2 rounded bg-slate-900 text-emerald-300 font-mono text-[11px] overflow-x-auto max-h-48">
                        {pq.script}
                      </pre>
                    </div>
                  ))}
                </div>
              )}
            </>
          )}
        </div>

        {/* Footer */}
        <div className="pt-3 mt-3 border-t border-slate-200 dark:border-slate-800 flex items-center justify-between">
          <span className="text-[11px] text-slate-500">
            {summary ? `Projeto: ${summary.projectName} (${summary.sourceType.toUpperCase()})` : 'Aguardando seleção de arquivo'}
          </span>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={onClose}
            disabled={loading}
              className="px-3 py-1.5 rounded-lg bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-300 font-semibold cursor-pointer"
            >
              Fechar
            </button>
            <button
              type="button"
              onClick={handleApplyToModel}
              disabled={!summary || !confirmed || loading || inspectedPath !== manualPath.trim()}
              className="px-4 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-700 disabled:opacity-40 text-white font-bold flex items-center gap-1.5 cursor-pointer"
            >
              <CheckCircle2 className="w-3.5 h-3.5" />
              <span>Import into Trigenys BI</span>
            </button>
          </div>
        </div>
      </div>
    </div>,
    document.body
  );
};
