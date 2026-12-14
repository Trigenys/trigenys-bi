// @vitest-environment jsdom
/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import React from 'react';
import { describe, it, expect, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup } from '@testing-library/react';
import { ModelView } from '../ModelView';
import { useBiStore } from '../../../store/useBiStore';

afterEach(cleanup);

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

describe('ModelView (v0.13 — orquestração dos componentes do editor de relacionamentos)', () => {
  it('abre o diálogo de criação e a prévia do Auto Detectar, sem aplicar nada em silêncio', () => {
    useBiStore.setState({
      tables: [
        { id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas', columns: [col('Mês/Ano')], rows: [] } as any,
        { id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true, columns: [col('Mês/Ano')], rows: [] } as any,
      ],
      relationships: [],
    });

    render(<ModelView />);

    expect(screen.queryByTestId('relationship-dialog')).toBeNull();
    fireEvent.click(screen.getByTestId('model-view-new-relationship'));
    expect(screen.getByTestId('relationship-dialog')).toBeTruthy();
    fireEvent.click(screen.getByTestId('relationship-dialog-cancel'));
    expect(screen.queryByTestId('relationship-dialog')).toBeNull();

    expect(useBiStore.getState().relationships).toHaveLength(0);

    fireEvent.click(screen.getByTestId('model-view-auto-detect'));
    expect(screen.getByTestId('auto-detect-preview')).toBeTruthy();
    fireEvent.click(screen.getByTestId('auto-detect-cancel'));
    expect(useBiStore.getState().relationships).toHaveLength(0);
  });

  it('arrastar coluna no diagrama abre o diálogo já preenchido com a origem e o destino', () => {
    useBiStore.setState({
      tables: [
        { id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas', columns: [col('Mês/Ano')], rows: [] } as any,
        { id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario', isCalendar: true, columns: [col('Mês/Ano')], rows: [] } as any,
      ],
      relationships: [],
    });
    render(<ModelView />);
    const source = screen.getByTestId('model-diagram-column-fAberturas-Mês/Ano');
    const target = screen.getByTestId('model-diagram-column-dCalendario-Mês/Ano');
    // Eventos de ponteiro: o drop do HTML5 é interceptado pelo webview do Tauri.
    fireEvent.pointerDown(source, { button: 0, clientX: 10, clientY: 10 });
    fireEvent.pointerMove(target, { clientX: 200, clientY: 200 });
    fireEvent.pointerUp(target, { clientX: 200, clientY: 200 });
    const dialog = screen.getByTestId('relationship-dialog');
    expect(dialog).toBeTruthy();
    expect((screen.getByTestId('relationship-dialog-from-table') as HTMLSelectElement).value).toBe('fAberturas');
    expect((screen.getByTestId('relationship-dialog-to-table') as HTMLSelectElement).value).toBe('dCalendario');
  });
});
