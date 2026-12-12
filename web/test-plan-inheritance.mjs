import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {newPlanCondition}=await loadTS('tradePlanAnalysis');
const chart=(name,params)=>({name,params:JSON.stringify(params)});
const params=(source,data)=>newPlanCondition(source,'5m',false,[chart(source,data)]).params;
assert.equal(params('SMA',{period:0,periods:[11,20]}).period,0);
assert.equal(params('SMA',{periods:[11,20]}).period,20);
assert.equal(params('EMA',{periods:[11,'20']}).period,11);
assert.equal(params('EMA',{periods:[null,17]}).period,20);
assert.equal(params('EMA',{periods:'1120'}).period,20);
assert.throws(()=>params('EMA',{periods:true}),TypeError);
assert.equal(params('VWAP',{reset:''}).reset,'');
assert.deepEqual(params('BOLL',{stddev:0,period:null,other:2}),{period:20,stddev:0});
assert.deepEqual(params('BBI',{periods:[1,2,3]}),{periods:[1,2,3]});
const six=newPlanCondition('SIXPULSE','1d',true,[chart('SIXPULSE_SIGNAL',{fast:6}),chart('SIXPULSE',{fast:7})]);
assert.equal(six.params.fast,6);
assert.equal(six.signal,'greens');
assert.equal(six.threshold,3);
const defaults=params('SIXPULSE',{});
for(const invalid of [{slow:6},{mtmSlow:5},{rsiFast:13},{bbi1:null},{signal:'4'},{smoothD:1.1},{lwrPeriod:2001}]){
 assert.deepEqual(params('SIXPULSE',{fast:6,...invalid}),defaults);
}
assert.deepEqual(newPlanCondition('SIXPULSE','5m',false,[{name:'SIXPULSE_SIGNAL',params:'{'}]).params,defaults);
