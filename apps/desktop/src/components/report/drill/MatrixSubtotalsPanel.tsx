import React from 'react';
import { Visual, VisualDataConfig } from '../../../types/bi';

export interface MatrixSubtotalsPanelProps {
  visual: Visual;
  onChange: (patch: Partial<VisualDataConfig>) => void;
}

/**
 * v0.12 Rodada 4 (Frente H): "painel de formatação da matriz" — paridade com
 * Power BI Desktop (Formatação → Subtotais de linha / Subtotais de coluna →
 * "Por nível de linha/coluna" + Totais → "Totais de linha/coluna"). Só
 * renderiza para `visual.type === 'matrix'`.
 *
 * Contrato (ver `docs/V012.md` Rodada 4, Frente H):
 * - liga/desliga GERAL dos subtotais de linha e de coluna, mais uma opção
 *   POR NÍVEL (um checkbox por campo de `matrixRowFields`/`matrixColumnFields`);
 * - posição do subtotal de linha (topo/rodapé) e rótulo customizável;
 * - total geral (linha/coluna "Total") é um toggle INDEPENDENTE dos subtotais.
 * Desligar qualquer um destes só afeta o que a `HierarchicalMatrix` desenha —
 * nenhuma folha, subtotal restante ou total geral muda de valor (ver
 * `HierarchicalMatrix.tsx`, `rowSubtotalsOn`/`rowTotalsOn`/`columnTotalsOn`).
 */
export const MatrixSubtotalsPanel: React.FC<MatrixSubtotalsPanelProps> = ({ visual, onChange }) => {
  if (visual.type !== 'matrix') return null;
  const dc = visual.dataConfig;
  const mf = dc.matrixFormat ?? {};
  const rowFields = (dc.matrixRowFields?.length ? dc.matrixRowFields : [dc.xAxisField].filter(Boolean)) as string[];
  const columnFields = (dc.matrixColumnFields?.length ? dc.matrixColumnFields : [dc.legendField].filter(Boolean)) as string[];

  const patchFormat = (next: Partial<NonNullable<VisualDataConfig['matrixFormat']>>) =>
    onChange({ matrixFormat: { ...mf, ...next } });

  const rowSubtotalsMasterOn = mf.rowSubtotalsEnabled !== false;
  const columnSubtotalsMasterOn = mf.columnSubtotalsEnabled !== false;

  const setPerLevel = (axis: 'rowSubtotals' | 'columnSubtotals', fields: string[], idx: number, checked: boolean) => {
    const current = mf[axis] ?? fields.map(() => true);
    const next = fields.map((_, i) => (i === idx ? checked : current[i] ?? true));
    patchFormat({ [axis]: next } as any);
  };

  return (
    <div data-testid="matrix-subtotals-panel" className="space-y-3">
      <div className="space-y-1.5 border-t border-slate-100 dark:border-slate-800 pt-2">
        <label className="flex items-center justify-between">
          <span className="text-[11px] font-semibold text-slate-700 dark:text-slate-200">Subtotais de linha</span>
          <input
            type="checkbox"
            aria-label="Subtotais de linha"
            checked={rowSubtotalsMasterOn}
            onChange={e => patchFormat({ rowSubtotalsEnabled: e.target.checked })}
            className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
          />
        </label>
        {rowSubtotalsMasterOn && rowFields.length > 0 && (
          <div className="pl-2 space-y-1">
            <span className="text-[10px] text-slate-400">Por nível de linha</span>
            {rowFields.map((f, i) => (
              <label key={`${f}-${i}`} className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
                <span>{f}</span>
                <input
                  type="checkbox"
                  aria-label={`Subtotal do nível ${f}`}
                  checked={(mf.rowSubtotals?.[i] ?? true) !== false}
                  onChange={e => setPerLevel('rowSubtotals', rowFields, i, e.target.checked)}
                  className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
                />
              </label>
            ))}
          </div>
        )}
        {rowSubtotalsMasterOn && (
          <div className="pl-2 flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
            <span>Posição</span>
            <select
              aria-label="Posição do subtotal de linha"
              value={mf.totalPosition ?? 'last'}
              onChange={e => patchFormat({ totalPosition: e.target.value as 'first' | 'last' })}
              className="bg-slate-50 dark:bg-slate-800 border border-slate-300 dark:border-slate-700 rounded px-1.5 py-0.5 text-[11px]"
            >
              <option value="first">Em cima</option>
              <option value="last">Embaixo</option>
            </select>
          </div>
        )}
      </div>

      <div className="space-y-1.5 border-t border-slate-100 dark:border-slate-800 pt-2">
        <label className="flex items-center justify-between">
          <span className="text-[11px] font-semibold text-slate-700 dark:text-slate-200">Subtotais de coluna</span>
          <input
            type="checkbox"
            aria-label="Subtotais de coluna"
            checked={columnSubtotalsMasterOn}
            onChange={e => patchFormat({ columnSubtotalsEnabled: e.target.checked })}
            className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
          />
        </label>
        {columnSubtotalsMasterOn && columnFields.length > 0 && (
          <div className="pl-2 space-y-1">
            <span className="text-[10px] text-slate-400">Por nível de coluna</span>
            {columnFields.map((f, i) => (
              <label key={`${f}-${i}`} className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
                <span>{f}</span>
                <input
                  type="checkbox"
                  aria-label={`Subtotal da coluna ${f}`}
                  checked={(mf.columnSubtotals?.[i] ?? true) !== false}
                  onChange={e => setPerLevel('columnSubtotals', columnFields, i, e.target.checked)}
                  className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
                />
              </label>
            ))}
          </div>
        )}
      </div>

      <div className="space-y-1.5 border-t border-slate-100 dark:border-slate-800 pt-2">
        <span className="text-[11px] font-semibold text-slate-700 dark:text-slate-200 block">Totais</span>
        <label className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
          <span>Total de linha (coluna "Total" à direita)</span>
          <input
            type="checkbox"
            aria-label="Total de linha"
            checked={mf.rowTotals !== false}
            onChange={e => patchFormat({ rowTotals: e.target.checked })}
            className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
          />
        </label>
        <label className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
          <span>Total de coluna (linha "Total geral" no rodapé)</span>
          <input
            type="checkbox"
            aria-label="Total de coluna"
            checked={mf.columnTotals !== false}
            onChange={e => patchFormat({ columnTotals: e.target.checked })}
            className="rounded border-slate-300 text-amber-500 focus:ring-amber-400"
          />
        </label>
        <label className="flex items-center justify-between text-[11px] text-slate-600 dark:text-slate-300">
          <span>Rótulo</span>
          <input
            type="text"
            aria-label="Rótulo do total"
            value={mf.subtotalLabel ?? ''}
            placeholder="Total"
            onChange={e => patchFormat({ subtotalLabel: e.target.value || undefined })}
            className="w-24 bg-slate-50 dark:bg-slate-800 border border-slate-300 dark:border-slate-700 rounded px-1.5 py-0.5 text-[11px]"
          />
        </label>
      </div>
    </div>
  );
};
