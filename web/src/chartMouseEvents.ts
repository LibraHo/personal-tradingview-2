import type {IChartApi} from 'lightweight-charts';
import {publicSeriesRow} from './seriesHistory';

type Host=Record<string,any>;
type Kernel={
 memory:WebAssembly.Memory;
 series_color_fields(kind:number):number;
 series_event_handles(count:number):number;
 series_event_rows(index:number):void;
 chart_event_target(kind:number,pane:boolean,identified:boolean):number;
};
type Registered=(source:Host)=>{id:number;refresh():void}|undefined;
const development={
 type:'_internal_seriesType',check:'_internal_customSeriesWhitespaceCheck',
 apis:'_private__seriesMapReversed',sources:'_private__seriesMap',model:'_private__model',paneFor:'_internal_paneForSource',
 widget:'_private__chartWidget',widgets:'_private__paneWidgets',panes:'_internal_panes',owner:'_private__pane',
 all:'_internal_serieses',bars:'_internal_bars',rows:'_internal_rows',slot:'_internal_indexToTimeScalePoint',
 hovered:'_internal_hoveredSource',source:'_internal_source',object:'_internal_object',id:'_internal_externalId',
 kind:'_internal_itemType',style:'_internal_cursorStyle',setCursor:'_internal_setCursorStyle',
 onClick:'_private__onPaneWidgetClicked',onDouble:'_private__onPaneWidgetDblClicked',
 click:'_internal_clicked',double:'_internal_dblClicked',subscribe:'_internal_subscribe',unlink:'_internal_unsubscribeAll',
 synthetic:'_internal_setAndSaveSyntheticPosition',save:'_internal_setAndSaveCurrentPosition',clear:'_internal_clearCurrentPosition',
 prices:'_internal_defaultPriceScale',first:'_internal_firstValue',y:'_internal_priceToCoordinate',
 times:'_internal_timeScale',toIndex:'_internal_timeToIndex',x:'_internal_indexToCoordinate',cursor:'_internal_crosshairSource',
 hide:'_internal_clearPosition',invalidate:'_internal_cursorUpdate',moved:'_private__crosshairMoved',fire:'_internal_fire',
};
const production:typeof development={
 type:'bh',check:'cl',apis:'ab',sources:'hb',model:'sn',paneFor:'Ks',widget:'hv',widgets:'nM',panes:'Gn',owner:'yt',
 all:'Jn',bars:'Un',rows:'Bh',slot:'en',hovered:'cu',source:'uu',object:'bu',id:'te',kind:'ee',style:'gu',setCursor:'BM',
 onClick:'WM',onDouble:'HM',click:'mw',double:'ww',subscribe:'i',unlink:'u',
 synthetic:'Gd',save:'Kd',clear:'Zd',prices:'kn',first:'Lt',y:'Nt',times:'Et',toIndex:'Mc',x:'jt',cursor:'Vd',
 hide:'zn',invalidate:'Ya',moved:'wd',fire:'p',
};
const hitTypes=['','custom','price-line','marker','primitive'];
const sourceKinds=['series','series-primitive','pane-primitive'];
const objectKinds=['series','custom-object','custom-price-line','series-marker','primitive'];

export function installChartMouseEvents(chart:IChartApi,kernel:Kernel,dev:boolean,registered:Registered){
 const host=chart as unknown as Host,f=dev?development:production;
 const widget=host[f.widget],model=widget[f.model];
 const apis=host[f.apis] as Map<Host,Host>;
 const projectors=new Map<string,ReturnType<typeof publicSeriesRow>>();
 function projectRow(source:Host,row:Host){
   const kind=source[f.type]();
   let project=projectors.get(kind);
   if(!project){project=publicSeriesRow(kind,kernel,dev);projectors.set(kind,project)}
   const data=project(row);
   if(kind==='Custom'){
    const whitespace=source[f.check]();
    if(whitespace && whitespace(data)!==false)throw Error('Assertion failed');
   }else if(data.open===undefined && data.value===undefined)throw Error('Assertion failed');
   const api=apis.get(source);
   if(api===undefined)throw Error('Value is undefined');
   return [api,data] as const;
 }
 // The compatibility adapter also accepts prepared rows from external series.
 const fields=dev?{
  convert:'_private__convertMouseParams',rows:'_internal_seriesData',hovered:'_internal_hoveredSeries',
  info:'_internal_hoveredInfo',kind:'_internal_type',sourceKind:'_internal_sourceKind',objectKind:'_internal_objectKind',
  series:'_internal_series',objectId:'_internal_objectId',pane:'_internal_paneIndex',time:'_internal_originalTime',
  index:'_internal_index',point:'_internal_point',object:'_internal_hoveredObject',event:'_internal_touchMouseEventData',
 }:{
  convert:'fb',rows:'QM',hovered:'jM',info:'YM',kind:'ds',sourceKind:'KM',objectKind:'GM',series:'Y_',
  objectId:'ZM',pane:'XM',time:'Qr',index:'$n',point:'JM',object:'qM',event:'tg',
 };
 host[fields.convert]=(raw:Host)=>{
  const seriesData=new Map();
  raw[fields.rows].forEach((row:Host,source:Host)=>seriesData.set(...projectRow(source,row)));
  const info=raw[fields.info];
  const hoveredInfo=info===undefined?undefined:{
   type:info[fields.kind],sourceKind:info[fields.sourceKind],objectKind:info[fields.objectKind],
   series:apis.get(info[fields.series]),objectId:info[fields.objectId],paneIndex:info[fields.pane],
  };
  return {time:raw[fields.time],logical:raw[fields.index],point:raw[fields.point],paneIndex:raw[fields.pane],
   hoveredInfo,hoveredSeries:apis.get(raw[fields.hovered]),hoveredObjectId:raw[fields.object],seriesData,sourceEvent:raw[fields.event]};
 };
 function rows(index:number|null){
  const seriesData=new Map();
  if(index===null)return seriesData;
  // Never retain a borrowed WASM view over calls into a user-defined series.
  const sources:Host[]=model[f.all]().slice();
  const ids=sources.map(source=>{
   const state=registered(source);
   state?.refresh();
   return state?.id??0;
  });
  const ptr=kernel.series_event_handles(ids.length);
  const buffer=new Int32Array(kernel.memory.buffer,ptr,ids.length);
  buffer.set(ids);
  kernel.series_event_rows(index);
  const found=buffer.slice();
  const records=sources.map((source,i)=>found[i]<0?null:source[f.bars]()[f.rows]()[found[i]]);
  records.forEach((row,i)=>{if(row)seriesData.set(...projectRow(sources[i],row))});
  return seriesData;
 }
 function event(index:number|null,point:unknown,input:unknown,pane?:Host){
  const panes=model[f.panes]();
  const rank=pane?widget[f.widgets].indexOf(pane):panes.indexOf(model[f.cursor]()[f.owner]);
  const paneIndex=rank<0?undefined:rank;
  const hovered=model[f.hovered](),source=hovered?.[f.source],type=hovered?.[f.kind];
  const hoveredObjectId=hovered?.[f.object]?.[f.id],hoveredSeries=apis.get(source);
  const target=kernel.chart_event_target(hitTypes.indexOf(type),panes.includes(source),hoveredObjectId!==undefined);
  const hoveredInfo=type===undefined?undefined:{
   type,sourceKind:sourceKinds[target&255],objectKind:objectKinds[target>>>8],
   series:hoveredSeries,objectId:hoveredObjectId,paneIndex,
  };
  const time=index===null?undefined:model[f.times]()[f.slot](index)?.originalTime;
  return {time,logical:index??undefined,point:point??undefined,paneIndex,hoveredInfo,
   hoveredSeries,hoveredObjectId,seriesData:rows(index),sourceEvent:input??undefined};
 }
 for(const [signal,handler,emit] of [[f.click,f.onClick,'emitClick'],[f.double,f.onDouble,'emitDblClick']]){
  widget[handler]=(pane:Host,index:number|null,point:unknown,input:unknown)=>host[emit](()=>event(index,point,input,pane));
  for(const pane of widget[f.widgets]){
   const clicks=pane[signal]();
   clicks[f.unlink](widget);
   clicks[f.subscribe](widget[handler].bind(widget,pane),widget);
  }
 }
 const moved=model[f.moved];
 moved[f.unlink](widget);
 moved[f.subscribe]((index:number|null,point:unknown,input:unknown)=>{
  widget[f.setCursor](model[f.hovered]()?.[f.style]??null);
  host.emitCrosshairMove(()=>event(index,point,input));
 },widget);

 model[f.synthetic]=(price:number,time:unknown,pane:Host)=>{
  const prices=pane[f.prices](),first=prices[f.first]();
  if(first===null)throw Error('Value is null');
  const y=prices[f.y](price,first),scale=model[f.times](),index=scale[f.toIndex](time,true);
  if(index===null)throw Error('Value is null');
  model[f.save](scale[f.x](index),y,null,pane,true);
 };
 model[f.clear]=(silent?:boolean)=>{
  model[f.cursor]()[f.hide]();
  model[f.invalidate]();
  if(!silent)model[f.moved][f.fire](null,null,null);
 };
 chart.setCrosshairPosition=(price,time,series)=>{
  const source=host[f.sources].get(series);
  if(source===undefined)return;
  const pane=model[f.paneFor](source);
  if(pane!==null)model[f.synthetic](price,time,pane);
 };
 chart.clearCrosshairPosition=()=>model[f.clear](true);
}
