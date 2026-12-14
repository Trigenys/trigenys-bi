import { StateCreator } from 'zustand';
import { TableSourceConfig } from '../../types/bi';
import { EtlQuery, EtlStep, EtlSource } from '../../types/etl';
import { etlApply, etlFromM, etlLoadRaw } from '../../services/etl/etlClient';
import { uniqueStepName } from '../../services/etl/stepNaming';
import { tableToEtlSource } from '../../services/etl/etlSource';
import { withTimeout } from '../helpers/async';
import { pushModelToRustAsync } from '../rustSync';
import { BiState, PowerQuerySlice, ApplyAllQueriesResult } from '../types';

export type { ApplyAllQueriesResult };

export const createPowerQuerySlice: StateCreator<BiState, [], [], PowerQuerySlice> = (set, get) => ({
  appliedSteps: {},
  appliedQuerySnapshot: {},
  selectedStepByTable: {},

  getOrInitQuery: (tableId) => {
    const existing = get().appliedSteps[tableId];
    if (existing) return existing;
    const table = get().tables.find(t => t.id === tableId);
    const source: EtlSource = tableToEtlSource(table);
    return { name: table?.originalName || table?.name || tableId, source, steps: [] };
  },

  ensureQuery: async (tableId) => {
    const existing = get().appliedSteps[tableId];
    if (existing) return existing;
    const table = get().tables.find(t => t.id === tableId);
    if (!table) return get().getOrInitQuery(tableId);
    const name = table.originalName || table.name;
    const m = table.sourceConfig?.mScript;
    let query: EtlQuery | null = null;
    if (m && m.trim()) {
      // Tabela vinda de .pbip: as etapas do M viram etapas editáveis (round-trip).
      try {
        const parsed = await etlFromM({ name, m });
        const src = parsed.query.source;
        const fileKinds = ['excel', 'csv', 'parquet', 'json'];
        if (fileKinds.includes(src.kind) && table.sourceConfig?.filePath) {
          // O caminho do M costuma ser do Windows (\\tsclient\...); usa o já resolvido na importação.
          query = { ...parsed.query, name, source: { ...src, path: table.sourceConfig.filePath } };
        } else if (src.kind !== 'opaqueM' && !fileKinds.includes(src.kind)) {
          query = { ...parsed.query, name };
        }
        // O parser Rust (`etl_from_m`/`dedupe_imported_steps`) já garante
        // nomes únicos de etapa e de coluna nova, só quando há colisão
        // REAL dentro da própria consulta (docs/V012.md, bug #2). Rodar
        // outro dedupe aqui, usando `table.columns` (o esquema FINAL da
        // tabela, vindo do TMDL) como "colunas já existentes", é o que
        // causava o bug: toda coluna adicionada por uma etapa (ex.
        // "Semestre", "Mês/Ano") já está nesse esquema final por
        // definição, então SEMPRE colidia e virava ".1" mesmo sem
        // duplicata nenhuma no M. Não reprocessar — o resultado do Rust já
        // está certo.
        for (const w of parsed.warnings) console.warn(`[ETL] ${name}: ${w}`);
      } catch (e) {
        console.warn(`[ETL] ${name}: M não convertido, usando snapshot da tabela`, e);
      }
    }
    if (!query) query = { name, source: tableToEtlSource(table), steps: [] };
    // Outra chamada pode ter criado a consulta enquanto o M era convertido.
    const raced = get().appliedSteps[tableId];
    if (raced) return raced;
    get().setQuery(tableId, query);
    // As etapas vieram do M já aplicado pela importação (table.rows reflete
    // exatamente essas etapas, inclusive depois do dedupe acima): grava o
    // mesmo valor como "snapshot aplicado", senão isQueryDirty() nunca tem
    // um snapshot para comparar e todo projeto recém-aberto nasce "sujo"
    // assim que o usuário abre o Poder Query (mesmo sem editar nada).
    set({ appliedQuerySnapshot: { ...get().appliedQuerySnapshot, [tableId]: query } });
    return query;
  },

  setQuery: (tableId, query) => {
    set({ appliedSteps: { ...get().appliedSteps, [tableId]: query } });
  },

  addQueryStep: (tableId, step) => {
    const query = get().getOrInitQuery(tableId);
    // Nomes de etapa são identificadores no M (#"Linhas Filtradas"): repetir
    // um nome faz a etapa referenciar a si mesma. Igual ao Power BI: sufixo 1, 2…
    step = { ...step, name: uniqueStepName(step.name, query.steps.map(s => s.name)) };
    get().setQuery(tableId, { ...query, steps: [...query.steps, step] });
    set({ selectedStepByTable: { ...get().selectedStepByTable, [tableId]: step.id } });
  },

  updateQueryStep: (tableId, stepId, patch) => {
    const query = get().getOrInitQuery(tableId);
    get().setQuery(tableId, {
      ...query,
      steps: query.steps.map(s => (s.id === stepId ? ({ ...s, ...patch } as EtlStep) : s)),
    });
  },

  removeQueryStep: (tableId, stepId) => {
    const query = get().getOrInitQuery(tableId);
    get().setQuery(tableId, { ...query, steps: query.steps.filter(s => s.id !== stepId) });
  },

  moveQueryStepUp: (tableId, stepId) => {
    const query = get().getOrInitQuery(tableId);
    const idx = query.steps.findIndex(s => s.id === stepId);
    if (idx <= 0) return;
    const steps = [...query.steps];
    [steps[idx - 1], steps[idx]] = [steps[idx], steps[idx - 1]];
    get().setQuery(tableId, { ...query, steps });
  },

  moveQueryStepDown: (tableId, stepId) => {
    const query = get().getOrInitQuery(tableId);
    const idx = query.steps.findIndex(s => s.id === stepId);
    if (idx === -1 || idx >= query.steps.length - 1) return;
    const steps = [...query.steps];
    [steps[idx], steps[idx + 1]] = [steps[idx + 1], steps[idx]];
    get().setQuery(tableId, { ...query, steps });
  },

  renameQueryStep: (tableId, stepId, name) => {
    const others = get().getOrInitQuery(tableId).steps.filter(s => s.id !== stepId).map(s => s.name);
    get().updateQueryStep(tableId, stepId, { name: uniqueStepName(name.trim() || 'Etapa', others) });
  },

  selectQueryStep: (tableId, stepId) => {
    set({ selectedStepByTable: { ...get().selectedStepByTable, [tableId]: stepId } });
  },

  closeAndApplyQuery: async (tableId, opts) => {
    const query = get().getOrInitQuery(tableId);
    const table = get().tables.find(t => t.id === tableId);
    const payload = await etlApply({ query, targetTable: table?.originalName || table?.name || tableId });
    if (!payload) {
      // Consulta sem colunas: tabela que só hospeda medidas (como "Medidas"
      // no Power BI). Não há dados para carregar, mas a consulta está aplicada.
      set({ appliedQuerySnapshot: { ...get().appliedQuerySnapshot, [tableId]: query } });
      return { rowCount: 0, truncated: false, measuresOnly: true };
    }
    // Reaproveita o id da coluna de mesmo nome: medidas, relações e visuais
    // referenciam ids, e as etapas podem remover/reordenar colunas.
    const idByName = new Map((table?.columns || []).map(c => [c.name, c.id]));
    get().updateTable(tableId, {
      columns: payload.columns.map(c => ({
        id: idByName.get(c.name) || `c_${Math.random().toString(36).slice(2, 8)}`,
        name: c.name,
        originalName: c.originalName,
        dataType: (c.dataType as any) || 'text',
      })),
      rows: payload.rows,
      // Resultado materializado no DuckDB: o modelo Rust lê todas as linhas
      // dali (payload.rows é só a prévia de até 5.000).
      ...(payload.tableName ? { duckdbTable: payload.tableName } : {}),
      rowsTruncated: !!payload.truncated,
      totalRows: payload.totalRows ?? payload.rows.length,
    }, opts);
    set({ appliedQuerySnapshot: { ...get().appliedQuerySnapshot, [tableId]: query } });
    return { rowCount: payload.totalRows ?? payload.rows.length, truncated: !!payload.truncated, measuresOnly: false };
  },

  isQueryDirty: (tableId) => {
    const current = get().appliedSteps[tableId];
    if (!current) return false;
    const snapshot = get().appliedQuerySnapshot[tableId];
    // Nunca aplicada: só é "suja" se já tem etapas (consulta vazia = ainda nada a aplicar).
    if (!snapshot) return current.steps.length > 0;
    return JSON.stringify(current) !== JSON.stringify(snapshot);
  },

  hasPendingQueryChanges: () => {
    return get().tables.some(t => get().isQueryDirty(t.id));
  },

  applyAllDirtyQueries: async (onProgress) => {
    const dirtyIds = get().tables.map(t => t.id).filter(id => get().isQueryDirty(id));
    if (!dirtyIds.length) return { applied: [], errors: null };

    // Ordena por dependência: se a consulta de A referencia B (mergeQueries/appendQueries),
    // B deve ser aplicada primeiro — senão A lê um B ainda não atualizado.
    const nameToId = new Map(get().tables.map(t => [t.originalName || t.name, t.id] as const));
    const depsOf: Record<string, string[]> = {};
    dirtyIds.forEach(id => {
      const q = get().appliedSteps[id];
      const ds = new Set<string>();
      (q?.steps || []).forEach(s => {
        if (s.op === 'mergeQueries') {
          const depId = nameToId.get(s.rightQuery);
          if (depId && depId !== id) ds.add(depId);
        }
        if (s.op === 'appendQueries') {
          s.queries.forEach(n => {
            const depId = nameToId.get(n);
            if (depId && depId !== id) ds.add(depId);
          });
        }
      });
      depsOf[id] = Array.from(ds);
    });
    const ordered: string[] = [];
    const visiting = new Set<string>();
    const visited = new Set<string>();
    const visit = (id: string) => {
      if (visited.has(id) || visiting.has(id)) return; // guarda contra ciclos
      visiting.add(id);
      (depsOf[id] || []).forEach(d => {
        if (dirtyIds.includes(d)) visit(d);
      });
      visiting.delete(id);
      visited.add(id);
      ordered.push(id);
    };
    dirtyIds.forEach(visit);

    const applied: ApplyAllQueriesResult['applied'] = [];
    for (let i = 0; i < ordered.length; i++) {
      const tableId = ordered[i];
      const table = get().tables.find(t => t.id === tableId);
      const name = table?.originalName || table?.name || tableId;
      onProgress?.({ name, index: i + 1, total: ordered.length });
      try {
        const res = await get().closeAndApplyQuery(tableId);
        applied.push({ tableId, name, rowCount: res.rowCount, truncated: res.truncated, measuresOnly: res.measuresOnly });
      } catch (e: any) {
        const idx = get().appliedSteps[tableId]?.steps.length;
        return {
          applied,
          errors: { tableId, name, stepIndex: e?.stepIndex ?? idx, message: e?.message || String(e) },
        };
      }
    }
    return { applied, errors: null };
  },

  refreshEtlTable: async (tableId, opts) => {
    const table = get().tables.find(t => t.id === tableId);
    const query = get().appliedSteps[tableId];
    if (!table || !query) return;
    const pbipRoot = table.sourceConfig?.pbipRoot || get().sourcePbipPath || undefined;
    await withTimeout(etlLoadRaw({ query: query.name, source: query.source, pbipRoot }), `Fonte de "${table.name}"`);
    await withTimeout(get().closeAndApplyQuery(tableId, opts), `Consulta de "${table.name}"`);
  },

  changeTableSource: async (tableId, patch) => {
    const table = get().tables.find(t => t.id === tableId || t.name === tableId);
    if (!table) return { ok: false, message: 'Tabela não encontrada no modelo.' };

    // Garante que a consulta exista (deriva do M do .pbip na primeira vez,
    // igual ao editor do Power Query) ANTES de trocar a fonte — senão
    // `ensureQuery` reconstruiria as etapas do M antigo depois da troca.
    const query = await get().ensureQuery(table.id);

    const lower = patch.filePath.toLowerCase();
    const sourceType: TableSourceConfig['type'] =
      patch.sourceType ||
      (lower.endsWith('.csv') ? 'csv' : lower.endsWith('.parquet') ? 'parquet' : lower.endsWith('.json') ? 'json' : 'xlsx');
    const kind: EtlSource['kind'] =
      sourceType === 'csv' ? 'csv' : sourceType === 'parquet' ? 'parquet' : sourceType === 'json' ? 'json' : 'excel';

    // Só a Fonte muda: caminho (e planilha, se o usuário escolheu uma
    // nova); as etapas do usuário (filtros, colunas calculadas, etc.)
    // seguem intactas em query.steps.
    const newSource: EtlSource = {
      ...query.source,
      kind,
      path: patch.filePath,
      sheet: kind === 'excel' ? (patch.sheetName ?? query.source.sheet) : undefined,
      table: undefined,
      m: undefined,
    };
    get().setQuery(table.id, { ...query, source: newSource });

    set(s => ({
      tables: s.tables.map(t =>
        t.id === table.id
          ? {
              ...t,
              sourceConfig: {
                ...t.sourceConfig,
                type: sourceType,
                filePath: patch.filePath,
                sheetName: kind === 'excel' ? (patch.sheetName ?? t.sourceConfig?.sheetName) : undefined,
                lastRefreshedAt: new Date().toISOString(),
              },
            }
          : t
      ),
    }));

    try {
      // Relê a fonte nova e reaplica TODAS as etapas existentes — se uma
      // etapa usar uma coluna que sumiu no arquivo novo, ela fica com
      // erro (como no Power BI), mas não é removida nem substituída.
      await get().refreshEtlTable(table.id, { skipSync: true });
      await withTimeout(pushModelToRustAsync(get().tables, get().relationships, get().measures), 'Sincronizar modelo');
      set(s => ({ dataVersion: s.dataVersion + 1 }));
      return { ok: true, message: `Fonte de "${table.name}" atualizada — etapas preservadas.` };
    } catch (err: any) {
      const msg = err?.message || String(err);
      set(s => ({ dataVersion: s.dataVersion + 1 }));
      return { ok: false, message: msg };
    }
  },

  refreshTableData: async (tableId) => {
    const table = get().tables.find(t => t.id === tableId);
    if (!table) return;
    const query = get().appliedSteps[tableId];
    if (query) {
      await get().refreshEtlTable(tableId);
    } else {
      await etlLoadRaw({ query: table.originalName || table.name, source: tableToEtlSource(table) });
    }
  },
});
