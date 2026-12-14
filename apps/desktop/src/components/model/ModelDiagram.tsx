/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: diagrama do modelo — cartões de tabela arrastáveis
 * (posição salva em `Table.x`/`Table.y`, já persistida no projeto por
 * `lib/storage.ts`), linhas SVG entre tabelas relacionadas com "1"/"*" nas
 * pontas, seta no sentido REAL do filtro (`effectiveFilterSides`), seta
 * dupla para "Ambas"/1:1, tracejada para inativo. Arrastar uma coluna até
 * outra (ou até o cartão) abre o diálogo já preenchido
 * (`onCreateFromDrag`). Duplo clique na linha abre a edição
 * (`onEditRelationship`).
 */
import React, { useState } from 'react';
import { Calendar, Database, GripVertical, Key, Link2 } from 'lucide-react';
import { Relationship, Table } from '../../types/bi';
import { classifyTableRole, effectiveFilterSides } from '../../lib/relationshipRules';
import { cardConnectorPoints, defaultTablePosition, diagramCanvasSize, midpoint, DEFAULT_CARD_WIDTH, DEFAULT_CARD_HEIGHT } from '../../lib/model/diagramLayout';

interface ModelDiagramProps {
  tables: Table[];
  relationships: Relationship[];
  onEditRelationship: (rel: Relationship) => void;
  onCreateFromDrag: (fromTableId: string, fromColumn: string, toTableId: string, toColumn: string) => void;
  onMoveTable: (tableId: string, x: number, y: number) => void;
}

function tablePosition(table: Table, index: number): { x: number; y: number } {
  if (typeof table.x === 'number' && typeof table.y === 'number') return { x: table.x, y: table.y };
  return defaultTablePosition(index);
}

export const ModelDiagram: React.FC<ModelDiagramProps> = ({ tables, relationships, onEditRelationship, onCreateFromDrag, onMoveTable }) => {
  const containerRef = React.useRef<HTMLDivElement>(null);
  const [dragTableId, setDragTableId] = useState<string | null>(null);
  const [dragColumnSource, setDragColumnSource] = useState<{ tableId: string; column: string } | null>(null);

  const positions: Record<string, { x: number; y: number }> = {};
  tables.forEach((t, i) => {
    positions[t.id] = tablePosition(t, i);
  });

  const canvasSize = diagramCanvasSize(Object.values(positions));

  const handleCardMouseDown = (e: React.MouseEvent, table: Table) => {
    if ((e.target as HTMLElement).closest('[data-column-row]')) return; // drag das linhas de coluna é feito por drag-and-drop, não pan
    e.preventDefault();
    const start = positions[table.id] || { x: 0, y: 0 };
    const startMouse = { x: e.clientX, y: e.clientY };
    setDragTableId(table.id);

    const onMove = (ev: MouseEvent) => {
      const dx = ev.clientX - startMouse.x;
      const dy = ev.clientY - startMouse.y;
      const el = containerRef.current?.querySelector<HTMLDivElement>(`[data-table-card="${table.id}"]`);
      if (el) {
        el.style.left = `${Math.max(0, start.x + dx)}px`;
        el.style.top = `${Math.max(0, start.y + dy)}px`;
      }
    };
    const onUp = (ev: MouseEvent) => {
      const dx = ev.clientX - startMouse.x;
      const dy = ev.clientY - startMouse.y;
      setDragTableId(null);
      onMoveTable(table.id, Math.max(0, Math.round(start.x + dx)), Math.max(0, Math.round(start.y + dy)));
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  // Arrastar coluna -> coluna com eventos de ponteiro, e não com o
  // drag-and-drop do HTML5: no Tauri (Linux e Windows) o webview intercepta
  // o drop do HTML5 para o drop de arquivos (`dragDropEnabled`), então o
  // `onDrop` nunca disparava e a coluna "arrastava" mas não conectava.
  const [dropTarget, setDropTarget] = useState<{ tableId: string; column: string | null } | null>(null);
  const [ghost, setGhost] = useState<{ x: number; y: number } | null>(null);

  const targetFromPoint = (ev: PointerEvent): { tableId: string; column: string | null } | null => {
    const hit = (typeof document.elementFromPoint === 'function'
      ? document.elementFromPoint(ev.clientX, ev.clientY)
      : (ev.target as Element | null)) as HTMLElement | null;
    const colEl = hit?.closest?.('[data-column-row]') as HTMLElement | null;
    if (colEl?.dataset.tableId) return { tableId: colEl.dataset.tableId, column: colEl.dataset.columnName ?? null };
    const cardEl = hit?.closest?.('[data-table-card]') as HTMLElement | null;
    if (cardEl) return { tableId: cardEl.getAttribute('data-table-card') || '', column: null };
    return null;
  };

  const handleColumnPointerDown = (e: React.PointerEvent, tableId: string, column: string) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const start = { x: e.clientX, y: e.clientY };
    let dragging = false;
    let current: { tableId: string; column: string | null } | null = null;

    const onMove = (ev: PointerEvent) => {
      if (!dragging) {
        if (Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 4) return; // clique, não arrasto
        dragging = true;
        setDragColumnSource({ tableId, column });
      }
      setGhost({ x: ev.clientX, y: ev.clientY });
      const t = targetFromPoint(ev);
      current = t && t.tableId !== tableId ? t : null;
      setDropTarget(current);
    };
    const onUp = (ev: PointerEvent) => {
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      if (dragging) {
        const t = targetFromPoint(ev) ?? current;
        if (t && t.tableId && t.tableId !== tableId) {
          const targetTable = tables.find(tb => tb.id === t.tableId);
          // Soltou no cartão (fora de uma coluna): usa a coluna de mesmo nome, se houver.
          const targetColumn = t.column
            ?? targetTable?.columns.find(c => c.name.toLowerCase() === column.toLowerCase())?.name
            ?? targetTable?.columns[0]?.name;
          if (targetColumn) onCreateFromDrag(tableId, column, t.tableId, targetColumn);
        }
      }
      setDragColumnSource(null);
      setDropTarget(null);
      setGhost(null);
    };
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
  };

  return (
    <div ref={containerRef} className="flex-1 overflow-auto relative bg-slate-100 dark:bg-slate-950" data-testid="model-diagram">
      <div style={{ position: 'relative', width: canvasSize.width, height: canvasSize.height }}>
        <svg
          width={canvasSize.width}
          height={canvasSize.height}
          className="absolute inset-0 pointer-events-none"
          data-testid="model-diagram-svg"
        >
          <defs>
            <marker id="rel-arrow" markerWidth="8" markerHeight="8" refX="6" refY="4" orient="auto">
              <path d="M0,0 L8,4 L0,8 Z" fill="currentColor" />
            </marker>
          </defs>
          {relationships.map(rel => {
            const fromTbl = tables.find(t => t.id === rel.fromTable || t.name === rel.fromTable);
            const toTbl = tables.find(t => t.id === rel.toTable || t.name === rel.toTable);
            if (!fromTbl || !toTbl) return null;
            const fromPos = positions[fromTbl.id];
            const toPos = positions[toTbl.id];
            if (!fromPos || !toPos) return null;

            const rect = (p: { x: number; y: number }) => ({ x: p.x, y: p.y, w: DEFAULT_CARD_WIDTH, h: DEFAULT_CARD_HEIGHT });
            const line = cardConnectorPoints(rect(fromPos), rect(toPos));
            const mid = midpoint(line);
            const bothWays = rel.crossFilterDirection === 'both' || rel.cardinality === '1:1';
            const { oneTable } = effectiveFilterSides(rel);
            const oneIsFrom = (tables.find(t => t.id === oneTable || t.name === oneTable)?.id) === fromTbl.id;

            return (
              <g
                key={rel.id}
                className={rel.isActive ? 'text-blue-600 dark:text-blue-400' : 'text-slate-400 dark:text-slate-600'}
                style={{ pointerEvents: 'auto', cursor: 'pointer' }}
                data-testid={`relationship-line-${rel.id}`}
                onDoubleClick={() => onEditRelationship(rel)}
              >
                <line
                  x1={line.x1}
                  y1={line.y1}
                  x2={line.x2}
                  y2={line.y2}
                  stroke="transparent"
                  strokeWidth={12}
                />
                <line
                  x1={line.x1}
                  y1={line.y1}
                  x2={line.x2}
                  y2={line.y2}
                  stroke="currentColor"
                  strokeWidth={1.5}
                  strokeDasharray={rel.isActive ? undefined : '6 4'}
                  markerEnd={bothWays || !oneIsFrom ? undefined : 'url(#rel-arrow)'}
                  markerStart={bothWays || oneIsFrom ? undefined : 'url(#rel-arrow)'}
                />
                <text x={line.x1 + (line.x2 - line.x1) * 0.12} y={line.y1 + (line.y2 - line.y1) * 0.12 - 4} fontSize="11" fontWeight="bold" fill="currentColor">
                  {oneIsFrom ? '1' : '*'}
                </text>
                <text x={line.x1 + (line.x2 - line.x1) * 0.88} y={line.y1 + (line.y2 - line.y1) * 0.88 - 4} fontSize="11" fontWeight="bold" fill="currentColor">
                  {oneIsFrom ? '*' : '1'}
                </text>
                <rect x={mid.x - 10} y={mid.y - 7} width={20} height={14} fill="white" className="dark:fill-slate-900" opacity={0.0001} />
              </g>
            );
          })}
        </svg>

        {tables.map((table, index) => {
          const pos = positions[table.id];
          const roleBadge = classifyTableRole(table, relationships, tables);
          const relatedRels = relationships.filter(r => r.fromTable === table.id || r.toTable === table.id || r.fromTable === table.name || r.toTable === table.name);
          return (
            <div
              key={table.id}
              data-table-card={table.id}
              data-testid={`model-diagram-table-${table.id}`}
              className={`absolute w-60 bg-white dark:bg-slate-900 rounded-xl shadow-md border select-none ${
                roleBadge === 'FATO' ? 'border-amber-400 ring-2 ring-amber-400/30' : 'border-slate-300 dark:border-slate-800'
              } ${dragTableId === table.id ? 'opacity-80 shadow-2xl z-10' : ''} ${
                dropTarget?.tableId === table.id ? 'ring-2 ring-emerald-500/60' : ''
              }`}
              style={{ left: pos.x, top: pos.y }}
              onMouseDown={e => handleCardMouseDown(e, table)}
            >
              <div className={`p-2 flex items-center justify-between text-xs font-bold border-b cursor-grab ${roleBadge === 'FATO' ? 'bg-amber-500 text-slate-950' : 'bg-slate-800 dark:bg-slate-950 text-white border-slate-700'}`}>
                <div className="flex items-center gap-1.5 truncate">
                  {table.isCalendar ? <Calendar className="w-4 h-4 text-emerald-300" /> : <Database className="w-4 h-4 opacity-80" />}
                  <span className="truncate">{table.name}</span>
                </div>
                {roleBadge && <span className="text-[9px] uppercase font-semibold px-1.5 py-0.5 rounded bg-black/20">{roleBadge}</span>}
              </div>
              <div className="p-1.5 space-y-0.5 max-h-48 overflow-y-auto text-[11px]">
                {table.columns.map(col => {
                  const isKey = col.name.startsWith('ID_') || col.name.toLowerCase() === 'data' || col.dataType === 'date';
                  const isConnected = relatedRels.some(r => r.fromColumn === col.name || r.toColumn === col.name);
                  const isDragSource = dragColumnSource?.tableId === table.id && dragColumnSource.column === col.name;
                  const isDropTarget = dropTarget?.tableId === table.id && dropTarget.column === col.name;
                  return (
                    <div
                      key={col.id || col.name}
                      data-column-row
                      data-table-id={table.id}
                      data-column-name={col.name}
                      onPointerDown={e => handleColumnPointerDown(e, table.id, col.name)}
                      data-testid={`model-diagram-column-${table.id}-${col.name}`}
                      data-drop-target={isDropTarget ? 'true' : undefined}
                      title="Arraste até uma coluna de outra tabela para criar um relacionamento"
                      className={`group/col flex items-center justify-between px-1.5 py-1 rounded transition-colors ${
                        dragColumnSource ? 'cursor-grabbing' : 'cursor-grab'
                      } ${
                        isDragSource
                          ? 'bg-blue-100 dark:bg-blue-900/50 ring-2 ring-blue-500 text-blue-900 dark:text-blue-200 font-semibold'
                          : isDropTarget
                            ? 'bg-emerald-100 dark:bg-emerald-900/50 ring-2 ring-emerald-500 text-emerald-900 dark:text-emerald-200 font-semibold'
                            : isConnected
                              ? 'bg-amber-50/90 dark:bg-amber-950/40 font-semibold text-amber-900 dark:text-amber-400 hover:ring-1 hover:ring-blue-400'
                              : 'text-slate-600 dark:text-slate-300 hover:bg-blue-50 dark:hover:bg-slate-800 hover:ring-1 hover:ring-blue-400'
                      }`}
                    >
                      <div className="flex items-center gap-1 truncate">
                        <GripVertical className="w-3 h-3 shrink-0 text-slate-400 opacity-0 group-hover/col:opacity-100 transition-opacity" />
                        {isKey ? <Key className="w-3 h-3 text-amber-500 shrink-0" /> : null}
                        <span className="truncate">{col.name}</span>
                      </div>
                      {isDropTarget && <Link2 className="w-3 h-3 text-emerald-600 shrink-0" />}
                    </div>
                  );
                })}
              </div>
              <div className="p-1.5 bg-slate-50 dark:bg-slate-900/60 border-t border-slate-100 dark:border-slate-800 text-[10px] text-slate-500 dark:text-slate-400 flex justify-between">
                <span>{table.rows?.length ?? 0} linhas</span>
                <span className="font-semibold">{relatedRels.length} relações</span>
              </div>
            </div>
          );
        })}
      </div>
      {ghost && dragColumnSource && (
        <div
          data-testid="model-diagram-drag-ghost"
          className={`fixed pointer-events-none z-50 px-2 py-1 rounded-md text-[11px] font-semibold shadow-lg ${
            dropTarget ? 'bg-emerald-600 text-white' : 'bg-blue-600 text-white'
          }`}
          style={{ left: ghost.x + 12, top: ghost.y + 12 }}
        >
          {dropTarget
            ? `${dragColumnSource.column} → ${tables.find(t => t.id === dropTarget.tableId)?.name ?? dropTarget.tableId}[${dropTarget.column ?? '…'}]`
            : `${dragColumnSource.column}: solte numa coluna de outra tabela`}
        </div>
      )}
    </div>
  );
};
