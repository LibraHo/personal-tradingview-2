import {loadWasm} from './loadWasm';
import wasm from './wasm/indicators.wasm?url';

const compiled = await loadWasm(wasm);

type Series = (number | null)[];
interface Engine {
  memory: WebAssembly.Memory;
  local_scan_input(size:number):number;
  local_scan_prepare(count:number):number;
  local_scan_column(index:number):number;
  local_scan_search(all:boolean,lookback:number,live:boolean):number;
  local_scan_size():number;
  kdj_cross(previousK: number, previousD: number, k: number, d: number): number;
  mark_rows(count: number, width: number): number;
  mark_scan(kind: number, below: number, above: number, limits: number): number;
  kdj_adhesion_input(count:number):number;
  kdj_adhesion_scan(spread:number,length:number):number;
  kdj_adhesion_spans():number;
  macd_cross(before:number, after:number):number;
  macd_event_rows(size: number): number;
  macd_events(operation: number): number;
  macd_event_count(): number;
  formula_text(size: number): number;
  formula_compile(): number;
  formula_bars(size: number): number;
  formula_run(): number;
  formula_error_len(): number;
  formula_error_ptr(): number;
  plan_bars(count: number): number;
  plan_periods(count: number): number;
  plan_estimate(kind: number, scale: number, tick: number, threshold: number, above: boolean): number;
  plan_trend(time1: number, price1: number, time2: number, price2: number, above: boolean): number;
  plan_structure(): number;
  reward_risk(entry:number,stop:number,target:number,qty:number,budget:number,short:boolean):number;
  plan_risk(entry: number, defense: number, qty: number, budget: number, present: number): number;
  reserve_points(count: number): number;
  calculate_bollinger(period: number, multiplier: number): number;
  calculate_macd(fast: number, slow: number, signal: number): number;
  fengyun_input(count:number):number;
  fengyun_calculate():number;
  reserve_bars(count: number): number;
  six_params():number;
  six_forecast():number;
  six_forecast_size():number;
  six_prepare():number;
  six_price_output():number;
  six_price(price:number):number;
  six_grid(tick:number):number;
  six_grid_prices(n:number):number;
  six_targets(n:number):number;
  six_levels():number;
  calculate_sixpulse():number;
  six_votes(size:number):number;
  six_signals(rows:number,size:number,enter:number,leave:number,live:boolean):number;
  calculate_directional(dmi: boolean, period: number, multiplier: number): number;
  tdx_source(size: number): number;
  tdx_compile(): boolean;
  tdx_rows(n: number): number;
  tdx_compute(plan: number): number;
  bbi_periods(count: number): number;
  bbi(): number;
  vwap_resets(count: number): number;
  vwap(): number;
  msigm8_lines(fast: number, slow: number, signal: number, valid: number, buffer: number): number;
  msigm8_signals(valid: number, buffer: number): number;
  msigm8_histogram(n: number): number;
  advanced_params(): number;
  advanced_opens(count: number): number;
  calculate_advanced(operation: number): number;
  indicator_catalog_ptr(): number;
  indicator_catalog_len(): number;
  nine_counts(): number;
  nine_labels(): number;
  nine_labels_len(): number;
  extra_catalog_ptr(): number;
  extra_catalog_len(): number;
  valid_extra_period(value: number): boolean;
  calculate_extra(operation: number, period: number, smoothK: number, smoothD: number): number;
  calculate(operation: number, period: number): void;
}

let engine: Engine | undefined;

export function indicatorEngine(): Engine {
  if (!engine) {
    engine = new WebAssembly.Instance(compiled, {
      plan: {precision14: (price: number) => Number(price.toPrecision(14))},
    }).exports as unknown as Engine;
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

export const rollingSum = (values: Series, period: number) => calculate(values, period, 7);
export const rollingAverage = (values: Series, period: number) => calculate(values, period, 8);
export const directedEfficiency = (values: Series, period: number) => calculate(values, period, 12);
export const rollingExtreme = (values: number[], period: number, high: boolean) =>
  calculate(values, period, high ? 9 : 10);

export const rsi = (closes: Series, period: number) => calculate(closes, period, 6);

export const macdDisplay = (histogram: Series) => calculate(histogram, 0, 11);
export const nineTurn = (closes: Series) => calculate(closes, 0, 3);
export const aroon = (prices: Series, period: number, high: boolean) => calculate(prices, period, high ? 4 : 5);

type Ohlcv = {close: number; high: number; low: number; volume: number | null};

export function extraLines(bars: Ohlcv[], operation: number, names: string[], period: number, k: number, d: number) {
  return barLines(bars, names, wasm => wasm.calculate_extra(operation, period, k, d));
}

export function bbi(closes: Series, periods: number[]) {
  const wasm = indicatorEngine();
  writeSeries(wasm, closes);
  const ptr = wasm.bbi_periods(periods.length);
  new Float64Array(wasm.memory.buffer, ptr, periods.length).set(periods);
  return unpackLines(wasm, wasm.bbi(), closes.length, ['main']);
}

export function vwap(bars: (Ohlcv & {trade_date:string; session_date:string})[], column: 'trade_date'|'session_date'|null) {
  return barLines(bars, ['main'], wasm => {
    const ptr = wasm.vwap_resets(bars.length);
    const flags = new Uint8Array(wasm.memory.buffer, ptr, bars.length);
    if (column === null) flags.fill(0);
    else bars.forEach((bar,i) => { flags[i] = Number(!i || bar[column] !== bars[i-1][column]); });
    return wasm.vwap();
  });
}

type IndicatorCatalog = {
  advancedFields: string[];
  advancedOutputs: {name: string; lines: string[]; needsOpen: boolean; periodNames: boolean}[];
  msigm8Names: string[];
  msigm8Oscillator: string[];
  sixPeriods: string[];
  sixNames: string[];
  sixSignals: string[];
};

function readCatalog(): IndicatorCatalog {
  const wasm = indicatorEngine();
  const ptr = wasm.indicator_catalog_ptr();
  return JSON.parse(new TextDecoder().decode(
    new Uint8Array(wasm.memory.buffer, ptr, wasm.indicator_catalog_len())));
}

const {advancedFields, advancedOutputs, msigm8Names, msigm8Oscillator,
  sixPeriods, sixNames, sixSignals} = readCatalog();

export function nineCounts(closes: Series) {
  const wasm = indicatorEngine();
  writeSeries(wasm, closes);
  return unpackLines(wasm, wasm.nine_counts(), closes.length, ['上涨计数', '下跌计数']);
}

export function nineLabels(counts: Series) {
  const wasm = indicatorEngine();
  writeSeries(wasm, counts);
  const ptr = wasm.nine_labels();
  const size = wasm.nine_labels_len();
  const labels = new Float64Array(wasm.memory.buffer, ptr, size * 2);
  return Array.from({length: size}, (_, i) => ({index: labels[2*i], count: labels[2*i+1]}));
}

export function msigm8Signals(bars: Ohlcv[], histogram: number[], validBars: number, bufferRate: number) {
  return barLines(bars, msigm8Names, wasm => {
    const ptr = wasm.msigm8_histogram(bars.length);
    const data = new Float64Array(wasm.memory.buffer, ptr, bars.length);
    bars.forEach((_, i) => { data[i] = histogram[i] });
    return wasm.msigm8_signals(validBars, bufferRate);
  });
}

export function computeMSIGM8(bars: Ohlcv[], p: Record<string, number>) {
  return barLines(bars, [...msigm8Oscillator, ...msigm8Names],
    wasm => wasm.msigm8_lines(p.fast,p.slow,p.signal,p.validBars,p.bufferRate));
}

export function advancedLines(bars: (Ohlcv & {open: number})[], name: string, params: Record<string, number>) {
  const operation = advancedOutputs.findIndex(spec => spec.name === name);
  if (operation < 0) return null;
  const {lines, periodNames, needsOpen} = advancedOutputs[operation];
  const names = periodNames ? lines.map(key => 'EMA' + params[key]) : lines;
  return barLines(bars, names, wasm => {
    if (needsOpen) {
      const ptr = wasm.advanced_opens(bars.length);
      const opens = new Float64Array(wasm.memory.buffer, ptr, bars.length);
      bars.forEach((bar, i) => { opens[i] = bar.open });
    }
    const ptr = wasm.advanced_params();
    new Float64Array(wasm.memory.buffer, ptr, advancedFields.length).set(advancedFields.map(key => params[key] ?? 1));
    const result = wasm.calculate_advanced(operation);
    if (!result) throw new Error('Invalid advanced indicator parameters');
    return result;
  });
}

export function sixPulseLines(bars:Ohlcv[],params:Record<string,number>){
  return barLines(bars,sixNames,wasm=>{writeSixPeriods(wasm,params);return wasm.calculate_sixpulse()});
}
function writeSixPeriods(wasm:Engine,params:Record<string,number>){
  const ptr=wasm.six_params(),periods=new Uint32Array(wasm.memory.buffer,ptr,sixPeriods.length);
  sixPeriods.forEach((name,i)=>{periods[i]=params[name]});
}
let activeForecast:Uint8Array|null=null;
export function sixPriceForecast<K extends string>(bars:Ohlcv[],params:Record<string,number>,names:readonly K[]){
  const wasm=indicatorEngine();
  writeBars(wasm,bars);
  writeSixPeriods(wasm,params);
  const count=wasm.six_prepare();
  if(!count)return null;
  const points=wasm.six_price_output();
  const breakpoints=Array.from(new Float64Array(wasm.memory.buffer,points,count));
  const ptr=wasm.six_forecast(),size=wasm.six_forecast_size();
  const snapshot=new Uint8Array(wasm.memory.buffer,ptr,size).slice();
  activeForecast=snapshot;
  function activate(){
    if(activeForecast!==snapshot){
      new Uint8Array(wasm.memory.buffer,ptr,size).set(snapshot);activeForecast=snapshot;
    }
  }
  function evaluate(price:number){
    activate();
    const output=wasm.six_price(price),values=new Float64Array(wasm.memory.buffer,output,12);
    const line=(offset:number)=>Object.fromEntries(names.map((key,i)=>{
      const value=values[offset+i];return [key,Number.isNaN(value)?null:value];
    })) as Record<K,number|null>;
    return {votes:line(0),margins:line(6)};
  }
  function levels(tick:number,targets:readonly (readonly [boolean,number,string])[]){
    activate();
    const n=wasm.six_grid(tick),indicesPtr=wasm.six_price_output();
    const gridPtr=wasm.six_grid_prices(n),targetPtr=wasm.six_targets(targets.length);
    const indices=new Float64Array(wasm.memory.buffer,indicesPtr,n),grid=new Float64Array(wasm.memory.buffer,gridPtr,n*3);
    // Use the same ECMAScript decimal conversion for non-binary market tick sizes.
    const priceAt=(index:number)=>Number((index*tick).toPrecision(14));
    indices.forEach((index,i)=>{
      grid[i*3]=priceAt(index);grid[i*3+1]=index>1?priceAt(index-1):NaN;grid[i*3+2]=priceAt(index+1);
    });
    const conditions=new Float64Array(wasm.memory.buffer,targetPtr,targets.length*2);
    targets.forEach(([red,threshold],i)=>{conditions[i*2]=Number(red);conditions[i*2+1]=threshold});
    const length=wasm.six_levels(),output=wasm.six_price_output(),data=new Float64Array(wasm.memory.buffer,output,length);
    const result=[];
    for(let i=0;i<length;){
      const price=data[i++],red=Boolean(data[i++]),nameCount=data[i++],targetCount=data[i++];
      const rows=Array.from(data.subarray(i,i+nameCount),id=>names[id]);i+=nameCount;
      const emphasis=[...new Set(Array.from(data.subarray(i,i+targetCount),id=>targets[id][2]))];i+=targetCount;
      result.push({price,red,names:rows,emphasis});
    }
    return result;
  }
  return {evaluate,breakpoints,levels};
}
export function sixPulseSignals(lines:Series[],enter:number,leave:number,live:boolean){
  const wasm=indicatorEngine(),size=lines[0].length,ptr=wasm.six_votes(lines.length*size);
  const input=new Float64Array(wasm.memory.buffer,ptr,lines.length*size);
  lines.forEach((line,row)=>line.forEach((v,i)=>{input[row*size+i]=v??NaN}));
  return unpackLines(wasm,wasm.six_signals(lines.length,size,enter,leave,live),size,sixSignals);
}

export function directional(bars: Ohlcv[], dmi: boolean, period: number, multiplier: number) {
  const names = dmi ? ['plus_di', 'minus_di', 'adx'] : ['main', 'stop_long', 'stop_short'];
  return barLines(bars, names, wasm => wasm.calculate_directional(dmi, period, multiplier));
}

function writeBars(wasm:Engine,bars:Ohlcv[]){
  const address = wasm.reserve_bars(bars.length);
  const input = new Float64Array(wasm.memory.buffer, address, bars.length * 4);
  bars.forEach((bar, i) => {
    input[i * 4] = bar.close;
    input[i * 4 + 1] = bar.high;
    input[i * 4 + 2] = bar.low;
    input[i * 4 + 3] = bar.volume ?? NaN;
  });
}

function barLines(bars: Ohlcv[], names: string[], run: (wasm: Engine) => number) {
  const wasm = indicatorEngine();
  writeBars(wasm,bars);
  const result = run(wasm);
  return unpackLines(wasm, result, bars.length, names);
}

export function bollinger(values: Series, period: number, scale: number) {
  const wasm = indicatorEngine();
  writeSeries(wasm, values);
  return unpackLines(wasm, wasm.calculate_bollinger(period, scale), values.length, ['mid', 'upper', 'lower']);
}

export function unpackLines(wasm: Pick<Engine,'memory'>, result: number, length: number, names: string[]) {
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
