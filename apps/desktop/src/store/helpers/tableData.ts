import { Column } from '../../types/bi';
import { NativeImportedTable } from '../../bridge/tauriBridge';

export function mergeRefreshedColumns(
  incomingColumns: Column[],
  existingColumns: Column[],
  tableId: string
): Column[] {
  const existingMap = new Map(existingColumns.map(c => [c.name.toLowerCase(), c]));
  const merged = incomingColumns.map((col, idx) => {
    const prev = existingMap.get(col.name.toLowerCase());
    if (!prev) {
      return {
        ...col,
        id: col.id || `${tableId}_col_${idx}`,
      };
    }
    return {
      ...col,
      id: prev.id,
      format: col.format || prev.format,
      sortByColumn: col.sortByColumn || prev.sortByColumn,
      isHidden: prev.isHidden,
      description: prev.description,
      dataCategory: prev.dataCategory,
      dataType: prev.dataType !== 'text' || col.dataType === 'text' ? (col.dataType || prev.dataType) : col.dataType,
    };
  });
  // Keep calculated columns defined on the table if any
  for (const prev of existingColumns) {
    if (prev.isCalculated && !merged.some(m => m.name.toLowerCase() === prev.name.toLowerCase())) {
      merged.push(prev);
    }
  }
  return merged;
}

export function nativePayloadToColumns(payload: NativeImportedTable, tableId: string): Column[] {
  return payload.columns.map((c, idx) => ({
    id: `${tableId}_col_${idx}_${c.name}`,
    name: c.name,
    originalName: c.originalName,
    dataType: c.dataType || 'text',
  }));
}

export function inferColumnsFromJsonRows(rows: Record<string, any>[], tableId: string): Column[] {
  if (!rows || rows.length === 0) return [];
  const keys = Array.from(new Set(rows.slice(0, 50).flatMap(r => Object.keys(r || {}))));
  return keys.map((key, idx) => {
    const sample = rows.find(r => r[key] !== null && r[key] !== undefined && r[key] !== '')?.[key];
    let dataType: Column['dataType'] = 'text';
    if (typeof sample === 'number') dataType = 'number';
    else if (typeof sample === 'boolean') dataType = 'boolean';
    else if (typeof sample === 'string' && /^\d{4}-\d{2}-\d{2}/.test(sample)) dataType = 'date';
    return {
      id: `${tableId}_col_${idx}_${key}`,
      name: key,
      originalName: key,
      dataType,
    };
  });
}
