import {LineSeries,type IChartApi,type ISeriesApi,type ISeriesPrimitive,type LineData,type LineSeriesPartialOptions,type Time} from 'lightweight-charts';

import {plotGeometry} from './plotGeometry';

const changeStyle=new WeakMap<ISeriesApi<'Line'>,(options:LineSeriesPartialOptions)=>void>();

export function applyIndicatorLineOptions(series:ISeriesApi<'Line'>,options:LineSeriesPartialOptions){
 const apply=changeStyle.get(series);
 if(apply)apply(options);else series.applyOptions(options);
}

export function addIndicatorLine(chart:IChartApi,module:WebAssembly.Module,options:LineSeriesPartialOptions,pane:number){
 const series=chart.addSeries(LineSeries,options,pane);
 // Keep the intended line visibility and pick tolerance across daily/intraday
 // switches. Crosshair markers and series events continue to use the host.
 let lineVisible=series.options().lineVisible,tolerance=series.options().hitTestTolerance,owned=false;
 function apply(next:LineSeriesPartialOptions){
  const style={...series.options(),...next};
  lineVisible=next.lineVisible??lineVisible;
  tolerance=next.hitTestTolerance??tolerance;
  owned=lineVisible && !style.pointMarkersVisible && style.lineType!==2 && !style.priceLineVisible && !style.lastPriceAnimation;
  series.applyOptions({...next,lineVisible:owned?false:lineVisible,
   hitTestTolerance:tolerance+(owned?(style.lineWidth-1)/2:0)});
 }
 apply({});
 changeStyle.set(series,apply);
 const kernel=plotGeometry(module);
 const scale=chart.timeScale();
 let points:readonly LineData<Time>[]=[];
 const refresh=()=>{points=series.data().filter((row):row is LineData<Time>=>'value' in row && row.value!==undefined)};
 function bound(index:number,upper:boolean){
  let lo=0,hi=points.length;
  while(lo<hi){
   const mid=lo+Math.floor((hi-lo)/2),at=scale.timeToIndex(points[mid].time)!;
   if(at<index || (upper && at===index))lo=mid+1;else hi=mid;
  }
  return lo;
 }
 const primitive:ISeriesPrimitive<Time>={
  attached(){series.subscribeDataChanged(refresh);refresh()},
  detached(){series.unsubscribeDataChanged(refresh);points=[]},
  paneViews:()=>[{renderer:()=>({draw(target){
   const logical=scale.getVisibleLogicalRange(),style=series.options();
   if(!owned||!logical||!points.length||!style.visible)return;
   let from=bound(Math.floor(logical.from),false),to=bound(Math.ceil(logical.to),true);
   if(from>0&&from<points.length)from--;
   if(to>0&&to<points.length)to++;
   if(from>=to)return;
   target.useBitmapCoordinateSpace(({context:ctx,horizontalPixelRatio:rx,verticalPixelRatio:ry})=>{
    const ptr=kernel.line_points(to-from),input=new Float64Array(kernel.memory.buffer,ptr,(to-from)*3);
    const colors:string[]=[],ids=new Map<string,number>();
    for(let i=from;i<to;i++){
     const point=points[i],x=scale.timeToCoordinate(point.time),y=series.priceToCoordinate(point.value);
     if(x===null||y===null)return;
     const color=point.color??style.color;
     let id=ids.get(color);
     if(id===undefined){id=colors.length;ids.set(color,id);colors.push(color)}
     const off=(i-from)*3;input[off]=x;input[off+1]=y;input[off+2]=id;
    }
    const w=style.lineWidth*ry;
    const patterns=[[],[w,w],[2*w,2*w],[6*w,6*w],[w,4*w]];
    const dashes=patterns[style.lineStyle];
    const path=kernel.line_path(scale.options().barSpacing,rx,ry,style.lineType===1,dashes.reduce((a,b)=>a+b,0));
    const commands=new Float64Array(kernel.memory.buffer,path,kernel.line_command_count()*3);
    ctx.save();ctx.lineCap='butt';ctx.lineJoin='round';ctx.lineWidth=w;ctx.setLineDash(dashes);
    for(let i=0;i<commands.length;i+=3){
     const op=commands[i],a=commands[i+1],b=commands[i+2];
     if(op===0){ctx.beginPath();ctx.moveTo(a,b)}
     else if(op===1)ctx.lineTo(a,b);
     else{ctx.strokeStyle=colors[a];ctx.lineDashOffset=b;ctx.stroke()}
    }
    ctx.restore();
   });
  }})}]
 };
 series.attachPrimitive(primitive);
 return series;
}
