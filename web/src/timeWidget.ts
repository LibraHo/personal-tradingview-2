import {chartInput} from './chartInput';
import type {IChartApi,IHorzScaleBehavior,Time} from 'lightweight-charts';
import {chartCanvas,chartLayers} from './chartCanvas';
import {createTextCache} from './textMeasurements';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;

export function installTimeWidget(chart:IChartApi,behavior:IHorzScaleBehavior<Time>,kernel:Kernel,dev:boolean){
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const slot=(name:string,min:string)=>dev?'_private__'+name:min;
 const host:Host=(chart as unknown as Host)[slot('chartWidget','hv')];
 const api=chart.timeScale() as unknown as Host,model=api[slot('model','sn')],time=api[slot('timeScale','ia')];
 const handle=slot('timeAxisWidget','vM'),settings=model[key('options','N')](),layout=settings.layout;
 const size=slot('size','nm'),changed=slot('sizeChanged','Nw'),base=slot('canvasBinding','wm');
 const element=key('getElement','fv'),destroy=key('destroy','m'),bitmap=key('getBitmapSize','vv'),copy=key('drawBitmap','mv');
 const cell=slot('cell','uv'),sizing=slot('isSettingSize','lm'),mouse=slot('mouseEventHandler','sv');
 const dirty=slot('invalidated','xt'),config=slot('options','yn'),signals=model[key('priceScalesOptionsChanged','N_')]();
 const row=document.createElement('tr'),cells=Array.from({length:3},()=>row.insertCell());
 for(const td of cells)td.style.padding='0';
 const container=document.createElement('div');
 Object.assign(container.style,{width:'100%',height:'100%',position:'relative',overflow:'hidden'});
 cells[1].append(container);
 const widget:Host={
  [size]:{width:0,height:0},[sizing]:false,[cell]:cells[1],[config]:layout,[changed]:host[changed],
  [slot('horzScaleBehavior','Pu')]:behavior,[slot('widthCache','rm')]:createTextCache(dev,5),
  [element]:()=>row,[key('getSize','pv')]:()=>widget[size],[key('sizeChanged','qw')]:()=>widget[changed],
  [key('update','Pt')]:()=>time[key('marks','zl')](),
 };
 const redraw=()=>{if(!widget[sizing])model[key('lightUpdate','mr')]()};
 const layers=chartLayers(container,redraw);
 widget[base]=layers.base;
 widget[slot('topCanvasBinding','Mm')]=layers.overlay;
 widget[bitmap]=layers.bitmap;
 widget[copy]=layers.copy;

 const font=()=>layout.fontSize+'px '+layout.fontFamily;
 widget[slot('lineColor','Qw')]=()=>settings.timeScale.borderColor;
 widget[slot('textColor','H')]=()=>layout.textColor;
 widget[slot('baseFont','ym')]=font;
 widget[slot('baseBoldFont','iM')]=()=>'bold '+font();
 const cache=createTextCache(dev),face=key('font','k');
 const metrics:Host={
  [key('widthCache','Qi')]:cache,[key('borderSize','S')]:1,[key('tickLength','C')]:5,[key('baselineOffset','L')]:0,
 };
 widget[slot('getRendererOptions','Gw')]=()=>{
  const value=font();
  if(value!==metrics[face]){
   const n=layout.fontSize;
   metrics[face]=value;
   metrics[key('fontSize','P')]=n;
   metrics[key('paddingTop','A')]=metrics[key('paddingBottom','I')]=kernel.time_axis_padding(n,0);
   metrics[key('paddingHorizontal','tn')]=kernel.time_axis_padding(n,1);
   metrics[key('labelBottomOffset','Zw')]=kernel.time_axis_padding(n,2);
   // The five edge-tick measurements age out in insertion order. Only
   // the pointer badge cache follows renderer font changes in V1.
   cache[key('reset','Os')]();
  }
  return metrics;
 };
 const corners=[
  [slot('leftStub','Lw'),key('leftStub','$w'),'leftPriceScale'],
  [slot('rightStub','zw'),key('rightStub','jw'),'rightPriceScale'],
 ];
 function createCorner(left:boolean){
  const box=document.createElement('div');
  Object.assign(box.style,{width:'25px',height:'100%',position:'relative',overflow:'hidden'});
  const corner:Host={
   [size]:{width:0,height:0},[dirty]:true,[config]:settings,[cell]:box,[element]:()=>box,
   [slot('isLeft','dm')]:left,[slot('rendererOptionsProvider','bd')]:{[key('options','N')]:()=>model[key('priceAxisRendererOptions','Js')]()},
   [slot('bottomColor','Aw')]:()=>model[key('backgroundBottomColor','af')](),
   // V1 uses the left border toggle for both joins with the time axis.
   [slot('borderVisible','Ew')]:()=>settings.leftPriceScale.borderVisible&&settings.timeScale.borderVisible,
  };
  const layer=chartCanvas(box,1,()=>{corner[dirty]=true;redraw()});
  corner[base]=layer.binding;
  corner[bitmap]=()=>layer.binding.bitmapSize;
  corner[copy]=(ctx:CanvasRenderingContext2D,x:number,y:number)=>{
   const {width,height}=layer.binding.bitmapSize;
   if(width&&height)ctx.drawImage(layer.canvas,x,y);
  };
  corner[destroy]=()=>{layer.dispose();box.remove()};
  return corner;
 }
 function syncCorners(){
  corners.forEach(([field,,side],index)=>{
   const visible=settings[side].visible;
   if(visible&&!widget[field]){
    const corner=widget[field]=createCorner(index===0);
    cells[index*2].append(corner[element]());
   }else if(!visible&&widget[field]){
    widget[field][destroy]();
    widget[field]=null;
   }
  });
 }
 for(const [field,read] of corners){widget[field]=null;widget[read]=()=>widget[field]}
 const unsubscribe=key('unsubscribeAll','u');
 signals[key('subscribe','i')](syncCorners,widget);
 syncCorners();

 let dragging=false;
 function input(code:number,e?:Host){
  const controls=settings.handleScale;
  const action=kernel.axis_input(code,dragging,controls.axisPressedMouseMove.time,
   code===0&&time[key('isEmpty','Zi')](),false,controls.axisDoubleClickReset.time);
  switch(action){
   case 1:dragging=true;model[key('startScaleTime','Fd')](e!.localX);break;
   case 2:model[key('scaleTimeTo','qd')](e!.localX);break;
   case 3:dragging=false;model[key('endScaleTime','Yd')]();break;
   case 4:model[key('resetTimeScale','ws')]();break;
   case 5:cells[1].style.cursor='ew-resize';break;
  }
 }
 widget[key('mouseDownEvent','Fp')]=widget[key('touchStartEvent','Op')]=(e:Host)=>input(0,e);
 widget[key('pressedMouseMoveEvent','Dp')]=widget[key('touchMoveEvent','Tp')]=(e:Host)=>input(1,e);
 widget[key('mouseDownOutsideEvent','Wp')]=widget[key('mouseUpEvent','Ep')]=widget[key('touchEndEvent','Vp')]=()=>input(2);
 widget[key('mouseDoubleClickEvent','fp')]=widget[key('doubleTapEvent','_p')]=()=>input(3);
 widget[key('mouseEnterEvent','bp')]=()=>input(4);
 widget[key('mouseLeaveEvent','Zp')]=()=>{cells[1].style.cursor='default'};
 widget[mouse]=chartInput(layers.overlay.canvasElement,widget,{
  [key('treatVertTouchDragAsPageScroll','Pp')]:()=>true,
  [key('treatHorzTouchDragAsPageScroll','kp')]:()=>!settings.handleScroll.horzTouchDrag,
 },kernel,dev);
 widget[destroy]=()=>{
  signals[unsubscribe](widget);
  widget[mouse][destroy]();
  for(const [field] of corners)widget[field]?.[destroy]();
  layers.dispose();
  row.remove();
 };
 row.style.display=settings.timeScale.visible?'':'none';
 host[slot('tableElement','uM')].append(row);
 host[handle]=api[handle]=widget;
}
