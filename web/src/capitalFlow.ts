import {workspaceView} from './workspaceModel';
import {browserInstance} from './browserModel';
import type {Bar} from './indicators';

export type CapitalPoint={time:number;trade_date:string;values:Record<string,number|null>;weights?:Record<string,{amount:number;volume:number}>};
export type CapitalData={symbol?:string;cycle:string;points:CapitalPoint[];daily_points?:CapitalPoint[];current_price?:number|null;price_asof?:string|null;trade_date?:string|null;currency?:string;stale?:boolean;error?:string;partial?:boolean;gap?:boolean;coverage_start?:number|null;coverage_end?:number|null;sample_count?:number;excluded_count?:number;thresholds?:number[]};
type Candle=Pick<Bar,'time'|'trade_date'|'session'> & {bar_label?:string};
function capital<T>(op:string,data:object={}){
 return workspaceView<T>('capital_control',{op,...data});
}
const catalog=capital<Record<string,string[]>>('catalog');
export const isCapitalIndicator=(name:string)=>Object.hasOwn(catalog,name);
export const capitalLines=(name:string)=>[...(catalog[name]??catalog.CLASSIFIED_VWAP)];
export const capitalDefaults=(name:string,symbol='SH.600519')=>capital<Record<string,any>>('defaults',{name,symbol});
export const validThresholds=(params:object)=>capital<boolean>('thresholds',{params});
export const capitalPoll=(symbol:string,period:string,names:string[])=>capital<number>('poll',{symbol,period,names});
export function capitalSchedule(interval:number,status:number,ok:boolean,retry=0){
 return capital<{delay:number;hold:number;timeout:number}>('schedule',{interval,status,ok,retry});
}
function checked<T extends object>(op:string,data:object){
 const result=capital<T|{error:string}>(op,data);
 if('error' in result)throw Error(result.error);
 return result;
}
export function capitalSettings(name:string,params:string,symbol:string){
 return checked<{params:Record<string,any>}>('settings',{name,symbol,params:JSON.parse(params)}).params;
}
export function capitalEditor(name:string,params:object){
 return checked<{params:Record<string,any>}>('edit',{name,params}).params;
}
export function capitalRequest(name:string,params:string,symbol:string,period:string){
 const plan=checked<{path:string;query:[string,string|number][]}>('request',{name,params:JSON.parse(params),symbol,period});
 const query=new URLSearchParams({symbol});
 for(const [key,value] of plan.query)query.set(key,String(value));
 return plan.path+'?'+query;
}
type PaneLine={label:string;reference:boolean;visible:boolean;lastValueVisible:boolean;pointMarkersVisible:boolean;price?:number|null};
type PanePlan={lines:PaneLine[];priceFormat:{type:'volume'}|{type:'price';precision:number;minMove:number};issue:string};
export function capitalPanePlan(name:string,target:number,symbol?:string,period?:string,basis?:string,
 lines?:string[],currentPrice?:number|null){
 return capital<PanePlan>('pane',{name,target,symbol,period,basis,lines,currentPrice});
}

type Projection={long:boolean;vwap:boolean;daily:boolean;grouping:boolean;delta:boolean;shift:boolean;seconds:number};
type CapitalEngine = {
 memory: WebAssembly.Memory;
 capital_buffer(length:number):number;
 capital_last_sample():number;
 capital_project(bars:number,labels:number,seconds:number,long:boolean,vwap:boolean,delta:boolean,shift:boolean):number;
};
let engine:CapitalEngine;

export function projectCapital(bars:Candle[],source:CapitalData,period:string,name:string,p:Record<string,any>){
 return capitalProjection(bars,source,period,name,p).projected;
}

export function capitalProjection(bars:Candle[],source:CapitalData,period:string,name:string,p:Record<string,any>){
 const labels:string[]=[...new Set<string>(Array.isArray(p.lines)?p.lines:capitalLines(name))];
 const result:Record<string,(number|null)[]>=Object.fromEntries(labels.map(label=>[label,Array(bars.length).fill(null)]));
 if(!bars.length||!labels.length)return {projected:result,last:-1};
 const plan=capital<Projection>('projection',{name,period,label:bars[0].bar_label,display:p.display});
 const points=plan.daily?(source.daily_points??[]):source.points;
 if(!points.length)return {projected:result,last:-1};

 // Only distinct calendar dates cross the JSON boundary. Samples stay binary.
 const dates=new Map<string,number>();
 function dayId(day:string){
  if(!dates.has(day))dates.set(day,dates.size);
  return dates.get(day)!;
 }
 let groups:[number,boolean][]|undefined;
 if(plan.grouping){
  for(const bar of bars)dayId(bar.trade_date);
  for(const point of points)dayId(point.trade_date);
  groups=capital('groups',{period,dates:[...dates.keys()]});
 }
 engine??=browserInstance() as unknown as CapitalEngine;
 const width=3+4*labels.length,length=3*bars.length+width*points.length;
 const address=engine.capital_buffer(length);
 const input=new Float64Array(engine.memory.buffer,address,length);
 let offset=0;
 for(const bar of bars){
  const day=dayId(bar.trade_date);
  input[offset++]=bar.time;input[offset++]=groups?.[day][0]??day;
  input[offset++]=bar.session!=='regular'?0:bar.bar_label==='end'?2:1;
 }
 for(const point of points){
  const day=dayId(point.trade_date);
  input[offset++]=point.time;input[offset++]=groups?.[day][0]??day;input[offset++]=Number(groups?.[day][1]??false);
  for(const label of labels){
   const value=point.values[label],weight=point.weights?.[label];
   input[offset++]=Number(value!=null);input[offset++]=value??0;
   input[offset++]=weight?weight.amount:0;input[offset++]=weight?weight.volume:0;
  }
 }
 const ptr=engine.capital_project(bars.length,labels.length,plan.seconds,plan.long,plan.vwap,plan.delta,plan.shift);
 const output=new Float64Array(engine.memory.buffer,ptr,2*bars.length*labels.length);
 offset=0;
 for(let i=0;i<bars.length;i++){
  for(const label of labels){
   if(output[offset])result[label][i]=output[offset+1];
   offset+=2;
  }
 }
 return {projected:result,last:engine.capital_last_sample()};
}

export type CapitalResult={data?:CapitalData;error?:string;request:string};
export type CapitalReply={ok:boolean;data?:CapitalData & {detail?:unknown};failure?:string};
export function capitalReply(request:string,previous:CapitalResult|undefined,reply:CapitalReply):CapitalResult{
 const {ok,data,failure}=reply;
 const plan=capital<{source:'sample'|'prior'|'none';error:string}>('reply',{
  ok,points:Array.isArray(data?.points),same:previous?.request===request,
  stale:data?.stale,error:data?.error,detail:typeof data?.detail==='string'?data.detail:undefined,failure,
 });
 return {request,error:plan.error,data:plan.source==='sample'?data:plan.source==='prior'?previous?.data:undefined};
}

type Coverage={text:string}|{zone:string;prefix:string;suffix:string};
type Readout={title:string;label:string;role:'alert'|'status'|null;message:string;
 divisor:number;digits:number;coverage:Coverage|null};
export function capitalReadout(name:string,symbol:string,period:string,settings:Record<string,any>|null,
 result:CapitalResult|undefined,issue:string|undefined,hover:number|null,date?:string){
 const data=result?.data;
 // Transfer only the selected point's metadata, even as the crosshair moves.
 return capital<Readout>('readout',{
  name,symbol,period,display:settings?.display,direction:settings?.direction,issue,hover,date,
  received:!!result,error:result?.error,sample:!!data,cycle:data?.cycle,currency:data?.currency,
  points:data?.points.length,days:data?.daily_points?.length,tradeDate:data?.trade_date,
  count:data?.sample_count,excluded:data?.excluded_count,gap:data?.gap,
 });
}
