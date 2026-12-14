/**
 * v0.12 Rodada 3, Frente F: filtro cruzado por clique no gráfico — extraído
 * de `VisualCard.tsx` (`onChartClick`) sem mudança de comportamento. Decide
 * "em branco" pela CHAVE TIPADA (`queryResult.categoryKeys`, `null` =
 * membro em branco) quando disponível, nunca pelo texto do rótulo — uma
 * categoria real chamada "Sem dados" tem chave própria e filtra
 * normalmente (ver `blankMember.ts`).
 */
import { useCallback } from 'react';
import { NO_DATA_PLACEHOLDER, filterValueForKey, filterValueForCategoryLabel } from './blankMember';
import type { Visual } from '../../types/bi';

export interface CrossFilterQueryResultLike {
  categoryKeys?: unknown[][];
}

export interface UseCrossFilterOptions {
  visual: Visual;
  queryResult: CrossFilterQueryResultLike;
  setCrossFilter: (tableId: string, column: string, value: unknown) => void;
  /** `drill.handlePointClick` — quando trata o clique (hierarquia de drill), o filtro cruzado normal não roda. */
  handleDrillPointClick: (params: any) => boolean;
  /** Abre o popover de drillthrough com o mesmo campo/valor do filtro aplicado. */
  onDrillPopoverRequest: (field: string, value: unknown) => void;
}

export interface UseCrossFilterResult {
  onChartClick: (params: any) => void;
}

export function useCrossFilter({
  visual,
  queryResult,
  setCrossFilter,
  handleDrillPointClick,
  onDrillPopoverRequest,
}: UseCrossFilterOptions): UseCrossFilterResult {
  const onChartClick = useCallback(
    (params: any) => {
      if (!params) return;
      if (handleDrillPointClick(params)) return;
      const catName = params.name || params.data?.name;
      const catKey: unknown = Array.isArray(params.dataIndex)
        ? undefined
        : queryResult.categoryKeys?.[params.dataIndex]?.[0];
      const placeholderCandidate = catKey === undefined ? catName : undefined;
      if (placeholderCandidate === NO_DATA_PLACEHOLDER) return;
      if (catName && visual.dataConfig.xAxisField) {
        const filterValue = catKey !== undefined ? filterValueForKey(catName, catKey) : filterValueForCategoryLabel(catName);
        setCrossFilter(visual.dataConfig.tableId, visual.dataConfig.xAxisField, filterValue);
        onDrillPopoverRequest(visual.dataConfig.xAxisField, filterValue);
      }
    },
    [visual.dataConfig.tableId, visual.dataConfig.xAxisField, setCrossFilter, handleDrillPointClick, queryResult, onDrillPopoverRequest]
  );

  return { onChartClick };
}
