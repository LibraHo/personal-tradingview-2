import {installSeriesHistory,type HistoryEngine} from "./seriesHistory";
import type {IChartApi,Time} from 'lightweight-charts';

type Fields=Record<string,unknown>;
type Slot<T>={time:T;timeWeight:number;originalTime:Time;pointData:Fields};
export type TimeSlotEngine=HistoryEngine & {
 memory:WebAssembly.Memory;
 merge_previous(size:number):number;
 merge_times(size:number):number;
 merge_weights():number;
 merge_first_change():number;
 removed_slots(count:number):number;
 compact_slots(size:number):number;
 compact_start():number;
 compact_count():number;
};

const development={
 layer:'_private__dataLayer',replace:'_private__replaceTimeScalePoints',sorted:'_private__sortedTimePoints',
 pop:'_internal_popSeriesData',rows:'_private__seriesRowsBySeries',last:'_private__seriesLastTimePoint',
 groups:'_private__pointDataByTimePoint',mapping:'_internal_mapping',index:'_internal_index',time:'_internal_time',
 empty:'_private__emptyUpdateResponse',response:'_private__getUpdateResponse',
 historical:'_internal_historicalUpdate',append:'_internal_lastBarUpdatedOrNewBarsAddedToTheRight',
};
const production:typeof development={
 layer:'ub',replace:'cg',sorted:'lg',pop:'wg',rows:'hg',last:'ag',groups:'rg',
 mapping:'ng',index:'$n',time:'wt',empty:'Mg',response:'dg',historical:'fg',append:'Va',
};

// The browser keeps references to custom data and plot rows shared by the series API.
export function installSlotUpdates<T>(chart:IChartApi,engine:TimeSlotEngine,key:(time:T)=>number,
 dev:boolean,refresh:(slots:Slot<T>[],start:number)=>void){
 const f=dev?development:production;
 const layer=(chart as unknown as Fields)[f.layer] as Fields;
 if(typeof layer?.[f.replace]!=='function'||typeof layer[f.pop]!=='function'){
  throw Error('Unsupported chart time-slot storage');
 }
 const invalidateGroups=installSeriesHistory(layer,engine,key,dev);
 const mapping=(group:Fields)=>group[f.mapping] as Map<Fields,Fields>;
 function assign(group:Fields,index:number){
  group[f.index]=index;
  for(const row of mapping(group).values())row[f.index]=index;
 }
 layer[f.replace]=(next:Slot<T>[])=>{
  const previous=layer[f.sorted] as Slot<T>[];
  const oldPtr=engine.merge_previous(previous.length),nextPtr=engine.merge_times(next.length);
  const old=new Float64Array(engine.memory.buffer,oldPtr,previous.length*2);
  const times=new Float64Array(engine.memory.buffer,nextPtr,next.length);
  for(let i=0;i<previous.length;i++){
   old[i*2]=key(previous[i].time);
   old[i*2+1]=previous[i].timeWeight;
  }
  for(let i=0;i<next.length;i++)times[i]=key(next[i].time);
  const weightsPtr=engine.merge_weights();
  const weights=new Uint8Array(engine.memory.buffer,weightsPtr,next.length);
  const first=engine.merge_first_change();
  for(let i=0;i<next.length;i++){
   next[i].timeWeight=weights[i];
   assign(next[i].pointData,i);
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
