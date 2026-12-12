import type {IChartApi,IHorzScaleBehavior,Time} from 'lightweight-charts';
import {chartDelegate} from './chartListeners';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
const development={
 delegates:['_private__clickedDelegate','_private__dblClickedDelegate','_private__crosshairMovedDelegate'],
 widget:'_private__chartWidget',model:'_private__model',time:'_private__timeScale',timeWidget:'_private__timeAxisWidget',
 layer:'_private__dataLayer',sources:'_private__seriesMap',apis:'_private__seriesMapReversed',cache:'_private__panes',
 pane:'_private__getPaneApi',series:'_private__mapSeriesToApi',add:'_private__addSeriesImpl',behavior:'_internal__horzScaleBehavior',
 panes:'_internal_panes',create:'_private__addPane',preserve:'_internal_setPreserveEmptyPane',remove:'_internal_removePane',
 swap:'_internal_swapPanes',click:'_internal_clicked',double:'_internal_dblClicked',move:'_internal_crosshairMoved',
 bars:'_private__visibleBarsChanged',logical:'_private__logicalRangeChanged',timeEvent:'_private__timeRangeChanged',
 size:'_private__sizeChanged',subscribe:'_internal_subscribe',unsubscribe:'_internal_unsubscribe',unlink:'_internal_unsubscribeAll',
 has:'_internal_hasListeners',fire:'_internal_fire',destroy:'_internal_destroy',
};
const production:typeof development={
 delegates:['lb','ob','_b'],widget:'hv',model:'sn',time:'ia',timeWidget:'vM',layer:'ub',sources:'hb',apis:'ab',cache:'dd',pane:'bb',series:'Sb',
 add:'Mb',behavior:'cb',panes:'Gn',create:'cf',preserve:'j_',remove:'Ad',swap:'zd',click:'mw',double:'ww',move:'Bd',
 bars:'Ju',logical:'Qu',timeEvent:'nb',size:'Nw',subscribe:'i',unsubscribe:'_',unlink:'u',has:'v',fire:'p',destroy:'m',
};

// Take ownership before the first series or external listener is installed.
// Existing event subscriptions must be detached before replacing the surfaces.
export function chartApi(bootstrap:IChartApi,axis:IHorzScaleBehavior<Time>,kernel:ReturnType<typeof plotGeometry>,dev:boolean):IChartApi{
 const f=dev?development:production,initial=bootstrap as unknown as Host;
 const widget:Host=initial[f.widget],model:Host=widget[f.model],time:Host=model[f.time],timeWidget:Host=widget[f.timeWidget];
 for(const signal of [f.click,f.double,f.move])widget[signal]()[f.unlink](bootstrap);
 const channels:Host[]=[];
 function channel(){
  const event:Host=chartDelegate(kernel,dev);
  channels.push(event);
  return event;
 }
 const timeApi:Host={
  [f.model]:model,[f.time]:time,[f.timeWidget]:timeWidget,
  [f.timeEvent]:channel(),[f.logical]:channel(),[f.size]:channel(),
 };
 // Bootstrap range callbacks are bound to the old time API. Replace their
 // private channels before transferring the range model to the WASM timeline.
 for(const [key,event,read] of [[f.bars,f.timeEvent,'getVisibleRange'],[f.logical,f.logical,'getVisibleLogicalRange']]){
  const input=time[key]=channel(),listeners=timeApi[event];
  input[f.subscribe](()=>{if(listeners[f.has]())listeners[f.fire](timeApi[read]())});
 }
 const size=timeWidget[f.size]=channel();
 size[f.subscribe]((bounds:Host)=>timeApi[f.size][f.fire](bounds.width,bounds.height));
 const sources=new Map<Host,Host>(),apis=new Map<Host,Host>();
 const api:Host={
  [f.widget]:widget,[f.behavior]:axis,[f.sources]:sources,[f.apis]:apis,[f.cache]:new WeakMap(),
  [f.series](source:Host){
   const handle=apis.get(source);
   if(!handle)throw Error('Value is undefined');
   return handle;
  },
  // External custom definitions can still require the host's pane view factory.
  [f.add]:initial[f.add],addCustomSeries:initial.addCustomSeries,
  addSeries:(definition:Host,options?:Host,index?:number)=>api[f.add](definition,options,index),
  timeScale:()=>timeApi,horzBehaviour:()=>axis,
  panes:()=>model[f.panes]().map((pane:Host)=>api[f.pane](pane)),
  addPane(keep=false){
   const pane=model[f.create]();
   pane[f.preserve](keep);
   return api[f.pane](pane);
  },
  removePane(index:number){
   const panes=model[f.panes](),pane=panes[index];
   if(!pane||panes.length===1)return model[f.remove](index);
   // Remove each series through the data layer, so its timestamps and event
   // rows disappear too. The final removal can prune the pane on its own.
   for(const handle of api[f.pane](pane).getSeries())api.removeSeries(handle);
   const current=panes.indexOf(pane);
   if(current>=0)model[f.remove](current);
  },
  swapPanes:(first:number,second:number)=>model[f.swap](first,second),
  remove(){
   try{widget[f.destroy]()}
   finally{
    for(const event of channels)event[f.destroy]();
    for(const handle of sources.keys())handle[f.destroy]?.();
    sources.clear();apis.clear();api[f.layer]?.[f.destroy]();
   }
  },
 };
 for(const [i,name] of ['Click','DblClick','CrosshairMove'].entries()){
  const event=api[f.delegates[i]]=channel();
  api['subscribe'+name]=event[f.subscribe];
  api['unsubscribe'+name]=event[f.unsubscribe];
  api['emit'+name]=(read:()=>unknown)=>{if(event[f.has]())event[f.fire](read())};
 }
 return api as IChartApi;
}
