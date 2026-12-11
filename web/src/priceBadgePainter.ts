import type {plotGeometry} from './plotGeometry';

type Host=Record<string,unknown>;
type Scope={context:CanvasRenderingContext2D;bitmapSize:{width:number};mediaSize:{width:number};horizontalPixelRatio:number;verticalPixelRatio:number};
type Cache=Record<string,(context:CanvasRenderingContext2D,text:string)=>number>;
const development={
 back:'_private__drawBackLabels',cursor:'_private__drawCrosshairLabel',views:'_private__backLabels',
 pane:'_private__pane',chart:'_internal_chart',model:'_internal_model',crosshair:'_internal_crosshairSource',
 state:'_internal_state',axisViews:'_internal_priceAxisViews',isVisible:'_internal_isAxisLabelVisible',
 renderer:'_internal_renderer',draw:'_internal_draw',geometry:'_private__calculateGeometry',data:'_private__data',common:'_private__commonData',
 tickVisible:'_internal_tickVisible',move:'_internal_moveTextToInvisibleTick',separator:'_internal_separatorVisible',
 fixed:'_internal_fixedCoordinate',rendered:'_internal_renderCoordinate',coordinate:'_internal_coordinate',
 extraTop:'_internal_additionalPaddingTop',extraBottom:'_internal_additionalPaddingBottom',text:'_internal_text',
 size:'_private__size',scale:'_private__priceScale',options:'_internal_rendererOptions',left:'_private__isLeft',cache:'_private__widthCache',
 correction:'_internal_yMidCorrection',measure:'_internal_measureText',border:'_internal_borderSize',length:'_internal_tickLength',
 inner:'_internal_paddingInner',outer:'_internal_paddingOuter',font:'_internal_fontSize',top:'_internal_paddingTop',bottom:'_internal_paddingBottom',
 right:'_internal_alignRight',bitmap:'_internal_bitmap',media:'_internal_media',
 pixels:['yTop','yMid','yBottom','totalWidth','totalHeight','radius','horzBorder','xOutside','xInside','xTick','tickHeight','right'].map(k=>'_internal_'+k),
 mediaKeys:['yTop','yBottom','xText','textMidCorrection'].map(k=>'_internal_'+k),
};
const production:typeof development={
 back:'Am',cursor:'Lm',views:'Pm',pane:'yt',chart:'_m',model:'Qt',crosshair:'Vd',state:'yv',axisViews:'qn',isVisible:'ji',
 renderer:'Tt',draw:'st',geometry:'hi',data:'qt',common:'ei',tickVisible:'pi',move:'Pi',separator:'ki',fixed:'Vi',rendered:'Bi',
 coordinate:'Ei',extraTop:'Ti',extraBottom:'Ri',text:'ri',size:'nm',scale:'Ki',options:'xm',left:'dm',cache:'rm',correction:'Di',measure:'Ii',
 border:'S',length:'C',inner:'V',outer:'B',font:'P',top:'A',bottom:'I',right:'li',bitmap:'ai',media:'xi',
 pixels:['_i','mi','Si','ui','ci','ft','di','oi','fi','wi','Mi','bi'],mediaKeys:['_i','Si','Ci','yi'],
};

function call<T>(object:Host,key:string,...args:unknown[]):T {
 return (object[key] as (...args:unknown[])=>T).apply(object,args);
}

export function installPriceBadges(axis:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production,installed=new WeakSet<Host>();
 function adapt(renderer:Host){
  if(installed.has(renderer)||typeof renderer[f.geometry]!=='function')return;
  renderer[f.geometry]=(scope:Scope,opts:Record<string,number>,cache:Cache,align:string)=>{
   const data=renderer[f.data] as Host,common=renderer[f.common] as Host;
   const text=data[f.text] as string;
   const correction=cache[f.correction](scope.context,text);
   const measured=cache[f.measure](scope.context,text);
   const right=align==='right';
   const ptr=kernel.price_badge(right,scope.mediaSize.width,scope.bitmapSize.width,scope.horizontalPixelRatio,scope.verticalPixelRatio,
    Number(common[f.fixed]??common[f.rendered]??common[f.coordinate]),opts[f.border],data[f.separator]?opts[f.border]:0,
    data[f.tickVisible]||!data[f.move]?opts[f.length]:0,opts[f.inner],opts[f.outer],opts[f.font],
    opts[f.top]+Number(common[f.extraTop]),opts[f.bottom]+Number(common[f.extraBottom]),measured,correction);
   const result=new Float64Array(kernel.memory.buffer,ptr,16);
   return {[f.right]:right,[f.bitmap]:Object.fromEntries(f.pixels.map((key,i)=>[key,result[i]])),
    [f.media]:Object.fromEntries(f.mediaKeys.map((key,i)=>[key,result[12+i]]))};
  };
  installed.add(renderer);
 }
 function paint(target:unknown,views:Host[],cursor:boolean){
  const opts=call<Host>(axis,f.options),align=axis[f.left]?'right':'left';
  for(const view of views){
   if(!cursor&&!call<boolean>(view,f.isVisible))continue;
   const renderer=call<Host>(view,f.renderer,axis[f.scale]);
   adapt(renderer);
   call(renderer,f.draw,target,opts,axis[f.cache],align);
  }
 }
 axis[f.back]=(target:unknown)=>{
  if(axis[f.size])paint(target,call<Host[]>(axis,f.views),false);
 };
 axis[f.cursor]=(target:unknown)=>{
  if(!axis[f.size]||!axis[f.scale])return;
  const pane=axis[f.pane] as Host,model=call<Host>(call<Host>(pane,f.chart),f.model);
  const cross=call<Host>(model,f.crosshair);
  paint(target,call<Host[]>(cross,f.axisViews,call(pane,f.state),axis[f.scale]),true);
 };
}
