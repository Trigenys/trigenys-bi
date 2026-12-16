import React, { useEffect, useMemo, useState } from 'react';
import { ChevronLeft, ChevronRight, RefreshCw, Search, Download } from 'lucide-react';
import { exportNativeTable } from '../../bridge/tauriBridge';
import type { TypedSqlResult, NativeTableExportFormat } from '../../bridge/tauriBridge';

const LIMIT = 5000;
const PAGE_SIZE = 50;
type Load = (tableName: string, limit: number) => Promise<TypedSqlResult>;

export function TypedSqlGrid({ result, totalRows, maxRows=LIMIT }: { result: TypedSqlResult; totalRows?: number; maxRows?:number }) {
  const [search, setSearch] = useState('');
  const [page, setPage] = useState(0);
  const filtered = useMemo(() => {
    const term = search.trim().toLowerCase();
    return term ? result.rows.filter(row => row.some(value => value !== null && value.toLowerCase().includes(term))) : result.rows;
  }, [result, search]);
  const pages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE));
  const index = Math.min(page, pages - 1);
  const rows = filtered.slice(index * PAGE_SIZE, (index + 1) * PAGE_SIZE);

  return <>
    <div className="p-3 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center gap-3">
      <label className="flex items-center gap-2">
        <Search className="w-4 h-4 text-slate-500" aria-hidden="true"/>
        <input aria-label="Pesquisar na amostra" placeholder="Pesquisar na amostra" value={search}
          onChange={e => { setSearch(e.target.value); setPage(0); }}
          className="border border-slate-300 dark:border-slate-700 rounded px-2 py-1 bg-transparent"/>
      </label>
      <span className="text-slate-600 dark:text-slate-400">Amostra nativa: {result.rowCount} linhas{totalRows !== undefined ? ` de ${totalRows}` : ''} · máximo {maxRows}</span>
      <span className="text-slate-500">Valores exatos, sem conversão numérica</span>
    </div>
    <div className="flex-1 overflow-auto bg-white dark:bg-slate-900">
      <table className="w-max min-w-full text-left border-collapse" aria-label="Amostra SQL tipada">
        <thead className="sticky top-0 bg-slate-50 dark:bg-slate-800">
          <tr><th scope="col" className="px-3 py-2">#</th>{result.columns.map((col, i) =>
            <th scope="col" key={i} className="px-3 py-2 min-w-[140px] border-r border-slate-200 dark:border-slate-700">
              <div>{col.name || '(sem nome)'}</div>
              <div className="text-[10px] font-normal text-slate-500" title={col.encoding}>{col.arrowType}</div>
            </th>
          )}</tr>
        </thead>
        <tbody>
          {rows.map((row, i) => <tr key={i} className="border-b border-slate-100 dark:border-slate-800">
            <th scope="row" className="px-3 py-1 font-normal text-slate-500">{index * PAGE_SIZE + i + 1}</th>
            {row.map((value, j) => <td key={j} className="px-3 py-1.5 min-w-[140px] max-w-[320px] truncate border-r border-slate-100 dark:border-slate-800 font-mono"
                title={value === null ? 'NULL' : value === '' ? 'String vazia' : value}>
              {value === null ? <span className="text-slate-500 italic">NULL</span> : value === '' ? <span className="text-slate-500 italic">""</span> : value}
            </td>)}
          </tr>)}
        </tbody>
      </table>
      {rows.length === 0 && <p className="p-4 text-slate-500">Nenhuma linha nesta amostra.</p>}
    </div>
    <div className="p-2 flex items-center justify-between border-t border-slate-200 dark:border-slate-800">
      <span>{rows.length} de {filtered.length} linhas da amostra · Página {index + 1} de {pages}</span>
      <div className="flex gap-2">
        <button aria-label="Página anterior" disabled={index === 0} onClick={() => setPage(index - 1)} className="p-1 border rounded disabled:opacity-40"><ChevronLeft className="w-4 h-4"/></button>
        <button aria-label="Próxima página" disabled={index >= pages - 1} onClick={() => setPage(index + 1)} className="p-1 border rounded disabled:opacity-40"><ChevronRight className="w-4 h-4"/></button>
      </div>
    </div>
  </>;
}

type State = { status: 'loading' } | { status: 'error' } | { status: 'ready'; result: TypedSqlResult };
export function NativeTypedTablePreview({ tableName, totalRows, load }: { tableName: string; totalRows?: number; load: Load }) {
  const [attempt, setAttempt] = useState(0);
  const [format, setFormat] = useState<NativeTableExportFormat>('parquet');
  const [exporting, setExporting] = useState(false);
  const [exportMessage, setExportMessage] = useState('');
  async function handleExport() {
    setExporting(true); setExportMessage('');
    try {
      const count = await exportNativeTable(tableName, format);
      if (count !== null) setExportMessage(`${count} linhas exportadas.`);
    } catch (e) {
      setExportMessage(`Falha na exportação: ${e instanceof Error ? e.message : String(e)}`);
    } finally { setExporting(false); }
  }
  const [state, setState] = useState<State>({status: 'loading'});
  useEffect(() => {
    let current = true;
    setState({status: 'loading'});
    load(tableName, LIMIT).then(
      result => { if (current) setState({status:'ready', result}); },
      () => { if (current) setState({status:'error'}); }
    );
    return () => { current = false; };
  }, [tableName, load, attempt]);
  return <div className="flex-1 min-w-0 flex flex-col h-full overflow-hidden">
    {state.status === 'ready' && <div className="p-3 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center gap-2">
      <select aria-label="Formato de exportação" value={format} disabled={exporting}
        onChange={e=>setFormat(e.target.value as NativeTableExportFormat)} className="border rounded px-2 py-1 bg-transparent">
        <option value="parquet">Parquet (tipos nativos)</option><option value="csv">CSV</option>
        <option value="json">JSON</option><option value="xlsx">Excel (texto exato)</option>
      </select>
      <button disabled={exporting} onClick={handleExport} className="flex items-center gap-2 border rounded px-3 py-1 disabled:opacity-40">
        <Download className="w-4 h-4"/>{exporting ? 'Exportando...' : 'Exportar tabela completa'}
      </button>
      <span className="text-slate-500">Todos os dados, sem filtro da amostra; escolha um arquivo novo.</span>
      {format === 'csv' && <span className="text-slate-500">CSV bruto: importe como texto em planilhas.</span>}
      {format === 'json' && <span className="text-slate-500">O leitor JSON pode arredondar números grandes.</span>}
      {exportMessage && <span role="status">{exportMessage}</span>}
    </div>}
    {state.status === 'ready' ? <TypedSqlGrid key={attempt} result={state.result} totalRows={totalRows}/> :
      state.status === 'loading' ? <p role="status" className="p-4">Carregando amostra nativa...</p> :
      <div role="alert" className="p-4 space-y-3">
        <p>Não foi possível carregar a amostra nativa. Os dados em cache não serão exibidos como alternativa.</p>
        <button className="flex items-center gap-2 border rounded px-3 py-2" onClick={() => {setState({status:'loading'});setAttempt(v=>v+1);}}><RefreshCw className="w-4 h-4"/> Tentar novamente</button>
      </div>}
  </div>;
}
