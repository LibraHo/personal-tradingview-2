import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {loadTS,loadFrozenTS} from './test-load-ts.mjs';

const root=process.env.NAS_MARKET_V1_REFERENCE||process.env.NAS_MARKET_V1_TRADE_REFERENCE;
const old=root&&await loadFrozenTS(root,'tradePlanAnalysis'),current=await loadTS('tradePlanAnalysis');
const hash=createHash('sha256');
let count=0;
function run(module,name,args){
 try{
  const result=module[name](...args);
  // The browser allocates independent random IDs. Preserve field order in persisted plan JSON.
  return JSON.stringify(result,(key,v)=>key==='id'&&typeof v==='string'&&/^[0-9a-f]{32}$/.test(v)?'<id>':v);
 }catch(error){return [error.name,error.message]}
}
function check(name,...args){
 const actual=run(current,name,args);
 if(old)assert.deepEqual(actual,run(old,name,args),name+' '+JSON.stringify(args));
 hash.update(JSON.stringify(actual));count++;
}
for(const source of Object.keys(current.planSources)){
 if(source==='CHANLUN'){
  const {createScanner}=await loadTS('scanPanelModel');
  for(const exit of [false,true]){
   const c=current.newPlanCondition(source,'30m',exit,[]);
   assert.equal(c.signal,exit?'S2':'B2');
   assert.deepEqual(c.params,{});
   assert.match(current.conditionLabel(c),/缠论/);
   for(const signal of ['B1','B2','B2S','B3','S1','S2','S2S','S3','B1_LOCKED','B2_LOCKED','B2S_LOCKED','B3_LOCKED','S1_LOCKED','S2_LOCKED','S2S_LOCKED','S3_LOCKED','DIV_TOP_LOCKED','DIV_BOTTOM_LOCKED','TREND_TOP_LOCKED','TREND_BOTTOM_LOCKED','RANGE_TOP_LOCKED','RANGE_BOTTOM_LOCKED']){
    assert.match(current.conditionLabel({...c,signal}),signal.endsWith('_LOCKED')?/锁定/:/候选/);
    const watch=createScanner().tradeWatch({conditions:{join:'all',items:[{...c,signal}]}});
    assert.equal(watch.rules[0].left.line,signal);
    if(signal.endsWith('_LOCKED')){
     const liveWatch=createScanner().tradeWatch({conditions:{join:'all',items:[{...c,signal,confirmation:'live'}]}});
     assert.equal(liveWatch.live,false);
    }
    assert.equal(watch.rules[0].op,'gte');assert.equal(watch.rules[0].right.value,1);
   }
  }
  continue;
 }
 for(const period of ['1m','120m','1d','1mo']){
  for(const exit of [true,false]){
   for(const raw of ['{}','bad','null','[]','{"period":0,"stddev":0,"slow":27,"reset":""}','{"periods":[3,20,50]}',
    '{"periods":[12,7]}','{"periods":true}','{"periods":"20"}','{"rsiFast":13,"rsiSlow":12}']){
    const indicators=[{name:'OTHER',params:'{}'},{name:source==='SIXPULSE'?'SIXPULSE_SIGNAL':source,params:raw},{name:source,params:'{"period":40}'}];
    check('newPlanCondition',source,period,exit,indicators);
    if(source==='SIXPULSE')check('newPlanDetails',period,exit?'extended':'regular',indicators);
   }
   for(const line of ['main','upper','lower','mid']){
    for(const params of [{},{period:0},{period:'13'},{time1:14,price1:.051,time2:40,price2:1e-7}]){
     check('conditionLabel',{source,period,params,line,threshold:6,signal:source==='SIXPULSE'?(exit?'greens':'reds'):source==='MACD'?(exit?'bearish':'bullish'):(exit?'below':'above')});
    }
   }
  }
 }
}
for(const time1 of [null,0,1.5,1,Infinity,'25']){
 for(const time2 of [1,2,8640000000000,8640000000001,NaN]){
  for(const price of [0,1,1e-9,'2',Infinity]){
   for(const extra of [false,true])check('validTrendAnchors',{time1,price1:price,time2,price2:30,...(extra?{extra:true}:{})});
  }
 }
}
const digest=hash.digest('hex');
assert.equal(digest,'93e3bf6f8060e5bebe104436ec00e0ea4f4f09f8ba973c2ae088bb969af84aef');
console.log(count+' plan draft and label comparisons, SHA-256 '+digest);
