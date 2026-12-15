import { describe, expect, it } from 'vitest';
import { validateTypedSqlResult } from '../tauriBridge';
describe('typed SQL preview boundary', () => {
  const fixture = { version: 1, columns: [{name:'x',arrowType:'Int64',encoding:'integer-text'},{name:'x',arrowType:'Utf8',encoding:'utf8'}], rows:[['9007199254740993',null],['2','']], rowCount:2 };
  it('preserves positional exact values and duplicate labels', () => expect(validateTypedSqlResult(fixture)).toEqual(fixture));
  it('rejects numeric JSON values and mismatched row widths', () => {
    expect(() => validateTypedSqlResult({...fixture,rows:[[9007199254740993,null],['2','']]})).toThrow();
    expect(() => validateTypedSqlResult({...fixture,rows:[['2'],['2','']]})).toThrow();
    expect(() => validateTypedSqlResult({...fixture,version:2})).toThrow();
  });
});
