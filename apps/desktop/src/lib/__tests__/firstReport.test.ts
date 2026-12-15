import { describe, it, expect } from 'vitest';
import { firstChartTable, firstReportLabels } from '../firstReport';
import type { Table } from '../../types/bi';
const table = (id: string, types: string[], hidden = false): Table => ({
  id, name:id, originalName:id, x:0, y:0, rows:[], isHidden:hidden,
  columns:types.map((dataType,i)=>({id:String(i), name:'c'+i, originalName:'c'+i, dataType}))
} as Table);
describe('first report guided workflow', () => {
  it('does not fabricate missing measure or category fields', () => {
    expect(firstChartTable([])).toBeNull();
    expect(firstChartTable([table('text',['text']), table('numeric',['number'])])).toBeNull();
    expect(firstChartTable([table('hidden',['text','number'],true)])).toBeNull();
  });
  it('chooses a compatible visible table', () => {
    expect(firstChartTable([table('bad',['text']),table('sales',['text','currency'])])).toBe('sales');
  });
  it('does not auto-select hidden columns', () => {
    const t = table('sales',['text','number','text']);
    t.columns[0].isHidden = true;
    expect(firstChartTable([t])).toBeNull();
  });
  it('localizes each guided action in four languages', () => {
    for(const copy of Object.values(firstReportLabels)) {
      expect(copy.start).toBeTruthy(); expect(copy.create).toBeTruthy(); expect(copy.discard).toBeTruthy();
    }
  });
});
