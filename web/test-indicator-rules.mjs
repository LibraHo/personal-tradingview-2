import {loadTS} from './test-load-ts.mjs';
import assert from 'node:assert/strict';
const {movingAverages}=await loadTS('indicatorRules');
assert.deepEqual(movingAverages('SMA',{}),[['MA5',5],['MA10',10],['MA20',20]]);
assert.deepEqual(movingAverages('EMA',{periods:[2000,5,2000,1]}),[['EMA2000',2000],['EMA5',5],['EMA1',1]]);
assert.deepEqual(movingAverages('EMA',{period:'7'}),[['main',7]]);
assert.deepEqual(movingAverages('SMA',{period:null}),[['main',14]]);
assert.deepEqual(movingAverages('EMA',{period:-2}),[['main',1]]);
assert.deepEqual(movingAverages('EMA',{period:3,periods:[4]}),[['EMA4',4]]);
for(const periods of [[],null,{},[0],['4'],[4.5],[2001],Array(13).fill(5)]){
 assert.throws(()=>movingAverages('EMA',{periods}),/均线周期/);
}
const {tdxAvailable,computeTdx,tdxCatalog,fixedPeriodLabel}=await loadTS('tdxIndicators');
assert.equal(fixedPeriodLabel('60m'),'1小时');
assert.equal(tdxAvailable('FULAI','CN'),true);
assert.equal(tdxAvailable('FULAI','SZ.300001'),true);
assert.equal(tdxAvailable('FULAI','SZ.200001'),false);
assert.throws(()=>computeTdx([{}, {symbol:'SH.600519'}],'FULAI'),/沪深A股/);
assert.equal(tdxAvailable('CHIEF_RESONANCE','US.SPX'),false);
assert.equal(tdxAvailable('CHIEF_RESONANCE','US.BRK.B'),true);
assert.equal(tdxAvailable('HOURLY_RVOL','US'),false);
assert.equal(tdxAvailable('HOURLY_RVOL','CN'),true);
const name='HOURLY_RVOL';
for(const other of [{symbol:'SH.600519',period:'1d'},{symbol:'US.AAPL',period:'60m'}]){
 const rows=computeTdx([{symbol:'SH.600519',period:'60m'},other],name);
 assert.deepEqual(Object.keys(rows),Object.keys(tdxCatalog[name].outputs));
 for(const line of Object.values(rows))assert.deepEqual(line,[null,null]);
}
