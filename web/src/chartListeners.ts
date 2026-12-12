import type {IChartApi} from 'lightweight-charts';
import type {plotGeometry} from './plotGeometry';

type Kernel=Pick<ReturnType<typeof plotGeometry>, 'memory'|'listeners_drop'|'listeners_snapshot'|'listeners_create'|
  'listeners_add'|'listeners_selection'|'listeners_remove'|'listeners_removed'>;
const collected=typeof FinalizationRegistry==='function'?new FinalizationRegistry<{kernel:Kernel;channel:number}>(
  ({kernel,channel})=>kernel.listeners_drop(channel)):null;
type Host=Record<string,any>;
const development={
  click:'_private__clickedDelegate',double:'_private__dblClickedDelegate',move:'_private__crosshairMovedDelegate',
  time:'_private__timeRangeChanged',range:'_private__logicalRangeChanged',size:'_private__sizeChanged',
  subscribe:'_internal_subscribe',unsubscribe:'_internal_unsubscribe',owner:'_internal_unsubscribeAll',
  fire:'_internal_fire',has:'_internal_hasListeners',destroy:'_internal_destroy',
  cb:'_internal_callback',linked:'_internal_linkedObject',once:'_internal_singleshot'
};
const production:typeof development={
  click:'lb',double:'ob',move:'_b',time:'nb',range:'Qu',size:'Nw',subscribe:'i',unsubscribe:'_',owner:'u',
  fire:'p',has:'v',destroy:'m',cb:'h',linked:'l',once:'o'
};

function delegate(kernel:Kernel,f:typeof development){
  type Entry={id:number;receiver:Host};
  const records=new Map<number,Entry>();
  let channel=0,sequence=0;
  function reset(){
    collected?.unregister(handle);
    if(channel)kernel.listeners_drop(channel);
    channel=0;sequence=0;
    records.clear();
  }
  function snapshot(){
    if(!channel)return [];
    const ptr=kernel.listeners_snapshot(channel);
    // A nested dispatch or chart removal can reuse WASM memory during a callback.
    return Array.from(new Int32Array(kernel.memory.buffer,ptr,records.size),id=>records.get(id)!);
  }
  function select(rows:Entry[],predicate:(r:Host)=>boolean,first:boolean){
    const selected:number[]=[],original=channel;
    for(const entry of rows){
      if(predicate(entry.receiver)){
        selected.push(entry.id);
        if(first)break;
      }
    }
    if(!selected.length||original!==channel)return;
    const ptr=kernel.listeners_selection(selected.length);
    new Int32Array(kernel.memory.buffer,ptr,selected.length).set(selected);
    const count=kernel.listeners_remove(channel,first);
    const removed=new Int32Array(kernel.memory.buffer,kernel.listeners_removed(),count);
    for(const id of removed)records.delete(id);
    if(!records.size)reset();
  }
  const handle = {
    [f.subscribe](callback:unknown,linked:unknown,single:unknown){
      if(!channel){
        channel=kernel.listeners_create();
        collected?.register(handle,{kernel,channel},handle);
      }
      const id=++sequence;
      records.set(id,{id,receiver:{[f.cb]:callback,[f.linked]:linked,[f.once]:single===true}});
      kernel.listeners_add(channel,id);
    },
    [f.unsubscribe](cb:unknown){select(snapshot(),row=>row[f.cb]===cb,true)},
    [f.owner](obj:unknown){select(snapshot(),row=>row[f.linked]===obj,false)},
    [f.fire](a:unknown,b:unknown,c:unknown){
      const rows=snapshot();
      select(rows,row=>Boolean(row[f.once]),false);
      for(const {receiver} of rows)receiver[f.cb](a,b,c);
    },
    [f.has](){return records.size>0},
    [f.destroy]:reset
  };
  return handle;
}

export function chartDelegate(kernel:Kernel,dev:boolean){
  return delegate(kernel,dev?development:production);
}

export function installSeriesListeners(series:Host,kernel:Kernel,dev:boolean){
  const f=dev?development:production;
  const key=dev?'_private__dataChangedDelegate':'Kg';
  const events:Host=delegate(kernel,f);
  series[key]=events;
  series[f.destroy]=events[f.destroy];
  series.subscribeDataChanged=events[f.subscribe];
  series.unsubscribeDataChanged=events[f.unsubscribe];
  series[dev?'_private__onDataChanged':'Qg']=(kind:string)=>{
    if(events[f.has]())events[f.fire](kind);
  };
}

export function installChartListeners(chart:IChartApi,kernel:Kernel,dev:boolean){
  const f=dev?development:production;
  function install(host:Host,key:string){
    if(host[key]?.[f.has]()!==false)throw Error('Unexpected chart subscription at startup');
    host[key]=delegate(kernel,f);
  }
  for(const key of [f.click,f.double,f.move])install(chart,key);
  for(const key of [f.time,f.range,f.size])install(chart.timeScale(),key);
}
