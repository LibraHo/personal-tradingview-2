import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync} from 'node:fs';
import {resolve} from 'node:path';
import ts from 'typescript';
import {loadTS} from './test-load-ts.mjs';

const native=await loadTS('marketFlow');
const reference=process.env.NAS_MARKET_V1_REFERENCE;

async function fromTS(source) {
 const js=ts.transpileModule(source,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
 return import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
}

let legacy;
if(reference){
 const read=name=>readFileSync(resolve(reference,'web/src',name),'utf8');
 const component=read('MarketFlowPanel.tsx');
 const view=component.slice(component.indexOf(' const levels=[...selected.levels]'),component.indexOf(' return <>',component.indexOf(' const levels=[...selected.levels]')));
 assert.ok(view.includes('const points=')&&view.includes('const poc='));
 legacy={...await fromTS(read('marketFlow.ts')), ...await fromTS(
  'export function view(bars,selected){'+view+'return {levels,poc,points,zero:110+100*min/Math.max(1,max-min)}}')};
}

const tick=(sequence,time,price=10,volume=1,direction='BUY')=>({sequence,time,price,volume,direction});
const day='2026-03-06', monday='2026-03-09';
const at=(minute,date=day)=>date+' '+String(Math.floor(minute/60)).padStart(2,'0')+':'+String(minute%60).padStart(2,'0')+':00';
const huge=10n**90n;
let count=0;
const hash=createHash('sha256');
function run(snapshots){
 const live=native.createMarketFlow();
 let prior=null,ref=null;
 for(const rows of snapshots){
  count++;
  const previous=prior;
  const before=JSON.stringify(previous);
  prior=native.mergeFlow(prior,rows);
  assert.deepEqual(live(rows),prior);
  assert.equal(JSON.stringify(previous),before);
  if(legacy){
   const old=ref; ref=legacy.mergeFlow(ref,rows);
   assert.deepEqual(prior,ref);
   assert.equal(prior===previous,ref===old);
  }
  if(prior){
   if(prior!==previous)assert.ok(rows.includes(prior.last));
   const selected=prior.bars[count%prior.bars.length];
   const view={...native.footprint(selected),...native.flowLine(prior.bars)};
   if(legacy)assert.deepEqual(view,legacy.view(ref.bars,ref.bars[count%ref.bars.length]));
   hash.update(JSON.stringify(view));
  }
  hash.update(JSON.stringify(prior));
 }
 return prior;
}

const malformed=[tick('-1',at(570)),tick('１２',at(570)),tick('12\n',at(570)),tick('1',day+'T09:30:00')];
const a=tick('001',at(570)),b=tick('2',at(570),11,3,'SELL'),c=tick('003',at(572),9,7,'NEUTRAL');
const later=tick('9',at(573),14,4,'XXX');
const dayTwo=tick('1',at(571,monday),8,4,'SELL');
const result=run([[],malformed,[b,a],[],[a,b,c],[b,c],[c,tick('4',at(571),9,2)],
                  [later],[later],[c],[dayTwo,later],[later],[dayTwo]]);
assert.equal(result.cvd,-4);
assert.equal(result.gap,false);
const aliases=run([[tick('01',at(570)),tick('1',at(571)),tick('01',at(572))],
                   [tick('1',at(575)),tick('02',at(570))]]);
assert.equal(aliases.gap,true);
const t=Array.from({length:405},(_,i)=>tick(String(huge+BigInt(i)),at(535+i),
  80+i%9,(i%11)+0.25,['BUY','SELL','NEUTRAL'][i%3]));
const trimmed=run([t.slice().reverse(),[t.at(-1),tick(String(huge+405n),at(537),80,2,'SELL')]]);
assert.equal(trimmed.bars.length,390);
run([[tick('00','0001-00-00 00:00:00tail'),tick('1','0001-00-00 00:00:01')],
     [tick('1','0001-00-00 00:00:01'),tick('2','0001-00-00 00:00:10',0,3.2,'SELL')]]);

let seed=1234567;
const random=()=>seed=(Math.imul(seed,1664525)+1013904223)>>>0;
for(let trial=0;trial<20;trial++){
 const series=[],windows=[];
 for(let i=0;i<105;i++){
  const time=at(570+random()%40,trial%2?day:monday);
  const seq=String(huge+BigInt(i)).padStart(92+i%3,'0');
  series.push(tick(seq,time+(i%7===0?'.099':''),1+(random()%11)/4,(random()%120)/7,['BUY','SELL','NEUTRAL'][random()%3]));
 }
 for(let e=1;e<100;e+=4){
  const window=series.slice(Math.max(0,e-(random()%15)),e);
  if(window.length)window.push(window[random()%window.length]);
  if(random()%2)window.reverse();
  windows.push(window);
 }
 run(windows);
}
const digest=hash.digest('hex');
assert.equal(digest,'12b2675c508240ea21dc5ee4277958d68a6819a1344032b06005b76a18cff7e1');
console.log(count,'snapshot transitions match V1 for cumulative volume, minute footprints and chart geometry');

if(process.argv.includes('--benchmark')){
 assert.ok(legacy,'set NAS_MARKET_V1_REFERENCE to the V1 checkout');
 const trades=Array.from({length:390*24},(_,i)=>tick(String(10n**19n+BigInt(i)),
  at(570+Math.floor(i/24)),87+(i%11)*.002,i%300+10,['BUY','SELL','NEUTRAL'][i%3]));
 const batches=[];
 for(let i=24;i<=trades.length;i+=24)batches.push(trades.slice(Math.max(0,i-200),i).reverse());
 const runOld=fn=>()=>batches.reduce((state,rows)=>fn(state,rows),null);
 const runPanel=()=>{const merge=native.createMarketFlow(); let state=null; for(const b of batches)state=merge(b); return state;};
 const paths=[['v1',runOld(legacy.mergeFlow)],['wasm_rehydrate',runOld(native.mergeFlow)],['wasm_panel',runPanel]];
 const expected=paths[0][1]();
 for(const [,fn] of paths)assert.deepEqual(fn(),expected);
 const ms=Object.fromEntries(paths.map(([key])=>[key,[]]));
 for(let i=0;i<9;i++){
  for(let offset=0;offset<paths.length;offset++){
   const [key,fn]=paths[(i+offset)%paths.length],start=performance.now();
   fn();ms[key].push(+(performance.now()-start).toFixed(3));
  }
 }
 const medians=Object.fromEntries(Object.entries(ms).map(([k,v])=>[k,v.toSorted((a,b)=>a-b)[4]]));
 console.log(JSON.stringify({trades:trades.length,snapshots:batches.length,ms,medians}));
}
