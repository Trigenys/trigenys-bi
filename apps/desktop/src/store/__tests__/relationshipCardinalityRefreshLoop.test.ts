import { describe, it, expect, vi, beforeEach } from 'vitest';

// v0.12.1: reproduz o bug relatado pelo Luis — editar a cardinalidade de
// um relacionamento (pelo mesmo handler que o modal de edição da
// ModelView usa, `updateRelationship`) e então clicar em "Atualizar"
// (`refreshAllData`). O teste falha se:
//   (a) houver mais chamadas de sync ao Rust do que o esperado (laço);
//   (b) `isRefreshingData` não voltar a `false` num tempo razoável;
//   (c) a promessa de `refreshAllData` ficar pendente para sempre.
vi.mock('../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../bridge/tauriBridge');
  return {
    ...actual,
    isTauriRuntime: vi.fn(() => true),
    syncModelToRust: vi.fn(async () => 0),
  };
});

import { useBiStore } from '../useBiStore';
import { syncModelToRust } from '../../bridge/tauriBridge';
import type { Table, Relationship } from '../../types/bi';

function col(name: string, dataType: any = 'text') {
  return { id: name, name, originalName: name, dataType };
}

// dCalendario: 2 datas por mês (Mês/Ano repetido) — igual ao estado real
// do Luis (ele tinha 275 linhas; aqui 16 bastam para o mesmo não-único).
const MONTHS: Array<[string, string, number]> = [
  ['Abr', '04', 124_941.54], ['Mai', '05', 118_459.22], ['Jun', '06', 190_707.83],
  ['Jul', '07', 180_049.76], ['Ago', '08', 62_699.87], ['Set', '09', 114_336.68],
  ['Out', '10', 149_610.66], ['Nov', '11', 184_830],
];

function buildTables(): Table[] {
  const dCalendarioRows: Record<string, any>[] = [];
  for (const [name, mm] of MONTHS) {
    for (const dd of ['01', '15']) {
      dCalendarioRows.push({ Data: `2026-${mm}-${dd}`, 'Mês/Ano': `${name}/2026` });
    }
  }
  const fAberturasRows = MONTHS.map(([name, mm, valor]) => ({
    Data: `2026-${mm}-01`,
    'Mês/Ano': `${name}/2026`,
    Valor: valor,
  }));
  const fLancamentosRows = MONTHS.flatMap(([, mm]) => [
    { Data: `2026-${mm}-05`, Categoria: 'Serviços', Valor: 10 },
    { Data: `2026-${mm}-20`, Categoria: 'Produtos', Valor: 20 },
  ]);

  return [
    {
      id: 'dCalendario', name: 'dCalendario', originalName: 'dCalendario',
      columns: [col('Data', 'date'), col('Mês/Ano')],
      rows: dCalendarioRows,
    } as any,
    {
      id: 'fAberturas', name: 'fAberturas', originalName: 'fAberturas',
      columns: [col('Data', 'date'), col('Mês/Ano'), col('Valor', 'currency')],
      rows: fAberturasRows,
    } as any,
    {
      id: 'fLancamentos', name: 'fLancamentos', originalName: 'fLancamentos',
      columns: [col('Data', 'date'), col('Categoria'), col('Valor', 'currency')],
      rows: fLancamentosRows,
    } as any,
  ];
}

function buildRelationships(): Relationship[] {
  return [
    {
      id: 'rel_lanc_cal', fromTable: 'fLancamentos', fromColumn: 'Data',
      toTable: 'dCalendario', toColumn: 'Data',
      cardinality: 'N:1', crossFilterDirection: 'single', isActive: true,
    },
    {
      id: 'rel_cal_ab_mesano', fromTable: 'dCalendario', fromColumn: 'Mês/Ano',
      toTable: 'fAberturas', toColumn: 'Mês/Ano',
      cardinality: 'N:1', crossFilterDirection: 'single', isActive: true,
    },
    {
      id: 'rel_cal_ab_data', fromTable: 'dCalendario', fromColumn: 'Data',
      toTable: 'fAberturas', toColumn: 'Data',
      cardinality: 'N:1', crossFilterDirection: 'single', isActive: false,
    },
  ];
}

describe('editar cardinalidade/direção + Atualizar nunca entra em laço nem fica preso (v0.12.1)', () => {
  beforeEach(() => {
    vi.mocked(syncModelToRust).mockClear();
    useBiStore.setState({
      tables: buildTables(),
      relationships: buildRelationships(),
      measures: [],
      isRefreshingData: false,
      sourcePbipPath: null,
    } as any);
  });

  it('updateRelationship faz UMA chamada de sync por edição (nunca um laço)', async () => {
    // Trocar só a direção para "Ambas" é sempre válido (não depende da
    // unicidade dos dados) — é o próprio cenário do item (1) do pedido do
    // Luis: dCalendario[Mês/Ano] -> fAberturas[Mês/Ano], N:1, "Ambas".
    useBiStore.getState().updateRelationship('rel_cal_ab_mesano', { crossFilterDirection: 'both' });
    await vi.waitFor(() => expect(syncModelToRust).toHaveBeenCalledTimes(1));

    // fAberturas[Data] e dCalendario[Data] são os dois únicos no dataset —
    // 1:1 é uma cardinalidade válida pelos dados (ver também o teste
    // Rust `rhino_one_to_one_data_filters_both_directions`).
    useBiStore.getState().updateRelationship('rel_cal_ab_data', { cardinality: '1:1', isActive: true });
    await vi.waitFor(() => expect(syncModelToRust).toHaveBeenCalledTimes(2));

    useBiStore.getState().updateRelationship('rel_cal_ab_data', { crossFilterDirection: 'both' });
    await vi.waitFor(() => expect(syncModelToRust).toHaveBeenCalledTimes(3));

    // Sem subscribe/efeito reagindo a `relationships` e reaplicando a
    // edição — espera um pouco e confirma que NADA mais chamou o bridge.
    await new Promise(r => setTimeout(r, 50));
    expect(syncModelToRust).toHaveBeenCalledTimes(3);
  });

  it('"Atualizar" depois de editar a cardinalidade termina e volta isRefreshingData a false (nunca spinner eterno)', async () => {
    useBiStore.getState().updateRelationship('rel_cal_ab_data', { cardinality: '1:1', isActive: true, crossFilterDirection: 'single' });
    await vi.waitFor(() => expect(syncModelToRust).toHaveBeenCalledTimes(1));
    vi.mocked(syncModelToRust).mockClear();

    const callCountBefore = vi.mocked(syncModelToRust).mock.calls.length;
    const resultPromise = useBiStore.getState().refreshAllData();

    // A promessa de `refreshAllData` tem de resolver (nunca ficar pendente
    // para sempre) — o próprio `await` falha o teste pelo timeout padrão
    // do vitest se isso não acontecer.
    const result = await resultPromise;

    expect(result.error).toBeUndefined();
    expect(useBiStore.getState().isRefreshingData).toBe(false);

    // Nenhuma das tabelas tem `sourceConfig`/consulta ETL (são tabelas de
    // amostra), então o único sync esperado é o final de
    // `refreshAllData` — nunca uma cascata de chamadas repetidas.
    expect(vi.mocked(syncModelToRust).mock.calls.length - callCountBefore).toBeLessThanOrEqual(1);
  });

  it('rejeita a cardinalidade inválida (dCalendario[Mês/Ano] repetido) ANTES de sincronizar com o Rust', async () => {
    const before = vi.mocked(syncModelToRust).mock.calls.length;
    const res = useBiStore.getState().updateRelationship('rel_cal_ab_data', {
      fromTable: 'fAberturas', fromColumn: 'Mês/Ano', toTable: 'dCalendario', toColumn: 'Mês/Ano',
      cardinality: 'N:1', isActive: false,
    });
    expect(res.ok).toBe(false);
    expect(res.message).toContain('dCalendario[Mês/Ano]');
    expect(res.message).toContain('valores repetidos');
    // Nunca chega a chamar o bridge com uma escolha inválida.
    await new Promise(r => setTimeout(r, 20));
    expect(vi.mocked(syncModelToRust).mock.calls.length).toBe(before);
  });
});
