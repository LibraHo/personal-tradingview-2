import {addIndicatorLine} from './indicatorLine';
import {type IChartApi,type ISeriesApi,type UTCTimestamp} from 'lightweight-charts';
import type {Bar,Indicator} from './indicators';
import type {CapitalResult} from './useCapitalIndicators';
import {capitalPanePlan,capitalSettings,projectCapital} from './capitalFlow';
import {selectedColor,indicatorDefaultColor} from './histogramColors';

export type CapitalPaneHost={id:string;element:HTMLDivElement;issue?:string};
export type CapitalPaneController={host:CapitalPaneHost;target:number;name:string;update:(bars:Bar[],indicator:Indicator,result:CapitalResult|undefined,symbol:string,period:string,basis:string|undefined)=>boolean;destroy:()=>void};
type Point={time:UTCTimestamp;value?:number};
const samePoints=(a:Point[],b:Point[])=>a.length===b.length&&a.every((p,i)=>p.time===b[i].time&&p.value===b[i].value);
type Pane=ReturnType<IChartApi['panes']>[number];
type PaneLayout={hosts:Set<HTMLElement>;observer:ResizeObserver;reserve:()=>void;restore:()=>void};
const paneLayouts=new WeakMap<HTMLElement,PaneLayout>();

function attachReadout(pane:Pane,parent:HTMLElement,element:HTMLDivElement){
 let layout=paneLayouts.get(parent);
 if(!layout){
  const previousPosition=parent.style.position,scale=pane.priceScale('right'),previousMargins={...scale.options().scaleMargins};
  if(!previousPosition)parent.style.position='relative';
  const hosts=new Set<HTMLElement>();
  let width=parent.clientWidth;
  const heights=new Map<HTMLElement,number>();
  const reserve=()=>{
   // Hovering a different bar can shorten the legend or hide a signal.
   // Keep the price scale stable until the pane is resized or reconfigured.
   if(width!==parent.clientWidth){width=parent.clientWidth;heights.clear()}
   for(const host of heights.keys())if(!hosts.has(host))heights.delete(host);
   let offset=4;
   for(const host of hosts){
    host.style.top=offset+'px';
    let height=host.getBoundingClientRect().height;
    if(host.querySelector('[data-indicator="MACD"]')){
     height=Math.max(height,heights.get(host)??0);
     heights.set(host,height);
    }
    offset+=height+3;
   }
   const top=Math.min(.65,Math.max(.12,(offset+4)/Math.max(1,pane.getHeight())));
   const current=scale.options().scaleMargins;
   if(Math.abs(top-current.top)>.005||current.bottom!==.08)scale.applyOptions({scaleMargins:{top,bottom:.08}});
  };
  const observer=new ResizeObserver(reserve);observer.observe(parent);
  layout={hosts,observer,reserve,restore:()=>{observer.disconnect();parent.style.position=previousPosition;try{scale.applyOptions({scaleMargins:previousMargins})}catch{/* Chart may be gone. */}}};
  paneLayouts.set(parent,layout);
 }
 layout.hosts.add(element);parent.append(element);layout.observer.observe(element);
 const current=layout;
 return ()=>{current.observer.unobserve(element);current.hosts.delete(element);element.remove();if(current.hosts.size)current.reserve();else{current.restore();paneLayouts.delete(parent)}};
}

export function mountPaneReadout(pane:Pane,element:HTMLDivElement){
 let release:(()=>void)|undefined,frame=0;
 const mount=()=>{
  const parent=pane.getHTMLElement();
  if(parent)release=attachReadout(pane,parent,element);
  else frame=requestAnimationFrame(mount);
 };
 mount();
 return ()=>{cancelAnimationFrame(frame);release?.()};
}

/** Curves, pane, observer and portal host live until the indicator layout changes. */
export function createCapitalPane(chart:IChartApi,module:WebAssembly.Module,indicator:Indicator,target:number):CapitalPaneController{
 const plots=new Map<string,{series:ISeriesApi<'Line'>;points:Point[];style:string}>();
 const layout=capitalPanePlan(indicator.name,target);
 layout.lines.forEach(({label,reference},i)=>{
  const series=addIndicatorLine(chart,module,{lineWidth:2,priceFormat:layout.priceFormat,
   title:reference?label:'',lastValueVisible:i===0,priceLineVisible:false,...(reference?{color:'#74a9ff',lineWidth:1,lineStyle:2}: {})},target);
  plots.set(label,{series,points:[],style:''});
 });
 const pane=chart.panes()[target];
 const element=document.createElement('div');element.className='capital-pane-readout';
 element.dataset.indicatorId=indicator.id;
 const releaseReadout=mountPaneReadout(pane,element);
 const host:CapitalPaneHost={id:indicator.id,element};
 return {host,target,name:indicator.name,update(bars,ind,result,symbol,period,priceBasis){
  let values:Record<string,(number|null)[]>={},issue='',params:Record<string,any>|undefined;
  try{params=capitalSettings(ind.name,ind.params,symbol)}
  catch(e){issue=e instanceof Error?e.message:String(e)}
  const plan=capitalPanePlan(ind.name,target,symbol,period,priceBasis,params?.lines,result?.data?.current_price);
  issue ||= plan.issue;
  if(!issue&&params&&result?.data)try{
   values=projectCapital(bars,result.data,period,ind.name,params);
  }catch(e){issue=e instanceof Error?e.message:String(e)}
  const issueChanged=host.issue!==issue;host.issue=issue;
  for(const {label,reference,visible,lastValueVisible,pointMarkersVisible,price} of plan.lines){
   const plot=plots.get(label)!;
   const color=reference?'#74a9ff':selectedColor(ind.colors,label,indicatorDefaultColor(ind.name,label));
   const style=JSON.stringify({visible,color,lastValueVisible,pointMarkersVisible});
   if(style!==plot.style){plot.series.applyOptions({visible,color,lastValueVisible,pointMarkersVisible,pointMarkersRadius:3});plot.style=style}
   const row=visible?values[label]:undefined;
   const next=bars.map((bar,i):Point=>{
    const time=bar.time as UTCTimestamp,value=reference?price:row?.[i];
    return value==null?{time}:{time,value};
   });
   if(!samePoints(plot.points,next)){plot.series.setData(next);plot.points=next}
  }
  if(element.parentElement)paneLayouts.get(element.parentElement)?.reserve();
  return issueChanged;
 },destroy(){
  releaseReadout();
  for(const {series} of plots.values())chart.removeSeries(series);
 }};
}
