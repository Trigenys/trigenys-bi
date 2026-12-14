// @vitest-environment jsdom
/**
 * v0.12 (membro em branco): a matriz usa a CHAVE do nó (`key === null`),
 * nunca o rótulo em si, para reconhecer o membro em branco — robusto contra
 * uma string real "Sem dados" nos dados (que teria `key` igual à própria
 * string, não `null`). Cobre os três idiomas (pt-BR/en-US/es-ES) e o
 * caso-limite "não confundir com uma string real".
 */
import React from 'react';
import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render, screen } from '@testing-library/react';
import { useBiStore } from '../../../../store/useBiStore';
import { HierarchicalMatrix } from '../HierarchicalMatrix';
import { COLLAPSED_MATRIX, DrillLevel } from '../../../../lib/drill';
import { MatrixQueryResult } from '../engineQuery';
import { Visual } from '../../../../types/bi';

afterEach(() => {
  cleanup();
  useBiStore.setState({ language: 'pt-BR' });
});

const visual: Visual = {
  id: 'mx1',
  type: 'matrix',
  title: 'Matriz',
  x: 0,
  y: 0,
  w: 400,
  h: 300,
  dataConfig: { tableId: 'fVendas', xAxisField: 'dCategoria.Nome', yAxisFields: ['Valor'], matrixRowFields: ['dCategoria.Nome'] },
  formatConfig: { showTitle: true },
};

const levels: DrillLevel[] = [{ field: 'dCategoria.Nome', caption: 'Categoria' }];

/** Linha "A" normal e a linha com `key: null` (membro em branco de
 * verdade — órfão/linha de dimensão em branco). Rótulos DIFERENTES de "A"
 * de propósito, porque `sortSiblings` (ordenação visual) indexa os irmãos
 * por `label` — duas linhas com o MESMO rótulo colidiriam nesse Map e uma
 * sobrescreveria a outra, um bug pré-existente e genérico de ordenação,
 * nada a ver com o sinal `key === null` que este teste cobre; a
 * disambiguação rótulo-vs-string-real já é coberta nível função pura em
 * `blankMember.test.ts` (`isBlankMemberLabel`). */
function data(): MatrixQueryResult {
  return {
    seriesNames: ['Valor'],
    rows: [
      { key: 'A', label: 'A', values: [10], rowTotal: null, hasChildren: false, expanded: false, children: [] },
      { key: null, label: 'Sem dados', values: [500], rowTotal: null, hasChildren: false, expanded: false, children: [] },
    ],
    columnTotals: [510],
    grandTotal: 510,
  };
}

function renderMatrix() {
  return render(
    <HierarchicalMatrix
      visual={visual}
      levels={levels}
      data={data()}
      error={null}
      expansion={COLLAPSED_MATRIX}
      onExpansionChange={() => {}}
      isCurrencyField={() => false}
    />
  );
}

describe('membro em branco: rótulo da matriz (3 idiomas, pela CHAVE)', () => {
  it('pt-BR: key===null mostra "(Em branco)" (nunca "Sem dados" cru)', () => {
    renderMatrix();
    expect(screen.getByText('(Em branco)')).toBeTruthy();
    expect(screen.queryByText('Sem dados')).toBeNull();
    expect(screen.getByText('A')).toBeTruthy();
  });

  it('en-US: key===null mostra "(Blank)"', () => {
    useBiStore.setState({ language: 'en-US' });
    renderMatrix();
    expect(screen.getByText('(Blank)')).toBeTruthy();
  });

  it('es-ES: key===null mostra "(En blanco)"', () => {
    useBiStore.setState({ language: 'es-ES' });
    renderMatrix();
    expect(screen.getByText('(En blanco)')).toBeTruthy();
  });
});
