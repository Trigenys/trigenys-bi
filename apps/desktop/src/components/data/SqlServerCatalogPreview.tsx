import React, { useEffect, useMemo, useState } from 'react';
import { validateTypedSqlResult, type TypedSqlResult } from '../../bridge/tauriBridge';
import { TypedSqlGrid } from './TypedSqlPreview';

type TableRef = readonly [schema: string, table: string];
type CatalogLoader = () => Promise<unknown>;
type PreviewLoader = (schema: string, table: string, limit: number) => Promise<unknown>;
type ImportLoader = (schema:string, table:string)=>Promise<void>;
const PREVIEW_LIMIT = 5000;

/** Validate the native positional catalog. Do not normalize case, split names on dots or build SQL. */
export function validateSqlServerCatalog(value: unknown): TableRef[] {
  if (!Array.isArray(value) || value.length > 10000) throw new Error('Invalid SQL Server catalog');
  const seen = new Set<string>();
  const result: TableRef[] = [];
  for (const row of value) {
    if (!Array.isArray(row) || row.length !== 2 ||
      !row.every(v => typeof v === 'string' && v.length > 0 && v.length <= 128)) {
      throw new Error('Invalid SQL Server catalog entry');
    }
    const pair: TableRef = [row[0], row[1]];
    const key = JSON.stringify(pair);
    if (seen.has(key)) throw new Error('Duplicate SQL Server catalog entry');
    seen.add(key);
    result.push(pair);
  }
  return result;
}

type LoadState<T> = { status: 'loading' } | { status: 'error' } | { status: 'ready'; value: T };

function RemotePreview({ table, load, onImport }: { table: TableRef; load: PreviewLoader; onImport?:ImportLoader }) {
  const [importing,setImporting]=useState(false);
  const [importStatus,setImportStatus]=useState<'idle'|'success'|'error'>('idle');
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<LoadState<TypedSqlResult>>({status:'loading'});
  const [schema, name] = table;
  useEffect(() => {
    let current = true;
    setState({status:'loading'});
    Promise.resolve().then(() => load(schema, name, PREVIEW_LIMIT)).then(validateTypedSqlResult).then(
      value => { if (current) setState({status:'ready', value}); },
      () => { if (current) setState({status:'error'}); }
    );
    return () => { current = false; };
  }, [schema, name, load, attempt]);
  if (state.status === 'loading') return <p role="status">Carregando amostra do SQL Server...</p>;
  if (state.status === 'error') return <div role="alert">
    <p>Não foi possível carregar a amostra. Nenhum dado em cache será exibido.</p>
    <button onClick={() => {setState({status:'loading'});setAttempt(v=>v+1);}}>Tentar novamente</button>
  </div>;
  // Remote samples cannot use the local-table export command.
  return <div className="flex-1 min-w-0 flex flex-col overflow-hidden"><TypedSqlGrid key={attempt} result={state.value}/>
    {onImport&&<div className="py-2 flex flex-wrap items-center gap-2">
      <button type="button" disabled={importing} className="rounded-md bg-amber-500 text-slate-950 px-3 py-2 font-semibold" onClick={async()=>{
        setImporting(true);setImportStatus('idle');
        try{await onImport(schema,name);setImportStatus('success');}catch{setImportStatus('error');}
        finally{setImporting(false);}
      }}>{importing?'Importando…':'Importar snapshot completo'}</button>
      {importStatus==='success'&&<span role="status">Tabela importada.</span>}
      {importStatus==='error'&&<span role="alert">Importação recusada ou não concluída.</span>}
      <span className="text-xs text-slate-500">Até 1 milhão de linhas, sem truncar silenciosamente.</span>
    </div>}
  </div>;
}

function CatalogContent({ tables, preview, onImport }: { tables: TableRef[]; preview: PreviewLoader; onImport?:ImportLoader }) {
  const schemas = useMemo(() => Array.from(new Set(tables.map(t => t[0]))), [tables]);
  const [schema, setSchema] = useState(schemas.includes('dbo') ? 'dbo' : schemas[0] ?? '');
  const [selected, setSelected] = useState('');
  const matching = tables.filter(t => t[0] === schema);
  const table = matching.find(t => t[1] === selected);
  if (!tables.length) return <p role="status">Nenhuma tabela disponível para esta conexão.</p>;
  return <div className="flex flex-col gap-3 min-h-0 flex-1">
    <div className="flex flex-wrap gap-3 items-center">
      <label>Schema
        <select aria-label="Schema SQL Server" value={schema} onChange={e=>{setSchema(e.target.value);setSelected('');}}>
          {schemas.map(s=><option key={s} value={s}>{s}</option>)}
        </select>
      </label>
      <label>Tabela
        <select aria-label="Tabela SQL Server" value={selected} onChange={e=>setSelected(e.target.value)}>
          <option value="">Selecione uma tabela</option>
          {matching.map(t=><option key={t[1]} value={t[1]}>{t[1]}</option>)}
        </select>
      </label>
    </div>
    {table ? <RemotePreview key={JSON.stringify(table)} table={table} load={preview} onImport={onImport}/> : <p>Selecione uma tabela para visualizar a amostra.</p>}
  </div>;
}

function CatalogSession({ catalog, preview, onImport }: { catalog: CatalogLoader; preview: PreviewLoader; onImport?:ImportLoader }) {
  const [attempt, setAttempt] = useState(0);
  const [state, setState] = useState<LoadState<TableRef[]>>({status:'loading'});
  useEffect(() => {
    let current = true;
    setState({status:'loading'});
    Promise.resolve().then(catalog).then(validateSqlServerCatalog).then(
      value=>{if(current)setState({status:'ready',value});},
      ()=>{if(current)setState({status:'error'});}
    );
    return ()=>{current=false;};
  }, [catalog, attempt]);
  if(state.status==='loading') return <p role="status">Carregando catálogo SQL Server...</p>;
  if(state.status==='error') return <div role="alert">
    <p>Não foi possível carregar o catálogo SQL Server.</p>
    <button onClick={()=>{setState({status:'loading'});setAttempt(v=>v+1);}}>Tentar novamente</button>
  </div>;
  return <CatalogContent key={attempt} tables={state.value} preview={preview} onImport={onImport}/>;
}

/** Candidate only: host must supply qualified native loaders and an opaque connection identity.
 * The renderer guard is UX defense in depth; native IPC must enforce role and credential policy. */
export function SqlServerCatalogPreview({ connectionKey, rawAccessAllowed, catalog, preview, onImport }: {
  connectionKey: string; rawAccessAllowed: boolean; catalog: CatalogLoader; preview: PreviewLoader; onImport?:ImportLoader;
}) {
  if(!rawAccessAllowed) return <p role="alert">A visualização direta não está disponível durante a simulação de funções.</p>;
  return <CatalogSession key={connectionKey} catalog={catalog} preview={preview} onImport={onImport}/>;
}
