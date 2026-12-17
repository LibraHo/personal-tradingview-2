import {resolve} from 'node:path';
import ts from 'typescript';
import {readFileSync} from 'node:fs';
const cache=new Map();
// Relative imports embed child modules recursively. Keep each WASM asset
// outside that tree so shared dependencies do not multiply megabytes of base64.
const assets=globalThis[Symbol.for('nas-market.testAssets')]??=new Map();
export function moduleUrl(name){
 if(cache.has(name))return cache.get(name);
 let js=ts.transpileModule(readFileSync(new URL(`./src/${name}.ts`,import.meta.url),'utf8'),{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
 js=js.replace(/import (\w+) from ['"]([^'"]+\.wasm)\?url(?:&inline)?['"];?/g,(_,binding,path)=>{
   const url=new URL(`./src/${path}`,import.meta.url);
   if(!assets.has(url.href))assets.set(url.href,'data:application/wasm;base64,'+readFileSync(url).toString('base64'));
   return `const ${binding}=globalThis[Symbol.for('nas-market.testAssets')].get(${JSON.stringify(url.href)});`;
 });
 js=js.replace(/import (\w+) from ['"]([^'"]+\.json)['"];?/g,(_,binding,path)=>`const ${binding}=${readFileSync(new URL(`./src/${path}`,import.meta.url),'utf8')};`);
 js=js.replace(/from ['"]\.\/([^'"]+)['"]/g,(_,dependency)=>`from '${moduleUrl(dependency)}'`);
 const url='data:text/javascript;base64,'+Buffer.from(js).toString('base64');cache.set(name,url);return url;
}
export const loadTS=name=>import(moduleUrl(name));

const modules = new Map();
function frozenModule(reference, name) {
  const key = resolve(reference, name);
  if (modules.has(key)) return modules.get(key);
  const file = readFileSync(resolve(reference,'web/src',name + '.ts'),'utf8');
  let js = ts.transpileModule(file,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
  js = js.replace(/import (\w+) from ['"]([^'"]+\.json)['"];?/g, (_,binding,path) =>
    'const '+binding+'='+readFileSync(resolve(reference,'web/src',path),'utf8')+';');
  js = js.replace(/from ['"]\.\/([^'"]+)['"]/g, (_, dep) => "from '"+frozenModule(reference, dep)+"'");
  const url = 'data:text/javascript;base64,'+Buffer.from(js).toString('base64');
  modules.set(key,url);
  return url;
}

export const loadFrozenTS = (reference, name) => import(frozenModule(reference, name));
