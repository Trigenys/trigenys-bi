import { describe, it, expect, beforeEach, vi } from 'vitest';

// v0.12.1 rodada 2: repro do laço real do Luis — editar o xlsx de origem
// FORA do app (linhas novas: fLançamentos 1133->1415, fAberturas 7->8,
// números reais tirados do Rust via src-tauri/src/etl/tests/
// repro_edit_source_grows.rs) e então clicar "Atualizar". O bug real não
// era o Rust (comprovadamente rápido, <1s, nos testes Rust) — era
// `updateTable`/`replaceTableData` disparando `sync_model_to_rust` SEM
// `await` por tabela, deixando N chamadas em voo concorrente com o sync
// final explícito de `refreshAllData`. Este teste falha (volta a falhar
// se alguém reverter `opts.skipSync`) se:
//   (a) houver mais de 1 chamada de sync por `refreshAllData` quando há
//       várias tabelas ETL (laço/redundância);
//   (b) duas chamadas de sync estiverem em voo ao mesmo tempo (a causa
//       real da "amplificação" que nunca terminava num tempo razoável).
const loadRaw = vi.fn();
const apply = vi.fn();
const batch = vi.fn();
vi.mock('../../services/etl/etlClient', async importOriginal => {
  const actual = await importOriginal<typeof import('../../services/etl/etlClient')>();
  return { ...actual, etlLoadRaw: (...a: unknown[]) => loadRaw(...a), etlApply: (...a: unknown[]) => apply(...a), etlRefreshBatch: (...a: unknown[]) => batch(...a) };
});
const syncModel = vi.fn();
let inFlightSync = 0;
let maxConcurrentSync = 0;
vi.mock('../../bridge/tauriBridge', async importOriginal => {
  const actual = await importOriginal<typeof import('../../bridge/tauriBridge')>();
  return {
    ...actual,
    isTauriRuntime: () => true,
    syncModelToRust: (...a: unknown[]) => syncModel(...a),
  };
});

const { useBiStore } = await import('../useBiStore');

function setup() {
  useBiStore.setState({
    tables: [
      {
        id: 't_fab',
        name: 'fAberturas',
        originalName: 'fAberturas',
        columns: [{ id: 'c_data', name: 'Data', originalName: 'Data', dataType: 'date' }],
        rows: [{ Data: '2026-04-01' }],
        sourceConfig: { type: 'xlsx', filePath: '/proj/Fluxo.xlsx', sheetName: 'Aberturas do Mês', mScript: 'let ... in x', pbipRoot: '/proj' },
      },
      {
        id: 't_fl',
        name: 'fLançamentos',
        originalName: 'fLançamentos',
        columns: [{ id: 'c_data', name: 'Data', originalName: 'Data', dataType: 'date' }],
        rows: [{ Data: '2026-04-05' }],
        sourceConfig: { type: 'xlsx', filePath: '/proj/Fluxo.xlsx', sheetName: 'Fato', mScript: 'let ... in y', pbipRoot: '/proj' },
      },
    ] as any,
    appliedSteps: {
      t_fab: { name: 'fAberturas', source: { kind: 'excel', path: '/proj/Fluxo.xlsx', sheet: 'Aberturas do Mês' }, steps: [] },
      t_fl: { name: 'fLançamentos', source: { kind: 'excel', path: '/proj/Fluxo.xlsx', sheet: 'Fato' }, steps: [] },
    },
    sourcePbipPath: '/proj/Rhino.pbip',
    isRefreshingData: false,
  } as any);
}

describe('refreshAllData com dados novos (xlsx editado fora do app) nunca entra em laço de sync', () => {
  beforeEach(() => {
    [loadRaw, apply, batch, syncModel].forEach(f => f.mockReset());
    inFlightSync = 0;
    maxConcurrentSync = 0;
    loadRaw.mockResolvedValue({ rawTable: 'raw__t', columns: [], rowCount: 1 });
    // Simula o Rust de verdade (rápido), mas cada tabela vem com MAIS
    // linhas que o snapshot anterior — o gatilho real do bug do Luis.
    apply.mockImplementation(async ({ query }: any) => {
      if (query.name === 'fAberturas') {
        return {
          tableName: 'fAberturas',
          columns: [{ name: 'Data', originalName: 'Data', dataType: 'date' }],
          rows: Array.from({ length: 8 }, (_, i) => ({ Data: `2026-0${i + 1}-01` })),
          totalRows: 8,
          truncated: false,
        };
      }
      return {
        tableName: 'fLançamentos',
        columns: [{ name: 'Data', originalName: 'Data', dataType: 'date' }],
        rows: Array.from({ length: 50 }, (_, i) => ({ Data: `2026-04-${(i % 28) + 1}` })),
        totalRows: 1415,
        truncated: true,
      };
    });
    batch.mockImplementation(async ({queries}:any)=>Promise.all(queries.map((query:any)=>apply({query}))));
    // Sync "real": demora um pouco (microtask) para dar chance de uma
    // SEGUNDA chamada concorrente aparecer se `skipSync` não existisse.
    syncModel.mockImplementation(async () => {
      inFlightSync++;
      maxConcurrentSync = Math.max(maxConcurrentSync, inFlightSync);
      await new Promise(r => setTimeout(r, 5));
      inFlightSync--;
      return 2;
    });
    setup();
  });

  it('faz UMA única chamada de sync (nunca uma por tabela) e nenhuma concorrente', async () => {
    const res = await useBiStore.getState().refreshAllData();

    expect(res.error).toBeUndefined();
    expect(useBiStore.getState().isRefreshingData).toBe(false);
    expect(syncModel).toHaveBeenCalledTimes(1);
    expect(maxConcurrentSync).toBe(1);

    // Dados novos de fato chegaram ao estado (não ficaram presos no raw).
    const fab = useBiStore.getState().tables.find(t => t.id === 't_fab')!;
    const fl = useBiStore.getState().tables.find(t => t.id === 't_fl')!;
    expect(fab.totalRows).toBe(8);
    expect(fl.totalRows).toBe(1415);
  });

  it('refreshTable (uma tabela só) também faz UMA única chamada de sync', async () => {
    const res = await useBiStore.getState().refreshTable('t_fab');
    expect(res.ok).toBe(true);
    expect(syncModel).toHaveBeenCalledTimes(1);
    expect(maxConcurrentSync).toBe(1);
  });
});
