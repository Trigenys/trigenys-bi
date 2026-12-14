/**
 * @license
 * SPDX-License-Identifier: 0BSD
 */

/**
 * v0.13 Rodada 2 (Frente E): movido de `FieldsPane.tsx` para `src/lib` para
 * ser reaproveitado pela Paleta de Comandos (`src/lib/commandPalette.ts`) e
 * por qualquer outra busca textual do app. `FieldsPane.tsx` reexporta este
 * símbolo para não quebrar nenhum import existente.
 *
 * Minúsculas e sem acentos ("Lançamentos" casa com "lancamentos").
 */
export function normalizeSearch(text: string): string {
  return text.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().trim();
}

/**
 * Fuzzy match simples (subsequência): cada caractere da consulta precisa
 * aparecer em ordem no texto, não necessariamente contíguo. Ignora acento
 * e caixa (via `normalizeSearch`). Usado pela Paleta de Comandos.
 *
 * Devolve um score (maior = melhor) ou `null` se não casar. A pontuação
 * favorece: match no início do texto, substring contígua e matches mais
 * compactos (poucos "buracos" entre os caracteres).
 */
export function fuzzyScore(text: string, query: string): number | null {
  const t = normalizeSearch(text);
  const q = normalizeSearch(query);
  if (!q) return 0;

  // Substring contígua: pontuação alta, bônus extra se for prefixo.
  const idx = t.indexOf(q);
  if (idx !== -1) {
    return idx === 0 ? 1000 : 500 - idx;
  }

  // Subsequência: percorre o texto marcando onde cada char da query casou.
  let ti = 0;
  let qi = 0;
  let firstMatch = -1;
  let lastMatch = -1;
  let gaps = 0;
  while (ti < t.length && qi < q.length) {
    if (t[ti] === q[qi]) {
      if (firstMatch === -1) firstMatch = ti;
      if (lastMatch !== -1) gaps += ti - lastMatch - 1;
      lastMatch = ti;
      qi += 1;
    }
    ti += 1;
  }
  if (qi < q.length) return null; // nem toda a query foi encontrada em ordem

  const compactness = lastMatch - firstMatch + 1;
  return 200 - firstMatch - gaps - compactness * 0.1;
}

/** true se `query` casa (substring ou subsequência) com `text`. */
export function fuzzyMatch(text: string, query: string): boolean {
  return fuzzyScore(text, query) !== null;
}
