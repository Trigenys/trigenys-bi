import { spawnSync } from 'node:child_process';
import { readFileSync, realpathSync, writeFileSync } from 'node:fs';
import { resolve, join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { DASHCRAFT_REVISION } from './inspect.mjs';

export function compareMeasures(result, expected, context) {
  const failures = [];
  if (result?.schemaVersion !== 1 || !Array.isArray(result.measures)) {
    return { passed: 0, failures: [{ context, reason: 'Unsupported or missing upstream measure schema' }] };
  }
  if (result.unsupportedFilters?.length) failures.push({ context, reason: 'Unapplied report filters', filters: result.unsupportedFilters });
  const byName = new Map();
  for (const measure of result.measures) {
    if (byName.has(measure.name)) failures.push({context, measure:measure.name, reason:'Duplicate measure'});
    byName.set(measure.name, measure);
  }
  let passed = 0;
  for (const [name, entry] of Object.entries(expected)) {
    const actual = byName.get(name);
    const value = actual?.value;
    const want = entry.value;
    const tolerance = name.includes('%') || ['Return Rate','Conversion Rate','Store Share'].includes(name) ? 1e-8
      : name.includes('Avg') || name === 'Revenue per Unit' ? 1e-7
      : ['Order Count','Units Sold','Active Customers','Unknown Product Orders','Customer Count','Products Never Sold Count','Returns Count','Sessions','Converted Sessions'].includes(name) ? 0 : 0.005;
    const equal = typeof want === 'number'
      ? typeof value === 'number' && Number.isFinite(value) && Math.abs(value-want) <= tolerance
      : name === 'Last Order Date' && typeof value === 'string'
        ? value === want || value === want+'T00:00:00' || value === want+' 00:00:00'
        : value === want;
    if (actual && !actual.error && equal) passed++;
    else failures.push({context, measure:name, expected:want, actual:value??null, error:actual?.error??null});
  }
  if (byName.size !== Object.keys(expected).length) failures.push({context,reason:'Measure count mismatch',actual:byName.size,expected:Object.keys(expected).length});
  return {passed,failures};
}

export function qualify(binary, fixture) {
  const executable=realpathSync(resolve(binary)), root=realpathSync(resolve(fixture));
  const oracle=JSON.parse(readFileSync(join(root,'expected.json'),'utf8'));
  const contexts=[['unfiltered',oracle.measures.unfiltered],...Object.entries(oracle.measures.byReport).map(([name,report])=>[name,report.values])];
  const evidence={schemaVersion:1,upstream:DASHCRAFT_REVISION,expected:0,passed:0,failures:[],contexts:[]};
  for (const [name,expected] of contexts) {
    const args=['measures',join(root,'AcmeOutfitters.pbip'),'--source','m','--blob-map',join(root,'blob-map.json'),'--json'];
    if(name!=='unfiltered') args.push('--report',name);
    const run=spawnSync(executable,args,{encoding:'utf8',cwd:root,timeout:120_000,maxBuffer:8*1024*1024,shell:false,windowsHide:true,env:{PATH:process.env.PATH||'',...(process.platform==='win32'?{SystemRoot:process.env.SystemRoot||''}:{})}});
    let parsed;
    try{parsed=JSON.parse(run.stdout||'');}catch{}
    const result=compareMeasures(parsed,expected,name);
    if(run.status!==0)result.failures.push({context:name,reason:'Upstream command failed',exitCode:run.status,diagnostic:(run.stderr||run.error?.message||'').slice(0,2000)});
    evidence.expected+=Object.keys(expected).length;evidence.passed+=result.passed;evidence.failures.push(...result.failures);
    evidence.contexts.push({name,expected:Object.keys(expected).length,passed:result.passed});
  }
  return evidence;
}
if(process.argv[1] && import.meta.url===pathToFileURL(resolve(process.argv[1])).href){
  const [binary,fixture,output]=process.argv.slice(2);
  if(!binary||!fixture||!output)throw Error('Usage: semantic-oracle.mjs <pinned CLI> <synthetic fixture> <evidence path>');
  const evidence=qualify(binary,fixture);
  writeFileSync(output,JSON.stringify(evidence,null,2),{flag:'wx'});
  console.log(JSON.stringify(evidence,null,2));
  // Persist diagnostics even on a mismatch. The independent enforcement step
  // runs after the native gate and fails the workflow on any mismatch.
}
