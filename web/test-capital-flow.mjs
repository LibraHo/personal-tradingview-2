import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {projectCapital,capitalDefaults,capitalLines}=await loadTS('capitalFlow');
const t=Date.parse('2026-11-27T14:30:00Z')/1000;
const bar=(time,label='start',date='2026-11-27')=>({time,bar_label:label,trade_date:date,session:'regular'});
const point=(time,value)=>({time,trade_date:'2026-11-27',values:{'主力':value}});
const source={cycle:'intraday',points:[point(t,0),point(t+60,10),point(t+240,40),point(t+300,50)]};
assert.deepEqual(projectCapital([bar(t),bar(t+300)],source,'5m','CAPITAL_FLOW',{}).主力,[40,50]);
assert.deepEqual(projectCapital([bar(t+300,'end')],source,'5m','CAPITAL_FLOW',{}).主力,[50]);
assert.deepEqual(projectCapital([bar(t),bar(t+300)],source,'5m','CAPITAL_FLOW',{display:'delta'}).主力,[40,10]);
assert.equal(projectCapital([bar(t+86400,'start','2026-11-28')],source,'5m','CAPITAL_FLOW',{}).主力[0],null);
assert.equal(capitalDefaults('CLASSIFIED_VWAP','US.AAPL').large,200000);
assert.equal(capitalDefaults('CLASSIFIED_VWAP','SH.600519').large,1000000);
assert.ok(capitalLines('CLASSIFIED_VWAP').includes('小单'));
assert.deepEqual(projectCapital([bar(t+60,'end')],{cycle:'intraday',points:[{...point(t,10),values:{'全部':10}},{...point(t+60,20),values:{'全部':20}}]},'1m','CLASSIFIED_VWAP',{}).全部,[10]);
assert.deepEqual(projectCapital([bar(t-9.5*3600,'date')],{...source,cycle:'day',points:[point(t,50)]},'240m','CAPITAL_FLOW',{}).主力,[50]);
assert.equal(projectCapital([bar(t,'date','2025-12-01')],{cycle:'day',points:[{time:t,trade_date:'2025-12-02',values:{'主力':100}}]},'1mo','CAPITAL_FLOW',{}).主力[0],null);
const dailyVwap={cycle:'intraday',points:[],daily_points:[
 {time:t-86400,trade_date:'2026-11-26',values:{'全部':100},weights:{'全部':{amount:1000,volume:10}}},
 {time:t,trade_date:'2026-11-27',values:{'全部':200},weights:{'全部':{amount:6000,volume:30}}}
]};
assert.deepEqual(projectCapital([bar(t,'date')],dailyVwap,'1d','CLASSIFIED_VWAP',{lines:['全部']}).全部,[200]);
assert.deepEqual(projectCapital([bar(t,'date')],dailyVwap,'1w','CLASSIFIED_VWAP',{lines:['全部']}).全部,[175]);
console.log('capital flow projection and defaults passed');

// Cross the month and week boundaries, with unsorted, repeated timestamps and missing fields.
const {createHash}=await import('node:crypto');
const {readFileSync}=await import('node:fs');
const {resolve}=await import('node:path');
const ts=(await import('typescript')).default;
const reference=process.env.NAS_MARKET_V1_REFERENCE;
let old;
if(reference){
 const src=readFileSync(resolve(reference,'web/src/capitalFlow.ts'),'utf8');
 const js=ts.transpileModule(src,{compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}}).outputText;
 old=(await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'))).projectCapital;
}
const all=['整体','主力','特大单','大单','中单','小单','全部'];
const points=[],candles=[];
for(let day=0;day<13;day++){
 const midnight=Date.UTC(2026,10,26+day)/1000,date=new Date(midnight*1000).toISOString().slice(0,10);
 for(let m=0;m<35;m++){
  const time=midnight+(570+m)*60,k=day*35+m;
  const values=Object.fromEntries(all.map((l,i)=>[l,(k+i)%13===0?null:(k+i)%5===0?0:(k-i)*.0625]));
  const weights=Object.fromEntries(all.filter((_,i)=>(k+i)%7!==0).map((l,i)=>[l,{amount:k+i+.25,volume:(k+i)%9}]));
  points.push({time,trade_date:date,values,weights});
  if(m%11===0)points.push({time,trade_date:date,values:{主力:2,全部:1}});
  candles.push({time,trade_date:date,session:m%8===0?'pre':'regular'});
 }
}
const data={points:points.slice().reverse(),daily_points:points.filter((_,i)=>i%5===0).reverse(),cycle:'intraday'};
const hash=createHash('sha256');let count=0;
for(const period of ['1m','5m','60m','240m','1d','1w','1mo']){
 for(const firstLabel of ['start','end','date']){
  const bars=candles.map((c,i)=>({...c,bar_label:i%9===1?'end':firstLabel}));
  for(const name of ['CLASSIFIED_VWAP','CAPITAL_FLOW']){
   for(const params of [{},{display:'delta'},{lines:[]},{lines:['小单','主力','小单'],display:'delta'}]){
    const result=projectCapital(bars,data,period,name,params);
    if(old)assert.deepEqual(result,old(bars,data,period,name,params),[period,name,firstLabel,JSON.stringify(params)].join('/'));
    hash.update(JSON.stringify(result));count++;
   }
  }
 }
}
const digest=hash.digest('hex');
console.log(count,'fund flow and VWAP candle projections',digest);
assert.equal(digest,'e0e61f455a2bf3de9027d3fc2dd1ff4722acc185e25290dc4abf646e7899461d');
