import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const current=await loadTS('tdxIndicators');
const ref=process.env.NAS_MARKET_V1_REFERENCE;
const old=ref && await loadFrozenTS(ref,'tdxIndicators');
const checksum=createHash('sha256');
let count=0;
for(const [name,spec] of Object.entries(current.graphCatalog)){
 if(name==='SUPER_CHIEF')continue; // V2 only, covered by test-super-chief.mjs
 const period=spec.period||'1d',symbol=spec.market==='US'?'US.AAPL':'SH.600000';
 const slots=period==='60m'?[37800,41400,50400,54000]:period==='120m'?[41400,54000]:[54000];
 for(const size of [0,1,2,47,257])for(const style of ['flat','mixed','gaps']){
  const bars=Array.from({length:size},(_,i)=>{
   const c=style==='flat'?1:100+Math.sin(i*.47)*17-i*.03,session=Math.floor(i/slots.length);
   const volume=style==='gaps'&&i%23===5?null:i%9*197,turnover=i%5?volume*c:null;
   return {time:Date.UTC(2025,0,1)/1000-28800+(Math.floor(session/5)*7+session%5)*86400+slots[i%slots.length],symbol,period,
    open:c-.4,high:c+.7,low:c-.9,close:c,volume,turnover,adjustment:'none',provider:'opend',
    fields:{chip_winner_95:(i%11)/10,chip_cost_85:c*(1+.05*Math.sin(i/7))}};
  });
  function evaluate(module){
   try{return {lines:module.computeTdx(bars,name)}}catch(err){return {error:String(err)}}
  }
  const actual=evaluate(current);
  if(old)assert.deepEqual(actual,evaluate(old),[name,size,style].join(' '));
  if(actual.error && style!=='gaps') throw Error(name+' '+actual.error);
  checksum.update(JSON.stringify(actual,(_,v)=>typeof v==='number'&&(!Number.isFinite(v)||Object.is(-0,v))?(Object.is(v,-0)?'-0':String(v)):v));
  count++;
 }
}
const digest=checksum.digest('hex');
assert.equal(digest,'0f25e02a70d52ba0d80fe2202a87d7361fd7f3256ee104dc5255409d9bf59aca');
console.log(count,'V1 TongdaXin browser graph results',digest);
