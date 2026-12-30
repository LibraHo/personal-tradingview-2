import {useRef,useState,type PointerEvent} from 'react';
import {createPortal} from 'react-dom';
import type {IChartApi,UTCTimestamp} from 'lightweight-charts';
import {freeRange,type Candle,type Pen} from './penComparison';

// Sibling of the chart surface: a brush gesture cannot pan the price scale.
export default function RangeBrush({canvas,chart,bars,second,finish}:{
 canvas:HTMLDivElement;chart:IChartApi;bars:readonly Candle[];second:boolean;finish:(pen:Pen|null)=>void
}){
 const start=useRef<{id:number;x:number}|null>(null);
 const [bounds,show]=useState<[number,number]|null>(null);
 function x(e:PointerEvent<HTMLDivElement>){
  return Math.max(0,Math.min(chart.paneSize().width-1,e.clientX-e.currentTarget.getBoundingClientRect().left));
 }
 function cancel(){start.current=null;show(null)}
 function down(e:PointerEvent<HTMLDivElement>){
  if(e.button!==0||!e.isPrimary||!bars.length)return;
  e.preventDefault();e.stopPropagation();
  const left=x(e);
  e.currentTarget.setPointerCapture(e.pointerId);
  start.current={id:e.pointerId,x:left};
  show([left,left]);
 }
 function up(e:PointerEvent<HTMLDivElement>){
  if(start.current?.id!==e.pointerId)return;
  const a=start.current.x,b=x(e);
  cancel();
  const scale=chart.timeScale();
  const position=(i:number)=>scale.timeToCoordinate(bars[i].time as UTCTimestamp);
  const min=position(0),max=position(bars.length-1),half=scale.options().barSpacing/2;
  if(min===null||max===null||Math.max(a,b)<min-half||Math.min(a,b)>max+half)return finish(null);
  const time=(px:number)=>scale.coordinateToTime(Math.max(min,Math.min(max,px)));
  const from=time(a),to=time(b);
  finish(typeof from==='number'&&typeof to==='number'?freeRange(bars,from,to):null);
 }
 return createPortal(<div className="range-brush" aria-label="拖动框选 K 线区间" onPointerDown={down}
  onPointerMove={e=>{if(start.current?.id===e.pointerId)show([start.current.x,x(e)])}}
  onPointerUp={up} onPointerCancel={cancel} onLostPointerCapture={cancel}>
  {bounds&&<div className={second?'range-box second':'range-box'} style={{left:Math.min(...bounds),width:Math.max(2,Math.abs(bounds[1]-bounds[0]))}}/>}
 </div>,canvas);
}
