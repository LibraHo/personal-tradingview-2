import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {standardDefaults,fields,editableParameters,numberEdit,periodEdit,advancedForm,toggleVote}=
 await loadTS('indicatorParameterModel');

assert.deepEqual(standardDefaults.EMA.periods,[5,10,20]);
assert.deepEqual(standardDefaults.MACD,{fast:12,slow:26,signal:9});
assert.deepEqual(editableParameters('broken'),{});
assert.equal(fields.stddev.max,100);
assert.equal(fields.stddev.step,0.1);
assert.equal(numberEdit('BOLL','stddev','1.25',{}).value,1.25);
assert.equal(numberEdit('ATR','multiplier','101',{}).value,101);
for(const bad of ['','0','-2','2.25','2001','1e999']){
 assert.ok(numberEdit('RSI','period',bad,{}).error);
}
assert.equal(numberEdit('RSI','period','2000',{}).value,2000);
assert.match(numberEdit('MACD','fast','26',standardDefaults.MACD).error,/慢线周期/);
assert.match(numberEdit('MACD','slow','11',standardDefaults.MACD).error,/慢线周期/);
assert.equal(numberEdit('MACD','signal','11',standardDefaults.MACD).value,11);

const legacy={period:10,extra:{retain:true}};
assert.deepEqual(JSON.parse(periodEdit('  20，5,20  10 ',legacy).params),{periods:[20,5,10],extra:legacy.extra});
assert.equal(legacy.period,10);
for(const bad of ['','2001','1.5','-1','1x',Array(13).fill(1)])assert.ok(periodEdit(bad,legacy).error);
const advanced=advancedForm('MSIGM8',[
 {key:'fast',label:'快线',value:12},{key:'bufferRate',label:'缓冲',value:.0003,min:0,max:1,step:.0001}
],{bufferRate:0});
assert.equal(advanced.fields[0].max,2000);
assert.equal(advanced.fields[1].min,0);
assert.equal(advanced.customized,true);
assert.deepEqual(toggleVote({enabled:['MACD','RSI'],enter:1,leave:2},'LWR').value,
 {enabled:['MACD','RSI','LWR'],enterReds:1,exitGreens:3});
assert.deepEqual(toggleVote({enabled:['MACD','RSI'],enter:2,leave:2},'RSI').value,
 {enabled:['MACD'],enterReds:1,exitGreens:1});
assert.match(toggleVote({enabled:['MACD'],enter:1,leave:1},'MACD').error,/保留/);
