import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {loadTS} from './test-load-ts.mjs';

const {installSlotUpdates}=await loadTS('timeSlotUpdates');
const module=await WebAssembly.compile(await readFile(new URL('./src/wasm/candles.wasm',import.meta.url)));
const engine=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports;
const chart={},axis={
 createConverterToInternalObj:()=>t=>Number(t),
 preprocessData(){},
 fillWeightsForPoints(){},
};
installSlotUpdates(chart,engine,axis,t=>t,true,()=>{});
const layer=chart._private__dataLayer;
const source=(callback=undefined)=>({
 _internal_seriesType:()=>callback?'Custom':'Line',
 _internal_customSeriesPlotValuesBuilder:()=>callback,
 _internal_customSeriesWhitespaceCheck:()=>undefined,
 _internal_isConflationEnabled:()=>false,
});
const candles=source(),study=source();
const set=(series,data)=>layer._internal_setSeriesData(series,data);
const update=(time,value,historical=false)=>layer._internal_updateSeriesData(candles,{time,value},historical);
const times=()=>layer._private__sortedTimePoints.map(slot=>slot.time);
const points=series=>layer._private__seriesRowsBySeries.get(series).map(r=>[r._internal_index,r._internal_value[3]]);
const marker={tag:'A'};
set(candles,[{time:'10',value:3},{time:'30',value:4},{time:'50'}]);
set(study,[{time:20,value:7},{time:30,value:8},{time:60,value:9}]);
assert.deepEqual(times(),[10,20,30,50,60]);
assert.deepEqual(points(candles),[[0,3],[2,4]]);
const response=set(candles,[{time:10,value:1},{time:20,value:2,customValues:marker},{time:40},{time:60,value:6}]);
assert.deepEqual(times(),[10,20,30,40,60]);
assert.equal(response._internal_timeScale._internal_firstChangedPointIndex,3);
assert.equal(response._internal_timeScale._internal_baseIndex,4);
assert.equal(layer._private__pointDataByTimePoint.has(50),false);
assert.equal(layer._private__seriesRowsBySeries.get(candles)[1]._internal_customValues,marker);
assert.deepEqual(points(study),[[1,7],[2,8],[4,9]]);
update(20,22,true);
assert.deepEqual(points(candles),[[0,1],[1,22],[4,6]]);
assert.throws(()=>update(33,8,true),/non-existing/);
assert.throws(()=>update(20,8),/oldest/);
update(60,66);
update(70,71);
update(70,undefined);
assert.deepEqual(points(candles),[[0,1],[1,22],[4,66]]);
assert.deepEqual(times(),[10,20,30,40,60,70]);
update(70,72);
layer._internal_popSeriesData(candles,2);
assert.deepEqual(times(),[10,20,30,40,60]);
layer._internal_removeSeries(study);
assert.deepEqual(times(),[10,20,40]);
assert.deepEqual(points(candles),[[0,1],[1,22]]);
set(candles,[{time:10,value:101},{time:20,value:102},{time:40,value:103}]);
// A new series adds a point inside an unchanged timeline. The replaced
// candle rows must shift, not the original detached objects.
const mid=source();
layer._internal_updateSeriesData(mid,{time:15,value:99},false);
assert.deepEqual(points(candles),[[0,101],[2,102],[3,103]]);
layer._internal_removeSeries(mid);
set(study,[{time:20,value:200}]);
layer._internal_removeSeries(candles);
assert.deepEqual(times(),[20]);
assert.deepEqual(points(study),[[0,200]]);
// A user plot may synchronously replace another series during conversion.
let changed=false;
const custom=source(row=>{
 if(!changed){changed=true;set(study,[{time:20,value:201},{time:25,value:202}])}
 return [row.value];
});
set(custom,[{time:15,value:4},{time:30,value:5}]);
assert.deepEqual(times(),[15,20,25,30]);
assert.deepEqual(points(custom),[[0,4],[3,5]]);
layer._internal_removeSeries(custom);
assert.deepEqual(times(),[20,25]);
const empty=layer._internal_removeSeries(study);
assert.equal(empty._internal_timeScale._internal_baseIndex,null);
assert.deepEqual(times(),[]);
