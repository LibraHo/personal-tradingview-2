import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {calculate,defaults:o,timing,trial}=await loadTS('enhancedMacd');
const {macd}=await loadTS('indicatorMath');
const closeEnough=(a,b)=>assert.ok(Math.abs(a-b)<1e-9,a+' != '+b);
const bars=Array.from({length:390},(_,i)=>{
  const time=Date.UTC(2026,11,7+Math.floor(i/78),14,30)/1000+300*(i%78);
  const close=100+Math.sin(i/8)*1.7+Math.sin(i*1.5)*1.4+Math.cos(i/31);
  return {time,close,open:close-.1,high:close+.25,low:close-.25,volume:100,session:'regular'};
});
const {rows,events}=calculate(bars,o,true,Infinity);
const prices=[];
for(const [i,r] of rows.entries()){
  const exp=macd([...prices,r.bar.close],12,26,9);
  closeEnough(r.live.dif,exp.macd.at(-1));
  closeEnough(r.live.dea,exp.signal.at(-1));
  closeEnough(r.live.h,exp.hist.at(-1));
  if(i>=6)closeEnough(trial(r.live.critical,rows[i-1].confirmed,o).h,0);
  if(r.settled){
    prices.push(r.bar.close);closeEnough(r.confirmed.h,r.live.h);
  }else assert.equal(r.confirmed,rows[i-1]?.confirmed??null);
}
assert.equal(prices.length,65);
for(const n of [1,6,17,100,181,310]){
 const prefix=calculate(bars.slice(0,n),o,true,Infinity);
 assert.deepEqual(prefix.rows,rows.slice(0,n));
 assert.deepEqual(prefix.events,events.filter(e=>e.i<n));
}
for(const e of events)if(e.peak!==undefined)assert.equal(e.i-e.peak,e.big?12:2);
for(const pattern of ['撤销','折返','确认','背离','试算','钝化'])assert.ok(events.some(e=>e.label.includes(pattern)),pattern);
const early=calculate(bars.slice(0,6),o,true,bars[5].time+299);
assert.equal(early.rows.at(-1).confirmed,null);
assert.equal(timing({...bars[5],time:bars[5].time+300,bar_label:'end'},o,true).finish,rows[5].end);
for(const hour of [1,5]){
 const time=Date.UTC(2026,11,7,hour,hour===1?30:0)/1000;
 assert.equal(timing({time},o,false).finish,time+1800);
}
console.log('PASS',rows.length,'previews,',prices.length,'closes,',events.length,'events, prefix replay, critical price and session boundaries');
