import {compileInlineWasm} from './inlineWasm';
import wasm from './wasm/indicators.wasm?url&inline';

type Series = (number | null)[];
interface Engine {
  memory: WebAssembly.Memory;
  macd_event_rows(size: number): number;
  macd_events(operation: number): number;
  macd_event_count(): number;
  formula_text(size: number): number;
  formula_compile(): number;
  formula_bars(size: number): number;
  formula_run(): number;
  formula_error_len(): number;
  formula_error_ptr(): number;
  reserve_points(count: number): number;
  calculate_bollinger(period: number, multiplier: number): number;
  calculate_macd(fast: number, slow: number, signal: number): number;
  reserve_bars(count: number): number;
  six_params():number;
  calculate_sixpulse():number;
  six_votes(size:number):number;
  six_signals(rows:number,size:number,enter:number,leave:number,live:boolean):number;
  calculate_directional(dmi: boolean, period: number, multiplier: number): number;
  calculate_extra(operation: number, period: number, smoothK: number, smoothD: number): number;
  calculate(operation: number, period: number): void;
}

let engine: Engine | undefined;

export function indicatorEngine(): Engine {
  if (!engine) {
    engine = new WebAssembly.Instance(compileInlineWasm(wasm)).exports as unknown as Engine;
  }
  return engine;
}

function writeSeries(engine: Engine, values: Series) {
  const pointer = engine.reserve_points(values.length);
  const input = new Float64Array(engine.memory.buffer, pointer, values.length * 2);
  values.forEach((value, i) => {
    input[i * 2] = value === null ? 0 : value;
    input[i * 2 + 1] = Number(value !== null);
  });
  return pointer;
}

function calculate(values: Series, period: number, operation: number): Series {
  if (!values.length) return [];
  const engine = indicatorEngine();
  const pointer = writeSeries(engine, values);
  engine.calculate(operation, period);
  // Calculation can grow WASM memory, invalidating the input view.
  const output = new Float64Array(engine.memory.buffer, pointer, values.length * 2);
  return values.map((_, i) => output[i * 2 + 1] ? output[i * 2] : null);
}

export const ema = (values: Series, period: number) => calculate(values, period, 0);
export const rma = (values: Series, period: number) => calculate(values, period, 1);
export const sma = (values: Series, period: number) => calculate(values, period, 2);

export const rsi = (closes: Series, period: number) => calculate(closes, period, 6);

export const nineTurn = (closes: Series) => calculate(closes, 0, 3);
export const aroon = (prices: Series, period: number, high: boolean) => calculate(prices, period, high ? 4 : 5);

type Ohlcv = {close: number; high: number; low: number; volume: number | null};

export function extraLines(bars: Ohlcv[], operation: number, names: string[], period: number, k: number, d: number) {
  return barLines(bars, names, wasm => wasm.calculate_extra(operation, period, k, d));
}

const sixPeriods=['fast','slow','signal','kdjPeriod','smoothK','smoothD','rsiFast','rsiSlow','lwrPeriod',
  'lwrSmooth1','lwrSmooth2','bbi1','bbi2','bbi3','bbi4','mtmFast','mtmFastSmooth','mtmSlow','mtmSlowSmooth'];
const sixNames=['MACD','KDJ','RSI','LWR','BBI','MTM','SCORE','DIFF','DEA','K','D','RSI1','RSI2','LWR1','LWR2','BBI_VALUE','MMS','MMM'];
export function sixPulseLines(bars:Ohlcv[],params:Record<string,number>){
  return barLines(bars,sixNames,wasm=>{
    const pointer=wasm.six_params(),values=new Uint32Array(wasm.memory.buffer,pointer,sixPeriods.length);
    sixPeriods.forEach((name,i)=>{values[i]=params[name]});
    return wasm.calculate_sixpulse();
  });
}
export function sixPulseSignals(lines:Series[],enter:number,leave:number,live:boolean){
  const wasm=indicatorEngine(),size=lines[0].length,ptr=wasm.six_votes(lines.length*size);
  const input=new Float64Array(wasm.memory.buffer,ptr,lines.length*size);
  lines.forEach((line,row)=>line.forEach((v,i)=>{input[row*size+i]=v??NaN}));
  return unpackLines(wasm,wasm.six_signals(lines.length,size,enter,leave,live),size,['REDS','GREENS','ENTRY','EXIT','STATE']);
}

export function directional(bars: Ohlcv[], dmi: boolean, period: number, multiplier: number) {
  const names = dmi ? ['plus_di', 'minus_di', 'adx'] : ['main', 'stop_long', 'stop_short'];
  return barLines(bars, names, wasm => wasm.calculate_directional(dmi, period, multiplier));
}

function barLines(bars: Ohlcv[], names: string[], run: (wasm: Engine) => number) {
  const wasm = indicatorEngine();
  const address = wasm.reserve_bars(bars.length);
  const input = new Float64Array(wasm.memory.buffer, address, bars.length * 4);
  bars.forEach((bar, i) => {
    input[i * 4] = bar.close;
    input[i * 4 + 1] = bar.high;
    input[i * 4 + 2] = bar.low;
    input[i * 4 + 3] = bar.volume ?? NaN;
  });
  const result = run(wasm);
  return unpackLines(wasm, result, bars.length, names);
}

export function bollinger(values: Series, period: number, scale: number) {
  const wasm = indicatorEngine();
  writeSeries(wasm, values);
  return unpackLines(wasm, wasm.calculate_bollinger(period, scale), values.length, ['mid', 'upper', 'lower']);
}

function unpackLines(wasm: Engine, result: number, length: number, names: string[]) {
  const view = new Float64Array(wasm.memory.buffer, result, length * names.length * 2);
  return Object.fromEntries(names.map((name, line) => [name, Array.from({length}, (_, i) => {
    const offset = (line * length + i) * 2;
    return view[offset + 1] ? view[offset] : null;
  })]));
}

export function macd(values: Series, fast: number, slow: number, signalPeriod: number) {
  const wasm = indicatorEngine();
  writeSeries(wasm, values);
  const pointer = wasm.calculate_macd(fast, slow, signalPeriod);
  const view = new Float64Array(wasm.memory.buffer, pointer, values.length * 3);
  return {
    macd: values.map((_, i) => view[i * 3]),
    signal: values.map((_, i) => view[i * 3 + 1]),
    hist: values.map((_, i) => view[i * 3 + 2]),
  };
}
