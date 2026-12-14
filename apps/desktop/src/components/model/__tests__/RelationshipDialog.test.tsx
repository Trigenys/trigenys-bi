// @vitest-environment jsdom
/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/react';
import { RelationshipDialog } from '../RelationshipDialog';
import { Relationship, Table } from '../../../types/bi';

// Sem runtime Tauri no jsdom: `columnUniqueness` sempre rejeita, então o
// diálogo cai no cálculo local (`suggestCardinality`) — exatamente o
// fallback que o contrato pede ("o cálculo local fica só como fallback").

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

function makeTables(): Table[] {
  return [
    {
      id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas',
      columns: [col('Mês/Ano'), col('Valor', 'currency')],
      rows: [{ 'Mês/Ano': '01/2026', Valor: 10 }, { 'Mês/Ano': '02/2026', Valor: 20 }],
    } as any,
    {
      id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true,
      columns: [col('Mês/Ano')],
      rows: [{ 'Mês/Ano': '01/2026' }, { 'Mês/Ano': '01/2026' }, { 'Mês/Ano': '02/2026' }],
    } as any,
  ];
}

afterEach(cleanup);

describe('RelationshipDialog (v0.13 — criar/editar)', () => {
  it('sugere a cardinalidade pelo fallback local e mostra o motivo', async () => {
    const tables = makeTables();
    render(
      <RelationshipDialog
        tables={tables}
        existingRelationships={[]}
        onClose={vi.fn()}
        onCreate={vi.fn()}
        onUpdate={vi.fn()}
      />
    );
    await waitFor(() => expect(screen.getByTestId('relationship-dialog-reason')).toBeTruthy());
    expect(screen.getByTestId('relationship-dialog-reason').textContent).toContain('Detectado pela prévia local');
  });

  it('clicar no cabeçalho da prévia escolhe a coluna', async () => {
    const tables = makeTables();
    render(<RelationshipDialog tables={tables} existingRelationships={[]} onClose={vi.fn()} onCreate={vi.fn()} onUpdate={vi.fn()} />);
    const header = screen.getByTestId('relationship-dialog-from-preview-col-Valor');
    fireEvent.click(header);
    // A coluna escolhida fica destacada (classe amber) — verifica a troca de estado.
    expect(header.className).toContain('bg-amber-400');
  });

  it('salva e chama onCreate com os campos do formulário', async () => {
    const tables = makeTables();
    const onCreate = vi.fn();
    const onClose = vi.fn();
    render(<RelationshipDialog tables={tables} existingRelationships={[]} onClose={onClose} onCreate={onCreate} onUpdate={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('relationship-dialog-reason')).toBeTruthy());
    fireEvent.click(screen.getByTestId('relationship-dialog-save'));
    expect(onCreate).toHaveBeenCalledTimes(1);
    const created = onCreate.mock.calls[0][0] as Relationship;
    expect(created.fromTable).toBe('fAberturas');
    expect(created.toTable).toBe('dCalendario');
    expect(onClose).toHaveBeenCalled();
  });

  it('recusa salvar quando a cardinalidade contraria os dados, e permite usar a sugerida', async () => {
    const tables = makeTables();
    const onCreate = vi.fn();
    render(<RelationshipDialog tables={tables} existingRelationships={[]} onClose={vi.fn()} onCreate={onCreate} onUpdate={vi.fn()} />);
    await waitFor(() => expect(screen.getByTestId('relationship-dialog-reason')).toBeTruthy());
    // dCalendario[Mês/Ano] repete -> forçar "1:1" deve ser recusado.
    fireEvent.change(screen.getByTestId('relationship-dialog-cardinality'), { target: { value: '1:1' } });
    fireEvent.click(screen.getByTestId('relationship-dialog-save'));
    expect(onCreate).not.toHaveBeenCalled();
    expect(screen.getByTestId('relationship-dialog-error')).toBeTruthy();

    fireEvent.click(screen.getByTestId('relationship-dialog-force'));
    expect(onCreate).toHaveBeenCalledTimes(1);
  });

  it('modo edição chama onUpdate com o id existente', async () => {
    const tables = makeTables();
    const editing: Relationship = {
      id: 'r1', fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
    };
    const onUpdate = vi.fn(() => ({ ok: true }));
    render(<RelationshipDialog tables={tables} editing={editing} existingRelationships={[editing]} onClose={vi.fn()} onCreate={vi.fn()} onUpdate={onUpdate} />);
    await waitFor(() => expect(screen.getByTestId('relationship-dialog-reason')).toBeTruthy());
    fireEvent.click(screen.getByTestId('relationship-dialog-save'));
    expect(onUpdate).toHaveBeenCalledWith('r1', expect.objectContaining({ fromTable: 'fAberturas', toTable: 'dCalendario' }), { force: false });
  });

  it('1:1 trava a direção do filtro cruzado em "Ambas"', async () => {
    const tables = makeTables();
    render(<RelationshipDialog tables={tables} existingRelationships={[]} onClose={vi.fn()} onCreate={vi.fn()} onUpdate={vi.fn()} />);
    fireEvent.change(screen.getByTestId('relationship-dialog-cardinality'), { target: { value: '1:1' } });
    const select = screen.getByTestId('relationship-dialog-cross-filter') as HTMLSelectElement;
    expect(select.value).toBe('both');
    expect(select.disabled).toBe(true);
  });
});
