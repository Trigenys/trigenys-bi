import { describe, it, expect, beforeEach, vi } from 'vitest';
import type { EtlQuery } from '../../types/etl';

// O comando Rust etl_from_m é simulado: aqui interessa o que a store faz com ele.
const fromM = vi.fn();
const apply = vi.fn();
vi.mock('../../services/etl/etlClient', async importOriginal => {
  const actual = await importOriginal<typeof import('../../services/etl/etlClient')>();
  return { ...actual, etlFromM: (...a: unknown[]) => fromM(...a), etlApply: (...a: unknown[]) => apply(...a) };
});

const { useBiStore } = await import('../useBiStore');

const M = `let
    Source = Excel.Workbook(File.Contents("\\\\tsclient\\Linux\\Rhino.xlsx"), null, true),
    Sheet = Source{[Item="Categorias",Kind="Sheet"]}[Data],
    #"Promoted Headers" = Table.PromoteHeaders(Sheet, [PromoteAllScalars=true])
in
    #"Promoted Headers"`;

function addPbipTable(id: string, extra: Record<string, unknown> = {}) {
  useBiStore.getState().addTable({
    id,
    name: 'dCategorias',
    originalName: 'dCategorias',
    columns: [
      { id: 'c_cat', name: 'Categoria', originalName: 'Categoria', dataType: 'text' },
      { id: 'c_dre', name: 'DRE', originalName: 'DRE', dataType: 'text' },
    ],
    rows: [{ Categoria: 'Aluguel', DRE: 'Sim' }],
    sourceConfig: { type: 'xlsx', filePath: '/home/x/Rhino.xlsx', sheetName: 'Categorias', mScript: M, ...extra },
  } as any);
}

describe('ensureQuery / closeAndApplyQuery (round-trip .pbip)', () => {
  beforeEach(() => {
    fromM.mockReset();
    apply.mockReset();
    useBiStore.setState({ appliedSteps: {}, appliedQuerySnapshot: {}, selectedStepByTable: {} });
  });

  it('turns the table M into editable steps and keeps the import-resolved file path', async () => {
    const parsed: EtlQuery = {
      name: 'dCategorias',
      source: { kind: 'excel', path: '\\\\tsclient\\Linux\\Rhino.xlsx', sheet: 'Categorias' },
      steps: [{ id: '', name: 'Promoted Headers', op: 'promoteHeaders' }],
    };
    fromM.mockResolvedValue({ query: parsed, warnings: [] });
    addPbipTable('t_pbip');
    const q = await useBiStore.getState().ensureQuery('t_pbip');
    expect(fromM).toHaveBeenCalledWith({ name: 'dCategorias', m: M });
    expect(q.source).toEqual({ kind: 'excel', path: '/home/x/Rhino.xlsx', sheet: 'Categorias' });
    expect(q.steps.map(s => s.op)).toEqual(['promoteHeaders']);
    expect(useBiStore.getState().appliedSteps.t_pbip).toEqual(q);
    // v0.12: o import de M já reflete dados aplicados (table.rows veio do
    // mesmo M), então o snapshot "aplicado" tem de nascer igual às etapas,
    // senão isQueryDirty() acha a consulta suja assim que o editor abre,
    // mesmo sem o usuário ter mexido em nada (bug relatado por Luis: banner
    // "Há alterações pendentes" logo na abertura do projeto).
    expect(useBiStore.getState().appliedQuerySnapshot.t_pbip).toEqual(q);
    expect(useBiStore.getState().isQueryDirty('t_pbip')).toBe(false);
    // Segunda chamada não reconverte.
    await useBiStore.getState().ensureQuery('t_pbip');
    expect(fromM).toHaveBeenCalledTimes(1);
  });

  it('falls back to a frozen inline snapshot (never a self-referencing table source) when M is opaque', async () => {
    fromM.mockResolvedValue({ query: { name: 'dCategorias', source: { kind: 'opaqueM', m: 'x' }, steps: [] }, warnings: ['w'] });
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    addPbipTable('t_opaque', { filePath: undefined, type: 'pbip' });
    const q = await useBiStore.getState().ensureQuery('t_opaque');
    warn.mockRestore();
    expect(q.source).toEqual({ kind: 'inline', columns: ['Categoria', 'DRE'], rows: [['Aluguel', 'Sim']] });
    expect(q.steps).toEqual([]);
  });

  it('closeAndApplyQuery keeps column ids by name when steps reorder or drop columns', async () => {
    addPbipTable('t_ids');
    useBiStore.getState().setQuery('t_ids', { name: 'dCategorias', source: { kind: 'excel', path: '/x' }, steps: [] });
    apply.mockResolvedValue({
      columns: [
        { name: 'DRE', originalName: 'DRE', dataType: 'text' },
        { name: 'Nova', originalName: 'Nova', dataType: 'text' },
      ],
      rows: [{ DRE: 'Sim', Nova: 'a' }],
    });
    await useBiStore.getState().closeAndApplyQuery('t_ids');
    const cols = useBiStore.getState().tables.find(t => t.id === 't_ids')!.columns;
    expect(cols[0]).toMatchObject({ id: 'c_dre', name: 'DRE' });
    expect(cols[1].name).toBe('Nova');
    expect(cols[1].id).not.toBe('c_cat');
  });

  it('trusts the Rust dedupe of duplicate step/column names (etl_from_m já dedupa — docs/V012.md)', async () => {
    // O comando Rust real (`etl_from_m` -> `query_from_m` ->
    // `dedupe_imported_steps` em `m_from.rs`) já entrega nomes únicos de
    // etapa e de coluna quando há colisão de verdade no M (Observação do
    // print v0.11 R2: duas etapas "Mesclado Adicionado" com a mesma coluna
    // "Mesclado"). `ensureQuery` não reprocessa mais isso no front-end
    // (bug #2, v0.12): fazia o inverso do esperado quando não havia
    // colisão nenhuma, ver o teste abaixo. Aqui só confere que o resultado
    // já deduplicado do Rust passa direto, sem mudanças.
    const parsed: EtlQuery = {
      name: 'dCategorias',
      source: { kind: 'excel', path: '\\\\tsclient\\Linux\\Rhino.xlsx', sheet: 'Categorias' },
      steps: [
        {
          id: 's1',
          name: 'Mesclado Adicionado',
          op: 'addCustomColumn',
          newColumn: 'Mesclado',
          expression: 'Text.Combine({Text.From([Categoria]), [DRE]}, "/")',
          type: 'text',
        },
        {
          id: 's2',
          name: 'Mesclado Adicionado1',
          op: 'addCustomColumn',
          newColumn: 'Mesclado.1',
          expression: 'Text.Combine({[DRE], Text.From([Categoria])}, "-")',
          type: 'text',
        },
      ],
    };
    fromM.mockResolvedValue({ query: parsed, warnings: [] });
    addPbipTable('t_dup');
    const q = await useBiStore.getState().ensureQuery('t_dup');
    expect(q.steps.map(s => s.name)).toEqual(['Mesclado Adicionado', 'Mesclado Adicionado1']);
    expect(q.steps.map(s => (s as any).newColumn)).toEqual(['Mesclado', 'Mesclado.1']);
  });

  it('bug #2: não renomeia colunas sem colisão real, mesmo quando já existem no esquema final da tabela', async () => {
    // Reproduz o bug do dCalendario do Luis: a tabela final (TMDL) já tem
    // "Semestre" e "Mês/Ano" (são justamente as colunas que estas etapas
    // produzem), e o dedupe antigo usava esse esquema FINAL como "colunas
    // já existentes" — toda etapa que adiciona uma coluna colidia com o
    // próprio resultado final e virava ".1" sem nenhuma duplicata real no M.
    const parsed: EtlQuery = {
      name: 'dCalendario',
      source: { kind: 'excel', path: '\\\\tsclient\\Linux\\Rhino.xlsx', sheet: 'Calendario' },
      steps: [
        { id: 's1', name: 'Added Conditional Column', op: 'addConditionalColumn', newColumn: 'Semestre', rules: [], otherwise: 'S2' },
        { id: 's2', name: 'Merged Columns', op: 'mergeColumns', columns: ['First Characters', 'Ano - Copy'], separator: '/', newColumn: 'Mês/Ano' },
        { id: 's3', name: 'Capitalized Each Word', op: 'textTransform', columns: ['Mês/Ano'], fn: 'proper' },
      ],
    };
    fromM.mockResolvedValue({ query: parsed, warnings: [] });
    addPbipTable('t_cal', {});
    useBiStore.getState().updateTable('t_cal', {
      columns: [
        { id: 'c1', name: 'Semestre', originalName: 'Semestre', dataType: 'text' },
        { id: 'c2', name: 'Mês/Ano', originalName: 'Mês/Ano', dataType: 'text' },
      ],
    } as any);
    const q = await useBiStore.getState().ensureQuery('t_cal');
    expect((q.steps[0] as any).newColumn).toBe('Semestre');
    expect((q.steps[1] as any).newColumn).toBe('Mês/Ano');
    expect((q.steps[2] as any).columns).toEqual(['Mês/Ano']);
  });
});
