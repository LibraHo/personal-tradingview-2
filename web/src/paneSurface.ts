import {chartInput} from './chartInput';
import {chartLayers} from './chartCanvas';
import {chartDelegate} from './chartListeners';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;

export function paneSurface(chart:Host,model:Host,kernel:Kernel,dev:boolean){
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const slot=(name:string,min:string)=>dev?'_private__'+name:min;
 const state=slot('state','Jm'),cell=slot('paneCell','tw'),area=slot('size','nm'),sizing=slot('isSettingSize','lm');
 const left=slot('leftPriceAxisWidget','Nm'),right=slot('rightPriceAxisWidget','Fm'),destroy=key('destroy','m');
 const changed=key('onDestroyed','mu'),mouse=slot('mouseEventHandler','sv'),anchor=slot('startTrackPoint','Km');
 const start=slot('mouseTouchDownEvent','ow'),clear=slot('clearCrosshairPosition','pw');
 const update=key('updateAllViews','Nn'),config=model[key('options','N')]();
 const events=[
  ['mouseEnterEvent','bp'],['mouseMoveEvent','Sp'],['mouseDownEvent','Fp'],['pressedMouseMoveEvent','Dp'],
  ['mouseUpEvent','Ep'],['mouseLeaveEvent','Zp'],['mouseClickEvent','Ap'],['tapEvent','Bp'],
  ['mouseDoubleClickEvent','fp'],['doubleTapEvent','_p'],
 ];
 const stop=()=>model[key('stopTimeScaleAnimation','cs')]();
 return (pane:Host)=>{
  const row=document.createElement('tr'),cells=Array.from({length:3},()=>row.insertCell());
  for(const td of cells)td.style.padding='0';
  cells[1].style.position='relative';
  const container=document.createElement('div');
  container.className='market-pane-plot';
  Object.assign(container.style,{width:'100%',height:'100%',position:'relative',overflow:'hidden'});
  cells[1].append(container);
  const click:Host=chartDelegate(kernel,dev),double:Host=chartDelegate(kernel,dev);
  const widget:Host={
   [state]:null,[slot('chart','Gv')]:chart,[slot('model','sn')]:()=>model,[key('chart','_m')]:()=>chart,
   [cell]:cells[1],[slot('leftAxisCell','iw')]:cells[0],[slot('rightAxisCell','nw')]:cells[2],
   [left]:null,[right]:null,[area]:{width:0,height:0},[sizing]:false,[anchor]:null,
   [slot('longTap','Ym')]:false,[slot('exitTrackingModeOnNextTry','Gm')]:false,[slot('initCrosshairPosition','Zm')]:null,
   [key('leftPriceAxisWidget','yw')]:()=>widget[left],[key('rightPriceAxisWidget','Pw')]:()=>widget[right],
   [key('state','yv')]:()=>widget[state],[key('getElement','fv')]:()=>row,[key('getSize','pv')]:()=>widget[area],
   [key('clicked','mw')]:()=>click,[key('dblClicked','ww')]:()=>double,
  };
  const layers=chartLayers(container,()=>{if(widget[state]&&!widget[sizing])model[key('lightUpdate','mr')]()});
  widget[slot('canvasBinding','wm')]=layers.base;
  widget[slot('topCanvasBinding','Mm')]=layers.overlay;
  widget[key('getBitmapSize','vv')]=layers.bitmap;
  widget[key('drawBitmap','mv')]=layers.copy;
  function release(){
   widget[state]?.[changed]()[key('unsubscribeAll','u')](widget);
   widget[state]=null;
  }
  const bind=widget[key('setState','ew')]=(next:Host)=>{
   if(widget[state]===next)return;
   release();
   widget[state]=next;
   next[changed]()[key('subscribe','i')](release,widget,true);
   widget[key('updatePriceAxisWidgetsStates','sw')]?.();
  };
  bind(pane);
  widget[key('stretchFactor','F_')]=()=>widget[state]?.[key('stretchFactor','F_')]()??0;
  widget[key('setStretchFactor','W_')]=(value:number)=>widget[state]?.[key('setStretchFactor','W_')](value);
  widget[key('recalculatePriceScales','bw')]=()=>{
   const owner=widget[state];
   if(!owner)return;
   const recalc=key('recalculatePriceScale','G_');
   owner[recalc](owner[key('leftPriceScale','X_')]());
   owner[recalc](owner[key('rightPriceScale','J_')]());
   for(const source of owner[key('dataSources','kl')]()){
    if(!owner[key('isOverlay','Gs')](source))continue;
    const scale=source[key('priceScale','Ft')]();
    if(scale)owner[recalc](scale);
    source[update]();
   }
   for(const plugin of owner[key('primitives','Mu')]())plugin[update]();
  };
  widget[start]=()=>{
   if(!widget[state])return;
   stop();
   const active=document.activeElement;
   if(active instanceof HTMLElement&&active!==document.body&&active!==document.documentElement)active.blur();
   else document.getSelection()?.removeAllRanges();
  };
  widget[clear]=()=>model[key('clearCurrentPosition','Zd')]();
  events.forEach(([name,min],event)=>{
   widget[key(name,min)]=(e:Host)=>{
    const flags=kernel.pane_pointer_actions(event,!!widget[state]);
    if(flags&1)widget[anchor]=null;
    if(flags&2)widget[start]();
    if(flags&4)widget[slot('pressedMouseTouchMoveEvent','cw')](e);
    if(flags&8){widget[slot('longTap','Ym')]=false;widget[slot('endScroll','dw')](e)}
    if(flags&16)widget[slot('setCrosshairPosition','lw')](e.localX,e.localY,e);
    if(flags&32){model[key('setHoveredSource','Rd')](null);widget[clear]()}
    if(flags&192){
     const signal=flags&128?double:click;
     if(!signal[key('hasListeners','v')]())return;
     const index=model[key('timeScale','Et')]()[key('coordinateToIndex','Vc')](e.localX);
     signal[key('fire','p')](index,{x:e.localX,y:e.localY},e);
    }
   };
  });
  let pinch=1;
  widget[key('pinchStartEvent','$p')]=()=>{pinch=1;stop()};
  widget[key('pinchEvent','jp')]=(center:Host,value:number)=>{
   if(!config.handleScale.pinch)return;
   const delta=kernel.chart_pinch_delta(pinch,value);
   pinch=value;
   model[key('zoomTime','Wd')](center[key('x','_t')],delta);
  };
  widget[mouse]=chartInput(layers.overlay.canvasElement,widget,{
   [key('treatVertTouchDragAsPageScroll','Pp')]:()=>!widget[anchor]&&!config.handleScroll.vertTouchDrag,
   [key('treatHorzTouchDragAsPageScroll','kp')]:()=>!widget[anchor]&&!config.handleScroll.horzTouchDrag,
  },kernel,dev,container);
  widget[destroy]=()=>{
   release();
   widget[mouse][destroy]();
   widget[left]?.[destroy]();widget[right]?.[destroy]();
   click[destroy]();double[destroy]();
   layers.dispose();
   row.remove();
  };
  return widget;
 };
}
