import {browserInstance} from './browserModel';
import type {Bar} from './indicators';

export type CapitalPoint={time:number;trade_date:string;values:Record<string,number|null>;weights?:Record<string,{amount:number;volume:number}>};
export type CapitalData={symbol?:string;cycle:string;points:CapitalPoint[];daily_points?:CapitalPoint[];current_price?:number|null;price_asof?:string|null;trade_date?:string|null;currency?:string;stale?:boolean;error?:string;partial?:boolean;gap?:boolean;coverage_start?:number|null;coverage_end?:number|null;sample_count?:number;excluded_count?:number;thresholds?:number[]};
type Candle=Pick<Bar,'time'|'trade_date'|'session'> & {bar_label?:string};
export const isCapitalIndicator=(name:string)=>name==='CAPITAL_FLOW'||name==='CLASSIFIED_VWAP';
export const capitalLines=(name:string)=>name==='CAPITAL_FLOW'?['整体','主力','特大单','大单','中单','小单']:['全部','特大单','大单','中单','小单'];
export function capitalDefaults(name:string,symbol='SH.600519'):Record<string,any>{
 return name==='CAPITAL_FLOW'?{display:'cumulative',lines:['主力','特大单','大单','中单','小单']}:
  {small:symbol.startsWith('US.')?10000:40000,medium:symbol.startsWith('US.')?50000:200000,large:symbol.startsWith('US.')?200000:1000000,direction:'all',lines:['全部','特大单','大单','中单','小单']};
}
export function capitalSettings(name:string,params:string,symbol:string){
 const parsed=JSON.parse(params);
 if(!parsed||typeof parsed!=='object'||Array.isArray(parsed))throw Error('资金指标参数 JSON 无效');
 const p={...capitalDefaults(name,symbol),...parsed};
 if(name==='CLASSIFIED_VWAP'&&(![p.small,p.medium,p.large].every(v=>typeof v==='number'&&Number.isFinite(v)&&v>0&&v<=1e12)||!(p.small<p.medium&&p.medium<p.large)))throw Error('分类金额门槛须递增且大于零');
 if(name==='CLASSIFIED_VWAP'&&!['all','buy','sell'].includes(p.direction))throw Error('成交方向参数无效');
 if(name==='CAPITAL_FLOW'&&!['cumulative','delta'].includes(p.display))throw Error('资金显示方式参数无效');
 if(!Array.isArray(p.lines)||p.lines.some((v:unknown)=>typeof v!=='string'||!capitalLines(name).includes(v)))throw Error('资金指标线条参数无效');
 return p;
}
function dateKey(date:string,period:string){
 if(period==='1mo')return date.slice(0,7);
 if(period==='1w'){
  const d=new Date(date+'T00:00:00Z');d.setUTCDate(d.getUTCDate()-(d.getUTCDay()+6)%7);return d.toISOString().slice(0,10);
 }
 return date;
}
type CapitalEngine = {
 memory: WebAssembly.Memory;
 capital_buffer(length:number):number;
 capital_project(bars:number,labels:number,seconds:number,long:boolean,vwap:boolean,delta:boolean,shift:boolean):number;
};
let engine:CapitalEngine;

export function projectCapital(bars:Candle[],source:CapitalData,period:string,name:string,p:Record<string,any>):Record<string,(number|null)[]>{
 const labels:string[]=[...new Set<string>(Array.isArray(p.lines)?p.lines:capitalLines(name))];
 const result:Record<string,(number|null)[]>=Object.fromEntries(labels.map(label=>[label,Array(bars.length).fill(null)]));
 if(!bars.length||!labels.length)return result;
 const long=['1d','1w','1mo'].includes(period)||bars[0].bar_label==='date';
 const vwap=name==='CLASSIFIED_VWAP';
 const points=vwap&&long?(source.daily_points??[]):source.points;
 if(!points.length)return result;

 // Intern exact date keys once. Date parsing for weekly keys uses the browser's UTC calendar.
 const keys=new Map<string,number>(),dates=new Map<string,{key:number;truncated:boolean}>();
 function group(day:string){
  let entry=dates.get(day);
  if(entry)return entry;
  const key=long?dateKey(day,period):day;
  if(!keys.has(key))keys.set(key,keys.size);
  const start=period==='1mo'?key+'-01':key;
  entry={key:keys.get(key)!,truncated:long&&(period==='1w'||period==='1mo')&&day>start};
  dates.set(day,entry);return entry;
 }
 engine??=browserInstance() as unknown as CapitalEngine;
 const width=3+4*labels.length,length=3*bars.length+width*points.length;
 const address=engine.capital_buffer(length);
 const input=new Float64Array(engine.memory.buffer,address,length);
 let offset=0;
 for(const bar of bars){
  input[offset++]=bar.time;input[offset++]=group(bar.trade_date).key;
  input[offset++]=bar.session!=='regular'?0:bar.bar_label==='end'?2:1;
 }
 for(const point of points){
  const day=group(point.trade_date);
  input[offset++]=point.time;input[offset++]=day.key;input[offset++]=Number(day.truncated);
  for(const label of labels){
   const value=point.values[label],weight=point.weights?.[label];
   input[offset++]=Number(value!=null);input[offset++]=value??0;
   input[offset++]=weight?weight.amount:0;input[offset++]=weight?weight.volume:0;
  }
 }
 const seconds=(Number.parseInt(period)||1)*60;
 const ptr=engine.capital_project(bars.length,labels.length,seconds,long,vwap,name==='CAPITAL_FLOW'&&p.display==='delta',
  vwap&&!long&&bars[0].bar_label==='end');
 const output=new Float64Array(engine.memory.buffer,ptr,2*bars.length*labels.length);
 offset=0;
 for(let i=0;i<bars.length;i++){
  for(const label of labels){
   if(output[offset])result[label][i]=output[offset+1];
   offset+=2;
  }
 }
 return result;
}
