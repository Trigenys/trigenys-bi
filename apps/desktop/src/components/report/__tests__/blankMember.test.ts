/**
 * v0.12 (membro em branco): funções puras de `blankMember.ts` — o único
 * lugar que reconhece o sentinela do motor ("Sem dados", `query_planner.rs`/
 * `matrix_columns::BLANK_BUCKET_LABEL`) e o do caminho de drill TS
 * ("(Em branco)", `engine/drill.ts::BLANK_LABEL`), e troca ambos por `null`
 * (o sentinela BLANK real que o Rust entende) nos filtros.
 *
 * v0.12 blank-protocol: a API nova por CHAVE (`isBlankKey`/`labelForKey`/
 * `filterValueForKey`/`tokenForCategory`) é a forma correta — decide
 * "em branco" por `key === null` (`categoryKeys`/`legendKeys` do Rust),
 * nunca pelo texto do rótulo, e por isso não confunde uma categoria REAL
 * chamada "Sem dados" com o membro em branco.
 */
import { describe, expect, it } from 'vitest';
import {
  BACKEND_BLANK_BUCKET_LABEL,
  BLANK_MEMBER_TOKEN,
  NO_DATA_PLACEHOLDER,
  displayCategoryLabel,
  filterValueForCategoryLabel,
  filterValueForKey,
  filterValueForToken,
  isBlankKey,
  isBlankMemberLabel,
  labelForKey,
  labelForToken,
  normalizeNativeFilterValues,
  tokenForCategory,
} from '../blankMember';

describe('isBlankMemberLabel', () => {
  it('reconhece o sentinela do motor Rust ("Sem dados")', () => {
    expect(isBlankMemberLabel(BACKEND_BLANK_BUCKET_LABEL)).toBe(true);
    expect(isBlankMemberLabel('Sem dados')).toBe(true);
  });

  it('reconhece o sentinela TS do caminho de drill ("(Em branco)")', () => {
    expect(isBlankMemberLabel('(Em branco)')).toBe(true);
  });

  it('não confunde outras strings, nem o placeholder de "sem dados nenhum"', () => {
    expect(isBlankMemberLabel('Produto X')).toBe(false);
    expect(isBlankMemberLabel(NO_DATA_PLACEHOLDER)).toBe(false);
    expect(isBlankMemberLabel(null)).toBe(false);
    expect(isBlankMemberLabel(undefined)).toBe(false);
    expect(isBlankMemberLabel(0)).toBe(false);
  });
});

describe('displayCategoryLabel', () => {
  it('troca o sentinela pela tradução ativa, nos três idiomas', () => {
    expect(displayCategoryLabel('Sem dados', '(Em branco)')).toBe('(Em branco)');
    expect(displayCategoryLabel('Sem dados', '(Blank)')).toBe('(Blank)');
    expect(displayCategoryLabel('Sem dados', '(En blanco)')).toBe('(En blanco)');
  });

  it('passa direto qualquer outro rótulo', () => {
    expect(displayCategoryLabel('Produto X', '(Em branco)')).toBe('Produto X');
  });
});

describe('filterValueForCategoryLabel', () => {
  it('membro em branco vira null (nunca a string)', () => {
    expect(filterValueForCategoryLabel('Sem dados')).toBeNull();
    expect(filterValueForCategoryLabel('(Em branco)')).toBeNull();
  });

  it('um valor real passa direto, inclusive um número ou outra string', () => {
    expect(filterValueForCategoryLabel('Produto X')).toBe('Produto X');
    expect(filterValueForCategoryLabel(42)).toBe(42);
  });
});

describe('normalizeNativeFilterValues (segmentador -> Rust)', () => {
  it('troca a string sentinela por null numa lista de seleção', () => {
    expect(normalizeNativeFilterValues(['A', 'Sem dados', 'B'])).toEqual(['A', null, 'B']);
  });

  it('não altera uma lista sem o sentinela', () => {
    expect(normalizeNativeFilterValues(['A', 'B'])).toEqual(['A', 'B']);
  });

  it('também troca o token novo (segmentador com chave) por null', () => {
    expect(normalizeNativeFilterValues(['A', BLANK_MEMBER_TOKEN, 'B'])).toEqual(['A', null, 'B']);
  });
});

// ---------------------------------------------------------------------------
// v0.12 blank-protocol: API por CHAVE — o caso central desta frente é uma
// categoria REAL chamada "Sem dados" (mesmo texto do sentinela do motor)
// distinta do membro em branco (`key === null`). A API legada por texto
// (acima) falha nesse caso de propósito (API diferente, documentado); a
// API por chave abaixo NUNCA erra, porque decide pela chave, não pelo texto.
// ---------------------------------------------------------------------------

describe('isBlankKey', () => {
  it('só é true para key === null', () => {
    expect(isBlankKey(null)).toBe(true);
    expect(isBlankKey(undefined)).toBe(false);
    expect(isBlankKey('Sem dados')).toBe(false);
    expect(isBlankKey(0)).toBe(false);
    expect(isBlankKey('')).toBe(false);
  });
});

describe('labelForKey / filterValueForKey: categoria real "Sem dados" vs. membro em branco', () => {
  it('categoria REAL "Sem dados" (key = a própria string) aparece como "Sem dados" e filtra pela string', () => {
    expect(labelForKey('Sem dados', 'Sem dados', '(Em branco)')).toBe('Sem dados');
    expect(filterValueForKey('Sem dados', 'Sem dados')).toBe('Sem dados');
  });

  it('membro em branco (key = null) aparece como "(Em branco)" e filtra por null', () => {
    expect(labelForKey('Sem dados', null, '(Em branco)')).toBe('(Em branco)');
    expect(filterValueForKey('Sem dados', null)).toBeNull();
  });

  it('chave ausente (undefined) nunca é tratada como em branco', () => {
    expect(labelForKey('Sem dados', undefined, '(Em branco)')).toBe('Sem dados');
    expect(filterValueForKey('Sem dados', undefined)).toBe('Sem dados');
  });
});

describe('tokenForCategory / labelForToken / filterValueForToken (segmentador)', () => {
  it('categoria real "Sem dados" e o membro em branco geram tokens DIFERENTES', () => {
    const realToken = tokenForCategory('Sem dados', 'Sem dados');
    const blankToken = tokenForCategory('Sem dados', null);
    expect(realToken).not.toBe(blankToken);
    expect(blankToken).toBe(BLANK_MEMBER_TOKEN);
    expect(realToken).toBe('Sem dados');
  });

  it('cada token exibe e filtra corretamente, mesmo com o mesmo rótulo', () => {
    const realToken = tokenForCategory('Sem dados', 'Sem dados');
    const blankToken = tokenForCategory('Sem dados', null);
    expect(labelForToken(realToken, '(Em branco)')).toBe('Sem dados');
    expect(labelForToken(blankToken, '(Em branco)')).toBe('(Em branco)');
    expect(filterValueForToken(realToken)).toBe('Sem dados');
    expect(filterValueForToken(blankToken)).toBeNull();
  });
});
