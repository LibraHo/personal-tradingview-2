import assert from 'node:assert/strict';
import {loadFrozenTS,loadTS} from './test-load-ts.mjs';

const core=await loadTS('drawingTools');
const root=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
if(root){
 const old=await loadFrozenTS(root,'drawingTools');
 let count=0;
 const line=(axis,first,last)=>({id:'test',axis,points:[first,last]});
 for(const times of [[],[0],[10,80],[1,6,10,20,20,31],[0,30,70,90,138]]){
  for(const start of [-3,0,1,9,10,15,19.8,20,21,30.5,55,80,90,143,NaN]){
   for(const end of [1,start,20,55,143]){
    const fixture=line('horizontal',{time:start,price:10},{time:end,price:10});
    function run(api){
     const calls=[];
     const label=api.measureLabel(fixture,times,v=>{calls.push(v);return '时间 '+v});
     return [label,calls];
    }
    assert.deepEqual(run(core),run(old));count++;
   }
  }
 }
 const prices=[NaN,Infinity,-Infinity,0,-0,.001,.9999,1,1.005,-.99,-2.01,2.675,25,1e22];
 for(const start of prices)for(const end of prices){
  const measure=line('vertical',{time:1,price:start},{time:1,price:end});
  const forbid=()=>assert.fail('time formatter called for vertical measure');
  assert.equal(core.measureLabel(measure,[],forbid),old.measureLabel(measure,[],forbid));count++;
  for(const levels of [undefined,[],[0,-0,.618,1,4.236,4.237,-1,Infinity,NaN,'0.5',null],[1,.5,.5,0]]){
   const fib={points:[{time:1,price:start},{time:2,price:end}],levels,
    levelColors:{'0':'#ff0000','0x1':'#334455','4.236':'#334499','Infinity':'#113355'},color:'#4488ff'};
   assert.deepEqual(core.fibPrices(fib),old.fibPrices(fib));count++;
  }
 }
 console.log(count+' drawing measurements, callback sequences and Fibonacci projections matched frozen V1');
}

const times=Array.from({length:200_000},(_,i)=>i*60);
let reads=0;
const watched=new Proxy(times,{get(target,k){if(k!=='length')reads++;return target[k]}});
const line={axis:'horizontal',points:[{time:30,price:1},{time:5999999,price:1}]};
const label=core.measureLabel(line,watched,String);
assert.match(label,/相隔 99999 根 K 线/);
assert.ok(reads<52,'expected logarithmic lookup, read '+reads+' slots');

const longTimeline=new Proxy({length:2**32-1},{get:(target,key)=>key==='length'?target.length:Number(key)*2});
assert.equal(core.measureLabel({axis:'horizontal',points:[{time:1},{time:(2**32-2)*2}]},longTimeline,String),
 '相隔 4294967293 根 K 线 · 2 → 8589934588');
