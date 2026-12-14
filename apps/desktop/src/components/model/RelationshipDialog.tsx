/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: diálogo de criar/editar relacionamento no padrão do
 * Power BI — as duas tabelas lado a lado com prévia das 5 primeiras
 * linhas, coluna escolhida clicando no cabeçalho da prévia, cardinalidade
 * e direção do filtro cruzado, "Tornar este relacionamento ativo". A
 * sugestão de cardinalidade vem do motor Rust (`columnUniqueness`,
 * recalculada a cada troca de tabela/coluna, nunca travando a UI se o
 * comando falhar — cai no cálculo local de `relationshipRules.ts`).
 * Nada é salvo sem o usuário confirmar "Salvar" (ver docs/V013.md,
 * "nada muda em silêncio").
 */
import React, { useEffect, useState } from 'react';
import { Link2, Sparkles, AlertTriangle, X } from 'lucide-react';
import { Relationship, Table } from '../../types/bi';
import {
  suggestCardinality,
  suggestCardinalityFromStats,
  checkRelationshipCardinality,
  checkRelationshipCardinalityFromStats,
  UniquenessStats,
} from '../../lib/relationshipRules';
import { columnUniqueness } from '../../bridge/tauriBridge';

export type RelationshipCardinality = Relationship['cardinality'];

export interface RelationshipDraftSeed {
  fromTableId?: string;
  fromColumn?: string;
  toTableId?: string;
  toColumn?: string;
}

interface RelationshipDialogProps {
  tables: Table[];
  /** Presente = modo edição; ausente = modo criação. */
  editing?: Relationship;
  /** Pré-seleção opcional (ex.: vinda do arrastar-coluna no diagrama). */
  seed?: RelationshipDraftSeed;
  existingRelationships: Relationship[];
  onClose: () => void;
  onCreate: (rel: Relationship) => void;
  onUpdate: (
    id: string,
    partial: Partial<Pick<Relationship, 'fromTable' | 'fromColumn' | 'toTable' | 'toColumn' | 'cardinality' | 'crossFilterDirection' | 'isActive'>>,
    opts?: { force?: boolean }
  ) => { ok: boolean; message?: string; suggested?: RelationshipCardinality };
}

function resolveTable(tables: Table[], ref: string | undefined): Table | undefined {
  if (!ref) return undefined;
  return tables.find(t => t.id === ref || t.name === ref);
}

export const RelationshipDialog: React.FC<RelationshipDialogProps> = ({
  tables,
  editing,
  seed,
  existingRelationships,
  onClose,
  onCreate,
  onUpdate,
}) => {
  const initialFromTable = resolveTable(tables, editing?.fromTable ?? seed?.fromTableId) ?? tables[0];
  const initialToTable =
    resolveTable(tables, editing?.toTable ?? seed?.toTableId) ?? tables.find(t => t.id !== initialFromTable?.id) ?? tables[0];

  const [fromTableId, setFromTableId] = useState(initialFromTable?.id || '');
  const [fromColumn, setFromColumn] = useState(editing?.fromColumn ?? seed?.fromColumn ?? initialFromTable?.columns[0]?.name ?? '');
  const [toTableId, setToTableId] = useState(initialToTable?.id || '');
  const [toColumn, setToColumn] = useState(editing?.toColumn ?? seed?.toColumn ?? initialToTable?.columns[0]?.name ?? '');
  const [cardinality, setCardinality] = useState<RelationshipCardinality>(editing?.cardinality ?? 'N:1');
  const [crossFilterDirection, setCrossFilterDirection] = useState<Relationship['crossFilterDirection']>(
    editing?.crossFilterDirection ?? 'single'
  );
  const [isActive, setIsActive] = useState(editing?.isActive ?? true);
  const [cardinalityTouched, setCardinalityTouched] = useState(!!editing);
  const [reason, setReason] = useState('');
  const [reasonSource, setReasonSource] = useState<'engine' | 'local' | null>(null);
  const [latestStats, setLatestStats] = useState<{ from: UniquenessStats; to: UniquenessStats } | null>(null);
  const [submitError, setSubmitError] = useState<{ message: string; suggested?: RelationshipCardinality } | null>(null);

  const fromTable = tables.find(t => t.id === fromTableId);
  const toTable = tables.find(t => t.id === toTableId);

  // Sugestão de cardinalidade recalculada a cada troca de tabela ou
  // coluna (criar e editar) — primeiro tenta o motor Rust
  // (`column_uniqueness`, tabela inteira via DuckDB); se falhar (fora do
  // Tauri, sync em andamento, etc.) cai no cálculo local sobre o preview
  // do frontend. Nunca aplica a cardinalidade sem o usuário poder ver o
  // motivo, e só a troca automaticamente enquanto ele não tiver escolhido
  // manualmente (`cardinalityTouched`).
  useEffect(() => {
    let cancelled = false;
    if (!fromTable || !toTable || !fromColumn || !toColumn) return;
    const fromLabel = `${fromTable.name}[${fromColumn}]`;
    const toLabel = `${toTable.name}[${toColumn}]`;

    async function recompute() {
      try {
        const [fromStats, toStats] = await Promise.all([
          columnUniqueness(fromTable!.name, fromColumn),
          columnUniqueness(toTable!.name, toColumn),
        ]);
        if (cancelled) return;
        setLatestStats({ from: fromStats, to: toStats });
        const suggestion = suggestCardinalityFromStats(fromLabel, fromStats, toLabel, toStats);
        setReasonSource('engine');
        setReason(suggestion.reason);
        if (!cardinalityTouched && suggestion.reason) setCardinality(suggestion.cardinality);
      } catch {
        if (cancelled) return;
        const suggestion = suggestCardinality(fromTable, fromColumn, toTable, toColumn);
        setLatestStats(null);
        setReasonSource('local');
        setReason(suggestion.reason);
        if (!cardinalityTouched && suggestion.reason) setCardinality(suggestion.cardinality);
      }
    }
    recompute();
    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fromTable?.id, toTable?.id, fromColumn, toColumn, cardinalityTouched]);

  // 1:1 é sempre bidirecional no motor — reflete isso na UI em vez de
  // deixar o usuário escolher "Única" e o motor ignorar em silêncio.
  useEffect(() => {
    if (cardinality === '1:1' && crossFilterDirection !== 'both') {
      setCrossFilterDirection('both');
    }
  }, [cardinality, crossFilterDirection]);

  const handleFromTableChange = (id: string) => {
    setFromTableId(id);
    const tbl = tables.find(t => t.id === id);
    if (tbl && !tbl.columns.some(c => c.name === fromColumn)) {
      setFromColumn(tbl.columns[0]?.name || '');
    }
  };
  const handleToTableChange = (id: string) => {
    setToTableId(id);
    const tbl = tables.find(t => t.id === id);
    if (tbl && !tbl.columns.some(c => c.name === toColumn)) {
      setToColumn(tbl.columns[0]?.name || '');
    }
  };

  const handleSubmit = (force: boolean) => {
    setSubmitError(null);
    if (!fromTable || !toTable || !fromColumn || !toColumn) {
      setSubmitError({ message: 'Selecione tabela e coluna dos dois lados.' });
      return;
    }
    if (fromTable.id === toTable.id && fromColumn === toColumn) {
      setSubmitError({ message: 'Não é possível relacionar uma coluna com ela mesma.' });
      return;
    }

    if (!force) {
      const fromLabel = `${fromTable.name}[${fromColumn}]`;
      const toLabel = `${toTable.name}[${toColumn}]`;
      const validity = latestStats
        ? checkRelationshipCardinalityFromStats(fromLabel, latestStats.from, toLabel, latestStats.to, cardinality)
        : checkRelationshipCardinality(fromTable, fromColumn, toTable, toColumn, cardinality);
      if (!validity.valid) {
        setSubmitError({ message: validity.message || 'Cardinalidade inválida para os dados.', suggested: validity.suggested });
        return;
      }
    }

    if (editing) {
      const result = onUpdate(
        editing.id,
        { fromTable: fromTable.name, fromColumn, toTable: toTable.name, toColumn, cardinality, crossFilterDirection, isActive },
        { force }
      );
      if (!result.ok) {
        setSubmitError({ message: result.message || 'Não foi possível salvar.', suggested: result.suggested });
        return;
      }
      onClose();
      return;
    }

    const duplicate = existingRelationships.some(
      r =>
        ((r.fromTable === fromTable.name && r.toTable === toTable.name) || (r.fromTable === fromTable.id && r.toTable === toTable.id)) &&
        r.fromColumn === fromColumn &&
        r.toColumn === toColumn
    );
    if (duplicate) {
      setSubmitError({ message: `Este relacionamento entre ${fromTable.name}[${fromColumn}] e ${toTable.name}[${toColumn}] já existe.` });
      return;
    }

    onCreate({
      id: 'rel_' + Math.random().toString(36).slice(2, 8),
      fromTable: fromTable.name,
      fromColumn,
      toTable: toTable.name,
      toColumn,
      cardinality,
      crossFilterDirection,
      isActive,
    });
    onClose();
  };

  const renderPreview = (table: Table | undefined, selectedColumn: string, onPickColumn: (name: string) => void, testId: string) => {
    if (!table) return null;
    const rows = (table.rows || []).slice(0, 5);
    return (
      <div className="border border-slate-300 dark:border-slate-700 rounded-lg overflow-hidden" data-testid={testId}>
        <div className="overflow-x-auto max-h-48">
          <table className="text-[10px] w-full">
            <thead>
              <tr className="bg-slate-100 dark:bg-slate-800">
                {table.columns.map(c => (
                  <th
                    key={c.name}
                    onClick={() => onPickColumn(c.name)}
                    data-testid={`${testId}-col-${c.name}`}
                    className={`px-2 py-1.5 text-left cursor-pointer whitespace-nowrap font-bold border-r border-slate-200 dark:border-slate-700 last:border-r-0 ${
                      selectedColumn === c.name
                        ? 'bg-amber-400 text-slate-950'
                        : 'text-slate-600 dark:text-slate-300 hover:bg-amber-100 dark:hover:bg-amber-950/40'
                    }`}
                    title="Clique para escolher esta coluna do relacionamento"
                  >
                    {c.name}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((row, i) => (
                <tr key={i} className="odd:bg-white even:bg-slate-50 dark:odd:bg-slate-900 dark:even:bg-slate-900/60">
                  {table.columns.map(c => (
                    <td
                      key={c.name}
                      className={`px-2 py-1 whitespace-nowrap border-r border-slate-100 dark:border-slate-800 last:border-r-0 ${
                        selectedColumn === c.name ? 'bg-amber-50 dark:bg-amber-950/30' : ''
                      }`}
                    >
                      {String(row[c.name] ?? '')}
                    </td>
                  ))}
                </tr>
              ))}
              {rows.length === 0 && (
                <tr>
                  <td className="px-2 py-2 text-slate-400" colSpan={table.columns.length || 1}>
                    Sem linhas na prévia.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      </div>
    );
  };

  return (
    <div className="fixed inset-0 bg-black/50 z-50 flex items-center justify-center p-4" data-testid="relationship-dialog">
      <div className="bg-white dark:bg-slate-900 rounded-2xl shadow-2xl max-w-3xl w-full p-6 text-xs space-y-4 border border-slate-200 dark:border-slate-800 text-slate-800 dark:text-slate-100">
        <div className="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 pb-3">
          <div className="flex items-center gap-2">
            <div className="p-1.5 bg-amber-500 rounded-lg text-slate-950 font-bold">
              <Link2 className="w-4 h-4" />
            </div>
            <span className="font-bold text-slate-900 dark:text-slate-100 text-sm">
              {editing ? 'Editar Relacionamento' : 'Criar Relacionamento'}
            </span>
          </div>
          <button onClick={onClose} data-testid="relationship-dialog-close" className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200">
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="font-bold text-slate-700 dark:text-slate-300 block mb-1">Tabela de Origem</label>
            <select
              value={fromTableId}
              onChange={e => handleFromTableChange(e.target.value)}
              data-testid="relationship-dialog-from-table"
              className="w-full border border-slate-300 dark:border-slate-700 rounded-lg p-2 bg-slate-50 dark:bg-slate-800 font-bold"
            >
              {tables.map(t => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
            <div className="mt-2">{renderPreview(fromTable, fromColumn, setFromColumn, 'relationship-dialog-from-preview')}</div>
          </div>

          <div>
            <label className="font-bold text-slate-700 dark:text-slate-300 block mb-1">Tabela de Destino</label>
            <select
              value={toTableId}
              onChange={e => handleToTableChange(e.target.value)}
              data-testid="relationship-dialog-to-table"
              className="w-full border border-slate-300 dark:border-slate-700 rounded-lg p-2 bg-slate-50 dark:bg-slate-800 font-bold"
            >
              {tables.map(t => (
                <option key={t.id} value={t.id}>
                  {t.name}
                </option>
              ))}
            </select>
            <div className="mt-2">{renderPreview(toTable, toColumn, setToColumn, 'relationship-dialog-to-preview')}</div>
          </div>
        </div>

        <div className="grid grid-cols-2 gap-4">
          <div>
            <label className="font-semibold text-slate-700 dark:text-slate-300 block mb-1">Cardinalidade</label>
            <select
              value={cardinality}
              onChange={e => {
                setCardinalityTouched(true);
                setCardinality(e.target.value as RelationshipCardinality);
              }}
              data-testid="relationship-dialog-cardinality"
              className="w-full border border-slate-300 dark:border-slate-700 rounded-lg p-2 bg-slate-50 dark:bg-slate-800"
            >
              <option value="N:1">Muitos para um (N:1)</option>
              <option value="1:N">Um para muitos (1:N)</option>
              <option value="1:1">Um para um (1:1)</option>
              <option value="N:N">Muitos para muitos (N:N)</option>
            </select>
            {reason && (
              <p className="text-[10px] text-amber-700 dark:text-amber-400 mt-1 flex items-start gap-1" data-testid="relationship-dialog-reason">
                <Sparkles className="w-3 h-3 shrink-0 mt-0.5" />
                <span>
                  {reasonSource === 'engine' ? 'Detectado pelo motor: ' : 'Detectado pela prévia local: '}
                  {reason}
                </span>
              </p>
            )}
          </div>

          <div>
            <label className="font-semibold text-slate-700 dark:text-slate-300 block mb-1">Direção do Filtro Cruzado</label>
            <select
              value={crossFilterDirection}
              onChange={e => setCrossFilterDirection(e.target.value as Relationship['crossFilterDirection'])}
              disabled={cardinality === '1:1'}
              data-testid="relationship-dialog-cross-filter"
              className="w-full border border-slate-300 dark:border-slate-700 rounded-lg p-2 bg-slate-50 dark:bg-slate-800 disabled:opacity-60"
            >
              <option value="single">Única</option>
              <option value="both">Ambas</option>
            </select>
            {cardinality === '1:1' && <p className="text-[10px] text-slate-500 mt-1">1:1 é sempre Ambas.</p>}
          </div>
        </div>

        <label className="flex items-center gap-2 font-semibold text-slate-700 dark:text-slate-300">
          <input type="checkbox" checked={isActive} onChange={e => setIsActive(e.target.checked)} data-testid="relationship-dialog-active" />
          Tornar este relacionamento ativo
        </label>

        {submitError && (
          <div className="p-3 bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-800 rounded-lg text-red-700 dark:text-red-300 flex items-start gap-2" data-testid="relationship-dialog-error">
            <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5" />
            <div>
              <p>{submitError.message}</p>
              {submitError.suggested && (
                <button
                  onClick={() => {
                    setCardinality(submitError.suggested!);
                    setCardinalityTouched(true);
                    setSubmitError(null);
                  }}
                  className="mt-1 underline font-semibold"
                  data-testid="relationship-dialog-use-suggested"
                >
                  Usar a cardinalidade sugerida ({submitError.suggested})
                </button>
              )}
              <button
                onClick={() => handleSubmit(true)}
                className="mt-1 ml-3 underline font-semibold"
                data-testid="relationship-dialog-force"
              >
                Salvar assim mesmo
              </button>
            </div>
          </div>
        )}

        <div className="flex justify-end gap-2 pt-3 border-t border-slate-100 dark:border-slate-800">
          <button onClick={onClose} className="px-3.5 py-2 rounded-lg border border-slate-300 dark:border-slate-700 font-medium" data-testid="relationship-dialog-cancel">
            Cancelar
          </button>
          <button
            onClick={() => handleSubmit(false)}
            className="px-4 py-2 rounded-lg bg-amber-500 hover:bg-amber-600 text-slate-950 font-bold shadow-xs"
            data-testid="relationship-dialog-save"
          >
            Salvar Relacionamento
          </button>
        </div>
      </div>
    </div>
  );
};
