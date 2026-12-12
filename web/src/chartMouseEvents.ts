import type {IChartApi} from 'lightweight-charts';
import {publicSeriesRow} from './seriesHistory';

type Host=Record<string,any>;
type Kernel={series_color_fields(kind:number):number};
const development={
 convert:'_private__convertMouseParams', rows:'_internal_seriesData', type:'_internal_seriesType', check:'_internal_customSeriesWhitespaceCheck',
 apis:'_private__seriesMapReversed', sources:'_private__seriesMap', model:'_private__model', paneFor:'_internal_paneForSource',
 hovered:'_internal_hoveredSeries', info:'_internal_hoveredInfo', kind:'_internal_type', sourceKind:'_internal_sourceKind',
 objectKind:'_internal_objectKind', series:'_internal_series', objectId:'_internal_objectId', pane:'_internal_paneIndex',
 time:'_internal_originalTime', index:'_internal_index', point:'_internal_point', object:'_internal_hoveredObject', event:'_internal_touchMouseEventData',
 synthetic:'_internal_setAndSaveSyntheticPosition',save:'_internal_setAndSaveCurrentPosition', clear:'_internal_clearCurrentPosition',
 prices:'_internal_defaultPriceScale', first:'_internal_firstValue', y:'_internal_priceToCoordinate',
 times:'_internal_timeScale', toIndex:'_internal_timeToIndex', x:'_internal_indexToCoordinate', cursor:'_internal_crosshairSource',
 hide:'_internal_clearPosition', invalidate:'_internal_cursorUpdate', moved:'_private__crosshairMoved', fire:'_internal_fire',
};
const production:typeof development={
 convert:'fb', rows:'QM', type:'bh', check:'cl', apis:'ab', sources:'hb', model:'sn', paneFor:'Ks',
 hovered:'jM', info:'YM', kind:'ds', sourceKind:'KM', objectKind:'GM', series:'Y_', objectId:'ZM', pane:'XM',
 time:'Qr', index:'$n', point:'JM', object:'qM', event:'tg', synthetic:'Gd', save:'Kd', clear:'Zd',
 prices:'kn', first:'Lt', y:'Nt', times:'Et', toIndex:'Mc', x:'jt', cursor:'Vd', hide:'zn', invalidate:'Ya', moved:'wd', fire:'p',
};

export function installChartMouseEvents(chart:IChartApi,kernel:Kernel,dev:boolean){
 const host=chart as unknown as Host, f=dev?development:production;
 const model=(chart.timeScale() as unknown as Host)[f.model];
 const apis=host[f.apis] as Map<Host,Host>;
 const projectors=new Map<string,ReturnType<typeof publicSeriesRow>>();
 // Keep public JS object identity while using the same WASM series layout as data() and pop().
 host[f.convert]=(raw:Host)=>{
  const seriesData=new Map();
  raw[f.rows].forEach((row:Host,source:Host)=>{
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
   seriesData.set(api,data);
  });
  const info=raw[f.info];
  // The widget recognizes only its own Series class. Resolve V2 sources
  // through the chart's registry, which also excludes pane-only primitives.
  const hovered=raw[f.hovered]??model[dev?'_internal_hoveredSource':'cu']()?.[dev?'_internal_source':'uu'];
  const hoveredInfo=info===undefined?undefined:{
   type:info[f.kind],sourceKind:info[f.sourceKind],objectKind:info[f.objectKind],series:apis.get(info[f.series]??hovered),
   objectId:info[f.objectId],paneIndex:info[f.pane],
  };
  return {time:raw[f.time],logical:raw[f.index],point:raw[f.point],paneIndex:raw[f.pane],hoveredInfo,
   hoveredSeries:apis.get(hovered),hoveredObjectId:raw[f.object],seriesData,sourceEvent:raw[f.event]};
 };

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
