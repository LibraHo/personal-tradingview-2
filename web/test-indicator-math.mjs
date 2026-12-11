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
const {macd} = await loadTS('indicatorMath');
function priorEma(input, period) {
  let prev = null;
  return input.map(x => {
    if (x === null) return null;
    prev = prev === null ? x : prev + (x-prev)*2/(period+1);
    return prev;
  });
}
for (const prices of [[], [-0], values, Array.from({length: 512}, (_,i) => 100 + Math.sin(i)*10 + i/7)]) {
  for (const [fast, slow, period] of [[12,26,9], [1,1,1], [2.5,50,5], [-1,3,2000]]) {
    const f = priorEma(prices, fast), s = priorEma(prices, slow);
    const dif = f.map((v,i) => (v||0)-(s[i]||0));
    const signal = priorEma(dif, period);
    assert.deepEqual(macd(prices, fast, slow, period), {macd:dif, signal, hist:dif.map((v,i) => v-(signal[i]||0))});
  }
}
const {compute} = await loadTS('indicators');
for (const prices of [[], [0], [1, 1, -1, 2, 2], values, Array.from({length: 512}, (_,i)=>Math.cos(i/7)*29+i/9)]) {
  const bars = prices.map(close=>({close, high:close, low:close, open:close, volume:1}));
  for (const period of [1, 2.5, 14, 2000]) {
    const gains = priorEma(prices.map((v,i)=>i ? Math.max(0,v-prices[i-1]) : 0), period);
    const losses = priorEma(prices.map((v,i)=>i ? Math.max(0,prices[i-1]-v) : 0), period);
    const main = losses.map((loss,i)=>loss ? 100-100/(1+(gains[i]||0)/(loss||1)) : 100);
    assert.deepEqual(compute(bars, 'RSI', JSON.stringify({period})), {main});
  }
}
function directionalReference(bars, period, k) {
  const c=bars.map(b=>b.close), h=bars.map(b=>b.high), l=bars.map(b=>b.low);
  const tr=bars.map((b,i)=>i ? Math.max(b.high-b.low,Math.abs(b.high-c[i-1]),Math.abs(b.low-c[i-1])) : b.high-b.low);
  const atr=priorEma(tr,period);
  const plus=priorEma(bars.map((_,i)=>i&&h[i]-h[i-1]>l[i-1]-l[i]&&h[i]>h[i-1]?h[i]-h[i-1]:0),period);
  const minus=priorEma(bars.map((_,i)=>i&&l[i-1]-l[i]>h[i]-h[i-1]&&l[i]<l[i-1]?l[i-1]-l[i]:0),period);
  const pd=c.map((_,i)=>atr[i]?100*(plus[i]||0)/(atr[i]||1):0);
  const md=c.map((_,i)=>atr[i]?100*(minus[i]||0)/(atr[i]||1):0);
  return {
    ATR: {main:atr,stop_long:c.map((x,i)=>x-k*(atr[i]||0)),stop_short:c.map((x,i)=>x+k*(atr[i]||0))},
    DMI: {plus_di:pd,minus_di:md,adx:priorEma(pd.map((x,i)=>x+md[i]?100*Math.abs(x-md[i])/(x+md[i]):0),period)},
  };
}
for(const series of [[], [0,-0,0], [3,3,3,5,4,2,9], [NaN,1,Infinity,-Infinity], Array.from({length:512},(_,i)=>Math.sin(i)*100)]) {
  const bars=series.map((close,i)=>({close,open:close,high:close+(i%4),low:close-(i%5),volume:1}));
  for(const period of [1,2.5,14,2000]) for(const multiplier of [-1,1.5,3]) {
    const ref=directionalReference(bars,period,multiplier);
    for(const name of ['ATR','DMI'])
      assert.deepEqual(compute(bars,name,JSON.stringify({period,multiplier})),ref[name]);
  }
}
for (const prices of [[], [null], values, [1e308,-1e308], Array.from({length:512}, (_,i)=>Math.sin(i)*100+i/3)]) {
  const bars=prices.map(close=>({open:close, high:close, low:close, close, volume:1}));
  for (const period of [1,2,2.5,14,2000]) for (const scale of [-1.5,2]) {
    const windows=prices.map((_,i)=>prices.slice(i-period+1,i+1));
    const mid=windows.map((w,i)=>i<period-1||w.includes(null)?null:w.reduce((sum,x)=>sum+(x||0),0)/period);
    const distances=windows.map((w,i)=>scale*Math.sqrt(w.reduce((sum,v)=>sum+(v-(mid[i]||0))**2,0)/period));
    const upper=mid.map((m,i)=>i<period-1?null:(m||0)+distances[i]);
    const lower=mid.map((m,i)=>i<period-1?null:(m||0)-distances[i]);
    assert.deepEqual(compute(bars,'BOLL',JSON.stringify({period,stddev:scale})),{mid,upper,lower});
  }
}
