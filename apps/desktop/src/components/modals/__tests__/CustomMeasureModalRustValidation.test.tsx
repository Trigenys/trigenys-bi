// @vitest-environment jsdom
// v0.12 Rodada 2, Frente D1: FormulaEditor/CustomMeasureModal param de
// SUMX('fLançamentos', 'fLançamentos'[Valor] * IF('fLançamentos'[Tipo] ==
// "Entrada", 1, -1)) deve mostrar UM resultado de validação (vindo do
// `dax_validate` do Rust, mockado aqui), sem a antiga divergência TS-vs-
// -Rust em que o editor mostrava "A coluna [] não existe" junto com
// "Sintaxe DAX válida" (ver docs/V012.md Rodada 2, Frente D1 e
// src/engine/expr/__tests__/bareTableArg.test.ts para o bug original).
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, cleanup, waitFor } from '@testing-library/react';
import React from 'react';

vi.mock('../../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../../bridge/tauriBridge');
  return {
    ...actual,
    isTauriRuntime: vi.fn(() => true),
    daxValidateNative: vi.fn(async () => ({
      ok: true,
      diagnostics: [],
      resultType: 'Decimal',
      sampleValue: 42,
    })),
  };
});

import { useBiStore } from '../../../store/useBiStore';
import { CustomMeasureModal } from '../CustomMeasureModal';

const FORMULA = `SUMX('fLançamentos', 'fLançamentos'[Valor] * IF('fLançamentos'[Tipo] == "Entrada", 1, -1))`;

describe('CustomMeasureModal + FormulaEditor: validação única via Rust (dax_validate mock)', () => {
  beforeEach(() => {
    useBiStore.setState({
      tables: [
        {
          id: 'fLancamentos',
          name: 'fLançamentos',
          originalName: 'fLançamentos',
          columns: [
            { id: 'c1', name: 'Valor', originalName: 'Valor', dataType: 'number' },
            { id: 'c2', name: 'Tipo', originalName: 'Tipo', dataType: 'text' },
          ],
          rows: [],
        } as any,
      ],
      measures: [],
      customMeasureModalOpen: true,
      editingMeasureId: null,
    });
  });
  afterEach(() => cleanup());

  it('exibe um único resultado de validação (sem "não existe" ao lado de "válida")', async () => {
    render(<CustomMeasureModal />);

    const textarea = screen.getByPlaceholderText(
      /Total Vendas.*Custo Total/i
    ) as HTMLTextAreaElement;
    fireEvent.change(textarea, { target: { value: FORMULA } });

    // CustomMeasureModal's own status box (Rust-sourced).
    await waitFor(() => {
      expect(screen.getByText('Sintaxe DAX válida')).toBeTruthy();
    });

    // FormulaEditor's bottom status bar gets the SAME result via
    // `externalValidation` -- it must agree, not show a second,
    // conflicting message.
    await waitFor(() => {
      expect(screen.getByText('Fórmula DAX válida')).toBeTruthy();
    });

    // The old parity bug (TS validator disagreeing with Rust) is gone:
    // no "coluna ... não existe" anywhere on screen.
    expect(screen.queryByText(/não existe/i)).toBeNull();
  });
});
