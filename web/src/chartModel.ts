import {mergeChartOptions} from './chartOptions';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;

// Preserve the object referenced by existing widgets and subscriptions. All
// methods are installed per chart, so removing one chart cannot affect another.
export function installChartModel(model:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const method=(name:string,key:string)=>dev?'_internal_'+name:key;
 const slot=(name:string,key:string)=>dev?'_private__'+name:key;
 const read=[
  ['options','N','yn'],['panes','Gn','dd'],['timeScale','Et','ia'],['crosshairSource','Vd','Ct','crosshair'],
  ['crosshairMoved','Bd','wd'],['serieses','Jn','fd'],['hoveredSource','cu','vd'],['colorParser','Xi','Io'],
  ['rendererOptionsProvider','Jd','bd'],['priceScalesOptionsChanged','N_','md'],
  ['backgroundTopColor','$','Cd'],['backgroundBottomColor','af','Pd'],
 ];
 for(const [name,api,data,source] of read){
  const key=slot(source??name,data);
  model[method(name,api)]=()=>model[key];
 }
 const options=model[slot('options','yn')],time=model[slot('timeScale','ia')];
 const panes:Host[]=model[slot('panes','dd')],series:Host[]=model[slot('serieses','fd')];
 const visible=slot('visibleSerieses','pd'),hover=slot('hoveredSource','vd');
 const metrics:Host={[method('borderSize','S')]:1,[method('tickLength','C')]:5,[method('baselineOffset','L')]:0};
 const renderer=()=>{
  const {fontFamily,fontSize,textColor}=options.layout;
  const vertical=kernel.price_axis_padding(fontSize,0),horizontal=kernel.price_axis_padding(fontSize,1);
  metrics[method('fontSize','P')]=fontSize;
  metrics[method('fontFamily','T')]=fontFamily;
  metrics[method('font','k')]=fontSize+'px '+fontFamily;
  metrics[method('paddingTop','A')]=metrics[method('paddingBottom','I')]=vertical;
  metrics[method('paddingInner','V')]=metrics[method('paddingOuter','B')]=horizontal;
  metrics[method('color','R')]=textColor;
  metrics[method('paneBackgroundColor','D')]=model[slot('backgroundTopColor','Cd')];
  return metrics;
 };
 model[slot('rendererOptionsProvider','bd')]={[method('options','N')]:renderer};
 model[method('priceAxisRendererOptions','Js')]=()=>model[slot('rendererOptionsProvider','bd')][method('options','N')]();
 model[method('addPane','uf')]=()=>model[slot('addPane','cf')]();
 model[method('visibleSerieses','Wn')]=()=>model[visible]??=series.filter(s=>s[method('visible','It')]());
 model[method('invalidateVisibleSeries','Pa')]=()=>{model[visible]=null};

 const source=method('source','uu'),object=method('object','bu'),refresh=method('updateSource','Ta');
 const detail=[method('externalId','te'),method('hitTestData','ie')];
 const item=[method('cursorStyle','gu'),method('itemType','ee')];
 model[method('setHoveredSource','Rd')]=(next:Host|null)=>{
  const old=model[hover];
  const equal=item.every(k=>old?.[k]===next?.[k])&&detail.every(k=>old?.[object]?.[k]===next?.[object]?.[k]);
  const actions=kernel.chart_hover_change(old?.[source]===next?.[source],equal,old!=null,next!=null);
  if(actions&1)model[hover]=next;
  if(actions&2)model[refresh](old[source]);
  if(actions&4)model[refresh](next![source]);
 };
 const updateCursor=method('updateCrosshair','Ra'),recalc=method('recalculateAllPanes','Lc');
 const paneKey=method('pane','Kn'),recalculate=method('recalculate','ou'),width=method('setWidth','H_');
 model[updateCursor]=()=>{
  const cursor=model[slot('crosshair','Ct')],pane=cursor[paneKey]();
  if(pane!==null)model[method('setAndSaveCurrentPosition','Kd')](
   cursor[method('originCoordX','Bn')](),cursor[method('originCoordY','En')](),null,pane);
  cursor[method('updateAllViews','Nn')]();
 };
 model[method('recalculatePane','Ba')]=(pane:Host|null)=>pane?.[recalculate]();
 model[recalc]=()=>{
  panes.forEach(p=>p[recalculate]());
  model[updateCursor]();
 };
 model[method('setPaneHeight','Ed')]=(pane:Host,height:number)=>{
  pane[method('setHeight','$o')](height);
  model[recalc]();
 };
 model[width]=(size:number)=>{
  model[slot('width','k_')]=size;
  time[width](size);
  panes.forEach(p=>p[width](size));
  model[recalc]();
 };

 const prices=[method('startScalePrice','Q_'),method('scalePriceTo','tu'),method('endScalePrice','iu'),
  method('startScrollPrice','nu'),method('scrollPriceTo','su'),method('endScrollPrice','eu'),method('resetPriceScale','au')];
 prices.forEach((name,i)=>{
  model[name]=(pane:Host,axis:Host,x?:number)=>{
   const flags=kernel.chart_price_action(i,i>=3&&i<=5&&axis[method('isAutoScale','zo')]());
   if(flags&1)pane[name](axis,x);
   if(flags&2)model[updateCursor]();
   if(flags&4)model[slot('invalidate','kd')](model[slot('paneInvalidationMask','Nd')](pane,2));
  };
 });
 const gestures=[
  ['startScaleTime','Fd','startScale','u_'],['scaleTimeTo','qd','scaleTo','c_'],['endScaleTime','Yd','endScale','d_'],
  ['startScrollTime','Ud','startScroll','f_'],['scrollTimeTo','$d','scrollTo','p_'],['endScrollTime','jd','endScroll','v_'],
 ];
 gestures.forEach(([name,key,op,axisKey],i)=>{
  model[method(name,key)]=(x?:number)=>{
   time[method(op,axisKey)](x);
   if(i%3===1)model[recalc]();
   if(i%3===2)model[method('lightUpdate','mr')]();
  };
 });
 model[method('zoomTime','Wd')]=(x:number,delta:number)=>{
  if(delta===0||time[method('isEmpty','Zi')]())return;
  time[method('zoom','Uc')](kernel.chart_zoom_anchor(x,time[method('width','nn')]()),delta);
  model[recalc]();
 };
 model[method('scrollChart','Hd')]=(x:number)=>{
  model[method('startScrollTime','Ud')](0);
  model[method('scrollTimeTo','$d')](x);
  model[method('endScrollTime','jd')]();
 };

 const top=slot('backgroundTopColor','Cd'),bottom=slot('backgroundBottomColor','Pd');
 const gradient=new Map<number,string>();
 const background=(side:number)=>{
  const bg=options.layout.background;
  return bg.type==='gradient'?(side===0?bg.topColor:bg.bottomColor):bg.color;
 };
 model[slot('getBackgroundColor','yd')]=background;
 model[method('backgroundColorAtYPercentFromTop','Ut')]=(value:number)=>{
  const a=model[top],b=model[bottom];
  if(a===b)return b;
  const step=kernel.chart_gradient_step(value);
  if(!gradient.has(step))gradient.set(step,model[slot('colorParser','Io')][method('gradientColorAtPercent','tt')](a,b,step/100));
  return gradient.get(step);
 };
 const fire=()=>model[slot('priceScalesOptionsChanged','md')][method('fire','p')]();
 const full=method('fullUpdate','ka'),apply=method('applyOptions','vr'),applyScale=method('applyScaleOptions','z_');
 model[apply]=(patch:Host)=>{
  const skipGaps=options.timeScale.ignoreWhitespaceIndices;
  mergeChartOptions(options,patch);
  panes.forEach(p=>p[applyScale](patch));
  if(patch.timeScale!==undefined)time[apply](patch.timeScale);
  if(skipGaps!==options.timeScale.ignoreWhitespaceIndices)time[method('recalculateIndicesWithData','dc')]();
  if(patch.localization!==undefined)time[method('applyLocalizationOptions','fc')](patch.localization);
  if(patch.leftPriceScale||patch.rightPriceScale)fire();
  model[top]=background(0);
  model[bottom]=background(1);
  gradient.clear();
  model[full]();
 };
 const byId=method('priceScaleById','O_');
 model[method('findPriceScale','Id')]=(id:string,index:number)=>{
  const pane=panes[index],axis=pane?.[byId](id);
  return axis==null?null:{[paneKey]:pane,[method('priceScale','Ft')]:axis};
 };
 model[method('applyPriceScaleOptions','Dd')]=(id:string,settings:Host,index=0)=>{
  const pane=panes[index];
  if(!pane){
   if(dev)throw Error('Trying to apply price scale options with incorrect pane index: '+index);
   return;
  }
  if(id==='left'||id==='right'){
   const patch={[id+'PriceScale']:settings};
   mergeChartOptions(options,patch);
   pane[applyScale](patch);
   fire();
   model[full]();
   return;
  }
  const axis=pane[byId](id);
  if(axis){axis[apply](settings);fire()}
  else if(dev)throw Error('Trying to apply price scale options with incorrect ID: '+id);
 };
 const destroy=method('destroy','m');
 model[destroy]=()=>{
  panes.forEach(p=>p[destroy]());
  panes.length=0;
  gradient.clear();
  for(const key of ['priceFormatter','percentageFormatter','timeFormatter'])options.localization[key]=undefined;
 };
 Object.setPrototypeOf(time,Object.prototype);
 Object.setPrototypeOf(model,Object.prototype);
}
