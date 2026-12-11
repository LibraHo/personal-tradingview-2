import type {IChartApi,ISeriesApi,LineSeriesPartialOptions} from 'lightweight-charts';
import {plotGeometry} from './plotGeometry';
import {rustLineDefinition} from './lineRendererHost';

export function addIndicatorLine(chart:IChartApi,module:WebAssembly.Module,options:LineSeriesPartialOptions,pane:number){
 const kernel=plotGeometry(module);
 let series:ISeriesApi<'Line'>;
 const definition=rustLineDefinition(({context:ctx,horizontalPixelRatio:rx,verticalPixelRatio:ry},frame,f)=>{
  const range=frame[f.range] as {from:number;to:number}|null;
  if(!range||range.from>=range.to)return;
  const items=frame[f.items] as Record<string,number|string>[];
  const lineType=frame[f.type] as number|undefined,radius=Number(frame[f.radius]??0);
  if(lineType===undefined&&!radius)return;
  const start=lineType===2?Math.max(0,range.from-1):range.from;
  const end=lineType===2?Math.min(items.length,range.to+1):range.to;
  const ptr=kernel.line_points(end-start),input=new Float64Array(kernel.memory.buffer,ptr,(end-start)*3);
  const colors:string[]=[],ids=new Map<string,number>();
  for(let i=start;i<end;i++){
   const point=items[i],color=point[f.color] as string;
   let id=ids.get(color);
   if(id===undefined){id=colors.length;ids.set(color,id);colors.push(color)}
   const off=(i-start)*3;input[off]=Number(point[f.x]);input[off+1]=Number(point[f.y]);input[off+2]=id;
  }
  const w=Number(frame[f.width])*ry;
  const patterns=[[],[w,w],[2*w,2*w],[6*w,6*w],[w,4*w]];
  const dashes=patterns[Number(frame[f.style])];
  const path=kernel.line_path(Number(frame[f.spacing]),rx,ry,lineType??-1,dashes.reduce((a,b)=>a+b,0),range.from-start,range.to-start,radius);
  const commands=new Float64Array(kernel.memory.buffer,path,kernel.line_command_count()*3);
  ctx.lineCap='butt';ctx.lineJoin='round';ctx.lineWidth=w;ctx.setLineDash(dashes);
  let dotRadius=0;
  for(let i=0;i<commands.length;i+=3){
   const op=commands[i],a=commands[i+1],b=commands[i+2];
   switch(op){
    case 0:ctx.beginPath();ctx.moveTo(a,b);break;
    case 1:ctx.lineTo(a,b);break;
    case 2:ctx.strokeStyle=colors[a];ctx.lineDashOffset=b;ctx.stroke();break;
    case 3:ctx.bezierCurveTo(a,b,commands[i+4],commands[i+5],commands[i+7],commands[i+8]);i+=6;break;
    case 6:ctx.beginPath();ctx.fillStyle=colors[a];dotRadius=b;break;
    case 7:ctx.moveTo(a,b);ctx.arc(a,b,dotRadius,0,Math.PI*2);break;
    case 8:ctx.fill();break;
   }
  }
  ctx.lineDashOffset=0;
 },(x,y,frame,f)=>{
  const range=frame[f.range] as {from:number;to:number}|null;
  if(!range||range.from>=range.to)return null;
  const items=frame[f.items] as Record<string,number|string>[],style=series.options();
  const marker=Number(frame[f.radius]??0),tol=style.hitTestTolerance;
  const radius=Math.max((style.lineVisible?style.lineWidth:1)/2,marker)+tol;
  // Include just the nearby segments and their Bezier control neighbours.
  function bound(target:number,upper:boolean){
   let lo=range!.from,hi=range!.to;
   while(lo<hi){
    const mid=lo+Math.floor((hi-lo)/2),px=Number(items[mid][f.x]);
    if(px<target||(upper&&px===target))lo=mid+1;else hi=mid;
   }
   return lo;
  }
  const first=Math.max(range.from,bound(x-radius,false)-1),last=Math.min(range.to,bound(x+radius,true)+1);
  const start=style.lineType===2?Math.max(0,first-1):first;
  const end=style.lineType===2?Math.min(items.length,last+1):last;
  const ptr=kernel.line_points(end-start),input=new Float64Array(kernel.memory.buffer,ptr,(end-start)*3);
  for(let i=start;i<end;i++){
   const off=(i-start)*3;input[off]=Number(items[i][f.x]);input[off+1]=Number(items[i][f.y]);
  }
  const single=range.to-range.from===1;
  if(marker||single){
   const half=single?Math.max(Number(frame[f.spacing])/2,radius):-1;
   const d=kernel.line_point_distance(x,y,first-start,last-start,marker?marker+tol:-1,half,radius);
   if(Number.isFinite(d))return {distance:d,point:true};
  }
  const d=kernel.line_stroke_distance(x,y,first-start,last-start,style.lineType,radius);
  return Number.isFinite(d)?{distance:d,point:false}:null;
 });
 series=chart.addSeries(definition,options,pane);
 return series;
}
