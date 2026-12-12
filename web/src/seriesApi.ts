import type {plotGeometry} from './plotGeometry';
import {priceRangeType} from './priceRange';
import {priceLinePreset} from './seriesPresets';

type Host=Record<string,any>;
export type AutoRangeKernel=ReturnType<typeof plotGeometry> & {
 series_auto_range(id:number,left:number,right:number,kind:number,base:number):number;
};
const development={
 source:'_internal__series',chart:'_internal__chartApi',sources:'_private__seriesMap',apis:'_private__seriesMapReversed',
 model:'_internal_model',pane:'_internal_paneForSource',paneApi:'_private__getPaneApi',move:'_internal_moveSeriesToPane',
 order:'_internal_setSeriesOrder',series:'_internal_series',type:'_internal_seriesType',formatter:'_internal_formatter',
 apply:'_internal_applyOptions',options:'_internal_options',scale:'_internal_priceScale',id:'_internal_id',
 first:'_internal_firstValue',value:'_internal_value',price:'_internal_price',last:'_internal_lastValueData',
 color:'_internal_color',empty:'_internal_noData',toY:'_internal_priceToCoordinate',toPrice:'_internal_coordinateToPrice',
 create:'_internal_createPriceLine',remove:'_internal_removePriceLine',lines:'_internal_priceLines',line:'_internal_priceLine',
 attach:'_internal_attachPrimitive',detach:'_internal_detachPrimitive',refresh:'_internal_fullUpdate',
 layer:'_private__dataLayer',drop:'_internal_removeSeries',send:'_private__sendUpdateToChart',
 info:'_internal_autoscaleInfo',overlays:'_private__primitives',range:'_internal_priceRange',margins:'_internal_margins',
 raw:'_internal_toRaw',
};
const production:typeof development={
 source:'ae',chart:'qg',sources:'hb',apis:'ab',model:'Qt',pane:'Ks',paneApi:'bb',move:'rf',order:'vu',series:'Y_',
 type:'bh',formatter:'sl',apply:'vr',options:'N',scale:'Ft',id:'pl',first:'Lt',value:'Wt',price:'Mt',last:'Ae',
 color:'R',empty:'Le',toY:'Nt',toPrice:'Tn',create:'Ea',remove:'Aa',lines:'La',line:'Yg',attach:'ol',detach:'_l',
 refresh:'ka',layer:'ub',drop:'if',send:'gb',info:'la',overlays:'fa',range:'ar',margins:'lr',raw:'sr',
};

// Options contain user functions. Copy mutable containers without serializing callbacks.
function copy(value:any):any {
 if(!value||typeof value!=='object')return value;
 if(Array.isArray(value))return value.map(copy);
 return Object.fromEntries(Object.keys(value).map(key=>[key,copy(value[key])]));
}

export function seriesInterface(chart:Host,module:WebAssembly.Module,kernel:AutoRangeKernel,dev:boolean){
 const f=dev?development:production,Range=priceRangeType(kernel,dev);
 const sources=chart[f.sources] as Map<Host,Host>,apis=chart[f.apis] as Map<Host,Host>;
 function priceLine(line:Host){
  return {[f.line]:()=>line,options:()=>line[f.options](),applyOptions:(patch:Host)=>line[f.apply](patch)};
 }
 function bind(bootstrap:Host|undefined,source:Host,id:number,refresh:()=>void){
  const model=source[f.model](),pane=()=>model[f.pane](source);
  const requestUpdate=()=>model[f.refresh]();
  const convert=(method:string,n:number)=>{
   const first=source[f.first]();
   return first===null?null:source[f.scale]()[method](n,first[f.value]);
  };
  const api:Host={
   [f.source]:source,[f.chart]:chart,
   priceFormatter:()=>source[f.formatter](),
   priceToCoordinate:(n:number)=>convert(f.toY,n),coordinateToPrice:(n:number)=>convert(f.toPrice,n),
   options:()=>copy(source[f.options]()),applyOptions:(options:Host)=>source[f.apply](options),
   seriesType:()=>source[f.type](),
   lastValueData(global:boolean){
    const last=source[f.last](global);
    return last[f.empty]?{noData:true}:{noData:false,price:last[f.price],color:last[f.color]};
   },
   getPane(){
    const owner=pane();
    if(owner===null)throw Error('Value is null');
    return chart[f.paneApi](owner);
   },
   moveToPane:(index:number)=>model[f.move](source,index),
   seriesOrder:()=>pane()?.[f.series]().indexOf(source)??-1,
   setSeriesOrder:(order:number)=>pane()?.[f.order](source,order),
   priceScale:()=>chart.priceScale(source[f.scale]()[f.id](),api.getPane().paneIndex()),
   createPriceLine(options:Host){
    if(dev&&typeof options.price!=='number')throw Error(`Assertion failed: the type of 'price' price line's property must be a number, got '${typeof options.price}'`);
    const line:Host=priceLinePreset(module);
    for(const [key,value] of Object.entries(options)){
     if(value!==undefined&&!['__proto__','prototype','constructor'].includes(key))line[key]=value;
    }
    return priceLine(source[f.create](line));
   },
   priceLines:()=>source[f.lines]().map(priceLine),
   removePriceLine:(line:Host)=>source[f.remove](line[f.line]()),
   attachPrimitive(overlay:Host){
    source[f.attach](overlay);
    overlay.attached?.({chart,series:api,requestUpdate,horzScaleBehavior:chart.horzBehaviour()});
   },
   detachPrimitive(overlay:Host){
    source[f.detach](overlay);overlay.detached?.();requestUpdate();
   },
  };
  // Read all numeric data before invoking callbacks. Reentrant updates can
  // replace a series or grow WASM memory while a provider is executing.
  const kind=source[f.type]();
  const mode=kind==='Histogram'?2:['Line','Area','Baseline'].includes(kind)?1:0;
  source[f.info]=(left:number,right:number)=>{
   const options=source[f.options]();
   function measure(){
    if(!Number.isInteger(left)||!Number.isInteger(right))return null;
    refresh();
    const ptr=kernel.series_auto_range(id,left,right,mode,mode===2?options.base:0);
    if(!ptr)return null;
    const [present,low,high]=new Float64Array(kernel.memory.buffer,ptr,3);
    let priceRange=present?{minValue:low,maxValue:high}:null;
    let margins;
    for(const overlay of source[f.overlays]){
     const extra=overlay[f.info](left,right);
     const bounds=extra?.priceRange;
     if(bounds)priceRange=priceRange?{
      minValue:kernel.price_range_merge(priceRange.minValue,bounds.minValue,true),
      maxValue:kernel.price_range_merge(priceRange.maxValue,bounds.maxValue,false),
     }:{minValue:bounds.minValue,maxValue:bounds.maxValue};
     if(extra?.margins)margins=extra.margins;
    }
    return {priceRange,margins};
   }
   const info=options.autoscaleInfoProvider===undefined?measure():options.autoscaleInfoProvider(measure);
   if(info===null)return null;
   const bounds=info.priceRange,margins=info.margins||null;
   const range:Host|null=bounds===null?null:new Range(bounds.minValue,bounds.maxValue);
   return {[f.range]:()=>range,[f.margins]:()=>margins,
    [f.raw]:()=>({priceRange:range===null?null:range[f.raw](),margins:margins||undefined})};
  };
  if(bootstrap)sources.delete(bootstrap);
  sources.set(api,source);apis.set(source,api);
  return api;
 }
 function forget(source:Host){
  const api=apis.get(source);
  if(api)sources.delete(api);
  apis.delete(source);
 }
 function remove(api:Host){
  const source=sources.get(api);
  if(!source)throw Error('Value is undefined');
  const update=chart[f.layer][f.drop](source);
  source[f.model]()[f.drop](source);
  chart[f.send](update);
  forget(source);
  return source;
 }
 return {bind,remove,forget};
}
