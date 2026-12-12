import {initialSurface,installChartContainer} from './chartContainer';
import {chartCalendar} from './chartCalendar';
import {installChartListeners} from './chartListeners';
import {installChartSeries} from './chartSeries';
import {installTimeScaleApi} from './timeScaleApi';
import {installTimeline} from './chartTimeline';
import {installPaneLayout} from './paneLayout';
import {installPriceLabelLayout} from './priceLabelLayout';
import {installTimeAxisPainter} from './timeAxisPainter';
import {installMagnet} from './crosshairMagnet';
import {version,createChartEx,type IHorzScaleBehavior,type ChartOptions,type DeepPartial,type IChartApi,type Time,type TickMarkWeightValue} from 'lightweight-charts';
import {installPaneLines} from './paneLines';
import {plotGeometry} from './plotGeometry';

export function marketTimeAxis(module:WebAssembly.Module):IHorzScaleBehavior<Time>{
 const kernel=plotGeometry(module);
 const axis:IHorzScaleBehavior<Time>={...chartCalendar(kernel),
 fillWeightsForPoints(points,start=0){
  const count=points.length-start;
  if(count<=0 || (start===0&&count===1))return;
  const previous=start>0?Number(axis.key(points[start-1].time)):0;
  const ptr=kernel.tick_times(count),times=new Float64Array(kernel.memory.buffer,ptr,count);
  for(let i=0;i<count;i++)times[i]=Number(axis.key(points[start+i].time));
  const result=kernel.tick_weights(start>0,previous),weights=new Uint8Array(kernel.memory.buffer,result,count);
  for(let i=0;i<count;i++)points[start+i].timeWeight=weights[i] as TickMarkWeightValue;
 },
 maxTickMarkWeight(marks){
  let max=0;
  for(const mark of marks)max=Math.max(max,mark.weight);
  return kernel.emphasized_weight(max) as TickMarkWeightValue;
 }};
 return axis;
}

export function createMarketChart(element:HTMLElement,module:WebAssembly.Module,options:DeepPartial<ChartOptions>):IChartApi{
 const axis=marketTimeAxis(module);
 const kernel=plotGeometry(module);
 const chart=createChartEx<Time,typeof axis>(document.createElement('div'),axis,{...options,...initialSurface(kernel,element,options),
  localization:{dateFormat:"dd MMM 'yy",...options.localization}});
 installChartListeners(chart,plotGeometry(module),'_private__timeScale' in chart.timeScale());
 installTimeline(chart,module,axis,(time:Parameters<typeof axis.key>[0])=>Number(axis.key(time)),'_private__timeScale' in chart.timeScale());
 installChartSeries(chart,module,'_private__timeScale' in chart.timeScale());
 installTickSelection(chart,module,axis);
 installPaneLines(chart,module);
 installMagnet(chart,module);
 installTimeScaleApi(chart,axis,'_private__timeScale' in chart.timeScale());
 installChartContainer(chart,element,kernel,'_private__timeScale' in chart.timeScale(),options);
 return chart;
}

type Point={time:unknown;originalTime:unknown;timeWeight:number};
type Tick={index:number;time:unknown;originalTime:unknown;weight:number};

function installTickSelection(chart:IChartApi,module:WebAssembly.Module,axis:IHorzScaleBehavior<Time>){
 const api=chart.timeScale(), dev='_private__timeScale' in api;
 const fields=dev?
  {scale:'_private__timeScale',ticks:'_private__tickMarks',uniform:'_private__uniformDistribution',
   labels:'_private__formattedByWeight',format:'_private__formatLabel',localization:'_private__localizationOptions',
   configure:'_internal_setUniformDistribution',update:'_internal_setTimeScalePoints',build:'_internal_build'}:
  {scale:'ia',ticks:'Ku',uniform:'Bu',labels:'Gu',format:'Fc',localization:'Do',configure:'Eu',update:'Au',build:'zu'};
 const host=api as unknown as Record<string,Record<string,unknown>>;
 const scale=host[fields.scale], previous=scale?.[fields.ticks] as Record<string,unknown>|undefined;
 if(version()!=='5.2.1'||typeof previous?.[fields.build]!=='function')throw Error('Unsupported time tick host '+version());
 const kernel=plotGeometry(module);
 installPaneLayout(chart,kernel,dev);
 installTimeAxisPainter(chart,kernel,dev);
 installPriceLabelLayout(chart,kernel,dev);
 const id=kernel.tick_registry_create(Boolean(previous[fields.uniform]));
 // Keep locale callback results in the browser. Rust owns the 50-entry insertion order per weight.
 let labels=new Map<number,ReturnType<typeof axis.formatTickmark>>();
 let released=false;
 scale[fields.labels]={clear(){
  labels=new Map();
  if(!released)kernel.time_label_clear(id);
 }};
 scale[fields.format]=(mark:Parameters<typeof axis.formatTickmark>[0])=>{
  const key=axis.cacheKey(mark.time), active=labels;
  const hit=kernel.time_label_lookup(id,mark.weight,key);
  if(hit>0)return active.get(hit);
  if(hit<0)active.delete(-hit);
  const label=axis.formatTickmark(mark,scale[fields.localization] as Parameters<typeof axis.formatTickmark>[1]);
  // Applying options inside a user formatter starts a new generation immediately.
  if(!released&&active===labels)active.set(kernel.time_label_insert(id,mark.weight,key),label);
  return label;
 };
 // Retain the original time objects for localization and plugin callbacks.
 const records:Tick[]=[];
 let selected:Tick[]=[];
 scale[fields.ticks]={
  [fields.configure](uniform:boolean){kernel.tick_registry_uniform(id,uniform)},
  [fields.update](points:Point[],first:number){
   const pointer=kernel.tick_registry_weights(id,points.length);
   const weights=new Uint8Array(kernel.memory.buffer,pointer,points.length);
   records.length=points.length;
   for(let i=first;i<points.length;i++){
    const {time,originalTime,timeWeight}=points[i];
    weights[i]=timeWeight;
    records[i]={index:i,time,weight:timeWeight,originalTime};
   }
   kernel.tick_registry_update(id,first);
  },
  [fields.build](spacing:number,width:number,check:boolean,withData:Map<number,unknown>,revision:number){
   if(kernel.tick_registry_cached(id,spacing,width,check,revision))return selected;
   if(check){
    const pointer=kernel.tick_registry_present(id);
    const present=new Uint8Array(kernel.memory.buffer,pointer,records.length);
    for(const index of withData.keys())present[index]=1;
   }
   const pointer=kernel.tick_registry_build(id,spacing,width,check,revision);
   selected=Array.from(new Uint32Array(kernel.memory.buffer,pointer,kernel.tick_registry_count(id)),i=>records[i]);
   return selected;
  }
 };
 const remove=chart.remove.bind(chart);
 chart.remove=()=>{
  try{remove()}finally{if(!released){released=true;kernel.tick_registry_destroy(id)}}
 };
}
