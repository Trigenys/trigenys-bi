// @vitest-environment jsdom
// v0.13 Rodada 2 (Frente E): busca/filtro/prefixos da Paleta de Comandos.
import { describe, it, expect, beforeEach, afterEach } from 'vitest';
import { buildCommandItems, filterCommandItems, parsePrefix } from '../commandPalette';
import { useBiStore } from '../../store/useBiStore';

describe('commandPalette — parsePrefix', () => {
  it('reconhece > (ações), # (medidas) e @ (páginas)', () => {
    expect(parsePrefix('>salvar')).toEqual({ restrictTo: ['action'], query: 'salvar' });
    expect(parsePrefix('#fatur')).toEqual({ restrictTo: ['measure'], query: 'fatur' });
    expect(parsePrefix('@vendas')).toEqual({ restrictTo: ['page'], query: 'vendas' });
  });

  it('sem prefixo, busca em tudo', () => {
    expect(parsePrefix('vendas')).toEqual({ restrictTo: null, query: 'vendas' });
  });
});

describe('commandPalette — buildCommandItems / filterCommandItems', () => {
  let initial: ReturnType<typeof useBiStore.getState>;

  beforeEach(() => {
    initial = useBiStore.getState();
    useBiStore.setState({
      pages: [
        {
          id: 'p1',
          name: 'Lançamentos',
          order: 0,
          visuals: [
            { id: 'v1', type: 'bar', title: 'Vendas por Mês', x: 0, y: 0, w: 1, h: 1, dataConfig: {}, formatConfig: {} },
          ],
        },
        { id: 'p2', name: 'Detalhe', order: 1, visuals: [] },
      ],
      activePageId: 'p1',
      measures: [
        { id: 'm1', name: 'Faturamento Total', tableName: 'fVendas', formula: '1', format: 'currency' },
      ],
      tables: [
        {
          id: 'fVendas',
          name: 'fVendas',
          originalName: 'fVendas',
          columns: [{ id: 'c1', name: 'Valor', originalName: 'Valor', dataType: 'number' }],
          rows: [],
        },
      ],
      appliedSteps: {
        fVendas: { steps: [{ id: 's1' }], source: { kind: 'file' } },
      },
    } as never);
  });

  afterEach(() => {
    useBiStore.setState(initial, true);
  });

  it('indexa páginas, visuais, medidas, tabelas/colunas, consultas e ações', () => {
    const items = buildCommandItems(useBiStore.getState());
    expect(items.some(i => i.type === 'page' && i.label === 'Lançamentos')).toBe(true);
    expect(items.some(i => i.type === 'visual' && i.label === 'Vendas por Mês')).toBe(true);
    expect(items.some(i => i.type === 'measure' && i.label === 'Faturamento Total')).toBe(true);
    expect(items.some(i => i.type === 'table' && i.label === 'fVendas')).toBe(true);
    expect(items.some(i => i.type === 'column' && i.label === 'Valor')).toBe(true);
    expect(items.some(i => i.type === 'query' && i.label === 'fVendas')).toBe(true);
    expect(items.some(i => i.type === 'action' && i.id === 'action:file.save')).toBe(true);
    expect(items.some(i => i.id === 'action:palette.open')).toBe(true);
  });

  it('ação de atalho mostra o atalho formatado', () => {
    const items = buildCommandItems(useBiStore.getState());
    const save = items.find(i => i.id === 'action:file.save')!;
    expect(save.shortcutHint).toBe('Ctrl+S');
  });

  it('busca ignora acento e caixa', () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, 'LANCAMENTOS');
    expect(filtered.some(i => i.label === 'Lançamentos')).toBe(true);
  });

  it('fuzzy por subsequência (ex.: "ftur" casa com "Faturamento Total")', () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, 'ftur');
    expect(filtered.some(i => i.label === 'Faturamento Total')).toBe(true);
  });

  it("prefixo '#' restringe a medidas só", () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, '#fatur');
    expect(filtered.length).toBeGreaterThan(0);
    expect(filtered.every(i => i.type === 'measure')).toBe(true);
  });

  it("prefixo '@' restringe a páginas só", () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, '@lanc');
    expect(filtered.length).toBeGreaterThan(0);
    expect(filtered.every(i => i.type === 'page')).toBe(true);
  });

  it("prefixo '>' restringe a ações só", () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, '>salvar');
    expect(filtered.length).toBeGreaterThan(0);
    expect(filtered.every(i => i.type === 'action')).toBe(true);
    expect(filtered.some(i => i.label === 'Salvar')).toBe(true);
  });

  it('sem busca, itens recentes aparecem primeiro', () => {
    const items = buildCommandItems(useBiStore.getState());
    const pageItem = items.find(i => i.type === 'page')!;
    const filtered = filterCommandItems(items, '', [pageItem.id]);
    expect(filtered[0].id).toBe(pageItem.id);
  });

  it('sem casar nada, devolve lista vazia', () => {
    const items = buildCommandItems(useBiStore.getState());
    const filtered = filterCommandItems(items, 'zzzxxxyyy999');
    expect(filtered).toEqual([]);
  });

  it('executar o item de uma página chama setActivePageId', () => {
    const items = buildCommandItems(useBiStore.getState());
    const detalhe = items.find(i => i.type === 'page' && i.label === 'Detalhe')!;
    detalhe.run();
    expect(useBiStore.getState().activePageId).toBe('p2');
  });

  it('executar o item de um visual seleciona e pede scroll até ele', () => {
    const items = buildCommandItems(useBiStore.getState());
    const visual = items.find(i => i.type === 'visual')!;
    visual.run();
    expect(useBiStore.getState().selectedVisualIds).toEqual(['v1']);
    expect(useBiStore.getState().pendingScrollToVisualId).toBe('v1');
  });

  it('executar o item de uma tabela muda para a Visão de Dados', () => {
    const items = buildCommandItems(useBiStore.getState());
    const table = items.find(i => i.type === 'table')!;
    table.run();
    expect(useBiStore.getState().activeView).toBe('data');
    expect(useBiStore.getState().pendingDataViewTableId).toBe('fVendas');
  });

  it('executar o item de uma consulta Power Query muda para a view "query"', () => {
    const items = buildCommandItems(useBiStore.getState());
    const query = items.find(i => i.type === 'query')!;
    query.run();
    expect(useBiStore.getState().activeView).toBe('query');
    expect(useBiStore.getState().pendingQueryEditorTableId).toBe('fVendas');
  });

  it('executar o item de uma medida abre o modal de edição', () => {
    const items = buildCommandItems(useBiStore.getState());
    const measure = items.find(i => i.type === 'measure')!;
    measure.run();
    expect(useBiStore.getState().customMeasureModalOpen).toBe(true);
    expect(useBiStore.getState().editingMeasureId).toBe('m1');
  });

  it('executar a ação "Abrir DAX Query View" muda a view ativa', () => {
    const items = buildCommandItems(useBiStore.getState());
    const action = items.find(i => i.id === 'action:daxquery.open')!;
    action.run();
    expect(useBiStore.getState().activeView).toBe('daxquery');
  });
});
