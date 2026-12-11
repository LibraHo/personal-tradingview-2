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
 setState:'_internal_setState', setSize:'_internal_setSize', setAxis:'_internal_setPriceAxisSize',
 setHeight:'_internal_setPaneHeight', timeSizes:'_internal_setSizes', setWidth:'_internal_setWidth',
 savedLeft:'_private__leftPriceAxisWidth', savedRight:'_private__rightPriceAxisWidth',
 request:'_internal_changePanesHeight', paneHeight:'_internal_height', setStretch:'_internal_setStretchFactor', update:'_internal_fullUpdate',
};
const production:typeof development = {
 widget:'hv',model:'sn',adjust:'LM',panes:'Gn',widgets:'nM',separators:'sM',leftVisible:'IM',rightVisible:'VM',
 left:'yw',right:'Pw',optimalWidth:'Cm',stretch:'F_',options:'yn',width:'k_',height:'oo',time:'vM',optimalHeight:'Kw',
 state:'yv',setState:'ew',setSize:'km',setAxis:'gw',setHeight:'Ed',timeSizes:'Yw',setWidth:'H_',savedLeft:'rM',savedRight:'hM',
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
 host[f.adjust]=()=>{
  const widgets:Host[]=host[f.widgets], panes:Host[]=model[f.panes](), options=host[f.options];
  widgets.forEach(bindScroll);
  const left=host[f.leftVisible](), right=host[f.rightVisible](), time=host[f.time];
  let leftWidth=0,rightWidth=0,totalStretch=0;
  for(const w of widgets){
   if(left)leftWidth=Math.max(leftWidth,w[f.left]()[f.optimalWidth](),options.leftPriceScale.minimumWidth);
   if(right)rightWidth=Math.max(rightWidth,w[f.right]()[f.optimalWidth](),options.rightPriceScale.minimumWidth);
   totalStretch+=w[f.stretch]();
  }
  const visible=options.timeScale.visible;
  const timeHeight=visible?Math.max(time[f.optimalHeight](),options.timeScale.minimumHeight):0;
  const length=4+widgets.length;
  const ptr=kernel.pane_layout_buffer(length);
  const buffer=new Float64Array(kernel.memory.buffer,ptr,length);
  buffer.set([leftWidth,rightWidth,timeHeight,0]);
  panes.forEach((pane,i)=>{buffer[4+i]=pane[f.stretch]()});
  kernel.pane_layout(host[f.width],host[f.height],host[f.separators].length,totalStretch,window.devicePixelRatio||1);
  // DOM or axis callbacks may synchronously invalidate a different chart.
  const layout=buffer.slice(), width=layout[3];
  widgets.forEach((w,i)=>{
   const height=layout[4+i];
   w[f.setState](panes[i]);
   w[f.setSize]({width,height});
   if(left)w[f.setAxis](layout[0],'left');
   if(right)w[f.setAxis](layout[1],'right');
   if(w[f.state]())model[f.setHeight](w[f.state](),height);
  });
  time[f.timeSizes]({width:visible?width:0,height:layout[2]},visible?layout[0]:0,visible?layout[1]:0);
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
