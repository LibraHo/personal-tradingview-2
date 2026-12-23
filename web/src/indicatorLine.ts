import {seriesPreset} from './seriesPresets';
import {type IChartApi,type LineSeriesPartialOptions,type LineSeriesOptions} from 'lightweight-charts';
import {plotGeometry} from './plotGeometry';

type Scope={context:CanvasRenderingContext2D;horizontalPixelRatio:number;verticalPixelRatio:number};
export type LineFrame={
 items:{x:number;y:number;color:string}[];
 range:{from:number;to:number};
 spacing:number;
 style:LineSeriesOptions & {lineOutline?:string};
};
export function addIndicatorLine(chart:IChartApi,module:WebAssembly.Module,options:LineSeriesPartialOptions,pane:number){
 return chart.addSeries({type:'Line',isBuiltIn:true,defaultOptions:seriesPreset(module,'line')},options,pane);
}

export function linePainter(module:WebAssembly.Module){
 const kernel=plotGeometry(module);
 function paint({context:ctx,horizontalPixelRatio:rx,verticalPixelRatio:ry}:Scope,frame:LineFrame){
  const {range,items,style}=frame;
  if(range.from>=range.to)return;
  const lineType=style.lineVisible?style.lineType:undefined,radius=markerSize(style);
  if(lineType===undefined&&!radius)return;
  const start=lineType===2?Math.max(0,range.from-1):range.from;
  const end=lineType===2?Math.min(items.length,range.to+1):range.to;
  const ptr=kernel.line_points(end-start),input=new Float64Array(kernel.memory.buffer,ptr,(end-start)*3);
  const colors:string[]=[],ids=new Map<string,number>();
  for(let i=start;i<end;i++){
   const point=items[i],color=point.color;
   let id=ids.get(color);
   if(id===undefined){id=colors.length;ids.set(color,id);colors.push(color)}
   const off=(i-start)*3;input[off]=point.x;input[off+1]=point.y;input[off+2]=id;
  }
  const w=style.lineWidth*ry;
  const dash=kernel.series_line_dash(style.lineStyle,w);
  const dashes=dash?Array.from(new Float64Array(kernel.memory.buffer,dash,2)):[];
  const path=kernel.line_path(frame.spacing,rx,ry,lineType??-1,dashes.reduce((a,b)=>a+b,0),range.from-start,range.to-start,radius);
  const commands=new Float64Array(kernel.memory.buffer,path,kernel.line_command_count()*3);
  ctx.lineCap='butt';ctx.lineJoin='round';ctx.lineWidth=w;ctx.setLineDash(dashes);
  let dotRadius=0;
  for(let i=0;i<commands.length;i+=3){
   const op=commands[i],a=commands[i+1],b=commands[i+2];
   switch(op){
    case 0:ctx.beginPath();ctx.moveTo(a,b);break;
    case 1:ctx.lineTo(a,b);break;
    case 2:
     ctx.lineDashOffset=b;
     // Stroke the very same path and dash phase. A missing volume segment
     // must stay transparent even when the line has a contrasting outline.
     if(style.lineOutline&&colors[a]!=='transparent'){
      ctx.lineWidth=w+1.6*ry;ctx.strokeStyle=style.lineOutline;ctx.stroke();
      ctx.lineWidth=w;
     }
     ctx.strokeStyle=colors[a];ctx.stroke();break;
    case 3:ctx.bezierCurveTo(a,b,commands[i+4],commands[i+5],commands[i+7],commands[i+8]);i+=6;break;
    case 6:ctx.beginPath();ctx.fillStyle=colors[a];dotRadius=b;break;
    case 7:ctx.moveTo(a,b);ctx.arc(a,b,dotRadius,0,Math.PI*2);break;
    case 8:ctx.fill();break;
   }
  }
  ctx.lineDashOffset=0;
 }
 function markerSize(style:LineSeriesOptions){
  return kernel.series_marker_radius(style.pointMarkersVisible,style.pointMarkersRadius??0,style.lineWidth);
 }
 return {paint,markerSize};
}
