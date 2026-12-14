// @vitest-environment jsdom
/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { RelationshipList } from '../RelationshipList';
import { Relationship, Table } from '../../../types/bi';

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

afterEach(cleanup);

describe('RelationshipList (v0.13 — lista com avisos e confirmação)', () => {
  const fAberturas: Table = { id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas', columns: [col('Mês/Ano')], rows: [] } as any;
  const dCalendario: Table = {
    id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true, columns: [col('Mês/Ano')], rows: [],
  } as any;

  it('mostra "X filtra Y" e a dica de calendário que não filtra (caso Rhino)', () => {
    const rel: Relationship = {
      id: 'r1', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
    };
    render(<RelationshipList tables={[fAberturas, dCalendario]} relationships={[rel]} onEdit={vi.fn()} onActivate={vi.fn()} onDelete={vi.fn()} />);
    expect(screen.getByText('filtra: fAberturas → dCalendario')).toBeTruthy();
    expect(screen.getByTestId('relationship-warning-r1').textContent).toContain('dCalendario não filtra fAberturas');
  });

  it('excluir pede confirmação antes de chamar onDelete', () => {
    const rel: Relationship = {
      id: 'r1', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
    };
    const onDelete = vi.fn();
    render(<RelationshipList tables={[fAberturas, dCalendario]} relationships={[rel]} onEdit={vi.fn()} onActivate={vi.fn()} onDelete={onDelete} />);
    fireEvent.click(screen.getByTestId('relationship-delete-r1'));
    expect(onDelete).not.toHaveBeenCalled();
    expect(screen.getByTestId('relationship-delete-confirm-r1')).toBeTruthy();
    fireEvent.click(screen.getByTestId('relationship-delete-confirm-yes-r1'));
    expect(onDelete).toHaveBeenCalledWith('r1');
  });

  it('ativar pede confirmação e avisa qual relacionamento fica inativo', () => {
    const active: Relationship = {
      id: 'active', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: 'N:1', crossFilterDirection: 'single', isActive: true,
    };
    const inactive: Relationship = {
      id: 'inactive', fromTable: 'fAberturas', fromColumn: 'OutraCol', toTable: 'dCalendario', toColumn: 'OutraCol',
      cardinality: 'N:1', crossFilterDirection: 'single', isActive: false,
    };
    const onActivate = vi.fn();
    render(<RelationshipList tables={[fAberturas, dCalendario]} relationships={[active, inactive]} onEdit={vi.fn()} onActivate={onActivate} onDelete={vi.fn()} />);
    fireEvent.click(screen.getByTestId('relationship-activate-inactive'));
    const confirm = screen.getByTestId('relationship-activate-confirm-inactive');
    expect(confirm.textContent).toContain('fAberturas[Mês/Ano]');
    fireEvent.click(screen.getByTestId('relationship-activate-confirm-yes-inactive'));
    expect(onActivate).toHaveBeenCalledWith('inactive');
  });

  it('editar chama onEdit imediatamente, sem confirmação', () => {
    const rel: Relationship = {
      id: 'r1', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
    };
    const onEdit = vi.fn();
    render(<RelationshipList tables={[fAberturas, dCalendario]} relationships={[rel]} onEdit={onEdit} onActivate={vi.fn()} onDelete={vi.fn()} />);
    fireEvent.click(screen.getByTestId('relationship-edit-r1'));
    expect(onEdit).toHaveBeenCalledWith(rel);
  });

  it('lista vazia mostra a mensagem de orientação', () => {
    render(<RelationshipList tables={[]} relationships={[]} onEdit={vi.fn()} onActivate={vi.fn()} onDelete={vi.fn()} />);
    expect(screen.getByText(/Nenhum relacionamento criado ainda/)).toBeTruthy();
  });
});
