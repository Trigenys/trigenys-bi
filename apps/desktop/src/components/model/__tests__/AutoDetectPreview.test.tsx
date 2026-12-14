// @vitest-environment jsdom
/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import React from 'react';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { AutoDetectPreview, detectRelationshipCandidates } from '../AutoDetectPreview';
import { Relationship, Table } from '../../../types/bi';

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

function makeTables(): Table[] {
  return [
    { id: 'fVendas', name: 'fVendas', originalName: 'fVendas', columns: [col('Data', 'date'), col('ID_Cliente')], rows: [
      { Data: '2026-01-01', ID_Cliente: 1 }, { Data: '2026-01-02', ID_Cliente: 2 },
    ] } as any,
    { id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true, columns: [col('Data', 'date')], rows: [
      { Data: '2026-01-01' }, { Data: '2026-01-02' },
    ] } as any,
    { id: 'dCliente', name: 'dCliente', originalName: 'dCliente', isDim: true, columns: [col('ID_Cliente')], rows: [
      { ID_Cliente: 1 }, { ID_Cliente: 2 },
    ] } as any,
  ];
}

afterEach(cleanup);

describe('detectRelationshipCandidates (varredura pura)', () => {
  it('encontra os pares por nome de coluna, dimensão/calendário como lado "de"', () => {
    const candidates = detectRelationshipCandidates(makeTables(), []);
    const keys = candidates.map(c => `${c.fromTable.name}->${c.toTable.name}[${c.fromColumn}]`);
    expect(keys).toContain('dCalendario->fVendas[Data]');
    expect(keys).toContain('dCliente->fVendas[ID_Cliente]');
    expect(candidates).toHaveLength(2);
  });

  it('não repete um candidato já existente em relationships', () => {
    const existing: Relationship = {
      id: 'r1', fromTable: 'dCalendario', fromColumn: 'Data', toTable: 'fVendas', toColumn: 'Data',
      cardinality: '1:N', crossFilterDirection: 'single', isActive: true,
    };
    const candidates = detectRelationshipCandidates(makeTables(), [existing]);
    expect(candidates.some(c => c.fromTable.name === 'dCalendario')).toBe(false);
  });
});

describe('AutoDetectPreview (v0.13 — prévia com confirmação)', () => {
  it('nada é aplicado antes de clicar em "Aplicar"', () => {
    const onApply = vi.fn();
    render(<AutoDetectPreview tables={makeTables()} relationships={[]} onClose={vi.fn()} onApply={onApply} />);
    expect(onApply).not.toHaveBeenCalled();
    expect(screen.getAllByRole('checkbox').length).toBe(2);
  });

  it('desmarcar uma linha a exclui do que é aplicado', () => {
    const onApply = vi.fn();
    const onClose = vi.fn();
    render(<AutoDetectPreview tables={makeTables()} relationships={[]} onClose={onClose} onApply={onApply} />);
    const checkboxes = screen.getAllByRole('checkbox');
    fireEvent.click(checkboxes[0]);
    fireEvent.click(screen.getByTestId('auto-detect-apply'));
    expect(onApply).toHaveBeenCalledTimes(1);
    expect(onApply.mock.calls[0][0]).toHaveLength(1);
    expect(onClose).toHaveBeenCalled();
  });

  it('sem candidatos, mostra a mensagem vazia e desabilita Aplicar', () => {
    render(<AutoDetectPreview tables={[]} relationships={[]} onClose={vi.fn()} onApply={vi.fn()} />);
    expect(screen.getByTestId('auto-detect-empty')).toBeTruthy();
    expect((screen.getByTestId('auto-detect-apply') as HTMLButtonElement).disabled).toBe(true);
  });
});
