/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */
/**
 * v0.13 Frente A: geometria pura do diagrama de relacionamentos
 * (`ModelDiagram.tsx`). Isolada do React/DOM para ser testável com
 * vitest sem jsdom e sem depender de `getBoundingClientRect` (que o
 * jsdom não calcula de verdade).
 */

export interface Rect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export const DEFAULT_CARD_WIDTH = 240;
/** Altura padrão de um cartão de tabela sem posição salva — aproximação
 * só para o ponto de ancoragem das linhas; o cartão real pode crescer com
 * o número de colunas (scroll interno), o que não afeta o ponto usado
 * aqui (sempre a borda do retângulo "nominal"). */
export const DEFAULT_CARD_HEIGHT = 160;
const GRID_GAP_X = 300;
const GRID_GAP_Y = 220;
const GRID_COLUMNS = 4;

/** Posição padrão (grade) para uma tabela sem `x`/`y` salvos — determinística
 * pelo índice na lista de tabelas, para o diagrama nunca pular de lugar à
 * toa entre re-renders. */
export function defaultTablePosition(index: number): { x: number; y: number } {
  const col = index % GRID_COLUMNS;
  const row = Math.floor(index / GRID_COLUMNS);
  return { x: 40 + col * GRID_GAP_X, y: 40 + row * GRID_GAP_Y };
}

/** Pontos de ancoragem da linha entre dois cartões de tabela (borda a
 * borda, nunca centro a centro — evita a linha atravessar por cima do
 * cartão). Conecta pela lateral quando a diferença horizontal domina, e
 * por cima/baixo quando a diferença vertical domina; se os dois cartões
 * forem a mesma tabela (auto-relacionamento, raro mas possível), devolve
 * um ponto único. */
export function cardConnectorPoints(from: Rect, to: Rect): { x1: number; y1: number; x2: number; y2: number } {
  const fromCenter = { x: from.x + from.w / 2, y: from.y + from.h / 2 };
  const toCenter = { x: to.x + to.w / 2, y: to.y + to.h / 2 };
  const dx = toCenter.x - fromCenter.x;
  const dy = toCenter.y - fromCenter.y;

  if (Math.abs(dx) >= Math.abs(dy)) {
    const fromX = dx >= 0 ? from.x + from.w : from.x;
    const toX = dx >= 0 ? to.x : to.x + to.w;
    return { x1: fromX, y1: fromCenter.y, x2: toX, y2: toCenter.y };
  }
  const fromY = dy >= 0 ? from.y + from.h : from.y;
  const toY = dy >= 0 ? to.y : to.y + to.h;
  return { x1: fromCenter.x, y1: fromY, x2: toCenter.x, y2: toY };
}

/** Ponto médio de uma linha (onde o duplo-clique de editar e os rótulos
 * "1"/"*" são ancorados). */
export function midpoint(p: { x1: number; y1: number; x2: number; y2: number }): { x: number; y: number } {
  return { x: (p.x1 + p.x2) / 2, y: (p.y1 + p.y2) / 2 };
}

/** Tamanho mínimo do SVG do diagrama para que nenhum cartão fique cortado. */
export function diagramCanvasSize(
  positions: { x: number; y: number }[],
  cardWidth = DEFAULT_CARD_WIDTH,
  cardHeight = DEFAULT_CARD_HEIGHT
): { width: number; height: number } {
  let maxX = 800;
  let maxY = 600;
  for (const p of positions) {
    maxX = Math.max(maxX, p.x + cardWidth + 60);
    maxY = Math.max(maxY, p.y + cardHeight + 60);
  }
  return { width: maxX, height: maxY };
}
