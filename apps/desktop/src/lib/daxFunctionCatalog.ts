/**
 * v0.12 Rodada 2, Frente D1: static DAX function catalog for the UI
 * (autocomplete, signature help, function catalog drawer). Generated ONCE
 * from `src/engine/expr/registry.ts`'s `FUNCTION_REGISTRY` (see
 * `daxFunctionCatalog.generated.json`, 477 functions) so the UI no longer
 * imports `src/engine/**`. It carries only documentation fields (name,
 * category, syntax, description, example, aliases) -- no `evaluate`
 * function and no runtime state, because real validation/evaluation now
 * goes through the Rust engine (`dax_validate` / `dax_query_execute`, see
 * `src/bridge/nativeDax.ts`). To refresh this file after the registry
 * changes (new DAX function, updated wording), regenerate the JSON the
 * same way (see git history for the one-off vitest generator) and re-run
 * this module's consumers' tests.
 */
import catalogJson from './daxFunctionCatalog.generated.json';

export interface StaticDaxFunction {
  name: string;
  aliases?: string[];
  category: string;
  syntax: string;
  description: string;
  example: string;
}

export const DAX_FUNCTION_CATALOG: Record<string, StaticDaxFunction> = catalogJson as Record<
  string,
  StaticDaxFunction
>;

/** Equivalent of the old `POWER_BI_FUNCTIONS` (one entry per function, deduped). */
export const DAX_FUNCTIONS_LIST: StaticDaxFunction[] = Object.values(DAX_FUNCTION_CATALOG);

const ALIAS_MAP = new Map<string, StaticDaxFunction>();
for (const fn of DAX_FUNCTIONS_LIST) {
  ALIAS_MAP.set(fn.name.toLowerCase(), fn);
  for (const alias of fn.aliases || []) {
    ALIAS_MAP.set(alias.toLowerCase(), fn);
  }
}

export function lookupDaxFunction(name: string): StaticDaxFunction | undefined {
  return ALIAS_MAP.get(name.trim().toLowerCase());
}

export function getAllDaxFunctionNames(): string[] {
  return Array.from(new Set(DAX_FUNCTIONS_LIST.map(fn => fn.name.toUpperCase())));
}
