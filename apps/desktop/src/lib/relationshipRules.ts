/**
 * Regras de relacionamento do modelo semântico (bug #3 do v0.12-D):
 *
 * (a) Selo da tabela na Visão de Modelo: FATO só no lado N de algum
 *     relacionamento ativo (ou sem papel definido se não tiver nenhum
 *     relacionamento); DIMENSÃO no lado 1 (ou nome `d*`/calendário);
 *     MEDIDAS quando a tabela só hospeda medidas (sem colunas/linhas).
 * (b) O Power BI só permite UM relacionamento ATIVO por par de tabelas
 *     (não por par de colunas) — um segundo precisa nascer INATIVO.
 * (c) Cardinalidade sugerida automaticamente pela unicidade dos dados:
 *     a coluna sem duplicados é o lado "1".
 */
import { Relationship, Table } from '../types/bi';

/** Resolve "id ou nome" (os dados antigos gravam nomes, os novos gravam
 * ids) para o id real da tabela, para comparar relacionamentos de forma
 * consistente. */
export function resolveTableId(tables: Table[], ref: string): string | undefined {
  const t = tables.find(tb => tb.id === ref || tb.name === ref);
  return t?.id;
}

/** Par de tabelas (ids), sem ordem — dCalendario<->fAberturas é o mesmo
 * par nos dois sentidos. */
function unorderedPairKey(tables: Table[], fromTable: string, toTable: string): string {
  const a = resolveTableId(tables, fromTable) ?? fromTable;
  const b = resolveTableId(tables, toTable) ?? toTable;
  return [a, b].sort().join('::');
}

export function relationshipTablePairKey(tables: Table[], rel: Relationship): string {
  return unorderedPairKey(tables, rel.fromTable, rel.toTable);
}

/** Encontra um relacionamento ATIVO já existente entre o mesmo par de
 * tabelas do candidato (ignorando colunas — a regra do Power BI é por
 * par de TABELAS). Retorna `undefined` se não houver conflito. */
export function findActiveRelationshipConflict(
  relationships: Relationship[],
  tables: Table[],
  candidate: Pick<Relationship, 'id' | 'fromTable' | 'toTable'>
): Relationship | undefined {
  const key = unorderedPairKey(tables, candidate.fromTable, candidate.toTable);
  return relationships.find(
    r => r.id !== candidate.id && r.isActive && relationshipTablePairKey(tables, r) === key
  );
}

/** Dado um conjunto de relacionamentos recém carregado (ex.: projeto
 * salvo com estado inconsistente), devolve a lista corrigida: quando
 * dois ou mais relacionamentos ativos existirem no mesmo par de
 * tabelas, só o primeiro (ordem de array) permanece ativo — espelha o
 * que o motor Rust faz ao avaliar (`dax::mod.rs`). Também devolve os
 * ids que foram desativados, para a UI avisar o usuário. */
export function dedupeActiveRelationships(
  relationships: Relationship[],
  tables: Table[]
): { relationships: Relationship[]; deactivatedIds: string[] } {
  const seenPairs = new Set<string>();
  const deactivatedIds: string[] = [];
  const fixed = relationships.map(r => {
    if (!r.isActive) return r;
    const key = relationshipTablePairKey(tables, r);
    if (seenPairs.has(key)) {
      deactivatedIds.push(r.id);
      return { ...r, isActive: false };
    }
    seenPairs.add(key);
    return r;
  });
  return { relationships: fixed, deactivatedIds };
}

/** Ativa um relacionamento e desativa qualquer outro ativo no mesmo par
 * de tabelas (equivalente ao Power BI: só um ativo por par). */
export function activateRelationshipExclusive(
  relationships: Relationship[],
  tables: Table[],
  id: string
): Relationship[] {
  const target = relationships.find(r => r.id === id);
  if (!target) return relationships;
  const key = relationshipTablePairKey(tables, target);
  return relationships.map(r => {
    if (r.id === id) return { ...r, isActive: true };
    if (relationshipTablePairKey(tables, r) === key && r.isActive) return { ...r, isActive: false };
    return r;
  });
}

export type TableRoleBadge = 'FATO' | 'DIMENSÃO' | 'CALENDÁRIO' | 'MEDIDAS' | 'TABELA' | null;

/** Uma tabela "só de medidas": sem colunas reais (ou só a coluna técnica
 * oculta que alguns importadores deixam) e sem linhas — como a tabela
 * `Medidas` do Power BI, criada só para hospedar medidas soltas. */
function isMeasuresOnlyTable(table: Table): boolean {
  const visibleColumns = (table.columns || []).filter(c => !c.isHidden);
  return visibleColumns.length === 0 && (table.rows?.length ?? 0) === 0;
}

/** Selo da tabela na Visão de Modelo (bug #3a): nunca "FATO" por padrão.
 * - MEDIDAS: tabela só de medidas (sem colunas/linhas reais).
 * - CALENDÁRIO: marcada como tabela calendário.
 * - Sem relacionamento ativo nenhum: null (sem selo) — Power BI só rotula
 *   quando a tabela participa do modelo relacional.
 * - Com relacionamento: DIMENSÃO se aparecer no lado "1" de ao menos um,
 *   FATO se só aparecer no lado "N". Em caso de papel ambíguo (aparece
 *   nos dois lados em relacionamentos diferentes), o nome `d*` desempata
 *   para DIMENSÃO (Power BI também deixa o usuário nomear à vontade, mas
 *   a convenção `d*`/`f*` do próprio Luis é o sinal mais forte aqui).
 */
export function classifyTableRole(
  table: Table,
  relationships: Relationship[],
  tables: Table[]
): TableRoleBadge {
  if (isMeasuresOnlyTable(table)) return 'MEDIDAS';
  if (table.isCalendar) return 'CALENDÁRIO';

  const active = relationships.filter(r => r.isActive);
  let sawOneSide = false;
  let sawManySide = false;

  for (const r of active) {
    const fromId = resolveTableId(tables, r.fromTable) ?? r.fromTable;
    const toId = resolveTableId(tables, r.toTable) ?? r.toTable;
    const [fromCard, toCard] = r.cardinality.split(':'); // "N:1" => from=N, to=1
    if (fromId === table.id) {
      if (fromCard === '1') sawOneSide = true;
      if (fromCard === 'N') sawManySide = true;
    }
    if (toId === table.id) {
      if (toCard === '1') sawOneSide = true;
      if (toCard === 'N') sawManySide = true;
    }
  }

  if (!sawOneSide && !sawManySide) {
    // Não participa de nenhum relacionamento ativo: nome d*/f* ainda dá
    // uma pista, mas sem relação o Power BI não rotula — exceto que aqui
    // preferimos mostrar algo neutro em vez de nada, por usabilidade.
    return table.isDim || /^d[A-Z_]/.test(table.name) ? 'DIMENSÃO' : 'TABELA';
  }

  if (sawOneSide && !sawManySide) return 'DIMENSÃO';
  if (sawManySide && !sawOneSide) return 'FATO';

  // Papel ambíguo (aparece nos dois lados em relacionamentos distintos):
  // nome d*/isDim desempata para DIMENSÃO, senão FATO.
  return table.isDim || /^d[A-Z_]/.test(table.name) ? 'DIMENSÃO' : 'FATO';
}

/** Conta valores distintos não vazios de uma coluna numa amostra de
 * linhas (preview capado — ver `Table.rowsTruncated`). Serve só para
 * sugerir cardinalidade na criação do relacionamento, não para o motor. */
function uniqueness(rows: Record<string, any>[], columnName: string): { distinct: number; total: number; isUnique: boolean } {
  const values = new Set<any>();
  let total = 0;
  for (const row of rows) {
    const v = row[columnName];
    if (v === null || v === undefined || v === '') continue;
    total++;
    values.add(v);
  }
  return { distinct: values.size, total, isUnique: total > 0 && values.size === total };
}

export interface CardinalitySuggestion {
  cardinality: Relationship['cardinality'];
  fromIsUnique: boolean;
  toIsUnique: boolean;
  /** Human-readable reason to show the user next to the dropdown. */
  reason: string;
}

/** Sugere a cardinalidade olhando a unicidade dos valores nas duas
 * colunas candidatas (bug #3c) — no Power BI, quando se cria o
 * relacionamento, o lado com valores únicos vira o lado "1". */
export function suggestCardinality(
  fromTable: Table | undefined,
  fromColumn: string,
  toTable: Table | undefined,
  toColumn: string
): CardinalitySuggestion {
  const fromStats = uniqueness(fromTable?.rows || [], fromColumn);
  const toStats = uniqueness(toTable?.rows || [], toColumn);

  if (fromStats.total > 0 && toStats.total > 0) {
    if (fromStats.isUnique && !toStats.isUnique) {
      return {
        cardinality: '1:N',
        fromIsUnique: true,
        toIsUnique: false,
        reason: `${fromTable?.name}[${fromColumn}] tem valores únicos (lado "1"); ${toTable?.name}[${toColumn}] repete valores (lado "N").`,
      };
    }
    if (toStats.isUnique && !fromStats.isUnique) {
      return {
        cardinality: 'N:1',
        fromIsUnique: false,
        toIsUnique: true,
        reason: `${toTable?.name}[${toColumn}] tem valores únicos (lado "1"); ${fromTable?.name}[${fromColumn}] repete valores (lado "N").`,
      };
    }
    if (fromStats.isUnique && toStats.isUnique) {
      return {
        cardinality: '1:1',
        fromIsUnique: true,
        toIsUnique: true,
        reason: 'As duas colunas têm valores únicos: relacionamento um-para-um.',
      };
    }
    return {
      cardinality: 'N:N',
      fromIsUnique: false,
      toIsUnique: false,
      reason: 'Nenhuma das duas colunas tem valores únicos: relacionamento muitos-para-muitos.',
    };
  }

  // Sem dados de amostra suficientes para decidir: mantém o padrão N:1.
  return { cardinality: 'N:1', fromIsUnique: false, toIsUnique: false, reason: '' };
}

// ---------------------------------------------------------------------
// v0.13 Frente A: sugestão/validação a partir da unicidade do MOTOR
// (`columnUniqueness` em tauriBridge.ts -> comando Rust `column_uniqueness`,
// ver docs/V013.md item A "Unicidade vinda do motor"). Lógica pura, sem
// depender de `Table.rows` (preview capado do frontend) nem do Tauri —
// recebe os dois `ColumnUniquenessResult` já calculados e decide a mesma
// forma que `suggestCardinality`/`checkRelationshipCardinality` (acima),
// que seguem existindo como fallback quando o comando Rust não está
// disponível (fora do runtime Tauri, erro de rede/lock, etc).
// ---------------------------------------------------------------------

/** Formato mínimo aceito (compatível com `ColumnUniquenessResult` do
 * bridge, sem acoplar este módulo à importação do bridge). */
export interface UniquenessStats {
  total: number;
  distinct: number;
  isUnique: boolean;
}

/** Igual a `suggestCardinality`, mas a partir da unicidade do motor
 * (`columnUniqueness`) em vez do `Set` local sobre `table.rows`. */
export function suggestCardinalityFromStats(
  fromLabel: string,
  fromStats: UniquenessStats,
  toLabel: string,
  toStats: UniquenessStats
): CardinalitySuggestion {
  if (fromStats.total > 0 && toStats.total > 0) {
    if (fromStats.isUnique && !toStats.isUnique) {
      return {
        cardinality: '1:N',
        fromIsUnique: true,
        toIsUnique: false,
        reason: `${fromLabel} tem valores únicos (lado "1"); ${toLabel} repete valores (lado "N").`,
      };
    }
    if (toStats.isUnique && !fromStats.isUnique) {
      return {
        cardinality: 'N:1',
        fromIsUnique: false,
        toIsUnique: true,
        reason: `${toLabel} tem valores únicos (lado "1"); ${fromLabel} repete valores (lado "N").`,
      };
    }
    if (fromStats.isUnique && toStats.isUnique) {
      return {
        cardinality: '1:1',
        fromIsUnique: true,
        toIsUnique: true,
        reason: 'As duas colunas têm valores únicos: relacionamento um-para-um.',
      };
    }
    return {
      cardinality: 'N:N',
      fromIsUnique: false,
      toIsUnique: false,
      reason: 'Nenhuma das duas colunas tem valores únicos: relacionamento muitos-para-muitos.',
    };
  }
  return { cardinality: 'N:1', fromIsUnique: false, toIsUnique: false, reason: '' };
}

/** Igual a `checkRelationshipCardinality`, mas a partir da unicidade do
 * motor. `fromLabel`/`toLabel` já vêm formatados como `Tabela[Coluna]`
 * para a mensagem de erro. */
export function checkRelationshipCardinalityFromStats(
  fromLabel: string,
  fromStats: UniquenessStats,
  toLabel: string,
  toStats: UniquenessStats,
  cardinality: Relationship['cardinality']
): RelationshipValidity {
  if (fromStats.total === 0 || toStats.total === 0) {
    return { valid: true };
  }
  const suggestion = suggestCardinalityFromStats(fromLabel, fromStats, toLabel, toStats);

  const fail = (badLabel: string): RelationshipValidity => ({
    valid: false,
    message: `A cardinalidade selecionada não é válida: ${badLabel} tem valores repetidos.`,
    suggested: suggestion.cardinality,
  });

  if (cardinality === '1:N' && !fromStats.isUnique) return fail(fromLabel);
  if (cardinality === 'N:1' && !toStats.isUnique) return fail(toLabel);
  if (cardinality === '1:1') {
    if (!fromStats.isUnique) return fail(fromLabel);
    if (!toStats.isUnique) return fail(toLabel);
  }
  return { valid: true };
}

/** v0.12.1 (fix do bug novo do Luis): qual lado é "1"/dimensão e qual é
 * "N"/fato DE VERDADE, honrando a cardinalidade declarada — espelha
 * `DaxModel::compute_relationship_cardinality_sides` no Rust (`dax/mod.rs`),
 * que depois do fix v0.12.1 nunca mais inverte isso pela unicidade dos
 * dados. "1:N" -> `fromTable` é o lado 1; qualquer outra coisa ("N:1",
 * "1:1", "N:N") -> `toTable` é o lado 1. Nunca chame isto para decidir se
 * a cardinalidade está correta — é só "o que o motor vai fazer com o que
 * foi declarado"; para validar contra os dados, use
 * `checkRelationshipCardinality`. */
export function effectiveFilterSides(
  rel: Pick<Relationship, 'fromTable' | 'toTable' | 'cardinality'>
): { oneTable: string; manyTable: string; fromIsOne: boolean } {
  const fromIsOne = rel.cardinality === '1:N';
  return fromIsOne
    ? { oneTable: rel.fromTable, manyTable: rel.toTable, fromIsOne: true }
    : { oneTable: rel.toTable, manyTable: rel.fromTable, fromIsOne: false };
}

/** Texto curto pro card do relacionamento na Visão de Modelo mostrando o
 * sentido REAL do filtro (não a seta de origem/destino da criação, que não
 * diz nada sobre qual lado filtra o quê): "filtra: A → B" sempre no sentido
 * dimensão -> fato, mais "e B → A" quando também propaga ao contrário
 * (direção "Ambas", ou cardinalidade "1:1" — que no motor é SEMPRE nos dois
 * sentidos, ver `dax/mod.rs`). */
export function describeFilterDirection(
  rel: Pick<Relationship, 'fromTable' | 'toTable' | 'cardinality' | 'crossFilterDirection'>
): string {
  const { oneTable, manyTable } = effectiveFilterSides(rel);
  const bothWays = rel.crossFilterDirection === 'both' || rel.cardinality === '1:1';
  return bothWays ? `filtra: ${oneTable} ↔ ${manyTable}` : `filtra: ${oneTable} → ${manyTable}`;
}

/** v0.13 Frente A: dica da lista de relacionamentos quando uma tabela
 * marcada como calendário acaba no lado "N" (quem é filtrado, não quem
 * filtra) — ex.: "dCalendario não filtra fAberturas" no caso Rhino do
 * contrato (`fAberturas[Mês/Ano]` único, `dCalendario[Mês/Ano]` repetido,
 * então a cardinalidade sugerida é 1:N com fAberturas no lado "1"). Não é
 * um erro (a cardinalidade pode estar certa para os dados), só um aviso:
 * normalmente é o calendário que filtra o fato, não o contrário. */
export function calendarFilterWarning(
  rel: Pick<Relationship, 'fromTable' | 'toTable' | 'cardinality'>,
  tables: Table[]
): string | undefined {
  const { oneTable, manyTable } = effectiveFilterSides(rel);
  const manyTableObj = tables.find(t => t.id === manyTable || t.name === manyTable);
  if (!manyTableObj?.isCalendar) return undefined;
  const oneTableObj = tables.find(t => t.id === oneTable || t.name === oneTable);
  return `${manyTableObj.name} não filtra ${oneTableObj?.name ?? oneTable}`;
}

/** v0.13 Frente A: aviso de cardinalidade inválida para a lista de
 * relacionamentos (mesma checagem usada no diálogo, `checkRelationshipCardinality`),
 * resolvendo `fromTable`/`toTable` pelo id ou nome. `undefined` quando não
 * há tabela suficiente para avaliar (nunca bloqueia nada aqui — é um
 * aviso de leitura, a aplicação já está salva). */
export function relationshipValidityWarning(
  rel: Pick<Relationship, 'fromTable' | 'fromColumn' | 'toTable' | 'toColumn' | 'cardinality'>,
  tables: Table[]
): string | undefined {
  const fromTbl = tables.find(t => t.id === rel.fromTable || t.name === rel.fromTable);
  const toTbl = tables.find(t => t.id === rel.toTable || t.name === rel.toTable);
  const result = checkRelationshipCardinality(fromTbl, rel.fromColumn, toTbl, rel.toColumn, rel.cardinality);
  return result.valid ? undefined : result.message;
}

export interface RelationshipValidity {
  valid: boolean;
  /** Mensagem pronta para mostrar ao usuário (recusa no modal, ou aviso
   * no card do relacionamento quando já estava salvo assim). */
  message?: string;
  /** Cardinalidade que os dados realmente sugerem (ver `suggestCardinality`). */
  suggested?: Relationship['cardinality'];
}

/** v0.12.1: valida a cardinalidade ESCOLHIDA contra a unicidade real dos
 * dados — como o Power BI faz ao criar/editar um relacionamento. Nunca
 * inverte nada por conta própria (isso é o bug que está sendo corrigido):
 * só diz se a declaração é consistente com os dados, e se não for, qual
 * coluna tem valores repetidos e qual cardinalidade os dados sugerem. Sem
 * amostra suficiente (tabela vazia) para decidir, retorna válido — o motor
 * trata esse caso exatamente como hoje (honra a declaração, sem checagem). */
export function checkRelationshipCardinality(
  fromTable: Table | undefined,
  fromColumn: string,
  toTable: Table | undefined,
  toColumn: string,
  cardinality: Relationship['cardinality']
): RelationshipValidity {
  const fromStats = uniqueness(fromTable?.rows || [], fromColumn);
  const toStats = uniqueness(toTable?.rows || [], toColumn);
  if (fromStats.total === 0 || toStats.total === 0) {
    return { valid: true };
  }
  const suggestion = suggestCardinality(fromTable, fromColumn, toTable, toColumn);

  const fail = (badTable: Table | undefined, badColumn: string): RelationshipValidity => ({
    valid: false,
    message: `A cardinalidade selecionada não é válida: ${badTable?.name}[${badColumn}] tem valores repetidos.`,
    suggested: suggestion.cardinality,
  });

  if (cardinality === '1:N' && !fromStats.isUnique) {
    return fail(fromTable, fromColumn);
  }
  if (cardinality === 'N:1' && !toStats.isUnique) {
    return fail(toTable, toColumn);
  }
  if (cardinality === '1:1') {
    if (!fromStats.isUnique) return fail(fromTable, fromColumn);
    if (!toStats.isUnique) return fail(toTable, toColumn);
  }
  // "N:N" nunca exige unicidade de nenhum lado.
  return { valid: true };
}
