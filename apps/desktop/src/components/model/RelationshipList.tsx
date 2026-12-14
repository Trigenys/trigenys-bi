/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: lista de relacionamentos no padrão do Power BI — cada
 * item diz "X filtra Y" (`describeFilterDirection`), mostra o aviso de
 * cardinalidade inválida (`relationshipValidityWarning`) ou de calendário
 * que não filtra (`calendarFilterWarning`), e tem os botões Editar,
 * Ativar/Desativar (com confirmação, mostrando qual relacionamento fica
 * inativo) e Excluir (com confirmação) — nada muda em silêncio.
 */
import React, { useState } from 'react';
import { AlertTriangle, ArrowLeftRight, ArrowRight, Check, Pencil, Trash2 } from 'lucide-react';
import { Relationship, Table } from '../../types/bi';
import { describeFilterDirection, calendarFilterWarning, relationshipValidityWarning, findActiveRelationshipConflict } from '../../lib/relationshipRules';

interface RelationshipListProps {
  tables: Table[];
  relationships: Relationship[];
  onEdit: (rel: Relationship) => void;
  onActivate: (id: string) => void;
  onDelete: (id: string) => void;
}

export const RelationshipList: React.FC<RelationshipListProps> = ({ tables, relationships, onEdit, onActivate, onDelete }) => {
  const [confirmActivateId, setConfirmActivateId] = useState<string | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);

  const conflictFor = (id: string): Relationship | undefined => {
    const candidate = relationships.find(r => r.id === id);
    if (!candidate) return undefined;
    return findActiveRelationshipConflict(relationships, tables, candidate);
  };

  return (
    <div className="bg-white dark:bg-slate-900 border-t border-slate-200 dark:border-slate-800 p-3 max-h-56 overflow-y-auto text-xs shrink-0" data-testid="relationship-list">
      <div className="font-semibold text-slate-700 dark:text-slate-200 mb-2 flex items-center justify-between">
        <span>Relacionamentos ({relationships.length})</span>
        <span className="text-slate-400 dark:text-slate-500 text-[11px] font-normal">
          Filtros se propagam automaticamente pelo lado "1" (dimensão) para o lado "N" (fato).
        </span>
      </div>
      <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-2">
        {relationships.map(rel => {
          const invalidWarning = relationshipValidityWarning(rel, tables);
          const calendarWarning = !invalidWarning ? calendarFilterWarning(rel, tables) : undefined;
          const warning = invalidWarning || calendarWarning;

          return (
            <div
              key={rel.id}
              data-testid={`relationship-item-${rel.id}`}
              className={`p-2.5 rounded-lg border bg-slate-50 dark:bg-slate-800/60 flex flex-col gap-1.5 shadow-2xs ${
                rel.isActive ? 'border-slate-200 dark:border-slate-800' : 'border-dashed border-slate-300 dark:border-slate-700 opacity-70'
              } ${invalidWarning ? 'ring-1 ring-red-400' : ''}`}
            >
              <div className="flex items-center justify-between">
                <div className="font-bold text-slate-900 dark:text-slate-100 text-[11px] flex items-center gap-1.5 flex-wrap">
                  <span>{rel.fromTable}[{rel.fromColumn}]</span>
                  {rel.crossFilterDirection === 'both' || rel.cardinality === '1:1' ? (
                    <ArrowLeftRight className="w-3.5 h-3.5 text-amber-600 dark:text-amber-400 shrink-0" />
                  ) : (
                    <ArrowRight className={`w-3.5 h-3.5 shrink-0 ${rel.isActive ? 'text-blue-600 dark:text-blue-400' : 'text-slate-400'}`} />
                  )}
                  <span>{rel.toTable}[{rel.toColumn}]</span>
                  {!rel.isActive && (
                    <span className="text-[9px] uppercase font-bold px-1.5 py-0.5 rounded bg-slate-200 dark:bg-slate-700 text-slate-600 dark:text-slate-300">
                      Inativo
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-1 shrink-0">
                  <button
                    onClick={() => onEdit(rel)}
                    className="p-1.5 text-slate-400 hover:text-amber-600 rounded hover:bg-amber-50 dark:hover:bg-amber-950/40"
                    title="Editar relacionamento"
                    data-testid={`relationship-edit-${rel.id}`}
                  >
                    <Pencil className="w-3.5 h-3.5" />
                  </button>
                  {!rel.isActive && (
                    <button
                      onClick={() => setConfirmActivateId(rel.id)}
                      className="p-1.5 text-slate-400 hover:text-emerald-600 rounded hover:bg-emerald-50 dark:hover:bg-emerald-950/40"
                      title="Ativar este relacionamento"
                      data-testid={`relationship-activate-${rel.id}`}
                    >
                      <Check className="w-3.5 h-3.5" />
                    </button>
                  )}
                  <button
                    onClick={() => setConfirmDeleteId(rel.id)}
                    className="p-1.5 text-slate-400 hover:text-red-600 rounded hover:bg-red-50 dark:hover:bg-red-950/40"
                    title="Excluir relacionamento"
                    data-testid={`relationship-delete-${rel.id}`}
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              <div className="text-[10px] text-slate-500 dark:text-slate-400">{describeFilterDirection(rel)}</div>
              <div className="text-[10px] text-slate-500 dark:text-slate-400">
                Cardinalidade: <span className="font-semibold text-slate-700 dark:text-slate-200">{rel.cardinality}</span>
              </div>

              {warning && (
                <div className="text-[10px] text-amber-700 dark:text-amber-400 flex items-start gap-1" data-testid={`relationship-warning-${rel.id}`}>
                  <AlertTriangle className="w-3 h-3 shrink-0 mt-0.5" />
                  <span>{warning}</span>
                </div>
              )}

              {confirmActivateId === rel.id && (
                <div className="p-2 bg-amber-50 dark:bg-amber-950/40 border border-amber-200 dark:border-amber-800 rounded text-[10px] space-y-1.5" data-testid={`relationship-activate-confirm-${rel.id}`}>
                  <p>
                    Ativar este relacionamento{conflictFor(rel.id) ? ` desativa ${conflictFor(rel.id)!.fromTable}[${conflictFor(rel.id)!.fromColumn}] → ${conflictFor(rel.id)!.toTable}[${conflictFor(rel.id)!.toColumn}] (mesmo par de tabelas)` : ''}.
                  </p>
                  <div className="flex gap-2">
                    <button
                      onClick={() => {
                        onActivate(rel.id);
                        setConfirmActivateId(null);
                      }}
                      className="px-2 py-1 bg-amber-500 text-slate-950 font-bold rounded"
                      data-testid={`relationship-activate-confirm-yes-${rel.id}`}
                    >
                      Confirmar
                    </button>
                    <button onClick={() => setConfirmActivateId(null)} className="px-2 py-1 border border-slate-300 dark:border-slate-700 rounded">
                      Cancelar
                    </button>
                  </div>
                </div>
              )}

              {confirmDeleteId === rel.id && (
                <div className="p-2 bg-red-50 dark:bg-red-950/40 border border-red-200 dark:border-red-800 rounded text-[10px] space-y-1.5" data-testid={`relationship-delete-confirm-${rel.id}`}>
                  <p>Excluir este relacionamento? Não pode ser desfeito.</p>
                  <div className="flex gap-2">
                    <button
                      onClick={() => {
                        onDelete(rel.id);
                        setConfirmDeleteId(null);
                      }}
                      className="px-2 py-1 bg-red-600 text-white font-bold rounded"
                      data-testid={`relationship-delete-confirm-yes-${rel.id}`}
                    >
                      Excluir
                    </button>
                    <button onClick={() => setConfirmDeleteId(null)} className="px-2 py-1 border border-slate-300 dark:border-slate-700 rounded">
                      Cancelar
                    </button>
                  </div>
                </div>
              )}
            </div>
          );
        })}
        {relationships.length === 0 && (
          <div className="col-span-3 text-center py-4 text-slate-400 dark:text-slate-500">
            Nenhum relacionamento criado ainda. Clique em "Novo Relacionamento" ou arraste uma coluna no diagrama.
          </div>
        )}
      </div>
    </div>
  );
};
