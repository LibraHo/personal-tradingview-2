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

const {createDepthPoll}=await loadTS('depthPanelModel');
const trade=createDepthPoll(), chart=createDepthPoll();
assert.equal(trade.begin(symbol,true,true,true),null);
assert.equal(trade.begin(symbol,true,false,false),null);
assert.equal(trade.begin('AAPL',true,true,false).error,'请输入完整的 US.股票代码');
const first=trade.begin(symbol,true,true,false);
assert.equal(first.url,'/api/market/depth?symbol=US.AAPL');
assert.equal(first.noStore,true);
assert.equal(first.timeout,5000);
const panel=chart.begin(symbol,false,true,false);
assert.equal(panel.url,'/api/depth?symbol=US.AAPL');
assert.equal(panel.timeout,12000);
trade.cancel();
const next=trade.begin(symbol,true,true,false);
assert.equal(trade.finish(first.id,true,book),null);
assert.deepEqual(chart.finish(panel.id,true,book),{error:'',delay:2000});
assert.equal(trade.finish(next.id,true,{...book,symbol:'US.SPY'}).error,'盘口数据不完整');
assert.equal(trade.finish(next.id,true,book),null);
const fresh=()=>trade.begin(symbol,true,true,false).id;
assert.equal(trade.finish(fresh(),false,null,true).error,'盘口读取超时');
assert.equal(trade.finish(fresh(),true,{symbol}).error,'盘口数据不完整');
assert.deepEqual(trade.finish(fresh(),true,book),{error:'',delay:2000});
