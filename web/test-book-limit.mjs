import assert from 'node:assert/strict';
import {loadTS} from './test-load-ts.mjs';

const {bookLimit} = await loadTS('bookLimit');
const symbol = 'US.AAPL';
const level = (side, price, qty = 1) => ({side, price, qty});
const book = {symbol, active: true, read_at: 100,
  levels: [level('sell', 101), level('buy', 98), level('buy', 100), level('sell', 100.01),
    level('buy', 100), level('sell', 99, 0)]};
const price = (source, rank = 1, changes = {}) =>
  bookLimit({...book, ...changes}, symbol, {source, rank}, 101).price;

assert.equal(price('mid'), '100.01');
assert.equal(price('buy', 2), '98.00');
assert.equal(price('sell', 2), '101.00');
assert.equal(price('buy', 3), '');
assert.equal(price('mid', 1, {levels: [level('buy', 0.1234), level('sell', 0.1235)]}), '0.1235');
assert.equal(price('mid', 1, {levels: [level('buy', 101), level('sell', 100)]}), '');
assert.equal(price('mid', 1, {levels: [level('sell', 100)]}), '');
assert.equal(price('sell', 1, {ask_at: 90}), '');
assert.equal(price('buy', 1, {ask_at: 90}), '100.00');
for (const change of [{active: false}, {read_at: 90}, {read_at: NaN}, {symbol: 'US.MSFT'}, {bid_at: 90}]) {
  assert.equal(price('mid', 1, change), '');
}
console.log('Book limit price, precision, depth, symbol and freshness checks passed');
