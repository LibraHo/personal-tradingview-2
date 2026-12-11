import {addIndicatorLine,applyIndicatorLineOptions} from './indicatorLine';
import {type IChartApi,type ISeriesApi,type UTCTimestamp} from 'lightweight-charts';
import type {Bar,Indicator} from './indicators';
import type {CapitalResult} from './useCapitalIndicators';
import {capitalLines,capitalSettings,projectCapital} from './capitalFlow';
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
  const reserve=()=>{
   let offset=4;
   for(const host of hosts){host.style.top=offset+'px';offset+=host.getBoundingClientRect().height+3}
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
 const labels=[...capitalLines(indicator.name),...(indicator.name==='CLASSIFIED_VWAP'?['现价']:[])];
 labels.forEach((label,i)=>{
  const series=addIndicatorLine(chart,module,{lineWidth:2,
   priceFormat:indicator.name==='CAPITAL_FLOW'?{type:'volume'}:{type:'price',precision:3,minMove:.001},
   title:label==='现价'?'现价':'',lastValueVisible:i===0,priceLineVisible:false,...(label==='现价'?{color:'#74a9ff',lineWidth:1,lineStyle:2}: {})},target);
  plots.set(label,{series,points:[],style:''});
 });
 const pane=chart.panes()[target];
 const element=document.createElement('div');element.className='capital-pane-readout';
 element.dataset.indicatorId=indicator.id;
 const releaseReadout=mountPaneReadout(pane,element);
 const host:CapitalPaneHost={id:indicator.id,element};
 return {host,target,name:indicator.name,update(bars,ind,result,symbol,period,priceBasis){
  let values:Record<string,(number|null)[]>={},issue='',params:Record<string,any>|undefined;
  try{
   params=capitalSettings(ind.name,ind.params,symbol);
   if(ind.name==='CLASSIFIED_VWAP'&&target===0&&priceBasis&&priceBasis!=='none')throw Error('当前复权行情无法直接叠加，请在指标设置中改为独立副图');
   if(result?.data)values=projectCapital(bars,result.data,period,ind.name,params!);
  }catch(e){issue=e instanceof Error?e.message:String(e)}
  const issueChanged=host.issue!==issue;host.issue=issue;
  let visibleIndex=0;
  for(const [label,plot] of plots){
   const reference=label==='现价';
   const currentPrice=result?.data?.current_price;
   const visible=reference?target>0&&typeof currentPrice==='number'&&Number.isFinite(currentPrice)&&currentPrice>0:!!params?.lines.includes(label);
   const color=reference?'#74a9ff':selectedColor(ind.colors,label,indicatorDefaultColor(ind.name,label));
   const lastValueVisible=reference?visible:visible&&visibleIndex++===0;
   const pointMarkersVisible=!reference&&(['1d','1w','1mo'].includes(period)||(!symbol.startsWith('US.')&&period==='240m'));
   const style=JSON.stringify({visible,color,lastValueVisible,pointMarkersVisible});
   if(style!==plot.style){applyIndicatorLineOptions(plot.series,{visible,color,lastValueVisible,pointMarkersVisible,pointMarkersRadius:3});plot.style=style}
   const row=reference&&visible?bars.map(()=>currentPrice!):visible?values[label]:undefined;
   const next=bars.map((bar,i):Point=>row?.[i]==null?{time:bar.time as UTCTimestamp}:{time:bar.time as UTCTimestamp,value:row[i]!});
   if(!samePoints(plot.points,next)){plot.series.setData(next);plot.points=next}
  }
  if(element.parentElement)paneLayouts.get(element.parentElement)?.reserve();
  return issueChanged;
 },destroy(){
  releaseReadout();
  for(const {series} of plots.values())chart.removeSeries(series);
 }};
}
