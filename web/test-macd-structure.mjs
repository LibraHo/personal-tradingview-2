import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {macdStructure,macdCross}=await loadTS('macdStructure');

function check(prices,dif,hist,expected,strict=false){
 for(const side of ['top','bottom']){
  const sign=side==='top'?1:-1;
  const bars=prices.map(close=>({close:200+sign*close}));
  const values=dif.map(value=>value===null?null:sign*value);
  const histogram=hist.map(value=>sign*value);
  const events=expected.map(([index,state])=>({index,side,state}));
  for(let count=1;count<=prices.length;count++){
   assert.deepEqual(macdStructure(bars.slice(0,count),values.slice(0,count),histogram.slice(0,count),strict),events.filter(event=>event.index<count));
  }
 }
}
const prices=[100,120,125,100,99,126,128,127];
const dif=[-1,15,18,-3,-4,9,14,13];
const hist=[-1,3,1,-3,-2,1,2,1];
check(prices,dif,hist,[[6,'dull'],[7,'formed']]);
check(prices,[...dif.slice(0,7),19],hist,[[6,'dull'],[7,'cleared']]);
check(prices,[...dif.slice(0,5),18,19,20],hist,[]);
check([100,120,125,100,99,122,123,124],dif,hist,[]);
check(prices,[...dif.slice(0,6),14.98,14.90],hist,[[6,'dull']]);
check(prices,[...dif.slice(0,4),null,...dif.slice(5)],hist,[]);
// Two successive dips and recoveries within a single histogram wave.
check([...prices,130,126,129,132],[...dif,15,14,16,19],[...hist,1,1,1,1],
 [[6,'dull'],[7,'formed'],[8,'dull'],[9,'formed'],[10,'dull'],[11,'cleared']]);
// Strict chart mode needs a fresh price extreme and two consecutive turns.
// Mirror each input and replay every prefix to catch premature confirmation.
check([...prices,126,131,127,125],[...dif,12,15,14,13],[...hist,1,1,1,1],[[6,'dull'],[8,'formed']],true);
check([...prices,127,126,125],[...dif,13,12,11],[...hist,1,1,1],[[6,'dull'],[10,'formed']],true);
check([...prices,131,129,128],[...dif,12,11,10],[...hist,1,1,1],[[6,'dull'],[10,'formed']],true);
check([...prices,126],[...dif,12],[...hist,-1],[[6,'dull'],[8,'formed']],true);
check([...prices,126],[...dif,12],[...hist.slice(0,-1),-1,-2],[[6,'dull'],[7,'cleared']],true);
check([...prices,126],[...dif,null],[...hist,1],[[6,'dull']],true);
check([...prices.slice(0,5),131,128,129],dif,hist,[],true);
check(prices,[...dif.slice(0,6),18,16],hist,[],true);
assert.deepEqual(macdStructure([...prices,126].map(close=>({close})),[...dif,12],[...hist,1],true,8),
 [{index:6,side:'top',state:'dull'}],'unfinished last candle cannot confirm');
// The third wave clears the adjacent DIF peak, while the older peak still qualifies.
check([90,125,128,100,95,112,118,97,100,129,130,133,134],
 [-1,25,30,-4,-3,15,18,-1,-1,15,16,19,17],
 [-1,1,1,-1,-1,1,1,-1,-1,1,1,1,1],[[10,'dull'],[12,'formed']]);
// Clearing an older price extreme while staying inside the adjacent wave is not a breakout.
check([90,125,128,100,95,135,138,97,100,129,130,138],
 [-1,25,30,-4,-3,32,34,-1,-1,15,16,19],
 [-1,1,1,-1,-1,1,1,-1,-1,1,1,1],[]);
// In the author's precision example 106 to 102 is flat. A change to 99 is a turn.
check([...prices,126],[-1,115,120,-3,-4,105,106,102,99],[...hist,1],[[6,'dull'],[8,'formed']]);
// A first opposite histogram with flat rounded DIF expires the old candidate.
// It must not confirm a structure several bars into another wave.
check([...prices,124],[-1,115,120,-3,-4,105,106,102,99],[...hist.slice(0,-1),-1,-2],
 [[6,'dull'],[7,'cleared']]);
// A real turn on the crossover bar still confirms the outgoing structure.
check(prices,dif,[...hist.slice(0,-1),-1],[[6,'dull'],[7,'formed']]);
assert.deepEqual([-2,0,1,2,-1].map((_,i)=>macdCross([-2,0,1,2,-1],i)),['','','金叉','','死叉']);
console.log('PASS mirrored peaks, one- and two-wave references, repeated episodes, minimum bars, precision, gaps and prefix stability.');

const {macdDivergences}=await loadTS('macdStructure');
for(const [side,sign] of [['top',1],['bottom',-1]]){
 const bars=[1,2,6,3,1,2,8,2,1].map(v=>({high:50+sign*v+1,low:50+sign*v-1}));
 const values=[0,1,5,2,0,1,4,2,0].map(v=>sign*v);
 const event={index:8,side,state:'divergence'};
 for(let n=1;n<=9;n++)assert.deepEqual(macdDivergences(bars.slice(0,n),values.slice(0,n)),n<9?[]:[event]);
 const equal=[...values];equal[6]=values[2];
 assert.deepEqual(macdDivergences(bars,equal),[]);
 const gap=[...values];gap[4]=null;
 assert.deepEqual(macdDivergences(bars,gap),[]);
}
console.log('PASS regular bullish/bearish divergence, equal peaks, missing DIF and signal timing.');

const {createHash}=await import('node:crypto');
const digest=createHash('sha256');
let baseline;
if(process.env.NAS_MARKET_V1_REFERENCE){
 const {readFileSync}=await import('node:fs');
 const {join}=await import('node:path');
 const {default:ts}=await import('typescript');
 const raw=readFileSync(join(process.env.NAS_MARKET_V1_REFERENCE,'web/src/macdStructure.ts'),'utf8');
 const js=ts.transpileModule(raw,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
 baseline=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
}
const rust=await loadTS('macdStructure');
let seed=8129;
const next=()=>((seed=(Math.imul(seed,1664525)+1013904223)>>>0)>>>8);
for(let run=0;run<96;run++){
 const count=20+next()%240;
 const bars=Array.from({length:count},()=>({close:next()%300-150,high:next()%300,low:-(next()%300)}));
 const d=bars.map(()=>((next()%200)-100)*10**(run%12-5));
 const h=bars.map(()=>next()%7-3);
 if(run%4===0)d[4]=null;
 if(run%5===0)d[9]=Number.MIN_VALUE;
 if(run%6===0)h[11]=Infinity;
 if(run%7===0)h.splice(17);
 for(const [name,args] of [['macdStructure',[bars,d,h]],['macdDivergences',[bars,d]],['macdNearCross',[h]]]){
  const actual=rust[name](...args);
  const expected=baseline?baseline[name](...args):actual;
  assert.deepEqual(actual,expected,name);
  digest.update(JSON.stringify(expected)+'\n');
 }
}
assert.equal(digest.digest('hex'),'17bd838eea523c6267e20941d1159b0a59141080e59b1902b9cd2e9a5eaa34ad');
console.log('288 MACD event sequences match V1');
