import {browserInstance} from './browserModel';
import type {DrawingKind,DrawingStyle,MeasureDrawing} from './drawingTools';

type Kernel={
 memory:WebAssembly.Memory;
 measure_slot_begin(size:number,time:number):number;
 measure_slot_sample(value:number):number;
 measure_slot_end():void;
 measure_nearest(right:number,time:number,leftTime:number,rightTime:number):number;
 measure_price_label(start:number,end:number):number;
 measure_slot_label(a:number,b:number):number;
 measure_label_len():number;
 drawing_color(kind:number):number;
 drawing_pen(kind:number,width:number,style:number):number;
 drawing_anchors(kind:number,axis:number,t1:number,p1:number,t2:number,p2:number):boolean;
 drawing_ratio(r:number):boolean;
 drawing_fib_price(start:number,end:number,ratio:number):number;
};
let instance:Kernel;
const core=()=>instance??=browserInstance() as unknown as Kernel;
const decoder=new TextDecoder();

const kinds={horizontal:0,trend:1,fib:2,measure:3};
const number=(value:unknown)=>typeof value==='number'?value:NaN;

export function drawingStyle(raw:DrawingStyle,kind:DrawingKind){
 const k=core(),id=kinds[kind];
 const color=typeof raw.color==='string'&&/^#[0-9a-f]{6}$/i.test(raw.color)
  ?raw.color:decoder.decode(new Uint8Array(k.memory.buffer,k.drawing_color(id),7));
 const pen=k.drawing_pen(id,Number(raw.lineWidth),raw.lineStyle==null?NaN:Number(raw.lineStyle));
 return {color,lineWidth:(pen&255) as 1|2|3|4,lineStyle:(pen>>8) as 0|1|2,
  visible:raw.visible!==false,timeframeScope:raw.timeframeScope==='all'?'all' as const:'current' as const};
}

export function validLevel(price:unknown){
 return !!core().drawing_anchors(kinds.horizontal,0,0,number(price),0,0);
}

export function validAnchors(kind:DrawingKind,axis:unknown,points:any){
 if(!Array.isArray(points)||points.length!==2)return false;
 const [a,b]=points;
 return !!core().drawing_anchors(kinds[kind],axis==='horizontal'?1:axis==='vertical'?2:0,
  number(a?.time),number(a?.price),number(b?.time),number(b?.price));
}

export function drawingRatio(value:unknown):value is number {
 return typeof value==='number' && !!core().drawing_ratio(value);
}
export function fibPrice(start:number,end:number,ratio:number){
 return core().drawing_fib_price(start,end,ratio);
}

function nearest(k:Kernel,times:readonly number[],time:number){
 if(!times.length||time<times[0]||time>times[times.length-1])return -1;
 let probe=k.measure_slot_begin(times.length,time);
 try{
  while(probe>=0)probe=k.measure_slot_sample(times[probe]);
  const right=-probe-1;
  return right===0?0:k.measure_nearest(right,time,times[right-1],times[right])>>>0;
 }finally{k.measure_slot_end()}
}
export function measureLabel(line:MeasureDrawing,times:readonly number[],formatTime:(time:number)=>string){
 const [start,end]=line.points,k=core();
 const read=(ptr:number)=>decoder.decode(new Uint8Array(k.memory.buffer,ptr,k.measure_label_len()));
 if(line.axis==='vertical')return read(k.measure_price_label(start.price,end.price));
 const a=nearest(k,times,start.time),b=nearest(k,times,end.time);
 const count=read(k.measure_slot_label(a,b));
 return `${count} · ${formatTime(a<0?start.time:times[a])} → ${formatTime(b<0?end.time:times[b])}`;
}
