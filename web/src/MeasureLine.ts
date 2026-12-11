import type {ISeriesPrimitive,SeriesAttachedParameter,Time} from 'lightweight-charts';
import type {DrawingGeometry} from './trendGeometry';
import {drawingStyle,measureLabel,type MeasureDrawing} from './drawingTools';

export function measureLine(geometry:DrawingGeometry,initial:MeasureDrawing,selected:boolean,timeToX:(time:number)=>number|null,times:number[],formatTime:(time:number)=>string){
 let attached:SeriesAttachedParameter<Time>|null=null;
 let line=initial,label=measureLabel(line,times,formatTime);
 const style=drawingStyle(line,'measure');
 const primitive:ISeriesPrimitive<Time>={
  attached(p){attached=p;p.requestUpdate()},
  detached(){attached=null},
  paneViews:()=>[{zOrder:()=>'top',renderer:()=>({draw(target){
   if(!attached)return;
   const {chart,series}=attached,[a,b]=line.points;
   const x1=timeToX(a.time),x2=timeToX(b.time),y1=series.priceToCoordinate(a.price),y2=series.priceToCoordinate(b.price);
   if(x1===null||x2===null||y1===null||y2===null)return;
   target.useMediaCoordinateSpace(({context:ctx,mediaSize:{width,height}})=>{
    if(!geometry.measure_visible(x1,y1,x2,y2,width,height))return;
    ctx.save();
    ctx.strokeStyle=style.color;
    ctx.lineWidth=style.lineWidth+(selected?1:0);
    ctx.setLineDash(style.lineStyle===1?[1,3]:style.lineStyle===2?[6,4]:[]);
    ctx.beginPath();ctx.moveTo(x1,y1);ctx.lineTo(x2,y2);ctx.stroke();
    ctx.setLineDash([]);ctx.beginPath();
    const horizontal=line.axis==='horizontal',dx=horizontal?0:5,dy=horizontal?5:0;
    for(const [x,y] of [[x1,y1],[x2,y2]]){
     ctx.moveTo(x-dx,y-dy);ctx.lineTo(x+dx,y+dy);
    }
    ctx.stroke();
    ctx.font='12px system-ui, sans-serif';
    const fullWidth=ctx.measureText(label).width;
    const [count,dates]=horizontal?label.split(' · '):[label,''];
    const rowCount=geometry.measure_rows(horizontal,width,fullWidth,horizontal?ctx.measureText(dates).width:0);
    const rows=rowCount===1?[label]:rowCount===2?[count,dates]:[count,...dates.split(' → ')];
    const textWidth=rows.length===1?fullWidth:Math.max(...rows.map(row=>ctx.measureText(row).width));
    const box=geometry.measure_box(horizontal,x1,y1,x2,y2,width,height,textWidth,rows.length);
    const [x,y,w,h]=new Float64Array(geometry.memory.buffer,box,4);
    const {background,textColor}=chart.options().layout;
    ctx.fillStyle='color' in background?background.color:background.topColor;
    ctx.fillRect(x,y,w,h);ctx.fillStyle=textColor;ctx.textBaseline='middle';
    rows.forEach((row,i)=>ctx.fillText(row,x+6,y+10+i*16,Math.max(1,w-12)));
    ctx.restore();
   });
  }})}]
 };
 return Object.assign(primitive,{update(points:MeasureDrawing['points']){
  line={...line,points};label=measureLabel(line,times,formatTime);attached?.requestUpdate();
 }});
}
