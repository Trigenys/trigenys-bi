// @vitest-environment jsdom
import React from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { SqlServerCatalogPreview, validateSqlServerCatalog } from '../SqlServerCatalogPreview';
import type { TypedSqlResult } from '../../../bridge/tauriBridge';

afterEach(cleanup);
const result = (v: string): TypedSqlResult => ({
  version: 1, rowCount: 1,
  columns: [{name:'id',arrowType:'Int64',encoding:'integer-text'}],
  rows:[[v]],
});
const catalog = async () => [['dbo','a.b'],['dbo','other'],['sales','a.b']];
function deferred<T>() {
  let resolve!: (value:T)=>void;
  const promise = new Promise<T>(r=>{resolve=r;});
  return {promise,resolve};
}
describe('SQL Server catalog candidate',()=>{
  it('preserves qualified identity and rejects malformed/duplicate catalog entries',()=>{
    expect(validateSqlServerCatalog([['dbo','a.b'],['sales','a.b'],['dbo','A.B']])).toEqual([['dbo','a.b'],['sales','a.b'],['dbo','A.B']]);
    for(const bad of [null,[['dbo']], [['dbo','']], [['dbo','a'],['dbo','a']], [['dbo',7]], [['dbo','a'.repeat(129)]]]) {
      expect(()=>validateSqlServerCatalog(bad)).toThrow();
    }
  });
  it('uses the existing exact grid, does not expose a local export, and sends separate identifiers',async()=>{
    const preview=vi.fn(async()=>result('9007199254740993'));
    render(<SqlServerCatalogPreview connectionKey="profile-1" rawAccessAllowed catalog={catalog} preview={preview}/>);
    fireEvent.change(await screen.findByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    expect(await screen.findByText('9007199254740993')).toBeTruthy();
    expect(preview).toHaveBeenCalledWith('dbo','a.b',5000);
    expect(screen.queryByText('Exportar tabela completa')).toBeNull();
    fireEvent.change(screen.getByLabelText('Schema SQL Server'),{target:{value:'sales'}});
    expect(screen.queryByText('9007199254740993')).toBeNull();
    fireEvent.change(screen.getByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    await waitFor(()=>expect(preview).toHaveBeenCalledWith('sales','a.b',5000));
  });
  it('ignores a late response from a previous table and clears data on connection change',async()=>{
    const first=deferred<TypedSqlResult>();
    const preview=vi.fn((_s:string,t:string)=>t==='a.b'?first.promise:Promise.resolve(result('new-value')));
    const {rerender}=render(<SqlServerCatalogPreview connectionKey="profile-1" rawAccessAllowed catalog={catalog} preview={preview}/>);
    fireEvent.change(await screen.findByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    await waitFor(()=>expect(preview).toHaveBeenCalledTimes(1));
    fireEvent.change(screen.getByLabelText('Tabela SQL Server'),{target:{value:'other'}});
    expect(await screen.findByText('new-value')).toBeTruthy();
    await act(async()=>first.resolve(result('old-value')));
    expect(screen.queryByText('old-value')).toBeNull();
    rerender(<SqlServerCatalogPreview connectionKey="profile-2" rawAccessAllowed catalog={catalog} preview={preview}/>);
    expect(screen.queryByText('new-value')).toBeNull();
  });
  it('denies catalog requests during role simulation and never displays previous data',async()=>{
    const load=vi.fn(catalog);
    const preview=vi.fn(async()=>result('private-value'));
    const {rerender}=render(<SqlServerCatalogPreview connectionKey="profile" rawAccessAllowed={false} catalog={load} preview={preview}/>);
    expect(load).not.toHaveBeenCalled();
    rerender(<SqlServerCatalogPreview connectionKey="profile" rawAccessAllowed catalog={load} preview={preview}/>);
    fireEvent.change(await screen.findByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    expect(await screen.findByText('private-value')).toBeTruthy();
    rerender(<SqlServerCatalogPreview connectionKey="profile" rawAccessAllowed={false} catalog={load} preview={preview}/>);
    expect(screen.queryByText('private-value')).toBeNull();
    expect(screen.getByRole('alert')).toBeTruthy();
  });
  it('imports only an explicitly selected qualified table after preview',async()=>{
    const onImport=vi.fn(async()=>{});
    render(<SqlServerCatalogPreview connectionKey="profile" rawAccessAllowed catalog={catalog} preview={async()=>result('1')} onImport={onImport}/>);
    expect(onImport).not.toHaveBeenCalled();
    fireEvent.change(await screen.findByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    fireEvent.click(await screen.findByRole('button',{name:'Importar snapshot completo'}));
    await waitFor(()=>expect(onImport).toHaveBeenCalledWith('dbo','a.b'));
    expect(await screen.findByText('Tabela importada.')).toBeTruthy();
  });
  it('fails closed on malformed preview and supports a retry',async()=>{
    const preview=vi.fn().mockResolvedValueOnce({version:1,columns:[],rows:[[42]],rowCount:1}).mockResolvedValueOnce(result('recovered'));
    render(<SqlServerCatalogPreview connectionKey="profile" rawAccessAllowed catalog={catalog} preview={preview}/>);
    fireEvent.change(await screen.findByLabelText('Tabela SQL Server'),{target:{value:'a.b'}});
    expect(await screen.findByRole('alert')).toBeTruthy();
    fireEvent.click(screen.getByText('Tentar novamente'));
    expect(await screen.findByText('recovered')).toBeTruthy();
  });
});
