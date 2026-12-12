import {paneSurface} from './paneSurface';
import {priceWidgets} from './priceWidget';
import {chartPainter} from './chartPainter';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;
const development={
  sync:'_private__syncGuiWithModel',table:'_private__tableElement',panes:'_internal_panes',
  widgets:'_private__paneWidgets',separators:'_private__paneSeparators',time:'_private__timeAxisWidget',
  options:'_private__options',element:'_internal_getElement',size:'_internal_getSize',bitmap:'_internal_getBitmapSize',
  draw:'_internal_drawBitmap',update:'_internal_update',destroy:'_internal_destroy',mouse:'_private__mouseEventHandler',
  click:'_internal_clicked',doubleClick:'_internal_dblClicked',subscribe:'_internal_subscribe',unsubscribe:'_internal_unsubscribeAll',
  onClick:'_private__onPaneWidgetClicked',onDouble:'_private__onPaneWidgetDblClicked',axes:'_internal_updatePriceAxisWidgetsStates',
  state:'_internal_state',setState:'_internal_setState',adjust:'_private__adjustSizeImpl',stretch:'_internal_stretchFactor',
  setStretch:'_internal_setStretchFactor',invalidate:'_internal_fullUpdate',enter:'_internal_mouseEnterEvent',
  leave:'_internal_mouseLeaveEvent',press:'_internal_mouseDownEvent',touch:'_internal_touchStartEvent',
  move:'_internal_pressedMouseMoveEvent',swipe:'_internal_touchMoveEvent',up:'_internal_mouseUpEvent',end:'_internal_touchEndEvent',
  vertical:'_internal_treatVertTouchDragAsPageScroll',horizontal:'_internal_treatHorzTouchDragAsPageScroll',
};
const production:typeof development={
  sync:'MM',table:'uM',panes:'Gn',widgets:'nM',separators:'sM',time:'vM',options:'yn',element:'fv',size:'pv',bitmap:'vv',
  draw:'mv',update:'Pt',destroy:'m',mouse:'sv',click:'mw',doubleClick:'ww',subscribe:'i',unsubscribe:'u',
  onClick:'WM',onDouble:'HM',axes:'sw',state:'yv',setState:'ew',adjust:'LM',stretch:'F_',setStretch:'W_',invalidate:'ka',
  enter:'bp',leave:'Zp',press:'Fp',touch:'Op',move:'Dp',swipe:'Tp',up:'Ep',end:'Vp',vertical:'Pp',horizontal:'kp',
};

function separator(kernel:Kernel, f:typeof development, host:Host, model:Host, upper:Host, lower:Host):Host {
  const id=kernel.pane_separator_create(),row=document.createElement('tr'),cell=document.createElement('td');
  row.style.height='1px';cell.colSpan=3;
  Object.assign(cell.style,{position:'relative',padding:'0',margin:'0'});
  row.append(cell);
  let input:Host|undefined,handle:HTMLDivElement|undefined,backdrop:HTMLDivElement|undefined;
  const options=()=>host[f.options].layout.panes;
  function update(){
    const config=options();
    cell.style.background=config.separatorColor;
    const change=kernel.pane_separator_enable(id,config.enableResize);
    if(change<0){
      backdrop?.remove();handle?.remove();backdrop=undefined;handle=undefined;
      input?.[f.destroy]();input=undefined;
    }else if(change>0){
      backdrop=document.createElement('div');
      Object.assign(backdrop.style,{position:'fixed',display:'none',zIndex:'49',top:'0',left:'0',width:'100%',height:'100%',cursor:'row-resize'});
      handle=document.createElement('div');
      Object.assign(handle.style,{position:'absolute',zIndex:'50',top:'-4px',height:'9px',width:'100%',cursor:'row-resize'});
      cell.append(backdrop,handle);
      const press=({pageY}:{pageY:number})=>{
        if(kernel.pane_separator_begin(id,upper[f.state]()[f.stretch](),lower[f.state]()[f.stretch](),
            upper[f.size]().height+lower[f.size]().height,pageY))backdrop!.style.display='block';
      };
      const move=({pageY}:{pageY:number})=>{
        if(!kernel.pane_separator_dragging(id))return;
        const a=kernel.pane_separator_weight(id,pageY,false),b=kernel.pane_separator_weight(id,pageY,true);
        upper[f.state]()[f.setStretch](a);lower[f.state]()[f.setStretch](b);model[f.invalidate]();
      };
      const release=()=>{if(kernel.pane_separator_end(id))backdrop!.style.display='none'};
      const MouseInput=upper[f.mouse].constructor;
      input=new MouseInput(handle,{
        [f.enter]:()=>{if(handle)handle.style.backgroundColor=options().separatorHoverColor},
        [f.leave]:()=>{if(handle&&!kernel.pane_separator_dragging(id))handle.style.backgroundColor=''},
        [f.press]:press,[f.touch]:press,[f.move]:move,[f.swipe]:move,[f.up]:release,[f.end]:release,
      },{[f.vertical]:()=>false,[f.horizontal]:()=>true});
    }
  }
  const bitmap=()=>({width:upper[f.bitmap]().width,height:window.devicePixelRatio});
  update();
  return {
    [f.element]:()=>row,[f.size]:()=>({width:upper[f.size]().width,height:1}),[f.bitmap]:bitmap,
    [f.update]:update,[f.destroy]:()=>{input?.[f.destroy]();kernel.pane_separator_destroy(id)},
    [f.draw]:(ctx:CanvasRenderingContext2D,x:number,y:number)=>{
      const {width,height}=bitmap();ctx.fillStyle=options().separatorColor;ctx.fillRect(x,y,width,height);
    },
  };
}

// All pane canvases use the same factory. Only the low-level mouse and touch
// adapter is shared with the detached initializer.
export function installPaneWidgets(host:Host,model:Host,kernel:Kernel,dev:boolean){
  const f=dev?development:production;
  const widgets:Host[]=host[f.widgets],separators:Host[]=host[f.separators];
  const Input=widgets[0][f.mouse].constructor;
  const Credit=widgets[0][dev?'_private__attributionLogoWidget':'Wm']?.constructor;
  let credited:Host|undefined,credit:Host|undefined;
  function updateCredit(){
    const last=widgets.at(-1);
    if(!Credit)return;
    if(credited!==last){
      credit?.[dev?'_internal_removeElement':'Xv']();
      credited=last;
      credit=last?new Credit(last[dev?'_private__paneCell':'tw'],host):undefined;
    }
    credit?.[f.update]();
  }
  const surface=paneSurface(host,model,Input,kernel,dev);
  const painter=chartPainter(host,model,kernel,dev);
  const bindAxes=priceWidgets(model,kernel,dev);
  function create(pane:Host){
    const widget=surface(pane);
    bindAxes(widget);
    painter.pane(widget);
    widget[f.click]()[f.subscribe](host[f.onClick].bind(host,widget),host);
    widget[f.doubleClick]()[f.subscribe](host[f.onDouble].bind(host,widget),host);
    return widget;
  }
  widgets.forEach((old,index)=>{
    const pane=old[f.state](),widget=create(pane);
    old[f.element]().replaceWith(widget[f.element]());
    pane[dev?'_internal_onDestroyed':'mu']()[f.unsubscribe](old);
    old[dev?'_private__state':'Jm']=null;
    old[f.destroy]();
    widgets[index]=widget;
  });
  updateCredit();
  painter.time(host[f.time]);
  host[f.sync]=()=>{
    const panes:Host[]=model[f.panes](),table:HTMLElement=host[f.table],time=host[f.time];
    const start=kernel.pane_widget_plan(widgets.length,panes.length);
    // Constructors and delegates may synchronously redraw a different chart.
    const plan=new Uint32Array(kernel.memory.buffer,start,2*kernel.pane_widget_plan_size()).slice();
    for(let cursor=0;cursor<plan.length;cursor+=2){
      const i=plan[cursor+1];
      switch(plan[cursor]){
        case 0:{
          const removed=widgets.pop()!;
          table.removeChild(removed[f.element]());
          removed[f.click]()[f.unsubscribe](host);removed[f.doubleClick]()[f.unsubscribe](host);
          removed[f.destroy]();break;
        }
        case 1:{
          const removed=separators.pop()!;
          table.removeChild(removed[f.element]());removed[f.destroy]();break;
        }
        case 2:{
          widgets.push(create(panes[i]));break;
        }
        case 3:{
          const divider=separator(kernel,f,host,model,widgets[i],widgets[i+1]);
          separators.push(divider);table.insertBefore(divider[f.element](),time[f.element]());break;
        }
        case 4:table.insertBefore(widgets[i][f.element](),time[f.element]());break;
        case 5:{
          const widget=widgets[i];
          if(widget[f.state]()===panes[i])widget[f.axes]();
          else widget[f.setState](panes[i]);
        }
      }
    }
    updateCredit();
    time[f.element]().style.display=host[f.options].timeScale.visible?'':'none';
    host[f.adjust]();
  };
}
