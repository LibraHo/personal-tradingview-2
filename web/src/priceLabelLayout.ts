import {installPriceAxisPainter} from './priceAxisPainter';
import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Host = Record<string,any>;
type AxisView = Record<string,(options?:unknown,secondLine?:boolean)=>number>;
type Fix = (views:AxisView[],options:unknown,center:number)=>void;
const development={
 widget:'_private__chartWidget',paint:'_internal_paint',panes:'_internal_paneWidgets',
 left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',fix:'_private__fixLabelOverlap',
 size:'_private__size',coordinate:'_internal_coordinate',render:'_internal_getRenderCoordinate',
 height:'_internal_height',set:'_internal_setRenderCoordinate',
 adjust:'_private__adjustSizeImpl',align:'_private__alignLabels',back:'_private__backLabels',width:'_internal_optimalWidth',
 pane:'_private__pane',scale:'_private__priceScale',state:'_internal_state',ordered:'_internal_orderedSources',
 overlay:'_internal_isOverlay',defaultScale:'_internal_defaultVisiblePriceScale',sources:'_internal_dataSources',
 views:'_internal_priceAxisViews',visible:'_internal_isVisible',fixed:'_internal_getFixedCoordinate',
 options:'_internal_options',config:'_private__options',metrics:'_internal_rendererOptions',border:'_internal_borderSize',
 tick:'_internal_tickLength',inner:'_internal_paddingInner',outer:'_internal_paddingOuter',
 binding:'_private__canvasBinding',cache:'_private__widthCache',measure:'_internal_measureText',font:'_private__baseFont',
 text:'_internal_text',marks:'_internal_marks',label:'_internal_label',first:'_internal_firstValue',
 toPrice:'_internal_coordinateToPrice',format:'_internal_formatPrice',
};
const production:typeof development={
 widget:'hv',paint:'Rm',panes:'lv',left:'yw',right:'Pw',fix:'Om',size:'nm',
 coordinate:'Ei',render:'Hi',height:'$t',set:'Ui',
 adjust:'LM',align:'Dm',back:'Pm',width:'Cm',pane:'yt',scale:'Ki',state:'yv',ordered:'Dt',overlay:'Gs',
 defaultScale:'Zs',sources:'kl',views:'qn',visible:'$i',fixed:'Wi',options:'N',config:'yn',metrics:'xm',
 border:'S',tick:'C',inner:'V',outer:'B',binding:'wm',cache:'rm',measure:'Ii',font:'ym',text:'ri',marks:'zl',
 label:'eo',first:'Lt',toPrice:'Tn',format:'Ji',
};

export function installPriceLabelLayout(chart:IChartApi,kernel:ReturnType<typeof plotGeometry>,dev:boolean) {
 const f=dev?development:production;
 const host=(chart as unknown as Host)[f.widget] as Host;
 const paint=host[f.paint] as (mask:unknown)=>void;
 const attached=new WeakSet<Host>();
 if(typeof paint!=='function')throw Error('Unsupported chart paint host');
 function attach(axis:Host|null){
  if(!axis||attached.has(axis))return;
  if(typeof axis[f.fix]!=='function')throw Error('Unsupported price label host');
  const align:Fix=(views,options,center)=>{
   const size=axis[f.size] as {height:number}|null;
   if(!size||!views.length)return;
   // Finish all callbacks before borrowing shared WASM memory.
   const metrics=views.flatMap(v=>[v[f.coordinate](),v[f.height](options,false),v[f.height](options,true),v[f.render]()]);
   const ptr=kernel.axis_labels(views.length);
   new Float64Array(kernel.memory.buffer,ptr,metrics.length).set(metrics);
   kernel.align_price_labels(center,size.height);
   const output=new Float64Array(kernel.memory.buffer,ptr,views.length*4).slice();
   views.forEach((v,i)=>{
    const y=output[i*4+3];
    if(y!==v[f.render]())v[f.set](y);
   });
  };
  installPriceAxisPainter(axis,kernel,dev);
  axis[f.fix]=align;
  const state=()=>axis[f.pane][f.state]();
  axis[f.back]=()=>{
   const scale=axis[f.scale]??undefined;
   return state()[f.ordered]().flatMap((source:Host)=>source[f.views](state(),scale));
  };
  axis[f.align]=()=>{
   const size=axis[f.size],scale=axis[f.scale];
   if(!size||!scale)return;
   const sources:Host[]=scale[f.ordered]().slice(),pane=state(),options=axis[f.metrics]();
   if(scale===pane[f.defaultScale]()){
    for(const source of pane[f.ordered]())if(pane[f.overlay](source))sources.push(source);
   }
   const first=scale[f.sources]()[0],views:AxisView[]=[];
   let center=size.height/2;
   for(const source of sources){
    const labels:Host[]=source[f.views](pane,scale);
    let anchor:Host|undefined;
    labels.forEach((view,i)=>{
     const visible=view[f.visible]();
     const action=kernel.axis_label_action(visible,visible&&view[f.fixed]()!==null,i===0,source===first);
     if(action&1){view[f.set](null);views.push(view)}
     if(action&2)anchor=view;
    });
    if(anchor)center=anchor[f.coordinate]();
   }
   if(scale[f.options]().alignLabels)align(views,options,center);
  };
  axis[f.width]=()=>{
   const scale=axis[f.scale];
   if(!scale)return 0;
   const metrics=axis[f.metrics](),options=axis[f.config];
   const ctx:CanvasRenderingContext2D=axis[f.binding].canvasElement.getContext('2d',{colorSpace:options.layout.colorSpace});
   const widths:number[]=[];
   const measure=(text:string)=>widths.push(axis[f.cache][f.measure](ctx,text));
   ctx.save();
   try{
    const marks=scale[f.marks]();
    ctx.font=axis[f.font]();
    if(marks.length){
     measure(marks[0][f.label]);
     measure(marks[marks.length-1][f.label]);
    }
    const views=axis[f.back]();
    for(let i=views.length-1;i>=0;i--)measure(views[i][f.text]());
    const first=scale[f.first](),size=axis[f.size],cross=options.crosshair;
    if(first!==null&&size&&kernel.axis_cursor_width(cross.mode,cross.horzLine.visible,cross.horzLine.labelVisible)){
     const top=scale[f.toPrice](1,first),bottom=scale[f.toPrice](size.height-2,first);
     for(const upper of [false,true])measure(scale[f.format](kernel.axis_cursor_probe(top,bottom,upper),first));
    }
   }finally{ctx.restore()}
   const ptr=kernel.axis_width_buffer(widths.length);
   new Float64Array(kernel.memory.buffer,ptr,widths.length).set(widths);
   return kernel.price_axis_width(metrics[f.border],metrics[f.tick],metrics[f.inner],metrics[f.outer]);
  };
  attached.add(axis);
 }
 function attachVisible(){
  for(const pane of host[f.panes]()){
   attach(pane[f.left]());
   attach(pane[f.right]());
  }
 }
 // A pane may gain an axis on resize, before the next paint has been scheduled.
 const adjust=host[f.adjust];
 host[f.adjust]=()=>{attachVisible();adjust.call(host)};
 host[f.paint]=(mask:unknown)=>{attachVisible();paint.call(host,mask)};
 attachVisible();
}
