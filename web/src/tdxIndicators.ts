import {tdxMetadata,tdxScope} from './indicatorRules';
import {indicatorEngine, unpackLines} from './indicatorMath';
import {inputIssue} from './indicatorInputs';
import {loadWasm} from './loadWasm';
import intradayUrl from './wasm/intraday.wasm?url';
import {intradaySix} from './intradaySix';
import spec from '../../app/tdx_formulas.json';
import type {Bar} from './indicators';
type V=(number|null)[];
export type TdxEntry={label:string;pane:'main'|'separate';description:string;source?:string;symbolPattern?:string;market?:'CN'|'US';period?:string;outputs:Record<string,string|null>;plots:Record<string,{kind:string;color:string;label?:string}>;signals:Record<string,{text:string;color:string;down?:boolean;shape?:'circle'}>};
export const graphCatalog=spec.indicators as unknown as Record<string,TdxEntry>;
export const tdxCatalog:Record<string,TdxEntry>={...graphCatalog,...intradaySix};
export const fixedPeriodLabel=(period:string)=>period==='1m'?'1分钟':tdxMetadata.labels[period]||period;
export const isChiefResonance=(name:string)=>tdxMetadata.resonance.includes(name);
// The picker projects the catalog on every render. Cache a bounded set of
// decisions, including the dynamic market and symbol rules in the key.
const availability=new Map<string,boolean>();
export function tdxAvailable(name:string,marketOrSymbol:string){
 const item=tdxCatalog[name];
 const key=JSON.stringify([name,marketOrSymbol,item?.market,item?.symbolPattern]);
 const previous=availability.get(key);
 if(previous!==undefined)return previous;
 const available=tdxScope(name,item,[marketOrSymbol]).available;
 if(availability.size>=1024)availability.clear();
 availability.set(key,available);
 return available;
}
const programs = Object.values(graphCatalog);
const sessionEngine=new WebAssembly.Instance(await loadWasm(intradayUrl)).exports as unknown as {
 memory:WebAssembly.Memory;tdx_rows(n:number):number;intraday_six(plan:number):number;
};
let initialized = false;
export function computeTdx(b:(Bar&{symbol?:string;period?:string})[],name:string):Record<string,V>|null{
 if(name==='INSTITUTION_TREND'){
  const issue=inputIssue(b,name,'{}');
  if(issue)throw Error(issue);
 }
 const item=tdxCatalog[name];if(!item)return null;
 const symbols=new Set<string>(),periods=new Set<string>();
 for(const bar of b){
  symbols.add(bar.symbol||'');
  if(bar.period)periods.add(bar.period);
 }
 const scope=tdxScope(name,item,[...symbols],[...periods]);
 if(!scope.available)return Object.fromEntries(Object.keys(item.outputs).map(key=>[key,b.map(()=>null)]));
 const shares=new Set(scope.shares);
 const wasm = indicatorEngine();
 const sessionPlan=Object.keys(intradaySix).indexOf(name);
 if(sessionPlan<0 && !initialized){
  const source=new TextEncoder().encode(JSON.stringify([spec.nodes,programs.map(p=>Object.values(p.outputs))]));
  const ptr=wasm.tdx_source(source.length);
  new Uint8Array(wasm.memory.buffer,ptr,source.length).set(source);
  if(!wasm.tdx_compile())throw Error('通达信公式定义无效');
  initialized=true;
 }
 const engine=sessionPlan>=0?sessionEngine:wasm;
 const ptr=engine.tdx_rows(b.length);
 const rows=new Float64Array(engine.memory.buffer,ptr,b.length*11);
 b.forEach((bar,i)=>{
  const turnover=bar.turnover;
  const values=[bar.open,bar.high,bar.low,bar.close,bar.volume,
   typeof turnover==='number' && Number.isFinite(turnover) && turnover>0 ? turnover:null,
   bar.fields?.chip_winner_95??null,bar.fields?.chip_cost_85??null];
  let present=0;
  values.forEach((v,j)=>{if(v!==null)present|=1<<j;rows[i*11+j]=Number(v)});
  rows[i*11+8]=present;
  rows[i*11+9]=Number(bar.time);
  rows[i*11+10]=Number(shares.has(bar.symbol||''));
 });
 const result=sessionPlan>=0?sessionEngine.intraday_six(sessionPlan):wasm.tdx_compute(programs.indexOf(item));
 if(!result)throw Error('通达信公式计算失败');
 return unpackLines(engine,result,b.length,Object.keys(item.outputs));
}
