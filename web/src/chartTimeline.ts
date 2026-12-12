import {installCrosshairPosition,type CursorEngine} from './crosshairPosition';
import {installSlotUpdates,type TimeSlotEngine} from './timeSlotUpdates';
import {installTimeCoordinates} from './timeCoordinates';
import type {IChartApi,IHorzScaleBehavior,Time} from 'lightweight-charts';
import {registerTimeline} from './chartViewport';

type TimePoint<T>={time:T;originalTime:Time};
type IndexEngine=CursorEngine & Parameters<typeof installTimeCoordinates>[1] & TimeSlotEngine & {
 memory:WebAssembly.Memory;
 timeline_resize(size:number):number;
 timeline_find(key:number,nearest:boolean):number;
 timeline_at(index:number):number;
 timeline_boundary(index:number,upper:boolean):number;
};

export function installTimeline<T>(chart:IChartApi,module:WebAssembly.Module,axis:IHorzScaleBehavior<Time>,key:(time:T)=>number,dev:boolean){
 const api=chart.timeScale();
 const fields=dev?{scale:'_private__timeScale',update:'_internal_update',find:'_internal_timeToIndex'}:
  {scale:'ia',update:'Pt',find:'Mc'};
 // These are the time-scale hooks of the pinned Lightweight Charts 5.2.1 host.
 const host=(api as unknown as Record<string,Record<string,Function>>)[fields.scale];
 if(typeof host?.[fields.find]!=='function')throw Error('Unsupported chart timeline host');
 const engine=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as IndexEngine;
 installTimeCoordinates(host,engine,dev);
 installCrosshairPosition(chart,engine,dev);
 let points:TimePoint<T>[]=[];
 function fill(next:TimePoint<T>[],start:number){
  const ptr=engine.timeline_resize(next.length);
  const keys=new Float64Array(engine.memory.buffer,ptr,next.length);
  for(let i=start;i<next.length;i++)keys[i]=key(next[i].time);
 }
 installSlotUpdates(chart,engine,axis,key,dev,(next,start)=>{if(next===points)fill(next,start)});
 host[fields.update]=(next:TimePoint<T>[],changed:number)=>{
  const start=Number.isInteger(changed)&&changed>=0&&changed<=points.length&&changed<=next.length?changed:0;
  fill(next,start);
  points=next;
  const scale=host as Record<string,any>;
  scale[dev?'_private__visibleRangeInvalidated':'Xu']=true;
  scale[dev?'_private__points':'Yu']=next;
  scale[dev?'_private__tickMarks':'Ku'][dev?'_internal_setTimeScalePoints':'Au'](next,start);
  scale[dev?'_private__correctOffset':'Rc']();
 };
 host[fields.find]=(time:T,nearest=false)=>{
  const index=engine.timeline_find(key(time),nearest);
  return index<0?null:index;
 };
 const dateRange=dev?'_internal_timeRangeForLogicalRange':'Cc';
 const indexRange=dev?'_internal_logicalRangeForTimeRange':'kc';
 host[dateRange]=(range:{from:number;to:number})=>{
  const from=points[engine.timeline_boundary(range.from,false)],to=points[engine.timeline_boundary(range.to,true)];
  if(!from||!to)throw Error('Value is null');
  return {from,to};
 };
 host[indexRange]=(range:{from:T;to:T})=>{
  const from=engine.timeline_find(key(range.from),true);
  if(from<0)throw Error('Value is null');
  const to=engine.timeline_find(key(range.to),true);
  if(to<0)throw Error('Value is null');
  return {from,to};
 };
 registerTimeline(api,index=>{
  const original=points[index]?.originalTime;
  return typeof original==='number'?engine.timeline_at(index) as Time:original??null;
 });
}
