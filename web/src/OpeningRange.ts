import {openingRangeOptions} from './indicatorParameterModel';
export {openingRangeOptions};
import type {ISeriesPrimitive,Time,SeriesAttachedParameter} from 'lightweight-charts';

export type OpeningGeometry={
 memory:WebAssembly.Memory;
 opening_bounds(start:number,end:number,width:number):number;
 opening_label(left:number,right:number,y:number,height:number,high:boolean):number;
};

export type OpeningRangeData={status:string;symbol:string;date:string;confirmed_at:number;regular_end:number;day_end:number;high?:number;low?:number;stale?:boolean;message?:string;error?:string};
/** Finite, current-day lines, never a chart-wide price line or a new time-scale point. */
export function openingRangeLines(data:OpeningRangeData,params:string,colors:Record<string,string>|undefined,timeToX:(time:number)=>number|null,geometry:OpeningGeometry):ISeriesPrimitive<Time>{
 const options=openingRangeOptions(params);let attached:SeriesAttachedParameter<Time>|null=null;
 const color=(key:string,fallback:string)=>/^#[0-9a-f]{6}$/i.test(colors?.[key]||'')?colors![key]:fallback;
 const view={zOrder:()=>'top' as const,renderer:()=>({draw:(target:any)=>{
  if(!attached||data.status!=='ready')return;
  const start=timeToX(data.confirmed_at),end=timeToX(options.extend==='regular'?data.regular_end:data.day_end);
  if(start===null||end===null||end<=start)return;
  target.useMediaCoordinateSpace(({context:ctx,mediaSize}:{context:CanvasRenderingContext2D;mediaSize:{width:number;height:number}})=>{
   const pointer=geometry.opening_bounds(start,end,mediaSize.width);if(!pointer)return;
   const [left,right]=new Float64Array(geometry.memory.buffer,pointer,2);
   ctx.save();ctx.beginPath();ctx.rect(0,0,mediaSize.width,mediaSize.height);ctx.clip();ctx.lineWidth=options.width;ctx.font='11px system-ui';ctx.textAlign='right';
   for(const high of [true,false]){
    if(high?!options.showHigh:!options.showLow)continue;
    const price=high?data.high:data.low;if(price===undefined||!Number.isFinite(price))continue;
    const y=attached!.series.priceToCoordinate(price);if(y===null||y<0||y>mediaSize.height)continue;
    ctx.strokeStyle=ctx.fillStyle=color(high?'high':'low',high?'#ffc86d':'#74a9ff');
    ctx.setLineDash(options.style===1?[1,3]:options.style===2?[6,4]:[]);ctx.beginPath();ctx.moveTo(left,y);ctx.lineTo(right,y);ctx.stroke();
    const labelY=geometry.opening_label(left,right,y,mediaSize.height,high);
    if(options.showLabels&&Number.isFinite(labelY)){ctx.setLineDash([]);ctx.fillText(`开盘5分${high?'高':'低'} ${price.toFixed(price<1?4:2)}`,right-5,labelY)}
   }ctx.restore();
  });
 }})};
 return {attached:p=>{attached=p;p.requestUpdate()},detached:()=>{attached=null},paneViews:()=>[view]};
}
