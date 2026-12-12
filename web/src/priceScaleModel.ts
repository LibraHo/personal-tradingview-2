import {chartDelegate} from './chartListeners';
import {mergeChartOptions} from './chartOptions';
import {orderedSources} from './paneSources';
import {priceTicks} from './priceAxis';
import type {plotGeometry} from './plotGeometry';

type Host=Record<string,any>;
type Kernel=ReturnType<typeof plotGeometry>;
const development={
 name:'_internal_id',settings:'_private__options',options:'_internal_options',apply:'_internal_applyOptions',
 auto:'_internal_isAutoScale',log:'_internal_isLog',percentage:'_internal_isPercentage',indexed:'_internal_isIndexedTo100',
 inverted:'_internal_isInverted',formula:'_private__logFormula',getLog:'_internal_getLogFormula',
 digits:'_internal_logicalOffset',offset:'_internal_coordOffset',mode:'_internal_mode',setMode:'_internal_setMode',
 automatic:'_internal_autoScale',changed:'_private__modeChanged',modeChanged:'_internal_modeChanged',fire:'_internal_fire',
 font:'_internal_fontSize',color:'_internal_colorParser',locale:'_private__localizationOptions',height:'_internal_height',
 pixels:'_private__height',inner:'_private__internalHeightCache',clear:'_private__invalidateInternalHeightCache',
 above:'_private__marginAbove',below:'_private__marginBelow',range:'_internal_priceRange',setRange:'_internal_setPriceRange',
 stored:'_private__priceRange',empty:'_internal_isEmpty',equals:'_internal_equals',custom:'_internal_isCustomPriceRange',
 setCustom:'_internal_setCustomPriceRange',invalid:'_private__invalidatedForRange',valid:'_internal_isValid',
 bars:'_internal_visibleBars',ensure:'_private__makeSureItIsValid',reprice:'_private__recalculatePriceRangeImpl',
 recalc:'_internal_recalculatePriceRange',toPrice:'_internal_coordinateToPrice',logical:'_private__coordinateToLogical',
 absolute:'_internal_logicalToPrice',flip:'_internal_invertedCoordinate',sources:'_private__dataSources',
 rows:'_internal_dataSources',eligible:'_internal_sourcesForAutoScale',ordered:'_internal_orderedSources',
 add:'_internal_addDataSource',remove:'_internal_removeDataSource',reset:'_internal_invalidateSourcesCache',
 first:'_internal_firstValue',time:'_internal_timePoint',value:'_internal_value',update:'_internal_updateAllViews',
 ticks:'_internal_marks',cache:'_private__marksCache',marksChanged:'_internal_onMarksChanged',
 builder:'_private__markBuilder',rebuild:'_internal_rebuildTickMarks',refresh:'_internal_updateFormatter',
 format:'_internal_formatter',formatter:'_private__formatter',source:'_private__formatterSource',
 edges:'_internal_hasVisibleEdgeMarks',padding:'_internal_getEdgeMarksPadding',move:'_internal_minMove',base:'_internal_base',
 zoom:'_private__scaleStartPoint',pan:'_private__scrollStartPoint',snapshot:'_private__priceRangeSnapshot',
 startZoom:'_internal_startScale',endZoom:'_internal_endScale',startPan:'_internal_startScroll',endPan:'_internal_endScroll',
 clone:'_internal_clone',
};
const production:typeof development={
 name:'pl',settings:'yn',options:'N',apply:'vr',auto:'zo',log:'ho',percentage:'je',indexed:'No',inverted:'Fo',
 formula:'ko',getLog:'lo',digits:'Ol',offset:'Nl',mode:'_e',setMode:'Ao',automatic:'hs',changed:'Mo',modeChanged:'Uo',
 fire:'p',font:'P',color:'Xi',locale:'Do',height:'$t',pixels:'oo',inner:'_o',clear:'Lo',above:'vo',below:'mo',
 range:'ar',setRange:'Wo',stored:'rr',empty:'Zi',equals:'Ze',custom:'Oo',setCustom:'Go',invalid:'co',valid:'do',
 bars:'fo',ensure:'Ko',reprice:'x_',recalc:'b_',toPrice:'Tn',logical:'Bo',absolute:'r_',flip:'Xo',sources:'bo',
 rows:'kl',eligible:'g_',ordered:'Dt',add:'h_',remove:'l_',reset:'a_',first:'Lt',time:'Oa',value:'Wt',update:'Nn',
 ticks:'zl',cache:'Co',marksChanged:'__',builder:'Vo',rebuild:'Kl',refresh:'vl',format:'sl',formatter:'el',source:'So',
 edges:'Xl',padding:'Ql',move:'S_',base:'Kh',zoom:'yo',pan:'Po',snapshot:'uo',startZoom:'u_',endZoom:'d_',
 startPan:'f_',endPan:'v_',clone:'Xe',
};

// The initial widget has already subscribed to two axes. Keep the subscriptions
// while giving both those axes and future overlay axes the same implementation.
export function priceScaleFactory(kernel:Kernel,dev:boolean,layout:Host,locale:Host,colors:Host){
 const f=dev?development:production,attach=priceTicks(kernel,dev);
 return (name:string,config:Host,axis:Host={}):Host=>{
  const marksChanged=axis[f.marksChanged]?.()??chartDelegate(kernel,dev);
  axis[f.changed]??=chartDelegate(kernel,dev);
  axis[f.name]=()=>name;
  axis[f.settings]=config;
  const options=()=>axis[f.settings];
  axis[f.options]=options;
  axis[f.font]=()=>layout.fontSize;
  axis[f.color]=()=>colors;
  axis[f.locale]=locale;
  axis[f.pixels]??=0;
  axis[f.inner]=null;
  axis[f.above]=axis[f.below]=0;
  axis[f.height]=()=>axis[f.pixels];
  axis[f.auto]=()=>options().autoScale;
  axis[f.log]=()=>options().mode===1;
  axis[f.percentage]=()=>options().mode===2;
  axis[f.indexed]=()=>options().mode===3;
  axis[f.inverted]=()=>options().invertScale;
  axis[f.getLog]=()=>axis[f.formula];
  axis[f.formula]={[f.digits]:4,[f.offset]:.0001};
  axis[f.modeChanged]=()=>axis[f.changed];
  axis[f.apply]=(patch:Host)=>{
   mergeChartOptions(options(),patch);
   axis[f.refresh]();
   if(patch.mode!==undefined)axis[f.setMode]({[f.mode]:patch.mode});
   if(patch.scaleMargins===undefined)return;
   const {top,bottom}=patch.scaleMargins;
   if(top===undefined||bottom===undefined)throw Error('Value is undefined');
   switch(kernel.axis_margin_error(top,bottom)){
    case 1:throw Error('Invalid top margin - expect value between 0 and 1, given='+top);
    case 2:throw Error('Invalid bottom margin - expect value between 0 and 1, given='+bottom);
    case 3:throw Error('Invalid margins - sum of margins must be less than 1, given='+(top+bottom));
   }
   axis[f.clear]();axis[f.cache]=null;
  };
  let custom=false;
  axis[f.stored]=null;
  axis[f.recalc]=(bars:Host|null)=>{axis[f.invalid]={[f.valid]:false,[f.bars]:bars}};
  axis[f.recalc](null);
  axis[f.ensure]=()=>{
   const state=axis[f.invalid];
   if(state[f.valid])return;
   state[f.valid]=true;
   axis[f.reprice]();
  };
  axis[f.range]=()=>{axis[f.ensure]();return axis[f.stored]};
  axis[f.setRange]=(next:Host|null,force=false)=>{
   const last=axis[f.stored];
   if(!force&&(last===null?next===null:last[f.equals](next)))return;
   axis[f.stored]=next;axis[f.cache]=null;
  };
  axis[f.custom]=()=>custom;
  axis[f.setCustom]=(range:Host|null)=>{axis[f.setRange](range);custom=range!==null};
  axis[f.empty]=()=>{
   const range=axis[f.range]();
   return !axis[f.pixels]||!range||range[f.empty]();
  };
  axis[f.flip]=(y:number)=>options().invertScale?y:axis[f.pixels]-1-y;
  axis[f.toPrice]=(y:number,base:number)=>axis[f.absolute](axis[f.logical](y,base),base);
  const sources:Host[]=axis[f.sources]=[];
  let sorted:Host[]|undefined;
  axis[f.rows]=axis[f.eligible]=()=>sources;
  axis[f.reset]=()=>{sorted=undefined};
  axis[f.ordered]=()=>sorted??=orderedSources(sources,kernel,dev);
  axis[f.add]=(source:Host)=>{
   if(sources.includes(source))return;
   sources.push(source);axis[f.refresh]();axis[f.reset]();
  };
  axis[f.remove]=(source:Host)=>{
   const index=sources.indexOf(source);
   if(index<0)throw Error('source is not attached to scale');
   sources.splice(index,1);
   if(!sources.length){axis[f.setMode]({[f.automatic]:true});axis[f.setRange](null)}
   axis[f.refresh]();axis[f.reset]();
  };
  axis[f.first]=()=>{
   let earliest:Host|null=null;
   for(const source of sources){
    const row=source[f.first]();
    if(row&&(!earliest||row[f.time]<earliest[f.time]))earliest=row;
   }
   return earliest===null?null:earliest[f.value];
  };
  axis[f.update]=()=>sources.forEach(source=>source[f.update]());
  axis[f.cache]=null;
  axis[f.marksChanged]=()=>marksChanged;
  axis[f.ticks]=()=>{
   const empty=axis[f.first]()===null,cache=axis[f.cache];
   if(!kernel.axis_rebuild_ticks(!!cache,!!cache?.empty,empty))return cache.marks;
   axis[f.builder][f.rebuild]();
   const marks=axis[f.builder][f.ticks]();
   axis[f.cache]={marks,empty};
   marksChanged[f.fire]();
   return marks;
  };
  axis[f.format]=()=>{if(!axis[f.formatter])axis[f.refresh]();return axis[f.formatter]};
  axis[f.source]=null;
  axis[f.edges]=()=>options().ensureEdgeTickMarksVisible&&options().autoScale;
  axis[f.padding]=()=>layout.fontSize/2;
  axis[f.move]=()=>{
   const source=axis[f.source];
   return kernel.axis_minimum_move(options().mode,source&&options().mode<2?source[f.base]():1,!!source);
  };
  axis[f.snapshot]=null;
  for(const pan of [true,false]){
   const start=pan?f.pan:f.zoom;
   axis[start]=null;
   const allowed=(begin:boolean)=>kernel.axis_gesture(pan,options().mode,options().autoScale,begin,
    axis[start]!==null,axis[f.snapshot]!==null);
   axis[pan?f.startPan:f.startZoom]=(y:number)=>{
    if(!allowed(true)||axis[f.empty]())return;
    axis[start]=pan?y:axis[f.pixels]-y;
    axis[f.snapshot]=axis[f.range]()[f.clone]();
   };
   axis[pan?f.endPan:f.endZoom]=()=>{
    if(allowed(false)){axis[start]=null;axis[f.snapshot]=null}
   };
  }
  attach(axis);
  return axis;
 };
}
