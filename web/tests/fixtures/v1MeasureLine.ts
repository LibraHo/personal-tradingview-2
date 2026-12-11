import type {ISeriesPrimitive,SeriesAttachedParameter,Time} from 'lightweight-charts';
import {drawingStyle,measureLabel,type MeasureDrawing} from '../../src/drawingTools';

export function measureLine(initial:MeasureDrawing,selected:boolean,timeToX:(time:number)=>number|null,times:number[],formatTime:(time:number)=>string){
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
    if(Math.max(x1,x2)<0||Math.min(x1,x2)>width||Math.max(y1,y2)<0||Math.min(y1,y2)>height)return;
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
    let rows=[label];
    if(horizontal&&ctx.measureText(label).width+12>width){
     const [count,dates]=label.split(' · ');
     rows=ctx.measureText(dates).width+12<=width?[count,dates]:[count,...dates.split(' → ')];
    }
    const w=Math.min(width,Math.max(...rows.map(row=>ctx.measureText(row).width))+12);
    const h=rows.length*16+4;
    const x=Math.max(0,Math.min(width-w,horizontal?(x1+x2-w)/2:x1+8));
    const y=Math.max(0,Math.min(height-h,horizontal?y1-h-4:(y1+y2-h)/2));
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
