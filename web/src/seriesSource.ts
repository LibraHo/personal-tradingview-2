// Object boundary for the chart host. Series data, price ranges, rendering
// and the update sequence are shared by candles, histograms and lines.
type Host=Record<string,any>;
export type SourceKernel={
 series_source_actions(data:boolean,move:boolean,visibility:boolean,format:boolean,threshold:boolean):number;
 visible_range_precision(minMove:number):number;
};
const development={
 widget:'_private__chartWidget',model:'_internal_model',add:'_internal_addSeriesToPane',factory:'_internal_createPaneView',
 options:'_internal_options',settings:'_private__options',apply:'_internal_applyOptions',destroy:'_internal_destroy',
 axis:'_internal__priceScale',scale:'_internal_priceScale',setScale:'_internal_setPriceScale',base:'_internal_base',
 rank:'_internal_zorder',setRank:'_internal_setZorder',visible:'_internal_visible',title:'_internal_title',
 type:'_internal_seriesType',format:'_internal_formatter',formatter:'_private__formatter',reformat:'_private__recreateFormatter',
 data:'_private__data',bars:'_internal_bars',rows:'_internal_rows',indices:'_internal_indices',filled:'_internal_fulfilledIndices',
 merged:'_internal_conflatedBars',merging:'_internal_isConflationEnabled',chunk:'_internal_updateLastConflatedChunk',
 custom:'_internal_customSeriesPlotValuesBuilder',check:'_internal_customSeriesWhitespaceCheck',
 values:'_internal_priceValueBuilder',whitespace:'_internal_isWhitespace',at:'_internal_dataAt',row:'_internal_valueAt',
 value:'_internal_value',open:'_internal_open',high:'_internal_high',low:'_internal_low',close:'_internal_close',
 marker:'_internal_markerDataAtIndex',price:'_internal_price',radius:'_internal_radius',border:'_internal_borderColor',
 width:'_internal_borderWidth',background:'_internal_backgroundColor',colorer:'_internal_barColorer',
 style:'_internal_barStyle',color:'_internal_barColor',view:'_private__paneView',labels:'_private__priceAxisViews',
 levels:'_private__customPriceLines',last:'_private__priceLineView',baseline:'_private__baseHorizontalLineView',
 overlays:'_private__primitives',update:'_internal_update',all:'_internal_updateAllViews',
 invalidate:'_internal_invalidatePaneViewData',assign:'_internal_setData',move:'_internal_moveSeriesToScale',
 clear:'_internal_invalidateVisibleSeries',full:'_internal_fullUpdate',light:'_internal_lightUpdate',
 redraw:'_internal_updateSource',cursor:'_internal_updateCrosshair',pane:'_internal_paneForSource',layout:'_internal_recalculatePane',
};
const production:typeof development={
 widget:'hv',model:'Qt',add:'Qd',factory:'mb',options:'N',settings:'yn',apply:'vr',destroy:'m',axis:'hn',scale:'Ft',
 setScale:'un',base:'Kh',rank:'ln',setRank:'_n',visible:'It',title:'He',type:'bh',format:'sl',formatter:'el',reformat:'Ma',
 data:'qt',bars:'Un',rows:'Bh',indices:'Lh',filled:'fl',merged:'Ua',merging:'Fa',chunk:'Rr',custom:'ul',check:'cl',
 values:'Ha',whitespace:'dl',at:'ja',row:'Mh',value:'Wt',open:'jr',high:'qr',low:'Yr',close:'Kr',marker:'At',
 price:'Mt',radius:'ft',border:'Ht',width:'Ot',background:'zt',colorer:'Sa',style:'Sh',color:'sh',
 view:'Yh',labels:'mn',levels:'oa',last:'dr',baseline:'_a',overlays:'fa',update:'Pt',all:'Nn',invalidate:'Ia',
 assign:'ht',move:'ya',clear:'Pa',full:'ka',light:'mr',redraw:'Ta',cursor:'Ra',pane:'Ks',layout:'Ba',
};
const enum Action {Move=1,Visibility,Merge,Reformat,Full,Update,Cursor,Light,Options,Assign,Recalculate}

function merge(target:Host,patch:Host){
 for(const [key,value] of Object.entries(patch)){
  if(key==='__proto__'||key==='constructor'||key==='prototype')continue;
  if(value===undefined&&key!=='autoscaleInfoProvider')continue;
  if(Array.isArray(value))target[key]=value.slice();
  else if(value!==null&&typeof value==='object'){
   if(!target[key]||typeof target[key]!=='object')target[key]={};
   merge(target[key],value);
  }else target[key]=value;
 }
}

export function seriesSource(chart:Host,kernel:SourceKernel,dev:boolean){
 const f=dev?development:production,model=chart[f.widget][f.model]();
 return (definition:Host,initial:Host)=>{
  const opts:Host={};
  merge(opts,definition.defaultOptions);
  merge(opts,initial);
  const format=initial.priceFormat;
  if(format?.minMove!==undefined&&format.type!=='custom'&&format.precision===undefined){
   opts.priceFormat.precision=kernel.visible_range_precision(format.minMove);
  }
  const line=definition.type==='Line';
  let rank=0;
  const bars=()=>source[f.data];
  const values=(index:number)=>bars()[f.row](index)?.[f.value];
  const source:Host={
   [f.model]:()=>model,[f.destroy](){},[f.settings]:opts,[f.options]:()=>opts,[f.type]:()=>definition.type,
   [f.axis]:null,[f.scale]:()=>source[f.axis],[f.setScale]:(axis:Host|null)=>{source[f.axis]=axis},
   [f.rank]:()=>rank,[f.setRank]:(n:number)=>{rank=n},[f.visible]:()=>opts.visible,[f.title]:()=>opts.title,
   [f.format]:()=>source[f.formatter],[f.base]:()=>opts.priceFormat.base??1/opts.priceFormat.minMove,
   [f.levels]:[],[f.overlays]:[],[f.data]:{[f.rows]:()=>[]},[f.bars]:bars,[f.filled]:()=>bars()[f.indices](),
   [f.merged]:bars,[f.merging]:()=>false,[f.chunk](){},
   [f.custom]:()=>view[f.values],[f.check]:()=>view[f.whitespace],
   [f.at](index:number){
    const row=values(index);
    if(!row)return null;
    return line?row[3]:{[f.open]:row[0],[f.high]:row[1],[f.low]:row[2],[f.close]:row[3]};
   },
   [f.marker](index:number){
    if(!line||!opts.crosshairMarkerVisible)return null;
    const row=values(index);
    if(!row)return null;
    return {[f.price]:row[3],[f.radius]:opts.crosshairMarkerRadius,[f.border]:opts.crosshairMarkerBorderColor||null,
     [f.width]:opts.crosshairMarkerBorderWidth,
     [f.background]:opts.crosshairMarkerBackgroundColor||source[f.colorer]()[f.style](index)[f.color]};
   },
   [f.all](){
    view[f.update]();
    for(const label of source[f.labels])label[f.update]();
    for(const level of source[f.levels])level[f.update]();
    source[f.last][f.update]();source[f.baseline][f.update]();
    for(const overlay of source[f.overlays])overlay[f.all]();
   },
   [f.invalidate]:()=>view[f.update]('data'),
   [f.assign]:(rows:Host[])=>run(kernel.series_source_actions(true,false,false,false,false),rows),
   [f.apply](patch:Host){
    const {priceScaleId,visible,priceFormat,conflationThresholdFactor}=patch;
    run(kernel.series_source_actions(false,priceScaleId!==undefined&&priceScaleId!==opts.priceScaleId,
     visible!==undefined&&visible!==opts.visible,priceFormat!==undefined,conflationThresholdFactor!==undefined),patch);
   },
  };
  const view=source[f.view]=definition[f.factory](source,model);
  function run(plan:number,input:Host){
   while(plan){
    const action=plan&15;plan>>>=4;
    switch(action){
     case Action.Move:model[f.move](source,input.priceScaleId);break;
     case Action.Visibility:model[f.clear]();break;
     case Action.Merge:merge(opts,input);break;
     case Action.Reformat:source[f.reformat]();break;
     case Action.Full:model[f.full]();break;
     case Action.Update:model[f.redraw](source);break;
     case Action.Cursor:model[f.cursor]();break;
     case Action.Light:model[f.light]();break;
     case Action.Options:view[f.update]('options');break;
     case Action.Assign:bars()[f.assign](input);source[f.invalidate]();break;
     case Action.Recalculate:model[f.layout](model[f.pane](source));break;
    }
   }
  }
  return {source,add:(index:number)=>model[f.add](source,index)};
 };
}
