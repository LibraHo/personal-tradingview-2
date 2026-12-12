import {tryCreateCanvasRenderingTarget2D, type CanvasRenderingTarget2D as Target,
 type BitmapCoordinatesRenderingScope as Bitmap} from 'fancy-canvas';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;
type Layer='bottom'|'normal'|'top'|'labels';
type ViewReader=(source:Host,pane?:Host)=>Host[]|undefined;
const development={
 paint:'_internal_paint',options:'_private__options',base:'_private__canvasBinding',overlay:'_private__topCanvasBinding',
 state:'_private__state',left:'_internal_leftPriceAxisWidget',right:'_internal_rightPriceAxisWidget',
 size:'_private__size',align:'_private__alignLabels',ticks:'_private__drawTickMarks',border:'_private__drawBorder',
 backLabels:'_private__drawBackLabels',cursorLabel:'_private__drawCrosshairLabel',timeLabels:'_private__drawLabels',
 bottom:'_internal_bottomPaneViews',normal:'_internal_paneViews',top:'_internal_topPaneViews',labels:'_internal_labelPaneViews',
 priceBottom:'_private__sourceBottomPaneViews',priceNormal:'_private__sourcePaneViews',priceTop:'_private__sourceTopPaneViews',
 timeViews:'_internal_timePaneViews',renderer:'_internal_renderer',background:'_internal_drawBackground',draw:'_internal_draw',
 ordered:'_internal_orderedSources',render:'_internal_orderedSourcesForRendering',primitives:'_internal_primitives',
 hovered:'_internal_hoveredSource',source:'_internal_source',object:'_internal_object',hit:'_internal_hitTestData',
 split:'_internal_paneViewsForHoveredSourceOnTop',regular:'_internal_normalPaneViews',cursor:'_internal_crosshairSource',
 grid:'_internal_grid',view:'_internal_paneView',series:'_internal_serieses',topColor:'_internal_backgroundTopColor',
 bottomColor:'_internal_backgroundBottomColor',scales:'_internal_recalculatePriceScales',
 leftCorner:'_private__leftStub',rightCorner:'_private__rightStub',dirty:'_private__invalidated',isLeft:'_private__isLeft',
 borderVisible:'_private__borderVisible',cornerColor:'_private__bottomColor',provider:'_private__rendererOptionsProvider',
 getOptions:'_internal_options',borderSize:'_internal_borderSize',metrics:'_private__getRendererOptions',line:'_private__lineColor',
};
const production:typeof development={
 paint:'Rm',options:'yn',base:'wm',overlay:'Mm',state:'Jm',left:'yw',right:'Pw',
 size:'nm',align:'Dm',ticks:'Em',border:'Vm',backLabels:'Am',cursorLabel:'Lm',timeLabels:'Jw',
 bottom:'Xa',normal:'jn',top:'qa',labels:'cn',priceBottom:'vm',priceNormal:'fm',priceTop:'pm',
 timeViews:'tl',renderer:'Tt',background:'qh',draw:'st',ordered:'Dt',render:'_u',primitives:'Mu',
 hovered:'cu',source:'uu',object:'bu',hit:'ie',split:'Ga',regular:'Za',cursor:'Vd',
 grid:'wu',view:'wr',series:'Jn',topColor:'$',bottomColor:'af',scales:'bw',
 leftCorner:'Lw',rightCorner:'zw',dirty:'xt',isLeft:'dm',borderVisible:'Ew',cornerColor:'Aw',provider:'bd',
 getOptions:'N',borderSize:'S',metrics:'Gw',line:'Qw',
};

const enum Surface {Pane,Price,Time}
const enum Paint {End,Scales,PriceAxes,Align,Base,Bottom,Grid,Sources,Labels,Overlay,Cursor,Top,Ticks,Corners}
function clear({context:ctx,bitmapSize:{width,height}}:Bitmap,top:string,bottom:string){
 ctx.save();
 try{
  ctx.globalCompositeOperation='copy';
  if(top===bottom)ctx.fillStyle=top;
  else{
   const gradient=ctx.createLinearGradient(0,0,0,height);
   gradient.addColorStop(0,top);
   gradient.addColorStop(1,bottom);
   ctx.fillStyle=gradient;
  }
  ctx.fillRect(0,0,width,height);
 }finally{ctx.restore()}
}

// Keep the chart's existing canvas bindings, series identities and plugin callbacks.
// Cache only immutable instructions. A renderer may enter another chart or grow WASM memory.
export function chartPainter(chart:Host,model:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 const programs=new Map<number,Paint[]>();
 function program(surface:Surface,level:number){
  const ptr=kernel.paint_layers(surface,level);
  let ops=programs.get(ptr);
  if(!ops){
   const memory=new Uint8Array(kernel.memory.buffer);
   ops=[];
   for(let i=ptr;memory[i];i++)ops.push(memory[i]);
   programs.set(ptr,ops);
  }
  return ops;
 }
 const sourcePasses=[false,true].map(split=>{
  const passes:number[]=[];
  for(let i=0;;i++){
   const pass=kernel.paint_sources(i,split);
   if(!pass)return passes;
   passes.push(pass);
  }
 });

 function draw(target:Target,pane:Host|undefined,source:Host,read:ViewReader,background:boolean,override?:Host[]){
  const hover=pane&&model[f.hovered]();
  const active=hover?.[f.source]===source;
  const hit=active?hover[f.object]?.[f.hit]:undefined;
  for(const view of override??read(source,pane)??[]){
   const renderer=view[f.renderer](pane);
   if(!renderer)continue;
   if(background)renderer[f.background]?.(target,active,hit);
   else renderer[f.draw](target,active,hit);
  }
 }

 function sources(surface:Surface,widget:Host,target:Target,pane:Host|undefined,layer:Layer){
  let read:ViewReader;
  if(surface===Surface.Price){
   read=widget[layer==='bottom'?f.priceBottom:layer==='top'?f.priceTop:f.priceNormal];
  }else if(surface===Surface.Time){
   read=source=>source[f.timeViews]?.(layer);
  }else read=(source,state)=>source[f[layer]]?.(state);

  const normal=surface===Surface.Pane&&layer==='normal';
  const hovered:Host|undefined=normal?model[f.hovered]()?.[f.source]:undefined;
  const enabled=chart[f.options].hoveredSeriesOnTop;
  const member=!!(hovered&&enabled&&pane?.[f.ordered]().includes(hovered));
  const split=kernel.paint_split(normal,enabled,member)?hovered?.[f.split]?.(pane):undefined;
  const promoted=!!split?.[f.top]?.length;
  const primitives:Host[]=pane?.[f.primitives]()??[];
  const series:Host[]=pane?pane[promoted?f.ordered:f.render]():model[f.series]();
  for(const pass of sourcePasses[Number(promoted)]){
   if(pass===5||pass===6){
    draw(target,pane,hovered!,read,pass===5,split[f.top]);
   }else{
    const list=pass===1||pass===3?primitives:series;
    for(const source of list){
     const views=promoted&&source===hovered?split[f.regular]:undefined;
     draw(target,pane,source,read,pass<=2,views);
    }
   }
  }
 }

 function canvas(binding:Host,colorSpace:PredefinedColorSpace){
  binding.applySuggestedBitmapSize();
  return tryCreateCanvasRenderingTarget2D(binding as Parameters<typeof tryCreateCanvasRenderingTarget2D>[0],{colorSpace});
 }

 function corner(widget:Host|null,level:number){
  if(!widget)return;
  const size=widget[f.size];
  if(!kernel.paint_corner(level,widget[f.dirty],size.width,size.height))return;
  widget[f.dirty]=false;
  const options=widget[f.options];
  canvas(widget[f.base],options.layout.colorSpace)?.useBitmapCoordinateSpace(scope=>{
   const color=widget[f.cornerColor]();
   clear(scope,color,color);
   if(!widget[f.borderVisible]())return;
   const thickness=widget[f.provider][f.getOptions]()[f.borderSize];
   const w=kernel.paint_border(thickness,scope.horizontalPixelRatio,false);
   const h=kernel.paint_border(thickness,scope.verticalPixelRatio,false);
   scope.context.fillStyle=options.timeScale.borderColor;
   scope.context.fillRect(widget[f.isLeft]?scope.bitmapSize.width-w:0,0,w,h);
  });
 }

 function paint(surface:Surface,widget:Host,level:number,pane?:Host){
  if(surface===Surface.Pane&&!pane||surface===Surface.Price&&!widget[f.size])return;
  const colorSpace=surface===Surface.Time?widget[f.options].colorSpace:chart[f.options].layout.colorSpace;
  let target:Target|null=null;
  for(const op of program(surface,level)){
   switch(op){
    case Paint.Scales:widget[f.scales]();break;
    case Paint.PriceAxes:
     for(const side of [f.left,f.right]){
      const axis=widget[side]();
      if(axis)paint(Surface.Price,axis,level,pane);
     }
     break;
    case Paint.Align:widget[f.align]();break;
    case Paint.Base:
     target=canvas(widget[f.base],colorSpace);
     target?.useBitmapCoordinateSpace(scope=>{
      const upper=surface===Surface.Time?undefined:model[f.topColor]();
      const lower=model[f.bottomColor]();
      clear(scope,upper??lower,lower);
      if(surface===Surface.Price)widget[f.border](scope);
      if(surface===Surface.Time&&chart[f.options].timeScale.borderVisible){
       const size=widget[f.metrics]()[f.borderSize];
       scope.context.fillStyle=widget[f.line]();
       scope.context.fillRect(0,0,scope.bitmapSize.width,kernel.paint_border(size,scope.verticalPixelRatio,true));
      }
     });
     break;
    case Paint.Bottom:if(target)sources(surface,widget,target,pane,'bottom');break;
    case Paint.Grid:if(target)pane![f.grid]()[f.view]()[f.renderer](pane)?.[f.draw](target,false);break;
    case Paint.Sources:if(target)sources(surface,widget,target,pane,'normal');break;
    case Paint.Labels:
     if(!target)break;
     if(surface===Surface.Price)widget[f.backLabels](target);
     else sources(surface,widget,target,pane,'labels');
     break;
    case Paint.Overlay:
     target=canvas(widget[f.overlay],colorSpace);
     target?.useBitmapCoordinateSpace(({context,bitmapSize})=>context.clearRect(0,0,bitmapSize.width,bitmapSize.height));
     break;
    case Paint.Cursor:
     if(!target)break;
     if(surface===Surface.Price)widget[f.cursorLabel](target);
     else if(surface===Surface.Time)widget[f.timeLabels]([...model[f.series](),model[f.cursor]()],target);
     else draw(target,pane,model[f.cursor](),(source,state)=>source[f.normal]?.(state),false);
     break;
    case Paint.Top:if(target)sources(surface,widget,target,pane,'top');break;
    case Paint.Ticks:if(target)widget[f.ticks](target);break;
    case Paint.Corners:
     corner(widget[f.leftCorner],level);
     corner(widget[f.rightCorner],level);
     break;
   }
  }
 }
 return {
  pane(widget:Host){widget[f.paint]=(level:number)=>paint(Surface.Pane,widget,level,widget[f.state])},
  time(widget:Host){widget[f.paint]=(level:number)=>paint(Surface.Time,widget,level)},
 };
}
