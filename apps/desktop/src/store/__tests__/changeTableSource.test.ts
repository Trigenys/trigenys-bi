import { describe, it, expect, beforeEach, vi } from 'vitest';

// Bug relatado pelo Luis (build 0.12.0-teste.1, projeto Rhino): o fluxo
// "Substituir dados" (FieldsPane -> DataSourceModal, modo targetMode
// 'replace') chamava `replaceTableData` direto com as colunas/linhas cruas
// da importação nova, SEM passar pela consulta do Power Query — as etapas
// do usuário ficavam órfãs em `appliedSteps` (sem refletir no
// modelo/grade). No Power BI, trocar a fonte (Configurações da fonte de
// dados / editar a etapa Fonte) só troca o caminho; todas as etapas
// continuam valendo. `changeTableSource` é o equivalente: troca só
// `query.source.path`/`.sheet` e reaplica as etapas existentes via
// `refreshEtlTable`.
const loadRaw = vi.fn();
const apply = vi.fn();
vi.mock('../../services/etl/etlClient', async importOriginal => {
  const actual = await importOriginal<typeof import('../../services/etl/etlClient')>();
  return { ...actual, etlLoadRaw: (...a: unknown[]) => loadRaw(...a), etlApply: (...a: unknown[]) => apply(...a) };
});

const { useBiStore } = await import('../useBiStore');

function addFileTable(id: string) {
  useBiStore.getState().addTable({
    id,
    name: 'fLancamentos',
    originalName: 'fLançamentos',
    columns: [
      { id: 'c_data', name: 'Data', originalName: 'Data', dataType: 'date' },
      { id: 'c_valor', name: 'Valor', originalName: 'Valor', dataType: 'currency' },
      { id: 'c_tipo', name: 'Tipo', originalName: 'Tipo', dataType: 'text' },
    ],
    rows: [{ Data: '2026-01-01', Valor: 100, Tipo: 'Entrada' }],
    sourceConfig: { type: 'xlsx', filePath: '/old/Fluxo.xlsx', sheetName: 'fLançamentos' },
  } as any);
}

describe('changeTableSource (Alterar Fonte / Configurações da fonte de dados)', () => {
  beforeEach(() => {
    loadRaw.mockReset();
    apply.mockReset();
    useBiStore.setState({ appliedSteps: {}, appliedQuerySnapshot: {}, selectedStepByTable: {} });
  });

  it('troca só o caminho da Fonte e preserva as etapas existentes do usuário', async () => {
    addFileTable('t_fl');
    // Simula um usuário que já editou a consulta no Power Query: além das
    // 3 etapas padrão de import, adicionou um filtro e uma ordenação.
    useBiStore.getState().setQuery('t_fl', {
      name: 'fLançamentos',
      source: { kind: 'excel', path: '/old/Fluxo.xlsx', sheet: 'fLançamentos' },
      steps: [
        { id: 's1', name: 'Promoted Headers', op: 'promoteHeaders' },
        { id: 's2', name: 'Changed Type', op: 'changeType', columns: [{ column: 'Valor', type: 'currency' }] },
        { id: 's3', name: 'Linhas Filtradas', op: 'filterRows', condition: { column: 'Tipo', op: 'eq', value: 'Entrada' } },
        { id: 's4', name: 'Classificado', op: 'sort', by: [{ column: 'Data', descending: true }] },
      ],
    });

    apply.mockResolvedValue({
      columns: [
        { name: 'Data', originalName: 'Data', dataType: 'date' },
        { name: 'Valor', originalName: 'Valor', dataType: 'currency' },
        { name: 'Tipo', originalName: 'Tipo', dataType: 'text' },
      ],
      rows: [{ Data: '2026-11-28', Valor: 500, Tipo: 'Entrada' }],
      totalRows: 1,
    });

    const res = await useBiStore.getState().changeTableSource('t_fl', {
      filePath: '/new/Fluxo de Caixa Tab. Fato - Rhino.xlsx',
      sheetName: 'fLançamentos',
    });

    expect(res.ok).toBe(true);
    const query = useBiStore.getState().appliedSteps['t_fl'];
    // Só a Fonte muda...
    expect(query.source).toMatchObject({ kind: 'excel', path: '/new/Fluxo de Caixa Tab. Fato - Rhino.xlsx', sheet: 'fLançamentos' });
    // ...as 4 etapas do usuário continuam todas lá, na mesma ordem.
    expect(query.steps.map(s => s.name)).toEqual(['Promoted Headers', 'Changed Type', 'Linhas Filtradas', 'Classificado']);

    const table = useBiStore.getState().tables.find(t => t.id === 't_fl')!;
    expect(table.sourceConfig?.filePath).toBe('/new/Fluxo de Caixa Tab. Fato - Rhino.xlsx');

    // `refreshEtlTable` relê a fonte nova e reaplica a consulta inteira.
    expect(loadRaw).toHaveBeenCalledWith(
      expect.objectContaining({ source: expect.objectContaining({ path: '/new/Fluxo de Caixa Tab. Fato - Rhino.xlsx' }) })
    );
    expect(apply).toHaveBeenCalledWith(
      expect.objectContaining({ query: expect.objectContaining({ steps: expect.arrayContaining([expect.objectContaining({ id: 's3' })]) }) })
    );
  });

  it('se uma etapa usa coluna que sumiu no arquivo novo, a etapa fica com erro mas não é apagada', async () => {
    addFileTable('t_fl2');
    useBiStore.getState().setQuery('t_fl2', {
      name: 'fLançamentos',
      source: { kind: 'excel', path: '/old/Fluxo.xlsx', sheet: 'fLançamentos' },
      steps: [{ id: 's1', name: 'Linhas Filtradas', op: 'filterRows', condition: { column: 'Categoria', op: 'eq', value: 'Combustível' } }],
    });
    apply.mockRejectedValue(new Error('A coluna "Categoria" não existe na tabela de origem.'));

    const res = await useBiStore.getState().changeTableSource('t_fl2', { filePath: '/new/semCategoria.xlsx' });

    expect(res.ok).toBe(false);
    expect(res.message).toContain('Categoria');
    // A etapa continua na consulta (não foi removida pelo erro).
    const query = useBiStore.getState().appliedSteps['t_fl2'];
    expect(query.steps).toHaveLength(1);
    expect(query.steps[0].name).toBe('Linhas Filtradas');
  });
});
