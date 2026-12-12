import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {macdHistogramColor:color,volumePalette,candleColor}=await loadTS('histogramColors');
const volumeColor=(open,close,colors)=>candleColor(volumePalette(undefined,colors),{open,close});
for(const [value,previous,expected] of [
 [2,1,'#26A69A'],[1,2,'#B2DFDB'],[-2,-1,'#FF5252'],[-1,-2,'#FFCDD2'],
 [1,-1,'#26A69A'],[-1,1,'#FF5252'],[1,null,'#26A69A'],[-1,undefined,'#FF5252'],
 [1,1,'#26A69A'],[-1,-1,'#FF5252'],[0,1,'#B2DFDB'],[1,NaN,'#26A69A'],
]) assert.equal(color(value,previous),expected,`${value} after ${previous}`);
console.log('MACD histogram: 12 color cases passed');
assert.equal(volumeColor(10,11),'#45caa6');
assert.equal(volumeColor(10,9),'#ed6b7d');
assert.equal(volumeColor(10,10),'#45caa6');
assert.equal(volumeColor(10,11,{volumeUp:'#112233'}),'#112233');
assert.equal(color(-1,-2,{negativeWeak:'#abcdef'}),'#abcdef');
assert.equal(color(2,1,{positiveStrong:'invalid'}),'#26A69A');
console.log('Volume: rising, falling and unchanged candles passed');
