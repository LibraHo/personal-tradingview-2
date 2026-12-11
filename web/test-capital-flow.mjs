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
