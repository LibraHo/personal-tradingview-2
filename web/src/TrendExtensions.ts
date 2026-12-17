import type {IChartApi,ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import {drawingStyle,type TrendDrawing} from './drawingTools';
import {drawingBracket,projectDrawingTime,type DrawingGeometry} from './trendGeometry';

import {channelOffset,zoneKind,zoneNames,textNote,strokeLabels} from './drawingNames';

function badge(ctx:CanvasRenderingContext2D,x:number,y:number,text:string,color:string,top:boolean,width:number){
 if(!text||x<0||x>width)return;
 ctx.save();ctx.font='600 12px system-ui';ctx.textBaseline='middle';
 const w=ctx.measureText(text).width+12,left=Math.max(0,Math.min(x-w/2,width-w)),cy=y+(top?-16:16);
 ctx.fillStyle=color;ctx.beginPath();ctx.roundRect(left,cy-10,w,20,4);ctx.fill();
 const rgb=Number.parseInt(color.slice(1),16);
 ctx.fillStyle=((rgb>>16)*299+((rgb>>8)&255)*587+(rgb&255)*114)>148000?'#101923':'white';
 ctx.fillText(text,left+6,cy);ctx.restore();
}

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
export function trendExtension(geometry:DrawingGeometry,initial:TrendDrawing,selected:boolean,timeToX?:(time:number)=>number|null,showSignals=true):ISeriesPrimitive<Time>&{updateDrawing:(line:TrendDrawing)=>void}{
 let attached:SeriesAttachedParameter<Time>|null=null;
 let line=initial;
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;
  const [a,b]=[...line.points].sort((a,b)=>a.time-b.time),{chart,series}=attached;
  const x1=timeToX?timeToX(a.time):chart.timeScale().timeToCoordinate(a.time as UTCTimestamp),x2=timeToX?timeToX(b.time):chart.timeScale().timeToCoordinate(b.time as UTCTimestamp),y1=series.priceToCoordinate(a.price),y2=series.priceToCoordinate(b.price);
  const note=textNote(line.id),zone=zoneKind(line.id),labels=strokeLabels(line.id,showSignals);
  if(x1===null||y1===null)return;
  const style=drawingStyle(line,'trend');
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   if(note){
    const below=line.id.includes('chan-point-')&&note.startsWith('B')&&y1+30<mediaSize.height;
    badge(ctx,x1,y1,note,style.color,!below&&y1>32,mediaSize.width);
    ctx.save();ctx.fillStyle=style.color;ctx.beginPath();ctx.arc(x1,y1,selected?5:3,0,Math.PI*2);ctx.fill();ctx.restore();return;
   }
   if(x2===null||y2===null||x1===x2)return;
   const offset=channelOffset(line.id);
   if(offset){
    const u=series.priceToCoordinate(a.price+offset),v=series.priceToCoordinate(b.price+offset);
    if(u===null||v===null)return;
    ctx.save();ctx.fillStyle=ctx.strokeStyle=style.color;ctx.lineWidth=style.lineWidth+(selected?1:0);
    ctx.beginPath();ctx.moveTo(x1,y1);ctx.lineTo(x2,y2);ctx.lineTo(x2,v);ctx.lineTo(x1,u);ctx.closePath();ctx.globalAlpha=.09;ctx.fill();ctx.globalAlpha=1;
    for(const k of [0,1,.5]){
     ctx.setLineDash(k===.5?[5,4]:style.lineStyle===1?[2,3]:style.lineStyle===2?[6,4]:[]);
     ctx.beginPath();ctx.moveTo(x1,y1+k*(u-y1));ctx.lineTo(x2,y2+k*(v-y2));ctx.stroke();
    }
    ctx.restore();return;
   }
   if(zone){
    const top=Math.min(y1,y2),height=Math.abs(y2-y1);
    ctx.save();ctx.fillStyle=style.color;ctx.strokeStyle=style.color;
    ctx.globalAlpha=zone==='center'?.16:.07;ctx.fillRect(x1,top,x2-x1,height);
    ctx.globalAlpha=1;ctx.lineWidth=style.lineWidth+(selected?1:0);
    ctx.setLineDash(style.lineStyle===1?[2,3]:style.lineStyle===2?[6,4]:[]);
    ctx.strokeRect(x1,top,x2-x1,height);
    if(zone==='channel'){
     ctx.setLineDash([5,4]);ctx.beginPath();ctx.moveTo(x1,top+height/2);ctx.lineTo(x2,top+height/2);ctx.stroke();
    }
    if(selected)for(const [x,y] of [[x1,y1],[x2,y2]])ctx.fillRect(x-4,y-4,8,8);
    if(x2-x1>65&&x2>0&&x1<mediaSize.width&&height>18){
     ctx.font='600 12px system-ui';ctx.fillText(zoneNames[zone],Math.max(2,x1)+5,zone==='center'?top+height-4:top+13);
    }
    ctx.restore();return;
   }
   const count=geometry.trend_commands(x1,y1,x2,y2,mediaSize.width,mediaSize.height,
    line.extend==='left'||line.extend==='both',line.extend==='right'||line.extend==='both',selected,style.lineWidth,style.lineStyle);
   drawStrokes(geometry,count,ctx,chart,style.color);
   ctx.restore();
   if(labels){
    const color=(s:string)=>s.includes('B')?'#b73a43':s.includes('S')?'#08795a':style.color;
    badge(ctx,x1,y1,labels[0],color(labels[0]),y1<y2,mediaSize.width);
    badge(ctx,x2,y2,labels[1],color(labels[1]),y2<y1,mediaSize.width);
   }
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view],updateDrawing:next=>{line=next;attached?.requestUpdate()}};
}
