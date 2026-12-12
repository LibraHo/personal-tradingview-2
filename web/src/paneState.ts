import {priceScaleFactory} from './priceScaleModel';
import {installPaneGrid} from './paneLines';
import {chartDelegate} from './chartListeners';
import {mergeChartOptions} from './chartOptions';
import {bindPaneSources} from './paneSources';
import {primitiveViews} from './seriesLayers';
import type {plotGeometry} from './plotGeometry';

type Kernel=ReturnType<typeof plotGeometry>;
type Host=Record<string,any>;
const development={
 left:'_private__leftPriceScale',right:'_private__rightPriceScale',create:'_private__createPriceScale',
 sources:'_private__dataSources',rows:'_internal_dataSources',model:'_internal_model',options:'_internal_options',
 width:'_internal_width',height:'_internal_height',setWidth:'_internal_setWidth',setHeight:'_internal_setHeight',
 stretch:'_internal_stretchFactor',setStretch:'_internal_setStretchFactor',preserve:'_internal_preserveEmptyPane',
 setPreserve:'_internal_setPreserveEmptyPane',lookup:'_internal_priceScaleById',position:'_internal_priceScalePosition',
 leftAxis:'_internal_leftPriceScale',rightAxis:'_internal_rightPriceScale',overlay:'_internal_isOverlay',
 color:'_internal_colorParser',scale:'_internal_priceScale',bind:'_internal_setPriceScale',id:'_internal_id',
 add:'_internal_addDataSource',remove:'_internal_removeDataSource',order:'_internal_zorder',rank:'_internal_setZorder',
 invalidate:'_private__invalidateSourceCaches',update:'_internal_updateAllViews',refresh:'_internal_updateAllSources',
 light:'_internal_lightUpdate',apply:'_internal_applyOptions',applyScales:'_internal_applyScaleOptions',
 format:'_internal_updateFormatter',auto:'_internal_isAutoScale',eligible:'_internal_sourcesForAutoScale',
 range:'_internal_visibleStrictRange',empty:'_internal_isEmpty',reprice:'_internal_recalculatePriceRange',
 recalc:'_internal_recalculatePriceScale',force:'_private__recalculatePriceScaleImpl',reset:'_internal_resetPriceScale',
 fit:'_internal_momentaryAutoScale',layout:'_internal_recalculate',change:'_internal_setMode',automatic:'_internal_autoScale',
 mode:'_internal_mode',changed:'_internal_modeChanged',subscribe:'_internal_subscribe',unsubscribe:'_internal_unsubscribeAll',
 beginZoom:'_internal_startScalePrice',zoom:'_internal_scalePriceTo',endZoom:'_internal_endScalePrice',
 beginPan:'_internal_startScrollPrice',pan:'_internal_scrollPriceTo',endPan:'_internal_endScrollPrice',
 startScale:'_internal_startScale',scaleTo:'_internal_scaleTo',endScale:'_internal_endScale',
 startScroll:'_internal_startScroll',scrollTo:'_internal_scrollTo',endScroll:'_internal_endScroll',
 attach:'_internal_attachPrimitive',detach:'_internal_detachPrimitive',primitives:'_internal_primitives',
 primitive:'_internal_primitive',hits:'_internal_primitiveHitTest',hit:'_internal_hitTest',destroy:'_internal_destroy',
 destroyed:'_internal_onDestroyed',fire:'_internal_fire',scaleOptions:'_internal_priceScalesOptionsChanged',
};
const production:typeof development={
 left:'B_',right:'A_',create:'E_',sources:'bo',rows:'kl',model:'Qt',options:'N',width:'nn',height:'$t',
 setWidth:'H_',setHeight:'$o',stretch:'F_',setStretch:'W_',preserve:'q_',setPreserve:'j_',lookup:'O_',
 position:'Xs',leftAxis:'X_',rightAxis:'J_',overlay:'Gs',color:'Xi',scale:'Ft',bind:'un',id:'pl',add:'h_',
 remove:'l_',order:'ln',rank:'_n',invalidate:'Z_',update:'Nn',refresh:'U_',light:'mr',apply:'vr',
 applyScales:'z_',format:'vl',auto:'zo',eligible:'g_',range:'Ee',empty:'Zi',reprice:'b_',recalc:'G_',
 force:'hu',reset:'au',fit:'lu',layout:'ou',change:'Ao',automatic:'hs',mode:'_e',changed:'Uo',subscribe:'i',
 unsubscribe:'u',beginZoom:'Q_',zoom:'tu',endZoom:'iu',beginPan:'nu',pan:'su',endPan:'eu',startScale:'u_',
 scaleTo:'c_',endScale:'d_',startScroll:'f_',scrollTo:'p_',endScroll:'v_',attach:'ol',detach:'_l',primitives:'Mu',
 primitive:'Qh',hits:'il',hit:'Qs',destroy:'m',destroyed:'mu',fire:'p',scaleOptions:'N_',
};
const collected=typeof FinalizationRegistry==='function'?new FinalizationRegistry<{kernel:Kernel;id:number}>(
 ({kernel,id})=>kernel.pane_state_drop(id)):null;

// The first widget already holds its pane and destroy delegate. Keep both identities.
// Later panes use the same prototype tag for the host's pane-primitive event classifier.
export function paneFactory(model:Host,time:Host,first:Host,kernel:Kernel,dev:boolean){
 const f=dev?development:production;
 const prototype=Object.getPrototypeOf(first);
 const bindSources=bindPaneSources(model,kernel,dev),wrap=primitiveViews(kernel,dev);
 const options=()=>model[f.options]();
 const makeScale=priceScaleFactory(kernel,dev,options().layout,options().localization,model[f.color]());
 return (existing?:Host):Host=>{
  const pane:Host=existing??Object.create(prototype);
  const destroyed=existing?.[f.destroyed]()??chartDelegate(kernel,dev);
  const id=kernel.pane_state_create(existing?.[f.width]()??0,existing?.[f.height]()??0,
   existing?.[f.stretch]()??1,existing?.[f.preserve]()??false);
  collected?.register(pane,{kernel,id},pane);
  const rows:Host[]=pane[f.sources]=[];
  pane[f.rows]=()=>rows;
  pane[f.model]=()=>model;
  pane[f.destroyed]=()=>destroyed;
  pane[f.refresh]=()=>rows.forEach(source=>source[f.update]());
  pane[f.width]=()=>kernel.pane_state_read(id,0);
  pane[f.height]=()=>kernel.pane_state_read(id,1);
  pane[f.stretch]=()=>kernel.pane_state_read(id,2);
  pane[f.preserve]=()=>!!kernel.pane_state_read(id,3);
  pane[f.setWidth]=(width:number)=>{kernel.pane_state_write(id,0,width);pane[f.refresh]()};
  pane[f.setStretch]=(value:number)=>kernel.pane_state_write(id,2,value);
  pane[f.setPreserve]=(on:boolean)=>kernel.pane_state_write(id,3,Number(on));
  pane[f.create]=(name:string,patch:Host)=>{
   const config={visible:true,autoScale:true};
   mergeChartOptions(config,patch);
   const axis=makeScale(name,config);
   axis[f.setHeight](pane[f.height]());
   return axis;
  };
  function side(field:string,name:string){
   const axis=pane[field];
   return pane[field]=axis?makeScale(name,axis[f.options](),axis):pane[f.create](name,options()[name+'PriceScale']);
  }
  const left=side(f.left,'left'),right=side(f.right,'right');
  const fixed:Host[]=[left,right];
  const axes=new Map<string,{slot:number;axis:Host}>([['left',{slot:0,axis:left}],['right',{slot:1,axis:right}]]);
  let next=2;
  pane[f.leftAxis]=()=>left;
  pane[f.rightAxis]=()=>right;
  pane[f.lookup]=(name:string)=>axes.get(name)?.axis??null;
  pane[f.position]=(axis:Host)=>axis===left?'left':axis===right?'right':'overlay';
  pane[f.overlay]=(source:Host)=>!fixed.includes(source[f.scale]());
  pane[f.setHeight]=(height:number)=>{
   kernel.pane_state_write(id,1,height);
   for(const {axis} of axes.values())axis[f.setHeight](height);
   pane[f.refresh]();
  };
  pane[f.applyScales]=(patch:Host)=>{
   if(patch.leftPriceScale)left[f.apply](patch.leftPriceScale);
   if(patch.rightPriceScale)right[f.apply](patch.rightPriceScale);
   if(patch.localization)for(const axis of fixed)axis[f.format]();
   if(patch.overlayPriceScales)for(const {slot,axis} of Array.from(axes.values())){
    if(slot<2)continue;
    axis[f.apply](patch.overlayPriceScales);
    if(patch.localization)axis[f.format]();
   }
  };
  function refresh(axis:Host|null,force=false){
   if(!axis)return;
   const automatic=force||axis[f.auto]();
   const populated=automatic&&!!axis[f.eligible]()?.length;
   const flags=kernel.pane_axis_refresh(force,automatic,populated,populated&&time[f.empty]());
   if(flags&2){
    const range=time[f.range]();
    if(range!==null)axis[f.reprice](range);
   }
   if(flags&1)axis[f.update]();
  }
  pane[f.force]=(axis:Host)=>refresh(axis,true);
  pane[f.recalc]=refresh;
  pane[f.reset]=(axis:Host)=>{
   const range=time[f.range]();
   axis[f.change]({[f.automatic]:true});
   if(range!==null)axis[f.reprice](range);
   pane[f.refresh]();
  };
  pane[f.fit]=()=>fixed.forEach(axis=>refresh(axis,true));
  pane[f.layout]=()=>{
   for(const {axis} of Array.from(axes.values()))refresh(axis);
   pane[f.refresh]();model[f.light]();
  };
  for(const [action,method,redraw] of [
   [f.beginZoom,f.startScale,false],[f.zoom,f.scaleTo,true],[f.endZoom,f.endScale,false],
   [f.beginPan,f.startScroll,false],[f.pan,f.scrollTo,true],[f.endPan,f.endScroll,false],
  ] as const){
   pane[action]=(axis:Host,y:number)=>{axis[method](y);if(redraw)pane[f.refresh]()};
  }
  bindSources(pane,id);
  installPaneGrid(pane,model,kernel,dev);
  pane[f.add]=(source:Host,name:string,keep=false)=>{
   let entry=axes.get(name);
   if(!entry){
    entry={slot:next++,axis:pane[f.create](name,options().overlayPriceScales)};
    axes.set(name,entry);
   }
   const rank=kernel.pane_axis_insert(id,entry.slot,keep?source[f.order]():-1);
   rows.splice(rank,0,source);
   source[f.rank](rank);
   entry.axis[f.add](source);
   source[f.bind](entry.axis);
   refresh(entry.axis);
   pane[f.invalidate]();
  };
  pane[f.remove]=(source:Host,keep=false)=>{
   const index=rows.indexOf(source);
   if(index<0)throw Error('Assertion failed: removeDataSource: invalid data source');
   const axis=source[f.scale]();
   if(axis===null)throw Error('Value is null');
   const name=axis[f.id](),retired=kernel.pane_axis_remove(id,index);
   rows.splice(index,1);
   if(!keep)rows.forEach((row,i)=>row[f.rank](i));
   if(retired&&axes.get(name)?.slot===retired)axes.delete(name);
   if(axis[f.rows]().includes(source)){axis[f.remove](source);refresh(axis)}
   pane[f.invalidate]();
  };
  let plugins:Host[]=[];
  pane[f.primitives]=()=>plugins;
  pane[f.attach]=(plugin:Host)=>{plugins.push(wrap(plugin))};
  pane[f.detach]=(plugin:Host)=>{
   plugins=plugins.filter(p=>p[f.primitive]()!==plugin);
   plugin.detached?.();model[f.light]();
  };
  pane[f.hits]=(x:number,y:number)=>plugins.map(p=>p[f.hit](x,y)).filter(v=>v!==null);
  pane[f.destroy]=()=>{
   model[f.scaleOptions]()[f.unsubscribe](pane);
   for(const axis of fixed)axis[f.changed]()[f.unsubscribe](pane);
   rows.forEach(source=>source[f.destroy]?.());
   for(const p of plugins)p[f.primitive]().detached?.();
   plugins=[];
   destroyed[f.fire]();
   collected?.unregister(pane);
   kernel.pane_state_drop(id);
  };
  for(const axis of fixed){
   const events=axis[f.changed]();
   events[f.unsubscribe](pane);
   events[f.subscribe]((before:Host,after:Host)=>{
    if(before[f.mode]!==after[f.mode])refresh(axis,true);
   },pane);
  }
  if(!existing)pane[f.applyScales](options());
  return pane;
 };
}
