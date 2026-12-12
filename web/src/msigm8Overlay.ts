import type {ISeriesPrimitive,Time,SeriesAttachedParameter,UTCTimestamp} from 'lightweight-charts';
import type {Bar} from './indicators';
import {selectedColor} from './histogramColors';
import {indicatorEngine} from './indicatorMath';

type Values=Record<string,(number|null)[]>;
type OverlayEngine=ReturnType<typeof indicatorEngine>&{
 msigm8_overlay_rows(count:number):number;
 msigm8_project(sellArrows:boolean,buyArrows:boolean):number;
 msigm8_shape_count():number;
};

function project(bars:Bar[],values:Values,colors?:Record<string,string>,arrowKeys?:Set<string>){
 const wasm=indicatorEngine() as OverlayEngine;
 const ptr=wasm.msigm8_overlay_rows(bars.length);
 const input=new Float64Array(wasm.memory.buffer,ptr,bars.length*11);
 for(let i=0;i<bars.length;i++)input[i*11]=bars[i].time;
 for(const [side,name] of ['SELL','BUY'].entries()){
  const signals=values[name+'_SIGNAL'],starts=values[name+'_START'],levels=values[name+'_LEVEL'],prices=values[name+'_MARKER'];
  for(let i=0,at=1+side*5;i<bars.length;i++,at+=11){
   const level=levels?.[i],price=prices?.[i];
   input[at]=signals[i]??NaN;
   input[at+1]=starts?.[i]??NaN;
   input[at+2]=level??0;
   input[at+3]=price??0;
   input[at+4]=Number(level!=null)|Number(price!=null)<<1;
  }
 }
 const output=wasm.msigm8_project(arrowKeys?.has('sellArrow')??true,arrowKeys?.has('buyArrow')??true);
 const rows=new Float64Array(wasm.memory.buffer,output,wasm.msigm8_shape_count()*5);
 const segments:{from:number;to:number;price:number;color:string}[]=[],markers:{index:number;time:number;price:number;text:string;color:string}[]=[];
 const lineColors=[selectedColor(colors,'sellLine','#f08080'),selectedColor(colors,'buyLine','#00c8ff')];
 const arrowColors=[selectedColor(colors,'sellArrow','#ff2d2d'),selectedColor(colors,'buyArrow','#00d25a')];
 for(let at=0;at<rows.length;at+=5){
  const side=rows[at+1],start=rows[at+2],time=rows[at+3],price=rows[at+4];
  if(rows[at]===0)segments.push({from:start,to:time,price,color:lineColors[side]});
  else markers.push({index:start,time,price,text:side===0?'↓':'↑',color:arrowColors[side]});
 }
 return {segments,markers};
}

export function msigm8Drawings(bars:Bar[],values:Values,colors?:Record<string,string>){
 return project(bars,values,colors);
}

/** Price-coordinate arrows and finite pivot-to-signal lines; diagnostics stay hidden. */
export function msigm8Overlay(bars:Bar[],values:Record<string,(number|null)[]>,colors?:Record<string,string>,arrowKeys?:Set<string>):ISeriesPrimitive<Time>{
 let attached:SeriesAttachedParameter<Time>|null=null;
 const {segments,markers}=project(bars,values,colors,arrowKeys);
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached)return;const {chart,series}=attached,scale=chart.timeScale();
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   ctx.save();ctx.beginPath();ctx.rect(0,0,mediaSize.width,mediaSize.height);ctx.clip();ctx.lineWidth=1.5;ctx.setLineDash([]);
   for(const line of segments){const x=scale.timeToCoordinate(line.from as UTCTimestamp),end=scale.timeToCoordinate(line.to as UTCTimestamp),y=series.priceToCoordinate(line.price);if(x===null||end===null||y===null||end<0||x>mediaSize.width)continue;ctx.strokeStyle=line.color;ctx.beginPath();ctx.moveTo(x,y);ctx.lineTo(end,y);ctx.stroke()}
   ctx.font='bold 20px system-ui';ctx.textAlign='center';ctx.textBaseline='middle';
   for(const marker of markers){const x=scale.timeToCoordinate(marker.time as UTCTimestamp),y=series.priceToCoordinate(marker.price);if(x===null||y===null||x<0||x>mediaSize.width)continue;ctx.fillStyle=marker.color;ctx.fillText(marker.text,x,y)}
   ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view],autoscaleInfo:(from,to)=>{
  const visible=markers.filter(m=>m.index>=from&&m.index<=to);if(!visible.length)return null;
  return {priceRange:{minValue:Math.min(...visible.map(m=>m.price)),maxValue:Math.max(...visible.map(m=>m.price))}};
 }};
}
