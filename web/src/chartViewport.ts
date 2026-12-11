import type {IChartApi} from 'lightweight-charts';

type Geometry = {
 wheel_spacing(spacing:number,vertical:number,min:number,max:number):number;
 wheel_right(width:number,right:number,base:number,spacing:number,next:number,x:number,horizontal:number,pinned:boolean):number;
 bar_x(width:number,spacing:number,right:number,index:number):number;
 index_at_x(width:number,spacing:number,right:number,x:number):number;
 recent_first(total:number,width:number):number;
 recent_last(total:number):number;
};

export function createViewport(module:WebAssembly.Module){
 const instance=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}});
 return instance.exports as unknown as Geometry;
}

type Scale = ReturnType<IChartApi['timeScale']>;

export function indexAtX(geometry:Geometry,scale:Scale,x:number){
 const range=scale.getVisibleLogicalRange(),width=scale.width();
 if(!range || width<=0)return null;
 return geometry.index_at_x(width,scale.options().barSpacing,range.to,x);
}

export function timeAtX(geometry:Geometry,scale:Scale,x:number,times:readonly number[]){
 const index=indexAtX(geometry,scale,x);
 if(index===null)return null;
 const time=times[index] as import('lightweight-charts').UTCTimestamp|undefined;
 // Another series may add dates to the host timeline. Preserve those dates
 // until the timeline registry itself is owned by Rust.
 if(time!==undefined && scale.timeToIndex(time)===index)return time;
 return scale.coordinateToTime(x);
}

export function recentLogicalRange(geometry:Geometry,total:number,width:number){
 if(!Number.isFinite(total)||total<=0)return null;
 return {from:geometry.recent_first(total,width),to:geometry.recent_last(total)};
}
export function resetPriceScales(chart:IChartApi){
 for(const pane of chart.panes())pane.priceScale('right').applyOptions({autoScale:true,mode:0,scaleMargins:{top:.12,bottom:.12}});
}
export function markViewportReady(state:{ready:boolean;suppressSyncUntil:number},ready:boolean,now:number){
 if(ready&&(!state.ready||!Number.isFinite(state.suppressSyncUntil)))state.suppressSyncUntil=now+350;
 state.ready=ready;
}
export function resetChartViewport(chart:IChartApi,total:number,geometry:Geometry){
 const scale=chart.timeScale(),range=recentLogicalRange(geometry,total,scale.width());if(!range)return;
 resetPriceScales(chart);
 scale.applyOptions({rightOffset:6,minBarSpacing:2});
 scale.setVisibleLogicalRange(range);
}

// During migration the host consumes the new logical range so every indicator pane,
// annotation and linked chart receives the same viewport update.
export function bindViewportWheel(chart:IChartApi,geometry:Geometry,onInteraction:()=>void){
 const element=chart.chartElement(),scale=chart.timeScale();
 let pending:{right:number;spacing:number;base:number;width:number}|null=null,frame=0;
 const ua=(navigator as Navigator & {userAgentData?:{platform:string;brands:{brand:string}[]}}).userAgentData;
 const windowsChrome=ua?.platform==='Windows' && ua.brands.some(item=>item.brand==='Chromium');
 function wheel(event:WheelEvent){
  const options=chart.options(),limits=scale.options(),range=scale.getVisibleLogicalRange(),width=scale.width();
  const enabled=(option:boolean|{mouseWheel:boolean})=>typeof option==='boolean'?option:option.mouseWheel;
  const unit=event.deltaMode===2?120:event.deltaMode===1?32:windowsChrome?1/window.devicePixelRatio:1;
  const horizontal=enabled(options.handleScroll)?event.deltaX*unit:0;
  const vertical=enabled(options.handleScale)?event.deltaY*unit:0;
  if(!range || width<2 || (!horizontal && !vertical))return;
  const base=Math.round(range.to-scale.scrollPosition());
  // These optional host modes have different edge constraints. Use their own
  // wheel handler when active. The main chart uses a free left and right edge.
  if(base<1 || limits.fixLeftEdge || limits.fixRightEdge || limits.rightOffsetPixels!==undefined)return;
  const current=pending?.base===base && pending.width===width?pending:{right:range.to,spacing:limits.barSpacing};
  const spacing=geometry.wheel_spacing(current.spacing,vertical,limits.minBarSpacing,limits.maxBarSpacing||width/2);
  const x=event.clientX-element.getBoundingClientRect().left;
  const right=geometry.wheel_right(width,current.right,base,current.spacing,spacing,x,horizontal,limits.rightBarStaysOnScroll);
  if(event.cancelable)event.preventDefault();
  event.stopPropagation();
  onInteraction();
  pending={right,spacing,base,width};
  scale.setVisibleLogicalRange({from:right-width/spacing+1,to:right});
  cancelAnimationFrame(frame);
  frame=requestAnimationFrame(()=>{pending=null});
 }
 element.addEventListener('wheel',wheel,{capture:true,passive:false});
 return ()=>{element.removeEventListener('wheel',wheel,true);cancelAnimationFrame(frame)};
}
