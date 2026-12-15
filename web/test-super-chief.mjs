import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {computeTdx}=await loadTS('tdxIndicators');
const run=bars=>computeTdx(bars,'SUPER_CHIEF');
const bars=Array.from({length:600},(_,i)=>{
 const close=25+10*Math.sin(i/11)+Math.sin(i/2);
 return {symbol:'SZ.000001',time:i,open:close-.2,high:close+.5,low:close-.6,close,volume:i%40===0?200:100};
});
const lines=run(bars);
for(const [key,values] of Object.entries(run(bars.slice(0,305)))){
 assert.deepEqual(values,lines[key].slice(0,305),key);
}
const flat=run(bars.map(b=>({...b,open:1,close:1,high:1,low:1})));
assert.ok(Object.values(flat).flat().every(v=>v===null||v===0));
assert.ok(run(bars.map(b=>({...b,volume:null}))).大资金进场.every(v=>v===null));
assert.ok(!('超级主力建仓' in lines));
const smooth=(last,x,a)=>last===undefined?x:last+a*(x-last);
let fast,trend,k,d,momentum,lastEntry=-20,lastExit=-20;
for(const [i,b] of bars.entries()){
 const position=(n,x)=>{
  const window=bars.slice(i+1-n,i+1),low=Math.min(...window.map(r=>r.low));
  return (x-low)/(Math.max(...window.map(r=>r.high))-low)*100;
 };
 if(i<33){assert.equal(lines.快线[i],null);continue}
 fast=smooth(fast,position(34,(2*b.close+b.high+b.low)/4),2/9);
 trend=smooth(trend,fast,1/7);
 assert.ok(Math.abs(lines.机构趋势[i]-trend)<1e-10);
 if(i<54)continue;
 k=smooth(k,position(55,b.close),1/5);
 d=smooth(d,k,1/3);
 const prior=momentum;
 momentum=smooth(momentum,3*k-2*d,.5);
 assert.ok(Math.abs(lines.动量[i]-momentum)<1e-10);
 if(i===54)continue;
 const rate=(momentum-prior)/prior*100;
 if(momentum<=13&&rate>13&&i-lastEntry>10)lastEntry=i;
 if(momentum>=90&&rate!==0&&i-lastExit>10)lastExit=i;
 assert.equal(lines.主力进[i],Number(lastEntry===i));
 assert.equal(lines.分批减仓[i],Number(lastExit===i));
}
for(const key of ['主力进','分批减仓','大资金进场','高位箭头'])assert.ok(lines[key].includes(1),key);
console.log('SUPER_CHIEF trend, momentum, filters, gaps and prefix checks passed');
