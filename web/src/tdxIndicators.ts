import {indicatorEngine, unpackLines} from './indicatorMath';
import {inputIssue} from './indicatorInputs';
import spec from '../../app/tdx_formulas.json';
import type {Bar} from './indicators';
type V=(number|null)[];
export type TdxEntry={label:string;pane:'main'|'separate';description:string;source?:string;symbolPattern?:string;market?:'CN'|'US';period?:string;outputs:Record<string,string|null>;plots:Record<string,{kind:string;color:string;label?:string}>;signals:Record<string,{text:string;color:string;down?:boolean;shape?:'circle'}>};
export const tdxCatalog=spec.indicators as unknown as Record<string,TdxEntry>;
export const fixedPeriodLabel=(period:string)=>({'60m':'1小时','120m':'2小时','1d':'日线'} as Record<string,string>)[period]||period;
export function tdxAvailable(name:string,marketOrSymbol:string){
 if(name==='FULAI')return marketOrSymbol==='CN'||/^(SH|SZ)\.[036]\d{5}$/.test(marketOrSymbol);
 const item=tdxCatalog[name];
 if(marketOrSymbol==='CN'||marketOrSymbol==='US')return !item?.market||item.market===marketOrSymbol;
 return !item?.symbolPattern||new RegExp(item.symbolPattern).test(marketOrSymbol);
}
export const isChiefResonance=(name:string)=>name==='CHIEF_RESONANCE'||name==='CHIEF_RESONANCE_PANE';
const programs = Object.values(tdxCatalog);
let initialized = false;
export function computeTdx(b:Bar[],name:string):Record<string,V>|null{
 if(name==='INSTITUTION_TREND'){
  const issue=inputIssue(b,name,'{}');
  if(issue)throw Error(issue);
 }
 if(name==='FULAI'&&b.some(x=>!tdxAvailable(name,(x as Bar&{symbol?:string}).symbol||'')))throw Error('福来仅支持沪深A股');
 const item=tdxCatalog[name];if(!item)return null;
 if(b.some((bar:Bar&{symbol?:string;period?:string})=>
  (bar.symbol&&!tdxAvailable(name,bar.symbol))||(item.period&&bar.period&&bar.period!==item.period)
 ))return Object.fromEntries(Object.keys(item.outputs).map(key=>[key,b.map(()=>null)]));
 const wasm = indicatorEngine();
 if(!initialized){
  const source=new TextEncoder().encode(JSON.stringify([spec.nodes,programs.map(p=>Object.values(p.outputs))]));
  const ptr=wasm.tdx_source(source.length);
  new Uint8Array(wasm.memory.buffer,ptr,source.length).set(source);
  if(!wasm.tdx_compile())throw Error('通达信公式定义无效');
  initialized=true;
 }
 const ptr=wasm.tdx_rows(b.length);
 const rows=new Float64Array(wasm.memory.buffer,ptr,b.length*11);
 b.forEach((bar,i)=>{
  const turnover=bar.turnover;
  const values=[bar.open,bar.high,bar.low,bar.close,bar.volume,
   typeof turnover==='number' && Number.isFinite(turnover) && turnover>0 ? turnover:null,
   bar.fields?.chip_winner_95??null,bar.fields?.chip_cost_85??null];
  let present=0;
  values.forEach((v,j)=>{if(v!==null)present|=1<<j;rows[i*11+j]=Number(v)});
  rows[i*11+8]=present;
  rows[i*11+9]=Number(bar.time);
  rows[i*11+10]=Number(/^(SH|SZ)\.[036]\d{5}$/.test((bar as Bar&{symbol?:string}).symbol||''));
 });
 const result=wasm.tdx_compute(programs.indexOf(item));
 if(!result)throw Error('通达信公式计算失败');
 return unpackLines(wasm,result,b.length,Object.keys(item.outputs));
}
