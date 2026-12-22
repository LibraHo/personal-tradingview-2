import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {loadTS} from './test-load-ts.mjs';
const {catalog,operators,editor,operand,defaultRule,presetInput}=await loadTS('scannerEditor');
const formulas=JSON.parse(readFileSync(new URL('../app/tdx_formulas.json',import.meta.url))).indicators;
assert.equal(Object.keys(catalog).length,20+Object.keys(formulas).length);
for(const market of ['CN','US'])assert.ok(editor[market].names.includes('CHANLUN'));
assert.deepEqual(catalog.CHANLUN.lines,['B1','B2','B2S','B3','S1','S2','S2S','S3','B1_LOCKED','B2_LOCKED','B2S_LOCKED','B3_LOCKED','S1_LOCKED','S2_LOCKED','S2S_LOCKED','S3_LOCKED','DIV_TOP_LOCKED','DIV_BOTTOM_LOCKED','TREND_TOP_LOCKED','TREND_BOTTOM_LOCKED','RANGE_TOP_LOCKED','RANGE_BOTTOM_LOCKED']);
assert.equal(Object.keys(operators).length,12);
assert.deepEqual(Object.keys(operand('SIXPULSE').params).slice(0,5),['fast','slow','signal','kdjPeriod','smoothK']);
assert.deepEqual(defaultRule(),{left:operand('SIXPULSE'),op:'reach',right:operand('NUMBER')});
assert.equal(defaultRule().left.line,'REDS');
assert.equal(defaultRule().right.value,6);
const edit=defaultRule();
edit.left.params.fast=99;
assert.equal(defaultRule().left.params.fast,8);
assert.equal(operand('PRICE').line,'close');
assert.equal(operand('NUMBER').line,'');
assert.equal(presetInput('HALFDAY_RVOL').period,'120m');
assert.equal(presetInput('reach').formula,undefined);
for(const [name,formula] of Object.entries(formulas)){
  assert.deepEqual(catalog[name].lines,Object.keys(formula.outputs).filter(k=>formula.outputs[k]!==null));
  for(const market of ['US','CN'])assert.equal(editor[market].names.includes(name),!formula.market||formula.market===market);
}
assert.equal(editor.US.presets.some(([key])=>key==='HAOYUNLAI_WAVE'),false);
assert.ok(editor.CN.presets.some(([key])=>key==='HAOYUNLAI_WAVE'));
assert.deepEqual(editor.timing.filter(row=>row[2]).map(row=>row[0]),['all','any','count']);

const {standardDefaults}=await loadTS('indicatorParameterModel');
for(const name of ['RSI','BOLL','VOLUME','DMI','MACD']){
  assert.deepEqual(operand(name).params,standardDefaults[name]);
}
for(const name of ['SMA','EMA'])assert.deepEqual(operand(name).params,{period:20});
assert.deepEqual(operand('ATR').params,{period:14});
assert.deepEqual(standardDefaults.ATR,{period:14,multiplier:2});
