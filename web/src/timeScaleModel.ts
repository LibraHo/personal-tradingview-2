import {mergeChartOptions} from './chartOptions';

type Host=Record<string,any>;
export type TimeModelKernel={
 time_window_limit(value:number,lower:number,upper:number):number;
 time_window_zoom(spacing:number,scale:number):number;
 time_window_reanchor(offset:number,before:number,after:number):number;
 time_pixel_offset(offset:number,old:number,next:number):number;
 time_window_fix_left(offset:number,left:number):number;
 time_conflation_levels(spacing:number,ratio:number):number;
 time_conflation_factor(spacing:number,ratio:number,threshold:number):number;
};
const development={
 model:'_private__model',settings:'_private__options',options:'_internal_options',apply:'_internal_applyOptions',
 locale:'_private__localizationOptions',localize:'_internal_applyLocalizationOptions',axis:'_private__horzScaleBehavior',
 date:'_internal_formatDateTime',ticks:'_private__tickMarks',uniform:'_internal_setUniformDistribution',
 labels:'_private__formattedByWeight',cache:'_private__timeMarksCache',reindex:'_internal_recalculateIndicesWithData',
 points:'_private__points',point:'_internal_indexToTimeScalePoint',stamp:'_internal_indexToTime',has:'_internal_hasPoints',
 first:'_private__firstIndex',last:'_private__lastIndex',width:'_private__width',readWidth:'_internal_width',
 origin:'_private__baseIndexOrNull',base:'_internal_baseIndex',setBase:'_internal_setBaseIndex',empty:'_internal_isEmpty',
 invalid:'_private__visibleRangeInvalidated',publish:'_private__setVisibleRange',current:'_private__visibleRange',
 update:'_private__updateVisibleRange',logical:'_internal_visibleLogicalRange',strict:'_internal_visibleStrictRange',
 times:'_internal_visibleTimeRange',dates:'_internal_timeRangeForLogicalRange',floats:'_internal_logicalRange',
 integers:'_internal_strictRange',left:'_internal_left',right:'_internal_right',equals:'_internal_equals',
 barsChanged:'_private__visibleBarsChanged',logicalChanged:'_private__logicalRangeChanged',applied:'_private__optionsApplied',
 barsEvent:'_internal_visibleBarsChanged',logicalEvent:'_internal_logicalRangeChanged',settingsEvent:'_internal_optionsApplied',
 fire:'_internal_fire',spacing:'_private__barSpacing',getSpace:'_internal_barSpacing',space:'_internal_setBarSpacing',
 bound:'_private__correctBarSpacing',low:'_private__minBarSpacing',high:'_private__maxBarSpacing',assign:'_private__setBarSpacing',
 offset:'_private__rightOffset',getOffset:'_internal_rightOffset',setOffset:'_internal_setRightOffset',
 adjust:'_private__correctOffset',min:'_private__minRightOffset',max:'_private__maxRightOffset',redraw:'_internal_lightUpdate',
 recalc:'_internal_recalculateAllPanes',factor:'_internal_conflationFactor',zoom:'_internal_zoom',at:'_private__coordinateToFloatIndex',
 scroll:'_private__scrollStartPoint',scale:'_private__scaleStartPoint',state:'_private__commonTransitionStartState',
 startScroll:'_internal_startScroll',endScroll:'_internal_endScroll',startScale:'_internal_startScale',endScale:'_internal_endScale',
 reset:'_internal_restoreDefault',latest:'_internal_scrollToRealTime',animate:'_internal_scrollToOffsetAnimated',
};
const production:typeof development={
 model:'sn',settings:'yn',options:'N',apply:'vr',locale:'Do',localize:'fc',axis:'Pu',date:'rn',ticks:'Ku',uniform:'Eu',
 labels:'Gu',cache:'sc',reindex:'dc',points:'Yu',point:'en',stamp:'Rn',has:'gc',first:'yc',last:'Pc',width:'k_',readWidth:'nn',
 origin:'qu',base:'Dc',setBase:'Hc',empty:'Zi',invalid:'Xu',publish:'hd',current:'Zu',update:'bc',logical:'Sc',strict:'Ee',
 times:'xc',dates:'Cc',floats:'$u',integers:'Uu',left:'Na',right:'bi',equals:'Ze',barsChanged:'Ju',logicalChanged:'Qu',
 applied:'tc',barsEvent:'Zc',logicalEvent:'Xc',settingsEvent:'Jc',fire:'p',spacing:'oc',getSpace:'ml',space:'Ms',bound:'Tc',
 low:'ad',high:'ld',assign:'zc',offset:'lc',getOffset:'Oc',setOffset:'gs',adjust:'Rc',min:'od',max:'_d',redraw:'mr',recalc:'Lc',
 factor:'sd',zoom:'Uc',at:'Bc',scroll:'Po',scale:'yo',state:'nc',startScroll:'f_',endScroll:'v_',startScale:'u_',endScale:'d_',
 reset:'Wc',latest:'qc',animate:'Yc',
};

// Retain the object referenced by the chart's existing widgets and delegates.
// Data, range changes and zoom commands no longer call the stock time scale.
export function installTimeScaleModel(time:Host,engine:TimeModelKernel,dev:boolean){
 const f=dev?development:production,model=time[f.model],options=time[f.settings],locale=time[f.locale];
 const size=()=>time[f.points].length;
 const invalidate=()=>{time[f.invalid]=true};
 const redraw=()=>{model[f.recalc]();model[f.redraw]()};
 time[f.options]=()=>options;
 time[f.readWidth]=()=>time[f.width];
 time[f.getSpace]=()=>time[f.spacing];
 time[f.getOffset]=()=>time[f.offset];
 time[f.base]=()=>time[f.origin]||0;
 time[f.has]=()=>size()>0;
 time[f.first]=()=>size()?0:null;
 time[f.last]=()=>size()?size()-1:null;
 time[f.empty]=()=>!time[f.width]||!size()||time[f.origin]===null;
 time[f.point]=(index:number)=>time[f.points][index]??null;
 time[f.stamp]=(index:number)=>time[f.points][index]?.time??null;
 time[f.date]=(point:Host)=>locale.timeFormatter===undefined?time[f.axis].formatHorzItem(point.time):locale.timeFormatter(point.originalTime);
 time[f.barsEvent]=()=>time[f.barsChanged];
 time[f.logicalEvent]=()=>time[f.logicalChanged];
 time[f.settingsEvent]=()=>time[f.applied];
 time[f.strict]=()=>{time[f.update]();return time[f.current][f.integers]()};
 time[f.logical]=()=>{time[f.update]();return time[f.current][f.floats]()};
 time[f.times]=()=>{
  const range=time[f.strict]();
  return range===null?null:time[f.dates]({from:range[f.left](),to:range[f.right]()});
 };
 time[f.publish]=(next:Host)=>{
  const previous=time[f.current];
  time[f.current]=next;
  const notify=(method:string,event:string)=>{
   // An earlier callback may have replaced the range on this same chart.
   const before=previous[method](),after=time[f.current][method]();
   if(before===after||before&&after&&before[f.equals](after))return;
   time[event][f.fire]();
  };
  notify(f.integers,f.barsChanged);
  notify(f.floats,f.logicalChanged);
  time[f.cache]=null;
 };
 function limit(key:string,lower:number|null,upper:number){
  const next=engine.time_window_limit(time[key],lower??-Infinity,upper);
  if(time[key]!==next){time[key]=next;invalidate()}
 }
 time[f.adjust]=()=>limit(f.offset,time[f.min](),time[f.max]());
 time[f.bound]=()=>limit(f.spacing,time[f.low](),time[f.high]());
 time[f.assign]=(spacing:number)=>{
  const before=time[f.spacing];
  time[f.spacing]=spacing;
  time[f.bound]();
  if(time[f.spacing]!==before){invalidate();time[f.cache]=null}
 };
 time[f.space]=(spacing:number)=>{
  const old=time[f.spacing];
  time[f.assign](spacing);
  if(options.rightOffsetPixels!==undefined){
   time[f.offset]=engine.time_pixel_offset(time[f.offset],old,time[f.spacing]);
  }
  time[f.adjust]();redraw();
 };
 time[f.setOffset]=(value:number)=>{
  time[f.offset]=value;invalidate();time[f.adjust]();redraw();
 };
 function fixLeft(){
  if(!options.fixLeftEdge||!size())return;
  const range=time[f.strict]();
  if(!range)return;
  const left=range[f.left]();
  if(left<0)time[f.setOffset](engine.time_window_fix_left(time[f.offset],left));
  time[f.bound]();
 }
 time[f.setBase]=(base:number|null)=>{
  time[f.origin]=base;invalidate();time[f.adjust]();fixLeft();
 };
 time[dev?'_internal_possibleConflationFactors':'Sl']=()=>{
  const length=engine.time_conflation_levels(options.minBarSpacing,window.devicePixelRatio||1);
  return Array.from({length},(_,i)=>1<<i);
 };
 time[f.factor]=()=>options.enableConflation?
  engine.time_conflation_factor(time[f.spacing],window.devicePixelRatio||1,options.conflationThresholdFactor??1):1;
 time[f.zoom]=(x:number,scale:number)=>{
  const before=time[f.at](x);
  time[f.space](engine.time_window_zoom(time[f.spacing],scale));
  if(!options.rightBarStaysOnScroll)time[f.setOffset](engine.time_window_reanchor(time[f.offset],before,time[f.at](x)));
 };
 function begin(key:string,x:number){
  if(time[f.state]!==null||time[f.empty]())return;
  time[key]=x;
  time[f.state]={[f.getSpace]:time[f.spacing],[f.getOffset]:time[f.offset]};
 }
 function end(key:string){
  if(time[key]!==null){time[key]=null;time[f.state]=null}
 }
 time[f.startScroll]=(x:number)=>begin(f.scroll,x);
 time[f.endScroll]=()=>end(f.scroll);
 time[f.startScale]=(x:number)=>{if(time[f.scroll])end(f.scroll);begin(f.scale,x)};
 time[f.endScale]=()=>end(f.scale);
 time[f.latest]=()=>time[f.animate](options.rightOffset);
 time[f.reset]=()=>{
  invalidate();time[f.space](options.barSpacing);
  time[f.setOffset](options.rightOffsetPixels===undefined?options.rightOffset:options.rightOffsetPixels/time[f.spacing]);
 };
 function refreshLabels(){
  time[f.cache]=null;
  time[f.labels].clear();
  time[f.axis].updateFormatter(locale);
 }
 time[f.localize]=(patch:Host)=>{mergeChartOptions(locale,patch);refreshLabels()};
 time[f.apply]=(patch:Host)=>{
  const gaps=options.ignoreWhitespaceIndices;
  mergeChartOptions(options,patch);
  fixLeft();
  if(options.fixRightEdge){time[f.adjust]();time[f.bound]()}
  if(patch.barSpacing!==undefined)model[f.space](patch.barSpacing);
  if(patch.rightOffset!==undefined)model[f.setOffset](patch.rightOffset);
  if(patch.rightOffsetPixels!==undefined)model[f.setOffset](patch.rightOffsetPixels/(patch.barSpacing||time[f.spacing]));
  if(patch.minBarSpacing!==undefined||patch.maxBarSpacing!==undefined)model[f.space](patch.barSpacing??time[f.spacing]);
  if(gaps!==options.ignoreWhitespaceIndices)time[f.reindex]();
  if(patch.uniformDistribution!==undefined)time[f.ticks][f.uniform](options.uniformDistribution);
  refreshLabels();
  time[f.applied][f.fire]();
 };
}
