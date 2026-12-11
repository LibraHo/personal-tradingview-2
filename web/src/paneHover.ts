import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;
const development={
  ordered:'_internal_orderedSources',primitive:'_internal_primitiveHitTest',views:'_internal_paneViews',hit:'_internal_hitTest',
  renderer:'_internal_renderer',priority:'_internal_priority',distance:'_internal_distance',cursor:'_internal_cursorStyle',
  external:'_internal_externalId',data:'_internal_hitTestData',kind:'_internal_itemType',source:'_internal_source',
  view:'_internal_view',object:'_internal_object',state:'_private__state',save:'_internal_setAndSaveCurrentPosition',
  crosshair:'_private__crosshair',origin:'_internal_saveOriginCoord',scale:'_private__timeScale',index:'_internal_coordinateToIndex',
  range:'_internal_visibleStrictRange',left:'_internal_left',right:'_internal_right',snap:'_internal_snapToVisibleSeriesIfNeeded',
  price:'_internal_defaultPriceScale',first:'_internal_firstValue',toPrice:'_internal_coordinateToPrice',magnet:'_private__magnet',
  align:'_internal_align',position:'_internal_setPosition',invalidate:'_internal_cursorUpdate',hover:'_internal_setHoveredSource',
  moved:'_private__crosshairMoved',fire:'_internal_fire',applied:'_internal_appliedIndex',
};
const production:typeof development={
 ordered:'Dt',primitive:'il',views:'jn',hit:'Qs',renderer:'Tt',priority:'se',distance:'ne',cursor:'gu',external:'te',
 data:'ie',kind:'ee',source:'uu',view:'xu',object:'bu',state:'Jm',save:'Kd',crosshair:'Ct',origin:'In',scale:'ia',
 index:'Vc',range:'Ee',left:'Na',right:'bi',snap:'Fn',price:'kn',first:'Lt',toPrice:'Tn',magnet:'Sd',align:'Pl',
 position:'An',invalidate:'Ya',hover:'Rd',moved:'wd',fire:'p',applied:'Bt',
};
function layer(order:unknown){return !order?0:order==='bottom'?1:order==='normal'?2:order==='top'?3:4}

// Only browser object identities and calls into custom series/primitive renderers stay in this host.
export function paneHover(kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 function result(source:Host,view:Host|null,candidate:Host):Host{
  return {[f.source]:source,...(view?{[f.view]:view}:{}),
   [f.object]:{[f.external]:candidate[f.external],[f.data]:candidate[f.data]},
   [f.cursor]:candidate[f.cursor],[f.kind]:candidate[f.kind]??'primitive'};
 }
 function pick(pane:Host,x:number,y:number){
  const sources:Host[]=[pane,...pane[f.ordered]()].reverse();
  let chosen:Host|null=null,owner:Host|null=null,primitive:Host|null=null,best:Host|null=null;
  kernel.pane_hover_begin();
  try{
   for(const source of sources)for(const hit of source[f.primitive]?.(x,y)??[]){
    const priority=hit.hitTestPriority??(hit.itemType==='marker'?2:0);
    if(kernel.pane_hover_primitive(layer(hit.zOrder),hit.zOrder===chosen?.zOrder,priority===2,hit.distance??0)){
     chosen=hit;owner=source;
     primitive=result(source,null,{[f.external]:hit.externalId,[f.cursor]:hit.cursorStyle,[f.kind]:hit.itemType});
    }
   }
   for(const source of sources){
    const stop=kernel.pane_hover_boundary(source===owner,!!chosen?.isBackground);
    if(stop===1)break;
    if(source[f.views]!==undefined){
     let winner:Host|null=null,candidate:Host|null=null;
     for(const view of source[f.views](pane)){
      let hit=view[f.hit]?.(x,y,pane)??null;
      if(hit===null){
       const renderer=view[f.renderer](pane);
       hit=renderer!==null&&renderer[f.hit]?renderer[f.hit](x,y):null;
      }
      if(hit!==null&&kernel.pane_hover_view(hit[f.priority]===2,hit[f.distance])){
       winner=view;candidate=hit;
      }
     }
     if(candidate!==null&&kernel.pane_hover_source())best=result(source,winner,candidate);
    }
    if(stop===2)break;
   }
   return best??primitive;
  }finally{kernel.pane_hover_end()}
 }
 return {
  bindWidget(widget:Host){widget[f.hit]=(x:number,y:number)=>widget[f.state]===null?null:pick(widget[f.state],x,y)},
  bindModel(model:Host){
   model[f.save]=(x:number,y:number,event:unknown,pane:Host,skip?:boolean)=>{
    const cursor=model[f.crosshair],scale=model[f.scale];
    cursor[f.origin](x,y);
    let index=scale[f.index](x,true);
    const range=scale[f.range]();
    if(range!==null)index=kernel.pane_hover_index(index,range[f.left](),range[f.right]());
    index=cursor[f.snap](index);
    const prices=pane[f.price](),first=prices[f.first]();
    const price=model[f.magnet][f.align](first===null?NaN:prices[f.toPrice](y,first),index,pane);
    cursor[f.position](index,price,pane);model[f.invalidate]();
    if(!skip){
     const hit=pick(pane,x,y);
     model[f.hover](hit&&{[f.source]:hit[f.source],[f.object]:hit[f.object],[f.cursor]:hit[f.cursor]||null,[f.kind]:hit[f.kind]});
     model[f.moved][f.fire](cursor[f.applied](),{x,y},event);
    }
   };
  }
 };
}
