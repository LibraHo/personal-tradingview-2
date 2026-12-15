import {channelOffset,zoneKind,textNote} from './drawingNames';
import {selectedDrawings} from './drawingRecords';
import {drawingRatio,drawingStyle,fibPrice} from './drawingValues';
import type {DrawingGeometry} from './trendGeometry';
export type DrawingPoint={time:number;price:number};
export type DrawingKind='horizontal'|'trend'|'fib'|'measure';
export type MeasureAxis='horizontal'|'vertical';
export type MeasureDrawing=DrawingStyle&{id:string;axis:MeasureAxis;points:[DrawingPoint,DrawingPoint]};
export const measureNames={horizontal:'水平测量',vertical:'垂直测量'};

export function measurePoints(axis:MeasureAxis,start:DrawingPoint,end:DrawingPoint):MeasureDrawing['points'] {
 return [start,axis==='horizontal'?{time:end.time,price:start.price}:{time:start.time,price:end.price}];
}

export {measureLabel} from './drawingValues';
export type DrawingStyle={periods?:string[];color?:string;lineWidth?:1|2|3|4;lineStyle?:0|1|2;visible?:boolean;timeframeScope?:'current'|'all'};
export type HorizontalDrawing=DrawingStyle&{id:string;price:number};
export type TrendDrawing=DrawingStyle&{id:string;points:DrawingPoint[];extend?:'none'|'left'|'right'|'both'};
export type FibDrawing=DrawingStyle&{id?:string;points:DrawingPoint[];levels?:number[];levelColors?:Record<string,string>};
export type DrawingSelection={kind:DrawingKind;id:string};
export function newDrawingId(){return `d-${Date.now().toString(36)}-${Math.random().toString(36).slice(2,10)}`}
export {drawingStyle};
export {drawingsForPeriod,updateDrawingRecords} from './drawingScope';
export function normalizeDrawingRecords(value:unknown,kind:'horizontal'):Record<string,HorizontalDrawing[]>;
export function normalizeDrawingRecords(value:unknown,kind:'trend'):Record<string,TrendDrawing[]>;
export function normalizeDrawingRecords(value:unknown,kind:'fib'):Record<string,FibDrawing[]>;
export function normalizeDrawingRecords(value:unknown,kind:'measure'):Record<string,MeasureDrawing[]>;
export function normalizeDrawingRecords(value:unknown,kind:DrawingKind):Record<string,any[]> {
 if(!value||typeof value!=='object'||Array.isArray(value))return {};
 return Object.fromEntries(Object.entries(value).filter(([,v])=>Array.isArray(v)).map(([key,items])=>{
  const rows=selectedDrawings(key,items,kind).map(({id,raw,price,points,fields,levels})=>{
   const base={id,...drawingStyle(raw,kind)};
   if(kind==='horizontal')return {...base,price};
   const clean=points.map(({time,price})=>({time,price}));
   if(kind==='fib')return {...base,points:clean,...(levels?{levels}:{}),levelColors:normalizeLevelColors(raw.levelColors)};
   if(kind==='measure')return {...base,...fields,points:clean};
   return {...base,points:clean,...fields};
  });return [key,rows];
 }));
}
export const DEFAULT_FIB_LEVELS=[0,.236,.382,.5,.618,.786,1];
function normalizeLevelColors(value:unknown):Record<string,string>{
 if(!value||typeof value!=='object'||Array.isArray(value))return {};
 return Object.fromEntries(Object.entries(value).filter(([ratio,color])=>ratio.trim()!==''&&drawingRatio(Number(ratio))&&typeof color==='string'&&/^#[0-9a-f]{6}$/i.test(color)).map(([ratio,color])=>[String(Number(ratio)),color as string]));
}
export function fibPrices(drawing:FibDrawing){
 if(!Array.isArray(drawing.points)||drawing.points.length!==2||drawing.points.some(p=>!p||!Number.isFinite(p.price)||!Number.isFinite(p.time))||drawing.points[0].time===drawing.points[1].time)return [];
 const [a,b]=drawing.points;
 const colors=normalizeLevelColors(drawing.levelColors),fallback=drawingStyle(drawing,'fib').color;
 return (drawing.levels||DEFAULT_FIB_LEVELS).filter(drawingRatio).map(r=>({ratio:r,price:fibPrice(a.price,b.price,r),color:colors[String(r)]||fallback}));
}
export function hitTestDrawing(geometry:DrawingGeometry,point:{x:number;y:number},horizontal:HorizontalDrawing[],trends:TrendDrawing[],fibos:FibDrawing[],priceToY:(price:number)=>number|null,timeToX:(time:number)=>number|null,measures:MeasureDrawing[]=[]):DrawingSelection|null {
 let best=Infinity,selected:DrawingSelection|null=null;
 const consider=(kind:DrawingKind,id:string,distance:number)=>{
  if(geometry.nearer_drawing(distance,best)){best=distance;selected={kind,id}}
 };
 for(const line of measures){
  if(line.visible===false)continue;
  const [a,b]=line.points;
  const x1=timeToX(a.time),x2=timeToX(b.time),y1=priceToY(a.price),y2=priceToY(b.price);
  if(x1===null||x2===null||y1===null||y2===null)continue;
  const distance=geometry.measure_distance(point.x,point.y,x1,y1,x2,y2);
  consider('measure',line.id,distance);
 }
 const horizontalHit=(price:number,kind:DrawingKind,id:string)=>{const y=priceToY(price);if(y!==null)consider(kind,id,geometry.level_distance(point.y,y))};
 for(const line of horizontal)if(line.visible!==false)horizontalHit(line.price,'horizontal',line.id);
 for(const line of trends){
  if(line.visible===false||line.points.length!==2)continue;
  const [a,b]=[...line.points].sort((a,b)=>a.time-b.time),x1=timeToX(a.time),x2=timeToX(b.time),y1=priceToY(a.price),y2=priceToY(b.price);
  if(x1===null||x2===null||y1===null||y2===null)continue;
  if(textNote(line.id)){
   const dx=Math.max(0,Math.abs(point.x-x1)-textNote(line.id).length*6-6);
   const dy=Math.max(0,Math.abs(point.y-y1-(y1>32?-16:16))-10);
   consider('trend',line.id,Math.min(Math.hypot(point.x-x1,point.y-y1),Math.hypot(dx,dy)));continue;
  }
  const offset=channelOffset(line.id);
  if(offset){
   const u=priceToY(a.price+offset),v=priceToY(b.price+offset);
   if(u!==null&&v!==null)for(const k of [0,.5,1])consider('trend',line.id,geometry.ray_distance(point.x,point.y,x1,y1+k*(u-y1),x2,y2+k*(v-y2),false,false));
   continue;
  }
  if(zoneKind(line.id)){
   const top=Math.min(y1,y2),bottom=Math.max(y1,y2);
   const dx=Math.abs(point.x-Math.max(x1,Math.min(x2,point.x))),dy=Math.abs(point.y-Math.max(top,Math.min(bottom,point.y)));
   consider('trend',line.id,dx||dy?Math.hypot(dx,dy):Math.min(point.x-x1,x2-point.x,point.y-top,bottom-point.y));continue;
  }
  const distance=geometry.ray_distance(point.x,point.y,x1,y1,x2,y2,
   line.extend==='left'||line.extend==='both',line.extend==='right'||line.extend==='both');
  consider('trend',line.id,distance);
 }
 for(const fib of fibos)if(fib.visible!==false&&fib.id)for(const level of fibPrices(fib))horizontalHit(level.price,'fib',fib.id);
 return selected;
}
