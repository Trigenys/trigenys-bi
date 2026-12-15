import test from 'node:test';
import assert from 'node:assert/strict';
import { compareMeasures } from './semantic-oracle.mjs';
test('oracle comparison does not use engine output as expected values',()=>{
  const expected={'Order Count':{value:3},'Margin %':{value:0.25},'Last Order Date':{value:'2025-12-31'}};
  const measures=[{name:'Order Count',value:3},{name:'Margin %',value:0.25},{name:'Last Order Date',value:'2025-12-31T00:00:00'}];
  assert.deepEqual(compareMeasures({schemaVersion:1,measures},expected,'unfiltered'),{passed:3,failures:[]});
  measures[0].value=4;
  const failed=compareMeasures({schemaVersion:1,measures},expected,'unfiltered');
  assert.equal(failed.passed,2);assert.equal(failed.failures.length,1);
});
test('unsupported filters and duplicate measures fail strict gate',()=>{
  const expected={A:{value:1}};
  const result=compareMeasures({schemaVersion:1,measures:[{name:'A',value:1},{name:'A',value:1}],unsupportedFilters:[{name:'bad'}]},expected,'report');
  assert.equal(result.passed,1);assert.equal(result.failures.length,2);
});
