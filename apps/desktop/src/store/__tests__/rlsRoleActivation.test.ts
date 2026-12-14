import { describe, it, expect, vi, beforeEach } from 'vitest';

// v0.12 Frente A2 (RLS): "visualizar como papel" tem que de fato chamar os
// comandos Rust (set_rls_roles/set_active_roles/set_simulated_user) --
// antes desta rodada, GovernanceView.tsx só atualizava o estado do store e
// o DaxEngine (TS), sem nenhum efeito no motor Rust do app desktop (ver
// docs/TS_ONLY_INVENTORY.md §2).
vi.mock('../../bridge/tauriBridge', async () => {
  const actual = await vi.importActual<any>('../../bridge/tauriBridge');
  return {
    ...actual,
    isTauriRuntime: vi.fn(() => true),
    setRlsRoles: vi.fn(async () => {}),
    setActiveRoles: vi.fn(async () => {}),
    setSimulatedUser: vi.fn(async () => {}),
    syncModelToRust: vi.fn(async () => 1),
  };
});

import { useBiStore } from '../useBiStore';
import { setRlsRoles, setActiveRoles, setSimulatedUser, syncModelToRust } from '../../bridge/tauriBridge';

describe('"visualizar como papel" (GovernanceView) liga ao motor Rust', () => {
  beforeEach(() => {
    vi.mocked(setRlsRoles).mockClear();
    vi.mocked(setActiveRoles).mockClear();
    vi.mocked(setSimulatedUser).mockClear();
    useBiStore.setState({
      activeRole: null,
      rlsRoles: [
        { id: 'role_a', name: 'Curitiba', rules: [{ tableId: 'd_Cliente', filterExpression: '[Cidade] = "Curitiba"' }] },
        { id: 'role_b', name: 'Londrina', rules: [{ tableId: 'd_Cliente', filterExpression: '[Cidade] = "Londrina"' }] },
      ],
    } as any);
  });

  it('setActiveRole(roleId) envia as definições de papel e o papel ativo ao Rust', async () => {
    useBiStore.getState().setActiveRole('role_a');

    await vi.waitFor(() => expect(setActiveRoles).toHaveBeenCalled());

    expect(useBiStore.getState().activeRole).toBe('role_a');
    const rolesSent = vi.mocked(setRlsRoles).mock.calls.at(-1)![0];
    expect(rolesSent).toEqual([
      { name: 'Curitiba', tablePermissions: [{ table: 'd_Cliente', filterExpression: '[Cidade] = "Curitiba"' }] },
      { name: 'Londrina', tablePermissions: [{ table: 'd_Cliente', filterExpression: '[Cidade] = "Londrina"' }] },
    ]);
    expect(setActiveRoles).toHaveBeenCalledWith(['role_a']);
  });

  it('setActiveRole(null) ("Admin Geral") limpa o papel ativo no Rust', async () => {
    useBiStore.getState().setActiveRole('role_a');
    await vi.waitFor(() => expect(setActiveRoles).toHaveBeenCalledWith(['role_a']));

    useBiStore.getState().setActiveRole(null);
    await vi.waitFor(() => expect(setActiveRoles).toHaveBeenCalledWith([]));

    expect(useBiStore.getState().activeRole).toBeNull();
  });

  it('setActiveUser envia USERPRINCIPALNAME() simulado ao Rust', async () => {
    useBiStore.getState().setActiveUser({
      username: 'ana',
      userPrincipalName: 'ana@contoso.com',
      userObjectId: 'obj-1',
      userCulture: 'pt-BR',
      customData: '',
    });

    await vi.waitFor(() => expect(setSimulatedUser).toHaveBeenCalledWith('ana@contoso.com'));
  });

  // v0.12 Rodada 2 Frente D2: criar/editar/excluir papel RLS pela UI
  // (GovernanceView.tsx) tem que re-sincronizar com o Rust mesmo sem
  // nenhum papel "ativo" sendo simulado no momento -- antes só
  // setActiveRole() reenviava as definições.
  it('addRlsRole envia o novo papel ao Rust mesmo sem papel ativo', async () => {
    useBiStore.getState().addRlsRole({
      id: 'role_c',
      name: 'Belém',
      rules: [{ tableId: 'd_Cliente', filterExpression: '[Cidade] = "Belém"' }],
    });

    await vi.waitFor(() => expect(setRlsRoles).toHaveBeenCalled());
    const rolesSent = vi.mocked(setRlsRoles).mock.calls.at(-1)![0];
    expect(rolesSent).toContainEqual({ name: 'Belém', tablePermissions: [{ table: 'd_Cliente', filterExpression: '[Cidade] = "Belém"' }] });
    expect(useBiStore.getState().rlsRoles.some(r => r.id === 'role_c')).toBe(true);
  });

  it('updateRlsRole edita a regra e re-sincroniza com o Rust', async () => {
    useBiStore.getState().updateRlsRole('role_a', {
      rules: [{ tableId: 'd_Cliente', filterExpression: '[Cidade] = "Curitiba Nova"' }],
    });

    await vi.waitFor(() => expect(setRlsRoles).toHaveBeenCalled());
    const rolesSent = vi.mocked(setRlsRoles).mock.calls.at(-1)![0];
    expect(rolesSent).toContainEqual({ name: 'Curitiba', tablePermissions: [{ table: 'd_Cliente', filterExpression: '[Cidade] = "Curitiba Nova"' }] });
  });

  it('deleteRlsRole remove o papel, limpa o papel ativo se era ele, e re-sincroniza', async () => {
    useBiStore.getState().setActiveRole('role_a');
    await vi.waitFor(() => expect(setActiveRoles).toHaveBeenCalledWith(['role_a']));

    useBiStore.getState().deleteRlsRole('role_a');
    await vi.waitFor(() => expect(setActiveRoles).toHaveBeenCalledWith([]));

    expect(useBiStore.getState().rlsRoles.some(r => r.id === 'role_a')).toBe(false);
    expect(useBiStore.getState().activeRole).toBeNull();
  });

  // v0.12 Rodada 2 Frente D2: o editor manual de Calculation Groups
  // (GovernanceView.tsx) grava cada grupo como uma tabela sintética
  // (`Table.calculationGroup`, mesmo formato do TMDL) e chama
  // pushModelToRustAsync -- antes só existia `set({ calculationGroups })`,
  // sem nenhum efeito no motor Rust (docs/TS_ONLY_INVENTORY.md).
  it('setCalculationGroups cria uma tabela sintética com calculationGroup e sincroniza com o Rust', async () => {
    vi.mocked(syncModelToRust).mockClear();
    useBiStore.setState({ tables: [], relationships: [], measures: [] } as any);

    useBiStore.getState().setCalculationGroups([
      {
        id: 'cg_1',
        name: 'Análise Temporal',
        precedence: 20,
        columnName: 'Cálculo Temporal',
        calculationItems: [
          { id: 'ci_atual', name: 'Atual', expression: 'SELECTEDMEASURE()', ordinal: 0 },
        ],
      },
    ]);

    expect(useBiStore.getState().calculationGroups).toHaveLength(1);
    const cgTable = useBiStore.getState().tables.find(t => t.id === 'cg_cg_1');
    expect(cgTable).toBeDefined();
    expect(cgTable!.calculationGroup).toEqual({
      precedence: 20,
      items: [{ name: 'Atual', expression: 'SELECTEDMEASURE()', ordinal: 0, formatStringExpression: undefined }],
    });

    await vi.waitFor(() => expect(syncModelToRust).toHaveBeenCalled());
    const payload = vi.mocked(syncModelToRust).mock.calls.at(-1)![0];
    const sentCgTable = payload.tables.find((t: any) => t.name === 'Análise Temporal');
    expect(sentCgTable?.calculationGroup).toEqual({
      precedence: 20,
      items: [{ name: 'Atual', expression: 'SELECTEDMEASURE()', ordinal: 0, formatStringExpression: undefined }],
    });
  });
});
