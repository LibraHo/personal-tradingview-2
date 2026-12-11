import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {ema, rma, sma} = await loadTS('indicatorMath');
const values = [null, -0, 0, 2 ** 52, 1, -(2 ** 52), null, 0.1, 0.2, 0.3,
  Number.MIN_VALUE, 1 + Number.EPSILON, NaN, 0, null, Infinity, -Infinity, 1];
for (const period of [1, 2, 3, 2.5, 2000, Infinity, NaN]) {
  let last = null;
  const expected = values.map(value => {
    if (value === null) return null;
    last = last === null ? value : last + (value - last) * 2 / (period + 1);
    return last;
  });
  assert.deepEqual(ema(values, period), expected);
  assert.deepEqual(sma(values, period), values.map((_, i) => {
    const window = values.slice(i - period + 1, i + 1);
    if (!(i >= period - 1) || window.includes(null)) return null;
    return window.reduce((sum, value) => sum + (value || 0), 0) / period;
  }));
}
assert.deepEqual(rma([null, 2, 4, 8, null, 2, 4, 8], 2),
  [null, null, 3, 5.5, null, null, 3, 5.5]);
// Growing and shrinking linear memory must not reuse stale values or views.
for (const length of [0, 32768, 3]) {
  assert.deepEqual(ema(Array(length).fill(-0.25), 5), Array(length).fill(-0.25));
}
const {aroon} = await loadTS('indicatorMath');
const peaks = [NaN, 2, null, 2, 8, 8, -Infinity, 2, Infinity, NaN, 2];
for (const high of [true, false]) for (const n of [1, 3, 5]) {
  const reference = peaks.map((_, i) => {
    if (i < n) return null;
    let extreme = i;
    for (let j = i-1; j >= i-n; j--) {
      if (high ? peaks[j] > peaks[extreme] : peaks[j] < peaks[extreme]) extreme = j;
    }
    return 100 * (n-i+extreme) / n;
  });
  assert.deepEqual(aroon(peaks, n, high), reference);
}
