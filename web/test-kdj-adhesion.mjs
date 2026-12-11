import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';
const {kdjAdhesion} = await loadTS('kdjAdhesion');
const low = [23,25,19], high = [77,75,81], wide = [78,75,84], mid = [50,50,50];
function runs(rows, spread=6, bars=3) {
  return kdjAdhesion(Object.fromEntries(['k','d','j'].map((key,i)=>[key,rows.map(row=>row[i])])),spread,bars);
}
assert.deepEqual(runs([high,high,high]), []); // Last candle is still forming.
assert.deepEqual(runs([high,high,high,high,wide,low,low,low,mid]), [
  {first:2,last:3,side:'high'}, {first:7,last:7,side:'low'},
]);
assert.deepEqual(runs([low,low,mid,low,low,mid]), []);
assert.deepEqual(runs([low,low,low,mid],5), []);
assert.deepEqual(runs([wide,wide,mid],9,2), [{first:1,last:1,side:'high'}]);
assert.deepEqual(runs([low,low,[null,null,null],low,low,mid]), []);
assert.deepEqual(runs([high,high,low,low,mid],6,2), [{first:1,last:1,side:'high'},{first:3,last:3,side:'low'}]);
assert.deepEqual(runs([[75,75,75],[25,25,25],mid],6,1), [{first:0,last:0,side:'high'},{first:1,last:1,side:'low'}]);
console.log('KDJ adhesion boundaries, confirmation, duration, resets and user parameters passed');
