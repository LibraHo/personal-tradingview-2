import {chartInput} from './chartInput';
import {chartLayers} from './chartCanvas';
import {createTextCache} from './textMeasurements';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;

// The pane owns both price cells. Rebinding a pane changes the mark
// subscriptions without losing either canvas or the text measurements.
export function priceWidgets(model:Host,kernel:Kernel,dev:boolean){
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const slot=(name:string,min:string)=>dev?'_private__'+name:min;
 const options=key('options','N'),state=key('state','yv'),destroy=key('destroy','m'),element=key('getElement','fv');
 const settings=model[options](),resize=slot('isSettingSize','lm'),size=slot('size','nm'),scale=slot('priceScale','Ki');
 const marks=key('onMarksChanged','__'),bind=key('setPriceScale','un'),mouse=slot('mouseEventHandler','sv');
 const refresh=key('updatePriceAxisWidgetsStates','sw'),update=key('update','Pt');
 const sides=[
  ['left',slot('leftPriceAxisWidget','Nm'),slot('leftAxisCell','iw'),key('leftPriceScale','X_')],
  ['right',slot('rightPriceAxisWidget','Fm'),slot('rightAxisCell','nw'),key('rightPriceScale','J_')],
 ];
 function create(pane:Host,side:string){
  const cell=document.createElement('div');
  Object.assign(cell.style,{height:'100%',width:'25px',overflow:'hidden',position:'relative',left:'0'});
  const cache=createTextCache(dev,200);
  const view=(layer:string)=>(source:Host)=>{
   const axis=source[key('priceScale','Ft')]?.();
   return axis?.[key('id','pl')]()===side?source[key('pricePaneViews','Qa')]?.(layer)??[]:[];
  };
  const widget:Host={
   [slot('pane','yt')]:pane,[slot('options','yn')]:settings,[slot('layoutOptions','Ro')]:settings.layout,
   [slot('isLeft','dm')]:side==='left',[slot('cell','uv')]:cell,[size]:null,[resize]:false,[scale]:null,
   [slot('widthCache','rm')]:cache,[slot('sourcePaneViews','fm')]:view('normal'),
   [slot('sourceBottomPaneViews','vm')]:view('bottom'),[slot('sourceTopPaneViews','pm')]:view('top'),
  };
  const layers=chartLayers(cell,()=>{if(!widget[resize])model[key('lightUpdate','mr')]()});
  widget[slot('canvasBinding','wm')]=layers.base;
  widget[slot('topCanvasBinding','Mm')]=layers.overlay;
  widget[key('getBitmapSize','vv')]=layers.bitmap;
  widget[key('drawBitmap','mv')]=layers.copy;
  widget[element]=()=>cell;
  widget[key('getWidth','Tm')]=()=>widget[size]?.width??0;
  widget[key('fontSize','P')]=()=>settings.layout.fontSize;
  widget[key('priceScale','Ft')]=()=>widget[scale];
  widget[update]=()=>widget[scale]?.[key('marks','zl')]();
  let font='',previousWidth=0;
  const metrics=key('rendererOptions','xm'),face=key('font','k');
  widget[metrics]=()=>{
   const style=model[key('priceAxisRendererOptions','Js')]();
   if(font!==style[face]){cache[key('reset','Os')]();font=style[face]}
   return style;
  };
  widget[slot('baseFont','ym')]=()=>widget[metrics]()[face];
  const changed=()=>{
   const width=widget[key('optimalWidth','Cm')]?.()??0;
   if(width>previousWidth)model[key('fullUpdate','ka')]();
   previousWidth=width;
  };
  let dragging=false;
  const process=(event:number,e?:Host)=>{
   const axis=widget[scale];
   if(!axis)return;
   const controls=settings.handleScale;
   const relative=event===4&&(axis[key('isPercentage','je')]()||axis[key('isIndexedTo100','No')]());
   const action=kernel.axis_input(event,dragging,controls.axisPressedMouseMove.price,
    event===0&&axis[key('isEmpty','Zi')](),relative,controls.axisDoubleClickReset.price);
   switch(action){
    case 1:dragging=true;model[key('startScalePrice','Q_')](pane[state](),axis,e!.localY);break;
    case 2:model[key('scalePriceTo','tu')](pane[state](),axis,e!.localY);break;
    case 3:dragging=false;model[key('endScalePrice','iu')](pane[state](),axis);break;
    case 4:widget[key('reset','Os')]();break;
    case 5:cell.style.cursor='ns-resize';break;
   }
  };
  widget[key('reset','Os')]=()=>{if(widget[scale])model[key('resetPriceScale','au')](pane[state](),widget[scale])};
  const start=(e:Host)=>process(0,e),move=(e:Host)=>process(1,e),end=()=>process(2),reset=()=>process(3);
  widget[mouse]=chartInput(layers.overlay.canvasElement,{
   [key('mouseDownEvent','Fp')]:start,[key('touchStartEvent','Op')]:start,
   [key('pressedMouseMoveEvent','Dp')]:move,[key('touchMoveEvent','Tp')]:move,
   [key('mouseDownOutsideEvent','Wp')]:end,[key('mouseUpEvent','Ep')]:end,[key('touchEndEvent','Vp')]:end,
   [key('mouseDoubleClickEvent','fp')]:reset,[key('doubleTapEvent','_p')]:reset,
   [key('mouseEnterEvent','bp')]:()=>process(4),[key('mouseLeaveEvent','Zp')]:()=>{cell.style.cursor='default'},
  },{[key('treatVertTouchDragAsPageScroll','Pp')]:()=>!settings.handleScroll.vertTouchDrag,
     [key('treatHorzTouchDragAsPageScroll','kp')]:()=>true},kernel,dev);
  function unbind(){
   widget[scale]?.[marks]()[key('unsubscribeAll','u')](widget);
   widget[scale]=null;dragging=false;
  }
  widget[bind]=(axis:Host)=>{
   if(axis===widget[scale])return;
   unbind();
   widget[scale]=axis;
   axis[marks]()[key('subscribe','i')](changed,widget);
  };
  widget[destroy]=()=>{unbind();widget[mouse][destroy]();layers.dispose();cell.remove()};
  return widget;
 }
 return (pane:Host)=>{
  pane[refresh]=()=>{
   const owner=pane[slot('state','Jm')];
   if(!owner)return;
   const populated=model[key('serieses','Jn')]().length>0;
   for(const [side,name,cell,read] of sides){
    const axis=owner[read](),action=kernel.axis_widget(axis[options]().visible,!!pane[name],populated);
    if(action&1){pane[name][destroy]();pane[name]=null}
    if(action&2){pane[name]=create(pane,side);pane[cell].append(pane[name][element]())}
    if(action&4)pane[name][bind](axis);
   }
  };
  pane[key('updatePriceAxisWidgets','hw')]=()=>{for(const [,name] of sides)pane[name]?.[update]()};
  pane[refresh]();
 };
}
