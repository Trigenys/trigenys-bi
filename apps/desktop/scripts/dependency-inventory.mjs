import { readFileSync, writeFileSync, existsSync, statSync } from 'node:fs';
import { join, dirname, resolve, relative, isAbsolute } from 'node:path';
import { createHash } from 'node:crypto';
import assert from 'node:assert/strict';

const dir = resolve(process.argv[2] || '');
assert.ok(process.argv[2], 'Expected evidence directory');
const read = name => JSON.parse(readFileSync(join(dir, name), 'utf8').replace(/^\uFEFF/, ''));
const cargo = read('cargo-raw.json');
const pnpm = read('pnpm-raw.json');
const str = v => typeof v === 'string' ? v.slice(0, 512) : null;
const scope = new Set(cargo.resolve?.nodes?.map(x => x.id) || []);
assert.ok(scope.size > 1, 'Cargo resolution missing');
const rust = cargo.packages.filter(p => scope.has(p.id)).map(p => {
  const root = dirname(p.manifest_path);
  const candidates = ['LICENSE','LICENSE.md','LICENSE.txt','LICENSE-MIT','LICENSE-APACHE','COPYING','NOTICE','NOTICE.txt'];
  if (p.license_file) {
    const rel = relative(root, resolve(root,p.license_file));
    if (rel && !isAbsolute(rel) && !rel.startsWith('..')) candidates.push(rel);
  }
  const notices = [...new Set(candidates)].flatMap(name => {
    const path = resolve(root,name);
    if (!existsSync(path) || !statSync(path).isFile() || statSync(path).size > 1024*1024) return [];
    return [{ name, sha256: createHash('sha256').update(readFileSync(path)).digest('hex') }];
  });
  return { name:p.name, version:p.version, declaredLicense:str(p.license), licenseFileDeclared:!!p.license_file, notices };
});
assert.ok(rust.length > 1);
assert.ok(pnpm && typeof pnpm === 'object' && !Array.isArray(pnpm), 'Unexpected pnpm license report');
const js = Object.entries(pnpm).flatMap(([license, entries]) => {
  assert.ok(Array.isArray(entries), 'Unexpected pnpm license group');
  return entries.flatMap(p => {
    assert.ok(typeof p.name === 'string', 'Missing package name');
    const versions = Array.isArray(p.versions) ? p.versions : [p.version];
    assert.ok(versions.length && versions.every(v => typeof v === 'string'), 'Missing package version');
    return versions.map(version => ({name:p.name,version,declaredLicense:str(license)}));
  });
});
assert.ok(js.length > 1,'pnpm inventory empty');
const sort = a => a.sort((x,y)=>(x.name+'@'+x.version).localeCompare(y.name+'@'+y.version,'en'));
const classify = p => !p.declaredLicense || /unknown|unlicensed|see license|licenseRef|GPL|MPL|EPL|CDDL|BUSL|SSPL/i.test(p.declaredLicense);
const inventory = {schemaVersion:1,revision:process.env.GITHUB_SHA||null,scope:'Resolved Windows Cargo graph (includes build/dev where present) and pnpm production dependency license groups; not exact shipped-binary SBOM',rust:sort(rust),javascript:sort(js)};
const summary = {schemaVersion:1,revision:inventory.revision,counts:{rust:rust.length,javascript:js.length},reviewRequired:{rust:rust.filter(classify).length,javascript:js.filter(classify).length,rustWithoutRecognizedNotice:rust.filter(x=>!x.notices.length).length},status:'REVIEW_REQUIRED',limitations:['Declared license metadata is not legal approval','Rust notice hashes do not include complete license text','Bundled native libraries, WebView bootstrapper, resources and actual MSI contents require separate review','No vulnerability scan or distribution authorization in this inventory']};
for(const [name,value] of [['inventory.json',inventory],['summary.json',summary]]) writeFileSync(join(dir,name),JSON.stringify(value,null,2)+'\n',{flag:'wx'});
console.log(JSON.stringify(summary,null,2));
