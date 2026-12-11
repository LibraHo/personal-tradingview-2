import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {loadTS, loadFrozenTS} from './test-load-ts.mjs';

const current = await loadTS('advancedIndicators');
const reference = process.env.NAS_MARKET_V1_REFERENCE;
const old = reference && await loadFrozenTS(reference, 'advancedIndicators');
const names = 'EXPMA DEMA TEMA TRIX PPO HMA KC SUPERTREND SAR KDJ KDJ_CANDLE STOCHRSI MFI AO BIAS PVT BOP ADL CHO BBW BBP'.split(' ');
const hash = createHash('sha256');
let count = 0;
for (const size of [0, 1, 2, 7, 33, 99]) for (const style of ['flat', 'mixed', 'gaps']) {
  const bars = Array.from({length:size}, (_, i) => {
    const close = style === 'flat' || i < 3 ? 0 : Math.sin(i*.87)*13+i%3;
    const spread = close ? i%4*.37 : 0;
    return {close, open:close+spread*.15, high:close+spread, low:close-spread*.7,
      volume: style === 'gaps' && i%7===3 ? null : i%5*19};
  });
  for (const name of names) for (const params of [{}, {period:1, fast:1, slow:4, signal:2,
    smoothK:1, smoothD:3, atrPeriod:2, rsiPeriod:3, multiplier:.61, stddev:1.25},
    {period:7, fast:4, slow:13, signal:1, start:.01, increment:.07, maximum:.25}]) {
    const actual = current.computeAdvanced(bars, name, params);
    if (old) assert.deepEqual(actual, old.computeAdvanced(bars,name,params), [name,size,style,JSON.stringify(params)].join(' '));
    hash.update(JSON.stringify(actual, (_,v) => typeof v === 'number' && (!Number.isFinite(v) || Object.is(v,-0))
      ? (Object.is(v,-0) ? '-0' : String(v)) : v));
    count++;
  }
}
const checksum = hash.digest('hex');
assert.equal(checksum, 'c15aa5184b13f7d4368f724f438fd2e2cced2777f84ca862e13f90cda91d9652');
console.log(count, 'advanced indicator browser comparisons', checksum);

const currentIndicators = await loadTS('indicators');
const oldIndicators = reference && await loadFrozenTS(reference, 'indicators');
const averages = createHash('sha256');
let averageComparisons = 0;
for(const size of [0,1,8,75]) for(const gap of [false,true]) {
  const bars = Array.from({length:size},(_,i) => {
    const close = i%9 === 0 ? 0 : Math.sin(i*.33)*16;
    return {high:close+2,low:close-1,close:gap && i%13===4 ? null : close,
      volume:gap && i%11===3 ? null : i%7, trade_date:Math.floor(i/12),
      session_date:i%10 ? 'session'+Math.floor(i/4) : undefined};
  });
  for(const [name,p] of [
    ...[{}, {periods:[]}, {periods:[1,1,3.5]}, {periods:[null,0,-1]}, {periods:['bad']}, {periods:[2000]}].map(x=>['BBI',x]),
    ...[{}, {reset:'day'}, {reset:'session'}, {reset:'never'}].map(x=>['VWAP',x]),
  ]) {
    const actual = currentIndicators.compute(bars,name,JSON.stringify(p));
    if(oldIndicators) assert.deepEqual(actual,oldIndicators.compute(bars,name,JSON.stringify(p)));
    averages.update(JSON.stringify(actual, (_,v) => typeof v === 'number' && !Number.isFinite(v) ? String(v) : v));
    averageComparisons++;
  }
}
const averageHash = averages.digest('hex');
assert.equal(averageHash, 'b33ec2a1510d3f06c8c4c3f1564b2a85663d86bb2ee7565a0e7539e9a1575948');
console.log(averageComparisons, 'V1 BBI and VWAP browser comparisons', averageHash);
