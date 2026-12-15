import { StateCreator } from 'zustand';
import {
  Table,
  Column,
  TableSourceConfig,
  Relationship,
  Measure,
  RlsRole,
  WhatIfParameter,
  CalculationGroup,
  UserDefinedFunction,
} from '../../types/bi';
import { findActiveRelationshipConflict, activateRelationshipExclusive, checkRelationshipCardinality } from '../../lib/relationshipRules';
import { renameMeasureReferences } from '../../lib/model/dependencyGraph';
import { syncWhatIfWithModel } from '../../lib/migrations';
import {
  isTauriRuntime,
  setRlsRoles,
  setActiveRoles,
  setSimulatedUser,
  refreshTableNative,
  refreshPbipTables,
  dbRefreshImport,
} from '../../bridge/tauriBridge';
import { getSampleDatasets } from '../../data/sampleDatasets';
import { hasEtlQuery } from '../helpers/etlQuery';
import { etlRefreshBatch, etlCancelBatch } from '../../services/etl/etlClient';
import { withTimeout, REFRESH_ALL_CEILING_MS } from '../helpers/async';
import { rewriteTableRefsInDax } from '../helpers/daxRefs';
import { mergeRefreshedColumns, nativePayloadToColumns, inferColumnsFromJsonRows } from '../helpers/tableData';
import { pushModelToRustAsync } from '../rustSync';
import { UdfManager } from '../../lib/model/udfManager';
import { BiState, ModelSlice } from '../types';

const initialWhatIf: WhatIfParameter[] = [
  {
    id: 'p_reajuste_preco',
    name: 'Reajuste Médio de Preço (%)',
    min: -20,
    max: 30,
    step: 1,
    defaultValue: 0,
    currentValue: 0,
    unit: '%',
  },
  {
    id: 'p_meta_crescimento',
    name: 'Crescimento de Volume Projetado (%)',
    min: -15,
    max: 50,
    step: 5,
    defaultValue: 10,
    currentValue: 10,
    unit: '%',
  },
];

export const createModelSlice: StateCreator<BiState, [], [], ModelSlice> = (set, get) => {
  const initialData = getSampleDatasets();
  const initialSynced = syncWhatIfWithModel(initialWhatIf, initialData.tables, initialData.measures);

  return {
  tables: initialSynced.tables,
  relationships: initialData.relationships,
  measures: initialSynced.measures,

  setTables: (tables) => {
    set(s => ({ tables, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(tables, get().relationships, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  addTable: (table) => {
    const newTables = [...get().tables, table];
    set(s => ({ tables: newTables, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(newTables, get().relationships, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  addTables: (newTbls) => {
    const newTables = [...get().tables, ...newTbls];
    set(s => ({ tables: newTables, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(newTables, get().relationships, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  updateTable: (id, partial, opts) => {
    const newTables = get().tables.map(t => (t.id === id ? { ...t, ...partial } : t));
    set(s => ({ tables: newTables, dataVersion: s.dataVersion + 1 }));
    const updated = newTables.find(t => t.id === id);
    if (opts?.skipSync) return;
    pushModelToRustAsync(newTables, get().relationships, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  deleteTable: (id) => {
    const target = get().tables.find(t => t.id === id || t.name === id);
    const matchNames = new Set([id, target?.id, target?.name].filter(Boolean) as string[]);
    const newTables = get().tables.filter(t => !matchNames.has(t.id) && !matchNames.has(t.name));
    const newRels = get().relationships.filter(
      r => !matchNames.has(r.fromTable) && !matchNames.has(r.toTable)
    );
    set(s => ({ tables: newTables, relationships: newRels, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(newTables, newRels, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  renameTable: (tableId, newName) => {
    const trimmed = newName.trim();
    if (!trimmed) {
      return { ok: false, error: 'O nome da tabela não pode ficar em branco.' };
    }
    const target = get().tables.find(t => t.id === tableId || t.name === tableId);
    if (!target) {
      return { ok: false, error: 'Tabela não encontrada no modelo.' };
    }
    const oldNames = Array.from(new Set([target.id, target.name]));
    const collision = get().tables.some(
      t => t.id !== target.id && (t.name.toLowerCase() === trimmed.toLowerCase() || t.id.toLowerCase() === trimmed.toLowerCase())
    );
    if (collision) {
      return { ok: false, error: `Já existe outra tabela chamada "${trimmed}".` };
    }

    const isOldMatch = (ref?: string | null) =>
      !!ref && oldNames.some(o => o.toLowerCase() === ref.toLowerCase());

    const renameQualifiedField = (field?: string) => {
      if (!field) return field;
      for (const o of oldNames) {
        if (field.toLowerCase().startsWith(`${o.toLowerCase()}.`)) {
          return `${trimmed}${field.slice(o.length)}`;
        }
      }
      return field;
    };

    const newTables = get().tables.map(t =>
      t.id === target.id
        ? {
            ...t,
            id: trimmed,
            name: trimmed,
          }
        : t
    );

    const newRels = get().relationships.map(r => ({
      ...r,
      fromTable: isOldMatch(r.fromTable) ? trimmed : r.fromTable,
      toTable: isOldMatch(r.toTable) ? trimmed : r.toTable,
    }));

    const newMeasures = get().measures.map(m => ({
      ...m,
      tableName: isOldMatch(m.tableName) ? trimmed : m.tableName,
      tableId: isOldMatch(m.tableId) ? trimmed : m.tableId,
      formula: rewriteTableRefsInDax(m.formula, oldNames, trimmed),
    }));

    const newPages = get().pages.map(p => ({
      ...p,
      visuals: p.visuals.map(v => {
        const dc = v.dataConfig;
        const updatedDc = {
          ...dc,
          tableId: isOldMatch(dc.tableId) ? trimmed : dc.tableId,
          xAxisField: renameQualifiedField(dc.xAxisField),
          legendField: renameQualifiedField(dc.legendField),
          sortField: renameQualifiedField(dc.sortField),
          yAxisFields: dc.yAxisFields?.map(f => renameQualifiedField(f) || f),
          drillFields: dc.drillFields?.map(f => renameQualifiedField(f) || f),
          tooltipFields: dc.tooltipFields?.map(f => renameQualifiedField(f) || f),
        };
        return { ...v, dataConfig: updatedDc };
      }),
    }));

    const newFilters = get().filters.map(f => ({
      ...f,
      tableId: isOldMatch(f.tableId) ? trimmed : f.tableId,
    }));

    const newRlsRoles = get().rlsRoles.map(role => ({
      ...role,
      rules: role.rules.map(rule => ({
        ...rule,
        tableId: isOldMatch(rule.tableId) ? trimmed : rule.tableId,
      })),
    }));

    const nextSteps = { ...get().appliedSteps };
    if (nextSteps[target.id] && target.id !== trimmed) {
      nextSteps[trimmed] = nextSteps[target.id];
      delete nextSteps[target.id];
    }

    set(s => ({
      tables: newTables,
      relationships: newRels,
      measures: newMeasures,
      pages: newPages,
      filters: newFilters,
      rlsRoles: newRlsRoles,
      appliedSteps: nextSteps,
      dataVersion: s.dataVersion + 1,
    }));

    const renamedTable = newTables.find(t => t.id === trimmed);
    pushModelToRustAsync(newTables, newRels, newMeasures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );

    return { ok: true };
  },

  replaceTableData: (targetTableId, newColumns, newRows, newSourceConfig, meta, opts) => {
    const target = get().tables.find(
      t =>
        t.id === targetTableId ||
        t.name === targetTableId ||
        t.name.toLowerCase() === targetTableId.toLowerCase()
    );
    if (!target) return false;

    const mergedColumns = mergeRefreshedColumns(newColumns, target.columns, target.id);
    const nowIso = new Date().toISOString();
    const updatedSourceConfig: TableSourceConfig | undefined = newSourceConfig
      ? {
          ...target.sourceConfig,
          ...newSourceConfig,
          lastRefreshedAt: nowIso,
        }
      : target.sourceConfig
      ? {
          ...target.sourceConfig,
          lastRefreshedAt: nowIso,
        }
      : undefined;

    const newTables = get().tables.map(t =>
      t.id === target.id
        ? {
            ...t,
            columns: mergedColumns,
            rows: newRows,
            sourceConfig: updatedSourceConfig,
            duckdbTable: meta?.duckdbTable ?? t.duckdbTable,
            rowsTruncated: meta?.rowsTruncated ?? t.rowsTruncated,
            totalRows: meta?.totalRows ?? t.totalRows,
          }
        : t
    );

    set(s => ({ tables: newTables, dataVersion: s.dataVersion + 1 }));
    const updatedTable = newTables.find(t => t.id === target.id);
    if (opts?.skipSync) return true;
    pushModelToRustAsync(newTables, get().relationships, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
    return true;
  },

  refreshTable: async (tableId) => {
    const target = get().tables.find(t => t.id === tableId || t.name === tableId);
    if (!target) {
      return { ok: false, message: 'Tabela não encontrada no modelo.' };
    }

    set({ isRefreshingData: true });
    const nowTime = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
    try {
      const sc = target.sourceConfig;
      // Tabela com consulta do Power Query: as etapas editadas mandam. O
      // interpretador M antigo e o recarregamento do .pbip as descartariam.
      if (hasEtlQuery(get().appliedSteps[target.id])) {
        await get().refreshEtlTable(target.id, { skipSync: true });
        await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
        set(s => ({
          dataVersion: s.dataVersion + 1,
          refreshStatus: { type: 'success', message: `Tabela "${target.name}" atualizada pela consulta do Power Query.`, timestamp: nowTime },
        }));
        return { ok: true, message: `Tabela "${target.name}" atualizada.` };
      }
      if (sc?.type === 'db' && sc.db && isTauriRuntime()) {
        const dbConfig = sc.db;
        const payload = await withTimeout(dbRefreshImport(
          dbConfig.config as any,
          dbConfig.credentialKey,
          dbConfig.source,
          target.name
        ), 'Banco de dados');
        const cols = nativePayloadToColumns(payload, target.id);
        get().replaceTableData(target.id, cols, payload.rows, {
          ...sc,
          lastRefreshedAt: new Date().toISOString(),
        }, {
          duckdbTable: payload.tableName,
          rowsTruncated: payload.truncated,
          totalRows: payload.totalRows,
        }, { skipSync: true });
        await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
        set(s => ({
          dataVersion: s.dataVersion + 1,
          refreshStatus: {
            type: 'success',
            message: `Tabela "${target.name}" atualizada via banco de dados (${payload.totalRows.toLocaleString('pt-BR')} linhas no modelo).`,
            timestamp: nowTime,
          },
        }));
        return { ok: true, message: `Tabela "${target.name}" atualizada.` };
      }

      if (sc?.type === 'rest' && sc.url) {
        const resp = await fetch(sc.url);
        if (!resp.ok) throw new Error(`HTTP ${resp.status} ao consultar ${sc.url}`);
        const json = await resp.json();
        const rows: Record<string, any>[] = Array.isArray(json)
          ? json
          : Array.isArray((json as any)?.data)
          ? (json as any).data
          : (Object.values(json || {}).find(v => Array.isArray(v)) as Record<string, any>[]) || [];
        const cols = inferColumnsFromJsonRows(rows, target.id);
        get().replaceTableData(target.id, cols.length > 0 ? cols : target.columns, rows, {
          ...sc,
          lastRefreshedAt: new Date().toISOString(),
        }, undefined, { skipSync: true });
        await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
        set(s => ({
          dataVersion: s.dataVersion + 1,
          refreshStatus: {
            type: 'success',
            message: `Tabela "${target.name}" atualizada via REST (${rows.length.toLocaleString('pt-BR')} linhas).`,
            timestamp: nowTime,
          },
        }));
        return { ok: true, message: `Tabela "${target.name}" atualizada.` };
      }

      if (isTauriRuntime() && sc?.filePath && sc.type !== 'sample') {
        const payload = await withTimeout(refreshTableNative({
          tableName: target.name,
          sourceType: sc.type,
          filePath: sc.filePath,
          sheetName: sc.sheetName,
          mScript: sc.mScript,
          pbipRoot: sc.pbipRoot || get().sourcePbipPath || undefined,
        }), 'Arquivo fonte');
        const cols = nativePayloadToColumns(payload, target.id);
        get().replaceTableData(target.id, cols, payload.rows, {
          ...sc,
          filePath: payload.sourcePath || sc.filePath,
          sheetName: payload.sheetName || sc.sheetName,
          lastRefreshedAt: new Date().toISOString(),
        }, {
          duckdbTable: payload.tableName,
          rowsTruncated: payload.truncated,
          totalRows: payload.totalRows,
        }, { skipSync: true });
        await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
        set(s => ({
          dataVersion: s.dataVersion + 1,
          refreshStatus: {
            type: 'success',
            message: `Tabela "${target.name}" atualizada (${payload.totalRows.toLocaleString('pt-BR')} linhas no modelo).`,
            timestamp: nowTime,
          },
        }));
        return { ok: true, message: `Tabela "${target.name}" atualizada.` };
      }

      if (isTauriRuntime() && get().sourcePbipPath) {
        const pbipRes = await withTimeout(refreshPbipTables(get().sourcePbipPath!, get().sourcePbipReport || undefined), 'Projeto .pbip');
        const matched = pbipRes.loadedTables.find(
          lt =>
            lt.tableName.toLowerCase() === target.name.toLowerCase() ||
            lt.tableName.toLowerCase() === target.originalName.toLowerCase()
        );
        if (matched) {
          const cols = nativePayloadToColumns(matched, target.id);
          get().replaceTableData(target.id, cols, matched.rows, {
            type: matched.sourcePath?.toLowerCase().endsWith('.csv') ? 'csv' : 'xlsx',
            filePath: matched.sourcePath || sc?.filePath,
            sheetName: matched.sheetName || sc?.sheetName,
            mScript: sc?.mScript,
            pbipRoot: sc?.pbipRoot || get().sourcePbipPath || undefined,
          }, {
            duckdbTable: matched.tableName,
            rowsTruncated: matched.truncated,
            totalRows: matched.totalRows,
          }, { skipSync: true });
          await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
          set(s => ({
            dataVersion: s.dataVersion + 1,
            refreshStatus: {
              type: 'success',
              message: `Tabela "${target.name}" atualizada do projeto .pbip (${matched.totalRows.toLocaleString('pt-BR')} linhas no modelo).`,
              timestamp: nowTime,
            },
          }));
          return { ok: true, message: `Tabela "${target.name}" atualizada.` };
        }
      }

      const warnMsg = `Tabela "${target.name}" não possui arquivo/URL vinculado. Use "Substituir dados" no painel Campos para vincular.`;
      set({
        refreshStatus: {
          type: 'warning',
          message: warnMsg,
          timestamp: nowTime,
        },
      });
      return { ok: false, message: warnMsg };
    } catch (err: any) {
      const msg = err?.message || String(err);
      set({
        refreshStatus: {
          type: 'error',
          message: `Erro ao atualizar "${target.name}": ${msg}`,
          timestamp: nowTime,
        },
      });
      return { ok: false, message: msg };
    } finally {
      set({ isRefreshingData: false });
    }
  },

  refreshAllData: async () => {
    if (get().isRefreshingData) return { refreshedTables: [], warnings: [], error: 'refresh-in-progress' };
    if (get().activeRole) return { refreshedTables: [], warnings: [], error: 'refresh-disabled-in-role-view' };
    let nativeBatchInFlight = false;
    // v0.12.1 (rede de segurança extra — ver `REFRESH_ALL_CEILING_MS`): a
    // função real roda numa closure `runRefreshAll`; o `Promise.race` com o
    // teto global garante que o botão "Atualizar" NUNCA fica preso além de
    // ~2 min e que `isRefreshingData` sempre volta a `false`, mesmo se
    // a execução real (que continua em segundo plano até terminar sozinha)
    // demorar mais que isso por alguma fonte externa lenta.
    //
    // `currentStep` (v0.12.1 rodada 2): a etapa (tabela/passo) em curso no
    // momento em que o teto global dispara, para o erro dizer QUEM travou
    // em vez de um "algo deu errado" genérico.
    const currentStep = { label: 'iniciando' };
    const runRefreshAll = async (): Promise<{ refreshedTables: string[]; warnings: string[]; error?: string }> => {
    set({ isRefreshingData: true });
    const nowTime = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
    const refreshedTables: string[] = [];
    const warnings: string[] = [];

    try {
      const currentTables = get().tables;
      const pbipPath = get().sourcePbipPath;
      const pbipReport = get().sourcePbipReport;

      // Persisted Power Query queries are one native transaction. Never
      // fall back to per-table refresh after failure or a partial response.
      const etlTables = currentTables.flatMap(tbl => {
        const query = get().appliedSteps[tbl.id];
        return hasEtlQuery(query) ? [{ tbl, query }] : [];
      });
      const etlTableIds = new Set(etlTables.map(x => x.tbl.id));
      if(etlTables.length && currentTables.some(t=>!etlTableIds.has(t.id)&&t.sourceConfig&&(t.sourceConfig.type==='db'||t.sourceConfig.type==='rest'||!!t.sourceConfig.filePath))){
        warnings.push('Atualização mista: apenas o lote Power Query usa transação global; outras fontes são independentes.');
      }
      if (etlTables.length) {
        currentStep.label = 'Power Query (transação de todas as consultas)';
        const roots = new Set(etlTables.map(({tbl}) => tbl.sourceConfig?.pbipRoot || pbipPath || undefined));
        const normalized = (name:string) => name.toLowerCase();
        if (roots.size > 1 || etlTables.some(({tbl,query}) => normalized(query.name) !== normalized(tbl.originalName || tbl.name))) {
          throw new Error('Consultas com destinos ou projetos divergentes: atualização transacional recusada.');
        }
        nativeBatchInFlight = true;
        try {
          const payloads = await etlRefreshBatch({ queries: etlTables.map(x=>x.query), pbipRoot: [...roots][0] });
          const byName = new Map(payloads.map(p=>[normalized(p.tableName),p]));
          if (payloads.length !== etlTables.length || byName.size !== etlTables.length ||
              etlTables.some(({query})=>!byName.has(normalized(query.name)))) {
            throw new Error('Resposta transacional inconsistente; reabra o projeto antes de atualizar novamente.');
          }
          // Publish all committed results together; preserve column IDs and
          // metadata via the existing merge helper. One final native sync.
          const updates = new Map(etlTables.map(({tbl,query})=>[tbl.id,{query,payload:byName.get(normalized(query.name))!}]));
          set(state => ({
            tables: state.tables.map(tbl=>{
              const update=updates.get(tbl.id); if(!update)return tbl;
              const p=update.payload;
              return {...tbl,columns:mergeRefreshedColumns(nativePayloadToColumns(p as Parameters<typeof nativePayloadToColumns>[0],tbl.id),tbl.columns,tbl.id),
                rows:p.rows,duckdbTable:p.tableName,rowsTruncated:!!p.truncated,totalRows:p.totalRows,
                sourceConfig:tbl.sourceConfig?{...tbl.sourceConfig,lastRefreshedAt:new Date().toISOString()}:undefined};
            }),
            appliedQuerySnapshot:{...state.appliedQuerySnapshot,...Object.fromEntries(etlTables.map(({tbl,query})=>[tbl.id,query]))},
            dataVersion:state.dataVersion+1,
          }));
          refreshedTables.push(...etlTables.map(({tbl})=>tbl.name));
        } finally { nativeBatchInFlight=false; }
      }

      for (const tbl of currentTables) {
        const sc = tbl.sourceConfig;
        if (!sc || etlTableIds.has(tbl.id)) continue;

        if (sc.type === 'db' && sc.db && isTauriRuntime()) {
          currentStep.label = `banco de dados de "${tbl.name}"`;
          try {
            const dbConfig = sc.db;
            const payload = await withTimeout(dbRefreshImport(
              dbConfig.config as any,
              dbConfig.credentialKey,
              dbConfig.source,
              tbl.name
            ), 'Banco de dados');
            const cols = nativePayloadToColumns(payload, tbl.id);
            get().replaceTableData(tbl.id, cols, payload.rows, {
              ...sc,
              lastRefreshedAt: new Date().toISOString(),
            }, undefined, { skipSync: true });
            refreshedTables.push(tbl.name);
          } catch (err: any) {
            warnings.push(`${tbl.name}: ${err?.message || String(err)}`);
          }
        } else if (sc.type === 'rest' && sc.url) {
          currentStep.label = `REST de "${tbl.name}"`;
          try {
            const resp = await fetch(sc.url);
            if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
            const json = await resp.json();
            const rows: Record<string, any>[] = Array.isArray(json)
              ? json
              : Array.isArray((json as any)?.data)
              ? (json as any).data
              : (Object.values(json || {}).find(v => Array.isArray(v)) as Record<string, any>[]) || [];
            const cols = inferColumnsFromJsonRows(rows, tbl.id);
            get().replaceTableData(tbl.id, cols.length > 0 ? cols : tbl.columns, rows, sc, undefined, { skipSync: true });
            refreshedTables.push(tbl.name);
          } catch (err: any) {
            warnings.push(`${tbl.name}: ${err?.message || String(err)}`);
          }
        } else if (isTauriRuntime() && sc.filePath && sc.type !== 'sample') {
          currentStep.label = `arquivo fonte de "${tbl.name}"`;
          try {
            const payload = await withTimeout(refreshTableNative({
              tableName: tbl.name,
              sourceType: sc.type,
              filePath: sc.filePath,
              sheetName: sc.sheetName,
              mScript: sc.mScript,
              pbipRoot: sc.pbipRoot || pbipPath || undefined,
            }), 'Arquivo fonte');
            const cols = nativePayloadToColumns(payload, tbl.id);
            get().replaceTableData(tbl.id, cols, payload.rows, {
              ...sc,
              filePath: payload.sourcePath || sc.filePath,
              sheetName: payload.sheetName || sc.sheetName,
            }, undefined, { skipSync: true });
            refreshedTables.push(tbl.name);
          } catch (err: any) {
            warnings.push(`${tbl.name}: ${err?.message || String(err)}`);
          }
        }
      }

      // Refresh remaining PBIP tables if project came from a .pbip file
      if (isTauriRuntime() && pbipPath && etlTableIds.size === 0) {
        currentStep.label = 'projeto .pbip (tabelas restantes)';
        try {
          const pbipRes = await withTimeout(refreshPbipTables(pbipPath, pbipReport || undefined), 'Projeto .pbip');
          for (const warn of pbipRes.warnings) {
            warnings.push(warn);
          }
          for (const lt of pbipRes.loadedTables) {
            const match = get().tables.find(
              t =>
                !refreshedTables.includes(t.name) &&
                (t.name.toLowerCase() === lt.tableName.toLowerCase() ||
                  t.originalName.toLowerCase() === lt.tableName.toLowerCase())
            );
            if (match) {
              const cols = nativePayloadToColumns(lt, match.id);
              const lowerPath = (lt.sourcePath || '').toLowerCase();
              const detectedType = lowerPath.endsWith('.csv')
                ? 'csv'
                : lowerPath.endsWith('.parquet')
                ? 'parquet'
                : lowerPath.endsWith('.json')
                ? 'json'
                : lt.sourcePath
                ? 'xlsx'
                : 'pbip';
              get().replaceTableData(match.id, cols, lt.rows, {
                type: detectedType,
                filePath: lt.sourcePath || match.sourceConfig?.filePath,
                sheetName: lt.sheetName || match.sourceConfig?.sheetName,
                mScript: match.sourceConfig?.mScript,
                pbipRoot: pbipPath,
              }, undefined, { skipSync: true });
              refreshedTables.push(match.name);
            }
          }
        } catch (err: any) {
          warnings.push(`.pbip: ${err?.message || String(err)}`);
        }
      }

      if (pbipPath && etlTableIds.size && currentTables.some(t=>!etlTableIds.has(t.id)&&t.sourceConfig?.type==='pbip'&&!refreshedTables.includes(t.name))) {
        warnings.push('Tabelas PBIP restantes não atualizadas: reimportação global bloqueada para preservar as consultas Power Query.');
      }

      // Always re-sync model schema & DuckDB and bump dataVersion so visuals recalculate cleanly
      currentStep.label = 'sincronizar modelo com o Rust (passo final, único por atualização)';
      const latestTables = get().tables;
      const latestRels = get().relationships;
      const latestMeasures = get().measures;
      await withTimeout(pushModelToRustAsync(latestTables, latestRels, latestMeasures), 'Sincronizar modelo');
      set(s => ({ dataVersion: s.dataVersion + 1 }));

      if (refreshedTables.length > 0 && warnings.length === 0) {
        set({
          refreshStatus: {
            type: 'success',
            message: `${refreshedTables.length} tabela(s) atualizada(s): ${refreshedTables.join(', ')}.`,
            timestamp: nowTime,
          },
        });
      } else if (refreshedTables.length > 0 && warnings.length > 0) {
        set({
          refreshStatus: {
            type: 'warning',
            message: `${refreshedTables.length} atualizada(s), com ${warnings.length} aviso(s): ${warnings[0]}`,
            timestamp: nowTime,
          },
        });
      } else if (warnings.length > 0) {
        set({
          refreshStatus: {
            type: 'warning',
            message: `Nenhuma tabela externa atualizada: ${warnings[0]}`,
            timestamp: nowTime,
          },
        });
      } else {
        set({
          refreshStatus: {
            type: 'success',
            message: 'Modelo recalculado. Para reimportar arquivos, vincule a fonte ou substitua a tabela no painel Campos.',
            timestamp: nowTime,
          },
        });
      }

      return { refreshedTables, warnings };
    } catch (err: any) {
      const msg = err?.message || String(err);
      set({
        refreshStatus: {
          type: 'error',
          message: `Erro ao atualizar dados: ${msg}`,
          timestamp: nowTime,
        },
      });
      return { refreshedTables, warnings, error: msg };
    } finally {
      set({ isRefreshingData: false });
    }
    };

    let ceilingTimer: ReturnType<typeof setTimeout> | undefined;
    const ceiling = new Promise<{ refreshedTables: string[]; warnings: string[]; error?: string }>(resolve => {
      ceilingTimer = setTimeout(() => {
        if (nativeBatchInFlight) {
          set({ refreshStatus: { type:'warning', message:'Tempo máximo atingido. Solicitando cancelamento seguro da transação.', timestamp:new Date().toLocaleTimeString('pt-BR') } });
          void etlCancelBatch().catch(()=>false);
          return;
        }
        set({
          isRefreshingData: false,
          refreshStatus: {
            type: 'error',
            message: `Atualização excedeu o tempo máximo (${Math.round(REFRESH_ALL_CEILING_MS / 60_000)} min) e foi interrompida pela interface na etapa "${currentStep.label}". Os dados já atualizados até agora foram mantidos; tente atualizar de novo ou verifique essa fonte/tabela especificamente.`,
            timestamp: new Date().toLocaleTimeString('pt-BR'),
          },
        });
        resolve({ refreshedTables: [], warnings: [`Atualização interrompida pelo teto global de tempo na etapa "${currentStep.label}".`], error: 'global-timeout' });
      }, REFRESH_ALL_CEILING_MS);
    });

    return Promise.race([runRefreshAll(), ceiling]).finally(() => {
      if (ceilingTimer) clearTimeout(ceilingTimer);
    });
  },

  duplicateTable: (id) => {
    const orig = get().tables.find(t => t.id === id || t.name === id);
    if (!orig) return undefined;
    const baseName = orig.name;
    const newName = `${baseName}_Copia`;
    const newId = `${orig.id}_copia_${Math.random().toString(36).substring(2, 6)}`;
    const duplicated: Table = {
      id: newId,
      name: newName,
      originalName: orig.originalName || orig.name,
      columns: orig.columns.map(c => ({
        ...c,
        id: 'c_' + Math.random().toString(36).substring(2, 6),
      })),
      rows: orig.rows.map(r => ({ ...r })),
    };
    get().addTable(duplicated);
    const existingQuery = get().appliedSteps[orig.id];
    if (existingQuery) {
      set({
        appliedSteps: {
          ...get().appliedSteps,
          [newId]: { ...existingQuery, name: newName, steps: existingQuery.steps.map(s => ({ ...s })) },
        },
      });
    }
    return duplicated;
  },

  addRelationship: (rel) => {
    // Bug #3b (v0.12-D): o Power BI só permite UM relacionamento ATIVO
    // por par de tabelas. Um segundo nasce INATIVO (linha tracejada),
    // nunca bloqueado — o usuário ainda pode ativá-lo depois (e aí o
    // outro desativa, ver `activateRelationship`).
    const conflict = rel.isActive ? findActiveRelationshipConflict(get().relationships, get().tables, rel) : undefined;
    const toAdd: Relationship = conflict ? { ...rel, isActive: false } : rel;
    const newRels = [...get().relationships, toAdd];
    set(s => ({ relationships: newRels, dataVersion: s.dataVersion + 1 }));
    if (conflict) {
      get().setRefreshStatus({
        type: 'warning',
        message: `Já existe um relacionamento ativo entre ${conflict.fromTable} e ${conflict.toTable} (${conflict.fromColumn} → ${conflict.toColumn}). O novo relacionamento foi criado INATIVO — use USERELATIONSHIP() no DAX ou ative-o na lista abaixo (isso desativa o outro).`,
        timestamp: new Date().toLocaleTimeString('pt-BR'),
      });
    }
    pushModelToRustAsync(get().tables, newRels, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  deleteRelationship: (id) => {
    const newRels = get().relationships.filter(r => r.id !== id);
    set(s => ({ relationships: newRels, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(get().tables, newRels, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  updateRelationship: (id, partial, opts) => {
    const existing = get().relationships.find(r => r.id === id);
    if (!existing) {
      return { ok: false, message: 'Relacionamento não encontrado.' };
    }
    const candidate: Relationship = { ...existing, ...partial };

    // v0.12.1 (fix do bug novo do Luis): valida a cardinalidade contra a
    // unicidade real dos dados ANTES de tocar no estado — nunca salva (nem
    // sincroniza com o Rust) uma escolha inválida em silêncio. `force`
    // deixa o usuário confirmar mesmo assim (fica marcado como inválido na
    // Visão de Modelo, nunca invertido por baixo dos panos).
    if (!opts?.force) {
      const fromTbl = get().tables.find(t => t.id === candidate.fromTable || t.name === candidate.fromTable);
      const toTbl = get().tables.find(t => t.id === candidate.toTable || t.name === candidate.toTable);
      const validity = checkRelationshipCardinality(fromTbl, candidate.fromColumn, toTbl, candidate.toColumn, candidate.cardinality);
      if (!validity.valid) {
        return { ok: false, message: validity.message, suggested: validity.suggested };
      }
    }

    // Mesma exclusividade de par ativo que `addRelationship`: só um
    // relacionamento ATIVO por par de tabelas.
    const conflict = candidate.isActive
      ? findActiveRelationshipConflict(get().relationships, get().tables, candidate)
      : undefined;
    const finalRel: Relationship = conflict ? { ...candidate, isActive: false } : candidate;

    const newRels = get().relationships.map(r => (r.id === id ? finalRel : r));
    set(s => ({ relationships: newRels, dataVersion: s.dataVersion + 1 }));
    if (conflict) {
      get().setRefreshStatus({
        type: 'warning',
        message: `Já existe um relacionamento ativo entre ${conflict.fromTable} e ${conflict.toTable} (${conflict.fromColumn} → ${conflict.toColumn}). Este relacionamento foi salvo INATIVO — ative-o na lista abaixo (isso desativa o outro).`,
        timestamp: new Date().toLocaleTimeString('pt-BR'),
      });
    }
    // Uma ÚNICA chamada de sync por edição — nunca um laço: `addRelationship`/
    // `deleteRelationship`/`activateRelationship` seguem o mesmo padrão (uma
    // chamada fire-and-forget que só reage ao próprio `onSynced`, nunca a um
    // subscribe/effect que observe `relationships` e reaplique a edição).
    pushModelToRustAsync(get().tables, newRels, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
    return { ok: true };
  },

  activateRelationship: (id) => {
    const newRels = activateRelationshipExclusive(get().relationships, get().tables, id);
    set(s => ({ relationships: newRels, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(get().tables, newRels, get().measures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  addMeasure: (measure) => {
    const newMeasures = [...get().measures, measure];
    set(s => ({ measures: newMeasures, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(get().tables, get().relationships, newMeasures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  updateMeasure: (id, partial) => {
    const target = get().measures.find(m => m.id === id);
    if (target && partial.name && partial.name.trim() !== target.name.trim()) {
      const oldName = target.name.trim();
      const newName = partial.name.trim();
      const allVisuals = get().pages.flatMap(p => p.visuals);
      const { updatedMeasures, updatedVisuals } = renameMeasureReferences(oldName, newName, get().measures, allVisuals);
      const finalMeasures = updatedMeasures.map(m => (m.id === id ? { ...m, ...partial, name: newName } : m));

      const updatedPages = get().pages.map(p => ({
        ...p,
        visuals: p.visuals.map(v => updatedVisuals.find(uv => uv.id === v.id) || v),
      }));

      set(s => ({ measures: finalMeasures, pages: updatedPages, dataVersion: s.dataVersion + 1 }));
      pushModelToRustAsync(get().tables, get().relationships, finalMeasures, () =>
        set(s => ({ dataVersion: s.dataVersion + 1 }))
      );
      return;
    }

    const newMeasures = get().measures.map(m => (m.id === id ? { ...m, ...partial } : m));
    set(s => ({ measures: newMeasures, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(get().tables, get().relationships, newMeasures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  deleteMeasure: (id) => {
    const newMeasures = get().measures.filter(m => m.id !== id);
    set(s => ({ measures: newMeasures, dataVersion: s.dataVersion + 1 }));
    pushModelToRustAsync(get().tables, get().relationships, newMeasures, () =>
      set(s => ({ dataVersion: s.dataVersion + 1 }))
    );
  },

  editingMeasureId: null,
  setEditingMeasureId: (id) => set({ editingMeasureId: id }),
  openCustomMeasureModal: (measureId) =>
    set({
      customMeasureModalOpen: true,
      editingMeasureId: measureId || null,
    }),

  // Pages & Visuals
  rlsRoles: [
    {
      id: 'role_vendedor_sp',
      name: 'Vendedor Regional (São Paulo)',
      rules: [{ tableId: 'f_Vendas', filterExpression: '[Estado] = "SP"' }],
    },
    {
      id: 'role_gestor_sul',
      name: 'Gerente Comercial (Região Sul)',
      rules: [{ tableId: 'f_Vendas', filterExpression: '[Regiao] = "Sul"' }],
    },
  ],
  activeRole: null,
  setActiveRole: (roleId) => {
    const foundRole = roleId ? get().rlsRoles.find(r => r.id === roleId) || null : null;
    set({ activeRole: roleId });
    // v0.12 Frente A2: liga "visualizar como papel" ao motor Rust -- sem
    // isso, o filtro de RLS nunca existiu fora do motor TS (ver
    // docs/TS_ONLY_INVENTORY.md §2). Reenvia as definições de papel (o
    // motor Rust não as guarda via sync_model_to_rust) e o papel ativo.
    setRlsRoles(
      get().rlsRoles.map(r => ({
        name: r.name,
        tablePermissions: r.rules.map(rule => ({ table: rule.tableId, filterExpression: rule.filterExpression })),
      }))
    ).then(() => setActiveRoles(roleId ? [roleId] : [])).catch(() => {});
  },
  calculationGroups: [],
  // v0.12 Rodada 2 Frente D2: editor manual de RLS/calc groups pela UI
  // (GovernanceView.tsx) passou a gravar no store e sincronizar com o
  // Rust de verdade -- antes só existia simulação "ver como papel" com
  // papéis fixos; não dava para criar/editar nada.
  syncRlsRolesToRust: () => {
    setRlsRoles(
      get().rlsRoles.map(r => ({
        name: r.name,
        tablePermissions: r.rules.map(rule => ({ table: rule.tableId, filterExpression: rule.filterExpression })),
      }))
    )
      .then(() => setActiveRoles(get().activeRole ? [get().activeRole as string] : []))
      .catch(() => {});
  },
  addRlsRole: (role) => {
    set({ rlsRoles: [...get().rlsRoles, role] });
    get().syncRlsRolesToRust();
  },
  updateRlsRole: (id, partial) => {
    set({ rlsRoles: get().rlsRoles.map(r => (r.id === id ? { ...r, ...partial } : r)) });
    get().syncRlsRolesToRust();
  },
  deleteRlsRole: (id) => {
    set({
      rlsRoles: get().rlsRoles.filter(r => r.id !== id),
      activeRole: get().activeRole === id ? null : get().activeRole,
    });
    get().syncRlsRolesToRust();
  },
  setCalculationGroups: (groups) => {
    // Cada grupo de cálculo é modelado como uma tabela sintética com
    // `Table.calculationGroup` (mesmo formato do TMDL/.pbip -- ver
    // `pushModelToRustAsync` e `types/bi.ts::Table.calculationGroup`),
    // para que o motor nativo (Rust) realmente veja os itens de cálculo
    // criados/editados aqui, não só o estado local do store.
    const nonCalcGroupTables = get().tables.filter(t => !t.id.startsWith('cg_'));
    const calcGroupTables: Table[] = groups.map(g => ({
      id: `cg_${g.id}`,
      name: g.name,
      originalName: g.name,
      columns: [
        {
          id: `cg_${g.id}_col`,
          name: g.columnName || 'Calculation Item',
          originalName: g.columnName || 'Calculation Item',
          dataType: 'text',
        },
      ],
      rows: [],
      calculationGroup: {
        precedence: g.precedence,
        items: [...g.calculationItems]
          .sort((a, b) => (a.ordinal ?? 0) - (b.ordinal ?? 0))
          .map(ci => ({
            name: ci.name,
            expression: ci.expression,
            ordinal: ci.ordinal,
            formatStringExpression: ci.formatStringExpression,
          })),
      },
    }));
    const nextTables = [...nonCalcGroupTables, ...calcGroupTables];
    set({ calculationGroups: groups, tables: nextTables });
    pushModelToRustAsync(nextTables, get().relationships, get().measures);
  },
  activeUser: {
    username: 'Admin',
    userPrincipalName: 'admin@insighthub.local',
    userObjectId: '00000000-0000-0000-0000-000000000001',
    userCulture: 'pt-BR',
    customData: '',
  },
  setActiveUser: (user) => {
    set({ activeUser: user });
    // v0.12 Frente A2: USERPRINCIPALNAME()/USERNAME() no motor Rust usam
    // este usuário simulado (`set_simulated_user`); o papel ativo decide
    // SE o filtro de RLS corre, não QUEM ele enxerga.
    setSimulatedUser(user.userPrincipalName || user.username || '').catch(() => {});
  },

  whatIfParameters: initialWhatIf,
  updateWhatIfValue: (id, val) => {
    const updatedParams = get().whatIfParameters.map(p => (p.id === id ? { ...p, currentValue: val } : p));
    const synced = syncWhatIfWithModel(updatedParams, get().tables, get().measures);
    set({
      whatIfParameters: updatedParams,
      tables: synced.tables,
      measures: synced.measures,
    });
  },

  addWhatIfParameter: (param) => {
    const updatedParams = [...get().whatIfParameters, param];
    const synced = syncWhatIfWithModel(updatedParams, get().tables, get().measures);
    set({
      whatIfParameters: updatedParams,
      tables: synced.tables,
      measures: synced.measures,
    });
  },

  // User Defined Functions (UDF)
  userDefinedFunctions: [
    {
      id: 'udf_default_margin',
      name: 'MargemPercentual',
      parameters: ['receita', 'custo'],
      body: 'DIVIDE(receita - custo, receita, 0)',
      description: 'Calcula o percentual de margem bruta entre receita e custo',
      category: 'Financeiro',
      returnType: 'Percentage',
    },
    {
      id: 'udf_default_ticket',
      name: 'TicketMedio',
      parameters: ['faturamento', 'qtdPedidos'],
      body: 'DIVIDE(faturamento, qtdPedidos, 0)',
      description: 'Calcula o ticket médio por pedido',
      category: 'Comercial',
      returnType: 'Currency',
    },
  ],
  setUserDefinedFunctions: (udfs) => {
    set({ userDefinedFunctions: udfs });
    UdfManager.setFunctions(udfs);
    pushModelToRustAsync(get().tables, get().relationships, get().measures);
  },
  addUserDefinedFunction: (udf) => {
    const updated = [...get().userDefinedFunctions.filter(u => u.name.toLowerCase() !== udf.name.toLowerCase()), udf];
    set({ userDefinedFunctions: updated });
    UdfManager.setFunctions(updated);
    pushModelToRustAsync(get().tables, get().relationships, get().measures);
  },
  updateUserDefinedFunction: (id, partial) => {
    const updated = get().userDefinedFunctions.map(u => (u.id === id ? { ...u, ...partial } : u));
    set({ userDefinedFunctions: updated });
    UdfManager.setFunctions(updated);
    pushModelToRustAsync(get().tables, get().relationships, get().measures);
  },
  deleteUserDefinedFunction: (id) => {
    const updated = get().userDefinedFunctions.filter(u => u.id !== id);
    set({ userDefinedFunctions: updated });
    UdfManager.setFunctions(updated);
    pushModelToRustAsync(get().tables, get().relationships, get().measures);
  },
  };
};
