// Migração do bug #2 (docs/V012.md): o dedupe de colunas do front-end
// (`dedupeImportedSteps` em `services/etl/stepNaming.ts`, chamado de
// `ensureQuery`) comparava a coluna nova de cada etapa contra o esquema
// FINAL da tabela (`table.columns`, vindo do TMDL), não contra as colunas
// disponíveis NAQUELE passo. Como toda coluna adicionada por uma etapa já
// está, por definição, no esquema final, ela SEMPRE "colidia" e ganhava um
// sufixo ".1" mesmo sem nenhuma duplicata real no M (ex.: dCalendario ficou
// com "Semestre.1" e "Mês/Ano.1").
//
// Esse código foi removido (`ensureQuery` não dedupa mais no front-end — ver
// `useBiStore.ts`), mas projetos já salvos (IndexedDB) carregam os nomes
// errados. Esta migração desfaz o sufixo quando ele é um falso positivo.
//
// Critério seguro: um sufixo ".N" só é legítimo quando havia colisão real de
// NOME DE ETAPA na consulta (único sinal, no M original, de que o Power BI
// também teria sufixado algo — ver `dedupeImportedSteps`/`m_from.rs`,
// `name_collided`). Se nenhuma etapa da consulta tem nome duplicado, nenhum
// sufixo de coluna pode ser legítimo: desfazemos todos. Havendo colisão de
// nome de etapa, é impossível reconstruir com certeza qual sufixo é real sem
// reexecutar a consulta — na dúvida, não mexemos (regra do bug #2).
import { EtlQuery, EtlStep } from '../../types/etl';

const COLUMN_OWNER_OPS = ['duplicateColumn', 'mergeColumns', 'addCustomColumn', 'addConditionalColumn', 'addIndexColumn'] as const;

function introducedColumnOf(step: EtlStep): string | undefined {
  return (COLUMN_OWNER_OPS as readonly string[]).includes(step.op) ? (step as any).newColumn : undefined;
}

function withIntroducedColumn(step: EtlStep, name: string): EtlStep {
  return (COLUMN_OWNER_OPS as readonly string[]).includes(step.op) ? ({ ...step, newColumn: name } as EtlStep) : step;
}

/** Troca toda referência a `from` por `to` nos campos de nome de coluna conhecidos de uma etapa (best-effort). */
function renameColumnRefs(step: EtlStep, from: string, to: string): EtlStep {
  const s: any = { ...step };
  if (s.column === from) s.column = to;
  if (Array.isArray(s.columns)) {
    s.columns = s.columns.map((c: any) =>
      typeof c === 'string' ? (c === from ? to : c) : c && c.column === from ? { ...c, column: to } : c
    );
  }
  if (Array.isArray(s.by)) s.by = s.by.map((k: any) => (k?.column === from ? { ...k, column: to } : k));
  if (s.condition) s.condition = renameInCond(s.condition, from, to);
  if (Array.isArray(s.renames)) s.renames = s.renames.map(([o, n]: [string, string]) => (o === from ? [to, n] : [o, n]));
  if (Array.isArray(s.keep)) s.keep = s.keep.map((c: string) => (c === from ? to : c));
  if (s.attributeColumn === from) s.attributeColumn = to;
  if (s.valueColumn === from) s.valueColumn = to;
  if (Array.isArray(s.aggregations)) s.aggregations = s.aggregations.map((a: any) => (a?.column === from ? { ...a, column: to } : a));
  if (Array.isArray(s.keys)) s.keys = s.keys.map((c: string) => (c === from ? to : c));
  if (Array.isArray(s.leftKeys)) s.leftKeys = s.leftKeys.map((c: string) => (c === from ? to : c));
  if (Array.isArray(s.expand)) s.expand = s.expand.map((e: any) => (e?.column === from ? { ...e, column: to } : e));
  return s;
}

function renameInCond(cond: any, from: string, to: string): any {
  if (!cond || typeof cond !== 'object') return cond;
  if (cond.column === from) return { ...cond, column: to };
  if (Array.isArray(cond.and)) return { ...cond, and: cond.and.map((c: any) => renameInCond(c, from, to)) };
  if (Array.isArray(cond.or)) return { ...cond, or: cond.or.map((c: any) => renameInCond(c, from, to)) };
  if (cond.not) return { ...cond, not: renameInCond(cond.not, from, to) };
  return cond;
}

const DOT_SUFFIX = /^(.*)\.(\d+)$/;

/**
 * Desfaz sufixos ".1"/".2"... de colunas introduzidas por etapas, quando o
 * nome sem sufixo não aparece antes NAQUELE passo e a consulta não tem
 * colisão de nome de etapa (único caso em que o bug #2 pode ter agido).
 * No-op (retorna a mesma referência) quando nada muda.
 */
export function undoFalseColumnDedupeSuffix(query: EtlQuery): EtlQuery {
  if (!query || !Array.isArray(query.steps) || query.steps.length === 0) return query;

  // Etapas antigas ou de teste podem não ter `name`: a migração nunca pode
  // derrubar o carregamento ou a exportação do projeto por causa disso.
  const stepNames = query.steps.map(s => String(s?.name ?? '').toLowerCase());
  const hasStepNameCollision = new Set(stepNames).size !== stepNames.length;
  if (hasStepNameCollision) return query; // colisão real possível: não dá para saber com segurança, não mexe.

  let steps = query.steps;
  let changed = false;
  const introducedLower = new Set<string>();

  for (let i = 0; i < steps.length; i++) {
    const col = introducedColumnOf(steps[i]);
    if (col === undefined) continue;
    const m = DOT_SUFFIX.exec(col);
    if (!m) {
      introducedLower.add(col.toLowerCase());
      continue;
    }
    const base = m[1];
    if (introducedLower.has(base.toLowerCase())) {
      // Uma coluna com esse nome-base já foi introduzida antes: sufixo pode
      // ser legítimo (ou pelo menos não é claramente um falso positivo).
      introducedLower.add(col.toLowerCase());
      continue;
    }
    // Falso positivo: nada produziu `base` antes deste passo. Desfaz, e
    // acompanha qualquer referência a `col` em etapas seguintes.
    changed = true;
    const fixedStep = withIntroducedColumn(steps[i], base);
    steps = steps.map((s, j) => {
      if (j < i) return s;
      if (j === i) return fixedStep;
      return renameColumnRefs(s, col, base);
    });
    introducedLower.add(base.toLowerCase());
  }

  return changed ? { ...query, steps } : query;
}

/** Aplica `undoFalseColumnDedupeSuffix` a um mapa inteiro tableId -> EtlQuery. */
export function migrateDedupedColumnSuffixes(appliedSteps: Record<string, EtlQuery>): Record<string, EtlQuery> {
  if (!appliedSteps || typeof appliedSteps !== 'object') return appliedSteps;
  const out: Record<string, EtlQuery> = {};
  for (const [tableId, query] of Object.entries(appliedSteps)) {
    out[tableId] = query ? undoFalseColumnDedupeSuffix(query) : query;
  }
  return out;
}
