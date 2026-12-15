// @vitest-environment jsdom
import {describe,it,expect,vi} from 'vitest';
import {pushModelToRustAsync} from '../rustSync';
import type {Table} from '../../types/bi';
const {sync}=vi.hoisted(()=>({sync:vi.fn(async(_payload:unknown)=>1)}));
vi.mock('../../bridge/tauriBridge',()=>({isTauriRuntime:()=>true,syncModelToRust:sync}));
vi.mock('../../lib/model/udfManager',()=>({UdfManager:{getFunctions:()=>[],toSyncPayload:()=>[]}}));
describe('PBIP calculated metadata reaches the native runtime',()=>{
  it('sends table DAX, calculated columns and group metadata',async()=>{
    const table={id:'date',name:'Date',originalName:'Date',rows:[],columns:[
      {id:'d',name:'Date',originalName:'Date',dataType:'date'},
      {id:'y',name:'Year',originalName:'Year',dataType:'number',isCalculated:true,expression:'YEAR(Date[Date])'}
    ],isCalculated:true,expression:'CALENDAR(DATE(2025,1,1),DATE(2025,12,31))'} as Table;
    const group={id:'time',name:'Time Calc',originalName:'Time Calc',rows:[{Name:'Current'}],
      columns:[{id:'n',name:'Name',originalName:'Name',dataType:'text'}],calculationGroup:{precedence:10,items:[{name:'Current',expression:'SELECTEDMEASURE()',ordinal:0}]}} as Table;
    await pushModelToRustAsync([table,group],[],[]);
    expect(sync).toHaveBeenCalledWith(expect.objectContaining({tables:[
      expect.objectContaining({isCalculated:true,expression:table.expression,calculatedColumns:{Year:'YEAR(Date[Date])'}}),
      expect.objectContaining({calculationGroup:group.calculationGroup,rows:[{Name:'Current'}]})
    ]}));
  });
});
