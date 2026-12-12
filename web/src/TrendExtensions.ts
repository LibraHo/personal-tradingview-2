import type {IChartApi,ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import {drawingStyle,type TrendDrawing} from './drawingTools';
import {drawingBracket,projectDrawingTime,type DrawingGeometry} from './trendGeometry';

// Operation order is shared with native/chart/src/trend_paint.rs.
const enum TrendOp {Clip, Pen, Move, Line, Stroke, HandlePen, Circle, Solid}

/** Paint a Rust command batch. The caller adds any labels before restoring the context. */
export function drawStrokes(geometry:DrawingGeometry,count:number,ctx:CanvasRenderingContext2D,chart:IChartApi,color:string){
 // Canvas or theme callbacks may paint another primitive on this chart instance.
 const commands=new Float64Array(geometry.memory.buffer,geometry.trend_command_buffer(),count*4).slice();
 ctx.save();
 for(let i=0;i<commands.length;i+=4){
  const op=commands[i],a=commands[i+1],b=commands[i+2],c=commands[i+3];
  switch(op){
   case TrendOp.Clip:ctx.beginPath();ctx.rect(0,0,a,b);ctx.clip();break;
   case TrendOp.Pen:ctx.strokeStyle=color;ctx.lineWidth=a;ctx.setLineDash(b?[b,c]:[]);ctx.beginPath();break;
   case TrendOp.Move:ctx.moveTo(a,b);break;
   case TrendOp.Line:ctx.lineTo(a,b);break;
   case TrendOp.Solid:ctx.setLineDash([]);ctx.beginPath();break;
   case TrendOp.Stroke:ctx.stroke();break;
   case TrendOp.HandlePen:{
    const {background,textColor}=chart.options().layout;
    ctx.fillStyle='color' in background?background.color:background.topColor;
    ctx.strokeStyle=textColor;ctx.setLineDash([]);ctx.lineWidth=a;break;
   }
   case TrendOp.Circle:ctx.beginPath();ctx.arc(a,b,c,0,Math.PI*2);ctx.fill();ctx.stroke();break;
  }
 }
}

export function drawingTimeCoordinate(geometry:DrawingGeometry,chart:IChartApi,time:number,times:number[],step:number):number|null{
 const scale=chart.timeScale(),exact=scale.timeToCoordinate(time as UTCTimestamp);if(exact!==null)return exact;
 if(!times.length)return null;
 const indices=time<times[0]?[0]:time>times[times.length-1]?[times.length-1]:
  drawingBracket(geometry,times.length,time,index=>times[index]);
 const samples=indices.flatMap(i=>{const x=scale.timeToCoordinate(times[i] as UTCTimestamp);return x===null?[]:[{time:times[i],x}]});
 return projectDrawingTime(geometry,time,samples,step,scale.options().barSpacing);
}

/** Draw rays in chart coordinates, so they extend to the viewport without inventing candles. */
export function trendExtension(geometry:DrawingGeometry,initial:TrendDrawing,selected:boolean,timeToX?:(time:number)=>number|null):ISeriesPrimitive<Time>&{updateDrawing:(line:TrendDrawing)=>void}{
 let attached:SeriesAttachedParameter<Time>|null=null;
 let line=initial;
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;
  const [a,b]=[...line.points].sort((a,b)=>a.time-b.time),{chart,series}=attached;
  const x1=timeToX?timeToX(a.time):chart.timeScale().timeToCoordinate(a.time as UTCTimestamp),x2=timeToX?timeToX(b.time):chart.timeScale().timeToCoordinate(b.time as UTCTimestamp),y1=series.priceToCoordinate(a.price),y2=series.priceToCoordinate(b.price);
  if(x1===null||x2===null||y1===null||y2===null||x1===x2)return;
  const style=drawingStyle(line,'trend');
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const count=geometry.trend_commands(x1,y1,x2,y2,mediaSize.width,mediaSize.height,
    line.extend==='left'||line.extend==='both',line.extend==='right'||line.extend==='both',selected,style.lineWidth,style.lineStyle);
   drawStrokes(geometry,count,ctx,chart,style.color);
   ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view],updateDrawing:next=>{line=next;attached?.requestUpdate()}};
}
