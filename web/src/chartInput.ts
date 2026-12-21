import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;
type Point=MouseEvent|Touch;
type Start={x:number;y:number;at:number};
type Gesture=Start & {target:number;cancelled:boolean};
type Finger=Gesture & {id:number;point:Touch;held:boolean;moved:boolean};
const origin=(p:Point,e:Event):Start=>({x:p.clientX,y:p.clientY,at:e.timeStamp});
const prevent=(e:Event)=>{if(e.cancelable)e.preventDefault()};

// Each canvas has a single input owner. Capture outside the canvas only for
// the duration of a mouse drag. Touch events stay on the original target.
export function chartInput(target:HTMLElement,events:Host,scroll:Host,kernel:Kernel,dev:boolean,hoverTarget:HTMLElement=target):Host{
 const key=(name:string,min:string)=>dev?'_internal_'+name:min;
 const doc=target.ownerDocument,root=doc.documentElement;
 const lifetime=new AbortController(),signal=lifetime.signal;
 let drag:AbortController|undefined;
 let mouse:Gesture|undefined,finger:Finger|undefined;
 let lastMouse:Start|undefined,lastTap:Start|undefined,lastTouch=-Infinity;
 let timer:number|undefined,pinch:{distance:number;center:Host}|undefined;
 const emit=(name:string,min:string,...args:unknown[])=>{
  if(!signal.aborted)events[key(name,min)]?.(...args);
 };
 function data(e:MouseEvent|TouchEvent,p:Point){
  const box=target.getBoundingClientRect();
  return {
   clientX:p.clientX,clientY:p.clientY,pageX:p.pageX,pageY:p.pageY,screenX:p.screenX,screenY:p.screenY,
   localX:p.clientX-box.left,localY:p.clientY-box.top,
   ctrlKey:e.ctrlKey,altKey:e.altKey,shiftKey:e.shiftKey,metaKey:e.metaKey,
   [key('isTouch','Jp')]:e!==p,[key('srcType','Qp')]:e.type,[key('target','tv')]:p.target,
   [key('view','xu')]:e.view,[key('preventDefault','iv')]:()=>{if(e.type!=='touchstart')prevent(e)},
  };
 }
 function moved(start:Gesture,p:Point,touch:boolean){
  start.target=kernel.chart_drag_target(start.target,p.clientX-start.x,p.clientY-start.y,touch,
   touch&&scroll[key('treatHorzTouchDragAsPageScroll','kp')](),touch&&scroll[key('treatVertTouchDragAsPageScroll','Pp')]());
  if(start.target)start.cancelled=true;
  return start.target===1;
 }
 function click(start:Gesture,previous:Start|undefined,e:MouseEvent|TouchEvent,p:Point){
  const touch=e!==p;
  const action=kernel.chart_click_kind(touch,start.cancelled,previous?e.timeStamp-previous.at:Infinity,
   p.clientX-(previous?.x??0),p.clientY-(previous?.y??0));
  if(action===1){
   if(touch)emit('tapEvent','Bp',data(e,p));
   else emit('mouseClickEvent','Ap',data(e,p));
   return {x:start.x,y:start.y,at:start.at};
  }
  if(action===2){
   if(touch){emit('doubleTapEvent','_p',data(e,p));prevent(e)}
   else emit('mouseDoubleClickEvent','fp',data(e,p));
  }
  return undefined;
 }
 function simulated(e:MouseEvent){
  const caps=(e as MouseEvent & {sourceCapabilities?:{firesTouchEvents:boolean}}).sourceCapabilities;
  return caps?.firesTouchEvents??(e.timeStamp-lastTouch<500);
 }
 function endMouse(e?:MouseEvent){
  const start=mouse;
  mouse=undefined;
  drag?.abort();drag=undefined;
  if(!start)return;
  if(!e){lastMouse=undefined;emit('mouseUpEvent','Ep');return}
  emit('mouseUpEvent','Ep',data(e,e));
  lastMouse=click(start,lastMouse,e,e);
 }
 // Mouse capture during dragging belongs to the document. Ordinary
 // hover belongs to the entire plot, including interactive fill markers.
 // Click, drag and touch remain canvas-only so marker clicks never start a pan.
 let inside=false;
 hoverTarget.addEventListener('mouseenter',e=>{
  inside=true;
  if(!simulated(e))emit('mouseEnterEvent','bp',data(e,e));
 },{signal});
 hoverTarget.addEventListener('mouseleave',e=>{
  const entered=inside;
  inside=false;
  if(entered&&!simulated(e))emit('mouseLeaveEvent','Zp',data(e,e));
 },{signal});
 hoverTarget.addEventListener('mousemove',e=>{
  if(inside&&!mouse&&!finger&&!simulated(e))emit('mouseMoveEvent','Sp',data(e,e));
 },{signal});
 target.addEventListener('mousedown',e=>{
  if(e.button!==0||simulated(e)||finger)return;
  endMouse();
  mouse={...origin(e,e),target:0,cancelled:false};
  drag=new AbortController();
  const options={signal:drag.signal};
  root.addEventListener('mousemove',next=>{
   if(mouse&&moved(mouse,next,false))emit('pressedMouseMoveEvent','Dp',data(next,next));
  },options);
  root.addEventListener('mouseup',next=>{if(next.button===0)endMouse(next)},options);
  doc.defaultView?.addEventListener('blur',()=>endMouse(),options);
  root.addEventListener('mousedown',next=>{if(!next.composedPath().includes(target))endMouse()},options);
  emit('mouseDownEvent','Fp',data(e,e));
 },{signal});

 function cancelHold(){window.clearTimeout(timer);timer=undefined}
 const distance=(a:Touch,b:Touch)=>kernel.chart_pinch_distance(a.clientX-b.clientX,a.clientY-b.clientY);
 function checkPinch(touches:TouchList){
  pinch=undefined;
  if(!finger||touches.length<2)return;
  cancelHold();finger.cancelled=true;
  if(touches.length!==2||finger.moved||finger.held||!events[key('pinchEvent','jp')])return;
  const a=touches[0],b=touches[1],rect=target.getBoundingClientRect();
  const span=distance(a,b);
  if(!span)return;
  pinch={distance:span,center:{
   [key('x','_t')]:(a.clientX+b.clientX)/2-rect.left,
   [key('y','ut')]:(a.clientY+b.clientY)/2-rect.top,
  }};
  emit('pinchStartEvent','$p');
 }
 target.addEventListener('touchstart',e=>{
  lastTouch=e.timeStamp;
  if(!finger&&e.changedTouches.length){
   const p=e.changedTouches[0];
   finger={...origin(p,e),point:p,id:p.identifier,target:0,cancelled:false,held:false,moved:false};
   emit('touchStartEvent','Op',data(e,p));
   if(signal.aborted)return;
   if(events[key('longTapEvent','Xp')])timer=window.setTimeout(()=>{
    if(!finger||finger.cancelled)return;
    finger.held=finger.cancelled=true;
    emit('longTapEvent','Xp',data(e,p));
   },240);
  }
  checkPinch(e.touches);
 },{signal,passive:true});
 target.addEventListener('touchmove',e=>{
  if(!finger)return;
  lastTouch=e.timeStamp;
  if(pinch&&e.touches.length===2){
   emit('pinchEvent','jp',pinch.center,distance(e.touches[0],e.touches[1])/pinch.distance);
   prevent(e);return;
  }
  if(e.touches.length!==1)return;
  const p=e.touches[0];
  if(p.identifier!==finger.id)return;
  finger.moved=true;finger.point=p;
  const dispatch=moved(finger,p,true);
  if(finger.target)cancelHold();
  if(dispatch){emit('touchMoveEvent','Tp',data(e,p));prevent(e)}
 },{signal,passive:false});
 function endTouch(e:TouchEvent){
  if(!finger)return;
  lastTouch=e.timeStamp;
  const current=finger,p=Array.from(e.changedTouches).find(t=>t.identifier===current.id);
  if(!p&&e.touches.length&&e.type!=='touchcancel'){checkPinch(e.touches);return}
  cancelHold();pinch=undefined;finger=undefined;
  current.cancelled||=e.type==='touchcancel';
  emit('touchEndEvent','Vp',data(e,p??current.point));
  lastTap=click(current,lastTap,e,p??current.point);
  if(current.held)prevent(e);
 }
 target.addEventListener('touchend',endTouch,{signal,passive:false});
 target.addEventListener('touchcancel',endTouch,{signal,passive:false});
 return {[key('destroy','m')](){
  lifetime.abort();drag?.abort();cancelHold();
  mouse=undefined;finger=undefined;pinch=undefined;
 }};
}
