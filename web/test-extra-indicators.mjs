import {loadTS} from './test-load-ts.mjs';
import {fileURLToPath} from 'node:url';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
const {computeExtra,extraDefaults,sum,average,extreme}=await loadTS('extraIndicators');
const bars=Array.from({length:160},(_,i)=>{const c=100+i*.3+Math.sin(i)*5;return {time:i,open:c-.2,high:c+1,low:c-1,close:c,volume:i%7?100+i:0}});
const cases=Object.keys(extraDefaults).flatMap(name=>[{}, {period:1,smoothK:1,smoothD:1},{period:5,smoothK:2,smoothD:3},{period:2000}].map(params=>({name,params})));
const backend=JSON.parse(execFileSync(process.env.PYTHON||'python',['-c','import sys,json;from app.indicators import calculate;x=json.load(sys.stdin);print(json.dumps([calculate(x["bars"],t["name"],t["params"]) for t in x["cases"]]))'],{cwd:fileURLToPath(new URL('..',import.meta.url)),input:JSON.stringify({bars,cases}),encoding:'utf8'}));
for(let t=0;t<cases.length;t++){
 const {name,params}=cases[t],a=computeExtra(bars,name,params),b=backend[t];
 assert.deepEqual(Object.keys(a),Object.keys(b));
 for(const key of Object.keys(a)){assert.equal(a[key].length,bars.length);a[key].forEach((x,i)=>{if(x===null||b[key][i]===null)assert.equal(x,b[key][i],`${name} ${key} warmup ${i}`);else assert.ok(Math.abs(x-b[key][i])<1e-8,`${name} ${key} parity ${i}`)})}
 const prefix=computeExtra(bars.slice(0,100),name,params);for(const key of Object.keys(a))assert.deepEqual(prefix[key],a[key].slice(0,100));
}
for(const name of Object.keys(extraDefaults)){
 for(const period of [0,-1,1.5,2001,true,'20',null,Infinity,NaN])assert.throws(()=>computeExtra(bars,name,{period}));
 for(const arr of Object.values(computeExtra([],name,{})))assert.deepEqual(arr,[]);
}
assert.deepEqual(computeExtra([10,12,11,14].map((close,i)=>({close,high:close+1,low:close-1,volume:i+1})),'OBV',{}).main,[0,2,-1,3]);
assert.equal(computeExtra(bars,'NOT_BUILTIN',{}),null);
assert.deepEqual(computeExtra(Array.from({length:100},()=>({close:100.1,high:100.1,low:100.1,volume:1})),'CCI',{}).main,[...Array(19).fill(null),...Array(81).fill(0)]);
if (process.env.NAS_MARKET_V1_REFERENCE) {
 const {readFileSync} = await import('node:fs');
 const {resolve} = await import('node:path');
 const {default: ts} = await import('typescript');
 const source = readFileSync(resolve(process.env.NAS_MARKET_V1_REFERENCE, 'web/src/extraIndicators.ts'), 'utf8');
 const js = ts.transpileModule(source, {compilerOptions: {module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022}}).outputText;
 const v1 = await import('data:text/javascript;base64,' + Buffer.from(js).toString('base64'));
 assert.deepEqual(Object.keys(extraDefaults),Object.keys(v1.extraDefaults));
 assert.deepEqual(extraDefaults,v1.extraDefaults);
 for(const key of ['smoothK','smoothD']){
  assert.throws(()=>computeExtra(bars,'STOCH',{[key]:0}),new RegExp(key));
  assert.deepEqual(computeExtra(bars,'OBV',{[key]:0}),v1.computeExtra(bars,'OBV',{[key]:0}));
 }
 for(const n of [1,3,12]){
  const values=[null,1e12,1e-5,-1e12,null,-0,0,1,2];
  assert.deepEqual(sum(values,n),v1.sum(values,n));
  assert.deepEqual(average(values,n),v1.average(values,n));
  for(const high of [true,false]){
   const nums=[-1,0,-0,2,2,-5,1];
   assert.deepEqual(extreme(nums,n,high),v1.extreme(nums,n,high));
  }
 }
 const irregular = bars.map((b,i) => i % 17 === 0 ? {...b, close: -0, high: 0, low: -0, volume: null} : b);
 const flat = bars.map(b => ({...b, close: 100.1, high: 100.1, low: 100.1, volume: 0}));
 for (const data of [bars, irregular, flat, []]) {
  for (const {name,params} of cases) assert.deepStrictEqual(computeExtra(data,name,params),v1.computeExtra(data,name,params),name);
 }
}
console.log(`${Object.keys(extraDefaults).length} indicators: ${cases.length} cross-language cases, warmup, no lookahead, empty input and invalid parameters passed`);
