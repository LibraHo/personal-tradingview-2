import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {kdjCandleSignals} = await loadTS('kdjCandleSignals');
function last(ks, ds) {
  return Object.entries(kdjCandleSignals(ks, ds)).filter(([, row]) => row.at(-1) === 1).map(([key]) => key);
}

// Exact crossings at 25/75 with K closing beyond the threshold.
assert.deepEqual(last([20, 30], [24, 26]), ['低位金叉']);
assert.deepEqual(last([80, 70], [76, 74]), ['高位死叉']);
assert.deepEqual(last([20, 30], [25, 27]), []);
assert.deepEqual(last([80, 70], [75, 73]), []);
assert.deepEqual(last([24, 25], [25, 25]), []);
assert.deepEqual(last([20, 25, 26], [21, 25, 25]), ['低位金叉']);
assert.deepEqual(last([80, 75, 74], [79, 75, 75]), ['高位死叉']);
assert.deepEqual(last([24, 20, 22], [24, 21, 21]), ['低位金叉']);
assert.deepEqual(last([76, 80, 78], [76, 79, 79]), ['高位死叉']);
assert.deepEqual(kdjCandleSignals([25,25,25,25], [25,25,25,25])['连续极值'], [null,null,1,1]);
assert.deepEqual(last([75,75,75], [75,75,75]), ['连续极值']);
assert.deepEqual(last([24,24,76], [25,25,75]), []);
assert.deepEqual(last([24,null,24], [24,null,24]), []);
assert.deepEqual(last([24,24,24], [25,26,25]), []);
console.log('KDJ candle crossing height, threshold boundaries, run resets and colour priority passed');
