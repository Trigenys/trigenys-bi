/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: Visão de Modelo — editor de relacionamentos no padrão
 * do Power BI (ver docs/V013.md, item A). Orquestra os componentes
 * dedicados (cada um < 600 linhas):
 * - `ModelDiagram`: cartões arrastáveis + linhas SVG com sentido do filtro.
 * - `RelationshipDialog`: criar/editar com prévia e sugestão do motor.
 * - `RelationshipList`: lista com avisos, Editar/Ativar/Excluir.
 * - `AutoDetectPreview`: prévia com caixas de seleção antes de aplicar.
 * Esta tela não decide nada por conta própria — todo clique passa por
 * um diálogo ou uma confirmação explícita.
 */
import React, { useState } from 'react';
import { Layers, Plus, Sparkles } from 'lucide-react';
import { useBiStore } from '../../store/useBiStore';
import { Relationship } from '../../types/bi';
import { ModelDiagram } from './ModelDiagram';
import { RelationshipDialog, RelationshipDraftSeed } from './RelationshipDialog';
import { RelationshipList } from './RelationshipList';
import { AutoDetectPreview, AutoDetectCandidate } from './AutoDetectPreview';

export const ModelView: React.FC = () => {
  const {
    tables,
    relationships,
    addRelationship,
    updateRelationship,
    deleteRelationship,
    activateRelationship,
    updateTable,
  } = useBiStore();

  const [dialogState, setDialogState] = useState<
    | { mode: 'closed' }
    | { mode: 'create'; seed?: RelationshipDraftSeed }
    | { mode: 'edit'; relationship: Relationship }
  >({ mode: 'closed' });
  const [autoDetectOpen, setAutoDetectOpen] = useState(false);
  const [autoDetectResultMsg, setAutoDetectResultMsg] = useState<string | null>(null);

  const handleCreateFromDrag = (fromTableId: string, fromColumn: string, toTableId: string, toColumn: string) => {
    setDialogState({
      mode: 'create',
      seed: { fromTableId, fromColumn, toTableId, toColumn },
    });
  };

  const handleMoveTable = (tableId: string, x: number, y: number) => {
    // Posição é só layout do diagrama — nunca precisa re-sincronizar o
    // modelo com o Rust (`skipSync`), ver `ModelSlice.updateTable`.
    updateTable(tableId, { x, y }, { skipSync: true });
  };

  const handleApplyAutoDetect = (chosen: AutoDetectCandidate[]) => {
    for (const c of chosen) {
      addRelationship({
        id: 'rel_auto_' + Math.random().toString(36).slice(2, 8),
        fromTable: c.fromTable.name,
        fromColumn: c.fromColumn,
        toTable: c.toTable.name,
        toColumn: c.toColumn,
        cardinality: c.cardinality,
        crossFilterDirection: c.crossFilterDirection,
        isActive: true,
      });
    }
    setAutoDetectResultMsg(
      chosen.length > 0
        ? `${chosen.length} relacionamento${chosen.length > 1 ? 's' : ''} criado${chosen.length > 1 ? 's' : ''}.`
        : 'Nenhum relacionamento selecionado — nada foi criado.'
    );
  };

  return (
    <div className="flex-1 flex flex-col h-full bg-slate-100 dark:bg-slate-950 overflow-hidden select-none relative text-slate-800 dark:text-slate-100">
      <div className="p-3 bg-white dark:bg-slate-900 border-b border-slate-200 dark:border-slate-800 flex items-center justify-between shadow-xs">
        <div className="flex items-center gap-2">
          <Layers className="w-5 h-5 text-amber-500" />
          <span className="font-bold text-sm">Visualização de Modelo Semântico</span>
          <span className="text-xs text-slate-400 dark:text-slate-500 bg-slate-100 dark:bg-slate-800 px-2 py-0.5 rounded font-medium">
            {tables.length} tabelas • {relationships.length} relacionamentos
          </span>
        </div>

        <div className="flex items-center gap-2">
          <button
            onClick={() => setAutoDetectOpen(true)}
            className="flex items-center gap-1.5 px-3 py-1.5 bg-slate-100 dark:bg-slate-800 hover:bg-slate-200 dark:hover:bg-slate-700 text-slate-700 dark:text-slate-200 font-semibold rounded text-xs"
            data-testid="model-view-auto-detect"
          >
            <Sparkles className="w-3.5 h-3.5 text-amber-600 dark:text-amber-400" />
            <span>Auto Detectar Relações</span>
          </button>
          <button
            onClick={() => setDialogState({ mode: 'create' })}
            className="flex items-center gap-1.5 px-3 py-1.5 bg-amber-500 hover:bg-amber-600 text-slate-950 font-bold rounded text-xs"
            data-testid="model-view-new-relationship"
          >
            <Plus className="w-4 h-4" />
            <span>Novo Relacionamento</span>
          </button>
        </div>
      </div>

      {autoDetectResultMsg && (
        <div className="bg-amber-50 dark:bg-amber-950/40 text-amber-800 dark:text-amber-300 text-xs px-4 py-2 flex items-center justify-between border-b border-amber-200 dark:border-amber-800">
          <span>{autoDetectResultMsg}</span>
          <button onClick={() => setAutoDetectResultMsg(null)} className="font-bold">
            ✕
          </button>
        </div>
      )}

      <ModelDiagram
        tables={tables}
        relationships={relationships}
        onEditRelationship={rel => setDialogState({ mode: 'edit', relationship: rel })}
        onCreateFromDrag={handleCreateFromDrag}
        onMoveTable={handleMoveTable}
      />

      <RelationshipList
        tables={tables}
        relationships={relationships}
        onEdit={rel => setDialogState({ mode: 'edit', relationship: rel })}
        onActivate={activateRelationship}
        onDelete={deleteRelationship}
      />

      {dialogState.mode !== 'closed' && (
        <RelationshipDialog
          tables={tables}
          editing={dialogState.mode === 'edit' ? dialogState.relationship : undefined}
          seed={dialogState.mode === 'create' ? dialogState.seed : undefined}
          existingRelationships={relationships}
          onClose={() => setDialogState({ mode: 'closed' })}
          onCreate={addRelationship}
          onUpdate={updateRelationship}
        />
      )}

      {autoDetectOpen && (
        <AutoDetectPreview
          tables={tables}
          relationships={relationships}
          onClose={() => setAutoDetectOpen(false)}
          onApply={handleApplyAutoDetect}
        />
      )}
    </div>
  );
};
