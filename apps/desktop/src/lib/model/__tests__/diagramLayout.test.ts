/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
import { describe, it, expect } from 'vitest';
import { defaultTablePosition, cardConnectorPoints, midpoint, diagramCanvasSize } from '../diagramLayout';

describe('defaultTablePosition', () => {
  it('é determinística pelo índice (grade 4 colunas)', () => {
    expect(defaultTablePosition(0)).toEqual({ x: 40, y: 40 });
    expect(defaultTablePosition(1).x).toBeGreaterThan(defaultTablePosition(0).x);
    expect(defaultTablePosition(4).y).toBeGreaterThan(defaultTablePosition(0).y);
  });
});

describe('cardConnectorPoints', () => {
  it('conecta pela lateral quando a diferença horizontal domina', () => {
    const from = { x: 0, y: 0, w: 240, h: 160 };
    const to = { x: 400, y: 10, w: 240, h: 160 };
    const p = cardConnectorPoints(from, to);
    expect(p.x1).toBe(240); // borda direita de `from`
    expect(p.x2).toBe(400); // borda esquerda de `to`
  });

  it('conecta por cima/baixo quando a diferença vertical domina', () => {
    const from = { x: 0, y: 0, w: 240, h: 160 };
    const to = { x: 10, y: 400, w: 240, h: 160 };
    const p = cardConnectorPoints(from, to);
    expect(p.y1).toBe(160); // borda inferior de `from`
    expect(p.y2).toBe(400); // borda superior de `to`
  });

  it('inverte a direção quando `to` está à esquerda/acima de `from`', () => {
    const from = { x: 400, y: 0, w: 240, h: 160 };
    const to = { x: 0, y: 0, w: 240, h: 160 };
    const p = cardConnectorPoints(from, to);
    expect(p.x1).toBe(400); // borda esquerda de `from`
    expect(p.x2).toBe(240); // borda direita de `to`
  });
});

describe('midpoint', () => {
  it('é o ponto médio exato', () => {
    expect(midpoint({ x1: 0, y1: 0, x2: 10, y2: 20 })).toEqual({ x: 5, y: 10 });
  });
});

describe('diagramCanvasSize', () => {
  it('nunca fica menor que o tamanho mínimo', () => {
    expect(diagramCanvasSize([])).toEqual({ width: 800, height: 600 });
  });

  it('cresce para caber o cartão mais distante', () => {
    const size = diagramCanvasSize([{ x: 1000, y: 50 }]);
    expect(size.width).toBeGreaterThan(1000 + 240);
  });
});
