function escapeRegExp(str: string): string {
  return str.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function formatDaxTableToken(tableName: string): string {
  return /^[A-Za-z_][A-Za-z0-9_]*$/.test(tableName)
    ? tableName
    : `'${tableName.replace(/'/g, "''")}'`;
}

/** Reescreve referências a uma tabela num DAX (`'Nome Antigo'[Col]`, `ALL(Antigo)` etc.)
 *  depois de renomeá-la — usado por `renameTable` (modelSlice). */
export function rewriteTableRefsInDax(formula: string, oldNames: string[], newName: string): string {
  if (!formula) return formula;
  let updated = formula;
  const formattedNew = formatDaxTableToken(newName);
  for (const oldName of oldNames) {
    if (!oldName || oldName === newName) continue;
    const esc = escapeRegExp(oldName);
    // Quoted table reference followed by column bracket: 'Old Name'[Col]
    updated = updated.replace(new RegExp(`'${esc}'\\[`, 'gi'), `${formattedNew}[`);
    // Unquoted table reference followed by column bracket: OldName[Col]
    updated = updated.replace(new RegExp(`(^|[^A-Za-z0-9_'])${esc}\\[`, 'gi'), `$1${formattedNew}[`);
    // Table function argument like ALL('Old Name') or ALL(OldName)
    updated = updated.replace(
      new RegExp(`(\\b(?:ALL|ALLSELECTED|ALLEXCEPT|VALUES|DISTINCT)\\s*\\(\\s*)(?:'${esc}'|${esc})(\\s*[\\),])`, 'gi'),
      `$1${formattedNew}$2`
    );
  }
  return updated;
}
