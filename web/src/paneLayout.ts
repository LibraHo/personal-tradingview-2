import {installPaneModel} from './paneModel';
import {installFrameUpdates} from './frameUpdates';
import {installChartCapture} from './chartCapture';
import {installPaneWidgets} from './paneWidgets';
import {paneScrollBinder} from './paneScroll';
import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

const development = {
 widget:'_private__chartWidget', model:'_private__model', adjust:'_private__adjustSizeImpl',
 panes:'_internal_panes', widgets:'_private__paneWidgets', separators:'_private__paneSeparators',
 leftVisible:'_private__isLeftAxisVisible', rightVisible:'_private__isRightAxisVisible',
 left:'_internal_leftPriceAxisWidget', right:'_internal_rightPriceAxisWidget', optimalWidth:'_internal_optimalWidth',
 stretch:'_internal_stretchFactor', options:'_private__options', width:'_private__width', height:'_private__height',
 time:'_private__timeAxisWidget', optimalHeight:'_internal_optimalHeight', state:'_internal_state',
 setState:'_internal_setState', size:'_private__size', resizing:'_private__isSettingSize',
 base:'_private__canvasBinding', overlay:'_private__topCanvasBinding', cell:'_private__cell', paneCell:'_private__paneCell',
 leftCorner:'_private__leftStub', rightCorner:'_private__rightStub', dirty:'_private__invalidated',
 changed:'_private__sizeChanged', fire:'_internal_fire',
 setHeight:'_internal_setPaneHeight', setWidth:'_internal_setWidth',
 savedLeft:'_private__leftPriceAxisWidth', savedRight:'_private__rightPriceAxisWidth',
 request:'_internal_changePanesHeight', paneHeight:'_internal_height', setStretch:'_internal_setStretchFactor', update:'_internal_fullUpdate',
};
const production:typeof development = {
 widget:'hv',model:'sn',adjust:'LM',panes:'Gn',widgets:'nM',separators:'sM',leftVisible:'IM',rightVisible:'VM',
 left:'yw',right:'Pw',optimalWidth:'Cm',stretch:'F_',options:'yn',width:'k_',height:'oo',time:'vM',optimalHeight:'Kw',
 state:'yv',setState:'ew',size:'nm',resizing:'lm',base:'wm',overlay:'Mm',cell:'uv',paneCell:'tw',
 leftCorner:'Lw',rightCorner:'zw',dirty:'xt',changed:'Nw',fire:'p',setHeight:'Ed',setWidth:'H_',savedLeft:'rM',savedRight:'hM',
 request:'Ld',paneHeight:'$t',setStretch:'W_',update:'ka',
};

// Lightweight Charts 5.2.1 exposes the DOM and its text metrics through these widgets.
type Host = Record<string,any>;
export function installPaneLayout(chart:IChartApi,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 const host=(chart as unknown as Host)[f.widget], model=host[f.model];
 if(typeof host[f.adjust]!=='function'||typeof model[f.request]!=='function')throw Error('Unsupported chart pane layout host');

 installFrameUpdates(host,model,kernel,dev);
 installPaneModel(model,kernel,dev);

 installPaneWidgets(host,model,kernel,dev);
 installChartCapture(host,kernel,dev);

 const bindScroll=paneScrollBinder(kernel,dev);
 (host[f.widgets] as Host[]).forEach(bindScroll);
 function resize(widget:Host|null,width:number,height:number,kind:'pane'|'price'|'time'|'corner'){
  if(!widget)return;
  const previous=widget[f.size];
  if(previous?.width===width&&previous.height===height)return;
  const size={width,height};
  widget[f.size]=size;
  if(kind==='corner'){
   widget[f.base].resizeCanvasElement(size);
   widget[f.dirty]=true;
  }else{
   widget[f.resizing]=true;
   try{
    widget[f.base].resizeCanvasElement(size);
    widget[f.overlay].resizeCanvasElement(size);
   }finally{widget[f.resizing]=false}
  }
  const cell=widget[kind==='pane'?f.paneCell:f.cell];
  cell.style.width=width+'px';cell.style.height=height+'px';
  if(kind==='time')widget[f.changed][f.fire](size);
 }

 host[f.adjust]=()=>{
  const widgets:Host[]=host[f.widgets], panes:Host[]=model[f.panes](), options=host[f.options];
  widgets.forEach(bindScroll);
  const left=host[f.leftVisible](), right=host[f.rightVisible](), time=host[f.time];
  const visible=options.timeScale.visible;
  // Label formatters can reenter another chart. Collect measurements before borrowing WASM memory.
  const metrics=new Float64Array(7+widgets.length*3);
  metrics.set([options.leftPriceScale.minimumWidth,options.rightPriceScale.minimumWidth,options.timeScale.minimumHeight]);
  widgets.forEach((w,i)=>{
   metrics[7+3*i]=panes[i][f.stretch]();
   if(left)metrics[8+3*i]=w[f.left]()[f.optimalWidth]();
   if(right)metrics[9+3*i]=w[f.right]()[f.optimalWidth]();
  });
  if(visible)metrics[3]=time[f.optimalHeight]();
  const mask=(left?1:0)|(right?2:0)|(visible?4:0);
  const ptr=kernel.pane_layout_buffer(metrics.length);
  const buffer=new Float64Array(kernel.memory.buffer,ptr,metrics.length);
  buffer.set(metrics);
  kernel.pane_layout(host[f.width],host[f.height],host[f.separators].length,window.devicePixelRatio||1,mask);
  const layout=buffer.slice(0,7+widgets.length), width=layout[3];
  widgets.forEach((w,i)=>{
   const height=layout[7+i];
   w[f.setState](panes[i]);
   resize(w,width,height,'pane');
   if(left)resize(w[f.left](),layout[0],height,'price');
   if(right)resize(w[f.right](),layout[1],height,'price');
   if(w[f.state]())model[f.setHeight](w[f.state](),height);
  });
  resize(time,layout[4],layout[2],'time');
  resize(time[f.leftCorner],layout[5],layout[2],'corner');
  resize(time[f.rightCorner],layout[6],layout[2],'corner');
  model[f.setWidth](width);
  host[f.savedLeft]=layout[0];host[f.savedRight]=layout[1];
 };

 model[f.request]=(target:number,height:number)=>{
  const panes:Host[]=model[f.panes](), n=panes.length;
  if(n<2)return;
  if(target<0||target>=n)throw Error('Assertion failed: Invalid pane index');
  const ptr=kernel.pane_layout_buffer(n*2);
  const buffer=new Float64Array(kernel.memory.buffer,ptr,n*2);
  panes.forEach((p,i)=>{buffer[i]=p[f.paneHeight]();buffer[n+i]=p[f.stretch]()});
  kernel.pane_request_height(target,height);
  const weights=buffer.slice(n);
  panes[target][f.setStretch](weights[target]);
  panes.forEach((p,i)=>{if(i!==target)p[f.setStretch](weights[i])});
  model[f.update]();
 };
}
