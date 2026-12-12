import type {IHorzScaleBehavior,Time} from 'lightweight-charts';

type Host=Record<string,any>;
export type CommitKernel={
 memory:WebAssembly.Memory;
 series_offset_shift(base:number,next:number,oldFirst:number,newFirst:number,visible:boolean,replaced:boolean,followSpace:boolean,followNew:boolean):number;
 series_union_nearest(index:number,count:number):number;
 series_union_begin():void;series_union_source(id:number):void;series_union_extra(index:number):void;
 series_union_count():number;series_union_data():number;
};
const development={
 send:'_private__sendUpdateToChart',model:'_internal_model',widget:'_private__chartWidget',time:'_internal_timeScale',
 series:'_internal_series',invalidate:'_internal_invalidatePaneViewData',timeline:'_internal_timeScale',base:'_internal_baseIndex',
 points:'_internal_points',first:'_internal_firstChangedPointIndex',replace:'_internal_updateTimeScale',rows:'_internal_data',
 info:'_internal_info',assign:'_internal_setData',rebuild:'_internal_recalculateIndicesWithData',panes:'_internal_recalculateAllPanes',
 point:'_internal_indexToTime',update:'_internal_update',range:'_internal_visibleStrictRange',contains:'_internal_contains',
 options:'_internal_options',setBase:'_internal_setBaseIndex',offset:'_internal_rightOffset',setOffset:'_internal_setRightOffset',
 all:'_internal_serieses',fulfilled:'_internal_fulfilledIndices',present:'_private__indicesWithData',revision:'_private__indicesWithDataUpdateId',
};
const production:typeof development={
 send:'gb',model:'Qt',widget:'hv',time:'Et',series:'Y_',invalidate:'Ia',timeline:'Et',base:'Dc',points:'Sg',first:'xg',
 replace:'Xd',rows:'ue',info:'bg',assign:'ht',rebuild:'dc',panes:'Lc',point:'Rn',update:'Pt',range:'Ee',contains:'ze',options:'N',
 setBase:'Hc',offset:'Oc',setOffset:'gs',all:'Jn',fulfilled:'fl',present:'ec',revision:'rc',
};

export function installSeriesCommit(chart:Host,kernel:CommitKernel,dev:boolean,axis:IHorzScaleBehavior<Time>,
 registered:(source:Host)=>{id:number;dirty:boolean}|undefined){
 const f=dev?development:production;
 const model=chart[f.widget][f.model](),scale=model[f.time]();
 model[f.replace]=(next:number|null,points:unknown[]|undefined,first:number|undefined)=>{
  const oldFirst=scale[f.point](0);
  if(points!==undefined&&first!==undefined)scale[f.update](points,first);
  const newFirst=scale[f.point](0),base=scale[f.base](),range=scale[f.range]();
  if(range!==null&&oldFirst!==null&&newFirst!==null){
   const visible=range[f.contains](base);
   const oldKey=axis.key(oldFirst),newKey=axis.key(newFirst),options=scale[f.options]();
   const shift=kernel.series_offset_shift(base,next??NaN,oldKey,newKey,visible,first===undefined,
    options.allowShiftVisibleRangeOnWhitespaceReplacement,options.shiftVisibleRangeOnNewBar);
   if(shift)scale[f.setOffset](scale[f.offset]()-shift);
  }
  scale[f.setBase](next);
 };
 const indexAt=dev?'_internal_coordinateToIndex':'Vc',fraction=dev?'_private__coordinateToFloatIndex':'Bc';
 scale[indexAt]=(x:number,skipGaps:boolean)=>{
  const index=Math.ceil(scale[fraction](x));
  if(!skipGaps||!scale[f.options]().ignoreWhitespaceIndices)return index;
  return kernel.series_union_nearest(index,scale[dev?'_private__points':'Yu'].length);
 };
 scale[f.rebuild]=()=>{
  if(!scale[f.options]().ignoreWhitespaceIndices)return;
  const present:Map<number,boolean>=scale[f.present];
  present.clear();
  const groups:(number|number[])[]=model[f.all]().map((source:Host)=>registered(source)?.id??Array.from(source[f.fulfilled]()));
  kernel.series_union_begin();
  for(const group of groups){
   if(typeof group==='number')kernel.series_union_source(group);
   else for(const index of group)kernel.series_union_extra(index);
  }
  const indices=new Float64Array(kernel.memory.buffer,kernel.series_union_data(),kernel.series_union_count());
  for(const index of indices)present.set(index,true);
  scale[f.revision]++;
 };
 chart[f.send]=(update:Host)=>{
  const changes:Map<Host,Host>=update[f.series];
  for(const source of changes.keys()){
   const state=registered(source);
   if(state)state.dirty=true;
  }
  // Time-range subscribers may query or change the chart synchronously during reindexing.
  for(const source of changes.keys())source[f.invalidate]();
  const time=update[f.timeline];
  model[f.replace](time[f.base],time[f.points],time[f.first]);
  changes.forEach((payload,source)=>source[f.assign](payload[f.rows],payload[f.info]));
  scale[f.rebuild]();
  model[f.panes]();
 };
}
