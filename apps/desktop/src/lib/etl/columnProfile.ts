// v0.12 Rodada 2 Frente D2: extraído de `engine/etlEngine.ts` (EtlEngine.
// computeColumnProfiles) para `src/lib`, puro e sem dependência de
// `src/engine/*` — DataView.tsx (território D2) não pode mais importar de
// `src/engine`. Comportamento copiado sem alterações.
import { Table } from '../../types/bi';
import { parseNumber, parseDate } from '../valueParser';

export interface ColumnProfile {
  columnName: string;
  totalCount: number;
  distinctCount: number;
  nullCount: number;
  validPercent: number;
  nullPercent: number;
  sampleDistribution: { value: string; count: number }[];
  minValue?: any;
  maxValue?: any;
  errorCount?: number;
}

/**
 * Generates column profile metrics: quality, distinct count, nulls, distribution
 */
export function computeColumnProfiles(table: Table): ColumnProfile[] {
  const totalCount = table.rows.length;

  return table.columns.map(col => {
    const counts: Record<string, number> = {};
    let nullCount = 0;
    let errorCount = 0;
    let minVal: any = undefined;
    let maxVal: any = undefined;

    const lowerType = (col.dataType || 'text').toLowerCase();

    table.rows.forEach(r => {
      const val = r[col.name];
      if (val === null || val === undefined || val === '') {
        nullCount++;
      } else {
        // Check for conversion errors against column type
        if (lowerType === 'number' || lowerType === 'currency' || lowerType === 'percentage') {
          if (parseNumber(val).value === null) {
            errorCount++;
          }
        } else if (lowerType === 'date') {
          if (!parseDate(val).iso) {
            errorCount++;
          }
        }

        const key = String(val);
        counts[key] = (counts[key] || 0) + 1;

        if (minVal === undefined || val < minVal) minVal = val;
        if (maxVal === undefined || val > maxVal) maxVal = val;
      }
    });

    const distinctCount = Object.keys(counts).length;
    const validCount = totalCount - nullCount;
    const validPercent = totalCount > 0 ? Number(((validCount / totalCount) * 100).toFixed(1)) : 100;
    const nullPercent = totalCount > 0 ? Number(((nullCount / totalCount) * 100).toFixed(1)) : 0;

    const sampleDistribution = Object.entries(counts)
      .sort((a, b) => b[1] - a[1])
      .slice(0, 5)
      .map(([value, count]) => ({ value, count }));

    return {
      columnName: col.name,
      totalCount,
      distinctCount,
      nullCount,
      errorCount: errorCount > 0 ? errorCount : undefined,
      validPercent,
      nullPercent,
      sampleDistribution,
      minValue: minVal,
      maxValue: maxVal,
    };
  });
}
