import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {catalog,initial,importChart,lineOptions,newIndicatorSource,armState}=await loadTS('strategyEditor');

const draft=initial('US.AAPL','1d','regular');
assert.equal(draft.period,'60m');
assert.equal(draft.buy.conditions[0].op,'cross_above');
assert.equal(draft.sell.conditions[0].op,'cross_below');
assert.equal(draft.execution.max_executions,1);
assert.equal(initial('US.MSFT','15m','all').period,'15m');
assert.equal(catalog.maximum,8);
assert.throws(()=>importChart([{name:'CUSTOM'}]),/没有可引用/);
const imported=importChart([{name:'CUSTOM',params:'bad'},
 {name:'MACD',title:'快慢线',params:'{"fast":8,"slow":17}'},
 ...Array(8).fill({name:'BBI',params:'{}'}),{name:'ATR',params:'bad'}]);
assert.equal(imported.sources.length,8);
assert.deepEqual(imported.sources[0],{name:'MACD',id:'chart0',title:'快慢线',params:{fast:8,slow:17}});
assert.deepEqual(imported.buy,{join:'all',conditions:[]});
assert.deepEqual(imported.sell,imported.buy);
const python=newIndicatorSource('PYTHON','s1');
const options=lineOptions([imported.sources[0],python],['close','s1:差值','additional']);
assert.deepEqual(options.map(o=>o.value),['close','open','high','low','volume','chart0:macd','chart0:signal','chart0:hist','s1:差值','additional']);
assert.equal(options[5].label,'快慢线 · macd');
const accounts=[{acc_id:'123',trd_env:'SIMULATE'},{acc_id:'456',trd_env:'REAL'}];
const unlock={acc_id:'456',expires:123.5};
const state=(id,confirmed=true,busy=false,now=123)=>armState('example',id,accounts,unlock,confirmed,busy,now);
assert.equal(state('123').request.env,'SIMULATE');
assert.equal(state('456',false).request,null);
assert.equal(state('456',true,true).request,null);
assert.equal(state('456',true,false,123.5).locked,true);
assert.equal(state('456',true,false,123.5).request,null);
assert.equal(state('missing').request,null);
assert.equal(armState('example','456',accounts,{...unlock,acc_id:'999'},true,false,123).request,null);
assert.deepEqual(state('456').request,{id:'example',acc_id:'456',env:'REAL',confirm:'ARM STRATEGY'});
