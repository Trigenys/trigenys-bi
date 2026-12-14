/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: "Auto Detectar Relações" com prévia e confirmação — o
 * Power BI aplica direto, mas o contrato do Luis é "nada muda em
 * silêncio": mostra uma tabela com origem, destino, cardinalidade,
 * direção e motivo, cada linha com caixa de seleção, e só cria o que for
 * confirmado (nunca escreve no modelo antes do clique em "Aplicar").
 */
import React, { useMemo, useState } from 'react';
import { Sparkles, X } from 'lucide-react';
import { Relationship, Table } from '../../types/bi';
import { suggestCardinality } from '../../lib/relationshipRules';

export interface AutoDetectCandidate {
  key: string;
  fromTable: Table;
  fromColumn: string;
  toTable: Table;
  toColumn: string;
  cardinality: Relationship['cardinality'];
  crossFilterDirection: Relationship['crossFilterDirection'];
  reason: string;
}

/** Varre pares de tabelas por colunas com o mesmo nome (ou convenções
 * comuns: "Data"/"Date", prefixo "ID_") e devolve candidatos ainda não
 * existentes em `relationships`, com a cardinalidade/motivo já sugeridos
 * pelos dados (`suggestCardinality`). Nunca cria nada — é só a varredura
 * para a prévia; `AutoDetectPreview` decide o que aplicar. */
export function detectRelationshipCandidates(tables: Table[], relationships: Relationship[]): AutoDetectCandidate[] {
  const candidates: AutoDetectCandidate[] = [];
  const seenPairs = new Set<string>();

  for (const t1 of tables) {
    for (const t2 of tables) {
      if (t1.id === t2.id) continue;
      for (const c1 of t1.columns) {
        const match = t2.columns.find(
          c2 =>
            c2.name === c1.name &&
            (c1.name.toLowerCase() === 'data' || c1.name.toLowerCase() === 'date' || c1.name.startsWith('ID_') || c1.dataType === c2.dataType)
        );
        if (!match) continue;

        // Normaliza a ordem (dimensão/calendário primeiro) para não gerar
        // o mesmo par duas vezes (uma por tabela de partida do laço). A
        // dedupe em si usa uma chave SEM ordem (sorted ids), já que
        // `c1.name === match.name` sempre (é a condição do match acima) —
        // só a direção escolhida para exibir muda com qual lado é dim.
        const dimFirst = t2.isCalendar || t2.isDim ? [t2, match.name, t1, c1.name] : [t1, c1.name, t2, match.name];
        const [fromT, fromC, toT, toC] = dimFirst as [Table, string, Table, string];
        const pairKey = [t1.id, t2.id].sort().join('::') + '::' + c1.name;
        if (seenPairs.has(pairKey)) continue;
        seenPairs.add(pairKey);

        const alreadyExists = relationships.some(
          r =>
            ((r.fromTable === fromT.name && r.toTable === toT.name) || (r.fromTable === fromT.id && r.toTable === toT.id)) &&
            r.fromColumn === fromC &&
            r.toColumn === toC
        );
        if (alreadyExists) continue;

        const suggestion = suggestCardinality(fromT, fromC, toT, toC);
        candidates.push({
          key: pairKey,
          fromTable: fromT,
          fromColumn: fromC,
          toTable: toT,
          toColumn: toC,
          cardinality: suggestion.cardinality,
          crossFilterDirection: 'single',
          reason: suggestion.reason || `${fromT.name}[${fromC}] e ${toT.name}[${toC}] têm o mesmo nome de coluna.`,
        });
      }
    }
  }
  return candidates;
}

interface AutoDetectPreviewProps {
  tables: Table[];
  relationships: Relationship[];
  onClose: () => void;
  onApply: (chosen: AutoDetectCandidate[]) => void;
}

export const AutoDetectPreview: React.FC<AutoDetectPreviewProps> = ({ tables, relationships, onClose, onApply }) => {
  const candidates = useMemo(() => detectRelationshipCandidates(tables, relationships), [tables, relationships]);
  const [checked, setChecked] = useState<Set<string>>(() => new Set(candidates.map(c => c.key)));

  const toggle = (key: string) => {
    setChecked(prev => {
      const next = new Set(prev);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
  };

  return (
    <div className="fixed inset-0 bg-black/50 z-50 flex items-center justify-center p-4" data-testid="auto-detect-preview">
      <div className="bg-white dark:bg-slate-900 rounded-2xl shadow-2xl max-w-3xl w-full p-6 text-xs space-y-4 border border-slate-200 dark:border-slate-800 text-slate-800 dark:text-slate-100">
        <div className="flex items-center justify-between border-b border-slate-100 dark:border-slate-800 pb-3">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-amber-500" />
            <span className="font-bold text-sm">Auto Detectar Relacionamentos — prévia</span>
          </div>
          <button onClick={onClose} data-testid="auto-detect-close" className="text-slate-400 hover:text-slate-700 dark:hover:text-slate-200">
            <X className="w-4 h-4" />
          </button>
        </div>

        {candidates.length === 0 ? (
          <p className="text-slate-500 py-4 text-center" data-testid="auto-detect-empty">
            Nenhum relacionamento novo detectado.
          </p>
        ) : (
          <div className="max-h-80 overflow-y-auto border border-slate-200 dark:border-slate-800 rounded-lg">
            <table className="w-full text-[11px]">
              <thead className="bg-slate-100 dark:bg-slate-800 sticky top-0">
                <tr>
                  <th className="p-2 w-8"></th>
                  <th className="p-2 text-left">Origem</th>
                  <th className="p-2 text-left">Destino</th>
                  <th className="p-2 text-left">Cardinalidade</th>
                  <th className="p-2 text-left">Direção</th>
                  <th className="p-2 text-left">Motivo</th>
                </tr>
              </thead>
              <tbody>
                {candidates.map(c => (
                  <tr key={c.key} className="border-t border-slate-100 dark:border-slate-800" data-testid={`auto-detect-row-${c.key}`}>
                    <td className="p-2">
                      <input
                        type="checkbox"
                        checked={checked.has(c.key)}
                        onChange={() => toggle(c.key)}
                        data-testid={`auto-detect-checkbox-${c.key}`}
                      />
                    </td>
                    <td className="p-2 font-semibold">{c.fromTable.name}[{c.fromColumn}]</td>
                    <td className="p-2 font-semibold">{c.toTable.name}[{c.toColumn}]</td>
                    <td className="p-2">{c.cardinality}</td>
                    <td className="p-2">{c.crossFilterDirection === 'both' ? 'Ambas' : 'Única'}</td>
                    <td className="p-2 text-slate-500 dark:text-slate-400">{c.reason}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        <div className="flex justify-end gap-2 pt-3 border-t border-slate-100 dark:border-slate-800">
          <button onClick={onClose} className="px-3.5 py-2 rounded-lg border border-slate-300 dark:border-slate-700 font-medium" data-testid="auto-detect-cancel">
            Cancelar
          </button>
          <button
            onClick={() => {
              const chosen = candidates.filter(c => checked.has(c.key));
              onApply(chosen);
              onClose();
            }}
            disabled={checked.size === 0}
            className="px-4 py-2 rounded-lg bg-amber-500 hover:bg-amber-600 disabled:opacity-50 text-slate-950 font-bold shadow-xs"
            data-testid="auto-detect-apply"
          >
            Aplicar {checked.size > 0 ? `(${checked.size})` : ''}
          </button>
        </div>
      </div>
    </div>
  );
};
