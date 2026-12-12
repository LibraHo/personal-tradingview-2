import {installSeriesHistory,type HistoryEngine} from "./seriesHistory";
import type {IChartApi,IHorzScaleBehavior,Time} from 'lightweight-charts';

type Fields=Record<string,unknown>;
type Slot<T>={time:T;timeWeight:number;originalTime:Time;pointData:Fields};
export type TimeSlotEngine=HistoryEngine & {
 memory:WebAssembly.Memory;
 merge_previous(size:number):number;
 merge_weights():number;
 merge_first_change():number;
 removed_slots(count:number):number;
 compact_slots(size:number):number;
 compact_start():number;
 compact_count():number;
 series_tails(count:number):number;
 series_base_index():number;
};

const development={
 layer:'_private__dataLayer',replace:'_private__replaceTimeScalePoints',sorted:'_private__sortedTimePoints',
 pop:'_internal_popSeriesData',rows:'_private__seriesRowsBySeries',last:'_private__seriesLastTimePoint',
 groups:'_private__pointDataByTimePoint',mapping:'_internal_mapping',index:'_internal_index',time:'_internal_time',
 empty:'_private__emptyUpdateResponse',response:'_private__getUpdateResponse',
 set:'_internal_setSeriesData',remove:'_internal_removeSeries',destroy:'_internal_destroy',behavior:'_private__horzScaleBehavior',
 changes:'_internal_series',timeline:'_internal_timeScale',base:'_internal_baseIndex',data:'_internal_data',info:'_internal_info',
 points:'_internal_points',firstChanged:'_internal_firstChangedPointIndex',
 historical:'_internal_historicalUpdate',append:'_internal_lastBarUpdatedOrNewBarsAddedToTheRight',
};
const production:typeof development={
 layer:'ub',replace:'cg',sorted:'lg',pop:'wg',rows:'hg',last:'ag',groups:'rg',
 set:'og',remove:'if',destroy:'m',behavior:'Pu',changes:'Y_',timeline:'Et',base:'Dc',data:'ue',info:'bg',points:'Sg',firstChanged:'xg',
 mapping:'ng',index:'$n',time:'wt',empty:'Mg',response:'dg',historical:'fg',append:'Va',
};

// The browser keeps references to custom data and plot rows shared by the series API.
export function installSlotUpdates<T>(chart:IChartApi,engine:TimeSlotEngine,axis:IHorzScaleBehavior<Time>,key:(time:T)=>number,
 dev:boolean,refresh:(slots:Slot<T>[],start:number)=>void){
 const f=dev?development:production;
 // The public API consumes host-shaped update messages. Own the registry and
 // its lifecycle before the first series is added to the chart.
 const bySeries=new Map<Fields,Fields[]>();
 const groups=new Map<number,Fields>();
 const lastTime=new Map<Fields,T>();
 const layer:Fields={
  [f.behavior]:axis,[f.sorted]:[],[f.rows]:bySeries,[f.groups]:groups,[f.last]:lastTime,
 };
 function empty(){
  const ptr=engine.series_tails(bySeries.size);
  const tails=new Float64Array(engine.memory.buffer,ptr,bySeries.size);
  let i=0;
  for(const rows of bySeries.values())tails[i++]=(rows.at(-1)?.[f.index] as number|undefined)??0;
  const base=engine.series_base_index();
  return {[f.changes]:new Map<Fields,Fields>(),[f.timeline]:{[f.base]:base<0?null:base}};
 }
 layer[f.empty]=empty;
 layer[f.response]=(series:Fields,first:number,info:Fields|undefined)=>{
  const response=empty();
  const changes=response[f.changes] as Map<Fields,Fields>;
  if(first!==-1){
   for(const [source,rows] of bySeries)changes.set(source,{[f.data]:rows,[f.info]:source===series?info:undefined});
   const timeline=response[f.timeline] as Fields;
   timeline[f.points]=layer[f.sorted];
   timeline[f.firstChanged]=first;
  }
  if(!changes.has(series))changes.set(series,{[f.data]:bySeries.get(series)??[],[f.info]:info});
  return response;
 };
 layer[f.remove]=(series:Fields)=>(layer[f.set] as (s:Fields,rows:Fields[])=>unknown)(series,[]);
 layer[f.destroy]=()=>{groups.clear();bySeries.clear();lastTime.clear();layer[f.sorted]=[]};
 (chart as unknown as Fields)[f.layer]=layer;
 const invalidateGroups=installSeriesHistory(layer,engine,key,dev);
 const mapping=(group:Fields)=>group[f.mapping] as Map<Fields,Fields>;
 function assign(group:Fields,index:number){
  group[f.index]=index;
  for(const row of mapping(group).values())row[f.index]=index;
 }
 layer[f.replace]=(next:Slot<T>[])=>{
  const previous=layer[f.sorted] as Slot<T>[];
  const oldPtr=engine.merge_previous(previous.length);
  const old=new Float64Array(engine.memory.buffer,oldPtr,previous.length*2);
  for(let i=0;i<previous.length;i++){
   old[i*2]=key(previous[i].time);
   old[i*2+1]=previous[i].timeWeight;
  }
  const weightsPtr=engine.merge_weights();
  const weights=new Uint8Array(engine.memory.buffer,weightsPtr,next.length);
  const first=engine.merge_first_change();
  for(let i=0;i<next.length;i++){
   next[i].timeWeight=weights[i];
   assign(next[i].pointData,i);
   // A full replacement can recreate groups without changing any timestamps.
   // Future insertions still need the new live collection of series members.
   if(first===-1)previous[i].pointData=next[i].pointData;
  }
  if(first!==-1)layer[f.sorted]=next;
  return first;
 };
 layer[f.pop]=(series:Fields,count:number)=>{
  invalidateGroups();
  const bySeries=layer[f.rows] as Map<Fields,Fields[]>,rows=bySeries.get(series);
  if(!rows||count<=0)return [[],(layer[f.empty] as ()=>unknown).call(layer)];
  const popped=rows.splice(-Math.min(count,rows.length)).reverse();
  const last=layer[f.last] as Map<Fields,T>;
  if(rows.length)last.set(series,rows[rows.length-1][f.time] as T);
  else last.delete(series);
  const groups=layer[f.groups] as Map<number,Fields>;
  const removed:number[]=[];
  for(const row of popped){
   const time=key(row[f.time] as T),group=groups.get(time);
   if(!group)continue;
   const members=mapping(group);
   members.delete(series);
   if(!members.size){groups.delete(time);removed.push(group[f.index] as number)}
  }
  const slots=layer[f.sorted] as Slot<T>[];
  if(removed.length){
   const ptr=engine.removed_slots(removed.length);
   new Uint32Array(engine.memory.buffer,ptr,removed.length).set(removed);
   const sourcePtr=engine.compact_slots(slots.length),start=engine.compact_start();
   const sources=new Uint32Array(engine.memory.buffer,sourcePtr,engine.compact_count());
   for(let i=0;i<sources.length;i++){
    const destination=start+i,slot=slots[sources[i]];
    slots[destination]=slot;
    assign(slot.pointData,destination);
   }
   slots.length=start+sources.length;
   refresh(slots,start);
  }
  // Keep the original update event contract for consumers of the host API.
  const response=layer[f.response] as (s:Fields,index:number,info:Fields)=>unknown;
  return [popped,response.call(layer,series,slots.length-1,{[f.historical]:false,[f.append]:false})];
 };
}
