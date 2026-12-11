import {bbi, vwap, bollinger, directional, ema, macd, rsi, sma} from './indicatorMath';
import {capitalLines,isCapitalIndicator} from './capitalFlow';
import {computeAdvanced} from './advancedIndicators';
import {advancedCatalog} from './advancedCatalog';
import {computeExtra} from './extraIndicators';
import {formula} from './formula';
import {computeTdx,tdxCatalog} from './tdxIndicators';
export type Bar = {time:number;open:number;high:number;low:number;close:number;volume:number|null;fields?:Record<string,number|null>;provider?:string;adjustment?:string;bar_label?:string;turnover?:number|null;session:string;trade_date:string;session_date:string};
export type Indicator = {id:string;name:string;params:string;visible:boolean;title?:string;pane?:'main'|'separate';charts?:number[];periods?:string[];colors?:Record<string,string>};
export function indicatorPane(indicator:Pick<Indicator,'name'|'pane'>):'main'|'separate'{return indicator.name==='CAPITAL_FLOW'?'separate':tdxCatalog[indicator.name]?.pane||(['SIXPULSE_SIGNAL','MSIGM8','NINE','KDJ_CANDLE'].includes(indicator.name)?'main':indicator.name==='SIXPULSE'?'separate':indicator.name==='ORB5'?'main':indicator.pane||advancedCatalog[indicator.name]?.pane||(['EMA','SMA','BBI','BOLL','VWAP','WMA','VWMA','DC'].includes(indicator.name)?'main':'separate'))}
export function compute(b:Bar[],name:string,params:string):Record<string,(number|null)[]>{
  let p:Record<string,any>={};try{p=JSON.parse(params);if(!p||typeof p!=='object'||Array.isArray(p))throw Error()}catch{throw Error('指标参数 JSON 无效')}
  if(isCapitalIndicator(name))return Object.fromEntries(capitalLines(name).map(line=>[line,[]]));
  const tdx=computeTdx(b,name);if(tdx)return tdx;
  const advanced=computeAdvanced(b,name,p);if(advanced)return advanced;
  const extra=computeExtra(b,name,p);if(extra)return extra;
  const c=b.map(x=>x.close), v=b.map(x=>x.volume),n=Math.max(1,Number(p.period)||14);
  if(name==='CUSTOM')return {main:formula(String(p.formula||''))(b)};
  if(name==='SMA'||name==='EMA'){
    const calc=name==='EMA'?ema:sma;
    if(p.periods===undefined&&p.period===undefined)p.periods=[5,10,20];
    if(p.periods===undefined)return {main:calc(c,n)};
    if(!Array.isArray(p.periods)||!p.periods.length||p.periods.length>12||p.periods.some((x:unknown)=>!Number.isInteger(x)||Number(x)<1||Number(x)>2000))throw Error('均线周期须为 1–2000 的整数，最多 12 条');
    return Object.fromEntries([...new Set<number>(p.periods)].map(period=>[`${name==='EMA'?'EMA':'MA'}${period}`,calc(c,period)]));
  }
  if(name==='BBI')return bbi(c,(p.periods||[3,6,12,24]).map((x:number)=>Math.max(1,x)));
  if(name==='MACD')return macd(c,Number(p.fast)||12,Number(p.slow)||26,Number(p.signal)||9);
  if(name==='BOLL')return bollinger(c,n,Number(p.stddev)||2);
  if(name==='RSI')return {main:rsi(c,n)};
  if(name==='VWAP')return vwap(b,p.reset);
  if(name==='VOLUME')return {volume:v,average:sma(v,n)};
  if(name==='ATR'||name==='DMI')return directional(b,name==='DMI',n,name==='ATR'?(Number(p.multiplier)||2):0);
  return {};
}
