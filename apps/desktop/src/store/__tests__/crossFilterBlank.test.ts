/**
 * v0.12 (membro em branco): `setCrossFilter` tratava `value === null` como
 * "sem valor" (toggle off) — o mesmo caminho que limpa o filtro para
 * `undefined`/`''`/'TODOS'. Isso quebrava o clique no membro em branco
 * (`blankMember.ts::filterValueForCategoryLabel` manda `null` de propósito,
 * o sentinela BLANK que o Rust entende — `dax/mod.rs::blank_member_visible`).
 * `null` agora é um filtro de verdade; só `undefined`/`''`/'TODOS' limpam.
 */
import { afterEach, describe, expect, it } from 'vitest';
import { useBiStore } from '../useBiStore';
import { Table } from '../../types/bi';

const table: Table = {
  id: 't1',
  name: 'dCategoria',
  originalName: 'dCategoria',
  columns: [{ id: 'c1', name: 'Nome', originalName: 'Nome', dataType: 'text' }],
  rows: [],
} as Table;

function seed() {
  const st = useBiStore.getState();
  st.newProject('CrossFilter BLANK teste');
  st.setTables([table]);
}

afterEach(() => {
  useBiStore.setState({ filters: [] });
});

describe('setCrossFilter: membro em branco (null) é um filtro de verdade', () => {
  it('value===null cria um filtro com value:null, não limpa nada', () => {
    seed();
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', null);
    const filters = useBiStore.getState().filters;
    expect(filters).toHaveLength(1);
    expect(filters[0].value).toBeNull();
    expect(filters[0].column).toBe('Nome');
  });

  it('clicar de novo no mesmo membro em branco (null) remove o filtro (toggle)', () => {
    seed();
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', null);
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', null);
    expect(useBiStore.getState().filters).toHaveLength(0);
  });

  it('value===undefined ainda limpa o filtro existente', () => {
    seed();
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', 'A');
    expect(useBiStore.getState().filters).toHaveLength(1);
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', undefined);
    expect(useBiStore.getState().filters).toHaveLength(0);
  });

  it('um valor real (string) continua filtrando normalmente, nunca como BLANK', () => {
    seed();
    useBiStore.getState().setCrossFilter('dCategoria', 'Nome', 'Sem dados');
    const filters = useBiStore.getState().filters;
    expect(filters).toHaveLength(1);
    expect(filters[0].value).toBe('Sem dados');
  });
});
