import type {IChartApi, IHorzScaleBehavior, Time} from 'lightweight-charts';

type Host = Record<string, any>;
const development = {
 scale:'_private__timeScale',model:'_private__model',widget:'_private__timeAxisWidget',
 offset:'_internal_rightOffset',setOffset:'_internal_setRightOffset',animate:'_internal_scrollToOffsetAnimated',
 realTime:'_internal_scrollToRealTime',visible:'_internal_visibleTimeRange',logical:'_internal_visibleLogicalRange',
 target:'_internal_setTargetLogicalRange',logicalRange:'_internal_logicalRangeForTimeRange',
 left:'_internal_left',right:'_internal_right',reset:'_internal_resetTimeScale',fit:'_internal_fitContent',
 empty:'_internal_isEmpty',x:'_internal_indexToCoordinate',index:'_internal_coordinateToIndex',point:'_internal_indexToTimeScalePoint',
 lookup:'_internal_timeToIndex',size:'_internal_getSize',apply:'_internal_applyOptions',options:'_internal_options',spacing:'_internal_barSpacing',
 timeChanged:'_private__timeRangeChanged',logicalChanged:'_private__logicalRangeChanged',sizeChanged:'_private__sizeChanged',
 subscribe:'_internal_subscribe',unsubscribe:'_internal_unsubscribe',
};
const production:typeof development = {
 scale:'ia',model:'sn',widget:'vM',offset:'Oc',setOffset:'gs',animate:'Yc',realTime:'qc',visible:'xc',logical:'Sc',
 target:'sf',logicalRange:'kc',left:'Na',right:'bi',reset:'ws',fit:'td',empty:'Zi',x:'jt',index:'Vc',point:'en',lookup:'Mc',
 size:'pv',apply:'vr',options:'N',spacing:'ml',timeChanged:'nb',logicalChanged:'Qu',sizeChanged:'Nw',subscribe:'i',unsubscribe:'_',
};

function optionSnapshot(value:any):any {
 if(!value || typeof value!=='object')return value;
 const copy:Host=Array.isArray(value)?[]:{};
 for(const name of Object.keys(value))copy[name]=optionSnapshot(value[name]);
 return copy;
}

// Preserve the scale object's identity for subscriptions established when the widget was created.
export function installTimeScaleApi(chart:IChartApi,axis:IHorzScaleBehavior<Time>,dev:boolean) {
 const f=dev?development:production, api=chart.timeScale() as unknown as Host;
 const scale=api[f.scale],model=api[f.model],widget=api[f.widget];
 Object.assign(api,{
  scrollPosition:()=>scale[f.offset](),
  scrollToPosition(position:number,animated:boolean){
   if(animated)scale[f.animate](position,1000);
   else model[f.setOffset](position);
  },
  scrollToRealTime(){scale[f.realTime]()},
  getVisibleRange(){
   const range=scale[f.visible]();
   return range===null?null:{from:range.from.originalTime,to:range.to.originalTime};
  },
  setVisibleRange(range:{from:Time;to:Time}){
   const times={from:axis.convertHorzItemToInternal(range.from),to:axis.convertHorzItemToInternal(range.to)};
   model[f.target](scale[f.logicalRange](times));
  },
  getVisibleLogicalRange(){
   const range=scale[f.logical]();
   return range===null?null:{from:range[f.left](),to:range[f.right]()};
  },
  setVisibleLogicalRange(range:{from:number;to:number}){
   if(!(range.from<=range.to))throw Error('Assertion failed: The from index cannot be after the to index.');
   model[f.target](range);
  },
  resetTimeScale(){model[f.reset]()},
  fitContent(){model[f.fit]()},
  logicalToCoordinate:(index:number)=>scale[f.empty]()?null:scale[f.x](index),
  coordinateToLogical:(x:number)=>scale[f.empty]()?null:scale[f.index](x),
  timeToIndex:(time:Time,nearest?:boolean)=>scale[f.lookup](axis.convertHorzItemToInternal(time),nearest),
  timeToCoordinate(time:Time){
   const index=api.timeToIndex(time,false);
   return index===null?null:scale[f.x](index);
  },
  coordinateToTime(x:number){return scale[f.point](scale[f.index](x))?.originalTime??null},
  width:()=>widget[f.size]().width,
  height:()=>widget[f.size]().height,
  subscribeVisibleTimeRangeChange:(cb:Function)=>{api[f.timeChanged][f.subscribe](cb)},
  unsubscribeVisibleTimeRangeChange:(cb:Function)=>{api[f.timeChanged][f.unsubscribe](cb)},
  subscribeVisibleLogicalRangeChange:(cb:Function)=>{api[f.logicalChanged][f.subscribe](cb)},
  unsubscribeVisibleLogicalRangeChange:(cb:Function)=>{api[f.logicalChanged][f.unsubscribe](cb)},
  subscribeSizeChange:(cb:Function)=>{api[f.sizeChanged][f.subscribe](cb)},
  unsubscribeSizeChange:(cb:Function)=>{api[f.sizeChanged][f.unsubscribe](cb)},
  applyOptions(options:Host){scale[f.apply](options)},
  options:()=>({...optionSnapshot(scale[f.options]()),barSpacing:scale[f.spacing]()}),
 });
}
