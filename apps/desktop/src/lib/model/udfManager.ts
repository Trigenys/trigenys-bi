import { UserDefinedFunction } from '../../types/bi';
import { DaxError } from '../errors';

/**
 * Manages User Defined Function (UDF) METADATA (create/import/export/list)
 * on the frontend, and the shape sent to the Rust engine on sync.
 *
 * v0.13 Frente B: the Rust DAX engine now parses and evaluates UDFs
 * (`src-tauri/src/dax/udf.rs`), following the official DAX UDF grammar —
 * Microsoft Learn, "Use DAX user-defined functions"
 * (learn.microsoft.com/dax/best-practices/dax-user-defined-functions) and
 * "FUNCTION keyword (DAX)" (learn.microsoft.com/dax/function-statement-dax).
 * This manager stays a thin metadata store (no TS evaluator — the single
 * source of truth for "is this UDF valid" is the Rust parser, reached via
 * the `validate_udf_definition` Tauri command and the regular model sync).
 * `UserDefinedFunction.parameters` entries now accept the full DAX UDF
 * parameter grammar (`"x: SCALAR VAL"`, `"t: TABLE"`, defaults, etc.), not
 * just bare names — see `UdfLibraryModal.tsx`.
 */
export class UdfManager {
  private static globalUdfs: Map<string, UserDefinedFunction> = new Map();

  public static setFunctions(functions: UserDefinedFunction[]): void {
    this.globalUdfs.clear();
    for (const fn of functions) {
      this.globalUdfs.set(fn.name.toUpperCase().trim(), fn);
    }
  }

  public static getFunctions(): UserDefinedFunction[] {
    return Array.from(this.globalUdfs.values());
  }

  public static getFunction(name: string): UserDefinedFunction | undefined {
    return this.globalUdfs.get(name.toUpperCase().trim());
  }

  public static addOrUpdateFunction(fn: UserDefinedFunction): void {
    const key = fn.name.toUpperCase().trim();
    this.globalUdfs.set(key, fn);
  }

  public static removeFunction(name: string): boolean {
    const key = name.toUpperCase().trim();
    return this.globalUdfs.delete(key);
  }

  /**
   * Imports UDFs from a JSON string.
   */
  public static importFromJson(jsonString: string): { imported: number; functions: UserDefinedFunction[] } {
    try {
      const parsed: unknown = JSON.parse(jsonString);
      const isObjWithFunctions = (val: unknown): val is { functions: unknown[] } =>
        typeof val === 'object' && val !== null && 'functions' in val && Array.isArray((val as { functions: unknown[] }).functions);
      const list: unknown[] = Array.isArray(parsed) ? parsed : (isObjWithFunctions(parsed) ? parsed.functions : []);
      const valid: UserDefinedFunction[] = [];

      for (const item of list) {
        if (item && typeof item === 'object') {
          const rec = item as Record<string, unknown>;
          if (typeof rec.name === 'string' && typeof rec.body === 'string') {
            valid.push({
              id: typeof rec.id === 'string' ? rec.id : `udf_${Math.random().toString(36).substring(2, 9)}`,
              name: rec.name.trim(),
              parameters: Array.isArray(rec.parameters)
                ? rec.parameters.filter((p): p is string => typeof p === 'string')
                : [],
              body: rec.body,
              description: typeof rec.description === 'string' ? rec.description : '',
              category: typeof rec.category === 'string' ? rec.category : 'Geral',
              returnType: typeof rec.returnType === 'string' ? rec.returnType : 'Variant',
              updatedAt: new Date().toISOString(),
            });
          }
        }
      }

      for (const fn of valid) {
        this.addOrUpdateFunction(fn);
      }

      return { imported: valid.length, functions: this.getFunctions() };
    } catch (e: unknown) {
      const msg = e instanceof Error ? e.message : String(e);
      throw new DaxError('Execution', `Falha ao importar biblioteca de UDFs: ${msg}`);
    }
  }

  /**
   * Exports current UDFs to formatted JSON.
   */
  public static exportToJson(): string {
    return JSON.stringify(
      {
        version: '1.0',
        exportedAt: new Date().toISOString(),
        functions: this.getFunctions(),
      },
      null,
      2
    );
  }

  /**
   * v0.13 Frente B: shape sent as `DaxModelSyncPayload.functions` (Rust
   * `dax::DaxUdfInput`) — one `{ name, params, body }` per UDF, `params`
   * being the raw per-parameter texts joined back with `, ` (the exact
   * grammar `dax::udf::parse_param_list` expects).
   */
  public static toSyncPayload(functions: UserDefinedFunction[]): { name: string; params: string; body: string }[] {
    return functions.map(fn => ({
      name: fn.name,
      params: fn.parameters.join(', '),
      body: fn.body,
    }));
  }
}
