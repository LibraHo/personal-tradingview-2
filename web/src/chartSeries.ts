import type {IChartApi} from 'lightweight-charts';

type Host=Record<string,unknown>;
type Row=Record<string,number|number[]>;
type Kernel={
 memory:WebAssembly.Memory;
 series_buffer(id:number,count:number):number;
 series_extent(id:number,start:number,end:number,mask:number):number;
 series_find(id:number,index:number,direction:number):number;
 series_drop(id:number):void;
};
const development={
 add:'_private__addSeriesImpl',send:'_private__sendUpdateToChart',source:'_internal__series',
 bars:'_internal_bars',rows:'_internal_rows',set:'_internal_setData',search:'_private__search',
 extent:'_internal_minMaxOnRangeCached',value:'_internal_value',index:'_internal_index',
 min:'_internal_min',max:'_internal_max',changed:'_internal_series'
};
const production:typeof development={
 add:'Mb',send:'gb',source:'ae',bars:'Un',rows:'Bh',set:'ht',search:'Ih',extent:'Eh',
 value:'Wt',index:'$n',min:'Uh',max:'$h',changed:'Y_'
};

export function installChartSeries(chart:IChartApi,module:WebAssembly.Module,dev:boolean){
 const f=dev?development:production,host=chart as unknown as Host;
 const kernel=new WebAssembly.Instance(module,{canvas:{rect(){},label(){}}}).exports as unknown as Kernel;
 const sources=new WeakMap<Host,{id:number;dirty:boolean}>();
 let sequence=0;
 function attach(api:Host){
  const source=api[f.source] as Host;
  const list=(source[f.bars] as ()=>Host).call(source);
  const state={id:++sequence,dirty:true};sources.set(source,state);
  const set=list[f.set] as (rows:Row[])=>void;
  const originalExtent=list[f.extent] as (start:number,end:number,plots:number[])=>unknown;
  function refresh(){
   if(!state.dirty)return;
   const rows=(list[f.rows] as ()=>Row[]).call(list);
   const p=kernel.series_buffer(state.id,rows.length);
   const data=new Float64Array(kernel.memory.buffer,p,rows.length*5);
   for(let i=0;i<rows.length;i++){
    const v=rows[i][f.value] as number[],j=i*5;
    data[j]=rows[i][f.index] as number;
    for(let k=0;k<4;k++)data[j+1+k]=v[k];
   }
   state.dirty=false;
  }
  list[f.set]=(rows:Row[])=>{set.call(list,rows);state.dirty=true};
  list[f.search]=(index:number,mode:number)=>{
   refresh();
   const direction=mode===0||mode===1||mode===-1?mode:2;
   const i=kernel.series_find(state.id,index,direction);
   if(i===-2)throw new TypeError('Unknown search mode');
   return i===-1?null:i;
  };
  list[f.extent]=(start:number,end:number,plots:number[])=>{
   let mask=0;
   for(const p of plots){
    if(!Number.isInteger(p)||p<0||p>3)return originalExtent.call(list,start,end,plots);
    mask|=1<<p;
   }
   refresh();
   const ptr=kernel.series_extent(state.id,start,end,mask);
   if(!ptr)return null;
   const [min,max]=new Float64Array(kernel.memory.buffer,ptr,2);
   return {[f.min]:min,[f.max]:max};
  };
  return api;
 }
 const add=host[f.add] as (...args:unknown[])=>Host;
 host[f.add]=(...args:unknown[])=>attach(add.apply(host,args));
 // The data layer can reindex existing rows in-place before the chart's public
 // time-range events run. Invalidate those snapshots before notifying consumers.
 const send=host[f.send] as (update:Host)=>void;
 host[f.send]=(update:Host)=>{
  const changes=update[f.changed] as Map<Host,unknown>;
  for(const source of changes.keys()){
   const state=sources.get(source);if(state)state.dirty=true;
  }
  send.call(host,update);
 };
 const remove=chart.removeSeries.bind(chart);
 chart.removeSeries=api=>{
  const source=(api as unknown as Host)[f.source] as Host;
  remove(api);
  const state=sources.get(source);
  if(state){kernel.series_drop(state.id);sources.delete(source)}
 };
}
