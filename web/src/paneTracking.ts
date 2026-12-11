import type {plotGeometry} from './plotGeometry';

type Widget = Record<string,any>;
const development = {
 longTap:'_internal_longTapEvent',start:'_internal_touchStartEvent',move:'_internal_touchMoveEvent',end:'_internal_touchEndEvent',
 long:'_private__longTap',anchor:'_private__startTrackPoint',original:'_private__initCrosshairPosition',exit:'_private__exitTrackingModeOnNextTry',
 down:'_private__mouseTouchDownEvent',scroll:'_private__pressedMouseTouchMoveEvent',endScroll:'_private__endScroll',
 model:'_private__model',pane:'_private__state',chart:'_private__chart',options:'_internal_options',size:'_private__size',
 cross:'_internal_crosshairSource',visible:'_internal_visible',x:'_internal_appliedX',y:'_internal_appliedY',
 set:'_private__setCrosshairPosition',save:'_internal_setAndSaveCurrentPosition',clear:'_private__clearCrosshairPosition',
 prevent:'_private__preventScroll',touch:'_internal_isTouch',
};
const production:typeof development = {
 longTap:'Xp',start:'Op',move:'Tp',end:'Vp',long:'Ym',anchor:'Km',original:'Zm',exit:'Gm',down:'ow',scroll:'cw',endScroll:'dw',
 model:'sn',pane:'Jm',chart:'Gv',options:'N',size:'nm',cross:'Vd',visible:'It',x:'ni',y:'si',set:'lw',save:'Kd',
 clear:'pw',prevent:'Iw',touch:'Jp',
};

export function bindPaneTracking(widget:Widget,kernel:ReturnType<typeof plotGeometry>,dev:boolean) {
 const f=dev?development:production;
 const tracking=()=>widget[f.anchor]!==null;
 const action=(type:number,visible=false,onEnd=false)=>kernel.pane_touch_action(type,widget[f.pane]!==null,
  tracking(),visible,widget[f.exit],onEnd);
 const pointer=(e:Widget)=>({x:e.localX,y:e.localY});
 const applied=(cross:Widget)=>({x:cross[f.x](),y:cross[f.y]()});
 widget[f.set]=(x:number,y:number,event:Widget)=>{
  const size=widget[f.size],pane=widget[f.pane];
  if(pane===null)throw new Error('Value is null');
  widget[f.model]()[f.save](kernel.pane_crosshair_coordinate(x,size.width),kernel.pane_crosshair_coordinate(y,size.height),event,pane);
 };
 widget[f.prevent]=(event:Widget)=>Boolean(kernel.pane_prevent_scroll(event[f.touch],widget[f.long],tracking()));
 widget[f.longTap]=(event:Widget)=>{
  widget[f.long]=true;
  if(action(0)!==1)return;
  widget[f.anchor]=pointer(event);
  widget[f.exit]=false;
  widget[f.set](event.localX,event.localY,event);
  widget[f.original]=applied(widget[f.model]()[f.cross]());
 };
 widget[f.start]=(event:Widget)=>{
  widget[f.long]=false;
  widget[f.exit]=tracking();
  widget[f.down]();
  const cross=widget[f.model]()[f.cross]();
  if(action(1,tracking()&&cross[f.visible]())===2){
   widget[f.original]=applied(cross);
   widget[f.anchor]=pointer(event);
  }
 };
 widget[f.move]=(event:Widget)=>{
  switch(action(2)){
   case 3: widget[f.scroll](event); break;
   case 4:{
    widget[f.exit]=false;
    const initial=widget[f.original],anchor=widget[f.anchor];
    widget[f.set](kernel.pane_track_coordinate(initial.x,anchor.x,event.localX),
      kernel.pane_track_coordinate(initial.y,anchor.y,event.localY),event);
   }
  }
 };
 widget[f.end]=(event:Widget)=>{
  const onEnd=widget[f.chart][f.options]().trackingMode.exitMode===0;
  if(action(3,false,onEnd)===5){
   widget[f.exit]=true;
   widget[f.anchor]=null;
   widget[f.clear]();
  }
  widget[f.endScroll](event);
 };
}
