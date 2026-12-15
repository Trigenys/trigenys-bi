import React, { useMemo, useState, useRef, useCallback, useEffect } from 'react';
import ReactECharts from 'echarts-for-react';
import { toPng } from 'html-to-image';
import {
  Pin,
  Trash2,
  Maximize2,
  Minimize2,
  Table as TableIcon,
  BarChart3,
  Filter,
  Layers,
  GripVertical,
  Target,
  ArrowLeft,
  ArrowRight,
  Calculator,
  ChevronRight,
  ChevronDown,
  ArrowUp,
  ArrowDown,
  ArrowUpDown,
  Bookmark as BookmarkIcon,
} from 'lucide-react';
import { Visual, Filter as BiFilter } from '../../types/bi';
import { useBiStore } from '../../store/useBiStore';
import { formatValue, formatCurrency, formatNumber, formatPercent, getCurrencySymbol } from '../../lib/formatter';
import { ErrorBoundary } from '../shared/ErrorBoundary';
import { VisualCalculationModal } from '../modals/VisualCalculationModal';
import { useTranslation } from '../../i18n';
import { getEffectiveCanvasSize } from '../../lib/canvasPresets';
import { fieldMatches } from '../../lib/visualSort';
import { VisualSortMenu } from './VisualSortMenu';
import { buildExportFromCategorySeries, buildExportFromRawRows, exportFileName } from '../../lib/visualExport';
import { toNativeFilters } from './drill/engineQuery';
import { queryTableNative, pickSaveVisualDataDialog, pickSaveVisualPngDialog, exportVisualCsv, exportVisualXlsx, saveBinaryFile } from '../../bridge/tauriBridge';
import { SlicerBody } from './slicer';
import {
  sortMenuKind,
  getSortableFields,
  getEffectiveSort,
  patchForField,
  patchForOrder,
  patchForHeaderClick,
} from './visualSortOptions';
import { getFieldFormat, cellStyleFromFormat, buildBarSeriesData, resolverFromRows, resolverFromSeries, activeFormats, styleForTotalCell } from './conditionalFormat/apply';
import { FormattedCell } from './conditionalFormat/FormattedCell';
import {
  NO_DATA_PLACEHOLDER,
  isBlankKey,
  labelForKey,
  filterValueForKey,
  displayCategoryLabel,
  filterValueForCategoryLabel,
} from './blankMember';
import { resolveTooltipPage, buildTemporaryFilters, useTooltipHover, TooltipPopover } from './tooltipPage';
import { useVisualDrill } from './drill';
import type { DrillFilterSpec } from '../../lib/drill';
import { buildEChartsOption } from './visuals/chartOptions/buildEChartsOption';
import { useCrossFilter } from './useCrossFilter';
import { formatCompactDisplay } from './visuals/chartOptions/shared';
import { ActionButtonVisual } from './visuals/ActionButtonVisual';
import { TextboxVisual } from './visuals/TextboxVisual';
import { CardKpiVisual } from './visuals/CardKpiVisual';
import { MultiCardVisual } from './visuals/MultiCardVisual';
import { SlicerVisual } from './visuals/SlicerVisual';
import { LegacyMatrixVisual } from './visuals/LegacyMatrixVisual';
import { TableVisual } from './visuals/TableVisual';
import { useVisualData, NATIVE_TABLE_PAGE_SIZE } from './visuals/useVisualData';

export interface SnapGuide {
  orientation: 'v' | 'h';
  position: number;
}

interface VisualCardProps {
  visual: Visual;
  isSelected: boolean;
  isMultiSelected?: boolean;
  onSelect: (id: string, additive?: boolean) => void;
  onSnapGuidesChange?: (guides: SnapGuide[]) => void;
  isMobile?: boolean;
  /** Filtros temporários injetados pela miniatura de uma página de dica de ferramenta (nunca gravados no store). */
  extraFilters?: BiFilter[];
  /** v0.10 Rodada 2 (seams F↔G): idem, via o mecanismo de drill (ancestrais + nível/caminho do ponto). */
  extraDrillFilters?: DrillFilterSpec[];
  /** Renderização dentro do popover de dica de ferramenta: sem interação e sem dica própria (evita recursão). */
  isTooltipPreview?: boolean;
}

const DataVisualCard: React.FC<VisualCardProps> = React.memo(({ visual, isSelected, isMultiSelected, onSelect, onSnapGuidesChange, isMobile, extraFilters, extraDrillFilters, isTooltipPreview }) => {
  const cardRef = useRef<HTMLDivElement>(null);
  const didDragMoveRef = useRef(false);
  const storeFilters = useBiStore(s => s.filters);
  const pages = useBiStore(s => s.pages);
  const ownerPage = pages.find(p => p.visuals.some(v => v.id === visual.id))?.id;
  // Imported page/visual scopes must not leak into unrelated queries.
  const filters = useMemo(() => {
    const scoped = storeFilters.filter(f => {
      if (f.level === 'page' && f.visualId && f.id.startsWith('pbi_flt_')) return f.visualId === ownerPage;
      if (f.level === 'visual' && f.visualId && f.id.startsWith('pbi_visual_flt_')) return f.visualId === visual.id;
      return true;
    });
    return extraFilters?.length ? [...scoped,...extraFilters] : scoped;
  }, [storeFilters,extraFilters,ownerPage,visual.id]);
  const tables = useBiStore(s => s.tables);
  const measures = useBiStore(s => s.measures);
  const setCrossFilter = useBiStore(s => s.setCrossFilter);
  const updateSlicerSelection = useBiStore(s => s.setSlicerSelection);
  const updateVisual = useBiStore(s => s.updateVisual);
  const moveVisualsDelta = useBiStore(s => s.moveVisualsDelta);
  const deleteVisual = useBiStore(s => s.deleteVisual);
  const pinVisualToDashboard = useBiStore(s => s.pinVisualToDashboard);
  const activePageId = useBiStore(s => s.activePageId);
  const executeDrillthrough = useBiStore(s => s.executeDrillthrough);
  const canvasZoom = useBiStore(s => s.canvasZoom);
  const activePalette = useBiStore(s => s.activePalette);
  const gridSize = useBiStore(s => s.gridSize);
  const snapToGrid = useBiStore(s => s.snapToGrid);
  const isDarkMode = useBiStore(s => s.isDarkMode);
  const dataVersion = useBiStore(s => s.dataVersion);

  const { t, language, currency } = useTranslation();
  const currSymbol = getCurrencySymbol(currency);

  const [isFocused, setIsFocused] = useState(false);
  const [showRawTable, setShowRawTable] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const [isVisualCalcModalOpen, setIsVisualCalcModalOpen] = useState(false);

  // Currency Field Detection
  const isCurrencyField = (fieldName: string): boolean => {
    if (!fieldName) return false;
    const lower = fieldName.toLowerCase();
    if (
      lower.includes('valor') ||
      lower.includes('preco') ||
      lower.includes('preço') ||
      lower.includes('receita') ||
      lower.includes('faturamento') ||
      lower.includes('custo') ||
      lower.includes('lucro') ||
      lower.includes('ticket') ||
      lower.includes('salario') ||
      lower.includes('pagamento') ||
      lower.includes('price') ||
      lower.includes('revenue') ||
      lower.includes('cost') ||
      lower.includes('profit') ||
      lower.includes('salary') ||
      lower.includes('payment') ||
      lower.includes('precio') ||
      lower.includes('ingreso') ||
      lower.includes('sueldo') ||
      (lower.includes('total') && !lower.includes('qtd') && !lower.includes('quantidade') && !lower.includes('count'))
    ) {
      return true;
    }
    const currentTableObj = tables.find(t => t.id === visual.dataConfig.tableId || t.name === visual.dataConfig.tableId);
    const colObj = currentTableObj?.columns.find(c => c.name.toLowerCase() === lower);
    if (colObj?.dataType === 'currency') return true;
    const measureObj = measures.find(m => m.name.toLowerCase() === lower);
    if (measureObj?.format === 'currency') return true;
    return false;
  };

  // Mouse Drag to move visual (or multi-selected group) freely within canvas (DOM-driven at 60fps, commits on mouseup)
  const handleMouseDownDrag = (e: React.MouseEvent) => {
    if (e.button !== 0 || isFocused || isMobile) return;
    // Don't drag if clicking buttons, inputs, selects, or tables
    const targetEl = e.target as HTMLElement;
    if (targetEl.closest('button') || targetEl.closest('input') || targetEl.closest('select') || targetEl.closest('table')) {
      return;
    }
    e.preventDefault();
    e.stopPropagation();

    const stateSnap = useBiStore.getState();
    const additive = e.shiftKey || e.ctrlKey || e.metaKey;
    const currentlySelected = stateSnap.selectedVisualIds;
    const isAlreadyInSelection = currentlySelected.includes(visual.id);

    if (!additive && !isAlreadyInSelection) {
      onSelect(visual.id, false);
    }

    didDragMoveRef.current = false;
    const dragGroupIds = !additive && isAlreadyInSelection && currentlySelected.length > 1
      ? currentlySelected
      : [visual.id];
    const dragGroupSet = new Set(dragGroupIds);

    const activePage = stateSnap.pages.find(p => p.id === activePageId);
    const { width: canvasWidth, height: canvasHeight } = getEffectiveCanvasSize(activePage);
    const allVisuals = activePage?.visuals || [];
    const siblingVisuals = allVisuals.filter(v => !dragGroupSet.has(v.id));

    const groupElements = dragGroupIds
      .map(id => document.querySelector<HTMLElement>(`[data-visual-id="${id}"]`))
      .filter((el): el is HTMLElement => Boolean(el));

    // Precompute Snap Guide reference lines from sibling edges/centers + canvas center
    const xRefs: number[] = [canvasWidth / 2];
    const yRefs: number[] = [canvasHeight / 2];
    for (const s of siblingVisuals) {
      xRefs.push(s.x, s.x + s.w / 2, s.x + s.w);
      yRefs.push(s.y, s.y + s.h / 2, s.y + s.h);
    }

    setIsDragging(true);
    document.body.style.cursor = 'grabbing';
    document.body.style.userSelect = 'none';

    const startX = e.clientX;
    const startY = e.clientY;
    const origX = visual.x;
    const origY = visual.y;
    let lastDx = 0;
    let lastDy = 0;
    let lastGuidesKey = '';
    let rafId: number | null = null;
    const zoomScale = Math.max(0.2, (canvasZoom || 100) / 100);
    const gridStep = snapToGrid ? (gridSize || 10) : 1;
    const SNAP_THRESHOLD = 6;

    const findBestSnap = (
      anchors: number[], // [edgeStart, center, edgeEnd] relative to rawPos: [0, w/2, w]
      rawPos: number,
      refs: number[]
    ): { snappedPos: number; guidePos: number | null } => {
      let bestDist = SNAP_THRESHOLD + 1;
      let bestOffset = 0;
      let bestGuide: number | null = null;
      for (const offset of anchors) {
        const edge = rawPos + offset;
        for (const ref of refs) {
          const dist = Math.abs(edge - ref);
          if (dist < bestDist) {
            bestDist = dist;
            bestOffset = ref - offset;
            bestGuide = ref;
          }
        }
      }
      if (bestGuide !== null) {
        return { snappedPos: Math.round(bestOffset), guidePos: Math.round(bestGuide) };
      }
      return { snappedPos: Math.round(rawPos), guidePos: null };
    };

    const onMouseMove = (moveEvent: MouseEvent) => {
      const pxDist = Math.hypot(moveEvent.clientX - startX, moveEvent.clientY - startY);
      if (pxDist > 3) {
        didDragMoveRef.current = true;
      }

      const deltaX = (moveEvent.clientX - startX) / zoomScale;
      const deltaY = (moveEvent.clientY - startY) / zoomScale;
      const rawX = origX + deltaX;
      const rawY = origY + deltaY;

      let targetX: number;
      let targetY: number;
      const activeGuides: SnapGuide[] = [];

      if (!moveEvent.altKey && dragGroupIds.length === 1) {
        const snapX = findBestSnap([0, visual.w / 2, visual.w], rawX, xRefs);
        const snapY = findBestSnap([0, visual.h / 2, visual.h], rawY, yRefs);

        if (snapX.guidePos !== null) {
          targetX = snapX.snappedPos;
          activeGuides.push({ orientation: 'v', position: snapX.guidePos });
        } else {
          targetX = Math.round(rawX / gridStep) * gridStep;
        }

        if (snapY.guidePos !== null) {
          targetY = snapY.snappedPos;
          activeGuides.push({ orientation: 'h', position: snapY.guidePos });
        } else {
          targetY = Math.round(rawY / gridStep) * gridStep;
        }
      } else {
        const step = moveEvent.altKey ? 1 : gridStep;
        targetX = Math.round(rawX / step) * step;
        targetY = Math.round(rawY / step) * step;
      }

      const clampedX = Math.max(0, Math.min(Math.max(0, canvasWidth - visual.w), targetX));
      const clampedY = Math.max(0, Math.min(Math.max(0, canvasHeight - visual.h), targetY));
      lastDx = clampedX - origX;
      lastDy = clampedY - origY;

      const guidesKey = activeGuides.map(g => `${g.orientation}:${g.position}`).join('|');
      if (guidesKey !== lastGuidesKey) {
        lastGuidesKey = guidesKey;
        onSnapGuidesChange?.(activeGuides);
      }

      if (rafId !== null) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        for (const el of groupElements) {
          el.style.transform = `translate3d(${lastDx}px, ${lastDy}px, 0)`;
        }
        if (groupElements.length === 0 && cardRef.current) {
          cardRef.current.style.transform = `translate3d(${lastDx}px, ${lastDy}px, 0)`;
        }
        rafId = null;
      });
    };

    const onMouseUp = () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      for (const el of groupElements) {
        el.style.transform = '';
      }
      if (cardRef.current) {
        cardRef.current.style.transform = '';
      }
      if (lastGuidesKey !== '') {
        onSnapGuidesChange?.([]);
      }
      setIsDragging(false);
      document.body.style.cursor = '';
      document.body.style.userSelect = '';
      window.removeEventListener('mousemove', onMouseMove);
      window.removeEventListener('mouseup', onMouseUp);
      if (lastDx !== 0 || lastDy !== 0) {
        if (dragGroupIds.length > 1) {
          moveVisualsDelta(dragGroupIds, lastDx, lastDy);
        } else {
          updateVisual(visual.id, { x: origX + lastDx, y: origY + lastDy });
        }
      }
    };

    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', onMouseUp);
  };

  // Mouse drag to resize visual (DOM-driven at 60fps, commits to store on mouseup)
  const handleMouseDownResize = (e: React.MouseEvent) => {
    if (e.button !== 0 || isMobile) return;
    e.preventDefault();
    e.stopPropagation();

    const activePage = useBiStore.getState().pages.find(p => p.id === activePageId);
    const { width: canvasWidth, height: canvasHeight } = getEffectiveCanvasSize(activePage);
    const zoomScale = Math.max(0.2, (canvasZoom || 100) / 100);
    const step = snapToGrid ? (gridSize || 10) : 10;

    const startX = e.clientX;
    const startY = e.clientY;
    const origW = visual.w;
    const origH = visual.h;
    let lastW = origW;
    let lastH = origH;
    let rafId: number | null = null;

    const onMouseMove = (moveEvent: MouseEvent) => {
      const deltaW = (moveEvent.clientX - startX) / zoomScale;
      const deltaH = (moveEvent.clientY - startY) / zoomScale;
      lastW = Math.max(160, Math.min(canvasWidth - visual.x, Math.round((origW + deltaW) / step) * step));
      lastH = Math.max(100, Math.min(canvasHeight - visual.y, Math.round((origH + deltaH) / step) * step));
      if (rafId !== null) cancelAnimationFrame(rafId);
      rafId = requestAnimationFrame(() => {
        if (cardRef.current) {
          cardRef.current.style.width = `${lastW}px`;
          cardRef.current.style.height = `${lastH}px`;
        }
        rafId = null;
      });
    };

    const onMouseUp = () => {
      if (rafId !== null) cancelAnimationFrame(rafId);
      window.removeEventListener('mousemove', onMouseMove);
      window.removeEventListener('mouseup', onMouseUp);
      if (lastW !== origW || lastH !== origH) {
        updateVisual(visual.id, { w: lastW, h: lastH });
      }
    };

    window.addEventListener('mousemove', onMouseMove);
    window.addEventListener('mouseup', onMouseUp);
  };

  // v0.10 Frente G: drill-down hierárquico (gráficos) e matriz com N níveis.
  const drill = useVisualDrill(visual, filters, {
    onShowTable: () => setShowRawTable(true),
    onDrillthrough: (field, value) => setDrillPop({ field, value }),
    extraDrillFilters,
  });

  // v0.13 Rodada 2, Frente F: busca de dados nativa (query_visual_native,
  // tabela paginada, dispersão, linhas brutas, expansão da matriz "antiga")
  // extraída para `useVisualData` — ver `visuals/useVisualData.ts` e os
  // testes de ponta a ponta em `__tests__/visualCardDataFetch.test.tsx`
  // (escritos ANTES da extração, continuam passando sem mudança).
  const {
    queryError,
    queryResult,
    supportsNativeRustQuery,
    nativeTableResult,
    tableOffset,
    setTableOffset,
    nativeScatterResult,
    rawRows,
    fetchRawRowsForExport,
    expandedMatrixRows,
    setExpandedMatrixRows,
    expandedMatrixChildRows,
  } = useVisualData(visual, filters, {
    tables,
    measures,
    dataVersion,
    drillChartResult: drill.chartResult,
    showRawTable,
  });

  // "Classificar por" — shared by the header "..." menu and table/matrix header clicks
  const sortKind = sortMenuKind(visual);
  const sortableFields = useMemo(
    () => (sortKind === 'fields' ? getSortableFields(visual, queryResult) : []),
    [sortKind, visual, queryResult]
  );
  const effectiveSort = getEffectiveSort(visual, sortableFields);
  const applySortPatch = useCallback(
    (patch: Partial<Visual['dataConfig']>) => {
      updateVisual(visual.id, { dataConfig: { ...visual.dataConfig, ...patch } });
    },
    [updateVisual, visual.id, visual.dataConfig]
  );
  const isSortedBy = (field: string) =>
    !!visual.dataConfig.sortField && (visual.dataConfig.sortField === field || fieldMatches(visual.dataConfig.sortField, field));
  const renderSortArrow = (field: string) => {
    if (!isSortedBy(field)) {
      return <ArrowUpDown className="w-3 h-3 opacity-0 group-hover/th:opacity-40 shrink-0" aria-hidden />;
    }
    return visual.dataConfig.sortOrder === 'desc' ? (
      <ArrowDown className="w-3 h-3 text-amber-600 dark:text-amber-400 shrink-0" aria-label="decrescente" />
    ) : (
      <ArrowUp className="w-3 h-3 text-amber-600 dark:text-amber-400 shrink-0" aria-label="crescente" />
    );
  };
  const ariaSortFor = (field: string): 'ascending' | 'descending' | 'none' =>
    isSortedBy(field) ? (visual.dataConfig.sortOrder === 'desc' ? 'descending' : 'ascending') : 'none';

  const [drillPop, setDrillPop] = useState<{
    field: string;
    value: any;
  } | null>(null);

  // Available destination pages for drillthrough (only resolved while popover is open)
  const targetPages = useMemo(() => {
    if (!drillPop) return [];
    return useBiStore.getState().pages.filter(p => p.id !== activePageId);
  }, [drillPop, activePageId]);

  // Handle cross-filtering & drill-through prompt when user clicks on a chart data point
  const { onChartClick } = useCrossFilter({
    visual,
    queryResult,
    setCrossFilter,
    handleDrillPointClick: drill.handlePointClick,
    onDrillPopoverRequest: (field, value) => setDrillPop({ field, value }),
  });

  // Report Page Tooltip (v0.10 Rodada 2, frente F): resolve a página de dica
  // (Padrão/Página do relatório/Automático) e, no hover, abre um popover com
  // essa página renderizada em miniatura, filtrada pelo ponto sob o mouse.
  const resolvedTooltipPage = useMemo(
    () => (isTooltipPreview ? null : resolveTooltipPage(visual, pages)),
    [isTooltipPreview, visual.formatConfig?.tooltip, visual.dataConfig, pages]
  );
  const { popover: tooltipPopover, show: showTooltipHover, hide: hideTooltipHover } = useTooltipHover(150);

  const onChartMouseOver = useCallback((params: any) => {
    if (!resolvedTooltipPage || !params) return;
    const catRaw = params.name ?? params.data?.name;
    const categoryValue = typeof catRaw === 'string' || typeof catRaw === 'number' ? catRaw : undefined;
    // Legenda só é um filtro válido quando o visual de fato separa séries por ela.
    const legendValue = visual.dataConfig.legendField && queryResult.series.length > 1 ? params.seriesName : undefined;
    // v0.10 Rodada 2 (seams F↔G): quando o visual tem hierarquia de drill, o filtro
    // temporário usa o nível atual + todo o drillPath (`resolveHoverDrillFilters`),
    // nunca o `xAxisField` cru — senão um ponto "2024 Trim 1" expandido filtraria
    // errado pelo rótulo concatenado. Sem hierarquia, mantém o Filter simples de antes.
    const hoverDrillFilters = drill.resolveHoverDrillFilters(catRaw);
    const tempFilters = buildTemporaryFilters(visual.dataConfig.tableId, {
      categoryField: hoverDrillFilters.length > 0 ? undefined : visual.dataConfig.xAxisField,
      categoryValue: hoverDrillFilters.length > 0 ? undefined : categoryValue,
      legendField: visual.dataConfig.legendField,
      legendValue,
    });
    const nativeEvent = params.event?.event as MouseEvent | undefined;
    showTooltipHover({
      pageId: resolvedTooltipPage.id,
      filters: tempFilters,
      drillFilters: hoverDrillFilters,
      anchor: { x: nativeEvent?.clientX ?? 0, y: nativeEvent?.clientY ?? 0 },
    });
  }, [resolvedTooltipPage, visual.dataConfig, queryResult.series.length, showTooltipHover, drill.resolveHoverDrillFilters]);

  const onChartMouseOut = useCallback(() => {
    hideTooltipHover();
  }, [hideTooltipHover]);

  const onEvents = useMemo(() => ({
    click: onChartClick,
    mouseover: onChartMouseOver,
    mouseout: onChartMouseOut,
    contextmenu: drill.handleContextMenu,
  }), [onChartClick, onChartMouseOver, onChartMouseOut, drill.handleContextMenu]);

  // Célula de tabela/matriz sob o mouse abre a mesma dica de página (debounce de 150ms).
  // `field` por padrão é o eixo X (linha da matriz); tabelas simples passam a própria coluna.
  const onCellMouseEnter = useCallback(
    (e: React.MouseEvent, categoryValue: unknown, legendValue?: unknown, field: string | undefined = visual.dataConfig.xAxisField) => {
      if (!resolvedTooltipPage) return;
      const tempFilters = buildTemporaryFilters(visual.dataConfig.tableId, {
        categoryField: field,
        categoryValue,
        legendField: visual.dataConfig.legendField,
        legendValue,
      });
      showTooltipHover({
        pageId: resolvedTooltipPage.id,
        filters: tempFilters,
        anchor: { x: e.clientX, y: e.clientY },
      });
    },
    [resolvedTooltipPage, visual.dataConfig, showTooltipHover]
  );
  const onCellMouseLeave = useCallback(() => hideTooltipHover(), [hideTooltipHover]);
  // v0.10 Rodada 2 (seams F↔G): a matriz hierárquica não tinha dica de página —
  // o hover numa linha filtra pelo caminho INTEIRO (todos os níveis acima), via
  // o mecanismo de drill (`drill.renderMatrix`'s onRowHover já traz os filtros prontos).
  const onMatrixRowHover = useCallback(
    (e: React.MouseEvent, drillFilters: DrillFilterSpec[]) => {
      if (!resolvedTooltipPage) return;
      showTooltipHover({
        pageId: resolvedTooltipPage.id,
        filters: [],
        drillFilters,
        anchor: { x: e.clientX, y: e.clientY },
      });
    },
    [resolvedTooltipPage, showTooltipHover]
  );
  const tooltipPopoverPage = tooltipPopover ? pages.find(p => p.id === tooltipPopover.pageId) : undefined;

  // Build ECharts Options based on visual.type
  // v0.12 Rodada 3 Frente F: a construção de cada tipo de gráfico vira uma
  // função pura testável em `visuals/chartOptions/*.ts` — este `useMemo` só
  // resolve o `activeMeasure` da pizza (igual ao código original) e delega.
  const pieActiveMeasure = useMemo(() => {
    const yFieldName = visual.dataConfig.yAxisFields?.[0] || '';
    return measures.find(
      m => m.name.toLowerCase() === yFieldName.toLowerCase() || `Σ ${m.name}`.toLowerCase() === yFieldName.toLowerCase()
    );
  }, [visual.dataConfig.yAxisFields, measures]);

  const echartsOption = useMemo(
    () =>
      buildEChartsOption({
        visual,
        queryResult,
        nativeScatterResult,
        activePalette,
        isDarkMode,
        currSymbol,
        t: { blank: t.matrix.blank, uncategorized: t.common.uncategorized, noDataToDisplay: t.visualCard.noDataToDisplay, value: t.common.value },
        isCurrencyField,
        activeMeasure: pieActiveMeasure,
      }),
    [visual.type, visual.title, visual.dataConfig, visual.formatConfig, queryResult, nativeScatterResult, activePalette, isDarkMode, currSymbol, t, pieActiveMeasure]
  );


  // ===========================================================================
  // v0.13 Rodada 2, Frente D (docs/V013.md §D): exportação de dados do
  // visual (CSV/XLSX), PNG e PDF do relatório (este último em Ribbon.tsx).
  // `buildVisualExportTable` monta os dados AGREGADOS que o visual mostra
  // (categorias+séries já filtradas/ordenadas, ou a tabela/matriz como
  // aparece) — NUNCA refaz o cálculo, só reaproveita o que já foi
  // calculado para desenhar o visual (ver doc de `export/mod.rs`, Rust,
  // que recusa a repetir essa lógica também).
  // ===========================================================================
  const echartsRef = useRef<any>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const isHtmlVisual =
    visual.type === 'table' ||
    visual.type === 'matrix' ||
    visual.type === 'card' ||
    visual.type === 'kpi' ||
    visual.type === 'multi-card' ||
    visual.type === 'slicer';
  const isExportableVisual = visual.type !== 'textbox' && visual.type !== 'action-button';

  const buildVisualExportTable = useCallback(async () => {
    if (visual.type === 'table') {
      const srcTable = tables.find(t => t.id === visual.dataConfig.tableId);
      const fields = (srcTable?.columns || []).slice(0, 6).map(c => c.name);
      if (fields.length === 0) return null;
      const sortMeta = srcTable?.columns.find(c => fieldMatches(c.name, visual.dataConfig.sortField));
      try {
        const res = await queryTableNative({
          tableId: visual.dataConfig.tableId,
          rawFields: fields,
          filters: toNativeFilters(filters),
          sortField: visual.dataConfig.sortField,
          sortByColumn: sortMeta?.sortByColumn,
          sortOrder: visual.dataConfig.sortOrder === 'desc' ? 'desc' : 'asc',
          topN: visual.dataConfig.limit || 0,
          offset: 0,
          // Exporta a tabela inteira, não só a página atual na tela.
          limit: 200000,
        });
        const rows = res.rows.map(r => Object.fromEntries(res.columns.map((c, i) => [c, r.values[i]])));
        return buildExportFromRawRows(fields, rows, tables, measures);
      } catch {
        return null;
      }
    }
    if (visual.type === 'card' || visual.type === 'kpi') {
      const label = visual.dataConfig.yAxisFields?.[0] || t.common.value;
      return buildExportFromCategorySeries(
        t.common.total,
        [visual.title || t.common.total],
        [{ name: label, data: [queryResult.summaryValue ?? null] }],
        tables,
        measures
      );
    }
    if (!isExportableVisual) return null;
    return buildExportFromCategorySeries(
      visual.dataConfig.xAxisField || t.common.uncategorized,
      queryResult.categories,
      queryResult.series,
      tables,
      measures
    );
  }, [visual, tables, measures, filters, queryResult, isExportableVisual, t]);

  const dataUrlToBytes = (dataUrl: string): Uint8Array => {
    const base64 = dataUrl.split(',')[1] || '';
    const binary = atob(base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    return bytes;
  };

  /** Renderiza o visual em PNG a 2x: ECharts via `getDataURL` (pede isso
   * nativamente, sem reamostrar um canvas); visuais HTML (tabela, cartão,
   * matriz) via `html-to-image` (funciona sobre DOM comum no WebKitGTK,
   * diferente de abordagens baseadas em `<canvas>`/`drawWindow`). */
  const captureVisualPng = useCallback(async (): Promise<Uint8Array> => {
    if (!isHtmlVisual && echartsRef.current) {
      const inst = echartsRef.current.getEchartsInstance();
      const dataUrl = inst.getDataURL({ type: 'png', pixelRatio: 2, backgroundColor: isDarkMode ? '#1e293b' : '#ffffff' });
      return dataUrlToBytes(dataUrl);
    }
    if (!contentRef.current) throw new Error('Visual sem conteúdo para capturar.');
    const dataUrl = await toPng(contentRef.current, {
      pixelRatio: 2,
      backgroundColor: isDarkMode ? '#1e293b' : '#ffffff',
      cacheBust: true,
    });
    return dataUrlToBytes(dataUrl);
  }, [isHtmlVisual, isDarkMode]);

  const handleExportCsv = useCallback(async () => {
    const table = await buildVisualExportTable();
    if (!table || !table.rows.length) return;
    const path = await pickSaveVisualDataDialog(exportFileName(visual.title, 'csv'), 'csv');
    if (!path) return;
    await exportVisualCsv(table.columns, table.rows, path);
  }, [buildVisualExportTable, visual.title]);

  const handleExportXlsx = useCallback(async () => {
    const table = await buildVisualExportTable();
    if (!table || !table.rows.length) return;
    const path = await pickSaveVisualDataDialog(exportFileName(visual.title, 'xlsx'), 'xlsx');
    if (!path) return;
    await exportVisualXlsx(table.columns, table.rows, path);
  }, [buildVisualExportTable, visual.title]);

  const handleCopyImage = useCallback(async () => {
    try {
      const bytes = await captureVisualPng();
      if (
        typeof navigator !== 'undefined' &&
        navigator.clipboard &&
        'write' in navigator.clipboard &&
        typeof ClipboardItem !== 'undefined'
      ) {
        const blob = new Blob([bytes.buffer as ArrayBuffer], { type: 'image/png' });
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob })]);
      }
    } catch {
      // A API de área de transferência de imagem pode não existir no
      // WebKitGTK (Linux) — silencioso de propósito para não travar a UI.
    }
  }, [captureVisualPng]);

  const handleSavePng = useCallback(async () => {
    try {
      const bytes = await captureVisualPng();
      const path = await pickSaveVisualPngDialog(exportFileName(visual.title, 'png'));
      if (!path) return;
      await saveBinaryFile(path, bytes);
    } catch {
      // Falha de captura (ex.: ECharts ainda não montado) — não trava a UI.
    }
  }, [captureVisualPng, visual.title]);

  return (
    <div
      ref={cardRef}
      data-visual-id={visual.id}
      {...drill.hoverProps}
      onClick={(e) => {
        e.stopPropagation();
        if (didDragMoveRef.current) {
          didDragMoveRef.current = false;
          return;
        }
        onSelect(visual.id, e.shiftKey || e.ctrlKey || e.metaKey);
      }}
      onMouseDown={(e) => {
        if (isMobile) return;
        const target = e.target as HTMLElement;
        if (target.closest('button') || target.closest('input') || target.closest('select') || target.closest('td') || target.closest('th')) {
          return;
        }
        handleMouseDownDrag(e);
      }}
      style={{
        position: isMobile ? 'relative' : isFocused ? 'fixed' : 'absolute',
        top: isMobile ? undefined : isFocused ? 70 : visual.y,
        left: isMobile ? undefined : isFocused ? 70 : visual.x,
        width: isMobile ? '100%' : isFocused ? 'calc(100vw - 140px)' : visual.w,
        height: isMobile ? '100%' : isFocused ? 'calc(100vh - 140px)' : visual.h,
        zIndex: isFocused ? 9999 : isSelected ? 20 : visual.zIndex || 1,
        contain: isFocused || isDragging ? undefined : 'layout style',
        backgroundColor: visual.formatConfig.backgroundColor && visual.formatConfig.backgroundColor !== '#ffffff'
          ? visual.formatConfig.backgroundColor
          : (isDarkMode ? '#1e293b' : '#ffffff'),
        borderColor: isSelected
          ? '#eab308'
          : visual.formatConfig.borderColor || (isDarkMode ? '#334155' : '#e2e8f0'),
        borderRadius: visual.formatConfig.borderRadius ?? 8,
      }}
      className={`group flex flex-col border shadow-xs ${
        isMobile ? 'cursor-default' : 'cursor-grab active:cursor-grabbing'
      } ${isSelected ? 'ring-2 ring-amber-400' : ''} ${
        isMultiSelected ? 'ring-offset-1 ring-offset-sky-500/40' : ''
      } ${
        isDragging ? 'opacity-90 shadow-2xl ring-2 ring-amber-500 cursor-grabbing' : ''
      }`}
    >
      {/* Visual Header / Title Bar */}
      <div
        onMouseDown={isMobile ? undefined : handleMouseDownDrag}
        className={`flex items-center justify-between px-2.5 py-1.5 border-b border-slate-100 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-800/80 select-none ${
          isMobile ? 'cursor-default' : 'cursor-move'
        } transition-colors ${isDragging ? 'bg-amber-100/70 dark:bg-amber-950/70' : 'hover:bg-slate-100/90 dark:hover:bg-slate-700/80'}`}
        title={isMobile ? visual.title : 'Clique e arraste para mover o visual pelo canvas'}
      >
        <div className="flex items-center gap-1.5 overflow-hidden">
          {!isMobile && <GripVertical className="w-3.5 h-3.5 text-slate-400 shrink-0" />}
          <span className="w-2 h-2 rounded-full bg-amber-500 shrink-0"></span>
          <span className="text-xs font-semibold text-slate-800 dark:text-slate-100 truncate" title={visual.title}>
            {visual.title}
          </span>
          {visual.type === 'scatter' && nativeScatterResult?.sampled && (
            <span
              className="shrink-0 text-[10px] font-medium text-amber-700 dark:text-amber-400 bg-amber-100 dark:bg-amber-950/60 border border-amber-300 dark:border-amber-800 rounded px-1 py-0.5"
              title="Como no Power BI Desktop, a dispersão amostra os pontos de forma determinística para não sobrecarregar o gráfico; o cálculo do motor já considera todos os pontos."
            >
              mostrando {nativeScatterResult.points.length.toLocaleString('pt-BR')} de{' '}
              {nativeScatterResult.totalPoints.toLocaleString('pt-BR')} pontos
            </span>
          )}
        </div>

        {/* Action Buttons */}
        <div className="flex items-center gap-1 opacity-80 group-hover:opacity-100">
          {drill.header}
          <button
            onClick={(e) => {
              e.stopPropagation();
              setShowRawTable(!showRawTable);
            }}
            title={showRawTable ? t.visualCard.viewChart : t.visualCard.viewTable}
            className="p-1 text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-100 hover:bg-slate-200/60 dark:hover:bg-slate-700/60 rounded"
          >
            {showRawTable ? <BarChart3 className="w-3.5 h-3.5" /> : <TableIcon className="w-3.5 h-3.5" />}
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              pinVisualToDashboard(visual.id, activePageId, visual.title);
            }}
            title="Dashboard"
            className="p-1 text-slate-500 dark:text-slate-400 hover:text-amber-600 dark:hover:text-amber-400 hover:bg-slate-200/60 dark:hover:bg-slate-700/60 rounded"
          >
            <Pin className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              const primaryField = visual.dataConfig.xAxisField || 'Categoria';
              const primaryVal = queryResult.categories[0] || 'Geral';
              setDrillPop(prev => (prev ? null : { field: primaryField, value: primaryVal }));
            }}
            title={t.visualCard.drillthrough}
            className={`p-1 rounded transition-colors ${
              drillPop ? 'text-amber-600 bg-amber-100 dark:bg-amber-950/60 font-bold' : 'text-slate-500 dark:text-slate-400 hover:text-amber-600 dark:hover:text-amber-400 hover:bg-slate-200/60 dark:hover:bg-slate-700/60'
            }`}
          >
            <Target className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              setIsVisualCalcModalOpen(true);
            }}
            title={t.visualCard.openCalcModal}
            className={`p-1 rounded transition-colors ${
              ((visual.dataConfig?.visualCalculations?.length ?? 0) > 0 || (visual.visualCalculations?.length ?? 0) > 0)
                ? 'text-amber-600 bg-amber-100 dark:bg-amber-950/60 font-bold ring-1 ring-amber-300 dark:ring-amber-500'
                : 'text-slate-500 dark:text-slate-400 hover:text-amber-600 dark:hover:text-amber-400 hover:bg-slate-200/60 dark:hover:bg-slate-700/60'
            }`}
          >
            <Calculator className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              setIsFocused(!isFocused);
            }}
            title={isFocused ? t.visualCard.restoreSize : t.visualCard.focusMode}
            className="p-1 text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-100 hover:bg-slate-200/60 dark:hover:bg-slate-700/60 rounded"
          >
            {isFocused ? <Minimize2 className="w-3.5 h-3.5" /> : <Maximize2 className="w-3.5 h-3.5" />}
          </button>
          <button
            onClick={(e) => {
              e.stopPropagation();
              deleteVisual(visual.id);
            }}
            title={t.visualCard.deleteVisual}
            className="p-1 text-slate-400 hover:text-red-600 dark:hover:text-red-400 hover:bg-slate-200/60 dark:hover:bg-slate-700/60 rounded"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
          {(sortKind !== 'none' || isExportableVisual) && (
            <VisualSortMenu
              fields={sortKind === 'fields' ? sortableFields : []}
              activeField={effectiveSort.field}
              activeOrder={effectiveSort.order}
              onSelectField={f => applySortPatch(patchForField(visual, f))}
              onSelectOrder={o => applySortPatch(patchForOrder(visual, effectiveSort, o))}
              showSortDirection={sortKind !== 'none'}
              exportActions={
                isExportableVisual
                  ? {
                      onExportCsv: handleExportCsv,
                      onExportXlsx: handleExportXlsx,
                      onCopyImage: handleCopyImage,
                      onSavePng: handleSavePng,
                    }
                  : undefined
              }
            />
          )}
        </div>
      </div>

      {/* Visual Content Body */}
      <div
        ref={contentRef}
        className={`flex-1 min-h-0 w-full p-2 overflow-hidden flex flex-col ${
          visual.type === 'matrix' || visual.type === 'table' || showRawTable ? '' : 'justify-center'
        }`}
      >
        {queryError ? (
          <div className="p-3 rounded-lg bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-900 text-red-700 dark:text-red-300 text-[11px] overflow-auto">
            <div className="font-bold mb-1">Erro ao calcular visual</div>
            <div className="font-mono break-words">{queryError}</div>
          </div>
        ) : showRawTable ? (
          <div className="w-full h-full overflow-auto text-xs">
            <table className="min-w-full divide-y divide-slate-200 dark:divide-slate-700 text-left">
              <thead className="bg-slate-50 dark:bg-slate-800 sticky top-0">
                <tr>
                  {queryResult.rawRows[0] &&
                    Object.keys(queryResult.rawRows[0]).slice(0, 7).map(col => (
                      <th key={col} className="px-2 py-1 font-semibold text-slate-700 dark:text-slate-200">
                        {col}
                      </th>
                    ))}
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800 bg-white dark:bg-slate-900">
                {queryResult.rawRows.slice(0, 30).map((row, i) => (
                  <tr key={i} className="hover:bg-slate-50 dark:hover:bg-slate-800/60">
                    {Object.keys(row).slice(0, 7).map(col => (
                      <td key={col} className="px-2 py-1 text-slate-600 dark:text-slate-300 truncate max-w-[120px]">
                        {row[col] === null || row[col] === undefined
                          ? (visual.formatConfig?.showBlankAsZero ? (isCurrencyField(col) ? formatCurrency(0) : '0') : '')
                          : typeof row[col] === 'number' && isCurrencyField(col)
                          ? formatCurrency(row[col])
                          : String(row[col] ?? '')}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : visual.type === 'action-button' ? (
          <ActionButtonVisual visual={visual} activePageId={activePageId} />
        ) : visual.type === 'textbox' ? (
          <TextboxVisual visual={visual} />
        ) : visual.type === 'card' || visual.type === 'kpi' ? (
          <CardKpiVisual
            visual={visual}
            summaryValue={queryResult.summaryValue}
            measures={measures}
            isCurrencyField={isCurrencyField}
            currSymbol={currSymbol}
            totalLabelText={t.common.total}
          />
        ) : visual.type === 'multi-card' ? (
          <MultiCardVisual
            visual={visual}
            categories={queryResult.categories}
            series={queryResult.series}
            measures={measures}
            isCurrencyField={isCurrencyField}
            currSymbol={currSymbol}
          />
        ) : visual.type === 'slicer' ? (
          <SlicerVisual
            visual={visual}
            tables={tables}
            categories={queryResult.categories}
            categoryKeys={(queryResult as { categoryKeys?: unknown[][] }).categoryKeys}
            onClearSelection={(visualId) => updateSlicerSelection(visualId, { selectedValues: [], between: {} })}
            selectFieldLabelText={t.visualCard.selectField}
            clearLabelText={t.common.clear}
          />
        ) : visual.type === 'matrix' && drill.renderMatrix ? (
          drill.renderMatrix(isCurrencyField, onMatrixRowHover, onCellMouseLeave)
        ) : visual.type === 'matrix' ? (
          <LegacyMatrixVisual
            visual={visual}
            categories={queryResult.categories}
            series={queryResult.series}
            measures={measures}
            isCurrencyField={isCurrencyField}
            setCrossFilter={setCrossFilter}
            onCellMouseEnter={onCellMouseEnter}
            onCellMouseLeave={onCellMouseLeave}
            expandedMatrixRows={expandedMatrixRows}
            setExpandedMatrixRows={setExpandedMatrixRows}
            expandedMatrixChildRows={expandedMatrixChildRows}
            sortColumnHintText={t.visualCard.sortColumnHint}
            ariaSortFor={ariaSortFor}
            renderSortArrow={renderSortArrow}
            onHeaderSortClick={(field) => applySortPatch(patchForHeaderClick(visual, field))}
          />
        ) : visual.type === 'table' ? (
          <TableVisual
            visual={visual}
            nativeTableResult={nativeTableResult}
            tableOffset={tableOffset}
            setTableOffset={setTableOffset}
            nativeTablePageSize={NATIVE_TABLE_PAGE_SIZE}
            isCurrencyField={isCurrencyField}
            setCrossFilter={setCrossFilter}
            onDrillPopoverRequest={(field, value) => setDrillPop({ field, value })}
            onCellMouseEnter={onCellMouseEnter}
            onCellMouseLeave={onCellMouseLeave}
            sortColumnHintText={t.visualCard.sortColumnHint}
            blankText={t.matrix.blank}
            loadingText="Carregando…"
            ariaSortFor={ariaSortFor}
            renderSortArrow={renderSortArrow}
            onHeaderSortClick={(field) => applySortPatch(patchForHeaderClick(visual, field))}
          />
        ) : (
          <ErrorBoundary fallbackTitle="Falha na renderização deste gráfico">
            <ReactECharts
              ref={echartsRef}
              key={`${visual.id}_${visual.type}`}
              option={resolvedTooltipPage ? { ...echartsOption, tooltip: { show: false } } : echartsOption}
              notMerge={true}
              lazyUpdate={true}
              onEvents={onEvents}
              style={{ width: '100%', height: '100%' }}
              opts={{ renderer: 'canvas' }}
            />
          </ErrorBoundary>
        )}
      </div>

      {drill.overlay}

      {/* Floating Interactive Drill-Through Popover */}
      {drillPop && (
        <div
          onClick={(e) => e.stopPropagation()}
          onMouseDown={(e) => e.stopPropagation()}
          className="absolute z-50 bottom-2 right-2 min-w-[240px] max-w-[300px] bg-slate-900/95 backdrop-blur-md text-white rounded-xl shadow-2xl p-3 border border-slate-700 text-xs flex flex-col gap-2 animate-in fade-in zoom-in-95"
        >
          <div className="flex items-center justify-between border-b border-slate-700/80 pb-1.5">
            <div className="flex items-center gap-1.5 font-bold text-amber-400">
              <Target className="w-3.5 h-3.5" />
              <span>Detalhamento (Drill-Through)</span>
            </div>
            <button
              onClick={() => setDrillPop(null)}
              className="text-slate-400 hover:text-white px-1 font-bold text-xs cursor-pointer"
              title="Fechar"
            >
              ✕
            </button>
          </div>

          <div className="text-[11px] text-slate-300 leading-snug">
            Filtrar por <strong className="text-white">{drillPop.field}</strong> ={' '}
            <span className="text-amber-300 font-mono font-bold">
              "{drillPop.value === null ? t.matrix.blank : String(drillPop.value)}"
            </span>
          </div>

          {targetPages.length > 0 ? (
            <div className="flex flex-col gap-1 max-h-40 overflow-y-auto pr-0.5 mt-0.5">
              <span className="text-[10px] uppercase tracking-wider text-slate-400 font-semibold">
                Navegar para página detalhada:
              </span>
              {targetPages.map(page => {
                const isRecommended =
                  page.drillthroughConfig?.isDrillthroughPage ||
                  page.name.toLowerCase().includes('detalh');
                return (
                  <button
                    key={page.id}
                    onClick={() => {
                      executeDrillthrough(page.id, drillPop.field, drillPop.value, visual.title);
                      setDrillPop(null);
                    }}
                    className={`flex items-center justify-between px-2.5 py-1.5 rounded-lg text-left text-xs font-semibold transition-all group cursor-pointer ${
                      isRecommended
                        ? 'bg-amber-500 hover:bg-amber-400 text-slate-950 shadow-xs ring-1 ring-amber-300'
                        : 'bg-slate-800 hover:bg-slate-700 text-slate-200 hover:text-white'
                    }`}
                  >
                    <div className="flex items-center gap-1.5 truncate">
                      {isRecommended && <Target className="w-3 h-3 shrink-0" />}
                      <span className="truncate">{page.name}</span>
                    </div>
                    <ArrowRight className="w-3 h-3 opacity-70 group-hover:opacity-100 group-hover:translate-x-0.5 transition-transform shrink-0" />
                  </button>
                );
              })}
            </div>
          ) : (
            <div className="text-[11px] text-slate-400 py-1">
              Nenhuma outra página para navegar. Crie uma nova página de detalhes na barra inferior.
            </div>
          )}
        </div>
      )}

      {/* Report Page Tooltip: popover flutuante com a página de dica em miniatura */}
      {tooltipPopover && tooltipPopoverPage && (
        <TooltipPopover page={tooltipPopoverPage} filters={tooltipPopover.filters} drillFilters={tooltipPopover.drillFilters} anchor={tooltipPopover.anchor} />
      )}

      {/* Resize Handle Indicator */}
      {isSelected && !isFocused && !isMobile && (
        <>
          <div className="absolute -top-1 -left-1 w-2.5 h-2.5 bg-amber-500 rounded-full border border-white"></div>
          <div className="absolute -top-1 -right-1 w-2.5 h-2.5 bg-amber-500 rounded-full border border-white"></div>
          <div className="absolute -bottom-1 -left-1 w-2.5 h-2.5 bg-amber-500 rounded-full border border-white"></div>
          <div
            onMouseDown={handleMouseDownResize}
            className="absolute -bottom-1.5 -right-1.5 w-3 h-3 bg-amber-500 rounded-full border-2 border-white cursor-se-resize shadow-xs hover:scale-125 transition-transform"
            title="Arraste para redimensionar"
          ></div>
        </>
      )}

      {/* Visual Calculation Editor Modal */}
      {isVisualCalcModalOpen && (
        <VisualCalculationModal
          visual={visual}
          isOpen={true}
          onClose={() => setIsVisualCalcModalOpen(false)}
          onSave={(updatedCalcs) => {
            updateVisual(visual.id, {
              visualCalculations: updatedCalcs,
              dataConfig: {
                ...visual.dataConfig,
                visualCalculations: updatedCalcs,
              },
            });
          }}
        />
      )}
    </div>
  );
});

/** Dedicated background decoration path: never initializes data/chart hooks. */
export const VisualCard: React.FC<VisualCardProps> = React.memo((props) => {
  const { visual, isSelected, isMobile, isTooltipPreview, onSelect } = props;
  const arrow = visual.type === 'arrow';
  if (visual.type !== 'rectangle' && !arrow) return <DataVisualCard {...props} />;
  if (visual.formatConfig.hidden) return null;
  const color = visual.formatConfig.backgroundColor || '';
  if (!/^#[0-9a-f]{6}$/i.test(color)) return null;
  const stroke = visual.formatConfig.borderColor || '';
  if (arrow && !/^#[0-9a-f]{6}$/i.test(stroke)) return null;
  return <div
    data-visual-id={visual.id}
    data-testid={arrow ? 'decorative-arrow' : 'background-rectangle'}
    aria-hidden={isTooltipPreview || undefined}
    onClick={isTooltipPreview ? undefined : (event) => {
      event.stopPropagation();
      onSelect(visual.id, event.shiftKey || event.ctrlKey || event.metaKey);
    }}
    style={{
      position: isMobile ? 'relative' : 'absolute',
      left: isMobile ? undefined : visual.x,
      top: isMobile ? undefined : visual.y,
      width: isMobile ? '100%' : visual.w,
      height: isMobile ? 'auto' : visual.h,
      aspectRatio: isMobile ? `${visual.w}/${visual.h}` : undefined,
      zIndex: arrow ? 12 : 0,
      backgroundColor: arrow ? undefined : color,
      outline: isSelected ? '2px solid #eab308' : undefined,
    }}
  >{arrow && <svg viewBox="0 0 200 24" preserveAspectRatio="none" width="100%" height="100%" aria-hidden="true">
    <path d="M1 7 H185 V1 L199 12 L185 23 V17 H1 Z" fill={color} stroke={stroke} strokeWidth={1} vectorEffect="non-scaling-stroke" />
  </svg>}</div>;
});
