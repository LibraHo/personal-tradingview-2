import assert from 'node:assert/strict';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const {compute}=await loadTS('indicators');
const {standardDefaults}=await loadTS('indicatorParameterModel');
const ref=process.env.NAS_MARKET_V1_REFERENCE || process.env.NAS_MARKET_V1_TRADE_REFERENCE;
const old=ref && await loadFrozenTS(ref,'indicators');
const bars=Array.from({length:44},(_,i)=>{
 const close=i%7+25+i*.25;
 return {time:i,open:close-.5,high:close+1,low:close-1,close,volume:i%5+1,
  trade_date:String(i>>3),session_date:String(i>>2)};
});
const run=(name,params={})=>compute(bars,name,JSON.stringify(params));
for(const name of ['VOLUME','BOLL']){
 const line=name==='VOLUME'?'average':'mid';
 assert.equal(standardDefaults[name].period,20);
 assert.equal(run(name)[line].findIndex(n=>n!==null),13);
 assert.equal(run(name,standardDefaults[name])[line].findIndex(n=>n!==null),19);
}
assert.deepEqual(run('MACD',{fast:0,slow:'',signal:'bad'}),run('MACD'));
assert.deepEqual(run('BBI',{periods:[-3,0,2]}),run('BBI',{periods:[1,1,2]}));
assert.deepEqual(run('ATR',{multiplier:0}),run('ATR',{multiplier:2}));
assert.deepEqual(run('VWAP',{reset:'unknown'}),run('VWAP',{reset:'session'}));
assert.notDeepEqual(run('VWAP',{reset:'day'}),run('VWAP',{reset:'never'}));
assert.deepEqual(run('VWAP',{reset:'day'}).main[8],bars[8].close);
let comparisons=0;
if(old){
 for(const name of ['BBI','MACD','BOLL','VOLUME','ATR','DMI','RSI','VWAP']){
  const cases=[{},standardDefaults[name],{period:-2,multiplier:-1,stddev:-1},{period:'4',signal:0,fast:'3'},{period:0}];
  if(name==='BBI')cases.push({periods:[-2,0,1,'12']},{periods:[null,'bad']},{periods:[]});
  if(name==='VWAP')cases.push({reset:'day'},{reset:'never'},{reset:null});
  for(const params of cases){
   assert.deepEqual(run(name,params),old.compute(bars,name,JSON.stringify(params)),name+' '+JSON.stringify(params));
   comparisons++;
  }
 }
}
console.log('Legacy periods, MACD, BBI and VWAP reset rules passed. V1 comparisons',comparisons);
