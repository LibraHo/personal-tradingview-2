import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {macdNearCross} = await loadTS('macdStructure');
const cases = [
 [[8,5,2,3,4,5], [3]],
 [[10,3,4,8], [2]],
 [[10,3.01,4,8], []],
 [[10,2,0,0,2,4], [4]],
 [[10,2,-0.1,2,4], []],
 [[0,0,0,2,4], []],
 [[10,2,4], []], // The rebound candle is still open.
 [[10,2,null,3,4], []],
 [[10,2,3,1,2,3], [2]], // The second retreat uses the new local peak of 3.
 [[10,2,3,0.8,2,3], [2,4]],
 [[10,2,2,2,4,5], [4]],
];
for(const [hist, expected] of cases){
 for(const dir of [1,-1]){
  const a=hist.map(x=>x===null?null:x*dir);
  assert.deepEqual(macdNearCross(a),expected.map(index=>({index,side:dir>0?'bottom':'top',state:'nearCross'})));
 }
}
console.log('MACD near-cross: both directions, 30% boundary, contact, plateau, true crosses, local peaks and close confirmation passed');
