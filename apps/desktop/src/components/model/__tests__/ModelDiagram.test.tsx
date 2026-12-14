// @vitest-environment jsdom
/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { ModelDiagram } from '../ModelDiagram';
import { Relationship, Table } from '../../../types/bi';

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

afterEach(cleanup);

describe('ModelDiagram (v0.13 — cartões, linhas e arrastar)', () => {
  const fAberturas: Table = { id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas', columns: [col('Mês/Ano')], rows: [], x: 0, y: 0 } as any;
  const dCalendario: Table = {
    id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true, columns: [col('Mês/Ano')], rows: [], x: 400, y: 0,
  } as any;
  const rel: Relationship = {
    id: 'r1', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
    cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
  };

  it('desenha um cartão por tabela e uma linha por relacionamento', () => {
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[rel]} onEditRelationship={vi.fn()} onCreateFromDrag={vi.fn()} onMoveTable={vi.fn()} />);
    expect(screen.getByTestId('model-diagram-table-fAberturas')).toBeTruthy();
    expect(screen.getByTestId('model-diagram-table-dCalendario')).toBeTruthy();
    expect(screen.getByTestId('relationship-line-r1')).toBeTruthy();
  });

  it('usa table.x/table.y salvos para posicionar o cartão (nunca recalcula por conta própria)', () => {
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[rel]} onEditRelationship={vi.fn()} onCreateFromDrag={vi.fn()} onMoveTable={vi.fn()} />);
    const card = screen.getByTestId('model-diagram-table-dCalendario') as HTMLDivElement;
    expect(card.style.left).toBe('400px');
  });

  it('duplo clique na linha chama onEditRelationship', () => {
    const onEdit = vi.fn();
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[rel]} onEditRelationship={onEdit} onCreateFromDrag={vi.fn()} onMoveTable={vi.fn()} />);
    fireEvent.doubleClick(screen.getByTestId('relationship-line-r1'));
    expect(onEdit).toHaveBeenCalledWith(rel);
  });

  // O arrasto usa eventos de ponteiro (o drop do HTML5 é interceptado pelo
  // webview do Tauri). Em jsdom não há elementFromPoint, então o alvo vem do
  // `target` do evento disparado na coluna/cartão.
  const drag = (source: HTMLElement, over: HTMLElement) => {
    fireEvent.pointerDown(source, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(over, { clientX: 200, clientY: 200 });
    fireEvent.pointerUp(over, { clientX: 200, clientY: 200 });
  };

  it('arrastar uma coluna e soltar em outra chama onCreateFromDrag', () => {
    const onCreateFromDrag = vi.fn();
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={onCreateFromDrag} onMoveTable={vi.fn()} />);
    drag(screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano'), screen.getByTestId('model-diagram-column-dCalendario-Mês/Ano'));
    expect(onCreateFromDrag).toHaveBeenCalledWith('fAberturas', 'Mês/Ano', 'dCalendario', 'Mês/Ano');
  });

  it('soltar no cartão usa a coluna de mesmo nome da tabela de destino', () => {
    const onCreateFromDrag = vi.fn();
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={onCreateFromDrag} onMoveTable={vi.fn()} />);
    drag(screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano'), screen.getByTestId('model-diagram-table-dCalendario'));
    expect(onCreateFromDrag).toHaveBeenCalledWith('fAberturas', 'Mês/Ano', 'dCalendario', 'Mês/Ano');
  });

  it('um clique sem mover não cria relacionamento', () => {
    const onCreateFromDrag = vi.fn();
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={onCreateFromDrag} onMoveTable={vi.fn()} />);
    const source = screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano');
    fireEvent.pointerDown(source, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerUp(source, { clientX: 11, clientY: 10 });
    expect(onCreateFromDrag).not.toHaveBeenCalled();
  });

  it('soltar numa coluna da mesma tabela não cria relacionamento', () => {
    const onCreateFromDrag = vi.fn();
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={onCreateFromDrag} onMoveTable={vi.fn()} />);
    const cols = fAberturas.columns.map(c => c.name);
    drag(screen.getByTestId(`model-diagram-column-fAberturas-${cols[0]}`), screen.getByTestId(`model-diagram-column-fAberturas-${cols[cols.length - 1]}`));
    expect(onCreateFromDrag).not.toHaveBeenCalled();
  });

  it('durante o arrasto destaca a origem e a coluna de destino, e mostra o rótulo', () => {
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={vi.fn()} onMoveTable={vi.fn()} />);
    const source = screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano');
    const target = screen.getByTestId('model-diagram-column-dCalendario-Mês/Ano');
    fireEvent.pointerDown(source, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(target, { clientX: 200, clientY: 200 });
    expect(source.className).toContain('ring-blue-500');
    expect(target.getAttribute('data-drop-target')).toBe('true');
    expect(target.className).toContain('ring-emerald-500');
    expect(screen.getByTestId('model-diagram-drag-ghost').textContent).toContain('dCalendario[Mês/Ano]');
    fireEvent.pointerUp(target, { clientX: 200, clientY: 200 });
    expect(target.getAttribute('data-drop-target')).toBeNull();
    expect(screen.queryByTestId('model-diagram-drag-ghost')).toBeNull();
  });

  it('as colunas indicam que são arrastáveis (cursor e alça ao passar o mouse)', () => {
    render(<ModelDiagram tables={[fAberturas, dCalendario]} relationships={[]} onEditRelationship={vi.fn()} onCreateFromDrag={vi.fn()} onMoveTable={vi.fn()} />);
    const col = screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano');
    expect(col.className).toContain('cursor-grab');
    expect(col.className).toContain('hover:ring-1');
    expect(col.querySelector('.group-hover\\/col\\:opacity-100')).toBeTruthy();
  });
});
