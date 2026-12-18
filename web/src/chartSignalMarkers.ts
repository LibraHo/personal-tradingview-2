import {seriesMarkers} from './seriesMarkers';
import {type IChartApi,type ISeriesApi,type MouseEventParams,type SeriesMarker,type Time} from 'lightweight-charts';

import {plotGeometry} from './plotGeometry';

/** Keep every symbol. Give text at the crosshair first choice of horizontal space. */
export function chartSignalMarkers(chart:IChartApi,module:WebAssembly.Module,series:ISeriesApi<any>,markers:SeriesMarker<Time>[]){
 const hidden=markers.map(marker=>marker.text?{...marker,text:undefined}:marker);
 const plugin=seriesMarkers(chart,module,series,hidden);
 if(!markers.some(marker=>marker.text))return plugin;
 const scale=chart.timeScale(),ctx=document.createElement('canvas').getContext('2d')!;
 const {fontSize,fontFamily}=chart.options().layout;
 ctx.font=fontSize+'px '+fontFamily;
 const kernel=plotGeometry(module),groups=new Map<Time,number>();
 const labels=markers.flatMap((marker,index)=>{
  if(!marker.text)return [];
  let group=groups.get(marker.time);
  if(group===undefined){group=groups.size;groups.set(marker.time,group)}
  return [{index,time:marker.time,group,half:ctx.measureText(marker.text).width/2+3}];
 });
 let hover:Time|undefined,frame=0,previous=new Set<number>();
 function layout(){
  frame=0;
  const ptr=kernel.signal_labels(labels.length),input=new Float64Array(kernel.memory.buffer,ptr,labels.length*3);
  labels.forEach((label,i)=>{
   input[i*3]=scale.timeToCoordinate(label.time)??NaN;
   input[i*3+1]=label.half;
   input[i*3+2]=label.group;
  });
  const result=kernel.select_signal_labels(scale.width(),hover===undefined?-1:groups.get(hover)??-1);
  const mask=new Uint8Array(kernel.memory.buffer,result,labels.length),chosen=new Set<number>();
  labels.forEach((label,i)=>{if(mask[i])chosen.add(label.index)});
  if(chosen.size===previous.size&&[...chosen].every(index=>previous.has(index)))return;
  previous=chosen;
  plugin.setMarkers(hidden.map((marker,index)=>chosen.has(index)?markers[index]:marker));
 }
 function schedule(){if(!frame)frame=requestAnimationFrame(layout)}
 function cross(event:MouseEventParams<Time>){
  const next=event.time!==undefined&&groups.has(event.time)?event.time:undefined;
  if(next!==hover){hover=next;schedule()}
 }
 scale.subscribeVisibleLogicalRangeChange(schedule);
 scale.subscribeSizeChange(schedule);
 chart.subscribeCrosshairMove(cross);
 // Live bar updates replace the primitive. Resolve labels before its first paint.
 if(scale.width()>0&&scale.getVisibleLogicalRange())layout();
 else schedule();
 return {detach(){
  cancelAnimationFrame(frame);
  chart.unsubscribeCrosshairMove(cross);
  scale.unsubscribeVisibleLogicalRangeChange(schedule);
  scale.unsubscribeSizeChange(schedule);
  plugin.detach();
 }};
}
