import {bindTextMeasurements,createTextCache} from './textMeasurements';
import {installHorizontalPriceLines,type PriceLineKernel} from './horizontalPriceLine';
import type {CanvasRenderingTarget2D as Target} from 'fancy-canvas';
import type {plotGeometry} from './plotGeometry';
import {priceBadgePainter} from './priceBadgePainter';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry> & PriceLineKernel;
type Label={
 text:string;coordinate:number;fixed?:number;color:string;background:string;
 visible:boolean;tick:boolean;caption?:string;padding?:number;
};
const development={
 text:'_internal_text',coordinate:'_internal_coordinate',fixed:'_internal_fixedCoordinate',rendered:'_internal_renderCoordinate',
 color:'_internal_color',background:'_internal_background',visible:'_internal_visible',tick:'_internal_tickVisible',
 paddingTop:'_internal_additionalPaddingTop',paddingBottom:'_internal_additionalPaddingBottom',separator:'_internal_separatorVisible',
 move:'_internal_moveTextToInvisibleTick',edge:'_internal_borderVisible',data:'_private__data',common:'_private__commonData',
 renderer:'_internal_renderer',draw:'_internal_draw',update:'_internal_update',font:'_internal_fontSize',
 top:'_internal_paddingTop',bottom:'_internal_paddingBottom',height:'_internal_height',width:'_internal_width',
 getFixed:'_internal_getFixedCoordinate',getRender:'_internal_getRenderCoordinate',setRender:'_internal_setRenderCoordinate',
 axisVisible:'_internal_isAxisLabelVisible',shown:'_internal_isVisible',options:'_internal_options',
 model:'_internal_model',scale:'_internal_priceScale',time:'_internal_timeScale',id:'_internal_id',
 priceViews:'_internal_priceAxisViews',timeViews:'_internal_timeAxisViews',labels:'_private__priceAxisViews',
 primitives:'_private__primitives',levels:'_private__customPriceLines',
 levelView:'_internal_priceAxisView',panePrice:'_private__panePriceAxisView',labelPane:'_internal_labelPaneView',
 y:'_internal_yCoord',first:'_internal_firstValue',value:'_internal_value',format:'_internal_formatPrice',
 last:'_internal_lastValueData',empty:'_internal_noData',absolute:'_internal_formattedPriceAbsolute',
 relative:'_internal_formattedPricePercentage',percentage:'_internal_isPercentage',
 parser:'_internal_colorParser',contrast:'_internal_generateContrastColors',ink:'_internal_foreground',
 pane:'_internal_paneForSource',overlay:'_internal_isOverlay',preferred:'_internal_defaultVisiblePriceScale',
 position:'_internal_priceScalePosition',metrics:'_internal_priceAxisRendererOptions',
 cache:'_private__textWidthCache',reset:'_internal_reset',
};
const production:typeof development={
 text:'ri',coordinate:'Ei',fixed:'Vi',rendered:'Bi',color:'R',background:'Z',visible:'It',tick:'pi',
 paddingTop:'Ti',paddingBottom:'Ri',separator:'ki',move:'Pi',edge:'gi',data:'qt',common:'ei',renderer:'Tt',draw:'st',
 update:'Pt',font:'P',top:'A',bottom:'I',height:'$t',width:'nn',getFixed:'Wi',getRender:'Hi',setRender:'Ui',
 axisVisible:'ji',shown:'$i',options:'N',model:'Qt',scale:'Ft',time:'Et',id:'pl',priceViews:'qn',timeViews:'dn',
 labels:'mn',primitives:'fa',levels:'oa',levelView:'gr',panePrice:'pr',labelPane:'Mr',
 y:'ur',first:'Lt',value:'Wt',format:'Ji',last:'Ae',empty:'Le',absolute:'qe',relative:'Ye',percentage:'je',
 parser:'Xi',contrast:'G',ink:'X',pane:'Ks',overlay:'Gs',preferred:'Zs',position:'Xs',metrics:'Js',cache:'$s',reset:'Os',
};

// The same user view may be reused for many frames. Cache handles, but read its
// content again on each layout or paint, including changes to fixed coordinates.
function read(view:Host):Label {
 return {text:view.text(),coordinate:view.coordinate(),fixed:view.fixedCoordinate?.(),
  color:view.textColor(),background:view.backColor(),visible:view.visible?.()??true,tick:view.tickVisible?.()??true};
}
export function seriesAxis(source:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production,model=source[f.model](),badge=priceBadgePainter(kernel,dev);
 const scale=()=>source[f.scale]();
 const contrast=(color:string)=>model[f.parser]()[f.contrast](color);
 function time(view:Host){
  const renderer:Host={};
  return {[f.renderer](){
   const width=model[f.time]()[f.width](),label=read(view);
   renderer[f.data]={[f.width]:width,[f.text]:label.text,[f.coordinate]:label.coordinate,
    [f.fixed]:label.fixed,[f.color]:label.color,[f.background]:label.background,
    [f.visible]:label.visible,[f.tick]:label.tick};
   return renderer;
  }};
 }
 function lastValue():Label|null{
  if(!source[f.visible]())return null;
  const opts=source[f.options](),last=source[f.last](false);
  if(last[f.empty])return null;
  const dual=opts.seriesLastValueMode===0;
  const mode=kernel.series_value_labels(opts.lastValueVisible,dual,dual&&scale()[f.percentage]());
  const values=['',last[f.text],last[f.absolute],last[f.relative]];
  const text=values[mode&15],caption=[opts.title,values[mode>>4]].join(' ').trim();
  const colors=contrast(opts.priceLineColor||last[f.color]);
  return {text,caption,visible:text.length>0,coordinate:last[f.coordinate],tick:true,
   background:colors[f.background],color:colors[f.ink]};
 }
 function priceLine(line:Host):Label|null{
  const opts=line[f.options]();
  if(!opts.axisLabelVisible||!source[f.visible]())return null;
  const y=line[f.y]();
  if(y===null)return null;
  const first=source[f.first]();
  const text=first===null?'':scale()[f.format](opts.price,first[f.value]);
  const colors=contrast(opts.axisLabelColor||opts.color);
  return {text,caption:opts.title,visible:true,coordinate:y,tick:true,background:colors[f.background],
   color:opts.axisLabelTextColor||colors[f.ink]};
 }
 let font=-1;
 function priceView(resolve:()=>Label|null,paneView?:Host){
  let current:Label|null=null,rendered:number|undefined;
  // Keep the last measured width through an empty frame. Rendering and
  // hit testing still use the live label, so no stale price is displayed.
  let measuredText='';
  function refresh(){
   current=resolve();
   if(current&&(!paneView||current.visible))measuredText=current.text;
   return current;
  }
  function render(caption:boolean,axis:Host):Host{
   const label=refresh(),padding=label?.padding??0;
   const text=caption?label?.caption:label?.text;
   const visible=caption?!!text:!!label?.visible;
   const tick=!!label?.tick&&!caption&&axis[f.options]().ticksVisible;
   const data={[f.visible]:visible,[f.text]:text,[f.color]:label?.color,[f.tick]:tick,
    [f.separator]:caption,[f.move]:caption,[f.edge]:caption};
   const common={[f.fixed]:label?.fixed,[f.rendered]:rendered,[f.coordinate]:label?.coordinate,
    [f.background]:label?.background,[f.paddingTop]:padding,[f.paddingBottom]:padding};
   const renderer={[f.data]:data,[f.common]:common};
   return {...renderer,[f.draw]:(target:Target,options:Host,cache:Host,align:'left'|'right')=>
    badge(renderer,target,options,cache,align)};
  }
  if(paneView){
   const cache=paneView[f.cache];
   paneView[f.renderer]=()=>{
    const pane=model[f.pane](source);
    if(!pane)return null;
    const axis=pane[f.overlay](source)?pane[f.preferred]():scale();
    if(!axis)return null;
    const position=pane[f.position](axis);
    if(position==='overlay')return null;
    const options=model[f.metrics]();
    if(font!==options[f.font]){font=options[f.font];cache[f.reset]()}
    const renderer=render(true,axis);
    return {[f.draw]:(target:Target)=>renderer[f.draw](target,options,cache,position)};
   };
  }
  return {
   [f.update](){current=null},
   [f.text](){refresh();return measuredText},
   [f.coordinate]:()=>refresh()?.coordinate??0,
   [f.getFixed]:()=>current?.fixed??null,
   [f.getRender]:()=>current?.fixed??rendered??refresh()?.coordinate??0,
   [f.setRender]:(value:number|null)=>{rendered=value??undefined},
   [f.height]:(options:Host)=>kernel.series_label_height(options[f.font],options[f.top],options[f.bottom],!!current?.visible),
   [f.shown](){const v=refresh();return !!(v?.visible||v?.caption)},
   [f.axisVisible]:()=>!!refresh()?.visible,
   [f.renderer]:(axis:Host)=>render(false,axis),
  };
 }
 function price(view:Host){
  const owner=scale();
  return priceView(()=>({...read(view),padding:kernel.series_label_padding(owner[f.font]())}));
 }
 // Share the series text cache across its horizontal levels. The source
 // owns its lifetime, so removing a line cannot invalidate other labels.
 const panePrice=source[f.panePrice]??={[f.cache]:createTextCache(dev)};
 const cache=panePrice[f.cache];
 bindTextMeasurements(source,cache,kernel,dev);
 const latest=priceView(lastValue,source[f.panePrice]);
 source[f.labels]=[latest];
 installHorizontalPriceLines(source,kernel,dev,line=>{
  const paneLabel:Host={[f.cache]:cache};
  const label=priceView(()=>priceLine(line),paneLabel);
  line[f.labelPane]=()=>paneLabel;
  line[f.levelView]=()=>label;
 });
 source[f.priceViews]=(_pane:Host,axis:Host)=>{
  const owner=scale(),id=owner[f.id]();
  if(owner!==axis&&(id==='left'||id==='right'))return [];
  return [latest,...source[f.levels].map((line:Host)=>line[f.levelView]()),
   ...source[f.primitives].flatMap((overlay:Host)=>overlay[f.priceViews]())];
 };
 source[f.timeViews]=()=>source[f.primitives].flatMap((overlay:Host)=>overlay[f.timeViews]());
 return {price,time};
}
