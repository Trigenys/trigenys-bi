/**
 * v0.13 Rodada 2, Frente F: extraído de `VisualCard.tsx` (só MOVE, sem
 * mudar comportamento) — toda a busca de dados NATIVA (Rust) do visual:
 * `query_visual_native` (gráficos/cartões/matriz de 1 nível), a consulta
 * paginada da tabela (`query_table_native`), a dispersão (`query_scatter_native`),
 * as linhas BRUTAS do overlay "Ver como tabela"/exportação CSV, e a
 * expansão da matriz "antiga" (1 nível de drill, `drillFields`). O drill
 * hierárquico (N níveis, `useVisualDrill`) continua um hook separado — este
 * hook só recebe `drillChartResult` (o resultado já calculado por ele) para
 * decidir se usa o caminho nativo "plano" ou o resultado do drill.
 *
 * Testes de ponta a ponta (bridge mockada, `VisualCard` montado por
 * completo) em `__tests__/visualCardDataFetch.test.tsx` foram escritos
 * ANTES desta extração e continuam passando sem alteração — provam que a
 * extração não mudou nenhum comportamento (quais comandos são chamados,
 * com quais filtros, o que é renderizado, filtro/drill/paginação).
 */
import { useCallback, useEffect, useMemo, useState } from 'react';
import { Visual, Filter as BiFilter, Table, Measure } from '../../../types/bi';
import { useBiStore } from '../../../store/useBiStore';
import {
  isTauriRuntime,
  queryVisualNative,
  queryTableNative,
  queryScatterNative,
  NativeVisualQueryResult,
  NativeTableQueryResult,
  NativeScatterQueryResult,
} from '../../../bridge/tauriBridge';
import { applyVisualSort, buildVisualSortSpec, fieldMatches, sortCategoryLabelsWithKeys, CategorySeriesData } from '../../../lib/visualSort';
import { sortMenuKind } from '../visualSortOptions';
import { toNativeFilters } from '../drill/engineQuery';

const nativeQueryCache = new Map<string, NativeVisualQueryResult>();

/** Tamanho de página da consulta nativa da tabela — exportado para o
 * `TableVisual` (botões de paginação) usarem o MESMO valor. */
export const NATIVE_TABLE_PAGE_SIZE = 50;

export interface VisualDataQueryResult {
  categories: string[];
  series: { name: string; data: (number | null)[] }[];
  categoryKeys?: unknown[][];
  legendKeys?: unknown[];
  summaryValue?: number;
  queryTimeMs?: number;
  rawRows: Record<string, any>[];
}

export interface UseVisualDataOptions {
  tables: Table[];
  measures: Measure[];
  dataVersion: number;
  /** Resultado já calculado pelo hook de drill hierárquico (N níveis) —
   * quando presente, `queryResult` o usa em vez do caminho nativo "plano". */
  drillChartResult: Partial<VisualDataQueryResult> | null | undefined;
  /** Overlay "Ver como tabela" (drill menu) aberto — só então a consulta de
   * linhas brutas roda (nunca a cada render do gráfico). */
  showRawTable: boolean;
}

/**
 * Busca de dados nativa (Rust) de um `VisualCard`: efeitos e estado de
 * `query_visual_native`/`query_table_native`/`query_scatter_native`, linhas
 * brutas e expansão da matriz "antiga". Ver o comentário do arquivo para o
 * que FICA fora (drill hierárquico, que é `useVisualDrill`).
 */
export function useVisualData(visual: Visual, filters: BiFilter[], opts: UseVisualDataOptions) {
  const { tables, measures, dataVersion, drillChartResult, showRawTable } = opts;

  // v0.12 Rodada 2 Frente D2: todo visual (exceto botão-de-ação/caixa-de-texto)
  // tem um caminho nativo (Rust) — `queryError` agora vem só de uma falha real
  // na consulta nativa, nunca de um fallback TS (que saiu com `globalDataEngine`).
  const [queryError, setQueryError] = useState<string | null>(null);
  const emptyQueryResult = useMemo(
    () => ({ categories: [] as string[], series: [] as { name: string; data: (number | null)[] }[] }),
    []
  );

  const supportsNativeRustQuery =
    isTauriRuntime() &&
    visual.type !== 'action-button' &&
    visual.type !== 'textbox' &&
    visual.type !== 'table' &&
    visual.type !== 'scatter';

  const nativeCacheKey = useMemo(() => {
    if (!supportsNativeRustQuery) return '';
    // Sort/limit are applied client-side after the native query, so they don't invalidate it.
    const { sortField: _sf, sortOrder: _so, limit: _lim, ...nativeDc } = visual.dataConfig;
    return `${dataVersion}|${tables.length}:${measures.length}|${visual.id}|${visual.type}|${JSON.stringify(nativeDc)}|${JSON.stringify(filters)}`;
  }, [supportsNativeRustQuery, dataVersion, tables.length, measures.length, visual.id, visual.type, visual.dataConfig, filters]);

  const [asyncNativeResult, setAsyncNativeResult] = useState<NativeVisualQueryResult | null>(() =>
    nativeCacheKey ? nativeQueryCache.get(nativeCacheKey) ?? null : null
  );

  useEffect(() => {
    if (!supportsNativeRustQuery || !nativeCacheKey) return;
    const cached = nativeQueryCache.get(nativeCacheKey);
    if (cached) {
      setAsyncNativeResult(cached);
      setQueryError(null);
      return;
    }

    let cancelled = false;
    // v0.12 (membro em branco): reusa `toNativeFilters` (mesma conversão da
    // tabela/scatter nesta tela, agora também troca o sentinela "Sem dados"
    // de volta para `null` — ver `blankMember.ts`) em vez de duplicar a
    // lógica aqui com um `values` sem essa troca.
    const nativeFilters = toNativeFilters(filters);

    queryVisualNative({
      visualId: visual.id,
      visualType: visual.type,
      tableId: visual.dataConfig.tableId,
      xAxisField: visual.dataConfig.xAxisField,
      legendField: visual.dataConfig.legendField,
      yAxisFields: visual.dataConfig.yAxisFields || [],
      aggregation: visual.dataConfig.aggregation,
      filters: nativeFilters,
      // v0.11 Rodada 2, Frente E: evaluated in Rust over this request's own
      // categories/series grid — see `dax::visual_calcs::formula`.
      visualCalculations: (visual.dataConfig.visualCalculations || visual.visualCalculations || [])
        .filter(c => c.name && c.formula)
        .map(c => ({ name: c.name, formula: c.formula })),
    })
      .then(res => {
        if (cancelled) return;
        if (nativeQueryCache.size >= 250) nativeQueryCache.clear();
        nativeQueryCache.set(nativeCacheKey, res);
        setAsyncNativeResult(res);
        setQueryError(null);
        useBiStore.getState().recordPerformanceMetric({
          visualId: visual.id,
          visualTitle: visual.title,
          queryTimeMs: res.queryTimeMs,
          renderTimeMs: 0,
          rowCount: res.categories.length,
        });
      })
      .catch((err: any) => {
        if (cancelled) return;
        setAsyncNativeResult(null);
        setQueryError(err?.message || String(err));
      });

    return () => {
      cancelled = true;
    };
  }, [supportsNativeRustQuery, nativeCacheKey]);

  // ===========================================================================
  // v0.11 Rodada 2, Frente E: native "table" query — paginated (offset/limit),
  // never loads `table.rows` (the 5.000-row preview). Total row + min/max for
  // conditional-formatting gradients come from the engine over ALL rows.
  // ===========================================================================
  const [tableOffset, setTableOffset] = useState(0);
  const [nativeTableResult, setNativeTableResult] = useState<NativeTableQueryResult | null>(null);
  const tableSourceTable = useMemo(
    () => tables.find(t => t.id === visual.dataConfig.tableId),
    [tables, visual.dataConfig.tableId]
  );
  // Mirrors the previous TS table render, which only ever showed the first 6
  // raw columns (`Object.keys(row).slice(0, 6)`).
  const tableRawFields = useMemo(
    () => (tableSourceTable?.columns || []).slice(0, 6).map(c => c.name),
    [tableSourceTable]
  );

  useEffect(() => {
    setTableOffset(0);
    setNativeTableResult(null);
  }, [visual.id, visual.dataConfig.tableId, visual.dataConfig.sortField, visual.dataConfig.sortOrder, visual.dataConfig.limit, filters, dataVersion]);

  useEffect(() => {
    if (visual.type !== 'table' || !isTauriRuntime() || tableRawFields.length === 0) return;
    let cancelled = false;
    const sortMeta = tableSourceTable?.columns.find(c => fieldMatches(c.name, visual.dataConfig.sortField));
    queryTableNative({
      tableId: visual.dataConfig.tableId,
      rawFields: tableRawFields,
      filters: toNativeFilters(filters),
      sortField: visual.dataConfig.sortField,
      sortByColumn: sortMeta?.sortByColumn,
      sortOrder: visual.dataConfig.sortOrder === 'desc' ? 'desc' : 'asc',
      topN: visual.dataConfig.limit || 0,
      offset: tableOffset,
      limit: NATIVE_TABLE_PAGE_SIZE,
    })
      .then(res => {
        if (!cancelled) setNativeTableResult(res);
      })
      .catch(() => {
        // Mantém o resultado anterior; a UI mostra "carregando" enquanto nulo.
      });
    return () => {
      cancelled = true;
    };
  }, [
    visual.type,
    visual.id,
    visual.dataConfig.tableId,
    visual.dataConfig.sortField,
    visual.dataConfig.sortOrder,
    visual.dataConfig.limit,
    tableRawFields,
    tableSourceTable,
    filters,
    tableOffset,
  ]);

  // ===========================================================================
  // v0.11 Rodada 2, Frente E: native "scatter" query — Power-BI-style
  // deterministic point sampling (default ~3.500 points, `sampled` tells the
  // UI to show an honest "mostrando N de M pontos" warning instead of
  // silently dropping data).
  // ===========================================================================
  const [nativeScatterResult, setNativeScatterResult] = useState<NativeScatterQueryResult | null>(null);

  useEffect(() => {
    if (visual.type !== 'scatter' || !isTauriRuntime()) return;
    const xField = visual.dataConfig.xAxisField;
    const yField = visual.dataConfig.yAxisFields?.[0];
    if (!xField || !yField) return;
    let cancelled = false;
    setNativeScatterResult(null);
    queryScatterNative({
      tableId: visual.dataConfig.tableId,
      detailField: visual.dataConfig.legendField || xField,
      xField,
      yField,
      legendField: visual.dataConfig.legendField,
      aggregation: visual.dataConfig.aggregation,
      filters: toNativeFilters(filters),
    })
      .then(res => {
        if (!cancelled) setNativeScatterResult(res);
      })
      .catch(() => {
        // Mantém o resultado anterior.
      });
    return () => {
      cancelled = true;
    };
  }, [
    visual.type,
    visual.id,
    visual.dataConfig.tableId,
    visual.dataConfig.xAxisField,
    visual.dataConfig.yAxisFields,
    visual.dataConfig.legendField,
    visual.dataConfig.aggregation,
    filters,
    dataVersion,
  ]);

  // ===========================================================================
  // v0.12 Rodada 2 Frente D2: linhas BRUTAS (raw rows) para o overlay "Ver como
  // tabela" (drill menu) e para exportar CSV — sem equivalente em
  // `NativeVisualQueryResult` (que só tem categorias/séries agregadas), então
  // é uma consulta nativa própria (`query_table_native`, igual à usada pelo
  // visual "table"), com as primeiras colunas da tabela de origem. Só roda
  // enquanto o overlay está aberto (não a cada render do gráfico).
  // ===========================================================================
  const [rawTableResult, setRawTableResult] = useState<NativeTableQueryResult | null>(null);
  useEffect(() => {
    if (!showRawTable || !isTauriRuntime()) {
      setRawTableResult(null);
      return;
    }
    const srcTable = tables.find(t => t.id === visual.dataConfig.tableId);
    const rawFields = (srcTable?.columns || []).slice(0, 7).map(c => c.name);
    if (rawFields.length === 0) {
      setRawTableResult(null);
      return;
    }
    let cancelled = false;
    queryTableNative({
      tableId: visual.dataConfig.tableId,
      rawFields,
      filters: toNativeFilters(filters),
      sortOrder: 'asc',
      topN: 0,
      offset: 0,
      limit: 30,
    })
      .then(res => {
        if (!cancelled) setRawTableResult(res);
      })
      .catch(() => {
        if (!cancelled) setRawTableResult(null);
      });
    return () => {
      cancelled = true;
    };
  }, [showRawTable, visual.id, visual.dataConfig.tableId, filters, dataVersion, tables]);

  const rawRows = useMemo(() => {
    if (!rawTableResult) return [] as Record<string, any>[];
    const cols = rawTableResult.columns;
    return rawTableResult.rows.map(r => Object.fromEntries(cols.map((c, i) => [c, r.values[i]])));
  }, [rawTableResult]);

  /** Busca linhas brutas na hora (export CSV) — mesma consulta de `rawRows`, sob demanda. */
  const fetchRawRowsForExport = useCallback(async (): Promise<Record<string, any>[]> => {
    const srcTable = tables.find(t => t.id === visual.dataConfig.tableId);
    const rawFields = (srcTable?.columns || []).slice(0, 7).map(c => c.name);
    if (rawFields.length === 0) return [];
    try {
      const res = await queryTableNative({
        tableId: visual.dataConfig.tableId,
        rawFields,
        filters: toNativeFilters(filters),
        sortOrder: 'asc',
        topN: 0,
        offset: 0,
        limit: 5000,
      });
      return res.rows.map(r => Object.fromEntries(res.columns.map((c, i) => [c, r.values[i]])));
    } catch {
      return [];
    }
  }, [tables, visual.dataConfig.tableId, filters]);

  // v0.12 Rodada 2 Frente D2: a matriz "antiga" (1 nível de linha com
  // `drillFields` legado, sem `matrixFields` N-níveis — ver `drill.renderMatrix`
  // em `VisualCard`, que cobre o caso com hierarquia real) expande uma linha mostrando as
  // linhas-filhas num campo de drill; antes avaliava isso com `globalDataEngine`
  // na hora do render — agora é uma consulta nativa, cacheada por categoria-pai.
  const [expandedMatrixRows, setExpandedMatrixRows] = useState<Record<string, boolean>>({});
  const [expandedMatrixChildRows, setExpandedMatrixChildRows] = useState<Record<string, NativeVisualQueryResult | null>>({});
  useEffect(() => {
    if (visual.type !== 'matrix') return;
    const childField = visual.dataConfig.drillFields?.[0];
    if (!childField) return;
    const expandedCats = Object.keys(expandedMatrixRows).filter(k => expandedMatrixRows[k]);
    const toFetch = expandedCats.filter(cat => !(cat in expandedMatrixChildRows));
    if (toFetch.length === 0) return;
    let cancelled = false;
    const rawParent = visual.dataConfig.xAxisField || '';
    const [pTbl, pCol] = rawParent.includes('.') ? rawParent.split('.', 2) : [visual.dataConfig.tableId, rawParent];
    const childSortField =
      visual.dataConfig.sortField && fieldMatches(visual.dataConfig.sortField, rawParent) ? childField : visual.dataConfig.sortField;
    toFetch.forEach(parentCat => {
      const parentFilter: BiFilter = {
        id: `__matrix_expand_${visual.id}`,
        level: 'visual',
        tableId: pTbl,
        column: pCol,
        operator: 'equals',
        value: parentCat,
      };
      queryVisualNative({
        visualId: `${visual.id}__child_${parentCat}`,
        visualType: visual.type,
        tableId: visual.dataConfig.tableId,
        xAxisField: childField,
        legendField: visual.dataConfig.legendField,
        yAxisFields: visual.dataConfig.yAxisFields || [],
        aggregation: visual.dataConfig.aggregation,
        filters: toNativeFilters([...filters, parentFilter]),
      })
        .then(res => {
          if (cancelled) return;
          void childSortField;
          setExpandedMatrixChildRows(prev => ({ ...prev, [parentCat]: res }));
        })
        .catch(() => {
          if (!cancelled) setExpandedMatrixChildRows(prev => ({ ...prev, [parentCat]: null }));
        });
    });
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visual.type, visual.id, visual.dataConfig.drillFields, visual.dataConfig.xAxisField, visual.dataConfig.tableId, visual.dataConfig.legendField, visual.dataConfig.yAxisFields, visual.dataConfig.aggregation, expandedMatrixRows, filters]);

  const queryResult: VisualDataQueryResult = useMemo(() => {
    if (visual.type === 'action-button' || visual.type === 'textbox') {
      return { ...emptyQueryResult, rawRows: [] as Record<string, any>[] };
    }
    if (drillChartResult) return { ...emptyQueryResult, ...drillChartResult, rawRows };
    if (supportsNativeRustQuery && asyncNativeResult) {
      // The native engine returns categories unsorted and without TopN; apply the
      // exact same shared sort (+ limit after sort) as the JS QueryPlanner.
      // v0.12 blank-protocol: `categoryKeys` (typed, `null` = membro em
      // branco) is carried through sort/limit IN LOCKSTEP with
      // `categories`/`series` (same permutation, never re-derived from the
      // label), so every consumer below can keep deciding "em branco" by
      // KEY instead of by matching the rendered text.
      let nativeData: CategorySeriesData = {
        categories: asyncNativeResult.categories,
        series: asyncNativeResult.series,
        categoryKeys: asyncNativeResult.categoryKeys,
      };
      if (visual.type === 'slicer') {
        const slicerSpec = buildVisualSortSpec(visual, tables, measures);
        const sorted = sortCategoryLabelsWithKeys(
          nativeData.categories,
          nativeData.categoryKeys,
          visual.dataConfig.sortOrder === 'desc' ? 'desc' : 'asc',
          slicerSpec?.categorySortKeys
        );
        nativeData = { ...nativeData, categories: sorted.labels, categoryKeys: sorted.categoryKeys };
      } else if (sortMenuKind(visual) === 'fields' && visual.dataConfig.xAxisField) {
        const spec = buildVisualSortSpec(visual, tables, measures);
        if (spec) nativeData = applyVisualSort(nativeData, spec);
      }
      return {
        categories: nativeData.categories,
        series: nativeData.series,
        categoryKeys: nativeData.categoryKeys,
        legendKeys: asyncNativeResult.legendKeys,
        summaryValue: asyncNativeResult.summaryValue ?? undefined,
        queryTimeMs: asyncNativeResult.queryTimeMs,
        rawRows,
      };
    }
    return { ...emptyQueryResult, rawRows };
  }, [supportsNativeRustQuery, asyncNativeResult, emptyQueryResult, rawRows, visual, tables, measures, drillChartResult]);

  return {
    queryError,
    queryResult,
    supportsNativeRustQuery,
    nativeTableResult,
    tableOffset,
    setTableOffset,
    tableSourceTable,
    tableRawFields,
    nativeScatterResult,
    rawRows,
    fetchRawRowsForExport,
    expandedMatrixRows,
    setExpandedMatrixRows,
    expandedMatrixChildRows,
  };
}
