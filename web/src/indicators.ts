import {chartPeriod, chartFactor, chartMacd, chartBbi, vwapColumn} from './indicatorParameterModel';
import {movingAverages} from './indicatorRules';
import {panePolicy} from './indicatorControls';
import {bbi, vwap, bollinger, directional, ema, macd, rsi, sma} from './indicatorMath';
import {capitalLines,isCapitalIndicator} from './capitalFlow';
import {computeAdvanced} from './advancedIndicators';
import {advancedCatalog} from './advancedCatalog';
import {computeExtra} from './extraIndicators';
import {formula} from './formula';
import {computeTdx,tdxCatalog} from './tdxIndicators';
export type Bar = {time:number;open:number;high:number;low:number;close:number;volume:number|null;fields?:Record<string,number|null>;provider?:string;adjustment?:string;bar_label?:string;turnover?:number|null;session:string;trade_date:string;session_date:string};
export type Indicator = {hiddenLines?:string[];id:string;name:string;params:string;visible:boolean;title?:string;pane?:'main'|'separate';charts?:number[];periods?:string[];colors?:Record<string,string>};
export function indicatorPolicy({name,pane}:Pick<Indicator,'name'|'pane'>){
 return panePolicy(name,pane,tdxCatalog[name]?.pane,advancedCatalog[name]?.pane);
}
export const indicatorPane=(indicator:Pick<Indicator,'name'|'pane'>)=>indicatorPolicy(indicator).pane;
export function compute(b:Bar[],name:string,params:string):Record<string,(number|null)[]>{
  let p:Record<string,any>={};try{p=JSON.parse(params);if(!p||typeof p!=='object'||Array.isArray(p))throw Error()}catch{throw Error('指标参数 JSON 无效')}
  if(isCapitalIndicator(name))return Object.fromEntries(capitalLines(name).map(line=>[line,[]]));
  if(name==='DER')return {hist:[]};
  const tdx=computeTdx(b,name);if(tdx)return tdx;
  const advanced=computeAdvanced(b,name,p);if(advanced)return advanced;
  const extra=computeExtra(b,name,p);if(extra)return extra;
  const c=b.map(x=>x.close);
  if(name==='CUSTOM')return {main:formula(String(p.formula||''))(b)};
  if(name==='SMA'||name==='EMA'){
    const calc=name==='EMA'?ema:sma;
    return Object.fromEntries(movingAverages(name,p).map(([key,period])=>[key,calc(c,Number(period))]));
  }
  const n=chartPeriod(p.period);
  if(name==='BBI')return bbi(c,chartBbi(p.periods));
  if(name==='MACD')return macd(c,...chartMacd(p));
  if(name==='BOLL')return bollinger(c,n,chartFactor(p.stddev));
  if(name==='RSI')return {main:rsi(c,n)};
  if(name==='VWAP')return vwap(b,vwapColumn(p.reset));
  if(name==='VOLUME'){const volume=b.map(x=>x.volume);return {volume,average:sma(volume,n)}}
  if(name==='ATR'||name==='DMI')return directional(b,name==='DMI',n,name==='ATR'?chartFactor(p.multiplier):0);
  return {};
}
