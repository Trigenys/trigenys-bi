import React, { useEffect, useMemo, useState } from 'react';
import { validateTypedSqlResult, type TypedSqlResult } from '../../bridge/tauriBridge';
import { TypedSqlGrid } from './TypedSqlPreview';

type TableRef = readonly [schema: string, table: string];
type CatalogLoader = () => Promise<unknown>;
type PreviewLoader = (schema: string, table: string, limit: number) => Promise<unknown>;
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

function RemotePreview({ table, load }: { table: TableRef; load: PreviewLoader }) {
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
  return <div className="flex-1 min-w-0 flex flex-col overflow-hidden"><TypedSqlGrid key={attempt} result={state.value}/></div>;
}

function CatalogContent({ tables, preview }: { tables: TableRef[]; preview: PreviewLoader }) {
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
    {table ? <RemotePreview key={JSON.stringify(table)} table={table} load={preview}/> : <p>Selecione uma tabela para visualizar a amostra.</p>}
  </div>;
}

function CatalogSession({ catalog, preview }: { catalog: CatalogLoader; preview: PreviewLoader }) {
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
  return <CatalogContent key={attempt} tables={state.value} preview={preview}/>;
}

/** Candidate only: host must supply qualified native loaders and an opaque connection identity.
 * The renderer guard is UX defense in depth; native IPC must enforce role and credential policy. */
export function SqlServerCatalogPreview({ connectionKey, rawAccessAllowed, catalog, preview }: {
  connectionKey: string; rawAccessAllowed: boolean; catalog: CatalogLoader; preview: PreviewLoader;
}) {
  if(!rawAccessAllowed) return <p role="alert">A visualização direta não está disponível durante a simulação de funções.</p>;
  return <CatalogSession key={connectionKey} catalog={catalog} preview={preview}/>;
}
