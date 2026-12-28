import type {IChartApi,Time} from 'lightweight-charts';

import type {ExtremeGeometry} from './VisibleExtremes';

import type {DrawingGeometry} from './trendGeometry';

type Geometry = ExtremeGeometry & DrawingGeometry & import('./OpeningRange').OpeningGeometry & {
 magnet_positions(count:number):number;
 magnet_nearest(y:number):number;
 kdj_band_edges(start:number,end:number,half:number,width:number):number;
 drag_start(x:number,y:number):void;
 drag_offset(x:number,y:number,spacing:number,offset:number):number;
 drag_end():void;
 axis_endpoint(endpoint:number,center:number,height:number,start:number,current:number):number;
 drag_price_shift(y:number,unitsPerPixel:number):number;
 pinch_start(dx:number,dy:number):void;
 pinch_spacing(spacing:number,dx:number,dy:number,min:number,max:number):number;
 chart_wheel_unit(mode:number,windowsChrome:boolean,density:number):number;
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
 if(!range)return null;
 // A hidden time-axis widget has zero width while the plot can still be visible.
 if(width<=0)return scale.coordinateToLogical(x);
 return geometry.index_at_x(width,scale.options().barSpacing,range.to,x);
}

const timelines=new WeakMap<Scale,(index:number)=>Time|null>();

export function registerTimeline(scale:Scale,at:(index:number)=>Time|null){
 timelines.set(scale,at);
}

export function timeAtX(geometry:Geometry,scale:Scale,x:number){
 const index=indexAtX(geometry,scale,x);
 if(index===null)return null;
 const timeline=timelines.get(scale);
 return timeline?timeline(index):scale.coordinateToTime(x);
}

export function recentLogicalRange(geometry:Geometry,total:number,width:number){
 if(!Number.isFinite(total)||total<=0)return null;
 return {from:geometry.recent_first(total,width),to:geometry.recent_last(total)};
}
// Measure the wrapped DOM readout in CSS pixels, including when a pane is resized.
const readoutInsets=new WeakMap<IChartApi,()=>void>();
export function bindCandleReadout(chart:IChartApi,canvas:HTMLElement){
 const readout=canvas.parentElement?.querySelector<HTMLElement>('.candle-readout');
 if(!readout)return ()=>{};
 let layout='',reserved=0;
 const reserve=()=>{
  const pane=chart.panes()[0],height=pane?.getHeight();
  if(!height)return;
  const scale=pane.priceScale('right'),current=scale.options().scaleMargins;
  const signature=[readout.clientWidth,readout.querySelectorAll('.chart-line-value').length,
    !!readout.querySelector('.draw-instruction')].join('/');
  if(layout!==signature){layout=signature;reserved=0}
  // Keep the plot scale steady when a shorter projected-time readout replaces OHLC.
  reserved=Math.max(reserved,readout.offsetHeight);
  const top=Math.min(.60,Math.max(.12,(reserved+10)/height));
  if(Math.abs(current.top-top)>.003)scale.applyOptions({scaleMargins:{top,bottom:current.bottom}});
 };
 const observer=new ResizeObserver(reserve);
 observer.observe(readout);
 observer.observe(canvas);
 const frame=requestAnimationFrame(()=>{
  const pane=chart.panes()[0]?.getHTMLElement();
  if(pane)observer.observe(pane);
  reserve();
 });
 readoutInsets.set(chart,reserve);
 return ()=>{cancelAnimationFrame(frame);observer.disconnect();readoutInsets.delete(chart)};
}
export function resetPriceScales(chart:IChartApi){
 for(const pane of chart.panes())pane.priceScale('right').applyOptions({autoScale:true,mode:0,scaleMargins:{top:.12,bottom:.12}});
 readoutInsets.get(chart)?.();
}
export function resetChartViewport(chart:IChartApi,total:number,geometry:Geometry,period?:string){
 const scale=chart.timeScale(),range=recentLogicalRange(geometry,total,chart.paneSize().width*(period==='5m'?0.8:1));if(!range)return;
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
  const options=chart.options(),limits=scale.options(),range=scale.getVisibleLogicalRange(),width=chart.paneSize().width;
  const enabled=(option:boolean|{mouseWheel:boolean})=>typeof option==='boolean'?option:option.mouseWheel;
  const unit=geometry.chart_wheel_unit(event.deltaMode,windowsChrome,window.devicePixelRatio);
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

// Single-finger moves, long presses and gestures starting on a drawing or an
// axis continue through the pane's existing recognizer.
export function bindViewportPinch(chart:IChartApi,geometry:Geometry,onZoom:()=>void){
 const element=chart.chartElement(),scale=chart.timeScale();
 let first:{canvas:HTMLCanvasElement;at:number}|null=null;
 let pinch:{canvas:HTMLCanvasElement;x:number}|null=null;
 let pending:{right:number;spacing:number;width:number;base:number}|null=null,frame=0;
 function start(event:TouchEvent){
  const fingers=event.touches,canvas=event.target;
  pinch=null;
  if(fingers.length===1){
   first=null;
   if(event.defaultPrevented || !(canvas instanceof HTMLCanvasElement))return;
   const pane=chart.panes()[0]?.getHTMLElement();
   if(!pane?.contains(canvas))return;
   const left=pane.getBoundingClientRect().left+chart.priceScale('left').width();
   const x=fingers[0].clientX-left;
   if(x>=0 && x<chart.paneSize().width)first={canvas,at:performance.now()};
   return;
  }
  if(fingers.length!==2 || !first || performance.now()-first.at>=240 || event.defaultPrevented)return;
  const [a,b]=Array.from(fingers);
  if(a.target!==first.canvas || b.target!==first.canvas || canvas!==first.canvas)return;
  const range=scale.getVisibleLogicalRange(),limits=scale.options(),options=chart.options().handleScale;
  if(!(typeof options==='boolean'?options:options.pinch) || !range || chart.paneSize().width<2 ||
     Math.round(range.to-scale.scrollPosition())<1 || limits.fixLeftEdge || limits.fixRightEdge || limits.rightOffsetPixels!==undefined)return;
  geometry.pinch_start(a.clientX-b.clientX,a.clientY-b.clientY);
  pinch={canvas:first.canvas,x:(a.clientX+b.clientX)/2-first.canvas.getBoundingClientRect().left};
  first=null;
 }
 function move(event:TouchEvent){
  first=null;
  if(!pinch || event.touches.length!==2 || event.target!==pinch.canvas)return;
  // The host received both touch starts. Consume only this recognized
  // two-finger move so it cannot apply a second viewport update.
  event.stopPropagation();
  if(event.cancelable)event.preventDefault();
  const options=chart.options().handleScale;
  if(!(typeof options==='boolean'?options:options.pinch))return;
  const range=scale.getVisibleLogicalRange(),width=chart.paneSize().width;
  if(!range || width<2)return;
  const limits=scale.options(),base=Math.round(range.to-scale.scrollPosition());
  const current=pending?.base===base && pending.width===width?pending:{right:range.to,spacing:limits.barSpacing};
  const [a,b]=Array.from(event.touches);
  const spacing=geometry.pinch_spacing(current.spacing,a.clientX-b.clientX,a.clientY-b.clientY,limits.minBarSpacing,limits.maxBarSpacing||width/2);
  if(spacing===current.spacing)return;
  const right=geometry.wheel_right(width,current.right,base,current.spacing,spacing,pinch.x,0,limits.rightBarStaysOnScroll);
  pending={right,spacing,width,base};
  scale.setVisibleLogicalRange({from:right-width/spacing+1,to:right});
  onZoom();
  cancelAnimationFrame(frame);
  frame=requestAnimationFrame(()=>{pending=null});
 }
 function end(){first=null;pinch=null}
 element.addEventListener('touchstart',start,{capture:true,passive:true});
 element.addEventListener('touchmove',move,{capture:true,passive:false});
 element.addEventListener('touchend',end,true);
 element.addEventListener('touchcancel',end,true);
 return ()=>{
  element.removeEventListener('touchstart',start,true);
  element.removeEventListener('touchmove',move,true);
  element.removeEventListener('touchend',end,true);
  element.removeEventListener('touchcancel',end,true);
  cancelAnimationFrame(frame);
 };
}

/** Take over desktop panning on the main pane. The
 * host still receives the event sequence for click suppression and crosshairs.
 * Editable drawings, non-linear manual price scales and touch retain their own handlers. */
export function bindViewportDrag(chart:IChartApi,geometry:Geometry,onPan:()=>void){
 const element=chart.chartElement();
 const doc=element.ownerDocument;
 const win=doc.defaultView!;
 const scale=chart.timeScale();
 let active=false, lastTouch=-Infinity;
 let axis:{from:number;to:number;startX:number;startY:number;top:number;height:number;moved:boolean}|null=null;
 let manual:{from:number;to:number;unitsPerPixel:number}|null=null;

 function end(){
  if(!active)return;
  active=false;
  manual=null;
  geometry.drag_end();
  win.removeEventListener('mousemove',move,true);
  win.removeEventListener('mouseup',end,true);
  win.removeEventListener('blur',end);
  if(axis){
   axis=null;
   chart.applyOptions({handleScale:{axisPressedMouseMove:{price:true}}});
  }else chart.applyOptions({handleScroll:{pressedMouseMove:true}});
 }

 function move(event:MouseEvent){
  if(!(event.buttons&1)){end();return}
  if(axis){
   if(!axis.moved && Math.abs(event.clientX-axis.startX)+Math.abs(event.clientY-axis.startY)<5)return;
   axis.moved=true;
   const {from,to,height,startY,top}=axis;
   const center=(from+to)*.5;
   const endpoint=(v:number)=>geometry.axis_endpoint(v,center,height,startY-top,event.clientY-top);
   chart.priceScale('right').setVisibleRange({from:endpoint(axis.from),to:endpoint(axis.to)});
   onPan();
   return;
  }
  const offset=geometry.drag_offset(event.clientX,event.clientY,scale.options().barSpacing,scale.scrollPosition());
  if(Number.isFinite(offset)){
   const pane=chart.panes()[0], prices=pane.priceScale('right');
   if(!prices.options().autoScale){
    if(!manual){
     const limits=prices.getVisibleRange(), series=pane.getSeries()[0];
     if(limits && series){
      const lo=series.priceToCoordinate(limits.from),hi=series.priceToCoordinate(limits.to);
      if(lo!==null && hi!==null && hi!==lo)manual={...limits,unitsPerPixel:(limits.to-limits.from)/(lo-hi)};
     }
    }
    if(manual){
     const delta=geometry.drag_price_shift(event.clientY,manual.unitsPerPixel);
     prices.setVisibleRange({from:manual.from+delta,to:manual.to+delta});
    }
   }
   onPan();
   scale.scrollToPosition(offset,false);
  }
 }

 function start(event:MouseEvent){
  end();
  if(event.button!==0 || event.defaultPrevented || !(event.target instanceof HTMLCanvasElement))return;
  const capabilities=(event as MouseEvent & {sourceCapabilities?:{firesTouchEvents:boolean}}).sourceCapabilities;
  if(capabilities?.firesTouchEvents ?? performance.now()-lastTouch<500)return;
  const pane=chart.panes()[0],host=pane?.getHTMLElement();
  if(!host?.contains(event.target))return;
  const priceOptions=pane.priceScale('right').options();
  if(!priceOptions.autoScale && priceOptions.mode!==0)return;
  const options=chart.options();
  const bounds=host.getBoundingClientRect();
  const left=bounds.left+chart.priceScale('left').width(), right=left+chart.paneSize().width;
  if(event.clientX<left || !scale.getVisibleLogicalRange())return;
  if(event.clientX>=right){
   const config=typeof options.handleScale==='boolean'?options.handleScale:options.handleScale.axisPressedMouseMove;
   const enabled=typeof config==='boolean'?config:config.price;
   const range=pane.priceScale('right').getVisibleRange();
   if(!enabled || priceOptions.mode!==0 || !range || bounds.height<=1)return;
   axis={...range,startX:event.clientX,startY:event.clientY,top:bounds.top,height:chart.paneSize().height,moved:false};
   chart.applyOptions({handleScale:{axisPressedMouseMove:{price:false}}});
  }else{
   if(options.kineticScroll.mouse || !(typeof options.handleScroll==='boolean'?options.handleScroll:options.handleScroll.pressedMouseMove))return;
   geometry.drag_start(event.clientX,event.clientY);
   chart.applyOptions({handleScroll:{pressedMouseMove:false}});
  }
  active=true;
  win.addEventListener('mousemove',move,true);
  win.addEventListener('mouseup',end,true);
  win.addEventListener('blur',end);
 }

 function touch(){lastTouch=performance.now();end()}
 element.addEventListener('mousedown',start,true);
 element.addEventListener('touchstart',touch,{capture:true,passive:true});
 element.addEventListener('touchend',touch,{capture:true,passive:true});
 return ()=>{
  element.removeEventListener('mousedown',start,true);
  element.removeEventListener('touchstart',touch,true);
  element.removeEventListener('touchend',touch,true);
  end();
 };
}
