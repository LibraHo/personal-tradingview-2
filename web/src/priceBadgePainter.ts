import type {CanvasRenderingTarget2D as Target} from 'fancy-canvas';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,unknown>;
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
 visible:'_internal_visible',ink:'_internal_color',background:'_internal_background',edge:'_internal_borderVisible',
 face:'_internal_font',paneBackground:'_internal_paneBackgroundColor',
};
const production:typeof development={
 back:'Am',cursor:'Lm',views:'Pm',pane:'yt',chart:'_m',model:'Qt',crosshair:'Vd',state:'yv',axisViews:'qn',isVisible:'ji',
 renderer:'Tt',draw:'st',geometry:'hi',data:'qt',common:'ei',tickVisible:'pi',move:'Pi',separator:'ki',fixed:'Vi',rendered:'Bi',
 coordinate:'Ei',extraTop:'Ti',extraBottom:'Ri',text:'ri',size:'nm',scale:'Ki',options:'xm',left:'dm',cache:'rm',correction:'Di',measure:'Ii',
 border:'S',length:'C',inner:'V',outer:'B',font:'P',top:'A',bottom:'I',
 visible:'It',ink:'R',background:'Z',edge:'gi',face:'k',paneBackground:'D',
};

function call<T>(object:Host,key:string,...args:unknown[]):T {
 return (object[key] as (...args:unknown[])=>T).apply(object,args);
}

export function priceBadgePainter(kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 return function badge(renderer:Host,target:Target,opts:Host,cache:Cache,align:'right'|'left'){
  const data=renderer[f.data] as Host,common=renderer[f.common] as Host;
  if(!data[f.visible]||!data[f.text])return;
  const text=data[f.text] as string,ink=data[f.ink] as string,font=opts[f.face] as string;
  const [textX,textY]=target.useBitmapCoordinateSpace(scope=>{
   const ctx=scope.context;
   ctx.font=font;
   const correction=cache[f.correction](ctx,text);
   const measured=cache[f.measure](ctx,text);
   const ptr=kernel.price_badge(align==='right',scope.mediaSize.width,scope.bitmapSize.width,
    scope.horizontalPixelRatio,scope.verticalPixelRatio,Number(common[f.fixed]??common[f.rendered]??common[f.coordinate]),
    Number(opts[f.border]),Boolean(data[f.separator]),Boolean(data[f.tickVisible]),Boolean(data[f.move]),Boolean(data[f.edge]),
    Number(opts[f.length]),Number(opts[f.inner]),Number(opts[f.outer]),Number(opts[f.font]),
    Number(opts[f.top])+Number(common[f.extraTop]),Number(opts[f.bottom])+Number(common[f.extraBottom]),measured,correction);
   const [x,y,w,h,left,right,tx,ty,tw,th,sx,sy,sw,sh,labelX,labelY]=new Float64Array(kernel.memory.buffer,ptr,16);
   ctx.fillStyle=common[f.background] as string;
   ctx.beginPath();
   if(ctx.roundRect)ctx.roundRect(x,y,w,h,[left,right,right,left]);
   else{
    ctx.moveTo(x+left,y);
    ctx.arcTo(x+w,y,x+w,y+h,right);
    ctx.arcTo(x+w,y+h,x,y+h,right);
    ctx.arcTo(x,y+h,x,y,left);
    ctx.arcTo(x,y,x+w,y,left);
   }
   ctx.fill();
   if(tw){ctx.fillStyle=ink;ctx.fillRect(tx,ty,tw,th)}
   if(sw){ctx.fillStyle=opts[f.paneBackground] as string;ctx.fillRect(sx,sy,sw,sh)}
   return [labelX,labelY];
  });
  target.useMediaCoordinateSpace(({context:ctx})=>{
   ctx.font=font;ctx.textAlign=align;ctx.textBaseline='middle';ctx.fillStyle=ink;
   ctx.fillText(text,textX,textY);
  });
 }
}
export function installPriceBadges(axis:Host,kernel:ReturnType<typeof plotGeometry>,dev:boolean){
 const f=dev?development:production;
 const badge=priceBadgePainter(kernel,dev);
 function paint(target:Target,views:Host[],cursor:boolean){
  const opts=call<Host>(axis,f.options),align=axis[f.left]?'right':'left';
  for(const view of views){
   if(!cursor&&!call<boolean>(view,f.isVisible))continue;
   const renderer=call<Host>(view,f.renderer,axis[f.scale]);
   if(cursor||typeof renderer[f.geometry]==='function')badge(renderer,target,opts,axis[f.cache] as Cache,align);
   else call(renderer,f.draw,target,opts,axis[f.cache],align); // External plugin renderer.
  }
 }
 axis[f.back]=(target:Target)=>{
  if(axis[f.size])paint(target,call<Host[]>(axis,f.views),false);
 };
 axis[f.cursor]=(target:Target)=>{
  if(!axis[f.size]||!axis[f.scale])return;
  const pane=axis[f.pane] as Host,model=call<Host>(call<Host>(pane,f.chart),f.model);
  const cross=call<Host>(model,f.crosshair);
  paint(target,call<Host[]>(cross,f.axisViews,call(pane,f.state),axis[f.scale]),true);
 };
}
