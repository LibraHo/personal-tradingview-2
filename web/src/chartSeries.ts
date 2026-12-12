import {commonSeriesOptions} from './seriesPresets';
import {seriesSource,type SourceKernel} from './seriesSource';
import {seriesLayers,type LayerKernel} from './seriesLayers';
import {seriesInterface,type AutoRangeKernel} from './seriesApi';
import {customDefinition,paneDefinition,candleSources,type PaneKernel} from './seriesPane';
import {installSeriesStyles,type StyleKernel} from './seriesStyles';
import {installSeriesPriceValues,type PriceValuesKernel} from './seriesPriceValues';
import {installChartMouseEvents} from './chartMouseEvents';
import {installPaneApi} from './paneApi';
import {installPriceScaleApi} from './priceScaleApi';
import {installSeriesFormatter,type FormatKernel} from './chartFormatters';
import {installSeriesListeners} from './chartListeners';
import {installSeriesCommit,type CommitKernel} from './seriesCommit';
import {installSeriesInput} from './seriesInput';
import type {IChartApi} from 'lightweight-charts';

type Host=Record<string,unknown>;
type Row=Record<string,number|number[]>;
type Kernel=SourceKernel & LayerKernel & AutoRangeKernel & PaneKernel & FormatKernel & CommitKernel & PriceValuesKernel & StyleKernel & {
 memory:WebAssembly.Memory;
 series_color_fields(kind:number):number;
 series_valid_input(value:number):boolean;
 series_logical_range(id:number,from:number,to:number):number;
 series_register(id:number,count:number):number;
 series_indices(id:number):number;
 series_buffer(id:number,count:number):number;
 series_segments(id:number,start:number,end:number):number;
 series_extent(id:number,start:number,end:number,mask:number):number;
 series_find(id:number,index:number,direction:number):number;
 series_event_handles(count:number):number;
 series_event_rows(index:number):void;
 chart_event_target(kind:number,pane:boolean,identified:boolean):number;
 series_drop(id:number):void;
};
const development={
 add:'_private__addSeriesImpl',send:'_private__sendUpdateToChart',source:'_internal__series',
 bars:'_internal_bars',rows:'_internal_rows',set:'_internal_setData',search:'_private__search',
 extent:'_internal_minMaxOnRangeCached',value:'_internal_value',index:'_internal_index',
 min:'_internal_min',max:'_internal_max',changed:'_internal_series',data:'_private__data',last:'_internal_last',
 firstIndex:'_internal_firstIndex',lastIndex:'_internal_lastIndex',size:'_internal_size',empty:'_internal_isEmpty',
 contains:'_internal_contains',valueAt:'_internal_valueAt',lookup:'_internal_search',indices:'_internal_indices'
};
const production:typeof development={
 add:'Mb',send:'gb',source:'ae',bars:'Un',rows:'Bh',set:'ht',search:'Ih',extent:'Eh',
 value:'Wt',index:'$n',min:'Uh',max:'$h',changed:'Y_',data:'qt',last:'kh',firstIndex:'Rh',lastIndex:'Qn',
 size:'Th',empty:'Zi',contains:'ze',valueAt:'Mh',lookup:'Hn',indices:'Lh'
};

export function installChartSeries(chart:IChartApi,module:WebAssembly.Module,dev:boolean){
 const f=dev?development:production,host=chart as unknown as Host;
 const kernel=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as Kernel;
 const scaleApi=installPriceScaleApi(host,kernel,dev);
 installPaneApi(host,kernel,dev,scaleApi);
 const handles=seriesInterface(host,module,kernel,dev);
 const layers=seriesLayers(kernel,dev);
 const sources=new WeakMap<Host,{id:number;dirty:boolean;refresh:()=>void}>();
 installChartMouseEvents(chart,kernel,dev,source=>sources.get(source));
 let sequence=0;
 function attach(source:Host){
  layers(source);
  const previous=(source[f.bars] as ()=>Host).call(source);
  if(source[f.data]!==previous)throw Error('Unsupported series data host');
  const state={id:++sequence,dirty:true,refresh};sources.set(source,state);
  let rows:Row[]=[];
  let indices:number[]|null=null;
  let registeredCount=0;
  function replace(next:Row[]){
   rows=next;state.dirty=true;indices=null;registeredCount=next.length;
   const ptr=kernel.series_register(state.id,next.length);
   const snapshot=new Float64Array(kernel.memory.buffer,ptr,next.length);
   for(let i=0;i<next.length;i++)snapshot[i]=next[i][f.index] as number;
  }
  function refresh(){
   if(!state.dirty)return;
   const p=kernel.series_buffer(state.id,rows.length);
   const data=new Float64Array(kernel.memory.buffer,p,rows.length*5);
   for(let i=0;i<rows.length;i++){
    const v=rows[i][f.value] as number[],j=i*5;
    data[j]=rows[i][f.index] as number;
    for(let k=0;k<4;k++)data[j+1+k]=v[k];
   }
   state.dirty=false;
  }
  function position(index:number,mode=0){
   refresh();
   const direction=mode===0||mode===1||mode===-1?mode:2;
   const i=kernel.series_find(state.id,index,direction);
   if(i===-2)throw new TypeError('Unknown search mode');
   return i===-1?null:i;
  }
  function lookup(index:number,mode=0){
   const i=position(index,mode);
   return i===null?null:{...rows[i],[f.index]:rows[i][f.index]};
  }
  function customExtent(start:number,end:number,plots:number[]){
   const ptr=kernel.series_segments(state.id,start,end);
   const length=new Uint32Array(kernel.memory.buffer,ptr,1)[0];
   const spans=new Uint32Array(kernel.memory.buffer,ptr+4,length).slice();
   type Bounds={low:number;high:number};
   const merge=(a:Bounds|null,b:Bounds|null):Bounds|null=>{
    if(!a||!b)return a??b;
    return {low:Math.min(a.low,b.low),high:Math.max(a.high,b.high)};
   };
   let result:Bounds|null=null;
   for(const plot of plots){
    let column:Bounds|null=null;
    for(let i=0;i<spans.length;i+=2){
     let group:Bounds|null=null;
     for(let j=spans[i];j<spans[i+1];j++){
      const value=(rows[j][f.value] as number[])[plot];
      if(Number.isNaN(value))continue;
      if(!group){group={low:value,high:value};continue}
      if(value<group.low)group.low=value;
      if(value>group.high)group.high=value;
     }
     column=merge(column,group);
    }
    result=merge(result,column);
   }
   return result?{[f.min]:result.low,[f.max]:result.high}:null;
  }
  function extent(start:number,end:number,plots:number[]){
   refresh();
   let mask=0;
   for(const plot of plots){
    if(!Number.isInteger(plot)||plot<0||plot>3)return customExtent(start,end,plots);
    mask|=1<<plot;
   }
   const ptr=kernel.series_extent(state.id,start,end,mask);
   if(!ptr)return null;
   const [min,max]=new Float64Array(kernel.memory.buffer,ptr,2);
   return {[f.min]:min,[f.max]:max};
  }
  replace((previous[f.rows] as ()=>Row[]).call(previous));
  source[f.data]={
   [f.rows]:()=>rows,[f.set]:replace,[f.search]:position,[f.lookup]:lookup,[f.valueAt]:(index:number)=>lookup(index),
   [f.contains]:(index:number)=>position(index)!==null,[f.extent]:extent,
   [f.last]:()=>rows.at(-1)??null,[f.size]:()=>rows.length,[f.empty]:()=>rows.length===0,
   [f.firstIndex]:()=>rows[0]?.[f.index]??null,[f.lastIndex]:()=>rows.at(-1)?.[f.index]??null,
   [f.indices]:()=>indices??=Array.from(new Float64Array(kernel.memory.buffer,kernel.series_indices(state.id),registeredCount)),
  };
  const api=handles.bind(source,state.id,refresh);
  const publicRow=installSeriesInput(host,api,source,kernel,dev,chart.horzBehaviour());
  installSeriesStyles(source,kernel,dev,lookup,candleSources.has(source));
  installSeriesPriceValues(source,kernel,state.id,dev,()=>rows,refresh,lookup);
  installSeriesFormatter(source,kernel,dev);
  installSeriesListeners(api,kernel,dev);
  const original=dev?'_internal_originalTime':'Qr';
  api.data=()=>rows.map(publicRow);
  api.dataByIndex=(index:number,direction?:number)=>{
   const at=position(index,direction);
   return at===null?null:publicRow(rows[at]);
  };
  api.barsInLogicalRange=(range:{from:number;to:number}|null)=>{
   if(range===null)return null;
   const {from,to}=range;
   if(!(from<=to))throw Error('Assertion failed: right should be >= left');
   refresh();
   const ptr=kernel.series_logical_range(state.id,from,to);
   if(!ptr)return null;
   const [barsBefore,barsAfter,left,right]=new Float64Array(kernel.memory.buffer,ptr,4);
   return left<0?{barsBefore,barsAfter}:{barsBefore,barsAfter,from:rows[left][original],to:rows[right][original]};
  };
  return api;
 }

 const wrap=paneDefinition(module,kernel,dev,source=>sources.get(source));
 const create=seriesSource(host,kernel,dev);
 host[f.add]=(definition:Host,options:Host={},index=0)=>{
  const wrapped={...wrap(definition)};
  if(typeof wrapped[dev?'_internal_createPaneView':'mb']!=='function')throw Error('Missing series pane view for '+definition.type);
  wrapped.defaultOptions={...commonSeriesOptions(module),...definition.defaultOptions as Host};
  if(!(index>=0))throw Error('Assertion failed: Index should be greater or equal to 0');
  const {source,add:mount}=create(wrapped,options);
  try{
   const api=attach(source);
   mount(index);
   return api;
  }catch(error){
   const state=sources.get(source);
   if(state){kernel.series_drop(state.id);sources.delete(source)}
   handles.forget(source);
   source[dev?'_internal_destroy':'m']();
   throw error;
  }
 };
 host.addCustomSeries=(view:Host,options?:Host,index?:number)=>
  (host[f.add] as Function)(customDefinition(view),options,index);
 installSeriesCommit(host,kernel,dev,chart.horzBehaviour(),source=>sources.get(source));
 chart.removeSeries=api=>{
  const source=handles.remove(api);
  const state=sources.get(source);
  if(state){kernel.series_drop(state.id);sources.delete(source)}
 };
}
