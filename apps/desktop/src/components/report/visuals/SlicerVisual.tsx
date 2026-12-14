import React from 'react';
import { Filter } from 'lucide-react';
import type { Table, Visual } from '../../../types/bi';
import { SlicerBody } from '../slicer';

export interface SlicerVisualProps {
  visual: Visual;
  tables: Table[];
  categories: string[];
  categoryKeys: unknown[][] | undefined;
  onClearSelection: (visualId: string) => void;
  selectFieldLabelText: string;
  clearLabelText: string;
}

/**
 * v0.12 Rodada 3, Frente F: visual `slicer`, extraído de `VisualCard.tsx`
 * sem mudança de comportamento. `SlicerBody` já era um componente próprio
 * (`./slicer`); isto só move a moldura (rótulo do campo + botão "limpar")
 * que o envolvia dentro do `switch` do VisualCard.
 */
export const SlicerVisual: React.FC<SlicerVisualProps> = ({
  visual, tables, categories, categoryKeys, onClearSelection, selectFieldLabelText, clearLabelText,
}) => {
  const rawSlicerCol = visual.dataConfig.xAxisField || 'Canal';
  const [hintTbl, hintCol] = rawSlicerCol.includes('.')
    ? rawSlicerCol.split('.', 2)
    : [visual.dataConfig.tableId, rawSlicerCol];
  const targetTableObj = tables.find(
    tbl => tbl.id === hintTbl || tbl.name === hintTbl || tbl.id === visual.dataConfig.tableId || tbl.name === visual.dataConfig.tableId
  );
  const slicerCol = hintCol;
  const slicerColumn = targetTableObj?.columns.find(c => c.name.toLowerCase() === slicerCol.toLowerCase());
  const mode = visual.dataConfig.slicerConfig?.mode || 'dropdown';
  const hasSelection =
    mode === 'between'
      ? Boolean(visual.dataConfig.slicerConfig?.between?.start || visual.dataConfig.slicerConfig?.between?.end)
      : mode === 'relative-date'
        ? false
        : (visual.dataConfig.slicerConfig?.selectedValues?.length || 0) > 0;

  return (
    <div className="flex flex-col h-full justify-center p-2 space-y-2 overflow-auto">
      <div className="flex items-center justify-between">
        <label className="text-xs font-medium text-slate-600 dark:text-slate-300 flex items-center gap-1">
          <Filter className="w-3 h-3 text-amber-500" /> {selectFieldLabelText} {slicerCol}:
        </label>
        {hasSelection && (
          <button
            onClick={() => onClearSelection(visual.id)}
            className="text-[10px] text-amber-600 dark:text-amber-400 hover:text-amber-800 dark:hover:text-amber-300 font-semibold cursor-pointer"
          >
            {clearLabelText}
          </button>
        )}
      </div>
      <SlicerBody
        visual={visual}
        table={targetTableObj}
        column={slicerColumn}
        categories={categories}
        categoryKeys={categoryKeys}
      />
    </div>
  );
};
