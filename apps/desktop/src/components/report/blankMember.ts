/**
 * v0.12 Frente "blank member UI" (Rodada 2: protocolo tipado): um único
 * lugar para reconhecer e traduzir o membro em branco da dimensão (linhas
 * órfãs do fato, FK sem correspondência — ver `docs/V012.md`) em todos os
 * visuais não-matriz (gráfico, legenda, segmentador, cartão, tabela).
 *
 * v0.12 blank-protocol: o Rust agora devolve, ao lado de cada rótulo, a
 * CHAVE tipada da categoria/legenda (`categoryKeys`/`legendKeys` em
 * `NativeVisualQueryResult`, `query_planner.rs::collect_sorted_entries`):
 * `null` para o membro em branco, o próprio valor para qualquer categoria
 * real — mesmo quando essa categoria real é literalmente a string
 * "Sem dados" (o sentinela do motor). A detecção por TEXTO (a versão
 * anterior deste módulo, antes do protocolo tipado) ficava ambígua nesse
 * caso: uma categoria real "Sem dados" era tratada como o membro em
 * branco. As funções abaixo que recebem `key` são a forma correta e devem
 * ser preferidas sempre que uma chave estiver disponível; elas NUNCA
 * tratam uma chave ausente (`undefined` — resposta antiga, caminho sem
 * chave) como em branco.
 */

/** Sentinela interno do motor Rust para o RÓTULO do bucket do membro em
 * branco nos caminhos SEM matriz (`query_planner.rs`, `collect_sorted_entries`
 * e `matrix_columns::BLANK_BUCKET_LABEL`, mantidos iguais de propósito).
 * Usado apenas como rótulo de exibição quando não há chave disponível, ou
 * pela API legada por texto abaixo — nunca mais como sinal de detecção
 * quando a chave existe. */
export const BACKEND_BLANK_BUCKET_LABEL = 'Sem dados';

/** Sentinela TS (`lib/drill.ts::BLANK_LABEL`), gerado no front-end para o
 * caminho de níveis/drill (`concatLevelLabels`/`levelValueLabel`) quando a
 * chave do nível é `null`/`undefined`/`''`. Esse caminho já decide por
 * `key === null` na própria origem (`levelValueLabel`); mantido aqui só
 * para a API legada por texto reconhecer o rótulo já traduzido por ele. */
const TS_DRILL_BLANK_LABEL = '(Em branco)';

/** Placeholder interno (nunca visível, nunca colide com dado real nem com o
 * sentinela acima) para "este visual não tem NENHUM dado" — nunca deve ser
 * tratado como o membro em branco (que TEM valor, só não tem categoria). */
export const NO_DATA_PLACEHOLDER = '\u0000__vetrobi_no_data_placeholder__';

// ---------------------------------------------------------------------------
// API por CHAVE (preferida): usa `categoryKeys`/`legendKeys` do Rust, ou o
// `key` de nível/drill (`engineQuery.ts`, `lib/drill.ts`), que já é
// `null`/valor tipado. Nunca adivinha a partir do texto do rótulo.
// ---------------------------------------------------------------------------

/** `true` apenas quando `key` é o sentinela BLANK real (`null`). Uma chave
 * ausente (`undefined`) NÃO é em branco — é "sem informação", tratada como
 * valor normal (nunca forçada a BLANK por adivinhação). */
export function isBlankKey(key: unknown): boolean {
  return key === null;
}

/** Rótulo para EXIBIÇÃO (eixo, legenda, tooltip, segmentador, tabela,
 * cartão) dado o rótulo bruto do Rust e sua chave tipada: troca pela
 * tradução ativa só quando `key === null`; qualquer outro valor (inclusive
 * uma string real "Sem dados" cuja chave é ela mesma) passa direto. */
export function labelForKey(label: string, key: unknown, blankText: string): string {
  return isBlankKey(key) ? blankText : label;
}

/** Valor a mandar para `setCrossFilter`/`Filter.value`/`values` nativos
 * quando o usuário clica/seleciona uma categoria ou legenda identificada
 * por `(label, key)`: o membro em branco vira `null` (o sentinela que o
 * Rust entende, `ValueKey::Blank`); qualquer outra chave devolve o RÓTULO
 * (o valor real), nunca a chave bruta (que pode ser numérica/boolean e os
 * filtros desta camada são por rótulo de categoria). */
export function filterValueForKey(label: string, key: unknown): unknown {
  return isBlankKey(key) ? null : label;
}

/** Token interno, garantidamente único (contém NUL — impossível num valor
 * real vindo de JSON/TMDL), usado como identidade de SELEÇÃO (`value` de
 * `<option>`/checkbox, chave de `Set`/`Map`) para o membro em branco no
 * segmentador (`SlicerBody`). Nunca o rótulo "Sem dados": uma categoria
 * REAL com esse texto usa o próprio rótulo como token (seguro — o Rust já
 * garante um rótulo por valor distinto, ver `collect_sorted_entries`), e
 * só o membro em branco (`key === null`) usa este token, nunca os dois. */
export const BLANK_MEMBER_TOKEN = '\u0000__vetrobi_blank_member__';

/** Token de seleção para uma categoria `(label, key)` — ver `BLANK_MEMBER_TOKEN`. */
export function tokenForCategory(label: string, key: unknown): string {
  return isBlankKey(key) ? BLANK_MEMBER_TOKEN : label;
}

/** Rótulo de EXIBIÇÃO para um token de seleção (`tokenForCategory`). */
export function labelForToken(token: string, blankText: string): string {
  return token === BLANK_MEMBER_TOKEN ? blankText : token;
}

/** Valor de filtro para um token de seleção (`tokenForCategory`) — `null`
 * para o membro em branco, o próprio token (== o rótulo real) senão. */
export function filterValueForToken(token: string): unknown {
  return token === BLANK_MEMBER_TOKEN ? null : token;
}

// ---------------------------------------------------------------------------
// API legada por TEXTO — mantida só para o único caminho sem chave alguma
// (o nome de legenda de 1 nível do pivô de matriz, antes do pivô de N
// níveis em `HierarchicalMatrix.tsx`, que documenta essa ressalva). NUNCA
// usar num caminho que já tem `categoryKeys`/`legendKeys`/`key` — ali a API
// por chave acima é a única correta.
// ---------------------------------------------------------------------------

/** `true` quando `label` é um dos sentinelas (Rust ou TS/drill) para o
 * membro em branco. Sinal FRACO (texto): ambíguo contra uma categoria real
 * com esse mesmo texto — só usar onde nenhuma chave tipada está
 * disponível. */
export function isBlankMemberLabel(label: unknown): boolean {
  return label === BACKEND_BLANK_BUCKET_LABEL || label === TS_DRILL_BLANK_LABEL;
}

/** Mesma troca de `labelForKey`, mas decidindo pelo TEXTO (ver ressalva
 * acima) — usar só quando não há chave. */
export function displayCategoryLabel(label: string, blankText: string): string {
  return isBlankMemberLabel(label) ? blankText : label;
}

/** Mesma troca de `filterValueForKey`, decidindo pelo TEXTO — usar só
 * quando não há chave. */
export function filterValueForCategoryLabel(label: unknown): unknown {
  return isBlankMemberLabel(label) ? null : label;
}

/** Troca cada ocorrência de um sentinela de membro em branco — o token
 * novo (`tokenForCategory`, segmentador com chave) ou o sentinela legado
 * por texto (caminho sem chave) — por `null` numa lista de valores de
 * filtro nativo (`values` do segmentador/`in`). */
export function normalizeNativeFilterValues(values: unknown[]): unknown[] {
  return values.map(v => (v === BLANK_MEMBER_TOKEN || isBlankMemberLabel(v) ? null : v));
}
