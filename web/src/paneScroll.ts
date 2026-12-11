import {paneHover} from './paneHover';
import {bindPaneTracking} from './paneTracking';
import type {plotGeometry} from './plotGeometry';

type Kernel = ReturnType<typeof plotGeometry>;
type Widget = Record<string, any>;
const development = {
 move:'_private__pressedMouseTouchMoveEvent',end:'_private__endScroll',model:'_private__model',
 chart:'_private__chart',options:'_internal_options',pane:'_private__state',scale:'_internal_timeScale',
 price:'_internal_defaultPriceScale',empty:'_internal_isEmpty',spacing:'_internal_barSpacing',offset:'_internal_rightOffset',
 prevent:'_private__preventScroll',touch:'_internal_isTouch',startPrice:'_internal_startScrollPrice',
 startTime:'_internal_startScrollTime',movePrice:'_internal_scrollPriceTo',moveTime:'_internal_scrollTimeTo',
 endPrice:'_internal_endScrollPrice',endTime:'_internal_endScrollTime',animate:'_internal_setTimeScaleAnimation',
 position:'_internal_getPosition',finished:'_internal_finished',
};
const production:typeof development = {
 move:'cw',end:'dw',model:'sn',chart:'Gv',options:'N',pane:'Jm',scale:'Et',price:'kn',empty:'Zi',
 spacing:'ml',offset:'Oc',prevent:'Iw',touch:'Jp',startPrice:'nu',startTime:'Ud',movePrice:'su',
 moveTime:'$d',endPrice:'eu',endTime:'jd',animate:'ps',position:'Gc',finished:'Kc',
};

function momentum(kernel:Kernel, spacing:number, fields:typeof development) {
 const samples = new Float64Array(10);
 let startAt=0, startPosition=0, speed=0, duration=0;
 const coefficient=.997, log=Math.log(coefficient);
 function exchange(){
  const ptr=kernel.kinetic_samples();
  const buffer=new Float64Array(kernel.memory.buffer,ptr,samples.length);
  buffer.set(samples);
  return buffer;
 }
 const animation={
  [fields.position]:(time:number)=>kernel.kinetic_position(startPosition,speed,Math.pow(coefficient,time-startAt),log),
  [fields.finished]:(time:number)=>Boolean(kernel.kinetic_finished(time,startAt,duration)),
 };
 return {
  add(position:number,time:number){
   const buffer=exchange();
   kernel.kinetic_add(spacing,position,time);
   samples.set(buffer);
  },
  release(position:number,time:number){
   const buffer=exchange();
   if(!kernel.kinetic_release(spacing,time))return null;
   startAt=time;startPosition=position;speed=buffer[9];
   duration=Math.log(log/-Math.abs(speed))/log;
   return animation[fields.finished](time)?null:animation;
  },
 };
}

export function paneScrollBinder(kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 const bound=new WeakSet<Widget>();
 const hover=paneHover(kernel,dev);
 let modelBound=false;
 return (widget:Widget)=>{
  if(bound.has(widget))return;
  bound.add(widget);
  if(!modelBound){hover.bindModel(widget[f.model]());modelBound=true}
  hover.bindWidget(widget);
  bindPaneTracking(widget,kernel,dev);
  let stage=0, x=0, y=0, at=0;
  let motion:ReturnType<typeof momentum>|null=null;
  widget[f.move]=(event:Widget)=>{
   const pane=widget[f.pane];
   if(pane===null)return;
   const model=widget[f.model](), scale=model[f.scale]();
   if(scale[f.empty]())return;
   const {handleScroll,kineticScroll}=widget[f.chart][f.options]();
   const touch=event[f.touch];
   if(!kernel.pane_scroll_enabled(touch,handleScroll.pressedMouseMove,handleScroll.horzTouchDrag,handleScroll.vertTouchDrag))return;
   const price=pane[f.price](), time=performance.now();
   const action=kernel.pane_scroll_move(stage,stage===0&&widget[f.prevent](event),x,y,event.clientX,event.clientY,
    touch?kineticScroll.touch:kineticScroll.mouse);
   if(action===0)return;
   if(action===1){stage=1;x=event.clientX;y=event.clientY;at=time;return;}
   if(action===2||action===3){
    motion=action===3?momentum(kernel,scale[f.spacing](),f):null;
    motion?.add(scale[f.offset](),at);
    if(!price[f.empty]())model[f.startPrice](pane,price,event.localY);
    model[f.startTime](event.localX);
    stage=2;
   }
   if(!price[f.empty]())model[f.movePrice](pane,price,event.localY);
   model[f.moveTime](event.localX);
   motion?.add(scale[f.offset](),time);
  };
  widget[f.end]=()=>{
   if(stage!==2)return;
   const model=widget[f.model](),pane=widget[f.pane];
   model[f.endPrice](pane,pane[f.price]());
   stage=0;
   model[f.endTime]();
   if(motion){
    const time=performance.now(), animation=motion.release(model[f.scale]()[f.offset](),time);
    if(animation)model[f.animate](animation);
   }
  };
 };
}
