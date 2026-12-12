import type {ChartOptions,DeepPartial,IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Options=DeepPartial<ChartOptions>;
type Host=Record<string,any>;
const development={
 widget:'_private__chartWidget',model:'_private__model',container:'_private__container',element:'_private__element',
 table:'_private__tableElement',options:'_private__options',height:'_private__height',width:'_private__width',
 time:'_private__timeAxisWidget',getElement:'_internal_getElement',panes:'_private__paneWidgets',
 separators:'_private__paneSeparators',size:'_internal_getSize',update:'_internal_update',
 leftVisible:'_private__isLeftAxisVisible',rightVisible:'_private__isRightAxisVisible',
 left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',axisWidth:'_internal_getPriceAxisWidth',
 getWidth:'_internal_getWidth',state:'_internal_state',leftScale:'_private__leftPriceScale',rightScale:'_private__rightPriceScale',
 getOptions:'_internal_options',resize:'_internal_resize',active:'_internal_autoSizeActive',apply:'_internal_applyOptions',
 full:'_internal_fullUpdate',draw:'_private__drawImpl',pending:'_private__invalidateMask',raf:'_private__drawRafId',
 planned:'_private__drawPlanned',zoom:'_internal_zoomTime',scroll:'_internal_scrollChart',
 listener:'_private__setMouseWheelEventListener',traverse:'_private__traverseLayout',
};
const production:typeof development={
 widget:'hv',model:'sn',container:'Kv',element:'jv',table:'uM',options:'yn',height:'oo',width:'k_',
 time:'vM',getElement:'fv',panes:'nM',separators:'sM',size:'pv',update:'Pt',leftVisible:'IM',rightVisible:'VM',
 left:'yw',right:'Pw',axisWidth:'DM',getWidth:'Tm',state:'yv',leftScale:'B_',rightScale:'A_',getOptions:'N',
 resize:'wM',active:'CM',apply:'vr',full:'ka',draw:'yM',pending:'aM',raf:'eM',planned:'lM',zoom:'Wd',scroll:'Hd',
 listener:'fM',traverse:'RM',
};

const enum Source{Mount,Manual,Observer,Options}
function measure(kernel:Kernel,width:number,height:number,oldWidth:number,oldHeight:number,source:Source,auto=false,force=false){
 const p=kernel.chart_resize(width,height,oldWidth,oldHeight,source,auto,force);
 const [action,w,h]=new Float64Array(kernel.memory.buffer,p,3);
 if(action<0)throw Error('Negative '+(action===-1?'width':'height')+' is not allowed for Size');
 return {action,width:w,height:h};
}

// The bootstrap model constructs its first pane in a detached node. Only the
// V2 surface is mounted, and only its observer can schedule container resizes.
export function initialSurface(kernel:Kernel,parent:HTMLElement,options:Options){
 const rect=parent.getBoundingClientRect();
 const {width,height}=measure(kernel,options.width??0,options.height??0,rect.width,rect.height,Source.Mount);
 return {width,height,autoSize:false};
}

function normalize(options:Options){
 const scale=options.handleScale,scroll=options.handleScroll;
 const pair=(enabled:boolean)=>({time:enabled,price:enabled});
 if(typeof scale==='boolean'){
  options.handleScale={mouseWheel:scale,pinch:scale,axisPressedMouseMove:pair(scale),axisDoubleClickReset:pair(scale)};
 }else if(scale){
  for(const key of ['axisPressedMouseMove','axisDoubleClickReset'] as const){
   const value=scale[key];
   if(typeof value==='boolean')scale[key]=pair(value);
  }
 }
 if(typeof scroll==='boolean'){
  options.handleScroll={mouseWheel:scroll,pressedMouseMove:scroll,horzTouchDrag:scroll,vertTouchDrag:scroll};
 }
 return options;
}

export function installChartContainer(chart:IChartApi,parent:HTMLElement,kernel:Kernel,dev:boolean,initial:Options){
 const f=dev?development:production;
 const host:Host=(chart as unknown as Host)[f.widget],model:Host=host[f.model],options=host[f.options];
 const root=document.createElement('div'),table=document.createElement('table');
 root.className='market-chart-surface';
 Object.assign(root.style,{overflow:'hidden',direction:'ltr',userSelect:'none',webkitUserSelect:'none',webkitTapHighlightColor:'transparent'});
 table.cellSpacing='0';
 host[f.listener](false);
 table.append(...Array.from((host[f.table] as HTMLElement).childNodes));
 root.append(table);
 host[f.container]=parent;host[f.element]=root;host[f.table]=table;
 options.autoSize=initial.autoSize??false;
 options.width=initial.width??0;options.height=initial.height??0;
 let observer:ResizeObserver|null=null,disposed=false;
 function active(){return observer!==null&&options.autoSize}
 function syncSize(){
  const width=host[f.width]+'px',height=host[f.height]+'px';
  root.style.width=active()?'100%':width;
  root.style.height=active()?'100%':height;
  table.style.width=width;table.style.height=height;
 }
 function flush(){
  if(host[f.raf])cancelAnimationFrame(host[f.raf]);
  host[f.raf]=0;host[f.planned]=false;
  const work=host[f.pending];host[f.pending]=null;
  if(work)host[f.draw](work,performance.now());
 }
 function resize(width:number,height:number,source:Source,force=false){
  if(disposed)return;
  const size=measure(kernel,width,height,host[f.width],host[f.height],source,active(),force);
  if(!size.action)return;
  host[f.width]=size.width;host[f.height]=size.height;
  syncSize();
  model[f.full]();
  if(size.action===2)flush();
 }
 function observe(){
  if(observer||typeof ResizeObserver==='undefined')return;
  const current=new ResizeObserver(entries=>{
   const latest=entries.at(-1);
   if(latest&&observer===current)resize(latest.contentRect.width,latest.contentRect.height,Source.Observer);
  });
  observer=current;
  current.observe(parent,{box:'border-box'});
 }
 function disconnect(){observer?.disconnect();observer=null}
 const ua=(navigator as Navigator & {userAgentData?:{platform:string;brands:{brand:string}[]}}).userAgentData;
 const windowsChrome=ua?.platform==='Windows'&&ua.brands.some(row=>row.brand==='Chromium');
 function wheel(event:WheelEvent){
  const unit=kernel.chart_wheel_unit(event.deltaMode,windowsChrome,window.devicePixelRatio);
  const ptr=kernel.chart_wheel(event.deltaX,event.deltaY,unit,options.handleScroll.mouseWheel,options.handleScale.mouseWheel);
  const [shift,zoom]=new Float64Array(kernel.memory.buffer,ptr,2);
  if(!shift&&!zoom)return;
  if(event.cancelable)event.preventDefault();
  if(zoom)model[f.zoom](event.clientX-root.getBoundingClientRect().left,zoom);
  if(shift)model[f.scroll](shift);
 }
 function listen(enabled:boolean){
  if(enabled)root.addEventListener('wheel',wheel,{passive:false});
  else root.removeEventListener('wheel',wheel);
 }
 const wheels=()=>Boolean(options.handleScroll.mouseWheel||options.handleScale.mouseWheel);
 function apply(patch:Options){
  const before=wheels();
  model[f.apply](patch);
  const actions=kernel.chart_surface_actions(observer!==null,patch.autoSize===undefined?-1:Number(patch.autoSize),
   patch.width!==undefined||patch.height!==undefined,before,wheels(),!!patch.layout?.panes);
  if(actions&8)listen(wheels());
  if(actions&16)for(const divider of host[f.separators])divider[f.update]();
  host[f.time][f.getElement]().style.display=options.timeScale.visible?'':'none';
  if(actions&1)disconnect();
  if(actions&2)observe();
  if(actions&3)syncSize();
  if(actions&4)resize(patch.width??0,patch.height??0,Source.Options);
 }
 const visible=(side:string)=>Boolean(host[f.panes][0]?.[f.state]()?.[side][f.getOptions]().visible);
 host[f.leftVisible]=()=>visible(f.leftScale);
 host[f.rightVisible]=()=>visible(f.rightScale);
 host[f.axisWidth]=(side:string)=>{
  const left=side==='left';
  if(!visible(left?f.leftScale:f.rightScale))return 0;
  const widget=host[f.panes][0][left?f.left:f.right]();
  if(widget===null)throw Error('Value is null');
  return widget[f.getWidth]();
 };
 host[f.active]=chart.autoSizeActive=active;
 host[f.listener]=listen;
 host[f.apply]=apply;
 host[f.resize]=chart.resize=(w,h,force=false)=>resize(w,h,Source.Manual,force);
 chart.chartElement=()=>root;
 chart.options=()=>options;
 chart.paneSize=(index=0)=>{
  const pane=host[f.panes][index];
  if(!pane)throw Error('Value is undefined');
  const {width,height}=pane[f.size]();
  return {height,width};
 };
 chart.applyOptions=patch=>{
  if(dev)for(const name of ['colorSpace','colorParsers'] as const){
   const value=patch.layout?.[name];
   if(value!==undefined&&value!==options.layout[name])throw Error(name+' option should not be changed once the chart has been created.');
  }
  apply(normalize(patch));
 };
 chart.takeScreenshot=(top=false,crosshair=false)=>{
  const original=options.crosshair.mode;
  try{
   if(!crosshair)apply({crosshair:{mode:2}});
   flush();
   const {width,height}=host[f.traverse](null);
   const canvas=document.createElement('canvas');
   canvas.width=width;canvas.height=height;
   const ctx=canvas.getContext('2d');
   if(!ctx)throw Error('Canvas 2D context unavailable');
   host[f.traverse](ctx,top);
   return canvas;
  }finally{if(!crosshair)model[f.apply]({crosshair:{mode:original}})}
 };
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const removeAll=key('unsubscribeAll','u'),subscribe=key('subscribe','i'),destroy=key('destroy','m');
 const click=key('clicked','mw'),double=key('dblClicked','ww'),move=key('crosshairMoved','Bd');
 const inputs=[model[key('timeScale','Et')]()[key('optionsApplied','Jc')](),model[key('priceScalesOptionsChanged','N_')]()];
 for(const input of inputs){
  input[removeAll](host);
  input[subscribe](()=>model[f.full](),host);
 }
 const signals=[click,double,move].map(name=>{
  const signal=host[name]();
  host[name]=()=>signal;
  return signal;
 });
 host[key('model','Qt')]=()=>model;
 host[f.getOptions]=()=>options;
 host[key('paneWidgets','lv')]=()=>host[f.panes];
 host[key('timeAxisWidget','bM')]=()=>host[f.time];
 host[key('element','Mv')]=chart.chartElement;
 host[key('paneSize','AM')]=chart.paneSize;
 host[key('takeScreenshot','TM')]=(top=false)=>chart.takeScreenshot(top,true);
 let cursor:string|null=null;
 host[key('getCursorOverrideStyle','EM')]=()=>cursor;
 host[key('setCursorStyle','BM')]=(value:string|null)=>{
  cursor=value;
  if(value)root.style.cursor=value;
  else root.style.removeProperty('cursor');
 };
 host[destroy]=()=>{
  if(host[f.raf])cancelAnimationFrame(host[f.raf]);
  host[f.raf]=0;host[f.pending]=null;host[f.planned]=false;
  model[dev?'_private__invalidateHandler':'gd']=null;
  for(const input of inputs)input[removeAll](host);
  model[move]()[removeAll](host);
  model[destroy]();
  for(const pane of host[f.panes]){
   pane[click]()[removeAll](host);
   pane[double]()[removeAll](host);
   pane[f.getElement]().remove();
   pane[destroy]();
  }
  for(const divider of host[f.separators]){
   divider[f.getElement]().remove();
   divider[destroy]();
  }
  host[f.panes].length=host[f.separators].length=0;
  host[f.time][destroy]();
  for(const event of signals)event[destroy]();
 };
 Object.setPrototypeOf(host,Object.prototype);
 const release=chart.remove.bind(chart);
 chart.remove=()=>{
  if(disposed)return;
  disposed=true;disconnect();listen(false);
  try{release()}finally{root.remove()}
 };
 if(options.autoSize)observe();
 syncSize();listen(wheels());parent.append(root);
}
