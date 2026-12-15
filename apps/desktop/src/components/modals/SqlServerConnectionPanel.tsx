import { useCallback, useEffect, useRef, useState } from 'react';
import { useBiStore } from '../../store/useBiStore';
import { createSqlServerProfile, forgetSqlServerProfile, importSqlServerTable, isTauriRuntime, listSqlServerTables, previewSqlServerTable, type SqlServerProfile } from '../../bridge/tauriBridge';
import { nativePayloadToColumns } from '../../store/helpers/tableData';
import { SqlServerCatalogPreview } from '../data/SqlServerCatalogPreview';

function Session() {
  const [host,setHost]=useState('');
  const [port,setPort]=useState('1433');
  const [database,setDatabase]=useState('');
  const [user,setUser]=useState('');
  const password=useRef<HTMLInputElement>(null);
  const [profile,setProfile]=useState<SqlServerProfile|null>(null);
  const active=useRef<SqlServerProfile|null>(null);
  const alive=useRef(true);
  const [busy,setBusy]=useState(false);
  const [error,setError]=useState(false);
  useEffect(()=>{
    alive.current=true;
    return ()=>{alive.current=false;const p=active.current;active.current=null;if(p)void forgetSqlServerProfile(p).catch(()=>{});};
  },[]);
  const catalog=useCallback(()=>profile?listSqlServerTables(profile):Promise.reject(new Error('No session')),[profile]);
  const preview=useCallback((schema:string,table:string,limit:number)=>profile?previewSqlServerTable(profile,schema,table,limit):Promise.reject(new Error('No session')),[profile]);
  const importSnapshot=useCallback(async(schema:string,table:string)=>{
    const start=useBiStore.getState();
    if(!profile||start.activeRole||start.isRefreshingData)throw Error('Import unavailable');
    const payload=await importSqlServerTable(profile,schema,table);
    const current=useBiStore.getState();
    if(!alive.current||active.current?.id!==profile.id||current.activeRole||current.tables!==start.tables||
        current.projectId!==start.projectId||current.sourcePbipPath!==start.sourcePbipPath||current.projectName!==start.projectName)
      throw Error('Project or session changed; import not attached');
    const base=payload.originalName;
    let name=base,n=2;
    const existing=new Set(current.tables.map(t=>t.name.toLowerCase()));
    while(existing.has(name.toLowerCase()))name=base+'_'+n++;
    current.addTable({id:payload.tableName,name,originalName:payload.originalName,
      columns:nativePayloadToColumns(payload,payload.tableName),rows:payload.rows,
      duckdbTable:payload.tableName,rowsTruncated:payload.truncated,totalRows:payload.totalRows});
  },[profile]);
  async function connect(){
    if(busy||!password.current?.value)return;
    const secret=password.current.value;password.current.value='';
    setBusy(true);setError(false);
    try{
      const p=await createSqlServerProfile(host,Number(port),database,user,secret);
      if(!alive.current){await forgetSqlServerProfile(p);return;}
      active.current=p;setProfile(p);
    }catch{if(alive.current)setError(true);}
    finally{if(alive.current)setBusy(false);}
  }
  async function disconnect(){
    const p=active.current;if(!p)return;
    setProfile(null);active.current=null;setBusy(true);
    try{await forgetSqlServerProfile(p);}catch{if(alive.current)setError(true);}
    finally{if(alive.current)setBusy(false);}
  }
  const input='w-full rounded-md border border-slate-300 dark:border-slate-700 bg-transparent px-3 py-2';
  return <section className="space-y-3">
    <h3 className="font-semibold">Microsoft SQL Server</h3>
    <p className="text-sm text-slate-500">Conexão direta, TLS obrigatório e pré-visualização e importação de snapshots em modo somente leitura na origem. A senha não é salva.</p>
    {error&&<p role="alert">Não foi possível concluir a operação. Verifique a conexão e tente novamente.</p>}
    {profile?<><button type="button" className="rounded border px-3 py-2" onClick={()=>void disconnect()}>Desconectar</button><div className="min-h-64 max-h-96 flex flex-col overflow-auto"><SqlServerCatalogPreview connectionKey={profile.id} rawAccessAllowed catalog={catalog} preview={preview} onImport={importSnapshot}/></div></>:
    <form className="grid gap-3" onSubmit={e=>{e.preventDefault();void connect();}}>
      <label>Servidor<input required className={input} value={host} onChange={e=>setHost(e.target.value)}/></label>
      <label>Porta<input required className={input} type="number" min={1} max={65535} value={port} onChange={e=>setPort(e.target.value)}/></label>
      <label>Banco de dados<input required className={input} value={database} onChange={e=>setDatabase(e.target.value)}/></label>
      <label>Usuário<input required className={input} value={user} onChange={e=>setUser(e.target.value)}/></label>
      <label>Senha<input required className={input} type="password" autoComplete="off" ref={password}/></label>
      <button disabled={busy} className="rounded-md bg-amber-500 text-slate-950 px-3 py-2 font-semibold" type="submit">{busy?'Conectando…':'Abrir catálogo'}</button>
    </form>}
  </section>;
}
export function SqlServerConnectionPanel(){
  const role=useBiStore(s=>s.activeRole);
  if(role)return <p role="alert">Conexão direta indisponível durante a simulação de função.</p>;
  if(!isTauriRuntime())return <p>Disponível no aplicativo desktop.</p>;
  return <Session/>;
}
