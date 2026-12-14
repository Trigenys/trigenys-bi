/** Nenhuma chamada ao backend pode deixar "Atualizando..." preso para sempre. */
export const REFRESH_STEP_TIMEOUT_MS = 120_000;

/** v0.12.1 (rede de segurança extra): mesmo que cada passo individual de
 * `refreshAllData` já tenha seu próprio `withTimeout`, uma fonte com
 * muitas tabelas poderia encadear vários desses timeouts e deixar o botão
 * "Atualizar" preso por tempo demais, lido pelo usuário como "infinito".
 * Isto é um teto GLOBAL sobre a operação inteira — nunca o único
 * mecanismo (os timeouts por passo continuam sendo o que dá a mensagem de
 * erro específica), só a garantia de que `isRefreshingData` sempre volta a
 * `false` num tempo previsível, aconteça o que acontecer dentro.
 *
 * v0.12.1 rodada 2 (bugfix do laço no "Atualizar" com dados novos): o
 * travamento real reportado pelo Luis era `pushModelToRustAsync`
 * disparado sem `await` por tabela (em `updateTable`/`replaceTableData`)
 * ficando em voo CONCORRENTE com o sync final, explícito, de
 * `refreshAllData` — N chamadas disputando o mesmo DuckDB/modelo Rust ao
 * mesmo tempo. Com isso corrigido (ver `opts.skipSync`), 10 minutos era
 * uma rede de segurança generosa demais: ~2 min (`REFRESH_STEP_TIMEOUT_MS`
 * + uma margem, para o timeout do ÚLTIMO passo individual sempre disparar
 * primeiro e nomear a etapa travada — ver `currentStep` em
 * `refreshAllData`) já avisa rápido, em vez de deixar o spinner por quase
 * 10 min.
 */
export const REFRESH_ALL_CEILING_MS = REFRESH_STEP_TIMEOUT_MS + 10_000;

export function withTimeout<T>(p: Promise<T>, label: string, ms = REFRESH_STEP_TIMEOUT_MS): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new Error(`${label}: sem resposta em ${Math.round(ms / 1000)}s`)), ms);
  });
  return Promise.race([p, timeout]).finally(() => clearTimeout(timer)) as Promise<T>;
}
