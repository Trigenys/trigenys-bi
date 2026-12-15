import { Table, Relationship, Measure } from '../types/bi';
import { isTauriRuntime, syncModelToRust } from '../bridge/tauriBridge';
import { UdfManager } from '../lib/model/udfManager';

/** v0.11 Rodada 2 Frente F (bugfix): fallback TMDL-style pattern derived
 * from `Measure.format` (the generic currency/number/percentage/integer
 * enum) when the measure has no real TMDL `formatString` (manually created
 * measures, samples). `formatValue` (src/engine/shared/formatter.ts)
 * understands the named "Currency"/"Percent" forms as well as numeric
 * patterns, so this stays consistent with how the rest of the app formats
 * these same measures.
 */
function measureFormatToTmdlPattern(format: Measure['format']): string {
  switch (format) {
    case 'currency':
      return 'Currency';
    case 'percentage':
      return 'Percent';
    case 'integer':
      return '#,##0';
    case 'number':
    default:
      return '#,##0.00';
  }
}

export async function pushModelToRustAsync(
  tables: Table[],
  relationships: Relationship[],
  measures: Measure[],
  onSynced?: () => void
) {
  if (!isTauriRuntime()) return;
  try {
    await syncModelToRust({
      tables: tables.map(t => ({
        name: t.name,
        columns: t.columns.map(c => c.name),
        // DuckDB-backed tables (duckdbTable set): Rust loads every row
        // straight from DuckDB and ignores `rows`. The preview rows still go
        // along as the fallback for when the DuckDB table does not exist
        // (DuckDB is in-memory: right after reopening a project). Sending []
        // there would leave the table EMPTY in the model.
        rows: t.rows || [],
        columnTypes: t.columns.map(c => c.dataType ?? null),
        sortByColumns: Object.fromEntries(t.columns.filter(c => c.sortByColumn).map(c => [c.name, c.sortByColumn!])),
        duckdbTable: t.duckdbTable,
        // v0.11 Rodada 2 Frente F (bugfix): the real sync path (this
        // function) never sent the TMDL `formatString` the .pbip importer
        // already stores on `Column.format` (PowerBiImportModal.tsx), so an
        // integer/year column always fell back to the DAX Query View's
        // generic grouped `formatNumber` ("2.026" instead of "2026"). Only
        // the Rust-only `open_pbip_project` test/dev path filled this in.
        columnFormatStrings: Object.fromEntries(
          t.columns.filter(c => c.format).map(c => [c.name, c.format as string])
        ),
        // v0.12 Frente A2: grupos de cálculo (ver `Table.calculationGroup`).
        calculationGroup: t.calculationGroup,
        isCalculated: t.isCalculated && !t.duckdbTable,
        expression: t.expression,
        calculatedColumns:Object.fromEntries(t.columns.filter(c=>c.isCalculated && c.expression).map(c=>[c.name,c.expression!])),
      })),
      relationships: relationships.map(r => ({
        fromTable: r.fromTable,
        fromColumn: r.fromColumn,
        toTable: r.toTable,
        toColumn: r.toColumn,
        cardinality: r.cardinality,
        crossFilterDirection: r.crossFilterDirection,
        securityFilterDirection:r.securityFilterDirection,
        isActive: r.isActive,
      })),
      measures: measures.map(m => ({
        name: m.name,
        tableName: m.tableName,
        formula: m.formula,
        // v0.11 Rodada 2 Frente F (bugfix): same gap as above, for
        // measures. A `DEFINE MEASURE` built on top of a real measure in
        // the DAX Query View (e.g. `Teste = [Faturamento] * 2`) can only
        // inherit `Faturamento`'s format if it actually reaches Rust.
        formatString: m.formatString || measureFormatToTmdlPattern(m.format),
      })),
      // v0.13 Frente B: UDF library, read from the global `UdfManager`
      // store (not a function parameter) so every one of this function's
      // ~30 call sites gets UDFs on sync without needing to be touched —
      // `UdfManager` is already the single global source of truth the UI
      // reads for autocomplete (`intellisense.ts`). A UDF add/edit/delete
      // in `UdfLibraryModal`/`modelSlice` also calls this function
      // directly (see `modelSlice.ts`) so a new UDF reaches Rust right away.
      functions: UdfManager.toSyncPayload(UdfManager.getFunctions()),
    });
    onSynced?.();
  } catch {
    // Ignore bridge errors when running outside Tauri
  }
}
