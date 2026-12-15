// @vitest-environment jsdom
import React from 'react';
import { describe,it,expect,vi } from 'vitest';
import { render,screen,fireEvent,waitFor,cleanup } from '@testing-library/react';
import { TypedSqlGrid,NativeTypedTablePreview } from '../TypedSqlPreview';
import { afterEach } from 'vitest';
import type { TypedSqlResult } from '../../../bridge/tauriBridge';

afterEach(cleanup);
const fixture:TypedSqlResult={version:1,columns:[
  {name:'id',arrowType:'Int64',encoding:'integer-text'},
  {name:'id',arrowType:'Utf8',encoding:'utf8'},
  {name:'amount',arrowType:'Decimal128(38, 4)',encoding:'decimal-text'},
],rows:[['9007199254740993',null,'1234567890123456789012345678901234.5678'],['2','','0.0000']],rowCount:2};
describe('exact typed data preview',()=>{
  it('keeps duplicates, NULL, empty text and exact digits visible',()=>{
    render(<TypedSqlGrid result={fixture} totalRows={10000}/>);
    expect(screen.getAllByRole('columnheader',{name:/id/})).toHaveLength(2);
    expect(screen.getByText('9007199254740993')).toBeTruthy();
    expect(screen.getByText('1234567890123456789012345678901234.5678')).toBeTruthy();
    expect(screen.getByText('NULL')).toBeTruthy();
    expect(screen.getByText('""')).toBeTruthy();
    expect(screen.getByText(/2 linhas de 10000/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText('Pesquisar na amostra'),{target:{value:'9007199254740993'}});
    expect(screen.queryByText('0.0000')).toBeNull();
  });
  it('preserves empty schema and limits pagination to the sample',()=>{
    render(<TypedSqlGrid result={{...fixture,rows:[],rowCount:0}}/>);
    expect(screen.getByText('Nenhuma linha nesta amostra.')).toBeTruthy();
    expect(screen.getAllByRole('columnheader',{name:/id/})).toHaveLength(2);
    expect((screen.getByLabelText('Próxima página') as HTMLButtonElement).disabled).toBe(true);
  });
  it('fails closed on a rejected native request and can retry',async()=>{
    const load=vi.fn().mockRejectedValueOnce(new Error('denied')).mockResolvedValueOnce(fixture);
    render(<NativeTypedTablePreview tableName="fact" load={load}/>);
    await screen.findByRole('alert');
    expect(screen.queryByRole('table')).toBeNull();
    fireEvent.click(screen.getByRole('button',{name:'Tentar novamente'}));
    await screen.findByRole('table');
    expect(load).toHaveBeenNthCalledWith(1,'fact',5000);
    expect(load).toHaveBeenCalledTimes(2);
  });
  it('does not render a late response from an unmounted table',async()=>{
    let resolve:(r:TypedSqlResult)=>void=()=>{};
    const load=vi.fn().mockImplementationOnce(()=>new Promise<TypedSqlResult>(r=>{resolve=r;})).mockRejectedValueOnce(new Error('denied'));
    const {rerender}=render(<NativeTypedTablePreview key="a" tableName="a" load={load}/>);
    rerender(<NativeTypedTablePreview key="b" tableName="b" load={load}/>);
    await screen.findByRole('alert');
    resolve(fixture);
    await waitFor(()=>expect(screen.queryByRole('table')).toBeNull());
  });
});
