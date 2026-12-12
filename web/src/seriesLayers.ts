import {seriesAxis} from './seriesAxis';
import type {plotGeometry} from './plotGeometry';
import type {PriceLineKernel} from './horizontalPriceLine';

type Host=Record<string,any>;
export type LayerKernel=ReturnType<typeof plotGeometry> & PriceLineKernel & {
 series_layers(pass:number,separateScale:boolean):number;
};
const development={
 overlays:'_private__primitives',attach:'_internal_attachPrimitive',detach:'_internal_detachPrimitive',
 primitive:'_internal_primitive',update:'_internal_updateAllViews',hit:'_internal_hitTest',info:'_internal_autoscaleInfo',
 bottom:'_internal_bottomPaneViews',normal:'_internal_paneViews',top:'_internal_topPaneViews',labels:'_internal_labelPaneViews',
 split:'_internal_paneViewsForHoveredSourceOnTop',regular:'_internal_normalPaneViews',
 price:'_internal_pricePaneViews',time:'_internal_timePaneViews',pricePane:'_internal_priceAxisPaneViews',
 timePane:'_internal_timeAxisPaneViews',priceLabels:'_internal_priceAxisViews',timeLabels:'_internal_timeAxisViews',
 order:'_internal_zOrder',renderer:'_internal_renderer',draw:'_internal_draw',background:'_internal_drawBackground',
 data:'_private__paneView',last:'_private__priceLineView',base:'_private__baseHorizontalLineView',
 custom:'_private__customPriceLines',view:'_internal_paneView',priceLabel:'_private__panePriceAxisView',
 levelLabel:'_internal_labelPaneView',scale:'_internal_priceScale',id:'_internal_id',hits:'_internal_primitiveHitTest',
 animation:'_private__lastPriceAnimationPaneView',visible:'_internal_visible',active:'_internal_animationActive',
 timer:'_private__animationTimeoutId',model:'_internal_model',cursor:'_internal_cursorUpdate',dirty:'_internal_invalidateStage',
};
const production:typeof development={
 overlays:'fa',attach:'ol',detach:'_l',primitive:'Qh',update:'Nn',hit:'Qs',info:'la',
 bottom:'Xa',normal:'jn',top:'qa',labels:'cn',split:'Ga',regular:'Za',price:'Qa',time:'tl',
 pricePane:'ha',timePane:'aa',priceLabels:'qn',timeLabels:'dn',order:'Zh',renderer:'Tt',draw:'st',background:'qh',
 data:'Yh',last:'dr',base:'_a',custom:'oa',view:'wr',priceLabel:'pr',levelLabel:'Mr',
 scale:'Ft',id:'pl',hits:'il',animation:'ua',visible:'It',active:'Ve',timer:'da',model:'Qt',cursor:'Ya',dirty:'Ie',
};

const enum Pass {Bottom,Normal,Top,SplitNormal,SplitTop,Labels}
const enum View {Baseline=1,Data,LastPrice,Levels,Overlay,NormalData,RaisedData,PriceLabel,LevelLabels,Animation}

export function primitiveViews(kernel:Pick<PriceLineKernel,'memory'|'price_line_stroke'>,dev:boolean){
 const f=dev?development:production;
 const drawing={
  setLineStyle(ctx:CanvasRenderingContext2D,style:number){
   const ptr=kernel.price_line_stroke(0,ctx.lineWidth,typeof style==='number'?style:0);
   const [,dash,gap]=new Float64Array(kernel.memory.buffer,ptr,3);
   const pattern=dash?[dash,gap]:[];
   ctx.setLineDash(pattern);
   return pattern;
  }
 };
 function wrapView(view:Host){
  let previous:Host|undefined,renderer:Host;
  return {
   [f.order]:()=>view.zOrder?.()??'normal',
   [f.renderer](){
    const next=view.renderer();
    if(next===null)return null;
    if(next!==previous){
     previous=next;
     renderer={
      [f.draw]:(target:unknown)=>next.draw(target,drawing),
      [f.background]:(target:unknown)=>next.drawBackground?.(target,drawing),
     };
    }
    return renderer;
   },
  };
 }
 return (primitive:Host,labels?:ReturnType<typeof seriesAxis>)=>{
  function views(method:string,adapt:(view:Host)=>Host=wrapView){
   let input:Host[]|undefined,output:Host[]=[];
   return ()=>{
    const rows=primitive[method]?.();
    if(rows!==input){
     input=rows;
     output=rows?.map(adapt)??[];
    }
    return output;
   };
  }
  return {
   [f.primitive]:()=>primitive,[f.update]:()=>primitive.updateAllViews?.(),
   [f.hit]:(x:number,y:number)=>primitive.hitTest?.(x,y)??null,
   [f.info]:(left:number,right:number)=>primitive.autoscaleInfo?.(left,right)??null,
   [f.normal]:views('paneViews'),
   ...(!labels?{[f.labels]:()=>[]}:{
   [f.pricePane]:views('priceAxisPaneViews'),[f.timePane]:views('timeAxisPaneViews'),
   [f.priceLabels]:views('priceAxisViews',labels.price),[f.timeLabels]:views('timeAxisViews',labels.time),
   }),
  };
 }
}

export function seriesLayers(kernel:LayerKernel,dev:boolean){
 const f=dev?development:production;
 const wrap=primitiveViews(kernel,dev);
 return (source:Host)=>{
  const labels=seriesAxis(source,kernel,dev);
  source[f.attach]=(primitive:Host)=>{source[f.overlays].push(wrap(primitive,labels))};
  source[f.detach]=(primitive:Host)=>{
   source[f.overlays]=source[f.overlays].filter((entry:Host)=>entry[f.primitive]()!==primitive);
  };
  source[f.hits]=(x:number,y:number)=>source[f.overlays].map((p:Host)=>p[f.hit](x,y)).filter((v:unknown)=>v!==null);
  function collect(method:string,order:string,out:Host[]=[]){
   source[f.overlays].forEach((entry:Host)=>{
    entry[method]().forEach((view:Host)=>{if(view[f.order]()===order)out.push(view)});
   });
   return out;
  }
  function layers(pass:Pass,split?:Host){
   const views:Host[]=[];
   const scale=pass===Pass.Normal||pass===Pass.SplitNormal?source[f.scale]()[f.id]():'right';
   let plan=kernel.series_layers(pass,scale!=='left'&&scale!=='right');
   while(plan){
    const action=plan&15;plan>>>=4;
    switch(action){
     case View.Baseline:views.push(source[f.base]);break;
     case View.Data:views.push(source[f.data]);break;
     case View.LastPrice:views.push(source[f.last]);break;
     case View.Levels:views.push(...source[f.custom].map((line:Host)=>line[f.view]()));break;
     case View.Overlay:collect(f.normal,pass===Pass.Bottom?'bottom':pass===Pass.Top?'top':'normal',views);break;
     case View.NormalData:views.push(...split![f.regular]);break;
     case View.RaisedData:views.push(...split![f.top]);break;
     case View.PriceLabel:views.push(source[f.priceLabel]);break;
     case View.LevelLabels:views.push(...source[f.custom].map((line:Host)=>line[f.levelLabel]()));break;
     case View.Animation:{
      const animation=source[f.animation];
      if(!animation?.[f.visible]())break;
      if(source[f.timer]===null&&animation[f.active]()){
       source[f.timer]=setTimeout(()=>{
        source[f.timer]=null;source[f.model]()[f.cursor]();
       },0);
      }
      animation[f.dirty]();views.unshift(animation);
     }
    }
   }
   return views;
  }
  source[f.bottom]=()=>layers(Pass.Bottom);
  source[f.normal]=()=>layers(Pass.Normal);
  source[f.top]=()=>layers(Pass.Top);
  source[f.labels]=()=>layers(Pass.Labels);
  source[f.price]=(order:string)=>collect(f.pricePane,order);
  source[f.time]=(order:string)=>collect(f.timePane,order);
  source[f.split]=()=>{
   const split=source[f.data][f.split]?.();
   return split?{[f.regular]:layers(Pass.SplitNormal,split),[f.top]:layers(Pass.SplitTop,split)}:null;
  };
 };
}
